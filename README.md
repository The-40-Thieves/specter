# Specter

**Enterprise-grade, multi-tenant, spec-first AI software factory.**

Specter combines a **Rust deterministic core & CLI**, a **portable PostgreSQL 17 `FORCE ROW LEVEL SECURITY` control plane** (Docker Compose, Neon, and Supabase compatible), **embedded `regorus` OPA Rego v1 policy gates**, **Ed25519 + DSSE / in-toto v1 cryptographic provenance**, **`tree-sitter` SpecterScore™ codebase analysis**, **`sqlparser-rs` Database Migration Planner v1**, **`rmcp 3.17` MCP server with interactive `ui://` MCP Apps**, and a **Next.js 15 Enterprise Control Plane**.

## Quick Start (Local Personal Mode)

```powershell
# 1. Start portable Postgres 17 (pgvector) + PgBouncer (transaction mode)
docker compose up -d

# 2. Build MCP Apps & Next.js web UI
npm install
npm run build

# 3. Run the Specter API server (applies migrations automatically when DATABASE_ADMIN_URL is set)
$env:DATABASE_ADMIN_URL = "postgres://specter_admin:specter_dev_admin_pw@127.0.0.1:5439/specter"
$env:DATABASE_URL = "postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter"
cargo run --bin specter -- serve

# 4. In another terminal, start the Next.js Control Plane
npm --workspace apps/web run dev
```

## CLI Commands

```powershell
specter init                          # Create .specter/ workspace & Ed25519 key
specter scan .                        # Offline multi-language tree-sitter SpecterScore™
specter policy check input.json       # Offline embedded Regorus OPA Rego v1 gate check
specter db inspect schema.sql --dialect mssql  # Offline SQL AST → Postgres 17 DDL + risks
specter verify envelope.json          # Offline Ed25519 DSSE/in-toto attestation check
specter serve --port 8080             # Axum API + RFC 9728 OAuth 2.1 metadata
specter mcp                           # Official rmcp 3.17 stdio MCP server
```

## Architecture & Portability

See [ARCHITECTURE.md](ARCHITECTURE.md) for the crate map, tenant isolation guarantees (`FORCE RLS` + transaction-local `set_config(..., true)`), and provenance envelope format.
