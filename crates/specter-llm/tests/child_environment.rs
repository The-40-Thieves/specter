use specter_core::exec::run_command_with_timeout;
use specter_llm::{AcpRunConfig, run_acp_session};
use std::{io::Write, process::Command, time::Duration};

const SERVER_ONLY: &[&str] = &[
    "DATABASE_URL",
    "SPECTER_JWT_SECRET",
    "GITHUB_TOKEN",
    "GH_TOKEN",
    "SPECTER_UNLISTED_CANARY",
];

#[test]
fn child_environment() {
    // Seed only a subprocess, never mutate the parallel test runner's environment.
    let exe = std::env::current_exe().unwrap();
    if std::env::var_os("SPECTER_UNLISTED_CANARY").is_none() {
        let status = Command::new(exe)
            .args(["--exact", "child_environment", "--nocapture"])
            .envs(SERVER_ONLY.iter().map(|key| (key, "fixture")))
            .env("GIT_INDEX_FILE", "ambient-index")
            .env("SPECTER_VERIFY_PG_PORT", "48123")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let cwd = std::env::current_dir().unwrap();
    let timeout = Duration::from_secs(10);
    let args = [
        "--exact",
        "environment_probe",
        "--nocapture",
        "--skip",
        "timeout-marker",
    ];
    let output = run_command_with_timeout(
        &exe,
        &args,
        &cwd,
        &[
            ("GIT_INDEX_FILE", "recovery-index"),
            ("TERM", "xterm-256color"),
        ],
        timeout,
    )
    .unwrap();
    assert!(
        output.success && output.stdout.contains("overrides-ok"),
        "{}",
        output.stderr
    );
    let cmd = vec![
        exe.to_string_lossy().into_owned(),
        "--exact".into(),
        "verifier_probe".into(),
        "--skip".into(),
        "check-urls".into(),
    ];
    assert!(specter_llm::run_verify_in_worktree(&cwd, &cmd).unwrap().0);
    let acp = run_acp_session(&AcpRunConfig {
        command: exe.to_string_lossy().into_owned(),
        args: [
            "--exact",
            "environment_probe",
            "--nocapture",
            "--skip",
            "acp-marker",
        ]
        .map(String::from)
        .into(),
        cwd,
        prompt: String::new(),
        timeout,
    })
    .unwrap();
    assert!(acp.success, "{}", acp.stderr_excerpt);
}

#[test]
fn verifier_probe() {
    if std::env::args().any(|v| v == "check-urls") {
        for (key, role) in [
            ("DATABASE_URL", "specter_app"),
            ("DATABASE_ADMIN_URL", "postgres"),
        ] {
            assert!(
                std::env::var(key).unwrap() == format!("postgres://{role}@127.0.0.1:48123/specter")
            );
        }
        assert!(std::env::var_os("SPECTER_UNLISTED_CANARY").is_none());
    }
}

#[test]
fn acp_deadline_includes_descendant_pipe_drain() {
    check_acp_tree("spawn-holder");
}

#[test]
fn acp_terminates_descendant_after_launcher_exits() {
    check_acp_tree("exit-holder");
}

fn check_acp_tree(role: &str) {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    let start = std::time::Instant::now();
    let output = run_acp_session(&AcpRunConfig {
        command: exe.to_string_lossy().into_owned(),
        args: ["--exact", "pipe_holder", "--nocapture", "--skip", role]
            .map(String::from)
            .into(),
        cwd: dir.path().to_owned(),
        prompt: String::new(),
        timeout: Duration::from_millis(500),
    })
    .unwrap();
    assert!(output.timed_out && !output.success);
    assert!(start.elapsed() < Duration::from_secs(4));
    let addr = std::fs::read_to_string(dir.path().join("listener")).unwrap();
    std::net::TcpListener::bind(addr).expect("ACP descendant still listening");
}

#[test]
fn pipe_holder() {
    let exit = std::env::args().any(|a| a == "exit-holder");
    if exit || std::env::args().any(|a| a == "spawn-holder") {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "pipe_holder",
                "--nocapture",
                "--skip",
                "hold-open",
            ])
            .spawn()
            .unwrap();
        if exit {
            std::process::exit(0);
        }
        child.wait().unwrap();
    } else if std::env::args().any(|a| a == "hold-open") {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        std::fs::write("listener", socket.local_addr().unwrap().to_string()).unwrap();
        std::thread::sleep(Duration::from_secs(6));
    }
}

#[test]
fn environment_probe() {
    let acp = std::env::args().any(|arg| arg == "acp-marker");
    if !acp && !std::env::args().any(|arg| arg == "timeout-marker") {
        return;
    }
    for key in SERVER_ONLY {
        assert!(std::env::var_os(key).is_none(), "inherited {key}");
    }
    assert!(std::env::var_os("PATH").is_some());
    if acp {
        assert!(std::env::var_os("GIT_INDEX_FILE").is_none());
        writeln!(
            std::io::stdout(),
            r#"{{"id":3,"result":{{"stopReason":"end_turn"}}}}"#
        )
        .unwrap();
        std::io::stdout().flush().unwrap();
        return;
    }
    assert_eq!(std::env::var("GIT_INDEX_FILE").unwrap(), "recovery-index");
    assert_eq!(std::env::var("TERM").unwrap(), "xterm-256color");
    writeln!(std::io::stdout(), "overrides-ok").unwrap();
}
