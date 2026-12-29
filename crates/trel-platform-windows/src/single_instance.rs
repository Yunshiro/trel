//! Single-instance enforcement and activation forwarding.
//!
//! On Windows the primary instance owns a named mutex
//! (`Local\Trel.SingleInstance.<name>`) and a hidden top-level window. A second
//! process calls [`SingleInstance::forward_activation`], which sends a
//! `WM_COPYDATA` message to the primary window; the primary drains the payload
//! with [`SingleInstance::try_recv_activation`] or
//! [`SingleInstance::drain_activations`]. Dropping the guard destroys the
//! window and releases the mutex so the next launch can become primary.
//!
//! Activation payloads are untrusted local input: they are size-limited and
//! queued with a bounded capacity, and the receiver must validate their
//! contents. The primary must be pumping messages for cross-thread/cross-process
//! activation to be delivered before the send timeout.
//!
//! An optional named-pipe transport is available alongside the compatible
//! window-message API. [`NamedPipeActivationServer`] accepts framed activation
//! payloads over `\\.\pipe\Trel.SingleInstance.<name>` and
//! [`send_named_pipe_activation`] (or
//! [`SingleInstance::forward_pipe_activation`]) delivers them with a bounded
//! timeout. [`SingleInstance::acquire_with_pipe`] starts a background pipe
//! listener that feeds the same bounded queue as `WM_COPYDATA`, and
//! [`SingleInstance::forward_activation_auto`] tries the pipe first and falls
//! back to `WM_COPYDATA` for primaries created with [`SingleInstance::acquire`].
//! Named-pipe frames carry an 8-byte magic/length header and are capped at the
//! same 32 KiB payload limit. Pipes reject remote clients
//! (`PIPE_REJECT_REMOTE_CLIENTS`) but the payload remains untrusted local input.

#[cfg(any(windows, test))]
use crate::error::ErrorKind;
use crate::error::PlatformError;
#[cfg(windows)]
use std::collections::VecDeque;
use std::time::Duration;

/// Maximum accepted logical instance name length in bytes.
pub const MAX_INSTANCE_NAME_LEN: usize = 128;
/// Maximum activation payload size in bytes.
pub const MAX_ACTIVATION_PAYLOAD: usize = 32 * 1024;
/// Maximum number of queued activation payloads retained by a primary guard.
pub const MAX_QUEUED_ACTIVATIONS: usize = 32;

/// Default timeout for named-pipe activation connects, reads and forwards.
pub const PIPE_ACTIVATION_TIMEOUT_MS: u32 = 2_000;
/// Size of the magic + little-endian length header of a pipe activation frame.
pub const PIPE_FRAME_HEADER_LEN: usize = 8;
/// Maximum size of a complete pipe activation frame (header + payload).
pub const MAX_PIPE_FRAME_LEN: usize = PIPE_FRAME_HEADER_LEN + MAX_ACTIVATION_PAYLOAD;

#[cfg(windows)]
const ACTIVATION_MAGIC: usize = 0x5452_454C;
#[cfg(windows)]
const ACTIVATION_TIMEOUT_MS: u32 = 2_000;
#[cfg(any(windows, test))]
const PIPE_FRAME_MAGIC: u32 = 0x5452_454C;

/// Returns the named-pipe path used for `name`, after validating `name`.
pub fn named_pipe_path(name: &str) -> Result<String, PlatformError> {
    validate_instance_name(name)?;
    Ok(format!("\\\\.\\pipe\\Trel.SingleInstance.{name}"))
}

#[cfg(any(windows, test))]
fn encode_activation_frame(payload: &[u8]) -> Result<Vec<u8>, PlatformError> {
    validate_payload(payload)?;
    let mut frame = Vec::with_capacity(PIPE_FRAME_HEADER_LEN + payload.len());
    frame.extend_from_slice(&PIPE_FRAME_MAGIC.to_le_bytes());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

#[cfg(any(windows, test))]
fn decode_activation_header(header: &[u8]) -> Result<usize, PlatformError> {
    if header.len() < PIPE_FRAME_HEADER_LEN {
        return Err(PlatformError::invalid_input(
            "pipe_activation",
            "activation frame header is truncated",
        ));
    }
    let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if magic != PIPE_FRAME_MAGIC {
        return Err(PlatformError::invalid_input(
            "pipe_activation",
            "activation frame magic does not match",
        ));
    }
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_ACTIVATION_PAYLOAD {
        return Err(PlatformError::invalid_input(
            "pipe_activation",
            format!("activation frame exceeds {MAX_ACTIVATION_PAYLOAD} payload bytes"),
        ));
    }
    Ok(len)
}

#[cfg(any(windows, test))]
fn decode_activation_frame(frame: &[u8]) -> Result<Vec<u8>, PlatformError> {
    let len = decode_activation_header(frame)?;
    if frame.len() != PIPE_FRAME_HEADER_LEN + len {
        return Err(PlatformError::invalid_input(
            "pipe_activation",
            "activation frame length does not match its header",
        ));
    }
    Ok(frame[PIPE_FRAME_HEADER_LEN..].to_vec())
}

#[cfg(any(windows, test))]
fn duration_to_timeout_ms(timeout: Duration) -> u32 {
    u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX)
}

/// Accepts activation payloads over the optional single-instance named pipe.
///
/// `bind` creates the first listening pipe instance immediately, so a
/// concurrent client can connect before [`Self::accept_timeout`] is called.
/// Each `accept_timeout` waits at most `timeout` for a client, reads one
/// bounded frame and returns its payload. A timeout returns `Ok(None)` and
/// recycles the pipe instance for the next call; malformed or oversized frames
/// return [`crate::ErrorKind::InvalidInput`] (after closing that connection).
pub struct NamedPipeActivationServer {
    #[cfg(windows)]
    pipe_name: Vec<u16>,
    #[cfg(windows)]
    handle: Option<isize>,
    #[cfg(windows)]
    event: isize,
    #[cfg(windows)]
    connect: Option<Box<windows_sys::Win32::System::IO::OVERLAPPED>>,
    #[cfg(windows)]
    connected: bool,
    #[cfg(not(windows))]
    _private: (),
}

// SAFETY: the server exclusively owns its kernel pipe handle and overlapped
// connect buffer; moving it to another thread preserves exclusive access and
// Windows overlapped I/O has no thread affinity once submitted.
unsafe impl Send for NamedPipeActivationServer {}

impl std::fmt::Debug for NamedPipeActivationServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NamedPipeActivationServer")
            .finish_non_exhaustive()
    }
}

#[cfg(windows)]
mod pipe_win {
    use super::*;
    use crate::error::PlatformError;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_NO_DATA,
        ERROR_PIPE_CONNECTED, ERROR_SEM_TIMEOUT, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
        PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    const ERROR_BROKEN_PIPE: u32 = 109;
    const ERROR_PIPE_NOT_CONNECTED: u32 = 233;

    fn last_error() -> u32 {
        unsafe { GetLastError() }
    }

    fn close_raw(handle: HANDLE) {
        if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }

    fn create_pipe_instance(pipe_name: &[u16]) -> Result<HANDLE, PlatformError> {
        let handle = unsafe {
            CreateNamedPipeW(
                pipe_name.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                MAX_PIPE_FRAME_LEN as u32,
                MAX_PIPE_FRAME_LEN as u32,
                0,
                std::ptr::null(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(PlatformError::win32("named_pipe_bind", last_error()));
        }
        Ok(handle)
    }

    fn cancel_and_drain(handle: HANDLE, overlapped: &OVERLAPPED) {
        unsafe {
            let _ = CancelIoEx(handle, overlapped);
            let mut transferred = 0u32;
            let _ = GetOverlappedResult(handle, overlapped, &mut transferred, 1);
        }
    }

    fn read_some(
        handle: HANDLE,
        event: HANDLE,
        buffer: &mut [u8],
        timeout_ms: u32,
    ) -> Result<Option<usize>, PlatformError> {
        if buffer.is_empty() {
            return Ok(Some(0));
        }
        unsafe {
            let _ = ResetEvent(event);
        }
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event;
        let mut read = 0u32;
        let len = buffer.len().min(u32::MAX as usize) as u32;
        let ok = unsafe { ReadFile(handle, buffer.as_mut_ptr(), len, &mut read, &mut overlapped) };
        if ok != 0 {
            return Ok(Some(read as usize));
        }
        let code = last_error();
        if code != ERROR_IO_PENDING {
            if code == ERROR_BROKEN_PIPE || code == ERROR_PIPE_NOT_CONNECTED {
                return Ok(Some(0));
            }
            return Err(PlatformError::win32("named_pipe_read", code));
        }
        let wait = unsafe { WaitForSingleObject(event, timeout_ms) };
        if wait == WAIT_OBJECT_0 {
            let mut transferred = 0u32;
            let completed =
                unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, 0) };
            if completed == 0 {
                let code = last_error();
                if code == ERROR_BROKEN_PIPE || code == ERROR_PIPE_NOT_CONNECTED {
                    return Ok(Some(0));
                }
                return Err(PlatformError::win32("named_pipe_read", code));
            }
            Ok(Some(transferred as usize))
        } else if wait == WAIT_TIMEOUT {
            cancel_and_drain(handle, &overlapped);
            Ok(None)
        } else {
            let code = last_error();
            cancel_and_drain(handle, &overlapped);
            Err(PlatformError::win32("named_pipe_read_wait", code))
        }
    }

    fn read_payload(
        handle: HANDLE,
        event: HANDLE,
        timeout: Duration,
    ) -> Result<Vec<u8>, PlatformError> {
        let deadline = std::time::Instant::now() + timeout;
        let mut frame = Vec::with_capacity(PIPE_FRAME_HEADER_LEN);
        let mut expected: Option<usize> = None;
        loop {
            let target = expected.unwrap_or(PIPE_FRAME_HEADER_LEN);
            if frame.len() >= target {
                if expected.is_none() {
                    let payload_len = decode_activation_header(&frame)?;
                    expected = Some(PIPE_FRAME_HEADER_LEN + payload_len);
                    continue;
                }
                break;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(PlatformError::new(
                    ErrorKind::Unavailable,
                    "named_pipe_read",
                    "timed out waiting for activation payload",
                ));
            }
            let remaining_ms = duration_to_timeout_ms(remaining).max(1);
            let old_len = frame.len();
            let want = target - old_len;
            frame.resize(target, 0);
            match read_some(
                handle,
                event,
                &mut frame[old_len..old_len + want],
                remaining_ms,
            )? {
                Some(0) => {
                    frame.truncate(old_len);
                    return Err(PlatformError::new(
                        ErrorKind::Unavailable,
                        "named_pipe_read",
                        "client disconnected before sending a complete activation frame",
                    ));
                }
                Some(read) => frame.truncate(old_len + read),
                None => {
                    frame.truncate(old_len);
                    return Err(PlatformError::new(
                        ErrorKind::Unavailable,
                        "named_pipe_read",
                        "timed out waiting for activation payload",
                    ));
                }
            }
        }
        decode_activation_frame(&frame)
    }

    fn arm_connect(
        handle: HANDLE,
        event: HANDLE,
    ) -> Result<(Option<Box<OVERLAPPED>>, bool), PlatformError> {
        for _ in 0..2 {
            unsafe {
                let _ = ResetEvent(event);
            }
            let mut overlapped: Box<OVERLAPPED> = Box::new(unsafe { std::mem::zeroed() });
            overlapped.hEvent = event;
            let connected = unsafe { ConnectNamedPipe(handle, &mut *overlapped) };
            if connected != 0 {
                return Ok((None, true));
            }
            let code = last_error();
            if code == ERROR_IO_PENDING {
                return Ok((Some(overlapped), false));
            }
            if code == ERROR_PIPE_CONNECTED {
                return Ok((None, true));
            }
            if code == ERROR_NO_DATA {
                // A previous client connected and closed before we accepted.
                // Disconnect and re-arm once.
                if unsafe { DisconnectNamedPipe(handle) } != 0 {
                    continue;
                }
                return Err(PlatformError::win32("named_pipe_disconnect", last_error()));
            }
            return Err(PlatformError::win32("named_pipe_connect", code));
        }
        Err(PlatformError::new(
            ErrorKind::Unavailable,
            "named_pipe_connect",
            "client disconnected before the pipe connection could be accepted",
        ))
    }

    pub(super) fn bind_server(name: &str) -> Result<NamedPipeActivationServer, PlatformError> {
        let path = named_pipe_path(name)?;
        let pipe_name = crate::win::to_wide(&path);
        let handle = create_pipe_instance(&pipe_name)?;
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            let code = last_error();
            close_raw(handle);
            return Err(PlatformError::win32("named_pipe_event", code));
        }
        // Arm ConnectNamedPipe immediately so a client can connect even
        // before the first `accept_timeout` call.
        let (connect, connected) = match arm_connect(handle, event) {
            Ok(state) => state,
            Err(error) => {
                close_raw(handle);
                close_raw(event);
                return Err(error);
            }
        };
        Ok(NamedPipeActivationServer {
            pipe_name,
            handle: Some(handle as isize),
            event: event as isize,
            connect,
            connected,
        })
    }

    fn reset_handle(server: &mut NamedPipeActivationServer) {
        server.connect = None;
        server.connected = false;
        if let Some(handle) = server.handle.take() {
            close_raw(handle as HANDLE);
        }
    }

    fn ensure_listening(server: &mut NamedPipeActivationServer) -> Result<(), PlatformError> {
        let handle = if let Some(handle) = server.handle {
            handle as HANDLE
        } else {
            let handle = create_pipe_instance(&server.pipe_name)?;
            server.handle = Some(handle as isize);
            handle
        };
        let event = server.event as HANDLE;
        if !server.connected && server.connect.is_none() {
            let (connect, connected) = arm_connect(handle, event)?;
            server.connect = connect;
            server.connected = connected;
        }
        Ok(())
    }

    fn finish_connection(server: &mut NamedPipeActivationServer) {
        let handle = match server.handle {
            Some(handle) => handle as HANDLE,
            None => return,
        };
        if unsafe { DisconnectNamedPipe(handle) } == 0 {
            let _ = last_error();
            reset_handle(server);
            return;
        }
        match arm_connect(handle, server.event as HANDLE) {
            Ok((connect, connected)) => {
                server.connect = connect;
                server.connected = connected;
            }
            Err(_) => reset_handle(server),
        }
    }

    pub(super) fn accept_timeout(
        server: &mut NamedPipeActivationServer,
        timeout: Duration,
    ) -> Result<Option<Vec<u8>>, PlatformError> {
        let timeout_ms = duration_to_timeout_ms(timeout);
        if let Err(error) = ensure_listening(server) {
            reset_handle(server);
            return Err(error);
        }
        let handle = server.handle.expect("pipe handle initialized") as HANDLE;
        let event = server.event as HANDLE;
        if !server.connected {
            let wait = unsafe { WaitForSingleObject(event, timeout_ms) };
            if wait == WAIT_TIMEOUT {
                return Ok(None);
            }
            if wait != WAIT_OBJECT_0 {
                let code = last_error();
                reset_handle(server);
                return Err(PlatformError::win32("named_pipe_connect_wait", code));
            }
            let overlapped = match server.connect.take() {
                Some(overlapped) => overlapped,
                None => {
                    // Completed synchronously after arming; verify state.
                    if !server.connected {
                        reset_handle(server);
                        return Err(PlatformError::win32(
                            "named_pipe_connect",
                            crate::win::last_error(),
                        ));
                    }
                    Box::new(unsafe { std::mem::zeroed() })
                }
            };
            let mut transferred = 0u32;
            let completed =
                unsafe { GetOverlappedResult(handle, &*overlapped, &mut transferred, 0) };
            if completed == 0 {
                let code = last_error();
                reset_handle(server);
                return Err(PlatformError::win32("named_pipe_connect", code));
            }
            server.connected = true;
        }
        match read_payload(handle, event, timeout) {
            Ok(payload) => {
                finish_connection(server);
                Ok(Some(payload))
            }
            Err(error) => {
                finish_connection(server);
                Err(error)
            }
        }
    }

    pub(super) fn send(name: &str, payload: &[u8], timeout: Duration) -> Result<(), PlatformError> {
        let frame = encode_activation_frame(payload)?;
        let path = named_pipe_path(name)?;
        let pipe_name = crate::win::to_wide(&path);
        let timeout_ms = duration_to_timeout_ms(timeout);
        let waited = unsafe { WaitNamedPipeW(pipe_name.as_ptr(), timeout_ms) };
        if waited == 0 {
            let code = last_error();
            return match code {
                ERROR_FILE_NOT_FOUND => Err(PlatformError::new(
                    ErrorKind::NotFound,
                    "named_pipe_activation",
                    format!("no running named-pipe server found for `{name}`"),
                )),
                ERROR_SEM_TIMEOUT => Err(PlatformError::new(
                    ErrorKind::Unavailable,
                    "named_pipe_activation",
                    format!("timed out waiting for the named-pipe server for `{name}`"),
                )),
                _ => Err(PlatformError::win32("named_pipe_wait", code)),
            };
        }
        let handle = unsafe {
            CreateFileW(
                pipe_name.as_ptr(),
                GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            let code = last_error();
            if code == ERROR_FILE_NOT_FOUND {
                return Err(PlatformError::new(
                    ErrorKind::NotFound,
                    "named_pipe_activation",
                    format!("no running named-pipe server found for `{name}`"),
                ));
            }
            return Err(PlatformError::win32("named_pipe_open", code));
        }
        let mut written_total = 0usize;
        while written_total < frame.len() {
            let mut written = 0u32;
            let remaining = &frame[written_total..];
            let ok = unsafe {
                WriteFile(
                    handle,
                    remaining.as_ptr(),
                    remaining.len() as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || written == 0 {
                let code = last_error();
                close_raw(handle);
                return Err(PlatformError::win32("named_pipe_write", code));
            }
            written_total += written as usize;
        }
        close_raw(handle);
        Ok(())
    }

    pub(super) fn drop_server(server: &mut NamedPipeActivationServer) {
        if let (Some(handle), Some(overlapped)) = (server.handle, server.connect.take()) {
            cancel_and_drain(handle as HANDLE, &overlapped);
        }
        if let Some(handle) = server.handle.take() {
            close_raw(handle as HANDLE);
        }
        let event = server.event as HANDLE;
        if !event.is_null() {
            close_raw(event);
        }
        server.event = 0;
    }
}

impl NamedPipeActivationServer {
    /// Binds the first pipe instance for `name` (validated like instance names).
    pub fn bind(name: &str) -> Result<Self, PlatformError> {
        validate_instance_name(name)?;
        #[cfg(windows)]
        {
            pipe_win::bind_server(name)
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("named_pipe_server"))
        }
    }

    /// Waits up to `timeout` for one activation payload.
    ///
    /// Returns `Ok(None)` when no client connected in time. Payloads are
    /// bounded to [`MAX_ACTIVATION_PAYLOAD`]; malformed frames return
    /// [`crate::ErrorKind::InvalidInput`].
    pub fn accept_timeout(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, PlatformError> {
        #[cfg(windows)]
        {
            pipe_win::accept_timeout(self, timeout)
        }
        #[cfg(not(windows))]
        {
            let _ = timeout;
            let _ = self;
            Err(PlatformError::unsupported("named_pipe_server"))
        }
    }
}

#[cfg(windows)]
impl Drop for NamedPipeActivationServer {
    fn drop(&mut self) {
        pipe_win::drop_server(self);
    }
}

/// Forwards an activation payload through the named-pipe transport.
///
/// The timeout bounds both waiting for the pipe and the write. Returns
/// [`crate::ErrorKind::NotFound`] when no server is listening for `name`.
pub fn send_named_pipe_activation(
    name: &str,
    payload: &[u8],
    timeout: Duration,
) -> Result<(), PlatformError> {
    validate_instance_name(name)?;
    validate_payload(payload)?;
    #[cfg(windows)]
    {
        pipe_win::send(name, payload, timeout)
    }
    #[cfg(not(windows))]
    {
        let _ = timeout;
        Err(PlatformError::unsupported("named_pipe_activation"))
    }
}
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
            "single_instance",
            format!("activation payload exceeds {MAX_ACTIVATION_PAYLOAD} bytes"),
        ));
    }
    Ok(())
}

/// A primary-instance guard. Dropping it releases the mutex and destroys the
/// activation window.
#[derive(Debug)]
pub struct SingleInstance {
    #[cfg(windows)]
    mutex: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    window: windows_sys::Win32::Foundation::HWND,
    #[cfg(windows)]
    state: std::sync::Arc<InstanceState>,
    #[cfg(windows)]
    class_name: Vec<u16>,
    #[cfg(windows)]
    class_registered: bool,
    #[cfg(windows)]
    pipe_thread: Option<PipeServerThread>,
    #[cfg(not(windows))]
    _private: (),
}

#[cfg(windows)]
#[derive(Debug)]
struct InstanceState {
    queue: std::sync::Mutex<VecDeque<Vec<u8>>>,
}

#[cfg(windows)]
#[derive(Debug)]
struct PipeServerThread {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
fn push_activation(state: &InstanceState, bytes: Vec<u8>) -> bool {
    if let Ok(mut queue) = state.queue.lock() {
        while queue.len() >= MAX_QUEUED_ACTIVATIONS {
            queue.pop_front();
        }
        queue.push_back(bytes);
        true
    } else {
        false
    }
}

impl SingleInstance {
    /// Attempts to become the primary instance for `name`.
    ///
    /// Returns [`crate::ErrorKind::AlreadyRunning`] when another guard or process
    /// already owns the named mutex.
    pub fn acquire(name: &str) -> Result<Self, PlatformError> {
        validate_instance_name(name)?;
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{
                GetLastError, ERROR_ALREADY_EXISTS, ERROR_CLASS_ALREADY_EXISTS,
            };
            use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows_sys::Win32::System::Threading::CreateMutexW;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, LoadCursorW, RegisterClassExW, SetWindowLongPtrW, GWLP_USERDATA,
                IDC_ARROW, WNDCLASSEXW,
            };

            let mutex_name = format!("Local\\Trel.SingleInstance.{name}");
            let mutex_wide = crate::win::to_wide(&mutex_name);
            crate::win::clear_last_error();
            let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_wide.as_ptr()) };
            if mutex.is_null() {
                return Err(PlatformError::win32(
                    "single_instance_mutex",
                    crate::win::last_error(),
                ));
            }
            if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                let _ = crate::win::close_handle("single_instance_mutex", mutex);
                return Err(PlatformError::new(
                    ErrorKind::AlreadyRunning,
                    "single_instance",
                    format!("another instance is already running for `{name}`"),
                ));
            }

            let class_name = class_name_for(name);
            let class_wide = crate::win::to_wide(&class_name);
            let title_wide = crate::win::to_wide(&mutex_name);
            let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let cursor = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) };
            let window_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(instance_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: cursor,
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_wide.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            crate::win::clear_last_error();
            let atom = unsafe { RegisterClassExW(&window_class) };
            let class_registered = if atom == 0 {
                let code = unsafe { GetLastError() };
                if code != ERROR_CLASS_ALREADY_EXISTS {
                    let _ = crate::win::close_handle("single_instance_mutex", mutex);
                    return Err(PlatformError::win32("single_instance_class", code));
                }
                false
            } else {
                true
            };
            let window = unsafe {
                CreateWindowExW(
                    0,
                    class_wide.as_ptr(),
                    title_wide.as_ptr(),
                    0,
                    0,
                    0,
                    1,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinstance,
                    std::ptr::null(),
                )
            };
            if window.is_null() {
                let code = crate::win::last_error();
                if class_registered {
                    unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                            class_wide.as_ptr(),
                            hinstance,
                        );
                    }
                }
                let _ = crate::win::close_handle("single_instance_mutex", mutex);
                return Err(PlatformError::win32("single_instance_window", code));
            }
            let state = std::sync::Arc::new(InstanceState {
                queue: std::sync::Mutex::new(VecDeque::new()),
            });
            unsafe {
                SetWindowLongPtrW(
                    window,
                    GWLP_USERDATA,
                    std::sync::Arc::as_ptr(&state) as isize,
                );
            }
            Ok(Self {
                mutex,
                window,
                state,
                class_name: class_wide,
                class_registered,
                pipe_thread: None,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = name;
            Err(PlatformError::unsupported("single_instance"))
        }
    }

    /// Attempts to become the primary instance and starts an optional
    /// named-pipe activation listener.
    ///
    /// The pipe listener feeds the same bounded activation queue as
    /// `WM_COPYDATA`, so [`Self::try_recv_activation`] and
    /// [`Self::drain_activations`] work unchanged. Drop stops and joins the
    /// listener thread before releasing the mutex. Use
    /// [`Self::forward_activation_auto`] (or [`Self::forward_pipe_activation`])
    /// from secondary launches; [`Self::forward_activation`] remains the
    /// compatible `WM_COPYDATA` path.
    pub fn acquire_with_pipe(name: &str) -> Result<Self, PlatformError> {
        validate_instance_name(name)?;
        #[cfg(windows)]
        {
            use std::sync::atomic::{AtomicBool, Ordering};
            use std::sync::Arc;

            let mut guard = Self::acquire(name)?;
            let server = NamedPipeActivationServer::bind(name)?;
            let state = guard.state.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let thread_stop = stop.clone();
            let join = std::thread::Builder::new()
                .name("trel-pipe-activation".into())
                .spawn(move || {
                    let mut server = server;
                    let slice = Duration::from_millis(50);
                    let mut errors = 0u32;
                    while !thread_stop.load(Ordering::SeqCst) {
                        match server.accept_timeout(slice) {
                            Ok(Some(payload)) => {
                                errors = 0;
                                let _ = push_activation(&state, payload);
                            }
                            Ok(None) => {}
                            Err(_) => {
                                errors = errors.saturating_add(1);
                                if errors > 4 {
                                    std::thread::sleep(Duration::from_millis(25));
                                }
                            }
                        }
                    }
                })
                .map_err(|error| {
                    PlatformError::new(
                        ErrorKind::Unavailable,
                        "single_instance_pipe",
                        format!("failed to start named-pipe listener thread: {error}"),
                    )
                })?;
            guard.pipe_thread = Some(PipeServerThread {
                stop,
                join: Some(join),
            });
            Ok(guard)
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("single_instance_pipe"))
        }
    }

    /// Forwards an activation payload to the primary instance for `name`.
    pub fn forward_activation(name: &str, payload: &[u8]) -> Result<(), PlatformError> {
        validate_instance_name(name)?;
        validate_payload(payload)?;
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_COPYDATA,
            };
            let class_wide = crate::win::to_wide(&class_name_for(name));
            let title = crate::win::to_wide(&format!("Local\\Trel.SingleInstance.{name}"));
            let window = unsafe { FindWindowW(class_wide.as_ptr(), title.as_ptr()) };
            if window.is_null() {
                return Err(PlatformError::new(
                    ErrorKind::NotFound,
                    "single_instance_activation",
                    format!("no running primary instance window found for `{name}`"),
                ));
            }
            let data = COPYDATASTRUCT {
                dwData: ACTIVATION_MAGIC,
                cbData: payload.len() as u32,
                lpData: payload.as_ptr() as *mut core::ffi::c_void,
            };
            let mut result: usize = 0;
            let ok = unsafe {
                SendMessageTimeoutW(
                    window,
                    WM_COPYDATA,
                    0,
                    (&data as *const COPYDATASTRUCT) as isize,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    ACTIVATION_TIMEOUT_MS,
                    &mut result,
                )
            };
            if ok == 0 {
                let code = crate::win::last_error();
                if code == 0 {
                    return Err(PlatformError::new(
                        ErrorKind::Unavailable,
                        "single_instance_activation",
                        "the primary instance did not process the activation message",
                    ));
                }
                return Err(PlatformError::win32("single_instance_activation", code));
            }
            if result == 0 {
                return Err(PlatformError::new(
                    ErrorKind::Unavailable,
                    "single_instance_activation",
                    "the primary instance rejected the activation payload",
                ));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (name, payload);
            Err(PlatformError::unsupported("single_instance_activation"))
        }
    }

    /// Forwards an activation payload to a primary created with
    /// [`Self::acquire_with_pipe`] over the named pipe.
    ///
    /// Uses the default [`PIPE_ACTIVATION_TIMEOUT_MS`] timeout. Returns
    /// [`crate::ErrorKind::NotFound`] when no pipe server is listening; use
    /// [`Self::forward_activation_auto`] to fall back to `WM_COPYDATA`.
    pub fn forward_pipe_activation(name: &str, payload: &[u8]) -> Result<(), PlatformError> {
        validate_instance_name(name)?;
        validate_payload(payload)?;
        #[cfg(windows)]
        {
            send_named_pipe_activation(
                name,
                payload,
                Duration::from_millis(PIPE_ACTIVATION_TIMEOUT_MS as u64),
            )
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("single_instance_activation"))
        }
    }

    /// Forwards an activation payload, preferring the named pipe and falling
    /// back to the compatible `WM_COPYDATA` window message.
    ///
    /// This works with primaries created by either [`Self::acquire`] or
    /// [`Self::acquire_with_pipe`]; if the pipe is unavailable it calls
    /// [`Self::forward_activation`].
    pub fn forward_activation_auto(name: &str, payload: &[u8]) -> Result<(), PlatformError> {
        validate_instance_name(name)?;
        validate_payload(payload)?;
        #[cfg(windows)]
        {
            let pipe_result = send_named_pipe_activation(
                name,
                payload,
                Duration::from_millis(PIPE_ACTIVATION_TIMEOUT_MS as u64),
            );
            match pipe_result {
                Ok(()) => Ok(()),
                Err(_) => Self::forward_activation(name, payload),
            }
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("single_instance_activation"))
        }
    }

    /// Removes and returns the oldest queued activation payload.
    pub fn try_recv_activation(&self) -> Option<Vec<u8>> {
        #[cfg(windows)]
        {
            self.state
                .queue
                .lock()
                .ok()
                .and_then(|mut queue| queue.pop_front())
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Removes and returns all queued activation payloads.
    pub fn drain_activations(&self) -> Vec<Vec<u8>> {
        #[cfg(windows)]
        {
            self.state
                .queue
                .lock()
                .map(|mut queue| queue.drain(..).collect())
                .unwrap_or_default()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }
}

#[cfg(windows)]
fn class_name_for(name: &str) -> String {
    // 64-bit FNV-1a keeps the Win32 class name short and deterministic across
    // processes without exposing arbitrary user input in the atom table.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("TrelSingleInstance_{hash:016x}")
}

#[cfg(windows)]
unsafe extern "system" fn instance_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetWindowLongPtrW, GWLP_USERDATA, WM_COPYDATA,
    };
    if msg == WM_COPYDATA {
        if lparam == 0 {
            return 0;
        }
        let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
        if data.dwData != ACTIVATION_MAGIC
            || data.cbData as usize > MAX_ACTIVATION_PAYLOAD
            || (data.cbData != 0 && data.lpData.is_null())
        {
            return 0;
        }
        let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const InstanceState };
        if state_ptr.is_null() {
            return 0;
        }
        let bytes = if data.cbData == 0 {
            Vec::new()
        } else {
            unsafe {
                std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize).to_vec()
            }
        };
        let state = unsafe { &*state_ptr };
        if push_activation(state, bytes) {
            return 1;
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(windows)]
impl Drop for SingleInstance {
    fn drop(&mut self) {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, SetWindowLongPtrW, UnregisterClassW, GWLP_USERDATA,
        };
        if let Some(thread) = self.pipe_thread.take() {
            thread.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(join) = thread.join {
                let _ = join.join();
            }
        }
        if !self.window.is_null() {
            unsafe {
                SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
                DestroyWindow(self.window);
            }
        }
        if self.class_registered {
            let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
            unsafe {
                UnregisterClassW(self.class_name.as_ptr(), hinstance);
            }
        }
        if !self.mutex.is_null() {
            let _ = crate::win::close_handle("single_instance_mutex", self.mutex);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::sync::atomic::{AtomicU64, Ordering};

    #[cfg(windows)]
    static NEXT_NAME: AtomicU64 = AtomicU64::new(0);

    #[cfg(windows)]
    fn unique_name(prefix: &str) -> String {
        let suffix = NEXT_NAME.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{}-{suffix}", std::process::id())
    }

    #[test]
    fn validation_rejects_bad_names_and_payloads() {
        for name in ["", "bad\\name", "bad/name", "bad\nname"] {
            let error = SingleInstance::acquire(name).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput, "name {name:?}");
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
    fn named_pipe_path_and_frame_helpers_validate() {
        assert_eq!(
            named_pipe_path("my-app").unwrap(),
            "\\\\.\\pipe\\Trel.SingleInstance.my-app"
        );
        assert_eq!(
            named_pipe_path("").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            named_pipe_path("bad/name").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );

        let frame = encode_activation_frame(b"hello").unwrap();
        assert_eq!(frame.len(), PIPE_FRAME_HEADER_LEN + 5);
        assert_eq!(decode_activation_frame(&frame).unwrap(), b"hello");
        let empty = encode_activation_frame(b"").unwrap();
        assert_eq!(empty.len(), PIPE_FRAME_HEADER_LEN);
        assert_eq!(decode_activation_frame(&empty).unwrap(), Vec::<u8>::new());

        let max_payload = vec![7u8; MAX_ACTIVATION_PAYLOAD];
        let frame = encode_activation_frame(&max_payload).unwrap();
        assert_eq!(frame.len(), MAX_PIPE_FRAME_LEN);
        assert_eq!(decode_activation_frame(&frame).unwrap(), max_payload);

        let oversized = vec![0u8; MAX_ACTIVATION_PAYLOAD + 1];
        assert_eq!(
            encode_activation_frame(&oversized).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            decode_activation_frame(&frame[..PIPE_FRAME_HEADER_LEN - 1])
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        let mut bad_magic = frame[..PIPE_FRAME_HEADER_LEN].to_vec();
        bad_magic[0] ^= 0xFF;
        assert_eq!(
            decode_activation_frame(&bad_magic).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut too_long = frame[..PIPE_FRAME_HEADER_LEN].to_vec();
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
        assert_eq!(duration_to_timeout_ms(Duration::from_millis(25)), 25);
        assert_eq!(
            duration_to_timeout_ms(Duration::from_secs(60 * 60 * 24 * 365)),
            u32::MAX
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn acquire_is_unsupported_off_windows() {
        let error = SingleInstance::acquire("valid-name").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = SingleInstance::acquire_with_pipe("valid-name").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = SingleInstance::forward_pipe_activation("valid-name", b"x").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = SingleInstance::forward_activation_auto("valid-name", b"x").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = NamedPipeActivationServer::bind("valid-name").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = NamedPipeActivationServer::bind("").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        let error =
            send_named_pipe_activation("valid-name", b"x", Duration::from_millis(5)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = send_named_pipe_activation(
            "valid-name",
            &vec![0u8; MAX_ACTIVATION_PAYLOAD + 1],
            Duration::from_millis(5),
        )
        .unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(windows)]
    #[test]
    fn mutex_and_activation_roundtrip() {
        let name = unique_name("roundtrip");
        let primary = SingleInstance::acquire(&name).expect("primary instance");
        let second = SingleInstance::acquire(&name).unwrap_err();
        assert_eq!(second.kind(), &ErrorKind::AlreadyRunning);
        assert!(primary.try_recv_activation().is_none());

        SingleInstance::forward_activation(&name, b"show-note").expect("forward activation");
        SingleInstance::forward_activation(&name, b"").expect("forward empty activation");
        assert_eq!(
            primary.drain_activations(),
            vec![b"show-note".to_vec(), Vec::new()]
        );
        assert!(primary.try_recv_activation().is_none());

        let missing = unique_name("missing");
        let error = SingleInstance::forward_activation(&missing, b"x").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::NotFound);

        drop(primary);
        let reacquired = SingleInstance::acquire(&name).expect("RAII release allows reacquire");
        drop(reacquired);
    }

    #[cfg(windows)]
    #[test]
    fn activation_queue_is_bounded() {
        let name = unique_name("bounded");
        let primary = SingleInstance::acquire(&name).expect("primary instance");
        for index in 0..(MAX_QUEUED_ACTIVATIONS + 4) {
            let payload = format!("{index}");
            SingleInstance::forward_activation(&name, payload.as_bytes())
                .expect("forward activation");
        }
        let received = primary.drain_activations();
        assert_eq!(received.len(), MAX_QUEUED_ACTIVATIONS);
        assert_eq!(received.first().unwrap(), b"4");
        assert_eq!(
            received.last().unwrap(),
            format!("{}", MAX_QUEUED_ACTIVATIONS + 3).as_bytes()
        );
    }

    #[cfg(windows)]
    #[test]
    fn named_pipe_roundtrip_reuse_and_timeout() {
        let name = unique_name("pipe");
        let mut server = NamedPipeActivationServer::bind(&name).expect("bind pipe server");

        let client_name = name.clone();
        let client = std::thread::spawn(move || {
            send_named_pipe_activation(
                &client_name,
                b"first-payload",
                Duration::from_millis(PIPE_ACTIVATION_TIMEOUT_MS as u64),
            )
        });
        let received = server
            .accept_timeout(Duration::from_secs(2))
            .expect("accept first");
        assert_eq!(received, Some(b"first-payload".to_vec()));
        client.join().expect("client thread").expect("send first");

        // The same pipe handle is reused for a second client.
        let client_name = name.clone();
        let client = std::thread::spawn(move || {
            send_named_pipe_activation(
                &client_name,
                b"second",
                Duration::from_millis(PIPE_ACTIVATION_TIMEOUT_MS as u64),
            )
        });
        let received = server
            .accept_timeout(Duration::from_secs(2))
            .expect("accept second");
        assert_eq!(received, Some(b"second".to_vec()));
        client.join().expect("client thread").expect("send second");

        // A timeout returns None and recycles the handle for the next call.
        assert_eq!(
            server
                .accept_timeout(Duration::from_millis(30))
                .expect("timeout accept"),
            None
        );
        assert_eq!(
            server
                .accept_timeout(Duration::from_millis(20))
                .expect("second timeout accept"),
            None
        );
        assert_eq!(
            server
                .accept_timeout(Duration::from_millis(0))
                .expect("zero timeout accept"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn named_pipe_rejects_oversized_and_missing() {
        let name = unique_name("pipe-missing");
        let error = send_named_pipe_activation(&name, b"x", Duration::from_millis(50)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::NotFound);

        let oversized = vec![0u8; MAX_ACTIVATION_PAYLOAD + 1];
        let error =
            send_named_pipe_activation(&name, &oversized, Duration::from_millis(50)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(windows)]
    #[test]
    fn single_instance_pipe_roundtrip_and_window_fallback() {
        let name = unique_name("pipe-primary");
        let primary = SingleInstance::acquire_with_pipe(&name).expect("pipe primary");

        SingleInstance::forward_pipe_activation(&name, b"pipe-hello").expect("pipe send");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut received = None;
        while std::time::Instant::now() < deadline {
            if let Some(payload) = primary.try_recv_activation() {
                received = Some(payload);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(received, Some(b"pipe-hello".to_vec()));

        SingleInstance::forward_activation_auto(&name, b"auto-hello").expect("auto send");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut received = None;
        while std::time::Instant::now() < deadline {
            if let Some(payload) = primary.try_recv_activation() {
                received = Some(payload);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(received, Some(b"auto-hello".to_vec()));

        drop(primary);
        let error = SingleInstance::forward_pipe_activation(&name, b"late").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::NotFound);

        // A primary without a pipe still receives auto-forwarded payloads
        // through the compatible window-message path.
        let window_primary = SingleInstance::acquire(&name).expect("window primary");
        SingleInstance::forward_activation_auto(&name, b"window-fallback")
            .expect("auto fallback send");
        assert_eq!(
            window_primary.drain_activations(),
            vec![b"window-fallback".to_vec()]
        );
    }
}
