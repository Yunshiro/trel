# trel-render-gpui

Native-window renderer for Trel semantic trees, built on [GPUI](https://gpui.rs) 0.3.0.

The crate started as the T0 foundation (typed theme bridge + core role renderers) and
now includes the T1 interactivity layer: native text editing with IME composition,
focus traversal/traps/restoration, keyboard navigation, and dedicated renderers for
overlays, menus, toasts, tabs and form containers. It is an experimental workspace
member and does not change the default HTML preview path or the `trel` facade crate.

## Usage

```rust
use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::{run, ActionEvent, RenderOptions, TextChangeEvent};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo").child(
        Node::new("screen", Role::Screen, "Demo")
            .child(Node::new("title", Role::Heading, "Hello from GPUI"))
            .child(
                Node::new("name", Role::TextInput, "Project name")
                    .value("trel-demo")
                    .action(trel_core::Action::SetText),
            ),
    ),
);

let options = RenderOptions::default()
    .title("Trel Demo")
    .size(960.0, 640.0)
    .on_action(|event: ActionEvent| println!("{} {}", event.node_id, event.action))
    .on_text_change(|event: TextChangeEvent| {
        println!("{} -> {} (composing={})", event.node_id, event.text, event.composing);
    });
run(tree, options);
```

Inside an existing GPUI application use `open_window(cx, tree, options)` (returns a
`Task<gpui::Result<WindowHandle<TrelView>>>`) or host `TrelView` yourself.

- `RenderOptions::theme(trel_theme::Theme)` accepts any parsed Trel theme, including
  `extends = "light"` overrides and `[dark.*]` tokens.
- `RenderOptions::color_scheme(ColorScheme::Dark)` selects the dark token set.
- `RenderOptions::on_action` receives `ActionEvent { node_id, role, action }` for
  declared, enabled actions triggered by clicks or keyboard activation.
- `RenderOptions::on_text_change` receives `TextChangeEvent { node_id, text, composing }`
  whenever an editable input's local draft changes (`composing = true` while an IME
  preedit is active). The renderer never mutates the semantic tree: apply the draft to
  your model and call `TrelView::set_tree` to push it back. `TrelView::text_value`
  exposes the current local draft, `TrelView::focused_node_id` reports native focus,
  and `TrelView::tree` returns the host-owned semantic tree.
- `RenderOptions::allow_local_images(true)` opts into loading local image files through
  GPUI's image cache (remote URLs, `file://`-style URIs, protocol-relative URLs and
  `data:` URIs always stay on the deterministic alt-text placeholder).
- `Image` values are classified with `is_local_image_path`; failures fall back to the
  alt-text placeholder.

## Text input and IME

`TextInput` and `Textarea` are editable natively when `enabled` and not `read_only`
(`Role::CommandPalette` also uses the same native editor for its search box):

- Focus/caret/selection with mouse click, shift-click, drag selection, double-click word
  selection and triple-click line selection. Caret movement supports Left/Right,
  Shift+arrow selection, Ctrl/Alt/Platform+arrow word movement, Home/End, and
  Up/Down across explicit newlines in multiline fields.
- Editing supports character input, Backspace/Delete, Enter (newline in `Textarea`,
  blur on single-line `TextInput`), `max-length` from field props, password masking,
  undo/redo (Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z, Ctrl/Cmd+Y) and clipboard
  copy/cut/paste (Ctrl/Cmd+C/X/V).
- IME composition goes through GPUI's `EntityInputHandler`: preedit text is marked with
  an underline, UTF-16 ranges are converted to UTF-8 byte offsets (including surrogate
  pairs), composition updates replace the marked range, `unmark_text` commits/cancels,
  and the current caret bounds are reported through `bounds_for_range` so the native
  candidate window can follow the caret.
- Disabled inputs are not focusable and never accept edits. Read-only inputs remain
  focusable for keyboard traversal/copy but never create a draft or accept edits.
  `TextInput`/`Textarea` drafts are pruned when a node is removed or stops being
  editable, so re-added nodes start from their semantic-tree value.

## Focus and keyboard

- Focus order is derived deterministically from the semantic tree: disabled, hidden,
  dismissed and unselected `TabPanel` nodes are skipped; `TabList` exposes only the
  selected (or first enabled) tab as its roving focus stop.
- `Tab` / `Shift-Tab` traverse focusable controls, `Escape` closes the topmost overlay
  (or blurs when none is open), and `Enter`/`Space` activate the focused control with
  its role-preferred action (`Select` for tabs, `SetValue` for comboboxes, `Click`/`Press`
  for buttons).
- Modal roles (`Dialog`, `Drawer`, `BottomSheet`, `ConfirmDialog`, `CommandPalette`)
  trap focus; opening one records the previous focus and dismissal/host removal
  restores it. Animated/smooth focus rings use the theme focus ring and halo tokens.
- Menus, lists and tabs support roving arrow/Home/End navigation. Popup/context menus
  restore focus to their anchor when dismissed while focus was inside the menu.

## Overlays, forms and navigation

| Role | Native behavior |
|---|---|
| `Dialog`, `ConfirmDialog`, `Drawer`, `BottomSheet` | Scrim layer with a focused panel, Escape/scrim-click/cancel-control dismissal, focus trap and focus restore. Drawer honors the `left` token; `BottomSheet`/`ConfirmDialog`/`PopupMenu`/`ContextMenu` hide when `expanded = false`. Dialog/Drawer/BottomSheet/ConfirmDialog cancellation emits the click action of the first enabled close/cancel button if present. |
| `CommandPalette` | Modal palette with native search input, case-insensitive command filtering, Up/Down/Home/End selection, Enter to invoke the selected command, Escape to clear a non-empty query first and close when empty. Closing or removing the node clears the local query and selection. |
| `Toast` | Bottom-right toast stack showing the newest five enabled toasts with a `+N more` overflow counter; toast cards report click actions. Host owns queue timing and removal. |
| `PopupMenu`, `ContextMenu` | Anchored panels with click-outside and Escape dismissal; items support roving navigation and keyboard activation. ContextMenu shares the menu renderer; opening it from a right-click gesture is left to the host tree. |
| `Popover`, `HoverCard` | Anchored panels with click-outside/Escape dismissal and focus ring support. HoverCard uses the hover-card shadow variant; it is rendered as a host-visible overlay rather than implementing a hover delay timer. |
| `Tooltip` | Tooltip children of `Button`/`IconButton` appear on hover/focus using GPUI's anchored positioning (flip/clamp with an 8px window margin) and the `top/bottom/left/right` tokens. A top-level `Tooltip` renders as a static bubble. |
| `TabList`, `Tab`, `TabPanel` | Roving horizontal tab navigation, focus ring, keyboard/click Select action, and panel visibility driven by `selected`. |
| `Combobox` | Focusable trigger with option list parsed from `Options: ...` description text or children; click/Enter report `SetValue`/`Select`/`Click` to the host (selection state stays in the tree). |
| `Form`, `FormField` | Label/required marker, description and invalid error rendering around field children. |

Overlay layers are painted in ascending z-order: popups/tooltips (100), toasts (200),
drawers/sheets (300), dialogs (320), confirm dialogs (360), command palettes (400).
Anchored panels use GPUI `anchored()` with anchor switching and window-margin snapping
(`overlay::place_overlay` provides the same flip/clamp math for pure unit tests).

## Icons and images

- `Icon` / `IconButton` / checkbox marks / combobox chevrons use inline vector SVG
  source rendered through GPUI's `svg()` element (tinted with the current text color;
  no external SVG asset files or network requests). Unknown names use a neutral
  warning-triangle SVG, while the legacy `glyph()` text helpers remain available.
- `Image` renders a deterministic alt-text placeholder by default. Local file paths are
  loaded by GPUI's image loader only with `RenderOptions::allow_local_images(true)` and
  fall back to the placeholder on load failure; remote URLs and data URIs never load.

## Theme bridge

`trel_theme::Theme` tokens are parsed into backend-neutral values
(`theme::ResolvedTheme`) and converted to GPUI types on demand:

| Token group | Mapped fields |
|---|---|
| Colors | background/ink/border/button/accent/effect tokens; hex, `rgb()`/`rgba()`, `hsl()`/`hsla()` |
| Typography | `--font-display`, `--font-body`, `--font-mono` + fixed type scale |
| Radii | `--radius-sm/md/lg` |
| Spacing | `--space-xxs` -> `--space-3xl` |
| Shadows | `--shadow-*`, `--focus-halo` (multi-layer CSS box shadows) |
| Motion | `--motion-duration-*`, spring stiffness/damping, `--ease` cubic-bezier |

Every font stack appends CJK fallbacks: `Noto Sans SC`, `Noto Sans CJK SC`, plus
`Microsoft YaHei` on Windows and `PingFang SC` on macOS. Unparsable custom token
values fall back to the built-in default and are recorded in `ResolvedTheme::warnings`.

## Role support matrix

49 roles have dedicated native renderers (`SUPPORTED_ROLES` / `RenderKind::for_role`):

| Area | Roles |
|---|---|
| Page skeleton & layout | `Window`, `Screen`, `Toolbar`, `Row`, `Stack`, `Grid`, `Wrap`, `Padding`, `Spacer`, `Scroll`, `Separator` |
| Text & status | `Text`, `Heading`, `Status` |
| Actions & inputs | `Button`, `IconButton`, `TextInput`, `Textarea`, `Checkbox`, `Radio`, `Switch` |
| Display & media | `Tag`, `Avatar`, `Progress`, `Spinner`, `Skeleton`, `Card`, `Badge`, `Icon`, `Image` |
| Lists | `List`, `ListItem` |
| Overlays & navigation | `Dialog`, `Drawer`, `BottomSheet`, `ConfirmDialog`, `CommandPalette`, `Toast`, `Tooltip`, `PopupMenu`, `ContextMenu`, `Popover`, `HoverCard`, `TabList`, `Tab`, `TabPanel` |
| Forms | `Combobox`, `Form`, `FormField` |

All other 45 roles map to `RenderKind::Fallback` and render a generic dashed container
that keeps the role name, label/value text and children. Use `is_supported(role)`,
`supported_roles()` and `fallback_roles()` to inspect coverage.

## Known limits

- GPUI 0.3.0 does not provide `PlatformHeadlessRenderer` on Windows, so there is no
  PNG pixel-snapshot test here. Tests cover pure mapping/editing/overlay logic plus
  GPUI mock-platform layout/draw, clicks, keyboard dispatch, clipboard, focus traps,
  IME handler calls and overlay dismissal (`TestAppContext` / `VisualTestContext`).
  Real OS IME candidate-window placement is not exercised by mock tests; the code
  reports caret bounds through GPUI's `bounds_for_range` for the native path.
- Text editing uses Unicode scalar/value navigation rather than full UAX #29 grapheme
  cluster, line-break or bidi shaping logic; spellcheck/suggestions are disabled via
  `TextInputConfiguration`; there is no multi-cursor or rich-text editing.
- Checkbox/Radio/Switch/Combobox/tag/select state stays host-owned: interaction
  reports `ActionEvent`s and the host applies tree updates. Checkbox/radio/switch do
  not silently toggle local state.
- There is no animation loop yet (Progress circular/indeterminate and Spinner are
  static placeholders), no list virtualization/windowing in the native renderer, no
  drag-and-drop state machine, and no native accessibility/AccessKit projection.
- `ContextMenu` does not open itself on right-click; `HoverCard` has no hover delay;
  `Toast` has no auto-dismiss timer; `Image` does not fetch remote URLs.
- `[css]` custom variables and `[component.<key>]` overrides are HTML-only; only the
  typed theme tokens are mapped natively.
- GPUI 0.3.0 tracks the latest stable Rust; its dependency graph currently requires
  Rust 1.89, newer than the workspace's 1.85 MSRV, so this crate is excluded from the
  workspace MSRV job.
