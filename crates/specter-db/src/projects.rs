//! Tenant-scoped project CRUD operations.

use crate::{DbError, SpecterDb};
use specter_core::{Project, TenantContext};
use sqlx::Row;
use uuid::Uuid;

impl SpecterDb {
    /// Create a project under the current organization and commit its initial audit event with it.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_project(
        &self,
        ctx: &TenantContext,
        slug: &str,
        name: &str,
        description: &str,
        journey_type: &str,
        repo_url: Option<&str>,
    ) -> Result<Project, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO projects (id, org_id, slug, name, description, journey_type, repo_url) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             RETURNING id, org_id, slug, name, description, journey_type, repo_url, default_branch, active_policy_packs, created_at, updated_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(slug)
        .bind(name)
        .bind(description)
        .bind(journey_type)
        .bind(repo_url)
        .fetch_one(&mut *tx)
        .await?;
        let project = map_project_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project.id),
            "project.created",
            &serde_json::json!({
                "project_id": project.id,
                "slug": project.slug,
                "journey_type": project.journey_type,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(project)
    }

    /// Read recently updated projects first. The requested page size is clamped to 1–200.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_projects(
        &self,
        ctx: &TenantContext,
        limit: i64,
    ) -> Result<Vec<Project>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let capped = limit.clamp(1, 200);
        let rows = sqlx::query(
            "SELECT id, org_id, slug, name, description, journey_type, repo_url, default_branch, active_policy_packs, created_at, updated_at \
             FROM projects ORDER BY updated_at DESC LIMIT $1",
        )
        .bind(capped)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_project_row).collect())
    }

    /// Return the visible project for this ID or a not-found error.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_project(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Project, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "SELECT id, org_id, slug, name, description, journey_type, repo_url, default_branch, active_policy_packs, created_at, updated_at \
             FROM projects WHERE id = $1",
        )
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("project {project_id}")))?;
        tx.commit().await?;
        Ok(map_project_row(&row))
    }
}

fn map_project_row(r: &sqlx::postgres::PgRow) -> Project {
    Project {
        id: r.get("id"),
        org_id: r.get("org_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        description: r.get("description"),
        journey_type: r.get("journey_type"),
        repo_url: r.get("repo_url"),
        default_branch: r.get("default_branch"),
        active_policy_packs: r.get("active_policy_packs"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}
