//! Repository operations for Work Orders, Semver App Context Snapshots,
//! Section Comments/Clarifications, and Product Roadmaps.

use crate::{DbError, SpecterDb};
use serde_json::Value;
use specter_core::{
    AppContextSnapshotRecord, Roadmap, RoadmapItem, SectionComment, TenantContext, WorkOrder,
};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct NewWorkOrder<'a> {
    pub project_id: Uuid,
    pub artifact_id: Option<Uuid>,
    pub code: &'a str,
    pub epic: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub priority: &'a str,
    pub depends_on: &'a Value,
    pub execution_layer: i32,
    pub acceptance_criteria: &'a Value,
}

#[derive(Debug, Clone)]
pub struct NewRoadmapItem<'a> {
    pub roadmap_id: Uuid,
    pub title: &'a str,
    pub quarter: &'a str,
    pub status: &'a str,
    pub epic_code: &'a str,
    pub intent_stub: &'a str,
    pub dependencies_json: &'a Value,
    pub linked_project_id: Option<Uuid>,
}

impl SpecterDb {
    /// Upsert by project and code. Replanning updates scheduling inputs and acceptance criteria
    /// while preserving the existing execution status and original artifact association.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_work_order(
        &self,
        ctx: &TenantContext,
        input: &NewWorkOrder<'_>,
    ) -> Result<WorkOrder, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO work_orders (org_id, project_id, artifact_id, code, epic, title, description, priority, depends_on, execution_layer, acceptance_criteria) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
             ON CONFLICT (org_id, project_id, code) DO UPDATE SET \
               title = EXCLUDED.title, description = EXCLUDED.description, priority = EXCLUDED.priority, \
               depends_on = EXCLUDED.depends_on, execution_layer = EXCLUDED.execution_layer, \
               acceptance_criteria = EXCLUDED.acceptance_criteria, updated_at = now() \
             WHERE work_orders.linear_draft IS NULL \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(input.project_id)
        .bind(input.artifact_id)
        .bind(input.code)
        .bind(input.epic)
        .bind(input.title)
        .bind(input.description)
        .bind(input.priority)
        .bind(input.depends_on)
        .bind(input.execution_layer)
        .bind(input.acceptance_criteria)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::Conflict("use Linear import to revise this order".into()))?;
        tx.commit().await?;
        Ok(map_work_order(&row))
    }

    /// Read work orders by execution layer, then code, for deterministic batch planning.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_work_orders(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<WorkOrder>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT * FROM work_orders WHERE project_id = $1 ORDER BY execution_layer ASC, code ASC",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_work_order).collect())
    }

    /// Update progress and any supplied delivery references. Omitted references keep their current values.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn update_work_order_status(
        &self,
        ctx: &TenantContext,
        work_order_id: Uuid,
        status: &str,
        branch_name: Option<&str>,
        pr_url: Option<&str>,
        commit_sha: Option<&str>,
    ) -> Result<WorkOrder, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "UPDATE work_orders SET status = $2, \
               branch_name = COALESCE($3, branch_name), \
               pr_url = COALESCE($4, pr_url), \
               commit_sha = COALESCE($5, commit_sha), \
               updated_at = now() \
             WHERE id = $1 AND (linear_draft IS NULL OR \
                (approved_revision = revision AND status <> 'blocked' AND \
                 ($2 <> 'open' OR status IN ('in_progress','in_review')))) RETURNING *",
        )
        .bind(work_order_id)
        .bind(status)
        .bind(branch_name)
        .bind(pr_url)
        .bind(commit_sha)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("work order {work_order_id}")))?;
        tx.commit().await?;
        Ok(map_work_order(&row))
    }

    /// Store the caller's canonical digest and snapshot with an optional fork parent.
    /// The snapshot and its audit event commit together.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_app_context_snapshot(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        semver: &str,
        ref_code: &str,
        canonical_sha256: &str,
        snapshot_json: &Value,
        forked_from_id: Option<Uuid>,
    ) -> Result<AppContextSnapshotRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO app_context_snapshots (org_id, project_id, semver, ref_code, canonical_sha256, snapshot_json, forked_from_id, created_by) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(semver)
        .bind(ref_code)
        .bind(canonical_sha256)
        .bind(snapshot_json)
        .bind(forked_from_id)
        .bind(&ctx.actor_id)
        .fetch_one(&mut *tx)
        .await?;
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            "app_context.snapshot",
            &serde_json::json!({ "semver": semver, "ref_code": ref_code, "sha256": canonical_sha256 }),
        )
        .await?;
        tx.commit().await?;
        Ok(map_snapshot(&row))
    }

    /// Read project snapshots by descending creation time, independently of their semantic versions.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_app_context_snapshots(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<AppContextSnapshotRecord>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT * FROM app_context_snapshots WHERE project_id = $1 ORDER BY created_at DESC",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_snapshot).collect())
    }

    /// Load a saved snapshot by ID for inspection or use as a fork parent.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_app_context_snapshot(
        &self,
        ctx: &TenantContext,
        snapshot_id: Uuid,
    ) -> Result<AppContextSnapshotRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query("SELECT * FROM app_context_snapshots WHERE id = $1")
            .bind(snapshot_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| DbError::NotFound(format!("snapshot {snapshot_id}")))?;
        tx.commit().await?;
        Ok(map_snapshot(&row))
    }

    /// Attach a comment to one section of an artifact revision under the current actor.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_section_comment(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        artifact_id: Uuid,
        section_key: &str,
        kind: &str,
        body: &str,
    ) -> Result<SectionComment, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO section_comments (org_id, project_id, artifact_id, section_key, kind, body, author_id) \
             VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(artifact_id)
        .bind(section_key)
        .bind(kind)
        .bind(body)
        .bind(&ctx.actor_id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_comment(&row))
    }

    /// Return the full discussion in creation order, including resolved comments.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_section_comments(
        &self,
        ctx: &TenantContext,
        artifact_id: Uuid,
    ) -> Result<Vec<SectionComment>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT * FROM section_comments WHERE artifact_id = $1 ORDER BY created_at ASC",
        )
        .bind(artifact_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_comment).collect())
    }

    /// Set the resolution flag explicitly so callers can also reopen a discussion.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn resolve_section_comment(
        &self,
        ctx: &TenantContext,
        comment_id: Uuid,
        resolved: bool,
    ) -> Result<SectionComment, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row =
            sqlx::query("UPDATE section_comments SET resolved = $2 WHERE id = $1 RETURNING *")
                .bind(comment_id)
                .bind(resolved)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| DbError::NotFound(format!("comment {comment_id}")))?;
        tx.commit().await?;
        Ok(map_comment(&row))
    }

    /// Create a named planning horizon for the tenant and supplied calendar year.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_roadmap(
        &self,
        ctx: &TenantContext,
        team_id: Option<Uuid>,
        name: &str,
        year: i32,
        description: &str,
    ) -> Result<Roadmap, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO roadmaps (org_id, team_id, name, year, description) VALUES ($1,$2,$3,$4,$5) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(team_id)
        .bind(name)
        .bind(year)
        .bind(description)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_roadmap(&row))
    }

    /// List the latest planning years first, with the newest roadmap first within a year.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_roadmaps(&self, ctx: &TenantContext) -> Result<Vec<Roadmap>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM roadmaps ORDER BY year DESC, created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_roadmap).collect())
    }

    /// Record a quarterly initiative with its dependency list and optional project link.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_roadmap_item(
        &self,
        ctx: &TenantContext,
        input: &NewRoadmapItem<'_>,
    ) -> Result<RoadmapItem, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO roadmap_items (org_id, roadmap_id, title, quarter, status, epic_code, intent_stub, dependencies_json, linked_project_id) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(input.roadmap_id)
        .bind(input.title)
        .bind(input.quarter)
        .bind(input.status)
        .bind(input.epic_code)
        .bind(input.intent_stub)
        .bind(input.dependencies_json)
        .bind(input.linked_project_id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_roadmap_item(&row))
    }

    /// Order initiatives by quarter and then creation time for the roadmap grid.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_roadmap_items(
        &self,
        ctx: &TenantContext,
        roadmap_id: Uuid,
    ) -> Result<Vec<RoadmapItem>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT * FROM roadmap_items WHERE roadmap_id = $1 ORDER BY quarter ASC, created_at ASC",
        )
        .bind(roadmap_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_roadmap_item).collect())
    }
}

fn map_work_order(r: &PgRow) -> WorkOrder {
    WorkOrder {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        artifact_id: r.get("artifact_id"),
        code: r.get("code"),
        epic: r.get("epic"),
        title: r.get("title"),
        description: r.get("description"),
        priority: r.get("priority"),
        status: r.get("status"),
        depends_on: r.get("depends_on"),
        execution_layer: r.get("execution_layer"),
        acceptance_criteria: r.get("acceptance_criteria"),
        branch_name: r.get("branch_name"),
        pr_url: r.get("pr_url"),
        commit_sha: r.get("commit_sha"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

fn map_snapshot(r: &PgRow) -> AppContextSnapshotRecord {
    AppContextSnapshotRecord {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        semver: r.get("semver"),
        ref_code: r.get("ref_code"),
        canonical_sha256: r.get("canonical_sha256"),
        snapshot_json: r.get("snapshot_json"),
        forked_from_id: r.get("forked_from_id"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
    }
}

fn map_comment(r: &PgRow) -> SectionComment {
    SectionComment {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        artifact_id: r.get("artifact_id"),
        section_key: r.get("section_key"),
        kind: r.get("kind"),
        body: r.get("body"),
        author_id: r.get("author_id"),
        resolved: r.get("resolved"),
        created_at: r.get("created_at"),
    }
}

fn map_roadmap(r: &PgRow) -> Roadmap {
    Roadmap {
        id: r.get("id"),
        org_id: r.get("org_id"),
        team_id: r.get("team_id"),
        name: r.get("name"),
        year: r.get("year"),
        description: r.get("description"),
        created_at: r.get("created_at"),
    }
}

fn map_roadmap_item(r: &PgRow) -> RoadmapItem {
    RoadmapItem {
        id: r.get("id"),
        org_id: r.get("org_id"),
        roadmap_id: r.get("roadmap_id"),
        title: r.get("title"),
        quarter: r.get("quarter"),
        status: r.get("status"),
        epic_code: r.get("epic_code"),
        intent_stub: r.get("intent_stub"),
        dependencies_json: r.get("dependencies_json"),
        linked_project_id: r.get("linked_project_id"),
        created_at: r.get("created_at"),
    }
}
