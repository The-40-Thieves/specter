//! Multi-Harness Coding Agent dispatcher supporting `claude`, `codex`, `grok`,
//! `hermes`, `gemini`, native **ACP** (`acp`, `opencode-acp`, `gemini-acp`,
//! `acp:<binary>`), and safe deterministic `mock` execution.
//!
//! Defaults to `dry_run = true`. Supports isolated **Git worktrees**, optional
//! verification commands, `[WO-XXX]` auto-commits, and optional `gh pr create`.

use crate::acp_runner::{AcpRunConfig, run_acp_session};
use crate::worktree::{
    commit_and_optional_pr, create_isolated_worktree, remove_isolated_worktree,
    run_verify_in_worktree,
};
use serde::{Deserialize, Serialize};
use specter_core::exec::{find_cli, run_command_with_timeout};
use specter_core::veil::{VeilMode, veil_process};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

const DEFAULT_AGENT_TIMEOUT_SECS: u64 = 180;

#[path = "recovery.rs"]
mod recovery;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodingAgentRequest {
    pub runner: String, // claude | codex | grok | hermes | gemini | acp | opencode-acp | gemini-acp | acp:<bin> | mock
    pub story_code: String,
    pub prompt: String,
    pub repo_path: String,
    pub dry_run: bool,
    #[serde(default)]
    pub use_worktree: bool,
    #[serde(default)]
    pub verify_cmd: Option<Vec<String>>,
    #[serde(default)]
    pub auto_commit: bool,
    #[serde(default)]
    pub auto_pr: bool,
    #[serde(default)]
    pub acp_command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodingAgentResult {
    pub runner: String,
    pub story_code: String,
    pub status: String, // dry_run | succeeded | failed | timeout | not_installed
    pub branch_name: String,
    pub commit_template: String,
    pub command_preview: Vec<String>,
    pub stdout_excerpt: String,
    pub stderr_excerpt: String,
    pub duration_ms: u64,
    #[serde(default)]
    pub worktree_path: Option<String>,
    /// Absolute path to the verified local recovery manifest, when available.
    #[serde(default)]
    pub recovery_path: Option<String>,
    #[serde(default)]
    pub commit_sha: Option<String>,
    #[serde(default)]
    pub pr_url: Option<String>,
    #[serde(default)]
    pub verification_passed: Option<bool>,
    #[serde(default)]
    pub acp_events_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrderBatchNode {
    pub code: String,
    pub depends_on: Vec<String>,
}

/// Compute topological execution layers for Sequential vs Parallel batch runs.
#[must_use]
#[tracing::instrument(level = "debug", skip_all)]
pub fn compute_batch_execution_layers(items: &[WorkOrderBatchNode]) -> Vec<Vec<String>> {
    let mut remaining: BTreeMap<String, HashSet<String>> = items
        .iter()
        .map(|i| (i.code.clone(), i.depends_on.iter().cloned().collect()))
        .collect();
    let mut done: HashSet<String> = HashSet::new();
    let mut layers: Vec<Vec<String>> = Vec::new();
    while !remaining.is_empty() {
        let ready: Vec<String> = remaining
            .iter()
            .filter(|(_, deps)| {
                deps.iter()
                    .all(|d| done.contains(d) || !remaining.contains_key(d))
            })
            .map(|(k, _)| k.clone())
            .collect();
        if ready.is_empty() {
            let mut rest: Vec<String> = remaining.keys().cloned().collect();
            rest.sort();
            layers.push(rest);
            break;
        }
        for code in &ready {
            remaining.remove(code);
            done.insert(code.clone());
        }
        layers.push(ready);
    }
    layers
}

fn resolve_acp_command(runner: &str, override_cmd: Option<&str>) -> Option<(String, Vec<String>)> {
    if let Some(custom) = override_cmd.filter(|s| !s.trim().is_empty()) {
        let mut parts = custom.split_whitespace();
        let bin = parts.next()?.to_string();
        let args = parts.map(str::to_string).collect();
        return Some((bin, args));
    }
    let lower = runner.trim().to_ascii_lowercase();
    if lower == "opencode-acp" || lower == "acp" {
        return Some(("opencode".into(), vec!["acp".into()]));
    }
    if lower == "gemini-acp" {
        return Some(("gemini".into(), vec!["--acp".into()]));
    }
    if let Some(rest) = lower.strip_prefix("acp:") {
        let mut parts = rest.split_whitespace();
        let bin = parts.next()?.to_string();
        let args = parts.map(str::to_string).collect();
        return Some((bin, args));
    }
    None
}

fn build_argv(runner: &str, governed_prompt: &str) -> (&'static str, Vec<String>) {
    match runner.to_ascii_lowercase().as_str() {
        "claude" => (
            "claude",
            vec![
                "-p".into(),
                governed_prompt.into(),
                "--output-format".into(),
                "json".into(),
            ],
        ),
        "codex" => ("codex", vec!["exec".into(), governed_prompt.into()]),
        "grok" => (
            "grok",
            vec![
                "--no-auto-update".into(),
                "-p".into(),
                governed_prompt.into(),
                "--output-format".into(),
                "json".into(),
            ],
        ),
        "hermes" => ("hermes", vec!["-z".into(), governed_prompt.into()]),
        "gemini" => (
            "gemini",
            vec![
                "-p".into(),
                governed_prompt.into(),
                "--output-format".into(),
                "json".into(),
            ],
        ),
        _ => ("mock", vec!["simulate".into(), governed_prompt.into()]),
    }
}

fn env_overrides_for(bin: &str) -> Vec<(&'static str, &'static str)> {
    if bin == "codex" {
        vec![("TERM", "xterm-256color")]
    } else {
        Vec::new()
    }
}

fn configured_timeout() -> Duration {
    let secs = std::env::var("SPECTER_AGENT_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&s| s > 0)
        .unwrap_or(DEFAULT_AGENT_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

/// Dispatch a governed Work Order task to a CLI harness or native ACP JSON-RPC agent.
#[must_use]
#[tracing::instrument(level = "debug", skip_all, fields(dry_run = req.dry_run))]
pub fn run_work_order_agent(req: &CodingAgentRequest) -> CodingAgentResult {
    let start = Instant::now();
    let safe_story = req.story_code.trim().to_ascii_uppercase().replace(' ', "-");
    let branch_name = format!("specter/wo-{}", safe_story.to_ascii_lowercase());
    let commit_template = format!(
        "[{safe_story}] Implement governed work order via {}",
        req.runner
    );

    let shielded = veil_process(&req.prompt, VeilMode::Reversible);
    let governed_prompt = format!(
        "Work Order: {safe_story}\nStay on the current branch. Do not commit, push or publish.\nFollow repository security and modularity standards (<600 LOC/file, no hardcoded secrets).\n\nTask:\n{}",
        shielded.transformed
    );

    let acp_spec = resolve_acp_command(&req.runner, req.acp_command.as_deref());
    let (bin, args, is_acp) = if let Some((ref cmd, ref aargs)) = acp_spec {
        (cmd.as_str(), aargs.clone(), true)
    } else {
        let (b, a) = build_argv(&req.runner, &governed_prompt);
        (b, a, false)
    };
    let mut command_preview = vec![bin.to_string()];
    command_preview.extend(args.iter().take(4).cloned());
    if is_acp {
        command_preview.push("(acp-jsonrpc-stdio)".into());
    }

    if req.dry_run || (!is_acp && bin == "mock") {
        return CodingAgentResult {
            runner: if is_acp {
                format!("acp:{bin}")
            } else {
                bin.to_string()
            },
            story_code: safe_story,
            status: "dry_run".into(),
            branch_name,
            commit_template,
            command_preview,
            stdout_excerpt: format!(
                "Dry-run preview generated (use_worktree={}, auto_commit={}, auto_pr={}). Pass dry_run=false / --execute to run live.",
                req.use_worktree, req.auto_commit, req.auto_pr
            ),
            stderr_excerpt: String::new(),
            duration_ms: start.elapsed().as_millis() as u64,
            worktree_path: None,
            recovery_path: None,
            commit_sha: None,
            pr_url: None,
            verification_passed: None,
            acp_events_count: 0,
        };
    }

    let repo_root = Path::new(&req.repo_path);
    let wt_handle = if req.use_worktree {
        match create_isolated_worktree(repo_root, &safe_story, "HEAD") {
            Ok(h) => Some(h),
            Err(e) => {
                return CodingAgentResult {
                    runner: bin.to_string(),
                    story_code: safe_story,
                    status: "failed".into(),
                    branch_name,
                    commit_template,
                    command_preview,
                    stdout_excerpt: String::new(),
                    stderr_excerpt: e,
                    duration_ms: start.elapsed().as_millis() as u64,
                    worktree_path: None,
                    recovery_path: None,
                    commit_sha: None,
                    pr_url: None,
                    verification_passed: None,
                    acp_events_count: 0,
                };
            }
        }
    } else {
        None
    };

    let cwd = wt_handle
        .as_ref()
        .map_or(repo_root, |h| h.worktree_path.as_path());
    let wt_path_str = wt_handle
        .as_ref()
        .map(|h| h.worktree_path.display().to_string());
    let timeout = configured_timeout();

    let (mut status, stdout_excerpt, mut stderr_excerpt, acp_events_count) = if is_acp {
        match run_acp_session(&AcpRunConfig {
            command: bin.to_string(),
            args,
            cwd: cwd.to_path_buf(),
            prompt: governed_prompt,
            timeout,
        }) {
            Ok(out) if out.timed_out => (
                "timeout".to_string(),
                out.text_output,
                format!("ACP exceeded {}s timeout", timeout.as_secs()),
                out.events_count,
            ),
            Ok(out) => (
                if out.success { "succeeded" } else { "failed" }.to_string(),
                out.text_output,
                out.stderr_excerpt,
                out.events_count,
            ),
            Err(e) => ("not_installed".to_string(), String::new(), e, 0),
        }
    } else if let Some(exe) = find_cli(bin) {
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let envs = env_overrides_for(bin);
        match run_command_with_timeout(&exe, &arg_refs, cwd, &envs, timeout) {
            Ok(out) if out.timed_out => (
                "timeout".to_string(),
                out.stdout.chars().take(1200).collect(),
                format!("coding agent exceeded {}s timeout", timeout.as_secs()),
                0,
            ),
            Ok(out) => (
                if out.success { "succeeded" } else { "failed" }.to_string(),
                out.stdout.chars().take(1200).collect(),
                out.stderr.chars().take(600).collect(),
                0,
            ),
            Err(e) => ("not_installed".to_string(), String::new(), e.to_string(), 0),
        }
    } else {
        (
            "not_installed".to_string(),
            String::new(),
            format!("CLI '{bin}' not found in PATH or known install directories"),
            0,
        )
    };

    let mut verification_passed = None;
    if status == "succeeded"
        && let Some(ref vcmd) = req.verify_cmd
        && !vcmd.is_empty()
    {
        match run_verify_in_worktree(cwd, vcmd) {
            Ok((ok, _)) => {
                verification_passed = Some(ok);
                if !ok {
                    tracing::warn!("worktree verification failed");
                    status = "failed".into();
                    stderr_excerpt = "verification failed".into();
                }
            }
            Err(_) => {
                verification_passed = Some(false);
                status = "failed".into();
                stderr_excerpt = "verification failed to run".into();
            }
        }
    }

    let (mut commit_sha, mut pr_url) = (None, None);
    let publish = status == "succeeded" && (req.auto_commit || req.auto_pr);
    let preflight = wt_handle
        .as_ref()
        .filter(|_| publish)
        .map(recovery::preflight)
        .transpose();
    if publish && preflight.is_ok() {
        let (sha, pr, _) = commit_and_optional_pr(
            cwd,
            &safe_story,
            req.prompt.lines().next().unwrap_or("Update"),
            req.auto_pr,
        );
        commit_sha = sha;
        pr_url = pr;
        if commit_sha.is_none() || (req.auto_pr && pr_url.is_none()) {
            status = "failed".into();
            stderr_excerpt = if commit_sha.is_none() {
                "commit failed"
            } else {
                "PR publication failed"
            }
            .into();
        }
    }

    let mut result = CodingAgentResult {
        runner: if is_acp {
            format!("acp:{bin}")
        } else {
            bin.to_string()
        },
        story_code: safe_story,
        status,
        branch_name,
        commit_template,
        command_preview,
        stdout_excerpt,
        stderr_excerpt,
        duration_ms: start.elapsed().as_millis() as u64,
        worktree_path: wt_path_str,
        recovery_path: None,
        commit_sha,
        pr_url,
        verification_passed,
        acp_events_count,
    };
    if let Some(handle) = wt_handle {
        result.branch_name.clone_from(&handle.branch_name);
        match preflight.and_then(|_| recovery::save(&handle, &result)) {
            Ok(path) => {
                result.recovery_path = Some(path);
                if remove_isolated_worktree(&handle).is_err() {
                    result.status = "failed".into();
                    tracing::error!("worktree cleanup failed after recovery");
                    result.stderr_excerpt =
                        "Worktree cleanup failed; recovery snapshot retained".into();
                }
            }
            Err(_) => {
                result.status = "failed".into();
                tracing::error!("recovery failed; isolated workspace retained");
                result.stderr_excerpt = "Recovery failed; worktree retained".into();
            }
        }
    }
    result.duration_ms = start.elapsed().as_millis() as u64;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_layers_sort_dependencies_cleanly() {
        let layers = compute_batch_execution_layers(&[
            WorkOrderBatchNode {
                code: "WO-003".into(),
                depends_on: vec!["WO-002".into()],
            },
            WorkOrderBatchNode {
                code: "WO-001".into(),
                depends_on: vec![],
            },
            WorkOrderBatchNode {
                code: "WO-002".into(),
                depends_on: vec!["WO-001".into()],
            },
        ]);
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0], vec!["WO-001"]);
        assert_eq!(layers[1], vec!["WO-002"]);
        assert_eq!(layers[2], vec!["WO-003"]);
    }

    #[test]
    fn build_argv_acp_and_codex_term_override() {
        let (_, a1) = build_argv("codex", "ship it");
        assert_eq!(a1[0], "exec");
        assert_eq!(env_overrides_for("codex"), vec![("TERM", "xterm-256color")]);
        assert_eq!(build_argv("hermes", "ship it").1[0], "-z");
        assert_eq!(build_argv("grok", "ship it").1[0], "--no-auto-update");
        assert_eq!(
            build_argv("gemini", "ship it"),
            (
                "gemini",
                vec![
                    "-p".into(),
                    "ship it".into(),
                    "--output-format".into(),
                    "json".into()
                ]
            )
        );
        assert_eq!(
            resolve_acp_command("opencode-acp", None),
            Some(("opencode".into(), vec!["acp".into()]))
        );
        assert_eq!(
            resolve_acp_command("gemini-acp", None),
            Some(("gemini".into(), vec!["--acp".into()]))
        );
        assert_eq!(
            resolve_acp_command("acp:my-agent --stdio", None),
            Some(("my-agent".into(), vec!["--stdio".into()]))
        );
    }

    #[test]
    fn dry_run_returns_preview() {
        let res = run_work_order_agent(&CodingAgentRequest {
            runner: "acp".into(),
            story_code: "wo-042".into(),
            prompt: "Add health check".into(),
            repo_path: ".".into(),
            dry_run: true,
            use_worktree: true,
            verify_cmd: None,
            auto_commit: true,
            auto_pr: false,
            acp_command: None,
        });
        assert_eq!(res.status, "dry_run");
        assert_eq!(res.runner, "acp:opencode");
        assert_eq!(res.story_code, "WO-042");
    }
}
