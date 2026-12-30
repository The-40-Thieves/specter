//! Safe, backed-up `specter integrate status` and `specter integrate apply` helpers.
//! Supports all 14 MCP clients with BOM-free UTF-8 writes and timestamped backups:
//! JSON/JSONC (`claude-code`, `claude-desktop`, `cursor`, `vscode`, `opencode`,
//! `windsurf`, `gemini`, `antigravity`, `github-copilot`, `kiro`), TOML (`codex`,
//! `grok`), and YAML (`hermes`, `continue`).

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::{Value, json};
use specter_analyzer::discover_local_toolchain;
use std::path::{Path, PathBuf};

fn resolved_db_url() -> Option<String> {
    std::env::var("DATABASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
}

pub(crate) fn resolved_exe() -> String {
    if let Ok(cur) = std::env::current_exe() {
        let s = cur.to_string_lossy().replace('\\', "/");
        let file = cur.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if (file == "specter.exe" || file == "specter") && !s.contains("/deps/") {
            return s;
        }
    }
    "specter".to_string()
}

fn resolved_repo_root() -> PathBuf {
    if let Ok(cur) = std::env::current_exe()
        && let Some(root) = cur
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
        && (root.join("skills").is_dir() || root.join("apps").join("mcp-apps").is_dir())
    {
        return root.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn resolved_apps_dir() -> String {
    if let Ok(val) = std::env::var("SPECTER_MCP_APPS_DIR")
        && !val.trim().is_empty()
    {
        return val.replace('\\', "/");
    }
    resolved_repo_root()
        .join("apps")
        .join("mcp-apps")
        .join("dist")
        .to_string_lossy()
        .replace('\\', "/")
}

fn resolved_skills_dir() -> String {
    if let Ok(val) = std::env::var("SPECTER_SKILLS_DIR")
        && !val.trim().is_empty()
    {
        return val.replace('\\', "/");
    }
    resolved_repo_root()
        .join("skills")
        .to_string_lossy()
        .replace('\\', "/")
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_integrate_status() -> Result<()> {
    let report = discover_local_toolchain();
    println!("Specter Multi-Agent Integration Status");
    for c in &report.agent_configs {
        let state = if !c.exists {
            "missing"
        } else if !c.valid_syntax {
            "INVALID_SYNTAX"
        } else if c.specter_registered {
            "REGISTERED"
        } else {
            "not_registered"
        };
        if let Some(err) = &c.syntax_error {
            println!(
                "  {:<16} {:<16} {}  ({})",
                c.client, state, c.config_path, err
            );
        } else {
            println!("  {:<16} {:<16} {}", c.client, state, c.config_path);
        }
    }
    Ok(())
}

fn backup_file(path: &Path) -> Result<()> {
    if path.is_file() {
        let ts = Utc::now().format("%Y%m%d%H%M%S");
        let bak = PathBuf::from(format!("{}.bak-specter-{ts}", path.display()));
        std::fs::copy(path, &bak).with_context(|| format!("backing up {}", path.display()))?;
    }
    Ok(())
}

fn strip_bom(raw: &str) -> &str {
    raw.strip_prefix('\u{feff}').unwrap_or(raw)
}

fn merge_json_server(
    path: &Path,
    root_key: &str,
    entry: Value,
    is_jsonc: bool,
    dry_run: bool,
) -> Result<()> {
    let mut doc: Value = if path.is_file() {
        let raw_owned = std::fs::read_to_string(path)?;
        let raw = strip_bom(&raw_owned);
        let parsed_src = if is_jsonc {
            specter_core::strip_jsonc_comments(raw)
        } else {
            raw.to_string()
        };
        serde_json::from_str(&parsed_src)
            .with_context(|| format!("invalid JSON in {}", path.display()))?
    } else {
        json!({})
    };
    let obj = doc
        .as_object_mut()
        .context("config root is not a JSON object")?;
    let servers = obj.entry(root_key.to_string()).or_insert_with(|| json!({}));
    let smap = servers
        .as_object_mut()
        .with_context(|| format!("{root_key} is not a JSON object"))?;
    smap.insert("specter".into(), entry);
    if dry_run {
        println!(
            "[dry-run] would update {} ({root_key}.specter)",
            path.display()
        );
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    backup_file(path)?;
    // Rust `std::fs::write` writes raw UTF-8 with NO BOM.
    std::fs::write(path, format!("{}\n", serde_json::to_string_pretty(&doc)?))?;
    println!("Updated {} ({root_key}.specter)", path.display());
    Ok(())
}

fn merge_toml_server(
    path: &Path,
    exe: &str,
    apps_dir: &str,
    skills_dir: &str,
    db_url: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    let raw_owned = if path.is_file() {
        std::fs::read_to_string(path)?
    } else {
        String::new()
    };
    let raw = strip_bom(&raw_owned);
    if raw.contains("[mcp_servers.specter]") {
        println!("Already registered in {}", path.display());
        return Ok(());
    }
    if dry_run {
        println!(
            "[dry-run] would append [mcp_servers.specter] to {}",
            path.display()
        );
        return Ok(());
    }
    let db_line = db_url
        .map(|u| format!("DATABASE_URL = \"{u}\"\n"))
        .unwrap_or_default();
    let block = format!(
        "\n[mcp_servers.specter]\ncommand = \"{exe}\"\nargs = [\"mcp\"]\n\n[mcp_servers.specter.env]\n{db_line}SPECTER_MCP_APPS_DIR = \"{apps_dir}\"\nSPECTER_SKILLS_DIR = \"{skills_dir}\"\nSPECTER_PERSONAL_MODE = \"true\"\n"
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    backup_file(path)?;
    std::fs::write(path, format!("{raw}{block}"))?;
    println!("Updated {} ([mcp_servers.specter])", path.display());
    Ok(())
}

fn merge_hermes_yaml(
    path: &Path,
    exe: &str,
    apps_dir: &str,
    skills_dir: &str,
    db_url: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    if !path.is_file() {
        println!("Skipped {} (config file not found)", path.display());
        return Ok(());
    }
    let raw_owned = std::fs::read_to_string(path)?;
    let raw = strip_bom(&raw_owned);
    let already = raw
        .lines()
        .skip_while(|l| l.trim() != "mcp_servers:")
        .skip(1)
        .take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('\t'))
        .any(|l| l.trim() == "specter:");
    if already {
        println!("Already registered in {}", path.display());
        return Ok(());
    }
    if dry_run {
        println!(
            "[dry-run] would insert specter under mcp_servers: in {}",
            path.display()
        );
        return Ok(());
    }
    let db_line = db_url
        .map(|u| format!("      DATABASE_URL: \"{u}\"\n"))
        .unwrap_or_default();
    let block = format!(
        "  specter:\n    command: \"{exe}\"\n    args:\n      - \"mcp\"\n    env:\n{db_line}      SPECTER_MCP_APPS_DIR: \"{apps_dir}\"\n      SPECTER_SKILLS_DIR: \"{skills_dir}\"\n      SPECTER_PERSONAL_MODE: \"true\"\n"
    );
    let mut updated = String::new();
    let mut inserted = false;
    for line in raw.split_inclusive('\n') {
        updated.push_str(line);
        if !inserted && line.trim() == "mcp_servers:" {
            if !line.ends_with('\n') {
                updated.push('\n');
            }
            updated.push_str(&block);
            inserted = true;
        }
    }
    if !inserted {
        if !updated.ends_with('\n') && !updated.is_empty() {
            updated.push('\n');
        }
        updated.push_str("mcp_servers:\n");
        updated.push_str(&block);
    }
    backup_file(path)?;
    std::fs::write(path, updated)?;
    println!("Updated {} (mcp_servers.specter)", path.display());
    Ok(())
}

fn write_continue_yaml(
    path: &Path,
    exe: &str,
    apps_dir: &str,
    skills_dir: &str,
    db_url: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    if path.is_file() {
        let raw_owned = std::fs::read_to_string(path)?;
        let raw = strip_bom(&raw_owned);
        let already = raw.lines().any(|l| {
            let t = l.trim().trim_start_matches('-').trim();
            matches!(t, "name: specter" | "name: \"specter\"" | "name: 'specter'")
        });
        if already && !raw_owned.starts_with('\u{feff}') {
            println!("Already registered in {}", path.display());
            return Ok(());
        }
    }
    if dry_run {
        println!(
            "[dry-run] would write Continue MCP YAML at {}",
            path.display()
        );
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    backup_file(path)?;
    let db_line = db_url
        .map(|u| format!("      DATABASE_URL: \"{u}\"\n"))
        .unwrap_or_default();
    let content = format!(
        "name: specter-mcp\nversion: 0.0.1\nschema: v1\nmcpServers:\n  - name: specter\n    command: \"{exe}\"\n    args:\n      - mcp\n    env:\n{db_line}      SPECTER_MCP_APPS_DIR: \"{apps_dir}\"\n      SPECTER_SKILLS_DIR: \"{skills_dir}\"\n      SPECTER_PERSONAL_MODE: \"true\"\n"
    );
    std::fs::write(path, content)?;
    println!("Updated {} (Continue schema v1 mcpServers)", path.display());
    Ok(())
}

fn should_apply(client: Option<&str>, name: &str) -> bool {
    match client {
        None | Some("all") => true,
        Some(filter) => filter == name,
    }
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_integrate_apply(client: Option<&str>, dry_run: bool) -> Result<()> {
    let exe = resolved_exe();
    let apps_dir = resolved_apps_dir();
    let skills_dir = resolved_skills_dir();
    let db_url = resolved_db_url();
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let localapp = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let mut env_obj = json!({
        "SPECTER_MCP_APPS_DIR": apps_dir,
        "SPECTER_SKILLS_DIR": skills_dir,
        "SPECTER_PERSONAL_MODE": "true"
    });
    if let Some(ref u) = db_url
        && let Some(map) = env_obj.as_object_mut()
    {
        map.insert("DATABASE_URL".into(), json!(u));
    }
    let std_entry = json!({ "command": exe, "args": ["mcp"], "env": env_obj });
    let vscode_entry = json!({ "type": "stdio", "command": exe, "args": ["mcp"], "env": env_obj });
    let opencode_entry = json!({
        "type": "local",
        "command": [exe, "mcp"],
        "environment": env_obj,
        "enabled": true
    });

    let json_targets: &[(&str, PathBuf, &str, Value, bool)] = &[
        (
            "claude-code",
            PathBuf::from(format!(r"{home}\.claude.json")),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "claude-desktop",
            PathBuf::from(format!(r"{appdata}\Claude\claude_desktop_config.json")),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "cursor",
            PathBuf::from(format!(r"{home}\.cursor\mcp.json")),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "windsurf",
            PathBuf::from(format!(r"{home}\.codeium\windsurf\mcp_config.json")),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "gemini",
            PathBuf::from(format!(r"{home}\.gemini\settings.json")),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "vscode",
            PathBuf::from(format!(r"{appdata}\Code\User\mcp.json")),
            "servers",
            vscode_entry,
            false,
        ),
        (
            "opencode",
            PathBuf::from(format!(r"{home}\.config\opencode\opencode.jsonc")),
            "mcp",
            opencode_entry,
            true,
        ),
        (
            "antigravity",
            PathBuf::from(format!(
                r"{home}\.gemini\config\plugins\specter\mcp_config.json"
            )),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "github-copilot",
            PathBuf::from(format!(r"{home}\.copilot\mcp-config.json")),
            "mcpServers",
            std_entry.clone(),
            false,
        ),
        (
            "kiro",
            PathBuf::from(format!(r"{home}\.kiro\settings\mcp.json")),
            "mcpServers",
            std_entry,
            false,
        ),
    ];

    for (name, path, key, entry, is_jsonc) in json_targets {
        if !should_apply(client, name) {
            continue;
        }
        if let Err(e) = merge_json_server(path, key, entry.clone(), *is_jsonc, dry_run) {
            eprintln!("WARN skipped {name}: {e}");
        }
    }

    for (name, path) in [
        (
            "codex",
            PathBuf::from(format!(r"{home}\.codex\config.toml")),
        ),
        ("grok", PathBuf::from(format!(r"{home}\.grok\config.toml"))),
    ] {
        if !should_apply(client, name) {
            continue;
        }
        if let Err(e) = merge_toml_server(
            &path,
            &exe,
            &apps_dir,
            &skills_dir,
            db_url.as_deref(),
            dry_run,
        ) {
            eprintln!("WARN skipped {name}: {e}");
        }
    }

    if should_apply(client, "hermes") {
        let hermes_path = PathBuf::from(format!(r"{localapp}\Hermes\config.yaml"));
        if let Err(e) = merge_hermes_yaml(
            &hermes_path,
            &exe,
            &apps_dir,
            &skills_dir,
            db_url.as_deref(),
            dry_run,
        ) {
            eprintln!("WARN skipped hermes: {e}");
        }
    }

    if should_apply(client, "continue") {
        let continue_path = PathBuf::from(format!(r"{home}\.continue\mcpServers\specter.yaml"));
        if let Err(e) = write_continue_yaml(
            &continue_path,
            &exe,
            &apps_dir,
            &skills_dir,
            db_url.as_deref(),
            dry_run,
        ) {
            eprintln!("WARN skipped continue: {e}");
        }
    }
    Ok(())
}
