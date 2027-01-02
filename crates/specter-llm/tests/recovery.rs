use specter_llm::{CodingAgentRequest, run_work_order_agent};
use std::{fs, io::Write, path::Path, process::Command};

#[test]
fn agent_fixture() {
    let Ok(case) = fs::read_to_string(".recovery-fixture") else {
        return;
    };
    assert!(Path::new(".git").is_file());
    if case == "cleanup_failure" {
        git(Path::new("."), &["worktree", "lock", "."]);
    }
    if case == "gitlink" {
        fs::write("module/only-copy", "untracked").unwrap();
    }
    if matches!(case.as_str(), "staged_deleted" | "staged_divergent") {
        fs::write("draft", "staged version\n").unwrap();
        git(Path::new("."), &["add", "draft"]);
        if case == "staged_deleted" {
            fs::remove_file("draft").unwrap();
        } else {
            fs::write("draft", "working version\n").unwrap();
        }
    }
    if case == "bare_repository" {
        git(Path::new("."), &["init", "--bare", "cache"]);
        fs::write(".gitignore", "cache/\n").unwrap();
    }
    if case.starts_with("nested_") {
        if case == "nested_ignored" {
            fs::write(".gitignore", "vendor/\n").unwrap();
        }
        let nested = Path::new("vendor/project");
        fs::create_dir_all(nested).unwrap();
        git(nested, &["init"]);
        git(nested, &["config", "user.name", "Fixture"]);
        git(nested, &["config", "user.email", "fixture@example.invalid"]);
        fs::write(nested.join("only-copy"), "original").unwrap();
        git(nested, &["add", "only-copy"]);
        git(nested, &["commit", "--no-gpg-sign", "-m", "nested"]);
        fs::write(nested.join("only-copy"), "changed").unwrap();
    }
    fs::write("tracked", "updated\n").unwrap();
    fs::write("new file.bin", [0, 255, 7]).unwrap();
    writeln!(std::io::stderr(), "private-diagnostic-marker").unwrap();
    serde_json::to_writer(
        std::io::stdout(),
        &serde_json::json!({"id":3,"result":{"stopReason":"end_turn"}}),
    )
    .unwrap();
    writeln!(std::io::stdout()).unwrap();
    std::io::stdout().flush().unwrap();
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn exercise(case: &str) {
    let exe = std::env::current_exe().unwrap();
    if std::env::var_os("RECOVERY_TEST_CASE").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        git(root, &["init"]);
        git(root, &["config", "user.name", "Fixture"]);
        git(root, &["config", "user.email", "fixture@example.invalid"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        fs::write(root.join("tracked"), "before\n").unwrap();
        fs::write(root.join(".recovery-fixture"), case).unwrap();
        git(root, &["add", "tracked", ".recovery-fixture"]);
        git(root, &["commit", "-m", "base"]);
        if case == "gitlink" {
            let sha = git(root, &["rev-parse", "HEAD"]);
            git(
                root,
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    "160000",
                    &sha,
                    "module",
                ],
            );
            git(root, &["commit", "-m", "add gitlink"]);
        }
        let linked = root.join("linked");
        let checkout = if case == "linked_checkout" {
            git(root, &["worktree", "add", "--detach", "linked"]);
            linked.as_path()
        } else {
            root
        };
        let mut paths = vec![root.to_owned()];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        // The test harness rejects `pr create --fill`; never invoke a real publisher.
        fs::copy(
            &exe,
            root.join(format!("gh{}", std::env::consts::EXE_SUFFIX)),
        )
        .unwrap();
        assert!(
            Command::new(exe)
                .env("PATH", std::env::join_paths(paths).unwrap())
                .args(["--exact", case, "--nocapture"])
                .env("SPECTER_ALLOWED_WORKSPACES", root)
                .env("RECOVERY_TEST_CASE", case)
                .current_dir(checkout)
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let root = Path::new(".");
    let base = git(root, &["rev-parse", "HEAD"]);
    if case == "commit_failure" {
        git(root, &["config", "user.name", ""]);
    }
    let req = CodingAgentRequest {
        runner: "acp".into(),
        story_code: "WO-2536".into(),
        prompt: "private-prompt-marker".into(),
        repo_path: ".".into(),
        dry_run: false,
        use_worktree: true,
        verify_cmd: (case == "failed_verification").then(|| {
            vec![
                "git".into(),
                "rev-parse".into(),
                "--verify".into(),
                "private-verification-marker".into(),
            ]
        }),
        auto_commit: matches!(
            case,
            "failed_verification" | "commit_failure" | "nested_commit"
        ),
        auto_pr: case == "pr_failure",
        acp_command: Some(format!(
            "{} --exact agent_fixture --nocapture",
            exe.display()
        )),
    };
    if case == "storage_outage" {
        fs::write(".git/specter-recovery", "blocked").unwrap();
    }
    if case == "cleanup_failure" {
        git(root, &["worktree", "add", "--detach", "unrelated"]);
        fs::remove_dir_all("unrelated").unwrap();
    }
    let result = run_work_order_agent(&req);
    if case == "bare_repository" {
        assert_eq!(result.status, "failed");
        assert!(result.recovery_path.is_none());
        assert!(
            Path::new(result.worktree_path.as_ref().unwrap())
                .join("cache/HEAD")
                .exists()
        );
        return;
    }
    if case == "cleanup_failure" {
        assert_eq!(result.status, "failed");
        assert!(result.stderr_excerpt.contains("cleanup failed"));
        assert!(Path::new(result.recovery_path.as_ref().unwrap()).is_file());
        assert!(Path::new(result.worktree_path.as_ref().unwrap()).is_dir());
        assert!(Path::new(".git/worktrees/unrelated/HEAD").exists());
        return;
    }
    if case == "gitlink" {
        assert_eq!(result.status, "failed");
        assert!(result.recovery_path.is_none());
        let retained = Path::new(result.worktree_path.as_ref().unwrap());
        assert_eq!(
            fs::read_to_string(retained.join("module/only-copy")).unwrap(),
            "untracked"
        );
        return;
    }
    if case.starts_with("nested_") {
        assert_eq!(result.status, "failed", "{result:?}");
        assert!(result.commit_sha.is_none());
        assert!(result.recovery_path.is_none());
        assert!(result.stderr_excerpt.contains("retained"));
        let nested = Path::new(result.worktree_path.as_ref().unwrap()).join("vendor/project");
        assert_eq!(git(&nested, &["show", "HEAD:only-copy"]), "original");
        assert_eq!(
            fs::read_to_string(nested.join("only-copy")).unwrap(),
            "changed"
        );
        return;
    }
    if matches!(case, "staged_deleted" | "staged_divergent") {
        assert_eq!(result.status, "failed", "{result:?}");
        assert!(result.recovery_path.is_none());
        assert!(result.stderr_excerpt.contains("retained"));
        let retained = Path::new(result.worktree_path.as_ref().unwrap());
        assert_eq!(git(retained, &["show", ":draft"]), "staged version");
        let draft = retained.join("draft");
        if case == "staged_deleted" {
            assert!(!draft.exists());
        } else {
            assert_eq!(fs::read_to_string(draft).unwrap(), "working version\n");
        }
        return;
    }
    if case == "storage_outage" {
        assert_eq!(result.status, "failed");
        assert!(result.recovery_path.is_none());
        assert!(result.stderr_excerpt.contains("retained"));
        let retained = Path::new(result.worktree_path.as_ref().unwrap());
        assert_eq!(
            fs::read(retained.join("new file.bin")).unwrap(),
            [0, 255, 7]
        );
        fs::write(retained.join("sentinel"), "unique").unwrap();
        let retry = run_work_order_agent(&req);
        assert_eq!(retry.status, "failed");
        assert!(
            retained.join("sentinel").exists(),
            "retry destroyed retained workspace"
        );
        return;
    }
    if case == "commit_failure" {
        assert_eq!(result.status, "failed");
        assert!(result.commit_sha.is_none());
        assert_eq!(result.stderr_excerpt, "commit failed");
    } else if case == "pr_failure" {
        assert_eq!(result.status, "failed", "{result:?}");
        assert!(result.pr_url.is_none());
        assert!(result.commit_sha.is_some());
    } else if case == "failed_verification" {
        assert_eq!(result.status, "failed");
        assert_eq!(result.verification_passed, Some(false));
        assert!(!result.stderr_excerpt.contains("private-"));
    } else {
        assert_eq!(result.status, "succeeded", "{result:?}");
    }
    let json = serde_json::to_value(&result).unwrap();
    let path = Path::new(
        json["recovery_path"]
            .as_str()
            .expect("missing recovery manifest"),
    );
    let text = fs::read_to_string(path).unwrap();
    assert!(!text.contains("private-"));
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(manifest["base_sha"], base);
    if case == "failed_verification" {
        assert_eq!(manifest["verification_passed"], false);
        assert_eq!(manifest["diagnostic"], "verification failed");
    }
    assert_eq!(
        manifest["changed_files"],
        serde_json::json!(["new file.bin", "tracked"])
    );
    assert!(!Path::new(result.worktree_path.as_ref().unwrap()).exists());
    if case == "pr_failure" {
        assert_eq!(manifest["diagnostic"], "PR publication failed");
        assert_eq!(
            manifest["commit_sha"],
            git(root, &["rev-parse", &result.branch_name])
        );
    } else {
        assert_eq!(git(root, &["rev-parse", &result.branch_name]), base);
    }
    let patch = path
        .parent()
        .unwrap()
        .join(manifest["patch"].as_str().unwrap());
    git(root, &["apply", patch.to_str().unwrap()]);
    assert_eq!(fs::read("new file.bin").unwrap(), [0, 255, 7]);
    assert_eq!(fs::read_to_string("tracked").unwrap().trim(), "updated");
}

#[test]
fn linked_checkout() {
    exercise("linked_checkout");
}

#[test]
fn cleanup_failure() {
    exercise("cleanup_failure");
}

#[test]
fn gitlink() {
    exercise("gitlink");
}

#[test]
fn bare_repository() {
    exercise("bare_repository");
}

#[test]
fn nested_commit() {
    exercise("nested_commit");
}

#[test]
fn nested_repository() {
    exercise("nested_repository");
}

#[test]
fn nested_ignored() {
    exercise("nested_ignored");
}

#[test]
fn staged_deleted() {
    exercise("staged_deleted");
}

#[test]
fn staged_divergent() {
    exercise("staged_divergent");
}

#[test]
fn failed_verification() {
    exercise("failed_verification");
}

#[test]
fn pr_failure() {
    exercise("pr_failure");
}

#[test]
fn commit_failure() {
    exercise("commit_failure");
}

#[test]
fn storage_outage() {
    exercise("storage_outage");
}

#[test]
fn disabled_commits() {
    exercise("disabled_commits");
}
