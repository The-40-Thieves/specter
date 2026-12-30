//! Deterministic AST refactoring recipes engine bridging local formatters,
//! autofixers, and OpenRewrite Maven/Gradle plugins.
//! Defaults to `dry_run = true` and uses `specter_core::exec` for Windows-safe
//! bounded-timeout execution.

use serde::{Deserialize, Serialize};
use specter_core::exec::{find_cli, run_command_with_timeout};
use std::path::Path;
use std::time::{Duration, Instant};

const RECIPE_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefactoringRecipe {
    pub id: String,
    pub name: String,
    pub language: String,
    pub tool: String,
    pub description: String,
    pub check_args: Vec<String>,
    pub apply_args: Vec<String>,
    pub tool_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeRunResult {
    pub recipe_id: String,
    pub tool: String,
    pub status: String, // dry_run | succeeded | failed | timeout | not_installed | unknown_recipe
    pub dry_run: bool,
    pub command_preview: Vec<String>,
    pub changed_files: Vec<String>,
    pub stdout_excerpt: String,
    pub stderr_excerpt: String,
    pub duration_ms: u64,
}

fn make_recipe(
    id: &str,
    name: &str,
    language: &str,
    tool: &str,
    description: &str,
    check_args: &[&str],
    apply_args: &[&str],
) -> RefactoringRecipe {
    RefactoringRecipe {
        id: id.into(),
        name: name.into(),
        language: language.into(),
        tool: tool.into(),
        description: description.into(),
        check_args: check_args.iter().map(|s| (*s).to_string()).collect(),
        apply_args: apply_args.iter().map(|s| (*s).to_string()).collect(),
        tool_installed: find_cli(tool).is_some(),
    }
}

/// Returns built-in deterministic refactoring recipes with live local tool availability.
#[must_use]
pub fn builtin_refactoring_recipes() -> Vec<RefactoringRecipe> {
    vec![
        make_recipe(
            "rust-clippy-fix",
            "Rust Clippy Autofix",
            "rust",
            "cargo",
            "Apply deterministic Clippy suggestions across the Cargo workspace.",
            &["clippy", "--workspace", "--all-targets"],
            &[
                "clippy",
                "--fix",
                "--allow-dirty",
                "--allow-staged",
                "--workspace",
            ],
        ),
        make_recipe(
            "rust-fmt",
            "Rustfmt Format",
            "rust",
            "cargo",
            "Deterministically format all Rust crates using rustfmt.",
            &["fmt", "--check"],
            &["fmt"],
        ),
        make_recipe(
            "python-ruff-fix",
            "Ruff Lint & Autofix",
            "python",
            "ruff",
            "Apply safe deterministic AST lint fixes to Python sources.",
            &["check", "."],
            &["check", "--fix", "."],
        ),
        make_recipe(
            "ts-biome-fix",
            "Biome Check & Autofix",
            "typescript",
            "biome",
            "Run Biome lint and format fixes on TS/JS workspaces.",
            &["check", "."],
            &["check", "--write", "."],
        ),
        make_recipe(
            "ts-eslint-fix",
            "ESLint Autofix",
            "typescript",
            "eslint",
            "Apply deterministic ESLint rule autofixes on TS/JS sources.",
            &["."],
            &["--fix", "."],
        ),
        make_recipe(
            "go-fmt",
            "Go Format",
            "go",
            "go",
            "Format all Go packages deterministically via gofmt.",
            &["vet", "./..."],
            &["fmt", "./..."],
        ),
        make_recipe(
            "jvm-openrewrite-mvn",
            "OpenRewrite Maven Recipe",
            "java",
            "mvn",
            "Execute OpenRewrite deterministic Java/Spring AST recipes via Maven.",
            &["org.openrewrite.maven:rewrite-maven-plugin:dryRun"],
            &["org.openrewrite.maven:rewrite-maven-plugin:run"],
        ),
        make_recipe(
            "jvm-openrewrite-gradle",
            "OpenRewrite Gradle Recipe",
            "java",
            "gradle",
            "Execute OpenRewrite deterministic Java/Kotlin AST recipes via Gradle.",
            &["rewriteDryRun"],
            &["rewriteRun"],
        ),
    ]
}

fn list_git_changed(repo: &Path) -> Vec<String> {
    let Some(git) = find_cli("git") else {
        return Vec::new();
    };
    let Ok(out) = run_command_with_timeout(
        &git,
        &["status", "--porcelain"],
        repo,
        &[],
        Duration::from_secs(10),
    ) else {
        return Vec::new();
    };
    if !out.success {
        return Vec::new();
    }
    out.stdout
        .lines()
        .filter(|l| l.len() > 3)
        .map(|l| l[3..].trim().to_string())
        .take(100)
        .collect()
}

/// Preview (`dry_run=true`) or execute a deterministic AST refactoring recipe.
#[must_use]
#[tracing::instrument(level = "debug", skip_all)]
pub fn run_refactoring_recipe(repo: &Path, recipe_id: &str, dry_run: bool) -> RecipeRunResult {
    let start = Instant::now();
    let Some(recipe) = builtin_refactoring_recipes()
        .into_iter()
        .find(|r| r.id == recipe_id)
    else {
        return RecipeRunResult {
            recipe_id: recipe_id.into(),
            tool: String::new(),
            status: "unknown_recipe".into(),
            dry_run,
            command_preview: Vec::new(),
            changed_files: Vec::new(),
            stdout_excerpt: String::new(),
            stderr_excerpt: format!("unknown recipe '{recipe_id}'"),
            duration_ms: 0,
        };
    };

    let selected_args = if dry_run {
        &recipe.check_args
    } else {
        &recipe.apply_args
    };
    let mut command_preview = vec![recipe.tool.clone()];
    command_preview.extend(selected_args.iter().cloned());

    if dry_run {
        return RecipeRunResult {
            recipe_id: recipe.id,
            tool: recipe.tool,
            status: "dry_run".into(),
            dry_run: true,
            command_preview,
            changed_files: Vec::new(),
            stdout_excerpt: format!(
                "Dry-run preview ready (tool_installed={}). Pass --execute / dry_run=false to apply.",
                recipe.tool_installed
            ),
            stderr_excerpt: String::new(),
            duration_ms: start.elapsed().as_millis() as u64,
        };
    }

    let Some(exe) = find_cli(&recipe.tool) else {
        return RecipeRunResult {
            recipe_id: recipe.id,
            tool: recipe.tool.clone(),
            status: "not_installed".into(),
            dry_run: false,
            command_preview,
            changed_files: Vec::new(),
            stdout_excerpt: String::new(),
            stderr_excerpt: format!("tool '{}' not installed on host", recipe.tool),
            duration_ms: start.elapsed().as_millis() as u64,
        };
    };

    let arg_refs: Vec<&str> = selected_args.iter().map(String::as_str).collect();
    match run_command_with_timeout(
        &exe,
        &arg_refs,
        repo,
        &[],
        Duration::from_secs(RECIPE_TIMEOUT_SECS),
    ) {
        Ok(out) if out.timed_out => RecipeRunResult {
            recipe_id: recipe.id,
            tool: recipe.tool,
            status: "timeout".into(),
            dry_run: false,
            command_preview,
            changed_files: Vec::new(),
            stdout_excerpt: out.stdout.chars().take(1200).collect(),
            stderr_excerpt: format!("recipe exceeded {RECIPE_TIMEOUT_SECS}s timeout"),
            duration_ms: start.elapsed().as_millis() as u64,
        },
        Ok(out) => RecipeRunResult {
            recipe_id: recipe.id,
            tool: recipe.tool,
            status: if out.success { "succeeded" } else { "failed" }.into(),
            dry_run: false,
            command_preview,
            changed_files: list_git_changed(repo),
            stdout_excerpt: out.stdout.chars().take(1200).collect(),
            stderr_excerpt: out.stderr.chars().take(600).collect(),
            duration_ms: start.elapsed().as_millis() as u64,
        },
        Err(e) => RecipeRunResult {
            recipe_id: recipe.id,
            tool: recipe.tool,
            status: "not_installed".into(),
            dry_run: false,
            command_preview,
            changed_files: Vec::new(),
            stdout_excerpt: String::new(),
            stderr_excerpt: e.to_string(),
            duration_ms: start.elapsed().as_millis() as u64,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_recipes_and_handles_dry_run_and_unknown() {
        let recipes = builtin_refactoring_recipes();
        assert_eq!(recipes.len(), 8);
        assert!(recipes.iter().any(|r| r.id == "rust-clippy-fix"));
        assert!(recipes.iter().any(|r| r.id == "jvm-openrewrite-mvn"));

        let dry = run_refactoring_recipe(Path::new("."), "rust-fmt", true);
        assert_eq!(dry.status, "dry_run");
        assert_eq!(dry.command_preview, vec!["cargo", "fmt", "--check"]);

        let unk = run_refactoring_recipe(Path::new("."), "does-not-exist", true);
        assert_eq!(unk.status, "unknown_recipe");
    }
}
