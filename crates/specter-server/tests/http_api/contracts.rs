//! Contract checks using the same migrated PostgreSQL instance as the workflow test.

use super::send_json;
use axum::{Router, http::StatusCode};
use serde_json::{Value, json};

async fn read(app: &Router, path: &str) -> Value {
    let (status, _, body) = send_json(app, "GET", path, "owner", None).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    serde_json::from_str(&body).unwrap()
}

async fn post(app: &Router, path: &str, data: Value, expected: StatusCode) -> Value {
    let (status, _, body) = send_json(app, "POST", path, "owner", Some(data)).await;
    assert_eq!(status, expected, "{path}: {body}");
    serde_json::from_str(&body).unwrap()
}

pub(super) async fn read_endpoints(app: &Router, id: &str) {
    for (path, key) in [
        ("/api/v1/policies", "packs"),
        ("/api/v1/ledger", "entries"),
        ("/api/v1/auth/passkeys", "credentials"),
        ("/api/v1/teams", "teams"),
        ("/api/v1/kb", "documents"),
        ("/api/v1/custom-policies", "policies"),
        ("/api/v1/custom-stages", "stages"),
        ("/api/v1/mcp-catalog", "entries"),
        ("/api/v1/a2a-agents", "agents"),
        ("/api/v1/agent-runs", "runs"),
        ("/api/v1/veil/logs", "logs"),
        ("/api/v1/connectors/catalog", "connectors"),
        ("/api/v1/integrations/ide-configs", "clients"),
        ("/api/v1/vmcp/servers", "servers"),
        ("/api/v1/projects/{id}/artifacts", "artifacts"),
        ("/api/v1/projects/{id}/rtm", "links"),
        ("/api/v1/projects/{id}/approvals", "approvals"),
        ("/api/v1/projects/{id}/scans", "scans"),
        ("/api/v1/projects/{id}/db-migrations", "plans"),
        ("/api/v1/projects/{id}/provenance/commits", "records"),
        ("/api/v1/projects/{id}/external-links", "links"),
    ] {
        let data = read(app, &path.replace("{id}", id)).await;
        assert!(data[key].is_array(), "{path} should return a {key} array");
    }
    assert_eq!(read(app, &format!("/api/v1/projects/{id}")).await["id"], id);
    assert_eq!(
        read(app, &format!("/api/v1/projects/{id}/context")).await["project_id"],
        id
    );
    assert_eq!(
        read(app, &format!("/api/v1/projects/{id}/scans/compare")).await["comparable"],
        false
    );
    assert_eq!(read(app, "/api/v1/llm/status").await["provider"], "mock");
    assert_eq!(read(app, "/api/v1/ledger/verify").await["valid"], true);
    assert!(read(app, "/api/v1/analytics/insights").await["insights"].is_object());
    let graph = read(
        app,
        &format!("/api/v1/projects/{id}/knowledge-graph?path=src"),
    )
    .await;
    assert!(graph["graph"]["node_count"].as_u64().unwrap() > 0);
    let report = format!("/api/v1/projects/{id}/scans/report.html?path=src");
    let (status, _, html) = send_json(app, "GET", &report, "owner", None).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert!(html.contains("SpecterScore"));
    for name in ["pipeline-gate", "specterscore", "skills-explorer"] {
        let path = format!("/api/v1/mcp-apps/{name}");
        let (status, _, html) = send_json(app, "GET", &path, "owner", None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(html.contains("<html"));
    }
}

pub(super) async fn artifact_workflow(app: &Router, project: &str) {
    let generation = post(
        app,
        &format!("/api/v1/projects/{project}/artifacts/generate"),
        json!({"stage":"intent","prompt":"Track project milestones"}),
        StatusCode::CREATED,
    )
    .await;
    let artifact = &generation["artifact"];
    let id = artifact["id"].as_str().unwrap();
    let export = read(app, &format!("/api/v1/artifacts/{id}/export?format=json")).await;
    assert_eq!(export["id"], id);
    assert_eq!(export["content_sha256"], artifact["content_sha256"]);
    let review = post(
        app,
        &format!("/api/v1/artifacts/{id}/review-board"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    assert!(review["review_board"].is_object());
    let policy = post(
        app,
        &format!("/api/v1/artifacts/{id}/evaluate-policy"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    assert!(policy["verdict"]["passed"].is_boolean());
    let challenge = post(
        app,
        &format!("/api/v1/artifacts/{id}/gate/challenge"),
        json!({}),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(challenge["artifact_id"], id);
    let path = format!("/api/v1/artifacts/{id}/comments");
    let comment = post(
        app,
        &path,
        json!({"body":"Clarify dates"}),
        StatusCode::CREATED,
    )
    .await;
    let comment_id = comment["comment"]["id"].as_str().unwrap();
    assert_eq!(read(app, &path).await["comments"][0]["id"], comment_id);
    let resolved = post(
        app,
        &format!("/api/v1/comments/{comment_id}/resolve"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(resolved["comment"]["id"], comment_id);
}

pub(super) async fn request_contracts(app: &Router, id: &str) {
    let verdict = post(app, "/api/v1/policies/evaluate", json!({}), StatusCode::OK).await;
    assert!(verdict["passed"].is_boolean());
    let tools = post(
        app,
        "/api/v1/vmcp/tools",
        json!({"server_slug":"specter-self"}),
        StatusCode::OK,
    )
    .await;
    assert!(!tools["tools"].as_array().unwrap().is_empty());
    for path in ["/webhooks/github", "/webhooks/linear"] {
        let response = post(app, path, json!({}), StatusCode::NOT_IMPLEMENTED).await;
        assert!(
            response["error"]
                .as_str()
                .unwrap()
                .contains("not configured")
        );
    }
    // Requests without JSON must be rejected before any external work starts.
    for path in [
        "/api/v1/artifacts/{id}/select-option",
        "/api/v1/artifacts/{id}/gate",
        "/api/v1/provenance/verify",
        "/api/v1/provenance/agent-decision",
        "/api/v1/projects/{id}/sync/github",
        "/api/v1/projects/{id}/sync/linear",
        "/api/v1/projects/{id}/coding-agent/run",
        "/api/v1/projects/{id}/automation/run",
        "/api/v1/work-orders/{id}/approve",
        "/api/v1/projects/{id}/coding-agent/batch",
        "/api/v1/projects/{id}/code-scan",
        "/api/v1/services/{id}/infra-blueprint",
        "/api/v1/work-orders/{id}/status",
    ] {
        let (status, _, _) = send_json(app, "POST", &path.replace("{id}", id), "owner", None).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{path}");
    }
    let missing = format!("/api/v1/db-migrations/{id}/dry-run");
    let (status, _, _) = send_json(app, "POST", &missing, "owner", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send_json(app, "POST", "/api/v1/tools/local", "owner", None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}
