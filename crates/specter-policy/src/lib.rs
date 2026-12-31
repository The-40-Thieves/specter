//! Embedded Regorus (OPA Rego v1) policy-as-code evaluation engine.

mod gate;

pub use gate::{check_custom_rego, evaluate_stage_gate, parse_stage_scope};

use regorus::utils::limits::{ExecutionTimerConfig, TimeSource, set_time_source};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specter_jcs::{canonical_sha256_hex, sha256_hex_bytes};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Once;
use std::time::{Duration, Instant};

/// Wall-clock budget for a single policy query. Exceeding it is an evaluation error.
const QUERY_TIME_LIMIT: Duration = Duration::from_secs(2);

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
    /// True when the violation set is empty. A query that fails adds a violation, so an
    /// incomplete evaluation never passes.
    pub passed: bool,
    /// Names in evaluation order, matching the pack indices in diagnostics.
    pub pack_names: Vec<String>,
    /// Canonical digest of the ordered pack names and their source hashes.
    pub pack_bundle_sha256: String,
    /// Canonical digest of the supplied JSON input.
    pub input_sha256: String,
    /// Unique deny messages in sorted order.
    pub violations: Vec<String>,
    /// Subset of `violations` that blocks approval at every stage: evaluation errors,
    /// contract failures and custom policy denials.
    #[serde(default)]
    pub blocking: Vec<String>,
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
    let findings = run_packs(packs, input, false)?;
    verdict(packs, input, findings)
}

#[derive(Debug, Default)]
struct Findings {
    violations: Vec<String>,
    blocking: Vec<String>,
    warnings: Vec<String>,
}

impl Findings {
    fn block(&mut self, message: String) {
        self.blocking.push(message.clone());
        self.violations.push(message);
    }
}

/// A rule to query, with the position of the pack that declares it.
struct Query {
    pack_index: usize,
    rule: &'static str,
    path: String,
}

/// Load `packs` and list the `deny` and `warn` rules they declare.
/// With `require_rule`, a pack that declares neither is an error because it could never fire.
fn load_engine(
    packs: &[PolicyPack],
    require_rule: bool,
) -> Result<(regorus::Engine, Vec<Query>), PolicyError> {
    let mut engine = regorus::Engine::new();
    install_time_source();
    engine.set_execution_timer_config(ExecutionTimerConfig {
        limit: QUERY_TIME_LIMIT,
        check_interval: NonZeroU32::new(1000).unwrap_or(NonZeroU32::MIN),
    });
    let mut queries = Vec::new();
    for (pack_index, pack) in packs.iter().enumerate() {
        let fail = |e: &dyn std::fmt::Display| {
            PolicyError::Engine(format!("loading pack '{}': {e}", pack.name))
        };
        let path = format!("{pack_index}-{}.rego", pack.name);
        let package = engine
            .add_policy(path.clone(), pack.rego_source.clone())
            .map_err(|e| fail(&e))?;
        let before = queries.len();
        for rule in ["deny", "warn"] {
            if engine
                .has_declared_rule_rooted_at(&path, rule)
                .map_err(|e| fail(&e))?
            {
                queries.push(Query {
                    pack_index,
                    rule,
                    path: format!("{package}.{rule}"),
                });
            }
        }
        if require_rule && queries.len() == before {
            return Err(fail(&"it declares no deny or warn rule"));
        }
    }
    Ok((engine, queries))
}

/// Regorus is built without its `std` feature, so time limits need a clock from the host.
fn install_time_source() {
    struct Clock;
    impl TimeSource for Clock {
        fn now(&self) -> Option<Duration> {
            static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
            Some(START.get_or_init(Instant::now).elapsed())
        }
    }
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        if set_time_source(&Clock).is_err() {
            tracing::debug!("Policy engine clock was already configured");
        }
    });
}

fn run_packs(
    packs: &[PolicyPack],
    input: &Value,
    require_rule: bool,
) -> Result<Findings, PolicyError> {
    let (mut engine, queries) = load_engine(packs, require_rule)?;
    let input_json_str = serde_json::to_string(input)?;
    engine
        .set_input_json(&input_json_str)
        .map_err(|e| PolicyError::Engine(format!("setting input: {e}")))?;

    let mut findings = Findings::default();
    for Query {
        pack_index,
        rule,
        path,
    } in queries
    {
        let pack = &packs[pack_index].name;
        let messages = engine
            .eval_query(path, false)
            .ok()
            .and_then(|results| messages_from_results(&results));
        match messages {
            Some(messages) if rule == "deny" => findings.violations.extend(messages),
            Some(messages) => findings.warnings.extend(messages),
            // Engine errors may contain policy source or fragments of the input.
            None => {
                tracing::error!(pack_index, rule, "Policy query failed, blocking the gate");
                findings.block(format!(
                    "POLICY-ERROR: rule '{rule}' of policy pack '{pack}' could not be evaluated."
                ));
            }
        }
    }
    Ok(findings)
}

fn verdict(
    packs: &[PolicyPack],
    input: &Value,
    findings: Findings,
) -> Result<PolicyVerdict, PolicyError> {
    let unique = |mut items: Vec<String>| {
        items.sort();
        items.dedup();
        items
    };
    let violations = unique(findings.violations);
    let warnings = unique(findings.warnings);
    tracing::debug!(
        violations = violations.len(),
        warnings = warnings.len(),
        "Collected policy findings"
    );
    let pack_hashes: Vec<_> = packs
        .iter()
        .map(|p| json!({ "name": p.name, "sha256": p.sha256 }))
        .collect();
    Ok(PolicyVerdict {
        passed: violations.is_empty(),
        pack_names: packs.iter().map(|p| p.name.clone()).collect(),
        pack_bundle_sha256: canonical_sha256_hex(&json!(pack_hashes))?,
        input_sha256: canonical_sha256_hex(input)?,
        violations,
        blocking: unique(findings.blocking),
        warnings,
    })
}

/// Read rule messages. `None` means a result had a shape that cannot be interpreted,
/// for example `deny := true`, which must not be mistaken for no findings.
fn messages_from_results(results: &regorus::QueryResults) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for expr in results.result.iter().flat_map(|r| &r.expressions) {
        // An undefined rule has nothing to report.
        if expr.value == regorus::Value::Undefined {
            continue;
        }
        let value: Value = serde_json::from_str(&expr.value.to_json_str().ok()?).ok()?;
        match value {
            Value::String(message) => out.push(message),
            Value::Bool(false) => {}
            Value::Array(items) => {
                for item in items {
                    out.push(match item {
                        Value::String(message) => message,
                        other => other.get("msg")?.as_str()?.to_string(),
                    });
                }
            }
            _ => return None,
        }
    }
    Some(out)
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

    #[test]
    fn failed_queries_block_instead_of_passing() {
        // trim_space rejects a number, so the intent rule cannot be evaluated.
        let input = json!({ "stage": "intent", "summary": 5 });
        let verdict = evaluate_policies(&builtin_policy_packs(), &input).unwrap();
        assert!(!verdict.passed);
        assert_eq!(verdict.blocking, verdict.violations);
        assert!(verdict.violations[0].contains("pipeline_governance"));
    }
}
