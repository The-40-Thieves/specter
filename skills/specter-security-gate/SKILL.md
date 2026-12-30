---
name: specter-security-gate
description: Enforce Specter's security posture using Regorus OPA Rego v1 policy packs, SpecterVeil PII/secret shielding, local security scanner bridges, and Ed25519 DSSE attestations.
---

# Specter Security Gate Workflow

Use this skill before promoting specs, executing prompts with external models, or merging code changes.

## Standard Security Checks
1. **Shield Prompts & Logs:** Call `specter_veil_scan` before sending sensitive context or user payloads to external agents or APIs. Secrets always force irreversible masking.
2. **Run Local Scanners:** Call `specter_run_security_tools` to run installed CLIs (`gitleaks`, `trivy`, `osv-scanner`, `bandit`, `cargo-audit`) and normalize findings.
3. **Evaluate Policy Packs:** Call `specter_policy_evaluate` against the embedded Regorus OPA Rego v1 packs (see `references/policy-packs.md`).
4. **Verify Provenance:** Call `specter_verify_provenance` on DSSE envelopes and `specter_attest_agent_decision` to record signed agent decisions with RFC 6962 TransparencyBundles.
5. **Enforce Tenant Isolation:** Verify all database changes maintain PostgreSQL 17 `FORCE ROW LEVEL SECURITY` and strict parameterized queries.
