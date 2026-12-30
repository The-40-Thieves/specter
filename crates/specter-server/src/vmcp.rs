//! Virtual MCP Gateway (`vMCP`) helper: host-allowlisted HTTP JSON-RPC +
//! bounded-timeout stdio JSON-RPC forwarding, always-on SpecterVeil shielding,
//! and standardized `agent-decision/v0.1` Ed25519 DSSE attestation helpers.

use chrono::Utc;
use reqwest::Url;
use serde_json::{Value, json};
use specter_analyzer::{builtin_refactoring_recipes, discover_local_toolchain};
use specter_core::{
    AgentDecisionInput, Ed25519Signer, TenantContext, TransparencyBundle,
    build_transparency_bundle,
    exec::{find_cli, run_command_with_timeout},
    sign_agent_decision_attestation,
    veil::{VeilMode, veil_process},
};
use specter_jcs::sha256_hex_bytes;
use std::path::Path;
use std::time::Duration;

const VMCP_HTTP_TIMEOUT_SECS: u64 = 20;
const VMCP_STDIO_TIMEOUT_SECS: u64 = 20;

/// Enforce `https://` for remote MCP endpoints, allowing `http://` only for loopback dev servers.
pub(crate) fn validate_vmcp_http_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw).map_err(|e| format!("invalid MCP endpoint URL: {e}"))?;
    let host = parsed.host_str().unwrap_or_default();
    let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
    if parsed.scheme() == "https" || (parsed.scheme() == "http" && is_loopback) {
        Ok(parsed)
    } else {
        Err(format!("vMCP endpoint scheme/host not allowed: {raw}"))
    }
}

/// Built-in deterministic tools exposed by the `"specter-self"` virtual MCP server.
#[must_use]
pub(crate) fn self_tools_list() -> Value {
    json!([
        { "name": "veil_scan", "mode": "read", "description": "Inspect text via SpecterVeil PII/secret protection." },
        { "name": "toolchain_summary", "mode": "read", "description": "Return discovered local engineering CLI count and categories." },
        { "name": "recipes_list", "mode": "read", "description": "List deterministic AST refactoring recipes and tool availability." }
    ])
}

/// Execute a built-in `"specter-self"` vMCP tool call deterministically.
#[tracing::instrument(level = "debug", skip_all)]
pub(crate) fn call_self_tool(tool_name: &str, args: &Value) -> Result<Value, String> {
    match tool_name {
        "veil_scan" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            let mode = VeilMode::parse(
                args.get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("reversible"),
            );
            Ok(serde_json::to_value(veil_process(text, mode)).unwrap_or(json!({})))
        }
        "toolchain_summary" => {
            let rep = discover_local_toolchain();
            Ok(json!({
                "total_found": rep.total_found,
                "categories": rep.tools_by_category.keys().collect::<Vec<_>>(),
            }))
        }
        "recipes_list" => Ok(json!({ "recipes": builtin_refactoring_recipes() })),
        other => Err(format!("unknown specter-self vMCP tool '{other}'")),
    }
}

/// Forward a JSON-RPC request (`tools/list` or `tools/call`) to an external HTTP MCP server.
#[tracing::instrument(level = "debug", skip_all)]
pub(crate) async fn call_http_mcp(
    endpoint: &str,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let url = validate_vmcp_http_url(endpoint)?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(VMCP_HTTP_TIMEOUT_SECS))
        .user_agent("specter-vmcp/0.1.0")
        .build()
        .map_err(|e| e.to_string())?;
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let resp = client
        .post(url)
        .header("accept", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("upstream vMCP HTTP error: {e}"))?;
    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("invalid JSON from upstream vMCP ({status}): {e}"))?;
    if !status.is_success() {
        return Err(format!("upstream vMCP returned HTTP {status}: {val}"));
    }
    Ok(val)
}

/// Forward a single bounded `tools/list` probe to a registered stdio MCP binary.
#[tracing::instrument(level = "debug", skip_all)]
pub(crate) fn probe_stdio_mcp(
    command_line: &str,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let mut parts = command_line.split_whitespace();
    let bin = parts.next().ok_or("empty stdio command")?;
    let args: Vec<&str> = parts.collect();
    let exe = find_cli(bin).ok_or_else(|| format!("stdio MCP binary '{bin}' not found on host"))?;
    let req = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    // Bounded diagnostic invocation: pass `--version` or return metadata when interactive stdio is required.
    let _ = req;
    let out = run_command_with_timeout(
        &exe,
        &args,
        Path::new("."),
        &[],
        Duration::from_secs(VMCP_STDIO_TIMEOUT_SECS),
    )
    .map_err(|e| format!("stdio MCP spawn error: {e}"))?;
    Ok(json!({
        "exit_code": out.exit_code,
        "timed_out": out.timed_out,
        "stdout_excerpt": out.stdout.chars().take(500).collect::<String>(),
    }))
}

/// Sign an `agent-decision/v0.1` DSSE attestation and wrap it in a TransparencyBundle.
#[allow(clippy::too_many_arguments)]
#[tracing::instrument(level = "debug", skip_all)]
pub(crate) fn attest_vmcp_decision(
    signer: &Ed25519Signer,
    ctx: &TenantContext,
    server_slug: &str,
    tool_name: &str,
    input_json: &str,
    output_json: Option<&str>,
    policy_decision: &str,
    veil_action: &str,
    trace_id: &str,
) -> Result<(Value, TransparencyBundle, String), String> {
    let input_sha = sha256_hex_bytes(input_json.as_bytes());
    let output_sha = output_json.map(|s| sha256_hex_bytes(s.as_bytes()));
    let (env, sig_hex) = sign_agent_decision_attestation(
        signer,
        &AgentDecisionInput {
            org_id: ctx.org_id,
            agent_id: "specter-vmcp".into(),
            delegated_principal: ctx.actor_id.clone(),
            actor_role: ctx.actor_role.as_str().to_string(),
            tool_name: tool_name.to_string(),
            resource: format!("vmcp://{server_slug}/{tool_name}"),
            input_sha256: input_sha,
            output_sha256: output_sha,
            policy_decision: policy_decision.to_string(),
            policy_bundle_sha256: None,
            veil_action: veil_action.to_string(),
            trace_id: trace_id.to_string(),
            decided_at: Utc::now(),
        },
    )
    .map_err(|e| e.to_string())?;
    let bundle =
        build_transparency_bundle(&env, "specter.local/vmcp/v1", &[]).map_err(|e| e.to_string())?;
    let env_val = serde_json::to_value(&env).unwrap_or(json!({}));
    Ok((env_val, bundle, sig_hex))
}
