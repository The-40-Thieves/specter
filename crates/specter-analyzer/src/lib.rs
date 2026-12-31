//! Specter Analyzer: deterministic multi-language `tree-sitter` SpecterScore™
//! codebase assessment, PQC/NIST CSF 2.0, Code Knowledge Graph, local CLI scanner
//! bridge, and `sqlparser-rs` Database Migration Planner.

mod inventory;
pub mod knowledge_graph;
mod lang;
mod lock_evidence;
mod maintenance;
pub mod pqc_and_nist;
pub mod recipes;
pub mod repo_scan;
mod repo_scoring;
pub mod scanner_bridge;
pub mod score_types;
pub mod sql_pipeline;
pub mod sql_planner;
pub mod symbol_graph;
pub mod toolchain;

pub use knowledge_graph::{
    ArchitectureRuleResult, GraphEdge, GraphNode, KnowledgeGraphReport, SemanticDiffEntry,
    analyze_knowledge_graph, semantic_diff,
};
pub use pqc_and_nist::{compare_score_reports, render_score_report_html, scan_pqc_lines};
pub use recipes::{
    RecipeRunResult, RefactoringRecipe, builtin_refactoring_recipes, run_refactoring_recipe,
};
pub use repo_scan::{AnalyzerError, scan_repository};
pub use scanner_bridge::{
    NormalizedSecurityFinding, SecurityScanSuiteResult, ToolExecutionStatus,
    run_local_security_scanners, run_local_security_scanners_within,
};
pub use score_types::{
    DimensionScores, Finding, HealthDimensions, MaintenanceEvidence, NistCsfBreakdown, PqcFinding,
    QuickWin, RepoMetrics, ScoreComparison, ScoreRoadmap, SpecterScoreReport,
};
pub use sql_pipeline::{
    DbMigrationPipelineSummary, MigrationStageStatus, build_migration_pipeline_summary,
};
pub use sql_planner::{
    ColumnDef, MigrationPlanOutput, MigrationRisk, SchemaGraph, SqlDialectKind, SqlPlannerError,
    TableDef, plan_sql_migration, rehearsal_statements,
};
pub use symbol_graph::{SymbolEdge, SymbolGraphReport, SymbolNode, analyze_symbol_graph};
pub use toolchain::{
    AgentConfigStatus, DiscoveredTool, LocalToolchainReport, discover_local_toolchain, find_cli,
};
