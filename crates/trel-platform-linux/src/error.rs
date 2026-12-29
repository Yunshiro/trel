//! Structured platform errors shared by the Linux implementation and the
//! portable unsupported stubs.

use std::fmt;

/// Classification of a [`PlatformError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// The operation is not available on this target. Every non-Linux build
    /// returns this kind for platform APIs instead of failing to compile. A
    /// few features that are deliberately deferred on Linux (such as
    /// hide-on-deactivate or tray icons) also use this kind with a boundary
    /// explanation.
    Unsupported,
    /// Caller input (for example a hotkey string, notification label,
    /// instance name or tray menu item) is invalid.
    InvalidInput,
    /// The feature exists on Linux but the ambient session cannot provide it
    /// (for example no X11 display, a missing optional tool on `PATH`, no
    /// D-Bus session bus / notification daemon / Secret Service, or a
    /// subprocess timeout).
    Unavailable,
    /// No primary instance, activation listener or secret item exists for
    /// the given name or key.
    NotFound,
    /// A single-instance lock with the requested name is already held.
    AlreadyRunning,
    /// A raw POSIX errno returned by a platform call or subprocess spawn.
    OsError(i32),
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
            ErrorKind::InvalidInput => f.write_str("invalid input"),
            ErrorKind::Unavailable => f.write_str("unavailable"),
            ErrorKind::NotFound => f.write_str("not found"),
            ErrorKind::AlreadyRunning => f.write_str("already running"),
            ErrorKind::OsError(code) => write!(f, "os error {code}"),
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
    /// Creates an error for an operation that is not supported on this target
    /// (or is a documented boundary of the Linux implementation).
    pub fn unsupported(operation: &'static str) -> Self {
        Self {
            kind: ErrorKind::Unsupported,
            operation,
            message: format!("{operation} is not supported on this target"),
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

    /// Creates an [`ErrorKind::Unavailable`] error.
    pub fn unavailable(operation: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Unavailable, operation, message)
    }

    /// Creates an [`ErrorKind::NotFound`] error.
    pub fn not_found(operation: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, operation, message)
    }

    /// Creates an [`ErrorKind::AlreadyRunning`] error.
    pub fn already_running(operation: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::AlreadyRunning, operation, message)
    }

    /// Creates an [`ErrorKind::OsError`] error from a raw POSIX errno.
    pub fn os(operation: &'static str, code: i32) -> Self {
        let detail = std::io::Error::from_raw_os_error(code).to_string();
        Self {
            kind: ErrorKind::OsError(code),
            operation,
            message: format!("{detail} (code {code})"),
        }
    }

    /// Creates an [`ErrorKind::OsError`] error from an [`std::io::Error`],
    /// falling back to [`ErrorKind::Unavailable`] when it carries no errno.
    pub fn from_io(operation: &'static str, error: &std::io::Error) -> Self {
        match error.raw_os_error() {
            Some(code) => Self::os(operation, code),
            None => Self::unavailable(operation, error.to_string()),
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
    fn structured_constructors_preserve_kind() {
        let invalid = PlatformError::invalid_input("hotkey", "bad spec");
        assert_eq!(invalid.kind(), &ErrorKind::InvalidInput);
        assert_eq!(invalid.message(), "bad spec");

        assert_eq!(
            PlatformError::unavailable("hotkey", "no backend").kind(),
            &ErrorKind::Unavailable
        );
        assert_eq!(
            PlatformError::not_found("secret_load", "missing").kind(),
            &ErrorKind::NotFound
        );
        assert_eq!(
            PlatformError::already_running("single_instance", "busy").kind(),
            &ErrorKind::AlreadyRunning
        );
        assert!(!ErrorKind::NotFound.is_unsupported());
    }

    #[test]
    fn os_error_preserves_code() {
        let error = PlatformError::os("single_instance_lock", 13);
        assert_eq!(error.kind(), &ErrorKind::OsError(13));
        assert!(error.to_string().contains("13"));

        let io_error = std::io::Error::from_raw_os_error(2);
        let converted = PlatformError::from_io("single_instance_listen", &io_error);
        assert_eq!(converted.kind(), &ErrorKind::OsError(2));

        let other = std::io::Error::other("custom failure");
        let converted = PlatformError::from_io("single_instance_listen", &other);
        assert_eq!(converted.kind(), &ErrorKind::Unavailable);
        assert!(converted.message().contains("custom failure"));
    }
}
