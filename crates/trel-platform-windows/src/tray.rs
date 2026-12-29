//! Tray icon lifecycle, context menu display and notification balloon support.
//!
//! The icon is owned by a host window. The host can either forward the
//! configured callback message from its window procedure to
//! [`TrayIcon::handle_message`], or call [`TrayIcon::poll_events`] to peek
//! pending callback messages from the thread queue.

#[cfg(any(windows, test))]
use crate::error::ErrorKind;
use crate::error::PlatformError;
#[cfg(windows)]
use crate::menu::MenuItem;
use crate::menu::TrayMenu;
use crate::notifications::Notification;
#[cfg(windows)]
use crate::notifications::NotificationKind;
use crate::window::{validate_window, WindowHandle};
#[cfg(windows)]
use std::collections::VecDeque;

/// Default callback message (`WM_APP + 0x100`) used by [`TrayOptions`].
pub const DEFAULT_TRAY_CALLBACK_MESSAGE: u32 = 0x8100;

const BALLOON_TITLE_MAX_UTF16: usize = 63;
const BALLOON_BODY_MAX_UTF16: usize = 255;

/// Events decoded from tray callback messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrayEvent {
    /// Left click / selection (`NIN_SELECT`, `NIN_KEYSELECT` or `WM_LBUTTONUP`).
    Click,
    /// Left double click (`WM_LBUTTONDBLCLK`).
    DoubleClick,
    /// Right click / context menu request (`WM_RBUTTONUP` or `WM_CONTEXTMENU`).
    RightClick,
    /// A balloon notification was shown.
    BalloonShown,
    /// A balloon notification was hidden.
    BalloonHidden,
    /// A balloon notification timed out.
    BalloonTimeout,
    /// The user clicked a balloon notification.
    BalloonClicked,
    /// Tray popup opened (`NIN_POPUPOPEN`).
    PopupOpen,
    /// Tray popup closed (`NIN_POPUPCLOSE`).
    PopupClose,
    /// Any other notification code (for example legacy mouse move events).
    Unknown(u32),
}

impl TrayEvent {
    /// Decodes the shell notification code from the low word of `lParam`.
    pub fn from_notify_code(code: u32) -> Self {
        match code {
            0x0202 | 0x0400 | 0x0401 => TrayEvent::Click,
            0x0203 => TrayEvent::DoubleClick,
            0x0205 | 0x007B => TrayEvent::RightClick,
            0x0402 => TrayEvent::BalloonShown,
            0x0403 => TrayEvent::BalloonHidden,
            0x0404 => TrayEvent::BalloonTimeout,
            0x0405 => TrayEvent::BalloonClicked,
            0x0406 => TrayEvent::PopupOpen,
            0x0407 => TrayEvent::PopupClose,
            other => TrayEvent::Unknown(other),
        }
    }
}

/// Options for adding a tray icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayOptions {
    /// Icon identifier within the owner window.
    pub id: u32,
    /// Tooltip text (truncated to 127 UTF-16 code units by Win32).
    pub tooltip: String,
    /// Application-defined callback message (`0x8000..=0xBFFF`).
    pub callback_message: u32,
    /// Optional raw `HICON` handle (`isize`); `None` uses the stock
    /// application icon.
    pub icon: Option<isize>,
}

impl Default for TrayOptions {
    fn default() -> Self {
        Self {
            id: 1,
            tooltip: String::new(),
            callback_message: DEFAULT_TRAY_CALLBACK_MESSAGE,
            icon: None,
        }
    }
}

impl TrayOptions {
    /// Creates default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the icon id.
    pub fn id(mut self, id: u32) -> Self {
        self.id = id;
        self
    }

    /// Sets the tooltip text.
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = tooltip.into();
        self
    }

    /// Sets the callback message.
    pub fn callback_message(mut self, message: u32) -> Self {
        self.callback_message = message;
        self
    }

    /// Sets a raw `HICON` handle. Zero is treated as `None`.
    pub fn icon(mut self, icon: Option<isize>) -> Self {
        self.icon = icon.filter(|&handle| handle != 0);
        self
    }
}

fn validate_options(options: &TrayOptions) -> Result<(), PlatformError> {
    if !(0x8000..=0xBFFF).contains(&options.callback_message) {
        return Err(PlatformError::invalid_input(
            "tray_icon",
            format!(
                "callback_message {:#x} must be an application-defined message in 0x8000..=0xBFFF",
                options.callback_message
            ),
        ));
    }
    Ok(())
}

/// A tray (notification area) icon attached to a host window.
#[derive(Debug)]
pub struct TrayIcon {
    #[cfg(windows)]
    owner: WindowHandle,
    #[cfg(windows)]
    id: u32,
    #[cfg(windows)]
    callback_message: u32,
    #[cfg(windows)]
    added: bool,
    #[cfg(windows)]
    events: VecDeque<TrayEvent>,
    #[cfg(not(windows))]
    _private: (),
}

impl TrayIcon {
    /// Adds a tray icon for `owner` using `Shell_NotifyIconW(NIM_ADD)`.
    pub fn add(owner: WindowHandle, options: TrayOptions) -> Result<Self, PlatformError> {
        validate_window("tray_icon", owner)?;
        validate_options(&options)?;
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NOTIFYICONDATAW,
            };
            let icon = options
                .icon
                .filter(|&handle| handle != 0)
                .map(|handle| handle as windows_sys::Win32::UI::WindowsAndMessaging::HICON)
                .or_else(|| {
                    let default = crate::win::load_default_icon();
                    (!default.is_null()).then_some(default)
                });
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: crate::win::sys_hwnd(owner),
                uID: options.id,
                uFlags: NIF_MESSAGE | NIF_TIP | if icon.is_some() { NIF_ICON } else { 0 },
                uCallbackMessage: options.callback_message,
                hIcon: icon.unwrap_or(std::ptr::null_mut()),
                ..Default::default()
            };
            crate::win::copy_to_fixed_wide(&mut data.szTip, &options.tooltip);
            crate::win::clear_last_error();
            if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
                return Err(tray_os_error("tray_add"));
            }
            Ok(Self {
                owner,
                id: options.id,
                callback_message: options.callback_message,
                added: true,
                events: VecDeque::new(),
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (owner, options);
            Err(PlatformError::unsupported("tray_icon"))
        }
    }

    /// Returns the icon id.
    pub fn id(&self) -> u32 {
        #[cfg(windows)]
        {
            self.id
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    /// Returns the callback message configured for this icon.
    pub fn callback_message(&self) -> u32 {
        #[cfg(windows)]
        {
            self.callback_message
        }
        #[cfg(not(windows))]
        {
            DEFAULT_TRAY_CALLBACK_MESSAGE
        }
    }

    /// Returns `true` while the icon is registered with the shell.
    pub fn is_added(&self) -> bool {
        #[cfg(windows)]
        {
            self.added
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Updates the tooltip with `NIM_MODIFY`.
    pub fn set_tooltip(&mut self, tooltip: &str) -> Result<(), PlatformError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::{
                Shell_NotifyIconW, NIF_TIP, NIM_MODIFY, NOTIFYICONDATAW,
            };
            if !self.added {
                return Err(not_added("tray_tooltip"));
            }
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: crate::win::sys_hwnd(self.owner),
                uID: self.id,
                uFlags: NIF_TIP,
                ..Default::default()
            };
            crate::win::copy_to_fixed_wide(&mut data.szTip, tooltip);
            crate::win::clear_last_error();
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
                return Err(tray_os_error("tray_tooltip"));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = tooltip;
            Err(PlatformError::unsupported("tray_tooltip"))
        }
    }

    /// Updates the icon handle with `NIM_MODIFY`.
    pub fn set_icon(&mut self, icon: Option<isize>) -> Result<(), PlatformError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::{
                Shell_NotifyIconW, NIF_ICON, NIM_MODIFY, NOTIFYICONDATAW,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::HICON;
            if !self.added {
                return Err(not_added("tray_icon_update"));
            }
            let icon = icon.filter(|&handle| handle != 0).or_else(|| {
                let default = crate::win::load_default_icon();
                (!default.is_null()).then_some(default as isize)
            });
            let Some(handle) = icon else {
                return Err(PlatformError::new(
                    ErrorKind::Unavailable,
                    "tray_icon_update",
                    "no icon handle and no stock application icon is available",
                ));
            };
            let data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: crate::win::sys_hwnd(self.owner),
                uID: self.id,
                uFlags: NIF_ICON,
                hIcon: handle as HICON,
                ..Default::default()
            };
            crate::win::clear_last_error();
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
                return Err(tray_os_error("tray_icon_update"));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = icon;
            Err(PlatformError::unsupported("tray_icon_update"))
        }
    }

    /// Shows a tray balloon notification using `NIF_INFO`.
    pub fn show_notification(&self, notification: &Notification) -> Result<(), PlatformError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::{
                Shell_NotifyIconW, NIF_INFO, NIIF_ERROR, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
                NIIF_WARNING, NIM_MODIFY, NOTIFYICONDATAW,
            };
            if !self.added {
                return Err(not_added("tray_notification"));
            }
            let severity = match notification.kind {
                NotificationKind::Info => NIIF_INFO,
                NotificationKind::Warning => NIIF_WARNING,
                NotificationKind::Error => NIIF_ERROR,
            };
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: crate::win::sys_hwnd(self.owner),
                uID: self.id,
                uFlags: NIF_INFO,
                dwInfoFlags: severity | NIIF_RESPECT_QUIET_TIME,
                ..Default::default()
            };
            crate::win::copy_to_fixed_wide(&mut data.szInfoTitle, &notification.title);
            crate::win::copy_to_fixed_wide(&mut data.szInfo, &notification.body);
            crate::win::clear_last_error();
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
                return Err(tray_os_error("tray_notification"));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = notification;
            Err(PlatformError::unsupported("tray_notification"))
        }
    }

    /// Removes the icon from the notification area.
    pub fn remove(&mut self) -> Result<(), PlatformError> {
        #[cfg(windows)]
        {
            if !self.added {
                return Err(not_added("tray_remove"));
            }
            delete_tray_icon(self.owner, self.id)?;
            self.added = false;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("tray_remove"))
        }
    }

    /// Builds and displays `menu` as a native popup menu at the cursor.
    ///
    /// Returns the selected action id, or `None` when the menu was dismissed
    /// or `TPM_RETURNCMD` reported `0`.
    pub fn show_menu(&self, menu: &TrayMenu) -> Result<Option<u32>, PlatformError> {
        menu.validate()?;
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::POINT;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW,
                SetForegroundWindow, TrackPopupMenuEx, MF_CHECKED, MF_DISABLED, MF_GRAYED,
                MF_SEPARATOR, MF_STRING, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TPM_TOPALIGN, WM_NULL,
            };
            if !self.added {
                return Err(not_added("tray_menu"));
            }
            let hmenu = unsafe { CreatePopupMenu() };
            if hmenu.is_null() {
                return Err(tray_os_error("tray_menu"));
            }
            let result = (|| -> Result<Option<u32>, PlatformError> {
                for item in &menu.items {
                    match item {
                        MenuItem::Separator => {
                            if unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null()) } == 0
                            {
                                return Err(PlatformError::win32(
                                    "tray_menu",
                                    crate::win::last_error(),
                                ));
                            }
                        }
                        MenuItem::Action {
                            id,
                            label,
                            enabled,
                            checked,
                        } => {
                            let flags = MF_STRING
                                | if *checked { MF_CHECKED } else { 0 }
                                | if *enabled { 0 } else { MF_DISABLED | MF_GRAYED };
                            let wide = crate::win::to_wide(label);
                            if unsafe { AppendMenuW(hmenu, flags, *id as usize, wide.as_ptr()) }
                                == 0
                            {
                                return Err(PlatformError::win32(
                                    "tray_menu",
                                    crate::win::last_error(),
                                ));
                            }
                        }
                    }
                }
                let mut point = POINT::default();
                if unsafe { GetCursorPos(&mut point) } == 0 {
                    return Err(PlatformError::win32("tray_menu", crate::win::last_error()));
                }
                let owner = crate::win::sys_hwnd(self.owner);
                unsafe {
                    SetForegroundWindow(owner);
                }
                let selected = unsafe {
                    TrackPopupMenuEx(
                        hmenu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN,
                        point.x,
                        point.y,
                        owner,
                        std::ptr::null(),
                    )
                };
                unsafe {
                    PostMessageW(owner, WM_NULL, 0, 0);
                }
                if selected <= 0 {
                    Ok(None)
                } else {
                    Ok(Some(selected as u32))
                }
            })();
            unsafe {
                DestroyMenu(hmenu);
            }
            result
        }
        #[cfg(not(windows))]
        {
            let _ = menu;
            Err(PlatformError::unsupported("tray_menu"))
        }
    }

    /// Decodes a tray callback message; enqueues and returns the event.
    ///
    /// Returns `None` when `msg` is not this icon's callback message.
    pub fn handle_message(&mut self, msg: u32, wparam: usize, lparam: isize) -> Option<TrayEvent> {
        #[cfg(windows)]
        {
            if msg != self.callback_message {
                return None;
            }
            let code = (lparam as u32) & 0xFFFF;
            // Version 3 callbacks carry the icon id in wParam; version 4
            // callbacks carry the cursor x/y coordinates instead.
            if code < 0x0400 && wparam != self.id as usize {
                return None;
            }
            let event = TrayEvent::from_notify_code(code);
            self.events.push_back(event);
            Some(event)
        }
        #[cfg(not(windows))]
        {
            let _ = (msg, wparam, lparam);
            None
        }
    }

    /// Peeks pending callback messages for this icon from the message queue.
    pub fn poll_events(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE};
            loop {
                let mut message = MSG::default();
                let has_message = unsafe {
                    PeekMessageW(
                        &mut message,
                        crate::win::sys_hwnd(self.owner),
                        self.callback_message,
                        self.callback_message,
                        PM_REMOVE,
                    )
                };
                if has_message == 0 {
                    break;
                }
                let code = (message.lParam as u32) & 0xFFFF;
                if code >= 0x0400 || message.wParam == self.id as usize {
                    self.events.push_back(TrayEvent::from_notify_code(code));
                }
            }
        }
    }

    /// Drains queued events, peeking pending callback messages first.
    pub fn drain_events(&mut self) -> Vec<TrayEvent> {
        #[cfg(windows)]
        {
            self.poll_events();
            self.events.drain(..).collect()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    /// Peeks pending callback messages and returns the oldest event.
    pub fn poll_event(&mut self) -> Option<TrayEvent> {
        #[cfg(windows)]
        {
            self.poll_events();
            self.events.pop_front()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

#[cfg(windows)]
fn not_added(operation: &'static str) -> PlatformError {
    PlatformError::new(
        ErrorKind::NotFound,
        operation,
        "tray icon is not currently added",
    )
}

#[cfg(windows)]
fn tray_os_error(operation: &'static str) -> PlatformError {
    let code = crate::win::last_error();
    if code == 0 {
        PlatformError::new(
            ErrorKind::Unavailable,
            operation,
            "Shell_NotifyIconW failed (taskbar/Explorer may be unavailable)",
        )
    } else {
        PlatformError::win32(operation, code)
    }
}

#[cfg(windows)]
fn delete_tray_icon(owner: WindowHandle, id: u32) -> Result<(), PlatformError> {
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIM_DELETE, NOTIFYICONDATAW};
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: crate::win::sys_hwnd(owner),
        uID: id,
        ..Default::default()
    };
    crate::win::clear_last_error();
    if unsafe { Shell_NotifyIconW(NIM_DELETE, &data) } == 0 {
        return Err(tray_os_error("tray_remove"));
    }
    Ok(())
}

#[cfg(windows)]
impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            let _ = delete_tray_icon(self.owner, self.id);
            self.added = false;
        }
    }
}

/// Returns the Win32 balloon title limit in UTF-16 code units.
pub const fn balloon_title_limit() -> usize {
    BALLOON_TITLE_MAX_UTF16
}

/// Returns the Win32 balloon body limit in UTF-16 code units.
pub const fn balloon_body_limit() -> usize {
    BALLOON_BODY_MAX_UTF16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_codes_decode_to_events() {
        assert_eq!(TrayEvent::from_notify_code(0x0400), TrayEvent::Click);
        assert_eq!(TrayEvent::from_notify_code(0x0202), TrayEvent::Click);
        assert_eq!(TrayEvent::from_notify_code(0x0203), TrayEvent::DoubleClick);
        assert_eq!(TrayEvent::from_notify_code(0x0205), TrayEvent::RightClick);
        assert_eq!(TrayEvent::from_notify_code(0x007B), TrayEvent::RightClick);
        assert_eq!(TrayEvent::from_notify_code(0x0402), TrayEvent::BalloonShown);
        assert_eq!(
            TrayEvent::from_notify_code(0x0403),
            TrayEvent::BalloonHidden
        );
        assert_eq!(
            TrayEvent::from_notify_code(0x0404),
            TrayEvent::BalloonTimeout
        );
        assert_eq!(
            TrayEvent::from_notify_code(0x0405),
            TrayEvent::BalloonClicked
        );
        assert_eq!(TrayEvent::from_notify_code(0x0406), TrayEvent::PopupOpen);
        assert_eq!(TrayEvent::from_notify_code(0x0407), TrayEvent::PopupClose);
        assert_eq!(
            TrayEvent::from_notify_code(0x1234),
            TrayEvent::Unknown(0x1234)
        );
    }

    #[test]
    fn options_builder_and_validation() {
        let options = TrayOptions::new()
            .id(7)
            .tooltip("Trel")
            .callback_message(0x8200)
            .icon(Some(0))
            .icon(Some(42));
        assert_eq!(options.id, 7);
        assert_eq!(options.tooltip, "Trel");
        assert_eq!(options.callback_message, 0x8200);
        assert_eq!(options.icon, Some(42));
        assert_eq!(TrayOptions::default().icon, None);

        let error = TrayIcon::add(WindowHandle::from_raw(0), options.clone()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let bad_message = TrayOptions::new().callback_message(0x0010);
        let error = TrayIcon::add(WindowHandle::from_raw(1), bad_message).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[test]
    fn balloon_limits_match_win32_buffers() {
        assert_eq!(balloon_title_limit(), 63);
        assert_eq!(balloon_body_limit(), 255);
    }

    #[cfg(not(windows))]
    #[test]
    fn add_reports_unsupported_off_windows() {
        let error = TrayIcon::add(WindowHandle::from_raw(1), TrayOptions::default()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(windows)]
    #[test]
    fn tray_smoke() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};
        let window = crate::win::HiddenTestWindow::new().expect("hidden test window");
        let options = TrayOptions::new().tooltip("trel platform test").id(99);
        let callback = options.callback_message;
        match TrayIcon::add(window.handle(), options) {
            Ok(mut tray) => {
                tray.set_tooltip("trel updated").expect("tooltip update");
                tray.set_icon(None).expect("icon update");
                let message = tray
                    .handle_message(callback, tray.id() as usize, WM_LBUTTONUP as isize)
                    .expect("decoded click");
                assert_eq!(message, TrayEvent::Click);
                assert_eq!(tray.poll_event(), Some(TrayEvent::Click));

                unsafe {
                    PostMessageW(
                        window.raw(),
                        callback,
                        tray.id() as usize,
                        WM_LBUTTONUP as isize,
                    );
                }
                assert_eq!(tray.poll_event(), Some(TrayEvent::Click));
                tray.remove().expect("remove tray icon");
                assert!(!tray.is_added());
            }
            Err(err) => {
                // Service sessions without Explorer cannot create tray icons;
                // the API failure must still be a structured OS error.
                assert!(matches!(
                    err.kind(),
                    ErrorKind::Win32(_) | ErrorKind::Unavailable
                ));
            }
        }
    }
}
