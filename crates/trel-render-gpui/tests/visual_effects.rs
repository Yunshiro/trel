//! W3 + W2 visual effect/text style parity tests on the mock platform.
//!
//! Field-level GPUI mapping assertions live in `components::style` unit tests
//! (they can inspect `StyleRefinement` directly); this integration file checks
//! the public theme-resolution and mock-platform rendering paths.

mod support;

use support::Driver;
use trel_core::{
    Background, Border, BorderSides, BorderStyle, ColorRef, Dimension, Edges, GradientStop,
    LineHeight, Node, NodeStyle, Radius, Role, SemanticTree, TextStyle, Truncate,
};
use trel_render_gpui::{RenderOptions, ResolvedTheme};
use trel_theme::{CompiledBackground, CompiledFontSize, ResolvedDimension};

#[test]
fn compiled_gradient_preserves_angle_stops_and_solid_stays_solid() {
    let theme = ResolvedTheme::light();
    let gradient = Node::new("gradient", Role::Row, "Gradient").style(NodeStyle {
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
    });
    let compiled = theme.resolve_style(&gradient);
    let Some(CompiledBackground::LinearGradient { angle, stops }) = compiled.background else {
        panic!("expected compiled linear gradient");
    };
    assert!((angle - 90.0).abs() < 0.001);
    assert_eq!(stops.len(), 3);
    assert_eq!(
        stops[0].color,
        trel_theme::ResolvedColor::new(0xff, 0, 0, 1.0)
    );
    assert_eq!(
        stops[2].color,
        trel_theme::ResolvedColor::new(0, 0, 0xff, 1.0)
    );
    assert!((stops[1].position - 50.0).abs() < 0.001);

    let solid = Node::new("solid", Role::Row, "Solid")
        .style(NodeStyle::new().background(ColorRef::hex("#112233")));
    assert!(matches!(
        theme.resolve_style(&solid).background,
        Some(CompiledBackground::Color(_))
    ));
}

#[test]
fn visual_effect_and_text_style_nodes_render_under_mock_platform() {
    let gradient = Node::new("gradient", Role::Row, "Gradient").style(
        NodeStyle {
            background: Some(Background::LinearGradient {
                angle: 0.0,
                stops: vec![
                    GradientStop {
                        color: ColorRef::hex("#112233"),
                        position: 0.0,
                    },
                    GradientStop {
                        color: ColorRef::hex("#445566"),
                        position: 100.0,
                    },
                ],
            }),
            border: Some(Border {
                width: Some(2.0),
                color: Some(ColorRef::hex("#a1a1aa")),
                style: Some(BorderStyle::Dashed),
                sides: Some(BorderSides {
                    top: true,
                    right: false,
                    bottom: true,
                    left: false,
                }),
            }),
            radius: Some(Radius::Corners {
                top_left: Some(4.0),
                top_right: Some(8.0),
                bottom_right: Some(12.0),
                bottom_left: Some(16.0),
            }),
            opacity: Some(0.8),
            ..NodeStyle::new()
        }
        .with_width(Dimension::px(240.0))
        .with_height(Dimension::px(120.0)),
    );

    let half = Node::new("half", Role::Row, "Half").style(
        NodeStyle::new()
            .with_width(Dimension::Percent(50.0))
            .with_height(Dimension::Percent(50.0))
            .padding(Edges::xy(Dimension::Percent(5.0), Dimension::px(8.0))),
    );

    let clamped = Node::new("clamped", Role::Stack, "Clamped box")
        .style(NodeStyle::new().with_width(Dimension::px(160.0)))
        .child(
            Node::new("clamped_text", Role::Text, "Clamped line 1\nline 2\nline 3").style(
                NodeStyle::new().text(TextStyle {
                    font_size: None,
                    line_height: Some(LineHeight::Multiple(1.5)),
                    truncate: Some(Truncate::Clamp(2)),
                    ..TextStyle::default()
                }),
            ),
        );

    let ellipsis = Node::new("ellipsis", Role::Stack, "Ellipsis box")
        .style(NodeStyle::new().with_width(Dimension::px(120.0)))
        .child(
            Node::new("ellipsis_text", Role::Text, "A very long single line").style(
                NodeStyle::new().text(TextStyle {
                    truncate: Some(Truncate::Ellipsis),
                    ..TextStyle::default()
                }),
            ),
        );

    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Effects").child(
            Node::new("root", Role::Stack, "Root")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(600.0))
                        .with_height(Dimension::px(600.0))
                        .gap(Dimension::px(12.0)),
                )
                .children(vec![gradient, half, clamped, ellipsis]),
        ),
    );

    let mut driver = Driver::open(tree, &RenderOptions::default().size(900.0, 700.0));
    driver.draw();

    let gradient_bounds = driver.bounds("gradient");
    assert!(
        (gradient_bounds.size.width.as_f32() - 240.0).abs() < 2.0,
        "gradient width: {gradient_bounds:?}"
    );
    // The 2px top/bottom dashed border and flex shrink keep the painted height
    // close to the declared 120px; exact pixel mapping is asserted in unit tests.
    let gradient_height = gradient_bounds.size.height.as_f32();
    assert!(
        (100.0..=122.0).contains(&gradient_height),
        "gradient height should follow declared 120px: {gradient_bounds:?}"
    );

    let half_bounds = driver.bounds("half");
    assert!(
        (half_bounds.size.width.as_f32() - 300.0).abs() < 4.0,
        "50% width of 600px root, got {half_bounds:?}"
    );
    assert!(
        (half_bounds.size.height.as_f32() - 300.0).abs() < 4.0,
        "50% height of 600px root, got {half_bounds:?}"
    );

    // Clamped/ellipsized text nodes must render and be measurable.
    let clamped_bounds = driver.bounds("clamped");
    assert!((clamped_bounds.size.width.as_f32() - 160.0).abs() < 2.0);
    let ellipsis_bounds = driver.bounds("ellipsis");
    assert!((ellipsis_bounds.size.width.as_f32() - 120.0).abs() < 2.0);
}

#[test]
fn light_and_dark_tokens_resolve_border_focus_ring_and_destructive_variants() {
    let focused = trel_core::NodeState {
        focused: true,
        ..Default::default()
    };
    let input = Node::new("email", Role::TextInput, "Email").style(
        NodeStyle::new()
            .border(Border {
                width: Some(1.0),
                color: Some(ColorRef::token("border.default")),
                style: Some(BorderStyle::Solid),
                sides: None,
            })
            .radius(Radius::Uniform(8.0)),
    );

    let light = ResolvedTheme::light();
    let light_input = light.resolve_style(&input);
    assert_eq!(
        light_input.background,
        Some(CompiledBackground::Color(trel_theme::ResolvedColor::new(
            0xff, 0xff, 0xff, 1.0
        )))
    );
    assert_eq!(
        light_input.border.and_then(|border| border.color),
        Some(trel_theme::ResolvedColor::new(0xe4, 0xe4, 0xe7, 1.0))
    );
    assert_eq!(light_input.height, Some(ResolvedDimension::Px(36.0)));

    let light_focus =
        light
            .style_resolver()
            .resolve(Role::TextInput, None, None, &focused, input.style.as_ref());
    assert_eq!(
        light_focus
            .shadow
            .as_ref()
            .map(|shadow| shadow.css.as_str()),
        Some("0 0 0 3px rgba(161, 161, 170, 0.5)")
    );
    assert_eq!(
        light_focus.border.and_then(|border| border.color),
        Some(trel_theme::ResolvedColor::new(0xa1, 0xa1, 0xaa, 1.0))
    );

    let dark = ResolvedTheme::dark();
    let dark_input = dark.resolve_style(&input);
    assert_eq!(
        dark_input.background,
        Some(CompiledBackground::Color(trel_theme::ResolvedColor::new(
            0x09, 0x09, 0x0b, 1.0
        )))
    );
    assert_eq!(
        dark_input.border.and_then(|border| border.color),
        Some(trel_theme::ResolvedColor::new(0x27, 0x27, 0x2a, 1.0))
    );
    let dark_focus =
        dark.style_resolver()
            .resolve(Role::TextInput, None, None, &focused, input.style.as_ref());
    assert_eq!(
        dark_focus.shadow.as_ref().map(|shadow| shadow.css.as_str()),
        Some("0 0 0 3px rgba(212, 212, 216, 0.35)")
    );
    assert_eq!(
        dark_focus.border.and_then(|border| border.color),
        Some(trel_theme::ResolvedColor::new(0xd4, 0xd4, 0xd8, 1.0))
    );

    let destructive = Node::new("delete", Role::Button, "Delete").variant("destructive");
    for theme in [&light, &dark] {
        let compiled = theme.resolve_style(&destructive);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(trel_theme::ResolvedColor::new(
                0xef, 0x44, 0x44, 1.0
            )))
        );
        assert_eq!(
            compiled.border.and_then(|border| border.color),
            Some(trel_theme::ResolvedColor::new(0xef, 0x44, 0x44, 1.0))
        );
    }

    let default_button = Node::new("save", Role::Button, "Save");
    assert_eq!(
        light.resolve_style(&default_button).background,
        Some(CompiledBackground::Color(trel_theme::ResolvedColor::new(
            0x18, 0x18, 0x1b, 1.0
        )))
    );
    assert_eq!(
        dark.resolve_style(&default_button).background,
        Some(CompiledBackground::Color(trel_theme::ResolvedColor::new(
            0xfa, 0xfa, 0xfa, 1.0
        )))
    );
}

#[test]
fn text_style_compilation_keeps_clamp_line_height_and_font_size_fallback() {
    let theme = ResolvedTheme::light();
    let clamped =
        Node::new("clamped", Role::Stack, "Body").style(NodeStyle::new().text(TextStyle {
            font_size: None,
            line_height: Some(LineHeight::Multiple(1.5)),
            truncate: Some(Truncate::Clamp(3)),
            ..TextStyle::default()
        }));
    let compiled = theme.resolve_style(&clamped);
    let text = compiled.text.expect("text style");
    assert_eq!(text.font_size, None);
    assert_eq!(text.line_height, Some(LineHeight::Multiple(1.5)));
    assert_eq!(text.truncate, Some(Truncate::Clamp(3)));

    let px_text =
        Node::new("fixed", Role::Stack, "Fixed").style(NodeStyle::new().text(TextStyle {
            font_size: Some(trel_core::FontSize::Px(18.0)),
            line_height: Some(LineHeight::Multiple(1.5)),
            ..TextStyle::default()
        }));
    let compiled = theme.resolve_style(&px_text);
    let text = compiled.text.expect("text style");
    assert_eq!(text.font_size, Some(CompiledFontSize::Px(18.0)));
    assert_eq!(text.line_height, Some(LineHeight::Multiple(1.5)));

    // Explicit pixel line height stays as declared.
    let fixed = Node::new("fixed-line", Role::Stack, "Fixed line").style(NodeStyle::new().text(
        TextStyle {
            line_height: Some(LineHeight::Px(22.0)),
            ..TextStyle::default()
        },
    ));
    assert_eq!(
        theme
            .resolve_style(&fixed)
            .text
            .and_then(|text| text.line_height),
        Some(LineHeight::Px(22.0))
    );
}
