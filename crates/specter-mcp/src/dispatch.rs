//! One policy boundary for CLI, MCP, REST and authenticated automation.
use serde_json::json;
use specter_core::{Role, TenantContext, validate_workspace_dir};
use specter_db::SpecterDb;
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
        let approval = db
            .approved_dispatch(self.ctx.org_id, project, &req.story_code)
            .await
            .map_err(|_| {
                tracing::warn!(?expected, "dispatch authorization failed");
                "work order not approved or blocked"
            })?;
        let (order_id, revision, ref reviewed) = approval;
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
        let run_id = db
            .reserve_agent_run(
                self.ctx,
                project,
                &req.story_code,
                &approval,
                &runner,
                self.mode,
            )
            .await
            .map_err(|_| {
                tracing::error!(%order_id, "agent run reservation failed");
                "could not reserve approved revision; worker not launched"
            })?;
        tracing::info!(%order_id, %run_id, %runner, "starting isolated work order");
        // A transport timeout drops only the JoinHandle. Runtime shutdown or
        // storage failure leaves the committed reservation visibly incomplete.
        let db = db.clone();
        let ctx = self.ctx.clone();
        let parent = tracing::Span::current();
        let worker =
            tokio::task::spawn_blocking(move || parent.in_scope(|| run_work_order_agent(&req)));
        tokio::spawn(finalize(db, ctx, run_id, worker))
            .await
            .map_err(|_| "run supervisor interrupted; inspect evidence before retrying")?
    }
}

async fn finalize(
    db: SpecterDb,
    ctx: TenantContext,
    run_id: Uuid,
    worker: tokio::task::JoinHandle<CodingAgentResult>,
) -> Result<CodingAgentResult, String> {
    let result = worker.await.map(|mut result| {
        if result.status == "succeeded" && result.verification_passed != Some(true) {
            result.status = "unverified".into();
        }
        result.command_preview.clear();
        result.stdout_excerpt.clear();
        result.stderr_excerpt.clear();
        result
    });
    let (status, branch, elapsed, output) = match &result {
        Ok(r) => {
            // Store only the receipt directory identifier, not local paths,
            // prompts, command arguments, or process output.
            let recovery_id = r
                .recovery_path
                .as_deref()
                .and_then(|p| Path::new(p).parent()?.file_name()?.to_str());
            (
                r.status.as_str(),
                Some(r.branch_name.as_str()),
                r.duration_ms,
                json!({"status":r.status,"verification_passed":r.verification_passed,"recovery_id":recovery_id}),
            )
        }
        Err(_) => ("interrupted", None, 0, json!({"status":"interrupted"})),
    };
    db.finish_agent_run(&ctx, run_id, status, branch, elapsed, &output)
        .await
        .map_err(|_| {
            tracing::error!(%run_id, "agent run evidence write failed");
            "run finished but recording evidence failed; inspect recovery before retrying"
        })?;
    tracing::info!(%run_id, %status, elapsed_ms = elapsed, "run recorded");
    result.map_err(|_| "worker interrupted".into())
}
