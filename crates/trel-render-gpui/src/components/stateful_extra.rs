//! Stateful renderers for advanced roles, virtualized lists/tables and controls.

use gpui::{
    div, prelude::*, px, relative, AnyElement, Bounds, Div, MouseButton, Pixels, ScrollDelta,
    SharedString,
};
use trel_core::{Action, Node, Role};

use crate::components::extra::{
    code_viewer_lines, multi_select_summary, pagination_state, pagination_window,
    progress_ring_svg, slice_table_rows, slider_display, slider_fraction, slider_parts,
    table_parts,
};
use crate::components::render::{field_error, styled_text};
use crate::components::stateful::{
    bounds_probe, emit_click_listener, focus_mouse_binding, probeable, render_node_stateful,
    with_focus_ring, RenderCtx,
};
use crate::components::style::{
    apply_style, apply_text_style, background_fill, background_fill_or, border_color, border_width,
    foreground_color, uniform_radius,
};
use crate::icons;
use crate::text::TypeScale;
use crate::virtual_scroll::{node_virtual_config, VirtualListState, VirtualRenderStats};
use gpui::AnimationExt;

fn slider_fraction_at(
    map: &std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<Pixels>>>>,
    key: &str,
    x: Pixels,
) -> Option<f32> {
    let bounds = map.borrow().get(key).copied()?;
    let width = bounds.size.width.as_f32();
    if width <= 0.0 {
        return None;
    }
    Some(((x.as_f32() - bounds.origin.x.as_f32()) / width).clamp(0.0, 1.0))
}

fn measured_row(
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

fn virtual_viewport(
    list_id: &str,
    item_count: usize,
    config: crate::virtual_scroll::VirtualNodeConfig,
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
        .h(px(config.viewport_height))
        .overflow_hidden()
        .on_scroll(move |event, window, cx| {
            let delta_y = match event.delta {
                ScrollDelta::Pixels(point) => point.y.as_f32(),
                ScrollDelta::Lines(point) => point.y * 24.0,
            };
            scroll_view.update(cx, |view, cx| {
                view.scroll_node_by(&scroll_id, delta_y, window, cx);
            });
            cx.stop_propagation();
        });
    // Windowed rows are laid out in absolute model coordinates inside a content
    // strip translated by the current scroll offset, so scrolled rows stay
    // inside the viewport instead of rendering far below it.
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
            content = content.child(measured_row(list_id, index, row, ctx));
        }
    }
    if bottom_gap > 0.0 {
        content = content.child(div().h(px(bottom_gap)).flex_shrink_0());
    }
    viewport = viewport.child(content);
    (viewport, stats)
}

pub(crate) fn render_list_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let config = node_virtual_config(
        node,
        ctx.virtual_scroll,
        ctx.virtual_scroll.default_viewport_height,
    );
    if config.should_virtualize(node.children.len()) {
        let children: Vec<Node> = node.children.clone();
        let (viewport, _stats) =
            virtual_viewport(&node.id, children.len(), config, ctx, |index, ctx| {
                children
                    .get(index)
                    .map(|child| render_node_stateful(child, ctx))
            });
        let outer = div().relative().flex().flex_col().w_full().child(viewport);
        return probeable(outer, ctx, &node.id).into_any_element();
    }
    let tokens = node.compile_props();
    let max_height = tokens
        .u32("max-h")
        .map(|value| value.clamp(32, 4096) as f32);
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut list = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .id(node.id.clone());
    if let Some(max_height) = max_height {
        list = list.max_h(px(max_height)).overflow_y_scroll();
    }
    probeable(list.children(children), ctx, &node.id).into_any_element()
}

pub(crate) fn render_table_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let (headers, rows) = table_parts(node);
    let rows = slice_table_rows(node, rows);
    let tokens = node.compile_props();
    let config = node_virtual_config(node, ctx.virtual_scroll, 360.0);
    let header_children: Vec<&Node> = headers;
    let mut header_nodes: Vec<AnyElement> = Vec::new();
    for header in header_children {
        if !header.compile_props().has_flag("hidden") {
            header_nodes.push(render_node_stateful(header, ctx));
        }
    }
    let mut table = div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(uniform_radius(&compiled, theme.radii.md)))
        .border(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla())
        .bg(background_fill_or(&compiled, theme.colors.canvas))
        .overflow_hidden();
    if !header_nodes.is_empty() {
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
    } else if config.should_virtualize(rows.len()) {
        let rows_owned: Vec<Node> = rows.iter().map(|row| (*row).clone()).collect();
        let (viewport, _stats) =
            virtual_viewport(&node.id, rows_owned.len(), config, ctx, |index, ctx| {
                rows_owned
                    .get(index)
                    .map(|row| render_node_stateful(row, ctx))
            });
        table = table.child(viewport);
    } else {
        let striped = tokens.has_flag("striped");
        for (index, row) in rows.into_iter().enumerate() {
            let row_el = render_node_stateful(row, ctx);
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
    let table = apply_style(table, &compiled);
    probeable(table, ctx, &node.id).into_any_element()
}

pub(crate) fn render_slider_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let (min, max, step, tree_value, suffix) = slider_parts(node);
    let preview = ctx
        .state
        .value_previews
        .get(&node.id)
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(tree_value)
        .clamp(min, max);
    let value = preview;
    let fraction = slider_fraction(min, max, value);
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let mut column = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full();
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
    let track_id = format!("{}::track", node.id);
    let bounds_map = ctx.state.anchor_bounds.clone();
    let view = ctx.view.clone();
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let view_focus = view.clone();
    let focus_id = node.id.clone();
    let focus_handle = handle.clone();
    let down_map = bounds_map.clone();
    let down_key = track_id.clone();
    let down_view = view.clone();
    let down_id = node.id.clone();
    let move_map = bounds_map.clone();
    let move_key = track_id.clone();
    let move_view = view.clone();
    let move_id = node.id.clone();
    let up_view = view.clone();
    let up_id = node.id.clone();
    let make_value = move |fraction: f32| -> f32 {
        let raw = min + fraction * (max - min);
        let stepped = if step > 0.0 {
            min + ((raw - min) / step).round() * step
        } else {
            raw
        };
        stepped.clamp(min, max)
    };
    let mut track = div()
        .relative()
        .w_full()
        .h(px(20.0))
        .flex()
        .items_center()
        .id(track_id.clone())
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
                .bg(theme.colors.canvas.to_gpui())
                .shadow(theme.shadows.knob.to_gpui()),
        )
        .child(bounds_probe(ctx, &track_id));
    if enabled {
        let make_value_down = make_value;
        let make_value_move = make_value;
        track = track
            .track_focus(&handle)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                view_focus.update(cx, |view, cx| {
                    view.set_focused_id(focus_id.clone(), cx);
                });
                window.focus(&focus_handle, cx);
                if let Some(fraction) = slider_fraction_at(&down_map, &down_key, event.position.x) {
                    let value = make_value_down(fraction);
                    down_view.update(cx, |view, cx| {
                        view.begin_slider_drag(&down_id, value, cx);
                    });
                }
            })
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if let Some(fraction) = slider_fraction_at(&move_map, &move_key, event.position.x) {
                    let value = make_value_move(fraction);
                    move_view.update(cx, |view, cx| {
                        view.update_slider_drag(&move_id, value, cx);
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                up_view.update(cx, |view, cx| {
                    view.end_slider_drag(&up_id, cx);
                });
            });
    } else {
        track = track.opacity(0.55);
    }
    track = with_focus_ring(track, enabled && focused, theme);
    column = column.child(track);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    probeable(column, ctx, &node.id).into_any_element()
}

pub(crate) fn render_pagination_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let (tree_current, pages) = pagination_state(node);
    let current = ctx
        .state
        .value_previews
        .get(&node.id)
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|page| (1..=pages).contains(page))
        .unwrap_or(tree_current);
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let mut row = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .id(node.id.clone())
        .track_focus(&handle);
    let view = ctx.view.clone();
    let page_id = node.id.clone();
    let button = |label: &str, selected: bool, button_enabled: bool, page: usize| -> AnyElement {
        let el = div()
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
        if !enabled || !button_enabled {
            return el.opacity(0.45).into_any_element();
        }
        let view = view.clone();
        let id = page_id.clone();
        let click_view = ctx.view.clone();
        let click_id = node.id.clone();
        let button_id = format!("{}::btn::{label}", node.id);
        el.id(button_id)
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let id = id.clone();
                click_view.update(cx, |view, cx| {
                    view.set_focused_id(click_id.clone(), cx);
                });
                view.update(cx, |view, cx| {
                    view.set_control_value(&id, page.to_string(), cx);
                });
            })
            .into_any_element()
    };
    row = row.child(button(
        "‹",
        false,
        current > 1,
        current.saturating_sub(1).max(1),
    ));
    for entry in pagination_window(current, pages, 5) {
        match entry {
            Some(page) => {
                row = row.child(button(&page.to_string(), page == current, true, page));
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
    row = row.child(button(
        "›",
        false,
        current < pages,
        (current + 1).min(pages),
    ));
    if enabled {
        let focus_view = ctx.view.clone();
        let focus_id = node.id.clone();
        row = row.on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focus_view.update(cx, |view, cx| {
                view.set_focused_id(focus_id.clone(), cx);
            });
            window.focus(&handle, cx);
        });
    }
    row = with_focus_ring(row, enabled && focused, theme);
    probeable(row, ctx, &node.id).into_any_element()
}

pub(crate) fn render_date_picker_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let preview_date = ctx
        .state
        .value_previews
        .get(&node.id)
        .and_then(|value| crate::calendar::CivilDate::parse(value));
    let tree_date = node
        .value
        .as_deref()
        .and_then(crate::calendar::CivilDate::parse);
    let selected = preview_date.or(tree_date);
    let (year, month) = crate::calendar::picker_month(
        selected
            .map(|date| date.format())
            .as_deref()
            .or(node.value.as_deref()),
        tokens.get("month"),
    );
    let mut panel = div()
        .relative()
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
    let mut grid = div().flex().flex_col().gap(px(2.0)).w_full();
    let enabled = node.state.enabled;
    for week in crate::calendar::month_grid(year, month).chunks(7) {
        let mut row = div().flex().flex_row().w_full().gap(px(2.0));
        for cell in week {
            let day_box = div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(px(28.0))
                .rounded(px(theme.radii.sm));
            let day_el: AnyElement = if let Some(date) = cell.date {
                let is_selected = selected == Some(date);
                let mut day_box = day_box;
                if is_selected {
                    day_box = day_box.bg(theme.colors.btn_bg.to_gpui());
                }
                let day_box = day_box.child(styled_text(
                    div().child(SharedString::from(date.day.to_string())),
                    theme,
                    TypeScale::Caption,
                    if is_selected {
                        theme.colors.btn_ink
                    } else {
                        theme.colors.ink
                    },
                ));
                if enabled {
                    let view = ctx.view.clone();
                    let node_id = node.id.clone();
                    let date_text = date.format();
                    let click_id = format!("{}::day::{}", node.id, date_text);
                    day_box
                        .id(click_id)
                        .on_click(move |_, _, cx| {
                            let node_id = node_id.clone();
                            let date_text = date_text.clone();
                            view.update(cx, |view, cx| {
                                view.set_control_value(&node_id, date_text.clone(), cx);
                            });
                        })
                        .into_any_element()
                } else {
                    day_box.into_any_element()
                }
            } else {
                day_box.into_any_element()
            };
            row = row.child(day_el);
        }
        grid = grid.child(row);
    }
    panel = panel.child(grid);
    if let Some(description) = node.description.as_deref().filter(|d| !d.is_empty()) {
        panel = panel.child(styled_text(
            div().child(SharedString::from(description.to_string())),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ));
    }
    probeable(panel, ctx, &node.id).into_any_element()
}

pub(crate) fn render_multi_select_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let expanded = node.state.expanded == Some(true);
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let mut column = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full();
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
        .border_color(
            if focused {
                theme.colors.ink
            } else {
                theme.colors.hairline
            }
            .to_hsla(),
        )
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
    let stateful = trigger.id(node.id.clone()).track_focus(&handle);
    let stateful = if enabled {
        let stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        emit_click_listener(stateful, ctx, node, &[Action::Select, Action::Click])
    } else {
        stateful.opacity(0.55)
    };
    let stateful = with_focus_ring(stateful, enabled && focused, theme);
    column = column.child(stateful);
    if expanded && !node.children.is_empty() {
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        column = column.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(theme.spacing.xs))
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .children(children),
        );
    }
    probeable(column, ctx, &node.id).into_any_element()
}

pub(crate) fn render_segmented_button_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    if node.children.is_empty() {
        return crate::components::render_node(
            node,
            &crate::components::render::RenderContext {
                theme: ctx.theme,
                on_action: ctx.on_action,
                scale_factor: ctx.scale_factor,
            },
        );
    }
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
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(2.0))
        .gap(px(2.0))
        .children(children);
    probeable(element, ctx, &node.id).into_any_element()
}

pub(crate) fn render_column_header_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let compiled = theme.resolve_style(node);
    let column = node.compile_props().column_header_props();
    if column.hidden {
        return div().into_any_element();
    }
    let width = column.width.map(|width| width as f32);
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let mut cell = div()
        .relative()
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
            div().truncate().child(SharedString::from(label)),
            theme,
            TypeScale::Label,
            foreground_color(&compiled, theme.colors.ink),
        ),
        &compiled,
    ));
    if !node.children.is_empty() {
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        cell = cell.child(div().flex().flex_row().items_center().children(children));
    }
    let stateful = apply_style(cell, &compiled).id(node.id.clone());
    let stateful = if enabled {
        let stateful = stateful.track_focus(&handle);
        let stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        let stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Select]);
        let drag_enabled = node.actions.contains(&Action::Drag);
        let view = ctx.view.clone();
        let id = node.id.clone();
        stateful.on_mouse_down(MouseButton::Left, move |event, _, cx| {
            if drag_enabled {
                let id = id.clone();
                view.update(cx, |view, cx| {
                    view.begin_drag(&id, event.position, cx);
                });
            }
        })
    } else {
        stateful.opacity(0.55)
    };
    with_focus_ring(stateful, enabled && focused, theme)
        .bg(background_fill_or(&compiled, theme.colors.subtle))
        .into_any_element()
}

pub(crate) fn render_cell_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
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
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let mut cell = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .flex_1()
        .min_w(px(24.0))
        .px(px(theme.spacing.sm))
        .py(px(6.0))
        .border_b(px(border_width(&compiled, 1.0)))
        .border_color(border_color(&compiled, theme.colors.hairline).to_hsla());
    if let Some(fill) = background_fill(&compiled) {
        cell = cell.bg(fill);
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
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        cell = cell.child(div().flex().flex_row().items_center().children(children));
    }
    let stateful = apply_style(cell, &compiled).id(node.id.clone());
    let stateful = if enabled {
        let stateful = stateful.track_focus(&handle);
        let stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Select])
    } else {
        stateful.opacity(0.55)
    };
    let stateful = with_focus_ring(stateful, enabled && focused, theme);
    probeable(stateful, ctx, &node.id).into_any_element()
}

pub(crate) fn render_progress_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let parsed = node
        .value
        .as_deref()
        .and_then(|raw| raw.trim().trim_end_matches('%').trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 100.0));
    let circular = node.compile_props().has_flag("circular");
    let reduced = ctx.cx.reduce_motion();
    if circular {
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
            let fraction = parsed.unwrap_or(0.0) / 100.0;
            let svg = progress_ring_svg(fraction);
            ring = ring.child(
                gpui::svg()
                    .data(svg.as_bytes())
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size(px(size))
                    .text_color(theme.colors.accent_dot.to_hsla()),
            );
        } else if !reduced {
            let spec = crate::animation::MotionSpec::from_tokens(
                &theme.motion,
                crate::animation::MotionSpeed::Base,
            );
            let animation = crate::animation::gpui_looping_animation(spec);
            ring = ring.child(
                gpui::svg()
                    .data(progress_ring_svg(0.25).as_bytes())
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size(px(size))
                    .text_color(theme.colors.accent_dot.to_hsla())
                    .with_animation(format!("{}::ring", node.id), animation, |el, t| {
                        el.opacity(0.2 + 0.8 * (1.0 - t))
                    }),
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
        if parsed.is_some() {
            return row.child(ring).into_any_element();
        }
        let spec = crate::animation::MotionSpec::from_tokens(
            &theme.motion,
            crate::animation::MotionSpeed::Base,
        );
        let ring = if reduced {
            ring.into_any_element()
        } else {
            ring.with_animation(
                format!("{}::pulse", node.id),
                crate::animation::gpui_looping_animation(spec),
                |el, t| el.opacity(1.0 - 0.55 * t),
            )
            .into_any_element()
        };
        return row.child(ring).into_any_element();
    }
    let fill_fraction = parsed.map(|value| value / 100.0).unwrap_or(0.35);
    let fill_color = if parsed.is_some() {
        theme.colors.btn_bg
    } else {
        theme.colors.ink_muted
    };
    let fill = div()
        .h_full()
        .w(relative(fill_fraction))
        .rounded_full()
        .bg(fill_color.to_gpui());
    let fill = if parsed.is_none() && !reduced {
        let spec = crate::animation::MotionSpec::from_tokens(
            &theme.motion,
            crate::animation::MotionSpeed::Base,
        );
        fill.with_animation(
            format!("{}::fill", node.id),
            crate::animation::gpui_looping_animation(spec),
            |el, t| el.w(relative(0.2 + 0.5 * t)),
        )
        .into_any_element()
    } else {
        fill.into_any_element()
    };
    let bar = div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .bg(theme.colors.spinner_track.to_gpui())
        .child(fill);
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
    column.child(bar).into_any_element()
}

pub(crate) fn render_spinner_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let size = if tokens.has_flag("sm") {
        12.0
    } else if tokens.has_flag("lg") {
        22.0
    } else {
        16.0
    };
    let reduced = ctx.cx.reduce_motion();
    let spinner = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size + 6.0))
        .text_color(theme.colors.ink_secondary.to_hsla())
        .child(icons::icon_element(
            "refresh",
            size,
            theme.colors.ink_secondary.to_hsla(),
        ));
    if reduced {
        return spinner.into_any_element();
    }
    let spec = crate::animation::MotionSpec::from_tokens(
        &theme.motion,
        crate::animation::MotionSpeed::Base,
    );
    spinner
        .with_animation(
            format!("{}::spin", node.id),
            crate::animation::gpui_looping_animation(spec),
            |el, t| el.opacity(1.0 - 0.6 * t),
        )
        .into_any_element()
}

pub(crate) fn render_banner_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    // Banner children can contain interactive controls; render them statefully
    // while reusing the static layout by cloning with pre-rendered children is
    // not possible, so build the same layout with stateful children.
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
        .relative()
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
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.sm))
                .children(children),
        );
    }
    column = column.child(body);
    probeable(column, ctx, &node.id).into_any_element()
}

pub(crate) fn render_empty_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let mut panel = div()
        .relative()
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
        let children: Vec<AnyElement> = node
            .children
            .iter()
            .map(|child| render_node_stateful(child, ctx))
            .collect();
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.sm))
                .children(children),
        );
    }
    probeable(panel, ctx, &node.id).into_any_element()
}

pub(crate) fn render_rich_text_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let source = node.value.clone().unwrap_or_else(|| node.label.clone());
    let cache_map = ctx.state.rich_markdown.clone();
    {
        let mut caches = cache_map.borrow_mut();
        let cache = caches.entry(node.id.clone()).or_default();
        cache.update(&source);
    }
    let controller = crate::rich::FoldController {
        node_id: &node.id,
        view: ctx.view.clone(),
        folds: &ctx.state.chat_folds,
        anchor_bounds: ctx.state.anchor_bounds.clone(),
    };
    let rendered = {
        let caches = cache_map.borrow();
        let doc = caches
            .get(&node.id)
            .map(|cache| cache.document())
            .expect("RichText cache inserted above");
        crate::rich::render_markdown_blocks_interactive(doc, ctx.theme, &controller)
    };
    probeable(div().relative().w_full().child(rendered), ctx, &node.id).into_any_element()
}

pub(crate) fn render_code_viewer_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let diff = tokens.has_flag("diff");
    let language = tokens.get("lang").map(str::to_string).unwrap_or_default();
    let code = node.value.clone().unwrap_or_else(|| node.label.clone());
    let mut panel = div()
        .relative()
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
    panel = panel.child(div().flex().flex_col().w_full().children(lines));
    probeable(panel, ctx, &node.id).into_any_element()
}

pub(crate) fn render_time_picker_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let tokens = node.compile_props();
    let value = ctx
        .state
        .value_previews
        .get(&node.id)
        .cloned()
        .unwrap_or_else(|| node.value.clone().unwrap_or_default());
    let mut column = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full();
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
    if !node.state.enabled {
        input = input.opacity(0.55);
    }
    column = column.child(input);
    probeable(column, ctx, &node.id).into_any_element()
}
