//! Built-in **28 Modernization Templates** and **9 Industry Compliance Frameworks**
//! (plus general security/privacy frameworks and coverage-band scoring).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct ModernizationTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub source_stack: &'static str,
    pub target_stack: &'static str,
    pub strategy: &'static str,
    pub object_mappings: &'static [&'static str],
    pub quality_gates: &'static [&'static str],
    pub prompt_overlay: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndustryFramework {
    pub id: &'static str,
    pub name: &'static str,
    pub industry: &'static str,
    pub standards: &'static [&'static str],
    pub required_controls: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameworkCoverage {
    pub framework_id: String,
    pub name: String,
    pub industry: String,
    pub coverage_pct: u32,
    pub band: String,
    pub matched_controls: Vec<String>,
    pub missing_controls: Vec<String>,
}

/// Returns all 28 built-in Specter modernization templates.
#[must_use]
pub fn builtin_modernization_templates() -> Vec<ModernizationTemplate> {
    vec![
        // Mainframe (4)
        ModernizationTemplate {
            id: "mf-cobol-springboot",
            name: "COBOL/CICS to Spring Boot 3",
            category: "Mainframe",
            source_stack: "COBOL / CICS / VSAM",
            target_stack: "Java 21 / Spring Boot 3 / PostgreSQL 17",
            strategy: "strangler_fig",
            object_mappings: &[
                "COMP-3 -> BigDecimal",
                "PIC X(n) -> VARCHAR(n)",
                "VSAM KSDS -> PG17 Indexed Table",
                "CICS COMMAREA -> REST DTO",
            ],
            quality_gates: &[
                "dual-run parity test",
                "decimal rounding verification",
                "OWASP API gate",
            ],
            prompt_overlay: "Preserve exact decimal precision using BigDecimal and isolate transactional boundaries matching CICS SYNCPOINT.",
        },
        ModernizationTemplate {
            id: "mf-jcl-temporal",
            name: "JCL Batch Jobs to Temporal / Airflow",
            category: "Mainframe",
            source_stack: "IBM JCL / Sort / FTP",
            target_stack: "Temporal Workflows / Python 3.13 / Object Storage",
            strategy: "parallel_migration",
            object_mappings: &[
                "JOB/EXEC -> Workflow/Activity",
                "DD DSN -> S3/GCS URI",
                "COND CODE -> Retry Policy",
            ],
            quality_gates: &[
                "idempotency check",
                "dead-letter recovery",
                "SLA timing parity",
            ],
            prompt_overlay: "Convert JCL step dependencies into explicit DAG activities with deterministic retries and checkpointing.",
        },
        ModernizationTemplate {
            id: "mf-db2-pg17",
            name: "IBM DB2 z/OS to PostgreSQL 17",
            category: "Mainframe",
            source_stack: "DB2 z/OS",
            target_stack: "PostgreSQL 17",
            strategy: "schema_first",
            object_mappings: &[
                "BLOB/CLOB -> BYTEA/TEXT",
                "TIMESTAMP(6) -> TIMESTAMPTZ",
                "WITH UR -> READ COMMITTED",
            ],
            quality_gates: &[
                "row-count reconciliation",
                "checksum parity",
                "explain plan regression",
            ],
            prompt_overlay: "Replace DB2 isolation hints and sequences with idiomatic PostgreSQL 17 SQL and RLS policies.",
        },
        ModernizationTemplate {
            id: "mf-pli-rust",
            name: "PL/I Core Engine to Rust",
            category: "Mainframe",
            source_stack: "PL/I",
            target_stack: "Rust (Tokio / Axum)",
            strategy: "incremental_rewrite",
            object_mappings: &[
                "FIXED DEC -> rust_decimal",
                "ON ERROR -> Result<T, E>",
                "BASED POINTER -> Owned/Arc",
            ],
            quality_gates: &[
                "golden-master diff",
                "property-based fuzzing",
                "memory safety audit",
            ],
            prompt_overlay: "Port computational kernels to safe, zero-unwrap Rust verified against golden-master outputs.",
        },
        // Frontend (4)
        ModernizationTemplate {
            id: "fe-angularjs-nextjs",
            name: "AngularJS 1.x to Next.js 15",
            category: "Frontend",
            source_stack: "AngularJS 1.x",
            target_stack: "Next.js 15 / React 19 / TypeScript",
            strategy: "strangler_fig",
            object_mappings: &[
                "$scope -> React State/Hooks",
                "Directive -> Component",
                "$http -> Typed Fetch/TanStack Query",
            ],
            quality_gates: &[
                "WCAG 2.2 AA check",
                "Playwright E2E parity",
                "CLS/LCP budget",
            ],
            prompt_overlay: "Adopt App Router Server Components where static and enforce strict TypeScript + Zod contracts.",
        },
        ModernizationTemplate {
            id: "fe-jquery-react19",
            name: "jQuery Multi-Page App to React 19",
            category: "Frontend",
            source_stack: "jQuery / Server Templates",
            target_stack: "React 19 / Vite / TypeScript",
            strategy: "incremental_rewrite",
            object_mappings: &[
                "$.ajax -> Typed API Client",
                "DOM selectors -> Declarative JSX",
                "Plugins -> Accessible Components",
            ],
            quality_gates: &["XSS audit", "keyboard navigation", "bundle size cap"],
            prompt_overlay: "Eliminate imperative DOM mutation and innerHTML sinks; enforce declarative accessible components.",
        },
        ModernizationTemplate {
            id: "fe-vue2-vue3",
            name: "Vue 2 Options API to Vue 3 / Nuxt",
            category: "Frontend",
            source_stack: "Vue 2 / Vuex",
            target_stack: "Vue 3 Composition API / Pinia / Nuxt",
            strategy: "in_place_upgrade",
            object_mappings: &[
                "Vuex Store -> Pinia",
                "Mixins -> Composables",
                "Filters -> Computed",
            ],
            quality_gates: &["unit test parity", "TS strict check", "hydration check"],
            prompt_overlay: "Refactor mixins into typed composables and remove deprecated Vue 2 event bus patterns.",
        },
        ModernizationTemplate {
            id: "fe-silverlight-wasm",
            name: "Silverlight / Flash to WebAssembly + React",
            category: "Frontend",
            source_stack: "Silverlight / XAML / Flash",
            target_stack: "Rust WASM / React / Canvas",
            strategy: "clean_room_rebuild",
            object_mappings: &[
                "XAML Layout -> CSS Grid/Flex",
                "WCF SOAP -> REST/gRPC",
                "Canvas Controls -> WebGL/SVG",
            ],
            quality_gates: &[
                "cross-browser Playwright",
                "60fps frame budget",
                "a11y fallback",
            ],
            prompt_overlay: "Preserve keyboard shortcuts and high-density data workflows with browser-native rendering.",
        },
        // Backend (5)
        ModernizationTemplate {
            id: "be-netfx-net9",
            name: ".NET Framework 4.x to .NET 9",
            category: "Backend",
            source_stack: ".NET Framework 4.8 / WCF / WebForms",
            target_stack: ".NET 9 / ASP.NET Core / Linux Containers",
            strategy: "strangler_fig",
            object_mappings: &[
                "Web.config -> appsettings.json",
                "WCF -> Minimal API/gRPC",
                "EF6 -> EF Core 9",
            ],
            quality_gates: &[
                "container startup probe",
                "linux path casing",
                "auth middleware check",
            ],
            prompt_overlay: "Decouple Windows-only System.Web dependencies and target non-root Linux containers.",
        },
        ModernizationTemplate {
            id: "be-java8-spring3",
            name: "Java 8 / JEE to Spring Boot 3",
            category: "Backend",
            source_stack: "Java 8 / EJB / Tomcat",
            target_stack: "Java 21 / Spring Boot 3 / Virtual Threads",
            strategy: "in_place_upgrade",
            object_mappings: &[
                "javax.* -> jakarta.*",
                "EJB -> @Service",
                "XML Spring -> Java Config",
            ],
            quality_gates: &["CVSS scan", "OTel tracing check", "integration tests"],
            prompt_overlay: "Migrate javax namespaces to jakarta, adopt Records for DTOs, and enable structured telemetry.",
        },
        ModernizationTemplate {
            id: "be-php-go",
            name: "Legacy PHP 5/7 to Go / Laravel",
            category: "Backend",
            source_stack: "PHP 5.6 / 7.x Monolith",
            target_stack: "Go 1.24 / PostgreSQL 17",
            strategy: "strangler_fig",
            object_mappings: &[
                "mysqli_* -> pgx parameterized",
                "Superglobals -> Typed Middleware",
                "Cron scripts -> Worker Queue",
            ],
            quality_gates: &["SQLi prevention", "session security", "load test parity"],
            prompt_overlay: "Replace raw interpolated SQL and global session state with parameterized queries and stateless JWT/OIDC.",
        },
        ModernizationTemplate {
            id: "be-flask-fastapi",
            name: "Python 2 / Legacy Flask to FastAPI",
            category: "Backend",
            source_stack: "Python 2.7 / Flask 1.x",
            target_stack: "Python 3.13 / FastAPI / Pydantic v2",
            strategy: "incremental_rewrite",
            object_mappings: &[
                "Flask routes -> APIRouter",
                "Marshmallow -> Pydantic v2",
                "WSGI -> ASGI async",
            ],
            quality_gates: &["ruff + mypy strict", "bandit security", "OpenAPI snapshot"],
            prompt_overlay: "Enforce Pydantic v2 validation, explicit HTTP timeouts, and async DB pooling.",
        },
        ModernizationTemplate {
            id: "be-rails4-rails8",
            name: "Rails 4/5 Monolith to Rails 8",
            category: "Backend",
            source_stack: "Ruby on Rails 4/5",
            target_stack: "Rails 8 / Hotwire / Kamal",
            strategy: "in_place_upgrade",
            object_mappings: &[
                "Sprockets -> Propshaft",
                "Sidekiq -> Solid Queue",
                "Redis Cache -> Solid Cache",
            ],
            quality_gates: &[
                "brakeman/bundler-audit",
                "request specs",
                "DB rollback safety",
            ],
            prompt_overlay: "Eliminate deprecated ActiveRecord callbacks and enforce strong parameters on every controller.",
        },
        // Full Stack (4)
        ModernizationTemplate {
            id: "fs-monolith-modular",
            name: "Monolith to Modular Microservices",
            category: "Full Stack",
            source_stack: "Shared-DB Monolith",
            target_stack: "Bounded-Context Services / API Gateway",
            strategy: "strangler_fig",
            object_mappings: &[
                "God Module -> Bounded Domain",
                "Direct Table Join -> Contract API",
                "Sync Call -> Async Event",
            ],
            quality_gates: &[
                "zero circular deps",
                "contract tests",
                "distributed tracing",
            ],
            prompt_overlay: "Carve bounded contexts along data-ownership seams before splitting deployments.",
        },
        ModernizationTemplate {
            id: "fs-strangler-gateway",
            name: "Strangler-Fig Edge Gateway Rollout",
            category: "Full Stack",
            source_stack: "Legacy Direct App",
            target_stack: "Edge Proxy + Shadow Traffic + Target App",
            strategy: "strangler_fig",
            object_mappings: &[
                "Route Table -> Canary Rules",
                "Legacy Response -> Parity Diff",
            ],
            quality_gates: &["shadow diff < 0.1%", "instant rollback toggle"],
            prompt_overlay: "Route endpoints incrementally with automated response parity checks and kill-switch fallback.",
        },
        ModernizationTemplate {
            id: "fs-event-driven",
            name: "Batch Polling to Event-Driven Architecture",
            category: "Full Stack",
            source_stack: "Cron / DB Polling",
            target_stack: "Outbox Pattern / NATS / Kafka",
            strategy: "parallel_migration",
            object_mappings: &[
                "Polling Job -> Consumer Group",
                "DB Flag -> Transactional Outbox",
            ],
            quality_gates: &["at-least-once idempotency", "DLQ replay test"],
            prompt_overlay: "Use the transactional outbox pattern to guarantee atomic DB write + event publication.",
        },
        ModernizationTemplate {
            id: "fs-single-to-multitenant",
            name: "Single-Tenant App to Multi-Tenant SaaS RLS",
            category: "Full Stack",
            source_stack: "Single-Tenant Deployment",
            target_stack: "PostgreSQL 17 FORCE RLS + OIDC",
            strategy: "schema_first",
            object_mappings: &[
                "Global Table -> org_id + FORCE RLS",
                "API Key -> Scoped JWT/OAuth 2.1",
            ],
            quality_gates: &["cross-tenant isolation test", "PgBouncer tx-pool safety"],
            prompt_overlay: "Enforce transaction-local set_config('app.org_id', ..., true) on every tenant table and query.",
        },
        // 4GL (3)
        ModernizationTemplate {
            id: "4gl-powerbuilder-web",
            name: "PowerBuilder to Next.js + Rust API",
            category: "4GL",
            source_stack: "Sybase PowerBuilder / DataWindow",
            target_stack: "Next.js 15 / Rust Axum / PostgreSQL 17",
            strategy: "clean_room_rebuild",
            object_mappings: &[
                "DataWindow -> Virtualized Grid",
                "PowerScript -> Typed Service Layer",
            ],
            quality_gates: &["business rule golden tests", "keyboard tab-order parity"],
            prompt_overlay: "Extract embedded DataWindow SQL rules into versioned domain services with RTM links.",
        },
        ModernizationTemplate {
            id: "4gl-oracle-forms",
            name: "Oracle Forms to React + PostgreSQL 17",
            category: "4GL",
            source_stack: "Oracle Forms / Reports / PL-SQL",
            target_stack: "React 19 / REST API / PostgreSQL 17",
            strategy: "strangler_fig",
            object_mappings: &[
                "WHEN-VALIDATE-ITEM -> Zod Schema",
                "PL/SQL Package -> Domain Module",
            ],
            quality_gates: &["validation parity", "audit log equivalence"],
            prompt_overlay: "Convert trigger-coupled UI logic into stateless API validators plus responsive forms.",
        },
        ModernizationTemplate {
            id: "4gl-progress-go",
            name: "Progress OpenEdge 4GL to Go + PG17",
            category: "4GL",
            source_stack: "Progress 4GL / ABL",
            target_stack: "Go 1.24 / PostgreSQL 17",
            strategy: "incremental_rewrite",
            object_mappings: &[
                "FOR EACH -> Parameterized SQL",
                "TEMP-TABLE -> Struct Slice",
            ],
            quality_gates: &["transaction lock audit", "numeric precision test"],
            prompt_overlay: "Preserve batch lock semantics cleanly with explicit PostgreSQL transactions.",
        },
        // CMS (2)
        ModernizationTemplate {
            id: "cms-wp-headless",
            name: "WordPress Monolith to Headless Next.js + Sanity",
            category: "CMS",
            source_stack: "WordPress / PHP Plugins",
            target_stack: "Next.js 15 SSG/ISR + Sanity CMS",
            strategy: "strangler_fig",
            object_mappings: &[
                "WP Post Types -> Sanity Schemas",
                "Shortcodes -> Portable Text Components",
            ],
            quality_gates: &["301 redirect map", "SEO/JSON-LD parity", "Lighthouse >= 95"],
            prompt_overlay: "Eliminate plugin attack surface while preserving canonical URLs, metadata, and structured data.",
        },
        ModernizationTemplate {
            id: "cms-drupal7-nextjs",
            name: "Drupal 7 EOL to Headless Next.js",
            category: "CMS",
            source_stack: "Drupal 7",
            target_stack: "Next.js 15 / Headless API",
            strategy: "clean_room_rebuild",
            object_mappings: &["Views -> Typed Queries", "Content Types -> JSON Schema"],
            quality_gates: &["URL parity", "a11y AA check", "CVE elimination"],
            prompt_overlay: "Migrate content models into typed schemas and preserve role-based editorial workflows.",
        },
        // Database (4)
        ModernizationTemplate {
            id: "db-sybase-sqlserver",
            name: "Sybase ASE to SQL Server / PG17",
            category: "Database",
            source_stack: "Sybase ASE (port 5000)",
            target_stack: "SQL Server / Azure SQL / PostgreSQL 17",
            strategy: "schema_first",
            object_mappings: &[
                "IDENTITY -> GENERATED ALWAYS",
                "money -> NUMERIC(19,4)",
                "T-SQL Proc -> Validated Function",
            ],
            quality_gates: &[
                "SSMA/AST compat >= 90%",
                "rollback DDL verified",
                "row checksum",
            ],
            prompt_overlay: "Flag implicit conversions, temp-table patterns, and legacy outer joins (*=).",
        },
        ModernizationTemplate {
            id: "db-oracle-pg17",
            name: "Oracle Database to PostgreSQL 17",
            category: "Database",
            source_stack: "Oracle 11g/12c/19c",
            target_stack: "PostgreSQL 17",
            strategy: "schema_first",
            object_mappings: &[
                "VARCHAR2 -> TEXT",
                "NUMBER -> NUMERIC",
                "NVL -> COALESCE",
                "SYSDATE -> now()",
            ],
            quality_gates: &[
                "PL/SQL -> PL/pgSQL dry-run",
                "index parity",
                "perf benchmark",
            ],
            prompt_overlay: "Replace Oracle packages and rownum pagination with standard LIMIT/OFFSET or keyset paging.",
        },
        ModernizationTemplate {
            id: "db-sqlserver-pg17",
            name: "SQL Server to PostgreSQL 17",
            category: "Database",
            source_stack: "SQL Server / T-SQL",
            target_stack: "PostgreSQL 17",
            strategy: "schema_first",
            object_mappings: &[
                "NVARCHAR -> TEXT",
                "UNIQUEIDENTIFIER -> UUID",
                "TOP N -> LIMIT N",
                "GETDATE() -> now()",
            ],
            quality_gates: &["collation audit", "case-sensitivity test", "rollback DDL"],
            prompt_overlay: "Convert square-bracket identifiers and T-SQL procedural constructs to clean PG17 DDL.",
        },
        ModernizationTemplate {
            id: "db-mysql57-pg17",
            name: "MySQL 5.7 EOL to PostgreSQL 17",
            category: "Database",
            source_stack: "MySQL 5.7",
            target_stack: "PostgreSQL 17",
            strategy: "schema_first",
            object_mappings: &[
                "AUTO_INCREMENT -> IDENTITY",
                "TINYINT(1) -> BOOLEAN",
                "JSON -> JSONB",
            ],
            quality_gates: &[
                "strict SQL mode check",
                "boolean casting test",
                "zero-downtime CDC plan",
            ],
            prompt_overlay: "Replace backticks, loose GROUP BY, and implicit zero-dates with strict PostgreSQL types.",
        },
        // VMware / Infra (2)
        ModernizationTemplate {
            id: "infra-vmware-k8s",
            name: "VMware vSphere VMs to Kubernetes / GKE",
            category: "VMware/Infra",
            source_stack: "VMware vSphere / Static VMs",
            target_stack: "Docker / GKE Autopilot / Helm",
            strategy: "parallel_migration",
            object_mappings: &[
                "VM Image -> Multi-Stage Non-Root Container",
                "Static IP -> Service DNS",
                "Local Disk -> PVC/Object Store",
            ],
            quality_gates: &[
                "non-root UID",
                "readiness/liveness probes",
                "trivy image scan",
            ],
            prompt_overlay: "Externalize state and config via Secret Manager; enforce resource requests/limits and PDBs.",
        },
        ModernizationTemplate {
            id: "infra-baremetal-cloudrun",
            name: "Bare-Metal Apps to Terraform Cloud Run / EKS",
            category: "VMware/Infra",
            source_stack: "Bare-Metal / Manual SSH Deploys",
            target_stack: "Terraform IaC / Cloud Run / EKS",
            strategy: "strangler_fig",
            object_mappings: &[
                "Crontab -> Cloud Scheduler",
                "systemd -> Container Entrypoint",
                "NFS -> GCS/S3",
            ],
            quality_gates: &["terraform validate", "IAM least privilege", "budget alerts"],
            prompt_overlay: "Generate modular Terraform IaC with remote state, OIDC workload identity, and cost guardrails.",
        },
    ]
}

/// Returns the 9 industry compliance frameworks + 4 general enterprise frameworks.
#[must_use]
pub fn builtin_industry_frameworks() -> Vec<IndustryFramework> {
    vec![
        IndustryFramework {
            id: "healthcare",
            name: "Healthcare",
            industry: "Healthcare & Life Sciences",
            standards: &["HIPAA", "HITECH", "HL7/FHIR"],
            required_controls: &["auth", "encryption", "audit", "pii_masking", "retention"],
        },
        IndustryFramework {
            id: "banking",
            name: "Banking / Finance",
            industry: "Financial Services",
            standards: &["PCI-DSS", "SOX", "GLBA", "AML/KYC"],
            required_controls: &[
                "auth",
                "tenant_isolation",
                "encryption",
                "audit",
                "immutability",
                "secrets",
            ],
        },
        IndustryFramework {
            id: "insurance",
            name: "Insurance",
            industry: "Insurance",
            standards: &["SOX", "Solvency II", "NAIC"],
            required_controls: &["auth", "audit", "retention", "encryption"],
        },
        IndustryFramework {
            id: "government",
            name: "Government / Public Sector",
            industry: "Public Sector",
            standards: &["FedRAMP", "FISMA", "NIST 800-53"],
            required_controls: &[
                "auth",
                "tenant_isolation",
                "encryption",
                "audit",
                "pqc",
                "allowlist",
            ],
        },
        IndustryFramework {
            id: "retail",
            name: "Retail / E-Commerce",
            industry: "Retail",
            standards: &["PCI-DSS", "CCPA", "WCAG 2.2 AA"],
            required_controls: &["auth", "pii_masking", "secrets", "accessibility"],
        },
        IndustryFramework {
            id: "energy",
            name: "Energy / Utilities",
            industry: "Energy & Critical Infra",
            standards: &["NERC CIP", "ICS/SCADA"],
            required_controls: &["auth", "allowlist", "audit", "immutability"],
        },
        IndustryFramework {
            id: "manufacturing",
            name: "Manufacturing / IoT",
            industry: "Manufacturing",
            standards: &["IEC 62443", "ISO 27001"],
            required_controls: &["auth", "allowlist", "secrets", "encryption"],
        },
        IndustryFramework {
            id: "telecom",
            name: "Telecom",
            industry: "Telecommunications",
            standards: &["CPNI", "5G Security", "ISO 27001"],
            required_controls: &["auth", "pii_masking", "tenant_isolation", "audit"],
        },
        IndustryFramework {
            id: "automotive",
            name: "Automotive / Vehicles",
            industry: "Automotive & Mobility",
            standards: &[
                "ISO 26262",
                "MISRA C/C++",
                "ASPICE",
                "AUTOSAR",
                "ISO/SAE 21434",
                "UNECE R155",
            ],
            required_controls: &["auth", "audit", "immutability", "pqc", "traceability"],
        },
    ]
}

/// Compute framework coverage percentages and traffic-light bands (`green`/`amber`/`red`).
#[must_use]
pub fn compute_framework_coverage(enabled_controls: &[String]) -> Vec<FrameworkCoverage> {
    let lower: Vec<String> = enabled_controls
        .iter()
        .map(|c| c.to_ascii_lowercase())
        .collect();
    builtin_industry_frameworks()
        .into_iter()
        .map(|fw| {
            let mut matched = Vec::new();
            let mut missing = Vec::new();
            for ctrl in fw.required_controls {
                if lower.iter().any(|e| e == *ctrl) {
                    matched.push((*ctrl).to_string());
                } else {
                    missing.push((*ctrl).to_string());
                }
            }
            let total = fw.required_controls.len().max(1);
            let pct = ((matched.len() * 100) / total) as u32;
            let band = if pct >= 80 {
                "green"
            } else if pct >= 50 {
                "amber"
            } else {
                "red"
            };
            FrameworkCoverage {
                framework_id: fw.id.to_string(),
                name: fw.name.to_string(),
                industry: fw.industry.to_string(),
                coverage_pct: pct,
                band: band.to_string(),
                matched_controls: matched,
                missing_controls: missing,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_28_templates_and_9_frameworks() {
        assert_eq!(builtin_modernization_templates().len(), 28);
        assert_eq!(builtin_industry_frameworks().len(), 9);
    }
}
