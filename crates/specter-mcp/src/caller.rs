//! Per-request identity for the Streamable HTTP transport.
//!
//! The HTTP host authenticates each request and attaches an [`McpCaller`]. Every
//! tool, resource and task call then runs as that caller. Requests that arrive over
//! HTTP without one are rejected. The stdio transport has no HTTP parts and keeps
//! using the local process identity.

use crate::{SpecterMcpServer, SpecterMcpState};
use rmcp::{
    ErrorData as McpError, RoleServer, model::JsonObject, service::RequestContext,
    transport::streamable_http_server::StreamableHttpServerConfig,
};
use serde_json::Value;
use specter_core::{Role, TenantContext};
use std::sync::Arc;

/// Verified identity attached to `http::request::Parts` by the HTTP host.
#[derive(Debug, Clone)]
pub struct McpCaller {
    pub ctx: TenantContext,
    /// Whether this caller may start processes on the server host.
    pub allow_exec: bool,
}

/// Tools a Viewer may call. New tools are denied to Viewers until listed here.
const VIEWER_TOOLS: &[&str] = &[
    "specter_open_gate_pane",
    "specter_open_score_pane",
    "specter_open_skills_pane",
    "specter_read_skill",
    "specter_scan_repo",
    "specter_policy_evaluate",
    "specter_plan_db_migration",
    "specter_verify_provenance",
    "specter_get_app_context",
    "specter_code_graph",
    "specter_symbol_graph",
    "specter_discover_local_tools",
    "specter_review_board",
    "specter_veil_scan",
    "specter_templates_and_frameworks",
];

/// Tools whose `list` action is read-only.
const LISTABLE_TOOLS: &[&str] = &[
    "specter_work_order",
    "specter_service_hub",
    "specter_roadmap",
];

/// Tools that start caller-influenced processes when `execute` is true.
const EXEC_TOOLS: &[&str] = &["specter_run_coding_agent", "specter_run_recipe"];

impl McpCaller {
    pub(crate) fn authorize(&self, tool: &str, args: Option<&JsonObject>) -> Result<(), McpError> {
        let arg = |key: &str| args.and_then(|a| a.get(key));
        if self.ctx.actor_role == Role::Viewer {
            let listing = LISTABLE_TOOLS.contains(&tool)
                && arg("action").and_then(Value::as_str) == Some("list");
            if !listing && !VIEWER_TOOLS.contains(&tool) {
                return Err(McpError::invalid_request(
                    format!("role 'viewer' is not permitted to call '{tool}'"),
                    None,
                ));
            }
        }
        let executes = arg("execute").and_then(Value::as_bool) == Some(true);
        if executes && !self.allow_exec && EXEC_TOOLS.contains(&tool) {
            return Err(McpError::invalid_request(
                format!(
                    "'{tool}' execution is disabled over HTTP (set SPECTER_ALLOW_REMOTE_EXEC=true to enable)"
                ),
                None,
            ));
        }
        Ok(())
    }
}

fn http_caller(context: &RequestContext<RoleServer>) -> Result<Option<McpCaller>, McpError> {
    let Some(parts) = context.extensions.get::<http::request::Parts>() else {
        return Ok(None);
    };
    parts
        .extensions
        .get::<McpCaller>()
        .cloned()
        .map(Some)
        .ok_or_else(|| McpError::invalid_request("unauthenticated MCP request", None))
}

impl SpecterMcpServer {
    /// Bind this server to the identity of the current request.
    pub(crate) fn for_request(
        &self,
        context: &RequestContext<RoleServer>,
    ) -> Result<(Self, Option<McpCaller>), McpError> {
        let Some(caller) = http_caller(context)? else {
            return Ok((self.clone(), None));
        };
        let mut scoped = self.clone();
        scoped.tasks = Arc::new(self.tasks.for_org(caller.ctx.org_id));
        scoped.state = Arc::new(SpecterMcpState {
            default_ctx: caller.ctx.clone(),
            ..(*self.state).clone()
        });
        Ok((scoped, Some(caller)))
    }
}

/// Hosts beyond loopback must be listed in `SPECTER_MCP_ALLOWED_HOSTS` (comma separated).
/// This guards browsers against DNS rebinding and is not an authentication check.
pub(crate) fn http_config() -> StreamableHttpServerConfig {
    let mut cfg = StreamableHttpServerConfig::default();
    cfg.json_response = true;
    if let Ok(hosts) = std::env::var("SPECTER_MCP_ALLOWED_HOSTS") {
        cfg.allowed_hosts.extend(
            hosts
                .split(',')
                .map(str::trim)
                .filter(|h| !h.is_empty())
                .map(str::to_string),
        );
    }
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    fn caller(actor_role: Role, allow_exec: bool) -> McpCaller {
        McpCaller {
            ctx: TenantContext {
                org_id: Uuid::nil(),
                actor_id: "t".into(),
                actor_role,
            },
            allow_exec,
        }
    }

    #[test]
    fn viewer_is_limited_to_read_only_tools() {
        let viewer = caller(Role::Viewer, true);
        let list = json!({ "action": "list" });
        let create = json!({ "action": "create" });
        assert!(viewer.authorize("specter_scan_repo", None).is_ok());
        assert!(
            viewer
                .authorize("specter_roadmap", list.as_object())
                .is_ok()
        );
        assert!(
            viewer
                .authorize("specter_roadmap", create.as_object())
                .is_err()
        );
        assert!(viewer.authorize("specter_create_project", None).is_err());
        assert!(viewer.authorize("some_future_tool", None).is_err());
    }

    #[test]
    fn execution_requires_explicit_permission_but_previews_do_not() {
        let run = json!({ "execute": true });
        for tool in EXEC_TOOLS {
            let denied = caller(Role::Owner, false);
            assert!(denied.authorize(tool, run.as_object()).is_err());
            assert!(denied.authorize(tool, None).is_ok());
            let allowed = caller(Role::Engineer, true);
            assert!(allowed.authorize(tool, run.as_object()).is_ok());
        }
    }
}
