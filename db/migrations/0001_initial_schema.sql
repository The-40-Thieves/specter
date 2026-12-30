-- Specter 0001: Portable Multi-Tenant PostgreSQL 17 Schema with FORCE ROW LEVEL SECURITY
-- Compatible with: Docker Postgres 17 (+ PgBouncer tx mode), Neon Postgres, and Supabase Postgres.

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ---------------------------------------------------------------------------
-- Portable Session Context Helpers (transaction-local via set_config(..., true)
-- with fallback to Supabase/PostgREST JWT claims when present).
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION specter_org_id() RETURNS uuid AS $$
  SELECT COALESCE(
    NULLIF(current_setting('app.org_id', true), '')::uuid,
    NULLIF(current_setting('request.jwt.claim.org_id', true), '')::uuid
  );
$$ LANGUAGE sql STABLE;

CREATE OR REPLACE FUNCTION specter_actor_id() RETURNS text AS $$
  SELECT COALESCE(
    NULLIF(current_setting('app.actor_id', true), ''),
    NULLIF(current_setting('request.jwt.claim.sub', true), '')
  );
$$ LANGUAGE sql STABLE;

CREATE OR REPLACE FUNCTION specter_actor_role() RETURNS text AS $$
  SELECT COALESCE(
    NULLIF(current_setting('app.actor_role', true), ''),
    NULLIF(current_setting('request.jwt.claim.role', true), '')
  );
$$ LANGUAGE sql STABLE;

-- Ensure unprivileged app role exists when running migrations on fresh Neon/Supabase DBs.
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'specter_app') THEN
    CREATE ROLE specter_app WITH
      NOLOGIN
      NOSUPERUSER
      NOCREATEDB
      NOCREATEROLE
      NOINHERIT
      NOBYPASSRLS;
  END IF;
END
$$;

-- ---------------------------------------------------------------------------
-- Organizations & Memberships
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS organizations (
  id         UUID PRIMARY KEY,
  slug       TEXT NOT NULL UNIQUE,
  name       TEXT NOT NULL,
  plan       TEXT NOT NULL DEFAULT 'personal',
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Default personal solo-mode organization (exercises identical RLS/RBAC paths as SaaS).
INSERT INTO organizations (id, slug, name, plan)
VALUES ('00000000-0000-0000-0000-000000000001', 'personal', 'Personal Workspace', 'personal')
ON CONFLICT (id) DO NOTHING;

ALTER TABLE organizations ENABLE ROW LEVEL SECURITY;
ALTER TABLE organizations FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS organizations_tenant_isolation ON organizations;
CREATE POLICY organizations_tenant_isolation ON organizations
  FOR ALL
  USING (id = specter_org_id())
  WITH CHECK (id = specter_org_id());

CREATE TABLE IF NOT EXISTS org_memberships (
  id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id       UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  actor_id     TEXT NOT NULL,
  role         TEXT NOT NULL CHECK (role IN ('owner','product_owner','architect','security','engineer','platform','viewer')),
  display_name TEXT NOT NULL DEFAULT '',
  created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, actor_id)
);
CREATE INDEX IF NOT EXISTS idx_org_memberships_org_id ON org_memberships(org_id);
ALTER TABLE org_memberships ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_memberships FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS org_memberships_tenant_isolation ON org_memberships;
CREATE POLICY org_memberships_tenant_isolation ON org_memberships
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Projects
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS projects (
  id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id              UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  slug                TEXT NOT NULL,
  name                TEXT NOT NULL,
  description         TEXT NOT NULL DEFAULT '',
  journey_type        TEXT NOT NULL CHECK (journey_type IN ('new_build','modernization','db_migration')),
  repo_url            TEXT,
  default_branch      TEXT NOT NULL DEFAULT 'main',
  active_policy_packs TEXT[] NOT NULL DEFAULT ARRAY['owasp_security','nist_csf','api_standards','pipeline_governance'],
  created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);
CREATE INDEX IF NOT EXISTS idx_projects_org_id ON projects(org_id);
ALTER TABLE projects ENABLE ROW LEVEL SECURITY;
ALTER TABLE projects FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS projects_tenant_isolation ON projects;
CREATE POLICY projects_tenant_isolation ON projects
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Versioned Spec Pipeline Artifacts
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS artifacts (
  id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id             UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id         UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  stage              TEXT NOT NULL CHECK (stage IN ('intent','brd','prd','prd_spec','architecture','ui_design','user_stories','qa_tests','app_context')),
  version            INT NOT NULL DEFAULT 1 CHECK (version >= 1),
  status             TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','in_review','approved','rejected','stale','superseded')),
  title              TEXT NOT NULL,
  content_json       JSONB NOT NULL DEFAULT '{}'::jsonb,
  content_md         TEXT NOT NULL DEFAULT '',
  content_sha256     TEXT NOT NULL,
  selected_option_id TEXT,
  parent_revision_id UUID REFERENCES artifacts(id) ON DELETE SET NULL,
  created_by         TEXT NOT NULL,
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_artifacts_org_id ON artifacts(org_id);
CREATE INDEX IF NOT EXISTS idx_artifacts_project_stage ON artifacts(project_id, stage, version DESC);
ALTER TABLE artifacts ENABLE ROW LEVEL SECURITY;
ALTER TABLE artifacts FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS artifacts_tenant_isolation ON artifacts;
CREATE POLICY artifacts_tenant_isolation ON artifacts
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Requirements Traceability Matrix (RTM) Links
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS artifact_links (
  id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id             UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id         UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  source_artifact_id UUID NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  target_artifact_id UUID NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  relation           TEXT NOT NULL DEFAULT 'derives_from',
  is_stale           BOOLEAN NOT NULL DEFAULT FALSE,
  created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, source_artifact_id, target_artifact_id, relation)
);
CREATE INDEX IF NOT EXISTS idx_artifact_links_org_id ON artifact_links(org_id);
CREATE INDEX IF NOT EXISTS idx_artifact_links_source ON artifact_links(source_artifact_id);
CREATE INDEX IF NOT EXISTS idx_artifact_links_target ON artifact_links(target_artifact_id);
ALTER TABLE artifact_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE artifact_links FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS artifact_links_tenant_isolation ON artifact_links;
CREATE POLICY artifact_links_tenant_isolation ON artifact_links
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Policy-as-Code Packs & Evaluations (Regorus / OPA Rego v1)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS policy_packs (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  version     TEXT NOT NULL DEFAULT '1.0.0',
  rego_source TEXT NOT NULL,
  sha256      TEXT NOT NULL,
  enabled     BOOLEAN NOT NULL DEFAULT TRUE,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, name, version)
);
CREATE INDEX IF NOT EXISTS idx_policy_packs_org_id ON policy_packs(org_id);
ALTER TABLE policy_packs ENABLE ROW LEVEL SECURITY;
ALTER TABLE policy_packs FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS policy_packs_tenant_isolation ON policy_packs;
CREATE POLICY policy_packs_tenant_isolation ON policy_packs
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

CREATE TABLE IF NOT EXISTS policy_evaluations (
  id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id             UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id         UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  artifact_id        UUID REFERENCES artifacts(id) ON DELETE CASCADE,
  pack_bundle_sha256 TEXT NOT NULL,
  input_sha256       TEXT NOT NULL,
  passed             BOOLEAN NOT NULL,
  violations         JSONB NOT NULL DEFAULT '[]'::jsonb,
  warnings           JSONB NOT NULL DEFAULT '[]'::jsonb,
  evaluated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_policy_evaluations_org_id ON policy_evaluations(org_id);
CREATE INDEX IF NOT EXISTS idx_policy_evaluations_artifact ON policy_evaluations(artifact_id, evaluated_at DESC);
ALTER TABLE policy_evaluations ENABLE ROW LEVEL SECURITY;
ALTER TABLE policy_evaluations FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS policy_evaluations_tenant_isolation ON policy_evaluations;
CREATE POLICY policy_evaluations_tenant_isolation ON policy_evaluations
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Cryptographically Signed Gate Approvals (Ed25519 + DSSE / in-toto v1)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS gate_approvals (
  id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id           UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id       UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  artifact_id      UUID NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  stage            TEXT NOT NULL,
  decision         TEXT NOT NULL CHECK (decision IN ('approved','rejected')),
  actor_id         TEXT NOT NULL,
  actor_role       TEXT NOT NULL,
  policy_eval_id   UUID REFERENCES policy_evaluations(id) ON DELETE SET NULL,
  content_sha256   TEXT NOT NULL,
  attestation_dsse JSONB NOT NULL,
  ed25519_key_id   TEXT NOT NULL,
  signature_hex    TEXT NOT NULL,
  rationale        TEXT NOT NULL DEFAULT '',
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_gate_approvals_org_id ON gate_approvals(org_id);
CREATE INDEX IF NOT EXISTS idx_gate_approvals_artifact ON gate_approvals(artifact_id, created_at DESC);
ALTER TABLE gate_approvals ENABLE ROW LEVEL SECURITY;
ALTER TABLE gate_approvals FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS gate_approvals_tenant_isolation ON gate_approvals;
CREATE POLICY gate_approvals_tenant_isolation ON gate_approvals
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Immutable Hash-Chained Audit Ledger (append-only enforced by trigger + grants)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS audit_ledger (
  seq          BIGSERIAL NOT NULL,
  id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id       UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id   UUID REFERENCES projects(id) ON DELETE SET NULL,
  event_type   TEXT NOT NULL,
  actor_id     TEXT NOT NULL,
  payload_json JSONB NOT NULL,
  prev_hash    TEXT NOT NULL,
  entry_hash   TEXT NOT NULL,
  created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_audit_ledger_org_seq ON audit_ledger(org_id, seq ASC);
ALTER TABLE audit_ledger ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_ledger FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS audit_ledger_tenant_isolation ON audit_ledger;
CREATE POLICY audit_ledger_tenant_isolation ON audit_ledger
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

CREATE OR REPLACE FUNCTION specter_audit_ledger_immutable() RETURNS trigger AS $$
BEGIN
  RAISE EXCEPTION 'audit_ledger is append-only; % operations are forbidden', TG_OP;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_audit_ledger_no_update ON audit_ledger;
CREATE TRIGGER trg_audit_ledger_no_update
  BEFORE UPDATE OR DELETE ON audit_ledger
  FOR EACH ROW EXECUTE FUNCTION specter_audit_ledger_immutable();

-- ---------------------------------------------------------------------------
-- Repository Modernization Scans (SpecterScore)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS repo_scans (
  id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id          UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id      UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  repo_ref        TEXT NOT NULL,
  commit_sha      TEXT,
  overall_score   REAL NOT NULL,
  nist_grade      TEXT NOT NULL,
  dimensions_json JSONB NOT NULL,
  findings_json   JSONB NOT NULL,
  metrics_json    JSONB NOT NULL,
  scanned_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_repo_scans_org_id ON repo_scans(org_id);
CREATE INDEX IF NOT EXISTS idx_repo_scans_project ON repo_scans(project_id, scanned_at DESC);
ALTER TABLE repo_scans ENABLE ROW LEVEL SECURITY;
ALTER TABLE repo_scans FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS repo_scans_tenant_isolation ON repo_scans;
CREATE POLICY repo_scans_tenant_isolation ON repo_scans
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Database Migration Plans (sqlparser-rs + Neon/Docker dry-runs)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS db_migration_plans (
  id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id            UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id        UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  source_dialect    TEXT NOT NULL,
  target_dialect    TEXT NOT NULL DEFAULT 'postgres',
  schema_ast_json   JSONB NOT NULL,
  diff_risks_json   JSONB NOT NULL,
  generated_ddl     TEXT NOT NULL,
  rollback_ddl      TEXT NOT NULL,
  dry_run_status    TEXT NOT NULL DEFAULT 'not_run',
  dry_run_branch_id TEXT,
  dry_run_receipt   JSONB,
  created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_db_migration_plans_org_id ON db_migration_plans(org_id);
CREATE INDEX IF NOT EXISTS idx_db_migration_plans_project ON db_migration_plans(project_id, created_at DESC);
ALTER TABLE db_migration_plans ENABLE ROW LEVEL SECURITY;
ALTER TABLE db_migration_plans FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS db_migration_plans_tenant_isolation ON db_migration_plans;
CREATE POLICY db_migration_plans_tenant_isolation ON db_migration_plans
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- LLM Invocation Provenance Ledger
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS llm_invocations (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id        UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id    UUID REFERENCES projects(id) ON DELETE SET NULL,
  artifact_id   UUID REFERENCES artifacts(id) ON DELETE SET NULL,
  provider      TEXT NOT NULL,
  model         TEXT NOT NULL,
  prompt_sha256 TEXT NOT NULL,
  output_sha256 TEXT NOT NULL,
  input_tokens  INT NOT NULL DEFAULT 0,
  output_tokens INT NOT NULL DEFAULT 0,
  latency_ms    INT NOT NULL DEFAULT 0,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_llm_invocations_org_id ON llm_invocations(org_id);
ALTER TABLE llm_invocations ENABLE ROW LEVEL SECURITY;
ALTER TABLE llm_invocations FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS llm_invocations_tenant_isolation ON llm_invocations;
CREATE POLICY llm_invocations_tenant_isolation ON llm_invocations
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- External Connectors (GitHub / Linear / Neon / BYOK metadata only; no plaintext secrets)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS connector_configs (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  provider    TEXT NOT NULL,
  config_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  secret_ref  TEXT,
  enabled     BOOLEAN NOT NULL DEFAULT TRUE,
  updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, provider)
);
CREATE INDEX IF NOT EXISTS idx_connector_configs_org_id ON connector_configs(org_id);
ALTER TABLE connector_configs ENABLE ROW LEVEL SECURITY;
ALTER TABLE connector_configs FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS connector_configs_tenant_isolation ON connector_configs;
CREATE POLICY connector_configs_tenant_isolation ON connector_configs
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

CREATE TABLE IF NOT EXISTS external_links (
  id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id         UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id     UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  artifact_id    UUID REFERENCES artifacts(id) ON DELETE SET NULL,
  provider       TEXT NOT NULL,
  external_id    TEXT NOT NULL,
  external_url   TEXT NOT NULL DEFAULT '',
  sync_status    TEXT NOT NULL DEFAULT 'synced',
  last_synced_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, provider, external_id)
);
CREATE INDEX IF NOT EXISTS idx_external_links_org_id ON external_links(org_id);
ALTER TABLE external_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE external_links FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS external_links_tenant_isolation ON external_links;
CREATE POLICY external_links_tenant_isolation ON external_links
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Least-Privilege Grants for specter_app
-- ---------------------------------------------------------------------------
GRANT USAGE ON SCHEMA public TO specter_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON
  organizations,
  org_memberships,
  projects,
  artifacts,
  artifact_links,
  policy_packs,
  policy_evaluations,
  gate_approvals,
  repo_scans,
  db_migration_plans,
  llm_invocations,
  connector_configs,
  external_links
TO specter_app;

-- audit_ledger is strictly append-only (SELECT + INSERT only)
REVOKE ALL ON audit_ledger FROM specter_app;
GRANT SELECT, INSERT ON audit_ledger TO specter_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO specter_app;

-- Dedicated scratch schema for unprivileged rolled-back DB migration dry-runs
CREATE SCHEMA IF NOT EXISTS specter_dryrun;
GRANT USAGE, CREATE ON SCHEMA specter_dryrun TO specter_app;
