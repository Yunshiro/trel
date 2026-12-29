//! Window z-order, visibility and activation helpers.
//!
//! On macOS these operations apply to an `NSWindow` pointer passed as a
//! [`WindowHandle`]: always-on-top toggles between `NSFloatingWindowLevel`
//! and `NSNormalWindowLevel`, visibility uses `orderFrontRegardless` /
//! `orderOut:`, and hide-on-deactivate maps to `NSWindow.hidesOnDeactivate`.
//! AppKit window calls must run on the main thread; calls from other threads
//! return [`crate::ErrorKind::Unavailable`] instead of panicking.
//!
//! macOS has no per-window taskbar flag: Dock presence is an application-wide
//! activation policy owned by the host. [`set_skip_taskbar`] therefore returns
//! [`crate::ErrorKind::Unsupported`] on macOS, [`is_skip_taskbar`] reports
//! `false`, and [`WindowStyleState::skip_taskbar`] is always `false`.
//!
//! On non-macOS targets every function validates its portable input first and
//! then returns [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Snapshot of the window style flags managed by this module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowStyleState {
    /// Whether the window uses a floating-or-higher z-order level.
    pub always_on_top: bool,
    /// Always `false` on macOS (no per-window taskbar flag exists).
    pub skip_taskbar: bool,
    /// Whether the `NSWindow` is currently visible (`isVisible`).
    pub visible: bool,
}

#[cfg(target_os = "macos")]
fn ns_window(window: WindowHandle) -> &'static objc2_app_kit::NSWindow {
    // SAFETY: callers validate non-null and this crate treats the raw value as
    // an `NSWindow` pointer; the caller must keep the window alive while the
    // synchronous AppKit call runs.
    unsafe { &*(window.as_raw() as *const objc2_app_kit::NSWindow) }
}

#[cfg(target_os = "macos")]
fn is_above_normal_level(level: objc2_app_kit::NSWindowLevel) -> bool {
    level >= objc2_app_kit::NSFloatingWindowLevel
}

/// Places the window in the floating z-order band (`NSFloatingWindowLevel`)
/// or returns it to the normal band (`NSNormalWindowLevel`).
pub fn set_always_on_top(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_always_on_top", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_always_on_top")?;
        let level = if enabled {
            objc2_app_kit::NSFloatingWindowLevel
        } else {
            objc2_app_kit::NSNormalWindowLevel
        };
        ns_window(window).setLevel(level);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_always_on_top"))
    }
}

/// Returns whether the window is at or above `NSFloatingWindowLevel`.
pub fn is_always_on_top(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_always_on_top_query", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_always_on_top_query")?;
        Ok(is_above_normal_level(ns_window(window).level()))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("window_always_on_top_query"))
    }
}

/// Not supported on macOS because the Dock has no per-window taskbar entry.
///
/// Use `NSApplication.setActivationPolicy` from the host to hide or show the
/// application-wide Dock icon (`Accessory` hides it for every window).
pub fn set_skip_taskbar(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_skip_taskbar", window)?;
    #[cfg(target_os = "macos")]
    {
        let _ = enabled;
        Err(PlatformError::new(
            crate::ErrorKind::Unsupported,
            "window_skip_taskbar",
            "macOS has no per-window taskbar/Dock exclusion; Dock presence is app-wide",
        ))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_skip_taskbar"))
    }
}

/// Always returns `false` on macOS: `NSWindow` has no per-window taskbar flag.
pub fn is_skip_taskbar(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_skip_taskbar_query", window)?;
    #[cfg(target_os = "macos")]
    {
        Ok(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("window_skip_taskbar_query"))
    }
}

/// Shows the window with `orderFrontRegardless` or hides it with `orderOut:`.
pub fn set_window_visible(window: WindowHandle, visible: bool) -> Result<(), PlatformError> {
    validate_window("window_visibility", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_visibility")?;
        let window = ns_window(window);
        if visible {
            window.orderFrontRegardless();
        } else {
            window.orderOut(None);
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = visible;
        Err(PlatformError::unsupported("window_visibility"))
    }
}

/// Returns the current `NSWindow.isVisible` state.
pub fn is_window_visible(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_visibility_query", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_visibility_query")?;
        Ok(ns_window(window).isVisible())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("window_visibility_query"))
    }
}

/// Sets `NSWindow.hidesOnDeactivate`, a per-window flag AppKit honors while
/// the application is inactive. Hosts that need hide-on-blur semantics may
/// combine this with their own activation observer.
pub fn set_hides_on_deactivate(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_hides_on_deactivate", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_hides_on_deactivate")?;
        ns_window(window).setHidesOnDeactivate(enabled);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_hides_on_deactivate"))
    }
}

/// Returns `NSWindow.hidesOnDeactivate` (AppKit's default is usually `true`
/// for panels and `false` for standard windows unless changed by the app).
pub fn hides_on_deactivate(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_hides_on_deactivate_query", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_hides_on_deactivate_query")?;
        Ok(ns_window(window).hidesOnDeactivate())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported(
            "window_hides_on_deactivate_query",
        ))
    }
}

/// Queries all flags managed by this module in one call.
pub fn query_window_style(window: WindowHandle) -> Result<WindowStyleState, PlatformError> {
    validate_window("window_style_query", window)?;
    #[cfg(target_os = "macos")]
    {
        let _mtm = crate::require_main_thread("window_style_query")?;
        let window_ref = ns_window(window);
        Ok(WindowStyleState {
            always_on_top: is_above_normal_level(window_ref.level()),
            skip_taskbar: false,
            visible: window_ref.isVisible(),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("window_style_query"))
    }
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
            set_hides_on_deactivate(null, true).unwrap_err(),
            hides_on_deactivate(null).unwrap_err(),
            query_window_style(null).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn reports_unsupported_off_macos() {
        let handle = WindowHandle::from_raw(1);
        for error in [
            set_always_on_top(handle, true).unwrap_err(),
            is_always_on_top(handle).unwrap_err(),
            set_skip_taskbar(handle, true).unwrap_err(),
            is_skip_taskbar(handle).unwrap_err(),
            set_window_visible(handle, true).unwrap_err(),
            is_window_visible(handle).unwrap_err(),
            set_hides_on_deactivate(handle, true).unwrap_err(),
            hides_on_deactivate(handle).unwrap_err(),
            query_window_style(handle).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::Unsupported);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn non_main_thread_reports_unavailable() {
        let handle = WindowHandle::from_raw(1);
        for error in [
            set_always_on_top(handle, true).unwrap_err(),
            is_always_on_top(handle).unwrap_err(),
            set_window_visible(handle, true).unwrap_err(),
            is_window_visible(handle).unwrap_err(),
            set_hides_on_deactivate(handle, true).unwrap_err(),
            hides_on_deactivate(handle).unwrap_err(),
            query_window_style(handle).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::Unavailable);
        }
        assert!(!is_skip_taskbar(handle).expect("skip taskbar query is pure on macOS"));
        let error = set_skip_taskbar(handle, true).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }
}
