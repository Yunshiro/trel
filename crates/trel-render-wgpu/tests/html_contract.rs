//! Cross-renderer HTML/wgpu contract checks for the shared semantic tree.
//!
//! These tests verify that the HTML preview renderer and the wgpu layout
//! engine accept the same semantic trees and agree on the core Trel Zinc-style
//! geometry (paddings, full-width inputs, control dimensions).

use std::collections::HashSet;

use trel_core::{validate_tree_props, Dimension, Node, NodeStyle, Role, SemanticTree};
use trel_render_html::{render_document, render_document_checked, RenderOptions};
use trel_render_wgpu::snapshot::{fixtures, role_sample_tree};
use trel_render_wgpu::{LayoutEngine, SceneBuilder, Size, TextEngine, WgpuTheme};

fn approx(actual: f32, expected: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= 0.75,
        "{context}: expected {expected}, got {actual}"
    );
}

fn theme_options(dark: bool) -> RenderOptions {
    RenderOptions {
        theme: if dark { Some("dark".to_string()) } else { None },
        theme_tokens: Some(trel_theme::Theme::zinc()),
        strict_props: false,
        external_fonts: false,
        ..RenderOptions::default()
    }
}

#[test]
fn fixtures_are_distinct_and_render_valid_html_and_scenes() {
    let fixtures = fixtures();
    assert!(fixtures.len() >= 3, "expected at least three fixtures");
    let mut names: Vec<&str> = fixtures.iter().map(|fixture| fixture.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(
        names.len(),
        fixtures.len(),
        "fixture names must be distinct"
    );

    for fixture in &fixtures {
        assert!(!fixture.name.is_empty());
        assert!(
            !fixture.tree.root.children.is_empty(),
            "fixture {} has an empty tree",
            fixture.name
        );
        let issues = validate_tree_props(&fixture.tree);
        assert!(
            issues.is_empty(),
            "fixture {} failed strict prop validation: {:?}",
            fixture.name,
            issues
        );

        let checked = render_document_checked(&fixture.tree, &theme_options(false))
            .unwrap_or_else(|issues| panic!("fixture {} invalid: {:?}", fixture.name, issues));
        assert!(checked.contains("<!DOCTYPE html>"));
        assert!(checked.contains("data-node="));
        assert!(!checked.contains("data-trel-prop-diagnostics"));

        let strict_html = render_document(
            &fixture.tree,
            &RenderOptions {
                strict_props: true,
                ..theme_options(false)
            },
        );
        assert!(strict_html.contains("data-node="));
        assert!(!strict_html.contains("data-trel-prop-diagnostics"));

        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let mut text = TextEngine::new();
            let mut engine = LayoutEngine::new();
            let layout = engine.layout(&fixture.tree, &theme, &mut text, fixture.size);
            assert!(
                layout.boxes.len() >= fixture.tree.flatten().len(),
                "fixture {} produced too few layout boxes",
                fixture.name
            );
            assert_eq!(layout.order.len(), fixture.tree.flatten().len());
            let scene = SceneBuilder::build(&fixture.tree, &layout, &theme, &mut text, 1.0);
            assert!(
                !scene.commands.is_empty(),
                "fixture {} produced an empty scene",
                fixture.name
            );
            assert_eq!(scene.size, fixture.size);
        }
    }

    assert!(names.contains(&"dashboard_light"));
    assert!(names.contains(&"form_states"));
    assert!(names.contains(&"chat_workspace"));
}

fn collect_html_hidden_ids(node: &Node, hidden: bool, out: &mut HashSet<String>) {
    let collapse_here = node.role == Role::ExpansionTile && node.state.expanded != Some(true);
    if hidden {
        out.insert(node.id.clone());
    }
    let child_hidden = hidden || collapse_here;
    for child in &node.children {
        collect_html_hidden_ids(child, child_hidden, out);
    }
}

#[test]
fn fixtures_share_semantic_node_ids_between_html_and_layout() {
    for fixture in fixtures() {
        for dark in [false, true] {
            let html = render_document(&fixture.tree, &theme_options(dark));
            assert!(!html.is_empty());
            assert!(html.contains("data-node="));
            let mut text = TextEngine::new();
            let mut engine = LayoutEngine::new();
            let theme = if dark {
                WgpuTheme::dark()
            } else {
                WgpuTheme::light()
            };
            let layout = engine.layout(&fixture.tree, &theme, &mut text, fixture.size);
            assert!(!layout.boxes.is_empty());
            assert!(!layout.order.is_empty());
            let mut html_hidden = HashSet::new();
            collect_html_hidden_ids(&fixture.tree.root, false, &mut html_hidden);

            for (node, _depth) in fixture.tree.flatten() {
                if node.role == Role::Tooltip {
                    // Tooltips are overlay hints and are not laid out inline.
                    continue;
                }
                let attr = format!(r#"data-node="{}""#, node.id);
                if !html_hidden.contains(&node.id) {
                    assert!(
                        html.contains(&attr),
                        "fixture {} scheme {}: HTML missing {attr} ({})",
                        fixture.name,
                        if dark { "dark" } else { "light" },
                        node.role.as_str()
                    );
                }
                assert!(
                    layout.boxes.contains_key(&node.id),
                    "fixture {}: layout missing box for {} ({})",
                    fixture.name,
                    node.id,
                    node.role.as_str()
                );
                assert!(
                    layout.order.iter().any(|id| id == &node.id),
                    "fixture {}: layout order missing {}",
                    fixture.name,
                    node.id
                );
            }
        }
    }
}

#[test]
fn all_94_role_samples_render_html_and_share_layout_ids() {
    let options = RenderOptions {
        strict_props: false,
        ..theme_options(false)
    };
    let strict_options = RenderOptions {
        strict_props: true,
        ..theme_options(false)
    };
    let mut rendered = 0usize;
    for role in Role::ALL {
        let tree = role_sample_tree(role);
        let issues = validate_tree_props(&tree);
        assert!(
            issues.is_empty(),
            "{} sample tree failed strict prop validation: {:?}",
            role.as_str(),
            issues
        );

        // Tolerant render: schema-valid samples must render page markup, not
        // the structured prop-diagnostics document.
        let html = render_document(&tree, &options);
        assert!(!html.is_empty(), "{} produced empty HTML", role.as_str());
        assert!(
            html.len() > 2048,
            "{} tolerant HTML is unexpectedly short: {} bytes",
            role.as_str(),
            html.len()
        );
        assert!(
            html.contains("<!DOCTYPE html>"),
            "{} HTML missing doctype",
            role.as_str()
        );
        assert!(
            html.contains("data-node="),
            "{} HTML missing data-node attributes",
            role.as_str()
        );
        assert!(
            html.contains(r#"data-node="sample""#),
            "{} HTML missing sample node",
            role.as_str()
        );
        assert!(
            !html.contains("data-trel-prop-diagnostics"),
            "{} tolerant HTML emitted prop diagnostics",
            role.as_str()
        );

        // Tolerant checked render: schema-valid samples must succeed and the
        // returned markup should still carry semantic node hooks.
        let checked = render_document_checked(&tree, &options).unwrap_or_else(|issues| {
            panic!("{} checked HTML invalid: {:?}", role.as_str(), issues)
        });
        assert!(
            checked.contains(r#"data-node="sample""#),
            "{} checked HTML missing sample node",
            role.as_str()
        );
        assert!(
            checked.len() > 2048,
            "{} checked HTML is unexpectedly short: {} bytes",
            role.as_str(),
            checked.len()
        );
        assert!(
            !checked.contains("data-trel-prop-diagnostics"),
            "{} checked HTML emitted prop diagnostics",
            role.as_str()
        );

        // Strict props render must also be a real page (no diagnostics
        // document) because every role sample validates strictly.
        let strict_html = render_document(&tree, &strict_options);
        assert!(
            strict_html.contains(r#"data-node="sample""#),
            "{} strict HTML missing sample node",
            role.as_str()
        );
        assert!(
            strict_html.contains("<!DOCTYPE html>"),
            "{} strict HTML missing doctype",
            role.as_str()
        );
        assert!(
            strict_html.len() > 2048,
            "{} strict HTML is unexpectedly short: {} bytes",
            role.as_str(),
            strict_html.len()
        );
        assert!(
            !strict_html.contains("data-trel-prop-diagnostics"),
            "{} strict HTML emitted prop diagnostics instead of page markup",
            role.as_str()
        );

        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(720.0, 560.0));
        assert!(
            layout.boxes.contains_key("sample"),
            "{} layout missing sample node",
            role.as_str()
        );
        for (node, _depth) in tree.flatten() {
            assert!(
                layout.boxes.contains_key(&node.id),
                "{} ({}) layout missing {}",
                role.as_str(),
                node.role.as_str(),
                node.id
            );
        }
        rendered += 1;
    }
    assert_eq!(rendered, 94);
}

#[test]
fn core_layout_contract_matches_html_css() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Contract")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("screen", Role::Screen, "").child(
                    Node::new("card", Role::Card, "Profile").child(
                        Node::new("stack", Role::Stack, "")
                            .description("stretch")
                            .style(NodeStyle::new().gap(Dimension::px(12.0)))
                            .child(Node::new("input", Role::TextInput, "Name").value("Ada"))
                            .child(Node::new("checkbox", Role::Checkbox, "Email").checked(true))
                            .child(Node::new("switch", Role::Switch, "Notifications").checked(true))
                            .child(Node::new("progress", Role::Progress, "Progress").value("50")),
                    ),
                ),
            ),
    );
    assert!(
        validate_tree_props(&tree).is_empty(),
        "contract tree should be schema-valid"
    );

    let html = render_document_checked(&tree, &theme_options(false))
        .expect("contract tree should render checked HTML");
    // Known HTML CSS markers for the Trel Zinc baseline.
    assert!(html.contains(".input"), "HTML should include .input CSS");
    assert!(
        html.contains("width: 100%"),
        "HTML input/select CSS should fill the container"
    );
    assert!(
        html.contains("padding: 24px"),
        "HTML card CSS should use 24px padding"
    );
    assert!(html.contains("data-node=\"input\""));
    assert!(html.contains("data-node=\"switch\""));
    assert!(html.contains("data-node=\"checkbox\""));
    assert!(html.contains("data-node=\"progress\""));

    let theme = WgpuTheme::light();
    let mut text = TextEngine::new();
    let mut engine = LayoutEngine::new();
    let layout = engine.layout(&tree, &theme, &mut text, Size::new(480.0, 360.0));

    let screen = &layout.boxes["screen"];
    approx(screen.rect.x, 0.0, "screen x");
    approx(screen.rect.y, 0.0, "screen y");
    approx(screen.rect.width, 480.0, "screen width");
    approx(screen.rect.height, 360.0, "screen height");
    // Screen theme padding is 24px on every side.
    approx(screen.content_rect.x, 24.0, "screen content x");
    approx(screen.content_rect.y, 24.0, "screen content y");
    approx(screen.content_rect.width, 432.0, "screen content width");
    approx(screen.content_rect.height, 312.0, "screen content height");

    let card = &layout.boxes["card"];
    approx(card.rect.x, 24.0, "card x");
    approx(card.rect.y, 24.0, "card y");
    approx(card.rect.width, 432.0, "card width");
    // Card theme padding matches HTML `.card { padding: 24px }` and the
    // in-flow title reserves 24px line + 16px margin before children.
    approx(card.content_rect.x, 48.0, "card content x");
    approx(card.content_rect.y, 88.0, "card content y");
    approx(card.content_rect.width, 384.0, "card content width");

    let stack = &layout.boxes["stack"];
    approx(stack.content_rect.width, 384.0, "stack content width");

    // Inputs default to width: 100% of their parent content box and use the
    // theme input height (36px, matching HTML Trel Zinc `.input`).
    let input = &layout.boxes["input"];
    approx(input.rect.x, stack.content_rect.x, "input x");
    approx(input.rect.width, stack.content_rect.width, "input width");
    approx(input.rect.height, 36.0, "input height");

    // Selection controls fill the choice row while keeping their 20x20 /
    // 40x24 control tokens inside the wrapper row.
    let checkbox = &layout.boxes["checkbox"];
    approx(
        checkbox.rect.width,
        stack.content_rect.width,
        "checkbox row width",
    );
    assert!(checkbox.rect.height >= 20.0);
    let switch_box = &layout.boxes["switch"];
    approx(
        switch_box.rect.width,
        stack.content_rect.width,
        "switch row width",
    );
    assert!(switch_box.rect.height >= 24.0);

    // Progress fills the parent content width; the 35px field includes the
    // label/value row plus the 6px track.
    let progress = &layout.boxes["progress"];
    approx(
        progress.rect.width,
        stack.content_rect.width,
        "progress width",
    );
    approx(progress.rect.height, 35.0, "progress height");

    // Compare the compiled theme dimensions directly too so this stays tied
    // to the token layer rather than only hard-coded numbers.
    let switch_style = theme.resolve_style(tree.find("switch").unwrap());
    let compiled_width = switch_style.width.expect("switch width token");
    assert_eq!(compiled_width, trel_theme::ResolvedDimension::Px(40.0));
    let checkbox_style = theme.resolve_style(tree.find("checkbox").unwrap());
    assert_eq!(
        checkbox_style.width,
        Some(trel_theme::ResolvedDimension::Px(20.0))
    );
}
