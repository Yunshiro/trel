//! Stateful renderers for the remaining native roles.

use gpui::{
    div, prelude::*, px, relative, AnimationExt, AnyElement, App, MouseButton, SharedString,
};
use trel_core::{Action, Node, Role};

use crate::components::more;
use crate::components::render::{
    field_error, field_header, field_options, join_label_value, styled_text, RenderContext,
};
use crate::components::stateful::{
    bounds_probe, editor_surface, emit_click_listener, focus_mouse_binding, probeable,
    render_node_stateful, with_focus_ring, RenderCtx,
};
use crate::focus;
use crate::text::TypeScale;

fn wrap_probe(node: &Node, ctx: &RenderCtx<'_>, inner: AnyElement) -> AnyElement {
    probeable(div().relative().child(inner), ctx, &node.id).into_any_element()
}

pub(crate) fn render_positioned_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let spec = crate::layout::positioned_spec(node);
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let mut element = div().flex().flex_col();
    if spec.has_offsets() {
        element = element.absolute();
        if let Some(top) = spec.top {
            element = match top {
                crate::layout::Dimension::Pixels(value) => element.top(px(value)),
                crate::layout::Dimension::Percent(fraction) => element.top(relative(fraction)),
            };
        }
        if let Some(right) = spec.right {
            element = match right {
                crate::layout::Dimension::Pixels(value) => element.right(px(value)),
                crate::layout::Dimension::Percent(fraction) => element.right(relative(fraction)),
            };
        }
        if let Some(bottom) = spec.bottom {
            element = match bottom {
                crate::layout::Dimension::Pixels(value) => element.bottom(px(value)),
                crate::layout::Dimension::Percent(fraction) => element.bottom(relative(fraction)),
            };
        }
        if let Some(left) = spec.left {
            element = match left {
                crate::layout::Dimension::Pixels(value) => element.left(px(value)),
                crate::layout::Dimension::Percent(fraction) => element.left(relative(fraction)),
            };
        }
    } else {
        element = match spec.align.items {
            crate::layout::Align::Start => element.self_start(),
            crate::layout::Align::Center => element.self_center(),
            crate::layout::Align::End => element.self_end(),
            crate::layout::Align::Stretch => element.self_stretch(),
        };
        element = match spec.align.justify {
            crate::layout::Align::Start | crate::layout::Align::Stretch => element.justify_start(),
            crate::layout::Align::Center => element.justify_center(),
            crate::layout::Align::End => element.justify_end(),
        };
    }
    let probe = bounds_probe(ctx, &node.id);
    more::apply_box_constraints(element, node)
        .children(children)
        .child(probe)
        .into_any_element()
}

pub(crate) fn render_loading_overlay_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::loading_overlay_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_expansion_tile_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let expanded = ctx.state.effective_expanded(node, false);
    let view = ctx.view.clone();
    let id = node.id.clone();
    let header_click: more::AppActionCallback = Box::new(move |cx| {
        let id = id.clone();
        view.update(cx, |view, cx| view.toggle_expansion(&id, cx));
    });
    let inner = more::expansion_tile_with(
        node,
        ctx.theme,
        expanded,
        &mut |child| render_node_stateful(child, ctx),
        Some(header_click),
    );
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_breadcrumb_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::breadcrumb_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_stepper_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::stepper_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_timeline_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::timeline_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_statistic_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::statistic_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_chart_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::chart_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_heatmap_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::heatmap_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_map_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::map_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_webview_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::webview_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_video_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::video_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_canvas_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::canvas_element(node, ctx.theme);
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_app_bar_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::app_bar_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_navigation_bar_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::navigation_bar_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_navigation_rail_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let inner = more::navigation_rail_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_navigation_drawer_stateful(
    node: &Node,
    ctx: &mut RenderCtx<'_>,
) -> AnyElement {
    let inner = more::navigation_drawer_with(node, ctx.theme, &mut |child| {
        render_node_stateful(child, ctx)
    });
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_scaffold_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let probe = bounds_probe(ctx, &node.id);
    more::scaffold_with_probe(
        node,
        ctx.theme,
        &mut |child| render_node_stateful(child, ctx),
        Some(probe),
    )
}

pub(crate) fn render_refresh_indicator_stateful(
    node: &Node,
    ctx: &mut RenderCtx<'_>,
) -> AnyElement {
    let inner = more::refresh_indicator_element(node, ctx.theme);
    let reduced = ctx.cx.reduce_motion();
    let inner = if reduced {
        inner
    } else {
        let spec = crate::animation::MotionSpec::from_tokens(
            &ctx.theme.motion,
            crate::animation::MotionSpeed::Base,
        );
        div()
            .with_animation(
                format!("{}::refresh", node.id),
                crate::animation::gpui_looping_animation(spec),
                |el, t| el.opacity(1.0 - 0.5 * t),
            )
            .child(inner)
            .into_any_element()
    };
    wrap_probe(node, ctx, inner)
}

fn scrollbar_ratio_at(
    map: &std::rc::Rc<
        std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>>,
    >,
    key: &str,
    horizontal: bool,
    position: gpui::Point<gpui::Pixels>,
) -> Option<f32> {
    let bounds = map.borrow().get(key).copied()?;
    if horizontal {
        let width = bounds.size.width.as_f32();
        if width <= 0.0 {
            return None;
        }
        Some(((position.x.as_f32() - bounds.origin.x.as_f32()) / width).clamp(0.0, 1.0))
    } else {
        let height = bounds.size.height.as_f32();
        if height <= 0.0 {
            return None;
        }
        Some(((position.y.as_f32() - bounds.origin.y.as_f32()) / height).clamp(0.0, 1.0))
    }
}

pub(crate) fn render_scrollbar_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let horizontal = node.compile_props().has_flag("horizontal");
    let ratio = ctx
        .state
        .value_previews
        .get(&node.id)
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or_else(|| crate::layout::scrollbar_ratio(node))
        .clamp(0.0, 1.0);
    let track_id = format!("{}::track", node.id);
    let bounds_map = ctx.state.anchor_bounds.clone();
    let view = ctx.view.clone();
    let node_id = node.id.clone();
    let down_map = bounds_map.clone();
    let down_key = track_id.clone();
    let down_view = view.clone();
    let down_id = node_id.clone();
    let move_map = bounds_map.clone();
    let move_key = track_id.clone();
    let move_view = view.clone();
    let move_id = node_id.clone();
    let thumb = if horizontal {
        div()
            .absolute()
            .top(px(0.0))
            .left(relative(ratio * 0.64))
            .h_full()
            .w(relative(0.36))
            .rounded_full()
            .bg(theme.colors.strong.to_gpui())
    } else {
        div()
            .absolute()
            .left(px(0.0))
            .top(relative(ratio * 0.64))
            .w_full()
            .h(relative(0.36))
            .rounded_full()
            .bg(theme.colors.strong.to_gpui())
    };
    let mut track = if horizontal {
        div()
            .relative()
            .w_full()
            .min_w(px(80.0))
            .h(px(10.0))
            .rounded_full()
            .bg(theme.colors.subtle.to_gpui())
            .id(track_id.clone())
            .child(thumb)
    } else {
        div()
            .relative()
            .w(px(10.0))
            .h(px(160.0))
            .rounded_full()
            .bg(theme.colors.subtle.to_gpui())
            .id(track_id.clone())
            .child(thumb)
    };
    if node.state.enabled {
        track = track
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                if let Some(ratio) =
                    scrollbar_ratio_at(&down_map, &down_key, horizontal, event.position)
                {
                    down_view.update(cx, |view, cx| {
                        view.set_control_value(
                            &down_id,
                            crate::components::extra::format_number(ratio),
                            cx,
                        );
                    });
                }
            })
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if let Some(ratio) =
                    scrollbar_ratio_at(&move_map, &move_key, horizontal, event.position)
                {
                    move_view.update(cx, |view, cx| {
                        view.set_control_value(
                            &move_id,
                            crate::components::extra::format_number(ratio),
                            cx,
                        );
                    });
                }
            });
    } else {
        track = track.opacity(0.55);
    }
    let track = track.child(bounds_probe(ctx, &track_id));
    let content: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let inner = if content.is_empty() {
        track.into_any_element()
    } else if horizontal {
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(theme.spacing.sm))
                    .children(content),
            )
            .child(track)
            .into_any_element()
    } else {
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
    };
    wrap_probe(node, ctx, inner)
}

pub(crate) fn render_chip_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let children: Vec<AnyElement> = node
        .children
        .iter()
        .map(|child| render_node_stateful(child, ctx))
        .collect();
    let element = more::chip_content(node, theme, children).id(node.id.clone());
    let mut stateful = element;
    if enabled {
        let handle = ctx.state.focus_handle(&node.id, ctx.cx);
        stateful = stateful.track_focus(&handle);
        stateful = focus_mouse_binding(stateful, ctx.view.clone(), node.id.clone(), handle);
        stateful = stateful.hover(|style| style.bg(theme.colors.hover.to_gpui()));
        stateful = emit_click_listener(stateful, ctx, node, &[Action::Click, Action::Select]);
    } else {
        stateful = stateful.opacity(0.55);
    }
    stateful = with_focus_ring(stateful, enabled && focused, theme);
    let stateful = more::apply_box_constraints(stateful, node);
    wrap_probe(node, ctx, stateful.into_any_element())
}

pub(crate) fn render_upload_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let view = ctx.view.clone();
    let node_id = node.id.clone();
    let on_pick: more::AppActionCallback = Box::new(move |cx: &mut App| {
        let options = crate::files::FileDialogOptions::open_files(true).prompt("Choose files");
        let view = view.clone();
        let id = node_id.clone();
        let task = crate::files::pick_files_with_app(cx, options, move |cx, result| {
            if let crate::files::FileDialogResult::Selected(paths) = result {
                let id = id.clone();
                view.update(cx, |view, cx| {
                    view.accept_upload_files(&id, paths, true, cx);
                });
            }
        });
        task.detach();
    });
    let panel = more::upload_panel(
        node,
        theme,
        &mut |child| render_node_stateful(child, ctx),
        Some(on_pick),
    );
    let mut column = div().flex().flex_col().gap(px(4.0)).w_full().child(panel);
    if let Some(files) = ctx.state.upload_files.get(&node.id) {
        if !files.is_empty() {
            let names: Vec<String> = files
                .iter()
                .take(6)
                .map(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| path.display().to_string())
                })
                .collect();
            let mut summary = names.join(", ");
            if files.len() > names.len() {
                summary.push_str(&format!(" (+{} more)", files.len() - names.len()));
            }
            column = column.child(styled_text(
                div().w_full().truncate().child(SharedString::from(format!(
                    "{} file(s): {summary}",
                    files.len()
                ))),
                theme,
                TypeScale::Caption,
                theme.colors.ink_secondary,
            ));
        }
    }
    wrap_probe(node, ctx, column.into_any_element())
}

const COLOR_PRESETS: [&str; 5] = ["#171717", "#0070f3", "#10b981", "#f59e0b", "#ef4444"];

pub(crate) fn render_color_picker_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let value = ctx
        .state
        .value_previews
        .get(&node.id)
        .cloned()
        .or_else(|| node.value.clone());
    let hex = more::color_picker_value(value.as_deref());
    let color = crate::theme::Color::parse(&hex)
        .unwrap_or_else(|| crate::theme::Color::new(0.09, 0.09, 0.09, 1.0));
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let view = ctx.view.clone();
    let node_id = node.id.clone();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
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
            div().child(SharedString::from(hex.clone())),
            theme,
            TypeScale::Mono,
            theme.colors.ink_secondary,
        ));
    let mut main = row.id(format!("{}::swatch", node.id));
    if enabled {
        main = main.track_focus(&handle);
        main = focus_mouse_binding(main, view.clone(), node.id.clone(), handle.clone());
        let cycle_view = ctx.view.clone();
        let cycle_id = node.id.clone();
        let current = hex.clone();
        main = main.cursor_pointer().on_click(move |_, _, cx| {
            let next = COLOR_PRESETS
                .iter()
                .position(|preset| *preset == current)
                .map(|index| COLOR_PRESETS[(index + 1) % COLOR_PRESETS.len()])
                .unwrap_or(COLOR_PRESETS[0]);
            let id = cycle_id.clone();
            cycle_view.update(cx, |view, cx| {
                view.set_control_value(&id, next.to_string(), cx);
            });
        });
    } else {
        main = main.opacity(0.55);
    }
    main = with_focus_ring(main, enabled && focused, theme);
    let swatch_id = format!("{}::swatch", node.id);
    let swatch_probe = bounds_probe(ctx, &swatch_id);
    column = column.child(div().relative().child(main).child(swatch_probe));
    let mut presets = div().flex().flex_row().items_center().gap(px(4.0));
    for preset in COLOR_PRESETS {
        let parsed = crate::theme::Color::parse(preset).unwrap_or(color);
        let mut swatch = div()
            .id(format!("{}::preset::{}", node.id, preset))
            .size(px(18.0))
            .rounded(px(theme.radii.sm))
            .border_1()
            .border_color(if preset == hex {
                theme.colors.focus_ring.to_hsla()
            } else {
                theme.colors.hairline.to_hsla()
            })
            .bg(parsed.to_gpui());
        if enabled {
            let preset_view = ctx.view.clone();
            let preset_id = node.id.clone();
            swatch = swatch.cursor_pointer().on_click(move |_, _, cx| {
                let id = preset_id.clone();
                preset_view.update(cx, |view, cx| {
                    view.set_control_value(&id, preset.to_string(), cx);
                });
            });
        }
        presets = presets.child(swatch);
    }
    column = column.child(presets);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    let _ = node_id;
    wrap_probe(node, ctx, column.into_any_element())
}

pub(crate) fn render_rating_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let max = more::rating_max(node);
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let value = more::rating_value(
        ctx.state
            .value_previews
            .get(&node.id)
            .map(String::as_str)
            .or(node.value.as_deref()),
        max,
    );
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .id(node.id.clone())
        .track_focus(&handle);
    if enabled {
        row = focus_mouse_binding(row, ctx.view.clone(), node.id.clone(), handle);
    } else {
        row = row.opacity(0.55);
    }
    for index in 0..max {
        let star_id = format!("{}::star::{}", node.id, index + 1);
        let filled = index < value;
        let mut star = div().id(star_id.clone()).px(px(1.0)).child(styled_text(
            div().child(SharedString::from(if filled { "★" } else { "☆" })),
            theme,
            TypeScale::Title,
            if filled {
                theme.colors.accent_dot
            } else {
                theme.colors.ink_muted
            },
        ));
        if enabled {
            let star_view = ctx.view.clone();
            let node_id = node.id.clone();
            let rating = (index + 1) as u32;
            star = star.cursor_pointer().on_click(move |_, _, cx| {
                let node_id = node_id.clone();
                star_view.update(cx, |view, cx| {
                    view.set_control_value(&node_id, rating.to_string(), cx);
                });
            });
        }
        let probe = bounds_probe(ctx, &star_id);
        row = row.child(div().relative().child(star).child(probe));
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
    row = with_focus_ring(row, enabled && focused, theme);
    let row = more::apply_box_constraints(row, node);
    wrap_probe(node, ctx, row.into_any_element())
}

pub(crate) fn render_tag_input_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    if !focus::is_editable(node) {
        let static_ctx = RenderContext {
            theme: ctx.theme,
            on_action: ctx.on_action,
            scale_factor: ctx.scale_factor,
        };
        let inner = more::render_tag_input(node, &static_ctx);
        return wrap_probe(node, ctx, inner);
    }
    let options = field_options(node);
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let invalid = node.state.invalid.is_some();
    let draft = ctx
        .state
        .edits
        .get(&node.id)
        .map(|edit| edit.text.clone())
        .unwrap_or_else(|| node.value.clone().unwrap_or_default());
    let tags: Vec<String> = draft
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .collect();
    let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
    if let Some(header) = field_header(node, theme, &options) {
        column = column.child(header);
    }
    if !tags.is_empty() {
        let mut chips = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0));
        for tag in &tags {
            let tag_node = Node::new("tag", Role::Tag, tag.clone());
            chips = chips.child(more::chip_content(&tag_node, theme, Vec::new()));
        }
        column = column.child(chips);
    }
    let border = if invalid || focused {
        theme.colors.ink
    } else {
        theme.colors.hairline
    };
    let surface = editor_surface(node, ctx, &options, false, border, focused);
    column = column.child(surface);
    if let Some(error) = field_error(theme, node) {
        column = column.child(error);
    }
    wrap_probe(node, ctx, column.into_any_element())
}

pub(crate) fn render_carousel_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    let theme = ctx.theme;
    let count = node.children.len();
    let preview = ctx
        .state
        .value_previews
        .get(&node.id)
        .and_then(|value| value.trim().parse::<usize>().ok());
    let active = preview
        .map(|index| index.min(count.saturating_sub(1)))
        .unwrap_or_else(|| more::carousel_index(node.value.as_deref(), count));
    let enabled = node.state.enabled;
    let focused = ctx.state.focused.as_deref() == Some(node.id.as_str());
    let handle = ctx.state.focus_handle(&node.id, ctx.cx);
    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .rounded(px(theme.radii.lg))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.canvas.to_gpui())
        .p(px(theme.spacing.sm))
        .id(node.id.clone())
        .track_focus(&handle);
    if enabled {
        column = focus_mouse_binding(column, ctx.view.clone(), node.id.clone(), handle);
    } else {
        column = column.opacity(0.55);
    }
    if !node.label.trim().is_empty() {
        column = column.child(styled_text(
            div().child(SharedString::from(node.label.clone())),
            theme,
            TypeScale::Label,
            theme.colors.ink_secondary,
        ));
    }
    if let Some(child) = node.children.get(active) {
        let slide = render_node_stateful(child, ctx);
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
    let prev_id = format!("{}::prev", node.id);
    let next_id = format!("{}::next", node.id);
    let prev_view = ctx.view.clone();
    let prev_node = node.id.clone();
    let next_view = ctx.view.clone();
    let next_node = node.id.clone();
    let prev_index = if count == 0 {
        0
    } else {
        (active + count - 1) % count
    };
    let next_index = if count == 0 { 0 } else { (active + 1) % count };
    let mut prev = div()
        .id(prev_id.clone())
        .cursor_pointer()
        .px(px(6.0))
        .rounded(px(theme.radii.sm))
        .hover(|style| style.bg(theme.colors.hover.to_gpui()))
        .child(styled_text(
            div().child(SharedString::from("‹")),
            theme,
            TypeScale::Title,
            theme.colors.ink_secondary,
        ));
    if enabled && count > 0 {
        prev = prev.on_click(move |_, _, cx| {
            let id = prev_node.clone();
            prev_view.update(cx, |view, cx| {
                view.set_control_value(&id, prev_index.to_string(), cx);
            });
        });
    }
    let mut next = div()
        .id(next_id.clone())
        .cursor_pointer()
        .px(px(6.0))
        .rounded(px(theme.radii.sm))
        .hover(|style| style.bg(theme.colors.hover.to_gpui()))
        .child(styled_text(
            div().child(SharedString::from("›")),
            theme,
            TypeScale::Title,
            theme.colors.ink_secondary,
        ));
    if enabled && count > 0 {
        next = next.on_click(move |_, _, cx| {
            let id = next_node.clone();
            next_view.update(cx, |view, cx| {
                view.set_control_value(&id, next_index.to_string(), cx);
            });
        });
    }
    let mut dots = div().flex().flex_row().items_center().gap(px(4.0));
    for index in 0..count {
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
        .child(
            div()
                .relative()
                .child(prev)
                .child(bounds_probe(ctx, &prev_id)),
        )
        .child(dots)
        .child(
            div()
                .relative()
                .child(next)
                .child(bounds_probe(ctx, &next_id)),
        );
    column = column.child(controls);
    let column = with_focus_ring(column, enabled && focused, theme);
    wrap_probe(node, ctx, column.into_any_element())
}

pub(crate) fn render_tree_view_stateful(node: &Node, ctx: &mut RenderCtx<'_>) -> AnyElement {
    fn render_items(items: &[Node], depth: usize, ctx: &mut RenderCtx<'_>) -> Vec<AnyElement> {
        let theme = ctx.theme;
        let mut out = Vec::new();
        for child in items {
            if child.role == Role::ListItem {
                let has_children = !child.children.is_empty();
                let open = ctx.state.effective_expanded(child, true);
                let enabled = child.state.enabled;
                let selected = child.state.selected;
                let focused = ctx.state.focused.as_deref() == Some(child.id.as_str());
                let handle = ctx.state.focus_handle(&child.id, ctx.cx);
                let view = ctx.view.clone();
                let id = child.id.clone();
                let mut row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.xs))
                    .w_full()
                    .pl(px(depth as f32 * 14.0))
                    .px(px(theme.spacing.xs))
                    .py(px(4.0))
                    .rounded(px(theme.radii.sm))
                    .id(child.id.clone())
                    .track_focus(&handle);
                if selected {
                    row = row.bg(theme.colors.accent_soft.to_gpui());
                }
                if !enabled {
                    row = row.opacity(0.55);
                } else {
                    row = focus_mouse_binding(row, view.clone(), id.clone(), handle);
                    if has_children {
                        row = row.cursor_pointer().on_click(move |_, _, cx| {
                            let id = id.clone();
                            view.update(cx, |view, cx| view.toggle_expansion(&id, cx));
                        });
                    } else {
                        row =
                            emit_click_listener(row, ctx, child, &[Action::Click, Action::Select]);
                    }
                    row = row.hover(|style| style.bg(theme.colors.hover.to_gpui()));
                }
                if has_children {
                    row = row.child(styled_text(
                        div().child(SharedString::from(if open { "▾" } else { "▸" })),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    ));
                } else {
                    row = row.child(styled_text(
                        div().child(SharedString::from("•")),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    ));
                }
                let label = join_label_value(child);
                row = row.child(styled_text(
                    div().flex_1().truncate().child(SharedString::from(label)),
                    theme,
                    TypeScale::Small,
                    theme.colors.ink,
                ));
                if let Some(description) = child.description.as_deref().filter(|d| !d.is_empty()) {
                    row = row.child(styled_text(
                        div().child(SharedString::from(description.to_string())),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    ));
                }
                row = with_focus_ring(row, enabled && focused, theme);
                out.push(probeable(row, ctx, &child.id).into_any_element());
                if has_children && open {
                    out.extend(render_items(&child.children, depth + 1, ctx));
                }
            } else {
                let rendered = render_node_stateful(child, ctx);
                out.push(
                    div()
                        .pl(px(depth as f32 * 14.0))
                        .w_full()
                        .child(rendered)
                        .into_any_element(),
                );
            }
        }
        out
    }
    let items = render_items(&node.children, 0, ctx);
    let inner = more::apply_box_constraints(
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .w_full()
            .children(items),
        node,
    )
    .into_any_element();
    wrap_probe(node, ctx, inner)
}
