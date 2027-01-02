//! High-level renderer that combines theme, layout, scene building, input and
//! wgpu painting for one semantic tree.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use trel_core::{Node, Overflow, Role, SemanticTree};
use trel_theme::{CompiledStyle, Theme};

use crate::a11y::{self, AccessibilityTree};
use crate::input::{initial_edit_value, ActionEvent, EditState, InputEvent, InputState};
use crate::layout::{LayoutEngine, LayoutResult};
use crate::motion::{blend_compiled_style, overlay_entrance_spec, MotionController};
use crate::overlay::{is_overlay_role, overlay_entries, top_modal};
use crate::paint::{render_scene_to_image, PaintError, RgbaImage};
use crate::scene::{RectCommand, Scene, SceneBuilder, SceneCommand, SceneOptions};
use crate::text::{TextEngine, TextStyleSpec};
use crate::theme::{ColorScheme, WgpuTheme};
use crate::types::{Color, Point, Radii, Rect, Size};

/// Paint order for renderer-appended text editing overlays. These sit above
/// regular node text and overlay surfaces (`overlay::z_order` stays below 500)
/// so focused-editor chrome remains visible.
const EDIT_SELECTION_Z: i32 = 500;
const EDIT_PREEDIT_Z: i32 = 501;
const EDIT_CARET_Z: i32 = 502;
const EDIT_SELECTION_COLOR: Color = Color::new(0.23, 0.51, 0.96, 0.25);
const EDIT_ACCENT_COLOR: Color = Color::new(0.23, 0.51, 0.96, 1.0);

/// Callback type for semantic action events produced by input handling.
pub type ActionCallback = Arc<dyn Fn(ActionEvent) + Send + Sync>;

/// Optional host file-picker callback used when an `Upload` control is
/// activated by pointer/keyboard. Return selected paths (empty on cancel); the
/// renderer mirrors them through `InputEvent::FilesDropped` so the Upload
/// summary and declared action behave like a native file choice.
pub type FilePickerCallback = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// Options for launching the native wgpu window.
#[derive(Clone)]
pub struct RenderOptions {
    pub title: String,
    pub size: Size,
    /// Optional logical-to-physical scale override. `None` follows the
    /// window's current OS scale factor (including dynamic
    /// `ScaleFactorChanged` updates).
    pub scale_factor: Option<f32>,
    pub theme: Theme,
    pub scheme: ColorScheme,
    /// Allows [`Role::Image`] nodes to load local image files. Disabled by
    /// default; remote URLs remain blocked by the asset allowlist.
    pub allow_local_images: bool,
    /// Optional asset root used to resolve relative local image paths. When
    /// `None`, local image loading is rejected even when
    /// `allow_local_images` is enabled.
    pub asset_root: Option<PathBuf>,
    /// Enables animated hover/press/focus and overlay transitions in the
    /// native window. Headless snapshots/tests always render static target
    /// states; hosts can set this false for instant state changes.
    pub interactive_motion: bool,
    /// Snap all transitions and stop continuous animation (the equivalent of
    /// CSS `prefers-reduced-motion: reduce`). Hosts should set this when the OS
    /// requests reduced motion.
    pub reduced_motion: bool,
    /// Called with semantic actions produced by input and accessibility
    /// events. The callback runs on the window event thread and does not
    /// mutate the renderer's tree directly; hosts that need to update the tree
    /// dispatch the action through their own runtime and rebuild the renderer
    /// with the new tree.
    pub on_action: Option<ActionCallback>,
    /// Optional host hook that opens a native file picker for Upload clicks.
    pub on_file_picker: Option<FilePickerCallback>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            title: "Trel".to_string(),
            size: Size::new(1280.0, 800.0),
            scale_factor: None,
            theme: Theme::zinc(),
            scheme: ColorScheme::from_env(),
            allow_local_images: false,
            asset_root: None,
            interactive_motion: true,
            reduced_motion: false,
            on_action: None,
            on_file_picker: None,
        }
    }
}

/// Located bounds for one semantic node in window logical coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeBounds {
    pub node_id: String,
    pub rect: Rect,
    pub visible_rect: Option<Rect>,
    pub center: Point,
    pub clip: Option<Rect>,
    pub visible: bool,
    pub occluded: bool,
    pub viewport: Size,
    pub scale_factor: f32,
}

/// Renderer state independent of the windowing backend.
pub struct NativeRenderer {
    pub tree: SemanticTree,
    pub theme: WgpuTheme,
    pub layout_engine: LayoutEngine,
    pub text_engine: TextEngine,
    pub input: InputState,
    pub scale_factor: f32,
    /// Renderer-local transition progress for hover/press/focus and overlay
    /// entrance. When `interactive_motion` is false these states snap to their
    /// targets so headless rendering and tests stay static.
    pub motion: MotionController,
    /// Enables animated transitions. Defaults to `false`; the native window
    /// shell opts in so headless tests/snapshots remain immediate.
    pub interactive_motion: bool,
    /// Snap transitions and stop continuous animation for reduced-motion hosts.
    pub reduced_motion: bool,
    /// Whether local image files may be loaded for `Image` nodes.
    pub allow_local_images: bool,
    /// Optional root directory for relative local image paths.
    pub asset_root: Option<PathBuf>,
    /// Whether the focused editor's caret is currently painted. Headless
    /// rendering keeps this `true`; the native shell blinks it.
    pub caret_visible: bool,
    /// Continuous animation clock in seconds for spinner/skeleton/indeterminate
    /// motion when `interactive_motion` is enabled.
    pub animation_time: f32,
    continuous_animation: bool,
    last_layout: Option<LayoutResult>,
    last_layout_viewport: Option<Size>,
    last_layout_inputs: Option<u64>,
    layout_dirty: bool,
}

impl NativeRenderer {
    pub fn new(tree: SemanticTree, theme: &Theme, scheme: ColorScheme, scale_factor: f32) -> Self {
        let continuous_animation = tree_has_continuous_motion(&tree);
        let mut renderer = Self {
            tree,
            theme: WgpuTheme::new(theme, scheme),
            layout_engine: LayoutEngine::new(),
            text_engine: TextEngine::new(),
            input: InputState::new(),
            scale_factor: if scale_factor.is_finite() && scale_factor > 0.0 {
                scale_factor
            } else {
                1.0
            },
            motion: MotionController::new(),
            interactive_motion: false,
            reduced_motion: false,
            allow_local_images: false,
            asset_root: None,
            caret_visible: true,
            animation_time: 0.0,
            continuous_animation,
            last_layout: None,
            last_layout_viewport: None,
            last_layout_inputs: None,
            layout_dirty: true,
        };
        renderer.focus_initial_command_palette();
        if renderer.input.focused.is_some() {
            renderer.input.focus_visible = true;
        }
        renderer
    }

    fn focus_initial_command_palette(&mut self) {
        self.focus_initial_modal();
    }

    fn focus_initial_modal(&mut self) {
        let entries = overlay_entries(&self.tree);
        let Some(entry) = top_modal(&entries).cloned() else {
            return;
        };
        let Some(modal) = self.tree.find(&entry.node_id).cloned() else {
            return;
        };
        if let Some(focused) = self.input.focused.clone() {
            if tree_contains_node(&modal, &focused) {
                return;
            }
        }
        let Some(target) = initial_modal_focus_target(&modal) else {
            return;
        };
        if self.input.focused.as_deref() != Some(target.id.as_str()) {
            if let Some(old) = self.input.focused.clone() {
                self.input.focus_stack.push(old);
                if self.input.focus_stack.len() > 32 {
                    self.input.focus_stack.remove(0);
                }
                self.input.previous_focus = None;
            }
            self.input.focused = Some(target.id.clone());
            self.input.focus_visible = crate::input::focus_visible_role(target.role);
            self.input.preedit = None;
        }
        if target.role == Role::CommandPalette {
            self.input
                .edits
                .entry(target.id.clone())
                .or_insert_with(|| EditState::new(String::new()));
            self.input.hovered = target
                .children
                .iter()
                .find(|child| child.role == Role::Button && child.state.enabled)
                .map(|child| child.id.clone());
        } else if is_editable_role_for_focus(target.role) {
            self.input
                .edits
                .entry(target.id.clone())
                .or_insert_with(|| EditState::new(initial_edit_value(target)));
        }
    }

    /// Enables or disables loading local image files for `Image` nodes.
    pub fn set_allow_local_images(&mut self, allow: bool) {
        self.allow_local_images = allow;
    }

    /// Sets the asset root used to resolve relative local image paths.
    pub fn set_asset_root(&mut self, root: Option<PathBuf>) {
        self.asset_root = root;
    }

    /// Shows or hides the focused editor's caret (used for caret blinking).
    pub fn set_caret_visible(&mut self, visible: bool) {
        self.caret_visible = visible;
    }

    /// Enables or disables interactive motion transitions. Disabling snaps
    /// transitions to their target state on the next layout/scene update.
    pub fn set_interactive_motion(&mut self, enabled: bool) {
        self.interactive_motion = enabled;
        if !enabled {
            self.animation_time = 0.0;
        }
    }

    /// Enables/disables reduced-motion behavior. When enabled, hover/press/
    /// focus/overlay progress snaps to its final state and continuous spinner/
    /// skeleton animation stops (matching `prefers-reduced-motion: reduce`).
    pub fn set_reduced_motion(&mut self, enabled: bool) {
        self.reduced_motion = enabled;
        if enabled {
            self.animation_time = 0.0;
        }
    }

    /// Whether any motion transition is currently in flight.
    pub fn motion_active(&self) -> bool {
        self.motion.is_active()
            || (self.interactive_motion && !self.reduced_motion && self.continuous_animation)
    }

    /// Advances motion by `dt` seconds and returns whether motion remains
    /// active. Large deltas are split into bounded steps so a single call can
    /// complete short transitions without the controller's dt clamp skipping
    /// the animation entirely.
    pub fn advance_motion(&mut self, dt: f32) -> bool {
        if !self.interactive_motion || self.reduced_motion {
            return false;
        }
        self.sync_motion_from_host();
        if self.continuous_animation && dt.is_finite() {
            self.animation_time = (self.animation_time + dt.clamp(0.0, 0.1)) % 3600.0;
        }
        let mut remaining = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        while remaining > 0.0 {
            let step = remaining.min(0.1);
            self.motion.advance(step);
            remaining -= step;
            if !self.motion.is_active() {
                break;
            }
        }
        self.motion_active()
    }

    fn sync_motion(&mut self, tree: &SemanticTree) {
        self.sync_motion_tree(tree);
    }

    fn sync_motion_from_host(&mut self) {
        let tree = self.tree.clone();
        self.sync_motion_tree(&tree);
    }

    fn sync_motion_tree(&mut self, tree: &SemanticTree) {
        let mut live = Vec::new();
        let mut overlays = Vec::new();
        let hovered = self.input.hovered.clone();
        let pressed = self.input.pressed.clone();
        let mut nodes: HashMap<&str, &Node> = HashMap::new();
        let mut parents: HashMap<&str, &str> = HashMap::new();
        for (node, _) in tree.flatten() {
            live.push(node.id.clone());
            nodes.insert(node.id.as_str(), node);
            for child in &node.children {
                parents.insert(child.id.as_str(), node.id.as_str());
            }
        }
        for (node, _) in tree.flatten() {
            if is_overlay_role(node.role) {
                let visible = node.role != Role::Tooltip
                    || tooltip_is_visible(
                        node,
                        &tree.root.id,
                        &nodes,
                        &parents,
                        hovered.as_deref(),
                        self.input.focused.as_deref(),
                    );
                if visible {
                    if let Some(spec) = overlay_entrance_spec(node.role) {
                        overlays.push((node.id.clone(), spec.duration, spec.slide));
                    }
                }
            }
        }
        let focused = self.input.focused.clone().filter(|id| {
            self.input.focus_visible
                || tree
                    .find(id)
                    .is_some_and(|node| crate::input::focus_visible_role(node.role))
        });
        let snap = !self.interactive_motion || self.reduced_motion;
        self.continuous_animation = tree_has_continuous_motion(tree);
        self.motion.sync_targets_with_overlays(
            hovered.as_deref(),
            pressed.as_deref(),
            focused.as_deref(),
            &live,
            &overlays,
            snap,
        );
    }

    fn build_style_overrides(&self, effective: &SemanticTree) -> HashMap<String, CompiledStyle> {
        let mut overrides = HashMap::new();
        let hovered = self.input.hovered.as_deref();
        let pressed = self.input.pressed.as_deref();
        let focused = self.input.focused.as_deref();

        // Tooltips are overlay hints: only paint them while their trigger
        // (the tooltip itself or any ancestor) is hovered or focused. Hidden
        // tooltips get an explicit zero-opacity style override so static
        // rendering (no motion) hides them as well.
        let mut hidden_tooltips: HashSet<&str> = HashSet::new();
        let has_tooltip = effective
            .flatten()
            .into_iter()
            .any(|(node, _)| node.role == Role::Tooltip);
        if has_tooltip {
            let mut nodes: HashMap<&str, &Node> = HashMap::new();
            let mut parents: HashMap<&str, &str> = HashMap::new();
            for (node, _) in effective.flatten() {
                nodes.insert(node.id.as_str(), node);
                for child in &node.children {
                    parents.insert(child.id.as_str(), node.id.as_str());
                }
            }
            for (node, _) in effective.flatten() {
                if node.role == Role::Tooltip
                    && !tooltip_is_visible(
                        node,
                        &effective.root.id,
                        &nodes,
                        &parents,
                        hovered,
                        focused,
                    )
                {
                    hidden_tooltips.insert(node.id.as_str());
                    let mut style = self.theme.resolve_style(node);
                    style.opacity = Some(0.0);
                    overrides.insert(node.id.clone(), style);
                }
            }
        }

        if !self.interactive_motion || self.reduced_motion {
            return overrides;
        }
        let mut host_nodes: HashMap<&str, &Node> = HashMap::new();
        for (node, _) in self.tree.flatten() {
            host_nodes.insert(node.id.as_str(), node);
        }
        for (node, _) in effective.flatten() {
            let id = node.id.as_str();
            if hidden_tooltips.contains(id) {
                continue;
            }
            let focus_is_visible =
                self.input.focus_visible || crate::input::focus_visible_role(node.role);
            let progress = self.motion.progress(id);
            let entering = self.motion.is_entering(id);
            let entrance = self.motion.entrance_progress(id);
            let focus_progress = if focus_is_visible {
                progress.focus
            } else {
                0.0
            };
            let local_active = hovered == Some(id) || pressed == Some(id) || focused == Some(id);
            let animating = progress.hover > 0.0
                || progress.press > 0.0
                || focus_progress > 0.0
                || (entering && entrance < 1.0);
            if !local_active && !animating {
                continue;
            }

            let mut base_node = node.clone();
            if let Some(host) = host_nodes.get(id) {
                base_node.state.hovered = host.state.hovered;
                base_node.state.pressed = host.state.pressed;
                base_node.state.focused = host.state.focused;
            } else {
                base_node.state.hovered = false;
                base_node.state.pressed = false;
                base_node.state.focused = false;
            }
            let base_style = self.theme.resolve_style(&base_node);

            let mut hover_node = base_node.clone();
            hover_node.state.hovered = true;
            let hover_style = self.theme.resolve_style(&hover_node);

            let mut press_node = hover_node.clone();
            press_node.state.pressed = true;
            let press_style = self.theme.resolve_style(&press_node);

            let mut focus_node = base_node.clone();
            focus_node.state.focused = true;
            let focus_style = self.theme.resolve_style(&focus_node);

            let mut style = base_style;
            if progress.hover > 0.0 {
                style = blend_compiled_style(&style, &hover_style, progress.hover);
            }
            if progress.press > 0.0 {
                style = blend_compiled_style(&style, &press_style, progress.press);
            }
            if focus_progress > 0.0 {
                style = blend_compiled_style(&style, &focus_style, focus_progress);
            }
            if entering && entrance < 1.0 {
                let opacity =
                    style.opacity.unwrap_or(1.0).clamp(0.0, 1.0) * entrance.clamp(0.0, 1.0);
                style.opacity = Some(opacity);
            }
            overrides.insert(node.id.clone(), style);
        }
        overrides
    }

    /// Replaces the host semantic tree and reconciles renderer-local drafts.
    ///
    /// Drafts for removed nodes are dropped. A draft is also dropped when the
    /// host value changed away from it (the host rejected/replaced the edit),
    /// or when the host value now equals the draft (the edit was accepted and
    /// keeping a local copy would be redundant). When the host tree still has
    /// the same value for a node, the active draft is preserved.
    pub fn set_tree(&mut self, tree: SemanticTree) {
        let mut remove_edits = Vec::new();
        for (id, edit) in &self.input.edits {
            match tree.find(id) {
                None => remove_edits.push(id.clone()),
                Some(new_node) => {
                    let new_host = new_node.value.as_deref().unwrap_or("");
                    let old_host = self
                        .tree
                        .find(id)
                        .map(|node| node.value.as_deref().unwrap_or(""))
                        .unwrap_or("");
                    if new_host == edit.value || new_host != old_host {
                        remove_edits.push(id.clone());
                    }
                }
            }
        }
        for id in remove_edits {
            self.input.edits.remove(&id);
            if self.input.focused.as_deref() == Some(id.as_str()) {
                self.input.preedit = None;
            }
        }
        if let Some(focused) = self.input.focused.clone() {
            if tree.find(&focused).is_none() {
                let mut restored = None;
                while let Some(candidate) = self.input.focus_stack.pop() {
                    if let Some(node) = tree.find(&candidate) {
                        if node.state.enabled && is_modal_focusable(node) {
                            restored = Some(candidate);
                            break;
                        }
                    }
                }
                if restored.is_none() {
                    if let Some(previous) = self.input.previous_focus.take() {
                        if let Some(node) = tree.find(&previous) {
                            if node.state.enabled && is_modal_focusable(node) {
                                restored = Some(previous);
                            }
                        }
                    }
                }
                self.input.focused = restored;
                self.input.preedit = None;
            }
        }
        if let Some(hovered) = self.input.hovered.as_deref() {
            if tree.find(hovered).is_none() {
                self.input.hovered = None;
            }
        }
        if let Some(pressed) = self.input.pressed.as_deref() {
            if tree.find(pressed).is_none() {
                self.input.pressed = None;
            }
        }
        self.tree = tree;
        self.focus_initial_command_palette();
        self.last_layout = None;
        self.last_layout_viewport = None;
        self.last_layout_inputs = None;
        self.layout_dirty = true;
        self.sync_motion_from_host();
    }

    /// Computes layout for `viewport` (logical px), caching the result for
    /// input/accessibility queries. Uses the layout tree (drafts and IME
    /// preedit) so wrapped text is measured against the live draft while
    /// transient hover/press/focus state avoids invalidating geometry.
    pub fn layout(&mut self, viewport: Size) -> LayoutResult {
        self.sync_motion_from_host();
        self.compute_layout(viewport)
    }

    fn compute_layout(&mut self, viewport: Size) -> LayoutResult {
        let inputs = self.layout_input_signature();
        if !self.layout_dirty
            && self.last_layout_viewport == Some(viewport)
            && self.last_layout_inputs == Some(inputs)
        {
            if let Some(last) = self.last_layout.as_ref() {
                return last.clone();
            }
        }
        let layout_tree = self.layout_tree();
        let mut layout = self.layout_engine.layout_with_scroll(
            &layout_tree,
            &self.theme,
            &mut self.text_engine,
            viewport,
            &self.input.scroll_offsets,
        );
        // Virtualized containers receive their (clamped) scroll offset from
        // the layout engine; regular scroll containers still need the
        // renderer-local offset attached for scene/accessibility translation.
        for (id, offset) in &self.input.scroll_offsets {
            if layout.virtual_metrics.contains_key(id) {
                continue;
            }
            if let Some(layout_box) = layout.boxes.get_mut(id) {
                layout_box.scroll_offset = *offset;
            }
        }
        self.last_layout = Some(layout.clone());
        self.last_layout_viewport = Some(viewport);
        self.last_layout_inputs = Some(inputs);
        self.layout_dirty = false;
        layout
    }

    fn layout_input_signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.input.preedit.hash(&mut hasher);
        self.input.focused.hash(&mut hasher);
        let mut edits: Vec<_> = self.input.edits.iter().collect();
        edits.sort_by_key(|(id, _)| id.as_str());
        for (id, edit) in edits {
            id.hash(&mut hasher);
            edit.value.hash(&mut hasher);
            edit.composing.hash(&mut hasher);
        }
        let mut scrolls: Vec<_> = self.input.scroll_offsets.iter().collect();
        scrolls.sort_by_key(|(id, _)| id.as_str());
        for (id, offset) in scrolls {
            id.hash(&mut hasher);
            offset.x.to_bits().hash(&mut hasher);
            offset.y.to_bits().hash(&mut hasher);
        }
        hasher.finish()
    }

    pub fn last_layout(&self) -> Option<&LayoutResult> {
        self.last_layout.as_ref()
    }

    /// Builds the current scene and returns the layout used to build it.
    pub fn build_scene(&mut self, viewport: Size, scale: f32) -> (LayoutResult, Scene) {
        let tree = self.effective_tree();
        self.sync_motion(&tree);
        let layout = self.compute_layout(viewport);
        let overrides = self.build_style_overrides(&tree);
        let overlay_offsets = if self.interactive_motion && !self.reduced_motion {
            self.motion.slide_offsets()
        } else {
            HashMap::new()
        };
        let scene_options = SceneOptions {
            allow_local_images: self.allow_local_images,
            asset_root: self.asset_root.clone(),
            animation_time: if self.interactive_motion && !self.reduced_motion {
                self.animation_time
            } else {
                0.0
            },
            overlay_offsets,
            focus_visible: self.input.focus_visible,
            calendar_focus: self.input.calendar_focus.clone(),
        };
        let override_ref = (!overrides.is_empty()).then_some(&overrides);
        let mut scene = SceneBuilder::build_with_options(
            &tree,
            &layout,
            &self.theme,
            &mut self.text_engine,
            scale,
            override_ref,
            &scene_options,
        );
        self.append_edit_overlays(&tree, &layout, &overrides, &mut scene);
        scene.commands.sort_by_key(|command| command.z_index());
        (layout, scene)
    }

    /// Appends selection, IME composition underline and caret commands for the
    /// focused editable node on top of the scene built by [`SceneBuilder`].
    fn append_edit_overlays(
        &mut self,
        tree: &SemanticTree,
        layout: &LayoutResult,
        overrides: &HashMap<String, CompiledStyle>,
        scene: &mut Scene,
    ) {
        let Some(focused_id) = self.input.focused.clone() else {
            return;
        };
        let Some(node) = tree.find(&focused_id) else {
            return;
        };
        if !node.state.enabled || !is_draft_editable_node(node) {
            return;
        }
        if matches!(node.role, Role::TagInput | Role::CommandPalette) {
            return;
        }
        let Some(layout_box) = layout.boxes.get(&focused_id).cloned() else {
            return;
        };
        let compiled = overrides
            .get(&focused_id)
            .cloned()
            .unwrap_or_else(|| self.theme.resolve_style(node));
        let text_style = TextStyleSpec::from_compiled(&compiled, &self.theme);
        let displayed_value = node.value.clone().unwrap_or_default();
        let edit = self.input.edits.get(&focused_id);
        let preedit = self
            .input
            .preedit
            .as_deref()
            .filter(|preedit| !preedit.is_empty())
            .or_else(|| {
                edit.and_then(|edit| edit.composing.as_deref())
                    .filter(|preedit| !preedit.is_empty())
            })
            .map(str::to_string);

        let mut selection_span = None;
        let (caret_byte, preedit_span) = if let Some(edit) = edit {
            if let Some(preedit) = preedit.as_deref() {
                // During composition the preedit replaces the selected range
                // (or is inserted at the caret) in the effective node value.
                let insertion_start = edit
                    .selected_range()
                    .map(|(start, _)| start)
                    .unwrap_or_else(|| edit.caret());
                let start = floor_byte_boundary(&displayed_value, insertion_start);
                let end =
                    floor_byte_boundary(&displayed_value, start.saturating_add(preedit.len()));
                (end, Some((start, end)))
            } else {
                if let Some((start, end)) = edit.selected_range() {
                    let start = floor_byte_boundary(&displayed_value, start);
                    let end = floor_byte_boundary(&displayed_value, end);
                    if end > start {
                        selection_span = Some((start, end));
                    }
                }
                (floor_byte_boundary(&displayed_value, edit.caret()), None)
            }
        } else if let Some(preedit) = preedit.as_deref() {
            let end = displayed_value.len();
            let start = floor_byte_boundary(&displayed_value, end.saturating_sub(preedit.len()));
            (end, Some((start, end)))
        } else {
            (displayed_value.len(), None)
        };

        let parents = collect_parents(tree);
        let roles: HashMap<&str, trel_core::Role> = tree
            .flatten()
            .into_iter()
            .map(|(node, _)| (node.id.as_str(), node.role))
            .collect();
        let scroll = ancestor_scroll_translation(&parents, &roles, layout, &focused_id);
        let rect = layout_box.rect.translate(scroll.x, scroll.y);
        let mut content = if layout_box.content_rect.is_empty() {
            rect
        } else {
            layout_box.content_rect.translate(scroll.x, scroll.y)
        };
        if let Some(intersection) = content.intersect(rect) {
            content = intersection;
        }
        if content.is_empty() {
            return;
        }
        let mut clip = layout_box.clip;
        if matches!(
            compiled.overflow,
            Some(Overflow::Hidden | Overflow::Clip | Overflow::Scroll | Overflow::Auto)
        ) {
            clip = Some(match clip {
                Some(existing) => existing.intersect(rect).unwrap_or(Rect::ZERO),
                None => rect,
            });
        }
        if clip.is_some_and(|clip| clip.is_empty()) {
            return;
        }

        let line_height = (text_style.size * text_style.line_height).max(1.0);
        let multiline = matches!(node.role, Role::Textarea | Role::RichText);
        let max_width = (content.width > 0.0).then_some(content.width);
        let single_line_top = content.y + ((content.height - line_height) / 2.0).max(0.0);
        let line_index = |byte: usize| -> usize {
            let byte = floor_byte_boundary(&displayed_value, byte);
            if multiline {
                displayed_value[..byte]
                    .bytes()
                    .filter(|byte| *byte == b'\n')
                    .count()
            } else {
                0
            }
        };
        let line_top = |line: usize| -> f32 {
            if multiline {
                content.y + line as f32 * line_height
            } else {
                single_line_top
            }
        };
        let x_at = |text_engine: &mut TextEngine, byte: usize| -> f32 {
            let byte = floor_byte_boundary(&displayed_value, byte);
            content.x + text_engine.caret_x(&displayed_value, &text_style, byte, max_width)
        };

        if let Some((start, end)) = selection_span {
            let start_line = line_index(start);
            let end_line = line_index(end);
            let push_selection = |scene: &mut Scene, rect: Rect| {
                if let Some(visible) = rect.intersect(content) {
                    push_edit_rect(scene, visible, EDIT_SELECTION_COLOR, EDIT_SELECTION_Z, clip);
                }
            };
            if start_line == end_line {
                let x0 = x_at(&mut self.text_engine, start).clamp(content.x, content.right());
                let x1 = x_at(&mut self.text_engine, end).clamp(content.x, content.right());
                let left = x0.min(x1);
                let width = (x1 - x0).abs().max(1.0);
                let rect = Rect::new(left, line_top(start_line), width, line_height);
                push_selection(scene, rect);
            } else {
                for line in start_line..=end_line {
                    let x0 = if line == start_line {
                        x_at(&mut self.text_engine, start).clamp(content.x, content.right())
                    } else {
                        content.x
                    };
                    let x1 = if line == end_line {
                        x_at(&mut self.text_engine, end).clamp(content.x, content.right())
                    } else {
                        content.right()
                    };
                    let left = x0.min(x1);
                    let width = (x1 - x0).abs().max(1.0);
                    let rect = Rect::new(left, line_top(line), width, line_height);
                    push_selection(scene, rect);
                }
            }
        }

        if let Some((start, end)) = preedit_span {
            let start = floor_byte_boundary(&displayed_value, start);
            let end = floor_byte_boundary(&displayed_value, end);
            let start_line = line_index(start);
            let end_line = line_index(end);
            for line in start_line..=end_line {
                let x0 = if line == start_line {
                    x_at(&mut self.text_engine, start).clamp(content.x, content.right())
                } else {
                    content.x
                };
                let x1 = if line == end_line {
                    x_at(&mut self.text_engine, end).clamp(content.x, content.right())
                } else {
                    content.right()
                };
                let left = x0.min(x1);
                let width = (x1 - x0).abs().max(1.0);
                let top = (line_top(line) + line_height - 2.0)
                    .clamp(content.y, (content.bottom() - 2.0).max(content.y));
                let rect = Rect::new(left, top, width, 2.0);
                if let Some(visible) = rect.intersect(content) {
                    push_edit_rect(scene, visible, EDIT_ACCENT_COLOR, EDIT_PREEDIT_Z, clip);
                }
            }
        }

        if self.caret_visible {
            let base_top = line_top(line_index(caret_byte));
            if base_top < content.bottom() {
                let caret_width = 1.5;
                let raw_x = x_at(&mut self.text_engine, caret_byte);
                let x = if content.width >= caret_width {
                    raw_x.clamp(content.x, content.right() - caret_width)
                } else {
                    content.x
                };
                let height = (line_height - 4.0).max(2.0).min(content.height);
                let y = (base_top + 2.0).min((content.bottom() - height).max(content.y));
                let rect = Rect::new(x, y, caret_width, height);
                let text_color = text_style.color;
                let caret_color = Color::new(text_color.r, text_color.g, text_color.b, 1.0);
                if let Some(visible) = rect.intersect(content) {
                    push_edit_rect(scene, visible, caret_color, EDIT_CARET_Z, clip);
                }
            }
        }
    }

    /// Returns the effective semantic tree with renderer-local editable
    /// drafts, IME preedit and transient interaction states (hover/pressed/
    /// focus) applied so layout, scene and accessibility stay consistent
    /// without mutating the host tree. The host is notified separately through
    /// `ActionEvent`s.
    pub fn tree_with_edits(&self) -> SemanticTree {
        self.effective_tree()
    }

    /// Builds the layout tree with drafts/preedit applied but without local
    /// transient hover/press/focus state. Transient states do not alter box
    /// geometry for Trel role styles, so keeping them out lets layout reuse its
    /// cached result across pointer movement and hover animation frames.
    fn layout_tree(&self) -> SemanticTree {
        let mut tree = self.tree.clone();
        apply_layout_state(&mut tree.root, &self.input, self.input.focused.as_deref());
        tree
    }

    /// Builds the cloned tree used for layout, painting and accessibility.
    ///
    /// Renderer-local interaction state is layered over the host state so
    /// `theme.resolve_style` sees hover/pressed/focus overlays and AccessKit
    /// reports the renderer-focused node.
    pub fn effective_tree(&self) -> SemanticTree {
        let mut tree = self.tree.clone();
        let focused = self.input.focused.as_deref();
        let hovered = self.input.hovered.as_deref();
        let pressed = self.input.pressed.as_deref();
        apply_effective_state(&mut tree.root, &self.input, focused, hovered, pressed);
        tree
    }

    /// Dispatches one input event against the last computed layout.
    pub fn handle_event(&mut self, event: InputEvent, layout: &LayoutResult) -> Vec<ActionEvent> {
        // `set_tree` drops edits that the host accepted (host value now equals
        // the draft), so re-seed the focused editor from the current host value
        // before the next key/IME event arrives.
        if let Some(focused_id) = self.input.focused.clone() {
            if !self.input.edits.contains_key(&focused_id) {
                if let Some(node) = self.tree.find(&focused_id) {
                    if node.state.enabled && !node.state.read_only && is_draft_editable_node(node) {
                        self.input
                            .edits
                            .insert(focused_id, EditState::new(initial_edit_value(node)));
                    }
                }
            }
        }
        let affects_layout = matches!(
            &event,
            InputEvent::KeyPress { .. }
                | InputEvent::ImeCommit { .. }
                | InputEvent::ImePreedit { .. }
        );
        let scroll_before = self.input.scroll_offsets.clone();
        let dispatched = self.input.handle_event(
            event,
            &self.tree,
            layout,
            &self.theme,
            &mut self.text_engine,
        );
        if affects_layout || self.input.scroll_offsets != scroll_before {
            self.layout_dirty = true;
        }
        dispatched
    }

    /// Convenience: dispatches an input event against the latest layout,
    /// recomputing layout if needed.
    pub fn handle_event_current(&mut self, event: InputEvent, viewport: Size) -> Vec<ActionEvent> {
        let layout = if let Some(layout) = self.last_layout.clone() {
            layout
        } else {
            self.layout(viewport)
        };
        self.handle_event(event, &layout)
    }

    pub fn accessibility_tree(&self, layout: &LayoutResult) -> AccessibilityTree {
        let tree = self.effective_tree();
        let tree = modal_accessible_subtree(&tree);
        a11y::build_tree_with_bounds(
            &tree,
            a11y::bounds_from_layout_for_tree(&tree, layout, self.scale_factor),
        )
    }

    /// Whether an active modal overlay should lock host background scrolling.
    pub fn scroll_locked(&self) -> bool {
        let entries = overlay_entries(&self.tree);
        top_modal(&entries).is_some()
    }

    /// Topmost modal overlay node id, if any.
    pub fn modal_overlay_id(&self) -> Option<String> {
        let entries = overlay_entries(&self.tree);
        top_modal(&entries).map(|entry| entry.node_id.clone())
    }

    /// Renders the tree offscreen into a GPU-backed RGBA image.
    pub fn render_to_image(&mut self, viewport: Size, scale: f32) -> Result<RgbaImage, PaintError> {
        let (_layout, scene) = self.build_scene(viewport, scale);
        render_scene_to_image(&scene, &mut self.text_engine, scale)
    }

    /// Resolves the renderer's default body text style (useful for tests and
    /// host-rendered chrome).
    pub fn body_text_style(&self) -> TextStyleSpec {
        let default = Node::new("__text", trel_core::Role::Text, "");
        TextStyleSpec::from_compiled(&self.theme.resolve_style(&default), &self.theme)
    }

    pub fn scroll_offset(&self, node_id: &str) -> Point {
        self.input.scroll_offset(node_id)
    }

    /// Switches the active color scheme while preserving the source theme.
    pub fn set_scheme(&mut self, scheme: ColorScheme) {
        if self.theme.scheme == scheme {
            return;
        }
        let source = self.theme.source.clone();
        self.theme = WgpuTheme::new(&source, scheme);
        self.last_layout = None;
        self.last_layout_viewport = None;
        self.last_layout_inputs = None;
        self.layout_dirty = true;
    }

    /// Resolves the painted bounds, visibility and modal occlusion of a node in
    /// the last computed layout.
    pub fn locate_node(&self, layout: &LayoutResult, node_id: &str) -> Option<NodeBounds> {
        let layout_box = layout.boxes.get(node_id)?;
        self.tree.find(node_id)?;
        let mut parents: HashMap<&str, &str> = HashMap::new();
        let mut roles: HashMap<&str, Role> = HashMap::new();
        for (node, _) in self.tree.flatten() {
            roles.insert(node.id.as_str(), node.role);
            for child in &node.children {
                parents.insert(child.id.as_str(), node.id.as_str());
            }
        }
        let scroll = ancestor_scroll_translation(&parents, &roles, layout, node_id);
        let painted = layout_box.rect.translate(scroll.x, scroll.y);
        let viewport_rect = Rect::new(
            0.0,
            0.0,
            layout.viewport.width.max(0.0),
            layout.viewport.height.max(0.0),
        );
        let mut visible_rect = match layout_box.clip {
            Some(clip) => painted.intersect(clip),
            None => Some(painted),
        };
        if let Some(rect) = visible_rect {
            visible_rect = rect.intersect(viewport_rect);
        }
        let visible = visible_rect.is_some_and(|rect| !rect.is_empty());
        let center = visible_rect
            .map(Rect::center)
            .unwrap_or_else(|| painted.center());
        let mut occluded = false;
        let entries = overlay_entries(&self.tree);
        if let Some(modal) = top_modal(&entries) {
            if modal.node_id != node_id && !is_descendant_of(&parents, node_id, &modal.node_id) {
                occluded = true;
            }
        }
        Some(NodeBounds {
            node_id: node_id.to_string(),
            rect: painted,
            visible_rect,
            center,
            clip: layout_box.clip,
            visible,
            occluded,
            viewport: layout.viewport,
            scale_factor: self.scale_factor,
        })
    }
}

fn is_descendant_of(parents: &HashMap<&str, &str>, node_id: &str, ancestor: &str) -> bool {
    let mut current = node_id.to_string();
    for _ in 0..256 {
        let Some(parent) = parents.get(current.as_str()).copied() else {
            return false;
        };
        if parent == ancestor {
            return true;
        }
        current = parent.to_string();
    }
    false
}

/// Whether a tooltip should be visible given the local hover/focus state.
///
/// A tooltip is shown while the tooltip itself or any of its ancestors
/// (typically the trigger that owns it) is hovered or focused.
fn tooltip_is_visible(
    tooltip: &Node,
    root_id: &str,
    nodes: &HashMap<&str, &Node>,
    parents: &HashMap<&str, &str>,
    hovered: Option<&str>,
    focused: Option<&str>,
) -> bool {
    if hovered == Some(tooltip.id.as_str()) || focused == Some(tooltip.id.as_str()) {
        return true;
    }
    if tooltip.state.hovered || tooltip.state.focused {
        return true;
    }
    let mut current = parents.get(tooltip.id.as_str()).copied();
    let mut guard = 0;
    while let Some(parent_id) = current {
        // The window/screen root is always hovered when the pointer is over
        // its background; that must not make every descendant tooltip visible.
        if parent_id != root_id {
            if hovered == Some(parent_id) || focused == Some(parent_id) {
                return true;
            }
            if let Some(parent) = nodes.get(parent_id) {
                if parent.state.hovered || parent.state.focused {
                    return true;
                }
            }
        }
        current = parents.get(parent_id).copied();
        guard += 1;
        if guard > 256 {
            break;
        }
    }
    false
}

fn collect_parents(tree: &SemanticTree) -> HashMap<&str, &str> {
    let mut parents: HashMap<&str, &str> = HashMap::new();
    for (node, _) in tree.flatten() {
        for child in &node.children {
            parents.insert(child.id.as_str(), node.id.as_str());
        }
    }
    parents
}

/// Sums the scroll offsets of every ancestor of `node_id`, matching the
/// translation the scene builder applies to painted descendants.
fn ancestor_scroll_translation(
    parents: &HashMap<&str, &str>,
    roles: &HashMap<&str, trel_core::Role>,
    layout: &LayoutResult,
    node_id: &str,
) -> Point {
    if roles
        .get(node_id)
        .copied()
        .is_some_and(crate::overlay::is_overlay_role)
    {
        return Point::ZERO;
    }
    let mut dx = 0.0;
    let mut dy = 0.0;
    let mut current = parents.get(node_id).copied();
    let mut guard = 0;
    while let Some(parent_id) = current {
        if roles
            .get(parent_id)
            .copied()
            .is_some_and(crate::overlay::is_overlay_role)
        {
            break;
        }
        if let Some(parent_box) = layout.boxes.get(parent_id) {
            dx -= parent_box.scroll_offset.x;
            dy -= parent_box.scroll_offset.y;
        }
        current = parents.get(parent_id).copied();
        guard += 1;
        if guard > 256 {
            break;
        }
    }
    Point::new(dx, dy)
}

fn floor_byte_boundary(text: &str, byte: usize) -> usize {
    let mut index = byte.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn push_edit_rect(scene: &mut Scene, rect: Rect, fill: Color, z_index: i32, clip: Option<Rect>) {
    if rect.is_empty() {
        return;
    }
    scene.commands.push(SceneCommand::Rect(RectCommand {
        rect,
        radii: Radii::uniform(1.0),
        fill: Some(fill),
        border: None,
        shadow: None,
        opacity: 1.0,
        clip,
        z_index,
    }));
}

/// Roles/nodes that keep a renderer-local text draft while focused.
fn is_draft_editable_node(node: &trel_core::Node) -> bool {
    is_draft_editable_role(node.role)
        || (node.role == trel_core::Role::Cell
            && node.state.enabled
            && !node.state.read_only
            && (node.actions.contains(&trel_core::Action::SetText)
                || node.actions.contains(&trel_core::Action::SetValue)))
}

fn is_draft_editable_role(role: trel_core::Role) -> bool {
    matches!(
        role,
        trel_core::Role::TextInput
            | trel_core::Role::Search
            | trel_core::Role::NumberInput
            | trel_core::Role::MaskedInput
            | trel_core::Role::TagInput
            | trel_core::Role::OtpInput
            | trel_core::Role::Textarea
            | trel_core::Role::RichText
            | trel_core::Role::Combobox
            | trel_core::Role::MultiSelect
            | trel_core::Role::DatePicker
            | trel_core::Role::TimePicker
            | trel_core::Role::ColorPicker
            | trel_core::Role::CommandPalette
    )
}

fn apply_effective_state(
    node: &mut Node,
    input: &InputState,
    focused: Option<&str>,
    hovered: Option<&str>,
    pressed: Option<&str>,
) {
    let is_focused = focused == Some(node.id.as_str());
    if node.role == Role::Upload {
        if let Some(summary) = input.upload_selected.get(&node.id) {
            node.value = Some(summary.clone());
        }
    }
    if let Some(edit) = input.edits.get(&node.id) {
        let mut value = edit.value.clone();
        if is_focused {
            let preedit = input
                .preedit
                .as_deref()
                .filter(|preedit| !preedit.is_empty())
                .or_else(|| {
                    edit.composing
                        .as_deref()
                        .filter(|preedit| !preedit.is_empty())
                });
            if let Some(preedit) = preedit {
                value = overlay_preedit(edit, preedit);
            }
        }
        node.value = Some(value);
    } else if is_focused {
        if let Some(preedit) = input
            .preedit
            .as_deref()
            .filter(|preedit| !preedit.is_empty())
        {
            let mut value = node.value.clone().unwrap_or_default();
            value.push_str(preedit);
            node.value = Some(value);
        }
    }

    if let Some(hovered) = hovered {
        node.state.hovered = node.id == hovered;
    }
    if let Some(pressed) = pressed {
        node.state.pressed = node.id == pressed;
    }
    if let Some(focused) = focused {
        node.state.focused = node.id == focused;
    }
    for child in &mut node.children {
        apply_effective_state(child, input, focused, hovered, pressed);
    }
}

fn retain_node_path(node: &Node, target_id: &str) -> Option<Node> {
    if node.id == target_id {
        return Some(node.clone());
    }
    for child in &node.children {
        if let Some(retained) = retain_node_path(child, target_id) {
            let mut ancestor = node.clone();
            ancestor.children = vec![retained];
            return Some(ancestor);
        }
    }
    None
}

fn modal_accessible_subtree(tree: &SemanticTree) -> SemanticTree {
    let entries = overlay_entries(tree);
    let Some(entry) = top_modal(&entries) else {
        return tree.clone();
    };
    retain_node_path(&tree.root, &entry.node_id)
        .map(SemanticTree::new)
        .unwrap_or_else(|| tree.clone())
}

fn tree_contains_node(root: &Node, id: &str) -> bool {
    if root.id == id {
        return true;
    }
    root.children
        .iter()
        .any(|child| tree_contains_node(child, id))
}

fn is_editable_role_for_focus(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
            | Role::Combobox
            | Role::MultiSelect
            | Role::DatePicker
            | Role::TimePicker
            | Role::ColorPicker
            | Role::CommandPalette
    )
}

fn is_modal_focusable(node: &Node) -> bool {
    if !node.state.enabled {
        return false;
    }
    if matches!(node.role, Role::Window | Role::Screen | Role::Scaffold) {
        return false;
    }
    is_editable_role_for_focus(node.role)
        || matches!(
            node.role,
            Role::Button
                | Role::IconButton
                | Role::Checkbox
                | Role::Radio
                | Role::Switch
                | Role::Tab
                | Role::ListItem
                | Role::Popover
                | Role::SegmentedButton
                | Role::Pagination
                | Role::ColumnHeader
                | Role::Chip
                | Role::Upload
                | Role::Rating
                | Role::ExpansionTile
                | Role::Scrollbar
                | Role::Calendar
                | Role::TreeView
                | Role::Carousel
                | Role::Stepper
                | Role::Breadcrumb
                | Role::Row
                | Role::Cell
        )
        || !node.actions.is_empty()
}

fn first_modal_focusable(node: &Node) -> Option<&Node> {
    for child in &node.children {
        if is_modal_focusable(child) {
            return Some(child);
        }
        if let Some(found) = first_modal_focusable(child) {
            return Some(found);
        }
    }
    None
}

fn initial_modal_focus_target(modal: &Node) -> Option<&Node> {
    if modal.role == Role::CommandPalette {
        return Some(modal);
    }
    if modal.role == Role::ConfirmDialog {
        let buttons: Vec<&Node> = modal
            .children
            .iter()
            .filter(|child| child.role == Role::Button && child.state.enabled)
            .collect();
        if let Some(primary) = buttons
            .iter()
            .copied()
            .find(|button| button_is_primary_focus(button))
            .or_else(|| buttons.first().copied())
        {
            return Some(primary);
        }
    }
    // Prefer the first editable/select-like descendant, then any focusable.
    fn first_input(node: &Node) -> Option<&Node> {
        for child in &node.children {
            if is_editable_role_for_focus(child.role) && child.state.enabled {
                return Some(child);
            }
            if let Some(found) = first_input(child) {
                return Some(found);
            }
        }
        None
    }
    first_input(modal).or_else(|| first_modal_focusable(modal))
}

fn button_is_primary_focus(node: &Node) -> bool {
    let label = node.label.to_ascii_lowercase();
    node.id.ends_with("/primary")
        || node.id.ends_with("/new")
        || label.starts_with("save")
        || label.starts_with("create")
        || label.starts_with("new ")
}

fn tree_has_continuous_motion(tree: &SemanticTree) -> bool {
    tree.root.flatten().into_iter().any(|(node, _)| {
        matches!(
            node.role,
            Role::Spinner | Role::RefreshIndicator | Role::Skeleton
        ) || (node.role == Role::Progress
            && node
                .value
                .as_deref()
                .and_then(|value| {
                    value
                        .trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f32>()
                        .ok()
                })
                .is_none())
            || node.state.busy
    })
}

fn apply_layout_state(node: &mut Node, input: &InputState, focused: Option<&str>) {
    let is_focused = focused == Some(node.id.as_str());
    if node.role == Role::Upload {
        if let Some(summary) = input.upload_selected.get(&node.id) {
            node.value = Some(summary.clone());
        }
    }
    if let Some(edit) = input.edits.get(&node.id) {
        let mut value = edit.value.clone();
        if is_focused {
            let preedit = input
                .preedit
                .as_deref()
                .filter(|preedit| !preedit.is_empty())
                .or_else(|| {
                    edit.composing
                        .as_deref()
                        .filter(|preedit| !preedit.is_empty())
                });
            if let Some(preedit) = preedit {
                value = overlay_preedit(edit, preedit);
            }
        }
        node.value = Some(value);
    } else if is_focused {
        if let Some(preedit) = input
            .preedit
            .as_deref()
            .filter(|preedit| !preedit.is_empty())
        {
            let mut value = node.value.clone().unwrap_or_default();
            value.push_str(preedit);
            node.value = Some(value);
        }
    }
    for child in &mut node.children {
        apply_layout_state(child, input, focused);
    }
}

/// Overlays an IME preedit onto the draft value, replacing the selected range
/// or inserting at the caret when there is no selection.
fn overlay_preedit(edit: &EditState, preedit: &str) -> String {
    let (start, end) = edit.selected_range().unwrap_or_else(|| {
        let caret = edit.caret();
        (caret, caret)
    });
    let mut value = String::with_capacity(edit.value.len() + preedit.len());
    value.push_str(&edit.value[..start]);
    value.push_str(preedit);
    value.push_str(&edit.value[end..]);
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Key, Modifiers, PointerButton};
    use crate::scene::SceneCommand;
    use trel_core::{Action, ColorRef, Dimension, Edges, Node as CoreNode, NodeState, Role};

    fn root(children: Vec<CoreNode>) -> SemanticTree {
        let mut window = CoreNode::new("window", Role::Window, "Demo").style(
            trel_core::NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0))
                .padding(Edges::all(Dimension::Px(8.0))),
        );
        for child in children {
            window = window.child(child);
        }
        SemanticTree::new(window)
    }

    fn renderer(tree: SemanticTree) -> NativeRenderer {
        NativeRenderer::new(tree, &Theme::zinc(), ColorScheme::Light, 1.0)
    }

    fn scene_fill_for(scene: &Scene, rect: crate::types::Rect) -> Option<crate::types::Color> {
        scene.commands.iter().find_map(|command| match command {
            SceneCommand::Rect(command)
                if (command.rect.x - rect.x).abs() < 0.01
                    && (command.rect.y - rect.y).abs() < 0.01
                    && (command.rect.width - rect.width).abs() < 0.01
                    && (command.rect.height - rect.height).abs() < 0.01 =>
            {
                command.fill
            }
            _ => None,
        })
    }

    #[test]
    fn effective_tree_applies_draft_preedit_and_local_states() {
        let tree = root(vec![
            CoreNode::new("name", Role::TextInput, "Name")
                .value("Ada")
                .action(Action::SetText),
            CoreNode::new("go", Role::Button, "Go").action(Action::Click),
        ]);
        let mut renderer = renderer(tree);
        renderer.input.focused = Some("name".to_string());
        renderer.input.edits.insert(
            "name".to_string(),
            EditState {
                value: "Ada".to_string(),
                caret: 1,
                selection_anchor: None,
                composing: None,
            },
        );
        renderer.input.preedit = Some("にほ".to_string());
        renderer.input.hovered = Some("go".to_string());
        renderer.input.pressed = Some("go".to_string());

        let effective = renderer.effective_tree();
        let name = effective.find("name").expect("name");
        assert_eq!(name.value.as_deref(), Some("Aにほda"));
        assert!(name.state.focused);
        let go = effective.find("go").expect("go");
        assert!(go.state.hovered);
        assert!(go.state.pressed);
        assert!(!go.state.focused);

        // Selection is replaced by the composition text.
        renderer
            .input
            .edits
            .get_mut("name")
            .unwrap()
            .selection_anchor = Some(0);
        renderer.input.edits.get_mut("name").unwrap().caret = 3;
        let effective = renderer.effective_tree();
        assert_eq!(
            effective.find("name").unwrap().value.as_deref(),
            Some("にほ")
        );

        // Clearing preedit restores the draft value.
        renderer.input.preedit = None;
        renderer
            .input
            .edits
            .get_mut("name")
            .unwrap()
            .selection_anchor = None;
        renderer.input.edits.get_mut("name").unwrap().caret = 3;
        let effective = renderer.effective_tree();
        assert_eq!(
            effective.find("name").unwrap().value.as_deref(),
            Some("Ada")
        );
    }

    #[test]
    fn layout_measures_wrapped_text_against_active_draft() {
        let tree = root(vec![CoreNode::new("note", Role::Textarea, "Note")
            .value("a")
            .style(trel_core::NodeStyle::new().with_width(Dimension::px(80.0)))]);
        let mut renderer = renderer(tree);
        let before = renderer.layout(Size::new(400.0, 400.0));
        let height_before = before.boxes.get("note").unwrap().rect.height;
        renderer.input.focused = Some("note".to_string());
        renderer
            .input
            .edits
            .insert("note".to_string(), EditState::new("word ".repeat(80)));
        let after = renderer.layout(Size::new(400.0, 400.0));
        let height_after = after.boxes.get("note").unwrap().rect.height;
        assert!(
            height_after > height_before,
            "draft text should grow wrapped layout ({height_before} -> {height_after})"
        );
    }

    #[test]
    fn set_tree_reconciles_drafts_and_keeps_active_drafts_for_unchanged_host() {
        let mut tree = root(vec![CoreNode::new("name", Role::TextInput, "Name")
            .value("Ada")
            .action(Action::SetText)]);
        let mut renderer = renderer(tree.clone());
        renderer.input.focused = Some("name".to_string());
        renderer.input.preedit = Some("ほ".to_string());
        renderer
            .input
            .edits
            .insert("name".to_string(), EditState::new("Ada ほ"));

        // Unchanged host tree preserves the active draft.
        renderer.set_tree(tree.clone());
        assert_eq!(renderer.input.edits.get("name").unwrap().value, "Ada ほ");
        assert_eq!(renderer.input.preedit.as_deref(), Some("ほ"));

        // Host changed away from the draft -> stale draft dropped.
        tree = root(vec![CoreNode::new("name", Role::TextInput, "Name")
            .value("Grace")
            .action(Action::SetText)]);
        renderer.set_tree(tree.clone());
        assert!(!renderer.input.edits.contains_key("name"));
        assert_eq!(renderer.input.preedit, None);

        // Host accepted the draft value -> redundant draft dropped.
        renderer.input.focused = Some("name".to_string());
        renderer
            .input
            .edits
            .insert("name".to_string(), EditState::new("Grace!"));
        tree = root(vec![CoreNode::new("name", Role::TextInput, "Name")
            .value("Grace!")
            .action(Action::SetText)]);
        renderer.set_tree(tree.clone());
        assert!(!renderer.input.edits.contains_key("name"));
        // The focused editor keeps accepting keys after the host accepted the
        // draft (the local edit is re-seeded from the host value).
        let layout = renderer.layout(Size::new(400.0, 200.0));
        renderer.handle_event(
            InputEvent::KeyPress {
                key: Key::Character('!'),
                modifiers: Modifiers::NONE,
                text: Some("!".to_string()),
            },
            &layout,
        );
        assert_eq!(
            renderer
                .effective_tree()
                .find("name")
                .unwrap()
                .value
                .as_deref(),
            Some("Grace!!")
        );

        // Removed focused node clears focus and preedit.
        renderer.input.focused = Some("name".to_string());
        renderer.input.preedit = Some("x".to_string());
        renderer
            .input
            .edits
            .insert("name".to_string(), EditState::new("Grace!x"));
        renderer.set_tree(root(vec![CoreNode::new("go", Role::Button, "Go")]));
        assert!(!renderer.input.edits.contains_key("name"));
        assert_eq!(renderer.input.focused, None);
        assert_eq!(renderer.input.preedit, None);
    }

    #[test]
    fn pointer_focus_skips_focus_ring_until_keyboard_focus() {
        let tree = root(vec![CoreNode::new("go", Role::Button, "Go")
            .action(Action::Click)
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(120.0))
                    .with_height(Dimension::px(40.0))
                    .background(ColorRef::token("surface.canvas")),
            )]);
        let mut renderer = renderer(tree);
        let layout = renderer.layout(Size::new(400.0, 300.0));
        let rect = layout.boxes.get("go").unwrap().rect;
        renderer.handle_event(
            InputEvent::PointerDown {
                position: rect.center(),
                button: crate::input::PointerButton::Primary,
            },
            &layout,
        );
        renderer.handle_event(
            InputEvent::PointerUp {
                position: rect.center(),
                button: crate::input::PointerButton::Primary,
            },
            &layout,
        );
        assert_eq!(renderer.input.focused.as_deref(), Some("go"));
        assert!(!renderer.input.focus_visible);
        let (_, pointer_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            !pointer_scene.commands.iter().any(|command| matches!(
                command,
                SceneCommand::Rect(command) if command.rect == rect && command.shadow.is_some()
            )),
            "pointer focus must not paint focus halo/ring"
        );

        // Keyboard interaction switches focus-visible styling on.
        renderer.handle_event(
            InputEvent::KeyPress {
                key: Key::Character('x'),
                modifiers: Modifiers::NONE,
                text: Some("x".to_string()),
            },
            &layout,
        );
        assert!(renderer.input.focus_visible);
        let (_, keyboard_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            keyboard_scene.commands.iter().any(|command| matches!(
                command,
                SceneCommand::Rect(command) if command.rect == rect && command.shadow.is_some()
            )) || keyboard_scene.commands.iter().any(|command| matches!(
                command,
                SceneCommand::Rect(command)
                    if command.rect.width > rect.width && command.border.is_some()
            )),
            "keyboard focus paints the focus ring"
        );
    }

    #[test]
    fn hover_and_focus_change_button_scene_style() {
        let tree = root(vec![CoreNode::new("go", Role::Button, "Go")
            .variant("primary")
            .action(Action::Click)
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(120.0))
                    .with_height(Dimension::px(40.0))
                    .background(ColorRef::token("surface.canvas")),
            )]);
        let mut renderer = renderer(tree);
        let (layout, baseline_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let button_rect = layout.boxes.get("go").unwrap().rect;
        let baseline_fill = scene_fill_for(&baseline_scene, button_rect).expect("button fill");
        let baseline_command = baseline_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == button_rect => Some(command),
                _ => None,
            })
            .expect("button command");
        assert!(baseline_command.border.is_none());
        assert!(baseline_command.shadow.is_none());

        let center = button_rect.center();
        renderer.handle_event(InputEvent::PointerMove { position: center }, &layout);
        let (_layout, hover_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let hover_fill = scene_fill_for(&hover_scene, button_rect).expect("hover fill");
        assert_ne!(baseline_fill, hover_fill, "hover state should change fill");

        // Move pointer away, then tab focuses the button and paints focus ring.
        renderer.handle_event(
            InputEvent::PointerMove {
                position: Point::new(399.0, 299.0),
            },
            &layout,
        );
        renderer.handle_event(
            InputEvent::KeyPress {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                text: None,
            },
            &layout,
        );
        assert_eq!(renderer.input.focused.as_deref(), Some("go"));
        let (layout, focus_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let focused_button = layout.boxes.get("go").unwrap().rect;
        let focus_command = focus_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == focused_button => Some(command),
                _ => None,
            })
            .expect("focused button command");
        assert!(
            focus_command.border.is_some() || focus_command.shadow.is_some(),
            "focused state should paint focus border/shadow"
        );
        let effective = renderer.effective_tree();
        assert!(effective.find("go").unwrap().state.focused);
    }

    #[test]
    fn accessibility_uses_draft_value_and_renderer_focus() {
        let tree = root(vec![CoreNode::new("name", Role::TextInput, "Name")
            .value("Ada")
            .action(Action::SetText)]);
        let mut renderer = renderer(tree);
        let layout = renderer.layout(Size::new(400.0, 200.0));
        let center = layout.boxes.get("name").unwrap().rect.center();
        renderer.handle_event(
            InputEvent::PointerDown {
                position: center,
                button: PointerButton::Primary,
            },
            &layout,
        );
        renderer.handle_event(
            InputEvent::KeyPress {
                key: Key::Character('!'),
                modifiers: Modifiers::NONE,
                text: Some("!".to_string()),
            },
            &layout,
        );
        let layout = renderer.layout(Size::new(400.0, 200.0));
        let a11y = renderer.accessibility_tree(&layout);
        let id = a11y.accesskit_node_id("name").expect("name id");
        assert_eq!(a11y.focused(), id);
        let node = a11y
            .update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .map(|(_, node)| node)
            .expect("name node");
        assert_eq!(node.value(), Some("Ada!"));

        // Preedit is also reflected in the accessible value.
        renderer.handle_event(
            InputEvent::ImePreedit {
                text: "にほ".to_string(),
            },
            &layout,
        );
        let a11y = renderer.accessibility_tree(&layout);
        let node = a11y
            .update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .map(|(_, node)| node)
            .expect("name node");
        assert_eq!(node.value(), Some("Ada!にほ"));
    }

    #[test]
    fn accessibility_bounds_translate_and_clip_scrolled_children() {
        let tree = root(vec![CoreNode::new("scroll", Role::Scroll, "")
            .description("max-h=100")
            .style(trel_core::NodeStyle::new().with_width(Dimension::px(200.0)))
            .child(
                CoreNode::new("content", Role::Stack, "")
                    .child(
                        CoreNode::new("spacer", Role::Spacer, "")
                            .style(trel_core::NodeStyle::new().with_height(Dimension::px(30.0))),
                    )
                    .child(
                        CoreNode::new("target", Role::Stack, "").style(
                            trel_core::NodeStyle::new()
                                .with_width(Dimension::px(100.0))
                                .with_height(Dimension::px(30.0)),
                        ),
                    )
                    .child(
                        CoreNode::new("filler", Role::Stack, "").style(
                            trel_core::NodeStyle::new()
                                .with_height(Dimension::px(300.0))
                                .background(ColorRef::token("surface.subtle")),
                        ),
                    ),
            )]);
        let mut renderer = renderer(tree);
        let layout = renderer.layout(Size::new(300.0, 300.0));
        let scroll_rect = layout.boxes.get("scroll").unwrap().rect;
        let a11y_before = renderer.accessibility_tree(&layout);
        let id = a11y_before.accesskit_node_id("target").unwrap();
        let content_bounds = |a11y: &AccessibilityTree| {
            a11y.update
                .nodes
                .iter()
                .find(|(node_id, _)| *node_id == id)
                .and_then(|(_, node)| node.bounds())
                .expect("target bounds")
        };
        let before = content_bounds(&a11y_before);

        renderer.handle_event(
            InputEvent::Scroll {
                position: scroll_rect.center(),
                delta_x: 0.0,
                delta_y: 60.0,
            },
            &layout,
        );
        assert_eq!(renderer.scroll_offset("scroll").y, 60.0);
        let layout = renderer.layout(Size::new(300.0, 300.0));
        let a11y_after = renderer.accessibility_tree(&layout);
        let after = content_bounds(&a11y_after);
        assert_ne!(
            before, after,
            "scrolling should change accessible bounds: {before:?} -> {after:?}"
        );
        assert!(
            (after.y0 - f64::from(scroll_rect.y)).abs() < 0.01,
            "scrolled child bounds should clip to viewport top: {after:?} vs {}",
            scroll_rect.y
        );
        assert!(
            after.y1 <= f64::from(scroll_rect.bottom()) + 0.01,
            "scrolled child bounds should be clipped to the viewport: {after:?}"
        );
        assert!(after.y1 < before.y1);
    }

    #[test]
    fn host_state_is_preserved_when_local_state_is_absent() {
        let tree = root(vec![CoreNode::new("go", Role::Button, "Go")
            .action(Action::Click)
            .with_state(NodeState {
                hovered: true,
                ..NodeState::default()
            })]);
        let renderer = renderer(tree);
        let effective = renderer.effective_tree();
        assert!(effective.find("go").unwrap().state.hovered);
    }

    fn button_tree() -> SemanticTree {
        root(vec![CoreNode::new("go", Role::Button, "Go")
            .variant("primary")
            .action(Action::Click)
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(120.0))
                    .with_height(Dimension::px(40.0))
                    .background(ColorRef::token("surface.canvas")),
            )])
    }

    #[test]
    fn interactive_motion_animates_hover_to_target_color() {
        let tree = button_tree();
        // Static renderer supplies the immediate hover target color.
        let mut static_renderer = renderer(tree.clone());
        let (static_layout, _) = static_renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let rect = static_layout.boxes.get("go").unwrap().rect;
        static_renderer.handle_event(
            InputEvent::PointerMove {
                position: rect.center(),
            },
            &static_layout,
        );
        let (_, static_hover_scene) = static_renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let hover_target = scene_fill_for(&static_hover_scene, rect).expect("hover target fill");

        let mut renderer = renderer(tree);
        renderer.set_interactive_motion(true);
        let (layout, baseline_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let base_fill = scene_fill_for(&baseline_scene, rect).expect("base fill");
        assert_ne!(base_fill, hover_target);
        assert!(!renderer.motion_active());

        renderer.handle_event(
            InputEvent::PointerMove {
                position: rect.center(),
            },
            &layout,
        );
        let (_, initial_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert_eq!(
            scene_fill_for(&initial_scene, rect),
            Some(base_fill),
            "initial frame of the transition stays at base"
        );
        assert!(renderer.motion_active());

        renderer.advance_motion(0.09);
        let (_, mid_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let mid_fill = scene_fill_for(&mid_scene, rect).expect("mid fill");
        assert_ne!(mid_fill, base_fill, "mid transition blends color");
        assert_ne!(mid_fill, hover_target);

        renderer.advance_motion(0.2);
        let (_, final_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert_eq!(
            scene_fill_for(&final_scene, rect),
            Some(hover_target),
            "after the transition the hover color is reached"
        );
        assert!(!renderer.motion_active());
    }

    #[test]
    fn interactive_motion_animates_focus_ring() {
        let tree = button_tree();
        let mut renderer = renderer(tree);
        renderer.set_interactive_motion(true);
        let (layout, _) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let rect = layout.boxes.get("go").unwrap().rect;
        renderer.handle_event(
            InputEvent::KeyPress {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                text: None,
            },
            &layout,
        );
        assert_eq!(renderer.input.focused.as_deref(), Some("go"));

        let (_, initial_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let initial_command = initial_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("initial button command");
        assert!(
            initial_command.border.is_none() && initial_command.shadow.is_none(),
            "focus ring starts hidden at progress 0"
        );
        assert!(renderer.motion_active());

        renderer.advance_motion(0.09);
        let (_, mid_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let mid_command = mid_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("mid button command");
        assert!(
            mid_command.border.is_some() || mid_command.shadow.is_some(),
            "focus ring appears during transition"
        );

        renderer.advance_motion(0.2);
        let (_, final_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let final_command = final_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("final button command");
        assert!(
            final_command.border.is_some() || final_command.shadow.is_some(),
            "focus state paints a ring"
        );
        assert!(!renderer.motion_active());
    }

    #[test]
    fn bottom_sheet_entrance_slides_up_and_fades_descendants() {
        let tree_without = root(vec![CoreNode::new("content", Role::Text, "Hi")]);
        let tree_with = root(vec![CoreNode::new("sheet", Role::BottomSheet, "Filters")
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(180.0))
                    .with_height(Dimension::px(60.0))
                    .background(ColorRef::hex("#0000ff")),
            )
            .child(CoreNode::new("body", Role::Text, "Sheet body"))]);
        let mut renderer = renderer(tree_without);
        renderer.set_interactive_motion(true);
        renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        renderer.set_tree(tree_with);

        let (layout, start_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let target = layout.boxes.get("sheet").unwrap().rect;
        assert!(start_scene.commands.iter().all(|command| match command {
            SceneCommand::Rect(command) => {
                command.fill != Some(Color::new(0.0, 0.0, 1.0, 1.0))
            }
            _ => true,
        }));
        assert!(!start_scene.commands.iter().any(
            |command| matches!(command, SceneCommand::Text(text) if text.text == "Sheet body")
        ));
        assert!(renderer.motion_active());

        renderer.advance_motion(0.1);
        let (_, mid_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let mid_rect = mid_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command)
                    if command.fill == Some(Color::new(0.0, 0.0, 1.0, 1.0)) =>
                {
                    Some(command)
                }
                _ => None,
            })
            .expect("mid sheet surface");
        assert!(mid_rect.rect.y > target.y && mid_rect.rect.y < target.y + 12.0);
        assert!(mid_rect.opacity > 0.0 && mid_rect.opacity < 1.0);
        let mid_text = mid_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Sheet body" => Some(text),
                _ => None,
            })
            .expect("sheet child text fades with overlay");
        assert!((mid_text.opacity - mid_rect.opacity).abs() < 1e-3);

        renderer.advance_motion(0.2);
        let (_, final_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let final_rect = final_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command)
                    if command.fill == Some(Color::new(0.0, 0.0, 1.0, 1.0)) =>
                {
                    Some(command)
                }
                _ => None,
            })
            .expect("final sheet surface");
        assert!((final_rect.rect.y - target.y).abs() < 1e-3);
        assert!((final_rect.opacity - 1.0).abs() < 1e-4);
        assert!(!renderer.motion_active());
    }

    #[test]
    fn reduced_motion_snaps_overlays_and_stops_motion() {
        let tree_without = root(vec![CoreNode::new("content", Role::Text, "Hi")]);
        let tree_with = root(vec![CoreNode::new("dialog", Role::Dialog, "Dialog").style(
            trel_core::NodeStyle::new()
                .with_width(Dimension::px(160.0))
                .with_height(Dimension::px(80.0))
                .background(ColorRef::hex("#ff0000")),
        )]);
        let mut renderer = renderer(tree_without);
        renderer.set_interactive_motion(true);
        renderer.set_reduced_motion(true);
        renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        renderer.set_tree(tree_with);
        let (layout, scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let rect = layout.boxes.get("dialog").unwrap().rect;
        let command = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("reduced-motion dialog is final-state");
        assert!((command.opacity - 1.0).abs() < 1e-4);
        assert!(!renderer.motion_active());
        assert!(!renderer.advance_motion(0.05));
    }

    #[test]
    fn overlay_entrance_fades_opacity_in_with_interactive_motion() {
        let dialog_node = || {
            CoreNode::new("dialog", Role::Dialog, "Dialog")
                .description("modal")
                .style(
                    trel_core::NodeStyle::new()
                        .with_width(Dimension::px(160.0))
                        .with_height(Dimension::px(80.0))
                        .background(ColorRef::hex("#ff0000")),
                )
        };
        let tree_without = root(vec![CoreNode::new("content", Role::Text, "Hi")]);
        let tree_with = root(vec![dialog_node()]);

        // Initial overlay presence is final-state (fully visible).
        let mut initial = renderer(tree_with.clone());
        initial.set_interactive_motion(true);
        let (layout, initial_scene) = initial.build_scene(Size::new(400.0, 300.0), 1.0);
        let rect = layout.boxes.get("dialog").unwrap().rect;
        let command = initial_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("initial dialog command");
        assert!((command.opacity - 1.0).abs() < 1e-4);
        assert!(!initial.motion_active());

        // A newly appearing overlay fades in.
        let mut renderer = renderer(tree_without);
        renderer.set_interactive_motion(true);
        renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        renderer.set_tree(tree_with);
        let (layout, hidden_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let rect = layout.boxes.get("dialog").unwrap().rect;
        assert!(
            hidden_scene.commands.iter().all(|command| match command {
                SceneCommand::Rect(command) => command.rect != rect,
                _ => true,
            }),
            "entering overlay starts fully transparent"
        );
        assert!(renderer.motion_active());

        renderer.advance_motion(0.09);
        let (_, mid_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let mid_command = mid_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("mid dialog command");
        assert!(mid_command.opacity > 0.0 && mid_command.opacity < 1.0);

        renderer.advance_motion(0.2);
        let (_, final_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let final_command = final_scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(command) if command.rect == rect => Some(command),
                _ => None,
            })
            .expect("final dialog command");
        assert!((final_command.opacity - 1.0).abs() < 1e-4);
        assert!(!renderer.motion_active());
    }

    #[test]
    fn tooltip_is_visible_only_while_its_trigger_is_hovered_or_focused() {
        let trigger = CoreNode::new("trigger", Role::Button, "Trigger")
            .action(Action::Click)
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(120.0))
                    .with_height(Dimension::px(36.0))
                    .background(ColorRef::token("surface.canvas")),
            )
            .child(
                CoreNode::new("tip", Role::Tooltip, "Helpful hint").style(
                    trel_core::NodeStyle::new()
                        .with_width(Dimension::px(140.0))
                        .with_height(Dimension::px(28.0)),
                ),
            );
        let mut renderer = renderer(root(vec![trigger]));
        let has_tooltip_text = |scene: &Scene| {
            scene.commands.iter().any(|command| {
                matches!(command, SceneCommand::Text(text) if text.text.contains("Helpful hint"))
            })
        };

        let (layout, hidden_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            !has_tooltip_text(&hidden_scene),
            "idle tooltip must stay hidden"
        );
        let effective = renderer.effective_tree();
        let overrides = renderer.build_style_overrides(&effective);
        assert_eq!(
            overrides.get("tip").and_then(|style| style.opacity),
            Some(0.0),
            "hidden tooltip gets a zero-opacity style override"
        );

        let trigger_rect = layout.boxes.get("trigger").expect("trigger box").rect;
        renderer.handle_event(
            InputEvent::PointerMove {
                position: trigger_rect.center(),
            },
            &layout,
        );
        let (_, hover_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            has_tooltip_text(&hover_scene),
            "hovering the trigger shows its tooltip"
        );

        renderer.handle_event(
            InputEvent::PointerMove {
                position: Point::new(399.0, 299.0),
            },
            &layout,
        );
        let (_, hidden_again) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            !has_tooltip_text(&hidden_again),
            "tooltip hides again after hover leaves"
        );

        renderer.handle_event(
            InputEvent::KeyPress {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                text: None,
            },
            &layout,
        );
        assert_eq!(renderer.input.focused.as_deref(), Some("trigger"));
        let (_, focus_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            has_tooltip_text(&focus_scene),
            "focusing the trigger shows its tooltip"
        );
    }

    fn edit_text_input_tree() -> SemanticTree {
        root(vec![CoreNode::new("name", Role::TextInput, "Name")
            .value("Ada")
            .action(Action::SetText)
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(220.0))
                    .with_height(Dimension::px(36.0)),
            )])
    }

    fn overlay_rect_for(scene: &Scene, z_index: i32) -> Option<&RectCommand> {
        scene.commands.iter().find_map(|command| match command {
            SceneCommand::Rect(command) if command.z_index == z_index => Some(command),
            _ => None,
        })
    }

    #[test]
    fn focused_input_scene_paints_a_caret_at_the_edit_position() {
        let mut renderer = renderer(edit_text_input_tree());
        renderer.input.focused = Some("name".to_string());
        renderer.input.edits.insert(
            "name".to_string(),
            EditState {
                value: "Ada".to_string(),
                caret: 0,
                selection_anchor: None,
                composing: None,
            },
        );

        let (layout, scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let content = layout.boxes.get("name").expect("name box").content_rect;
        let caret = overlay_rect_for(&scene, EDIT_CARET_Z).expect("caret rect");
        assert!(caret.rect.width > 0.0 && caret.rect.width <= 2.0);
        assert!(caret.rect.height > 0.0);
        assert!(caret.fill.is_some());
        assert!(
            (caret.rect.x - content.x).abs() < 0.5,
            "caret at start should align with content left: {} vs {}",
            caret.rect.x,
            content.x
        );

        renderer.input.edits.get_mut("name").unwrap().caret = 3;
        let (_, end_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let end_caret = overlay_rect_for(&end_scene, EDIT_CARET_Z).expect("end caret rect");
        assert!(
            end_caret.rect.x > caret.rect.x,
            "caret at end should move right: {} -> {}",
            caret.rect.x,
            end_caret.rect.x
        );

        renderer.set_caret_visible(false);
        let (_, hidden_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            overlay_rect_for(&hidden_scene, EDIT_CARET_Z).is_none(),
            "hidden caret should not emit a caret rect"
        );
        renderer.set_caret_visible(true);

        renderer.input.focused = None;
        let (_, unfocused_scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(unfocused_scene
            .commands
            .iter()
            .all(|command| command.z_index() < EDIT_SELECTION_Z));
    }

    #[test]
    fn focused_input_selection_paints_translucent_highlight() {
        let mut renderer = renderer(edit_text_input_tree());
        renderer.input.focused = Some("name".to_string());
        renderer.input.edits.insert(
            "name".to_string(),
            EditState {
                value: "Ada".to_string(),
                caret: 3,
                selection_anchor: Some(0),
                composing: None,
            },
        );
        let (_, scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let selection = overlay_rect_for(&scene, EDIT_SELECTION_Z).expect("selection rect");
        let fill = selection.fill.expect("selection fill");
        assert!((fill.a - 0.25).abs() < 1e-3, "selection alpha {}", fill.a);
        assert!(selection.rect.width > 1.0);
        assert!(selection.rect.height > 0.0);
        assert!(
            overlay_rect_for(&scene, EDIT_CARET_Z).is_some(),
            "selection still paints the caret"
        );
    }

    #[test]
    fn focused_input_ime_preedit_paints_underline_and_updates_text() {
        let mut renderer = renderer(edit_text_input_tree());
        renderer.input.focused = Some("name".to_string());
        renderer.input.edits.insert(
            "name".to_string(),
            EditState {
                value: "Ada".to_string(),
                caret: 3,
                selection_anchor: None,
                composing: None,
            },
        );
        renderer.input.preedit = Some("にほ".to_string());
        let (_, scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        assert!(
            scene.commands.iter().any(|command| matches!(
                command,
                SceneCommand::Text(text) if text.text.contains("Adaにほ")
            )),
            "effective preedit text should be painted"
        );
        let underline = overlay_rect_for(&scene, EDIT_PREEDIT_Z).expect("preedit underline");
        assert!(underline.rect.width > 0.0);
        assert!((underline.rect.height - 2.0).abs() < 1e-3);
        assert!(underline.fill.is_some());
        let caret = overlay_rect_for(&scene, EDIT_CARET_Z).expect("caret");
        assert!(
            caret.rect.x >= underline.rect.x,
            "caret should sit at or after the preedit start"
        );
    }

    #[test]
    fn edit_overlay_is_clipped_to_the_input_box() {
        let tree = root(vec![CoreNode::new("name", Role::TextInput, "Name")
            .value("Ada")
            .action(Action::SetText)
            .style(
                trel_core::NodeStyle::new()
                    .with_width(Dimension::px(80.0))
                    .with_height(Dimension::px(28.0))
                    .overflow(trel_core::Overflow::Hidden),
            )]);
        let mut renderer = renderer(tree);
        renderer.input.focused = Some("name".to_string());
        renderer.input.edits.insert(
            "name".to_string(),
            EditState {
                value: "a very long value that overflows".to_string(),
                caret: 33,
                selection_anchor: Some(0),
                composing: None,
            },
        );
        let (layout, scene) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
        let box_rect = layout.boxes.get("name").unwrap().rect;
        for z in [EDIT_SELECTION_Z, EDIT_CARET_Z] {
            let rect = overlay_rect_for(&scene, z).expect("overlay rect");
            let clip = rect.clip.expect("overlay clip");
            assert!(clip.width <= box_rect.width + 0.01);
            assert!(
                rect.rect.intersect(clip).is_some(),
                "overlay should be clipped to input bounds"
            );
        }
    }
}
