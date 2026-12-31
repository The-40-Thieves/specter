//! Specter Axum 0.8 multi-tenant API server + RFC 9728 OAuth 2.1 metadata +
//! WebAuthn Passkey HITL + webhook receivers + Streamable HTTP `/mcp` gateway.

pub mod auth;
mod metrics;
pub mod passkey;
pub(crate) mod rbac;
mod routes;
pub(crate) mod vmcp;

use auth::{AuthConfig, authenticate_async};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
};
use serde_json::json;
use specter_core::{Ed25519Signer, Role, TenantContext, TenantVault, domain::PERSONAL_ORG_ID};
use specter_db::{SpecterDb, neon::NeonBranchClient};
use specter_llm::LlmRouter;
use specter_mcp::{McpCaller, SpecterMcpState, build_streamable_http_service};
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub db: SpecterDb,
    pub auth: AuthConfig,
    pub signer: Arc<Ed25519Signer>,
    pub vault: TenantVault,
    pub llm: LlmRouter,
    pub neon: Option<NeonBranchClient>,
    pub github_webhook_secret: Option<String>,
    pub linear_webhook_secret: Option<String>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("personal_mode", &self.auth.personal_mode)
            .field("key_id", &self.signer.key_id())
            .field("llm_provider", &self.llm.config().provider)
            .field("has_neon", &self.neon.is_some())
            .finish()
    }
}

#[derive(Debug)]
pub(crate) struct ApiError(pub(crate) StatusCode, pub(crate) String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

pub(crate) async fn auth_ctx(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<TenantContext, ApiError> {
    authenticate_async(headers, &state.auth)
        .await
        .map_err(|e| ApiError(StatusCode::UNAUTHORIZED, e.to_string()))
}

/// Authenticate `/mcp` exactly like the REST API and bind the caller to the request.
async fn mcp_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    match auth_ctx(req.headers(), &state).await {
        Ok(ctx) => {
            req.extensions_mut().insert(McpCaller {
                ctx,
                allow_exec: state.auth.exec_allowed(),
            });
            next.run(req).await
        }
        Err(err) => ([(header::WWW_AUTHENTICATE, "Bearer")], err).into_response(),
    }
}

pub fn build_router(state: AppState) -> Router {
    let cors = build_cors_layer();

    let mcp_state = SpecterMcpState {
        db: Some(state.db.clone()),
        signer: Arc::clone(&state.signer),
        llm: state.llm.clone(),
        // Replaced by the authenticated caller on every request.
        default_ctx: TenantContext {
            org_id: PERSONAL_ORG_ID,
            actor_id: "unauthenticated-mcp".to_string(),
            actor_role: Role::Viewer,
        },
    };
    let mcp_router = Router::new()
        .nest_service("/mcp", build_streamable_http_service(mcp_state))
        .route_layer(from_fn_with_state(state.clone(), mcp_auth));

    let router = routes::api_router(state)
        .route("/metrics", axum::routing::get(metrics::metrics_prometheus))
        .route(
            "/api/v1/metrics/json",
            axum::routing::get(metrics::metrics_json),
        )
        .merge(mcp_router)
        .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024));
    metrics::with_request_telemetry(router, std::time::Duration::from_secs(60))
        .layer(TraceLayer::new_for_http())
        .layer(cors)
}

fn build_cors_layer() -> CorsLayer {
    let raw = std::env::var("SPECTER_CORS_ORIGINS")
        .unwrap_or_else(|_| "http://127.0.0.1:3000,http://localhost:3000".into());
    let layer = CorsLayer::new()
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers([axum::http::HeaderName::from_static("x-request-id")]);
    if raw.trim() == "*" {
        return layer.allow_origin(Any);
    }
    let origins: Vec<axum::http::HeaderValue> = raw
        .split(',')
        .filter_map(|o| axum::http::HeaderValue::from_str(o.trim()).ok())
        .collect();
    layer.allow_origin(origins)
}

pub async fn run_server(addr: SocketAddr, state: AppState) -> Result<(), std::io::Error> {
    if !state.auth.is_configured() {
        tracing::warn!(
            "no authentication configured, so every request will be rejected; set SPECTER_JWT_SECRET or SPECTER_OIDC_JWKS_URL, or SPECTER_PERSONAL_MODE=true for local single-user use"
        );
    }
    if state.auth.personal_mode && !addr.ip().is_loopback() {
        tracing::warn!(%addr, "personal mode grants owner access to anyone who can reach this address");
    }
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("specter-server listening on http://{addr} (MCP Streamable HTTP at /mcp)");
    axum::serve(listener, app).await
}
