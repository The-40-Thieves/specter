//! Tenant-scoped pipeline artifacts and RTM lineage operations.

use crate::{DbError, SpecterDb};
use serde_json::Value;
use specter_core::{Artifact, ArtifactLink, TenantContext};
use sqlx::Row;
use uuid::Uuid;

impl SpecterDb {
    /// Create a draft revision and record its lineage and audit event atomically.
    /// Versions advance within a project and stage. Replacing an earlier revision marks
    /// its downstream links stale and invalidates previously approved dependents.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_artifact(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        stage: &str,
        title: &str,
        content_json: &Value,
        content_md: &str,
        selected_option_id: Option<&str>,
        upstream_artifact_id: Option<Uuid>,
    ) -> Result<Artifact, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let next_ver: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version), 0) + 1 FROM artifacts WHERE project_id = $1 AND stage = $2",
        )
        .bind(project_id)
        .bind(stage)
        .fetch_one(&mut *tx)
        .await?;

        let content_sha256 = specter_jcs::canonical_sha256_hex(content_json)
            .unwrap_or_else(|_| specter_jcs::sha256_hex_bytes(content_md.as_bytes()));

        let prev_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM artifacts WHERE project_id = $1 AND stage = $2 ORDER BY version DESC LIMIT 1",
        )
        .bind(project_id)
        .bind(stage)
        .fetch_optional(&mut *tx)
        .await?;

        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO artifacts \
             (id, org_id, project_id, stage, version, status, title, content_json, content_md, content_sha256, selected_option_id, parent_revision_id, created_by) \
             VALUES ($1, $2, $3, $4, $5, 'draft', $6, $7, $8, $9, $10, $11, $12) \
             RETURNING id, org_id, project_id, stage, version, status, title, content_json, content_md, content_sha256, selected_option_id, parent_revision_id, created_by, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(stage)
        .bind(next_ver)
        .bind(title)
        .bind(content_json)
        .bind(content_md)
        .bind(&content_sha256)
        .bind(selected_option_id)
        .bind(prev_id)
        .bind(&ctx.actor_id)
        .fetch_one(&mut *tx)
        .await?;
        let artifact = map_artifact_row(&row);

        if let Some(old_id) = prev_id {
            let link_rows = sqlx::query(
                "SELECT source_artifact_id, target_artifact_id FROM artifact_links WHERE project_id = $1",
            )
            .bind(project_id)
            .fetch_all(&mut *tx)
            .await?;
            let edges: Vec<(Uuid, Uuid)> = link_rows
                .iter()
                .map(|r| (r.get("source_artifact_id"), r.get("target_artifact_id")))
                .collect();
            let stale_ids = specter_core::compute_stale_downstream(old_id, &edges);
            if !stale_ids.is_empty() {
                sqlx::query(
                    "UPDATE artifact_links SET is_stale = TRUE WHERE project_id = $1 AND target_artifact_id = ANY($2)",
                )
                .bind(project_id)
                .bind(&stale_ids)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "UPDATE artifacts SET status = 'stale' WHERE project_id = $1 AND id = ANY($2) AND status = 'approved'",
                )
                .bind(project_id)
                .bind(&stale_ids)
                .execute(&mut *tx)
                .await?;
            }
        }

        if let Some(up_id) = upstream_artifact_id {
            sqlx::query(
                "INSERT INTO artifact_links (org_id, project_id, source_artifact_id, target_artifact_id, relation) \
                 VALUES ($1, $2, $3, $4, 'derives_from') ON CONFLICT DO NOTHING",
            )
            .bind(ctx.org_id)
            .bind(project_id)
            .bind(up_id)
            .bind(artifact.id)
            .execute(&mut *tx)
            .await?;
        }

        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            "artifact.created",
            &serde_json::json!({
                "artifact_id": artifact.id,
                "stage": artifact.stage,
                "version": artifact.version,
                "content_sha256": artifact.content_sha256,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(artifact)
    }

    /// Group revisions by stage, newest version first within each stage.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_artifacts(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<Artifact>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, stage, version, status, title, content_json, content_md, content_sha256, selected_option_id, parent_revision_id, created_by, created_at \
             FROM artifacts WHERE project_id = $1 ORDER BY stage ASC, version DESC",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_artifact_row).collect())
    }

    /// Fetch a specific revision by ID, even if a newer revision has since been created.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_artifact(
        &self,
        ctx: &TenantContext,
        artifact_id: Uuid,
    ) -> Result<Artifact, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "SELECT id, org_id, project_id, stage, version, status, title, content_json, content_md, content_sha256, selected_option_id, parent_revision_id, created_by, created_at \
             FROM artifacts WHERE id = $1",
        )
        .bind(artifact_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("artifact {artifact_id}")))?;
        tx.commit().await?;
        Ok(map_artifact_row(&row))
    }

    /// Update the selection on the existing revision and audit the choice without creating another draft.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn select_artifact_option(
        &self,
        ctx: &TenantContext,
        artifact_id: Uuid,
        option_id: &str,
    ) -> Result<Artifact, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "UPDATE artifacts SET selected_option_id = $2 WHERE id = $1 \
             RETURNING id, org_id, project_id, stage, version, status, title, content_json, content_md, content_sha256, selected_option_id, parent_revision_id, created_by, created_at",
        )
        .bind(artifact_id)
        .bind(option_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("artifact {artifact_id}")))?;
        let artifact = map_artifact_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(artifact.project_id),
            "artifact.option_selected",
            &serde_json::json!({
                "artifact_id": artifact.id,
                "stage": artifact.stage,
                "selected_option_id": option_id,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(artifact)
    }

    /// Return project lineage in creation order, including stale links needed for impact analysis.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_artifact_links(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<ArtifactLink>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, source_artifact_id, target_artifact_id, relation, is_stale, created_at \
             FROM artifact_links WHERE project_id = $1 ORDER BY created_at ASC",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows
            .iter()
            .map(|r| ArtifactLink {
                id: r.get("id"),
                org_id: r.get("org_id"),
                project_id: r.get("project_id"),
                source_artifact_id: r.get("source_artifact_id"),
                target_artifact_id: r.get("target_artifact_id"),
                relation: r.get("relation"),
                is_stale: r.get("is_stale"),
                created_at: r.get("created_at"),
            })
            .collect())
    }
}

fn map_artifact_row(r: &sqlx::postgres::PgRow) -> Artifact {
    Artifact {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        stage: r.get("stage"),
        version: r.get("version"),
        status: r.get("status"),
        title: r.get("title"),
        content_json: r.get("content_json"),
        content_md: r.get("content_md"),
        content_sha256: r.get("content_sha256"),
        selected_option_id: r.get("selected_option_id"),
        parent_revision_id: r.get("parent_revision_id"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
    }
}
