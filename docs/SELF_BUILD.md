# Specter builds Specter

## Local replay (THE-2542)

Run from a trusted checkout with the pinned Git history and Cargo dependencies cached. `python scripts/self_build.py` creates a temporary detached worktree at `004c3a6`, installs only the candidate redaction tests, requires seven specific failures, then applies the two local source files and runs the full core library suite. It neither calls an agent nor changes the source branch. The report binds the local file bytes and the reviewed input snapshot in `scripts/the-2287.json`. This is a manual correction replay, not proof of release.

For signed local evidence, build `cargo build --locked -p specter-core --example reference_evidence` and pipe the successful JSON report into `target/debug/examples/reference_evidence`, saving stdout outside the checkout. Use `specter verify <file>` to check the envelope. The ephemeral key provides integrity, not a trusted reviewer identity. A trusted signature, independent review and GitHub evidence for the actual candidate commit remain separate delivery requirements.

## Review before execution (THE-2534, THE-2535)

Apply the repository migrations to a test database first. Review the snapshot against Linear, refresh its blockers and substitute the actual independent reviewer's authenticated subject for `security-reviewer`. Submit the JSON to `POST /api/v1/projects/{id}/work-orders` or add `project_id` and `action: import_linear` to MCP `specter_work_order`. This is snapshot import, not continuous sync. A pre-existing manual code will conflict: never overwrite its history. Use a distinct draft code or a separate project for rehearsal. Treat source text as untrusted. The reviewer must inspect the scope and acceptance checks and POST the returned `revision` as JSON to `/api/v1/work-orders/{id}/approve`. A changed draft needs fresh review.

Live execution requires `DATABASE_URL`, `SPECTER_AGENT_PROJECT_ID`, `SPECTER_AGENT_REPO` (absolute, within allowed workspaces), `SPECTER_AGENT_RUNNER` and `SPECTER_AGENT_VERIFY_JSON` (nonempty argv array, e.g. `["cargo","test","--locked","-p","specter-core"]`). Use a dedicated trusted worker without production credentials. Git worktrees isolate edits, not OS permissions or network access. Shared HTTP deployments also require authenticated writer access and explicit remote execution enablement. CLI uses the personal tenant. Do not enable shared execution on an untrusted host.

CLI `agent run`, MCP `specter_run_coding_agent`, and project endpoints `coding-agent/run`, `automation/run` and `coding-agent/batch` share the dispatch policy. Single and automation HTTP calls use `runner`, `story_code`, `prompt`, `dry_run` (default true). Batch accepts `runner`, `execute` and `mode` (live: sequential only, up to 20). CLI and MCP use `execute`. Live prompts come from reviewed fields; caller publication, custom ACP and verifier overrides are rejected. Abort on a failed run; don't retry blindly if evidence storage fails.

## Recovery and tests (THE-2536, THE-2537)

Inspect the returned `recovery_path` and `manifest.json` under `.git/specter-recovery`. Treat the adjacent binary patch as sensitive. In a fresh checkout at `base_sha`, run `git apply --check` then `git apply --index` with the absolute patch path and compare `git write-tree` with `tree_sha`. Empty changes need no application. On storage failure inspect the retained workspace instead. See [GitHub evidence](../crates/specter-connectors/GITHUB.md) for trusted checks and replay handling.

Build `cargo build --locked --bin specter`. Set `SPECTER_E2E_DATABASE_URL` to a migrated disposable PostgreSQL database on 127.0.0.1, then run `python scripts/dispatch_parity.py`. It imports the real snapshot twice without approving it, and uses separate synthetic identities and a compiled local test runner in a disposable clone to exercise denied and approved dispatch. It creates test projects; discard the test database afterwards. No real model, PR or deployment is involved.
