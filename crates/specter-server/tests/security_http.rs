//! Regression tests for tenant and process boundaries with personal mode off.
//! Uses the same disposable PostgreSQL 17 database as the other HTTP tests.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use specter_core::{Ed25519Signer, TenantVault};
use specter_db::SpecterDb;
use specter_llm::{LlmConfig, LlmRouter};
use specter_server::{AppState, auth::AuthConfig, build_router};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &str = "security-http-test-secret-0123456789";

fn token(org: Uuid, role: &str) -> String {
    let claims = json!({
        "sub": "tester",
        "org_id": org.to_string(),
        "role": role,
        "exp": chrono::Utc::now().timestamp() + 600,
    });
    let key = EncodingKey::from_secret(SECRET.as_bytes()).unwrap();
    encode(&Header::default(), &claims, &key).unwrap()
}

async fn post(app: &Router, uri: &str, bearer: Option<&str>, body: Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if uri == "/mcp" {
        req = req
            .header("Mcp-Protocol-Version", "2026-07-28")
            .header("Mcp-Method", body["method"].as_str().unwrap());
        if let Some(name) = body["params"]["name"].as_str() {
            req = req.header("Mcp-Name", name);
        }
    }
    if let Some(token) = bearer {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let resp = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let payload = text
        .lines()
        .map(|l| l.strip_prefix("data:").unwrap_or(l).trim())
        .find(|l| l.starts_with('{'))
        .unwrap_or_else(|| panic!("no JSON in {status} response: {text}"));
    (status, serde_json::from_str(payload).unwrap())
}

async fn call_tool(
    app: &Router,
    bearer: Option<&str>,
    name: &str,
    args: Value,
) -> (StatusCode, Value) {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": args,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {}
            }
        }
    });
    post(app, "/mcp", bearer, body).await
}

#[tokio::test]
async fn tenant_and_process_boundaries_hold_without_personal_mode() {
    let admin_url = std::env::var("DATABASE_ADMIN_URL").unwrap_or_else(|_| {
        "postgres://specter_admin:specter_dev_admin_pw@127.0.0.1:5439/specter".into()
    });
    let app_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter".into()
    });
    let admin = SpecterDb::connect(&admin_url, 2).await.unwrap();
    admin.run_migrations().await.unwrap();
    let (org_a, org_b) = (Uuid::now_v7(), Uuid::now_v7());
    for org in [org_a, org_b] {
        let slug = format!("sec-{}", org.simple());
        admin
            .ensure_org_admin(org, &slug, "Security", "free")
            .await
            .unwrap();
    }
    let app = build_router(AppState {
        db: SpecterDb::connect(&app_url, 4).await.unwrap(),
        auth: AuthConfig::hs256(SECRET),
        signer: Arc::new(Ed25519Signer::generate("security-test-v1").unwrap()),
        vault: TenantVault::from_master_bytes([7u8; 32]),
        llm: LlmRouter::new(LlmConfig::mock()).unwrap(),
        neon: None,
        github_webhook_secret: None,
        linear_webhook_secret: None,
    });
    let (eng_a, eng_b) = (token(org_a, "engineer"), token(org_b, "engineer"));
    let viewer = token(org_a, "viewer");

    // Tokens are mandatory on /mcp, even with a loopback Host header.
    let veil = json!({ "text": "hello" });
    let (st, _) = call_tool(&app, None, "specter_veil_scan", veil.clone()).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _) = call_tool(&app, Some("not-a-token"), "specter_veil_scan", veil.clone()).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, res) = call_tool(&app, Some(&eng_a), "specter_veil_scan", veil).await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert!(res["result"].is_object(), "{res}");

    // Execution stays off for authenticated callers unless the operator enables it.
    let run = json!({
        "runner": "acp", "story_code": "WO-1", "prompt": "x",
        "execute": true, "acp_command": "git --version"
    });
    let (_, res) = call_tool(&app, Some(&eng_a), "specter_run_coding_agent", run).await;
    let message = res["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("disabled over HTTP"), "{res}");

    // Tools act as the caller: org B's project is stored in B and invisible to A.
    let project = json!({ "slug": "victim-project", "name": "Victim" });
    let (_, res) = call_tool(
        &app,
        Some(&viewer),
        "specter_create_project",
        project.clone(),
    )
    .await;
    assert!(res["error"].is_object(), "viewer must not write: {res}");
    let (_, res) = call_tool(&app, Some(&eng_b), "specter_create_project", project).await;
    let text = res["result"]["content"][0]["text"].as_str().unwrap();
    let created: Value = serde_json::from_str(text).unwrap();
    assert_eq!(created["org_id"], org_b.to_string(), "{created}");
    let lookup = json!({ "project_id": created["id"] });
    let (_, res) = call_tool(&app, Some(&eng_a), "specter_get_app_context", lookup).await;
    let text = res["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("\"ok\":false"), "{text}");

    // The REST routes share the same execution gate.
    let (st, res) = post(
        &app,
        "/api/v1/projects",
        Some(&eng_a),
        json!({ "slug": "attacker", "name": "Attacker" }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{res}");
    let pid = res["id"].as_str().unwrap().to_string();
    let base = format!("/api/v1/projects/{pid}");
    for (path, body) in [
        (
            "coding-agent/run",
            json!({ "runner": "acp:git --version", "story_code": "WO-1", "prompt": "x", "dry_run": false }),
        ),
        (
            "coding-agent/batch",
            json!({ "runner": "acp:git --version", "execute": true }),
        ),
        (
            "recipes/run",
            json!({ "recipe_id": "rustfmt", "dry_run": false }),
        ),
    ] {
        let (st, res) = post(&app, &format!("{base}/{path}"), Some(&eng_a), body).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{path}: {res}");
    }

    // SQL hidden in a type modifier must neither run nor leak org B's data.
    let sql = format!(
        "CREATE TABLE t (a bpchar('1)); SELECT set_config(''app.org_id'',''{org_b}'',true); \
         SELECT (SELECT slug FROM public.projects LIMIT 1)::int; CREATE TABLE u (b bpchar(1'))"
    );
    let (st, res) = post(
        &app,
        &format!("{base}/db-migrations"),
        Some(&eng_a),
        json!({ "sql": sql, "source_dialect": "postgres" }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{res}");
    let plan_id = res["plan"]["id"].as_str().unwrap();
    let (st, res) = post(
        &app,
        &format!("/api/v1/db-migrations/{plan_id}/dry-run"),
        Some(&eng_a),
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res["receipt"]["passed"], true, "{res}");
    assert!(!res["receipt"].to_string().contains("victim-project"));
}
