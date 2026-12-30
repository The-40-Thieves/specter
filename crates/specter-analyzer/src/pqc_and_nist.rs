//! Quantum-Vulnerable Cryptography (NIST IR 8547) scanner, Specter 8-dimension
//! health model, NIST CSF 2.0 6-function breakdown, roadmap quick-wins, report comparison,
//! and self-contained printable HTML/PDF report renderer.

use crate::score_types::{
    DimensionScores, Finding, HealthDimensions, NistCsfBreakdown, PqcFinding, QuickWin,
    RepoMetrics, ScoreComparison, ScoreRoadmap, SpecterScoreReport,
};
use regex::Regex;
use std::sync::OnceLock;

type PqcRule = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Regex,
);

fn pqc_rules() -> &'static [PqcRule] {
    static RULES: OnceLock<Vec<PqcRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        [
            ("RSA", "disallowed_2035", "ML-KEM-768 / ML-DSA-65", "medium", r"\b(?:RS256|RS384|RS512|RSA_PKCS1|RsaPrivateKey|crypto/rsa|rsa::)\b"),
            ("ECDSA/ECDH", "deprecated_2030", "ML-DSA-65 / ML-KEM-768", "low", r"\b(?:ES256|ES384|secp256r1|secp256k1|ecdsa::|crypto/ecdsa)\b"),
            ("Diffie-Hellman", "deprecated_2030", "ML-KEM-768 (FIPS 203)", "medium", r"\b(?:DH_generate|modp2048|DiffieHellman)\b"),
            ("MD5/SHA-1", "broken", "SHA-256 / SHA-3 / BLAKE3", "high", r#"\b(?:crypto\.createHash\(['"]md5['"]\)|hashlib\.md5|md5::compute|SHA1\b|sha1::)"#),
        ]
        .into_iter()
        .filter_map(|(alg, st, rep, sev, pat)| Regex::new(pat).ok().map(|r| (alg, st, rep, sev, r)))
        .collect()
    })
}

/// Scans source lines (skipping comment lines) for NIST IR 8547 quantum-vulnerable crypto.
#[must_use]
pub fn scan_pqc_lines(rel_path: &str, content: &str) -> Vec<PqcFinding> {
    if rel_path.ends_with("pqc_and_nist.rs") || rel_path.ends_with("veil.rs") {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with('*')
            || trimmed.starts_with("/*")
        {
            continue;
        }
        for (alg, status, repl, sev, re) in pqc_rules() {
            if re.is_match(trimmed) {
                hits.push(PqcFinding {
                    algorithm: (*alg).to_string(),
                    nist_ir_8547_status: (*status).to_string(),
                    recommended_replacement: (*repl).to_string(),
                    severity: (*sev).to_string(),
                    file: rel_path.to_string(),
                    line: idx + 1,
                    snippet: trimmed.chars().take(100).collect(),
                });
                break;
            }
        }
    }
    hits
}

#[must_use]
pub fn maturity_tier(score: f32) -> String {
    match score {
        s if s >= 90.0 => "Optimized",
        s if s >= 75.0 => "Advanced",
        s if s >= 60.0 => "Established",
        s if s >= 40.0 => "Developing",
        _ => "Foundation",
    }
    .to_string()
}

#[must_use]
pub fn derive_health_dimensions(
    dims: &DimensionScores,
    metrics: &RepoMetrics,
    pqc_count: usize,
) -> HealthDimensions {
    let pqc_penalty = (pqc_count as f32 * 4.0).min(25.0);
    let r = |v: f32| (v.clamp(0.0, 100.0) * 10.0).round() / 10.0;
    HealthDimensions {
        security_boundaries: r(dims.security_posture - pqc_penalty * 0.6),
        control_clarity: r(dims.complexity * 0.55 + dims.maintainability * 0.45),
        code_craft: r(dims.modularity * 0.4 + dims.complexity * 0.35 + dims.test_signals * 0.25),
        data_footprint: r(if metrics.embedded_sql_snippets > 10 {
            68.0
        } else {
            86.0
        } - (metrics.files_scanned as f32 * 0.02).min(12.0)),
        mental_load: r(dims.complexity * 0.6 + dims.modularity * 0.4),
        architectural_coupling: r(dims.modularity * 0.65 + dims.api_surface * 0.35),
        intent_clarity: r(dims.maintainability * 0.6 + dims.api_surface * 0.4),
        change_resilience: r(dims.dependency_hygiene * 0.4
            + dims.test_signals * 0.35
            + dims.modularity * 0.25
            - pqc_penalty * 0.4),
    }
}

#[must_use]
pub fn derive_nist_csf(dims: &DimensionScores, pqc_count: usize) -> NistCsfBreakdown {
    let r = |v: f32| (v.clamp(0.0, 100.0) * 10.0).round() / 10.0;
    let pqc_pen = (pqc_count as f32 * 5.0).min(30.0);
    NistCsfBreakdown {
        govern: r(dims.dependency_hygiene * 0.5 + dims.maintainability * 0.5),
        identify: r(dims.api_surface * 0.5 + dims.modularity * 0.5),
        protect: r(dims.security_posture - pqc_pen * 0.5),
        detect: r(dims.observability * 0.65 + dims.test_signals * 0.35),
        respond: r(dims.observability * 0.5 + dims.complexity * 0.5),
        recover: r(dims.test_signals * 0.6 + dims.modularity * 0.4),
    }
}

#[must_use]
pub fn build_roadmap(
    dims: &DimensionScores,
    findings: &[Finding],
    metrics: &RepoMetrics,
) -> ScoreRoadmap {
    let mut wins = Vec::new();
    for (idx, f) in findings.iter().take(5).enumerate() {
        wins.push(QuickWin {
            rank: idx + 1,
            title: format!("{}: {}", f.rule_id, f.message),
            file: f.file.clone(),
            estimated_gain: match f.severity.as_str() {
                "critical" => 6.0,
                "high" => 3.5,
                "medium" => 1.5,
                _ => 0.8,
            },
            effort: if f.rule_id == "MOD-OVERSIZED" {
                "M".into()
            } else {
                "S".into()
            },
        });
    }
    if wins.is_empty() && dims.observability < 70.0 {
        wins.push(QuickWin {
            rank: 1,
            title: "Increase structured tracing/telemetry spans across service handlers".into(),
            file: "crates/".into(),
            estimated_gain: 3.2,
            effort: "S".into(),
        });
    }
    let surprising_fact = format!(
        "{} files averaged {:.1} branches/function across {} parsed functions ({} test files).",
        metrics.files_scanned,
        metrics.avg_branch_complexity,
        metrics.function_count,
        metrics.test_files
    );
    let gold_standard_hint = if dims.modularity >= 95.0 && dims.security_posture >= 95.0 {
        "Repository meets Gold Standard modularity and security posture targets.".into()
    } else {
        "Keep modules under 600 LOC with explicit error handling and AST-clean security boundaries."
            .into()
    };
    ScoreRoadmap {
        gold_standard_hint,
        surprising_fact,
        quick_wins: wins,
    }
}

/// Compare two SpecterScore™ reports and emit dimension deltas.
#[must_use]
pub fn compare_score_reports(
    prev: &SpecterScoreReport,
    curr: &SpecterScoreReport,
) -> ScoreComparison {
    let mut deltas = std::collections::BTreeMap::new();
    let r = |v: f32| (v * 10.0).round() / 10.0;
    deltas.insert(
        "security_posture".into(),
        r(curr.dimensions.security_posture - prev.dimensions.security_posture),
    );
    deltas.insert(
        "modularity".into(),
        r(curr.dimensions.modularity - prev.dimensions.modularity),
    );
    deltas.insert(
        "complexity".into(),
        r(curr.dimensions.complexity - prev.dimensions.complexity),
    );
    deltas.insert(
        "test_signals".into(),
        r(curr.dimensions.test_signals - prev.dimensions.test_signals),
    );
    deltas.insert(
        "dependency_hygiene".into(),
        r(curr.dimensions.dependency_hygiene - prev.dimensions.dependency_hygiene),
    );
    deltas.insert(
        "api_surface".into(),
        r(curr.dimensions.api_surface - prev.dimensions.api_surface),
    );
    deltas.insert(
        "observability".into(),
        r(curr.dimensions.observability - prev.dimensions.observability),
    );
    deltas.insert(
        "maintainability".into(),
        r(curr.dimensions.maintainability - prev.dimensions.maintainability),
    );
    ScoreComparison {
        previous_overall: prev.overall_score,
        current_overall: curr.overall_score,
        delta_overall: r(curr.overall_score - prev.overall_score),
        previous_grade: prev.nist_grade.clone(),
        current_grade: curr.nist_grade.clone(),
        findings_resolved: prev.findings.len() as isize - curr.findings.len() as isize,
        dimension_deltas: deltas,
    }
}

/// Render a self-contained printable HTML/PDF-ready SpecterScore™ report.
#[must_use]
pub fn render_score_report_html(report: &SpecterScoreReport) -> String {
    let rows: String = [
        (
            "Security Boundaries",
            report.health_dimensions.security_boundaries,
        ),
        ("Control Clarity", report.health_dimensions.control_clarity),
        ("Code Craft", report.health_dimensions.code_craft),
        ("Data Footprint", report.health_dimensions.data_footprint),
        ("Mental Load", report.health_dimensions.mental_load),
        (
            "Architectural Coupling",
            report.health_dimensions.architectural_coupling,
        ),
        ("Intent Clarity", report.health_dimensions.intent_clarity),
        (
            "Change Resilience",
            report.health_dimensions.change_resilience,
        ),
    ]
    .iter()
    .map(|(k, v)| format!("<tr><td>{k}</td><td><strong>{v:.1}</strong></td></tr>"))
    .collect();
    let esc = specter_core::escape_html;
    format!(
        "<!doctype html><html lang='en'><head><meta charset='utf-8'><title>SpecterScore Report</title>\
         <style>body{{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;color:#111;line-height:1.5}}\
         table{{width:100%;border-collapse:collapse;margin:1rem 0}}td,th{{border:1px solid #ddd;padding:8px;text-align:left}}\
         .hero{{display:flex;justify-content:space-between;align-items:center;border-bottom:2px solid #222;padding-bottom:12px}}\
         .score{{font-size:2.4rem;font-weight:700}}</style></head><body>\
         <div class='hero'><div><h1>SpecterScore™ Report</h1><p>{}</p></div>\
         <div class='score'>{:.1}/100 ({})</div></div>\
         <p>Maturity Tier: <strong>{}</strong> | Files: {} | Lines: {} | Findings: {} | PQC Warnings: {}</p>\
         <h2>8 Health Dimensions</h2><table><tr><th>Dimension</th><th>Score</th></tr>{rows}</table>\
         <h2>NIST CSF 2.0 Breakdown</h2>\
         <p>Govern: {:.1} | Identify: {:.1} | Protect: {:.1} | Detect: {:.1} | Respond: {:.1} | Recover: {:.1}</p>\
         <h2>Roadmap Insight</h2><p>{}</p><p>{}</p></body></html>",
        esc(&report.repo_path),
        report.overall_score,
        esc(&report.nist_grade),
        esc(&report.maturity_tier),
        report.metrics.files_scanned,
        report.metrics.total_lines,
        report.findings.len(),
        report.pqc_findings.len(),
        report.nist_csf.govern,
        report.nist_csf.identify,
        report.nist_csf.protect,
        report.nist_csf.detect,
        report.nist_csf.respond,
        report.nist_csf.recover,
        esc(&report.roadmap.gold_standard_hint),
        esc(&report.roadmap.surprising_fact),
    )
}
