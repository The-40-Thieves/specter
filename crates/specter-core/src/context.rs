//! Compiles an approved project pipeline into a canonical, content-addressed AppContextSnapshot.

use crate::domain::{Artifact, Project};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specter_jcs::canonical_sha256_hex;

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
