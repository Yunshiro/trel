//! Safe project-relative SQLite store paths, mirroring the `app.theme` path rules.
//!
//! `app.store_path` must stay inside the project directory: absolute paths, drive/scheme
//! prefixes, backslashes, control characters, `.`/`..` components, empty components and
//! non-SQLite extensions are rejected, and existing symlinks must not escape the project root.
//! The `TREL_STORE_PATH` environment variable overrides `app.store_path` (and the default
//! `.trel/store.sqlite3`); because it is supplied by the host environment it may be absolute
//! or relative (resolved against the project directory).

use crate::StoreError;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// Default SQLite store location relative to the project directory.
pub const DEFAULT_STORE_PATH: &str = ".trel/store.sqlite3";
/// Environment variable that overrides the configured/default SQLite store path.
pub const STORE_PATH_ENV: &str = "TREL_STORE_PATH";

/// Checks that `path` is a safe project-relative SQLite file path.
pub fn validate_store_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("store path must not be empty".to_string());
    }
    if path.chars().any(|ch| ch.is_control()) {
        return Err("store path must not contain control characters".to_string());
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err("store path must be relative to the project directory".to_string());
    }
    if path.contains('\\') {
        return Err("use `/` separators in store paths".to_string());
    }
    if path.contains(':') {
        return Err("store path must not contain a drive or scheme prefix".to_string());
    }
    for segment in path.split('/') {
        match segment {
            "" => return Err("store path must not contain empty components".to_string()),
            "." | ".." => {
                return Err("store path must not contain `.` or `..` components".to_string())
            }
            _ => {}
        }
    }
    let file = path.rsplit('/').next().unwrap_or(path);
    let lower = file.to_ascii_lowercase();
    let has_suffix = [".sqlite3", ".sqlite", ".db"]
        .iter()
        .any(|suffix| lower.ends_with(suffix) && lower.len() > suffix.len());
    if !has_suffix {
        return Err("store path must point to a `.sqlite3`, `.sqlite` or `.db` file".to_string());
    }
    Ok(())
}

/// Resolves `configured` (or [`DEFAULT_STORE_PATH`]) against `project_dir`, honouring the
/// `TREL_STORE_PATH` environment override.
pub fn resolve_store_path(
    project_dir: &Path,
    configured: Option<&str>,
) -> Result<PathBuf, StoreError> {
    let override_value = std::env::var_os(STORE_PATH_ENV);
    resolve_store_path_with_override(project_dir, configured, override_value.as_deref())
}

/// Deterministic variant of [`resolve_store_path`] with an explicit override value, used by
/// tests and hosts that manage the environment themselves.
///
/// An override is host-controlled: it may be absolute or relative, but must be non-empty.
/// Without an override, `configured` (defaulting to [`DEFAULT_STORE_PATH`]) is validated and
/// its existing ancestors/target are resolved to ensure symlinks cannot escape the project.
pub fn resolve_store_path_with_override(
    project_dir: &Path,
    configured: Option<&str>,
    override_value: Option<&OsStr>,
) -> Result<PathBuf, StoreError> {
    if let Some(raw) = override_value {
        let text = raw.to_string_lossy();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(StoreError::InvalidPath(format!(
                "{STORE_PATH_ENV} must not be empty"
            )));
        }
        if trimmed.chars().any(|ch| ch.is_control()) {
            return Err(StoreError::InvalidPath(format!(
                "{STORE_PATH_ENV} must not contain control characters"
            )));
        }
        let path = PathBuf::from(trimmed);
        return Ok(if path.is_absolute() {
            path
        } else {
            project_dir.join(path)
        });
    }

    let configured = configured.unwrap_or(DEFAULT_STORE_PATH);
    validate_store_path(configured).map_err(StoreError::InvalidPath)?;
    let root = fs::canonicalize(project_dir).map_err(|error| {
        StoreError::Io(format!(
            "cannot resolve project directory `{}`: {error}",
            project_dir.display()
        ))
    })?;
    let segments: Vec<&str> = configured.split('/').collect();
    let mut current = root.clone();
    for (index, segment) in segments.iter().enumerate() {
        let next = current.join(segment);
        let is_last = index + 1 == segments.len();
        match fs::canonicalize(&next) {
            Ok(resolved) => {
                if !resolved.starts_with(&root) {
                    return Err(StoreError::InvalidPath(format!(
                        "store path `{configured}` resolves outside the project directory"
                    )));
                }
                if is_last {
                    if !resolved.is_file() {
                        return Err(StoreError::InvalidPath(format!(
                            "store path `{configured}` is not a regular file"
                        )));
                    }
                    return Ok(resolved);
                }
                if !resolved.is_dir() {
                    return Err(StoreError::InvalidPath(format!(
                        "store path component `{segment}` is not a directory"
                    )));
                }
                current = resolved;
            }
            Err(_) => {
                // A dangling or escaping symlink cannot be canonicalized; reject it instead
                // of creating/opening a file through it.
                if fs::symlink_metadata(&next).is_ok() {
                    return Err(StoreError::InvalidPath(format!(
                        "store path `{configured}` contains a broken or escaping symlink"
                    )));
                }
                if is_last {
                    return Ok(next);
                }
                current = next;
            }
        }
    }
    unreachable!("validate_store_path guarantees at least one segment")
}
