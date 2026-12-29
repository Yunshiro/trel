//! GPUI built-in accessibility integration: Trel semantic nodes must appear in
//! the AccessKit tree that GPUI builds as a hierarchy, and Focus/SetValue
//! actions must update the local renderer in addition to forwarding actions.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{px, size, EntityInputHandler, TestAppContext, VisualTestContext};
use serde_json::Value;
use support::Driver;
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{ActionEvent, RenderOptions, TextChangeEvent, TrelView, ValueChangeEvent};

#[test]
fn semantic_nodes_appear_in_gpui_accessibility_tree() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&actions);
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "Accessible Demo").child(
            Node::new("screen", Role::Screen, "Demo")
                .child(Node::new("title", Role::Heading, "Trel Accessibility"))
                .child(Node::new("body", Role::Text, "Visible semantic body"))
                .child(
                    Node::new("save", Role::Button, "Save changes")
                        .description("primary")
                        .action(Action::Click),
                )
                .child(
                    Node::new("name", Role::TextInput, "Project name")
                        .value("trel")
                        .action(Action::SetText),
                )
                .child(
                    Node::new("notify", Role::Checkbox, "Notify me")
                        .checked(true)
                        .action(Action::Click),
                ),
        ),
    );
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(800.0), px(600.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    // A second frame commits the active a11y tree after the activation flag.
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();

    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("GPUI should have captured an a11y tree");
    for needle in [
        "Trel Accessibility",
        "Visible semantic body",
        "Save changes",
        "Project name",
        "Notify me",
        "\"role\": \"Button\"",
        "\"role\": \"TextInput\"",
        "\"role\": \"CheckBox\"",
    ] {
        assert!(
            json.contains(needle),
            "GPUI a11y tree missing `{needle}`:\n{json}"
        );
    }
    assert!(
        json.contains("\"synthetic\": true"),
        "Trel semantic nodes should be published as GPUI synthetic children:\n{json}"
    );

    // The synthetic tree preserves the semantic hierarchy instead of making
    // every semantic node a direct sibling under the root container.
    let tree_json: Value = serde_json::from_str(&json).expect("valid a11y debug json");
    let nodes = tree_json["nodes"]
        .as_object()
        .expect("a11y debug nodes object");
    let root_key = tree_json["root"].as_str().expect("a11y debug root id");
    let children_of = |key: &str| -> Vec<String> {
        nodes[key]["children"]
            .as_array()
            .map(|children| {
                children
                    .iter()
                    .map(|child| child.as_str().expect("child id string").to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let window_children = children_of(root_key);
    assert_eq!(
        window_children.len(),
        1,
        "GPUI window root should contain only the rendered Trel root container:\n{json}"
    );
    let container_key = &window_children[0];
    assert_eq!(
        nodes[container_key]["aria"]["role"], "Group",
        "rendered Trel root container should be a Group:\n{json}"
    );
    let container_children = children_of(container_key);
    assert_eq!(
        container_children.len(),
        1,
        "only the top-level Screen should be a direct child of the rendered root container:\n{json}"
    );
    let screen_key = &container_children[0];
    assert_eq!(
        nodes[screen_key]["aria"]["role"], "Pane",
        "top-level synthetic child should be the semantic Screen:\n{json}"
    );
    let screen_children = children_of(screen_key);
    assert_eq!(
        screen_children.len(),
        5,
        "Screen should own its five semantic children in the a11y tree:\n{json}"
    );
    let mut child_labels: Vec<(&str, &str)> = screen_children
        .iter()
        .map(|key| {
            let aria = &nodes[key]["aria"];
            (
                aria["role"].as_str().unwrap_or_default(),
                aria["label"]
                    .as_str()
                    .or_else(|| aria["value"].as_str())
                    .unwrap_or_default(),
            )
        })
        .collect();
    child_labels.sort_unstable();
    assert_eq!(
        child_labels,
        vec![
            ("Button", "Save changes"),
            ("CheckBox", "Notify me"),
            ("Heading", "Trel Accessibility"),
            ("Label", "Visible semantic body"),
            ("TextInput", "Project name"),
        ],
        "Screen children should be the semantic descendants, not flat root siblings:\n{json}"
    );
}

fn dispatch_a11y(
    driver: &mut Driver,
    node_id: &str,
    action: accesskit::Action,
    data: Option<accesskit::ActionData>,
) -> bool {
    let view = driver.view.clone();
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.handle_accessibility_action(node_id, action, data.as_ref(), window, cx)
        })
    })
}

#[test]
fn accessibility_focus_and_set_value_have_local_renderer_effects() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let values: Rc<RefCell<Vec<ValueChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let action_sink = Rc::clone(&actions);
    let change_sink = Rc::clone(&changes);
    let value_sink = Rc::clone(&values);
    let options = RenderOptions::default()
        .on_action(move |event| action_sink.borrow_mut().push(event))
        .on_text_change(move |event| change_sink.borrow_mut().push(event))
        .on_value_change(move |event| value_sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "A11y actions").child(
            Node::new("screen", Role::Screen, "Main")
                .child(
                    Node::new("save", Role::Button, "Save")
                        .action(Action::Click)
                        .action(Action::Focus),
                )
                .child(
                    Node::new("disabled", Role::Button, "Disabled")
                        .enabled(false)
                        .action(Action::Click)
                        .action(Action::Focus),
                )
                .child(
                    Node::new("name", Role::TextInput, "Name")
                        .value("trel")
                        .action(Action::SetText)
                        .action(Action::Focus),
                )
                .child(
                    Node::new("slider", Role::Slider, "Volume")
                        .value("30")
                        .description("min=0 max=100 step=10")
                        .action(Action::SetValue),
                )
                .child(
                    Node::new("notify", Role::Checkbox, "Notify")
                        .checked(false)
                        .action(Action::SetValue),
                ),
        ),
    );
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();

    // Focus moves native GPUI keyboard focus, not just TrelView state.
    driver.click_node("name");
    assert_eq!(driver.focused().as_deref(), Some("name"));
    let before_focus = driver
        .cx
        .update(|window, cx| window.focused(cx))
        .expect("input has a GPUI focus handle");
    assert!(dispatch_a11y(
        &mut driver,
        "save",
        accesskit::Action::Focus,
        None
    ));
    assert_eq!(driver.focused().as_deref(), Some("save"));
    let after_focus = driver
        .cx
        .update(|window, cx| window.focused(cx))
        .expect("button has a GPUI focus handle");
    assert_ne!(before_focus, after_focus);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "save".to_string(),
            role: Role::Button,
            action: Action::Focus,
            arg: None,
        })
    );
    // A disabled node does not steal focus, but the action is still reported.
    assert!(dispatch_a11y(
        &mut driver,
        "disabled",
        accesskit::Action::Focus,
        None
    ));
    assert_eq!(driver.focused().as_deref(), Some("save"));
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "disabled".to_string(),
            role: Role::Button,
            action: Action::Focus,
            arg: None,
        })
    );

    // SetText updates the local editable draft, resets selection/unmarks IME,
    // reports on_text_change, and still emits the action event with its arg.
    driver.click_node("name");
    let view = driver.view.clone();
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(4..4), "ni", Some(0..2), window, cx);
        });
    });
    driver.draw();
    assert_eq!(driver.text_value("name").as_deref(), Some("trelni"));
    let marked = driver
        .cx
        .update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx)));
    assert!(marked.is_some());

    let action_count = actions.borrow().len();
    assert!(dispatch_a11y(
        &mut driver,
        "name",
        accesskit::Action::SetValue,
        Some(accesskit::ActionData::Value("Grace".into())),
    ));
    assert_eq!(driver.text_value("name").as_deref(), Some("Grace"));
    let selection = driver
        .cx
        .update(|window, cx| {
            view.update(cx, |view, cx| view.selected_text_range(false, window, cx))
        })
        .expect("focused input exposes selection");
    assert_eq!(selection.range, 5..5);
    assert!(!selection.reversed);
    let marked = driver
        .cx
        .update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx)));
    assert_eq!(marked, None, "SetValue clears active IME composition");
    assert_eq!(
        changes.borrow().last(),
        Some(&TextChangeEvent {
            node_id: "name".to_string(),
            text: "Grace".to_string(),
            composing: false,
        })
    );
    assert_eq!(actions.borrow().len(), action_count + 1);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "name".to_string(),
            role: Role::TextInput,
            action: Action::SetText,
            arg: Some("Grace".to_string()),
        })
    );
    driver.draw();

    // Non-text value controls update their local previews without double
    // emitting action events, while preserving the action arg.
    let action_count = actions.borrow().len();
    assert!(dispatch_a11y(
        &mut driver,
        "slider",
        accesskit::Action::SetValue,
        Some(accesskit::ActionData::NumericValue(76.0)),
    ));
    assert_eq!(driver.control_value("slider").as_deref(), Some("80"));
    assert_eq!(
        values.borrow().last(),
        Some(&ValueChangeEvent {
            node_id: "slider".to_string(),
            role: Role::Slider,
            value: "80".to_string(),
        })
    );
    assert_eq!(actions.borrow().len(), action_count + 1);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "slider".to_string(),
            role: Role::Slider,
            action: Action::SetValue,
            arg: Some("76".to_string()),
        })
    );

    let action_count = actions.borrow().len();
    assert!(dispatch_a11y(
        &mut driver,
        "notify",
        accesskit::Action::SetValue,
        Some(accesskit::ActionData::Value("true".into())),
    ));
    let checked = driver
        .view
        .update(&mut driver.cx, |view, _| view.control_checked("notify"));
    assert_eq!(checked, Some(true));
    assert_eq!(
        values.borrow().last(),
        Some(&ValueChangeEvent {
            node_id: "notify".to_string(),
            role: Role::Checkbox,
            value: "true".to_string(),
        })
    );
    assert_eq!(actions.borrow().len(), action_count + 1);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "notify".to_string(),
            role: Role::Checkbox,
            action: Action::SetValue,
            arg: Some("true".to_string()),
        })
    );
    driver.draw();

    // Click actions still forward their ActionEvent.
    let action_count = actions.borrow().len();
    assert!(dispatch_a11y(
        &mut driver,
        "save",
        accesskit::Action::Click,
        None
    ));
    assert_eq!(actions.borrow().len(), action_count + 1);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "save".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );
    assert!(!dispatch_a11y(
        &mut driver,
        "missing",
        accesskit::Action::Click,
        None
    ));
}

#[test]
fn active_a11y_listeners_register_and_apply_without_on_action_callback() {
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "No callback").child(
            Node::new("screen", Role::Screen, "Main")
                .child(
                    Node::new("save", Role::Button, "Save")
                        .action(Action::Click)
                        .action(Action::Focus),
                )
                .child(
                    Node::new("name", Role::TextInput, "Name")
                        .value("before")
                        .action(Action::SetText),
                ),
        ),
    );
    let options = RenderOptions::default();
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(800.0), px(600.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let view = window.root(&mut app).expect("window root view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree captured");
    assert!(json.contains("\"synthetic\": true"), "{json}");

    // Local Focus/SetText effects still work when no host callback exists.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.handle_accessibility_action(
                "save",
                accesskit::Action::Focus,
                None,
                window,
                cx
            ));
            assert!(view.handle_accessibility_action(
                "name",
                accesskit::Action::SetValue,
                Some(&accesskit::ActionData::Value("after".into())),
                window,
                cx
            ));
        });
    });
    let (focused, text) = view.update(&mut cx, |view, _| {
        (
            view.focused_node_id().map(str::to_string),
            view.text_value("name").map(str::to_string),
        )
    });
    assert_eq!(focused.as_deref(), Some("save"));
    assert_eq!(text.as_deref(), Some("after"));
}
