use crate::{rs_str, sub, Gen};
use std::fmt::Write;
use trel_spec::{FieldDef, FieldType};

fn first_text_field<'a>(g: &'a Gen<'_>) -> Option<&'a FieldDef> {
    g.editable_fields
        .iter()
        .copied()
        .find(|f| matches!(f.ty, FieldType::Text { .. }))
}

fn first_required_text_field<'a>(g: &'a Gen<'_>) -> Option<&'a FieldDef> {
    first_text_field(g).filter(|f| matches!(f.ty, FieldType::Text { min: Some(n), .. } if n > 0))
}

fn create_input(g: &Gen, blank_text: bool) -> String {
    let mut parts = Vec::new();
    let text_name = first_text_field(g).map(|f| f.name.clone());
    for f in &g.editable_fields {
        match &f.ty {
            FieldType::Text { min, .. } => {
                let required = matches!(min, Some(n) if *n > 0);
                if required {
                    let value = if blank_text && text_name.as_deref() == Some(f.name.as_str()) {
                        "   "
                    } else {
                        "Generated sample"
                    };
                    parts.push(format!("{}: {}", rs_str(&f.name), rs_str(value)));
                }
            }
            FieldType::Date => {
                parts.push(format!("{}: \"2026-01-15\"", rs_str(&f.name)));
            }
            _ => {}
        }
    }
    format!("json!({{ {} }})", parts.join(", "))
}

fn dialog_fill_acts(g: &Gen, dialog: &str) -> String {
    let text_name = first_text_field(g).map(|f| f.name.clone());
    let mut lines = Vec::new();
    for name in g.dialog.map(|d| d.fields.clone()).unwrap_or_default() {
        let Some(f) = g.record.field(&name) else {
            continue;
        };
        let node = format!("dialog.{dialog}/{}", f.name);
        match &f.ty {
            FieldType::Text { min, .. } => {
                if matches!(min, Some(n) if *n > 0) {
                    let value = if text_name.as_deref() == Some(f.name.as_str()) {
                        "From form"
                    } else {
                        "Sample"
                    };
                    lines.push(format!(
                        "    app.act_with({}, \"set-text\", {});",
                        rs_str(&node),
                        rs_str(value)
                    ));
                }
            }
            FieldType::Date => {
                lines.push(format!(
                    "    app.act_with({}, \"set-text\", \"2026-02-01\");",
                    rs_str(&node)
                ));
            }
            _ => {}
        }
    }
    lines.join("\n")
}

pub fn emit(g: &Gen) -> String {
    let snake = &g.screen_snake;
    let screen = &g.screen.name;
    let alias = &g.test_alias;
    let dialog_name = g.dialog.map(|d| d.name.as_str()).unwrap_or("");
    let create_intent = format!("{snake}_create");
    let delete_intent = format!("{snake}_delete");
    let delete_input = format!("{snake}_delete");
    let _ = delete_input;
    let input = create_input(g, false);
    let blank_input = create_input(g, true);
    let text = first_text_field(g).map(|f| f.name.clone());
    let required_text = first_required_text_field(g).map(|f| f.name.clone());
    let has_dialog = g.has_dialog();
    let new_node = format!("screens.{screen}/toolbar/new");
    let primary = format!("dialog.{dialog_name}/primary");
    let cancel = format!("dialog.{dialog_name}/cancel");
    let toast_node = format!("screens.{screen}/toast");

    let mut s = String::new();
    s.push_str(&g.header);
    sub(
        r#"//! Default pattern tests generated from app.toml. Regenerate with `trel gen`.

#[allow(unused_imports)]
use serde_json::json;
#[allow(unused_imports)]
use trel::prelude::*;
use trel::test::TestApp;
#[allow(unused_imports)]
use @crate@::@alias@;
"#,
        &[("crate", &g.crate_name), ("alias", alias)],
    )
    .pipe(&mut s);

    // 1. initial determinism
    s.push_str(&sub(
        r#"
#[test]
fn generated_initial_state_is_deterministic() {
    let a = TestApp::new::<@alias@>(7);
    let b = TestApp::new::<@alias@>(7);
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.tree_json(), b.tree_json());
}
"#,
        &[("alias", alias)],
    ));

    // 2. create + undo (or create without an undo frame when not undoable)
    if let Some(create) = g.create {
        if create.undoable {
            s.push_str(&sub(
                r#"
#[test]
fn generated_create_and_undo() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    app.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
    app.undo();
    app.expect_state(&format!("@snake@.items | all(.id != \"{id}\")"));
}
"#,
                &[
                    ("alias", alias),
                    ("intent", &rs_str(&create_intent)),
                    ("input", &input),
                    ("snake", snake),
                ],
            ));
        } else {
            s.push_str(&sub(
                r#"
#[test]
fn generated_create_without_undo_frame() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    app.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
    assert_eq!(app.session().undo_depth(), 0);
    assert_eq!(app.session().redo_depth(), 0);
}
"#,
                &[
                    ("alias", alias),
                    ("intent", &rs_str(&create_intent)),
                    ("input", &input),
                    ("snake", snake),
                ],
            ));
        }
    }

    // 3. blank text validation
    if g.create.is_some() {
        if let Some(req) = &required_text {
            s.push_str(&sub(
                r#"
#[test]
fn generated_create_rejects_blank_text() {
    let mut app = TestApp::new::<@alias@>(7);
    let before = app.state_hash();
    let error = app
        .try_invoke(@intent@, @blank_input@)
        .expect_err("blank text must be rejected");
    assert_eq!(error.code, "validation/field");
    assert_eq!(error.field.as_deref(), Some(@field@));
    assert_eq!(app.state_hash(), before);
}
"#,
                &[
                    ("alias", alias),
                    ("intent", &rs_str(&create_intent)),
                    ("blank_input", &blank_input),
                    ("field", &rs_str(req)),
                ],
            ));
        }
    }

    // 4. dialog create flow
    if has_dialog && g.open_create_from_ui {
        if let Some(text_field) = &text {
            s.push_str(&sub(
                r##"
#[test]
fn generated_dialog_create_flow() {
    let mut app = TestApp::new::<@alias@>(7);
    app.act(@new_node@, "click");
    app.expect_state(r#"dialog.name == "@dialog@""#);
@fill_acts@
    app.act(@primary@, "click");
    app.expect_state(r#"dialog == null"#);
    app.expect_state("@snake@.items | any(.@text@ == \"From form\")");
}
"##,
                &[
                    ("alias", alias),
                    ("new_node", &rs_str(&new_node)),
                    ("dialog", dialog_name),
                    ("fill_acts", &dialog_fill_acts(g, dialog_name)),
                    ("primary", &rs_str(&primary)),
                    ("snake", snake),
                    ("text", text_field),
                ],
            ));
        }
    }

    // 5. dialog validation keeps the form open
    if has_dialog && g.open_create_from_ui {
        if let Some(req) = &required_text {
            s.push_str(&sub(
                r##"
#[test]
fn generated_dialog_validation_keeps_form_open() {
    let mut app = TestApp::new::<@alias@>(7);
    app.act(@new_node@, "click");
    app.act(@primary@, "click");
    app.expect_state(r#"dialog.name == "@dialog@""#);
    app.expect_state(r#"dialog.errors.@field@ != """#);
    app.act(@cancel@, "click");
    app.expect_state(r#"dialog == null"#);
}
"##,
                &[
                    ("alias", alias),
                    ("new_node", &rs_str(&new_node)),
                    ("primary", &rs_str(&primary)),
                    ("cancel", &rs_str(&cancel)),
                    ("dialog", dialog_name),
                    ("field", req),
                ],
            ));
        }
    }

    // 6. delete effect + virtual clock, plus undo when delete is undoable
    if g.create.is_some() && g.delete.is_some() {
        if g.delete.is_some_and(|intent| intent.undoable) {
            s.push_str(&sub(
                r#"
#[test]
fn generated_delete_effect_and_undo() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@create_intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    app.invoke_confirmed(@delete_intent@, json!({ "ids": [id] }));
    app.expect_state(&format!("@snake@.items | all(.id != \"{id}\")"));
    assert!(app
        .last_effects()
        .iter()
        .any(|record| matches!(record.effect, Effect::Timer { .. })));
    assert!(app.node_exists(@toast_node@));
    app.wait();
    assert!(!app.node_exists(@toast_node@));
    app.undo();
    app.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
}
"#,
                &[
                    ("alias", alias),
                    ("create_intent", &rs_str(&create_intent)),
                    ("delete_intent", &rs_str(&delete_intent)),
                    ("input", &input),
                    ("snake", snake),
                    ("toast_node", &rs_str(&toast_node)),
                ],
            ));
        } else {
            s.push_str(&sub(
                r#"
#[test]
fn generated_delete_effect_without_undo() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@create_intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    let undo_before = app.session().undo_depth();
    let redo_before = app.session().redo_depth();
    app.invoke_confirmed(@delete_intent@, json!({ "ids": [id] }));
    app.expect_state(&format!("@snake@.items | all(.id != \"{id}\")"));
    assert!(app
        .last_effects()
        .iter()
        .any(|record| matches!(record.effect, Effect::Timer { .. })));
    assert!(app.node_exists(@toast_node@));
    app.wait();
    assert!(!app.node_exists(@toast_node@));
    assert_eq!(app.session().undo_depth(), undo_before);
    assert_eq!(app.session().redo_depth(), redo_before);
}
"#,
                &[
                    ("alias", alias),
                    ("create_intent", &rs_str(&create_intent)),
                    ("delete_intent", &rs_str(&delete_intent)),
                    ("input", &input),
                    ("snake", snake),
                    ("toast_node", &rs_str(&toast_node)),
                ],
            ));
        }
    }

    // 7. dialog edit flow
    if has_dialog && g.open_edit_from_ui && g.create.is_some() {
        if let Some(text_field) = &text {
            let text_node = format!("dialog.{dialog_name}/{text_field}");
            s.push_str(&sub(
                r##"
#[test]
fn generated_dialog_edit_flow() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@create_intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    app.act(&format!("screens.@screen@/table/row/{}/edit", id), "click");
    app.expect_state(r#"dialog.name == "@dialog@""#);
    app.expect_state(r#"dialog.mode == "edit""#);
    app.act_with(@text_node@, "set-text", "Edited from form");
    app.act(@primary@, "click");
    app.expect_state(r#"dialog == null"#);
    app.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
    app.expect_state("@snake@.items | any(.@text@ == \"Edited from form\")");
}
"##,
                &[
                    ("alias", alias),
                    ("create_intent", &rs_str(&create_intent)),
                    ("input", &input),
                    ("screen", screen),
                    ("dialog", dialog_name),
                    ("text_node", &rs_str(&text_node)),
                    ("primary", &rs_str(&primary)),
                    ("snake", snake),
                    ("text", text_field),
                ],
            ));
        }
    }

    // 8. inline edit
    if g.create.is_some() && g.edit.is_some() && g.screen.table.inline_edit {
        if let Some(f) = g
            .editable_fields
            .iter()
            .find(|f| {
                g.screen.table.columns.iter().any(|c| c == &f.name)
                    && g.inline_editable(f)
                    && matches!(f.ty, FieldType::Text { .. })
            })
            .copied()
        {
            s.push_str(&sub(
                r#"
#[test]
fn generated_inline_edit() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@create_intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    app.act_with(
        &format!("screens.@screen@/table/row/{}/@field@", id),
        "set-text",
        "Edited inline",
    );
    app.expect_state("@snake@.items | any(.@field@ == \"Edited inline\")");
}
"#,
                &[
                    ("alias", alias),
                    ("create_intent", &rs_str(&create_intent)),
                    ("input", &input),
                    ("screen", screen),
                    ("field", &f.name),
                    ("snake", snake),
                ],
            ));
        }
    }

    // 9. operation replay determinism
    if g.create.is_some() {
        s.push_str(&sub(
            r#"
#[test]
fn generated_operations_replay_deterministically() {
    let mut a = TestApp::new::<@alias@>(7);
    let mut b = TestApp::new::<@alias@>(7);
    let left = a.invoke(@intent@, @input@);
    let right = b.invoke(@intent@, @input@);
    assert_eq!(left, right);
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.tree_json(), b.tree_json());
}
"#,
            &[
                ("alias", alias),
                ("intent", &rs_str(&create_intent)),
                ("input", &input),
            ],
        ));
    }

    // 10. redo after undo (only when create records an undo frame)
    if g.create.is_some_and(|intent| intent.undoable) {
        s.push_str(&sub(
            r#"
#[test]
fn generated_redo_after_undo_restores_created_row() {
    let mut app = TestApp::new::<@alias@>(7);
    let created = app.invoke(@intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    app.undo();
    app.redo();
    app.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
    assert_eq!(app.session().log().last().unwrap().command.label(), concat!("redo:", @intent@));
}
"#,
            &[
                ("alias", alias),
                ("intent", &rs_str(&create_intent)),
                ("input", &input),
                ("snake", snake),
            ],
        ));
    }

    // 11. host signals are accepted by the generated event handler
    s.push_str(&sub(
        r#"
#[test]
fn generated_host_signal_is_logged() {
    let mut app = TestApp::new::<@alias@>(7);
    let before = app.session().rev();
    app.session_mut()
        .signal("generated.ping", json!({ "n": 1 }))
        .unwrap();
    assert_eq!(app.session().rev(), before + 1);
    let last = app.trace(Some(1)).remove(0);
    assert_eq!(last.command.label(), "signal:generated.ping");
}
"#,
        &[("alias", alias)],
    ));

    // 11b. incremental view correctness and cache sharing (concrete session)
    if g.create.is_some() {
        let mut ops = String::new();
        let _ = write!(
            ops,
            "    let created = session.invoke({}, {}).expect(\"create\").result;\n    let id = created[\"id\"].as_str().expect(\"created id\").to_string();\n    assert_eq!(session.app().view(), *session.tree());\n",
            rs_str(&create_intent),
            input
        );
        if g.complete.is_some() && g.bool_col.is_some() {
            let _ = write!(
                ops,
                "    session.invoke({}, json!({{ \"ids\": [id] }})).expect(\"complete\");\n    assert_eq!(session.app().view(), *session.tree());\n",
                rs_str(&format!("{snake}_complete"))
            );
        }
        if g.bool_col.is_some() {
            let _ = write!(
                ops,
                "    session.invoke({}, json!({{ \"id\": id }})).expect(\"toggle\");\n    assert_eq!(session.app().view(), *session.tree());\n",
                rs_str(&format!("{snake}_toggle"))
            );
        }
        if g.edit.is_some() {
            if let Some(f) = g
                .editable_fields
                .iter()
                .find(|f| matches!(f.ty, FieldType::Text { .. }))
            {
                let _ = write!(
                    ops,
                    "    session.invoke({}, json!({{ \"id\": id, {}: \"Edited\" }})).expect(\"edit\");\n    assert_eq!(session.app().view(), *session.tree());\n",
                    rs_str(&format!("{snake}_edit")),
                    rs_str(&f.name)
                );
            }
        }
        let _ = write!(
            ops,
            "    session.invoke({}, json!({{ \"ids\": [id] }})).expect(\"select\");\n    assert_eq!(session.app().view(), *session.tree());\n",
            rs_str(&format!("{snake}_select"))
        );
        if let Some(f) = g.sort_cols.first() {
            let _ = write!(
                ops,
                "    session.invoke({}, json!({{ \"column\": {} }})).expect(\"sort\");\n    assert_eq!(session.app().view(), *session.tree());\n",
                rs_str(&format!("{snake}_sort")),
                rs_str(&f.name)
            );
        }
        if let Some(f) = g.filter_cols.first() {
            let filter_value = match &f.ty {
                FieldType::Bool => Some("true".to_string()),
                FieldType::Enum(en) => g
                    .enums
                    .get(en)
                    .and_then(|e| e.variants.first())
                    .map(|v| rs_str(v)),
                _ => None,
            };
            if let Some(value) = filter_value {
                let _ = write!(
                    ops,
                    "    session.invoke({}, json!({{ {}: {} }})).expect(\"filter\");\n    assert_eq!(session.app().view(), *session.tree());\n",
                    rs_str(&format!("{snake}_set_filter")),
                    rs_str(&f.name),
                    value
                );
            }
        }
        if g.delete.is_some() {
            let _ = write!(
                ops,
                "    session.invoke_confirmed({}, json!({{ \"ids\": [id] }}), true).expect(\"delete\");\n    assert_eq!(session.app().view(), *session.tree());\n",
                rs_str(&delete_intent)
            );
        }
        s.push_str(&sub(
            r#"
#[test]
fn generated_incremental_view_matches_full_tree_and_reuses_cache() {
    let mut session = Session::launch_with_principal(
        7,
        Actor::test(),
        Principal::admin(),
        @alias@::init,
    );
    assert_eq!(session.app().view(), *session.tree());
    assert_eq!(session.app().view_cache_stats().full_builds, 1);
@ops@    let stats = session.app().view_cache_stats();
    assert_eq!(
        stats.full_builds, 1,
        "hot-path transitions must use incremental views instead of rebuilding: {stats:?}"
    );
    assert!(stats.patch_hits > 0, "expected view_patch hits: {stats:?}");

    let shared_before = session.tree_arc();
    session
        .signal("generated.ping", json!({ "n": 1 }))
        .expect("no-op host signal");
    assert!(
        std::sync::Arc::ptr_eq(&shared_before, &session.tree_arc()),
        "unchanged state must reuse the previous shared tree Arc"
    );
    assert_eq!(session.app().view(), *session.tree());

    if session.undo_depth() > 0 {
        session.undo().expect("undo");
        assert_eq!(session.app().view(), *session.tree());
        session.redo().expect("redo");
        assert_eq!(session.app().view(), *session.tree());
    }

    let checkpoint = session.export_checkpoint();
    let restored = Session::from_checkpoint_with_principal(
        checkpoint,
        Actor::test(),
        Principal::admin(),
        @alias@::init,
    )
    .expect("restore checkpoint");
    assert_eq!(restored.app().view(), *restored.tree());
    assert_eq!(restored.tree_json(), session.tree_json());
    assert_eq!(restored.state_hash(), session.state_hash());
}
"#,
            &[("alias", alias), ("ops", &ops)],
        ));
    }

    if g.has_persistent_store() && g.create.is_some() {
        s.push_str(&sub(
            r#"
#[test]
fn generated_sqlite_store_persists_across_restart() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use trel::store::SqliteStore;

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let file = std::env::temp_dir().join(format!(
        "trel-generated-{}-{}-store.sqlite3",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_file(&file);
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(file.clone());

    let mut first = TestApp::new_with_store::<@alias@>(
        7,
        Box::new(SqliteStore::open(&file).expect("open sqlite store")),
    )
    .expect("launch store-backed app");
    let created = first.invoke(@intent@, @input@);
    let id = created["id"].as_str().expect("invoke create returns the new id").to_string();
    first.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
    let expected_hash = first.state_hash();
    let expected_tree = first.tree_json();
    drop(first);

    let mut second = TestApp::new_with_store::<@alias@>(
        7,
        Box::new(SqliteStore::open(&file).expect("reopen sqlite store")),
    )
    .expect("relaunch store-backed app");
    second.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
    assert_eq!(second.state_hash(), expected_hash);
    assert_eq!(second.tree_json(), expected_tree);
}
"#,
            &[
                ("alias", alias),
                ("intent", &rs_str(&create_intent)),
                ("input", &input),
                ("snake", snake),
            ],
        ));
    }

    s
}

trait Pipe: Sized {
    fn pipe(self, out: &mut String);
}

impl Pipe for String {
    fn pipe(self, out: &mut String) {
        out.push_str(&self);
    }
}
