# Specter Architecture

## Workspace Layout

| Layer | Path | Purpose |
| :--- | :--- | :--- |
| Canonicalization | `crates/specter-jcs` | Zero-dep RFC 8785 JCS canonical bytes + SHA-256 (ported from `The-40-Thieves/caravanserai`) |
| Core Domain | `crates/specter-core` | Stage-gated state machine, RTM DAG cycle detection & stale cascade, Ed25519 DSSE/in-toto v1 provenance, hash-chained audit ledger, secret redaction |
| Portable DB | `crates/specter-db` | `sqlx` Postgres 17 pool with transaction-local `set_config('app.org_id', ..., true)` RLS guard + Neon ephemeral branch dry-run adapter + Docker schema fallback |
| Policy Engine | `crates/specter-policy` | Embedded `regorus 0.15` OPA Rego v1 evaluator with built-in OWASP, NIST CSF, API Standards, and Pipeline Governance packs |
| Analyzer | `crates/specter-analyzer` | Parallel `tree-sitter` 8-dimension **SpecterScore™** + `sqlparser-rs` DB Migration Planner v1 |
| LLM Router | `crates/specter-llm` | Provider-agnostic BYOK Router (Gemini, Anthropic, OpenAI, OpenAI-compatible, deterministic Mock) with redaction & SHA-256 provenance digests |
| Connectors | `crates/specter-connectors` | GitHub & Linear adapters with HTTPS outbound host allowlists & constant-time HMAC-SHA256 webhook verification |
| MCP Server | `crates/specter-mcp` | Official `rmcp 3.17` server (stdio + `ui://` MCP Apps metadata). HTTP requests run as the authenticated `McpCaller` |
| API Server | `crates/specter-server` | Axum 0.8 REST API, `AuthAdapter` (Personal / HS256 JWT / OIDC seam), RFC 9728 OAuth 2.1 metadata, webhook receivers |
| CLI | `crates/specter-cli` | Single-binary `specter` CLI |
| MCP Apps | `apps/mcp-apps` | Vite single-file `@modelcontextprotocol/ext-apps` bundles (`pipeline-gate.html`, `specterscore.html`, `skills-explorer.html`) |
| Control Plane | `apps/web` | Next.js 15 App Router dashboard (`oklch()` design tokens, 5-state UX coverage) |

## Portable Multi-Tenant Postgres (Docker + Neon + Supabase)

All tenant tables enforce `ENABLE ROW LEVEL SECURITY` and `FORCE ROW LEVEL SECURITY` against `specter_org_id()`, which reads transaction-local `app.org_id` and falls back to `request.jwt.claim.org_id` for Supabase PostgREST compatibility. The runtime role `specter_app` is `NOSUPERUSER NOBYPASSRLS` and has `SELECT, INSERT` only on `audit_ledger` (further protected by a `BEFORE UPDATE OR DELETE` trigger).
