# trel-render-gpui

Native-window renderer for Trel semantic trees, built on [GPUI](https://gpui.rs) 0.3.0.

The crate started as the T0 foundation (typed theme bridge + core role renderers) and
now includes the T1 interactivity layer plus the T2/T3 groundwork: native text editing
with IME composition, focus traversal/traps/restoration, keyboard navigation, overlays,
virtualized lists/tables, a pointer drag-and-drop state machine, theme-driven motion,
multi-window helpers, and dedicated native renderers for all 94 roles (including explicit
safe placeholders for `Map`, `WebView`, `Video` and `Canvas`). It is an experimental
workspace member and does not change the default HTML preview path or the `trel` facade
crate.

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
- `RenderOptions::font_dir(path)`, `register_font_file(path)`,
  `register_font_asset(asset)` and `font_from_bytes(name, bytes, weight, style)` queue local
  `.ttf`/`.otf`/`.ttc` font resources; `open_window`/`run`/`open_window_with_config` register
  them through GPUI `TextSystem::add_fonts` before creating the window and expose the report
  (`registered`, `total_bytes`, `warnings`) via `TrelView::font_registration()`.
  `RenderOptions::register_fonts(cx)` can be called directly (needed when constructing
  `TrelView` manually), and `fonts::register_font_file`/`register_font_dir`/
  `register_font_assets` register immediately into an `App`/`TextSystem`. Validation rejects
  empty paths, non-`.ttf/.otf/.ttc` extensions, symlinks/non-regular files, files over
  32 MiB, directory scans over 32 files or 128 MiB and invalid TTF/OTF/TTC container
  signatures with `FontError`; skipped directory entries are reported as `FontWarning`.
  No font files are bundled or downloaded over the network.
- `RenderOptions::on_action` receives `ActionEvent { node_id, role, action, arg }` for
  declared, enabled actions triggered by clicks or keyboard activation.
- `RenderOptions::submit_on_enter(true)` (or `TrelView::set_submit_on_enter`) enables Enter
  submit: single-line editable inputs emit `Action::Press` (fallback `Action::Click`) and keep
  focus; `Textarea` submits on Enter / Cmd/Ctrl+Enter and inserts a newline on Shift+Enter;
  Enter while an IME marked range is active is swallowed (no submit/blur/newline).
- `RenderOptions::on_text_change` receives `TextChangeEvent { node_id, text, composing }`
  whenever an editable input's local draft changes (`composing = true` while an IME
  preedit is active). The renderer never mutates the semantic tree: apply the draft to
  your model and call `TrelView::set_tree` to push it back. `TrelView::text_value`
  exposes the current local draft, `TrelView::focused_node_id` reports native focus,
  and `TrelView::tree` returns the host-owned semantic tree.
- `RenderOptions::on_value_change` receives `ValueChangeEvent { node_id, role, value }`
  for value-bearing controls (`Slider`, `Pagination`, `DatePicker`, `Calendar`,
  `Scrollbar`, `Rating`, `Carousel`, `ColorPicker`, `Combobox`, and local
  Checkbox/Radio/Switch toggles); a matching `ActionEvent` is also emitted when the node
  declares a compatible action. `TrelView::control_value(node_id)` returns the local
  preview value; `control_checked` and `control_expanded` expose local toggle/expansion
  previews. Host updates to the tree win and discard matching local previews.
- `RenderOptions::on_drag_drop` receives a structured `DragDropEvent` (source/target
  ids/roles, parent ids, sibling indices, single-string payload derived from the
  source `value` or `label`, and optional `selected_ids` for an enabled multi-item
  selection where the source is selected) when a pointer drag completes over a valid
  target. `DragDropEvent::to_payload()` / `to_payload_with_coordinates` / `to_host_event`
  convert it to `trel_core::DragPayload` and `HostEvent::Drag`; `action_arg()` yields
  the legacy `Action::Drag` argument. `RenderOptions::on_host_event` (alias
  `forward_drag_drop_to_host_event`) forwards completed drags as `HostEvent::Drag
  { phase: Drop, .. }` for direct `Session::act_drag`/`host_event` wiring. The renderer
  never reorders or mutates the tree.
- `RenderOptions::on_host_event` receives core `HostEvent`s forwarded by the renderer
  (currently `HostEvent::Drag` on drop, with optional multi-select ids).
- `RenderOptions::on_toast_dismiss` receives `ToastDismissEvent { node_id }` when a
  locally timed toast expires; the toast is hidden locally until the host removes or
  re-adds it. The host still owns the canonical toast queue.
- `RenderOptions::on_files_dropped` receives `FilesDroppedEvent { paths }` for OS file
  drops translated through GPUI's `ExternalPaths` drag boundary. Dropped files are also
  routed into local `Upload` dropzones (honoring their `accept=...` token) and exposed
  through `TrelView::uploaded_files(node_id)`; the `Upload` "Choose files…" control uses
  `files::pick_files_with_app` (built on `pick_files`/GPUI `prompt_for_paths`) and reports
  selected paths through the same boundary. `TrelView::handle_external_files(paths, cx)`
  routes host-collected paths through the same filtering/callback path; `ole` provides an
  opt-in Windows OLE bridge (`OleFileDropTarget::register(hwnd)` + `OleDropQueue`, pure
  conversion helpers testable cross-platform) for hosts that already have the window
  HWND. `RenderOptions::ole_drop(true)` automatically attempts registration on the
  GPUI window HWND (obtained via `raw-window-handle`/`native`), stores the RAII guard on
  `TrelView`, and drains queued paths into `handle_external_files` during render;
  `TrelView::ole_drop_status()` reports `Disabled`/`Pending`/`NoWindowHandle`/
  `Registered`/`AlreadyRegistered`/`Unsupported`/`Failed` (GPUI 0.3 already registers its
  own OLE target on real Windows windows, yielding `AlreadyRegistered` and keeping the
  GPUI `on_drop` path). `attach_ole_drop(hwnd)` and `drain_ole_drops(cx)` remain
  available for manual hosts. The renderer itself performs no file I/O.
- `TrelView::set_shortcuts` / `bind_shortcut` install an optional `ShortcutRegistry`
  (`shortcuts` module; `Shortcut::parse("Ctrl+Shift+P")`, deterministic first-match
  dispatch, conflict/duplicate helpers). Bound shortcuts dispatch before built-in key
  handling through `ShortcutCallback`/`ShortcutEvent`; text editing keys remain available
  when unbound.
- `TrelView::chat_fold_open(key)` reports local `RichText` chat-block fold state;
  `chat_fold_key(node_id, block_index)` builds the stable key. Fenced code blocks and
  chat patch blocks consume the shared `trel_render_html::highlight` tokenizer. Native
  `RichText` keeps a per-node `StreamingMarkdownCache` (shared `MarkdownStream` feed):
  appended `value` tails are consumed incrementally without re-parsing finalized blocks,
  identical values are no-ops, and non-append edits reset with one full parse;
  `TrelView::rich_cache_stats(node_id)` reports `full_parses`/`incremental_feeds`/
  `appended_bytes`/`last_delta`. `StreamingMarkdownCache` is also usable directly by hosts
  and `render_markdown_blocks` consumes the same cached document model.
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
  `default_viewport_height`, `stick_to_bottom`, `kinetic_scroll`). Node tokens `virtual`,
  `max-h=N`, `item-h=N`, `overscan=N`, `stick-bottom` and `kinetic-scroll` override per
  node. `RenderOptions::kinetic_scroll(true)` opts into renderer-owned inertial wheel
  scrolling (disabled by default; `virtual_scroll::KineticScroll` is a pure
  velocity/friction/settle/clamp model with deterministic tests).
- `RenderOptions::hover_card_delay(Duration)`, `hover_card_leave_delay(Duration)`,
  `drag_threshold(f32)` and `toast_auto_dismiss(Option<Duration>)` configure interaction
  timing. `leave-delay=N` on a `HoverCard` overrides the leave grace period (default
  `0` for backwards-compatible immediate hide); hovering a toast card pauses its
  auto-dismiss countdown.

## Text input and IME

`TextInput`, `Textarea` and `Search` are editable natively when `enabled` and not
`read_only` (`Role::CommandPalette` also uses the same native editor for its search box):

- Focus/caret/selection with mouse click, shift-click, drag selection, double-click word
  selection and triple-click line selection. Caret movement and Backspace/Delete are
  extended-grapheme-cluster aware (UAX #29 via `unicode-segmentation`) so combining
  marks, ZWJ emoji and flags stay intact. Left/Right, Shift+arrow selection,
  Ctrl/Alt/Platform+arrow word movement, Home/End, and Up/Down across explicit newlines
  in multiline fields are supported.
- Editing supports character input, Backspace/Delete, Enter (newline in `Textarea`,
  blur on single-line `TextInput`), `max-length` from field props (plus `MaskedInput`
  mask capacity and `OtpInput` `length`), password masking, undo/redo (Ctrl/Cmd+Z,
  Ctrl/Cmd+Shift+Z, Ctrl/Cmd+Y) and clipboard copy/cut/paste (Ctrl/Cmd+C/X/V).
  `NumberInput`, `MaskedInput`, `OtpInput` and `TagInput` share the same native editor
  path; `TagInput` renders comma-separated values as chips above its input.
- IME composition goes through GPUI's `EntityInputHandler`: preedit text is marked with
  an underline, UTF-16 ranges are converted to UTF-8 byte offsets (including surrogate
  pairs), composition updates replace the marked range, `unmark_text` commits/cancels,
  and the current caret bounds are reported through `bounds_for_range` so the native
  candidate window can follow the caret. On Windows, `bounds_for_range` also calls
  `native::sync_ime_caret_bounds`, which converts logical bounds with the window scale
  factor via `trel-platform-windows::ime_caret_bounds` and applies
  `ImmSetCompositionWindow`/`ImmSetCandidateWindow` (`set_ime_caret_from_bounds`) when
  the GPUI window exposes an HWND; the mock platform has no HWND and GPUI 0.3 Windows
  also positions the IME itself. Real candidate-window placement still requires a
  desktop IME session to verify.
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
| `Toast` | Bottom-right toast stack showing the newest five enabled toasts with a `+N more` overflow counter; toast cards report click actions. Host owns queue timing/removal; optional per-node `timeout=N`/`auto-dismiss=N` (ms) or `RenderOptions::toast_auto_dismiss` hides the toast locally and fires `on_toast_dismiss`. Hovering a toast pauses its remaining auto-dismiss countdown until the pointer leaves. |
| `PopupMenu`, `ContextMenu` | Anchored panels with click-outside and Escape dismissal; items support roving navigation and keyboard activation. Right-clicking a node with an attached `ContextMenu` (direct child, or direct child of an ancestor container) opens it locally at the pointer even when `expanded = false`; the host tree is not mutated. Menu buttons/list-items with children act as cascading submenu parents (hover/click opens a nested panel; Escape closes the submenu first; up to 3 levels) and their nested items report normal actions. Keyboard roving enters cascading submenus: Up/Down/Home/End navigate inside an open submenu, Right (or Enter/Space on a submenu parent) opens it and focuses the first enabled child, Left closes it returning focus to the parent item, and printable keys perform prefix typeahead (repeated single-character queries cycle matches). |
| `Popover`, `HoverCard` | Anchored panels with click-outside/Escape dismissal and focus ring support. A `HoverCard` attached to a hoverable parent/previous sibling appears after a delay (`delay=N` ms on the card or `RenderOptions::hover_card_delay`), honors a leave grace period (`leave-delay=N` or `RenderOptions::hover_card_leave_delay`, default immediate for compatibility), and keeps visible while the pointer is over the card; unanchored standalone specimens stay host-visible. |
| `Tooltip` | Tooltip children of `Button`/`IconButton`/`Card`/`ListItem` appear on hover/focus using GPUI's anchored positioning (flip/clamp with an 8px window margin) and the `top/bottom/left/right` tokens. A top-level `Tooltip` renders as a static bubble. |
| `TabList`, `Tab`, `TabPanel` | Roving horizontal tab navigation, focus ring, keyboard/click Select action, and panel visibility driven by `selected`. |
| `Combobox` | Focusable trigger with option list parsed from `Options: ...` description text or children; clicking the trigger cycles the local preview, clicking an option selects it, and both report `on_value_change` plus `SetValue`/`Select`/`Click`. Host updates replace the preview. |
| `Checkbox`, `Radio`, `Switch` | Local preview toggles report `on_value_change` (`true`/`false`) and the declared `Click`/`Select` action without mutating the tree; radio selection clears sibling previews. Host state updates win. |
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
- `KineticScroll` models opt-in inertial wheel scrolling: a wheel delta applies the
  immediate clamped jump and starts an exponentially decaying velocity tail
  (`friction`/`min_velocity`/bounds) driven by a deterministic 16ms view timer until it
  settles or hits a boundary. Disabled by default (`RenderOptions::kinetic_scroll(false)`),
  so the default wheel path stays jump-only and leaves platform momentum to GPUI.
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
  moves. When the drag source is selected, enabled selected drag-source siblings are
  carried in `selected_ids` (multi-select drag) and in `DragPayload::selected_ids`.
  `DragDropEvent::to_payload` / `to_host_event` / `action_arg` bridge to
  `trel_core::DragPayload`, `HostEvent::Drag` and the legacy `Action::Drag` argument;
  `RenderOptions::on_host_event` forwards `HostEvent::Drag { phase: Drop }` directly. The
  host owns the tree update; `Action::Drag` itself keeps its existing single-string
  payload convention in `trel-core`.
- Dragging is single-window pointer state. External OS file drag-in uses GPUI
  `on_files_dropped`; the opt-in Windows OLE `IDropTarget` bridge
  (`ole::OleFileDropTarget` / `RenderOptions::ole_drop(true)`) is wired through the
  `native` module as described above. Minimal Windows OLE drag-out helpers
  (`trel_platform_windows::begin_file_drag` / `begin_text_drag`, exposed for GPUI
  windows as `native::begin_file_drag` / `native::begin_text_drag`) build `CF_HDROP` /
  `CF_UNICODETEXT` `IDataObject`s and call `DoDragDrop`; they block until drop/cancel,
  require an STA desktop thread with a message pump, and are not automatically started
  from the renderer's pointer drag callback (hosts call them from their drag gesture).
  Tests cover pure validation/encoding and `IDataObject::GetData`; interactive
  drag-out cannot be automated headlessly.

## Motion, interaction transitions and layout constraints

`animation` exposes pure timing helpers: CSS cubic-bezier solving
(`ease_cubic_bezier`), eased transition progress with reduced-motion short-circuit,
linear interpolation, and closed-form spring evaluation/settling. It also exports a
reusable interaction transition graph (`InteractionState`, `InteractionTarget`,
`InteractionColors`, `InteractionGraph`, `InteractionKind`, `interaction_graph`) with
priority resolution (disabled > pressed > hover > focus > normal), theme-driven color
and opacity interpolation via the fast motion token, and reduced-motion short-circuit.
`AnimationController` is a deterministic, cancelable and retargetable scalar animation
model (eased timed segments and closed-form springs; `retarget` starts from the current
value, `cancel` freezes it, reduced motion snaps to the target) and
`InteractionTransition` is its interruptible palette counterpart over the interaction
graph (mid-flight retargets start from the currently displayed palette). Buttons, icon
buttons, cards and inputs use the graph for normal/hover/focus/pressed palettes;
one-shot modal/popup/toast entry, pressed feedback, Spinner and indeterminate Progress
animations remain wired through GPUI `AnimationExt`, and per-element/persistent
all-role animation wiring remains incremental host/renderer work.

The renderer wires `trel-theme` motion tokens into:

- modal/popup/toast one-shot entry animations (`with_animation`);
- pressed-state feedback on buttons/icon buttons driven by `NodeState.pressed`;
- looping pulse/highlight/ring animations for `Spinner`, `RefreshIndicator` and
  indeterminate/circular `Progress`.

Layout maps `row/stack/grid/wrap/padding/spacer/scroll`, `Positioned` alignment flags
plus `left/right/top/bottom` (or `x`/`y`) pixel/percent offsets, and `w/h/min-w/min-h/
max-w/max-h` pixel or percentage constraints on containers, cards and `Positioned`
children. Layout and component prop parsing uses `trel_core::CompiledProps` (typed
`grid_props`/`wrap_props`/`padding`/`scroll_props`/`table_props`/`column_header_props`/
`text_input_props`/`slider_props` views plus raw-compatible token accessors) rather
than reparsing descriptions through the legacy string parser. `layout::hairline_px(
scale)` / `snap_device_pixel(value, scale)` compute 1-physical-pixel logical widths
and device-grid snapping; `Separator` uses the window scale factor to stay a true
HiDPI hairline. `Scroll` clips/scrolled content with GPUI overflow scrolling, renders
a thin scrollbar placeholder (opt out with `no-scrollbar`/`hide-scrollbar`) and keeps
native overscroll behavior.

`Text` supports `truncate`/`ellipsis` (GPUI truncation), `ellipsis=N`/`max-chars=N`
(grapheme-aware ellipsis) and visual link styling via `link`/`href`/`url` tokens
(accent color + underline; the renderer never opens URLs). Fonts are resolved from the
platform via GPUI and the theme stacks plus CJK fallbacks (`Noto Sans SC`, Windows
`Microsoft YaHei`, macOS `PingFang SC`); no font files are bundled or downloaded
(`text::font_resource_policy()`). Hosts may register local `.ttf`/`.otf`/`.ttc` files
or in-memory bytes through `fonts` / `RenderOptions` (see above); registration uses
GPUI's real `TextSystem::add_fonts` path (DirectWrite in-memory font loader on Windows,
CoreText/font-kit on macOS, cosmic-text/fontdb on Linux).

Text shaping, bidi reordering and line breaking are delegated to GPUI's platform text
stack: Windows uses DirectWrite `IDWriteTextLayout` (OpenType shaping, glyph runs,
bidi levels and font fallback), Linux uses `cosmic-text 0.19` (`harfrust 0.5.2` shaping,
`swash 0.2.11` rasterization, `unicode-bidi 0.3.18` bidi and `unicode-linebreak 0.1.5`
breaks), and macOS uses CoreText `CTLine`. GPUI's own line wrapper computes UAX #14
break opportunities with `icu_segmenter` before shaping each wrapped line. `Font` and
`FontStack` carry weight/style/fallback descriptors that GPUI resolves to concrete
faces. Real-platform tests (`tests/font_shaping.rs`) exercise Windows DirectWrite with
the renderer's CJK fallback stack for mixed Latin/Arabic/Hebrew/CJK bidi paint order,
CJK wrapping, emoji/ZWJ shaping, distinct normal/bold/italic face resolution and
registration of an on-disk system font file; non-Windows hosts skip those real-platform
tests while still running the cross-platform validation/mock tests. Boundaries: Trel
does not expose an explicit RTL paragraph base direction/alignment option, editor
caret movement/deletion stays in logical grapheme order (no visual-order bidi caret
navigation), and remote-downloaded or repository-bundled font assets remain
host-provided boundaries.

## Additional native roles

`SUPPORTED_ROLES` contains all 94 roles. New in the final coverage pass:

- `Scrollbar` (vertical/horizontal custom track, pointer drag/click value preview plus
  optional wrapped scroll content), `Positioned` (alignment/offset wrapper),
  `NumberInput`, `MaskedInput` (mask placeholder + mask-derived max length), `OtpInput`
  (`length=N` boxes/native editor limit) and `TagInput` (comma-separated chips + native
  editor) — the input roles share the native editing/IME path.
- `LoadingOverlay`, `ExpansionTile` (local expand/collapse preview + click action),
  `Breadcrumb`, `TreeView` (indented expandable rows with local fold previews),
  `Stepper`, `Chip`, `Timeline`, `Carousel` (prev/next value preview + active slide),
  `Statistic`, `Rating` (star click value preview), `ColorPicker` (swatch, hex input
  display, preset cycling), `Calendar` (same month grid as `DatePicker`).
- `Chart` (bar series heights + `line` SVG polyline proxy), `Heatmap` (CSV levels and
  `cols=N`), `RefreshIndicator`, `Upload` (dropzone with `accept=...` filtering,
  `pick_files_with_app` chooser and external-drop wiring), `AppBar`, `NavigationBar`,
  `NavigationRail`, `NavigationDrawer`, `Scaffold`.
- Safe placeholders: `Map` (stylized pin/coordinates), `WebView` (only explicit
  `http(s)` URLs are shown as a sandboxed placeholder; other values show a blocked
  notice; no network loading), `Video` (media URL allowlist placeholder with no
  playback/network loading) and `Canvas` (explicit `w`/`h` placeholder). `RichText`
  chat blocks (`reasoning`/`tool_call`/`file_patch`) render interactive local fold
  summaries; fenced code and patch blocks reuse `trel_render_html::highlight`.

## Icons, images, files and uploads

- `Icon` / `IconButton` / checkbox marks / combobox chevrons use inline vector SVG
  source rendered through GPUI's `svg()` element (tinted with the current text color;
  no external SVG asset files or network requests). Unknown names use a neutral
  warning-triangle SVG, while the legacy `glyph()` text helpers remain available.
- `Image` renders a deterministic alt-text placeholder by default. Local file paths are
  loaded by GPUI's image loader only with `RenderOptions::allow_local_images(true)` and
  fall back to the placeholder on load failure; remote URLs and data URIs never load.
- `files::pick_files` wraps GPUI's native `prompt_for_paths` in a callback-style helper
  (`FileDialogOptions`, `FileDialogResult`); `pick_files_with_app` additionally passes
  `&mut App` to its callback for renderer state updates. `Upload` uses this for its
  chooser and records accepted paths locally (`uploaded_files`), while
  `on_files_dropped` exposes the external file-drop boundary. Dropped/picked paths are
  also routed to enabled `Upload` nodes under the window (filtered by `accept=...`). No
  file I/O is performed by the renderer itself.

## Multi-window helpers and state persistence

`WindowConfig`, `open_window_with_config`/`open_window_configured` and `WindowManager`
wrap GPUI 0.3 window creation and lifecycle: title, width/height, minimum size,
position (`position(x, y)` or saved geometry), resizable/movable/focus/show flags,
opening/tracking labeled windows, setting title, activating, querying active state and
closing. `WindowManager::save_state(cx, path)` captures live bounds/titles/behavior
into a versioned JSON `WindowManagerState` (≤256 KiB, ≤64 windows, clamped finite
geometry, duplicate-label cleanup) via an atomic same-directory write;
`WindowManager::load_state(path)` validates and restores it (`SavedWindowState::
to_window_config`). `WindowManager::install_close_autosave(cx, path)` registers a GPUI
`Window::on_window_should_close` hook on tracked windows and remembers the path for
windows opened later, saving live bounds/titles with `save_state` before close (never
blocking the close); `auto_save_path()` / `clear_close_autosave()` inspect/disable it.
`validate_state_path` rejects empty paths, `..`, directories and symlinks. GPUI 0.3
`WindowOptions` has no always-on-top, skip-taskbar or hide-on-blur fields, so the
renderer applies them after creation through the native window handle
(`raw-window-handle` `HasWindowHandle` → `native`): on Windows via the GPUI HWND with
`SetWindowPos`/`SetWindowLongPtrW`/`ShowWindow` (`trel-platform-windows::window_style`),
and on macOS via the containing AppKit `NSWindow` (`trel-platform-macos::window_style`:
`setLevel:` / `orderFrontRegardless` / `orderOut:` / `hidesOnDeactivate`; per-window
skip-taskbar is `Unsupported` on macOS). `WindowConfig::hide_on_blur`/`flags()` and
`WindowFlags` record the request; `TrelView::set_window_flags`/`set_always_on_top`/
`set_skip_taskbar`/`set_hide_on_blur`/`set_window_visible`/`window_style` and the
matching `WindowManager` methods manage it at runtime. A GPUI activation observer hides
the window when it loses activation (and re-applies topmost/taskbar flags on
activation); hosts re-show a hidden window with `set_window_visible(true)`. Other
targets return `Unsupported`; the GPUI mock platform exposes no native handle and
returns `Unavailable`. Real GPUI-window flag behavior still needs desktop verification;
Win32 helpers are tested on a real hidden window in `trel-platform-windows` and the
macOS platform helpers have unit tests in `trel-platform-macos`.

## Accessibility and keyboard shortcuts

`TrelView` integrates with GPUI 0.3's built-in AccessKit support: when
`window.is_a11y_active()` it publishes one synthetic node per semantic node under the
root container (`a11y_synthetic_children`, stable hashed `NodeId`, mapped role,
label/value/description/state, previous-frame physical-pixel bounds) with each node's
`children` linked to its semantic children's synthetic ids. A semantic `Window` root
maps to the rendered root container, so only its direct semantic children become
top-level synthetic children; a non-`Window` root is emitted top-level so no node is
dropped.

`Window::on_a11y_action` listeners handle AccessKit Click/Focus/SetValue requests:
every action forwards an `ActionEvent` (with the value argument for SetValue/SetText);
`Focus` additionally moves native GPUI keyboard focus to the enabled/focusable node
using the renderer's focus handles/state; `SetValue`/`SetText` updates local renderer
state in addition: editable text roles replace the draft `EditBuffer` (caret at end,
IME mark cleared), notify GPUI text input/selection handlers and report
`TextChangeEvent` through `on_text_change`; Slider/Rating/Pagination/DatePicker/Calendar/
TimePicker/Combobox/ColorPicker/Carousel update their local preview and report
`on_value_change`; Checkbox/Radio/Switch update their local checked preview and report
`on_value_change`. The host-owned semantic tree is never mutated. Other value-bearing
roles keep the forwarded `ActionEvent.arg` for host handling.
`TrelView::handle_accessibility_action` exposes the same path for hosts/tests that
dispatch AccessKit actions directly. See `tests/a11y_integration.rs`. GPUI's platform
adapters handle macOS/Windows/Linux system bridging, but real VoiceOver/Narrator/NVDA/
Orca announcements and system action delivery remain a desktop QA boundary.
`accessibility::build_tree` / `build_tree_with_bounds` remain pure mapping helpers for
non-GPUI hosts (and `trel_platform_windows::UiaBridge` for Windows hosts not using
GPUI's adapter).

`shortcuts` provides a pure optional shortcut registry (`Shortcut`/`ShortcutModifiers`
parsing, deterministic first-match dispatch, conflict/duplicate helpers) installed on
`TrelView` with `set_shortcuts`/`bind_shortcut`/`set_on_shortcut`; callbacks receive
`ShortcutEvent { action_id, shortcut }` before built-in key handling.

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

All 94 roles have dedicated native renderers (`SUPPORTED_ROLES` / `RenderKind::for_role`):

| Area | Roles |
|---|---|
| Page skeleton & layout | `Window`, `Screen`, `Toolbar`, `Row`, `Stack`, `Grid`, `Wrap`, `Padding`, `Spacer`, `Scroll`, `Separator`, `Positioned`, `Scaffold` |
| Text & status | `Text`, `Heading`, `Status`, `Banner`, `Empty`, `RichText`, `CodeViewer`, `Statistic`, `Timeline`, `Breadcrumb` |
| Actions & inputs | `Button`, `IconButton`, `TextInput`, `Textarea`, `Search`, `NumberInput`, `MaskedInput`, `OtpInput`, `TagInput`, `Checkbox`, `Radio`, `Switch`, `Slider`, `Rating`, `ColorPicker`, `Chip`, `Upload` |
| Selection & navigation | `Combobox`, `MultiSelect`, `SegmentedButton`, `DatePicker`, `Calendar`, `TimePicker`, `Pagination`, `Carousel`, `TabList`, `Tab`, `TabPanel`, `AppBar`, `NavigationBar`, `NavigationRail`, `NavigationDrawer`, `TreeView`, `Stepper`, `ExpansionTile` |
| Display & media | `Tag`, `Avatar`, `Progress`, `Spinner`, `Skeleton`, `Card`, `Badge`, `Icon`, `Image`, `LoadingOverlay`, `RefreshIndicator`, `Chart`, `Heatmap`, `Map`, `WebView`, `Video`, `Canvas` |
| Data | `List`, `ListItem`, `Table`, `ColumnHeader`, `Cell`, `Scrollbar` |
| Overlays | `Dialog`, `Drawer`, `BottomSheet`, `ConfirmDialog`, `CommandPalette`, `Toast`, `Tooltip`, `PopupMenu`, `ContextMenu`, `Popover`, `HoverCard` |
| Forms | `Form`, `FormField` |

`RenderKind::Fallback` remains as a defensive generic dashed container for future
unknown/future roles, but no current `Role` maps to it; `fallback_roles()` is empty.
Use `is_supported(role)`, `supported_roles()` and `fallback_roles()` to inspect
coverage.

## Real GPUI headless GPU snapshots (Linux wgpu / macOS Metal)

Feature `gpu-snapshot` enables `src/gpu_snapshot.rs`, a real GPUI offscreen capture
path (not the CPU software fallback):

- Linux uses `gpui_platform::current_headless_renderer()` (`WgpuHeadlessRenderer`),
  `gpui::HeadlessAppContext` and a real `gpui_renderer_wgpu::CosmicTextSystem` (no
  display server and no GPUI X11/Wayland platform features required). macOS uses
  `MetalHeadlessRenderer` with the platform text system; creating that text system
  requires the main thread, so the example and the `harness = false` test run from
  `main`.
- `render_gpu_image(&tree, &options)` opens a headless `TrelView` window at a pinned
  `1.0` scale factor, draws frames through `Window::draw`, reads back the real RGBA
  image with `Window::render_to_image()`, and reuses the in-crate deterministic PNG
  encoder/SHA-256. `render_gpu_fixture`/`render_gpu_fixtures` run the same six
  fixtures as the software fallback (`dashboard_light`, `dashboard_dark`,
  `dashboard_custom_theme`, `form_states_light`, `chinese_text_light`,
  `app_shell_light`).
- `tests/gpu_snapshots.rs` (`harness = false`, skips with a message on Windows),
  `examples/gpu_snapshots.rs` and `tests/gpu_snapshots/README.md` manage real GPU
  golden PNGs + `manifest.txt`. `UPDATE_GPU_SNAPSHOTS=1` or `-- --update` renders
  twice, refuses to write on cross-run differences, writes the PNGs/manifest and
  verifies them; the default mode renders fresh and compares committed bytes/hashes.
  The test also asserts dimensions, non-flat output, light/dark/custom-theme
  differences and cross-run determinism.
- **Golden status/boundary**: no Linux/macOS GPU was available when this path was
  implemented, so `tests/gpu_snapshots/` intentionally contains only its README and
  no fabricated PNG/hash. The `native-render-linux-gpu` CI job (Ubuntu + Mesa
  lavapipe Vulkan + DejaVu/Noto CJK fonts) renders the first real Linux capture set,
  uploads it as `trel-gpu-snapshots-linux` for review/commit, and later verifies any
  committed `manifest.txt` byte-for-byte. Real GPU goldens are tied to the renderer,
  GPU driver and font versions of that environment and are not portable across
  GPUs/OSes. The macOS Metal branch has not been run in CI or locally.
- Windows has no `PlatformHeadlessRenderer` in GPUI 0.3.0:
  `gpu_snapshot::render_gpu_image` returns an explicit error rather than faking GPU
  output, and Windows CI keeps using the CPU software fallback below.

```sh
# Verify (or generate with UPDATE_GPU_SNAPSHOTS=1 / -- --update) on Linux/macOS:
cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked
cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked
cargo test -p trel-render-gpui --features gpu-snapshot --lib --locked
```

## Software fallback snapshots and interaction driver

`src/snapshot.rs` provides a deterministic, CPU-only **software fallback snapshot**
pipeline (not a GPUI scene or GPU frame capture; used on Windows CI and for
font-independent regression fixtures):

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
  `dashboard_custom_theme`, `form_states_light`, `chinese_text_light`,
  `app_shell_light`) with a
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

## Native showcase examples

Runnable full-window GPUI examples using the shadcn/ui Zinc baseline (light by default;
set `TREL_COLOR_SCHEME=dark` for dark mode):

```sh
cargo run -p trel-render-gpui --example dashboard --locked
cargo run -p trel-render-gpui --example settings --locked
cargo run -p trel-render-gpui --example tasks --locked
cargo run -p trel-render-gpui --example chat_workspace --locked
cargo run -p trel-render-gpui --example showcase --locked -- dashboard
cargo run -p trel-render-gpui --example showcase --locked -- assistant
```

The shared deterministic showcase trees live in `examples/support/showcase.rs`; the
chat recipes live in `trel_core::recipes::chat`. `tests/showcase_examples.rs` validates
all showcase trees with strict props/theme style checks and verifies shell/card/input/
table/composer geometry at `900x700`, `1180x820` and `1440x900` under the mock platform.
See `docs/GPUI_NATIVE_PARITY_PLAN.md` (local planning doc) for the W0-W7 parity roadmap.

`tests/runtime_integration.rs` wires a real `trel-runtime::Session` to `TrelView`
(`on_action`/`on_text_change` → queue → `Session::act` → `Session::tree()` →
`TrelView::set_tree`) and verifies button clicks, text edits and undo/redo on the mock
platform. `examples/session_counter.rs` is the runnable native version of the same
pattern.
`examples/async_host.rs` adds a background producer thread/channel feeding batched
`Session::signal_batch` updates. `examples/opencode_sse_host.rs` is the real async
host version: a tokio multi-thread runtime on a background thread runs a minimal
HTTP/1.1 SSE client (`examples/support/opencode_sse.rs`) against an OpenCode-style
`/event` stream (`TREL_SSE_URL`, default `http://127.0.0.1:4096/event`), parses and
maps `message.part.delta` / cumulative `message.part.updated` / completion / error
events into `SignalEvent`s over a bounded `tokio::sync::mpsc` channel, reconnects
with bounded exponential backoff and SSE `retry:` hints, and drains at most 64
events per ~16ms tick into `Session::signal_batch` (republishing `session.tree()`
after success or atomic rollback; `TrelView::set_tree` stays on the GPUI thread).
Only plain `http://` is supported (no TLS/hyper/reqwest). `examples/board_drag.rs`
demonstrates the 3-column kanban drag recipe; `examples/chat_stream.rs` streams
tokens into a 1000-message virtualized `List` + `RichText` chat. Matching tests live
in `tests/input_contracts.rs`, `tests/a11y_integration.rs`, `tests/board_drag.rs`,
`tests/chat_stream.rs`, and `tests/opencode_sse_host.rs` (SSE parser/mapping plus a
local `tokio::net::TcpListener` mock chunked/close-delimited SSE server feeding a
real `Session` + `TrelView`, including focused draft/IME preservation across
streamed `set_tree` updates and reconnect/resume).

## Known limits

- GPUI 0.3.0 provides no per-element `z-index` style hook (stacking follows element/overlay
  tree order); `NodeStyle::z_index` is resolved by `trel-theme` and emitted by HTML, while
  native hosts order overlays by tree placement. GPUI 0.3 `Background` supports two color
  stops, so multi-stop linear gradients use their first and last stop natively.
- GPUI 0.3.0 does not provide `PlatformHeadlessRenderer` on Windows, so there is no
  GPU/PNG pixel-snapshot test in this crate. Tests cover pure mapping/editing/overlay/
  scroll/drag/animation/shortcut/layout logic plus GPUI mock-platform layout/draw,
  clicks, keyboard dispatch, clipboard, focus traps, IME handler calls, wheel events,
  drag/drop, right-click context menus, hover/toast timers, submenus, chat folds,
  external file drops and persisted window state (`TestAppContext` /
  `VisualTestContext`) and the deterministic CPU software snapshot goldens (`snapshot`
  module, `examples/snapshots.rs`, `tests/snapshots/`) described above. Real OS IME
  candidate-window placement, real GPU pixels, interactive OLE drag-out and real desktop
  OS drag/drop are not exercised by mock tests; CPU Win32 hidden-window tests in
  `trel-platform-windows` cover window-style flags, OLE target registration/revocation,
  OLE data-object extraction and IME bounds validation.
- Text editing uses extended grapheme clusters (UAX #29 via `unicode-segmentation`) for
  caret/selection movement and deletion; display shaping/bidi/line breaking is handled
  by GPUI's platform text stack (verified on Windows DirectWrite), but the editor still
  lacks visual-order bidi caret navigation, explicit RTL paragraph direction/alignment
  selection, spellcheck/suggestions (disabled via `TextInputConfiguration`),
  multi-cursor and rich-text editing; IME composition uses GPUI's handler and real
  TSF/candidate UI remains host/platform-owned.
- Checkbox/Radio/Switch maintain local preview state for responsiveness and report
  `on_value_change` plus the declared action; `Combobox` cycles/selects a local option
  preview with value/action callbacks. The semantic tree is never mutated and a host
  tree update replaces local previews. `ExpansionTile`/`TreeView` local fold previews
  behave the same way.
- Virtualization uses estimated heights refined by layout probes after each frame;
  there is no pre-measurement pass and variable rows can shift slightly on first paint.
  Custom kinetic scroll is opt-in (`RenderOptions::kinetic_scroll(true)` / `
  kinetic-scroll` token); default virtual wheel handling remains direct clamped deltas
  and leaves trackpad momentum to GPUI/platform. Regular `Scroll` relies on GPUI's
  native overflow scrolling and shows a lightweight placeholder thumb rather than a
  full scrollbar geometry bridge.
- Drag-and-drop is pointer based within one window; structured payloads and
  `to_payload`/`to_host_event` conversions support single and optional selected-sibling
  multi-item drags, and `HostEvent::Drag` can be forwarded to hosts. Minimal Windows OLE
  drag-out helpers (`begin_file_drag`/`begin_text_drag`, plus GPUI-window wrappers in
  `native`) are provided and pure encoding/`IDataObject` tests pass, but interactive
  `DoDragDrop` and any real OS drag e2e require a desktop session and are not run in
  headless CI; the renderer does not auto-start OS drag-out from pointer drags.
  Windows OLE `IDropTarget` file drag-in is available through `ole::OleFileDropTarget`
  or `RenderOptions::ole_drop(true)` (auto registration on the GPUI HWND; note GPUI 0.3
  already owns an OLE target on real Windows windows, so auto-registration reports
  `AlreadyRegistered` and GPUI's `on_drop` path delivers files). Upload's OS file picker
  uses GPUI prompts and the external-drop callback; the renderer itself performs no
  file I/O.
- `Map`, `WebView`, `Video` and `Canvas` are honest safe placeholders: `WebView` and
  `Video` validate/display allowlisted URLs without loading frames/media/network, and
  `Map`/`Canvas` draw static frames. They are not real embedded/map/video backends.
- Accessibility uses GPUI's built-in AccessKit tree (`a11y_synthetic_children`) with
  hierarchical synthetic nodes (semantic parent/child links; `Window` root mapped to
  the rendered root container, non-`Window` root emitted top-level). Click/Focus/SetValue
  actions forward `ActionEvent`s and apply local Focus/SetValue effects (native GPUI
  focus, editable drafts plus `on_text_change`, value/toggle previews plus
  `on_value_change`); host tree mutation remains host-owned. The pure
  `accessibility::build_tree` mapper and Windows `UiaBridge` remain for hosts not using
  GPUI's adapter. Real screen-reader verification and system action delivery per OS
  (VoiceOver, Narrator/UIA, NVDA, Orca) remain a desktop QA boundary not exercised by
  GPUI mock-platform tests.
- HoverCard delay/leave grace and toast auto-dismiss use GPUI background timers; the
  leave grace default is zero unless `RenderOptions::hover_card_leave_delay` or
  `leave-delay=N` is set. Focus-driven HoverCard triggers remain limited to the
  attached/adjacent trigger; toast hover pauses the timed countdown. Cascading menus
  support nested hover/click submenus (up to 3 levels) and keyboard roving/activation
  into open submenus plus prefix typeahead; deeper-than-3-level cascades are not
  rendered.
- `WindowConfig` `always_on_top`/`skip_taskbar`/`hide_on_blur` are applied on Windows
  through real Win32 calls on the GPUI window HWND; non-Windows returns `Unsupported`
  and the GPUI mock platform has no HWND (`Unavailable`). The Win32 helpers themselves are
  tested against a hidden window, but real GPUI-window z-order/taskbar/hide-on-blur
  behavior is a desktop-only verification boundary. Window state JSON persistence exists
  and `WindowManager::install_close_autosave` saves on `on_window_should_close`; hosts
  that close windows outside managed handles or need periodic autosave during resize
  still call `save_state` themselves. `position` is top-left logical pixels and may need
  host clamping to visible monitor bounds.
- `[css]` custom variables and `[component.<key>]` overrides, plus remote/bundled font
  asset loading, remain HTML-only/host-provided boundaries; only the typed theme tokens
  and platform font resolution (hosts may register custom font assets with GPUI) are
  used natively. No font files are bundled or downloaded.
- GPUI 0.3.0 tracks the latest stable Rust; its dependency graph currently requires
  Rust 1.100, newer than the workspace's 1.85 MSRV, so this crate is excluded from the
  workspace MSRV job.
