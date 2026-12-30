//! Multi-Harness Coding Agent dispatcher supporting `claude`, `codex`, `grok`,
//! `hermes`, and safe deterministic `mock` execution.
//!
//! Defaults to `dry_run = true` so callers inspect the exact branch name, governed
//! prompt, CLI argv preview, and `[WO-XXX]` commit template before executing live.
//! Resolves full CLI paths via `specter_core::exec::find_cli`, wraps Windows
//! `.cmd`/`.bat`/`.ps1` shims safely, enforces a bounded timeout, and overrides
//! `TERM=xterm-256color` for `codex` so Codex CLI does not abort on `TERM=dumb`.

use serde::{Deserialize, Serialize};
use specter_core::exec::{find_cli, run_command_with_timeout};
use specter_core::veil::{VeilMode, veil_process};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

const DEFAULT_AGENT_TIMEOUT_SECS: u64 = 180;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodingAgentRequest {
    pub runner: String, // claude | codex | grok | hermes | mock
    pub story_code: String,
    pub prompt: String,
    pub repo_path: String,
    pub dry_run: bool,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrderBatchNode {
    pub code: String,
    pub depends_on: Vec<String>,
}

/// Compute topological execution layers for Sequential vs Parallel batch runs.
#[must_use]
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
            .filter(|(_, deps)| deps.iter().all(|d| done.contains(d) || !remaining.contains_key(d)))
            .map(|(k, _)| k.clone())
            .collect();
        if ready.is_empty() {
            // Break cycle deterministically so batch planner always terminates.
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

fn build_argv(runner: &str, governed_prompt: &str) -> (&'static str, Vec<String>) {
    match runner.to_ascii_lowercase().as_str() {
        "claude" => ("claude", vec!["-p".into(), governed_prompt.into(), "--output-format".into(), "json".into()]),
        "codex" => ("codex", vec!["exec".into(), governed_prompt.into()]),
        "grok" => ("grok", vec!["--no-auto-update".into(), "-p".into(), governed_prompt.into(), "--output-format".into(), "json".into()]),
        "hermes" => ("hermes", vec!["-z".into(), governed_prompt.into()]),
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

/// Dispatch a governed Work Order task to the selected coding-agent harness.
#[must_use]
pub fn run_work_order_agent(req: &CodingAgentRequest) -> CodingAgentResult {
    let start = Instant::now();
    let safe_story = req.story_code.trim().to_ascii_uppercase().replace(' ', "-");
    let branch_name = format!("specter/wo-{}", safe_story.to_ascii_lowercase());
    let commit_template = format!("[{safe_story}] Implement governed work order via {}", req.runner);

    // Always pass prompt through SpecterVeil before handing to any coding agent.
    let shielded = veil_process(&req.prompt, VeilMode::Reversible);
    let governed_prompt = format!(
        "Work Order: {safe_story}\nBranch: {branch_name}\nCommit tag: [{safe_story}]\nFollow repository security and modularity standards (<600 LOC/file, no hardcoded secrets).\n\nTask:\n{}",
        shielded.transformed
    );

    let (bin, args) = build_argv(&req.runner, &governed_prompt);
    let mut command_preview = vec![bin.to_string()];
    command_preview.extend(args.iter().take(4).cloned());

    if req.dry_run || bin == "mock" {
        return CodingAgentResult {
            runner: bin.to_string(),
            story_code: safe_story,
            status: "dry_run".into(),
            branch_name,
            commit_template,
            command_preview,
            stdout_excerpt: "Dry-run preview generated. Pass dry_run=false (or CLI --execute) to run live.".into(),
            stderr_excerpt: String::new(),
            duration_ms: start.elapsed().as_millis() as u64,
        };
    }

    let Some(exe) = find_cli(bin) else {
        return CodingAgentResult {
            runner: bin.to_string(),
            story_code: safe_story,
            status: "not_installed".into(),
            branch_name,
            commit_template,
            command_preview,
            stdout_excerpt: String::new(),
            stderr_excerpt: format!("CLI '{bin}' not found in PATH or known install directories"),
            duration_ms: start.elapsed().as_millis() as u64,
        };
    };

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let envs = env_overrides_for(bin);
    let timeout = configured_timeout();
    let cwd = Path::new(&req.repo_path);

    match run_command_with_timeout(&exe, &arg_refs, cwd, &envs, timeout) {
        Ok(out) if out.timed_out => CodingAgentResult {
            runner: bin.to_string(),
            story_code: safe_story,
            status: "timeout".into(),
            branch_name,
            commit_template,
            command_preview,
            stdout_excerpt: out.stdout.chars().take(1200).collect(),
            stderr_excerpt: format!("coding agent exceeded {}s timeout", timeout.as_secs()),
            duration_ms: start.elapsed().as_millis() as u64,
        },
        Ok(out) => CodingAgentResult {
            runner: bin.to_string(),
            story_code: safe_story,
            status: if out.success { "succeeded" } else { "failed" }.into(),
            branch_name,
            commit_template,
            command_preview,
            stdout_excerpt: out.stdout.chars().take(1200).collect(),
            stderr_excerpt: out.stderr.chars().take(600).collect(),
            duration_ms: start.elapsed().as_millis() as u64,
        },
        Err(e) => CodingAgentResult {
            runner: bin.to_string(),
            story_code: safe_story,
            status: "not_installed".into(),
            branch_name,
            commit_template,
            command_preview,
            stdout_excerpt: String::new(),
            stderr_excerpt: e.to_string(),
            duration_ms: start.elapsed().as_millis() as u64,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_layers_sort_dependencies_cleanly() {
        let layers = compute_batch_execution_layers(&[
            WorkOrderBatchNode { code: "WO-003".into(), depends_on: vec!["WO-002".into()] },
            WorkOrderBatchNode { code: "WO-001".into(), depends_on: vec![] },
            WorkOrderBatchNode { code: "WO-002".into(), depends_on: vec!["WO-001".into()] },
        ]);
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0], vec!["WO-001"]);
        assert_eq!(layers[1], vec!["WO-002"]);
        assert_eq!(layers[2], vec!["WO-003"]);
    }

    #[test]
    fn build_argv_and_codex_term_override() {
        let (b1, a1) = build_argv("codex", "ship it");
        assert_eq!(b1, "codex");
        assert_eq!(a1[0], "exec");
        assert_eq!(env_overrides_for("codex"), vec![("TERM", "xterm-256color")]);

        let (b2, a2) = build_argv("hermes", "ship it");
        assert_eq!(b2, "hermes");
        assert_eq!(a2[0], "-z");

        let (b3, a3) = build_argv("grok", "ship it");
        assert_eq!(b3, "grok");
        assert_eq!(a3[0], "--no-auto-update");
    }

    #[test]
    fn dry_run_returns_preview() {
        let res = run_work_order_agent(&CodingAgentRequest {
            runner: "codex".into(),
            story_code: "wo-042".into(),
            prompt: "Add health check".into(),
            repo_path: ".".into(),
            dry_run: true,
        });
        assert_eq!(res.status, "dry_run");
        assert_eq!(res.story_code, "WO-042");
        assert_eq!(res.branch_name, "specter/wo-wo-042");
    }
}
