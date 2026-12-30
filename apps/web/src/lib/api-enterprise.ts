import { API_BASE } from "./api";

async function efetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: { "Content-Type": "application/json", ...(init?.headers ?? {}) },
    cache: "no-store",
  });
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const err = (await res.json()) as { error?: string };
      if (err.error) msg = err.error;
    } catch {
      // keep status text
    }
    throw new Error(msg);
  }
  return (await res.json()) as T;
}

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
  specter_registered: boolean;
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
  top_nodes: Array<{ id: string; label: string; kind: string; loc: number; pagerank: number; blast_radius: number; degree: number }>;
  edges: Array<{ from: string; to: string; relation: string; weight: number }>;
  architecture_rules: Array<{ rule_id: string; name: string; status: string; count: number; examples: string[] }>;
  clones: Array<{ from: string; to: string; weight: number }>;
  co_changes: Array<{ from: string; to: string; weight: number }>;
}

export interface ReviewBoardReport {
  stage: string;
  verdict: string;
  consensus_score: number;
  votes: Array<{ persona: string; role: string; vote: string; score: number; rationale: string; action_items: string[] }>;
  blockers: string[];
  action_items: string[];
  design_security: {
    overall_score: number;
    auth_coverage: number;
    secrets_handling: number;
    input_validation: number;
    dependency_risk: number;
    compliance_gaps: number;
    agentic_checks: Array<{ id: string; name: string; status: string; finding: string }>;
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

export const enterpriseApi = {
  localTools: () => efetch<{ toolchain: LocalToolchainReport }>("/api/v1/tools/local"),
  knowledgeGraph: (projectId: string, path: string) =>
    efetch<{ graph: KnowledgeGraphReport }>(`/api/v1/projects/${projectId}/knowledge-graph?path=${encodeURIComponent(path)}`),
  runCodeScan: (projectId: string, path: string, tools: string[]) =>
    efetch<{ scan: { tools: Array<{ tool: string; status: string; findings_count: number; duration_ms: number; note: string }>; findings: Array<{ tool: string; rule_id: string; severity: string; file: string; line: number; message: string; fix_journey_prompt: string }> } }>(
      `/api/v1/projects/${projectId}/code-scan`,
      { method: "POST", body: JSON.stringify({ path, tools }) },
    ),
  runCodingAgent: (projectId: string, body: { runner: string; story_code: string; prompt: string; repo_path?: string; dry_run?: boolean }) =>
    efetch<{ run: { runner: string; story_code: string; status: string; branch_name: string; commit_template: string; stdout_excerpt: string; stderr_excerpt: string } }>(
      `/api/v1/projects/${projectId}/coding-agent/run`,
      { method: "POST", body: JSON.stringify(body) },
    ),
  runReviewBoard: (artifactId: string) =>
    efetch<{ review_board: ReviewBoardReport }>(`/api/v1/artifacts/${artifactId}/review-board`, { method: "POST" }),
  listServices: () => efetch<{ services: ServiceItem[] }>("/api/v1/services"),
  createService: (body: { slug: string; name: string; description?: string; cloud_provider?: string }) =>
    efetch<{ service: ServiceItem }>("/api/v1/services", { method: "POST", body: JSON.stringify(body) }),
  runInfraBlueprint: (serviceId: string, body: { cloud_provider?: string; cpu?: number; memory_gb?: number }) =>
    efetch<{ session: InfraBlueprintSession }>(`/api/v1/services/${serviceId}/infra-blueprint`, { method: "POST", body: JSON.stringify(body) }),
  listRoadmaps: () => efetch<{ roadmaps: Array<{ id: string; name: string; year: number; description: string }> }>("/api/v1/roadmaps"),
  createRoadmap: (body: { name: string; year: number; description?: string }) =>
    efetch<{ roadmap: { id: string; name: string; year: number } }>("/api/v1/roadmaps", { method: "POST", body: JSON.stringify(body) }),
  listRoadmapItems: (id: string) => efetch<{ items: Array<{ id: string; title: string; quarter: string; status: string; epic_code: string; intent_stub: string }> }>(`/api/v1/roadmaps/${id}/items`),
  createRoadmapItem: (id: string, body: { title: string; quarter: string; epic_code?: string; intent_stub?: string }) =>
    efetch<{ item: Record<string, unknown> }>(`/api/v1/roadmaps/${id}/items`, { method: "POST", body: JSON.stringify(body) }),
  listTemplates: () => efetch<{ builtin: TemplateItem[]; custom: Array<Record<string, unknown>> }>("/api/v1/templates"),
  listFrameworks: () => efetch<{ frameworks: Array<{ id: string; name: string; industry: string; standards: string[] }>; coverage: FrameworkCoverage[] }>("/api/v1/frameworks"),
  listKb: () => efetch<{ documents: Array<{ id: string; title: string; priority: string; stage_scope: string; folder: string }> }>("/api/v1/kb"),
  createKb: (body: { title: string; content_md: string; priority?: string; stage_scope?: string; folder?: string }) =>
    efetch<{ document: Record<string, unknown>; veil_action: string }>("/api/v1/kb", { method: "POST", body: JSON.stringify(body) }),
  listCustomStages: () => efetch<{ stages: Array<{ id: string; slug: string; name: string; position_after: string; requires_approval: boolean }> }>("/api/v1/custom-stages"),
  createCustomStage: (body: { slug: string; name: string; position_after: string; requires_approval: boolean }) =>
    efetch<{ stage: Record<string, unknown> }>("/api/v1/custom-stages", { method: "POST", body: JSON.stringify(body) }),
  listTeams: () => efetch<{ teams: Array<{ id: string; slug: string; name: string; description: string }> }>("/api/v1/teams"),
  createTeam: (body: { slug: string; name: string; description?: string }) =>
    efetch<{ team: Record<string, unknown> }>("/api/v1/teams", { method: "POST", body: JSON.stringify(body) }),
  getTenantSettings: () => efetch<{ settings: { default_model_tier: string; allow_unapproved_access: boolean; feature_flags_json: Record<string, boolean> } }>("/api/v1/settings/tenant"),
  updateTenantSettings: (body: { default_model_tier: string; allow_unapproved_access: boolean; feature_flags_json: Record<string, boolean> }) =>
    efetch<{ settings: Record<string, unknown> }>("/api/v1/settings/tenant", { method: "POST", body: JSON.stringify(body) }),
  listVeilLogs: () => efetch<{ logs: Array<{ seq: number; surface: string; action: string; input_sha256: string; counts_json: Record<string, number>; created_at: string }> }>("/api/v1/veil/logs"),
  inspectVeil: (text: string, mode: string) =>
    efetch<{ result: { transformed: string; action: string; counts: Record<string, number> } }>("/api/v1/veil/inspect", { method: "POST", body: JSON.stringify({ text, mode }) }),
  getInsights: () => efetch<{ insights: Record<string, number> }>("/api/v1/analytics/insights"),
  getConnectorCatalog: () => efetch<{ connectors: ConnectorCatalogItem[] }>("/api/v1/connectors/catalog"),
  getIdeConfigs: () => efetch<{ server_exe: string; clients: Array<{ id: string; name: string; command?: string; config_path?: string }> }>("/api/v1/integrations/ide-configs"),
  listAgentRuns: () => efetch<{ runs: Array<{ id: string; runner: string; status: string; branch_name: string | null; duration_ms: number; created_at: string }> }>("/api/v1/agent-runs"),
};
