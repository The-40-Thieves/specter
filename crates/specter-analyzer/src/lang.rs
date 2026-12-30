//! Shared Tree-sitter source language detection and bounded repository walker
//! reused across `repo_scan`, `symbol_graph`, and `knowledge_graph`.

use ignore::WalkBuilder;
use std::path::{Path, PathBuf};
use tree_sitter::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceLang {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
}

impl SourceLang {
    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "js" | "mjs" | "cjs" | "jsx" => Some(Self::JavaScript),
            "py" => Some(Self::Python),
            "go" => Some(Self::Go),
            _ => None,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Tsx => "tsx",
            Self::JavaScript => "javascript",
            Self::Python => "python",
            Self::Go => "go",
        }
    }

    pub(crate) fn ts_language(self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
        }
    }
}

/// Match test directories and conventional file names, never project-name substrings.
pub(crate) fn is_test_path(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    let mut parts = lower.rsplit(['/', '\\']);
    let name = parts.next().unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    parts.any(|p| matches!(p, "tests" | "test" | "__tests__" | "spec" | "specs" | "e2e"))
        || matches!(stem, "test" | "tests" | "spec")
        || stem.starts_with("test_")
        || [
            ".test", ".spec", "_test", "_tests", "_spec", "-test", "-spec",
        ]
        .iter()
        .any(|suffix| stem.ends_with(suffix))
}

pub(crate) fn should_skip_rel(rel: &str) -> bool {
    rel.contains(".git/")
        || rel.contains("target/")
        || rel.contains("node_modules/")
        || rel.contains(".next/")
        || rel.contains("graphify-out/")
        || rel.contains("/dist/")
        || rel.starts_with("dist/")
}

/// Walk `root` with gitignore awareness, returning `(abs_path, posix_rel, lang)` and whether a lockfile exists.
#[tracing::instrument(
    level = "debug",
    skip_all,
    fields(max_files, max_file_bytes, include_hidden)
)]
pub(crate) fn walk_source_files(
    root: &Path,
    max_files: usize,
    max_file_bytes: u64,
    include_hidden: bool,
) -> (Vec<(PathBuf, String, SourceLang)>, bool) {
    let mut files = Vec::new();
    let mut has_lockfile = false;
    let walker = WalkBuilder::new(root)
        .hidden(!include_hidden)
        .git_ignore(true)
        .build();

    for entry in walker.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let rel = p
            .strip_prefix(root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        if should_skip_rel(&rel) {
            continue;
        }
        if let Some(name) = p.file_name().and_then(|n| n.to_str())
            && matches!(
                name,
                "Cargo.lock"
                    | "package-lock.json"
                    | "pnpm-lock.yaml"
                    | "bun.lock"
                    | "uv.lock"
                    | "go.sum"
            )
        {
            has_lockfile = true;
        }
        if files.len() < max_files
            && let Some(lang) = SourceLang::from_path(p)
            && p.metadata()
                .map(|m| m.len() <= max_file_bytes)
                .unwrap_or(false)
        {
            files.push((p.to_path_buf(), rel, lang));
        }
    }
    (files, has_lockfile)
}
