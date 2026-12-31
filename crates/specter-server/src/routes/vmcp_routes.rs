//! REST endpoints for:
//! - Live Virtual MCP Gateway (`vMCP`): `/api/v1/vmcp/servers`, `/tools`, `/call`
//! - Tree-sitter Symbol-Level Graph (+ SCIP): `/api/v1/projects/{id}/symbol-graph`
//! - Deterministic AST Refactoring Recipes: `/api/v1/recipes`, `/api/v1/projects/{id}/recipes/run`
//! - `agent-decision/v0.1` Signing & TransparencyBundle verification.

use crate::{
    ApiError, AppState, auth_ctx,
    rbac::{require_exec, require_writer},
    vmcp::{attest_vmcp_decision, call_http_mcp, call_self_tool, probe_stdio_mcp, self_tools_list},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_analyzer::{analyze_symbol_graph, builtin_refactoring_recipes, run_refactoring_recipe};
use specter_core::{
    Role, TransparencyBundle,
    veil::{VeilMode, veil_process},
    verify_transparency_bundle,
};
use std::path::PathBuf;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_vmcp_servers(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let mut servers = vec![json!({
        "slug": "specter-self",
        "name": "Specter Built-in Virtual MCP",
        "transport": "internal",
        "endpoint_or_cmd": "internal://specter-self",
        "skill_group": "governance",
        "builtin": true,
    })];
    let catalog = state
        .db
        .list_mcp_catalog(&ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    for c in catalog {
        servers.push(json!({
            "slug": c.slug,
            "name": c.name,
            "transport": c.transport,
            "endpoint_or_cmd": c.endpoint_or_cmd,
            "skill_group": c.skill_group,
            "builtin": false,
        }));
    }
    Ok(Json(json!({ "servers": servers })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct VmcpToolsReq {
    server_slug: String,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_vmcp_tools(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<VmcpToolsReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    if req.server_slug == "specter-self" {
        return Ok(Json(
            json!({ "server_slug": "specter-self", "tools": self_tools_list() }),
        ));
    }
    let catalog = state
        .db
        .list_mcp_catalog(&ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let Some(entry) = catalog.into_iter().find(|c| c.slug == req.server_slug) else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("unknown vMCP server '{}'", req.server_slug),
        ));
    };
    let tools = if entry.transport == "http" || entry.transport == "sse" {
        call_http_mcp(&entry.endpoint_or_cmd, "tools/list", json!({}))
            .await
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?
    } else {
        require_exec(&state)?;
        let cmd = entry.endpoint_or_cmd.clone();
        super::run_blocking(move || probe_stdio_mcp(&cmd, "tools/list", json!({})))
            .await?
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?
    };
    Ok(Json(
        json!({ "server_slug": req.server_slug, "tools": tools }),
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct VmcpCallReq {
    server_slug: String,
    tool_name: String,
    #[serde(default)]
    arguments: Value,
    mode: Option<String>, // read | write
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn call_vmcp_tool(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<VmcpCallReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let trace_id = Uuid::now_v7().to_string();
    let raw_in = serde_json::to_string(&req.arguments).unwrap_or_else(|_| "{}".into());
    let shielded_in = veil_process(&raw_in, VeilMode::Reversible);
    let mode = req.mode.as_deref().unwrap_or("read");
    let is_write = mode == "write"
        || req.tool_name.starts_with("create_")
        || req.tool_name.starts_with("delete_")
        || req.tool_name.starts_with("write_");

    // Viewer RBAC deny STILL produces a signed `agent-decision/v0.1` audit attestation.
    if is_write && ctx.actor_role == Role::Viewer {
        if let Ok((att, bundle, sig_hex)) = attest_vmcp_decision(
            &state.signer,
            &ctx,
            &req.server_slug,
            &req.tool_name,
            &shielded_in.transformed,
            None,
            "deny",
            shielded_in.action.as_str(),
            &trace_id,
        ) && let Err(e) = state
            .db
            .append_audit_event(
                &ctx,
                None,
                "vmcp.tool_denied",
                &json!({ "server": req.server_slug, "tool": req.tool_name, "sig_hex": sig_hex, "leaf_sha256": bundle.leaf_sha256, "attestation": att }),
            )
            .await
        {
            tracing::warn!(error = %e, "failed to append vmcp deny audit event");
        }
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            format!(
                "role '{}' is not permitted to invoke mutating vMCP tool '{}'",
                ctx.actor_role.as_str(),
                req.tool_name
            ),
        ));
    }

    let safe_args: Value =
        serde_json::from_str(&shielded_in.transformed).unwrap_or_else(|_| json!({}));
    let raw_result = if req.server_slug == "specter-self" {
        call_self_tool(&req.tool_name, &safe_args)
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?
    } else {
        let catalog = state
            .db
            .list_mcp_catalog(&ctx)
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let Some(entry) = catalog.into_iter().find(|c| c.slug == req.server_slug) else {
            return Err(ApiError(
                StatusCode::NOT_FOUND,
                format!("unknown vMCP server '{}'", req.server_slug),
            ));
        };
        if entry.transport == "http" || entry.transport == "sse" {
            call_http_mcp(
                &entry.endpoint_or_cmd,
                "tools/call",
                json!({ "name": req.tool_name, "arguments": safe_args }),
            )
            .await
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?
        } else {
            require_exec(&state)?;
            let cmd = entry.endpoint_or_cmd.clone();
            let tname = req.tool_name.clone();
            super::run_blocking(move || {
                probe_stdio_mcp(&cmd, "tools/call", json!({ "name": tname }))
            })
            .await?
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?
        }
    };

    let raw_out = serde_json::to_string(&raw_result).unwrap_or_else(|_| "{}".into());
    let shielded_out = veil_process(&raw_out, VeilMode::Reversible);
    let safe_result: Value = serde_json::from_str(&shielded_out.transformed).unwrap_or(raw_result);

    if let Err(e) = state
        .db
        .append_veil_log(
            &ctx,
            "vmcp_gateway",
            shielded_in.action.as_str(),
            &shielded_in.input_sha256,
            &shielded_in.output_sha256,
            &shielded_in.counts.to_json(),
        )
        .await
    {
        tracing::warn!(error = %e, "failed to record vmcp veil log");
    }

    let (attestation, bundle, sig_hex) = attest_vmcp_decision(
        &state.signer,
        &ctx,
        &req.server_slug,
        &req.tool_name,
        &shielded_in.transformed,
        Some(&shielded_out.transformed),
        "allow",
        shielded_in.action.as_str(),
        &trace_id,
    )
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Err(e) = state
        .db
        .append_audit_event(
            &ctx,
            None,
            "vmcp.tool_allowed",
            &json!({ "server": req.server_slug, "tool": req.tool_name, "veil_action": shielded_in.action.as_str(), "sig_hex": sig_hex, "leaf_sha256": bundle.leaf_sha256 }),
        )
        .await
    {
        tracing::warn!(error = %e, "failed to append vmcp allow audit event");
    }

    Ok(Json(json!({
        "ok": true,
        "server_slug": req.server_slug,
        "tool_name": req.tool_name,
        "veil_action": shielded_in.action.as_str(),
        "result": safe_result,
        "attestation": attestation,
        "transparency_bundle": bundle,
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct PathQuery {
    path: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_symbol_graph(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Query(q): Query<PathQuery>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    let target = PathBuf::from(q.path.unwrap_or_else(|| ".".into()));
    let report = super::run_blocking(move || analyze_symbol_graph(&target)).await?;
    Ok(Json(json!({ "symbol_graph": report })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_recipes(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let _ctx = auth_ctx(&headers, &state).await?;
    Ok(Json(json!({ "recipes": builtin_refactoring_recipes() })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RunRecipeReq {
    recipe_id: String,
    repo_path: Option<String>,
    dry_run: Option<bool>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn run_recipe(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(_project_id): Path<Uuid>,
    Json(req): Json<RunRecipeReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let dry_run = req.dry_run.unwrap_or(true);
    if !dry_run {
        require_exec(&state)?;
    }
    let raw_target = PathBuf::from(req.repo_path.unwrap_or_else(|| ".".into()));
    let target = specter_core::validate_workspace_dir(&raw_target)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let recipe_id = req.recipe_id.clone();
    let res =
        super::run_blocking(move || run_refactoring_recipe(&target, &recipe_id, dry_run)).await?;
    Ok(Json(json!({ "result": res })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct AttestDecisionReq {
    server_slug: Option<String>,
    tool_name: String,
    input_payload: Option<String>,
    output_payload: Option<String>,
    policy_decision: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn sign_agent_decision_endpoint(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<AttestDecisionReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let trace_id = Uuid::now_v7().to_string();
    let in_str = req.input_payload.unwrap_or_default();
    let shielded = veil_process(&in_str, VeilMode::Reversible);
    let (att, bundle, sig_hex) = attest_vmcp_decision(
        &state.signer,
        &ctx,
        req.server_slug.as_deref().unwrap_or("direct"),
        &req.tool_name,
        &shielded.transformed,
        req.output_payload.as_deref(),
        req.policy_decision.as_deref().unwrap_or("allow"),
        shielded.action.as_str(),
        &trace_id,
    )
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({
        "attestation": att,
        "signature_hex": sig_hex,
        "transparency_bundle": bundle,
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct VerifyBundleReq {
    bundle: TransparencyBundle,
    expected_pubkey_hex: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn verify_bundle_endpoint(Json(req): Json<VerifyBundleReq>) -> Json<Value> {
    match verify_transparency_bundle(&req.bundle, req.expected_pubkey_hex.as_deref()) {
        Ok(stmt) => Json(json!({ "valid": true, "statement": stmt })),
        Err(e) => Json(json!({ "valid": false, "error": e.to_string() })),
    }
}
