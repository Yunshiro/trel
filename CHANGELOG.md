# Changelog

All notable changes to Trel are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/) where applicable (0.x APIs are not
stable yet).

## [Unreleased] — 0.1.0

### Added

- `trel-core`: semantic tree (`Node` / `Role` / `NodeState`), 94 component roles,
  typed component builders, props schema and styles.
- `trel-theme`: Trel Zinc default theme, Geist Light/dark compatibility
  tokens, custom TOML themes, dark overrides, CSS variables and component-level
  overrides.
- `trel-runtime` / `trel-test` / `trel-macros`: deterministic sessions, virtual
  clock, intents, semantic actions, undo/redo, checkpoints, observation diffs,
  `TestApp` and `#[trel::test]`.
- `trel-spec` / `trel-codegen` / `trel-cli`: `app.toml` validation, readable
  Rust/test generation for a `table` screen plus optional `form` dialog, and
  the `trel` CLI (`new/gen/check/test/bless/run/.../preview`).
- `trel-render-html`: self-contained HTML/CSS preview renderer with interactive
  preview-server support.
- `trel-render-wgpu`: self-hosted native renderer using wgpu, Taffy,
  cosmic-text, winit and AccessKit, including 94-role parity coverage,
  interactive gallery and real GPU offscreen PNG goldens.
- `trel-proto`: local JSON session protocol over Unix domain sockets / Windows
  loopback TCP.
- `trel-store` / `trel-store-sqlite`: storage abstraction and bundled SQLite
  backend.
- `trel-platform-macos` / `trel-platform-windows` / `trel-platform-linux`:
  platform integration primitives (tray, hotkeys, single instance,
  notifications, window styles, IME/OLE helpers, keychain/secret storage, UIA).
- Agent Skill at `skills/trel/SKILL.md`.
- Added the native wgpu dashboard example (`examples/dashboard`, `dashboard-app`) with
  sidebar navigation, KPI cards, charts, project search/filter and settings pages.
- Added the native ERP Lite example (`examples/erp`, `erp-app`): `App` + `Session`
  runtime with purchasing approvals/receiving, inventory adjustment/restock,
  invoices, suppliers, audit trail, settings, intents and undo/checkpoint tests.
- Native agent control, virtual cursor choreography and deterministic recording:
  - `trel-proto`: reusable `ProtocolContext` extension dispatch plus `LineServer`
    local transport (Unix socket / Windows loopback TCP, token auth, bounds/timeouts).
  - `trel-render-wgpu`: `NativeController`/`ControlHost` window hook, `locate`
    bounds queries, `VirtualCursor`/`Choreographer` (`ui_move`, `ui_click`,
    `ui_type`, `ui_scroll`, `ui_theme`), deterministic offscreen `DemoScript`
    playback and `FrameRecorder` (ffmpeg MP4 with PNG sequence fallback).
  - `erp-app` / `dashboard-app`: `--control` local control server, `--demo-play`
    recording mode, and reproducible demo scripts.
  - `trel-cli`: `locate` and `demo play <script.json>` commands.
- Project documentation: `README.md`, `README.zh.md`, `docs/guide/usage.md`, `CONTRIBUTING.md`,
  `SECURITY.md` and this changelog.

### Changed

- Replaced the legacy experimental GPUI renderer with `trel-render-wgpu`.

### Removed

- `trel-render-gpui`, GPUI dependencies, GPU snapshot examples/tests and
  GPUI-specific CI jobs.
- Legacy example showcase output and stale preview images.
