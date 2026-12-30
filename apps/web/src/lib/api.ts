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

/** A server response that can be correlated with the HTTP request span. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
    readonly requestId: string | null,
  ) {
    super(requestId ? `${message} (request ${requestId})` : message);
    this.name = "ApiError";
  }
}

/** Fetch fresh JSON and preserve the HTTP status even for non-JSON error pages. */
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
    throw new ApiError(res.status, msg, res.headers.get("x-request-id"));
  }
  return (await res.json()) as T;
}

/** Omit the body for action endpoints that take only path parameters. */
export function apiPost<T>(path: string, body?: unknown): Promise<T> {
  return apiFetch<T>(path, { method: "POST", body: JSON.stringify(body) });
}

export interface CreateProjectInput {
  slug: string;
  name: string;
  description: string;
  journey_type: string;
  repo_url?: string;
}

export interface GenerateStageInput {
  stage: string;
  prompt: string;
  upstream_artifact_id?: string;
}

export interface GateDecisionInput {
  decision: "approved" | "rejected";
  selected_option_id?: string;
  rationale?: string;
}

export interface ArtifactLink {
  id: string;
  source_artifact_id: string;
  target_artifact_id: string;
  relation: string;
  is_stale: boolean;
}

export interface AppContext {
  snapshot_sha256: string;
  markdown: string;
}

export interface PolicyPack {
  name: string;
  package: string;
  version: string;
  sha256: string;
  rego_source: string;
}

export interface RegisterPasskeyInput {
  credential_id: string;
  public_key_hex: string;
  algorithm?: string;
  label?: string;
}

export interface CommitProvenanceInput {
  story_id: string;
  agent_name: string;
  external_session_id: string;
  repo_ref: string;
  commit_sha: string;
  files_touched: string[];
}

/** Read the active model and authentication modes before offering optional features. */
export const health = () =>
  apiFetch<HealthInfo>("/api/v1/health");

/** Fetch the projects visible to the current tenant. */
export const listProjects = () =>
  apiFetch<{ projects: Project[] }>("/api/v1/projects");

/** Submit a journey with a tenant-local slug and an optional repository URL. */
export const createProject = (body: CreateProjectInput) =>
  apiPost<Project>("/api/v1/projects", body);

/** Look up a project by its persistent ID, independent of its slug. */
export const getProject = (id: string) =>
  apiFetch<Project>(`/api/v1/projects/${id}`);

/** Load versioned outputs across all stages for a project. */
export const listArtifacts = (id: string) =>
  apiFetch<{ artifacts: Artifact[] }>(`/api/v1/projects/${id}/artifacts`);

/** Supply an upstream artifact ID when generation should use an earlier stage. */
export const generateStage = (projectId: string, body: GenerateStageInput) =>
  apiPost<{ artifact: Artifact }>(`/api/v1/projects/${projectId}/artifacts/generate`, body);

/** Record a human gate decision and return the policy verdict used at the gate. */
export const decideGate = (artifactId: string, body: GateDecisionInput) =>
  apiPost<{ approval: Record<string, unknown>; verdict: PolicyVerdict }>(`/api/v1/artifacts/${artifactId}/gate`, body);

/** Recheck an existing artifact without submitting a gate decision. */
export const evaluateArtifact = (artifactId: string) =>
  apiPost<{ verdict: PolicyVerdict }>(`/api/v1/artifacts/${artifactId}/evaluate-policy`);

/** Retrieve directed traceability links, including links marked stale. */
export const listRtm = (projectId: string) =>
  apiFetch<{ links: ArtifactLink[] }>(`/api/v1/projects/${projectId}/rtm`);

/** Fetch the rendered context together with its snapshot digest. */
export const getAppContext = (projectId: string) =>
  apiFetch<AppContext>(`/api/v1/projects/${projectId}/context`);

/** Read stored repository scores without starting a new scan. */
export const listScans = (projectId: string) =>
  apiFetch<{ scans: RepoScan[] }>(`/api/v1/projects/${projectId}/scans`);

/** Analyze a path on the server and persist the project scan. */
export const runScan = (projectId: string, path: string) =>
  apiPost<{ scan: RepoScan }>(`/api/v1/projects/${projectId}/scans`, { path });

/** Retrieve migration plans together with any existing dry-run receipts. */
export const listDbPlans = (projectId: string) =>
  apiFetch<{ plans: DbMigrationPlan[] }>(`/api/v1/projects/${projectId}/db-migrations`);

/** Translate source SQL into a migration proposal with rollback DDL. */
export const createDbPlan = (projectId: string, sql: string, sourceDialect: string) =>
  apiPost<{ plan: DbMigrationPlan }>(`/api/v1/projects/${projectId}/db-migrations`, { sql, source_dialect: sourceDialect });

/** Request a trial migration and read its receipt from the returned plan. */
export const dryRunDbPlan = (planId: string) =>
  apiPost<{ plan: DbMigrationPlan }>(`/api/v1/db-migrations/${planId}/dry-run`);

/** Load the installed policy bundles and their Rego source. */
export const listPolicies = () =>
  apiFetch<{ packs: PolicyPack[] }>("/api/v1/policies");

/** Evaluate a standalone input without creating an artifact. */
export const evaluateRawPolicy = (input: Record<string, unknown>) =>
  apiPost<PolicyVerdict>("/api/v1/policies/evaluate", input);

/** Read audit entries in the current tenant context. */
export const listLedger = () =>
  apiFetch<{ entries: AuditEntry[] }>("/api/v1/ledger");

/** Ask the server to check the ledger chain and locate the first broken link. */
export const verifyLedger = () =>
  apiFetch<ChainReport>("/api/v1/ledger/verify");

/** List registered credentials and their public key metadata. */
export const listPasskeys = () =>
  apiFetch<{ credentials: PasskeyCredential[] }>("/api/v1/auth/passkeys");

/** Register a public credential with an optional display label. */
export const registerPasskey = (body: RegisterPasskeyInput) =>
  apiPost<PasskeyCredential>("/api/v1/auth/passkeys", body);

/** Look up recorded links between stories, agent sessions and commits. */
export const listCommitProvenance = (projectId: string) =>
  apiFetch<{ records: CommitProvenance[] }>(`/api/v1/projects/${projectId}/provenance/commits`);

/** Submit a story-to-commit mapping and return the record with its signature. */
export const recordCommitProvenance = (projectId: string, body: CommitProvenanceInput) =>
  apiPost<{ record: CommitProvenance; signature_hex: string }>(`/api/v1/projects/${projectId}/provenance/commits`, body);

/** Fetch project mappings to remote resources with their last sync status. */
export const listExternalLinks = (projectId: string) =>
  apiFetch<{ links: ExternalLinkItem[] }>(`/api/v1/projects/${projectId}/external-links`);

/** Sync the selected GitHub owner and repository with this project. */
export const syncGitHub = (projectId: string, owner: string, repo: string) =>
  apiPost<{ link: ExternalLinkItem }>(`/api/v1/projects/${projectId}/sync/github`, { owner, repo });

/** Submit a Linear issue for a team and retain the resulting external link. */
export const syncLinear = (projectId: string, team_id: string, title: string, description?: string) =>
  apiPost<{ link: ExternalLinkItem }>(`/api/v1/projects/${projectId}/sync/linear`, { team_id, title, description });
