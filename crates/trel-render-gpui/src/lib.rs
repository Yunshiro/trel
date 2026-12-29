//! `trel-render-gpui`: render Trel semantic trees in native windows with GPUI.
//!
//! This is the T0 native renderer milestone: a typed bridge from
//! [`trel_theme::Theme`] tokens to GPUI colors, typography, radii, spacing,
//! shadows and motion, plus dedicated renderers for the core role set and a
//! graceful generic fallback for the remaining roles.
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
//! # Limits of T0
//!
//! * Inputs are read-only: `TextInput`, `Textarea`, `Checkbox`, `Radio` and
//!   `Switch` render values and states but do not run a native text editor or
//!   local toggle state. Clicks report [`ActionEvent`]s to the host callback.
//! * `Image` renders an alt-text placeholder frame instead of fetching pixels;
//!   no URL in the semantic tree triggers network or file access.
//! * Icons are monochrome text glyphs; no SVG asset bundle is shipped.
//! * Only the roles listed in [`SUPPORTED_ROLES`] have dedicated renderers.
//!   Everything else uses the generic fallback container.
//! * GPUI 0.3.0 tracks the latest stable Rust (its dependency graph currently
//!   needs Rust 1.89), newer than the rest of the workspace's 1.85 MSRV.

pub mod components;
pub mod focus;
pub mod icons;
pub mod interaction;
pub mod layout;
pub mod overlay;
mod state;
pub mod text;
pub mod theme;
pub mod view;

pub use components::{
    fallback_roles, is_local_image_path, is_supported, render_node, supported_roles,
    ActionCallback, ActionEvent, RenderContext, RenderKind, TextChangeCallback, TextChangeEvent,
    SUPPORTED_ROLES,
};
pub use text::{FontKind, FontStack, Fonts, TypeScale, TypeSpec, Typography};
pub use theme::{
    Color, ColorScheme, Colors, Easing, Motion, Radii, ResolvedTheme, Shadow, ShadowLayer, Shadows,
    Spacing,
};
pub use view::{open_window, run, RenderOptions, TrelView};
