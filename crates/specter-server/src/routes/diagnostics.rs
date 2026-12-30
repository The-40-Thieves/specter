//! Diagnostics, SpecterVeil inspection and client integration metadata.

use crate::{ApiError, AppState, auth_ctx};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_connectors::connector_catalog;
use specter_core::veil::{VeilMode, veil_process};

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_veil_logs(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let logs = state
        .db
        .list_veil_logs(&ctx, 100)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "logs": logs })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct VeilInspectReq {
    text: String,
    mode: Option<String>,
    surface: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn inspect_veil(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<VeilInspectReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let mode = VeilMode::parse(req.mode.as_deref().unwrap_or("reversible"));
    let res = veil_process(&req.text, mode);
    if let Err(e) = state
        .db
        .append_veil_log(
            &ctx,
            req.surface.as_deref().unwrap_or("api_inspect"),
            res.action.as_str(),
            &res.input_sha256,
            &res.output_sha256,
            &res.counts.to_json(),
        )
        .await
    {
        tracing::warn!(error = %e, "failed to record veil log for inspect");
    }
    Ok(Json(json!({ "result": res })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_insights(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let summary = state
        .db
        .get_insights_summary(&ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "insights": summary })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_connector_catalog() -> Json<Value> {
    Json(json!({ "connectors": connector_catalog() }))
}

fn resolved_specter_exe() -> String {
    if let Ok(cur) = std::env::current_exe() {
        let s = cur.to_string_lossy().replace('\\', "/");
        let file = cur.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if (file == "specter.exe" || file == "specter") && !s.contains("/deps/") {
            return s;
        }
    }
    "specter".to_string()
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_ide_configs() -> Json<Value> {
    let exe = resolved_specter_exe();
    let base_url =
        std::env::var("SPECTER_PUBLIC_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let remote_mcp_url = format!("{}/mcp", base_url.trim_end_matches('/'));

    let std_stdio = json!({ "mcpServers": { "specter": { "command": exe, "args": ["mcp"] } } });
    let std_http = json!({ "mcpServers": { "specter": { "url": remote_mcp_url } } });
    let vscode_stdio =
        json!({ "servers": { "specter": { "type": "stdio", "command": exe, "args": ["mcp"] } } });
    let vscode_http =
        json!({ "servers": { "specter": { "type": "http", "url": remote_mcp_url } } });
    let opencode_stdio = json!({ "mcp": { "specter": { "type": "local", "command": [exe, "mcp"], "enabled": true } } });
    let opencode_http = json!({ "mcp": { "specter": { "type": "remote", "url": remote_mcp_url, "enabled": true } } });
    let toml_stdio = format!("[mcp_servers.specter]\ncommand = \"{exe}\"\nargs = [\"mcp\"]");
    let toml_http = format!("[mcp_servers.specter]\nurl = \"{remote_mcp_url}\"");
    let continue_stdio = format!(
        "name: specter-mcp\nversion: 0.0.1\nschema: v1\nmcpServers:\n  - name: specter\n    command: \"{exe}\"\n    args:\n      - mcp"
    );
    let continue_http = format!(
        "name: specter-mcp\nversion: 0.0.1\nschema: v1\nmcpServers:\n  - name: specter\n    url: \"{remote_mcp_url}\""
    );
    let hermes_stdio =
        format!("mcp_servers:\n  specter:\n    command: \"{exe}\"\n    args:\n      - \"mcp\"");
    let hermes_http = format!("mcp_servers:\n  specter:\n    url: \"{remote_mcp_url}\"");

    Json(json!({
        "server_exe": exe,
        "remote_mcp_url": remote_mcp_url,
        "clients": [
            { "id": "claude-code", "name": "Claude Code CLI", "config_path": "~/.claude.json", "command": format!("claude mcp add specter -s user -- {exe} mcp"), "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "claude-desktop", "name": "Claude Desktop", "config_path": "%APPDATA%\\Claude\\claude_desktop_config.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "codex", "name": "OpenAI Codex / ChatGPT Desktop", "command": format!("codex mcp add specter -- {exe} mcp"), "config_path": "~/.codex/config.toml", "stdio_config": toml_stdio, "http_config": toml_http },
            { "id": "grok", "name": "Grok Build CLI / Desktop", "command": format!("grok mcp add specter -s user -- {exe} mcp"), "config_path": "~/.grok/config.toml", "stdio_config": toml_stdio, "http_config": toml_http },
            { "id": "hermes", "name": "Hermes Agent CLI / Desktop", "command": format!("hermes mcp add specter --command {exe} --args mcp"), "config_path": "%LOCALAPPDATA%\\Hermes\\config.yaml", "stdio_config": hermes_stdio, "http_config": hermes_http },
            { "id": "gemini", "name": "Gemini CLI", "command": format!("gemini mcp add specter -s user {exe} mcp"), "config_path": "~/.gemini/settings.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "cursor", "name": "Cursor", "config_path": "~/.cursor/mcp.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "vscode", "name": "VS Code", "config_path": "%APPDATA%\\Code\\User\\mcp.json", "stdio_config": serde_json::to_string_pretty(&vscode_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&vscode_http).unwrap_or_default() },
            { "id": "opencode", "name": "OpenCode CLI / Desktop", "config_path": "~/.config/opencode/opencode.jsonc", "stdio_config": serde_json::to_string_pretty(&opencode_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&opencode_http).unwrap_or_default() },
            { "id": "windsurf", "name": "Windsurf", "config_path": "~/.codeium/windsurf/mcp_config.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "antigravity", "name": "Antigravity IDE", "config_path": "~/.gemini/config/plugins/specter/mcp_config.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "github-copilot", "name": "GitHub Copilot CLI", "config_path": "~/.copilot/mcp-config.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "kiro", "name": "AWS Kiro", "config_path": "~/.kiro/settings/mcp.json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "continue", "name": "Continue.dev", "config_path": "~/.continue/mcpServers/specter.yaml", "stdio_config": continue_stdio, "http_config": continue_http }
        ],
        "ecosystem_templates": [
            { "id": "zed", "name": "Zed Editor", "config_path": "~/.config/zed/settings.json", "format": "json", "stdio_config": serde_json::to_string_pretty(&json!({ "context_servers": { "specter": { "command": { "path": exe, "args": ["mcp"] } } } })).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&json!({ "context_servers": { "specter": { "url": remote_mcp_url } } })).unwrap_or_default() },
            { "id": "cline", "name": "Cline (VS Code)", "config_path": "cline_mcp_settings.json", "format": "json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "roo-code", "name": "Roo Code", "config_path": "mcp_settings.json", "format": "json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() },
            { "id": "goose", "name": "Block Goose CLI", "config_path": "~/.config/goose/config.yaml", "format": "yaml", "stdio_config": format!("extensions:\n  specter:\n    type: stdio\n    cmd: \"{exe}\"\n    args:\n      - mcp\n    enabled: true"), "http_config": format!("extensions:\n  specter:\n    type: streamable_http\n    uri: \"{remote_mcp_url}\"\n    enabled: true") },
            { "id": "jetbrains-ai", "name": "JetBrains AI Assistant", "config_path": "Settings -> Tools -> AI Assistant -> MCP", "format": "json", "stdio_config": serde_json::to_string_pretty(&std_stdio).unwrap_or_default(), "http_config": serde_json::to_string_pretty(&std_http).unwrap_or_default() }
        ]
    }))
}
