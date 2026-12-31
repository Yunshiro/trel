//! Public native-window entry points and the root GPUI view.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    prelude::*, px, size, App, AppContext, Bounds, Context, FontStyle, Pixels, Render, Task,
    Window, WindowBounds, WindowHandle, WindowOptions,
};
use trel_core::SemanticTree;
use trel_theme::Theme;

use crate::components::{
    stateful, ActionCallback, ActionEvent, DragCallback, FilesDroppedCallback, HostEventCallback,
    TextChangeCallback, TextChangeEvent, ToastDismissCallback, ValueChangeCallback,
};
use crate::drag::DEFAULT_DRAG_THRESHOLD;
use crate::fonts::{self, FontAsset, FontError, FontRegistration};
use crate::ole::{classify_registration_error, OleDropQueue, OleDropStatus, OleFileDropTarget};
use crate::state::ViewState;
use crate::theme::{ColorScheme, ResolvedTheme};
use crate::virtual_scroll::{VirtualRenderStats, VirtualScrollOptions};
use crate::windows::WindowFlags;
use trel_platform_windows::{PlatformError, WindowStyleState};

/// Options for opening a native Trel window.
#[derive(Clone)]
pub struct RenderOptions {
    /// Window title. Defaults to the semantic root label, then `"Trel"`.
    pub title: Option<String>,
    /// Initial window width in logical pixels.
    pub width: f32,
    /// Initial window height in logical pixels.
    pub height: f32,
    /// Source theme parsed from TOML or built in. Defaults to the built-in
    /// shadcn/ui Zinc theme (`Theme::shadcn_zinc`).
    pub theme: Theme,
    /// Selects the light or dark token set from `theme`.
    pub color_scheme: ColorScheme,
    /// Optional callback receiving semantic actions triggered by clicks or keys.
    pub on_action: Option<ActionCallback>,
    /// Optional callback receiving native text draft updates from inputs.
    pub on_text_change: Option<TextChangeCallback>,
    /// Optional callback receiving value changes from range/date/pagination controls.
    pub on_value_change: Option<ValueChangeCallback>,
    /// Optional callback receiving structured drag-drop events.
    pub on_drag_drop: Option<DragCallback>,
    /// Optional callback receiving structured core `HostEvent`s forwarded by
    /// the renderer (completed drags as `HostEvent::Drag { phase: Drop }`).
    pub on_host_event: Option<HostEventCallback>,
    /// Optional callback when a locally auto-dismissed toast expires.
    pub on_toast_dismiss: Option<ToastDismissCallback>,
    /// Optional callback when OS files are dropped onto the window.
    pub on_files_dropped: Option<FilesDroppedCallback>,
    /// Opt in to loading local image files through GPUI's asset cache.
    /// Remote URLs and data URIs always render the alt-text placeholder.
    pub allow_local_images: bool,
    /// Force reduced-motion behavior (also honors GPUI `App::reduce_motion`).
    pub reduced_motion: bool,
    /// When true, Enter/Return in a text input emits `Action::Press` (or
    /// `Action::Click` when only Click is declared) with `ActionEvent.arg = None`
    /// instead of blurring the single-line input. `Textarea` submits on plain
    /// Enter and inserts a newline on Shift+Enter; Cmd/Ctrl+Enter submits in
    /// both. Enter during IME composition is never treated as submit.
    pub submit_on_enter: bool,
    /// Windowed list/table configuration.
    pub virtual_scroll: VirtualScrollOptions,
    /// Pointer travel before a press becomes a drag, in logical pixels.
    pub drag_threshold: f32,
    /// Default delay before a HoverCard shows (`delay=N` on the node overrides it).
    pub hover_card_delay: Duration,
    /// Grace period before a hovered HoverCard hides after the pointer leaves
    /// its trigger (`leave-delay=N` on the card overrides it). Zero keeps the
    /// historical immediate-hide behavior.
    pub hover_card_leave_delay: Duration,
    /// Default toast auto-dismiss timeout; `None` leaves toast timing fully to
    /// the host unless a toast carries `timeout=N` (milliseconds).
    pub toast_auto_dismiss: Option<Duration>,
    /// Opt in to auto-registering a Windows OLE `IDropTarget` on the GPUI
    /// window's HWND (when exposed via `raw-window-handle`) and draining dropped
    /// paths into [`TrelView::handle_external_files`]. Disabled by default.
    /// GPUI 0.3 already registers its own OLE target on real Windows windows;
    /// in that case the renderer records `AlreadyRegistered` and keeps using
    /// GPUI's `on_drop` path.
    pub ole_drop: bool,
    /// Local `.ttf`/`.otf`/`.ttc` font files registered into GPUI before a
    /// window opens. No network downloads or bundled font assets are involved.
    pub font_files: Vec<std::path::PathBuf>,
    /// Local directories scanned (non-recursively) for allowed font files.
    pub font_dirs: Vec<std::path::PathBuf>,
    /// In-memory font assets created with [`crate::font_from_bytes`].
    pub font_assets: Vec<FontAsset>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            title: None,
            width: 960.0,
            height: 640.0,
            theme: Theme::shadcn_zinc(),
            color_scheme: ColorScheme::Light,
            on_action: None,
            on_text_change: None,
            on_value_change: None,
            on_drag_drop: None,
            on_host_event: None,
            on_toast_dismiss: None,
            on_files_dropped: None,
            allow_local_images: false,
            reduced_motion: false,
            submit_on_enter: false,
            virtual_scroll: VirtualScrollOptions::default(),
            drag_threshold: DEFAULT_DRAG_THRESHOLD,
            hover_card_delay: Duration::from_millis(300),
            hover_card_leave_delay: Duration::ZERO,
            toast_auto_dismiss: None,
            ole_drop: false,
            font_files: Vec::new(),
            font_dirs: Vec::new(),
            font_assets: Vec::new(),
        }
    }
}

impl RenderOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    pub fn color_scheme(mut self, scheme: ColorScheme) -> Self {
        self.color_scheme = scheme;
        self
    }

    pub fn on_action(mut self, callback: impl Fn(ActionEvent) + 'static) -> Self {
        self.on_action = Some(Rc::new(callback));
        self
    }

    /// Registers the callback that receives editable input text changes.
    ///
    /// The renderer never mutates the semantic tree itself: apply the new text
    /// to your model and call [`TrelView::set_tree`] to push it back.
    pub fn on_text_change(mut self, callback: impl Fn(TextChangeEvent) + 'static) -> Self {
        self.on_text_change = Some(Rc::new(callback));
        self
    }

    /// Registers the callback receiving value changes from slider, pagination
    /// and date-picker controls.
    pub fn on_value_change(mut self, callback: impl Fn(crate::ValueChangeEvent) + 'static) -> Self {
        self.on_value_change = Some(Rc::new(callback));
        self
    }

    /// Registers the callback receiving structured drag-and-drop events.
    pub fn on_drag_drop(mut self, callback: impl Fn(crate::DragDropEvent) + 'static) -> Self {
        self.on_drag_drop = Some(Rc::new(callback));
        self
    }

    /// Registers a callback receiving core `HostEvent`s forwarded by the
    /// renderer (completed drags are delivered as `HostEvent::Drag` with
    /// `phase: Drop` and a populated `DragPayload`, including optional
    /// multi-selection ids).
    pub fn on_host_event(mut self, callback: impl Fn(trel_core::HostEvent) + 'static) -> Self {
        self.on_host_event = Some(Rc::new(callback));
        self
    }

    /// Alias for [`Self::on_host_event`] focused on drag/drop bridging.
    pub fn forward_drag_drop_to_host_event(
        self,
        callback: impl Fn(trel_core::HostEvent) + 'static,
    ) -> Self {
        self.on_host_event(callback)
    }

    /// Registers the callback invoked when a timed toast auto-dismisses.
    pub fn on_toast_dismiss(
        mut self,
        callback: impl Fn(crate::ToastDismissEvent) + 'static,
    ) -> Self {
        self.on_toast_dismiss = Some(Rc::new(callback));
        self
    }

    /// Registers the callback invoked when OS files are dropped on the window.
    pub fn on_files_dropped(
        mut self,
        callback: impl Fn(crate::FilesDroppedEvent) + 'static,
    ) -> Self {
        self.on_files_dropped = Some(Rc::new(callback));
        self
    }

    /// Allows `Image` nodes with local file paths to be loaded (and cached)
    /// through GPUI's asset system. Defaults to `false`.
    pub fn allow_local_images(mut self, allow: bool) -> Self {
        self.allow_local_images = allow;
        self
    }

    /// Forces reduced motion (animations resolve immediately to end state).
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    /// Enables Enter-to-submit semantics for text inputs (see
    /// [`Self::submit_on_enter`]). Off by default to preserve historical
    /// blur-on-Enter / newline behavior.
    pub fn submit_on_enter(mut self, enabled: bool) -> Self {
        self.submit_on_enter = enabled;
        self
    }

    /// Configures virtualized list/table windowing.
    pub fn virtual_scroll(mut self, options: VirtualScrollOptions) -> Self {
        self.virtual_scroll = options;
        self
    }

    /// Opt into renderer-owned kinetic inertial scrolling for virtualized
    /// list/table wheel input (disabled by default).
    pub fn kinetic_scroll(mut self, enabled: bool) -> Self {
        self.virtual_scroll.kinetic_scroll = enabled;
        self
    }

    /// Configures drag start threshold in logical pixels.
    pub fn drag_threshold(mut self, threshold: f32) -> Self {
        self.drag_threshold = if threshold.is_finite() && threshold > 0.0 {
            threshold
        } else {
            DEFAULT_DRAG_THRESHOLD
        };
        self
    }

    /// Configures the default HoverCard show delay.
    pub fn hover_card_delay(mut self, delay: Duration) -> Self {
        self.hover_card_delay = delay;
        self
    }

    /// Configures the default HoverCard hide grace period after leaving.
    pub fn hover_card_leave_delay(mut self, delay: Duration) -> Self {
        self.hover_card_leave_delay = delay;
        self
    }

    /// Configures a default toast auto-dismiss timeout.
    pub fn toast_auto_dismiss(mut self, timeout: Option<Duration>) -> Self {
        self.toast_auto_dismiss = timeout;
        self
    }

    /// Opts into automatic Windows OLE file-drop target registration on the
    /// window HWND (when available) with automatic drain into
    /// [`TrelView::handle_external_files`]; disabled by default.
    pub fn ole_drop(mut self, enabled: bool) -> Self {
        self.ole_drop = enabled;
        self
    }

    /// Queues a local directory of `.ttf`/`.otf`/`.ttc` font files for
    /// registration into GPUI's text system when the window opens (or when
    /// [`Self::register_fonts`] is called explicitly).
    ///
    /// Paths are validated at registration time; unsupported/invalid entries
    /// in a directory are skipped with warnings (see [`FontRegistration`]).
    pub fn font_dir(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.font_dirs.push(path.into());
        self
    }

    /// Queues a single local `.ttf`/`.otf`/`.ttc` font file for registration
    /// into GPUI's text system when the window opens.
    pub fn register_font_file(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.font_files.push(path.into());
        self
    }

    /// Queues a validated in-memory font asset (see [`crate::font_from_bytes`]).
    pub fn register_font_asset(mut self, asset: FontAsset) -> Self {
        self.font_assets.push(asset);
        self
    }

    /// Validates and queues in-memory font bytes, returning an error for
    /// invalid names/weights/data instead of deferring failure to window open.
    pub fn font_from_bytes(
        mut self,
        name: impl Into<String>,
        bytes: impl AsRef<[u8]>,
        weight: u16,
        style: FontStyle,
    ) -> Result<Self, FontError> {
        self.font_assets
            .push(fonts::font_from_bytes(name, bytes, weight, style)?);
        Ok(self)
    }

    /// Registers all configured font files, directories and in-memory assets
    /// into `cx.text_system()` (a no-op when no font sources are configured).
    ///
    /// `open_window`/`run`/`open_window_with_config` call this automatically
    /// before creating the window. Hosts constructing [`TrelView`] directly can
    /// call it first. Registration is atomic per call: validation errors leave
    /// GPUI's font set unchanged; directory skip reasons are returned in
    /// [`FontRegistration::warnings`].
    pub fn register_fonts(&self, cx: &App) -> Result<FontRegistration, FontError> {
        if self.font_files.is_empty() && self.font_dirs.is_empty() && self.font_assets.is_empty() {
            return Ok(FontRegistration::default());
        }
        let prepared =
            fonts::prepare_font_sources(&self.font_files, &self.font_dirs, &self.font_assets)?;
        if prepared.entries.is_empty() {
            return Ok(FontRegistration {
                registered: Vec::new(),
                total_bytes: 0,
                warnings: prepared.warnings,
            });
        }
        let text_system = cx.text_system();
        fonts::register_prepared(text_system.as_ref(), prepared.entries, prepared.warnings)
    }
    /// Resolves the source theme into GPUI-ready token values.
    pub fn resolved_theme(&self) -> ResolvedTheme {
        ResolvedTheme::new(&self.theme, self.color_scheme)
    }
}

/// Root GPUI view that renders a [`SemanticTree`] with resolved theme tokens.
pub struct TrelView {
    pub(crate) tree: SemanticTree,
    pub(crate) theme: ResolvedTheme,
    pub(crate) on_action: Option<ActionCallback>,
    pub(crate) on_text_change: Option<TextChangeCallback>,
    pub(crate) on_value_change: Option<ValueChangeCallback>,
    pub(crate) on_drag_drop: Option<DragCallback>,
    pub(crate) on_host_event: Option<HostEventCallback>,
    pub(crate) on_toast_dismiss: Option<ToastDismissCallback>,
    pub(crate) on_files_dropped: Option<FilesDroppedCallback>,
    pub(crate) allow_local_images: bool,
    pub(crate) reduced_motion: bool,
    pub(crate) submit_on_enter: bool,
    pub(crate) virtual_scroll: VirtualScrollOptions,
    pub(crate) drag_threshold: f32,
    pub(crate) hover_card_delay: Duration,
    pub(crate) hover_card_leave_delay: Duration,
    pub(crate) toast_auto_dismiss: Option<Duration>,
    pub(crate) ole_drop_enabled: bool,
    pub(crate) ole_target: Option<OleFileDropTarget>,
    pub(crate) ole_drop_status: OleDropStatus,
    pub(crate) window_flags: WindowFlags,
    pub(crate) window_subscriptions: Vec<gpui::Subscription>,
    pub(crate) activation_observer_installed: bool,
    pub(crate) ole_attach_attempted: bool,
    pub(crate) shortcut_registry: crate::shortcuts::ShortcutRegistry,
    pub(crate) on_shortcut: Option<crate::shortcuts::ShortcutCallback>,
    pub(crate) font_registration: FontRegistration,
    pub(crate) state: ViewState,
}

impl TrelView {
    /// Creates a view from a semantic tree and render options.
    pub fn new(tree: SemanticTree, options: &RenderOptions) -> Self {
        let resolved = options.resolved_theme();
        let mut view = Self::from_options(
            tree,
            options,
            resolved,
            options.on_action.clone(),
            options.on_text_change.clone(),
        );
        view.on_value_change = options.on_value_change.clone();
        view.on_drag_drop = options.on_drag_drop.clone();
        view.on_host_event = options.on_host_event.clone();
        view.on_toast_dismiss = options.on_toast_dismiss.clone();
        view.on_files_dropped = options.on_files_dropped.clone();
        view
    }

    pub(crate) fn from_options(
        tree: SemanticTree,
        options: &RenderOptions,
        resolved: ResolvedTheme,
        on_action: Option<ActionCallback>,
        on_text_change: Option<TextChangeCallback>,
    ) -> Self {
        Self {
            tree,
            theme: resolved,
            on_action,
            on_text_change,
            on_value_change: options.on_value_change.clone(),
            on_drag_drop: options.on_drag_drop.clone(),
            on_host_event: options.on_host_event.clone(),
            on_toast_dismiss: options.on_toast_dismiss.clone(),
            on_files_dropped: options.on_files_dropped.clone(),
            allow_local_images: options.allow_local_images,
            reduced_motion: options.reduced_motion,
            submit_on_enter: options.submit_on_enter,
            virtual_scroll: options.virtual_scroll,
            drag_threshold: options.drag_threshold,
            hover_card_delay: options.hover_card_delay,
            hover_card_leave_delay: options.hover_card_leave_delay,
            toast_auto_dismiss: options.toast_auto_dismiss,
            ole_drop_enabled: options.ole_drop,
            ole_target: None,
            ole_drop_status: if options.ole_drop {
                OleDropStatus::Pending
            } else {
                OleDropStatus::Disabled
            },
            window_flags: WindowFlags::default(),
            window_subscriptions: Vec::new(),
            activation_observer_installed: false,
            ole_attach_attempted: false,
            shortcut_registry: crate::shortcuts::ShortcutRegistry::new(),
            on_shortcut: None,
            font_registration: FontRegistration::default(),
            state: ViewState::new(),
        }
    }

    pub(crate) fn set_allow_local_images(&mut self, allow: bool) {
        self.allow_local_images = allow;
    }

    /// Creates a view from a pre-resolved theme.
    pub fn with_theme(
        tree: SemanticTree,
        theme: ResolvedTheme,
        on_action: Option<ActionCallback>,
    ) -> Self {
        Self {
            tree,
            theme,
            on_action,
            on_text_change: None,
            on_value_change: None,
            on_drag_drop: None,
            on_host_event: None,
            on_toast_dismiss: None,
            on_files_dropped: None,
            allow_local_images: false,
            reduced_motion: false,
            submit_on_enter: false,
            virtual_scroll: VirtualScrollOptions::default(),
            drag_threshold: DEFAULT_DRAG_THRESHOLD,
            hover_card_delay: Duration::from_millis(300),
            hover_card_leave_delay: Duration::ZERO,
            toast_auto_dismiss: None,
            ole_drop_enabled: false,
            ole_target: None,
            ole_drop_status: OleDropStatus::Disabled,
            window_flags: WindowFlags::default(),
            window_subscriptions: Vec::new(),
            activation_observer_installed: false,
            ole_attach_attempted: false,
            shortcut_registry: crate::shortcuts::ShortcutRegistry::new(),
            on_shortcut: None,
            font_registration: FontRegistration::default(),
            state: ViewState::new(),
        }
    }

    /// Returns the font registration report captured when this view's window
    /// opened (registered labels/bytes and non-fatal warnings).
    pub fn font_registration(&self) -> &FontRegistration {
        &self.font_registration
    }

    /// Returns the semantic tree currently rendered by this view.
    pub fn tree(&self) -> &SemanticTree {
        &self.tree
    }

    /// Returns the resolved theme used by this view.
    pub fn resolved_theme(&self) -> &ResolvedTheme {
        &self.theme
    }

    /// Returns the local draft text of an editable input, if it has been edited.
    pub fn text_value(&self, node_id: &str) -> Option<&str> {
        if let Some(edit) = self.state.edits.get(node_id) {
            return Some(edit.text.as_str());
        }
        self.tree
            .find(node_id)
            .and_then(|node| node.value.as_deref())
    }

    /// Returns the id of the node that currently has native focus.
    pub fn focused_node_id(&self) -> Option<&str> {
        self.state.focused.as_deref()
    }

    /// Returns the latest local preview value of a slider/pagination/date
    /// picker/combobox/rating/color control, if it has changed since the host
    /// tree was synced.
    pub fn control_value(&self, node_id: &str) -> Option<&str> {
        self.state.value_previews.get(node_id).map(String::as_str)
    }

    /// Returns the effective local preview checked state for a checkbox,
    /// radio or switch node (tree state or local toggle preview).
    pub fn control_checked(&self, node_id: &str) -> Option<bool> {
        let node = self.tree.find(node_id)?;
        match node.role {
            trel_core::Role::Checkbox | trel_core::Role::Radio | trel_core::Role::Switch => {
                Some(self.state.effective_checked(node))
            }
            _ => None,
        }
    }

    /// Returns the effective local expanded state for an ExpansionTile or
    /// TreeView row (defaulting to the semantic `expanded` flag).
    pub fn control_expanded(&self, node_id: &str) -> Option<bool> {
        let node = self.tree.find(node_id)?;
        let default = node.role != trel_core::Role::ExpansionTile;
        Some(self.state.effective_expanded(node, default))
    }

    /// Files accepted locally for an Upload node via picker or external drop.
    pub fn uploaded_files(&self, node_id: &str) -> Option<&[std::path::PathBuf]> {
        self.state.upload_files.get(node_id).map(Vec::as_slice)
    }

    /// Incremental Markdown cache diagnostics for a `RichText` node (parse/feed
    /// counts and last block delta), after it has rendered at least once.
    pub fn rich_cache_stats(&self, node_id: &str) -> Option<crate::rich::MarkdownCacheStats> {
        self.state
            .rich_markdown
            .borrow()
            .get(node_id)
            .map(|cache| cache.stats())
    }

    /// Whether a chat fold key (`<node_id>::chat::<index>`) is currently open.
    pub fn chat_fold_open(&self, key: &str) -> Option<bool> {
        self.state.chat_folds.get(key).copied()
    }

    /// Installs an optional shortcut registry and callback. Registered
    /// shortcuts dispatch before built-in key handling and stop propagation.
    pub fn set_shortcuts(
        &mut self,
        registry: crate::shortcuts::ShortcutRegistry,
        callback: Option<crate::shortcuts::ShortcutCallback>,
        cx: &mut Context<Self>,
    ) {
        self.shortcut_registry = registry;
        self.on_shortcut = callback;
        cx.notify();
    }

    /// Replaces the shortcut callback while keeping the current registry.
    pub fn set_on_shortcut(
        &mut self,
        callback: Option<crate::shortcuts::ShortcutCallback>,
        cx: &mut Context<Self>,
    ) {
        self.on_shortcut = callback;
        cx.notify();
    }

    /// Registers one host shortcut (returns `false` on conflict/empty id).
    pub fn bind_shortcut(
        &mut self,
        shortcut: crate::shortcuts::Shortcut,
        action_id: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let bound = self.shortcut_registry.bind(shortcut, action_id);
        cx.notify();
        bound
    }

    /// Returns render statistics for a virtualized list/table (visible and
    /// rendered ranges) after the last frame.
    pub fn virtual_stats(&self, node_id: &str) -> Option<VirtualRenderStats> {
        self.state
            .virtual_lists
            .borrow()
            .get(node_id)
            .and_then(|state| state.last_stats.clone())
    }

    /// Returns the last painted bounds of a probed node (in window coordinates).
    pub fn node_bounds(&self, node_id: &str) -> Option<Bounds<Pixels>> {
        self.state.anchor_bounds.borrow().get(node_id).copied()
    }

    /// Whether a local drag gesture is currently active (pending or dragging).
    pub fn is_dragging(&self) -> bool {
        self.state.drag.is_active()
    }

    /// The current drag source id, if a drag gesture is active.
    pub fn drag_source_id(&self) -> Option<&str> {
        self.state.drag.source_id()
    }

    /// The current hovered drop target id during a drag gesture.
    pub fn drag_target_id(&self) -> Option<&str> {
        self.state.drag.target_id()
    }

    /// Whether a node is currently visible (not locally dismissed/hidden).
    pub fn is_node_visible(&self, node_id: &str) -> bool {
        let Some(node) = self.tree.find(node_id) else {
            return false;
        };
        if self.state.forced_open.contains(node_id) {
            return true;
        }
        if crate::focus::hover_card_trigger(&self.tree.root, node_id).is_some()
            && !self.state.hover_cards.contains(node_id)
        {
            return false;
        }
        !crate::focus::is_hidden(node, &self.state.dismissed)
    }

    /// Programmatically scrolls a virtualized list/table node to `offset`.
    pub fn scroll_node_to(&mut self, node_id: &str, offset: f32, cx: &mut Context<Self>) {
        if let Some(list) = self.state.virtual_lists.borrow_mut().get_mut(node_id) {
            list.set_offset(offset);
            cx.notify();
        }
    }

    /// Whether automatic Windows OLE drop-target registration was requested.
    pub fn ole_drop_enabled(&self) -> bool {
        self.ole_drop_enabled
    }

    /// Diagnostic status of the renderer-owned Windows OLE drop target.
    pub fn ole_drop_status(&self) -> OleDropStatus {
        self.ole_drop_status
    }

    /// Shared queue of dropped paths when the renderer owns an OLE target.
    pub fn ole_drop_queue(&self) -> Option<OleDropQueue> {
        self.ole_target.as_ref().map(OleFileDropTarget::queue)
    }

    /// Registers the renderer-owned OLE drop target on a raw window handle
    /// (`HWND` as `isize`). Also used internally when opening a window or on
    /// the first frame if the GPUI window exposes an HWND. Dropping the
    /// [`TrelView`] revokes the registration through RAII.
    pub fn attach_ole_drop(&mut self, hwnd: isize) -> OleDropStatus {
        if self.ole_target.is_some() {
            self.ole_drop_status = OleDropStatus::Registered;
            return self.ole_drop_status;
        }
        self.ole_attach_attempted = true;
        match OleFileDropTarget::register(hwnd) {
            Ok(target) => {
                self.ole_target = Some(target);
                self.ole_drop_status = OleDropStatus::Registered;
            }
            Err(error) => {
                self.ole_drop_status = classify_registration_error(&error);
            }
        }
        self.ole_drop_status
    }

    fn attach_ole_drop_from_window(&mut self, window: &Window) {
        self.ole_attach_attempted = true;
        #[cfg(windows)]
        {
            let Some(hwnd) = crate::native::window_hwnd(window) else {
                self.ole_drop_status = OleDropStatus::NoWindowHandle;
                return;
            };
            let _ = self.attach_ole_drop(hwnd);
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            self.ole_drop_status = OleDropStatus::Unsupported;
        }
    }

    /// Drains queued OLE-dropped paths into [`Self::handle_external_files`].
    /// Returns the number of paths routed. Called automatically during render
    /// so paths dropped through the renderer-owned target reach Upload nodes
    /// and `on_files_dropped`; hosts may also call it directly.
    pub fn drain_ole_drops(&mut self, cx: &mut Context<Self>) -> usize {
        let paths = self
            .ole_target
            .as_ref()
            .map(OleFileDropTarget::drain_paths)
            .unwrap_or_default();
        let count = paths.len();
        if count > 0 {
            self.handle_external_files(paths, cx);
        }
        count
    }

    /// The window behavior flags currently recorded by this view.
    pub fn window_flags(&self) -> WindowFlags {
        self.window_flags
    }

    /// Applies always-on-top, skip-taskbar and hide-on-blur flags to the
    /// current window. On Windows this uses the real HWND via
    /// `raw-window-handle` (`SetWindowPos`/`SetWindowLongPtrW`/`ShowWindow`);
    /// off Windows the platform call returns `Unsupported`. The mock GPUI
    /// platform exposes no HWND and returns `Unavailable`.
    pub fn set_window_flags(
        &mut self,
        window: &Window,
        flags: WindowFlags,
    ) -> Result<(), PlatformError> {
        self.window_flags = flags;
        crate::native::apply_window_flags_to_window(window, flags)?;
        if flags.hide_on_blur && !window.is_window_active() {
            crate::native::set_window_visible(window, false)?;
        }
        Ok(())
    }

    /// Sets always-on-top on the current window (`SetWindowPos` on Windows).
    pub fn set_always_on_top(
        &mut self,
        window: &Window,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        self.window_flags.always_on_top = enabled;
        crate::native::set_always_on_top(window, enabled)
    }

    /// Sets skip-taskbar on the current window (`WS_EX_TOOLWINDOW` on Windows).
    pub fn set_skip_taskbar(
        &mut self,
        window: &Window,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        self.window_flags.skip_taskbar = enabled;
        crate::native::set_skip_taskbar(window, enabled)
    }

    /// Enables or disables hide-on-blur. The activation observer installed for
    /// the window hides it on deactivation; hosts re-show it explicitly with
    /// [`Self::set_window_visible`].
    pub fn set_hide_on_blur(
        &mut self,
        window: &Window,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        self.window_flags.hide_on_blur = enabled;
        if enabled && !window.is_window_active() {
            crate::native::set_window_visible(window, false)?;
        }
        Ok(())
    }

    /// Shows or hides the window (`ShowWindow` on Windows).
    pub fn set_window_visible(&self, window: &Window, visible: bool) -> Result<(), PlatformError> {
        crate::native::set_window_visible(window, visible)
    }

    /// Queries Win32 z-order/taskbar/visibility flags for the window.
    pub fn window_style(&self, window: &Window) -> Result<WindowStyleState, PlatformError> {
        crate::native::query_window_style(window)
    }

    pub(crate) fn configure_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        flags: WindowFlags,
    ) {
        self.window_flags = flags;
        // Best-effort: the mock platform has no HWND; real Windows applies the
        // Win32 flags and non-Windows returns Unsupported.
        let _ = crate::native::apply_window_flags_to_window(window, flags);
        if self.ole_drop_enabled && !self.ole_attach_attempted {
            self.attach_ole_drop_from_window(window);
        }
        self.install_activation_observer(window, cx);
        if flags.hide_on_blur && !window.is_window_active() {
            let _ = crate::native::set_window_visible(window, false);
        }
    }

    pub(crate) fn ensure_window_integration(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ole_drop_enabled && !self.ole_attach_attempted {
            self.attach_ole_drop_from_window(window);
        }
        self.install_activation_observer(window, cx);
    }

    fn install_activation_observer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.activation_observer_installed {
            return;
        }
        self.activation_observer_installed = true;
        let subscription = cx.observe_window_activation(window, |view, window, _cx| {
            if window.is_window_active() {
                // Re-apply flags on activation so a window opened hidden still
                // enters the configured topmost/taskbar state once shown.
                if view.window_flags.always_on_top {
                    let _ = crate::native::set_always_on_top(window, true);
                }
                if view.window_flags.skip_taskbar {
                    let _ = crate::native::set_skip_taskbar(window, true);
                }
            } else if view.window_flags.hide_on_blur {
                let _ = crate::native::set_window_visible(window, false);
            }
        });
        self.window_subscriptions.push(subscription);
    }

    /// Routes external file paths (for example drained from a Windows OLE
    /// [`crate::OleFileDropTarget`]) through the same Upload filtering and
    /// `on_files_dropped` host callback used by GPUI external drops.
    pub fn handle_external_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.handle_files_dropped(paths, cx);
    }

    /// Replaces the semantic tree and schedules a redraw.
    pub fn set_tree(&mut self, tree: SemanticTree, cx: &mut Context<Self>) {
        self.tree = tree;
        cx.notify();
    }

    /// Whether Enter-to-submit semantics are enabled for text inputs.
    pub fn submit_on_enter(&self) -> bool {
        self.submit_on_enter
    }

    /// Enables or disables Enter-to-submit semantics at runtime.
    pub fn set_submit_on_enter(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.submit_on_enter = enabled;
        cx.notify();
    }

    /// Replaces the action callback.
    pub fn set_on_action(&mut self, callback: Option<ActionCallback>, cx: &mut Context<Self>) {
        self.on_action = callback;
        cx.notify();
    }

    /// Replaces the text-change callback.
    pub fn set_on_text_change(
        &mut self,
        callback: Option<TextChangeCallback>,
        cx: &mut Context<Self>,
    ) {
        self.on_text_change = callback;
        cx.notify();
    }

    /// Replaces the drag-drop callback.
    pub fn set_on_drag_drop(&mut self, callback: Option<DragCallback>, cx: &mut Context<Self>) {
        self.on_drag_drop = callback;
        cx.notify();
    }

    /// Replaces the structured host-event forwarding callback.
    pub fn set_on_host_event(
        &mut self,
        callback: Option<HostEventCallback>,
        cx: &mut Context<Self>,
    ) {
        self.on_host_event = callback;
        cx.notify();
    }

    /// Replaces the value-change callback.
    pub fn set_on_value_change(
        &mut self,
        callback: Option<ValueChangeCallback>,
        cx: &mut Context<Self>,
    ) {
        self.on_value_change = callback;
        cx.notify();
    }
}

impl Render for TrelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        stateful::render_view(self, window, cx)
    }
}

fn default_title(tree: &SemanticTree) -> String {
    let label = tree.root.label.trim();
    if label.is_empty() {
        "Trel".to_string()
    } else {
        label.to_string()
    }
}

fn clamp_dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(120.0, 8192.0)
    } else {
        fallback
    }
}

/// Opens a native GPUI window rendering `tree`.
///
/// The returned task resolves once the window has been created. Most callers
/// should use [`run`] for a complete application loop or call
/// `open_window(cx, tree, options).detach_and_log_err(cx)` inside an existing
/// GPUI [`App`] callback.
pub fn open_window(
    cx: &mut App,
    tree: SemanticTree,
    options: RenderOptions,
) -> Task<gpui::Result<WindowHandle<TrelView>>> {
    let title = options
        .title
        .clone()
        .unwrap_or_else(|| default_title(&tree));
    let width = clamp_dimension(options.width, 960.0);
    let height = clamp_dimension(options.height, 640.0);
    let resolved = options.resolved_theme();
    let on_action = options.on_action.clone();
    let on_text_change = options.on_text_change.clone();
    let font_registration = match options.register_fonts(cx) {
        Ok(report) => report,
        Err(error) => {
            let result: gpui::Result<WindowHandle<TrelView>> = Err(error.into());
            return Task::ready(result);
        }
    };
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&title);
            cx.new(|cx| {
                let mut view =
                    TrelView::from_options(tree, &options, resolved, on_action, on_text_change);
                view.font_registration = font_registration;
                view.configure_window(window, cx, WindowFlags::default());
                view
            })
        },
    )
}

/// Runs a native GPUI application loop that displays `tree` in one window.
///
/// This function blocks until the window is closed. Window-open errors are
/// printed to stderr and quit the app instead of leaving an invisible process.
pub fn run(tree: SemanticTree, options: RenderOptions) {
    let application = gpui_platform::application();
    application.run(move |cx| {
        let opening = open_window(cx, tree, options);
        cx.spawn(async move |cx| match opening.await {
            Ok(handle) => {
                cx.update(|cx| {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                    cx.activate(true);
                });
            }
            Err(error) => {
                eprintln!("trel: failed to open native window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
