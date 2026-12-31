use trel_spec::{explain, parse_str, spec_fingerprint, Confirm, FieldType, Risk, Selectable};

fn tasks_spec() -> String {
    include_str!("../../../examples/tasks/app.toml").replace("\r\n", "\n")
}

fn codes(diags: &[trel_spec::Diagnostic]) -> Vec<&str> {
    diags.iter().map(|d| d.code.as_str()).collect()
}

#[test]
fn example_spec_parses_and_fingerprint_is_stable() {
    let spec = parse_str(&tasks_spec(), "app.toml").expect("example spec must validate");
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
    assert!(matches!(
        task.field("due").unwrap().ty,
        FieldType::Optional(_)
    ));
    assert_eq!(
        spec.enums.get("Priority").unwrap().variants,
        vec!["Low", "Normal", "High"]
    );

    let screen = spec.table_screen().unwrap();
    assert_eq!(
        screen.table.columns,
        vec!["done", "title", "priority", "due"]
    );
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
    let again = parse_str(&tasks_spec(), "app.toml").unwrap();
    assert_eq!(spec_fingerprint(&spec), spec_fingerprint(&again));
    assert_eq!(spec_fingerprint(&spec).len(), 16);
    // Adding the optional `store_path` field must not change the memory-store fingerprint.
    assert_eq!(spec_fingerprint(&spec), "f386d62485adff6d");
    assert_eq!(spec.app.store.as_deref(), Some("memory"));
    assert_eq!(spec.app.store_path, None);
    assert!(!serde_json::to_string(&spec).unwrap().contains("store_path"));
}

#[test]
fn unknown_column_reports_the_documented_diagnostic() {
    let spec = tasks_spec().replace(
        "columns     = [\"done\", \"title\", \"priority\", \"due\"]",
        "columns     = [\"done\", \"title\", \"priority\", \"due\", \"assignee\"]",
    );
    let diags = parse_str(&spec, "app.toml").unwrap_err();
    let diag = diags
        .iter()
        .find(|d| d.code == "TREL-SPEC-0142")
        .expect("missing TREL-SPEC-0142");
    assert_eq!(diag.message, "unknown column `assignee` in table columns");
    assert_eq!(diag.location.pointer, "/patterns/Tasks/table/columns/4");
    assert_eq!(
        diag.expected.as_deref(),
        Some("one of: done, title, priority, due")
    );
    assert_eq!(
        diag.docs.as_deref(),
        Some("trel://diagnostics/TREL-SPEC-0142")
    );
}

#[test]
fn intent_capability_override_is_parsed_and_validated() {
    let spec = tasks_spec();
    let parsed = parse_str(&spec, "app.toml").unwrap();
    assert_eq!(parsed.intent("Tasks", "delete").unwrap().capability, None);
    // An unset optional capability is skipped when serializing the spec (so existing
    // spec fingerprints stay unchanged).
    assert!(!serde_json::to_string(&parsed)
        .unwrap()
        .contains("\"capability\""));

    let override_spec = spec.replace(
        "[patterns.Tasks.intents.delete]\ntitle    = \"Delete tasks\"\nrisk     = \"destructive\"\nconfirm  = \"always\"\nundoable = true",
        "[patterns.Tasks.intents.delete]\ntitle    = \"Delete tasks\"\nrisk     = \"destructive\"\nconfirm  = \"always\"\nundoable = true\ncapability = \"tasks.manage\"",
    );
    let parsed = parse_str(&override_spec, "app.toml").unwrap();
    assert_eq!(
        parsed
            .intent("Tasks", "delete")
            .unwrap()
            .capability
            .as_deref(),
        Some("tasks.manage")
    );
    assert!(serde_json::to_string(&parsed)
        .unwrap()
        .contains("\"capability\":\"tasks.manage\""));

    let empty_spec = spec.replace(
        "[patterns.Tasks.intents.delete]\ntitle    = \"Delete tasks\"\nrisk     = \"destructive\"\nconfirm  = \"always\"\nundoable = true",
        "[patterns.Tasks.intents.delete]\ntitle    = \"Delete tasks\"\nrisk     = \"destructive\"\nconfirm  = \"always\"\nundoable = true\ncapability = \"  \"",
    );
    let diags = parse_str(&empty_spec, "app.toml").unwrap_err();
    let diag = diags
        .iter()
        .find(|d| d.code == "TREL-SPEC-0010" && d.location.pointer.ends_with("/capability"))
        .expect("empty capability must be diagnosed");
    assert!(diag.message.contains("capability"));
}

#[test]
fn destructive_intent_cannot_skip_confirmation() {
    let spec = tasks_spec().replace(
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
    let spec = tasks_spec().replace(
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
fn store_values_and_paths_are_validated() {
    // The SQLite store (with or without an explicit project-relative path) is accepted.
    let sqlite = tasks_spec().replace("store   = \"memory\"", "store   = \"sqlite\"");
    let parsed = parse_str(&sqlite, "app.toml").expect("sqlite store must validate");
    assert_eq!(parsed.app.store.as_deref(), Some("sqlite"));
    assert_eq!(parsed.app.store_path, None);
    let with_path = sqlite.replace(
        "store   = \"sqlite\"",
        "store   = \"sqlite\"\nstore_path = \"data/tasks.sqlite3\"",
    );
    let parsed = parse_str(&with_path, "app.toml").expect("relative sqlite path must validate");
    assert_eq!(parsed.app.store_path.as_deref(), Some("data/tasks.sqlite3"));
    assert!(serde_json::to_string(&parsed)
        .unwrap()
        .contains("\"store_path\":\"data/tasks.sqlite3\""));
    assert_ne!(
        spec_fingerprint(&parsed),
        spec_fingerprint(&parse_str(&sqlite, "app.toml").unwrap())
    );

    // Unknown backends are diagnosed at /app/store.
    let unknown = tasks_spec().replace("store   = \"memory\"", "store   = \"postgres\"");
    let diags = parse_str(&unknown, "app.toml").unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0014").unwrap();
    assert_eq!(diag.location.pointer, "/app/store");
    assert!(diag.message.contains("postgres"));
    assert!(diag.message.contains("memory"));
    assert!(diag.message.contains("sqlite"));

    // `store_path` is only valid for sqlite.
    let memory_path = tasks_spec().replace(
        "store   = \"memory\"",
        "store   = \"memory\"\nstore_path = \"data/tasks.sqlite3\"",
    );
    let diags = parse_str(&memory_path, "app.toml").unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0014").unwrap();
    assert_eq!(diag.location.pointer, "/app/store_path");
    assert!(diag.message.contains("only valid"));

    // Unsafe sqlite paths are rejected with TREL-SPEC-0014.
    for bad in [
        "../outside.sqlite3",
        "/etc/tasks.sqlite3",
        "data\\tasks.sqlite3",
        "C:/tasks.sqlite3",
        "data/tasks.txt",
        "data/../../tasks.sqlite3",
        "",
    ] {
        let spec = sqlite.replace(
            "store   = \"sqlite\"",
            &format!("store   = \"sqlite\"\nstore_path = \"{bad}\""),
        );
        let diags = parse_str(&spec, "app.toml").unwrap_err();
        let diag = diags
            .iter()
            .find(|d| d.code == "TREL-SPEC-0014")
            .unwrap_or_else(|| panic!("missing TREL-SPEC-0014 for `{bad}`"));
        assert_eq!(diag.location.pointer, "/app/store_path");
        assert!(
            diag.message.contains("invalid store path")
                || diag.message.contains("unsupported store"),
            "unexpected message for `{bad}`: {}",
            diag.message
        );
    }

    let rule = explain("TREL-SPEC-0014").unwrap();
    assert!(rule.cause.contains("sqlite"));
    assert!(rule.cause.contains("store_path"));
    assert!(rule.fix.contains("sqlite"));
}

#[test]
fn load_rejects_sqlite_store_symlink_escape() {
    let project = temp_project("store-load");
    let app = tasks_spec()
        .replace("theme   = \"design/tokens.toml\"\n", "")
        .replace(
            "store   = \"memory\"",
            "store   = \"sqlite\"\nstore_path = \"data/tasks.sqlite3\"",
        );
    std::fs::write(project.join("app.toml"), &app).unwrap();
    let app_path = project.join("app.toml");
    // Missing target directory is fine: it is created when the store opens.
    assert!(trel_spec::load(&app_path).is_ok());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = temp_project("store-outside");
        symlink(&outside, project.join("data")).unwrap();
        let diags = trel_spec::load(&app_path).unwrap_err();
        let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0014").unwrap();
        assert_eq!(diag.location.pointer, "/app/store_path");
        assert!(
            diag.message.contains("outside the project directory")
                || diag.message.contains("symlink"),
            "unexpected message: {}",
            diag.message
        );
        let _ = std::fs::remove_dir_all(&outside);
    }
    let _ = std::fs::remove_dir_all(&project);
}

#[test]
fn unsupported_store_and_invalid_theme_paths_are_diagnosed() {
    // Relative `.toml` paths are no longer restricted to the built-in name; the
    // project loading path validates readability separately.
    let custom = tasks_spec().replace(
        "theme   = \"design/tokens.toml\"",
        "theme   = \"design/custom.toml\"",
    );
    assert!(parse_str(&custom, "app.toml").is_ok());

    for bad in [
        "../outside.toml",
        "/etc/theme.toml",
        "design\\tokens.toml",
        "C:/theme.toml",
        "design/tokens.json",
        "",
    ] {
        let theme_spec = tasks_spec().replace(
            "theme   = \"design/tokens.toml\"",
            &format!("theme   = \"{bad}\""),
        );
        let diags = parse_str(&theme_spec, "app.toml").unwrap_err();
        let diag = diags
            .iter()
            .find(|d| d.code == "TREL-SPEC-0013")
            .unwrap_or_else(|| panic!("missing TREL-SPEC-0013 for `{bad}`"));
        assert_eq!(diag.location.pointer, "/app/theme");
        assert!(
            diag.message.contains("invalid theme path"),
            "unexpected message for `{bad}`: {}",
            diag.message
        );
    }
}

fn temp_project(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "trel-spec-theme-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn example_app_theme_file_loads_and_aligns_with_shadcn_zinc() {
    let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/tasks");
    let app_path = project.join("app.toml");
    let spec = trel_spec::load(&app_path).expect("example app must load with its theme");
    let theme_path = spec
        .app
        .theme
        .as_deref()
        .expect("example declares app.theme");
    assert_eq!(theme_path, "design/tokens.toml");
    let theme = trel_spec::load_theme_file(&project, theme_path).unwrap();
    assert_eq!(theme, trel_theme::Theme::shadcn_zinc());
}

#[test]
fn builtin_theme_names_are_accepted_for_app_theme() {
    for name in ["shadcn-zinc", "geist-light", "geist-dark", "light", "dark"] {
        let theme_spec = tasks_spec().replace(
            "theme   = \"design/tokens.toml\"",
            &format!("theme   = \"{name}\""),
        );
        // Parsing validates the name without requiring a theme file on disk.
        let parsed = parse_str(&theme_spec, "app.toml").expect("built-in theme name must parse");
        assert_eq!(parsed.app.theme.as_deref(), Some(name));
        let project = temp_project(&format!("builtin-{}", name.replace('-', "_")));
        std::fs::write(project.join("app.toml"), &theme_spec).unwrap();
        let loaded = trel_spec::load(&project.join("app.toml")).expect("built-in theme must load");
        let theme = trel_spec::load_theme_file(&project, loaded.app.theme.as_deref().unwrap())
            .expect("built-in theme resolves");
        assert!(theme.css_variables().contains("--surface-raised:"));
        let _ = std::fs::remove_dir_all(&project);
    }
}

#[test]
fn load_validates_theme_file_readability_and_contents() {
    let project = temp_project("load");
    let app = tasks_spec().replace(
        "theme   = \"design/tokens.toml\"",
        "theme   = \"themes/custom.toml\"",
    );
    std::fs::write(project.join("app.toml"), &app).unwrap();
    let app_path = project.join("app.toml");

    // Missing theme file -> structured TREL-SPEC-0013 at /app/theme.
    let diags = trel_spec::load(&app_path).unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0013").unwrap();
    assert_eq!(diag.location.pointer, "/app/theme");
    assert!(diag.message.contains("cannot read theme file"));
    assert!(diag.message.contains("themes/custom.toml"));

    std::fs::create_dir_all(project.join("themes")).unwrap();
    std::fs::write(
        project.join("themes/custom.toml"),
        "extends = \"light\"\n[color]\ncanvas = \"#101010\"\n",
    )
    .unwrap();
    let spec = trel_spec::load(&app_path).expect("readable valid theme must load");
    assert_eq!(spec.app.theme.as_deref(), Some("themes/custom.toml"));

    // Invalid token value -> TREL-SPEC-0013 with the token pointer in the message.
    std::fs::write(
        project.join("themes/custom.toml"),
        "extends = \"light\"\n[color]\ncanvas = \"red\"\n",
    )
    .unwrap();
    let diags = trel_spec::load(&app_path).unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0013").unwrap();
    assert_eq!(diag.location.pointer, "/app/theme");
    assert!(diag.message.contains("/color/canvas"));
    assert!(diag.message.contains("invalid color"));

    // Invalid dark token and unsafe extension values -> TREL-SPEC-0013.
    std::fs::write(
        project.join("themes/custom.toml"),
        "extends = \"light\"\n[dark.color]\ncanvas = \"blue\"\n[component.button]\nbackground = \"red; display: none\"\n",
    )
    .unwrap();
    let diags = trel_spec::load(&app_path).unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0013").unwrap();
    assert_eq!(diag.location.pointer, "/app/theme");
    assert!(diag.message.contains("/dark/color/canvas"));
    assert!(diag.message.contains("/component/button/background"));

    // Valid custom dark tokens and extension points load.
    std::fs::write(
        project.join("themes/custom.toml"),
        "extends = \"light\"\n[dark.color]\ncanvas = \"#050505\"\n[css]\nbrand = \"#B45309\"\n[component.button]\nborder_radius = \"10px\"\n",
    )
    .unwrap();
    let theme = trel_spec::load_theme_file(&project, "themes/custom.toml").unwrap();
    assert_eq!(theme.get_dark("--bg-canvas"), Some("#050505"));
    assert!(theme.css_variables().contains("--trel-brand: #B45309;"));
    assert!(theme.css_components().contains(".btn {"));

    // Strict standalone theme with a missing token is rejected as well.
    std::fs::write(
        project.join("themes/custom.toml"),
        "[color]\ncanvas = \"#101010\"\n",
    )
    .unwrap();
    let diags = trel_spec::load(&app_path).unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0013").unwrap();
    assert!(diag.message.contains("missing required token"));

    let _ = std::fs::remove_dir_all(&project);
}

#[cfg(unix)]
#[test]
fn theme_symlink_escaping_project_root_is_rejected() {
    use std::os::unix::fs::symlink;
    let project = temp_project("symlink");
    let outside = temp_project("outside");
    std::fs::write(
        outside.join("theme.toml"),
        "extends = \"light\"\n[color]\ncanvas = \"#101010\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.join("themes")).unwrap();
    symlink(outside.join("theme.toml"), project.join("themes/link.toml")).unwrap();
    let app = tasks_spec().replace(
        "theme   = \"design/tokens.toml\"",
        "theme   = \"themes/link.toml\"",
    );
    std::fs::write(project.join("app.toml"), app).unwrap();
    let diags = trel_spec::load(&project.join("app.toml")).unwrap_err();
    let diag = diags.iter().find(|d| d.code == "TREL-SPEC-0013").unwrap();
    assert!(diag.message.contains("outside the project directory"));
    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&outside);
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
