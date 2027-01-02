# GitHub verification (THE-2537)

`POST /webhooks/github` is an evidence receiver, not an approval, merge, or Linear publisher. A `202` means a verified record was synced to disk. No dry-run fallback or delivery occurs. The separate manual Linear issue-creation route is not part of this flow.

Configure the server for **one** operator-managed binding:

- `GITHUB_WEBHOOK_SECRET`: unique high-entropy repository webhook secret from secret storage. Send JSON over TLS with `X-Hub-Signature-256`, `X-GitHub-Event` and `X-GitHub-Delivery` (UUID).
- `GITHUB_TOKEN`: provision a repository-scoped credential with read access to metadata, contents, checks and pull requests, including GitHub GraphQL. Rotate externally. Do not grant write permissions.
- `SPECTER_GITHUB_BINDING`: JSON as below. Replace UUIDs, numeric repository ID, canonical owner/name and exact check names and **GitHub App IDs** (not installation IDs). Configure only trusted producers; protect workflow definitions and prevent untrusted jobs from reusing required names within the same app. The existing tenant project must have the exact HTTPS GitHub URL (optional `.git`) and matching default branch. No tenant or project is taken from request headers or body.
- `SPECTER_GITHUB_EVIDENCE_DIR`: pre-existing absolute, private, persistent directory, outside the checkout, writable only by the server. Use one instance or a shared filesystem with coherent file locks and durable sync. Do not truncate or rotate away replay state. Back up and monitor ledger size: each request scans its binding's history.

```json
{"org_id":"00000000-0000-0000-0000-000000000001","project_id":"00000000-0000-0000-0000-000000000002","repository":"example/service","repository_id":123456,"required_checks":{"build":15368,"test":15368}}
```

Supported triggers: `pull_request` opened/reopened/synchronize/ready_for_review, `pull_request_review` submitted, and configured `check_run` completed with exactly one linked PR. The signed event time must be no more than ten minutes old, not future, and strictly newer than previous receipts for that PR. Equal timestamps fail closed. Keep clocks synchronized.

`github-{org_id}-{project_id}-{repository_id}.jsonl` stores a `received` reservation before network reads and a separate `verified` entry only if still current. Delivery UUID and raw body SHA-256 independently prevent replay, even after failures or restart. Failed attempts remain reserved; use a new legitimate event after resolving a failure. A partial line blocks processing; restore from trusted storage before resuming.

Verification requires complete latest REST check runs on the signed SHA, exactly one successful completed run per configured name/app, then a GraphQL read of the open non-draft PR with identical repository, number, base and head, `APPROVED` decision and a current-head approval from a reviewer with push access. A triggering check or review must itself match live evidence. Missing permissions, partial responses, pagination beyond 100, ambiguous matches and API failures never yield verification. Records include the target, policy, timestamps, matched run and review IDs, not tokens or raw payloads. This is point-in-time evidence; never use a historical verified row as current authorization. Any future delivery must independently revalidate current state.
