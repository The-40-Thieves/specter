//! 6-stage guided Database Migration Pipeline wrapper over `sql_planner`.
//! Models Specter's `Overview -> Validate -> Discover -> Deploy & Migrate -> Report -> Complete`.

use crate::sql_planner::{
    MigrationPlanOutput, SqlDialectKind, SqlPlannerError, plan_sql_migration,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationStageStatus {
    pub stage: String,
    pub label: String,
    pub status: String, // ready | pass | warn | fail | pending
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbMigrationPipelineSummary {
    pub source_dialect: String,
    pub target_dialect: String,
    pub mode: String, // schema_only | full_migration
    pub compatibility_score: f32,
    pub object_inventory: serde_json::Value,
    pub stages: Vec<MigrationStageStatus>,
    pub recovery_actions: Vec<String>,
    pub plan: MigrationPlanOutput,
    pub markdown_report: String,
}

/// Produce a full 6-stage guided migration pipeline summary from raw SQL DDL.
pub fn build_migration_pipeline_summary(
    sql: &str,
    dialect: SqlDialectKind,
    mode: &str,
) -> Result<DbMigrationPipelineSummary, SqlPlannerError> {
    let plan = plan_sql_migration(sql, dialect)?;
    let high_risks = plan
        .risks
        .iter()
        .filter(|r| r.severity == "critical" || r.severity == "high")
        .count();
    let compat =
        (100.0 - (high_risks as f32 * 12.0) - (plan.risks.len() as f32 * 2.5)).clamp(15.0, 100.0);
    let cols: usize = plan.schema.tables.iter().map(|t| t.columns.len()).sum();
    let fks: usize = plan
        .schema
        .tables
        .iter()
        .map(|t| t.foreign_keys.len())
        .sum();

    let stages = vec![
        MigrationStageStatus {
            stage: "overview".into(),
            label: "Overview".into(),
            status: "pass".into(),
            detail: format!("{} -> PostgreSQL 17 ({mode})", plan.source_dialect),
        },
        MigrationStageStatus {
            stage: "validate".into(),
            label: "Validate".into(),
            status: if high_risks > 0 { "warn" } else { "pass" }.into(),
            detail: format!(
                "Parsed {} statements; {} risks flagged",
                plan.schema.statement_count,
                plan.risks.len()
            ),
        },
        MigrationStageStatus {
            stage: "discover".into(),
            label: "Discover".into(),
            status: "pass".into(),
            detail: format!(
                "{} tables, {} columns, {} foreign keys",
                plan.schema.tables.len(),
                cols,
                fks
            ),
        },
        MigrationStageStatus {
            stage: "deploy_migrate".into(),
            label: "Deploy & Migrate".into(),
            status: "ready".into(),
            detail: "Run rolled-back dry-run tx on specter_dryrun or ephemeral Neon branch.".into(),
        },
        MigrationStageStatus {
            stage: "report".into(),
            label: "Report".into(),
            status: "ready".into(),
            detail: format!("Compatibility score: {compat:.1}% — SQL & rollback bundles ready"),
        },
        MigrationStageStatus {
            stage: "complete".into(),
            label: "Complete".into(),
            status: "pending".into(),
            detail: "Awaiting approved cutover & checksum verification".into(),
        },
    ];

    let markdown_report = format!(
        "# Database Migration Report\n\n- **Source:** {}\n- **Target:** PostgreSQL 17\n- **Mode:** {}\n- **Compatibility Score:** {:.1}%\n- **Objects:** {} tables, {} columns, {} foreign keys\n- **Risks:** {}\n\n## Generated DDL\n```sql\n{}\n```\n\n## Rollback DDL\n```sql\n{}\n```\n",
        plan.source_dialect,
        mode,
        compat,
        plan.schema.tables.len(),
        cols,
        fks,
        plan.risks.len(),
        plan.generated_ddl,
        plan.rollback_ddl
    );

    Ok(DbMigrationPipelineSummary {
        source_dialect: plan.source_dialect.clone(),
        target_dialect: plan.target_dialect.clone(),
        mode: mode.to_string(),
        compatibility_score: (compat * 10.0).round() / 10.0,
        object_inventory: serde_json::json!({
            "tables": plan.schema.tables.len(),
            "columns": cols,
            "foreign_keys": fks,
            "dropped_objects": plan.schema.dropped_objects.len(),
        }),
        stages,
        recovery_actions: vec!["ai_remediation".into(), "retry".into(), "skip".into()],
        plan,
        markdown_report,
    })
}
