//! Deterministic multi-language repository scanner using `tree-sitter` + `rayon` + `ignore`.
//! Produces SpecterScore™ (0–100) across 8 engineering dimensions and a NIST CSF grade (A–F).

use crate::repo_scoring::{FileScanResult, Finding, SpecterScoreReport, compute_report};
use ignore::WalkBuilder;
use rayon::prelude::*;
use regex::Regex;
use specter_core::redact::has_potential_secret;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tree_sitter::{Language, Node, Parser};

const MAX_FILE_BYTES: u64 = 1_048_576; // 1 MiB per source file
const MAX_FILES: usize = 5_000;

#[derive(Debug, thiserror::Error)]
pub enum AnalyzerError {
    #[error("invalid repository path: {0}")]
    InvalidPath(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy)]
enum LangKind {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
}

impl LangKind {
    fn from_path(path: &Path) -> Option<Self> {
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

    fn label(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Tsx => "tsx",
            Self::JavaScript => "javascript",
            Self::Python => "python",
            Self::Go => "go",
        }
    }

    fn ts_language(self) -> Language {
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

fn sql_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?is)\b(CREATE\s+TABLE|ALTER\s+TABLE|SELECT\s+.+\s+FROM|INSERT\s+INTO|UPDATE\s+\w+\s+SET)\b")
            .expect("valid sql regex")
    })
}

type UnsafePattern = (&'static str, &'static str, &'static str, &'static str, Regex);

fn unsafe_patterns() -> &'static [UnsafePattern] {
    static PATS: OnceLock<Vec<UnsafePattern>> = OnceLock::new();
    PATS.get_or_init(|| {
        [
            (
                "SEC-EVAL",
                "high",
                "Dynamic eval() execution detected",
                "Replace eval() with safe parsing or explicit dispatch.",
                r"\beval\s*\(",
            ),
            (
                "SEC-SHELL-TRUE",
                "high",
                "Subprocess shell=True detected",
                "Pass explicit argv list with shell=False to prevent command injection.",
                r"shell\s*=\s*True",
            ),
            (
                "SEC-DANGER-HTML",
                "medium",
                "dangerouslySetInnerHTML usage detected",
                "Sanitize HTML with DOMPurify or render declarative React nodes.",
                r"dangerouslySetInnerHTML",
            ),
            (
                "SEC-RAW-UNSAFE",
                "medium",
                "Rust unsafe block detected",
                "Isolate unsafe code in audited crates or remove in favor of safe abstractions.",
                r"\bunsafe\s*\{",
            ),
        ]
        .into_iter()
        .filter_map(|(id, sev, msg, rem, pat)| Regex::new(pat).ok().map(|r| (id, sev, msg, rem, r)))
        .collect()
    })
}

/// Canonicalizes `root` and runs a parallel `tree-sitter` SpecterScore™ scan.
pub fn scan_repository(root: &Path) -> Result<SpecterScoreReport, AnalyzerError> {
    let canonical = root
        .canonicalize()
        .map_err(|e| AnalyzerError::InvalidPath(format!("{}: {e}", root.display())))?;
    if !canonical.is_dir() {
        return Err(AnalyzerError::InvalidPath(format!(
            "{} is not a directory",
            canonical.display()
        )));
    }

    let mut source_files: Vec<(PathBuf, LangKind)> = Vec::new();
    let mut has_lockfile = false;

    for entry in WalkBuilder::new(&canonical).hidden(false).build().flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let rel = p.strip_prefix(&canonical).unwrap_or(p);
        let rel_str = rel.to_string_lossy();
        if rel_str.contains(".git")
            || rel_str.contains("target\\")
            || rel_str.contains("target/")
            || rel_str.contains("node_modules")
        {
            continue;
        }
        if let Some(name) = p.file_name().and_then(|n| n.to_str())
            && matches!(
                name,
                "Cargo.lock" | "package-lock.json" | "pnpm-lock.yaml" | "bun.lock" | "uv.lock" | "go.sum"
            )
        {
            has_lockfile = true;
        }
        if let Some(lang) = LangKind::from_path(p)
            && source_files.len() < MAX_FILES
        {
            let ok_size = p.metadata().map(|m| m.len() <= MAX_FILE_BYTES).unwrap_or(false);
            if ok_size {
                source_files.push((p.to_path_buf(), lang));
            }
        }
    }

    let results: Vec<FileScanResult> = source_files
        .par_iter()
        .filter_map(|(path, lang)| scan_file(&canonical, path, *lang))
        .collect();

    Ok(compute_report(canonical.display().to_string(), results, has_lockfile))
}

fn scan_file(root: &Path, path: &Path, lang: LangKind) -> Option<FileScanResult> {
    let source = std::fs::read_to_string(path).ok()?;
    let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let lines = source.lines().count();
    let lower_rel = rel.to_ascii_lowercase();
    let is_test_file = lower_rel.contains("test")
        || lower_rel.contains("spec.")
        || source.contains("#[cfg(test)]")
        || source.contains("describe(");

    let mut findings = Vec::new();
    let mut doc_lines = 0usize;
    let mut obs_hits = 0usize;
    let mut export_hits = 0usize;

    if lines > 600 {
        findings.push(Finding {
            rule_id: "MOD-OVERSIZED".into(),
            severity: "low".into(),
            dimension: "modularity".into(),
            file: rel.clone(),
            line: 1,
            message: format!("File has {lines} lines (threshold: 600)"),
            remediation: "Split responsibilities into smaller domain modules.".into(),
        });
    }

    // Parse AST with tree-sitter first so we can count functions, branches,
    // extract embedded SQL strings, and collect comment/string byte ranges
    // to prevent false-positive SEC-* hits on regex definitions or comments.
    let mut parser = Parser::new();
    let mut functions = 0usize;
    let mut branches = 0usize;
    let mut sql_snippets = Vec::new();
    let mut non_code_spans: Vec<(usize, usize)> = Vec::new();
    if parser.set_language(&lang.ts_language()).is_ok()
        && let Some(tree) = parser.parse(&source, None)
    {
        walk_ast(
            tree.root_node(),
            source.as_bytes(),
            &mut functions,
            &mut branches,
            &mut sql_snippets,
            &mut non_code_spans,
        );
    }

    let mut line_offsets = Vec::with_capacity(lines + 1);
    let mut running = 0usize;
    for chunk in source.split_inclusive('\n') {
        line_offsets.push(running);
        running += chunk.len();
    }
    if line_offsets.len() < lines {
        line_offsets.push(running);
    }

    for (idx, line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line_start = line_offsets.get(idx).copied().unwrap_or(0);
        let trimmed = line.trim_start();
        if trimmed.starts_with("///")
            || trimmed.starts_with("//!")
            || trimmed.starts_with("/**")
            || trimmed.starts_with("\"\"\"")
        {
            doc_lines += 1;
        }
        if line.contains("tracing::")
            || line.contains("log::")
            || line.contains("logger.")
            || line.contains("console.error")
            || line.contains("logging.")
        {
            obs_hits += 1;
        }
        if trimmed.starts_with("pub fn ")
            || trimmed.starts_with("export ")
            || trimmed.starts_with("def ")
            || trimmed.starts_with("func ")
        {
            export_hits += 1;
        }

        // Secrets MUST be flagged even inside string literals or comments.
        if has_potential_secret(line) {
            findings.push(Finding {
                rule_id: "SEC-SECRET".into(),
                severity: "critical".into(),
                dimension: "security_posture".into(),
                file: rel.clone(),
                line: line_no,
                message: "Potential hardcoded credential detected".into(),
                remediation: "Remove secret from source and load via environment or secret manager.".into(),
            });
        }
        for (rule_id, sev, msg, rem, re) in unsafe_patterns() {
            if let Some(m) = re.find(line) {
                let abs_start = line_start + m.start();
                let abs_end = line_start + m.end();
                let inside_non_code = non_code_spans
                    .iter()
                    .any(|&(s, e)| abs_start >= s && abs_end <= e);
                if !inside_non_code {
                    findings.push(Finding {
                        rule_id: (*rule_id).into(),
                        severity: (*sev).into(),
                        dimension: "security_posture".into(),
                        file: rel.clone(),
                        line: line_no,
                        message: (*msg).into(),
                        remediation: (*rem).into(),
                    });
                }
            }
        }
    }

    let pqc_findings = crate::pqc_and_nist::scan_pqc_lines(&rel, &source);
    Some(FileScanResult {
        language: lang.label(),
        lines,
        is_test_file,
        functions,
        branches,
        exports_or_handlers: export_hits,
        observability_hits: obs_hits,
        doc_lines,
        findings,
        pqc_findings,
        sql_snippets,
    })
}

fn walk_ast(
    root: Node<'_>,
    src: &[u8],
    functions: &mut usize,
    branches: &mut usize,
    sql_snippets: &mut Vec<String>,
    non_code_spans: &mut Vec<(usize, usize)>,
) {
    let mut cursor = root.walk();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let kind = node.kind();
        let is_string = matches!(
            kind,
            "string_literal" | "raw_string_literal" | "string" | "template_string"
        );
        let is_comment = matches!(
            kind,
            "line_comment" | "block_comment" | "comment"
        );
        if is_string || is_comment {
            non_code_spans.push((node.start_byte(), node.end_byte()));
        }
        if matches!(
            kind,
            "function_item"
                | "function_declaration"
                | "method_definition"
                | "function_definition"
                | "method_declaration"
                | "arrow_function"
        ) {
            *functions += 1;
        }
        if matches!(
            kind,
            "if_expression"
                | "if_statement"
                | "for_expression"
                | "for_statement"
                | "while_expression"
                | "while_statement"
                | "match_arm"
                | "switch_case"
                | "catch_clause"
                | "conditional_expression"
        ) {
            *branches += 1;
        }
        if sql_snippets.len() < 10
            && is_string
            && let Ok(text) = node.utf8_text(src)
            && text.len() >= 20
            && text.len() <= 2000
            && sql_regex().is_match(text)
        {
            sql_snippets.push(text.trim_matches(|c| c == '"' || c == '\'' || c == '`').to_string());
        }
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_temp_multi_lang_repo() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("app.rs"),
            "/// doc\npub fn run(x: i32) -> i32 {\n  if x > 0 { x } else { 0 }\n}\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("app_test.py"), "def test_ok():\n    assert True\n").unwrap();
        std::fs::write(dir.path().join("Cargo.lock"), "").unwrap();

        let report = scan_repository(dir.path()).unwrap();
        assert_eq!(report.metrics.files_scanned, 2);
        assert!(report.metrics.has_lockfile);
        assert!(report.overall_score > 60.0);
        assert!(report.metrics.function_count >= 2);
    }

    #[test]
    fn ignores_unsafe_patterns_in_strings_and_comments_but_flags_real_code() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("rules.rs"),
            "// eval(ignored)\npub fn rule() -> &'static str { \"eval(not_executed)\" }\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("bad.js"),
            "export function run(x) { return eval(x); }\n",
        )
        .unwrap();
        let report = scan_repository(dir.path()).unwrap();
        assert!(
            report.findings.iter().all(|f| !(f.file == "rules.rs" && f.rule_id == "SEC-EVAL")),
            "string/comment should not trigger SEC-EVAL: {:?}",
            report.findings
        );
        assert!(
            report.findings.iter().any(|f| f.file == "bad.js" && f.rule_id == "SEC-EVAL"),
            "actual eval() call MUST trigger SEC-EVAL: {:?}",
            report.findings
        );
    }
}
