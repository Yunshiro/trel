# trel-platform-linux

Linux desktop platform integration primitives for native Trel hosts. This is an
independent workspace crate (not part of the `trel` facade or the HTML preview
path) that mirrors the portable design of `trel-platform-macos` and
`trel-platform-windows` for Linux. It has **zero dependencies** (std only).

The crate compiles on every target: spec parsing, validation, XDG path helpers
and the single-instance frame format run cross-platform, while Linux
implementations are compiled under `cfg(target_os = "linux")`. On non-Linux
targets platform operations validate inputs and return `PlatformError` with
`ErrorKind::Unsupported`. On Linux, features that depend on optional desktop
tools or services return structured `Unavailable`/`NotFound` errors when the
display, tool or session service is absent.

| Area | API | What it does |
|---|---|---|
| Errors | `PlatformError`, `ErrorKind`, `BackendStatus` | Structured kinds (`Unsupported`, `InvalidInput`, `Unavailable`, `NotFound`, `AlreadyRunning`, `OsError(i32)`), operation/message accessors, `Display`/`Error`, `from_io`. The tool-backed/deferred feature modules (`window_style`, `notifications`, `hotkey`, `secret`, `tray`) each expose a `backend_status()` snapshot. |
| Window handle | `WindowHandle`, `validate_window`, `window_handle_from_x11_id` (Linux) | Wraps a native handle as `isize`: a 32-bit X11 window id on X11, or an opaque token on Wayland. Rejects null handles and out-of-range X11 ids before any tool runs. |
| Window style | `WindowStyleState`, `set_always_on_top`, `is_always_on_top`, `set_skip_taskbar`, `is_skip_taskbar`, `set_window_visible`, `is_window_visible`, `set_hides_on_deactivate`, `hides_on_deactivate`, `query_window_style`, `window_style::backend_status` | Best-effort EWMH window state via `wmctrl`/`xprop` subprocesses (argument array, no shell): always-on-top ↔ `_NET_WM_STATE_ABOVE`, skip taskbar ↔ `_NET_WM_STATE_SKIP_TASKBAR`, visibility ↔ `_NET_WM_STATE_HIDDEN`, `query_window_style` reads all three with one `xprop` call. Hide-on-deactivate returns `Unsupported` (no per-window X11/Wayland flag). |
| Single instance | `SingleInstance`, `lock_file_path`, `socket_path` | **Real Linux implementation** adapted from the macOS crate: `flock(LOCK_EX \| LOCK_NB)` lock file under `std::env::temp_dir()` plus a local Unix-domain-socket activation listener. `forward_activation` sends 8-byte magic+length framed payloads; the primary drains them with `try_recv_activation`/`drain_activations`. Payloads are capped at 32 KiB, queued up to 32 (oldest dropped), and socket reads/writes time out after 2 s. Drop stops the listener, removes the socket and releases the lock; the zero-byte lock file is left in place to avoid unlink races. |
| Notifications | `show_notification`, `validate_notification`, `default_notification_identifier`, `notifications::backend_status` | Validates non-empty title (≤128 chars), body (≤1024), optional identifier (≤128) and rejects control characters, then runs `notify-send --app-name=Trel --urgency=normal -- <title> <body>` with a 5 s timeout. Missing tool, failed exit (no notification daemon/session bus) or timeout maps to `Unavailable`; spawn errno maps to `OsError`. |
| Global hotkeys | `Hotkey`, `Modifiers`, `HotkeyEvent`, `HotkeyManager`, `hotkey::backend_status` | Portable spec parsing matching the macOS crate: `Ctrl`/`Control`, `Alt`/`Option`/`Opt`, `Shift`, `Cmd`/`Command`/`Platform`/`Super`/`Meta`/`Win`/`Windows` (rendered as `Cmd` for cross-platform spec parity); F1–F24, letters, digits, `Numpad0`–`Numpad9`, Space/Enter/Escape/Tab/arrows/navigation/punctuation aliases; allows modifier-less keys like macOS; rejects empty/unknown/duplicate-modifier/multi-key specs. Keys are X11 keysyms (`Space` = `0x20`, `A` = `0x61`, `F1` = `0xFFBE`, `Return` = `0xFF0D`). The manager is a **documented boundary**: `HotkeyManager::new` validates the owner and returns `Unsupported`; no X11 `XGrabKey` or Wayland portal backend is bundled. |
| Secret storage | `secret_store`, `secret_load`, `secret_load_string`, `secret_delete`, `secret::backend_status` | `secret-tool` (libsecret) command bridge with the same validation limits as the macOS Keychain API: non-empty service/account ≤255 chars without control characters, non-empty secret ≤64 KiB. Secret bytes are written to `secret-tool store` stdin; `lookup` reads stdout; `clear` deletes. Missing tool/bus/provider maps to `Unavailable`; missing lookup/delete maps to `NotFound`. |
| XDG paths | `xdg_data_home`, `xdg_config_home`, `xdg_data_dirs`, `xdg_config_dirs`, `resources_dir_from_exe`, `resource_dirs`, `font_dirs` | XDG Base Directory helpers (absolute overrides else `$HOME` defaults; relative entries ignored) and executable-relative resource/font discovery for portable or `<prefix>/bin` installs, useful for font registration (`RenderOptions::font_dir`). |
| Tray | `TrayMenuItem`, `TrayMenu`, `TrayIconSpec`, `TrayEvent`, `TrayEventQueue`, `TrayIcon`, `tray::backend_status` | **Validated model and bounded event queue only.** Menu items/labels/ids/tooltip/icon and duplicate ids/count are validated; `TrayEventQueue` is bounded (1..=32) and validates menu item ids. `TrayIcon::new` always returns `Unsupported` with a boundary explanation because StatusNotifierItem/D-Bus is deferred. |

## Quick usage

```rust
use trel_platform_linux::{
    show_notification, secret_backend_status, set_always_on_top, Hotkey, SingleInstance,
    WindowHandle,
};

fn main() -> Result<(), trel_platform_linux::PlatformError> {
    // Single instance + activation forwarding (real on Linux).
    match SingleInstance::acquire("my-app") {
        Ok(primary) => {
            // Host event loop:
            while let Some(payload) = primary.try_recv_activation() {
                eprintln!("activation payload: {payload:?}");
            }
        }
        Err(error) if error.kind() == &trel_platform_linux::ErrorKind::AlreadyRunning => {
            SingleInstance::forward_activation("my-app", b"reopen")?;
            return Ok(());
        }
        Err(error) => return Err(error),
    }

    let hotkey = Hotkey::parse("Ctrl+Shift+Space")?;
    println!("{} -> keysym {:#X}", hotkey, hotkey.key_code());

    // Best-effort desktop calls return structured errors when unavailable.
    if let Err(error) = set_always_on_top(WindowHandle::from_raw(0x1a0_0007), true) {
        eprintln!("window style unavailable: {error}");
    }
    let _ = show_notification("Build finished", "All checks passed", None);
    let _ = secret_backend_status();
    Ok(())
}
```

## Runtime requirements and dependency notes

- **Zero crate dependencies**; no `libc`, D-Bus, GTK or X11 link dependencies.
  `flock` on Linux uses a small `extern "C"` declaration against the libc that
  std already links. Optional desktop tools are invoked as subprocesses with
  argument arrays (never through a shell) and a 5 s timeout.
- **Window style**: `DISPLAY` set to an X11 or XWayland display, an
  EWMH-compliant window manager, and `wmctrl` + `xprop` installed on `PATH`.
  `backend_status()` reports `available: true` only when all three are present.
- **Notifications**: `notify-send` (libnotify) on `PATH` and a running
  FreeDesktop notification daemon on the session bus.
- **Secret storage**: `secret-tool` (libsecret) on `PATH` and a D-Bus Secret
  Service provider such as gnome-keyring or KWallet.
- **Single instance**: any Linux desktop or headless session with a writable
  temp directory; the socket path must fit Linux's `sun_path` limit (107
  bytes); set `TMPDIR` to a shorter directory if `std::env::temp_dir()` is too
  long. Socket file permissions are set to `0600`.
- **XDG paths**: no runtime tooling required.

## Limitations and explicit boundaries

- **Global hotkeys are deferred**: there is no Wayland-global shortcut API and
  a correct X11 backend needs `XGrabKey`/event-loop integration (native
  `libX11` link or `dlopen` shim). `HotkeyManager::new` returns `Unsupported`
  after validating the window handle; `hotkey::backend_status().available` is
  `false`. Register shortcuts via the desktop environment (custom shortcuts or
  the XDG GlobalShortcuts portal) or a host-side backend.
- **Tray icons are deferred**: Linux has no cross-desktop tray standard
  without StatusNotifierItem over D-Bus (plus a watcher and GNOME extension);
  legacy XEmbed is X11-only/deprecated. No shell-widget fallback (`yad`,
  `zenity`) is attempted. Only the validated menu/spec model and
  `TrayEventQueue` are provided; `TrayIcon::new` returns `Unsupported` with a
  boundary explanation.
- **Hide-on-deactivate is unsupported**: neither X11 nor Wayland has a
  per-window flag. Hosts should observe focus and call `set_window_visible`.
- **Window style is X11/EWMH only**: Wayland-native windows are not supported
  (only XWayland windows with X11 ids). It is a best-effort `wmctrl`/`xprop`
  bridge, not a toolkit call. `set_window_visible` maps to
  `_NET_WM_STATE_HIDDEN`, which some window managers ignore when set by a
  client; `is_window_visible` is correspondingly best-effort. Unknown windows
  map to `NotFound` when the tool reports it; missing display/tool or other
  tool failures map to `Unavailable`. Tool output is bounded in error messages
  (240 chars, control characters sanitized).
- **Notifications**: `notify-send` has no portable replace-by-id option, so
  the `identifier` argument is validated/used for default generation only and
  every call posts a new notification. Click activation is provider-defined
  and not exposed; delivery is best-effort and asynchronous.
- **Secret storage**: `secret-tool` is line-oriented — `secret_load` strips a
  single trailing newline appended by `secret-tool lookup`, so secrets whose
  value itself ends in `\n` do not round-trip byte-exactly. `secret_load_string`
  returns `InvalidInput` for non-UTF-8 secrets. `secret_delete` performs a
  lookup first so deleting a missing item reports `NotFound` like the macOS
  Keychain API. The Secret Service collection must be unlocked; locked or
  missing providers surface as `Unavailable`.
- **Single instance**: activation payloads are untrusted local input; validate
  payload contents on the primary. The socket is local IPC, not a security
  boundary. The lock file remains (zero bytes) after exit; only the socket is
  removed on drop. Wayland/X11 activation handoff (desktop-entry activation,
  `GApplication` D-Bus activation) is host-wired through the payload transport.
- **Non-Linux builds** are compiling stubs returning `ErrorKind::Unsupported`
  after input validation. The only live path executed off Linux is the
  portable parser/validation/XGD path code.

## Testing

```sh
cargo fmt -p trel-platform-linux -- --check
cargo test -p trel-platform-linux --locked
cargo clippy -p trel-platform-linux --all-targets --locked -- -D warnings
cargo check -p trel-platform-linux --target x86_64-unknown-linux-gnu --all-targets --locked
```

On macOS/Windows the test suite exercises errors, window-handle/value
validation, notification validation, hotkey parser/modifiers/parts/manager
boundary, single-instance name/payload/frame validation, secret validation,
XDG path helpers and tray model/event-queue validation, and verifies that
platform operations return `Unsupported`. On Linux it additionally runs the
real `flock` + Unix-socket acquire/reacquire/forward/bounded-queue roundtrips
(with temp lock/socket cleanup), a `secret-tool` roundtrip that skips when the
tool or Secret Service reports `Unavailable`, a notification smoke test that
accepts `Ok` or structured `Unavailable`/`OsError` (headless hosts never panic
or require a daemon), and structured-error-or-success checks for the
`wmctrl`/`xprop` window helpers. Linux tests never require a real desktop
session, notification daemon or secret service.
