# Local Machine Toolchain & Multi-Agent Integration Blueprint

Read-only inventory scanned on this Windows workstation (`2026-12-30`) and how each tool integrates with **Specter** (`E:\Projects\specter`).

## 1. AI Coding Agents & Desktop Apps (MCP Registered)

| Client | Binary / App | Config Path | Transport | How Specter Integrates |
|---|---|---|---|---|
| **Antigravity IDE** | `agy.exe` | `~/.gemini/config/plugins/specter/mcp_config.json` | stdio + `ui://` MCP Apps | Native `Specter Gate` & `SpecterScore` side-pane/sidebar entrypoints |
| **Claude Code CLI** | `~/.local/bin/claude.exe` | `~/.claude.json` | stdio (`claude mcp add`) | Governed Work Order execution (`claude -p`), MCP tools |
| **Claude Desktop** | `Claude_pzs8sxrjxfjjc` | `%APPDATA%\Claude\claude_desktop_config.json` | stdio (`mcpServers.specter`) | Interactive desktop spec & governance workflows |
| **OpenAI Codex CLI + Desktop + ChatGPT Desktop** | `codex.cmd`, `OpenAI.Codex`, `OpenAI.ChatGPT-Desktop` | `~/.codex/config.toml` | stdio (`codex mcp add`) | Shared config across ChatGPT/Codex desktop + CLI (`codex exec`) |
| **Grok Build CLI + Desktop** | `~/.grok/bin/grok.exe`, `Grok Bot` | `~/.grok/config.toml` | stdio (`grok mcp add`) | Headless runner (`grok --no-auto-update -p`) + MCP tools |
| **Hermes Agent CLI + Desktop** | `~/.hermes/bin/hermes.exe` | `%LOCALAPPDATA%\Hermes\config.yaml` | stdio (`mcp_servers.specter`) | Runner (`hermes -z`) + hot-reloadable MCP (`/reload-mcp`) |
| **Gemini CLI** | `gemini.ps1` | `~/.gemini/settings.json` | stdio (`gemini mcp add`) | Direct CLI spec/policy/scan access |
| **Cursor** | `cursor.cmd` | `~/.cursor/mcp.json` | stdio (`mcpServers.specter`) | IDE MCP integration |
| **VS Code** | `code.cmd` | `%APPDATA%\Code\User\mcp.json` | stdio (`servers.specter`) | IDE MCP integration |
| **OpenCode CLI + Desktop** | `@opencode-aidesktop` | `~/.config/opencode/opencode.jsonc` | local (`mcp.specter`) | Desktop/CLI MCP integration |
| **Windsurf** | `~/.codeium/windsurf` | `~/.codeium/windsurf/mcp_config.json` | stdio (`mcpServers.specter`) | IDE MCP integration |

All configs point to `E:/Projects/specter/target/release/specter.exe mcp` with `DATABASE_URL` (`127.0.0.1:5439`), `SPECTER_MCP_APPS_DIR`, and `SPECTER_PERSONAL_MODE=true`. Every modified file is backed up first with `.bak-specter-<timestamp>`.

## 2. Security, Quality & Code Intelligence CLIs

| Category | Discovered CLIs | Specter Integration |
|---|---|---|
| **Security Scanners** | `trivy`, `gitleaks`, `osv-scanner`, `bandit`, `cargo-audit` | Bridged live via `specter security-scan`, `specter_run_security_tools`, and `/workbench` |
| **Code Intelligence** | `graphify`, `d2`, `dot`, `jq`, `rg`, `fd` | Knowledge Graph companion, diagram rendering, fast repo traversal |
| **Quality / A11y / QA** | `axe`, `html-validate`, `design.md`, `ruff`, `mypy`, `basedpyright`, `pytest`, `biome`, `eslint`, `prettier`, `tsc`, `playwright` | CI & pre-gate verification runners |
| **Cloud & IaC** | `gcloud`, `gsutil`, `bq`, `aws`, `oci`, `firebase`, `supabase`, `neonctl`, `vercel`, `railway`, `wrangler`, `terraform` | Cloud Blueprint IaC validation, multi-cloud deploy targets, Neon/Supabase RLS targets |
| **Containers & DB** | `docker`, `kubectl`, `psql`, `sqlite3` | Local Postgres 17 + PgBouncer, K8s rollout, schema inspection |
| **VCS & Ecosystem** | `git`, `gh`, `jules`, `mcpvault`, `reliquary-tc`, `obsidian-tc` | Git co-change/commit provenance, GitHub sync, KB & vault peers |
| **Languages** | `rustc`/`cargo`, `node`/`npm`/`pnpm`/`yarn`/`bun`/`deno`, `python`/`uv`/`poetry`, `go`, `java`/`mvn`/`gradle`, `dotnet`, `dart`/`flutter`, `zig` | Full polyglot build/test & AST expansion targets |
