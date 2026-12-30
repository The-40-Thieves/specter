//! Read-only local engineering CLI / AI agent discovery and strict MCP config validation.
//! Security scanner execution lives in `scanner_bridge.rs` (re-exported here for compatibility).

pub use crate::scanner_bridge::{
    NormalizedSecurityFinding, SecurityScanSuiteResult, ToolExecutionStatus,
    run_local_security_scanners,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use specter_core::exec::find_cli;
use specter_core::strip_jsonc_comments;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

const KNOWN_TOOLS: &[(&str, &str, &str)] = &[
    ("claude", "ai_agents", "Coding Agent runner + MCP client"),
    ("codex", "ai_agents", "Coding Agent runner + MCP client"),
    ("grok", "ai_agents", "Coding Agent runner + MCP client"),
    ("hermes", "ai_agents", "Coding Agent runner + MCP client"),
    (
        "opencode",
        "ai_agents",
        "OpenCode AI coding agent + MCP client",
    ),
    (
        "gemini",
        "ai_agents",
        "Coding Agent runner (CLI + ACP) + MCP client",
    ),
    ("agy", "ai_agents", "Antigravity IDE CLI + MCP plugin host"),
    ("cursor", "ai_agents", "IDE + MCP client"),
    ("code", "ai_agents", "VS Code IDE + MCP client"),
    (
        "trivy",
        "security_scanners",
        "Container/FS/CVE scanner bridge",
    ),
    (
        "gitleaks",
        "security_scanners",
        "Secret leak scanner bridge",
    ),
    (
        "osv-scanner",
        "security_scanners",
        "Open-source CVE scanner bridge",
    ),
    ("bandit", "security_scanners", "Python SAST scanner bridge"),
    (
        "cargo-audit",
        "security_scanners",
        "Rust crate advisory scanner bridge",
    ),
    (
        "semgrep",
        "security_scanners",
        "Polyglot SAST scanner bridge",
    ),
    ("grype", "security_scanners", "SBOM vulnerability scanner"),
    (
        "graphify",
        "code_intelligence",
        "Code graph intelligence bridge",
    ),
    ("d2", "code_intelligence", "Architecture diagram rendering"),
    ("dot", "code_intelligence", "Graphviz diagram rendering"),
    ("axe", "quality_linters", "WCAG 2.2 accessibility auditing"),
    (
        "html-validate",
        "quality_linters",
        "HTML standards validation",
    ),
    (
        "design.md",
        "quality_linters",
        "Design token specification check",
    ),
    ("ruff", "quality_linters", "Python lint & format gate"),
    ("mypy", "quality_linters", "Python strict typecheck gate"),
    (
        "basedpyright",
        "quality_linters",
        "Python language server gate",
    ),
    ("pytest", "quality_linters", "Python test gate"),
    ("biome", "quality_linters", "TS/JS lint & format gate"),
    ("eslint", "quality_linters", "TS/JS lint gate"),
    ("prettier", "quality_linters", "Formatter gate"),
    ("tsc", "quality_linters", "TypeScript compiler gate"),
    ("playwright", "quality_linters", "Browser E2E QA gate"),
    (
        "git",
        "vcs_pm",
        "Source control, co-change, commit provenance",
    ),
    ("gh", "vcs_pm", "GitHub PR/repo automation"),
    ("mcpvault", "vcs_pm", "Local secret vault integration"),
    (
        "reliquary-tc",
        "vcs_pm",
        "Provenance & credential pattern peer",
    ),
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
    (
        "docker",
        "containers_k8s",
        "Container build & local PG17 runtime",
    ),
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
#[tracing::instrument(level = "debug", skip_all)]
pub fn discover_local_toolchain() -> LocalToolchainReport {
    let mut by_cat: BTreeMap<String, Vec<DiscoveredTool>> = BTreeMap::new();
    let mut total_found = 0usize;
    for (name, cat, role) in KNOWN_TOOLS {
        if let Some(p) = find_cli(name) {
            total_found += 1;
            by_cat
                .entry((*cat).to_string())
                .or_default()
                .push(DiscoveredTool {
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
        "jsonc" => match serde_json::from_str::<Value>(&strip_jsonc_comments(raw)) {
            Ok(doc) => {
                let reg = doc.pointer("/mcp/specter").is_some()
                    || doc.pointer("/mcpServers/specter").is_some();
                (true, None, reg)
            }
            Err(e) => (false, Some(format!("JSONC parse error: {e}")), false),
        },
        "toml" => (true, None, raw.contains("[mcp_servers.specter]")),
        "yaml" | "yml" => {
            if raw.lines().any(|l| l.starts_with('\t')) {
                return (
                    false,
                    Some("YAML syntax error: tab indentation".into()),
                    false,
                );
            }
            let in_hermes = raw
                .lines()
                .skip_while(|l| l.trim() != "mcp_servers:")
                .skip(1)
                .take_while(|l| l.is_empty() || l.starts_with(' '))
                .any(|l| l.trim() == "specter:");
            let in_continue = raw
                .lines()
                .skip_while(|l| l.trim() != "mcpServers:")
                .skip(1)
                .take_while(|l| {
                    l.is_empty() || l.starts_with(' ') || l.trim_start().starts_with('-')
                })
                .any(|l| {
                    let t = l.trim().trim_start_matches('-').trim();
                    matches!(t, "name: specter" | "name: \"specter\"" | "name: 'specter'")
                });
            (true, None, in_hermes || in_continue)
        }
        _ => (true, None, raw.contains("specter")),
    }
}

#[tracing::instrument(level = "debug", skip_all)]
fn check_agent_config_statuses() -> Vec<AgentConfigStatus> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let localapp = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let candidates = [
        ("claude-code", format!(r"{home}\.claude.json")),
        (
            "claude-desktop",
            format!(r"{appdata}\Claude\claude_desktop_config.json"),
        ),
        ("codex", format!(r"{home}\.codex\config.toml")),
        ("grok", format!(r"{home}\.grok\config.toml")),
        ("hermes", format!(r"{localapp}\Hermes\config.yaml")),
        ("gemini", format!(r"{home}\.gemini\settings.json")),
        ("cursor", format!(r"{home}\.cursor\mcp.json")),
        ("vscode", format!(r"{appdata}\Code\User\mcp.json")),
        (
            "opencode",
            format!(r"{home}\.config\opencode\opencode.jsonc"),
        ),
        (
            "windsurf",
            format!(r"{home}\.codeium\windsurf\mcp_config.json"),
        ),
        (
            "antigravity",
            format!(r"{home}\.gemini\config\plugins\specter\mcp_config.json"),
        ),
        (
            "github-copilot",
            format!(r"{home}\.copilot\mcp-config.json"),
        ),
        ("kiro", format!(r"{home}\.kiro\settings\mcp.json")),
        (
            "continue",
            format!(r"{home}\.continue\mcpServers\specter.yaml"),
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn validates_continue_and_hermes_yaml_configs() {
        let continue_yaml = b"name: specter-mcp\nversion: 0.0.1\nschema: v1\nmcpServers:\n  - name: specter\n    command: specter.exe\n    args:\n      - mcp\n";
        let (v, e, reg) = validate_agent_config(Path::new("specter.yaml"), continue_yaml);
        assert!(v);
        assert!(e.is_none());
        assert!(reg);

        let hermes_yaml = b"mcp_servers:\n  specter:\n    command: specter.exe\n";
        let (vh, eh, regh) = validate_agent_config(Path::new("config.yaml"), hermes_yaml);
        assert!(vh);
        assert!(eh.is_none());
        assert!(regh);

        let bad_yaml = b"mcpServers:\n\t- name: specter\n";
        let (vb, eb, regb) = validate_agent_config(Path::new("specter.yaml"), bad_yaml);
        assert!(!vb);
        assert!(eb.unwrap().contains("tab"));
        assert!(!regb);
    }
}
