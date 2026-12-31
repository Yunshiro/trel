//! Mock-platform tests proving `NodeStyle`, variant and size reach GPUI layout.

use gpui::{px, size, TestAppContext, VisualTestContext};
use trel_core::{Border, ColorRef, Dimension, Edges, Node, NodeStyle, Radius, Role, SemanticTree};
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
    let mut app = TestAppContext::single();
    let options = RenderOptions::default().size(900.0, 700.0);
    let window = app.open_window(size(px(900.0), px(700.0)), |_, _| {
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

#[test]
fn explicit_node_style_background_radius_padding_and_size_change_gpui_bounds() {
    let styled = Node::new("styled", Role::Button, "Styled").style(
        NodeStyle::new()
            .background(ColorRef::hex("#112233"))
            .foreground(ColorRef::hex("#F0F0F0"))
            .border(Border::all(1.0, ColorRef::hex("#445566")))
            .radius(Radius::Uniform(12.0))
            .padding(Edges::xy(Dimension::px(28.0), Dimension::px(10.0)))
            .with_width(Dimension::px(220.0))
            .with_height(Dimension::px(52.0)),
    );
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Style").child(
        Node::new("screen", Role::Screen, "Style").child(
            Node::new("row", Role::Row, "Actions").children(vec![
                Node::new("plain", Role::Button, "Plain"),
                styled,
                Node::new("padded", Role::Button, "Padded").style(
                    NodeStyle::new().padding(Edges::xy(Dimension::px(32.0), Dimension::px(8.0))),
                ),
            ]),
        ),
    ));
    let bounds = render_bounds(tree, &["plain", "styled", "padded"]);
    let (_, _, plain_w, plain_h) = bounds[0];
    let (_, _, styled_w, styled_h) = bounds[1];
    let (_, _, padded_w, _) = bounds[2];
    assert!(
        (styled_w - 220.0).abs() < 2.0,
        "explicit width should drive GPUI layout, got {styled_w}"
    );
    assert!(
        (styled_h - 52.0).abs() < 2.0,
        "explicit height should drive GPUI layout, got {styled_h}"
    );
    assert!(
        padded_w > plain_w + 8.0,
        "explicit horizontal padding should widen the button: plain={plain_w} padded={padded_w}"
    );
    assert!(
        styled_w > plain_w,
        "styled button should be wider than the default button"
    );
    assert!(
        (plain_h - 36.0).abs() < 2.0,
        "shadcn default button height should be 36px, got {plain_h}"
    );
}

#[test]
fn variant_and_size_change_gpui_geometry() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Variants").child(
            Node::new("screen", Role::Screen, "Variants")
                .child(Node::new("default", Role::Button, "Default"))
                .child(Node::new("lg", Role::Button, "Large").size("lg"))
                .child(Node::new("sm", Role::Button, "Small").size("sm"))
                .child(Node::new("danger", Role::Button, "Delete").variant("destructive"))
                .child(Node::new("card_default", Role::Card, "Default card"))
                .child(Node::new("card_sm", Role::Card, "Small card").size("sm"))
                .child(Node::new("card_lg", Role::Card, "Large card").size("lg")),
        ),
    );
    let bounds = render_bounds(
        tree,
        &[
            "default",
            "lg",
            "sm",
            "danger",
            "card_default",
            "card_sm",
            "card_lg",
        ],
    );
    let heights: Vec<f32> = bounds.iter().map(|b| b.3).collect();
    assert!(
        heights[1] > heights[0] && heights[0] > heights[2],
        "button sizes should be ordered lg > md > sm: {heights:?}"
    );
    assert!(
        (heights[3] - heights[0]).abs() < 2.0,
        "destructive variant keeps default button height"
    );
    let card_w = bounds[4].2;
    let card_sm_w = bounds[5].2;
    let card_lg_w = bounds[6].2;
    assert!(
        card_sm_w < card_lg_w || card_sm_w >= card_w,
        "card sizes should drive padding/geometry: {card_sm_w} / {card_w} / {card_lg_w}"
    );
    // Card size variants change padding: small card height is shorter than
    // the large card height for the same single-line content.
    assert!(
        bounds[5].3 < bounds[6].3,
        "small card should be shorter than large card: {} vs {}",
        bounds[5].3,
        bounds[6].3
    );
}

#[test]
fn selection_controls_keep_label_row_width_unconstrained() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Controls").child(
            Node::new("screen", Role::Screen, "Controls")
                .child(Node::new(
                    "cb",
                    Role::Checkbox,
                    "I agree to the terms and conditions",
                ))
                .child(Node::new("rd", Role::Radio, "Choose the paid annual plan"))
                .child(Node::new(
                    "sw",
                    Role::Switch,
                    "Enable desktop notifications",
                )),
        ),
    );
    let bounds = render_bounds(tree, &["cb", "rd", "sw"]);
    for (id, (_, _, width, height)) in ["cb", "rd", "sw"].iter().zip(bounds.iter()) {
        assert!(
            *width > 80.0,
            "{id} label row must not be constrained to the 16px/36px control box: width={width}"
        );
        assert!(
            *height < 48.0 && *height >= 16.0,
            "{id} row height should fit content, got {height}"
        );
    }
}
