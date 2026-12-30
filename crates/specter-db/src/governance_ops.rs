//! Repository operations for Company Context KB, Custom Policies, Custom Stages,
//! Custom Templates, Tenant Settings, and append-only SpecterVeil Audit Log.
//! MCP Catalog, A2A Agents, Agent Runs, and Insights live in `registry_ops.rs`.

use crate::{DbError, SpecterDb};
use serde_json::{Value, json};
use specter_core::{
    CustomPolicy, CustomStage, CustomTemplate, KbDocument, TenantContext, TenantSettings,
    VeilAuditRecord,
};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct NewKbDoc<'a> {
    pub team_id: Option<Uuid>,
    pub title: &'a str,
    pub source_type: &'a str,
    pub source_ref: &'a str,
    pub content_md: &'a str,
    pub priority: &'a str,
    pub stage_scope: &'a str,
    pub folder: &'a str,
}

#[derive(Debug, Clone)]
pub struct NewCustomPolicy<'a> {
    pub team_id: Option<Uuid>,
    pub name: &'a str,
    pub category: &'a str,
    pub framework: &'a str,
    pub stage_scope: &'a str,
    pub rule_description: &'a str,
    pub rego_source: &'a str,
}

#[derive(Debug, Clone)]
pub struct NewCustomStage<'a> {
    pub slug: &'a str,
    pub name: &'a str,
    pub position_after: &'a str,
    pub journey_scope: &'a str,
    pub system_prompt: &'a str,
    pub user_prompt: &'a str,
    pub required_sections: &'a Value,
    pub hard_deps: &'a Value,
    pub soft_deps: &'a Value,
    pub context_budget: i32,
    pub requires_approval: bool,
}

impl SpecterDb {
    /// Store the supplied Markdown with its folder, priority and stage scope for context selection.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_kb_document(
        &self,
        ctx: &TenantContext,
        input: &NewKbDoc<'_>,
    ) -> Result<KbDocument, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO kb_documents (org_id, team_id, title, source_type, source_ref, content_md, priority, stage_scope, folder) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(input.team_id)
        .bind(input.title)
        .bind(input.source_type)
        .bind(input.source_ref)
        .bind(input.content_md)
        .bind(input.priority)
        .bind(input.stage_scope)
        .bind(input.folder)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_kb(&row))
    }

    /// Read tenant documents in reverse creation order before filtering by stage or team.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_kb_documents(&self, ctx: &TenantContext) -> Result<Vec<KbDocument>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM kb_documents ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_kb).collect())
    }

    /// Persist the tenant policy definition for subsequent evaluation.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_custom_policy(
        &self,
        ctx: &TenantContext,
        input: &NewCustomPolicy<'_>,
    ) -> Result<CustomPolicy, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO custom_policies (org_id, team_id, name, category, framework, stage_scope, rule_description, rego_source) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(input.team_id)
        .bind(input.name)
        .bind(input.category)
        .bind(input.framework)
        .bind(input.stage_scope)
        .bind(input.rule_description)
        .bind(input.rego_source)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_policy(&row))
    }

    /// Return tenant policy definitions in reverse creation order, independently of built-in packs.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_custom_policies(
        &self,
        ctx: &TenantContext,
    ) -> Result<Vec<CustomPolicy>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM custom_policies ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_policy).collect())
    }

    /// Insert a stage or refresh its configuration by tenant and slug.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_custom_stage(
        &self,
        ctx: &TenantContext,
        input: &NewCustomStage<'_>,
    ) -> Result<CustomStage, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO custom_stages (org_id, slug, name, position_after, journey_scope, system_prompt, user_prompt, required_sections, hard_deps, soft_deps, context_budget, requires_approval) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) \
             ON CONFLICT (org_id, slug) DO UPDATE SET name = EXCLUDED.name, position_after = EXCLUDED.position_after, \
               system_prompt = EXCLUDED.system_prompt, user_prompt = EXCLUDED.user_prompt, requires_approval = EXCLUDED.requires_approval \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(input.slug)
        .bind(input.name)
        .bind(input.position_after)
        .bind(input.journey_scope)
        .bind(input.system_prompt)
        .bind(input.user_prompt)
        .bind(input.required_sections)
        .bind(input.hard_deps)
        .bind(input.soft_deps)
        .bind(input.context_budget)
        .bind(input.requires_approval)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_stage(&row))
    }

    /// Read custom stages by creation time. Apply placement rules separately to obtain pipeline order.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_custom_stages(
        &self,
        ctx: &TenantContext,
    ) -> Result<Vec<CustomStage>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM custom_stages ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_stage).collect())
    }

    /// Save a tenant template by slug. Reusing a slug updates its name and configuration.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_custom_template(
        &self,
        ctx: &TenantContext,
        slug: &str,
        name: &str,
        category: &str,
        source_stack: &str,
        target_stack: &str,
        config_json: &Value,
    ) -> Result<CustomTemplate, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO custom_templates (org_id, slug, name, category, source_stack, target_stack, config_json) \
             VALUES ($1,$2,$3,$4,$5,$6,$7) \
             ON CONFLICT (org_id, slug) DO UPDATE SET name = EXCLUDED.name, config_json = EXCLUDED.config_json \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(slug)
        .bind(name)
        .bind(category)
        .bind(source_stack)
        .bind(target_stack)
        .bind(config_json)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_template(&row))
    }

    /// Read the tenant's templates, newest first. Callers can combine them with the built-in catalog.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_custom_templates(
        &self,
        ctx: &TenantContext,
    ) -> Result<Vec<CustomTemplate>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM custom_templates ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_template).collect())
    }

    /// Replace the tenant's model tier, access preference and feature flags as a unit.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn upsert_tenant_settings(
        &self,
        ctx: &TenantContext,
        default_model_tier: &str,
        allow_unapproved_access: bool,
        feature_flags_json: &Value,
    ) -> Result<TenantSettings, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO tenant_settings (org_id, default_model_tier, allow_unapproved_access, feature_flags_json, updated_at) \
             VALUES ($1,$2,$3,$4,now()) \
             ON CONFLICT (org_id) DO UPDATE SET \
               default_model_tier = EXCLUDED.default_model_tier, \
               allow_unapproved_access = EXCLUDED.allow_unapproved_access, \
               feature_flags_json = EXCLUDED.feature_flags_json, updated_at = now() \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(default_model_tier)
        .bind(allow_unapproved_access)
        .bind(feature_flags_json)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_settings(&row))
    }

    /// Return stored settings or synthesize defaults without inserting a row.
    /// For synthesized settings, the update time reflects the read time.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_tenant_settings(
        &self,
        ctx: &TenantContext,
    ) -> Result<TenantSettings, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query("SELECT * FROM tenant_settings WHERE org_id = $1")
            .bind(ctx.org_id)
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        if let Some(r) = row {
            Ok(map_settings(&r))
        } else {
            Ok(TenantSettings {
                org_id: ctx.org_id,
                default_model_tier: "standard".into(),
                allow_unapproved_access: false,
                feature_flags_json: json!({
                    "enhanced_context": true,
                    "deep_analysis": true,
                    "database_migration": true,
                    "coding_agent": true,
                    "veil": true,
                    "specterscore": true
                }),
                updated_at: chrono::Utc::now(),
            })
        }
    }

    /// Record the surface, action, digests and aggregate counts for a redaction operation.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn append_veil_log(
        &self,
        ctx: &TenantContext,
        surface: &str,
        action: &str,
        input_sha256: &str,
        output_sha256: &str,
        counts_json: &Value,
    ) -> Result<VeilAuditRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO veil_audit_log (org_id, surface, action, input_sha256, output_sha256, counts_json) \
             VALUES ($1,$2,$3,$4,$5,$6) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(surface)
        .bind(action)
        .bind(input_sha256)
        .bind(output_sha256)
        .bind(counts_json)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_ds_log(&row))
    }

    /// Read the most recent events in descending sequence order with a limit of 1–500.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_veil_logs(
        &self,
        ctx: &TenantContext,
        limit: i64,
    ) -> Result<Vec<VeilAuditRecord>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM veil_audit_log ORDER BY seq DESC LIMIT $1")
            .bind(limit.clamp(1, 500))
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_ds_log).collect())
    }
}

fn map_kb(r: &PgRow) -> KbDocument {
    KbDocument {
        id: r.get("id"),
        org_id: r.get("org_id"),
        team_id: r.get("team_id"),
        title: r.get("title"),
        source_type: r.get("source_type"),
        source_ref: r.get("source_ref"),
        content_md: r.get("content_md"),
        priority: r.get("priority"),
        stage_scope: r.get("stage_scope"),
        folder: r.get("folder"),
        created_at: r.get("created_at"),
    }
}
fn map_policy(r: &PgRow) -> CustomPolicy {
    CustomPolicy {
        id: r.get("id"),
        org_id: r.get("org_id"),
        team_id: r.get("team_id"),
        name: r.get("name"),
        category: r.get("category"),
        framework: r.get("framework"),
        stage_scope: r.get("stage_scope"),
        rule_description: r.get("rule_description"),
        rego_source: r.get("rego_source"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}
fn map_stage(r: &PgRow) -> CustomStage {
    CustomStage {
        id: r.get("id"),
        org_id: r.get("org_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        position_after: r.get("position_after"),
        journey_scope: r.get("journey_scope"),
        system_prompt: r.get("system_prompt"),
        user_prompt: r.get("user_prompt"),
        required_sections: r.get("required_sections"),
        hard_deps: r.get("hard_deps"),
        soft_deps: r.get("soft_deps"),
        context_budget: r.get("context_budget"),
        requires_approval: r.get("requires_approval"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}
fn map_template(r: &PgRow) -> CustomTemplate {
    CustomTemplate {
        id: r.get("id"),
        org_id: r.get("org_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        category: r.get("category"),
        source_stack: r.get("source_stack"),
        target_stack: r.get("target_stack"),
        config_json: r.get("config_json"),
        created_at: r.get("created_at"),
    }
}
fn map_settings(r: &PgRow) -> TenantSettings {
    TenantSettings {
        org_id: r.get("org_id"),
        default_model_tier: r.get("default_model_tier"),
        allow_unapproved_access: r.get("allow_unapproved_access"),
        feature_flags_json: r.get("feature_flags_json"),
        updated_at: r.get("updated_at"),
    }
}
fn map_ds_log(r: &PgRow) -> VeilAuditRecord {
    VeilAuditRecord {
        seq: r.get("seq"),
        id: r.get("id"),
        org_id: r.get("org_id"),
        surface: r.get("surface"),
        action: r.get("action"),
        input_sha256: r.get("input_sha256"),
        output_sha256: r.get("output_sha256"),
        counts_json: r.get("counts_json"),
        created_at: r.get("created_at"),
    }
}
