use serde_json::json;
use tasks_app::generated::app::TasksApp;
use tasks_app::TasksTestApp;
use trel::prelude::{Action, Actor, App, AppInit, NodeCheck, NodePatch, Principal, Session};
use trel::test::TestApp;

const TASK_1: &str = "00000000-0000-0000-0000-000000000001";
const TASK_2: &str = "00000000-0000-0000-0000-000000000002";
const TASK_3: &str = "00000000-0000-0000-0000-000000000003";

#[trel::test(screen = "Tasks", seed = 7)]
fn creates_task_through_the_form(app: &mut TestApp) {
    app.act("screens.Tasks/toolbar/new", "click");
    app.act_with("dialog.TaskForm/title", "set-text", "Buy milk");
    app.act_with("dialog.TaskForm/priority", "set-value", "High");
    app.act_with("dialog.TaskForm/due", "set-text", "2026-12-25");
    app.act("dialog.TaskForm/primary", "click");
    app.expect_state(r#"dialog == null"#);
    app.expect_state(r#"tasks.items | any(.title == "Buy milk")"#);
    app.expect_state(r#"tasks.items | any(.priority == "High")"#);
    app.expect_state(r#"tasks.total == 4"#);
    app.snapshot_tree("tasks_after_create");
}

#[trel::test(screen = "Tasks", seed = 7)]
fn form_validation_keeps_the_dialog_open(app: &mut TestApp) {
    app.act("screens.Tasks/toolbar/new", "click");
    app.act("dialog.TaskForm/primary", "click");
    app.expect_state(r#"dialog.name == "TaskForm""#);
    app.expect_state(r#"dialog.errors.title contains "empty""#);
    app.expect_state(r#"tasks.total == 3"#);
    // Fixing the field clears the error on the next edit.
    app.act_with("dialog.TaskForm/title", "set-text", "Fixed title");
    assert!(app.state()["dialog"]["errors"]["title"].is_null());
}

#[trel::test(screen = "Tasks", seed = 7)]
fn invalid_date_is_reported_on_the_field(app: &mut TestApp) {
    app.act("screens.Tasks/toolbar/new", "click");
    app.act_with("dialog.TaskForm/title", "set-text", "Plan sprint");
    app.act_with("dialog.TaskForm/due", "set-text", "2026-02-30");
    app.act("dialog.TaskForm/primary", "click");
    app.expect_state(r#"dialog.name == "TaskForm""#);
    app.expect_state(r#"dialog.errors.due contains "YYYY-MM-DD""#);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn modal_disables_background_controls(app: &mut TestApp) {
    app.act("screens.Tasks/toolbar/new", "click");
    app.expect_node(
        "screens.Tasks/toolbar/new",
        NodeCheck {
            enabled: Some(false),
            ..NodeCheck::default()
        },
    );
    let error = app.try_act("screens.Tasks/toolbar/new", "click").unwrap_err();
    assert_eq!(error.code, "node/disabled");
    app.act("dialog.TaskForm/cancel", "click");
    app.expect_state(r#"dialog == null"#);
    app.expect_node(
        "screens.Tasks/toolbar/new",
        NodeCheck {
            enabled: Some(true),
            ..NodeCheck::default()
        },
    );
}

#[trel::test(screen = "Tasks", seed = 7)]
fn creates_task_via_intent_with_observation_delta(app: &mut TestApp) {
    let before = app.session().rev();
    let created = app.invoke(
        "tasks_create",
        json!({ "title": "  Buy milk  ", "priority": "High", "due": "2026-12-25" }),
    );
    let id = created["id"].as_str().expect("create returns the new id").to_string();
    assert_eq!(app.session().rev(), before + 1);
    // The handler trimmed the title.
    app.expect_state(r#"tasks.items | any(.title == "Buy milk")"#);
    let observed = app.session().observe(Some(before)).unwrap();
    let added = observed["added"].as_array().unwrap();
    assert!(added.iter().any(|v| v.as_str() == Some(format!("screens.Tasks/table/row/{id}").as_str())));
    let last = app.trace(Some(1)).remove(0);
    assert_eq!(last.state_hash, app.state_hash());
    assert_eq!(last.actor.as_str(), "test");
}

#[trel::test(screen = "Tasks", seed = 7)]
fn invalid_intent_input_is_rejected_without_state_change(app: &mut TestApp) {
    let before = app.state_hash();
    let error = app
        .try_invoke("tasks_create", json!({ "title": "  " }))
        .unwrap_err();
    assert_eq!(error.code, "validation/field");
    assert_eq!(error.field.as_deref(), Some("title"));

    let error = app
        .try_invoke("tasks_create", json!({ "title": "Ok", "priority": "Urgent" }))
        .unwrap_err();
    assert_eq!(error.code, "input/invalid");

    let error = app.try_invoke("tasks_explode", json!({})).unwrap_err();
    assert_eq!(error.code, "intent/unknown");

    assert_eq!(app.state_hash(), before);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn filter_sort_select_and_bulk_complete(app: &mut TestApp) {
    app.invoke("tasks_set_filter", json!({ "done": false }));
    app.expect_state(r#"tasks.visible == 2"#);
    app.expect_state(r#"tasks.items | all(.done == false)"#);

    app.invoke("tasks_sort", json!({ "column": "title" }));
    let state = app.state();
    assert_eq!(state["tasks"]["items"][0]["title"], "Draft launch checklist");
    // Sorting the same column again toggles direction.
    app.invoke("tasks_sort", json!({ "column": "title" }));
    let state = app.state();
    assert_eq!(state["tasks"]["items"][0]["title"], "Review open pull requests");

    // Selection survives filter changes.
    app.invoke("tasks_select", json!({ "ids": [TASK_1, TASK_2] }));
    app.invoke("tasks_set_filter", json!({ "priority": "High" }));
    app.expect_node(
        &format!("screens.Tasks/table/row/{TASK_1}"),
        NodeCheck {
            selected: Some(true),
            ..NodeCheck::default()
        },
    );
    app.invoke("tasks_set_filter", json!({ "done": null, "priority": null }));
    let state = app.state();
    assert_eq!(state["tasks"]["selected"], json!([TASK_1, TASK_2]));
    assert_eq!(state["tasks"]["visible"], 3);

    app.invoke("tasks_complete", json!({}));
    app.expect_state(r#"tasks.items | all(.done == true)"#);
    // Undo reverts the bulk completion as one group: TASK_1 is open again, TASK_3 keeps its seed state.
    app.undo();
    let state = app.state();
    let items = state["tasks"]["items"].as_array().unwrap();
    let task_1 = items.iter().find(|item| item["id"] == TASK_1).unwrap();
    let task_3 = items.iter().find(|item| item["id"] == TASK_3).unwrap();
    assert_eq!(task_1["done"], false);
    assert_eq!(task_3["done"], true);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn delete_requires_explicit_confirmation(app: &mut TestApp) {
    let error = app
        .try_invoke("tasks_delete", json!({ "ids": [TASK_1] }))
        .expect_err("confirm = always must block unconfirmed invokes");
    assert_eq!(error.code, "confirm/required");
    app.expect_state(r#"tasks.total == 3"#);
    // Explicit confirmation performs the delete and is undoable.
    app.invoke_confirmed("tasks_delete", json!({ "ids": [TASK_1] }));
    app.expect_state(r#"tasks.total == 2"#);
    app.undo();
    app.expect_state(r#"tasks.total == 3"#);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn delete_shows_toast_timer_and_undo_restores(app: &mut TestApp) {
    app.invoke_confirmed("tasks_delete", json!({ "ids": [TASK_1] }));
    app.expect_state(&format!(r#"tasks.items | all(.id != "{TASK_1}")"#));
    app.expect_state(r#"tasks.total == 2"#);
    app.expect_node(
        "screens.Tasks/toast",
        NodeCheck {
            role: Some("toast".into()),
            ..NodeCheck::default()
        },
    );
    // The timer is scheduled on the virtual clock: nothing fires until wait().
    assert_eq!(app.session().clock_ms(), 0);
    app.wait();
    assert!(app.session().clock_ms() >= 5000);
    assert!(!app.node_exists("screens.Tasks/toast"));
    app.undo();
    app.expect_state(&format!(r#"tasks.items | any(.id == "{TASK_1}")"#));
    app.expect_state(r#"tasks.total == 3"#);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn edits_task_through_row_dialog_and_inline_edit(app: &mut TestApp) {
    app.act(&format!("screens.Tasks/table/row/{TASK_2}/edit"), "click");
    app.expect_state(r#"dialog.mode == "edit""#);
    app.expect_state(r#"dialog.title == "Review open pull requests""#);
    app.act_with("dialog.TaskForm/title", "set-text", "Review all pull requests");
    app.act_with("dialog.TaskForm/priority", "set-value", "High");
    app.act("dialog.TaskForm/primary", "click");
    app.expect_state(r#"tasks.items | any(.title == "Review all pull requests")"#);
    app.expect_state(r#"tasks.items | any(.id == "00000000-0000-0000-0000-000000000002")"#);

    // Inline edit on the title cell.
    app.act_with(
        &format!("screens.Tasks/table/row/{TASK_2}/title"),
        "set-text",
        "Reviewed inline",
    );
    app.expect_state(r#"tasks.items | any(.title == "Reviewed inline")"#);

    // Inline edit of the enum cell and clearing the optional due date.
    app.act_with(&format!("screens.Tasks/table/row/{TASK_2}/priority"), "set-value", "Low");
    app.act_with(&format!("screens.Tasks/table/row/{TASK_2}/due"), "set-text", "");
    app.expect_node(
        &format!("screens.Tasks/table/row/{TASK_2}/priority"),
        NodeCheck {
            role: Some("combobox".into()),
            value: Some("Low".into()),
            action: Some("set-value".into()),
            ..NodeCheck::default()
        },
    );
    assert!(app.state()["tasks"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == TASK_2 && item["due"].is_null()));
}

#[trel::test(screen = "Tasks", seed = 7)]
fn row_checkbox_toggles_done(app: &mut TestApp) {
    app.act(&format!("screens.Tasks/table/row/{TASK_1}/done"), "click");
    app.expect_state(&format!(r#"tasks.items | any(.id == "{TASK_1}")"#));
    let item = app.state()["tasks"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == TASK_1)
        .cloned()
        .unwrap();
    assert_eq!(item["done"], true);
    app.undo();
    let item = app.state()["tasks"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == TASK_1)
        .cloned()
        .unwrap();
    assert_eq!(item["done"], false);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn same_seed_replays_to_the_same_hash_and_tree(app: &mut TestApp) {
    // Drive this app through a scripted session.
    app.act("screens.Tasks/toolbar/new", "click");
    app.act_with("dialog.TaskForm/title", "set-text", "Deterministic task");
    app.act("dialog.TaskForm/primary", "click");
    app.invoke("tasks_sort", json!({ "column": "priority", "direction": "desc" }));
    let created = app.invoke("tasks_create", json!({ "title": "Second task" }));
    let id = created["id"].as_str().unwrap().to_string();
    app.invoke_confirmed("tasks_delete", json!({ "ids": [id] }));
    app.wait();

    // A second fresh session with the same seed and operations.
    let mut other = TestApp::new::<TasksTestApp>(7);
    other.act("screens.Tasks/toolbar/new", "click");
    other.act_with("dialog.TaskForm/title", "set-text", "Deterministic task");
    other.act("dialog.TaskForm/primary", "click");
    other.invoke("tasks_sort", json!({ "column": "priority", "direction": "desc" }));
    let created_other = other.invoke("tasks_create", json!({ "title": "Second task" }));
    let id_other = created_other["id"].as_str().unwrap().to_string();
    other.invoke_confirmed("tasks_delete", json!({ "ids": [id_other] }));
    other.wait();

    assert_eq!(id, id_other);
    assert_eq!(app.state_hash(), other.state_hash());
    assert_eq!(app.tree_json(), other.tree_json());

    // A different seed yields different generated ids.
    let mut different = TestApp::new::<TasksTestApp>(8);
    let created_diff = different.invoke("tasks_create", json!({ "title": "Second task" }));
    assert_ne!(created_diff["id"], created_other["id"]);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn checkpoint_and_redo_continue_identically(app: &mut TestApp) {
    let created = app.invoke("tasks_create", json!({ "title": "Checkpointed task" }));
    let id = created["id"].as_str().unwrap().to_string();
    app.undo();
    assert_eq!(app.session().redo_depth(), 1);

    let checkpoint = app.export_checkpoint();
    let mut restored = TestApp::from_checkpoint::<TasksTestApp>(checkpoint).unwrap();
    assert_eq!(restored.state_hash(), app.state_hash());
    assert_eq!(restored.tree_json(), app.tree_json());
    assert_eq!(restored.session().log(), app.session().log());

    app.redo();
    restored.redo();
    app.expect_state(&format!(r#"tasks.items | any(.id == "{id}")"#));
    restored.expect_state(&format!(r#"tasks.items | any(.id == "{id}")"#));

    // Host signals are logged and deterministic on the generated app too.
    app.signal("host.ready", json!({ "n": 1 }));
    restored.signal("host.ready", json!({ "n": 1 }));
    let left = app.invoke("tasks_create", json!({ "title": "After restore" }));
    let right = restored.invoke("tasks_create", json!({ "title": "After restore" }));
    assert_eq!(left, right);
    assert_eq!(restored.state_hash(), app.state_hash());
    assert_eq!(restored.tree_json(), app.tree_json());
    assert_eq!(restored.session().rev(), app.session().rev());
    assert_eq!(restored.session().log(), app.session().log());
}

#[trel::test(screen = "Tasks", seed = 7)]
fn tree_filters_and_budget_truncation_work(app: &mut TestApp) {
    let rows = app
        .session()
        .query_tree(&trel::runtime::TreeQuery {
            role: Some("row".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(rows["total"], 3);
    assert!(rows["nodes"].as_array().unwrap().iter().all(|n| n["role"] == "row"));

    let partial = app
        .session()
        .query_tree(&trel::runtime::TreeQuery {
            budget: Some(10),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(partial["truncated"], true);
    assert!(partial["cursor"].is_string());
    let cursor = partial["cursor"].as_str().unwrap().to_string();
    let next = app
        .session()
        .query_tree(&trel::runtime::TreeQuery {
            budget: Some(10),
            cursor: Some(cursor.parse().unwrap()),
            ..Default::default()
        })
        .unwrap();
    assert_ne!(partial["nodes"], next["nodes"]);
}

fn tasks_session() -> Session<TasksApp> {
    Session::launch_with_principal(7, Actor::test(), Principal::admin(), TasksApp::init)
}

fn assert_tree_matches_full_view(session: &Session<TasksApp>) {
    assert_eq!(session.app().view(), *session.tree());
}

#[test]
fn generated_incremental_views_cover_hot_paths_and_fallbacks() {
    let mut session = tasks_session();
    assert_tree_matches_full_view(&session);
    assert_eq!(session.app().view_cache_stats().full_builds, 1);

    // Inline edit: a targeted update patch without structural operations.
    session
        .act(
            &format!("screens.Tasks/table/row/{TASK_2}/title"),
            Action::SetText,
            Some("Inline incremental"),
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    let inline_patch = session.last_patch().unwrap();
    assert!(
        inline_patch
            .ops
            .iter()
            .all(|op| matches!(
                op,
                NodePatch::UpdateFields { .. } | NodePatch::UpdateState { .. }
            )),
        "inline edit should only update changed nodes: {inline_patch:?}"
    );
    assert!(
        inline_patch.ops.len() <= 4,
        "inline edit patch should stay small: {inline_patch:?}"
    );

    // Checkbox toggle and selection.
    session
        .act(
            &format!("screens.Tasks/table/row/{TASK_1}/done"),
            Action::Click,
            None,
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .act(
            &format!("screens.Tasks/table/row/{TASK_1}"),
            Action::Select,
            None,
        )
        .unwrap();
    assert_tree_matches_full_view(&session);

    // Form open, field edits, validation error, cancel.
    session
        .act("screens.Tasks/toolbar/new", Action::Click, None)
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .act(
            "dialog.TaskForm/title",
            Action::SetText,
            Some("Form title"),
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .act(
            "dialog.TaskForm/priority",
            Action::SetValue,
            Some("High"),
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .act(
            "dialog.TaskForm/due",
            Action::SetText,
            Some("2026-02-30"),
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    let invalid = session
        .act("dialog.TaskForm/primary", Action::Click, None)
        .unwrap();
    assert_eq!(invalid.result["saved"], false);
    assert_tree_matches_full_view(&session);
    session
        .act("dialog.TaskForm/cancel", Action::Click, None)
        .unwrap();
    assert_tree_matches_full_view(&session);

    // Form create submit adds a row and closes the dialog.
    session
        .act("screens.Tasks/toolbar/new", Action::Click, None)
        .unwrap();
    session
        .act(
            "dialog.TaskForm/title",
            Action::SetText,
            Some("Added via form"),
        )
        .unwrap();
    session
        .act("dialog.TaskForm/primary", Action::Click, None)
        .unwrap();
    assert_tree_matches_full_view(&session);
    let created_id = session.state()["tasks"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["title"] == "Added via form")
        .and_then(|item| item["id"].as_str())
        .expect("created task id")
        .to_string();

    // Dialog edit mode updates the row and label when saved.
    session
        .act(
            &format!("screens.Tasks/table/row/{TASK_2}/edit"),
            Action::Click,
            None,
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert_eq!(
        session.tree().find("dialog.TaskForm").unwrap().label,
        "Edit task"
    );
    session
        .act(
            "dialog.TaskForm/title",
            Action::SetText,
            Some("Inline incremental"),
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .act("dialog.TaskForm/primary", Action::Click, None)
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session.tree().find("dialog.TaskForm").is_none());

    // Complete removes a row from a filtered view and clearing the filter restores it.
    session
        .invoke("tasks_set_filter", json!({ "done": false }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session
        .tree()
        .find(&format!("screens.Tasks/table/row/{TASK_2}"))
        .is_some());
    session
        .invoke("tasks_complete", json!({ "ids": [TASK_2] }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session
        .tree()
        .find(&format!("screens.Tasks/table/row/{TASK_2}"))
        .is_none());
    session
        .invoke("tasks_set_filter", json!({ "done": null }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session
        .tree()
        .find(&format!("screens.Tasks/table/row/{TASK_2}"))
        .is_some());

    // Sort, filter to an empty table, and clear filters.
    session
        .invoke("tasks_sort", json!({ "column": "title" }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .invoke("tasks_set_filter", json!({ "priority": "Low" }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    session
        .invoke(
            "tasks_set_filter",
            json!({ "done": false, "priority": "Low" }),
        )
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session.tree().find("screens.Tasks/table/empty").is_some());
    session
        .invoke("tasks_set_filter", json!({ "done": null, "priority": null }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session.tree().find("screens.Tasks/table/empty").is_none());

    // A view-state-noop transition reuses the shared tree Arc.
    let before_noop = session.tree_arc();
    let stats_before_noop = session.app().view_cache_stats();
    session
        .invoke("tasks_set_filter", json!({}))
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &before_noop,
        &session.tree_arc()
    ));
    assert_eq!(
        session.app().view_cache_stats().empty_patches,
        stats_before_noop.empty_patches + 1
    );
    assert_tree_matches_full_view(&session);

    // Delete shows the toast; dismissing it removes the toast via structured patches.
    session
        .invoke_confirmed("tasks_delete", json!({ "ids": [created_id] }), true)
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session.tree().find("screens.Tasks/toast").is_some());
    session
        .act("screens.Tasks/toast", Action::Click, None)
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert!(session.tree().find("screens.Tasks/toast").is_none());

    let stats = session.app().view_cache_stats();
    assert_eq!(
        stats.full_builds, 1,
        "hot paths must not rebuild the full tree: {stats:?}"
    );
    assert!(stats.patch_hits >= 12, "expected targeted patches: {stats:?}");

    // Undo/redo invalidate the cache on restore and still match the full view.
    let before_undo = session.tree().clone();
    session.undo().unwrap();
    assert_tree_matches_full_view(&session);
    session.redo().unwrap();
    assert_tree_matches_full_view(&session);
    assert_eq!(session.tree(), &before_undo);

    // Checkpoint restore validates the full view and supports later patches.
    let checkpoint = session.export_checkpoint();
    let mut restored = Session::from_checkpoint_with_principal(
        checkpoint,
        Actor::test(),
        Principal::admin(),
        TasksApp::init,
    )
    .unwrap();
    assert_tree_matches_full_view(&restored);
    assert_eq!(restored.tree_json(), session.tree_json());
    let restored_builds_before_edit = restored.app().view_cache_stats().full_builds;
    assert_eq!(
        restored_builds_before_edit, 2,
        "initial launch build plus one validated restore rebuild: {:?}",
        restored.app().view_cache_stats()
    );
    restored
        .invoke("tasks_create", json!({ "title": "After checkpoint" }))
        .unwrap();
    assert_tree_matches_full_view(&restored);
    let restored_stats = restored.app().view_cache_stats();
    assert_eq!(
        restored_stats.full_builds, restored_builds_before_edit,
        "later edits must patch the validated restored view: {restored_stats:?}"
    );
    assert!(restored_stats.patch_hits > 0);

    // After undo/redo the cache was reset once, but later edits patch incrementally again.
    let after_redo_full_builds = session.app().view_cache_stats().full_builds;
    session
        .invoke("tasks_toggle", json!({ "id": TASK_1 }))
        .unwrap();
    assert_tree_matches_full_view(&session);
    assert_eq!(
        session.app().view_cache_stats().full_builds,
        after_redo_full_builds,
        "incremental patching must resume once the restored tree is cached"
    );
}

#[trel::test(screen = "Tasks", seed = 7)]
fn describe_respects_budget(app: &mut TestApp) {
    let full = app.describe();
    assert_eq!(full["screen"], "Tasks");
    assert_eq!(full["state"]["total"], 3);
    assert!(full["intents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "tasks_create"));

    let trimmed = app.session().describe(Some(10));
    assert_eq!(trimmed["truncated"], true);
    assert!(serde_json::to_string(&trimmed).unwrap().len() < serde_json::to_string(&full).unwrap().len());

    let text = app
        .session()
        .query_tree(&trel::runtime::TreeQuery {
            role: Some("button".into()),
            label: Some("delete".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(text["total"], 1);
    assert_eq!(text["nodes"][0]["label"], "Delete tasks");
}

fn next_rand(state: &mut u64, bound: u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 33) % bound
}

fn visible_ids(session: &Session<TasksApp>) -> Vec<String> {
    session.state()["tasks"]["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn random_operation_sequences_keep_incremental_view_equal_to_full_view() {
    let mut session = tasks_session();
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut created = 0usize;
    let initial_patches = session.app().view_cache_stats().patch_hits;

    for step in 0..300 {
        let ids = visible_ids(&session);
        let dialog_open = session.tree().find("dialog.TaskForm").is_some();
        if dialog_open {
            match next_rand(&mut rng, 5) {
                0 => {
                    let title = if next_rand(&mut rng, 4) == 0 {
                        String::new()
                    } else {
                        format!("Form edit {step}")
                    };
                    session
                        .act("dialog.TaskForm/title", Action::SetText, Some(&title))
                        .unwrap();
                }
                1 => {
                    let priority = ["Low", "Normal", "High"][next_rand(&mut rng, 3) as usize];
                    session
                        .act("dialog.TaskForm/priority", Action::SetValue, Some(priority))
                        .unwrap();
                }
                2 => {
                    let due = ["2026-01-15", "2026-02-30", ""][next_rand(&mut rng, 3) as usize];
                    session
                        .act("dialog.TaskForm/due", Action::SetText, Some(due))
                        .unwrap();
                }
                3 => {
                    session
                        .act("dialog.TaskForm/primary", Action::Click, None)
                        .unwrap();
                }
                _ => {
                    session
                        .act("dialog.TaskForm/cancel", Action::Click, None)
                        .unwrap();
                }
            }
        } else {
            match next_rand(&mut rng, 13) {
                0 => {
                    let title = format!("Random task {created}");
                    session
                        .invoke("tasks_create", json!({ "title": title }))
                        .unwrap();
                    created += 1;
                }
                1 if !ids.is_empty() => {
                    let id = &ids[next_rand(&mut rng, ids.len() as u64) as usize];
                    session
                        .invoke("tasks_toggle", json!({ "id": id }))
                        .unwrap();
                }
                2 if !ids.is_empty() => {
                    let id = &ids[next_rand(&mut rng, ids.len() as u64) as usize];
                    session
                        .invoke(
                            "tasks_edit",
                            json!({ "id": id, "title": format!("Edited {step}") }),
                        )
                        .unwrap();
                }
                3 if !ids.is_empty() => {
                    let id = &ids[next_rand(&mut rng, ids.len() as u64) as usize];
                    session
                        .invoke("tasks_complete", json!({ "ids": [id] }))
                        .unwrap();
                }
                4 if !ids.is_empty() => {
                    let id = &ids[next_rand(&mut rng, ids.len() as u64) as usize];
                    session
                        .invoke_confirmed("tasks_delete", json!({ "ids": [id] }), true)
                        .unwrap();
                }
                5 => {
                    let done = [json!(true), json!(false), json!(null)]
                        [next_rand(&mut rng, 3) as usize]
                        .clone();
                    session
                        .invoke("tasks_set_filter", json!({ "done": done }))
                        .unwrap();
                }
                6 => {
                    let priority = [json!("Low"), json!("Normal"), json!("High"), json!(null)]
                        [next_rand(&mut rng, 4) as usize]
                        .clone();
                    session
                        .invoke("tasks_set_filter", json!({ "priority": priority }))
                        .unwrap();
                }
                7 => {
                    let column = ["title", "priority", "due"]
                        [next_rand(&mut rng, 3) as usize];
                    let direction = if next_rand(&mut rng, 2) == 0 {
                        json!({ "column": column })
                    } else {
                        json!({ "column": column, "direction": "desc" })
                    };
                    session.invoke("tasks_sort", direction).unwrap();
                }
                8 if !ids.is_empty() => {
                    let id = &ids[next_rand(&mut rng, ids.len() as u64) as usize];
                    session
                        .invoke("tasks_select", json!({ "ids": [id] }))
                        .unwrap();
                }
                9 => {
                    session
                        .act("screens.Tasks/toolbar/new", Action::Click, None)
                        .unwrap();
                }
                10 if !ids.is_empty() => {
                    let id = &ids[next_rand(&mut rng, ids.len() as u64) as usize];
                    session
                        .act(
                            &format!("screens.Tasks/table/row/{id}/edit"),
                            Action::Click,
                            None,
                        )
                        .unwrap();
                }
                11 => {
                    let header = ["title", "priority", "due"]
                        [next_rand(&mut rng, 3) as usize];
                    session
                        .act(
                            &format!("screens.Tasks/table/header/{header}"),
                            Action::Click,
                            None,
                        )
                        .unwrap();
                }
                _ => {
                    if session.tree().find("screens.Tasks/toast").is_some() {
                        session
                            .act("screens.Tasks/toast", Action::Click, None)
                            .unwrap();
                    }
                }
            }
        }

        // Every mutation must leave the incrementally patched tree identical to a
        // freshly built full view.
        assert_tree_matches_full_view(&session);

        if step % 19 == 18 {
            let _ = session.undo();
            assert_tree_matches_full_view(&session);
        }
        if step % 29 == 28 {
            let _ = session.redo();
            assert_tree_matches_full_view(&session);
        }
    }

    assert!(created >= 5, "random sequence should create tasks");
    let stats = session.app().view_cache_stats();
    assert!(
        stats.patch_hits > initial_patches + 20,
        "expected many incremental patches across the sequence: {stats:?}"
    );
}
