//! Native GPUI component renderers and role dispatch.
//!
//! [`dispatch`] owns the public role-to-renderer support matrix; `render`
//! turns semantic nodes into GPUI elements using the resolved theme.

pub mod dispatch;
mod render;

pub use dispatch::{fallback_roles, is_supported, supported_roles, RenderKind, SUPPORTED_ROLES};
pub use render::{render_node, ActionCallback, ActionEvent, RenderContext};
