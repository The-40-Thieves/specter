use super::*;
use std::io::Write;
use std::net::TcpListener;

const FIXTURE: &[&str] = &[
    "--exact",
    "exec::timeout_tests::pipe_fixture",
    "--nocapture",
];

#[test]
fn pipe_fixture() {
    let Ok(role) = std::env::var("SPECTER_PIPE_FIXTURE") else {
        return;
    };
    if role == "descendant" {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        writeln!(
            std::io::stdout(),
            "listener={}",
            listener.local_addr().unwrap()
        )
        .unwrap();
        writeln!(std::io::stderr(), "pipe held").unwrap();
        thread::sleep(Duration::from_secs(5));
        return;
    }
    let mut descendant = Command::new(std::env::current_exe().unwrap())
        .args(FIXTURE)
        .env("SPECTER_PIPE_FIXTURE", "descendant")
        .spawn()
        .unwrap();
    if role == "exit" {
        // Simulate a launcher that exits while its child still owns both pipes.
        std::process::exit(0);
    }
    descendant.wait().unwrap();
}

#[test]
fn timeout_terminates_descendant_holding_pipes() {
    check_tree("wait");
}

#[test]
fn timeout_applies_after_parent_exits() {
    check_tree("exit");
}

fn check_tree(role: &str) {
    let start = Instant::now();
    let output = run_command_with_timeout(
        &std::env::current_exe().unwrap(),
        FIXTURE,
        &std::env::temp_dir(),
        &[("SPECTER_PIPE_FIXTURE", role)],
        Duration::from_millis(800),
    )
    .unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    assert!(output.timed_out && !output.success, "{output:?}");
    assert!(output.stderr.contains("pipe held"), "{output:?}");
    let address = output
        .stdout
        .split_once("listener=")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap();
    TcpListener::bind(address).expect("descendant still holds its listener");
}
