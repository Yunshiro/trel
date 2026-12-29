//! File dialog and external file-drop host hooks.
//!
//! GPUI 0.3 provides native path prompts (`App::prompt_for_paths` /
//! `prompt_for_new_path`) and translates OS file drops into an active drag with
//! `gpui::ExternalPaths`. These helpers wrap the platform prompt in a simple
//! callback and describe the external drop boundary; no file I/O is performed
//! by the renderer.

use std::path::PathBuf;

use gpui::{App, PathPromptOptions, SharedString, Task};

/// Configuration for the host file dialog helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDialogOptions {
    pub files: bool,
    pub directories: bool,
    pub multiple: bool,
    pub prompt: Option<String>,
}

impl Default for FileDialogOptions {
    fn default() -> Self {
        Self {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        }
    }
}

impl FileDialogOptions {
    /// Open-file variant with single or multiple selection.
    pub fn open_files(multiple: bool) -> Self {
        Self {
            files: true,
            directories: false,
            multiple,
            prompt: None,
        }
    }

    /// Folder picker variant.
    pub fn pick_directory() -> Self {
        Self {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        }
    }

    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    /// Converts to GPUI's native prompt options.
    pub fn to_gpui(&self) -> PathPromptOptions {
        PathPromptOptions {
            files: self.files,
            directories: self.directories,
            multiple: self.multiple,
            prompt: self.prompt.clone().map(SharedString::from),
        }
    }
}

/// Result of a file-dialog prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDialogResult {
    Selected(Vec<PathBuf>),
    Cancelled,
    Failed(String),
}

/// Prompts the platform file dialog and forwards the outcome to `callback`.
///
/// The callback runs on GPUI's foreground executor once the dialog closes.
/// The task is detached and cancels cleanly if the app shuts down.
pub fn pick_files(
    cx: &App,
    options: FileDialogOptions,
    callback: impl FnOnce(FileDialogResult) + 'static,
) -> Task<()> {
    pick_files_with_app(cx, options, move |_, result| callback(result))
}

/// Like [`pick_files`], but the callback also receives the application
/// context so views can update local state (for example Upload dropzones)
/// without extra channels. The callback runs once per prompt.
pub fn pick_files_with_app(
    cx: &App,
    options: FileDialogOptions,
    callback: impl FnOnce(&mut App, FileDialogResult) + 'static,
) -> Task<()> {
    let request = cx.prompt_for_paths(options.to_gpui());
    cx.spawn(async move |cx| {
        let result = match request.await {
            Ok(Ok(Some(paths))) if !paths.is_empty() => FileDialogResult::Selected(paths),
            Ok(Ok(_)) => FileDialogResult::Cancelled,
            Ok(Err(error)) => FileDialogResult::Failed(error.to_string()),
            Err(_) => FileDialogResult::Cancelled,
        };
        cx.update(|cx| callback(cx, result));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_dialog_options_map_to_gpui_prompt() {
        let options = FileDialogOptions::open_files(true).prompt("Open files");
        assert!(options.files);
        assert!(!options.directories);
        assert!(options.multiple);
        let mapped = options.to_gpui();
        assert!(mapped.files && !mapped.directories && mapped.multiple);
        assert_eq!(
            mapped.prompt.as_ref().map(|p| p.to_string()).as_deref(),
            Some("Open files")
        );
        let directory = FileDialogOptions::pick_directory().to_gpui();
        assert!(!directory.files && directory.directories && !directory.multiple);
        let default = FileDialogOptions::default();
        assert!(default.files && !default.directories && !default.multiple);
    }
}
