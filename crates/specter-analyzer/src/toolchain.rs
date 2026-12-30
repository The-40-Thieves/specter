//! Read-only local engineering CLI / AI agent discovery and safe local security
//! scanner bridge (`trivy`, `gitleaks`, `osv-scanner`, `bandit`, `cargo-audit`).
//!
//! Uses `specter_core::exec` for explicit argv lists, Windows `.cmd`/`.ps1`
//! shim wrapping, and hard subprocess timeouts. NEVER reads or echoes secret
//! values from user configuration files.

use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use specter_core::exec::find_cli;
use specter_core::exec::run_command_with_timeout;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SCANNER_TIMEOUT_SECS: u64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredTool {
    pub name: String,
    pub category: String,
    pub path: String,
    pub integration_role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfigStatus {
    pub client: String,
    pub config_path: String,
    pub exists: bool,
    pub valid_syntax: bool,
    pub syntax_error: Option<String>,
    pub specter_registered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalToolchainReport {
    pub total_found: usize,
    pub tools_by_category: BTreeMap<String, Vec<DiscoveredTool>>,
    pub agent_configs: Vec<AgentConfigStatus>,
}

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

const KNOWN_TOOLS: &[(&str, &str, &str)] = &[
    ("claude", "ai_agents", "Coding Agent runner + MCP client"),
    ("codex", "ai_agents", "Coding Agent runner + MCP client"),
    ("grok", "ai_agents", "Coding Agent runner + MCP client"),
    ("hermes", "ai_agents", "Coding Agent runner + MCP client"),
    ("opencode", "ai_agents", "OpenCode AI coding agent + MCP client"),
    ("gemini", "ai_agents", "MCP client + Gemini CLI"),
    ("agy", "ai_agents", "Antigravity IDE CLI + MCP plugin host"),
    ("cursor", "ai_agents", "IDE + MCP client"),
    ("code", "ai_agents", "VS Code IDE + MCP client"),
    ("jules", "ai_agents", "Async cloud coding agent"),
    ("trivy", "security_scanners", "Container/FS/CVE scanner bridge"),
    ("gitleaks", "security_scanners", "Secret leak scanner bridge"),
    ("osv-scanner", "security_scanners", "Open-source CVE scanner bridge"),
    ("bandit", "security_scanners", "Python SAST scanner bridge"),
    ("cargo-audit", "security_scanners", "Rust crate advisory scanner bridge"),
    ("semgrep", "security_scanners", "Polyglot SAST scanner bridge"),
    ("grype", "security_scanners", "SBOM vulnerability scanner"),
    ("graphify", "code_intelligence", "Code graph intelligence bridge"),
    ("d2", "code_intelligence", "Architecture diagram rendering"),
    ("dot", "code_intelligence", "Graphviz diagram rendering"),
    ("axe", "quality_linters", "WCAG 2.2 accessibility auditing"),
    ("html-validate", "quality_linters", "HTML standards validation"),
    ("design.md", "quality_linters", "Design token specification check"),
    ("ruff", "quality_linters", "Python lint & format gate"),
    ("mypy", "quality_linters", "Python strict typecheck gate"),
    ("basedpyright", "quality_linters", "Python language server gate"),
    ("pytest", "quality_linters", "Python test gate"),
    ("biome", "quality_linters", "TS/JS lint & format gate"),
    ("eslint", "quality_linters", "TS/JS lint gate"),
    ("prettier", "quality_linters", "Formatter gate"),
    ("tsc", "quality_linters", "TypeScript compiler gate"),
    ("playwright", "quality_linters", "Browser E2E QA gate"),
    ("git", "vcs_pm", "Source control, co-change, commit provenance"),
    ("gh", "vcs_pm", "GitHub PR/repo automation"),
    ("mcpvault", "vcs_pm", "Local secret vault integration"),
    ("reliquary-tc", "vcs_pm", "Provenance & credential pattern peer"),
    ("obsidian-tc", "vcs_pm", "Obsidian KB sync bridge"),
    ("gcloud", "cloud_iac", "GCP Cloud Run/Secret Manager deploy"),
    ("aws", "cloud_iac", "AWS Cloud Blueprint / ECR / EKS"),
    ("oci", "cloud_iac", "OCI Cloud Blueprint provisioning"),
    ("firebase", "cloud_iac", "Firebase Hosting/Auth integration"),
    ("supabase", "cloud_iac", "Supabase Postgres RLS target"),
    ("neonctl", "cloud_iac", "Neon branched dry-run target"),
    ("vercel", "cloud_iac", "Web Control Plane deployment"),
    ("railway", "cloud_iac", "Railway PaaS deployment"),
    ("wrangler", "cloud_iac", "Cloudflare Workers edge deploy"),
    ("terraform", "cloud_iac", "Cloud Blueprint IaC validation"),
    ("docker", "containers_k8s", "Container build & local PG17 runtime"),
    ("kubectl", "containers_k8s", "Kubernetes rollout target"),
    ("psql", "databases", "PostgreSQL 17 inspection & migration"),
    ("sqlite3", "databases", "Local SQLite inspection"),
    ("rustc", "languages", "Rust core toolchain"),
    ("cargo", "languages", "Rust build/clippy/test"),
    ("node", "languages", "Node.js runtime"),
    ("npm", "languages", "JS workspace manager"),
    ("pnpm", "languages", "Fast JS workspace manager"),
    ("bun", "languages", "Bun runtime"),
    ("deno", "languages", "Deno runtime"),
    ("python", "languages", "Python runtime"),
    ("uv", "languages", "Python package manager"),
    ("go", "languages", "Go toolchain"),
    ("java", "languages", "JVM toolchain"),
    ("mvn", "languages", "Maven build"),
    ("gradle", "languages", "Gradle build"),
    ("kotlinc", "languages", "Kotlin compiler"),
    ("dotnet", "languages", ".NET toolchain"),
    ("dart", "languages", "Dart toolchain"),
    ("flutter", "languages", "Flutter toolchain"),
    ("zig", "languages", "Zig toolchain"),
    ("jq", "code_intelligence", "JSON inspection utility"),
    ("rg", "code_intelligence", "Fast repository search"),
    ("fd", "code_intelligence", "Fast file discovery"),
];

/// Performs a strictly read-only inventory of local CLIs and agent config presence.
#[must_use]
pub fn discover_local_toolchain() -> LocalToolchainReport {
    let mut by_cat: BTreeMap<String, Vec<DiscoveredTool>> = BTreeMap::new();
    let mut total_found = 0usize;
    for (name, cat, role) in KNOWN_TOOLS {
        if let Some(p) = find_cli(name) {
            total_found += 1;
            by_cat.entry((*cat).to_string()).or_default().push(DiscoveredTool {
                name: (*name).to_string(),
                category: (*cat).to_string(),
                path: p.display().to_string(),
                integration_role: (*role).to_string(),
            });
        }
    }
    LocalToolchainReport {
        total_found,
        tools_by_category: by_cat,
        agent_configs: check_agent_config_statuses(),
    }
}

/// Strictly validates JSON/TOML/YAML syntax (including rejecting UTF-8 BOM) without leaking contents.
fn validate_agent_config(path: &Path, raw_bytes: &[u8]) -> (bool, Option<String>, bool) {
    if raw_bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return (false, Some("unexpected UTF-8 BOM".into()), false);
    }
    let Ok(raw) = std::str::from_utf8(raw_bytes) else {
        return (false, Some("invalid UTF-8 encoding".into()), false);
    };
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "json" => match serde_json::from_str::<Value>(raw) {
            Ok(doc) => {
                let reg = doc.pointer("/mcpServers/specter").is_some()
                    || doc.pointer("/servers/specter").is_some()
                    || doc.pointer("/mcp/specter").is_some();
                (true, None, reg)
            }
            Err(e) => (false, Some(format!("JSON parse error: {e}")), false),
        },
        "jsonc" => {
            let cleaned: String = raw
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            match serde_json::from_str::<Value>(&cleaned) {
                Ok(doc) => {
                    let reg = doc.pointer("/mcp/specter").is_some()
                        || doc.pointer("/mcpServers/specter").is_some();
                    (true, None, reg)
                }
                Err(e) => (false, Some(format!("JSONC parse error: {e}")), false),
            }
        }
        "toml" => (true, None, raw.contains("[mcp_servers.specter]")),
        "yaml" | "yml" => {
            let in_mcp = raw
                .lines()
                .skip_while(|l| l.trim() != "mcp_servers:")
                .skip(1)
                .take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('\t'))
                .any(|l| l.trim() == "specter:");
            (true, None, in_mcp)
        }
        _ => (true, None, raw.contains("specter")),
    }
}

fn check_agent_config_statuses() -> Vec<AgentConfigStatus> {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let localapp = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let candidates = [
        ("claude-code", format!(r"{home}\.claude.json")),
        ("claude-desktop", format!(r"{appdata}\Claude\claude_desktop_config.json")),
        ("codex", format!(r"{home}\.codex\config.toml")),
        ("grok", format!(r"{home}\.grok\config.toml")),
        ("hermes", format!(r"{localapp}\Hermes\config.yaml")),
        ("gemini", format!(r"{home}\.gemini\settings.json")),
        ("cursor", format!(r"{home}\.cursor\mcp.json")),
        ("vscode", format!(r"{appdata}\Code\User\mcp.json")),
        ("opencode", format!(r"{home}\.config\opencode\opencode.jsonc")),
        ("windsurf", format!(r"{home}\.codeium\windsurf\mcp_config.json")),
        ("antigravity", format!(r"{home}\.gemini\config\plugins\specter\mcp_config.json")),
    ];
    candidates
        .into_iter()
        .map(|(client, path)| {
            let p = PathBuf::from(&path);
            if !p.is_file() {
                return AgentConfigStatus {
                    client: client.to_string(),
                    config_path: path,
                    exists: false,
                    valid_syntax: false,
                    syntax_error: None,
                    specter_registered: false,
                };
            }
            match std::fs::read(&p) {
                Ok(bytes) => {
                    let (valid_syntax, syntax_error, specter_registered) =
                        validate_agent_config(&p, &bytes);
                    AgentConfigStatus {
                        client: client.to_string(),
                        config_path: path,
                        exists: true,
                        valid_syntax,
                        syntax_error,
                        specter_registered,
                    }
                }
                Err(e) => AgentConfigStatus {
                    client: client.to_string(),
                    config_path: path,
                    exists: true,
                    valid_syntax: false,
                    syntax_error: Some(e.to_string()),
                    specter_registered: false,
                },
            }
        })
        .collect()
}

/// Runs installed local security CLIs against `repo_path` with bounded timeouts and normalizes JSON.
pub fn run_local_security_scanners(
    repo_path: &Path,
    requested: &[String],
) -> SecurityScanSuiteResult {
    let canonical = repo_path.canonicalize().unwrap_or_else(|_| repo_path.to_path_buf());
    let default_tools = ["gitleaks", "cargo-audit", "osv-scanner", "trivy", "bandit"];
    let selected: Vec<String> = if requested.is_empty() {
        default_tools.iter().map(|s| (*s).to_string()).collect()
    } else {
        requested.to_vec()
    };

    let mut statuses = Vec::new();
    let mut findings = Vec::new();
    let target = canonical.to_string_lossy().to_string();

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
        let gl_cfg_str = gl_cfg_path.to_string_lossy().to_string();
        let args: Vec<&str> = match tool.as_str() {
            "gitleaks" => {
                let mut v = vec!["detect", "--no-git", "--source", &target, "--report-format", "json", "--report-path", "-"];
                if gl_cfg_path.is_file() {
                    v.push("--config");
                    v.push(&gl_cfg_str);
                }
                v
            }
            "cargo-audit" => vec!["audit", "--json"],
            "osv-scanner" => vec!["scan", "--format", "json", &target],
            "trivy" => vec!["fs", "--format", "json", "--quiet", "--scanners", "vuln,misconfig", &target],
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

fn cvss_to_severity(score_str: &str) -> &'static str {
    match score_str.parse::<f32>().ok() {
        Some(s) if s >= 9.0 => "critical",
        Some(s) if s >= 7.0 => "high",
        Some(s) if s >= 4.0 => "medium",
        Some(_) => "low",
        None => "medium",
    }
}

fn parse_scanner_json(tool: &str, raw: &str) -> Vec<NormalizedSecurityFinding> {
    let Ok(val) = serde_json::from_str::<Value>(raw.trim()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match tool {
        "gitleaks" => {
            if let Some(arr) = val.as_array() {
                for item in arr.iter().take(40) {
                    let rule = item.get("RuleID").and_then(Value::as_str).unwrap_or("secret");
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
                        fix_journey_prompt: format!("Remove secret flagged by {rule} in {file}:{line} and load via env/Secret Manager."),
                    });
                }
            }
        }
        "osv-scanner" => {
            if let Some(results) = val.get("results").and_then(Value::as_array) {
                for res in results {
                    let source = res.pointer("/source/path").and_then(Value::as_str).unwrap_or("");
                    if let Some(pkgs) = res.get("packages").and_then(Value::as_array) {
                        for p in pkgs {
                            let pkg = p.pointer("/package/name").and_then(Value::as_str).unwrap_or("pkg");
                            let ver = p.pointer("/package/version").and_then(Value::as_str).unwrap_or("");
                            if let Some(groups) = p.get("groups").and_then(Value::as_array) {
                                for g in groups.iter().take(30) {
                                    let aliases = g.get("aliases").and_then(Value::as_array);
                                    let id = aliases
                                        .and_then(|a| a.iter().filter_map(Value::as_str).find(|s| s.starts_with("CVE-")))
                                        .or_else(|| g.get("ids").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str))
                                        .unwrap_or("OSV");
                                    let sev = g.get("max_severity").and_then(Value::as_str).map(cvss_to_severity).unwrap_or("medium");
                                    out.push(NormalizedSecurityFinding {
                                        tool: "osv-scanner".into(),
                                        rule_id: id.into(),
                                        cve_id: Some(id.into()),
                                        severity: sev.into(),
                                        file: source.into(),
                                        line: 1,
                                        message: format!("{pkg}@{ver}: vulnerable dependency ({id})"),
                                        fix_journey_prompt: format!("Upgrade {pkg} (currently {ver}) in {source} to remediate {id}."),
                                    });
                                }
                            } else if let Some(vulns) = p.get("vulnerabilities").and_then(Value::as_array) {
                                for v in vulns.iter().take(30) {
                                    let id = v.get("id").and_then(Value::as_str).unwrap_or("OSV");
                                    let summary = v.get("summary").and_then(Value::as_str).unwrap_or("vulnerability");
                                    out.push(NormalizedSecurityFinding {
                                        tool: "osv-scanner".into(),
                                        rule_id: id.into(),
                                        cve_id: Some(id.into()),
                                        severity: "medium".into(),
                                        file: source.into(),
                                        line: 1,
                                        message: format!("{pkg}@{ver}: {summary}"),
                                        fix_journey_prompt: format!("Upgrade {pkg} (currently {ver}) in {source} to remediate {id}."),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        "trivy" => {
            if let Some(results) = val.get("Results").and_then(Value::as_array) {
                for res in results {
                    let target = res.get("Target").and_then(Value::as_str).unwrap_or("");
                    if let Some(vulns) = res.get("Vulnerabilities").and_then(Value::as_array) {
                        for v in vulns.iter().take(30) {
                            let cve = v.get("VulnerabilityID").and_then(Value::as_str).unwrap_or("VULN");
                            let pkg = v.get("PkgName").and_then(Value::as_str).unwrap_or("");
                            out.push(NormalizedSecurityFinding {
                                tool: "trivy".into(),
                                rule_id: cve.into(),
                                cve_id: Some(cve.into()),
                                severity: v.get("Severity").and_then(Value::as_str).unwrap_or("medium").to_ascii_lowercase(),
                                file: target.into(),
                                line: 1,
                                message: format!("{pkg}: {}", v.get("Title").and_then(Value::as_str).unwrap_or("vulnerability")),
                                fix_journey_prompt: format!("Remediate {cve} in {pkg} ({target}) with regression test."),
                            });
                        }
                    }
                    if let Some(misconfigs) = res.get("Misconfigurations").and_then(Value::as_array) {
                        for m in misconfigs.iter().take(30) {
                            let id = m.get("ID").and_then(Value::as_str).unwrap_or("MISCONFIG");
                            let title = m.get("Title").and_then(Value::as_str).unwrap_or("misconfiguration");
                            let msg = m.get("Message").and_then(Value::as_str).unwrap_or(title);
                            out.push(NormalizedSecurityFinding {
                                tool: "trivy".into(),
                                rule_id: id.into(),
                                cve_id: None,
                                severity: m.get("Severity").and_then(Value::as_str).unwrap_or("medium").to_ascii_lowercase(),
                                file: target.into(),
                                line: 1,
                                message: format!("{title}: {msg}"),
                                fix_journey_prompt: format!("Fix Trivy misconfiguration {id} in {target}."),
                            });
                        }
                    }
                }
            }
        }
        "cargo-audit" => {
            if let Some(list) = val.pointer("/vulnerabilities/list").and_then(Value::as_array) {
                for v in list.iter().take(30) {
                    let id = v.pointer("/advisory/id").and_then(Value::as_str).unwrap_or("RUSTSEC");
                    let pkg = v.pointer("/package/name").and_then(Value::as_str).unwrap_or("");
                    out.push(NormalizedSecurityFinding {
                        tool: "cargo-audit".into(),
                        rule_id: id.into(),
                        cve_id: Some(id.into()),
                        severity: "high".into(),
                        file: "Cargo.lock".into(),
                        line: 1,
                        message: format!("{pkg}: {}", v.pointer("/advisory/title").and_then(Value::as_str).unwrap_or("")),
                        fix_journey_prompt: format!("Upgrade {pkg} to resolve {id} and run cargo test."),
                    });
                }
            }
        }
        "bandit" => {
            if let Some(list) = val.get("results").and_then(Value::as_array) {
                for v in list.iter().take(30) {
                    let id = v.get("test_id").and_then(Value::as_str).unwrap_or("B000");
                    let file = v.get("filename").and_then(Value::as_str).unwrap_or("");
                    let line = v.get("line_number").and_then(Value::as_u64).unwrap_or(1) as usize;
                    out.push(NormalizedSecurityFinding {
                        tool: "bandit".into(),
                        rule_id: id.into(),
                        cve_id: None,
                        severity: v.get("issue_severity").and_then(Value::as_str).unwrap_or("medium").to_ascii_lowercase(),
                        file: file.into(),
                        line,
                        message: v.get("issue_text").and_then(Value::as_str).unwrap_or("").into(),
                        fix_journey_prompt: format!("Fix Bandit {id} in {file}:{line} with unit test."),
                    });
                }
            }
        }
        _ => {}
    }
    out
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
    fn rejects_utf8_bom_in_agent_json_config() {
        let bom_json = b"\xEF\xBB\xBF{\"mcpServers\":{\"specter\":{}}}";
        let (valid, err, reg) = validate_agent_config(Path::new("mcp_config.json"), bom_json);
        assert!(!valid);
        assert!(!reg);
        assert!(err.unwrap().contains("BOM"));

        let clean = br#"{"mcpServers":{"specter":{"command":"specter.exe"}}}"#;
        let (valid2, err2, reg2) = validate_agent_config(Path::new("mcp_config.json"), clean);
        assert!(valid2);
        assert!(err2.is_none());
        assert!(reg2);
    }
}
