//! SEP-2663 in-memory async task store (`io.modelcontextprotocol/tasks`).
//!
//! Shared across stateless `2026-07-28` HTTP requests via `Arc<SpecterTaskStore>`
//! so clients that receive `resultType: "task"` from `tools/call` can poll
//! `tasks/get`, answer input prompts via `tasks/update`, and cancel via
//! `tasks/cancel` on any subsequent stateless request.

use chrono::Utc;
use rmcp::{
    ErrorData as McpError,
    model::{
        CallToolResult, CreateTaskResult, DetailedTask, GetTaskResult, InputResponses, JsonObject,
        Task, TaskPayload, TaskStatus,
    },
};
use serde_json::json;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, PoisonError, RwLock};
use tokio::task::JoinHandle;
use tracing::Instrument;
use uuid::Uuid;

const MAX_TASKS: usize = 256;
const DEFAULT_TTL_MS: u64 = 300_000;
const DEFAULT_POLL_INTERVAL_MS: u64 = 250;

struct StoredTask {
    owner: Option<Uuid>,
    detailed: DetailedTask,
    handle: Option<JoinHandle<()>>,
}

#[derive(Clone, Default)]
pub struct SpecterTaskStore {
    /// Organization this view belongs to. `None` is the local stdio process.
    owner: Option<Uuid>,
    inner: Arc<RwLock<HashMap<String, StoredTask>>>,
}

impl std::fmt::Debug for SpecterTaskStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        f.debug_struct("SpecterTaskStore")
            .field("task_count", &count)
            .finish()
    }
}

fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

fn json_object_from(value: serde_json::Value) -> JsonObject {
    match value {
        serde_json::Value::Object(map) => map,
        other => {
            let mut map = JsonObject::new();
            map.insert("value".into(), other);
            map
        }
    }
}

impl SpecterTaskStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a view over the same tasks that only sees those created by `org_id`.
    #[must_use]
    pub fn for_org(&self, org_id: Uuid) -> Self {
        Self {
            owner: Some(org_id),
            inner: Arc::clone(&self.inner),
        }
    }

    /// Spawn an async MCP tool execution and return the SEP-2663 seed task handle.
    /// The task ID links the asynchronous work to later polls and cancellation.
    /// A terminal state always wins over a late result from the worker.
    pub fn spawn_tool_task<F>(&self, label: &str, work: F) -> CreateTaskResult
    where
        F: Future<Output = Result<CallToolResult, McpError>> + Send + 'static,
    {
        let task_id = format!("tsk_{}", Uuid::now_v7().simple());
        let ts = now_iso();
        let seed = Task::new(&task_id, TaskStatus::Working, &ts, &ts)
            .with_status_message(format!("Running {label}"))
            .with_ttl_ms(DEFAULT_TTL_MS)
            .with_poll_interval_ms(DEFAULT_POLL_INTERVAL_MS);

        {
            let mut map = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            if map.len() >= MAX_TASKS {
                let oldest_terminal = map
                    .iter()
                    .filter(|(_, t)| t.detailed.status().is_terminal())
                    .min_by(|a, b| {
                        a.1.detailed
                            .task
                            .created_at
                            .cmp(&b.1.detailed.task.created_at)
                    })
                    .map(|(k, _)| k.clone());
                if let Some(evict_id) = oldest_terminal {
                    map.remove(&evict_id);
                }
            }
            map.insert(
                task_id.clone(),
                StoredTask {
                    owner: self.owner,
                    detailed: DetailedTask::new(seed.clone(), TaskPayload::Working),
                    handle: None,
                },
            );
        }

        let store = Arc::clone(&self.inner);
        let id_for_task = task_id.clone();
        let label_owned = label.to_string();
        // Capture the dispatch context before crossing the Tokio task boundary.
        let span = tracing::debug_span!("mcp_task", task_id = %task_id).or_current();
        let handle = tokio::spawn(async move {
            let outcome = work.instrument(span).await;
            let mut map = store.write().unwrap_or_else(PoisonError::into_inner);
            let Some(entry) = map.get_mut(&id_for_task) else {
                return;
            };
            // Do not overwrite a cooperative cancellation.
            if entry.detailed.status().is_terminal() {
                return;
            }
            entry.handle = None;
            let done_ts = now_iso();
            let mut updated = entry.detailed.task.clone();
            updated.last_updated_at = done_ts;
            match outcome {
                Ok(tool_res) => {
                    updated.status_message = Some(format!("Completed {label_owned}"));
                    let result_obj =
                        json_object_from(serde_json::to_value(&tool_res).unwrap_or(json!({})));
                    entry.detailed =
                        DetailedTask::new(updated, TaskPayload::Completed { result: result_obj });
                }
                Err(err) => {
                    tracing::warn!(task_id = %id_for_task, code = err.code.0, "MCP task failed");
                    updated.status_message = Some(format!("Failed {label_owned}: {}", err.message));
                    let error_obj = json_object_from(json!({
                        "code": err.code.0,
                        "message": err.message,
                    }));
                    entry.detailed =
                        DetailedTask::new(updated, TaskPayload::Failed { error: error_obj });
                }
            }
        });

        {
            let mut map = self.inner.write().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = map.get_mut(&task_id)
                && !entry.detailed.status().is_terminal()
            {
                entry.handle = Some(handle);
            }
        }

        CreateTaskResult::new(seed)
    }

    /// Retrieve the current [`DetailedTask`] state (`tasks/get`).
    pub fn get_task(&self, task_id: &str) -> Result<GetTaskResult, McpError> {
        let map = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let entry = map
            .get(task_id)
            .filter(|t| t.owner == self.owner)
            .ok_or_else(|| {
                McpError::invalid_params(format!("unknown task_id '{task_id}'"), None)
            })?;
        Ok(GetTaskResult::new(entry.detailed.clone()))
    }

    /// Accept client responses for `input_required` tasks (`tasks/update`).
    pub fn update_task(
        &self,
        task_id: &str,
        _input_responses: InputResponses,
    ) -> Result<(), McpError> {
        let map = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        let entry = map
            .get(task_id)
            .filter(|t| t.owner == self.owner)
            .ok_or_else(|| {
                McpError::invalid_params(format!("unknown task_id '{task_id}'"), None)
            })?;
        if entry.detailed.status() != TaskStatus::InputRequired {
            return Err(McpError::invalid_params(
                format!(
                    "task '{task_id}' is not awaiting input (status={:?})",
                    entry.detailed.status()
                ),
                None,
            ));
        }
        Ok(())
    }

    /// Cooperatively cancel a running task (`tasks/cancel`).
    pub fn cancel_task(&self, task_id: &str) -> Result<(), McpError> {
        let mut map = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        let entry = map
            .get_mut(task_id)
            .filter(|t| t.owner == self.owner)
            .ok_or_else(|| {
                McpError::invalid_params(format!("unknown task_id '{task_id}'"), None)
            })?;
        if !entry.detailed.status().is_terminal() {
            if let Some(handle) = entry.handle.take() {
                handle.abort();
            }
            let mut updated = entry.detailed.task.clone();
            updated.last_updated_at = now_iso();
            updated.status_message = Some("Cancelled by client".into());
            entry.detailed = DetailedTask::new(updated, TaskPayload::Cancelled);
            tracing::debug!(%task_id, "MCP task cancelled");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::ContentBlock;
    use std::time::Duration;

    #[tokio::test]
    async fn spawn_tool_task_completes_and_returns_serialized_result() {
        let store = SpecterTaskStore::new();
        let created = store.spawn_tool_task("unit_job", async {
            tokio::time::sleep(Duration::from_millis(15)).await;
            let mut r = CallToolResult::success(vec![ContentBlock::text("done")]);
            r.structured_content = Some(json!({ "ok": true, "score": 91.5 }));
            Ok(r)
        });
        assert_eq!(created.task.status, TaskStatus::Working);

        let mut terminal = None;
        for _ in 0..40 {
            let cur = store.get_task(&created.task.task_id).expect("task exists");
            if cur.task.status().is_terminal() {
                terminal = Some(cur);
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        let done = terminal.expect("task reached terminal state");
        assert_eq!(done.task.status(), TaskStatus::Completed);
        let TaskPayload::Completed { result } = done.task.payload else {
            panic!("expected Completed payload");
        };
        assert_eq!(result["structuredContent"]["score"], json!(91.5));
    }

    #[tokio::test]
    async fn cancel_task_aborts_working_task_and_marks_cancelled() {
        let store = SpecterTaskStore::new();
        let created = store.spawn_tool_task("slow_job", async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(CallToolResult::success(vec![ContentBlock::text("never")]))
        });
        store
            .cancel_task(&created.task.task_id)
            .expect("cancel succeeds");
        let after = store
            .get_task(&created.task.task_id)
            .expect("task still retained");
        assert_eq!(after.task.status(), TaskStatus::Cancelled);
        assert!(
            store
                .update_task(&created.task.task_id, InputResponses::new())
                .is_err()
        );
    }

    #[tokio::test]
    async fn tasks_are_invisible_to_other_organizations() {
        let store = SpecterTaskStore::new();
        let (a, b) = (store.for_org(Uuid::now_v7()), store.for_org(Uuid::now_v7()));
        let created = a.spawn_tool_task("private", async {
            Ok(CallToolResult::success(vec![ContentBlock::text("secret")]))
        });
        let id = &created.task.task_id;
        assert!(a.get_task(id).is_ok());
        assert!(b.get_task(id).is_err());
        assert!(b.cancel_task(id).is_err());
    }

    #[test]
    fn unknown_task_id_returns_invalid_params() {
        let store = SpecterTaskStore::new();
        assert_eq!(store.get_task("tsk_missing").unwrap_err().code.0, -32602);
        assert_eq!(store.cancel_task("tsk_missing").unwrap_err().code.0, -32602);
        assert_eq!(
            store
                .update_task("tsk_missing", InputResponses::new())
                .unwrap_err()
                .code
                .0,
            -32602
        );
    }
}
