package specter.owasp_security

import rego.v1

# Deny hardcoded secrets flagged in artifact text or scan findings.
deny contains msg if {
    input.flags.has_hardcoded_secrets == true
    msg := "OWASP-A02: Hardcoded secret detected; route credentials through environment or secret manager."
}

# Deny missing tenant isolation or authentication controls on architecture specs.
deny contains msg if {
    input.stage == "architecture"
    input.security.auth_required == false
    msg := "OWASP-A01: Architecture spec explicitly disables authentication; zero-trust requires authenticated boundaries."
}

deny contains msg if {
    input.stage == "architecture"
    input.security.tenant_isolation == false
    msg := "OWASP-A01: Multi-tenant architecture must enforce tenant isolation (e.g., Postgres FORCE RLS)."
}

# Deny critical SQL injection or command injection findings during scan gates.
deny contains msg if {
    some finding in input.findings
    finding.severity == "critical"
    startswith(finding.rule_id, "SEC-")
    msg := sprintf("OWASP-A03: Critical security finding %s at %s:%d — %s", [finding.rule_id, finding.file, finding.line, finding.message])
}

warn contains msg if {
    input.stage == "prd_spec"
    not input.security.outbound_allowlist
    msg := "OWASP-A10: PRD-Spec does not declare an outbound host allowlist for external integrations."
}
