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
            // After complete blocks, a remaining header makes the entire suffix unsafe.
            (
                "private_key_header",
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*\z",
            ),
            // Match the authority before provider tokens or Veil's reversible email rule.
            (
                "url_credentials",
                r"(?i)\b[a-z][a-z0-9+.-]*://[^\s:/?#@]*:[^\s/?#]+@[^\s/?#]*",
            ),
            ("aws_access_key", r"(?:AKIA|ASIA)[0-9A-Z]{16}"),
            ("slack_token", r"\bxox[abprs]-[0-9A-Za-z_-]{10,}"),
            ("stripe_key", r"\b(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}"),
            ("hf_token", r"\bhf_[A-Za-z0-9]{30,}"),
            ("gitlab_token", r"\bglpat-[A-Za-z0-9_-]{20,}"),
            ("npm_token", r"\bnpm_[A-Za-z0-9]{36,}"),
            ("bearer_token", r"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{24,}"),
            (
                "github_token",
                r"(?:gh[pousr]|github_pat)_[A-Za-z0-9_]{20,}",
            ),
            ("anthropic_key", r"sk-ant-[A-Za-z0-9_-]{20,}"),
            // Embedded keys need a recognizable project prefix or token run;
            // unrestricted suffixes would also match the end of `task-...`.
            ("openai_key", r"\bsk-[A-Za-z0-9_-]{20,}|sk-(?:proj-|svcacct-)[A-Za-z0-9_-]{15,}|sk-[A-Za-z0-9_]{20,}[A-Za-z0-9_-]*"),
            ("google_api_key", r"AIza[0-9A-Za-z_-]{30,}"),
            ("xai_key", r"xai-[A-Za-z0-9_-]{20,}"),
            ("linear_key", r"lin_api_[A-Za-z0-9]{20,}"),
            (
                "jwt",
                r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
            ),
        ];
        defs.into_iter()
            .map(|(name, pat)| (name, Regex::new(pat).expect("valid secret rule")))
            .collect()
    })
}

/// Redact known credential patterns from `input`.
#[must_use]
pub fn redact_secrets(input: &str) -> RedactionResult {
    redact_with(input, |name| format!("[REDACTED:{name}]"))
}

pub(crate) fn redact_with(input: &str, marker: impl Fn(&str) -> String) -> RedactionResult {
    let mut out = input.to_string();
    let mut match_count = 0usize;
    let mut rule_hits = Vec::new();
    for (name, re) in rules() {
        let count = re.find_iter(&out).count();
        if count > 0 {
            match_count += count;
            rule_hits.push(*name);
            out = re.replace_all(&out, marker(name)).into_owned();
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
mod pem_tests {
    use super::*;
    use crate::veil::{VeilMode, veil_process};

    #[test]
    fn masks_complete_then_truncated_key_through_eof() {
        let label = "RSA PRIVATE KEY";
        let input = format!(
            "before -----BEGIN {label}-----\nfirst\n-----END {label}----- between \
             -----BEGIN {label}-----\r\nfragment\r\nmore\r\n-----END RSA PRI"
        );
        let result = redact_secrets(&input);
        assert_eq!(result.match_count, 2);
        assert_eq!(
            result.redacted,
            "before [REDACTED:private_key_block] between [REDACTED:private_key_header]"
        );
        for mode in [VeilMode::Reversible, VeilMode::IrreversibleLog] {
            let veil = veil_process(&input, mode);
            assert_eq!(veil.counts.secrets, 2);
            assert_eq!(
                veil.transformed,
                "before [MASKED_SECRET] between [MASKED_SECRET]"
            );
            assert!(veil.token_map.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::veil::{VeilAction, VeilMode, veil_process};

    fn check_secret(secret: &str, rule: &str) {
        let input = format!("before {secret} after");
        let result = redact_secrets(&input);
        assert_eq!(result.rule_hits, [rule]);
        assert_eq!(result.redacted, format!("before [REDACTED:{rule}] after"));
        assert!(has_potential_secret(&input));
        for mode in [VeilMode::Reversible, VeilMode::IrreversibleLog] {
            let veil = veil_process(&format!("me@example.org {input}"), mode);
            assert_eq!(veil.action, VeilAction::Mask);
            assert_eq!(veil.counts.secrets, 1);
            assert!(veil.token_map.is_empty());
            assert!(veil.transformed.ends_with("before [MASKED_SECRET] after"));
        }
    }

    #[test]
    fn embedded_keys_are_masked_without_dropping_prefixes() {
        for prefix in ["prefix_", "x", "9"] {
            for kind in ["sk-proj-", "sk-"] {
                let input = format!("{prefix}{kind}{}", "aB1".repeat(12));
                assert!(has_potential_secret(&input));
                assert_eq!(
                    redact_secrets(&input).redacted,
                    format!("{prefix}[REDACTED:openai_key]")
                );
                for mode in [VeilMode::Reversible, VeilMode::IrreversibleLog] {
                    let veil = veil_process(&input, mode);
                    assert_eq!(veil.transformed, format!("{prefix}[MASKED_SECRET]"));
                    assert!(veil.token_map.is_empty());
                }
            }
        }
    }

    #[test]
    fn ordinary_hyphenated_text_is_not_a_key() {
        assert!(!has_potential_secret("task-orchestration-engine"));
        check_secret(&format!("sk-{}", "x".repeat(22)), "openai_key");
    }

    #[test]
    fn slack() {
        check_secret(&format!("xoxb-123-{}", "z".repeat(24)), "slack_token");
    }

    #[test]
    fn stripe() {
        for prefix in ["sk_live_", "rk_test_"] {
            check_secret(&format!("{prefix}{}", "a".repeat(24)), "stripe_key");
        }
    }

    #[test]
    fn hugging_face() {
        check_secret(&format!("hf_{}", "a".repeat(34)), "hf_token");
    }

    #[test]
    fn gitlab() {
        check_secret(&format!("glpat-{}-", "a".repeat(19)), "gitlab_token");
    }

    #[test]
    fn npm() {
        check_secret(&format!("npm_{}", "a".repeat(36)), "npm_token");
    }

    #[test]
    fn temporary_aws() {
        check_secret(&format!("ASIA{}", "X".repeat(16)), "aws_access_key");
    }

    #[test]
    fn url_credentials_are_secrets_not_reversible_email() {
        for host in ["localhost", "db.example.org", "[::1]"] {
            let url = format!("postgresql://{}@{host}:5432/db", "user:a:b%40c");
            assert_eq!(redact_secrets(&url).rule_hits, ["url_credentials"]);
            let result = veil_process(&url, VeilMode::Reversible);
            assert_eq!(result.action, VeilAction::Mask);
            assert_eq!(result.transformed, "[MASKED_SECRET]/db");
            assert!(result.token_map.is_empty());
        }
        assert!(!has_potential_secret("https://example.org/path/a:b@host"));
    }

    #[test]
    fn redacts_tokens_without_touching_plain_text() {
        let sample = format!("token = {}{} ok", "ghp_", "AbCdEf1234567890AbCdEf12");
        let res = redact_secrets(&sample);
        assert_eq!(res.match_count, 1);
        assert!(res.redacted.contains("[REDACTED:github_token]"));
        assert!(!has_potential_secret(&res.redacted));
    }
}
