//! Compiles an approved project pipeline into a canonical, content-addressed AppContextSnapshot.

use crate::domain::{Artifact, Project, Stage};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specter_jcs::canonical_sha256_hex;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppContextArtifactRef {
    pub id: String,
    pub stage: String,
    pub version: i32,
    pub status: String,
    pub title: String,
    pub content_sha256: String,
    pub selected_option_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppContextSnapshot {
    pub schema_version: String,
    pub project_id: String,
    pub project_slug: String,
    pub journey_type: String,
    pub active_policy_packs: Vec<String>,
    pub approved_artifacts: Vec<AppContextArtifactRef>,
    pub snapshot_sha256: String,
    pub compiled_at: DateTime<Utc>,
    pub markdown: String,
}

pub fn compile_app_context(
    project: &Project,
    artifacts: &[Artifact],
) -> Result<AppContextSnapshot, specter_jcs::JcsError> {
    let mut approved: Vec<AppContextArtifactRef> = artifacts
        .iter()
        .filter(|a| a.status == "approved")
        .map(|a| AppContextArtifactRef {
            id: a.id.to_string(),
            stage: a.stage.clone(),
            version: a.version,
            status: a.status.clone(),
            title: a.title.clone(),
            content_sha256: a.content_sha256.clone(),
            selected_option_id: a.selected_option_id.clone(),
        })
        .collect();
    approved.sort_by(|a, b| a.stage.cmp(&b.stage).then(a.version.cmp(&b.version)));

    let digest_input = json!({
        "schema_version": "1.0.0",
        "project_id": project.id.to_string(),
        "active_policy_packs": &project.active_policy_packs,
        "approved_artifacts": &approved,
    });
    let snapshot_sha256 = canonical_sha256_hex(&digest_input)?;

    let mut md = format!(
        "# Specter App Context: {}\n\n- **Project ID:** `{}`\n- **Journey:** `{}`\n- **Snapshot SHA-256:** `{}`\n- **Policy Packs:** {}\n\n## Approved Stage Artifacts\n\n",
        project.name,
        project.id,
        project.journey_type,
        snapshot_sha256,
        project.active_policy_packs.join(", ")
    );
    if approved.is_empty() {
        md.push_str("_No approved stage artifacts yet._\n");
    } else {
        for a in &approved {
            md.push_str(&format!(
                "- **{}** (v{}) — {} (`sha256:{}`){}\n",
                a.stage,
                a.version,
                a.title,
                a.content_sha256.chars().take(16).collect::<String>(),
                a.selected_option_id
                    .as_deref()
                    .map(|o| format!(" [selected: `{o}`]"))
                    .unwrap_or_default()
            ));
        }
    }

    Ok(AppContextSnapshot {
        schema_version: "1.0.0".to_string(),
        project_id: project.id.to_string(),
        project_slug: project.slug.clone(),
        journey_type: project.journey_type.clone(),
        active_policy_packs: project.active_policy_packs.clone(),
        approved_artifacts: approved,
        snapshot_sha256,
        compiled_at: Utc::now(),
        markdown: md,
    })
}

/// JSON context for generating `stage`: the latest approved revision of every earlier stage.
///
/// Drafts, rejected and stale revisions are left out. Returns an empty string when nothing
/// upstream has been approved.
#[must_use]
pub fn approved_upstream_context(stage: Stage, artifacts: &[Artifact]) -> String {
    let mut latest: BTreeMap<u8, &Artifact> = BTreeMap::new();
    for artifact in artifacts.iter().filter(|a| a.status == "approved") {
        let Some(source) = Stage::parse(&artifact.stage) else {
            continue;
        };
        // Variants are declared in pipeline order.
        if source as u8 >= stage as u8 {
            continue;
        }
        let slot = latest.entry(source as u8).or_insert(artifact);
        if artifact.version > slot.version {
            *slot = artifact;
        }
    }
    if latest.is_empty() {
        return String::new();
    }
    let entries: Vec<_> = latest
        .values()
        .map(|a| {
            json!({
                "stage": a.stage,
                "version": a.version,
                "title": a.title,
                "selected_option_id": a.selected_option_id,
                "content": a.content_json,
            })
        })
        .collect();
    json!(entries).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use uuid::Uuid;

    fn artifact(stage: &str, version: i32, status: &str) -> Artifact {
        Artifact {
            id: Uuid::from_u128(version as u128),
            org_id: Uuid::nil(),
            project_id: Uuid::nil(),
            stage: stage.into(),
            version,
            status: status.into(),
            title: format!("{stage} v{version}"),
            content_json: json!({ "stage": stage }),
            content_md: String::new(),
            content_sha256: String::new(),
            selected_option_id: None,
            parent_revision_id: None,
            created_by: "test".into(),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn upstream_context_keeps_latest_approved_earlier_stages() {
        let artifacts = [
            artifact("user_stories", 1, "approved"),
            artifact("architecture", 1, "approved"),
            artifact("prd_spec", 3, "draft"),
            artifact("prd_spec", 2, "approved"),
            artifact("prd_spec", 1, "approved"),
            artifact("intent", 2, "stale"),
            artifact("intent", 1, "approved"),
        ];
        let context = approved_upstream_context(Stage::Architecture, &artifacts);
        let entries: Value = serde_json::from_str(&context).unwrap();
        let titles: Vec<_> = entries
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, ["intent v1", "prd_spec v2"]);
        assert_eq!(approved_upstream_context(Stage::Intent, &artifacts), "");
    }
}
