//! Bridge from theme-resolved [`CompiledStyle`] values to GPUI element styles.
//!
//! Renderers resolve each node through [`trel_theme::StyleResolver`] once and
//! then feed the resulting [`CompiledStyle`] into these helpers. Components
//! never parse token strings or hard-code shadcn geometry of their own for
//! styled surfaces; role defaults, variants, sizes and explicit `NodeStyle`
//! layers all arrive pre-resolved.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, relative, solid_background,
    AnyElement, Background, DefiniteLength, FontWeight, LinearColorStop, Styled,
};
use trel_core::{
    AlignSelf, BorderStyle, Cursor, Justify, LineHeight, Node, Overflow, Role, StyleState,
    Truncate, Wrap,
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

/// Flat background color for a compiled style (gradients are approximated by
/// the average of their stops for components that need a single fallback color).
pub(crate) fn background_color(style: &CompiledStyle) -> Option<Color> {
    match style.background.as_ref()? {
        CompiledBackground::Color(color) => Some(gpui_color(*color)),
        CompiledBackground::LinearGradient { stops, .. } => average_gradient_color(stops),
    }
}

/// Converts Trel/Core gradient angle semantics (`0` = left-to-right, `90` =
/// top-to-bottom) into GPUI's CSS-style angle convention (`0` = toward top,
/// increasing clockwise), normalized to `[0, 360)`.
pub(crate) fn gradient_angle(angle: f32) -> f32 {
    let angle = if angle.is_finite() { angle } else { 0.0 };
    (angle + 90.0).rem_euclid(360.0)
}

/// Builds GPUI's two-stop linear gradient from compiled stops.
///
/// GPUI's `Background` only stores two color stops, so the first and last
/// declared stops are used with positions clamped to `0..=1` (compiled
/// positions are in percentage points).
pub(crate) fn gradient_stops(
    stops: &[CompiledGradientStop],
) -> Option<(LinearColorStop, LinearColorStop)> {
    let first = stops.first()?;
    let last = stops.last()?;
    let stop = |stop: &CompiledGradientStop| {
        linear_color_stop(
            gpui_color(stop.color).to_hsla(),
            (stop.position / 100.0).clamp(0.0, 1.0),
        )
    };
    Some((stop(first), stop(last)))
}

fn gradient_background(angle: f32, stops: &[CompiledGradientStop]) -> Option<Background> {
    let (from, to) = gradient_stops(stops)?;
    Some(linear_gradient(gradient_angle(angle), from, to))
}

/// GPUI background paint for a compiled style: a solid fill for solid colors
/// and a real two-stop linear gradient for gradient backgrounds.
///
/// # Multi-stop gradient limitation
///
/// Trel's compiled linear gradients preserve every declared stop, but GPUI's
/// `Background` value stores exactly two color stops (`[LinearColorStop; 2]`).
/// This renderer therefore paints a gradient from the **first** and **last**
/// declared stops (positions clamped to `0..=1`); intermediate stops are not
/// composited and are intentionally dropped for the native GPUI paint. The
/// compiled stops remain available to other renderers (for example the HTML
/// preview), and [`background_color`] averages all stops only when a single
/// fallback color is needed for state-overlay logic. Callers that require a
/// true multi-stop native gradient would need stacked gradient layers; that is
/// deliberately out of scope here rather than silently approximated as a
/// different multi-stop paint.
pub(crate) fn background_fill(style: &CompiledStyle) -> Option<Background> {
    match style.background.as_ref()? {
        CompiledBackground::Color(color) => Some(solid_background(gpui_color(*color).to_hsla())),
        CompiledBackground::LinearGradient { angle, stops } => gradient_background(*angle, stops),
    }
}

/// Paints a compiled style's real background fill (solid or linear gradient),
/// falling back to a flat theme/component color when the style declares no
/// background. Component-specific surfaces use this instead of collapsing a
/// gradient through [`background_color`].
pub(crate) fn background_fill_or(style: &CompiledStyle, fallback: Color) -> Background {
    background_fill(style).unwrap_or_else(|| solid_background(fallback.to_hsla()))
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

/// Converts a theme-resolved length into a GPUI definite length.
///
/// `ResolvedDimension::Percent` stores percentage points (`50.0` means 50%),
/// while GPUI's `relative` takes a fraction (`0.5` means 50%).
pub(crate) fn definite_length(dim: ResolvedDimension) -> DefiniteLength {
    match dim {
        ResolvedDimension::Px(value) => px(value).into(),
        ResolvedDimension::Percent(value) => relative(value / 100.0),
    }
}

fn apply_padding<E: Styled>(mut element: E, edges: &trel_core::Edges<ResolvedDimension>) -> E {
    if let Some(dim) = edges.top {
        element = element.pt(definite_length(non_negative(dim)));
    }
    if let Some(dim) = edges.right {
        element = element.pr(definite_length(non_negative(dim)));
    }
    if let Some(dim) = edges.bottom {
        element = element.pb(definite_length(non_negative(dim)));
    }
    if let Some(dim) = edges.left {
        element = element.pl(definite_length(non_negative(dim)));
    }
    element
}

fn non_negative(dim: ResolvedDimension) -> ResolvedDimension {
    match dim {
        ResolvedDimension::Px(value) => ResolvedDimension::Px(value.max(0.0)),
        ResolvedDimension::Percent(value) => ResolvedDimension::Percent(value.max(0.0)),
    }
}

fn apply_margin<E: Styled>(mut element: E, edges: &trel_core::Edges<ResolvedDimension>) -> E {
    if let Some(dim) = edges.top {
        element = element.mt(definite_length(dim));
    }
    if let Some(dim) = edges.right {
        element = element.mr(definite_length(dim));
    }
    if let Some(dim) = edges.bottom {
        element = element.mb(definite_length(dim));
    }
    if let Some(dim) = edges.left {
        element = element.ml(definite_length(dim));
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
    // Explicit font sizes drive the element; when absent the caller-provided
    // fallback (14px in `apply_style`/`apply_text_style`) is used for
    // resolving `LineHeight::Multiple` without forcing an inherited text size.
    let font_size = match text.font_size {
        Some(CompiledFontSize::Px(size)) => {
            let size = size.max(0.0);
            element = element.text_size(px(size));
            size
        }
        None => fallback_font_size.max(0.0),
    };
    if let Some(line_height) = text.line_height.as_ref() {
        match line_height {
            LineHeight::Px(value) => {
                element = element.line_height(px((*value).max(0.0)));
            }
            LineHeight::Multiple(multiple) => {
                element = element.line_height(px((font_size * multiple.max(0.0)).max(0.0)));
            }
        }
    }
    if text.italic == Some(true) {
        element = element.italic();
    }
    if text.underline == Some(true) {
        element = element.underline();
    }
    if let Some(truncate) = text.truncate {
        element = match truncate {
            Truncate::Ellipsis => element.truncate(),
            Truncate::Clamp(lines) => element.line_clamp(lines.max(1) as usize),
        };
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
///
/// Note: GPUI 0.3 has no per-element `z-index` style hook (stacking follows the
/// element tree / overlay layers). `CompiledStyle::z_index` is resolved and
/// emitted by the HTML renderer; native hosts should place overlays after
/// content in the semantic tree when explicit stacking is required.
pub(crate) fn apply_style<E: Styled>(mut element: E, compiled: &CompiledStyle) -> E {
    if let Some(background) = background_fill(compiled) {
        element = element.bg(background);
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
            ResolvedDimension::Percent(value) => element.w(relative(value / 100.0)),
        };
    }
    if let Some(dimension) = compiled.height {
        element = match dimension {
            ResolvedDimension::Px(value) => element.h(px(value)),
            ResolvedDimension::Percent(value) => element.h(relative(value / 100.0)),
        };
    }
    if let Some(dimension) = compiled.min_width {
        element = match dimension {
            ResolvedDimension::Px(value) => element.min_w(px(value)),
            ResolvedDimension::Percent(value) => element.min_w(relative(value / 100.0)),
        };
    }
    if let Some(dimension) = compiled.max_width {
        element = match dimension {
            ResolvedDimension::Px(value) => element.max_w(px(value)),
            ResolvedDimension::Percent(value) => element.max_w(relative(value / 100.0)),
        };
    }
    if let Some(dimension) = compiled.min_height {
        element = match dimension {
            ResolvedDimension::Px(value) => element.min_h(px(value)),
            ResolvedDimension::Percent(value) => element.min_h(relative(value / 100.0)),
        };
    }
    if let Some(dimension) = compiled.max_height {
        element = match dimension {
            ResolvedDimension::Px(value) => element.max_h(px(value)),
            ResolvedDimension::Percent(value) => element.max_h(relative(value / 100.0)),
        };
    }
    if let Some(gap) = compiled.gap {
        match gap {
            ResolvedDimension::Px(value) => element = element.gap(px(value.max(0.0))),
            ResolvedDimension::Percent(value) => {
                element = element.gap(relative((value / 100.0).max(0.0)))
            }
        }
    }
    if let Some(grow) = compiled.grow {
        element = element.flex_grow(grow.max(0.0));
    }
    if compiled.flex_1 == Some(true) {
        element = element.flex_1();
        // A flex-1 child in a Row/Stack must be able to shrink below its
        // content's intrinsic size. Explicit `min_width`/`min_height` still win.
        if compiled.min_width.is_none() {
            element = element.min_w(px(0.0));
        }
        if compiled.min_height.is_none() {
            element = element.min_h(px(0.0));
        }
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
    if let Some(wrap) = compiled.wrap {
        element = match wrap {
            Wrap::NoWrap => element.flex_nowrap(),
            Wrap::Wrap => element.flex_wrap(),
            Wrap::WrapReverse => element.flex_wrap_reverse(),
        };
    }
    if let Some(overflow) = compiled.overflow {
        match overflow {
            Overflow::Visible => {}
            Overflow::Hidden | Overflow::Clip => element = element.overflow_hidden(),
            // Scroll containers (`Scroll` role) opt into scrolling on their
            // dedicated element; generic styles must not clobber that.
            Overflow::Scroll | Overflow::Auto => {}
        }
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
            | Role::Scroll
            | Role::Positioned
            | Role::List
            | Role::Combobox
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
            | Role::ExpansionTile
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{Border, BorderSides, Dimension, Edges, NodeStyle, Radius, StyleState};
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
        assert!(role_consumes_compiled_style(Role::Scroll));
        assert!(role_consumes_compiled_style(Role::Positioned));
        assert!(role_consumes_compiled_style(Role::List));
        assert!(role_consumes_compiled_style(Role::Combobox));
        assert!(role_consumes_compiled_style(Role::ExpansionTile));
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

    fn red() -> ResolvedColor {
        ResolvedColor::new(0xff, 0x00, 0x00, 1.0)
    }

    fn green() -> ResolvedColor {
        ResolvedColor::new(0x00, 0xff, 0x00, 1.0)
    }

    fn blue() -> ResolvedColor {
        ResolvedColor::new(0x00, 0x00, 0xff, 1.0)
    }

    fn gradient_style(angle: f32, stops: Vec<CompiledGradientStop>) -> CompiledStyle {
        CompiledStyle {
            background: Some(CompiledBackground::LinearGradient { angle, stops }),
            ..Default::default()
        }
    }

    fn empty_text() -> CompiledTextStyle {
        CompiledTextStyle {
            font_family: None,
            font_size: None,
            font_weight: None,
            line_height: None,
            letter_spacing: None,
            italic: None,
            text_transform: None,
            text_align: None,
            truncate: None,
            underline: None,
            color: None,
        }
    }

    fn apply_text_refinement(compiled: &CompiledStyle) -> gpui::StyleRefinement {
        apply_style(gpui::StyleRefinement::default(), compiled)
    }

    #[test]
    fn gradient_angle_converts_core_semantics_to_gpui_convention() {
        approx(gradient_angle(0.0), 90.0);
        approx(gradient_angle(90.0), 180.0);
        approx(gradient_angle(180.0), 270.0);
        approx(gradient_angle(270.0), 0.0);
        approx(gradient_angle(-90.0), 0.0);
        approx(gradient_angle(360.0), 90.0);
        approx(gradient_angle(-360.0), 90.0);
        approx(gradient_angle(f32::NAN), 90.0);
    }

    #[test]
    fn gradient_fill_uses_first_and_last_stops_with_clamped_positions() {
        let stop = |color, position| CompiledGradientStop { color, position };
        let style = gradient_style(
            0.0,
            vec![stop(red(), -25.0), stop(green(), 50.0), stop(blue(), 150.0)],
        );
        let fill = background_fill(&style).expect("gradient background");
        assert!(
            fill.as_solid().is_none(),
            "gradient must not collapse to a solid fill"
        );
        let debug = format!("{fill:?}");
        assert!(
            debug.starts_with("LinearGradient(90,"),
            "0 degrees (left-to-right) maps to GPUI 90 degrees, got {debug}"
        );
        assert!(debug.contains("percentage: 0.0"), "{debug}");
        assert!(debug.contains("percentage: 1.0"), "{debug}");

        let (from, to) = gradient_stops(&style.background_stops()).expect("two stops");
        assert_eq!(from.color, gpui_color(red()).to_hsla());
        assert_eq!(to.color, gpui_color(blue()).to_hsla());
        approx(from.percentage, 0.0);
        approx(to.percentage, 1.0);

        // Core 90 (top-to-bottom) maps to GPUI 180; intermediate stops are
        // discarded because GPUI's Background only stores two stops.
        let vertical = gradient_style(
            90.0,
            vec![stop(red(), 0.0), stop(green(), 50.0), stop(blue(), 100.0)],
        );
        let debug = format!("{:?}", background_fill(&vertical).unwrap());
        assert!(debug.starts_with("LinearGradient(180,"), "{debug}");
        assert!(
            !debug.contains("percentage: 0.5"),
            "GPUI Background stores two stops, so the middle stop is dropped: {debug}"
        );

        // A single stop still yields a valid two-stop gradient.
        let single = gradient_style(90.0, vec![stop(red(), 30.0)]);
        let (from, to) = gradient_stops(&single.background_stops()).unwrap();
        approx(from.percentage, 0.3);
        approx(to.percentage, 0.3);
        assert_eq!(from.color, to.color);

        // Empty stops cannot produce a gradient fill.
        assert!(gradient_style(0.0, vec![]).background.is_some());
        assert!(background_fill(&gradient_style(0.0, vec![])).is_none());
    }

    #[test]
    fn multi_stop_gradient_limitation_is_explicit_first_last_only() {
        let stop = |color, position| CompiledGradientStop { color, position };
        let style = gradient_style(
            90.0,
            vec![stop(red(), 0.0), stop(green(), 50.0), stop(blue(), 100.0)],
        );
        let fill = background_fill(&style).expect("gradient fill");
        let (from, to) = gradient_stops(&style.background_stops()).expect("end stops");
        assert_eq!(from.color, gpui_color(red()).to_hsla());
        assert_eq!(to.color, gpui_color(blue()).to_hsla());
        approx(from.percentage, 0.0);
        approx(to.percentage, 1.0);
        let debug = format!("{fill:?}");
        assert!(debug.starts_with("LinearGradient(180,"), "{debug}");
        assert!(
            !debug.contains("percentage: 0.5"),
            "GPUI two-stop Background cannot represent the middle stop: {debug}"
        );
        // The single-color fallback still reflects all declared stops, which
        // is only used for state overlay matching, never for base surfaces.
        let fallback = background_color(&style).expect("average fallback");
        approx(fallback.r, 1.0 / 3.0);
        approx(fallback.g, 1.0 / 3.0);
        approx(fallback.b, 1.0 / 3.0);
        let solid = background_fill_or(
            &CompiledStyle {
                background: None,
                ..Default::default()
            },
            gpui_color(green()),
        );
        assert_eq!(solid.as_solid(), Some(gpui_color(green()).to_hsla()));
    }

    trait BackgroundStops {
        fn background_stops(&self) -> Vec<CompiledGradientStop>;
    }

    impl BackgroundStops for CompiledStyle {
        fn background_stops(&self) -> Vec<CompiledGradientStop> {
            match self.background.as_ref().expect("background") {
                CompiledBackground::LinearGradient { stops, .. } => stops.clone(),
                CompiledBackground::Color(_) => panic!("expected gradient"),
            }
        }
    }

    #[test]
    fn apply_style_gradient_uses_gpui_linear_gradient_and_keeps_flat_fallback() {
        let stop = |color, position| CompiledGradientStop { color, position };
        let style = gradient_style(
            0.0,
            vec![stop(red(), 0.0), stop(green(), 50.0), stop(blue(), 100.0)],
        );
        let applied = apply_style(gpui::StyleRefinement::default(), &style);
        let Some(gpui::Fill::Color(background)) = applied.background else {
            panic!("expected background fill");
        };
        let debug = format!("{background:?}");
        assert!(debug.starts_with("LinearGradient(90,"), "{debug}");
        assert!(background.as_solid().is_none());

        // Flat fallback for components that need one color: average of stops.
        let fallback = background_color(&style).expect("flat fallback");
        approx(fallback.r, 1.0 / 3.0);
        approx(fallback.g, 1.0 / 3.0);
        approx(fallback.b, 1.0 / 3.0);
        approx(fallback.a, 1.0);
    }

    #[test]
    fn solid_background_remains_a_solid_gpui_fill() {
        let style = CompiledStyle {
            background: Some(CompiledBackground::Color(green())),
            ..Default::default()
        };
        let fill = background_fill(&style).expect("solid background");
        assert_eq!(fill.as_solid(), Some(gpui_color(green()).to_hsla()));
        let applied = apply_style(gpui::StyleRefinement::default(), &style);
        let Some(gpui::Fill::Color(background)) = applied.background else {
            panic!("expected background fill");
        };
        assert_eq!(
            background.as_solid(),
            Some(gpui_color(green()).to_hsla()),
            "solid color must stay a solid fill"
        );
        let fallback = background_color(&style).expect("solid fallback");
        approx(fallback.g, 1.0);
    }

    #[test]
    fn text_truncate_clamp_and_ellipsis_map_to_gpui() {
        let mut clamp = empty_text();
        clamp.truncate = Some(Truncate::Clamp(3));
        let applied = apply_text_refinement(&CompiledStyle {
            text: Some(clamp),
            ..Default::default()
        });
        assert_eq!(applied.text.line_clamp, Some(3));
        assert!(
            applied.text.text_overflow.is_none(),
            "line clamp must not also apply single-line ellipsis"
        );

        let mut zero_clamp = empty_text();
        zero_clamp.truncate = Some(Truncate::Clamp(0));
        let applied = apply_text_refinement(&CompiledStyle {
            text: Some(zero_clamp),
            ..Default::default()
        });
        assert_eq!(
            applied.text.line_clamp,
            Some(1),
            "clamp lines clamp to >= 1"
        );

        let mut ellipsis = empty_text();
        ellipsis.truncate = Some(Truncate::Ellipsis);
        let applied = apply_text_refinement(&CompiledStyle {
            text: Some(ellipsis),
            ..Default::default()
        });
        assert!(applied.text.line_clamp.is_none());
        assert_eq!(applied.text.white_space, Some(gpui::WhiteSpace::Nowrap));
        assert!(matches!(
            applied.text.text_overflow,
            Some(gpui::TextOverflow::Truncate(_))
        ));
    }

    #[test]
    fn text_line_height_multiple_uses_fallback_or_explicit_font_size() {
        let mut fallback = empty_text();
        fallback.line_height = Some(LineHeight::Multiple(1.5));
        let applied = apply_text(gpui::StyleRefinement::default(), &fallback, 16.0);
        assert_eq!(
            applied.text.line_height,
            Some(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(24.0))
            )),
            "None font_size resolves Multiple against fallback_font_size"
        );
        assert!(
            applied.text.font_size.is_none(),
            "fallback line-height must not force an explicit text size"
        );

        let mut explicit = empty_text();
        explicit.font_size = Some(CompiledFontSize::Px(20.0));
        explicit.line_height = Some(LineHeight::Multiple(1.5));
        let applied = apply_text(gpui::StyleRefinement::default(), &explicit, 16.0);
        assert_eq!(
            applied.text.line_height,
            Some(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(30.0))
            ))
        );
        assert_eq!(
            applied.text.font_size,
            Some(gpui::AbsoluteLength::Pixels(px(20.0)))
        );

        let mut fixed = empty_text();
        fixed.line_height = Some(LineHeight::Px(22.0));
        let applied = apply_text(gpui::StyleRefinement::default(), &fixed, 16.0);
        assert_eq!(
            applied.text.line_height,
            Some(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(22.0))
            ))
        );

        // apply_style passes the 14px system fallback.
        let mut via_style = empty_text();
        via_style.line_height = Some(LineHeight::Multiple(1.5));
        let applied = apply_text_refinement(&CompiledStyle {
            text: Some(via_style),
            ..Default::default()
        });
        assert_eq!(
            applied.text.line_height,
            Some(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(21.0))
            ))
        );
    }

    #[test]
    fn text_italic_underline_weight_family_and_color_are_preserved() {
        let mut text = empty_text();
        text.font_family = Some("Geist".into());
        text.font_weight = Some(650);
        text.italic = Some(true);
        text.underline = Some(true);
        text.color = Some(blue());
        let applied = apply_text_refinement(&CompiledStyle {
            text: Some(text),
            ..Default::default()
        });
        assert_eq!(applied.text.font_family, Some("Geist".into()));
        assert_eq!(applied.text.font_weight, Some(gpui::FontWeight(650.0)));
        assert_eq!(applied.text.font_style, Some(gpui::FontStyle::Italic));
        assert!(applied.text.underline.is_some());
        assert_eq!(applied.text.color, Some(gpui_color(blue()).to_hsla()));
    }

    #[test]
    fn border_sides_dashed_and_uniform_sides_map_to_gpui() {
        let compiled = CompiledStyle {
            border: Some(CompiledBorder {
                width: Some(2.0),
                color: Some(red()),
                style: Some(BorderStyle::Dashed),
                sides: Some(BorderSides {
                    top: true,
                    right: false,
                    bottom: true,
                    left: false,
                }),
            }),
            ..Default::default()
        };
        let applied = apply_style(gpui::StyleRefinement::default(), &compiled);
        assert_eq!(applied.border_widths.top, Some(px(2.0).into()));
        assert_eq!(applied.border_widths.right, None);
        assert_eq!(applied.border_widths.bottom, Some(px(2.0).into()));
        assert_eq!(applied.border_widths.left, None);
        assert_eq!(applied.border_color, Some(gpui_color(red()).to_hsla()));
        assert_eq!(applied.border_style, Some(gpui::BorderStyle::Dashed));

        let uniform = CompiledStyle {
            border: Some(CompiledBorder {
                width: Some(-4.0),
                color: Some(green()),
                style: Some(BorderStyle::Solid),
                sides: None,
            }),
            ..Default::default()
        };
        let applied = apply_style(gpui::StyleRefinement::default(), &uniform);
        assert_eq!(
            applied.border_widths.top,
            Some(px(0.0).into()),
            "negative border width clamps to 0"
        );
        assert_eq!(applied.border_widths.right, Some(px(0.0).into()));
        assert_eq!(applied.border_widths.bottom, Some(px(0.0).into()));
        assert_eq!(applied.border_widths.left, Some(px(0.0).into()));
        assert_eq!(
            applied.border_style, None,
            "solid is GPUI's default border style; only dashed is set explicitly"
        );
        assert_eq!(applied.border_color, Some(gpui_color(green()).to_hsla()));
    }

    #[test]
    fn shadow_none_clears_and_parsed_shadow_maps_to_gpui_layers() {
        let parsed = CompiledStyle {
            shadow: Some(trel_theme::ResolvedShadow {
                css: "0 1px 2px rgba(0, 0, 0, 0.2), 0 4px 12px rgba(0, 0, 0, 0.1)".into(),
            }),
            ..Default::default()
        };
        let applied = apply_style(gpui::StyleRefinement::default(), &parsed);
        let layers = applied.box_shadow.clone().expect("box shadow layers");
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].offset.y, px(1.0));
        assert_eq!(layers[0].blur_radius, px(2.0));
        approx(layers[0].color.a, 0.2);
        assert_eq!(layers[1].offset.y, px(4.0));
        assert_eq!(layers[1].blur_radius, px(12.0));
        approx(layers[1].color.a, 0.1);

        let none = CompiledStyle {
            shadow: Some(trel_theme::ResolvedShadow { css: "NoNe".into() }),
            ..Default::default()
        };
        let cleared = apply_style(applied, &none);
        assert!(
            cleared.box_shadow.expect("box shadow").is_empty(),
            "shadow none clears previously parsed layers"
        );
    }

    #[test]
    fn focus_ring_shadow_resolves_for_light_and_dark_tokens() {
        let focused = trel_core::NodeState {
            focused: true,
            ..Default::default()
        };
        let light = ResolvedTheme::light().style_resolver().resolve(
            Role::TextInput,
            None,
            None,
            &focused,
            None,
        );
        let applied = apply_style(gpui::StyleRefinement::default(), &light);
        let layers = applied.box_shadow.clone().expect("light focus ring");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].blur_radius, px(0.0));
        assert_eq!(layers[0].spread_radius, px(3.0));
        approx(layers[0].color.a, 0.5);

        let dark = ResolvedTheme::dark().style_resolver().resolve(
            Role::TextInput,
            None,
            None,
            &focused,
            None,
        );
        let applied = apply_style(gpui::StyleRefinement::default(), &dark);
        let layers = applied.box_shadow.clone().expect("dark focus ring");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].spread_radius, px(3.0));
        approx(layers[0].color.a, 0.35);

        let shadow = light.shadow.expect("compiled focus shadow");
        assert_eq!(shadow.css, "0 0 0 3px rgba(161, 161, 170, 0.5)");
    }

    #[test]
    fn opacity_and_radius_corners_map_and_clamp() {
        for (input, expected) in [(-0.5, 0.0), (0.4, 0.4), (1.5, 1.0)] {
            let compiled = CompiledStyle {
                opacity: Some(input),
                ..Default::default()
            };
            let applied = apply_style(gpui::StyleRefinement::default(), &compiled);
            approx(applied.opacity.expect("opacity"), expected);
        }

        let uniform = CompiledStyle {
            radius: Some(CompiledRadius::uniform(10.0)),
            ..Default::default()
        };
        let applied = apply_style(gpui::StyleRefinement::default(), &uniform);
        assert_eq!(applied.corner_radii.top_left, Some(px(10.0).into()));
        assert_eq!(applied.corner_radii.top_right, Some(px(10.0).into()));
        assert_eq!(applied.corner_radii.bottom_right, Some(px(10.0).into()));
        assert_eq!(applied.corner_radii.bottom_left, Some(px(10.0).into()));

        let corners = CompiledStyle {
            radius: Some(CompiledRadius {
                top_left: Some(4.0),
                top_right: Some(8.0),
                bottom_right: Some(-2.0),
                bottom_left: None,
            }),
            ..Default::default()
        };
        let applied = apply_style(gpui::StyleRefinement::default(), &corners);
        assert_eq!(applied.corner_radii.top_left, Some(px(4.0).into()));
        assert_eq!(applied.corner_radii.top_right, Some(px(8.0).into()));
        assert_eq!(applied.corner_radii.bottom_right, Some(px(0.0).into()));
        assert_eq!(
            applied.corner_radii.bottom_left, None,
            "unspecified corner is not overridden"
        );
    }

    #[test]
    fn padding_margin_dimensions_and_gap_map_percentages_and_pixels() {
        let compiled = CompiledStyle {
            padding: Some(Edges {
                top: Some(ResolvedDimension::Px(12.0)),
                right: Some(ResolvedDimension::Percent(50.0)),
                bottom: Some(ResolvedDimension::Px(-4.0)),
                left: Some(ResolvedDimension::Percent(-10.0)),
            }),
            margin: Some(Edges {
                top: Some(ResolvedDimension::Percent(25.0)),
                right: Some(ResolvedDimension::Px(-8.0)),
                bottom: Some(ResolvedDimension::Px(4.0)),
                left: Some(ResolvedDimension::Percent(10.0)),
            }),
            width: Some(ResolvedDimension::Percent(50.0)),
            height: Some(ResolvedDimension::Px(40.0)),
            min_width: Some(ResolvedDimension::Percent(25.0)),
            max_width: Some(ResolvedDimension::Px(800.0)),
            min_height: Some(ResolvedDimension::Percent(10.0)),
            max_height: Some(ResolvedDimension::Px(600.0)),
            gap: Some(ResolvedDimension::Percent(5.0)),
            ..Default::default()
        };
        let applied = apply_style(gpui::StyleRefinement::default(), &compiled);

        assert_eq!(
            applied.padding.top,
            Some(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(12.0))
            ))
        );
        assert_eq!(
            applied.padding.right,
            Some(gpui::DefiniteLength::Fraction(0.5)),
            "50% maps to fraction 0.5"
        );
        assert_eq!(
            applied.padding.bottom,
            Some(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(0.0))
            ))
        );
        assert_eq!(
            applied.padding.left,
            Some(gpui::DefiniteLength::Fraction(0.0))
        );

        assert_eq!(
            applied.margin.top,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Fraction(0.25)))
        );
        assert_eq!(
            applied.margin.right,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(-8.0))
            ))),
            "negative margins stay negative"
        );
        assert_eq!(
            applied.margin.bottom,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(4.0))
            )))
        );
        assert_eq!(
            applied.margin.left,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Fraction(0.1)))
        );

        assert_eq!(
            applied.size.width,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Fraction(0.5)))
        );
        assert_eq!(
            applied.size.height,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(40.0))
            )))
        );
        assert_eq!(
            applied.min_size.width,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Fraction(0.25)))
        );
        assert_eq!(
            applied.min_size.height,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Fraction(0.1)))
        );
        assert_eq!(
            applied.max_size.width,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(800.0))
            )))
        );
        assert_eq!(
            applied.max_size.height,
            Some(gpui::Length::Definite(gpui::DefiniteLength::Absolute(
                gpui::AbsoluteLength::Pixels(px(600.0))
            )))
        );
        assert_eq!(
            applied.gap.width,
            Some(gpui::DefiniteLength::Fraction(0.05))
        );
        assert_eq!(
            applied.gap.height,
            Some(gpui::DefiniteLength::Fraction(0.05))
        );
    }
}
