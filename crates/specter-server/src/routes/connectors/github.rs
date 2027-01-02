use crate::AppState;
use axum::http::{HeaderMap, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use specter_connectors::github::{self, Failure, Target, Trigger};
use specter_core::{Role, TenantContext};
use std::{
    collections::BTreeMap,
    env,
    fs::OpenOptions,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const BAD: StatusCode = StatusCode::BAD_REQUEST;
const DENIED: StatusCode = StatusCode::FORBIDDEN;
const CONFLICT: StatusCode = StatusCode::CONFLICT;
const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    org_id: Uuid,
    project_id: Uuid,
    repository: String,
    repository_id: u64,
    required_checks: BTreeMap<String, u64>,
}

#[tracing::instrument(level = "debug", skip_all, err)]
fn event(
    b: &Binding,
    kind: &str,
    v: &Value,
    now: DateTime<Utc>,
) -> Result<(Target, DateTime<Utc>), StatusCode> {
    if b.org_id.is_nil()
        || b.project_id.is_nil()
        || v["repository"]["full_name"] != b.repository
        || v["repository"]["id"] != b.repository_id
    {
        return Err(DENIED);
    }
    let pr = &v["pull_request"];
    let review = &v["review"];
    let run = &v["check_run"];
    let id = |value: &Value| value.as_u64().filter(|n| *n > 0).ok_or(BAD);
    let (pr, trigger, timestamp) = match (kind, v["action"].as_str()) {
        ("pull_request", Some("opened" | "reopened" | "synchronize" | "ready_for_review"))
            if v.get("review").is_none()
                && v["number"] == pr["number"]
                && (v["action"] != "synchronize" || v["after"] == pr["head"]["sha"]) =>
        {
            (pr, Trigger::PullRequest, &pr["updated_at"])
        }
        ("pull_request_review", Some("submitted")) if review["commit_id"] == pr["head"]["sha"] => (
            pr,
            Trigger::Review(id(&review["id"])?),
            &review["submitted_at"],
        ),
        ("check_run", Some("completed")) => {
            let [linked] = run["pull_requests"].as_array().ok_or(BAD)?.as_slice() else {
                return Err(BAD);
            };
            let app = b
                .required_checks
                .get(run["name"].as_str().ok_or(BAD)?)
                .ok_or(DENIED)?;
            if run["app"]["id"] != *app
                || linked["head"]["sha"] != run["head_sha"]
                || linked["base"]["repo"]["id"] != b.repository_id
            {
                return Err(DENIED);
            }
            (
                linked,
                Trigger::Check(id(&run["id"])?),
                &run["completed_at"],
            )
        }
        _ => return Err(BAD),
    };
    let at = timestamp
        .as_str()
        .ok_or(BAD)?
        .parse::<DateTime<Utc>>()
        .map_err(|_| BAD)?;
    if at > now || now - at > Duration::minutes(10) {
        tracing::warn!(
            age_secs = (now - at).num_seconds(),
            "webhook outside freshness window"
        );
        return Err(CONFLICT);
    }
    let target = Target {
        repository: b.repository.clone(),
        repository_id: b.repository_id,
        branch: pr["base"]["ref"].as_str().ok_or(BAD)?.into(),
        number: id(&pr["number"])?,
        head: pr["head"]["sha"].as_str().ok_or(BAD)?.into(),
        required: b.required_checks.clone(),
        trigger,
    };
    target.validate().map_err(|_| BAD)?;
    Ok((target, at))
}

#[derive(Clone, Serialize)]
struct Receipt {
    org_id: Uuid,
    project_id: Uuid,
    target: Target,
    at: DateTime<Utc>,
    delivery: Uuid,
    digest: String,
}
impl Receipt {
    fn new(b: &Binding, target: Target, at: DateTime<Utc>, delivery: Uuid, body: &[u8]) -> Self {
        Self {
            org_id: b.org_id,
            project_id: b.project_id,
            target,
            at,
            delivery,
            digest: hex::encode(Sha256::digest(body)),
        }
    }
}

#[derive(Deserialize)]
struct Record {
    at: DateTime<Utc>,
    delivery: Uuid,
    digest: String,
    target: Subject,
    evidence: Option<Value>,
}
#[derive(Deserialize)]
struct Subject {
    number: u64,
}

// One append-only ledger per binding. Reserve before GitHub I/O; never hold a file
// lock across network calls. A newer receipt invalidates an in-flight response.
#[tracing::instrument(level = "debug", skip_all, fields(delivery = %r.delivery), err)]
fn journal(dir: &Path, r: &Receipt, evidence: Option<Value>) -> Result<(), StatusCode> {
    if !dir.is_absolute()
        || dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(UNAVAILABLE);
    }
    let path = dir.join(format!(
        "github-{}-{}-{}.jsonl",
        r.org_id, r.project_id, r.target.repository_id
    ));
    if path.is_symlink() {
        return Err(UNAVAILABLE);
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    file.try_lock().map_err(|_| UNAVAILABLE)?;
    let mut latest = None;
    let mut reader = BufReader::new(&file);
    let mut line = String::new();
    while reader.read_line(&mut line).map_err(|_| UNAVAILABLE)? != 0 {
        if !line.ends_with('\n') {
            return Err(UNAVAILABLE);
        }
        let row: Record = serde_json::from_str(&line).map_err(|_| UNAVAILABLE)?;
        if evidence.is_none() && (row.delivery == r.delivery || row.digest == r.digest) {
            tracing::warn!("duplicate GitHub delivery");
            return Err(CONFLICT);
        }
        if row.target.number == r.target.number {
            latest = Some(row)
        }
        line.clear();
    }
    if evidence.is_some() {
        let pending = latest.ok_or(CONFLICT)?;
        if pending.delivery != r.delivery
            || pending.digest != r.digest
            || pending.at != r.at
            || pending.evidence.is_some()
        {
            tracing::warn!("receipt superseded during reconciliation");
            return Err(CONFLICT);
        }
    } else if latest.is_some_and(|row| row.at >= r.at) {
        tracing::warn!("out-of-order GitHub event");
        return Err(CONFLICT);
    }
    let mut record = serde_json::to_value(r).map_err(|_| UNAVAILABLE)?;
    record["recorded_at"] = json!(Utc::now());
    record["status"] = json!(if evidence.is_some() {
        "verified"
    } else {
        "received"
    });
    record["evidence"] = evidence.unwrap_or(Value::Null);
    writeln!(file, "{record}")
        .and_then(|()| file.sync_all())
        .map_err(|_| UNAVAILABLE)?;
    // The first reservation must survive loss of the directory entry, too.
    #[cfg(unix)]
    std::fs::File::open(dir)
        .and_then(|parent| parent.sync_all())
        .map_err(|_| UNAVAILABLE)?;
    Ok(())
}

async fn persist(dir: &Path, r: &Receipt, evidence: Option<Value>) -> Result<(), StatusCode> {
    let (dir, r) = (dir.to_owned(), r.clone());
    let parent = tracing::Span::current();
    tokio::task::spawn_blocking(move || parent.in_scope(|| journal(&dir, &r, evidence)))
        .await
        .map_err(|_| UNAVAILABLE)?
}

// Deserialize only the supported envelope, rejecting duplicate routing fields.
#[derive(Deserialize, Serialize)]
struct Webhook {
    action: String,
    repository: Repository,
    number: Option<u64>,
    after: Option<String>,
    pull_request: Option<serde_json::Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<serde_json::Map<String, Value>>,
    check_run: Option<serde_json::Map<String, Value>>,
}

#[derive(Deserialize, Serialize)]
struct Repository {
    id: u64,
    full_name: String,
}

fn decode_event(body: &[u8]) -> Result<Value, StatusCode> {
    if body.is_empty() || body.len() > 2 * 1024 * 1024 {
        return Err(BAD);
    }
    // The signature covers the original bytes. Reject duplicate keys at every
    // depth and unsafe numeric IDs before decoding the validated projection.
    let plain = specter_jcs::parse_plain_within(body, 32).map_err(|_| BAD)?;
    let canonical = specter_jcs::canonicalize(&plain).map_err(|_| BAD)?;
    let payload: Webhook = serde_json::from_str(&canonical).map_err(|_| BAD)?;
    serde_json::to_value(payload).map_err(|_| BAD)
}

#[tracing::instrument(skip_all, err)]
pub(super) async fn receive(
    state: &AppState,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), StatusCode> {
    let header = |key: &'static str| {
        let mut values = headers.get_all(key).iter();
        let value = values.next().and_then(|v| v.to_str().ok()).ok_or(BAD)?;
        if values.next().is_some() {
            return Err(BAD);
        }
        Ok(value)
    };
    let delivery = header("x-github-delivery")?
        .parse::<Uuid>()
        .map_err(|_| BAD)?;
    if delivery.is_nil() {
        return Err(BAD);
    }
    let config = |key| {
        env::var(key)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or(UNAVAILABLE)
    };
    let binding: Binding =
        serde_json::from_str(&config("SPECTER_GITHUB_BINDING")?).map_err(|_| UNAVAILABLE)?;
    let token = config("GITHUB_TOKEN")?;
    let dir = PathBuf::from(config("SPECTER_GITHUB_EVIDENCE_DIR")?);
    let data = decode_event(body)?;
    let (target, at) = event(&binding, header("x-github-event")?, &data, Utc::now())?;
    // GitHub cannot supply Specter credentials. Only the operator's fixed mapping
    // grants this authenticated webhook read access to one project.
    let ctx = TenantContext {
        org_id: binding.org_id,
        actor_id: "github-webhook".into(),
        actor_role: Role::Viewer,
    };
    let project = state
        .db
        .get_project(&ctx, binding.project_id)
        .await
        .map_err(|_| DENIED)?;
    let url = format!("https://github.com/{}", binding.repository);
    if project.org_id != binding.org_id
        || project.id != binding.project_id
        || project.default_branch != target.branch
        || !project
            .repo_url
            .as_deref()
            .is_some_and(|v| v == url || v.strip_suffix(".git") == Some(url.as_str()))
    {
        return Err(DENIED);
    }
    let r = Receipt::new(&binding, target, at, delivery, body);
    persist(&dir, &r, None).await?;
    tracing::debug!(%delivery, project_id = %binding.project_id, "reserved GitHub receipt");
    let verified = github::reconcile(&r.target, &token)
        .await
        .map_err(|e| match e {
            Failure::Denied => DENIED,
            Failure::Invalid => BAD,
            Failure::Blocked => CONFLICT,
            Failure::Incomplete => StatusCode::BAD_GATEWAY,
        })?;
    persist(&dir, &r, Some(json!(verified))).await?;
    tracing::info!(%delivery, pr = r.target.number, head = %r.target.head, "GitHub verification persisted");
    Ok(())
}

#[cfg(test)]
mod tests;
