//! One policy boundary for CLI, MCP, REST and authenticated automation.
use serde_json::json;
use specter_core::{Role, TenantContext, validate_workspace_dir};
use specter_db::{NewAgentRun, SpecterDb};
use specter_llm::{CodingAgentRequest, CodingAgentResult, run_work_order_agent};
use std::{env, path::Path};
use uuid::Uuid;

#[derive(Debug)]
pub struct Dispatch<'a> {
    pub db: Option<&'a SpecterDb>,
    pub ctx: &'a TenantContext,
    pub project: Option<Uuid>,
    pub mode: &'static str,
}

pub fn project_id() -> Result<Uuid, String> {
    env::var("SPECTER_AGENT_PROJECT_ID")
        .ok()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "set SPECTER_AGENT_PROJECT_ID for live dispatch".into())
}

fn constrain(
    req: &mut CodingAgentRequest,
    reviewed: String,
    runner: &str,
    root: &Path,
    verify: Vec<String>,
) -> Result<(), String> {
    if req.runner != runner
        || !matches!(
            runner,
            "claude" | "codex" | "hermes" | "grok" | "gemini" | "opencode-acp" | "gemini-acp"
        )
    {
        return Err("runner not permitted".into());
    }
    if req.auto_commit
        || req.auto_pr
        || req.acp_command.is_some()
        || req.verify_cmd.as_ref().is_some_and(|v| v != &verify)
    {
        return Err("execution overrides and publication are not permitted".into());
    }
    if reviewed.trim().is_empty() || verify.first().is_none_or(|s| s.trim().is_empty()) {
        return Err("reviewed task and verification required".into());
    }
    if !root.is_absolute()
        || validate_workspace_dir(root)? != validate_workspace_dir(Path::new(&req.repo_path))?
    {
        return Err("repository does not match project".into());
    }
    req.repo_path = root.display().to_string();
    req.prompt = reviewed;
    req.verify_cmd = Some(verify);
    req.use_worktree = true;
    Ok(())
}

impl Dispatch<'_> {
    pub async fn run(
        &self,
        req: CodingAgentRequest,
        expected: Option<Uuid>,
    ) -> Result<CodingAgentResult, String> {
        self.run_pinned(req, expected, None).await
    }

    #[tracing::instrument(skip_all, fields(mode = self.mode, project_id = ?self.project, dry_run = req.dry_run))]
    pub async fn run_pinned(
        &self,
        mut req: CodingAgentRequest,
        expected: Option<Uuid>,
        expected_revision: Option<Uuid>,
    ) -> Result<CodingAgentResult, String> {
        if self.ctx.actor_role == Role::Viewer {
            return Err("writer required".into());
        }
        validate_workspace_dir(Path::new(&req.repo_path))?;
        if req.dry_run {
            return Ok(run_work_order_agent(&req));
        }
        let project = project_id()?;
        if self.project != Some(project) {
            tracing::warn!("dispatch rejected outside configured project");
            return Err("project not enabled".into());
        }
        let db = self.db.ok_or("database required")?;
        let root = env::var("SPECTER_AGENT_REPO").map_err(|_| "project repository required")?;
        let runner = env::var("SPECTER_AGENT_RUNNER").map_err(|_| "project runner required")?;
        let verify = serde_json::from_str(
            &env::var("SPECTER_AGENT_VERIFY_JSON").map_err(|_| "verification required")?,
        )
        .map_err(|_| "invalid verifier argv")?;
        let (order_id, revision, reviewed) = db
            .approved_dispatch(self.ctx.org_id, project, &req.story_code)
            .await
            .map_err(|_| {
                tracing::warn!(?expected, "dispatch authorization failed");
                "work order not approved or blocked"
            })?;
        if expected.is_some_and(|id| id != order_id)
            || expected_revision.is_some_and(|r| r != revision)
        {
            return Err("work order or revision changed".into());
        }
        constrain(
            &mut req,
            reviewed.to_string(),
            &runner,
            Path::new(&root),
            verify,
        )?;
        let input = json!({"story_code":req.story_code,"isolated":true,"order_revision":revision,"reviewed_task":reviewed});
        tracing::info!(%order_id, %runner, "starting isolated work order");
        let parent = tracing::Span::current();
        let mut result =
            tokio::task::spawn_blocking(move || parent.in_scope(|| run_work_order_agent(&req)))
                .await
                .map_err(|_| {
                    tracing::error!(%order_id, "worker interrupted");
                    "worker interrupted"
                })?;
        if result.status == "succeeded" && result.verification_passed != Some(true) {
            result.status = "unverified".into();
        }
        result.command_preview.clear();
        result.stdout_excerpt.clear();
        result.stderr_excerpt.clear();
        db.record_agent_run(
            self.ctx,
            &NewAgentRun {
                project_id: Some(project),
                work_order_id: Some(order_id),
                runner: &runner,
                mode: self.mode,
                status: &result.status,
                branch_name: Some(&result.branch_name),
                pr_url: None,
                input_json: &input,
                output_json: &json!(result),
                duration_ms: i32::try_from(result.duration_ms).unwrap_or(i32::MAX),
                error_text: None,
            },
        )
        .await
        .map_err(|_| {
            tracing::error!(%order_id, "agent run evidence write failed");
            "run finished but recording evidence failed; inspect recovery before retrying"
        })?;
        tracing::info!(%order_id, status = %result.status, elapsed_ms = result.duration_ms, verified = ?result.verification_passed, "run recorded");
        Ok(result)
    }
}
