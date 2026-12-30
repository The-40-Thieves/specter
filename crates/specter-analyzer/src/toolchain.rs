//! Read-only local engineering CLI / AI agent discovery and safe local security
//! scanner bridge (`trivy`, `gitleaks`, `osv-scanner`, `bandit`, `cargo-audit`).
//!
//! Uses explicit `Command::new(exe)` argv lists (never shell interpolation) and
//! NEVER reads or echoes secret values from user configuration files.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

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
    pub status: String, // ok | not_installed | error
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

fn candidate_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(path_var) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let h = PathBuf::from(&home);
        for rel in [
            ".local/bin",
            ".cargo/bin",
            ".grok/bin",
            ".hermes/bin",
            ".bun/bin",
            "bin",
            "scoop/shims",
            "AppData/Roaming/npm",
            "AppData/Local/agy/bin",
            "AppData/Local/Programs/cursor/resources/app/bin",
            "AppData/Local/Programs/Microsoft VS Code/bin",
            "AppData/Local/Google/Cloud SDK/google-cloud-sdk/bin",
            "AppData/Local/Programs/Python/Python313/Scripts",
            ".venv/Scripts",
        ] {
            dirs.push(h.join(rel));
        }
    }
    for fixed in [
        r"E:\Developer Box\Scripts",
        r"E:\Developer Box\Node\npm-global",
        r"E:\Developer Box\Terraform",
        r"E:\Developer Box\Go\bin",
        r"E:\Developer Box\Deno\bin",
        r"E:\Developer Box\Flutter\bin",
        r"E:\Developer Box\Python\pipx\bin",
        r"C:\Program Files\Git\cmd",
        r"C:\Program Files\GitHub CLI",
        r"C:\Program Files\Docker\Docker\resources\bin",
    ] {
        dirs.push(PathBuf::from(fixed));
    }
    dirs
}

/// Locate a binary in `PATH` or known local engineering install directories.
#[must_use]
pub fn find_cli(name: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ".ps1", ""]
    } else {
        &[""]
    };
    for dir in candidate_bin_dirs() {
        for ext in exts {
            let p = dir.join(format!("{name}{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

const KNOWN_TOOLS: &[(&str, &str, &str)] = &[
    ("claude", "ai_agents", "Coding Agent runner + MCP client"),
    ("codex", "ai_agents", "Coding Agent runner + MCP client"),
    ("grok", "ai_agents", "Coding Agent runner + MCP client"),
    ("hermes", "ai_agents", "Coding Agent runner + MCP client"),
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

    let agent_configs = check_agent_config_statuses();
    LocalToolchainReport {
        total_found,
        tools_by_category: by_cat,
        agent_configs,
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
            let exists = p.is_file();
            let specter_registered = exists
                && std::fs::read_to_string(&p)
                    .map(|raw| raw.contains("\"specter\"") || raw.contains("[mcp_servers.specter]") || raw.contains("  specter:"))
                    .unwrap_or(false);
            AgentConfigStatus {
                client: client.to_string(),
                config_path: path,
                exists,
                specter_registered,
            }
        })
        .collect()
}

/// Runs installed local security CLIs against `repo_path` and normalizes JSON results.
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
        match Command::new(&exe)
            .args(&args)
            .current_dir(&canonical)
            .stdin(Stdio::null())
            .output()
        {
            Ok(out) => {
                let raw = String::from_utf8_lossy(&out.stdout);
                let parsed = parse_scanner_json(&tool, &raw);
                let count = parsed.len();
                findings.extend(parsed);
                statuses.push(ToolExecutionStatus {
                    tool,
                    status: "ok".into(),
                    findings_count: count,
                    duration_ms: start.elapsed().as_millis() as u64,
                    note: format!("exit={}", out.status.code().unwrap_or(-1)),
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
