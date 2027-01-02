//! Stage gates must judge what a live model returned. A local stub stands in for the
//! provider, so these tests cover the real HTTP client, storage and approval routes.

use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode, header},
    routing::post,
};
use serde_json::{Value, json};
use specter_core::{Ed25519Signer, TenantVault};
use specter_db::SpecterDb;
use specter_llm::{LlmConfig, LlmProviderKind, LlmRouter};
use specter_server::{AppState, auth::AuthConfig, build_router};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

/// Next answer to return and the last prompt received.
#[derive(Clone, Default)]
struct Provider(Arc<Mutex<(String, String)>>);

impl Provider {
    fn answer(&self, stage: &str, mut content: Value) {
        content["stage"] = json!(stage);
        self.answer_text(json!({ "title": format!("Live {stage}"), "content": content }));
    }

    fn answer_text(&self, text: impl ToString) {
        self.0.lock().unwrap().0 = text.to_string();
    }

    fn last_prompt(&self) -> String {
        self.0.lock().unwrap().1.clone()
    }
}

async fn complete(State(provider): State<Provider>, Json(request): Json<Value>) -> Json<Value> {
    let mut state = provider.0.lock().unwrap();
    state.1 = request["messages"][0]["content"].as_str().unwrap().into();
    Json(json!({
        "choices": [{ "finish_reason": "stop", "message": { "content": state.0.clone() } }]
    }))
}

struct Harness {
    app: Router,
    provider: Provider,
    project: String,
}

impl Harness {
    async fn start() -> Self {
        let admin_url = std::env::var("DATABASE_ADMIN_URL").expect("set DATABASE_ADMIN_URL");
        let app_url = std::env::var("DATABASE_URL").expect("set DATABASE_URL");
        // A separate organization keeps these custom policies away from other tests.
        let org = Uuid::now_v7();
        let admin = SpecterDb::connect(&admin_url, 1).await.unwrap();
        admin.run_migrations().await.unwrap();
        let slug = format!("gates-{}", org.simple());
        admin
            .ensure_org_admin(org, &slug, "Gates", "enterprise")
            .await
            .unwrap();

        let provider = Provider::default();
        let stub = Router::new()
            .route("/v1/chat/completions", post(complete))
            .with_state(provider.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, stub).await.unwrap() });

        let mut auth = AuthConfig::from_env();
        auth.personal_mode = true;
        auth.personal_org_id = org;
        let app = build_router(AppState {
            db: SpecterDb::connect(&app_url, 2).await.unwrap(),
            auth,
            signer: Arc::new(Ed25519Signer::generate("gate-test-v1").unwrap()),
            vault: TenantVault::from_master_bytes([7u8; 32]),
            llm: LlmRouter::new(LlmConfig {
                provider: LlmProviderKind::OpenAiCompatible,
                model: "stub".into(),
                api_key: None,
                base_url: Some(base_url),
            })
            .unwrap(),
            neon: None,
            github_webhook_secret: None,
            linear_webhook_secret: None,
        });
        let mut harness = Self {
            app,
            provider,
            project: String::new(),
        };
        let (status, project) = harness
            .send("/api/v1/projects", json!({ "slug": "gates", "name": "Gates", "description": "", "journey_type": "new_build" }))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{project}");
        harness.project = project["id"].as_str().unwrap().into();
        harness
    }

    async fn request(&self, request: Request<Body>) -> (StatusCode, Value) {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn send(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        self.request(request).await
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Value {
        let body = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": name, "arguments": arguments, "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {}
            }}
        });
        let request = Request::post("/mcp")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("Mcp-Protocol-Version", "2026-07-28")
            .header("Mcp-Method", "tools/call")
            .header("Mcp-Name", name)
            .body(Body::from(body.to_string()))
            .unwrap();
        self.request(request).await.1
    }

    async fn generate(&self, stage: &str) -> (StatusCode, Value) {
        let uri = format!("/api/v1/projects/{}/artifacts/generate", self.project);
        self.send(&uri, json!({ "stage": stage, "prompt": "Build billing" }))
            .await
    }

    /// Generate a stage that must be stored and return its artifact.
    async fn generated(&self, stage: &str, content: Value) -> Value {
        self.provider.answer(stage, content);
        let (status, body) = self.generate(stage).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["artifact"].clone()
    }

    async fn decide(&self, artifact: &Value, decision: &str) -> (StatusCode, Value) {
        let uri = format!(
            "/api/v1/artifacts/{}/gate",
            artifact["id"].as_str().unwrap()
        );
        self.send(
            &uri,
            json!({ "decision": decision, "selected_option_id": "a" }),
        )
        .await
    }

    async fn approve(&self, artifact: &Value) {
        let (status, body) = self.decide(artifact, "approved").await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn verdict(&self, artifact: &Value) -> Value {
        let id = artifact["id"].as_str().unwrap();
        let uri = format!("/api/v1/artifacts/{id}/evaluate-policy");
        let (status, body) = self.send(&uri, json!({})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["verdict"].clone()
    }

    async fn artifacts(&self) -> Vec<Value> {
        let uri = format!("/api/v1/projects/{}/artifacts", self.project);
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let (_, body) = self.request(request).await;
        body["artifacts"].as_array().unwrap().clone()
    }

    async fn add_policy(&self, scope: &str, rego: &str) -> StatusCode {
        let body =
            json!({ "name": format!("acme {scope}"), "stage_scope": scope, "rego_source": rego });
        self.send("/api/v1/custom-policies", body).await.0
    }
}

fn intent() -> Value {
    json!({ "summary": "Bill customers monthly", "goals": ["GOAL-MARKER"], "data_classification": "internal" })
}

#[tokio::test]
async fn unapproved_execution_is_a_tool_error_not_success() {
    let h = Harness::start().await;
    let mut args = json!({"runner":"mock","prompt":"preview","story_code":"WO-THE-2287"});
    let preview = h.call_tool("specter_run_coding_agent", args.clone()).await;
    assert!(preview.to_string().contains("dry_run"), "{preview}");
    args["execute"] = json!(true);
    let denied = h.call_tool("specter_run_coding_agent", args).await;
    assert!(
        denied["result"]["isError"] == true || denied["error"].is_object(),
        "{denied}"
    );
}

fn requirements() -> Value {
    json!({
        "summary": "PRD-MARKER billing requirements",
        "data_classification": "internal",
        "security": { "auth_required": true, "tenant_isolation": true, "encryption_at_rest": true },
        "governance": { "audit_logging": true, "retention_days": 30 }
    })
}

fn architecture() -> Value {
    let option =
        |id: &str| json!({ "id": id, "name": id, "pros": ["p"], "cons": ["c"], "rationale": "r" });
    let mut content = requirements();
    content["options"] = json!([option("a"), option("b")]);
    content["api"] =
        json!({ "versioned": true, "explicit_timeouts": true, "unbounded_queries": false });
    content
}

#[tokio::test]
async fn gates_evaluate_live_model_output() {
    let h = Harness::start().await;

    // Prose or an incomplete object is refused and nothing is stored.
    let mut incomplete = intent();
    incomplete.as_object_mut().unwrap().remove("goals");
    h.provider.answer_text("Here is a thoughtful intent.");
    assert_eq!(h.generate("intent").await.0, StatusCode::BAD_GATEWAY);
    h.provider.answer("intent", incomplete);
    let (status, body) = h.generate("intent").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body["error"].as_str().unwrap().contains("content.goals"));
    assert!(h.artifacts().await.is_empty());

    let artifact = h.generated("intent", intent()).await;
    assert_eq!(artifact["content_json"]["goals"], json!(["GOAL-MARKER"]));
    // Drafts are not upstream context, approved artifacts are.
    h.generated("prd_spec", requirements()).await;
    assert!(!h.provider.last_prompt().contains("GOAL-MARKER"));
    h.approve(&artifact).await;
    let artifact = h.generated("prd_spec", requirements()).await;
    assert!(h.provider.last_prompt().contains("GOAL-MARKER"));
    h.approve(&artifact).await;

    // The model disabled authentication, so approval must fail on that value.
    let mut unsafe_design = architecture();
    unsafe_design["security"]["auth_required"] = json!(false);
    let artifact = h.generated("architecture", unsafe_design).await;
    assert!(h.provider.last_prompt().contains("PRD-MARKER"));
    let verdict = h.verdict(&artifact).await;
    assert!(verdict["violations"].to_string().contains("OWASP-A01"));
    let (status, body) = h.decide(&artifact, "approved").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let artifact = h.generated("architecture", architecture()).await;
    h.approve(&artifact).await;
}

#[tokio::test]
async fn custom_policies_are_enforced_over_http_and_mcp() {
    let h = Harness::start().await;
    let deny_marker = "package acme.intent\nimport rego.v1\n\
        deny contains \"ACME-1: goal is not allowed\" if \"GOAL-MARKER\" in input.goals\n";
    let runtime_error = "package acme.ui\nimport rego.v1\n\
        deny contains msg if msg := trim_space(input.flags)\n";
    for (scope, rego) in [
        ("intent", "deny contains"),
        ("intent", "package a\nallow := true"),
        ("no_such_stage", deny_marker),
    ] {
        assert_eq!(h.add_policy(scope, rego).await, StatusCode::BAD_REQUEST);
    }

    let artifact = h.generated("intent", intent()).await;
    assert_eq!(h.verdict(&artifact).await["passed"], true);
    assert_eq!(
        h.add_policy("prd_spec", deny_marker).await,
        StatusCode::CREATED
    );
    assert_eq!(h.verdict(&artifact).await["passed"], true);
    assert_eq!(
        h.add_policy("intent", deny_marker).await,
        StatusCode::CREATED
    );
    let verdict = h.verdict(&artifact).await;
    assert!(verdict["violations"].to_string().contains("ACME-1"));
    let (status, body) = h.decide(&artifact, "approved").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // The MCP gate applies the same policy, and its pane shows the denial.
    let args = json!({ "artifact_id": artifact["id"] });
    let reply = h.call_tool("specter_approve_gate", args.clone()).await;
    assert!(
        reply.to_string().contains("policy gate has violations"),
        "{reply}"
    );
    let reply = h.call_tool("specter_open_gate_pane", args).await;
    let policy = &reply["result"]["structuredContent"]["policy"];
    assert_eq!(policy["passed"], false, "{reply}");
    let reply = h.call_tool("specter_open_gate_pane", json!({})).await;
    let policy = &reply["result"]["structuredContent"]["policy"];
    assert_eq!(policy["passed"], false, "{reply}");
    assert!(h.artifacts().await.iter().all(|a| a["status"] == "draft"));

    // A denied artifact can still be rejected.
    assert_eq!(h.decide(&artifact, "rejected").await.0, StatusCode::OK);

    // An evaluation error is recorded as a violation instead of a pass.
    assert_eq!(
        h.add_policy("intent", runtime_error).await,
        StatusCode::CREATED
    );
    let mut other = intent();
    other["goals"] = json!(["Allowed goal"]);
    let artifact = h.generated("intent", other).await;
    let verdict = h.verdict(&artifact).await;
    assert!(
        verdict["blocking"].to_string().contains("POLICY-ERROR"),
        "{verdict}"
    );
    let (status, _) = h.decide(&artifact, "approved").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn mcp_generation_uses_approved_upstream_artifacts() {
    let h = Harness::start().await;
    let artifact = h.generated("intent", intent()).await;
    h.approve(&artifact).await;
    h.provider.answer("prd_spec", requirements());
    let args = json!({ "project_id": h.project, "stage": "prd_spec", "prompt": "Write the PRD" });
    let reply = h.call_tool("specter_generate_stage", args).await;
    assert!(reply.to_string().contains("PRD-MARKER"), "{reply}");
    assert!(h.provider.last_prompt().contains("GOAL-MARKER"));
}

#[tokio::test]
async fn failover_reports_an_error_instead_of_template_output() {
    // No key is configured, so neither attempt reaches the network.
    let unusable = LlmConfig {
        provider: LlmProviderKind::Gemini,
        ..LlmConfig::mock()
    };
    let router = LlmRouter::new(unusable.clone()).unwrap();
    let stage = specter_core::Stage::Intent;
    let result = router
        .generate_with_failover(&[unusable], "Demo", stage, "Build billing", "")
        .await;
    assert!(result.is_err());
    let explicit_mock = router
        .generate_with_failover(&[LlmConfig::mock()], "Demo", stage, "Build billing", "")
        .await
        .unwrap();
    assert_eq!(explicit_mock.provider, "mock");
}
