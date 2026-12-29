//! System notifications through `UNUserNotificationCenter`.
//!
//! [`show_notification`] validates title/body/identifier, requests alert and
//! sound authorization once on a best-effort basis, builds an immediate
//! `UNNotificationRequest` (nil trigger) and submits it to the current
//! notification center. The call returns once the request has been handed to
//! the system; delivery and authorization outcomes are asynchronous.
//!
//! UserNotifications aborts the process outside an application bundle, so
//! the implementation checks `NSBundle.mainBundle.bundleIdentifier` first and
//! returns [`crate::ErrorKind::Unavailable`] for unbundled processes. Real
//! banners also require a signed/bundled host with a notification
//! entitlement/profile; click activation is host-wired through the
//! `UNUserNotificationCenterDelegate` that the host (for example GPUI)
//! owns. On non-macOS targets valid input returns
//! [`crate::ErrorKind::Unsupported`].

use std::sync::atomic::{AtomicU64, Ordering};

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

/// Validates notification inputs without touching the notification center.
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

/// Shows an immediate system notification.
///
/// `identifier` groups/replaces pending notifications with the same id; when
/// `None`, [`default_notification_identifier`] is used. Authorization is
/// requested once per process on a best-effort basis; denial is not treated
/// as an error because macOS stores the setting asynchronously.
pub fn show_notification(
    title: &str,
    body: &str,
    identifier: Option<&str>,
) -> Result<(), PlatformError> {
    validate_notification(title, body, identifier)?;
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::AtomicBool;

        use block2::RcBlock;
        use objc2::runtime::Bool;
        use objc2_foundation::{NSBundle, NSError, NSString};
        use objc2_user_notifications::{
            UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
            UNNotificationSound, UNUserNotificationCenter,
        };

        static AUTHORIZATION_REQUESTED: AtomicBool = AtomicBool::new(false);

        // UserNotifications terminates the process when there is no bundle
        // identifier; check first so CLI/test hosts get a structured error.
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err(PlatformError::unavailable(
                "show_notification",
                "macOS notifications require an application bundle with a CFBundleIdentifier",
            ));
        }

        let center = UNUserNotificationCenter::currentNotificationCenter();
        if !AUTHORIZATION_REQUESTED.swap(true, Ordering::SeqCst) {
            let completion = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &completion,
            );
        }

        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let sound = UNNotificationSound::defaultSound();
        content.setSound(Some(&sound));

        let identifier = identifier.map_or_else(default_notification_identifier, str::to_owned);
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&identifier),
            &content,
            None,
        );
        let completion = RcBlock::new(|_error: *mut NSError| {});
        center.addNotificationRequest_withCompletionHandler(&request, Some(&completion));
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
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

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn reports_unsupported_off_macos() {
        let error = show_notification("Title", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = show_notification("", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unbundled_host_reports_unavailable_or_delivers() {
        // Validation runs first and never touches UserNotifications.
        let error = show_notification("", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        // Unbundled test binaries must get a structured Unavailable error
        // instead of triggering UserNotifications' process abort. If a host
        // ever runs this test bundled, a submitted request is acceptable too.
        match show_notification("Trel test", "Notification smoke", Some("trel-test")) {
            Ok(()) => {}
            Err(error) => assert_eq!(error.kind(), &ErrorKind::Unavailable),
        }
    }
}
