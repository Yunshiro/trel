# trel-render-gpui

Native-window renderer for Trel semantic trees, built on [GPUI](https://gpui.rs) 0.3.0.

This is the T0 foundation: a typed theme bridge plus native renderers for the core
role set. It is an experimental workspace member and does not change the default
HTML preview path or the `trel` facade crate.

## Usage

```rust
use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::{run, ActionEvent, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo").child(
        Node::new("screen", Role::Screen, "Demo")
            .child(Node::new("title", Role::Heading, "Hello from GPUI"))
            .child(Node::new("body", Role::Text, "Native Trel rendering")),
    ),
);

let options = RenderOptions::default()
    .title("Trel Demo")
    .size(960.0, 640.0)
    .on_action(|event: ActionEvent| println!("{} {}", event.node_id, event.action));
run(tree, options);
```

Inside an existing GPUI application use `open_window(cx, tree, options)` (returns a
`Task<gpui::Result<WindowHandle<TrelView>>>`) or host `TrelView` yourself.

- `RenderOptions::theme(trel_theme::Theme)` accepts any parsed Trel theme, including
  `extends = "light"` overrides and `[dark.*]` tokens.
- `RenderOptions::color_scheme(ColorScheme::Dark)` selects the dark token set.
- `RenderOptions::on_action` receives `ActionEvent { node_id, role, action }` for
  declared, enabled actions triggered by clicks. The renderer never mutates the
  semantic tree; update it with `TrelView::set_tree` and `cx.notify()`.

## Theme bridge

`trel_theme::Theme` tokens are parsed into backend-neutral values
(`theme::ResolvedTheme`) and converted to GPUI types on demand:

| Token group | Mapped fields |
|---|---|
| Colors | background/ink/border/button/accent/effect tokens; hex, `rgb()`/`rgba()`, `hsl()`/`hsla()` |
| Typography | `--font-display`, `--font-body`, `--font-mono` + fixed type scale |
| Radii | `--radius-sm/md/lg` |
| Spacing | `--space-xxs` … `--space-3xl` |
| Shadows | `--shadow-*`, `--focus-halo` (multi-layer CSS box shadows) |
| Motion | `--motion-duration-*`, spring stiffness/damping, `--ease` cubic-bezier |

Every font stack appends CJK fallbacks: `Noto Sans SC`, `Noto Sans CJK SC`, plus
`Microsoft YaHei` on Windows and `PingFang SC` on macOS. Unparsable custom token
values fall back to the built-in default and are recorded in `ResolvedTheme::warnings`.

## Role support matrix

32 roles have dedicated native renderers (`SUPPORTED_ROLES` / `RenderKind::for_role`):

| Area | Roles |
|---|---|
| Page skeleton & layout | `Window`, `Screen`, `Toolbar`, `Row`, `Stack`, `Grid`, `Wrap`, `Padding`, `Spacer`, `Scroll`, `Separator` |
| Text & status | `Text`, `Heading`, `Status` |
| Actions & inputs (read-only) | `Button`, `IconButton`, `TextInput`, `Textarea`, `Checkbox`, `Radio`, `Switch` |
| Display & media (placeholder) | `Tag`, `Avatar`, `Progress`, `Spinner`, `Skeleton`, `Card`, `Badge`, `Icon`, `Image` |
| Lists | `List`, `ListItem` |

All other roles map to `RenderKind::Fallback` and render a generic dashed container
that keeps the role name, label/value text and children. Use `is_supported(role)`,
`supported_roles()` and `fallback_roles()` to inspect coverage.

### Known limits (T0)

- Inputs are display-only: no native text editing, cursor/selection, IME, or local
  checkbox/radio/switch toggling. Clicks report `ActionEvent`s to the host.
- `Image` never loads URLs or files; it renders a deterministic alt-text placeholder.
  `Icon` / `IconButton` use monochrome text glyphs instead of bundled SVG assets.
- `Progress` is linear only; `circular` and indeterminate states are static placeholders.
  Spinner/animation loops are not wired yet.
- `[css]` custom variables and `[component.<key>]` overrides are HTML-only; only the
  typed theme tokens are mapped natively.
- Semantic roles/states are not yet projected to GPUI/AccessKit accessibility nodes,
  and tooltip children of `IconButton` are not displayed.
- GPUI 0.3.0 does not provide `PlatformHeadlessRenderer` on Windows, so there is no
  PNG pixel-snapshot test here. Tests cover mapping logic plus GPUI mock-platform
  layout/draw (`gpui::TestAppContext`) and click-to-`ActionEvent` dispatch.
- GPUI 0.3.0 tracks the latest stable Rust; its dependency graph currently requires
  Rust 1.89, newer than the workspace's 1.85 MSRV, so this crate is excluded from the
  workspace MSRV job.
