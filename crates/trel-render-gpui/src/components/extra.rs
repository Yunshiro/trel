//! Static renderers and shared helpers for additional native roles.

use gpui::{div, prelude::*, px, relative, AnyElement, Div, SharedString, Stateful};
use trel_core::{Action, Node, Role};

use crate::components::render::{
    preferred_action, render_children, render_node, styled_text, ActionEvent, RenderContext,
};
use crate::components::style::{
    apply_style, apply_text_style, background_color, border_color, border_width, foreground_color,
    uniform_radius,
};
use crate::icons;
use crate::layout;
use crate::text::TypeScale;
use crate::theme::ResolvedTheme;

pub(crate) fn render_banner(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let inverse = node.compile_props().has_flag("inverse");
    let (bg, fg, border) = if inverse {
        (
            theme.colors.btn_bg,
            theme.colors.btn_ink,
            theme.colors.btn_bg,
        )
    } else {
        (theme.colors.subtle, theme.colors.ink, theme.colors.hairline)
    };
    let marker = if node.state.busy {
        styled_text(
            div().child(SharedString::from("◌")),
            theme,
            TypeScale::Label,
            theme.colors.accent_dot,
        )
        .into_any_element()
    } else {
        icons::icon_element("info", 16.0, fg.to_hsla())
    };
    let mut column = div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(theme.spacing.sm))
        .w_full()
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(border.to_hsla())
        .bg(bg.to_gpui())
        .px(px(theme.spacing.md))
        .py(px(theme.spacing.sm))
        .child(marker);
    let mut body = div().flex().flex_col().gap(px(2.0)).flex_1();
    if !node.label.is_empty() {
        body = body.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            fg,
        ));
    }
    if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
        body = body.child(styled_text(
            div()
                .w_full()
                .whitespace_normal()
                .child(SharedString::from(value.to_string())),
            theme,
            TypeScale::Small,
            if inverse {
                theme.colors.inverse_muted
            } else {
                theme.colors.ink_secondary
            },
        ));
    }
    if !node.children.is_empty() {
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.sm))
                .children(render_children(node, ctx)),
        );
    }
    column = column.child(body);
    column.into_any_element()
}

pub(crate) fn render_empty(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut panel = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .py(px(theme.spacing.xxl))
        .px(px(theme.spacing.lg))
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_dashed()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui());
    if !node.label.is_empty() {
        panel = panel.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Title,
            theme.colors.ink,
        ));
    }
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div()
                .max_w(px(420.0))
                .whitespace_normal()
                .child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Small,
            theme.colors.ink_muted,
        ));
    }
    if !node.children.is_empty() {
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.sm))
                .children(render_children(node, ctx)),
        );
    }
    panel.into_any_element()
}

pub(crate) fn render_rich_text(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let source = node.value.clone().unwrap_or_else(|| node.label.clone());
    crate::rich::render_markdown_blocks(&source, ctx.theme)
}

pub(crate) fn code_viewer_lines(
    code: &str,
    language: &str,
    theme: &ResolvedTheme,
    diff: bool,
) -> Vec<AnyElement> {
    let mut lines = Vec::new();
    let highlighted = crate::syntax::highlight_code(code, language);
    let raw_lines: Vec<&str> = code.lines().collect();
    for (index, tokens) in highlighted.into_iter().enumerate() {
        let raw_line = raw_lines.get(index).copied().unwrap_or("");
        let line_color = if diff && raw_line.starts_with('+') {
            Some(theme.colors.accent_dot)
        } else if diff && raw_line.starts_with('-') {
            Some(theme.colors.ink_muted)
        } else {
            None
        };
        let mut row = div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full();
        row = row.child(styled_text(
            div()
                .min_w(px(28.0))
                .child(SharedString::from(format!("{}", index + 1))),
            theme,
            TypeScale::Mono,
            theme.colors.ink_muted,
        ));
        if let Some(color) = line_color {
            let mut element = div().child(SharedString::from(raw_line.to_string()));
            if raw_line.starts_with('-') {
                element = element.line_through();
            }
            row = row.child(styled_text(
                div().flex_1().overflow_hidden().child(element),
                theme,
                TypeScale::Mono,
                color,
            ));
        } else {
            row = row.child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .child(crate::syntax::render_code_line(&tokens, theme)),
            );
        }
        lines.push(row.into_any_element());
    }
    if lines.is_empty() {
        lines.push(
            styled_text(
                div().child(SharedString::from("")),
                theme,
                TypeScale::Mono,
                theme.colors.ink_muted,
            )
            .into_any_element(),
        );
    }
    lines
}

pub(crate) fn render_code_viewer(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let diff = tokens.has_flag("diff");
    let language = tokens.get("lang").map(str::to_string).unwrap_or_default();
    let code = node.value.clone().unwrap_or_else(|| node.label.clone());
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .p(px(theme.spacing.sm));
    if !language.is_empty() {
        panel = panel.child(styled_text(
            div().child(SharedString::from(language.clone())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let lines = code_viewer_lines(&code, &language, theme, diff);
    panel
        .child(div().flex().flex_col().w_full().children(lines))
        .into_any_element()
}

pub(crate) fn render_column_header(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let compiled = theme.resolve_style(node);
    if tokens.has_flag("hidden") {
        return div().into_any_element();
    }
    let width = layout::extent(node, "w", 32.0, 960.0);
    let mut cell = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .px(px(theme.spacing.sm))
        .py(px(6.0))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla());
    cell = match width {
        Some(width) => cell.w(px(width)).flex_shrink_0(),
        None => cell.flex_1(),
    };
    let mut label = node.label.clone();
    if let Some(sort) = node
        .value
        .as_deref()
        .filter(|v| *v == "asc" || *v == "desc")
    {
        label.push_str(if sort == "asc" { " ↑" } else { " ↓" });
    }
    cell = cell.child(apply_text_style(
        styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Label,
            foreground_color(&compiled, theme.colors.ink),
        ),
        &compiled,
    ));
    if !node.children.is_empty() {
        cell = cell.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
    }
    let cell = apply_style(cell, &compiled);
    let stateful = cell.id(node.id.clone()).bg(background_color(&compiled)
        .unwrap_or(theme.colors.subtle)
        .to_gpui());
    let stateful = attach_click_any(stateful, node, ctx, &[Action::Click, Action::Select]);
    stateful.into_any_element()
}

fn attach_click_any(
    element: Stateful<Div>,
    node: &Node,
    ctx: &RenderContext<'_>,
    preferred: &[Action],
) -> Stateful<Div> {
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

pub(crate) fn render_cell(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let text = node
        .value
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| node.label.clone());
    let mono = node
        .description
        .as_deref()
        .map(|d| d.contains("mono") || d.contains("num"))
        .unwrap_or(false);
    let mut cell = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_1()
        .min_w(px(24.0))
        .px(px(theme.spacing.sm))
        .py(px(6.0))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla());
    if let Some(bg) = background_color(&compiled) {
        cell = cell.bg(bg.to_gpui());
    } else if node.state.selected {
        cell = cell.bg(theme.colors.accent_soft.to_gpui());
    }
    let display = if text.is_empty() && mono {
        "—".to_string()
    } else {
        text
    };
    cell = cell.child(apply_text_style(
        styled_text(
            div().truncate().child(SharedString::from(display)),
            theme,
            if mono {
                TypeScale::Mono
            } else {
                TypeScale::Small
            },
            foreground_color(&compiled, theme.colors.ink),
        ),
        &compiled,
    ));
    if !node.children.is_empty() {
        cell = cell.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .children(render_children(node, ctx)),
        );
    }
    let cell = apply_style(cell, &compiled);
    attach_click_any(
        cell.id(node.id.clone()),
        node,
        ctx,
        &[Action::Click, Action::Select],
    )
    .into_any_element()
}

pub(crate) fn table_parts(node: &Node) -> (Vec<&Node>, Vec<&Node>) {
    let headers = node
        .children
        .iter()
        .filter(|child| child.role == Role::ColumnHeader)
        .collect();
    let rows = node
        .children
        .iter()
        .filter(|child| child.role != Role::ColumnHeader)
        .collect();
    (headers, rows)
}

pub(crate) fn slice_table_rows<'a>(node: &Node, rows: Vec<&'a Node>) -> Vec<&'a Node> {
    let table = node.compile_props().table_props();
    let Some(page_size) = table.page_size else {
        return rows;
    };
    let page_size = page_size.clamp(1, 500) as usize;
    let page = table.page.max(1) as usize;
    let start = (page - 1).saturating_mul(page_size);
    rows.into_iter().skip(start).take(page_size).collect()
}

pub(crate) fn render_table(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let (headers, rows) = table_parts(node);
    let rows = slice_table_rows(node, rows);
    let tokens = node.compile_props();
    let mut table = div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .bg(background_color(&compiled)
            .unwrap_or(theme.colors.canvas)
            .to_gpui())
        .overflow_hidden();
    if !headers.is_empty() {
        let header_nodes: Vec<AnyElement> = headers
            .into_iter()
            .map(|header| render_node(header, ctx))
            .collect();
        table = table.child(
            div()
                .flex()
                .flex_row()
                .w_full()
                .bg(theme.colors.subtle.to_gpui())
                .children(header_nodes),
        );
    }
    if rows.is_empty() {
        let empty = node
            .children
            .iter()
            .find(|child| child.role == Role::Status)
            .map(|status| status.label.clone())
            .unwrap_or_else(|| "No rows".to_string());
        table = table.child(styled_text(
            div()
                .w_full()
                .px(px(theme.spacing.sm))
                .py(px(theme.spacing.md))
                .child(SharedString::from(empty)),
            theme,
            TypeScale::Small,
            theme.colors.ink_muted,
        ));
    } else {
        let striped = tokens.table_props().striped;
        for (index, row) in rows.into_iter().enumerate() {
            let row_el = render_node(row, ctx);
            if striped && index % 2 == 1 {
                table = table.child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .bg(theme.colors.subtle.to_gpui())
                        .child(row_el),
                );
            } else {
                table = table.child(row_el);
            }
        }
    }
    apply_style(table, &compiled).into_any_element()
}

pub(crate) fn slider_parts(node: &Node) -> (f32, f32, f32, f32, String) {
    let slider = node.compile_props().slider_props();
    let min = slider.min as f32;
    let max = slider.max as f32;
    let step = slider.step as f32;
    let value = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(min)
        .clamp(min, max);
    (min, max, step, value, slider.suffix)
}

pub(crate) fn format_number(value: f32) -> String {
    if value.fract().abs() < 1.0e-4 {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub(crate) fn slider_display(_node: &Node, value: f32, suffix: &str) -> String {
    format!("{}{}", format_number(value), suffix)
}

pub(crate) fn slider_fraction(min: f32, max: f32, value: f32) -> f32 {
    if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub(crate) fn render_slider(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let (min, max, _step, value, suffix) = slider_parts(node);
    let fraction = slider_fraction(min, max, value);
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full();
    if !node.label.is_empty() {
        header = header.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    header = header.child(styled_text(
        div().child(SharedString::from(slider_display(node, value, &suffix))),
        theme,
        TypeScale::Caption,
        theme.colors.ink_muted,
    ));
    column = column.child(header);
    let track = div()
        .relative()
        .w_full()
        .h(px(18.0))
        .flex()
        .items_center()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .bg(theme.colors.spinner_track.to_gpui())
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(theme.colors.btn_bg.to_gpui()),
                ),
        )
        .child(
            div()
                .absolute()
                .left(relative(fraction))
                .size(px(14.0))
                .rounded_full()
                .border_1()
                .border_color(theme.colors.btn_bg.to_hsla())
                .bg(theme.colors.canvas.to_gpui()),
        );
    let _ = ctx;
    column.child(track).into_any_element()
}

pub(crate) fn multi_select_summary(node: &Node) -> String {
    let selected = node
        .children
        .iter()
        .filter(|child| child.state.checked.unwrap_or(child.state.selected))
        .count();
    if selected == 0 {
        node.value.clone().unwrap_or_else(|| "Select…".to_string())
    } else {
        format!("{selected} selected")
    }
}

pub(crate) fn render_multi_select(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let expanded = node.state.expanded == Some(true);
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if !node.label.is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    let trigger = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.sm))
        .min_h(px(34.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .child(styled_text(
            div()
                .flex_1()
                .truncate()
                .child(SharedString::from(multi_select_summary(node))),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        ))
        .child(icons::icon_element(
            if expanded {
                "chevron-up"
            } else {
                "chevron-down"
            },
            14.0,
            theme.colors.ink_muted.to_hsla(),
        ));
    let stateful = attach_click_any(
        trigger.id(node.id.clone()),
        node,
        ctx,
        &[Action::Select, Action::Click],
    );
    column = column.child(stateful);
    if expanded && !node.children.is_empty() {
        column = column.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(theme.spacing.xs))
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .children(render_children(node, ctx)),
        );
    }
    column.into_any_element()
}

pub(crate) fn render_segmented_button(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    if node.children.is_empty() {
        return crate::components::render::render_node(node, ctx);
    }
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node(child, ctx))
        .collect();
    div()
        .flex()
        .flex_row()
        .items_center()
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(2.0))
        .gap(px(2.0))
        .children(children)
        .into_any_element()
}

pub(crate) fn date_grid_rows(
    year: i32,
    month: u8,
    selected: Option<crate::calendar::CivilDate>,
    theme: &ResolvedTheme,
) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for week in crate::calendar::month_grid(year, month).chunks(7) {
        let mut row = div().flex().flex_row().w_full().gap(px(2.0));
        for cell in week {
            let mut day_box = div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(px(28.0))
                .rounded(px(theme.radii.sm));
            if let Some(date) = cell.date {
                let is_selected = selected == Some(date);
                if is_selected {
                    day_box = day_box.bg(theme.colors.btn_bg.to_gpui());
                }
                day_box = day_box.child(styled_text(
                    div().child(SharedString::from(date.day.to_string())),
                    theme,
                    TypeScale::Caption,
                    if is_selected {
                        theme.colors.btn_ink
                    } else {
                        theme.colors.ink
                    },
                ));
            }
            row = row.child(day_box);
        }
        rows.push(row.into_any_element());
    }
    rows
}

pub(crate) fn render_date_picker(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let (year, month) = crate::calendar::picker_month(node.value.as_deref(), tokens.get("month"));
    let selected = node
        .value
        .as_deref()
        .and_then(crate::calendar::CivilDate::parse);
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w(px(248.0))
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.sm));
    if !node.label.is_empty() {
        panel = panel.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    }
    panel = panel.child(styled_text(
        div().child(SharedString::from(format!("{year:04}-{month:02}"))),
        theme,
        TypeScale::Small,
        theme.colors.ink_secondary,
    ));
    let weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    let mut header = div().flex().flex_row().w_full();
    for day in weekdays {
        header = header.child(div().flex_1().flex().justify_center().child(styled_text(
            div().child(SharedString::from(day)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        )));
    }
    panel = panel.child(header);
    panel = panel.child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .w_full()
            .children(date_grid_rows(year, month, selected, theme)),
    );
    if !node.children.is_empty() {
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.xs))
                .children(render_children(node, ctx)),
        );
    }
    panel.into_any_element()
}

pub(crate) fn render_time_picker(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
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
    let mut input = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .min_h(px(34.0))
        .w(px(130.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .child(icons::icon_element(
            "clock",
            14.0,
            theme.colors.ink_muted.to_hsla(),
        ))
        .child(styled_text(
            div().flex_1().child(SharedString::from(value)),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        ));
    if let Some(step) = tokens.get("step") {
        input = input.child(styled_text(
            div().child(SharedString::from(format!("{step}s"))),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    let _ = ctx;
    column.child(input).into_any_element()
}

/// Visible page numbers for Pagination, with ellipses represented as `None`.
pub fn pagination_window(current: usize, pages: usize, width: usize) -> Vec<Option<usize>> {
    let pages = pages.max(1);
    let current = current.clamp(1, pages);
    if pages <= width.max(1) + 2 {
        return (1..=pages).map(Some).collect();
    }
    let width = width.max(3);
    let half = width / 2;
    let start = current.saturating_sub(half).max(1);
    let end = (start + width - 1).min(pages);
    let start = end.saturating_sub(width - 1).max(1);
    let mut out = Vec::new();
    if start > 1 {
        out.push(Some(1));
        if start > 2 {
            out.push(None);
        }
    }
    for page in start..=end {
        out.push(Some(page));
    }
    if end < pages {
        if end + 1 < pages {
            out.push(None);
        }
        out.push(Some(pages));
    }
    out
}

pub(crate) fn pagination_state(node: &Node) -> (usize, usize) {
    let props = node.compile_props();
    let pages = props.int("pages").unwrap_or(1).max(1) as usize;
    let current = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, pages);
    (current, pages)
}

pub(crate) fn pagination_button_el(
    id: String,
    label: &str,
    selected: bool,
    enabled: bool,
    node: &Node,
    ctx: &RenderContext<'_>,
    page: usize,
) -> AnyElement {
    let theme = ctx.theme;
    let mut button = div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(28.0))
        .h(px(28.0))
        .px(px(6.0))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(if selected {
            theme.colors.btn_bg.to_gpui()
        } else {
            theme.colors.canvas.to_gpui()
        })
        .child(styled_text(
            div().child(SharedString::from(label.to_string())),
            theme,
            TypeScale::Small,
            if selected {
                theme.colors.btn_ink
            } else {
                theme.colors.ink
            },
        ));
    if !node.state.enabled || !enabled {
        button = button.opacity(0.45);
    }
    let mut stateful = button.id(id);
    if node.state.enabled && enabled {
        if let Some(callback) = ctx.on_action {
            if let Some(action) = preferred_action(node, &[Action::SetValue, Action::Click]) {
                let event = ActionEvent {
                    node_id: node.id.clone(),
                    role: node.role,
                    action,
                    arg: None,
                };
                let callback = callback.clone();
                let value = page.to_string();
                stateful = stateful.cursor_pointer().on_click(move |_, _, _| {
                    callback(event.clone());
                    let _ = &value;
                });
            }
        }
    }
    stateful.into_any_element()
}

pub(crate) fn render_pagination(node: &Node, ctx: &RenderContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let (current, pages) = pagination_state(node);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(pagination_button_el(
            format!("{}::prev", node.id),
            "‹",
            false,
            current > 1,
            node,
            ctx,
            current.saturating_sub(1).max(1),
        ));
    for entry in pagination_window(current, pages, 5) {
        match entry {
            Some(page) => {
                row = row.child(pagination_button_el(
                    format!("{}::page::{page}", node.id),
                    &page.to_string(),
                    page == current,
                    true,
                    node,
                    ctx,
                    page,
                ))
            }
            None => {
                row = row.child(styled_text(
                    div().px(px(4.0)).child(SharedString::from("…")),
                    theme,
                    TypeScale::Caption,
                    theme.colors.ink_muted,
                ));
            }
        }
    }
    row = row.child(pagination_button_el(
        format!("{}::next", node.id),
        "›",
        false,
        current < pages,
        node,
        ctx,
        (current + 1).min(pages),
    ));
    row.into_any_element()
}

/// Shared circular progress ring SVG arc.
pub(crate) fn progress_ring_svg(fraction: f32) -> String {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let radius = 16.0;
    let circumference = 2.0 * std::f32::consts::PI * radius;
    let dash = circumference * fraction;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" fill="none" stroke='#000' stroke-width="4" stroke-linecap="round"><circle cx="20" cy="20" r="16" stroke-dasharray="{dash:.2} {circumference:.2}" transform="rotate(-90 20 20)"/></svg>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_window_keeps_edges_and_ellipses() {
        assert_eq!(
            pagination_window(1, 5, 5),
            vec![Some(1), Some(2), Some(3), Some(4), Some(5)]
        );
        let middle = pagination_window(10, 20, 5);
        assert_eq!(middle.first(), Some(&Some(1)));
        assert_eq!(middle.last(), Some(&Some(20)));
        assert!(middle.contains(&Some(10)));
        assert!(middle.contains(&None));
        let near_end = pagination_window(19, 20, 5);
        assert_eq!(near_end.last(), Some(&Some(20)));
        assert_eq!(pagination_window(1, 1, 5), vec![Some(1)]);
    }

    #[test]
    fn slider_parts_clamp_and_format() {
        let node = Node::new("s", Role::Slider, "Volume")
            .value("150")
            .description("min=0 max=100 step=5 suffix=%");
        let (min, max, step, value, suffix) = slider_parts(&node);
        assert_eq!((min, max, step, value), (0.0, 100.0, 5.0, 100.0));
        assert_eq!(suffix, "%");
        assert_eq!(format_number(12.5), "12.5");
        assert_eq!(format_number(12.0), "12");
        assert_eq!(slider_fraction(0.0, 100.0, 25.0), 0.25);
        let bad = Node::new("s", Role::Slider, "Bad").description("min=10 max=5");
        let (min, max, _step, value, _) = slider_parts(&bad);
        assert!(max > min);
        assert!((min..=max).contains(&value));
    }

    #[test]
    fn table_row_slicing_paginates() {
        let node = Node::new("t", Role::Table, "T").description("page=2 page-size=2");
        let rows: Vec<Node> = (0..5)
            .map(|i| Node::new(format!("r{i}"), Role::Row, "Row"))
            .collect();
        let refs: Vec<&Node> = rows.iter().collect();
        let sliced = slice_table_rows(&node, refs);
        assert_eq!(
            sliced.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r2", "r3"]
        );
        let unpaged = Node::new("t2", Role::Table, "T");
        let refs: Vec<&Node> = rows.iter().collect();
        assert_eq!(slice_table_rows(&unpaged, refs).len(), 5);
    }
}
