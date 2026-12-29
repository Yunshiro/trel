//! `trel-store-sqlite`: SQLite backend for [`trel_store::Store`].
//!
//! Rows are stored one per record in `trel_rows(collection, position, id, data)` with a
//! deterministic `position` preserving insertion order. Writing a collection replaces all
//! of its rows in a single SQLite transaction, so a failed save never leaves a partial
//! collection behind. Collection existence is tracked separately from rows to distinguish
//! "never written" (`None`) from "persisted empty collection" (`Some(vec![])`).
//!
//! The bundled SQLite amalgamation is compiled through `libsqlite3-sys`/`cc`; no system
//! SQLite library is required. Store files are dedicated Trel databases, not general-purpose
//! schema migration targets (a `trel_meta` marker only accepts schema version `1`).

use rusqlite::{params, Connection, Error as SqliteError, ErrorCode, OptionalExtension};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::Duration;
use trel_store::{
    resolve_store_path, validate_collection_name, validate_rows, MemoryStore, Store, StoreBackend,
    StoreConfig, StoreError,
};

const SCHEMA_VERSION: &str = "1";
const BUSY_TIMEOUT_SECS: u64 = 5;

/// SQLite-backed [`Store`]. The connection is owned by this value and closed on drop.
pub struct SqliteStore {
    conn: Connection,
}

impl SqliteStore {
    /// Opens (and creates if missing) a SQLite store at `path`.
    ///
    /// Parent directories are created on demand. An existing non-database file, unsupported
    /// schema version or malformed store metadata is reported as [`StoreError::Corrupt`].
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                    StoreError::Io(format!(
                        "cannot create store directory `{}`: {error}",
                        parent.display()
                    ))
                })?;
            }
        }
        let conn = Connection::open(path).map_err(|error| {
            map_sqlite_error(
                &format!("cannot open sqlite store `{}`", path.display()),
                error,
            )
        })?;
        let store = Self { conn };
        store.initialize()?;
        Ok(store)
    }

    /// Opens a private in-memory SQLite store (useful for tests and temporary sessions).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()
            .map_err(|error| map_sqlite_error("cannot open in-memory sqlite store", error))?;
        let store = Self { conn };
        store.initialize()?;
        Ok(store)
    }

    fn initialize(&self) -> Result<(), StoreError> {
        self.conn
            .busy_timeout(Duration::from_secs(BUSY_TIMEOUT_SECS))
            .map_err(|error| map_sqlite_error("cannot configure sqlite busy timeout", error))?;
        self.conn
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE IF NOT EXISTS trel_meta (
                     key TEXT PRIMARY KEY,
                     value TEXT NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS trel_collections (
                     name TEXT PRIMARY KEY,
                     format_version INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS trel_rows (
                     collection TEXT NOT NULL REFERENCES trel_collections(name) ON DELETE CASCADE,
                     position INTEGER NOT NULL,
                     id TEXT NOT NULL,
                     data TEXT NOT NULL,
                     PRIMARY KEY (collection, id),
                     UNIQUE (collection, position)
                 );
                 INSERT OR IGNORE INTO trel_meta (key, value) VALUES ('schema_version', '1');",
            )
            .map_err(|error| map_sqlite_error("cannot initialize sqlite store schema", error))?;
        let version: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM trel_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sqlite_error("cannot read sqlite store schema version", error))?;
        match version.as_deref() {
            Some(SCHEMA_VERSION) => Ok(()),
            Some(other) => Err(StoreError::Corrupt(format!(
                "unsupported sqlite store schema version `{other}` (expected `{SCHEMA_VERSION}`)"
            ))),
            None => Err(StoreError::Corrupt(
                "sqlite store is missing its schema version metadata".into(),
            )),
        }
    }
}

fn map_sqlite_error(context: &str, error: SqliteError) -> StoreError {
    let corrupt = matches!(
        &error,
        SqliteError::SqliteFailure(failure, _)
            if matches!(
                failure.code,
                ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt
            )
    );
    if corrupt {
        StoreError::Corrupt(format!("{context}: {error}"))
    } else {
        StoreError::Backend(format!("{context}: {error}"))
    }
}

impl Store for SqliteStore {
    fn load_rows(&mut self, collection: &str) -> Result<Option<Vec<Value>>, StoreError> {
        validate_collection_name(collection)?;
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM trel_collections WHERE name = ?1",
                params![collection],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sqlite_error("cannot read sqlite collection metadata", error))?;
        if exists.is_none() {
            return Ok(None);
        }
        let mut statement = self
            .conn
            .prepare("SELECT id, data FROM trel_rows WHERE collection = ?1 ORDER BY position ASC")
            .map_err(|error| map_sqlite_error("cannot prepare sqlite row query", error))?;
        let mut rows = statement
            .query(params![collection])
            .map_err(|error| map_sqlite_error("cannot query sqlite rows", error))?;
        let mut out = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sqlite_error("cannot read sqlite row", error))?
        {
            let stored_id: String = row
                .get(0)
                .map_err(|error| map_sqlite_error("cannot read sqlite row id", error))?;
            let data: String = row
                .get(1)
                .map_err(|error| map_sqlite_error("cannot read sqlite row data", error))?;
            let value: Value = serde_json::from_str(&data).map_err(|error| {
                StoreError::Corrupt(format!(
                    "invalid JSON for row `{stored_id}` in collection `{collection}`: {error}"
                ))
            })?;
            let row_id = value.get("id").and_then(Value::as_str);
            if row_id != Some(stored_id.as_str()) {
                return Err(StoreError::Corrupt(format!(
                    "row `{stored_id}` in collection `{collection}` does not match its JSON `id`"
                )));
            }
            // Validate the row shape (object/id/length) when reading as well, so a corrupted
            // or hand-edited database is reported as corruption instead of reaching the app.
            validate_rows(std::slice::from_ref(&value)).map_err(|error| {
                StoreError::Corrupt(format!(
                    "invalid row `{stored_id}` in collection `{collection}`: {error}"
                ))
            })?;
            out.push(value);
        }
        Ok(Some(out))
    }

    fn save_rows(&mut self, collection: &str, rows: &[Value]) -> Result<(), StoreError> {
        validate_collection_name(collection)?;
        let ids = validate_rows(rows)?;
        let encoded: Vec<String> = rows
            .iter()
            .map(|row| {
                serde_json::to_string(row).map_err(|error| {
                    StoreError::Backend(format!("cannot serialize store row: {error}"))
                })
            })
            .collect::<Result<_, _>>()?;
        let transaction = self
            .conn
            .transaction()
            .map_err(|error| map_sqlite_error("cannot start sqlite transaction", error))?;
        transaction
            .execute(
                "INSERT INTO trel_collections (name, format_version) VALUES (?1, 1)
                 ON CONFLICT(name) DO UPDATE SET format_version = excluded.format_version",
                params![collection],
            )
            .map_err(|error| map_sqlite_error("cannot write sqlite collection metadata", error))?;
        transaction
            .execute(
                "DELETE FROM trel_rows WHERE collection = ?1",
                params![collection],
            )
            .map_err(|error| map_sqlite_error("cannot clear sqlite collection rows", error))?;
        {
            let mut insert = transaction
                .prepare(
                    "INSERT INTO trel_rows (collection, position, id, data)
                     VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(|error| map_sqlite_error("cannot prepare sqlite row insert", error))?;
            for (position, (id, data)) in ids.iter().zip(encoded.iter()).enumerate() {
                insert
                    .execute(params![collection, position as i64, id, data])
                    .map_err(|error| map_sqlite_error("cannot insert sqlite row", error))?;
            }
        }
        transaction
            .commit()
            .map_err(|error| map_sqlite_error("cannot commit sqlite transaction", error))?;
        Ok(())
    }
}

/// Opens the store described by `config` relative to `project_dir`.
///
/// `StoreBackend::Memory` returns a fresh [`MemoryStore`] (and rejects a configured path).
/// `StoreBackend::Sqlite` resolves `config.path` with [`resolve_store_path`] (including the
/// `TREL_STORE_PATH` override) and opens a [`SqliteStore`].
pub fn open_store(config: &StoreConfig, project_dir: &Path) -> Result<Box<dyn Store>, StoreError> {
    match config.backend {
        StoreBackend::Memory => {
            if config.path.is_some() {
                return Err(StoreError::InvalidConfig(
                    "the memory store does not accept a `store_path`".into(),
                ));
            }
            Ok(Box::new(MemoryStore::new()))
        }
        StoreBackend::Sqlite => {
            let path = resolve_store_path(project_dir, config.path.as_deref())?;
            Ok(Box::new(SqliteStore::open(path)?))
        }
    }
}
