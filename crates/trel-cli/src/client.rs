//! Session client: `trel run` builds and spawns the app's headless session binary, and every
//! other session command talks JSON-over-local-socket to it with a per-session token.
//!
//! Unix builds use Unix domain sockets (macOS / Linux). Windows builds use a loopback-only
//! TCP listener (`127.0.0.1:<port>`): the server publishes its chosen endpoint in a temporary
//! discovery file, and the CLI client only connects to validated loopback addresses.

use crate::project;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(not(unix))]
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;

const RPC_TIMEOUT_SECS: u64 = 30;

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
        // Fallback for platforms without /dev/urandom (e.g. Windows): mix OS-seeded
        // RandomState keys with time and pid so preview/session tokens stay unpredictable.
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id() as u128;
        let mut out = Vec::with_capacity(bytes + 16);
        let mut counter = 0u64;
        while out.len() < bytes {
            let state = RandomState::new();
            let mut hasher = state.build_hasher();
            hasher.write_u64(counter);
            hasher.write_u128(now);
            hasher.write_u128(pid);
            out.extend_from_slice(&hasher.finish().to_le_bytes());
            counter = counter.wrapping_add(1);
        }
        out.truncate(bytes);
        buf = out;
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn descriptor_path(project: &Path) -> PathBuf {
    project.join(".trel").join("session.json")
}

struct Descriptor {
    pid: Option<u32>,
    socket: String,
    #[cfg_attr(unix, allow(dead_code))]
    socket_file: Option<PathBuf>,
    token: String,
}

fn read_descriptor(project: &Path) -> Result<Descriptor, String> {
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
    let pid = value
        .get("pid")
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok());
    let socket_file = value
        .get("socket_file")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);
    Ok(Descriptor {
        pid,
        socket,
        socket_file,
        token,
    })
}

#[cfg(unix)]
fn cleanup_socket(path: &Path) {
    use std::os::unix::fs::FileTypeExt;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_socket() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Removes transport discovery artifacts left by a stopped or crashed session.
#[cfg(unix)]
fn cleanup_transport(descriptor: &Descriptor) {
    cleanup_socket(Path::new(&descriptor.socket));
}

#[cfg(not(unix))]
fn cleanup_transport(descriptor: &Descriptor) {
    if let Some(path) = &descriptor.socket_file {
        let _ = fs::remove_file(path);
    }
}

#[cfg(unix)]
fn configure_timeouts(stream: &UnixStream) {
    let timeout = Some(Duration::from_secs(RPC_TIMEOUT_SECS));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
}

#[cfg(not(unix))]
fn configure_timeouts(stream: &TcpStream) {
    let timeout = Some(Duration::from_secs(RPC_TIMEOUT_SECS));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
}

/// Validates that a descriptor endpoint is a numeric loopback TCP address with a real port.
/// Hostnames are rejected so the client can never be redirected off the local machine.
#[cfg_attr(unix, allow(dead_code))]
fn parse_loopback_endpoint(endpoint: &str) -> Result<SocketAddr, String> {
    let trimmed = endpoint.trim();
    let addr: SocketAddr = trimmed
        .parse()
        .map_err(|_| format!("invalid loopback TCP endpoint `{trimmed}`"))?;
    if !addr.ip().is_loopback() {
        return Err(format!(
            "session endpoint `{trimmed}` is not a loopback address"
        ));
    }
    if addr.port() == 0 {
        return Err(format!("session endpoint `{trimmed}` has no port"));
    }
    Ok(addr)
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn pid_alive(pid: u32) -> bool {
    let filter = format!("PID eq {pid}");
    let Ok(output) = Command::new("tasklist")
        .args(["/FI", &filter, "/FO", "CSV", "/NH"])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let pid = pid.to_string();
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        line.split(',')
            .nth(1)
            .map(|field| field.trim().trim_matches('"') == pid)
            .unwrap_or(false)
    })
}

#[cfg(unix)]
fn terminate_pid(pid: u32) -> bool {
    if pid <= 1 || pid == std::process::id() || !pid_alive(pid) {
        return false;
    }
    let _ = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status();
    for _ in 0..20 {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = Command::new("kill")
        .arg("-KILL")
        .arg(pid.to_string())
        .status();
    true
}

#[cfg(not(unix))]
fn terminate_pid(pid: u32) -> bool {
    if pid <= 1 || pid == std::process::id() || !pid_alive(pid) {
        return false;
    }
    let pid_arg = pid.to_string();
    let _ = Command::new("taskkill")
        .args(["/PID", &pid_arg, "/T", "/F"])
        .output();
    for _ in 0..20 {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    !pid_alive(pid)
}

pub enum RpcError {
    Transport(String),
    Structured(Value),
}

#[cfg(unix)]
pub fn rpc(project: &Path, method: &str, params: Value) -> Result<Value, RpcError> {
    let descriptor = read_descriptor(project).map_err(RpcError::Transport)?;
    let mut stream = UnixStream::connect(&descriptor.socket).map_err(|e| {
        RpcError::Transport(format!(
            "cannot connect to session at {}: {e}; is it still running? Re-run `trel run --headless --detach`",
            descriptor.socket
        ))
    })?;
    configure_timeouts(&stream);
    let request = json!({ "id": 1, "token": descriptor.token, "method": method, "params": params });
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
            response.get("error").cloned().unwrap_or_else(
                || json!({ "code": "protocol/error", "message": "unknown session error" }),
            ),
        ))
    }
}

#[cfg(not(unix))]
pub fn rpc(project: &Path, method: &str, params: Value) -> Result<Value, RpcError> {
    let descriptor = read_descriptor(project).map_err(RpcError::Transport)?;
    let endpoint = parse_loopback_endpoint(&descriptor.socket).map_err(RpcError::Transport)?;
    let mut stream = TcpStream::connect(endpoint).map_err(|e| {
        RpcError::Transport(format!(
            "cannot connect to session at {}: {e}; is it still running? Re-run `trel run --headless --detach`",
            descriptor.socket
        ))
    })?;
    configure_timeouts(&stream);
    let request = json!({ "id": 1, "token": descriptor.token, "method": method, "params": params });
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
            response.get("error").cloned().unwrap_or_else(
                || json!({ "code": "protocol/error", "message": "unknown session error" }),
            ),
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

#[cfg(unix)]
fn shutdown_raw(socket: &str, token: &str) {
    if let Ok(mut stream) = UnixStream::connect(socket) {
        configure_timeouts(&stream);
        let request = json!({ "id": 1, "token": token, "method": "shutdown", "params": {} });
        let _ = writeln!(stream, "{request}");
        let _ = stream.flush();
        let mut line = String::new();
        let _ = BufReader::new(stream).read_line(&mut line);
    }
}

#[cfg(not(unix))]
fn shutdown_raw(endpoint: &str, token: &str) {
    let Ok(addr) = parse_loopback_endpoint(endpoint) else {
        return;
    };
    if let Ok(mut stream) = TcpStream::connect(addr) {
        configure_timeouts(&stream);
        let request = json!({ "id": 1, "token": token, "method": "shutdown", "params": {} });
        let _ = writeln!(stream, "{request}");
        let _ = stream.flush();
        let mut line = String::new();
        let _ = BufReader::new(stream).read_line(&mut line);
    }
}

fn build_session_binary(project: &Path, bin: &str) -> Result<PathBuf, String> {
    let output = Command::new("cargo")
        .arg("build")
        .arg("--bin")
        .arg(bin)
        .arg("--message-format=json-render-diagnostics")
        .current_dir(project)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("failed to run `cargo build --bin {bin}`: {e}"))?;
    if !output.status.success() {
        return Err(format!("`cargo build --bin {bin}` failed"));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut executable: Option<PathBuf> = None;
    for line in stdout.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(|r| r.as_str()) != Some("compiler-artifact") {
            continue;
        }
        if let Some(path) = value.get("executable").and_then(|e| e.as_str()) {
            executable = Some(PathBuf::from(path));
        }
    }
    executable
        .ok_or_else(|| format!("`cargo build --bin {bin}` did not report an executable artifact"))
}

#[cfg(unix)]
pub fn cmd_run(
    project: &Path,
    headless: bool,
    detach: bool,
    seed: u64,
    timeout_secs: u64,
    profile: &str,
    pretty: bool,
) -> i32 {
    if !headless || !detach {
        eprintln!(
            "error: the MVP supports `trel run --headless --detach [--seed N] [--profile standard|light]` only"
        );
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
        eprintln!(
            "error: set `[app] session = \"<bin name>\"` in app.toml or add a [package] to Cargo.toml"
        );
        return 1;
    }
    if let Ok(existing) = read_descriptor(project) {
        if UnixStream::connect(&existing.socket).is_ok() {
            eprintln!(
                "error: a session is already running at {}; run `trel stop` first",
                existing.socket
            );
            return 1;
        }
        // The previous session crashed or was killed: remove its stale descriptor and socket.
        cleanup_transport(&existing);
        let _ = fs::remove_file(descriptor_path(project));
    }
    let trel_dir = project.join(".trel");
    if let Err(e) = fs::create_dir_all(&trel_dir) {
        eprintln!("error: cannot create {}: {e}", trel_dir.display());
        return 1;
    }
    let log_path = trel_dir.join("session.log");
    let executable = match build_session_binary(project, &bin) {
        Ok(path) => path,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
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
    let mut child = match Command::new(&executable)
        .arg("--session")
        .arg("--socket")
        .arg(&socket_str)
        .arg("--token")
        .arg(&token)
        .arg("--seed")
        .arg(seed.to_string())
        .arg("--profile")
        .arg(profile)
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(err_file))
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            eprintln!(
                "error: failed to spawn session binary {}: {e}",
                executable.display()
            );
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
            cleanup_socket(&socket_path);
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
            let _ = child.wait();
            cleanup_socket(&socket_path);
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
        "profile": profile,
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
        file.write_all(
            serde_json::to_string_pretty(&descriptor)
                .unwrap_or_default()
                .as_bytes(),
        )?;
        file.write_all(b"\n")?;
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&desc_path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    })();
    if let Err(e) = write_result {
        shutdown_raw(&socket_str, &token);
        let _ = child.kill();
        cleanup_socket(&socket_path);
        eprintln!("error: cannot write {}: {e}", desc_path.display());
        return 1;
    }
    emit(
        &json!({
            "ok": true,
            "pid": descriptor["pid"],
            "socket": socket_str,
            "seed": seed,
            "profile": profile,
            "descriptor": desc_path.to_string_lossy(),
        }),
        pretty,
    );
    0
}

#[cfg(not(unix))]
fn endpoint_connectable(endpoint: &str) -> bool {
    match parse_loopback_endpoint(endpoint) {
        Ok(addr) => TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok(),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn read_published_endpoint(path: &Path) -> Option<SocketAddr> {
    let text = fs::read_to_string(path).ok()?;
    parse_loopback_endpoint(&text).ok()
}

#[cfg(not(unix))]
pub fn cmd_run(
    project: &Path,
    headless: bool,
    detach: bool,
    seed: u64,
    timeout_secs: u64,
    profile: &str,
    pretty: bool,
) -> i32 {
    if !headless || !detach {
        eprintln!(
            "error: the MVP supports `trel run --headless --detach [--seed N] [--profile standard|light]` only"
        );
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
        eprintln!(
            "error: set `[app] session = \"<bin name>\"` in app.toml or add a [package] to Cargo.toml"
        );
        return 1;
    }
    if let Ok(existing) = read_descriptor(project) {
        if endpoint_connectable(&existing.socket) {
            eprintln!(
                "error: a session is already running at {}; run `trel stop` first",
                existing.socket
            );
            return 1;
        }
        // The previous session crashed or was killed: remove its stale descriptor and endpoint file.
        cleanup_transport(&existing);
        let _ = fs::remove_file(descriptor_path(project));
    }
    let trel_dir = project.join(".trel");
    if let Err(e) = fs::create_dir_all(&trel_dir) {
        eprintln!("error: cannot create {}: {e}", trel_dir.display());
        return 1;
    }
    let log_path = trel_dir.join("session.log");
    let executable = match build_session_binary(project, &bin) {
        Ok(path) => path,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    let unique = random_hex(6);
    let endpoint_path = std::env::temp_dir().join(format!("trel-{unique}.addr"));
    let endpoint_arg = endpoint_path.to_string_lossy().to_string();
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
    let mut child = match Command::new(&executable)
        .arg("--session")
        .arg("--socket")
        .arg(&endpoint_arg)
        .arg("--token")
        .arg(&token)
        .arg("--seed")
        .arg(seed.to_string())
        .arg("--profile")
        .arg(profile)
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(err_file))
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            eprintln!(
                "error: failed to spawn session binary {}: {e}",
                executable.display()
            );
            return 1;
        }
    };

    let start = Instant::now();
    let deadline = Duration::from_secs(timeout_secs.max(1));
    let endpoint = loop {
        if let Some(addr) = read_published_endpoint(&endpoint_path) {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
                break addr;
            }
        }
        if let Ok(Some(status)) = child.try_wait() {
            let _ = fs::remove_file(&endpoint_path);
            let log = fs::read_to_string(&log_path).unwrap_or_default();
            eprintln!(
                "error: session process exited before opening its loopback endpoint ({status}). Log ({}):\n{}",
                log_path.display(),
                tail(&log, 3000)
            );
            return 1;
        }
        if start.elapsed() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&endpoint_path);
            eprintln!(
                "error: timed out after {timeout_secs}s waiting for loopback endpoint from {}; see {}",
                endpoint_arg,
                log_path.display()
            );
            return 1;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let endpoint = endpoint.to_string();

    let descriptor = json!({
        "pid": child.id(),
        "socket": endpoint,
        "socket_file": endpoint_arg,
        "token": token,
        "seed": seed,
        "bin": bin,
        "profile": profile,
    });
    let desc_path = descriptor_path(project);
    let write_result = fs::write(
        &desc_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&descriptor).unwrap_or_default()
        ),
    );
    if let Err(e) = write_result {
        shutdown_raw(&endpoint, &token);
        let _ = child.kill();
        let _ = fs::remove_file(&endpoint_path);
        eprintln!("error: cannot write {}: {e}", desc_path.display());
        return 1;
    }
    emit(
        &json!({
            "ok": true,
            "pid": descriptor["pid"],
            "socket": endpoint,
            "seed": seed,
            "profile": profile,
            "descriptor": desc_path.to_string_lossy(),
        }),
        pretty,
    );
    0
}

#[cfg(unix)]
pub fn cmd_stop(project: &Path, pretty: bool) -> i32 {
    let descriptor = match read_descriptor(project) {
        Ok(descriptor) => descriptor,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    match rpc(project, "shutdown", json!({})) {
        Ok(_) => {
            let _ = fs::remove_file(descriptor_path(project));
            cleanup_transport(&descriptor);
            emit(&json!({ "ok": true, "stopped": true }), pretty);
            0
        }
        Err(RpcError::Transport(message)) => {
            let killed = descriptor.pid.map(terminate_pid).unwrap_or(false);
            let _ = fs::remove_file(descriptor_path(project));
            cleanup_transport(&descriptor);
            if killed {
                emit(
                    &json!({
                        "ok": true,
                        "stopped": true,
                        "forced": true,
                        "pid": descriptor.pid,
                    }),
                    pretty,
                );
                0
            } else {
                eprintln!("error: {message}");
                1
            }
        }
        Err(RpcError::Structured(error)) => {
            emit_error(&error, pretty);
            1
        }
    }
}

#[cfg(not(unix))]
pub fn cmd_stop(project: &Path, pretty: bool) -> i32 {
    let descriptor = match read_descriptor(project) {
        Ok(descriptor) => descriptor,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    match rpc(project, "shutdown", json!({})) {
        Ok(_) => {
            let _ = fs::remove_file(descriptor_path(project));
            cleanup_transport(&descriptor);
            emit(&json!({ "ok": true, "stopped": true }), pretty);
            0
        }
        Err(RpcError::Transport(message)) => {
            let killed = descriptor.pid.map(terminate_pid).unwrap_or(false);
            let _ = fs::remove_file(descriptor_path(project));
            cleanup_transport(&descriptor);
            if killed {
                emit(
                    &json!({
                        "ok": true,
                        "stopped": true,
                        "forced": true,
                        "pid": descriptor.pid,
                    }),
                    pretty,
                );
                0
            } else {
                eprintln!("error: {message}");
                1
            }
        }
        Err(RpcError::Structured(error)) => {
            emit_error(&error, pretty);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cleanup_transport, parse_loopback_endpoint, read_descriptor, terminate_pid, Descriptor,
    };
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        // Keep the directory name short: Unix domain socket paths are limited
        // to SUN_LEN (104 bytes on macOS) and the test socket lives inside it.
        let dir =
            std::env::temp_dir().join(format!("trel-{tag}-{:x}-{nanos:x}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loopback_endpoint_validation_accepts_only_numeric_loopback_addresses() {
        let ok = parse_loopback_endpoint("127.0.0.1:43117").unwrap();
        assert!(ok.ip().is_loopback());
        assert_eq!(ok.port(), 43117);
        assert!(parse_loopback_endpoint("127.0.0.2:1").is_ok());
        assert!(parse_loopback_endpoint("[::1]:43117").is_ok());
        assert!(parse_loopback_endpoint(" 127.0.0.1:43117\n").is_ok());

        for bad in [
            "",
            "localhost:43117",
            "127.0.0.1",
            "127.0.0.1:0",
            "0.0.0.0:43117",
            "[::]:43117",
            "192.168.1.2:43117",
            "10.0.0.1:43117",
            "evil.example:43117",
            "tcp://127.0.0.1:43117",
            "127.0.0.1:43117:extra",
        ] {
            assert!(
                parse_loopback_endpoint(bad).is_err(),
                "endpoint `{bad}` must be rejected"
            );
        }
    }

    #[test]
    fn descriptor_roundtrip_keeps_endpoint_and_socket_file_fields() {
        let dir = temp_dir("descriptor");
        fs::create_dir_all(dir.join(".trel")).unwrap();
        let endpoint_file = dir.join("endpoint.addr");
        let descriptor = serde_json::json!({
            "pid": 4242,
            "socket": "127.0.0.1:45678",
            "socket_file": endpoint_file.to_string_lossy(),
            "token": "secret",
            "seed": 7,
            "bin": "demo",
        });
        fs::write(
            dir.join(".trel").join("session.json"),
            format!("{descriptor}\n"),
        )
        .unwrap();
        let descriptor = read_descriptor(&dir).unwrap();
        assert_eq!(descriptor.pid, Some(4242));
        assert_eq!(descriptor.socket, "127.0.0.1:45678");
        assert_eq!(descriptor.token, "secret");
        assert_eq!(
            descriptor.socket_file.as_deref(),
            Some(endpoint_file.as_path())
        );

        // Legacy descriptors without `socket_file` still parse.
        fs::write(
            dir.join(".trel").join("session.json"),
            "{\"pid\": 1, \"socket\": \"/tmp/x.sock\", \"token\": \"t\"}\n",
        )
        .unwrap();
        let legacy = read_descriptor(&dir).unwrap();
        assert!(legacy.socket_file.is_none());
        assert_eq!(legacy.socket, "/tmp/x.sock");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_transport_removes_stale_transport_artifacts() {
        let dir = temp_dir("cleanup");
        let endpoint_file = dir.join("endpoint.addr");
        fs::write(&endpoint_file, "127.0.0.1:45678\n").unwrap();
        #[cfg(unix)]
        {
            let socket_path = dir.join("session.sock");
            let _listener = std::os::unix::net::UnixListener::bind(&socket_path).unwrap();
            let descriptor = Descriptor {
                pid: None,
                socket: socket_path.to_string_lossy().to_string(),
                socket_file: None,
                token: "secret".to_string(),
            };
            cleanup_transport(&descriptor);
            assert!(!socket_path.exists());
            // Regular files are never deleted as if they were sockets.
            let non_socket = Descriptor {
                pid: None,
                socket: endpoint_file.to_string_lossy().to_string(),
                socket_file: None,
                token: "secret".to_string(),
            };
            cleanup_transport(&non_socket);
            assert!(endpoint_file.exists());
        }
        #[cfg(not(unix))]
        {
            let descriptor = Descriptor {
                pid: None,
                socket: "127.0.0.1:45678".to_string(),
                socket_file: Some(endpoint_file.clone()),
                token: "secret".to_string(),
            };
            cleanup_transport(&descriptor);
            assert!(!endpoint_file.exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn terminate_pid_refuses_invalid_and_self_pids() {
        assert!(!terminate_pid(0));
        assert!(!terminate_pid(1));
        assert!(!terminate_pid(std::process::id()));
    }
}
