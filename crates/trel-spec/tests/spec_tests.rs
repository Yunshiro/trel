use trel_spec::{
    explain, parse_str, spec_fingerprint, Confirm, FieldType, Risk, Selectable,
};

const TASKS_SPEC: &str = include_str!("../../../examples/tasks/app.toml");

fn codes(diags: &[trel_spec::Diagnostic]) -> Vec<&str> {
    diags.iter().map(|d| d.code.as_str()).collect()
}

#[test]
fn example_spec_parses_and_fingerprint_is_stable() {
    let spec = parse_str(TASKS_SPEC, "app.toml").expect("example spec must validate");
    assert_eq!(spec.schema, 1);
    assert_eq!(spec.app.name, "Tasks");
    assert_eq!(spec.app.session.as_deref(), Some("tasks-app"));
    assert_eq!(spec.app.init.as_deref(), Some("rules::seed_tasks"));

    let task = spec.types.get("Task").unwrap();
    assert_eq!(task.fields.len(), 5);
    assert_eq!(
        task.field("title").unwrap().ty,
        FieldType::Text {
            min: Some(1),
            max: Some(80)
        }
    );
    assert!(matches!(task.field("due").unwrap().ty, FieldType::Optional(_)));
    assert_eq!(
        spec.enums.get("Priority").unwrap().variants,
        vec!["Low", "Normal", "High"]
    );

    let screen = spec.table_screen().unwrap();
    assert_eq!(screen.table.columns, vec!["done", "title", "priority", "due"]);
    assert_eq!(screen.table.selectable, Selectable::Multi);
    assert_eq!(screen.table.bulk, vec!["complete", "delete"]);

    let dialog = spec.open_dialog().unwrap();
    assert_eq!(dialog.fields, vec!["title", "priority", "due"]);

    let create = spec.intent("Tasks", "create").unwrap();
    assert_eq!(create.risk, Risk::Write);
    assert_eq!(create.confirm, Confirm::Never);
    assert_eq!(create.handler.as_deref(), Some("rules::clean_draft"));
    let delete = spec.intent("Tasks", "delete").unwrap();
    assert_eq!(delete.risk, Risk::Destructive);
    assert_eq!(delete.confirm, Confirm::Always);

    // Fingerprint is deterministic and independent of parsing twice.
    let again = parse_str(TASKS_SPEC, "app.toml").unwrap();
    assert_eq!(spec_fingerprint(&spec), spec_fingerprint(&again));
    assert_eq!(spec_fingerprint(&spec).len(), 16);
}

#[test]
fn unknown_column_reports_the_documented_diagnostic() {
    let spec = TASKS_SPEC.replace(
        "columns     = [\"done\", \"title\", \"priority\", \"due\"]",
        "columns     = [\"done\", \"title\", \"priority\", \"due\", \"assignee\"]",
    );
    let diags = parse_str(&spec, "app.toml").unwrap_err();
    let diag = diags
        .iter()
        .find(|d| d.code == "TREL-SPEC-0142")
        .expect("missing TREL-SPEC-0142");
    assert_eq!(diag.message, "unknown column `assignee` in table columns");
    assert_eq!(
        diag.location.pointer,
        "/patterns/Tasks/table/columns/4"
    );
    assert_eq!(diag.expected.as_deref(), Some("one of: done, title, priority, due"));
    assert_eq!(diag.docs.as_deref(), Some("trel://diagnostics/TREL-SPEC-0142"));
}

#[test]
fn destructive_intent_cannot_skip_confirmation() {
    let spec = TASKS_SPEC.replace(
        "[patterns.Tasks.intents.delete]\ntitle    = \"Delete tasks\"\nrisk     = \"destructive\"\nconfirm  = \"always\"",
        "[patterns.Tasks.intents.delete]\ntitle    = \"Delete tasks\"\nrisk     = \"destructive\"\nconfirm  = \"never\"",
    );
    let diags = parse_str(&spec, "app.toml").unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0301").unwrap();
    assert!(diag.message.contains("confirm"));
    assert_eq!(
        diag.location.pointer,
        "/patterns/Tasks/intents/delete/confirm"
    );
}

#[test]
fn unknown_keys_and_bad_types_are_reported_with_pointers() {
    let spec = r#"
schema = 1
[app]
name = "Demo"
visible = "state.done"
[types.Item]
id = "Uuid"
title = "Text(1..=40)"
"#;
    let diags = parse_str(spec, "app.toml").unwrap_err();
    let unknown = diags.iter().find(|d| d.code == "TREL-SPEC-0011").unwrap();
    assert_eq!(unknown.location.pointer, "/app/visible");
    // Missing screens is reported too.
    assert!(codes(&diags).contains(&"TREL-SPEC-0303"));
}

#[test]
fn unknown_type_and_bad_schema_version() {
    let spec = r#"
schema = 2
[app]
name = "Demo"
[types.Item]
id = "Uuid"
title = "Text(abc)"
note = "Strng"
"#;
    let diags = parse_str(spec, "app.toml").unwrap_err();
    assert!(codes(&diags).contains(&"TREL-SPEC-0003"));
    let bad_type = diags.iter().find(|d| d.code == "TREL-SPEC-0030").unwrap();
    assert_eq!(bad_type.location.pointer, "/types/Item/title");
    // Bare identifiers are enum references; unknown ones get TREL-SPEC-0020.
    let unknown_enum = diags.iter().find(|d| d.code == "TREL-SPEC-0020").unwrap();
    assert_eq!(unknown_enum.location.pointer, "/types/Item/note");
}

#[test]
fn primary_key_cannot_be_a_table_column() {
    let spec = TASKS_SPEC.replace(
        "columns     = [\"done\", \"title\", \"priority\", \"due\"]",
        "columns     = [\"id\", \"title\"]",
    );
    let diags = parse_str(&spec, "app.toml").unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0142").unwrap();
    assert_eq!(diag.location.pointer, "/patterns/Tasks/table/columns/0");
}

#[test]
fn invalid_toml_is_a_single_diagnostic() {
    let diags = parse_str("schema = [", "app.toml").unwrap_err();
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "TREL-SPEC-0001");
}

#[test]
fn explain_covers_documented_codes() {
    let rule = explain("TREL-SPEC-0142").unwrap();
    assert!(rule.title.contains("column"));
    assert!(rule.example.contains("columns"));
    assert!(rule.docs_hint());
    assert!(explain("TREL-GEN-0001").is_some());
    assert!(explain("TREL-BUILD-0001").is_some());
    assert!(explain("NOPE").is_none());
}
