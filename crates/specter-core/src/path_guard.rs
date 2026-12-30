//! Shared workspace path canonicalization and containment validation.
//!
//! Enforces strict traversal rejection (`..`, NUL bytes, non-directories) and
//! root containment checks against `SPECTER_ALLOWED_WORKSPACES` (defaulting
//! to the current working directory).

use std::path::{Component, Path, PathBuf};

/// Resolve the allowed workspace root directories.
///
/// Reads `SPECTER_ALLOWED_WORKSPACES` (using the platform `PATH` separator).
/// When unset or empty, defaults to the canonicalized current working directory.
#[must_use]
pub fn resolve_allowed_roots() -> Vec<PathBuf> {
    if let Ok(raw) = std::env::var("SPECTER_ALLOWED_WORKSPACES") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return std::env::split_paths(trimmed)
                .filter_map(|p| std::fs::canonicalize(p).ok())
                .filter(|p| p.is_dir())
                .collect();
        }
    }
    std::env::current_dir()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .into_iter()
        .collect()
}

/// Validate and canonicalize `raw` ensuring it is an existing directory contained
/// within one of `allowed_roots`.
pub fn validate_workspace_dir_within(
    raw: &Path,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, String> {
    let raw_str = raw.to_string_lossy();
    if raw_str.trim().is_empty() {
        return Err("workspace path cannot be empty".into());
    }
    if raw_str.contains('\0') {
        return Err("workspace path contains NUL byte".into());
    }
    if raw_str.contains("..") {
        return Err("workspace path cannot contain parent traversal ('..')".into());
    }
    if raw.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("workspace path cannot contain parent directory component".into());
    }
    if allowed_roots.is_empty() {
        return Err("no allowed workspace roots configured".into());
    }

    let canonical =
        std::fs::canonicalize(raw).map_err(|e| format!("invalid workspace path: {e}"))?;
    if !canonical.is_dir() {
        return Err("workspace path must be an existing directory".into());
    }

    let matched_base = allowed_roots
        .iter()
        .find(|base| canonical.starts_with(base))
        .ok_or_else(|| {
            format!(
                "workspace path '{}' is outside allowed roots (configure SPECTER_ALLOWED_WORKSPACES)",
                canonical.display()
            )
        })?;
    if !canonical.starts_with(matched_base) {
        return Err("workspace path failed containment check".into());
    }
    Ok(canonical)
}

/// Validate and canonicalize `raw` against [`resolve_allowed_roots`].
pub fn validate_workspace_dir(raw: &Path) -> Result<PathBuf, String> {
    validate_workspace_dir_within(raw, &resolve_allowed_roots())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "specter-path-guard-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        std::fs::canonicalize(dir).expect("canonicalize temp dir")
    }

    #[test]
    fn allows_directory_inside_root() {
        let root = unique_temp_dir("root");
        let sub = root.join("repo");
        std::fs::create_dir_all(&sub).expect("create subdir");

        let got = validate_workspace_dir_within(&sub, std::slice::from_ref(&root))
            .expect("subdir inside root should be allowed");
        assert_eq!(got, std::fs::canonicalize(&sub).expect("canon sub"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_parent_traversal() {
        let root = unique_temp_dir("trav");
        let bad = PathBuf::from(format!("{}/../escape", root.display()));
        let err = validate_workspace_dir_within(&bad, std::slice::from_ref(&root))
            .expect_err("traversal must fail");
        assert!(err.contains(".."), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_nul_byte() {
        let root = unique_temp_dir("nul");
        let bad = Path::new("repo\0evil");
        let err = validate_workspace_dir_within(bad, std::slice::from_ref(&root))
            .expect_err("nul byte must fail");
        assert!(err.contains("NUL"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_directory_outside_allowed_roots() {
        let allowed = unique_temp_dir("allowed");
        let outside = unique_temp_dir("outside");

        let err = validate_workspace_dir_within(&outside, std::slice::from_ref(&allowed))
            .expect_err("outside dir must fail");
        assert!(
            err.contains("outside allowed roots"),
            "unexpected error: {err}"
        );

        let _ = std::fs::remove_dir_all(&allowed);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn rejects_nonexistent_path() {
        let root = unique_temp_dir("missing");
        let missing = root.join("does-not-exist");
        let err = validate_workspace_dir_within(&missing, std::slice::from_ref(&root))
            .expect_err("missing path must fail");
        assert!(
            err.contains("invalid workspace path"),
            "unexpected error: {err}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
