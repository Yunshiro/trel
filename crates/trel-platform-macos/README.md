# trel-platform-macos

macOS desktop platform integration primitives for native Trel hosts. This is an
independent workspace crate (not part of the `trel` facade or the HTML preview
path) that mirrors the portable design of `trel-platform-windows` for macOS.

The crate compiles on every target: spec parsing, validation and path helpers
run cross-platform, while AppKit, Carbon, Security and Unix socket calls are
compiled under `cfg(target_os = "macos")`. On non-macOS targets platform
operations return `PlatformError` with `ErrorKind::Unsupported` after
validating caller input (activation and reopen queues still work as portable
in-memory queues).

## Features

| Area | API | What it does |
|---|---|---|
| Bundle paths | `resources_dir_from_exe`, `bundle_resources_dir`, `bundle_fonts_dir` | Derives `Contents/Resources` / `Contents/Resources/Fonts` from the running executable path (for `RenderOptions::font_dir`); returns `None` outside a bundle. |
| Errors | `PlatformError`, `ErrorKind` | Structured kinds (`Unsupported`, `InvalidInput`, `Unavailable`, `NotFound`, `AlreadyRunning`, `OsError(i32)`), operation/message accessors, `Display`/`Error`. |
| Window style | `WindowHandle`, `WindowStyleState`, `set_always_on_top`, `is_always_on_top`, `set_skip_taskbar`, `is_skip_taskbar`, `set_window_visible`, `is_window_visible`, `set_hides_on_deactivate`, `hides_on_deactivate`, `query_window_style`, `validate_window` | Wraps an `NSWindow *` pointer as a portable handle. Always-on-top toggles `NSFloatingWindowLevel`/`NSNormalWindowLevel`; visibility uses `orderFrontRegardless`/`orderOut:`; hide-on-deactivate maps to `NSWindow.hidesOnDeactivate`. Off the main thread AppKit calls return `Unavailable`. `set_skip_taskbar` returns `Unsupported` (no per-window taskbar on macOS) and `is_skip_taskbar` reports `false`. |
| Dock | `set_dock_badge`, `dock_badge`, `request_user_attention`, `cancel_user_attention`, `validate_dock_badge` | `NSDockTile` badge label/clear + `display`, and `NSApplication.requestUserAttention:` (`CriticalRequest`/`InformationalRequest`) returning the request id for `cancelUserAttentionRequest:`. Badge labels are validated (non-empty, ≤64 chars, no control characters). |
| Dock reopen | `install_reopen_observer`, `uninstall_reopen_observer`, `handle_application_reopen`, `try_recv_reopen_event`, `drain_reopen_events`, `ReopenEvent` | Dynamic subclass of the current `NSApplication` delegate overriding `applicationShouldHandleReopen:hasVisibleWindows:` to queue a bounded `ReopenEvent` and forward to the original implementation. Preserves GPUI 0.3's `GPUIApplicationDelegate` (including its `App::on_reopen` callback); installation is main-thread, idempotent and requires an existing delegate. `handle_application_reopen` is the concrete entry point for custom delegates. |
| Notifications | `show_notification`, `validate_notification`, `default_notification_identifier` | `UNUserNotificationCenter` immediate request via `UNMutableNotificationContent`/`UNNotificationRequest` with default sound. Validates non-empty/≤128 title, ≤1024 body, ≤128 identifier and rejects control characters. Checks `NSBundle.mainBundle.bundleIdentifier` and returns `Unavailable` for unbundled processes (UserNotifications aborts outside a bundle). Requests alert+sound authorization once best-effort. |
| Notification clicks | `install_notification_delegate`, `uninstall_notification_delegate`, `is_notification_delegate_installed`, `NotificationActivation`, `validate_notification_activation`, `set_notification_activation_callback`, `clear_notification_activation_callback`, `try_recv_notification_activation`, `drain_notification_activations` | Opt-in `UNUserNotificationCenterDelegate` bridge implemented with `define_class!`. Parses `didReceiveNotificationResponse:withCompletionHandler:` into identifier + optional title/body/action identifier, queues up to `MAX_QUEUED_NOTIFICATION_ACTIVATIONS` (32, oldest dropped) and forwards to an optional callback. Explicit install because GPUI/hosts may own the center delegate; unbundled or non-main-thread installs return `Unavailable` without touching UserNotifications. |
| Tray / status item | `Tray`, `TrayConfig`, `TrayMenuEntry`, `TrayMenuItem`, `TrayIcon`, `TrayEvent`, `validate_tray_config`, `validate_tray_menu` | `NSStatusBar` status item with title, tooltip, optional local image path or SF Symbol icon, visibility (`set_visible`/`is_visible`), and an `NSMenu` of enabled/checked action items and separators with stable unique ids. Clicks queue bounded `TrayEvent`s (`try_recv_event`/`drain_events`, max 32) and optionally invoke `set_event_callback`. `Tray::remove` and `Drop` remove the status item cleanly (drop on the main thread). Validation happens before the main-thread check. |
| Global hotkeys | `Hotkey`, `Modifiers`, `HotkeyManager`, `HotkeyEvent` | Spec parsing (case-insensitive; `Ctrl`/`Control`, `Alt`/`Option`, `Shift`, `Cmd`/`Command`/`Platform`/`Super`/`Meta`/`Win`/`Windows`; F1–F24, letters/digits, `Numpad0`–`9`, Space/Enter/Escape/Tab/arrows/navigation/punctuation) mapped to Carbon virtual key codes. Registers via `RegisterEventHotKey` against the application event target and installs a `kEventHotKeyPressed` handler (`InstallEventHandler`); events are queued and read with `poll_event`/`drain_events`; Drop unregisters. Registration requires the main thread. |
| Single instance | `SingleInstance`, `lock_file_path`, `socket_path` | `flock(LOCK_EX | LOCK_NB)` on a temp-dir lock file plus a local Unix-domain-socket activation listener. `forward_activation(name, payload)` sends framed payloads; the primary reads with `try_recv_activation`/`drain_activations`. Payloads are capped at 32 KiB, queued up to 32 (oldest dropped), and reads/writes time out after 2 s. Drop stops the listener, removes the socket and releases the lock. |
| Keychain | `keychain_store`, `keychain_load`, `keychain_load_string`, `keychain_delete` | Generic-password items via raw CoreFoundation/Security FFI (`SecItemAdd`/`SecItemUpdate`/`SecItemCopyMatching`/`SecItemDelete`). Store adds or updates existing items; load returns `Vec<u8>` (or UTF-8 string helper); delete/load return `NotFound` for missing items. Validates non-empty service/account (≤255 chars, no control characters) and non-empty secrets (≤64 KiB). |

## Requirements and wiring notes

- **Main thread**: AppKit window, Dock, tray and reopen observer helpers
  require the main thread. Calls from other threads return
  `ErrorKind::Unavailable` before touching AppKit (tray and notification
  inputs are validated first). `WindowHandle` wraps `NSWindow * as isize`; the
  caller must keep the window alive while calls run.
- **Thread ownership**: `HotkeyManager` registration/unregistration must run on
  the main thread; the Carbon event handler queues presses when the host's
  AppKit/Carbon run loop dispatches events (`poll_events` does not pump the
  loop). F21–F24 parse and render, but Carbon defines no standard virtual key
  codes for them and registration returns `Unsupported`.
- **Notifications**: real banners require an app bundle with a
  `CFBundleIdentifier` (and a signed/entitled host for distribution). Posting
  returns once the request is submitted; authorization and delivery are
  asynchronous.
- **Notification click activation**: the center delegate is a host-owned
  resource (GPUI 0.3 installs its own `NotificationResponseDelegate`), so this
  crate does not install a delegate implicitly. To use the crate bridge:
  1. Call `install_notification_delegate()` on the main thread once the app is
     running from a bundle (it replaces and retains the center delegate, and
     returns `Unavailable` in unbundled or non-main-thread processes without
     touching UserNotifications).
  2. Optionally call `set_notification_activation_callback(...)`; the callback
     runs on the thread delivering the response, so bounce to your UI thread.
  3. Poll `try_recv_notification_activation()` / `drain_notification_activations()`
     from the host loop. Each `NotificationActivation` has `identifier`,
     `title`, `body` and `action_identifier` (`None` for a default click).
  4. Call `uninstall_notification_delegate()` if the host wants to reclaim the
     delegate (it only clears the delegate if it is still ours).
  The bridge also implements `willPresentNotification` with Banner + List so
  banners stay visible while the app is frontmost.
- **Dock reopen (GPUI-safe)**:
  1. For a GPUI host, call `install_reopen_observer()` on the main thread
     inside the app launch callback (after GPUI has installed
     `GPUIApplicationDelegate`). GPUI's `App::on_reopen` continues to fire
     because the observer forwards `applicationShouldHandleReopen:` to the
     original delegate class IMP.
  2. In a foreground poll task, drain `try_recv_reopen_event()` /
     `drain_reopen_events()`. An event with `has_visible_windows == false`
     (`should_reopen_window()`) means the Dock icon was clicked with no visible
     window; show/create and activate the main window.
  3. `handle_application_reopen(has_visible_windows)` queues the same event
     directly and is the concrete hook for a host that installs its own
     delegate instead of using the observer.
  4. `uninstall_reopen_observer()` restores the original delegate class. If a
     host replaces the `NSApplication` delegate after installing, call
     `install_reopen_observer()` again on the new delegate. Installing before a
     delegate exists returns `Unavailable`.
- **Tray**: create a `Tray` on the main thread with `TrayConfig` (title,
  optional tooltip/icon, visibility, `TrayMenuEntry` list). Poll
  `try_recv_event()` / `drain_events()` from the host loop or install
  `set_event_callback`. Menu ids must be non-empty, unique and ≤64 chars;
  configuration is validated before the main-thread check. `Tray::remove(self)`
  or dropping the tray removes the `NSStatusItem` from the system status bar;
  keep and drop trays on the main thread.
- **Single instance**: names are 1–128 bytes and must not contain control
  characters, `\` or `/`. Lock and socket paths are deterministic FNV-1a
  hashes under `std::env::temp_dir()`; if `TMPDIR` is too long for macOS's
  `sun_path` limit the acquire returns `Unavailable`. Activation payloads are
  untrusted local input; validate them on the primary. A second launch forwards
  an activation payload; a Dock click on an already-running app is observed via
  the reopen bridge above (or a host delegate hook) and both can restore the
  same window.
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
- No real banner delivery, authorization UI or click activation delivery is
  exercised by automated tests; they require a bundled, signed desktop app.
  The delegate/parsing/queue/callback path is unit-tested without a bundle and
  unbundled installs fail with `Unavailable` before calling UserNotifications.
- The reopen observer is exercised through its portable queue and structured
  `Unavailable` errors in tests; the dynamic subclass swap itself requires a
  real main-thread `NSApplication`/delegate and is covered by manual desktop
  smoke testing (the `macos_host` example in `trel-render-gpui` shows wiring).
- Tray validation, queueing, callback and non-main-thread behavior are unit
  tested; creating a visible `NSStatusItem` requires a real main-thread AppKit
  session and is left to the host example/manual run (tests never leave status
  items behind).
- Carbon hotkey delivery depends on the host run loop and has no synthetic
  event test; parser, validation and non-main-thread structured errors are
  tested.
- Non-macOS builds are compiling stubs that return `ErrorKind::Unsupported`
  after input validation (activation/reopen queues remain portable).

## Testing

```sh
cargo test -p trel-platform-macos --locked
cargo check -p trel-platform-macos --target x86_64-unknown-linux-gnu --all-targets --locked
```

Tests cover error kinds, handle roundtrips/validation, null-window and
non-main-thread structured errors, Dock badge validation, notification
validation/identifier generation/bundle guard, activation parsing/truncation/
queue bounds/callback forwarding, reopen queue ordering/bounds and non-main-
thread errors, tray config/menu validation/event queue bounds/callbacks and
non-main-thread errors, hotkey parser/modifiers/parts validation,
single-instance name/payload/frame validation, deterministic path derivation,
macOS `flock` acquire/reacquire/forward/queue-bound roundtrip, keychain input
validation and a macOS keychain roundtrip that skips when the keychain reports
`Unavailable`.
