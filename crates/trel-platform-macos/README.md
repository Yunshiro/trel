# trel-platform-macos

macOS desktop platform integration primitives for native Trel hosts. This is an
independent workspace crate (not part of the `trel` facade or the HTML preview
path) that mirrors the portable design of `trel-platform-windows` for macOS.

The crate compiles on every target: spec parsing, validation and path helpers
run cross-platform, while AppKit, Carbon, Security and Unix socket calls are
compiled under `cfg(target_os = "macos")`. On non-macOS targets platform
operations return `PlatformError` with `ErrorKind::Unsupported` after
validating caller input.

## Features

| Area | API | What it does |
|---|---|---|
| Bundle paths | `resources_dir_from_exe`, `bundle_resources_dir`, `bundle_fonts_dir` | Derives `Contents/Resources` / `Contents/Resources/Fonts` from the running executable path (for `RenderOptions::font_dir`); returns `None` outside a bundle. |
| Errors | `PlatformError`, `ErrorKind` | Structured kinds (`Unsupported`, `InvalidInput`, `Unavailable`, `NotFound`, `AlreadyRunning`, `OsError(i32)`), operation/message accessors, `Display`/`Error`. |
| Window style | `WindowHandle`, `WindowStyleState`, `set_always_on_top`, `is_always_on_top`, `set_skip_taskbar`, `is_skip_taskbar`, `set_window_visible`, `is_window_visible`, `set_hides_on_deactivate`, `hides_on_deactivate`, `query_window_style`, `validate_window` | Wraps an `NSWindow *` pointer as a portable handle. Always-on-top toggles `NSFloatingWindowLevel`/`NSNormalWindowLevel`; visibility uses `orderFrontRegardless`/`orderOut:`; hide-on-deactivate maps to `NSWindow.hidesOnDeactivate`. Off the main thread AppKit calls return `Unavailable`. `set_skip_taskbar` returns `Unsupported` (no per-window taskbar on macOS) and `is_skip_taskbar` reports `false`. |
| Dock | `set_dock_badge`, `dock_badge`, `request_user_attention`, `cancel_user_attention`, `validate_dock_badge` | `NSDockTile` badge label/clear + `display`, and `NSApplication.requestUserAttention:` (`CriticalRequest`/`InformationalRequest`) returning the request id for `cancelUserAttentionRequest:`. Badge labels are validated (non-empty, ≤64 chars, no control characters). |
| Notifications | `show_notification`, `validate_notification`, `default_notification_identifier` | `UNUserNotificationCenter` immediate request via `UNMutableNotificationContent`/`UNNotificationRequest` with default sound. Validates non-empty/≤128 title, ≤1024 body, ≤128 identifier and rejects control characters. Checks `NSBundle.mainBundle.bundleIdentifier` and returns `Unavailable` for unbundled processes (UserNotifications aborts outside a bundle). Requests alert+sound authorization once best-effort. |
| Global hotkeys | `Hotkey`, `Modifiers`, `HotkeyManager`, `HotkeyEvent` | Spec parsing (case-insensitive; `Ctrl`/`Control`, `Alt`/`Option`, `Shift`, `Cmd`/`Command`/`Platform`/`Super`/`Meta`/`Win`/`Windows`; F1–F24, letters/digits, `Numpad0`–`9`, Space/Enter/Escape/Tab/arrows/navigation/punctuation) mapped to Carbon virtual key codes. Registers via `RegisterEventHotKey` against the application event target and installs a `kEventHotKeyPressed` handler (`InstallEventHandler`); events are queued and read with `poll_event`/`drain_events`; Drop unregisters. Registration requires the main thread. |
| Single instance | `SingleInstance`, `lock_file_path`, `socket_path` | `flock(LOCK_EX | LOCK_NB)` on a temp-dir lock file plus a local Unix-domain-socket activation listener. `forward_activation(name, payload)` sends framed payloads; the primary reads with `try_recv_activation`/`drain_activations`. Payloads are capped at 32 KiB, queued up to 32 (oldest dropped), and reads/writes time out after 2 s. Drop stops the listener, removes the socket and releases the lock. |
| Keychain | `keychain_store`, `keychain_load`, `keychain_load_string`, `keychain_delete` | Generic-password items via raw CoreFoundation/Security FFI (`SecItemAdd`/`SecItemUpdate`/`SecItemCopyMatching`/`SecItemDelete`). Store adds or updates existing items; load returns `Vec<u8>` (or UTF-8 string helper); delete/load return `NotFound` for missing items. Validates non-empty service/account (≤255 chars, no control characters) and non-empty secrets (≤64 KiB). |

## Requirements and wiring notes

- **Main thread**: AppKit window and Dock helpers require the main thread.
  Calls from other threads return `ErrorKind::Unavailable` before touching
  AppKit. `WindowHandle` wraps `NSWindow * as isize`; the caller must keep the
  window alive while calls run.
- **Thread ownership**: `HotkeyManager` registration/unregistration must run on
  the main thread; the Carbon event handler queues presses when the host's
  AppKit/Carbon run loop dispatches events (`poll_events` does not pump the
  loop). F21–F24 parse and render, but Carbon defines no standard virtual key
  codes for them and registration returns `Unsupported`.
- **Notifications**: real banners require an app bundle with a
  `CFBundleIdentifier` (and a signed/entitled host for distribution). Posting
  returns once the request is submitted; authorization and delivery are
  asynchronous. Click activation is host-wired through the
  `UNUserNotificationCenterDelegate` (GPUI owns its own delegate); this crate
  does not install a delegate.
- **Single instance**: names are 1–128 bytes and must not contain control
  characters, `\` or `/`. Lock and socket paths are deterministic FNV-1a
  hashes under `std::env::temp_dir()`; if `TMPDIR` is too long for macOS's
  `sun_path` limit the acquire returns `Unavailable`. Activation payloads are
  untrusted local input; validate them on the primary. AppKit reopen handling
  (`applicationShouldHandleReopen:hasVisibleWindows:`) stays with the host
  delegate; forward an activation payload or handle reopen there.
- **Keychain**: operations use the default keychain and may surface
  `Unavailable` when the keychain is locked, interaction is not allowed or an
  entitlement is missing; other Security statuses surface as `OsError`. CI
  tests skip the live keychain roundtrip when it reports `Unavailable`.
- **Dock badge**: `Some(label)` sets and displays the badge; `None` clears it.
  `request_user_attention(true)` requests a critical (persistent) bounce and
  `false` an informational bounce; `cancel_user_attention(0)` is a no-op.

## Limitations and boundaries

- macOS has no per-window taskbar or Dock exclusion flag; hiding the Dock icon
  is an application-wide activation policy owned by the host.
- No real banner delivery, authorization UI or notification click activation
  is exercised by tests; they require a bundled, signed desktop app.
- No AppKit `NSApplicationDelegate` reopen handler is installed; reopen is
  host-wired through the activation transport.
- Carbon hotkey delivery depends on the host run loop and has no synthetic
  event test; parser, validation and non-main-thread structured errors are
  tested.
- Non-macOS builds are compiling stubs that return `ErrorKind::Unsupported`
  after input validation.

## Testing

```sh
cargo test -p trel-platform-macos --locked
cargo check -p trel-platform-macos --target x86_64-unknown-linux-gnu --all-targets --locked
```

Tests cover error kinds, handle roundtrips/validation, null-window and
non-main-thread structured errors, Dock badge validation, notification
validation/identifier generation/bundle guard, hotkey parser/modifiers/parts
validation, single-instance name/payload/frame validation, deterministic path
derivation, macOS `flock` acquire/reacquire/forward/queue-bound roundtrip,
keychain input validation and a macOS keychain roundtrip that skips when the
keychain reports `Unavailable`.
