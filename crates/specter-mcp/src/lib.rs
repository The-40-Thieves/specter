//! Official `rmcp 3.17.1` MCP server for Specter.
//!
//! Exposes Specter's governed software factory over **stdio** (`specter mcp`) and
//! **Streamable HTTP** (mounted at `/mcp` inside `specter-server`), including
//! **SEP-2640 Skills over MCP** (`io.modelcontextprotocol/skills`),
//! **SEP-2663 Tasks** (`io.modelcontextprotocol/tasks`),
//! **SEP-1865 `ui://` MCP Apps**, Antigravity side-pane/sidebar entrypoints,
//! `specter://` project resources, and workflow prompts.

mod handler;
pub mod params;
pub mod params_enterprise;
pub mod skills;
pub mod tasks;
mod tools_enterprise;
mod tools_impl;

use params_enterprise::{
    AttestAgentDecisionParams, CodeGraphParams, DiscoverToolsParams, ReviewBoardParams,
    RoadmapToolParams, RunCodingAgentParams, RunRecipeParams, RunSecurityToolsParams,
    ServiceHubParams, SymbolGraphParams, SyncConnectorParams, TemplatesFrameworksParams,
    VeilScanParams, WorkOrderToolParams,
};

use params::{
    ApproveGateParams, CreateProjectParams, GenerateStageParams, OpenGatePaneParams,
    OpenScorePaneParams, OpenSkillsPaneParams, PlanDbMigrationParams, PolicyEvaluateParams,
    ProjectIdParams, ReadSkillParams, RecordCommitProvenanceParams, ScanRepoParams,
    SyncGitHubParams, SyncLinearParams, VerifyEnvelopeParams, gate_inline_meta, gate_pane_meta,
    score_inline_meta, score_pane_meta, skills_pane_meta,
};
use rmcp::{
    ErrorData as McpError, RoleServer, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResponse, CallToolResult, ClientCapabilities, ContentBlock},
    service::RequestContext,
    tool, tool_router,
    transport::{
        stdio,
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use serde_json::json;
use specter_analyzer::{SqlDialectKind, plan_sql_migration};
use specter_core::{
    Ed25519Signer, Role, TenantContext, compile_app_context,
    domain::PERSONAL_ORG_ID,
    provenance::{DsseEnvelope, verify_dsse_envelope},
};
use specter_db::SpecterDb;
use specter_llm::{LlmConfig, LlmRouter};
use specter_policy::{builtin_policy_packs, evaluate_policies};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

pub const UI_PIPELINE_GATE_URI: &str = "ui://specter/pipeline-gate.html";
pub const UI_SPECTERSCORE_URI: &str = "ui://specter/specterscore.html";
pub const UI_SKILLS_EXPLORER_URI: &str = "ui://specter/skills-explorer.html";
pub const MCP_APP_MIME: &str = "text/html;profile=mcp-app";

/// Load an MCP App single-file HTML bundle from `apps/mcp-apps/dist/` (or `SPECTER_MCP_APPS_DIR`).
#[must_use]
#[tracing::instrument(level = "debug", skip_all)]
pub fn load_mcp_app_html(filename: &str) -> String {
    let mut candidates = Vec::new();
    if let Ok(dir) = std::env::var("SPECTER_MCP_APPS_DIR") {
        candidates.push(PathBuf::from(dir).join(filename));
    }
    candidates.push(PathBuf::from("apps/mcp-apps/dist").join(filename));
    for p in candidates {
        if let Ok(html) = std::fs::read_to_string(&p)
            && !html.is_empty()
        {
            return html;
        }
    }
    format!(
        "<!doctype html><html><body style='background:#0d1117;color:#e6edf3;font-family:system-ui;padding:16px'><h3>Specter MCP App ({filename})</h3><p>Run <code>npm run build:mcp-apps</code> to load the full interactive bundle.</p></body></html>"
    )
}

#[derive(Clone)]
pub struct SpecterMcpState {
    pub db: Option<SpecterDb>,
    pub signer: Arc<Ed25519Signer>,
    pub llm: LlmRouter,
    pub default_ctx: TenantContext,
}

impl std::fmt::Debug for SpecterMcpState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpecterMcpState")
            .field("has_db", &self.db.is_some())
            .field("key_id", &self.signer.key_id())
            .field("llm_provider", &self.llm.config().provider)
            .finish()
    }
}

impl SpecterMcpState {
    #[must_use]
    pub fn standalone() -> Self {
        let signer = Ed25519Signer::generate("specter-mcp-ephemeral")
            .unwrap_or_else(|_| Ed25519Signer::from_seed_bytes("specter-mcp-dev", [1u8; 32]));
        let llm = LlmRouter::new(LlmConfig::from_env())
            .unwrap_or_else(|_| LlmRouter::new(LlmConfig::mock()).expect("mock router"));
        Self {
            db: None,
            signer: Arc::new(signer),
            llm,
            default_ctx: TenantContext {
                org_id: PERSONAL_ORG_ID,
                actor_id: "local-mcp".to_string(),
                actor_role: Role::Owner,
            },
        }
    }
}

#[derive(Clone)]
pub struct SpecterMcpServer {
    pub(crate) state: Arc<SpecterMcpState>,
    pub(crate) skills: Arc<skills::SpecterSkillStore>,
    pub(crate) tasks: Arc<tasks::SpecterTaskStore>,
    #[allow(dead_code)]
    pub(crate) tool_router: ToolRouter<Self>,
}

impl std::fmt::Debug for SpecterMcpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpecterMcpServer")
            .field("state", &self.state)
            .field("skills", &self.skills.source_label())
            .field("tasks", &self.tasks)
            .finish()
    }
}

impl SpecterMcpServer {
    #[must_use]
    pub fn new(state: SpecterMcpState) -> Self {
        Self::new_with_shared(
            state,
            Arc::new(skills::SpecterSkillStore::load_default()),
            Arc::new(tasks::SpecterTaskStore::new()),
        )
    }

    #[must_use]
    pub fn new_with_shared(
        state: SpecterMcpState,
        skills: Arc<skills::SpecterSkillStore>,
        tasks: Arc<tasks::SpecterTaskStore>,
    ) -> Self {
        Self {
            state: Arc::new(state),
            skills,
            tasks,
            tool_router: Self::tool_router(),
        }
    }

    pub(crate) fn ensure_client_tasks_cap(
        context: &RequestContext<RoleServer>,
    ) -> Result<(), McpError> {
        let supported = context
            .client_capabilities()
            .is_some_and(|caps| caps.supports_tasks());
        if supported {
            Ok(())
        } else {
            Err(McpError::missing_required_client_capability(
                ClientCapabilities::builder().enable_tasks().build(),
            ))
        }
    }

    pub(crate) fn require_db(&self) -> Result<&SpecterDb, String> {
        self.state.db.as_ref().ok_or_else(|| {
            "database not connected; start with DATABASE_URL to use stateful tools".into()
        })
    }
}

#[tool_router]
impl SpecterMcpServer {
    #[tool(
        title = "Specter Gate",
        description = "Open the interactive Specter Pipeline Gate MCP App.",
        meta = gate_pane_meta()
    )]
    async fn specter_open_gate_pane(
        &self,
        Parameters(p): Parameters<OpenGatePaneParams>,
    ) -> Result<CallToolResult, McpError> {
        self.handle_open_gate_pane(p).await
    }

    #[tool(
        title = "SpecterScore",
        description = "Open the interactive SpecterScore Explorer MCP App.",
        meta = score_pane_meta()
    )]
    async fn specter_open_score_pane(
        &self,
        Parameters(p): Parameters<OpenScorePaneParams>,
    ) -> Result<CallToolResult, McpError> {
        self.handle_open_score_pane(p).await
    }

    #[tool(
        title = "Specter Skills",
        description = "Open the interactive Specter Skills Explorer MCP App (SEP-2640 skills & SHA-256 manifests).",
        meta = skills_pane_meta()
    )]
    async fn specter_open_skills_pane(
        &self,
        Parameters(p): Parameters<OpenSkillsPaneParams>,
    ) -> Result<CallToolResult, McpError> {
        self.handle_open_skills_pane(p).await
    }

    #[tool(
        description = "Read a SEP-2640 skill file (`skill://...`) and return its verified SHA-256 digest and size."
    )]
    async fn specter_read_skill(
        &self,
        Parameters(p): Parameters<ReadSkillParams>,
    ) -> Result<CallToolResult, McpError> {
        self.handle_read_skill(p).await
    }

    #[tool(
        description = "Run deterministic multi-language tree-sitter SpecterScore (0-100) health & security analysis on a repository (supports SEP-2663 async_task).",
        meta = score_inline_meta()
    )]
    async fn specter_scan_repo(
        &self,
        Parameters(p): Parameters<ScanRepoParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        if p.async_task == Some(true) {
            Self::ensure_client_tasks_cap(&context)?;
            let srv = self.clone();
            let created = self.tasks.spawn_tool_task("specter_scan_repo", async move {
                srv.handle_scan_repo(p).await
            });
            return Ok(CallToolResponse::Task(created));
        }
        Ok(CallToolResponse::Complete(self.handle_scan_repo(p).await?))
    }

    #[tool(
        description = "Evaluate a JSON spec or scan payload against embedded Regorus (OPA Rego v1) policy packs."
    )]
    #[tracing::instrument(level = "debug", skip_all)]
    async fn specter_policy_evaluate(
        &self,
        Parameters(p): Parameters<PolicyEvaluateParams>,
    ) -> String {
        match evaluate_policies(&builtin_policy_packs(), &p.input_json) {
            Ok(verdict) => serde_json::to_string_pretty(&verdict).unwrap_or_default(),
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        }
    }

    #[tool(
        description = "Parse multi-dialect SQL DDL and generate a PostgreSQL 17 migration plan with risks and rollback DDL."
    )]
    #[tracing::instrument(level = "debug", skip_all)]
    async fn specter_plan_db_migration(
        &self,
        Parameters(p): Parameters<PlanDbMigrationParams>,
    ) -> String {
        let dialect = SqlDialectKind::parse(p.source_dialect.as_deref().unwrap_or("postgres"));
        match plan_sql_migration(&p.sql, dialect) {
            Ok(plan) => serde_json::to_string_pretty(&plan).unwrap_or_default(),
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        }
    }

    #[tool(description = "Verify an Ed25519-signed in-toto v1 DSSE provenance envelope offline.")]
    #[tracing::instrument(level = "debug", skip_all)]
    async fn specter_verify_provenance(
        &self,
        Parameters(p): Parameters<VerifyEnvelopeParams>,
    ) -> String {
        let env: DsseEnvelope = match serde_json::from_value(p.envelope_json) {
            Ok(e) => e,
            Err(err) => {
                return json!({ "valid": false, "error": format!("invalid envelope: {err}") })
                    .to_string();
            }
        };
        match verify_dsse_envelope(&env, p.expected_pubkey_hex.as_deref()) {
            Ok(stmt) => json!({ "valid": true, "statement": stmt }).to_string(),
            Err(err) => json!({ "valid": false, "error": err.to_string() }).to_string(),
        }
    }

    #[tool(description = "Create a new multi-tenant project inside Specter.")]
    #[tracing::instrument(level = "debug", skip_all)]
    async fn specter_create_project(
        &self,
        Parameters(p): Parameters<CreateProjectParams>,
    ) -> String {
        let db = match self.require_db() {
            Ok(d) => d,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        crate::format_tool_result(
            db.create_project(
                &self.state.default_ctx,
                &p.slug,
                &p.name,
                p.description.as_deref().unwrap_or(""),
                p.journey_type.as_deref().unwrap_or("new_build"),
                p.repo_url.as_deref(),
            )
            .await,
        )
    }

    #[tool(
        description = "Generate a structured pipeline stage artifact with secret redaction and SHA-256 provenance logging."
    )]
    async fn specter_generate_stage(
        &self,
        Parameters(p): Parameters<GenerateStageParams>,
    ) -> String {
        self.handle_generate_stage(p).await
    }

    #[tool(
        description = "Evaluate policy gates and cryptographically sign (Ed25519 + DSSE/in-toto v1) an artifact stage gate.",
        meta = gate_inline_meta()
    )]
    async fn specter_approve_gate(
        &self,
        Parameters(p): Parameters<ApproveGateParams>,
    ) -> Result<CallToolResult, McpError> {
        self.handle_approve_gate(p).await
    }

    #[tool(
        description = "Compile and return the canonical SHA-256 App Context snapshot for a project."
    )]
    #[tracing::instrument(level = "debug", skip_all)]
    async fn specter_get_app_context(&self, Parameters(p): Parameters<ProjectIdParams>) -> String {
        let db = match self.require_db() {
            Ok(d) => d,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let Ok(project_id) = Uuid::parse_str(&p.project_id) else {
            return json!({ "ok": false, "error": "invalid project_id" }).to_string();
        };
        let project = match db.get_project(&self.state.default_ctx, project_id).await {
            Ok(pr) => pr,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        let artifacts = match db.list_artifacts(&self.state.default_ctx, project_id).await {
            Ok(a) => a,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        match compile_app_context(&project, &artifacts) {
            Ok(snap) => serde_json::to_string_pretty(&snap).unwrap_or_default(),
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        }
    }

    #[tool(
        description = "Link an approved story and coding-agent session to a Git commit/PR with an Ed25519 DSSE delivery attestation."
    )]
    async fn specter_record_commit_provenance(
        &self,
        Parameters(p): Parameters<RecordCommitProvenanceParams>,
    ) -> String {
        self.handle_record_commit_provenance(p).await
    }

    #[tool(
        description = "Sync GitHub repository metadata into Specter external_links (dry-run when GITHUB_TOKEN is unset)."
    )]
    async fn specter_sync_github(&self, Parameters(p): Parameters<SyncGitHubParams>) -> String {
        self.handle_sync_github(p).await
    }

    #[tool(
        description = "Push a Specter user story to Linear as an issue (dry-run when LINEAR_API_KEY is unset)."
    )]
    async fn specter_sync_linear(&self, Parameters(p): Parameters<SyncLinearParams>) -> String {
        self.handle_sync_linear(p).await
    }

    #[tool(
        description = "Build Code Knowledge Graph with PageRank, blast radius, 6 Architecture Rules, clones, and git co-changes."
    )]
    async fn specter_code_graph(&self, Parameters(p): Parameters<CodeGraphParams>) -> String {
        self.handle_code_graph(p).await
    }

    #[tool(
        description = "Read-only scan of installed local engineering CLIs and AI agent MCP configs on this machine."
    )]
    async fn specter_discover_local_tools(
        &self,
        Parameters(_p): Parameters<DiscoverToolsParams>,
    ) -> String {
        self.handle_discover_tools().await
    }

    #[tool(
        description = "Run installed local security scanners (trivy, gitleaks, osv-scanner, bandit, cargo-audit) and normalize findings (supports SEP-2663 async_task)."
    )]
    async fn specter_run_security_tools(
        &self,
        Parameters(p): Parameters<RunSecurityToolsParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        if p.async_task == Some(true) {
            Self::ensure_client_tasks_cap(&context)?;
            let srv = self.clone();
            let created = self
                .tasks
                .spawn_tool_task("specter_run_security_tools", async move {
                    let text = srv.handle_run_security_tools(p).await;
                    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
                });
            return Ok(CallToolResponse::Task(created));
        }
        let text = self.handle_run_security_tools(p).await;
        Ok(CallToolResponse::Complete(CallToolResult::success(vec![
            ContentBlock::text(text),
        ])))
    }

    #[tool(
        description = "Run the 4-persona Review Board plus Design-Time Security Agent on a pipeline artifact JSON."
    )]
    async fn specter_review_board(&self, Parameters(p): Parameters<ReviewBoardParams>) -> String {
        self.handle_review_board(p).await
    }

    #[tool(description = "Run always-on SpecterVeil PII tokenization / secret masking inspection.")]
    async fn specter_veil_scan(&self, Parameters(p): Parameters<VeilScanParams>) -> String {
        self.handle_veil_scan(p).await
    }

    #[tool(description = "Manage Work Orders (list, create, or prepare_commit with [WO-XXX] tag).")]
    async fn specter_work_order(&self, Parameters(p): Parameters<WorkOrderToolParams>) -> String {
        self.handle_work_order(p).await
    }

    #[tool(
        description = "Preview or execute a governed Work Order via claude, codex, grok, hermes, gemini, or mock coding agent (supports SEP-2663 async_task)."
    )]
    async fn specter_run_coding_agent(
        &self,
        Parameters(p): Parameters<RunCodingAgentParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        if p.async_task == Some(true) {
            Self::ensure_client_tasks_cap(&context)?;
            let srv = self.clone();
            let created = self
                .tasks
                .spawn_tool_task("specter_run_coding_agent", async move {
                    let text = srv.handle_run_coding_agent(p).await;
                    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
                });
            return Ok(CallToolResponse::Task(created));
        }
        let text = self.handle_run_coding_agent(p).await;
        Ok(CallToolResponse::Complete(CallToolResult::success(vec![
            ContentBlock::text(text),
        ])))
    }

    #[tool(
        description = "List or register services in the Specter Services Hub / Cloud Blueprint catalog."
    )]
    async fn specter_service_hub(&self, Parameters(p): Parameters<ServiceHubParams>) -> String {
        self.handle_service_hub(p).await
    }

    #[tool(
        description = "List the 28 built-in modernization templates and 9 industry compliance frameworks."
    )]
    async fn specter_templates_and_frameworks(
        &self,
        Parameters(p): Parameters<TemplatesFrameworksParams>,
    ) -> String {
        self.handle_templates_frameworks(p).await
    }

    #[tool(description = "List or create Product Roadmaps in Specter.")]
    async fn specter_roadmap(&self, Parameters(p): Parameters<RoadmapToolParams>) -> String {
        self.handle_roadmap(p).await
    }

    #[tool(
        description = "Sync Jira issue, GitLab repository, or Slack notification (dry-run when provider token is unset)."
    )]
    async fn specter_sync_connector(
        &self,
        Parameters(p): Parameters<SyncConnectorParams>,
    ) -> String {
        self.handle_sync_connector(p).await
    }

    #[tool(
        description = "Build Tree-sitter symbol-level call graph with blast radius, dead symbols, and optional SCIP JSON ingestion."
    )]
    async fn specter_symbol_graph(&self, Parameters(p): Parameters<SymbolGraphParams>) -> String {
        self.handle_symbol_graph(p).await
    }

    #[tool(
        description = "Preview or execute a deterministic AST refactoring recipe (clippy, rustfmt, ruff, biome, eslint, gofmt, OpenRewrite)."
    )]
    async fn specter_run_recipe(&self, Parameters(p): Parameters<RunRecipeParams>) -> String {
        self.handle_run_recipe(p).await
    }

    #[tool(
        description = "Sign an agent-decision/v0.1 in-toto v1 DSSE attestation and RFC 6962 TransparencyBundle."
    )]
    async fn specter_attest_agent_decision(
        &self,
        Parameters(p): Parameters<AttestAgentDecisionParams>,
    ) -> String {
        self.handle_attest_agent_decision(p).await
    }
}

/// Build an Axum/Tower-compatible Streamable HTTP MCP service mounted at `/mcp`.
/// Shares `skills` and `tasks` stores across all stateless `2026-07-28` HTTP requests.
#[must_use]
pub fn build_streamable_http_service(
    state: SpecterMcpState,
) -> StreamableHttpService<SpecterMcpServer, LocalSessionManager> {
    let skills = Arc::new(skills::SpecterSkillStore::load_default());
    let tasks = Arc::new(tasks::SpecterTaskStore::new());
    let mut cfg = StreamableHttpServerConfig::default();
    cfg.json_response = true;
    StreamableHttpService::new(
        move || {
            Ok(SpecterMcpServer::new_with_shared(
                state.clone(),
                Arc::clone(&skills),
                Arc::clone(&tasks),
            ))
        },
        Arc::new(LocalSessionManager::default()),
        cfg,
    )
}

/// Run the Specter MCP server over stdio.
pub async fn serve_stdio(
    state: SpecterMcpState,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let server = SpecterMcpServer::new(state);
    let running = server.serve(stdio()).await?;
    let _ = running.waiting().await?;
    Ok(())
}

/// Keep successful payloads directly deserializable by MCP consumers.
/// Errors use the same envelope across the database-backed tools.
fn format_tool_result<T: serde::Serialize, E: std::fmt::Display>(result: Result<T, E>) -> String {
    let encoded = result
        .map_err(|error| error.to_string())
        .and_then(|value| serde_json::to_string_pretty(&value).map_err(|error| error.to_string()));
    encoded.unwrap_or_else(|error| serde_json::json!({ "ok": false, "error": error }).to_string())
}

#[cfg(test)]
mod response_tests {
    use super::format_tool_result;
    use serde_json::{Value, json};

    #[test]
    fn database_tools_return_unwrapped_success_and_structured_failure() {
        let rows = json!([{"id": 1}]);
        let ok = format_tool_result(Ok::<_, String>(&rows));
        assert_eq!(serde_json::from_str::<Value>(&ok).unwrap(), rows);
        let err = format_tool_result(Err::<Value, _>("unavailable"));
        assert_eq!(
            serde_json::from_str::<Value>(&err).unwrap(),
            json!({"ok":false,"error":"unavailable"})
        );
    }
}
