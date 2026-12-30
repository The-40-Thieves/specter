//! Additional Specter CLI handlers: local toolchain scan, local security scanner bridge,
//! Knowledge Graph, SpecterVeil, Review Board, and Multi-Harness Coding Agent runner.

use anyhow::Result;
use specter_analyzer::{
    analyze_knowledge_graph, discover_local_toolchain, run_local_security_scanners,
};
use specter_core::veil::{VeilMode, veil_process};
use specter_llm::{CodingAgentRequest, run_review_board, run_work_order_agent};
use std::path::Path;

pub fn cmd_tools_scan(format: &str) -> Result<()> {
    let report = discover_local_toolchain();
    if format == "json" {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!("Specter Local Toolchain Scan — {} CLIs found", report.total_found);
    for (cat, list) in &report.tools_by_category {
        println!("\n[{cat}] ({})", list.len());
        for t in list {
            println!("  {:<14} {}  ({})", t.name, t.integration_role, t.path);
        }
    }
    println!("\n[agent_configs]");
    for c in &report.agent_configs {
        let state = if !c.exists {
            "not found"
        } else if c.specter_registered {
            "REGISTERED"
        } else {
            "exists (unregistered)"
        };
        println!("  {:<16} {:<24} {}", c.client, state, c.config_path);
    }
    Ok(())
}

pub fn cmd_security_scan(path: &Path, tools_csv: Option<&str>) -> Result<()> {
    let requested: Vec<String> = tools_csv
        .map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();
    let res = run_local_security_scanners(path, &requested);
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

pub fn cmd_graph(path: &Path, format: &str) -> Result<()> {
    let report = analyze_knowledge_graph(path);
    if format == "json" {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "Specter Knowledge Graph — {} nodes, {} edges, {} clones, {} co-changes",
        report.node_count,
        report.edge_count,
        report.clones.len(),
        report.co_changes.len()
    );
    println!("\nTop PageRank Nodes:");
    for n in report.top_nodes.iter().take(10) {
        println!("  {:.4}  blast={:<2} deg={:<2} {}", n.pagerank, n.blast_radius, n.degree, n.id);
    }
    println!("\n6 Architecture Rules:");
    for r in &report.architecture_rules {
        println!("  [{}] {:<22} {} ({} hits)", r.status.to_uppercase(), r.rule_id, r.name, r.count);
    }
    Ok(())
}

pub fn cmd_veil(file: &Path, mode_str: &str) -> Result<()> {
    let raw = std::fs::read_to_string(file)?;
    let mode = VeilMode::parse(mode_str);
    let res = veil_process(&raw, mode);
    println!("{}", serde_json::to_string_pretty(&serde_json::json!({
        "action": res.action,
        "input_sha256": res.input_sha256,
        "output_sha256": res.output_sha256,
        "counts": res.counts,
        "transformed_preview": res.transformed.chars().take(400).collect::<String>(),
    }))?);
    Ok(())
}

pub fn cmd_review_board(artifact_json: &Path) -> Result<()> {
    let raw = std::fs::read_to_string(artifact_json)?;
    let val: serde_json::Value = serde_json::from_str(&raw)?;
    let stage = val.get("stage").and_then(serde_json::Value::as_str).unwrap_or("architecture");
    let report = run_review_board(stage, &val);
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

pub fn cmd_agent_run(
    runner: &str,
    story_code: &str,
    prompt: &str,
    repo: &Path,
    execute: bool,
) -> Result<()> {
    let res = run_work_order_agent(&CodingAgentRequest {
        runner: runner.to_string(),
        story_code: story_code.to_string(),
        prompt: prompt.to_string(),
        repo_path: repo.display().to_string(),
        dry_run: !execute,
    });
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}
