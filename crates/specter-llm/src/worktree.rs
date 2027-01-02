//! Git worktree isolation, bounded verification test runner, and `[WO-XXX]`
//! commit / optional GitHub PR automation for parallel coding-agent runs.

use specter_core::exec::{find_cli, run_command_with_timeout};
use std::path::{Path, PathBuf};
use std::time::Duration;

const GIT_TIMEOUT_SECS: u64 = 30;
const VERIFY_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone)]
pub struct WorktreeHandle {
    pub repo_root: PathBuf,
    pub worktree_path: PathBuf,
    pub branch_name: String,
    pub base_sha: String,
    pub(crate) metadata_dir: PathBuf,
}

fn sanitize_slug(story_code: &str) -> Result<String, String> {
    let slug: String = story_code
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        return Err("story_code produced empty worktree slug".into());
    }
    Ok(trimmed)
}

/// Create an isolated Git worktree at `<repo>/.specter/worktrees/<slug>` on branch `specter/wo-<slug>`,
/// validating that `repo_root` stays strictly within `allowed_roots`.
#[tracing::instrument(level = "debug", skip_all)]
pub fn create_isolated_worktree_within(
    repo_root: &Path,
    allowed_roots: &[PathBuf],
    story_code: &str,
    base_ref: &str,
) -> Result<WorktreeHandle, String> {
    let raw_str = repo_root.to_string_lossy();
    if raw_str.trim().is_empty() || raw_str.contains('\0') || raw_str.contains("..") {
        return Err("repo_root contains invalid path characters or traversal ('..')".into());
    }
    if repo_root
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("repo_root cannot contain parent directory component".into());
    }
    let canonical_root =
        std::fs::canonicalize(repo_root).map_err(|e| format!("invalid repo_root: {e}"))?;
    if !canonical_root.is_dir() {
        return Err("repo_root must be an existing directory".into());
    }
    let matched_base = allowed_roots
        .iter()
        .find(|base| canonical_root.starts_with(base))
        .ok_or_else(|| {
            format!(
                "repo_root '{}' is outside allowed roots (configure SPECTER_ALLOWED_WORKSPACES)",
                canonical_root.display()
            )
        })?;
    if !canonical_root.starts_with(matched_base) {
        return Err("repo_root failed containment check".into());
    }

    let git = find_cli("git").ok_or_else(|| "git CLI not found on host".to_string())?;
    let slug = sanitize_slug(story_code)?;
    if slug.contains("..") || slug.contains('/') || slug.contains('\\') {
        return Err("sanitized worktree slug contains invalid path characters".into());
    }
    // A retry must never reset a retained branch, including one with unpublished commits.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "invalid system time")?
        .as_nanos();
    let branch_name = format!("specter/wo-{slug}-{stamp}");
    let worktrees_dir = canonical_root.join(".specter").join("worktrees");
    if !worktrees_dir.starts_with(&canonical_root) {
        return Err("worktrees directory escaped repo_root".into());
    }
    std::fs::create_dir_all(&worktrees_dir)
        .map_err(|e| format!("failed to create worktrees dir: {e}"))?;
    let canonical_worktrees_dir = std::fs::canonicalize(&worktrees_dir)
        .map_err(|e| format!("failed to canonicalize worktrees dir: {e}"))?;
    if !canonical_worktrees_dir.starts_with(&canonical_root) {
        return Err("canonical worktrees directory escaped repo_root".into());
    }
    let worktree_path = canonical_worktrees_dir.join(&slug);
    if !worktree_path.starts_with(&canonical_worktrees_dir) {
        return Err("worktree path escaped worktrees directory".into());
    }
    let wt_str = worktree_path
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or_else(|| worktree_path.to_string_lossy().to_string());

    // A previous recovery outage may have left the only copy here.
    if worktree_path
        .try_exists()
        .map_err(|_| "cannot inspect worktree path")?
    {
        return Err(format!("worktree already exists; retained at {wt_str}"));
    }

    let base = run_command_with_timeout(
        &git,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base_ref}^{{commit}}"),
        ],
        &canonical_root,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    )
    .map_err(|_| "could not resolve worktree base")?;
    if !base.success {
        return Err("invalid worktree base".into());
    }
    let base_sha = base.stdout.trim().to_owned();
    // Pin the trusted parent checkout's metadata before the agent can edit files.
    let mut metadata_dir = canonical_root.join(".git");
    if metadata_dir.is_file() {
        let common = run_command_with_timeout(
            &git,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            &canonical_root,
            &[],
            Duration::from_secs(GIT_TIMEOUT_SECS),
        )
        .map_err(|_| "cannot resolve common Git directory")?;
        if !common.success || common.stdout.contains('\u{fffd}') {
            return Err("invalid common Git directory".into());
        }
        metadata_dir = Path::new(common.stdout.trim())
            .canonicalize()
            .map_err(|_| "invalid Git metadata path")?;
        if !allowed_roots
            .iter()
            .any(|root| metadata_dir.starts_with(root))
            || !metadata_dir.ends_with(".git")
        {
            return Err("linked checkout requires its parent repository in allowed roots".into());
        }
    }
    let out = run_command_with_timeout(
        &git,
        &["worktree", "add", "-b", &branch_name, &wt_str, &base_sha],
        &canonical_root,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    )
    .map_err(|e| format!("git worktree add failed to spawn: {e}"))?;
    if !out.success {
        return Err(format!("git worktree add failed: {}", out.stderr.trim()));
    }

    Ok(WorktreeHandle {
        metadata_dir,
        repo_root: canonical_root,
        worktree_path,
        branch_name,
        base_sha,
    })
}

/// Create an isolated Git worktree at `<repo>/.specter/worktrees/<slug>` on branch `specter/wo-<slug>`,
/// validating `repo_root` against [`specter_core::resolve_allowed_roots`].
pub fn create_isolated_worktree(
    repo_root: &Path,
    story_code: &str,
    base_ref: &str,
) -> Result<WorktreeHandle, String> {
    create_isolated_worktree_within(
        repo_root,
        &specter_core::resolve_allowed_roots(),
        story_code,
        base_ref,
    )
}

/// Remove only the specified isolated worktree, never unrelated registrations.
#[tracing::instrument(level = "debug", skip_all)]
pub fn remove_isolated_worktree(handle: &WorktreeHandle) -> std::io::Result<()> {
    let git = find_cli("git").ok_or_else(|| std::io::Error::other("git unavailable"))?;
    let path = handle
        .worktree_path
        .to_str()
        .ok_or_else(|| std::io::Error::other("invalid worktree path"))?;
    let wt_str = path.strip_prefix(r"\\?\").unwrap_or(path);
    let out = run_command_with_timeout(
        &git,
        &["worktree", "remove", "--force", wt_str],
        &handle.repo_root,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    )?;
    if !out.success || out.timed_out || handle.worktree_path.try_exists()? {
        return Err(std::io::Error::other("worktree cleanup failed"));
    }
    Ok(())
}

/// Execute a verification command inside the isolated worktree with a 120s timeout.
#[tracing::instrument(level = "debug", skip_all)]
pub fn run_verify_in_worktree(
    worktree_path: &Path,
    cmd: &[String],
) -> Result<(bool, String), String> {
    let Some(first) = cmd.first() else {
        return Err("verification command required".into());
    };
    let exe = find_cli(first).ok_or_else(|| format!("verify binary '{first}' not found"))?;
    let args: Vec<&str> = cmd.iter().skip(1).map(String::as_str).collect();
    // Only a separately provisioned, disposable loopback database may be exposed.
    let mut vars = Vec::new();
    let (app, admin);
    if let Ok(raw) = std::env::var("SPECTER_VERIFY_PG_PORT") {
        let port = raw
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 1024 && *p != 5432)
            .ok_or("invalid disposable verification port")?;
        app = format!("postgres://specter_app@127.0.0.1:{port}/specter");
        admin = format!("postgres://postgres@127.0.0.1:{port}/specter");
        vars.extend([
            ("DATABASE_URL", app.as_str()),
            ("DATABASE_ADMIN_URL", admin.as_str()),
        ]);
    }
    let out = run_command_with_timeout(
        &exe,
        &args,
        worktree_path,
        &vars,
        Duration::from_secs(VERIFY_TIMEOUT_SECS),
    )
    .map_err(|e| format!("verify command failed to spawn: {e}"))?;
    let summary = if out.timed_out {
        format!("verify timed out after {VERIFY_TIMEOUT_SECS}s")
    } else if out.success {
        out.stdout.chars().take(600).collect()
    } else {
        out.stderr
            .chars()
            .chain(out.stdout.chars())
            .take(600)
            .collect()
    };
    Ok((out.success && !out.timed_out, summary))
}

/// Stage changes in `worktree_path`, commit with `[STORY] title`, and optionally open a PR via `gh`.
#[must_use]
#[tracing::instrument(level = "debug", skip_all)]
pub fn commit_and_optional_pr(
    worktree_path: &Path,
    story_code: &str,
    title: &str,
    auto_pr: bool,
) -> (Option<String>, Option<String>, String) {
    let Some(git) = find_cli("git") else {
        return (None, None, "git CLI not found".into());
    };
    let status = run_command_with_timeout(
        &git,
        &["status", "--porcelain"],
        worktree_path,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    );
    let Ok(st) = status else {
        return (None, None, "git status failed".into());
    };
    if !st.success {
        return (None, None, "git status failed".into());
    }
    if st.stdout.trim().is_empty() {
        return (None, None, "no changes to commit in worktree".into());
    }
    let staged = run_command_with_timeout(
        &git,
        &["add", "-A"],
        worktree_path,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    );
    if !staged.is_ok_and(|o| o.success) {
        return (None, None, "git add failed".into());
    }
    let msg = format!("[{story_code}] {title}");
    let commit = run_command_with_timeout(
        &git,
        &["commit", "-m", &msg],
        worktree_path,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    );
    let Ok(cm) = commit else {
        return (None, None, "git commit failed to spawn".into());
    };
    if !cm.success {
        return (
            None,
            None,
            format!("git commit failed: {}", cm.stderr.trim()),
        );
    }
    let sha = run_command_with_timeout(
        &git,
        &["rev-parse", "HEAD"],
        worktree_path,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    )
    .ok()
    .filter(|o| o.success)
    .map(|o| o.stdout.trim().to_string());

    if sha.as_deref().is_none_or(str::is_empty) {
        return (None, None, "commit lookup failed".into());
    }
    let mut pr_url = None;
    let mut note = format!("committed {}", sha.as_deref().unwrap_or("HEAD"));
    if auto_pr {
        if let Some(gh) = find_cli("gh") {
            if let Ok(pr) = run_command_with_timeout(
                &gh,
                &["pr", "create", "--fill", "--title", &msg],
                worktree_path,
                &[],
                Duration::from_secs(GIT_TIMEOUT_SECS),
            ) {
                if pr.success
                    && pr.stdout.trim().starts_with("https://")
                    && pr.stdout.trim().contains("/pull/")
                {
                    pr_url = Some(pr.stdout.trim().to_string());
                    note = format!("{note}; opened PR");
                } else {
                    note = format!("{note}; PR publication failed");
                }
            } else {
                note = format!("{note}; gh failed to run");
            }
        } else {
            note = format!("{note}; gh CLI not installed");
        }
    }
    (sha, pr_url, note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_commits_and_removes_isolated_worktree() {
        let Some(git) = find_cli("git") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let _ =
            run_command_with_timeout(&git, &["init"], root, &[], Duration::from_secs(10)).unwrap();
        let _ = run_command_with_timeout(
            &git,
            &["config", "user.email", "test@specter.local"],
            root,
            &[],
            Duration::from_secs(10),
        )
        .unwrap();
        let _ = run_command_with_timeout(
            &git,
            &["config", "user.name", "Specter Test"],
            root,
            &[],
            Duration::from_secs(10),
        )
        .unwrap();
        std::fs::write(root.join("README.md"), "# demo\n").unwrap();
        let _ = run_command_with_timeout(&git, &["add", "."], root, &[], Duration::from_secs(10))
            .unwrap();
        let _ = run_command_with_timeout(
            &git,
            &["commit", "-m", "init"],
            root,
            &[],
            Duration::from_secs(10),
        )
        .unwrap();

        let canonical_root = std::fs::canonicalize(root).expect("canonical root");
        let handle = create_isolated_worktree_within(
            root,
            std::slice::from_ref(&canonical_root),
            "WO-001",
            "HEAD",
        )
        .expect("worktree created");
        assert!(handle.worktree_path.is_dir());
        assert!(handle.branch_name.starts_with("specter/wo-wo-001-"));

        std::fs::write(handle.worktree_path.join("feature.txt"), "hello").unwrap();
        let (sha, pr, note) =
            commit_and_optional_pr(&handle.worktree_path, "WO-001", "Add feature", false);
        assert!(sha.is_some(), "expected commit sha, note={note}");
        assert!(pr.is_none());

        remove_isolated_worktree(&handle).unwrap();
        assert!(!handle.worktree_path.exists());
        let retry =
            create_isolated_worktree_within(root, &[canonical_root], "WO-001", "HEAD").unwrap();
        assert_ne!(retry.branch_name, handle.branch_name);
        remove_isolated_worktree(&retry).unwrap();
    }

    #[test]
    fn empty_verifier_is_not_a_pass() {
        assert!(run_verify_in_worktree(Path::new("."), &[]).is_err());
    }

    #[test]
    fn rejects_traversal_and_outside_allowed_roots() {
        let allowed = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let allowed_canon = std::fs::canonicalize(allowed.path()).unwrap();

        let trav = allowed.path().join("..").join("escape");
        let err_trav = create_isolated_worktree_within(
            &trav,
            std::slice::from_ref(&allowed_canon),
            "WO-002",
            "HEAD",
        )
        .expect_err("traversal should be rejected");
        assert!(err_trav.contains(".."), "unexpected err: {err_trav}");

        let err_out = create_isolated_worktree_within(
            outside.path(),
            std::slice::from_ref(&allowed_canon),
            "WO-003",
            "HEAD",
        )
        .expect_err("outside root should be rejected");
        assert!(
            err_out.contains("outside allowed roots"),
            "unexpected err: {err_out}"
        );
    }
}
