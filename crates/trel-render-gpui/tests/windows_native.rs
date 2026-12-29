//! Real Win32 hidden-window integration tests for the renderer's native bridge.
//!
//! These tests create a real (hidden) top-level Win32 window on Windows and
//! exercise the same HWND plumbing used by `TrelView`/`WindowConfig`:
//! `raw-window-handle` extraction, window flags, OLE `FileDropTarget`
//! registration/revocation and structured failure paths. They do not require a
//! visible desktop, GPU or message loop; OLE registration failures in service
//! sessions are accepted as structured errors.

#![cfg(windows)]

use std::num::NonZeroIsize;

use raw_window_handle::{RawWindowHandle, Win32WindowHandle};
use trel_platform_windows::{query_window_style, set_window_visible, ErrorKind, WindowHandle};
use trel_render_gpui::native::{apply_window_flags, window_handle_from_raw};
use trel_render_gpui::{OleFileDropTarget, WindowFlags};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};

struct HiddenWindow {
    hwnd: *mut core::ffi::c_void,
}

impl HiddenWindow {
    fn new() -> Self {
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        let title: Vec<u16> = "TrelRenderNativeTest"
            .encode_utf16()
            .chain(Some(0))
            .collect();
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
        assert!(
            !hwnd.is_null(),
            "CreateWindowExW must create the hidden test window"
        );
        Self { hwnd }
    }

    fn raw(&self) -> isize {
        self.hwnd as isize
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[test]
fn raw_window_handle_extracts_real_hwnd_and_applies_window_flags() {
    let window = HiddenWindow::new();
    let hwnd = window.raw();
    let raw = RawWindowHandle::Win32(Win32WindowHandle::new(
        NonZeroIsize::new(hwnd).expect("non-null HWND"),
    ));
    let handle = window_handle_from_raw(raw).expect("Win32 raw handle maps to WindowHandle");
    assert_eq!(handle.as_raw(), hwnd);
    assert_eq!(handle, WindowHandle::from_raw(hwnd));

    // A hidden window must be shown before the topmost band/taskbar assertions.
    set_window_visible(handle, true).expect("show hidden test window");
    apply_window_flags(
        handle,
        WindowFlags {
            always_on_top: true,
            skip_taskbar: true,
            hide_on_blur: false,
        },
    )
    .expect("apply WindowConfig flags");
    let style = query_window_style(handle).expect("query style");
    assert!(style.always_on_top);
    assert!(style.skip_taskbar);
    assert!(style.visible);

    apply_window_flags(handle, WindowFlags::default()).expect("clear flags");
    let style = query_window_style(handle).expect("query cleared style");
    assert!(!style.always_on_top);
    assert!(!style.skip_taskbar);
    set_window_visible(handle, false).expect("re-hide test window");
    assert!(!query_window_style(handle).expect("query hidden").visible);
}

#[test]
fn ole_drop_target_registers_and_revokes_on_real_hwnd() {
    let window = HiddenWindow::new();
    let hwnd = window.raw();
    let guard = match OleFileDropTarget::register(hwnd) {
        Ok(guard) => guard,
        Err(error) => {
            // Service sessions without a desktop can reject OLE registration;
            // the error must still be structured and not panic. Print the
            // skip reason so CI logs show when the registration path was not
            // exercised instead of silently passing as a no-op.
            assert!(matches!(
                error.kind(),
                ErrorKind::HResult(_) | ErrorKind::Win32(_) | ErrorKind::Unavailable
            ));
            eprintln!("skipped OLE drop-target registration on this session: {error}");
            return;
        }
    };
    assert!(guard.drain_paths().is_empty());
    // A second registration on the same window is rejected by OLE.
    let duplicate = OleFileDropTarget::register(hwnd);
    assert!(duplicate.is_err());
    drop(guard);
    // After the RAII guard revokes the target, registration succeeds again.
    let again = OleFileDropTarget::register(hwnd).expect("re-register after revoke");
    drop(again);
}
