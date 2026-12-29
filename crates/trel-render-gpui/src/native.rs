//! Native-window plumbing for the platform integration crates.
//!
//! GPUI 0.3's `Window` implements `raw_window_handle::HasWindowHandle`; on
//! Windows the raw handle yields the real `HWND`, and on macOS the AppKit
//! `NSView` resolves to its containing `NSWindow`. The helpers here bridge
//! that native handle to `trel-platform-windows` / `trel-platform-macos`
//! primitives (window flags/z-order, visibility, hide-on-blur, IME caret
//! placement and Windows OLE drag-out). On other targets and on the GPUI mock
//! platform (which reports `HandleError::NotSupported`) the helpers return
//! structured `Unavailable`/`Unsupported` errors instead of guessing.

use gpui::{Bounds, Pixels, Window};
use trel_platform_windows::{ImeCaretBounds, PlatformError, WindowHandle, WindowStyleState};

use crate::windows::WindowFlags;

#[cfg(target_os = "macos")]
fn map_macos_error(error: trel_platform_macos::PlatformError) -> PlatformError {
    use trel_platform_macos::ErrorKind as MacKind;
    use trel_platform_windows::ErrorKind as WinKind;
    let kind = match error.kind() {
        MacKind::Unsupported => WinKind::Unsupported,
        MacKind::InvalidInput => WinKind::InvalidInput,
        MacKind::Unavailable | MacKind::OsError(_) => WinKind::Unavailable,
        MacKind::NotFound => WinKind::NotFound,
        MacKind::AlreadyRunning => WinKind::AlreadyRunning,
    };
    PlatformError::new(kind, error.operation(), error.message().to_string())
}

#[cfg(target_os = "macos")]
fn macos_handle(handle: WindowHandle) -> trel_platform_macos::WindowHandle {
    trel_platform_macos::WindowHandle::from_raw(handle.as_raw())
}

/// Extracts a Trel window handle from a raw-window-handle value. Returns `None`
/// for unsupported handle kinds (Win32 on Windows, AppKit view on macOS).
pub fn window_handle_from_raw(raw: raw_window_handle::RawWindowHandle) -> Option<WindowHandle> {
    #[cfg(windows)]
    {
        match raw {
            raw_window_handle::RawWindowHandle::Win32(handle) => {
                Some(WindowHandle::from_raw(handle.hwnd.get()))
            }
            _ => None,
        }
    }
    #[cfg(target_os = "macos")]
    {
        match raw {
            raw_window_handle::RawWindowHandle::AppKit(handle) => {
                trel_platform_macos::window_handle_from_ns_view(handle.ns_view.as_ptr())
                    .map(|handle| WindowHandle::from_raw(handle.as_raw()))
            }
            _ => None,
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = raw;
        None
    }
}

/// Extracts the native window handle from a GPUI window, if the platform
/// exposes one (the GPUI mock platform does not). On Windows this is the
/// `HWND`; on macOS the containing `NSWindow` pointer.
pub fn window_handle(window: &Window) -> Option<WindowHandle> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        // `Window::window_handle()` is also an inherent GPUI method returning
        // `AnyWindowHandle`; use UFCS to reach the `HasWindowHandle` impl.
        let raw = <Window as HasWindowHandle>::window_handle(window)
            .ok()?
            .as_raw();
        match raw {
            #[cfg(windows)]
            RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd.get())),
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(handle) => {
                trel_platform_macos::window_handle_from_ns_view(handle.ns_view.as_ptr())
                    .map(|handle| WindowHandle::from_raw(handle.as_raw()))
            }
            _ => None,
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = window;
        None
    }
}

/// Applies always-on-top, skip-taskbar and hide-on-blur style flags to a raw
/// native window handle.
///
/// Windows uses `SetWindowPos`/`SetWindowLongPtrW`; macOS uses
/// `NSWindow.setLevel:` and `NSWindow.hidesOnDeactivate:` (per-window
/// skip-taskbar is unsupported on macOS and ignored here, matching the
/// platform crate's documented boundary).
pub fn apply_window_flags(handle: WindowHandle, flags: WindowFlags) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        trel_platform_windows::set_always_on_top(handle, flags.always_on_top)?;
        trel_platform_windows::set_skip_taskbar(handle, flags.skip_taskbar)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let mac = macos_handle(handle);
        trel_platform_macos::set_always_on_top(mac, flags.always_on_top)
            .map_err(map_macos_error)?;
        trel_platform_macos::set_hides_on_deactivate(mac, flags.hide_on_blur)
            .map_err(map_macos_error)?;
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (handle, flags);
        Err(PlatformError::unsupported("window_flags"))
    }
}

/// Applies window flags to a GPUI window's native handle.
pub fn apply_window_flags_to_window(
    window: &Window,
    flags: WindowFlags,
) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_flags")?;
    apply_window_flags(handle, flags)
}

/// Returns the raw native window handle value for a GPUI window, if available
/// (`HWND` on Windows, `NSWindow *` on macOS).
pub fn window_hwnd(window: &Window) -> Option<isize> {
    window_handle(window).map(WindowHandle::as_raw)
}

fn platform_handle(
    window: &Window,
    operation: &'static str,
) -> Result<WindowHandle, PlatformError> {
    #[cfg(windows)]
    {
        window_handle(window).ok_or_else(|| {
            PlatformError::new(
                trel_platform_windows::ErrorKind::Unavailable,
                operation,
                "GPUI window does not expose a Win32 HWND",
            )
        })
    }
    #[cfg(target_os = "macos")]
    {
        window_handle(window).ok_or_else(|| {
            PlatformError::new(
                trel_platform_windows::ErrorKind::Unavailable,
                operation,
                "GPUI window does not expose an AppKit NSWindow",
            )
        })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = window;
        Err(PlatformError::unsupported(operation))
    }
}

/// Applies `SetWindowPos(HWND_TOPMOST/HWND_NOTOPMOST)` on Windows or
/// `NSWindow.setLevel` on macOS.
pub fn set_always_on_top(window: &Window, enabled: bool) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_always_on_top")?;
    #[cfg(windows)]
    {
        trel_platform_windows::set_always_on_top(handle, enabled)
    }
    #[cfg(target_os = "macos")]
    {
        trel_platform_macos::set_always_on_top(macos_handle(handle), enabled)
            .map_err(map_macos_error)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (handle, enabled);
        Err(PlatformError::unsupported("window_always_on_top"))
    }
}

/// Applies Windows `WS_EX_TOOLWINDOW`/`WS_EX_APPWINDOW`. macOS has no
/// per-window taskbar flag and returns `Unsupported`.
pub fn set_skip_taskbar(window: &Window, enabled: bool) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_skip_taskbar")?;
    #[cfg(windows)]
    {
        trel_platform_windows::set_skip_taskbar(handle, enabled)
    }
    #[cfg(target_os = "macos")]
    {
        trel_platform_macos::set_skip_taskbar(macos_handle(handle), enabled)
            .map_err(map_macos_error)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (handle, enabled);
        Err(PlatformError::unsupported("window_skip_taskbar"))
    }
}

/// Shows or hides a GPUI window (`ShowWindow` on Windows,
/// `orderFrontRegardless`/`orderOut:` on macOS).
pub fn set_window_visible(window: &Window, visible: bool) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_visibility")?;
    #[cfg(windows)]
    {
        trel_platform_windows::set_window_visible(handle, visible)
    }
    #[cfg(target_os = "macos")]
    {
        trel_platform_macos::set_window_visible(macos_handle(handle), visible)
            .map_err(map_macos_error)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (handle, visible);
        Err(PlatformError::unsupported("window_visibility"))
    }
}

/// Queries the native z-order/taskbar/visibility style flags of a GPUI window.
pub fn query_window_style(window: &Window) -> Result<WindowStyleState, PlatformError> {
    let handle = platform_handle(window, "window_style_query")?;
    #[cfg(windows)]
    {
        trel_platform_windows::query_window_style(handle)
    }
    #[cfg(target_os = "macos")]
    {
        let state = trel_platform_macos::query_window_style(macos_handle(handle))
            .map_err(map_macos_error)?;
        Ok(WindowStyleState {
            always_on_top: state.always_on_top,
            skip_taskbar: false,
            visible: state.visible,
        })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = handle;
        Err(PlatformError::unsupported("window_style_query"))
    }
}

/// Converts logical-pixel caret bounds from GPUI layout into IMM32 client
/// coordinates using the window scale factor and calls `ImmSetCompositionWindow`
/// plus `ImmSetCandidateWindow` through `trel-platform-windows`.
///
/// GPUI 0.3 Windows already positions the IME from `bounds_for_range` inside
/// its platform layer; on macOS GPUI's `NSTextInputClient` implementation
/// answers `firstRectForCharacterRange` from `bounds_for_range` so the system
/// candidate window follows the caret. This explicit adapter is Windows-only;
/// other targets return `Unsupported`.
pub fn sync_ime_caret_bounds(
    window: &Window,
    bounds: Bounds<Pixels>,
) -> Result<ImeCaretBounds, PlatformError> {
    #[cfg(windows)]
    {
        let handle = platform_handle(window, "ime_position")?;
        trel_platform_windows::set_ime_caret_from_bounds(
            handle,
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.height.as_f32(),
            window.scale_factor(),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (window, bounds);
        Err(PlatformError::unsupported("ime_position"))
    }
}

/// Starts a minimal Windows OLE file drag-out (`CF_HDROP` + `DoDragDrop`) for
/// this GPUI window. Blocks until the drag is dropped or cancelled and must
/// run on a desktop STA thread with a message pump; interactive drag cannot be
/// automated headlessly. On non-Windows targets returns `Unsupported`.
pub fn begin_file_drag(
    window: &Window,
    paths: &[std::path::PathBuf],
) -> Result<trel_platform_windows::DragEffect, PlatformError> {
    #[cfg(windows)]
    {
        let handle = platform_handle(window, "file_drag_source")?;
        trel_platform_windows::begin_file_drag(handle, paths)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, paths);
        Err(PlatformError::unsupported("file_drag_source"))
    }
}

/// Starts a minimal Windows OLE Unicode text drag-out (`CF_UNICODETEXT` +
/// `DoDragDrop`) for this GPUI window.
pub fn begin_text_drag(
    window: &Window,
    text: &str,
) -> Result<trel_platform_windows::DragEffect, PlatformError> {
    #[cfg(windows)]
    {
        let handle = platform_handle(window, "text_drag_source")?;
        trel_platform_windows::begin_text_drag(handle, text)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, text);
        Err(PlatformError::unsupported("text_drag_source"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_platform_windows::ErrorKind;

    #[test]
    fn mock_window_has_no_native_handle_and_reports_structured_errors() {
        let mut app = gpui::TestAppContext::single();
        let window = app.open_window(gpui::size(gpui::px(400.0), gpui::px(300.0)), |_, _| {
            gpui::Empty
        });
        let handle: gpui::AnyWindowHandle = window.into();
        let mut cx = gpui::VisualTestContext::from_window(handle, &app);
        cx.update(|window, _| {
            assert!(window_handle(window).is_none());
            assert!(window_hwnd(window).is_none());
            let style_error = query_window_style(window).unwrap_err();
            assert!(matches!(
                style_error.kind(),
                ErrorKind::Unavailable | ErrorKind::Unsupported
            ));
            assert!(set_always_on_top(window, true).is_err());
            assert!(set_skip_taskbar(window, true).is_err());
            assert!(set_window_visible(window, true).is_err());
            assert!(begin_text_drag(window, "hello").is_err());
        });
    }
}
