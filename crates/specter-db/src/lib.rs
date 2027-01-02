//! Portable PostgreSQL 17 multi-tenant repository layer with transaction-local
//! `FORCE ROW LEVEL SECURITY` (`set_config(..., true)` — safe with PgBouncer,
//! Neon Pooler, and Supabase Supavisor in Transaction Mode).
//!
//! Enable `specter_db=debug` to time repository calls and nested transaction setup.
//! Spans use operation names only. Keep arguments and return values out of the
//! trace because they can include connection URLs, tenant data and document text.

mod analysis;
mod artifacts;
mod connectors;
mod governance;
mod governance_ops;
mod linear_drafts;
pub mod neon;
mod projects;
mod provenance;
mod registry_ops;
mod services_ops;
mod workflow_ops;

pub use connectors::ConnectorConfigRow;
pub use governance_ops::{NewCustomPolicy, NewCustomStage, NewKbDoc};
pub use linear_drafts::{DraftReceipt, LinearDraft, LinearIssue};
pub use registry_ops::NewAgentRun;
pub use services_ops::NewService;
pub use sqlx as sqlx_exports;
pub use workflow_ops::{NewRoadmapItem, NewWorkOrder};

use serde_json::Value;
use specter_core::{
    AuditLedgerEntry, TenantContext,
    provenance::{
        ChainEntryRef, ChainVerificationReport, GENESIS_PREV_HASH, compute_entry_hash,
        verify_ledger_chain,
    },
};
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgPoolOptions};
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("provenance error: {0}")]
    Provenance(#[from] specter_core::ProvenanceError),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("external api error: {0}")]
    External(String),
}

/// A clone shares the same connection pool. Each tenant operation establishes
/// its own transaction context before issuing queries.
#[derive(Clone)]
pub struct SpecterDb {
    pool: PgPool,
}

impl std::fmt::Debug for SpecterDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpecterDb").finish()
    }
}

impl SpecterDb {
    /// Open a pool with a ten-second acquisition timeout. The URL selects the database role for every connection.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn connect(database_url: &str, max_connections: u32) -> Result<Self, DbError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(10))
            .connect(database_url)
            .await?;
        Ok(Self { pool })
    }

    /// Access the underlying pool for operations such as migration rehearsals.
    /// Use [`Self::begin_tenant_tx`] for queries that depend on tenant identity.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Run portable SQL migrations (typically executed with `DATABASE_ADMIN_URL`).
    /// The SQL files are embedded at build time. Rebuild the binary after adding a migration.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn run_migrations(&self) -> Result<(), DbError> {
        sqlx::migrate!("../../db/migrations")
            .run(&self.pool)
            .await?;
        Ok(())
    }

    /// Begin a transaction and bind tenant identity via transaction-local `set_config`.
    /// Automatically clears on COMMIT/ROLLBACK so pooled connections never leak tenant state.
    /// Use the returned transaction for every statement in the operation, including its audit entry.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn begin_tenant_tx(
        &self,
        ctx: &TenantContext,
    ) -> Result<Transaction<'_, Postgres>, DbError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "SELECT set_config('app.org_id', $1, true), \
                    set_config('app.actor_id', $2, true), \
                    set_config('app.actor_role', $3, true)",
        )
        .bind(ctx.org_id.to_string())
        .bind(&ctx.actor_id)
        .bind(ctx.actor_role.as_str())
        .execute(&mut *tx)
        .await?;
        Ok(tx)
    }

    /// Probe the pool with a single round trip without requiring a tenant context.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn health_check(&self) -> Result<(), DbError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Ensure an organization row exists (admin operation for SaaS onboarding / tests).
    /// An existing ID keeps its original slug, display name and plan.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn ensure_org_admin(
        &self,
        id: Uuid,
        slug: &str,
        name: &str,
        plan: &str,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO organizations (id, slug, name, plan) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(id)
        .bind(slug)
        .bind(name)
        .bind(plan)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Append a hash-chained immutable event to `audit_ledger` inside an active tenant transaction.
    /// The caller owns the commit, so the data change and its audit record can roll back together.
    /// Appends for one organization are serialized until commit so the chain cannot fork.
    /// Call this last in the transaction to keep the lock short.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn append_audit_tx(
        tx: &mut Transaction<'_, Postgres>,
        ctx: &TenantContext,
        project_id: Option<Uuid>,
        event_type: &str,
        payload_json: &Value,
    ) -> Result<AuditLedgerEntry, DbError> {
        // READ COMMITTED takes a new snapshot per statement, so the read below sees
        // the entry committed by the previous lock holder.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('audit_ledger:' || $1, 0))")
            .bind(ctx.org_id.to_string())
            .execute(&mut **tx)
            .await?;
        let prev_hash: String =
            sqlx::query_scalar("SELECT entry_hash FROM audit_ledger ORDER BY seq DESC LIMIT 1")
                .fetch_optional(&mut **tx)
                .await?
                .unwrap_or_else(|| GENESIS_PREV_HASH.to_string());

        let entry_hash = compute_entry_hash(&prev_hash, event_type, &ctx.actor_id, payload_json)?;
        let id = Uuid::now_v7();
        let row = sqlx::query(
            "INSERT INTO audit_ledger (id, org_id, project_id, event_type, actor_id, payload_json, prev_hash, entry_hash) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             RETURNING seq, id, org_id, project_id, event_type, actor_id, payload_json, prev_hash, entry_hash, created_at",
        )
        .bind(id)
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(event_type)
        .bind(&ctx.actor_id)
        .bind(payload_json)
        .bind(&prev_hash)
        .bind(&entry_hash)
        .fetch_one(&mut **tx)
        .await?;

        Ok(map_audit_row(&row))
    }

    /// Convenience helper to append a single hash-chained audit event in its own tenant tx.
    /// For events that must commit alongside a data change, use [`Self::append_audit_tx`].
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn append_audit_event(
        &self,
        ctx: &TenantContext,
        project_id: Option<Uuid>,
        event_type: &str,
        payload_json: &Value,
    ) -> Result<AuditLedgerEntry, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let entry =
            Self::append_audit_tx(&mut tx, ctx, project_id, event_type, payload_json).await?;
        tx.commit().await?;
        Ok(entry)
    }

    /// Read the earliest visible entries in sequence order. The limit is clamped to 1–500.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_audit_ledger(
        &self,
        ctx: &TenantContext,
        limit: i64,
    ) -> Result<Vec<AuditLedgerEntry>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let capped = limit.clamp(1, 500);
        let rows = sqlx::query(
            "SELECT seq, id, org_id, project_id, event_type, actor_id, payload_json, prev_hash, entry_hash, created_at \
             FROM audit_ledger ORDER BY seq ASC LIMIT $1",
        )
        .bind(capped)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_audit_row).collect())
    }

    /// Load the complete visible chain in sequence order and release the transaction before verification.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn verify_audit_ledger(
        &self,
        ctx: &TenantContext,
    ) -> Result<ChainVerificationReport, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT seq, event_type, actor_id, payload_json, prev_hash, entry_hash \
             FROM audit_ledger ORDER BY seq ASC",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let refs: Vec<ChainEntryRef> = rows
            .iter()
            .map(|r| ChainEntryRef {
                seq: r.get("seq"),
                event_type: r.get("event_type"),
                actor_id: r.get("actor_id"),
                payload_json: r.get("payload_json"),
                prev_hash: r.get("prev_hash"),
                entry_hash: r.get("entry_hash"),
            })
            .collect();
        Ok(verify_ledger_chain(&refs)?)
    }
}

fn map_audit_row(r: &sqlx::postgres::PgRow) -> AuditLedgerEntry {
    AuditLedgerEntry {
        seq: r.get("seq"),
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        event_type: r.get("event_type"),
        actor_id: r.get("actor_id"),
        payload_json: r.get("payload_json"),
        prev_hash: r.get("prev_hash"),
        entry_hash: r.get("entry_hash"),
        created_at: r.get("created_at"),
    }
}
