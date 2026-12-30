package specter.api_standards

import rego.v1

warn contains msg if {
    input.stage == "architecture"
    not input.api.versioned
    msg := "API-001: Architecture APIs should declare explicit versioning (e.g., /api/v1)."
}

warn contains msg if {
    input.stage == "architecture"
    not input.api.explicit_timeouts
    msg := "API-002: External HTTP/DB calls must declare explicit timeouts."
}

deny contains msg if {
    input.stage == "architecture"
    input.api.unbounded_queries == true
    msg := "API-003: Unbounded list queries are forbidden; enforce pagination limits."
}
