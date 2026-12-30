---
name: specter
description: Use Specter — the enterprise spec-first AI software factory (SpecterScore 8D + NIST CSF 2.0 + PQC, Knowledge Graph, SpecterVeil, Review Board, Regorus OPA policy gates, Work Orders [WO-XXX], Ed25519 DSSE provenance, and local security scanner bridge).
---

# Specter — Spec-First Software Factory Skill

Use the `specter` MCP server (available across Claude Code, Claude Desktop, OpenAI Codex/ChatGPT Desktop, Grok Build, Hermes Agent, Gemini CLI, Cursor, VS Code, OpenCode, Windsurf, and Antigravity) whenever planning, auditing, modernizing, or delivering governed software.

## Standard Governed Delivery Flow

1. **Assess / Scan (`specter_scan_repo` + `specter_code_graph`):**
   - Run `specter_scan_repo` for the 8-dimension **SpecterScore™**, **NIST CSF 2.0** breakdown, **NIST IR 8547** post-quantum crypto warnings, and roadmap quick wins.
   - Run `specter_code_graph` to inspect PageRank hotspots, blast radius, circular dependencies, layer boundaries, clones, and git co-changes.
2. **Security Bridge (`specter_run_security_tools` + `specter_veil_scan`):**
   - Execute installed local scanners (`gitleaks`, `trivy`, `osv-scanner`, `bandit`, `cargo-audit`) and normalize findings into remediation prompts.
   - Never pass raw secrets or unmasked PII into prompts — verify with `specter_veil_scan`.
3. **Spec & Council Review (`specter_generate_stage` + `specter_review_board` + `specter_policy_evaluate`):**
   - Progress through `assessment -> intent -> prd_spec -> architecture -> user_stories -> qa_tests -> app_context`.
   - Run `specter_review_board` for 4-persona debate + Design-Time Security Agent checks before gate approval.
4. **Gate Approval (`specter_approve_gate` / `specter_open_gate_pane`):**
   - Sign stage transitions cryptographically with Ed25519 + in-toto v1 DSSE envelopes.
5. **Work Order Delivery (`specter_work_order` + `specter_run_coding_agent` + `specter_record_commit_provenance`):**
   - Pull approved context with `specter_get_app_context`.
   - Prepare commit tags using `specter_work_order` (`action: "prepare_commit"`) → branch `specter/wo-wo-xxx` and `[WO-XXX]` commit prefix.
   - Record delivery provenance linking the coding-agent session to the commit SHA via `specter_record_commit_provenance`.
6. **CLI Shortcuts:**
   - `specter tools scan` — read-only local CLI & agent integration audit
   - `specter graph [path]` — Code Knowledge Graph + 6 Architecture Rules
   - `specter security-scan [path]` — local `gitleaks`/`trivy`/`osv-scanner`/`bandit`/`cargo-audit` runner
   - `specter integrate status` — check MCP registration across all local coding agents
