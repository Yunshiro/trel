use serde_json::json;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use trel_store::{
    resolve_store_path_with_override, validate_store_path, MemoryStore, Store, StoreError,
    DEFAULT_STORE_PATH, STORE_PATH_ENV,
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "trel-store-test-{tag}-{}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn memory_store_distinguishes_missing_and_empty_collections_and_preserves_order() {
    let mut store = MemoryStore::new();
    assert_eq!(store.load_rows("tasks").unwrap(), None);
    assert!(!store.contains_collection("tasks"));

    let rows = vec![
        json!({ "id": "b", "title": "second" }),
        json!({ "id": "a", "title": "first" }),
    ];
    store.save_rows("tasks", &rows).unwrap();
    assert!(store.contains_collection("tasks"));
    assert_eq!(
        store.load_rows("tasks").unwrap(),
        Some(rows.clone()),
        "rows keep their saved order"
    );

    // Replacing a collection updates it atomically; other collections are independent.
    store
        .save_rows("other", &[json!({ "id": "x" })])
        .expect("save other collection");
    store.save_rows("tasks", &rows[1..]).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(rows[1..].to_vec()));
    assert_eq!(
        store.load_rows("other").unwrap(),
        Some(vec![json!({ "id": "x" })])
    );

    // An explicitly emptied collection stays present instead of looking "never written".
    store.save_rows("tasks", &[]).unwrap();
    assert_eq!(store.load_rows("tasks").unwrap(), Some(Vec::new()));
    assert_eq!(store.collection_names(), vec!["other", "tasks"]);
}

#[test]
fn memory_store_rejects_invalid_rows_atomically() {
    let mut store = MemoryStore::new();
    let valid = vec![json!({ "id": "one" })];
    store.save_rows("tasks", &valid).unwrap();

    for bad in [
        vec![json!("not-an-object")],
        vec![json!({ "title": "missing id" })],
        vec![json!({ "id": "" })],
        vec![json!({ "id": 42 })],
        vec![json!({ "id": "dup" }), json!({ "id": "dup" })],
    ] {
        let error = store.save_rows("tasks", &bad).unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidRow(_)),
            "unexpected error: {error}"
        );
        assert_eq!(
            store.load_rows("tasks").unwrap(),
            Some(valid.clone()),
            "failed save must not modify the collection"
        );
    }

    assert!(matches!(
        store.save_rows("", &[]).unwrap_err(),
        StoreError::InvalidConfig(_)
    ));
    assert!(matches!(
        store.save_rows("bad name", &[]).unwrap_err(),
        StoreError::InvalidConfig(_)
    ));
}

#[test]
fn validate_store_path_matches_project_relative_rules() {
    for good in [
        ".trel/store.sqlite3",
        "data/tasks.sqlite3",
        "data/tasks.sqlite",
        "store.db",
        "nested/dir/app.DB",
    ] {
        assert!(
            validate_store_path(good).is_ok(),
            "expected `{good}` to be valid"
        );
    }
    for bad in [
        "",
        "/etc/store.sqlite3",
        "\\store.sqlite3",
        "data\\tasks.sqlite3",
        "C:/store.sqlite3",
        "https://host/store.sqlite3",
        "../outside.sqlite3",
        "data/../tasks.sqlite3",
        "./store.sqlite3",
        "data//tasks.sqlite3",
        "data/",
        "data/store.txt",
        "data/.sqlite3",
        "data/store.sqlite3\n",
        "data/\0store.sqlite3",
    ] {
        assert!(
            validate_store_path(bad).is_err(),
            "expected `{bad:?}` to be rejected"
        );
    }
}

#[test]
fn resolve_store_path_stays_inside_project_and_supports_host_override() {
    let project = TempDir::new("resolve");
    let resolved = resolve_store_path_with_override(&project.path, None, None).unwrap();
    let root = std::fs::canonicalize(&project.path).unwrap();
    assert_eq!(resolved, root.join(DEFAULT_STORE_PATH));

    let configured =
        resolve_store_path_with_override(&project.path, Some("data/tasks.sqlite3"), None).unwrap();
    assert_eq!(configured, root.join("data").join("tasks.sqlite3"));

    // Existing parent directories resolve inside the project as well.
    std::fs::create_dir_all(project.path.join("data")).unwrap();
    let existing_parent =
        resolve_store_path_with_override(&project.path, Some("data/tasks.sqlite3"), None).unwrap();
    assert_eq!(existing_parent, root.join("data").join("tasks.sqlite3"));

    // Escape attempts via `..` or an existing directory target are rejected.
    assert!(matches!(
        resolve_store_path_with_override(&project.path, Some("../outside.sqlite3"), None)
            .unwrap_err(),
        StoreError::InvalidPath(_)
    ));
    assert!(matches!(
        resolve_store_path_with_override(&project.path, Some("data"), None).unwrap_err(),
        StoreError::InvalidPath(_)
    ));

    // A host-provided override may be absolute or relative and bypasses project-relative rules.
    let absolute = project
        .path
        .join("override.sqlite3")
        .to_string_lossy()
        .to_string();
    let overridden = resolve_store_path_with_override(
        &project.path,
        Some("data/tasks.sqlite3"),
        Some(OsStr::new(&absolute)),
    )
    .unwrap();
    assert_eq!(overridden, PathBuf::from(&absolute));
    let relative = resolve_store_path_with_override(
        &project.path,
        Some("data/tasks.sqlite3"),
        Some(OsStr::new("host/override.db")),
    )
    .unwrap();
    assert_eq!(relative, project.path.join("host/override.db"));
    assert_eq!(STORE_PATH_ENV, "TREL_STORE_PATH");
    assert!(matches!(
        resolve_store_path_with_override(&project.path, None, Some(OsStr::new("  "))).unwrap_err(),
        StoreError::InvalidPath(_)
    ));
}

#[cfg(unix)]
#[test]
fn resolve_store_path_rejects_symlink_escaping_project_root() {
    use std::os::unix::fs::symlink;

    let project = TempDir::new("symlink-project");
    let outside = TempDir::new("symlink-outside");
    std::fs::create_dir_all(project.path.join("data")).unwrap();
    symlink(&outside.path, project.path.join("data/escape")).unwrap();
    let error =
        resolve_store_path_with_override(&project.path, Some("data/escape/tasks.sqlite3"), None)
            .unwrap_err();
    assert!(
        matches!(error, StoreError::InvalidPath(_)),
        "unexpected error: {error}"
    );
}

#[test]
fn resolving_a_file_without_parent_uses_project_root() {
    let project = TempDir::new("root-file");
    let root = std::fs::canonicalize(&project.path).unwrap();
    let resolved =
        resolve_store_path_with_override(&project.path, Some("tasks.sqlite3"), None).unwrap();
    assert_eq!(resolved, root.join("tasks.sqlite3"));
}
