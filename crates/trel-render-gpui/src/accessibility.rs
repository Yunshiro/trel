//! Cross-platform AccessKit tree projection for the native renderer.
//!
//! This module reuses the pure semantic-tree → AccessKit mapping implemented by
//! `trel-platform-windows::accessibility` (which is itself platform-independent
//! and compiles on every target). It does not require GPUI or a window, so it
//! can be unit-tested headlessly.
//!
//! # Wiring a native accessibility adapter
//!
//! 1. On each rendered frame, call [`build_tree_with_bounds`] with the current
//!    [`SemanticTree`] and a closure returning window-relative bounds
//!    `(x0, y0, x1, y1)` in **physical pixels** for a semantic node id.
//!    `TrelView::node_bounds` returns logical GPUI pixels, so multiply by the
//!    window scale factor (for example `window.scale_factor()`) on HiDPI
//!    displays before passing bounds to the mapper.
//! 2. On Windows, create `trel_platform_windows::UiaBridge::new(hwnd, focused,
//!    tree, handler)` with the returned [`AccessibilityTree`], which drives
//!    `accesskit_windows::Adapter` (WM_GETOBJECT / UIA provider). Later frames
//!    call `UiaBridge::update(tree)`, `UiaBridge::update_focus(bool)` and
//!    `UiaBridge::handle_wm_getobject(...)`; the action handler receives
//!    `UiaActionRequest { node_id, action, data }` to map back into host
//!    `ActionEvent`/`on_action`.
//! 3. GPUI 0.3 does not expose an AccessKit adapter hook on the window itself,
//!    so hosts that want OS accessibility on Windows own the UiaBridge lifecycle
//!    and update calls; macOS/Linux accessibility is not bridged yet.
//!
//! Transient pointer-only mirrors (`hovered`, `pressed`, `dragging`,
//! `drop_target`) are intentionally not projected, matching the shared mapping.

use trel_core::SemanticTree;

pub use trel_platform_windows::accessibility::{map_action, map_role, AccessibilityTree};

/// Builds an AccessKit tree update for `tree` without node bounds.
pub fn build_tree(tree: &SemanticTree) -> AccessibilityTree {
    trel_platform_windows::accessibility::map_semantic_tree(tree)
}

/// Builds an AccessKit tree update for `tree`, querying optional node bounds
/// `(x0, y0, x1, y1)` in physical pixels by semantic node id.
pub fn build_tree_with_bounds<F>(tree: &SemanticTree, bounds: F) -> AccessibilityTree
where
    F: FnMut(&str) -> Option<(f32, f32, f32, f32)>,
{
    trel_platform_windows::accessibility::map_semantic_tree_with_bounds(tree, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{Action, Node, NodeState, Role};

    #[test]
    fn build_tree_projects_roles_state_actions_and_bounds() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("text", Role::Text, "Hello"))
                .child(
                    Node::new("save", Role::Button, "Save")
                        .action(Action::Click)
                        .with_state(NodeState {
                            focused: true,
                            ..NodeState::default()
                        }),
                ),
        );
        let mapped = build_tree(&tree);
        assert_eq!(mapped.root(), mapped.accesskit_node_id("root").unwrap());
        assert_eq!(mapped.focused(), mapped.accesskit_node_id("save").unwrap());
        assert_eq!(map_role(Role::TextInput), accesskit::Role::TextInput);
        assert_eq!(map_action(Action::Click), Some(accesskit::Action::Click));
        assert_eq!(map_action(Action::Hover), None);

        let with_bounds = build_tree_with_bounds(&tree, |id| {
            (id == "save").then_some((10.0, 20.0, 100.0, 44.0))
        });
        let id = with_bounds.accesskit_node_id("save").unwrap();
        let node = with_bounds
            .update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .map(|(_, node)| node)
            .unwrap();
        let bounds = node.bounds().expect("bounds projected");
        assert_eq!(bounds.x0, 10.0);
        assert_eq!(bounds.y1, 44.0);
    }
}
