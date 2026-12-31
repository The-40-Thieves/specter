//! End-to-end HTTP tests for stateless MCP `2026-07-28`, `server/discover`,
//! SEP-2640 Skills over MCP, and SEP-2663 `tasks/*` over `/mcp`.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use specter_mcp::{McpCaller, SpecterMcpState, build_streamable_http_service};
use std::time::Duration;
use tower::ServiceExt;

fn parse_mcp_body(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return serde_json::from_str(trimmed).expect("valid JSON response");
    }
    for line in trimmed.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let d = data.trim();
            if d.starts_with('{') {
                return serde_json::from_str(d).expect("valid SSE JSON payload");
            }
        }
    }
    panic!("could not parse MCP JSON/SSE body: {raw}");
}

async fn post_mcp(
    app: &Router,
    method: &str,
    tool_name: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header("Mcp-Protocol-Version", "2026-07-28")
        .header("Mcp-Method", method);
    if let Some(name) = tool_name {
        builder = builder.header("Mcp-Name", name);
    }
    let resp = app
        .clone()
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    (status, parse_mcp_body(&text))
}

#[tokio::test]
async fn stateless_2026_07_28_discover_skills_and_tasks_lifecycle() {
    let state = SpecterMcpState::standalone();
    let caller = McpCaller {
        ctx: state.default_ctx.clone(),
        allow_exec: false,
    };
    let service = build_streamable_http_service(state);
    let app = Router::new()
        .nest_service("/mcp", service)
        .layer(axum::Extension(caller));

    // 1. server/discover — NO initialize handshake, NO Mcp-Session-Id.
    let (st, discover) = post_mcp(
        &app,
        "server/discover",
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{discover}");
    let dres = &discover["result"];
    let versions = dres["supportedVersions"]
        .as_array()
        .expect("supportedVersions array");
    assert!(
        versions.iter().any(|v| v.as_str() == Some("2026-07-28")),
        "expected 2026-07-28 in {versions:?}"
    );
    assert!(dres["ttlMs"].is_u64(), "expected ttlMs in {dres}");
    assert!(
        dres["cacheScope"].is_string(),
        "expected cacheScope in {dres}"
    );
    let exts = &dres["capabilities"]["extensions"];
    assert_eq!(
        exts["io.modelcontextprotocol/skills"]["directoryRead"],
        json!(true)
    );
    assert!(exts.get("io.modelcontextprotocol/ui").is_some());
    assert!(exts.get("io.modelcontextprotocol/tasks").is_some());

    // 2. Stateless 2026-07-28 skills/list with per-request _meta.
    let (st, skills_resp) = post_mcp(
        &app,
        "skills/list",
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "skills/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{skills_resp}");
    let skills = skills_resp["result"]["skills"]
        .as_array()
        .expect("skills array");
    assert_eq!(skills.len(), 3);
    assert!(
        skills[0]["resources"][0]["digest"]
            .as_str()
            .is_some_and(|d| d.starts_with("sha256:"))
    );

    // 3. SEP-2663 async task creation via stateless tools/call.
    let client_caps_tasks = json!({
        "extensions": {
            "io.modelcontextprotocol/tasks": {}
        }
    });
    let (st, create_resp) = post_mcp(
        &app,
        "tools/call",
        Some("specter_scan_repo"),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "specter_scan_repo",
                "arguments": { "path": ".", "async_task": true },
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": client_caps_tasks
                }
            }
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{create_resp}");
    assert_eq!(
        create_resp["result"]["resultType"],
        json!("task"),
        "{create_resp}"
    );
    let task_id = create_resp["result"]["taskId"]
        .as_str()
        .expect("taskId")
        .to_string();

    // 4. Missing client tasks capability MUST return HTTP 400 + JSON-RPC -32021.
    let (err_st, err_resp) = post_mcp(
        &app,
        "tasks/get",
        Some(&task_id),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tasks/get",
            "params": {
                "taskId": task_id,
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        }),
    )
    .await;
    assert_eq!(err_st, StatusCode::BAD_REQUEST, "{err_resp}");
    assert_eq!(err_resp["error"]["code"], json!(-32021), "{err_resp}");

    // 5. Poll tasks/get on separate stateless requests until completed.
    let mut completed = None;
    for attempt in 0..40 {
        let (poll_st, poll_resp) = post_mcp(
            &app,
            "tasks/get",
            Some(&task_id),
            json!({
                "jsonrpc": "2.0",
                "id": 100 + attempt,
                "method": "tasks/get",
                "params": {
                    "taskId": task_id,
                    "_meta": {
                        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                        "io.modelcontextprotocol/clientCapabilities": client_caps_tasks
                    }
                }
            }),
        )
        .await;
        assert_eq!(poll_st, StatusCode::OK, "{poll_resp}");
        let status = poll_resp["result"]["status"].as_str().unwrap_or_default();
        if status == "completed" {
            completed = Some(poll_resp);
            break;
        }
        assert_ne!(status, "failed", "task failed: {poll_resp}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let done = completed.expect("task reached completed state");
    let report = &done["result"]["result"]["structuredContent"];
    let expected = specter_analyzer::scan_repository(std::path::Path::new(".")).unwrap();
    let cli: Value = serde_json::from_str(&serde_json::to_string(&expected).unwrap()).unwrap();
    assert!(report["metrics"]["maintenance_evidence"].is_object());
    for key in ["overall_score", "dimensions", "metrics", "findings"] {
        assert_eq!(report[key], cli[key], "async MCP and CLI differ on {key}");
    }

    // 6. tasks/cancel ack returns HTTP 200 + resultType == "complete".
    let (cancel_st, cancel_resp) = post_mcp(
        &app,
        "tasks/cancel",
        Some(&task_id),
        json!({
            "jsonrpc": "2.0",
            "id": 200,
            "method": "tasks/cancel",
            "params": {
                "taskId": task_id,
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": client_caps_tasks
                }
            }
        }),
    )
    .await;
    assert_eq!(cancel_st, StatusCode::OK, "{cancel_resp}");
    assert_eq!(
        cancel_resp["result"]["resultType"],
        json!("complete"),
        "{cancel_resp}"
    );
}
