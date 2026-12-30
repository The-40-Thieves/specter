//! Tool parameter schemas and SEP-1865 MCP App `_meta` helpers for `specter-mcp`.

use crate::{UI_PIPELINE_GATE_URI, UI_SKILLS_EXPLORER_URI, UI_SPECTERSCORE_URI};
use rmcp::model::MetaObject;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ScanRepoParams {
    pub path: String,
    pub project_id: Option<String>,
    /// When true and the client declares `io.modelcontextprotocol/tasks`, execute asynchronously as a SEP-2663 task.
    #[serde(default)]
    pub async_task: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PolicyEvaluateParams {
    pub input_json: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlanDbMigrationParams {
    pub sql: String,
    pub source_dialect: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateProjectParams {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub journey_type: Option<String>,
    pub repo_url: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GenerateStageParams {
    pub project_id: String,
    pub stage: String,
    pub prompt: String,
    pub upstream_artifact_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ApproveGateParams {
    pub artifact_id: String,
    pub selected_option_id: Option<String>,
    pub rationale: Option<String>,
    pub decision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProjectIdParams {
    pub project_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VerifyEnvelopeParams {
    pub envelope_json: Value,
    pub expected_pubkey_hex: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecordCommitProvenanceParams {
    pub project_id: String,
    pub artifact_id: Option<String>,
    pub story_id: String,
    pub agent_name: String,
    pub external_session_id: String,
    pub repo_ref: String,
    pub commit_sha: String,
    pub pr_url: Option<String>,
    pub files_touched: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncGitHubParams {
    pub project_id: String,
    pub owner: String,
    pub repo: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncLinearParams {
    pub project_id: String,
    pub team_id: String,
    pub title: String,
    pub description: Option<String>,
    pub artifact_id: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct OpenGatePaneParams {
    /// Optional artifact UUID to pre-load in the gate view.
    pub artifact_id: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct OpenScorePaneParams {
    /// Optional repository path to scan immediately.
    pub path: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct OpenSkillsPaneParams {
    /// Optional `skill://` URI to pre-select and read immediately.
    pub uri: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadSkillParams {
    /// `skill://` URI of the skill file to read (e.g. `skill://specter-delivery/SKILL.md`).
    pub uri: String,
}

/// Resource-level `_meta.ui` disabling the default iframe border on MCP App views.
#[must_use]
pub fn app_resource_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert("ui".into(), json!({ "prefersBorder": false }));
    meta
}

/// Inline `_meta.ui` pointing at `ui://specter/skills-explorer.html`.
#[must_use]
pub fn skills_inline_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert(
        "ui".into(),
        json!({ "resourceUri": UI_SKILLS_EXPLORER_URI }),
    );
    meta
}

/// Entrypoint `_meta` exposing Specter Skills Explorer in Antigravity's side pane and sidebar.
#[must_use]
pub fn skills_pane_meta() -> MetaObject {
    let mut meta = skills_inline_meta();
    meta.insert(
        "com.google.antigravity/ui".into(),
        json!({
            "entrypoints": [
                { "type": "aux_pane", "title": "Specter Skills" },
                { "type": "global", "title": "Specter Skills" }
            ]
        }),
    );
    meta
}

/// Inline `_meta.ui` pointing at `ui://specter/pipeline-gate.html`.
#[must_use]
pub fn gate_inline_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert("ui".into(), json!({ "resourceUri": UI_PIPELINE_GATE_URI }));
    meta
}

/// Inline `_meta.ui` pointing at `ui://specter/specterscore.html`.
#[must_use]
pub fn score_inline_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert("ui".into(), json!({ "resourceUri": UI_SPECTERSCORE_URI }));
    meta
}

/// Entrypoint `_meta` exposing Specter Pipeline Gate in Antigravity's side pane and sidebar.
#[must_use]
pub fn gate_pane_meta() -> MetaObject {
    let mut meta = gate_inline_meta();
    meta.insert(
        "com.google.antigravity/ui".into(),
        json!({
            "entrypoints": [
                { "type": "aux_pane", "title": "Specter Gate" },
                { "type": "global", "title": "Specter Gate" }
            ]
        }),
    );
    meta
}

/// Entrypoint `_meta` exposing SpecterScore Explorer in Antigravity's side pane.
#[must_use]
pub fn score_pane_meta() -> MetaObject {
    let mut meta = score_inline_meta();
    meta.insert(
        "com.google.antigravity/ui".into(),
        json!({
            "entrypoints": [
                { "type": "aux_pane", "title": "SpecterScore" }
            ]
        }),
    );
    meta
}
