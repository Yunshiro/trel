//! Windows desktop platform integration primitives for native Trel hosts.
//!
//! The crate covers the Windows platform gaps from `NATIVE_RENDERER_GAP.md`
//! section 5 while staying portable to compile everywhere:
//!
//! - **Tray icon and context menu** ([`TrayIcon`], [`TrayMenu`]): raw
//!   `Shell_NotifyIconW` lifecycle, popup menu display, balloon notifications
//!   and callback-message decoding / event polling.
//! - **Global hotkeys** ([`HotkeyManager`], [`Hotkey`]): spec parsing
//!   (`Ctrl+Shift+Space`), `RegisterHotKey` / `UnregisterHotKey`, and
//!   `WM_HOTKEY` dispatch or message queue polling.
//! - **Single instance** ([`SingleInstance`]): named mutex with RAII release
//!   plus hidden-window activation forwarding via `WM_COPYDATA`.
//! - **Notifications and taskbar** ([`flash_window`], [`TaskbarProgress`],
//!   [`TrayIcon::show_notification`]): `FlashWindowEx`, `ITaskbarList3`
//!   state/progress, and tray balloon fallback.
//! - **Window detail helpers**: DPI awareness ([`enable_dpi_awareness`]),
//!   dark title bar / caption color ([`set_dark_title_bar`]), IME candidate
//!   positioning ([`set_ime_caret_position`]), and an `HDROP` path helper
//!   ([`query_hdrop_paths`]).
//! - **Accessibility** ([`map_semantic_tree`], [`UiaBridge`]): pure
//!   semantic-tree → AccessKit conversion plus Windows UI Automation wiring
//!   through `accesskit_windows`.
//!
//! Every platform primitive validates portable inputs first and returns
//! [`ErrorKind::Unsupported`] on non-Windows targets instead of failing to
//! compile. The [`UiaBridge`] and AX mapping are always available; Windows API
//! calls are compiled only on `cfg(windows)`.

pub mod accessibility;
pub mod dark_titlebar;
pub mod dpi;
pub mod drop_target;
pub mod error;
pub mod hotkey;
pub mod ime;
pub mod menu;
pub mod notifications;
pub mod single_instance;
pub mod taskbar;
pub mod tray;
pub mod uia;
pub mod window;

#[cfg(windows)]
mod win;

pub use accessibility::{
    map_action, map_role, map_semantic_tree, map_semantic_tree_with_bounds, AccessibilityTree,
};
pub use dark_titlebar::{set_caption_color, set_dark_title_bar, Rgb};
pub use dpi::{
    enable_dpi_awareness, enable_per_monitor_dpi_awareness_v2, scale_factor, system_dpi,
    window_dpi, DpiAwareness,
};
pub use drop_target::{query_hdrop_paths, CF_HDROP};
pub use error::{ErrorKind, PlatformError};
pub use hotkey::{Hotkey, HotkeyEvent, HotkeyManager, Modifiers};
pub use ime::set_ime_caret_position;
pub use menu::{MenuItem, TrayMenu};
pub use notifications::{flash_window, stop_flash, FlashOptions, Notification, NotificationKind};
pub use single_instance::{
    SingleInstance, MAX_ACTIVATION_PAYLOAD, MAX_INSTANCE_NAME_LEN, MAX_QUEUED_ACTIVATIONS,
};
pub use taskbar::{TaskbarProgress, TaskbarState};
pub use tray::{TrayEvent, TrayIcon, TrayOptions, DEFAULT_TRAY_CALLBACK_MESSAGE};
pub use uia::{UiaActionRequest, UiaBridge};
pub use window::WindowHandle;
