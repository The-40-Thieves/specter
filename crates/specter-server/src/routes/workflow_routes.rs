//! Project workflow REST routes: Work Orders, Semver App Context Snapshots,
//! Section Comments/Clarifications, and Artifact Exports.
//! Review Board, Coding Agent, Knowledge Graph, Scan Bridge & Local Tools live in `workbench_routes.rs`.

use crate::{ApiError, AppState, auth_ctx, rbac::require_writer};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_core::{compile_app_context, escape_html};
use specter_db::{DbError, LinearDraft, NewWorkOrder};
use specter_llm::{WorkOrderBatchNode, compute_batch_execution_layers};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum CreateWorkOrderReq {
    Linear(LinearDraft),
    Manual(ManualWorkOrder),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ManualWorkOrder {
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

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_work_orders(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let rows = state
        .db
        .work_order_details(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "work_orders": rows })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn create_work_order(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CreateWorkOrderReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let req = match req {
        CreateWorkOrderReq::Linear(draft) => {
            let wo = state
                .db
                .import_linear(&ctx, project_id, &draft)
                .await
                .map_err(review_error)?;
            return Ok((StatusCode::CREATED, Json(json!({ "work_order": wo }))));
        }
        CreateWorkOrderReq::Manual(req) => req,
    };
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
        .map_err(review_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "work_order": wo }))))
}

fn review_error(err: DbError) -> ApiError {
    match err {
        DbError::Conflict(message) => ApiError(StatusCode::CONFLICT, message),
        DbError::NotFound(message) => ApiError(StatusCode::NOT_FOUND, message),
        _ => ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "work order operation failed".into(),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApprovalReq {
    revision: Uuid,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn approve_work_order(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<ApprovalReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let wo = state
        .db
        .approve_work_order(&ctx, id, req.revision)
        .await
        .map_err(review_error)?;
    Ok(Json(json!({"work_order":wo})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateWorkOrderStatusReq {
    status: String,
    branch_name: Option<String>,
    pr_url: Option<String>,
    commit_sha: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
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
        .map_err(review_error)?;
    Ok(Json(json!({ "work_order": wo })))
}

#[tracing::instrument(level = "trace", skip_all)]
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
        .filter(|w| !matches!(w.status.as_str(), "completed" | "blocked" | "in_review"))
        .map(|w| WorkOrderBatchNode {
            code: w.code.clone(),
            depends_on: w
                .depends_on
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect();
    let layers = compute_batch_execution_layers(&nodes);
    Ok(Json(
        json!({ "layers": layers, "actionable_count": nodes.len() }),
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateSnapshotReq {
    semver: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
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

#[tracing::instrument(level = "trace", skip_all)]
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
    match q.format.as_deref().unwrap_or("md") {
        "json" => Ok((
            [(header::CONTENT_TYPE, "application/json")],
            serde_json::to_string_pretty(&art).unwrap_or_default(),
        )),
        "html" => Ok((
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            format!(
                "<!doctype html><html><body style='font-family:system-ui;max-width:860px;margin:2rem auto'><h1>{}</h1><pre style='white-space:pre-wrap'>{}</pre></body></html>",
                escape_html(&art.title),
                escape_html(&art.content_md)
            ),
        )),
        "csv" => Ok((
            [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
            format!(
                "id,stage,version,status,title,sha256\n{},{},{},{},\"{}\",{}",
                art.id,
                art.stage,
                art.version,
                art.status,
                art.title.replace('"', "\"\""),
                art.content_sha256
            ),
        )),
        _ => Ok((
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            art.content_md,
        )),
    }
}
