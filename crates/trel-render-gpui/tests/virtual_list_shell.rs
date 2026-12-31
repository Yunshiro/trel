//! Virtualized list behavior inside a flex app shell.

mod support;

use support::Driver;
use trel_core::{Dimension, Edges, Node, NodeStyle, Role, SemanticTree};
use trel_render_gpui::RenderOptions;

fn shell_tree(items: usize) -> SemanticTree {
    let messages: Vec<Node> = (0..items)
        .map(|index| {
            Node::new(
                format!("message-{index}"),
                Role::ListItem,
                format!("Message {index}"),
            )
            .value(format!(
                "Row {index} with enough content to measure as a list row."
            ))
        })
        .collect();
    SemanticTree::new(
        Node::new("window", Role::Window, "Virtual Shell").child(
            Node::new("content", Role::Stack, "Content")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .with_height(Dimension::Percent(100.0))
                        .padding(Edges::all(Dimension::px(12.0)))
                        .gap(Dimension::px(10.0))
                        .align(trel_core::Align::Stretch)
                        .justify(trel_core::Justify::Start),
                )
                .child(
                    Node::new("messages", Role::List, "Messages")
                        .description("virtual max-h=480 stick-bottom item-h=32")
                        .style(
                            NodeStyle::new()
                                .with_width(Dimension::Percent(100.0))
                                .flex_1(true),
                        )
                        .children(messages),
                )
                .child(
                    Node::new("composer", Role::Stack, "Composer").style(
                        NodeStyle::new()
                            .with_width(Dimension::Percent(100.0))
                            .with_height(Dimension::px(110.0))
                            .shrink(0.0),
                    ),
                ),
        ),
    )
}

#[test]
fn virtual_list_shrinks_to_shell_space_and_keeps_composer_visible() {
    let mut driver = Driver::open_sized(shell_tree(200), &RenderOptions::default(), 900.0, 700.0);
    driver.draw_until_settled();
    let list = driver.bounds("messages");
    let composer = driver.bounds("composer");
    let list_x = list.origin.x.as_f32();
    let list_y = list.origin.y.as_f32();
    let list_w = list.size.width.as_f32();
    let list_h = list.size.height.as_f32();
    let comp_y = composer.origin.y.as_f32();
    let comp_h = composer.size.height.as_f32();
    assert!(list_w > 800.0, "list width should fill content: {list_w}");
    // Window 700 - padding 24 - gap 10 - composer 110 = 556 available.
    assert!(
        (list_h - 556.0).abs() < 2.0,
        "virtual list viewport should shrink to remaining shell height, got {list_h}"
    );
    assert!(
        list_y + list_h <= comp_y + 0.5,
        "list must end before composer: list_bottom={} composer_y={comp_y}",
        list_y + list_h
    );
    assert!(
        (comp_h - 110.0).abs() < 1.0 && comp_y + comp_h <= 700.0,
        "composer must keep its fixed height and stay inside window: y={comp_y} h={comp_h}"
    );
    assert!(
        list_x >= 12.0 - 0.5,
        "list should respect shell padding: {list_x}"
    );

    let stats = driver.virtual_stats("messages");
    assert_eq!(stats.total_items, 200);
    assert!(
        (stats.viewport_height - list_h).abs() < 2.0,
        "virtual viewport height should track the flex-sized list: stats={stats:?} bounds_h={list_h}"
    );
    let last = driver
        .view
        .update(&mut driver.cx, |view, _| view.node_bounds("message-199"));
    assert!(
        last.is_some(),
        "stick-bottom should paint the last virtualized row"
    );
}
