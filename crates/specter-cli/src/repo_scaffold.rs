//! Scaffolds BOM-free repository AI instructions (`init-repo`) and agent/git hooks (`hooks`).

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::json;
use std::path::{Path, PathBuf};

const CORE_INSTRUCTIONS: &str = "\
# Specter Governed Repository Instructions

This repository is managed with **Specter**, a spec-first AI software factory.

## Required Standards
- **Modularity:** Keep every source file strictly under 600 LOC.
- **Security:** Never hardcode secrets, tokens, or API keys. Pass explicit argv lists (no shell interpolation), parameterize all SQL, and validate file paths against traversal.
- **UTF-8 Hygiene:** Write JSON/YAML/TOML/Markdown config files as UTF-8 **without BOM** and Unix LF line endings.
- **Provenance:** Tag commits with `[WO-XXX]` or `[SPEC-XXX]` when implementing governed work orders or specs.

## Verification Gates
- Rust: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`
- Web / TS: `npm run typecheck:web` and `npm run build`
- Specter CLI: `specter scan .` and `specter graph .`
- Secrets: `gitleaks detect --no-git`

## MCP Integration
Prefer Specter MCP tools (`specter_scan_repo`, `specter_policy_evaluate`, `specter_verify_provenance`, `specter_get_app_context`) for quality gates, policy checks, and provenance verification.
";

fn write_if_missing_or_force(path: &Path, content: &str, force: bool) -> Result<bool> {
    if path.exists() && !force {
        println!(
            "Skipped {} (already exists; pass --force to overwrite)",
            path.display()
        );
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {}", parent.display()))?;
    }
    // `std::fs::write` emits raw UTF-8 with NO BOM.
    std::fs::write(path, content).with_context(|| format!("writing {}", path.display()))?;
    println!("Wrote {}", path.display());
    Ok(true)
}

fn backup_hook(path: &Path) -> Result<()> {
    if path.is_file() {
        let ts = Utc::now().format("%Y%m%d%H%M%S");
        let bak = PathBuf::from(format!("{}.bak-specter-{ts}", path.display()));
        std::fs::copy(path, &bak).with_context(|| format!("backing up {}", path.display()))?;
    }
    Ok(())
}

/// Scaffold BOM-free AI coding instruction files for 6 coding tools/editors.
#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_integrate_init_repo(dir: &Path, force: bool) -> Result<()> {
    let cursor_mdc = format!(
        "---\ndescription: Specter security, modularity, and provenance rules\nalwaysApply: true\n---\n\n{CORE_INSTRUCTIONS}"
    );
    let targets: [(&str, String); 6] = [
        ("AGENTS.md", CORE_INSTRUCTIONS.to_string()),
        (
            "CLAUDE.md",
            format!("# Claude Code Instructions\n\n{CORE_INSTRUCTIONS}"),
        ),
        (
            "GEMINI.md",
            format!("# Gemini CLI / Antigravity Instructions\n\n{CORE_INSTRUCTIONS}"),
        ),
        (".cursor/rules/specter.mdc", cursor_mdc),
        (
            ".github/copilot-instructions.md",
            CORE_INSTRUCTIONS.to_string(),
        ),
        (".windsurfrules", CORE_INSTRUCTIONS.to_string()),
    ];
    let mut written = 0usize;
    for (rel, content) in targets {
        if write_if_missing_or_force(&dir.join(rel), &content, force)? {
            written += 1;
        }
    }
    println!(
        "Initialized {written}/6 repository instruction files in {}",
        dir.display()
    );
    Ok(())
}

/// Scaffold `.specter/hooks/*.json` for Claude/Gemini/Copilot and install `.git/hooks/{pre-commit,post-commit}`.
#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_integrate_hooks(dir: &Path, server_url: &str, force: bool) -> Result<()> {
    let hooks_dir = dir.join(".specter").join("hooks");
    let claude_hooks = json!({
        "hooks": {
            "PreToolUse": [{
                "matcher": "Bash",
                "hooks": [{
                    "type": "command",
                    "command": "specter veil --mode reversible"
                }]
            }],
            "PostToolUse": [{
                "matcher": "Edit|Write",
                "hooks": [{
                    "type": "command",
                    "command": "echo '[specter] Remember to verify with specter scan . before commit'"
                }]
            }]
        }
    });
    let gemini_hooks = json!({
        "hooks": {
            "AfterTool": [{
                "matcher": "write_file|replace",
                "hooks": [{
                    "name": "specter-reminder",
                    "type": "command",
                    "command": "echo '[specter] Verify edits with specter scan . and cargo/npm checks'"
                }]
            }]
        }
    });
    let copilot_hooks = json!({
        "version": 1,
        "hooks": {
            "preCommit": [{
                "type": "command",
                "bash": "gitleaks protect --staged --no-banner --redact",
                "timeoutSec": 30
            }]
        }
    });

    for (name, doc) in [
        ("claude-hooks.json", claude_hooks),
        ("gemini-hooks.json", gemini_hooks),
        ("copilot-hooks.json", copilot_hooks),
    ] {
        write_if_missing_or_force(
            &hooks_dir.join(name),
            &format!("{}\n", serde_json::to_string_pretty(&doc)?),
            force,
        )?;
    }

    let git_hooks = dir.join(".git").join("hooks");
    if git_hooks.is_dir() {
        let pre_commit_path = git_hooks.join("pre-commit");
        let pre_commit = "\
#!/bin/sh
# Specter pre-commit secret guard (fast staged scan; skips gracefully if gitleaks missing)
if command -v gitleaks >/dev/null 2>&1; then
  gitleaks protect --staged --no-banner --redact || exit 1
fi
exit 0
";
        install_git_hook(&pre_commit_path, pre_commit, force)?;

        let post_commit_path = git_hooks.join("post-commit");
        let safe_server = server_url.trim_end_matches('/');
        let post_commit = format!(
            "#!/bin/sh\n\
# Specter non-blocking provenance trace hook (runs only when SPECTER_PROJECT_ID is set)\n\
if [ -n \"$SPECTER_PROJECT_ID\" ] && command -v specter >/dev/null 2>&1; then\n\
  MSG=$(git log -1 --pretty=%s 2>/dev/null || true)\n\
  TAG=$(printf '%s\\n' \"$MSG\" | sed -n 's/.*\\[\\(\\(WO\\|SPEC\\)-[0-9A-Za-z_-]*\\)\\].*/\\1/p' | head -n 1)\n\
  if [ -n \"$TAG\" ]; then\n\
    SHA=$(git rev-parse HEAD 2>/dev/null || true)\n\
    REPO=$(basename \"$(git rev-parse --show-toplevel 2>/dev/null || pwd)\")\n\
    specter trace ingest --project-id \"$SPECTER_PROJECT_ID\" --story-id \"$TAG\" --agent \"git-hook\" --session-id \"git-$SHA\" --repo \"$REPO\" --commit \"$SHA\" --server \"{safe_server}\" >/dev/null 2>&1 || true\n\
  fi\n\
fi\n\
exit 0\n"
        );
        install_git_hook(&post_commit_path, &post_commit, force)?;
    } else {
        println!(
            "No .git/hooks directory found under {}; skipped git hook install",
            dir.display()
        );
    }
    Ok(())
}

fn install_git_hook(path: &Path, content: &str, force: bool) -> Result<()> {
    if path.is_file() {
        let existing = std::fs::read_to_string(path).unwrap_or_default();
        if existing.contains("Specter ") && !force {
            println!(
                "Skipped {} (Specter hook already installed; pass --force to overwrite)",
                path.display()
            );
            return Ok(());
        }
        backup_hook(path)?;
    }
    std::fs::write(path, content).with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o700);
        std::fs::set_permissions(path, perms)?;
    }
    println!("Installed git hook {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(label: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("specter-scaffold-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("create temp workspace");
        p
    }

    #[test]
    fn init_repo_writes_bom_free_files_and_respects_force() {
        let root = temp_workspace("init");
        cmd_integrate_init_repo(&root, false).expect("init-repo succeeds");

        for rel in [
            "AGENTS.md",
            "CLAUDE.md",
            "GEMINI.md",
            ".cursor/rules/specter.mdc",
            ".github/copilot-instructions.md",
            ".windsurfrules",
        ] {
            let bytes = std::fs::read(root.join(rel)).expect("file exists");
            assert!(
                !bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
                "{rel} must be BOM-free"
            );
        }

        let sentinel = b"custom user rules\n";
        std::fs::write(root.join("AGENTS.md"), sentinel).expect("write sentinel");
        cmd_integrate_init_repo(&root, false).expect("init-repo skip succeeds");
        assert_eq!(std::fs::read(root.join("AGENTS.md")).unwrap(), sentinel);

        cmd_integrate_init_repo(&root, true).expect("init-repo force succeeds");
        assert!(
            std::fs::read_to_string(root.join("AGENTS.md"))
                .unwrap()
                .contains("Specter")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hooks_writes_configs_and_git_hooks_bom_free_lf() {
        let root = temp_workspace("hooks");
        std::fs::create_dir_all(root.join(".git").join("hooks")).expect("create git hooks");

        cmd_integrate_hooks(&root, "http://127.0.0.1:8080", false).expect("hooks succeeds");

        for name in [
            "claude-hooks.json",
            "gemini-hooks.json",
            "copilot-hooks.json",
        ] {
            let bytes =
                std::fs::read(root.join(".specter/hooks").join(name)).expect("hook json exists");
            assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
            let parsed: serde_json::Value = serde_json::from_slice(&bytes).expect("valid json");
            assert!(parsed.is_object());
        }
        for hk in ["pre-commit", "post-commit"] {
            let bytes = std::fs::read(root.join(".git/hooks").join(hk)).expect("git hook exists");
            assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
            assert!(!bytes.contains(&b'\r'), "{hk} must use LF endings");
            assert!(bytes.starts_with(b"#!/bin/sh\n"));
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
