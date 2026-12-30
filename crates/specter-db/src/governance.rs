//! Policy evaluations, cryptographic gate approvals, WebAuthn passkeys, and HITL challenges.

use crate::{DbError, SpecterDb};
use chrono::{DateTime, Utc};
use serde_json::Value;
use specter_core::{
    GateApproval, HitlChallenge, PolicyEvaluation, TenantContext, WebAuthnCredential,
};
use sqlx::Row;
use uuid::Uuid;

impl SpecterDb {
    /// Store the policy result and a corresponding audit event in the same transaction.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_policy_evaluation(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        artifact_id: Option<Uuid>,
        pack_bundle_sha256: &str,
        input_sha256: &str,
        passed: bool,
        violations: &Value,
        warnings: &Value,
    ) -> Result<PolicyEvaluation, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO policy_evaluations \
             (id, org_id, project_id, artifact_id, pack_bundle_sha256, input_sha256, passed, violations, warnings) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             RETURNING id, org_id, project_id, artifact_id, pack_bundle_sha256, input_sha256, passed, violations, warnings, evaluated_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(artifact_id)
        .bind(pack_bundle_sha256)
        .bind(input_sha256)
        .bind(passed)
        .bind(violations)
        .bind(warnings)
        .fetch_one(&mut *tx)
        .await?;
        let eval = PolicyEvaluation {
            id: row.get("id"),
            org_id: row.get("org_id"),
            project_id: row.get("project_id"),
            artifact_id: row.get("artifact_id"),
            pack_bundle_sha256: row.get("pack_bundle_sha256"),
            input_sha256: row.get("input_sha256"),
            passed: row.get("passed"),
            violations: row.get("violations"),
            warnings: row.get("warnings"),
            evaluated_at: row.get("evaluated_at"),
        };
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            "policy.evaluated",
            &serde_json::json!({
                "evaluation_id": eval.id,
                "artifact_id": eval.artifact_id,
                "passed": eval.passed,
                "pack_bundle_sha256": eval.pack_bundle_sha256,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(eval)
    }

    /// Persist the signed decision, update the artifact status and append its audit record atomically.
    /// The caller supplies the completed decision and attestation after evaluating the gate.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_gate_approval(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        artifact_id: Uuid,
        stage: &str,
        decision: &str,
        policy_eval_id: Option<Uuid>,
        content_sha256: &str,
        attestation_dsse: &Value,
        ed25519_key_id: &str,
        signature_hex: &str,
        rationale: &str,
    ) -> Result<GateApproval, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO gate_approvals \
             (id, org_id, project_id, artifact_id, stage, decision, actor_id, actor_role, policy_eval_id, content_sha256, attestation_dsse, ed25519_key_id, signature_hex, rationale) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
             RETURNING id, org_id, project_id, artifact_id, stage, decision, actor_id, actor_role, policy_eval_id, content_sha256, attestation_dsse, ed25519_key_id, signature_hex, rationale, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(artifact_id)
        .bind(stage)
        .bind(decision)
        .bind(&ctx.actor_id)
        .bind(ctx.actor_role.as_str())
        .bind(policy_eval_id)
        .bind(content_sha256)
        .bind(attestation_dsse)
        .bind(ed25519_key_id)
        .bind(signature_hex)
        .bind(rationale)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query("UPDATE artifacts SET status = $2 WHERE id = $1")
            .bind(artifact_id)
            .bind(decision)
            .execute(&mut *tx)
            .await?;

        let approval = map_gate_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            &format!("gate.{decision}"),
            &serde_json::json!({
                "approval_id": approval.id,
                "artifact_id": approval.artifact_id,
                "stage": approval.stage,
                "content_sha256": approval.content_sha256,
                "ed25519_key_id": approval.ed25519_key_id,
                "signature_hex": approval.signature_hex,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(approval)
    }

    /// Return the 100 most recent decisions for the project across all stages.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_gate_approvals(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<GateApproval>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, artifact_id, stage, decision, actor_id, actor_role, policy_eval_id, content_sha256, attestation_dsse, ed25519_key_id, signature_hex, rationale, created_at \
             FROM gate_approvals WHERE project_id = $1 ORDER BY created_at DESC LIMIT 100",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_gate_row).collect())
    }

    /// Save the actor's credential and record the registration in the tenant audit ledger.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn register_passkey(
        &self,
        ctx: &TenantContext,
        credential_id: &str,
        public_key_hex: &str,
        algorithm: &str,
        label: &str,
    ) -> Result<WebAuthnCredential, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO webauthn_credentials (id, org_id, actor_id, credential_id, public_key_hex, algorithm, label) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             RETURNING id, org_id, actor_id, credential_id, public_key_hex, algorithm, sign_count, label, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(&ctx.actor_id)
        .bind(credential_id)
        .bind(public_key_hex)
        .bind(algorithm)
        .bind(label)
        .fetch_one(&mut *tx)
        .await?;
        let cred = map_passkey_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            None,
            "passkey.registered",
            &serde_json::json!({
                "credential_id": cred.credential_id,
                "algorithm": cred.algorithm,
                "label": cred.label,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(cred)
    }

    /// List the latest 100 visible credentials in order of registration, newest first.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_passkeys(
        &self,
        ctx: &TenantContext,
    ) -> Result<Vec<WebAuthnCredential>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, actor_id, credential_id, public_key_hex, algorithm, sign_count, label, created_at \
             FROM webauthn_credentials ORDER BY created_at DESC LIMIT 100",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_passkey_row).collect())
    }

    /// Look up a registered credential by its external identifier rather than the row UUID.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_passkey_by_credential_id(
        &self,
        ctx: &TenantContext,
        credential_id: &str,
    ) -> Result<WebAuthnCredential, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "SELECT id, org_id, actor_id, credential_id, public_key_hex, algorithm, sign_count, label, created_at \
             FROM webauthn_credentials WHERE credential_id = $1",
        )
        .bind(credential_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("passkey {credential_id}")))?;
        tx.commit().await?;
        Ok(map_passkey_row(&row))
    }

    /// Only advance the stored counter. Equal or smaller counts leave the row unchanged.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn bump_passkey_sign_count(
        &self,
        ctx: &TenantContext,
        credential_id: &str,
        new_count: i64,
    ) -> Result<(), DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        sqlx::query(
            "UPDATE webauthn_credentials SET sign_count = $2 WHERE credential_id = $1 AND sign_count < $2",
        )
        .bind(credential_id)
        .bind(new_count)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Bind a challenge to the requesting actor, artifact revision and content digest until the supplied expiry.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_hitl_challenge(
        &self,
        ctx: &TenantContext,
        artifact_id: Uuid,
        content_sha256: &str,
        challenge_b64: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<HitlChallenge, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO hitl_challenges (id, org_id, artifact_id, actor_id, content_sha256, challenge_b64, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             RETURNING id, org_id, artifact_id, actor_id, content_sha256, challenge_b64, expires_at, consumed_at, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(artifact_id)
        .bind(&ctx.actor_id)
        .bind(content_sha256)
        .bind(challenge_b64)
        .bind(expires_at)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_challenge_row(&row))
    }

    /// Claim a fresh challenge in a single conditional update.
    /// Missing, expired and previously consumed challenges all produce a conflict.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn consume_hitl_challenge(
        &self,
        ctx: &TenantContext,
        challenge_id: Uuid,
    ) -> Result<HitlChallenge, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "UPDATE hitl_challenges \
             SET consumed_at = now() \
             WHERE id = $1 AND consumed_at IS NULL AND expires_at > now() \
             RETURNING id, org_id, artifact_id, actor_id, content_sha256, challenge_b64, expires_at, consumed_at, created_at",
        )
        .bind(challenge_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::Conflict("HITL challenge is invalid, expired, or already consumed".into()))?;
        tx.commit().await?;
        Ok(map_challenge_row(&row))
    }
}

fn map_gate_row(r: &sqlx::postgres::PgRow) -> GateApproval {
    GateApproval {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        artifact_id: r.get("artifact_id"),
        stage: r.get("stage"),
        decision: r.get("decision"),
        actor_id: r.get("actor_id"),
        actor_role: r.get("actor_role"),
        policy_eval_id: r.get("policy_eval_id"),
        content_sha256: r.get("content_sha256"),
        attestation_dsse: r.get("attestation_dsse"),
        ed25519_key_id: r.get("ed25519_key_id"),
        signature_hex: r.get("signature_hex"),
        rationale: r.get("rationale"),
        created_at: r.get("created_at"),
    }
}

fn map_passkey_row(r: &sqlx::postgres::PgRow) -> WebAuthnCredential {
    WebAuthnCredential {
        id: r.get("id"),
        org_id: r.get("org_id"),
        actor_id: r.get("actor_id"),
        credential_id: r.get("credential_id"),
        public_key_hex: r.get("public_key_hex"),
        algorithm: r.get("algorithm"),
        sign_count: r.get("sign_count"),
        label: r.get("label"),
        created_at: r.get("created_at"),
    }
}

fn map_challenge_row(r: &sqlx::postgres::PgRow) -> HitlChallenge {
    HitlChallenge {
        id: r.get("id"),
        org_id: r.get("org_id"),
        artifact_id: r.get("artifact_id"),
        actor_id: r.get("actor_id"),
        content_sha256: r.get("content_sha256"),
        challenge_b64: r.get("challenge_b64"),
        expires_at: r.get("expires_at"),
        consumed_at: r.get("consumed_at"),
        created_at: r.get("created_at"),
    }
}
