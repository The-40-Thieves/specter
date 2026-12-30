-- Specter 0003: Enterprise Platform Schema
-- Every tenant-scoped table enforces FORCE ROW LEVEL SECURITY against specter_org_id().
-- veil_audit_log is strictly append-only (SELECT, INSERT only + immutability trigger).

-- Teams & Membership
CREATE TABLE IF NOT EXISTS teams (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  slug        TEXT NOT NULL,
  name        TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);
CREATE TABLE IF NOT EXISTS team_members (
  team_id    UUID NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
  org_id     UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  actor_id   TEXT NOT NULL,
  role       TEXT NOT NULL DEFAULT 'engineer',
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (team_id, actor_id)
);

-- Work Orders (WO-XXX)
CREATE TABLE IF NOT EXISTS work_orders (
  id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id              UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id          UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  artifact_id         UUID REFERENCES artifacts(id) ON DELETE SET NULL,
  code                TEXT NOT NULL,
  epic                TEXT NOT NULL DEFAULT 'Core',
  title               TEXT NOT NULL,
  description         TEXT NOT NULL DEFAULT '',
  priority            TEXT NOT NULL DEFAULT 'P1',
  status              TEXT NOT NULL DEFAULT 'open'
    CHECK (status IN ('open','in_progress','in_review','completed','blocked')),
  depends_on          JSONB NOT NULL DEFAULT '[]'::jsonb,
  execution_layer     INT NOT NULL DEFAULT 0,
  acceptance_criteria JSONB NOT NULL DEFAULT '[]'::jsonb,
  branch_name         TEXT,
  pr_url              TEXT,
  commit_sha          TEXT,
  created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, project_id, code)
);
CREATE INDEX IF NOT EXISTS idx_work_orders_project ON work_orders(project_id, execution_layer);

-- Immutable Semver App Context Snapshots (REF-XXX + Fork & Build)
CREATE TABLE IF NOT EXISTS app_context_snapshots (
  id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id           UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id       UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  semver           TEXT NOT NULL,
  ref_code         TEXT NOT NULL,
  canonical_sha256 TEXT NOT NULL,
  snapshot_json    JSONB NOT NULL,
  forked_from_id   UUID REFERENCES app_context_snapshots(id) ON DELETE SET NULL,
  created_by       TEXT NOT NULL,
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (project_id, semver)
);

-- Section Comments & Pre-flight Clarifications
CREATE TABLE IF NOT EXISTS section_comments (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id  UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  artifact_id UUID NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  section_key TEXT NOT NULL DEFAULT 'general',
  kind        TEXT NOT NULL DEFAULT 'comment' CHECK (kind IN ('comment','clarification')),
  body        TEXT NOT NULL,
  author_id   TEXT NOT NULL,
  resolved    BOOLEAN NOT NULL DEFAULT false,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Services Hub, Cloud Blueprint & Shipping Pipelines
CREATE TABLE IF NOT EXISTS services (
  id                    UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id                UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  team_id               UUID REFERENCES teams(id) ON DELETE SET NULL,
  slug                  TEXT NOT NULL,
  name                  TEXT NOT NULL,
  description           TEXT NOT NULL DEFAULT '',
  repo_urls             JSONB NOT NULL DEFAULT '[]'::jsonb,
  tech_spec_json        JSONB NOT NULL DEFAULT '{}'::jsonb,
  business_profile_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  cloud_provider        TEXT NOT NULL DEFAULT 'gcp',
  monthly_cost_usd      NUMERIC(12,2) NOT NULL DEFAULT 0,
  created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);
CREATE TABLE IF NOT EXISTS infra_blueprints (
  id                   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id               UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  service_id           UUID NOT NULL REFERENCES services(id) ON DELETE CASCADE,
  cloud_provider       TEXT NOT NULL,
  terraform_hcl        TEXT NOT NULL,
  cost_comparison_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  approval_status      TEXT NOT NULL DEFAULT 'draft'
    CHECK (approval_status IN ('draft','approved','rejected')),
  created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS shipping_pipelines (
  id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id         UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  service_id     UUID NOT NULL REFERENCES services(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,
  steps_json     JSONB NOT NULL DEFAULT '[]'::jsonb,
  preflight_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  last_status    TEXT NOT NULL DEFAULT 'idle',
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Product Roadmaps & Items
CREATE TABLE IF NOT EXISTS roadmaps (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  team_id     UUID REFERENCES teams(id) ON DELETE SET NULL,
  name        TEXT NOT NULL,
  year        INT NOT NULL DEFAULT 2026,
  description TEXT NOT NULL DEFAULT '',
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS roadmap_items (
  id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id            UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  roadmap_id        UUID NOT NULL REFERENCES roadmaps(id) ON DELETE CASCADE,
  title             TEXT NOT NULL,
  quarter           TEXT NOT NULL DEFAULT 'Q1',
  status            TEXT NOT NULL DEFAULT 'planned',
  epic_code         TEXT NOT NULL DEFAULT '',
  intent_stub       TEXT NOT NULL DEFAULT '',
  dependencies_json JSONB NOT NULL DEFAULT '[]'::jsonb,
  linked_project_id UUID REFERENCES projects(id) ON DELETE SET NULL,
  created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Company Context KB, Custom Policies, Custom Stages & Custom Templates
CREATE TABLE IF NOT EXISTS kb_documents (
  id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  team_id     UUID REFERENCES teams(id) ON DELETE SET NULL,
  title       TEXT NOT NULL,
  source_type TEXT NOT NULL DEFAULT 'upload',
  source_ref  TEXT NOT NULL DEFAULT '',
  content_md  TEXT NOT NULL DEFAULT '',
  priority    TEXT NOT NULL DEFAULT 'mandatory' CHECK (priority IN ('mandatory','optional')),
  stage_scope TEXT NOT NULL DEFAULT 'all',
  folder      TEXT NOT NULL DEFAULT 'general',
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS custom_policies (
  id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id           UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  team_id          UUID REFERENCES teams(id) ON DELETE SET NULL,
  name             TEXT NOT NULL,
  category         TEXT NOT NULL DEFAULT 'security',
  framework        TEXT NOT NULL DEFAULT 'OWASP',
  stage_scope      TEXT NOT NULL DEFAULT 'all',
  rule_description TEXT NOT NULL DEFAULT '',
  rego_source      TEXT NOT NULL DEFAULT '',
  enabled          BOOLEAN NOT NULL DEFAULT true,
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS custom_stages (
  id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id            UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  slug              TEXT NOT NULL,
  name              TEXT NOT NULL,
  position_after    TEXT NOT NULL DEFAULT 'architecture',
  journey_scope     TEXT NOT NULL DEFAULT 'both',
  system_prompt     TEXT NOT NULL DEFAULT '',
  user_prompt       TEXT NOT NULL DEFAULT '',
  required_sections JSONB NOT NULL DEFAULT '[]'::jsonb,
  hard_deps         JSONB NOT NULL DEFAULT '[]'::jsonb,
  soft_deps         JSONB NOT NULL DEFAULT '[]'::jsonb,
  context_budget    INT NOT NULL DEFAULT 8000,
  requires_approval BOOLEAN NOT NULL DEFAULT true,
  enabled           BOOLEAN NOT NULL DEFAULT true,
  created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);
CREATE TABLE IF NOT EXISTS custom_templates (
  id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id       UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  slug         TEXT NOT NULL,
  name         TEXT NOT NULL,
  category     TEXT NOT NULL,
  source_stack TEXT NOT NULL,
  target_stack TEXT NOT NULL,
  config_json  JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);

-- External MCP Catalog, A2A Agents & Agent Runs
CREATE TABLE IF NOT EXISTS mcp_catalog_entries (
  id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id            UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  slug              TEXT NOT NULL,
  name              TEXT NOT NULL,
  transport         TEXT NOT NULL DEFAULT 'stdio',
  endpoint_or_cmd   TEXT NOT NULL,
  auth_mode         TEXT NOT NULL DEFAULT 'none',
  skill_group       TEXT NOT NULL DEFAULT 'general',
  capabilities_json JSONB NOT NULL DEFAULT '{}'::jsonb,
  enabled           BOOLEAN NOT NULL DEFAULT true,
  created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);
CREATE TABLE IF NOT EXISTS a2a_agents (
  id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id           UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  slug             TEXT NOT NULL,
  name             TEXT NOT NULL,
  agent_card_url   TEXT NOT NULL,
  protocol_version TEXT NOT NULL DEFAULT '1.0',
  allowed_stages   JSONB NOT NULL DEFAULT '["all"]'::jsonb,
  enabled          BOOLEAN NOT NULL DEFAULT true,
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);
CREATE TABLE IF NOT EXISTS agent_runs (
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id        UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id    UUID REFERENCES projects(id) ON DELETE SET NULL,
  work_order_id UUID REFERENCES work_orders(id) ON DELETE SET NULL,
  runner        TEXT NOT NULL,
  mode          TEXT NOT NULL DEFAULT 'single',
  status        TEXT NOT NULL DEFAULT 'dry_run',
  branch_name   TEXT,
  pr_url        TEXT,
  input_json    JSONB NOT NULL DEFAULT '{}'::jsonb,
  output_json   JSONB NOT NULL DEFAULT '{}'::jsonb,
  duration_ms   INT NOT NULL DEFAULT 0,
  error_text    TEXT,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Tenant Feature Flags & Model Tiers
CREATE TABLE IF NOT EXISTS tenant_settings (
  org_id                  UUID PRIMARY KEY REFERENCES organizations(id) ON DELETE CASCADE,
  default_model_tier      TEXT NOT NULL DEFAULT 'standard'
    CHECK (default_model_tier IN ('premium','standard','fast')),
  allow_unapproved_access BOOLEAN NOT NULL DEFAULT false,
  feature_flags_json      JSONB NOT NULL DEFAULT '{}'::jsonb,
  updated_at              TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Append-Only SpecterVeil Detection Log (hashes only, never raw secrets)
CREATE TABLE IF NOT EXISTS veil_audit_log (
  seq           BIGSERIAL NOT NULL,
  id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id        UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  surface       TEXT NOT NULL,
  action        TEXT NOT NULL CHECK (action IN ('pass','tokenize','mask')),
  input_sha256  TEXT NOT NULL,
  output_sha256 TEXT NOT NULL,
  counts_json   JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE OR REPLACE FUNCTION prevent_veil_log_mutation() RETURNS trigger AS $$
BEGIN
  RAISE EXCEPTION 'veil_audit_log is append-only; % is prohibited', TG_OP;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_veil_audit_immutable ON veil_audit_log;
CREATE TRIGGER trg_veil_audit_immutable
  BEFORE UPDATE OR DELETE ON veil_audit_log
  FOR EACH ROW EXECUTE FUNCTION prevent_veil_log_mutation();

-- Enable & Force Row-Level Security on every new tenant table
DO $$
DECLARE
  t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY[
    'teams','team_members','work_orders','app_context_snapshots','section_comments',
    'services','infra_blueprints','shipping_pipelines','roadmaps','roadmap_items',
    'kb_documents','custom_policies','custom_stages','custom_templates',
    'mcp_catalog_entries','a2a_agents','agent_runs','tenant_settings','veil_audit_log'
  ]
  LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format('DROP POLICY IF EXISTS %I ON %I', t || '_tenant_isolation', t);
    EXECUTE format(
      'CREATE POLICY %I ON %I FOR ALL USING (org_id = specter_org_id()) WITH CHECK (org_id = specter_org_id())',
      t || '_tenant_isolation', t
    );
  END LOOP;
END $$;

-- Least-privilege grants for specter_app
GRANT SELECT, INSERT, UPDATE, DELETE ON
  teams, team_members, work_orders, app_context_snapshots, section_comments,
  services, infra_blueprints, shipping_pipelines, roadmaps, roadmap_items,
  kb_documents, custom_policies, custom_stages, custom_templates,
  mcp_catalog_entries, a2a_agents, agent_runs, tenant_settings
TO specter_app;

GRANT SELECT, INSERT ON veil_audit_log TO specter_app;
GRANT USAGE, SELECT ON SEQUENCE veil_audit_log_seq_seq TO specter_app;
