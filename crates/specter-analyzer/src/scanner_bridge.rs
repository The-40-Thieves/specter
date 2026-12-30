//! Safe local security scanner bridge (`gitleaks`, `cargo-audit`, `osv-scanner`,
//! `trivy`, `bandit`) using `specter_core::exec` for Windows-safe shims and
//! bounded 90s subprocess timeouts.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specter_core::exec::{find_cli, run_command_with_timeout};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const SCANNER_TIMEOUT_SECS: u64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedSecurityFinding {
    pub tool: String,
    pub rule_id: String,
    pub cve_id: Option<String>,
    pub severity: String,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub fix_journey_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionStatus {
    pub tool: String,
    pub status: String, // ok | not_installed | timeout | error
    pub findings_count: usize,
    pub duration_ms: u64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityScanSuiteResult {
    pub repo_path: String,
    pub tools: Vec<ToolExecutionStatus>,
    pub findings: Vec<NormalizedSecurityFinding>,
}

fn rejected_scan(repo_path: &Path, note: String) -> SecurityScanSuiteResult {
    SecurityScanSuiteResult {
        repo_path: repo_path.display().to_string(),
        tools: vec![ToolExecutionStatus {
            tool: "path-guard".into(),
            status: "rejected".into(),
            findings_count: 0,
            duration_ms: 0,
            note,
        }],
        findings: Vec::new(),
    }
}

/// Runs installed local security CLIs against `repo_path` with bounded timeouts and normalizes JSON,
/// verifying `repo_path` stays strictly contained within `allowed_roots`.
pub fn run_local_security_scanners_within(
    repo_path: &Path,
    allowed_roots: &[PathBuf],
    requested: &[String],
) -> SecurityScanSuiteResult {
    let raw_str = repo_path.to_string_lossy();
    if raw_str.trim().is_empty() || raw_str.contains('\0') || raw_str.contains("..") {
        return rejected_scan(
            repo_path,
            "repo_path contains invalid characters or traversal ('..')".into(),
        );
    }
    if repo_path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return rejected_scan(
            repo_path,
            "repo_path cannot contain parent directory component".into(),
        );
    }
    let Ok(canonical) = std::fs::canonicalize(repo_path) else {
        return rejected_scan(repo_path, "repo_path could not be canonicalized".into());
    };
    if !canonical.is_dir() {
        return rejected_scan(repo_path, "repo_path must be an existing directory".into());
    }
    let Some(matched_base) = allowed_roots
        .iter()
        .find(|base| canonical.starts_with(base))
    else {
        return rejected_scan(
            &canonical,
            "repo_path is outside allowed roots (configure SPECTER_ALLOWED_WORKSPACES)".into(),
        );
    };
    if !canonical.starts_with(matched_base) {
        return rejected_scan(&canonical, "repo_path failed containment check".into());
    }

    let default_tools = ["gitleaks", "cargo-audit", "osv-scanner", "trivy", "bandit"];
    let selected: Vec<String> = if requested.is_empty() {
        default_tools.iter().map(|s| (*s).to_string()).collect()
    } else {
        requested.to_vec()
    };

    let mut statuses = Vec::new();
    let mut findings = Vec::new();
    let target = canonical
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or_else(|| canonical.to_string_lossy().to_string());

    for tool in selected {
        let start = Instant::now();
        let Some(exe) = find_cli(&tool) else {
            statuses.push(ToolExecutionStatus {
                tool,
                status: "not_installed".into(),
                findings_count: 0,
                duration_ms: 0,
                note: "CLI not found on host".into(),
            });
            continue;
        };
        let gl_cfg_path = canonical.join(".gitleaks.toml");
        let valid_gl_cfg = std::fs::canonicalize(&gl_cfg_path)
            .ok()
            .filter(|p| p.starts_with(&canonical) && p.is_file());
        let gl_cfg_str = valid_gl_cfg.as_ref().map(|p| {
            p.to_string_lossy()
                .strip_prefix(r"\\?\")
                .map(str::to_string)
                .unwrap_or_else(|| p.to_string_lossy().to_string())
        });
        let args: Vec<&str> = match tool.as_str() {
            "gitleaks" => {
                let mut v = vec![
                    "detect",
                    "--no-git",
                    "--source",
                    &target,
                    "--report-format",
                    "json",
                    "--report-path",
                    "-",
                ];
                if let Some(cfg) = gl_cfg_str.as_deref() {
                    v.push("--config");
                    v.push(cfg);
                }
                v
            }
            "cargo-audit" => vec!["audit", "--json"],
            "osv-scanner" => vec!["scan", "--format", "json", &target],
            "trivy" => vec![
                "fs",
                "--format",
                "json",
                "--quiet",
                "--scanners",
                "vuln,misconfig",
                &target,
            ],
            "bandit" => vec!["-r", "-f", "json", &target],
            _ => {
                statuses.push(ToolExecutionStatus {
                    tool,
                    status: "not_installed".into(),
                    findings_count: 0,
                    duration_ms: 0,
                    note: "Unsupported scanner identifier".into(),
                });
                continue;
            }
        };
        match run_command_with_timeout(
            &exe,
            &args,
            &canonical,
            &[],
            Duration::from_secs(SCANNER_TIMEOUT_SECS),
        ) {
            Ok(out) if out.timed_out => {
                statuses.push(ToolExecutionStatus {
                    tool,
                    status: "timeout".into(),
                    findings_count: 0,
                    duration_ms: start.elapsed().as_millis() as u64,
                    note: format!("exceeded {SCANNER_TIMEOUT_SECS}s timeout"),
                });
            }
            Ok(out) => {
                let parsed = parse_scanner_json(&tool, &out.stdout);
                let count = parsed.len();
                findings.extend(parsed);
                statuses.push(ToolExecutionStatus {
                    tool,
                    status: "ok".into(),
                    findings_count: count,
                    duration_ms: start.elapsed().as_millis() as u64,
                    note: format!("exit={}", out.exit_code),
                });
            }
            Err(e) => {
                statuses.push(ToolExecutionStatus {
                    tool,
                    status: "error".into(),
                    findings_count: 0,
                    duration_ms: start.elapsed().as_millis() as u64,
                    note: e.to_string(),
                });
            }
        }
    }

    findings.truncate(150);
    SecurityScanSuiteResult {
        repo_path: target,
        tools: statuses,
        findings,
    }
}

/// Runs installed local security CLIs against `repo_path`, validating it against
/// [`specter_core::resolve_allowed_roots`].
pub fn run_local_security_scanners(
    repo_path: &Path,
    requested: &[String],
) -> SecurityScanSuiteResult {
    run_local_security_scanners_within(repo_path, &specter_core::resolve_allowed_roots(), requested)
}

fn cvss_to_severity(score_str: &str) -> &'static str {
    match score_str.parse::<f32>().ok() {
        Some(s) if s >= 9.0 => "critical",
        Some(s) if s >= 7.0 => "high",
        Some(s) if s >= 4.0 => "medium",
        Some(_) => "low",
        None => "medium",
    }
}

pub(crate) fn parse_scanner_json(tool: &str, raw: &str) -> Vec<NormalizedSecurityFinding> {
    let Ok(val) = serde_json::from_str::<Value>(raw.trim()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match tool {
        "gitleaks" => parse_gitleaks(&val, &mut out),
        "osv-scanner" => parse_osv(&val, &mut out),
        "trivy" => parse_trivy(&val, &mut out),
        "cargo-audit" => parse_cargo_audit(&val, &mut out),
        "bandit" => parse_bandit(&val, &mut out),
        _ => {}
    }
    out
}

fn parse_gitleaks(val: &Value, out: &mut Vec<NormalizedSecurityFinding>) {
    let Some(arr) = val.as_array() else { return };
    for item in arr.iter().take(40) {
        let rule = item
            .get("RuleID")
            .and_then(Value::as_str)
            .unwrap_or("secret");
        let file = item.get("File").and_then(Value::as_str).unwrap_or("");
        let line = item.get("StartLine").and_then(Value::as_u64).unwrap_or(1) as usize;
        out.push(NormalizedSecurityFinding {
            tool: "gitleaks".into(),
            rule_id: rule.into(),
            cve_id: None,
            severity: "high".into(),
            file: file.into(),
            line,
            message: "Potential hardcoded secret detected (value redacted).".into(),
            fix_journey_prompt: format!(
                "Remove secret flagged by {rule} in {file}:{line} and load via env/Secret Manager."
            ),
        });
    }
}

fn parse_osv(val: &Value, out: &mut Vec<NormalizedSecurityFinding>) {
    let Some(results) = val.get("results").and_then(Value::as_array) else {
        return;
    };
    for res in results {
        let source = res
            .pointer("/source/path")
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(pkgs) = res.get("packages").and_then(Value::as_array) else {
            continue;
        };
        for p in pkgs {
            let pkg = p
                .pointer("/package/name")
                .and_then(Value::as_str)
                .unwrap_or("pkg");
            let ver = p
                .pointer("/package/version")
                .and_then(Value::as_str)
                .unwrap_or("");
            if let Some(groups) = p.get("groups").and_then(Value::as_array) {
                for g in groups.iter().take(30) {
                    let id = g
                        .get("aliases")
                        .and_then(Value::as_array)
                        .and_then(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .find(|s| s.starts_with("CVE-"))
                        })
                        .or_else(|| {
                            g.get("ids")
                                .and_then(Value::as_array)
                                .and_then(|a| a.first())
                                .and_then(Value::as_str)
                        })
                        .unwrap_or("OSV");
                    let sev = g
                        .get("max_severity")
                        .and_then(Value::as_str)
                        .map(cvss_to_severity)
                        .unwrap_or("medium");
                    out.push(NormalizedSecurityFinding {
                        tool: "osv-scanner".into(),
                        rule_id: id.into(),
                        cve_id: Some(id.into()),
                        severity: sev.into(),
                        file: source.into(),
                        line: 1,
                        message: format!("{pkg}@{ver}: vulnerable dependency ({id})"),
                        fix_journey_prompt: format!(
                            "Upgrade {pkg} (currently {ver}) in {source} to remediate {id}."
                        ),
                    });
                }
            } else if let Some(vulns) = p.get("vulnerabilities").and_then(Value::as_array) {
                for v in vulns.iter().take(30) {
                    let id = v.get("id").and_then(Value::as_str).unwrap_or("OSV");
                    let summary = v
                        .get("summary")
                        .and_then(Value::as_str)
                        .unwrap_or("vulnerability");
                    out.push(NormalizedSecurityFinding {
                        tool: "osv-scanner".into(),
                        rule_id: id.into(),
                        cve_id: Some(id.into()),
                        severity: "medium".into(),
                        file: source.into(),
                        line: 1,
                        message: format!("{pkg}@{ver}: {summary}"),
                        fix_journey_prompt: format!(
                            "Upgrade {pkg} (currently {ver}) in {source} to remediate {id}."
                        ),
                    });
                }
            }
        }
    }
}

fn parse_trivy(val: &Value, out: &mut Vec<NormalizedSecurityFinding>) {
    let Some(results) = val.get("Results").and_then(Value::as_array) else {
        return;
    };
    for res in results {
        let target = res.get("Target").and_then(Value::as_str).unwrap_or("");
        if let Some(vulns) = res.get("Vulnerabilities").and_then(Value::as_array) {
            for v in vulns.iter().take(30) {
                let cve = v
                    .get("VulnerabilityID")
                    .and_then(Value::as_str)
                    .unwrap_or("VULN");
                let pkg = v.get("PkgName").and_then(Value::as_str).unwrap_or("");
                out.push(NormalizedSecurityFinding {
                    tool: "trivy".into(),
                    rule_id: cve.into(),
                    cve_id: Some(cve.into()),
                    severity: v
                        .get("Severity")
                        .and_then(Value::as_str)
                        .unwrap_or("medium")
                        .to_ascii_lowercase(),
                    file: target.into(),
                    line: 1,
                    message: format!(
                        "{pkg}: {}",
                        v.get("Title")
                            .and_then(Value::as_str)
                            .unwrap_or("vulnerability")
                    ),
                    fix_journey_prompt: format!(
                        "Remediate {cve} in {pkg} ({target}) with regression test."
                    ),
                });
            }
        }
        if let Some(misconfigs) = res.get("Misconfigurations").and_then(Value::as_array) {
            for m in misconfigs.iter().take(30) {
                let id = m.get("ID").and_then(Value::as_str).unwrap_or("MISCONFIG");
                let title = m
                    .get("Title")
                    .and_then(Value::as_str)
                    .unwrap_or("misconfiguration");
                let msg = m.get("Message").and_then(Value::as_str).unwrap_or(title);
                out.push(NormalizedSecurityFinding {
                    tool: "trivy".into(),
                    rule_id: id.into(),
                    cve_id: None,
                    severity: m
                        .get("Severity")
                        .and_then(Value::as_str)
                        .unwrap_or("medium")
                        .to_ascii_lowercase(),
                    file: target.into(),
                    line: 1,
                    message: format!("{title}: {msg}"),
                    fix_journey_prompt: format!("Fix Trivy misconfiguration {id} in {target}."),
                });
            }
        }
    }
}

fn parse_cargo_audit(val: &Value, out: &mut Vec<NormalizedSecurityFinding>) {
    let Some(list) = val
        .pointer("/vulnerabilities/list")
        .and_then(Value::as_array)
    else {
        return;
    };
    for v in list.iter().take(30) {
        let id = v
            .pointer("/advisory/id")
            .and_then(Value::as_str)
            .unwrap_or("RUSTSEC");
        let pkg = v
            .pointer("/package/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        out.push(NormalizedSecurityFinding {
            tool: "cargo-audit".into(),
            rule_id: id.into(),
            cve_id: Some(id.into()),
            severity: "high".into(),
            file: "Cargo.lock".into(),
            line: 1,
            message: format!(
                "{pkg}: {}",
                v.pointer("/advisory/title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ),
            fix_journey_prompt: format!("Upgrade {pkg} to resolve {id} and run cargo test."),
        });
    }
}

fn parse_bandit(val: &Value, out: &mut Vec<NormalizedSecurityFinding>) {
    let Some(list) = val.get("results").and_then(Value::as_array) else {
        return;
    };
    for v in list.iter().take(30) {
        let id = v.get("test_id").and_then(Value::as_str).unwrap_or("B000");
        let file = v.get("filename").and_then(Value::as_str).unwrap_or("");
        let line = v.get("line_number").and_then(Value::as_u64).unwrap_or(1) as usize;
        out.push(NormalizedSecurityFinding {
            tool: "bandit".into(),
            rule_id: id.into(),
            cve_id: None,
            severity: v
                .get("issue_severity")
                .and_then(Value::as_str)
                .unwrap_or("medium")
                .to_ascii_lowercase(),
            file: file.into(),
            line,
            message: v
                .get("issue_text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
            fix_journey_prompt: format!("Fix Bandit {id} in {file}:{line} with unit test."),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_osv_scanner_groups_and_trivy_misconfigs() {
        let osv = r#"{"results":[{"source":{"path":"package-lock.json"},"packages":[{"package":{"name":"postcss","version":"8.4.31"},"groups":[{"ids":["GHSA-1"],"aliases":["CVE-2026-45623","GHSA-1"],"max_severity":"7.5"}]}]}]}"#;
        let parsed = parse_scanner_json("osv-scanner", osv);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].rule_id, "CVE-2026-45623");
        assert_eq!(parsed[0].severity, "high");

        let trivy = r#"{"Results":[{"Target":"Dockerfile","Misconfigurations":[{"ID":"DS002","Severity":"HIGH","Title":"Root user","Message":"Specify non-root USER"}]}]}"#;
        let parsed_t = parse_scanner_json("trivy", trivy);
        assert_eq!(parsed_t.len(), 1);
        assert_eq!(parsed_t[0].rule_id, "DS002");
        assert_eq!(parsed_t[0].severity, "high");
    }

    #[test]
    fn rejects_traversal_and_outside_allowed_roots() {
        let allowed =
            std::env::temp_dir().join(format!("specter-scanner-allowed-{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("specter-scanner-outside-{}", std::process::id()));
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let allowed_canon = std::fs::canonicalize(&allowed).unwrap();

        let trav = allowed.join("..").join("escape");
        let res_trav = run_local_security_scanners_within(
            &trav,
            std::slice::from_ref(&allowed_canon),
            &["gitleaks".into()],
        );
        assert_eq!(res_trav.tools[0].status, "rejected");

        let res_out = run_local_security_scanners_within(
            &outside,
            std::slice::from_ref(&allowed_canon),
            &["gitleaks".into()],
        );
        assert_eq!(res_out.tools[0].status, "rejected");

        let _ = std::fs::remove_dir_all(&allowed);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
