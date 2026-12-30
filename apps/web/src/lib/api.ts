export const API_BASE =
  process.env.NEXT_PUBLIC_SPECTER_API_URL ?? "http://127.0.0.1:8080";

export interface Project {
  id: string;
  org_id: string;
  slug: string;
  name: string;
  description: string;
  journey_type: "new_build" | "modernization" | "db_migration";
  repo_url: string | null;
  default_branch: string;
  active_policy_packs: string[];
  created_at: string;
  updated_at: string;
}

export interface Artifact {
  id: string;
  project_id: string;
  stage: string;
  version: number;
  status: string;
  title: string;
  content_json: Record<string, unknown>;
  content_md: string;
  content_sha256: string;
  selected_option_id: string | null;
  created_by: string;
  created_at: string;
}

export interface PolicyVerdict {
  passed: boolean;
  pack_names: string[];
  pack_bundle_sha256: string;
  input_sha256: string;
  violations: string[];
  warnings: string[];
}

export interface RepoScan {
  id: string;
  repo_ref: string;
  overall_score: number;
  nist_grade: string;
  dimensions_json: Record<string, number>;
  findings_json: Array<{
    rule_id: string;
    severity: string;
    dimension: string;
    file: string;
    line: number;
    message: string;
    remediation: string;
  }>;
  metrics_json: Record<string, unknown>;
  scanned_at: string;
}

export interface DbMigrationPlan {
  id: string;
  source_dialect: string;
  target_dialect: string;
  schema_ast_json: {
    dialect: string;
    statement_count: number;
    tables: Array<{
      name: string;
      columns: Array<{
        name: string;
        source_type: string;
        target_pg_type: string;
        nullable: boolean;
        primary_key: boolean;
      }>;
      foreign_keys: string[];
    }>;
  };
  diff_risks_json: Array<{
    code: string;
    severity: string;
    object: string;
    message: string;
    recommendation: string;
  }>;
  generated_ddl: string;
  rollback_ddl: string;
  dry_run_status: string;
  dry_run_branch_id: string | null;
  dry_run_receipt: { backend: string; passed: boolean; elapsed_ms: number; error: string | null } | null;
  created_at: string;
}

export interface AuditEntry {
  seq: number;
  id: string;
  event_type: string;
  actor_id: string;
  payload_json: Record<string, unknown>;
  prev_hash: string;
  entry_hash: string;
  created_at: string;
}

export interface ChainReport {
  valid: boolean;
  entries_checked: number;
  head_hash: string;
  broken_at_seq: number | null;
  reason: string | null;
}

export interface HealthInfo {
  status: string;
  version: string;
  llm_provider: string;
  llm_model: string;
  ed25519_key_id: string;
  ed25519_pubkey_hex: string;
  neon_branching_enabled: boolean;
  personal_mode: boolean;
  oidc_enabled?: boolean;
  mcp_http_endpoint?: string;
}

export interface PasskeyCredential {
  id: string;
  actor_id: string;
  credential_id: string;
  public_key_hex: string;
  algorithm: string;
  sign_count: number;
  label: string;
  created_at: string;
}

export interface CommitProvenance {
  id: string;
  project_id: string;
  story_id: string;
  agent_name: string;
  external_session_id: string;
  repo_ref: string;
  commit_sha: string;
  pr_url: string | null;
  files_touched: string[];
  recorded_by: string;
  recorded_at: string;
}

export interface ExternalLinkItem {
  id: string;
  provider: string;
  external_id: string;
  external_url: string;
  sync_status: string;
  last_synced_at: string;
}

export async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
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

export const api = {
  health: () => apiFetch<HealthInfo>("/api/v1/health"),
  listProjects: () => apiFetch<{ projects: Project[] }>("/api/v1/projects"),
  createProject: (body: {
    slug: string;
    name: string;
    description: string;
    journey_type: string;
    repo_url?: string;
  }) => apiFetch<Project>("/api/v1/projects", { method: "POST", body: JSON.stringify(body) }),
  getProject: (id: string) => apiFetch<Project>(`/api/v1/projects/${id}`),
  listArtifacts: (id: string) => apiFetch<{ artifacts: Artifact[] }>(`/api/v1/projects/${id}/artifacts`),
  generateStage: (projectId: string, body: { stage: string; prompt: string; upstream_artifact_id?: string }) =>
    apiFetch<{ artifact: Artifact }>(`/api/v1/projects/${projectId}/artifacts/generate`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  decideGate: (artifactId: string, body: { decision: "approved" | "rejected"; selected_option_id?: string; rationale?: string }) =>
    apiFetch<{ approval: Record<string, unknown>; verdict: PolicyVerdict }>(
      `/api/v1/artifacts/${artifactId}/gate`,
      { method: "POST", body: JSON.stringify(body) },
    ),
  evaluateArtifact: (artifactId: string) =>
    apiFetch<{ verdict: PolicyVerdict }>(`/api/v1/artifacts/${artifactId}/evaluate-policy`, {
      method: "POST",
    }),
  listRtm: (projectId: string) =>
    apiFetch<{ links: Array<{ id: string; source_artifact_id: string; target_artifact_id: string; relation: string; is_stale: boolean }> }>(
      `/api/v1/projects/${projectId}/rtm`,
    ),
  getAppContext: (projectId: string) =>
    apiFetch<{ snapshot_sha256: string; markdown: string }>(`/api/v1/projects/${projectId}/context`),
  listScans: (projectId: string) => apiFetch<{ scans: RepoScan[] }>(`/api/v1/projects/${projectId}/scans`),
  runScan: (projectId: string, path: string) =>
    apiFetch<{ scan: RepoScan }>(`/api/v1/projects/${projectId}/scans`, {
      method: "POST",
      body: JSON.stringify({ path }),
    }),
  listDbPlans: (projectId: string) =>
    apiFetch<{ plans: DbMigrationPlan[] }>(`/api/v1/projects/${projectId}/db-migrations`),
  createDbPlan: (projectId: string, sql: string, sourceDialect: string) =>
    apiFetch<{ plan: DbMigrationPlan }>(`/api/v1/projects/${projectId}/db-migrations`, {
      method: "POST",
      body: JSON.stringify({ sql, source_dialect: sourceDialect }),
    }),
  dryRunDbPlan: (planId: string) =>
    apiFetch<{ plan: DbMigrationPlan }>(`/api/v1/db-migrations/${planId}/dry-run`, { method: "POST" }),
  listPolicies: () =>
    apiFetch<{ packs: Array<{ name: string; package: string; version: string; sha256: string; rego_source: string }> }>(
      "/api/v1/policies",
    ),
  evaluateRawPolicy: (input: Record<string, unknown>) =>
    apiFetch<PolicyVerdict>("/api/v1/policies/evaluate", { method: "POST", body: JSON.stringify(input) }),
  listLedger: () => apiFetch<{ entries: AuditEntry[] }>("/api/v1/ledger"),
  verifyLedger: () => apiFetch<ChainReport>("/api/v1/ledger/verify"),
  listPasskeys: () => apiFetch<{ credentials: PasskeyCredential[] }>("/api/v1/auth/passkeys"),
  registerPasskey: (body: { credential_id: string; public_key_hex: string; algorithm?: string; label?: string }) =>
    apiFetch<PasskeyCredential>("/api/v1/auth/passkeys", { method: "POST", body: JSON.stringify(body) }),
  listCommitProvenance: (projectId: string) =>
    apiFetch<{ records: CommitProvenance[] }>(`/api/v1/projects/${projectId}/provenance/commits`),
  recordCommitProvenance: (
    projectId: string,
    body: {
      story_id: string;
      agent_name: string;
      external_session_id: string;
      repo_ref: string;
      commit_sha: string;
      files_touched: string[];
    },
  ) =>
    apiFetch<{ record: CommitProvenance; signature_hex: string }>(
      `/api/v1/projects/${projectId}/provenance/commits`,
      { method: "POST", body: JSON.stringify(body) },
    ),
  listExternalLinks: (projectId: string) =>
    apiFetch<{ links: ExternalLinkItem[] }>(`/api/v1/projects/${projectId}/external-links`),
  syncGitHub: (projectId: string, owner: string, repo: string) =>
    apiFetch<{ link: ExternalLinkItem }>(`/api/v1/projects/${projectId}/sync/github`, {
      method: "POST",
      body: JSON.stringify({ owner, repo }),
    }),
  syncLinear: (projectId: string, team_id: string, title: string, description?: string) =>
    apiFetch<{ link: ExternalLinkItem }>(`/api/v1/projects/${projectId}/sync/linear`, {
      method: "POST",
      body: JSON.stringify({ team_id, title, description }),
    }),
};
