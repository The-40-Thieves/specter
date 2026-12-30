package specter.nist_csf

import rego.v1

# Require audit logging on enterprise architectures and PRDs.
warn contains msg if {
    input.stage == "architecture"
    not input.governance.audit_logging
    msg := "NIST-DE.CM: Architecture spec should explicitly define immutable audit logging."
}

# Deny specs claiming regulated data without a data classification level.
deny contains msg if {
    input.data_classification == "regulated"
    not input.security.encryption_at_rest
    msg := "NIST-PR.DS: Regulated data classification requires encryption at rest."
}

deny contains msg if {
    input.data_classification == "regulated"
    not input.governance.retention_days
    msg := "NIST-PR.DS: Regulated data requires an explicit retention policy (retention_days)."
}

warn contains msg if {
    input.stage == "prd_spec"
    not input.governance.roles
    msg := "NIST-PR.AA: PRD-Spec should enumerate RBAC roles responsible for each stage."
}
