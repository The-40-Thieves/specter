import { API_BASE, apiFetch, apiPost } from "./api";

export interface WorkOrderItem {
  id: string;
  code: string;
  epic: string;
  title: string;
  description: string;
  priority: string;
  status: string;
  execution_layer: number;
  depends_on: string[];
  branch_name: string | null;
}

export interface SnapshotItem {
  id: string;
  semver: string;
  ref_code: string;
  canonical_sha256: string;
  forked_from_id: string | null;
  created_at: string;
}

export interface SectionCommentItem {
  id: string;
  section_key: string;
  kind: string;
  body: string;
  author_id: string;
  resolved: boolean;
  created_at: string;
}

export interface CreateWorkOrderInput {
  code: string;
  title: string;
  epic?: string;
  priority?: string;
  description?: string;
  depends_on?: string[];
}

export interface BatchPlan {
  layers: string[][];
  actionable_count: number;
}

export interface AgentBatchInput {
  runner: string;
  mode: string;
  execute?: boolean;
}

export interface AgentBatchResult {
  mode: string;
  layers: string[][];
  runs: Array<Record<string, unknown>>;
}

export interface CreateCommentInput {
  section_key: string;
  kind: string;
  body: string;
}

export interface Approval {
  id: string;
  stage: string;
  decision: string;
  actor_id: string;
  ed25519_key_id: string;
  signature_hex: string;
  created_at: string;
}

export interface ScanComparison {
  comparable: boolean;
  previous_score?: number;
  current_score?: number;
  delta?: number;
  previous_grade?: string;
  current_grade?: string;
  message?: string;
}

export interface ShippingPipeline {
  id: string;
  name: string;
  last_status: string;
  steps_json: unknown[];
  preflight_json: Record<string, unknown>;
}

export interface McpCatalogEntry {
  id: string;
  slug: string;
  name: string;
  transport: string;
  endpoint_or_cmd: string;
  skill_group: string;
}

export interface McpCatalogInput {
  slug: string;
  name: string;
  transport: string;
  endpoint_or_cmd: string;
  skill_group?: string;
}

export interface A2aAgent {
  id: string;
  slug: string;
  name: string;
  agent_card_url: string;
  protocol_version: string;
}

export interface A2aAgentInput {
  slug: string;
  name: string;
  agent_card_url: string;
  protocol_version?: string;
}

export interface CustomPolicy {
  id: string;
  name: string;
  category: string;
  framework: string;
  stage_scope: string;
  enabled: boolean;
}

export interface CreatePolicyInput {
  name: string;
  category: string;
  framework: string;
  stage_scope: string;
  rule_description: string;
}

export interface StageValidationInput {
  slug: string;
  position_after: string;
  context_budget?: number;
}

export interface StageValidation {
  valid: boolean;
  errors: string[];
}

export interface RankedSymbol extends SymbolLocation {
  callers: number;
  callees: number;
  blast_radius: number;
}

export interface SymbolLocation {
  id: string;
  name: string;
  kind: string;
  file: string;
  line: number;
}

export interface SymbolSummary {
  symbol_count: number;
  edge_count: number;
  scip_imported: boolean;
  scip_symbols: number;
  top_symbols: RankedSymbol[];
  dead_symbols: SymbolLocation[];
}

export interface Recipe {
  id: string;
  name: string;
  language: string;
  tool: string;
  description: string;
  tool_installed: boolean;
}

export interface RunRecipeInput {
  recipe_id: string;
  repo_path?: string;
  dry_run?: boolean;
}

export interface RecipeResult {
  recipe_id: string;
  status: string;
  command_preview: string[];
  changed_files: string[];
  stdout_excerpt: string;
}

export interface VmcpServer {
  slug: string;
  name: string;
  transport: string;
  builtin: boolean;
}

export interface VmcpCallInput {
  server_slug: string;
  tool_name: string;
  arguments: Record<string, unknown>;
  mode?: string;
}

export interface TransparencyBundle {
  leaf_sha256: string;
  inclusion_root: string;
  log_origin: string;
}

export interface VmcpResponse {
  ok: boolean;
  veil_action: string;
  result: unknown;
  transparency_bundle: TransparencyBundle;
}

/** Process counters reset on API restart. Values are sampled independently. */
export interface HttpMetrics {
  /** Completed responses across all status classes. */
  requests_total: number;
  /** All 4xx and 5xx responses, including gateway timeouts. */
  errors_total: number;
  /** Subset of errors with a 5xx status. */
  server_errors_total: number;
  /** Subset of server errors with HTTP status 504. */
  gateway_timeouts_total: number;
  /** Sum of elapsed milliseconds over completed responses. */
  latency_ms_sum: number;
  /** Mean over completed responses since startup, in milliseconds. */
  avg_latency_ms: number;
  /** Active requests, including the current metrics request. */
  in_flight: number;
  /** Requests dropped before a response was recorded. */
  cancelled_total: number;
}

/** Load project tasks with dependency codes and execution layers. */
export const listWorkOrders = (projectId: string) =>
  apiFetch<{ work_orders: WorkOrderItem[] }>(`/api/v1/projects/${projectId}/work-orders`);

/** Refer to prerequisites by work order code in depends_on. */
export const createWorkOrder = (projectId: string, body: CreateWorkOrderInput) =>
  apiPost<{ work_order: WorkOrderItem }>(`/api/v1/projects/${projectId}/work-orders`, body);

/** Address the work order by ID when changing its lifecycle status. */
export const updateWorkOrderStatus = (woId: string, status: string) =>
  apiPost<{ work_order: WorkOrderItem }>(`/api/v1/work-orders/${woId}/status`, { status });

/** Compute execution layers without starting an agent batch. */
export const batchPlanWorkOrders = (projectId: string) =>
  apiPost<BatchPlan>(`/api/v1/projects/${projectId}/work-orders/batch-plan`);

/** Submit the runner and execution mode for dependency-ordered work. */
export const runCodingAgentBatch = (projectId: string, body: AgentBatchInput) =>
  apiPost<AgentBatchResult>(`/api/v1/projects/${projectId}/coding-agent/batch`, body);

/** Read available context revisions and their fork ancestry. */
export const listSnapshots = (projectId: string) =>
  apiFetch<{ snapshots: SnapshotItem[] }>(`/api/v1/projects/${projectId}/snapshots`);

/** Capture project context with an optional semantic version. */
export const createSnapshot = (projectId: string, semver?: string) =>
  apiPost<{ snapshot: SnapshotItem }>(`/api/v1/projects/${projectId}/snapshots`, { semver });

/** Derive a new revision from an existing snapshot ID. */
export const forkSnapshot = (snapshotId: string) =>
  apiPost<{ snapshot: SnapshotItem }>(`/api/v1/snapshots/${snapshotId}/fork`);

/** Load artifact comments including resolved discussion threads. */
export const listComments = (artifactId: string) =>
  apiFetch<{ comments: SectionCommentItem[] }>(`/api/v1/artifacts/${artifactId}/comments`);

/** Attach feedback to a specific section of an artifact. */
export const createComment = (artifactId: string, body: CreateCommentInput) =>
  apiPost<{ comment: SectionCommentItem }>(`/api/v1/artifacts/${artifactId}/comments`, body);

/** Mark an existing comment resolved and return its updated state. */
export const resolveComment = (commentId: string) =>
  apiPost<{ comment: SectionCommentItem }>(`/api/v1/comments/${commentId}/resolve`);

/** Build a download link without fetching or parsing the artifact. */
export const exportArtifactUrl = (artifactId: string, format: "md" | "json" | "html" | "csv") =>
  `${API_BASE}/api/v1/artifacts/${artifactId}/export?format=${format}`;

/** Read gate decisions with actor IDs and signature metadata. */
export const listApprovals = (projectId: string) =>
  apiFetch<{ approvals: Approval[] }>(`/api/v1/projects/${projectId}/approvals`);

/** Check comparable before reading scores for the latest two scans. */
export const compareScans = (projectId: string) =>
  apiFetch<ScanComparison>(`/api/v1/projects/${projectId}/scans/compare`);

/** Build a browser link with the server-side repository path encoded once. */
export const scanReportHtmlUrl = (projectId: string, path: string) =>
  `${API_BASE}/api/v1/projects/${projectId}/scans/report.html?path=${encodeURIComponent(path)}`;

/** Load pipeline steps, preflight settings and last known status. */
export const listShippingPipelines = (serviceId: string) =>
  apiFetch<{ pipelines: ShippingPipeline[] }>(`/api/v1/services/${serviceId}/shipping`);

/** Register a named pipeline for a service without starting a run. */
export const createShippingPipeline = (serviceId: string, name: string) =>
  apiPost<{ pipeline: Record<string, unknown> }>(`/api/v1/services/${serviceId}/shipping`, { name });

/** Read registered transports and their endpoint or command definitions. */
export const listMcpCatalog = () =>
  apiFetch<{ entries: McpCatalogEntry[] }>("/api/v1/mcp-catalog");

/** Register or update an MCP endpoint by slug. */
export const upsertMcpCatalog = (body: McpCatalogInput) =>
  apiPost<{ entry: Record<string, unknown> }>("/api/v1/mcp-catalog", body);

/** Read agent card URLs and supported protocol versions. */
export const listA2aAgents = () =>
  apiFetch<{ agents: A2aAgent[] }>("/api/v1/a2a-agents");

/** Associate an agent slug with its discovery card. */
export const upsertA2aAgent = (body: A2aAgentInput) =>
  apiPost<{ agent: Record<string, unknown> }>("/api/v1/a2a-agents", body);

/** Read tenant policy metadata and stage applicability. */
export const listCustomPolicies = () =>
  apiFetch<{ policies: CustomPolicy[] }>("/api/v1/custom-policies");

/** Save a rule description with its framework and stage scope. */
export const createCustomPolicy = (body: CreatePolicyInput) =>
  apiPost<{ policy: Record<string, unknown> }>("/api/v1/custom-policies", body);

/** Check stage placement and context budget before saving. */
export const validateCustomStage = (body: StageValidationInput) =>
  apiPost<StageValidation>("/api/v1/custom-stages/validate", body);

/** Parse pasted planning text into items for an existing roadmap. */
export const importRoadmapItems = (roadmapId: string, raw_text: string) =>
  apiPost<{ imported_count: number }>(`/api/v1/roadmaps/${roadmapId}/import`, { raw_text });

/** Read process-local HTTP counters independently of tenant analytics. */
export const metricsJson = () =>
  apiFetch<HttpMetrics>("/api/v1/metrics/json");

/** Fetch the ranked symbol sample and any SCIP import statistics. */
export const symbolGraph = (projectId: string, path: string) =>
  apiFetch<{ symbol_graph: SymbolSummary }>(`/api/v1/projects/${projectId}/symbol-graph?path=${encodeURIComponent(path)}`);

/** Discover available recipes with the installation status of each required tool. */
export const listRecipes = () =>
  apiFetch<{ recipes: Recipe[] }>("/api/v1/recipes");

/** Request a recipe preview or execution and inspect changed paths. */
export const runRecipe = (projectId: string, body: RunRecipeInput) =>
  apiPost<{ result: RecipeResult }>(`/api/v1/projects/${projectId}/recipes/run`, body);

/** Discover built-in and registered virtual MCP targets. */
export const vmcpServers = () =>
  apiFetch<{ servers: VmcpServer[] }>("/api/v1/vmcp/servers");

/** Dispatch a tool call and return its transparency receipt alongside the result. */
export const vmcpCall = (body: VmcpCallInput) =>
  apiPost<VmcpResponse>("/api/v1/vmcp/call", body);
