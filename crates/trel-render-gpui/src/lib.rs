//! `trel-render-gpui`: render Trel semantic trees in native windows with GPUI.
//!
//! This crate provides the native GPUI renderer: a typed bridge from
//! [`trel_theme::Theme`] tokens to GPUI colors, typography, radii, spacing,
//! shadows and motion, dedicated renderers for all 94 roles (with safe
//! placeholders for Map/WebView/Video/Canvas), native text editing/IME/focus/
//! overlays, virtualized lists/tables, drag-and-drop state transitions, motion
//! and interaction transition helpers, multi-window helpers with JSON state
//! persistence, structured Markdown/code rendering, GPUI built-in AccessKit
//! synthetic-tree/action integration plus a pure AccessKit mapping helper, and
//! an optional keyboard shortcut registry.
//!
//! ```no_run
//! use trel_core::{Node, Role, SemanticTree};
//! use trel_render_gpui::{run, RenderOptions};
//!
//! let tree = SemanticTree::new(
//!     Node::new("app", Role::Window, "Demo").child(
//!         Node::new("screen", Role::Screen, "Demo").child(
//!             Node::new("title", Role::Heading, "Hello from GPUI")
//!                 .child(Node::new("body", Role::Text, "Native Trel rendering")),
//!         ),
//!     ),
//! );
//! run(tree, RenderOptions::default());
//! ```
//!
//! # Limits
//!
//! * Text layout/shaping, bidi reordering and line wrapping are delegated to
//!   GPUI's platform text stack (DirectWrite on Windows, CoreText on macOS,
//!   cosmic-text/harfrust/unicode-bidi on Linux); Trel's editor caret movement
//!   remains logical extended-grapheme order (UAX #29) without visual-order
//!   bidi caret navigation or multi-cursor support.
//! * Hosts may register local `.ttf`/`.otf`/`.ttc` files, directories or
//!   in-memory bytes through [`fonts`] and [`RenderOptions`]; the renderer
//!   never bundles or downloads font files (see [`text::font_resource_policy`]).
//! * `Image` renders an alt-text placeholder by default; local file paths can be
//!   loaded through GPUI's image cache with `RenderOptions::allow_local_images`.
//! * All 94 roles have dedicated renderers, but `Map`, `WebView`, `Video` and
//!   `Canvas` are safe static/sandbox placeholders that perform no network or
//!   media playback; `RenderKind::Fallback` remains for future roles only.
//! * Accessibility integrates with GPUI 0.3's built-in AccessKit adapters:
//!   [`TrelView`] publishes one synthetic AccessKit node per semantic node with
//!   parent/child links (a `Window` root maps to the rendered root container; a
//!   non-`Window` root is emitted top-level) and handles Click/Focus/SetValue
//!   actions through `Window::on_a11y_action`. `Focus` moves native GPUI
//!   keyboard focus and `SetValue`/`SetText` updates local editable drafts or
//!   value/toggle previews in addition to forwarding `ActionEvent`s; real
//!   screen-reader verification on each desktop OS remains a QA boundary. The
//!   pure [`accessibility::build_tree`] mapper remains available for non-GPUI
//!   hosts.
//! * GPUI 0.3.0 tracks the latest stable Rust (its dependency graph currently
//!   needs Rust 1.100), newer than the rest of the workspace's 1.85 MSRV.

pub mod accessibility;
pub mod animation;
pub mod calendar;
pub mod components;
pub mod drag;
pub mod files;
pub mod focus;
pub mod fonts;
#[cfg(feature = "gpu-snapshot")]
pub mod gpu_snapshot;
pub mod icons;
pub mod interaction;
pub mod layout;
pub mod native;
pub mod ole;
pub mod overlay;
pub mod rich;
pub mod shortcuts;
pub mod snapshot;
mod state;
pub mod syntax;
pub mod text;
pub mod theme;
pub mod view;
pub mod virtual_scroll;
pub mod windows;

pub use animation::{
    ease, ease_cubic_bezier, gpui_animation, gpui_looping_animation, interaction_graph, lerp,
    linear_progress, spring_settled, spring_value, transition_progress, AnimationController,
    InteractionColors, InteractionGraph, InteractionKind, InteractionState, InteractionTarget,
    InteractionTransition, MotionSpec, MotionSpeed,
};
pub use components::{
    fallback_roles, is_local_image_path, is_supported, render_node, supported_roles,
    ActionCallback, ActionEvent, DragCallback, DragDropEvent, FilesDroppedCallback,
    FilesDroppedEvent, HostEventCallback, RenderContext, RenderKind, TextChangeCallback,
    TextChangeEvent, ToastDismissCallback, ToastDismissEvent, ValueChangeCallback,
    ValueChangeEvent, SUPPORTED_ROLES,
};
pub use drag::{
    hit_test_drop_target, is_drag_source, is_drop_target_role, parent_and_index, selected_drag_ids,
    DragState, DragStatus, DEFAULT_DRAG_THRESHOLD,
};
pub use files::{pick_files, pick_files_with_app, FileDialogOptions, FileDialogResult};
pub use fonts::{
    font_from_bytes, load_font_file, register_font_assets, register_font_dir, register_font_dir_in,
    register_font_file, register_font_file_in, scan_font_dir, validate_font_file, FontAsset,
    FontDirectoryScan, FontError, FontRegistration, FontWarning, FONT_FILE_EXTENSIONS,
    MAX_FONT_DIR_BYTES, MAX_FONT_DIR_FILES, MAX_FONT_FILE_BYTES,
};
pub use ole::{
    classify_registration_error, dropped_paths, event_paths, event_position, OleDropQueue,
    OleDropStatus, OleFileDropTarget,
};
pub use rich::{chat_fold_key, MarkdownCacheStats, StreamingMarkdownCache};
pub use shortcuts::{KeyBinding, Shortcut, ShortcutEvent, ShortcutModifiers, ShortcutRegistry};
pub use text::{
    ellipsize, font_resource_policy, FontKind, FontStack, Fonts, TypeScale, TypeSpec, Typography,
};
pub use theme::{
    AccentColors, BorderColors, ChatColors, Color, ColorScheme, Colors, Easing, FontSizes,
    FontWeights, LineHeights, Motion, Radii, ResolvedTheme, SemanticColors, Shadow, ShadowLayer,
    Shadows, SidebarColors, Spacing, StatusColors, StatusPalette, SurfaceColors, SyntaxColors,
    TextColors,
};
pub use view::{open_window, run, RenderOptions, TrelView};
pub use virtual_scroll::{
    node_virtual_config, KineticScroll, ListAnchor, VirtualListModel, VirtualListState,
    VirtualNodeConfig, VirtualRenderStats, VirtualScrollOptions,
};
pub use windows::{
    open_window_configured, open_window_with_config, validate_state_path, ManagedWindow,
    SavedWindowState, WindowConfig, WindowFlags, WindowManager, WindowManagerState,
};
