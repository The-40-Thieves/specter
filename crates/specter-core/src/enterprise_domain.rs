//! Specter enterprise domain models: Teams, Work Orders, Semver App Context,
//! Services Hub, Cloud Blueprint, Shipping Pipelines, Roadmap, Knowledge Base,
//! Custom Policies/Stages/Templates, MCP Catalog, A2A Agents, Agent Runs,
//! Tenant Settings, and SpecterVeil Audit Records.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: Uuid,
    pub org_id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrder {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Option<Uuid>,
    pub code: String,
    pub epic: String,
    pub title: String,
    pub description: String,
    pub priority: String,
    pub status: String,
    pub depends_on: Value,
    pub execution_layer: i32,
    pub acceptance_criteria: Value,
    pub branch_name: Option<String>,
    pub pr_url: Option<String>,
    pub commit_sha: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppContextSnapshotRecord {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub semver: String,
    pub ref_code: String,
    pub canonical_sha256: String,
    pub snapshot_json: Value,
    pub forked_from_id: Option<Uuid>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionComment {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Uuid,
    pub section_key: String,
    pub kind: String,
    pub body: String,
    pub author_id: String,
    pub resolved: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceRecord {
    pub id: Uuid,
    pub org_id: Uuid,
    pub team_id: Option<Uuid>,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub repo_urls: Value,
    pub tech_spec_json: Value,
    pub business_profile_json: Value,
    pub cloud_provider: String,
    pub monthly_cost_usd: f64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InfraBlueprintSession {
    pub id: Uuid,
    pub org_id: Uuid,
    pub service_id: Uuid,
    pub cloud_provider: String,
    pub terraform_hcl: String,
    pub cost_comparison_json: Value,
    pub approval_status: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShippingPipeline {
    pub id: Uuid,
    pub org_id: Uuid,
    pub service_id: Uuid,
    pub name: String,
    pub steps_json: Value,
    pub preflight_json: Value,
    pub last_status: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Roadmap {
    pub id: Uuid,
    pub org_id: Uuid,
    pub team_id: Option<Uuid>,
    pub name: String,
    pub year: i32,
    pub description: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoadmapItem {
    pub id: Uuid,
    pub org_id: Uuid,
    pub roadmap_id: Uuid,
    pub title: String,
    pub quarter: String,
    pub status: String,
    pub epic_code: String,
    pub intent_stub: String,
    pub dependencies_json: Value,
    pub linked_project_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KbDocument {
    pub id: Uuid,
    pub org_id: Uuid,
    pub team_id: Option<Uuid>,
    pub title: String,
    pub source_type: String,
    pub source_ref: String,
    pub content_md: String,
    pub priority: String,
    pub stage_scope: String,
    pub folder: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomPolicy {
    pub id: Uuid,
    pub org_id: Uuid,
    pub team_id: Option<Uuid>,
    pub name: String,
    pub category: String,
    pub framework: String,
    pub stage_scope: String,
    pub rule_description: String,
    pub rego_source: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomStage {
    pub id: Uuid,
    pub org_id: Uuid,
    pub slug: String,
    pub name: String,
    pub position_after: String,
    pub journey_scope: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub required_sections: Value,
    pub hard_deps: Value,
    pub soft_deps: Value,
    pub context_budget: i32,
    pub requires_approval: bool,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomTemplate {
    pub id: Uuid,
    pub org_id: Uuid,
    pub slug: String,
    pub name: String,
    pub category: String,
    pub source_stack: String,
    pub target_stack: String,
    pub config_json: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpCatalogEntry {
    pub id: Uuid,
    pub org_id: Uuid,
    pub slug: String,
    pub name: String,
    pub transport: String,
    pub endpoint_or_cmd: String,
    pub auth_mode: String,
    pub skill_group: String,
    pub capabilities_json: Value,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A2aAgent {
    pub id: Uuid,
    pub org_id: Uuid,
    pub slug: String,
    pub name: String,
    pub agent_card_url: String,
    pub protocol_version: String,
    pub allowed_stages: Value,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRunRecord {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Option<Uuid>,
    pub work_order_id: Option<Uuid>,
    pub runner: String,
    pub mode: String,
    pub status: String,
    pub branch_name: Option<String>,
    pub pr_url: Option<String>,
    pub input_json: Value,
    pub output_json: Value,
    pub duration_ms: i32,
    pub error_text: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantSettings {
    pub org_id: Uuid,
    pub default_model_tier: String,
    pub allow_unapproved_access: bool,
    pub feature_flags_json: Value,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VeilAuditRecord {
    pub seq: i64,
    pub id: Uuid,
    pub org_id: Uuid,
    pub surface: String,
    pub action: String,
    pub input_sha256: String,
    pub output_sha256: String,
    pub counts_json: Value,
    pub created_at: DateTime<Utc>,
}
