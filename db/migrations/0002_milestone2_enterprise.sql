-- Specter 0002: Milestone 2 Enterprise Capabilities
-- Adds WebAuthn/Passkey HITL credentials & challenges and agent-graph commit provenance.
-- Every table enforces FORCE ROW LEVEL SECURITY against specter_org_id().

-- ---------------------------------------------------------------------------
-- WebAuthn / Passkey HITL Credentials
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS webauthn_credentials (
  id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id         UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  actor_id       TEXT NOT NULL,
  credential_id  TEXT NOT NULL,
  public_key_hex TEXT NOT NULL,
  algorithm      TEXT NOT NULL DEFAULT 'ed25519' CHECK (algorithm IN ('ed25519','es256')),
  sign_count     BIGINT NOT NULL DEFAULT 0 CHECK (sign_count >= 0),
  label          TEXT NOT NULL DEFAULT '',
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (org_id, credential_id)
);
CREATE INDEX IF NOT EXISTS idx_webauthn_credentials_org_id ON webauthn_credentials(org_id);
CREATE INDEX IF NOT EXISTS idx_webauthn_credentials_actor ON webauthn_credentials(org_id, actor_id);
ALTER TABLE webauthn_credentials ENABLE ROW LEVEL SECURITY;
ALTER TABLE webauthn_credentials FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS webauthn_credentials_tenant_isolation ON webauthn_credentials;
CREATE POLICY webauthn_credentials_tenant_isolation ON webauthn_credentials
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Single-Use Passkey HITL Gate Challenges
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS hitl_challenges (
  id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id         UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  artifact_id    UUID NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
  actor_id       TEXT NOT NULL,
  content_sha256 TEXT NOT NULL,
  challenge_b64  TEXT NOT NULL,
  expires_at     TIMESTAMPTZ NOT NULL,
  consumed_at    TIMESTAMPTZ,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_hitl_challenges_org_id ON hitl_challenges(org_id);
CREATE INDEX IF NOT EXISTS idx_hitl_challenges_artifact ON hitl_challenges(artifact_id, expires_at DESC);
ALTER TABLE hitl_challenges ENABLE ROW LEVEL SECURITY;
ALTER TABLE hitl_challenges FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS hitl_challenges_tenant_isolation ON hitl_challenges;
CREATE POLICY hitl_challenges_tenant_isolation ON hitl_challenges
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- ---------------------------------------------------------------------------
-- Agent Session -> Commit / PR Delivery Provenance (agent-graph linkage)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS commit_provenance (
  id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id              UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  project_id          UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  artifact_id         UUID REFERENCES artifacts(id) ON DELETE SET NULL,
  story_id            TEXT NOT NULL DEFAULT '',
  agent_name          TEXT NOT NULL DEFAULT '',
  external_session_id TEXT NOT NULL DEFAULT '',
  repo_ref            TEXT NOT NULL,
  commit_sha          TEXT NOT NULL,
  pr_url              TEXT,
  files_touched       JSONB NOT NULL DEFAULT '[]'::jsonb,
  attestation_dsse    JSONB NOT NULL,
  recorded_by         TEXT NOT NULL,
  recorded_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_commit_provenance_org_id ON commit_provenance(org_id);
CREATE INDEX IF NOT EXISTS idx_commit_provenance_project ON commit_provenance(project_id, recorded_at DESC);
CREATE INDEX IF NOT EXISTS idx_commit_provenance_commit ON commit_provenance(org_id, commit_sha);
ALTER TABLE commit_provenance ENABLE ROW LEVEL SECURITY;
ALTER TABLE commit_provenance FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS commit_provenance_tenant_isolation ON commit_provenance;
CREATE POLICY commit_provenance_tenant_isolation ON commit_provenance
  FOR ALL
  USING (org_id = specter_org_id())
  WITH CHECK (org_id = specter_org_id());

-- Least-privilege grants for specter_app
GRANT SELECT, INSERT, UPDATE, DELETE ON
  webauthn_credentials,
  hitl_challenges,
  commit_provenance
TO specter_app;
