# `trel-render-wgpu`

Self-hosted native renderer for Trel semantic trees using:

- `wgpu` for GPU painting and offscreen readback
- `taffy` for layout
- `cosmic-text` for shaping, CJK fallback, measurement and glyph rasterization
- `winit` for the window/event/IME shell
- `accesskit` + `accesskit_winit` for accessibility projection

This crate does **not** depend on GPUI. It implements the M0–M3 **core slice** of
`docs/NATIVE_WGPU_RENDERER_PLAN.md` (remaining M2–M4 gaps are listed below); HTML
preview and the existing GPUI renderer remain intact.

## Run

```sh
# Run tests (real GPU skip-gracefully when no adapter is available)
cargo test -p trel-render-wgpu --locked

# Render all fixtures light+dark to PNG with real wgpu offscreen
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-fixtures

# Render all 94-role parity sheets light+dark to PNG
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-roles --roles

# Same-tree HTML vs wgpu 2x comparison export (PNG + HTML + side-by-side index)
cargo run -p trel-render-wgpu --example compare --locked -- target/trel-wgpu-compare

# 94-role parity: strict props/styles, layout, scene markers, sheets, HTML contract
cargo test -p trel-render-wgpu --test role_parity --locked
cargo test -p trel-render-wgpu --test role_interactions --locked
cargo test -p trel-render-wgpu --test html_contract --locked
cargo test -p trel-render-wgpu --test role_goldens --locked

# Interactive 94-role gallery application (search/categories/tabs/overlays)
cargo run -p trel-render-wgpu --example gallery --locked
cargo run -p trel-render-wgpu --example gallery --locked -- --snapshot gallery.png

# Launch the native winit window (dashboard by default)
cargo run -p trel-render-wgpu --example showcase --locked
TREL_COLOR_SCHEME=dark cargo run -p trel-render-wgpu --example showcase --locked
cargo run -p trel-render-wgpu --example showcase --locked -- --fixture chat_workspace --snapshot chat.png
cargo run -p trel-render-wgpu --example showcase --locked -- --list

# Timing smoke test
cargo run --release -p trel-render-wgpu --example bench --locked
```

Golden snapshots are platform-specific because font rasterization differs per
OS. Current checked-in goldens are under `tests/snapshots/macos/`; macOS
requires those checked-in files, while Linux/Windows verify real GPU ink and
compare platform goldens only when present. Set `TREL_REQUIRE_GPU=1` to fail
instead of skipping when no wgpu adapter is available (CI sets it on all OSes).
Regenerate after reviewing the diff:

```sh
UPDATE_SNAPSHOTS=1 cargo test -p trel-render-wgpu --test gpu_goldens --locked
UPDATE_SNAPSHOTS=1 cargo test -p trel-render-wgpu --test role_goldens --locked
```

## Architecture

```text
SemanticTree + WgpuTheme (CompiledStyle via trel-theme)
  ├─ tree::TreeReconciler       stable Node.id fingerprints / dirty stats
  ├─ layout::LayoutEngine       Taffy flex/grid/absolute/scroll + text measure
  ├─ text::TextEngine           cosmic-text shaping + SwashCache raster cache
  ├─ icons::render_icon         embedded Lucide-style SVG icons, SVG raster cache
  ├─ scene::SceneBuilder        role-specific visuals, per-corner radii, multi-stop gradients,
  │                             multi-layer shadows, focus rings, clips, z-index
  ├─ paint::WgpuRenderer        rounded-rect/text/image pipelines, surface or offscreen PNG
  ├─ motion::MotionController   eased hover/press/focus transitions + overlay fade-in
  ├─ input::InputState          hit-test, hover/press/focus, edits/IME, scroll
  ├─ a11y::AccessibilityTree    AccessKit projection with stable FNV node ids
  ├─ renderer::NativeRenderer   stateful integration + scene/a11y helpers
  └─ platform::run              winit ApplicationHandler + accesskit_winit adapter
```

The interactive gallery application lives in `src/gallery.rs` +
`examples/gallery.rs`: it uses all 94 roles across inline sample cards and
open-on-demand overlay demos, with category sidebar/tabs, live search
(`SetText`), sample value/checkbox/tag toggles, overlay open/close via
`run_dynamic`, and an offscreen `--snapshot` mode. `run_dynamic` lets a host
rebuild the semantic tree from `ActionEvent`s while preserving renderer-local
drafts/motion/IME/accessibility.

Fixtures (`snapshot.rs`): the primary `dashboard_light`, `form_states`, and
`chat_workspace` (using `trel_core::recipes::chat`) fixtures plus
`role_sample_node(role)`, `role_sample_tree(role)`, and `role_sheets()`. Role
samples cover all 94 roles; `role_sheets()` returns 12 sheet fixtures:
`roles_core`, `roles_core_2`, `roles_overlay` (anchored overlays + Toast), six
modal overlay preview fixtures (`roles_overlay_dialog`,
`roles_overlay_confirm_dialog`, `roles_overlay_drawer`,
`roles_overlay_bottom_sheet`, `roles_overlay_command_palette`,
`roles_overlay_loading_overlay`), `roles_form`, `roles_data`, and
`roles_placeholders`. Each sheet includes the default sample plus compact state
previews where the role schema supports them (hovered / selected or checked /
focused / disabled, capped at three).

## Current status (plan mapping)

This is a working M0–M3 core slice with the 94-role parity closure implemented
against `Role::ALL` (see `role_matrix.rs` and
`docs/WGPU_94_ROLE_PARITY_PLAN.md`), still subject to the documented placeholder
and pixel-parity boundaries below.

| Plan item | Status |
|---|---|
| M0 spike | Done: real wgpu window/offscreen path, Taffy boxes, cosmic-text ASCII/CJK, PNG readback, release benchmark. Parley-vs-cosmic-text comparison spike was not run (cosmic-text chosen for this iteration). |
| M1 static closure | 94/94 roles covered: `role_matrix` records 49 Core / 12 Overlay / 13 Form / 16 Data / 4 Placeholder with 90 dedicated role implementations and 4 explicit safe placeholders; deterministic role samples pass strict prop and style validation; layout + scene tests run light/dark at 900×700 and 360×700; per-role structural marker table covers all 94 samples; 12 role sheets rendered in light/dark (24 images) as real GPU goldens; HTML contract covers all 94 role sample trees with no diagnostics fallback; primary 3 fixtures + 6 goldens retained. Full HTML computed-box/pixel parity is not claimed. |
| M2 interaction | Broad coverage: scroll-aware hit-test, pointer/hover/press/click, painted hover/pressed/focus overlays with eased motion, focus/Tab, edits/selection math, IME preedit/commit, wheel propagation, scroll translation + clip, Scrollbar drag/track-click scrolling, Calendar/TreeView/Carousel/picker keyboard interactions, Upload `FileDropped` action routing, CodeViewer/RichText internal scrolling, overlay placement/scrim/z-order with modal focus trap, Escape/outside dismiss and focus restore, renderer-local caret/selection/preedit overlays, clipboard copy/cut/paste, hover/focus tooltip visibility, virtualized layout metrics. Real-device IME/screen-reader QA remains pending. |
| M3 accessibility/platform | Core done / partial: winit shell, HiDPI conversion, IME enable/cursor area, AccessKit tree/stable ids/action mapping/`accesskit_winit` adapter, draft/focus/scroll/clip bounds, 60fps animation loop only while motion is active. Real screen-reader and per-OS IME QA remain pending. |
| M4 polish | 94-role visuals closed with dedicated anatomy for controls, overlays, pickers, data/rich content (chart paths, Markdown blocks, code syntax/diff, heatmap, timeline/tree/table, local image decode) and explicit safe placeholders for embedded/media roles. Bundled Geist/Geist Mono, SVG icons, per-corner radii, 4-stop gradients, multi-layer shadows, focus rings, state motion and same-tree 2x HTML comparison remain. Remaining limits are listed below. |

### Review-hardened behavior

The first-round adversarial review findings are addressed in code/tests:

- HiDPI pointer and wheel coordinates convert physical→logical.
- IME is enabled for editable focus, cursor area follows layout, preedit
  (including empty cancel) is shown via the effective tree, and focus changes
  clear composition.
- Renderer-local hover/pressed/focus state is applied to resolved styles for
  layout/scene/accessibility; edits and preedit are measured and exposed to
  layout/a11y; drafts reconverge when the host accepts/rejects/removes values.
- Scroll-aware hit-testing/caret coordinates, wheel propagation past
  non-scrolling nodes, List max-height/overflow clipping, offscreen paint
  culling, inherited/group opacity, and Tooltip-child exclusion are tested.
- AccessKit actions ignore disabled nodes; tree remap preserves metadata;
  scrolled/clipped nodes expose translated/clamped physical bounds.
- Offscreen/text targets validate device limits; surface Outdated/Lost retries
  reconfigure; winit window instances pass a display handle for GLES/Wayland.
- Non-macOS golden tests verify real GPU ink without requiring missing platform
  goldens (macOS requires its checked-in goldens); `TREL_REQUIRE_GPU` turns a
  missing adapter into a hard failure and CI sets it on all matrix OSes.
- Role parity tests assert a structural marker for every one of the 94 roles,
  state-preview scene differences for applicable roles, action/focus/scroll or
  overlay effects for interactive roles, and focused integration interactions
  for Scrollbar/Calendar/TreeView/Carousel/pickers/Upload/Pagination/
  Breadcrumb/Stepper.

### Deliberate decisions / known limits

- **Fonts**: Geist Regular/Italic/Medium/SemiBold/Bold and Geist Mono Regular/Medium
  are bundled under `assets/fonts/` (SIL OFL, see `LICENSE.txt`) and loaded before
  host system fonts for CJK fallback. Fallback diagnostics remain available via
  `TextEngine::fallback_report()`.
- **Gradients**: up to 4 stops render exactly; >4 stops are deterministically
  resampled to 4 points in linear space.
- **Shadows**: multiple non-inset CSS layers are rendered; `inset` and malformed
  layer syntax are skipped. Soft shadows are approximate blurred rectangles.
- **Radii**: all four corners are respected by the wgpu shader.
- **Icons**: embedded Lucide-style SVG set (search, inbox, upload, x, check,
  chevrons, settings, plus, send, arrow-up, more, bell, moon, sun, home, folder,
  file, file-text, terminal, message-square, user, users, code, git-branch, play,
  pause, square, circle, loader, alert-circle, info, trash, edit, copy,
  refresh-cw, star, heart, external-link, aliases) rendered with `resvg` and
  cached. Unknown icon names fall back to glyphs/none.
- **Role visuals**: all 94 roles have dedicated scene/anatomy or an explicit safe
  placeholder: 90 implemented roles cover layout/controls/text, overlays/menus,
  forms/pickers, data/rich content (Table/TreeView/Timeline/Carousel/Statistic/
  Heatmap/Chart/CodeViewer/RichText/Image/Scrollbar/Breadcrumb/Pagination/
  Stepper), and the 4 placeholder roles are `Map`, `WebView`, `Video`, `Canvas`.
  `Canvas` paints a deterministic demo grid/path; arbitrary host draw callbacks
  are not wired into `SceneBuilder`.
- **HTML baseline alignment**: core role defaults and scene anatomy follow the
  shadcn HTML baseline where practical: 15px/600 headings, 13.5px secondary body
  text, uppercase mono `Status` with leading mark, label/value + 6px-track
  `Progress`, underline tabs, outlined default `IconButton`, compact badges and
  34px bordered avatars, card titles, two-line `ListItem` descriptions, and
  selected/unselected navigation items. Collapsed `ExpansionTile`/`TreeView`
  rows hide descendant layout/paint; complex `List` content (for example chat
  messages) stays in normal flow instead of fixed-row virtualization.
  Form controls follow the HTML `.field` anatomy (external label/hint/error row
  above the 36px input with shadow and search icon), choice controls render the
  full label/description row around 20×20/40×24 controls with switch knob motion
  styling, TabPanel visibility follows `selected`, and AppBar/Navigation
  containers paint their HTML titles, borders, radii and spacing. Continuous
  motion covers spinner ring rotation (800ms), skeleton shimmer (1.4s) and
  refresh indicators with live labels.
  FormField now reserves real flow rows for label/hint/error instead of
  overlaying children; SegmentedButton renders the HTML subtle container and
  30px segment pills; OTP input is a single mono 13px/0.35em field with digit
  filtering and caret navigation; Slider renders its label/output head, filled
  track and thumb; DatePicker/Calendar render the 280px calendar card with
  Monday-start grid, prev/next nav arrows, selected day and footer.
  Overlay roles now match the HTML flow anatomy: Dialog/ConfirmDialog have
  eyebrow/title/body/footer partitioning with right-aligned primary/secondary
  buttons, Drawer has head/body rows and left/right border-shadow variants,
  BottomSheet has title/subtitle/body rows and respects `expanded=false`;
  Popover/HoverCard render title/description without a side arrow, menu rows
  are transparent 13px items with mono meta, CommandPalette paints its 36px
  input and list rows, Toast has the 6px dot/halo, divider and
  `click to dismiss` hint, and LoadingOverlay is an inline subtle status panel
  with the animated spinner instead of a modal scrim. Default Button follows
  the HTML primary/secondary heuristic (`save`/`create`/`new` primary, others
  secondary subtle). Form controls now match the HTML `.field`/control anatomy: MultiSelect
  switches between the subtle bordered checkbox-list container (`expanded` is
  not false, with `No options` empty state) and the 36px trigger summary with
  chevron (`expanded=false`, hiding option children); TagInput renders pill
  24px chips with 16px remove targets plus the 36px auto-width input field
  (comma/Enter commits normalized deduped tags, Backspace pops the last chip,
  remove x emits the remaining list); MaskedInput is left-aligned mono 13px
  with the `XXXX-XXXX` placeholder and HTML `applyMask` live formatting
  (`X` alnum, `9` digit, `A` alpha, uppercase conversion, caret preservation);
  Upload is an auto-height subtle dashed panel with 22px icon, 13.5px title,
  12px helper copy, inline action children row and basename summary on drop.
  Data controls now follow the HTML anatomy: Table draws its 1px border/radius
  and aligned column tracks (headers wrap as a row, rows/cells share the same
  column widths, hidden columns collapse, row hover/selected backgrounds and
  the selected 2px inset bar, bottom row dividers, 13px/500 headers with dual
  sort triangles driven by `value=asc|desc`, mono 12.5px date/due cells and
  editable Cell draft editing with Enter commit/Escape cancel); Breadcrumb
  renders borderless 12.5px text links with `/` separators and current weight
  500; Pagination paints 30x30 canvas buttons with mono labels, current solid
  state and `prev`/page/`next` pointer args; Stepper is vertical with 24px
  numbered/done markers, check icon on completed steps, title/description text
  and no connectors; Calendar/DatePicker use the exact 16px card with 28px nav
  buttons, blank-padded Monday grids, 30px day cells, 11.5px mono numbers and
  uppercase footer, with day/prev/next pointer hit targets; Rating uses 28px
  star buttons with strict `index <= value` activation and per-star pointer
  args. CommandPalette auto-focuses its local search draft (Ctrl/Cmd+K also
  focuses it), filters Button children by case-insensitive label substring,
  highlights/cycles matches with ArrowUp/Down/Home/End, activates with Enter,
  and resets the query on Escape instead of closing. Modals auto-focus their
  first editable control (ConfirmDialog prefers its primary button;
  CommandPalette focuses its input) and restore the previous trigger focus
  when a host update closes the modal. Remaining visual differences are mostly
  CSS-only effects (backdrop blur), component-specific rich recipes,
  per-day/nav/menu keyboard roving focus, modal background inert/aria-hidden
  and scroll-lock, and exact per-role focus-ring/inset-shadow parity.
- **Media limits**: `Image` loads only local relative raster images when
  `SceneOptions.allow_local_images` + `asset_root` are explicitly configured;
  remote URLs, `data:` sources and traversal/unsafe paths fall back to the
  labelled placeholder with no network access. `WebView` is a static labelled
  placeholder (no embedded browser, no URL fetch); `Map` is an offline stylized
  map placeholder; `Video` is a poster/play/duration placeholder with no decode,
  autoplay or network. `Chart` supports line/area/bar/pie/donut from CSV values.
- **Text**: cosmic-text shaping/CJK, alignment, underline, transform,
  ellipsis/clamp truncation; single-line controls are vertically centered.
- **Motion**: hover/press/focus colors/borders/opacity ease over 180ms;
  overlay entrances follow HTML role timings: Dialog/ConfirmDialog/Popover/
  HoverCard/CommandPalette fade in over 160ms, BottomSheet slides up 12px over
  200ms and Toast slides up 12px over 180ms (children fade with their surface);
  Drawer/menus/tooltips have no entrance animation. `reduced_motion`
  (`NativeRenderer::set_reduced_motion` / `RenderOptions.reduced_motion`)
  snaps all transitions and stops continuous spinner/skeleton animation,
  matching `prefers-reduced-motion: reduce`. `:focus-visible` semantics are
  tracked: pointer focus on buttons/rows/list items suppresses focus borders,
  halos and rings, while keyboard focus enables them (text-entry controls keep
  their focus border on pointer click). Headless snapshots stay
  static/immediate; the winit window runs 60fps redraw only while a transition
  is active.
- **Editing**: renderer-local drafts/preedit are shown in layout/scene/a11y without
  mutating the host tree; hosts receive `SetText` events. Focused editors paint
  caret/selection/IME composition-underline overlays; copy/cut/paste/select-all
  use an internal clipboard with best-effort OS `arboard` mirroring. Upload
  handles focus/click and `InputEvent::FileDropped` (emits the declared
  `Drag`/`Click` action with the basename summary and highlights the drop target)
  but does not perform network upload transport; winit OS file-drop event
  wiring and platform candidate-window positioning still need desktop QA/host
  wiring.
- **List virtualization**: `List`/`Table`/`TreeView` use fixed-height windowed
  layout (visible rows + overscan; spacers/absolute model positions; scroll
  extent via `VirtualMetrics`) when more than 32 children or `virtual`/`item-h`
  tokens are present. Dynamic per-row height caching is not implemented yet.
- **Overlays**: overlay roles are measured against the viewport, placed with
  anchoring/flip/clamp, z-ordered (descendants inherit the overlay layer and
  nested overlays stack above hosts) and given modal scrims; input routes
  Escape / outside dismissal to the top modal or dismissable overlay, traps
  focus within modals and restores focus; Tooltip bubbles only paint while
  their trigger is hovered or focused. BottomSheet/ConfirmDialog/PopupMenu/
  ContextMenu hide when `expanded=false`; LoadingOverlay is inline flow
  content. DatePicker/Calendar render the 280px widget directly and route
  pointer clicks on days/prev/next to declared actions with ISO args; Rating
  routes per-star clicks and Home/End/arrow navigation with index args;
  Pagination routes prev/page/next clicks with page args; editable Table cells
  open a renderer-local draft (Enter commits, Escape cancels). MultiSelect
  trigger mode exists only via host `expanded=false` state; TagInput commits
  through SetText while its pending text stays renderer-local; Upload emits
  dropped basenames and does not open a native file picker or paint the
  selected-file summary inline. TimePicker/ColorPicker/Combobox/MultiSelect
  do not synthesize popup contents themselves: the host tree supplies the
  time/palette/listbox overlay and keyboard activation/option navigation emits
  declared actions. CommandPalette keeps a renderer-local query draft (Escape
  resets it), auto-focuses on open, and activates the highlighted command on
  Enter; modals auto-focus their first editable control or primary action and
  restore trigger focus when closed by a host tree update. Background
  inert/aria-hidden and host scroll-lock hooks, per-day/calendar roving focus,
  hover-delay timers, pointer-anchor placement for context menus and carousel
  autoplay still depend on the host loop; TreeView has no type-ahead search
  and Stepper only navigates through declared child actions.
- **Scrollbar**: visual track/thumb, wheel/PageUp/Down scrolling and direct
  pointer thumb dragging/track click are wired into `InputState` (mapping to
  the enclosing scrollable node's offset); disabled scrollbars ignore input.
- **Canvas**: emits deterministic grid/path demo content and exposes
  `SceneCommand::Path(PathCommand)` plus `content::path_command` for hosts;
  arbitrary per-node host draw callbacks are not called from `SceneBuilder` yet.
- **Platform drag/drop + multi-window**: winit single-window shell maps OS
  `WindowEvent::DroppedFile` to `InputEvent::FileDropped`, which `InputState`
  routes to Upload actions; end-to-end desktop drag/drop QA, multi-window state
  persistence and platform tray/notifications reuse of `trel-platform-*` remain
  follow-up.
- **Cross-platform CI**: workspace tests run on Linux/macOS/Windows; the
  `native-render-wgpu` job runs on Ubuntu (lavapipe software Vulkan), macOS
  (Metal) and Windows with `TREL_REQUIRE_GPU=1`, so real wgpu offscreen
  rendering/ink checks cannot skip. macOS goldens are checked in and required;
  Linux/Windows verify ink and compare platform goldens when present (their
  platform goldens still need generation/commit). Real screen-reader/IME
  candidate testing remains a manual QA checklist.
- **Platform shell**: `run()` hosts a static tree; dynamic hosts should drive
  `NativeRenderer` + `WgpuRenderer` directly or rebuild their tree around action
  callbacks. Surface errors do not busy-loop redraws.
- **MSRV**: this crate declares `rust-version = "1.89"` isolated from the
  workspace 1.85 MSRV job like GPUI.

## Benchmark notes

Local macOS release build (`examples/bench`, dashboard fixture 960×680, 1x,
including GPU→CPU readback):

- renderer/device init: ~156 ms cold (varies with shader/font cache warmup)
- first frame: ~0.5 s cold (Metal first submit/pipeline warmup + first text
  rasterization); warm frame build+scene+paint+readback: ~6-7 ms average over
  20 frames after measure/raster cache hits (offscreen readback dominates).
- Text raster images/measurements are cached in `TextEngine`; font family
  availability is cached and queried through the immutable font database so
  cosmic-text's font-match cache is not invalidated per shaped run. Dev
  profiles optimize the crate, theme and text/SVG dependencies so debug
  examples stay interactive too.
- `WgpuRenderer` batches all small text/icon/path quads through one persistent
  2048×2048 atlas texture (`PaintStats` hit/miss counters), with per-vertex
  clip rectangles so consecutive textured draws merge into one draw call.
  Oversized images/labels fall back to a bounded standalone texture cache
  (64 MiB LRU cap) instead of being dropped. Tall text boxes rasterize only
  their measured content height to avoid transparent full-panel textures.
- Gallery page switches (gallery with 6 cards/page, cold text caches) average
  ~6 ms scene build + ~8 ms offscreen paint+readback at 1440×920@1x; steady
  frames are ~6 ms including readback. These are local smoke numbers; the full
  §8.5 matrix (10k/100k list scroll, streaming tokens, IME latency) remains to
  be recorded.

## Not implemented yet (next steps)

- Parley spike comparison; additional script/CJK font assets beyond system fallback.
- Remote/network media or embedded browser/map/video decoding, SVG images in
  `Image`, arbitrary host Canvas draw callbacks, richer chart types, and
  pixel-exact HTML parity for all 94 roles.
- Host-synthesized popup contents for DatePicker/TimePicker/ColorPicker and
  Combobox/MultiSelect beyond declared actions; Carousel autoplay, TreeView
  type-ahead, and built-in Stepper navigation.
- Large-scale windowed List/Table/TreeView performance hardening and benchmark
  matrix; offscreen culling/virtual metrics exist but full 10k/100k parity
  benchmarks are follow-up; virtualization remains fixed-row-height.
- End-to-end desktop file-drop QA (winit `DroppedFile` → `InputEvent::FileDropped`
  → Upload action path exists); Upload network transport is intentionally out of
  scope.
- More animation types (Tooltip 150ms opacity/transform transition, stagger/list
  enter) and OS media-query wiring beyond the explicit `reduced_motion` option.
- Real-device screen-reader/IME QA and Linux/Windows role golden
  generation/commit (checked-in goldens are macOS; other platforms verify real
  GPU ink and compare goldens when present).
- Full HTML computed-box contract matrix and §8.5 benchmark matrix beyond the
  dashboard smoke benchmark.
