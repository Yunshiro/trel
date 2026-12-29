//! Portable window handle wrapper shared by every platform primitive.
//!
//! The crate accepts raw native window handles as `isize` values so public
//! APIs do not expose toolkit types and compile on every target. On Linux an
//! X11 window is identified by its 32-bit XID (stored zero-extended in the
//! `isize`); on Wayland the value is an opaque host-defined token that this
//! crate never dereferences. On non-Linux targets it is an opaque token passed
//! to the unsupported stubs.

use crate::error::PlatformError;

/// The native window handle used by window style helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowHandle(isize);

impl WindowHandle {
    /// Creates a handle from a raw native value (an X11 window id on Linux).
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

/// Creates a window handle from a non-zero X11 window id.
///
/// The X11 window id is zero-extended into [`WindowHandle::as_raw`]; an id of
/// `0` (`None`) is invalid because X11 `None` is never a real window.
#[cfg(target_os = "linux")]
pub fn window_handle_from_x11_id(id: u32) -> Option<WindowHandle> {
    (id != 0).then(|| WindowHandle::from_raw(id as isize))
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

/// Converts a validated handle into a non-zero 32-bit X11 window id.
#[cfg(target_os = "linux")]
pub(crate) fn x11_id(operation: &'static str, window: WindowHandle) -> Result<u32, PlatformError> {
    validate_window(operation, window)?;
    let raw = window.as_raw();
    u32::try_from(raw)
        .ok()
        .filter(|id| *id != 0)
        .ok_or_else(|| {
            PlatformError::invalid_input(operation, "X11 window id must be a non-zero 32-bit value")
        })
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

    #[cfg(target_os = "linux")]
    #[test]
    fn x11_ids_validate_and_convert() {
        assert!(window_handle_from_x11_id(0).is_none());
        let handle = window_handle_from_x11_id(0x1a0_0007).unwrap();
        assert_eq!(handle.as_raw(), 0x1a0_0007);
        assert_eq!(x11_id("test", handle).unwrap(), 0x1a0_0007);

        assert_eq!(
            x11_id("test", WindowHandle::from_raw(0))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            x11_id("test", WindowHandle::from_raw(-1))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        #[cfg(target_pointer_width = "64")]
        assert_eq!(
            x11_id("test", WindowHandle::from_raw(u32::MAX as isize + 1))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }
}
