//! End-to-end integration tests for the renderer (layout + scene + input +
//! accessibility + real wgpu offscreen painting).

use trel_core::{Action, ColorRef, Dimension, Edges, Node, NodeStyle, Role, SemanticTree};
use trel_render_wgpu::{
    fixtures, render_fixture, verify_fixture_has_ink, ColorScheme, InputEvent, NativeRenderer,
    SceneCommand, Size, WgpuRenderer, WgpuTheme,
};

#[test]
fn click_button_through_renderer_input_emits_action() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0))
                    .padding(Edges::all(Dimension::Px(16.0))),
            )
            .child(
                Node::new("go", Role::Button, "Go")
                    .action(Action::Click)
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(120.0))
                            .with_height(Dimension::px(40.0)),
                    ),
            ),
    );
    let mut renderer = NativeRenderer::new(
        tree,
        &trel_theme::Theme::shadcn_zinc(),
        ColorScheme::Light,
        1.0,
    );
    let layout = renderer.layout(Size::new(400.0, 300.0));
    let button = layout.boxes.get("go").expect("button layout");
    let center = button.rect.center();
    let events = renderer.handle_event(
        InputEvent::PointerDown {
            position: center,
            button: trel_render_wgpu::PointerButton::Primary,
        },
        &layout,
    );
    assert!(events.is_empty());
    let events = renderer.handle_event(
        InputEvent::PointerUp {
            position: center,
            button: trel_render_wgpu::PointerButton::Primary,
        },
        &layout,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "go");
    assert_eq!(events[0].action, Action::Click);
}

#[test]
fn typed_text_is_rendered_into_scene_without_mutating_host_tree() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0))
                    .padding(Edges::all(Dimension::Px(16.0))),
            )
            .child(
                Node::new("name", Role::TextInput, "Name")
                    .value("Ada")
                    .action(Action::SetText)
                    .style(NodeStyle::new().with_width(Dimension::Percent(100.0))),
            ),
    );
    let mut renderer = NativeRenderer::new(
        tree.clone(),
        &trel_theme::Theme::shadcn_zinc(),
        ColorScheme::Light,
        1.0,
    );
    let layout = renderer.layout(Size::new(400.0, 200.0));
    let input = layout.boxes.get("name").expect("input layout");
    let pos = input.rect.center();
    renderer.handle_event(
        InputEvent::PointerDown {
            position: pos,
            button: trel_render_wgpu::PointerButton::Primary,
        },
        &layout,
    );
    renderer.handle_event(
        InputEvent::PointerUp {
            position: pos,
            button: trel_render_wgpu::PointerButton::Primary,
        },
        &layout,
    );
    let events = renderer.handle_event(
        InputEvent::KeyPress {
            key: trel_render_wgpu::Key::Character('!'),
            modifiers: Default::default(),
            text: Some("!".to_string()),
        },
        &layout,
    );
    assert!(events.iter().any(|event| event.action == Action::SetText));
    let edited = renderer.tree_with_edits();
    assert_eq!(edited.find("name").unwrap().value.as_deref(), Some("Ada!"));
    assert_eq!(tree.find("name").unwrap().value.as_deref(), Some("Ada"));
    let (_layout, scene) = renderer.build_scene(Size::new(400.0, 200.0), 1.0);
    assert!(scene.commands.iter().any(|command| matches!(
        command,
        SceneCommand::Text(text) if text.text == "Ada!"
    )));
}

#[test]
fn scroll_offset_translates_scene_children_but_keeps_viewport_clip() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Scroll")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("scroll", Role::Scroll, "")
                    .description("max-h=100")
                    .style(NodeStyle::new().with_width(Dimension::px(200.0)))
                    .child(
                        Node::new("content", Role::Stack, "").style(
                            NodeStyle::new()
                                .with_height(Dimension::px(500.0))
                                .background(ColorRef::token("surface.subtle")),
                        ),
                    ),
            ),
    );
    let mut renderer = NativeRenderer::new(
        tree,
        &trel_theme::Theme::shadcn_zinc(),
        ColorScheme::Light,
        1.0,
    );
    let layout = renderer.layout(Size::new(300.0, 300.0));
    let scroll = layout.boxes.get("scroll").expect("scroll layout");
    assert_eq!(scroll.rect.height, 100.0);
    let content_before = layout.boxes.get("content").unwrap().rect.y;
    let events = renderer.handle_event(
        InputEvent::Scroll {
            position: scroll.rect.center(),
            delta_x: 0.0,
            delta_y: 60.0,
        },
        &layout,
    );
    assert!(events.is_empty());
    assert_eq!(renderer.scroll_offset("scroll").y, 60.0);
    let (layout_after, scene) = renderer.build_scene(Size::new(300.0, 300.0), 1.0);
    let content_after = layout_after.boxes.get("content").unwrap().rect.y;
    assert_eq!(
        content_before, content_after,
        "layout boxes keep model coordinates"
    );
    let content_command = scene
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Rect(rect) if rect.rect.height == 500.0 => Some(rect),
            _ => None,
        })
        .expect("content rect command");
    assert_eq!(content_command.rect.y, content_before - 60.0);
    assert_eq!(content_command.clip, Some(scroll.rect));
}

#[test]
fn accessibility_tree_uses_layout_bounds_and_stable_ids() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .child(Node::new("go", Role::Button, "Go").action(Action::Click)),
    );
    let mut renderer = NativeRenderer::new(
        tree,
        &trel_theme::Theme::shadcn_zinc(),
        ColorScheme::Light,
        2.0,
    );
    let layout = renderer.layout(Size::new(200.0, 100.0));
    let a11y = renderer.accessibility_tree(&layout);
    let id = trel_render_wgpu::node_id_for("go");
    assert_eq!(a11y.accesskit_node_id("go"), Some(id));
    let node = a11y
        .update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == id)
        .map(|(_, node)| node)
        .expect("button in a11y tree");
    assert_eq!(node.role(), accesskit::Role::Button);
    let rect = node.bounds().expect("bounds");
    let button = layout.boxes.get("go").expect("button layout");
    assert!((rect.x0 - f64::from(button.rect.x) * 2.0).abs() < 0.01);
}

#[test]
fn fixtures_render_real_gpu_frames_with_ink() {
    if WgpuRenderer::new().is_err() {
        return;
    }
    for fixture in fixtures() {
        let theme = WgpuTheme::light();
        let image = render_fixture(&fixture, &theme, 1.0).expect("render fixture");
        assert_eq!(image.width, fixture.size.width as u32);
        assert_eq!(image.height, fixture.size.height as u32);
        assert!(verify_fixture_has_ink(&image));
    }
}
