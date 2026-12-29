//! File-drop helper and explicit OLE drag-and-drop boundary.
//!
//! This crate does **not** register a native OLE `IDropTarget` or marshal
//! `IDataObject` payloads; that remains a documented boundary for hosts that
//! need shell-wide drag-and-drop. As a narrow helper, [`query_hdrop_paths`]
//! extracts paths from an `HDROP` handle that the host already obtained (for
//! example from its own `IDropTarget` implementation or legacy `WM_DROPFILES`).
//! The caller retains ownership of the `HDROP`; call `DragFinish` when done.

use crate::error::PlatformError;
use std::path::PathBuf;

/// Standard clipboard format id for `CF_HDROP`.
pub const CF_HDROP: u32 = 15;

/// Reads the file paths contained in an `HDROP` handle.
///
/// The handle must be a valid `HDROP` valid for the current thread/process;
/// `0` is rejected as invalid input. The handle is not freed.
pub fn query_hdrop_paths(hdrop: isize) -> Result<Vec<PathBuf>, PlatformError> {
    if hdrop == 0 {
        return Err(PlatformError::invalid_input(
            "query_hdrop_paths",
            "HDROP handle must not be null",
        ));
    }
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

        let hdrop = hdrop as HDROP;
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, index, std::ptr::null_mut(), 0) };
            if len == 0 {
                continue;
            }
            let mut buffer = vec![0u16; len as usize + 1];
            let written =
                unsafe { DragQueryFileW(hdrop, index, buffer.as_mut_ptr(), buffer.len() as u32) };
            if written == 0 {
                return Err(PlatformError::win32(
                    "query_hdrop_paths",
                    crate::win::last_error(),
                ));
            }
            buffer.truncate(written as usize);
            paths.push(PathBuf::from(OsString::from_wide(&buffer)));
        }
        Ok(paths)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("query_hdrop_paths"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn rejects_null_hdrop() {
        assert_eq!(CF_HDROP, 15);
        let error = query_hdrop_paths(0).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let error = query_hdrop_paths(1).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }
}
