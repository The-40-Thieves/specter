//! Agent Client Protocol (`ACP`) native JSON-RPC 2.0 stdio runner.
//! Supports `opencode acp`, Claude/Codex/Gemini ACP adapters, and any custom
//! binary speaking newline-delimited JSON-RPC (`initialize` -> `session/new` -> `session/prompt`).

use serde_json::{Value, json};
use specter_core::exec::{child_command, find_cli, wrap_command_for_platform};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AcpRunConfig {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub prompt: String,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct AcpRunOutput {
    pub success: bool,
    pub timed_out: bool,
    pub stop_reason: String,
    pub text_output: String,
    pub events_count: usize,
    pub stderr_excerpt: String,
}

/// Build the canonical ACP `initialize`, `session/new`, and `session/prompt` frames.
#[must_use]
pub fn build_acp_request_frames(cwd: &str, prompt: &str) -> Vec<Value> {
    vec![
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": 1, "clientCapabilities": {} }
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": { "cwd": cwd, "mcpServers": [] }
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "session/prompt",
            "params": { "sessionId": "__SESSION_ID__", "prompt": [{ "type": "text", "text": prompt }] }
        }),
    ]
}

/// Extract streamed text chunk from an ACP `session/update` JSON-RPC notification.
#[must_use]
pub fn extract_acp_update_text(msg: &Value) -> Option<String> {
    if msg.get("method").and_then(Value::as_str) != Some("session/update") {
        return None;
    }
    msg.pointer("/params/update/content/text")
        .or_else(|| msg.pointer("/params/content/text"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Execute a governed prompt through an ACP-compliant agent subprocess over stdio JSON-RPC.
#[tracing::instrument(level = "debug", skip_all)]
pub fn run_acp_session(cfg: &AcpRunConfig) -> Result<AcpRunOutput, String> {
    let exe = find_cli(&cfg.command)
        .ok_or_else(|| format!("ACP command '{}' not found on host", cfg.command))?;
    let arg_refs: Vec<&str> = cfg.args.iter().map(String::as_str).collect();
    let (prog, argv) = wrap_command_for_platform(&exe, &arg_refs, cfg!(windows));

    let mut child = child_command(&prog)
        .args(&argv)
        .current_dir(&cfg.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn ACP agent '{prog}': {e}"))?;

    let mut stdin = child.stdin.take().ok_or("failed to open ACP stdin")?;
    let stdout = child.stdout.take().ok_or("failed to open ACP stdout")?;
    let stderr = child.stderr.take();

    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let frames = build_acp_request_frames(&cfg.cwd.to_string_lossy(), &cfg.prompt);
    let send_frame = |w: &mut std::process::ChildStdin, val: &Value| -> Result<(), String> {
        let line = format!("{val}\n");
        w.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())
    };

    let start = Instant::now();
    let mut events_count = 0usize;
    let mut text_output = String::new();
    let mut stop_reason = String::new();
    let mut timed_out = false;
    let mut phase = 0u8;

    send_frame(&mut stdin, &frames[0])?;

    while start.elapsed() < cfg.timeout {
        let rem = cfg
            .timeout
            .saturating_sub(start.elapsed())
            .min(Duration::from_millis(250));
        match rx.recv_timeout(rem) {
            Ok(line) => {
                let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
                    continue;
                };
                events_count += 1;
                if let Some(chunk) = extract_acp_update_text(&msg) {
                    text_output.push_str(&chunk);
                }
                let id = msg.get("id").and_then(Value::as_u64);
                if id == Some(1) && phase == 0 {
                    phase = 1;
                    if send_frame(&mut stdin, &frames[1]).is_err() {
                        break;
                    }
                } else if id == Some(2) && phase == 1 {
                    phase = 2;
                    let sid = msg
                        .pointer("/result/sessionId")
                        .and_then(Value::as_str)
                        .unwrap_or("default");
                    let mut prompt_req = frames[2].clone();
                    if let Some(p) = prompt_req.get_mut("params").and_then(Value::as_object_mut) {
                        p.insert("sessionId".into(), json!(sid));
                    }
                    if send_frame(&mut stdin, &prompt_req).is_err() {
                        break;
                    }
                } else if id == Some(3) {
                    stop_reason = msg
                        .pointer("/result/stopReason")
                        .and_then(Value::as_str)
                        .unwrap_or("end_turn")
                        .to_string();
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if stop_reason.is_empty() && start.elapsed() >= cfg.timeout {
        timed_out = true;
        stop_reason = "timeout".into();
    }

    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    let stderr_excerpt = err_handle
        .join()
        .unwrap_or_default()
        .chars()
        .take(600)
        .collect();
    let success = !timed_out && !stop_reason.is_empty() && stop_reason != "error";

    Ok(AcpRunOutput {
        success,
        timed_out,
        stop_reason,
        text_output: text_output.chars().take(1200).collect(),
        events_count,
        stderr_excerpt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_acp_frames_and_extracts_stream_text() {
        let frames = build_acp_request_frames("/repo", "Fix bug");
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0]["method"], "initialize");
        assert_eq!(frames[1]["method"], "session/new");
        assert_eq!(frames[2]["method"], "session/prompt");

        let notif = json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "update": { "content": { "type": "text", "text": "Patch applied." } } }
        });
        assert_eq!(
            extract_acp_update_text(&notif).as_deref(),
            Some("Patch applied.")
        );
        assert!(extract_acp_update_text(&json!({ "id": 1, "result": {} })).is_none());
    }
}
