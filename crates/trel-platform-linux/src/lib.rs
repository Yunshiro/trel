//! Linux desktop platform integration primitives for native Trel hosts.
//!
//! This crate mirrors the portable design of `trel-platform-macos` and
//! `trel-platform-windows` for Linux while staying **std-only** (zero
//! dependencies) and compiling on every target:
//!
//! - **Structured errors** ([`PlatformError`], [`ErrorKind`]): portable error
//!   kinds with [`ErrorKind::Unsupported`] on non-Linux targets (and for
//!   documented deferred Linux features), [`ErrorKind::Unavailable`] when an
//!   optional desktop tool/display/service is absent, [`ErrorKind::NotFound`]
//!   for missing windows/instances/secrets and [`ErrorKind::OsError`] for raw
//!   POSIX errno values.
//! - **Window style** ([`WindowHandle`], [`WindowStyleState`],
//!   [`set_always_on_top`], [`set_skip_taskbar`], [`set_window_visible`],
//!   [`query_window_style`], ...): best-effort EWMH state through `wmctrl`
//!   and `xprop` subprocesses on X11/XWayland (never a shell), with
//!   structured errors when no display or tool is available. Hide-on-deactivate
//!   has no per-window X11/Wayland flag and returns `Unsupported`.
//! - **Single instance** ([`SingleInstance`]): real Linux implementation —
//!   `flock(LOCK_EX | LOCK_NB)` lock file plus a local Unix-domain-socket
//!   activation listener with bounded queueing and timeouts.
//! - **Notifications** ([`show_notification`]): validated inputs sent through
//!   `notify-send` with a bounded timeout; missing tool/daemon maps to
//!   `Unavailable`.
//! - **Global hotkeys** ([`Hotkey`], [`Modifiers`], [`HotkeyManager`]):
//!   portable spec parsing (X11 keysyms) plus a Linux manager that
//!   deliberately returns `Unsupported` with a boundary explanation and
//!   [`hotkey::backend_status`] reporting `available: false` (no X11
//!   `XGrabKey` or Wayland portal backend is bundled).
//! - **Secret storage** ([`secret_store`], [`secret_load`],
//!   [`secret_load_string`], [`secret_delete`]): `secret-tool` (libsecret)
//!   bridge with stdin secret input, validated fields/limits matching the
//!   macOS Keychain API, and `Unavailable` when the tool or Secret Service is
//!   unavailable.
//! - **XDG paths** ([`xdg_data_home`], [`xdg_config_home`],
//!   [`xdg_data_dirs`], [`xdg_config_dirs`], [`resources_dir_from_exe`],
//!   [`resource_dirs`], [`font_dirs`]): XDG base directory helpers plus
//!   executable-relative resource/font discovery.
//! - **Tray** ([`TrayMenu`], [`TrayMenuItem`], [`TrayIconSpec`],
//!   [`TrayEventQueue`], [`TrayIcon`]): validated menu/icon model and bounded
//!   event queue; [`TrayIcon::new`] returns `Unsupported` because
//!   StatusNotifierItem/D-Bus is deferred (see [`tray`]).
//!
//! All Linux-only implementations are compiled under `cfg(target_os = "linux")`;
//! other targets validate portable input and return [`ErrorKind::Unsupported`].
//! Feature modules backed by optional desktop tools or deferred Linux
//! backends (`window_style`, `notifications`, `hotkey`, `secret`, `tray`)
//! expose a `backend_status` helper returning [`BackendStatus`].
//!
//! ## Runtime requirements and boundaries
//!
//! - **Window style**: requires `DISPLAY` (X11 or XWayland), an EWMH-compliant
//!   window manager, and `wmctrl` + `xprop` on `PATH`. Visibility uses
//!   `_NET_WM_STATE_HIDDEN`, which some window managers do not honor when set
//!   by a client. Wayland-native windows are not supported. Hide-on-deactivate
//!   is `Unsupported`.
//! - **Notifications**: requires `notify-send` and a running FreeDesktop
//!   notification daemon on the session bus; identifiers are validated/used
//!   only for default generation because `notify-send` cannot replace by id;
//!   click activation is not exposed.
//! - **Secret storage**: requires `secret-tool` and a D-Bus Secret Service
//!   provider (gnome-keyring/KWallet). `secret-tool` is line-oriented, so a
//!   trailing newline appended by lookup is stripped and secrets ending in
//!   `\n` do not round-trip byte-exactly.
//! - **Global hotkeys**: parser is complete and portable; the manager is a
//!   documented boundary (no X11 `XGrabKey` / Wayland portal backend).
//! - **Tray**: StatusNotifierItem/D-Bus backend is deferred; only the
//!   validated model and event queue are implemented.
//! - **Single instance**: activation payloads are untrusted local input (32
//!   KiB max, 32-entry bounded queue, 2 s socket timeouts); validate payload
//!   contents on the primary. The socket is local IPC, not a security
//!   boundary. The zero-byte lock file is left in place on exit.
//! - **Optional tools**: invoked directly with argument arrays (no shell),
//!   bounded to 5 seconds each; missing tools, failed exits and timeouts map
//!   to structured errors.

mod command;

pub mod error;
pub mod hotkey;
pub mod notifications;
pub mod paths;
pub mod secret;
pub mod single_instance;
pub mod tray;
pub mod window;
pub mod window_style;

pub use command::BackendStatus;
pub use error::{ErrorKind, PlatformError};
pub use hotkey::{
    backend_status as hotkey_backend_status, Hotkey, HotkeyEvent, HotkeyManager, Modifiers,
    HOTKEY_ID_MAX, HOTKEY_ID_MIN,
};
pub use notifications::{
    backend_status as notifications_backend_status, default_notification_identifier,
    show_notification, validate_notification, MAX_NOTIFICATION_BODY_LEN,
    MAX_NOTIFICATION_IDENTIFIER_LEN, MAX_NOTIFICATION_TITLE_LEN,
};
pub use paths::{
    font_dirs, resource_dirs, resources_dir_from_exe, xdg_config_dirs, xdg_config_home,
    xdg_data_dirs, xdg_data_home,
};
pub use secret::{
    backend_status as secret_backend_status, secret_delete, secret_load, secret_load_string,
    secret_store, MAX_SECRET_FIELD_LEN, MAX_SECRET_LEN,
};
pub use single_instance::{
    lock_file_path, socket_path, SingleInstance, ACTIVATION_FRAME_HEADER_LEN,
    ACTIVATION_TIMEOUT_MS, MAX_ACTIVATION_FRAME_LEN, MAX_ACTIVATION_PAYLOAD, MAX_INSTANCE_NAME_LEN,
    MAX_QUEUED_ACTIVATIONS,
};
pub use tray::{
    backend_status as tray_backend_status, TrayEvent, TrayEventQueue, TrayIcon, TrayIconSpec,
    TrayMenu, TrayMenuItem, MAX_QUEUED_TRAY_EVENTS, MAX_TRAY_ICON_BYTES, MAX_TRAY_ITEM_ID_LEN,
    MAX_TRAY_LABEL_LEN, MAX_TRAY_MENU_ITEMS, MAX_TRAY_TOOLTIP_LEN,
};
#[cfg(target_os = "linux")]
pub use window::window_handle_from_x11_id;
pub use window::{validate_window, WindowHandle};
pub use window_style::{
    backend_status as window_style_backend_status, hides_on_deactivate, is_always_on_top,
    is_skip_taskbar, is_window_visible, query_window_style, set_always_on_top,
    set_hides_on_deactivate, set_skip_taskbar, set_window_visible, WindowStyleState,
};
