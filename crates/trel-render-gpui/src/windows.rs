//! Multi-window helpers wrapping GPUI 0.3 window creation and management.
//!
//! GPUI 0.3 exposes window bounds, minimum size, resizable/movable/focus/show
//! flags, title and programmatic close/activate. It does **not** expose
//! always-on-top, skip-taskbar or hide-on-blur options in `WindowOptions`.
//! Those flags are applied on Windows after the window is created using the
//! real Win32 `HWND` obtained through `raw-window-handle`, with
//! `trel-platform-windows` helpers (`SetWindowPos`, `SetWindowLongPtrW`,
//! `ShowWindow`) and GPUI activation observers. On other platforms the flags
//! are recorded in [`WindowConfig`]/[`WindowFlags`] and the platform operations
//! return `Unsupported`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use gpui::{App, AppContext, Bounds, Size, Task, WindowBounds, WindowHandle, WindowOptions};
use serde::{Deserialize, Serialize};
use trel_core::SemanticTree;
use trel_platform_windows::{ErrorKind, PlatformError, WindowStyleState};

use crate::view::{RenderOptions, TrelView};

/// Options for a Trel-managed window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub title: Option<String>,
    pub width: f32,
    pub height: f32,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    pub resizable: bool,
    pub movable: bool,
    pub focus: bool,
    pub show: bool,
    /// Applied on Windows with `SetWindowPos(HWND_TOPMOST/HWND_NOTOPMOST)`;
    /// recorded on other targets where the operation returns `Unsupported`.
    pub always_on_top: bool,
    /// Applied on Windows with `SetWindowLongPtrW(GWL_EXSTYLE)` toggling
    /// `WS_EX_TOOLWINDOW` / `WS_EX_APPWINDOW`; recorded on other targets.
    pub skip_taskbar: bool,
    /// Hide the window when GPUI reports window deactivation on Windows;
    /// hosts re-show it explicitly with [`TrelView::set_window_visible`] or
    /// [`WindowManager::set_window_visible`].
    pub hide_on_blur: bool,
    /// Optional top-left position in logical pixels; `None` centers the window.
    pub position: Option<(f32, f32)>,
}

/// Window behavior flags applied through the platform layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowFlags {
    pub always_on_top: bool,
    pub skip_taskbar: bool,
    pub hide_on_blur: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: None,
            width: 960.0,
            height: 640.0,
            min_width: None,
            min_height: None,
            resizable: true,
            movable: true,
            focus: true,
            show: true,
            always_on_top: false,
            skip_taskbar: false,
            hide_on_blur: false,
            position: None,
        }
    }
}

impl WindowConfig {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Sets the minimum window size, clamped to a sane positive range.
    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.min_width = Some(clamp_dimension(width, 120.0));
        self.min_height = Some(clamp_dimension(height, 120.0));
        self
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub fn movable(mut self, movable: bool) -> Self {
        self.movable = movable;
        self
    }

    pub fn focus(mut self, focus: bool) -> Self {
        self.focus = focus;
        self
    }

    pub fn show(mut self, show: bool) -> Self {
        self.show = show;
        self
    }

    /// Requests always-on-top (`HWND_TOPMOST` on Windows via `SetWindowPos`).
    pub fn always_on_top(mut self, always_on_top: bool) -> Self {
        self.always_on_top = always_on_top;
        self
    }

    /// Requests hiding from the taskbar (`WS_EX_TOOLWINDOW` on Windows).
    pub fn skip_taskbar(mut self, skip_taskbar: bool) -> Self {
        self.skip_taskbar = skip_taskbar;
        self
    }

    /// Requests hiding the window when it loses activation (Windows).
    pub fn hide_on_blur(mut self, hide_on_blur: bool) -> Self {
        self.hide_on_blur = hide_on_blur;
        self
    }

    /// Returns the platform behavior flags recorded by this config.
    pub fn flags(&self) -> WindowFlags {
        WindowFlags {
            always_on_top: self.always_on_top,
            skip_taskbar: self.skip_taskbar,
            hide_on_blur: self.hide_on_blur,
        }
    }

    /// Sets an explicit top-left window position in logical pixels.
    pub fn position(mut self, x: f32, y: f32) -> Self {
        if x.is_finite() && y.is_finite() {
            self.position = Some((x, y));
        }
        self
    }

    /// Converts to GPUI window options (minimum size, bounds and behavior flags).
    pub fn to_gpui(&self, cx: &App) -> WindowOptions {
        let width = clamp_dimension(self.width, 960.0);
        let height = clamp_dimension(self.height, 640.0);
        let bounds = match self.position {
            Some((x, y)) if x.is_finite() && y.is_finite() => Bounds::new(
                gpui::point(gpui::px(x), gpui::px(y)),
                Size::new(gpui::px(width), gpui::px(height)),
            ),
            _ => Bounds::centered(None, Size::new(gpui::px(width), gpui::px(height)), cx),
        };
        let min_size = match (self.min_width, self.min_height) {
            (Some(min_w), Some(min_h)) => Some(Size::new(
                gpui::px(clamp_dimension(min_w, 120.0)),
                gpui::px(clamp_dimension(min_h, 120.0)),
            )),
            (Some(min_w), None) => Some(Size::new(
                gpui::px(clamp_dimension(min_w, 120.0)),
                gpui::px(120.0),
            )),
            (None, Some(min_h)) => Some(Size::new(
                gpui::px(120.0),
                gpui::px(clamp_dimension(min_h, 120.0)),
            )),
            (None, None) => None,
        };
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: min_size,
            is_resizable: self.resizable,
            is_movable: self.movable,
            focus: self.focus,
            show: self.show,
            ..Default::default()
        }
    }
}

fn clamp_dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(120.0, 8192.0)
    } else {
        fallback
    }
}

/// Opens a window with [`WindowConfig`] options.
pub fn open_window_with_config(
    cx: &mut App,
    tree: SemanticTree,
    options: RenderOptions,
    config: &WindowConfig,
) -> Task<gpui::Result<WindowHandle<TrelView>>> {
    let mut gpui_options = config.to_gpui(cx);
    if let Some(title) = &config.title {
        gpui_options.titlebar = Some(gpui::TitlebarOptions {
            title: Some(title.clone().into()),
            ..Default::default()
        });
    }
    let title = config
        .title
        .clone()
        .or_else(|| options.title.clone())
        .unwrap_or_else(|| default_title(&tree));
    let resolved = options.resolved_theme();
    let on_action = options.on_action.clone();
    let on_text_change = options.on_text_change.clone();
    let allow_local_images = options.allow_local_images;
    let font_registration = match options.register_fonts(cx) {
        Ok(report) => report,
        Err(error) => {
            let result: gpui::Result<WindowHandle<TrelView>> = Err(error.into());
            return Task::ready(result);
        }
    };
    let window_flags = config.flags();
    cx.open_window(gpui_options, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|cx| {
            let mut view =
                TrelView::from_options(tree, &options, resolved, on_action, on_text_change);
            view.set_allow_local_images(allow_local_images);
            view.font_registration = font_registration;
            view.configure_window(window, cx, window_flags);
            view
        })
    })
}

fn default_title(tree: &SemanticTree) -> String {
    let label = tree.root.label.trim();
    if label.is_empty() {
        "Trel".to_string()
    } else {
        label.to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedWindow {
    pub label: String,
    pub handle: WindowHandle<TrelView>,
}

/// Serializable state of one managed window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowState {
    pub label: String,
    pub title: Option<String>,
    pub config: WindowConfig,
    /// Last observed top-left window position in logical pixels.
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
}

impl SavedWindowState {
    /// Rebuilds a [`WindowConfig`] from persisted geometry, preserving the
    /// original behavior flags and title.
    pub fn to_window_config(&self) -> WindowConfig {
        let mut config = self.config.clone();
        if let Some(title) = self.title.clone().filter(|title| !title.is_empty()) {
            config.title = Some(title);
        }
        config.width = clamp_dimension(self.width, 960.0);
        config.height = clamp_dimension(self.height, 640.0);
        if let (Some(x), Some(y)) = (self.x, self.y) {
            if x.is_finite() && y.is_finite() {
                config.position = Some((x, y));
            }
        }
        config
    }
}

/// Versioned JSON document persisted by [`WindowManager::save_state`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowManagerState {
    pub version: u32,
    pub windows: Vec<SavedWindowState>,
}

impl Default for WindowManagerState {
    fn default() -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            windows: Vec::new(),
        }
    }
}

impl WindowManagerState {
    pub const CURRENT_VERSION: u32 = 1;
    /// Maximum number of persisted windows accepted on load.
    pub const MAX_WINDOWS: usize = 64;
    /// Maximum JSON document size accepted on load (bytes).
    pub const MAX_BYTES: u64 = 256 * 1024;

    /// Normalizes/clamps values to safe finite ranges and deduplicates labels
    /// (first occurrence wins). Returns `Err` for unsupported versions or an
    /// excessive window count.
    pub fn normalize(self) -> Result<Self, String> {
        if self.version != Self::CURRENT_VERSION {
            return Err(format!(
                "unsupported window state version {} (expected {})",
                self.version,
                Self::CURRENT_VERSION
            ));
        }
        if self.windows.len() > Self::MAX_WINDOWS {
            return Err(format!(
                "window state has too many entries ({} > {})",
                self.windows.len(),
                Self::MAX_WINDOWS
            ));
        }
        let mut seen = std::collections::HashSet::new();
        let mut windows = Vec::with_capacity(self.windows.len());
        for mut entry in self.windows {
            let label = entry.label.trim();
            if label.is_empty() || label.len() > 128 || !seen.insert(label.to_string()) {
                continue;
            }
            entry.label = label.to_string();
            entry.title = entry
                .title
                .map(|title| title.chars().take(512).collect::<String>());
            entry.width = clamp_dimension(entry.width, 960.0);
            entry.height = clamp_dimension(entry.height, 640.0);
            if entry.x.is_some_and(|x| !x.is_finite()) {
                entry.x = None;
            }
            if entry.y.is_some_and(|y| !y.is_finite()) {
                entry.y = None;
            }
            if entry.config.width.is_finite() {
                entry.config.width = clamp_dimension(entry.config.width, 960.0);
            } else {
                entry.config.width = 960.0;
            }
            if entry.config.height.is_finite() {
                entry.config.height = clamp_dimension(entry.config.height, 640.0);
            } else {
                entry.config.height = 640.0;
            }
            if let Some((x, y)) = entry.config.position {
                if !x.is_finite() || !y.is_finite() {
                    entry.config.position = None;
                }
            }
            windows.push(entry);
        }
        Ok(Self {
            version: Self::CURRENT_VERSION,
            windows,
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(raw: &str) -> Result<Self, String> {
        if raw.len() as u64 > Self::MAX_BYTES {
            return Err("window state file is too large".to_string());
        }
        let parsed: Self =
            serde_json::from_str(raw).map_err(|error| format!("invalid window state: {error}"))?;
        parsed.normalize()
    }

    /// Saves the state as JSON to `path` using an atomic same-directory
    /// rewrite. Paths containing `..`, directories, symlinks or missing file
    /// names are rejected.
    pub fn save_to_path(&self, path: impl AsRef<Path>) -> io::Result<()> {
        let path = path.as_ref();
        validate_state_path(path)?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid state path"))?;
        let json = self.to_json();
        if json.len() as u64 > Self::MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "window state exceeds size limit",
            ));
        }
        let mut temp = None;
        for attempt in 0..16u32 {
            let candidate =
                parent.join(format!(".{file_name}.{}.{attempt}.tmp", std::process::id()));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(file) => {
                    temp = Some((candidate, file));
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        let (temp_path, mut file) = temp.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not allocate temporary state file",
            )
        })?;
        if let Err(error) = file
            .write_all(json.as_bytes())
            .and_then(|_| file.sync_all())
        {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }
        drop(file);
        if let Err(error) = fs::rename(&temp_path, path) {
            // Windows may refuse replacing an existing file depending on share
            // modes; retry once after removing the validated regular file.
            if path.exists() && !path.is_dir() {
                let _ = fs::remove_file(path);
                if let Err(retry) = fs::rename(&temp_path, path) {
                    let _ = fs::remove_file(&temp_path);
                    return Err(if retry.kind() == io::ErrorKind::AlreadyExists {
                        error
                    } else {
                        retry
                    });
                }
            } else {
                let _ = fs::remove_file(&temp_path);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Loads and validates a state JSON file, enforcing a 256 KiB size cap
    /// and rejecting symlinks / non-regular files.
    pub fn load_from_path(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        validate_state_path(path)?;
        let metadata = fs::metadata(path)?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "window state path is not a regular file",
            ));
        }
        if metadata.len() > Self::MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "window state file exceeds size limit",
            ));
        }
        let file = fs::File::open(path)?;
        let mut raw = String::new();
        file.take(Self::MAX_BYTES + 1).read_to_string(&mut raw)?;
        if raw.len() as u64 > Self::MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "window state file exceeds size limit",
            ));
        }
        Self::from_json(&raw).map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))
    }
}

/// Validates a state file path: non-empty, has a file name, contains no parent
/// directory (`..`) components, is not a directory, and refuses symlinks.
pub fn validate_state_path(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "window state path must name a file",
        ));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "window state path must not contain '..'",
        ));
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "window state path must not be a symlink",
                ));
            }
            if metadata.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "window state path must not be a directory",
                ));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

/// Tracks windows opened through a [`WindowManager`].
#[derive(Clone, Default)]
pub struct WindowManager {
    windows: Rc<RefCell<Vec<ManagedWindow>>>,
    configs: Rc<RefCell<HashMap<String, WindowConfig>>>,
    /// Optional state file written automatically when a managed window requests
    /// close (via GPUI `Window::on_window_should_close`).
    auto_save: Rc<RefCell<Option<PathBuf>>>,
}

impl WindowManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.windows.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.borrow().is_empty()
    }

    pub fn windows(&self) -> Vec<ManagedWindow> {
        self.windows.borrow().clone()
    }

    pub fn handle(&self, label: &str) -> Option<WindowHandle<TrelView>> {
        self.windows
            .borrow()
            .iter()
            .find(|managed| managed.label == label)
            .map(|managed| managed.handle)
    }

    /// Opens a new Trel window and registers it under `label`.
    ///
    /// The returned task completes once the window has been created; the
    /// manager is updated as soon as the task resolves even if the caller
    /// detaches it. Use [`WindowManager::close`] / [`WindowManager::activate`]
    /// to manage registered windows.
    pub fn open(
        &self,
        cx: &mut App,
        label: impl Into<String>,
        tree: SemanticTree,
        options: RenderOptions,
        config: WindowConfig,
    ) -> Task<gpui::Result<WindowHandle<TrelView>>> {
        let label = label.into();
        let windows = self.windows.clone();
        let configs = self.configs.clone();
        let config_for_task = config.clone();
        let manager = self.clone();
        let task = open_window_with_config(cx, tree, options, &config);
        cx.spawn(async move |cx| {
            let handle = task.await?;
            {
                let mut list = windows.borrow_mut();
                if let Some(existing) = list.iter_mut().find(|managed| managed.label == label) {
                    existing.handle = handle;
                } else {
                    list.push(ManagedWindow {
                        label: label.clone(),
                        handle,
                    });
                }
            }
            configs.borrow_mut().insert(label.clone(), config_for_task);
            // Windows opened after `install_close_autosave` still persist on close.
            if let Some(path) = manager.auto_save.borrow().clone() {
                let close_manager = manager.clone();
                let _ = handle.update(cx, |_, window, cx| {
                    install_close_autosave_handler(window, cx, close_manager, path);
                });
            }
            Ok(handle)
        })
    }

    /// Registers a close-time state save on every window currently tracked by
    /// this manager and stores `path` for windows opened later.
    ///
    /// Uses GPUI 0.3's `Window::on_window_should_close` hook: when the user or
    /// platform requests closing a managed window, the live bounds/titles are
    /// captured with [`Self::save_state`] before the close proceeds (the close
    /// is never cancelled). Returns the number of live windows where the hook
    /// was installed. Path validation matches [`WindowManagerState::save_to_path`].
    pub fn install_close_autosave(
        &self,
        cx: &mut App,
        path: impl AsRef<Path>,
    ) -> io::Result<usize> {
        let path = path.as_ref().to_path_buf();
        validate_state_path(&path)?;
        *self.auto_save.borrow_mut() = Some(path.clone());
        let mut installed = 0usize;
        for managed in self.windows() {
            let manager = self.clone();
            let path = path.clone();
            let result = managed.handle.update(cx, |_, window, cx| {
                install_close_autosave_handler(window, cx, manager, path);
            });
            if result.is_ok() {
                installed += 1;
            }
        }
        Ok(installed)
    }

    /// The configured close-time autosave path, if any.
    pub fn auto_save_path(&self) -> Option<PathBuf> {
        self.auto_save.borrow().clone()
    }

    /// Disables automatic close-time saving for current and future windows.
    pub fn clear_close_autosave(&self) {
        *self.auto_save.borrow_mut() = None;
    }

    /// Closes a registered window and removes it from the manager.
    pub fn close(&self, cx: &mut App, label: &str) -> bool {
        let Some(handle) = self.handle(label) else {
            return false;
        };
        let closed = handle
            .update(cx, |_, window, _| window.remove_window())
            .is_ok();
        self.windows
            .borrow_mut()
            .retain(|managed| managed.label != label);
        self.configs.borrow_mut().remove(label);
        closed
    }

    /// Closes all registered windows.
    pub fn close_all(&self, cx: &mut App) -> usize {
        let labels: Vec<String> = self
            .windows
            .borrow()
            .iter()
            .map(|managed| managed.label.clone())
            .collect();
        labels.iter().filter(|label| self.close(cx, label)).count()
    }

    /// Updates a window's title.
    pub fn set_title(&self, cx: &mut App, label: &str, title: &str) -> bool {
        let Some(handle) = self.handle(label) else {
            return false;
        };
        handle
            .update(cx, |_, window, _| window.set_window_title(title))
            .is_ok()
    }

    /// Brings a registered window to the foreground.
    pub fn activate(&self, cx: &mut App, label: &str) -> bool {
        let Some(handle) = self.handle(label) else {
            return false;
        };
        handle
            .update(cx, |_, window, _| {
                window.activate_window();
                window.window_bounds();
            })
            .is_ok()
    }

    /// Returns whether the registered window exists and is currently active.
    pub fn is_active(&self, cx: &mut App, label: &str) -> Option<bool> {
        self.handle(label)?.is_active(cx)
    }

    /// Applies or clears always-on-top on a managed window (real Windows
    /// `SetWindowPos` via the window HWND; `Unsupported` on other targets).
    pub fn set_always_on_top(
        &self,
        cx: &mut App,
        label: &str,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        self.with_window(cx, label, "window_always_on_top", |view, window| {
            view.set_always_on_top(window, enabled)
        })
    }

    /// Applies or clears skip-taskbar on a managed window (`WS_EX_TOOLWINDOW`
    /// on Windows).
    pub fn set_skip_taskbar(
        &self,
        cx: &mut App,
        label: &str,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        self.with_window(cx, label, "window_skip_taskbar", |view, window| {
            view.set_skip_taskbar(window, enabled)
        })
    }

    /// Enables or disables hide-on-blur on a managed window (Windows; hides
    /// immediately if the window is currently inactive).
    pub fn set_hide_on_blur(
        &self,
        cx: &mut App,
        label: &str,
        enabled: bool,
    ) -> Result<(), PlatformError> {
        self.with_window(cx, label, "window_hide_on_blur", |view, window| {
            view.set_hide_on_blur(window, enabled)
        })
    }

    /// Shows or hides a managed window with `ShowWindow` (Windows).
    pub fn set_window_visible(
        &self,
        cx: &mut App,
        label: &str,
        visible: bool,
    ) -> Result<(), PlatformError> {
        self.with_window(cx, label, "window_visibility", |view, window| {
            view.set_window_visible(window, visible)
        })
    }

    /// Queries the platform style flags of a managed window (Windows).
    pub fn window_style(
        &self,
        cx: &mut App,
        label: &str,
    ) -> Result<WindowStyleState, PlatformError> {
        let handle = self.handle(label).ok_or_else(|| {
            PlatformError::new(
                ErrorKind::NotFound,
                "window_style_query",
                format!("window `{label}` is not managed"),
            )
        })?;
        handle
            .update(cx, |view, window, _| view.window_style(window))
            .map_err(|error| {
                PlatformError::new(
                    ErrorKind::Unavailable,
                    "window_style_query",
                    format!("window `{label}` is no longer available: {error}"),
                )
            })?
    }

    fn with_window(
        &self,
        cx: &mut App,
        label: &str,
        operation: &'static str,
        action: impl FnOnce(&mut TrelView, &mut gpui::Window) -> Result<(), PlatformError>,
    ) -> Result<(), PlatformError> {
        let handle = self.handle(label).ok_or_else(|| {
            PlatformError::new(
                ErrorKind::NotFound,
                operation,
                format!("window `{label}` is not managed"),
            )
        })?;
        handle
            .update(cx, |view, window, _| action(view, window))
            .map_err(|error| {
                PlatformError::new(
                    ErrorKind::Unavailable,
                    operation,
                    format!("window `{label}` is no longer available: {error}"),
                )
            })?
    }

    /// Drops a closed window's handle without calling into GPUI.
    pub fn forget(&self, label: &str) -> bool {
        let before = self.len();
        self.windows
            .borrow_mut()
            .retain(|managed| managed.label != label);
        self.configs.borrow_mut().remove(label);
        self.len() != before
    }

    /// Captures the live bounds/title of all tracked windows into a persisted
    /// state document and writes it to `path`.
    pub fn save_state(
        &self,
        cx: &mut App,
        path: impl AsRef<Path>,
    ) -> io::Result<WindowManagerState> {
        let windows = self.windows();
        let configs = self.configs.borrow().clone();
        let mut entries = Vec::with_capacity(windows.len());
        for window in &windows {
            let config = configs.get(&window.label).cloned().unwrap_or_default();
            let (live_title, bounds) = window
                .handle
                .update(cx, |_, window, _| {
                    (window.window_title(), window.window_bounds())
                })
                .map_err(|error| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("window `{}` is no longer available: {error}", window.label),
                    )
                })?;
            let rect = match bounds {
                WindowBounds::Windowed(bounds)
                | WindowBounds::Maximized(bounds)
                | WindowBounds::Fullscreen(bounds) => bounds,
            };
            let title = if live_title.trim().is_empty() {
                config.title.clone()
            } else {
                Some(live_title)
            };
            entries.push(SavedWindowState {
                label: window.label.clone(),
                title,
                config,
                x: Some(rect.origin.x.as_f32()),
                y: Some(rect.origin.y.as_f32()),
                width: rect.size.width.as_f32(),
                height: rect.size.height.as_f32(),
            });
        }
        let state = WindowManagerState {
            version: WindowManagerState::CURRENT_VERSION,
            windows: entries,
        }
        .normalize()
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))?;
        state.save_to_path(path.as_ref())?;
        Ok(state)
    }

    /// Loads and validates a previously saved window state document.
    pub fn load_state(path: impl AsRef<Path>) -> io::Result<WindowManagerState> {
        WindowManagerState::load_from_path(path)
    }
}

fn install_close_autosave_handler(
    window: &gpui::Window,
    cx: &mut gpui::Context<TrelView>,
    manager: WindowManager,
    path: PathBuf,
) {
    window.on_window_should_close(cx, move |_window, cx| {
        // Best-effort save before closing; never block the close.
        let _ = manager.save_state(cx, &path);
        true
    });
}

/// Convenience wrapper matching [`crate::open_window`] with a [`WindowConfig`].
pub fn open_window_configured(
    cx: &mut App,
    tree: SemanticTree,
    options: RenderOptions,
    config: WindowConfig,
) -> Task<gpui::Result<WindowHandle<TrelView>>> {
    open_window_with_config(cx, tree, options, &config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RenderOptions;
    use trel_core::{Node, Role};

    #[test]
    fn config_maps_to_gpui_window_options() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            let config = WindowConfig::default()
                .title("Tools")
                .size(800.0, 600.0)
                .min_size(400.0, 300.0)
                .resizable(false)
                .movable(false)
                .focus(false)
                .show(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .hide_on_blur(true);
            let options = config.to_gpui(cx);
            assert_eq!(
                options.window_min_size,
                Some(Size::new(gpui::px(400.0), gpui::px(300.0)))
            );
            assert!(!options.is_resizable);
            assert!(!options.is_movable);
            assert!(!options.focus);
            assert!(!options.show);
            assert!(matches!(
                options.window_bounds,
                Some(WindowBounds::Windowed(_))
            ));
            // Platform flags are preserved on the spec and exposed via `flags()`.
            assert!(config.always_on_top);
            assert!(config.skip_taskbar);
            assert!(config.hide_on_blur);
            assert_eq!(
                config.flags(),
                WindowFlags {
                    always_on_top: true,
                    skip_taskbar: true,
                    hide_on_blur: true,
                }
            );
            let restored = SavedWindowState {
                label: "tools".into(),
                title: Some("Tools".into()),
                config: config.clone(),
                x: Some(1.0),
                y: Some(2.0),
                width: 800.0,
                height: 600.0,
            }
            .to_window_config();
            assert_eq!(restored.flags(), config.flags());
            let clamped = WindowConfig::default().size(f32::NAN, 1.0).to_gpui(cx);
            assert!(matches!(
                clamped.window_bounds,
                Some(WindowBounds::Windowed(_))
            ));
        });
    }

    #[gpui::test]
    fn manager_opens_tracks_sets_title_and_closes_windows(cx: &mut gpui::TestAppContext) {
        let manager = WindowManager::new();
        let tree = SemanticTree::new(Node::new("win", Role::Window, "Tools"));
        cx.update(|cx| {
            manager
                .open(
                    cx,
                    "tools",
                    tree,
                    RenderOptions::default(),
                    WindowConfig::default()
                        .title("Tools")
                        .min_size(320.0, 240.0),
                )
                .detach();
        });
        cx.run_until_parked();
        assert_eq!(manager.len(), 1);
        let handle = manager.handle("tools").expect("registered window");
        // The mock platform does not implement `get_title`, so verify the
        // window is reachable/updatable and title/closing calls succeed.
        assert!(cx.update(|cx| handle
            .update(cx, |_, window, _| window.window_bounds())
            .is_ok()));
        cx.update(|cx| {
            assert!(manager.set_title(cx, "tools", "Tools 2"));
            assert!(manager.is_active(cx, "tools").is_some());
            assert!(manager.close(cx, "tools"));
            assert!(!manager.close(cx, "missing"));
        });
        assert!(manager.is_empty());
        assert!(manager.handle("tools").is_none());
    }

    #[gpui::test]
    fn mock_window_platform_flags_and_ole_report_unavailable(cx: &mut gpui::TestAppContext) {
        use crate::ole::OleDropStatus;
        use crate::view::TrelView;

        let manager = WindowManager::new();
        let tree = SemanticTree::new(Node::new("win", Role::Window, "Flags"));
        cx.update(|cx| {
            manager
                .open(
                    cx,
                    "flags",
                    tree.clone(),
                    RenderOptions::default().ole_drop(true),
                    WindowConfig::default()
                        .title("Flags")
                        .always_on_top(true)
                        .skip_taskbar(true)
                        .hide_on_blur(true),
                )
                .detach();
        });
        cx.run_until_parked();
        let handle = manager.handle("flags").expect("registered window");
        cx.update(|cx| {
            handle
                .update(cx, |view, window, _| {
                    assert_eq!(
                        view.window_flags(),
                        WindowFlags {
                            always_on_top: true,
                            skip_taskbar: true,
                            hide_on_blur: true,
                        }
                    );
                    // The mock platform exposes no HWND: on Windows OLE
                    // auto-registration records NoWindowHandle, while other
                    // targets report Unsupported. Style operations fail with a
                    // structured error rather than panicking.
                    let expected_ole = if cfg!(windows) {
                        OleDropStatus::NoWindowHandle
                    } else {
                        OleDropStatus::Unsupported
                    };
                    assert_eq!(view.ole_drop_status(), expected_ole);
                    assert!(view.ole_drop_queue().is_none());
                    let _ = view.set_hide_on_blur(window, false);
                    for error in [
                        view.set_always_on_top(window, true).unwrap_err(),
                        view.set_skip_taskbar(window, true).unwrap_err(),
                        view.window_style(window).unwrap_err(),
                    ] {
                        assert!(matches!(
                            error.kind(),
                            trel_platform_windows::ErrorKind::Unavailable
                                | trel_platform_windows::ErrorKind::Unsupported
                        ));
                    }
                })
                .expect("view update");
            assert!(matches!(
                manager
                    .set_always_on_top(cx, "flags", false)
                    .unwrap_err()
                    .kind(),
                trel_platform_windows::ErrorKind::Unavailable
                    | trel_platform_windows::ErrorKind::Unsupported
            ));
            assert!(matches!(
                manager.window_style(cx, "missing").unwrap_err().kind(),
                trel_platform_windows::ErrorKind::NotFound
            ));
        });
        let _ = TrelView::new(tree, &RenderOptions::default().ole_drop(true));
    }

    #[gpui::test]
    fn manager_saves_and_loads_window_state_safely(cx: &mut gpui::TestAppContext) {
        let manager = WindowManager::new();
        let tree = SemanticTree::new(Node::new("win", Role::Window, "Tools"));
        cx.update(|cx| {
            manager
                .open(
                    cx,
                    "tools",
                    tree,
                    RenderOptions::default(),
                    WindowConfig::default()
                        .title("Tools")
                        .size(720.0, 480.0)
                        .position(120.0, 80.0)
                        .min_size(320.0, 240.0),
                )
                .detach();
        });
        cx.run_until_parked();

        let dir = std::env::temp_dir().join(format!(
            "trel-window-state-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("windows.json");
        let saved = cx
            .update(|cx| manager.save_state(cx, &path))
            .expect("save state");
        assert_eq!(saved.version, WindowManagerState::CURRENT_VERSION);
        assert_eq!(saved.windows.len(), 1);
        let entry = &saved.windows[0];
        assert_eq!(entry.label, "tools");
        assert_eq!(entry.title.as_deref(), Some("Tools"));
        assert_eq!(entry.width, 720.0);
        assert_eq!(entry.height, 480.0);
        let restored = entry.to_window_config();
        assert_eq!(restored.position, Some((120.0, 80.0)));
        assert_eq!(restored.min_width, Some(320.0));

        let loaded = WindowManager::load_state(&path).expect("load state");
        assert_eq!(loaded, saved);
        assert_eq!(
            loaded.windows[0].to_window_config().title.as_deref(),
            Some("Tools")
        );

        // Close-time autosave hook installs on live windows and rejects unsafe
        // state paths; the mock platform accepts the close hook registration.
        let auto_path = dir.join("windows-auto.json");
        assert!(cx
            .update(|cx| manager.install_close_autosave(cx, &auto_path))
            .is_ok());
        assert_eq!(
            manager.auto_save_path().as_deref(),
            Some(auto_path.as_path())
        );
        assert!(cx
            .update(|cx| manager.install_close_autosave(cx, dir.join("../escape.json")))
            .is_err());
        manager.clear_close_autosave();
        assert_eq!(manager.auto_save_path(), None);
        // Windows opened after installing the hook still open/close cleanly.
        let auto_path = dir.join("windows-auto-2.json");
        cx.update(|cx| {
            manager
                .install_close_autosave(cx, &auto_path)
                .expect("install close autosave");
            manager
                .open(
                    cx,
                    "later",
                    SemanticTree::new(Node::new("win2", Role::Window, "Later")),
                    RenderOptions::default(),
                    WindowConfig::default().title("Later"),
                )
                .detach();
        });
        cx.run_until_parked();
        assert_eq!(manager.len(), 2);
        // Host can still save explicitly at any time.
        cx.update(|cx| manager.save_state(cx, &auto_path))
            .expect("save");
        assert!(auto_path.is_file());

        // Symlink/traversal and malformed/oversized documents are rejected.
        assert!(validate_state_path(Path::new("")).is_err());
        assert!(validate_state_path(Path::new("../escape.json")).is_err());
        assert!(validate_state_path(&dir).is_err());
        let bad = dir.join("bad.json");
        fs::write(&bad, "{not json").unwrap();
        assert!(WindowManager::load_state(&bad).is_err());
        let future = dir.join("future.json");
        fs::write(&future, r#"{"version":99,"windows":[]}"#).unwrap();
        assert!(WindowManager::load_state(&future).is_err());
        let duplicate = WindowManagerState {
            version: 1,
            windows: vec![
                SavedWindowState {
                    label: "a".into(),
                    title: None,
                    config: WindowConfig::default(),
                    x: None,
                    y: None,
                    width: f32::NAN,
                    height: 500.0,
                },
                SavedWindowState {
                    label: "a".into(),
                    title: None,
                    config: WindowConfig::default(),
                    x: None,
                    y: None,
                    width: 300.0,
                    height: 200.0,
                },
                SavedWindowState {
                    label: " ".into(),
                    title: None,
                    config: WindowConfig::default(),
                    x: None,
                    y: None,
                    width: 300.0,
                    height: 200.0,
                },
            ],
        }
        .normalize()
        .expect("normalized");
        assert_eq!(duplicate.windows.len(), 1);
        assert!(duplicate.windows[0].width.is_finite());
        let _ = fs::remove_dir_all(&dir);
    }
}
