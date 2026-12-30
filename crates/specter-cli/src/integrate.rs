//! Safe, backed-up `specter integrate status` and `specter integrate apply` helpers.
//! Supports JSON-based MCP clients directly (`claude-desktop`, `cursor`, `vscode`,
//! `opencode`, `windsurf`, `gemini`, `antigravity`) and reports status for TOML/YAML
//! clients (`codex`, `grok`, `hermes`, `claude-code`).

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::{Value, json};
use specter_analyzer::discover_local_toolchain;
use std::path::{Path, PathBuf};

const DEFAULT_EXE: &str = "E:/Projects/specter/target/release/specter.exe";
const DEFAULT_APPS_DIR: &str = "E:/Projects/specter/apps/mcp-apps/dist";
const DEFAULT_DB_URL: &str = "postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter";

pub fn cmd_integrate_status() -> Result<()> {
    let report = discover_local_toolchain();
    println!("Specter Multi-Agent Integration Status");
    for c in &report.agent_configs {
        let state = if !c.exists {
            "missing"
        } else if c.specter_registered {
            "REGISTERED"
        } else {
            "not_registered"
        };
        println!("  {:<16} {:<16} {}", c.client, state, c.config_path);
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

fn merge_json_server(path: &Path, root_key: &str, entry: Value, dry_run: bool) -> Result<()> {
    let mut doc: Value = if path.is_file() {
        let raw = std::fs::read_to_string(path)?;
        serde_json::from_str(&raw).with_context(|| format!("invalid JSON in {}", path.display()))?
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
        println!("[dry-run] would update {} ({root_key}.specter)", path.display());
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    backup_file(path)?;
    std::fs::write(path, serde_json::to_string_pretty(&doc)?)?;
    println!("Updated {} ({root_key}.specter)", path.display());
    Ok(())
}

pub fn cmd_integrate_apply(client: Option<&str>, dry_run: bool) -> Result<()> {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let env_obj = json!({
        "DATABASE_URL": DEFAULT_DB_URL,
        "SPECTER_MCP_APPS_DIR": DEFAULT_APPS_DIR,
        "SPECTER_PERSONAL_MODE": "true"
    });
    let std_entry = json!({
        "command": DEFAULT_EXE,
        "args": ["mcp"],
        "env": env_obj
    });
    let vscode_entry = json!({
        "type": "stdio",
        "command": DEFAULT_EXE,
        "args": ["mcp"],
        "env": env_obj
    });
    let targets: &[(&str, PathBuf, &str, Value)] = &[
        ("claude-desktop", PathBuf::from(format!(r"{appdata}\Claude\claude_desktop_config.json")), "mcpServers", std_entry.clone()),
        ("cursor", PathBuf::from(format!(r"{home}\.cursor\mcp.json")), "mcpServers", std_entry.clone()),
        ("windsurf", PathBuf::from(format!(r"{home}\.codeium\windsurf\mcp_config.json")), "mcpServers", std_entry.clone()),
        ("gemini", PathBuf::from(format!(r"{home}\.gemini\settings.json")), "mcpServers", std_entry.clone()),
        ("vscode", PathBuf::from(format!(r"{appdata}\Code\User\mcp.json")), "servers", vscode_entry),
    ];

    for (name, path, key, entry) in targets {
        if let Some(filter) = client
            && filter != "all"
            && filter != *name
        {
            continue;
        }
        if let Err(e) = merge_json_server(path, key, entry.clone(), dry_run) {
            eprintln!("WARN skipped {name}: {e}");
        }
    }
    println!("For CLI-managed clients run: claude mcp add / codex mcp add / grok mcp add / hermes mcp add (or scripts/apply-agent-integrations.ps1).");
    Ok(())
}
