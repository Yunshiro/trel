//! `trel-render-gpui`: render Trel semantic trees in native windows with GPUI.
//!
//! This crate provides the T0/T1 native renderer: a typed bridge from
//! [`trel_theme::Theme`] tokens to GPUI colors, typography, radii, spacing,
//! shadows and motion, dedicated renderers for core roles, a graceful generic
//! fallback for the remaining roles, native text editing/IME/focus/overlays,
//! virtualized lists/tables, drag-and-drop state transitions, motion helpers,
//! multi-window helpers and structured Markdown/code rendering.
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
//! * Text editing uses Unicode scalar navigation rather than full UAX #29
//!   grapheme/line-break/bidi shaping and has no multi-cursor support.
//! * `Image` renders an alt-text placeholder by default; local file paths can be
//!   loaded through GPUI's image cache with `RenderOptions::allow_local_images`.
//! * Only the roles listed in [`SUPPORTED_ROLES`] have dedicated renderers.
//!   Everything else uses the generic fallback container.
//! * GPUI 0.3.0 tracks the latest stable Rust (its dependency graph currently
//!   needs Rust 1.89), newer than the rest of the workspace's 1.85 MSRV.

pub mod animation;
pub mod calendar;
pub mod components;
pub mod drag;
pub mod files;
pub mod focus;
pub mod icons;
pub mod interaction;
pub mod layout;
pub mod overlay;
pub mod rich;
pub mod snapshot;
mod state;
pub mod syntax;
pub mod text;
pub mod theme;
pub mod view;
pub mod virtual_scroll;
pub mod windows;

pub use animation::{
    ease, ease_cubic_bezier, gpui_animation, gpui_looping_animation, lerp, linear_progress,
    spring_settled, spring_value, transition_progress, MotionSpec, MotionSpeed,
};
pub use components::{
    fallback_roles, is_local_image_path, is_supported, render_node, supported_roles,
    ActionCallback, ActionEvent, DragCallback, DragDropEvent, FilesDroppedCallback,
    FilesDroppedEvent, RenderContext, RenderKind, TextChangeCallback, TextChangeEvent,
    ToastDismissCallback, ToastDismissEvent, ValueChangeCallback, ValueChangeEvent,
    SUPPORTED_ROLES,
};
pub use drag::{
    hit_test_drop_target, is_drag_source, is_drop_target_role, parent_and_index, DragState,
    DragStatus, DEFAULT_DRAG_THRESHOLD,
};
pub use files::{pick_files, FileDialogOptions, FileDialogResult};
pub use text::{FontKind, FontStack, Fonts, TypeScale, TypeSpec, Typography};
pub use theme::{
    Color, ColorScheme, Colors, Easing, Motion, Radii, ResolvedTheme, Shadow, ShadowLayer, Shadows,
    Spacing,
};
pub use view::{open_window, run, RenderOptions, TrelView};
pub use virtual_scroll::{
    node_virtual_config, ListAnchor, VirtualListModel, VirtualListState, VirtualNodeConfig,
    VirtualRenderStats, VirtualScrollOptions,
};
pub use windows::{
    open_window_configured, open_window_with_config, ManagedWindow, WindowConfig, WindowManager,
};
