//! Structured output contract for pipeline stage artifacts.
//!
//! Rego treats a missing field as undefined, so a `deny` rule that reads one never fires.
//! The contract therefore requires every field the built-in policy packs read, with the type
//! they expect. Whether the values are acceptable stays a policy decision.
//! Extra fields are allowed and remain visible to custom policies.

use crate::domain::Stage;
use serde_json::Value;
use std::collections::HashSet;

/// Key written by releases that stored template JSON next to unvalidated model text.
const LEGACY_NARRATIVE_KEY: &str = "llm_narrative";

#[derive(Debug, Clone, Copy)]
enum Kind {
    Text,
    NonEmptyText,
    Bool,
    PositiveInt,
    TextList,
    Object,
    OneOf(&'static [&'static str]),
    ObjectList(&'static [Field]),
}

/// A dotted path relative to the enclosing object.
#[derive(Debug, Clone, Copy)]
struct Field {
    path: &'static str,
    kind: Kind,
    required: bool,
}

const fn req(path: &'static str, kind: Kind) -> Field {
    Field {
        path,
        kind,
        required: true,
    }
}

const fn opt(path: &'static str, kind: Kind) -> Field {
    Field {
        path,
        kind,
        required: false,
    }
}

const SUMMARY: Field = req("summary", Kind::Text);
const CLASSIFICATION: Kind = Kind::OneOf(&["public", "internal", "confidential", "regulated"]);

const FINDING: &[Field] = &[
    req(
        "severity",
        Kind::OneOf(&["critical", "high", "medium", "low", "info"]),
    ),
    req("rule_id", Kind::NonEmptyText),
    req("file", Kind::Text),
    req("line", Kind::PositiveInt),
    req("message", Kind::Text),
];

/// Checked on every stage so a wrong type cannot hide a value from a policy.
const POLICY_INPUTS: &[Field] = &[
    opt("data_classification", CLASSIFICATION),
    opt("security", Kind::Object),
    opt("security.auth_required", Kind::Bool),
    opt("security.tenant_isolation", Kind::Bool),
    opt("security.encryption_at_rest", Kind::Bool),
    opt("security.outbound_allowlist", Kind::TextList),
    opt("governance", Kind::Object),
    opt("governance.audit_logging", Kind::Bool),
    opt("governance.retention_days", Kind::PositiveInt),
    opt("governance.roles", Kind::TextList),
    opt("api", Kind::Object),
    opt("api.versioned", Kind::Bool),
    opt("api.explicit_timeouts", Kind::Bool),
    opt("api.unbounded_queries", Kind::Bool),
    opt("findings", Kind::ObjectList(FINDING)),
];

const INTENT: &[Field] = &[
    SUMMARY,
    req("goals", Kind::TextList),
    opt("non_goals", Kind::TextList),
    req("data_classification", CLASSIFICATION),
];

const REQUIREMENTS: &[Field] = &[
    SUMMARY,
    req("data_classification", CLASSIFICATION),
    req("security.auth_required", Kind::Bool),
    req("security.tenant_isolation", Kind::Bool),
    req("security.encryption_at_rest", Kind::Bool),
    req("governance.audit_logging", Kind::Bool),
    req("governance.retention_days", Kind::PositiveInt),
];

const OPTION: &[Field] = &[
    req("id", Kind::NonEmptyText),
    req("name", Kind::NonEmptyText),
    req("pros", Kind::TextList),
    req("cons", Kind::TextList),
    req("rationale", Kind::NonEmptyText),
];

const ARCHITECTURE: &[Field] = &[
    SUMMARY,
    req("options", Kind::ObjectList(OPTION)),
    req("data_classification", CLASSIFICATION),
    req("security.auth_required", Kind::Bool),
    req("security.tenant_isolation", Kind::Bool),
    req("security.encryption_at_rest", Kind::Bool),
    req("governance.audit_logging", Kind::Bool),
    req("governance.retention_days", Kind::PositiveInt),
    req("api.versioned", Kind::Bool),
    req("api.explicit_timeouts", Kind::Bool),
    req("api.unbounded_queries", Kind::Bool),
];

const USER_STORIES: &[Field] = &[req(
    "stories",
    Kind::ObjectList(&[
        req("id", Kind::NonEmptyText),
        req("title", Kind::NonEmptyText),
        req("acceptance_criteria", Kind::TextList),
    ]),
)];

const QA_TESTS: &[Field] = &[req(
    "cases",
    Kind::ObjectList(&[
        req("id", Kind::NonEmptyText),
        req("story_id", Kind::NonEmptyText),
        req("type", Kind::NonEmptyText),
        req("assertion", Kind::NonEmptyText),
    ]),
)];

const SUMMARY_ONLY: &[Field] = &[SUMMARY];

fn stage_fields(stage: Stage) -> &'static [Field] {
    match stage {
        Stage::Intent => INTENT,
        Stage::Brd | Stage::Prd | Stage::PrdSpec => REQUIREMENTS,
        Stage::Architecture => ARCHITECTURE,
        Stage::UserStories => USER_STORIES,
        Stage::QaTests => QA_TESTS,
        Stage::Assessment | Stage::UiDesign | Stage::AppContext => SUMMARY_ONLY,
    }
}

/// Check stage content against the contract. An empty result means it conforms.
///
/// Messages name fields only. Values are never echoed because they may be sensitive.
#[must_use]
pub fn validate_stage_content(stage: Stage, content: &Value) -> Vec<String> {
    if !content.is_object() {
        return vec!["content: must be a JSON object".into()];
    }
    let mut errors = Vec::new();
    if content.get("stage").and_then(Value::as_str) != Some(stage.as_str()) {
        errors.push(format!("content.stage: must be \"{}\"", stage.as_str()));
    }
    if content.get(LEGACY_NARRATIVE_KEY).is_some() {
        errors.push(format!(
            "content.{LEGACY_NARRATIVE_KEY}: not allowed, regenerate this artifact"
        ));
    }
    // Set by Specter from its own detector, so it is not part of the model instructions.
    if !content
        .pointer("/flags/has_hardcoded_secrets")
        .is_some_and(Value::is_boolean)
    {
        errors.push("content.flags.has_hardcoded_secrets: must be true or false".into());
    }
    check_fields(content, stage_fields(stage), "content", &mut errors);
    check_fields(content, POLICY_INPUTS, "content", &mut errors);

    if let Some(options) = content.get("options").and_then(Value::as_array) {
        let mut seen = HashSet::new();
        let mut ids = options.iter().filter_map(|o| o.get("id")?.as_str());
        if !ids.all(|id| seen.insert(id.trim())) {
            errors.push("content.options: ids must be unique".into());
        }
    }
    errors.sort();
    errors.dedup();
    errors
}

fn check_fields(object: &Value, fields: &[Field], at: &str, errors: &mut Vec<String>) {
    for field in fields {
        let found = field
            .path
            .split('.')
            .try_fold(object, |value, key| value.get(key));
        let path = format!("{at}.{}", field.path);
        match found {
            Some(value) => check_value(value, field.kind, &path, errors),
            None if field.required => errors.push(format!("{path}: is required")),
            None => {}
        }
    }
}

fn check_value(value: &Value, kind: Kind, path: &str, errors: &mut Vec<String>) {
    let non_empty = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    let valid = match kind {
        Kind::Text => value.is_string(),
        Kind::NonEmptyText => non_empty(value),
        Kind::Bool => value.is_boolean(),
        Kind::PositiveInt => value.as_u64().is_some_and(|n| n > 0),
        Kind::TextList => value
            .as_array()
            .is_some_and(|items| items.iter().all(non_empty)),
        Kind::Object => value.is_object(),
        Kind::OneOf(allowed) => value.as_str().is_some_and(|s| allowed.contains(&s)),
        Kind::ObjectList(fields) => match value.as_array() {
            Some(items) => {
                for (index, item) in items.iter().enumerate() {
                    let item_path = format!("{path}[{index}]");
                    if item.is_object() {
                        check_fields(item, fields, &item_path, errors);
                    } else {
                        errors.push(format!("{item_path}: must be an object"));
                    }
                }
                true
            }
            None => false,
        },
    };
    if !valid {
        errors.push(format!("{path}: must be {}", describe(kind)));
    }
}

fn describe(kind: Kind) -> String {
    match kind {
        Kind::Text => "a string".into(),
        Kind::NonEmptyText => "a non-empty string".into(),
        Kind::Bool => "true or false".into(),
        Kind::PositiveInt => "a positive integer".into(),
        Kind::TextList => "an array of non-empty strings".into(),
        Kind::Object => "an object".into(),
        Kind::OneOf(allowed) => format!("one of {}", allowed.join(", ")),
        Kind::ObjectList(_) => "an array of objects".into(),
    }
}

/// Response instructions derived from the same field table that validates the answer.
#[must_use]
pub fn stage_output_instructions(stage: Stage) -> String {
    let mut out = format!(
        "Respond with exactly one JSON object and no other text. It has two keys: \
         \"title\" (a non-empty string) and \"content\" (an object).\n\
         Describe the design truthfully. The values are checked by policy gates.\n\
         Fields of \"content\":\n- stage: always \"{}\"\n",
        stage.as_str()
    );
    list_fields(stage_fields(stage), "", &mut out);
    out.push_str("Further fields are allowed when they add relevant detail.\n");
    out.push_str("Where applicable, use these names and types:\n");
    let required: HashSet<&str> = stage_fields(stage).iter().map(|f| f.path).collect();
    let extra: Vec<Field> = POLICY_INPUTS
        .iter()
        .filter(|f| !required.contains(f.path) && !matches!(f.kind, Kind::Object))
        .copied()
        .collect();
    list_fields(&extra, "", &mut out);
    out
}

fn list_fields(fields: &[Field], prefix: &str, out: &mut String) {
    for field in fields {
        let need = if field.required {
            "required"
        } else {
            "optional"
        };
        let path = format!("{prefix}{}", field.path);
        out.push_str(&format!("- {path}: {} ({need})\n", describe(field.kind)));
        if let Kind::ObjectList(items) = field.kind {
            list_fields(items, &format!("{path}[]."), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn architecture() -> Value {
        json!({
            "stage": "architecture",
            "summary": "Two options",
            "options": [
                {"id": "a", "name": "A", "pros": ["x"], "cons": [], "rationale": "r"},
                {"id": "b", "name": "B", "pros": [], "cons": ["y"], "rationale": "r"}
            ],
            "data_classification": "internal",
            "security": {"auth_required": true, "tenant_isolation": true, "encryption_at_rest": true},
            "governance": {"audit_logging": true, "retention_days": 30},
            "api": {"versioned": true, "explicit_timeouts": true, "unbounded_queries": false},
            "flags": {"has_hardcoded_secrets": false}
        })
    }

    #[test]
    fn accepts_conforming_content_with_extra_fields() {
        let mut content = architecture();
        content["deployment"] = json!({"region": "eu"});
        assert!(validate_stage_content(Stage::Architecture, &content).is_empty());
        // Too few options or disabled controls are policy decisions, not contract errors.
        content["options"] = json!([]);
        content["security"]["auth_required"] = json!(false);
        assert!(validate_stage_content(Stage::Architecture, &content).is_empty());
    }

    #[test]
    fn rejects_values_that_would_hide_from_policies() {
        for (pointer, value) in [
            ("/stage", json!("intent")),
            ("/security/auth_required", json!("false")),
            ("/security", json!("none")),
            ("/api", Value::Null),
            ("/data_classification", json!("Regulated")),
            ("/options", json!({"a": 1})),
            ("/options/1/id", json!("a")),
            ("/governance/retention_days", json!(0)),
            ("/flags/has_hardcoded_secrets", json!("no")),
        ] {
            let mut content = architecture();
            *content.pointer_mut(pointer).unwrap() = value;
            assert!(
                !validate_stage_content(Stage::Architecture, &content).is_empty(),
                "{pointer}"
            );
        }
        let mut content = architecture();
        content["findings"] = json!([{"severity": "critical", "rule_id": "SEC-1"}]);
        let errors = validate_stage_content(Stage::Architecture, &content);
        assert!(errors.contains(&"content.findings[0].file: is required".to_string()));
    }

    #[test]
    fn rejects_legacy_template_content() {
        let mut content = architecture();
        content["llm_narrative"] = json!("private model text");
        let errors = validate_stage_content(Stage::Architecture, &content);
        assert_eq!(errors.len(), 1);
        assert!(!errors[0].contains("private"));
    }

    #[test]
    fn instructions_name_every_required_field() {
        for stage in Stage::ALL_CANONICAL {
            let text = stage_output_instructions(stage);
            for field in stage_fields(stage) {
                assert!(text.contains(&format!("- {}: ", field.path)));
            }
        }
    }
}
