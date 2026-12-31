//! Mock-platform layout tests for style-driven container roles and app shells.

use gpui::{px, size, TestAppContext, VisualTestContext};
use trel_core::{Dimension, Edges, Node, NodeStyle, Role, SemanticTree};
use trel_render_gpui::{RenderOptions, TrelView};

fn bounds_of(
    cx: &mut VisualTestContext,
    view: &gpui::Entity<TrelView>,
    id: &str,
) -> gpui::Bounds<gpui::Pixels> {
    view.update(cx, |view, _| view.node_bounds(id))
        .unwrap_or_else(|| panic!("missing bounds for {id}"))
}

fn render_bounds(tree: SemanticTree, ids: &[&str]) -> Vec<(f32, f32, f32, f32)> {
    render_bounds_sized(tree, ids, 900.0, 700.0)
}

fn render_bounds_sized(
    tree: SemanticTree,
    ids: &[&str],
    width: f32,
    height: f32,
) -> Vec<(f32, f32, f32, f32)> {
    let mut app = TestAppContext::single();
    let options = RenderOptions::default().size(width, height);
    let window = app.open_window(size(px(width), px(height)), |_, _| {
        TrelView::new(tree, &options)
    });
    let view = window.root(&mut app).expect("window root view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    ids.iter()
        .map(|id| {
            let bounds = bounds_of(&mut cx, &view, id);
            (
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
            )
        })
        .collect()
}

fn placeholder(id: &str) -> Node {
    Node::new(id, Role::Stack, "Placeholder").style(
        NodeStyle::new()
            .with_width(Dimension::px(40.0))
            .with_height(Dimension::px(20.0)),
    )
}

fn approx(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1.0
}

#[test]
fn row_explicit_node_style_gap_changes_child_positions() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Rows")
            .child(
                Node::new("row_default", Role::Row, "Default")
                    .child(placeholder("default_a"))
                    .child(placeholder("default_b")),
            )
            .child(
                Node::new("row_styled", Role::Row, "Styled")
                    .style(NodeStyle::new().gap(Dimension::px(32.0)))
                    .child(placeholder("styled_a"))
                    .child(placeholder("styled_b")),
            ),
    );
    let bounds = render_bounds(
        tree,
        &[
            "row_default",
            "default_a",
            "default_b",
            "row_styled",
            "styled_a",
            "styled_b",
        ],
    );
    let (_, _, _, _) = bounds[0];
    let default_gap = bounds[2].0 - (bounds[1].0 + bounds[1].2);
    let styled_gap = bounds[5].0 - (bounds[4].0 + bounds[4].2);
    assert!(
        approx(default_gap, 8.0),
        "default layout row gap should stay spacing.sm, got {default_gap}"
    );
    assert!(
        approx(styled_gap, 32.0),
        "explicit NodeStyle gap should drive Row layout, got {styled_gap}"
    );
    assert!(
        bounds[5].0 > bounds[2].0 + 16.0,
        "styled row's second child should shift right: {bounds:?}"
    );
}

#[test]
fn stack_explicit_node_style_align_justify_and_gap_change_child_positions() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Stack").child(
            Node::new("stack", Role::Stack, "Styled")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(300.0))
                        .with_height(Dimension::px(200.0))
                        .padding(Edges::all(Dimension::px(10.0)))
                        .gap(Dimension::px(24.0))
                        .align(trel_core::Align::Center)
                        .justify(trel_core::Justify::End),
                )
                .child(placeholder("first"))
                .child(placeholder("second")),
        ),
    );
    let bounds = render_bounds(tree, &["stack", "first", "second"]);
    let (sx, sy, sw, sh) = bounds[0];
    let (fx, fy, fw, fh) = bounds[1];
    let (_, sy2, _, _) = bounds[2];
    assert!(
        approx(sx, 0.0) && approx(sy, 0.0),
        "stack origin should be at window origin: {bounds:?}"
    );
    assert!(
        (sw - 300.0).abs() < 1.5 && (sh - 200.0).abs() < 1.5,
        "explicit stack size should apply: {bounds:?}"
    );
    // align Center inside 300px width minus 10px padding each side: content box
    // is 280px and the 40px child is centered at 10 + (280-40)/2 = 130.
    assert!(
        approx(fx, sx + 130.0),
        "explicit align should center children: first={fx} stack={sx} width={sw}"
    );
    // flex column justify_end inside 200px height with padding 10: the two
    // 20px children with 24px gap occupy 84px ending at 190.
    assert!(
        approx(fy, sy + 126.0) && approx(sy2, sy + 170.0),
        "explicit justify/gap should place children at the end: first_y={fy} second_y={sy2}"
    );
    assert!(
        approx(sy2 - (fy + fh), 24.0),
        "explicit stack gap should be 24: first={fy}/{fh} second={sy2}"
    );
    let _ = fw;
}

#[test]
fn grid_explicit_node_style_gap_overrides_prop_gap_and_prop_still_works() {
    let grid = |id: &str, gap: Option<Dimension>| {
        let mut style = NodeStyle::new().with_width(Dimension::px(500.0));
        if let Some(gap) = gap {
            style = style.gap(gap);
        }
        Node::new(id, Role::Grid, "Grid")
            .description("cols=2 gap=16")
            .style(style)
            .child(placeholder(&format!("{id}_a")))
            .child(placeholder(&format!("{id}_b")))
    };
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Grid")
            .child(grid("prop", None))
            .child(grid("styled", Some(Dimension::px(40.0)))),
    );
    let bounds = render_bounds(
        tree,
        &["prop", "prop_a", "prop_b", "styled", "styled_a", "styled_b"],
    );
    // 500px wide grid, 2 columns: track width = (500 - gap) / 2; the second
    // column starts at track + gap (258px for gap=16, 270px for gap=40).
    let prop_pitch = bounds[2].0 - bounds[1].0;
    let styled_pitch = bounds[5].0 - bounds[4].0;
    assert!(
        approx(prop_pitch, 258.0),
        "description prop gap should still drive Grid when no NodeStyle gap is set, got {prop_pitch}"
    );
    assert!(
        approx(styled_pitch, 270.0),
        "explicit NodeStyle gap should override description prop gap, got {styled_pitch}"
    );
    assert!(
        styled_pitch > prop_pitch + 10.0,
        "larger explicit Grid gap should move the second child right: {prop_pitch} vs {styled_pitch}"
    );
}

#[test]
fn padding_explicit_node_style_padding_overrides_description_prop() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Padding").child(
            Node::new("padding", Role::Padding, "Padding")
                .description("p=10")
                .style(NodeStyle::new().padding(Edges::all(Dimension::px(40.0))))
                .child(placeholder("child")),
        ),
    );
    let bounds = render_bounds(tree, &["padding", "child"]);
    let (px0, py0, _, _) = bounds[0];
    let (cx0, cy0, _, _) = bounds[1];
    assert!(
        approx(cx0 - px0, 40.0),
        "explicit NodeStyle padding should override p=10: child_x={cx0} padding_x={px0}"
    );
    assert!(
        approx(cy0 - py0, 40.0),
        "explicit NodeStyle padding should override p=10: child_y={cy0} padding_y={py0}"
    );
}

#[test]
fn window_screen_tree_fills_window_width_and_height() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Shell")
            .child(Node::new("screen", Role::Screen, "Screen").child(placeholder("child"))),
    );
    let bounds = render_bounds(tree, &["screen", "child"]);
    let (sx, sy, sw, sh) = bounds[0];
    assert!(
        approx(sx, 0.0) && approx(sy, 0.0),
        "screen origin: {bounds:?}"
    );
    assert!(
        approx(sw, 900.0),
        "Window->Screen must fill the 900px window width without a 1120px cap, got {sw}"
    );
    assert!(
        approx(sh, 700.0),
        "Window->Screen must fill the available window height, got {sh}"
    );
    // Default Screen padding stays 24px.
    assert!(
        approx(bounds[1].0, 24.0) && approx(bounds[1].1, 24.0),
        "default Screen padding should be 24px, got child at ({}, {})",
        bounds[1].0,
        bounds[1].1
    );
}

#[test]
fn window_explicit_node_style_padding_and_gap_apply_to_children() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Shell")
            .style(
                NodeStyle::new()
                    .padding(Edges::all(Dimension::px(12.0)))
                    .gap(Dimension::px(20.0)),
            )
            .child(
                Node::new("first", Role::Scaffold, "First").style(
                    NodeStyle::new()
                        .with_width(Dimension::px(100.0))
                        .with_height(Dimension::px(30.0)),
                ),
            )
            .child(
                Node::new("second", Role::Scaffold, "Second").style(
                    NodeStyle::new()
                        .with_width(Dimension::px(100.0))
                        .with_height(Dimension::px(30.0)),
                ),
            ),
    );
    let bounds = render_bounds(tree, &["first", "second"]);
    assert!(
        approx(bounds[0].0, 12.0) && approx(bounds[0].1, 12.0),
        "Window NodeStyle padding should offset children: {:?}",
        bounds[0]
    );
    assert!(
        approx(bounds[1].1 - (bounds[0].1 + bounds[0].3), 20.0),
        "Window NodeStyle gap should separate children: {:?}",
        bounds
    );
}

#[test]
fn screen_explicit_node_style_padding_and_gap_override_defaults() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Shell").child(
            Node::new("screen", Role::Screen, "Screen")
                .style(
                    NodeStyle::new()
                        .padding(Edges::all(Dimension::px(8.0)))
                        .gap(Dimension::px(30.0)),
                )
                .child(placeholder("first"))
                .child(placeholder("second")),
        ),
    );
    let bounds = render_bounds(tree, &["screen", "first", "second"]);
    let (sx, sy, _, _) = bounds[0];
    let (fx, fy, _, fh) = bounds[1];
    let (_, sy2, _, _) = bounds[2];
    assert!(
        approx(fx - sx, 8.0) && approx(fy - sy, 8.0),
        "explicit Screen padding should override 24px defaults: screen=({sx},{sy}) first=({fx},{fy})"
    );
    assert!(
        approx(sy2 - (fy + fh), 30.0),
        "explicit Screen gap should override 16px default: first_y={fy} first_h={fh} second_y={sy2}"
    );
}

#[test]
fn window_scaffold_tree_fills_height_and_consumes_node_style() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Shell").child(
            Node::new("scaffold", Role::Scaffold, "Scaffold")
                .style(
                    NodeStyle::new()
                        .padding(Edges::all(Dimension::px(12.0)))
                        .gap(Dimension::px(10.0)),
                )
                .child(placeholder("top"))
                .child(placeholder("body")),
        ),
    );
    let bounds = render_bounds(tree, &["scaffold", "top", "body"]);
    let (sx, sy, sw, sh) = bounds[0];
    assert!(
        approx(sx, 0.0) && approx(sy, 0.0),
        "scaffold origin: {bounds:?}"
    );
    assert!(
        approx(sw, 900.0) && approx(sh, 700.0),
        "Window->Scaffold must fill the window, got {sw}x{sh}"
    );
    assert!(
        approx(bounds[1].0 - sx, 12.0) && approx(bounds[1].1 - sy, 12.0),
        "Scaffold explicit padding should apply, child={:?}",
        bounds[1]
    );
    assert!(
        approx(bounds[2].1 - (bounds[1].1 + bounds[1].3), 10.0),
        "Scaffold explicit gap should apply: {bounds:?}"
    );
}

#[test]
fn card_wide_and_padding_stay_within_grid_and_row_bounds() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Cards").child(
            Node::new("screen", Role::Screen, "Screen")
                .child(
                    Node::new("grid", Role::Grid, "Grid")
                        .description("cols=2 gap=16")
                        .children(vec![
                            Node::new("card_wide", Role::Card, "Wide card")
                                .description("wide")
                                .child(Node::new("card_wide/body", Role::Text, "Body")),
                            Node::new("card_padded", Role::Card, "Padded card")
                                .description("wide")
                                .style(NodeStyle::new().padding(Edges::all(Dimension::px(36.0)))),
                        ]),
                )
                .child(Node::new("row", Role::Row, "Row").children(vec![
                    Node::new("row_card_a", Role::Card, "Row card A").description("wide"),
                    Node::new("row_card_b", Role::Card, "Row card B").description("wide"),
                ])),
        ),
    );
    let bounds = render_bounds(
        tree,
        &[
            "grid",
            "card_wide",
            "card_padded",
            "row",
            "row_card_a",
            "row_card_b",
        ],
    );
    let (gx, _, gw, _) = bounds[0];
    let grid_right = gx + gw;
    for (label, b) in [("card_wide", bounds[1]), ("card_padded", bounds[2])] {
        assert!(
            b.0 >= gx - 0.5 && b.0 + b.2 <= grid_right + 0.5,
            "{label} must stay within Grid bounds: card={b:?} grid=({gx}, width {gw})"
        );
        assert!(
            b.0 + b.2 <= 900.5,
            "{label} right edge must stay within the window: {b:?}"
        );
    }
    let (rx, _, rw, _) = bounds[3];
    let row_right = rx + rw;
    for (label, b) in [("row_card_a", bounds[4]), ("row_card_b", bounds[5])] {
        assert!(
            b.0 >= rx - 0.5 && b.0 + b.2 <= row_right + 0.5,
            "{label} must stay within Row bounds: card={b:?} row=({rx}, width {rw})"
        );
    }
}
