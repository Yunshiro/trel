//! Structured platform errors shared by the Windows implementation and the
//! portable unsupported stubs.

use std::fmt;

/// Classification of a [`PlatformError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// The operation is not available on this target. Every non-Windows build
    /// returns this kind for platform APIs instead of failing to compile.
    Unsupported,
    /// A Win32 API call failed; the payload is the `GetLastError()` code.
    Win32(u32),
    /// A COM call failed; the payload is the `HRESULT`.
    HResult(i32),
    /// Caller input (for example a hotkey string or instance name) is invalid.
    InvalidInput,
    /// A single-instance mutex with the requested name already exists.
    AlreadyRunning,
    /// No registration or platform object exists for the given id.
    NotFound,
    /// The feature exists on Windows but the ambient session cannot provide it
    /// (for example no IME context for a window).
    Unavailable,
}

impl ErrorKind {
    /// Returns `true` for [`ErrorKind::Unsupported`].
    pub fn is_unsupported(&self) -> bool {
        matches!(self, ErrorKind::Unsupported)
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Unsupported => f.write_str("unsupported on this target"),
            ErrorKind::Win32(code) => write!(f, "win32 error {code}"),
            ErrorKind::HResult(hr) => write!(f, "hresult {hr:#010x}"),
            ErrorKind::InvalidInput => f.write_str("invalid input"),
            ErrorKind::AlreadyRunning => f.write_str("already running"),
            ErrorKind::NotFound => f.write_str("not found"),
            ErrorKind::Unavailable => f.write_str("unavailable"),
        }
    }
}

/// Error returned by every fallible platform primitive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformError {
    kind: ErrorKind,
    operation: &'static str,
    message: String,
}

impl PlatformError {
    /// Creates an error for an operation that is only implemented on Windows.
    pub fn unsupported(operation: &'static str) -> Self {
        Self {
            kind: ErrorKind::Unsupported,
            operation,
            message: format!("{operation} is only implemented on Windows"),
        }
    }

    /// Creates an error with a caller-provided kind and message.
    pub fn new(kind: ErrorKind, operation: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            operation,
            message: message.into(),
        }
    }

    /// Creates an [`ErrorKind::InvalidInput`] error.
    pub fn invalid_input(operation: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidInput, operation, message)
    }

    /// Creates an [`ErrorKind::Win32`] error from a raw error code.
    pub fn win32(operation: &'static str, code: u32) -> Self {
        let detail = std::io::Error::from_raw_os_error(code as i32).to_string();
        Self {
            kind: ErrorKind::Win32(code),
            operation,
            message: format!("{detail} (code {code})"),
        }
    }

    /// Creates an [`ErrorKind::HResult`] error from an HRESULT.
    pub fn hresult(operation: &'static str, hr: i32) -> Self {
        Self {
            kind: ErrorKind::HResult(hr),
            operation,
            message: format!("HRESULT {hr:#010x}"),
        }
    }

    /// Returns the error classification.
    pub fn kind(&self) -> &ErrorKind {
        &self.kind
    }

    /// Returns the name of the primitive that failed.
    pub fn operation(&self) -> &'static str {
        self.operation
    }

    /// Returns the human-readable detail string.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns `true` when the error is [`ErrorKind::Unsupported`].
    pub fn is_unsupported(&self) -> bool {
        self.kind.is_unsupported()
    }
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.operation, self.kind, self.message)
    }
}

impl std::error::Error for PlatformError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_error_is_marked() {
        let error = PlatformError::unsupported("tray_icon");
        assert!(error.is_unsupported());
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        assert_eq!(error.operation(), "tray_icon");
        assert!(error.to_string().contains("tray_icon"));
    }

    #[test]
    fn win32_error_preserves_code() {
        let error = PlatformError::win32("register_hotkey", 1409);
        assert_eq!(error.kind(), &ErrorKind::Win32(1409));
        assert!(error.to_string().contains("1409"));
    }

    #[test]
    fn hresult_error_preserves_code() {
        let error = PlatformError::hresult("taskbar", 0x8000_4005u32 as i32);
        assert_eq!(error.kind(), &ErrorKind::HResult(0x8000_4005u32 as i32));
        assert!(error.to_string().contains("0x80004005"));
    }
}
