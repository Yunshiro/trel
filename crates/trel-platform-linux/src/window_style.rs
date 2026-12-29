//! Window z-order, visibility and taskbar-state helpers.
//!
//! On Linux the helpers are a best-effort bridge to the
//! [EWMH](https://specifications.freedesktop.org/wm-spec/latest/) window
//! manager protocol through `wmctrl` and `xprop` subprocesses (never a
//! shell). They require an X11 or XWayland display (`DISPLAY` set), an
//! EWMH-compliant window manager, and `wmctrl` + `xprop` on `PATH`. When no
//! X11 display is available, a tool is missing, or the window manager rejects
//! the request, the functions return a structured [`crate::ErrorKind::Unavailable`]
//! error; an unknown window maps to [`crate::ErrorKind::NotFound`] when the
//! tool reports it.
//!
//! Mapping:
//!
//! - always-on-top ↔ `_NET_WM_STATE_ABOVE` (`wmctrl -b add,above`)
//! - skip taskbar ↔ `_NET_WM_STATE_SKIP_TASKBAR`
//!   (`wmctrl -b add,skip_taskbar`)
//! - visibility ↔ `_NET_WM_STATE_HIDDEN` (`wmctrl -b add,hidden` /
//!   `remove,hidden`). EWMH expects the window manager to maintain the
//!   `_NET_WM_STATE_HIDDEN` atom; WMs that ignore client-set `hidden` may not
//!   unmap/restore the window and may report it as visible. This is a
//!   documented best-effort limitation, not a native toolkit call.
//! - hide-on-deactivate has no per-window X11/Wayland flag; both
//!   [`set_hides_on_deactivate`] and [`hides_on_deactivate`] return
//!   [`crate::ErrorKind::Unsupported`]. Hosts should observe focus and call
//!   [`set_window_visible`].
//!
//! On non-Linux targets every function validates its portable input first and
//! then returns [`crate::ErrorKind::Unsupported`].

use crate::command::BackendStatus;
#[cfg(target_os = "linux")]
use crate::command::DEFAULT_TIMEOUT_MS;
use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Snapshot of the window style flags managed by this module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowStyleState {
    /// Whether the window has the EWMH `_NET_WM_STATE_ABOVE` state.
    pub always_on_top: bool,
    /// Whether the window has the EWMH `_NET_WM_STATE_SKIP_TASKBAR` state.
    pub skip_taskbar: bool,
    /// Whether the window is not reported as EWMH `_NET_WM_STATE_HIDDEN`.
    pub visible: bool,
}

/// Returns a static snapshot of the Linux X11/EWMH backend.
///
/// `available` is `true` only when `DISPLAY` is set and both `wmctrl` and
/// `xprop` are executable files on `PATH`; the window manager must still be
/// EWMH-compliant for state changes to take effect.
pub fn backend_status() -> BackendStatus {
    #[cfg(target_os = "linux")]
    {
        if !crate::command::display_available() {
            return BackendStatus {
                available: false,
                backend: "x11-ewmh",
                detail: "no X11 display (DISPLAY is not set); wmctrl/xprop require X11 or XWayland",
            };
        }
        let has_wmctrl = crate::command::tool_available("wmctrl");
        let has_xprop = crate::command::tool_available("xprop");
        match (has_wmctrl, has_xprop) {
            (true, true) => BackendStatus {
                available: true,
                backend: "wmctrl/xprop",
                detail: "EWMH window state through wmctrl and xprop on the current DISPLAY",
            },
            (false, true) => BackendStatus {
                available: false,
                backend: "wmctrl/xprop",
                detail: "wmctrl is not installed on PATH",
            },
            (true, false) => BackendStatus {
                available: false,
                backend: "wmctrl/xprop",
                detail: "xprop is not installed on PATH",
            },
            (false, false) => BackendStatus {
                available: false,
                backend: "wmctrl/xprop",
                detail: "wmctrl and xprop are not installed on PATH",
            },
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail: "window style helpers are only implemented on Linux (X11/EWMH)",
        }
    }
}

#[cfg(target_os = "linux")]
const WMCTRL: &str = "wmctrl";
#[cfg(target_os = "linux")]
const XPROP: &str = "xprop";
#[cfg(target_os = "linux")]
const ATOM_ABOVE: &str = "_NET_WM_STATE_ABOVE";
#[cfg(target_os = "linux")]
const ATOM_SKIP_TASKBAR: &str = "_NET_WM_STATE_SKIP_TASKBAR";
#[cfg(target_os = "linux")]
const ATOM_HIDDEN: &str = "_NET_WM_STATE_HIDDEN";

#[cfg(target_os = "linux")]
fn ensure_display(operation: &'static str) -> Result<(), PlatformError> {
    if crate::command::display_available() {
        Ok(())
    } else {
        Err(PlatformError::unavailable(
            operation,
            "no X11 display is available (DISPLAY is not set); wmctrl/xprop require X11 or XWayland",
        ))
    }
}

#[cfg(target_os = "linux")]
fn window_not_found(tool: &str, output: &crate::command::ToolOutput) -> bool {
    let detail = output.detail();
    let lower = detail.to_ascii_lowercase();
    detail == "no diagnostic output"
        || lower.contains("badwindow")
        || lower.contains("no window")
        || lower.contains("cannot find window")
        || lower.contains("doesn't exist")
        || lower.contains("does not exist")
        || lower.contains("not found")
        || (tool == WMCTRL && lower.contains("cannot get window list"))
}

#[cfg(target_os = "linux")]
fn map_tool_failure(
    operation: &'static str,
    tool: &str,
    output: &crate::command::ToolOutput,
) -> PlatformError {
    let message = output.failure_message(tool);
    if window_not_found(tool, output) {
        PlatformError::not_found(operation, message)
    } else {
        PlatformError::unavailable(operation, message)
    }
}

#[cfg(target_os = "linux")]
fn wmctrl_set_state(
    operation: &'static str,
    window: WindowHandle,
    state: &str,
    enabled: bool,
) -> Result<(), PlatformError> {
    let id = crate::window::x11_id(operation, window)?;
    ensure_display(operation)?;
    let window_arg = format!("0x{id:08x}");
    let action = if enabled {
        format!("add,{state}")
    } else {
        format!("remove,{state}")
    };
    let args = vec![
        "-i".to_string(),
        "-r".to_string(),
        window_arg,
        "-b".to_string(),
        action,
    ];
    let output = crate::command::run_tool(operation, WMCTRL, &args, None, DEFAULT_TIMEOUT_MS)?;
    if output.success {
        Ok(())
    } else {
        Err(map_tool_failure(operation, WMCTRL, &output))
    }
}

#[cfg(target_os = "linux")]
fn wm_state_atoms(
    operation: &'static str,
    window: WindowHandle,
) -> Result<Vec<String>, PlatformError> {
    let id = crate::window::x11_id(operation, window)?;
    ensure_display(operation)?;
    let window_arg = format!("0x{id:08x}");
    let args = vec!["-id".to_string(), window_arg, "_NET_WM_STATE".to_string()];
    let output = crate::command::run_tool(operation, XPROP, &args, None, DEFAULT_TIMEOUT_MS)?;
    if !output.success {
        return Err(map_tool_failure(operation, XPROP, &output));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|token| token.starts_with("_NET_WM_STATE_"))
        .map(str::to_string)
        .collect())
}

#[cfg(target_os = "linux")]
fn atom_present(
    operation: &'static str,
    window: WindowHandle,
    atom: &str,
) -> Result<bool, PlatformError> {
    let atoms = wm_state_atoms(operation, window)?;
    Ok(atoms.iter().any(|candidate| candidate == atom))
}

/// Places the window above normal windows using EWMH `_NET_WM_STATE_ABOVE`
/// (`wmctrl -b add,above`) or removes that state.
pub fn set_always_on_top(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_always_on_top", window)?;
    #[cfg(target_os = "linux")]
    {
        wmctrl_set_state("window_always_on_top", window, "above", enabled)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_always_on_top"))
    }
}

/// Returns whether the window has the EWMH `_NET_WM_STATE_ABOVE` state.
pub fn is_always_on_top(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_always_on_top_query", window)?;
    #[cfg(target_os = "linux")]
    {
        atom_present("window_always_on_top_query", window, ATOM_ABOVE)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(PlatformError::unsupported("window_always_on_top_query"))
    }
}

/// Adds or removes EWMH `_NET_WM_STATE_SKIP_TASKBAR` (`wmctrl -b
/// add,skip_taskbar`). EWMH-capable panels may omit the window from taskbars
/// and pager lists while it is still focusable.
pub fn set_skip_taskbar(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_skip_taskbar", window)?;
    #[cfg(target_os = "linux")]
    {
        wmctrl_set_state("window_skip_taskbar", window, "skip_taskbar", enabled)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_skip_taskbar"))
    }
}

/// Returns whether the window has the EWMH `_NET_WM_STATE_SKIP_TASKBAR` state.
pub fn is_skip_taskbar(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_skip_taskbar_query", window)?;
    #[cfg(target_os = "linux")]
    {
        atom_present("window_skip_taskbar_query", window, ATOM_SKIP_TASKBAR)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(PlatformError::unsupported("window_skip_taskbar_query"))
    }
}

/// Shows or hides the window by removing or adding EWMH
/// `_NET_WM_STATE_HIDDEN` (`wmctrl -b remove,hidden` / `add,hidden`).
///
/// Best-effort: EWMH expects the window manager to own the `_NET_WM_STATE_HIDDEN`
/// state, so some window managers ignore client-set `hidden` (see module docs).
pub fn set_window_visible(window: WindowHandle, visible: bool) -> Result<(), PlatformError> {
    validate_window("window_visibility", window)?;
    #[cfg(target_os = "linux")]
    {
        wmctrl_set_state("window_visibility", window, "hidden", !visible)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = visible;
        Err(PlatformError::unsupported("window_visibility"))
    }
}

/// Returns `true` unless the window reports EWMH `_NET_WM_STATE_HIDDEN`.
pub fn is_window_visible(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_visibility_query", window)?;
    #[cfg(target_os = "linux")]
    {
        Ok(!atom_present(
            "window_visibility_query",
            window,
            ATOM_HIDDEN,
        )?)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(PlatformError::unsupported("window_visibility_query"))
    }
}

/// Not supported on Linux: neither X11 nor Wayland defines a per-window
/// hide-on-deactivate flag. Observe focus in the host and call
/// [`set_window_visible`] instead.
pub fn set_hides_on_deactivate(window: WindowHandle, enabled: bool) -> Result<(), PlatformError> {
    validate_window("window_hides_on_deactivate", window)?;
    #[cfg(target_os = "linux")]
    {
        let _ = enabled;
        Err(PlatformError::new(
            crate::error::ErrorKind::Unsupported,
            "window_hides_on_deactivate",
            "X11/Wayland has no per-window hide-on-deactivate flag; observe focus in the host and call set_window_visible",
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = enabled;
        Err(PlatformError::unsupported("window_hides_on_deactivate"))
    }
}

/// Not supported on Linux: there is no per-window hide-on-deactivate flag to
/// query. See [`set_hides_on_deactivate`].
pub fn hides_on_deactivate(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("window_hides_on_deactivate_query", window)?;
    #[cfg(target_os = "linux")]
    {
        Err(PlatformError::new(
            crate::error::ErrorKind::Unsupported,
            "window_hides_on_deactivate_query",
            "X11/Wayland has no per-window hide-on-deactivate flag",
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(PlatformError::unsupported(
            "window_hides_on_deactivate_query",
        ))
    }
}

/// Queries all flags managed by this module with a single `xprop` call.
pub fn query_window_style(window: WindowHandle) -> Result<WindowStyleState, PlatformError> {
    validate_window("window_style_query", window)?;
    #[cfg(target_os = "linux")]
    {
        let atoms = wm_state_atoms("window_style_query", window)?;
        let has = |atom: &str| atoms.iter().any(|candidate| candidate == atom);
        Ok(WindowStyleState {
            always_on_top: has(ATOM_ABOVE),
            skip_taskbar: has(ATOM_SKIP_TASKBAR),
            visible: !has(ATOM_HIDDEN),
        })
    }
    #[cfg(not(target_os = "linux"))]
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

    #[test]
    fn backend_status_is_descriptive() {
        let status = backend_status();
        assert!(!status.backend.is_empty());
        assert!(!status.detail.is_empty());
        #[cfg(not(target_os = "linux"))]
        assert!(!status.available);
    }

    #[test]
    fn hide_on_deactivate_is_unsupported_everywhere() {
        let handle = WindowHandle::from_raw(1);
        assert_eq!(
            set_hides_on_deactivate(handle, true).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            hides_on_deactivate(handle).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn reports_unsupported_off_linux() {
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

    #[cfg(target_os = "linux")]
    fn assert_structured_result<T>(result: Result<T, PlatformError>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                assert!(
                    matches!(
                        error.kind(),
                        ErrorKind::Unavailable | ErrorKind::NotFound | ErrorKind::OsError(_)
                    ),
                    "unexpected error: {error}"
                );
                None
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn headless_calls_return_structured_errors_or_succeed() {
        // 0x7fff_fffe is unlikely to be a live X11 window id.
        let handle = WindowHandle::from_raw(0x7fff_fffe);
        let _ = assert_structured_result(set_always_on_top(handle, true));
        let _ = assert_structured_result(set_always_on_top(handle, false));
        let _ = assert_structured_result(is_always_on_top(handle));
        let _ = assert_structured_result(set_skip_taskbar(handle, true));
        let _ = assert_structured_result(is_skip_taskbar(handle));
        let _ = assert_structured_result(set_window_visible(handle, true));
        let _ = assert_structured_result(is_window_visible(handle));
        let _ = assert_structured_result(query_window_style(handle));

        // Negative handles are rejected before any tool is spawned.
        let invalid = WindowHandle::from_raw(-1);
        assert_eq!(
            set_always_on_top(invalid, true).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }
}
