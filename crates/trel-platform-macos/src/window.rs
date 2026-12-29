//! Portable window handle wrapper shared by every platform primitive.
//!
//! The crate accepts raw native window handles as `isize` values so public
//! APIs do not expose AppKit types and compile on every target. On macOS the
//! value is an `NSWindow` pointer reinterpreted as an integer; on other
//! targets it is an opaque token passed to the unsupported stubs.

use crate::error::PlatformError;

/// The native window handle used by window style helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowHandle(isize);

impl WindowHandle {
    /// Creates a handle from a raw native value (`NSWindow * as isize` on macOS).
    pub const fn from_raw(raw: isize) -> Self {
        Self(raw)
    }

    /// Returns the raw native value.
    pub const fn as_raw(self) -> isize {
        self.0
    }

    /// Returns `true` for a null handle.
    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

impl From<*mut core::ffi::c_void> for WindowHandle {
    fn from(ptr: *mut core::ffi::c_void) -> Self {
        Self(ptr as isize)
    }
}

impl From<WindowHandle> for *mut core::ffi::c_void {
    fn from(window: WindowHandle) -> Self {
        window.0 as *mut core::ffi::c_void
    }
}

/// Extracts the containing `NSWindow` handle from an AppKit `NSView` pointer
/// (for example `raw_window_handle::AppKitWindowHandle::ns_view`).
///
/// Must be called on the main thread while the view/window is alive. Returns
/// `None` for a null view or a view not installed in a window.
#[cfg(target_os = "macos")]
pub fn window_handle_from_ns_view(ns_view: *mut core::ffi::c_void) -> Option<WindowHandle> {
    if ns_view.is_null() {
        return None;
    }
    let main = objc2::MainThreadMarker::new()?;
    let _ = main;
    // SAFETY: callers pass a live AppKit NSView pointer from
    // raw-window-handle on the main thread.
    let view: &objc2_app_kit::NSView = unsafe { &*(ns_view.cast::<objc2_app_kit::NSView>()) };
    let window = view.window()?;
    let raw = (&*window as *const objc2_app_kit::NSWindow) as isize;
    Some(WindowHandle::from_raw(raw))
}

/// Rejects null window handles before any platform call is made.
pub fn validate_window(operation: &'static str, window: WindowHandle) -> Result<(), PlatformError> {
    if window.is_null() {
        return Err(PlatformError::invalid_input(
            operation,
            "window handle must not be null",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn handle_roundtrips_between_integer_and_pointer() {
        let raw = 0x1234usize as *mut core::ffi::c_void;
        let handle = WindowHandle::from(raw);
        assert_eq!(handle.as_raw(), 0x1234);
        assert!(!handle.is_null());
        let back: *mut core::ffi::c_void = handle.into();
        assert_eq!(back, raw);
        assert!(WindowHandle::from_raw(0).is_null());
    }

    #[test]
    fn null_window_is_rejected() {
        let error = validate_window("test", WindowHandle::from_raw(0)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        assert!(validate_window("test", WindowHandle::from_raw(1)).is_ok());
    }
}
