//! Windows-safe CLI path discovery and bounded-timeout subprocess runner.
//!
//! Uses explicit argv lists (never shell string interpolation), wraps Windows
//! `.cmd`/`.bat` shims via `cmd.exe /C` and `.ps1` scripts via `powershell.exe`,
//! drains stdout/stderr on background threads to avoid pipe buffer deadlocks,
//! and bounds execution and pipe draining with process-tree cleanup.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    pub exit_code: i32,
    pub success: bool,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Returns candidate binary directories from `PATH` plus known local engineering installs.
#[must_use]
pub fn candidate_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(path_var) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let h = PathBuf::from(&home);
        for rel in [
            ".local/bin",
            ".cargo/bin",
            ".grok/bin",
            ".hermes/bin",
            ".opencode/bin",
            ".bun/bin",
            "bin",
            "scoop/shims",
            "AppData/Roaming/npm",
            "AppData/Local/agy/bin",
            "AppData/Local/Programs/@opencode-aidesktop",
            "AppData/Local/Programs/cursor/resources/app/bin",
            "AppData/Local/Programs/Microsoft VS Code/bin",
            "AppData/Local/Google/Cloud SDK/google-cloud-sdk/bin",
            "AppData/Local/Programs/Python/Python313/Scripts",
            ".venv/Scripts",
        ] {
            dirs.push(h.join(rel));
        }
    }
    if let Ok(localapp) = std::env::var("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(localapp)
                .join("Programs")
                .join("@opencode-aidesktop"),
        );
    }
    // Environment-driven extra tool directories (platform path-separator list).
    if let Ok(extra) = std::env::var("SPECTER_EXTRA_BIN_DIRS") {
        dirs.extend(parse_extra_bin_dirs(&extra));
    }
    // Environment-driven JDK root directory (scans `<root>/*/bin`, newest first).
    if let Ok(jdk_root) = std::env::var("SPECTER_JDK_HOME_ROOT")
        && !jdk_root.trim().is_empty()
    {
        dirs.extend(scan_jdk_bin_dirs(Path::new(&jdk_root)));
    }
    if let Ok(java_home) = std::env::var("JAVA_HOME")
        && !java_home.trim().is_empty()
    {
        dirs.push(PathBuf::from(java_home).join("bin"));
    }
    for fixed in [
        r"C:\Program Files\Git\cmd",
        r"C:\Program Files\GitHub CLI",
        r"C:\Program Files\Docker\Docker\resources\bin",
    ] {
        dirs.push(PathBuf::from(fixed));
    }
    dirs
}

fn parse_extra_bin_dirs(raw: &str) -> Vec<PathBuf> {
    std::env::split_paths(raw)
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

fn scan_jdk_bin_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut jdk_bins: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("bin"))
        .filter(|p| p.is_dir())
        .collect();
    jdk_bins.sort();
    jdk_bins.reverse(); // Prefer newest JDK version first
    jdk_bins
}

fn find_cli_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let p_in = Path::new(name);
    if p_in.components().count() > 1 && p_in.is_file() {
        return Some(p_in.to_path_buf());
    }
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ".ps1", ""]
    } else {
        &[""]
    };
    let aliases: &[&str] = if name == "opencode" {
        &["opencode", "opencode-cli"]
    } else {
        std::slice::from_ref(&name)
    };
    for alias in aliases {
        for dir in dirs {
            for ext in exts {
                let p = dir.join(format!("{alias}{ext}"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Locate a binary in `PATH` or known local engineering install directories.
#[must_use]
pub fn find_cli(name: &str) -> Option<PathBuf> {
    let dirs = candidate_bin_dirs();
    find_cli_in_dirs(name, &dirs)
}

/// Build `(program, argv)` wrapping Windows `.cmd`/`.bat`/`.ps1` shims safely.
#[must_use]
pub fn wrap_command_for_platform(
    exe: &Path,
    args: &[&str],
    is_windows: bool,
) -> (String, Vec<String>) {
    let exe_str = exe.to_string_lossy().to_string();
    let ext = exe
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if is_windows && matches!(ext.as_str(), "cmd" | "bat") {
        let mut out = Vec::with_capacity(args.len() + 2);
        out.push("/C".to_string());
        out.push(exe_str);
        out.extend(args.iter().map(|s| (*s).to_string()));
        ("cmd.exe".to_string(), out)
    } else if is_windows && ext == "ps1" {
        let mut out = Vec::with_capacity(args.len() + 5);
        out.extend([
            "-NoProfile".to_string(),
            "-ExecutionPolicy".to_string(),
            "Bypass".to_string(),
            "-File".to_string(),
            exe_str,
        ]);
        out.extend(args.iter().map(|s| (*s).to_string()));
        ("powershell.exe".to_string(), out)
    } else {
        (exe_str, args.iter().map(|s| (*s).to_string()).collect())
    }
}

/// Start with only tool lookup, profile, temporary directory and OS paths.
/// Callers may add explicit overrides (e.g. a private Git recovery index).
#[must_use]
pub fn child_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    cmd.env_clear();
    for key in [
        "PATH",
        "HOME",
        "TMPDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd
}

/// Best-effort termination of a tree started by `child_command`. The caller
/// retains ownership and must reap the child. Never pass caller-supplied PIDs.
pub fn terminate_child_tree(child: &mut Child, _launched: std::time::SystemTime) {
    #[cfg(windows)]
    if matches!(child.try_wait(), Ok(Some(_))) {
        terminate_orphans(child, _launched);
        return;
    }
    #[cfg(unix)]
    {
        let mut kill = child_command("/bin/kill");
        kill.arg("-9");
        // procps needs the separator; BSD kill accepts a negative PGID directly.
        #[cfg(target_os = "linux")]
        kill.arg("--");
        run_cleanup(
            kill.arg(format!("-{}", child.id())),
            Duration::from_millis(500),
        );
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SYSTEMROOT") {
        let taskkill = PathBuf::from(root).join("System32/taskkill.exe");
        run_cleanup(
            child_command(&taskkill.to_string_lossy())
                .args(["/F", "/T", "/PID"])
                .arg(child.id().to_string()),
            Duration::from_millis(1000),
        );
    }
    let _ = child.kill();
}

// taskkill /T cannot target an exited root. Its Child handle still pins the
// Windows PID; exclude older processes whose parent previously used that PID.
#[cfg(windows)]
fn terminate_orphans(child: &Child, launched: std::time::SystemTime) {
    let Some(root) = std::env::var_os("SYSTEMROOT") else {
        return;
    };
    let Ok(since) = launched.duration_since(std::time::UNIX_EPOCH) else {
        return;
    };
    let powershell = PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    // Fixed script only; neither the program nor any user argv is evaluated.
    const SCRIPT: &str = r#"
        $since = [DateTimeOffset]::FromUnixTimeMilliseconds([long]$env:SPECTER_START_MS).UtcDateTime
        $filter = 'ParentProcessId=' + [uint32]$env:SPECTER_PARENT_PID
        foreach ($p in (Get-CimInstance Win32_Process -Filter $filter)) {
            if ($p.CreationDate.ToUniversalTime() -ge $since) {
                & ($env:SystemRoot + '\System32\taskkill.exe') /F /T /PID $p.ProcessId
            }
        }
    "#;
    run_cleanup(
        child_command(&powershell.to_string_lossy())
            .env("SPECTER_START_MS", since.as_millis().to_string())
            .env("SPECTER_PARENT_PID", child.id().to_string())
            .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT]),
        Duration::from_millis(1850),
    );
}

#[cfg(any(unix, windows))]
fn run_cleanup(command: &mut Command, budget: Duration) {
    let Ok(mut helper) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let start = Instant::now();
    while start.elapsed() < budget {
        if let Ok(Some(_)) = helper.try_wait() {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = helper.kill();
    thread::spawn(move || helper.wait());
}

// A bounded channel lets us keep partial output and abandon a blocked reader
// without allowing it to accumulate data after the receiver is gone.
fn drain(mut pipe: impl Read + Send + 'static, tx: SyncSender<(usize, Vec<u8>)>, stream: usize) {
    thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send((stream, buffer[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
}

/// Run an external executable with explicit argv, env overrides, and a hard timeout.
pub fn run_command_with_timeout(
    exe: &Path,
    args: &[&str],
    cwd: &Path,
    env_overrides: &[(&str, &str)],
    timeout: Duration,
) -> std::io::Result<ExecOutput> {
    let (program, argv) = wrap_command_for_platform(exe, args, cfg!(windows));
    let mut cmd = child_command(&program);
    cmd.args(&argv)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env_overrides {
        cmd.env(k, v);
    }

    let launched = std::time::SystemTime::now();
    let mut child = cmd.spawn()?;
    let (tx, rx) = sync_channel(16);
    drain(child.stdout.take().expect("piped stdout"), tx.clone(), 0);
    drain(child.stderr.take().expect("piped stderr"), tx, 1);
    let mut output = [Vec::new(), Vec::new()];
    let mut pipes_open = true;
    let mut start = Instant::now();
    let mut budget = timeout;
    let mut timed_out = false;
    let mut status = None;
    loop {
        // On Unix keep the PID reserved until EOF or group termination.
        if status.is_none() && (!pipes_open || timed_out || cfg!(windows)) {
            status = child.try_wait()?;
        }
        if status.is_some() && !pipes_open {
            break;
        }
        let remaining = budget.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            if timed_out {
                if status.is_none() {
                    thread::spawn(move || child.wait());
                }
                break;
            }
            timed_out = true;
            terminate_child_tree(&mut child, launched);
            start = Instant::now();
            budget = Duration::from_millis(150);
            continue;
        }
        let tick = remaining.min(Duration::from_millis(10));
        if pipes_open {
            match rx.recv_timeout(tick) {
                Ok((stream, bytes)) => output[stream].extend(bytes),
                Err(RecvTimeoutError::Disconnected) => pipes_open = false,
                Err(RecvTimeoutError::Timeout) => {}
            }
        } else {
            thread::sleep(tick);
        }
    }
    let [stdout_bytes, stderr_bytes] = output;
    let exit_code = status.and_then(|s| s.code()).unwrap_or(-1);
    let success = !timed_out && status.map(|s| s.success()).unwrap_or(false);

    Ok(ExecOutput {
        exit_code,
        success,
        timed_out,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
    })
}

#[cfg(test)]
mod timeout_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_windows_cmd_and_ps1_shims() {
        let (prog, argv) =
            wrap_command_for_platform(Path::new(r"C:\npm\codex.cmd"), &["exec", "hi"], true);
        assert_eq!(prog, "cmd.exe");
        assert_eq!(argv, vec!["/C", r"C:\npm\codex.cmd", "exec", "hi"]);

        let (prog2, argv2) =
            wrap_command_for_platform(Path::new(r"C:\scripts\run.ps1"), &["-Flag"], true);
        assert_eq!(prog2, "powershell.exe");
        assert_eq!(
            argv2[0..4],
            ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]
        );

        let (prog3, argv3) =
            wrap_command_for_platform(Path::new("/usr/bin/codex"), &["exec"], false);
        assert_eq!(prog3, "/usr/bin/codex");
        assert_eq!(argv3, vec!["exec"]);
    }

    #[test]
    fn enforces_timeout_and_captures_output() {
        let cwd = std::env::temp_dir();
        if cfg!(windows) {
            let ok = run_command_with_timeout(
                Path::new("cmd.exe"),
                &["/C", "echo specter-ok"],
                &cwd,
                &[],
                Duration::from_secs(5),
            )
            .expect("echo runs");
            assert!(ok.success);
            assert!(!ok.timed_out);
            assert!(ok.stdout.contains("specter-ok"));

            let to = run_command_with_timeout(
                Path::new("powershell.exe"),
                &["-NoProfile", "-Command", "Start-Sleep -Seconds 5"],
                &cwd,
                &[],
                Duration::from_millis(250),
            )
            .expect("sleep runs");
            assert!(to.timed_out);
            assert!(!to.success);
        }
    }

    #[test]
    fn find_cli_resolves_opencode_cli_alias() {
        let dir = std::env::temp_dir().join(format!("specter-alias-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let bin_name = if cfg!(windows) {
            "opencode-cli.exe"
        } else {
            "opencode-cli"
        };
        let fake = dir.join(bin_name);
        std::fs::write(&fake, b"").expect("write fake bin");

        let found = find_cli_in_dirs("opencode", std::slice::from_ref(&dir));
        assert_eq!(found.as_deref(), Some(fake.as_path()));
        assert!(find_cli_in_dirs("nonexistent-specter-bin", std::slice::from_ref(&dir)).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_env_extra_bin_dirs_and_scans_jdk_root() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let parsed = parse_extra_bin_dirs(&format!("alpha{sep}{sep}beta"));
        assert_eq!(parsed, vec![PathBuf::from("alpha"), PathBuf::from("beta")]);
        assert!(parse_extra_bin_dirs("").is_empty());

        let root = std::env::temp_dir().join(format!("specter-jdk-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let jdk17 = root.join("jdk-17").join("bin");
        let jdk21 = root.join("jdk-21").join("bin");
        std::fs::create_dir_all(&jdk17).expect("create jdk17 bin");
        std::fs::create_dir_all(&jdk21).expect("create jdk21 bin");

        let scanned = scan_jdk_bin_dirs(&root);
        assert_eq!(scanned, vec![jdk21, jdk17]);
        assert!(scan_jdk_bin_dirs(&root.join("missing")).is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}
