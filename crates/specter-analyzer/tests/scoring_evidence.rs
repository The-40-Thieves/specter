//! Score fixtures use unrelated package names and only local files.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;
use specter_analyzer::{SpecterScoreReport, scan_repository};
use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};

const WORKFLOW: &str = r#"on: [push, pull_request]
jobs:
  verify:
    runs-on: ubuntu-latest
    steps:
      - run: cargo fmt --all -- --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --locked
      - run: cargo doc --no-deps
      - run: npm ci
      - run: npm run typecheck
      - run: npm test
"#;

fn put(root: &Path, path: &str, body: &str) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, body).unwrap();
}

fn scan(root: &TempDir) -> SpecterScoreReport {
    scan_repository(root.path()).unwrap()
}

fn cargo_project() -> TempDir {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    put(
        root,
        "src/lib.rs",
        "/// Increment a value.\npub fn inc(x: i32) -> i32 { x + 1 }",
    );
    put(
        root,
        "tests/check.rs",
        "#[test] fn increments() { assert_eq!(counter::inc(2), 3); }",
    );
    put(
        root,
        "Cargo.toml",
        r#"[package]
name = "counter"
version = "1.0.0"
[dependencies]
bytes = "1"
"#,
    );
    put(
        root,
        "Cargo.lock",
        &format!(
            r#"version = 4
[[package]]
name = "counter"
version = "1.0.0"
dependencies = ["bytes"]
[[package]]
name = "bytes"
version = "1.5.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "{}"
"#,
            "ab".repeat(32)
        ),
    );
    put(root, ".github/workflows/check.yml", WORKFLOW);
    put(
        root,
        "README.md",
        "See the [development guide](CONTRIBUTING.md).",
    );
    put(
        root,
        "CONTRIBUTING.md",
        "# Development
## Setup
Install the stable Rust toolchain, then fetch dependencies using the locked build.
## Tests
Run cargo test from the root before opening a pull request.
## Review
Describe behavior changes and provide a reproducer for each fixed bug.",
    );
    tmp
}

fn add_npm(root: &Path) {
    let package = json!({"name":"client","version":"1.0.0","dependencies":{"demo":"^1.0.0"},
        "scripts":{"test":"node --test","typecheck":"tsc --noEmit"}});
    put(root, "package.json", &package.to_string());
    let lock = json!({"lockfileVersion":3,"packages":{"":package,"node_modules/demo":{
        "version":"1.1.0","resolved":"https://registry.npmjs.org/demo/-/demo-1.1.0.tgz",
        "integrity":format!("sha512-{}",STANDARD.encode([19;64]))
    }}});
    put(root, "package-lock.json", &lock.to_string());
}

#[test]
fn independent_projects_need_real_locks_and_ci_for_each_ecosystem() {
    let tmp = cargo_project();
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 100.0);
    add_npm(tmp.path());
    let report = scan(&tmp);
    assert_eq!(report.dimensions.dependency_hygiene, 100.0);
    let evidence = report.metrics.maintenance_evidence.unwrap();
    assert_eq!(evidence.npm_lock_consistent, Some(true));
    assert_eq!(evidence.cargo_lock_consistent, Some(true));
    for cmd in ["npm ci", "cargo test --locked"] {
        put(
            tmp.path(),
            ".github/workflows/check.yml",
            &WORKFLOW.replace(cmd, "echo skipped"),
        );
        assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 92.0);
    }
    put(tmp.path(), ".github/workflows/check.yml", WORKFLOW);
    put(tmp.path(), "extra/package.json", r#"{"name":"unlocked"}"#);
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 92.0);
}

#[test]
fn stale_manifests_bad_integrity_and_unreadable_locks_lose_verification() {
    let tmp = cargo_project();
    add_npm(tmp.path());
    for (path, old, new) in [
        ("Cargo.toml", "bytes = \"1\"", "bytes = \"2\""),
        ("Cargo.lock", "abab", "oops"),
        ("package.json", "^1.0.0", "^2.0.0"),
        ("package-lock.json", "sha512-", "missing-"),
        ("package-lock.json", "1.1.0", "2.0.0"),
        ("package-lock.json", "{", "!"),
    ] {
        let original = fs::read_to_string(tmp.path().join(path)).unwrap();
        put(tmp.path(), path, &original.replace(old, new));
        assert_eq!(
            scan(&tmp).dimensions.dependency_hygiene,
            92.0,
            "{path}: {old}"
        );
        put(tmp.path(), path, &original);
    }
    put(tmp.path(), "uv.lock", "");
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 92.0);
}

#[test]
fn empty_lock_and_absent_lock_are_distinct_from_verified_dependencies() {
    let tmp = tempdir().unwrap();
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 55.0);
    put(tmp.path(), "Cargo.lock", "");
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 92.0);
    put(tmp.path(), "Cargo.toml", "[workspace]");
    assert_eq!(
        scan(&tmp)
            .metrics
            .maintenance_evidence
            .unwrap()
            .cargo_lock_consistent,
        Some(false)
    );
}

#[test]
fn each_maintenance_requirement_has_independent_weight() {
    let tmp = cargo_project();
    assert_eq!(scan(&tmp).dimensions.maintainability, 100.0);
    for command in [
        "cargo doc --no-deps",
        "cargo test --locked",
        "cargo fmt --all -- --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
    ] {
        put(
            tmp.path(),
            ".github/workflows/check.yml",
            &WORKFLOW.replace(command, &format!("echo {command}")),
        );
        assert_eq!(scan(&tmp).dimensions.maintainability, 90.0, "{command}");
    }
    put(tmp.path(), ".github/workflows/check.yml", WORKFLOW);
    put(
        tmp.path(),
        "CONTRIBUTING.md",
        "## Setup\n## Tests\n## Review",
    );
    assert_eq!(scan(&tmp).dimensions.maintainability, 90.0);
    put(
        tmp.path(),
        "src/lib.rs",
        "pub fn inc(x: i32) -> i32 { x + 1 }",
    );
    assert_eq!(scan(&tmp).dimensions.maintainability, 80.0);
    put(tmp.path(), "src/big.rs", &"// line\n".repeat(600));
    assert_eq!(scan(&tmp).dimensions.maintainability, 75.0);
}

#[test]
fn optional_steps_comments_and_manual_workflows_do_not_count() {
    let tmp = cargo_project();
    for yaml in [
        WORKFLOW.replace("[push, pull_request]", "workflow_dispatch"),
        WORKFLOW.replace("runs-on:", "if: false\n    runs-on:"),
        WORKFLOW.replace("- run:", "- continue-on-error: true\n        run:"),
        WORKFLOW.replace("- run:", "- name:"),
        WORKFLOW.replace("- run:", "# run:"),
        WORKFLOW
            .replace("cargo test --locked", "cargo test --locked || true")
            .replace("cargo doc --no-deps", "echo docs")
            .replace("cargo fmt", "echo fmt"),
    ] {
        put(tmp.path(), ".github/workflows/check.yml", &yaml);
        let report = scan(&tmp);
        assert_eq!(report.dimensions.dependency_hygiene, 92.0);
        assert_eq!(report.dimensions.maintainability, 70.0);
    }
}

#[test]
fn missing_scripts_and_dry_runs_are_not_enforced_checks() {
    let tmp = cargo_project();
    add_npm(tmp.path());
    let path = tmp.path().join("package.json");
    let mut package: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    package["scripts"] = json!({});
    fs::write(path, package.to_string()).unwrap();
    put(
        tmp.path(),
        ".github/workflows/check.yml",
        &WORKFLOW.replace("npm ci", "npm ci --dry-run"),
    );
    let evidence = scan(&tmp).metrics.maintenance_evidence.unwrap();
    assert!(!evidence.static_checks_ci);
    assert!(!evidence.tests_ci);
    assert!(!evidence.frozen_installs_ci);
}

#[test]
fn workspace_dependency_changes_require_updated_locked_versions() {
    let tmp = cargo_project();
    let root = tmp.path();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    put(
        root,
        "client/Cargo.toml",
        &manifest.replace("bytes = \"1\"", "bytes.workspace = true"),
    );
    let workspace =
        "[workspace]\nmembers = [\"client\"]\n[workspace.dependencies]\nbytes = \"1\"\n";
    put(root, "Cargo.toml", workspace);
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 100.0);
    put(root, "Cargo.toml", &workspace.replace("\"1\"", "\"2\""));
    assert_eq!(scan(&tmp).dimensions.dependency_hygiene, 92.0);
}

#[test]
fn historical_reports_without_new_metrics_still_deserialize() {
    let mut json = serde_json::to_value(scan(&cargo_project())).unwrap();
    let metrics = json["metrics"].as_object_mut().unwrap();
    metrics.remove("maintenance_evidence");
    metrics.remove("documentation_lines");
    let report: SpecterScoreReport = serde_json::from_value(json).unwrap();
    assert!(report.metrics.maintenance_evidence.is_none());
}
