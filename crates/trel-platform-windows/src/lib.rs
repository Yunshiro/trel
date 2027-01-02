//! Windows desktop platform integration primitives for native Trel hosts.
//!
//! The crate provides Windows platform integration primitives while staying
//! portable to compile everywhere:
//!
//! - **Tray icon and context menu** ([`TrayIcon`], [`TrayMenu`]): raw
//!   `Shell_NotifyIconW` lifecycle, popup menu display, balloon notifications
//!   and callback-message decoding / event polling.
//! - **Global hotkeys** ([`HotkeyManager`], [`Hotkey`]): spec parsing
//!   (`Ctrl+Shift+Space`), `RegisterHotKey` / `UnregisterHotKey`, and
//!   `WM_HOTKEY` dispatch or message queue polling.
//! - **Single instance** ([`SingleInstance`]): named mutex with RAII release
//!   plus hidden-window activation forwarding via `WM_COPYDATA`; optional
//!   named-pipe transport ([`NamedPipeActivationServer`],
//!   [`send_named_pipe_activation`], [`SingleInstance::acquire_with_pipe`],
//!   [`SingleInstance::forward_activation_auto`]).
//! - **Notifications and taskbar** ([`flash_window`], [`TaskbarProgress`],
//!   [`TrayIcon::show_notification`], [`show_toast`], [`ToastActivator`],
//!   [`ToastActivatorServer`], [`register_toast_activation`]): `FlashWindowEx`,
//!   `ITaskbarList3` state/progress, tray balloon fallback, best-effort WinRT
//!   toast display for an explicit AppUserModelID, COM click activation +
//!   per-user HKCU registration helper, and bounded activation queue/parsing.
//! - **Window detail helpers**: DPI awareness ([`enable_dpi_awareness`]),
//!   dark title bar / caption color ([`set_dark_title_bar`]), IME
//!   composition/candidate positioning, font/result/candidate/open-status and
//!   notification helpers ([`set_ime_caret_position`],
//!   [`set_ime_composition_window`], [`set_ime_composition_font`],
//!   [`ime_candidate_list`], [`ImeSession`], [`decode_ime_message`]), a minimal
//!   TSF thread/document probe ([`TsfSession`]), and an `HDROP` path helper
//!   ([`query_hdrop_paths`]).
//! - **Window style**: always-on-top, skip-taskbar and visibility flags
//!   ([`set_always_on_top`], [`set_skip_taskbar`], [`set_window_visible`],
//!   [`query_window_style`]).
//! - **File drop and file dialogs**: OLE `IDropTarget` registration
//!   ([`FileDropTarget`], [`FileDropEvent`]), a minimal OLE drag-out source
//!   ([`begin_file_drag`], [`begin_text_drag`]) plus `IFileOpenDialog` /
//!   `IFileSaveDialog` wrappers ([`show_open_dialog`], [`show_save_dialog`]).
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
pub mod drag_source;
pub mod drop_target;
pub mod error;
pub mod file_dialog;
pub mod hotkey;
pub mod ime;
pub mod menu;
pub mod notifications;
pub mod single_instance;
pub mod taskbar;
pub mod toast_activation;
pub mod tray;
pub mod tsf;
pub mod uia;
pub mod window;
pub mod window_style;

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
pub use drag_source::{
    begin_file_drag, begin_text_drag, encode_file_drag_paths, encode_text_drag,
    validate_drag_paths, validate_drag_text, DragEffect, CF_HDROP_FORMAT, CF_UNICODETEXT,
};
#[cfg(windows)]
pub use drag_source::{drag_data_object_files, drag_data_object_text};
pub use drop_target::{query_hdrop_paths, FileDropEvent, FileDropTarget, CF_HDROP};
pub use error::{ErrorKind, PlatformError};
pub use file_dialog::{
    show_open_dialog, show_save_dialog, FileDialogResult, FileFilter, OpenDialogOptions,
    SaveDialogOptions,
};
pub use hotkey::{Hotkey, HotkeyEvent, HotkeyManager, Modifiers};
pub use ime::{
    cancel_ime_composition, complete_ime_composition, convert_ime_composition, decode_ime_message,
    ime_candidate_list, ime_caret_bounds, ime_composition_font, ime_composition_string,
    ime_is_open, ime_result_string, parse_ime_candidate_list, revert_ime_composition,
    set_ime_caret_from_bounds, set_ime_caret_position, set_ime_composition_font,
    set_ime_composition_window, set_ime_open_status, validate_ime_composition_font,
    ImeCandidateList, ImeCaretBounds, ImeCompositionFont, ImeMessage, ImeSession, ImeSessionEvent,
    IME_GCS_COMPATTR, IME_GCS_COMPSTR, IME_GCS_CURSORPOS, IME_GCS_RESULTSTR,
};
pub use menu::{MenuItem, TrayMenu};
pub use notifications::{
    flash_window, show_toast, stop_flash, toast_xml, FlashOptions, Notification, NotificationKind,
    MAX_APP_USER_MODEL_ID_LEN,
};
pub use single_instance::{
    named_pipe_path, send_named_pipe_activation, NamedPipeActivationServer, SingleInstance,
    MAX_ACTIVATION_PAYLOAD, MAX_INSTANCE_NAME_LEN, MAX_PIPE_FRAME_LEN, MAX_QUEUED_ACTIVATIONS,
    PIPE_ACTIVATION_TIMEOUT_MS, PIPE_FRAME_HEADER_LEN,
};
pub use taskbar::{TaskbarProgress, TaskbarState};
pub use toast_activation::{
    canonical_clsid, parse_toast_activation_arguments, query_toast_activation,
    register_toast_activation, validate_clsid, RegisteredToastActivator, ToastActivation,
    ToastActivationQueue, ToastActivationRegistration, ToastActivator, ToastActivatorServer,
    MAX_TOAST_ACTIVATIONS, MAX_TOAST_ACTIVATION_ARGUMENTS, MAX_TOAST_ACTIVATION_ARGUMENTS_LEN,
    MAX_TOAST_USER_INPUT,
};
pub use tray::{TrayEvent, TrayIcon, TrayOptions, DEFAULT_TRAY_CALLBACK_MESSAGE};
pub use tsf::{TsfDocumentInfo, TsfSession};
pub use uia::{UiaActionRequest, UiaBridge};
pub use window::WindowHandle;
pub use window_style::{
    is_always_on_top, is_skip_taskbar, is_window_visible, query_window_style, set_always_on_top,
    set_skip_taskbar, set_window_visible, WindowStyleState,
};
