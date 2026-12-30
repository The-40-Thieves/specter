//! External connector configs and synced GitHub / Linear external links.

use crate::{DbError, SpecterDb};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specter_core::{ExternalLink, TenantContext};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectorConfigRow {
    pub id: Uuid,
    pub org_id: Uuid,
    pub provider: String,
    pub config_json: Value,
    pub secret_ref: Option<String>,
    pub enabled: bool,
    pub updated_at: DateTime<Utc>,
}

impl SpecterDb {
    /// Replace a provider's configuration, enabled flag and secret reference together.
    /// Passing no secret reference clears any previously stored reference.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn upsert_connector_config(
        &self,
        ctx: &TenantContext,
        provider: &str,
        config_json: &Value,
        secret_ref: Option<&str>,
        enabled: bool,
    ) -> Result<ConnectorConfigRow, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO connector_configs (org_id, provider, config_json, secret_ref, enabled, updated_at) \
             VALUES ($1, $2, $3, $4, $5, now()) \
             ON CONFLICT (org_id, provider) DO UPDATE \
             SET config_json = EXCLUDED.config_json, secret_ref = EXCLUDED.secret_ref, enabled = EXCLUDED.enabled, updated_at = now() \
             RETURNING id, org_id, provider, config_json, secret_ref, enabled, updated_at",
        )
        .bind(ctx.org_id)
        .bind(provider)
        .bind(config_json)
        .bind(secret_ref)
        .bind(enabled)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_connector_row(&row))
    }

    /// Read all configured providers alphabetically, including disabled integrations.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_connector_configs(
        &self,
        ctx: &TenantContext,
    ) -> Result<Vec<ConnectorConfigRow>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, provider, config_json, secret_ref, enabled, updated_at \
             FROM connector_configs ORDER BY provider ASC",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_connector_row).collect())
    }

    /// Refresh a link keyed by tenant, provider and external ID.
    /// On repeat syncs the original project stays attached while the artifact and remote metadata can change.
    #[allow(clippy::too_many_arguments)]
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn record_external_link(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        artifact_id: Option<Uuid>,
        provider: &str,
        external_id: &str,
        external_url: &str,
        sync_status: &str,
    ) -> Result<ExternalLink, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO external_links (org_id, project_id, artifact_id, provider, external_id, external_url, sync_status, last_synced_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
             ON CONFLICT (org_id, provider, external_id) DO UPDATE \
             SET artifact_id = EXCLUDED.artifact_id, external_url = EXCLUDED.external_url, sync_status = EXCLUDED.sync_status, last_synced_at = now() \
             RETURNING id, org_id, project_id, artifact_id, provider, external_id, external_url, sync_status, last_synced_at",
        )
        .bind(ctx.org_id)
        .bind(project_id)
        .bind(artifact_id)
        .bind(provider)
        .bind(external_id)
        .bind(external_url)
        .bind(sync_status)
        .fetch_one(&mut *tx)
        .await?;
        let link = map_external_link_row(&row);
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(project_id),
            &format!("connector.synced.{provider}"),
            &serde_json::json!({
                "external_id": link.external_id,
                "external_url": link.external_url,
                "sync_status": link.sync_status,
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(link)
    }

    /// Return up to 100 links for the project in descending order of last sync.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_external_links(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<ExternalLink>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, project_id, artifact_id, provider, external_id, external_url, sync_status, last_synced_at \
             FROM external_links WHERE project_id = $1 ORDER BY last_synced_at DESC LIMIT 100",
        )
        .bind(project_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_external_link_row).collect())
    }
}

fn map_connector_row(r: &sqlx::postgres::PgRow) -> ConnectorConfigRow {
    ConnectorConfigRow {
        id: r.get("id"),
        org_id: r.get("org_id"),
        provider: r.get("provider"),
        config_json: r.get("config_json"),
        secret_ref: r.get("secret_ref"),
        enabled: r.get("enabled"),
        updated_at: r.get("updated_at"),
    }
}

fn map_external_link_row(r: &sqlx::postgres::PgRow) -> ExternalLink {
    ExternalLink {
        id: r.get("id"),
        org_id: r.get("org_id"),
        project_id: r.get("project_id"),
        artifact_id: r.get("artifact_id"),
        provider: r.get("provider"),
        external_id: r.get("external_id"),
        external_url: r.get("external_url"),
        sync_status: r.get("sync_status"),
        last_synced_at: r.get("last_synced_at"),
    }
}
