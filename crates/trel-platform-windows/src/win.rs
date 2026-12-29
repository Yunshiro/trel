//! Internal Win32 helpers shared by the cfg(windows) implementations.

use crate::error::PlatformError;
use crate::window::WindowHandle;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, SetLastError, HANDLE};
use windows_sys::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_APPLICATION};

/// Converts a Rust string to a null-terminated UTF-16 vector.
pub(crate) fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copies `value` into a fixed-size UTF-16 buffer, truncating when needed and
/// always leaving a trailing null when the buffer is non-empty.
pub(crate) fn copy_to_fixed_wide(buffer: &mut [u16], value: &str) {
    if buffer.is_empty() {
        return;
    }
    let limit = buffer.len() - 1;
    for (slot, unit) in buffer.iter_mut().take(limit).zip(value.encode_utf16()) {
        *slot = unit;
    }
    buffer[limit] = 0;
}

/// Returns the raw `HWND` for a portable handle.
pub(crate) fn sys_hwnd(window: WindowHandle) -> windows_sys::Win32::Foundation::HWND {
    window.as_raw() as *mut core::ffi::c_void
}

/// Returns the `windows`-crate `HWND` for a portable handle.
pub(crate) fn win_hwnd(window: WindowHandle) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(window.as_raw() as *mut core::ffi::c_void)
}

/// Reads the thread's last Win32 error code.
pub(crate) fn last_error() -> u32 {
    unsafe { GetLastError() }
}

/// Clears the thread's last error before a call whose result is inspected with
/// `GetLastError`.
pub(crate) fn clear_last_error() {
    unsafe { SetLastError(0) };
}

/// Converts a Win32 `BOOL` failure into a [`PlatformError`].
pub(crate) fn check_bool(operation: &'static str, result: i32) -> Result<(), PlatformError> {
    if result == 0 {
        Err(PlatformError::win32(operation, last_error()))
    } else {
        Ok(())
    }
}

/// Closes a Win32 handle, returning a structured error when it fails.
pub(crate) fn close_handle(operation: &'static str, handle: HANDLE) -> Result<(), PlatformError> {
    check_bool(operation, unsafe { CloseHandle(handle) })
}

/// Maps a `windows`-crate error to the crate's structured error type.
pub(crate) fn map_windows_error(
    operation: &'static str,
    error: windows::core::Error,
) -> PlatformError {
    PlatformError::hresult(operation, error.code().0)
}

/// Loads the stock application icon used when a tray icon has no custom icon.
pub(crate) fn load_default_icon() -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }
}

/// Creates a hidden top-level window from the predefined `STATIC` class for
/// Win32 smoke tests. It does not require a message loop.
#[cfg(test)]
pub(crate) struct HiddenTestWindow {
    hwnd: windows_sys::Win32::Foundation::HWND,
}

#[cfg(test)]
impl HiddenTestWindow {
    pub(crate) fn new() -> Result<Self, PlatformError> {
        use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;
        let class = to_wide("STATIC");
        let title = to_wide("TrelPlatformTest");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(PlatformError::win32("create_test_window", last_error()));
        }
        Ok(Self { hwnd })
    }

    pub(crate) fn handle(&self) -> WindowHandle {
        WindowHandle::from(self.hwnd)
    }

    pub(crate) fn raw(&self) -> windows_sys::Win32::Foundation::HWND {
        self.hwnd
    }
}

#[cfg(test)]
impl Drop for HiddenTestWindow {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_helpers_append_and_truncate() {
        assert_eq!(to_wide("ab"), vec![b'a' as u16, b'b' as u16, 0]);
        let mut buffer = [0xFFFFu16; 4];
        copy_to_fixed_wide(&mut buffer, "abcdef");
        assert_eq!(buffer, [b'a' as u16, b'b' as u16, b'c' as u16, 0]);
        copy_to_fixed_wide(&mut [], "ignored");
    }
}
