//! Parameter schemas for the 10 Specter enterprise MCP tools.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct CodeGraphParams {
    pub path: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct DiscoverToolsParams {}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct RunSecurityToolsParams {
    pub path: Option<String>,
    pub tools: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReviewBoardParams {
    pub stage: String,
    pub artifact_json: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VeilScanParams {
    pub text: String,
    pub mode: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorkOrderToolParams {
    pub action: String, // list | create | prepare_commit
    pub project_id: Option<String>,
    pub code: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RunCodingAgentParams {
    pub runner: String, // claude | codex | grok | hermes | mock
    pub story_code: String,
    pub prompt: String,
    pub repo_path: Option<String>,
    pub execute: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServiceHubParams {
    pub action: String, // list | create
    pub slug: Option<String>,
    pub name: Option<String>,
    pub cloud_provider: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct TemplatesFrameworksParams {
    pub category: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RoadmapToolParams {
    pub action: String, // list | create
    pub name: Option<String>,
    pub year: Option<i32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncConnectorParams {
    pub provider: String, // jira | gitlab | slack
    pub project_id: Option<String>,
    pub target: String, // Jira project_key | GitLab group/repo | Slack channel
    pub title: Option<String>,
    pub body: Option<String>,
}
