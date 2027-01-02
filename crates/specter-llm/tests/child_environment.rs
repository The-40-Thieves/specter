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
