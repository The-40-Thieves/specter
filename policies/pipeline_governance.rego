package specter.pipeline_governance

import rego.v1

# Architecture stage must evaluate at least 2 options with trade-offs.
deny contains msg if {
    input.stage == "architecture"
    count(input.options) < 2
    msg := "GOV-ARCH-001: Architecture stage must compare at least 2 options with trade-off rationale."
}

# Every user story must include at least one acceptance criterion.
deny contains msg if {
    input.stage == "user_stories"
    some story in input.stories
    count(story.acceptance_criteria) < 1
    msg := sprintf("GOV-STORY-001: User story '%s' must define at least 1 acceptance criterion.", [story.title])
}

# Gate approvals require non-empty intent/summary text.
deny contains msg if {
    input.stage == "intent"
    count(trim_space(input.summary)) < 10
    msg := "GOV-INTENT-001: Intent summary must be at least 10 characters."
}

warn contains msg if {
    input.stage == "user_stories"
    count(input.stories) == 0
    msg := "GOV-STORY-002: No user stories found in artifact payload."
}
