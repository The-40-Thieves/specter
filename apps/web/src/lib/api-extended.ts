import { API_BASE } from "./api";

async function xfetch<T>(path: string, init?: RequestInit): Promise<T> {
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

export const extendedApi = {
  // Work Orders & Batch Execution
  listWorkOrders: (projectId: string) => xfetch<{ work_orders: WorkOrderItem[] }>(`/api/v1/projects/${projectId}/work-orders`),
  createWorkOrder: (projectId: string, body: { code: string; title: string; epic?: string; priority?: string; description?: string; depends_on?: string[] }) =>
    xfetch<{ work_order: WorkOrderItem }>(`/api/v1/projects/${projectId}/work-orders`, { method: "POST", body: JSON.stringify(body) }),
  updateWorkOrderStatus: (woId: string, status: string) =>
    xfetch<{ work_order: WorkOrderItem }>(`/api/v1/work-orders/${woId}/status`, { method: "POST", body: JSON.stringify({ status }) }),
  batchPlanWorkOrders: (projectId: string) =>
    xfetch<{ layers: string[][]; actionable_count: number }>(`/api/v1/projects/${projectId}/work-orders/batch-plan`, { method: "POST" }),
  runCodingAgentBatch: (projectId: string, body: { runner: string; mode: string; execute?: boolean }) =>
    xfetch<{ mode: string; layers: string[][]; runs: Array<Record<string, unknown>> }>(`/api/v1/projects/${projectId}/coding-agent/batch`, { method: "POST", body: JSON.stringify(body) }),

  // Snapshots, Comments, Exports & Approvals
  listSnapshots: (projectId: string) => xfetch<{ snapshots: SnapshotItem[] }>(`/api/v1/projects/${projectId}/snapshots`),
  createSnapshot: (projectId: string, semver?: string) =>
    xfetch<{ snapshot: SnapshotItem }>(`/api/v1/projects/${projectId}/snapshots`, { method: "POST", body: JSON.stringify({ semver }) }),
  forkSnapshot: (snapshotId: string) =>
    xfetch<{ snapshot: SnapshotItem }>(`/api/v1/snapshots/${snapshotId}/fork`, { method: "POST" }),
  listComments: (artifactId: string) => xfetch<{ comments: SectionCommentItem[] }>(`/api/v1/artifacts/${artifactId}/comments`),
  createComment: (artifactId: string, body: { section_key: string; kind: string; body: string }) =>
    xfetch<{ comment: SectionCommentItem }>(`/api/v1/artifacts/${artifactId}/comments`, { method: "POST", body: JSON.stringify(body) }),
  resolveComment: (commentId: string) => xfetch<{ comment: SectionCommentItem }>(`/api/v1/comments/${commentId}/resolve`, { method: "POST" }),
  exportArtifactUrl: (artifactId: string, format: "md" | "json" | "html" | "csv") =>
    `${API_BASE}/api/v1/artifacts/${artifactId}/export?format=${format}`,
  listApprovals: (projectId: string) => xfetch<{ approvals: Array<{ id: string; stage: string; decision: string; actor_id: string; ed25519_key_id: string; signature_hex: string; created_at: string }> }>(`/api/v1/projects/${projectId}/approvals`),

  // Scans compare & HTML report
  compareScans: (projectId: string) => xfetch<{ comparable: boolean; previous_score?: number; current_score?: number; delta?: number; previous_grade?: string; current_grade?: string; message?: string }>(`/api/v1/projects/${projectId}/scans/compare`),
  scanReportHtmlUrl: (projectId: string, path: string) => `${API_BASE}/api/v1/projects/${projectId}/scans/report.html?path=${encodeURIComponent(path)}`,

  // Shipping Pipelines, MCP Catalog, A2A Agents, Custom Policies, Stage Validate, Roadmap Import
  listShippingPipelines: (serviceId: string) => xfetch<{ pipelines: Array<{ id: string; name: string; last_status: string; steps_json: unknown[]; preflight_json: Record<string, unknown> }> }>(`/api/v1/services/${serviceId}/shipping`),
  createShippingPipeline: (serviceId: string, name: string) =>
    xfetch<{ pipeline: Record<string, unknown> }>(`/api/v1/services/${serviceId}/shipping`, { method: "POST", body: JSON.stringify({ name }) }),
  listMcpCatalog: () => xfetch<{ entries: Array<{ id: string; slug: string; name: string; transport: string; endpoint_or_cmd: string; skill_group: string }> }>("/api/v1/mcp-catalog"),
  upsertMcpCatalog: (body: { slug: string; name: string; transport: string; endpoint_or_cmd: string; skill_group?: string }) =>
    xfetch<{ entry: Record<string, unknown> }>("/api/v1/mcp-catalog", { method: "POST", body: JSON.stringify(body) }),
  listA2aAgents: () => xfetch<{ agents: Array<{ id: string; slug: string; name: string; agent_card_url: string; protocol_version: string }> }>("/api/v1/a2a-agents"),
  upsertA2aAgent: (body: { slug: string; name: string; agent_card_url: string; protocol_version?: string }) =>
    xfetch<{ agent: Record<string, unknown> }>("/api/v1/a2a-agents", { method: "POST", body: JSON.stringify(body) }),
  listCustomPolicies: () => xfetch<{ policies: Array<{ id: string; name: string; category: string; framework: string; stage_scope: string; enabled: boolean }> }>("/api/v1/custom-policies"),
  createCustomPolicy: (body: { name: string; category: string; framework: string; stage_scope: string; rule_description: string }) =>
    xfetch<{ policy: Record<string, unknown> }>("/api/v1/custom-policies", { method: "POST", body: JSON.stringify(body) }),
  validateCustomStage: (body: { slug: string; position_after: string; context_budget?: number }) =>
    xfetch<{ valid: boolean; errors: string[] }>("/api/v1/custom-stages/validate", { method: "POST", body: JSON.stringify(body) }),
  importRoadmapItems: (roadmapId: string, raw_text: string) =>
    xfetch<{ imported_count: number }>(`/api/v1/roadmaps/${roadmapId}/import`, { method: "POST", body: JSON.stringify({ raw_text }) }),
  metricsJson: () => xfetch<{ requests_total: number; errors_total: number; avg_latency_ms: number }>("/api/v1/metrics/json"),

  // Tree-sitter Symbol Graph (+SCIP), Refactoring Recipes & Virtual MCP Gateway (vMCP)
  symbolGraph: (projectId: string, path: string) =>
    xfetch<{ symbol_graph: { symbol_count: number; edge_count: number; scip_imported: boolean; scip_symbols: number; top_symbols: Array<{ id: string; name: string; kind: string; file: string; line: number; callers: number; callees: number; blast_radius: number }>; dead_symbols: Array<{ id: string; name: string; kind: string; file: string; line: number }> } }>(`/api/v1/projects/${projectId}/symbol-graph?path=${encodeURIComponent(path)}`),
  listRecipes: () =>
    xfetch<{ recipes: Array<{ id: string; name: string; language: string; tool: string; description: string; tool_installed: boolean }> }>("/api/v1/recipes"),
  runRecipe: (projectId: string, body: { recipe_id: string; repo_path?: string; dry_run?: boolean }) =>
    xfetch<{ result: { recipe_id: string; status: string; command_preview: string[]; changed_files: string[]; stdout_excerpt: string } }>(`/api/v1/projects/${projectId}/recipes/run`, { method: "POST", body: JSON.stringify(body) }),
  vmcpServers: () =>
    xfetch<{ servers: Array<{ slug: string; name: string; transport: string; builtin: boolean }> }>("/api/v1/vmcp/servers"),
  vmcpCall: (body: { server_slug: string; tool_name: string; arguments: Record<string, unknown>; mode?: string }) =>
    xfetch<{ ok: boolean; veil_action: string; result: unknown; transparency_bundle: { leaf_sha256: string; inclusion_root: string; log_origin: string } }>("/api/v1/vmcp/call", { method: "POST", body: JSON.stringify(body) }),
};
