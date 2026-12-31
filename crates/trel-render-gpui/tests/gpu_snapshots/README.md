# Real GPUI headless GPU snapshots (`trel-render-gpui`)

This directory holds golden PNGs and `manifest.txt` for the **real GPUI
headless GPU snapshot pipeline** implemented in
`crates/trel-render-gpui/src/gpu_snapshot.rs` (feature `gpu-snapshot`).

## What is captured

Unlike `tests/snapshots/` (a separate CPU paint-list software fallback), these
snapshots run the real `TrelView` element tree in GPUI's `HeadlessAppContext`,
draw a frame, and call `Window::render_to_image()` through
`gpui_platform::current_headless_renderer()`:

- **Linux**: `WgpuHeadlessRenderer` (Vulkan/GL; CI installs Mesa lavapipe) with
  real `CosmicTextSystem` shaping/font fallback.
- **macOS**: `MetalHeadlessRenderer` with the platform text system. Capture
  requires the main thread; the `gpu_snapshots` example and the
  `harness = false` integration test both run from `main`.
- **Windows**: GPUI 0.3.0 exposes no `PlatformHeadlessRenderer` there
  (`current_headless_renderer()` returns `None`), so the module returns an
  explicit error instead of generating fake GPU output. Windows CI continues
  to run the CPU software fallback in `tests/snapshots/` via
  `native-render-windows`.

The fixtures are the same six representative semantic trees used by the
software fallback (`dashboard_light`, `dashboard_dark`,
`dashboard_custom_theme`, `form_states_light`, `chinese_text_light`,
`app_shell_light`), captured
at a pinned `1.0` device scale factor so one logical pixel maps to one image
pixel. They include real GPUI text shaping, shadows, rounded corners and theme
token colors that the software fallback does not model.

## Status of committed goldens

The initial implementation of this directory was prepared on Windows, where
no GPU headless renderer exists, so no Linux/macOS capture could be produced
locally. No PNG or `manifest.txt` is fabricated here. On the first run of the
`native-render-linux-gpu` GitHub Actions job (Ubuntu + Mesa lavapipe +
DejaVu/Noto CJK fonts), `tests/gpu_snapshots.rs -- --update` renders every
fixture twice, refuses to write if the two passes differ, writes the real PNGs
and `manifest.txt`, verifies them, and the job uploads this directory as the
`trel-gpu-snapshots-linux` artifact for review and commit. Once `manifest.txt`
is committed, later CI runs verify committed bytes/hashes instead of
regenerating.

Because these are real GPU readbacks, golden bytes are only portable to the
same renderer/font/driver stack (intended: the pinned Linux CI environment and
fixtures); they are not a cross-GPU-driver or cross-OS pixel contract.

## Regenerate and verify (Linux/macOS)

```sh
# Verify committed goldens (real GPU render; fails if manifest/PNGs are missing or differ):
cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked
cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked

# Generate/update after reviewing an intentional renderer/font/theme change:
UPDATE_GPU_SNAPSHOTS=1 cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked
cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked -- --update
```

The test/example also assert visual invariants (dimensions, non-flat light
frame, light vs dark vs custom theme differences, cross-run determinism) even
when no goldens are committed yet, and never fall back to the software
rasterizer.
