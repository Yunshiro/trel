use rusqlite::{params, Connection};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use trel_store::{MemoryStore, Store, StoreConfig, StoreError};
use trel_store_sqlite::{open_store, SqliteStore};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "trel-sqlite-test-{tag}-{}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn db(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn sample_rows() -> Vec<serde_json::Value> {
    vec![
        json!({ "id": "second", "title": "Second", "done": false }),
        json!({ "id": "first", "title": "First", "done": true }),
    ]
}

#[test]
fn sqlite_crud_round_trip_preserves_order_and_collection_presence() {
    let dir = TempDir::new("crud");
    let path = dir.db("store.sqlite3");
    let mut store = SqliteStore::open(&path).expect("open sqlite store");

    assert_eq!(store.load_rows("tasks").unwrap(), None);
    store.save_rows("tasks", &sample_rows()).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(sample_rows()));

    // Multiple collections are independent.
    store
        .save_rows("notes", &[json!({ "id": "n1", "body": "hello" })])
        .unwrap();
    assert_eq!(
        store.load_rows("notes").unwrap(),
        Some(vec![json!({ "id": "n1", "body": "hello" })])
    );

    // Replacing rows preserves the new order.
    let replacement = vec![json!({ "id": "first", "title": "Updated", "done": false })];
    store.save_rows("tasks", &replacement).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(replacement));

    // Deleting every row keeps the collection present.
    store.save_rows("tasks", &[]).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(Vec::new()));

    // Reopen from disk: data and collection presence survive restarts.
    drop(store);
    let mut reopened = SqliteStore::open(&path).expect("reopen sqlite store");
    assert_eq!(reopened.load_rows("tasks").unwrap(), Some(Vec::new()));
    assert_eq!(
        reopened.load_rows("notes").unwrap(),
        Some(vec![json!({ "id": "n1", "body": "hello" })])
    );
    reopened.save_rows("tasks", &sample_rows()).unwrap();
    drop(reopened);

    let mut third = SqliteStore::open(&path).expect("reopen sqlite store again");
    assert_eq!(third.load_rows("tasks").unwrap(), Some(sample_rows()));
}

#[test]
fn sqlite_update_delete_and_unicode_round_trip() {
    let dir = TempDir::new("unicode");
    let mut store = SqliteStore::open(dir.db("store.sqlite3")).unwrap();
    let rows = vec![
        json!({ "id": "a", "title": "你好, Trel 🌰", "due": null }),
        json!({ "id": "b", "title": "line\nbreak \"quoted\"", "due": "2026-12-29" }),
    ];
    store.save_rows("tasks", &rows).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(rows));
    store
        .save_rows(
            "tasks",
            &[json!({ "id": "b", "title": "edited", "due": null })],
        )
        .unwrap();
    assert_eq!(
        store.load_rows("tasks").unwrap(),
        Some(vec![json!({ "id": "b", "title": "edited", "due": null })])
    );
}

#[test]
fn sqlite_invalid_rows_fail_atomically() {
    let dir = TempDir::new("invalid");
    let mut store = SqliteStore::open(dir.db("store.sqlite3")).unwrap();
    let valid = sample_rows();
    store.save_rows("tasks", &valid).unwrap();

    for bad in [
        vec![json!("not-an-object")],
        vec![json!({ "title": "missing id" })],
        vec![json!({ "id": "" })],
        vec![json!({ "id": 7 })],
        vec![json!({ "id": "same" }), json!({ "id": "same" })],
    ] {
        let error = store.save_rows("tasks", &bad).unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidRow(_)),
            "unexpected error: {error}"
        );
        assert_eq!(
            store.load_rows("tasks").unwrap(),
            Some(valid.clone()),
            "failed save must roll back cleanly"
        );
    }

    let new_collection = vec![json!({ "title": "missing id" })];
    assert!(matches!(
        store.save_rows("new", &new_collection).unwrap_err(),
        StoreError::InvalidRow(_)
    ));
    assert_eq!(store.load_rows("new").unwrap(), None);
}

#[test]
fn corrupt_database_file_is_reported_without_panicking() {
    let dir = TempDir::new("corrupt-file");
    let path = dir.db("store.sqlite3");
    std::fs::write(&path, b"this is definitely not a sqlite database").unwrap();
    let error = SqliteStore::open(&path)
        .err()
        .expect("corrupt file must fail");
    assert!(
        matches!(error, StoreError::Corrupt(_)),
        "unexpected error: {error}"
    );
    assert!(error.to_string().contains("corrupt store"));

    // A truncated header is also corrupt.
    let short = dir.db("short.sqlite3");
    std::fs::write(&short, b"SQLite format 3\0").unwrap();
    assert!(matches!(
        SqliteStore::open(&short),
        Err(StoreError::Corrupt(_))
    ));
}

#[test]
fn corrupt_rows_and_unsupported_schema_are_detected() {
    let dir = TempDir::new("corrupt-data");
    let path = dir.db("store.sqlite3");
    let mut store = SqliteStore::open(&path).unwrap();
    store.save_rows("tasks", &sample_rows()).unwrap();
    drop(store);

    {
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE trel_rows SET data = ?1 WHERE collection = 'tasks' AND id = 'first'",
            params!["{not json"],
        )
        .unwrap();
    }
    let mut reopened = SqliteStore::open(&path).expect("schema still initializes");
    let error = reopened.load_rows("tasks").unwrap_err();
    assert!(
        matches!(error, StoreError::Corrupt(_)),
        "unexpected error: {error}"
    );
    assert!(error.to_string().contains("invalid JSON"));

    // Restore valid row data but mismatch the stored id from the JSON payload.
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE trel_rows SET data = ?1 WHERE collection = 'tasks' AND id = 'first'",
            params![serde_json::to_string(&json!({ "id": "other" })).unwrap()],
        )
        .unwrap();
    }
    let mut reopened = SqliteStore::open(&path).unwrap();
    let error = reopened.load_rows("tasks").unwrap_err();
    assert!(
        matches!(error, StoreError::Corrupt(_)),
        "unexpected: {error}"
    );

    // Schema version mismatch is rejected at open.
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE trel_meta SET value = '2' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    }
    let error = SqliteStore::open(&path)
        .err()
        .expect("unsupported schema must fail");
    assert!(
        matches!(error, StoreError::Corrupt(_)),
        "unexpected: {error}"
    );
    assert!(error.to_string().contains("schema version"));
}

#[test]
fn in_memory_sqlite_store_works_independently() {
    let mut store = SqliteStore::open_in_memory().unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), None);
    store.save_rows("tasks", &sample_rows()).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(sample_rows()));
}

#[test]
fn open_store_handles_memory_and_project_relative_sqlite_paths() {
    let dir = TempDir::new("open");
    let mut memory = open_store(&StoreConfig::memory(), &dir.path).unwrap();
    memory.save_rows("tasks", &sample_rows()).unwrap();
    assert_eq!(memory.load_rows("tasks").unwrap(), Some(sample_rows()));

    let invalid_memory = StoreConfig {
        backend: trel_store::StoreBackend::Memory,
        path: Some("data/tasks.sqlite3".into()),
    };
    assert!(matches!(
        open_store(&invalid_memory, &dir.path),
        Err(StoreError::InvalidConfig(_))
    ));

    let relative = StoreConfig::sqlite_at("data/tasks.sqlite3");
    let mut sqlite = open_store(&relative, &dir.path).unwrap();
    sqlite.save_rows("tasks", &sample_rows()).unwrap();
    assert!(dir.path.join("data/tasks.sqlite3").is_file());

    // Default path is project-relative as well.
    let default_store = StoreConfig::sqlite();
    let mut defaulted = open_store(&default_store, &dir.path).unwrap();
    defaulted
        .save_rows("tasks", &[json!({ "id": "only" })])
        .unwrap();
    assert!(dir.path.join(".trel/store.sqlite3").is_file());

    // Invalid project-relative paths are rejected before any file is created.
    let escaped = StoreConfig::sqlite_at("../escape.sqlite3");
    assert!(matches!(
        open_store(&escaped, &dir.path),
        Err(StoreError::InvalidPath(_))
    ));
    assert!(!dir.path.parent().unwrap().join("escape.sqlite3").exists());
}

#[test]
fn memory_store_remains_usable_without_sqlite() {
    let mut store = MemoryStore::new();
    store.save_rows("tasks", &sample_rows()).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(sample_rows()));
}
