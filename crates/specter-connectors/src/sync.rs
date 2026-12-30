//! Unified env-or-dry-run sync helpers shared across `specter-server` REST routes
//! and `specter-mcp` tools to eliminate duplicated provider dispatch logic.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{ConnectorError, GitHubClient, GitLabClient, JiraClient, LinearClient, SlackClient};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub provider: String,
    pub external_id: String,
    pub external_url: String,
    pub status: String, // synced | dry_run
}

fn short_nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{nanos:06x}").chars().take(6).collect()
}

#[tracing::instrument(level = "debug", skip_all)]
pub async fn sync_github_or_dry_run(
    owner: &str,
    repo: &str,
) -> Result<SyncOutcome, ConnectorError> {
    let (owner, repo) = (owner.trim(), repo.trim());
    match GitHubClient::from_env() {
        Some(client) => {
            let info = client.get_repo(owner, repo).await?;
            Ok(SyncOutcome {
                provider: "github".into(),
                external_id: info.full_name,
                external_url: info.html_url,
                status: "synced".into(),
            })
        }
        None => Ok(SyncOutcome {
            provider: "github".into(),
            external_id: format!("{owner}/{repo}"),
            external_url: format!("https://github.com/{owner}/{repo}"),
            status: "dry_run".into(),
        }),
    }
}

#[tracing::instrument(level = "debug", skip_all)]
pub async fn sync_linear_or_dry_run(
    team_id: &str,
    title: &str,
    description: &str,
) -> Result<SyncOutcome, ConnectorError> {
    let (team_id, title) = (team_id.trim(), title.trim());
    match LinearClient::from_env() {
        Some(client) => {
            let issue = client.create_issue(team_id, title, description).await?;
            Ok(SyncOutcome {
                provider: "linear".into(),
                external_id: issue.identifier,
                external_url: issue.url,
                status: "synced".into(),
            })
        }
        None => Ok(SyncOutcome {
            provider: "linear".into(),
            external_id: format!("DRYRUN-{}", short_nonce()),
            external_url: "https://linear.app".into(),
            status: "dry_run".into(),
        }),
    }
}

#[tracing::instrument(level = "debug", skip_all)]
pub async fn sync_jira_or_dry_run(
    project_key: &str,
    summary: &str,
    description: &str,
) -> Result<SyncOutcome, ConnectorError> {
    let (key, summary) = (project_key.trim(), summary.trim());
    match JiraClient::from_env() {
        Some(client) => {
            let issue = client.create_issue(key, summary, description).await?;
            Ok(SyncOutcome {
                provider: "jira".into(),
                external_id: issue.key,
                external_url: issue.self_url,
                status: "synced".into(),
            })
        }
        None => Ok(SyncOutcome {
            provider: "jira".into(),
            external_id: format!("{}-DRYRUN-{}", key.to_ascii_uppercase(), short_nonce()),
            external_url: "https://atlassian.net".into(),
            status: "dry_run".into(),
        }),
    }
}

#[tracing::instrument(level = "debug", skip_all)]
pub async fn sync_gitlab_or_dry_run(project_ref: &str) -> Result<SyncOutcome, ConnectorError> {
    let trimmed = project_ref.trim();
    let encoded = trimmed.replace('/', "%2F");
    match GitLabClient::from_env() {
        Some(client) => {
            let info = client.get_project(&encoded).await?;
            Ok(SyncOutcome {
                provider: "gitlab".into(),
                external_id: info.path_with_namespace,
                external_url: info.web_url,
                status: "synced".into(),
            })
        }
        None => Ok(SyncOutcome {
            provider: "gitlab".into(),
            external_id: trimmed.to_string(),
            external_url: format!("https://gitlab.com/{trimmed}"),
            status: "dry_run".into(),
        }),
    }
}

#[tracing::instrument(level = "debug", skip_all)]
pub async fn notify_slack_or_dry_run(
    channel: &str,
    text: &str,
) -> Result<SyncOutcome, ConnectorError> {
    let (channel, text) = (channel.trim(), text.trim());
    match SlackClient::from_env() {
        Some(client) => {
            let body: Value = client.post_message(channel, text).await?;
            Ok(SyncOutcome {
                provider: "slack".into(),
                external_id: body
                    .get("ts")
                    .and_then(Value::as_str)
                    .unwrap_or("sent")
                    .to_string(),
                external_url: format!("https://slack.com/app_redirect?channel={channel}"),
                status: "synced".into(),
            })
        }
        None => Ok(SyncOutcome {
            provider: "slack".into(),
            external_id: format!("slack-dryrun-{}", short_nonce()),
            external_url: "https://slack.com".into(),
            status: "dry_run".into(),
        }),
    }
}
