//! Stateful GPUI renderer used by [`crate::TrelView`].
//!
//! The static [`super::render_node`] path remains available for previews. This
//! module adds native text editing + IME, focus rings and traversal, modal
//! focus traps with restore, and dedicated renderers for overlays, forms and
//! navigation roles. The semantic tree is never mutated: edits are reported
//! through `RenderOptions::on_text_change` and actions through `on_action`.

use std::collections::HashSet;
use std::ops::Range;
use std::time::Duration;

use gpui::{
    anchored, div, point, prelude::*, px, relative, size, AnimationExt, AnyElement, App, Bounds,
    ClipboardItem, Context, Div, ElementInputHandler, Entity, EntityInputHandler, FocusHandle,
    IntoElement, KeyDownEvent, MouseButton, Pixels, Point, SharedString, Stateful, TextInputAction,
    TextInputConfiguration, TextRun, UTF16Selection, Window,
};
use trel_core::{Action, Node, Overflow, Role, StyleState};

use crate::animation::{
    gpui_animation, interaction_graph, InteractionKind, InteractionTarget, MotionSpec, MotionSpeed,
};
use crate::components::dispatch::RenderKind;
use crate::components::more::apply_box_constraints;
use crate::components::render::{
    button_label, field_error, field_header, field_options, hoverable, is_primary_heuristic,
    join_label_value, preferred_action, styled_text, ActionCallback, ActionEvent, RenderContext,
};
use crate::components::stateful_editor::{
    build_input_runs, caret_offset, char_index_to_byte, display_text_for, hit_test_text_index,
    InputVisualStyle,
};
use crate::components::style::{
    apply_label_text_style, apply_style, apply_text_style, background_color, background_fill_or,
    border_color, border_width, definite_length, foreground_color, resolve_declared_style,
    resolve_icon_button_style, resolve_node_style_with_overrides, resolve_with_selected,
    state_background, state_border, uniform_radius, wrap_explicit_style,
};
use crate::drag::{hit_test_drop_target, DragDropEvent};
use crate::focus;
use crate::icons;
use crate::interaction::{apply_edit_key, byte_to_utf16, utf16_range_to_byte, EditBuffer, EditKey};
use crate::layout::{self, Align};
use crate::overlay::{self, OverlaySide};
use crate::state::{InputLayoutCache, ViewState};
use crate::text::TypeScale;
use crate::theme::{Color, ResolvedTheme};
use crate::view::TrelView;
use crate::virtual_scroll::{
    node_virtual_config, VirtualListState, VirtualRenderStats, VirtualScrollOptions,
};

/// Borrowed context for stateful node rendering.
pub(crate) struct RenderCtx<'a> {
    pub theme: &'a ResolvedTheme,
    pub root: &'a Node,
    pub state: &'a mut ViewState,
    pub view: Entity<TrelView>,
    pub cx: &'a mut App,
    pub on_action: Option<&'a ActionCallback>,
    pub allow_local_images: bool,
    pub virtual_scroll: VirtualScrollOptions,
    pub scale_factor: f32,
    /// Hierarchical synthetic AccessKit subtree published by the root
    /// container while GPUI accessibility is active.
    pub a11y: crate::accessibility::SyntheticSubtree,
}

pub(crate) fn emit_click_listener(
    element: Stateful<Div>,
    ctx: &RenderCtx<'_>,
    node: &Node,
    preferred: &[Action],
) -> Stateful<Div> {
    let Some(callback) = ctx.on_action else {
        return element;
    };
    let Some(action) = preferred_action(node, preferred) else {
        return element;
    };
    let event = ActionEvent {
        node_id: node.id.clone(),
        role: node.role,
        action,
        arg: None,
    };
    let callback = callback.clone();
    element.cursor_pointer().on_click(move |_, _, _| {
        callback(event.clone());
    })
}

pub(crate) fn focus_mouse_binding(
    element: Stateful<Div>,
    view: Entity<TrelView>,
    id: String,
    handle: FocusHandle,
) -> Stateful<Div> {
    element.on_mouse_down(MouseButton::Left, move |_, window, cx| {
        view.update(cx, |view, cx| {
            view.set_focused_id(id.clone(), cx);
        });
        window.focus(&handle, cx);
    })
}

pub(crate) fn with_focus_ring<E: Styled>(element: E, focused: bool, theme: &ResolvedTheme) -> E {
    if focused {
        element
            .border_color(theme.colors.focus_ring.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui())
    } else {
        element
    }
}

/// Applies a short pressed-state feedback animation driven by the semantic
/// `pressed` mirror and theme motion tokens. GPUI handles reduced motion by
/// resolving one-shot animations to their end state.
fn press_motion<E: Styled + IntoElement + 'static>(
    element: E,
    node: &Node,
    theme: &ResolvedTheme,
) -> AnyElement {
    let spec = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Fast);
    let pressed = node.state.pressed;
    element
        .with_animation(
            format!("{}::press::{}", node.id, pressed),
            gpui_animation(spec),
            move |el, t| el.opacity(if pressed { 0.82 + 0.18 * t } else { 1.0 }),
        )
        .into_any_element()
}

/// A zero-size-in-flow absolute canvas that records the node's bounds so
/// anchored overlays can attach to the right element.
pub(crate) fn bounds_probe(ctx: &RenderCtx<'_>, id: &str) -> AnyElement {
    let map = ctx.state.anchor_bounds.clone();
    let view_id = ctx.view.entity_id();
    let node_id = id.to_string();
    gpui::canvas(
        move |bounds, _window, cx| {
            let changed = {
                let mut map = map.borrow_mut();
                match map.get(&node_id) {
                    Some(previous) if *previous == bounds => false,
                    _ => {
                        map.insert(node_id.clone(), bounds);
                        true
                    }
                }
            };
            if changed {
                cx.notify(view_id);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top(px(0.0))
    .left(px(0.0))
    .size_full()
    .into_any_element()
}

pub(crate) fn probeable<E: ParentElement>(element: E, ctx: &RenderCtx<'_>, id: &str) -> E {
    element.child(bounds_probe(ctx, id))
}

// ---- View entry point -------------------------------------------------------

pub(crate) fn render_view(
    view: &mut TrelView,
    window: &mut Window,
    cx: &mut Context<TrelView>,
) -> AnyElement {
    if view.reduced_motion {
        cx.set_reduce_motion(true);
    }
    view.ensure_window_integration(window, cx);
    view.drain_ole_drops(cx);
    view.state.sync_focus_from_window(window);

    // Reset local dismissal when the host removes an overlay or collapses it
    // with `expanded = false`, so re-opening later shows it again.
    let present = focus::overlay_ids(&view.tree.root);
    let all_ids: HashSet<String> = view
        .tree
        .root
        .flatten()
        .into_iter()
        .map(|(node, _)| node.id.clone())
        .collect();
    view.state.dismissed.retain(|id| all_ids.contains(id));
    view.state.forced_open.retain(|id| all_ids.contains(id));
    view.state.hover_cards.retain(|id| all_ids.contains(id));
    view.state
        .context_anchors
        .retain(|id, _| present.contains(id) && all_ids.contains(id));
    view.state.toast_scheduled.retain(|id| all_ids.contains(id));
    view.state
        .value_previews
        .retain(|id, _| all_ids.contains(id));
    view.state
        .virtual_lists
        .borrow_mut()
        .retain(|id, _| all_ids.contains(id));
    view.state.kinetic_lists.retain(|id| all_ids.contains(id));
    view.state
        .rich_markdown
        .borrow_mut()
        .retain(|id, _| all_ids.contains(id));
    view.state.hovered_toasts.retain(|id| all_ids.contains(id));
    view.state
        .toast_remaining
        .retain(|id, _| all_ids.contains(id));
    view.state.upload_files.retain(|id, _| all_ids.contains(id));
    // Prune local toggle/expand previews whose node vanished or whose tree
    // baseline changed (host wins on update).
    let nodes_by_id: std::collections::HashMap<String, Node> = view
        .tree
        .root
        .flatten()
        .into_iter()
        .map(|(node, _)| (node.id.clone(), node.clone()))
        .collect();
    view.state.prune_previews(&nodes_by_id);
    if let Some(entered) = view.state.hover_card_entered.clone() {
        if !all_ids.contains(&entered) {
            view.state.hover_card_entered = None;
        }
    }
    if let Some(open) = view.state.submenu_open.clone() {
        if !all_ids.contains(&open) {
            view.state.submenu_open = None;
        }
    }
    if let Some(anchor) = view.state.hover_anchor.clone() {
        if !all_ids.contains(&anchor) {
            view.state.hover_anchor = None;
        }
    }
    if let Some(source) = view.state.drag.source_id().map(str::to_string) {
        if !all_ids.contains(&source) {
            view.state.drag.cancel();
        }
    }
    for (node, _) in view.tree.root.flatten() {
        if (focus::is_modal_role(node.role) || focus::is_popup_role(node.role))
            && node.role != Role::ContextMenu
            && node.state.expanded == Some(false)
        {
            view.state.dismissed.remove(&node.id);
        }
    }

    // Drop transient drafts for nodes that were removed or are no longer
    // editable, so re-adding a node starts from its semantic-tree value.
    let mut editable_ids: HashSet<&str> = HashSet::new();
    for (node, _) in view.tree.root.flatten() {
        if focus::is_editable(node) || node.role == Role::CommandPalette {
            editable_ids.insert(node.id.as_str());
        }
    }
    view.state
        .edits
        .retain(|id, _| editable_ids.contains(id.as_str()));
    view.state
        .palette_selection
        .retain(|id, _| editable_ids.contains(id.as_str()));

    // Initialize/sync text drafts with the semantic tree values.
    for (node, _) in view.tree.root.flatten() {
        if focus::is_editable(node) {
            let value = node.value.clone().unwrap_or_default();
            let entry = view
                .state
                .edits
                .entry(node.id.clone())
                .or_insert_with(|| EditBuffer::new(value.clone()));
            entry.sync_external(&value);
        } else if node.role == Role::CommandPalette {
            view.state
                .edits
                .entry(node.id.clone())
                .or_insert_with(|| EditBuffer::new(""));
        }
    }

    if let Some(focused) = view.state.focused.clone() {
        if view.tree.find(&focused).is_none() {
            view.state.focused = None;
        }
    }

    // Handle modal open/close transitions: focus moves into a newly opened
    // modal and is restored when the modal disappears.
    let active = focus::active_modal(&view.tree.root, &view.state.dismissed).map(|n| n.id.clone());
    if active != view.state.known_modal {
        let old = view.state.known_modal.clone();
        view.state.known_modal = active.clone();
        match active {
            Some(id) => {
                if old.is_none() {
                    view.state.previous_focus = view.state.focused.clone();
                }
                let target = match view.tree.find(&id) {
                    Some(modal) if modal.role == Role::CommandPalette => Some(id.clone()),
                    Some(modal) => focus::focusable_ids(modal, &view.state.dismissed)
                        .first()
                        .cloned()
                        .or_else(|| Some(id.clone())),
                    None => None,
                };
                if let Some(target) = target {
                    schedule_focus(cx, target, window);
                }
            }
            None => {
                if let Some(previous) = view.state.previous_focus.take() {
                    if view.tree.find(&previous).is_some() {
                        schedule_focus(cx, previous, window);
                    }
                }
            }
        }
    }

    view.schedule_toast_timers(window, cx);
    let scale_factor = window.scale_factor();
    let a11y = if window.is_a11y_active() {
        let bounds_map = {
            let anchors = view.state.anchor_bounds.borrow();
            crate::accessibility::physical_bounds_map(&anchors, scale_factor)
        };
        let subtree =
            crate::accessibility::synthetic_subtree(&view.tree, |id| bounds_map.get(id).copied());
        let weak_view = cx.weak_entity();
        for spec in crate::accessibility::synthetic_actions(&view.tree) {
            let spec_for_listener = spec.clone();
            let node_id = crate::accessibility::synthetic_node_id(&spec.node_id);
            let weak = weak_view.clone();
            window.on_a11y_action(node_id, spec.a11y_action, move |data, window, cx| {
                let _ = weak.update(cx, |view, view_cx| {
                    view.apply_synthetic_action(&spec_for_listener, data, window, view_cx);
                });
            });
        }
        subtree
    } else {
        crate::accessibility::SyntheticSubtree::default()
    };
    let entity = cx.entity();
    let TrelView {
        tree,
        theme,
        state,
        on_action,
        allow_local_images,
        virtual_scroll,
        ..
    } = view;
    let mut ctx = RenderCtx {
        theme,
        root: &tree.root,
        state,
        view: entity,
        cx,
        on_action: on_action.as_ref(),
        allow_local_images: *allow_local_images,
        virtual_scroll: *virtual_scroll,
        scale_factor,
        a11y,
    };
    render_window(&tree.root, &mut ctx)
}

fn schedule_focus(cx: &mut Context<TrelView>, target: String, window: &Window) {
    let entity = cx.entity();
    window.defer(cx, move |window, cx| {
        let handle = entity.update(cx, |view, cx| {
            view.state.focused = Some(target.clone());
            let handle = view.state.focus_handles.get(&target).cloned();
            cx.notify();
            handle
        });
        if let Some(handle) = handle {
            handle.focus(window, cx);
        }
    });
}

// ---- Event handlers on TrelView ---------------------------------------------

impl TrelView {
    pub(crate) fn set_focused_id(&mut self, id: String, cx: &mut Context<Self>) {
        if self.state.focused.as_deref() != Some(id.as_str()) {
            if let Some(previous) = self.state.focused.as_deref() {
                if let Some(edit) = self.state.edits.get_mut(previous) {
                    edit.unmark();
                }
            }
        }
        self.state.focused = Some(id);
        cx.notify();
    }

    pub(crate) fn focus_node(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self
            .state
            .focus_handles
            .get(id)
            .cloned()
            .unwrap_or_else(|| {
                let handle = cx.focus_handle();
                self.state
                    .focus_handles
                    .insert(id.to_string(), handle.clone());
                handle
            });
        self.set_focused_id(id.to_string(), cx);
        window.focus(&handle, cx);
    }

    pub(crate) fn blur_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.state.focused.take() {
            if let Some(edit) = self.state.edits.get_mut(&previous) {
                edit.unmark();
            }
        }
        window.blur(cx);
        cx.notify();
    }

    pub(crate) fn emit_action_event(&mut self, event: ActionEvent) {
        if let Some(callback) = &self.on_action {
            callback(event);
        }
    }

    /// Applies an AccessKit action request identified by semantic node id.
    ///
    /// This is the same path used by the `Window::on_a11y_action` listeners
    /// registered while GPUI accessibility is active, exposed for hosts and
    /// tests that dispatch accessibility actions directly. Local renderer
    /// effects run when applicable: `Focus` moves native GPUI keyboard focus to
    /// an enabled/focusable node, and `SetValue`/`SetText` with a value updates
    /// the editable draft (including `on_text_change` and text-input
    /// notifications) or a supported control preview. `RenderOptions::on_action`
    /// always receives the corresponding [`ActionEvent`] and argument. Returns
    /// `false` for unknown nodes or unsupported/undeclared actions.
    #[doc(hidden)]
    pub fn handle_accessibility_action(
        &mut self,
        node_id: &str,
        a11y_action: accesskit::Action,
        data: Option<&accesskit::ActionData>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(node) = self.tree.find(node_id).cloned() else {
            return false;
        };
        let spec = match a11y_action {
            accesskit::Action::Click => {
                let action = if node.actions.contains(&Action::Click) {
                    Action::Click
                } else if node.actions.contains(&Action::Press) {
                    Action::Press
                } else {
                    return false;
                };
                crate::accessibility::SyntheticAction {
                    node_id: node.id.clone(),
                    role: node.role,
                    a11y_action,
                    action,
                    reads_value_data: false,
                }
            }
            accesskit::Action::Focus => {
                if !node.actions.contains(&Action::Focus) {
                    return false;
                }
                crate::accessibility::SyntheticAction {
                    node_id: node.id.clone(),
                    role: node.role,
                    a11y_action,
                    action: Action::Focus,
                    reads_value_data: false,
                }
            }
            accesskit::Action::SetValue => {
                let action = if node.actions.contains(&Action::SetValue) {
                    Action::SetValue
                } else if node.actions.contains(&Action::SetText) {
                    Action::SetText
                } else {
                    return false;
                };
                crate::accessibility::SyntheticAction {
                    node_id: node.id.clone(),
                    role: node.role,
                    a11y_action,
                    action,
                    reads_value_data: true,
                }
            }
            accesskit::Action::ScrollIntoView => {
                if !node.actions.contains(&Action::ScrollIntoView) {
                    return false;
                }
                crate::accessibility::SyntheticAction {
                    node_id: node.id.clone(),
                    role: node.role,
                    a11y_action,
                    action: Action::ScrollIntoView,
                    reads_value_data: false,
                }
            }
            _ => return false,
        };
        self.apply_synthetic_action(&spec, data, window, cx);
        true
    }

    pub(crate) fn apply_synthetic_action(
        &mut self,
        spec: &crate::accessibility::SyntheticAction,
        data: Option<&accesskit::ActionData>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let event = crate::accessibility::action_event_for(spec, data);
        let Some(node) = self.tree.find(&spec.node_id).cloned() else {
            self.emit_action_event(event);
            return;
        };
        if node.state.enabled {
            match spec.action {
                Action::Focus => {
                    if focus::is_focusable(&node, &self.state.dismissed) {
                        self.focus_node(&spec.node_id, window, cx);
                    }
                }
                Action::SetValue | Action::SetText => {
                    if let Some(value) = event.arg.clone() {
                        self.apply_accessibility_value(&node, &value, window, cx);
                    }
                }
                _ => {}
            }
        }
        self.emit_action_event(event);
    }

    fn apply_accessibility_value(
        &mut self,
        node: &Node,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if focus::is_editable(node) || node.role == Role::CommandPalette {
            if !self.state.edits.contains_key(&node.id) {
                let initial = if node.role == Role::CommandPalette {
                    String::new()
                } else {
                    node.value.clone().unwrap_or_default()
                };
                self.state
                    .edits
                    .insert(node.id.clone(), EditBuffer::new(initial));
            }
            let max_chars = field_options(node).max_length;
            let had_mark = self
                .state
                .edits
                .get(&node.id)
                .is_some_and(|edit| edit.marked.is_some());
            let changed = self
                .state
                .edits
                .get_mut(&node.id)
                .map(|edit| edit.set_text(value, max_chars))
                .unwrap_or(false);
            if changed || had_mark {
                self.notify_edit_changed(&node.id, window, cx);
            }
            self.notify_selection_changed(&node.id, window, cx);
            if !changed && !had_mark {
                cx.notify();
            }
            return;
        }
        match node.role {
            Role::Checkbox | Role::Radio | Role::Switch => {
                if let Some(checked) = parse_accessibility_bool(value) {
                    self.set_toggle_preview(&node.id, checked, cx);
                }
            }
            Role::Slider => {
                if let Ok(raw) = value.trim().parse::<f32>() {
                    if raw.is_finite() {
                        let (min, max, step, _current, _suffix) =
                            crate::components::extra::slider_parts(node);
                        let mut next = raw.clamp(min, max);
                        if step > 0.0 {
                            next = min + ((next - min) / step).round() * step;
                            next = next.clamp(min, max);
                        }
                        self.set_control_preview(
                            &node.id,
                            node.role,
                            crate::components::extra::format_number(next),
                            cx,
                        );
                    }
                }
            }
            Role::Rating => {
                if let Ok(raw) = value.trim().parse::<f32>() {
                    if raw.is_finite() {
                        let max = crate::components::more::rating_max(node);
                        let rating = raw.round().clamp(0.0, max as f32) as usize;
                        self.set_control_preview(&node.id, node.role, rating.to_string(), cx);
                    }
                }
            }
            Role::Pagination => {
                if let Ok(raw) = value.trim().parse::<usize>() {
                    let (_current, pages) = crate::components::extra::pagination_state(node);
                    let page = raw.clamp(1, pages);
                    self.set_control_preview(&node.id, node.role, page.to_string(), cx);
                }
            }
            Role::DatePicker | Role::Calendar => {
                if let Some(date) = crate::calendar::CivilDate::parse(value.trim()) {
                    self.set_control_preview(&node.id, node.role, date.format(), cx);
                }
            }
            Role::TimePicker => {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    self.set_control_preview(&node.id, node.role, trimmed.to_string(), cx);
                }
            }
            Role::Combobox => {
                let options = crate::components::more::combobox_options(node);
                let trimmed = value.trim();
                if !trimmed.is_empty()
                    && (options.is_empty() || options.iter().any(|option| option == trimmed))
                {
                    self.set_control_preview(&node.id, node.role, trimmed.to_string(), cx);
                }
            }
            Role::ColorPicker => {
                let trimmed = value.trim();
                if crate::theme::Color::parse(trimmed).is_some() {
                    self.set_control_preview(&node.id, node.role, trimmed.to_ascii_lowercase(), cx);
                }
            }
            Role::Carousel => {
                if let Ok(index) = value.trim().parse::<usize>() {
                    if index < node.children.len() {
                        self.set_control_preview(&node.id, node.role, index.to_string(), cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn emit_submit(&mut self, node: &Node) {
        let Some(action) = preferred_action(node, &[Action::Press, Action::Click]) else {
            return;
        };
        let event = ActionEvent {
            node_id: node.id.clone(),
            role: node.role,
            action,
            arg: None,
        };
        self.emit_action_event(event);
    }

    fn report_text_change(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let event = {
            let Some(edit) = self.state.edits.get(node_id) else {
                return;
            };
            crate::components::TextChangeEvent {
                node_id: node_id.to_string(),
                text: edit.text.clone(),
                composing: edit.marked.is_some(),
            }
        };
        if self.tree.find(node_id).map(|node| node.role) == Some(Role::CommandPalette) {
            self.state.palette_selection.insert(node_id.to_string(), 0);
        }
        if let Some(callback) = &self.on_text_change {
            callback(event);
        }
        cx.notify();
    }

    pub(crate) fn dismiss_overlay_by_id(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.tree.find(id).cloned() else {
            return;
        };
        if node.role == Role::CommandPalette {
            if let Some(edit) = self.state.edits.get_mut(id) {
                edit.text.clear();
                edit.selection = crate::interaction::TextSelection::ZERO;
                edit.unmark();
            }
            self.state.palette_selection.remove(id);
        }
        self.state.dismissed.insert(id.to_string());
        self.state.forced_open.remove(id);
        self.state.context_anchors.remove(id);
        self.state.hover_cards.remove(id);
        if matches!(
            node.role,
            Role::Dialog | Role::Drawer | Role::BottomSheet | Role::ConfirmDialog
        ) {
            if let Some(action) = focus::dismiss_action(&node) {
                self.emit_action_event(action);
            }
        }
        if focus::is_modal_role(node.role) {
            if let Some(previous) = self.state.previous_focus.take() {
                if self.tree.find(&previous).is_some() {
                    self.focus_node(&previous, window, cx);
                } else {
                    self.blur_focus(window, cx);
                }
            } else {
                self.blur_focus(window, cx);
            }
        } else if let Some(focused) = self.state.focused.clone() {
            let inside = focused == id || node.find(&focused).is_some();
            if inside {
                if let Some(anchor) = focus::overlay_anchor_id(&self.tree.root, id) {
                    if focus::is_focusable(
                        self.tree.find(&anchor).unwrap_or(&node),
                        &self.state.dismissed,
                    ) {
                        self.focus_node(&anchor, window, cx);
                    } else {
                        self.blur_focus(window, cx);
                    }
                } else {
                    self.blur_focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn close_top_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(modal) = focus::active_modal(&self.tree.root, &self.state.dismissed).cloned() {
            self.dismiss_overlay_by_id(&modal.id, window, cx);
            return true;
        }
        // Popups: close the last visible non-dismissed one in tree order.
        let target = self
            .tree
            .root
            .flatten()
            .into_iter()
            .filter(|(node, _)| {
                matches!(
                    node.role,
                    Role::PopupMenu | Role::ContextMenu | Role::Popover | Role::HoverCard
                ) && node_visible(&self.tree.root, node, &self.state)
            })
            .map(|(node, _)| node.id.clone())
            .next_back();
        if let Some(id) = target {
            self.dismiss_overlay_by_id(&id, window, cx);
            return true;
        }
        false
    }

    pub(crate) fn hover_node(
        &mut self,
        id: &str,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        if hovered || self.state.hovered.as_deref() == Some(id) {
            let next = if hovered { Some(id.to_string()) } else { None };
            if self.state.hovered != next {
                self.state.hovered = next;
                changed = true;
            }
        }
        let attached: Vec<(String, Duration, Duration)> =
            if !hovered && self.state.hover_anchor.as_deref() != Some(id) {
                Vec::new()
            } else {
                self.tree
                    .root
                    .flatten()
                    .into_iter()
                    .filter(|(node, _)| {
                        node.role == Role::HoverCard
                            && focus::hover_card_trigger(&self.tree.root, &node.id).as_deref()
                                == Some(id)
                    })
                    .map(|(node, _)| {
                        let tokens = node.compile_props();
                        let delay = tokens
                            .u32("delay")
                            .map(|ms| Duration::from_millis(u64::from(ms)))
                            .unwrap_or(self.hover_card_delay);
                        let leave = tokens
                            .u32("leave-delay")
                            .map(|ms| Duration::from_millis(u64::from(ms)))
                            .unwrap_or(self.hover_card_leave_delay);
                        (node.id.clone(), delay, leave)
                    })
                    .collect()
            };
        if hovered {
            self.state.hover_serial = self.state.hover_serial.wrapping_add(1);
            self.state.hover_anchor = Some(id.to_string());
            for (card_id, delay, _) in attached {
                if self.state.hover_cards.contains(&card_id) {
                    continue;
                }
                if delay.is_zero() {
                    self.state.hover_cards.insert(card_id.clone());
                    self.state.dismissed.remove(&card_id);
                    self.state.forced_open.insert(card_id);
                    changed = true;
                    continue;
                }
                let anchor = id.to_string();
                let serial = self.state.hover_serial;
                cx.spawn_in(window, async move |weak, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = weak.update(cx, |view, cx| {
                        if view.state.hover_serial == serial
                            && view.state.hover_anchor.as_deref() == Some(anchor.as_str())
                            && view.tree.find(&card_id).is_some()
                            && view.state.hover_cards.insert(card_id.clone())
                        {
                            view.state.dismissed.remove(&card_id);
                            view.state.forced_open.insert(card_id);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        } else if self.state.hover_anchor.as_deref() == Some(id) {
            self.state.hover_anchor = None;
            self.state.hover_serial = self.state.hover_serial.wrapping_add(1);
            let serial = self.state.hover_serial;
            for (card_id, _, leave_delay) in attached {
                if self.state.hover_card_entered.as_deref() == Some(card_id.as_str()) {
                    continue;
                }
                if leave_delay.is_zero() {
                    if self.state.hover_cards.remove(&card_id) {
                        changed = true;
                    }
                    self.state.forced_open.remove(&card_id);
                } else {
                    let id_for_trigger = id.to_string();
                    cx.spawn_in(window, async move |weak, cx| {
                        cx.background_executor().timer(leave_delay).await;
                        let _ = weak.update(cx, |view, cx| {
                            if view.state.hover_serial == serial
                                && view.state.hover_anchor.as_deref()
                                    != Some(id_for_trigger.as_str())
                                && view.state.hover_card_entered.as_deref()
                                    != Some(card_id.as_str())
                            {
                                let removed = view.state.hover_cards.remove(&card_id);
                                let forced = view.state.forced_open.remove(&card_id);
                                if removed || forced {
                                    cx.notify();
                                }
                            }
                        });
                    })
                    .detach();
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn node_at_position(&self, position: Point<Pixels>) -> Option<String> {
        let bounds_map = self.state.anchor_bounds.borrow();
        let x = position.x.as_f32();
        let y = position.y.as_f32();
        let mut best: Option<(f32, String)> = None;
        for (node, _) in self.tree.root.flatten() {
            if let Some(bounds) = bounds_map.get(&node.id) {
                let width = bounds.size.width.as_f32();
                let height = bounds.size.height.as_f32();
                if width <= 0.0 || height <= 0.0 {
                    continue;
                }
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                if x >= left && x <= left + width && y >= top && y <= top + height {
                    let area = width * height;
                    if best
                        .as_ref()
                        .map(|(best_area, _)| area < *best_area)
                        .unwrap_or(true)
                    {
                        best = Some((area, node.id.clone()));
                    }
                }
            }
        }
        best.map(|(_, id)| id)
    }

    pub(crate) fn right_click(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let clicked = self
            .node_at_position(position)
            .unwrap_or_else(|| self.tree.root.id.clone());
        let Some(menu_id) = focus::context_menu_for_click(&self.tree.root, &clicked) else {
            return;
        };
        self.state.forced_open.insert(menu_id.clone());
        self.state.dismissed.remove(&menu_id);
        self.state.context_anchors.insert(menu_id, position);
        cx.notify();
    }

    pub(crate) fn begin_drag(
        &mut self,
        node_id: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.tree.find(node_id) else {
            return;
        };
        if !crate::drag::is_drag_source(node) {
            return;
        }
        self.state.drag.begin(node_id, position);
        cx.notify();
    }

    pub(crate) fn drag_pointer_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.state.drag.is_active() {
            return;
        }
        let threshold = self.drag_threshold;
        let mut changed = self.state.drag.pointer_moved(position, threshold);
        if self.state.drag.is_dragging() {
            let bounds_map = self.state.anchor_bounds.borrow();
            let source = self.state.drag.source_id().map(str::to_string);
            let candidates: Vec<(String, crate::overlay::Rect)> = self
                .tree
                .root
                .flatten()
                .into_iter()
                .filter(|(node, _)| {
                    crate::drag::is_drop_target_role(node.role) || node.state.drop_target
                })
                .filter_map(|(node, _)| {
                    bounds_map.get(&node.id).map(|bounds| {
                        (
                            node.id.clone(),
                            crate::overlay::Rect::new(
                                bounds.origin.x.as_f32(),
                                bounds.origin.y.as_f32(),
                                bounds.size.width.as_f32(),
                                bounds.size.height.as_f32(),
                            ),
                        )
                    })
                })
                .collect();
            let target = hit_test_drop_target(position, &candidates, source.as_deref());
            changed |= self.state.drag.set_target(target);
        }
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn drag_pointer_released(&mut self, cx: &mut Context<Self>) {
        if !self.state.drag.is_active() {
            return;
        }
        if let Some((source, target)) = self.state.drag.finish() {
            if let Some(event) = DragDropEvent::from_tree(&self.tree.root, &source, &target) {
                if let Some(callback) = &self.on_host_event {
                    callback(event.to_host_event(trel_core::DragPhase::Drop));
                }
                if let Some(callback) = &self.on_drag_drop {
                    callback(event);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.state.drag.is_active() {
            self.state.drag.cancel();
            cx.notify();
        }
    }

    pub(crate) fn scroll_node_by(
        &mut self,
        node_id: &str,
        delta_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut start_kinetic = false;
        {
            let mut lists = self.state.virtual_lists.borrow_mut();
            if let Some(state) = lists.get_mut(node_id) {
                state.scroll_by(delta_y);
                start_kinetic = state.kinetic_enabled && state.kinetic.is_active();
            }
        }
        if start_kinetic && self.state.kinetic_lists.insert(node_id.to_string()) {
            let id = node_id.to_string();
            cx.spawn_in(window, async move |weak, cx| {
                const FRAME: Duration = Duration::from_millis(16);
                loop {
                    cx.background_executor().timer(FRAME).await;
                    let keep = weak
                        .update(cx, |view, cx| {
                            let (changed, active) = {
                                let mut lists = view.state.virtual_lists.borrow_mut();
                                let Some(state) = lists.get_mut(&id) else {
                                    return false;
                                };
                                let before = state.offset;
                                state.tick_kinetic(FRAME);
                                let changed = (state.offset - before).abs() > 1e-4;
                                (changed, state.kinetic_enabled && state.kinetic.is_active())
                            };
                            if !active {
                                view.state.kinetic_lists.remove(&id);
                            }
                            if changed || !active {
                                cx.notify();
                            }
                            active
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn set_control_preview(
        &mut self,
        node_id: &str,
        role: Role,
        value: String,
        cx: &mut Context<Self>,
    ) {
        self.state
            .value_previews
            .insert(node_id.to_string(), value.clone());
        if let Some(callback) = &self.on_value_change {
            callback(crate::components::ValueChangeEvent {
                node_id: node_id.to_string(),
                role,
                value,
            });
        }
        cx.notify();
    }

    pub(crate) fn set_control_value(
        &mut self,
        node_id: &str,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let Some(role) = self.tree.find(node_id).map(|node| node.role) else {
            return;
        };
        self.set_control_preview(node_id, role, value, cx);
        if let Some(node) = self.tree.find(node_id).cloned() {
            if node.state.enabled {
                if let Some(action) = preferred_action(&node, &[Action::SetValue, Action::Click]) {
                    self.emit_action_event(ActionEvent {
                        node_id: node.id.clone(),
                        role,
                        action,
                        arg: None,
                    });
                }
            }
        }
    }

    /// Updates a Checkbox/Radio/Switch local preview and reports the change
    /// through `on_value_change` without emitting a semantic action event.
    pub(crate) fn set_toggle_preview(
        &mut self,
        node_id: &str,
        value: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.tree.find(node_id).cloned() else {
            return;
        };
        if !node.state.enabled {
            return;
        }
        if node.role == Role::Radio && value {
            let others: Vec<(String, bool)> = self
                .tree
                .root
                .flatten()
                .into_iter()
                .filter(|(other, _)| other.role == Role::Radio && other.id != node.id)
                .map(|(other, _)| (other.id.clone(), other.state.checked.unwrap_or(false)))
                .collect();
            for (other_id, other_base) in others {
                let preview_checked = self
                    .state
                    .toggle_previews
                    .get(&other_id)
                    .is_some_and(|preview| preview.value);
                if other_base || preview_checked {
                    self.state.toggle_previews.insert(
                        other_id,
                        crate::state::TogglePreview {
                            value: false,
                            base: other_base,
                        },
                    );
                }
            }
        }
        let base = node.state.checked.unwrap_or(false);
        self.state
            .toggle_previews
            .insert(node.id.clone(), crate::state::TogglePreview { value, base });
        if let Some(callback) = &self.on_value_change {
            callback(crate::components::ValueChangeEvent {
                node_id: node.id.clone(),
                role: node.role,
                value: value.to_string(),
            });
        }
        cx.notify();
    }

    pub(crate) fn begin_slider_drag(&mut self, node_id: &str, value: f32, cx: &mut Context<Self>) {
        self.state.slider_drag = Some(node_id.to_string());
        self.set_control_value(node_id, crate::components::extra::format_number(value), cx);
    }

    pub(crate) fn update_slider_drag(&mut self, node_id: &str, value: f32, cx: &mut Context<Self>) {
        if self.state.slider_drag.as_deref() == Some(node_id) {
            self.set_control_value(node_id, crate::components::extra::format_number(value), cx);
        }
    }

    pub(crate) fn end_slider_drag(&mut self, node_id: &str, cx: &mut Context<Self>) {
        if self.state.slider_drag.as_deref() == Some(node_id) {
            self.state.slider_drag = None;
            cx.notify();
        }
    }

    pub(crate) fn handle_files_dropped(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        // Route dropped paths to locally rendered Upload drop zones, honoring
        // their `accept` filter, and keep the global host callback boundary.
        let uploads: Vec<(String, String)> = self
            .tree
            .root
            .flatten()
            .into_iter()
            .filter(|(node, _)| node.role == Role::Upload && node.state.enabled)
            .map(|(node, _)| {
                (
                    node.id.clone(),
                    crate::components::more::upload_accept(node),
                )
            })
            .collect();
        let mut changed = false;
        for (id, accept) in uploads {
            let accepted: Vec<std::path::PathBuf> = paths
                .iter()
                .filter(|path| crate::components::more::upload_accepts(path, &accept))
                .cloned()
                .collect();
            if !accepted.is_empty() {
                let entry = self.state.upload_files.entry(id).or_default();
                entry.extend(accepted);
                if entry.len() > 256 {
                    let drain = entry.len() - 256;
                    entry.drain(0..drain);
                }
                changed = true;
            }
        }
        if let Some(callback) = &self.on_files_dropped {
            callback(crate::components::FilesDroppedEvent { paths });
        }
        if changed {
            cx.notify();
        }
    }

    /// Stores picked/dropped files for one Upload node and optionally reports
    /// them through the host `on_files_dropped` callback.
    pub(crate) fn accept_upload_files(
        &mut self,
        node_id: &str,
        paths: Vec<std::path::PathBuf>,
        report_host: bool,
        cx: &mut Context<Self>,
    ) {
        let accept = self
            .tree
            .find(node_id)
            .filter(|node| node.role == Role::Upload && node.state.enabled)
            .map(crate::components::more::upload_accept)
            .unwrap_or_default();
        let accepted: Vec<std::path::PathBuf> = paths
            .iter()
            .filter(|path| crate::components::more::upload_accepts(path, &accept))
            .cloned()
            .collect();
        if accepted.is_empty() {
            return;
        }
        let entry = self
            .state
            .upload_files
            .entry(node_id.to_string())
            .or_default();
        entry.extend(accepted.clone());
        if entry.len() > 256 {
            let drain = entry.len() - 256;
            entry.drain(0..drain);
        }
        if report_host {
            if let Some(callback) = &self.on_files_dropped {
                callback(crate::components::FilesDroppedEvent { paths: accepted });
            }
        }
        cx.notify();
    }

    /// Toggles local preview state for Checkbox/Radio/Switch and reports the
    /// change via `on_value_change` plus the declared action callback.
    pub(crate) fn toggle_control(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let Some(node) = self.tree.find(node_id).cloned() else {
            return;
        };
        if !node.state.enabled {
            return;
        }
        match node.role {
            Role::Checkbox | Role::Radio | Role::Switch => {
                let current = self.state.effective_checked(&node);
                let next = if node.role == Role::Radio {
                    true
                } else {
                    !current
                };
                self.set_toggle_preview(node_id, next, cx);
                if let Some(action) = preferred_action(&node, &[Action::Click, Action::Select]) {
                    self.emit_action_event(ActionEvent {
                        node_id: node.id.clone(),
                        role: node.role,
                        action,
                        arg: None,
                    });
                }
            }
            Role::ExpansionTile | Role::TreeView => self.toggle_expansion(node_id, cx),
            Role::Combobox => self.cycle_combobox(node_id, cx),
            _ => {
                if let Some(event) = focus::activation_event(&node) {
                    self.emit_action_event(event);
                    cx.notify();
                }
            }
        }
    }

    pub(crate) fn cycle_combobox(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let Some(node) = self.tree.find(node_id).cloned() else {
            return;
        };
        if node.role != Role::Combobox || !node.state.enabled {
            return;
        }
        let options = crate::components::more::combobox_options(&node);
        if options.is_empty() {
            if let Some(event) = focus::activation_event(&node) {
                self.emit_action_event(event);
                cx.notify();
            }
            return;
        }
        let current = self
            .state
            .value_previews
            .get(node_id)
            .cloned()
            .or_else(|| node.value.clone())
            .unwrap_or_default();
        let index = options.iter().position(|option| *option == current);
        let next = match index {
            Some(index) => (index + 1) % options.len(),
            None => 0,
        };
        self.set_control_value(node_id, options[next].clone(), cx);
    }

    pub(crate) fn select_combobox_option(
        &mut self,
        node_id: &str,
        option: String,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.tree.find(node_id) else {
            return;
        };
        if node.role != Role::Combobox || !node.state.enabled {
            return;
        }
        self.set_control_value(node_id, option, cx);
    }

    /// Toggles a local expansion preview (ExpansionTile/TreeView rows).
    pub(crate) fn toggle_expansion(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let Some(node) = self.tree.find(node_id).cloned() else {
            return;
        };
        if !node.state.enabled {
            return;
        }
        let default = node.role != Role::ExpansionTile;
        let base = node.state.expanded;
        let current = self.state.effective_expanded(&node, default);
        let next = !current;
        self.state.expanded_previews.insert(
            node.id.clone(),
            crate::state::ExpandPreview { value: next, base },
        );
        if let Some(action) = preferred_action(&node, &[Action::Click, Action::Key]) {
            self.emit_action_event(ActionEvent {
                node_id: node.id.clone(),
                role: node.role,
                action,
                arg: None,
            });
        }
        cx.notify();
    }

    pub(crate) fn toggle_chat_fold(
        &mut self,
        key: &str,
        default_open: bool,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .state
            .chat_folds
            .get(key)
            .copied()
            .unwrap_or(default_open);
        self.state.chat_folds.insert(key.to_string(), !current);
        cx.notify();
    }

    pub(crate) fn set_submenu_open(&mut self, item_id: Option<String>, cx: &mut Context<Self>) {
        if self.state.submenu_open != item_id {
            self.state.submenu_open = item_id;
            cx.notify();
        }
    }

    pub(crate) fn toast_hover(&mut self, toast_id: &str, hovered: bool, cx: &mut Context<Self>) {
        let changed = if hovered {
            self.state.hovered_toasts.insert(toast_id.to_string())
        } else {
            self.state.hovered_toasts.remove(toast_id)
        };
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn hover_card_hover(
        &mut self,
        card_id: &str,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.hover_serial = self.state.hover_serial.wrapping_add(1);
        if hovered {
            self.state.hover_card_entered = Some(card_id.to_string());
            if self.state.hover_cards.insert(card_id.to_string()) {
                self.state.dismissed.remove(card_id);
                self.state.forced_open.insert(card_id.to_string());
            }
            cx.notify();
        } else {
            if self.state.hover_card_entered.as_deref() == Some(card_id) {
                self.state.hover_card_entered = None;
            }
            let Some(card) = self.tree.find(card_id).cloned() else {
                return;
            };
            let trigger = focus::hover_card_trigger(&self.tree.root, card_id);
            if trigger.as_deref().is_some()
                && self.state.hover_anchor.as_deref() != trigger.as_deref()
            {
                let delay = card
                    .compile_props()
                    .u32("leave-delay")
                    .map(|ms| Duration::from_millis(u64::from(ms)))
                    .unwrap_or(self.hover_card_leave_delay);
                self.schedule_hover_card_hide(card_id.to_string(), delay, window, cx);
            }
        }
    }

    fn schedule_hover_card_hide(
        &mut self,
        card_id: String,
        delay: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if delay.is_zero() {
            if self.state.hover_cards.remove(&card_id) {
                self.state.forced_open.remove(&card_id);
                cx.notify();
            }
            return;
        }
        let serial = self.state.hover_serial;
        cx.spawn_in(window, async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            let _ = weak.update(cx, |view, cx| {
                if view.state.hover_serial == serial
                    && view.state.hover_card_entered.as_deref() != Some(card_id.as_str())
                {
                    let trigger_still_hovered =
                        focus::hover_card_trigger(&view.tree.root, &card_id)
                            .map(|anchor| {
                                view.state.hover_anchor.as_deref() == Some(anchor.as_str())
                            })
                            .unwrap_or(false);
                    if !trigger_still_hovered {
                        let removed = view.state.hover_cards.remove(&card_id);
                        let forced = view.state.forced_open.remove(&card_id);
                        if removed || forced {
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn expire_toast(&mut self, node_id: &str, cx: &mut Context<Self>) {
        self.state.toast_scheduled.remove(node_id);
        self.state.toast_remaining.remove(node_id);
        self.state.hovered_toasts.remove(node_id);
        let Some(node) = self.tree.find(node_id) else {
            return;
        };
        if node.role != Role::Toast || !node.state.enabled || self.state.dismissed.contains(node_id)
        {
            return;
        }
        self.state.dismissed.insert(node_id.to_string());
        if let Some(callback) = &self.on_toast_dismiss {
            callback(crate::components::ToastDismissEvent {
                node_id: node_id.to_string(),
            });
        }
        cx.notify();
    }

    pub(crate) fn schedule_toast_timers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let toasts: Vec<(String, Duration)> = self
            .tree
            .root
            .flatten()
            .into_iter()
            .filter_map(|(node, _)| {
                if node.role != Role::Toast || !node.state.enabled {
                    return None;
                }
                let tokens = node.compile_props();
                let timeout = tokens
                    .u32("timeout")
                    .or_else(|| tokens.u32("auto-dismiss"))
                    .map(|ms| Duration::from_millis(u64::from(ms)))
                    .or(self.toast_auto_dismiss)?;
                Some((node.id.clone(), timeout))
            })
            .collect();
        for (id, delay) in toasts {
            if self.state.dismissed.contains(&id) {
                continue;
            }
            if !self.state.toast_scheduled.insert(id.clone()) {
                continue;
            }
            if delay.is_zero() {
                self.expire_toast(&id, cx);
                continue;
            }
            self.state.toast_remaining.insert(id.clone(), delay);
            // Timed toasts tick in small slices so hovering pauses the
            // remaining duration instead of restarting or expiring it.
            cx.spawn_in(window, async move |weak, cx| {
                const TICK: Duration = Duration::from_millis(10);
                loop {
                    let remaining = match weak
                        .update(cx, |view, _| view.state.toast_remaining.get(&id).copied())
                    {
                        Ok(Some(remaining)) if !remaining.is_zero() => remaining,
                        _ => break,
                    };
                    let step = remaining.min(TICK);
                    cx.background_executor().timer(step).await;
                    let keep = weak
                        .update(cx, |view, cx| {
                            if view.state.dismissed.contains(&id)
                                || view.tree.find(&id).map(|node| node.role) != Some(Role::Toast)
                            {
                                view.state.toast_remaining.remove(&id);
                                view.state.toast_scheduled.remove(&id);
                                return false;
                            }
                            if view.state.hovered_toasts.contains(&id) {
                                return true;
                            }
                            let Some(remaining) = view.state.toast_remaining.get_mut(&id) else {
                                return false;
                            };
                            *remaining = remaining.saturating_sub(step);
                            let expired = remaining.is_zero();
                            if expired {
                                view.expire_toast(&id, cx);
                                false
                            } else {
                                true
                            }
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    pub(crate) fn palette_command_ids(&self, palette: &Node) -> Vec<String> {
        let query = self
            .state
            .edits
            .get(&palette.id)
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        palette_command_ids(palette, query)
    }

    pub(crate) fn handle_editable_key(
        &mut self,
        node_id: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(node) = self.tree.find(node_id).cloned() else {
            return false;
        };
        let palette = node.role == Role::CommandPalette;
        let multiline = node.role == Role::Textarea;
        if !node.state.enabled || (!palette && !focus::is_editable(&node)) {
            return false;
        }
        let max_chars = field_options(&node).max_length.or(match node.role {
            Role::MaskedInput => Some(crate::components::more::masked_capacity(
                &crate::components::more::masked_mask(&node),
            )),
            Role::OtpInput => Some(crate::components::more::otp_length(&node) as u32),
            _ => None,
        });
        let key = event.keystroke.key.to_ascii_lowercase();
        let mods = event.keystroke.modifiers;
        let secondary = mods.secondary(cx);
        let shift = mods.shift;
        // Command (macOS) / Super is reserved for line/document boundary
        // edits below; word movement/deletion uses Control or Option.
        let word = mods.control || mods.alt;
        let command_key = mods.platform;

        if secondary {
            match key.as_str() {
                "a" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        edit.select_all();
                    }
                    cx.notify();
                    return true;
                }
                "c" => {
                    if let Some(edit) = self.state.edits.get(node_id) {
                        let text = edit.selected_text().to_string();
                        if !text.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    }
                    return true;
                }
                "x" => {
                    let text = if let Some(edit) = self.state.edits.get_mut(node_id) {
                        let text = edit.selected_text().to_string();
                        if !text.is_empty() && edit.backspace(max_chars) {
                            Some(text)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(text) = text {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        self.report_text_change(node_id, cx);
                    }
                    return true;
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let changed = self
                            .state
                            .edits
                            .get_mut(node_id)
                            .map(|edit| edit.insert_text(&text, max_chars))
                            .unwrap_or(false);
                        if changed {
                            self.report_text_change(node_id, cx);
                        }
                    }
                    return true;
                }
                "z" if shift => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        if edit.redo() {
                            self.report_text_change(node_id, cx);
                        }
                    }
                    return true;
                }
                "z" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        if edit.undo() {
                            self.report_text_change(node_id, cx);
                        }
                    }
                    return true;
                }
                "y" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        if edit.redo() {
                            self.report_text_change(node_id, cx);
                        }
                    }
                    return true;
                }
                _ => {}
            }
        }

        if command_key {
            match key.as_str() {
                "left" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        edit.move_home(shift);
                        if let Some(handle) = self.state.focus_handles.get(node_id) {
                            window.notify_text_selection_changed(handle);
                        }
                        cx.notify();
                        return true;
                    }
                }
                "right" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        edit.move_end(shift);
                        if let Some(handle) = self.state.focus_handles.get(node_id) {
                            window.notify_text_selection_changed(handle);
                        }
                        cx.notify();
                        return true;
                    }
                }
                "up" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        edit.move_document_boundary(true, shift);
                        if let Some(handle) = self.state.focus_handles.get(node_id) {
                            window.notify_text_selection_changed(handle);
                        }
                        cx.notify();
                        return true;
                    }
                }
                "down" => {
                    if let Some(edit) = self.state.edits.get_mut(node_id) {
                        edit.move_document_boundary(false, shift);
                        if let Some(handle) = self.state.focus_handles.get(node_id) {
                            window.notify_text_selection_changed(handle);
                        }
                        cx.notify();
                        return true;
                    }
                }
                "backspace" | "delete" => {
                    let forward = key == "delete";
                    let changed = self
                        .state
                        .edits
                        .get_mut(node_id)
                        .map(|edit| edit.delete_to_line_boundary(forward, max_chars))
                        .unwrap_or(false);
                    if changed {
                        self.report_text_change(node_id, cx);
                        if let Some(handle) = self.state.focus_handles.get(node_id) {
                            window.notify_text_input_changed(handle);
                        }
                    }
                    return true;
                }
                _ => {}
            }
        }

        let edit_key = match key.as_str() {
            "backspace" => Some(EditKey::Backspace),
            "delete" => Some(EditKey::Delete),
            "left" => Some(EditKey::Left),
            "right" => Some(EditKey::Right),
            "home" if !palette => Some(EditKey::Home),
            "end" if !palette => Some(EditKey::End),
            "up" | "down" if palette => None,
            "enter" | "return" if palette => None,
            "up" => Some(EditKey::Up),
            "down" => Some(EditKey::Down),
            "enter" | "return" => Some(EditKey::Enter),
            _ => None,
        };
        let Some(edit_key) = edit_key else {
            return false;
        };
        if edit_key == EditKey::Enter && !palette {
            let composing = self
                .state
                .edits
                .get(node_id)
                .and_then(|edit| edit.marked_range())
                .is_some();
            if composing {
                // Swallow Enter while the input method owns the marked range:
                // never submit, blur, or let GPUI insert a newline over it.
                return true;
            }
            if self.submit_on_enter {
                let wants_newline = multiline && shift && !mods.platform && !mods.control;
                if !wants_newline {
                    self.emit_submit(&node);
                    return true;
                }
            } else if !multiline {
                self.blur_focus(window, cx);
                return true;
            }
        }
        let before = self.state.edits.get(node_id).map(|e| e.text.clone());
        let changed = if let Some(edit) = self.state.edits.get_mut(node_id) {
            let changed =
                apply_edit_key(edit, edit_key, shift, word, multiline || palette, max_chars);
            let selected = matches!(
                edit_key,
                EditKey::Left
                    | EditKey::Right
                    | EditKey::Home
                    | EditKey::End
                    | EditKey::Up
                    | EditKey::Down
            );
            (changed, selected)
        } else {
            (false, false)
        };
        if changed.0 {
            let text_changed =
                before.as_deref() != self.state.edits.get(node_id).map(|e| e.text.as_str());
            if text_changed {
                self.report_text_change(node_id, cx);
            } else {
                cx.notify();
            }
            if let Some(handle) = self.state.focus_handles.get(node_id) {
                if text_changed {
                    window.notify_text_input_changed(handle);
                } else if changed.1 {
                    window.notify_text_selection_changed(handle);
                }
            }
        }
        changed.0
    }

    pub(crate) fn handle_root_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let shift = event.keystroke.modifiers.shift;

        if !self.shortcut_registry.is_empty() {
            let modifiers = crate::shortcuts::ShortcutModifiers {
                control: event.keystroke.modifiers.control,
                shift: event.keystroke.modifiers.shift,
                alt: event.keystroke.modifiers.alt,
                platform: event.keystroke.modifiers.platform,
            };
            if let Some(shortcut_event) = self.shortcut_registry.dispatch(&key, modifiers) {
                if let Some(callback) = &self.on_shortcut {
                    callback(shortcut_event);
                    cx.stop_propagation();
                    return;
                }
            }
        }

        if key == "tab" {
            let target = focus::next_focus_target(
                &self.tree.root,
                self.state.focused.as_deref(),
                !shift,
                &self.state.dismissed,
            );
            if let Some(target) = target {
                self.focus_node(&target, window, cx);
                cx.stop_propagation();
            }
            return;
        }

        if key == "escape" {
            self.state.menu_typeahead.clear();
            self.state.menu_typeahead_group = None;
            let palette_with_query = focus::active_modal(&self.tree.root, &self.state.dismissed)
                .filter(|modal| modal.role == Role::CommandPalette)
                .map(|modal| modal.id.clone())
                .filter(|id| {
                    self.state
                        .edits
                        .get(id)
                        .map(|edit| !edit.text.is_empty())
                        .unwrap_or(false)
                });
            if let Some(id) = palette_with_query {
                if let Some(edit) = self.state.edits.get_mut(&id) {
                    edit.text.clear();
                    edit.selection = crate::interaction::TextSelection::ZERO;
                    edit.unmark();
                }
                self.state.palette_selection.remove(&id);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.state.submenu_open.take().is_some() {
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.close_top_overlay(window, cx) {
                cx.stop_propagation();
                return;
            }
            if self.state.focused.is_some() {
                self.blur_focus(window, cx);
                cx.stop_propagation();
            }
            return;
        }

        let Some(focused) = self.state.focused.clone() else {
            return;
        };
        let Some(node) = self.tree.find(&focused).cloned() else {
            return;
        };

        if node.role == Role::CommandPalette {
            match key.as_str() {
                "up" | "down" | "home" | "end" => {
                    let ids = self.palette_command_ids(&node);
                    if ids.is_empty() {
                        cx.stop_propagation();
                        return;
                    }
                    let current = self
                        .state
                        .palette_selection
                        .get(&node.id)
                        .copied()
                        .unwrap_or(0)
                        .min(ids.len() - 1);
                    let next = match key.as_str() {
                        "down" => (current + 1) % ids.len(),
                        "up" => (current + ids.len() - 1) % ids.len(),
                        "home" => 0,
                        "end" => ids.len() - 1,
                        _ => current,
                    };
                    self.state.palette_selection.insert(node.id.clone(), next);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "enter" | "return" => {
                    let ids = self.palette_command_ids(&node);
                    if !ids.is_empty() {
                        let index = self
                            .state
                            .palette_selection
                            .get(&node.id)
                            .copied()
                            .unwrap_or(0)
                            .min(ids.len() - 1);
                        if let Some(id) = ids.get(index).and_then(|id| self.tree.find(id)) {
                            if let Some(event) = focus::activation_event(id) {
                                self.emit_action_event(event);
                                cx.notify();
                            }
                        }
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        if focus::is_editable(&node) {
            return;
        }

        // Menu keyboard polish: roving inside open submenus, Right to enter a
        // cascading submenu, Left to leave it, and prefix typeahead.
        if let Some(group_id) =
            focus::menu_group_id(&self.tree.root, &focused, &self.state.dismissed)
        {
            if self.state.menu_typeahead_group.as_deref() != Some(group_id.as_str()) {
                self.state.menu_typeahead.clear();
                self.state.menu_typeahead_group = Some(group_id.clone());
            }
            if let Some(action) = focus::menu_navigation_target(
                &self.tree.root,
                &focused,
                &key,
                &self.state.dismissed,
            ) {
                self.state.menu_typeahead.clear();
                match action {
                    focus::MenuKeyAction::Focus(target) => {
                        self.focus_node(&target, window, cx);
                    }
                    focus::MenuKeyAction::OpenSubmenu {
                        parent,
                        first_child,
                    } => {
                        self.state.submenu_open = Some(parent);
                        self.focus_node(&first_child, window, cx);
                    }
                    focus::MenuKeyAction::CloseSubmenu { parent } => {
                        self.state.submenu_open = None;
                        self.focus_node(&parent, window, cx);
                    }
                }
                cx.stop_propagation();
                return;
            }
            let no_command_mods = !event.keystroke.modifiers.control
                && !event.keystroke.modifiers.alt
                && !event.keystroke.modifiers.platform;
            let typed = if no_command_mods {
                event
                    .keystroke
                    .key_char
                    .clone()
                    .or_else(|| {
                        (event.keystroke.key.chars().count() == 1
                            && !event.keystroke.key.chars().next().unwrap().is_control())
                        .then(|| event.keystroke.key.clone())
                    })
                    .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
            } else {
                None
            };
            if let Some(typed) = typed {
                let mut query = self.state.menu_typeahead.clone();
                if query == typed && typed.chars().count() == 1 {
                    // Repeated single-character typeahead cycles matches.
                } else {
                    if query.chars().count() >= 24 {
                        query.clear();
                    }
                    query.push_str(&typed);
                }
                let items = self
                    .tree
                    .find(&group_id)
                    .map(|group| focus::nav_items(group, &self.state.dismissed))
                    .unwrap_or_default();
                if let Some(target) = focus::menu_typeahead_match(
                    &items,
                    &self.state.menu_typeahead,
                    &query,
                    Some(&focused),
                ) {
                    self.state.menu_typeahead = query;
                    if target != focused {
                        self.focus_node(&target, window, cx);
                    } else {
                        cx.notify();
                    }
                } else {
                    self.state.menu_typeahead.clear();
                }
                cx.stop_propagation();
                return;
            }
            // Enter/Space on a submenu parent opens its submenu instead of
            // emitting an unrelated action; leaf items fall through to activation.
            if matches!(key.as_str(), "enter" | "return" | "space" | " ") {
                let submenu = focus::nav_items(&node, &self.state.dismissed);
                if !submenu.is_empty() {
                    self.state.menu_typeahead.clear();
                    self.state.submenu_open = Some(node.id.clone());
                    let first = submenu[0].id.clone();
                    self.focus_node(&first, window, cx);
                    cx.stop_propagation();
                    return;
                }
            }
            self.state.menu_typeahead.clear();
        }

        if let Some(target) =
            focus::navigation_target(&self.tree.root, &focused, &key, &self.state.dismissed)
        {
            self.focus_node(&target, window, cx);
            cx.stop_propagation();
            return;
        }

        let activates = matches!(key.as_str(), "enter" | "return" | "space" | " ");
        if activates {
            if node.role == Role::CommandPalette {
                return;
            }
            match node.role {
                Role::Checkbox | Role::Radio | Role::Switch | Role::Combobox => {
                    let id = node.id.clone();
                    self.toggle_control(&id, cx);
                    cx.stop_propagation();
                    return;
                }
                Role::ExpansionTile | Role::TreeView => {
                    let id = node.id.clone();
                    self.toggle_expansion(&id, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
            if let Some(event) = focus::activation_event(&node) {
                self.emit_action_event(event);
                cx.notify();
                cx.stop_propagation();
            }
        }
    }

    // ---- Helper methods used by rendering closures ----
    fn input_style_for_node(&self, node: &Node) -> InputVisualStyle {
        let options = field_options(node);
        let scale = if options.mono {
            TypeScale::Mono
        } else {
            TypeScale::Body
        };
        let spec = scale.spec();
        InputVisualStyle {
            font: spec.font(&self.theme.fonts),
            font_size: spec.size,
            line_height: spec.line_height,
            color: self.theme.colors.ink.to_hsla(),
            muted_color: self.theme.colors.ink_muted.to_hsla(),
            selection_color: self.theme.colors.accent_dot.with_alpha(0.25).to_hsla(),
            marked_color: self.theme.colors.accent_dot.to_hsla(),
            password: options.password,
        }
    }

    fn hit_test_edit(
        &self,
        node_id: &str,
        position: Point<Pixels>,
        window: &Window,
    ) -> Option<usize> {
        let style = self.node_input_style(node_id)?;
        let bounds = self
            .state
            .input_layouts
            .borrow()
            .get(node_id)
            .map(|layout| layout.bounds)?;
        let text = self.state.edits.get(node_id)?.text.clone();
        let display = display_text_for(&text, style.password);
        let rel = point(position.x - bounds.origin.x, position.y - bounds.origin.y);
        let multiline = self
            .tree
            .find(node_id)
            .map(|node| node.role == Role::Textarea)
            .unwrap_or(false);
        let wrap_width = if multiline {
            Some(bounds.size.width)
        } else {
            None
        };
        let mut byte = hit_test_text_index(&display, &style, rel, wrap_width, window);
        if style.password {
            byte = char_index_to_byte(&text, char_index_of_byte(&display, byte));
        }
        Some(byte.min(text.len()))
    }

    fn node_input_style(&self, node_id: &str) -> Option<InputVisualStyle> {
        let node = self.tree.find(node_id)?;
        Some(self.input_style_for_node(node))
    }
}

fn parse_accessibility_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "on" | "yes" | "checked" => Some(true),
        "false" | "0" | "off" | "no" | "unchecked" => Some(false),
        _ => None,
    }
}

fn char_index_of_byte(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    text[..byte].chars().count()
}

// ---- Window, containers and non-interactive leaves --------------------------

fn is_root_overlay_role(role: Role) -> bool {
    focus::is_modal_role(role)
        || matches!(
            role,
            Role::PopupMenu | Role::ContextMenu | Role::Popover | Role::HoverCard | Role::Toast
        )
}

fn node_visible(root: &Node, node: &Node, state: &ViewState) -> bool {
    if state.forced_open.contains(&node.id) {
        return true;
    }
    if node.role == Role::HoverCard
        && !state.hover_cards.contains(&node.id)
        && focus::hover_card_trigger(root, &node.id).is_some()
    {
        return false;
    }
    !focus::is_hidden(node, &state.dismissed)
}

fn render_window(root: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let crate::accessibility::SyntheticSubtree {
        top_level: a11y_top_level,
        nodes: a11y_nodes,
    } = std::mem::take(&mut ctx.a11y);
    let a11y_label = if ctx.root.label.trim().is_empty() {
        SharedString::from("Trel")
    } else {
        SharedString::from(ctx.root.label.clone())
    };
    let mut container = div()
        .relative()
        .size_full()
        .bg(theme.colors.canvas.to_gpui())
        .text_color(theme.colors.ink.to_hsla())
        .font(theme.typography.font(TypeScale::Body));

    if root.role == Role::Window {
        container = container.child(render_window_content(root, ctx));
    } else {
        container = container.child(render_node_stateful(root, ctx));
    }

    enum OverlayLayer {
        Node(Box<Node>),
        ToastStack(Vec<Node>),
    }

    // Overlay layers sorted by z-order: popups (100) < toasts (200) <
    // drawers/sheets (300) < dialogs (320) < confirm (360) < palette (400).
    let mut layers: Vec<(u16, OverlayLayer)> = ctx
        .root
        .flatten()
        .into_iter()
        .filter(|(node, _)| {
            node_visible(ctx.root, node, ctx.state)
                && (focus::is_modal_role(node.role)
                    || matches!(
                        node.role,
                        Role::PopupMenu | Role::ContextMenu | Role::Popover | Role::HoverCard
                    ))
        })
        .map(|(node, _)| {
            (
                overlay::z_order(node.role),
                OverlayLayer::Node(Box::new(node.clone())),
            )
        })
        .collect();
    let toasts: Vec<Node> = ctx
        .root
        .flatten()
        .into_iter()
        .filter(|(node, _)| {
            node.role == Role::Toast
                && node.state.enabled
                && node_visible(ctx.root, node, ctx.state)
        })
        .map(|(node, _)| node.clone())
        .collect();
    if !toasts.is_empty() {
        layers.push((
            overlay::z_order(Role::Toast),
            OverlayLayer::ToastStack(toasts),
        ));
    }
    layers.sort_by_key(|(z, _)| *z);
    for (_, layer) in layers {
        match layer {
            OverlayLayer::Node(node) if focus::is_modal_role(node.role) => {
                container = container.child(render_modal_layer(&node, ctx));
            }
            OverlayLayer::Node(node) => {
                if node_visible(ctx.root, &node, ctx.state) {
                    container = container.child(render_popup_layer(&node, ctx));
                }
            }
            OverlayLayer::ToastStack(toasts) => {
                container = container.child(render_toast_stack(&toasts, ctx));
            }
        }
    }

    let key_view = ctx.view.clone();
    let right_view = ctx.view.clone();
    let drag_move_view = ctx.view.clone();
    let drag_up_view = ctx.view.clone();
    let drag_exit_view = ctx.view.clone();
    let drop_view = ctx.view.clone();
    container
        .id("trel-a11y-root")
        .role(accesskit::Role::Group)
        .aria_label(a11y_label)
        .a11y_synthetic_children(move |builder| {
            for (id, node) in a11y_nodes {
                builder.push_child(id, node);
            }
            builder.parent_node().set_children(a11y_top_level);
        })
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            right_view.update(cx, |view, cx| {
                view.right_click(event.position, cx);
            });
        })
        .on_mouse_move(move |event, _, cx| {
            drag_move_view.update(cx, |view, cx| {
                view.drag_pointer_moved(event.position, cx);
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            drag_up_view.update(cx, |view, cx| {
                view.drag_pointer_released(cx);
            });
        })
        .on_mouse_exit(move |_, _, cx| {
            drag_exit_view.update(cx, |view, cx| {
                view.cancel_drag(cx);
            });
        })
        .on_drop(move |paths: &gpui::ExternalPaths, _, cx| {
            let paths = paths.paths().to_vec();
            drop_view.update(cx, |view, cx| {
                view.handle_files_dropped(paths, cx);
            });
        })
        .on_key_down(move |event, window, cx| {
            key_view.update(cx, |view, cx| {
                view.handle_root_key(event, window, cx);
            });
        })
        .into_any_element()
}

fn render_window_content(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_node_style_with_overrides(
        theme,
        node,
        layout::description_style_overrides(node).as_ref(),
    );
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .filter(|child| !is_root_overlay_role(child.role))
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(theme.colors.canvas.to_gpui())
        .text_color(theme.colors.ink.to_hsla())
        .font(theme.typography.font(TypeScale::Body))
        .children(children);
    let element = apply_style(element, &compiled);
    probeable(element, ctx, &node.id).into_any_element()
}

pub(crate) fn render_node_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    if !node_visible(ctx.root, node, ctx.state) {
        return div().into_any_element();
    }
    let element = match RenderKind::for_role(node.role) {
        RenderKind::Window => render_window_content(node, ctx),
        RenderKind::Screen => render_screen(node, ctx),
        RenderKind::Toolbar => render_toolbar(node, ctx),
        RenderKind::Row => render_row(node, ctx),
        RenderKind::Stack => render_stack(node, ctx),
        RenderKind::Grid => render_grid(node, ctx),
        RenderKind::Wrap => render_wrap(node, ctx),
        RenderKind::Padding => render_padding(node, ctx),
        RenderKind::Spacer => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Scroll => render_scroll(node, ctx),
        RenderKind::Separator => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Text => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Heading => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Status => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Button => render_button_stateful(node, ctx),
        RenderKind::IconButton => render_icon_button_stateful(node, ctx),
        RenderKind::TextInput => render_text_input_stateful(node, ctx),
        RenderKind::Textarea => render_textarea_stateful(node, ctx),
        RenderKind::Checkbox => render_checkbox_stateful(node, ctx),
        RenderKind::Radio => render_radio_stateful(node, ctx),
        RenderKind::Switch => render_switch_stateful(node, ctx),
        RenderKind::Tag => render_tag_stateful(node, ctx),
        RenderKind::Avatar => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Progress => super::stateful_extra::render_progress_stateful(node, ctx),
        RenderKind::Spinner => super::stateful_extra::render_spinner_stateful(node, ctx),
        RenderKind::Skeleton => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Card => render_card_stateful(node, ctx),
        RenderKind::Badge => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Icon => crate::components::render_node(node, &static_ctx(ctx)),
        RenderKind::Image => render_image_stateful(node, ctx),
        RenderKind::List => render_list_stateful(node, ctx),
        RenderKind::ListItem => render_list_item_stateful(node, ctx),
        RenderKind::Dialog
        | RenderKind::Drawer
        | RenderKind::BottomSheet
        | RenderKind::ConfirmDialog
        | RenderKind::CommandPalette
        | RenderKind::Toast
        | RenderKind::PopupMenu
        | RenderKind::ContextMenu
        | RenderKind::Popover
        | RenderKind::HoverCard => div().into_any_element(),
        RenderKind::Tooltip => render_tooltip_bubble(node, ctx),
        RenderKind::TabList => render_tab_list_stateful(node, ctx),
        RenderKind::Tab => render_tab_stateful(node, ctx, false),
        RenderKind::TabPanel => render_tab_panel_stateful(node, ctx),
        RenderKind::Combobox => render_combobox_stateful(node, ctx),
        RenderKind::Form => render_form_stateful(node, ctx),
        RenderKind::FormField => render_form_field_stateful(node, ctx),
        RenderKind::Banner => super::stateful_extra::render_banner_stateful(node, ctx),
        RenderKind::Empty => super::stateful_extra::render_empty_stateful(node, ctx),
        RenderKind::RichText => super::stateful_extra::render_rich_text_stateful(node, ctx),
        RenderKind::CodeViewer => super::stateful_extra::render_code_viewer_stateful(node, ctx),
        RenderKind::Table => super::stateful_extra::render_table_stateful(node, ctx),
        RenderKind::ColumnHeader => super::stateful_extra::render_column_header_stateful(node, ctx),
        RenderKind::Cell => super::stateful_extra::render_cell_stateful(node, ctx),
        RenderKind::Slider => super::stateful_extra::render_slider_stateful(node, ctx),
        RenderKind::Search => render_text_input_stateful(node, ctx),
        RenderKind::MultiSelect => super::stateful_extra::render_multi_select_stateful(node, ctx),
        RenderKind::SegmentedButton => {
            super::stateful_extra::render_segmented_button_stateful(node, ctx)
        }
        RenderKind::DatePicker | RenderKind::Calendar => {
            super::stateful_extra::render_date_picker_stateful(node, ctx)
        }
        RenderKind::TimePicker => super::stateful_extra::render_time_picker_stateful(node, ctx),
        RenderKind::Pagination => super::stateful_extra::render_pagination_stateful(node, ctx),
        RenderKind::Scrollbar => super::stateful_more::render_scrollbar_stateful(node, ctx),
        RenderKind::Positioned => super::stateful_more::render_positioned_stateful(node, ctx),
        RenderKind::NumberInput | RenderKind::MaskedInput | RenderKind::OtpInput => {
            render_text_input_stateful(node, ctx)
        }
        RenderKind::LoadingOverlay => {
            super::stateful_more::render_loading_overlay_stateful(node, ctx)
        }
        RenderKind::ExpansionTile => {
            super::stateful_more::render_expansion_tile_stateful(node, ctx)
        }
        RenderKind::Breadcrumb => super::stateful_more::render_breadcrumb_stateful(node, ctx),
        RenderKind::TreeView => super::stateful_more::render_tree_view_stateful(node, ctx),
        RenderKind::Stepper => super::stateful_more::render_stepper_stateful(node, ctx),
        RenderKind::Chip => super::stateful_more::render_chip_stateful(node, ctx),
        RenderKind::Upload => super::stateful_more::render_upload_stateful(node, ctx),
        RenderKind::ColorPicker => super::stateful_more::render_color_picker_stateful(node, ctx),
        RenderKind::Rating => super::stateful_more::render_rating_stateful(node, ctx),
        RenderKind::TagInput => super::stateful_more::render_tag_input_stateful(node, ctx),
        RenderKind::Timeline => super::stateful_more::render_timeline_stateful(node, ctx),
        RenderKind::Carousel => super::stateful_more::render_carousel_stateful(node, ctx),
        RenderKind::Statistic => super::stateful_more::render_statistic_stateful(node, ctx),
        RenderKind::Chart => super::stateful_more::render_chart_stateful(node, ctx),
        RenderKind::Heatmap => super::stateful_more::render_heatmap_stateful(node, ctx),
        RenderKind::RefreshIndicator => {
            super::stateful_more::render_refresh_indicator_stateful(node, ctx)
        }
        RenderKind::AppBar => super::stateful_more::render_app_bar_stateful(node, ctx),
        RenderKind::NavigationBar => {
            super::stateful_more::render_navigation_bar_stateful(node, ctx)
        }
        RenderKind::NavigationRail => {
            super::stateful_more::render_navigation_rail_stateful(node, ctx)
        }
        RenderKind::NavigationDrawer => {
            super::stateful_more::render_navigation_drawer_stateful(node, ctx)
        }
        RenderKind::Scaffold => super::stateful_more::render_scaffold_stateful(node, ctx),
        RenderKind::Map => super::stateful_more::render_map_stateful(node, ctx),
        RenderKind::WebView => super::stateful_more::render_webview_stateful(node, ctx),
        RenderKind::Video => super::stateful_more::render_video_stateful(node, ctx),
        RenderKind::Canvas => super::stateful_more::render_canvas_stateful(node, ctx),
        RenderKind::Fallback => render_fallback_stateful(node, ctx),
    };
    // Roles delegated to the static renderer already applied any explicit
    // NodeStyle wrapper there; all other roles get the fallback wrapper here.
    if matches!(
        node.role,
        Role::Spacer
            | Role::Separator
            | Role::Avatar
            | Role::Skeleton
            | Role::Icon
            | Role::Text
            | Role::Heading
            | Role::Status
            | Role::Badge
    ) {
        element
    } else {
        wrap_explicit_style(node, ctx.theme, element)
    }
}

fn static_ctx<'a>(ctx: &'a RenderCtx<'_>) -> RenderContext<'a> {
    RenderContext {
        theme: ctx.theme,
        on_action: ctx.on_action,
        scale_factor: ctx.scale_factor,
    }
}

fn render_screen(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_node_style_with_overrides(
        theme,
        node,
        layout::description_style_overrides(node).as_ref(),
    );
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .children(children);
    let element = apply_box_constraints(element, node);
    let element = apply_style(element, &compiled);
    probeable(element, ctx, &node.id).into_any_element()
}

fn render_toolbar(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .px(px(theme.spacing.md))
        .py(px(theme.spacing.sm))
        .bg(theme.colors.subtle.to_gpui())
        .border_b_1()
        .border_color(theme.colors.hairline.to_hsla())
        .children(children);
    probeable(apply_box_constraints(element, node), ctx, &node.id).into_any_element()
}

fn render_row(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_declared_style(theme, node);
    let table_row = node
        .children
        .iter()
        .any(|child| matches!(child.role, Role::Cell | Role::ColumnHeader));
    let drop_active = node.state.drop_target
        || (ctx.state.drag.is_dragging() && ctx.state.drag.target_id() == Some(node.id.as_str()));
    let source_active = node.state.dragging
        || (ctx.state.drag.is_active() && ctx.state.drag.source_id() == Some(node.id.as_str()));
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut element = div().relative().flex().flex_row().items_center().w_full();
    if table_row {
        element = element
            .border_b_1()
            .border_color(theme.colors.hairline.to_hsla());
    } else {
        element = element.gap(px(theme.spacing.sm));
    }
    if node.state.selected {
        element = element.bg(theme.colors.accent_soft.to_gpui());
    }
    if drop_active {
        element = element
            .border_1()
            .border_color(theme.colors.accent_dot.to_hsla())
            .bg(theme.colors.accent_soft.to_gpui());
    }
    if source_active {
        element = element.opacity(0.6);
    }
    let element = apply_box_constraints(element.children(children), node);
    let element = apply_style(element, &compiled);
    let mut stateful = element.id(node.id.clone());
    if crate::drag::is_drag_source(node) {
        let view = ctx.view.clone();
        let id = node.id.clone();
        stateful = stateful.on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let id = id.clone();
            view.update(cx, |view, cx| {
                view.begin_drag(&id, event.position, cx);
            });
        });
    }
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_stack(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_declared_style(theme, node);
    let align = layout::stack_alignment(node);
    let mut element = div().relative().flex().flex_col().gap(px(theme.spacing.sm));
    element = match align.items {
        Align::Start => element.items_start(),
        Align::Center => element.items_center(),
        Align::End => element.items_end(),
        Align::Stretch => element.items_stretch(),
    };
    element = match align.justify {
        Align::Start | Align::Stretch => element.justify_start(),
        Align::Center => element.justify_center(),
        Align::End => element.justify_end(),
    };
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = apply_box_constraints(element.children(children), node);
    let element = apply_style(element, &compiled);
    probeable(element, ctx, &node.id).into_any_element()
}

fn render_grid(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_declared_style(theme, node);
    let spec = layout::grid_spec(node);
    let drop_active = node.state.drop_target
        || (ctx.state.drag.is_dragging() && ctx.state.drag.target_id() == Some(node.id.as_str()));
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut element = div()
        .relative()
        .grid()
        .grid_cols(spec.cols)
        .gap(px(spec.gap as f32))
        .w_full();
    if drop_active {
        element = element
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(theme.colors.accent_dot.to_hsla())
            .bg(theme.colors.accent_soft.to_gpui());
    }
    let element = apply_box_constraints(element.children(children), node);
    let element = apply_style(element, &compiled);
    probeable(element, ctx, &node.id).into_any_element()
}

fn render_wrap(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let compiled = resolve_declared_style(ctx.theme, node);
    let spec = layout::wrap_spec(node);
    let mut element = div()
        .relative()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(spec.gap as f32));
    element = match spec.align {
        Align::Start => element.items_start(),
        Align::Center => element.items_center(),
        Align::End => element.items_end(),
        Align::Stretch => element.items_stretch(),
    };
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = apply_box_constraints(element.children(children), node);
    let element = apply_style(element, &compiled);
    probeable(element, ctx, &node.id).into_any_element()
}

fn render_padding(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let compiled = resolve_declared_style(ctx.theme, node);
    let spec = layout::padding_spec(node);
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(spec.top))
        .pr(px(spec.right))
        .pb(px(spec.bottom))
        .pl(px(spec.left))
        .children(children);
    let element = apply_box_constraints(element, node);
    let element = apply_style(element, &compiled);
    probeable(element, ctx, &node.id).into_any_element()
}

fn render_scroll(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let spec = layout::scroll_spec(node);
    let compiled = resolve_declared_style(theme, node);
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    if spec.horizontal {
        let mut outer = div()
            .relative()
            .id(node.id.clone())
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_x_scroll();
        if let Some(max_width) = spec.max_width {
            if compiled.max_width.is_none() {
                outer = outer.max_w(px(max_width));
            }
        }
        let gap = compiled
            .gap
            .map(definite_length)
            .unwrap_or_else(|| px(theme.spacing.sm).into());
        let inner = div().flex().flex_row().gap(gap).children(children);
        let mut outer = outer.child(inner);
        if layout::scrollbar_visible(node) {
            outer = outer.child(
                div()
                    .h(px(4.0))
                    .w(relative(0.35))
                    .rounded_full()
                    .bg(theme.colors.strong.to_gpui()),
            );
        }
        let outer = apply_style(outer, &compiled);
        probeable(outer, ctx, &node.id).into_any_element()
    } else {
        let mut outer = div()
            .relative()
            .id(node.id.clone())
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_y_scroll();
        if let Some(max_height) = spec.max_height {
            if compiled.max_height.is_none()
                && compiled.height.is_none()
                && compiled.flex_1 != Some(true)
                && !compiled.grow.is_some_and(|grow| grow > 0.0)
            {
                outer = outer.max_h(px(max_height));
            }
        }
        let mut outer = outer.children(children);
        if layout::scrollbar_visible(node) {
            outer = outer.child(
                div()
                    .absolute()
                    .right(px(1.0))
                    .top(relative(0.1))
                    .w(px(4.0))
                    .h(relative(0.3))
                    .rounded_full()
                    .bg(theme.colors.strong.to_gpui()),
            );
        }
        let outer = apply_style(outer, &compiled);
        probeable(outer, ctx, &node.id).into_any_element()
    }
}

fn render_card_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let wide = tokens.has_flag("wide");
    let drop_active = node.state.drop_target
        || (ctx.state.drag.is_dragging() && ctx.state.drag.target_id() == Some(node.id.as_str()));
    let source_active = node.state.dragging
        || (ctx.state.drag.is_active() && ctx.state.drag.source_id() == Some(node.id.as_str()));
    let border = border_color(
        &compiled,
        if node.state.selected || drop_active {
            theme.colors.accent_dot
        } else {
            theme.colors.hairline
        },
    );
    let card_graph = interaction_graph(theme, InteractionKind::Card);
    let card_hover = card_graph.colors(InteractionTarget::Hover);
    let card_press = card_graph.colors(InteractionTarget::Press);
    let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(card_hover.background);
    let hover_border = state_border(&compiled, StyleState::Hover).unwrap_or(card_hover.border);
    let press_bg =
        state_background(&compiled, StyleState::Pressed).unwrap_or(card_press.background);
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .gap(px(theme.spacing.sm))
        .rounded(px(uniform_radius(&compiled, theme.radii.lg)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .hover(move |style| {
            style
                .bg(hover_bg.to_gpui())
                .border_color(hover_border.to_hsla())
        })
        .p(px(theme.spacing.lg))
        .shadow(theme.shadows.whisper.to_gpui());
    if wide {
        card = card.w_full();
    }
    if node.state.pressed {
        card = card.bg(press_bg.to_gpui());
    }
    card = apply_style(card, &compiled);
    if (node.state.selected || drop_active) && compiled.state(StyleState::Selected).is_none() {
        card = card.shadow(theme.shadows.focus_halo.to_gpui());
    }
    if drop_active {
        card = card.bg(theme.colors.accent_soft.to_gpui());
    }
    if source_active && compiled.opacity.is_none() {
        card = card.opacity(0.6);
    }
    let fg = foreground_color(&compiled, theme.colors.ink);
    if !node.label.is_empty() {
        card = card.child(apply_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Title,
                fg,
            ),
            &compiled,
        ));
    }
    if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
        card = card.child(styled_text(
            div().child(SharedString::from(value.to_string())),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        ));
    }
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    card = card.child(
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .children(children),
    );
    let mut stateful = card.id(node.id.clone());
    if crate::drag::is_drag_source(node) {
        let view = ctx.view.clone();
        let id = node.id.clone();
        stateful = stateful.on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let id = id.clone();
            view.update(cx, |view, cx| {
                view.begin_drag(&id, event.position, cx);
            });
        });
    }
    let hover_view = ctx.view.clone();
    let hover_id = node.id.clone();
    stateful = stateful.on_hover(move |hovered, window, cx| {
        hover_view.update(cx, |view, cx| {
            view.hover_node(&hover_id, *hovered, window, cx);
        });
    });
    probeable(apply_box_constraints(stateful, node), ctx, &node.id).into_any_element()
}

fn render_fallback_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut element = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_dashed()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .child(styled_text(
            div().child(SharedString::from(format!("[{}]", node.role.as_str()))),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    let text = join_label_value(node);
    if !text.is_empty() {
        element = element.child(styled_text(
            div().child(SharedString::from(text)),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        ));
    }
    if !children.is_empty() {
        element = element.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .children(children),
        );
    }
    probeable(element, ctx, &node.id).into_any_element()
}

// ---- Interactive leaf components --------------------------------------------

fn render_button_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let primary = tokens.has_flag("primary") || is_primary_heuristic(node);
    let small = tokens.has_flag("small");
    let enabled = node.state.enabled;
    let busy = node.state.busy;
    let selected = node.state.selected;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let graph = interaction_graph(
        theme,
        if primary || selected {
            InteractionKind::Primary
        } else {
            InteractionKind::Secondary
        },
    );
    let normal = graph.normal();
    let hover = graph.colors(InteractionTarget::Hover);
    let press = graph.colors(InteractionTarget::Press);
    let bg = background_fill_or(&compiled, normal.background);
    let fg = foreground_color(&compiled, normal.foreground);
    let border = border_color(&compiled, normal.border);
    let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(hover.background);
    let hover_border = state_border(&compiled, StyleState::Hover).unwrap_or(hover.border);
    let press_bg = state_background(&compiled, StyleState::Pressed).unwrap_or(press.background);
    let (pad_x, pad_y, scale) = if small {
        (theme.spacing.sm, 4.0, TypeScale::Small)
    } else {
        (theme.spacing.md, 7.0, TypeScale::Label)
    };
    let content = if busy {
        format!("◌ {}", button_label(node))
    } else {
        button_label(node)
    };
    let mut element = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg)
        .px(px(pad_x))
        .py(px(pad_y))
        .child(apply_text_style(
            styled_text(div().child(SharedString::from(content)), theme, scale, fg),
            &compiled,
        ));
    let inline_children: Vec<&Node> = node
        .children
        .iter()
        .filter(|child| child.role != Role::Tooltip)
        .collect();
    if !inline_children.is_empty() {
        let nested: Vec<AnyElement> = inline_children
            .into_iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        element = element.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .children(nested),
        );
    }
    let element = apply_style(element, &compiled);
    let view = ctx.view.clone();
    let mut stateful = element.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, view.clone(), node.id.clone(), handle);
    }
    if enabled && !busy {
        stateful = stateful
            .hover(move |style| {
                style
                    .bg(hover_bg.to_gpui())
                    .border_color(hover_border.to_hsla())
            })
            .active(move |style| style.bg(press_bg.to_gpui()));
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Press]);
        let hover_view = view.clone();
        let hover_id = node.id.clone();
        stateful = stateful.on_hover(move |hovered, window, cx| {
            hover_view.update(cx, |view, cx| {
                view.hover_node(&hover_id, *hovered, window, cx)
            });
        });
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if enabled && focused {
        let focus_border =
            state_border(&compiled, StyleState::Focused).unwrap_or(theme.colors.focus_ring);
        stateful = stateful
            .border_color(focus_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    let stateful = press_motion(stateful, node, theme);
    let mut outer = probeable(div().relative().child(stateful), ctx, &node.id);
    // Tooltip child: reveal on hover/focus.
    if let Some(tooltip) = node
        .children
        .iter()
        .find(|child| child.role == Role::Tooltip)
    {
        let show = ctx.state.hovered.as_deref() == Some(node.id.as_str()) || focused;
        if show {
            outer = outer.child(floating_tooltip(tooltip, ctx, node));
        }
    }
    outer.into_any_element()
}

fn floating_tooltip(tooltip: &Node, ctx: &RenderCtx<'_>, anchor: &Node) -> AnyElement {
    let theme = ctx.theme;
    let side = overlay::tooltip_side(tooltip);
    let mut bubble = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .max_w(px(260.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.btn_bg.to_gpui())
        .px(px(theme.spacing.sm))
        .py(px(5.0))
        .shadow(theme.shadows.tooltip.to_gpui())
        .child(styled_text(
            div().child(SharedString::from(tooltip.label.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.btn_ink,
        ));
    if let Some(value) = tooltip.value.as_deref().filter(|v| !v.is_empty()) {
        bubble = bubble.child(styled_text(
            div().child(SharedString::from(value.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.inverse_muted,
        ));
    }
    let bounds = ctx
        .state
        .anchor_bounds
        .borrow()
        .get(&anchor.id)
        .copied()
        .unwrap_or_else(|| Bounds::new(point(px(24.0), px(24.0)), size(px(1.0), px(1.0))));
    let (anchor_corner, attach_corner, offset) = match side {
        OverlaySide::Top => (
            gpui::Anchor::BottomCenter,
            gpui::Anchor::TopCenter,
            point(px(0.0), px(-4.0)),
        ),
        OverlaySide::Bottom => (
            gpui::Anchor::TopCenter,
            gpui::Anchor::BottomCenter,
            point(px(0.0), px(4.0)),
        ),
        OverlaySide::Left => (
            gpui::Anchor::RightCenter,
            gpui::Anchor::LeftCenter,
            point(px(-4.0), px(0.0)),
        ),
        OverlaySide::Right => (
            gpui::Anchor::LeftCenter,
            gpui::Anchor::RightCenter,
            point(px(4.0), px(0.0)),
        ),
    };
    let bubble = div()
        .id(format!("{}::tooltip", tooltip.id))
        .occlude()
        .child(bubble);
    anchored()
        .anchor(anchor_corner)
        .attach(bounds, attach_corner)
        .offset(offset)
        .snap_to_window_with_margin(px(8.0))
        .child(bubble)
        .into_any_element()
}

fn render_icon_button_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = resolve_icon_button_style(theme, node);
    let primary = tokens.has_flag("primary");
    let ghost = tokens.has_flag("ghost");
    let enabled = node.state.enabled;
    let busy = node.state.busy;
    let selected = node.state.selected;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let fallback_size = if tokens.has_flag("sm") {
        28.0
    } else if tokens.has_flag("lg") {
        40.0
    } else {
        32.0
    };
    let size = compiled
        .height
        .and_then(|height| match height {
            trel_theme::ResolvedDimension::Px(value) => Some(value),
            _ => None,
        })
        .unwrap_or(fallback_size);
    let glyph_size = if tokens.has_flag("sm") {
        14.0
    } else if tokens.has_flag("lg") {
        20.0
    } else {
        16.0
    };
    let graph = interaction_graph(
        theme,
        if primary || selected {
            InteractionKind::Primary
        } else if ghost {
            InteractionKind::Ghost
        } else {
            InteractionKind::Secondary
        },
    );
    let normal = graph.normal();
    let hover = graph.colors(InteractionTarget::Hover);
    let press = graph.colors(InteractionTarget::Press);
    let bg = background_fill_or(&compiled, normal.background);
    let fg = foreground_color(&compiled, normal.foreground);
    let border = border_color(&compiled, normal.border);
    let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(hover.background);
    let press_bg = state_background(&compiled, StyleState::Pressed).unwrap_or(press.background);
    let mut element = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg)
        .text_color(fg.to_hsla());
    if busy {
        element = element
            .font(theme.fonts.body.font(500))
            .text_size(px(glyph_size))
            .line_height(px(glyph_size + 4.0))
            .child("◌");
    } else {
        let name = node
            .value
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(icons::DEFAULT_ICON);
        element = element.child(icons::icon_element(name, glyph_size, fg.to_hsla()));
    }
    let element = apply_style(element, &compiled);
    let view = ctx.view.clone();
    let mut stateful = element.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, view.clone(), node.id.clone(), handle);
    }
    if enabled && !busy {
        stateful = stateful
            .hover(move |style| style.bg(hover_bg.to_gpui()))
            .active(move |style| style.bg(press_bg.to_gpui()));
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Press]);
        let hover_view = view.clone();
        let hover_id = node.id.clone();
        stateful = stateful.on_hover(move |hovered, window, cx| {
            hover_view.update(cx, |view, cx| {
                view.hover_node(&hover_id, *hovered, window, cx)
            });
        });
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if enabled && focused {
        let focus_border =
            state_border(&compiled, StyleState::Focused).unwrap_or(theme.colors.focus_ring);
        stateful = stateful
            .border_color(focus_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    let stateful = press_motion(stateful, node, theme);
    let mut outer = probeable(div().relative().child(stateful), ctx, &node.id);
    if let Some(tooltip) = node
        .children
        .iter()
        .find(|child| child.role == Role::Tooltip)
    {
        let show = ctx.state.hovered.as_deref() == Some(node.id.as_str()) || focused;
        if show {
            outer = outer.child(floating_tooltip(tooltip, ctx, node));
        }
    }
    outer.into_any_element()
}

fn render_checkbox_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let checked = ctx.state.effective_checked(node);
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let checked_style = resolve_with_selected(theme, node, checked);
    let control_bg = background_fill_or(
        &checked_style,
        if checked {
            theme.colors.btn_bg
        } else {
            theme.colors.canvas
        },
    );
    let border = border_color(
        &checked_style,
        if checked {
            theme.colors.btn_bg
        } else {
            theme.colors.strong
        },
    );
    let check_color = foreground_color(&checked_style, theme.colors.btn_ink);
    let control = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.0))
        .rounded(px(uniform_radius(&checked_style, 4.0)))
        .border(px(border_width(&checked_style, 1.0)))
        .border_color(border.to_hsla())
        .bg(control_bg)
        .child(if checked {
            icons::icon_element("check", 12.0, check_color.to_hsla())
        } else {
            div().into_any_element()
        });
    let control = apply_style(control, &checked_style);
    let mut row = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(control);
    let fg = theme.colors.ink;
    if !node.label.is_empty() {
        row = row.child(apply_label_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Body,
                fg,
            ),
            &compiled,
        ));
    }
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        row = row.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let row = match compiled.opacity {
        Some(opacity) => row.opacity(opacity.clamp(0.0, 1.0)),
        None => row,
    };
    let mut stateful = row.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        stateful = hoverable(
            stateful,
            true,
            state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover),
        );
        let click_view = ctx.view.clone();
        let click_id = node.id.clone();
        stateful = stateful.cursor_pointer().on_click(move |_, _, cx| {
            let id = click_id.clone();
            click_view.update(cx, |view, cx| view.toggle_control(&id, cx));
        });
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_radio_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let checked = ctx.state.effective_checked(node);
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let checked_style = resolve_with_selected(theme, node, checked);
    let border = border_color(
        &checked_style,
        if checked {
            theme.colors.btn_bg
        } else {
            theme.colors.strong
        },
    );
    let dot_color = background_color(&checked_style).unwrap_or(theme.colors.btn_bg);
    let mut circle = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.0))
        .rounded_full()
        .border(px(border_width(&checked_style, 1.0)))
        .border_color(border.to_hsla())
        .bg(background_fill_or(&checked_style, theme.colors.canvas));
    if checked {
        circle = circle.child(div().size(px(8.0)).rounded_full().bg(dot_color.to_gpui()));
    }
    let circle = apply_style(circle, &checked_style);
    let mut row = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(circle);
    let fg = theme.colors.ink;
    if !node.label.is_empty() {
        row = row.child(apply_label_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Body,
                fg,
            ),
            &compiled,
        ));
    }
    let row = match compiled.opacity {
        Some(opacity) => row.opacity(opacity.clamp(0.0, 1.0)),
        None => row,
    };
    let mut stateful = row.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        stateful = hoverable(
            stateful,
            true,
            state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover),
        );
        let click_view = ctx.view.clone();
        let click_id = node.id.clone();
        stateful = stateful.cursor_pointer().on_click(move |_, _, cx| {
            let id = click_id.clone();
            click_view.update(cx, |view, cx| view.toggle_control(&id, cx));
        });
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_switch_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let checked = ctx.state.effective_checked(node);
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let checked_style = resolve_with_selected(theme, node, checked);
    let track_color = background_fill_or(
        &checked_style,
        if checked {
            theme.colors.btn_bg
        } else {
            theme.colors.strong
        },
    );
    let knob_color = foreground_color(
        &checked_style,
        if checked {
            theme.colors.btn_ink
        } else {
            theme.colors.canvas
        },
    );
    let mut track = div()
        .flex()
        .flex_row()
        .items_center()
        .w(px(36.0))
        .h(px(20.0))
        .px(px(2.0))
        .rounded_full()
        .bg(track_color);
    track = if checked {
        track.justify_end()
    } else {
        track.justify_start()
    };
    let track = track.child(div().size(px(16.0)).rounded_full().bg(knob_color.to_gpui()));
    let track = apply_style(track, &checked_style);
    let mut row = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(track);
    let fg = theme.colors.ink;
    if !node.label.is_empty() {
        row = row.child(apply_label_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Body,
                fg,
            ),
            &compiled,
        ));
    }
    let row = match compiled.opacity {
        Some(opacity) => row.opacity(opacity.clamp(0.0, 1.0)),
        None => row,
    };
    let mut stateful = row.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        stateful = hoverable(
            stateful,
            true,
            state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover),
        );
        let click_view = ctx.view.clone();
        let click_id = node.id.clone();
        stateful = stateful.cursor_pointer().on_click(move |_, _, cx| {
            let id = click_id.clone();
            click_view.update(cx, |view, cx| view.toggle_control(&id, cx));
        });
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_tag_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let selected = node.state.selected;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let bg = background_fill_or(
        &compiled,
        if selected {
            theme.colors.btn_bg
        } else {
            theme.colors.subtle
        },
    );
    let fg = foreground_color(
        &compiled,
        if selected {
            theme.colors.btn_ink
        } else {
            theme.colors.ink_secondary
        },
    );
    let border = border_color(
        &compiled,
        if selected {
            theme.colors.btn_bg
        } else {
            theme.colors.hairline
        },
    );
    let dot_color = if tokens.has_flag("ink") {
        Some(theme.colors.ink)
    } else if tokens.has_flag("slate") {
        Some(theme.colors.ink_secondary)
    } else if tokens.has_flag("low") {
        Some(theme.colors.ink_muted)
    } else if tokens.has_flag("live") {
        Some(theme.colors.accent_dot)
    } else {
        None
    };
    let mut element = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .rounded(px(uniform_radius(&compiled, 999.0)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg)
        .px(px(theme.spacing.sm))
        .py(px(2.0));
    if let Some(color) = dot_color {
        element = element.child(div().size(px(6.0)).rounded_full().bg(color.to_gpui()));
    }
    let content = if !node.label.is_empty() {
        node.label.clone()
    } else {
        node.value.clone().unwrap_or_default()
    };
    element = element.child(apply_text_style(
        styled_text(
            div().child(SharedString::from(content)),
            theme,
            TypeScale::Caption,
            fg,
        ),
        &compiled,
    ));
    if !node.children.is_empty() {
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        element = element.child(div().flex().flex_row().items_center().children(children));
    }
    let element = apply_style(element, &compiled);
    let mut stateful = element.id(node.id.clone());
    if enabled {
        stateful = hoverable(
            stateful,
            true,
            state_background(&compiled, StyleState::Hover).unwrap_or(if selected {
                theme.colors.btn_hover
            } else {
                theme.colors.hover
            }),
        );
        if focus::is_focusable_role(node.role) {
            let handle = ctx.state.focus_handle(&node.id, ctx.cx);
            stateful = stateful.track_focus(&handle);
            stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        }
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Select]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn list_measured_row(
    list_id: &str,
    index: usize,
    row: AnyElement,
    ctx: &mut RenderCtx<'_>,
) -> AnyElement {
    let map = ctx.state.virtual_lists.clone();
    let view_id = ctx.view.entity_id();
    let list_id = list_id.to_string();
    let probe = gpui::canvas(
        move |bounds: Bounds<Pixels>, _window, cx| {
            let changed = {
                let mut lists = map.borrow_mut();
                lists
                    .get_mut(&list_id)
                    .map(|state| state.measure_row(index, bounds.size.height.as_f32()))
                    .unwrap_or(false)
            };
            if changed {
                cx.notify(view_id);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top(px(0.0))
    .left(px(0.0))
    .size_full();
    div()
        .relative()
        .w_full()
        .child(row)
        .child(probe)
        .into_any_element()
}

fn list_virtual_viewport(
    list_id: &str,
    item_count: usize,
    config: crate::virtual_scroll::VirtualNodeConfig,
    flex_fills: bool,
    ctx: &mut RenderCtx<'_>,
    mut render_item: impl FnMut(usize, &mut RenderCtx<'_>) -> Option<AnyElement>,
) -> (Div, VirtualRenderStats) {
    let (offset, total_height, stats) = {
        let mut lists = ctx.state.virtual_lists.borrow_mut();
        let state = lists
            .entry(list_id.to_string())
            .or_insert_with(|| VirtualListState::new(config));
        state.sync(item_count, config);
        let viewport = config.viewport_height;
        let visible = state.model.visible_range(state.offset, viewport, 0);
        let rendered = state
            .model
            .visible_range(state.offset, viewport, config.overscan);
        let stats = VirtualRenderStats {
            node_id: list_id.to_string(),
            total_items: item_count,
            scroll_offset: state.offset,
            max_offset: state.model.max_offset(viewport),
            viewport_height: viewport,
            visible_range: visible.clone(),
            rendered_range: rendered.clone(),
            total_height: state.model.total_height(),
        };
        state.last_stats = Some(stats.clone());
        (state.offset, state.model.total_height(), stats)
    };
    let (top_gap, bottom_gap) = {
        let lists = ctx.state.virtual_lists.borrow();
        lists
            .get(list_id)
            .map(|state| {
                let start = state.model.offset_of(stats.rendered_range.start);
                let end = state.model.offset_of(stats.rendered_range.end);
                (start, (total_height - end).max(0.0))
            })
            .unwrap_or((0.0, total_height))
    };
    let scroll_view = ctx.view.clone();
    let scroll_id = list_id.to_string();
    let mut viewport = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .overflow_hidden()
        .on_scroll(move |event, window, cx| {
            let delta_y = match event.delta {
                gpui::ScrollDelta::Pixels(point) => point.y.as_f32(),
                gpui::ScrollDelta::Lines(point) => point.y * 24.0,
            };
            scroll_view.update(cx, |view, cx| {
                view.scroll_node_by(&scroll_id, delta_y, window, cx);
            });
            cx.stop_propagation();
        });
    if flex_fills {
        viewport = viewport.flex_1().min_h(px(0.0));
        let map = ctx.state.anchor_bounds.clone();
        let view_id = ctx.view.entity_id();
        let key = format!("{list_id}\u{1}viewport");
        let bounds_probe = gpui::canvas(
            move |bounds: Bounds<Pixels>, _window, cx| {
                let changed = {
                    let mut bounds_map = map.borrow_mut();
                    match bounds_map.get(&key) {
                        Some(previous) if *previous == bounds => false,
                        _ => {
                            bounds_map.insert(key.clone(), bounds);
                            true
                        }
                    }
                };
                if changed {
                    cx.notify(view_id);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full();
        viewport = viewport.child(bounds_probe);
    } else {
        viewport = viewport.h(px(config.viewport_height));
    }
    // Lay the windowed rows out in absolute model coordinates inside a
    // content strip translated by the current scroll offset. Previously the
    // top spacer used `offset_of(start)` without subtracting `state.offset`,
    // which pushed every rendered row far below the viewport after scrolling.
    let mut content = div()
        .absolute()
        .top(px(-offset))
        .left(px(0.0))
        .flex()
        .flex_col()
        .w_full();
    if top_gap > 0.0 {
        content = content.child(div().h(px(top_gap)).flex_shrink_0());
    }
    for index in stats.rendered_range.clone() {
        if let Some(row) = render_item(index, ctx) {
            content = content.child(list_measured_row(list_id, index, row, ctx));
        }
    }
    if bottom_gap > 0.0 {
        content = content.child(div().h(px(bottom_gap)).flex_shrink_0());
    }
    viewport = viewport.child(content);
    (viewport, stats)
}

fn find_parent<'a>(root: &'a Node, target: &str) -> Option<&'a Node> {
    for child in &root.children {
        if child.id == target {
            return Some(root);
        }
        if let Some(parent) = find_parent(child, target) {
            return Some(parent);
        }
    }
    None
}

fn resolved_dimension_px(dimension: trel_theme::ResolvedDimension) -> f32 {
    match dimension {
        trel_theme::ResolvedDimension::Px(value) => value.max(0.0),
        trel_theme::ResolvedDimension::Percent(_) => 0.0,
    }
}

fn compiled_vertical_border(compiled: &trel_theme::CompiledStyle) -> f32 {
    let Some(border) = compiled.border.as_ref() else {
        return 0.0;
    };
    let width = border.width.unwrap_or(0.0).max(0.0);
    let sides = border.sides.unwrap_or_else(trel_core::BorderSides::all);
    width * (f32::from(sides.top) + f32::from(sides.bottom))
}

fn compiled_vertical_inset(compiled: &trel_theme::CompiledStyle) -> f32 {
    let mut inset = compiled_vertical_border(compiled);
    if let Some(padding) = compiled.padding.as_ref() {
        inset += padding.top.map(resolved_dimension_px).unwrap_or(0.0);
        inset += padding.bottom.map(resolved_dimension_px).unwrap_or(0.0);
    }
    inset.max(0.0)
}

/// Vertical padding + border consumed by a container's box model. GPUI
/// resolves percentage sizes against the parent's content box, not its outer
/// bounds; this is the first-frame estimate before the list's own measured
/// bounds converge the viewport height.
fn parent_vertical_inset(parent: &Node, theme: &ResolvedTheme) -> f32 {
    let compiled = resolve_node_style_with_overrides(
        theme,
        parent,
        layout::description_style_overrides(parent).as_ref(),
    );
    compiled_vertical_inset(&compiled)
}

/// Applies an explicit `NodeStyle` height / max-height and any measured
/// flex-fill viewport bounds to a list's virtual scroll config.
pub(crate) fn apply_list_virtual_viewport(
    node: &Node,
    compiled: &trel_theme::CompiledStyle,
    config: &mut crate::virtual_scroll::VirtualNodeConfig,
    flex_fills: bool,
    ctx: &RenderCtx<'_>,
) {
    // Percentage dimensions resolve against the measured parent container
    // (falling back to the window root bounds from the previous frame).
    let percent_base = || -> Option<f32> {
        let bounds = ctx.state.anchor_bounds.borrow();
        if let Some(parent) = find_parent(ctx.root, &node.id) {
            if let Some(bounds) = bounds.get(&parent.id) {
                return Some(
                    (bounds.size.height.as_f32() - parent_vertical_inset(parent, ctx.theme))
                        .max(0.0),
                );
            }
        }
        bounds
            .get(&ctx.root.id)
            .map(|root| root.size.height.as_f32())
    };
    let resolve_dimension =
        |dimension: Option<trel_theme::ResolvedDimension>, base: &mut Option<f32>| -> Option<f32> {
            match dimension {
                Some(trel_theme::ResolvedDimension::Px(value)) if value > 0.0 => Some(value),
                Some(trel_theme::ResolvedDimension::Percent(percent)) if percent > 0.0 => {
                    if base.is_none() {
                        *base = percent_base();
                    }
                    base.map(|height| height * percent / 100.0)
                }
                _ => None,
            }
        };
    let mut base = None;
    let explicit_height = resolve_dimension(compiled.height, &mut base);
    let explicit_max = resolve_dimension(compiled.max_height, &mut base);
    if let Some(height) = match (explicit_height, explicit_max) {
        (Some(height), Some(max)) => Some(height.min(max)),
        (Some(height), None) => Some(height),
        (None, Some(max)) => Some(max),
        (None, None) => None,
    } {
        config.viewport_height = height.max(1.0);
    }
    if flex_fills {
        let key = format!("{}\u{1}viewport", node.id);
        if let Some(bounds) = ctx.state.anchor_bounds.borrow().get(&key) {
            let measured = bounds.size.height.as_f32();
            if measured > 1.0 {
                config.viewport_height = match explicit_max {
                    Some(cap) => measured.min(cap).max(1.0),
                    None => measured,
                };
            }
        }
    } else if let Some(bounds) = ctx.state.anchor_bounds.borrow().get(&node.id) {
        // The rendered outer box already reflects percentage/pixel height and
        // max-height (including parent padding/border content-box resolution);
        // subtract the list's own inset to get the inner viewport height.
        let measured = (bounds.size.height.as_f32() - compiled_vertical_inset(compiled)).max(0.0);
        if measured > 1.0 {
            let capped = explicit_max
                .map(|cap| measured.min(cap))
                .unwrap_or(measured);
            config.viewport_height = capped.max(1.0);
        }
    }
}

fn render_list_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    // Keep the older shared list helper referenced while this path owns the
    // CompiledStyle-aware list layout (avoids dead-code drift for that module).
    let _ = super::stateful_extra::render_list_stateful;
    let theme = ctx.theme;
    let compiled = resolve_declared_style(theme, node);
    let tokens = node.compile_props();
    let desc_max_height = tokens
        .u32("max-h")
        .map(|value| value.clamp(32, 4096) as f32);
    let flex_fills = compiled.flex_1 == Some(true)
        || compiled.grow.is_some_and(|grow| grow > 0.0)
        || compiled.height.is_some();
    let mut config = node_virtual_config(
        node,
        ctx.virtual_scroll,
        ctx.virtual_scroll.default_viewport_height,
    );
    apply_list_virtual_viewport(node, &compiled, &mut config, flex_fills, ctx);
    if config.should_virtualize(node.children.len()) {
        let children: Vec<Node> = node.children.clone();
        let (viewport, _stats) = list_virtual_viewport(
            &node.id,
            children.len(),
            config,
            flex_fills,
            ctx,
            |index, ctx| {
                children
                    .get(index)
                    .map(|child| render_node_stateful(child, ctx))
            },
        );
        let mut outer = div()
            .id(node.id.clone())
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.0))
            .min_h(px(0.0));
        if !flex_fills {
            if let Some(max_height) = desc_max_height {
                if compiled.max_height.is_none() && compiled.height.is_none() {
                    outer = outer.max_h(px(max_height)).overflow_hidden();
                }
            }
        }
        let outer = outer.child(viewport);
        let outer = apply_style(outer, &compiled);
        return probeable(outer, ctx, &node.id).into_any_element();
    }
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut list = div()
        .id(node.id.clone())
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(0.0));
    if let Some(max_height) = desc_max_height {
        if compiled.max_height.is_none() && !flex_fills {
            list = list.max_h(px(max_height));
        }
    }
    if desc_max_height.is_some()
        || flex_fills
        || compiled.max_height.is_some()
        || matches!(compiled.overflow, Some(Overflow::Scroll | Overflow::Auto))
    {
        list = list.overflow_y_scroll();
    }
    let list = apply_style(list.children(children), &compiled);
    probeable(list, ctx, &node.id).into_any_element()
}

fn render_list_item_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let selected = node.state.selected;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let drop_active = node.state.drop_target
        || (ctx.state.drag.is_dragging() && ctx.state.drag.target_id() == Some(node.id.as_str()));
    let source_active = node.state.dragging
        || (ctx.state.drag.is_active() && ctx.state.drag.source_id() == Some(node.id.as_str()));
    let background = background_fill_or(
        &compiled,
        if selected || drop_active {
            theme.colors.accent_soft
        } else {
            Color::TRANSPARENT
        },
    );
    let border = if drop_active {
        theme.colors.accent_dot
    } else {
        border_color(&compiled, theme.colors.hairline)
    };
    let fg = foreground_color(&compiled, theme.colors.ink);
    let mut item = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .px(px(theme.spacing.md))
        .py(px(theme.spacing.sm))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(background);
    if source_active && compiled.opacity.is_none() {
        item = item.opacity(0.6);
    }
    if node.children.is_empty() {
        let text = join_label_value(node);
        if !text.is_empty() {
            item = item.child(apply_text_style(
                styled_text(
                    div().child(SharedString::from(text)),
                    theme,
                    TypeScale::Body,
                    fg,
                ),
                &compiled,
            ));
        }
        let free_text = tokens.free_text();
        if !free_text.is_empty() {
            item = item.child(styled_text(
                div().child(SharedString::from(free_text.to_string())),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ));
        }
    } else {
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        item = item.children(children);
    }
    let item = apply_style(item, &compiled);
    let mut stateful = item.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        stateful = hoverable(
            stateful,
            true,
            state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover),
        );
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Select]);
        if crate::drag::is_drag_source(node) {
            let view = ctx.view.clone();
            let id = node.id.clone();
            stateful = stateful.on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let id = id.clone();
                view.update(cx, |view, cx| {
                    view.begin_drag(&id, event.position, cx);
                });
            });
        }
        let hover_view = ctx.view.clone();
        let hover_id = node.id.clone();
        stateful = stateful.on_hover(move |hovered, window, cx| {
            hover_view.update(cx, |view, cx| {
                view.hover_node(&hover_id, *hovered, window, cx);
            });
        });
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_form_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut form = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.md))
        .w_full();
    if !node.label.trim().is_empty() {
        form = form.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    probeable(form.children(children), ctx, &node.id).into_any_element()
}

fn render_form_field_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut field = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full();
    if !node.label.trim().is_empty() || node.state.required {
        let label = if node.state.required {
            format!("{} *", node.label)
        } else {
            node.label.clone()
        };
        field = field.child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        field = field.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    field = field.children(children);
    if let Some(error) = field_error(theme, node) {
        field = field.child(error);
    }
    probeable(field, ctx, &node.id).into_any_element()
}

fn render_combobox_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let options = field_options(node);
    let enabled = node.state.enabled;
    let invalid = node.state.invalid.is_some();
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let value = ctx
        .state
        .value_previews
        .get(&node.id)
        .cloned()
        .or_else(|| node.value.clone())
        .unwrap_or_default();
    let combo_options = super::more::combobox_options(node);
    let compiled = theme.resolve_style(node);
    let compact = node.variant.as_deref() == Some("compact");
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs));
    if compiled.width.is_none() {
        column = column.w_full();
    }
    if !compact {
        if let Some(header) = field_header(node, theme, &options) {
            column = column.child(header);
        }
    }
    let border = if invalid || focused {
        theme.colors.ink
    } else {
        theme.colors.hairline
    };
    let trigger = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(border.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .child(styled_text(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .child(SharedString::from(value.clone())),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        ))
        .child(icons::icon_element(
            "chevron-down",
            14.0,
            theme.colors.ink_muted.to_hsla(),
        ));
    let trigger = apply_style(trigger, &compiled);
    let mut stateful = trigger.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        let strong = theme.colors.strong;
        stateful = stateful.hover(move |style| style.border_color(strong.to_hsla()));
        let click_view = ctx.view.clone();
        let click_id = node.id.clone();
        stateful = stateful.cursor_pointer().on_click(move |_, _, cx| {
            let id = click_id.clone();
            click_view.update(cx, |view, cx| view.cycle_combobox(&id, cx));
        });
    } else {
        stateful = stateful.opacity(0.55);
    }
    if invalid || (enabled && focused) {
        stateful = stateful.shadow(theme.shadows.focus_halo.to_gpui());
    }
    let stateful = probeable(stateful, ctx, &node.id);
    column = column.child(stateful);
    if !compact {
        // Options parsed from `Options: a, b, c` or children labels; selecting an
        // option stores a local preview and reports value/action callbacks.
        if !combo_options.is_empty() {
            let mut opts = div().flex().flex_col().gap(px(2.0)).w_full();
            for option in &combo_options {
                let selected = *option == value;
                let mut row = div()
                    .id(format!("{}::option::{option}", node.id))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(theme.spacing.sm))
                    .py(px(4.0))
                    .rounded(px(theme.radii.sm))
                    .bg(if selected {
                        theme.colors.accent_soft.to_gpui()
                    } else {
                        Color::TRANSPARENT.to_gpui()
                    })
                    .hover(|style| style.bg(theme.colors.hover.to_gpui()))
                    .child(styled_text(
                        div().child(SharedString::from(option.clone())),
                        theme,
                        TypeScale::Small,
                        if selected {
                            theme.colors.ink
                        } else {
                            theme.colors.ink_secondary
                        },
                    ));
                if selected {
                    row = row.child(icons::icon_element(
                        "check",
                        12.0,
                        theme.colors.accent_dot.to_hsla(),
                    ));
                }
                if enabled {
                    let option_view = ctx.view.clone();
                    let option_node = node.id.clone();
                    let option_text = option.clone();
                    row = row.cursor_pointer().on_click(move |_, _, cx| {
                        let node_id = option_node.clone();
                        let value = option_text.clone();
                        option_view.update(cx, |view, cx| {
                            view.select_combobox_option(&node_id, value, cx);
                        });
                    });
                }
                opts = opts.child(row);
            }
            column = column.child(opts);
        } else if !node.children.is_empty() {
            let children: Vec<AnyElement> = node
                .children
                .iter()
                .map(|child| render_node_stateful(child, ctx))
                .collect();
            column = column.child(div().flex().flex_col().gap(px(2.0)).children(children));
        }
        if let Some(error) = field_error(theme, node) {
            column = column.child(error);
        }
    }
    column.into_any_element()
}

fn boxed_placeholder(
    width: f32,
    height: f32,
    radius: f32,
    alt: String,
    theme: &ResolvedTheme,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .overflow_hidden()
        .child(styled_text(
            div().child(SharedString::from(format!("? {alt}"))),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ))
        .into_any_element()
}

fn render_image_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let width = layout::extent(node, "w", 16.0, 1024.0).unwrap_or_else(|| {
        if tokens.has_flag("sm") {
            96.0
        } else if tokens.has_flag("lg") {
            320.0
        } else {
            240.0
        }
    });
    let height = layout::extent(node, "h", 16.0, 1024.0).unwrap_or_else(|| {
        if tokens.has_flag("sm") {
            64.0
        } else if tokens.has_flag("lg") {
            200.0
        } else {
            140.0
        }
    });
    let radius = if tokens.has_flag("circle") {
        999.0
    } else if tokens.has_flag("lg") {
        theme.radii.lg
    } else if tokens.has_flag("sm") {
        theme.radii.sm
    } else {
        theme.radii.md
    };
    let alt = if node.label.trim().is_empty() {
        "Image"
    } else {
        node.label.as_str()
    };
    let placeholder = || {
        div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(width))
            .h(px(height))
            .rounded(px(radius))
            .border_1()
            .border_color(theme.colors.hairline.to_hsla())
            .bg(theme.colors.subtle.to_gpui())
            .overflow_hidden()
            .child(styled_text(
                div().child(SharedString::from(format!("▧ {alt}"))),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ))
            .into_any_element()
    };
    let value = node.value.as_deref().unwrap_or("").trim();
    if ctx.allow_local_images && is_local_image_path(value) {
        // Local files are opt-in (`RenderOptions::allow_local_images(true)`)
        // and loaded/cached by GPUI's asset system; failures fall back to the
        // deterministic alt-text placeholder.
        let alt_owned = alt.to_string();
        let theme_owned = theme.clone();
        let fallback =
            move || boxed_placeholder(width, height, radius, alt_owned.clone(), &theme_owned);
        return gpui::img(std::path::PathBuf::from(value))
            .w(px(width))
            .h(px(height))
            .rounded(px(radius))
            .with_fallback(fallback)
            .into_any_element();
    }
    placeholder()
}

/// Whether an `Image.value` is a local filesystem path eligible for GPUI's
/// asset loader. Remote URLs, protocol-relative URLs and data URIs always
/// stay on the deterministic alt-text placeholder.
pub fn is_local_image_path(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.starts_with("//") || value.starts_with("data:") {
        return false;
    }
    !value.contains("://")
}

// ---- Focusable tabs ---------------------------------------------------------

fn render_tab_list_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let active_index = node
        .children
        .iter()
        .enumerate()
        .find(|(_, child)| child.role == Role::Tab && child.state.selected && child.state.enabled)
        .or_else(|| {
            node.children
                .iter()
                .enumerate()
                .find(|(_, child)| child.role == Role::Tab && child.state.enabled)
        })
        .map(|(index, _)| index);
    let compiled = theme.resolve_style(node);
    let mut strip = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .w_full();
    for (index, child) in node.children.iter().enumerate() {
        if child.role == Role::Tab {
            strip = strip.child(render_tab_stateful(child, ctx, Some(index) == active_index));
        } else {
            strip = strip.child(render_node_stateful(child, ctx));
        }
    }
    let strip = apply_style(strip, &compiled);
    probeable(strip, ctx, &node.id).into_any_element()
}

fn render_tab_stateful(node: &Node, ctx: &mut RenderCtx<'_>, roving_stop: bool) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let selected = node.state.selected;
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let fg = if !enabled {
        theme.colors.ink_muted
    } else if selected || focused || roving_stop {
        foreground_color(&compiled, theme.colors.ink)
    } else {
        theme.colors.ink_secondary
    };
    let tab_bg = background_fill_or(
        &compiled,
        if selected {
            theme.colors.canvas
        } else {
            Color::TRANSPARENT
        },
    );
    let tab_border = border_color(
        &compiled,
        if selected {
            theme.colors.ink
        } else {
            Color::TRANSPARENT
        },
    );
    let tab = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .px(px(theme.spacing.md))
        .py(px(6.0))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(tab_border.to_hsla())
        .bg(tab_bg)
        .child(apply_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Label,
                fg,
            ),
            &compiled,
        ));
    let tab = apply_style(tab, &compiled);
    let mut stateful = tab.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover);
        stateful = hoverable(stateful, true, hover_bg);
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Select, Action::Click]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if selected && compiled.shadow.is_none() {
        stateful = stateful.shadow(theme.shadows.whisper.to_gpui());
    }
    if enabled && focused {
        let focus_border =
            state_border(&compiled, StyleState::Focused).unwrap_or(theme.colors.focus_ring);
        stateful = stateful
            .border_color(focus_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_tab_panel_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    if !node.state.selected {
        return div().into_any_element();
    }
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let panel = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .pt(px(theme.spacing.sm))
        .children(children);
    let panel = apply_style(panel, &compiled);
    probeable(panel, ctx, &node.id).into_any_element()
}

// ---- Editable inputs --------------------------------------------------------

pub(crate) fn render_text_input_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let options = field_options(node);
    if !focus::is_editable(node) {
        return render_text_input_readonly(node, ctx, &options);
    }
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let invalid = node.state.invalid.is_some();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if let Some(header) = field_header(node, theme, &options) {
        column = column.child(header);
    }
    let compiled = theme.resolve_style(node);
    let border = border_color(
        &compiled,
        if invalid || focused {
            theme.colors.ink
        } else {
            theme.colors.hairline
        },
    );
    let surface = editor_surface(node, ctx, &options, false, border, focused);
    column = column.child(surface);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    probeable(column, ctx, &node.id).into_any_element()
}

fn render_text_input_readonly(
    node: &Node,
    ctx: &mut RenderCtx<'_>,
    options: &crate::components::render::FieldOptions,
) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let invalid = node.state.invalid.is_some();
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let value = node.value.clone().unwrap_or_default();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if let Some(header) = field_header(node, theme, options) {
        column = column.child(header);
    }
    let display_value = if options.password {
        "•".repeat(value.chars().count())
    } else {
        value
    };
    let border = border_color(&compiled, theme.colors.hairline);
    let bg = background_fill_or(&compiled, theme.colors.canvas);
    let fg = foreground_color(&compiled, theme.colors.ink);
    let mut input = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_h(px(34.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg);
    if let Some(prefix) = &options.prefix {
        input = input.child(styled_text(
            div().child(SharedString::from(prefix.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let show_placeholder = display_value.is_empty();
    let content = if show_placeholder {
        options.hint.clone()
    } else {
        display_value
    };
    let scale = if options.mono {
        TypeScale::Mono
    } else {
        TypeScale::Body
    };
    input = input.child(apply_text_style(
        styled_text(
            div().flex_1().truncate().child(SharedString::from(content)),
            theme,
            scale,
            if show_placeholder {
                theme.colors.ink_muted
            } else {
                fg
            },
        ),
        &compiled,
    ));
    if let Some(suffix) = &options.suffix {
        input = input.child(styled_text(
            div().child(SharedString::from(suffix.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if options.clear && preferred_action(node, &[Action::SetText]).is_some() {
        input = input.child(icons::icon_element(
            "x",
            13.0,
            theme.colors.ink_muted.to_hsla(),
        ));
    }
    let input = apply_style(input, &compiled);
    let mut stateful = input.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        let hover_border =
            state_border(&compiled, StyleState::Hover).unwrap_or(theme.colors.strong);
        stateful = stateful.hover(move |style| style.border_color(hover_border.to_hsla()));
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if invalid {
        let invalid_border = state_border(&compiled, StyleState::Invalid).unwrap_or(border);
        stateful = stateful
            .border_color(invalid_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    if enabled && focused {
        let focus_border =
            state_border(&compiled, StyleState::Focused).unwrap_or(theme.colors.focus_ring);
        stateful = stateful
            .border_color(focus_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    column = column.child(probeable(stateful, ctx, &node.id));
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    column.into_any_element()
}

fn render_textarea_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let options = field_options(node);
    if !focus::is_editable(node) {
        let enabled = node.state.enabled;
        let invalid = node.state.invalid.is_some();
        let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
        let value = node.value.clone().unwrap_or_default();
        let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
        if let Some(header) = field_header(node, theme, &options) {
            column = column.child(header);
        }
        let compiled = theme.resolve_style(node);
        let border = border_color(&compiled, theme.colors.hairline);
        let bg = background_fill_or(&compiled, theme.colors.canvas);
        let content = if value.is_empty() {
            options.hint.clone()
        } else {
            value
        };
        let mut input = div()
            .flex()
            .flex_col()
            .w_full()
            .min_h(px(96.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(uniform_radius(&compiled, theme.radii.md)))
            .border(px(border_width(&compiled, 1.0)))
            .border_color(border.to_hsla())
            .bg(bg)
            .child(styled_text(
                div()
                    .w_full()
                    .whitespace_normal()
                    .child(SharedString::from(content)),
                theme,
                if options.mono {
                    TypeScale::Mono
                } else {
                    TypeScale::Body
                },
                theme.colors.ink_muted,
            ));
        if !node.children.is_empty() {
            let children: Vec<AnyElement> = node
                .children
                .iter()
                .map(|child| render_node_stateful(child, ctx))
                .collect();
            input = input.child(div().flex().flex_col().children(children));
        }
        let input = apply_style(input, &compiled).min_h(px(96.0));
        let mut stateful = input.id(node.id.clone());
        if enabled {
            let handle = ctx.state.focus_handle(&node.id, ctx.cx);
            stateful = stateful.track_focus(&handle);
            stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        } else if compiled.opacity.is_none() {
            stateful = stateful.opacity(0.55);
        }
        if invalid {
            let invalid_border = state_border(&compiled, StyleState::Invalid).unwrap_or(border);
            stateful = stateful.border_color(invalid_border.to_hsla());
        }
        stateful = with_focus_ring(stateful, enabled && focused, theme);
        column = column.child(probeable(stateful, ctx, &node.id));
        if let Some(error) = field_error(theme, node) {
            column = column.child(error);
        }
        return column.into_any_element();
    }
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let invalid = node.state.invalid.is_some();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if let Some(header) = field_header(node, theme, &options) {
        column = column.child(header);
    }
    let compiled = theme.resolve_style(node);
    let border = border_color(
        &compiled,
        if invalid || focused {
            theme.colors.ink
        } else {
            theme.colors.hairline
        },
    );
    let surface = editor_surface(node, ctx, &options, true, border, focused);
    column = column.child(surface);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    probeable(column, ctx, &node.id).into_any_element()
}

pub(crate) fn editor_surface(
    node: &Node,
    ctx: &mut RenderCtx<'_>,
    options: &crate::components::render::FieldOptions,
    multiline: bool,
    border: Color,
    focused: bool,
) -> Stateful<Div> {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let view = ctx.view.clone();
    let node_id = node.id.clone();
    let placeholder = options.hint.clone();
    let layout_cache = ctx.state.input_layouts.clone();
    let palette = node.role == Role::CommandPalette;
    let use_mono = options.mono || palette;
    let scale = if use_mono {
        TypeScale::Mono
    } else {
        TypeScale::Body
    };
    let spec = scale.spec();
    let fg = foreground_color(&compiled, theme.colors.ink);
    let visual = InputVisualStyle {
        font: spec.font(&theme.fonts),
        font_size: spec.size,
        line_height: spec.line_height,
        color: fg.to_hsla(),
        muted_color: theme.colors.ink_muted.to_hsla(),
        selection_color: theme.colors.accent_dot.with_alpha(0.25).to_hsla(),
        marked_color: theme.colors.accent_dot.to_hsla(),
        password: options.password,
    };
    let text_color = fg;

    let paint_view = view.clone();
    let paint_id = node_id.clone();
    let paint_handle = handle.clone();
    let paint_placeholder = placeholder.clone();
    let paint_visual = visual.clone();
    let paint_cache = layout_cache;
    let canvas = gpui::canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
            window.handle_input(
                &paint_handle,
                ElementInputHandler::new(bounds, paint_view.clone()),
                cx,
            );
            let (text, selection_range, caret_byte, marked_range, focused_now) = {
                let view_ref = paint_view.read(cx);
                match view_ref.state.edits.get(&paint_id) {
                    Some(edit) => (
                        edit.text.clone(),
                        edit.selection.range(),
                        edit.selection.head,
                        edit.marked_range(),
                        view_ref.state.focused.as_deref() == Some(paint_id.as_str()),
                    ),
                    None => (String::new(), 0..0, 0, None, false),
                }
            };
            let display = display_text_for(&text, paint_visual.password);
            let to_display = |byte: usize| {
                if paint_visual.password {
                    char_count_prefix(&text, byte) * '?'.len_utf8()
                } else {
                    byte.min(display.len())
                }
            };
            let display_selection =
                to_display(selection_range.start)..to_display(selection_range.end);
            let display_marked = marked_range
                .as_ref()
                .map(|range| to_display(range.start)..to_display(range.end));
            let show_placeholder = text.is_empty();
            let paint_text = if show_placeholder {
                paint_placeholder.clone()
            } else {
                display.clone()
            };
            let runs = if paint_text.is_empty() {
                Vec::new()
            } else if show_placeholder {
                vec![TextRun {
                    len: paint_text.len(),
                    font: paint_visual.font.clone(),
                    color: paint_visual.muted_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }]
            } else {
                build_input_runs(
                    &paint_text,
                    &paint_visual,
                    &display_selection,
                    display_marked.as_ref(),
                )
            };
            let wrap_width = if multiline || palette {
                Some(bounds.size.width)
            } else {
                None
            };
            let shaped = window
                .text_system()
                .shape_text(
                    SharedString::from(paint_text),
                    px(paint_visual.font_size),
                    &runs,
                    wrap_width,
                    None,
                )
                .ok();
            let line_height_px = px(paint_visual.line_height);
            let mut caret_pos = Point::new(px(0.0), px(0.0));
            if let Some(lines) = &shaped {
                let mut y = bounds.origin.y;
                for line in lines {
                    let line_origin = point(bounds.origin.x, y);
                    let _ = line.paint_background(
                        line_origin,
                        line_height_px,
                        gpui::TextAlign::Left,
                        Some(bounds),
                        window,
                        cx,
                    );
                    let _ = line.paint(
                        line_origin,
                        line_height_px,
                        gpui::TextAlign::Left,
                        Some(bounds),
                        window,
                        cx,
                    );
                    y += line.size(line_height_px).height;
                }
                if focused_now {
                    if show_placeholder {
                        caret_pos = point(bounds.origin.x, bounds.origin.y);
                    } else {
                        let caret_display = to_display(caret_byte.min(text.len()));
                        let (x, cy) = caret_offset(lines, caret_display, paint_visual.line_height);
                        caret_pos = point(bounds.origin.x + px(x), bounds.origin.y + px(cy));
                    }
                }
            }
            if focused_now && display_marked.is_none() {
                let caret_bounds = Bounds::new(
                    point(caret_pos.x + px(1.0), caret_pos.y + px(2.0)),
                    size(px(1.5), px((paint_visual.line_height - 4.0).max(8.0))),
                );
                window.paint_quad(gpui::fill(caret_bounds, text_color.to_hsla()));
            }
            let cache = InputLayoutCache {
                bounds,
                line_height: paint_visual.line_height,
                caret_x: (caret_pos.x - bounds.origin.x).as_f32(),
                caret_y: (caret_pos.y - bounds.origin.y).as_f32(),
            };
            paint_cache.borrow_mut().insert(paint_id.clone(), cache);
        },
    )
    .flex_1()
    .min_w(px(0.0))
    .min_h(px(if multiline { 80.0 } else { 20.0 }));

    let mut box_el = div()
        .relative()
        .flex()
        .flex_row()
        .w_full()
        .min_h(px(if multiline { 96.0 } else { 34.0 }))
        .px(px(10.0))
        .py(px(if multiline { 8.0 } else { 6.0 }))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas));
    if multiline {
        box_el = box_el.items_start();
    } else {
        box_el = box_el.items_center();
    }
    if !multiline && !palette {
        if let Some(prefix) = &options.prefix {
            box_el = box_el.child(styled_text(
                div().child(SharedString::from(prefix.clone())),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ));
        }
    }
    box_el = box_el.child(canvas);
    if !multiline && !palette {
        if let Some(suffix) = &options.suffix {
            box_el = box_el.child(styled_text(
                div().child(SharedString::from(suffix.clone())),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ));
        }
    }

    let mut box_el = apply_style(box_el, &compiled);
    if multiline {
        box_el = box_el.min_h(px(96.0));
    }
    let click_view = view.clone();
    let click_id = node_id.clone();
    let click_handle = handle.clone();
    let move_view = view.clone();
    let move_id = node_id.clone();
    let up_view = view.clone();
    let up_id = node_id.clone();
    let key_view = view;
    let key_id = node_id.clone();
    let mut stateful = box_el
        .id(node_id)
        .track_focus(&handle)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let Some(byte) = click_view
                .read(cx)
                .hit_test_edit(&click_id, event.position, window)
            else {
                return;
            };
            let click_count = event.click_count;
            let shift = event.modifiers.shift;
            click_view.update(cx, |view, cx| {
                let Some(edit) = view.state.edits.get_mut(&click_id) else {
                    return;
                };
                if click_count >= 3 {
                    edit.select_line_at(byte);
                } else if click_count == 2 {
                    edit.select_word_at(byte);
                } else if shift {
                    edit.move_caret_to(byte, true);
                } else {
                    edit.begin_selection(byte);
                }
                view.state.focused = Some(click_id.clone());
                view.state.drag_select = (click_count == 1 && !shift).then(|| click_id.clone());
                cx.notify();
            });
            window.focus(&click_handle, cx);
        })
        .on_mouse_move(move |event, window, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let Some(byte) = move_view
                .read(cx)
                .hit_test_edit(&move_id, event.position, window)
            else {
                return;
            };
            move_view.update(cx, |view, cx| {
                if view.state.drag_select.as_deref() != Some(move_id.as_str()) {
                    return;
                }
                if let Some(edit) = view.state.edits.get_mut(&move_id) {
                    if edit.selection.head != byte {
                        edit.extend_selection_to(byte);
                        cx.notify();
                    }
                }
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            up_view.update(cx, |view, cx| {
                if view.state.drag_select.as_deref() == Some(up_id.as_str()) {
                    view.state.drag_select = None;
                    cx.notify();
                }
            });
        })
        .on_key_down(move |event, window, cx| {
            let handled = key_view.update(cx, |view, cx| {
                view.handle_editable_key(&key_id, event, window, cx)
            });
            if handled {
                cx.stop_propagation();
            }
        });
    if focused {
        let focus_border = state_border(&compiled, StyleState::Focused).unwrap_or(border);
        stateful = stateful
            .border_color(focus_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    } else if node.state.invalid.is_some() {
        let invalid_border = state_border(&compiled, StyleState::Invalid).unwrap_or(border);
        stateful = stateful.border_color(invalid_border.to_hsla());
    }
    if !node.state.enabled && compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful
}

fn char_count_prefix(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    // Round down to a char boundary if needed.
    let mut end = byte;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].chars().count()
}

fn render_tooltip_bubble(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut bubble = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .max_w(px(260.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.btn_bg.to_gpui())
        .px(px(theme.spacing.sm))
        .py(px(5.0))
        .shadow(theme.shadows.tooltip.to_gpui())
        .child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.btn_ink,
        ));
    if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
        bubble = bubble.child(styled_text(
            div().child(SharedString::from(value.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.inverse_muted,
        ));
    }
    bubble.into_any_element()
}

// ---- Overlays: modals, popups and toasts ------------------------------------

fn render_modal_layer(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let close_view = ctx.view.clone();
    let close_id = node.id.clone();
    let scrim = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .bg(theme.colors.scrim.to_gpui())
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            close_view.update(cx, |view, cx| {
                view.dismiss_overlay_by_id(&close_id, window, cx);
            });
        });

    let panel: Div = match node.role {
        Role::Dialog => render_dialog_panel(node, ctx),
        Role::Drawer => render_drawer_panel(node, ctx),
        Role::BottomSheet => render_bottom_sheet_panel(node, ctx),
        Role::ConfirmDialog => render_confirm_panel(node, ctx),
        Role::CommandPalette => render_palette_panel(node, ctx),
        _ => div(),
    };
    let panel = panel
        .id(format!("{}::panel", node.id))
        .track_focus(&handle)
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    let wrapper = match node.role {
        Role::Drawer => {
            let left = overlay::drawer_side(node) == OverlaySide::Left;
            let mut wrap = div().absolute().top(px(0.0)).h_full();
            if left {
                wrap = wrap.left(px(0.0));
            } else {
                wrap = wrap.right(px(0.0));
            }
            wrap.child(panel)
        }
        Role::BottomSheet => div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .child(panel),
        Role::CommandPalette => div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .flex_row()
            .items_start()
            .justify_center()
            .pt(px(72.0))
            .px(px(16.0))
            .child(panel),
        _ => div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.0))
            .child(panel),
    };

    let spec = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Base);
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .child(scrim)
        .child(wrapper)
        .with_animation(
            format!("{}::enter", node.id),
            gpui_animation(spec),
            |el, t| el.opacity(0.25 + 0.75 * t),
        )
        .into_any_element()
}

fn modal_panel_base(node: &Node, theme: &ResolvedTheme, width: f32) -> Div {
    let compiled = theme.resolve_style(node);
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w(px(width))
        .max_w(relative(0.94))
        .max_h(relative(0.88))
        .rounded(px(uniform_radius(&compiled, theme.radii.lg)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .p(px(theme.spacing.lg))
        .shadow(theme.shadows.dialog.to_gpui());
    apply_style(panel, &compiled)
}

fn dialog_title(node: &Node, theme: &ResolvedTheme, fallback: &str) -> Div {
    let compiled = theme.resolve_style(node);
    let label = if node.label.trim().is_empty() {
        fallback.to_string()
    } else {
        node.label.clone()
    };
    apply_text_style(
        styled_text(
            div().w_full().child(SharedString::from(label)),
            theme,
            TypeScale::Title,
            foreground_color(&compiled, theme.colors.ink),
        ),
        &compiled,
    )
}

fn render_dialog_panel(node: &Node, ctx: &mut RenderCtx<'_>) -> Div {
    let theme = ctx.theme;
    let mut panel = modal_panel_base(node, theme, 520.0).child(dialog_title(node, theme, "Dialog"));
    let mut body = Vec::new();
    let mut buttons = Vec::new();
    for child in &node.children {
        if child.role == Role::Button {
            buttons.push(render_node_stateful(child, ctx));
        } else {
            body.push(render_node_stateful(child, ctx));
        }
    }
    if !body.is_empty() {
        panel = panel.child(
            div()
                .id(format!("{}::body", node.id))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.sm))
                .overflow_y_scroll()
                .children(body),
        );
    }
    if !buttons.is_empty() {
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(theme.spacing.sm))
                .children(buttons),
        );
    }
    panel
}

fn render_drawer_panel(node: &Node, ctx: &mut RenderCtx<'_>) -> Div {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w(px(380.0))
        .max_w(relative(0.92))
        .h_full()
        .rounded(px(uniform_radius(&compiled, theme.radii.lg)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .p(px(theme.spacing.lg))
        .shadow(theme.shadows.drawer.to_gpui())
        .child(dialog_title(node, theme, "Drawer"));
    let mut panel = apply_style(panel, &compiled);
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    panel = panel.child(
        div()
            .id(format!("{}::body", node.id))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .overflow_y_scroll()
            .children(children),
    );
    panel
}

fn render_bottom_sheet_panel(node: &Node, ctx: &mut RenderCtx<'_>) -> Div {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .max_h(relative(0.85))
        .rounded(px(uniform_radius(&compiled, theme.radii.lg)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .p(px(theme.spacing.lg))
        .shadow(theme.shadows.sheet.to_gpui())
        .child(dialog_title(node, theme, "Sheet"));
    let mut panel = apply_style(panel, &compiled);
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div()
                .w_full()
                .child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        ));
    }
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    panel = panel.child(
        div()
            .id(format!("{}::body", node.id))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .overflow_y_scroll()
            .children(children),
    );
    panel
}

fn render_confirm_panel(node: &Node, ctx: &mut RenderCtx<'_>) -> Div {
    let theme = ctx.theme;
    let mut panel =
        modal_panel_base(node, theme, 420.0).child(dialog_title(node, theme, "Confirm"));
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div()
                .w_full()
                .whitespace_normal()
                .child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Body,
            theme.colors.ink_secondary,
        ));
    }
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    panel = panel.child(
        div()
            .flex()
            .flex_row()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .children(children),
    );
    panel
}

fn palette_command_ids(palette: &Node, query: &str) -> Vec<String> {
    let query = query.to_ascii_lowercase();
    palette
        .children
        .iter()
        .filter(|child| {
            child.role == Role::Button
                && child.state.enabled
                && (query.is_empty() || child.label.to_ascii_lowercase().contains(&query))
        })
        .map(|child| child.id.clone())
        .collect()
}

fn render_palette_panel(node: &Node, ctx: &mut RenderCtx<'_>) -> Div {
    let theme = ctx.theme;
    let placeholder = {
        let props = node.compile_props();
        let text = props.free_text();
        if text.is_empty() {
            "Type a command?".to_string()
        } else {
            text.to_string()
        }
    };
    let options = crate::components::render::FieldOptions {
        hint: placeholder,
        password: false,
        clear: false,
        mono: false,
        counter: false,
        max_length: None,
        prefix: None,
        suffix: None,
    };
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let search = editor_surface(node, ctx, &options, false, theme.colors.hairline, focused);
    let query = ctx
        .state
        .edits
        .get(&node.id)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let command_ids = palette_command_ids(node, &query);
    let selected = ctx
        .state
        .palette_selection
        .get(&node.id)
        .copied()
        .unwrap_or(0)
        .min(command_ids.len().saturating_sub(1));
    let mut list = div().flex().flex_col().gap(px(2.0)).w_full();
    if command_ids.is_empty() {
        list = list.child(styled_text(
            div()
                .px(px(theme.spacing.sm))
                .py(px(theme.spacing.md))
                .child(SharedString::from("No matching commands")),
            theme,
            TypeScale::Small,
            theme.colors.ink_muted,
        ));
    } else {
        for (index, id) in command_ids.iter().enumerate() {
            if let Some(command) = node.children.iter().find(|child| &child.id == id) {
                list = list.child(render_menu_item_stateful(
                    command,
                    ctx,
                    index == selected,
                    true,
                ));
            }
        }
    }
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w(px(560.0))
        .max_w(relative(0.96))
        .max_h(relative(0.82))
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.md))
        .shadow(theme.shadows.dialog.to_gpui())
        .child(search)
        .child(
            div()
                .id(format!("{}::list", node.id))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .overflow_y_scroll()
                .child(list),
        );
    let compiled = theme.resolve_style(node);
    apply_style(panel, &compiled)
}

fn render_popup_layer(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let anchor_id = focus::overlay_anchor_id(ctx.root, &node.id);
    let context_point = (node.role == Role::ContextMenu)
        .then(|| ctx.state.context_anchors.get(&node.id).copied())
        .flatten();
    let anchor_bounds = context_point
        .map(|point| Bounds::new(point, size(px(1.0), px(1.0))))
        .or_else(|| anchor_id.and_then(|id| ctx.state.anchor_bounds.borrow().get(&id).copied()));
    let panel: AnyElement = match node.role {
        Role::PopupMenu => render_menu_panel(node, ctx, false).into_any_element(),
        Role::ContextMenu => render_menu_panel(node, ctx, true).into_any_element(),
        Role::Popover => render_popover_panel(node, ctx, false),
        Role::HoverCard => render_popover_panel(node, ctx, true),
        _ => div().into_any_element(),
    };
    let panel = div()
        .id(format!("{}::panel", node.id))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(panel);
    let anchor = if node.role == Role::Popover || node.role == Role::HoverCard {
        anchored()
            .anchor(gpui::Anchor::TopLeft)
            .attach(
                anchor_bounds.unwrap_or_else(|| {
                    Bounds::new(point(px(24.0), px(24.0)), size(px(1.0), px(1.0)))
                }),
                gpui::Anchor::BottomLeft,
            )
            .offset(point(px(0.0), px(6.0)))
            .snap_to_window_with_margin(px(8.0))
    } else if context_point.is_some() {
        anchored()
            .anchor(gpui::Anchor::TopLeft)
            .attach(
                anchor_bounds.unwrap_or_else(|| {
                    Bounds::new(point(px(24.0), px(24.0)), size(px(1.0), px(1.0)))
                }),
                gpui::Anchor::TopLeft,
            )
            .offset(point(px(0.0), px(0.0)))
            .snap_to_window_with_margin(px(8.0))
    } else {
        anchored()
            .anchor(gpui::Anchor::TopLeft)
            .attach(
                anchor_bounds.unwrap_or_else(|| {
                    Bounds::new(point(px(24.0), px(24.0)), size(px(1.0), px(1.0)))
                }),
                gpui::Anchor::BottomLeft,
            )
            .offset(point(px(0.0), px(4.0)))
            .snap_to_window_with_margin(px(8.0))
    };
    let close_view = ctx.view.clone();
    let close_id = node.id.clone();
    let layer = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .child(anchor.child(panel));
    // Transparent click-catcher below the anchored panel closes the popup.
    // It sits behind the panel; the panel stops mouse propagation.
    let layer = div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            close_view.update(cx, |view, cx| {
                view.dismiss_overlay_by_id(&close_id, window, cx);
            });
        })
        .child(layer.child(bounds_probe(ctx, &node.id)));
    let spec = MotionSpec::from_tokens(&ctx.theme.motion, MotionSpeed::Fast);
    layer
        .with_animation(
            format!("{}::popup", node.id),
            gpui_animation(spec),
            |el, t| el.opacity(0.25 + 0.75 * t),
        )
        .into_any_element()
}

fn submenu_items(node: &Node) -> Vec<&Node> {
    if !matches!(node.role, Role::Button | Role::ListItem) {
        return Vec::new();
    }
    node.children
        .iter()
        .filter(|child| child.role != Role::Tooltip)
        .collect()
}

fn render_menu_panel(node: &Node, ctx: &mut RenderCtx<'_>, context: bool) -> Div {
    let theme = ctx.theme;
    let mut menu = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w(px(190.0))
        .max_w(px(320.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(4.0))
        .shadow(if context {
            theme.shadows.dialog.to_gpui()
        } else {
            theme.shadows.float.to_gpui()
        });
    if !node.children.is_empty() {
        let child_refs: Vec<&Node> = node.children.iter().collect();
        let children = render_menu_children(&child_refs, ctx, context, 0);
        menu = menu.child(div().flex().flex_col().gap(px(2.0)).children(children));
    }
    let compiled = theme.resolve_style(node);
    apply_style(menu, &compiled)
}

fn render_menu_children(
    nodes: &[&Node],
    ctx: &mut RenderCtx<'_>,
    context: bool,
    depth: usize,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    for child in nodes {
        let submenu = if depth < 3 {
            submenu_items(child)
        } else {
            Vec::new()
        };
        if submenu.is_empty() {
            out.push(match child.role {
                Role::Button => render_menu_item_stateful(child, ctx, false, false),
                Role::ListItem => render_menu_static_item(child, ctx),
                _ => render_node_stateful(child, ctx),
            });
        } else {
            out.push(render_submenu_entry(child, &submenu, ctx, context, depth));
        }
    }
    out
}

fn render_submenu_entry(
    node: &Node,
    submenu: &[&Node],
    ctx: &mut RenderCtx<'_>,
    context: bool,
    depth: usize,
) -> AnyElement {
    let theme = ctx.theme;
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let open = ctx.state.submenu_open.as_deref() == Some(node.id.as_str())
        || node.state.expanded == Some(true);
    let props = node.compile_props();
    let meta = props.free_text();
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.md))
        .px(px(theme.spacing.sm))
        .py(px(6.0))
        .rounded(px(theme.radii.sm))
        .bg(if open || focused {
            theme.colors.accent_soft.to_gpui()
        } else {
            Color::TRANSPARENT.to_gpui()
        })
        .child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Small,
            if enabled {
                theme.colors.ink
            } else {
                theme.colors.ink_muted
            },
        ));
    if !meta.is_empty() {
        row = row.child(styled_text(
            div().child(SharedString::from(meta)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    row = row.child(styled_text(
        div().child(SharedString::from("›")),
        theme,
        TypeScale::Caption,
        theme.colors.ink_muted,
    ));
    let mut stateful = row.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        let hover = theme.colors.hover;
        stateful = stateful
            .cursor_pointer()
            .hover(move |style| style.bg(hover.to_gpui()));
        let hover_view = ctx.view.clone();
        let hover_id = node.id.clone();
        stateful = stateful.on_hover(move |hovered, _, cx| {
            if *hovered {
                let id = hover_id.clone();
                hover_view.update(cx, |view, cx| {
                    view.set_submenu_open(Some(id), cx);
                });
            }
        });
        let click_view = ctx.view.clone();
        let click_id = node.id.clone();
        let is_open = open;
        stateful = stateful.on_click(move |_, _, cx| {
            cx.stop_propagation();
            let id = click_id.clone();
            click_view.update(cx, |view, cx| {
                if is_open {
                    view.set_submenu_open(None, cx);
                } else {
                    view.set_submenu_open(Some(id), cx);
                }
            });
        });
    } else {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    let row_el = probeable(stateful, ctx, &node.id).into_any_element();
    let mut wrapper = div().relative().w_full().child(row_el);
    if open && enabled {
        let nested = render_menu_children(submenu, ctx, context, depth + 1);
        let panel = div()
            .absolute()
            .left(px(186.0))
            .top(px(0.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .min_w(px(180.0))
            .max_w(px(300.0))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(theme.colors.hairline.to_hsla())
            .bg(theme.colors.canvas.to_gpui())
            .p(px(4.0))
            .shadow(if context {
                theme.shadows.dialog.to_gpui()
            } else {
                theme.shadows.float.to_gpui()
            })
            .occlude()
            .children(nested);
        wrapper = wrapper.child(panel);
    }
    wrapper.into_any_element()
}

fn render_menu_static_item(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let props = node.compile_props();
    let meta = props.free_text();
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.md))
        .px(px(theme.spacing.sm))
        .py(px(6.0))
        .child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        ));
    if !meta.is_empty() {
        row = row.child(styled_text(
            div().child(SharedString::from(meta)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    row.into_any_element()
}

fn render_menu_item_stateful(
    node: &Node,
    ctx: &mut RenderCtx<'_>,
    selected: bool,
    palette: bool,
) -> AnyElement {
    let theme = ctx.theme;
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let props = node.compile_props();
    let meta = props.free_text();
    let mut row = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.md))
        .px(px(theme.spacing.sm))
        .py(px(6.0))
        .rounded(px(theme.radii.sm))
        .bg(if selected {
            theme.colors.accent_soft.to_gpui()
        } else {
            Color::TRANSPARENT.to_gpui()
        })
        .child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Small,
            if enabled {
                theme.colors.ink
            } else {
                theme.colors.ink_muted
            },
        ));
    if !meta.is_empty() {
        row = row.child(styled_text(
            div().child(SharedString::from(meta)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let mut stateful = row.id(node.id.clone());
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        let hover = theme.colors.hover;
        stateful = stateful.hover(move |style| style.bg(hover.to_gpui()));
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Select]);
    } else {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    let _ = palette;
    probeable(stateful, ctx, &node.id).into_any_element()
}

fn render_popover_panel(node: &Node, ctx: &mut RenderCtx<'_>, hover: bool) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let focused = enabled && ctx.state.focused.as_deref() == Some(node.id.as_str());
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let panel = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .max_w(px(320.0))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .p(px(theme.spacing.md))
        .shadow(if hover {
            theme.shadows.tooltip.to_gpui()
        } else {
            theme.shadows.float.to_gpui()
        });
    let mut panel = apply_style(panel, &compiled)
        .id(node.id.clone())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    if enabled {
        panel = panel.track_focus(&handle);
    } else {
        panel = panel.opacity(0.55);
    }
    if !node.label.trim().is_empty() {
        panel = panel.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div()
                .w_full()
                .whitespace_normal()
                .child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        ));
    }
    if !node.children.is_empty() {
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        panel = panel.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .children(children),
        );
    }
    if hover {
        let hover_view = ctx.view.clone();
        let hover_id = node.id.clone();
        panel = panel.on_hover(move |hovered, window, cx| {
            let hovered = *hovered;
            let id = hover_id.clone();
            hover_view.update(cx, |view, cx| {
                view.hover_card_hover(&id, hovered, window, cx);
            });
        });
    }
    let panel = with_focus_ring(panel, focused, theme);
    probeable(panel, ctx, &node.id).into_any_element()
}

fn render_toast_stack(toasts: &[Node], ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let (visible, overflow) = overlay::toast_window(toasts.len());
    let start = toasts.len().saturating_sub(visible);
    let mut stack = div()
        .absolute()
        .right(px(16.0))
        .bottom(px(16.0))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(8.0));
    for toast in &toasts[start..] {
        stack = stack.child(render_toast_card(toast, ctx));
    }
    if overflow > 0 {
        stack = stack.child(styled_text(
            div().child(SharedString::from(format!("+{overflow} more"))),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    stack.into_any_element()
}

fn render_toast_card(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut card = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .min_w(px(260.0))
        .max_w(px(420.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .px(px(theme.spacing.md))
        .py(px(theme.spacing.sm))
        .shadow(theme.shadows.toast.to_gpui())
        .child(
            div()
                .size(px(7.0))
                .rounded_full()
                .bg(theme.colors.accent_dot.to_gpui()),
        )
        .child(styled_text(
            div()
                .flex_1()
                .whitespace_normal()
                .child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Small,
            theme.colors.ink,
        ));
    if !node.children.is_empty() {
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        card = card.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .children(children),
        );
    }
    let compiled = theme.resolve_style(node);
    let mut stateful = apply_style(card, &compiled).id(node.id.clone());
    if !node.state.enabled && compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    } else {
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click]);
    }
    let hover_view = ctx.view.clone();
    let hover_id = node.id.clone();
    stateful = stateful.on_hover(move |hovered, _, cx| {
        let hovered = *hovered;
        let id = hover_id.clone();
        hover_view.update(cx, |view, cx| view.toast_hover(&id, hovered, cx));
    });
    let probe = probeable(stateful, ctx, &node.id);
    let spec = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Fast);
    probe
        .with_animation(
            format!("{}::toast", node.id),
            gpui_animation(spec),
            |el, t| el.opacity(0.1 + 0.9 * t),
        )
        .into_any_element()
}

// ---- GPUI input/IME handler -------------------------------------------------

impl TrelView {
    fn focused_editable_context(&self) -> Option<(String, bool, Option<u32>)> {
        let id = self.state.focused.clone()?;
        let node = self.tree.find(&id)?.clone();
        let palette = node.role == Role::CommandPalette;
        if !node.state.enabled || (!palette && !focus::is_editable(&node)) {
            return None;
        }
        let options = field_options(&node);
        Some((id, node.role == Role::Textarea, options.max_length))
    }

    fn notify_edit_changed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.state.focus_handles.get(id).cloned() {
            window.notify_text_input_changed(&handle);
        }
        self.report_text_change(id, cx);
    }

    fn notify_selection_changed(&mut self, id: &str, window: &mut Window, _cx: &mut Context<Self>) {
        if let Some(handle) = self.state.focus_handles.get(id) {
            window.notify_text_selection_changed(handle);
        }
    }
}

impl EntityInputHandler for TrelView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let (id, _, _) = self.focused_editable_context()?;
        let edit = self.state.edits.get(&id)?;
        let len = byte_to_utf16(&edit.text, edit.text.len());
        let start = range.start.min(len);
        let end = range.end.min(len).max(start);
        if let Some(adjusted) = adjusted_range {
            *adjusted = start..end;
        }
        let bytes = utf16_range_to_byte(&edit.text, start..end);
        Some(edit.text[bytes].to_string())
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let id = self.state.focused.clone()?;
        let node = self.tree.find(&id)?;
        if !node.state.enabled
            || (ignore_disabled_input
                && !focus::is_editable(node)
                && node.role != Role::CommandPalette)
        {
            return None;
        }
        let edit = self.state.edits.get(&id)?;
        let (range, reversed) = edit.utf16_selection();
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let id = self.state.focused.as_ref()?;
        let edit = self.state.edits.get(id)?;
        edit.marked_utf16_range()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.state.focused.clone() else {
            return;
        };
        let had_mark = self
            .state
            .edits
            .get(&id)
            .map(|edit| edit.marked.is_some())
            .unwrap_or(false);
        if let Some(edit) = self.state.edits.get_mut(&id) {
            edit.unmark();
        }
        if had_mark {
            self.notify_edit_changed(&id, window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((id, _, max_chars)) = self.focused_editable_context() else {
            return;
        };
        let Some(edit) = self.state.edits.get(&id) else {
            return;
        };
        let byte_range = match replacement_range {
            Some(range) => utf16_range_to_byte(&edit.text, range),
            // Windows GPUI sends every IME composition/commit update with
            // `range = None`. Replace the active marked (preedit) range when
            // there is one; otherwise fall back to the current selection.
            None => edit
                .marked_range()
                .unwrap_or_else(|| edit.selection.range()),
        };
        let changed = self
            .state
            .edits
            .get_mut(&id)
            .map(|edit| edit.replace_range(byte_range, text, max_chars))
            .unwrap_or(false);
        if changed {
            self.notify_edit_changed(&id, window, cx);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((id, _, max_chars)) = self.focused_editable_context() else {
            return;
        };
        let Some(edit) = self.state.edits.get(&id) else {
            return;
        };
        let byte_range = match range_utf16 {
            Some(range) => utf16_range_to_byte(&edit.text, range),
            // Windows GPUI sends every composition update with `range = None`:
            // the new preedit must replace the previous marked range instead of
            // being inserted at the caret after it (which duplicated pinyin).
            None => edit
                .marked_range()
                .unwrap_or_else(|| edit.selection.range()),
        };
        let changed = self
            .state
            .edits
            .get_mut(&id)
            .map(|edit| edit.replace_and_mark(byte_range, new_text, new_selected_range, max_chars))
            .unwrap_or(false);
        if changed {
            self.notify_edit_changed(&id, window, cx);
            self.notify_selection_changed(&id, window, cx);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let id = self.state.focused.as_ref()?;
        let bounds = if let Some(cache) = self.state.input_layouts.borrow().get(id).copied() {
            Bounds::new(
                point(
                    cache.bounds.origin.x + px(cache.caret_x),
                    cache.bounds.origin.y + px(cache.caret_y),
                ),
                size(px(1.0), px(cache.line_height)),
            )
        } else {
            Bounds::new(
                point(element_bounds.origin.x, element_bounds.origin.y),
                size(px(1.0), px(20.0)),
            )
        };
        // Apply the same logical caret bounds to IMM32 through the platform
        // adapter when the GPUI window exposes an HWND. Errors (no HWND on the
        // mock platform, no IME context or non-Windows) are non-fatal: GPUI
        // 0.3 on Windows also positions its IME from these bounds itself.
        let _ = crate::native::sync_ime_caret_bounds(window, bounds);
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let id = self.state.focused.clone()?;
        let byte = self.hit_test_edit(&id, point, window)?;
        let text = self.state.edits.get(&id)?.text.clone();
        Some(byte_to_utf16(&text, byte))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.state.focused.clone() else {
            return;
        };
        let Some(edit) = self.state.edits.get_mut(&id) else {
            return;
        };
        let range = utf16_range_to_byte(&edit.text, range_utf16);
        edit.selection = crate::interaction::TextSelection::new(range.start, range.end);
        self.notify_selection_changed(&id, window, cx);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let (id, _, _) = self.focused_editable_context()?;
        let edit = self.state.edits.get(&id)?;
        Some(byte_to_utf16(&edit.text, edit.text.len()))
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.focused_editable_context().is_some()
    }

    fn text_input_configuration(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> TextInputConfiguration {
        let multiline = self
            .focused_editable_context()
            .map(|(_, multiline, _)| multiline)
            .unwrap_or(false);
        TextInputConfiguration {
            autocorrect: false,
            suggestions: false,
            input_action: if multiline {
                TextInputAction::Enter
            } else {
                TextInputAction::Done
            },
            ..Default::default()
        }
    }

    fn text_input_editable_range(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let (id, _, _) = self.focused_editable_context()?;
        let edit = self.state.edits.get(&id)?;
        Some(0..byte_to_utf16(&edit.text, edit.text.len()))
    }
}
