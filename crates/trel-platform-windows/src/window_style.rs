//! Window z-order, taskbar and visibility helpers.
//!
//! These operations apply directly to a Win32 `HWND` with `SetWindowPos`,
//! `SetWindowLongPtrW` (`GWL_EXSTYLE`) and `ShowWindow`. They exist because
//! GPUI 0.3's `WindowOptions` does not expose always-on-top, skip-taskbar or
//! hide-on-blur flags; a host (or `trel-render-gpui`) can obtain the native
//! window handle via `raw-window-handle` and apply them here.
//!
//! On non-Windows targets every function validates its portable input first
//! and then returns [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Snapshot of the Win32 window style flags managed by this module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowStyleState {
    /// `WS_EX_TOPMOST` (`HWND_TOPMOST` z-order band).
    pub always_on_top: bool,
    /// `WS_EX_TOOLWINDOW` (hidden from the taskbar and Alt+Tab).
    pub skip_taskbar: bool,
    /// `IsWindowVisible` state.
    pub visible: bool,
}

/// Places the window in the topmost z-order band (`HWND_TOPMOST`) or returns
/// it to the normal band (`HWND_NOTOPMOST`) without moving, resizing or
/// activating it.
pub fn set_always_on_top(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_always_on_top", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };

        let hwnd = crate::win::sys_hwnd(window);
        let insert_after: HWND = if enabled {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        crate::win::check_bool("window_always_on_top", unsafe {
            SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        })
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_always_on_top"))
    }
}

/// Returns whether the window currently carries `WS_EX_TOPMOST`.
pub fn is_always_on_top(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_always_on_top_query", window)?;
    #[cfg(windows)]
    {
        Ok(query_ex_style(window) & WS_EX_TOPMOST != 0)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("window_always_on_top_query"))
    }
}

/// Hides the window from the taskbar and Alt+Tab by setting
/// `WS_EX_TOOLWINDOW` (clearing `WS_EX_APPWINDOW`), or restores taskbar
/// presence by clearing `WS_EX_TOOLWINDOW` and setting `WS_EX_APPWINDOW`.
/// Re-applies non-client frame metrics with `SWP_FRAMECHANGED`.
pub fn set_skip_taskbar(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_skip_taskbar", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        };

        let mut style = query_ex_style(window);
        if enabled {
            style = (style | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
        } else {
            style = (style & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW;
        }
        set_ex_style(window, style)?;
        let hwnd = crate::win::sys_hwnd(window);
        crate::win::check_bool("window_skip_taskbar", unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        })
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_skip_taskbar"))
    }
}

/// Returns whether the window currently carries `WS_EX_TOOLWINDOW`.
pub fn is_skip_taskbar(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_skip_taskbar_query", window)?;
    #[cfg(windows)]
    {
        Ok(query_ex_style(window) & WS_EX_TOOLWINDOW != 0)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("window_skip_taskbar_query"))
    }
}

/// Shows or hides the window with `ShowWindow(SW_SHOW)` / `ShowWindow(SW_HIDE)`.
pub fn set_window_visible(window: WindowHandle, visible: bool) -> Result<(), PlatformError> {
    validate_window("window_visibility", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, ShowWindow, SW_HIDE, SW_SHOW};

        let hwnd = crate::win::sys_hwnd(window);
        if unsafe { IsWindow(hwnd) } == 0 {
            return Err(PlatformError::win32(
                "window_visibility",
                crate::win::last_error(),
            ));
        }
        unsafe {
            ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = visible;
        Err(PlatformError::unsupported("window_visibility"))
    }
}

/// Returns the current `IsWindowVisible` state.
pub fn is_window_visible(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_visibility_query", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

        Ok(unsafe { IsWindowVisible(crate::win::sys_hwnd(window)) } != 0)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("window_visibility_query"))
    }
}

/// Queries all flags managed by this module in one call.
pub fn query_window_style(window: WindowHandle) -> Result<WindowStyleState, PlatformError> {
    validate_window("window_style_query", window)?;
    #[cfg(windows)]
    {
        Ok(WindowStyleState {
            always_on_top: is_always_on_top(window)?,
            skip_taskbar: is_skip_taskbar(window)?,
            visible: is_window_visible(window)?,
        })
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("window_style_query"))
    }
}

#[cfg(windows)]
const GWL_EXSTYLE: i32 = -20;
#[cfg(windows)]
const WS_EX_TOPMOST: u32 = 0x0000_0008;
#[cfg(windows)]
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
#[cfg(windows)]
const WS_EX_APPWINDOW: u32 = 0x0004_0000;

#[cfg(windows)]
fn query_ex_style(window: WindowHandle) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;

    let hwnd = crate::win::sys_hwnd(window);
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

#[cfg(windows)]
fn set_ex_style(window: WindowHandle, style: u32) -> Result<(), PlatformError> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;

    let hwnd = crate::win::sys_hwnd(window);
    crate::win::clear_last_error();
    let previous = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize) };
    if previous == 0 {
        let code = crate::win::last_error();
        if code != 0 {
            return Err(PlatformError::win32("window_ex_style", code));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn rejects_null_window_before_platform_call() {
        let null = WindowHandle::from_raw(0);
        for error in [
            set_always_on_top(null, true).unwrap_err(),
            is_always_on_top(null).unwrap_err(),
            set_skip_taskbar(null, true).unwrap_err(),
            is_skip_taskbar(null).unwrap_err(),
            set_window_visible(null, true).unwrap_err(),
            is_window_visible(null).unwrap_err(),
            query_window_style(null).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let handle = WindowHandle::from_raw(1);
        for error in [
            set_always_on_top(handle, true).unwrap_err(),
            is_always_on_top(handle).unwrap_err(),
            set_skip_taskbar(handle, true).unwrap_err(),
            is_skip_taskbar(handle).unwrap_err(),
            set_window_visible(handle, true).unwrap_err(),
            is_window_visible(handle).unwrap_err(),
            query_window_style(handle).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::Unsupported);
        }
    }

    #[cfg(windows)]
    #[test]
    fn applies_and_queries_flags_on_hidden_window() {
        let window = match crate::win::HiddenTestWindow::new() {
            Ok(window) => window,
            Err(_) => return,
        };
        let handle = window.handle();

        // Hidden windows created without WS_VISIBLE start hidden.
        assert!(!is_window_visible(handle).expect("query hidden visibility"));
        set_window_visible(handle, true).expect("show test window");
        assert!(is_window_visible(handle).expect("query visibility"));

        // Always-on-top toggles WS_EX_TOPMOST / HWND_TOPMOST. A visible
        // top-level window is required for the topmost band flag to apply.
        set_always_on_top(handle, true).expect("set topmost");
        assert!(is_always_on_top(handle).expect("query topmost"));
        set_always_on_top(handle, false).expect("clear topmost");
        assert!(!is_always_on_top(handle).expect("query topmost"));

        // Skip-taskbar toggles WS_EX_TOOLWINDOW / WS_EX_APPWINDOW.
        set_skip_taskbar(handle, true).expect("skip taskbar");
        assert!(is_skip_taskbar(handle).expect("query skip taskbar"));
        set_skip_taskbar(handle, false).expect("restore taskbar");
        assert!(!is_skip_taskbar(handle).expect("query skip taskbar"));

        let style = query_window_style(handle).expect("query style");
        assert!(!style.always_on_top);
        assert!(!style.skip_taskbar);
        assert!(style.visible);

        // Visibility toggles IsWindowVisible.
        set_window_visible(handle, false).expect("hide window");
        assert!(!is_window_visible(handle).expect("query visibility"));
        set_window_visible(handle, true).expect("show again");
        assert!(is_window_visible(handle).expect("query visibility"));
        set_window_visible(handle, false).expect("hide for cleanup");
    }
}
