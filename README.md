# Specter

[![Specter CI](https://github.com/The-40-Thieves/specter/actions/workflows/ci.yml/badge.svg)](https://github.com/The-40-Thieves/specter/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![MCP Spec](https://img.shields.io/badge/MCP-2026--07--28-brightgreen.svg)](https://modelcontextprotocol.io)

**Enterprise-grade, multi-tenant, spec-first AI software factory.**

Specter pairs a **Rust deterministic core & single-binary CLI** with a **portable PostgreSQL 17 `FORCE ROW LEVEL SECURITY` control plane**, **embedded `regorus` OPA Rego v1 policy gates**, **Ed25519 + DSSE / in-toto v1 cryptographic provenance**, **`tree-sitter` SpecterScore™ & Symbol/Knowledge Graphs**, **`sqlparser-rs` Database Migration Planner**, an **MCP `2026-07-28` server (`rmcp 3.17.1`) with Skills, Tasks, and interactive `ui://` MCP Apps**, and a **Next.js 15 Enterprise Control Plane**.

---

## Core Capabilities

- **MCP `2026-07-28` Native (`rmcp 3.17.1`):**
  - Stateless Streamable HTTP (`/mcp`) + stdio (`specter mcp`), `server/discover`, SEP-2243 headers (`Mcp-Protocol-Version`, `Mcp-Method`, `Mcp-Name`), and backward compatibility down to `2024-11-05` / `2025-11-25`.
  - **SEP-2640 Skills over MCP (`io.modelcontextprotocol/skills`):** `skills/list`, `skills/get`, `resources/directory/read` (`directoryRead: true`), `skill://` SHA-256 manifests, and dual filesystem (`skills-fs`) / embedded backends.
  - **SEP-2663 Tasks (`io.modelcontextprotocol/tasks`):** Shared async task store with `tasks/get`, `tasks/update`, `tasks/cancel`, and capability enforcement (`-32021`) for long-running scans, security bridges, and coding-agent runs.
  - **SEP-1865 MCP Apps (`@modelcontextprotocol/ext-apps 2.2.0`):** 3 self-contained single-file interactive apps (`pipeline-gate.html`, `specterscore.html`, `skills-explorer.html`) with capability-gated `callServerTool`, `updateModelContext`, and `sendMessage` actions.
  - **29 MCP Tools** + live **Virtual MCP Gateway (`vMCP`)** with SpecterVeil PII/secret shielding, RBAC, and signed `agent-decision/v0.1` transparency receipts.
- **Multi-Client Coding Tool Integrations:**
  - Safe, backed-up, BOM-free registration across **14 local clients** (`claude-code`, `claude-desktop`, `codex`, `grok`, `hermes`, `gemini`, `cursor`, `vscode`, `opencode`, `windsurf`, `antigravity`, `github-copilot`, `kiro`, `continue`) plus **5 ecosystem templates** (`zed`, `cline`, `roo-code`, `goose`, `jetbrains-ai`).
  - `specter integrate init-repo` scaffolds `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.cursor/rules/specter.mdc`, `.github/copilot-instructions.md`, and `.windsurfrules`.
  - `specter integrate hooks` scaffolds `.specter/hooks/*.json` and installs POSIX LF `.git/hooks/{pre-commit,post-commit}`.
  - Multi-harness coding agent dispatcher supporting `claude`, `codex`, `grok`, `hermes`, `gemini`, native **ACP** (`acp`, `opencode-acp`, `gemini-acp`, `acp:<bin>`), isolated Git worktrees, verification commands, `[WO-XXX]` commits, and optional `gh pr create`.
- **Governance, Security & Provenance:**
  - **36 PostgreSQL 17 `FORCE ROW LEVEL SECURITY` tables** compatible with Docker Compose, Neon, and Supabase.
  - **SpecterVeil:** Always-on PII tokenization and irreversible secret masking.
  - **Regorus OPA Rego v1:** Embedded policy packs (`owasp_security`, `nist_csf`, `api_standards`, `pipeline_governance`).
  - **Ed25519 + in-toto v1 DSSE + RFC 6962 Merkle `TransparencyBundle`** offline verification.
  - **Local Security Scanner Bridge:** `gitleaks`, `trivy`, `osv-scanner`, `bandit`, and `cargo-audit`.
  - **Multi-Language Code Intelligence:** 8-dimension **SpecterScore™** (NIST CSF 2.0 + IR 8547 PQC), Module Knowledge Graph (6 Architecture Rules), Tree-sitter Symbol Call Graph (+ optional SCIP JSON), and 8 deterministic AST refactoring recipes.

---

## Quick Start

```bash
# 1. Start portable Postgres 17 (pgvector) + PgBouncer
docker compose up -d

# 2. Build all 3 MCP Apps & Next.js 15 Control Plane
npm install
npm run build

# 3. Run the Specter API server (applies migrations when DATABASE_ADMIN_URL is set)
export DATABASE_ADMIN_URL="postgres://specter_admin:specter_dev_admin_pw@127.0.0.1:5439/specter"
export DATABASE_URL="postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter"
cargo run --bin specter -- serve

# 4. In another terminal, start the Next.js Control Plane
npm --workspace apps/web run dev
```

*(On Windows PowerShell, use `$env:DATABASE_ADMIN_URL = "..."` and `$env:DATABASE_URL = "..."`.)*

---

## CLI Reference

```bash
specter init                                  # Create .specter/ workspace & Ed25519 key
specter scan .                                # Offline 8D SpecterScore analysis
specter graph .                               # Knowledge Graph + 6 Architecture Rules
specter symbols .                             # Symbol call graph + dead symbols + SCIP JSON
specter recipes list                          # List 8 deterministic AST refactoring recipes
specter security-scan .                       # Run gitleaks / trivy / osv-scanner / bandit / cargo-audit
specter policy check input.json               # Evaluate embedded Regorus OPA Rego v1 packs
specter db inspect schema.sql --dialect mssql # SQL AST -> Postgres 17 DDL + risk report
specter verify envelope.json                  # Offline Ed25519 DSSE/in-toto verification
specter agent run --runner claude --story WO-001 --prompt "..." # Governed agent preview/run
specter tools scan                            # Read-only inventory of local CLIs & MCP configs
specter integrate status                      # Validate all 14 local MCP client configs
specter integrate apply --client all          # Safely register Specter MCP (backed up, BOM-free)
specter integrate init-repo --dir .           # Scaffold AI instruction files
specter integrate hooks --dir .               # Scaffold agent & git hooks
specter serve --port 8080                     # Axum REST API (48 routes) + /mcp + /metrics
specter mcp                                   # rmcp 3.17.1 stdio MCP server (2026-07-28)
```

---

## Architecture & Development

- [ARCHITECTURE.md](ARCHITECTURE.md) — Crate map, RLS tenant isolation, and provenance envelopes.
- [docs/LOCAL_TOOLCHAIN_INTEGRATION.md](docs/LOCAL_TOOLCHAIN_INTEGRATION.md) — Local CLI & coding-tool integrations.
- [NOTICE](NOTICE) — Attribution to upstream Apache-2.0 projects in **The-40-Thieves**.

### Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --workspace apps/mcp-apps run typecheck
npm run typecheck:web
npm run build
```

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE). Copyright 2026 The 40 Thieves.
