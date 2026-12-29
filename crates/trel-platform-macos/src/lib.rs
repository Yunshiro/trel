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
//!   best-effort authorization.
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
//!   appropriate entitlement/profile). Click activation belongs to the
//!   host's `UNUserNotificationCenterDelegate`.
//! - Carbon hotkey events are queued when the host run loop dispatches them;
//!   `HotkeyManager` does not pump the run loop.
//! - AppKit reopen handling (`applicationShouldHandleReopen:`) is host-wired;
//!   the single-instance guard supplies the activation transport.
//! - Keychain behavior depends on the user's login keychain being available
//!   and unlocked; environment failures surface as
//!   [`ErrorKind::Unavailable`].

pub mod bundle;
pub mod dock;
pub mod error;
pub mod hotkey;
pub mod keychain;
pub mod notifications;
pub mod single_instance;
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
    default_notification_identifier, show_notification, validate_notification,
    MAX_NOTIFICATION_BODY_LEN, MAX_NOTIFICATION_IDENTIFIER_LEN, MAX_NOTIFICATION_TITLE_LEN,
};
pub use single_instance::{
    lock_file_path, socket_path, SingleInstance, ACTIVATION_FRAME_HEADER_LEN,
    ACTIVATION_TIMEOUT_MS, MAX_ACTIVATION_FRAME_LEN, MAX_ACTIVATION_PAYLOAD, MAX_INSTANCE_NAME_LEN,
    MAX_QUEUED_ACTIVATIONS,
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
