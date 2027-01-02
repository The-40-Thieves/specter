//! Modular HTTP route registration for Specter API v1.

mod analysis;
mod connectors;
mod diagnostics;
mod enterprise_hub;
mod extended_hub;
mod governance;
mod pipeline;
mod projects;
mod vmcp_routes;
mod workbench_routes;
mod workflow_routes;

use crate::AppState;
use axum::{
    Router,
    routing::{get, post},
};

/// Carry the request span onto the blocking pool, where the async task's
/// thread-local trace context would otherwise be absent.
/// Keep domain errors inside T so each route can choose the HTTP response.
async fn run_blocking<T: Send + 'static>(
    operation: impl FnOnce() -> T + Send + 'static,
) -> Result<T, crate::ApiError> {
    let parent = tracing::Span::current();
    tokio::task::spawn_blocking(move || parent.in_scope(operation))
        .await
        .map_err(|err| {
            tracing::error!(
                panicked = err.is_panic(),
                "Blocking operation did not complete"
            );
            crate::ApiError(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Worker unavailable".into(),
            )
        })
}

pub(crate) fn api_router(state: AppState) -> Router {
    Router::new()
        // Health, OAuth 2.1 RFC 9728 metadata, Auth & Projects
        .route("/api/v1/health", get(projects::health))
        .route(
            "/.well-known/oauth-protected-resource",
            get(projects::oauth_protected_resource),
        )
        .route("/api/v1/auth/me", get(projects::auth_me))
        .route(
            "/api/v1/projects",
            get(projects::list_projects).post(projects::create_project),
        )
        .route("/api/v1/projects/{id}", get(projects::get_project))
        // Pipeline, RTM, Policy Evaluation, Passkey Challenge & Gate Approval
        .route(
            "/api/v1/projects/{id}/artifacts",
            get(pipeline::list_artifacts),
        )
        .route(
            "/api/v1/projects/{id}/artifacts/generate",
            post(pipeline::generate_stage),
        )
        .route("/api/v1/projects/{id}/rtm", get(pipeline::list_rtm))
        .route(
            "/api/v1/projects/{id}/context",
            get(pipeline::get_app_context),
        )
        .route(
            "/api/v1/projects/{id}/approvals",
            get(pipeline::list_approvals),
        )
        .route(
            "/api/v1/artifacts/{id}/select-option",
            post(pipeline::select_option),
        )
        .route(
            "/api/v1/artifacts/{id}/evaluate-policy",
            post(pipeline::evaluate_artifact_policy),
        )
        .route(
            "/api/v1/artifacts/{id}/gate/challenge",
            post(pipeline::create_gate_challenge),
        )
        .route("/api/v1/artifacts/{id}/gate", post(pipeline::decide_gate))
        // Modernization Scans & DB Migration Planner
        .route(
            "/api/v1/projects/{id}/scans",
            get(analysis::list_scans).post(analysis::run_scan),
        )
        .route(
            "/api/v1/projects/{id}/db-migrations",
            get(analysis::list_db_plans).post(analysis::create_db_plan),
        )
        .route(
            "/api/v1/db-migrations/{id}/dry-run",
            post(analysis::run_db_dry_run),
        )
        // Governance, Policies, Ledger, Passkeys & Delivery Provenance
        .route("/api/v1/policies", get(governance::list_policies))
        .route(
            "/api/v1/policies/evaluate",
            post(governance::evaluate_raw_policy),
        )
        .route("/api/v1/ledger", get(governance::list_ledger))
        .route("/api/v1/ledger/verify", get(governance::verify_ledger))
        .route(
            "/api/v1/provenance/verify",
            post(governance::verify_envelope),
        )
        .route(
            "/api/v1/auth/passkeys",
            get(governance::list_passkeys).post(governance::register_passkey),
        )
        .route(
            "/api/v1/projects/{id}/provenance/commits",
            get(governance::list_commit_provenance).post(governance::record_commit_provenance),
        )
        // Connectors, External Links, MCP Apps & Webhooks
        .route(
            "/api/v1/connectors",
            get(connectors::list_connectors).post(connectors::upsert_connector),
        )
        .route(
            "/api/v1/projects/{id}/external-links",
            get(connectors::list_external_links),
        )
        .route(
            "/api/v1/projects/{id}/sync/github",
            post(connectors::sync_github),
        )
        .route(
            "/api/v1/projects/{id}/sync/linear",
            post(connectors::sync_linear),
        )
        .route(
            "/api/v1/projects/{id}/sync/jira",
            post(connectors::sync_jira),
        )
        .route(
            "/api/v1/projects/{id}/sync/gitlab",
            post(connectors::sync_gitlab),
        )
        .route(
            "/api/v1/projects/{id}/notify/slack",
            post(connectors::notify_slack),
        )
        .route("/api/v1/llm/status", get(connectors::llm_status))
        .route("/api/v1/mcp-apps/{name}", get(connectors::serve_mcp_app))
        .route("/webhooks/github", post(connectors::webhook_github))
        .route("/webhooks/linear", post(connectors::webhook_linear))
        // Enterprise Workflow, Knowledge Graph, Review Board, Coding Agent & Local Tools
        .route(
            "/api/v1/projects/{id}/work-orders",
            get(workflow_routes::list_work_orders).post(workflow_routes::create_work_order),
        )
        .route(
            "/api/v1/work-orders/{id}/approve",
            post(workflow_routes::approve_work_order),
        )
        .route(
            "/api/v1/work-orders/{id}/status",
            post(workflow_routes::update_work_order_status),
        )
        .route(
            "/api/v1/projects/{id}/work-orders/batch-plan",
            post(workflow_routes::batch_plan_work_orders),
        )
        .route(
            "/api/v1/projects/{id}/snapshots",
            get(workflow_routes::list_snapshots).post(workflow_routes::create_snapshot),
        )
        .route(
            "/api/v1/snapshots/{id}/fork",
            post(workflow_routes::fork_snapshot),
        )
        .route(
            "/api/v1/artifacts/{id}/comments",
            get(workflow_routes::list_comments).post(workflow_routes::create_comment),
        )
        .route(
            "/api/v1/comments/{id}/resolve",
            post(workflow_routes::resolve_comment),
        )
        .route(
            "/api/v1/artifacts/{id}/export",
            get(workflow_routes::export_artifact),
        )
        .route(
            "/api/v1/artifacts/{id}/review-board",
            post(workbench_routes::run_artifact_review_board),
        )
        .route(
            "/api/v1/projects/{id}/automation/run",
            post(workbench_routes::run_coding_agent_endpoint),
        )
        .route(
            "/api/v1/projects/{id}/coding-agent/run",
            post(workbench_routes::run_coding_agent_endpoint),
        )
        .route(
            "/api/v1/projects/{id}/knowledge-graph",
            get(workbench_routes::get_knowledge_graph),
        )
        .route(
            "/api/v1/projects/{id}/code-scan",
            post(workbench_routes::run_local_code_scan),
        )
        .route(
            "/api/v1/projects/{id}/scans/report.html",
            get(workbench_routes::get_scan_report_html),
        )
        .route(
            "/api/v1/projects/{id}/scans/compare",
            get(workbench_routes::compare_scans),
        )
        .route(
            "/api/v1/tools/local",
            get(workbench_routes::list_local_tools),
        )
        // Enterprise Hub: Services, Cloud Blueprint, Teams, Roadmap, KB, Templates, Stages, SpecterVeil
        .route(
            "/api/v1/services",
            get(enterprise_hub::list_services).post(enterprise_hub::create_service),
        )
        .route(
            "/api/v1/services/{id}/infra-blueprint",
            post(enterprise_hub::create_infra_blueprint_plan),
        )
        .route(
            "/api/v1/services/{id}/shipping",
            get(extended_hub::list_shipping_pipelines).post(extended_hub::create_shipping_pipeline),
        )
        .route(
            "/api/v1/projects/{id}/coding-agent/batch",
            post(extended_hub::run_coding_agent_batch),
        )
        .route(
            "/api/v1/teams",
            get(enterprise_hub::list_teams).post(enterprise_hub::create_team),
        )
        .route(
            "/api/v1/roadmaps",
            get(enterprise_hub::list_roadmaps).post(enterprise_hub::create_roadmap),
        )
        .route(
            "/api/v1/roadmaps/{id}/items",
            get(enterprise_hub::list_roadmap_items).post(enterprise_hub::create_roadmap_item),
        )
        .route(
            "/api/v1/roadmaps/{id}/import",
            post(extended_hub::import_roadmap_items),
        )
        .route(
            "/api/v1/kb",
            get(enterprise_hub::list_kb).post(enterprise_hub::create_kb),
        )
        .route(
            "/api/v1/templates",
            get(enterprise_hub::list_templates).post(extended_hub::create_custom_template),
        )
        .route("/api/v1/frameworks", get(enterprise_hub::list_frameworks))
        .route(
            "/api/v1/custom-policies",
            get(enterprise_hub::list_custom_policies).post(enterprise_hub::create_custom_policy),
        )
        .route(
            "/api/v1/custom-stages",
            get(enterprise_hub::list_custom_stages).post(enterprise_hub::create_custom_stage),
        )
        .route(
            "/api/v1/custom-stages/validate",
            post(extended_hub::validate_custom_stage),
        )
        .route(
            "/api/v1/mcp-catalog",
            get(enterprise_hub::list_mcp_catalog).post(extended_hub::upsert_mcp_catalog),
        )
        .route(
            "/api/v1/a2a-agents",
            get(enterprise_hub::list_a2a_agents).post(extended_hub::upsert_a2a_agent),
        )
        .route("/api/v1/agent-runs", get(enterprise_hub::list_agent_runs))
        .route(
            "/api/v1/settings/tenant",
            get(enterprise_hub::get_tenant_settings).post(enterprise_hub::update_tenant_settings),
        )
        .route("/api/v1/veil/logs", get(diagnostics::list_veil_logs))
        .route("/api/v1/veil/inspect", post(diagnostics::inspect_veil))
        .route("/api/v1/analytics/insights", get(diagnostics::get_insights))
        .route(
            "/api/v1/connectors/catalog",
            get(diagnostics::get_connector_catalog),
        )
        .route(
            "/api/v1/integrations/ide-configs",
            get(diagnostics::get_ide_configs),
        )
        // Virtual MCP Gateway (vMCP), Symbol Graph (+SCIP), Refactoring Recipes & agent-decision/v0.1
        .route("/api/v1/vmcp/servers", get(vmcp_routes::list_vmcp_servers))
        .route("/api/v1/vmcp/tools", post(vmcp_routes::list_vmcp_tools))
        .route("/api/v1/vmcp/call", post(vmcp_routes::call_vmcp_tool))
        .route(
            "/api/v1/projects/{id}/symbol-graph",
            get(vmcp_routes::get_symbol_graph),
        )
        .route("/api/v1/recipes", get(vmcp_routes::list_recipes))
        .route(
            "/api/v1/projects/{id}/recipes/run",
            post(vmcp_routes::run_recipe),
        )
        .route(
            "/api/v1/provenance/agent-decision",
            post(vmcp_routes::sign_agent_decision_endpoint),
        )
        .route(
            "/api/v1/provenance/bundle/verify",
            post(vmcp_routes::verify_bundle_endpoint),
        )
        .with_state(state)
}
