//! Multi-Harness Coding Agent dispatcher supporting `claude`, `codex`, `grok`,
//! `hermes`, and safe deterministic `mock` execution.
//!
//! Defaults to `dry_run = true` so callers inspect the exact branch name, governed
//! prompt, CLI argv preview, and `[WO-XXX]` commit template before executing live.

use serde::{Deserialize, Serialize};
use specter_core::veil::{VeilMode, veil_process};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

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
    pub status: String, // dry_run | succeeded | failed | not_installed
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

    let cwd = Path::new(&req.repo_path);
    match Command::new(bin)
        .args(&args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) => {
            let stdout_raw = String::from_utf8_lossy(&out.stdout);
            let stderr_raw = String::from_utf8_lossy(&out.stderr);
            let ok = out.status.success();
            CodingAgentResult {
                runner: bin.to_string(),
                story_code: safe_story,
                status: if ok { "succeeded" } else { "failed" }.into(),
                branch_name,
                commit_template,
                command_preview,
                stdout_excerpt: stdout_raw.chars().take(1200).collect(),
                stderr_excerpt: stderr_raw.chars().take(600).collect(),
                duration_ms: start.elapsed().as_millis() as u64,
            }
        }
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
}
