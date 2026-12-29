//! Optional backend probing and subprocess helpers for Linux desktop tools.
//!
//! This crate uses no external dependencies. Where the Linux desktop offers a
//! small command-line bridge (`wmctrl`/`xprop`, `notify-send`, `secret-tool`)
//! the implementation spawns the tool directly with an argument array and
//! never goes through a shell. Every invocation is bounded by
//! [`DEFAULT_TIMEOUT_MS`]; missing tools, failed exits and timeouts map to
//! structured [`crate::PlatformError`] values instead of panicking.
//!
//! [`BackendStatus`] is a portable snapshot returned by each module's
//! `backend_status` helper so hosts can decide whether to enable a feature
//! before calling it.

#[cfg(target_os = "linux")]
use crate::error::PlatformError;
#[cfg(target_os = "linux")]
use std::io::Read;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};
#[cfg(target_os = "linux")]
use std::thread::JoinHandle;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

/// Snapshot of an optional desktop backend's static availability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendStatus {
    /// Whether the backend is expected to work in this environment based on
    /// cheap static checks (tool on `PATH`, display environment, etc.). A
    /// `true` value does not guarantee a running desktop daemon.
    pub available: bool,
    /// Short backend or tool name (for example `notify-send` or `none`).
    pub backend: &'static str,
    /// Human-readable explanation of the status or deferred boundary.
    pub detail: &'static str,
}

/// Default timeout for optional desktop tool invocations in milliseconds.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const DEFAULT_TIMEOUT_MS: u64 = 5_000;

#[cfg(target_os = "linux")]
const MAX_DETAIL_CHARS: usize = 240;

/// Returns `true` when a non-empty X11 `DISPLAY` environment variable is set.
#[cfg(target_os = "linux")]
pub(crate) fn display_available() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty())
}

/// Returns `true` when `tool` names an executable file on `PATH`.
#[cfg(target_os = "linux")]
pub(crate) fn tool_available(tool: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .any(|dir| {
            let candidate = dir.join(tool);
            std::fs::metadata(candidate)
                .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        })
}

/// Captured result of running an optional desktop tool.
#[cfg(target_os = "linux")]
#[derive(Debug)]
pub(crate) struct ToolOutput {
    pub(crate) success: bool,
    pub(crate) code: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

#[cfg(target_os = "linux")]
impl ToolOutput {
    /// Returns a single-line, control-character-free summary of the tool's
    /// stderr (or stdout when stderr is empty), truncated to a bounded length.
    pub(crate) fn detail(&self) -> String {
        let source = if self.stderr.is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let text = String::from_utf8_lossy(source);
        let cleaned: String = text
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        let trimmed = cleaned.trim();
        let mut detail: String = trimmed.chars().take(MAX_DETAIL_CHARS).collect();
        if trimmed.chars().count() > MAX_DETAIL_CHARS {
            detail.push_str("...");
        }
        if detail.is_empty() {
            "no diagnostic output".to_string()
        } else {
            detail
        }
    }

    /// Returns the tool name plus a short status description.
    pub(crate) fn failure_message(&self, tool: &str) -> String {
        let status = match self.code {
            Some(code) => format!("exited with status {code}"),
            None => "terminated by signal".to_string(),
        };
        format!("`{tool}` {status}: {}", self.detail())
    }

    /// Builds an [`ErrorKind::Unavailable`] error for a failed tool exit.
    pub(crate) fn unavailable(&self, operation: &'static str, tool: &str) -> PlatformError {
        PlatformError::unavailable(operation, self.failure_message(tool))
    }
}

#[cfg(target_os = "linux")]
fn spawn_error(operation: &'static str, tool: &str, error: std::io::Error) -> PlatformError {
    match error.kind() {
        std::io::ErrorKind::NotFound => {
            PlatformError::unavailable(operation, format!("`{tool}` was not found on PATH"))
        }
        std::io::ErrorKind::PermissionDenied => {
            PlatformError::unavailable(operation, format!("`{tool}` is not executable"))
        }
        _ => PlatformError::from_io(operation, &error),
    }
}

#[cfg(target_os = "linux")]
fn spawn_reader<R: Read + Send + 'static>(mut reader: R) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = reader.read_to_end(&mut buffer);
        buffer
    })
}

#[cfg(target_os = "linux")]
fn join_workers(
    writer: Option<JoinHandle<()>>,
    stdout: Option<JoinHandle<Vec<u8>>>,
    stderr: Option<JoinHandle<Vec<u8>>>,
) -> (Vec<u8>, Vec<u8>) {
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let stdout = stdout
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    (stdout, stderr)
}

/// Runs `tool` with `args` (never through a shell), optionally writing
/// `stdin` to its standard input, and waits up to `timeout_ms`.
///
/// Spawn failures map to [`PlatformError`] (`Unavailable` for a missing or
/// non-executable tool, `OsError` for other POSIX failures). A timeout kills
/// the child and returns `Unavailable`. A non-zero exit status is returned in
/// [`ToolOutput`] so callers can map it (for example secret lookup treats
/// status 1 as `NotFound`).
#[cfg(target_os = "linux")]
pub(crate) fn run_tool(
    operation: &'static str,
    tool: &'static str,
    args: &[String],
    stdin: Option<&[u8]>,
    timeout_ms: u64,
) -> Result<ToolOutput, PlatformError> {
    use std::io::Write;

    let mut command = Command::new(tool);
    command
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| spawn_error(operation, tool, error))?;

    let writer = match (stdin, child.stdin.take()) {
        (Some(bytes), Some(mut pipe)) => {
            let owned = bytes.to_vec();
            Some(std::thread::spawn(move || {
                let _ = pipe.write_all(&owned);
            }))
        }
        _ => None,
    };
    let stdout_reader = child.stdout.take().map(spawn_reader);
    let stderr_reader = child.stderr.take().map(spawn_reader);

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = join_workers(writer, stdout_reader, stderr_reader);
                    return Err(PlatformError::unavailable(
                        operation,
                        format!("`{tool}` timed out after {timeout_ms} ms"),
                    ));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = join_workers(writer, stdout_reader, stderr_reader);
                return Err(PlatformError::from_io(operation, &error));
            }
        }
    };
    let (stdout, stderr) = join_workers(writer, stdout_reader, stderr_reader);
    Ok(ToolOutput {
        success: status.success(),
        code: status.code(),
        stdout,
        stderr,
    })
}
