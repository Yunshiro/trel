# trel-render-gpui

Native-window renderer for Trel semantic trees, built on [GPUI](https://gpui.rs) 0.3.0.

The crate started as the T0 foundation (typed theme bridge + core role renderers) and
now includes the T1 interactivity layer plus the T2/T3 groundwork: native text editing
with IME composition, focus traversal/traps/restoration, keyboard navigation, overlays,
virtualized lists/tables, a pointer drag-and-drop state machine, theme-driven motion,
multi-window helpers, and dedicated native renderers for 63 of the 94 roles. It is an
experimental workspace member and does not change the default HTML preview path or the
`trel` facade crate.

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

### Options and host callbacks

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
- `RenderOptions::on_value_change` receives `ValueChangeEvent { node_id, role, value }`
  for value-bearing controls (`Slider`, `Pagination`, `DatePicker`); a matching
  `ActionEvent` (`SetValue`/`Click`) is also emitted when the node declares it.
  `TrelView::control_value(node_id)` returns the local preview value.
- `RenderOptions::on_drag_drop` receives a structured `DragDropEvent` (source/target
  ids/roles, parent ids, sibling indices and single-string payload derived from the
  source `value` or `label`) when a pointer drag completes over a valid target. The
  renderer never reorders or mutates the tree.
- `RenderOptions::on_toast_dismiss` receives `ToastDismissEvent { node_id }` when a
  locally timed toast expires; the toast is hidden locally until the host removes or
  re-adds it. The host still owns the canonical toast queue.
- `RenderOptions::on_files_dropped` receives `FilesDroppedEvent { paths }` for OS file
  drops translated through GPUI's `ExternalPaths` drag boundary.
- `TrelView::virtual_stats(node_id)` returns `VirtualRenderStats` (total items,
  scroll offset, visible and rendered ranges) for the last frame; `node_bounds(node_id)`
  returns last painted bounds; `scroll_node_to(node_id, offset, cx)` scrolls a
  virtualized list/table programmatically.
- `RenderOptions::allow_local_images(true)` opts into loading local image files through
  GPUI's image cache (remote URLs, `file://`-style URIs, protocol-relative URLs and
  `data:` URIs always stay on the deterministic alt-text placeholder).
- `RenderOptions::reduced_motion(true)` forces reduced motion; GPUI's own
  `App::reduce_motion()` is also honored.
- `RenderOptions::virtual_scroll(VirtualScrollOptions)` configures list/table
  windowing (`threshold`, `estimated_row_height`, `overscan`,
  `default_viewport_height`, `stick_to_bottom`). Node tokens `virtual`, `max-h=N`,
  `item-h=N`, `overscan=N` and `stick-bottom` override per node.
- `RenderOptions::hover_card_delay(Duration)`, `drag_threshold(f32)` and
  `toast_auto_dismiss(Option<Duration>)` configure interaction timing.

## Text input and IME

`TextInput`, `Textarea` and `Search` are editable natively when `enabled` and not
`read_only` (`Role::CommandPalette` also uses the same native editor for its search box):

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
  Drafts are pruned when a node is removed or stops being editable, so re-added nodes
  start from their semantic-tree value.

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
  restores it. Focus rings use the theme focus ring and halo tokens.

## Overlays, forms and navigation

| Role | Native behavior |
|---|---|
| `Dialog`, `ConfirmDialog`, `Drawer`, `BottomSheet` | Scrim layer with a focused panel, Escape/scrim-click/cancel-control dismissal, focus trap and focus restore. Drawer honors the `left` token; `BottomSheet`/`ConfirmDialog`/`PopupMenu`/`ContextMenu` hide when `expanded = false`. Dialog/Drawer/BottomSheet/ConfirmDialog cancellation emits the click action of the first enabled close/cancel button if present. |
| `CommandPalette` | Modal palette with native search input, case-insensitive command filtering, Up/Down/Home/End selection, Enter to invoke the selected command, Escape to clear a non-empty query first and close when empty. Closing or removing the node clears the local query and selection. |
| `Toast` | Bottom-right toast stack showing the newest five enabled toasts with a `+N more` overflow counter; toast cards report click actions. Host owns queue timing/removal; optional per-node `timeout=N`/`auto-dismiss=N` (ms) or `RenderOptions::toast_auto_dismiss` hides the toast locally and fires `on_toast_dismiss`. |
| `PopupMenu`, `ContextMenu` | Anchored panels with click-outside and Escape dismissal; items support roving navigation and keyboard activation. Right-clicking a node with an attached `ContextMenu` (direct child, or direct child of an ancestor container) opens it locally at the pointer even when `expanded = false`; the host tree is not mutated. |
| `Popover`, `HoverCard` | Anchored panels with click-outside/Escape dismissal and focus ring support. A `HoverCard` attached to a hoverable parent/previous sibling appears after a delay (`delay=N` ms on the card or `RenderOptions::hover_card_delay`) and hides when the pointer leaves; unanchored standalone specimens stay host-visible. |
| `Tooltip` | Tooltip children of `Button`/`IconButton`/`Card`/`ListItem` appear on hover/focus using GPUI's anchored positioning (flip/clamp with an 8px window margin) and the `top/bottom/left/right` tokens. A top-level `Tooltip` renders as a static bubble. |
| `TabList`, `Tab`, `TabPanel` | Roving horizontal tab navigation, focus ring, keyboard/click Select action, and panel visibility driven by `selected`. |
| `Combobox` | Focusable trigger with option list parsed from `Options: ...` description text or children; click/Enter report `SetValue`/`Select`/`Click` to the host (selection state stays in the tree). |
| `Form`, `FormField` | Label/required marker, description and invalid error rendering around field children. |

Overlay layers are painted in ascending z-order: popups/tooltips (100), toasts (200),
drawers/sheets (300), dialogs (320), confirm dialogs (360), command palettes (400).
Anchored panels use GPUI `anchored()` with anchor switching and window-margin snapping
(`overlay::place_overlay` provides the same flip/clamp math for pure unit tests).
Modal panels, popups and toasts animate in with theme `--motion-duration-base/fast` and
`--ease`; GPUI reduces one-shot animations to their end state when reduced motion is
active.

## Virtual scroll / windowing

`List` and `Table` use true windowed rendering when the row count reaches the configured
threshold (80 by default) or the node sets `virtual`:

- `VirtualListModel` (`virtual_scroll` module) tracks estimated row heights plus
  per-row measurements in a `BTreeMap`, computes offsets/indexes by binary search, and
  returns bounded visible ranges in `O(log n)` without scanning all rows.
- Only visible rows plus `overscan` are rendered as GPUI elements; top/bottom spacer
  elements preserve total scroll height and wheel events update the clamped offset.
- Row layout probes feed measured heights back into the model after GPUI's layout pass
  and preserve the top visible anchor; stick-to-bottom mode follows new rows only while
  the viewport is already at the bottom. Because actual heights are known only after
  GPUI async layout, the first frame uses estimates and subsequent frames refine them.
- `Table` adds `ColumnHeader`/`Cell` renderers, striped rows, `page`/`page-size`
  slicing, and virtualizes data rows; table rows are cloned for the virtual closure.

## Drag and drop

The `drag` module provides a pure state machine (`DragState`, threshold, hit testing,
structured `DragDropEvent`) wired to the renderer:

- Enabled nodes declaring `Action::Drag` (`Card`, `ListItem`, `Row`, `ColumnHeader`, ...)
  start a pending drag on left mouse-down; crossing the drag threshold switches to
  dragging. Moving over candidate drop targets (`Card`, `ListItem`, `Row`, `Grid`,
  `List`, `ColumnHeader`, `Cell`, `Upload` bounds) updates the hover target and paints
  source/target indicators based on local drag state and the semantic
  `NodeState.dragging`/`drop_target` mirrors.
- Dropping over a different target invokes `on_drag_drop` with source/target ids/roles,
  parent ids and sibling indices so hosts can apply same-list reorder or cross-column
  moves. The host owns the tree update; `Action::Drag` itself keeps its existing
  single-string payload convention in `trel-core`.
- Dragging is single-window pointer state (no OS drag-out/`IDropTarget`); external file
  drops are handled separately through `on_files_dropped`.

## Motion and animation

`animation` exposes pure timing helpers: CSS cubic-bezier solving
(`ease_cubic_bezier`), eased transition progress with reduced-motion short-circuit,
linear interpolation, and closed-form spring evaluation/settling. The renderer wires
`trel-theme` motion tokens into:

- modal/popup/toast one-shot entry animations (`with_animation`);
- pressed-state feedback on buttons/icon buttons driven by `NodeState.pressed`;
- looping pulse/highlight/ring animations for `Spinner` and indeterminate/circular
  `Progress`.

GPUI 0.3's `AnimationExt` also supports `with_spring` and automatically honors
`App::reduce_motion()`. There is no CSS-style transition graph for arbitrary
hover/focus color interpolation; semantic `pressed`/`hovered` mirrors can drive
stateful animations, and `with_spring` retargeting can be used by hosts needing
interrupted physics on custom elements.

## Additional native roles

`SUPPORTED_ROLES` now contains 63 roles. In addition to the T0/T1 sets:

- `Banner`, `Empty`, `RichText` (consumes the shared `trel_render_html::markdown`
  structured model; no raw HTML), `CodeViewer` (line numbers, diff `+`/`-` styling,
  lightweight keyword/string/comment/number highlighting from `syntax`),
  `Table`/`ColumnHeader`/`Cell` (windowed rows, widths, sorting arrows, striped rows,
  pagination slicing, selection/drag states), `Slider` (pointer drag preview, step
  clamping, suffix, `ValueChangeEvent`), `Search` (native editable input path),
  `MultiSelect` (summary trigger plus expanded checkbox children), `SegmentedButton`,
  `DatePicker` (month grid with clickable days and `ValueChangeEvent`), `TimePicker`,
  `Pagination` (page window with ellipses and `ValueChangeEvent`), and circular/linear
  `Progress` (SVG arc ring with theme tokens).

## Icons, images and files

- `Icon` / `IconButton` / checkbox marks / combobox chevrons use inline vector SVG
  source rendered through GPUI's `svg()` element (tinted with the current text color;
  no external SVG asset files or network requests). Unknown names use a neutral
  warning-triangle SVG, while the legacy `glyph()` text helpers remain available.
- `Image` renders a deterministic alt-text placeholder by default. Local file paths are
  loaded by GPUI's image loader only with `RenderOptions::allow_local_images(true)` and
  fall back to the placeholder on load failure; remote URLs and data URIs never load.
- `files::pick_files` wraps GPUI's native `prompt_for_paths` in a callback-style helper
  (`FileDialogOptions`, `FileDialogResult`), and `on_files_dropped` exposes the external
  file-drop boundary. No file I/O is performed by the renderer itself.

## Multi-window helpers

`WindowConfig`, `open_window_with_config`/`open_window_configured` and `WindowManager`
wrap GPUI 0.3 window creation and lifecycle: title, width/height, minimum size,
resizable/movable/focus/show flags, opening/tracking labeled windows, setting title,
activating, querying active state and closing. GPUI 0.3 `WindowOptions` has no
always-on-top, skip-taskbar or hide-on-blur fields, so `WindowConfig` records those
flags but they are not applied by the current backend; there is no OS-level z-order
management or window-state persistence beyond `WindowConfig`.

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
| Motion | `--motion-duration-*`, spring stiffness/damping, `--ease` cubic-bezier (wired into animations) |

Every font stack appends CJK fallbacks: `Noto Sans SC`, `Noto Sans CJK SC`, plus
`Microsoft YaHei` on Windows and `PingFang SC` on macOS. Unparsable custom token
values fall back to the built-in default and are recorded in `ResolvedTheme::warnings`.

## Role support matrix

63 roles have dedicated native renderers (`SUPPORTED_ROLES` / `RenderKind::for_role`):

| Area | Roles |
|---|---|
| Page skeleton & layout | `Window`, `Screen`, `Toolbar`, `Row`, `Stack`, `Grid`, `Wrap`, `Padding`, `Spacer`, `Scroll`, `Separator` |
| Text & status | `Text`, `Heading`, `Status`, `Banner`, `Empty`, `RichText`, `CodeViewer` |
| Actions & inputs | `Button`, `IconButton`, `TextInput`, `Textarea`, `Search`, `Checkbox`, `Radio`, `Switch`, `Slider` |
| Selection & navigation | `Combobox`, `MultiSelect`, `SegmentedButton`, `DatePicker`, `TimePicker`, `Pagination`, `TabList`, `Tab`, `TabPanel` |
| Display & media | `Tag`, `Avatar`, `Progress`, `Spinner`, `Skeleton`, `Card`, `Badge`, `Icon`, `Image` |
| Data | `List`, `ListItem`, `Table`, `ColumnHeader`, `Cell` |
| Overlays | `Dialog`, `Drawer`, `BottomSheet`, `ConfirmDialog`, `CommandPalette`, `Toast`, `Tooltip`, `PopupMenu`, `ContextMenu`, `Popover`, `HoverCard` |
| Forms | `Form`, `FormField` |

All other 31 roles map to `RenderKind::Fallback` and render a generic dashed container
that keeps the role name, label/value text and children. Use `is_supported(role)`,
`supported_roles()` and `fallback_roles()` to inspect coverage.

## Software fallback snapshots and interaction driver

`src/snapshot.rs` provides a deterministic, CPU-only **software fallback snapshot**
pipeline (not a GPUI scene or GPU frame capture):

- `render_paint_list(&tree, &options)` walks a representative subset of roles with
  resolved `RenderOptions` theme tokens (light/dark/custom) into an integer-coordinate
  `PaintList`; `PaintList::rasterize()` produces an RGBA8 `SnapshotImage` using 4x
  subpixel coverage for rounded rectangles/circles; `SnapshotImage::encode_png()` writes
  standard PNG bytes with an in-crate fixed-Huffman/LZ77 deflate, CRC-32 and Adler-32
  implementation, and `sha256_hex` is implemented in-crate as well (no new
  dependencies).
- Text is font-independent: a built-in 5x7 dot-matrix font for ASCII (lowercase maps to
  uppercase) and deterministic 7x7 block patterns for non-ASCII/CJK scalars, with fixed
  integer metrics (`6px` ASCII advance, `7px` CJK glyph cell at scale 1). The snapshot
  does not do GPUI text shaping, fallback-font selection, platform font metrics,
  anti-aliased glyph rasterization, UAX #29 line breaking, shadows, gradients, SVG
  paths, virtual scrolling or animations. Logical pixels map 1:1 to image pixels.
- Golden fixtures live in `tests/snapshots/` (`dashboard_light`, `dashboard_dark`,
  `dashboard_custom_theme`, `form_states_light`, `chinese_text_light`) with a
  `manifest.txt` of dimensions/byte counts/SHA-256 hashes. `tests/snapshots.rs` verifies
  PNG bytes, manifest lines and SHA-256, plus determinism; `tests/snapshots/README.md`
  documents the exact scope.
- Verify: `cargo test -p trel-render-gpui --test snapshots --locked` or
  `cargo run -p trel-render-gpui --example snapshots --locked`.
  Regenerate after reviewing the diff:
  `UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked` or
  `cargo run -p trel-render-gpui --example snapshots --locked -- --update`.

`tests/support/mod.rs` exposes a reusable `Driver` around `TestAppContext` /
`VisualTestContext` (activate, draw, bounds-based click/right-click/drag, wheel,
keystrokes, virtual clock, tree updates and state queries). `tests/interaction_driver.rs`
uses it to cover pointer drag/reorder and threshold/cancel, virtual-list wheel
Pixels/Lines/clamping with no built-in inertia, keyboard navigation/focus trap/roving
tabs, IME composition with surrogate pairs and unmark/commit, context-menu overlay
dismissal/keyboard actions, external file drop sequences and `pick_files` callbacks.

## Known limits

- GPUI 0.3.0 does not provide `PlatformHeadlessRenderer` on Windows, so there is no
  real GPU/offscreen frame PNG capture here. Tests cover pure mapping/editing/overlay/
  scroll/drag/animation logic plus GPUI mock-platform layout/draw, clicks, keyboard
  dispatch, clipboard, focus traps, IME handler calls, wheel events, drag/drop,
  right-click context menus, hover/toast timers, external file drops and file-dialog
  callbacks (`TestAppContext` / `VisualTestContext`) and the CPU software snapshot
  goldens described above. Real OS IME candidate-window placement, real GPU frame
  pixels and real OS drag/drop are not exercised by mock tests.
- Text editing uses Unicode scalar/value navigation rather than full UAX #29 grapheme
  cluster, line-break or bidi shaping logic; spellcheck/suggestions are disabled via
  `TextInputConfiguration`; there is no multi-cursor or rich-text editing.
- Checkbox/Radio/Switch toggle state stays host-owned: interaction reports
  `ActionEvent`s and the host applies tree updates. Checkbox/radio/switch do not
  silently toggle local state. Slider/DatePicker/Pagination keep a local preview value
  for responsiveness while still reporting changes to the host.
- Virtualization uses estimated heights refined by layout probes after each frame;
  there is no pre-measurement pass and variable rows can shift slightly on first paint.
  Scroll inertia is left to GPUI/platform trackpad momentum; virtual lists handle
  wheel deltas directly without custom kinetic decay. Regular `Scroll` relies on GPUI's
  native overflow scrolling.
- Drag-and-drop is pointer based within one window; `Action::Drag` still carries a
  single string payload in `trel-core`. Structured payloads live in the renderer's
  `DragDropEvent` callback; no OS drag-out, file drag-in via `IDropTarget`, or
  multi-select drag is implemented.
- There is no native accessibility/AccessKit projection; semantic roles/states are
  only consumed by GPUI rendering.
- HoverCard delay and toast auto-dismiss use GPUI background timers; hover cards do not
  implement grace-period hide delays or rich focus-trigger semantics beyond the
  attached trigger, and toast pause-on-hover is not implemented.
- `[css]` custom variables and `[component.<key>]` overrides are HTML-only; only the
  typed theme tokens are mapped natively.
- GPUI 0.3.0 tracks the latest stable Rust; its dependency graph currently requires
  Rust 1.89, newer than the workspace's 1.85 MSRV, so this crate is excluded from the
  workspace MSRV job.
