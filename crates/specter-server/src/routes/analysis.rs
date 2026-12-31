use crate::{ApiError, AppState, auth_ctx, rbac::require_writer};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_analyzer::rehearsal_statements;
use specter_analyzer::{SqlDialectKind, build_migration_pipeline_summary, scan_repository};
use specter_db::neon::dry_run_local_schema;
use std::path::PathBuf;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_scans(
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
    Ok(Json(json!({ "scans": scans })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RunScanReq {
    path: String,
    commit_sha: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn run_scan(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<RunScanReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let report = super::run_blocking(move || scan_repository(&PathBuf::from(req.path)))
        .await?
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    tracing::info!(
        files = report.metrics.files_scanned,
        findings = report.findings.len(),
        score = report.overall_score,
        "repository scan complete"
    );
    let mut metrics_val = serde_json::to_value(&report.metrics).unwrap_or(json!({}));
    if let Some(map) = metrics_val.as_object_mut() {
        map.insert("maturity_tier".into(), json!(report.maturity_tier));
        map.insert(
            "health_dimensions".into(),
            serde_json::to_value(&report.health_dimensions).unwrap_or(json!({})),
        );
        map.insert(
            "nist_csf".into(),
            serde_json::to_value(&report.nist_csf).unwrap_or(json!({})),
        );
        map.insert(
            "pqc_findings".into(),
            serde_json::to_value(&report.pqc_findings).unwrap_or(json!([])),
        );
        map.insert(
            "roadmap".into(),
            serde_json::to_value(&report.roadmap).unwrap_or(json!({})),
        );
    }
    let row = state
        .db
        .record_repo_scan(
            &ctx,
            project_id,
            &report.repo_path,
            req.commit_sha.as_deref(),
            report.overall_score,
            &report.nist_grade,
            &serde_json::to_value(&report.dimensions).unwrap_or(json!({})),
            &serde_json::to_value(&report.findings).unwrap_or(json!([])),
            &metrics_val,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "scan": row, "report": report })),
    ))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_db_plans(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let plans = state
        .db
        .list_db_migration_plans(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "plans": plans })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateDbPlanReq {
    sql: String,
    source_dialect: Option<String>,
    mode: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn create_db_plan(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CreateDbPlanReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let dialect = SqlDialectKind::parse(req.source_dialect.as_deref().unwrap_or("postgres"));
    let mode = req.mode.as_deref().unwrap_or("schema_only");
    let pipeline = build_migration_pipeline_summary(&req.sql, dialect, mode)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    let plan = &pipeline.plan;
    let row = state
        .db
        .record_db_migration_plan(
            &ctx,
            project_id,
            &plan.source_dialect,
            &plan.target_dialect,
            &serde_json::to_value(&plan.schema).unwrap_or(json!({})),
            &serde_json::to_value(&plan.risks).unwrap_or(json!([])),
            &plan.generated_ddl,
            &plan.rollback_ddl,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "plan": row, "details": plan, "pipeline": pipeline })),
    ))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn run_db_dry_run(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(plan_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let plan = state
        .db
        .get_db_migration_plan(&ctx, plan_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;

    let statements = rehearsal_statements(&plan.generated_ddl)
        .map_err(|e| ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()))?;
    let receipt = if let Some(ref neon) = state.neon {
        neon.dry_run_migration(&statements)
            .await
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?
    } else {
        dry_run_local_schema(&state.db, &statements)
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };

    let status = if receipt.passed { "passed" } else { "failed" };
    let updated = state
        .db
        .update_db_dry_run(
            &ctx,
            plan_id,
            status,
            Some(&receipt.branch_or_schema),
            &serde_json::to_value(&receipt).unwrap_or(json!({})),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "plan": updated, "receipt": receipt })))
}
