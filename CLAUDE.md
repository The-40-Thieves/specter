# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Specter is a spec-first AI software factory: a Rust workspace (single `specter` binary: CLI, REST API and MCP server), a PostgreSQL 17 control plane, and a Next.js dashboard. Specter governs its own repository, so the rules below are enforced on this code too.

## Required Standards

- **Modularity:** Keep every source file strictly under 600 LOC. Several files sit just below the limit, so check `wc -l` before adding to one. Split into a sibling module instead.
- **Security:** Never hardcode secrets, tokens, or API keys. Pass explicit argv lists (no shell interpolation), parameterize all SQL, and validate file paths against traversal (`specter_core::validate_workspace_dir`).
- **UTF-8 Hygiene:** Write JSON/YAML/TOML/Markdown config files as UTF-8 **without BOM** and Unix LF line endings.
- **Provenance:** Tag commits with `[WO-XXX]` or `[SPEC-XXX]` when implementing governed work orders or specs.

`AGENTS.md`, `GEMINI.md`, `.windsurfrules`, `.cursor/rules/specter.mdc` and `.github/copilot-instructions.md` carry the same standards. The template is in `crates/specter-cli/src/repo_scaffold.rs`. `specter integrate init-repo --force` overwrites this file with it.

## Commands

```bash
docker compose up -d                 # Postgres on 5439, PgBouncer on 6439
npm ci --ignore-scripts
npm run build                        # MCP Apps bundles, then the Next.js app

cargo run --bin specter -- serve     # API and /mcp on 8080
npm --workspace apps/web run dev     # dashboard on 3000
```

`serve` rejects every request unless authentication is configured. For local work set `SPECTER_PERSONAL_MODE=true`. `DATABASE_URL` is the runtime role (`specter_app`). Migrations run only when `DATABASE_ADMIN_URL` is also set. See `.env.example` for the values.

### Tests

```bash
cargo test -p specter-analyzer                                    # one crate
cargo test -p specter-analyzer --lib sql_planner                  # unit tests matching a path
cargo test -p specter-server --test security_http                 # one integration test file
cargo test -p specter-server --test http_api <name> -- --nocapture

SPECTER_E2E_DATABASE_URL="$DATABASE_URL" npm run test:e2e                     # all browser tests
SPECTER_E2E_DATABASE_URL="$DATABASE_URL" npx playwright test -g "survives a reload"
```

- The integration tests in `specter-db` and `specter-server` apply migrations and write rows. Without `DATABASE_ADMIN_URL` and `DATABASE_URL` they use the Compose database on 5439. Point both at a disposable Postgres 17 (pgvector image, initialized with `db/init/00_roles.sql`) to keep local data clean.
- The browser tests need a migrated database, a prior `npm run build`, and ports 8080 and 3101 free.

### Verification gates (same as CI)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --locked --no-deps
cargo test --workspace --locked
cargo run --bin specter -- scan .    # CI requires zero findings
cargo run --bin specter -- graph .   # CI requires all six architecture rules to pass
node scripts/verify-score-parity.mjs target/debug/specter   # add .exe on Windows
npm --workspace apps/mcp-apps run typecheck
npm run typecheck:web
npm run build
gitleaks detect --no-git --redact
```

One of the graph rules checks that API endpoints are referenced in test files, so a new route needs a test that names its path.

## Architecture

**Crate layering.** `specter-jcs` (canonical JSON and hashing) sits under `specter-core` (domain types, stage rules, signing, redaction, path guards). `specter-db`, `specter-policy`, `specter-analyzer`, `specter-llm` and `specter-connectors` build on those. `specter-mcp` combines them into tools, `specter-server` mounts `specter-mcp` at `/mcp` next to the REST routes, and `specter-cli` wraps everything. `ARCHITECTURE.md` has the full crate map.

**Two surfaces, one behavior.** Most features are exposed both as REST routes (`crates/specter-server/src/routes/`, registered in `routes/mod.rs`) and as MCP tools (`crates/specter-mcp/src/tools_*.rs`). The handlers are separate code over shared crates, so a change to gating, permissions or validation usually has to be made in both. The CLI and the MCP score tools must also report identical scan results, which the parity script checks.

**Tenant isolation.** Every tenant table uses `FORCE ROW LEVEL SECURITY` keyed on the transaction-local setting `app.org_id`. Repository methods take a `TenantContext` and must run all their statements, including the audit entry, in the transaction from `SpecterDb::begin_tenant_tx`. A query on the bare pool has no tenant. `specter_app` cannot bypass RLS, so migrations and `ensure_org_admin` need a connection with the admin role. New tenant tables need RLS policies in their migration (`db/migrations/`, embedded at compile time by `sqlx::migrate!`).

**Audit ledger.** `append_audit_tx` maintains a hash chain per organization and takes a per-organization advisory lock so concurrent writers cannot fork it. Append only through that function. The database rejects updates and deletes.

**Identity and execution.** `specter-server/src/auth.rs` resolves personal mode, HS256 or OIDC tokens into a `TenantContext`. For `/mcp`, middleware attaches it as an `McpCaller`, and `specter-mcp/src/caller.rs` authorizes each call against its tool lists. A tool missing from `VIEWER_TOOLS` is denied to viewers, and a tool that starts processes belongs in `EXEC_TOOLS`. REST routes that start processes call `rbac::require_exec`. Over HTTP, execution works only in personal mode or with `SPECTER_ALLOW_REMOTE_EXEC=true`. The stdio server (`specter mcp`) runs as the local default context.

**Stage pipeline.** Artifacts move through gated stages. `specter-core/src/pipeline.rs` defines each stage's prerequisites, approver roles and whether a policy pass is required. `specter-llm` generates the artifact (with redaction through SpecterVeil, and a deterministic mock provider for tests and offline use), `specter-policy` evaluates Rego packs from `policies/`, and approvals are signed as DSSE/in-toto envelopes in `specter-core/src/provenance.rs`.

**Embedded assets.** `policies/*.rego` and `skills/**` are compiled in with `include_str!`, so edits need a rebuild. MCP Apps in `apps/mcp-apps` build to single HTML files that the MCP server serves as `ui://` resources from `apps/mcp-apps/dist/`, or `SPECTER_MCP_APPS_DIR` when set.

**Web app.** `apps/web` is a client of the REST API only. All calls go through `apps/web/src/lib/api.ts` and `api-extended.ts`, with the base URL in `NEXT_PUBLIC_SPECTER_API_URL`. It sends no bearer token, so it currently works only against a server in personal mode.

## MCP Integration

Prefer Specter MCP tools (`specter_scan_repo`, `specter_policy_evaluate`, `specter_verify_provenance`, `specter_get_app_context`) for quality gates, policy checks, and provenance verification.

Local MCP clients normally run `target/release/specter mcp`. After changing the analyzer or MCP code, rebuild with `cargo build --release --locked --bin specter` and reconnect the client, because running processes keep the old code.
