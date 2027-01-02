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

fn token(secret: &str, org: Uuid, role: &str) -> String {
    let claims = json!({
        "sub": "tester",
        "org_id": org.to_string(),
        "role": role,
        "exp": chrono::Utc::now().timestamp() + 600,
    });
    let key = EncodingKey::from_secret(secret.as_bytes()).unwrap();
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
        .unwrap_or("null");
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
async fn batch_evidence() {
    batch_fixture("batch_evidence", false).await;
}

#[tokio::test]
async fn mixed_batch() {
    batch_fixture("mixed_batch", true).await;
}

#[test]
fn dispatch_deadline() {
    blocked_dispatch("dispatch_deadline");
}

#[test]
fn dispatch_shutdown() {
    blocked_dispatch("dispatch_shutdown");
}

fn blocked_dispatch(test: &str) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(batch_fixture(test, false));
}

async fn batch_fixture(test: &str, mixed: bool) {
    use specter_core::{Role, TenantContext};
    use std::{env, fs};
    use tokio::process::Command;
    if env::var_os("SPECTER_BATCH_TEST_ORG").is_none() {
        let admin = SpecterDb::connect(&env::var("DATABASE_ADMIN_URL").unwrap(), 2)
            .await
            .unwrap();
        admin.run_migrations().await.unwrap();
        let org = Uuid::now_v7();
        admin
            .ensure_org_admin(org, &org.to_string(), "Fixture", "free")
            .await
            .unwrap();
        let db = SpecterDb::connect(&env::var("DATABASE_URL").unwrap(), 2)
            .await
            .unwrap();
        let ctx = TenantContext {
            org_id: org,
            actor_id: "tester".into(),
            actor_role: Role::Engineer,
        };
        let pid = db
            .create_project(&ctx, "batch", "Fixture", "", "new_build", None)
            .await
            .unwrap()
            .id;
        // Empty non-repository and no executables: record a worktree failure, never run a model.
        let root = env::temp_dir().join(org.to_string());
        fs::create_dir(&root).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .current_dir(&root)
            .env("PATH", &root)
            .env("SPECTER_BATCH_TEST_ORG", org.to_string())
            .env("SPECTER_ALLOWED_WORKSPACES", &root)
            .env("SPECTER_AGENT_REPO", &root)
            .env("SPECTER_AGENT_PROJECT_ID", pid.to_string())
            .env("SPECTER_AGENT_RUNNER", "codex")
            .env("SPECTER_AGENT_VERIFY_JSON", r#"["git","status"]"#)
            .status()
            .await
            .unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(status.success());
        if test == "dispatch_shutdown" {
            // The child runtime and its pool are gone; read through a different connection.
            let runs = db.list_agent_runs(&ctx, 10).await.unwrap();
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].status, "incomplete");
            assert_eq!(runs[0].output_json, json!({}));
        }
        return;
    }
    let org = env::var("SPECTER_BATCH_TEST_ORG").unwrap().parse().unwrap();
    let pid = specter_mcp::dispatch::project_id().unwrap();
    let ctx = TenantContext {
        org_id: org,
        actor_id: "tester".into(),
        actor_role: Role::Engineer,
    };
    let reviewer = TenantContext {
        org_id: org,
        actor_id: "reviewer".into(),
        actor_role: Role::Architect,
    };
    let db = SpecterDb::connect(&env::var("DATABASE_URL").unwrap(), 3)
        .await
        .unwrap();
    let secret = Uuid::new_v4().simple().to_string();
    let app = build_router(AppState {
        db: db.clone(),
        auth: {
            let mut auth = AuthConfig::hs256(&secret);
            auth.remote_exec = true;
            auth
        },
        signer: Arc::new(Ed25519Signer::generate("fixture").unwrap()),
        vault: TenantVault::from_master_bytes([7u8; 32]),
        llm: LlmRouter::new(LlmConfig::mock()).unwrap(),
        neon: None,
        github_webhook_secret: None,
        linear_webhook_secret: None,
    });
    let draft = |n| {
        serde_json::from_value::<specter_db::LinearDraft>(json!({
        "code":format!("WO-{n}"), "linear_issue":{"id":Uuid::now_v7(),"identifier":format!("TEST-{n}"),"title":"untrusted", "acceptance_criteria":[]},
        "scope":"Reviewed task", "acceptance_checks":["Fixture passes"], "blockers":[], "required_reviewer":"reviewer"
    })).unwrap()
    };
    let mut input = draft(1);
    let first = db.import_linear(&ctx, pid, &input).await.unwrap();
    db.approve_work_order(&reviewer, first.id, first.revision)
        .await
        .unwrap();
    if matches!(test, "dispatch_deadline" | "dispatch_shutdown") {
        use tokio::time::{Duration, sleep, timeout};
        // Occupy the sole blocking thread until the request future has been dropped.
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let blocker =
            tokio::task::spawn_blocking(move || gate.recv_timeout(Duration::from_secs(10)));
        let response = timeout(
            Duration::from_secs(1),
            post(
                &app,
                &format!("/api/v1/projects/{pid}/coding-agent/batch"),
                Some(&token(&secret, org, "engineer")),
                json!({"runner":"codex","execute":true}),
            ),
        )
        .await;
        assert!(response.is_err(), "{response:?}");
        let pending = db.list_agent_runs(&ctx, 10).await.unwrap();
        assert_eq!(pending.len(), 1, "missing durable reservation at deadline");
        assert_eq!(pending[0].status, "incomplete");
        assert_eq!(pending[0].work_order_id, Some(first.id));
        assert_eq!(
            pending[0].input_json["order_revision"],
            json!(first.revision)
        );
        assert!(!pending[0].input_json.to_string().contains("Reviewed task"));
        if test == "dispatch_shutdown" {
            // No more polls of this current-thread runtime: drop it with a queued worker.
            return;
        }
        let other = TenantContext {
            org_id: Uuid::now_v7(),
            ..ctx.clone()
        };
        let approval = db.approved_dispatch(org, pid, "WO-1").await.unwrap();
        assert!(
            db.reserve_agent_run(&other, pid, "WO-1", &approval, "codex", "batch")
                .await
                .is_err()
        );
        assert!(
            db.finish_agent_run(&other, pending[0].id, "failed", None, 0, &json!({}))
                .await
                .is_err()
        );
        input.scope = "Replacement task".into();
        db.import_linear(&ctx, pid, &input).await.unwrap();
        assert!(
            db.reserve_agent_run(&ctx, pid, "WO-1", &approval, "codex", "batch")
                .await
                .is_err()
        );
        release.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        timeout(Duration::from_secs(5), async {
            loop {
                let runs = db.list_agent_runs(&ctx, 10).await.unwrap();
                assert_eq!(runs.len(), 1);
                assert_eq!(runs[0].id, pending[0].id);
                assert_eq!(runs[0].input_json, pending[0].input_json);
                if runs[0].status != "incomplete" {
                    assert_eq!(runs[0].status, "failed");
                    assert_eq!(runs[0].output_json["status"], "failed");
                    assert!(runs[0].output_json.get("stderr_excerpt").is_none());
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("detached worker did not finalize");
        assert!(
            db.finish_agent_run(&ctx, pending[0].id, "failed", None, 0, &json!({}))
                .await
                .is_err()
        );
        return;
    }
    if mixed {
        db.import_linear(&ctx, pid, &draft(2)).await.unwrap();
    }
    let (status, body) = post(
        &app,
        &format!("/api/v1/projects/{pid}/coding-agent/batch"),
        Some(&token(&secret, org, "engineer")),
        json!({"runner":"codex","execute":true}),
    )
    .await;
    let runs = db.list_agent_runs(&ctx, 10).await.unwrap();
    if mixed {
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "work order not approved or blocked");
        assert!(runs.is_empty());
    } else {
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].work_order_id, Some(first.id));
        assert_eq!(runs[0].input_json["order_revision"], json!(first.revision));
        assert_eq!(
            runs[0].input_json["reviewed_task_sha256"],
            specter_jcs::canonical_sha256_hex(
                &json!({"scope":"Reviewed task","acceptance_checks":["Fixture passes"]})
            )
            .unwrap()
        );
        // Even a newly approved replacement cannot satisfy the original preflight.
        input.scope = "Replacement task".into();
        let replacement = db.import_linear(&ctx, pid, &input).await.unwrap();
        db.approve_work_order(&reviewer, replacement.id, replacement.revision)
            .await
            .unwrap();
        let dispatch = specter_mcp::dispatch::Dispatch {
            db: Some(&db),
            ctx: &ctx,
            project: Some(pid),
            mode: "batch",
        };
        let request = serde_json::from_value(json!({
            "runner":"codex", "story_code":"WO-1", "prompt":"", "repo_path":".", "dry_run":false
        }))
        .unwrap();
        let error = dispatch
            .run_pinned(request, Some(first.id), Some(first.revision))
            .await
            .unwrap_err();
        assert_eq!(error, "work order or revision changed");
        assert_eq!(db.list_agent_runs(&ctx, 10).await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn linear_import_is_authenticated_and_mcp_replays_the_same_revision() {
    let secret = Uuid::new_v4().simple().to_string();
    let admin_url = std::env::var("DATABASE_ADMIN_URL").expect("set DATABASE_ADMIN_URL");
    let app_url = std::env::var("DATABASE_URL").expect("set DATABASE_URL");
    let admin = SpecterDb::connect(&admin_url, 2).await.unwrap();
    admin.run_migrations().await.unwrap();
    let org = Uuid::now_v7();
    {
        let slug = format!("sec-{}", org.simple());
        admin
            .ensure_org_admin(org, &slug, "Security", "free")
            .await
            .unwrap();
    }
    let db = SpecterDb::connect(&app_url, 4).await.unwrap();
    let app = build_router(AppState {
        db: db.clone(),
        auth: AuthConfig::hs256(&secret),
        signer: Arc::new(Ed25519Signer::generate("security-test-v1").unwrap()),
        vault: TenantVault::from_master_bytes([7u8; 32]),
        llm: LlmRouter::new(LlmConfig::mock()).unwrap(),
        neon: None,
        github_webhook_secret: None,
        linear_webhook_secret: None,
    });
    let writer = token(&secret, org, "engineer");
    let viewer = token(&secret, org, "viewer");
    let ctx = specter_core::TenantContext {
        org_id: org,
        actor_id: "tester".into(),
        actor_role: specter_core::Role::Engineer,
    };
    let pid = db
        .create_project(&ctx, "linear", "Linear", "", "new_build", None)
        .await
        .unwrap()
        .id;
    let url = format!("/api/v1/projects/{pid}/work-orders");
    let mut draft = json!({"code":"WO-2534", "linear_issue":{"id":Uuid::now_v7(),"identifier":"THE-2534","title":"do not execute", "acceptance_criteria":["untrusted"]},
        "scope":"Fix navigation", "acceptance_checks":["Back button works"], "blockers":[], "required_reviewer":"reviewer"});
    assert_eq!(
        post(&app, &url, None, draft.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post(&app, &url, Some(&viewer), draft.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    let (st, body) = post(&app, &url, Some(&writer), draft.clone()).await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let revision = &body["work_order"]["revision"];
    assert!(revision.is_string());
    let (_, plan) = post(&app, &format!("{url}/batch-plan"), Some(&writer), json!({})).await;
    assert_eq!(plan["actionable_count"], 0);
    draft["action"] = json!("import_linear");
    draft["project_id"] = json!(pid);
    let (_, response) = call_tool(&app, Some(&writer), "specter_work_order", draft).await;
    let replay: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(replay["revision"], *revision, "{response}");
    let (_,response)=call_tool(&app,Some(&writer),"specter_work_order",json!({"action":"create","project_id":pid,"code":"WO-1","title":"New", "depends_on":["WO-2"],"acceptance_criteria":["unit test"],"execution_layer":2})).await;
    let created: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(created["acceptance_criteria"], json!(["unit test"]));
    assert_eq!(created["depends_on"], json!(["WO-2"]));
    assert_eq!(created["execution_layer"], 2);
}
