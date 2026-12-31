//! Workbench REST routes split from `workflow_routes.rs`:
//! Multi-Persona Review Board, Coding Agent endpoint, Knowledge Graph,
//! Local Code Scan, HTML Scan Report, Score Compare, and Local Toolchain discovery.

use crate::{
    ApiError, AppState, auth_ctx,
    rbac::{require_exec, require_writer},
};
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
use specter_core::validate_workspace_dir;
use specter_db::NewAgentRun;
use specter_llm::{CodingAgentRequest, run_review_board, run_work_order_agent};
use std::path::PathBuf;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn run_coding_agent_endpoint(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CodingAgentReqBody>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let dry_run = req.dry_run.unwrap_or(true);
    if !dry_run {
        require_exec(&state)?;
    }
    let raw_repo = PathBuf::from(req.repo_path.unwrap_or_else(|| ".".into()));
    let valid_repo =
        validate_workspace_dir(&raw_repo).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let input = CodingAgentRequest {
        runner: req.runner.clone(),
        story_code: req.story_code.clone(),
        prompt: req.prompt.clone(),
        repo_path: valid_repo.display().to_string(),
        dry_run,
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
                error_text: if result.stderr_excerpt.is_empty() {
                    None
                } else {
                    Some(&result.stderr_excerpt)
                },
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

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_knowledge_graph(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Query(q): Query<PathReq>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let raw_target = PathBuf::from(q.path.unwrap_or_else(|| ".".into()));
    let target =
        validate_workspace_dir(&raw_target).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let report = super::run_blocking(move || analyze_knowledge_graph(&target)).await?;
    tracing::info!(
        nodes = report.node_count,
        edges = report.edge_count,
        failed_rules = report
            .architecture_rules
            .iter()
            .filter(|r| r.status == "fail")
            .count(),
        warnings = report
            .architecture_rules
            .iter()
            .filter(|r| r.status == "warn")
            .count(),
        "knowledge graph complete"
    );
    Ok(Json(json!({ "graph": report })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn run_local_code_scan(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Json(req): Json<PathReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let raw_target = PathBuf::from(req.path.unwrap_or_else(|| ".".into()));
    let target =
        validate_workspace_dir(&raw_target).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let tools = req.tools.unwrap_or_default();
    let res = super::run_blocking(move || run_local_security_scanners(&target, &tools)).await?;
    Ok(Json(json!({ "scan": res })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_scan_report_html(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Query(q): Query<PathReq>,
) -> Result<impl IntoResponse, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let raw_target = PathBuf::from(q.path.unwrap_or_else(|| ".".into()));
    let target =
        validate_workspace_dir(&raw_target).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let report = super::run_blocking(move || scan_repository(&target))
        .await?
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        render_score_report_html(&report),
    ))
}

#[tracing::instrument(level = "trace", skip_all)]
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
        return Ok(Json(
            json!({ "comparable": false, "message": "Need at least 2 scans to compare." }),
        ));
    }
    let latest = &scans[0];
    let prev = &scans[1];
    Ok(Json(json!({
        "comparable": true,
        "previous_score": prev.overall_score,
        "current_score": latest.overall_score,
        "delta": ((latest.overall_score - prev.overall_score) * 10.0).round() / 10.0,
        "previous_grade": prev.nist_grade,
        "current_grade": latest.nist_grade,
        "previous_scanned_at": prev.scanned_at,
        "current_scanned_at": latest.scanned_at,
    })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_local_tools(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let report = super::run_blocking(discover_local_toolchain).await?;
    Ok(Json(json!({ "toolchain": report })))
}
