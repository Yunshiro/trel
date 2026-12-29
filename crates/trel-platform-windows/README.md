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
| Single instance | `SingleInstance`, `NamedPipeActivationServer`, `send_named_pipe_activation`, `named_pipe_path` | Owns a named mutex `Local\Trel.SingleInstance.<name>` and a hidden activation window. Secondary launches call `forward_activation(name, payload)` (`WM_COPYDATA`); the primary reads payloads with `try_recv_activation` / `drain_activations`. Optional named-pipe transport: `SingleInstance::acquire_with_pipe` starts a background listener over `\\.\pipe\Trel.SingleInstance.<name>`, `forward_pipe_activation` / `forward_activation_auto` send framed payloads, and `NamedPipeActivationServer` + `send_named_pipe_activation` expose the server/client primitives directly. Dropping releases the mutex, window and pipe listener. |
| Notifications / flash / taskbar | `Notification`, `NotificationKind`, `flash_window`, `stop_flash`, `FlashOptions`, `show_toast`, `toast_xml`, `TaskbarProgress`, `TaskbarState` | Tray balloon notification fallback (`TrayIcon::show_notification`, `NIF_INFO`), best-effort WinRT toast display (`show_toast`, `Windows.UI.Notifications`, requires an AppUserModelID; no activation wiring), `FlashWindowEx`, and `ITaskbarList3` state/progress via COM. `TaskbarProgress` clears progress and balances COM initialization on drop. |
| Window details | `enable_dpi_awareness`, `enable_per_monitor_dpi_awareness_v2`, `window_dpi`, `system_dpi`, `scale_factor`, `set_dark_title_bar`, `set_caption_color`, `Rgb`, `set_ime_caret_position`, `set_ime_composition_window`, `complete_ime_composition`, `cancel_ime_composition`, `ime_composition_string`, `decode_ime_message`, `ImeMessage`, `query_hdrop_paths` | `SetProcessDpiAwarenessContext`, `GetDpiForWindow`/`GetDpiForSystem`, `DwmSetWindowAttribute` (dark title bar with pre-20H1 attribute fallback and caption color), IMM32 composition/candidate positioning, `ImmNotifyIME` complete/cancel, composition string query, pure `WM_IME_*` message decoding, HDROP path extraction. |
| OLE file drop | `FileDropTarget`, `FileDropEvent`, `query_hdrop_paths`, `CF_HDROP` | Registers an OLE `IDropTarget` on a host window via `RegisterDragDrop`, extracts dropped file paths from `CF_HDROP` (`IDataObject::GetData`), emits `Enter` / `Over` / `Leave` / `Drop` callbacks, and revokes + balances `OleInitialize` on drop. `Drop` accepts files as copy (`DROPEFFECT_COPY`); non-file drags are ignored. |
| File dialogs | `show_open_dialog`, `show_save_dialog`, `OpenDialogOptions`, `SaveDialogOptions`, `FileFilter`, `FileDialogResult` | Wraps `IFileOpenDialog` / `IFileSaveDialog` (`FOS_ALLOWMULTISELECT`, `FOS_PICKFOLDERS`, filters, titles, default extension, initial folder/name, overwrite prompt), validates options before creating the dialog, returns `Ok(None)` on cancel and structured Win32/HRESULT errors otherwise. |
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
  Cross-thread/cross-process `WM_COPYDATA` forwarding needs the primary to be
  pumping messages (send timeout is 2 seconds). The named-pipe transport uses
  framed payloads (8-byte magic + little-endian length header, same 32 KiB cap),
  rejects remote clients, and bounds connects/reads/sends with the caller's
  timeout (default 2 seconds). `acquire_with_pipe` binds the pipe before
  returning and reuses the listening handle between timeouts; `forward_activation_auto`
  tries the pipe and falls back to `WM_COPYDATA`, so primaries created with
  `acquire` remain compatible. Pipes are local IPC, not a security boundary:
  validate payloads on the primary.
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
- **IME helpers** position the IMM32 composition/candidate windows, call
  `ImmNotifyIME` (`CPS_COMPLETE` / `CPS_CANCEL`), read the composition string
  (`GCS_COMPSTR`), and classify `WM_IME_*` messages with `decode_ime_message`.
  They are low-level IMM32 hooks only; full composition editing, candidate UI
  rendering and TSF text services remain the host's responsibility.
- **OLE file drop**: `FileDropTarget::register` initializes OLE as a
  single-threaded apartment on the calling thread (and balances
  `OleUninitialize` on drop); a thread already initialized as multithreaded
  fails with `RPC_E_CHANGED_MODE`. The host must run a message loop on that
  thread for OLE drag events. Only `CF_HDROP` payloads are accepted and the
  target reports `DROPEFFECT_COPY`; `query_hdrop_paths` still reads an `HDROP`
  the host already obtained without calling `DragFinish`.
- **File dialogs** are modal UI and require a desktop/display; all options are
  validated before `IFileOpenDialog`/`IFileSaveDialog` is created, cancel
  returns `Ok(None)`, and COM initialization is balanced on every path.
- **Toasts**: `show_toast` uses WinRT `Windows.UI.Notifications` with an
  explicit AppUserModelID (the host must register a matching shortcut/AUMID);
  unknown IDs surface as structured HRESULT errors. The crate does not spawn
  PowerShell or any child process. `TrayIcon::show_notification` remains the
  tray-balloon fallback that needs no AUMID.
- **Platform calls** return `ErrorKind::Unsupported` on non-Windows targets.
  `ErrorKind::Win32(u32)` carries raw `GetLastError()` codes and
  `ErrorKind::HResult(i32)` carries COM/DWM/HRESULT codes.

## Limitations and boundaries

- WinRT toast **activation** (click callbacks, COM activator registration) is
  not implemented; display only, with tray balloon fallback when no AUMID is
  available.
- File dialogs and OLE drag/drop deliver real desktop UI/events only; headless
  tests cover validation, HDROP parsing, helper encoding and hidden-window
  registration/revocation where the desktop allows.
- The OLE drop target handles files (`CF_HDROP`) with copy semantics only; it
  does not implement custom in-process drag sources, `IDataObject` serving or
  shell-wide virtual-file formats.
- Full TSF text services, candidate window rendering and composition editing
  remain host responsibilities; the crate provides IMM32 positioning/query/
  notify hooks and message classification.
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
name/payload validation and RAII roundtrip, named-pipe frame encoding/path
validation plus Windows pipe roundtrip/timeout/missing-server tests, taskbar
state/arg validation, file-dialog filter/extension/option validation, toast XML
escaping/AUMID validation, IME message decoding and validation, AccessKit
role/action/state/bounds mapping for all 94 roles, UIA action mapping, and Windows
smoke tests using a hidden top-level window where the environment supports them
(including OLE registration/revocation and HDROP extraction from a synthetic
`IDataObject`).
