//! System notifications, window flashing and tray balloon data models.
//!
//! Windows tray balloons are delivered through [`crate::TrayIcon::show_notification`]
//! (`Shell_NotifyIconW` with `NIF_INFO`). Window flashing uses `FlashWindowEx`.
//! [`show_toast`] displays a best-effort WinRT `Windows.UI.Notifications`
//! toast for an explicit AppUserModelID (the host must have registered a
//! matching shortcut/AppUserModelID). Toast **activation** callbacks are not
//! handled here: the host owns `ToastNotification` event wiring and COM
//! activation registration. The tray-balloon fallback works without an
//! installed shortcut or AppUserModelID.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Severity/icon used for a tray balloon notification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    /// Informational balloon (`NIIF_INFO`).
    #[default]
    Info,
    /// Warning balloon (`NIIF_WARNING`).
    Warning,
    /// Error balloon (`NIIF_ERROR`).
    Error,
}

/// A title/body notification payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// Short notification title (truncated to the Win32 tray limit).
    pub title: String,
    /// Notification body text (truncated to the Win32 tray limit).
    pub body: String,
    /// Balloon icon/severity.
    pub kind: NotificationKind,
}

impl Notification {
    /// Creates an informational notification.
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            kind: NotificationKind::Info,
        }
    }

    /// Sets the notification kind.
    pub fn kind(mut self, kind: NotificationKind) -> Self {
        self.kind = kind;
        self
    }
}

/// Options for [`flash_window`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlashOptions {
    /// Number of flashes when `until_focused` is `false`. Zero with
    /// `until_focused = false` stops an existing flash.
    pub count: u32,
    /// Keep flashing until the window is brought to the foreground.
    pub until_focused: bool,
    /// Flash the window caption/taskbar button.
    pub flash_caption: bool,
    /// Flash the taskbar tray button.
    pub flash_tray: bool,
}

impl Default for FlashOptions {
    fn default() -> Self {
        Self {
            count: 3,
            until_focused: false,
            flash_caption: true,
            flash_tray: true,
        }
    }
}

impl FlashOptions {
    /// Stops an active flash.
    pub const fn stop() -> Self {
        Self {
            count: 0,
            until_focused: false,
            flash_caption: false,
            flash_tray: false,
        }
    }
}

/// Flashes a window's caption/taskbar entry using `FlashWindowEx`.
pub fn flash_window(window: WindowHandle, options: FlashOptions) -> Result<(), PlatformError> {
    validate_window("flash_window", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FlashWindowEx, FLASHWINFO, FLASHW_ALL, FLASHW_CAPTION, FLASHW_STOP, FLASHW_TIMERNOFG,
            FLASHW_TRAY,
        };
        let mut flags: u32 = 0;
        if options.until_focused {
            if options.flash_caption {
                flags |= FLASHW_CAPTION;
            }
            if options.flash_tray {
                flags |= FLASHW_TRAY;
            }
            if flags == 0 {
                flags = FLASHW_ALL;
            }
            flags |= FLASHW_TIMERNOFG;
        } else if options.count == 0 {
            flags = FLASHW_STOP;
        } else {
            if options.flash_caption {
                flags |= FLASHW_CAPTION;
            }
            if options.flash_tray {
                flags |= FLASHW_TRAY;
            }
            if flags == 0 {
                flags = FLASHW_ALL;
            }
        }
        let hwnd = crate::win::sys_hwnd(window);
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) } == 0 {
            return Err(PlatformError::invalid_input(
                "flash_window",
                "window handle is not a valid window",
            ));
        }
        let info = FLASHWINFO {
            cbSize: u32::try_from(std::mem::size_of::<FLASHWINFO>()).unwrap_or(u32::MAX),
            hwnd,
            dwFlags: flags,
            uCount: options.count,
            dwTimeout: 0,
        };
        // FlashWindowEx reports whether the window was active before the call
        // rather than success/failure; failure is only possible with an invalid
        // window, which was checked above.
        unsafe {
            FlashWindowEx(&info);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = options;
        Err(PlatformError::unsupported("flash_window"))
    }
}

/// Stops flashing a window previously started with [`flash_window`].
pub fn stop_flash(window: WindowHandle) -> Result<(), PlatformError> {
    validate_window("stop_flash", window)?;
    flash_window(window, FlashOptions::stop())
}

/// Maximum length of an AppUserModelID in characters (Win32 limit).
pub const MAX_APP_USER_MODEL_ID_LEN: usize = 128;

pub(crate) fn validate_app_user_model_id(app_id: &str) -> Result<(), PlatformError> {
    if app_id.trim().is_empty() {
        return Err(PlatformError::invalid_input(
            "toast",
            "app_user_model_id must not be empty",
        ));
    }
    if app_id.chars().count() > MAX_APP_USER_MODEL_ID_LEN {
        return Err(PlatformError::invalid_input(
            "toast",
            format!("app_user_model_id must be at most {MAX_APP_USER_MODEL_ID_LEN} characters"),
        ));
    }
    if app_id
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(PlatformError::invalid_input(
            "toast",
            "app_user_model_id must not contain control characters or whitespace",
        ));
    }
    Ok(())
}

fn escape_toast_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 rejects most C0 controls; keep tab/LF/CR and replace
            // anything else with a space so user text cannot break parsing.
            '\t' | '\n' | '\r' => out.push(ch),
            ch if ch.is_control() => out.push(' '),
            ch => out.push(ch),
        }
    }
    out
}

/// Builds the escaped WinRT toast XML payload for a title/body pair.
///
/// Pure helper exposed for hosts that want to customize the template; the
/// result is a `ToastText02` document with the title in text slot 1 and the
/// body in slot 2.
pub fn toast_xml(title: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastText02\"><text id=\"1\">{}</text><text id=\"2\">{}</text></binding></visual></toast>",
        escape_toast_text(title),
        escape_toast_text(body)
    )
}

/// Shows a best-effort WinRT toast notification bound to `app_user_model_id`.
///
/// The host must have registered an AppUserModelID (for example via a Start
/// Menu shortcut) matching `app_user_model_id`; Windows rejects unknown IDs
/// with a structured [`ErrorKind::HResult`](crate::ErrorKind::HResult). No
/// PowerShell/process spawning is used. Toast activation/clicks are not wired
/// by this helper; use `TrayIcon::show_notification` as a fallback that does
/// not require a registered AppUserModelID. Non-Windows targets return
/// [`ErrorKind::Unsupported`](crate::ErrorKind::Unsupported) after validation.
pub fn show_toast(
    app_user_model_id: &str,
    notification: &Notification,
) -> Result<(), PlatformError> {
    validate_app_user_model_id(app_user_model_id)?;
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Data::Xml::Dom::XmlDocument;
        use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

        let xml = XmlDocument::new()
            .map_err(|error| crate::win::map_windows_error("toast_xml", error))?;
        xml.LoadXml(&HSTRING::from(toast_xml(
            &notification.title,
            &notification.body,
        )))
        .map_err(|error| crate::win::map_windows_error("toast_xml", error))?;
        let toast = ToastNotification::CreateToastNotification(&xml)
            .map_err(|error| crate::win::map_windows_error("toast", error))?;
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_user_model_id))
                .map_err(|error| crate::win::map_windows_error("toast", error))?;
        notifier
            .Show(&toast)
            .map_err(|error| crate::win::map_windows_error("toast", error))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = notification;
        Err(PlatformError::unsupported("toast"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn notification_builder_sets_kind() {
        let notification = Notification::new("Title", "Body").kind(NotificationKind::Warning);
        assert_eq!(notification.title, "Title");
        assert_eq!(notification.body, "Body");
        assert_eq!(notification.kind, NotificationKind::Warning);
        assert_eq!(Notification::new("a", "b").kind, NotificationKind::Info);
    }

    #[test]
    fn flash_options_default_and_stop() {
        let defaults = FlashOptions::default();
        assert_eq!(defaults.count, 3);
        assert!(defaults.flash_caption && defaults.flash_tray);
        let stop = FlashOptions::stop();
        assert_eq!(stop.count, 0);
        assert!(!stop.until_focused);
    }

    #[test]
    fn flash_window_rejects_null_handle() {
        let error = flash_window(WindowHandle::from_raw(0), FlashOptions::default()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        let error = stop_flash(WindowHandle::from_raw(0)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(windows))]
    #[test]
    fn flash_window_reports_unsupported_off_windows() {
        let error = flash_window(WindowHandle::from_raw(1), FlashOptions::default()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[test]
    fn toast_xml_escapes_user_text_and_controls() {
        let xml = toast_xml("A & B <tag>", "line\nbreak\u{0007}end");
        assert!(xml.contains("A &amp; B &lt;tag&gt;"));
        assert!(xml.contains("line\nbreak end"));
        assert!(xml.contains("<text id=\"1\">"));
        assert!(xml.contains("<text id=\"2\">"));
        assert!(!xml.contains("<tag>"));
    }

    #[test]
    fn toast_validates_app_user_model_id() {
        let notification = Notification::new("Title", "Body");
        for bad in ["", "   ", "bad id", "line\nbreak"] {
            let error = show_toast(bad, &notification).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput, "id {bad:?}");
        }
        let long = "a".repeat(MAX_APP_USER_MODEL_ID_LEN + 1);
        assert_eq!(
            show_toast(&long, &notification).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn show_toast_reports_unsupported_off_windows() {
        let error = show_toast("Company.Product", &Notification::new("Title", "Body")).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(windows)]
    #[test]
    fn flash_window_smoke() {
        let window = crate::win::HiddenTestWindow::new().expect("hidden test window");
        flash_window(
            window.handle(),
            FlashOptions {
                count: 1,
                ..FlashOptions::default()
            },
        )
        .expect("FlashWindowEx");
        stop_flash(window.handle()).expect("stop FlashWindowEx");
    }
}
