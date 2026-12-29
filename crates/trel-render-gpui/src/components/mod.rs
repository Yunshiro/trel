//! Native GPUI component renderers and role dispatch.
//!
//! [`dispatch`] owns the public role-to-renderer support matrix; `render`
//! turns semantic nodes into GPUI elements using the resolved theme.

pub mod dispatch;
mod render;
pub(crate) mod stateful;
pub(crate) mod stateful_editor;

use std::rc::Rc;

pub use dispatch::{fallback_roles, is_supported, supported_roles, RenderKind, SUPPORTED_ROLES};
pub use render::{render_node, ActionCallback, ActionEvent, RenderContext};
pub use stateful::is_local_image_path;

/// Host callback invoked whenever an editable input's draft text changes.
///
/// The renderer never mutates the semantic tree: the host receives the new
/// text, applies it to its model and calls [`crate::TrelView::set_tree`].
pub type TextChangeCallback = Rc<dyn Fn(TextChangeEvent)>;

/// Text change reported by a native editable `TextInput` or `Textarea`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChangeEvent {
    pub node_id: String,
    pub text: String,
    /// True while an IME composition (preedit) is in progress.
    pub composing: bool,
}
