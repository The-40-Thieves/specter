//! Turns a live model response into a validated stage artifact.
//!
//! The Markdown shown to reviewers is rendered from the validated JSON, so it cannot say
//! something different from the content that policy gates evaluate.

use serde_json::{Map, Value};
use specter_core::{
    Stage, has_potential_secret, redact_secrets, validate_stage_content,
    veil::{VeilMode, veil_process},
};

/// Validated output. Strings are already masked.
#[derive(Debug)]
pub(crate) struct StructuredStage {
    pub title: String,
    pub content: Value,
    pub markdown: String,
}

/// Parse `{"title", "content"}` and check it against the contract for `stage`.
///
/// Errors list field paths and never quote the response, which may hold sensitive text.
pub(crate) fn parse_stage_output(stage: Stage, raw: &str) -> Result<StructuredStage, Vec<String>> {
    let Ok(Value::Object(mut envelope)) = serde_json::from_str(strip_fence(raw)) else {
        return Err(vec!["response must be a single JSON object".into()]);
    };
    let mut errors = Vec::new();
    let title = match envelope.remove("title") {
        Some(Value::String(title)) if !title.trim().is_empty() => title,
        _ => {
            errors.push("title: must be a non-empty string".to_string());
            String::new()
        }
    };
    let mut content = envelope.remove("content").unwrap_or(Value::Null);
    if !envelope.is_empty() {
        errors.push("response must contain only title and content".into());
    }

    let mut has_secret = false;
    let title = mask_text(title.trim(), &mut has_secret);
    mask_strings(&mut content, &mut has_secret);
    record_secret_flag(&mut content, has_secret);
    errors.extend(validate_stage_content(stage, &content));
    if !errors.is_empty() {
        return Err(errors);
    }
    let markdown = render_markdown(&title, &content);
    Ok(StructuredStage {
        title,
        content,
        markdown,
    })
}

/// Accept one Markdown code fence around the whole response, which JSON modes do not all avoid.
fn strip_fence(raw: &str) -> &str {
    let text = raw.trim();
    text.strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
        .map_or(text, |body| {
            body.strip_prefix("json").unwrap_or(body).trim()
        })
}

fn mask_text(text: &str, has_secret: &mut bool) -> String {
    let veiled = veil_process(&redact_secrets(text).redacted, VeilMode::Reversible);
    *has_secret |= has_potential_secret(text) || veiled.counts.secrets > 0;
    veiled.transformed
}

fn mask_strings(value: &mut Value, has_secret: &mut bool) {
    match value {
        Value::String(text) => *text = mask_text(text, has_secret),
        Value::Array(items) => items.iter_mut().for_each(|v| mask_strings(v, has_secret)),
        Value::Object(map) => {
            let entries = std::mem::take(map);
            for (key, mut item) in entries {
                mask_strings(&mut item, has_secret);
                map.insert(mask_text(&key, has_secret), item);
            }
        }
        _ => {}
    }
}

/// The detector can raise the flag but never clears one the model reported.
/// A flag of the wrong type is left in place for validation to reject.
fn record_secret_flag(content: &mut Value, has_secret: bool) {
    let Some(content) = content.as_object_mut() else {
        return;
    };
    let flags = content
        .entry("flags")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(flags) = flags.as_object_mut() {
        let flag = flags
            .entry("has_hardcoded_secrets")
            .or_insert(Value::Bool(false));
        if has_secret && flag.is_boolean() {
            *flag = Value::Bool(true);
        }
    }
}

fn render_markdown(title: &str, content: &Value) -> String {
    let mut out = format!("# {}\n", one_line(title));
    for (key, value) in content.as_object().into_iter().flatten() {
        if key == "stage" {
            continue;
        }
        out.push_str(&format!("\n## {}\n\n", label(key)));
        match scalar(value) {
            Some(text) => out.push_str(&format!("{text}\n")),
            None => render_list(value, 0, &mut out),
        }
    }
    out
}

fn render_list(value: &Value, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    let mut item = |name: Option<String>, value: &Value| {
        let name = name.map(|n| format!("**{n}:** ")).unwrap_or_default();
        match scalar(value) {
            Some(text) => out.push_str(&format!("{indent}- {name}{text}\n")),
            None => {
                out.push_str(&format!("{indent}- {}\n", name.trim_end()));
                render_list(value, depth + 1, out);
            }
        }
    };
    match value {
        Value::Array(items) if items.is_empty() => item(None, &Value::String("none".into())),
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                let name = (scalar(value).is_none()).then(|| format!("Item {}", index + 1));
                item(name, value);
            }
        }
        Value::Object(map) => {
            for (key, value) in map {
                item(Some(label(key)), value);
            }
        }
        _ => {}
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::Array(_) | Value::Object(_) => None,
        Value::String(text) => Some(one_line(text)),
        other => Some(other.to_string()),
    }
}

fn label(key: &str) -> String {
    let words = one_line(&key.replace('_', " "));
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Collapse line breaks so a value cannot introduce headings of its own.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::mock_stage_artifact;
    use serde_json::json;

    fn intent(summary: &str) -> Value {
        json!({
            "title": "Billing intent",
            "content": {
                "stage": "intent",
                "summary": summary,
                "goals": ["Charge customers once"],
                "data_classification": "internal"
            }
        })
    }

    #[test]
    fn keeps_model_values_and_renders_them() {
        let raw = format!("```json\n{}\n```", intent("Replace\n## the billing job"));
        let out = parse_stage_output(Stage::Intent, &raw).unwrap();
        assert_eq!(out.title, "Billing intent");
        assert_eq!(out.content["goals"], json!(["Charge customers once"]));
        assert_eq!(out.content["flags"]["has_hardcoded_secrets"], false);
        assert!(out.markdown.contains("Replace ## the billing job"));
        assert!(out.markdown.contains("- Charge customers once"));
    }

    #[test]
    fn rejects_missing_or_malformed_output() {
        let valid = intent("Replace the billing job").to_string();
        let mut extra = intent("Replace the billing job");
        extra["notes"] = json!("authentication is disabled");
        for raw in [
            "",
            "null",
            "[]",
            "Here is a great intent document.",
            "{\"title\": \"Billing\"}",
            &valid[..valid.len() - 5],
            &format!("Sure!\n{valid}"),
            &format!("{valid}{valid}"),
            &extra.to_string(),
        ] {
            assert!(parse_stage_output(Stage::Intent, raw).is_err(), "{raw}");
        }
        // Valid JSON for another stage does not satisfy this one.
        assert!(parse_stage_output(Stage::Architecture, &valid).is_err());
    }

    #[test]
    fn errors_do_not_quote_the_response() {
        let mut bad = intent("ok");
        bad["content"]["goals"] = json!("private roadmap");
        let errors = parse_stage_output(Stage::Intent, &bad.to_string()).unwrap_err();
        assert!(!errors.join(" ").contains("private"));
    }

    #[test]
    fn detects_and_masks_secrets_the_model_did_not_report() {
        let token = format!("{}{}", "ghp_", "AbCdEf1234567890AbCdEf12");
        let mut raw = intent(&format!("Deploy with {token}"));
        raw["content"]["flags"] = json!({"has_hardcoded_secrets": false});
        let out = parse_stage_output(Stage::Intent, &raw.to_string()).unwrap();
        assert_eq!(out.content["flags"]["has_hardcoded_secrets"], true);
        assert!(!out.content.to_string().contains(&token));
        assert!(!out.markdown.contains(&token));
    }

    #[test]
    fn mock_templates_satisfy_the_contract() {
        for stage in
            Stage::ALL_CANONICAL
                .into_iter()
                .chain([Stage::Brd, Stage::Prd, Stage::UiDesign])
        {
            let (_, content, _) = mock_stage_artifact("Demo", stage, "Build a billing service");
            let errors = validate_stage_content(stage, &content);
            assert!(errors.is_empty(), "{}: {errors:?}", stage.as_str());
        }
    }
}
