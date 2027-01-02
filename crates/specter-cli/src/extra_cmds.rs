//! Additional Specter CLI handlers: local toolchain scan, local security scanner bridge,
//! Knowledge Graph, SpecterVeil, Review Board, and Multi-Harness Coding Agent runner.

use anyhow::Result;
use specter_analyzer::{
    analyze_knowledge_graph, analyze_symbol_graph, builtin_refactoring_recipes,
    discover_local_toolchain, run_local_security_scanners, run_local_security_scanners_within,
    run_refactoring_recipe,
};
use specter_core::veil::{VeilMode, veil_process};
use specter_llm::{CodingAgentRequest, run_review_board};
use specter_mcp::dispatch::{Dispatch, project_id};
use std::path::Path;

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_tools_scan(format: &str) -> Result<()> {
    let report = discover_local_toolchain();
    if format == "json" {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "Specter Local Toolchain Scan — {} CLIs found",
        report.total_found
    );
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
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let has_env_roots = std::env::var("SPECTER_ALLOWED_WORKSPACES")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let res = if has_env_roots {
        run_local_security_scanners(path, &requested)
    } else {
        let canonical = std::fs::canonicalize(path)?;
        run_local_security_scanners_within(&canonical, std::slice::from_ref(&canonical), &requested)
    };
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

#[tracing::instrument(level = "trace", skip_all)]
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
        println!(
            "  {:.4}  blast={:<2} deg={:<2} {}",
            n.pagerank, n.blast_radius, n.degree, n.id
        );
    }
    println!("\n6 Architecture Rules:");
    for r in &report.architecture_rules {
        println!(
            "  [{}] {:<22} {} ({} hits)",
            r.status.to_uppercase(),
            r.rule_id,
            r.name,
            r.count
        );
    }
    Ok(())
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_veil(file: &Path, mode_str: &str) -> Result<()> {
    let raw = std::fs::read_to_string(file)?;
    let mode = VeilMode::parse(mode_str);
    let res = veil_process(&raw, mode);
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "action": res.action,
            "input_sha256": res.input_sha256,
            "output_sha256": res.output_sha256,
            "counts": res.counts,
            "transformed_preview": res.transformed.chars().take(400).collect::<String>(),
        }))?
    );
    Ok(())
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_review_board(artifact_json: &Path) -> Result<()> {
    let raw = std::fs::read_to_string(artifact_json)?;
    let val: serde_json::Value = serde_json::from_str(&raw)?;
    let stage = val
        .get("stage")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("architecture");
    let report = run_review_board(stage, &val);
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_symbols(path: &Path, format: &str) -> Result<()> {
    let report = analyze_symbol_graph(path);
    if format == "json" {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "Specter Symbol Graph — {} symbols, {} edges, scip_imported={} ({} scip symbols), {} dead candidates",
        report.symbol_count,
        report.edge_count,
        report.scip_imported,
        report.scip_symbols,
        report.dead_symbols.len()
    );
    for s in report.top_symbols.iter().take(12) {
        println!(
            "  blast={:<2} callers={:<2} callees={:<2} {:<10} {}:{} ({})",
            s.blast_radius, s.callers, s.callees, s.kind, s.file, s.line, s.name
        );
    }
    Ok(())
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_recipes_list() -> Result<()> {
    let recipes = builtin_refactoring_recipes();
    println!(
        "Specter Deterministic Refactoring Recipes ({})",
        recipes.len()
    );
    for r in recipes {
        let mark = if r.tool_installed { "READY" } else { "missing" };
        println!(
            "  {:<24} {:<10} [{:<7}] {}",
            r.id, r.language, mark, r.description
        );
    }
    Ok(())
}

#[tracing::instrument(level = "trace", skip_all)]
pub fn cmd_recipes_run(recipe_id: &str, path: &Path, execute: bool) -> Result<()> {
    let res = run_refactoring_recipe(path, recipe_id, !execute);
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[tracing::instrument(level = "trace", skip_all)]
pub async fn cmd_agent_run(
    runner: &str,
    story_code: &str,
    prompt: &str,
    repo: &Path,
    execute: bool,
    use_worktree: bool,
    verify: Option<&str>,
    auto_commit: bool,
    auto_pr: bool,
    acp_command: Option<&str>,
) -> Result<()> {
    let verify_cmd = verify
        .map(|s| s.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .filter(|v| !v.is_empty());
    let project = execute
        .then(project_id)
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let db = if execute {
        Some(specter_db::SpecterDb::connect(&std::env::var("DATABASE_URL")?, 2).await?)
    } else {
        None
    };
    let ctx = specter_core::TenantContext {
        org_id: specter_core::domain::PERSONAL_ORG_ID,
        actor_id: "local-cli".into(),
        actor_role: specter_core::Role::Owner,
    };
    let res = Dispatch {
        db: db.as_ref(),
        ctx: &ctx,
        project,
        mode: "cli",
    }
    .run(
        CodingAgentRequest {
            runner: runner.to_string(),
            story_code: story_code.to_string(),
            prompt: prompt.to_string(),
            repo_path: repo.display().to_string(),
            dry_run: !execute,
            use_worktree,
            verify_cmd,
            auto_commit,
            auto_pr,
            acp_command: acp_command.map(str::to_string),
        },
        None,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    anyhow::ensure!(
        !execute || (res.status == "succeeded" && res.verification_passed == Some(true)),
        "execution not verified"
    );
    Ok(())
}
