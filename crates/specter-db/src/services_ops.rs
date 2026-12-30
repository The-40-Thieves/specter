//! Repository operations for Teams, Services Hub, Cloud Blueprint sessions,
//! and Shipping Pipelines.

use crate::{DbError, SpecterDb};
use serde_json::Value;
use specter_core::{InfraBlueprintSession, ServiceRecord, ShippingPipeline, Team, TenantContext};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct NewService<'a> {
    pub team_id: Option<Uuid>,
    pub slug: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub repo_urls: &'a Value,
    pub tech_spec_json: &'a Value,
    pub business_profile_json: &'a Value,
    pub cloud_provider: &'a str,
    pub monthly_cost_usd: f64,
}

impl SpecterDb {
    /// Upsert by tenant and slug so a rename or description change preserves the team ID.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_team(
        &self,
        ctx: &TenantContext,
        slug: &str,
        name: &str,
        description: &str,
    ) -> Result<Team, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO teams (org_id, slug, name, description) VALUES ($1,$2,$3,$4) \
             ON CONFLICT (org_id, slug) DO UPDATE SET name = EXCLUDED.name, description = EXCLUDED.description \
             RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(slug)
        .bind(name)
        .bind(description)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_team(&row))
    }

    /// Return tenant teams in reverse creation order.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_teams(&self, ctx: &TenantContext) -> Result<Vec<Team>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query("SELECT * FROM teams ORDER BY created_at DESC")
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_team).collect())
    }

    /// Upsert the service by tenant and slug. Repeated submissions refresh catalog and cost data
    /// while retaining the original team assignment, technical spec and business profile.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_service(
        &self,
        ctx: &TenantContext,
        input: &NewService<'_>,
    ) -> Result<ServiceRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO services (org_id, team_id, slug, name, description, repo_urls, tech_spec_json, business_profile_json, cloud_provider, monthly_cost_usd) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::float8::numeric) \
             ON CONFLICT (org_id, slug) DO UPDATE SET \
               name = EXCLUDED.name, description = EXCLUDED.description, repo_urls = EXCLUDED.repo_urls, \
               cloud_provider = EXCLUDED.cloud_provider, monthly_cost_usd = EXCLUDED.monthly_cost_usd \
             RETURNING id, org_id, team_id, slug, name, description, repo_urls, tech_spec_json, business_profile_json, cloud_provider, monthly_cost_usd::float8 AS monthly_cost_usd, created_at",
        )
        .bind(ctx.org_id)
        .bind(input.team_id)
        .bind(input.slug)
        .bind(input.name)
        .bind(input.description)
        .bind(input.repo_urls)
        .bind(input.tech_spec_json)
        .bind(input.business_profile_json)
        .bind(input.cloud_provider)
        .bind(input.monthly_cost_usd)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_service(&row))
    }

    /// List services newest first, converting stored monthly costs to floating-point values for the API.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_services(&self, ctx: &TenantContext) -> Result<Vec<ServiceRecord>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT id, org_id, team_id, slug, name, description, repo_urls, tech_spec_json, business_profile_json, cloud_provider, monthly_cost_usd::float8 AS monthly_cost_usd, created_at \
             FROM services ORDER BY created_at DESC",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_service).collect())
    }

    /// Read one visible service by ID, including its technical specification and business profile.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_service(
        &self,
        ctx: &TenantContext,
        service_id: Uuid,
    ) -> Result<ServiceRecord, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "SELECT id, org_id, team_id, slug, name, description, repo_urls, tech_spec_json, business_profile_json, cloud_provider, monthly_cost_usd::float8 AS monthly_cost_usd, created_at \
             FROM services WHERE id = $1",
        )
        .bind(service_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("service {service_id}")))?;
        tx.commit().await?;
        Ok(map_service(&row))
    }

    /// Store a proposed Terraform configuration and cost comparison without applying it.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_infra_blueprint(
        &self,
        ctx: &TenantContext,
        service_id: Uuid,
        cloud_provider: &str,
        terraform_hcl: &str,
        cost_comparison_json: &Value,
    ) -> Result<InfraBlueprintSession, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO infra_blueprints (org_id, service_id, cloud_provider, terraform_hcl, cost_comparison_json) \
             VALUES ($1,$2,$3,$4,$5) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(service_id)
        .bind(cloud_provider)
        .bind(terraform_hcl)
        .bind(cost_comparison_json)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_infra_blueprint(&row))
    }

    /// Read a service's blueprint history with the most recently created proposal first.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_infra_blueprints(
        &self,
        ctx: &TenantContext,
        service_id: Uuid,
    ) -> Result<Vec<InfraBlueprintSession>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT * FROM infra_blueprints WHERE service_id = $1 ORDER BY created_at DESC",
        )
        .bind(service_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_infra_blueprint).collect())
    }

    /// Save a service pipeline definition with its preflight data and last reported status.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_shipping_pipeline(
        &self,
        ctx: &TenantContext,
        service_id: Uuid,
        name: &str,
        steps_json: &Value,
        preflight_json: &Value,
        last_status: &str,
    ) -> Result<ShippingPipeline, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query(
            "INSERT INTO shipping_pipelines (org_id, service_id, name, steps_json, preflight_json, last_status) \
             VALUES ($1,$2,$3,$4,$5,$6) RETURNING *",
        )
        .bind(ctx.org_id)
        .bind(service_id)
        .bind(name)
        .bind(steps_json)
        .bind(preflight_json)
        .bind(last_status)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(map_pipeline(&row))
    }

    /// List saved pipelines for one service, starting with the newest definition.
    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn list_shipping_pipelines(
        &self,
        ctx: &TenantContext,
        service_id: Uuid,
    ) -> Result<Vec<ShippingPipeline>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query(
            "SELECT * FROM shipping_pipelines WHERE service_id = $1 ORDER BY created_at DESC",
        )
        .bind(service_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows.iter().map(map_pipeline).collect())
    }
}

fn map_team(r: &PgRow) -> Team {
    Team {
        id: r.get("id"),
        org_id: r.get("org_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        description: r.get("description"),
        created_at: r.get("created_at"),
    }
}

fn map_service(r: &PgRow) -> ServiceRecord {
    ServiceRecord {
        id: r.get("id"),
        org_id: r.get("org_id"),
        team_id: r.get("team_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        description: r.get("description"),
        repo_urls: r.get("repo_urls"),
        tech_spec_json: r.get("tech_spec_json"),
        business_profile_json: r.get("business_profile_json"),
        cloud_provider: r.get("cloud_provider"),
        monthly_cost_usd: r.get("monthly_cost_usd"),
        created_at: r.get("created_at"),
    }
}

fn map_infra_blueprint(r: &PgRow) -> InfraBlueprintSession {
    InfraBlueprintSession {
        id: r.get("id"),
        org_id: r.get("org_id"),
        service_id: r.get("service_id"),
        cloud_provider: r.get("cloud_provider"),
        terraform_hcl: r.get("terraform_hcl"),
        cost_comparison_json: r.get("cost_comparison_json"),
        approval_status: r.get("approval_status"),
        created_at: r.get("created_at"),
    }
}

fn map_pipeline(r: &PgRow) -> ShippingPipeline {
    ShippingPipeline {
        id: r.get("id"),
        org_id: r.get("org_id"),
        service_id: r.get("service_id"),
        name: r.get("name"),
        steps_json: r.get("steps_json"),
        preflight_json: r.get("preflight_json"),
        last_status: r.get("last_status"),
        created_at: r.get("created_at"),
    }
}
