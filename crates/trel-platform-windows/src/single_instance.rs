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

#[cfg(any(windows, test))]
use crate::error::ErrorKind;
use crate::error::PlatformError;
#[cfg(windows)]
use std::collections::VecDeque;

/// Maximum accepted logical instance name length in bytes.
pub const MAX_INSTANCE_NAME_LEN: usize = 128;
/// Maximum activation payload size in bytes.
pub const MAX_ACTIVATION_PAYLOAD: usize = 32 * 1024;
/// Maximum number of queued activation payloads retained by a primary guard.
pub const MAX_QUEUED_ACTIVATIONS: usize = 32;

#[cfg(windows)]
const ACTIVATION_MAGIC: usize = 0x5452_454C;
#[cfg(windows)]
const ACTIVATION_TIMEOUT_MS: u32 = 2_000;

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
    #[cfg(not(windows))]
    _private: (),
}

#[cfg(windows)]
#[derive(Debug)]
struct InstanceState {
    queue: std::sync::Mutex<VecDeque<Vec<u8>>>,
}

impl SingleInstance {
    /// Attempts to become the primary instance for `name`.
    ///
    /// Returns [`ErrorKind::AlreadyRunning`] when another guard or process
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
            })
        }
        #[cfg(not(windows))]
        {
            let _ = name;
            Err(PlatformError::unsupported("single_instance"))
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
        if let Ok(mut queue) = state.queue.lock() {
            while queue.len() >= MAX_QUEUED_ACTIVATIONS {
                queue.pop_front();
            }
            queue.push_back(bytes);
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

    #[cfg(not(windows))]
    #[test]
    fn acquire_is_unsupported_off_windows() {
        let error = SingleInstance::acquire("valid-name").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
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
}
