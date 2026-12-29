//! Dock badge and user-attention helpers.
//!
//! [`set_dock_badge`] updates `NSApplication.dockTile.badgeLabel` (passing
//! `None` clears the badge) and refreshes the tile with `display`.
//! [`request_user_attention`] bounces the Dock icon via
//! `requestUserAttention:` using either the critical bounce
//! (`NSCriticalRequest`) or a single informational bounce
//! (`NSInformationalRequest`) and returns the AppKit request id, which can be
//! passed to [`cancel_user_attention`].
//!
//! These calls touch `NSApplication` and must run on the main thread; other
//! threads receive [`crate::ErrorKind::Unavailable`]. Non-macOS targets return
//! [`crate::ErrorKind::Unsupported`] after validating inputs.

use crate::error::PlatformError;

/// Maximum dock badge label length in Unicode scalar values.
pub const MAX_DOCK_BADGE_LEN: usize = 64;

/// Validates a Dock badge label (`None` clears the badge).
pub fn validate_dock_badge(label: Option<&str>) -> Result<(), PlatformError> {
    let Some(label) = label else {
        return Ok(());
    };
    if label.trim().is_empty() {
        return Err(PlatformError::invalid_input(
            "dock_badge",
            "badge label must not be empty (pass None to clear the badge)",
        ));
    }
    if label.chars().count() > MAX_DOCK_BADGE_LEN {
        return Err(PlatformError::invalid_input(
            "dock_badge",
            format!("badge label must be at most {MAX_DOCK_BADGE_LEN} characters"),
        ));
    }
    if label.chars().any(char::is_control) {
        return Err(PlatformError::invalid_input(
            "dock_badge",
            "badge label must not contain control characters",
        ));
    }
    Ok(())
}

/// Sets or clears the Dock tile badge label.
pub fn set_dock_badge(label: Option<&str>) -> Result<(), PlatformError> {
    validate_dock_badge(label)?;
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSApplication;
        use objc2_foundation::NSString;

        let mtm = crate::require_main_thread("dock_badge")?;
        let app = NSApplication::sharedApplication(mtm);
        let dock_tile = app.dockTile();
        match label {
            Some(label) => {
                let ns_label = NSString::from_str(label);
                dock_tile.setBadgeLabel(Some(&ns_label));
            }
            None => dock_tile.setBadgeLabel(None),
        }
        dock_tile.display();
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = label;
        Err(PlatformError::unsupported("dock_badge"))
    }
}

/// Returns the current Dock tile badge label, if any.
pub fn dock_badge() -> Result<Option<String>, PlatformError> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSApplication;

        let mtm = crate::require_main_thread("dock_badge_query")?;
        let app = NSApplication::sharedApplication(mtm);
        Ok(app.dockTile().badgeLabel().map(|label| label.to_string()))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("dock_badge_query"))
    }
}

/// Requests user attention by bouncing the Dock icon.
///
/// `critical = true` bounces the icon until the application is activated
/// (`NSCriticalRequest`); `false` bounces it once (`NSInformationalRequest`).
/// Returns the AppKit request id (which may be `0` when the application is
/// already active).
pub fn request_user_attention(critical: bool) -> Result<usize, PlatformError> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};

        let mtm = crate::require_main_thread("request_user_attention")?;
        let request_type = if critical {
            NSRequestUserAttentionType::CriticalRequest
        } else {
            NSRequestUserAttentionType::InformationalRequest
        };
        let request = NSApplication::sharedApplication(mtm).requestUserAttention(request_type);
        usize::try_from(request).map_err(|_| {
            PlatformError::unavailable(
                "request_user_attention",
                format!("AppKit returned negative attention request id {request}"),
            )
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = critical;
        Err(PlatformError::unsupported("request_user_attention"))
    }
}

/// Cancels a request returned by [`request_user_attention`].
///
/// A `request` of `0` is a no-op (AppKit returns `0` when already active).
pub fn cancel_user_attention(request: usize) -> Result<(), PlatformError> {
    let request_i = isize::try_from(request).map_err(|_| {
        PlatformError::invalid_input(
            "cancel_user_attention",
            "attention request id is out of range",
        )
    })?;
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSApplication;

        let mtm = crate::require_main_thread("cancel_user_attention")?;
        if request_i != 0 {
            NSApplication::sharedApplication(mtm).cancelUserAttentionRequest(request_i);
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = request_i;
        Err(PlatformError::unsupported("cancel_user_attention"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn validates_badge_labels() {
        validate_dock_badge(None).expect("clearing is valid");
        validate_dock_badge(Some("1")).expect("digit label");
        validate_dock_badge(Some("99+")).expect("suffix label");
        validate_dock_badge(Some("NEW")).expect("text label");
        let max = "a".repeat(MAX_DOCK_BADGE_LEN);
        validate_dock_badge(Some(&max)).expect("max length label");

        for label in ["", "   ", "bad\nlabel", "bad\0label"] {
            let error = validate_dock_badge(Some(label)).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput, "label {label:?}");
        }
        let too_long = "a".repeat(MAX_DOCK_BADGE_LEN + 1);
        let error = set_dock_badge(Some(&too_long)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[test]
    fn rejects_out_of_range_attention_ids() {
        if usize::BITS > isize::BITS {
            let error = cancel_user_attention(usize::MAX).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn reports_unsupported_off_macos() {
        assert_eq!(
            set_dock_badge(Some("1")).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(dock_badge().unwrap_err().kind(), &ErrorKind::Unsupported);
        assert_eq!(
            request_user_attention(true).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            cancel_user_attention(1).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn non_main_thread_reports_unavailable() {
        assert_eq!(
            set_dock_badge(Some("1")).unwrap_err().kind(),
            &ErrorKind::Unavailable
        );
        assert_eq!(dock_badge().unwrap_err().kind(), &ErrorKind::Unavailable);
        assert_eq!(
            request_user_attention(false).unwrap_err().kind(),
            &ErrorKind::Unavailable
        );
        assert_eq!(
            cancel_user_attention(1).unwrap_err().kind(),
            &ErrorKind::Unavailable
        );
        // Validation still runs before the thread check.
        assert_eq!(
            set_dock_badge(Some("")).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }
}
