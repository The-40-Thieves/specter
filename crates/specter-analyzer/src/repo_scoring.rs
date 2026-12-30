//! SpecterScore™ report types and weighted 8-dimension scoring engine.

use crate::pqc_and_nist::{
    build_roadmap, derive_health_dimensions, derive_nist_csf, maturity_tier,
};
pub use crate::score_types::{DimensionScores, Finding, RepoMetrics, SpecterScoreReport};
use crate::score_types::{MaintenanceEvidence, PqcFinding};
use std::collections::BTreeMap;

pub(crate) struct FileScanResult {
    pub(crate) language: &'static str,
    pub(crate) lines: usize,
    pub(crate) is_test_file: bool,
    pub(crate) functions: usize,
    pub(crate) branches: usize,
    pub(crate) exports_or_handlers: usize,
    pub(crate) observability_hits: usize,
    pub(crate) doc_lines: usize,
    pub(crate) findings: Vec<Finding>,
    pub(crate) pqc_findings: Vec<PqcFinding>,
    pub(crate) sql_snippets: Vec<String>,
}

pub(crate) fn compute_report(
    repo_path: String,
    results: Vec<FileScanResult>,
    has_lockfile: bool,
    evidence: MaintenanceEvidence,
) -> SpecterScoreReport {
    let mut languages: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_lines = 0usize;
    let mut test_files = 0usize;
    let mut function_count = 0usize;
    let mut total_branches = 0usize;
    let mut export_hits = 0usize;
    let mut obs_hits = 0usize;
    let mut doc_lines = 0usize;
    let mut oversized_files = 0usize;
    let mut findings = Vec::new();
    let mut pqc_findings = Vec::new();
    let mut extracted_sql_snippets = Vec::new();

    for r in results {
        *languages.entry(r.language.to_string()).or_default() += 1;
        total_lines += r.lines;
        if r.lines >= 600 {
            oversized_files += 1;
        }
        if r.is_test_file {
            test_files += 1;
        }
        function_count += r.functions;
        total_branches += r.branches;
        export_hits += r.exports_or_handlers;
        obs_hits += r.observability_hits;
        doc_lines += r.doc_lines;
        findings.extend(r.findings);
        pqc_findings.extend(r.pqc_findings);
        extracted_sql_snippets.extend(r.sql_snippets);
    }
    extracted_sql_snippets.truncate(25);

    let files_scanned = languages.values().sum::<usize>();
    let avg_branch_complexity = if function_count > 0 {
        (total_branches as f32 / function_count as f32) + 1.0
    } else {
        1.0
    };

    let crit_count = findings.iter().filter(|f| f.severity == "critical").count() as f32;
    let high_count = findings.iter().filter(|f| f.severity == "high").count() as f32;
    let med_count = findings.iter().filter(|f| f.severity == "medium").count() as f32;

    let clamp_score = |v: f32| v.clamp(0.0, 100.0);

    let modularity = if files_scanned == 0 {
        50.0
    } else {
        clamp_score(100.0 - (oversized_files as f32 / files_scanned as f32) * 120.0)
    };
    let complexity = clamp_score(100.0 - ((avg_branch_complexity - 2.0).max(0.0) * 8.0));
    let security_posture =
        clamp_score(100.0 - crit_count * 25.0 - high_count * 12.0 - med_count * 4.0);
    let test_ratio = if files_scanned == 0 {
        0.0
    } else {
        test_files as f32 / files_scanned as f32
    };
    let test_signals = clamp_score(test_ratio * 350.0 + if test_files > 0 { 25.0 } else { 0.0 });
    let dependency_hygiene = evidence.dependency_score(has_lockfile);
    let api_surface = clamp_score(45.0 + (export_hits as f32 / files_scanned.max(1) as f32) * 20.0);
    let observability = clamp_score(40.0 + (obs_hits as f32 / files_scanned.max(1) as f32) * 25.0);
    let doc_ratio = if total_lines == 0 {
        0.0
    } else {
        doc_lines as f32 / total_lines as f32
    };
    let maintainability = clamp_score(
        50.0 + (doc_ratio * 400.0).min(10.0) + evidence.maintenance_points(test_files)
            - oversized_files as f32 * 5.0,
    );

    let dimensions = DimensionScores {
        modularity: round1(modularity),
        complexity: round1(complexity),
        security_posture: round1(security_posture),
        test_signals: round1(test_signals),
        dependency_hygiene: round1(dependency_hygiene),
        api_surface: round1(api_surface),
        observability: round1(observability),
        maintainability: round1(maintainability),
    };

    let overall_score = round1(
        dimensions.security_posture * 0.22
            + dimensions.modularity * 0.14
            + dimensions.complexity * 0.14
            + dimensions.test_signals * 0.14
            + dimensions.dependency_hygiene * 0.10
            + dimensions.api_surface * 0.08
            + dimensions.observability * 0.08
            + dimensions.maintainability * 0.10,
    );

    let nist_grade = match overall_score {
        s if s >= 90.0 => "A",
        s if s >= 80.0 => "B",
        s if s >= 70.0 => "C",
        s if s >= 55.0 => "D",
        _ => "F",
    }
    .to_string();

    findings.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then(a.file.cmp(&b.file))
    });
    findings.truncate(200);

    pqc_findings.truncate(100);
    let metrics = RepoMetrics {
        files_scanned,
        total_lines,
        test_files,
        function_count,
        avg_branch_complexity: round1(avg_branch_complexity),
        languages,
        has_lockfile,
        maintenance_evidence: Some(evidence),
        documentation_lines: doc_lines,
        embedded_sql_snippets: extracted_sql_snippets.len(),
    };
    let tier = maturity_tier(overall_score);
    let health_dimensions = derive_health_dimensions(&dimensions, &metrics, pqc_findings.len());
    let nist_csf = derive_nist_csf(&dimensions, pqc_findings.len());
    let roadmap = build_roadmap(&dimensions, &findings, &metrics);

    SpecterScoreReport {
        repo_path,
        overall_score,
        nist_grade,
        maturity_tier: tier,
        dimensions,
        health_dimensions,
        nist_csf,
        pqc_findings,
        roadmap,
        metrics,
        findings,
        extracted_sql_snippets,
    }
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}
