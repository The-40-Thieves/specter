//! Windows-safe CLI path discovery and bounded-timeout subprocess runner.
//!
//! Uses explicit argv lists (never shell string interpolation), wraps Windows
//! `.cmd`/`.bat` shims via `cmd.exe /C` and `.ps1` scripts via `powershell.exe`,
//! drains stdout/stderr on background threads to avoid pipe buffer deadlocks,
//! and enforces a hard timeout with `child.kill()`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

    let mut child = cmd.spawn()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stdout_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stderr_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait()? {
            Some(s) => break Some(s),
            None if start.elapsed() >= timeout => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            None => thread::sleep(Duration::from_millis(25)),
        }
    };

    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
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
