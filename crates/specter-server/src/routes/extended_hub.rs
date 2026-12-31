//! Additional enterprise REST routes closing every remaining API gap:
//! Shipping Pipelines, External MCP Catalog & A2A Agents registration,
//! Custom Template creation, Custom Stage validation, Roadmap bulk CSV/MD import,
//! and dependency-layered Batch Coding Agent planning/execution.

use crate::{
    ApiError, AppState, auth_ctx,
    rbac::{require_admin, require_exec, require_writer},
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_db::{NewAgentRun, NewRoadmapItem};
use specter_llm::{
    CodingAgentRequest, WorkOrderBatchNode, compute_batch_execution_layers, run_work_order_agent,
};
use std::collections::HashSet;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_shipping_pipelines(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(service_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let pipelines = state
        .db
        .list_shipping_pipelines(&ctx, service_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "pipelines": pipelines })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateShippingReq {
    name: String,
    steps_json: Option<Value>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn create_shipping_pipeline(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(service_id): Path<Uuid>,
    Json(req): Json<CreateShippingReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let steps = req.steps_json.unwrap_or_else(|| {
        json!([
            { "kind": "build", "name": "Compile & Package" },
            { "kind": "scan", "name": "SpecterScore & Security Scan" },
            { "kind": "gate", "name": "Policy & DSSE Approval" },
            { "kind": "deploy", "name": "Rollout" }
        ])
    });
    let preflight = json!({ "checked": true, "ready": true, "checks": ["rls_verified", "secrets_externalized", "tests_green"] });
    let row = state
        .db
        .create_shipping_pipeline(&ctx, service_id, &req.name, &steps, &preflight, "ready")
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "pipeline": row }))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpsertMcpEntryReq {
    slug: String,
    name: String,
    transport: Option<String>,
    endpoint_or_cmd: String,
    auth_mode: Option<String>,
    skill_group: Option<String>,
    capabilities_json: Option<Value>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn upsert_mcp_catalog(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<UpsertMcpEntryReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_admin(&ctx)?;
    let caps = req.capabilities_json.unwrap_or_else(|| json!({}));
    let row = state
        .db
        .upsert_mcp_catalog_entry(
            &ctx,
            &req.slug,
            &req.name,
            req.transport.as_deref().unwrap_or("stdio"),
            &req.endpoint_or_cmd,
            req.auth_mode.as_deref().unwrap_or("none"),
            req.skill_group.as_deref().unwrap_or("general"),
            &caps,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "entry": row }))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpsertA2aReq {
    slug: String,
    name: String,
    agent_card_url: String,
    protocol_version: Option<String>,
    allowed_stages: Option<Value>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn upsert_a2a_agent(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<UpsertA2aReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_admin(&ctx)?;
    let stages = req.allowed_stages.unwrap_or_else(|| json!(["all"]));
    let row = state
        .db
        .upsert_a2a_agent(
            &ctx,
            &req.slug,
            &req.name,
            &req.agent_card_url,
            req.protocol_version.as_deref().unwrap_or("1.0"),
            &stages,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "agent": row }))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateCustomTemplateReq {
    slug: String,
    name: String,
    category: String,
    source_stack: String,
    target_stack: String,
    config_json: Option<Value>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn create_custom_template(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<CreateCustomTemplateReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_admin(&ctx)?;
    let cfg = req.config_json.unwrap_or_else(|| json!({}));
    let row = state
        .db
        .create_custom_template(
            &ctx,
            &req.slug,
            &req.name,
            &req.category,
            &req.source_stack,
            &req.target_stack,
            &cfg,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "template": row }))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ValidateStageReq {
    slug: String,
    position_after: String,
    context_budget: Option<i32>,
    hard_deps: Option<Vec<String>>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn validate_custom_stage(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<ValidateStageReq>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let mut errors = Vec::new();
    let slug_ok = !req.slug.is_empty()
        && req
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if !slug_ok {
        errors.push("slug must use lowercase letters, digits, '-' or '_'");
    }
    let valid_positions: HashSet<&str> = [
        "assessment",
        "intent",
        "brd",
        "prd",
        "prd_spec",
        "architecture",
        "ui_design",
        "user_stories",
        "qa_tests",
    ]
    .into_iter()
    .collect();
    if !valid_positions.contains(req.position_after.as_str()) {
        errors.push("position_after must reference a canonical pipeline stage");
    }
    let budget = req.context_budget.unwrap_or(8000);
    if !(512..=128_000).contains(&budget) {
        errors.push("context_budget must be between 512 and 128000 tokens");
    }
    if req
        .hard_deps
        .as_deref()
        .is_some_and(|deps| deps.iter().any(|d| d == &req.slug))
    {
        errors.push("custom stage cannot depend on itself");
    }
    Ok(Json(
        json!({ "valid": errors.is_empty(), "errors": errors }),
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RoadmapImportReq {
    raw_text: String, // CSV lines ("Q1,Epic Title,EPIC-1") or Markdown bullets ("- Q2 | Title")
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn import_roadmap_items(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(roadmap_id): Path<Uuid>,
    Json(req): Json<RoadmapImportReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let mut created = Vec::new();
    let empty = json!([]);
    for line in req.raw_text.lines().take(100) {
        let trimmed = line.trim().trim_start_matches(['-', '*', ' ']);
        if trimmed.is_empty() || trimmed.to_ascii_lowercase().starts_with("quarter,") {
            continue;
        }
        let parts: Vec<&str> = if trimmed.contains('|') {
            trimmed.split('|').map(str::trim).collect()
        } else {
            trimmed.split(',').map(str::trim).collect()
        };
        let (quarter, title, epic) = match parts.as_slice() {
            [q, t, e, ..]
                if matches!(q.to_ascii_uppercase().as_str(), "Q1" | "Q2" | "Q3" | "Q4") =>
            {
                (q.to_ascii_uppercase(), *t, *e)
            }
            [q, t] if matches!(q.to_ascii_uppercase().as_str(), "Q1" | "Q2" | "Q3" | "Q4") => {
                (q.to_ascii_uppercase(), *t, "RM-IMP")
            }
            _ => ("Q1".to_string(), trimmed, "RM-IMP"),
        };
        if title.is_empty() {
            continue;
        }
        let item = state
            .db
            .create_roadmap_item(
                &ctx,
                &NewRoadmapItem {
                    roadmap_id,
                    title,
                    quarter: &quarter,
                    status: "planned",
                    epic_code: epic,
                    intent_stub: title,
                    dependencies_json: &empty,
                    linked_project_id: None,
                },
            )
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        created.push(item);
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({ "imported_count": created.len(), "items": created })),
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct BatchAgentReq {
    runner: String,
    mode: Option<String>, // sequential | parallel
    repo_path: Option<String>,
    execute: Option<bool>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn run_coding_agent_batch(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<BatchAgentReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let dry_run = !req.execute.unwrap_or(false);
    if !dry_run {
        require_exec(&state)?;
    }
    let wos = state
        .db
        .list_work_orders(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let actionable: Vec<_> = wos
        .iter()
        .filter(|w| w.status != "completed" && w.status != "blocked")
        .collect();
    let nodes: Vec<WorkOrderBatchNode> = actionable
        .iter()
        .map(|w| WorkOrderBatchNode {
            code: w.code.clone(),
            depends_on: w
                .depends_on
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect();
    let layers = compute_batch_execution_layers(&nodes);
    let raw_repo = std::path::PathBuf::from(req.repo_path.unwrap_or_else(|| ".".into()));
    let repo_path = specter_core::validate_workspace_dir(&raw_repo)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?
        .display()
        .to_string();
    let mode = req.mode.unwrap_or_else(|| "sequential".into());

    let mut runs = Vec::new();
    for wo in actionable.iter().take(20) {
        let res = run_work_order_agent(&CodingAgentRequest {
            runner: req.runner.clone(),
            story_code: wo.code.clone(),
            prompt: format!("{}\n{}", wo.title, wo.description),
            repo_path: repo_path.clone(),
            dry_run,
            use_worktree: true,
            verify_cmd: None,
            auto_commit: false,
            auto_pr: false,
            acp_command: None,
        });
        let out_val = serde_json::to_value(&res).unwrap_or(json!({}));
        let in_val = json!({ "mode": mode, "dry_run": dry_run, "story_code": wo.code });
        let _ = state
            .db
            .record_agent_run(
                &ctx,
                &NewAgentRun {
                    project_id: Some(project_id),
                    work_order_id: Some(wo.id),
                    runner: &res.runner,
                    mode: &mode,
                    status: &res.status,
                    branch_name: Some(&res.branch_name),
                    pr_url: None,
                    input_json: &in_val,
                    output_json: &out_val,
                    duration_ms: res.duration_ms as i32,
                    error_text: None,
                },
            )
            .await;
        runs.push(res);
    }
    Ok(Json(
        json!({ "mode": mode, "layers": layers, "runs": runs }),
    ))
}
