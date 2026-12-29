use serde_json::json;
use trel_core::props::{all_schemas, schema, validate_tree_props, PropDiagnosticKind, StateField};
use trel_core::{Action, Node, NodeState, Role, RowBuilder, SemanticTree};

#[test]
fn old_node_state_and_node_json_still_deserialize_with_transient_fields_defaulted() {
    let old_state = json!({
        "enabled": true,
        "focused": true,
        "selected": true,
        "checked": true,
        "expanded": false,
        "required": true,
        "read_only": true,
        "busy": true,
        "invalid": "Required"
    });
    let state: NodeState = serde_json::from_value(old_state).unwrap();
    assert_eq!(
        state,
        NodeState {
            enabled: true,
            focused: true,
            selected: true,
            checked: Some(true),
            expanded: Some(false),
            required: true,
            read_only: true,
            busy: true,
            invalid: Some("Required".into()),
            hovered: false,
            pressed: false,
            dragging: false,
            drop_target: false,
        }
    );

    let minimal: NodeState =
        serde_json::from_value(json!({ "enabled": true, "focused": false })).unwrap();
    assert_eq!(minimal, NodeState::default());

    let old_node = json!({
        "id": "screens.Demo/save",
        "role": "button",
        "label": "Save",
        "state": { "enabled": true, "focused": false, "busy": true },
        "actions": ["click"],
        "origin": { "trust": "chrome", "source": "framework", "author": "system" }
    });
    let node: Node = serde_json::from_value(old_node).unwrap();
    assert_eq!(node.actions, vec![Action::Click]);
    assert!(node.state.busy);
    assert!(!node.state.hovered);
    assert!(!node.state.pressed);
    assert!(!node.state.dragging);
    assert!(!node.state.drop_target);
}

#[test]
fn transient_state_json_is_compact_and_round_trips() {
    let default_value = serde_json::to_value(NodeState::default()).unwrap();
    for key in ["hovered", "pressed", "dragging", "drop_target"] {
        assert!(
            default_value.get(key).is_none(),
            "default `{key}` must be omitted from JSON"
        );
    }

    let state = NodeState {
        hovered: true,
        pressed: true,
        dragging: true,
        drop_target: true,
        ..NodeState::default()
    };
    let value = serde_json::to_value(&state).unwrap();
    for key in ["hovered", "pressed", "dragging", "drop_target"] {
        assert_eq!(value[key], true, "`{key}` should serialize when true");
    }
    let back: NodeState = serde_json::from_value(value).unwrap();
    assert_eq!(back, state);

    let partial: NodeState = serde_json::from_value(json!({
        "enabled": true,
        "focused": false,
        "hovered": true,
        "drop_target": true
    }))
    .unwrap();
    assert!(partial.hovered);
    assert!(!partial.pressed);
    assert!(!partial.dragging);
    assert!(partial.drop_target);
}

#[test]
fn node_and_builder_helpers_set_transient_states() {
    let node = Node::new("row", Role::Row, "Row")
        .hovered(true)
        .pressed(true)
        .dragging(true)
        .drop_target(true)
        .action(Action::Drag);
    assert!(node.state.hovered);
    assert!(node.state.pressed);
    assert!(node.state.dragging);
    assert!(node.state.drop_target);
    assert_eq!(node.actions, vec![Action::Drag]);
    assert!(node.validate_props().is_empty());

    let built = RowBuilder::new("row/builder", "Row")
        .hovered(true)
        .pressed(true)
        .dragging(true)
        .drop_target(true)
        .action(Action::Drag)
        .try_build()
        .unwrap();
    assert_eq!(built.state, node.state);
    assert_eq!(built.actions, vec![Action::Drag]);

    let card = Role::Card
        .builder("card/builder", "Card")
        .hovered(true)
        .dragging(true)
        .drop_target(true)
        .action(Action::Drag)
        .try_build()
        .unwrap();
    assert!(card.state.hovered);
    assert!(card.state.dragging);
    assert!(card.state.drop_target);
    assert!(!card.state.pressed);

    let toggled = Node::new("button", Role::Button, "Save")
        .hovered(true)
        .pressed(true)
        .hovered(false);
    assert!(!toggled.state.hovered);
    assert!(toggled.state.pressed);
}

#[test]
fn action_enum_round_trips_and_declares_argument_kinds() {
    assert_eq!(Action::ALL.len(), 15);
    let legacy_names: Vec<&str> = Action::ALL
        .iter()
        .take(9)
        .map(|action| action.as_str())
        .collect();
    assert_eq!(
        legacy_names,
        vec![
            "click",
            "set-text",
            "set-value",
            "select",
            "press",
            "focus",
            "scroll-into-view",
            "key",
            "drag"
        ]
    );

    for action in Action::ALL {
        assert_eq!(Action::parse(action.as_str()), Some(action));
        assert_eq!(format!("{action}"), action.as_str());
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(json, format!("\"{}\"", action.as_str()));
        let back: Action = serde_json::from_str(&json).unwrap();
        assert_eq!(back, action);
    }

    let no_arg = [
        Action::Click,
        Action::Select,
        Action::Press,
        Action::Focus,
        Action::ScrollIntoView,
        Action::Hover,
        Action::Close,
    ];
    for action in no_arg {
        assert!(!action.needs_arg(), "{action} should not require an arg");
    }
    let with_arg = [
        Action::SetText,
        Action::SetValue,
        Action::Key,
        Action::Drag,
        Action::Resize,
        Action::Scroll,
        Action::WindowEvent,
        Action::ComposeText,
    ];
    for action in with_arg {
        assert!(action.needs_arg(), "{action} should require an arg");
    }

    assert_eq!(Action::parse("hover"), Some(Action::Hover));
    assert_eq!(Action::parse("resize"), Some(Action::Resize));
    assert_eq!(Action::parse("scroll"), Some(Action::Scroll));
    assert_eq!(Action::parse("close"), Some(Action::Close));
    assert_eq!(Action::parse("window-event"), Some(Action::WindowEvent));
    assert_eq!(Action::parse("compose-text"), Some(Action::ComposeText));
    assert_eq!(Action::parse("window"), None);
    assert_eq!(Action::parse("compose"), None);
    assert_eq!(
        serde_json::to_string(&Action::WindowEvent).unwrap(),
        "\"window-event\""
    );
    assert_eq!(
        serde_json::to_string(&Action::ComposeText).unwrap(),
        "\"compose-text\""
    );
}

#[test]
fn state_fields_and_schema_metadata_cover_transient_states_and_actions() {
    assert_eq!(StateField::ALL.len(), 13);
    for field in StateField::ALL {
        assert_eq!(StateField::parse(field.as_str()), Some(field));
        assert!(
            all_schemas()
                .iter()
                .any(|schema| schema.supports_state(field)),
            "no role schema declares state field {field:?}"
        );
    }
    for name in ["hovered", "pressed", "dragging", "drop_target"] {
        let field = StateField::parse(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(field.as_str(), name);
    }
    assert_eq!(StateField::parse("drop-target"), None);

    for action in [
        Action::Hover,
        Action::Resize,
        Action::Scroll,
        Action::Close,
        Action::WindowEvent,
        Action::ComposeText,
    ] {
        assert!(
            all_schemas()
                .iter()
                .any(|schema| schema.supports_action(action)),
            "no role schema declares action {action}"
        );
    }

    let row_schema = serde_json::to_value(schema(Role::Row)).unwrap();
    let row_states = row_schema["state"].as_array().unwrap();
    for name in ["hovered", "pressed", "dragging", "drop_target"] {
        assert!(
            row_states.iter().any(|state| state == name),
            "row schema should serialize `{name}`"
        );
    }
    let row_actions = row_schema["actions"].as_array().unwrap();
    for name in ["drag", "hover"] {
        assert!(
            row_actions.iter().any(|action| action == name),
            "row schema should serialize `{name}`"
        );
    }
}

#[test]
fn schema_validation_accepts_declared_and_rejects_undeclared_state_and_actions() {
    let button = schema(Role::Button);
    assert!(button.supports_state(StateField::Hovered));
    assert!(button.supports_state(StateField::Pressed));
    assert!(!button.supports_state(StateField::Dragging));
    assert!(!button.supports_state(StateField::DropTarget));
    assert!(button.supports_action(Action::Hover));
    assert!(button
        .validate_node(
            &Node::new("button", Role::Button, "Save")
                .hovered(true)
                .pressed(true)
                .action(Action::Hover)
        )
        .is_empty());
    for (node, field) in [
        (
            Node::new("button", Role::Button, "Save").dragging(true),
            StateField::Dragging,
        ),
        (
            Node::new("button", Role::Button, "Save").drop_target(true),
            StateField::DropTarget,
        ),
    ] {
        let diagnostics = node.validate_props();
        assert!(diagnostics
            .iter()
            .any(|d| d.kind == PropDiagnosticKind::UnsupportedState { field }));
    }

    let row = Node::new("row", Role::Row, "Row")
        .hovered(true)
        .pressed(true)
        .dragging(true)
        .drop_target(true)
        .actions(&[Action::Drag, Action::Hover]);
    assert!(row.validate_props().is_empty());

    let column = Node::new("column", Role::ColumnHeader, "Due")
        .hovered(true)
        .pressed(true)
        .dragging(true)
        .drop_target(true)
        .actions(&[Action::Click, Action::Resize, Action::Drag]);
    assert!(column.validate_props().is_empty());

    let upload = Node::new("upload", Role::Upload, "Drop files")
        .hovered(true)
        .pressed(true)
        .drop_target(true)
        .actions(&[Action::Click, Action::Drag]);
    assert!(upload.validate_props().is_empty());
    let upload_dragging = Node::new("upload", Role::Upload, "Drop files").dragging(true);
    assert!(upload_dragging.validate_props().iter().any(|d| {
        d.kind
            == PropDiagnosticKind::UnsupportedState {
                field: StateField::Dragging,
            }
    }));

    let scrollbar = Node::new("scroll", Role::Scrollbar, "Scroll")
        .hovered(true)
        .pressed(true)
        .dragging(true)
        .actions(&[Action::Drag, Action::Scroll]);
    assert!(scrollbar.validate_props().is_empty());

    let slider = Node::new("slider", Role::Slider, "Budget")
        .hovered(true)
        .pressed(true)
        .dragging(true)
        .action(Action::SetValue);
    assert!(slider.validate_props().is_empty());
    let slider_drop_target = Node::new("slider", Role::Slider, "Budget").drop_target(true);
    assert!(slider_drop_target.validate_props().iter().any(|d| {
        d.kind
            == PropDiagnosticKind::UnsupportedState {
                field: StateField::DropTarget,
            }
    }));

    for role in [Role::Scroll, Role::List, Role::TreeView] {
        let node = Node::new("scroll-target", role, "Content").action(Action::Scroll);
        assert!(
            node.validate_props().is_empty(),
            "{role:?} should accept Scroll action"
        );
    }

    let input = Node::new("input", Role::TextInput, "Title")
        .hovered(true)
        .actions(&[Action::SetText, Action::ComposeText, Action::Hover]);
    assert!(input.validate_props().is_empty());
    let input_pressed = Node::new("input", Role::TextInput, "Title").pressed(true);
    assert!(input_pressed.validate_props().iter().any(|d| {
        d.kind
            == PropDiagnosticKind::UnsupportedState {
                field: StateField::Pressed,
            }
    }));

    for role in [
        Role::Dialog,
        Role::Drawer,
        Role::BottomSheet,
        Role::ConfirmDialog,
    ] {
        let node = Node::new("overlay", role, "Confirm").action(Action::Close);
        assert!(
            node.validate_props().is_empty(),
            "{role:?} should accept Close action"
        );
    }
    let toast = Node::new("toast", Role::Toast, "Saved").action(Action::Close);
    assert!(toast.validate_props().is_empty());

    let window = Node::new("app", Role::Window, "Demo").actions(&[
        Action::Close,
        Action::Resize,
        Action::WindowEvent,
    ]);
    assert!(window.validate_props().is_empty());
    let hovered_window = Node::new("app", Role::Window, "Demo").hovered(true);
    let diagnostics = hovered_window.validate_props();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code(), "props/unsupported-state");
    assert!(matches!(
        diagnostics[0].kind,
        PropDiagnosticKind::UnsupportedState {
            field: StateField::Hovered
        }
    ));

    let card = Node::new("card", Role::Card, "Task")
        .hovered(true)
        .dragging(true)
        .drop_target(true)
        .action(Action::Drag);
    assert!(card.validate_props().is_empty());
    let card_pressed = Node::new("card", Role::Card, "Task").pressed(true);
    assert!(card_pressed.validate_props().iter().any(|d| {
        d.kind
            == PropDiagnosticKind::UnsupportedState {
                field: StateField::Pressed,
            }
    }));

    let bad_action = Node::new("button", Role::Button, "Save").action(Action::WindowEvent);
    let diagnostics = bad_action.validate_props();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code(), "props/unsupported-action");
    assert_eq!(
        diagnostics[0].kind,
        PropDiagnosticKind::UnsupportedAction {
            action: Action::WindowEvent
        }
    );
}

#[test]
fn tree_validation_reports_new_state_and_action_diagnostics_in_preorder() {
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "Demo")
            .child(Node::new("button", Role::Button, "Save").action(Action::ComposeText))
            .child(Node::new("card", Role::Card, "Card").pressed(true))
            .child(
                Node::new("row", Role::Row, "Row")
                    .dragging(true)
                    .drop_target(true),
            ),
    );
    let issues = validate_tree_props(&tree);
    let summary: Vec<(&str, &str)> = issues
        .iter()
        .map(|issue| (issue.node_id.as_str(), issue.diagnostic.code()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("button", "props/unsupported-action"),
            ("card", "props/unsupported-state")
        ]
    );
    assert!(matches!(
        issues[0].diagnostic.kind,
        PropDiagnosticKind::UnsupportedAction {
            action: Action::ComposeText
        }
    ));
    assert!(matches!(
        issues[1].diagnostic.kind,
        PropDiagnosticKind::UnsupportedState {
            field: StateField::Pressed
        }
    ));
}
