//! `ServerHandler` implementation exposing Specter's `ui://` MCP Apps resources,
//! `specter://projects/{id}/*` live resources, and workflow prompts.

use crate::{
    MCP_APP_MIME, SpecterMcpServer, UI_PIPELINE_GATE_URI, UI_SPECTERSCORE_URI, load_mcp_app_html,
};
use rmcp::{
    ErrorData as McpError, RoleServer,
    handler::server::ServerHandler,
    model::{
        ContentBlock, GetPromptRequestParams, GetPromptResponse, GetPromptResult,
        ListPromptsResult, ListResourcesResult, PaginatedRequestParams, Prompt, PromptArgument,
        PromptMessage, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult,
        Resource, ResourceContents, Role, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool_handler,
};
use specter_core::compile_app_context;
use uuid::Uuid;

#[tool_handler]
impl ServerHandler for SpecterMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_prompts()
                .build(),
        )
        .with_instructions(
            "Specter is an enterprise spec-first AI software factory. Read approved App Context before implementing, evaluate Regorus policy gates, sign approvals with Ed25519 DSSE, and record delivery provenance linking stories to commits.",
        )
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let items = vec![
            Resource::new(UI_PIPELINE_GATE_URI, "pipeline-gate")
                .with_title("Specter Pipeline Gate")
                .with_description("Interactive MCP App for architecture trade-offs, Regorus verdicts, and Ed25519 gate approvals.")
                .with_mime_type(MCP_APP_MIME),
            Resource::new(UI_SPECTERSCORE_URI, "specterscore")
                .with_title("SpecterScore™ Explorer")
                .with_description("Interactive MCP App for 8-dimension tree-sitter codebase health and NIST CSF grading.")
                .with_mime_type(MCP_APP_MIME),
        ];
        Ok(ListResourcesResult::with_all_items(items))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let uri = request.uri.as_str();
        if uri == UI_PIPELINE_GATE_URI {
            let html = load_mcp_app_html("pipeline-gate.html");
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(html, uri).with_mime_type(MCP_APP_MIME),
            ])
            .into());
        }
        if uri == UI_SPECTERSCORE_URI {
            let html = load_mcp_app_html("specterscore.html");
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(html, uri).with_mime_type(MCP_APP_MIME),
            ])
            .into());
        }
        if let Some(rest) = uri.strip_prefix("specter://projects/") {
            let mut parts = rest.splitn(2, '/');
            let pid_str = parts.next().unwrap_or_default();
            let resource = parts.next().unwrap_or_default();
            let db = self
                .require_db()
                .map_err(|e| McpError::internal_error(e, None))?;
            let project_id = Uuid::parse_str(pid_str)
                .map_err(|e| McpError::invalid_params(e.to_string(), None))?;
            let json_text = match resource {
                "context" => {
                    let project = db
                        .get_project(&self.state.default_ctx, project_id)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    let artifacts = db
                        .list_artifacts(&self.state.default_ctx, project_id)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    let snap = compile_app_context(&project, &artifacts)
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    serde_json::to_string_pretty(&snap).unwrap_or_default()
                }
                "rtm" => {
                    let links = db
                        .list_artifact_links(&self.state.default_ctx, project_id)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    serde_json::to_string_pretty(&links).unwrap_or_default()
                }
                "ledger" => {
                    let entries = db
                        .list_audit_ledger(&self.state.default_ctx, 100)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    serde_json::to_string_pretty(&entries).unwrap_or_default()
                }
                _ => return Err(McpError::resource_not_found(format!("unknown resource {uri}"), None)),
            };
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(json_text, uri).with_mime_type("application/json"),
            ])
            .into());
        }
        Err(McpError::resource_not_found(format!("unknown resource {uri}"), None))
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        let prompts = vec![
            Prompt::new(
                "spec_grounded_implement",
                Some("Implement an approved Specter user story strictly within its architecture constraints and policy guardrails."),
                Some(vec![PromptArgument::new("project_id").with_required(true)]),
            ),
            Prompt::new(
                "architecture_tradeoff_review",
                Some("Review 3 generated architecture options with explicit pros, cons, security boundaries, and failure modes."),
                Some(vec![PromptArgument::new("project_id").with_required(true)]),
            ),
            Prompt::new(
                "modernization_assessment",
                Some("Analyze a legacy repository via SpecterScore and draft a phased modernization blueprint."),
                Some(vec![PromptArgument::new("path").with_required(true)]),
            ),
        ];
        Ok(ListPromptsResult::with_all_items(prompts))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        let args = request.arguments.unwrap_or_default();
        let arg = |k: &str| {
            args.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("<missing>")
                .to_string()
        };
        let text = match request.name.as_str() {
            "spec_grounded_implement" => format!(
                "Fetch `specter_get_app_context` for project `{}` first. Implement the requested story strictly following approved ADRs and policy rules, then call `specter_record_commit_provenance` with the commit SHA and files touched.",
                arg("project_id")
            ),
            "architecture_tradeoff_review" => format!(
                "Review the architecture artifact for project `{}`. Compare all options across security isolation (RLS), latency, ops burden, and Regorus policy compliance, then recommend one option with explicit rationale.",
                arg("project_id")
            ),
            "modernization_assessment" => format!(
                "Run `specter_scan_repo` on `{}`. Summarize the 8-dimension SpecterScore, prioritize critical/high findings, and propose phased migration user stories.",
                arg("path")
            ),
            other => return Err(McpError::invalid_params(format!("unknown prompt '{other}'"), None)),
        };
        Ok(GetPromptResult::new(vec![PromptMessage::new(
            Role::User,
            ContentBlock::text(text),
        )])
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SpecterMcpState;

    #[test]
    fn mcp_app_fallback_html_is_valid() {
        let html = load_mcp_app_html("pipeline-gate.html");
        assert!(html.to_ascii_lowercase().contains("<!doctype html>"));
        let html2 = load_mcp_app_html("specterscore.html");
        assert!(html2.to_ascii_lowercase().contains("<!doctype html>"));
    }

    #[test]
    fn server_config_advertises_tools_resources_and_prompts() {
        let srv = SpecterMcpServer::new(SpecterMcpState::standalone());
        let info = srv.get_info();
        assert!(info.capabilities.tools.is_some());
        assert!(info.capabilities.resources.is_some());
        assert!(info.capabilities.prompts.is_some());
    }
}
