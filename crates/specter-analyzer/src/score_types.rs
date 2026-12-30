//! Leaf score report types shared by `repo_scoring` and `pqc_and_nist`
//! (keeps module dependency graph strictly acyclic).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub rule_id: String,
    pub severity: String,
    pub dimension: String,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub remediation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DimensionScores {
    pub modularity: f32,
    pub complexity: f32,
    pub security_posture: f32,
    pub test_signals: f32,
    pub dependency_hygiene: f32,
    pub api_surface: f32,
    pub observability: f32,
    pub maintainability: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoMetrics {
    pub files_scanned: usize,
    pub total_lines: usize,
    pub test_files: usize,
    pub function_count: usize,
    pub avg_branch_complexity: f32,
    pub languages: BTreeMap<String, usize>,
    pub has_lockfile: bool,
    pub embedded_sql_snippets: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PqcFinding {
    pub algorithm: String,
    pub nist_ir_8547_status: String,
    pub recommended_replacement: String,
    pub severity: String,
    pub file: String,
    pub line: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthDimensions {
    pub security_boundaries: f32,
    pub control_clarity: f32,
    pub code_craft: f32,
    pub data_footprint: f32,
    pub mental_load: f32,
    pub architectural_coupling: f32,
    pub intent_clarity: f32,
    pub change_resilience: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NistCsfBreakdown {
    pub govern: f32,
    pub identify: f32,
    pub protect: f32,
    pub detect: f32,
    pub respond: f32,
    pub recover: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickWin {
    pub rank: usize,
    pub title: String,
    pub file: String,
    pub estimated_gain: f32,
    pub effort: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreRoadmap {
    pub gold_standard_hint: String,
    pub surprising_fact: String,
    pub quick_wins: Vec<QuickWin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreComparison {
    pub previous_overall: f32,
    pub current_overall: f32,
    pub delta_overall: f32,
    pub previous_grade: String,
    pub current_grade: String,
    pub findings_resolved: isize,
    pub dimension_deltas: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecterScoreReport {
    pub repo_path: String,
    pub overall_score: f32,
    pub nist_grade: String,
    pub maturity_tier: String,
    pub dimensions: DimensionScores,
    pub health_dimensions: HealthDimensions,
    pub nist_csf: NistCsfBreakdown,
    pub pqc_findings: Vec<PqcFinding>,
    pub roadmap: ScoreRoadmap,
    pub metrics: RepoMetrics,
    pub findings: Vec<Finding>,
    pub extracted_sql_snippets: Vec<String>,
}
