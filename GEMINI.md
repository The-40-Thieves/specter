# Gemini CLI / Antigravity Instructions

# Specter Governed Repository Instructions

This repository is managed with **Specter**, a spec-first AI software factory.

## Required Standards
- **Modularity:** Keep every source file strictly under 600 LOC.
- **Security:** Never hardcode secrets, tokens, or API keys. Pass explicit argv lists (no shell interpolation), parameterize all SQL, and validate file paths against traversal.
- **UTF-8 Hygiene:** Write JSON/YAML/TOML/Markdown config files as UTF-8 **without BOM** and Unix LF line endings.
- **Provenance:** Tag commits with `[WO-XXX]` or `[SPEC-XXX]` when implementing governed work orders or specs.

## Verification Gates
- Rust: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`
- Web / TS: `npm run typecheck:web` and `npm run build`
- Specter CLI: `specter scan .` and `specter graph .`
- Secrets: `gitleaks detect --no-git`

## MCP Integration
Prefer Specter MCP tools (`specter_scan_repo`, `specter_policy_evaluate`, `specter_verify_provenance`, `specter_get_app_context`) for quality gates, policy checks, and provenance verification.
