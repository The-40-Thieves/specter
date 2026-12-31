//! Deterministic structured artifact generator conforming to all Specter Regorus policy packs.

use serde_json::{Value, json};
use specter_core::Stage;

pub fn mock_stage_artifact(
    project_name: &str,
    stage: Stage,
    prompt: &str,
) -> (String, Value, String) {
    let clean_prompt = if prompt.trim().is_empty() {
        "Build a secure, multi-tenant, auditable software platform with clear governance."
    } else {
        prompt.trim()
    };
    match stage {
        Stage::Assessment => {
            let title = format!("{project_name} — Modernization & Security Assessment");
            let json = json!({
                "stage": "assessment",
                "summary": clean_prompt,
                "goal": "modernization",
                "priority": "modernize_first",
                "security_intelligence": {
                    "cves_checked": true,
                    "pqc_audit": "NIST IR 8547 scan queued",
                    "remediation_policy": "failing-before/passing-after regression test required"
                },
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!(
                "# {title}\n\n## Baseline\n{clean_prompt}\n\n## Security Intelligence\n- SpecterScore™ 8D + NIST CSF 2.0 assessment\n- NIST IR 8547 post-quantum cryptography inventory\n- Automated CVE remediation journey seeding\n"
            );
            (title, json, md)
        }
        Stage::Intent => {
            let title = format!("{project_name} — Verified Intent");
            let json = json!({
                "stage": "intent",
                "summary": clean_prompt,
                "goals": [
                    "Deliver spec-first, traceable implementation",
                    "Enforce tenant isolation and policy gates from day one",
                    "Expose governed MCP tools to AI coding assistants"
                ],
                "non_goals": ["Unreviewed direct-to-production code generation"],
                "data_classification": "internal",
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!(
                "# {title}\n\n## Summary\n{clean_prompt}\n\n## Goals\n- Deliver spec-first, traceable implementation\n- Enforce tenant isolation and policy gates from day one\n- Expose governed MCP tools to AI coding assistants\n"
            );
            (title, json, md)
        }
        Stage::PrdSpec | Stage::Prd | Stage::Brd => {
            let title = format!("{project_name} — Unified PRD-Spec");
            let json = json!({
                "stage": stage.as_str(),
                "summary": clean_prompt,
                "data_classification": "internal",
                "personas": ["Product Owner", "Principal Architect", "Security & Compliance", "Senior Engineer"],
                "security": {
                    "auth_required": true,
                    "tenant_isolation": true,
                    "encryption_at_rest": true,
                    "outbound_allowlist": ["api.github.com", "api.linear.app", "console.neon.tech"]
                },
                "governance": {
                    "audit_logging": true,
                    "retention_days": 365,
                    "roles": ["owner", "product_owner", "architect", "security", "engineer", "platform", "viewer"]
                },
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!(
                "# {title}\n\n## Overview\n{clean_prompt}\n\n## Security & Governance\n- Zero-trust authentication & Postgres FORCE RLS tenant isolation\n- Immutable hash-chained audit ledger (365-day retention)\n- Always-on SpecterVeil PII tokenization and secret masking\n"
            );
            (title, json, md)
        }
        Stage::Architecture => {
            let title = format!("{project_name} — Architecture Trade-Offs (3 Options)");
            let json = json!({
                "stage": "architecture",
                "summary": format!("Architecture comparison for {project_name}"),
                "options": [
                    {
                        "id": "opt-modular-rust-ts",
                        "name": "Modular Rust Core + Next.js Control Plane (Recommended)",
                        "stack": ["Rust (Axum + rmcp + Regorus + tree-sitter)", "Postgres 17 FORCE RLS", "Next.js + MCP Apps"],
                        "pros": ["Microsecond policy eval", "Zero-GC AST scanning", "Single static CLI + ~7MB MCP"],
                        "cons": ["Higher initial Rust compile time"],
                        "rationale": "Strongest security, provenance, and AST performance boundary while keeping UI velocity high."
                    },
                    {
                        "id": "opt-unified-ts",
                        "name": "Unified TypeScript Monorepo",
                        "stack": ["Node/Bun", "Hono", "Postgres 17", "Next.js"],
                        "pros": ["Single language", "Fast initial iteration"],
                        "cons": ["Higher MCP memory footprint", "Requires external OPA/AST sidecars"],
                        "rationale": "Good for pure CRUD apps; weaker for heavy multi-language AST & embedded policy gates."
                    },
                    {
                        "id": "opt-go-python",
                        "name": "Go API Gateway + Python Analyzer",
                        "stack": ["Go", "FastAPI", "Postgres 17", "Next.js"],
                        "pros": ["Simple HTTP concurrency", "Rich ML libs in Python"],
                        "cons": ["Two backend runtimes to deploy", "CGO friction for tree-sitter"],
                        "rationale": "Viable for ML-heavy workloads but adds operational overhead for SaaS."
                    }
                ],
                "data_classification": "internal",
                "security": { "auth_required": true, "tenant_isolation": true, "encryption_at_rest": true },
                "governance": { "audit_logging": true, "retention_days": 365 },
                "api": { "versioned": true, "explicit_timeouts": true, "unbounded_queries": false },
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!(
                "# {title}\n\n## Option A: Modular Rust Core + Next.js Control Plane (`opt-modular-rust-ts`)\n- **Pros:** Microsecond Regorus policy eval, native tree-sitter AST, single CLI binary.\n\n## Option B: Unified TypeScript Monorepo (`opt-unified-ts`)\n- **Pros:** Single language across stack.\n\n## Option C: Go Gateway + Python Analyzer (`opt-go-python`)\n- **Pros:** Strong ML ecosystem.\n"
            );
            (title, json, md)
        }
        Stage::UserStories => {
            let title = format!("{project_name} — Sprint-Ready Work Orders");
            let json = json!({
                "stage": "user_stories",
                "stories": [
                    {
                        "id": "WO-001",
                        "title": "Enforce tenant isolation with Postgres FORCE RLS",
                        "priority": "P0",
                        "acceptance_criteria": [
                            "Every tenant query runs inside transaction-local set_config('app.org_id', ..., true)",
                            "Cross-tenant read/write test proves Org A cannot access Org B rows"
                        ]
                    },
                    {
                        "id": "WO-002",
                        "title": "Gate stage approvals with Regorus OPA policies and Ed25519 DSSE signatures",
                        "priority": "P0",
                        "acceptance_criteria": [
                            "Approving an artifact with policy violations is rejected with 422",
                            "Valid approvals emit an in-toto v1 DSSE envelope verifiable offline"
                        ]
                    },
                    {
                        "id": "WO-003",
                        "title": "Expose approved App Context & interactive approval gates over MCP",
                        "priority": "P1",
                        "acceptance_criteria": [
                            "specter_get_app_context returns canonical SHA-256 snapshot digest",
                            "pipeline-gate.html MCP App renders and triggers approvals cleanly"
                        ]
                    }
                ],
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!(
                "# {title}\n\n- **WO-001 (P0):** Enforce tenant isolation with Postgres FORCE RLS\n- **WO-002 (P0):** Gate stage approvals with Regorus OPA policies and Ed25519 DSSE signatures\n- **WO-003 (P1):** Expose approved App Context & interactive approval gates over MCP\n"
            );
            (title, json, md)
        }
        Stage::QaTests => {
            let title = format!("{project_name} — QA Verification Plan");
            let json = json!({
                "stage": "qa_tests",
                "cases": [
                    { "id": "QA-001", "story_id": "WO-001", "type": "integration", "assertion": "Org A cannot read or mutate Org B projects via specter_app role" },
                    { "id": "QA-002", "story_id": "WO-002", "type": "security", "assertion": "Tampering DSSE payload or audit_ledger hash chain fails verification" },
                    { "id": "QA-003", "story_id": "WO-003", "type": "contract", "assertion": "MCP stdio and Streamable HTTP expose valid JSON Schemas and ui:// resources" }
                ],
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!(
                "# {title}\n\n- **QA-001:** Cross-tenant RLS isolation integration test\n- **QA-002:** DSSE & hash-chain tamper rejection test\n- **QA-003:** MCP schema & ui:// resource contract check\n"
            );
            (title, json, md)
        }
        Stage::AppContext | Stage::UiDesign => {
            let title = format!("{project_name} — Frozen App Context");
            let json = json!({
                "stage": stage.as_str(),
                "summary": format!("Frozen delivery snapshot for {project_name}"),
                "flags": { "has_hardcoded_secrets": false }
            });
            let md = format!("# {title}\n\nReady for ALM sync and MCP coding-agent consumption.\n");
            (title, json, md)
        }
    }
}
