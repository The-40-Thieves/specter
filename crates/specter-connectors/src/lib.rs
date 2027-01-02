//! GitHub and Linear connectors with explicit outbound host allowlisting,
//! timeouts, constant-time HMAC-SHA256 webhook verification, and 35+ enterprise connector catalog metadata.

pub mod catalog;
pub mod extra_clients;
pub mod github;
pub mod sync;

pub use catalog::{ConnectorCatalogItem, connector_catalog};
pub use extra_clients::{
    GitLabClient, GitLabProjectSummary, JiraClient, JiraIssueCreated, SlackClient,
};
pub use sync::{
    SyncOutcome, notify_slack_or_dry_run, sync_github_or_dry_run, sync_gitlab_or_dry_run,
    sync_jira_or_dry_run, sync_linear_or_dry_run,
};

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use std::time::Duration;
use url::Url;

type HmacSha256 = Hmac<Sha256>;

const ALLOWED_HOSTS: &[&str] = &["api.github.com", "api.linear.app"];

#[derive(Debug, thiserror::Error)]
pub enum ConnectorError {
    #[error("outbound host '{0}' is not in the Specter connector allowlist")]
    HostNotAllowed(String),
    #[error("invalid URL: {0}")]
    InvalidUrl(#[from] url::ParseError),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("upstream API error ({provider} {status}): {body}")]
    Upstream {
        provider: String,
        status: u16,
        body: String,
    },
    #[error("invalid webhook secret")]
    InvalidSecret,
}

fn ensure_allowlisted(raw_url: &str) -> Result<Url, ConnectorError> {
    let parsed = Url::parse(raw_url)?;
    let host = parsed.host_str().unwrap_or_default();
    if parsed.scheme() != "https" || !ALLOWED_HOSTS.contains(&host) {
        return Err(ConnectorError::HostNotAllowed(host.to_string()));
    }
    Ok(parsed)
}

/// Constant-time HMAC-SHA256 webhook verifier (handles GitHub `sha256=<hex>` and raw hex).
#[must_use]
pub fn verify_hmac_sha256(secret: &str, body: &[u8], signature_header: &str) -> bool {
    if secret.trim().is_empty() {
        return false;
    }
    let hex_sig = signature_header
        .trim()
        .strip_prefix("sha256=")
        .unwrap_or(signature_header.trim());
    let Ok(expected) = hex::decode(hex_sig) else {
        return false;
    };
    let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

pub(crate) fn build_http() -> Result<reqwest::Client, ConnectorError> {
    Ok(reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent("specter-platform/0.1.0")
        .build()?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubRepoSummary {
    pub full_name: String,
    pub default_branch: String,
    pub description: Option<String>,
    pub private: bool,
    pub html_url: String,
}

#[derive(Clone)]
pub struct GitHubClient {
    token: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for GitHubClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubClient").finish()
    }
}

impl GitHubClient {
    pub fn new(token: impl Into<String>) -> Result<Self, ConnectorError> {
        Ok(Self {
            token: token.into(),
            http: build_http()?,
        })
    }

    pub fn from_env() -> Option<Self> {
        let token = std::env::var("GITHUB_TOKEN")
            .ok()
            .filter(|s| !s.is_empty())?;
        Self::new(token).ok()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn get_repo(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<GitHubRepoSummary, ConnectorError> {
        let url = ensure_allowlisted(&format!("https://api.github.com/repos/{owner}/{repo}"))?;
        let resp = self
            .http
            .get(url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ConnectorError::Upstream {
                provider: "github".into(),
                status: status.as_u16(),
                body,
            });
        }
        Ok(resp.json().await?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinearIssueCreated {
    pub id: String,
    pub identifier: String,
    pub url: String,
}

#[derive(Clone)]
pub struct LinearClient {
    api_key: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for LinearClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinearClient").finish()
    }
}

impl LinearClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ConnectorError> {
        Ok(Self {
            api_key: api_key.into(),
            http: build_http()?,
        })
    }

    pub fn from_env() -> Option<Self> {
        let key = std::env::var("LINEAR_API_KEY")
            .ok()
            .filter(|s| !s.is_empty())?;
        Self::new(key).ok()
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub async fn create_issue(
        &self,
        team_id: &str,
        title: &str,
        description: &str,
    ) -> Result<LinearIssueCreated, ConnectorError> {
        let url = ensure_allowlisted("https://api.linear.app/graphql")?;
        let query = r#"
            mutation CreateIssue($teamId: String!, $title: String!, $description: String!) {
              issueCreate(input: { teamId: $teamId, title: $title, description: $description }) {
                success
                issue { id identifier url }
              }
            }
        "#;
        let resp = self
            .http
            .post(url)
            .header("Authorization", &self.api_key)
            .json(&json!({
                "query": query,
                "variables": { "teamId": team_id, "title": title, "description": description }
            }))
            .send()
            .await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(ConnectorError::Upstream {
                provider: "linear".into(),
                status: status.as_u16(),
                body: body.to_string(),
            });
        }
        let issue =
            body.pointer("/data/issueCreate/issue")
                .ok_or_else(|| ConnectorError::Upstream {
                    provider: "linear".into(),
                    status: status.as_u16(),
                    body: body.to_string(),
                })?;
        serde_json::from_value(issue.clone()).map_err(|e| ConnectorError::Upstream {
            provider: "linear".into(),
            status: status.as_u16(),
            body: e.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_blocks_arbitrary_hosts() {
        assert!(ensure_allowlisted("https://api.github.com/repos/a/b").is_ok());
        assert!(ensure_allowlisted("https://evil.example.com/steal").is_err());
        assert!(ensure_allowlisted("http://api.github.com/insecure").is_err());
    }

    #[test]
    fn hmac_verifier_accepts_valid_and_rejects_bad() {
        let mut key_bytes = [0u8; 32];
        getrandom::fill(&mut key_bytes).expect("csprng key generation");
        let mut secret = hex::encode(key_bytes);
        let payload = br#"{"action":"opened"}"#;
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(payload);
        let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
        assert!(verify_hmac_sha256(&secret, payload, &sig));
        assert!(!verify_hmac_sha256(&secret, payload, "sha256=deadbeef"));
        // Removing the configured secret must fail closed, even for a valid
        // empty-key MAC (empty message test vector).
        secret.clear();
        let empty_mac = "b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad";
        assert!(!verify_hmac_sha256(&secret, b"", empty_mac));
    }
}
