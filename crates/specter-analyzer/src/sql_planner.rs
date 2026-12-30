//! Database Migration Planner v1 powered by `sqlparser-rs`.
//! Parses multi-dialect SQL DDL (PostgreSQL, MySQL, T-SQL/MSSQL, Snowflake, SQLite, ANSI)
//! into a normalized SchemaGraph, flags breaking/dialect risks, and generates target
//! PostgreSQL 17 DDL + rollback DDL.

use serde::{Deserialize, Serialize};
use sqlparser::ast::{ColumnOption, DataType, Statement, TableConstraint};
use sqlparser::dialect::{
    AnsiDialect, Dialect, GenericDialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect,
    SQLiteDialect, SnowflakeDialect,
};
use sqlparser::parser::Parser;

#[derive(Debug, thiserror::Error)]
pub enum SqlPlannerError {
    #[error("SQL parse error ({dialect}): {message}")]
    Parse { dialect: String, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SqlDialectKind {
    Postgres,
    Mysql,
    Mssql,
    Snowflake,
    Sqlite,
    Ansi,
    Generic,
}

impl SqlDialectKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" | "pg" => Self::Postgres,
            "mysql" | "mariadb" => Self::Mysql,
            "mssql" | "tsql" | "sqlserver" | "sybase" => Self::Mssql,
            "snowflake" => Self::Snowflake,
            "sqlite" => Self::Sqlite,
            "ansi" => Self::Ansi,
            _ => Self::Generic,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
            Self::Mssql => "mssql",
            Self::Snowflake => "snowflake",
            Self::Sqlite => "sqlite",
            Self::Ansi => "ansi",
            Self::Generic => "generic",
        }
    }

    fn dialect_box(self) -> Box<dyn Dialect> {
        match self {
            Self::Postgres => Box::new(PostgreSqlDialect {}),
            Self::Mysql => Box::new(MySqlDialect {}),
            Self::Mssql => Box::new(MsSqlDialect {}),
            Self::Snowflake => Box::new(SnowflakeDialect {}),
            Self::Sqlite => Box::new(SQLiteDialect {}),
            Self::Ansi => Box::new(AnsiDialect {}),
            Self::Generic => Box::new(GenericDialect {}),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: String,
    pub source_type: String,
    pub target_pg_type: String,
    pub nullable: bool,
    pub primary_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableDef {
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub foreign_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaGraph {
    pub dialect: String,
    pub statement_count: usize,
    pub tables: Vec<TableDef>,
    pub dropped_objects: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationRisk {
    pub code: String,
    pub severity: String, // critical | high | medium | low | info
    pub object: String,
    pub message: String,
    pub recommendation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationPlanOutput {
    pub source_dialect: String,
    pub target_dialect: String,
    pub schema: SchemaGraph,
    pub risks: Vec<MigrationRisk>,
    pub generated_ddl: String,
    pub rollback_ddl: String,
    pub checklist: Vec<String>,
}

#[tracing::instrument(level = "debug", skip_all)]
pub fn plan_sql_migration(
    sql: &str,
    source_dialect: SqlDialectKind,
) -> Result<MigrationPlanOutput, SqlPlannerError> {
    let dialect = source_dialect.dialect_box();
    let statements =
        Parser::parse_sql(dialect.as_ref(), sql).map_err(|e| SqlPlannerError::Parse {
            dialect: source_dialect.as_str().to_string(),
            message: e.to_string(),
        })?;

    let mut tables = Vec::new();
    let mut dropped_objects = Vec::new();
    let mut risks = Vec::new();
    let mut pg_ddl = Vec::new();
    let mut rollback_ddl = Vec::new();

    for stmt in &statements {
        match stmt {
            Statement::CreateTable(ct) => {
                let table_name = ct.name.to_string().replace(['[', ']', '`', '"'], "");
                let mut columns = Vec::new();
                let mut fk_list = Vec::new();

                for col in &ct.columns {
                    let col_name = col.name.value.clone();
                    let src_type = col.data_type.to_string();
                    let (pg_type, mapped_risk) = map_type_to_postgres(&col.data_type, &src_type);
                    if let Some((code, msg, rec)) = mapped_risk {
                        risks.push(MigrationRisk {
                            code: code.into(),
                            severity: "medium".into(),
                            object: format!("{table_name}.{col_name}"),
                            message: msg,
                            recommendation: rec.into(),
                        });
                    }
                    let mut nullable = true;
                    let mut primary_key = false;
                    for opt in &col.options {
                        match &opt.option {
                            ColumnOption::NotNull => nullable = false,
                            ColumnOption::Unique { is_primary, .. } if *is_primary => {
                                primary_key = true;
                                nullable = false;
                            }
                            _ => {}
                        }
                    }
                    columns.push(ColumnDef {
                        name: col_name,
                        source_type: src_type,
                        target_pg_type: pg_type,
                        nullable,
                        primary_key,
                    });
                }

                for constraint in &ct.constraints {
                    match constraint {
                        TableConstraint::PrimaryKey {
                            columns: pk_cols, ..
                        } => {
                            for pkc in pk_cols {
                                if let Some(c) = columns.iter_mut().find(|c| c.name == pkc.value) {
                                    c.primary_key = true;
                                    c.nullable = false;
                                }
                            }
                        }
                        TableConstraint::ForeignKey {
                            foreign_table,
                            columns: fk_cols,
                            ..
                        } => {
                            let fk_col_names = fk_cols
                                .iter()
                                .map(|c| c.value.clone())
                                .collect::<Vec<_>>()
                                .join(", ");
                            let target =
                                foreign_table.to_string().replace(['[', ']', '`', '"'], "");
                            fk_list.push(format!("({fk_col_names}) -> {target}"));
                            risks.push(MigrationRisk {
                                code: "DB-FK-INDEX".into(),
                                severity: "low".into(),
                                object: format!("{table_name}({fk_col_names})"),
                                message: "Foreign key column should have a covering B-tree index in PostgreSQL.".into(),
                                recommendation: format!(
                                    "CREATE INDEX IF NOT EXISTS idx_{table_name}_{} ON {table_name} ({fk_col_names});",
                                    fk_col_names.replace(", ", "_")
                                ),
                            });
                        }
                        _ => {}
                    }
                }

                // Emit Postgres 17 DDL
                let col_defs: Vec<String> = columns
                    .iter()
                    .map(|c| {
                        let mut parts = vec![format!("\"{}\"", c.name), c.target_pg_type.clone()];
                        if c.primary_key {
                            parts.push("PRIMARY KEY".into());
                        } else if !c.nullable {
                            parts.push("NOT NULL".into());
                        }
                        parts.join(" ")
                    })
                    .collect();
                pg_ddl.push(format!(
                    "CREATE TABLE IF NOT EXISTS \"{table_name}\" (\n  {}\n);",
                    col_defs.join(",\n  ")
                ));
                rollback_ddl.push(format!("DROP TABLE IF EXISTS \"{table_name}\" CASCADE;"));

                tables.push(TableDef {
                    name: table_name,
                    columns,
                    foreign_keys: fk_list,
                });
            }
            Statement::Drop {
                names, object_type, ..
            } => {
                for n in names {
                    let obj = n.to_string();
                    dropped_objects.push(obj.clone());
                    risks.push(MigrationRisk {
                        code: "DB-DESTRUCTIVE-DROP".into(),
                        severity: "critical".into(),
                        object: obj,
                        message: format!("Destructive DROP {object_type} detected in migration script."),
                        recommendation: "Archive data and split destructive drops into a post-cutover cleanup migration.".into(),
                    });
                }
            }
            Statement::AlterTable {
                name, operations, ..
            } => {
                let tbl = name.to_string();
                for op in operations {
                    let op_str = op.to_string();
                    if op_str.to_ascii_uppercase().contains("DROP COLUMN") {
                        risks.push(MigrationRisk {
                            code: "DB-DROP-COLUMN".into(),
                            severity: "high".into(),
                            object: tbl.clone(),
                            message: format!(
                                "Potentially breaking ALTER TABLE operation: {op_str}"
                            ),
                            recommendation: "Use expand-and-contract pattern across two releases."
                                .into(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    let checklist = vec![
        "Verify generated PostgreSQL 17 DDL in an ephemeral Neon branch or local Docker schema.".into(),
        "Confirm type mappings for monetary, datetime/timezone, and identity/auto-increment columns.".into(),
        "Add covering indexes on all foreign key and RLS tenant_id columns.".into(),
        "Attach dry-run receipt and rollback DDL to Specter provenance ledger before production cutover.".into(),
    ];

    Ok(MigrationPlanOutput {
        source_dialect: source_dialect.as_str().to_string(),
        target_dialect: "postgres".to_string(),
        schema: SchemaGraph {
            dialect: source_dialect.as_str().to_string(),
            statement_count: statements.len(),
            tables,
            dropped_objects,
        },
        risks,
        generated_ddl: pg_ddl.join("\n\n"),
        rollback_ddl: rollback_ddl
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n"),
        checklist,
    })
}

fn map_type_to_postgres(
    dt: &DataType,
    raw: &str,
) -> (String, Option<(&'static str, String, &'static str)>) {
    let upper = raw.to_ascii_uppercase();
    if upper.contains("NVARCHAR") || upper.contains("NCHAR") {
        return (
            "TEXT".into(),
            Some((
                "DB-TYPE-NVARCHAR",
                format!("Mapped {raw} -> TEXT (UTF-8 native in PostgreSQL)."),
                "Verify max-length constraints via CHECK if business rules require bounds.",
            )),
        );
    }
    if upper.starts_with("DATETIME") || upper == "SMALLDATETIME" {
        return (
            "TIMESTAMPTZ".into(),
            Some((
                "DB-TYPE-DATETIME",
                format!("Mapped {raw} -> TIMESTAMPTZ to preserve timezone fidelity."),
                "Confirm source database timezone before backfilling historical rows.",
            )),
        );
    }
    if upper == "MONEY" || upper == "SMALLMONEY" {
        return (
            "NUMERIC(19,4)".into(),
            Some((
                "DB-TYPE-MONEY",
                format!("Mapped {raw} -> NUMERIC(19,4) for exact decimal precision."),
                "Avoid PostgreSQL native MONEY type due to locale sensitivity.",
            )),
        );
    }
    if upper == "BIT" {
        return ("BOOLEAN".into(), None);
    }
    if upper.starts_with("TINYINT") {
        return ("SMALLINT".into(), None);
    }
    if upper.contains("UNIQUEIDENTIFIER") {
        return ("UUID".into(), None);
    }
    if upper.contains("VARBINARY") || upper == "IMAGE" || upper == "BLOB" {
        return ("BYTEA".into(), None);
    }
    match dt {
        DataType::Int(_) | DataType::Integer(_) => ("INTEGER".into(), None),
        DataType::BigInt(_) => ("BIGINT".into(), None),
        DataType::Boolean => ("BOOLEAN".into(), None),
        DataType::Text => ("TEXT".into(), None),
        DataType::Uuid => ("UUID".into(), None),
        _ => (raw.to_string(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_mssql_ddl_and_flags_risks() {
        let sql = r#"
            CREATE TABLE Orders (
                OrderId UNIQUEIDENTIFIER PRIMARY KEY,
                CustomerName NVARCHAR(120) NOT NULL,
                TotalAmount MONEY NOT NULL,
                CreatedAt DATETIME NOT NULL,
                IsPaid BIT NOT NULL
            );
            DROP TABLE LegacyOrders;
        "#;
        let plan = plan_sql_migration(sql, SqlDialectKind::Mssql).unwrap();
        assert_eq!(plan.schema.tables.len(), 1);
        assert!(plan.generated_ddl.contains("UUID PRIMARY KEY"));
        assert!(plan.generated_ddl.contains("NUMERIC(19,4)"));
        assert!(plan.generated_ddl.contains("TIMESTAMPTZ"));
        assert!(plan.generated_ddl.contains("BOOLEAN"));
        assert!(
            plan.risks
                .iter()
                .any(|r| r.code == "DB-DESTRUCTIVE-DROP" && r.severity == "critical")
        );
    }
}
