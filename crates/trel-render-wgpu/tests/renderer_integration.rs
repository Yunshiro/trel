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
    let mut renderer =
        NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 1.0);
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
        &trel_theme::Theme::zinc(),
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
    let mut renderer =
        NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 1.0);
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
    let mut renderer =
        NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 2.0);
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

#[test]
fn command_palette_autofocuses_filters_and_activates_commands() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("palette", Role::CommandPalette, "Commands")
                    .child(Node::new("toggle", Role::Button, "Toggle theme").action(Action::Click))
                    .child(
                        Node::new("settings", Role::Button, "Open settings").action(Action::Click),
                    )
                    .child(Node::new("new", Role::Button, "New file").action(Action::Click)),
            ),
    );
    let mut renderer =
        NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 1.0);
    let layout = renderer.layout(Size::new(600.0, 420.0));
    let (_layout, initial) = renderer.build_scene(Size::new(600.0, 420.0), 1.0);
    let texts = |scene: &trel_render_wgpu::Scene| -> Vec<String> {
        scene
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(text) => Some(text.text.clone()),
                _ => None,
            })
            .collect()
    };
    let initial_texts = texts(&initial);
    assert!(initial_texts.contains(&"Type a command…".to_string()));
    for label in ["Toggle theme", "Open settings", "New file"] {
        assert!(
            initial_texts.contains(&label.to_string()),
            "{initial_texts:?}"
        );
    }

    // The input is autofocused; typing filters the list without clicking.
    let events = renderer.handle_event(
        InputEvent::KeyPress {
            key: trel_render_wgpu::Key::Character('s'),
            modifiers: Default::default(),
            text: Some("s".to_string()),
        },
        &layout,
    );
    assert!(events.is_empty());
    let (_layout, filtered) = renderer.build_scene(Size::new(600.0, 420.0), 1.0);
    let filtered_texts = texts(&filtered);
    assert!(
        filtered_texts.contains(&"Open settings".to_string()),
        "{filtered_texts:?}"
    );
    assert!(!filtered_texts.contains(&"Toggle theme".to_string()));
    assert!(!filtered_texts.contains(&"New file".to_string()));

    let events = renderer.handle_event(
        InputEvent::KeyPress {
            key: trel_render_wgpu::Key::Enter,
            modifiers: Default::default(),
            text: None,
        },
        &layout,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "settings");
    assert_eq!(events[0].action, Action::Click);
}

#[test]
fn modal_autofocuses_content_and_restores_trigger_focus() {
    let trigger_tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(Node::new("trigger", Role::Button, "Open").action(Action::Click)),
    );
    let dialog_tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(Node::new("trigger", Role::Button, "Open").action(Action::Click))
            .child(
                Node::new("dialog", Role::Dialog, "Edit name")
                    .action(Action::Close)
                    .child(Node::new("name", Role::TextInput, "Name").action(Action::SetText))
                    .child(Node::new("save", Role::Button, "Save").action(Action::Click)),
            ),
    );
    let mut renderer = NativeRenderer::new(
        trigger_tree.clone(),
        &trel_theme::Theme::zinc(),
        ColorScheme::Light,
        1.0,
    );
    let trigger_layout = renderer.layout(Size::new(600.0, 420.0));
    let trigger_point = trigger_layout.boxes["trigger"].rect.center();
    renderer.handle_event(
        InputEvent::PointerDown {
            position: trigger_point,
            button: trel_render_wgpu::PointerButton::Primary,
        },
        &trigger_layout,
    );
    renderer.handle_event(
        InputEvent::PointerUp {
            position: trigger_point,
            button: trel_render_wgpu::PointerButton::Primary,
        },
        &trigger_layout,
    );
    assert!(
        renderer
            .tree_with_edits()
            .find("trigger")
            .unwrap()
            .state
            .focused
    );
    renderer.set_tree(dialog_tree);
    let layout = renderer.layout(Size::new(600.0, 420.0));
    assert!(
        renderer
            .tree_with_edits()
            .find("name")
            .unwrap()
            .state
            .focused,
        "dialog autofocuses its first input"
    );
    let events = renderer.handle_event(
        InputEvent::KeyPress {
            key: trel_render_wgpu::Key::Character('A'),
            modifiers: Default::default(),
            text: Some("A".to_string()),
        },
        &layout,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "name");
    assert_eq!(events[0].action, Action::SetText);
    assert_eq!(events[0].arg.as_deref(), Some("A"));

    // Closing the dialog restores the trigger focus from the stack.
    renderer.set_tree(trigger_tree);
    assert!(
        renderer
            .tree_with_edits()
            .find("trigger")
            .unwrap()
            .state
            .focused
    );

    // Alert dialogs prefer their primary action button.
    let confirm_tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("confirm", Role::ConfirmDialog, "Delete")
                    .description("This cannot be undone.")
                    .child(Node::new("cancel", Role::Button, "Cancel").action(Action::Click))
                    .child(Node::new("save", Role::Button, "Save").action(Action::Click)),
            ),
    );
    renderer.set_tree(confirm_tree);
    let layout = renderer.layout(Size::new(600.0, 420.0));
    assert!(
        renderer
            .tree_with_edits()
            .find("save")
            .unwrap()
            .state
            .focused
    );
    let events = renderer.handle_event(
        InputEvent::KeyPress {
            key: trel_render_wgpu::Key::Enter,
            modifiers: Default::default(),
            text: None,
        },
        &layout,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "save");
    assert_eq!(events[0].action, Action::Click);
}

#[test]
fn upload_drop_paints_selected_summary_inside_card() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("upload", Role::Upload, "Drop files")
                    .description("PNG or JPG")
                    .action(Action::Drag),
            ),
    );
    let mut renderer =
        NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 1.0);
    let layout = renderer.layout(Size::new(500.0, 360.0));
    let center = layout.boxes["upload"].rect.center();
    let events = renderer.handle_event(
        InputEvent::FileDropped {
            position: center,
            path: "/tmp/report.pdf".to_string(),
        },
        &layout,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].arg.as_deref(), Some("report.pdf"));
    let (layout, scene) = renderer.build_scene(Size::new(500.0, 360.0), 1.0);
    let upload_rect = layout.boxes["upload"].rect;
    let summary = scene.commands.iter().find_map(|command| match command {
        SceneCommand::Text(text) if text.text == "report.pdf" => Some(text),
        _ => None,
    });
    let summary = summary.expect("selected filename summary painted");
    assert!(upload_rect.contains(summary.rect.center()));
    assert!(summary.rect.y > upload_rect.y + 60.0);
    assert!(summary.rect.bottom() <= upload_rect.bottom() - 16.0);
}

#[test]
fn modal_accessibility_prunes_background_and_reports_scroll_lock() {
    let base = || {
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(Node::new("background", Role::Button, "Background").action(Action::Click))
    };
    let mut with_dialog = base();
    with_dialog.children.push(
        Node::new("dialog", Role::Dialog, "Edit")
            .action(Action::Close)
            .child(Node::new("name", Role::TextInput, "Name").action(Action::SetText))
            .child(Node::new("save", Role::Button, "Save").action(Action::Click)),
    );
    let mut renderer = NativeRenderer::new(
        SemanticTree::new(base()),
        &trel_theme::Theme::zinc(),
        ColorScheme::Light,
        1.0,
    );
    assert!(!renderer.scroll_locked());
    renderer.set_tree(SemanticTree::new(with_dialog));
    assert!(renderer.scroll_locked());
    assert_eq!(renderer.modal_overlay_id().as_deref(), Some("dialog"));
    let layout = renderer.layout(Size::new(600.0, 420.0));
    let a11y = renderer.accessibility_tree(&layout);
    assert!(a11y.accesskit_node_id("dialog").is_some());
    assert!(a11y.accesskit_node_id("name").is_some());
    assert!(
        a11y.accesskit_node_id("background").is_none(),
        "background controls are removed/inert while a modal is open"
    );
    renderer.set_tree(SemanticTree::new(base()));
    assert!(!renderer.scroll_locked());
    let a11y = renderer.accessibility_tree(&layout);
    assert!(a11y.accesskit_node_id("background").is_some());
}

#[test]
fn tooltip_fades_and_slides_in_with_interactive_motion() {
    let tooltip = Node::new("tip", Role::Tooltip, "Helpful hint").style(
        NodeStyle::new()
            .with_width(Dimension::px(140.0))
            .with_height(Dimension::px(28.0)),
    );
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Demo")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("trigger", Role::Button, "Trigger")
                    .action(Action::Click)
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(120.0))
                            .with_height(Dimension::px(36.0))
                            .background(ColorRef::token("surface.canvas")),
                    )
                    .child(tooltip),
            ),
    );
    let mut renderer =
        NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 1.0);
    renderer.set_interactive_motion(true);
    let (layout, hidden) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
    assert!(!hidden.commands.iter().any(|command| matches!(
        command,
        SceneCommand::Text(text) if text.text == "Helpful hint"
    )));
    let trigger = layout.boxes["trigger"].rect;
    renderer.handle_event(
        InputEvent::PointerMove {
            position: trigger.center(),
        },
        &layout,
    );
    let (_, start) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
    assert!(
        !start.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Text(text) if text.text == "Helpful hint"
        )),
        "tooltip starts fully transparent"
    );
    assert!(renderer.motion_active());
    renderer.advance_motion(0.075);
    let (layout_mid, mid) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
    let mid_text = mid
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Text(text) if text.text == "Helpful hint" => Some(text),
            _ => None,
        })
        .expect("mid tooltip text");
    assert!(mid_text.opacity > 0.0 && mid_text.opacity < 1.0);
    renderer.advance_motion(0.2);
    let (_, done) = renderer.build_scene(Size::new(400.0, 300.0), 1.0);
    let final_text = done
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Text(text) if text.text == "Helpful hint" => Some(text),
            _ => None,
        })
        .expect("final tooltip text");
    assert!((final_text.opacity - 1.0).abs() < 1e-4);
    let _ = layout_mid;
}
