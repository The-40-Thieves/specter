mod github;

use crate::{ApiError, AppState, auth_ctx, rbac::require_admin, rbac::require_writer};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_connectors::{
    notify_slack_or_dry_run, sync_github_or_dry_run, sync_gitlab_or_dry_run, sync_jira_or_dry_run,
    sync_linear_or_dry_run, verify_hmac_sha256,
};
use specter_mcp::load_mcp_app_html;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_connectors(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let rows = state
        .db
        .list_connector_configs(&ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "connectors": rows })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpsertConnectorReq {
    provider: String,
    config_json: Option<Value>,
    secret_ref: Option<String>,
    enabled: Option<bool>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn upsert_connector(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<UpsertConnectorReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_admin(&ctx)?;
    let sealed_ref: Option<String> = match req
        .secret_ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw)
            if raw.starts_with("enc:v1:")
                || raw.starts_with("env:")
                || raw.starts_with("gcp-sm:")
                || raw.starts_with("vault:") =>
        {
            Some(raw.to_string())
        }
        Some(raw) => Some(
            state
                .vault
                .seal(&ctx.org_id.to_string(), raw)
                .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?,
        ),
        None => None,
    };
    let row = state
        .db
        .upsert_connector_config(
            &ctx,
            req.provider.trim(),
            &req.config_json.unwrap_or(json!({})),
            sealed_ref.as_deref(),
            req.enabled.unwrap_or(true),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!(row)))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_external_links(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let links = state
        .db
        .list_external_links(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "links": links })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SyncGitHubReq {
    owner: String,
    repo: String,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn sync_github(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncGitHubReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let out = sync_github_or_dry_run(&req.owner, &req.repo)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let link = state
        .db
        .record_external_link(
            &ctx,
            project_id,
            None,
            &out.provider,
            &out.external_id,
            &out.external_url,
            &out.status,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SyncLinearReq {
    team_id: String,
    title: String,
    description: Option<String>,
    artifact_id: Option<Uuid>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn sync_linear(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncLinearReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let out = sync_linear_or_dry_run(
        &req.team_id,
        &req.title,
        req.description.as_deref().unwrap_or(""),
    )
    .await
    .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let link = state
        .db
        .record_external_link(
            &ctx,
            project_id,
            req.artifact_id,
            &out.provider,
            &out.external_id,
            &out.external_url,
            &out.status,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SyncJiraReq {
    project_key: String,
    summary: String,
    description: Option<String>,
    artifact_id: Option<Uuid>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn sync_jira(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncJiraReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let out = sync_jira_or_dry_run(
        &req.project_key,
        &req.summary,
        req.description.as_deref().unwrap_or(""),
    )
    .await
    .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let link = state
        .db
        .record_external_link(
            &ctx,
            project_id,
            req.artifact_id,
            &out.provider,
            &out.external_id,
            &out.external_url,
            &out.status,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SyncGitLabReq {
    project_ref: String,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn sync_gitlab(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncGitLabReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let out = sync_gitlab_or_dry_run(&req.project_ref)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let link = state
        .db
        .record_external_link(
            &ctx,
            project_id,
            None,
            &out.provider,
            &out.external_id,
            &out.external_url,
            &out.status,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct NotifySlackReq {
    channel: String,
    text: String,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn notify_slack(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<NotifySlackReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let out = notify_slack_or_dry_run(&req.channel, &req.text)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let link = state
        .db
        .record_external_link(
            &ctx,
            project_id,
            None,
            &out.provider,
            &out.external_id,
            &out.external_url,
            &out.status,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn llm_status(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "provider": state.llm.config().provider.as_str(),
        "model": state.llm.config().model,
        "has_api_key": state.llm.config().api_key.is_some(),
    }))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn serve_mcp_app(Path(name): Path<String>) -> impl IntoResponse {
    let file = match name.as_str() {
        "pipeline-gate.html" | "pipeline-gate" => "pipeline-gate.html",
        "specterscore.html" | "specterscore" => "specterscore.html",
        "skills-explorer.html" | "skills-explorer" => "skills-explorer.html",
        _ => return (StatusCode::NOT_FOUND, "unknown MCP app").into_response(),
    };
    let html = load_mcp_app_html(file);
    (
        StatusCode::OK,
        [("content-type", "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn webhook_github(
    headers: HeaderMap,
    State(state): State<AppState>,
    body: Bytes,
) -> impl IntoResponse {
    let Some(secret) = &state.github_webhook_secret else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "GITHUB_WEBHOOK_SECRET not configured" })),
        );
    };
    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !sig.starts_with("sha256=")
        || headers.get_all("x-hub-signature-256").iter().count() != 1
        || !verify_hmac_sha256(secret, &body, sig)
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid webhook signature" })),
        );
    }
    match github::receive(&state, &headers, &body).await {
        Ok(()) => (
            StatusCode::ACCEPTED,
            Json(json!({"status":"verified","provider":"github","published":false})),
        ),
        Err(status) => (
            status,
            Json(json!({"error":"GitHub reconciliation rejected"})),
        ),
    }
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn webhook_linear(
    headers: HeaderMap,
    State(state): State<AppState>,
    body: Bytes,
) -> impl IntoResponse {
    let Some(secret) = &state.linear_webhook_secret else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({ "error": "LINEAR_WEBHOOK_SECRET not configured" })),
        );
    };
    let sig = headers
        .get("linear-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256(secret, &body, sig) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid webhook signature" })),
        );
    }
    (
        StatusCode::ACCEPTED,
        Json(json!({ "status": "accepted", "provider": "linear" })),
    )
}
