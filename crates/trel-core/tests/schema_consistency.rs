use trel_core::props::{
    all_schemas, schema, validate_node_props, validate_tree_props, DescriptionMode,
    PropDiagnosticKind, StateField, ValueConstraint, ValueKind,
};
use trel_core::{
    Action, BadgeBuilder, ButtonBuilder, CellBuilder, CheckboxBuilder, ColumnHeaderBuilder,
    ComboboxBuilder, DialogBuilder, GridBuilder, IconButtonBuilder, Node, PaddingBuilder,
    PositionedBuilder, RadioBuilder, Role, RowBuilder, SemanticTree, SortDirection, StackBuilder,
    SwitchBuilder, TableBuilder, TextInputBuilder, TextareaBuilder, ToastBuilder, WrapBuilder,
};

fn valid_value_for(kind: ValueKind) -> Option<String> {
    match kind {
        ValueKind::None => Some("ignored".into()),
        ValueKind::Enum(values) => values.first().map(|value| (*value).to_string()),
        ValueKind::Date => Some("2026-12-25".into()),
        ValueKind::Time => Some("09:30".into()),
        ValueKind::Integer => Some("3".into()),
        ValueKind::Number => Some("1.5".into()),
        ValueKind::Percent => Some("50".into()),
        ValueKind::CsvNumbers => Some("1,2,3".into()),
        ValueKind::Color => Some("#0070F3".into()),
        ValueKind::ImageSource => Some("https://example.com/a.png".into()),
        ValueKind::FrameSource => Some("https://example.com/".into()),
        ValueKind::MediaSource => Some("https://example.com/a.mp4".into()),
        ValueKind::CssLength => Some("120px".into()),
        ValueKind::IconName => Some("plus".into()),
        ValueKind::Options => Some("Options: A, B".into()),
        ValueKind::Markdown => Some("# Title".into()),
        ValueKind::Code => Some("let x = 1;".into()),
        ValueKind::Text => Some("some text".into()),
    }
}

fn baseline_node(role: Role) -> Node {
    let component = schema(role);
    let mut node = Node::new("node", role, "Visible label");
    if component.value.required {
        node.value = valid_value_for(component.value.kind);
    } else if let ValueKind::Enum(values) = component.value.kind {
        // Keep an explicit value inside the enum when one is needed for a later check.
        node.value = values.first().map(|value| (*value).to_string());
    }
    node
}

fn activate_state(node: &mut Node, field: StateField) {
    match field {
        StateField::Enabled => node.state.enabled = false,
        StateField::Focused => node.state.focused = true,
        StateField::Selected => node.state.selected = true,
        StateField::Checked => node.state.checked = Some(true),
        StateField::Expanded => node.state.expanded = Some(true),
        StateField::Required => node.state.required = true,
        StateField::ReadOnly => node.state.read_only = true,
        StateField::Busy => node.state.busy = true,
        StateField::Invalid => node.state.invalid = Some("bad value".into()),
        StateField::Hovered => node.state.hovered = true,
        StateField::Pressed => node.state.pressed = true,
        StateField::Dragging => node.state.dragging = true,
        StateField::DropTarget => node.state.drop_target = true,
    }
}

#[test]
fn all_94_role_schemas_are_complete_and_stable() {
    assert_eq!(all_schemas().len(), Role::ALL.len());
    assert_eq!(Role::ALL.len(), 94);
    for (index, role) in Role::ALL.iter().copied().enumerate() {
        let component = &all_schemas()[index];
        assert_eq!(component.role, role, "schema order mismatch at {index}");
        assert_eq!(schema(role).role, role);
        assert_eq!(role.schema().role, role);
        assert!(!component.summary.trim().is_empty(), "{role:?}");
        assert!(!component.aria_role.trim().is_empty(), "{role:?}");
        assert!(!component.aria_notes.trim().is_empty(), "{role:?}");
        assert!(!component.value.meaning.trim().is_empty(), "{role:?}");
        if let ValueKind::Enum(values) = component.value.kind {
            assert!(!values.is_empty(), "{role:?} has an empty enum value list");
            let mut sorted = values.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(
                sorted.len(),
                values.len(),
                "{role:?} has duplicate enum values"
            );
        }

        let mut flags = component
            .description
            .flags
            .iter()
            .map(|f| f.name)
            .collect::<Vec<_>>();
        flags.sort_unstable();
        flags.dedup();
        assert_eq!(
            flags.len(),
            component.description.flags.len(),
            "{role:?} has duplicate flags"
        );
        for flag in component.description.flags {
            assert!(!flag.name.is_empty(), "{role:?}");
            assert!(
                !flag.name.contains(char::is_whitespace),
                "{role:?} flag `{}`",
                flag.name
            );
            assert!(!flag.name.contains('='), "{role:?} flag `{}`", flag.name);
            assert!(!flag.doc.trim().is_empty(), "{role:?} flag `{}`", flag.name);
        }

        let mut props = component
            .description
            .props
            .iter()
            .map(|p| p.key)
            .collect::<Vec<_>>();
        props.sort_unstable();
        props.dedup();
        assert_eq!(
            props.len(),
            component.description.props.len(),
            "{role:?} has duplicate props"
        );
        for prop in component.description.props {
            assert!(!prop.key.is_empty(), "{role:?}");
            assert!(
                !prop.key.contains(char::is_whitespace),
                "{role:?} prop `{}`",
                prop.key
            );
            assert!(!prop.key.contains('='), "{role:?} prop `{}`", prop.key);
            assert!(!prop.doc.trim().is_empty(), "{role:?} prop `{}`", prop.key);
            match prop.constraint {
                ValueConstraint::Int { min, max } => {
                    assert!(
                        min <= max,
                        "{role:?} prop `{}` has inverted int range",
                        prop.key
                    );
                }
                ValueConstraint::Number { min, max } => {
                    assert!(
                        min.is_finite() && max.is_finite(),
                        "{role:?} `{}`",
                        prop.key
                    );
                    assert!(
                        min <= max,
                        "{role:?} prop `{}` has inverted number range",
                        prop.key
                    );
                }
                ValueConstraint::Enum(values) => {
                    assert!(
                        !values.is_empty(),
                        "{role:?} prop `{}` has empty enum",
                        prop.key
                    );
                }
                ValueConstraint::Text | ValueConstraint::YearMonth | ValueConstraint::Offset => {}
            }
            assert!(!prop.constraint.describe().is_empty());
        }

        let mut states = component.state.to_vec();
        states.sort_by_key(|field| field.as_str());
        states.dedup();
        assert_eq!(
            states.len(),
            component.state.len(),
            "{role:?} duplicate state fields"
        );
        for field in component.state {
            assert!(StateField::ALL.contains(field), "{role:?}");
        }

        let mut actions = component.actions.to_vec();
        actions.sort_by_key(|action| action.as_str());
        actions.dedup();
        assert_eq!(
            actions.len(),
            component.actions.len(),
            "{role:?} duplicate actions"
        );
        for action in component.actions {
            assert!(Action::ALL.contains(action), "{role:?}");
        }
    }
}

fn codes_for(role: Role, description: &str) -> Vec<String> {
    schema(role)
        .description
        .parse(role, description)
        .into_diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

#[test]
fn every_schema_constraint_accepts_and_rejects_boundaries() {
    for component in all_schemas() {
        let role = component.role;
        for prop in component.description.props {
            let codes = |value: &str| {
                let description = format!("{}={value}", prop.key);
                codes_for(role, &description)
            };
            match prop.constraint {
                ValueConstraint::Int { min, max } => {
                    assert!(
                        codes(&min.to_string()).is_empty(),
                        "{role:?} {} min",
                        prop.key
                    );
                    assert!(
                        codes(&max.to_string()).is_empty(),
                        "{role:?} {} max",
                        prop.key
                    );
                    for malformed in ["", "abc", "-1", "1.5", "1e3"] {
                        let diagnostics = codes(malformed);
                        assert_eq!(
                            diagnostics.first().map(String::as_str),
                            Some("props/invalid-value"),
                            "{role:?} {} `{malformed}`",
                            prop.key
                        );
                    }
                    if min > 0 {
                        let diagnostics = codes(&(min - 1).to_string());
                        assert_eq!(
                            diagnostics.first().map(String::as_str),
                            Some("props/out-of-range"),
                            "{role:?} {} below min",
                            prop.key
                        );
                    }
                    let diagnostics = codes(&max.saturating_add(1).to_string());
                    assert_eq!(
                        diagnostics.first().map(String::as_str),
                        Some("props/out-of-range"),
                        "{role:?} {} above max",
                        prop.key
                    );
                }
                ValueConstraint::Number { min, max } => {
                    assert!(
                        codes(&min.to_string()).is_empty(),
                        "{role:?} {} min",
                        prop.key
                    );
                    assert!(
                        codes(&max.to_string()).is_empty(),
                        "{role:?} {} max",
                        prop.key
                    );
                    for (raw, expected) in [
                        ((min - 1.0).to_string(), "props/out-of-range"),
                        ((max + 1.0).to_string(), "props/out-of-range"),
                        ("".to_string(), "props/invalid-value"),
                        ("NaN".to_string(), "props/invalid-value"),
                        ("inf".to_string(), "props/invalid-value"),
                        ("-inf".to_string(), "props/invalid-value"),
                        ("abc".to_string(), "props/invalid-value"),
                    ] {
                        let diagnostics = codes(&raw);
                        assert_eq!(
                            diagnostics.first().map(String::as_str),
                            Some(expected),
                            "{role:?} {} `{raw}`",
                            prop.key
                        );
                    }
                }
                ValueConstraint::Enum(values) => {
                    for value in values {
                        assert!(codes(value).is_empty(), "{role:?} {} `{value}`", prop.key);
                    }
                    let invalid = (0..)
                        .map(|i| format!("__not_valid_{i}__"))
                        .find(|candidate| !values.contains(&candidate.as_str()))
                        .unwrap();
                    let diagnostics = codes(&invalid);
                    assert_eq!(
                        diagnostics.first().map(String::as_str),
                        Some("props/invalid-value")
                    );
                }
                ValueConstraint::Text => {
                    assert!(codes("value").is_empty(), "{role:?} {}", prop.key);
                    let diagnostics = codes("");
                    assert_eq!(
                        diagnostics.first().map(String::as_str),
                        Some("props/invalid-value")
                    );
                }
                ValueConstraint::YearMonth => {
                    for value in ["2026-06", "0001-01", "9999-12"] {
                        assert!(codes(value).is_empty(), "{role:?} {} `{value}`", prop.key);
                    }
                    for value in [
                        "",
                        "2026",
                        "0000-01",
                        "2026-00",
                        "2026-13",
                        "abcd-ef",
                        "2026-06-01",
                    ] {
                        let diagnostics = codes(value);
                        assert_eq!(
                            diagnostics.first().map(String::as_str),
                            Some("props/invalid-value"),
                            "{role:?} {} `{value}`",
                            prop.key
                        );
                    }
                }
                ValueConstraint::Offset => {
                    for value in ["0", "20", "-10", "8px", "10%", "-8192", "8192"] {
                        assert!(codes(value).is_empty(), "{role:?} {} `{value}`", prop.key);
                    }
                    for value in ["9000", "-9000", "101%", "-1%"] {
                        let diagnostics = codes(value);
                        assert_eq!(
                            diagnostics.first().map(String::as_str),
                            Some("props/out-of-range"),
                            "{role:?} {} `{value}`",
                            prop.key
                        );
                    }
                    for value in ["", "abc", "1em", "NaN"] {
                        let diagnostics = codes(value);
                        assert_eq!(
                            diagnostics.first().map(String::as_str),
                            Some("props/invalid-value"),
                            "{role:?} {} `{value}`",
                            prop.key
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn parse_props_reports_structured_diagnostics_by_description_mode() {
    for component in all_schemas() {
        let role = component.role;
        let description = "unknown=1 also <script> done";
        let parsed = component.description.parse(role, description);
        match component.description.mode {
            DescriptionMode::FreeText => {
                assert!(parsed.is_valid(), "{role:?} FreeText must not diagnose");
                assert_eq!(parsed.free_text, description);
                assert_eq!(parsed.raw_tokens().len(), 4);
                assert_eq!(parsed.get("unknown"), Some("1"));
            }
            DescriptionMode::Tokens => {
                let codes: Vec<&str> = parsed.diagnostics().iter().map(|d| d.code()).collect();
                assert!(codes.contains(&"props/unknown-prop"), "{role:?}: {codes:?}");
                assert!(
                    codes.contains(&"props/unknown-token"),
                    "{role:?}: {codes:?}"
                );
                assert!(parsed.free_text.is_empty());
            }
            DescriptionMode::Mixed => {
                let codes: Vec<&str> = parsed.diagnostics().iter().map(|d| d.code()).collect();
                assert_eq!(codes, vec!["props/unknown-prop"], "{role:?}: {codes:?}");
                assert!(parsed.free_text.contains("also"));
                assert!(parsed.free_text.contains("<script>"));
                assert!(parsed.free_text.contains("done"));
            }
        }
    }

    // Node::parse_props uses the node's role schema.
    let node = Node::new("grid", Role::Grid, "Grid").description("cols=2 gap=8");
    let parsed = node.parse_props();
    assert!(parsed.is_valid());
    assert_eq!(parsed.role, Role::Grid);
    assert_eq!(parsed.u32("cols"), Some(2));
    assert_eq!(parsed.prop("gap").unwrap().value, "8");

    let invalid = Node::new("grid", Role::Grid, "Grid").description("cols=0 gap=99 extra");
    let diags = invalid.parse_props().into_diagnostics();
    assert_eq!(
        diags.iter().map(|d| d.code()).collect::<Vec<_>>(),
        vec![
            "props/out-of-range",
            "props/out-of-range",
            "props/unknown-token"
        ]
    );
}

#[test]
fn node_validation_covers_labels_values_state_and_actions() {
    for component in all_schemas() {
        let role = component.role;
        let baseline = baseline_node(role);
        assert_eq!(
            baseline.validate_props(),
            Vec::new(),
            "baseline node for {role:?} should validate"
        );
        assert_eq!(validate_node_props(&baseline), Vec::new());

        if component.label_required {
            let mut empty_label = baseline.clone();
            empty_label.label = "  ".into();
            let diagnostics = empty_label.validate_props();
            assert!(
                diagnostics
                    .iter()
                    .any(|d| matches!(&d.kind, PropDiagnosticKind::MissingField { field } if field == "label")),
                "{role:?} must require a label"
            );
        }

        if component.value.required {
            let mut missing_value = baseline.clone();
            missing_value.value = None;
            let diagnostics = missing_value.validate_props();
            assert!(
                diagnostics
                    .iter()
                    .any(|d| matches!(&d.kind, PropDiagnosticKind::MissingField { field } if field == "value")),
                "{role:?} must require a value"
            );
        }

        if let ValueKind::Enum(values) = component.value.kind {
            let bad = (0..)
                .map(|i| format!("__not_in_enum_{i}__"))
                .find(|candidate| !values.contains(&candidate.as_str()))
                .unwrap();
            let mut node = baseline.clone();
            node.value = Some(bad.clone());
            let diagnostics = node.validate_props();
            assert!(
                diagnostics.iter().any(|d| matches!(
                    &d.kind,
                    PropDiagnosticKind::InvalidValue { key, value, .. }
                        if key == "value" && value == &bad
                )),
                "{role:?} must reject invalid enum value"
            );
        }

        if let Some(field) = StateField::ALL
            .iter()
            .copied()
            .find(|field| !component.supports_state(*field))
        {
            let mut node = baseline.clone();
            activate_state(&mut node, field);
            let diagnostics = node.validate_props();
            assert!(
                diagnostics
                    .iter()
                    .any(|d| d.kind == PropDiagnosticKind::UnsupportedState { field }),
                "{role:?} must reject state {field:?}"
            );
        }

        if let Some(action) = Action::ALL
            .iter()
            .copied()
            .find(|action| !component.supports_action(*action))
        {
            let mut node = baseline.clone();
            node = node.action(action);
            let diagnostics = node.validate_props();
            assert!(
                diagnostics
                    .iter()
                    .any(|d| d.kind == PropDiagnosticKind::UnsupportedAction { action }),
                "{role:?} must reject action {action:?}"
            );
        }
    }
}

#[test]
fn validate_tree_props_reports_issues_in_preorder() {
    let tree = SemanticTree::new(
        Node::new("root", Role::Window, "Demo")
            .child(Node::new("bad-button", Role::Button, "").description("small bogus=1"))
            .child(Node::new("bad-grid", Role::Grid, "Grid").description("cols=99")),
    );
    let issues = validate_tree_props(&tree);
    let ids: Vec<&str> = issues.iter().map(|issue| issue.node_id.as_str()).collect();
    assert_eq!(ids, vec!["bad-button", "bad-button", "bad-grid"]);
    assert_eq!(issues[0].diagnostic.code(), "props/unknown-prop");
    assert_eq!(issues[1].diagnostic.code(), "props/missing-field");
    assert_eq!(issues[2].diagnostic.code(), "props/out-of-range");

    let clean = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(Node::new(
        "btn",
        Role::Button,
        "Save",
    )));
    assert!(validate_tree_props(&clean).is_empty());
}

#[test]
fn every_typed_builder_produces_schema_valid_nodes() {
    let button = ButtonBuilder::new("btn", "Save")
        .small()
        .busy(true)
        .on_click()
        .try_build()
        .unwrap();
    assert!(button.validate_props().is_empty());

    let icon = IconButtonBuilder::new("icon", "Create")
        .icon("plus")
        .primary()
        .large()
        .busy(true)
        .tooltip("Create an item")
        .on_click()
        .try_build()
        .unwrap();
    assert!(icon.validate_props().is_empty());
    assert!(icon.children[0].validate_props().is_empty());

    let input = TextInputBuilder::new("input", "Title")
        .value("Hello")
        .hint("Enter a title")
        .password()
        .clear()
        .mono()
        .counter()
        .max_length(40)
        .prefix("#")
        .suffix("rows")
        .required(true)
        .read_only(true)
        .invalid("Required")
        .on_change()
        .try_build()
        .unwrap();
    assert!(input.validate_props().is_empty());

    let textarea = TextareaBuilder::new("textarea", "Notes")
        .value("Line")
        .hint("Optional notes")
        .required(true)
        .read_only(true)
        .invalid("Too long")
        .on_change()
        .try_build()
        .unwrap();
    assert!(textarea.validate_props().is_empty());

    let checkbox = CheckboxBuilder::new("check", "Done")
        .checked(true)
        .copy("Mark complete")
        .required(true)
        .invalid("Must agree")
        .on_click()
        .try_build()
        .unwrap();
    assert!(checkbox.validate_props().is_empty());

    let radio = RadioBuilder::new("radio", "High")
        .checked(false)
        .copy("Urgent")
        .required(true)
        .invalid("Pick one")
        .on_click()
        .try_build()
        .unwrap();
    assert!(radio.validate_props().is_empty());

    let switch = SwitchBuilder::new("switch", "Notify")
        .checked(true)
        .copy("Email me")
        .required(true)
        .invalid("Required")
        .on_click()
        .try_build()
        .unwrap();
    assert!(switch.validate_props().is_empty());

    let combobox = ComboboxBuilder::new("select", "Priority")
        .value("High")
        .options(["Low", "Normal", "High"])
        .required(true)
        .read_only(true)
        .invalid("Pick one")
        .on_select()
        .try_build()
        .unwrap();
    assert!(combobox.validate_props().is_empty());

    let table = TableBuilder::new("table", "Tasks")
        .sticky()
        .virtualized()
        .dense()
        .striped()
        .page_slice(2, 10)
        .column(
            ColumnHeaderBuilder::new("table/name", "Name")
                .width(140)
                .pin_left()
                .sort_direction(SortDirection::Asc)
                .try_build()
                .unwrap(),
        )
        .column(ColumnHeaderBuilder::new("table/secret", "Secret").hidden())
        .row(
            RowBuilder::new("table/row/1", "Row")
                .selected(true)
                .expanded(true)
                .depth(2)
                .on_select()
                .cell(
                    CellBuilder::new("table/row/1/name", "Name")
                        .value("Alpha")
                        .editable(true)
                        .on_value_edit()
                        .try_build()
                        .unwrap(),
                ),
        )
        .empty("No tasks")
        .try_build()
        .unwrap();
    assert!(table.validate_props().is_empty());
    for child in &table.children {
        assert!(
            child.validate_props().is_empty(),
            "child {}: {:?}",
            child.id,
            child.validate_props()
        );
    }

    let dialog = DialogBuilder::new("dialog.Form", "Create task")
        .text_input(TextInputBuilder::new("dialog.Form/title", "Title").required(true))
        .textarea(TextareaBuilder::new("dialog.Form/notes", "Notes").hint("Optional"))
        .combobox(
            ComboboxBuilder::new("dialog.Form/priority", "Priority")
                .value("High")
                .options(["Low", "Normal", "High"]),
        )
        .checkbox(CheckboxBuilder::new("dialog.Form/done", "Done").checked(true))
        .switch(SwitchBuilder::new("dialog.Form/notify", "Notify").checked(false))
        .secondary_button("dialog.Form/cancel", "Cancel")
        .save_button("Save")
        .try_build()
        .unwrap();
    assert!(dialog.validate_props().is_empty());
    for child in &dialog.children {
        assert!(
            child.validate_props().is_empty(),
            "dialog child {}: {:?}",
            child.id,
            child.validate_props()
        );
    }

    let toast = ToastBuilder::new("toast", "Deleted")
        .dismissible()
        .action_button("toast/undo", "Undo")
        .try_build()
        .unwrap();
    assert!(toast.validate_props().is_empty());
    assert!(toast.children[0].validate_props().is_empty());

    let badge = BadgeBuilder::new("badge", "Unread")
        .value("3")
        .accent()
        .dot()
        .child(ButtonBuilder::new("badge/open", "Open").on_click())
        .try_build()
        .unwrap();
    assert!(badge.validate_props().is_empty());
    assert!(badge.children[0].validate_props().is_empty());

    let stack = StackBuilder::new("stack", "Stack")
        .align(trel_core::builders::Alignment::TopRight)
        .center()
        .child(PositionedBuilder::new("pos", "").align(trel_core::builders::Alignment::BottomRight))
        .try_build()
        .unwrap();
    assert!(stack.validate_props().is_empty());

    let grid = GridBuilder::new("grid", "Grid")
        .cols(3)
        .gap(12)
        .fallback_cols(2)
        .child(TextInputBuilder::new("grid/input", "Input"))
        .try_build()
        .unwrap();
    assert!(grid.validate_props().is_empty());

    let wrap = WrapBuilder::new("wrap", "Wrap")
        .gap(8)
        .start()
        .end()
        .try_build()
        .unwrap();
    assert!(wrap.validate_props().is_empty());

    let padding = PaddingBuilder::new("padding", "Padding")
        .all(8)
        .x(16)
        .y(12)
        .top(4)
        .right(2)
        .bottom(6)
        .left(10)
        .fallback(8)
        .try_build()
        .unwrap();
    assert!(padding.validate_props().is_empty());

    // `try_build` surfaces the same structured diagnostics as `validate_props`.
    let errors = ButtonBuilder::new("bad", "").build().validate_props();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code(), "props/missing-field");
    let try_errors = ButtonBuilder::new("bad", "").try_build().unwrap_err();
    assert_eq!(try_errors, errors);
}

fn numeric_node(role: Role, value: &str, description: Option<&str>) -> Node {
    let mut node = Node::new("numeric", role, "Label").value(value);
    if let Some(description) = description {
        node = node.description(description);
    }
    node
}

fn assert_value_in_range(role: Role, value: &str, description: Option<&str>) {
    let node = numeric_node(role, value, description);
    let diagnostics = node.validate_props();
    assert!(
        diagnostics.is_empty(),
        "{role:?} value `{value}` (description {description:?}) should validate, got {diagnostics:?}"
    );
}

fn assert_value_out_of_range(
    role: Role,
    value: &str,
    description: Option<&str>,
    expected_fragment: &str,
) {
    let node = numeric_node(role, value, description);
    let diagnostics = node.validate_props();
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| {
            matches!(
                &diagnostic.kind,
                PropDiagnosticKind::OutOfRange { key, .. } if key == "value"
            )
        })
        .unwrap_or_else(|| {
            panic!(
                "{role:?} value `{value}` (description {description:?}) should be out of range, got {diagnostics:?}"
            )
        });
    assert_eq!(diagnostic.role, role);
    assert_eq!(diagnostic.code(), "props/out-of-range");
    match &diagnostic.kind {
        PropDiagnosticKind::OutOfRange {
            key,
            value: reported,
            expected,
        } => {
            assert_eq!(key, "value");
            assert_eq!(reported, value);
            assert!(
                expected.contains(expected_fragment),
                "{role:?} expected `{expected}` to contain `{expected_fragment}`"
            );
        }
        other => panic!("unexpected diagnostic kind: {other:?}"),
    }
    assert!(diagnostic.message.contains("out of range"));
    assert!(
        diagnostic.message.contains(expected_fragment),
        "{role:?} message `{}` should mention `{expected_fragment}`",
        diagnostic.message
    );
}

#[test]
fn semantic_value_ranges_cover_every_numeric_role() {
    // Every integer/number value role rejects a large value that its kind formats
    // fine, proving no numeric role relies on format-only validation.
    let mut checked = Vec::new();
    for component in all_schemas() {
        let role = component.role;
        match component.value.kind {
            ValueKind::Integer => {
                assert_value_out_of_range(role, "999999999999", None, "..=");
                checked.push(role);
            }
            ValueKind::Number => {
                assert_value_out_of_range(role, "999999999999.5", None, "..=");
                checked.push(role);
            }
            ValueKind::Percent => {
                assert_value_out_of_range(role, "101", None, "0..=100");
                checked.push(role);
            }
            _ => {}
        }
    }
    assert_eq!(checked.len(), 10);
}

#[test]
fn numeric_value_boundaries_are_accepted_and_outliers_rejected() {
    // Progress (`Percent`): 0..=100 with optional trailing `%`.
    for value in ["0", "0%", "42.5", "100", "100%"] {
        assert_value_in_range(Role::Progress, value, None);
    }
    for value in ["-1", "101", "100.01", "101%"] {
        assert_value_out_of_range(Role::Progress, value, None, "0..=100");
    }

    // Scrollbar: thumb position ratio 0..=1.
    for value in ["0", "0.0", "0.5", "1", "1.0", "1.00"] {
        assert_value_in_range(Role::Scrollbar, value, None);
    }
    for value in ["-0.1", "-1", "1.0001", "1.1", "2"] {
        assert_value_out_of_range(Role::Scrollbar, value, None, "0..=1");
    }

    // Pagination: 1-based page number bounded by `pages` (defaults to 1).
    assert_value_in_range(Role::Pagination, "1", None);
    assert_value_out_of_range(Role::Pagination, "0", None, "1..=1");
    assert_value_out_of_range(Role::Pagination, "2", None, "1..=1");
    for value in ["1", "5"] {
        assert_value_in_range(Role::Pagination, value, Some("pages=5"));
    }
    for value in ["0", "6"] {
        assert_value_out_of_range(Role::Pagination, value, Some("pages=5"), "1..=5");
    }

    // Grid: fallback column count 1..=12.
    for value in ["1", "12"] {
        assert_value_in_range(Role::Grid, value, None);
    }
    for value in ["-1", "0", "13"] {
        assert_value_out_of_range(Role::Grid, value, None, "1..=12");
    }

    // Padding: fallback base padding 0..=256 px.
    for value in ["0", "256"] {
        assert_value_in_range(Role::Padding, value, None);
    }
    for value in ["-1", "257"] {
        assert_value_out_of_range(Role::Padding, value, None, "0..=256");
    }

    // Scroll: fallback max size 32..=4096 px.
    for value in ["32", "4096"] {
        assert_value_in_range(Role::Scroll, value, None);
    }
    for value in ["-1", "31", "4097"] {
        assert_value_out_of_range(Role::Scroll, value, None, "32..=4096");
    }

    // Rating: 0..=max (default max 5).
    for value in ["0", "4.5", "5"] {
        assert_value_in_range(Role::Rating, value, None);
    }
    for value in ["-0.1", "5.5", "6"] {
        assert_value_out_of_range(Role::Rating, value, None, "0..=5");
    }
    assert_value_in_range(Role::Rating, "10", Some("max=10"));
    assert_value_out_of_range(Role::Rating, "10.1", Some("max=10"), "0..=10");
    assert_value_in_range(Role::Rating, "3", Some("max=3"));
    assert_value_out_of_range(Role::Rating, "4", Some("max=3"), "0..=3");

    // Slider: value in min..=max (defaults 0..=100; max <= min falls back to min + 1).
    for value in ["0", "0.5", "50", "100"] {
        assert_value_in_range(Role::Slider, value, None);
    }
    for value in ["-0.1", "100.1"] {
        assert_value_out_of_range(Role::Slider, value, None, "0..=100");
    }
    for value in ["-10", "40", "110"] {
        assert_value_in_range(Role::Slider, value, Some("min=-10 max=110"));
    }
    for value in ["-10.1", "110.1"] {
        assert_value_out_of_range(Role::Slider, value, Some("min=-10 max=110"), "-10..=110");
    }
    for value in ["10", "11"] {
        assert_value_in_range(Role::Slider, value, Some("min=10 max=5"));
    }
    assert_value_out_of_range(Role::Slider, "12", Some("min=10 max=5"), "10..=11");

    // NumberInput: finite number inside min..=max (defaults -1e9..=1e9).
    for value in ["-1000000000", "0", "3.5", "1000000000"] {
        assert_value_in_range(Role::NumberInput, value, None);
    }
    for value in ["-1000000000.1", "1000000000.1"] {
        assert_value_out_of_range(Role::NumberInput, value, None, "-1000000000..=1000000000");
    }
    for value in ["1", "100"] {
        assert_value_in_range(Role::NumberInput, value, Some("min=1 max=100"));
    }
    for value in ["0", "101"] {
        assert_value_out_of_range(Role::NumberInput, value, Some("min=1 max=100"), "1..=100");
    }
    assert_value_in_range(Role::NumberInput, "5", Some("min=5"));
    assert_value_out_of_range(Role::NumberInput, "4", Some("min=5"), "5..=1000000000");
    assert_value_in_range(Role::NumberInput, "0", Some("max=5"));
    assert_value_out_of_range(Role::NumberInput, "6", Some("max=5"), "-1000000000..=5");

    // Carousel: zero-based active slide index bounded by child count.
    assert_value_in_range(Role::Carousel, "0", None);
    for value in ["-1", "1"] {
        assert_value_out_of_range(Role::Carousel, value, None, "0..=0");
    }
    let carousel = |value: &str| {
        Node::new("carousel", Role::Carousel, "Slides")
            .value(value)
            .children(vec![
                Node::new("slide-1", Role::Text, "One"),
                Node::new("slide-2", Role::Text, "Two"),
                Node::new("slide-3", Role::Text, "Three"),
            ])
    };
    for value in ["0", "2"] {
        let diagnostics = carousel(value).validate_props();
        assert!(
            diagnostics.is_empty(),
            "carousel `{value}`: {diagnostics:?}"
        );
    }
    for value in ["-1", "3"] {
        let diagnostics = carousel(value).validate_props();
        let diagnostic = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code() == "props/out-of-range")
            .unwrap_or_else(|| {
                panic!("carousel `{value}` should be out of range: {diagnostics:?}")
            });
        assert!(diagnostic.message.contains("0..=2"));
    }

    // Format errors remain `props/invalid-value` rather than becoming out-of-range.
    for (role, value, expected) in [
        (Role::Grid, "1.5", "integer"),
        (Role::Slider, "NaN", "finite number"),
        (Role::Rating, "inf", "finite number"),
        (Role::Scrollbar, "abc", "finite number"),
        (Role::Carousel, "1.5", "integer"),
    ] {
        let diagnostics = numeric_node(role, value, None).validate_props();
        let diagnostic = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code() == "props/invalid-value")
            .unwrap_or_else(|| panic!("{role:?} `{value}` should be invalid: {diagnostics:?}"));
        match &diagnostic.kind {
            PropDiagnosticKind::InvalidValue {
                key,
                expected: actual,
                ..
            } => {
                assert_eq!(key, "value");
                assert!(actual.contains(expected));
            }
            other => panic!("unexpected diagnostic kind: {other:?}"),
        }
    }
}

#[test]
fn parse_props_stays_description_only_while_validate_props_checks_value_ranges() {
    let node = Node::new("grid", Role::Grid, "Grid")
        .description("cols=3")
        .value("99");
    let parsed = node.parse_props();
    assert!(parsed.is_valid());
    assert_eq!(parsed.u32("cols"), Some(3));

    let diagnostics = node.validate_props();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code(), "props/out-of-range");
    assert!(matches!(
        &diagnostics[0].kind,
        PropDiagnosticKind::OutOfRange { key, value, expected }
            if key == "value" && value == "99" && expected.contains("1..=12")
    ));
    assert!(diagnostics[0].message.contains("integer in 1..=12"));
}

#[test]
fn validate_tree_props_reports_out_of_range_semantic_values() {
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "Demo")
            .child(Node::new("grid", Role::Grid, "Grid").value("13"))
            .child(Node::new("scroll", Role::Scrollbar, "Scroll").value("1.5")),
    );
    let issues = validate_tree_props(&tree);
    let summary: Vec<(&str, &str)> = issues
        .iter()
        .map(|issue| (issue.node_id.as_str(), issue.diagnostic.code()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("grid", "props/out-of-range"),
            ("scroll", "props/out-of-range")
        ]
    );
    assert!(issues[0].diagnostic.message.contains("1..=12"));
    assert!(issues[1].diagnostic.message.contains("0..=1"));
}
