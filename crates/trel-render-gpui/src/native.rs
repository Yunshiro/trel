//! Native-window plumbing for the Windows platform integration.
//!
//! GPUI 0.3's `Window` implements `raw_window_handle::HasWindowHandle`; on
//! Windows the raw handle yields the real `HWND` without relying on private
//! GPUI APIs. The helpers here bridge that `HWND` to
//! `trel-platform-windows` primitives (window flags/z-order, visibility,
//! IME caret placement and OLE drag-out). On non-Windows targets and on the
//! GPUI mock platform (which reports `HandleError::NotSupported`) the helpers
//! return structured `Unavailable`/`Unsupported` errors instead of guessing.

use gpui::{Bounds, Pixels, Window};
use trel_platform_windows::{ImeCaretBounds, PlatformError, WindowHandle, WindowStyleState};

use crate::windows::WindowFlags;

/// Extracts a Trel window handle from a raw-window-handle value. Returns `None`
/// for non-Win32 handles.
#[cfg(windows)]
pub fn window_handle_from_raw(raw: raw_window_handle::RawWindowHandle) -> Option<WindowHandle> {
    match raw {
        raw_window_handle::RawWindowHandle::Win32(handle) => {
            Some(WindowHandle::from_raw(handle.hwnd.get()))
        }
        _ => None,
    }
}

/// Extracts the native Win32 window handle from a GPUI window, if the
/// platform exposes one (the GPUI mock platform does not).
pub fn window_handle(window: &Window) -> Option<WindowHandle> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        // `Window::window_handle()` is also an inherent GPUI method returning
        // `AnyWindowHandle`; use UFCS to reach the `HasWindowHandle` impl.
        let raw = <Window as HasWindowHandle>::window_handle(window)
            .ok()?
            .as_raw();
        match raw {
            RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd.get())),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Applies topmost and skip-taskbar flags to a raw window handle.
pub fn apply_window_flags(handle: WindowHandle, flags: WindowFlags) -> Result<(), PlatformError> {
    trel_platform_windows::set_always_on_top(handle, flags.always_on_top)?;
    trel_platform_windows::set_skip_taskbar(handle, flags.skip_taskbar)?;
    Ok(())
}

/// Applies topmost and skip-taskbar flags to a GPUI window's HWND.
pub fn apply_window_flags_to_window(
    window: &Window,
    flags: WindowFlags,
) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_flags")?;
    apply_window_flags(handle, flags)
}

/// Returns the raw `HWND` value for a GPUI window, if available.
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
    #[cfg(not(windows))]
    {
        let _ = window;
        Err(PlatformError::unsupported(operation))
    }
}

/// Applies `SetWindowPos(HWND_TOPMOST/HWND_NOTOPMOST)` to a GPUI window.
pub fn set_always_on_top(window: &Window, enabled: bool) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_always_on_top")?;
    trel_platform_windows::set_always_on_top(handle, enabled)
}

/// Applies `WS_EX_TOOLWINDOW`/`WS_EX_APPWINDOW` to a GPUI window.
pub fn set_skip_taskbar(window: &Window, enabled: bool) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_skip_taskbar")?;
    trel_platform_windows::set_skip_taskbar(handle, enabled)
}

/// Shows or hides a GPUI window with `ShowWindow`.
pub fn set_window_visible(window: &Window, visible: bool) -> Result<(), PlatformError> {
    let handle = platform_handle(window, "window_visibility")?;
    trel_platform_windows::set_window_visible(handle, visible)
}

/// Queries the Win32 z-order/taskbar/visibility style flags of a GPUI window.
pub fn query_window_style(window: &Window) -> Result<WindowStyleState, PlatformError> {
    let handle = platform_handle(window, "window_style_query")?;
    trel_platform_windows::query_window_style(handle)
}

/// Converts logical-pixel caret bounds from GPUI layout into IMM32 client
/// coordinates using the window scale factor and calls `ImmSetCompositionWindow`
/// plus `ImmSetCandidateWindow` through `trel-platform-windows`.
///
/// GPUI 0.3 Windows already positions the IME from `bounds_for_range` inside
/// its platform layer; this adapter lets hosts using `trel-platform-windows`
/// helpers apply the same bounds explicitly (and is called from
/// `TrelView`'s `bounds_for_range` when an HWND is available). It requires an
/// active IMM32 context and a desktop message loop; hidden/service windows
/// return a structured `Unavailable`/`Win32` error.
pub fn sync_ime_caret_bounds(
    window: &Window,
    bounds: Bounds<Pixels>,
) -> Result<ImeCaretBounds, PlatformError> {
    let handle = platform_handle(window, "ime_position")?;
    trel_platform_windows::set_ime_caret_from_bounds(
        handle,
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.height.as_f32(),
        window.scale_factor(),
    )
}

/// Starts a minimal Windows OLE file drag-out (`CF_HDROP` + `DoDragDrop`) for
/// this GPUI window. Blocks until the drag is dropped or cancelled and must
/// run on a desktop STA thread with a message pump; interactive drag cannot be
/// automated headlessly. On non-Windows targets returns `Unsupported`.
pub fn begin_file_drag(
    window: &Window,
    paths: &[std::path::PathBuf],
) -> Result<trel_platform_windows::DragEffect, PlatformError> {
    let handle = platform_handle(window, "file_drag_source")?;
    trel_platform_windows::begin_file_drag(handle, paths)
}

/// Starts a minimal Windows OLE Unicode text drag-out (`CF_UNICODETEXT` +
/// `DoDragDrop`) for this GPUI window.
pub fn begin_text_drag(
    window: &Window,
    text: &str,
) -> Result<trel_platform_windows::DragEffect, PlatformError> {
    let handle = platform_handle(window, "text_drag_source")?;
    trel_platform_windows::begin_text_drag(handle, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_platform_windows::ErrorKind;

    #[test]
    fn mock_window_has_no_hwnd_and_reports_unavailable() {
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
