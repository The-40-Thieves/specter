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

/// Create an isolated Git worktree at `<repo>/.specter/worktrees/<slug>` on branch `specter/wo-<slug>`.
pub fn create_isolated_worktree(
    repo_root: &Path,
    story_code: &str,
    base_ref: &str,
) -> Result<WorktreeHandle, String> {
    let git = find_cli("git").ok_or_else(|| "git CLI not found on host".to_string())?;
    let slug = sanitize_slug(story_code)?;
    let branch_name = format!("specter/wo-{slug}");
    let worktrees_dir = repo_root.join(".specter").join("worktrees");
    std::fs::create_dir_all(&worktrees_dir)
        .map_err(|e| format!("failed to create worktrees dir: {e}"))?;
    let worktree_path = worktrees_dir.join(&slug);
    let wt_str = worktree_path.to_string_lossy().to_string();

    if worktree_path.exists() {
        let _ = run_command_with_timeout(
            &git,
            &["worktree", "remove", "--force", &wt_str],
            repo_root,
            &[],
            Duration::from_secs(GIT_TIMEOUT_SECS),
        );
    }

    let out = run_command_with_timeout(
        &git,
        &["worktree", "add", "-B", &branch_name, &wt_str, base_ref],
        repo_root,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    )
    .map_err(|e| format!("git worktree add failed to spawn: {e}"))?;
    if !out.success {
        return Err(format!("git worktree add failed: {}", out.stderr.trim()));
    }

    Ok(WorktreeHandle {
        repo_root: repo_root.to_path_buf(),
        worktree_path,
        branch_name,
    })
}

/// Force-remove an isolated worktree and prune stale Git worktree metadata.
pub fn remove_isolated_worktree(handle: &WorktreeHandle) {
    let Some(git) = find_cli("git") else {
        return;
    };
    let wt_str = handle.worktree_path.to_string_lossy().to_string();
    let _ = run_command_with_timeout(
        &git,
        &["worktree", "remove", "--force", &wt_str],
        &handle.repo_root,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    );
    let _ = run_command_with_timeout(
        &git,
        &["worktree", "prune"],
        &handle.repo_root,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    );
}

/// Execute a verification command inside the isolated worktree with a 120s timeout.
pub fn run_verify_in_worktree(
    worktree_path: &Path,
    cmd: &[String],
) -> Result<(bool, String), String> {
    let Some(first) = cmd.first() else {
        return Ok((true, "no verify command specified".into()));
    };
    let exe = find_cli(first).ok_or_else(|| format!("verify binary '{first}' not found"))?;
    let args: Vec<&str> = cmd.iter().skip(1).map(String::as_str).collect();
    let out = run_command_with_timeout(
        &exe,
        &args,
        worktree_path,
        &[],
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
    if st.stdout.trim().is_empty() {
        return (None, None, "no changes to commit in worktree".into());
    }
    let _ = run_command_with_timeout(
        &git,
        &["add", "-A"],
        worktree_path,
        &[],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    );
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
                if pr.success {
                    pr_url = Some(pr.stdout.trim().to_string());
                    note = format!("{note}; opened PR");
                } else {
                    note = format!("{note}; gh pr skipped: {}", pr.stderr.trim());
                }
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

        let handle = create_isolated_worktree(root, "WO-001", "HEAD").expect("worktree created");
        assert!(handle.worktree_path.is_dir());
        assert_eq!(handle.branch_name, "specter/wo-wo-001");

        std::fs::write(handle.worktree_path.join("feature.txt"), "hello").unwrap();
        let (sha, pr, note) =
            commit_and_optional_pr(&handle.worktree_path, "WO-001", "Add feature", false);
        assert!(sha.is_some(), "expected commit sha, note={note}");
        assert!(pr.is_none());

        remove_isolated_worktree(&handle);
        assert!(!handle.worktree_path.exists());
    }
}
