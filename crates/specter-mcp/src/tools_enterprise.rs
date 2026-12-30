//! Implementations for the 10 Specter enterprise MCP tools.

use crate::SpecterMcpServer;
use crate::params_enterprise::{
    CodeGraphParams, VeilScanParams, RoadmapToolParams, RunCodingAgentParams,
    ReviewBoardParams, RunSecurityToolsParams, ServiceHubParams, TemplatesFrameworksParams,
    WorkOrderToolParams,
};
use serde_json::json;
use specter_analyzer::{
    analyze_knowledge_graph, discover_local_toolchain, run_local_security_scanners,
};
use specter_core::{
    builtin_industry_frameworks, builtin_modernization_templates,
    veil::{VeilMode, veil_process},
};
use specter_db::{NewService, NewWorkOrder};
use specter_llm::{CodingAgentRequest, run_review_board, run_work_order_agent};
use std::path::Path;
use uuid::Uuid;

impl SpecterMcpServer {
    pub(crate) async fn handle_code_graph(&self, p: CodeGraphParams) -> String {
        let target = p.path.unwrap_or_else(|| ".".into());
        let report = analyze_knowledge_graph(Path::new(&target));
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    pub(crate) async fn handle_discover_tools(&self) -> String {
        let report = discover_local_toolchain();
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    pub(crate) async fn handle_run_security_tools(&self, p: RunSecurityToolsParams) -> String {
        let target = p.path.unwrap_or_else(|| ".".into());
        let tools = p.tools.unwrap_or_default();
        let res = run_local_security_scanners(Path::new(&target), &tools);
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

    pub(crate) async fn handle_review_board(&self, p: ReviewBoardParams) -> String {
        let report = run_review_board(&p.stage, &p.artifact_json);
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    pub(crate) async fn handle_veil_scan(&self, p: VeilScanParams) -> String {
        let mode = VeilMode::parse(p.mode.as_deref().unwrap_or("reversible"));
        let res = veil_process(&p.text, mode);
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

    pub(crate) async fn handle_work_order(&self, p: WorkOrderToolParams) -> String {
        match p.action.as_str() {
            "prepare_commit" => {
                let code = p.code.unwrap_or_else(|| "WO-001".into()).to_ascii_uppercase();
                let title = p.title.unwrap_or_else(|| "Implement governed work order".into());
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
                    return json!({ "ok": false, "error": "valid project_id required" }).to_string();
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
                    return json!({ "ok": false, "error": "valid project_id required" }).to_string();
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
            other => json!({ "ok": false, "error": format!("unknown action '{other}'") }).to_string(),
        }
    }

    pub(crate) async fn handle_run_coding_agent(&self, p: RunCodingAgentParams) -> String {
        let res = run_work_order_agent(&CodingAgentRequest {
            runner: p.runner,
            story_code: p.story_code,
            prompt: p.prompt,
            repo_path: p.repo_path.unwrap_or_else(|| ".".into()),
            dry_run: !p.execute.unwrap_or(false),
        });
        serde_json::to_string_pretty(&res).unwrap_or_default()
    }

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
}
