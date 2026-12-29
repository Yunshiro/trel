//! Application bundle path helpers for macOS desktop hosts.
//!
//! A macOS `.app` bundle stores resources under
//! `MyApp.app/Contents/Resources` while the executable lives in
//! `MyApp.app/Contents/MacOS/<exe>`. These helpers derive those paths from
//! `std::env::current_exe()` so hosts can register bundled fonts (for example
//! with `RenderOptions::font_dir`) without hardcoding bundle layout.

use std::path::{Path, PathBuf};

/// Derives `Contents/Resources` from an executable path when the executable
/// lives in a `.app/Contents/MacOS` layout and the directory exists.
pub fn resources_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    let contents_dir = macos_dir.parent()?;
    let resources = contents_dir.join("Resources");
    resources.is_dir().then_some(resources)
}

/// Returns `Contents/Resources` for the running app bundle, if detectable.
pub fn bundle_resources_dir() -> Option<PathBuf> {
    resources_dir_from_exe(&std::env::current_exe().ok()?)
}

/// Returns `Contents/Resources/Fonts` for the running app bundle, if that
/// directory exists. Hosts can pass it to `RenderOptions::font_dir`.
pub fn bundle_fonts_dir() -> Option<PathBuf> {
    let fonts = bundle_resources_dir()?.join("Fonts");
    fonts.is_dir().then_some(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_bundle_resources_and_fonts_dirs() {
        let root = std::env::temp_dir().join(format!(
            "trel-macos-bundle-{}-{:x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let exe = root.join("Contents/MacOS/Demo");
        let resources = root.join("Contents/Resources");
        let fonts = resources.join("Fonts");
        assert_eq!(resources_dir_from_exe(&exe), None);
        std::fs::create_dir_all(&fonts).expect("create fake bundle");
        assert_eq!(resources_dir_from_exe(&exe), Some(resources));
        assert_eq!(
            resources_dir_from_exe(&exe).map(|dir| dir.join("Fonts")),
            Some(fonts)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn helpers_never_panic_outside_a_bundle() {
        let _ = bundle_resources_dir();
        let _ = bundle_fonts_dir();
    }
}
