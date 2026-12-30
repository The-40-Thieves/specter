//! Additional HTTPS-allowlisted external connectors: **Jira**, **GitLab**, and **Slack**.
//! Every client enforces strict HTTPS host allowlists and explicit connect/request timeouts.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::{ConnectorError, build_http};

fn check_https_host(raw: &str, allowed_suffixes: &[&str]) -> Result<Url, ConnectorError> {
    let parsed = Url::parse(raw)?;
    let host = parsed.host_str().unwrap_or_default();
    let ok = parsed.scheme() == "https"
        && allowed_suffixes
            .iter()
            .any(|s| host == *s || host.ends_with(&format!(".{s}")));
    if !ok {
        return Err(ConnectorError::HostNotAllowed(host.to_string()));
    }
    Ok(parsed)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JiraIssueCreated {
    pub id: String,
    pub key: String,
    pub self_url: String,
}

#[derive(Clone)]
pub struct JiraClient {
    base_url: String,
    email: String,
    token: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for JiraClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JiraClient")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl JiraClient {
    pub fn from_env() -> Option<Self> {
        let base_url = std::env::var("JIRA_BASE_URL")
            .ok()
            .filter(|s| !s.is_empty())?;
        let email = std::env::var("JIRA_EMAIL").ok().filter(|s| !s.is_empty())?;
        let token = std::env::var("JIRA_API_TOKEN")
            .ok()
            .filter(|s| !s.is_empty())?;
        Some(Self {
            base_url,
            email,
            token,
            http: build_http().ok()?,
        })
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_issue(
        &self,
        project_key: &str,
        summary: &str,
        description: &str,
    ) -> Result<JiraIssueCreated, ConnectorError> {
        let url = check_https_host(
            &format!("{}/rest/api/3/issue", self.base_url.trim_end_matches('/')),
            &["atlassian.net", "api.atlassian.com"],
        )?;
        let resp = self
            .http
            .post(url)
            .basic_auth(&self.email, Some(&self.token))
            .json(&json!({
                "fields": {
                    "project": { "key": project_key },
                    "summary": summary,
                    "description": { "type": "doc", "version": 1, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": description }] }] },
                    "issuetype": { "name": "Task" }
                }
            }))
            .send()
            .await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(ConnectorError::Upstream {
                provider: "jira".into(),
                status: status.as_u16(),
                body: body.to_string(),
            });
        }
        Ok(JiraIssueCreated {
            id: body
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            key: body
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            self_url: body
                .get("self")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitLabProjectSummary {
    pub id: u64,
    pub path_with_namespace: String,
    pub web_url: String,
}

#[derive(Clone)]
pub struct GitLabClient {
    token: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for GitLabClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitLabClient").finish()
    }
}

impl GitLabClient {
    pub fn from_env() -> Option<Self> {
        let token = std::env::var("GITLAB_TOKEN")
            .ok()
            .filter(|s| !s.is_empty())?;
        Some(Self {
            token,
            http: build_http().ok()?,
        })
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_project(
        &self,
        project_id_or_encoded: &str,
    ) -> Result<GitLabProjectSummary, ConnectorError> {
        let url = check_https_host(
            &format!("https://gitlab.com/api/v4/projects/{project_id_or_encoded}"),
            &["gitlab.com"],
        )?;
        let resp = self
            .http
            .get(url)
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ConnectorError::Upstream {
                provider: "gitlab".into(),
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        Ok(resp.json().await?)
    }
}

#[derive(Clone)]
pub struct SlackClient {
    token: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for SlackClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlackClient").finish()
    }
}

impl SlackClient {
    pub fn from_env() -> Option<Self> {
        let token = std::env::var("SLACK_BOT_TOKEN")
            .ok()
            .filter(|s| !s.is_empty())?;
        Some(Self {
            token,
            http: build_http().ok()?,
        })
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn post_message(&self, channel: &str, text: &str) -> Result<Value, ConnectorError> {
        let url = check_https_host("https://slack.com/api/chat.postMessage", &["slack.com"])?;
        let resp = self
            .http
            .post(url)
            .bearer_auth(&self.token)
            .json(&json!({ "channel": channel, "text": text }))
            .send()
            .await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(ConnectorError::Upstream {
                provider: "slack".into(),
                status: status.as_u16(),
                body: body.to_string(),
            });
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_atlassian_gitlab_slack_and_blocks_others() {
        assert!(
            check_https_host(
                "https://myorg.atlassian.net/rest/api/3/issue",
                &["atlassian.net"]
            )
            .is_ok()
        );
        assert!(check_https_host("https://gitlab.com/api/v4/projects/1", &["gitlab.com"]).is_ok());
        assert!(check_https_host("https://evil.example.com/hook", &["slack.com"]).is_err());
        assert!(check_https_host("http://gitlab.com/api/v4/projects/1", &["gitlab.com"]).is_err());
    }
}
