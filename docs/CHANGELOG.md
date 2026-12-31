# Changelog

All notable changes to this project are documented in this file.

## [0.1.0] - Unreleased (public alpha)

### Added
- Style system WP0 (shadcn/ui visual baseline foundation):
  - `trel-core::style`: first-class `Node.style: Option<NodeStyle>`, `variant`/`size`,
    `ColorRef`, `Background`, `Border`, `Radius`, `ShadowRef`, `Dimension`, `Edges`,
    `TextStyle`, `StateStyles`, JSON contract tests, field-wise merging and structured
    style diagnostics (`style/unknown-token`, `style/invalid-value`, `style/out-of-range`,
    `style/warning`) integrated with `Node::validate_props`; incremental `NodeFields`
    patches carry style/variant/size.
  - `trel-theme`: semantic surface/text/border/status/accent/chart/sidebar/elevation/
    syntax/chat tokens plus type scale/weights/line heights and shadcn radius tokens with
    light/dark overrides; `[token]` alias/derived tokens (`mix`/`alpha`, cycle diagnostics,
    custom CSS variables); built-in `shadcn-zinc` theme and `Theme::builtin` names accepted
    by `app.theme` and `trel preview --theme shadcn-zinc`; `StyleResolver`,
    `CompiledStyle`, `StyleCache`/`StyleCacheKey` with theme-revision fingerprints and
    theme-backed style validation.
  - `trel-render-gpui` theme bridge and shared contract tests cover the expanded token
    registry (including `shadcn-zinc`) consistently across HTML CSS variables and
    `ResolvedTheme`.
- Follow-up completion pass (all previously listed gaps except code signing/notarization):
  - macOS P1: `trel-platform-macos` adds `NSStatusItem` tray/menu (`Tray`, `TrayConfig`,
    `TrayMenuEntry`, `TrayEvent`, bounded queue/callback), opt-in
    `UNUserNotificationCenterDelegate` click activation (`install_notification_delegate`,
    `NotificationActivation` queue/callback, foreground banner presentation), and a GPUI-safe
    Dock reopen bridge (`install_reopen_observer` dynamic delegate subclass forwarding the
    original IMP, `ReopenEvent`, `handle_application_reopen`). Added
    `trel-render-gpui/examples/macos_host.rs`, crate docs, and 35 platform tests.
  - Accessibility: GPUI synthetic AccessKit nodes now preserve semantic parent/child
    hierarchy (Window root maps to the rendered container; top-level semantic nodes only under
    root). Focus actions move real GPUI keyboard focus; SetValue/SetText update local editable
    drafts (clear IME mark, caret end, max-length) and supported value/toggle previews,
    emit `on_text_change`/`on_value_change`, and still forward `ActionEvent.arg`;
    `TrelView::handle_accessibility_action` exposes the same local-effect + callback path for
    tests/hosts. `tests/a11y_integration.rs` verifies hierarchy, Focus, SetValue and Click.
  - HTML preview parity: `trel-render-html::RenderOptions::submit_on_enter` and
    `trel preview --submit-on-enter` implement single-line Enter submit (keep focus, flush
    draft, Press preferred over Click, no-op without action), Textarea Enter/Cmd/Ctrl+Enter
    submit, Shift+Enter newline, and IME composition guards (JS harness + Rust tests).
  - Async host: `examples/opencode_sse_host.rs` + `examples/support/opencode_sse.rs` +
    `tests/opencode_sse_host.rs` implement a real tokio runtime/HTTP/1.1 SSE client
    (chunked/Content-Length/close-delimited), OpenCode event mapping/dedup, reconnect/retry
    backoff, bounded 64-event/16ms batches, atomic rollback republish, draft/IME preservation
    and `retry:` resume tests against a local mock SSE server. Added workspace/dev `tokio`.
  - Benchmarks & persistence: `trel-bench` `native.chat_stream` now reports
    `rss_before_kb`/`rss_after_kb`/`rss_delta_kb` (Linux `/proc`, macOS `task_info`/`ps`,
    Windows `GetProcessMemoryInfo`), documented in `BENCHMARKS.md`; added compiled
    `crates/trel-runtime/tests/handwritten_rusqlite.rs` for host-owned domain tables with
    explicit schema/FK/index, transactional writeback, failure compensation, undo/redo and
    restart reload, and updated `HANDWRITTEN_APP.md`.
  - Linux platform crate: added zero-dependency `crates/trel-platform-linux` with real
    `flock`+Unix-socket single instance/activation forwarding, EWMH `wmctrl`/`xprop` window
    style bridge, `notify-send` notifications, `secret-tool` secret bridge, XDG
    resource/font path helpers, portable hotkey parsing, tray model/event queue, and
    `backend_status()`; Linux global hotkey manager and StatusNotifierItem tray backend remain
    explicit `Unsupported` boundaries.
  - Docs/CI: updated README/NATIVE_RENDERER_GUIDE/GAP/TESTING/AGENTS/HANDWRITTEN_APP and
    included `trel-platform-linux`/macOS platform crate in fmt/CI verification. macOS `.app`
    packaging, Developer ID signing and notarization remain out of scope (require Apple
    credentials); real desktop VoiceOver/IME/tray/notification banner QA remains manual.
- eros-facing native contracts and recipes:
  - `HANDWRITTEN_APP.md` documents hand-written `impl App` (required/optional methods,
    snapshot/restore/state/describe contracts, `HostEvent::Signal` shape,
    capabilities/invoke/act semantics), async host ingestion (background thread/tokio
    channel → foreground `Session::signal_batch` → coalescing/throttling and atomic
    rollback) with a runnable `examples/async_host.rs`, the full event callback table,
    `set_tree` draft/focus/IME preservation rules (plus `tests/input_contracts.rs`),
    RichText chat blocks/`StreamingMarkdownCache`/virtualized List `stick-bottom`,
    hand-written SQLite persistence guidance, and font bundle resources guidance.
  - `ActionEvent` gains `arg: Option<String>` (currently populated by AccessKit
    SetValue value data; `None` for pointer/keyboard events).
  - `RenderOptions::submit_on_enter(true)` (and `TrelView::set_submit_on_enter`)
    implements Enter-to-submit: single-line inputs emit `Action::Press` (fallback
    `Action::Click`) and keep focus; `Textarea` submits on Enter / Cmd/Ctrl+Enter and
    inserts a newline on Shift+Enter; Enter while an IME marked range is active is
    swallowed (no submit/blur/newline). Tests include IME composition and modifiers.
  - macOS-style editing keys on the shared text editor: `Cmd+←/→` line start/end,
    `Cmd+↑/↓` document start/end, `Cmd+Backspace/Delete` delete to line boundary,
    `Option+Backspace/Delete` (and Ctrl variants) delete a word.
  - GPUI built-in accessibility integration: `TrelView` publishes every semantic node
    as synthetic AccessKit children of the root container while a11y is active and
    forwards Click/Focus/SetValue actions through `Window::on_a11y_action` into
    `ActionEvent`; `tests/a11y_integration.rs` activates a real GPUI a11y tree in mock
    platform. Corrects the earlier claim that GPUI 0.3 had no accessibility hook;
    `accessibility::build_tree` and `UiaBridge` remain for non-GPUI hosts.
  - Board drag-and-drop recipe: `examples/board_drag.rs` and `tests/board_drag.rs`
    (3-column kanban via `Row`/`Scroll`/`Card`/`ListItem`, same-column reorder,
    cross-column move, empty-column drop, `on_host_event → Session::act_drag`).
  - Streaming chat test/example/benchmark: 1000 virtualized messages with
    `RichText` blocks and `stick-bottom`; `tests/chat_stream.rs`, `examples/chat_stream.rs`,
    and `trel-bench --quick --only chat` measure append-only incremental parse
    (`full_parses == 1`) and frame timing.
- End-to-end native runtime integration: `trel-render-gpui` adds
  `examples/session_counter.rs` (queue `on_action` events, call `Session::act`, publish
  `Session::tree()` through `TrelView::set_tree`) and `tests/runtime_integration.rs`,
  which runs a real `trel-runtime::Session<CounterApp>` against `TrelView` on the GPUI
  mock platform covering button actions, text input changes and undo/redo tree updates.
  `trel-runtime` is a dev-dependency only, so the renderer crate's public dependency set
  is unchanged.
- Generated incremental-view differential test: `examples/tasks/tests/tasks.rs` adds
  `random_operation_sequences_keep_incremental_view_equal_to_full_view`, a fixed-seed
  300-step sequence of create/edit/toggle/complete/delete/filter/sort/select/form/toast
  operations plus periodic undo/redo that asserts `app.view() == *session.tree()` after
  every step.
- Documentation and toolchain corrections: `trel-render-gpui`, `trel-contract-tests`
  and `trel-bench` now declare `rust-version = "1.100"` because GPUI 0.3.0 uses standard
  library APIs stabilized in Rust 1.98–1.100 (`map_or_default`, `DropGuard`,
  `trim_prefix`/`trim_suffix`) — the previous 1.89 claim fails on Rust 1.96. Fixed
  `NATIVE_RENDERER_GAP.md` row counts/stale baseline/63-role text, removed the
  nonexistent `COMPONENT_ROADMAP.md` references, updated the stale `trel docs query
  preview` text claiming the GPU renderer was absent, clarified that
  `build_tree_with_bounds` expects physical pixels while `TrelView::node_bounds` returns
  logical pixels, and documented that `UiaBridge` still requires host-side
  `WM_GETOBJECT` subclassing (not provided by GPUI 0.3). Windows hidden-window tests now
  fail loudly when `CreateWindowExW` fails instead of silently skipping, and environment
  skips print their reason. Also fixed cross-platform test/lint blockers found while
  verifying: the GPUI mock-platform OLE status test now expects `NoWindowHandle` on
  Windows and `Unsupported` elsewhere, CLI client/session e2e and transport roundtrip
  test temp directories use short names so Unix sockets fit `SUN_LEN` on macOS, and
  Windows-only helper functions are `cfg(any(windows, test))` so non-Windows
  `clippy -D warnings` passes.
- Real GPUI headless GPU snapshots (`NATIVE_RENDERER_GAP.md` 6.1/6.4):
  `trel-render-gpui` adds additive feature `gpu-snapshot` and `gpu_snapshot` module:
  `render_gpu_image`/`render_gpu_fixture`/`render_gpu_fixtures`/`update_gpu_goldens`/
  `verify_gpu_goldens` render the real `TrelView` element tree through
  `gpui::HeadlessAppContext` and read back `Window::render_to_image()` from
  `gpui_platform::current_headless_renderer()` — Linux `WgpuHeadlessRenderer` with a
  real `gpui_renderer_wgpu::CosmicTextSystem` (no display server/X11/Wayland features),
  macOS `MetalHeadlessRenderer` with the platform text system (main thread required) —
  then encode with the existing deterministic in-crate PNG/SHA-256 helpers (1x device
  scale). Added `examples/gpu_snapshots.rs`, `harness = false` `tests/gpu_snapshots.rs`
  (main-thread entry, visual invariants: dimensions/non-flat/light-dark-custom
  differences/cross-run determinism; skips on Windows), `tests/gpu_snapshots/README.md`
  and `--update`/`UPDATE_GPU_SNAPSHOTS=1` determinism-checked golden update plus
  byte-exact verification mode. Windows GPUI 0.3.0 has no `PlatformHeadlessRenderer`, so
  `render_gpu_image` returns an explicit error there and the existing CPU software
  fallback remains; no Windows GPU output is faked. Added CI job
  `native-render-linux-gpu` (`ubuntu-latest` + Mesa lavapipe software Vulkan, EGL/GL,
  libxkbcommon, DejaVu/Noto CJK fonts) running the real headless snapshot test/example:
  verifies committed `tests/gpu_snapshots/manifest.txt` when present, otherwise
  generates the first real Linux capture set with `-- --update` and uploads it as the
  `trel-gpu-snapshots-linux` artifact for review/commit. Because no Linux/macOS GPU
  environment was available while implementing this on Windows, no GPU PNG/hash is
  committed yet (initial directory carries only README); the CI job and macOS branch
  are not yet verified on real CI, and Linux was only cross-checked with
  `cargo check --target x86_64-unknown-linux-gnu --features gpu-snapshot`. Updated
  `Cargo.lock` dependency edges for the feature (`gpui_platform/test-support` and the
  Linux-only optional `gpui_renderer_wgpu` direct dependency) and refreshed
  README/TESTING/NATIVE_RENDERER_GUIDE/GAP docs. Real GPU goldens are environment-bound
  (driver/fonts) and not portable across GPUs or OSes.
- Windows OS-level window/OLE/IME integration (`NATIVE_RENDERER_GAP.md` 1.2/2.2/2.7/2.8/5.6,
  now honestly marked `[~]` with remaining desktop-only boundaries):
  `trel-platform-windows` adds `window_style` (`set_always_on_top`/`is_always_on_top` via
  `SetWindowPos(HWND_TOPMOST/HWND_NOTOPMOST)`, `set_skip_taskbar`/`is_skip_taskbar` via
  `SetWindowLongPtrW(GWL_EXSTYLE, WS_EX_TOOLWINDOW/WS_EX_APPWINDOW)`, `set_window_visible`/
  `is_window_visible` via `ShowWindow`/`IsWindowVisible`, `query_window_style`) with real
  hidden-window Win32 tests; `drag_source` (`begin_file_drag`/`begin_text_drag` building
  `CF_HDROP`/`CF_UNICODETEXT` `IDataObject`s with a default `IDropSource` and `DoDragDrop`,
  `DragEffect` bitset, pure path/text validation/wide encoding, `IDataObject::GetData`
  tests, non-Windows `Unsupported` stubs); and IME logical-bounds adapter
  `ime_caret_bounds`/`set_ime_caret_from_bounds` (scale-factor validation, IMM32
  composition/candidate placement). `trel-render-gpui` adds `native` (GPUI window HWND via
  `raw-window-handle` `HasWindowHandle` + UFCS; `sync_ime_caret_bounds`; OLE drag-out
  wrappers), applies `WindowConfig` `always_on_top`/`skip_taskbar`/new `hide_on_blur` and
  `WindowFlags` on open/runtime via `TrelView`/`WindowManager` methods plus a GPUI
  activation observer (hide on blur, re-apply topmost/taskbar on activation), calls the
  IME adapter from `bounds_for_range` when an HWND exists, and adds opt-in
  `RenderOptions::ole_drop(true)` auto-registration of `OleFileDropTarget` with RAII
  revoke and per-frame `drain_ole_drops` into `handle_external_files` (reporting
  `OleDropStatus`; GPUI 0.3's own Windows `IDropTarget` yields `AlreadyRegistered` while
  GPUI's `on_drop` continues to deliver files). Added `raw-window-handle = "0.6"` (already
  in `Cargo.lock`/GPUI dependency graph) as a direct workspace dependency.
  Boundaries: mock GPUI windows expose no HWND (tests cover structured `Unavailable`/
  `NoWindowHandle` paths); real GPUI-window flag/hide-on-blur behavior, real IME
  candidate windows/TSF, interactive `DoDragDrop` drag-out (STA desktop + message pump,
  not auto-started from pointer drags), real desktop OLE drop e2e and WinRT toast click
  activation remain desktop-only/manual verification gaps.
- Font resource loading and verified shaping/bidi evidence (`NATIVE_RENDERER_GAP.md` 1.5/2):
  `trel-render-gpui` adds a `fonts` module with `RenderOptions::font_dir(path)`,
  `register_font_file(path)`, `register_font_asset(asset)` and
  `font_from_bytes(name, bytes, weight, style)` plus free helpers
  `register_font_file(cx, path)`/`register_font_dir(cx, path)`/`register_font_assets`
  and `register_font_file_in`/`register_font_dir_in`. Local `.ttf`/`.otf`/`.ttc`
  resources are validated (allowed extension, regular non-symlink file, empty-file
  rejection, 32 MiB per file, 32 files/128 MiB per directory, TTF/OTF/TTC container
  signature, weight 100..=900, non-empty name) with structured `FontError`,
  `FontWarning` and `FontRegistration` reports, and are registered through GPUI 0.3
  `TextSystem::add_fonts` (DirectWrite in-memory font loader on Windows,
  CoreText/font-kit on macOS, cosmic-text/fontdb on Linux). `open_window`, `run` and
  `open_window_with_config` register configured sources before window creation and
  expose the report through `TrelView::font_registration()`; `RenderOptions::register_fonts(cx)`
  supports hosts building `TrelView` directly. No font files are bundled or downloaded.
  Documented and verified the dependency/pros shaping stack: Windows DirectWrite
  `IDWriteTextLayout`, Linux `cosmic-text 0.19` + `harfrust 0.5.2` + `unicode-bidi 0.3.18`
  + `unicode-linebreak 0.1.5`, macOS CoreText `CTLine`, with GPUI line wrapping via
  `icu_segmenter`. Added Windows real-platform tests (`tests/font_shaping.rs`, skipped
  gracefully on non-Windows/unavailable backend) for system font file registration,
  mixed Latin/Arabic/Hebrew/CJK bidi visual reordering, CJK UAX #14 wrapping,
  emoji/ZWJ shaping and normal/bold/italic face resolution; documented boundaries
  (no explicit RTL paragraph direction/alignment option, editor caret movement remains
  logical grapheme order without visual-order bidi caret/multi-cursor/rich-text editing,
  remote/bundled font downloads remain host boundaries). Existing software snapshot
  goldens unchanged.
- Default incremental/shared views for generated apps (`NATIVE_RENDERER_GAP.md` 3.5/3.6/4.3):
  `trel-runtime` adds the `view` module with `ViewCache<S>`/`ViewCacheStats`
  (`shared_or_build` reuses the cached `Arc<SemanticTree>` for an unchanged logical view
  state, `patch_state` computes a `TreePatch` from the cached previous state and returns an
  empty patch for unchanged state; cache fields are skipped by serde, ignore equality, and
  reset on `restore`/checkpoint/rollback while statistics stay cumulative) plus reusable
  patch helpers (`node_at_path`, `child_path`, `children_ids_match`,
  `push_node_updates`, `push_subtree_enabled`, `push_node_enabled`,
  `push_enabled_override`, `push_reconcile_children`). `trel-codegen` now generates
  `build_row_node`/`build_empty_node`, `TasksState::patch_screen`, `build_full_tree`,
  `patch_view`, `view_shared` and `view_patch` for generated apps: row inline edits,
  checkbox toggles, selection, sort/filter (including empty-status insertion/removal),
  row create/delete, Toast appear/update/dismiss, and form open/close/field edits/validation
  errors produce targeted `UpdateFields`/`UpdateState` and id-based
  `Insert`/`Remove`/`Reorder` patches without rebuilding the full tree; unchanged view
  states share the previous `Arc`; structural mismatch or rejected patches fall back safely
  to `view_shared`/`view`. `examples/tasks` and `examples/tasks-sqlite` were regenerated
  (memory default output now intentionally includes incremental views; sqlite adds no
  incremental-specific code). Added generated default tests plus
  `examples/tasks`/`examples/tasks-sqlite` tests covering hot paths (asserting
  `full_builds == 1`, `patch_hits > 0`, small inline-edit patches with only update ops,
  `tree == app.view()`), shared `Arc` reuse for no-op transitions, rejected-patch fallback,
  undo/redo, checkpoint and SQLite restart; updated README/TESTING/GAP/CLI embedded docs.
  Remaining boundaries: `restore` (undo/redo/checkpoint/rollback) clears cache state and
  rebuilds once before patching again; the runtime still computes a whole-tree `tree_diff`
  and clones the immutable snapshot to apply a patch; hand-written apps must opt in via
  `ViewCache`/`view_patch`; renderers do not consume `TreePatch` directly yet.
- Final GPUI adjacent-gap completion (`NATIVE_RENDERER_GAP.md` 1.2/1.4/1.8/2.4/2.5/2.7/2.8/3.1/3.4):
  `trel-render-gpui` adds `DragDropEvent::to_payload`/`to_payload_with_coordinates`/
  `to_host_event`/`action_arg` bridges to `trel_core::DragPayload`, `HostEvent::Drag` and
  the legacy `Action::Drag` argument, optional multi-select drag `selected_ids` on both
  `DragDropEvent` and additive `DragPayload` (legacy JSON shapes unchanged), and
  `RenderOptions::on_host_event`/`forward_drag_drop_to_host_event` forwarding completed drags
  as `HostEvent::Drag { phase: Drop }`; pure cancelable/retargetable `AnimationController`
  (eased/spring, continuity on retarget, freeze on cancel, reduced-motion snap) and
  interruptible palette `InteractionTransition` integrated with the interaction graph;
  opt-in kinetic inertial scrolling (`virtual_scroll::KineticScroll` velocity/friction/
  settle/clamp model + `RenderOptions::kinetic_scroll(true)`/`kinetic-scroll` token + 16ms
  virtual-list timer, disabled by default); menu keyboard roving into cascading submenus
  (Right/Enter/Space open and focus first child, Left closes to parent, roving inside active
  submenu) plus prefix typeahead with repeated-character cycling; native RichText
  `StreamingMarkdownCache` consuming shared `MarkdownStream` so appended `value` tails feed
  incrementally without re-parsing finalized blocks (`TrelView::rich_cache_stats` exposes
  full/incremental counts and block delta; final blocks/HTML match one-shot parsing; residual
  boundary: single RichText node without per-block child Role protocol); all remaining
  `trel-render-gpui` prop reads migrated from legacy `parse_props` to `CompiledProps` with
  typed layout/table/input/slider views (behavior and software snapshot goldens unchanged);
  HiDPI `layout::hairline_px`/`snap_device_pixel` helpers used by `Separator`;
  `WindowManager::install_close_autosave`/`auto_save_path`/`clear_close_autosave` using GPUI
  `Window::on_window_should_close` (plus registration for later-opened windows); optional
  Windows OLE file-drop bridge `ole::OleFileDropTarget`/`OleDropQueue` with cross-platform
  pure conversion helpers and `TrelView::handle_external_files`. Documented host/platform
  boundaries: GPUI 0.3 has no OS z-order/always-on-top options, GPUI 0.3 `Window` does not
  expose HWND directly (host supplies HWND and pumps OLE), cross-window/OS drag-out and real
  OS input e2e remain host-owned, `[css]`/`[component.*]` native overrides and remote/bundled
  font asset loading remain HTML/host boundaries, and per-element persistent animation
  coverage beyond current entry/press/spinner/progress wiring remains incremental.
  Tests: pure/unit coverage plus mock-platform driver tests for drag host-event bridge and
  multi-select, menu submenu keyboard/typeahead, opt-in kinetic scroll settling, and RichText
  streaming cache stats; existing snapshot goldens unchanged.
- Native renderer snapshot + interaction test pipeline (`NATIVE_RENDERER_GAP.md` 6.1/6.2/6.4,
  software fallback only): `trel-render-gpui::snapshot` adds a deterministic CPU paint-list
  rasterizer for a representative role subset (integer geometry, 4x subpixel coverage for
  rounded rects/circles, fixed 5x7 ASCII dot-matrix and 7x7 CJK block glyphs with
  font-independent metrics) with an in-crate fixed-Huffman/LZ77 PNG encoder and SHA-256
  implementation (no new dependencies). Five golden fixtures (light, dark, custom theme,
  form states, Chinese text blocks) and a SHA-256 `manifest.txt` live in
  `crates/trel-render-gpui/tests/snapshots/`; `tests/snapshots.rs` verifies bytes, hashes and
  determinism, `examples/snapshots.rs` verifies/updates them, and `UPDATE_SNAPSHOTS=1` or
  `--example snapshots -- --update` regenerates goldens. This is explicitly a CPU software
  fallback snapshot, not a GPUI scene/GPU frame capture. Added reusable `tests/support/mod.rs`
  (`Driver` for mock-platform click/right-click/drag/wheel/keyboard/IME/clock/tree helpers) and
  `tests/interaction_driver.rs` covering pointer drag threshold/cancel/structured reorder,
  virtual-list wheel Pixels/Lines/clamping and absence of built-in inertia, keyboard
  navigation/roving tabs/focus trap/Escape restore, IME surrogate-pair composition and
  commit/unmark, context-menu local open/dismiss/keyboard action, and external file drop
  Entered/Pending/Submit/Exited plus `pick_files` selected/cancelled callbacks. Updated the
  `native-render-windows` CI job to run mock-platform/interaction tests, `interaction_driver`
  and software snapshot golden verification with `UPDATE_SNAPSHOTS=0` (no GPU/display) and
  refreshed README/AGENTS/TESTING/NATIVE_RENDERER_GUIDE/GAP docs; also applied a pre-existing
  rustfmt fix in `trel-render-gpui/src/rich.rs` so the package fmt gate passes.
- Structured host events and runtime hot-path contracts (`NATIVE_RENDERER_GAP.md`
  3.3/3.6/4.3): `trel-core` adds `DragPhase`/`DragPayload` (source/target node ids,
  parent ids, indices, source/target columns, logical x/y coordinates and the compatible
  single-string payload), `WindowEvent`, `CompositionPhase`/`TextCompositionEvent` and
  additive `HostEvent::{Drag, Window, TextComposition}` variants; legacy
  `timer_fired`/`signal` JSON is unchanged and `Action` remains the same closed `Copy`
  15-variant enum. `ComponentSchema::supports_structured_drag()` exposes structured drag
  eligibility. `trel-runtime` adds `Session::act_drag(phase, payload)` /
  `drag_drop(payload)` / `window_event(event)` / `text_composition(event)` and generic
  `host_event(event)`, which validate payloads (source exists/enabled/declares
  `Action::Drag`, target/node existence, finite geometry/coordinates, window kind,
  cursor bounds), dispatch `HostEvent` through `App::on_event`, log one non-undoable
  `CommandRecord::HostEvent` (preserving redo; checkpoint shape validation rejects
  tampered host events), and keep signal feedback chain semantics. `trel-proto` adds
  RPC `drag` (nested or flat payload), `window_event`, `text_composition` and
  `host_event`; `trel-cli` adds `trel drag`, `trel window-event`,
  `trel text-composition`; `trel-test` adds drag/window/composition helpers; embedded
  `trel catalog host_events` / docs `events` describe the model. Runtime performance:
  `state_hash` is computed lazily via `OnceLock` (no `App::state()` on commit when
  logging is disabled), `App::state_hash()` provides an exact fast path, `tree_diff`
  avoids per-node ancestor clones, empty `view_patch` reuses the previous tree `Arc`,
  and the opt-in `App::transitions_are_atomic()` contract lets non-undoable/non-store
  transitions on atomic apps skip full `snapshot()` calls while undoable/store/non-atomic
  paths keep failure/undo rollback snapshots. Generated apps now declare
  `transitions_are_atomic() -> true`, no-op unknown `HostEvent` variants with a wildcard
  `on_event` arm, and `examples/tasks` / `examples/tasks-sqlite` generated `app.rs` were
  regenerated (other generated bytes unchanged; memory/sqlite drift checks pass).
  Added `trel-core/tests/host_events.rs`, `trel-runtime/tests/runtime_host_event_tests.rs`
  and a large-tree `runtime_perf` hot-path test covering snapshot/state call counts,
  atomic failure behavior, store-backed rollback, lazy hashes and empty-patch Arc reuse;
  `trel-proto`/`trel-cli` cover RPC/CLI round-trips and validation errors.
  Boundaries: generated apps still rebuild the full tree via `view()` (no automatic
  incremental view generation; docs explain wrapping/hand-written `view_shared`/
  `view_patch`), undoable transitions still snapshot for undo, and the runtime remains a
  synchronous deterministic state machine with host-provided async I/O.
- Final GPUI native-renderer coverage (`trel-render-gpui`, GPUI 0.3.0): added dedicated
  native renderers for the remaining 31 roles so `SUPPORTED_ROLES` covers all 94 roles
  (`Scrollbar`, `Positioned`, `NumberInput`, `LoadingOverlay`, `ExpansionTile`,
  `Breadcrumb`, `TreeView`, `Stepper`, `Chip`, `Upload`, `ColorPicker`, `Rating`,
  `TagInput`, `MaskedInput`, `OtpInput`, `Timeline`, `Carousel`, `Calendar`, `Statistic`,
  `Chart` bars/`line` SVG proxy, `Heatmap`, `RefreshIndicator`, `AppBar`,
  `NavigationBar`, `NavigationRail`, `NavigationDrawer`, `Scaffold`, plus safe non-network
  placeholders for `Map`, `WebView`, `Video` and `Canvas`; `RenderKind::Fallback` remains
  only as a defensive future-role container). Added layout min/max/percentage constraints,
  `Positioned` alignment and pixel/percent offsets, `Scroll` clipping with lightweight
  scrollbar placeholders, grapheme-aware text ellipsis and visual link styling
  (`link`/`href`/`url`), and a reusable interaction transition graph
  (`InteractionState`/`InteractionTarget`/`InteractionColors`/`InteractionGraph`/
  `interaction_graph`) wired into button/icon-button/card/input state palettes. Improved
  text editing to UAX #29 extended grapheme-cluster caret movement/deletion via
  `unicode-segmentation` and shared the native editor path with `NumberInput` (prefix/
  suffix), `MaskedInput` (mask capacity max length), `OtpInput` (`length`) and `TagInput`
  (chips above input). Added local interaction previews without mutating the semantic tree:
  Checkbox/Radio/Switch toggles and Combobox option cycling/selection report
  `on_value_change` plus declared actions, ExpansionTile/TreeView expand/collapse
  previews, Rating/ColorPicker/Carousel/Scrollbar interactions, and host tree updates
  replace previews; HoverCard leave grace period (`leave-delay=N` /
  `RenderOptions::hover_card_leave_delay`, default 0), Toast hover pause/resume of
  auto-dismiss countdown, PopupMenu/ContextMenu cascading submenus (hover/click, up to 3
  levels, Escape closes submenu first), Upload `accept=...` filtering with
  `files::pick_files_with_app` picker + external-drop routing (`TrelView::uploaded_files`,
  still emitting `on_files_dropped`), interactive native RichText chat-block folds
  (`chat_fold_key`/`TrelView::chat_fold_open`) consuming shared
  `trel_render_html::highlight` tokens for fenced code and patches. Added
  `WindowManager::save_state`/`load_state` versioned JSON persistence (≤64 windows,
  ≤256 KiB, clamped geometry, duplicate cleanup, atomic write, safe path validation
  rejecting `..`/directories/symlinks), `WindowConfig::position` and
  `SavedWindowState::to_window_config`; cross-platform pure AccessKit builder
  `accessibility::build_tree`/`build_tree_with_bounds` reusing
  `trel-platform-windows::accessibility` with documented host-owned Windows UIA wiring
  (`UiaBridge`; no macOS/Linux bridge); optional pure shortcut registry
  (`Shortcut`/`ShortcutModifiers`/`ShortcutRegistry`) installable on `TrelView` with
  `set_shortcuts`/`bind_shortcut`/`set_on_shortcut`. Documented remaining boundaries
  (GPU/PNG frame capture unavailable on Windows GPUI 0.3, no full shaping/bidi or
  multi-cursor editing, no real map/webview/video backend, no OS z-order/auto-save,
  OS drag-out/OLE drag-in still host/platform-wired, `[css]`/component overrides and
  bundled font loading HTML/host-only). Added unit tests and
  `tests/roles_and_interactions.rs` mock-platform coverage for the new roles,
  interactions, timers, submenu, chat folds, upload filtering, shortcuts, native input
  length limits, layout constraints and window state persistence.
- Persistent storage (`NATIVE_RENDERER_GAP.md` 4.4): `app.store` now accepts `memory`
  (default, unchanged) and `sqlite` with an optional project-relative `app.store_path`
  (`.sqlite3`/`.sqlite`/`.db`, default `.trel/store.sqlite3`; absolute paths, drive/scheme
  prefixes, backslashes, `.`/`..` components and escaping symlinks are rejected with
  `TREL-SPEC-0014`; `TREL_STORE_PATH` overrides the path at runtime). Added workspace crates
  `trel-store` (`Store` trait with ordered JSON-object collections, `MemoryStore`,
  `StoreConfig`/`StoreError`, safe store path validation/resolution) and `trel-store-sqlite`
  (`SqliteStore`/`open_store` using `rusqlite` 0.32.1 bundled SQLite via `libsqlite3-sys`/`cc`,
  transactional whole-collection replacement with collection-existence and schema-version
  checks, corruption/error reporting). `App` gained default `load_from_store`/`save_to_store`
  hooks and `AppInit::store_config`; `Session::launch_with_store` /
  `launch_as_with_config_and_store` / `launch_with_principal_and_config_and_store` load or seed
  persisted rows at launch and persist after every committed mutation (including undo, redo,
  signals/batches and checkpoint restore) with save-failure rollback, while `TestApp::new`
  remains memory-only and `TestApp::new_with_store` attaches an explicit store. Codegen emits
  `src/generated/store.rs`, `AppInit::store_config`, `App::load_from_store`/`save_to_store` and a
  collision-free `fresh_id` helper plus a restart round-trip test **only** for sqlite specs;
  memory-store generated output (including `examples/tasks`) stays byte-identical.
  `serve_session`/`trel run` open the configured store automatically. Added
  `examples/tasks-sqlite` with cross-restart form create/edit/delete, complete, undo/redo,
  ordering/ID and corrupt-row tests; store crates cover CRUD, ordering, restart, invalid-row
  atomicity, corrupt files/rows/schema, path validation/escaping and environment override.
  Boundaries: only record rows persist (filters/sort/selection/dialog/toast are transient),
  each mutation replaces the whole collection in one transaction (no row-level diff, schema
  migration, encryption or multi-writer coordination beyond SQLite `busy_timeout`), and the
  generator still supports one table screen plus at most one form dialog.
- Native GPUI advanced T2/T3 renderer layer in `trel-render-gpui` (GPUI 0.3.0, still an
  experimental workspace member): windowed variable-height virtual scrolling for `List` and
  `Table` (`virtual_scroll`: `VirtualScrollOptions`, `VirtualListModel`, pure visible-range
  binary search, measured-height layout probes, anchor preservation, stick-to-bottom,
  wheel scrolling, `VirtualRenderStats`/`TrelView::virtual_stats`; node tokens `virtual`,
  `max-h`, `item-h`, `overscan`, `stick-bottom`); theme-driven motion (`animation` pure
  cubic-bezier/spring/reduced-motion helpers wired into modal/popup/toast entry, semantic
  `pressed` feedback, Spinner and indeterminate/circular Progress; GPUI `AnimationExt` +
  `reduce_motion`); pointer drag-and-drop state machine (`drag`: threshold, detachable
  drop-target hit testing, local/`NodeState` indicators, structured `DragDropEvent` via
  `RenderOptions::on_drag_drop` without mutating the tree); right-click opening of attached
  `ContextMenu`, HoverCard hover-delay timers, optional Toast auto-dismiss timers
  (`timeout`/`auto-dismiss` tokens, `on_toast_dismiss`), external file-drop boundary
  (`on_files_dropped`) and `files::pick_files` dialog helper; multi-window helpers
  (`windows`: `WindowConfig`, `WindowManager`, `open_window_with_config`; GPUI 0.3 lacks
  always-on-top/skip-taskbar options, documented); and 14 additional dedicated role renderers
  (`Banner`, `Empty`, `RichText` reusing `trel_render_html::markdown`, `CodeViewer` with
  lightweight syntax/diff styling via new `syntax` module, `Table`/`ColumnHeader`/`Cell`
  windowed table, `Slider`, `Search` on the native editor path, `MultiSelect`,
  `SegmentedButton`, `DatePicker` with `calendar` month grid, `TimePicker`, `Pagination`,
  and circular `Progress`), bringing `SUPPORTED_ROLES` from 49 to 63. Added
  `ValueChangeEvent`/`on_value_change`, `TrelView::control_value`, `node_bounds`,
  `scroll_node_to`, `is_dragging`/`drag_source_id`/`drag_target_id`, and
  `is_node_visible`; `trel-render-gpui` now depends on the workspace
  `trel-render-html` crate solely for the shared Markdown parser. Documented remaining
  limits (no pre-measure pass, no custom scroll inertia, single-window pointer drags only,
  no AccessKit projection, no GPU/PNG snapshot, GPUI motion has no CSS transition graph).
  Added pure unit tests plus `tests/advanced.rs` mock-platform coverage (5000-row list /
  2000-row table windowing, wheel scroll, drag/drop payload, right-click ContextMenu,
  HoverCard delay, Toast timer, Slider/Pagination values, external file drop, window manager).
- Typed/compiled component props: `trel-core` now exposes `CompiledProps` (`Node::compile_props()` /
  `compile_props_checked()`, `Role::compile_props()` / `compile_props_checked()`,
  `ComponentSchema::compile_props()`), `CompiledProp`, typed `PropValue`
  (`Int`/`Number`/`Enum`/`Text`/`YearMonth`), `YearMonth`, and role-shaped views
  (`Alignment`, `WrapAlignment`/`WrapProps`, `TooltipPlacement`, `GridProps`,
  `PaddingEdges`, `ScrollProps`, `TextInputProps`, `TableProps`, `ColumnHeaderProps`,
  `RowProps`, `SliderProps`, `NumberInputProps`). Typed accessors include defaults
  (`int_or`/`number_or`/`text_or`), preserve legacy tolerant clamping where the HTML
  renderer relied on it, and report invalid tokens via `diagnostics()` / `validate()`.
  `CompiledProps` is an owned, `Clone`/`PartialEq`/serde-round-trippable snapshot that is
  compiled explicitly once per render/layout pass; `Node` keeps its existing
  `description` string, constructors and JSON shape unchanged. The HTML preview renderer
  now compiles props once per component and consumes the typed views for layout, grid,
  spacing, scroll, table, text-input, slider/number/date/time/rating/heatmap/canvas/media
  option parsing while preserving byte-identical output (existing stability, interactive
  JS and role-safety tests pass unchanged). Added `crates/trel-core/tests/compiled_props.rs`
  covering defaults/clamps, invalid-token diagnostics, old Node serde/description
  compatibility, builders, and parity with `parse_description`/`ParsedProps` across all
  94 roles plus fixed-seed random descriptions.
- Windows platform integration crate `trel-platform-windows` (independent workspace
  member, not wired into the `trel` facade): tray icon lifecycle and native popup
  menus (`TrayIcon`/`TrayMenu`, `Shell_NotifyIconW`, `TrackPopupMenuEx`, callback
  decoding plus message polling), global hotkeys (`Hotkey::parse` specs such as
  `Ctrl+Shift+Space`, `HotkeyManager` on `RegisterHotKey`/`UnregisterHotKey` with
  `WM_HOTKEY` dispatch/polling), single-instance guard (named mutex with RAII
  release plus hidden-window `WM_COPYDATA` activation forwarding, plus an
  optional named-pipe transport: `NamedPipeActivationServer` /
  `send_named_pipe_activation` / `named_pipe_path` with bounded framed payloads
  and timeouts, `SingleInstance::acquire_with_pipe`,
  `forward_pipe_activation` and `forward_activation_auto` with `WM_COPYDATA`
  fallback), tray balloon notifications/flash window/taskbar progress
  (`FlashWindowEx`, `ITaskbarList3` state and progress with balanced COM
  lifecycle), best-effort WinRT toast display (`show_toast`/`toast_xml` via
  `Windows.UI.Notifications` with explicit AppUserModelID and pure XML escaping;
  no PowerShell spawning; display only, no activation wiring), OLE external file
  drop (`FileDropTarget`/`FileDropEvent` implementing `IDropTarget`, extracting
  `CF_HDROP` paths from `IDataObject`, RAII `RevokeDragDrop`/OLE init balance,
  copy effect only), file open/save dialogs (`show_open_dialog`/
  `show_save_dialog` over `IFileOpenDialog`/`IFileSaveDialog` with multiselect,
  folder picking, filters, titles, default extensions, initial folder/name,
  cancel as `Ok(None)` and structured errors), and Windows detail helpers (DPI
  awareness and window/system DPI, `DwmSetWindowAttribute` dark title bar and
  caption color, IMM32 composition/candidate positioning, `ImmNotifyIME`
  complete/cancel, composition string query, pure `WM_IME_*` message decoding,
  and `HDROP` path extraction). Also adds pure semantic tree → AccessKit mapping
  covering all 94 roles, state flags, declared actions, numeric values, live
  regions and optional bounds, plus a Windows UI Automation bridge built on
  `accesskit_windows` (`UiaBridge` handling `WM_GETOBJECT`, tree updates, focus
  and action callbacks). Non-Windows targets compile the same API with
  `ErrorKind::Unsupported` stubs; documented boundaries remain for WinRT toast
  activation/COM activator registration, default window-message single-instance
  compatibility (named pipe is opt-in), OLE drop-target scope (files only,
  copy semantics, no drag source/virtual files), real-desktop-only file-dialog
  and OLE tests, and full TSF text services/candidate UI/composition editing
  (IMM32 hooks only). Tests cover parsing/errors/mapping plus Windows hidden-window
  smoke tests for hotkeys, tray (graceful when Explorer is absent), flash, DPI,
  taskbar COM, single instance and AccessKit UIA activation, synthetic `IDataObject`
  HDROP extraction, OLE registration/revocation, and real named-pipe
  roundtrip/timeout/missing-server paths. Added `accesskit_windows`, `windows`,
  `windows-core`, and `windows-sys` workspace dependencies for this crate.
- Core semantic model extensions: `NodeState` adds opt-in transient interaction
  state fields `hovered`, `pressed`, `dragging` and `drop_target` (default `false`,
  omitted from JSON when false, and old JSON without them still deserializes).
  `Node` and every schema-backed builder expose chainable `hovered`/`pressed`/
  `dragging`/`drop_target` helpers; `StateField::ALL` now has 13 fields with
  per-role declarations (for example buttons/inputs/toggles support hovered and
  pressed, rows/list items/cards support dragging and drop_target, Upload supports
  drop_target, Scrollbar/Slider support dragging). `Action` grows from 9 to 15
  closed variants while preserving existing names, order and `Copy`/single-string
  serde/CLI encoding: `Hover`, `Resize`, `Scroll`, `Close`, `WindowEvent` and
  `ComposeText` with documented single-string argument conventions and updated
  `needs_arg`; schema action lists now cover hover, resize/close/window events,
  scroll, text composition and drag/reorder where meaningful. `trel catalog
  actions`, `trel explain input/missing-arg` and embedded component docs list all
  15 actions. `Action::Drag` keeps its single string argument for compatibility;
  the structured-host-events entry above adds `DragPayload`/`HostEvent::Drag`
  additively without changing `Action`, and the HTML preview does not emit handlers
  for unimplemented actions. Added `crates/trel-core/tests/model_extensions.rs` for
  backward compatibility, round-trips, builder helpers and schema validation.
- Configurable runtime history: `SessionConfig` (`default()` keeps the
  historical 256 tree snapshots / 10,000 log entries / 64 undo-redo frames;
  `lightweight()` uses 8 / 256 / 16) with builder methods
  `snapshot_history`/`log_capacity`/`undo_depth` and
  `without_history()`/`without_log()`/`without_undo()`. Added
  `Session::launch_with_config`, `launch_as_with_config`,
  `launch_with_principal_and_config`,
  `from_checkpoint_with_principal_and_config`, `TestApp::new_with_config` /
  `from_checkpoint_with_config` and `Session::config()` (clamped to global
  ceilings). `observe(None)` now uses a cached per-step tree delta independent
  of retained snapshots; checkpoint validation checks history against the
  checkpoint's own limits and trims it to the receiving session's bounds while
  preserving identity/taint safety. `Session::from_checkpoint`-family and
  `SessionConfig` checkpoints stay byte-compatible for default configs;
  `trel run --headless --detach --profile light` (and session binary
  `--profile light` / `--light`) selects the lightweight preset.
- Batched host signals: `Session::signal_batch(events)` / `SignalEvent` /
  `MAX_SIGNAL_BATCH = 256` and RPC `signal_batch { events }` apply 1..=256
  external events in order with one revision, one `view()`, one tree diff,
  snapshot and state hash commit, and optionally one
  `CommandRecord::SignalBatch` log entry (`{"applied": N}`). Feedback signals
  are delivered in order with a combined 64-hop batch cap; handler errors,
  invalid emitted signal names and loops roll back app state, RNG, timers,
  counters, revision, tree, snapshots, log and state hash atomically. Merged
  domain deltas follow signal-chain rules (object deltas only, arrays append,
  later values override, reserved `added`/`removed`/`changed` protected) and
  batches are non-undoable and preserve redo. Existing single-signal semantics
  are unchanged.
- Shared/incremental view contract: `App::view_shared() -> Option<Arc<SemanticTree>>`
  lets apps reuse or incrementally cache semantic trees without rebuilding via
  `view()`; `Session::tree_arc()` / `tree_at_arc()` expose cheap shared handles
  and runtime diffs skip traversal when the same `Arc` is reused. Default
  `App::view()` behavior is unchanged. Added config/batch/checkpoint/tamper and
  deterministic view-call-count scale tests (`runtime_config_tests.rs`,
  `runtime_batch_tests.rs`, extended `runtime_perf.rs` benchmarks).
- Stable-key incremental semantic tree patches: `trel-core` adds `TreePatch` /
  `NodePatch` / `NodeLocation` / `NodeFields` / `PatchError` / `PatchErrorKind`,
  addressing nodes by an explicit path plus expected stable `Node.id`. `NodePatch` supports `Insert`, `Remove`, `Replace`, `UpdateFields`,
  `UpdateState`, `SetChildren`, `Reorder` and `Move`; `SemanticTree::diff_patch`
  emits deterministic preorder patches (field/state updates, inserts/removes/
  reorders, cross-parent moves, root replacement when the root id changes),
  `SemanticTree::apply_patch` applies atomically (update-only patches validate and
  walk paths directly in `O(ops * depth)` without cloning the tree; structural
  patches validate on a working copy) and `apply_patch_to` returns a patched copy.
  Patch limits (`MAX_PATCH_OPS` / `MAX_PATCH_NODES` / `MAX_PATCH_DEPTH`) and
  structured errors reject missing/duplicate ids, out-of-range indices, cycles,
  invalid reorders, root mismatch and malformed/oversized payloads; all patch
  types are serde round-trippable. `Session::tree_patch_since(rev)` and
  `Session::last_patch()` lazily derive patches from retained snapshots (no hot
  path or checkpoint format change, same `validation/invalid` history errors as
  `observe`), and `TestApp` exposes the same helpers. `App::view_patch(&self,
  previous) -> Option<TreePatch>` is an optional `ViewPatch` contract: the runtime
  applies a returned patch to the previous committed tree and safely falls back to
  `view_shared()`/`view()` if the patch is rejected; launch and checkpoint
  validation still use the full view. Default `App::view()`/`snapshot()`/`state()`
  behavior is unchanged (still full-tree/full-state by default). Added
  `crates/trel-core/tests/tree_patch.rs` (round-trips, randomized mutations,
  malicious/atomic/limit tests, 4000-row single-row patch scale check) and
  `crates/trel-runtime/tests/runtime_patch_tests.rs` (patch queries across
  intents/signals/batches/undo/redo/checkpoints/history limits, `view_patch`
  hit/fallback/blocked-patch behavior, taint and deterministic hash invariants).
- Structured RichText Markdown: public `trel_render_html::markdown` model
  (`MarkdownDocument`, `Block`, `Inline`, list/table/alignment types) with
  `MarkdownDocument::parse` / `render_html`, `render_markdown_html` and
  `render_inline_html`. Supports ATX headings 1-6, paragraphs, nested ordered
  and unordered lists, blockquotes, fenced code blocks with optional language
  info and an interactive-preview copy button, aligned pipe tables, horizontal
  rules, emphasis, strong, strikethrough, inline code and allowlisted safe
  links. All untrusted text, code, table cells and language labels stay
  escaped-first, links are re-validated at render time, and parsing tolerates
  unclosed fences/partial inline markers for streaming chat content. Added
  preview CSS for the new blocks, parsing/rendering/XSS tests and JS harness
  coverage for the copy button.
- RichText/chat Markdown capabilities (NATIVE_RENDERER_GAP 3.4 HTML side):
  added dependency-free, escaping-first approximate syntax highlighting in new
  public `trel_render_html::highlight` (`highlight_code`, `render_highlighted_html`,
  `CodeToken`/`CodeTokenKind`) for `rust`, `json`, `js`/`ts`, `python`,
  `bash`/`shell`, `toml`, `html`/`xml`, `css` and `diff` with plain escaped
  fallback; fenced code previews emit safe `trel-tok-*` spans styled by a
  documented fixed light/dark palette (`body.trel--dark`, overridable via
  `--trel-syn-*`). Added `MarkdownStream` incremental cursor (`new`,
  `from_source`, `feed`, `document`, `pending_source`, `clear`/`reset`) that
  retains finalized blocks and re-parses only the mutable tail, returning
  block-level `MarkdownDelta { prefix, removed, inserted, suffix }`; added
  `MarkdownDocument::diff` / `patch`, `Block::stable_hash` / `block_hashes`
  and `MarkdownDocument::patch` validation. Added public `ChatBlock`
  (`ReasoningBlock`, `ToolCallBlock`, `FilePatchBlock`, `ChatStatus`,
  `Block::Chat`) parsed from chat fence extensions (`reasoning`/`thinking`,
  `tool`/`tool_call`, `patch`/`file_patch`) with optional
  `status=running|done|error`, `open` and kind-specific `title`/`name`/`id`/
  `path` attributes, rendered as escaped `<details>` folds with status badges,
  patch diff line styling and path fallback from `+++` headers. Existing
  `MarkdownDocument::parse` / `render_html` / `render_markdown_html` APIs stay
  source-compatible; added XSS/escaping/token coverage, char-by-char and
  fixed-seed random-chunk streaming parity tests, chat block tests, JS harness
  coverage for highlighted copy text and `<details>` open-state preservation,
  and updated CLI embedded docs/README/TESTING. Native GPUI consumption of
  these blocks and a Role/child-node protocol remain future work.
- Windows session transport: Unix builds keep the user-only Unix domain socket,
  while Windows (and other non-Unix builds) serve the same line-delimited JSON
  protocol on an IPv4 loopback-only TCP listener (`127.0.0.1:0`). The server
  publishes its chosen `127.0.0.1:<port>` endpoint in the `--socket` temporary
  discovery file; the CLI validates and connects only to numeric loopback
  addresses and records `socket_file` in `.trel/session.json` for cleanup.
  `trel run`, `invoke`, `act`, `observe`, `expect`, `trace`, `wait`, `undo`,
  `redo`, `signal`, `checkpoint`, `restore`, `stop` and `preview --serve` now
  work on Windows with the same per-session token auth, 1 MiB request line
  limit, 30 s idle/RPC timeouts, per-connection threads, chunked restore limits
  and preview `Host`/`Origin`/`Content-Type`/token checks; `trel stop` falls
  back to `tasklist`/`taskkill` for pid termination on Windows.
- Native GPU rendering (T0 foundation): new `trel-render-gpui` workspace crate built
  on GPUI 0.3.0 with `run` / `open_window` / `TrelView` entry points and
  `RenderOptions` (title, size, theme, light/dark scheme, action callback). The theme
  bridge maps `trel-theme` color, typography, radius, spacing, shadow and motion
  tokens into GPUI values (including multi-layer shadows, cubic-bezier easing and
  CJK font fallbacks such as `Noto Sans SC` and `Microsoft YaHei` on Windows).
  Dedicated renderers cover 32 roles (Window, Screen, Toolbar, Row, Stack, Grid,
  Wrap, Padding, Spacer, Scroll, Separator, Text, Heading, Status, Button,
  IconButton, TextInput, Textarea, Checkbox, Radio, Switch, Tag, Avatar, Progress,
  Spinner, Skeleton, Card, Badge, Icon, Image, List, ListItem) with common
  hover/pressed/focus/selected/checked/disabled/busy/invalid states; remaining roles
  use a documented generic fallback. The T0 cut kept inputs read-only, rendered
  alt-text image placeholders and text-glyph icons, and reported declared click
  actions to the host as `ActionEvent`s. Tests cover mapping logic plus GPUI
  mock-platform layout/draw and click dispatch; GPUI 0.3.0 tracks latest stable Rust
  (currently requires Rust 1.100) so this crate is excluded from the workspace MSRV job.
  Added `examples/hello.rs` and root guides `NATIVE_RENDERER_GUIDE.md`
  (usage/migration/role-matrix reference), `VERSIONING.md` (0.x compatibility,
  MSRV split and git/tag pinning policy) and `BENCHMARKS.md`.
- Native GPU rendering (T1 interactivity): `trel-render-gpui` now renders 49 roles
  natively and adds stateful interaction without mutating the semantic tree.
  `TextInput`/`Textarea` are natively editable when enabled and not read-only:
  caret/selection via mouse click, shift-click, drag, double-click word and
  triple-click line selection; arrow/Home/End/word navigation; Backspace/Delete,
  Enter/newline, `max-length`, password masking; Ctrl/Cmd+A/C/X/V clipboard and
  undo/redo; and IME composition/preedit through GPUI's `EntityInputHandler` with
  marked-range underlining, UTF-16/UTF-8 range conversion and `bounds_for_range`
  caret bounds. Draft changes are reported through `RenderOptions::on_text_change`
  (`TextChangeEvent { node_id, text, composing }`) and readable via
  `TrelView::text_value`; disabled inputs are not focusable and read-only inputs
  never accept edits. Added deterministic semantic-tree focus order, Tab/Shift-Tab
  traversal, Escape/Enter/Space handling, focus rings, modal focus traps and focus
  restoration, arrow/Home/End roving navigation for menus/lists/tabs, and native
  renderers for Dialog, Drawer, BottomSheet, ConfirmDialog, CommandPalette (filtered
  commands, Escape clears query then closes, reset on reopen), Toast stack (newest
  five plus `+N more`), Tooltip, PopupMenu, ContextMenu, Popover, HoverCard, TabList,
  Tab, TabPanel, Combobox, Form and FormField. Anchored overlays use GPUI anchored
  flip/clamp with an 8px margin, z-ordered layers, scrim click/Escape dismissal and
  click-outside dismissal; icons now render inline SVG through GPUI `svg()` with a
  neutral fallback, and `RenderOptions::allow_local_images(true)` opts into loading
  local image paths through GPUI's image cache (remote URLs/data URIs stay on the
  placeholder, failures fall back, `is_local_image_path` classifies values). Added
  GPUI mock-platform interaction tests (`tests/interaction.rs`) covering editing,
  clipboard, IME handler calls, read-only/disabled inputs, focus traversal, modal
  trap/restore/Escape/scrim, CommandPalette, PopupMenu arrows/click-outside/restore
  and TabList roving navigation. Real OS IME candidate-window placement, PNG pixel
  snapshots on Windows, native accessibility, animations, virtualization and drag
  state machines remain documented gaps.
- HTML/native contract consistency tests: new `trel-contract-tests` integration
  crate asserts that all 94 `Role`s are covered by the semantic schema, HTML
  preview `data-node` hooks and GPUI `RenderKind` dispatch/fallback partition
  (`Role::ALL`, `SUPPORTED_ROLES`, `supported_roles()`, `fallback_roles()` all
  agree), and that every `trel-theme` token resolves identically across the
  theme CSS variables emitted into HTML and the native GPUI `ResolvedTheme`
  for light/dark built-in and custom themes (colors, fonts, radii, spacing,
  shadows and motion). Like `trel-render-gpui`, this crate/tests need Rust 1.100+.
- Runnable benchmarks: new `trel-bench` binary crate using `std::time` only
  (no criterion dependency) covering session startup, GPUI mock-platform
  context/window setup and frame draw, runtime transition and streaming-style
  batch throughput, large-list tree diff/observe, and HTML render throughput.
  Usage, methodology and baseline numbers are documented in `BENCHMARKS.md`.
- Windows headless native-render CI job: `.github/workflows/ci.yml` adds
  `native-render-windows` on `windows-latest` running
  `cargo test -p trel-render-gpui --locked`, `cargo test -p trel-contract-tests
  --locked` and a `trel-bench --quick --only native` smoke without creating a
  GPU device or window; it does not claim real GPU pixel rendering or PNG
  golden screenshots (GPUI 0.3.0 lacks `PlatformHeadlessRenderer` on Windows).
- Deterministic session checkpoints: `Session::export_checkpoint` /
  `export_checkpoint_compact` / `restore_checkpoint` / `from_checkpoint` and
  file helpers `save_checkpoint` / `save_checkpoint_compact` /
  `from_checkpoint_file` / `load_checkpoint` serialize `SessionCheckpoint`
  (version 1: seed, RNG state, rev/clock, actor/principal, app snapshot,
  timers/counters, undo/redo stacks, taint, bounded log, capabilities and tree
  snapshots). Restore is atomic on validation errors (`checkpoint/invalid`,
  `checkpoint/version`, `checkpoint/io`) and continuing from a restored
  checkpoint yields the same hashes, trees and logs as the uninterrupted
  session. Protocol methods `checkpoint { history? }` / `restore { checkpoint }`
  and CLI `trel checkpoint [--out FILE] [--compact]` / `trel restore FILE` are
  available behind the existing per-session token. Large checkpoints restore
  through token-protected chunked uploads (`restore_begin { total_bytes }`,
  `restore_chunk { upload_id, data }`, `restore_commit { upload_id }`,
  `restore_abort { upload_id }`; 64 MiB total, 128 KiB per chunk, single active
  slot per session, 60 s idle expiry, cleanup on commit/failure/abort), and
  `trel restore FILE` splits files automatically (64 MiB local limit). Restore
  never adopts checkpoint identity: existing sessions keep their current
  `principal`/`actor` and merge existing taint with checkpoint and frame taint;
  `from_checkpoint`/`from_checkpoint_file` default to `Actor::agent()` with a
  capability-less `checkpoint` principal, while
  `from_checkpoint_with_principal` / `from_checkpoint_as` (and file variants)
  take explicit identity; `TestApp::from_checkpoint` keeps its admin/test
  default. Undo/redo frame snapshots, timer orders, snapshot/log contiguity,
  timestamps and effect ids/statuses are validated before commit.
- `Session::wait()` is atomic: timer handler errors, signal feedback loops and
  timer cascades over 1000 steps restore the clock, timer queue, app state,
  revisions, log and undo/redo stacks to their pre-`wait` values and return the
  original error, so a failed timer is not lost and can be retried.
- Signal chains merge every handler's domain delta (including the final
  non-signalling hop) into `OpReport.delta`: object deltas merge across hops,
  non-object deltas (such as `null` or arrays) are ignored, same-name arrays
  append in hop order, later values override other same-name keys, and
  application deltas can never overwrite tree-owned `added`/`removed`/`changed`.
- Host signals: `Effect::Signal { name, payload }` and
  `HostEvent::Signal { name, payload }`. Signal effects are logged
  (`status: "dispatched"`) and relayed within the same command chain, each hop
  with its own rev, log entry and delta; at most 64 hops (`MAX_SIGNAL_HOPS`) per
  command, otherwise `runtime/signal-loop` rolls the whole chain back
  atomically. Hosts can inject signals with `Session::signal`, RPC `signal`, or
  `trel signal <name> '<json>'`; names are validated (`input/invalid`), signal
  transitions are not undoable, and generated apps accept `HostEvent::Signal`.
- Redo history: `Session::redo` / `TestApp::redo` re-apply the last undone
  operation with a `CommandRecord::Redo` log entry (`redo/empty` when empty),
  restoring app snapshots, pending timers and taint; a new undoable operation
  clears the redo stack. Protocol `redo`, CLI `trel redo`, `undo_depth` /
  `redo_depth` accessors, plus generated and example-app redo/signal tests.
- Full builder coverage for all 94 roles: dedicated `*Builder` types for every
  `Role` plus generic `Role::builder(id, label) -> ComponentBuilder` (schema-aware
  flags/props/free text/value/state helpers), all implementing `Into<Node>` with
  `build()`/`try_build()`; strongly typed methods added for sliders, number/time/
  search/date/calendar inputs, chips, lists, scroll, cards, icons, images, tags,
  tooltips, progress/spinner/skeleton/avatar/banner, drawers/menus, pagination,
  rating, OTP/color/tag/masked inputs, multi-select, code viewer and rich text.
- Schema-driven strict rendering: `RenderOptions.strict_props` (default `false`,
  tolerant rendering unchanged), `render_document_checked` returning
  `Result<String, Vec<PropIssue>>`, and `render_prop_diagnostics_html` emitting
  structured `data-code`/`data-role`/`data-node-id` diagnostics. The renderer now
  routes every declared description flag/prop through `ParsedProps` (Button,
  Scrollbar, Tag, Spinner, Skeleton, Avatar, Banner, Card, Drawer, ListItem,
  Stack/Positioned, CodeViewer, Table headers, input affixes and dates); all role
  schemas accept the generic `enabled` state, and value kinds validate integer,
  number, percentage, date, time, color and CSV numeric formats.
- Semantic numeric `value` range validation for component schemas: `validate_props`,
  `validate_node_props`, `validate_tree_props` and strict rendering now report
  `props/out-of-range` with expected bounds for Progress (`0..=100`), Scrollbar
  (`0..=1`), Pagination (`1..=pages`), Grid (`1..=12`), Padding (`0..=256`),
  Scroll (`32..=4096`), Rating (`0..=max`), Slider and NumberInput (`min..=max`)
  and Carousel (`0..=slides`), while `parse_props` remains description-only.
- Serializable component schemas (`ComponentSchema`, `DescriptionSchema`,
  `FlagSpec`, `PropSpec`, `ValueSpec`, `ValueKind`, `ValueConstraint`) and CLI
  catalog queries: `trel catalog schemas` (all 94), `trel catalog schema:<role>`
  (also `component:`/`role:` prefixes) and direct non-topic role names, with
  embedded `trel docs query` coverage.
- `SemanticTree::validate_props`, `TestApp::validate_props` /
  `assert_valid_props`, debug-build schema assertions in `TestApp::tree_json`,
  and gallery/tasks tests proving every generated preview tree passes
  `validate_tree_props`.
- Interactive preview widgets and accessibility: the embedded client script now drives
  Upload file picker/drop (submits `drag`/`click` with the selected-file summary through
  the existing action protocol and exposes `data-trel-upload`/`data-trel-upload-input`
  hooks only when the action is declared), TagInput (Enter/comma add, Backspace and
  click-to-remove via `set-text`), MaskedInput placeholder formatting (`data-mask`),
  OtpInput digit/paste/Backspace/arrow cell movement, TreeView arrow expand/collapse and
  roving focus, ContextMenu right-click/`ContextMenu`/Shift+F10 positioning, Popover and
  HoverCard hover/focus toggles, CommandPalette local filtering with combobox
  `aria-activedescendant`/ArrowUp/Down/Enter selection, and roving tabindex for
  tabs/segmented/radio/menu groups plus MultiSelect keyboard open/toggle. Modals now lock
  page scroll, keep background `inert`/`aria-hidden` consistent across morphs, and native
  `<details>`/`<dialog>`/popover open state survives updates; toasts expose
  `aria-live="polite"` and repeated client errors reuse one live region without duplicate
  announcements. Queued value commits coalesce per node/action and send the latest
  argument, pending controls keep `value`/`committed`/`seq` ownership so stale responses
  cannot roll back newer text/range edits while the latest response accepts server
  normalizations, Upload child controls dispatch through normal activation instead of
  opening the picker, queued edits coalesce by moving the latest same-key item to the
  queue tail so send order follows edit order, CommandPalette's local filter query is no
  longer stored in global pending state across close/reopen, Rating roving tabindex keeps
  the current value star (fractional values such as 2.5 tab the last active star), and
  CommandPalette Escape clears/refilters its query (while Esc in Dialog/Drawer/Confirm
  still clicks a close/cancel control). Disabled and undeclared-action controls no longer
  open pickers, send requests or mutate local preview DOM: Upload/TagInput omit
  interactive hooks when disabled or missing the action, TagInput removal validates the
  container state/action before mutating, and renderer/JS only expose `data-trel-action`
  hooks (including Row, ListItem, Table cells/rows, chips, toasts, rating/date/carousel
  controls) for enabled nodes that declare the action. Unchanged subtrees skip morph work, and explicit
  `data-trel-key` keys are honored. `Content-Type` validation for `POST /action` now requires the exact
  `application/json` media type (parameters allowed) and its pure validation helpers are
  covered by cross-platform unit tests.
- Runtime principal enforcement: `Session::launch_with_principal` /
  `set_principal` configure the caller principal (existing `launch`/`launch_as`
  keep the admin default), `run_transition` passes the real principal to `Ctx`,
  and `invoke` rejects missing grants with structured `forbidden` errors.
  `IntentSpec` gained an optional serde-compatible `capability` override
  (defaulting to the intent name), configurable via `app.toml` `capability` and
  emitted in generated capabilities/code.
- Real `confirm = "when_tainted"` semantics: `Session::mark_tainted`,
  `clear_taint`, `is_tainted`, `taint_sources`, `invoke_with_trust`, and
  `user_content` / `agent_output` semantic-node origins taint a session;
  unconfirmed tainted calls fail with `confirm/required` details
  (`confirm: "when_tainted"`, `taint_sources`), explicit taint is restored by
  undo, and `never`/`always` policies are unchanged.
- Scale/performance tests for the runtime (`runtime_perf.rs`, including an
  ignored benchmark-style test) and runtime hot-path optimizations: shared
  `Arc` semantic-tree snapshots (no tree clones per transition or undo),
  direct field-by-field node diffing without per-node JSON signatures, and
  allocation-free streaming state hashing/token estimation while preserving
  exact hashes and diff output.
- Test matrix and quality gates: full 94-role HTML safety/escaping/accessibility
  matrix (malicious text/ids, URL allowlist fallbacks for media/link roles,
  duplicate ids/labels, gallery rendering), schema/builder/render consistency
  checks, deterministic fixed-seed fuzz suites for spec/theme/query/schema/UUID/
  Date parsing, runtime state-machine invariant tests (rev/log/snapshot bounds,
  deterministic hashes and replay, undo/timer/taint restoration, permission
  combinations), cross-platform CLI e2e (`new`/`gen`/`check --no-cargo`/
  `explain`/`catalog`/`docs`, drift codes and CRLF normalization), all-platform
  preview security pure-function tests, a stable semantic structure digest
  for key HTML preview components, and a zero-dependency Node behavioral
  harness for the embedded client script (`crates/trel-render-html/tests/js_harness.js`
  invoked by `tests/interactive_js.rs` when `node` is available and skipped
  with a message otherwise). Added `TESTING.md` (Chinese contributor
  guide), `cargo test --workspace --locked --all-targets` and a
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` gate to
  `scripts/check.sh` and CI.
- Workspace-wide CI: formatting, clippy, tests on Linux/macOS/Windows, MSRV
  check (Rust 1.85), rustdoc warnings-as-errors, example-app gate and `trel new`
  scaffold end-to-end check.
- crates.io metadata (descriptions, keywords, categories, repository) and
  versioned workspace dependencies.
- Per-process authentication token, same-origin `Host`/`Origin` checks,
  `Content-Type` enforcement, 256 KiB body limit and clickjacking headers for
  the interactive preview server (`trel preview --serve`).
- Bounded session history: the most recent 256 semantic-tree snapshots and
  10,000 log entries are retained to keep long-running sessions bounded.
- Bounded session protocol reads: 1 MiB line limit and 30 second idle timeout.
- Theme model (`trel-theme`): parse design tokens from the TOML files declared by
  `app.theme` (`[color]`, `[font]`, `[radius]`, `[space]`, `[shadow]`, `[motion]`),
  with standalone themes requiring every token and `extends = "light"` partial
  overrides. Unknown sections/keys, wrong value types, invalid colors/ranges,
  unsafe CSS values and missing tokens are reported as structured diagnostics.
  `Theme::light()`/`Theme::dark()`, `css_variables()` and `css_variables_dark()`
  keep the existing built-in API.
- Custom themes in projects: `app.theme` now accepts any project-relative `.toml`
  path (no absolute paths, drive prefixes, backslashes or `.`/`..` components;
  canonical targets must remain inside the project root). `trel_spec::load`
  resolves, reads and validates the referenced theme file and reports failures as
  `TREL-SPEC-0013` at `/app/theme`. `examples/tasks/design/tokens.toml` and the
  `trel new` scaffold now contain the full token schema aligned with Geist Light.
- Renderer theme hooks: `RenderOptions.theme_tokens` accepts a parsed `Theme` for
  `:root` output (dark tokens still apply on `body.trel--dark`), `extra_css`
  appends caller styles with `</` neutralized, and `external_fonts` optionally
  restores remote Google Fonts links. Remote font links are off by default so
  rendered previews are fully self-contained.
- CLI `trel preview --theme-file <path>` overrides `app.theme` for both static and
  `--serve` previews (same project-relative `.toml` rules as `app.theme`:
  relative to the project directory, no absolute paths/backslashes/`..`);
  `--theme` validates `light`/`dark`/`auto`, where `dark` activates the selected
  theme's dark tokens and `auto` emits both sets behind
  `@media (prefers-color-scheme: dark)` with `<meta name="color-scheme" content="light dark">`.
- Per-theme dark tokens and safe theme extension points (`trel-theme`):
  `[dark.color]`/`[dark.font]`/`[dark.radius]`/`[dark.space]`/`[dark.shadow]`/
  `[dark.motion]`/`[dark.effect]` override the built-in Geist Dark token set for that
  theme (omitted dark tokens inherit built-in dark values; existing theme files keep
  working); `Theme::get`/`Theme::get_dark` expose light/dark token queries, and the
  renderer's `body.trel--dark` block now uses the custom theme's dark tokens.
  `[css] name = "value"` declares safe custom properties emitted as `--trel-<name>`
  on `:root`, `[dark.css]` overrides them in dark mode, and `[component.<key>]`
  (`[dark.component.<key>]`) emits validated component-level overrides for a fixed
  selector/property whitelist (`trel catalog theme` documents keys). Unsafe values
  (`url()`, comments, markup, `;`, braces, backslashes) are rejected with structured
  diagnostics and generated theme CSS is sanitized before embedding.
- Theme completeness in `trel-render-html`: all built-in CSS colors, shadows,
  scrims, focus rings, accent highlights and gap spacing now resolve through theme
  variables; optional semantic tokens (`color.accent_ink`, `color.video`, extra
  `[shadow]` tokens and `[effect]` values) fall back to built-in defaults so older
  theme files stay valid. `trel catalog theme` and `trel docs query theme` expose
  the schema, `trel explain TREL-SPEC-0013` documents validation, and the scaffold
  plus `examples/tasks/design/tokens.toml` include commented `[dark.color]` examples.
- Spec diagnostics for unsupported values: `TREL-SPEC-0013` (invalid/unreadable
  `app.theme` path or theme file) and `TREL-SPEC-0014` (non-`memory` `app.store`).
- `route` is now exported in the generated `capabilities.json` manifest.
- `CHANGELOG.md`.
- Component prop schema layer in `trel-core`: `props::schema(role)` / `Role::schema()`
  describes all 94 roles (description token grammar and constraints, `value` meaning,
  usable `NodeState` fields, `Action` list, ARIA mapping); `ParsedProps`,
  `Node::validate_props`, `Role::validate_description`, `validate_tree_props` and
  structured `PropDiagnostic` codes (`props/unknown-token`, `props/unknown-prop`,
  `props/invalid-value`, `props/out-of-range`, `props/missing-field`,
  `props/unsupported-state`, `props/unsupported-action`).
- Schema-aware typed component builders in `trel-core::builders`, re-exported via
  `trel::components` and `trel::prelude`: `ButtonBuilder`, `IconButtonBuilder`,
  `TextInputBuilder`, `TextareaBuilder`, `CheckboxBuilder`, `RadioBuilder`,
  `SwitchBuilder`, `ComboboxBuilder`, `TableBuilder`, `ColumnHeaderBuilder`,
  `RowBuilder`, `CellBuilder`, `DialogBuilder`, `ToastBuilder`, `BadgeBuilder`,
  `StackBuilder`, `PositionedBuilder`, `GridBuilder`, `WrapBuilder`, `PaddingBuilder`
  (each implements `Into<Node>` and exposes `build()` / `try_build()`).
- `trel-render-html` split into focused modules (`components/{controls,inputs,overlays,table,layout,display,media,navigation,mod}.rs`,
  `util`, `icons`, `markdown`, `css`, `js`, `tests`) and migrated description-token
  parsing to `ParsedProps` from `trel-core` with byte-identical rendered output.
- Batch 1 components (10 roles): `stack`, `positioned`, `grid`, `wrap`, `padding`,
  `spacer`, `scroll`, `icon`, `image` (safe protocol allowlist), `badge`, plus
  vertical `separator` and an expanded built-in icon set.
- Batch 2a components (10 roles): `slider`, `number_input`, `search`,
  `multi_select`, `segmented_button`, `date_picker`, `time_picker`,
  `popup_menu`, `bottom_sheet`, `loading_overlay`; interactive preview now
  handles `data-trel-action` attributes and range/number/time `set-value`
  changes.
- New preview: `examples/tasks/previews/tasks-sheet.html` (bottom sheet).
- Batch 2b: `confirm_dialog` overlay role; `confirm = "always"` runtime
  enforcement on `invoke` (`confirm/required`, opt in with `trel invoke --confirm`,
  RPC `confirmed: true`, `TestApp::invoke_confirmed`); stacked toasts with action
  children; TextInput option tokens (`password`, `clear`, `mono`, `counter`,
  `maxlength`, `prefix`, `suffix`); Arrow/Home/End keyboard focus movement for
  PopupMenu, SegmentedButton and Tabs in the interactive preview.
- New preview: `examples/tasks/previews/tasks-confirm.html` (confirm dialog).
- Batch 3 (37 new roles, 94 total): `form`, `form_field`, `pagination`,
  `expansion_tile`, `breadcrumb`, `tree_view`, `stepper`, `chip`, `upload`,
  `color_picker`, `rating`, `tag_input`, `masked_input`, `otp_input`, `timeline`,
  `carousel`, `calendar`, `statistic`, `chart`, `heatmap`, `code_viewer`,
  `rich_text`, `tab_panel`, `popover`, `hover_card`, `command_palette`,
  `context_menu`, `refresh_indicator`, `app_bar`, `navigation_bar`,
  `navigation_rail`, `navigation_drawer`, `scaffold`, `map`, `web_view`, `video`,
  `canvas`.
- Table enhancements: `sticky`/`virtual`/`dense`/`striped`, pagination slicing
  (`page`/`page-size`), column width/pin/hidden tokens, tree rows (`depth`),
  expanded row details.
- Interactive enhancements: modal focus trap/Esc close, Command palette
  `Ctrl/Cmd+K`, save `Ctrl/Cmd+S`, search result keyboard navigation.
- Preview options: `--theme dark` (dark token set), `--rtl`, `--lang`, and
  `--theme-file` for custom themes.
- `Node::expanded(bool)` builder; dark theme tokens in `trel-theme`.

### Robustness (security & lifecycle)
- Session server handles each client connection on its own worker thread and
  serializes requests through the session thread, so a slow or idle client
  cannot block other clients.
- `trel run` now runs `cargo build --bin <session>` and spawns the executable
  directly instead of `cargo run`, records the real session pid, and cleans up
  stale descriptors/socket (or Windows endpoint discovery) files left by crashed
  sessions.
- `trel stop` removes stale descriptor/socket (or endpoint discovery) files and
  falls back to `kill -TERM`/`kill -KILL` (Unix) or `taskkill` (Windows) for the
  recorded pid when RPC shutdown is unreachable.
- Session RPC client applies 30 second read/write timeouts; the interactive
  preview server applies 10 second read/write timeouts.

### Changed
- Interactive preview client now applies action responses with an incremental
  DOM morph instead of replacing `document.body.innerHTML`, preserving focus,
  caret/selection, scroll offsets, uncommitted input values and active inline
  edits; modal surfaces (`aria-modal` dialogs/alertdialogs and the command
  palette) now mark background regions `inert`/`aria-hidden`, trap `Tab`, handle
  `Esc` and restore focus to the opener; added DatePicker grid, Rating and
  Carousel keyboard navigation plus generic `Enter`/`Space` activation for
  non-native controls and previously unhandled buttons (sort headers, tabs,
  breadcrumbs, chips, nav items); failed/non-JSON/timed-out requests now show a
  structured error bar without discarding page state, with ordered request
  sequencing.
- Protocol response envelopes for preview errors and `/action` results are
  built by shared helpers with cross-platform unit tests.
- `trel new` now pins the `trel` dependency to the CLI's release version by
  default (`trel = "0.1.0"`); use `--trel-path` for local development.
- Declared MSRV raised from 1.80 to 1.85 to match the locked dependency tree.
- CLI and session commands build and run on Windows through the loopback TCP
  session transport; Unix behavior remains on Unix domain sockets.

### Fixed
- Signal-chain domain delta merging now skips non-object deltas (including
  `null` and arrays) instead of letting an earlier non-object delta swallow
  later object deltas such as `rows_added`; the merged object is `None` when
  no hop supplies an object delta.
- Generated pattern tests now follow each create/delete intent's `undoable`
  flag: non-undoable intents verify the effect and absence of an undo frame
  without calling `undo()`/`redo()`, so valid specs with `undoable = false` or
  omitted `undoable` generate passing tests. Existing example output for
  undoable intents is unchanged.
- `trel explain` now covers `runtime/timer-loop`, `protocol/invalid-response`
  and the other runtime/protocol/checkpoint error codes, and the
  `checkpoint/invalid` wording now states that identity is preserved while
  checkpoint and restored-frame taint are merged (union, deduplicated) into the
  receiving session's existing taint so restore or later undo/redo cannot clear
  it.
- Checkpoint restore hardening: forged-checkpoint privilege escalation is
  blocked by preserving receiving-session `principal`/`actor` and ignoring
  checkpoint-declared identity, taint can no longer be cleared by restore or
  restored undo/redo frames (taint sets are merged), and malformed log entries,
  timer orders, effect ids/statuses, snapshot history or unrestorable undo/redo
  frame snapshots are rejected atomically. The previous README claim that
  `--compact` avoids the 1 MiB protocol line limit was corrected: compact only
  omits older tree snapshots while large restores now use chunked uploads.
- Theme CSS validation now rejects resource-loading functions (`image-set()`,
  `-webkit-image-set()`, `cross-fade()`, `image()`, `src()`, `url()`,
  `expression()`), `@import` and remote/protocol-relative URLs (`://`, `//`) in
  any case or whitespace variant across tokens, `[css]`/`[dark.css]` and
  `[component.*]`/`[dark.component.*]`, preventing previews from fetching remote
  resources.
- Theme extension values now require balanced quotes and `()`/`[]` delimiters, so
  a value such as an unterminated string cannot swallow following declarations in
  generated CSS; `[css]`/`[dark.css]`/`[component.*]`/`[dark.component.*]`/
  `[dark.*]` fuzzing validates every emitted CSS API for injection and delimiter
  safety.
- Renderer built-in stylesheet gaps, paddings and margins now resolve through
  the `--space-*` theme scale instead of hardcoded pixels; optional `space.xxs`
  (2px), `space.2xl` (32px) and `space.3xl` (48px) steps were added with built-in
  defaults so existing standalone themes stay valid and dark overrides inherit.
- `MultiSelectBuilder::on_select()` now adds `Action::Click` (matching the
  collapsed trigger and schema) so built collapsed multi-selects render an
  interactive `data-trel-action="click"` trigger.
- `trel preview --theme-file` now enforces the same project-relative `.toml`
  path restrictions as `app.theme` (no absolute paths, drive/scheme prefixes,
  backslashes, `.`/`..` components, non-`.toml` names or symlink escapes);
  `trel catalog theme`, README, CHANGELOG and `trel explain TREL-SPEC-0013`
  document the shared rule.
- HTML preview now emits escaped `data-node` attributes on all rendered
  component nodes (including rows, headings, text, status, spacer, separator,
  toolbar, tables and non-sortable table headers), and escapes drawer/dialog
  eyebrow ids.
- License metadata now consistently points to MIT (README, Cargo metadata,
  LICENSE).
- Windows: drift checks, semantic snapshots and spec tests now normalize
  CRLF/LF line endings; generated code is clippy-clean (derive `Default` on
  enums, `.unwrap_or_default()`, no `format!` around literals).
