//! Leaf score report types shared by `repo_scoring` and `pqc_and_nist`
//! (keeps module dependency graph strictly acyclic).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One rule match in a scanned file. A single file can yield multiple matches.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    /// Stable rule identifier for grouping findings across reports.
    pub rule_id: String,
    pub severity: String,
    /// Score category associated with this rule.
    pub dimension: String,
    /// Path relative to the scanned root.
    pub file: String,
    /// One-based source line. File-wide findings point to the first line.
    pub line: usize,
    pub message: String,
    /// Suggested follow-up for reviewers. Scanning leaves files unchanged.
    pub remediation: String,
}

/// Static indicators on a 0–100 scale, rounded to one decimal before weighting.
/// Changing the set of scanned files can affect several indicators at once.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DimensionScores {
    /// Penalizes the fraction of files at or above the 600-line boundary.
    pub modularity: f32,
    /// Derived from branch density across the repository's functions.
    pub complexity: f32,
    /// Uses severity penalties before display truncation.
    pub security_posture: f32,
    /// Estimates test presence from paths and source markers. No tests are run.
    pub test_signals: f32,
    /// Lockfile presence, manifest consistency and frozen CI installs.
    pub dependency_hygiene: f32,
    /// Counts declaration markers per file, including exported types.
    pub api_surface: f32,
    /// Estimates instrumentation density from source lines. Runtime filters
    /// and whether a collector receives events are outside the scan.
    pub observability: f32,
    /// Combines source documentation, contributor guidance and automated checks.
    pub maintainability: f32,
}

/// Static evidence for the second scoring rubric. CI checks describe configured
/// commands, independent of whether a particular workflow run succeeded.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MaintenanceEvidence {
    /// None means the scan did not encounter a Cargo manifest.
    pub cargo_lock_consistent: Option<bool>,
    /// None means the scan did not encounter an npm manifest.
    pub npm_lock_consistent: Option<bool>,
    /// False when inputs exceeded scan bounds or an unsupported lockfile was found.
    pub dependency_scope_complete: bool,
    pub frozen_installs_ci: bool,
    pub static_checks_ci: bool,
    pub tests_ci: bool,
    pub docs_ci: bool,
    pub contributor_guide: bool,
}

/// Aggregates for readable files in languages supported by this scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoMetrics {
    /// Sum of language counts after filtering and file reads.
    pub files_scanned: usize,
    /// Physical source lines, including comments and blank lines.
    pub total_lines: usize,
    /// Files matching a test path or containing a recognized test marker.
    /// An inline test module can cause a production file to count here.
    pub test_files: usize,
    /// Functions recognized by the language parsers.
    pub function_count: usize,
    /// One plus branches per function. Defaults to one in a functionless scan.
    pub avg_branch_complexity: f32,
    /// File counts by language in stable key order.
    pub languages: BTreeMap<String, usize>,
    /// Whether the repository walk encountered a recognized lockfile.
    pub has_lockfile: bool,
    /// Absent on historical reports generated before the evidence-based rubric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_evidence: Option<MaintenanceEvidence>,
    /// Recognized documentation lines, for reproducing the density component.
    #[serde(default)]
    pub documentation_lines: usize,
    /// Size of the retained SQL sample, capped at 25.
    pub embedded_sql_snippets: usize,
}

/// Source location and migration guidance for an algorithm reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PqcFinding {
    pub algorithm: String,
    pub nist_ir_8547_status: String,
    pub recommended_replacement: String,
    pub severity: String,
    pub file: String,
    pub line: usize,
    /// Source-derived text. Avoid including this field in telemetry.
    pub snippet: String,
}

/// Alternative grouping of scan signals used in the health view.
/// These values do not add a second set of weights to the overall score.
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

/// Heuristic mapping to the CSF functions for triage.
/// Use separate evidence when assessing conformance to individual controls.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NistCsfBreakdown {
    pub govern: f32,
    pub identify: f32,
    pub protect: f32,
    pub detect: f32,
    pub respond: f32,
    pub recover: f32,
}

/// Suggested change for the roadmap, ordered by rank.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickWin {
    pub rank: usize,
    pub title: String,
    pub file: String,
    /// Estimate in score points. Overlapping changes can affect the same dimension.
    pub estimated_gain: f32,
    pub effort: String,
}

/// Guidance generated from the current scan and its retained findings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreRoadmap {
    pub gold_standard_hint: String,
    pub surprising_fact: String,
    pub quick_wins: Vec<QuickWin>,
}

/// Differences between two reports in caller-supplied chronological order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreComparison {
    pub previous_overall: f32,
    pub current_overall: f32,
    /// Current score minus previous score, in points.
    pub delta_overall: f32,
    pub previous_grade: String,
    pub current_grade: String,
    /// Previous minus current retained finding count. A negative value means
    /// the newer report lists more findings. Individual matches are not tracked.
    pub findings_resolved: isize,
    /// Per-dimension changes, with positive values indicating improvement.
    pub dimension_deltas: BTreeMap<String, f32>,
}

/// Serializable result shared by the CLI, API and MCP scan tool.
/// Counts and scores describe the scan scope, which can be smaller than the checkout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecterScoreReport {
    /// Canonical scan root on the host that produced the report.
    pub repo_path: String,
    /// Weighted sum of the eight dimension scores rounded to one decimal.
    pub overall_score: f32,
    /// Letter band assigned from the overall score.
    pub nist_grade: String,
    /// Human-readable maturity band used by the report renderer.
    pub maturity_tier: String,
    pub dimensions: DimensionScores,
    pub health_dimensions: HealthDimensions,
    pub nist_csf: NistCsfBreakdown,
    /// At most 100 migration observations, separate from the primary findings.
    pub pqc_findings: Vec<PqcFinding>,
    pub roadmap: ScoreRoadmap,
    pub metrics: RepoMetrics,
    /// Up to 200 findings ordered by severity and then file path.
    pub findings: Vec<Finding>,
    /// Up to 25 source excerpts for analysis. Treat them as repository content.
    pub extracted_sql_snippets: Vec<String>,
}

impl SpecterScoreReport {
    /// Display the weighted score consistently in CLI and MCP summaries.
    pub fn score_label(&self) -> String {
        format!("{:.1}/100", self.overall_score)
    }

    /// Preserve the CLI JSON representation when a transport needs a JSON value.
    /// Direct conversion with `to_value` widens f32 scores such as 99.7 to
    /// 99.69999694824219 before encoding them on the wire.
    pub fn to_json_value(&self) -> serde_json::Result<serde_json::Value> {
        serde_json::from_slice(&serde_json::to_vec(self)?)
    }
}
