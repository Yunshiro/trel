//! GPUI element builders for the supported Trel roles.

use std::rc::Rc;

use gpui::{div, prelude::*, px, relative, AnyElement, Div, SharedString, Stateful};
use trel_core::{Action, Node, Overflow, Role, StyleState};
use trel_theme::ResolvedDimension;

use crate::animation::{interaction_graph, InteractionKind, InteractionTarget};
use crate::components::dispatch::RenderKind;
use crate::components::more::apply_box_constraints;
use crate::components::style::{
    apply_label_text_style, apply_style, apply_text_style, background_color, background_fill_or,
    border_color, border_width, definite_length, foreground_color, resolve_declared_style,
    resolve_icon_button_style, resolve_node_style_with_overrides, resolve_with_selected,
    state_background, state_border, state_foreground, uniform_radius, wrap_explicit_style,
};
use crate::icons;
use crate::layout::{self, Align};
use crate::text::{self, TypeScale};
use crate::theme::{Color, ResolvedTheme};

/// Host callback invoked when a declared action is triggered in the UI.
///
/// T0 never mutates the semantic tree itself: toggling a checkbox or clicking
/// a button reports an [`ActionEvent`] to the host, which is expected to update
/// the tree and re-render the view.
pub type ActionCallback = Rc<dyn Fn(ActionEvent)>;

/// One UI-triggered semantic action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionEvent {
    pub node_id: String,
    pub role: Role,
    pub action: Action,
    /// Optional string argument for actions that carry one (for example `set-text`/`drag`);
    /// most pointer/keyboard actions emit `None`. Hosts can pass it directly to
    /// `Session::act(node_id, action, arg.as_deref())`.
    pub arg: Option<String>,
}

/// Borrowed rendering context shared by all node renderers.
pub struct RenderContext<'a> {
    pub theme: &'a ResolvedTheme,
    pub on_action: Option<&'a ActionCallback>,
    /// Window display scale factor used for HiDPI hairlines/pixel snapping.
    /// Static previews default to `1.0`.
    pub scale_factor: f32,
}

/// Renders one semantic node and its subtree into a GPUI element.
pub fn render_node(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let element = match RenderKind::for_role(node.role) {
        RenderKind::Window => render_window(node, ctx),
        RenderKind::Screen => render_screen(node, ctx),
        RenderKind::Toolbar => render_toolbar(node, ctx),
        RenderKind::Row => render_row(node, ctx),
        RenderKind::Stack => render_stack(node, ctx),
        RenderKind::Grid => render_grid(node, ctx),
        RenderKind::Wrap => render_wrap(node, ctx),
        RenderKind::Padding => render_padding(node, ctx),
        RenderKind::Spacer => render_spacer(),
        RenderKind::Scroll => render_scroll(node, ctx),
        RenderKind::Separator => render_separator(node, ctx),
        RenderKind::Text => render_text(node, ctx),
        RenderKind::Heading => render_heading(node, ctx),
        RenderKind::Status => render_status(node, ctx),
        RenderKind::Button => render_button(node, ctx),
        RenderKind::IconButton => render_icon_button(node, ctx),
        RenderKind::TextInput => render_text_input(node, ctx),
        RenderKind::Textarea => render_textarea(node, ctx),
        RenderKind::Checkbox => render_checkbox(node, ctx),
        RenderKind::Radio => render_radio(node, ctx),
        RenderKind::Switch => render_switch(node, ctx),
        RenderKind::Tag => render_tag(node, ctx),
        RenderKind::Avatar => render_avatar(node, ctx),
        RenderKind::Progress => render_progress(node, ctx),
        RenderKind::Spinner => render_spinner(node, ctx),
        RenderKind::Skeleton => render_skeleton(node, ctx),
        RenderKind::Card => render_card(node, ctx),
        RenderKind::Badge => render_badge(node, ctx),
        RenderKind::Icon => render_icon(node, ctx),
        RenderKind::Image => render_image(node, ctx),
        RenderKind::List => render_list(node, ctx),
        RenderKind::ListItem => render_list_item(node, ctx),
        RenderKind::Dialog => render_dialog_static(node, ctx),
        RenderKind::Drawer => render_drawer_static(node, ctx),
        RenderKind::BottomSheet => render_bottom_sheet_static(node, ctx),
        RenderKind::ConfirmDialog => render_confirm_dialog_static(node, ctx),
        RenderKind::CommandPalette => render_command_palette_static(node, ctx),
        RenderKind::Toast => render_toast_static(node, ctx),
        RenderKind::Tooltip => render_tooltip_static(node, ctx),
        RenderKind::PopupMenu => render_menu_static(node, ctx, false),
        RenderKind::ContextMenu => render_menu_static(node, ctx, true),
        RenderKind::Popover => render_popover_static(node, ctx, false),
        RenderKind::HoverCard => render_popover_static(node, ctx, true),
        RenderKind::TabList => render_tab_list_static(node, ctx),
        RenderKind::Tab => render_tab_static(node, ctx),
        RenderKind::TabPanel => render_tab_panel_static(node, ctx),
        RenderKind::Combobox => render_combobox_static(node, ctx),
        RenderKind::Form => render_form_static(node, ctx),
        RenderKind::FormField => render_form_field_static(node, ctx),
        RenderKind::Banner => super::extra::render_banner(node, ctx),
        RenderKind::Empty => super::extra::render_empty(node, ctx),
        RenderKind::RichText => super::extra::render_rich_text(node, ctx),
        RenderKind::CodeViewer => super::extra::render_code_viewer(node, ctx),
        RenderKind::Table => super::extra::render_table(node, ctx),
        RenderKind::ColumnHeader => super::extra::render_column_header(node, ctx),
        RenderKind::Cell => super::extra::render_cell(node, ctx),
        RenderKind::Slider => super::extra::render_slider(node, ctx),
        RenderKind::Search => render_text_input(node, ctx),
        RenderKind::MultiSelect => super::extra::render_multi_select(node, ctx),
        RenderKind::SegmentedButton => super::extra::render_segmented_button(node, ctx),
        RenderKind::DatePicker | RenderKind::Calendar => {
            super::extra::render_date_picker(node, ctx)
        }
        RenderKind::TimePicker => super::extra::render_time_picker(node, ctx),
        RenderKind::Pagination => super::extra::render_pagination(node, ctx),
        RenderKind::Scrollbar => super::more::render_scrollbar(node, ctx),
        RenderKind::Positioned => super::more::render_positioned(node, ctx),
        RenderKind::NumberInput => render_text_input(node, ctx),
        RenderKind::LoadingOverlay => super::more::render_loading_overlay(node, ctx),
        RenderKind::ExpansionTile => super::more::render_expansion_tile(node, ctx),
        RenderKind::Breadcrumb => super::more::render_breadcrumb(node, ctx),
        RenderKind::TreeView => super::more::tree_view_static(node, ctx),
        RenderKind::Stepper => super::more::render_stepper(node, ctx),
        RenderKind::Chip => super::more::render_chip(node, ctx),
        RenderKind::Upload => super::more::render_upload(node, ctx),
        RenderKind::ColorPicker => super::more::render_color_picker(node, ctx),
        RenderKind::Rating => super::more::render_rating(node, ctx),
        RenderKind::TagInput => super::more::render_tag_input(node, ctx),
        RenderKind::MaskedInput => super::more::render_masked_input(node, ctx),
        RenderKind::OtpInput => super::more::render_otp_input(node, ctx),
        RenderKind::Timeline => super::more::render_timeline(node, ctx),
        RenderKind::Carousel => super::more::render_carousel(node, ctx),
        RenderKind::Statistic => super::more::render_statistic(node, ctx),
        RenderKind::Chart => super::more::render_chart(node, ctx),
        RenderKind::Heatmap => super::more::render_heatmap(node, ctx),
        RenderKind::RefreshIndicator => super::more::render_refresh_indicator(node, ctx),
        RenderKind::AppBar => super::more::render_app_bar(node, ctx),
        RenderKind::NavigationBar => super::more::render_navigation_bar(node, ctx),
        RenderKind::NavigationRail => super::more::render_navigation_rail(node, ctx),
        RenderKind::NavigationDrawer => super::more::render_navigation_drawer(node, ctx),
        RenderKind::Scaffold => super::more::render_scaffold(node, ctx),
        RenderKind::Map => super::more::render_map(node, ctx),
        RenderKind::WebView => super::more::render_webview(node, ctx),
        RenderKind::Video => super::more::render_video(node, ctx),
        RenderKind::Canvas => super::more::render_canvas(node, ctx),
        RenderKind::Fallback => render_fallback(node, ctx),
    };
    wrap_explicit_style(node, ctx.theme, element)
}

pub(crate) fn render_children(node: &Node, ctx: &RenderContext<'_>) -> Vec<AnyElement> {
    node.children
        .iter()
        .map(|child| render_node(child, ctx))
        .collect()
}

// ---- Shared styling helpers -------------------------------------------------

pub(crate) fn styled_text<E: Styled>(
    element: E,
    theme: &ResolvedTheme,
    scale: TypeScale,
    color: Color,
) -> E {
    let spec = scale.spec();
    element
        .font(spec.font(&theme.fonts))
        .text_size(px(spec.size))
        .line_height(px(spec.line_height))
        .text_color(color.to_hsla())
}

fn with_focus<E: Styled>(element: E, node: &Node, theme: &ResolvedTheme) -> E {
    if node.state.focused {
        element
            .border_color(theme.colors.focus_ring.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui())
    } else {
        element
    }
}

pub(crate) fn preferred_action(node: &Node, preferred: &[Action]) -> Option<Action> {
    if !node.state.enabled {
        return None;
    }
    preferred
        .iter()
        .copied()
        .find(|action| node.actions.contains(action))
}

fn attach_click(
    element: Stateful<Div>,
    node: &Node,
    ctx: &RenderContext<'_>,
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
    element
        .cursor_pointer()
        .on_click(move |_, _, _| callback(event.clone()))
}

pub(crate) fn join_label_value(node: &Node) -> String {
    match node.value.as_deref().filter(|value| !value.is_empty()) {
        Some(value) if !node.label.is_empty() => format!("{} {}", node.label, value),
        Some(value) => value.to_string(),
        None => node.label.clone(),
    }
}

pub(crate) fn button_label(node: &Node) -> String {
    if !node.label.is_empty() {
        node.label.clone()
    } else {
        node.value
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Button".to_string())
    }
}

pub(crate) fn is_primary_heuristic(node: &Node) -> bool {
    let label = node.label.to_ascii_lowercase();
    node.id.ends_with("/primary")
        || node.id.ends_with("/new")
        || label.starts_with("save")
        || label.starts_with("create")
        || label.starts_with("new ")
}

pub(crate) fn initials(label: &str) -> String {
    let mut letters = Vec::new();
    for word in label.split_whitespace() {
        if let Some(ch) = word.chars().next() {
            letters.extend(ch.to_uppercase());
            if letters.len() >= 2 {
                break;
            }
        }
    }
    if letters.is_empty() {
        "?".to_string()
    } else {
        letters.into_iter().take(2).collect()
    }
}

pub(crate) fn hoverable(element: Stateful<Div>, enabled: bool, color: Color) -> Stateful<Div> {
    if enabled {
        element.hover(move |style| style.bg(color.to_gpui()))
    } else {
        element
    }
}

pub(crate) fn pressable(element: Stateful<Div>, enabled: bool, color: Color) -> Stateful<Div> {
    if enabled {
        element.active(move |style| style.bg(color.to_gpui()))
    } else {
        element
    }
}

// ---- Layout and page skeleton ----------------------------------------------

fn render_window(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_node_style_with_overrides(
        theme,
        node,
        layout::description_style_overrides(node).as_ref(),
    );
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
        .children(render_children(node, ctx));
    apply_style(element, &compiled).into_any_element()
}

fn render_screen(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_node_style_with_overrides(
        theme,
        node,
        layout::description_style_overrides(node).as_ref(),
    );
    let element = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .children(render_children(node, ctx));
    let element = apply_box_constraints(element, node);
    apply_style(element, &compiled).into_any_element()
}

fn render_toolbar(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    apply_box_constraints(
        div()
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
            .children(render_children(node, ctx)),
        node,
    )
    .into_any_element()
}

fn render_row(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_declared_style(theme, node);
    let element = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .children(render_children(node, ctx));
    let element = apply_box_constraints(element, node);
    apply_style(element, &compiled).into_any_element()
}

fn render_stack(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = resolve_declared_style(theme, node);
    let align = layout::stack_alignment(node);
    let mut element = div().flex().flex_col().gap(px(theme.spacing.sm));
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
    let element = apply_box_constraints(element.children(render_children(node, ctx)), node);
    apply_style(element, &compiled).into_any_element()
}

fn render_grid(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let compiled = resolve_declared_style(ctx.theme, node);
    let spec = layout::grid_spec(node);
    let element = div()
        .grid()
        .grid_cols(spec.cols)
        .gap(px(spec.gap as f32))
        .w_full()
        .children(render_children(node, ctx));
    let element = apply_box_constraints(element, node);
    apply_style(element, &compiled).into_any_element()
}

fn render_wrap(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let compiled = resolve_declared_style(ctx.theme, node);
    let spec = layout::wrap_spec(node);
    let mut element = div().flex().flex_row().flex_wrap().gap(px(spec.gap as f32));
    element = match spec.align {
        Align::Start => element.items_start(),
        Align::Center => element.items_center(),
        Align::End => element.items_end(),
        Align::Stretch => element.items_stretch(),
    };
    let element = apply_box_constraints(element.children(render_children(node, ctx)), node);
    apply_style(element, &compiled).into_any_element()
}

fn render_padding(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let compiled = resolve_declared_style(ctx.theme, node);
    let spec = layout::padding_spec(node);
    let element = div()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(spec.top))
        .pr(px(spec.right))
        .pb(px(spec.bottom))
        .pl(px(spec.left))
        .children(render_children(node, ctx));
    let element = apply_box_constraints(element, node);
    apply_style(element, &compiled).into_any_element()
}

fn render_spacer() -> AnyElement {
    div()
        .flex_1()
        .min_w(px(4.0))
        .min_h(px(4.0))
        .into_any_element()
}

fn render_scroll(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let spec = layout::scroll_spec(node);
    let compiled = resolve_declared_style(theme, node);
    let show_scrollbar = layout::scrollbar_visible(node);
    if spec.horizontal {
        let mut outer = div()
            .id(node.id.clone())
            .relative()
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
        let inner = div()
            .flex()
            .flex_row()
            .gap(gap)
            .children(render_children(node, ctx));
        let mut outer = outer.child(inner);
        if show_scrollbar {
            outer = outer.child(
                div()
                    .h(px(4.0))
                    .w(relative(0.35))
                    .rounded_full()
                    .bg(theme.colors.strong.to_gpui()),
            );
        }
        apply_style(outer, &compiled).into_any_element()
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
        let mut outer = outer.children(render_children(node, ctx));
        if show_scrollbar {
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
        apply_style(outer, &compiled).into_any_element()
    }
}

fn render_separator(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    // A separator is a true 1-physical-pixel hairline, snapped to the device grid.
    let thickness =
        layout::snap_device_pixel(layout::hairline_px(ctx.scale_factor), ctx.scale_factor)
            .max(layout::hairline_px(ctx.scale_factor));
    if node.compile_props().has_flag("vertical") {
        div()
            .w(px(thickness))
            .min_h(px(16.0))
            .flex_shrink_0()
            .bg(theme.colors.hairline.to_gpui())
            .into_any_element()
    } else {
        div()
            .h(px(thickness))
            .w_full()
            .flex_shrink_0()
            .bg(theme.colors.hairline.to_gpui())
            .into_any_element()
    }
}

// ---- Text and status --------------------------------------------------------

fn render_text(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let mut content = join_label_value(node);
    let limit = tokens
        .get("ellipsis")
        .or_else(|| tokens.get("max-chars"))
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .filter(|limit| *limit > 0);
    if let Some(limit) = limit {
        content = text::ellipsize(&content, limit);
    }
    let link =
        tokens.has_flag("link") || tokens.get("href").is_some() || tokens.get("url").is_some();
    let truncate = tokens.has_flag("truncate") || tokens.has_flag("ellipsis") || limit.is_some();
    let mut content_el = div().child(SharedString::from(content));
    if truncate {
        content_el = content_el.truncate();
    }
    if link {
        content_el = content_el.underline();
    }
    let explicit_fg = node
        .style
        .as_ref()
        .and_then(|style| style.foreground.as_ref())
        .is_some();
    let color = if link && !explicit_fg {
        theme.colors.accent_dot
    } else {
        foreground_color(&compiled, theme.colors.ink)
    };
    let element = styled_text(content_el, theme, TypeScale::Body, color);
    let element = apply_style(element, &compiled);
    let element = if link && !explicit_fg {
        element.text_color(theme.colors.accent_dot.to_hsla())
    } else {
        element
    };
    apply_box_constraints(element, node).into_any_element()
}

fn render_heading(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let content = join_label_value(node);
    let scale = if node.compile_props().has_flag("display") {
        TypeScale::Display
    } else {
        TypeScale::Heading
    };
    let element = styled_text(
        div().w_full().child(SharedString::from(content)),
        theme,
        scale,
        foreground_color(&compiled, theme.colors.ink),
    );
    apply_style(element, &compiled).into_any_element()
}

fn render_status(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let content = join_label_value(node);
    let fg = foreground_color(&compiled, theme.colors.ink_secondary);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs));
    if node.state.selected || node.compile_props().has_flag("live") {
        row = row.child(
            div()
                .size(px(6.0))
                .rounded_full()
                .bg(theme.colors.accent_dot.to_gpui()),
        );
    }
    row = row.child(styled_text(
        div().child(SharedString::from(content)),
        theme,
        TypeScale::Small,
        fg,
    ));
    apply_style(row, &compiled).into_any_element()
}

// ---- Actions ----------------------------------------------------------------

fn render_button(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let primary = tokens.has_flag("primary") || is_primary_heuristic(node);
    let small = tokens.has_flag("small");
    let enabled = node.state.enabled;
    let busy = node.state.busy;
    let selected = node.state.selected;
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
    let radius = uniform_radius(&compiled, theme.radii.md);
    let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(hover.background);
    let hover_border = state_border(&compiled, StyleState::Hover).unwrap_or(hover.border);
    let press_bg = state_background(&compiled, StyleState::Pressed).unwrap_or(press.background);
    let (fallback_pad_x, fallback_pad_y, scale) = if small {
        (theme.spacing.sm, 4.0, TypeScale::Small)
    } else {
        (theme.spacing.md, 7.0, TypeScale::Label)
    };
    let mut element = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(radius))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg)
        .px(px(fallback_pad_x))
        .py(px(fallback_pad_y));
    let content = if busy {
        format!("◌ {}", button_label(node))
    } else {
        button_label(node)
    };
    let label = styled_text(div().child(SharedString::from(content)), theme, scale, fg);
    element = element.child(apply_text_style(label, &compiled));
    if !node.children.is_empty() {
        element = element.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .children(render_children(node, ctx)),
        );
    }
    element = apply_style(element, &compiled);
    let mut stateful = element.id(node.id.clone());
    if enabled && !busy {
        stateful = stateful
            .hover(move |style| {
                style
                    .bg(hover_bg.to_gpui())
                    .border_color(hover_border.to_hsla())
            })
            .active(move |style| style.bg(press_bg.to_gpui()));
        stateful = attach_click(stateful, node, ctx, &[Action::Click]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if node.state.focused {
        let focus_color =
            state_border(&compiled, StyleState::Focused).unwrap_or(theme.colors.focus_ring);
        stateful = stateful
            .border_color(focus_color.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    stateful.into_any_element()
}

fn render_icon_button(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = resolve_icon_button_style(theme, node);
    let primary = tokens.has_flag("primary");
    let ghost = tokens.has_flag("ghost");
    let enabled = node.state.enabled;
    let busy = node.state.busy;
    let selected = node.state.selected;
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
            ResolvedDimension::Px(value) => Some(value),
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
    let fallback_graph = interaction_graph(
        theme,
        if primary || selected {
            InteractionKind::Primary
        } else if ghost {
            InteractionKind::Ghost
        } else {
            InteractionKind::Secondary
        },
    );
    let normal = fallback_graph.normal();
    let bg = background_fill_or(&compiled, normal.background);
    let fg = foreground_color(&compiled, normal.foreground);
    let border = border_color(&compiled, normal.border);
    let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.btn_hover);
    let mut element = div()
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
    let inline_children: Vec<&Node> = node
        .children
        .iter()
        .filter(|child| child.role != Role::Tooltip)
        .collect();
    if !inline_children.is_empty() {
        // Tooltip children are hover/focus affordances and are not rendered
        // inline by the T0 renderer.
        let nested: Vec<AnyElement> = inline_children
            .into_iter()
            .map(|child| render_node(child, ctx))
            .collect();
        element = element.child(div().flex().flex_row().items_center().children(nested));
    }
    let element = apply_style(element, &compiled);
    let mut stateful = element.id(node.id.clone());
    if enabled && !busy {
        stateful = hoverable(stateful, true, hover_bg);
        stateful = pressable(stateful, true, hover_bg);
        stateful = attach_click(stateful, node, ctx, &[Action::Click]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if node.state.focused {
        let focus_color =
            state_border(&compiled, StyleState::Focused).unwrap_or(theme.colors.focus_ring);
        stateful = stateful
            .border_color(focus_color.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    stateful.into_any_element()
}

// ---- Inputs -----------------------------------------------------------------

pub(crate) struct FieldOptions {
    pub(crate) hint: String,
    pub(crate) password: bool,
    pub(crate) clear: bool,
    pub(crate) mono: bool,
    pub(crate) counter: bool,
    pub(crate) max_length: Option<u32>,
    pub(crate) prefix: Option<String>,
    pub(crate) suffix: Option<String>,
}

pub(crate) fn field_options(node: &Node) -> FieldOptions {
    let props = node.compile_props();
    let typed = props.text_input_props();
    let mut hint = typed.hint;
    let mut max_length = typed.max_length;
    let mut mono = typed.mono;
    match node.role {
        Role::MaskedInput => {
            hint = super::more::masked_mask(node);
            if max_length.is_none() {
                max_length = Some(super::more::masked_capacity(&hint));
            }
            mono = true;
        }
        Role::OtpInput => {
            if max_length.is_none() {
                max_length = Some(super::more::otp_length(node) as u32);
            }
            mono = true;
        }
        Role::NumberInput => {
            mono = mono || props.has_flag("mono");
        }
        _ => {}
    }
    FieldOptions {
        hint,
        password: typed.password,
        clear: typed.clear,
        mono,
        counter: typed.counter,
        max_length,
        prefix: typed.prefix,
        suffix: typed.suffix,
    }
}

pub(crate) fn field_header(
    node: &Node,
    theme: &ResolvedTheme,
    options: &FieldOptions,
) -> Option<Div> {
    let mut has_label = !node.label.is_empty();
    if node.state.required {
        has_label = true;
    }
    if !has_label && options.hint.is_empty() && !options.counter {
        return None;
    }
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs));
    if has_label {
        let label = if node.state.required {
            format!("{} *", node.label)
        } else {
            node.label.clone()
        };
        row = row.child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    if !options.hint.is_empty() {
        row = row.child(styled_text(
            div().child(SharedString::from(options.hint.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if options.counter {
        let count = node
            .value
            .as_deref()
            .map(|value| value.chars().count())
            .unwrap_or(0);
        let counter = match options.max_length {
            Some(max) => format!("{count}/{max}"),
            None => count.to_string(),
        };
        row = row.child(styled_text(
            div().child(SharedString::from(counter)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    Some(row)
}

pub(crate) fn field_error(theme: &ResolvedTheme, node: &Node) -> Option<Div> {
    node.state.invalid.as_ref().map(|message| {
        styled_text(
            div().child(SharedString::from(format!("⚠ {message}"))),
            theme,
            TypeScale::Caption,
            theme.colors.ink,
        )
    })
}

pub(crate) fn render_text_input(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let options = field_options(node);
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.is_some();
    let focused = node.state.focused;
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if let Some(header) = field_header(node, theme, &options) {
        column = column.child(header);
    }
    let display_value = if options.password {
        "•".repeat(value.chars().count())
    } else {
        value.clone()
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
    let content_color = if show_placeholder {
        theme.colors.ink_muted
    } else {
        fg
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
            content_color,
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
        input = input.child(styled_text(
            div().child(icons::glyph("x")),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if !node.children.is_empty() {
        input = input.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
    }
    let input = apply_style(input, &compiled);
    let mut stateful = input.id(node.id.clone());
    if enabled {
        let hover_border =
            state_border(&compiled, StyleState::Hover).unwrap_or(theme.colors.strong);
        stateful = stateful.hover(move |style| style.border_color(hover_border.to_hsla()));
        if node.actions.contains(&Action::Focus) {
            stateful = attach_click(stateful, node, ctx, &[Action::Focus]);
        }
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if invalid || focused {
        let active_border = if invalid {
            state_border(&compiled, StyleState::Invalid).unwrap_or(border)
        } else {
            state_border(&compiled, StyleState::Focused).unwrap_or(border)
        };
        stateful = stateful
            .border_color(active_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    column = column.child(stateful);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    column.into_any_element()
}

fn render_textarea(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let options = field_options(node);
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.is_some();
    let focused = node.state.focused;
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if let Some(header) = field_header(node, theme, &options) {
        column = column.child(header);
    }
    let border = border_color(&compiled, theme.colors.hairline);
    let bg = background_fill_or(&compiled, theme.colors.canvas);
    let fg = foreground_color(&compiled, theme.colors.ink);
    let show_placeholder = value.is_empty();
    let content = if show_placeholder {
        options.hint.clone()
    } else {
        value
    };
    let content_color = if show_placeholder {
        theme.colors.ink_muted
    } else {
        fg
    };
    let scale = if options.mono {
        TypeScale::Mono
    } else {
        TypeScale::Body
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
        .child(apply_text_style(
            styled_text(
                div()
                    .w_full()
                    .whitespace_normal()
                    .child(SharedString::from(content)),
                theme,
                scale,
                content_color,
            ),
            &compiled,
        ));
    if let Some(prefix) = &options.prefix {
        input = input.child(styled_text(
            div().child(SharedString::from(prefix.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if let Some(suffix) = &options.suffix {
        input = input.child(styled_text(
            div().child(SharedString::from(suffix.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if !node.children.is_empty() {
        input = input.child(div().flex().flex_col().children(render_children(node, ctx)));
    }
    let input = apply_style(input, &compiled).min_h(px(96.0));
    let mut stateful = input.id(node.id.clone());
    if enabled {
        let hover_border =
            state_border(&compiled, StyleState::Hover).unwrap_or(theme.colors.strong);
        stateful = stateful.hover(move |style| style.border_color(hover_border.to_hsla()));
        if node.actions.contains(&Action::Focus) {
            stateful = attach_click(stateful, node, ctx, &[Action::Focus]);
        }
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    if invalid || focused {
        let active_border = if invalid {
            state_border(&compiled, StyleState::Invalid).unwrap_or(border)
        } else {
            state_border(&compiled, StyleState::Focused).unwrap_or(border)
        };
        stateful = stateful
            .border_color(active_border.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
    }
    column = column.child(stateful);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    column.into_any_element()
}

fn render_checkbox(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let checked = node.state.checked.unwrap_or(false);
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
        .font(theme.fonts.body.font(700))
        .text_size(px(11.0))
        .line_height(px(14.0))
        .text_color(check_color.to_hsla())
        .child(if checked { "✓" } else { "" });
    let control = apply_style(control, &checked_style);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(control);
    let mut labels = div().flex().flex_col().gap(px(2.0));
    let label_color = theme.colors.ink;
    if !node.label.is_empty() {
        labels = labels.child(apply_label_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Body,
                label_color,
            ),
            &compiled,
        ));
    }
    if let Some(description) = node
        .description
        .as_deref()
        .filter(|description| !description.trim().is_empty())
    {
        labels = labels.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    row = row.child(labels);
    if !node.children.is_empty() {
        row = row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
    }
    let row = match compiled.opacity {
        Some(opacity) => row.opacity(opacity.clamp(0.0, 1.0)),
        None => row,
    };
    let mut stateful = row.id(node.id.clone());
    if enabled {
        stateful = hoverable(stateful, true, theme.colors.hover);
        stateful = attach_click(stateful, node, ctx, &[Action::Click]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus(stateful, node, theme);
    stateful.into_any_element()
}

fn render_radio(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let checked = node.state.checked.unwrap_or(false);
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
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(circle);
    let label_color = theme.colors.ink;
    if !node.label.is_empty() {
        row = row.child(apply_label_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Body,
                label_color,
            ),
            &compiled,
        ));
    }
    if let Some(description) = node
        .description
        .as_deref()
        .filter(|description| !description.trim().is_empty())
    {
        row = row.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if !node.children.is_empty() {
        row = row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
    }
    let row = match compiled.opacity {
        Some(opacity) => row.opacity(opacity.clamp(0.0, 1.0)),
        None => row,
    };
    let mut stateful = row.id(node.id.clone());
    if enabled {
        stateful = hoverable(stateful, true, theme.colors.hover);
        stateful = attach_click(stateful, node, ctx, &[Action::Click]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus(stateful, node, theme);
    stateful.into_any_element()
}

fn render_switch(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let checked = node.state.checked.unwrap_or(false);
    let checked_style = resolve_with_selected(theme, node, checked);
    let track_color = background_fill_or(
        &checked_style,
        if checked {
            theme.colors.btn_bg
        } else {
            theme.colors.strong
        },
    );
    let knob_color = state_foreground(&checked_style, StyleState::Selected).unwrap_or(if checked {
        theme.colors.btn_ink
    } else {
        theme.colors.canvas
    });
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
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .child(track);
    let label_color = theme.colors.ink;
    if !node.label.is_empty() {
        row = row.child(apply_label_text_style(
            styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Body,
                label_color,
            ),
            &compiled,
        ));
    }
    if let Some(description) = node
        .description
        .as_deref()
        .filter(|description| !description.trim().is_empty())
    {
        row = row.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    if !node.children.is_empty() {
        row = row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
    }
    let row = match compiled.opacity {
        Some(opacity) => row.opacity(opacity.clamp(0.0, 1.0)),
        None => row,
    };
    let mut stateful = row.id(node.id.clone());
    if enabled {
        stateful = hoverable(stateful, true, theme.colors.hover);
        stateful = attach_click(stateful, node, ctx, &[Action::Click]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus(stateful, node, theme);
    stateful.into_any_element()
}

// ---- Display components -----------------------------------------------------

fn render_tag(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let selected = node.state.selected;
    let fallback_bg = if selected {
        theme.colors.btn_bg
    } else {
        theme.colors.subtle
    };
    let fallback_fg = if selected {
        theme.colors.btn_ink
    } else {
        theme.colors.ink_secondary
    };
    let fallback_border = if selected {
        theme.colors.btn_bg
    } else {
        theme.colors.hairline
    };
    let bg = background_fill_or(&compiled, fallback_bg);
    let fg = foreground_color(&compiled, fallback_fg);
    let border = border_color(&compiled, fallback_border);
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
        element = element.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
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
        stateful = attach_click(stateful, node, ctx, &[Action::Click, Action::Select]);
    } else if compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus(stateful, node, theme);
    stateful.into_any_element()
}

fn render_avatar(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let (avatar_size, scale) = if tokens.has_flag("sm") {
        (24.0, TypeScale::Caption)
    } else if tokens.has_flag("lg") {
        (40.0, TypeScale::Title)
    } else {
        (32.0, TypeScale::Label)
    };
    let status = tokens
        .flags()
        .iter()
        .map(String::as_str)
        .find(|flag| matches!(*flag, "online" | "away" | "offline"));
    let initials = initials(&node.label);
    let mut frame = div()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(styled_text(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(avatar_size))
                .rounded_full()
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .bg(theme.colors.subtle.to_gpui())
                .child(SharedString::from(initials)),
            theme,
            scale,
            theme.colors.ink,
        ));
    if let Some(status) = status {
        let color = match status {
            "online" => theme.colors.accent_dot,
            "away" => theme.colors.ink_muted,
            _ => theme.colors.strong,
        };
        frame = frame.child(
            div()
                .absolute()
                .right(px(0.0))
                .bottom(px(0.0))
                .size(px(9.0))
                .rounded_full()
                .border_2()
                .border_color(theme.colors.canvas.to_hsla())
                .bg(color.to_gpui()),
        );
    }
    let _ = ctx;
    frame.into_any_element()
}

fn render_progress(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let parsed = node
        .value
        .as_deref()
        .and_then(|raw| raw.trim().trim_end_matches('%').trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 100.0));
    let fill_fraction = parsed.map(|value| value / 100.0).unwrap_or(0.35);
    let fill_color = if parsed.is_some() {
        theme.colors.btn_bg
    } else {
        theme.colors.ink_muted
    };
    if node.compile_props().has_flag("circular") {
        let size = 52.0;
        let mut ring = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded_full()
            .border_4()
            .border_color(theme.colors.spinner_track.to_hsla());
        if parsed.is_some() {
            let svg = super::extra::progress_ring_svg(fill_fraction);
            ring = ring.child(
                gpui::svg()
                    .data(svg.as_bytes())
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size(px(size))
                    .text_color(theme.colors.accent_dot.to_hsla()),
            );
        }
        let label = match parsed {
            Some(percent) => format!("{percent:.0}%"),
            None => "…".to_string(),
        };
        ring = ring.child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_secondary,
        ));
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.sm));
        if !node.label.is_empty() {
            row = row.child(styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Small,
                theme.colors.ink_secondary,
            ));
        }
        return row.child(ring).into_any_element();
    }
    let bar = div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .bg(theme.colors.spinner_track.to_gpui())
        .child(
            div()
                .h_full()
                .w(relative(fill_fraction))
                .rounded_full()
                .bg(fill_color.to_gpui()),
        );
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if !node.label.is_empty() || parsed.is_some() {
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .w_full();
        if !node.label.is_empty() {
            header = header.child(styled_text(
                div().child(SharedString::from(node.label.clone())),
                theme,
                TypeScale::Caption,
                theme.colors.ink_secondary,
            ));
        }
        if let Some(percent) = parsed {
            header = header.child(styled_text(
                div().child(SharedString::from(format!("{percent:.0}%"))),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ));
        }
        column = column.child(header);
    }
    column = column.child(bar);
    let _ = ctx;
    column.into_any_element()
}

fn render_spinner(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let size = if tokens.has_flag("sm") {
        12.0
    } else if tokens.has_flag("lg") {
        22.0
    } else {
        16.0
    };
    let _ = ctx;
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size + 6.0))
        .font(theme.fonts.body.font(500))
        .text_size(px(size))
        .line_height(px(size + 2.0))
        .text_color(theme.colors.ink_secondary.to_hsla())
        .child("◌")
        .into_any_element()
}

fn render_skeleton(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let (width, height, radius) = if tokens.has_flag("circle") {
        (32.0, 32.0, 999.0)
    } else if tokens.has_flag("title") {
        (180.0, 16.0, theme.radii.sm)
    } else if tokens.has_flag("pill") {
        (120.0, 18.0, 999.0)
    } else if tokens.has_flag("block") {
        (240.0, 96.0, theme.radii.md)
    } else {
        (200.0, 12.0, theme.radii.sm)
    };
    let mut element = div()
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .bg(theme.colors.hover.to_gpui());
    if let Some(width) = node
        .value
        .as_deref()
        .and_then(|raw| raw.trim().strip_suffix('%'))
        .and_then(|raw| raw.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
    {
        element = element.w(relative((width.clamp(1.0, 100.0)) / 100.0));
    }
    let _ = ctx;
    element.into_any_element()
}

fn render_card(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let wide = tokens.has_flag("wide");
    let border = border_color(
        &compiled,
        if node.state.selected {
            theme.colors.accent_dot
        } else {
            theme.colors.hairline
        },
    );
    let mut card = div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .gap(px(theme.spacing.sm))
        .rounded(px(uniform_radius(&compiled, theme.radii.lg)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .p(px(theme.spacing.lg))
        .shadow(theme.shadows.whisper.to_gpui());
    if wide {
        card = card.w_full();
    }
    card = apply_style(card, &compiled);
    if node.state.selected && compiled.state(StyleState::Selected).is_none() {
        card = card
            .border_color(theme.colors.accent_dot.to_hsla())
            .shadow(theme.shadows.focus_halo.to_gpui());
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
    card = card.child(
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .children(render_children(node, ctx)),
    );
    card.into_any_element()
}

fn render_badge(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let accent = tokens.has_flag("accent");
    let muted = tokens.has_flag("muted");
    let dot_flag = tokens.has_flag("dot");
    let fallback_bg = if accent {
        theme.colors.accent_soft
    } else {
        theme.colors.subtle
    };
    let fallback_fg = if accent {
        theme.colors.accent_dot
    } else if muted {
        theme.colors.ink_muted
    } else {
        theme.colors.ink_secondary
    };
    let bg = background_fill_or(&compiled, fallback_bg);
    let fg = foreground_color(&compiled, fallback_fg);
    let border = border_color(
        &compiled,
        if accent {
            theme.colors.accent_dot.with_alpha(0.25)
        } else {
            theme.colors.hairline
        },
    );
    let value_text = node.value.clone().filter(|value| !value.is_empty());
    let text = value_text.or_else(|| {
        if node.children.is_empty() {
            Some(if node.label.is_empty() {
                String::new()
            } else {
                node.label.clone()
            })
        } else {
            None
        }
    });
    let text = text.filter(|text| !text.is_empty());
    let show_dot = dot_flag || (text.is_none() && !node.children.is_empty());
    let mut element = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .rounded(px(uniform_radius(&compiled, 999.0)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg)
        .px(px(theme.spacing.sm))
        .py(px(2.0));
    if show_dot {
        let dot_color = if accent {
            theme.colors.accent_dot
        } else {
            theme.colors.ink_muted
        };
        element = element.child(div().size(px(6.0)).rounded_full().bg(dot_color.to_gpui()));
    }
    if let Some(text) = text {
        element = element.child(apply_text_style(
            styled_text(
                div().child(SharedString::from(text)),
                theme,
                TypeScale::Caption,
                fg,
            ),
            &compiled,
        ));
    }
    if !node.children.is_empty() {
        element = element.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .children(render_children(node, ctx)),
        );
    }
    apply_style(element, &compiled).into_any_element()
}

fn render_icon(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let size = if tokens.has_flag("sm") {
        14.0
    } else if tokens.has_flag("lg") {
        20.0
    } else {
        16.0
    };
    let color = if tokens.has_flag("accent") {
        theme.colors.accent_dot
    } else if tokens.has_flag("muted") {
        theme.colors.ink_muted
    } else {
        theme.colors.ink_secondary
    };
    let name = node
        .value
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| (!node.label.is_empty()).then_some(node.label.as_str()))
        .unwrap_or("info");
    let _ = ctx;
    div()
        .flex_shrink_0()
        .text_color(color.to_hsla())
        .child(icons::icon_element(name, size, color.to_hsla()))
        .into_any_element()
}

fn render_image(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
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
    let _ = ctx;
    // T0 does not fetch remote/local image bytes; render a deterministic
    // placeholder frame that keeps the alt text visible and never loads a URL.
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
}

fn render_list(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let compiled = resolve_declared_style(ctx.theme, node);
    let tokens = node.compile_props();
    let max_height = tokens
        .u32("max-h")
        .map(|value| value.clamp(32, 4096) as f32);
    let flex_fills = compiled.height.is_some()
        || compiled.flex_1 == Some(true)
        || compiled.grow.is_some_and(|grow| grow > 0.0);
    let mut list = div()
        .id(node.id.clone())
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(0.0));
    if let Some(max_height) = max_height {
        if compiled.max_height.is_none() && !flex_fills {
            list = list.max_h(px(max_height));
        }
    }
    if max_height.is_some()
        || flex_fills
        || compiled.max_height.is_some()
        || matches!(compiled.overflow, Some(Overflow::Scroll | Overflow::Auto))
    {
        list = list.overflow_y_scroll();
    }
    let list = apply_style(list.children(render_children(node, ctx)), &compiled);
    list.into_any_element()
}

fn render_list_item(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    let enabled = node.state.enabled;
    let selected = node.state.selected;
    let fallback_bg = if selected {
        theme.colors.accent_soft
    } else {
        Color::TRANSPARENT
    };
    let bg = background_fill_or(&compiled, fallback_bg);
    let fg = foreground_color(&compiled, theme.colors.ink);
    let border = border_color(&compiled, theme.colors.hairline);
    let mut item = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .px(px(theme.spacing.md))
        .py(px(theme.spacing.sm))
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(bg);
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
        item = item.children(render_children(node, ctx));
    }
    let clickable = enabled
        && (node.actions.contains(&Action::Click) || node.actions.contains(&Action::Select));
    let mut stateful = apply_style(item, &compiled).id(node.id.clone());
    if clickable {
        let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover);
        stateful = hoverable(stateful, true, hover_bg);
        stateful = attach_click(stateful, node, ctx, &[Action::Click, Action::Select]);
    }
    if !enabled && compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus(stateful, node, theme);
    stateful.into_any_element()
}

// ---- Overlays, forms and navigation (static preview path) --------------------

fn overlay_panel<E: ParentElement + Styled>(node: &Node, theme: &ResolvedTheme, element: E) -> E {
    let compiled = theme.resolve_style(node);
    let radius = uniform_radius(&compiled, theme.radii.lg);
    let border = border_color(&compiled, theme.colors.hairline);
    let element = element
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .rounded(px(radius))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border.to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .p(px(theme.spacing.lg))
        .shadow(theme.shadows.dialog.to_gpui());
    apply_style(element, &compiled)
}

fn overlay_title(node: &Node, theme: &ResolvedTheme, fallback: &str) -> Div {
    let label = if node.label.trim().is_empty() {
        fallback.to_string()
    } else {
        node.label.clone()
    };
    styled_text(
        div().child(SharedString::from(label)),
        theme,
        TypeScale::Title,
        theme.colors.ink,
    )
}

fn render_overlay_shell(node: &Node, ctx: &RenderContext<'_>, max_width: f32) -> AnyElement {
    let theme = ctx.theme;
    let panel = overlay_panel(
        node,
        theme,
        div()
            .w(px(max_width))
            .max_w(relative(0.92))
            .child(overlay_title(node, theme, "Dialog")),
    )
    .child(
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .children(render_children(node, ctx)),
    );
    div()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radii.lg))
        .bg(theme.colors.scrim.to_gpui())
        .child(panel)
        .into_any_element()
}

fn render_dialog_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    render_overlay_shell(node, ctx, 520.0)
}

fn render_drawer_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let panel = overlay_panel(
        node,
        theme,
        div()
            .w(px(360.0))
            .h_full()
            .child(overlay_title(node, theme, "Drawer")),
    )
    .child(
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .children(render_children(node, ctx)),
    );
    let left = crate::overlay::drawer_side(node) == crate::overlay::OverlaySide::Left;
    let mut shell = div()
        .flex()
        .flex_row()
        .items_stretch()
        .w_full()
        .min_h(px(320.0))
        .rounded(px(theme.radii.lg))
        .bg(theme.colors.scrim.to_gpui());
    if left {
        shell = shell.justify_start();
    } else {
        shell = shell.justify_end();
    }
    shell.child(panel).into_any_element()
}

fn render_bottom_sheet_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let panel = overlay_panel(
        node,
        theme,
        div()
            .w_full()
            .rounded(px(theme.radii.lg))
            .child(overlay_title(node, theme, "Sheet")),
    );
    let mut panel = panel.child(
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .children(render_children(node, ctx)),
    );
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        ));
    }
    div()
        .flex()
        .flex_col()
        .justify_end()
        .w_full()
        .min_h(px(240.0))
        .rounded(px(theme.radii.lg))
        .bg(theme.colors.scrim.to_gpui())
        .child(panel)
        .into_any_element()
}

fn render_confirm_dialog_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut panel = overlay_panel(
        node,
        theme,
        div()
            .w(px(420.0))
            .max_w(relative(0.92))
            .child(overlay_title(node, theme, "Confirm")),
    );
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Body,
            theme.colors.ink_secondary,
        ));
    }
    panel = panel.child(
        div()
            .flex()
            .flex_row()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .children(render_children(node, ctx)),
    );
    div()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radii.lg))
        .bg(theme.colors.scrim.to_gpui())
        .child(panel)
        .into_any_element()
}

fn render_command_palette_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let label = if node.label.trim().is_empty() {
        "Command palette".to_string()
    } else {
        node.label.clone()
    };
    let placeholder = {
        let props = node.compile_props();
        let text = props.free_text();
        if text.is_empty() {
            "Type a command…".to_string()
        } else {
            text.to_string()
        }
    };
    let panel = overlay_panel(
        node,
        theme,
        div()
            .w(px(560.0))
            .max_w(relative(0.94))
            .gap(px(theme.spacing.sm))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .rounded(px(theme.radii.md))
                    .border_1()
                    .border_color(theme.colors.hairline.to_hsla())
                    .px(px(theme.spacing.md))
                    .py(px(theme.spacing.sm))
                    .child(icons::icon_element(
                        "search",
                        16.0,
                        theme.colors.ink_muted.to_hsla(),
                    ))
                    .child(styled_text(
                        div().child(SharedString::from(placeholder)),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink_muted,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(styled_text(
                        div().child(SharedString::from(label)),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    ))
                    .children(render_children(node, ctx)),
            ),
    );
    div()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radii.lg))
        .bg(theme.colors.scrim.to_gpui())
        .child(panel)
        .into_any_element()
}

fn render_toast_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut card = div()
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
            div().flex_1().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Small,
            theme.colors.ink,
        ));
    if !node.children.is_empty() {
        card = card.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .children(render_children(node, ctx)),
        );
    }
    let compiled = theme.resolve_style(node);
    let mut stateful = apply_style(card, &compiled).id(node.id.clone());
    if !node.state.enabled && compiled.opacity.is_none() {
        stateful = stateful.opacity(0.55);
    } else {
        stateful = attach_click(stateful, node, ctx, &[Action::Click]);
    }
    stateful.into_any_element()
}

fn tooltip_bubble(node: &Node, theme: &ResolvedTheme) -> AnyElement {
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

fn render_tooltip_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    tooltip_bubble(node, ctx.theme)
}

fn render_menu_static(node: &Node, ctx: &RenderContext<'_>, context: bool) -> AnyElement {
    if node.state.expanded == Some(false) {
        return div().into_any_element();
    }
    let theme = ctx.theme;
    let mut menu = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w(px(180.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(4.0))
        .shadow(theme.shadows.float.to_gpui());
    if context {
        menu = menu.shadow(theme.shadows.dialog.to_gpui());
    }
    if !node.children.is_empty() {
        menu = menu.children(render_children(node, ctx));
    }
    let compiled = theme.resolve_style(node);
    apply_style(menu, &compiled).into_any_element()
}

fn render_popover_static(node: &Node, ctx: &RenderContext<'_>, hover: bool) -> AnyElement {
    let theme = ctx.theme;
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .max_w(px(320.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.md))
        .shadow(if hover {
            theme.shadows.tooltip.to_gpui()
        } else {
            theme.shadows.float.to_gpui()
        });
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
        panel = panel.children(render_children(node, ctx));
    }
    let compiled = theme.resolve_style(node);
    apply_style(panel, &compiled).into_any_element()
}

fn tab_strip_item(node: &Node, ctx: &RenderContext<'_>, active: bool, roving: bool) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let selected = node.state.selected;
    let enabled = node.state.enabled;
    let fg = if !enabled {
        theme.colors.ink_muted
    } else if selected || active {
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
        .id(node.id.clone())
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
    let mut tab = apply_style(tab, &compiled);
    if enabled {
        let hover_bg = state_background(&compiled, StyleState::Hover).unwrap_or(theme.colors.hover);
        tab = tab.hover(move |style| style.bg(hover_bg.to_gpui()));
        if !roving {
            tab = attach_click(tab, node, ctx, &[Action::Select, Action::Click]);
        }
    } else if compiled.opacity.is_none() {
        tab = tab.opacity(0.55);
    }
    let tab = if selected && compiled.shadow.is_none() {
        tab.shadow(theme.shadows.whisper.to_gpui())
    } else {
        tab
    };
    tab.into_any_element()
}

fn render_tab_list_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let active = node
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
    let mut strip = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .border_b_1()
        .border_color(theme.colors.hairline.to_hsla())
        .w_full();
    for (index, child) in node.children.iter().enumerate() {
        if child.role == Role::Tab {
            strip = strip.child(tab_strip_item(
                child,
                ctx,
                Some(index) == active,
                Some(index) == active,
            ));
        } else {
            strip = strip.child(render_node(child, ctx));
        }
    }
    let compiled = theme.resolve_style(node);
    apply_style(strip, &compiled).into_any_element()
}

fn render_tab_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    tab_strip_item(node, ctx, node.state.selected, false)
}

fn render_tab_panel_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    if !node.state.selected {
        return div().into_any_element();
    }
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .pt(px(theme.spacing.sm))
        .children(render_children(node, ctx));
    apply_style(panel, &compiled).into_any_element()
}

fn render_combobox_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let options = field_options(node);
    let enabled = node.state.enabled;
    let invalid = node.state.invalid.is_some();
    let value = node.value.clone().unwrap_or_default();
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
        .border_color(if invalid {
            theme.colors.ink.to_hsla()
        } else {
            theme.colors.hairline.to_hsla()
        })
        .bg(theme.colors.canvas.to_gpui())
        .child(styled_text(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .child(SharedString::from(value)),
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
        let strong = theme.colors.strong;
        stateful = stateful.hover(move |style| style.border_color(strong.to_hsla()));
        stateful = attach_click(
            stateful,
            node,
            ctx,
            &[Action::SetValue, Action::Select, Action::Click],
        );
    } else {
        stateful = stateful.opacity(0.55);
    }
    column = column.child(stateful);
    if !compact && !node.children.is_empty() {
        column = column.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(render_children(node, ctx)),
        );
    }
    if !compact {
        if let Some(error) = field_error(theme, node) {
            column = column.child(error);
        }
    }
    column.into_any_element()
}

fn render_form_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut form = div().flex().flex_col().gap(px(theme.spacing.md)).w_full();
    if !node.label.trim().is_empty() {
        form = form.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    form.children(render_children(node, ctx)).into_any_element()
}

fn render_form_field_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut field = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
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
    field = field.children(render_children(node, ctx));
    if let Some(error) = field_error(theme, node) {
        field = field.child(error);
    }
    field.into_any_element()
}

fn render_fallback(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut element = div()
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
    if !node.children.is_empty() {
        element = element.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .children(render_children(node, ctx)),
        );
    }
    element.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_pick_up_to_two_word_starts() {
        assert_eq!(initials("Ada Lovelace"), "AL");
        assert_eq!(initials("trel"), "T");
        assert_eq!(initials("  Grace   Brewster   Hopper "), "GB");
        assert_eq!(initials(""), "?");
        assert_eq!(initials("项目 计划"), "项计");
    }

    #[test]
    fn primary_button_heuristic_matches_html_preview() {
        let save = Node::new("x", Role::Button, "Save changes");
        assert!(is_primary_heuristic(&save));
        let create = Node::new("x", Role::Button, "Create task");
        assert!(is_primary_heuristic(&create));
        let cancel = Node::new("x", Role::Button, "Cancel");
        assert!(!is_primary_heuristic(&cancel));
        let by_id = Node::new("screens/demo/primary", Role::Button, "Go");
        assert!(is_primary_heuristic(&by_id));
    }

    #[test]
    fn button_label_falls_back_to_value_then_default() {
        let labelled = Node::new("x", Role::Button, "Save");
        assert_eq!(button_label(&labelled), "Save");
        let value_only = Node::new("x", Role::Button, "").value("Run");
        assert_eq!(button_label(&value_only), "Run");
        let empty = Node::new("x", Role::Button, "");
        assert_eq!(button_label(&empty), "Button");
    }

    #[test]
    fn preferred_action_requires_enabled_and_declared() {
        let mut node = Node::new("x", Role::Button, "Save").action(Action::Click);
        assert_eq!(
            preferred_action(&node, &[Action::Click]),
            Some(Action::Click)
        );
        node.state.enabled = false;
        assert_eq!(preferred_action(&node, &[Action::Click]), None);
        let node = Node::new("x", Role::Button, "Save");
        assert_eq!(
            preferred_action(&node, &[Action::Click, Action::Focus]),
            None
        );
        let mut node = Node::new("x", Role::Tag, "Tag").action(Action::Select);
        assert_eq!(
            preferred_action(&node, &[Action::Click, Action::Select]),
            Some(Action::Select)
        );
        node.state.enabled = false;
        assert_eq!(preferred_action(&node, &[Action::Select]), None);
    }

    #[test]
    fn join_label_value_handles_missing_parts() {
        let both = Node::new("x", Role::Text, "Hello").value("World");
        assert_eq!(join_label_value(&both), "Hello World");
        let label_only = Node::new("x", Role::Text, "Hello");
        assert_eq!(join_label_value(&label_only), "Hello");
        let value_only = Node::new("x", Role::Text, "").value("World");
        assert_eq!(join_label_value(&value_only), "World");
    }
}
