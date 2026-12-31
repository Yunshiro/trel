//! Bridge between the semantic style model (`NodeStyle` / variant / size / states)
//! and the HTML preview output.
//!
//! [`StyleResolver`] resolves each node against the active theme and color scheme into a
//! [`CompiledStyle`]. The renderer turns that compiled result into inline CSS declarations
//! plus `data-variant` / `data-size` / `data-state` hooks, and emits scoped state rules so
//! declared hover/pressed/focus/selected/disabled overlays work even when the base style is
//! inline.

use std::cell::RefCell;
use std::fmt::Write as _;

use trel_core::{
    Align, AlignSelf, BorderSides, Cursor, LineHeight, Node, Overflow, SemanticTree, StyleState,
    TextAlign, TextTransform, Truncate, Wrap,
};
use trel_theme::{
    CompiledBackground, CompiledBorder, CompiledFontSize, CompiledRadius, CompiledStyle,
    CompiledTextStyle, ResolvedColor, ResolvedDimension, StyleResolver, Theme, ThemeScheme,
};

#[derive(Clone)]
struct RenderStyleContext {
    theme: Theme,
    scheme: ThemeScheme,
}

thread_local! {
    static STYLE_CONTEXT: RefCell<Option<RenderStyleContext>> = const { RefCell::new(None) };
    static DEFAULT_THEME: Theme = Theme::shadcn_zinc();
}

/// Restores the previous render style context on drop.
pub(crate) struct RenderStyleGuard {
    previous: Option<RenderStyleContext>,
}

impl Drop for RenderStyleGuard {
    fn drop(&mut self) {
        STYLE_CONTEXT.with(|cell| {
            *cell.borrow_mut() = self.previous.take();
        });
    }
}

/// Installs the active theme/scheme for the duration of one document render.
pub(crate) fn enter_render_context(theme: &Theme, scheme: ThemeScheme) -> RenderStyleGuard {
    let current = RenderStyleContext {
        theme: theme.clone(),
        scheme,
    };
    let previous = STYLE_CONTEXT.with(|cell| cell.borrow_mut().replace(current));
    RenderStyleGuard { previous }
}

/// Resolves `node` with the active theme/scheme and injects the resulting inline style and
/// data attributes into the node's rendered markup.
pub(crate) fn apply_node_style(node: &Node, html: String) -> String {
    if html.is_empty() {
        return html;
    }
    STYLE_CONTEXT.with(|cell| {
        let borrow = cell.borrow();
        if let Some(context) = borrow.as_ref() {
            apply_with_context(&context.theme, context.scheme, node, html)
        } else {
            drop(borrow);
            DEFAULT_THEME.with(|theme| apply_with_context(theme, ThemeScheme::Light, node, html))
        }
    })
}

fn should_emit_inline_style(node: &Node) -> bool {
    let explicit = node.style.is_some() || node.variant.is_some() || node.size.is_some();
    let transient_state = node.state.hovered
        || node.state.pressed
        || node.state.focused
        || node.state.dragging
        || node.state.drop_target;
    explicit || transient_state
}

fn apply_with_context(theme: &Theme, scheme: ThemeScheme, node: &Node, html: String) -> String {
    let resolver = StyleResolver::new(theme, scheme);
    let compiled = resolver.resolve_node(node);
    let active_states: Vec<StyleState> = node
        .state
        .active_style_states()
        .into_iter()
        .filter(|state| compiled.states.contains_key(state))
        .collect();
    // Unstyled nodes keep their class-based defaults (and stay responsive to CSS variables
    // in auto light/dark mode); explicit styles, variants/sizes, and transient pointer
    // states are emitted as inline CSS so they visibly override the class baseline.
    // Persistent semantic states (selected/checked/disabled/invalid) with a matching
    // state rule still inject `data-state` so the scoped rules can match them.
    if !should_emit_inline_style(node) && active_states.is_empty() {
        return html;
    }

    let style_decl = if should_emit_inline_style(node) {
        compiled_style_to_css(&compiled)
    } else {
        String::new()
    };
    let mut extra_attrs = String::new();
    if let Some(variant) = node.variant.as_deref().filter(|v| !v.is_empty()) {
        let _ = write!(
            extra_attrs,
            r#" data-variant="{}""#,
            crate::escape_html(variant)
        );
    }
    if let Some(size) = node.size.as_deref().filter(|s| !s.is_empty()) {
        let _ = write!(extra_attrs, r#" data-size="{}""#, crate::escape_html(size));
    }
    if !active_states.is_empty() {
        let states = active_states
            .iter()
            .map(|state| state.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            extra_attrs,
            r#" data-state="{}""#,
            crate::escape_html(&states)
        );
    }
    if style_decl.is_empty() && extra_attrs.is_empty() {
        return html;
    }
    inject_into_markup(&html, &node.id, &style_decl, extra_attrs.trim())
}

/// Emits dark-scheme base style overrides for nodes that received inline light styles
/// under `--theme auto`, so literal inline colors do not stay light in dark mode.
pub(crate) fn auto_dark_base_rules_css(tree: &SemanticTree, theme: &Theme) -> String {
    let resolver = StyleResolver::new(theme, ThemeScheme::Dark);
    let mut out = String::new();
    for (node, _depth) in tree.flatten() {
        if !should_emit_inline_style(node) {
            continue;
        }
        let compiled = resolver.resolve_node(node);
        let declarations = compiled_style_to_css(&compiled);
        if declarations.is_empty() {
            continue;
        }
        let important = declarations
            .split(';')
            .map(str::trim)
            .filter(|declaration| !declaration.is_empty())
            .map(|declaration| format!("{declaration} !important;"))
            .collect::<Vec<_>>()
            .join(" ");
        let id = css_attr_value(&node.id);
        let _ = writeln!(out, "[data-node='{id}'] {{ {important} }}");
    }
    out
}

/// Emits scoped CSS rules for declared state overlays (hover, pressed, focused, selected,
/// disabled, invalid, dragging, drop target) so state styles apply in the static preview.
pub(crate) fn state_rules_css(tree: &SemanticTree, theme: &Theme, scheme: ThemeScheme) -> String {
    let resolver = StyleResolver::new(theme, scheme);
    let mut out = String::new();
    for (node, _depth) in tree.flatten() {
        let compiled = resolver.resolve_node(node);
        if compiled.states.is_empty() {
            continue;
        }
        let id = css_attr_value(&node.id);
        for (state, overlay) in &compiled.states {
            let declarations = compiled_style_to_css(overlay);
            if declarations.is_empty() {
                continue;
            }
            let selector = state_selector(&id, *state);
            if selector.is_empty() {
                continue;
            }
            let important = declarations
                .split(';')
                .map(str::trim)
                .filter(|declaration| !declaration.is_empty())
                .map(|declaration| format!("{declaration} !important;"))
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(out, "{selector} {{ {important} }}");
        }
    }
    out
}

fn state_selector(id: &str, state: StyleState) -> String {
    let base = format!("[data-node='{id}']");
    match state {
        StyleState::Hover => format!("{base}:hover"),
        StyleState::Pressed => format!("{base}:active, {base}[data-state~=\"pressed\"]"),
        StyleState::Focused => {
            format!("{base}:focus-visible, {base}[data-state~=\"focused\"]")
        }
        StyleState::Selected => format!("{base}[data-state~=\"selected\"]"),
        StyleState::Disabled => format!("{base}:disabled, {base}[data-state~=\"disabled\"]"),
        StyleState::Invalid => {
            format!("{base}[aria-invalid=\"true\"], {base}[data-state~=\"invalid\"]")
        }
        StyleState::Dragging => format!("{base}[data-state~=\"dragging\"]"),
        StyleState::DropTarget => format!("{base}[data-state~=\"drop_target\"]"),
    }
}

fn css_attr_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '<' => out.push_str("\\3c "),
            '\n' => out.push_str("\\a "),
            '\r' => {}
            ch if ch.is_control() => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Serializes a [`CompiledStyle`] into compact CSS declarations.
pub(crate) fn compiled_style_to_css(style: &CompiledStyle) -> String {
    let mut out = String::new();
    if let Some(background) = &style.background {
        match background {
            CompiledBackground::Color(color) => {
                push_decl(&mut out, "background", color.to_css());
            }
            CompiledBackground::LinearGradient { angle, stops } => {
                let stops = stops
                    .iter()
                    .map(|stop| format!("{} {}%", stop.color.to_css(), format_f32(stop.position)))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !stops.is_empty() {
                    // Core/Trel angle semantics: 0deg = left-to-right, 90deg =
                    // top-to-bottom. CSS/GPUI angles use 0deg = toward top and
                    // increase clockwise, so shift by +90 and normalize to [0, 360).
                    let angle = if angle.is_finite() { *angle } else { 0.0 };
                    let css_angle = (angle + 90.0).rem_euclid(360.0);
                    push_decl(
                        &mut out,
                        "background",
                        format!("linear-gradient({}deg, {stops})", format_f32(css_angle)),
                    );
                }
            }
        }
    }
    if let Some(color) = style.foreground {
        push_decl(&mut out, "color", color.to_css());
    }
    if let Some(border) = &style.border {
        push_border_decls(&mut out, border);
    }
    if let Some(radius) = &style.radius {
        push_radius_decls(&mut out, radius);
    }
    if let Some(shadow) = &style.shadow {
        push_decl(&mut out, "box-shadow", shadow.css.clone());
    }
    if let Some(padding) = &style.padding {
        push_edges_decls(&mut out, "padding", padding);
    }
    if let Some(margin) = &style.margin {
        push_edges_decls(&mut out, "margin", margin);
    }
    for (name, dimension) in [
        ("width", &style.width),
        ("height", &style.height),
        ("min-width", &style.min_width),
        ("max-width", &style.max_width),
        ("min-height", &style.min_height),
        ("max-height", &style.max_height),
    ] {
        if let Some(dimension) = dimension {
            push_decl(&mut out, name, dimension_css(dimension));
        }
    }
    if let Some(grow) = style.grow {
        push_decl(&mut out, "flex-grow", format_f32(grow));
    }
    if style.flex_1 == Some(true) {
        push_decl(&mut out, "flex", "1 1 0%");
    }
    if let Some(shrink) = style.shrink {
        push_decl(&mut out, "flex-shrink", format_f32(shrink));
    }
    if let Some(align_self) = style.align_self {
        push_decl(&mut out, "align-self", align_self_css(align_self));
    }
    if let Some(justify) = style.justify {
        push_decl(&mut out, "justify-content", justify_css(justify));
    }
    if let Some(align) = style.align {
        push_decl(&mut out, "align-items", align_css(align));
    }
    if let Some(wrap) = style.wrap {
        push_decl(&mut out, "flex-wrap", wrap_css(wrap));
    }
    if let Some(gap) = &style.gap {
        push_decl(&mut out, "gap", dimension_css(gap));
    }
    if let Some(opacity) = style.opacity {
        push_decl(&mut out, "opacity", format_f32(opacity.clamp(0.0, 1.0)));
    }
    if let Some(overflow) = style.overflow {
        push_decl(&mut out, "overflow", overflow_css(overflow));
    }
    if let Some(cursor) = style.cursor {
        push_decl(&mut out, "cursor", cursor_css(cursor));
    }
    if let Some(z_index) = style.z_index {
        push_decl(&mut out, "z-index", z_index.to_string());
    }
    if let Some(text) = &style.text {
        push_text_decls(&mut out, text);
    }
    out
}

fn push_border_decls(out: &mut String, border: &CompiledBorder) {
    let sides = border.sides.unwrap_or_else(BorderSides::all);
    let all_sides = sides.top && sides.right && sides.bottom && sides.left;
    let style_keyword = match border.style.unwrap_or(trel_core::BorderStyle::Solid) {
        trel_core::BorderStyle::Solid => "solid",
        trel_core::BorderStyle::Dashed => "dashed",
    };
    let width = border.width.map(|value| format!("{}px", format_f32(value)));
    let color = border.color.map(ResolvedColor::to_css);
    if all_sides {
        match (&width, &color) {
            (Some(width), Some(color)) => {
                push_decl(out, "border", format!("{width} {style_keyword} {color}"));
            }
            (Some(width), None) => push_decl(out, "border-width", width.clone()),
            (None, Some(color)) => push_decl(out, "border-color", color.clone()),
            (None, None) => {}
        }
        if border.style.is_some() && (width.is_some() || color.is_some()) {
            push_decl(out, "border-style", style_keyword);
        }
        return;
    }
    for (side, enabled) in [
        ("top", sides.top),
        ("right", sides.right),
        ("bottom", sides.bottom),
        ("left", sides.left),
    ] {
        if !enabled {
            push_decl(out, &format!("border-{side}"), "0");
            continue;
        }
        match (&width, &color) {
            (Some(width), Some(color)) => {
                push_decl(
                    out,
                    &format!("border-{side}"),
                    format!("{width} {style_keyword} {color}"),
                );
            }
            (Some(width), None) => {
                push_decl(out, &format!("border-{side}-width"), width.clone());
            }
            (None, Some(color)) => {
                push_decl(out, &format!("border-{side}-color"), color.clone());
            }
            (None, None) => {
                push_decl(out, &format!("border-{side}-style"), style_keyword);
            }
        }
    }
}

fn push_radius_decls(out: &mut String, radius: &CompiledRadius) {
    let corners = [
        ("top-left", radius.top_left),
        ("top-right", radius.top_right),
        ("bottom-right", radius.bottom_right),
        ("bottom-left", radius.bottom_left),
    ];
    if corners.iter().all(|(_, value)| value.is_some()) {
        let values = corners
            .iter()
            .map(|(_, value)| format!("{}px", format_f32(value.unwrap_or(0.0))))
            .collect::<Vec<_>>();
        if values.iter().all(|value| value == &values[0]) {
            push_decl(out, "border-radius", values[0].clone());
        } else {
            push_decl(out, "border-radius", values.join(" "));
        }
        return;
    }
    for (corner, value) in corners {
        if let Some(value) = value {
            push_decl(
                out,
                &format!("border-{corner}-radius"),
                format!("{}px", format_f32(value)),
            );
        }
    }
}

fn push_edges_decls(out: &mut String, property: &str, edges: &trel_core::Edges<ResolvedDimension>) {
    let values = [&edges.top, &edges.right, &edges.bottom, &edges.left];
    if values.iter().all(|value| value.is_some()) {
        let rendered = values
            .iter()
            .map(|value| dimension_css(value.as_ref().expect("checked above")))
            .collect::<Vec<_>>();
        if rendered.iter().all(|value| value == &rendered[0]) {
            push_decl(out, property, rendered[0].clone());
        } else {
            push_decl(out, property, rendered.join(" "));
        }
        return;
    }
    for (side, value) in [
        ("top", &edges.top),
        ("right", &edges.right),
        ("bottom", &edges.bottom),
        ("left", &edges.left),
    ] {
        if let Some(value) = value {
            push_decl(out, &format!("{property}-{side}"), dimension_css(value));
        }
    }
}

fn push_text_decls(out: &mut String, text: &CompiledTextStyle) {
    if let Some(family) = &text.font_family {
        push_decl(out, "font-family", family.clone());
    }
    if let Some(size) = text.font_size {
        match size {
            CompiledFontSize::Px(value) => {
                push_decl(out, "font-size", format!("{}px", format_f32(value)));
            }
        }
    }
    if let Some(weight) = text.font_weight {
        push_decl(out, "font-weight", weight.to_string());
    }
    if let Some(line_height) = &text.line_height {
        match line_height {
            LineHeight::Multiple(value) => push_decl(out, "line-height", format_f32(*value)),
            LineHeight::Px(value) => {
                push_decl(out, "line-height", format!("{}px", format_f32(*value)));
            }
        }
    }
    if let Some(spacing) = text.letter_spacing {
        push_decl(out, "letter-spacing", format!("{}px", format_f32(spacing)));
    }
    if let Some(italic) = text.italic {
        push_decl(out, "font-style", if italic { "italic" } else { "normal" });
    }
    if let Some(transform) = text.text_transform {
        push_decl(
            out,
            "text-transform",
            match transform {
                TextTransform::None => "none",
                TextTransform::Uppercase => "uppercase",
                TextTransform::Lowercase => "lowercase",
                TextTransform::Capitalize => "capitalize",
            },
        );
    }
    if let Some(align) = text.text_align {
        push_decl(
            out,
            "text-align",
            match align {
                TextAlign::Start => "start",
                TextAlign::Center => "center",
                TextAlign::End => "end",
                TextAlign::Justify => "justify",
            },
        );
    }
    if let Some(truncate) = text.truncate {
        match truncate {
            Truncate::Ellipsis => {
                push_decl(out, "overflow", "hidden");
                push_decl(out, "text-overflow", "ellipsis");
                push_decl(out, "white-space", "nowrap");
            }
            Truncate::Clamp(lines) => {
                push_decl(out, "display", "-webkit-box");
                push_decl(out, "-webkit-box-orient", "vertical");
                push_decl(out, "-webkit-line-clamp", lines.to_string());
                push_decl(out, "overflow", "hidden");
            }
        }
    }
    if let Some(underline) = text.underline {
        push_decl(
            out,
            "text-decoration",
            if underline { "underline" } else { "none" },
        );
    }
    if let Some(color) = text.color {
        push_decl(out, "color", color.to_css());
    }
}

fn push_decl(out: &mut String, property: &str, value: impl AsRef<str>) {
    let value = sanitize_css_value(value.as_ref());
    if value.is_empty() {
        return;
    }
    let _ = write!(out, "{property}:{value};");
}

fn sanitize_css_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\0' => {}
            '<' | '>' | ';' | '{' | '}' => out.push(' '),
            ch if ch.is_control() && ch != '\t' => {}
            ch => out.push(ch),
        }
    }
    out.trim().to_string()
}

fn format_f32(value: f32) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if (value.fract()).abs() < 1e-4 {
        format!("{}", value.round() as i64)
    } else {
        let mut text = format!("{value:.3}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}

fn dimension_css(dimension: &ResolvedDimension) -> String {
    match dimension {
        ResolvedDimension::Px(value) => format!("{}px", format_f32(*value)),
        ResolvedDimension::Percent(value) => format!("{}%", format_f32(*value)),
    }
}

fn align_self_css(value: AlignSelf) -> &'static str {
    match value {
        AlignSelf::Auto => "auto",
        AlignSelf::Start => "flex-start",
        AlignSelf::Center => "center",
        AlignSelf::End => "flex-end",
        AlignSelf::Stretch => "stretch",
    }
}

fn justify_css(value: trel_core::Justify) -> &'static str {
    match value {
        trel_core::Justify::Start => "flex-start",
        trel_core::Justify::Center => "center",
        trel_core::Justify::End => "flex-end",
        trel_core::Justify::SpaceBetween => "space-between",
        trel_core::Justify::SpaceAround => "space-around",
        trel_core::Justify::SpaceEvenly => "space-evenly",
    }
}

fn align_css(value: Align) -> &'static str {
    match value {
        Align::Start => "flex-start",
        Align::Center => "center",
        Align::End => "flex-end",
        Align::Stretch => "stretch",
        Align::Baseline => "baseline",
    }
}

fn wrap_css(value: Wrap) -> &'static str {
    match value {
        Wrap::NoWrap => "nowrap",
        Wrap::Wrap => "wrap",
        Wrap::WrapReverse => "wrap-reverse",
    }
}

fn overflow_css(value: Overflow) -> &'static str {
    match value {
        Overflow::Visible => "visible",
        Overflow::Hidden => "hidden",
        Overflow::Clip => "clip",
        Overflow::Scroll => "scroll",
        Overflow::Auto => "auto",
    }
}

fn cursor_css(value: Cursor) -> &'static str {
    match value {
        Cursor::Default => "default",
        Cursor::Pointer => "pointer",
        Cursor::Text => "text",
        Cursor::Grab => "grab",
        Cursor::Grabbing => "grabbing",
        Cursor::NotAllowed => "not-allowed",
        Cursor::Wait => "wait",
        Cursor::Help => "help",
        Cursor::Move => "move",
        Cursor::Crosshair => "crosshair",
    }
}

/// Injects the style declaration and data attributes into the opening tag that carries
/// `data-node="<id>"` (falling back to the first opening tag when the markup has no such
/// attribute). Inserting new attributes before existing ones keeps existing `class=...`
/// attribute sequences intact.
fn inject_into_markup(html: &str, node_id: &str, style_decl: &str, extra_attrs: &str) -> String {
    let tags = opening_tags(html);
    if tags.is_empty() {
        return html.to_string();
    }
    let needle = format!(r#"data-node="{}""#, crate::escape_html(node_id));
    let target = tags
        .iter()
        .copied()
        .find(|(start, end)| html[*start..*end].contains(&needle))
        .unwrap_or(tags[0]);
    let tag = &html[target.0..target.1];
    let mut new_tag = tag.to_string();

    if !style_decl.is_empty() {
        if let Some((value_start, value_end)) = find_style_value(tag) {
            let existing = tag[value_start..value_end].trim().trim_end_matches(';');
            let merged = if existing.is_empty() {
                style_decl.to_string()
            } else {
                format!("{existing};{style_decl}")
            };
            new_tag.replace_range(value_start..value_end, &crate::escape_html(&merged));
        } else {
            let insert_at = tag_name_end(&new_tag);
            new_tag.insert_str(
                insert_at,
                &format!(r#" style="{}""#, crate::escape_html(style_decl)),
            );
        }
    }

    if !extra_attrs.is_empty() {
        let insert_at = tag_name_end(&new_tag);
        new_tag.insert_str(insert_at, &format!(" {extra_attrs}"));
    }

    let mut out = String::with_capacity(html.len() + new_tag.len());
    out.push_str(&html[..target.0]);
    out.push_str(&new_tag);
    out.push_str(&html[target.1..]);
    out
}

/// Byte ranges of opening tags (`<tag ...>`) in `html`, skipping closing tags, comments and
/// declarations. Quoted attribute values may contain `>`.
fn opening_tags(html: &str) -> Vec<(usize, usize)> {
    let bytes = html.as_bytes();
    let mut tags = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let next = bytes.get(i + 1).copied();
        if matches!(next, Some(b'!') | Some(b'?') | Some(b'/')) {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'>' {
                j += 1;
            }
            i = (j + 1).min(bytes.len());
            continue;
        }
        if !matches!(next, Some(b) if b.is_ascii_alphabetic()) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let mut quote: Option<u8> = None;
        while j < bytes.len() {
            let b = bytes[j];
            if let Some(active) = quote {
                if b == active {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                tags.push((i, j + 1));
                j += 1;
                break;
            }
            j += 1;
        }
        i = j;
    }
    tags
}

/// Returns the byte range of the value inside the first `style="..."` attribute in `tag`.
fn find_style_value(tag: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(relative) = tag[from..].find("style=") {
        let start = from + relative;
        let prev = tag[..start].chars().next_back();
        let boundary = prev.is_none_or(|ch| ch.is_whitespace() || ch == '<');
        if boundary {
            let after = &tag[start + "style=".len()..];
            let (quote_len, quote) = if after.starts_with('"') {
                (1, '"')
            } else if after.starts_with('\'') {
                (1, '\'')
            } else {
                from = start + "style=".len();
                continue;
            };
            let value_start = start + "style=".len() + quote_len;
            let value_end = tag[value_start..]
                .find(quote)
                .map(|end| value_start + end)?;
            return Some((value_start, value_end));
        }
        from = start + "style=".len();
    }
    None
}

/// Byte index right after the tag name (`<button| class=...>`), where new attributes are
/// inserted before existing attributes.
fn tag_name_end(tag: &str) -> usize {
    let bytes = tag.as_bytes();
    let mut i = 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b':')
    {
        i += 1;
    }
    i
}
