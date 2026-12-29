//! XDG base-directory and portable resource/font discovery helpers.
//!
//! These helpers implement the [XDG Base Directory Specification] subset that
//! a Linux desktop host needs to locate bundled application resources and
//! fonts, without requiring a toolkit or reading the user's home directory
//! unconditionally:
//!
//! - [`xdg_data_home`]: `$XDG_DATA_HOME` when it is an absolute path, else
//!   `$HOME/.local/share` (relative values are ignored per the spec; `None`
//!   when neither is available).
//! - [`xdg_config_home`]: `$XDG_CONFIG_HOME` or `$HOME/.config`.
//! - [`xdg_data_dirs`] / [`xdg_config_dirs`]: colon-separated absolute paths
//!   from `$XDG_DATA_DIRS` (default `/usr/local/share:/usr/share`) and
//!   `$XDG_CONFIG_DIRS` (default `/etc/xdg`); empty and relative entries are
//!   ignored.
//! - [`resources_dir_from_exe`]: portable/AppImage-style `<exe dir>/resources`
//!   when it exists, else the installed `<prefix>/share/trel/resources`
//!   layout for an executable in `<prefix>/bin` (the macOS
//!   `resources_dir_from_exe` analog for Linux packages).
//! - [`resource_dirs`] / [`font_dirs`]: ordered, de-duplicated lists of
//!   *existing* directories combining the executable-relative resources with
//!   `$XDG_DATA_HOME/trel[/fonts|/resources]`, `$XDG_DATA_HOME/fonts`, and
//!   the equivalent paths under each `$XDG_DATA_DIRS` entry. Hosts can pass
//!   an entry to a font loader such as `RenderOptions::font_dir`.
//!
//! The helpers are pure filesystem/env queries and compile on every target
//! (XDG conventions are platform-independent path logic; no platform API is
//! gated here). No `TREL_*` environment overrides are defined.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

fn is_absolute_path(path: &Path) -> bool {
    path.is_absolute() || path.has_root()
}

fn non_empty_abs(value: Option<OsString>) -> Option<PathBuf> {
    let value = value?;
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    is_absolute_path(&path).then_some(path)
}

#[cfg(unix)]
fn split_colon(value: &OsStr) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    value
        .as_bytes()
        .split(|byte| *byte == b':')
        .filter(|part| !part.is_empty())
        .map(|part| PathBuf::from(OsStr::from_bytes(part)))
        .collect()
}

#[cfg(not(unix))]
fn split_colon(value: &OsStr) -> Vec<PathBuf> {
    value
        .to_string_lossy()
        .split(':')
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn xdg_data_home_from(lookup: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = non_empty_abs(lookup("XDG_DATA_HOME")) {
        return Some(path);
    }
    let home = non_empty_abs(lookup("HOME"))?;
    Some(home.join(".local").join("share"))
}

fn xdg_config_home_from(lookup: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = non_empty_abs(lookup("XDG_CONFIG_HOME")) {
        return Some(path);
    }
    let home = non_empty_abs(lookup("HOME"))?;
    Some(home.join(".config"))
}

fn xdg_dirs_from(
    lookup: &dyn Fn(&str) -> Option<OsString>,
    variable: &str,
    defaults: &[&str],
) -> Vec<PathBuf> {
    let value = match lookup(variable) {
        Some(value) if !value.is_empty() => value,
        _ => return defaults.iter().map(PathBuf::from).collect(),
    };
    split_colon(&value)
        .into_iter()
        .filter(|path| is_absolute_path(path))
        .collect()
}

/// Returns `$XDG_DATA_HOME` when absolute, else `$HOME/.local/share`.
pub fn xdg_data_home() -> Option<PathBuf> {
    xdg_data_home_from(&|key| std::env::var_os(key))
}

/// Returns `$XDG_CONFIG_HOME` when absolute, else `$HOME/.config`.
pub fn xdg_config_home() -> Option<PathBuf> {
    xdg_config_home_from(&|key| std::env::var_os(key))
}

/// Returns the absolute entries of `$XDG_DATA_DIRS`
/// (default `/usr/local/share:/usr/share`).
pub fn xdg_data_dirs() -> Vec<PathBuf> {
    xdg_dirs_from(
        &|key| std::env::var_os(key),
        "XDG_DATA_DIRS",
        &["/usr/local/share", "/usr/share"],
    )
}

/// Returns the absolute entries of `$XDG_CONFIG_DIRS` (default `/etc/xdg`).
pub fn xdg_config_dirs() -> Vec<PathBuf> {
    xdg_dirs_from(
        &|key| std::env::var_os(key),
        "XDG_CONFIG_DIRS",
        &["/etc/xdg"],
    )
}

/// Derives a resources directory from an executable path.
///
/// Checks `<exe dir>/resources` first (portable tarball / AppImage layout),
/// then `<prefix>/share/trel/resources` when the executable lives in
/// `<prefix>/bin`. Returns `None` when neither directory exists.
pub fn resources_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    let beside = exe_dir.join("resources");
    if beside.is_dir() {
        return Some(beside);
    }
    if exe_dir
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("bin"))
    {
        let prefix = exe_dir.parent()?;
        let installed = prefix.join("share").join("trel").join("resources");
        if installed.is_dir() {
            return Some(installed);
        }
    }
    None
}

fn push_unique(dirs: &mut Vec<PathBuf>, path: PathBuf) {
    if !dirs.contains(&path) {
        dirs.push(path);
    }
}

/// Returns existing resource directories in search order.
///
/// Order: executable-relative resources ([`resources_dir_from_exe`]),
/// `$XDG_DATA_HOME/trel/resources`, then each
/// `$XDG_DATA_DIRS/<entry>/trel/resources`. Directories that do not exist
/// are omitted and duplicates are removed.
pub fn resource_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(resources) = resources_dir_from_exe(&exe) {
            push_unique(&mut dirs, resources);
        }
    }
    if let Some(data_home) = xdg_data_home() {
        push_unique(&mut dirs, data_home.join("trel").join("resources"));
    }
    for data_dir in xdg_data_dirs() {
        push_unique(&mut dirs, data_dir.join("trel").join("resources"));
    }
    dirs.retain(|dir| dir.is_dir());
    dirs
}

/// Returns existing font directories in search order.
///
/// Order: `<exe resources>/fonts`, `$XDG_DATA_HOME/trel/fonts`,
/// `$XDG_DATA_HOME/fonts`, then for each `$XDG_DATA_DIRS` entry
/// `<entry>/trel/fonts` and `<entry>/fonts`. Directories that do not exist
/// are omitted and duplicates are removed.
pub fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(resources) = resources_dir_from_exe(&exe) {
            push_unique(&mut dirs, resources.join("fonts"));
        }
    }
    if let Some(data_home) = xdg_data_home() {
        push_unique(&mut dirs, data_home.join("trel").join("fonts"));
        push_unique(&mut dirs, data_home.join("fonts"));
    }
    for data_dir in xdg_data_dirs() {
        push_unique(&mut dirs, data_dir.join("trel").join("fonts"));
        push_unique(&mut dirs, data_dir.join("fonts"));
    }
    dirs.retain(|dir| dir.is_dir());
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup_from<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn data_home_prefers_absolute_xdg_override() {
        let lookup = lookup_from(&[("HOME", "/home/alice"), ("XDG_DATA_HOME", "/custom/data")]);
        assert_eq!(
            xdg_data_home_from(&lookup),
            Some(PathBuf::from("/custom/data"))
        );

        let lookup = lookup_from(&[("HOME", "/home/alice")]);
        assert_eq!(
            xdg_data_home_from(&lookup),
            Some(PathBuf::from("/home/alice").join(".local").join("share"))
        );

        // Relative XDG values are ignored per the spec.
        let lookup = lookup_from(&[("HOME", "/home/alice"), ("XDG_DATA_HOME", "relative/data")]);
        assert_eq!(
            xdg_data_home_from(&lookup),
            Some(PathBuf::from("/home/alice").join(".local").join("share"))
        );

        // No HOME and no absolute override yields None.
        let lookup = lookup_from(&[("XDG_DATA_HOME", "relative")]);
        assert_eq!(xdg_data_home_from(&lookup), None);
    }

    #[test]
    fn config_home_prefers_absolute_xdg_override() {
        let lookup = lookup_from(&[
            ("HOME", "/home/alice"),
            ("XDG_CONFIG_HOME", "/custom/config"),
        ]);
        assert_eq!(
            xdg_config_home_from(&lookup),
            Some(PathBuf::from("/custom/config"))
        );

        let lookup = lookup_from(&[("HOME", "/home/alice")]);
        assert_eq!(
            xdg_config_home_from(&lookup),
            Some(PathBuf::from("/home/alice").join(".config"))
        );

        let lookup = lookup_from(&[("XDG_CONFIG_HOME", "relative")]);
        assert_eq!(xdg_config_home_from(&lookup), None);
    }

    #[test]
    fn data_and_config_dirs_parse_colon_lists_and_defaults() {
        let lookup = lookup_from(&[("XDG_DATA_DIRS", "/opt/share:/usr/local/share/:")]);
        assert_eq!(
            xdg_dirs_from(
                &lookup,
                "XDG_DATA_DIRS",
                &["/usr/local/share", "/usr/share"]
            ),
            vec![
                PathBuf::from("/opt/share"),
                PathBuf::from("/usr/local/share")
            ]
        );

        let lookup = lookup_from(&[("XDG_DATA_DIRS", "relative/path:/opt/share")]);
        assert_eq!(
            xdg_dirs_from(
                &lookup,
                "XDG_DATA_DIRS",
                &["/usr/local/share", "/usr/share"]
            ),
            vec![PathBuf::from("/opt/share")]
        );

        let lookup = lookup_from(&[]);
        assert_eq!(
            xdg_dirs_from(
                &lookup,
                "XDG_DATA_DIRS",
                &["/usr/local/share", "/usr/share"]
            ),
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share")
            ]
        );

        let lookup = lookup_from(&[("XDG_DATA_DIRS", "")]);
        assert_eq!(
            xdg_dirs_from(
                &lookup,
                "XDG_DATA_DIRS",
                &["/usr/local/share", "/usr/share"]
            ),
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share")
            ]
        );

        let lookup = lookup_from(&[]);
        assert_eq!(
            xdg_dirs_from(&lookup, "XDG_CONFIG_DIRS", &["/etc/xdg"]),
            vec![PathBuf::from("/etc/xdg")]
        );

        let lookup = lookup_from(&[("XDG_CONFIG_DIRS", "/app/conf:/etc/xdg")]);
        assert_eq!(
            xdg_dirs_from(&lookup, "XDG_CONFIG_DIRS", &["/etc/xdg"]),
            vec![PathBuf::from("/app/conf"), PathBuf::from("/etc/xdg")]
        );
    }

    #[test]
    fn derives_resources_dir_from_exe_layouts() {
        let root = std::env::temp_dir().join(format!(
            "trel-linux-paths-{}-{:x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        let portable_dir = root.join("portable");
        let portable_resources = portable_dir.join("resources");
        std::fs::create_dir_all(&portable_resources).expect("create portable resources");
        let exe = portable_dir.join("trel");
        assert_eq!(resources_dir_from_exe(&exe), Some(portable_resources));

        let installed_root = root.join("installed");
        let bin = installed_root.join("bin");
        let installed_resources = installed_root.join("share").join("trel").join("resources");
        std::fs::create_dir_all(&bin).expect("create bin");
        std::fs::create_dir_all(&installed_resources).expect("create installed resources");
        assert_eq!(
            resources_dir_from_exe(&bin.join("trel")),
            Some(installed_resources)
        );

        assert_eq!(
            resources_dir_from_exe(&root.join("missing").join("trel")),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn public_helpers_never_panic_and_only_return_existing_dirs() {
        let _ = xdg_data_home();
        let _ = xdg_config_home();
        let _ = xdg_data_dirs();
        let _ = xdg_config_dirs();
        for dir in resource_dirs().into_iter().chain(font_dirs()) {
            assert!(dir.is_dir(), "returned path is not a directory: {dir:?}");
        }
    }
}
