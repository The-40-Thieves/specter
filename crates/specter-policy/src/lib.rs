//! Embedded Regorus (OPA Rego v1) policy-as-code evaluation engine.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specter_jcs::{canonical_sha256_hex, sha256_hex_bytes};
use std::path::Path;

pub const BUILTIN_OWASP_SECURITY: &str = include_str!("../../../policies/owasp_security.rego");
pub const BUILTIN_NIST_CSF: &str = include_str!("../../../policies/nist_csf.rego");
pub const BUILTIN_API_STANDARDS: &str = include_str!("../../../policies/api_standards.rego");
pub const BUILTIN_PIPELINE_GOV: &str = include_str!("../../../policies/pipeline_governance.rego");

#[derive(Debug, thiserror::Error)]
pub enum PolicyError {
    #[error("regorus engine error: {0}")]
    Engine(String),
    #[error("canonicalization error: {0}")]
    Jcs(#[from] specter_jcs::JcsError),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Named Rego module with a content digest computed at construction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyPack {
    pub name: String,
    /// Query prefix used to look up the deny and warn rules.
    pub package: String,
    pub version: String,
    pub rego_source: String,
    /// Digest of the source bytes, including whitespace.
    pub sha256: String,
}

impl PolicyPack {
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        package: impl Into<String>,
        version: impl Into<String>,
        rego_source: impl Into<String>,
    ) -> Self {
        let src = rego_source.into();
        let sha256 = sha256_hex_bytes(src.as_bytes());
        Self {
            name: name.into(),
            package: package.into(),
            version: version.into(),
            rego_source: src,
            sha256,
        }
    }
}

/// Collected findings and the identifiers needed to reproduce the evaluation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyVerdict {
    /// True when the collected violation set is empty. Query failures are logged
    /// separately and can leave this set incomplete.
    pub passed: bool,
    /// Names in evaluation order, matching the pack indices in diagnostics.
    pub pack_names: Vec<String>,
    /// Canonical digest of the ordered pack names and their source hashes.
    pub pack_bundle_sha256: String,
    /// Canonical digest of the supplied JSON input.
    pub input_sha256: String,
    /// Unique deny messages in sorted order.
    pub violations: Vec<String>,
    /// Unique advisory messages. These do not affect the pass flag.
    pub warnings: Vec<String>,
}

/// Returns the 4 built-in enterprise policy packs compiled into the binary.
#[must_use]
pub fn builtin_policy_packs() -> Vec<PolicyPack> {
    vec![
        PolicyPack::new(
            "owasp_security",
            "data.specter.owasp_security",
            "1.0.0",
            BUILTIN_OWASP_SECURITY,
        ),
        PolicyPack::new(
            "nist_csf",
            "data.specter.nist_csf",
            "1.0.0",
            BUILTIN_NIST_CSF,
        ),
        PolicyPack::new(
            "api_standards",
            "data.specter.api_standards",
            "1.0.0",
            BUILTIN_API_STANDARDS,
        ),
        PolicyPack::new(
            "pipeline_governance",
            "data.specter.pipeline_governance",
            "1.0.0",
            BUILTIN_PIPELINE_GOV,
        ),
    ]
}

/// Load custom `.rego` policy packs from a directory.
#[tracing::instrument(level = "debug", skip_all)]
pub fn load_policy_packs_from_dir(dir: &Path) -> Result<Vec<PolicyPack>, PolicyError> {
    let mut packs = Vec::new();
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(2)
        .into_iter()
        .flatten()
    {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("rego") {
            let src = std::fs::read_to_string(path)?;
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("custom")
                .to_string();
            let pkg_line = src
                .lines()
                .find(|l| l.trim_start().starts_with("package "))
                .map(|l| l.trim_start().trim_start_matches("package ").trim())
                .unwrap_or("specter.custom");
            let pkg = format!("data.{pkg_line}");
            packs.push(PolicyPack::new(name, pkg, "1.0.0", src));
        }
    }
    packs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(packs)
}

/// Evaluates `input` against the selected `packs` using embedded Regorus (OPA Rego v1).
#[tracing::instrument(level = "debug", skip_all, fields(pack_count = packs.len()))]
pub fn evaluate_policies(
    packs: &[PolicyPack],
    input: &Value,
) -> Result<PolicyVerdict, PolicyError> {
    let mut engine = regorus::Engine::new();
    let mut pack_names = Vec::with_capacity(packs.len());
    let mut pack_hashes = Vec::with_capacity(packs.len());

    for pack in packs {
        engine
            .add_policy(format!("{}.rego", pack.name), pack.rego_source.clone())
            .map_err(|e| PolicyError::Engine(format!("loading pack '{}': {e}", pack.name)))?;
        pack_names.push(pack.name.clone());
        pack_hashes.push(json!({ "name": pack.name, "sha256": pack.sha256 }));
    }

    let input_json_str = serde_json::to_string(input)?;
    engine
        .set_input_json(&input_json_str)
        .map_err(|e| PolicyError::Engine(format!("setting input: {e}")))?;

    let mut violations = Vec::new();
    let mut warnings = Vec::new();

    for (index, pack) in packs.iter().enumerate() {
        for (rule, output) in [("deny", &mut violations), ("warn", &mut warnings)] {
            match engine.eval_query(format!("{}.{rule}", pack.package), false) {
                Ok(results) => extract_strings_from_results(&results, output),
                // Engine errors may contain policy source or fragments of the input.
                Err(_) => tracing::error!(
                    pack_index = index,
                    rule,
                    "Policy query failed, results incomplete"
                ),
            }
        }
    }

    violations.sort();
    violations.dedup();
    warnings.sort();
    warnings.dedup();
    tracing::debug!(
        violations = violations.len(),
        warnings = warnings.len(),
        "Collected policy findings"
    );

    let pack_bundle_sha256 = canonical_sha256_hex(&json!(pack_hashes))?;
    let input_sha256 = canonical_sha256_hex(input)?;

    Ok(PolicyVerdict {
        passed: violations.is_empty(),
        pack_names,
        pack_bundle_sha256,
        input_sha256,
        violations,
        warnings,
    })
}

fn extract_strings_from_results(results: &regorus::QueryResults, out: &mut Vec<String>) {
    for res in &results.result {
        for expr in &res.expressions {
            if let Ok(json_str) = expr.value.to_json_str()
                && let Ok(val) = serde_json::from_str::<Value>(&json_str)
            {
                collect_strings(&val, out);
            }
        }
    }
}

fn collect_strings(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::String(s) => out.push(s.clone()),
        Value::Array(arr) => {
            for item in arr {
                collect_strings(item, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denies_arch_with_fewer_than_two_options_and_disabled_rls() {
        let packs = builtin_policy_packs();
        let bad = json!({
            "stage": "architecture",
            "options": [{"id": "opt-1", "name": "Only one"}],
            "security": {"auth_required": false, "tenant_isolation": false}
        });
        let verdict = evaluate_policies(&packs, &bad).unwrap();
        assert!(!verdict.passed);
        assert!(
            verdict
                .violations
                .iter()
                .any(|v| v.contains("GOV-ARCH-001"))
        );
        assert!(verdict.violations.iter().any(|v| v.contains("OWASP-A01")));
    }

    #[test]
    fn allows_compliant_architecture() {
        let packs = builtin_policy_packs();
        let good = json!({
            "stage": "architecture",
            "options": [
                {"id": "opt-1", "name": "Monolith"},
                {"id": "opt-2", "name": "Modular Service"}
            ],
            "security": {"auth_required": true, "tenant_isolation": true, "encryption_at_rest": true},
            "governance": {"audit_logging": true, "retention_days": 365},
            "api": {"versioned": true, "explicit_timeouts": true, "unbounded_queries": false}
        });
        let verdict = evaluate_policies(&packs, &good).unwrap();
        assert!(verdict.passed, "violations: {:?}", verdict.violations);
        assert!(
            verdict.warnings.is_empty(),
            "warnings: {:?}",
            verdict.warnings
        );
    }
}
