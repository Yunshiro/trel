//! Mock-platform layout tests for style-driven container roles and app shells.

use gpui::{px, size, TestAppContext, VisualTestContext};
use trel_core::recipes::chat;
use trel_core::{
    Action, Align, Border, ColorRef, Dimension, Edges, FontSize, Justify, LineHeight, Node,
    NodeStyle, Radius, Role, SemanticTree, TextStyle,
};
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

fn styled_placeholder(id: &str, width: f32, height: f32) -> Node {
    Node::new(id, Role::Stack, "Placeholder").style(
        NodeStyle::new()
            .with_width(Dimension::px(width))
            .with_height(Dimension::px(height)),
    )
}

#[test]
fn scroll_explicit_node_style_consumes_box_padding_gap_and_flex() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Scroll").child(
            Node::new("column", Role::Stack, "Column")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(500.0))
                        .with_height(Dimension::px(300.0))
                        .padding(Edges::all(Dimension::px(10.0)))
                        .gap(Dimension::px(10.0))
                        .align(Align::Stretch)
                        .justify(Justify::Start),
                )
                .child(styled_placeholder("header", 40.0, 30.0))
                .child(
                    Node::new("scroll", Role::Scroll, "Scroll")
                        .description("max-h=400")
                        .style(
                            NodeStyle::new()
                                .background(ColorRef::hex("#112233"))
                                .border(Border::all(1.0, ColorRef::hex("#445566")))
                                .radius(Radius::Uniform(8.0))
                                .padding(Edges::all(Dimension::px(12.0)))
                                .gap(Dimension::px(8.0))
                                .flex_1(true),
                        )
                        .child(styled_placeholder("scroll_a", 40.0, 100.0))
                        .child(styled_placeholder("scroll_b", 40.0, 100.0)),
                ),
        ),
    );
    let bounds = render_bounds(tree, &["column", "scroll", "scroll_a", "scroll_b"]);
    let (cx, cy, _, ch) = bounds[0];
    let (sx, sy, sw, sh) = bounds[1];
    assert!(
        approx(sw, 478.0),
        "Scroll should stretch to the Stack content width (minus 1px borders), got {sw}"
    );
    assert!(
        approx(sh, 238.0),
        "flex_1 Scroll should fill remaining column height (240 minus 1px borders), got {sh}"
    );
    assert!(
        approx(sx, cx + 11.0) && approx(sy, cy + 51.0),
        "Scroll should sit after header/padding/border: scroll=({sx},{sy}) column=({cx},{cy})"
    );
    assert!(
        sy + sh <= cy + ch - 10.0 + 0.5 && sy + sh >= cy + ch - 11.5,
        "Scroll bottom should respect Stack bottom padding/border: scroll_bottom={} column_bottom={}",
        sy + sh,
        cy + ch
    );
    assert!(
        approx(bounds[2].0 - sx, 12.0),
        "Scroll padding should inset children on x, got child_x={} scroll_x={sx}",
        bounds[2].0
    );
    assert!(
        approx(bounds[2].1 - sy, 12.0),
        "Scroll padding should inset children on y, got child_y={} scroll_y={sy}",
        bounds[2].1
    );
    assert!(
        approx(bounds[3].1 - (bounds[2].1 + bounds[2].3), 8.0),
        "Scroll explicit NodeStyle gap should separate children: {bounds:?}"
    );
}

#[test]
fn scroll_defaults_and_style_bounds_preserve_existing_behavior() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Scrolls")
            .child(
                Node::new("default", Role::Scroll, "Default").child(styled_placeholder(
                    "default_child",
                    40.0,
                    500.0,
                )),
            )
            .child(
                Node::new("explicit_height", Role::Scroll, "Height")
                    .description("max-h=300")
                    .style(NodeStyle::new().with_height(Dimension::px(120.0)))
                    .child(styled_placeholder("height_child", 40.0, 500.0)),
            )
            .child(
                Node::new("explicit_max", Role::Scroll, "Max")
                    .description("max-h=300")
                    .style(NodeStyle::new().max_height(Dimension::px(160.0)))
                    .child(styled_placeholder("max_child", 40.0, 500.0)),
            ),
    );
    let bounds = render_bounds(
        tree,
        &[
            "default",
            "explicit_height",
            "explicit_max",
            "height_child",
            "max_child",
        ],
    );
    assert!(
        approx(bounds[0].2, 900.0) && approx(bounds[0].3, 240.0),
        "Scroll without style keeps full width and default max-h 240: {:?}",
        bounds[0]
    );
    assert!(
        approx(bounds[1].3, 120.0),
        "Scroll explicit NodeStyle height should override description max-h: {:?}",
        bounds[1]
    );
    assert!(
        approx(bounds[2].3, 160.0),
        "Scroll explicit NodeStyle max-height should override description max-h: {:?}",
        bounds[2]
    );
    assert!(
        bounds[3].1 >= bounds[1].1 && bounds[4].1 >= bounds[2].1,
        "Scroll children should remain at or inside their viewports: {bounds:?}"
    );
}

#[test]
fn scroll_horizontal_explicit_style_applies_gap_padding_and_size() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Horizontal").child(
            Node::new("hscroll", Role::Scroll, "Horizontal")
                .description("horizontal max-w=600")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(320.0))
                        .with_height(Dimension::px(80.0))
                        .padding(Edges::all(Dimension::px(10.0)))
                        .gap(Dimension::px(14.0))
                        .background(ColorRef::hex("#101010")),
                )
                .child(styled_placeholder("h_a", 60.0, 20.0))
                .child(styled_placeholder("h_b", 60.0, 20.0)),
        ),
    );
    let bounds = render_bounds(tree, &["hscroll", "h_a", "h_b"]);
    let (sx, sy, sw, sh) = bounds[0];
    assert!(
        approx(sw, 320.0) && approx(sh, 80.0),
        "horizontal Scroll explicit width/height should apply: {:?}",
        bounds[0]
    );
    assert!(
        approx(bounds[1].0 - sx, 10.0) && approx(bounds[1].1 - sy, 10.0),
        "horizontal Scroll padding should inset children: {bounds:?}"
    );
    assert!(
        approx(bounds[2].0 - (bounds[1].0 + bounds[1].2), 14.0),
        "horizontal Scroll gap should separate children: {bounds:?}"
    );
}

#[test]
fn positioned_explicit_node_style_consumes_box_and_absolute_offsets() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Positioned").child(
            Node::new("canvas", Role::Stack, "Canvas")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(400.0))
                        .with_height(Dimension::px(300.0))
                        .align(Align::Start)
                        .justify(Justify::Start),
                )
                .child(styled_placeholder("flow", 40.0, 20.0))
                .child(
                    Node::new("pos", Role::Positioned, "Absolute")
                        .description("top=20 left=30")
                        .style(
                            NodeStyle::new()
                                .background(ColorRef::hex("#223344"))
                                .border(Border::all(1.0, ColorRef::hex("#556677")))
                                .radius(Radius::Uniform(6.0))
                                .padding(Edges::all(Dimension::px(10.0)))
                                .gap(Dimension::px(6.0))
                                .with_width(Dimension::px(160.0))
                                .with_height(Dimension::px(80.0)),
                        )
                        .child(styled_placeholder("pos_a", 40.0, 20.0))
                        .child(styled_placeholder("pos_b", 40.0, 20.0)),
                )
                .child(
                    Node::new("badge", Role::Positioned, "Badge")
                        .description("bottom=10 right=15")
                        .style(
                            NodeStyle::new()
                                .background(ColorRef::hex("#aa3300"))
                                .with_width(Dimension::px(50.0))
                                .with_height(Dimension::px(50.0))
                                .with_radius(Radius::Uniform(25.0)),
                        ),
                ),
        ),
    );
    let bounds = render_bounds(tree, &["flow", "pos", "pos_a", "pos_b", "badge"]);
    assert!(
        approx(bounds[0].0, 0.0) && approx(bounds[0].1, 0.0),
        "absolute siblings must not shift normal flow: flow={:?}",
        bounds[0]
    );
    let (px0, py0, pw, ph) = bounds[1];
    assert!(
        (px0 - 30.0).abs() <= 1.5 && (py0 - 20.0).abs() <= 1.5,
        "Positioned offsets should place box at (30,20) (probe excludes border): {bounds:?}"
    );
    assert!(
        (pw - 160.0).abs() <= 2.0 && (ph - 80.0).abs() <= 2.0,
        "Positioned explicit width/height should apply: {bounds:?}"
    );
    assert!(
        approx(bounds[2].0 - px0, 10.0) && approx(bounds[2].1 - py0, 10.0),
        "Positioned padding should inset children: {bounds:?}"
    );
    assert!(
        approx(bounds[3].1 - (bounds[2].1 + bounds[2].3), 6.0),
        "Positioned explicit gap should separate children: {bounds:?}"
    );
    let (bx, by, bw, bh) = bounds[4];
    assert!(
        approx(bx, 400.0 - 15.0 - 50.0) && approx(by, 300.0 - 10.0 - 50.0),
        "bottom/right offsets should resolve from parent edges: badge={:?}",
        bounds[4]
    );
    assert!(approx(bw, 50.0) && approx(bh, 50.0));
}

#[test]
fn layout_roles_consume_explicit_percent_dimensions_padding_gap_and_alignment() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Containers").child(
            Node::new("root", Role::Stack, "Root")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(600.0))
                        .with_height(Dimension::px(500.0))
                        .gap(Dimension::px(10.0))
                        .align(Align::Start)
                        .justify(Justify::Start),
                )
                .child(
                    Node::new("row", Role::Row, "Row")
                        .style(
                            NodeStyle::new()
                                .with_width(Dimension::Percent(50.0))
                                .with_height(Dimension::Percent(50.0))
                                .padding(Edges::all(Dimension::px(8.0)))
                                .gap(Dimension::px(12.0))
                                .align(Align::End)
                                .justify(Justify::Start),
                        )
                        .child(styled_placeholder("row_a", 40.0, 20.0))
                        .child(styled_placeholder("row_b", 40.0, 20.0)),
                )
                .child(
                    Node::new("grid", Role::Grid, "Grid")
                        .description("cols=2 gap=4")
                        .style(
                            NodeStyle::new()
                                .with_width(Dimension::px(400.0))
                                .with_height(Dimension::px(100.0))
                                .padding(Edges::all(Dimension::px(10.0)))
                                .gap(Dimension::px(20.0)),
                        )
                        .child(styled_placeholder("grid_a", 40.0, 20.0))
                        .child(styled_placeholder("grid_b", 40.0, 20.0)),
                )
                .child(
                    Node::new("wrap", Role::Wrap, "Wrap")
                        .style(
                            NodeStyle::new()
                                .with_width(Dimension::px(300.0))
                                .with_height(Dimension::px(100.0))
                                .padding(Edges::all(Dimension::px(10.0)))
                                .gap(Dimension::px(10.0))
                                .align(Align::Start)
                                .justify(Justify::Start),
                        )
                        .child(styled_placeholder("wrap_a", 120.0, 20.0))
                        .child(styled_placeholder("wrap_b", 120.0, 20.0))
                        .child(styled_placeholder("wrap_c", 120.0, 20.0)),
                ),
        ),
    );
    let bounds = render_bounds(
        tree,
        &[
            "row", "row_a", "row_b", "grid", "grid_a", "grid_b", "wrap", "wrap_a", "wrap_b",
            "wrap_c",
        ],
    );
    let (rx, ry, rw, rh) = bounds[0];
    assert!(
        approx(rw, 300.0) && approx(rh, 250.0),
        "Row 50% of 600x500 must be 300x250 (not 100x scaled), got {rw}x{rh}"
    );
    // End alignment in a 250px-tall row with 8px padding: child top = 8 + (250 - 16 - 20).
    assert!(
        approx(bounds[1].0 - rx, 8.0) && approx(bounds[1].1 - ry, 222.0),
        "Row padding/align End should place first child at (8,214): row=({rx},{ry}) child={:?}",
        bounds[1]
    );
    assert!(
        approx(bounds[2].0 - (bounds[1].0 + bounds[1].2), 12.0),
        "Row explicit gap should separate children: {bounds:?}"
    );

    let (gx, gy, gw, gh) = bounds[3];
    assert!(
        approx(gw, 400.0) && approx(gh, 100.0),
        "Grid explicit dimensions should apply: {:?}",
        bounds[3]
    );
    let grid_content = 400.0 - 20.0;
    let track = (grid_content - 20.0) / 2.0;
    assert!(
        approx(bounds[4].0 - gx, 10.0),
        "Grid padding should inset first cell: {bounds:?}"
    );
    assert!(
        approx(bounds[5].0 - bounds[4].0, track + 20.0),
        "Grid NodeStyle gap should override description gap: {bounds:?}"
    );
    assert!(
        bounds[4].0 + bounds[4].2 <= gx + gw + 0.5 && bounds[5].0 + bounds[5].2 <= gx + gw + 0.5,
        "Grid children must stay inside padded grid bounds: {bounds:?}"
    );
    let (wx, wy, ww, wh) = bounds[6];
    assert!(
        approx(ww, 300.0) && approx(wh, 100.0),
        "Wrap explicit dimensions should apply: {:?}",
        bounds[6]
    );
    assert!(
        approx(bounds[7].0 - wx, 10.0) && approx(bounds[7].1 - wy, 10.0),
        "Wrap padding should inset children: {bounds:?}"
    );
    assert!(
        approx(bounds[8].0 - (bounds[7].0 + bounds[7].2), 10.0),
        "Wrap gap should separate items on a row: {bounds:?}"
    );
    assert!(
        bounds[9].1 >= bounds[7].1 + bounds[7].3 + 9.0,
        "third Wrap item should wrap to the next line with explicit gap: {bounds:?}"
    );
    let _ = (gy, gh);
}

#[test]
fn flex_one_children_shrink_on_row_and_stack_cross_axes() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Shrink")
            .child(
                Node::new("hrow", Role::Row, "Horizontal")
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(300.0))
                            .with_height(Dimension::px(100.0))
                            .gap(Dimension::Px(0.0))
                            .align(Align::Stretch),
                    )
                    .child(
                        Node::new("side", Role::Stack, "Side").style(
                            NodeStyle::new()
                                .with_width(Dimension::px(260.0))
                                .with_height(Dimension::Percent(100.0))
                                .shrink(0.0),
                        ),
                    )
                    .child(
                        Node::new("main", Role::Stack, "Main")
                            .style(
                                NodeStyle::new()
                                    .with_height(Dimension::Percent(100.0))
                                    .flex_1(true),
                            )
                            .child(styled_placeholder("wide_content", 400.0, 20.0)),
                    ),
            )
            .child(
                Node::new("vstack", Role::Stack, "Vertical")
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(300.0))
                            .with_height(Dimension::px(200.0))
                            .gap(Dimension::Px(0.0))
                            .align(Align::Stretch)
                            .justify(Justify::Start),
                    )
                    .child(styled_placeholder("vheader", 40.0, 150.0))
                    .child(
                        Node::new("vbody", Role::Row, "Body")
                            .style(NodeStyle::new().flex_1(true))
                            .child(styled_placeholder("tall_content", 40.0, 200.0)),
                    ),
            ),
    );
    let bounds = render_bounds(
        tree,
        &["hrow", "side", "main", "vstack", "vheader", "vbody"],
    );
    let (hx, _, hw, _) = bounds[0];
    let (sx, _, sw, _) = bounds[1];
    let (mx, _, mw, _) = bounds[2];
    assert!(
        approx(sw, 260.0) && approx(sx, hx),
        "fixed sidebar keeps 260px: sidebar={:?} row={:?}",
        bounds[1],
        bounds[0]
    );
    assert!(
        approx(mw, 40.0) && mx + mw <= hx + hw + 0.5,
        "flex_1 Stack child must shrink to remaining Row width (min-width 0): main={:?} row={:?}",
        bounds[2],
        bounds[0]
    );
    let (_, vy, _, vh) = bounds[3];
    let (_, hy, _, hh) = bounds[4];
    let (_, by, _, bh) = bounds[5];
    assert!(
        approx(hy, vy) && approx(hh, 150.0),
        "fixed header keeps 150px: {bounds:?}"
    );
    assert!(
        approx(bh, 50.0) && approx(by, hy + hh),
        "flex_1 Row child must shrink to remaining Stack height (min-height 0): body={:?} stack_h={vh}",
        bounds[5]
    );
}

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

fn dim(name: &str) -> Dimension {
    Dimension::Token(name.to_string())
}

fn clear_color() -> ColorRef {
    token("surface.canvas").with_alpha(0.0)
}

fn clear_border() -> Border {
    Border::all(0.0, clear_color())
}

fn body_text(size: &str, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_size: Some(FontSize::Scale(size.to_string())),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

fn conversation_item(id: &str, title: &str, detail: &str, selected: bool) -> Node {
    let mut style = NodeStyle::new()
        .background(clear_color())
        .foreground(token("sidebar.fg"))
        .border(clear_border())
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::xy(dim("space.sm"), dim("space.xs")))
        .gap(Dimension::Px(2.0))
        .text(body_text("sm", if selected { 500 } else { 400 }, 1.35))
        .state(
            trel_core::StyleState::Hover,
            NodeStyle::new().background(token("sidebar.accent")),
        );
    if selected {
        style = style.background(token("sidebar.accent"));
    }
    Node::new(id, Role::ListItem, title)
        .description(detail)
        .selected(selected)
        .action(Action::Click)
        .style(style)
}

fn chat_workspace_tree() -> SemanticTree {
    let conversations = vec![
        conversation_item(
            "conversation-1",
            "Chat workspace shell",
            "Streaming · 2m",
            true,
        ),
        conversation_item(
            "conversation-2",
            "Composer toolbar polish",
            "Model picker · 1h",
            false,
        ),
        conversation_item(
            "conversation-3",
            "Markdown fences review",
            "Reasoning · yesterday",
            false,
        ),
    ];
    let sidebar = chat::sidebar("sidebar", "T3 Code", conversations);
    let messages = vec![
        chat::user_message(
            "message-1",
            "Turn the streaming chat demo into a reusable full-window workspace.",
        ),
        chat::assistant_message(
            "message-2",
            "## Workspace shell\n\nThe window renders a **Scaffold** with an explicit full-width, full-height style and a horizontal layout row.",
        ),
        chat::user_message(
            "message-3",
            "Add a composer with a model picker, attachment button and stop state.",
        ),
        chat::assistant_message(
            "message-4",
            "Streaming final polish.\n\nAnother paragraph with enough content to make the message list tall.",
        ),
    ];
    let header_style = NodeStyle::new()
        .background(clear_color())
        .foreground(token("text.primary"))
        .border(Border::all(0.0, token("border.default").with_alpha(0.0)))
        .padding(Edges::xy(Dimension::Px(0.0), dim("space.xs")))
        .gap(dim("space.sm"))
        .with_width(Dimension::Percent(100.0))
        .align(Align::Center)
        .justify(Justify::SpaceBetween);
    let header = Node::new("thread/header", Role::Row, "Thread header")
        .style(header_style)
        .child(
            Node::new("thread/title", Role::Heading, "Chat workspace shell")
                .style(NodeStyle::new().text(body_text("lg", 600, 1.25))),
        )
        .child(
            Node::new(
                "thread/status",
                Role::Status,
                "Connected · streaming response",
            )
            .style(NodeStyle::new().foreground(token("text.secondary"))),
        );
    let main_style = NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(clear_border())
        .padding(Edges::all(dim("space.lg")))
        .gap(dim("space.md"))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .min_width(Dimension::Px(0.0))
        .flex_1(true)
        .align(Align::Stretch)
        .justify(Justify::Start);
    let main = Node::new("thread", Role::Stack, "Chat thread")
        .style(main_style)
        .child(header)
        .child(chat::message_list("messages", messages))
        .child(chat::composer(
            "composer",
            "Outline the remaining composer tests.",
        ));
    let layout_style = NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(clear_border())
        .padding(Edges::all(Dimension::Px(0.0)))
        .gap(Dimension::Px(0.0))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .flex_1(true)
        .align(Align::Stretch)
        .justify(Justify::Start);
    let layout = Node::new("workspace/layout", Role::Row, "Workspace layout")
        .style(layout_style)
        .child(sidebar)
        .child(main);
    let shell_style = NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(clear_border())
        .padding(Edges::all(Dimension::Px(0.0)))
        .gap(Dimension::Px(0.0))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .flex_1(true);
    let shell = Node::new("workspace", Role::Scaffold, "T3 Code chat workspace")
        .style(shell_style)
        .child(layout);
    SemanticTree::new(Node::new("app", Role::Window, "T3 Code").child(shell))
}

#[test]
fn chat_workspace_composer_is_visible_and_message_list_shrinks_across_window_sizes() {
    let sizes = [(900.0, 700.0), (1180.0, 820.0), (1440.0, 900.0)];
    let ids = [
        "app",
        "workspace",
        "workspace/layout",
        "sidebar",
        "thread",
        "thread/header",
        "messages",
        "composer",
        "composer/input",
        "composer/toolbar",
        "composer/model",
        "composer/send",
    ];
    let mut list_heights = Vec::new();
    let mut composer_heights = Vec::new();
    for (width, height) in sizes {
        let bounds = render_bounds_sized(chat_workspace_tree(), &ids, width, height);
        let by_id = |id: &str| {
            let index = ids.iter().position(|item| *item == id).unwrap();
            bounds[index]
        };
        for id in ids {
            let (x, y, w, h) = by_id(id);
            assert!(
                w > 0.0 && h > 0.0,
                "{width}x{height}: {id} must have positive bounds, got {:?}",
                by_id(id)
            );
            assert!(
                x >= -0.5 && y >= -0.5 && x + w <= width + 0.5 && y + h <= height + 0.5,
                "{width}x{height}: {id} must stay inside the window, got {:?}",
                by_id(id)
            );
        }
        let (sidebar_x, sidebar_y, sidebar_w, sidebar_h) = by_id("sidebar");
        assert!(
            (258.5..=260.5).contains(&sidebar_w)
                && approx(sidebar_x, 0.0)
                && approx(sidebar_y, 0.0),
            "{width}x{height}: sidebar should be fixed 260px full-height, got {:?}",
            by_id("sidebar")
        );
        assert!(
            approx(sidebar_h, height),
            "{width}x{height}: sidebar height should fill window, got {sidebar_h}"
        );
        let (thread_x, _, thread_w, thread_h) = by_id("thread");
        assert!(
            thread_w > 0.0
                && (258.5..=260.5).contains(&thread_x)
                && approx(thread_x + thread_w, width),
            "{width}x{height}: main panel should fill remaining width: {:?}",
            by_id("thread")
        );
        assert!(
            approx(thread_h, height),
            "{width}x{height}: main panel should fill window height, got {thread_h}"
        );
        let (list_x, list_y, list_w, list_h) = by_id("messages");
        let (comp_x, comp_y, comp_w, comp_h) = by_id("composer");
        assert!(
            list_h > 100.0 && list_h < height,
            "{width}x{height}: message list should shrink to remaining space, got {list_h}"
        );
        assert!(
            list_y + list_h <= comp_y + 0.5,
            "{width}x{height}: message list must not overlap composer: list={:?} composer={:?}",
            by_id("messages"),
            by_id("composer")
        );
        assert!(
            list_x >= thread_x - 0.5 && list_x + list_w <= thread_x + thread_w + 0.5,
            "{width}x{height}: message list must stay inside main panel: {:?}",
            by_id("messages")
        );
        assert!(
            comp_x >= 0.0 && comp_y >= 0.0 && comp_x + comp_w <= width && comp_y + comp_h <= height,
            "{width}x{height}: composer must be inside the window: {:?}",
            by_id("composer")
        );
        let (input_x, input_y, input_w, input_h) = by_id("composer/input");
        let (toolbar_x, toolbar_y, toolbar_w, toolbar_h) = by_id("composer/toolbar");
        assert!(
            input_w > 100.0 && input_h >= 72.0,
            "{width}x{height}: textarea should have a usable size: {:?}",
            by_id("composer/input")
        );
        assert!(
            input_x >= comp_x - 0.5
                && input_y >= comp_y - 0.5
                && input_x + input_w <= comp_x + comp_w + 0.5
                && input_y + input_h <= comp_y + comp_h + 0.5,
            "{width}x{height}: textarea must stay inside composer: input={:?} composer={:?}",
            by_id("composer/input"),
            by_id("composer")
        );
        assert!(
            toolbar_w > 100.0 && toolbar_h >= 28.0 && toolbar_y >= input_y + input_h - 0.5,
            "{width}x{height}: toolbar Row should render under the textarea: toolbar={:?} input={:?}",
            by_id("composer/toolbar"),
            by_id("composer/input")
        );
        assert!(
            toolbar_x >= comp_x - 0.5
                && toolbar_x + toolbar_w <= comp_x + comp_w + 0.5
                && toolbar_y + toolbar_h <= comp_y + comp_h + 0.5,
            "{width}x{height}: toolbar must stay inside composer: toolbar={:?} composer={:?}",
            by_id("composer/toolbar"),
            by_id("composer")
        );
        let (model_x, model_y, model_w, model_h) = by_id("composer/model");
        let (send_x, send_y, send_w, send_h) = by_id("composer/send");
        assert!(
            model_x >= toolbar_x - 0.5
                && model_y >= toolbar_y - 0.5
                && model_x + model_w <= toolbar_x + toolbar_w + 0.5
                && model_y + model_h <= toolbar_y + toolbar_h + 0.5,
            "{width}x{height}: model picker must stay inside toolbar: model={:?} toolbar={:?}",
            by_id("composer/model"),
            by_id("composer/toolbar")
        );
        assert!(
            model_w >= 150.0 && (24.0..=36.0).contains(&model_h),
            "{width}x{height}: model picker should keep compact 180x32 style bounds, got {:?}",
            by_id("composer/model")
        );
        assert!(
            send_x >= toolbar_x - 0.5
                && send_y >= toolbar_y - 0.5
                && send_x + send_w <= toolbar_x + toolbar_w + 0.5
                && send_y + send_h <= toolbar_y + toolbar_h + 0.5
                && send_w > 20.0
                && send_h > 16.0,
            "{width}x{height}: send button must stay inside toolbar: send={:?} toolbar={:?}",
            by_id("composer/send"),
            by_id("composer/toolbar")
        );
        list_heights.push(list_h);
        composer_heights.push(comp_h);
    }
    assert!(
        list_heights[2] > list_heights[1] && list_heights[1] > list_heights[0],
        "message list should grow with window height: {list_heights:?}"
    );
    for height in &composer_heights {
        assert!(
            approx(*height, composer_heights[0]),
            "composer should keep its intrinsic height across window sizes: {composer_heights:?}"
        );
    }
}

#[test]
fn full_app_shell_resizes_without_overflow_or_clipped_composer() {
    let sizes = [(900.0, 700.0), (1180.0, 820.0), (1440.0, 900.0)];
    let ids = [
        "window", "main", "sidebar", "content", "messages", "composer",
    ];
    for (width, height) in sizes {
        let tree = SemanticTree::new(
            Node::new("window", Role::Window, "Shell").child(
                Node::new("main", Role::Row, "Main")
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::Percent(100.0))
                            .with_height(Dimension::Percent(100.0))
                            .flex_1(true)
                            .align(Align::Stretch)
                            .justify(Justify::Start),
                    )
                    .child(
                        Node::new("sidebar", Role::Stack, "Sidebar").style(
                            NodeStyle::new()
                                .with_width(Dimension::Px(260.0))
                                .with_height(Dimension::Percent(100.0))
                                .shrink(0.0),
                        ),
                    )
                    .child(
                        Node::new("content", Role::Stack, "Content")
                            .style(
                                NodeStyle::new()
                                    .with_height(Dimension::Percent(100.0))
                                    .flex_1(true)
                                    .gap(Dimension::Px(12.0))
                                    .padding(Edges::all(Dimension::Px(16.0)))
                                    .align(Align::Stretch)
                                    .justify(Justify::Start),
                            )
                            .child(
                                Node::new("messages", Role::List, "Messages")
                                    .style(
                                        NodeStyle::new()
                                            .with_width(Dimension::Percent(100.0))
                                            .flex_1(true),
                                    )
                                    .children(
                                        (0..12)
                                            .map(|index| {
                                                Node::new(
                                                    format!("message-{index}"),
                                                    Role::ListItem,
                                                    format!("Message {index}"),
                                                )
                                                .value(
                                                    "A message line that should scroll inside the list.",
                                                )
                                            })
                                            .collect(),
                                    ),
                            )
                            .child(
                                Node::new("composer", Role::Stack, "Composer").style(
                                    NodeStyle::new()
                                        .with_width(Dimension::Percent(100.0))
                                        .with_height(Dimension::Px(140.0))
                                        .shrink(0.0),
                                ),
                            ),
                    ),
            ),
        );
        let bounds = render_bounds_sized(tree, &ids, width, height);
        let by_id = |id: &str| {
            let index = ids.iter().position(|item| *item == id).unwrap();
            bounds[index]
        };
        for id in ids {
            let (x, y, w, h) = by_id(id);
            assert!(
                w > 0.0 && h > 0.0,
                "{width}x{height}: {id} must have positive bounds, got {:?}",
                by_id(id)
            );
            assert!(
                x >= -0.5 && y >= -0.5 && x + w <= width + 0.5 && y + h <= height + 0.5,
                "{width}x{height}: {id} overflows window {:?}",
                by_id(id)
            );
        }
        let (main_x, main_y, main_w, main_h) = by_id("main");
        assert!(
            approx(main_x, 0.0)
                && approx(main_y, 0.0)
                && approx(main_w, width)
                && approx(main_h, height),
            "{width}x{height}: app row should fill window: {:?}",
            by_id("main")
        );
        let (side_x, _, side_w, side_h) = by_id("sidebar");
        assert!(
            approx(side_x, 0.0) && approx(side_w, 260.0) && approx(side_h, height),
            "{width}x{height}: sidebar fixed 260px full-height: {:?}",
            by_id("sidebar")
        );
        let (content_x, _, content_w, content_h) = by_id("content");
        assert!(
            content_x >= 260.0 - 0.5 && content_w > 0.0 && approx(content_x + content_w, width),
            "{width}x{height}: content flex_1 should fill remaining width: {:?}",
            by_id("content")
        );
        assert!(
            approx(content_h, height),
            "{width}x{height}: content should fill height: {content_h}"
        );
        let (_, list_y, _, list_h) = by_id("messages");
        let (_, comp_y, _, comp_h) = by_id("composer");
        assert!(
            approx(comp_h, 140.0),
            "{width}x{height}: composer fixed height must stay 140px: {comp_h}"
        );
        assert!(
            list_h > 0.0 && list_y + list_h <= comp_y + 0.5,
            "{width}x{height}: message list should shrink above composer: list={:?} composer={:?}",
            by_id("messages"),
            by_id("composer")
        );
        assert!(
            comp_y + comp_h <= height,
            "{width}x{height}: composer must remain inside window: composer={:?}",
            by_id("composer")
        );
    }
}
