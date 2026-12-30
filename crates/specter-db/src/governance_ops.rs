//! Repository operations for Company Context KB, Custom Policies, Custom Stages,
//! Custom Templates, MCP Catalog, A2A Agents, Agent Runs, Tenant Settings,
//! append-only SpecterVeil Audit Log, and Insights/Economics aggregation.

use crate::{DbError, SpecterDb};
use serde_json::{Value, json};
use specter_core::{
    A2aAgent, AgentRunRecord, CustomPolicy, CustomStage, CustomTemplate, VeilAuditRecord,
    KbDocument, McpCatalogEntry, TenantContext, TenantSettings,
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

#[derive(Debug, Clone)]
pub struct NewAgentRun<'a> {
    pub project_id: Option<Uuid>,
    pub work_order_id: Option<Uuid>,
    pub runner: &'a str,
    pub mode: &'a str,
    pub status: &'a str,
    pub branch_name: Option<&'a str>,
    pub pr_url: Option<&'a str>,
    pub input_json: &'a Value,
    pub output_json: &'a Value,
    pub duration_ms: i32,
    pub error_text: Option<&'a str>,
}

impl SpecterDb {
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

    pub async fn list_kb_documents(&self, ctx: &TenantContext) -> Result<Vec<KbDocument>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM kb_documents ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_kb).collect())
    }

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

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_mcp_catalog_entry(
        &self,
        ctx: &TenantContext,
        slug: &str,
        name: &str,
        transport: &str,
        endpoint_or_cmd: &str,
        auth_mode: &str,
        skill_group: &str,
        capabilities_json: &Value,
    ) -> Result<McpCatalogEntry, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO mcp_catalog_entries (org_id, slug, name, transport, endpoint_or_cmd, auth_mode, skill_group, capabilities_json) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT (org_id, slug) DO UPDATE SET name = EXCLUDED.name, transport = EXCLUDED.transport, \
               endpoint_or_cmd = EXCLUDED.endpoint_or_cmd, skill_group = EXCLUDED.skill_group, capabilities_json = EXCLUDED.capabilities_json \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(slug)
        .bind(name)
        .bind(transport)
        .bind(endpoint_or_cmd)
        .bind(auth_mode)
        .bind(skill_group)
        .bind(capabilities_json)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_mcp_entry(&row))
    }

    pub async fn list_mcp_catalog(
        &self,
        ctx: &TenantContext,
    ) -> Result<Vec<McpCatalogEntry>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM mcp_catalog_entries ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_mcp_entry).collect())
    }

    pub async fn upsert_a2a_agent(
        &self,
        ctx: &TenantContext,
        slug: &str,
        name: &str,
        agent_card_url: &str,
        protocol_version: &str,
        allowed_stages: &Value,
    ) -> Result<A2aAgent, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO a2a_agents (org_id, slug, name, agent_card_url, protocol_version, allowed_stages) \
             VALUES ($1,$2,$3,$4,$5,$6) \
             ON CONFLICT (org_id, slug) DO UPDATE SET name = EXCLUDED.name, agent_card_url = EXCLUDED.agent_card_url, \
               protocol_version = EXCLUDED.protocol_version, allowed_stages = EXCLUDED.allowed_stages \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(slug)
        .bind(name)
        .bind(agent_card_url)
        .bind(protocol_version)
        .bind(allowed_stages)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_a2a(&row))
    }

    pub async fn list_a2a_agents(&self, ctx: &TenantContext) -> Result<Vec<A2aAgent>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM a2a_agents ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_a2a).collect())
    }

    pub async fn record_agent_run(
        &self,
        ctx: &TenantContext,
        input: &NewAgentRun<'_>,
    ) -> Result<AgentRunRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO agent_runs (org_id, project_id, work_order_id, runner, mode, status, branch_name, pr_url, input_json, output_json, duration_ms, error_text) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(input.project_id)
        .bind(input.work_order_id)
        .bind(input.runner)
        .bind(input.mode)
        .bind(input.status)
        .bind(input.branch_name)
        .bind(input.pr_url)
        .bind(input.input_json)
        .bind(input.output_json)
        .bind(input.duration_ms)
        .bind(input.error_text)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_agent_run(&row))
    }

    pub async fn list_agent_runs(
        &self,
        ctx: &TenantContext,
        limit: i64,
    ) -> Result<Vec<AgentRunRecord>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM agent_runs ORDER BY created_at DESC LIMIT $1")
            .bind(limit.clamp(1, 200))
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_agent_run).collect())
    }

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

    pub async fn get_tenant_settings(&self, ctx: &TenantContext) -> Result<TenantSettings, DbError> {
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

    pub async fn get_insights_summary(&self, ctx: &TenantContext) -> Result<Value, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let projects: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects").fetch_one(&mut *tx).await?;
        let artifacts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM artifacts").fetch_one(&mut *tx).await?;
        let approved: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM artifacts WHERE status = 'approved'").fetch_one(&mut *tx).await?;
        let work_orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders").fetch_one(&mut *tx).await?;
        let wo_done: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders WHERE status = 'completed'").fetch_one(&mut *tx).await?;
        let commits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM commit_provenance").fetch_one(&mut *tx).await?;
        let ds_masked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM veil_audit_log WHERE action = 'mask'").fetch_one(&mut *tx).await?;
        let llm_calls: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM llm_invocations").fetch_one(&mut *tx).await?;
        let avg_latency: f64 = sqlx::query_scalar("SELECT COALESCE(AVG(latency_ms)::float8, 0) FROM llm_invocations").fetch_one(&mut *tx).await?;
        let agent_runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs").fetch_one(&mut *tx).await?;
        tx.commit().await?;
        let estimated_saved_hours = (artifacts as f64 * 2.5) + (wo_done as f64 * 1.5);
        Ok(json!({
            "projects": projects,
            "artifacts_total": artifacts,
            "artifacts_approved": approved,
            "work_orders_total": work_orders,
            "work_orders_completed": wo_done,
            "governed_commits": commits,
            "veil_masked_events": ds_masked,
            "llm_invocations": llm_calls,
            "avg_llm_latency_ms": avg_latency,
            "agent_runs": agent_runs,
            "estimated_saved_hours": estimated_saved_hours,
        }))
    }
}

fn map_kb(r: &PgRow) -> KbDocument {
    KbDocument {
        id: r.get("id"), org_id: r.get("org_id"), team_id: r.get("team_id"),
        title: r.get("title"), source_type: r.get("source_type"), source_ref: r.get("source_ref"),
        content_md: r.get("content_md"), priority: r.get("priority"), stage_scope: r.get("stage_scope"),
        folder: r.get("folder"), created_at: r.get("created_at"),
    }
}
fn map_policy(r: &PgRow) -> CustomPolicy {
    CustomPolicy {
        id: r.get("id"), org_id: r.get("org_id"), team_id: r.get("team_id"),
        name: r.get("name"), category: r.get("category"), framework: r.get("framework"),
        stage_scope: r.get("stage_scope"), rule_description: r.get("rule_description"),
        rego_source: r.get("rego_source"), enabled: r.get("enabled"), created_at: r.get("created_at"),
    }
}
fn map_stage(r: &PgRow) -> CustomStage {
    CustomStage {
        id: r.get("id"), org_id: r.get("org_id"), slug: r.get("slug"), name: r.get("name"),
        position_after: r.get("position_after"), journey_scope: r.get("journey_scope"),
        system_prompt: r.get("system_prompt"), user_prompt: r.get("user_prompt"),
        required_sections: r.get("required_sections"), hard_deps: r.get("hard_deps"),
        soft_deps: r.get("soft_deps"), context_budget: r.get("context_budget"),
        requires_approval: r.get("requires_approval"), enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}
fn map_template(r: &PgRow) -> CustomTemplate {
    CustomTemplate {
        id: r.get("id"), org_id: r.get("org_id"), slug: r.get("slug"), name: r.get("name"),
        category: r.get("category"), source_stack: r.get("source_stack"),
        target_stack: r.get("target_stack"), config_json: r.get("config_json"),
        created_at: r.get("created_at"),
    }
}
fn map_mcp_entry(r: &PgRow) -> McpCatalogEntry {
    McpCatalogEntry {
        id: r.get("id"), org_id: r.get("org_id"), slug: r.get("slug"), name: r.get("name"),
        transport: r.get("transport"), endpoint_or_cmd: r.get("endpoint_or_cmd"),
        auth_mode: r.get("auth_mode"), skill_group: r.get("skill_group"),
        capabilities_json: r.get("capabilities_json"), enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}
fn map_a2a(r: &PgRow) -> A2aAgent {
    A2aAgent {
        id: r.get("id"), org_id: r.get("org_id"), slug: r.get("slug"), name: r.get("name"),
        agent_card_url: r.get("agent_card_url"), protocol_version: r.get("protocol_version"),
        allowed_stages: r.get("allowed_stages"), enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}
fn map_agent_run(r: &PgRow) -> AgentRunRecord {
    AgentRunRecord {
        id: r.get("id"), org_id: r.get("org_id"), project_id: r.get("project_id"),
        work_order_id: r.get("work_order_id"), runner: r.get("runner"), mode: r.get("mode"),
        status: r.get("status"), branch_name: r.get("branch_name"), pr_url: r.get("pr_url"),
        input_json: r.get("input_json"), output_json: r.get("output_json"),
        duration_ms: r.get("duration_ms"), error_text: r.get("error_text"),
        created_at: r.get("created_at"),
    }
}
fn map_settings(r: &PgRow) -> TenantSettings {
    TenantSettings {
        org_id: r.get("org_id"), default_model_tier: r.get("default_model_tier"),
        allow_unapproved_access: r.get("allow_unapproved_access"),
        feature_flags_json: r.get("feature_flags_json"), updated_at: r.get("updated_at"),
    }
}
fn map_ds_log(r: &PgRow) -> VeilAuditRecord {
    VeilAuditRecord {
        seq: r.get("seq"), id: r.get("id"), org_id: r.get("org_id"),
        surface: r.get("surface"), action: r.get("action"),
        input_sha256: r.get("input_sha256"), output_sha256: r.get("output_sha256"),
        counts_json: r.get("counts_json"), created_at: r.get("created_at"),
    }
}
