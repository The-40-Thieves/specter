//! Ephemeral DB dry-run runner: uses Neon copy-on-write branching API when
//! `NEON_API_KEY` + `NEON_PROJECT_ID` are configured, and falls back to an isolated
//! rolled-back transaction inside the dedicated `specter_dryrun` PostgreSQL schema.

use crate::{DbError, SpecterDb};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DryRunReceipt {
    pub backend: String,
    pub branch_or_schema: String,
    pub passed: bool,
    pub elapsed_ms: u64,
    pub error: Option<String>,
}

/// Execute one statement through the extended protocol, where PostgreSQL itself
/// rejects text containing more than one command.
async fn execute_single(conn: &mut PgConnection, statement: &str) -> Result<(), sqlx::Error> {
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .persistent(false)
        .execute(conn)
        .await
        .map(|_| ())
}

/// Rehearse DDL using the dedicated `specter_dryrun` search path, then request rollback.
/// The receipt describes DDL execution. Cleanup failures emit a separate warning.
/// Pass statements built by the planner, never caller-supplied SQL.
/// Inspect the receipt for execution errors. Setup failures are returned directly.
#[tracing::instrument(level = "debug", skip_all)]
pub async fn dry_run_local_schema(
    db: &SpecterDb,
    statements: &[String],
) -> Result<DryRunReceipt, DbError> {
    let start = Instant::now();
    let run_id = format!("specter_dryrun_{}", Uuid::now_v7().simple());
    let mut tx = db.pool().begin().await?;

    sqlx::query("SET LOCAL search_path TO specter_dryrun")
        .execute(&mut *tx)
        .await?;

    let mut error = None;
    for statement in statements {
        if let Err(e) = execute_single(&mut tx, statement).await {
            error = Some(e.to_string());
            break;
        }
    }
    let passed = error.is_none();

    if tx.rollback().await.is_err() {
        tracing::warn!(run_id = %run_id, "local rehearsal rollback could not be confirmed");
    }

    Ok(DryRunReceipt {
        backend: "local_ephemeral_tx".to_string(),
        branch_or_schema: run_id,
        passed,
        elapsed_ms: start.elapsed().as_millis() as u64,
        error,
    })
}

/// Neon API client for copy-on-write ephemeral branch dry-runs.
#[derive(Clone)]
pub struct NeonBranchClient {
    api_key: String,
    project_id: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for NeonBranchClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NeonBranchClient")
            .field("project_id", &self.project_id)
            .finish()
    }
}

impl NeonBranchClient {
    pub fn from_env() -> Option<Self> {
        let api_key = std::env::var("NEON_API_KEY")
            .ok()
            .filter(|s| !s.is_empty())?;
        let project_id = std::env::var("NEON_PROJECT_ID")
            .ok()
            .filter(|s| !s.is_empty())?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .ok()?;
        Some(Self {
            api_key,
            project_id,
            http,
        })
    }

    /// Provision a read-write endpoint and return its branch ID and optional connection URI.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_ephemeral_branch(
        &self,
        name: &str,
    ) -> Result<(String, Option<String>), DbError> {
        let url = format!(
            "https://console.neon.tech/api/v2/projects/{}/branches",
            self.project_id
        );
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&json!({
                "branch": { "name": name },
                "endpoints": [{ "type": "read_write" }]
            }))
            .send()
            .await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(DbError::External(format!(
                "Neon create_branch failed ({status}): {body}"
            )));
        }
        let branch_id = body
            .pointer("/branch/id")
            .and_then(Value::as_str)
            .ok_or_else(|| DbError::External("Neon response missing branch.id".into()))?
            .to_string();
        let conn_uri = body
            .pointer("/connection_uris/0/connection_uri")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        Ok((branch_id, conn_uri))
    }

    /// Request branch removal and report non-success responses to the caller.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn delete_branch(&self, branch_id: &str) -> Result<(), DbError> {
        let url = format!(
            "https://console.neon.tech/api/v2/projects/{}/branches/{}",
            self.project_id, branch_id
        );
        let resp = self
            .http
            .delete(&url)
            .bearer_auth(&self.api_key)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(DbError::External(format!(
                "Neon delete_branch failed ({})",
                resp.status()
            )));
        }
        Ok(())
    }

    /// Execute the proposal on a temporary branch and attempt cleanup even after a failed execution.
    /// Provisioning errors propagate directly. Execution errors are captured in the receipt.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn dry_run_migration(&self, statements: &[String]) -> Result<DryRunReceipt, DbError> {
        let start = Instant::now();
        let name = format!("specter-dryrun-{}", Uuid::now_v7().simple());
        let (branch_id, conn_uri) = self.create_ephemeral_branch(&name).await?;
        let outcome: Result<(), String> = if let Some(uri) = conn_uri {
            async {
                let branch_db = SpecterDb::connect(&uri, 1)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut conn = branch_db
                    .pool()
                    .acquire()
                    .await
                    .map_err(|e| e.to_string())?;
                for statement in statements {
                    execute_single(&mut conn, statement)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                drop(conn);
                drop(branch_db);
                Ok::<(), String>(())
            }
            .await
        } else {
            Err("Neon returned no connection URI".into())
        };
        if self.delete_branch(&branch_id).await.is_err() {
            tracing::warn!(branch_id = %branch_id, "temporary database branch cleanup failed");
        }
        let (passed, error) = match outcome {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        };
        Ok(DryRunReceipt {
            backend: "neon_ephemeral_branch".to_string(),
            branch_or_schema: branch_id,
            passed,
            elapsed_ms: start.elapsed().as_millis() as u64,
            error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    fn assert_send<T: Send>(_: T) {}

    #[test]
    fn dry_run_futures_are_send() {
        fn _check(db: &SpecterDb, neon: &NeonBranchClient, ddl: &[String]) {
            assert_send(dry_run_local_schema(db, ddl));
            assert_send(neon.dry_run_migration(ddl));
        }
    }
}
