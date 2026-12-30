---
name: specter-architecture-graph
description: Analyze repository structure, PageRank hotspots, blast radius, dead symbols, and the 6 Architecture Rules using Specter's tree-sitter knowledge and symbol graphs.
---

# Specter Architecture & Symbol Graph Workflow

Use this skill when scoping refactors, reviewing large PRs, diagnosing coupling, or running deterministic AST recipes.

## Analysis Sequence
1. **Repository Health:** Run `specter_scan_repo` (or open `specter_open_score_pane`) to establish the 8-dimension SpecterScore baseline.
2. **Module Knowledge Graph:** Call `specter_code_graph` to inspect PageRank hotspots, blast radius, clone pairs, git co-changes, and the 6 Architecture Rules (see `references/architecture-rules.md`).
3. **Symbol-Level Call Graph:** Call `specter_symbol_graph` for caller/callee fan-in, reverse-BFS blast radius, dead-symbol candidates, and optional SCIP JSON ingestion.
4. **Deterministic Refactors:** Preview and apply AST refactoring recipes via `specter_run_recipe` (`clippy`, `rustfmt`, `ruff`, `biome`, `eslint`, `gofmt`, OpenRewrite).
5. **Enforce Modularity:** Keep every source file strictly under 600 LOC with clear domain/I/O/presentation boundaries.
