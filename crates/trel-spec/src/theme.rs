//! Theme path validation and loading for `app.theme`.
//!
//! `app.theme` is a project-relative path to a `.toml` theme file. Paths must stay
//! inside the project directory: absolute paths, drive/scheme prefixes, backslashes
//! and `.`/`..` components are rejected, and resolved symlinks must not escape the
//! project root.

use std::path::{Path, PathBuf};

/// Checks that `theme` is a safe project-relative `.toml` path or a built-in theme name.
pub fn validate_theme_path(theme: &str) -> Result<(), String> {
    if theme.is_empty() {
        return Err("theme path must not be empty".to_string());
    }
    if trel_theme::Theme::builtin(theme).is_some() {
        return Ok(());
    }
    if theme.chars().any(|ch| ch.is_control()) {
        return Err("theme path must not contain control characters".to_string());
    }
    if theme.starts_with('/') || theme.starts_with('\\') {
        return Err("theme path must be relative to the project directory".to_string());
    }
    if theme.contains('\\') {
        return Err("use `/` separators in theme paths".to_string());
    }
    if theme.contains(':') {
        return Err("theme path must not contain a drive or scheme prefix".to_string());
    }
    for segment in theme.split('/') {
        match segment {
            "" => return Err("theme path must not contain empty components".to_string()),
            "." | ".." => {
                return Err("theme path must not contain `.` or `..` components".to_string())
            }
            _ => {}
        }
    }
    let file = theme.rsplit('/').next().unwrap_or(theme);
    let lower = file.to_ascii_lowercase();
    if !lower.ends_with(".toml") || lower == ".toml" {
        return Err("theme path must point to a `.toml` file".to_string());
    }
    Ok(())
}

/// Resolves a validated theme path against the project root and verifies that the
/// canonical target stays inside the canonical project directory.
pub fn resolve_theme_path(project_dir: &Path, theme: &str) -> Result<PathBuf, String> {
    validate_theme_path(theme)?;
    let root = std::fs::canonicalize(project_dir).map_err(|error| {
        format!(
            "cannot resolve project directory `{}`: {error}",
            project_dir.display()
        )
    })?;
    let joined = root.join(theme);
    let resolved = std::fs::canonicalize(&joined)
        .map_err(|error| format!("cannot read theme file `{theme}`: {error}"))?;
    if !resolved.starts_with(&root) {
        return Err(format!(
            "theme path `{theme}` resolves outside the project directory"
        ));
    }
    if !resolved.is_file() {
        return Err(format!("theme path `{theme}` is not a regular file"));
    }
    Ok(resolved)
}

/// Loads and validates the theme referenced by `app.theme` (built-in name or file).
pub fn load_theme_file(project_dir: &Path, theme: &str) -> Result<trel_theme::Theme, String> {
    if let Some(builtin) = trel_theme::Theme::builtin(theme) {
        return Ok(builtin);
    }
    let path = resolve_theme_path(project_dir, theme)?;
    trel_theme::Theme::from_file(&path)
        .map_err(|error| format!("invalid theme file `{theme}`: {error}"))
}
