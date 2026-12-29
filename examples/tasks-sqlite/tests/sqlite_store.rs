use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tasks_sqlite_app::generated::store as generated_store;
use tasks_sqlite_app::TasksTestApp;
use trel::prelude::*;
use trel::store::{open_store, SqliteStore, Store, StoreBackend, StoreConfig, StoreError};
use trel::test::TestApp;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "trel-tasks-sqlite-{tag}-{}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn db(&self) -> PathBuf {
        self.path.join("tasks.sqlite3")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn open_app(path: &std::path::Path) -> TestApp {
    TestApp::new_with_store::<TasksTestApp>(
        7,
        Box::new(SqliteStore::open(path).expect("open sqlite store")),
    )
    .expect("launch store-backed app")
}

fn item_id(app: &TestApp, title: &str) -> String {
    app.state()["tasks"]["items"]
        .as_array()
        .expect("items array")
        .iter()
        .find(|item| item["title"] == title)
        .and_then(|item| item["id"].as_str())
        .unwrap_or_else(|| panic!("item with title `{title}` not found"))
        .to_string()
}

fn item_ids(app: &TestApp) -> Vec<String> {
    app.state()["tasks"]["items"]
        .as_array()
        .expect("items array")
        .iter()
        .map(|item| item["id"].as_str().expect("id string").to_string())
        .collect()
}

#[test]
fn seed_rows_are_persisted_and_reloaded_in_order() {
    let dir = TempDir::new("seed");
    let db = dir.db();

    let mut first = open_app(&db);
    assert_eq!(first.state()["tasks"]["total"], 3);
    first.expect_state(r#"tasks.items | any(.title == "Draft launch checklist")"#);
    let expected_hash = first.state_hash();
    let expected_tree = first.tree_json();
    let expected_ids = item_ids(&first);
    assert_eq!(
        expected_ids,
        vec![
            "00000000-0000-0000-0000-000000000001",
            "00000000-0000-0000-0000-000000000002",
            "00000000-0000-0000-0000-000000000003",
        ]
    );
    drop(first);

    let second = open_app(&db);
    assert_eq!(
        item_ids(&second),
        expected_ids,
        "row order survives restart"
    );
    assert_eq!(second.state_hash(), expected_hash);
    assert_eq!(second.tree_json(), expected_tree);
}

#[test]
fn form_create_edit_and_delete_persist_across_restart() {
    let dir = TempDir::new("form-flows");
    let db = dir.db();

    let mut first = open_app(&db);

    // Create through the form dialog.
    first.act("screens.Tasks/toolbar/new", "click");
    first.expect_state(r#"dialog.name == "TaskForm""#);
    first.act_with("dialog.TaskForm/title", "set-text", "Persisted via form");
    first.act_with("dialog.TaskForm/priority", "set-value", "High");
    first.act_with("dialog.TaskForm/due", "set-text", "2026-12-30");
    first.act("dialog.TaskForm/primary", "click");
    first.expect_state("dialog == null");
    first.expect_state(r#"tasks.items | any(.title == "Persisted via form")"#);
    let id = item_id(&first, "Persisted via form");

    // Edit through the form dialog.
    first.act(&format!("screens.Tasks/table/row/{id}/edit"), "click");
    first.expect_state(r#"dialog.mode == "edit""#);
    first.act_with("dialog.TaskForm/title", "set-text", "Edited via form");
    first.act("dialog.TaskForm/primary", "click");
    first.expect_state(r#"tasks.items | any(.title == "Edited via form")"#);
    first.expect_state(&format!(r#"tasks.items | any(.id == "{id}")"#));
    first.expect_state(r#"tasks.items | all(.title != "Persisted via form")"#);

    // Delete through the confirmed intent; dismiss the toast before comparing full state.
    first.invoke_confirmed("tasks_delete", json!({ "ids": [id] }));
    first.expect_state(&format!(r#"tasks.items | all(.id != "{id}")"#));
    first.act("screens.Tasks/toast", "click");
    first.expect_state("tasks.total == 3");
    let expected_hash = first.state_hash();
    let expected_tree = first.tree_json();
    drop(first);

    let mut second = open_app(&db);
    second.expect_state(r#"tasks.total == 3"#);
    second.expect_state(&format!(r#"tasks.items | all(.id != "{id}")"#));
    second.expect_state(r#"tasks.items | all(.title != "Edited via form")"#);
    second.expect_state(r#"tasks.items | any(.title == "Draft launch checklist")"#);
    assert_eq!(second.state_hash(), expected_hash);
    assert_eq!(second.tree_json(), expected_tree);
}

#[test]
fn complete_undo_redo_and_new_ids_persist_across_restart() {
    let dir = TempDir::new("undo-redo");
    let db = dir.db();

    let mut first = open_app(&db);
    let created = first.invoke(
        "tasks_create",
        json!({ "title": "Kept task", "priority": "High", "due": "2026-12-31" }),
    );
    let kept_id = created["id"].as_str().unwrap().to_string();
    first.expect_state(&format!(r#"tasks.items | any(.id == "{kept_id}")"#));
    first.invoke("tasks_complete", json!({ "ids": [kept_id] }));
    first.expect_state(&format!(r#"tasks.items | any(.id == "{kept_id}")"#));
    first.expect_state(r#"tasks.items | any(.done == true)"#);
    assert_eq!(
        first.state()["tasks"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == kept_id)
            .unwrap()["done"],
        json!(true)
    );
    let created_undone = first.invoke("tasks_create", json!({ "title": "Undone task" }));
    let undone_id = created_undone["id"].as_str().unwrap().to_string();
    first.expect_state(&format!(r#"tasks.items | any(.id == "{undone_id}")"#));
    first.undo();
    first.expect_state(&format!(r#"tasks.items | all(.id != "{undone_id}")"#));
    first.expect_state("tasks.total == 4");
    let expected_hash = first.state_hash();
    drop(first);

    let mut second = open_app(&db);
    assert_eq!(second.state_hash(), expected_hash);
    second.expect_state(&format!(r#"tasks.items | any(.id == "{kept_id}")"#));
    assert_eq!(
        second.state()["tasks"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == kept_id)
            .unwrap()["done"],
        json!(true)
    );
    second.expect_state(&format!(r#"tasks.items | all(.id != "{undone_id}")"#));

    // Redo persistence round-trip on the reopened store.
    let redone = second.invoke("tasks_create", json!({ "title": "Redone task" }));
    let redone_id = redone["id"].as_str().unwrap().to_string();
    second.undo();
    second.expect_state(&format!(r#"tasks.items | all(.id != "{redone_id}")"#));
    second.redo();
    second.expect_state(&format!(r#"tasks.items | any(.id == "{redone_id}")"#));
    let expected_ids = item_ids(&second);
    let expected_hash = second.state_hash();
    drop(second);

    let mut third = open_app(&db);
    assert_eq!(item_ids(&third), expected_ids);
    assert_eq!(third.state_hash(), expected_hash);
    third.expect_state(r#"tasks.items | any(.title == "Redone task")"#);
    // Seed ids are stable and every persisted id is unique.
    let mut unique = item_ids(&third);
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 5);

    // Reusing the same seed on a fresh session picks a non-colliding id for new rows.
    let mut fourth = open_app(&db);
    let another = fourth.invoke("tasks_create", json!({ "title": "Fresh ids" }));
    let another_id = another["id"].as_str().unwrap().to_string();
    assert!(!expected_ids.contains(&another_id));
    assert_ne!(another_id, kept_id);
    assert_ne!(another_id, redone_id);
}

#[test]
fn generated_store_config_and_safe_path_resolution() {
    let expected = StoreConfig {
        backend: StoreBackend::Sqlite,
        path: Some("data/tasks.sqlite3".to_string()),
    };
    assert_eq!(generated_store::store_config(), expected);
    assert_eq!(
        <tasks_sqlite_app::generated::app::TasksApp as AppInit>::store_config(),
        Some(expected.clone())
    );
    assert_eq!(generated_store::COLLECTION, "tasks");

    let project = TempDir::new("config-path");
    let mut store =
        open_store(&expected, &project.path).expect("open project-relative sqlite store");
    store
        .save_rows(generated_store::COLLECTION, &[])
        .expect("touch collection");
    assert!(project.path.join("data/tasks.sqlite3").is_file());

    let escaped = StoreConfig::sqlite_at("../escape.sqlite3");
    assert!(matches!(
        open_store(&escaped, &project.path),
        Err(StoreError::InvalidPath(_))
    ));
    assert!(!project
        .path
        .parent()
        .unwrap()
        .join("escape.sqlite3")
        .exists());
}

fn launch_incremental_session(path: &std::path::Path) -> Session<TasksTestApp> {
    Session::launch_with_principal_and_config_and_store(
        7,
        Actor::test(),
        Principal::admin(),
        SessionConfig::default(),
        Box::new(SqliteStore::open(path).expect("open sqlite store")),
        TasksTestApp::init,
    )
    .expect("launch incremental store session")
}

#[test]
fn incremental_view_matches_full_view_across_sqlite_restart() {
    let dir = TempDir::new("incremental-view");
    let db = dir.db();

    let mut first = launch_incremental_session(&db);
    assert_eq!(first.app().view(), *first.tree());
    assert_eq!(first.app().view_cache_stats().full_builds, 1);

    let created = first
        .invoke("tasks_create", json!({ "title": "Persisted incremental" }))
        .expect("create")
        .result;
    let id = created["id"].as_str().expect("created id").to_string();
    assert_eq!(first.app().view(), *first.tree());
    first
        .act(
            &format!("screens.Tasks/table/row/{id}/title"),
            Action::SetText,
            Some("Renamed incremental"),
        )
        .expect("inline edit");
    assert_eq!(first.app().view(), *first.tree());
    first
        .invoke("tasks_toggle", json!({ "id": id }))
        .expect("toggle");
    assert_eq!(first.app().view(), *first.tree());
    let stats = first.app().view_cache_stats();
    assert_eq!(
        stats.full_builds, 1,
        "store-backed hot paths must patch incrementally: {stats:?}"
    );
    assert!(stats.patch_hits >= 3, "{stats:?}");

    let expected_tree = first.tree_json();
    let expected_hash = first.state_hash().to_string();
    drop(first);

    let mut second = launch_incremental_session(&db);
    assert_eq!(second.tree_json(), expected_tree);
    assert_eq!(second.state_hash(), expected_hash);
    assert_eq!(second.app().view(), *second.tree());
    assert_eq!(second.app().view_cache_stats().full_builds, 1);

    // Incremental patching keeps working after loading persisted rows on restart.
    second
        .invoke(
            "tasks_edit",
            json!({ "id": id, "title": "After restart" }),
        )
        .expect("edit after restart");
    assert_eq!(second.app().view(), *second.tree());
    assert_eq!(second.app().view_cache_stats().full_builds, 1);

    // Restores invalidate the cache and recompute safely over persisted rows.
    second.undo().expect("undo");
    assert_eq!(second.app().view(), *second.tree());
    assert!(
        second
            .state()["tasks"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == id && item["title"] == "Renamed incremental")
    );
    let full_builds_after_undo = second.app().view_cache_stats().full_builds;
    second
        .invoke(
            "tasks_edit",
            json!({ "id": id, "title": "Patched after undo" }),
        )
        .expect("edit after undo");
    assert_eq!(second.app().view(), *second.tree());
    assert_eq!(
        second.app().view_cache_stats().full_builds,
        full_builds_after_undo,
        "incremental patching must resume after an undo restore"
    );
}

#[test]
fn malformed_persisted_rows_surface_as_store_corrupt() {
    let dir = TempDir::new("corrupt-row");
    let db = dir.db();
    let mut store = SqliteStore::open(&db).expect("open sqlite store");
    store
        .save_rows(
            "tasks",
            &[json!({ "id": "bad-row", "title": "missing fields" })],
        )
        .expect("store accepts generic row shape");
    let error = match TestApp::new_with_store::<TasksTestApp>(7, Box::new(store)) {
        Ok(_) => panic!("malformed record must fail to load"),
        Err(error) => error,
    };
    assert_eq!(error.code, "store/corrupt");
    assert!(error.message.contains("invalid task row"));
    assert!(error.message.contains("tasks"));
}
