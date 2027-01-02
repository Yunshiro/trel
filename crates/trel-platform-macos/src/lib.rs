//! macOS desktop platform integration primitives for native Trel hosts.
//!
//! This crate mirrors the portable design of `trel-platform-windows` for
//! macOS while compiling on every target:
//!
//! - **Bundle paths** ([`bundle_resources_dir`], [`bundle_fonts_dir`],
//!   [`resources_dir_from_exe`]): derive `Contents/Resources[/Fonts]` from an
//!   executable path in a `.app` bundle for host font registration.
//! - **Structured errors** ([`PlatformError`], [`ErrorKind`]): portable error
//!   kinds with [`ErrorKind::Unsupported`] returned on non-macOS targets.
//! - **Window style** ([`WindowHandle`], [`WindowStyleState`],
//!   [`set_always_on_top`], [`set_window_visible`],
//!   [`set_hides_on_deactivate`], [`query_window_style`]): AppKit `NSWindow`
//!   level/order/visibility flags. Main-thread-only AppKit calls return
//!   [`ErrorKind::Unavailable`] from other threads instead of panicking.
//! - **Dock helpers** ([`set_dock_badge`], [`request_user_attention`],
//!   [`cancel_user_attention`]): `NSDockTile` badge text and Dock attention
//!   requests.
//! - **Notifications** ([`show_notification`]): `UNUserNotificationCenter`
//!   immediate notifications with input validation, bundle checks and
//!   best-effort authorization. [`install_notification_delegate`] is an
//!   explicit opt-in bridge that receives click responses
//!   (`UNUserNotificationCenterDelegate`) and feeds a bounded
//!   [`NotificationActivation`] queue plus optional callback.
//! - **Menu bar tray** ([`Tray`], [`TrayConfig`], [`TrayMenuEntry`]): an
//!   `NSStatusItem` with title, tooltip, optional file/SF Symbol icon,
//!   visibility and an `NSMenu` of action items/separators whose clicks queue
//!   bounded [`TrayEvent`]s; dropping or [`Tray::remove`] removes the item.
//! - **Dock reopen** ([`install_reopen_observer`],
//!   [`handle_application_reopen`], [`ReopenEvent`]): dynamically subclasses
//!   the current `NSApplicationDelegate` to observe
//!   `applicationShouldHandleReopen:hasVisibleWindows:` while forwarding to
//!   the original implementation (so host reopen callbacks keep working), and
//!   queues bounded reopen events for host polling.
//! - **Global hotkeys** ([`Hotkey`], [`HotkeyManager`]): portable spec
//!   parsing plus Carbon `RegisterEventHotKey` / `InstallEventHandler`
//!   registration and event queueing.
//! - **Single instance** ([`SingleInstance`]): `flock` lock file plus local
//!   Unix-domain-socket activation forwarding with bounded queueing.
//! - **Keychain** ([`keychain_store`], [`keychain_load`],
//!   [`keychain_delete`]): generic-password items through raw Security
//!   framework FFI (`SecItemAdd`/`SecItemUpdate`/`SecItemCopyMatching`/
//!   `SecItemDelete`).
//!
//! All platform calls are compiled only under `cfg(target_os = "macos")`;
//! other targets validate inputs and return [`ErrorKind::Unsupported`].
//!
//! ## Boundaries
//!
//! - AppKit window/application calls must run on the main thread.
//! - macOS has no per-window taskbar exclusion; Dock presence is app-wide.
//! - Real notification banners require an application bundle (with a
//!   `CFBundleIdentifier`, and for distribution a signed bundle with the
//!   appropriate entitlement/profile). Click activation requires explicitly
//!   opting in to [`install_notification_delegate`]; a host that owns the
//!   `UNUserNotificationCenterDelegate` (for example an AppKit app) can leave its own
//!   delegate in place or install this bridge explicitly.
//! - Carbon hotkey events are queued when the host run loop dispatches them;
//!   `HotkeyManager` does not pump the run loop.
//! - Dock reopen observation requires calling [`install_reopen_observer`] on
//!   the main thread after the application delegate exists; it preserves the
//!   existing delegate rather than replacing it. The single-instance guard
//!   still supplies the activation transport for second launches.
//! - Keychain behavior depends on the user's login keychain being available
//!   and unlocked; environment failures surface as
//!   [`ErrorKind::Unavailable`].

pub mod bundle;
pub mod dock;
pub mod error;
pub mod hotkey;
pub mod keychain;
pub mod notifications;
pub mod reopen;
pub mod single_instance;
pub mod tray;
pub mod window;
pub mod window_style;

pub use bundle::{bundle_fonts_dir, bundle_resources_dir, resources_dir_from_exe};
pub use dock::{
    cancel_user_attention, dock_badge, request_user_attention, set_dock_badge, validate_dock_badge,
    MAX_DOCK_BADGE_LEN,
};
pub use error::{ErrorKind, PlatformError};
pub use hotkey::{Hotkey, HotkeyEvent, HotkeyManager, Modifiers, HOTKEY_ID_MAX, HOTKEY_ID_MIN};
pub use keychain::{
    keychain_delete, keychain_load, keychain_load_string, keychain_store, MAX_KEYCHAIN_FIELD_LEN,
    MAX_KEYCHAIN_SECRET_LEN,
};
pub use notifications::{
    clear_notification_activation_callback, default_notification_identifier,
    drain_notification_activations, install_notification_delegate,
    is_notification_delegate_installed, set_notification_activation_callback, show_notification,
    try_recv_notification_activation, uninstall_notification_delegate, validate_notification,
    validate_notification_activation, NotificationActivation, MAX_NOTIFICATION_BODY_LEN,
    MAX_NOTIFICATION_IDENTIFIER_LEN, MAX_NOTIFICATION_TITLE_LEN,
    MAX_QUEUED_NOTIFICATION_ACTIVATIONS,
};
pub use reopen::{
    drain_reopen_events, handle_application_reopen, install_reopen_observer, try_recv_reopen_event,
    uninstall_reopen_observer, ReopenEvent, MAX_QUEUED_REOPEN_EVENTS, REOPEN_SUBCLASS_PREFIX,
};
pub use single_instance::{
    lock_file_path, socket_path, SingleInstance, ACTIVATION_FRAME_HEADER_LEN,
    ACTIVATION_TIMEOUT_MS, MAX_ACTIVATION_FRAME_LEN, MAX_ACTIVATION_PAYLOAD, MAX_INSTANCE_NAME_LEN,
    MAX_QUEUED_ACTIVATIONS,
};
pub use tray::{
    validate_tray_config, validate_tray_menu, Tray, TrayConfig, TrayEvent, TrayIcon, TrayMenuEntry,
    TrayMenuItem, MAX_QUEUED_TRAY_EVENTS, MAX_TRAY_ICON_LEN, MAX_TRAY_ID_LEN, MAX_TRAY_LABEL_LEN,
    MAX_TRAY_MENU_ITEMS, MAX_TRAY_TITLE_LEN, MAX_TRAY_TOOLTIP_LEN,
};
#[cfg(target_os = "macos")]
pub use window::window_handle_from_ns_view;
pub use window::{validate_window, WindowHandle};
pub use window_style::{
    hides_on_deactivate, is_always_on_top, is_skip_taskbar, is_window_visible, query_window_style,
    set_always_on_top, set_hides_on_deactivate, set_skip_taskbar, set_window_visible,
    WindowStyleState,
};

#[cfg(target_os = "macos")]
pub(crate) fn require_main_thread(
    operation: &'static str,
) -> Result<objc2::MainThreadMarker, PlatformError> {
    objc2::MainThreadMarker::new().ok_or_else(|| {
        PlatformError::unavailable(operation, "AppKit calls must run on the main thread")
    })
}
