use crate::{ApiError, AppState, auth_ctx};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_connectors::{GitHubClient, LinearClient, verify_hmac_sha256};
use specter_mcp::load_mcp_app_html;
use uuid::Uuid;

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

pub(crate) async fn upsert_connector(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<UpsertConnectorReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let row = state
        .db
        .upsert_connector_config(
            &ctx,
            req.provider.trim(),
            &req.config_json.unwrap_or(json!({})),
            req.secret_ref.as_deref(),
            req.enabled.unwrap_or(true),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!(row)))
}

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

pub(crate) async fn sync_github(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncGitHubReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let (ext_id, ext_url, status) = match GitHubClient::from_env() {
        Some(client) => match client.get_repo(req.owner.trim(), req.repo.trim()).await {
            Ok(info) => (info.full_name, info.html_url, "synced"),
            Err(e) => return Err(ApiError(StatusCode::BAD_GATEWAY, e.to_string())),
        },
        None => (
            format!("{}/{}", req.owner.trim(), req.repo.trim()),
            format!("https://github.com/{}/{}", req.owner.trim(), req.repo.trim()),
            "dry_run",
        ),
    };
    let link = state
        .db
        .record_external_link(&ctx, project_id, None, "github", &ext_id, &ext_url, status)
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

pub(crate) async fn sync_linear(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncLinearReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let (ext_id, ext_url, status) = match LinearClient::from_env() {
        Some(client) => match client
            .create_issue(
                req.team_id.trim(),
                req.title.trim(),
                req.description.as_deref().unwrap_or(""),
            )
            .await
        {
            Ok(issue) => (issue.identifier, issue.url, "synced"),
            Err(e) => return Err(ApiError(StatusCode::BAD_GATEWAY, e.to_string())),
        },
        None => (
            format!(
                "DRYRUN-{}",
                Uuid::now_v7().simple().to_string().chars().take(6).collect::<String>()
            ),
            "https://linear.app".to_string(),
            "dry_run",
        ),
    };
    let link = state
        .db
        .record_external_link(
            &ctx,
            project_id,
            req.artifact_id,
            "linear",
            &ext_id,
            &ext_url,
            status,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

pub(crate) async fn llm_status(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "provider": state.llm.config().provider.as_str(),
        "model": state.llm.config().model,
        "has_api_key": state.llm.config().api_key.is_some(),
    }))
}

pub(crate) async fn serve_mcp_app(Path(name): Path<String>) -> impl IntoResponse {
    let file = match name.as_str() {
        "pipeline-gate.html" | "pipeline-gate" => "pipeline-gate.html",
        "specterscore.html" | "specterscore" => "specterscore.html",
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
    if !verify_hmac_sha256(secret, &body, sig) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid webhook signature" })),
        );
    }
    (
        StatusCode::ACCEPTED,
        Json(json!({ "status": "accepted", "provider": "github" })),
    )
}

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
