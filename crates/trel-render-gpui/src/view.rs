//! Public native-window entry points and the root GPUI view.

use std::rc::Rc;

use gpui::{
    prelude::*, px, size, App, AppContext, Bounds, Context, Render, Task, Window, WindowBounds,
    WindowHandle, WindowOptions,
};
use trel_core::SemanticTree;
use trel_theme::Theme;

use crate::components::{
    stateful, ActionCallback, ActionEvent, TextChangeCallback, TextChangeEvent,
};
use crate::state::ViewState;
use crate::theme::{ColorScheme, ResolvedTheme};

/// Options for opening a native Trel window.
#[derive(Clone)]
pub struct RenderOptions {
    /// Window title. Defaults to the semantic root label, then `"Trel"`.
    pub title: Option<String>,
    /// Initial window width in logical pixels.
    pub width: f32,
    /// Initial window height in logical pixels.
    pub height: f32,
    /// Source theme parsed from TOML or built in.
    pub theme: Theme,
    /// Selects the light or dark token set from `theme`.
    pub color_scheme: ColorScheme,
    /// Optional callback receiving semantic actions triggered by clicks or keys.
    pub on_action: Option<ActionCallback>,
    /// Optional callback receiving native text draft updates from inputs.
    pub on_text_change: Option<TextChangeCallback>,
    /// Opt in to loading local image files through GPUI's asset cache.
    /// Remote URLs and data URIs always render the alt-text placeholder.
    pub allow_local_images: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            title: None,
            width: 960.0,
            height: 640.0,
            theme: Theme::light(),
            color_scheme: ColorScheme::Light,
            on_action: None,
            on_text_change: None,
            allow_local_images: false,
        }
    }
}

impl RenderOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    pub fn color_scheme(mut self, scheme: ColorScheme) -> Self {
        self.color_scheme = scheme;
        self
    }

    pub fn on_action(mut self, callback: impl Fn(ActionEvent) + 'static) -> Self {
        self.on_action = Some(Rc::new(callback));
        self
    }

    /// Registers the callback that receives editable input text changes.
    ///
    /// The renderer never mutates the semantic tree itself: apply the new text
    /// to your model and call [`TrelView::set_tree`] to push it back.
    pub fn on_text_change(mut self, callback: impl Fn(TextChangeEvent) + 'static) -> Self {
        self.on_text_change = Some(Rc::new(callback));
        self
    }

    /// Allows `Image` nodes with local file paths to be loaded (and cached)
    /// through GPUI's asset system. Defaults to `false`.
    pub fn allow_local_images(mut self, allow: bool) -> Self {
        self.allow_local_images = allow;
        self
    }

    /// Resolves the source theme into GPUI-ready token values.
    pub fn resolved_theme(&self) -> ResolvedTheme {
        ResolvedTheme::new(&self.theme, self.color_scheme)
    }
}

/// Root GPUI view that renders a [`SemanticTree`] with resolved theme tokens.
pub struct TrelView {
    pub(crate) tree: SemanticTree,
    pub(crate) theme: ResolvedTheme,
    pub(crate) on_action: Option<ActionCallback>,
    pub(crate) on_text_change: Option<TextChangeCallback>,
    pub(crate) allow_local_images: bool,
    pub(crate) state: ViewState,
}

impl TrelView {
    /// Creates a view from a semantic tree and render options.
    pub fn new(tree: SemanticTree, options: &RenderOptions) -> Self {
        Self {
            tree,
            theme: options.resolved_theme(),
            on_action: options.on_action.clone(),
            on_text_change: options.on_text_change.clone(),
            allow_local_images: options.allow_local_images,
            state: ViewState::new(),
        }
    }

    /// Creates a view from a pre-resolved theme.
    pub fn with_theme(
        tree: SemanticTree,
        theme: ResolvedTheme,
        on_action: Option<ActionCallback>,
    ) -> Self {
        Self {
            tree,
            theme,
            on_action,
            on_text_change: None,
            allow_local_images: false,
            state: ViewState::new(),
        }
    }

    /// Returns the semantic tree currently rendered by this view.
    pub fn tree(&self) -> &SemanticTree {
        &self.tree
    }

    /// Returns the resolved theme used by this view.
    pub fn resolved_theme(&self) -> &ResolvedTheme {
        &self.theme
    }

    /// Returns the local draft text of an editable input, if it has been edited.
    pub fn text_value(&self, node_id: &str) -> Option<&str> {
        if let Some(edit) = self.state.edits.get(node_id) {
            return Some(edit.text.as_str());
        }
        self.tree
            .find(node_id)
            .and_then(|node| node.value.as_deref())
    }

    /// Returns the id of the node that currently has native focus.
    pub fn focused_node_id(&self) -> Option<&str> {
        self.state.focused.as_deref()
    }

    /// Replaces the semantic tree and schedules a redraw.
    pub fn set_tree(&mut self, tree: SemanticTree, cx: &mut Context<Self>) {
        self.tree = tree;
        cx.notify();
    }

    /// Replaces the action callback.
    pub fn set_on_action(&mut self, callback: Option<ActionCallback>, cx: &mut Context<Self>) {
        self.on_action = callback;
        cx.notify();
    }

    /// Replaces the text-change callback.
    pub fn set_on_text_change(
        &mut self,
        callback: Option<TextChangeCallback>,
        cx: &mut Context<Self>,
    ) {
        self.on_text_change = callback;
        cx.notify();
    }
}

impl Render for TrelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        stateful::render_view(self, window, cx)
    }
}

fn default_title(tree: &SemanticTree) -> String {
    let label = tree.root.label.trim();
    if label.is_empty() {
        "Trel".to_string()
    } else {
        label.to_string()
    }
}

fn clamp_dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(120.0, 8192.0)
    } else {
        fallback
    }
}

/// Opens a native GPUI window rendering `tree`.
///
/// The returned task resolves once the window has been created. Most callers
/// should use [`run`] for a complete application loop or call
/// `open_window(cx, tree, options).detach_and_log_err(cx)` inside an existing
/// GPUI [`App`] callback.
pub fn open_window(
    cx: &mut App,
    tree: SemanticTree,
    options: RenderOptions,
) -> Task<gpui::Result<WindowHandle<TrelView>>> {
    let title = options
        .title
        .clone()
        .unwrap_or_else(|| default_title(&tree));
    let width = clamp_dimension(options.width, 960.0);
    let height = clamp_dimension(options.height, 640.0);
    let resolved = options.resolved_theme();
    let on_action = options.on_action.clone();
    let on_text_change = options.on_text_change.clone();
    let allow_local_images = options.allow_local_images;
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&title);
            let mut view = TrelView::with_theme(tree, resolved, on_action);
            view.on_text_change = on_text_change;
            view.allow_local_images = allow_local_images;
            cx.new(|_| view)
        },
    )
}

/// Runs a native GPUI application loop that displays `tree` in one window.
///
/// This function blocks until the window is closed. Window-open errors are
/// logged through GPUI's executor because the platform run loop returns `()`.
pub fn run(tree: SemanticTree, options: RenderOptions) {
    let application = gpui_platform::application();
    application.run(move |cx| {
        open_window(cx, tree, options).detach_and_log_err(cx);
        cx.activate(true);
    });
}
