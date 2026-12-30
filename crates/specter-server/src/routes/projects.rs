use crate::{ApiError, AppState, auth_ctx};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_core::JourneyType;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn health(State(state): State<AppState>) -> impl IntoResponse {
    match state.db.health_check().await {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({
                "status": "ok",
                "service": "specter-server",
                "version": env!("CARGO_PKG_VERSION"),
                "llm_provider": state.llm.config().provider.as_str(),
                "llm_model": state.llm.config().model,
                "ed25519_key_id": state.signer.key_id(),
                "ed25519_pubkey_hex": state.signer.public_key_hex(),
                "neon_branching_enabled": state.neon.is_some(),
                "personal_mode": state.auth.personal_mode,
                "oidc_enabled": state.auth.oidc_jwks_url.is_some(),
                "mcp_http_endpoint": "/mcp",
            })),
        ),
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "degraded", "error": e.to_string() })),
        ),
    }
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn oauth_protected_resource() -> impl IntoResponse {
    Json(json!({
        "resource": "https://specter.local/mcp",
        "authorization_servers": [],
        "scopes_supported": ["specter:read", "specter:write", "specter:approve", "specter:admin"],
        "bearer_methods_supported": ["header"],
    }))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn auth_me(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    Ok(Json(json!({
        "org_id": ctx.org_id,
        "actor_id": ctx.actor_id,
        "actor_role": ctx.actor_role.as_str(),
        "personal_mode": state.auth.personal_mode,
        "oidc_enabled": state.auth.oidc_jwks_url.is_some(),
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateProjectReq {
    slug: String,
    name: String,
    description: Option<String>,
    journey_type: Option<String>,
    repo_url: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_projects(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let rows = state
        .db
        .list_projects(&ctx, 100)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "projects": rows })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn create_project(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<CreateProjectReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let journey = JourneyType::parse(req.journey_type.as_deref().unwrap_or("new_build"))
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "invalid journey_type".into()))?;
    let project = state
        .db
        .create_project(
            &ctx,
            req.slug.trim(),
            req.name.trim(),
            req.description.as_deref().unwrap_or(""),
            journey.as_str(),
            req.repo_url.as_deref(),
        )
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!(project))))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_project(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let project = state
        .db
        .get_project(&ctx, id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(Json(json!(project)))
}
