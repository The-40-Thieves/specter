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
    GitHubClient, GitLabClient, JiraClient, LinearClient, SlackClient, verify_hmac_sha256,
};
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
    require_admin(&ctx)?;
    let sealed_ref: Option<String> = match req.secret_ref.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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
    require_writer(&ctx)?;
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
    require_writer(&ctx)?;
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

#[derive(Debug, Deserialize)]
pub(crate) struct SyncJiraReq {
    project_key: String,
    summary: String,
    description: Option<String>,
    artifact_id: Option<Uuid>,
}

pub(crate) async fn sync_jira(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncJiraReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let (ext_id, ext_url, status) = match JiraClient::from_env() {
        Some(client) => match client
            .create_issue(
                req.project_key.trim(),
                req.summary.trim(),
                req.description.as_deref().unwrap_or(""),
            )
            .await
        {
            Ok(issue) => (issue.key, issue.self_url, "synced"),
            Err(e) => return Err(ApiError(StatusCode::BAD_GATEWAY, e.to_string())),
        },
        None => (
            format!(
                "{}-DRYRUN-{}",
                req.project_key.trim().to_ascii_uppercase(),
                Uuid::now_v7().simple().to_string().chars().take(6).collect::<String>()
            ),
            "https://atlassian.net".to_string(),
            "dry_run",
        ),
    };
    let link = state
        .db
        .record_external_link(&ctx, project_id, req.artifact_id, "jira", &ext_id, &ext_url, status)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SyncGitLabReq {
    project_ref: String,
}

pub(crate) async fn sync_gitlab(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<SyncGitLabReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let encoded = req.project_ref.trim().replace('/', "%2F");
    let (ext_id, ext_url, status) = match GitLabClient::from_env() {
        Some(client) => match client.get_project(&encoded).await {
            Ok(info) => (info.path_with_namespace, info.web_url, "synced"),
            Err(e) => return Err(ApiError(StatusCode::BAD_GATEWAY, e.to_string())),
        },
        None => (
            req.project_ref.trim().to_string(),
            format!("https://gitlab.com/{}", req.project_ref.trim()),
            "dry_run",
        ),
    };
    let link = state
        .db
        .record_external_link(&ctx, project_id, None, "gitlab", &ext_id, &ext_url, status)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "link": link })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct NotifySlackReq {
    channel: String,
    text: String,
}

pub(crate) async fn notify_slack(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<NotifySlackReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let (ext_id, ext_url, status) = match SlackClient::from_env() {
        Some(client) => match client.post_message(req.channel.trim(), req.text.trim()).await {
            Ok(body) => (
                body.get("ts").and_then(Value::as_str).unwrap_or("sent").to_string(),
                format!("https://slack.com/app_redirect?channel={}", req.channel.trim()),
                "synced",
            ),
            Err(e) => return Err(ApiError(StatusCode::BAD_GATEWAY, e.to_string())),
        },
        None => (
            format!(
                "slack-dryrun-{}",
                Uuid::now_v7().simple().to_string().chars().take(6).collect::<String>()
            ),
            "https://slack.com".to_string(),
            "dry_run",
        ),
    };
    let link = state
        .db
        .record_external_link(&ctx, project_id, None, "slack", &ext_id, &ext_url, status)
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
