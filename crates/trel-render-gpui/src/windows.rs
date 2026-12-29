//! Multi-window helpers wrapping GPUI 0.3 window creation and management.
//!
//! GPUI 0.3 exposes window bounds, minimum size, resizable/movable/focus/show
//! flags, title and programmatic close/activate. It does **not** expose
//! always-on-top, skip-taskbar or hide-on-blur options in `WindowOptions`;
//! [`WindowConfig`] records those requests for documentation but they are not
//! applied by the current GPUI backend.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, AppContext, Bounds, Size, Task, WindowBounds, WindowHandle, WindowOptions};
use trel_core::SemanticTree;

use crate::view::{RenderOptions, TrelView};

/// Options for a Trel-managed window.
#[derive(Clone, Debug, PartialEq)]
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
    /// Not supported by GPUI 0.3 `WindowOptions`; stored for forwards compatibility.
    pub always_on_top: bool,
    /// Not supported by GPUI 0.3 `WindowOptions`; stored for forwards compatibility.
    pub skip_taskbar: bool,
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

    /// Requests always-on-top. GPUI 0.3 has no `WindowOptions` field for this,
    /// so the flag is recorded but not applied.
    pub fn always_on_top(mut self, always_on_top: bool) -> Self {
        self.always_on_top = always_on_top;
        self
    }

    /// Requested flag for hiding from the taskbar (unsupported by GPUI 0.3).
    pub fn skip_taskbar(mut self, skip_taskbar: bool) -> Self {
        self.skip_taskbar = skip_taskbar;
        self
    }

    /// Converts to GPUI window options (minimum size, bounds and behavior flags).
    pub fn to_gpui(&self, cx: &App) -> WindowOptions {
        let width = clamp_dimension(self.width, 960.0);
        let height = clamp_dimension(self.height, 640.0);
        let bounds = Bounds::centered(None, Size::new(gpui::px(width), gpui::px(height)), cx);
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
    cx.open_window(gpui_options, move |window, cx| {
        window.set_window_title(&title);
        let mut view = TrelView::from_options(tree, &options, resolved, on_action, on_text_change);
        view.set_allow_local_images(allow_local_images);
        cx.new(|_| view)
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

/// Tracks windows opened through a [`WindowManager`].
#[derive(Clone, Default)]
pub struct WindowManager {
    windows: Rc<RefCell<Vec<ManagedWindow>>>,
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
        let config_for_task = config.clone();
        let task = open_window_with_config(cx, tree, options, &config);
        cx.spawn(async move |_| {
            let handle = task.await?;
            let mut list = windows.borrow_mut();
            if let Some(existing) = list.iter_mut().find(|managed| managed.label == label) {
                existing.handle = handle;
            } else {
                list.push(ManagedWindow {
                    label: label.clone(),
                    handle,
                });
            }
            drop(list);
            let _ = config_for_task;
            Ok(handle)
        })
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

    /// Drops a closed window's handle without calling into GPUI.
    pub fn forget(&self, label: &str) -> bool {
        let before = self.len();
        self.windows
            .borrow_mut()
            .retain(|managed| managed.label != label);
        self.len() != before
    }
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
                .skip_taskbar(true);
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
            // Unsupported flags are preserved on the spec for documentation.
            assert!(config.always_on_top);
            assert!(config.skip_taskbar);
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
}
