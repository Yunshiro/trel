//! Session client: `trel run` spawns the app's headless session binary, and every other
//! session command talks JSON-over-Unix-socket to it with a per-session token.

use crate::project;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn emit(value: &Value, pretty: bool) {
    project::emit(value, pretty);
}

pub fn emit_error(error: &Value, pretty: bool) {
    emit(&json!({ "ok": false, "error": error }), pretty);
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    let ok = fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok();
    if !ok {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id() as u128;
        let mut state = now ^ (pid << 64) ^ 0x9E37_79B9_7F4A_7C15u128;
        for slot in buf.iter_mut() {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *slot = (state >> 33) as u8;
        }
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn descriptor_path(project: &Path) -> PathBuf {
    project.join(".trel").join("session.json")
}

fn read_descriptor(project: &Path) -> Result<(String, String), String> {
    let path = descriptor_path(project);
    let text = fs::read_to_string(&path).map_err(|_| {
        format!(
            "no running session (missing {}); start one with `trel run --headless --detach --seed 7`",
            path.display()
        )
    })?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|e| format!("invalid session descriptor {}: {e}", path.display()))?;
    let socket = value
        .get("socket")
        .and_then(|v| v.as_str())
        .ok_or("session descriptor has no socket")?
        .to_string();
    let token = value
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or("session descriptor has no token")?
        .to_string();
    Ok((socket, token))
}

pub enum RpcError {
    Transport(String),
    Structured(Value),
}

pub fn rpc(project: &Path, method: &str, params: Value) -> Result<Value, RpcError> {
    let (socket, token) = read_descriptor(project).map_err(RpcError::Transport)?;
    let mut stream = UnixStream::connect(&socket).map_err(|e| {
        RpcError::Transport(format!(
            "cannot connect to session at {socket}: {e}; is it still running? Re-run `trel run --headless --detach`"
        ))
    })?;
    let request = json!({ "id": 1, "token": token, "method": method, "params": params });
    writeln!(stream, "{request}")
        .map_err(|e| RpcError::Transport(format!("failed to send request: {e}")))?;
    let _ = stream.flush();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| RpcError::Transport(format!("failed to read response: {e}")))?;
    let response: Value = serde_json::from_str(&line)
        .map_err(|e| RpcError::Transport(format!("invalid response from session: {e}")))?;
    if response.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(RpcError::Structured(
            response.get("error").cloned().unwrap_or_else(|| {
                json!({ "code": "protocol/error", "message": "unknown session error" })
            }),
        ))
    }
}

fn tail(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        text.to_string()
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}

fn shutdown_raw(socket: &str, token: &str) {
    if let Ok(mut stream) = UnixStream::connect(socket) {
        let request = json!({ "id": 1, "token": token, "method": "shutdown", "params": {} });
        let _ = writeln!(stream, "{request}");
        let _ = stream.flush();
        let mut line = String::new();
        let _ = BufReader::new(stream).read_line(&mut line);
    }
}

pub fn cmd_run(
    project: &Path,
    headless: bool,
    detach: bool,
    seed: u64,
    timeout_secs: u64,
    pretty: bool,
) -> i32 {
    if !headless || !detach {
        eprintln!("error: the MVP supports `trel run --headless --detach [--seed N]` only");
        return 2;
    }
    let spec = match trel_spec::load(&project.join("app.toml")) {
        Ok(spec) => spec,
        Err(diags) => return project::report_diagnostics(&diags, false, pretty),
    };
    let bin = spec
        .app
        .session
        .clone()
        .or_else(|| project::package_name(project))
        .unwrap_or_default();
    if bin.is_empty() {
        eprintln!("error: set `[app] session = \"<bin name>\"` in app.toml or add a [package] to Cargo.toml");
        return 1;
    }
    if let Ok((socket, _)) = read_descriptor(project) {
        if UnixStream::connect(&socket).is_ok() {
            eprintln!("error: a session is already running at {socket}; run `trel stop` first");
            return 1;
        }
    }
    let trel_dir = project.join(".trel");
    if let Err(e) = fs::create_dir_all(&trel_dir) {
        eprintln!("error: cannot create {}: {e}", trel_dir.display());
        return 1;
    }
    let log_path = trel_dir.join("session.log");
    let unique = random_hex(6);
    let socket_path = std::env::temp_dir().join(format!("trel-{unique}.sock"));
    let socket_str = socket_path.to_string_lossy().to_string();
    let token = random_hex(24);
    let log_file = match fs::File::create(&log_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: cannot create {}: {e}", log_path.display());
            return 1;
        }
    };
    let err_file = match log_file.try_clone() {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let mut child = match Command::new("cargo")
        .arg("run")
        .arg("--quiet")
        .arg("--bin")
        .arg(&bin)
        .arg("--")
        .arg("--session")
        .arg("--socket")
        .arg(&socket_str)
        .arg("--token")
        .arg(&token)
        .arg("--seed")
        .arg(seed.to_string())
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(err_file))
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            eprintln!("error: failed to spawn `cargo run`: {e}");
            return 1;
        }
    };

    let start = Instant::now();
    let deadline = Duration::from_secs(timeout_secs.max(1));
    loop {
        if UnixStream::connect(&socket_str).is_ok() {
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            let log = fs::read_to_string(&log_path).unwrap_or_default();
            eprintln!(
                "error: session process exited before opening its socket ({status}). Log ({}):\n{}",
                log_path.display(),
                tail(&log, 3000)
            );
            return 1;
        }
        if start.elapsed() > deadline {
            let _ = child.kill();
            eprintln!(
                "error: timed out after {timeout_secs}s waiting for {socket_str}; see {}",
                log_path.display()
            );
            return 1;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let descriptor = json!({
        "pid": child.id(),
        "socket": socket_str,
        "token": token,
        "seed": seed,
        "bin": bin,
    });
    let desc_path = descriptor_path(project);
    let write_result = (|| -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&desc_path)?;
        file.write_all(serde_json::to_string_pretty(&descriptor).unwrap_or_default().as_bytes())?;
        file.write_all(b"\n")?;
        Ok(())
    })();
    if let Err(e) = write_result {
        shutdown_raw(&socket_str, &token);
        eprintln!("error: cannot write {}: {e}", desc_path.display());
        return 1;
    }
    emit(
        &json!({
            "ok": true,
            "pid": descriptor["pid"],
            "socket": socket_str,
            "seed": seed,
            "descriptor": desc_path.to_string_lossy(),
        }),
        pretty,
    );
    0
}

pub fn cmd_stop(project: &Path, pretty: bool) -> i32 {
    match rpc(project, "shutdown", json!({})) {
        Ok(_) => {
            let _ = fs::remove_file(descriptor_path(project));
            emit(&json!({ "ok": true, "stopped": true }), pretty);
            0
        }
        Err(RpcError::Transport(message)) => {
            let _ = fs::remove_file(descriptor_path(project));
            eprintln!("error: {message}");
            1
        }
        Err(RpcError::Structured(error)) => {
            emit_error(&error, pretty);
            1
        }
    }
}
