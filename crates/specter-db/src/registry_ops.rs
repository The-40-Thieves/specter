//! Repository operations for MCP Catalog, A2A Agents, Agent Runs,
//! and tenant Insights/Economics aggregation.

use crate::{DbError, SpecterDb};
use serde_json::{Value, json};
use specter_core::{A2aAgent, AgentRunRecord, McpCatalogEntry, TenantContext};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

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
    /// Register or update an MCP server by tenant and slug without creating a second catalog entry.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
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

    /// Read tenant registrations in reverse creation order, excluding any virtual entries added by the API.
    #[tracing::instrument(level = "debug", skip_all)]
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

    /// Register an agent by slug or refresh its discovery metadata.
    #[tracing::instrument(level = "debug", skip_all)]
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

    /// Read registered agents in reverse creation order without contacting their remote endpoints.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_a2a_agents(&self, ctx: &TenantContext) -> Result<Vec<A2aAgent>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM a2a_agents ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_a2a).collect())
    }

    /// Save a completed execution summary, including optional work order and delivery references.
    #[tracing::instrument(level = "debug", skip_all)]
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

    /// Commit a durable, non-success record before handing work to a worker.
    /// Lock and recheck the approved snapshot so a concurrent edit cannot slip
    /// between dispatch preflight and the reservation.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn reserve_agent_run(
        &self,
        ctx: &TenantContext,
        project: Uuid,
        code: &str,
        approval: &(Uuid, Uuid, Value),
        runner: &str,
        mode: &str,
    ) -> Result<Uuid, DbError> {
        let (order, revision, task) = approval;
        let digest = specter_jcs::canonical_sha256_hex(task)
            .map_err(|_| DbError::Conflict("invalid reviewed task".into()))?;
        let input = json!({"story_code":code,"isolated":true,"order_revision":revision,
                           "reviewed_task_sha256":digest});
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let id = sqlx::query_scalar(
            "INSERT INTO agent_runs (org_id, project_id, work_order_id, runner, mode, status, input_json)
             SELECT w.org_id, w.project_id, w.id, $7, $8, 'incomplete', $9
             FROM work_orders w JOIN projects p ON p.id=w.project_id AND p.org_id=w.org_id
             WHERE w.org_id=$1 AND w.project_id=$2 AND w.id=$3 AND w.code=$4
               AND w.revision=$5 AND w.approved_revision=w.revision AND w.status='open'
               AND w.approved_by=w.linear_draft->>'required_reviewer' AND w.imported_by<>w.approved_by
               AND w.linear_draft->'blockers'='[]'::jsonb
               AND jsonb_build_object('scope',w.linear_draft->'scope','acceptance_checks',w.linear_draft->'acceptance_checks')=$6
             FOR SHARE OF w RETURNING id",
        )
        .bind(ctx.org_id).bind(project).bind(order).bind(code).bind(revision)
        .bind(task).bind(runner).bind(mode).bind(input)
        .fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Finalize once, without reading the potentially superseded work order.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn finish_agent_run(
        &self,
        ctx: &TenantContext,
        id: Uuid,
        status: &str,
        branch: Option<&str>,
        duration_ms: u64,
        output: &Value,
    ) -> Result<(), DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        sqlx::query(
            "UPDATE agent_runs SET status=$3, branch_name=$4, duration_ms=$5, output_json=$6
             WHERE org_id=$1 AND id=$2 AND status='incomplete' AND $3<>'incomplete' RETURNING id",
        )
        .bind(ctx.org_id)
        .bind(id)
        .bind(status)
        .bind(branch)
        .bind(i32::try_from(duration_ms).unwrap_or(i32::MAX))
        .bind(output)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Read the latest run records across the tenant, capped at 200 rows.
    #[tracing::instrument(level = "debug", skip_all)]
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

    /// Aggregate visible delivery activity and model usage in one tenant transaction.
    /// Saved hours are estimates based on artifact and completed work order counts.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_insights_summary(&self, ctx: &TenantContext) -> Result<Value, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let projects: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects")
            .fetch_one(&mut *tx)
            .await?;
        let artifacts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM artifacts")
            .fetch_one(&mut *tx)
            .await?;
        let approved: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM artifacts WHERE status = 'approved'")
                .fetch_one(&mut *tx)
                .await?;
        let work_orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders")
            .fetch_one(&mut *tx)
            .await?;
        let wo_done: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM work_orders WHERE status = 'completed'")
                .fetch_one(&mut *tx)
                .await?;
        let commits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM commit_provenance")
            .fetch_one(&mut *tx)
            .await?;
        let ds_masked: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM veil_audit_log WHERE action = 'mask'")
                .fetch_one(&mut *tx)
                .await?;
        let llm_calls: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM llm_invocations")
            .fetch_one(&mut *tx)
            .await?;
        let avg_latency: f64 =
            sqlx::query_scalar("SELECT COALESCE(AVG(latency_ms)::float8, 0) FROM llm_invocations")
                .fetch_one(&mut *tx)
                .await?;
        let agent_runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs")
            .fetch_one(&mut *tx)
            .await?;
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

fn map_mcp_entry(r: &PgRow) -> McpCatalogEntry {
    McpCatalogEntry {
        id: r.get("id"),
        org_id: r.get("org_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        transport: r.get("transport"),
        endpoint_or_cmd: r.get("endpoint_or_cmd"),
        auth_mode: r.get("auth_mode"),
        skill_group: r.get("skill_group"),
        capabilities_json: r.get("capabilities_json"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}

fn map_a2a(r: &PgRow) -> A2aAgent {
    A2aAgent {
        id: r.get("id"),
        org_id: r.get("org_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        agent_card_url: r.get("agent_card_url"),
        protocol_version: r.get("protocol_version"),
        allowed_stages: r.get("allowed_stages"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}

fn map_agent_run(r: &PgRow) -> AgentRunRecord {
    AgentRunRecord {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        work_order_id: r.get("work_order_id"),
        runner: r.get("runner"),
        mode: r.get("mode"),
        status: r.get("status"),
        branch_name: r.get("branch_name"),
        pr_url: r.get("pr_url"),
        input_json: r.get("input_json"),
        output_json: r.get("output_json"),
        duration_ms: r.get("duration_ms"),
        error_text: r.get("error_text"),
        created_at: r.get("created_at"),
    }
}
