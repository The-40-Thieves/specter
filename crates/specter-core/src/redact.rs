//! Deterministic secret redaction applied before storage, scanning, or LLM dispatch.

use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct RedactionResult {
    pub redacted: String,
    pub match_count: usize,
    pub rule_hits: Vec<&'static str>,
}

fn rules() -> &'static [(&'static str, Regex)] {
    static RULES: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    RULES.get_or_init(|| {
        let defs = [
            (
                "private_key_block",
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            ),
            ("aws_access_key", r"\bAKIA[0-9A-Z]{16}\b"),
            (
                "github_token",
                r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9_]{20,}\b",
            ),
            ("openai_key", r"\bsk-(?:proj-)?[A-Za-z0-9_-]{24,}\b"),
            ("anthropic_key", r"\bsk-ant-[A-Za-z0-9_-]{20,}\b"),
            ("google_api_key", r"\bAIza[0-9A-Za-z_-]{35}\b"),
            ("bearer_token", r"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{24,}"),
        ];
        defs.into_iter()
            .filter_map(|(name, pat)| Regex::new(pat).ok().map(|r| (name, r)))
            .collect()
    })
}

/// Redact known credential patterns from `input`.
#[must_use]
pub fn redact_secrets(input: &str) -> RedactionResult {
    let mut out = input.to_string();
    let mut match_count = 0usize;
    let mut rule_hits = Vec::new();
    for (name, re) in rules() {
        let count = re.find_iter(&out).count();
        if count > 0 {
            match_count += count;
            rule_hits.push(*name);
            out = re
                .replace_all(&out, format!("[REDACTED:{name}]"))
                .into_owned();
        }
    }
    RedactionResult {
        redacted: out,
        match_count,
        rule_hits,
    }
}

/// Returns `true` if `input` appears to contain any hardcoded secret pattern.
#[must_use]
pub fn has_potential_secret(input: &str) -> bool {
    rules().iter().any(|(_, re)| re.is_match(input))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_without_touching_plain_text() {
        let sample = format!("token = {}{} ok", "ghp_", "AbCdEf1234567890AbCdEf12");
        let res = redact_secrets(&sample);
        assert_eq!(res.match_count, 1);
        assert!(res.redacted.contains("[REDACTED:github_token]"));
        assert!(!has_potential_secret(&res.redacted));
    }
}
