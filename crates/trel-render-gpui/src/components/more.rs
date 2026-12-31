//! Shared descriptors and static renderers for the remaining Trel roles.

use gpui::{div, prelude::*, px, relative, AnyElement, Div, SharedString};
use trel_core::{Node, Role};

use crate::components::render::{
    join_label_value, preferred_action, render_node, styled_text, ActionEvent, RenderContext,
};
use crate::components::style::{apply_style, resolve_node_style_with_overrides};
use crate::icons;
use crate::layout::{self, Align, Dimension};
use crate::text::TypeScale;
use crate::theme::{Color, ResolvedTheme};

pub(crate) type AppActionCallback = Box<dyn Fn(&mut gpui::App) + 'static>;

/// Applies `w/h/min-w/min-h/max-w/max-h` box constraints (pixels or
/// percentages of the parent) to any GPUI element.
pub(crate) fn apply_box_constraints<E: Styled>(mut element: E, node: &Node) -> E {
    let spec = layout::box_spec(node);
    macro_rules! apply {
        ($field:ident, $method:ident) => {
            if let Some(dimension) = spec.$field {
                element = match dimension {
                    Dimension::Pixels(value) => element.$method(px(value)),
                    Dimension::Percent(fraction) => element.$method(relative(fraction)),
                };
            }
        };
    }
    apply!(width, w);
    apply!(height, h);
    apply!(min_width, min_w);
    apply!(min_height, min_h);
    apply!(max_width, max_w);
    apply!(max_height, max_h);
    if spec.width.is_some() || spec.height.is_some() {
        element = element.flex_shrink_0();
    }
    element
}

/// Parses comma-separated numeric series (invalid entries are skipped).
pub fn csv_numbers(raw: &str) -> Vec<f32> {
    raw.split(',')
        .filter_map(|part| part.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .collect()
}

/// Normalizes chart values to `0..=1` bar heights relative to the maximum.
pub fn chart_fractions(values: &[f32]) -> Vec<f32> {
    let max = values
        .iter()
        .copied()
        .map(|value| if value > 0.0 { value } else { 0.0 })
        .fold(0.0f32, f32::max);
    if max <= 0.0 {
        return values.iter().map(|_| 0.0).collect();
    }
    values
        .iter()
        .map(|value| (value.max(0.0) / max).clamp(0.0, 1.0))
        .collect()
}

pub(crate) fn chart_values(node: &Node) -> Vec<f32> {
    node.value.as_deref().map(csv_numbers).unwrap_or_default()
}

/// Builds a lightweight line-chart SVG proxy for chart `values`.
pub fn chart_line_svg(values: &[f32], width: f32, height: f32) -> String {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let values: Vec<f32> = values.iter().copied().map(|value| value.max(0.0)).collect();
    if values.is_empty() {
        return format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.0} {height:.0}" fill="none" stroke="#000" stroke-width="2"></svg>"##
        );
    }
    let max = values.iter().copied().fold(0.0f32, f32::max).max(1.0e-6);
    let pad = 4.0f32;
    let inner_w = (width - pad * 2.0).max(1.0);
    let inner_h = (height - pad * 2.0).max(1.0);
    let last_index = values.len().saturating_sub(1).max(1) as f32;
    let points: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = pad + inner_w * (index as f32 / last_index);
            let y = pad + inner_h * (1.0 - (*value / max).clamp(0.0, 1.0));
            format!("{x:.1},{y:.1}")
        })
        .collect();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.0} {height:.0}" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="{}"/></svg>"##,
        points.join(" ")
    )
}

/// Parses heatmap levels (rounded and clamped to `0..=4`) and column count.
pub fn heatmap_levels(raw: Option<&str>, cols: Option<u32>) -> (usize, Vec<u8>) {
    let cols = cols.unwrap_or(7).clamp(1, 52) as usize;
    let levels = raw
        .map(csv_numbers)
        .unwrap_or_default()
        .into_iter()
        .map(|value| value.round().clamp(0.0, 4.0) as u8)
        .collect();
    (cols, levels)
}

pub(crate) fn heatmap_spec(node: &Node) -> (usize, Vec<u8>) {
    let cols = node.compile_props().u32("cols");
    heatmap_levels(node.value.as_deref(), cols)
}

/// Validates a ColorPicker value; invalid/missing values fall back to `#171717`.
pub fn color_picker_value(raw: Option<&str>) -> String {
    raw.map(str::trim)
        .filter(|value| Color::parse(value).is_some())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "#171717".to_string())
}

pub(crate) fn color_picker_swatch(node: &Node) -> (String, Color) {
    let text = color_picker_value(node.value.as_deref());
    let color = Color::parse(&text).unwrap_or(Color::new(0.09, 0.09, 0.09, 1.0));
    (text, color)
}

/// OTP input length (`length=4..=10`, default 6).
pub fn otp_length(node: &Node) -> usize {
    node.compile_props().u32("length").unwrap_or(6).clamp(4, 10) as usize
}

/// Mask/placeholder text for MaskedInput (`description`, default `XXXX-XXXX`).
pub fn masked_mask(node: &Node) -> String {
    let raw = node
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("XXXX-XXXX");
    raw.to_string()
}

/// Maximum editable characters derived from a mask: placeholder characters
/// (`X`, `x`, `9`, `A`, `a`, `#`, `*`) count as slots; separators do not.
pub fn masked_capacity(mask: &str) -> u32 {
    let count = mask
        .chars()
        .filter(|ch| matches!(ch, 'X' | 'x' | '9' | 'A' | 'a' | '#' | '*'))
        .count();
    count.max(1) as u32
}

/// Maximum number of rating stars (`max=1..=10`, default 5).
pub fn rating_max(node: &Node) -> usize {
    node.compile_props().u32("max").unwrap_or(5).clamp(1, 10) as usize
}

/// Parses a rating value clamped to `0..=max`.
pub fn rating_value(raw: Option<&str>, max: usize) -> usize {
    raw.and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .map(|value| value.round().clamp(0.0, max as f32) as usize)
        .unwrap_or(0)
}

/// Zero-based active carousel slide index clamped to the child count.
pub fn carousel_index(raw: Option<&str>, slides: usize) -> usize {
    if slides == 0 {
        return 0;
    }
    raw.and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(0)
        .min(slides - 1)
}

/// Whether an explicit `http://` / `https://` URL is safe to display as a
/// sandboxed WebView placeholder (never loaded natively).
pub fn is_safe_frame_url(raw: &str) -> bool {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    let rest = raw.split_once("://").map(|(_, rest)| rest).unwrap_or("");
    !rest.is_empty() && !rest.starts_with('/')
}

/// Whether a media source is allowed by the Video placeholder policy:
/// `http(s)://`, safe `data:video/` / `data:audio/`, or a relative path
/// (without scheme, protocol-relative prefix, traversal or control chars).
pub fn is_safe_media_url(raw: &str) -> bool {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = raw.split_once("://").map(|(_, rest)| rest).unwrap_or("");
        return !rest.is_empty() && !rest.starts_with('/');
    }
    if lower.starts_with("data:video/") || lower.starts_with("data:audio/") {
        return true;
    }
    if raw.starts_with("//") || raw.contains("://") || raw.contains(':') {
        return false;
    }
    if raw.contains('\\') || raw.split('/').any(|part| part == "..") {
        return false;
    }
    true
}

/// Checks a dropped/picked path against an Upload `accept=...` token list
/// (empty accepts everything; supports `.ext`, bare extensions and `type/*`).
pub fn upload_accepts(path: &std::path::Path, accept: &str) -> bool {
    let rules: Vec<&str> = accept
        .split(',')
        .map(str::trim)
        .filter(|rule| !rule.is_empty())
        .collect();
    if rules.is_empty() {
        return true;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    rules.iter().any(|rule| {
        let rule = rule.to_ascii_lowercase();
        if let Some(mime) = rule.strip_suffix("/*") {
            let kind = match extension.as_str() {
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => "image",
                "mp3" | "wav" | "ogg" | "flac" | "m4a" => "audio",
                "mp4" | "webm" | "mov" | "mkv" => "video",
                "txt" | "md" | "pdf" | "doc" | "docx" | "csv" | "json" | "rs" => "text",
                _ => "",
            };
            return kind == mime;
        }
        let pattern = rule.trim_start_matches('.');
        if pattern.contains('*') {
            let (prefix, suffix) = pattern.split_once('*').unwrap_or((pattern, ""));
            return file_name.starts_with(prefix) && file_name.ends_with(suffix);
        }
        if rule.starts_with('.') {
            extension == pattern
        } else {
            extension == pattern || file_name == rule
        }
    })
}

/// Parses Combobox options from `Options: A, B` in `description` or child rows.
pub(crate) fn combobox_options(node: &Node) -> Vec<String> {
    if let Some(list) = node
        .description
        .as_deref()
        .and_then(|raw| raw.strip_prefix("Options:"))
    {
        let options: Vec<String> = list
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect();
        if !options.is_empty() {
            return options;
        }
    }
    node.children
        .iter()
        .map(|child| {
            if !child.label.trim().is_empty() {
                child.label.clone()
            } else {
                child.value.clone().unwrap_or_default()
            }
        })
        .filter(|label| !label.is_empty())
        .collect()
}

/// Parses the Upload `accept=...` token list (empty accepts everything).
pub(crate) fn upload_accept(node: &Node) -> String {
    node.compile_props().get("accept").unwrap_or("").to_string()
}

/// Builds the positioned container element with its offsets, alignment, box
/// constraints and consumed [`CompiledStyle`] (callers append children/probe).
pub(crate) fn positioned_element(node: &Node, theme: &ResolvedTheme) -> Div {
    let compiled = resolve_node_style_with_overrides(theme, node, None);
    let spec = layout::positioned_spec(node);
    let mut element = div().flex().flex_col();
    if spec.has_offsets() {
        element = element.absolute();
        if let Some(top) = spec.top {
            element = match top {
                Dimension::Pixels(value) => element.top(px(value)),
                Dimension::Percent(fraction) => element.top(relative(fraction)),
            };
        }
        if let Some(right) = spec.right {
            element = match right {
                Dimension::Pixels(value) => element.right(px(value)),
                Dimension::Percent(fraction) => element.right(relative(fraction)),
            };
        }
        if let Some(bottom) = spec.bottom {
            element = match bottom {
                Dimension::Pixels(value) => element.bottom(px(value)),
                Dimension::Percent(fraction) => element.bottom(relative(fraction)),
            };
        }
        if let Some(left) = spec.left {
            element = match left {
                Dimension::Pixels(value) => element.left(px(value)),
                Dimension::Percent(fraction) => element.left(relative(fraction)),
            };
        }
    } else {
        element = match spec.align.items {
            Align::Start => element.self_start(),
            Align::Center => element.self_center(),
            Align::End => element.self_end(),
            Align::Stretch => element.self_stretch(),
        };
        element = match spec.align.justify {
            Align::Start | Align::Stretch => element.justify_start(),
            Align::Center => element.justify_center(),
            Align::End => element.justify_end(),
        };
    }
    let element = apply_box_constraints(element, node);
    apply_style(element, &compiled)
}

/// Renders `Positioned` alignment/offset wrapper around children.
pub(crate) fn positioned_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let children: Vec<AnyElement> = node.children.iter().map(render_child).collect();
    positioned_element(node, theme)
        .children(children)
        .into_any_element()
}

/// Renders a LoadingOverlay panel (spinner, title, detail, optional children).
pub(crate) fn loading_overlay_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let label = if node.label.trim().is_empty() {
        "Loading".to_string()
    } else {
        node.label.clone()
    };
    let mut panel = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.sm))
        .min_w(px(220.0))
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .shadow(theme.shadows.dialog.to_gpui())
        .p(px(theme.spacing.lg))
        .child(icons::icon_element(
            "refresh",
            20.0,
            theme.colors.ink_secondary.to_hsla(),
        ))
        .child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Title,
            theme.colors.ink,
        ));
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div()
                .max_w(px(320.0))
                .whitespace_normal()
                .child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        ));
    }
    if !node.children.is_empty() {
        let children: Vec<AnyElement> = node.children.iter().map(&mut *render_child).collect();
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.sm))
                .children(children),
        );
    }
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

/// Shared ExpansionTile header/body builder.
pub(crate) fn expansion_tile_with(
    node: &Node,
    theme: &ResolvedTheme,
    expanded: bool,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
    header_click: Option<AppActionCallback>,
) -> AnyElement {
    let chevron = if expanded { "▾" } else { "▸" };
    let mut header_base = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .rounded(px(theme.radii.md))
        .child(styled_text(
            div().child(SharedString::from(chevron)),
            theme,
            TypeScale::Label,
            theme.colors.ink_muted,
        ))
        .child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        header_base = header_base.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let header: AnyElement = if let Some(click) = header_click {
        header_base
            .id(format!("{}::header", node.id))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.hover.to_gpui()))
            .on_click(move |_, _, cx| click(cx))
            .into_any_element()
    } else {
        header_base.into_any_element()
    };
    let compiled = theme.resolve_style(node);
    let mut column = div()
        .flex()
        .flex_col()
        .w_full()
        .overflow_hidden()
        .child(header);
    if expanded && !node.children.is_empty() {
        let children: Vec<AnyElement> = node.children.iter().map(render_child).collect();
        column = column.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .px(px(theme.spacing.sm))
                .pb(px(theme.spacing.sm))
                .children(children),
        );
    }
    // ExpansionTile consumes its full compiled style directly (role defaults,
    // variants, explicit NodeStyle and state overlays) instead of receiving an
    // extra fallback wrapper, which previously double-painted background,
    // border, radius and padding around this already-structured block.
    apply_style(column, &compiled).into_any_element()
}

/// Breadcrumb row with separators; last crumb is the current page.
pub(crate) fn breadcrumb_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(theme.spacing.xs))
        .w_full();
    let last_index = node.children.len().saturating_sub(1);
    for (index, child) in node.children.iter().enumerate() {
        if index > 0 {
            row = row.child(styled_text(
                div().child(SharedString::from("›")),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ));
        }
        let rendered = render_child(child);
        if index == last_index {
            row = row.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .px(px(2.0))
                    .rounded(px(theme.radii.sm))
                    .child(rendered),
            );
        } else {
            row = row.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .opacity(0.82)
                    .child(rendered),
            );
        }
    }
    apply_box_constraints(row, node).into_any_element()
}

/// Stepper list with numbered circles; selected child is current.
pub(crate) fn stepper_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let selected_index = node
        .children
        .iter()
        .position(|child| child.state.selected)
        .or_else(|| {
            node.value
                .as_deref()
                .and_then(|value| value.trim().parse::<usize>().ok())
                .map(|index| index.saturating_sub(1))
        })
        .unwrap_or(0);
    let vertical = node.compile_props().has_flag("vertical");
    let mut container = div().flex().gap(px(theme.spacing.md));
    container = if vertical {
        container.flex_col().items_start()
    } else {
        container.flex_row().items_start().w_full()
    };
    for (index, child) in node.children.iter().enumerate() {
        let current = index == selected_index;
        let done = index < selected_index;
        let circle_color = if current {
            theme.colors.btn_bg
        } else if done {
            theme.colors.accent_dot
        } else {
            theme.colors.subtle
        };
        let circle_fg = if current || done {
            theme.colors.btn_ink
        } else {
            theme.colors.ink_muted
        };
        let marker = styled_text(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.0))
                .rounded_full()
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .bg(circle_color.to_gpui())
                .child(SharedString::from(if done {
                    "✓".to_string()
                } else {
                    (index + 1).to_string()
                })),
            theme,
            TypeScale::Caption,
            circle_fg,
        );
        let mut step = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .child(marker);
        if !child.label.is_empty() {
            step = step.child(styled_text(
                div().child(SharedString::from(child.label.clone())),
                theme,
                if current {
                    TypeScale::Label
                } else {
                    TypeScale::Small
                },
                if current {
                    theme.colors.ink
                } else {
                    theme.colors.ink_secondary
                },
            ));
        }
        if let Some(description) = child.description.as_deref().filter(|d| !d.is_empty()) {
            step = step.child(styled_text(
                div().child(SharedString::from(description.to_string())),
                theme,
                TypeScale::Caption,
                theme.colors.ink_muted,
            ));
        }
        let nested: Vec<AnyElement> = child.children.iter().map(&mut *render_child).collect();
        if !nested.is_empty() {
            step = step.child(div().flex().flex_col().children(nested));
        }
        container = container.child(step);
    }
    apply_box_constraints(container, node).into_any_element()
}

/// Timeline entries with a vertical rail and dots.
pub(crate) fn timeline_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let mut column = div().flex().flex_col().gap(px(theme.spacing.sm)).w_full();
    if !node.label.trim().is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    for (index, child) in node.children.iter().enumerate() {
        let is_last = index + 1 == node.children.len();
        let mut rail = div().flex().flex_col().items_center().w(px(16.0)).child(
            div()
                .size(px(8.0))
                .rounded_full()
                .bg(if child.state.selected {
                    theme.colors.accent_dot.to_gpui()
                } else {
                    theme.colors.strong.to_gpui()
                }),
        );
        if !is_last {
            rail = rail.child(
                div()
                    .w(px(1.0))
                    .flex_1()
                    .min_h(px(18.0))
                    .bg(theme.colors.hairline.to_gpui()),
            );
        }
        let entry = render_child(child);
        column = column.child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(theme.spacing.sm))
                .w_full()
                .child(rail)
                .child(div().flex_1().min_w(px(0.0)).child(entry)),
        );
    }
    apply_box_constraints(column, node).into_any_element()
}

/// Renders the shared Chip/Tag-like pill content (without click wiring).
pub(crate) fn chip_content(node: &Node, theme: &ResolvedTheme, children: Vec<AnyElement>) -> Div {
    let tokens = node.compile_props();
    let selected = node.state.selected;
    let dismissible =
        node.role == Role::Chip && (tokens.has_flag("input") || tokens.has_flag("dismissible"));
    let (bg, fg, border) = if selected {
        (
            theme.colors.btn_bg,
            theme.colors.btn_ink,
            theme.colors.btn_bg,
        )
    } else {
        (
            theme.colors.subtle,
            theme.colors.ink_secondary,
            theme.colors.hairline,
        )
    };
    let mut element = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .rounded(px(999.0))
        .border_1()
        .border_color(border.to_hsla())
        .bg(bg.to_gpui())
        .px(px(theme.spacing.sm))
        .py(px(2.0));
    if !node.label.is_empty() {
        element = element.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Caption,
            fg,
        ));
    }
    if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
        element = element.child(styled_text(
            div().child(SharedString::from(value.to_string())),
            theme,
            TypeScale::Caption,
            fg,
        ));
    }
    if !children.is_empty() {
        element = element.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .children(children),
        );
    }
    if dismissible {
        element = element.child(styled_text(
            div().px(px(2.0)).child(SharedString::from("×")),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    element
}

pub(crate) fn app_bar_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let children: Vec<AnyElement> = node.children.iter().map(render_child).collect();
    let label = if node.label.trim().is_empty() {
        "App".to_string()
    } else {
        node.label.clone()
    };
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
            .child(styled_text(
                div().flex_1().child(SharedString::from(label)),
                theme,
                TypeScale::Title,
                theme.colors.ink,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.xs))
                    .children(children),
            ),
        node,
    )
    .into_any_element()
}

pub(crate) fn navigation_bar_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let mut bar = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .bg(theme.colors.canvas.to_gpui())
        .border_t_1()
        .border_color(theme.colors.hairline.to_hsla());
    for child in &node.children {
        let selected = child.state.selected;
        let rendered = render_child(child);
        let mut item = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .rounded(px(theme.radii.md))
            .px(px(theme.spacing.sm))
            .py(px(5.0))
            .child(rendered);
        if selected {
            item = item
                .bg(theme.colors.accent_soft.to_gpui())
                .border_b_2()
                .border_color(theme.colors.accent_dot.to_hsla());
        }
        bar = bar.child(item);
    }
    apply_box_constraints(bar, node).into_any_element()
}

pub(crate) fn navigation_rail_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let mut rail = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.xs))
        .w(px(72.0))
        .py(px(theme.spacing.sm))
        .px(px(6.0))
        .bg(theme.colors.canvas.to_gpui())
        .border_r_1()
        .border_color(theme.colors.hairline.to_hsla());
    for child in &node.children {
        let selected = child.state.selected;
        let rendered = render_child(child);
        let mut item = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .w_full()
            .rounded(px(theme.radii.md))
            .py(px(6.0))
            .child(rendered);
        if selected {
            item = item.bg(theme.colors.accent_soft.to_gpui());
        }
        rail = rail.child(item);
    }
    apply_box_constraints(rail, node).into_any_element()
}

pub(crate) fn navigation_drawer_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    let mut drawer = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w(px(240.0))
        .h_full()
        .p(px(theme.spacing.sm))
        .bg(theme.colors.canvas.to_gpui())
        .border_r_1()
        .border_color(theme.colors.hairline.to_hsla());
    if !node.label.trim().is_empty() {
        drawer = drawer.child(styled_text(
            div()
                .px(px(theme.spacing.xs))
                .py(px(theme.spacing.xs))
                .child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    for child in &node.children {
        let selected = child.state.selected;
        let rendered = render_child(child);
        let mut item = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .rounded(px(theme.radii.md))
            .px(px(theme.spacing.sm))
            .py(px(5.0))
            .child(rendered);
        if selected {
            item = item.bg(theme.colors.accent_soft.to_gpui());
        }
        drawer = drawer.child(item);
    }
    apply_box_constraints(drawer, node).into_any_element()
}

pub(crate) fn scaffold_with(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
) -> AnyElement {
    scaffold_with_probe(node, theme, render_child, None)
}

pub(crate) fn scaffold_with_probe(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
    probe: Option<AnyElement>,
) -> AnyElement {
    let compiled = resolve_node_style_with_overrides(
        theme,
        node,
        layout::description_style_overrides(node).as_ref(),
    );
    let children: Vec<AnyElement> = node.children.iter().map(render_child).collect();
    let element = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(theme.colors.canvas.to_gpui())
        .children(children);
    let element = match probe {
        Some(probe) => element.child(probe),
        None => element,
    };
    let element = apply_box_constraints(element, node);
    apply_style(element, &compiled).into_any_element()
}

pub(crate) fn statistic_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.md));
    if !node.label.trim().is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let value = node
        .value
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "-".to_string());
    column = column.child(styled_text(
        div().child(SharedString::from(value)),
        theme,
        TypeScale::Heading,
        theme.colors.ink,
    ));
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        column = column.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_secondary,
        ));
    }
    apply_box_constraints(column, node).into_any_element()
}

pub(crate) fn chart_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let values = chart_values(node);
    let line = node.compile_props().has_flag("line");
    let width = 320.0f32;
    let height = 120.0f32;
    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .max_w(px(width + 8.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.sm));
    if !node.label.trim().is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    if values.is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from("No data")),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    } else if line {
        let svg = chart_line_svg(&values, width, height);
        column = column.child(
            gpui::svg()
                .data(svg.as_bytes())
                .w(px(width))
                .h(px(height))
                .text_color(theme.colors.accent_dot.to_hsla()),
        );
    } else {
        let fractions = chart_fractions(&values);
        let mut bars = div()
            .flex()
            .flex_row()
            .items_end()
            .gap(px(4.0))
            .h(px(height))
            .w(px(width))
            .px(px(2.0));
        for (index, fraction) in fractions.iter().enumerate() {
            let mut bar = div()
                .flex_1()
                .min_w(px(4.0))
                .h(relative(fraction.max(0.02)))
                .rounded_t(px(theme.radii.sm))
                .bg(if index + 1 == fractions.len() {
                    theme.colors.accent_dot.to_gpui()
                } else {
                    theme.colors.btn_bg.to_gpui()
                });
            bar = bar.child(
                div()
                    .absolute()
                    .bottom(px(-16.0))
                    .left(px(0.0))
                    .child(SharedString::from(format!("{}", values[index]))),
            );
            bars = bars.child(
                div()
                    .relative()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .h_full()
                    .child(bar),
            );
        }
        column = column.child(bars);
    }
    if !node.children.is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(
                node.children
                    .iter()
                    .map(join_label_value)
                    .collect::<Vec<_>>()
                    .join(" "),
            )),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    apply_box_constraints(column, node).into_any_element()
}

pub(crate) fn heatmap_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let (cols, levels) = heatmap_spec(node);
    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.sm));
    if !node.label.trim().is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    if levels.is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from("No data")),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    } else {
        let cols = cols.max(1);
        let mut grid = div().flex().flex_col().gap(px(3.0));
        for row in levels.chunks(cols) {
            let mut row_el = div().flex().flex_row().gap(px(3.0));
            for level in row {
                let color = match level {
                    0 => theme.colors.subtle,
                    1 => theme.colors.accent_soft,
                    2 => theme.colors.accent_dot.with_alpha(0.45),
                    3 => theme.colors.accent_dot.with_alpha(0.72),
                    _ => theme.colors.accent_dot,
                };
                row_el = row_el.child(
                    div()
                        .size(px(16.0))
                        .rounded(px(theme.radii.sm))
                        .border_1()
                        .border_color(theme.colors.hairline.to_hsla())
                        .bg(color.to_gpui()),
                );
            }
            grid = grid.child(row_el);
        }
        column = column.child(grid);
    }
    apply_box_constraints(column, node).into_any_element()
}

pub(crate) fn map_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let mut panel = div()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_h(px(140.0))
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_dashed()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .p(px(theme.spacing.lg))
        .child(styled_text(
            div().child(SharedString::from("◉")),
            theme,
            TypeScale::Heading,
            theme.colors.accent_dot,
        ))
        .child(styled_text(
            div().child(SharedString::from(if node.label.is_empty() {
                "Map".to_string()
            } else {
                node.label.clone()
            })),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
        panel = panel.child(styled_text(
            div().child(SharedString::from(value.to_string())),
            theme,
            TypeScale::Mono,
            theme.colors.ink_secondary,
        ));
    }
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div()
                .max_w(px(360.0))
                .whitespace_normal()
                .child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    apply_box_constraints(panel, node).into_any_element()
}

pub(crate) fn webview_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let source = node.value.as_deref().unwrap_or("").trim();
    let allowed = is_safe_frame_url(source);
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_h(px(120.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .p(px(theme.spacing.md))
        .child(styled_text(
            div().child(SharedString::from(if node.label.is_empty() {
                "WebView (sandboxed)".to_string()
            } else {
                node.label.clone()
            })),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if allowed {
        panel = panel.child(styled_text(
            div().child(SharedString::from(source.to_string())),
            theme,
            TypeScale::Mono,
            theme.colors.ink_secondary,
        ));
        panel = panel.child(styled_text(
            div().child(SharedString::from(
                "Sandboxed placeholder — native renderer never loads network frames",
            )),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    } else {
        panel = panel.child(styled_text(
            div().child(SharedString::from(
                "Blocked: only explicit http(s) URLs are allowed",
            )),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    apply_box_constraints(panel, node).into_any_element()
}

pub(crate) fn video_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let source = node.value.as_deref().unwrap_or("").trim();
    let allowed = is_safe_media_url(source);
    let mut panel = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_h(px(150.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.video_canvas.to_gpui())
        .p(px(theme.spacing.md))
        .child(styled_text(
            div().child(SharedString::from("▶")),
            theme,
            TypeScale::Heading,
            theme.colors.ink,
        ))
        .child(styled_text(
            div().child(SharedString::from(if node.label.is_empty() {
                "Video".to_string()
            } else {
                node.label.clone()
            })),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if allowed {
        panel = panel.child(styled_text(
            div()
                .max_w(px(420.0))
                .truncate()
                .child(SharedString::from(source.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_secondary,
        ));
        panel = panel.child(styled_text(
            div().child(SharedString::from(
                "Placeholder — playback is not loaded by the safe native renderer",
            )),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    } else {
        panel = panel.child(styled_text(
            div().child(SharedString::from(
                "Blocked: unsafe or missing media source",
            )),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    apply_box_constraints(panel, node).into_any_element()
}

pub(crate) fn canvas_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let spec = layout::box_spec(node);
    let width = spec.width.unwrap_or(Dimension::Pixels(240.0));
    let height = spec.height.unwrap_or(Dimension::Pixels(140.0));
    let mut panel = div()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme.radii.md))
        .border_1()
        .border_dashed()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .p(px(theme.spacing.sm));
    panel = match width {
        Dimension::Pixels(value) => panel.w(px(value)),
        Dimension::Percent(fraction) => panel.w(relative(fraction)),
    };
    panel = match height {
        Dimension::Pixels(value) => panel.h(px(value)),
        Dimension::Percent(fraction) => panel.h(relative(fraction)),
    };
    panel = panel.child(styled_text(
        div().child(SharedString::from(if node.label.is_empty() {
            "Canvas".to_string()
        } else {
            node.label.clone()
        })),
        theme,
        TypeScale::Label,
        theme.colors.ink_secondary,
    ));
    apply_box_constraints(panel, node).into_any_element()
}

pub(crate) fn refresh_indicator_element(node: &Node, theme: &ResolvedTheme) -> AnyElement {
    let label = if node.label.trim().is_empty() {
        "Refreshing…".to_string()
    } else {
        node.label.clone()
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .child(icons::icon_element(
            "refresh",
            14.0,
            theme.colors.ink_secondary.to_hsla(),
        ))
        .child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_secondary,
        ))
        .into_any_element()
}

// ---- Static renderers -------------------------------------------------------

fn attach_static_click(
    element: gpui::Stateful<Div>,
    node: &Node,
    ctx: &RenderContext<'_>,
    preferred: &[trel_core::Action],
) -> gpui::Stateful<Div> {
    let Some(callback) = ctx.on_action else {
        return element;
    };
    if !node.state.enabled {
        return element.opacity(0.55);
    }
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

pub(crate) fn render_scrollbar(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let horizontal = node.compile_props().has_flag("horizontal");
    let ratio = layout::scrollbar_ratio(node);
    let thumb = if horizontal {
        div()
            .h_full()
            .w(relative(0.36))
            .ml(relative(ratio.clamp(0.0, 0.64)))
            .rounded_full()
            .bg(theme.colors.strong.to_gpui())
    } else {
        div()
            .w_full()
            .h(relative(0.36))
            .mt(relative(ratio.clamp(0.0, 0.64)))
            .rounded_full()
            .bg(theme.colors.strong.to_gpui())
    };
    let track_id = format!("{}::track", node.id);
    let track = if horizontal {
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(80.0))
            .h(px(10.0))
            .rounded_full()
            .bg(theme.colors.subtle.to_gpui())
            .id(track_id)
            .child(thumb)
    } else {
        div()
            .flex()
            .flex_col()
            .w(px(10.0))
            .h(px(160.0))
            .rounded_full()
            .bg(theme.colors.subtle.to_gpui())
            .id(track_id)
            .child(thumb)
    };
    let track = attach_static_click(
        track,
        node,
        ctx,
        &[
            trel_core::Action::SetValue,
            trel_core::Action::Drag,
            trel_core::Action::Click,
        ],
    );
    if node.children.is_empty() {
        return track.into_any_element();
    }
    let content: Vec<AnyElement> = node.children.iter().map(|c| render_node(c, ctx)).collect();
    div()
        .flex()
        .flex_row()
        .gap(px(theme.spacing.xs))
        .w_full()
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .children(content),
        )
        .child(track)
        .into_any_element()
}

pub(crate) fn render_positioned(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    positioned_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_loading_overlay(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    loading_overlay_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_expansion_tile(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let expanded = node.state.expanded == Some(true);
    expansion_tile_with(
        node,
        ctx.theme,
        expanded,
        &mut |child| render_node(child, ctx),
        None,
    )
}

pub(crate) fn render_breadcrumb(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    breadcrumb_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn tree_view_static(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    fn render_items(
        items: &[Node],
        depth: usize,
        theme: &ResolvedTheme,
        ctx: &RenderContext<'_>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for child in items {
            if child.role == Role::ListItem {
                let has_children = !child.children.is_empty();
                let open = child.state.expanded != Some(false);
                let mut row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.xs))
                    .w_full()
                    .pl(px(depth as f32 * 14.0))
                    .px(px(theme.spacing.xs))
                    .py(px(4.0))
                    .rounded(px(theme.radii.sm));
                if child.state.selected {
                    row = row.bg(theme.colors.accent_soft.to_gpui());
                }
                if has_children {
                    row = row.child(styled_text(
                        div().child(SharedString::from(if open { "▾" } else { "▸" })),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    ));
                }
                let text = join_label_value(child);
                row = row.child(styled_text(
                    div().child(SharedString::from(text)),
                    theme,
                    TypeScale::Small,
                    theme.colors.ink,
                ));
                out.push(row.into_any_element());
                if has_children && open {
                    out.extend(render_items(&child.children, depth + 1, theme, ctx));
                }
            } else {
                out.push(
                    div()
                        .pl(px(depth as f32 * 14.0))
                        .child(render_node(child, ctx))
                        .into_any_element(),
                );
            }
        }
        out
    }
    let items = render_items(&node.children, 0, theme, ctx);
    apply_box_constraints(
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .w_full()
            .children(items),
        node,
    )
    .into_any_element()
}

pub(crate) fn render_stepper(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    stepper_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_chip(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let children: Vec<AnyElement> = node.children.iter().map(|c| render_node(c, ctx)).collect();
    let element = chip_content(node, ctx.theme, children);
    let stateful = attach_static_click(
        element.id(node.id.clone()),
        node,
        ctx,
        &[trel_core::Action::Click, trel_core::Action::Select],
    );
    stateful.into_any_element()
}

pub(crate) fn render_upload(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    upload_panel(node, ctx.theme, &mut |child| render_node(child, ctx), None)
}

pub(crate) fn upload_panel(
    node: &Node,
    theme: &ResolvedTheme,
    render_child: &mut dyn FnMut(&Node) -> AnyElement,
    on_pick: Option<AppActionCallback>,
) -> AnyElement {
    let drop_active = node.state.drop_target;
    let mut panel = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_h(px(120.0))
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_dashed()
        .border_color(if drop_active {
            theme.colors.accent_dot.to_hsla()
        } else {
            theme.colors.hairline.to_hsla()
        })
        .bg(if drop_active {
            theme.colors.accent_soft.to_gpui()
        } else {
            theme.colors.subtle.to_gpui()
        })
        .p(px(theme.spacing.lg))
        .child(icons::icon_element(
            "plus",
            18.0,
            theme.colors.ink_secondary.to_hsla(),
        ))
        .child(styled_text(
            div().child(SharedString::from(if node.label.is_empty() {
                "Upload files".to_string()
            } else {
                node.label.clone()
            })),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let mut choose = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .px(px(theme.spacing.sm))
        .py(px(4.0))
        .id(format!("{}::choose", node.id))
        .child(styled_text(
            div().child(SharedString::from("Choose files…")),
            theme,
            TypeScale::Small,
            theme.colors.ink,
        ));
    if !node.state.enabled {
        choose = choose.opacity(0.55);
    } else if let Some(on_pick) = on_pick {
        choose = choose
            .cursor_pointer()
            .on_click(move |_, _, cx| on_pick(cx));
    }
    panel = panel.child(choose);
    if !node.children.is_empty() {
        let children: Vec<AnyElement> = node.children.iter().map(render_child).collect();
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.xs))
                .children(children),
        );
    }
    apply_box_constraints(panel, node).into_any_element()
}

pub(crate) fn render_color_picker(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let (hex, color) = color_picker_swatch(node);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full();
    if !node.label.trim().is_empty() {
        row = row.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    row = row
        .child(
            div()
                .size(px(28.0))
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .bg(color.to_gpui()),
        )
        .child(styled_text(
            div().child(SharedString::from(hex)),
            theme,
            TypeScale::Mono,
            theme.colors.ink_secondary,
        ));
    let stateful = attach_static_click(
        row.id(node.id.clone()),
        node,
        ctx,
        &[trel_core::Action::SetValue, trel_core::Action::Click],
    );
    apply_box_constraints(stateful, node).into_any_element()
}

pub(crate) fn render_rating(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let max = rating_max(node);
    let value = rating_value(node.value.as_deref(), max);
    let mut row = div().flex().flex_row().items_center().gap(px(2.0));
    for index in 0..max {
        let filled = index < value;
        row = row.child(styled_text(
            div().child(SharedString::from(if filled { "★" } else { "☆" })),
            theme,
            TypeScale::Title,
            if filled {
                theme.colors.accent_dot
            } else {
                theme.colors.ink_muted
            },
        ));
    }
    if !node.label.trim().is_empty() {
        row = row.child(styled_text(
            div()
                .ml(px(theme.spacing.xs))
                .child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_secondary,
        ));
    }
    let stateful = attach_static_click(
        row.id(node.id.clone()),
        node,
        ctx,
        &[trel_core::Action::SetValue, trel_core::Action::Click],
    );
    apply_box_constraints(stateful, node).into_any_element()
}

pub(crate) fn render_tag_input(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let value = node.value.clone().unwrap_or_default();
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0))
        .w_full()
        .min_h(px(34.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui());
    let tags: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .collect();
    for tag in &tags {
        row = row.child(chip_content(
            &Node::new("tag", Role::Tag, *tag),
            theme,
            Vec::new(),
        ));
    }
    let placeholder = if node.description.as_deref().unwrap_or("").trim().is_empty() {
        "Add tag…"
    } else {
        node.description.as_deref().unwrap_or("")
    };
    if tags.is_empty() {
        row = row.child(styled_text(
            div().child(SharedString::from(placeholder.to_string())),
            theme,
            TypeScale::Body,
            theme.colors.ink_muted,
        ));
    }
    let stateful = attach_static_click(
        row.id(node.id.clone()),
        node,
        ctx,
        &[trel_core::Action::SetText, trel_core::Action::Click],
    );
    apply_box_constraints(stateful, node).into_any_element()
}

pub(crate) fn render_masked_input(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mask = masked_mask(node);
    let value = node.value.clone().unwrap_or_default();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if !node.label.is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    let content = if value.is_empty() { mask } else { value };
    let input = div()
        .flex()
        .items_center()
        .w_full()
        .min_h(px(34.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .child(styled_text(
            div().truncate().child(SharedString::from(content)),
            theme,
            TypeScale::Mono,
            theme.colors.ink,
        ));
    let stateful = attach_static_click(
        input.id(node.id.clone()),
        node,
        ctx,
        &[trel_core::Action::SetText, trel_core::Action::Click],
    );
    column.child(stateful).into_any_element()
}

pub(crate) fn render_otp_input(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let length = otp_length(node);
    let value = node.value.clone().unwrap_or_default();
    let chars: Vec<char> = value.chars().collect();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs));
    if !node.label.is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    let mut row = div().flex().flex_row().items_center().gap(px(6.0));
    for index in 0..length {
        let ch = chars.get(index).copied().unwrap_or(' ');
        row = row.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .bg(theme.colors.canvas.to_gpui())
                .child(styled_text(
                    div().child(SharedString::from(ch.to_string())),
                    theme,
                    TypeScale::Label,
                    theme.colors.ink,
                )),
        );
    }
    let stateful = attach_static_click(
        row.id(node.id.clone()),
        node,
        ctx,
        &[trel_core::Action::SetText, trel_core::Action::Click],
    );
    column.child(stateful).into_any_element()
}

pub(crate) fn render_timeline(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    timeline_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn carousel_element(
    node: &Node,
    ctx: &RenderContext<'_>,
    slides: Vec<AnyElement>,
) -> AnyElement {
    let theme = ctx.theme;
    let count = node.children.len();
    let active = carousel_index(node.value.as_deref(), count);
    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.sm));
    if !node.label.trim().is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    if let Some(slide) = slides.into_iter().nth(active) {
        column = column.child(div().w_full().min_h(px(80.0)).child(slide));
    } else {
        column = column.child(styled_text(
            div().child(SharedString::from("No slides")),
            theme,
            TypeScale::Small,
            theme.colors.ink_muted,
        ));
    }
    let mut controls = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full();
    let mut dots = div().flex().flex_row().items_center().gap(px(4.0));
    for index in 0..count.max(1) {
        dots = dots.child(
            div()
                .size(px(if index == active { 8.0 } else { 6.0 }))
                .rounded_full()
                .bg(if index == active {
                    theme.colors.accent_dot.to_gpui()
                } else {
                    theme.colors.strong.to_gpui()
                }),
        );
    }
    controls = controls
        .child(styled_text(
            div().child(SharedString::from("‹")),
            theme,
            TypeScale::Title,
            theme.colors.ink_secondary,
        ))
        .child(dots)
        .child(styled_text(
            div().child(SharedString::from("›")),
            theme,
            TypeScale::Title,
            theme.colors.ink_secondary,
        ));
    let _ = ctx;
    column.child(controls).into_any_element()
}

pub(crate) fn render_carousel(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let slides: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node(child, ctx))
        .collect();
    let inner = carousel_element(node, ctx, slides);
    let stateful = attach_static_click(
        div().id(node.id.clone()).child(inner),
        node,
        ctx,
        &[trel_core::Action::SetValue, trel_core::Action::Click],
    );
    stateful.into_any_element()
}

pub(crate) fn render_statistic(node: &Node, _ctx: &RenderContext<'_>) -> AnyElement {
    statistic_element(node, _ctx.theme)
}

pub(crate) fn render_chart(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    chart_element(node, ctx.theme)
}

pub(crate) fn render_heatmap(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    heatmap_element(node, ctx.theme)
}

pub(crate) fn render_refresh_indicator(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    refresh_indicator_element(node, ctx.theme)
}

pub(crate) fn render_app_bar(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    app_bar_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_navigation_bar(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    navigation_bar_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_navigation_rail(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    navigation_rail_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_navigation_drawer(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    navigation_drawer_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_scaffold(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    scaffold_with(node, ctx.theme, &mut |child| render_node(child, ctx))
}

pub(crate) fn render_map(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    map_element(node, ctx.theme)
}

pub(crate) fn render_webview(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    webview_element(node, ctx.theme)
}

pub(crate) fn render_video(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    video_element(node, ctx.theme)
}

pub(crate) fn render_canvas(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    canvas_element(node, ctx.theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_series_scale_and_line_proxy() {
        assert_eq!(csv_numbers("1, 2.5, nope, -3"), vec![1.0, 2.5, -3.0]);
        assert_eq!(chart_fractions(&[1.0, 2.0, 4.0]), vec![0.25, 0.5, 1.0]);
        assert_eq!(chart_fractions(&[0.0, -1.0]), vec![0.0, 0.0]);
        let svg = chart_line_svg(&[1.0, 3.0, 2.0], 100.0, 50.0);
        assert!(svg.contains("<polyline points=\""));
        assert!(svg.contains("4.0,32.0"));
        assert!(svg.contains("96.0,18.0"));
        assert!(chart_line_svg(&[], 10.0, 10.0).contains("<svg"));
    }

    #[test]
    fn heatmap_levels_round_clamp_and_default_cols() {
        let (cols, levels) = heatmap_levels(Some("0, 1.2, 2.6, 9, -2"), None);
        assert_eq!(cols, 7);
        assert_eq!(levels, vec![0, 1, 3, 4, 0]);
        let (cols, _) = heatmap_levels(None, Some(99));
        assert_eq!(cols, 52);
        let (cols, _) = heatmap_levels(None, Some(0));
        assert_eq!(cols, 1);
    }

    #[test]
    fn color_otp_mask_rating_and_carousel_descriptors() {
        assert_eq!(color_picker_value(Some("#ABCDEF")), "#abcdef");
        assert_eq!(color_picker_value(Some("not-a-color")), "#171717");
        assert_eq!(color_picker_value(None), "#171717");

        let otp = Node::new("o", Role::OtpInput, "Code").description("length=12");
        assert_eq!(otp_length(&otp), 10);
        let default_otp = Node::new("o", Role::OtpInput, "Code");
        assert_eq!(otp_length(&default_otp), 6);

        let masked = Node::new("m", Role::MaskedInput, "Phone");
        assert_eq!(masked_mask(&masked), "XXXX-XXXX");
        assert_eq!(masked_capacity(&masked_mask(&masked)), 8);
        let custom = Node::new("m", Role::MaskedInput, "Date").description("99/99");
        assert_eq!(masked_mask(&custom), "99/99");
        assert_eq!(masked_capacity("99/99"), 4);

        let rating = Node::new("r", Role::Rating, "Score").description("max=7");
        assert_eq!(rating_max(&rating), 7);
        assert_eq!(rating_value(Some("9"), 7), 7);
        assert_eq!(rating_value(Some("nope"), 7), 0);
        assert_eq!(carousel_index(Some("5"), 3), 2);
        assert_eq!(carousel_index(Some("-1"), 3), 0);
        assert_eq!(carousel_index(None, 0), 0);
    }

    #[test]
    fn webview_and_video_sources_follow_safe_placeholder_policy() {
        assert!(is_safe_frame_url("https://example.com/page"));
        assert!(is_safe_frame_url("http://localhost:3000"));
        assert!(!is_safe_frame_url("javascript:alert(1)"));
        assert!(!is_safe_frame_url("data:text/html,hi"));
        assert!(!is_safe_frame_url("https://"));
        assert!(!is_safe_frame_url("https://example.com/a b"));
        assert!(!is_safe_frame_url("//example.com"));
        assert!(!is_safe_frame_url(""));

        assert!(is_safe_media_url("https://example.com/a.mp4"));
        assert!(is_safe_media_url("assets/demo.mp4"));
        assert!(is_safe_media_url("data:video/mp4;base64,AAAA"));
        assert!(is_safe_media_url("data:audio/ogg;base64,AAAA"));
        assert!(!is_safe_media_url("file:///etc/passwd"));
        assert!(!is_safe_media_url("../secret.mp4"));
        assert!(!is_safe_media_url("//example.com/a.mp4"));
        assert!(!is_safe_media_url("javascript:alert(1)"));
        assert!(!is_safe_media_url("data:text/html,hi"));
        assert!(!is_safe_media_url(""));
    }

    #[test]
    fn upload_accept_rules_and_combobox_options() {
        use std::path::Path;
        assert!(upload_accepts(Path::new("C:/a/photo.PNG"), ".png,.jpg"));
        assert!(upload_accepts(Path::new("C:/a/photo.png"), "png"));
        assert!(upload_accepts(Path::new("C:/a/photo.png"), "image/*"));
        assert!(upload_accepts(Path::new("C:/a/photo.gif"), "image/*"));
        assert!(!upload_accepts(Path::new("C:/a/notes.txt"), "image/*"));
        assert!(upload_accepts(Path::new("C:/a/notes.txt"), ""));
        assert!(!upload_accepts(Path::new("C:/a/photo.png"), ".txt"));
        assert!(upload_accepts(Path::new("C:/a/type.d.ts"), "*.d.ts"));

        let combo = Node::new("c", Role::Combobox, "Status").description("Options: Open, Closed");
        assert_eq!(combobox_options(&combo), vec!["Open", "Closed"]);
        let child_combo =
            Node::new("c2", Role::Combobox, "Status").child(Node::new("c2/a", Role::Text, "Alpha"));
        assert_eq!(combobox_options(&child_combo), vec!["Alpha"]);
    }
}
