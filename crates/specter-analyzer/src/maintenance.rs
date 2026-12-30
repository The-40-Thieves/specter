//! Bounded, read-only evidence collection. Never run repository scripts during a scan.

use crate::inventory::Inventory;
use crate::lock_evidence;
use crate::score_types::MaintenanceEvidence;
use serde_json::Value;

impl Inventory {
    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) fn assess(&self) -> MaintenanceEvidence {
        let cargo = self.manifests("Cargo.toml").next().is_some();
        let npm = self.manifests("package.json").next().is_some();
        let package = self
            .read("package.json")
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_default();
        let mut ci = Checks::default();
        for yaml in self.workflows() {
            ci.collect(&yaml, &package["scripts"]);
        }
        let all = |rust: bool, node: bool| (cargo || npm) && (!cargo || rust) && (!npm || node);
        MaintenanceEvidence {
            cargo_lock_consistent: cargo.then(|| lock_evidence::cargo(self)),
            npm_lock_consistent: npm.then(|| lock_evidence::npm(self)),
            dependency_scope_complete: self.dependency_scope_complete(),
            frozen_installs_ci: all(ci.locked, ci.npm_ci),
            static_checks_ci: all(ci.fmt && ci.clippy, ci.typecheck),
            tests_ci: all(ci.cargo_test, ci.npm_test),
            docs_ci: (cargo && ci.cargo_docs) || (npm && ci.npm_docs),
            contributor_guide: self
                .read("README.md")
                .is_some_and(|s| s.contains("](CONTRIBUTING.md)"))
                && self
                    .read("CONTRIBUTING.md")
                    .is_some_and(|s| guide_sections(&s)),
        }
    }
}

fn guide_sections(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let sections: Vec<_> = lower
        .split("\n## ")
        .filter_map(|s| s.split_once('\n'))
        .filter(|(_, body)| body.split_whitespace().count() >= 10)
        .map(|(title, _)| title)
        .collect();
    [
        ["setup", "getting started", "build"],
        ["test", "verify", "check"],
        ["review", "pull request", "submit"],
    ]
    .iter()
    .all(|choices| {
        sections
            .iter()
            .any(|title| choices.iter().any(|term| title.contains(term)))
    })
}

#[derive(Default)]
struct Checks {
    locked: bool,
    npm_ci: bool,
    fmt: bool,
    clippy: bool,
    typecheck: bool,
    cargo_test: bool,
    npm_test: bool,
    cargo_docs: bool,
    npm_docs: bool,
}

fn required(item: &Value) -> bool {
    item.get("if").is_none()
        && item.get("continue-on-error").is_none_or(|v| v == false)
        && item.get("working-directory").is_none()
}

impl Checks {
    /// Inspect executable steps of push and PR workflows. Comments, strings in
    /// step names and best-effort or conditional jobs provide no gate evidence.
    fn collect(&mut self, yaml: &str, scripts: &Value) {
        let Ok(doc) = yaml_serde::from_str::<Value>(yaml) else {
            return;
        };
        let triggers = &doc["on"];
        let automatic = ["push", "pull_request"].iter().any(|event| {
            triggers == *event
                || triggers.get(*event).is_some()
                || triggers
                    .as_array()
                    .is_some_and(|events| events.iter().any(|e| e == *event))
        });
        if !automatic {
            return;
        }
        let jobs = doc["jobs"]
            .as_object()
            .into_iter()
            .flat_map(|j| j.values())
            .filter(|j| required(j));
        for step in jobs
            .flat_map(|j| j["steps"].as_array().into_iter().flatten())
            .filter(|s| required(s))
        {
            if let Some(run) = step["run"].as_str() {
                self.command(run.trim(), scripts);
            }
        }
    }

    // Recognize direct commands only. Do not interpret arbitrary shell scripts.
    fn command(&mut self, line: &str, scripts: &Value) {
        if line.contains(['\n', ';', '|', '&', '#', '`']) {
            return;
        }
        let words: Vec<_> = line
            .split_whitespace()
            .skip_while(|w| w.contains('='))
            .collect();
        let args = words.as_slice();
        let has = |word| args.contains(&word);
        if ["--if-present", "--help", "--version", "--dry-run", "-h"]
            .iter()
            .any(|flag| has(flag))
        {
            return;
        }
        self.locked |= matches!(args, ["cargo", "test" | "check" | "build" | "clippy", ..])
            && (has("--locked") || has("--frozen"));
        self.npm_ci |= args.starts_with(&["npm", "ci"]);
        self.fmt |= args.starts_with(&["cargo", "fmt"]) && has("--check");
        self.clippy |= args.starts_with(&["cargo", "clippy"])
            && args.windows(2).any(|w| w == ["-D", "warnings"]);
        self.cargo_test |= args.starts_with(&["cargo", "test"]) && !has("--no-run");
        self.cargo_docs |= args.starts_with(&["cargo", "doc"]);
        let script = match args {
            ["npm", "run", name, ..] => *name,
            ["npm", "test", ..] => "test",
            _ => return,
        };
        if scripts[script].as_str().is_none_or(|s| s.trim().is_empty()) {
            return;
        }
        let category = script.split(':').next().unwrap_or_default();
        self.typecheck |= matches!(category, "typecheck" | "lint");
        self.npm_test |= category == "test";
        self.npm_docs |= matches!(script, "docs:check" | "docs:build");
    }
}

impl MaintenanceEvidence {
    pub(crate) fn dependency_score(&self, has_lockfile: bool) -> f32 {
        if !has_lockfile {
            return 55.0;
        }
        let checks = [self.cargo_lock_consistent, self.npm_lock_consistent];
        let verified = checks.contains(&Some(true))
            && !checks.contains(&Some(false))
            && self.dependency_scope_complete
            && self.frozen_installs_ci;
        if verified { 100.0 } else { 92.0 }
    }

    pub(crate) fn maintenance_points(&self, test_files: usize) -> f32 {
        let checks = [
            self.contributor_guide,
            self.docs_ci,
            self.static_checks_ci,
            self.tests_ci && test_files > 0,
        ];
        checks.into_iter().filter(|v| *v).count() as f32 * 10.0
    }
}
