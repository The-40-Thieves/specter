//! Read-only GitHub reconciliation. Never interpret a webhook as a gate result.
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

#[derive(Debug, Serialize, Clone)]
pub enum Trigger {
    PullRequest,
    Review(u64),
    Check(u64),
}
#[derive(Debug, Serialize, Clone)]
pub struct Target {
    pub repository: String,
    pub repository_id: u64,
    pub branch: String,
    pub number: u64,
    pub head: String,
    /// Exact check name -> GitHub App ID (not installation ID).
    pub required: BTreeMap<String, u64>,
    pub trigger: Trigger,
}
#[derive(Debug, Serialize)]
pub struct Verified {
    review_decision: &'static str,
    approved_review_ids: Vec<u64>,
    successful_check_ids: BTreeMap<String, u64>,
}
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("invalid reconciliation target")]
    Invalid,
    #[error("GitHub read denied")]
    Denied,
    #[error("incomplete GitHub response")]
    Incomplete,
    #[error("GitHub evidence does not satisfy policy")]
    Blocked,
}
use Failure::*;

impl Target {
    pub fn validate(&self) -> Result<(), Failure> {
        let (owner, name) = self.repository.split_once('/').ok_or(Invalid)?;
        if [owner, name].iter().any(|s| {
            matches!(*s, "" | "." | "..")
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        }) || self.number == 0
            || self.repository_id == 0
            || self.branch.trim().is_empty()
            || self.head.len() != 40
            || !self.head.bytes().all(|b| b.is_ascii_hexdigit())
            || self.required.is_empty()
            || self
                .required
                .iter()
                .any(|(name, id)| name.trim().is_empty() || *id == 0)
        {
            return Err(Invalid);
        }
        Ok(())
    }
}

#[tracing::instrument(level = "debug", skip_all, fields(required_checks = target.required.len()), err)]
fn verify(target: &Target, checks: &Value, graph: &Value) -> Result<Verified, Failure> {
    target.validate()?;
    if graph.get("errors").is_some() {
        return Err(Incomplete);
    }
    let repo = &graph["data"]["repository"];
    let pr = &repo["pullRequest"];
    if repo["databaseId"] != target.repository_id
        || repo["nameWithOwner"] != target.repository
        || pr["number"] != target.number
        || pr["baseRefName"] != target.branch
        || pr["headRefOid"] != target.head
        || pr["state"] != "OPEN"
        || pr["isDraft"] != false
        || pr["reviewDecision"] != "APPROVED"
    {
        return Err(Blocked);
    }
    let reviews = &pr["latestReviews"];
    if reviews["pageInfo"]["hasNextPage"] != false {
        return Err(Incomplete);
    }
    let mut approved = Vec::new();
    for review in reviews["nodes"].as_array().ok_or(Incomplete)? {
        match review["state"].as_str() {
            Some("APPROVED")
                if review["authorCanPushToRepository"] == true
                    && review["commit"]["oid"] == target.head =>
            {
                let id = &review["databaseId"];
                approved.push(
                    id.as_u64()
                        .or_else(|| id.as_str()?.parse().ok())
                        .filter(|v| *v > 0)
                        .ok_or(Incomplete)?,
                );
            }
            Some("APPROVED" | "COMMENTED" | "DISMISSED") => (),
            _ => return Err(Blocked),
        }
    }
    if approved.is_empty()
        || matches!(target.trigger,Trigger::Review(id) if !approved.contains(&id))
    {
        return Err(Blocked);
    }
    let runs = checks["check_runs"].as_array().ok_or(Incomplete)?;
    if checks["total_count"] != runs.len() as u64 {
        tracing::warn!(received = runs.len(), "incomplete check run page");
        return Err(Incomplete);
    }
    let mut successful = BTreeMap::new();
    for run in runs {
        let name = run["name"].as_str().ok_or(Incomplete)?;
        let Some(app) = target.required.get(name) else {
            continue;
        };
        let id = run["id"].as_u64().filter(|v| *v > 0).ok_or(Incomplete)?;
        if run["app"]["id"] != *app
            || run["head_sha"] != target.head
            || run["status"] != "completed"
            || run["conclusion"] != "success"
            || successful.insert(name.to_owned(), id).is_some()
        {
            return Err(Blocked);
        }
    }
    if successful.len() != target.required.len()
        || matches!(target.trigger,Trigger::Check(id) if !successful.values().any(|v|*v==id))
    {
        return Err(Blocked);
    }
    tracing::debug!(
        reviews = approved.len(),
        checks = successful.len(),
        "head evidence matched"
    );
    Ok(Verified {
        review_decision: "APPROVED",
        approved_review_ids: approved,
        successful_check_ids: successful,
    })
}

const PR_QUERY: &str = r#"query Evidence($owner:String!, $name:String!, $number:Int!) {
 repository(owner:$owner,name:$name) { databaseId nameWithOwner pullRequest(number:$number) {
 number baseRefName headRefOid state isDraft reviewDecision latestReviews(first:100) {
 pageInfo { hasNextPage } nodes { databaseId:fullDatabaseId state authorCanPushToRepository commit { oid } }
 } } } }"#;

#[tracing::instrument(level = "debug", skip_all, err)]
async fn read(request: reqwest::RequestBuilder, token: &str) -> Result<Value, Failure> {
    let response = request
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| Incomplete)?;
    tracing::debug!(
        status = response.status().as_u16(),
        "GitHub evidence response"
    );
    match response.status().as_u16() {
        200 if !response.headers().contains_key("link") => {
            response.json().await.map_err(|_| Incomplete)
        }
        401 | 403 | 404 => Err(Denied),
        _ => Err(Incomplete),
    }
}

/// Fetch checks for the immutable SHA first; read current PR head and reviews last.
#[tracing::instrument(skip_all, fields(repo_id = target.repository_id, pr = target.number), err)]
pub async fn reconcile(target: &Target, token: &str) -> Result<Verified, Failure> {
    target.validate()?;
    if token.trim().is_empty() {
        return Err(Denied);
    }
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .user_agent("specter-reconciliation")
        .build()
        .map_err(|_| Incomplete)?;
    let url = format!(
        "https://api.github.com/repos/{}/commits/{}/check-runs?filter=latest&per_page=100",
        target.repository, target.head
    );
    let checks = read(http.get(url), token).await?;
    let (owner, name) = target.repository.split_once('/').ok_or(Invalid)?;
    let query =
        json!({"query":PR_QUERY,"variables":{"owner":owner,"name":name,"number":target.number}});
    let graph = read(
        http.post("https://api.github.com/graphql").json(&query),
        token,
    )
    .await?;
    verify(target, &checks, &graph)
}

#[cfg(test)]
mod tests;
