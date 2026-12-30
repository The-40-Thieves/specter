//! Implementations for the 10 Specter enterprise MCP tools.

use crate::SpecterMcpServer;
use crate::params_enterprise::{
    AttestAgentDecisionParams, CodeGraphParams, ReviewBoardParams, RoadmapToolParams,
    RunCodingAgentParams, RunRecipeParams, RunSecurityToolsParams, ServiceHubParams,
    SymbolGraphParams, SyncConnectorParams, TemplatesFrameworksParams, VeilScanParams,
    WorkOrderToolParams,
};
use serde_json::json;
use specter_analyzer::{
    analyze_knowledge_graph, analyze_symbol_graph, discover_local_toolchain,
    run_local_security_scanners, run_refactoring_recipe,
};
use specter_connectors::{notify_slack_or_dry_run, sync_gitlab_or_dry_run, sync_jira_or_dry_run};
use specter_core::{
    AgentDecisionInput, build_transparency_bundle, builtin_industry_frameworks,
    builtin_modernization_templates, sign_agent_decision_attestation, validate_workspace_dir,
    veil::{VeilMode, veil_process},
};
use specter_db::{NewService, NewWorkOrder};
use specter_llm::{CodingAgentRequest, run_review_board, run_work_order_agent};
use std::path::Path;
use uuid::Uuid;

impl SpecterMcpServer {
    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_code_graph(&self, p: CodeGraphParams) -> String {
        let target = p.path.unwrap_or_else(|| ".".into());
        let valid_target = match validate_workspace_dir(Path::new(&target)) {
            Ok(p) => p,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let report = analyze_knowledge_graph(&valid_target);
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_discover_tools(&self) -> String {
        let report = discover_local_toolchain();
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    pub(crate) async fn handle_run_security_tools(&self, p: RunSecurityToolsParams) -> String {
        let target = p.path.unwrap_or_else(|| ".".into());
        let valid_target = match validate_workspace_dir(Path::new(&target)) {
            Ok(p) => p,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let tools = p.tools.unwrap_or_default();
        let res = run_local_security_scanners(&valid_target, &tools);
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_review_board(&self, p: ReviewBoardParams) -> String {
        let report = run_review_board(&p.stage, &p.artifact_json);
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_veil_scan(&self, p: VeilScanParams) -> String {
        let mode = VeilMode::parse(p.mode.as_deref().unwrap_or("reversible"));
        let res = veil_process(&p.text, mode);
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_work_order(&self, p: WorkOrderToolParams) -> String {
        match p.action.as_str() {
            "prepare_commit" => {
                let code = p
                    .code
                    .unwrap_or_else(|| "WO-001".into())
                    .to_ascii_uppercase();
                let title = p
                    .title
                    .unwrap_or_else(|| "Implement governed work order".into());
                json!({
                    "branch": format!("specter/wo-{}", code.to_ascii_lowercase()),
                    "commit_message": format!("[{code}] {title}"),
                })
                .to_string()
            }
            "list" => {
                let Ok(db) = self.require_db() else {
                    return json!({ "ok": false, "error": "database not connected" }).to_string();
                };
                let Some(Ok(pid)) = p.project_id.as_deref().map(Uuid::parse_str) else {
                    return json!({ "ok": false, "error": "valid project_id required" })
                        .to_string();
                };
                match db.list_work_orders(&self.state.default_ctx, pid).await {
                    Ok(rows) => serde_json::to_string_pretty(&rows).unwrap_or_default(),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
                }
            }
            "create" => {
                let Ok(db) = self.require_db() else {
                    return json!({ "ok": false, "error": "database not connected" }).to_string();
                };
                let Some(Ok(pid)) = p.project_id.as_deref().map(Uuid::parse_str) else {
                    return json!({ "ok": false, "error": "valid project_id required" })
                        .to_string();
                };
                let empty = json!([]);
                match db
                    .create_work_order(
                        &self.state.default_ctx,
                        &NewWorkOrder {
                            project_id: pid,
                            artifact_id: None,
                            code: p.code.as_deref().unwrap_or("WO-001"),
                            epic: "Core",
                            title: p.title.as_deref().unwrap_or("Work Order"),
                            description: p.description.as_deref().unwrap_or(""),
                            priority: p.priority.as_deref().unwrap_or("P1"),
                            depends_on: &empty,
                            execution_layer: 0,
                            acceptance_criteria: &empty,
                        },
                    )
                    .await
                {
                    Ok(wo) => serde_json::to_string_pretty(&wo).unwrap_or_default(),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
                }
            }
            other => {
                json!({ "ok": false, "error": format!("unknown action '{other}'") }).to_string()
            }
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_run_coding_agent(&self, p: RunCodingAgentParams) -> String {
        let raw_repo = p.repo_path.unwrap_or_else(|| ".".into());
        let valid_repo = match validate_workspace_dir(Path::new(&raw_repo)) {
            Ok(p) => p,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let res = run_work_order_agent(&CodingAgentRequest {
            runner: p.runner,
            story_code: p.story_code,
            prompt: p.prompt,
            repo_path: valid_repo.display().to_string(),
            dry_run: !p.execute.unwrap_or(false),
            use_worktree: p.use_worktree.unwrap_or(false),
            verify_cmd: p.verify_cmd,
            auto_commit: p.auto_commit.unwrap_or(false),
            auto_pr: p.auto_pr.unwrap_or(false),
            acp_command: p.acp_command,
        });
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_service_hub(&self, p: ServiceHubParams) -> String {
        let Ok(db) = self.require_db() else {
            return json!({ "ok": false, "error": "database not connected" }).to_string();
        };
        match p.action.as_str() {
            "create" => {
                let empty_arr = json!([]);
                let empty_obj = json!({});
                match db
                    .create_service(
                        &self.state.default_ctx,
                        &NewService {
                            team_id: None,
                            slug: p.slug.as_deref().unwrap_or("new-service"),
                            name: p.name.as_deref().unwrap_or("New Service"),
                            description: "",
                            repo_urls: &empty_arr,
                            tech_spec_json: &empty_obj,
                            business_profile_json: &empty_obj,
                            cloud_provider: p.cloud_provider.as_deref().unwrap_or("gcp"),
                            monthly_cost_usd: 0.0,
                        },
                    )
                    .await
                {
                    Ok(s) => serde_json::to_string_pretty(&s).unwrap_or_default(),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
                }
            }
            _ => match db.list_services(&self.state.default_ctx).await {
                Ok(rows) => serde_json::to_string_pretty(&rows).unwrap_or_default(),
                Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
            },
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_templates_frameworks(&self, p: TemplatesFrameworksParams) -> String {
        let mut templates = builtin_modernization_templates();
        if let Some(cat) = p.category {
            let lower = cat.to_ascii_lowercase();
            templates.retain(|t| t.category.to_ascii_lowercase().contains(&lower));
        }
        json!({
            "templates_count": templates.len(),
            "templates": templates,
            "frameworks": builtin_industry_frameworks(),
        })
        .to_string()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_roadmap(&self, p: RoadmapToolParams) -> String {
        let Ok(db) = self.require_db() else {
            return json!({ "ok": false, "error": "database not connected" }).to_string();
        };
        match p.action.as_str() {
            "create" => match db
                .create_roadmap(
                    &self.state.default_ctx,
                    None,
                    p.name.as_deref().unwrap_or("2026 Roadmap"),
                    p.year.unwrap_or(2026),
                    "",
                )
                .await
            {
                Ok(rm) => serde_json::to_string_pretty(&rm).unwrap_or_default(),
                Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
            },
            _ => match db.list_roadmaps(&self.state.default_ctx).await {
                Ok(rows) => serde_json::to_string_pretty(&rows).unwrap_or_default(),
                Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
            },
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_sync_connector(&self, p: SyncConnectorParams) -> String {
        let provider = p.provider.trim().to_ascii_lowercase();
        let summary = p.title.as_deref().unwrap_or("Specter notification");
        let desc = p.body.as_deref().unwrap_or("");
        let out = match provider.as_str() {
            "jira" => sync_jira_or_dry_run(&p.target, summary, desc).await,
            "gitlab" => sync_gitlab_or_dry_run(&p.target).await,
            "slack" => notify_slack_or_dry_run(&p.target, summary).await,
            other => {
                return json!({ "ok": false, "error": format!("unsupported connector '{other}' (use jira, gitlab, or slack)") }).to_string();
            }
        };
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                return json!({ "ok": false, "provider": provider, "error": e.to_string() })
                    .to_string();
            }
        };

        if let (Some(db), Some(pid_str)) = (&self.state.db, &p.project_id)
            && let Ok(pid) = Uuid::parse_str(pid_str)
        {
            match db
                .record_external_link(
                    &self.state.default_ctx,
                    pid,
                    None,
                    &out.provider,
                    &out.external_id,
                    &out.external_url,
                    &out.status,
                )
                .await
            {
                Ok(link) => return json!({ "ok": true, "link": link }).to_string(),
                Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
            }
        }
        json!({ "ok": true, "provider": out.provider, "external_id": out.external_id, "external_url": out.external_url, "status": out.status }).to_string()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_symbol_graph(&self, p: SymbolGraphParams) -> String {
        let target = p.path.unwrap_or_else(|| ".".into());
        let valid_target = match validate_workspace_dir(Path::new(&target)) {
            Ok(p) => p,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let report = analyze_symbol_graph(&valid_target);
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_run_recipe(&self, p: RunRecipeParams) -> String {
        let target = p.path.unwrap_or_else(|| ".".into());
        let valid_target = match validate_workspace_dir(Path::new(&target)) {
            Ok(p) => p,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let res = run_refactoring_recipe(&valid_target, &p.recipe_id, !p.execute.unwrap_or(false));
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_attest_agent_decision(
        &self,
        p: AttestAgentDecisionParams,
    ) -> String {
        let raw_in = p.input_payload.unwrap_or_default();
        let shielded = veil_process(&raw_in, VeilMode::Reversible);
        let input_sha = specter_jcs::sha256_hex_bytes(shielded.transformed.as_bytes());
        let decision = p.policy_decision.unwrap_or_else(|| "allow".into());
        let input = AgentDecisionInput {
            org_id: self.state.default_ctx.org_id,
            agent_id: "specter-mcp".into(),
            delegated_principal: self.state.default_ctx.actor_id.clone(),
            actor_role: self.state.default_ctx.actor_role.as_str().to_string(),
            resource: p
                .resource
                .unwrap_or_else(|| format!("mcp://specter/{}", p.tool_name)),
            tool_name: p.tool_name,
            input_sha256: input_sha,
            output_sha256: None,
            policy_decision: decision,
            policy_bundle_sha256: None,
            veil_action: shielded.action.as_str().to_string(),
            trace_id: Uuid::now_v7().to_string(),
            decided_at: chrono::Utc::now(),
        };
        match sign_agent_decision_attestation(&self.state.signer, &input).and_then(|(env, sig)| {
            build_transparency_bundle(&env, "specter.local/mcp/v1", &[]).map(|b| (env, sig, b))
        }) {
            Ok((env, sig_hex, bundle)) => json!({
                "ok": true,
                "signature_hex": sig_hex,
                "attestation": env,
                "transparency_bundle": bundle,
            })
            .to_string(),
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        }
    }
}
