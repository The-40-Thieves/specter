//! Stage gate evaluation: output contract, built-in packs and tenant custom policies.

use crate::{PolicyError, PolicyPack, PolicyVerdict, builtin_policy_packs, run_packs, verdict};
use serde_json::Value;
use specter_core::{CustomPolicy, PipelineError, Stage, validate_stage_content};
use uuid::Uuid;

const ALL_STAGES: &str = "all";

/// Normalize a custom policy scope to `all` or a canonical stage name.
#[must_use]
pub fn parse_stage_scope(raw: &str) -> Option<&'static str> {
    if raw.trim().eq_ignore_ascii_case(ALL_STAGES) {
        return Some(ALL_STAGES);
    }
    Stage::parse(raw).map(Stage::as_str)
}

/// Check that custom Rego compiles and declares a rule the gate can query.
pub fn check_custom_rego(rego_source: &str) -> Result<(), PolicyError> {
    crate::load_engine(&[custom_pack("custom", rego_source)], true).map(|_| ())
}

fn custom_pack(name: &str, rego_source: &str) -> PolicyPack {
    PolicyPack::new(
        format!("custom:{name}"),
        "",
        "1.0.0",
        rego_source.to_string(),
    )
}

/// Evaluate everything that applies to one artifact at its approval gate.
///
/// `stage` comes from the stored artifact, not from its content. Policies that belong to
/// another organization or stage, or that are disabled, are skipped. Each custom policy runs
/// in its own engine so it cannot redefine built-in rules or break another policy.
pub fn evaluate_stage_gate(
    org_id: Uuid,
    stage: Stage,
    content: &Value,
    custom_policies: &[CustomPolicy],
) -> Result<PolicyVerdict, PolicyError> {
    let mut packs = builtin_policy_packs();
    let mut findings = run_packs(&packs, content, false)?;
    for error in validate_stage_content(stage, content) {
        findings.block(format!("CONTRACT: {error}"));
    }

    let mut applicable: Vec<&CustomPolicy> = custom_policies
        .iter()
        .filter(|p| p.enabled && p.org_id == org_id)
        .collect();
    applicable.sort_by_key(|p| (&p.name, p.id));
    for policy in applicable {
        match parse_stage_scope(&policy.stage_scope) {
            Some(scope) if scope == ALL_STAGES || scope == stage.as_str() => {}
            Some(_) => continue,
            None => {
                findings.warnings.push(format!(
                    "CUSTOM-POLICY: '{}' has an unknown stage scope and was not enforced.",
                    policy.name
                ));
                continue;
            }
        }
        if policy.rego_source.trim().is_empty() {
            findings.warnings.push(format!(
                "CUSTOM-POLICY: '{}' has no Rego rule and was not enforced.",
                policy.name
            ));
            continue;
        }
        let pack = custom_pack(&policy.name, &policy.rego_source);
        match run_packs(std::slice::from_ref(&pack), content, true) {
            Ok(custom) => {
                for violation in custom.violations {
                    findings.block(violation);
                }
                findings.warnings.extend(custom.warnings);
            }
            Err(_) => {
                tracing::error!(policy_id = %policy.id, "Custom policy could not be loaded");
                findings.block(format!(
                    "POLICY-ERROR: custom policy '{}' could not be loaded.",
                    policy.name
                ));
            }
        }
        packs.push(pack);
    }
    verdict(&packs, content, findings)
}

impl PolicyVerdict {
    /// Reject approval when a blocking violation exists, even on stages where the built-in
    /// packs are advisory.
    pub fn ensure_not_blocked(&self, stage: Stage) -> Result<(), PipelineError> {
        if self.blocking.is_empty() {
            Ok(())
        } else {
            Err(PipelineError::PolicyGateFailed {
                stage: stage.as_str(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ORG: Uuid = Uuid::from_u128(7);

    fn policy(name: &str, scope: &str, rego: &str) -> CustomPolicy {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(1), "org_id": ORG, "team_id": null, "name": name,
            "category": "security", "framework": "OWASP", "stage_scope": scope,
            "rule_description": "", "rego_source": rego, "enabled": true,
            "created_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap()
    }

    fn qa() -> Value {
        json!({
            "stage": "qa_tests",
            "cases": [{"id": "QA-1", "story_id": "WO-1", "type": "manual", "assertion": "works"}],
            "flags": {"has_hardcoded_secrets": false}
        })
    }

    const NO_MANUAL: &str = "package acme.qa\nimport rego.v1\n\
        deny contains msg if {\n some c in input.cases\n c.type == \"manual\"\n \
        msg := \"ACME-1: manual cases are not accepted\"\n}\n";

    fn gate(policies: &[CustomPolicy]) -> PolicyVerdict {
        evaluate_stage_gate(ORG, Stage::QaTests, &qa(), policies).unwrap()
    }

    #[test]
    fn custom_policy_blocks_only_its_stage_and_organization() {
        let baseline = gate(&[]);
        assert!(baseline.passed, "{:?}", baseline.violations);

        for scope in ["qa_tests", " ALL "] {
            let verdict = gate(&[policy("no-manual", scope, NO_MANUAL)]);
            assert_eq!(
                verdict.violations,
                ["ACME-1: manual cases are not accepted"]
            );
            // QA does not require a policy pass, so the denial must block on its own.
            assert!(verdict.ensure_not_blocked(Stage::QaTests).is_err());
            assert!(verdict.pack_names.contains(&"custom:no-manual".to_string()));
            assert_ne!(verdict.pack_bundle_sha256, baseline.pack_bundle_sha256);
        }

        let mut foreign = policy("no-manual", "all", NO_MANUAL);
        foreign.org_id = Uuid::from_u128(8);
        let mut disabled = policy("no-manual", "all", NO_MANUAL);
        disabled.enabled = false;
        let other_stage = policy("no-manual", "architecture", NO_MANUAL);
        assert!(gate(&[foreign, disabled, other_stage]).passed);
    }

    #[test]
    fn unusable_custom_policies_block() {
        let header = "package acme.broken\nimport rego.v1\n";
        for body in [
            "deny contains msg if {",
            "allow := true",
            "deny contains msg if { msg := trim_space(input.cases) }",
            "warn contains msg if { msg := trim_space(input.cases) }",
            "deny := true",
            "deny contains {\"code\": 4}",
        ] {
            let verdict = gate(&[policy("broken", "all", &format!("{header}{body}"))]);
            assert!(!verdict.passed, "{body}");
            assert!(
                verdict.ensure_not_blocked(Stage::QaTests).is_err(),
                "{body}"
            );
        }
    }

    #[test]
    fn custom_policy_cannot_alter_builtin_packs() {
        let mut content = qa();
        content["flags"]["has_hardcoded_secrets"] = json!(true);
        let shadow = "package specter.owasp_security\nimport rego.v1\ndeny := set()\n";
        let verdict = evaluate_stage_gate(
            ORG,
            Stage::QaTests,
            &content,
            &[policy("shadow", "all", shadow)],
        )
        .unwrap();
        assert_eq!(verdict.violations.len(), 1);
        assert!(verdict.violations[0].starts_with("OWASP-A02"));
    }

    #[test]
    fn policies_that_cannot_apply_are_reported() {
        let verdict = gate(&[
            policy("words only", "all", " "),
            policy("typo", "archtecture", NO_MANUAL),
        ]);
        assert!(verdict.passed);
        assert_eq!(verdict.warnings.len(), 2, "{:?}", verdict.warnings);
    }

    #[test]
    fn slow_custom_policy_is_stopped_and_blocks() {
        let slow = "package acme.slow\nimport rego.v1\n\
            deny contains \"never\" if {\n some a in numbers.range(1, 3000)\n \
            some b in numbers.range(1, 3000)\n some c in numbers.range(1, 3000)\n \
            a + b + c == 0\n}\n";
        let verdict = gate(&[policy("slow", "all", slow)]);
        assert!(verdict.violations[0].starts_with("POLICY-ERROR"));
    }

    #[test]
    fn contract_failures_block_every_stage() {
        let mut content = qa();
        content["llm_narrative"] = json!("text");
        let verdict = evaluate_stage_gate(ORG, Stage::QaTests, &content, &[]).unwrap();
        assert!(verdict.violations[0].starts_with("CONTRACT"));
        assert!(verdict.ensure_not_blocked(Stage::QaTests).is_err());
        // The stored stage wins over the one claimed by the content.
        assert!(
            !evaluate_stage_gate(ORG, Stage::Intent, &qa(), &[])
                .unwrap()
                .passed
        );
    }

    #[test]
    fn custom_rego_is_checked_before_it_is_stored() {
        assert!(check_custom_rego(NO_MANUAL).is_ok());
        assert!(check_custom_rego("package a\nallow := true").is_err());
        assert!(check_custom_rego("not rego").is_err());
        assert_eq!(parse_stage_scope("Architecture"), Some("architecture"));
        assert_eq!(parse_stage_scope("archtecture"), None);
    }
}
