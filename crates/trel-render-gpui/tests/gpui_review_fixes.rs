//! Regression tests for virtual scroll positioning, list sizing parity,
//! horizontal scroll max-width, compact Combobox, gradient fills and
//! ExpansionTile styling.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, point, prelude::*, px, size, Bounds, Context, Pixels, Render, ScrollDelta, TestAppContext,
    VisualTestContext, Window,
};
use support::Driver;
use trel_core::{
    Action, Background, ColorRef, Dimension, Edges, GradientStop, Node, NodeStyle, Radius, Role,
    SemanticTree,
};
use trel_render_gpui::{render_node, RenderContext, RenderOptions, ResolvedTheme};

fn approx(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1.5
}

fn list_items(prefix: &str, count: usize, height: f32) -> Vec<Node> {
    (0..count)
        .map(|index| {
            Node::new(
                format!("{prefix}-{index}"),
                Role::ListItem,
                format!("Row {index}"),
            )
            .style(NodeStyle::new().with_height(Dimension::px(height)))
        })
        .collect()
}

fn virtual_list_tree(count: usize, description: &str, style: NodeStyle) -> SemanticTree {
    SemanticTree::new(
        Node::new("window", Role::Window, "Virtual").child(
            Node::new("list", Role::List, "List")
                .description(description)
                .style(style.with_width(Dimension::Percent(100.0)))
                .children(list_items("row", count, 32.0)),
        ),
    )
}

#[test]
fn virtual_list_rows_follow_scroll_offset_and_stay_in_viewport() {
    let tree = virtual_list_tree(
        300,
        "virtual max-h=300 item-h=32 overscan=2",
        NodeStyle::new(),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 800.0, 500.0);
    driver.draw_until_settled();
    let viewport = driver.bounds("list");
    let viewport_top = viewport.origin.y.as_f32();
    let viewport_bottom = viewport.origin.y.as_f32() + viewport.size.height.as_f32();
    assert!(
        approx(viewport.size.height.as_f32(), 300.0),
        "virtual viewport should be 300px: {viewport:?}"
    );

    let offset = 100.0 * 32.0;
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("list", offset, cx)
    });
    driver.draw_until_settled();
    let stats = driver.virtual_stats("list");
    assert!(
        (stats.scroll_offset - offset).abs() < 1.0,
        "scroll offset should move to {offset}: {stats:?}"
    );
    assert!(stats.visible_range.start >= 99, "visible range: {stats:?}");

    // Row 100 starts exactly at the viewport top after scrolling to its offset.
    let row100 = driver.bounds("row-100");
    let row_top = row100.origin.y.as_f32();
    let row_bottom = row_top + row100.size.height.as_f32();
    assert!(
        (row_top - viewport_top).abs() < 2.0,
        "row 100 should sit at viewport top: row={row_top} viewport={viewport_top} stats={stats:?}"
    );
    assert!(
        row_top >= viewport_top - 1.0 && row_bottom <= viewport_bottom + 1.0,
        "row 100 must lie inside viewport: row={row100:?} viewport={viewport:?}"
    );

    // Every visible row intersects the viewport (no rows rendered far below it).
    for index in stats.visible_range.clone() {
        let b = driver.bounds(&format!("row-{index}"));
        let top = b.origin.y.as_f32();
        let bottom = top + b.size.height.as_f32();
        assert!(
            top < viewport_bottom && bottom > viewport_top,
            "visible row {index} must intersect viewport: row={b:?} viewport={viewport:?}"
        );
    }
    // Fully visible rows lie inside viewport bounds.
    let fully_visible: Vec<usize> = stats
        .visible_range
        .clone()
        .filter(|index| {
            let b = driver.bounds(&format!("row-{index}"));
            let top = b.origin.y.as_f32();
            let bottom = top + b.size.height.as_f32();
            top >= viewport_top - 1.0 && bottom <= viewport_bottom + 1.0
        })
        .collect();
    assert!(
        fully_visible.len() >= 8,
        "expected several fully visible rows, got {fully_visible:?} ({stats:?})"
    );

    // Wheel scrolling shifts rendered row bounds by the wheel delta.
    let before = driver.bounds("row-100");
    let wheel = point(
        viewport.origin.x + viewport.size.width / 2.0,
        viewport.origin.y + viewport.size.height / 2.0,
    );
    driver.wheel(wheel, ScrollDelta::Pixels(point(px(0.0), px(-32.0))));
    driver.draw_until_settled();
    let after_stats = driver.virtual_stats("list");
    assert!(
        after_stats.scroll_offset > stats.scroll_offset,
        "wheel should advance scroll offset: before={stats:?} after={after_stats:?}"
    );
    let after = driver.bounds("row-100");
    assert!(
        after.origin.y.as_f32() < before.origin.y.as_f32() - 10.0,
        "wheel scrolling should move row bounds upward: before={before:?} after={after:?}"
    );
}

#[test]
fn virtual_table_rows_follow_scroll_offset_and_stay_in_viewport() {
    let rows: Vec<Node> = (0..300)
        .map(|index| {
            Node::new(format!("tr-{index}"), Role::Row, format!("Row {index}"))
                .style(NodeStyle::new().with_height(Dimension::px(30.0)))
                .child(
                    Node::new(format!("tc-{index}"), Role::Cell, format!("Cell {index}"))
                        .style(NodeStyle::new().with_height(Dimension::px(30.0))),
                )
        })
        .collect();
    let table = Node::new("table", Role::Table, "Table")
        .description("virtual max-h=240 item-h=30 overscan=2")
        .style(NodeStyle::new().with_width(Dimension::Percent(100.0)))
        .child(
            Node::new("th", Role::ColumnHeader, "Name")
                .style(NodeStyle::new().with_height(Dimension::px(28.0))),
        )
        .children(rows);
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Table").child(table));
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 800.0, 500.0);
    driver.draw_until_settled();
    let table_bounds = driver.bounds("table");
    let table_top = table_bounds.origin.y.as_f32();
    let table_bottom = table_top + table_bounds.size.height.as_f32();
    let stats = driver.virtual_stats("table");
    assert_eq!(stats.total_items, 300);
    assert!(
        approx(stats.viewport_height, 240.0),
        "table virtual viewport height: {stats:?}"
    );

    let offset = 120.0 * 30.0;
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("table", offset, cx)
    });
    driver.draw_until_settled();
    let stats = driver.virtual_stats("table");
    assert!(
        (stats.scroll_offset - offset).abs() < 2.0,
        "table scroll offset should move to {offset}: {stats:?}"
    );
    let mut fully_visible = 0usize;
    for index in stats.visible_range.clone() {
        let b = driver.bounds(&format!("tr-{index}"));
        let top = b.origin.y.as_f32();
        let bottom = top + b.size.height.as_f32();
        assert!(
            top < table_bottom && bottom > table_top,
            "visible table row {index} must intersect table viewport: row={b:?} table={table_bounds:?}"
        );
        if top >= table_top - 1.0 && bottom <= table_bottom + 1.0 {
            fully_visible += 1;
        }
    }
    assert!(
        fully_visible >= 4,
        "expected fully visible table rows inside viewport, got {fully_visible} ({stats:?})"
    );

    let before = driver.bounds("tr-120");
    let wheel = point(
        table_bounds.origin.x + table_bounds.size.width / 2.0,
        table_bounds.origin.y + table_bounds.size.height / 2.0,
    );
    driver.wheel(wheel, ScrollDelta::Pixels(point(px(0.0), px(-60.0))));
    driver.draw_until_settled();
    let after_stats = driver.virtual_stats("table");
    assert!(after_stats.scroll_offset > stats.scroll_offset);
    let after = driver.bounds("tr-120");
    assert!(
        after.origin.y.as_f32() < before.origin.y.as_f32() - 10.0,
        "wheel should move table row bounds: before={before:?} after={after:?}"
    );
}

#[test]
fn virtual_list_respects_explicit_max_height_and_reaches_tail_row() {
    let tree = virtual_list_tree(
        100,
        "virtual max-h=480 item-h=32",
        NodeStyle::new().max_height(Dimension::px(200.0)),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 800.0, 600.0);
    driver.draw_until_settled();
    let bounds = driver.bounds("list");
    assert!(
        approx(bounds.size.height.as_f32(), 200.0),
        "explicit NodeStyle max_height should bound the List: {bounds:?}"
    );
    let stats = driver.virtual_stats("list");
    assert!(
        approx(stats.viewport_height, 200.0),
        "virtual config must use explicit max_height 200, not description 480: {stats:?}"
    );
    let expected_max = (stats.total_height - 200.0).max(0.0);
    assert!(
        (stats.max_offset - expected_max).abs() < 2.0,
        "max_offset should reflect 200px viewport: expected~{expected_max} stats={stats:?}"
    );
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("list", stats.max_offset, cx)
    });
    driver.draw_until_settled();
    let tail = driver.bounds("row-99");
    let top = tail.origin.y.as_f32();
    let bottom = top + tail.size.height.as_f32();
    let viewport_top = bounds.origin.y.as_f32();
    let viewport_bottom = viewport_top + bounds.size.height.as_f32();
    assert!(
        top >= viewport_top - 1.0 && bottom <= viewport_bottom + 1.0,
        "tail row must scroll into the 200px viewport: tail={tail:?} viewport={bounds:?}"
    );
}

#[test]
fn horizontal_scroll_respects_description_and_style_max_width_with_explicit_height() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Horizontal").children(vec![
            Node::new("hscroll", Role::Scroll, "Horizontal")
                .description("horizontal max-w=300")
                .style(NodeStyle::new().with_height(Dimension::px(80.0)))
                .child(
                    Node::new("wide_a", Role::Stack, "Wide").style(
                        NodeStyle::new()
                            .with_width(Dimension::px(500.0))
                            .with_height(Dimension::px(20.0)),
                    ),
                ),
            Node::new("hscroll_style", Role::Scroll, "Horizontal styled")
                .description("horizontal max-w=500")
                .style(
                    NodeStyle::new()
                        .with_height(Dimension::px(60.0))
                        .max_width(Dimension::px(260.0)),
                )
                .child(
                    Node::new("wide_b", Role::Stack, "Wide").style(
                        NodeStyle::new()
                            .with_width(Dimension::px(500.0))
                            .with_height(Dimension::px(20.0)),
                    ),
                ),
        ]),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 900.0, 500.0);
    driver.draw_until_settled();
    let desc_bounds = driver.bounds("hscroll");
    assert!(
        desc_bounds.size.width.as_f32() <= 300.5,
        "description max-w must cap width even with explicit height: {desc_bounds:?}"
    );
    let style_bounds = driver.bounds("hscroll_style");
    assert!(
        style_bounds.size.width.as_f32() <= 260.5,
        "NodeStyle max_width must cap width with explicit height: {style_bounds:?}"
    );
}

fn combobox_marker_y(compact: bool) -> (f32, f32) {
    let mut combo = Node::new("combo", Role::Combobox, "Status")
        .value("Open")
        .description("Options: Open, Done")
        .invalid(Some("Required".to_string()))
        .action(Action::Click)
        .style(NodeStyle::new().with_height(Dimension::px(32.0)));
    if compact {
        combo = combo.variant("compact");
    }
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Combo")
            .child(combo)
            .child(
                Node::new("marker", Role::Stack, "Marker")
                    .style(NodeStyle::new().with_height(Dimension::px(20.0))),
            ),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 600.0, 400.0);
    driver.draw_until_settled();
    let marker = driver.bounds("marker");
    let combo_bounds = driver.bounds("combo");
    (marker.origin.y.as_f32(), combo_bounds.size.height.as_f32())
}

#[test]
fn combobox_compact_is_explicit_marker_not_explicit_height() {
    let (normal_marker_y, normal_trigger_h) = combobox_marker_y(false);
    assert!(
        normal_marker_y > 80.0 && (24.0..=36.0).contains(&normal_trigger_h),
        "normal Combobox with explicit height must still show label/options/error: marker_y={normal_marker_y} trigger_h={normal_trigger_h}"
    );
    let (compact_marker_y, compact_trigger_h) = combobox_marker_y(true);
    assert!(
        (24.0..=36.0).contains(&compact_marker_y) && (24.0..=36.0).contains(&compact_trigger_h),
        "compact variant should hide label/options/error: marker_y={compact_marker_y} trigger_h={compact_trigger_h}"
    );
    assert!(
        normal_marker_y > compact_marker_y + 40.0,
        "normal form combobox should be much taller than compact: normal={normal_marker_y} compact={compact_marker_y}"
    );
}

struct StaticListProbe {
    node: Node,
    theme: ResolvedTheme,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

impl Render for StaticListProbe {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let ctx = RenderContext {
            theme: &self.theme,
            on_action: None,
            scale_factor: 1.0,
        };
        let element = render_node(&self.node, &ctx);
        let slot = self.bounds.clone();
        div()
            .flex()
            .flex_col()
            .size_full()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(first) = bounds.first() {
                    *slot.borrow_mut() = Some(*first);
                }
            })
            .child(element)
    }
}

fn static_list_bounds(node: Node, width: f32, height: f32) -> Bounds<Pixels> {
    let mut app = TestAppContext::single();
    let slot = Rc::new(RefCell::new(None));
    let view = StaticListProbe {
        node,
        theme: ResolvedTheme::light(),
        bounds: slot.clone(),
    };
    let window = app.open_window(size(px(width), px(height)), move |_, _| view);
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
    let bounds = *slot
        .borrow()
        .as_ref()
        .expect("static list bounds should be recorded by prepaint listener");
    bounds
}

fn stateful_list_bounds(node: Node, width: f32, height: f32) -> Bounds<Pixels> {
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Parity").child(node));
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), width, height);
    driver.draw_until_settled();
    driver.bounds("list")
}

#[test]
fn static_and_stateful_list_share_max_height_explicit_size_and_flex_layout() {
    let tall_children = list_items("child", 12, 40.0);
    let cases = [
        (
            "description max-h",
            Node::new("list", Role::List, "List")
                .description("max-h=120")
                .style(NodeStyle::new().with_width(Dimension::Percent(100.0)))
                .children(tall_children.clone()),
            120.0,
        ),
        (
            "description max-h + explicit height",
            Node::new("list", Role::List, "List")
                .description("max-h=480")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .with_height(Dimension::px(150.0)),
                )
                .children(tall_children.clone()),
            150.0,
        ),
        (
            "description max-h + explicit max-height",
            Node::new("list", Role::List, "List")
                .description("max-h=480")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .max_height(Dimension::px(110.0)),
                )
                .children(tall_children.clone()),
            110.0,
        ),
        (
            "description max-h + flex fill",
            Node::new("list", Role::List, "List")
                .description("max-h=480")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .flex_1(true),
                )
                .children(tall_children),
            280.0,
        ),
    ];
    for (name, node, expected_height) in cases {
        let static_bounds = static_list_bounds(node.clone(), 400.0, 280.0);
        let stateful_bounds = stateful_list_bounds(node, 400.0, 280.0);
        assert!(
            approx(static_bounds.size.height.as_f32(), expected_height)
                && approx(stateful_bounds.size.height.as_f32(), expected_height),
            "{name}: static={:?} stateful={:?} expected height {expected_height}",
            static_bounds,
            stateful_bounds
        );
        assert!(
            (static_bounds.size.height.as_f32() - stateful_bounds.size.height.as_f32()).abs() < 1.5,
            "{name}: static/stateful list heights must match: static={:?} stateful={:?}",
            static_bounds,
            stateful_bounds
        );
        assert!(
            approx(static_bounds.size.width.as_f32(), 400.0)
                && approx(stateful_bounds.size.width.as_f32(), 400.0),
            "{name}: list should fill width in both renderers: static={:?} stateful={:?}",
            static_bounds,
            stateful_bounds
        );
    }
}

#[test]
fn expansion_tile_consumes_style_once_without_fallback_double_chrome() {
    let style = NodeStyle::new()
        .background(ColorRef::hex("#20252c"))
        .border(trel_core::Border::all(2.0, ColorRef::hex("#445566")))
        .radius(Radius::Uniform(10.0))
        .padding(Edges::all(Dimension::px(16.0)))
        .gap(Dimension::px(8.0))
        .with_width(Dimension::Percent(100.0));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Expansion")
            .child(
                Node::new("exp", Role::ExpansionTile, "Advanced")
                    .description("Details")
                    .expanded(true)
                    .action(Action::Click)
                    .style(style)
                    .child(
                        Node::new("exp-body", Role::Text, "Body")
                            .style(NodeStyle::new().with_height(Dimension::px(20.0))),
                    ),
            )
            .child(
                Node::new("below", Role::Stack, "Below")
                    .style(NodeStyle::new().with_height(Dimension::px(10.0))),
            ),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 500.0, 400.0);
    driver.draw_until_settled();
    let exp = driver.bounds("exp");
    let below = driver.bounds("below");
    let exp_bottom = exp.origin.y.as_f32() + exp.size.height.as_f32();
    assert!(
        (below.origin.y.as_f32() - exp_bottom).abs() < 2.0,
        "styled ExpansionTile must not get an extra fallback wrapper around it: exp={exp:?} below={below:?}"
    );
    assert!(
        exp.origin.y.as_f32() < 1.0,
        "ExpansionTile should start at the window top without extra wrapper offset: {exp:?}"
    );
    assert!(
        exp.size.height.as_f32() > 60.0 && exp.size.height.as_f32() < 200.0,
        "styled ExpansionTile should apply padding/border/gap once, got height {exp:?}"
    );
}

#[test]
fn gradients_on_component_specific_surfaces_render_without_crashing() {
    let gradient = NodeStyle {
        background: Some(Background::LinearGradient {
            angle: 90.0,
            stops: vec![
                GradientStop {
                    color: ColorRef::hex("#ff0000"),
                    position: 0.0,
                },
                GradientStop {
                    color: ColorRef::hex("#00ff00"),
                    position: 50.0,
                },
                GradientStop {
                    color: ColorRef::hex("#0000ff"),
                    position: 100.0,
                },
            ],
        }),
        ..NodeStyle::new()
    };
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Gradients")
            .child(
                Node::new("card", Role::Card, "Card")
                    .style(gradient.clone().with_height(Dimension::px(50.0))),
            )
            .child(
                Node::new("button", Role::Button, "Button")
                    .style(gradient.clone().with_height(Dimension::px(36.0))),
            )
            .child(Node::new("tag", Role::Tag, "Tag").style(gradient.clone()))
            .child(
                Node::new("item", Role::ListItem, "Item")
                    .style(gradient.clone().with_height(Dimension::px(32.0))),
            )
            .child(Node::new("check", Role::Checkbox, "Check").style(gradient.clone()))
            .child(
                Node::new("table", Role::Table, "Table")
                    .style(gradient.clone())
                    .child(
                        Node::new("row", Role::Row, "Row")
                            .style(gradient.clone())
                            .child(
                                Node::new("cell", Role::Cell, "Cell")
                                    .style(gradient.clone())
                                    .value("Cell"),
                            ),
                    ),
            ),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 600.0, 600.0);
    driver.draw_until_settled();
    for id in ["card", "button", "tag", "item", "check", "table"] {
        let bounds = driver.bounds(id);
        assert!(
            bounds.size.width.as_f32() > 0.0 && bounds.size.height.as_f32() > 0.0,
            "{id} should render with a gradient style: {bounds:?}"
        );
    }
}

#[test]
fn virtual_list_respects_percent_max_height_and_reaches_tail_row() {
    let tree = virtual_list_tree(
        100,
        "virtual max-h=480 item-h=32",
        NodeStyle::new().max_height(Dimension::Percent(50.0)),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 800.0, 600.0);
    driver.draw_until_settled();
    let bounds = driver.bounds("list");
    assert!(
        approx(bounds.size.height.as_f32(), 300.0),
        "50% max_height in a 600px window should bound the List to 300px: {bounds:?}"
    );
    let stats = driver.virtual_stats("list");
    assert!(
        approx(stats.viewport_height, 300.0),
        "virtual config must resolve percentage max_height against parent height: {stats:?}"
    );
    let expected_max = (stats.total_height - 300.0).max(0.0);
    assert!(
        (stats.max_offset - expected_max).abs() < 2.0,
        "max_offset should reflect 300px viewport: expected~{expected_max} stats={stats:?}"
    );
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("list", stats.max_offset, cx)
    });
    driver.draw_until_settled();
    let tail = driver.bounds("row-99");
    let top = tail.origin.y.as_f32();
    let bottom = top + tail.size.height.as_f32();
    let viewport_top = bounds.origin.y.as_f32();
    let viewport_bottom = viewport_top + bounds.size.height.as_f32();
    assert!(
        top >= viewport_top - 1.0 && bottom <= viewport_bottom + 1.0,
        "tail row must scroll into the 300px viewport: tail={tail:?} viewport={bounds:?}"
    );
}

#[test]
fn combobox_compact_word_in_description_does_not_hide_form_chrome() {
    let combo = Node::new("status", Role::Combobox, "Status")
        .description("Choose compact layout")
        .invalid(Some("Required".to_string()));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Combo")
            .child(combo)
            .child(
                Node::new("marker", Role::Stack, "Marker")
                    .style(NodeStyle::new().with_height(Dimension::px(20.0))),
            ),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 600.0, 400.0);
    driver.draw_until_settled();
    let marker_y = driver.bounds("marker").origin.y.as_f32();
    assert!(
        marker_y > 60.0,
        "description text containing `compact` must not hide label/error/options: marker_y={marker_y}"
    );
}

#[test]
fn virtual_list_percent_max_height_uses_parent_content_box() {
    let list = Node::new("list", Role::List, "Rows")
        .description("virtual max-h=480 item-h=32")
        .style(NodeStyle::new().max_height(Dimension::Percent(50.0)))
        .children(list_items("row", 100, 32.0));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Virtual").child(
            Node::new("pane", Role::Stack, "Pane")
                .style(
                    NodeStyle::new()
                        .with_height(Dimension::px(400.0))
                        .padding(Edges::all(Dimension::px(20.0))),
                )
                .child(list),
        ),
    );
    let mut driver = Driver::open_sized(tree, &RenderOptions::default(), 800.0, 600.0);
    driver.draw_until_settled();
    let bounds = driver.bounds("list");
    assert!(
        approx(bounds.size.height.as_f32(), 180.0),
        "50% of the 400px parent content box (minus 40px padding) is 180px: {bounds:?}"
    );
    let stats = driver.virtual_stats("list");
    assert!(
        approx(stats.viewport_height, 180.0),
        "virtual viewport must match the rendered content-box height: {stats:?}"
    );
    let expected_max = (stats.total_height - 180.0).max(0.0);
    assert!(
        (stats.max_offset - expected_max).abs() < 2.0,
        "max_offset should reflect 180px viewport: expected~{expected_max} stats={stats:?}"
    );
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("list", stats.max_offset, cx)
    });
    driver.draw_until_settled();
    let tail = driver.bounds("row-99");
    let top = tail.origin.y.as_f32();
    let bottom = top + tail.size.height.as_f32();
    let viewport_top = bounds.origin.y.as_f32();
    let viewport_bottom = viewport_top + bounds.size.height.as_f32();
    assert!(
        top >= viewport_top - 1.0 && bottom <= viewport_bottom + 1.0,
        "tail row must scroll into the 180px viewport: tail={tail:?} viewport={bounds:?}"
    );
}
