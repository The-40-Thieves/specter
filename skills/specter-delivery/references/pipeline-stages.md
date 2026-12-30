# Specter Pipeline Stages Reference

| Stage | Purpose | Required Prior Gate |
|---|---|---|
| `assessment` | Baseline SpecterScore, risks, and modernization posture | None |
| `intent` | Goals, non-goals, constraints, and success metrics | `assessment` (optional for greenfield) |
| `prd_spec` | Functional and non-functional requirements | `intent` |
| `architecture` | 3 trade-off options, security boundaries, and failure modes | `prd_spec` + selected option |
| `user_stories` | Actionable `[WO-XXX]` work orders and acceptance criteria | `architecture` |
| `qa_tests` | Property-based, integration, and regression test plans | `user_stories` |
| `app_context` | Canonical SHA-256 snapshot consumed by coding agents | `qa_tests` |

All approved gates emit an Ed25519-signed in-toto v1 DSSE envelope verifiable offline via `specter verify` or `specter_verify_provenance`.
