use std::process::Command;

#[test]
fn live_without_approval_is_not_a_successful_preview() {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_specter"));
    cmd.env_remove("DATABASE_URL")
        .env_remove("SPECTER_AGENT_PROJECT_ID")
        .args([
            "agent",
            "run",
            "--story",
            "WO-THE-2287",
            "--runner",
            "mock",
            "--prompt",
            "preview",
        ]);
    let preview = cmd.output().unwrap();
    assert!(preview.status.success());
    let body: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(body["status"], "dry_run");
    assert!(body["verification_passed"].is_null());
    let denied = cmd.arg("--execute").output().unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("SPECTER_AGENT_PROJECT_ID"));
}
