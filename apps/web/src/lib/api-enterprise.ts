import { apiFetch, apiPost } from "./api";

export interface DiscoveredTool {
  name: string;
  category: string;
  path: string;
  integration_role: string;
}

export interface AgentConfigStatus {
  client: string;
  config_path: string;
  exists: boolean;
  valid_syntax?: boolean;
  syntax_error?: string | null;
  specter_registered: boolean;
}

export interface IdeClientConfig {
  id: string;
  name: string;
  command?: string;
  config_path?: string;
  stdio_config: string;
  http_config: string;
}

export interface EcosystemTemplateConfig {
  id: string;
  name: string;
  config_path: string;
  format: string;
  stdio_config: string;
  http_config: string;
}

export interface LocalToolchainReport {
  total_found: number;
  tools_by_category: Record<string, DiscoveredTool[]>;
  agent_configs: AgentConfigStatus[];
}

export interface KnowledgeGraphReport {
  repo_path: string;
  node_count: number;
  edge_count: number;
  top_nodes: GraphNode[];
  edges: GraphEdge[];
  architecture_rules: ArchitectureRule[];
  clones: RelatedFiles[];
  co_changes: RelatedFiles[];
}

export interface ReviewBoardReport {
  stage: string;
  verdict: string;
  consensus_score: number;
  votes: ReviewVote[];
  blockers: string[];
  action_items: string[];
  design_security: {
    overall_score: number;
    auth_coverage: number;
    secrets_handling: number;
    input_validation: number;
    dependency_risk: number;
    compliance_gaps: number;
    agentic_checks: ReviewCheck[];
  };
  regeneration_prompt: string;
}

export interface ServiceItem {
  id: string;
  slug: string;
  name: string;
  description: string;
  cloud_provider: string;
  monthly_cost_usd: number;
  created_at: string;
}

export interface InfraBlueprintSession {
  id: string;
  service_id: string;
  cloud_provider: string;
  terraform_hcl: string;
  cost_comparison_json: Record<string, number | string>;
  approval_status: string;
}

export interface TemplateItem {
  id: string;
  name: string;
  category: string;
  source_stack: string;
  target_stack: string;
  strategy: string;
  object_mappings: string[];
  quality_gates: string[];
}

export interface FrameworkCoverage {
  framework_id: string;
  name: string;
  industry: string;
  coverage_pct: number;
  band: string;
  matched_controls: string[];
  missing_controls: string[];
}

export interface ConnectorCatalogItem {
  id: string;
  name: string;
  category: string;
  auth_mode: string;
  allowlist_host: string;
  env_var_hint: string;
  configured: boolean;
}

export interface GraphNode {
  id: string;
  label: string;
  kind: string;
  loc: number;
  pagerank: number;
  blast_radius: number;
  degree: number;
}

export interface GraphEdge {
  from: string;
  to: string;
  relation: string;
  weight: number;
}

export interface ArchitectureRule {
  rule_id: string;
  name: string;
  status: string;
  count: number;
  examples: string[];
}

export interface ReviewVote {
  persona: string;
  role: string;
  vote: string;
  score: number;
  rationale: string;
  action_items: string[];
}

export interface ReviewCheck {
  id: string;
  name: string;
  status: string;
  finding: string;
}

export interface RelatedFiles {
  from: string;
  to: string;
  weight: number;
}

export interface ScanToolResult {
  tool: string;
  status: string;
  findings_count: number;
  duration_ms: number;
  note: string;
}

export interface ScanFinding {
  tool: string;
  rule_id: string;
  severity: string;
  file: string;
  line: number;
  message: string;
  fix_journey_prompt: string;
}

export interface CodeScan {
  tools: ScanToolResult[];
  findings: ScanFinding[];
}

export interface CodingAgentInput {
  runner: string;
  story_code: string;
  prompt: string;
  repo_path?: string;
  dry_run?: boolean;
}

export interface CodingAgentResult {
  runner: string;
  story_code: string;
  status: string;
  branch_name: string;
  commit_template: string;
  stdout_excerpt: string;
  stderr_excerpt: string;
}

export interface CreateServiceInput {
  slug: string;
  name: string;
  description?: string;
  cloud_provider?: string;
}

export interface BlueprintInput {
  cloud_provider?: string;
  cpu?: number;
  memory_gb?: number;
}

export interface Roadmap {
  id: string;
  name: string;
  year: number;
  description: string;
}

export interface CreateRoadmapInput {
  name: string;
  year: number;
  description?: string;
}

export interface RoadmapItem {
  id: string;
  title: string;
  quarter: string;
  status: string;
  epic_code: string;
  intent_stub: string;
}

export interface CreateRoadmapItemInput {
  title: string;
  quarter: string;
  epic_code?: string;
  intent_stub?: string;
}

export interface Framework {
  id: string;
  name: string;
  industry: string;
  standards: string[];
}

export interface FrameworkReport {
  frameworks: Framework[];
  coverage: FrameworkCoverage[];
}

export interface KbDocument {
  id: string;
  title: string;
  priority: string;
  stage_scope: string;
  folder: string;
}

export interface CreateDocumentInput {
  title: string;
  content_md: string;
  priority?: string;
  stage_scope?: string;
  folder?: string;
}

export interface CustomStage extends CreateStageInput {
  id: string;
}

export interface CreateStageInput {
  slug: string;
  name: string;
  position_after: string;
  requires_approval: boolean;
}

export interface Team {
  id: string;
  slug: string;
  name: string;
  description: string;
}

export interface CreateTeamInput {
  slug: string;
  name: string;
  description?: string;
}

export interface TenantSettings {
  default_model_tier: string;
  allow_unapproved_access: boolean;
  feature_flags_json: Record<string, boolean>;
}

export interface VeilLog {
  seq: number;
  surface: string;
  action: string;
  input_sha256: string;
  counts_json: Record<string, number>;
  created_at: string;
}

export interface VeilResult {
  transformed: string;
  action: string;
  counts: Record<string, number>;
}

export interface IdeConfigurations {
  server_exe: string;
  remote_mcp_url: string;
  clients: IdeClientConfig[];
  ecosystem_templates: EcosystemTemplateConfig[];
}

export interface AgentRun {
  id: string;
  runner: string;
  status: string;
  branch_name: string | null;
  duration_ms: number;
  created_at: string;
}

/** Inventory tools and agent configuration on the API host. */
export const localTools = () =>
  apiFetch<{ toolchain: LocalToolchainReport }>("/api/v1/tools/local");

/** Analyze a server-side path and return a bounded graph view. */
export const knowledgeGraph = (projectId: string, path: string) =>
  apiFetch<{ graph: KnowledgeGraphReport }>(`/api/v1/projects/${projectId}/knowledge-graph?path=${encodeURIComponent(path)}`);

/** Request the selected tools and inspect per-tool status even when there are no findings. */
export const runCodeScan = (projectId: string, path: string, tools: string[]) =>
  apiPost<{ scan: CodeScan }>(`/api/v1/projects/${projectId}/code-scan`, { path, tools });

/** Submit a story to a named runner. Set dry_run explicitly for previews. */
export const runCodingAgent = (projectId: string, body: CodingAgentInput) =>
  apiPost<{ run: CodingAgentResult }>(`/api/v1/projects/${projectId}/coding-agent/run`, body);

/** Collect persona votes, blockers and suggested revisions for one artifact. */
export const runReviewBoard = (artifactId: string) =>
  apiPost<{ review_board: ReviewBoardReport }>(`/api/v1/artifacts/${artifactId}/review-board`);

/** Read the tenant service inventory with monthly cost estimates in USD. */
export const listServices = () =>
  apiFetch<{ services: ServiceItem[] }>("/api/v1/services");

/** Register a service with an optional cloud provider preference. */
export const createService = (body: CreateServiceInput) =>
  apiPost<{ service: ServiceItem }>("/api/v1/services", body);

/** Generate a blueprint and compare costs using memory expressed in GB. */
export const runInfraBlueprint = (serviceId: string, body: BlueprintInput) =>
  apiPost<{ session: InfraBlueprintSession }>(`/api/v1/services/${serviceId}/infra-blueprint`, body);

/** Load available planning years and their roadmap IDs. */
export const listRoadmaps = () =>
  apiFetch<{ roadmaps: Roadmap[] }>("/api/v1/roadmaps");

/** Create a planning container before adding quarterly items. */
export const createRoadmap = (body: CreateRoadmapInput) =>
  apiPost<{ roadmap: { id: string; name: string; year: number } }>("/api/v1/roadmaps", body);

/** Fetch quarterly items by roadmap ID, including their epic references. */
export const listRoadmapItems = (id: string) =>
  apiFetch<{ items: RoadmapItem[] }>(`/api/v1/roadmaps/${id}/items`);

/** Attach a quarterly deliverable and optional intent stub to a roadmap. */
export const createRoadmapItem = (id: string, body: CreateRoadmapItemInput) =>
  apiPost<{ item: Record<string, unknown> }>(`/api/v1/roadmaps/${id}/items`, body);

/** Keep built-in migration templates separate from tenant-defined templates. */
export const listTemplates = () =>
  apiFetch<{ builtin: TemplateItem[]; custom: Array<Record<string, unknown>> }>("/api/v1/templates");

/** Retrieve framework definitions and coverage keyed by framework ID. */
export const listFrameworks = () =>
  apiFetch<FrameworkReport>("/api/v1/frameworks");

/** Load knowledge-base metadata without requesting document bodies. */
export const listKb = () =>
  apiFetch<{ documents: KbDocument[] }>("/api/v1/kb");

/** Submit Markdown and report the Veil action applied during ingestion. */
export const createKb = (body: CreateDocumentInput) =>
  apiPost<{ document: Record<string, unknown>; veil_action: string }>("/api/v1/kb", body);

/** Fetch stage placement and approval requirements for the tenant. */
export const listCustomStages = () =>
  apiFetch<{ stages: CustomStage[] }>("/api/v1/custom-stages");

/** Insert a tenant-defined stage after an existing stage. */
export const createCustomStage = (body: CreateStageInput) =>
  apiPost<{ stage: Record<string, unknown> }>("/api/v1/custom-stages", body);

/** Retrieve the tenant directory with stable team IDs and slugs. */
export const listTeams = () =>
  apiFetch<{ teams: Team[] }>("/api/v1/teams");

/** Register a team in the current tenant. */
export const createTeam = (body: CreateTeamInput) =>
  apiPost<{ team: Record<string, unknown> }>("/api/v1/teams", body);

/** Load model defaults, access settings and feature flags as a single snapshot. */
export const getTenantSettings = () =>
  apiFetch<{ settings: TenantSettings }>("/api/v1/settings/tenant");

/** Send the full settings object, including flags that should remain unchanged. */
export const updateTenantSettings = (body: TenantSettings) =>
  apiPost<{ settings: Record<string, unknown> }>("/api/v1/settings/tenant", body);

/** Read masking counts and input digests for past inspections. */
export const listVeilLogs = () =>
  apiFetch<{ logs: VeilLog[] }>("/api/v1/veil/logs");

/** Preview transformed text and category counts for a selected mode. */
export const inspectVeil = (text: string, mode: string) =>
  apiPost<{ result: VeilResult }>("/api/v1/veil/inspect", { text, mode });

/** Fetch aggregate delivery and usage indicators for the tenant. */
export const getInsights = () =>
  apiFetch<{ insights: Record<string, number> }>("/api/v1/analytics/insights");

/** Check which catalog integrations are configured on the server. */
export const getConnectorCatalog = () =>
  apiFetch<{ connectors: ConnectorCatalogItem[] }>("/api/v1/connectors/catalog");

/** Retrieve connection templates for both local and remote MCP clients. */
export const getIdeConfigs = () =>
  apiFetch<IdeConfigurations>("/api/v1/integrations/ide-configs");

/** Fetch recent runner outcomes, branch names and elapsed milliseconds. */
export const listAgentRuns = () =>
  apiFetch<{ runs: AgentRun[] }>("/api/v1/agent-runs");
