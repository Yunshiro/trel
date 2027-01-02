//! `trel-proto`: line-delimited JSON session protocol over a local transport.
//!
//! Unix builds use a user-only Unix domain socket. Windows (and other non-Unix builds) use a
//! loopback-only TCP listener (`127.0.0.1:0`) whose chosen address is published in the
//! `--socket` endpoint discovery file. Every request must carry the per-session token.

use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Write};
use trel_core::{
    Action, DragPayload, DragPhase, HostEvent, TextCompositionEvent, UserError, WindowEvent,
};
use trel_runtime::{App, AppInit, NodeCheck, Session, SessionConfig, SignalEvent, TreeQuery};

/// Arguments accepted by a generated session binary
/// (`--session --socket X --token Y --seed N [--profile standard|light]`).
/// On Unix `socket` is the Unix domain socket path; on non-Unix it is the path where the server
/// publishes its loopback TCP endpoint (`127.0.0.1:<port>`).
#[derive(Clone, Debug)]
pub struct SessionArgs {
    pub socket: String,
    pub token: String,
    pub seed: u64,
    pub config: SessionConfig,
}

impl SessionArgs {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Self, String> {
        let mut socket = None;
        let mut token = None;
        let mut seed = 7u64;
        let mut config = SessionConfig::default();
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--session" => {}
                "--socket" => socket = iter.next(),
                "--token" => token = iter.next(),
                "--seed" => {
                    let raw = iter.next().ok_or("--seed needs a value")?;
                    seed = raw.parse().map_err(|_| format!("invalid --seed `{raw}`"))?;
                }
                "--profile" => {
                    let raw = iter.next().ok_or("--profile needs a value")?;
                    config = parse_profile(&raw)?;
                }
                "--light" => config = SessionConfig::lightweight(),
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        Ok(Self {
            socket: socket.ok_or("missing --socket")?,
            token: token.ok_or("missing --token")?,
            seed,
            config,
        })
    }

    pub fn parse_or_exit() -> Self {
        match Self::parse(std::env::args().skip(1)) {
            Ok(args) => args,
            Err(error) => {
                eprintln!("trel session argument error: {error}");
                std::process::exit(2);
            }
        }
    }
}

fn parse_profile(raw: &str) -> Result<SessionConfig, String> {
    match raw {
        "standard" => Ok(SessionConfig::default()),
        "light" => Ok(SessionConfig::lightweight()),
        other => Err(format!(
            "unknown profile `{other}` (expected `standard` or `light`)"
        )),
    }
}

pub fn serve_session<A: AppInit>(args: SessionArgs) {
    let session = if let Some(config) = A::store_config() {
        let project_dir = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let store = match trel_store_sqlite::open_store(&config, &project_dir) {
            Ok(store) => store,
            Err(error) => {
                eprintln!(
                    "trel session: cannot open {} store: {error}",
                    config.backend.as_str()
                );
                std::process::exit(1);
            }
        };
        match Session::launch_with_store(args.seed, args.config, store, |cx| A::init(cx)) {
            Ok(session) => session,
            Err(error) => {
                eprintln!("trel session: cannot initialize store-backed state: {error}");
                std::process::exit(1);
            }
        }
    } else {
        Session::launch_with_config(args.seed, args.config, |cx| A::init(cx))
    };
    serve(session, &args.socket, &args.token);
}

/// Serves a session until a `shutdown` request arrives. Blocks the current thread.
pub fn serve<A: App>(session: Session<A>, socket: &str, token: &str) {
    #[cfg(unix)]
    {
        serve_unix(session, socket, token);
    }
    #[cfg(not(unix))]
    {
        serve_loopback_tcp(session, socket, token);
    }
}

enum DispatchOut {
    Reply(Value),
    Shutdown(Value),
}

const MAX_REQUEST_BYTES: usize = 1024 * 1024;
/// Largest checkpoint accepted by chunked restore (`restore_begin` total bytes).
pub const MAX_CHECKPOINT_BYTES: usize = 64 * 1024 * 1024;
/// Largest text chunk accepted by one `restore_chunk` call. Even with JSON escaping a
/// valid request line stays well below the 1 MiB line limit.
pub const MAX_RESTORE_CHUNK_BYTES: usize = 128 * 1024;
/// A partial chunked restore is discarded after this much inactivity.
pub const RESTORE_UPLOAD_IDLE_MS: u64 = 60_000;
const IDLE_TIMEOUT_SECS: u64 = 30;

/// Reads one newline-terminated line without ever buffering more than `limit` bytes.
/// Returns `Ok(None)` at EOF, or an `InvalidData` error when a line exceeds `limit`.
fn read_line_bounded<R: BufRead>(reader: &mut R, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    loop {
        let (found, chunk_len) = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                return if out.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(out))
                };
            }
            match available.iter().position(|&b| b == b'\n') {
                Some(pos) => {
                    if out.len() + pos + 1 > limit {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "request line exceeds size limit",
                        ));
                    }
                    out.extend_from_slice(&available[..=pos]);
                    (true, pos + 1)
                }
                None => {
                    let len = available.len();
                    if out.len() + len > limit {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "request line exceeds size limit",
                        ));
                    }
                    out.extend_from_slice(available);
                    (false, len)
                }
            }
        };
        reader.consume(chunk_len);
        if found {
            return Ok(Some(out));
        }
    }
}

#[derive(Debug)]
struct StagedRestore {
    id: String,
    total_bytes: usize,
    data: String,
    updated_at_ms: u64,
}

/// Single-slot, bounded staging area for chunked checkpoint uploads. All protocol
/// connections for a session share one staging instance on the session thread.
#[derive(Debug, Default)]
struct RestoreStaging {
    next_id: u64,
    upload: Option<StagedRestore>,
}

fn restore_upload_not_found() -> UserError {
    UserError::new(
        "protocol/upload-not-found",
        "unknown, expired or already completed restore upload",
    )
}

impl RestoreStaging {
    fn new() -> Self {
        Self::default()
    }

    fn expire(&mut self, now_ms: u64) {
        if let Some(upload) = &self.upload {
            if now_ms.saturating_sub(upload.updated_at_ms) >= RESTORE_UPLOAD_IDLE_MS {
                self.upload = None;
            }
        }
    }

    fn begin(&mut self, now_ms: u64, total_bytes: usize) -> Result<String, UserError> {
        self.expire(now_ms);
        if total_bytes > MAX_CHECKPOINT_BYTES {
            return Err(UserError::new(
                "protocol/request-too-large",
                format!("checkpoint exceeds the {MAX_CHECKPOINT_BYTES} byte restore limit"),
            )
            .with_details(json!({
                "limit": MAX_CHECKPOINT_BYTES,
                "actual": total_bytes,
            })));
        }
        self.next_id += 1;
        let id = format!("restore-{}", self.next_id);
        // Replacing any in-progress upload bounds staging to one buffer and cleans up
        // interrupted uploads as soon as a new one starts.
        self.upload = Some(StagedRestore {
            id: id.clone(),
            total_bytes,
            data: String::new(),
            updated_at_ms: now_ms,
        });
        Ok(id)
    }

    fn append(&mut self, now_ms: u64, id: &str, data: &str) -> Result<usize, UserError> {
        self.expire(now_ms);
        if data.len() > MAX_RESTORE_CHUNK_BYTES {
            return Err(UserError::new(
                "protocol/request-too-large",
                format!("restore chunk exceeds the {MAX_RESTORE_CHUNK_BYTES} byte limit"),
            )
            .with_details(json!({
                "limit": MAX_RESTORE_CHUNK_BYTES,
                "actual": data.len(),
            })));
        }
        let declared_total = {
            let Some(upload) = self.upload.as_mut().filter(|upload| upload.id == id) else {
                return Err(restore_upload_not_found());
            };
            let overflow = upload
                .data
                .len()
                .checked_add(data.len())
                .map(|len| len > upload.total_bytes)
                .unwrap_or(true);
            if !overflow {
                upload.data.push_str(data);
                upload.updated_at_ms = now_ms;
                return Ok(upload.data.len());
            }
            upload.total_bytes
        };
        self.upload = None;
        Err(UserError::new(
            "protocol/request-too-large",
            "restore upload exceeds its declared total_bytes",
        )
        .with_details(json!({
            "limit": MAX_CHECKPOINT_BYTES,
            "total_bytes": declared_total,
        })))
    }

    /// Removes and returns a completed upload; fails if it is incomplete or unknown.
    fn take_for_commit(&mut self, now_ms: u64, id: &str) -> Result<String, UserError> {
        self.expire(now_ms);
        match self.upload.as_ref() {
            Some(upload) if upload.id == id => {}
            _ => return Err(restore_upload_not_found()),
        }
        let upload = self.upload.take().expect("checked upload");
        if upload.data.len() != upload.total_bytes {
            return Err(UserError::new(
                "checkpoint/invalid",
                format!(
                    "restore upload has {} bytes but declared {} total_bytes",
                    upload.data.len(),
                    upload.total_bytes
                ),
            ));
        }
        Ok(upload.data)
    }

    fn abort(&mut self, now_ms: u64, id: &str) -> Result<(), UserError> {
        self.expire(now_ms);
        match self.upload.as_ref() {
            Some(upload) if upload.id == id => {
                self.upload = None;
                Ok(())
            }
            _ => Err(restore_upload_not_found()),
        }
    }
}

/// Per-session protocol state for non-blocking hosts (for example a native window loop).
/// Owns the session token, restore staging area and restart-independent upload clock and
/// exposes serialized line handling so a host can interleave protocol requests with its own
/// rendering or window-control work.
pub struct ProtocolContext {
    token: String,
    staging: RestoreStaging,
    start: std::time::Instant,
}

impl ProtocolContext {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            staging: RestoreStaging::new(),
            start: std::time::Instant::now(),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Handles one request line, returning the serialized JSON response and whether the
    /// session should shut down. `extension` runs after parsing and token authentication but
    /// before built-in dispatch; returning `Some(Ok(value))` or `Some(Err(error))` handles the
    /// method inside the host and returning `None` falls through to the standard dispatch.
    pub fn handle_line<A: App, F>(
        &mut self,
        session: &mut Session<A>,
        line: &str,
        extension: F,
    ) -> (String, bool)
    where
        F: FnMut(&str, &Value) -> Option<Result<Value, UserError>>,
    {
        let now_ms = self.start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let (response, should_shutdown) = handle_line_inner(
            session,
            &self.token,
            line,
            &mut self.staging,
            now_ms,
            extension,
        );
        let text = serde_json::to_string(&response).unwrap_or_else(|_| {
            "{\"ok\":false,\"error\":{\"code\":\"internal\",\"message\":\"failed to serialize response\"}}"
                .into()
        });
        (text, should_shutdown)
    }
}

struct SessionJob {
    line: String,
    reply: std::sync::mpsc::Sender<(String, bool)>,
    /// Main thread waits on this after sending the reply (used for the shutdown path).
    ack: std::sync::mpsc::Receiver<()>,
}

/// Handles one client connection on its own thread. Requests are serialized through the
/// session channel because `Session<A>` stays on the main thread; a slow or idle connection
/// therefore never blocks other clients.
#[cfg(unix)]
fn handle_connection(
    mut stream: std::os::unix::net::UnixStream,
    job_tx: std::sync::mpsc::Sender<SessionJob>,
) {
    use std::sync::mpsc;
    use std::time::Duration;

    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_stream);
    loop {
        match read_line_bounded(&mut reader, MAX_REQUEST_BYTES) {
            Ok(Some(bytes)) => {
                let line = String::from_utf8_lossy(&bytes).to_string();
                if line.trim().is_empty() {
                    continue;
                }
                let (reply_tx, reply_rx) = mpsc::channel();
                let (ack_tx, ack_rx) = mpsc::channel();
                if job_tx
                    .send(SessionJob {
                        line,
                        reply: reply_tx,
                        ack: ack_rx,
                    })
                    .is_err()
                {
                    break;
                }
                let Ok((text, should_shutdown)) =
                    reply_rx.recv_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
                else {
                    break;
                };
                let written = writeln!(stream, "{text}")
                    .and_then(|_| stream.flush())
                    .is_ok();
                let _ = ack_tx.send(());
                if !written || should_shutdown {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) {
                    break;
                }
                let response = error_response(
                    Value::Null,
                    UserError::new(
                        "protocol/request-too-large",
                        format!("request line rejected: {error}"),
                    ),
                );
                let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                    "{\"ok\":false,\"error\":{\"code\":\"protocol/request-too-large\",\"message\":\"request line rejected\"}}"
                        .into()
                });
                let _ = writeln!(stream, "{text}").and_then(|_| stream.flush());
                break;
            }
        }
    }
}

#[cfg(unix)]
fn serve_unix<A: App>(mut session: Session<A>, socket_path: &str, token: &str) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    let _ = std::fs::remove_file(socket_path);
    let listener = match UnixListener::bind(socket_path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("trel-proto: cannot bind {socket_path}: {error}");
            std::process::exit(1);
        }
    };
    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600));
    if let Err(error) = listener.set_nonblocking(true) {
        eprintln!("trel-proto: cannot configure listener: {error}");
        std::process::exit(1);
    }

    let (job_tx, job_rx) = mpsc::channel::<SessionJob>();
    let stop = Arc::new(AtomicBool::new(false));
    let accept_stop = Arc::clone(&stop);
    let accept_handle = std::thread::spawn(move || {
        while !accept_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                    let job_tx = job_tx.clone();
                    std::thread::spawn(move || handle_connection(stream, job_tx));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    let mut staging = RestoreStaging::new();
    let clock_start = std::time::Instant::now();
    let elapsed_ms = || clock_start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    loop {
        let job = match job_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Drop expired partial uploads even while the session is idle.
                staging.expire(elapsed_ms());
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let (response, should_shutdown) =
            handle_line_with_staging(&mut session, token, &job.line, &mut staging, elapsed_ms());
        let text = serde_json::to_string(&response).unwrap_or_else(|_| {
            "{\"ok\":false,\"error\":{\"code\":\"internal\",\"message\":\"failed to serialize response\"}}"
                .into()
        });
        let _ = job.reply.send((text, should_shutdown));
        if should_shutdown {
            // Wait for the worker to flush the shutdown reply before returning/exiting.
            let _ = job.ack.recv_timeout(Duration::from_secs(5));
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = accept_handle.join();
    let _ = std::fs::remove_file(socket_path);
}

/// Handles one loopback TCP connection on its own thread, mirroring the Unix worker:
/// requests are serialized through the session channel, bounded by the 1 MiB line limit and
/// the 30 s read/write idle timeouts.
#[cfg(not(unix))]
fn handle_tcp_connection(
    mut stream: std::net::TcpStream,
    job_tx: std::sync::mpsc::Sender<SessionJob>,
) {
    use std::sync::mpsc;
    use std::time::Duration;

    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_stream);
    loop {
        match read_line_bounded(&mut reader, MAX_REQUEST_BYTES) {
            Ok(Some(bytes)) => {
                let line = String::from_utf8_lossy(&bytes).to_string();
                if line.trim().is_empty() {
                    continue;
                }
                let (reply_tx, reply_rx) = mpsc::channel();
                let (ack_tx, ack_rx) = mpsc::channel();
                if job_tx
                    .send(SessionJob {
                        line,
                        reply: reply_tx,
                        ack: ack_rx,
                    })
                    .is_err()
                {
                    break;
                }
                let Ok((text, should_shutdown)) =
                    reply_rx.recv_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
                else {
                    break;
                };
                let written = writeln!(stream, "{text}")
                    .and_then(|_| stream.flush())
                    .is_ok();
                let _ = ack_tx.send(());
                if !written || should_shutdown {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) {
                    break;
                }
                let response = error_response(
                    Value::Null,
                    UserError::new(
                        "protocol/request-too-large",
                        format!("request line rejected: {error}"),
                    ),
                );
                let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                    "{\"ok\":false,\"error\":{\"code\":\"protocol/request-too-large\",\"message\":\"request line rejected\"}}"
                        .into()
                });
                let _ = writeln!(stream, "{text}").and_then(|_| stream.flush());
                break;
            }
        }
    }
}

/// Publishes the loopback endpoint chosen by the OS into the `--socket` discovery file.
#[cfg(not(unix))]
fn publish_loopback_endpoint(path: &str, endpoint: &str) -> std::io::Result<()> {
    std::fs::write(path, format!("{endpoint}\n"))
}

/// Non-Unix session server: binds an IPv4 loopback listener on an ephemeral port, publishes
/// the endpoint to the discovery file, then serves the same line-delimited JSON protocol.
#[cfg(not(unix))]
fn serve_loopback_tcp<A: App>(mut session: Session<A>, endpoint_file: &str, token: &str) {
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("trel-proto: cannot bind loopback TCP listener: {error}");
            std::process::exit(1);
        }
    };
    let endpoint = match listener.local_addr() {
        Ok(addr) if addr.ip().is_loopback() && addr.port() != 0 => {
            format!("127.0.0.1:{}", addr.port())
        }
        Ok(addr) => {
            eprintln!("trel-proto: loopback listener returned non-loopback address {addr}");
            std::process::exit(1);
        }
        Err(error) => {
            eprintln!("trel-proto: cannot read loopback listener address: {error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = publish_loopback_endpoint(endpoint_file, &endpoint) {
        eprintln!("trel-proto: cannot publish endpoint {endpoint_file}: {error}");
        std::process::exit(1);
    }
    if let Err(error) = listener.set_nonblocking(true) {
        let _ = std::fs::remove_file(endpoint_file);
        eprintln!("trel-proto: cannot configure listener: {error}");
        std::process::exit(1);
    }

    let (job_tx, job_rx) = mpsc::channel::<SessionJob>();
    let stop = Arc::new(AtomicBool::new(false));
    let accept_stop = Arc::clone(&stop);
    let accept_handle = std::thread::spawn(move || {
        while !accept_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                    let job_tx = job_tx.clone();
                    std::thread::spawn(move || handle_tcp_connection(stream, job_tx));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    let mut staging = RestoreStaging::new();
    let clock_start = std::time::Instant::now();
    let elapsed_ms = || clock_start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    loop {
        let job = match job_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Drop expired partial uploads even while the session is idle.
                staging.expire(elapsed_ms());
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let (response, should_shutdown) =
            handle_line_with_staging(&mut session, token, &job.line, &mut staging, elapsed_ms());
        let text = serde_json::to_string(&response).unwrap_or_else(|_| {
            "{\"ok\":false,\"error\":{\"code\":\"internal\",\"message\":\"failed to serialize response\"}}"
                .into()
        });
        let _ = job.reply.send((text, should_shutdown));
        if should_shutdown {
            // Wait for the worker to flush the shutdown reply before returning/exiting.
            let _ = job.ack.recv_timeout(Duration::from_secs(5));
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = accept_handle.join();
    let _ = std::fs::remove_file(endpoint_file);
}

/// Reusable local line-protocol transport server. Each accepted connection is handled on its
/// own thread while requests are serialized through a single worker that owns `handler`.
pub struct LineServer {
    socket_path: String,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    accept_handle: Option<std::thread::JoinHandle<()>>,
    worker_handle: Option<std::thread::JoinHandle<()>>,
}

impl LineServer {
    /// Binds synchronously so bind/setup errors are returned to the caller, then serves
    /// newline-delimited request lines until `handler` returns `shutdown = true` or
    /// [`LineServer::shutdown`] is called.
    #[cfg(unix)]
    pub fn spawn<F>(socket_path: &str, handler: F) -> Result<Self, String>
    where
        F: FnMut(&str) -> (String, bool) + Send + 'static,
    {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};
        use std::time::Duration;

        let _ = std::fs::remove_file(socket_path);
        let listener = UnixListener::bind(socket_path)
            .map_err(|error| format!("cannot bind {socket_path}: {error}"))?;
        if let Err(error) =
            std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))
        {
            let _ = std::fs::remove_file(socket_path);
            return Err(format!("cannot set permissions on {socket_path}: {error}"));
        }
        if let Err(error) = listener.set_nonblocking(true) {
            let _ = std::fs::remove_file(socket_path);
            return Err(format!("cannot configure listener: {error}"));
        }

        let (job_tx, job_rx) = mpsc::channel::<SessionJob>();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker_handle = std::thread::spawn(move || {
            let mut handler = handler;
            loop {
                if worker_stop.load(Ordering::Relaxed) {
                    break;
                }
                let job = match job_rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let (response, should_shutdown) = handler(&job.line);
                let _ = job.reply.send((response, should_shutdown));
                if should_shutdown {
                    let _ = job.ack.recv_timeout(Duration::from_secs(5));
                    worker_stop.store(true, Ordering::Relaxed);
                    break;
                }
            }
        });
        let accept_stop = Arc::clone(&stop);
        let cleanup_path = socket_path.to_string();
        let accept_handle = std::thread::spawn(move || {
            while !accept_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ =
                            stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                        let _ =
                            stream.set_write_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                        let job_tx = job_tx.clone();
                        std::thread::spawn(move || {
                            let Ok(read_stream) = stream.try_clone() else {
                                return;
                            };
                            handle_line_connection(BufReader::new(read_stream), stream, job_tx);
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
            let _ = std::fs::remove_file(&cleanup_path);
        });
        Ok(Self {
            socket_path: socket_path.to_string(),
            stop,
            accept_handle: Some(accept_handle),
            worker_handle: Some(worker_handle),
        })
    }

    #[cfg(not(unix))]
    pub fn spawn<F>(socket_path: &str, handler: F) -> Result<Self, String>
    where
        F: FnMut(&str) -> (String, bool) + Send + 'static,
    {
        use std::net::{Ipv4Addr, TcpListener};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};
        use std::time::Duration;

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|error| format!("cannot bind loopback TCP listener: {error}"))?;
        let endpoint = match listener.local_addr() {
            Ok(addr) if addr.ip().is_loopback() && addr.port() != 0 => {
                format!("127.0.0.1:{}", addr.port())
            }
            Ok(addr) => {
                return Err(format!(
                    "loopback listener returned non-loopback address {addr}"
                ));
            }
            Err(error) => {
                return Err(format!("cannot read loopback listener address: {error}"));
            }
        };
        if let Err(error) = publish_loopback_endpoint(socket_path, &endpoint) {
            return Err(format!("cannot publish endpoint {socket_path}: {error}"));
        }
        if let Err(error) = listener.set_nonblocking(true) {
            let _ = std::fs::remove_file(socket_path);
            return Err(format!("cannot configure listener: {error}"));
        }

        let (job_tx, job_rx) = mpsc::channel::<SessionJob>();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker_handle = std::thread::spawn(move || {
            let mut handler = handler;
            loop {
                if worker_stop.load(Ordering::Relaxed) {
                    break;
                }
                let job = match job_rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let (response, should_shutdown) = handler(&job.line);
                let _ = job.reply.send((response, should_shutdown));
                if should_shutdown {
                    let _ = job.ack.recv_timeout(Duration::from_secs(5));
                    worker_stop.store(true, Ordering::Relaxed);
                    break;
                }
            }
        });
        let accept_stop = Arc::clone(&stop);
        let cleanup_path = socket_path.to_string();
        let accept_handle = std::thread::spawn(move || {
            while !accept_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ =
                            stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                        let _ =
                            stream.set_write_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                        let job_tx = job_tx.clone();
                        std::thread::spawn(move || {
                            let Ok(read_stream) = stream.try_clone() else {
                                return;
                            };
                            handle_line_connection(BufReader::new(read_stream), stream, job_tx);
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
            let _ = std::fs::remove_file(&cleanup_path);
        });
        Ok(Self {
            socket_path: socket_path.to_string(),
            stop,
            accept_handle: Some(accept_handle),
            worker_handle: Some(worker_handle),
        })
    }

    pub fn socket_path(&self) -> &str {
        &self.socket_path
    }

    /// Stops accepting, joins the background threads and removes the socket/endpoint file.
    /// Safe to call multiple times; called automatically by `Drop`.
    pub fn shutdown(&mut self) {
        use std::sync::atomic::Ordering;
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.accept_handle.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

impl Drop for LineServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_line_connection<R: BufRead, W: Write>(
    mut reader: R,
    mut stream: W,
    job_tx: std::sync::mpsc::Sender<SessionJob>,
) {
    use std::sync::mpsc;
    use std::time::Duration;

    loop {
        match read_line_bounded(&mut reader, MAX_REQUEST_BYTES) {
            Ok(Some(bytes)) => {
                let line = String::from_utf8_lossy(&bytes).to_string();
                if line.trim().is_empty() {
                    continue;
                }
                let (reply_tx, reply_rx) = mpsc::channel();
                let (ack_tx, ack_rx) = mpsc::channel();
                if job_tx
                    .send(SessionJob {
                        line,
                        reply: reply_tx,
                        ack: ack_rx,
                    })
                    .is_err()
                {
                    break;
                }
                let Ok((text, should_shutdown)) =
                    reply_rx.recv_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
                else {
                    break;
                };
                let written = writeln!(stream, "{text}")
                    .and_then(|_| stream.flush())
                    .is_ok();
                let _ = ack_tx.send(());
                if !written || should_shutdown {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) {
                    break;
                }
                let response = error_response(
                    Value::Null,
                    UserError::new(
                        "protocol/request-too-large",
                        format!("request line rejected: {error}"),
                    ),
                );
                let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                    "{\"ok\":false,\"error\":{\"code\":\"protocol/request-too-large\",\"message\":\"request line rejected\"}}"
                        .into()
                });
                let _ = writeln!(stream, "{text}").and_then(|_| stream.flush());
                break;
            }
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn error_response(id: Value, error: UserError) -> Value {
    json!({ "id": id, "ok": false, "error": error })
}

#[cfg(test)]
fn handle_line<A: App>(session: &mut Session<A>, token: &str, line: &str) -> (Value, bool) {
    let mut staging = RestoreStaging::new();
    handle_line_with_staging(session, token, line, &mut staging, 0)
}

fn handle_line_with_staging<A: App>(
    session: &mut Session<A>,
    token: &str,
    line: &str,
    staging: &mut RestoreStaging,
    now_ms: u64,
) -> (Value, bool) {
    handle_line_inner(session, token, line, staging, now_ms, |_, _| None)
}

fn handle_line_inner<A: App, E>(
    session: &mut Session<A>,
    token: &str,
    line: &str,
    staging: &mut RestoreStaging,
    now_ms: u64,
    mut extension: E,
) -> (Value, bool)
where
    E: FnMut(&str, &Value) -> Option<Result<Value, UserError>>,
{
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return (
                error_response(
                    Value::Null,
                    UserError::new("protocol/bad-request", format!("invalid JSON: {error}")),
                ),
                false,
            )
        }
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let provided = request.get("token").and_then(|v| v.as_str()).unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), token.as_bytes()) {
        return (
            error_response(
                id,
                UserError::new("protocol/unauthorized", "invalid or missing session token"),
            ),
            false,
        );
    }
    staging.expire(now_ms);
    let method = request.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    if let Some(result) = extension(method, &params) {
        return match result {
            Ok(result) => {
                let mut map = Map::new();
                map.insert("id".into(), id);
                map.insert("ok".into(), Value::Bool(true));
                map.insert("result".into(), result);
                (Value::Object(map), false)
            }
            Err(error) => (error_response(id, error), false),
        };
    }
    match dispatch(session, method, &params, staging, now_ms) {
        Ok(DispatchOut::Reply(result)) => {
            let mut map = Map::new();
            map.insert("id".into(), id);
            map.insert("ok".into(), Value::Bool(true));
            map.insert("result".into(), result);
            (Value::Object(map), false)
        }
        Ok(DispatchOut::Shutdown(result)) => {
            let mut map = Map::new();
            map.insert("id".into(), id);
            map.insert("ok".into(), Value::Bool(true));
            map.insert("result".into(), result);
            map.insert("shutdown".into(), Value::Bool(true));
            (Value::Object(map), true)
        }
        Err(error) => (error_response(id, error), false),
    }
}

fn str_param<'a>(params: &'a Value, key: &str) -> Result<&'a str, UserError> {
    params
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| UserError::invalid_input(format!("missing `{key}`")).with_field(key))
}

fn opt_usize(params: &Value, key: &str) -> Option<usize> {
    params.get(key).and_then(|v| v.as_u64()).map(|n| n as usize)
}

fn dispatch<A: App>(
    session: &mut Session<A>,
    method: &str,
    params: &Value,
    staging: &mut RestoreStaging,
    now_ms: u64,
) -> Result<DispatchOut, UserError> {
    match method {
        "describe" => Ok(DispatchOut::Reply(
            session.describe(opt_usize(params, "budget")),
        )),
        "tree" => {
            let query = TreeQuery {
                role: params
                    .get("role")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                label: params
                    .get("label")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                depth: opt_usize(params, "depth"),
                budget: opt_usize(params, "budget"),
                cursor: params
                    .get("cursor")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<usize>().ok())
                    .or_else(|| opt_usize(params, "cursor")),
            };
            Ok(DispatchOut::Reply(session.query_tree(&query)?))
        }
        "act" => {
            let node = str_param(params, "node")?;
            let action_str = str_param(params, "action")?;
            let action = Action::parse(action_str).ok_or_else(|| {
                UserError::invalid_input(format!("unknown action `{action_str}`"))
                    .with_field("action")
            })?;
            let arg = params.get("arg").and_then(|v| v.as_str());
            let report = session.act(node, action, arg)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "drag" => {
            let phase_str = str_param(params, "phase")?;
            let phase = DragPhase::parse(phase_str).ok_or_else(|| {
                UserError::invalid_input(format!(
                    "unknown drag phase `{phase_str}` (expected start, over, drop or cancel)"
                ))
                .with_field("phase")
            })?;
            let raw_payload = match params.get("payload") {
                Some(Value::Object(_)) => params["payload"].clone(),
                _ => {
                    // Accept flat params (`phase` plus DragPayload fields) as well as the
                    // canonical nested `payload` object. In flat form `payload` is the
                    // DragPayload string field, not the nested object container.
                    let mut flat = params.clone();
                    if let Some(object) = flat.as_object_mut() {
                        object.remove("phase");
                    }
                    flat
                }
            };
            let payload: DragPayload = serde_json::from_value(raw_payload).map_err(|error| {
                UserError::invalid_input(format!("invalid drag payload: {error}"))
                    .with_field("payload")
            })?;
            let report = session.act_drag(phase, payload)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "window_event" => {
            let raw = params
                .get("window")
                .cloned()
                .unwrap_or_else(|| params.clone());
            let window: WindowEvent = serde_json::from_value(raw).map_err(|error| {
                UserError::invalid_input(format!("invalid window event: {error}"))
                    .with_field("window")
            })?;
            let report = session.window_event(window)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "text_composition" => {
            let raw = params
                .get("composition")
                .cloned()
                .unwrap_or_else(|| params.clone());
            let composition: TextCompositionEvent =
                serde_json::from_value(raw).map_err(|error| {
                    UserError::invalid_input(format!("invalid text composition event: {error}"))
                        .with_field("composition")
                })?;
            let report = session.text_composition(composition)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "host_event" => {
            let raw = match params.get("event") {
                Some(Value::String(_)) => params.clone(),
                Some(Value::Object(_)) => params["event"].clone(),
                _ => params
                    .get("payload")
                    .cloned()
                    .unwrap_or_else(|| params.clone()),
            };
            let event: HostEvent = serde_json::from_value(raw).map_err(|error| {
                UserError::invalid_input(format!("invalid host event: {error}")).with_field("event")
            })?;
            let report = session.host_event(event)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "invoke" => {
            let intent = str_param(params, "intent")?;
            let input = params.get("input").cloned().unwrap_or_else(|| json!({}));
            let confirmed = params
                .get("confirmed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let report = session.invoke_confirmed(intent, input, confirmed)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "observe" => {
            let since = params.get("since").and_then(|v| v.as_u64());
            Ok(DispatchOut::Reply(session.observe(since)?))
        }
        "expect" => {
            let kind = params
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("state");
            match kind {
                "state" => {
                    let query = str_param(params, "query")?;
                    session.expect_state(query)?;
                    Ok(DispatchOut::Reply(json!({ "passed": true })))
                }
                "node" => {
                    let node = str_param(params, "node")?;
                    let checks: NodeCheck = serde_json::from_value(
                        params.get("checks").cloned().unwrap_or_else(|| json!({})),
                    )
                    .map_err(|e| UserError::invalid_input(format!("invalid node checks: {e}")))?;
                    session.expect_node(node, &checks)?;
                    Ok(DispatchOut::Reply(json!({ "passed": true })))
                }
                other => Err(UserError::invalid_input(format!(
                    "unknown expect kind `{other}`"
                ))),
            }
        }
        "trace" => {
            let last = opt_usize(params, "last");
            Ok(DispatchOut::Reply(
                json!({ "entries": session.trace(last) }),
            ))
        }
        "snapshot" => Ok(DispatchOut::Reply(session.tree_json())),
        "wait" => {
            let report = session.wait()?;
            Ok(DispatchOut::Reply(
                serde_json::to_value(report).unwrap_or(Value::Null),
            ))
        }
        "undo" => {
            let report = session.undo()?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "redo" => {
            let report = session.redo()?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "signal" => {
            let name = str_param(params, "name")?;
            let payload = params.get("payload").cloned().unwrap_or_else(|| json!({}));
            let report = session.signal(name, payload)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "signal_batch" => {
            let raw_events = params
                .get("events")
                .cloned()
                .ok_or_else(|| UserError::invalid_input("missing `events`").with_field("events"))?;
            let events: Vec<SignalEvent> = serde_json::from_value(raw_events).map_err(|error| {
                UserError::invalid_input(format!("invalid signal batch events: {error}"))
                    .with_field("events")
            })?;
            let report = session.signal_batch(events)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "checkpoint" => {
            let history = params
                .get("history")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let checkpoint = if history {
                session.export_checkpoint()
            } else {
                session.export_checkpoint_compact()
            };
            let value = serde_json::to_value(checkpoint).map_err(|error| {
                UserError::new(
                    "checkpoint/io",
                    format!("cannot serialize checkpoint: {error}"),
                )
            })?;
            Ok(DispatchOut::Reply(value))
        }
        "restore" => {
            let value = params.get("checkpoint").cloned().ok_or_else(|| {
                UserError::invalid_input("missing `checkpoint`").with_field("checkpoint")
            })?;
            let checkpoint: trel_runtime::SessionCheckpoint = serde_json::from_value(value)
                .map_err(|error| {
                    UserError::new("checkpoint/invalid", format!("invalid checkpoint: {error}"))
                })?;
            session.restore_checkpoint(checkpoint)?;
            Ok(DispatchOut::Reply(json!({
                "ok": true,
                "rev": session.rev(),
                "state_hash": session.state_hash(),
            })))
        }
        "restore_begin" => {
            let total_bytes = params
                .get("total_bytes")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    UserError::invalid_input("missing `total_bytes`").with_field("total_bytes")
                })?;
            let total_bytes = usize::try_from(total_bytes).unwrap_or(usize::MAX);
            let upload_id = staging.begin(now_ms, total_bytes)?;
            Ok(DispatchOut::Reply(json!({
                "upload_id": upload_id,
                "max_bytes": MAX_CHECKPOINT_BYTES,
                "max_chunk_bytes": MAX_RESTORE_CHUNK_BYTES,
                "idle_timeout_ms": RESTORE_UPLOAD_IDLE_MS,
            })))
        }
        "restore_chunk" => {
            let upload_id = str_param(params, "upload_id")?;
            let data = str_param(params, "data")?;
            let received_bytes = staging.append(now_ms, upload_id, data)?;
            Ok(DispatchOut::Reply(json!({
                "upload_id": upload_id,
                "received_bytes": received_bytes,
            })))
        }
        "restore_commit" => {
            let upload_id = str_param(params, "upload_id")?;
            let text = staging.take_for_commit(now_ms, upload_id)?;
            let checkpoint: trel_runtime::SessionCheckpoint =
                serde_json::from_str(&text).map_err(|error| {
                    UserError::new("checkpoint/invalid", format!("invalid checkpoint: {error}"))
                })?;
            session.restore_checkpoint(checkpoint)?;
            Ok(DispatchOut::Reply(json!({
                "ok": true,
                "rev": session.rev(),
                "state_hash": session.state_hash(),
            })))
        }
        "restore_abort" => {
            let upload_id = str_param(params, "upload_id")?;
            staging.abort(now_ms, upload_id)?;
            Ok(DispatchOut::Reply(json!({
                "aborted": true,
                "upload_id": upload_id,
            })))
        }
        "shutdown" => Ok(DispatchOut::Shutdown(json!({ "bye": true }))),
        "locate" | "ui_move" | "ui_click" | "ui_type" | "ui_scroll" | "ui_theme"
        | "record_start" | "record_stop" | "capture" => Err(UserError::new(
            "protocol/unsupported",
            format!("method `{method}` requires a native window control session"),
        )),
        other => Err(UserError::new(
            "protocol/unknown-method",
            format!("unknown method `{other}`"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        handle_line, handle_line_with_staging, parse_profile, read_line_bounded, LineServer,
        ProtocolContext, RestoreStaging, SessionArgs, MAX_CHECKPOINT_BYTES, MAX_REQUEST_BYTES,
        MAX_RESTORE_CHUNK_BYTES, RESTORE_UPLOAD_IDLE_MS,
    };
    use serde_json::{json, Value};
    use std::io::Cursor;
    use trel_core::*;
    use trel_runtime::*;

    #[derive(Clone, Debug, PartialEq)]
    struct ProtoApp {
        count: i64,
        last_signal: String,
    }

    impl ProtoApp {
        fn new() -> Self {
            Self {
                count: 0,
                last_signal: String::new(),
            }
        }
    }

    impl App for ProtoApp {
        fn name(&self) -> &'static str {
            "Proto"
        }

        fn view(&self) -> SemanticTree {
            SemanticTree::new(Node::new("app", Role::Window, "Proto").children(vec![
                Node::new("count", Role::Text, "Count").value(self.count.to_string()),
                Node::new("button", Role::Button, "Inc").action(Action::Click),
            ]))
        }

        fn describe(&self) -> Value {
            json!({
                "screen": "Proto",
                "state": { "count": self.count, "last_signal": self.last_signal }
            })
        }

        fn state(&self) -> Value {
            json!({
                "proto": { "count": self.count, "last_signal": self.last_signal }
            })
        }

        fn snapshot(&self) -> Value {
            json!({ "count": self.count, "last_signal": self.last_signal })
        }

        fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
            let count = snapshot
                .get("count")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| UserError::internal("snapshot missing count"))?;
            let last_signal = snapshot
                .get("last_signal")
                .and_then(|v| v.as_str())
                .ok_or_else(|| UserError::internal("snapshot missing last_signal"))?
                .to_string();
            self.count = count;
            self.last_signal = last_signal;
            Ok(())
        }

        fn capabilities(&self) -> Vec<IntentSpec> {
            vec![
                IntentSpec::new("inc", "Increment", "Increment the counter.")
                    .schema(json!({ "type": "object", "additionalProperties": false }))
                    .undoable(true),
                IntentSpec::new("echo_signal", "Echo signal", "Emit a host signal.")
                    .schema(json!({
                        "type": "object",
                        "properties": { "name": { "type": "string" } },
                        "required": ["name"],
                        "additionalProperties": false
                    }))
                    .undoable(false),
                IntentSpec::new("loop_signal", "Loop signal", "Emit a self-feeding signal.")
                    .schema(json!({ "type": "object" }))
                    .undoable(false),
            ]
        }

        fn invoke(
            &mut self,
            intent: &str,
            input: Value,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            match intent {
                "inc" => {
                    self.count += 1;
                    Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
                }
                "echo_signal" => {
                    let name = input["name"].as_str().unwrap_or("ping").to_string();
                    Ok(
                        TransitionOutcome::ok(json!({ "emitted": name })).with_effect(
                            Effect::Signal {
                                name,
                                payload: json!({ "bump": 2 }),
                            },
                        ),
                    )
                }
                "loop_signal" => Ok(TransitionOutcome::ok(json!({ "loop": true })).with_effect(
                    Effect::Signal {
                        name: "loop".into(),
                        payload: Value::Null,
                    },
                )),
                other => Err(UserError::unknown_intent(other)),
            }
        }

        fn act(
            &mut self,
            node: &str,
            action: Action,
            _arg: Option<&str>,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            match (node, action) {
                ("button", Action::Click) => {
                    self.count += 1;
                    Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
                }
                _ => Err(UserError::action_not_allowed(node, action, &[])),
            }
        }

        fn on_event(
            &mut self,
            event: HostEvent,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            match event {
                HostEvent::TimerFired { name } => {
                    self.last_signal = format!("timer:{name}");
                    Ok(TransitionOutcome::unit())
                }
                HostEvent::Signal { name, payload } => {
                    if name == "loop" {
                        return Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                            name: "loop".into(),
                            payload: Value::Null,
                        }));
                    }
                    self.last_signal = name;
                    self.count += payload["bump"].as_i64().unwrap_or(0);
                    Ok(TransitionOutcome::unit())
                }
                _ => Ok(TransitionOutcome::unit()),
            }
        }
    }

    fn proto_session() -> Session<ProtoApp> {
        Session::launch_as(7, Actor::test(), |_| ProtoApp::new())
    }

    fn call(
        session: &mut Session<ProtoApp>,
        token: &str,
        method: &str,
        params: Value,
    ) -> (Value, bool) {
        let request = json!({
            "id": 1,
            "token": token,
            "method": method,
            "params": params,
        });
        handle_line(session, "secret", &request.to_string())
    }

    #[test]
    fn new_methods_reject_missing_or_wrong_tokens_without_side_effects() {
        let mut session = proto_session();
        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let cases = [
            ("checkpoint", json!({})),
            ("restore", json!({ "checkpoint": {} })),
            ("restore_begin", json!({ "total_bytes": 16 })),
            (
                "restore_chunk",
                json!({ "upload_id": "restore-1", "data": "x" }),
            ),
            ("restore_commit", json!({ "upload_id": "restore-1" })),
            ("restore_abort", json!({ "upload_id": "restore-1" })),
            ("signal", json!({ "name": "ping" })),
            (
                "signal_batch",
                json!({ "events": [{ "name": "ping", "payload": { "bump": 1 } }] }),
            ),
            (
                "drag",
                json!({ "phase": "drop", "payload": { "source_id": "card" } }),
            ),
            ("window_event", json!({ "kind": "focus" })),
            (
                "text_composition",
                json!({ "node": "input", "phase": "update", "text": "x" }),
            ),
            (
                "host_event",
                json!({ "event": "window", "window": { "kind": "focus" } }),
            ),
            ("redo", json!({})),
        ];
        for (method, params) in cases {
            for request in [
                json!({ "id": 9, "token": "wrong", "method": method, "params": params }),
                json!({ "id": 10, "method": method, "params": params }),
            ] {
                let (response, shutdown) =
                    handle_line(&mut session, "secret", &request.to_string());
                assert_eq!(response["ok"], false, "{method}");
                assert_eq!(
                    response["error"]["code"], "protocol/unauthorized",
                    "{method}"
                );
                assert_eq!(response["id"], request["id"]);
                assert!(!shutdown);
            }
        }
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);
        assert!(session.trace(None).is_empty());
    }

    #[test]
    fn protocol_dispatches_checkpoint_restore_signal_and_redo() {
        let mut session = proto_session();
        let (response, _) = call(&mut session, "secret", "invoke", json!({ "intent": "inc" }));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["result"]["count"], 1);
        assert_eq!(session.rev(), 1);

        let (response, _) = call(
            &mut session,
            "secret",
            "signal",
            json!({ "name": "ping", "payload": { "bump": 2 } }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["observation"]["rev"], 2);
        assert_eq!(session.state()["proto"]["count"], 3);
        assert_eq!(session.state()["proto"]["last_signal"], "ping");
        assert_eq!(session.log().last().unwrap().command.label(), "signal:ping");

        let (checkpoint, _) = call(
            &mut session,
            "secret",
            "checkpoint",
            json!({ "history": false }),
        );
        assert_eq!(checkpoint["ok"], true);
        let checkpoint = checkpoint["result"].clone();
        assert_eq!(checkpoint["version"], 1);
        assert_eq!(checkpoint["rev"], 2);
        assert_eq!(checkpoint["snapshots"].as_array().unwrap().len(), 1);
        let checkpoint_hash = session.state_hash().to_string();

        let (response, _) = call(&mut session, "secret", "invoke", json!({ "intent": "inc" }));
        assert_eq!(response["ok"], true);
        assert_eq!(session.rev(), 3);
        assert_eq!(session.state()["proto"]["count"], 4);

        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": checkpoint }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["rev"], 2);
        assert_eq!(session.rev(), 2);
        assert_eq!(session.state()["proto"]["count"], 3);
        assert_eq!(session.state_hash(), checkpoint_hash);
        assert_eq!(session.log().len(), 2);

        let (response, _) = call(&mut session, "secret", "invoke", json!({ "intent": "inc" }));
        assert_eq!(response["ok"], true);
        assert_eq!(session.rev(), 3);
        assert_eq!(session.state()["proto"]["count"], 4);

        let (response, _) = call(&mut session, "secret", "undo", json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(session.rev(), 4);
        assert_eq!(session.state()["proto"]["count"], 3);

        let (response, _) = call(&mut session, "secret", "redo", json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["result"]["redone"], "inc");
        assert_eq!(session.rev(), 5);
        assert_eq!(session.state()["proto"]["count"], 4);
        assert_eq!(session.log().last().unwrap().command.label(), "redo:inc");

        let (response, _) = call(&mut session, "secret", "redo", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "redo/empty");
    }

    #[test]
    fn protocol_reports_invalid_signal_and_checkpoint_and_signal_loops() {
        let mut session = proto_session();
        let (response, _) = call(&mut session, "secret", "signal", json!({ "name": "" }));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "name");

        let (response, _) = call(&mut session, "secret", "restore", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "checkpoint");

        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": { "version": 99 } }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "checkpoint/invalid");

        let (checkpoint, _) = call(&mut session, "secret", "checkpoint", json!({}));
        let mut bad_version = checkpoint["result"].clone();
        bad_version["version"] = json!(99);
        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": bad_version }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "checkpoint/version");

        let mut bad_hash = checkpoint["result"].clone();
        bad_hash["state_hash"] = json!("tampered");
        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": bad_hash }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "checkpoint/invalid");
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);

        let (response, _) = call(
            &mut session,
            "secret",
            "invoke",
            json!({ "intent": "echo_signal", "input": { "name": "auto" } }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(session.state()["proto"]["last_signal"], "auto");
        assert_eq!(session.state()["proto"]["count"], 2);
        assert_eq!(session.rev(), 2);
        let trace = session.trace(Some(1));
        assert_eq!(trace[0].command.label(), "signal:auto");
        assert!(session.log().iter().any(|entry| {
            matches!(&entry.command, CommandRecord::Signal { name, .. } if name == "auto")
        }));
        assert!(session.log().iter().any(|entry| {
            matches!(entry.command, CommandRecord::Invoke { .. })
                && entry
                    .effects
                    .iter()
                    .any(|effect| matches!(effect.effect, Effect::Signal { .. }))
        }));

        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let before_log = session.log().len();
        let (response, _) = call(
            &mut session,
            "secret",
            "invoke",
            json!({ "intent": "loop_signal" }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "runtime/signal-loop");
        assert_eq!(response["error"]["details"]["limit"], 64);
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);
        assert_eq!(session.log().len(), before_log);

        let (response, _) = call(&mut session, "secret", "missing", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "protocol/unknown-method");
    }

    #[test]
    fn session_args_parse_profile_and_config() {
        let base = |extra: &[&str]| {
            let mut args: Vec<String> = vec![
                "--session".into(),
                "--socket".into(),
                "endpoint".into(),
                "--token".into(),
                "tok".into(),
                "--seed".into(),
                "9".into(),
            ];
            args.extend(extra.iter().map(|arg| (*arg).to_string()));
            SessionArgs::parse(args)
        };

        let standard = base(&[]).unwrap();
        assert_eq!(standard.socket, "endpoint");
        assert_eq!(standard.token, "tok");
        assert_eq!(standard.seed, 9);
        assert_eq!(standard.config, SessionConfig::default());

        let explicit = base(&["--profile", "standard"]).unwrap();
        assert_eq!(explicit.config, SessionConfig::default());
        let light = base(&["--profile", "light"]).unwrap();
        assert_eq!(light.config, SessionConfig::lightweight());
        let alias = base(&["--light"]).unwrap();
        assert_eq!(alias.config, SessionConfig::lightweight());
        assert!(base(&["--profile", "bogus"])
            .unwrap_err()
            .contains("profile"));
        assert_eq!(
            parse_profile("light").unwrap(),
            SessionConfig::lightweight()
        );
        assert!(parse_profile("light ").is_err());
        assert!(base(&["--unknown"]).is_err());
    }

    #[test]
    fn protocol_signal_batch_applies_atomically_and_validates_bounds() {
        let mut session = proto_session();
        let (response, _) = call(
            &mut session,
            "secret",
            "signal_batch",
            json!({
                "events": [
                    { "name": "ping", "payload": { "bump": 2 } },
                    { "name": "pong" },
                    { "name": "ping", "payload": { "bump": 3 } }
                ]
            }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["result"]["result"], json!({ "applied": 3 }));
        assert_eq!(response["result"]["observation"]["rev"], 1);
        assert_eq!(session.rev(), 1);
        assert_eq!(session.state()["proto"]["count"], 5);
        assert_eq!(session.state()["proto"]["last_signal"], "ping");
        assert_eq!(session.log().len(), 1);
        assert_eq!(session.log()[0].command.label(), "signal_batch:3");
        assert!(matches!(
            session.log()[0].command,
            CommandRecord::SignalBatch { .. }
        ));

        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let before_log = session.log().len();
        let (response, _) = call(&mut session, "secret", "signal_batch", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "events");

        let (response, _) = call(
            &mut session,
            "secret",
            "signal_batch",
            json!({ "events": "not-an-array" }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "events");

        let (response, _) = call(
            &mut session,
            "secret",
            "signal_batch",
            json!({ "events": [] }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "events");

        let oversized: Vec<Value> = (0..=trel_runtime::MAX_SIGNAL_BATCH)
            .map(|_| json!({ "name": "ping", "payload": { "bump": 1 } }))
            .collect();
        let (response, _) = call(
            &mut session,
            "secret",
            "signal_batch",
            json!({ "events": oversized }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(
            response["error"]["details"]["limit"],
            trel_runtime::MAX_SIGNAL_BATCH
        );

        let (response, _) = call(
            &mut session,
            "secret",
            "signal_batch",
            json!({
                "events": [
                    { "name": "ping", "payload": { "bump": 2 } },
                    { "name": "bad name" }
                ]
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "name");
        assert_eq!(response["error"]["details"]["index"], 1);

        // Feedback loops inside a batch roll back earlier events too.
        let (response, _) = call(
            &mut session,
            "secret",
            "signal_batch",
            json!({
                "events": [
                    { "name": "ping", "payload": { "bump": 4 } },
                    { "name": "loop" }
                ]
            }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "runtime/signal-loop");
        assert_eq!(response["error"]["details"]["limit"], 64);
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);
        assert_eq!(session.log().len(), before_log);
        assert_eq!(session.state()["proto"]["count"], 5);
    }

    #[derive(Clone, Debug, PartialEq)]
    struct BigApp {
        blob: String,
    }

    impl BigApp {
        fn new() -> Self {
            Self {
                blob: String::new(),
            }
        }
    }

    impl App for BigApp {
        fn name(&self) -> &'static str {
            "Big"
        }

        fn view(&self) -> SemanticTree {
            SemanticTree::new(Node::new("app", Role::Window, "Big").child(
                Node::new("length", Role::Text, "Blob length").value(self.blob.len().to_string()),
            ))
        }

        fn describe(&self) -> Value {
            json!({
                "screen": "Big",
                "state": { "length": self.blob.len() }
            })
        }

        fn state(&self) -> Value {
            json!({ "big": { "blob": self.blob } })
        }

        fn snapshot(&self) -> Value {
            json!({ "blob": self.blob })
        }

        fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
            self.blob = snapshot
                .get("blob")
                .and_then(|value| value.as_str())
                .ok_or_else(|| UserError::internal("snapshot missing blob"))?
                .to_string();
            Ok(())
        }

        fn capabilities(&self) -> Vec<IntentSpec> {
            vec![IntentSpec::new("set_blob", "Set blob", "Replace the blob.")
                .schema(json!({
                    "type": "object",
                    "properties": { "blob": { "type": "string" } },
                    "required": ["blob"],
                    "additionalProperties": false
                }))
                .undoable(true)]
        }

        fn invoke(
            &mut self,
            intent: &str,
            input: Value,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            if intent == "set_blob" {
                self.blob = input["blob"].as_str().unwrap_or("").to_string();
                Ok(TransitionOutcome::ok(json!({ "length": self.blob.len() })).undoable(true))
            } else {
                Err(UserError::unknown_intent(intent))
            }
        }

        fn act(
            &mut self,
            node: &str,
            action: Action,
            _arg: Option<&str>,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            Err(UserError::action_not_allowed(node, action, &[]))
        }

        fn on_event(
            &mut self,
            _event: HostEvent,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            Ok(TransitionOutcome::unit())
        }
    }

    fn call_with_staging<A: App>(
        session: &mut Session<A>,
        token: &str,
        method: &str,
        params: Value,
        staging: &mut RestoreStaging,
        now_ms: u64,
    ) -> Value {
        let request = json!({
            "id": 1,
            "token": token,
            "method": method,
            "params": params,
        });
        handle_line_with_staging(session, "secret", &request.to_string(), staging, now_ms).0
    }

    fn split_utf8_chunks(text: &str, limit: usize) -> Vec<&str> {
        let mut chunks = Vec::new();
        let mut start = 0usize;
        while start < text.len() {
            let mut end = start.saturating_add(limit).min(text.len());
            while end > start && !text.is_char_boundary(end) {
                end -= 1;
            }
            if end == start {
                end += text[start..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(0);
            }
            chunks.push(&text[start..end]);
            start = end;
        }
        chunks
    }

    fn upload_checkpoint_text<A: App>(
        session: &mut Session<A>,
        staging: &mut RestoreStaging,
        text: &str,
        now_ms: u64,
    ) -> Value {
        let begin = call_with_staging(
            session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": text.len() }),
            staging,
            now_ms,
        );
        assert_eq!(begin["ok"], true, "{begin}");
        let upload_id = begin["result"]["upload_id"]
            .as_str()
            .expect("upload_id")
            .to_string();
        for (index, chunk) in split_utf8_chunks(text, MAX_RESTORE_CHUNK_BYTES)
            .into_iter()
            .enumerate()
        {
            let response = call_with_staging(
                session,
                "secret",
                "restore_chunk",
                json!({ "upload_id": upload_id, "data": chunk }),
                staging,
                now_ms + index as u64 + 1,
            );
            assert_eq!(response["ok"], true, "{response}");
        }
        call_with_staging(
            session,
            "secret",
            "restore_commit",
            json!({ "upload_id": upload_id }),
            staging,
            now_ms + 10_000,
        )
    }

    #[test]
    fn chunked_restore_roundtrips_large_checkpoint_over_bounded_requests() {
        let blob = "x".repeat(1_100_000);
        let mut original = Session::launch_as(7, Actor::test(), |_| BigApp::new());
        original
            .invoke("set_blob", json!({ "blob": blob }))
            .unwrap();
        let checkpoint = original.export_checkpoint();
        let text = serde_json::to_string(&checkpoint).unwrap();
        assert!(
            text.len() > MAX_REQUEST_BYTES,
            "checkpoint must exceed the 1 MiB line limit to exercise chunking"
        );
        let chunks = split_utf8_chunks(&text, MAX_RESTORE_CHUNK_BYTES);
        assert!(chunks.len() > 1);

        let mut target = Session::launch_as(7, Actor::test(), |_| BigApp::new());
        let mut staging = RestoreStaging::new();
        let begin = call_with_staging(
            &mut target,
            "secret",
            "restore_begin",
            json!({ "total_bytes": text.len() }),
            &mut staging,
            0,
        );
        assert_eq!(begin["ok"], true, "{begin}");
        let upload_id = begin["result"]["upload_id"].as_str().unwrap().to_string();
        for (index, chunk) in chunks.iter().enumerate() {
            let request = json!({
                "id": 1,
                "token": "secret",
                "method": "restore_chunk",
                "params": { "upload_id": upload_id, "data": chunk },
            });
            let line = request.to_string();
            assert!(
                line.len() <= MAX_REQUEST_BYTES,
                "chunk request line {} exceeds {MAX_REQUEST_BYTES}",
                line.len()
            );
            let (response, _) = handle_line_with_staging(
                &mut target,
                "secret",
                &line,
                &mut staging,
                index as u64 + 1,
            );
            assert_eq!(response["ok"], true, "{response}");
        }
        let commit = call_with_staging(
            &mut target,
            "secret",
            "restore_commit",
            json!({ "upload_id": upload_id }),
            &mut staging,
            10_000,
        );
        assert_eq!(commit["ok"], true, "{commit}");
        assert_eq!(commit["result"]["rev"], original.rev());
        assert_eq!(commit["result"]["state_hash"], original.state_hash());
        assert_eq!(target.state(), original.state());
        assert_eq!(target.state_hash(), original.state_hash());
        assert_eq!(target.tree_json(), original.tree_json());
        assert_eq!(target.log(), original.log());

        // The upload was consumed; a second commit with the same id fails cleanly.
        let again = call_with_staging(
            &mut target,
            "secret",
            "restore_commit",
            json!({ "upload_id": upload_id }),
            &mut staging,
            10_001,
        );
        assert_eq!(again["ok"], false);
        assert_eq!(again["error"]["code"], "protocol/upload-not-found");
    }

    #[test]
    fn chunked_restore_validates_limits_cleanup_tokens_and_identity() {
        let mut session = proto_session();
        let before_hash = session.state_hash().to_string();
        let mut staging = RestoreStaging::new();

        // Oversized declared total is rejected before creating staging.
        let too_big = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": MAX_CHECKPOINT_BYTES + 1 }),
            &mut staging,
            0,
        );
        assert_eq!(too_big["ok"], false);
        assert_eq!(too_big["error"]["code"], "protocol/request-too-large");
        let missing = call_with_staging(
            &mut session,
            "secret",
            "restore_commit",
            json!({ "upload_id": "restore-1" }),
            &mut staging,
            0,
        );
        assert_eq!(missing["error"]["code"], "protocol/upload-not-found");

        // Over-limit chunks are rejected while the active upload stays usable.
        let begin = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": 4 }),
            &mut staging,
            0,
        );
        let id = begin["result"]["upload_id"].as_str().unwrap().to_string();
        let ok = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "ab" }),
            &mut staging,
            1,
        );
        assert_eq!(ok["result"]["received_bytes"], 2);
        let over_chunk = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "x".repeat(MAX_RESTORE_CHUNK_BYTES + 1) }),
            &mut staging,
            2,
        );
        assert_eq!(over_chunk["error"]["code"], "protocol/request-too-large");
        let rest = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "cd" }),
            &mut staging,
            3,
        );
        assert_eq!(rest["result"]["received_bytes"], 4);
        // Commit parses the staged text; invalid JSON fails and clears the upload.
        let bad_commit = call_with_staging(
            &mut session,
            "secret",
            "restore_commit",
            json!({ "upload_id": id }),
            &mut staging,
            4,
        );
        assert_eq!(bad_commit["error"]["code"], "checkpoint/invalid");
        let after_bad = call_with_staging(
            &mut session,
            "secret",
            "restore_commit",
            json!({ "upload_id": id }),
            &mut staging,
            5,
        );
        assert_eq!(after_bad["error"]["code"], "protocol/upload-not-found");

        // Upload overflow clears the staged buffer.
        let begin = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": 3 }),
            &mut staging,
            10,
        );
        let id = begin["result"]["upload_id"].as_str().unwrap().to_string();
        let overflow = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "abcd" }),
            &mut staging,
            11,
        );
        assert_eq!(overflow["error"]["code"], "protocol/request-too-large");
        let gone = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "a" }),
            &mut staging,
            12,
        );
        assert_eq!(gone["error"]["code"], "protocol/upload-not-found");

        // Abort and idle expiry both discard partial uploads.
        let begin = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": 8 }),
            &mut staging,
            20,
        );
        let id = begin["result"]["upload_id"].as_str().unwrap().to_string();
        let partial = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "abc" }),
            &mut staging,
            21,
        );
        assert_eq!(partial["ok"], true);
        let abort = call_with_staging(
            &mut session,
            "secret",
            "restore_abort",
            json!({ "upload_id": id }),
            &mut staging,
            22,
        );
        assert_eq!(abort["ok"], true);

        let begin = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": 8 }),
            &mut staging,
            30,
        );
        let id = begin["result"]["upload_id"].as_str().unwrap().to_string();
        let partial = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "abc" }),
            &mut staging,
            31,
        );
        assert_eq!(partial["ok"], true);
        let expired = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": id, "data": "d" }),
            &mut staging,
            31 + RESTORE_UPLOAD_IDLE_MS,
        );
        assert_eq!(expired["error"]["code"], "protocol/upload-not-found");

        // A new begin replaces the previous partial upload.
        let first = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": 8 }),
            &mut staging,
            100,
        );
        let first_id = first["result"]["upload_id"].as_str().unwrap().to_string();
        call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": first_id, "data": "ab" }),
            &mut staging,
            101,
        );
        let second = call_with_staging(
            &mut session,
            "secret",
            "restore_begin",
            json!({ "total_bytes": 8 }),
            &mut staging,
            102,
        );
        let second_id = second["result"]["upload_id"].as_str().unwrap().to_string();
        let stale = call_with_staging(
            &mut session,
            "secret",
            "restore_chunk",
            json!({ "upload_id": first_id, "data": "cd" }),
            &mut staging,
            103,
        );
        assert_eq!(stale["error"]["code"], "protocol/upload-not-found");

        // Wrong/missing tokens cannot touch the staged upload or session state.
        let wrong_token = json!({
            "id": 7,
            "token": "wrong",
            "method": "restore_chunk",
            "params": { "upload_id": second_id, "data": "zz" },
        });
        let (denied, _) = handle_line_with_staging(
            &mut session,
            "secret",
            &wrong_token.to_string(),
            &mut staging,
            104,
        );
        assert_eq!(denied["error"]["code"], "protocol/unauthorized");
        let no_token = json!({
            "id": 8,
            "method": "restore_abort",
            "params": { "upload_id": second_id },
        });
        let (denied, _) = handle_line_with_staging(
            &mut session,
            "secret",
            &no_token.to_string(),
            &mut staging,
            104,
        );
        assert_eq!(denied["error"]["code"], "protocol/unauthorized");
        let still_usable = call_with_staging(
            &mut session,
            "secret",
            "restore_abort",
            json!({ "upload_id": second_id }),
            &mut staging,
            105,
        );
        assert_eq!(still_usable["ok"], true);
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), 0);
        assert!(session.log().is_empty());

        // Chunked restore reuses the safe restore path: target identity and taint win.
        let mut original = proto_session();
        original.invoke("inc", json!({})).unwrap();
        let text = serde_json::to_string(&original.export_checkpoint()).unwrap();
        let restricted_principal = Principal::new("restricted", Vec::<String>::new());
        let mut target =
            Session::launch_with_principal(7, Actor::user(), restricted_principal.clone(), |_| {
                ProtoApp::new()
            });
        target.mark_tainted("protocol-secret");
        let mut staging = RestoreStaging::new();
        let commit = upload_checkpoint_text(&mut target, &mut staging, &text, 0);
        assert_eq!(commit["ok"], true, "{commit}");
        assert_eq!(target.principal(), &restricted_principal);
        assert_eq!(target.actor().as_str(), "user");
        assert_eq!(target.taint_sources(), &["protocol-secret"]);
        assert_eq!(target.state()["proto"]["count"], 1);
        assert_eq!(
            target.invoke("inc", json!({})).unwrap_err().code,
            "forbidden"
        );
    }

    #[derive(Clone, Debug, PartialEq)]
    struct HostProtoApp {
        events: Vec<String>,
    }

    impl HostProtoApp {
        fn new() -> Self {
            Self { events: Vec::new() }
        }
    }

    impl App for HostProtoApp {
        fn name(&self) -> &'static str {
            "HostProto"
        }

        fn view(&self) -> SemanticTree {
            SemanticTree::new(Node::new("app", Role::Window, "HostProto").children(vec![
                Node::new("card", Role::Card, "Card").action(Action::Drag),
                Node::new("column", Role::Card, "Column"),
                Node::new("input", Role::TextInput, "Input").action(Action::ComposeText),
                Node::new("count", Role::Text, "Events").value(self.events.len().to_string()),
            ]))
        }

        fn describe(&self) -> Value {
            json!({ "screen": "HostProto", "state": { "events": self.events.len() } })
        }

        fn state(&self) -> Value {
            json!({ "host_proto": { "events": self.events } })
        }

        fn snapshot(&self) -> Value {
            json!({ "events": self.events })
        }

        fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
            self.events = serde_json::from_value(
                snapshot.get("events").cloned().unwrap_or_else(|| json!([])),
            )
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
            Ok(())
        }

        fn capabilities(&self) -> Vec<IntentSpec> {
            Vec::new()
        }

        fn invoke(
            &mut self,
            intent: &str,
            _input: Value,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            Err(UserError::unknown_intent(intent))
        }

        fn act(
            &mut self,
            node: &str,
            action: Action,
            _arg: Option<&str>,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            Err(UserError::action_not_allowed(node, action, &[]))
        }

        fn on_event(
            &mut self,
            event: HostEvent,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            let drag_phase = match &event {
                HostEvent::Drag { phase, .. } => Some(*phase),
                _ => None,
            };
            let entry = match event {
                HostEvent::Drag { phase, payload } => format!(
                    "drag:{}:{}:{}",
                    phase.as_str(),
                    payload.source_id,
                    payload.target_id.unwrap_or_else(|| "-".into())
                ),
                HostEvent::Window { window } => format!("window:{}", window.kind),
                HostEvent::TextComposition { composition } => format!(
                    "text:{}:{}:{}",
                    composition.phase.as_str(),
                    composition.node,
                    composition.text
                ),
                HostEvent::Signal { name, .. } => format!("signal:{name}"),
                HostEvent::TimerFired { name } => format!("timer:{name}"),
            };
            self.events.push(entry);
            Ok(match drag_phase {
                Some(phase) => TransitionOutcome::ok(json!({ "phase": phase.as_str() })),
                None => TransitionOutcome::unit(),
            })
        }
    }

    fn host_call(session: &mut Session<HostProtoApp>, method: &str, params: Value) -> Value {
        let request = json!({
            "id": 1,
            "token": "secret",
            "method": method,
            "params": params,
        });
        handle_line(session, "secret", &request.to_string()).0
    }

    #[test]
    fn protocol_dispatches_structured_drag_window_and_composition_events() {
        let mut session = Session::launch_as(7, Actor::test(), |_| HostProtoApp::new());
        let response = host_call(
            &mut session,
            "drag",
            json!({
                "phase": "drop",
                "payload": {
                    "source_id": "card",
                    "target_id": "column",
                    "source_index": 1,
                    "target_index": 0,
                    "target_column": "done",
                    "x": 12.5,
                    "y": 48.0,
                    "payload": "Card"
                }
            }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["result"]["result"], json!({ "phase": "drop" }));
        assert_eq!(response["result"]["observation"]["rev"], 1);
        assert_eq!(
            session.state()["host_proto"]["events"][0],
            "drag:drop:card:column"
        );
        assert_eq!(session.log()[0].command.label(), "drag:drop:card");

        // Flat payload parameters are accepted as well as nested `payload`.
        let response = host_call(
            &mut session,
            "drag",
            json!({
                "phase": "start",
                "source_id": "card",
                "source_index": 0,
                "payload": "Card"
            }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(
            session.state()["host_proto"]["events"][1],
            "drag:start:card:-"
        );

        let response = host_call(
            &mut session,
            "window_event",
            json!({ "kind": "resize", "window_id": "main", "width": 800.0, "height": 600.0 }),
        );
        assert_eq!(response["ok"], true, "{response}");
        let response = host_call(
            &mut session,
            "text_composition",
            json!({ "node": "input", "phase": "update", "text": "ni", "cursor": 2 }),
        );
        assert_eq!(response["ok"], true, "{response}");
        let response = host_call(
            &mut session,
            "text_composition",
            json!({ "node": "input", "phase": "commit", "text": "你好" }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(
            session.state()["host_proto"]["events"],
            json!([
                "drag:drop:card:column",
                "drag:start:card:-",
                "window:resize",
                "text:update:input:ni",
                "text:commit:input:你好"
            ])
        );
        assert_eq!(session.rev(), 5);
        assert_eq!(session.log().len(), 5);
        assert!(session
            .log()
            .iter()
            .all(|entry| matches!(entry.command, CommandRecord::HostEvent { .. })));

        // Generic host_event accepts canonical and wrapped event objects; signals keep the
        // legacy command shape.
        let response = host_call(
            &mut session,
            "host_event",
            json!({ "event": "window", "window": { "kind": "focus" } }),
        );
        assert_eq!(response["ok"], true, "{response}");
        let response = host_call(
            &mut session,
            "host_event",
            json!({
                "event": {
                    "event": "text_composition",
                    "composition": { "node": "input", "phase": "cancel" }
                }
            }),
        );
        assert_eq!(response["ok"], true, "{response}");
        let response = host_call(
            &mut session,
            "host_event",
            json!({ "event": "signal", "name": "ping", "payload": {} }),
        );
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(session.log().last().unwrap().command.label(), "signal:ping");
        assert_eq!(
            session.state()["host_proto"]["events"]
                .as_array()
                .unwrap()
                .len(),
            8
        );

        // Validation errors are structured and leave the session untouched.
        let before_rev = session.rev();
        let before_events = session.state()["host_proto"]["events"].clone();
        let response = host_call(
            &mut session,
            "drag",
            json!({ "phase": "bogus", "payload": { "source_id": "card" } }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "phase");
        let response = host_call(
            &mut session,
            "drag",
            json!({ "phase": "drop", "payload": { "source_id": "" } }),
        );
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "source_id");
        let response = host_call(
            &mut session,
            "drag",
            json!({ "phase": "drop", "payload": { "source_id": "count" } }),
        );
        assert_eq!(response["error"]["code"], "node/action-not-allowed");
        let response = host_call(&mut session, "window_event", json!({ "kind": "" }));
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "kind");
        let response = host_call(
            &mut session,
            "text_composition",
            json!({ "node": "missing", "phase": "update", "text": "x" }),
        );
        assert_eq!(response["error"]["code"], "node/unknown");
        let response = host_call(
            &mut session,
            "text_composition",
            json!({ "node": "input", "phase": "bogus", "text": "x" }),
        );
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "composition");
        assert_eq!(session.rev(), before_rev);
        assert_eq!(session.state()["host_proto"]["events"], before_events);
    }

    #[test]
    fn reads_newline_delimited_lines_and_eof() {
        let data = b"one\ntwo\nthree".to_vec();
        let mut cursor = Cursor::new(data);
        let first = read_line_bounded(&mut cursor, 16).unwrap().unwrap();
        assert_eq!(first, b"one\n");
        let second = read_line_bounded(&mut cursor, 16).unwrap().unwrap();
        assert_eq!(second, b"two\n");
        let third = read_line_bounded(&mut cursor, 16).unwrap().unwrap();
        assert_eq!(third, b"three");
        assert!(read_line_bounded(&mut cursor, 16).unwrap().is_none());
    }

    #[test]
    fn rejects_lines_larger_than_limit() {
        let mut cursor = Cursor::new(b"0123456789\n".to_vec());
        let error = read_line_bounded(&mut cursor, 8).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn protocol_context_extension_handles_methods_after_auth() {
        let mut session = proto_session();
        let mut context = ProtocolContext::new("secret");
        assert_eq!(context.token(), "secret");

        let mut seen = Vec::new();
        let request = json!({
            "id": 11,
            "token": "secret",
            "method": "locate",
            "params": { "node": "button" }
        });
        let (text, shutdown) =
            context.handle_line(&mut session, &request.to_string(), |method, params| {
                seen.push((method.to_string(), params.clone()));
                Some(Ok(json!({ "found": true })))
            });
        assert!(!shutdown);
        let response: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(response["id"], 11);
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"], json!({ "found": true }));
        assert_eq!(
            seen,
            vec![("locate".to_string(), json!({ "node": "button" }))]
        );

        let mut custom_seen = false;
        let custom = json!({
            "id": 12,
            "token": "secret",
            "method": "ui_custom",
            "params": {}
        });
        let (text, _) = context.handle_line(&mut session, &custom.to_string(), |method, _| {
            custom_seen = method == "ui_custom";
            Some(Ok(json!({ "custom": true })))
        });
        assert!(custom_seen);
        let response: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(response["result"], json!({ "custom": true }));

        let mut extension_called = false;
        let wrong = json!({
            "id": 13,
            "token": "wrong",
            "method": "locate",
            "params": {}
        });
        let (text, _) = context.handle_line(&mut session, &wrong.to_string(), |_, _| {
            extension_called = true;
            Some(Ok(json!({ "should_not_run": true })))
        });
        assert!(!extension_called);
        let response: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "protocol/unauthorized");
        assert_eq!(response["id"], 13);

        // Extension errors use the normal error envelope and non-intercepting handlers fall
        // through to built-in dispatch.
        let failing = json!({
            "id": 14,
            "token": "secret",
            "method": "capture",
            "params": {}
        });
        let (text, _) = context.handle_line(&mut session, &failing.to_string(), |_, _| {
            Some(Err(UserError::new("ui/unavailable", "no display")))
        });
        let response: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "ui/unavailable");

        let fallback = json!({
            "id": 15,
            "token": "secret",
            "method": "invoke",
            "params": { "intent": "inc" }
        });
        let (text, _) = context.handle_line(&mut session, &fallback.to_string(), |_, _| None);
        let response: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["result"]["count"], 1);
    }

    #[test]
    fn headless_dispatch_rejects_visual_and_recording_methods() {
        let mut session = proto_session();
        for method in [
            "locate",
            "ui_move",
            "ui_click",
            "ui_type",
            "ui_scroll",
            "ui_theme",
            "record_start",
            "record_stop",
            "capture",
        ] {
            let (response, shutdown) = call(&mut session, "secret", method, json!({}));
            assert!(!shutdown, "{method}");
            assert_eq!(response["ok"], false, "{method}");
            assert_eq!(
                response["error"]["code"], "protocol/unsupported",
                "{method}"
            );
            assert_eq!(
                response["error"]["message"],
                format!("method `{method}` requires a native window control session"),
                "{method}"
            );
        }
        assert!(session.log().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn line_server_roundtrips_and_cleans_up_socket() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        let unique = |label: &str| {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            std::env::temp_dir().join(format!(
                "trel-proto-{label}-{}-{nanos}.sock",
                std::process::id()
            ))
        };

        let path = unique("roundtrip");
        let path_str = path.to_string_lossy().into_owned();
        let mut session = proto_session();
        let mut context = ProtocolContext::new("secret");
        let mut server = LineServer::spawn(&path_str, move |line| {
            context.handle_line(&mut session, line, |_, _| None)
        })
        .unwrap();
        assert_eq!(server.socket_path(), path_str);

        let mut stream = UnixStream::connect(&path_str).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut send_and_read = |request: Value| -> Value {
            writeln!(stream, "{request}").unwrap();
            stream.flush().unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(!line.is_empty(), "server closed connection");
            serde_json::from_str(&line).unwrap()
        };

        let wrong = send_and_read(json!({
            "id": 1,
            "token": "wrong",
            "method": "invoke",
            "params": { "intent": "inc" }
        }));
        assert_eq!(wrong["ok"], false);
        assert_eq!(wrong["error"]["code"], "protocol/unauthorized");

        let ok = send_and_read(json!({
            "id": 2,
            "token": "secret",
            "method": "invoke",
            "params": { "intent": "inc" }
        }));
        assert_eq!(ok["ok"], true, "{ok}");
        assert_eq!(ok["result"]["result"]["count"], 1);

        let shutdown = send_and_read(json!({
            "id": 3,
            "token": "secret",
            "method": "shutdown",
            "params": {}
        }));
        assert_eq!(shutdown["ok"], true, "{shutdown}");
        assert_eq!(shutdown["shutdown"], true);
        drop(reader);
        drop(stream);

        let deadline = Instant::now() + Duration::from_secs(5);
        while path.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!path.exists(), "socket should be cleaned up after shutdown");
        server.shutdown();
        server.shutdown();
        assert!(!path.exists());

        // Dropping a server also stops its threads and removes the socket file.
        let drop_path = unique("drop");
        let drop_path_str = drop_path.to_string_lossy().into_owned();
        {
            let _server = LineServer::spawn(&drop_path_str, |_| ("{}".to_string(), false)).unwrap();
            assert!(drop_path.exists());
        }
        assert!(!drop_path.exists(), "socket should be cleaned up on drop");
    }
}
