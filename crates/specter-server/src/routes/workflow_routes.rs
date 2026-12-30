//! Enterprise project workflow REST routes: Work Orders, Semver App Context Snapshots,
//! Section Comments/Clarifications, Exports, Multi-Persona Review Board, Coding Agent,
//! Knowledge Graph, Score Compare/HTML Report, Local Security Scanner Bridge & Toolchain Discovery.

use crate::{ApiError, AppState, auth_ctx, rbac::require_writer};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_analyzer::{
    analyze_knowledge_graph, discover_local_toolchain, render_score_report_html,
    run_local_security_scanners, scan_repository,
};
use specter_core::compile_app_context;
use specter_db::{NewAgentRun, NewWorkOrder};
use specter_llm::{
    CodingAgentRequest, WorkOrderBatchNode, compute_batch_execution_layers, run_review_board,
    run_work_order_agent,
};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub(crate) struct CreateWorkOrderReq {
    artifact_id: Option<Uuid>,
    code: String,
    epic: Option<String>,
    title: String,
    description: Option<String>,
    priority: Option<String>,
    depends_on: Option<Value>,
    execution_layer: Option<i32>,
    acceptance_criteria: Option<Value>,
}

pub(crate) async fn list_work_orders(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let rows = state
        .db
        .list_work_orders(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "work_orders": rows })))
}

pub(crate) async fn create_work_order(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CreateWorkOrderReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let deps = req.depends_on.unwrap_or_else(|| json!([]));
    let ac = req.acceptance_criteria.unwrap_or_else(|| json!([]));
    let wo = state
        .db
        .create_work_order(
            &ctx,
            &NewWorkOrder {
                project_id,
                artifact_id: req.artifact_id,
                code: &req.code,
                epic: req.epic.as_deref().unwrap_or("Core"),
                title: &req.title,
                description: req.description.as_deref().unwrap_or(""),
                priority: req.priority.as_deref().unwrap_or("P1"),
                depends_on: &deps,
                execution_layer: req.execution_layer.unwrap_or(0),
                acceptance_criteria: &ac,
            },
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "work_order": wo }))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateWorkOrderStatusReq {
    status: String,
    branch_name: Option<String>,
    pr_url: Option<String>,
    commit_sha: Option<String>,
}

pub(crate) async fn update_work_order_status(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(work_order_id): Path<Uuid>,
    Json(req): Json<UpdateWorkOrderStatusReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let wo = state
        .db
        .update_work_order_status(
            &ctx,
            work_order_id,
            &req.status,
            req.branch_name.as_deref(),
            req.pr_url.as_deref(),
            req.commit_sha.as_deref(),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "work_order": wo })))
}

pub(crate) async fn batch_plan_work_orders(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let rows = state
        .db
        .list_work_orders(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let nodes: Vec<WorkOrderBatchNode> = rows
        .iter()
        .filter(|w| w.status != "completed" && w.status != "blocked")
        .map(|w| WorkOrderBatchNode {
            code: w.code.clone(),
            depends_on: w
                .depends_on
                .as_array()
                .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
        })
        .collect();
    let layers = compute_batch_execution_layers(&nodes);
    Ok(Json(json!({ "layers": layers, "actionable_count": nodes.len() })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateSnapshotReq {
    semver: Option<String>,
}

pub(crate) async fn list_snapshots(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let rows = state
        .db
        .list_app_context_snapshots(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "snapshots": rows })))
}

pub(crate) async fn create_snapshot(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CreateSnapshotReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let project = state
        .db
        .get_project(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let artifacts = state
        .db
        .list_artifacts(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let existing = state
        .db
        .list_app_context_snapshots(&ctx, project_id)
        .await
        .unwrap_or_default();
    let semver = req
        .semver
        .unwrap_or_else(|| format!("v1.0.{}", existing.len()));
    let ref_code = format!("REF-{:03}", existing.len() + 1);
    let snap = compile_app_context(&project, &artifacts)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let rec = state
        .db
        .create_app_context_snapshot(
            &ctx,
            project_id,
            &semver,
            &ref_code,
            &snap.snapshot_sha256,
            &serde_json::to_value(&snap).unwrap_or(json!({})),
            None,
        )
        .await
        .map_err(|e| ApiError(StatusCode::CONFLICT, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "snapshot": rec }))))
}

pub(crate) async fn fork_snapshot(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(snapshot_id): Path<Uuid>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let orig = state
        .db
        .get_app_context_snapshot(&ctx, snapshot_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let count = state
        .db
        .list_app_context_snapshots(&ctx, orig.project_id)
        .await
        .unwrap_or_default()
        .len();
    let rec = state
        .db
        .create_app_context_snapshot(
            &ctx,
            orig.project_id,
            &format!("{}-fork.{count}", orig.semver),
            &format!("REF-{:03}", count + 1),
            &orig.canonical_sha256,
            &orig.snapshot_json,
            Some(orig.id),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "snapshot": rec }))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateCommentReq {
    section_key: Option<String>,
    kind: Option<String>,
    body: String,
}

pub(crate) async fn list_comments(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let rows = state
        .db
        .list_section_comments(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "comments": rows })))
}

pub(crate) async fn create_comment(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
    Json(req): Json<CreateCommentReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let art = state
        .db
        .get_artifact(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let row = state
        .db
        .create_section_comment(
            &ctx,
            art.project_id,
            art.id,
            req.section_key.as_deref().unwrap_or("general"),
            req.kind.as_deref().unwrap_or("comment"),
            &req.body,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "comment": row }))))
}

pub(crate) async fn resolve_comment(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(comment_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let row = state
        .db
        .resolve_section_comment(&ctx, comment_id, true)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "comment": row })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ExportQuery {
    format: Option<String>,
}

pub(crate) async fn export_artifact(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
    Query(q): Query<ExportQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let art = state
        .db
        .get_artifact(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let fmt = q.format.as_deref().unwrap_or("md");
    match fmt {
        "json" => Ok((
            [(header::CONTENT_TYPE, "application/json")],
            serde_json::to_string_pretty(&art).unwrap_or_default(),
        )),
        "html" => {
            let title_esc = art.title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
            let esc = art.content_md.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            Ok((
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                format!("<!doctype html><html><body style='font-family:system-ui;max-width:860px;margin:2rem auto'><h1>{title_esc}</h1><pre style='white-space:pre-wrap'>{esc}</pre></body></html>"),
            ))
        }
        "csv" => Ok((
            [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
            format!("id,stage,version,status,title,sha256\n{},{},{},{},\"{}\",{}", art.id, art.stage, art.version, art.status, art.title.replace('"', "\"\""), art.content_sha256),
        )),
        _ => Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            art.content_md,
        )),
    }
}

pub(crate) async fn run_artifact_review_board(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let art = state
        .db
        .get_artifact(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let report = run_review_board(&art.stage, &art.content_json);
    Ok(Json(json!({ "review_board": report })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CodingAgentReqBody {
    work_order_id: Option<Uuid>,
    runner: String,
    story_code: String,
    prompt: String,
    repo_path: Option<String>,
    dry_run: Option<bool>,
}

pub(crate) async fn run_coding_agent_endpoint(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CodingAgentReqBody>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let input = CodingAgentRequest {
        runner: req.runner.clone(),
        story_code: req.story_code.clone(),
        prompt: req.prompt.clone(),
        repo_path: req.repo_path.unwrap_or_else(|| ".".into()),
        dry_run: req.dry_run.unwrap_or(true),
        use_worktree: false,
        verify_cmd: None,
        auto_commit: false,
        auto_pr: false,
        acp_command: None,
    };
    let result = run_work_order_agent(&input);
    let output_val = serde_json::to_value(&result).unwrap_or(json!({}));
    let input_val = json!({ "story_code": input.story_code, "dry_run": input.dry_run, "repo_path": input.repo_path });
    if let Err(e) = state
        .db
        .record_agent_run(
            &ctx,
            &NewAgentRun {
                project_id: Some(project_id),
                work_order_id: req.work_order_id,
                runner: &result.runner,
                mode: "single",
                status: &result.status,
                branch_name: Some(&result.branch_name),
                pr_url: None,
                input_json: &input_val,
                output_json: &output_val,
                duration_ms: result.duration_ms as i32,
                error_text: if result.stderr_excerpt.is_empty() { None } else { Some(&result.stderr_excerpt) },
            },
        )
        .await
    {
        tracing::warn!(%project_id, runner = %result.runner, error = %e, "failed to record agent run");
    }
    Ok(Json(json!({ "run": result })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct PathReq {
    path: Option<String>,
    tools: Option<Vec<String>>,
}

pub(crate) async fn get_knowledge_graph(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Query(q): Query<PathReq>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let target = PathBuf::from(q.path.unwrap_or_else(|| ".".into()));
    let report = tokio::task::spawn_blocking(move || analyze_knowledge_graph(&target))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "graph": report })))
}

pub(crate) async fn run_local_code_scan(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Json(req): Json<PathReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let target = PathBuf::from(req.path.unwrap_or_else(|| ".".into()));
    let tools = req.tools.unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || run_local_security_scanners(&target, &tools))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "scan": res })))
}

pub(crate) async fn get_scan_report_html(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Query(q): Query<PathReq>,
) -> Result<impl IntoResponse, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let target = PathBuf::from(q.path.unwrap_or_else(|| ".".into()));
    let report = tokio::task::spawn_blocking(move || scan_repository(&target))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "text/html; charset=utf-8")], render_score_report_html(&report)))
}

pub(crate) async fn compare_scans(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let scans = state
        .db
        .list_repo_scans(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if scans.len() < 2 {
        return Ok(Json(json!({ "comparable": false, "message": "Need at least 2 scans to compare." })));
    }
    let latest = &scans[0];
    let prev = &scans[1];
    let dummy_compare = json!({
        "comparable": true,
        "previous_score": prev.overall_score,
        "current_score": latest.overall_score,
        "delta": ((latest.overall_score - prev.overall_score) * 10.0).round() / 10.0,
        "previous_grade": prev.nist_grade,
        "current_grade": latest.nist_grade,
        "previous_scanned_at": prev.scanned_at,
        "current_scanned_at": latest.scanned_at,
    });
    Ok(Json(dummy_compare))
}

pub(crate) async fn list_local_tools(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let report = tokio::task::spawn_blocking(discover_local_toolchain)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "toolchain": report })))
}
