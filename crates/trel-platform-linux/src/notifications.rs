//! System notifications through the FreeDesktop notification command.
//!
//! [`show_notification`] validates title/body/identifier with the same limits
//! as the macOS crate, then on Linux invokes `notify-send` (from libnotify)
//! directly with an argument array (never a shell) and a bounded timeout. A
//! missing `notify-send`, a failed exit (for example no notification daemon
//! or session bus) or a timeout maps to [`crate::ErrorKind::Unavailable`];
//! spawn errors with an errno map to [`crate::ErrorKind::OsError`]. Delivery
//! is best-effort and depends on a running FreeDesktop notification server
//! (`org.freedesktop.Notifications`) on the session bus. Click activation is
//! provider-defined and not exposed by `notify-send`; this crate does not
//! install an activation callback.
//!
//! `notify-send` has no portable replace-by-id option, so the `identifier`
//! argument is validated and used for the default identifier only; every call
//! posts a new notification. On non-Linux targets valid input returns
//! [`crate::ErrorKind::Unsupported`].

use std::sync::atomic::{AtomicU64, Ordering};

use crate::command::BackendStatus;
use crate::error::PlatformError;

/// Maximum notification title length in Unicode scalar values.
pub const MAX_NOTIFICATION_TITLE_LEN: usize = 128;
/// Maximum notification body length in Unicode scalar values.
pub const MAX_NOTIFICATION_BODY_LEN: usize = 1024;
/// Maximum notification identifier length in Unicode scalar values.
pub const MAX_NOTIFICATION_IDENTIFIER_LEN: usize = 128;

static NEXT_IDENTIFIER: AtomicU64 = AtomicU64::new(0);

/// Generates a process-unique request identifier for notifications posted
/// without an explicit identifier.
pub fn default_notification_identifier() -> String {
    let counter = NEXT_IDENTIFIER.fetch_add(1, Ordering::Relaxed);
    format!("trel-notification-{}-{counter}", std::process::id())
}

/// Returns a static snapshot of the `notify-send` backend.
///
/// `available` is `true` when `notify-send` is an executable file on `PATH`;
/// delivery still requires a notification daemon on the session bus.
pub fn backend_status() -> BackendStatus {
    #[cfg(target_os = "linux")]
    {
        if crate::command::tool_available("notify-send") {
            BackendStatus {
                available: true,
                backend: "notify-send",
                detail: "notify-send found on PATH; delivery requires a FreeDesktop notification daemon on the session bus",
            }
        } else {
            BackendStatus {
                available: false,
                backend: "notify-send",
                detail:
                    "notify-send is not installed on PATH (install libnotify-bin/libnotify-tools)",
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail: "notifications are only implemented on Linux in this crate",
        }
    }
}

fn validate_text(
    operation: &'static str,
    field: &'static str,
    value: &str,
    max_len: usize,
) -> Result<(), PlatformError> {
    if value.trim().is_empty() {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must not be empty"),
        ));
    }
    if value.chars().count() > max_len {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must be at most {max_len} characters"),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must not contain control characters"),
        ));
    }
    Ok(())
}

/// Validates notification inputs without touching the notification daemon.
pub fn validate_notification(
    title: &str,
    body: &str,
    identifier: Option<&str>,
) -> Result<(), PlatformError> {
    validate_text(
        "show_notification",
        "title",
        title,
        MAX_NOTIFICATION_TITLE_LEN,
    )?;
    validate_text("show_notification", "body", body, MAX_NOTIFICATION_BODY_LEN)?;
    if let Some(identifier) = identifier {
        validate_text(
            "show_notification",
            "identifier",
            identifier,
            MAX_NOTIFICATION_IDENTIFIER_LEN,
        )?;
    }
    Ok(())
}

/// Shows an immediate system notification with `notify-send`.
///
/// `title` and `body` are passed as separate arguments after `--` so values
/// starting with `-` are never interpreted as options. `identifier` is
/// validated (and [`default_notification_identifier`] exists for parity with
/// the macOS crate), but `notify-send` cannot replace an existing notification
/// by id; each call posts a new notification.
pub fn show_notification(
    title: &str,
    body: &str,
    identifier: Option<&str>,
) -> Result<(), PlatformError> {
    validate_notification(title, body, identifier)?;
    #[cfg(target_os = "linux")]
    {
        let _ = identifier;
        let args = vec![
            "--app-name=Trel".to_string(),
            "--urgency=normal".to_string(),
            "--".to_string(),
            title.to_string(),
            body.to_string(),
        ];
        let output = crate::command::run_tool(
            "show_notification",
            "notify-send",
            &args,
            None,
            crate::command::DEFAULT_TIMEOUT_MS,
        )?;
        if output.success {
            Ok(())
        } else {
            Err(output.unavailable("show_notification", "notify-send"))
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (title, body, identifier);
        Err(PlatformError::unsupported("show_notification"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn validates_title_body_and_identifier() {
        validate_notification("Build finished", "All checks passed", None).unwrap();
        validate_notification("Title", "Body", Some("build-status")).unwrap();

        for (title, body, id) in [
            ("", "Body", None),
            ("   ", "Body", None),
            ("\tTitle", "Body", None),
            ("Title", "", None),
            ("Title", "   ", None),
            ("Title", "Body\nline", None),
            ("Title", "Body", Some("")),
            ("Title", "Body", Some("   ")),
            ("Title", "Body", Some("bad\nid")),
        ] {
            let error = validate_notification(title, body, id).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::InvalidInput,
                "expected invalid input for {title:?}/{body:?}/{id:?}"
            );
        }

        let long_title = "t".repeat(MAX_NOTIFICATION_TITLE_LEN + 1);
        let error = validate_notification(&long_title, "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let long_body = "b".repeat(MAX_NOTIFICATION_BODY_LEN + 1);
        let error = validate_notification("Title", &long_body, None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let long_id = "i".repeat(MAX_NOTIFICATION_IDENTIFIER_LEN + 1);
        let error = validate_notification("Title", "Body", Some(&long_id)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let max_title = "t".repeat(MAX_NOTIFICATION_TITLE_LEN);
        let max_body = "b".repeat(MAX_NOTIFICATION_BODY_LEN);
        validate_notification(&max_title, &max_body, None).unwrap();
    }

    #[test]
    fn default_identifiers_are_unique_and_safe() {
        let first = default_notification_identifier();
        let second = default_notification_identifier();
        assert_ne!(first, second);
        assert!(!first.is_empty());
        assert!(!first.chars().any(char::is_control));
        validate_notification("Title", "Body", Some(&first)).unwrap();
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
    fn invalid_input_is_rejected_before_platform_dispatch() {
        assert_eq!(
            show_notification("", "Body", None).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            show_notification("Title", "Body\nline", None)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn reports_unsupported_off_linux() {
        let error = show_notification("Title", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = show_notification("Title", "Body", Some("id")).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn headless_notification_returns_ok_or_unavailable() {
        // Never panics: on a headless host the missing tool/daemon maps to a
        // structured error; on a desktop host a smoke notification is posted.
        match show_notification("Trel test", "Notification smoke", Some("trel-test")) {
            Ok(()) => {}
            Err(error) => assert!(
                matches!(error.kind(), ErrorKind::Unavailable | ErrorKind::OsError(_)),
                "unexpected error: {error}"
            ),
        }
    }
}
