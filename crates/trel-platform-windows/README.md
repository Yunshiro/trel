# trel-platform-windows

Windows desktop platform integration primitives for native Trel hosts. This is an
independent workspace crate (not part of the `trel` facade or the HTML preview
path) that closes the Windows platform items in `NATIVE_RENDERER_GAP.md` section 5.

The crate compiles on every target: parsing, models, the semantic-tree → AccessKit
mapping and all validation run cross-platform, while Win32 calls are compiled
under `cfg(windows)`. On non-Windows targets platform operations return
`PlatformError` with `ErrorKind::Unsupported` (after validating caller input).

## Features

| Area | API | What it does |
|---|---|---|
| Tray icon & menu | `TrayIcon`, `TrayOptions`, `TrayMenu`, `MenuItem`, `TrayEvent` | `Shell_NotifyIconW` add/modify/delete, `TrackPopupMenuEx` context menu, `NIF_INFO` balloon, callback decoding (`handle_message`) and message-queue polling (`poll_events` / `poll_event` / `drain_events`). |
| Global hotkeys | `Hotkey`, `Modifiers`, `HotkeyManager`, `HotkeyEvent` | Parses specs such as `Ctrl+Shift+Space` (case-insensitive, aliases for arrows/navigation/media-free keys, F1–F24, Numpad0–9), registers with `RegisterHotKey` + `MOD_NOREPEAT`, dispatches `WM_HOTKEY` via `handle_message` or `poll_events`, unregisters on drop. |
| Single instance | `SingleInstance` | Owns a named mutex `Local\Trel.SingleInstance.<name>` and a hidden activation window. Secondary launches call `forward_activation(name, payload)` (`WM_COPYDATA`); the primary reads payloads with `try_recv_activation` / `drain_activations`. Dropping releases the mutex and window. |
| Notifications / flash / taskbar | `Notification`, `NotificationKind`, `flash_window`, `stop_flash`, `FlashOptions`, `TaskbarProgress`, `TaskbarState` | Tray balloon notification fallback (`TrayIcon::show_notification`, `NIF_INFO`), `FlashWindowEx`, and `ITaskbarList3` state/progress via COM. `TaskbarProgress` clears progress and balances COM initialization on drop. |
| Window details | `enable_dpi_awareness`, `enable_per_monitor_dpi_awareness_v2`, `window_dpi`, `system_dpi`, `scale_factor`, `set_dark_title_bar`, `set_caption_color`, `Rgb`, `set_ime_caret_position`, `query_hdrop_paths` | `SetProcessDpiAwarenessContext`, `GetDpiForWindow`/`GetDpiForSystem`, `DwmSetWindowAttribute` (dark title bar with pre-20H1 attribute fallback and caption color), IMM32 composition/candidate caret positioning, HDROP path extraction. |
| Accessibility / UIA | `map_semantic_tree`, `map_semantic_tree_with_bounds`, `map_role`, `map_action`, `AccessibilityTree`, `UiaBridge`, `UiaActionRequest` | Pure `trel-core::SemanticTree` → `accesskit::TreeUpdate` mapping (all 94 roles, state flags, actions, numeric values, live regions, deterministic pre-order node ids) plus `accesskit_windows::Adapter` wiring for `WM_GETOBJECT`, tree updates, focus changes and action callbacks. |

## Quick usage

```rust
use trel_core::{Node, Role, SemanticTree};
use trel_platform_windows::{
    map_semantic_tree, ErrorKind, HotkeyManager, PlatformError, SingleInstance, TrayIcon,
    TrayOptions, UiaBridge, WindowHandle,
};

fn main() -> Result<(), PlatformError> {
    // 1. Single-instance guard (drop releases the named mutex and hidden window).
    let _guard = match SingleInstance::acquire("my-app") {
        Ok(guard) => guard,
        Err(err) if matches!(err.kind(), ErrorKind::AlreadyRunning) => {
            let _ = SingleInstance::forward_activation("my-app", b"show-main-window");
            return Ok(());
        }
        Err(err) => return Err(err),
    };

    // 2. Tray icon; the host window forwards its callback message to `handle_message`
    //    or calls `poll_events` in its message loop.
    let window: WindowHandle = /* real HWND as isize, e.g. from GPUI/winit */ WindowHandle::from_raw(0x1234);
    let _tray = TrayIcon::add(
        window,
        TrayOptions::new().tooltip("My Trel app").id(1),
    )?;

    // 3. Global hotkey (drop unregisters).
    let mut hotkeys = HotkeyManager::new(window)?;
    let _hotkey_id = hotkeys.register("Ctrl+Shift+Space")?;

    // 4. Accessibility tree mapping + Windows UI Automation.
    let tree = SemanticTree::new(
        Node::new("root", Role::Window, "Demo")
            .child(Node::new("ok", Role::Button, "OK").action(trel_core::Action::Click)),
    );
    let mapped = map_semantic_tree(&tree);
    let mut uia = UiaBridge::new(window, true, mapped, |request| {
        println!("UIA action {:?} on {}", request.action, request.node_id);
    })?;
    // In the window procedure:
    //   WM_GETOBJECT => uia.handle_wm_getobject(wparam, lparam)
    //                     .map_or(DefWindowProcW(...), |result| result)
    // On tree/focus changes:
    //   uia.update(map_semantic_tree(&new_tree));
    //   uia.update_focus(is_focused);
    Ok(())
}
```

## Requirements and wiring notes

- **Tray** callbacks require the host window to have a message loop and forward
  the configured callback message (`TrayOptions::callback_message`, default
  `DEFAULT_TRAY_CALLBACK_MESSAGE = 0x8100`; must be in `0x8000..=0xBFFF`) to
  `TrayIcon::handle_message`, or call `TrayIcon::poll_events`.
- **Tray menu** item ids must be non-zero, unique and fit in 16 bits; labels use
  Win32 mnemonic rules (`&File`). `show_menu` displays a native popup at the
  cursor with `TPM_RETURNCMD` and returns the chosen id or `None`.
- **Hotkeys**: `HotkeyManager` always adds `MOD_NOREPEAT`. `handle_message`
  accepts `WM_HOTKEY`; alternatively `poll_events` peeks queued `WM_HOTKEY`
  messages for the owner window. Duplicate registrations surface the Win32 error
  code (`ErrorKind::Win32`, commonly `1409`).
- **Single instance**: names are 1–128 bytes and may not contain control
  characters, `\` or `/`. Activation payloads are limited to 32 KiB and the
  primary keeps at most 32 queued payloads; payloads are untrusted local input.
  Cross-thread/cross-process forwarding needs the primary to be pumping messages
  (send timeout is 2 seconds). Forwarding uses `WM_COPYDATA` rather than a named
  pipe server.
- **Taskbar progress** creates COM on the calling thread (`COINIT_APARTMENTTHREADED`
  with `COINIT_DISABLE_OLE1DDE`), tolerates `RPC_E_CHANGED_MODE`, calls `HrInit`,
  and releases the `ITaskbarList3` interface before calling `CoUninitialize`.
- **UIA bridge** must be created before the window handles `WM_GETOBJECT`; the
  bridge takes ownership of the initial tree and stores updates until UIA
  activates. `handle_wm_getobject` returns `None` when the default window
  procedure should handle the message. Action callbacks may be invoked from a
  non-UI thread; marshal work back to the UI thread yourself. Mapping projects
  semantic roles, declared actions and persistent `NodeState` fields; transient
  pointer states (`hovered`/`pressed`/`dragging`/`drop_target`) are not
  projected. Optional per-node bounds are passed via
  `map_semantic_tree_with_bounds` in physical pixels.
- **DPI awareness** must be set before any window is created; a second process
  setting returns `ERROR_ACCESS_DENIED` as a structured Win32 error.
- **Dark title bar / caption color** require DWM composition and a supported
  Windows 10/11 version; unsupported DWM attributes return `ErrorKind::HResult`.
- **IME helper** positions the IMM32 composition window at the caret and sets a
  candidate exclusion rectangle using screen coordinates. It is a positioning
  helper only; composition event handling/TSF remains the host's responsibility.
- **File drop** is a documented boundary: the crate does not register a native
  OLE `IDropTarget`/`IDataObject`. `query_hdrop_paths` reads paths from an
  `HDROP` the host already obtained (it does not call `DragFinish`).
- **Platform calls** return `ErrorKind::Unsupported` on non-Windows targets.
  `ErrorKind::Win32(u32)` carries raw `GetLastError()` codes and
  `ErrorKind::HResult(i32)` carries COM/DWM HRESULTs.

## Limitations and boundaries

- No WinRT toast activation; `TrayIcon::show_notification` is the tray balloon
  fallback that works without an AppUserModelID or installed shortcut.
- No named-pipe single-instance listener (window-message activation only).
- No full OLE drag-and-drop target registration (HDROP helper only).
- No macOS/Linux native implementations; non-Windows builds are compiling
  unsupported stubs.
- Tray icons require a running Explorer taskbar; the tray smoke test accepts the
  structured OS failure in service sessions without a shell.

## Testing

```sh
cargo test -p trel-platform-windows --locked
cargo check -p trel-platform-windows --target x86_64-unknown-linux-gnu --all-targets --locked
```

Tests cover hotkey parsing, menu validation, tray event decoding, single-instance
name/payload validation and RAII roundtrip, taskbar state/arg validation, AccessKit
role/action/state/bounds mapping for all 94 roles, UIA action mapping, and Windows
smoke tests using a hidden top-level window where the environment supports them.
