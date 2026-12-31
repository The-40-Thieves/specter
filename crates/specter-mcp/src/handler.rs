//! `ServerHandler` implementation exposing Specter's `ui://` MCP Apps resources,
//! `specter://projects/{id}/*` live resources, and workflow prompts.

use crate::{
    MCP_APP_MIME, SpecterMcpServer, UI_PIPELINE_GATE_URI, UI_SKILLS_EXPLORER_URI,
    UI_SPECTERSCORE_URI, load_mcp_app_html, params::app_resource_meta,
};
use rmcp::{
    ErrorData as McpError, RoleServer,
    handler::server::{ServerHandler, tool::ToolCallContext},
    model::{
        CallToolRequestParams, CallToolResponse, CancelTaskParams, ContentBlock,
        ExtensionCapabilities, GetPromptRequestParams, GetPromptResponse, GetPromptResult,
        GetSkillRequestParams, GetSkillResult, GetTaskParams, GetTaskResult, JsonObject,
        ListPromptsResult, ListResourceTemplatesResult, ListResourcesResult, ListSkillsResult,
        PaginatedRequestParams, Prompt, PromptArgument, PromptMessage,
        ReadResourceDirectoryRequestParams, ReadResourceDirectoryResult, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ResourceTemplate,
        Role, ServerCapabilities, ServerConfig, UpdateTaskParams,
    },
    service::RequestContext,
    tool_handler,
};
use serde_json::json;
use specter_core::compile_app_context;
use uuid::Uuid;

pub const UI_EXTENSION_ID: &str = "io.modelcontextprotocol/ui";

#[tool_handler]
impl ServerHandler for SpecterMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut caps = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .enable_skills_with_directory_read()
            .enable_tasks()
            .build();
        let mut ui_settings = JsonObject::new();
        ui_settings.insert("mimeTypes".into(), json!([MCP_APP_MIME]));
        caps.extensions
            .get_or_insert_with(ExtensionCapabilities::new)
            .insert(UI_EXTENSION_ID.to_string(), ui_settings);
        ServerConfig::new(caps).with_instructions(
            "Specter is an enterprise spec-first AI software factory. Discover SEP-2640 skills (`skills/list` / `skills/get`), read approved App Context before implementing, evaluate Regorus policy gates, sign approvals with Ed25519 DSSE, and record delivery provenance linking stories to commits.",
        )
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let (scoped, caller) = self.for_request(&context)?;
        if let Some(caller) = caller {
            caller.authorize(&request.name, request.arguments.as_ref())?;
        }
        let call = ToolCallContext::new(&scoped, request, context);
        scoped.tool_router.call(call).await
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let mut items = vec![
            Resource::new(UI_PIPELINE_GATE_URI, "pipeline-gate")
                .with_title("Specter Pipeline Gate")
                .with_description("Interactive MCP App for architecture trade-offs, Regorus verdicts, and Ed25519 gate approvals.")
                .with_mime_type(MCP_APP_MIME)
                .with_meta(app_resource_meta()),
            Resource::new(UI_SPECTERSCORE_URI, "specterscore")
                .with_title("SpecterScore™ Explorer")
                .with_description("Interactive MCP App for 8-dimension tree-sitter codebase health and NIST CSF grading.")
                .with_mime_type(MCP_APP_MIME)
                .with_meta(app_resource_meta()),
            Resource::new(UI_SKILLS_EXPLORER_URI, "skills-explorer")
                .with_title("Specter Skills Explorer")
                .with_description("Interactive MCP App for SEP-2640 Skills over MCP manifests, SHA-256 verification, and on-demand skill loading.")
                .with_mime_type(MCP_APP_MIME)
                .with_meta(app_resource_meta()),
        ];
        items.extend(self.skills.resources());
        Ok(ListResourcesResult::with_all_items(items))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        let templates = vec![
            ResourceTemplate::new("skill://{skill}/{path}", "skill-file")
                .with_title("Specter Skill File")
                .with_description("Read SKILL.md or supporting references served under the SEP-2640 Skills extension.")
                .with_mime_type("text/markdown"),
            ResourceTemplate::new("specter://projects/{project_id}/{resource}", "project-resource")
                .with_title("Specter Project Resource")
                .with_description("Live JSON resource for `context`, `rtm`, or `ledger` of a Specter project.")
                .with_mime_type("application/json"),
        ];
        Ok(ListResourceTemplatesResult::with_all_items(templates))
    }

    async fn list_skills(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListSkillsResult, McpError> {
        Ok(self.skills.list_skills())
    }

    async fn get_skill(
        &self,
        request: GetSkillRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetSkillResult, McpError> {
        self.skills.get_skill(&request.uri)
    }

    async fn read_resource_directory(
        &self,
        request: ReadResourceDirectoryRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceDirectoryResult, McpError> {
        self.skills.read_resource_directory(&request.uri)
    }

    async fn get_task(
        &self,
        request: GetTaskParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetTaskResult, McpError> {
        let (scoped, _) = self.for_request(&context)?;
        scoped.tasks.get_task(&request.task_id)
    }

    async fn update_task(
        &self,
        request: UpdateTaskParams,
        context: RequestContext<RoleServer>,
    ) -> Result<(), McpError> {
        let (scoped, _) = self.for_request(&context)?;
        scoped
            .tasks
            .update_task(&request.task_id, request.input_responses)
    }

    async fn cancel_task(
        &self,
        request: CancelTaskParams,
        context: RequestContext<RoleServer>,
    ) -> Result<(), McpError> {
        let (scoped, _) = self.for_request(&context)?;
        scoped.tasks.cancel_task(&request.task_id)
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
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
        if uri == UI_SKILLS_EXPLORER_URI {
            let html = load_mcp_app_html("skills-explorer.html");
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(html, uri).with_mime_type(MCP_APP_MIME),
            ])
            .into());
        }
        if uri.starts_with("skill://") {
            return self
                .skills
                .read_resource(uri)
                .map(Into::into)
                .ok_or_else(|| {
                    McpError::resource_not_found(format!("unknown skill resource {uri}"), None)
                });
        }
        if let Some(rest) = uri.strip_prefix("specter://projects/") {
            let mut parts = rest.splitn(2, '/');
            let pid_str = parts.next().unwrap_or_default();
            let resource = parts.next().unwrap_or_default();
            let (scoped, _) = self.for_request(&context)?;
            let db = scoped
                .require_db()
                .map_err(|e| McpError::internal_error(e, None))?;
            let project_id = Uuid::parse_str(pid_str)
                .map_err(|e| McpError::invalid_params(e.to_string(), None))?;
            let json_text = match resource {
                "context" => {
                    let project = db
                        .get_project(&scoped.state.default_ctx, project_id)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    let artifacts = db
                        .list_artifacts(&scoped.state.default_ctx, project_id)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    let snap = compile_app_context(&project, &artifacts)
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    serde_json::to_string_pretty(&snap).unwrap_or_default()
                }
                "rtm" => {
                    let links = db
                        .list_artifact_links(&scoped.state.default_ctx, project_id)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    serde_json::to_string_pretty(&links).unwrap_or_default()
                }
                "ledger" => {
                    let entries = db
                        .list_audit_ledger(&scoped.state.default_ctx, 100)
                        .await
                        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
                    serde_json::to_string_pretty(&entries).unwrap_or_default()
                }
                _ => {
                    return Err(McpError::resource_not_found(
                        format!("unknown resource {uri}"),
                        None,
                    ));
                }
            };
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(json_text, uri).with_mime_type("application/json"),
            ])
            .into());
        }
        Err(McpError::resource_not_found(
            format!("unknown resource {uri}"),
            None,
        ))
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        let prompts = vec![
            Prompt::new(
                "spec_grounded_implement",
                Some(
                    "Implement an approved Specter user story strictly within its architecture constraints and policy guardrails.",
                ),
                Some(vec![PromptArgument::new("project_id").with_required(true)]),
            ),
            Prompt::new(
                "architecture_tradeoff_review",
                Some(
                    "Review 3 generated architecture options with explicit pros, cons, security boundaries, and failure modes.",
                ),
                Some(vec![PromptArgument::new("project_id").with_required(true)]),
            ),
            Prompt::new(
                "modernization_assessment",
                Some(
                    "Analyze a legacy repository via SpecterScore and draft a phased modernization blueprint.",
                ),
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
            other => {
                return Err(McpError::invalid_params(
                    format!("unknown prompt '{other}'"),
                    None,
                ));
            }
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
        for name in [
            "pipeline-gate.html",
            "specterscore.html",
            "skills-explorer.html",
        ] {
            let html = load_mcp_app_html(name);
            assert!(
                html.to_ascii_lowercase().contains("<!doctype html>"),
                "{name}"
            );
        }
    }

    #[test]
    fn server_config_advertises_tools_resources_prompts_skills_and_ui() {
        let srv = SpecterMcpServer::new(SpecterMcpState::standalone());
        let info = srv.get_info();
        assert!(info.capabilities.tools.is_some());
        assert!(info.capabilities.resources.is_some());
        assert!(info.capabilities.prompts.is_some());
        assert!(
            info.capabilities.skills().is_some_and(|s| s.directory_read),
            "must advertise SEP-2640 skills with directoryRead"
        );
        assert!(
            info.capabilities
                .extensions
                .as_ref()
                .is_some_and(|ext| ext.contains_key(UI_EXTENSION_ID)),
            "must advertise io.modelcontextprotocol/ui extension"
        );
        assert!(
            info.capabilities.supports_tasks(),
            "must advertise SEP-2663 io.modelcontextprotocol/tasks extension"
        );
    }
}
