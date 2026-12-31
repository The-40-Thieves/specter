//! End-to-end Axum HTTP integration tests covering RBAC enforcement, Prometheus `/metrics`,
//! `X-Request-Id`, Work Orders + batch plan, Snapshots + fork, Comments + resolve,
//! Review Board, SpecterVeil, Templates (28), Frameworks (9), Custom Stage validation,
//! Roadmap bulk import, and Shipping Pipelines against live Postgres 17.

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use specter_core::{Ed25519Signer, TenantVault, domain::PERSONAL_ORG_ID};
use specter_db::SpecterDb;
use specter_llm::{LlmConfig, LlmRouter};
use specter_server::{AppState, auth::AuthConfig, build_router};
use std::sync::Arc;
use tower::ServiceExt;

#[path = "http_api/contracts.rs"]
mod contracts;

async fn send_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    role: &str,
    body: Option<Value>,
) -> (StatusCode, Option<String>, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-specter-dev-role", role);
    let req_body = if let Some(val) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(val.to_string())
    } else {
        Body::empty()
    };
    let resp = app
        .clone()
        .oneshot(builder.body(req_body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let req_id = resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    (status, req_id, String::from_utf8_lossy(&bytes).to_string())
}

#[tokio::test]
async fn full_http_api_rbac_metrics_and_workflows() {
    let admin_url = std::env::var("DATABASE_ADMIN_URL").unwrap_or_else(|_| {
        "postgres://specter_admin:specter_dev_admin_pw@127.0.0.1:5439/specter".into()
    });
    let app_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter".into()
    });
    let admin_db = SpecterDb::connect(&admin_url, 2)
        .await
        .expect("admin pg connect");
    admin_db.run_migrations().await.expect("migrations");
    admin_db
        .ensure_org_admin(PERSONAL_ORG_ID, "personal", "Personal", "enterprise")
        .await
        .unwrap();
    let db = SpecterDb::connect(&app_url, 4)
        .await
        .expect("app pg connect");

    let state = AppState {
        db,
        auth: AuthConfig::personal(PERSONAL_ORG_ID),
        signer: Arc::new(Ed25519Signer::generate("http-test-v1").unwrap()),
        vault: TenantVault::from_master_bytes([7u8; 32]),
        llm: LlmRouter::new(LlmConfig::mock()).unwrap(),
        neon: None,
        github_webhook_secret: None,
        linear_webhook_secret: None,
    };
    let app = build_router(state);

    // 1. Health + X-Request-Id + Prometheus /metrics
    let (st, rid, body) = send_json(&app, "GET", "/api/v1/health", "owner", None).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(rid.is_some());
    let browser_request = Request::builder()
        .uri("/api/v1/health")
        .header(header::ORIGIN, "http://localhost:3000")
        .header("x-request-id", "browser-correlation")
        .body(Body::empty())
        .unwrap();
    let browser_response = app.clone().oneshot(browser_request).await.unwrap();
    assert_eq!(
        browser_response.headers()["x-request-id"],
        "browser-correlation"
    );
    assert_eq!(
        browser_response.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS],
        "x-request-id"
    );
    let (st, _, metrics_body) = send_json(&app, "GET", "/metrics", "owner", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(metrics_body.contains("specter_http_requests_total"));
    assert!(metrics_body.contains("specter_http_server_errors_total"));
    let (st, _, body) = send_json(&app, "GET", "/api/v1/metrics/json", "owner", None).await;
    assert_eq!(st, StatusCode::OK);
    let metrics: Value = serde_json::from_str(&body).unwrap();
    assert!(metrics["requests_total"].as_u64().unwrap() >= 2);
    assert_eq!(metrics["server_errors_total"], 0);
    for field in [
        "errors_total",
        "gateway_timeouts_total",
        "latency_ms_sum",
        "avg_latency_ms",
        "cancelled_total",
    ] {
        assert!(metrics[field].is_number(), "missing HTTP metric {field}");
    }
    assert!(metrics["in_flight"].as_u64().unwrap() >= 1);
    let (st, _, body) = send_json(&app, "GET", "/api/v1/auth/me", "owner", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["actor_role"],
        "owner"
    );

    // 2. RBAC: Viewer MUST receive 403 on write/admin endpoints
    let (st, _, _) = send_json(
        &app,
        "POST",
        "/api/v1/settings/tenant",
        "viewer",
        Some(json!({ "default_model_tier": "fast", "feature_flags_json": {} })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _, _) = send_json(
        &app,
        "POST",
        "/api/v1/services",
        "viewer",
        Some(json!({ "slug": "v-denied", "name": "Denied" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 3. Templates (28) & Frameworks (9)
    let (st, _, body) = send_json(&app, "GET", "/api/v1/templates", "viewer", None).await;
    assert_eq!(st, StatusCode::OK);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["builtin"].as_array().unwrap().len(), 28);

    let (st, _, body) = send_json(&app, "GET", "/api/v1/frameworks", "viewer", None).await;
    assert_eq!(st, StatusCode::OK);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["frameworks"].as_array().unwrap().len(), 9);

    // 4. Custom Stage Validator
    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/custom-stages/validate",
        "owner",
        Some(json!({ "slug": "security-signoff", "position_after": "architecture", "context_budget": 4000 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["valid"], true);

    // 5. Project -> Work Orders -> Batch Plan -> Snapshot -> Fork -> Roadmap Import -> Service -> Shipping
    let slug = format!("it-{}", uuid::Uuid::now_v7().simple());
    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/projects",
        "owner",
        Some(json!({ "slug": slug, "name": "Integration Test", "description": "HTTP E2E", "journey_type": "new_build" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let pid = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    contracts::read_endpoints(&app, &pid).await;
    contracts::artifact_workflow(&app, &pid).await;
    contracts::request_contracts(&app, &pid).await;

    let (st, _, _) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/work-orders"),
        "owner",
        Some(json!({ "code": "WO-001", "title": "Base Schema", "priority": "P0" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/work-orders/batch-plan"),
        "owner",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["actionable_count"],
        1
    );

    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/snapshots"),
        "owner",
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let snap_id = serde_json::from_str::<Value>(&body).unwrap()["snapshot"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _, _) = send_json(
        &app,
        "POST",
        &format!("/api/v1/snapshots/{snap_id}/fork"),
        "owner",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/roadmaps",
        "owner",
        Some(json!({ "name": "IT Roadmap", "year": 2027 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let rm_id = serde_json::from_str::<Value>(&body).unwrap()["roadmap"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/roadmaps/{rm_id}/import"),
        "owner",
        Some(json!({ "raw_text": "Q1,Zero Trust Auth,EP-1\n- Q2 | Telemetry Export" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["imported_count"],
        2
    );
    let (st, _, body) = send_json(
        &app,
        "GET",
        &format!("/api/v1/roadmaps/{rm_id}/items"),
        "owner",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/services",
        "owner",
        Some(json!({ "slug": format!("svc-{slug}"), "name": "Core API", "cloud_provider": "gcp" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let svc_id = serde_json::from_str::<Value>(&body).unwrap()["service"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _, _) = send_json(
        &app,
        "POST",
        &format!("/api/v1/services/{svc_id}/shipping"),
        "owner",
        Some(json!({ "name": "Prod Pipeline" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // 6. SpecterVeil inspect
    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/veil/inspect",
        "owner",
        Some(json!({ "text": "contact bob@example.com", "mode": "reversible" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["result"]["action"],
        "tokenize"
    );

    // 7. Connector RBAC + TenantVault secret sealing + Jira/GitLab/Slack dry-run routes
    let (st, _, _) = send_json(
        &app,
        "POST",
        "/api/v1/connectors",
        "viewer",
        Some(json!({ "provider": "slack", "secret_ref": "plain-test-value" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/connectors",
        "owner",
        Some(json!({ "provider": "slack", "secret_ref": "plain-test-value", "enabled": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let conn_v: Value = serde_json::from_str(&body).unwrap();
    let stored_ref = conn_v["secret_ref"].as_str().unwrap_or("");
    assert!(
        stored_ref.starts_with("enc:v1:"),
        "expected sealed secret, got: {stored_ref}"
    );
    assert!(!stored_ref.contains("plain-test-value"));

    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/sync/jira"),
        "owner",
        Some(json!({ "project_key": "SPC", "summary": "Test Jira Sync" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["link"]["provider"],
        "jira"
    );

    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/sync/gitlab"),
        "owner",
        Some(json!({ "project_ref": "acme/specter-demo" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["link"]["provider"],
        "gitlab"
    );

    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/notify/slack"),
        "owner",
        Some(json!({ "channel": "eng-deploys", "text": "Gate approved" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["link"]["provider"],
        "slack"
    );

    // 8. Tree-sitter Symbol Graph, Refactoring Recipes, agent-decision/v0.1, and vMCP Gateway
    let (st, _, body) = send_json(
        &app,
        "GET",
        &format!("/api/v1/projects/{pid}/symbol-graph?path=../specter-core/src"),
        "viewer",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(
        serde_json::from_str::<Value>(&body).unwrap()["symbol_graph"]["symbol_count"]
            .as_u64()
            .unwrap()
            > 0
    );

    let (st, _, body) = send_json(&app, "GET", "/api/v1/recipes", "viewer", None).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["recipes"]
            .as_array()
            .unwrap()
            .len(),
        8
    );

    let (st, _, body) = send_json(
        &app,
        "POST",
        &format!("/api/v1/projects/{pid}/recipes/run"),
        "owner",
        Some(json!({ "recipe_id": "rust-fmt", "dry_run": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["result"]["status"],
        "dry_run"
    );

    // Viewer denied mutating vMCP tool (signed deny recorded)
    let (st, _, _) = send_json(&app, "POST", "/api/v1/vmcp/call", "viewer", Some(json!({ "server_slug": "specter-self", "tool_name": "veil_scan", "mode": "write", "arguments": { "text": "ok" } }))).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Owner allowed vMCP call with SpecterVeil PII tokenization + verifiable TransparencyBundle
    let (st, _, body) = send_json(&app, "POST", "/api/v1/vmcp/call", "owner", Some(json!({ "server_slug": "specter-self", "tool_name": "veil_scan", "arguments": { "text": "mail alice@example.com" } }))).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let vmcp_v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(vmcp_v["veil_action"], "tokenize");
    let bundle = vmcp_v["transparency_bundle"].clone();

    let (st, _, body) = send_json(
        &app,
        "POST",
        "/api/v1/provenance/bundle/verify",
        "viewer",
        Some(json!({ "bundle": bundle })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["valid"], true);
}
