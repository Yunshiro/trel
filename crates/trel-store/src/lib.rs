//! `trel-store`: the storage abstraction shared by the runtime and generated apps.
//!
//! A store persists named collections of records as ordered JSON objects. Every row must be
//! a JSON object with a unique non-empty string `id`; collection reads return rows in their
//! saved order and return `None` when the collection has never been written (an existing but
//! empty collection returns `Some(vec![])`). This lets a generated app tell a fresh database
//! (seed initial rows) apart from a database where the user deleted every row.
//!
//! The crate itself is backend-neutral and contains [`MemoryStore`] plus the path and
//! configuration types. The SQLite backend lives in `trel-store-sqlite` (`rusqlite` with the
//! bundled SQLite amalgamation).

use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fmt;

pub mod path;
pub use path::{
    resolve_store_path, resolve_store_path_with_override, validate_store_path, DEFAULT_STORE_PATH,
    STORE_PATH_ENV,
};

/// Storage backend declared by `app.store`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreBackend {
    Memory,
    Sqlite,
}

impl StoreBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            StoreBackend::Memory => "memory",
            StoreBackend::Sqlite => "sqlite",
        }
    }
}

/// Persistent store configuration attached to a session for a generated app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreConfig {
    pub backend: StoreBackend,
    /// Project-relative SQLite path (`app.store_path`); `None` uses
    /// [`DEFAULT_STORE_PATH`]. Must be `None` for [`StoreBackend::Memory`].
    pub path: Option<String>,
}

impl StoreConfig {
    pub fn memory() -> Self {
        Self {
            backend: StoreBackend::Memory,
            path: None,
        }
    }

    pub fn sqlite() -> Self {
        Self {
            backend: StoreBackend::Sqlite,
            path: None,
        }
    }

    pub fn sqlite_at(path: impl Into<String>) -> Self {
        Self {
            backend: StoreBackend::Sqlite,
            path: Some(path.into()),
        }
    }
}

/// Structured store failure. All variants carry a human-readable message suitable for
/// wrapping in a `UserError` or surfacing from tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Invalid configuration (for example `path` set for the memory backend).
    InvalidConfig(String),
    /// Invalid or unsafe store path (absolute path, `..`, escaping symlink, bad extension).
    InvalidPath(String),
    /// Filesystem I/O failure.
    Io(String),
    /// Backend-specific failure (SQLite error, serialization failure, ...).
    Backend(String),
    /// Existing store file or stored data is corrupt or unsupported.
    Corrupt(String),
    /// A row failed validation (not an object, missing/empty/duplicate `id`).
    InvalidRow(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::InvalidConfig(message) => write!(f, "invalid store config: {message}"),
            StoreError::InvalidPath(message) => write!(f, "invalid store path: {message}"),
            StoreError::Io(message) => write!(f, "store I/O error: {message}"),
            StoreError::Backend(message) => write!(f, "store backend error: {message}"),
            StoreError::Corrupt(message) => write!(f, "corrupt store: {message}"),
            StoreError::InvalidRow(message) => write!(f, "invalid store row: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Collection-oriented persistent storage abstraction.
///
/// Implementations must be atomic at collection level: a failed [`Store::save_rows`] leaves
/// the previous collection contents (and whether the collection existed) untouched.
pub trait Store: Send {
    /// Returns `Ok(None)` when `collection` has never been written, otherwise the rows in
    /// the order they were last saved. An existing empty collection returns `Some(vec![])`.
    fn load_rows(&mut self, collection: &str) -> Result<Option<Vec<Value>>, StoreError>;

    /// Atomically replaces all rows of `collection` with `rows` (order preserved).
    ///
    /// Every row must be a JSON object with a unique non-empty string `id`; otherwise
    /// [`StoreError::InvalidRow`] is returned and the store is left unchanged.
    fn save_rows(&mut self, collection: &str, rows: &[Value]) -> Result<(), StoreError>;
}

/// Maximum collection name length accepted by stores.
pub const MAX_COLLECTION_NAME_LEN: usize = 128;
/// Maximum record `id` length accepted by stores (UUIDs are 36 characters).
pub const MAX_ROW_ID_LEN: usize = 256;

/// Validates a collection name: 1..=128 ASCII letters/digits/`_`/`-`.
pub fn validate_collection_name(collection: &str) -> Result<(), StoreError> {
    if collection.is_empty() {
        return Err(StoreError::InvalidConfig(
            "collection name must not be empty".into(),
        ));
    }
    if collection.len() > MAX_COLLECTION_NAME_LEN {
        return Err(StoreError::InvalidConfig(format!(
            "collection name exceeds {MAX_COLLECTION_NAME_LEN} bytes"
        )));
    }
    if !collection
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(StoreError::InvalidConfig(format!(
            "collection name `{collection}` may contain only ASCII letters, digits, `_` or `-`"
        )));
    }
    Ok(())
}

/// Validates rows and returns their ids in order (matching the input order).
///
/// A valid row is a JSON object whose `id` field is a non-empty string of at most
/// [`MAX_ROW_ID_LEN`] bytes, unique within the collection.
pub fn validate_rows(rows: &[Value]) -> Result<Vec<String>, StoreError> {
    let mut ids = Vec::with_capacity(rows.len());
    let mut seen = HashSet::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let Some(object) = row.as_object() else {
            return Err(StoreError::InvalidRow(format!(
                "row {index} must be a JSON object"
            )));
        };
        let Some(id) = object.get("id").and_then(Value::as_str) else {
            return Err(StoreError::InvalidRow(format!(
                "row {index} must have a string `id` field"
            )));
        };
        if id.is_empty() {
            return Err(StoreError::InvalidRow(format!(
                "row {index} has an empty `id`"
            )));
        }
        if id.len() > MAX_ROW_ID_LEN {
            return Err(StoreError::InvalidRow(format!(
                "row {index} `id` exceeds {MAX_ROW_ID_LEN} bytes"
            )));
        }
        if id.chars().any(|ch| ch.is_control()) {
            return Err(StoreError::InvalidRow(format!(
                "row {index} `id` contains control characters"
            )));
        }
        if !seen.insert(id.to_string()) {
            return Err(StoreError::InvalidRow(format!(
                "duplicate row id `{id}` in collection"
            )));
        }
        ids.push(id.to_string());
    }
    Ok(ids)
}

/// In-memory [`Store`] used as the default test/memory backend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryStore {
    collections: BTreeMap<String, Vec<Value>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Names of collections that have been written, sorted deterministically.
    pub fn collection_names(&self) -> Vec<&str> {
        self.collections.keys().map(String::as_str).collect()
    }

    pub fn contains_collection(&self, collection: &str) -> bool {
        self.collections.contains_key(collection)
    }
}

impl Store for MemoryStore {
    fn load_rows(&mut self, collection: &str) -> Result<Option<Vec<Value>>, StoreError> {
        validate_collection_name(collection)?;
        Ok(self.collections.get(collection).cloned())
    }

    fn save_rows(&mut self, collection: &str, rows: &[Value]) -> Result<(), StoreError> {
        validate_collection_name(collection)?;
        validate_rows(rows)?;
        self.collections
            .insert(collection.to_string(), rows.to_vec());
        Ok(())
    }
}
