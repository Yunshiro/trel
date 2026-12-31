# Deterministic software snapshots (`trel-render-gpui`)

These PNG files and `manifest.txt` are golden fixtures for the **software
fallback snapshot pipeline** implemented in
`crates/trel-render-gpui/src/snapshot.rs`.

## Important boundary

They are **not** GPUI/GPU frame captures and **not** screenshots of a real
window. GPUI 0.3.0 on Windows has no `PlatformHeadlessRenderer` (and the mock
`TestPlatform` in `TestAppContext` is created without a headless renderer), so
the Windows headless CI job cannot read back GPU-rendered pixels. Instead,
`render_paint_list` walks a semantic tree with the resolved Trel theme tokens
and produces an integer-coordinate paint list, which the in-crate rasterizer
renders and encodes as PNG with an in-crate deflate/PNG/SHA-256
implementation. No image or compression dependency is added. On Linux (wgpu)
and macOS (Metal), real GPUI headless GPU captures live separately under
`tests/gpu_snapshots/` and the `gpu-snapshot` feature (`src/gpu_snapshot.rs`);
they do not use this software rasterizer.

The pipeline covers a representative subset of roles (layout containers,
text/heading, button, inputs, checkbox/radio/switch, tag/badge, avatar,
progress/spinner, separator, slider, pagination, tabs, lists, cards, banners,
overlays and a generic fallback). Text is deliberately font-independent: ASCII
uses a built-in 5x7 dot-matrix font (lowercase maps to uppercase) and
non-ASCII/CJK scalars use deterministic 7x7 block patterns with fixed integer
metrics. It does not perform GPUI text shaping, fallback-font selection,
platform font metrics, anti-aliased glyph rasterization, UAX #29 line
breaking, shadows, gradients, SVG paths, virtual scrolling or animations.

Use the GPUI mock-platform tests (`tests/mock_render.rs`,
`tests/interaction.rs`, `tests/advanced.rs`, `tests/interaction_driver.rs`) for
real element-tree/layout/interaction verification, and use these goldens for
byte-stable visual regression of the software fallback renderer and theme
token wiring.

## Fixtures

- `dashboard_light.png` (320x340) — mixed dashboard tree with the light theme.
- `dashboard_dark.png` (320x340) — same tree with `ColorScheme::Dark`.
- `dashboard_custom_theme.png` (320x340) — same tree with a custom
  `extends = "light"` theme overriding canvas/subtle/ink/button/accent tokens.
- `form_states_light.png` (300x460) — form fields, focused/invalid/disabled
  states, switch/checkbox/radio/buttons and banner.
- `chinese_text_light.png` (300x180) — Chinese heading/text/input/buttons/tag
  plus mixed ASCII/CJK text blocks.
- `app_shell_light.png` (360x240) — full-window `Window -> Scaffold -> Row`
  shell with a 220px sidebar and a main area containing a heading, card,
  button and input.

## Regenerate and verify

```sh
# Verify committed PNG bytes, manifest lines and SHA-256 hashes:
cargo test -p trel-render-gpui --test snapshots --locked
cargo run -p trel-render-gpui --example snapshots --locked

# Regenerate after an intentional snapshot/theme change:
UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked
cargo run -p trel-render-gpui --example snapshots --locked -- --update
```

PowerShell: `$env:UPDATE_SNAPSHOTS = "1"; cargo test -p trel-render-gpui --test snapshots --locked`.

The test compares PNG bytes exactly and checks `manifest.txt` (line endings are
normalized to LF). `UPDATE_SNAPSHOTS` is only honored when set to `1`; CI runs
without it and therefore fails on any drift.
