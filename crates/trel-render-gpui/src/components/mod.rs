//! Native GPUI component renderers and role dispatch.
//!
//! [`dispatch`] owns the public role-to-renderer support matrix; `render`
//! turns semantic nodes into GPUI elements using the resolved theme.

pub mod dispatch;
pub(crate) mod extra;
pub(crate) mod more;
pub(crate) mod render;
pub(crate) mod stateful;
pub(crate) mod stateful_editor;
pub(crate) mod stateful_extra;
pub(crate) mod stateful_more;
pub(crate) mod style;

use std::path::PathBuf;
use std::rc::Rc;

use trel_core::Role;

pub use crate::drag::DragDropEvent;
pub use dispatch::{fallback_roles, is_supported, supported_roles, RenderKind, SUPPORTED_ROLES};
pub use render::{render_node, ActionCallback, ActionEvent, RenderContext};
pub use stateful::is_local_image_path;

/// Host callback invoked whenever an editable input's draft text changes.
///
/// The renderer never mutates the semantic tree: the host receives the new
/// text, applies it to its model and calls [`crate::TrelView::set_tree`].
pub type TextChangeCallback = Rc<dyn Fn(TextChangeEvent)>;

/// Text change reported by a native editable `TextInput`, `Textarea` or `Search`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChangeEvent {
    pub node_id: String,
    pub text: String,
    /// True while an IME composition (preedit) is in progress.
    pub composing: bool,
}

/// Host callback invoked when a value-bearing native control changes value
/// (slider drag, pagination, date picker, ...).
pub type ValueChangeCallback = Rc<dyn Fn(ValueChangeEvent)>;

/// Value change reported by a native control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueChangeEvent {
    pub node_id: String,
    pub role: Role,
    pub value: String,
}

/// Host callback invoked when a drag operation finishes over a valid target.
pub type DragCallback = Rc<dyn Fn(DragDropEvent)>;

/// Host callback receiving structured `trel_core::HostEvent` values forwarded by
/// the renderer (currently completed drags as `HostEvent::Drag { phase: Drop }`).
pub type HostEventCallback = Rc<dyn Fn(trel_core::HostEvent)>;

/// Host callback invoked when a locally timed toast expires.
pub type ToastDismissCallback = Rc<dyn Fn(ToastDismissEvent)>;

/// Toast auto-dismiss notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastDismissEvent {
    pub node_id: String,
}

/// Host callback invoked when OS files are dropped onto the window.
pub type FilesDroppedCallback = Rc<dyn Fn(FilesDroppedEvent)>;

/// External file-drop payload (paths dropped onto the window).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilesDroppedEvent {
    pub paths: Vec<PathBuf>,
}
