# Specter

[![Specter project overview](https://the40thieves.dev/og/card/specter.svg?v=glass-1)](https://the40thieves.dev/specter/)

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
  - **Fail-closed gates:** Live model output must be JSON that satisfies the stage contract in `crates/specter-core/src/stage_contract.rs`. Missing or malformed output is rejected before it is stored. Contract failures, policy evaluation errors and denials from an organization's custom policies block approval at every stage.
  - **Custom policies:** Each one is Rego v1 with a `deny` or `warn` rule and a `stage_scope` of `all` or one stage. A policy without Rego is listed as a warning because there is nothing to enforce.
  - **Ed25519 + in-toto v1 DSSE + RFC 6962 Merkle `TransparencyBundle`** offline verification.
  - **Local Security Scanner Bridge:** `gitleaks`, `trivy`, `osv-scanner`, `bandit`, and `cargo-audit`.
  - **Multi-Language Code Intelligence:** 8-dimension **SpecterScore™** (NIST CSF 2.0 + IR 8547 PQC), Module Knowledge Graph (6 Architecture Rules), Tree-sitter Symbol Call Graph (+ optional SCIP JSON), and 8 deterministic AST refactoring recipes.

---

## Quick Start

```bash
# 1. Start portable Postgres 17 (pgvector) + PgBouncer
docker compose up -d

# 2. Build all 3 MCP Apps & Next.js 15 Control Plane
npm ci --ignore-scripts
npm run build

# 3. Run the Specter API server (applies migrations when DATABASE_ADMIN_URL is set)
export DATABASE_ADMIN_URL="postgres://specter_admin:specter_dev_admin_pw@127.0.0.1:5439/specter"
export DATABASE_URL="postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter"
export SPECTER_PERSONAL_MODE=true   # local single-user mode, no login
cargo run --bin specter -- serve

# 4. In another terminal, start the Next.js Control Plane
npm --workspace apps/web run dev
```

*(On Windows PowerShell, use `$env:DATABASE_ADMIN_URL = "..."` and `$env:DATABASE_URL = "..."`.)*

Authentication is required by default. Personal mode treats every request as the owner, so use it only on `127.0.0.1`. For shared deployments set `SPECTER_JWT_SECRET` or `SPECTER_OIDC_JWKS_URL` instead. The same bearer tokens protect the REST API and `/mcp`, and MCP tools act within the caller's organization and role.

Outside personal mode, starting coding agents, recipes or stdio MCP servers over HTTP is disabled. Setting `SPECTER_ALLOW_REMOTE_EXEC=true` lets any non-viewer user run commands on the server host. To serve `/mcp` on a public hostname, add it to `SPECTER_MCP_ALLOWED_HOSTS`.

These URLs use Compose's local development defaults. On the first start with an empty data volume, PostgreSQL creates the application role using `SPECTER_APP_PASSWORD`. Set the matching password in `DATABASE_URL` if you override it. Changing the environment after initialization does not rotate an existing role. For manual initialization, set `SPECTER_APP_PASSWORD` in the environment of `psql` and run `psql -X -v ON_ERROR_STOP=1 -f db/init/00_roles.sql` against the target database as its administrator.

Both images build directly from a clean checkout. The server build compiles all three MCP apps in a separate Node stage.

```bash
docker build -f Dockerfile.server -t specter-server .
docker build -f Dockerfile.web -t specter-web .
```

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
specter serve --port 8080                     # Axum REST API + /mcp + /metrics
specter mcp                                   # rmcp 3.17.1 stdio MCP server (2026-07-28)
```

---

## Architecture & Development

Start with the [contributor guide](CONTRIBUTING.md) for the contributor agreement, signed commits, local setup, dependency changes, scoring assumptions and the review checklist. Report vulnerabilities through the [security policy](https://github.com/The-40-Thieves/.github/blob/main/SECURITY.md), not a public issue.

The [Neon source index](scripts/code-index/README.md) tracks pushes to `main`. Query `code_index.latest` in `specter_code` to check the indexed Git revision before using search results.

- [ARCHITECTURE.md](ARCHITECTURE.md) — Crate map, RLS tenant isolation, and provenance envelopes.
- [docs/LOCAL_TOOLCHAIN_INTEGRATION.md](docs/LOCAL_TOOLCHAIN_INTEGRATION.md) — Local CLI & coding-tool integrations.
- [NOTICE](NOTICE) — Attribution to upstream Apache-2.0 projects in **The-40-Thieves**.

### Verification

Use a disposable PostgreSQL 17 database with the roles above. The Rust integration tests apply migrations and write test data. For the browser suite, leave the web API URL at its default and keep ports 8080 and 3101 free. Playwright starts the local API and the production web build.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --locked --no-deps
cargo test --workspace --locked
cargo run --locked --bin specter -- scan .
cargo run --locked --bin specter -- graph .
gitleaks detect --no-git --redact
npm --workspace apps/mcp-apps run typecheck
npm run typecheck:web
npm run build
npx --no-install playwright install chromium --only-shell
SPECTER_E2E_DATABASE_URL="$DATABASE_URL" npm run test:e2e
```

CI requires zero scan findings and six passing architecture rules. The endpoint rule checks path references in test files. Run the HTTP and browser suites to verify behavior. The [API router](crates/specter-server/src/routes/mod.rs) and [server setup](crates/specter-server/src/lib.rs) list the registered paths.

### Runtime diagnostics

Use the response's `X-Request-Id` to find a request in the server logs. To investigate slow requests, enable JSON logs and debug spans for the relevant components.

```bash
export SPECTER_LOG_FORMAT=json
export RUST_LOG=info,specter_server::metrics=debug,specter_db=debug,specter_mcp=debug
specter serve
```

Logs go to stderr. Span close events report busy and idle time. Idle time includes time waiting for asynchronous work. Look for `begin_tenant_tx` inside a database operation to distinguish transaction setup from the rest of the call. Remove the debug filters to return to normal log volume.

Keep `specter_server::metrics=debug` for request correlation and append the relevant filter to `RUST_LOG`. The web client includes the response request ID in HTTP errors when available.

| Filter | What to look for |
|---|---|
| `specter_server::routes=trace` | Handler duration within the matched HTTP route. Analysis workers inherit the request span. |
| `specter_analyzer=debug` | Scan candidates, skipped reads, file limits and graph sizes before sampling. |
| `specter_llm=debug` | Provider, stage, token counts and timing per generation attempt. Failover warnings name the next provider. When all of them fail the call returns an error, never mock output. |
| `specter_policy=debug` | Counts of unique violations and warnings. A query error identifies the zero-based pack index and rule, and adds a blocking `POLICY-ERROR` violation to the verdict. |
| `specter_connectors=debug` | Outbound operation durations without recording arguments or response bodies in spans. |

Open **Insights → HTTP activity** and select **Refresh metrics** to sample the current API process. Counters reset on restart and can differ between replicas. The mean latency uses completed requests since startup. Use the request ID in the logs to investigate individual outliers.

The API exposes Prometheus metrics at `/metrics` and JSON at `/api/v1/metrics/json`. Prometheus adds the prefix `specter_http_` to these names.

| Metric | Meaning |
|---|---|
| `requests_total`, `latency_ms_sum` | Completed responses and cumulative milliseconds until response headers. Streaming time is excluded. |
| `errors_total`, `server_errors_total` | Combined 4xx and 5xx responses, and the 5xx subset. |
| `gateway_timeouts_total` | HTTP 504 responses, including the server's 60-second deadline. These also count as server errors. |
| `in_flight` | Requests waiting for response headers, including the current scrape. |
| `cancelled_total` | Requests dropped before a response. These do not contribute to completed response counts or average latency. |

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE). Copyright 2026 The 40 Thieves.
