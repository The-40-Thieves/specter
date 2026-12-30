//! Repository scans (SpecterScore), DB migration plans, and LLM provenance logs.

use crate::{DbError, SpecterDb};
use serde_json::Value;
use specter_core::{DbMigrationPlan, LlmInvocationRecord, RepoScan, TenantContext};
use sqlx::Row;
use uuid::Uuid;

impl SpecterDb {
    /// Persist the scan and its audit entry together. The caller supplies the score and dimension breakdown.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_repo_scan(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        repo_ref: &str,
        commit_sha: Option<&str>,
        overall_score: f32,
        nist_grade: &str,
        dimensions_json: &Value,
        findings_json: &Value,
        metrics_json: &Value,
    ) -> Result<RepoScan, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO repo_scans \
             (id, org_id, project_id, repo_ref, commit_sha, overall_score, nist_grade, dimensions_json, findings_json, metrics_json) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             RETURNING id, org_id, project_id, repo_ref, commit_sha, overall_score, nist_grade, dimensions_json, findings_json, metrics_json, scanned_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(repo_ref)
        .bind(commit_sha)
        .bind(overall_score)
        .bind(nist_grade)
        .bind(dimensions_json)
        .bind(findings_json)
        .bind(metrics_json)
        .fetch_one(&mut *tx)
        .await?;
        let scan = map_repo_scan_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            "repo.scanned",
            &serde_json::json!({
                "scan_id": scan.id,
                "repo_ref": scan.repo_ref,
                "overall_score": scan.overall_score,
                "nist_grade": scan.nist_grade,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(scan)
    }

    /// Return up to 50 scans, newest first. The comparison view uses the first two records.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_repo_scans(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<RepoScan>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, repo_ref, commit_sha, overall_score, nist_grade, dimensions_json, findings_json, metrics_json, scanned_at \
             FROM repo_scans WHERE project_id = $1 ORDER BY scanned_at DESC LIMIT 50",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_repo_scan_row).collect())
    }

    /// Save the proposed DDL and rollback script alongside the source analysis for later review.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_db_migration_plan(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        source_dialect: &str,
        target_dialect: &str,
        schema_ast_json: &Value,
        diff_risks_json: &Value,
        generated_ddl: &str,
        rollback_ddl: &str,
    ) -> Result<DbMigrationPlan, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO db_migration_plans \
             (id, org_id, project_id, source_dialect, target_dialect, schema_ast_json, diff_risks_json, generated_ddl, rollback_ddl) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             RETURNING id, org_id, project_id, source_dialect, target_dialect, schema_ast_json, diff_risks_json, generated_ddl, rollback_ddl, dry_run_status, dry_run_branch_id, dry_run_receipt, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(source_dialect)
        .bind(target_dialect)
        .bind(schema_ast_json)
        .bind(diff_risks_json)
        .bind(generated_ddl)
        .bind(rollback_ddl)
        .fetch_one(&mut *tx)
        .await?;
        let plan = map_db_plan_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            "db_migration.planned",
            &serde_json::json!({
                "plan_id": plan.id,
                "source_dialect": plan.source_dialect,
                "target_dialect": plan.target_dialect,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(plan)
    }

    /// Attach the rehearsal result to the existing plan and audit the change in the same transaction.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn update_db_dry_run(
        &self,
        ctx: &TenantContext,
        plan_id: Uuid,
        status: &str,
        branch_id: Option<&str>,
        receipt: &Value,
    ) -> Result<DbMigrationPlan, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "UPDATE db_migration_plans \
             SET dry_run_status = $2, dry_run_branch_id = $3, dry_run_receipt = $4 \
             WHERE id = $1 \
             RETURNING id, org_id, project_id, source_dialect, target_dialect, schema_ast_json, diff_risks_json, generated_ddl, rollback_ddl, dry_run_status, dry_run_branch_id, dry_run_receipt, created_at",
        )
        .bind(plan_id)
        .bind(status)
        .bind(branch_id)
        .bind(receipt)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("db_migration_plan {plan_id}")))?;
        let plan = map_db_plan_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(plan.project_id),
            "db_migration.dry_run",
            &serde_json::json!({
                "plan_id": plan.id,
                "status": status,
                "branch_id": branch_id,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(plan)
    }

    /// Load the saved plan by ID, including any earlier rehearsal receipt.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_db_migration_plan(
        &self,
        ctx: &TenantContext,
        plan_id: Uuid,
    ) -> Result<DbMigrationPlan, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "SELECT id, org_id, project_id, source_dialect, target_dialect, schema_ast_json, diff_risks_json, generated_ddl, rollback_ddl, dry_run_status, dry_run_branch_id, dry_run_receipt, created_at \
             FROM db_migration_plans WHERE id = $1",
        )
        .bind(plan_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("db_migration_plan {plan_id}")))?;
        tx.commit().await?;
        Ok(map_db_plan_row(&row))
    }

    /// Read the 50 most recent plans for a project, ordered by creation time.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_db_migration_plans(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<DbMigrationPlan>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, source_dialect, target_dialect, schema_ast_json, diff_risks_json, generated_ddl, rollback_ddl, dry_run_status, dry_run_branch_id, dry_run_receipt, created_at \
             FROM db_migration_plans WHERE project_id = $1 ORDER BY created_at DESC LIMIT 50",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_db_plan_row).collect())
    }

    /// Record usage, latency in milliseconds and content digests. Callers supply the digests rather than raw prompts.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_llm_invocation(
        &self,
        ctx: &TenantContext,
        project_id: Option<Uuid>,
        artifact_id: Option<Uuid>,
        provider: &str,
        model: &str,
        prompt_sha256: &str,
        output_sha256: &str,
        input_tokens: i32,
        output_tokens: i32,
        latency_ms: i32,
    ) -> Result<LlmInvocationRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO llm_invocations \
             (id, org_id, project_id, artifact_id, provider, model, prompt_sha256, output_sha256, input_tokens, output_tokens, latency_ms) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             RETURNING id, org_id, project_id, artifact_id, provider, model, prompt_sha256, output_sha256, input_tokens, output_tokens, latency_ms, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(artifact_id)
        .bind(provider)
        .bind(model)
        .bind(prompt_sha256)
        .bind(output_sha256)
        .bind(input_tokens)
        .bind(output_tokens)
        .bind(latency_ms)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(LlmInvocationRecord {
            id: row.get("id"),
            org_id: row.get("org_id"),
            project_id: row.get("project_id"),
            artifact_id: row.get("artifact_id"),
            provider: row.get("provider"),
            model: row.get("model"),
            prompt_sha256: row.get("prompt_sha256"),
            output_sha256: row.get("output_sha256"),
            input_tokens: row.get("input_tokens"),
            output_tokens: row.get("output_tokens"),
            latency_ms: row.get("latency_ms"),
            created_at: row.get("created_at"),
        })
    }
}

fn map_repo_scan_row(r: &sqlx::postgres::PgRow) -> RepoScan {
    RepoScan {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        repo_ref: r.get("repo_ref"),
        commit_sha: r.get("commit_sha"),
        overall_score: r.get("overall_score"),
        nist_grade: r.get("nist_grade"),
        dimensions_json: r.get("dimensions_json"),
        findings_json: r.get("findings_json"),
        metrics_json: r.get("metrics_json"),
        scanned_at: r.get("scanned_at"),
    }
}

fn map_db_plan_row(r: &sqlx::postgres::PgRow) -> DbMigrationPlan {
    DbMigrationPlan {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        source_dialect: r.get("source_dialect"),
        target_dialect: r.get("target_dialect"),
        schema_ast_json: r.get("schema_ast_json"),
        diff_risks_json: r.get("diff_risks_json"),
        generated_ddl: r.get("generated_ddl"),
        rollback_ddl: r.get("rollback_ddl"),
        dry_run_status: r.get("dry_run_status"),
        dry_run_branch_id: r.get("dry_run_branch_id"),
        dry_run_receipt: r.get("dry_run_receipt"),
        created_at: r.get("created_at"),
    }
}
