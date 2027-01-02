//! Focused integration tests for previously under-covered role interactions.
//!
//! These drive `NativeRenderer`/`InputState` with real layout and scene builds
//! instead of hand-built layout boxes, so keyboard, pointer, file-drop and
//! scroll paths for scrollbars, calendars, trees, carousels, pickers, uploads
//! and navigation roles are exercised end to end.

use trel_core::{validate_tree_props, Action, Dimension, Node, NodeStyle, Role, SemanticTree};
use trel_render_wgpu::snapshot::role_sample_tree;
use trel_render_wgpu::{
    ColorScheme, InputEvent, Key, Modifiers, NativeRenderer, Point, PointerButton, SceneCommand,
    Size,
};

const VIEWPORT: Size = Size::new(900.0, 700.0);

fn renderer_for(tree: SemanticTree) -> NativeRenderer {
    NativeRenderer::new(tree, &trel_theme::Theme::zinc(), ColorScheme::Light, 1.0)
}

fn find_mut<'a>(node: &'a mut Node, id: &str) -> Option<&'a mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(found) = find_mut(child, id) {
            return Some(found);
        }
    }
    None
}

fn key_event(key: Key) -> InputEvent {
    InputEvent::KeyPress {
        key,
        modifiers: Modifiers::NONE,
        text: None,
    }
}

fn click(
    renderer: &mut NativeRenderer,
    position: Point,
    layout: &trel_render_wgpu::LayoutResult,
) -> Vec<trel_render_wgpu::ActionEvent> {
    let mut events = renderer.handle_event(
        InputEvent::PointerDown {
            position,
            button: PointerButton::Primary,
        },
        layout,
    );
    events.extend(renderer.handle_event(
        InputEvent::PointerUp {
            position,
            button: PointerButton::Primary,
        },
        layout,
    ));
    events
}

fn focused_id(renderer: &NativeRenderer) -> Option<String> {
    renderer
        .tree_with_edits()
        .flatten()
        .into_iter()
        .find(|(node, _)| node.state.focused)
        .map(|(node, _)| node.id.clone())
}

fn scene_texts(renderer: &mut NativeRenderer) -> Vec<String> {
    let (_, scene) = renderer.build_scene(VIEWPORT, 1.0);
    scene
        .commands
        .iter()
        .filter_map(|command| match command {
            SceneCommand::Text(text) => Some(text.text.clone()),
            _ => None,
        })
        .collect()
}

fn prepare_role(role: Role, action: Action) -> SemanticTree {
    let mut tree = role_sample_tree(role);
    if let Some(node) = find_mut(&mut tree.root, "sample") {
        node.actions = vec![action];
    }
    assert!(
        validate_tree_props(&tree).is_empty(),
        "{} interaction tree must stay schema-valid: {:?}",
        role.as_str(),
        validate_tree_props(&tree)
    );
    tree
}

#[test]
fn scrollbar_drag_and_track_click_change_scroll_offset() {
    // A vertical scrollbar wrapping content taller than its 120px viewport.
    let wrapping = SemanticTree::new(
        Node::new("window", Role::Window, "Scroll")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("bar", Role::Scrollbar, "Scroll")
                    .actions(&[Action::Drag, Action::Scroll])
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(12.0))
                            .with_height(Dimension::px(120.0)),
                    )
                    .child(
                        Node::new("content", Role::Stack, "").style(
                            NodeStyle::new()
                                .with_width(Dimension::px(12.0))
                                .with_height(Dimension::px(600.0)),
                        ),
                    ),
            ),
    );
    let mut renderer = renderer_for(wrapping.clone());
    let layout = renderer.layout(VIEWPORT);
    let bar = layout.boxes["bar"].rect;
    assert_eq!(bar.height, 120.0);
    let content_after = layout.boxes["content"].rect;

    // Press 25% down the track: offset jumps proportionally while dragging.
    let quarter = Point::new(bar.x + 5.0, bar.y + bar.height * 0.25);
    let down = renderer.handle_event(
        InputEvent::PointerDown {
            position: quarter,
            button: PointerButton::Primary,
        },
        &layout,
    );
    assert!(down.is_empty(), "scrollbar drag emits no semantic action");
    let offset = renderer.scroll_offset("bar").y;
    assert!((offset - 60.0).abs() < 0.01, "quarter track: {offset}");
    assert_eq!(focused_id(&renderer).as_deref(), Some("bar"));

    // Drag down to 75% and verify monotonic movement and clamping.
    renderer.handle_event(
        InputEvent::PointerMove {
            position: Point::new(bar.x + 5.0, bar.y + bar.height * 0.75),
        },
        &layout,
    );
    let moved = renderer.scroll_offset("bar").y;
    assert!((moved - 180.0).abs() < 0.01, "75% track: {moved}");
    renderer.handle_event(
        InputEvent::PointerMove {
            position: Point::new(bar.x + 5.0, bar.y + bar.height + 80.0),
        },
        &layout,
    );
    assert!(
        (renderer.scroll_offset("bar").y - 240.0).abs() < 0.01,
        "drag past the track clamps to max scroll"
    );
    renderer.handle_event(
        InputEvent::PointerUp {
            position: Point::new(bar.x + 5.0, bar.y + bar.height * 0.75),
            button: PointerButton::Primary,
        },
        &layout,
    );
    let after_release = renderer.scroll_offset("bar").y;
    // Moving after release no longer drives the scrollbar.
    renderer.handle_event(
        InputEvent::PointerMove {
            position: Point::new(bar.x + 5.0, bar.y + 10.0),
        },
        &layout,
    );
    assert_eq!(renderer.scroll_offset("bar").y, after_release);

    // A fresh click at the top of the track resets the offset.
    click(&mut renderer, Point::new(bar.x + 5.0, bar.y), &layout);
    assert!(renderer.scroll_offset("bar").y < 1.0);

    // Scene translation follows the offset after another track click.
    click(
        &mut renderer,
        Point::new(bar.x + 5.0, bar.y + bar.height * 0.5),
        &layout,
    );
    let scrolled = renderer.scroll_offset("bar").y;
    assert!((scrolled - 120.0).abs() < 0.01, "half track: {scrolled}");
    let (_, scene) = renderer.build_scene(VIEWPORT, 1.0);
    let content_cmd = scene.commands.iter().find_map(|command| match command {
        SceneCommand::Rect(rect) if (rect.rect.height - 600.0).abs() < 0.1 => Some(rect.rect),
        _ => None,
    });
    if let Some(rect) = content_cmd {
        assert!(
            (rect.y - (content_after.y - scrolled)).abs() < 0.5,
            "scene content follows scrollbar-driven offset"
        );
    }

    // Disabled scrollbars ignore pointer drag/click.
    let mut disabled = wrapping;
    find_mut(&mut disabled.root, "bar").unwrap().state.enabled = false;
    let mut renderer = renderer_for(disabled);
    let layout = renderer.layout(VIEWPORT);
    let bar = layout.boxes["bar"].rect;
    click(
        &mut renderer,
        Point::new(bar.x + 5.0, bar.y + bar.height * 0.75),
        &layout,
    );
    assert_eq!(renderer.scroll_offset("bar").y, 0.0);
    assert_eq!(focused_id(&renderer), None);
}

#[test]
fn calendar_arrow_and_page_keys_emit_changed_iso_dates() {
    let tree = prepare_role(Role::Calendar, Action::SetValue);
    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;

    // Focus the calendar by clicking it (the sample renders its month grid).
    let events = click(&mut renderer, sample.center(), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));
    assert!(scene_texts(&mut renderer)
        .iter()
        .any(|text| text == "January 2027"));

    // Arrow keys move the roving day focus without committing a value.
    let events = renderer.handle_event(key_event(Key::ArrowRight), &layout);
    assert!(events.is_empty());
    assert_eq!(
        renderer.input.calendar_focus.get("sample"),
        Some(&(2027, 1, 16))
    );
    let events = renderer.handle_event(key_event(Key::Enter), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, Action::SetValue);
    assert_eq!(events[0].arg.as_deref(), Some("2027-01-16"));

    let events = renderer.handle_event(key_event(Key::ArrowDown), &layout);
    assert!(events.is_empty());
    assert_eq!(
        renderer.input.calendar_focus.get("sample"),
        Some(&(2027, 1, 23))
    );

    let events = renderer.handle_event(key_event(Key::PageDown), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, Action::SetValue);
    assert_eq!(events[0].arg.as_deref(), Some("2027-02-01"));

    let events = renderer.handle_event(key_event(Key::PageUp), &layout);
    assert_eq!(events[0].arg.as_deref(), Some("2026-12-01"));

    // Home/End snap to the first/last day of the displayed month.
    let events = renderer.handle_event(key_event(Key::Home), &layout);
    assert!(events.is_empty());
    assert_eq!(
        renderer.input.calendar_focus.get("sample"),
        Some(&(2027, 1, 1))
    );
    let events = renderer.handle_event(key_event(Key::End), &layout);
    assert!(events.is_empty());
    assert_eq!(
        renderer.input.calendar_focus.get("sample"),
        Some(&(2027, 1, 31))
    );
    let events = renderer.handle_event(key_event(Key::Enter), &layout);
    assert_eq!(events[0].arg.as_deref(), Some("2027-01-31"));

    // Disabled calendars do not focus or emit date changes.
    let mut disabled = prepare_role(Role::Calendar, Action::SetValue);
    find_mut(&mut disabled.root, "sample")
        .unwrap()
        .state
        .enabled = false;
    let mut renderer = renderer_for(disabled);
    let layout = renderer.layout(VIEWPORT);
    let events = click(&mut renderer, layout.boxes["sample"].rect.center(), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer), None);
    let events = renderer.handle_event(key_event(Key::ArrowRight), &layout);
    assert!(events.is_empty());
}

#[test]
fn tree_view_arrow_navigation_and_enter_activation() {
    let mut tree = role_sample_tree(Role::TreeView);
    fn add_actions(node: &mut Node) {
        if node.role == Role::ListItem {
            node.actions = vec![Action::Click];
        }
        for child in &mut node.children {
            add_actions(child);
        }
    }
    add_actions(&mut tree.root);
    assert!(validate_tree_props(&tree).is_empty());

    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;

    // Click the tree padding to focus the TreeView itself.
    let events = click(
        &mut renderer,
        Point::new(sample.x + 1.0, sample.y + 1.0),
        &layout,
    );
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));

    let events = renderer.handle_event(key_event(Key::ArrowDown), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample/src"));

    let events = renderer.handle_event(key_event(Key::ArrowDown), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample/main"));

    // Enter activates the focused row through its declared Click action.
    let events = renderer.handle_event(key_event(Key::Enter), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "sample/main");
    assert_eq!(events[0].action, Action::Click);

    // ArrowLeft on an expanded parent emits its declared collapse action.
    renderer.handle_event(key_event(Key::ArrowUp), &layout);
    renderer.handle_event(key_event(Key::ArrowUp), &layout);
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample/src"));
    let events = renderer.handle_event(key_event(Key::ArrowLeft), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "sample/src");
    assert_eq!(events[0].action, Action::Click);

    // Collapsed rows are skipped when moving down; disabled rows are not
    // focusable.
    let mut tree = role_sample_tree(Role::TreeView);
    add_actions(&mut tree.root);
    let render = find_mut(&mut tree.root, "sample/render").unwrap();
    render.state.enabled = false;
    render.actions = vec![Action::Click];
    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;
    click(
        &mut renderer,
        Point::new(sample.x + 1.0, sample.y + 1.0),
        &layout,
    );
    renderer.handle_event(key_event(Key::ArrowDown), &layout); // src
    renderer.handle_event(key_event(Key::ArrowDown), &layout); // main
    renderer.handle_event(key_event(Key::ArrowDown), &layout); // skips disabled render -> README.md
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample/readme"));
}

#[test]
fn carousel_arrows_emit_paging_and_scene_follows_active_slide() {
    let tree = prepare_role(Role::Carousel, Action::SetValue);
    let mut renderer = renderer_for(tree.clone());
    let layout = renderer.layout(VIEWPORT);

    // Tab focuses the Carousel (first focusable node in the sample tree).
    let events = renderer.handle_event(key_event(Key::Tab), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));
    assert!(scene_texts(&mut renderer)
        .iter()
        .any(|text| text == "Slide two"));

    let events = renderer.handle_event(key_event(Key::ArrowRight), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, Action::SetValue);
    assert_eq!(events[0].arg.as_deref(), Some("2"));

    let events = renderer.handle_event(key_event(Key::ArrowRight), &layout);
    // Value remains 1 until the host accepts the previous action.
    assert_eq!(events[0].arg.as_deref(), Some("2"));
    let events = renderer.handle_event(key_event(Key::ArrowLeft), &layout);
    assert_eq!(events[0].arg.as_deref(), Some("0"));
    let events = renderer.handle_event(key_event(Key::End), &layout);
    assert_eq!(events[0].arg.as_deref(), Some("2"));
    let events = renderer.handle_event(key_event(Key::Home), &layout);
    assert_eq!(events[0].arg.as_deref(), Some("0"));

    // Simulate host accepting the page change: the scene paints slide three.
    let mut updated = tree;
    find_mut(&mut updated.root, "sample").unwrap().value = Some("2".to_string());
    let mut renderer = renderer_for(updated);
    let _ = renderer.layout(VIEWPORT);
    let texts = scene_texts(&mut renderer);
    assert!(texts.iter().any(|text| text == "Slide three"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Slide two"));

    // Disabled carousels do not focus or page.
    let mut disabled = prepare_role(Role::Carousel, Action::SetValue);
    find_mut(&mut disabled.root, "sample")
        .unwrap()
        .state
        .enabled = false;
    let mut renderer = renderer_for(disabled);
    let layout = renderer.layout(VIEWPORT);
    renderer.handle_event(key_event(Key::Tab), &layout);
    assert_eq!(focused_id(&renderer), None);
    let events = renderer.handle_event(key_event(Key::ArrowRight), &layout);
    assert!(events.is_empty());
}

#[test]
fn pickers_focus_and_activate_with_declared_action() {
    for role in [Role::DatePicker, Role::TimePicker, Role::ColorPicker] {
        let tree = prepare_role(role, Action::Click);
        let mut renderer = renderer_for(tree);
        let layout = renderer.layout(VIEWPORT);
        let sample = layout.boxes["sample"].rect;

        let point = if role == Role::DatePicker {
            let calendar = trel_render_wgpu::geometry::calendar_layout(
                &trel_render_wgpu::role_sample_node(role),
                sample,
            );
            calendar.days[14].rect.center()
        } else {
            sample.center()
        };
        let events = click(&mut renderer, point, &layout);
        assert_eq!(events.len(), 1, "{role:?} click activation");
        assert_eq!(events[0].action, Action::Click);
        assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));

        for key in [Key::Enter, Key::Character(' '), Key::ArrowDown] {
            let events = renderer.handle_event(key_event(key), &layout);
            assert_eq!(events.len(), 1, "{role:?} {key:?} activation");
            assert_eq!(events[0].node_id, "sample");
            assert_eq!(events[0].action, Action::Click);
        }

        // DatePicker renders the HTML calendar widget directly (no popup);
        // TimePicker/ColorPicker keep their host-provided popup boundary.
        let texts = scene_texts(&mut renderer);
        if role == Role::DatePicker {
            assert!(
                texts
                    .iter()
                    .any(|text| text.contains("January") || text == "Mo"),
                "DatePicker should render its calendar grid: {texts:?}"
            );
        } else {
            assert!(
                !texts
                    .iter()
                    .any(|text| text.contains("January") || text == "Mo"),
                "{role:?} should not synthesize calendar popup content: {texts:?}"
            );
        }

        // Escape clears focus on non-composing pickers.
        renderer.handle_event(key_event(Key::Escape), &layout);
        assert_eq!(focused_id(&renderer), None);

        let mut disabled = prepare_role(role, Action::Click);
        find_mut(&mut disabled.root, "sample")
            .unwrap()
            .state
            .enabled = false;
        let mut renderer = renderer_for(disabled);
        let layout = renderer.layout(VIEWPORT);
        let events = click(&mut renderer, layout.boxes["sample"].rect.center(), &layout);
        assert!(events.is_empty(), "{role:?} disabled click must not emit");
        assert_eq!(focused_id(&renderer), None);
        let events = renderer.handle_event(key_event(Key::Enter), &layout);
        assert!(events.is_empty(), "{role:?} disabled key must not emit");
    }
}

#[test]
fn upload_file_drop_emits_declared_action_with_path_and_highlights() {
    let tree = prepare_role(Role::Upload, Action::Drag);
    let mut renderer = renderer_for(tree.clone());
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;
    let before = renderer.build_scene(VIEWPORT, 1.0).1;

    let events = renderer.handle_event(
        InputEvent::FileDropped {
            position: sample.center(),
            path: "/tmp/report.pdf".to_string(),
        },
        &layout,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "sample");
    assert_eq!(events[0].role, Role::Upload);
    assert_eq!(events[0].action, Action::Drag);
    assert_eq!(events[0].arg.as_deref(), Some("report.pdf"));
    let after = renderer.build_scene(VIEWPORT, 1.0).1;
    assert_ne!(
        format!("{:?}", before.commands),
        format!("{:?}", after.commands),
        "drop highlight should change the rendered scene"
    );
    let effective = renderer.tree_with_edits();
    assert!(
        effective.find("sample").unwrap().state.hovered,
        "file drop highlights the upload target"
    );

    // Clicking the upload focuses it and emits the declared action.
    let mut tree = prepare_role(Role::Upload, Action::Click);
    let mut renderer = renderer_for(tree.clone());
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;
    let events = click(&mut renderer, sample.center(), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, Action::Click);
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));

    // Drop without a Drag declaration falls back to the declared Click action.
    let events = renderer.handle_event(
        InputEvent::FileDropped {
            position: sample.center(),
            path: "cover.png".to_string(),
        },
        &layout,
    );
    assert_eq!(events[0].action, Action::Click);
    assert_eq!(events[0].arg.as_deref(), Some("cover.png"));

    // Disabled uploads ignore drops and clicks.
    tree = prepare_role(Role::Upload, Action::Drag);
    find_mut(&mut tree.root, "sample").unwrap().state.enabled = false;
    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;
    let events = renderer.handle_event(
        InputEvent::FileDropped {
            position: sample.center(),
            path: "/tmp/blocked.pdf".to_string(),
        },
        &layout,
    );
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer), None);
}

#[test]
fn pagination_breadcrumb_and_stepper_activate_declared_children() {
    // Pagination has its own declared action and is focusable.
    let mut tree = prepare_role(Role::Pagination, Action::Click);
    let mut renderer = renderer_for(tree.clone());
    let layout = renderer.layout(VIEWPORT);
    let events = click(&mut renderer, layout.boxes["sample"].rect.center(), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, Action::Click);
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));
    let events = renderer.handle_event(key_event(Key::Enter), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, Action::Click);

    // Disabled pagination ignores both pointer and keyboard.
    find_mut(&mut tree.root, "sample").unwrap().state.enabled = false;
    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let events = click(&mut renderer, layout.boxes["sample"].rect.center(), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer), None);

    // Breadcrumb/Stepper have no built-in actions in schema; activation works
    // through declared actions on their child rows (and is absent without).
    let breadcrumb = SemanticTree::new(
        Node::new("window", Role::Window, "Breadcrumb")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("sample", Role::Breadcrumb, "Breadcrumb").children(vec![
                    Node::new("sample/home", Role::ListItem, "Home")
                        .action(Action::Click)
                        .style(
                            NodeStyle::new()
                                .with_width(Dimension::px(80.0))
                                .with_height(Dimension::px(24.0)),
                        ),
                    Node::new("sample/current", Role::ListItem, "Current").style(
                        NodeStyle::new()
                            .with_width(Dimension::px(80.0))
                            .with_height(Dimension::px(24.0)),
                    ),
                ]),
            ),
    );
    assert!(validate_tree_props(&breadcrumb).is_empty());
    let mut renderer = renderer_for(breadcrumb);
    let layout = renderer.layout(VIEWPORT);
    let home = layout.boxes["sample/home"].rect;
    let current = layout.boxes["sample/current"].rect;
    let events = click(&mut renderer, current.center(), &layout);
    assert!(
        events.is_empty(),
        "current crumb without action emits nothing"
    );
    let events = click(&mut renderer, home.center(), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "sample/home");
    assert_eq!(events[0].action, Action::Click);
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample/home"));

    let mut stepper = role_sample_tree(Role::Stepper);
    for id in ["sample/account", "sample/profile", "sample/done"] {
        find_mut(&mut stepper.root, id).unwrap().actions = vec![Action::Click];
    }
    assert!(validate_tree_props(&stepper).is_empty());
    let mut renderer = renderer_for(stepper);
    let layout = renderer.layout(VIEWPORT);
    let profile = layout.boxes["sample/profile"].rect;
    let events = click(&mut renderer, profile.center(), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].node_id, "sample/profile");
    assert_eq!(events[0].action, Action::Click);
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample/profile"));

    // Without declared actions, steps do not emit semantic navigation events.
    let plain = role_sample_tree(Role::Stepper);
    let mut renderer = renderer_for(plain);
    let layout = renderer.layout(VIEWPORT);
    let profile = layout.boxes["sample/profile"].rect;
    let events = click(&mut renderer, profile.center(), &layout);
    assert!(events.is_empty(), "stepper has no built-in step navigation");

    // Disabled breadcrumb/stepper child rows do not focus or emit.
    let disabled = SemanticTree::new(
        Node::new("window", Role::Window, "Breadcrumb")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("sample", Role::Breadcrumb, "Breadcrumb").children(vec![Node::new(
                    "sample/home",
                    Role::ListItem,
                    "Home",
                )
                .action(Action::Click)
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::px(80.0))
                        .with_height(Dimension::px(24.0)),
                )
                .with_state(trel_core::NodeState {
                    enabled: false,
                    ..Default::default()
                })]),
            ),
    );
    let mut renderer = renderer_for(disabled);
    let layout = renderer.layout(VIEWPORT);
    let home = layout.boxes["sample/home"].rect;
    let events = click(&mut renderer, home.center(), &layout);
    assert!(events.is_empty());
    assert_eq!(focused_id(&renderer), None);
}

#[test]
fn focus_moves_and_clears_when_clicking_outside_or_disabled_targets() {
    let tree = prepare_role(Role::DatePicker, Action::Click);
    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let sample = layout.boxes["sample"].rect;
    click(&mut renderer, sample.center(), &layout);
    assert_eq!(focused_id(&renderer).as_deref(), Some("sample"));
    // Focus is reflected in the effective tree and scene (focus ring / state).
    assert!(
        renderer
            .tree_with_edits()
            .find("sample")
            .unwrap()
            .state
            .focused
    );

    // Clicking empty window space clears focus.
    click(&mut renderer, Point::new(880.0, 680.0), &layout);
    assert_eq!(focused_id(&renderer), None);

    // Focusing then clicking a disabled target clears focus.
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Focus")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("active", Role::Button, "Active")
                    .action(Action::Click)
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(120.0))
                            .with_height(Dimension::px(36.0)),
                    ),
            )
            .child(
                Node::new("off", Role::Button, "Disabled")
                    .action(Action::Click)
                    .with_state(trel_core::NodeState {
                        enabled: false,
                        ..Default::default()
                    })
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(120.0))
                            .with_height(Dimension::px(36.0)),
                    ),
            ),
    );
    let mut renderer = renderer_for(tree);
    let layout = renderer.layout(VIEWPORT);
    let active = layout.boxes["active"].rect;
    let off = layout.boxes["off"].rect;
    let events = click(&mut renderer, active.center(), &layout);
    assert_eq!(events.len(), 1);
    assert_eq!(focused_id(&renderer).as_deref(), Some("active"));
    let events = click(&mut renderer, off.center(), &layout);
    assert!(events.is_empty(), "disabled button must not emit");
    assert_eq!(focused_id(&renderer), None, "disabled click clears focus");
}
