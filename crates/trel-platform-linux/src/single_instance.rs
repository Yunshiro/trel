//! Single-instance enforcement and activation forwarding.
//!
//! On Linux the primary instance holds a non-blocking `flock` on a per-user
//! temp lock file and binds a local Unix-domain socket for activation
//! payloads. A second process calls [`SingleInstance::forward_activation`],
//! which connects to the socket and sends a framed activation payload; the
//! primary drains it with [`SingleInstance::try_recv_activation`] or
//! [`SingleInstance::drain_activations`]. Dropping the guard stops the
//! listener thread, removes the socket and releases the flock so the next
//! launch can become primary. Lock and socket paths are derived from a
//! deterministic 64-bit FNV-1a hash of the validated instance name under
//! `std::env::temp_dir()`.
//!
//! Activation payloads are untrusted local input: frames carry an 8-byte
//! magic/length header, are capped at 32 KiB and the primary queues at most
//! 32 payloads (oldest dropped first). The receiver still must validate
//! payload contents. The socket is a local IPC channel, not a security
//! boundary; Unix socket file permissions are set to owner-only (`0600`).
//! Reads and writes time out after 2 seconds. The lock file itself is left in
//! place (zero bytes) after the process exits to avoid unlink/recreate races;
//! the socket is removed on drop.
//!
//! Wayland/X11 activation forwarding (for example `GApplication` D-Bus
//! activation or compositor token handoff) is host-wired; this module exposes
//! the transport that a second launch or desktop entry uses to reach the
//! primary.
//!
//! On non-Linux targets names/paths and payloads validate normally, while
//! platform operations return [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;
#[cfg(target_os = "linux")]
use std::collections::VecDeque;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::sync::{Arc, Mutex};
#[cfg(target_os = "linux")]
use std::time::Duration;

/// Maximum accepted logical instance name length in bytes.
pub const MAX_INSTANCE_NAME_LEN: usize = 128;
/// Maximum activation payload size in bytes.
pub const MAX_ACTIVATION_PAYLOAD: usize = 32 * 1024;
/// Maximum number of queued activation payloads retained by a primary guard.
pub const MAX_QUEUED_ACTIVATIONS: usize = 32;
/// Default timeout for activation socket reads/writes in milliseconds.
pub const ACTIVATION_TIMEOUT_MS: u32 = 2_000;
/// Size of the magic + little-endian length header of an activation frame.
pub const ACTIVATION_FRAME_HEADER_LEN: usize = 8;
/// Maximum size of a complete activation frame (header + payload).
pub const MAX_ACTIVATION_FRAME_LEN: usize = ACTIVATION_FRAME_HEADER_LEN + MAX_ACTIVATION_PAYLOAD;

#[cfg(any(target_os = "linux", test))]
const ACTIVATION_FRAME_MAGIC: u32 = 0x5452_454C;
#[cfg(target_os = "linux")]
const LOCK_EX: i32 = 2;
#[cfg(target_os = "linux")]
const LOCK_NB: i32 = 4;
/// Linux `sockaddr_un.sun_path` is 108 bytes including the trailing NUL.
#[cfg(target_os = "linux")]
const MAX_UNIX_SOCKET_PATH_LEN: usize = 107;

fn validate_instance_name(name: &str) -> Result<(), PlatformError> {
    if name.is_empty() {
        return Err(PlatformError::invalid_input(
            "single_instance",
            "instance name must not be empty",
        ));
    }
    if name.len() > MAX_INSTANCE_NAME_LEN {
        return Err(PlatformError::invalid_input(
            "single_instance",
            format!("instance name must be at most {MAX_INSTANCE_NAME_LEN} bytes"),
        ));
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || ch == '\\' || ch == '/')
    {
        return Err(PlatformError::invalid_input(
            "single_instance",
            "instance name must not contain control characters, `\\` or `/`",
        ));
    }
    Ok(())
}

fn validate_payload(payload: &[u8]) -> Result<(), PlatformError> {
    if payload.len() > MAX_ACTIVATION_PAYLOAD {
        return Err(PlatformError::invalid_input(
            "single_instance_activation",
            format!("activation payload must be at most {MAX_ACTIVATION_PAYLOAD} bytes"),
        ));
    }
    Ok(())
}

fn instance_hash(name: &str) -> u64 {
    // 64-bit FNV-1a keeps temp file names short and deterministic without
    // exposing arbitrary user input in filesystem paths.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn instance_paths(name: &str) -> (PathBuf, PathBuf) {
    let directory = std::env::temp_dir();
    let prefix = format!("trel-si-{:016x}", instance_hash(name));
    (
        directory.join(format!("{prefix}.lock")),
        directory.join(format!("{prefix}.sock")),
    )
}

/// Returns the lock-file path used for `name`, after validating `name`.
pub fn lock_file_path(name: &str) -> Result<PathBuf, PlatformError> {
    validate_instance_name(name)?;
    Ok(instance_paths(name).0)
}

/// Returns the Unix-socket path used for `name`, after validating `name`.
pub fn socket_path(name: &str) -> Result<PathBuf, PlatformError> {
    validate_instance_name(name)?;
    Ok(instance_paths(name).1)
}

#[cfg(any(target_os = "linux", test))]
fn encode_activation_frame(payload: &[u8]) -> Result<Vec<u8>, PlatformError> {
    validate_payload(payload)?;
    let mut frame = Vec::with_capacity(ACTIVATION_FRAME_HEADER_LEN + payload.len());
    frame.extend_from_slice(&ACTIVATION_FRAME_MAGIC.to_le_bytes());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

#[cfg(any(target_os = "linux", test))]
fn decode_activation_header(header: &[u8]) -> Result<usize, PlatformError> {
    if header.len() < ACTIVATION_FRAME_HEADER_LEN {
        return Err(PlatformError::invalid_input(
            "single_instance_activation",
            "activation frame header is truncated",
        ));
    }
    let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if magic != ACTIVATION_FRAME_MAGIC {
        return Err(PlatformError::invalid_input(
            "single_instance_activation",
            "activation frame magic does not match",
        ));
    }
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_ACTIVATION_PAYLOAD {
        return Err(PlatformError::invalid_input(
            "single_instance_activation",
            format!("activation frame exceeds {MAX_ACTIVATION_PAYLOAD} payload bytes"),
        ));
    }
    Ok(len)
}

#[cfg(test)]
fn decode_activation_frame(frame: &[u8]) -> Result<Vec<u8>, PlatformError> {
    let len = decode_activation_header(frame)?;
    if frame.len() != ACTIVATION_FRAME_HEADER_LEN + len {
        return Err(PlatformError::invalid_input(
            "single_instance_activation",
            "activation frame length does not match its header",
        ));
    }
    Ok(frame[ACTIVATION_FRAME_HEADER_LEN..].to_vec())
}

#[cfg(target_os = "linux")]
fn io_error(operation: &'static str, error: std::io::Error) -> PlatformError {
    PlatformError::from_io(operation, &error)
}

/// The primary-instance guard; dropping it releases the lock and socket.
#[derive(Debug)]
pub struct SingleInstance {
    #[cfg(target_os = "linux")]
    inner: linux::Instance,
    #[cfg(not(target_os = "linux"))]
    _private: (),
}

impl SingleInstance {
    /// Attempts to become the primary instance and starts the activation
    /// socket listener.
    ///
    /// Returns [`crate::ErrorKind::AlreadyRunning`] when another process (or
    /// guard in this process) already holds the flock for `name`.
    pub fn acquire(name: &str) -> Result<Self, PlatformError> {
        validate_instance_name(name)?;
        #[cfg(target_os = "linux")]
        {
            linux::Instance::acquire(name).map(|inner| Self { inner })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = name;
            Err(PlatformError::unsupported("single_instance"))
        }
    }

    /// Forwards an activation payload to the primary instance for `name`.
    ///
    /// Returns [`crate::ErrorKind::NotFound`] when no primary listener is
    /// reachable.
    pub fn forward_activation(name: &str, payload: &[u8]) -> Result<(), PlatformError> {
        validate_instance_name(name)?;
        validate_payload(payload)?;
        #[cfg(target_os = "linux")]
        {
            linux::forward_activation(name, payload)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (name, payload);
            Err(PlatformError::unsupported("single_instance_activation"))
        }
    }

    /// Alias for [`SingleInstance::forward_activation`] for parity with the
    /// macOS and Windows transport helpers.
    pub fn forward_activation_auto(name: &str, payload: &[u8]) -> Result<(), PlatformError> {
        Self::forward_activation(name, payload)
    }

    /// Removes and returns the oldest queued activation payload.
    pub fn try_recv_activation(&self) -> Option<Vec<u8>> {
        #[cfg(target_os = "linux")]
        {
            self.inner
                .events
                .lock()
                .ok()
                .and_then(|mut queue| queue.pop_front())
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    /// Removes and returns all queued activation payloads.
    pub fn drain_activations(&self) -> Vec<Vec<u8>> {
        #[cfg(target_os = "linux")]
        {
            self.inner
                .events
                .lock()
                .map(|mut queue| queue.drain(..).collect())
                .unwrap_or_default()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }
}

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    #[derive(Debug)]
    pub(super) struct Instance {
        _lock_file: File,
        socket_path: PathBuf,
        pub(super) events: Arc<Mutex<VecDeque<Vec<u8>>>>,
        stop: Arc<AtomicBool>,
        listener_thread: Option<JoinHandle<()>>,
    }

    impl Instance {
        pub(super) fn acquire(name: &str) -> Result<Self, PlatformError> {
            let (lock_path, sock_path) = instance_paths(name);
            if sock_path.as_os_str().as_bytes().len() > MAX_UNIX_SOCKET_PATH_LEN {
                return Err(PlatformError::unavailable(
                    "single_instance_listen",
                    "Unix socket path exceeds the Linux sun_path limit; set TMPDIR to a shorter directory",
                ));
            }

            let lock_file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&lock_path)
                .map_err(|error| io_error("single_instance_lock", error))?;

            loop {
                let rc = unsafe { flock(lock_file.as_raw_fd(), LOCK_EX | LOCK_NB) };
                if rc == 0 {
                    break;
                }
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if error.kind() == std::io::ErrorKind::WouldBlock {
                    return Err(PlatformError::already_running(
                        "single_instance",
                        format!("another instance is already running for `{name}`"),
                    ));
                }
                return Err(io_error("single_instance_lock", error));
            }

            // We hold the lock, so any existing socket is stale.
            match std::fs::remove_file(&sock_path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(io_error("single_instance_listen", error)),
            }

            let listener = UnixListener::bind(&sock_path)
                .map_err(|error| io_error("single_instance_listen", error))?;
            let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
            listener
                .set_nonblocking(true)
                .map_err(|error| io_error("single_instance_listen", error))?;

            let events = Arc::new(Mutex::new(VecDeque::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let thread_events = events.clone();
            let thread_stop = stop.clone();
            let (ready_tx, ready_rx) = mpsc::channel::<()>();
            let handle = std::thread::Builder::new()
                .name("trel-linux-activation".into())
                .spawn(move || {
                    let _ = ready_tx.send(());
                    while !thread_stop.load(Ordering::SeqCst) {
                        match listener.accept() {
                            Ok((mut stream, _addr)) => {
                                let _ = stream.set_read_timeout(Some(Duration::from_millis(
                                    u64::from(ACTIVATION_TIMEOUT_MS),
                                )));
                                if let Ok(payload) = read_activation_frame(&mut stream) {
                                    push_activation(&thread_events, payload);
                                }
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => std::thread::sleep(Duration::from_millis(20)),
                        }
                    }
                });
            let listener_thread = match handle {
                Ok(handle) => handle,
                Err(error) => {
                    let _ = std::fs::remove_file(&sock_path);
                    return Err(PlatformError::unavailable(
                        "single_instance_listener",
                        format!("failed to start activation listener thread: {error}"),
                    ));
                }
            };
            let _ = ready_rx.recv_timeout(Duration::from_millis(100));

            Ok(Self {
                _lock_file: lock_file,
                socket_path: sock_path,
                events,
                stop,
                listener_thread: Some(listener_thread),
            })
        }
    }

    impl Drop for Instance {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.listener_thread.take() {
                let _ = handle.join();
            }
            if self.socket_path.exists() {
                let _ = std::fs::remove_file(&self.socket_path);
            }
        }
    }

    fn push_activation(events: &Mutex<VecDeque<Vec<u8>>>, payload: Vec<u8>) {
        if let Ok(mut queue) = events.lock() {
            if queue.len() >= MAX_QUEUED_ACTIVATIONS {
                queue.pop_front();
            }
            queue.push_back(payload);
        }
    }

    fn read_activation_frame(stream: &mut UnixStream) -> std::io::Result<Vec<u8>> {
        let mut header = [0u8; ACTIVATION_FRAME_HEADER_LEN];
        stream.read_exact(&mut header)?;
        let len = decode_activation_header(&header).map_err(|error| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, error.message().to_string())
        })?;
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload)?;
        Ok(payload)
    }

    pub(super) fn forward_activation(name: &str, payload: &[u8]) -> Result<(), PlatformError> {
        let sock_path = socket_path(name)?;
        let frame = encode_activation_frame(payload)?;
        let mut stream = match UnixStream::connect(&sock_path) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Err(PlatformError::not_found(
                    "single_instance_activation",
                    format!("no running primary instance found for `{name}`"),
                ));
            }
            Err(error) => return Err(io_error("single_instance_activation", error)),
        };
        stream
            .set_write_timeout(Some(Duration::from_millis(u64::from(
                ACTIVATION_TIMEOUT_MS,
            ))))
            .map_err(|error| io_error("single_instance_activation", error))?;
        stream.write_all(&frame).map_err(|error| {
            if matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) {
                PlatformError::unavailable(
                    "single_instance_activation",
                    "timed out sending activation payload",
                )
            } else {
                io_error("single_instance_activation", error)
            }
        })?;
        stream
            .flush()
            .map_err(|error| io_error("single_instance_activation", error))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn validation_rejects_bad_names_and_payloads() {
        for name in ["", "bad\\name", "bad/name", "bad\nname", "bad\0name"] {
            let error = SingleInstance::acquire(name).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput, "name {name:?}");
            assert_eq!(
                socket_path(name).unwrap_err().kind(),
                &ErrorKind::InvalidInput
            );
            assert_eq!(
                lock_file_path(name).unwrap_err().kind(),
                &ErrorKind::InvalidInput
            );
        }
        let long = "a".repeat(MAX_INSTANCE_NAME_LEN + 1);
        assert_eq!(
            SingleInstance::acquire(&long).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let oversized = vec![0u8; MAX_ACTIVATION_PAYLOAD + 1];
        let error = SingleInstance::forward_activation("valid", &oversized).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[test]
    fn paths_are_deterministic_and_validated() {
        let first = lock_file_path("my-app").unwrap();
        let second = lock_file_path("my-app").unwrap();
        assert_eq!(first, second);
        assert_ne!(
            socket_path("my-app").unwrap(),
            socket_path("my-other-app").unwrap()
        );
        assert!(first.is_absolute());
        assert!(first
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".lock")));
        assert!(socket_path("my-app")
            .unwrap()
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".sock")));
        assert_eq!(
            lock_file_path("").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn activation_frame_roundtrip_and_errors() {
        let frame = encode_activation_frame(b"hello").unwrap();
        assert_eq!(frame.len(), ACTIVATION_FRAME_HEADER_LEN + 5);
        assert_eq!(decode_activation_frame(&frame).unwrap(), b"hello");

        let empty = encode_activation_frame(b"").unwrap();
        assert_eq!(empty.len(), ACTIVATION_FRAME_HEADER_LEN);
        assert_eq!(decode_activation_frame(&empty).unwrap(), Vec::<u8>::new());

        let max_payload = vec![7u8; MAX_ACTIVATION_PAYLOAD];
        let frame = encode_activation_frame(&max_payload).unwrap();
        assert_eq!(frame.len(), MAX_ACTIVATION_FRAME_LEN);
        assert_eq!(decode_activation_frame(&frame).unwrap(), max_payload);

        let oversized = vec![0u8; MAX_ACTIVATION_PAYLOAD + 1];
        assert_eq!(
            encode_activation_frame(&oversized).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            decode_activation_frame(&frame[..ACTIVATION_FRAME_HEADER_LEN - 1])
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        let mut bad_magic = frame[..ACTIVATION_FRAME_HEADER_LEN].to_vec();
        bad_magic[0] ^= 0xFF;
        assert_eq!(
            decode_activation_frame(&bad_magic).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut too_long = frame[..ACTIVATION_FRAME_HEADER_LEN].to_vec();
        too_long[4..8].copy_from_slice(&((MAX_ACTIVATION_PAYLOAD + 1) as u32).to_le_bytes());
        assert_eq!(
            decode_activation_header(&too_long).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut trailing = frame.clone();
        trailing.push(0);
        assert_eq!(
            decode_activation_frame(&trailing).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn operations_are_unsupported_off_linux() {
        let error = SingleInstance::acquire("valid-name").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = SingleInstance::forward_activation("valid-name", b"x").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = SingleInstance::forward_activation_auto("valid-name", b"x").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        // Validation still runs before the platform check.
        let error = SingleInstance::acquire("").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(target_os = "linux")]
    mod linux_tests {
        use super::*;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{Duration, Instant};

        static NEXT_NAME: AtomicU64 = AtomicU64::new(0);

        fn unique_name(prefix: &str) -> String {
            let suffix = NEXT_NAME.fetch_add(1, Ordering::Relaxed);
            format!("{prefix}-{}-{suffix}", std::process::id())
        }

        /// Removes the lock and socket temp paths when the test finishes
        /// (including on panic).
        struct Cleanup {
            name: String,
        }

        impl Cleanup {
            fn new(name: &str) -> Self {
                Self {
                    name: name.to_string(),
                }
            }
        }

        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Ok(path) = lock_file_path(&self.name) {
                    let _ = std::fs::remove_file(path);
                }
                if let Ok(path) = socket_path(&self.name) {
                    let _ = std::fs::remove_file(path);
                }
            }
        }

        fn wait_for_activation(primary: &SingleInstance) -> Option<Vec<u8>> {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if let Some(payload) = primary.try_recv_activation() {
                    return Some(payload);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        }

        #[test]
        fn acquire_reacquire_and_forward_roundtrip() {
            let name = unique_name("roundtrip");
            let _cleanup = Cleanup::new(&name);
            let primary = SingleInstance::acquire(&name).expect("primary instance");
            let second = SingleInstance::acquire(&name).unwrap_err();
            assert_eq!(second.kind(), &ErrorKind::AlreadyRunning);
            assert!(primary.try_recv_activation().is_none());

            SingleInstance::forward_activation(&name, b"show-note").expect("forward activation");
            assert_eq!(wait_for_activation(&primary), Some(b"show-note".to_vec()));

            SingleInstance::forward_activation(&name, b"").expect("forward empty activation");
            assert_eq!(wait_for_activation(&primary), Some(Vec::new()));

            let missing = unique_name("missing");
            let error = SingleInstance::forward_activation(&missing, b"x").unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::NotFound);

            drop(primary);
            assert!(!socket_path(&name).unwrap().exists());
            let reacquired = SingleInstance::acquire(&name).expect("RAII release allows reacquire");
            SingleInstance::forward_activation(&name, b"again").expect("forward after reacquire");
            assert_eq!(wait_for_activation(&reacquired), Some(b"again".to_vec()));
            drop(reacquired);
            let error = SingleInstance::forward_activation(&name, b"late").unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::NotFound);
        }

        #[test]
        fn activation_queue_is_bounded() {
            let name = unique_name("bounded");
            let _cleanup = Cleanup::new(&name);
            let primary = SingleInstance::acquire(&name).expect("primary instance");
            let sent = MAX_QUEUED_ACTIVATIONS + 4;
            for index in 0..sent {
                let payload = format!("{index}");
                SingleInstance::forward_activation(&name, payload.as_bytes())
                    .expect("forward activation");
            }
            let deadline = Instant::now() + Duration::from_secs(3);
            let first = format!("{}", sent - MAX_QUEUED_ACTIVATIONS);
            let last = format!("{}", sent - 1);
            loop {
                let ready = primary
                    .inner
                    .events
                    .lock()
                    .map(|queue| {
                        queue.len() == MAX_QUEUED_ACTIVATIONS
                            && queue.front().map(Vec::as_slice) == Some(first.as_bytes())
                            && queue.back().map(Vec::as_slice) == Some(last.as_bytes())
                    })
                    .unwrap_or(false);
                if ready || Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let received = primary.drain_activations();
            assert_eq!(received.len(), MAX_QUEUED_ACTIVATIONS);
            assert_eq!(received.first().unwrap().as_slice(), first.as_bytes());
            assert_eq!(received.last().unwrap().as_slice(), last.as_bytes());
            drop(primary);
            assert!(!socket_path(&name).unwrap().exists());
        }
    }
}
