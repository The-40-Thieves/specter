//! Single-binary Specter CLI (`specter`).

#![allow(clippy::print_stdout, clippy::print_stderr)]

mod extra_cmds;
mod integrate;
mod repo_scaffold;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde_json::json;
use specter_analyzer::{SqlDialectKind, plan_sql_migration, scan_repository};
use specter_core::{
    Ed25519Signer,
    provenance::{DsseEnvelope, verify_dsse_envelope},
};
use specter_mcp::{SpecterMcpState, serve_stdio};
use specter_policy::{builtin_policy_packs, evaluate_policies, load_policy_packs_from_dir};
use specter_server::{AppState, auth::AuthConfig, run_server};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Parser)]
#[command(
    name = "specter",
    version,
    about = "Enterprise spec-first AI software factory CLI"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Initialize a `.specter/` directory with config, Ed25519 keypair, and policy packs.
    Init {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
    },
    /// Run deterministic multi-language tree-sitter SpecterScore™ analysis locally.
    Scan {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value = "table")]
        format: String,
    },
    /// Evaluate JSON artifact payloads against Regorus (OPA Rego v1) policy packs.
    Policy {
        #[command(subcommand)]
        action: PolicyAction,
    },
    /// Parse multi-dialect SQL DDL and generate a PostgreSQL 17 migration blueprint.
    Db {
        #[command(subcommand)]
        action: DbAction,
    },
    /// Verify an Ed25519-signed DSSE provenance envelope offline.
    Verify {
        bundle_file: PathBuf,
        #[arg(long)]
        pubkey_hex: Option<String>,
    },
    /// Record agent-session to Git commit delivery provenance against a Specter server.
    Trace {
        #[command(subcommand)]
        action: TraceAction,
    },
    /// Run the Specter Axum API server.
    Serve {
        #[arg(long, env = "SPECTER_HOST", default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "SPECTER_PORT", default_value_t = 8080)]
        port: u16,
    },
    /// Run the Specter MCP server over stdio.
    Mcp,
    /// Read-only scan of installed local CLIs and AI agent MCP configs.
    Tools {
        #[command(subcommand)]
        action: ToolsAction,
    },
    /// Run installed local security scanners (trivy, gitleaks, osv-scanner, bandit, cargo-audit).
    SecurityScan {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        tools: Option<String>,
    },
    /// Build Code Knowledge Graph with PageRank, blast radius, and 6 Architecture Rules.
    Graph {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value = "table")]
        format: String,
    },
    /// Build Tree-sitter symbol-level call graph with blast radius, dead symbols, and SCIP JSON ingest.
    Symbols {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value = "table")]
        format: String,
    },
    /// List or execute deterministic AST refactoring recipes (clippy, ruff, biome, OpenRewrite).
    Recipes {
        #[command(subcommand)]
        action: RecipesAction,
    },
    /// Inspect a file through always-on SpecterVeil PII/secret protection.
    Veil {
        file: PathBuf,
        #[arg(long, default_value = "reversible")]
        mode: String,
    },
    /// Run the 4-persona Review Board plus Design-Time Security Agent on an artifact JSON.
    #[command(name = "review-board")]
    ReviewBoard { artifact_json: PathBuf },
    /// Preview or run a governed Work Order via claude, codex, grok, hermes, or mock.
    Agent {
        #[command(subcommand)]
        action: AgentAction,
    },
    /// Inspect or safely register Specter MCP across local AI coding agents and IDEs.
    Integrate {
        #[command(subcommand)]
        action: IntegrateAction,
    },
    /// Probe a running Specter HTTP health endpoint (exits 0 on HTTP 2xx, 1 otherwise).
    Healthcheck {
        #[arg(
            long,
            env = "SPECTER_HEALTH_URL",
            default_value = "http://127.0.0.1:8080/api/v1/health"
        )]
        url: String,
    },
}

#[derive(Debug, Subcommand)]
enum ToolsAction {
    Scan {
        #[arg(long, default_value = "table")]
        format: String,
    },
}

#[derive(Debug, Subcommand)]
enum RecipesAction {
    List,
    Run {
        recipe_id: String,
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value_t = false)]
        execute: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AgentAction {
    Run {
        #[arg(long)]
        runner: String,
        #[arg(long)]
        story: String,
        #[arg(long)]
        prompt: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value_t = false)]
        execute: bool,
        #[arg(long, default_value_t = false)]
        worktree: bool,
        #[arg(long)]
        verify: Option<String>,
        #[arg(long, default_value_t = false)]
        auto_commit: bool,
        #[arg(long, default_value_t = false)]
        auto_pr: bool,
        #[arg(long)]
        acp_command: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum IntegrateAction {
    Status,
    Apply {
        #[arg(long)]
        client: Option<String>,
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Scaffold BOM-free AI instruction files (AGENTS.md, CLAUDE.md, GEMINI.md, Cursor, Copilot, Windsurf).
    InitRepo {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Scaffold `.specter/hooks/*.json` and install backed-up `.git/hooks/{pre-commit,post-commit}`.
    Hooks {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        #[arg(
            long,
            env = "SPECTER_SERVER_URL",
            default_value = "http://127.0.0.1:8080"
        )]
        server: String,
        #[arg(long, default_value_t = false)]
        force: bool,
    },
}

#[derive(Debug, Subcommand)]
enum PolicyAction {
    Check {
        json_file: PathBuf,
        #[arg(long)]
        policy_dir: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum DbAction {
    Inspect {
        sql_file: PathBuf,
        #[arg(long, default_value = "postgres")]
        dialect: String,
    },
}

#[derive(Debug, Subcommand)]
enum TraceAction {
    Ingest {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        story_id: String,
        #[arg(long)]
        agent: String,
        #[arg(long)]
        session_id: String,
        #[arg(long)]
        repo: String,
        #[arg(long)]
        commit: String,
        #[arg(long)]
        file: Vec<String>,
        #[arg(
            long,
            env = "SPECTER_SERVER_URL",
            default_value = "http://127.0.0.1:8080"
        )]
        server: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    // Keep command output and the MCP stdio transport separate from diagnostics.
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=info".into()),
        )
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
        .with_writer(std::io::stderr);
    if std::env::var("SPECTER_LOG_FORMAT").as_deref() == Ok("json") {
        subscriber.json().init();
    } else {
        subscriber.init();
    }

    let cli = Cli::parse();
    match cli.command {
        Commands::Init { dir } => {
            let root = dir.join(".specter");
            std::fs::create_dir_all(root.join("keys"))?;
            std::fs::create_dir_all(root.join("policies"))?;
            let key_path = root.join("keys/ed25519.seed");
            let signer = Ed25519Signer::generate("specter-local-v1")?;
            if !key_path.exists() {
                std::fs::write(&key_path, signer.seed_hex())?;
            }
            let cfg_path = root.join("config.json");
            if !cfg_path.exists() {
                std::fs::write(
                    &cfg_path,
                    serde_json::to_string_pretty(&json!({
                        "schema_version": "1.0.0",
                        "ed25519_key_id": signer.key_id(),
                        "ed25519_pubkey_hex": signer.public_key_hex(),
                        "policy_packs": ["owasp_security", "nist_csf", "api_standards", "pipeline_governance"],
                        "server_url": "http://127.0.0.1:8080"
                    }))?,
                )?;
            }
            println!("Initialized Specter workspace at {}", root.display());
            println!("Public key (Ed25519): {}", signer.public_key_hex());
        }
        Commands::Scan { path, format } => {
            let report = scan_repository(&path)?;
            if format == "json" {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("SpecterScore™ — {}", report.repo_path);
                println!(
                    "Overall Score: {}  (NIST Grade: {})",
                    report.score_label(),
                    report.nist_grade
                );
                println!(
                    "Files: {}  Lines: {}  Tests: {}  Functions: {}  Avg Complexity: {:.1}",
                    report.metrics.files_scanned,
                    report.metrics.total_lines,
                    report.metrics.test_files,
                    report.metrics.function_count,
                    report.metrics.avg_branch_complexity
                );
                println!("\nDimensions:");
                println!(
                    "  Security Posture:   {:.1}",
                    report.dimensions.security_posture
                );
                println!("  Modularity:         {:.1}", report.dimensions.modularity);
                println!("  Complexity:         {:.1}", report.dimensions.complexity);
                println!(
                    "  Test Signals:       {:.1}",
                    report.dimensions.test_signals
                );
                println!(
                    "  Dependency Hygiene: {:.1}",
                    report.dimensions.dependency_hygiene
                );
                println!("  API Surface:        {:.1}", report.dimensions.api_surface);
                println!(
                    "  Observability:      {:.1}",
                    report.dimensions.observability
                );
                println!(
                    "  Maintainability:    {:.1}",
                    report.dimensions.maintainability
                );
                if !report.findings.is_empty() {
                    println!("\nTop Findings ({}):", report.findings.len());
                    for f in report.findings.iter().take(15) {
                        println!(
                            "  [{}] {} ({}:{}) — {}",
                            f.severity.to_uppercase(),
                            f.rule_id,
                            f.file,
                            f.line,
                            f.message
                        );
                    }
                }
            }
        }
        Commands::Policy {
            action:
                PolicyAction::Check {
                    json_file,
                    policy_dir,
                },
        } => {
            let raw = std::fs::read_to_string(&json_file)
                .with_context(|| format!("reading {}", json_file.display()))?;
            let input: serde_json::Value = serde_json::from_str(&raw)?;
            let packs = match policy_dir {
                Some(d) => load_policy_packs_from_dir(&d)?,
                None => builtin_policy_packs(),
            };
            let verdict = evaluate_policies(&packs, &input)?;
            println!("{}", serde_json::to_string_pretty(&verdict)?);
            if !verdict.passed {
                std::process::exit(1);
            }
        }
        Commands::Db {
            action: DbAction::Inspect { sql_file, dialect },
        } => {
            let sql = std::fs::read_to_string(&sql_file)
                .with_context(|| format!("reading {}", sql_file.display()))?;
            let plan = plan_sql_migration(&sql, SqlDialectKind::parse(&dialect))?;
            println!("{}", serde_json::to_string_pretty(&plan)?);
        }
        Commands::Verify {
            bundle_file,
            pubkey_hex,
        } => {
            let raw = std::fs::read_to_string(&bundle_file)?;
            let env: DsseEnvelope = serde_json::from_str(&raw)?;
            let stmt = verify_dsse_envelope(&env, pubkey_hex.as_deref())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "valid": true, "statement": stmt }))?
            );
        }
        Commands::Trace {
            action:
                TraceAction::Ingest {
                    project_id,
                    story_id,
                    agent,
                    session_id,
                    repo,
                    commit,
                    file,
                    server,
                },
        } => {
            let url = format!(
                "{}/api/v1/projects/{project_id}/provenance/commits",
                server.trim_end_matches('/')
            );
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()?;
            let resp = client
                .post(url)
                .json(&json!({
                    "story_id": story_id,
                    "agent_name": agent,
                    "external_session_id": session_id,
                    "repo_ref": repo,
                    "commit_sha": commit,
                    "files_touched": file,
                }))
                .send()
                .await?;
            let status = resp.status();
            let body: serde_json::Value = resp.json().await?;
            println!("{}", serde_json::to_string_pretty(&body)?);
            if !status.is_success() {
                std::process::exit(1);
            }
        }
        Commands::Serve { host, port } => {
            let db_url = std::env::var("DATABASE_URL")
                .context("DATABASE_URL must be set (see .env.example)")?;
            if let Ok(admin_url) = std::env::var("DATABASE_ADMIN_URL") {
                let admin_db = specter_db::SpecterDb::connect(&admin_url, 2).await?;
                let started = std::time::Instant::now();
                admin_db.run_migrations().await?;
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis(),
                    "applied portable Postgres migrations"
                );
            }
            let db = specter_db::SpecterDb::connect(&db_url, 16).await?;
            let signer = if let Ok(seed_hex) = std::env::var("SPECTER_ED25519_SEED_HEX") {
                let key_id = std::env::var("SPECTER_ED25519_KEY_ID")
                    .unwrap_or_else(|_| "specter-configured-v1".into());
                Ed25519Signer::from_seed_hex(key_id, &seed_hex)?
            } else {
                Ed25519Signer::generate("specter-ephemeral-v1")?
            };
            let llm = specter_llm::LlmRouter::new(specter_llm::LlmConfig::from_env())?;
            let vault = match std::env::var("SPECTER_VAULT_MASTER_KEY_HEX") {
                Ok(hex) => specter_core::TenantVault::from_master_hex(&hex)?,
                Err(_) => {
                    tracing::warn!("SPECTER_VAULT_MASTER_KEY_HEX unset; using ephemeral vault key");
                    specter_core::TenantVault::generate_ephemeral()?
                }
            };
            let state = AppState {
                db,
                auth: AuthConfig::from_env(),
                signer: Arc::new(signer),
                vault,
                llm,
                neon: specter_db::neon::NeonBranchClient::from_env(),
                github_webhook_secret: std::env::var("GITHUB_WEBHOOK_SECRET").ok(),
                linear_webhook_secret: std::env::var("LINEAR_WEBHOOK_SECRET").ok(),
            };
            let addr: SocketAddr = format!("{host}:{port}").parse()?;
            run_server(addr, state).await?;
        }
        Commands::Mcp => {
            let mut mcp_state = SpecterMcpState::standalone();
            if let Ok(db_url) = std::env::var("DATABASE_URL")
                && let Ok(db) = specter_db::SpecterDb::connect(&db_url, 4).await
            {
                mcp_state.db = Some(db);
            }
            serve_stdio(mcp_state)
                .await
                .map_err(|e| anyhow::anyhow!("MCP stdio error: {e}"))?;
        }
        Commands::Tools {
            action: ToolsAction::Scan { format },
        } => {
            extra_cmds::cmd_tools_scan(&format)?;
        }
        Commands::SecurityScan { path, tools } => {
            extra_cmds::cmd_security_scan(&path, tools.as_deref())?;
        }
        Commands::Graph { path, format } => {
            extra_cmds::cmd_graph(&path, &format)?;
        }
        Commands::Symbols { path, format } => {
            extra_cmds::cmd_symbols(&path, &format)?;
        }
        Commands::Recipes {
            action: RecipesAction::List,
        } => {
            extra_cmds::cmd_recipes_list()?;
        }
        Commands::Recipes {
            action:
                RecipesAction::Run {
                    recipe_id,
                    path,
                    execute,
                },
        } => {
            extra_cmds::cmd_recipes_run(&recipe_id, &path, execute)?;
        }
        Commands::Veil { file, mode } => {
            extra_cmds::cmd_veil(&file, &mode)?;
        }
        Commands::ReviewBoard { artifact_json } => {
            extra_cmds::cmd_review_board(&artifact_json)?;
        }
        Commands::Agent {
            action:
                AgentAction::Run {
                    runner,
                    story,
                    prompt,
                    repo,
                    execute,
                    worktree,
                    verify,
                    auto_commit,
                    auto_pr,
                    acp_command,
                },
        } => {
            extra_cmds::cmd_agent_run(
                &runner,
                &story,
                &prompt,
                &repo,
                execute,
                worktree,
                verify.as_deref(),
                auto_commit,
                auto_pr,
                acp_command.as_deref(),
            )
            .await?;
        }
        Commands::Integrate {
            action: IntegrateAction::Status,
        } => {
            integrate::cmd_integrate_status()?;
        }
        Commands::Integrate {
            action: IntegrateAction::Apply { client, dry_run },
        } => {
            integrate::cmd_integrate_apply(client.as_deref(), dry_run)?;
        }
        Commands::Integrate {
            action: IntegrateAction::InitRepo { dir, force },
        } => {
            repo_scaffold::cmd_integrate_init_repo(&dir, force)?;
        }
        Commands::Integrate {
            action: IntegrateAction::Hooks { dir, server, force },
        } => {
            repo_scaffold::cmd_integrate_hooks(&dir, &server, force)?;
        }
        Commands::Healthcheck { url } => {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(4))
                .build()?;
            match client.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => {}
                Ok(resp) => {
                    eprintln!("healthcheck failed: HTTP {} from {url}", resp.status());
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!("healthcheck failed: {e}");
                    std::process::exit(1);
                }
            }
        }
    }
    Ok(())
}
