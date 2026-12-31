//! Bridge from theme-resolved [`CompiledStyle`] values to GPUI element styles.
//!
//! Renderers resolve each node through [`trel_theme::StyleResolver`] once and
//! then feed the resulting [`CompiledStyle`] into these helpers. Components
//! never parse token strings or hard-code shadcn geometry of their own for
//! styled surfaces; role defaults, variants, sizes and explicit `NodeStyle`
//! layers all arrive pre-resolved.

use gpui::{div, prelude::*, px, relative, AnyElement, FontWeight, Styled};
use trel_core::{
    AlignSelf, BorderStyle, Cursor, Justify, LineHeight, Node, Role, StyleState, Truncate,
};
use trel_theme::{
    CompiledBackground, CompiledBorder, CompiledFontSize, CompiledGradientStop, CompiledRadius,
    CompiledStyle, CompiledTextStyle, ResolvedColor, ResolvedDimension,
};

use crate::text::FontStack;
use crate::theme::{Color, ResolvedTheme, Shadow};

/// Converts a theme-resolved RGBA color into the GPUI renderer color type.
pub(crate) fn gpui_color(color: ResolvedColor) -> Color {
    Color::new(
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0,
        color.a,
    )
}

fn average_gradient_color(stops: &[CompiledGradientStop]) -> Option<Color> {
    if stops.is_empty() {
        return None;
    }
    let count = stops.len() as f32;
    let mut r = 0.0;
    let mut g = 0.0;
    let mut b = 0.0;
    let mut a = 0.0;
    for stop in stops {
        let color = gpui_color(stop.color);
        r += color.r;
        g += color.g;
        b += color.b;
        a += color.a;
    }
    Some(Color::new(r / count, g / count, b / count, a / count))
}

/// Solid background color for a compiled style (gradients are approximated by
/// the average of their stops, matching the renderer's flat-fill backend).
pub(crate) fn background_color(style: &CompiledStyle) -> Option<Color> {
    match style.background.as_ref()? {
        CompiledBackground::Color(color) => Some(gpui_color(*color)),
        CompiledBackground::LinearGradient { stops, .. } => average_gradient_color(stops),
    }
}

pub(crate) fn foreground_color(style: &CompiledStyle, fallback: Color) -> Color {
    style.foreground.map(gpui_color).unwrap_or(fallback)
}

pub(crate) fn border_color(style: &CompiledStyle, fallback: Color) -> Color {
    style
        .border
        .and_then(|border| border.color)
        .map(gpui_color)
        .unwrap_or(fallback)
}

pub(crate) fn border_width(style: &CompiledStyle, fallback: f32) -> f32 {
    style
        .border
        .and_then(|border| border.width)
        .unwrap_or(fallback)
}

/// Uniform fallback radius for a compiled style (top-left corner wins for
/// asymmetric radii; callers that care use [`apply_style`]).
pub(crate) fn uniform_radius(style: &CompiledStyle, fallback: f32) -> f32 {
    let Some(radius) = style.radius.as_ref() else {
        return fallback;
    };
    radius
        .top_left
        .or(radius.top_right)
        .or(radius.bottom_right)
        .or(radius.bottom_left)
        .unwrap_or(fallback)
}

/// Background color for one declared state overlay.
pub(crate) fn state_background(style: &CompiledStyle, state: StyleState) -> Option<Color> {
    style.state(state).and_then(background_color)
}

/// Border color for one declared state overlay.
pub(crate) fn state_border(style: &CompiledStyle, state: StyleState) -> Option<Color> {
    style
        .state(state)
        .and_then(|overlay| overlay.border)
        .and_then(|border| border.color)
        .map(gpui_color)
}

/// Foreground color for one declared state overlay.
pub(crate) fn state_foreground(style: &CompiledStyle, state: StyleState) -> Option<Color> {
    style
        .state(state)
        .and_then(|overlay| overlay.foreground)
        .map(gpui_color)
}

fn apply_border<E: Styled>(mut element: E, border: &CompiledBorder) -> E {
    if let Some(width) = border.width {
        let width = px(width.max(0.0));
        let sides = border.sides;
        match sides {
            None => {
                element = element.border(width);
            }
            Some(sides) => {
                if sides.top {
                    element = element.border_t(width);
                }
                if sides.right {
                    element = element.border_r(width);
                }
                if sides.bottom {
                    element = element.border_b(width);
                }
                if sides.left {
                    element = element.border_l(width);
                }
            }
        }
    }
    if let Some(color) = border.color {
        element = element.border_color(gpui_color(color).to_hsla());
    }
    if border.style == Some(BorderStyle::Dashed) {
        element = element.border_dashed();
    }
    element
}

fn apply_radius<E: Styled>(element: E, radius: &CompiledRadius) -> E {
    let mut element = element;
    let corners = [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ];
    if corners.iter().all(|corner| *corner == corners[0]) {
        if let Some(value) = corners[0] {
            element = element.rounded(px(value.max(0.0)));
        }
        return element;
    }
    if let Some(value) = radius.top_left {
        element = element.rounded_tl(px(value.max(0.0)));
    }
    if let Some(value) = radius.top_right {
        element = element.rounded_tr(px(value.max(0.0)));
    }
    if let Some(value) = radius.bottom_right {
        element = element.rounded_br(px(value.max(0.0)));
    }
    if let Some(value) = radius.bottom_left {
        element = element.rounded_bl(px(value.max(0.0)));
    }
    element
}

fn apply_padding<E: Styled>(mut element: E, edges: &trel_core::Edges<ResolvedDimension>) -> E {
    if let Some(ResolvedDimension::Px(value)) = edges.top {
        element = element.pt(px(value.max(0.0)));
    }
    if let Some(ResolvedDimension::Px(value)) = edges.right {
        element = element.pr(px(value.max(0.0)));
    }
    if let Some(ResolvedDimension::Px(value)) = edges.bottom {
        element = element.pb(px(value.max(0.0)));
    }
    if let Some(ResolvedDimension::Px(value)) = edges.left {
        element = element.pl(px(value.max(0.0)));
    }
    element
}

fn apply_margin<E: Styled>(mut element: E, edges: &trel_core::Edges<ResolvedDimension>) -> E {
    if let Some(ResolvedDimension::Px(value)) = edges.top {
        element = element.mt(px(value));
    }
    if let Some(ResolvedDimension::Px(value)) = edges.right {
        element = element.mr(px(value));
    }
    if let Some(ResolvedDimension::Px(value)) = edges.bottom {
        element = element.mb(px(value));
    }
    if let Some(ResolvedDimension::Px(value)) = edges.left {
        element = element.ml(px(value));
    }
    element
}

fn apply_text<E: Styled>(mut element: E, text: &CompiledTextStyle, fallback_font_size: f32) -> E {
    if let Some(family) = text.font_family.as_deref() {
        let weight = text.font_weight.unwrap_or(400);
        element = element.font(FontStack::parse(family).font(weight));
    } else if let Some(weight) = text.font_weight {
        element = element.font_weight(FontWeight(f32::from(weight)));
    }
    let font_size = match text.font_size {
        Some(CompiledFontSize::Px(size)) => {
            let size = size.max(0.0);
            element = element.text_size(px(size));
            Some(size)
        }
        None => Some(fallback_font_size),
    };
    if let Some(line_height) = text.line_height.as_ref() {
        match line_height {
            LineHeight::Px(value) => {
                element = element.line_height(px((*value).max(0.0)));
            }
            LineHeight::Multiple(multiple) => {
                if let Some(size) = font_size {
                    element = element.line_height(px((size * multiple.max(0.0)).max(0.0)));
                }
            }
        }
    }
    if text.italic == Some(true) {
        element = element.italic();
    }
    if text.underline == Some(true) {
        element = element.underline();
    }
    if text.truncate == Some(Truncate::Ellipsis) {
        element = element.truncate();
    }
    if let Some(color) = text.color {
        element = element.text_color(gpui_color(color).to_hsla());
    }
    element
}

/// Applies every compiled visual/layout property (background, foreground,
/// border, radius, shadow, spacing, dimensions, flex/grid alignment, opacity,
/// cursor and text styles) to a GPUI element. Properties absent from
/// `compiled` leave the element's existing values untouched.
pub(crate) fn apply_style<E: Styled>(mut element: E, compiled: &CompiledStyle) -> E {
    if let Some(color) = background_color(compiled) {
        element = element.bg(color.to_gpui());
    }
    if let Some(color) = compiled.foreground {
        element = element.text_color(gpui_color(color).to_hsla());
    }
    if let Some(border) = compiled.border.as_ref() {
        element = apply_border(element, border);
    }
    if let Some(radius) = compiled.radius.as_ref() {
        element = apply_radius(element, radius);
    }
    if let Some(shadow) = compiled.shadow.as_ref() {
        if shadow.css.trim().eq_ignore_ascii_case("none") {
            element = element.shadow_none();
        } else if let Some(shadow) = Shadow::parse(&shadow.css) {
            element = element.shadow(shadow.to_gpui());
        }
    }
    if let Some(padding) = compiled.padding.as_ref() {
        element = apply_padding(element, padding);
    }
    if let Some(margin) = compiled.margin.as_ref() {
        element = apply_margin(element, margin);
    }
    if let Some(dimension) = compiled.width {
        element = match dimension {
            ResolvedDimension::Px(value) => element.w(px(value)),
            ResolvedDimension::Percent(fraction) => element.w(relative(fraction)),
        };
    }
    if let Some(dimension) = compiled.height {
        element = match dimension {
            ResolvedDimension::Px(value) => element.h(px(value)),
            ResolvedDimension::Percent(fraction) => element.h(relative(fraction)),
        };
    }
    if let Some(dimension) = compiled.min_width {
        element = match dimension {
            ResolvedDimension::Px(value) => element.min_w(px(value)),
            ResolvedDimension::Percent(fraction) => element.min_w(relative(fraction)),
        };
    }
    if let Some(dimension) = compiled.max_width {
        element = match dimension {
            ResolvedDimension::Px(value) => element.max_w(px(value)),
            ResolvedDimension::Percent(fraction) => element.max_w(relative(fraction)),
        };
    }
    if let Some(dimension) = compiled.min_height {
        element = match dimension {
            ResolvedDimension::Px(value) => element.min_h(px(value)),
            ResolvedDimension::Percent(fraction) => element.min_h(relative(fraction)),
        };
    }
    if let Some(dimension) = compiled.max_height {
        element = match dimension {
            ResolvedDimension::Px(value) => element.max_h(px(value)),
            ResolvedDimension::Percent(fraction) => element.max_h(relative(fraction)),
        };
    }
    if let Some(gap) = compiled.gap {
        match gap {
            ResolvedDimension::Px(value) => element = element.gap(px(value.max(0.0))),
            ResolvedDimension::Percent(fraction) => element = element.gap(relative(fraction)),
        }
    }
    if let Some(grow) = compiled.grow {
        element = element.flex_grow(grow.max(0.0));
    }
    if compiled.flex_1 == Some(true) {
        element = element.flex_1();
    }
    if let Some(shrink) = compiled.shrink {
        element = element.flex_shrink(shrink.max(0.0));
    }
    if let Some(align_self) = compiled.align_self {
        element = match align_self {
            AlignSelf::Auto => element,
            AlignSelf::Start => element.self_start(),
            AlignSelf::Center => element.self_center(),
            AlignSelf::End => element.self_end(),
            AlignSelf::Stretch => element.self_stretch(),
        };
    }
    if let Some(justify) = compiled.justify {
        element = match justify {
            Justify::Start => element.justify_start(),
            Justify::Center => element.justify_center(),
            Justify::End => element.justify_end(),
            Justify::SpaceBetween => element.justify_between(),
            Justify::SpaceAround => element.justify_around(),
            Justify::SpaceEvenly => element.justify_evenly(),
        };
    }
    if let Some(align) = compiled.align {
        element = match align {
            trel_core::Align::Start => element.items_start(),
            trel_core::Align::Center => element.items_center(),
            trel_core::Align::End => element.items_end(),
            trel_core::Align::Stretch => element.items_stretch(),
            trel_core::Align::Baseline => element.items_baseline(),
        };
    }
    if let Some(opacity) = compiled.opacity {
        element = element.opacity(opacity.clamp(0.0, 1.0));
    }
    if let Some(cursor) = compiled.cursor {
        element = match cursor {
            Cursor::Default => element.cursor_default(),
            Cursor::Pointer => element.cursor_pointer(),
            Cursor::Text => element.cursor_text(),
            Cursor::Grab | Cursor::Grabbing => element.cursor_move(),
            Cursor::NotAllowed => element.cursor_not_allowed(),
            Cursor::Wait | Cursor::Help => element.cursor_default(),
            Cursor::Move => element.cursor_move(),
            Cursor::Crosshair => element.cursor_crosshair(),
        };
    }
    if let Some(text) = compiled.text.as_ref() {
        element = apply_text(element, text, 14.0);
    }
    element
}

/// Applies only the text/foreground portion of a compiled style (useful for
/// labels and inline text whose container already owns box styling).
pub(crate) fn apply_text_style<E: Styled>(mut element: E, compiled: &CompiledStyle) -> E {
    if let Some(color) = compiled.foreground {
        element = element.text_color(gpui_color(color).to_hsla());
    }
    if let Some(text) = compiled.text.as_ref() {
        element = apply_text(element, text, 14.0);
    }
    element
}

/// Returns the text styling portion of a control style without its control
/// foreground (check glyph / switch knob color), for labels sitting beside
/// boolean controls.
pub(crate) fn label_text_style(compiled: &CompiledStyle) -> CompiledStyle {
    let mut label = compiled.clone();
    label.foreground = None;
    if let Some(text) = label.text.as_mut() {
        text.color = None;
    }
    label
}

/// Applies text metrics/font styling from a control style to a label without
/// inheriting the control's check/knob foreground color.
pub(crate) fn apply_label_text_style<E: Styled>(element: E, compiled: &CompiledStyle) -> E {
    apply_text_style(element, &label_text_style(compiled))
}

/// Resolves an IconButton's style, defaulting to the square `icon` size when
/// the node does not declare an explicit size.
pub(crate) fn resolve_icon_button_style(theme: &ResolvedTheme, node: &Node) -> CompiledStyle {
    let size = node.size.as_deref().or(Some("icon"));
    theme.style_resolver().resolve(
        node.role,
        node.variant.as_deref(),
        size,
        &node.state,
        node.style.as_ref(),
    )
}

/// Resolves a node style with the `Selected` semantic state forced on/off
/// (used for checked checkbox/radio/switch controls).
pub(crate) fn resolve_with_selected(
    theme: &ResolvedTheme,
    node: &Node,
    selected: bool,
) -> CompiledStyle {
    let mut clone = node.clone();
    clone.state.selected = selected;
    theme.resolve_style(&clone)
}

/// Wraps a node element with its explicit `NodeStyle` (and active explicit
/// state overlays) for roles whose dedicated renderer does not yet consume
/// compiled styles directly. Role defaults/variants/sizes are consumed by the
/// key control renderers; this fallback guarantees `NodeStyle` always has a
/// visible GPUI effect on every role.
pub(crate) fn wrap_explicit_style(
    node: &Node,
    theme: &ResolvedTheme,
    element: AnyElement,
) -> AnyElement {
    if role_consumes_compiled_style(node.role)
        || (node.style.is_none() && node.variant.is_none() && node.size.is_none())
    {
        return element;
    }
    let Some(overlay) = declared_style_overlay(node) else {
        return element;
    };
    let resolver = theme.style_resolver();
    let compiled = resolver.resolve(Role::Stack, None, None, &node.state, Some(&overlay));
    apply_style(div(), &compiled)
        .child(element)
        .into_any_element()
}

/// Resolves only the node's declared layers (variant/size/explicit style) on top of
/// an empty base role so fallback wrappers never inherit unrelated Row geometry.
fn declared_style_overlay(node: &Node) -> Option<trel_core::NodeStyle> {
    let mut overlay = trel_core::NodeStyle::new();
    if let Some(variant) = node.variant.as_deref() {
        overlay.merge_from(&trel_theme::variant_style(node.role, variant));
    }
    if let Some(size) = node.size.as_deref() {
        overlay.merge_from(&trel_theme::size_style(node.role, size));
    }
    if let Some(style) = node.style.as_ref() {
        overlay.merge_from(style);
    }
    (overlay != trel_core::NodeStyle::new()).then_some(overlay)
}

/// Resolves a node's declared layers (variant, size, explicit `NodeStyle` and
/// its active states) against an empty base role. Layout roles use this so
/// table/list-oriented `Role::Row` defaults never leak into generic layout
/// rows and component role defaults are not double-applied.
pub(crate) fn resolve_declared_style(theme: &ResolvedTheme, node: &Node) -> CompiledStyle {
    let Some(overlay) = declared_style_overlay(node) else {
        return CompiledStyle::default();
    };
    theme
        .style_resolver()
        .resolve(Role::Stack, None, None, &node.state, Some(&overlay))
}

/// Resolves a node's complete style (role default < optional base overlay such
/// as description layout props < variant/size < explicit `NodeStyle` < active
/// states). Used by shell roles that keep their role defaults while letting
/// description spacing and explicit `NodeStyle` override them.
pub(crate) fn resolve_node_style_with_overrides(
    theme: &ResolvedTheme,
    node: &Node,
    base_overlay: Option<&trel_core::NodeStyle>,
) -> CompiledStyle {
    let mut overlay = base_overlay.cloned().unwrap_or_default();
    if let Some(variant) = node.variant.as_deref() {
        overlay.merge_from(&trel_theme::variant_style(node.role, variant));
    }
    if let Some(size) = node.size.as_deref() {
        overlay.merge_from(&trel_theme::size_style(node.role, size));
    }
    if let Some(style) = node.style.as_ref() {
        overlay.merge_from(style);
    }
    let resolver = theme.style_resolver();
    if overlay.is_empty() {
        resolver.resolve(node.role, None, None, &node.state, None)
    } else {
        resolver.resolve(node.role, None, None, &node.state, Some(&overlay))
    }
}

/// Roles whose static/stateful renderers resolve and apply the full
/// [`CompiledStyle`] themselves.
pub(crate) fn role_consumes_compiled_style(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::IconButton
            | Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::Window
            | Role::Screen
            | Role::Scaffold
            | Role::Row
            | Role::Stack
            | Role::Grid
            | Role::Wrap
            | Role::Padding
            | Role::Card
            | Role::Badge
            | Role::Tag
            | Role::Checkbox
            | Role::Radio
            | Role::Switch
            | Role::ListItem
            | Role::Text
            | Role::Heading
            | Role::Status
            | Role::Tab
            | Role::TabList
            | Role::TabPanel
            | Role::Table
            | Role::ColumnHeader
            | Role::Cell
            | Role::Dialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::ConfirmDialog
            | Role::Popover
            | Role::HoverCard
            | Role::PopupMenu
            | Role::ContextMenu
            | Role::CommandPalette
            | Role::Toast
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{Border, Dimension, Edges, NodeStyle, Radius, StyleState};
    use trel_theme::CompiledBackground;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 0.002, "expected {b}, got {a}");
    }

    #[test]
    fn resolved_theme_resolves_shadcn_role_variant_size_and_explicit_style() {
        let theme = ResolvedTheme::light();

        let default_button = Node::new("b", Role::Button, "Save");
        let compiled = theme.resolve_style(&default_button);
        let bg = background_color(&compiled).expect("button background");
        approx(bg.r, 0x18 as f32 / 255.0);
        approx(bg.g, 0x18 as f32 / 255.0);
        approx(bg.b, 0x1b as f32 / 255.0);
        let fg = foreground_color(&compiled, Color::TRANSPARENT);
        approx(fg.r, 0xfa as f32 / 255.0);
        approx(uniform_radius(&compiled, 0.0), 8.0);
        approx(border_width(&compiled, 0.0), 1.0);
        let padding = compiled.padding.expect("button padding");
        assert_eq!(padding.left, Some(ResolvedDimension::Px(16.0)));
        assert_eq!(padding.top, Some(ResolvedDimension::Px(8.0)));
        assert_eq!(compiled.height, Some(ResolvedDimension::Px(36.0)));

        let destructive = Node::new("b", Role::Button, "Delete").variant("destructive");
        let compiled = theme.resolve_style(&destructive);
        let bg = background_color(&compiled).expect("destructive background");
        approx(bg.r, 0xef as f32 / 255.0);
        approx(bg.g, 0x44 as f32 / 255.0);
        approx(bg.b, 0x44 as f32 / 255.0);

        let large = Node::new("b", Role::Button, "Large").size("lg");
        assert_eq!(
            theme.resolve_style(&large).height,
            Some(ResolvedDimension::Px(40.0))
        );
        let icon = Node::new("i", Role::IconButton, "Add");
        let icon_style = resolve_icon_button_style(&theme, &icon);
        assert_eq!(icon_style.width, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(icon_style.height, Some(ResolvedDimension::Px(36.0)));
        let icon_padding = icon_style.padding.expect("icon padding");
        assert_eq!(icon_padding.left, Some(ResolvedDimension::Px(0.0)));
    }

    #[test]
    fn explicit_node_style_overrides_shadcn_defaults_including_states() {
        let theme = ResolvedTheme::light();
        let node = Node::new("b", Role::Button, "Custom").style(
            NodeStyle::new()
                .background(trel_core::ColorRef::hex("#112233"))
                .foreground(trel_core::ColorRef::hex("#F0F0F0"))
                .border(Border::all(2.0, trel_core::ColorRef::hex("#445566")))
                .radius(Radius::Uniform(12.0))
                .padding(Edges::all(Dimension::px(20.0)))
                .with_width(Dimension::px(220.0))
                .with_height(Dimension::px(50.0))
                .gap(Dimension::px(10.0))
                .state(
                    StyleState::Hover,
                    NodeStyle::new().background(trel_core::ColorRef::hex("#778899")),
                ),
        );
        let compiled = theme.resolve_style(&node);
        let bg = background_color(&compiled).expect("explicit background");
        approx(bg.r, 0x11 as f32 / 255.0);
        approx(bg.g, 0x22 as f32 / 255.0);
        approx(bg.b, 0x33 as f32 / 255.0);
        let fg = foreground_color(&compiled, Color::TRANSPARENT);
        approx(fg.r, 0xf0 as f32 / 255.0);
        let border = border_color(&compiled, Color::TRANSPARENT);
        approx(border.r, 0x44 as f32 / 255.0);
        approx(border_width(&compiled, 0.0), 2.0);
        approx(uniform_radius(&compiled, 0.0), 12.0);
        let padding = compiled.padding.as_ref().expect("explicit padding");
        assert_eq!(padding.left, Some(ResolvedDimension::Px(20.0)));
        assert_eq!(padding.top, Some(ResolvedDimension::Px(20.0)));
        assert_eq!(compiled.width, Some(ResolvedDimension::Px(220.0)));
        assert_eq!(compiled.height, Some(ResolvedDimension::Px(50.0)));
        assert_eq!(compiled.gap, Some(ResolvedDimension::Px(10.0)));
        let hover = state_background(&compiled, StyleState::Hover).expect("hover overlay");
        approx(hover.r, 0x77 as f32 / 255.0);
        approx(hover.g, 0x88 as f32 / 255.0);
        approx(hover.b, 0x99 as f32 / 255.0);
        assert!(matches!(
            compiled.background,
            Some(CompiledBackground::Color(_))
        ));
    }

    #[test]
    fn explicit_style_helper_matches_compiled_radius_and_color_conversion() {
        let color = gpui_color(ResolvedColor::new(0x10, 0x20, 0x30, 0.5));
        approx(color.r, 0x10 as f32 / 255.0);
        approx(color.g, 0x20 as f32 / 255.0);
        approx(color.b, 0x30 as f32 / 255.0);
        approx(color.a, 0.5);
        assert!(role_consumes_compiled_style(Role::Button));
        assert!(role_consumes_compiled_style(Role::Window));
        assert!(role_consumes_compiled_style(Role::Screen));
        assert!(role_consumes_compiled_style(Role::Scaffold));
        assert!(role_consumes_compiled_style(Role::Row));
        assert!(role_consumes_compiled_style(Role::Stack));
        assert!(role_consumes_compiled_style(Role::Grid));
        assert!(role_consumes_compiled_style(Role::Wrap));
        assert!(role_consumes_compiled_style(Role::Padding));
    }
    #[test]
    fn declared_overlay_uses_only_declared_layers_without_row_defaults() {
        let form = Node::new("f", Role::Form, "Form").style(
            trel_core::NodeStyle::new().background(trel_core::ColorRef::token("surface.raised")),
        );
        let overlay = declared_style_overlay(&form).expect("explicit style overlay");
        assert!(overlay.background.is_some());
        assert!(overlay.border.is_none(), "must not inherit Row border");
        assert!(overlay.padding.is_none(), "must not inherit Row padding");
        assert!(overlay.text.is_none(), "must not inherit Row text style");

        let banner = Node::new("a", Role::Banner, "Alert").variant("destructive");
        let overlay = declared_style_overlay(&banner).expect("variant overlay");
        assert!(overlay.background.is_some());
        assert!(declared_style_overlay(&Node::new("x", Role::Banner, "Alert")).is_none());
    }
    #[test]
    fn declared_layout_style_skips_row_defaults_and_screen_has_default_spacing() {
        let theme = ResolvedTheme::light();
        let plain_row = resolve_declared_style(&theme, &Node::new("r", Role::Row, "Row"));
        assert!(
            plain_row.is_empty(),
            "layout Row must not inherit table-row border/padding/text defaults"
        );
        let styled_row = Node::new("r", Role::Row, "Row").style(
            NodeStyle::new()
                .gap(Dimension::px(20.0))
                .background(trel_core::ColorRef::hex("#112233")),
        );
        let compiled = resolve_declared_style(&theme, &styled_row);
        assert_eq!(compiled.gap, Some(ResolvedDimension::Px(20.0)));
        assert!(compiled.border.is_none());
        assert!(background_color(&compiled).is_some());

        let screen = resolve_node_style_with_overrides(
            &theme,
            &Node::new("s", Role::Screen, "Screen"),
            None,
        );
        let padding = screen.padding.expect("default screen padding");
        assert_eq!(padding.top, Some(ResolvedDimension::Px(24.0)));
        assert_eq!(padding.left, Some(ResolvedDimension::Px(24.0)));
        assert_eq!(screen.gap, Some(ResolvedDimension::Px(16.0)));
    }

    #[test]
    fn label_text_style_strips_control_foreground_color() {
        let theme = ResolvedTheme::light();
        let checkbox = Node::new("agree", Role::Checkbox, "I agree");
        let compiled = theme.resolve_style(&checkbox);
        assert!(compiled.foreground.is_some());
        let label = label_text_style(&compiled);
        assert!(label.foreground.is_none());
        assert!(label.text.as_ref().and_then(|text| text.color).is_none());
    }
}
