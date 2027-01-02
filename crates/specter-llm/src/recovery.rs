//! Keep exact patches out of the checkout and replay them in a private index.
use super::CodingAgentResult;
use crate::worktree::WorktreeHandle;
use specter_core::exec::{find_cli, run_command_with_timeout};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn git_path(path: &Path) -> io::Result<&str> {
    let s = path
        .to_str()
        .ok_or_else(|| io::Error::other("non-UTF8 storage path"))?;
    Ok(s.strip_prefix(r"\\?\").unwrap_or(s))
}

fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[tracing::instrument(level = "debug", skip_all, fields(base = %handle.base_sha))]
pub(super) fn save(handle: &WorktreeHandle, result: &CodingAgentResult) -> io::Result<String> {
    let exe = find_cli("git").ok_or_else(|| io::Error::other("git unavailable"))?;
    let metadata = handle.repo_root.join(".git");
    if metadata.canonicalize()? != metadata {
        return Err(io::Error::other("redirected git directory"));
    }
    let root = metadata.join("specter-recovery");
    if let Err(e) = fs::create_dir(&root)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    if root.canonicalize()? != root {
        return Err(io::Error::other("redirected recovery directory"));
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let dir = root.join(format!("{stamp}-{}", std::process::id()));
    let builder = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(builder, 0o700);
    builder.create(&dir)?;
    let index = dir.join("index");
    let env = [("GIT_INDEX_FILE", git_path(&index)?)];
    let run_git = |args: &[&str], vars: &[(&str, &str)]| -> io::Result<String> {
        let out = run_command_with_timeout(
            &exe,
            args,
            &handle.worktree_path,
            vars,
            Duration::from_secs(30),
        )?;
        if !out.success || out.stdout.contains('\u{fffd}') {
            return Err(io::Error::other("git snapshot failed"));
        }
        Ok(out.stdout)
    };
    let git = |args: &[&str]| run_git(args, &env);
    let base = &handle.base_sha;
    git(&["read-tree", "HEAD"])?;
    git(&["add", "-A"])?;
    let tree = git(&["write-tree"])?;
    // A single patch cannot represent both versions of a partially staged path.
    // Compare the real index to both HEAD and the exact tree we would replay.
    let index_diff = |revision: &str, vars: &[(&str, &str)]| {
        run_git(
            &[
                "diff",
                "--cached",
                "--no-renames",
                "--name-only",
                "-z",
                revision,
                "--",
            ],
            vars,
        )
    };
    let staged = index_diff("HEAD", &[])?;
    if !staged.is_empty() {
        let paths: std::collections::HashSet<_> = staged.split_terminator('\0').collect();
        if index_diff(tree.trim(), &[])?
            .split_terminator('\0')
            .any(|path| paths.contains(path))
        {
            return Err(io::Error::other("snapshot would lose staged changes"));
        }
    }
    let names = index_diff(base, &env)?;
    let files: Vec<_> = names.split_terminator('\0').collect();
    let patch = dir.join("changes.patch");
    let output = format!("--output={}", git_path(&patch)?);
    git(&[
        "diff",
        "--cached",
        "--binary",
        "--full-index",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        &output,
        base,
        "--",
    ])?;
    fs::OpenOptions::new()
        .write(true)
        .open(&patch)?
        .sync_all()?;
    git(&["read-tree", base])?;
    if !files.is_empty() {
        git(&[
            "apply",
            "--cached",
            "--whitespace=nowarn",
            git_path(&patch)?,
        ])?;
    }
    if git(&["write-tree"])? != tree {
        tracing::error!("replayed patch differs from captured tree");
        return Err(io::Error::other("patch replay mismatch"));
    }
    fs::remove_file(index)?;
    let manifest = dir.join("manifest.json");
    // Never persist raw agent output, command arguments, prompts or verifier logs.
    let diagnostic = if result.verification_passed == Some(false) {
        "verification failed"
    } else if result.status == "succeeded" {
        "completed"
    } else if result.commit_sha.is_some() {
        "PR publication failed"
    } else if result.stderr_excerpt == "commit failed" {
        "commit failed"
    } else {
        "agent failed"
    };
    let data = serde_json::to_vec_pretty(&serde_json::json!({
        "base_sha": base, "tree_sha": tree.trim(), "branch": handle.branch_name,
        "changed_files": files, "patch": "changes.patch", "commit_sha": result.commit_sha,
        "diagnostic": diagnostic, "status": result.status, "verification_passed": result.verification_passed,
    }))?;
    let temp = dir.join("manifest.tmp");
    let mut file = fs::File::create_new(&temp)?;
    file.write_all(&data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, &manifest)?;
    sync_dir(&dir)?;
    sync_dir(&root)?;
    sync_dir(&metadata)?;
    if fs::read(&manifest)? != data {
        return Err(io::Error::other("manifest readback mismatch"));
    }
    tracing::info!(
        changed_files = files.len(),
        "recovery snapshot replayed and persisted"
    );
    Ok(git_path(&manifest)?.to_owned())
}
