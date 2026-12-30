# Embedded Regorus Policy Packs

| Pack ID | Focus | Blocking Conditions |
|---|---|---|
| `owasp_security` | OWASP Top 10 & ASVS controls | Hardcoded secrets, unparameterized SQL, shell interpolation, path traversal |
| `nist_csf` | NIST CSF 2.0 & IR 8547 PQC posture | Missing crypto hygiene, critical unmitigated vulnerabilities |
| `api_standards` | REST/MCP contract integrity | Missing auth/RBAC on mutating routes, unbounded queries |
| `pipeline_governance` | Spec-first stage discipline | Skipping prerequisite gates, missing selected architecture option |

Every evaluation records `pack_bundle_sha256`, `input_sha256`, `passed`, `violations`, and `warnings` inside the signed gate attestation.
