//! Lightweight Prometheus-compatible HTTP metrics & `X-Request-Id` middleware.

use axum::{
    Json,
    body::Body,
    http::{HeaderValue, Request},
    middleware::Next,
    response::Response,
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use uuid::Uuid;

static REQUESTS_TOTAL: AtomicU64 = AtomicU64::new(0);
static ERRORS_TOTAL: AtomicU64 = AtomicU64::new(0);
static SERVER_ERRORS_TOTAL: AtomicU64 = AtomicU64::new(0);
static LATENCY_MS_SUM: AtomicU64 = AtomicU64::new(0);

/// Attach an `X-Request-Id` header, emit structured request logs, and track counters.
pub(crate) async fn request_telemetry_middleware(req: Request<Body>, next: Next) -> Response {
    let start = Instant::now();
    let req_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    let method = req.method().to_string();
    // Keep identifiers and query strings out of the route dimension.
    let path = req
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map_or("unmatched", |p| p.as_str())
        .to_owned();

    let mut resp = next.run(req).await;
    let status = resp.status();
    let elapsed_ms = start.elapsed().as_millis() as u64;

    REQUESTS_TOTAL.fetch_add(1, Ordering::Relaxed);
    LATENCY_MS_SUM.fetch_add(elapsed_ms, Ordering::Relaxed);
    if status.is_client_error() || status.is_server_error() {
        ERRORS_TOTAL.fetch_add(1, Ordering::Relaxed);
    }
    if status.is_server_error() {
        SERVER_ERRORS_TOTAL.fetch_add(1, Ordering::Relaxed);
        tracing::error!(request_id = %req_id, route = %path, status = status.as_u16(), "HTTP server error");
    }

    if let Ok(hv) = HeaderValue::from_str(&req_id) {
        resp.headers_mut().insert("x-request-id", hv);
    }
    tracing::info!(
        request_id = %req_id,
        method = %method,
        path = %path,
        status = status.as_u16(),
        latency_ms = elapsed_ms,
        "http_request"
    );
    resp
}

pub(crate) async fn metrics_prometheus()
-> ([(axum::http::header::HeaderName, &'static str); 1], String) {
    let server_errors = SERVER_ERRORS_TOTAL.load(Ordering::Relaxed);
    let total = REQUESTS_TOTAL.load(Ordering::Relaxed);
    let errors = ERRORS_TOTAL.load(Ordering::Relaxed);
    let latency = LATENCY_MS_SUM.load(Ordering::Relaxed);
    let body = format!(
        "# HELP specter_http_requests_total Total HTTP requests handled.\n\
         # TYPE specter_http_requests_total counter\n\
         specter_http_requests_total {total}\n\
         # HELP specter_http_errors_total Total 4xx/5xx HTTP responses.\n\
         # TYPE specter_http_errors_total counter\n\
         specter_http_errors_total {errors}\n\
         # HELP specter_http_server_errors_total Total HTTP 5xx responses.\n\
         # TYPE specter_http_server_errors_total counter\n\
         specter_http_server_errors_total {server_errors}\n\
         # HELP specter_http_latency_ms_sum Cumulative HTTP latency in milliseconds.\n\
         # TYPE specter_http_latency_ms_sum counter\n\
         specter_http_latency_ms_sum {latency}\n"
    );
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        body,
    )
}

pub(crate) async fn metrics_json() -> Json<Value> {
    let total = REQUESTS_TOTAL.load(Ordering::Relaxed);
    let errors = ERRORS_TOTAL.load(Ordering::Relaxed);
    let latency = LATENCY_MS_SUM.load(Ordering::Relaxed);
    let avg = if total > 0 {
        latency as f64 / total as f64
    } else {
        0.0
    };
    Json(json!({
        "requests_total": total,
        "errors_total": errors,
        "server_errors_total": SERVER_ERRORS_TOTAL.load(Ordering::Relaxed),
        "latency_ms_sum": latency,
        "avg_latency_ms": (avg * 100.0).round() / 100.0,
    }))
}
