//! Agent-session to Git commit delivery provenance records (`commit_provenance`).

use crate::{DbError, SpecterDb};
use serde_json::Value;
use specter_core::{CommitProvenanceRecord, TenantContext};
use sqlx::Row;
use uuid::Uuid;

impl SpecterDb {
    /// Link a delivery commit to its story, agent session and optional artifact.
    /// The supplied attestation and the delivery audit entry commit together.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_commit_provenance(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        artifact_id: Option<Uuid>,
        story_id: &str,
        agent_name: &str,
        external_session_id: &str,
        repo_ref: &str,
        commit_sha: &str,
        pr_url: Option<&str>,
        files_touched: &Value,
        attestation_dsse: &Value,
    ) -> Result<CommitProvenanceRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO commit_provenance \
             (id, org_id, project_id, artifact_id, story_id, agent_name, external_session_id, repo_ref, commit_sha, pr_url, files_touched, attestation_dsse, recorded_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
             RETURNING id, org_id, project_id, artifact_id, story_id, agent_name, external_session_id, repo_ref, commit_sha, pr_url, files_touched, attestation_dsse, recorded_by, recorded_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(artifact_id)
        .bind(story_id)
        .bind(agent_name)
        .bind(external_session_id)
        .bind(repo_ref)
        .bind(commit_sha)
        .bind(pr_url)
        .bind(files_touched)
        .bind(attestation_dsse)
        .bind(&ctx.actor_id)
        .fetch_one(&mut *tx)
        .await?;
        let rec = map_commit_provenance_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            "delivery.commit_recorded",
            &serde_json::json!({
                "provenance_id": rec.id,
                "story_id": rec.story_id,
                "agent_name": rec.agent_name,
                "external_session_id": rec.external_session_id,
                "commit_sha": rec.commit_sha,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(rec)
    }

    /// Return the latest 100 project delivery records by recording time, irrespective of Git commit dates.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_commit_provenance(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<CommitProvenanceRecord>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, artifact_id, story_id, agent_name, external_session_id, repo_ref, commit_sha, pr_url, files_touched, attestation_dsse, recorded_by, recorded_at \
             FROM commit_provenance WHERE project_id = $1 ORDER BY recorded_at DESC LIMIT 100",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_commit_provenance_row).collect())
    }
}

fn map_commit_provenance_row(r: &sqlx::postgres::PgRow) -> CommitProvenanceRecord {
    CommitProvenanceRecord {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        artifact_id: r.get("artifact_id"),
        story_id: r.get("story_id"),
        agent_name: r.get("agent_name"),
        external_session_id: r.get("external_session_id"),
        repo_ref: r.get("repo_ref"),
        commit_sha: r.get("commit_sha"),
        pr_url: r.get("pr_url"),
        files_touched: r.get("files_touched"),
        attestation_dsse: r.get("attestation_dsse"),
        recorded_by: r.get("recorded_by"),
        recorded_at: r.get("recorded_at"),
    }
}
