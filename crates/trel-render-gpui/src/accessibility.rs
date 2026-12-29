//! Cross-platform AccessKit tree projection for the native renderer.
//!
//! This module reuses the pure semantic-tree → AccessKit mapping implemented by
//! `trel-platform-windows::accessibility` (which is itself platform-independent
//! and compiles on every target). It does not require GPUI or a window, so it
//! can be unit-tested headlessly.
//!
//! # GPUI accessibility integration
//!
//! GPUI 0.3 has built-in AccessKit adapters on macOS, Windows and Linux
//! (`Window::is_a11y_active`, `window.on_a11y_action`,
//! `StatefulInteractiveElement::a11y_synthetic_children` /
//! `A11ySubtreeBuilder`). [`TrelView`](crate::TrelView) participates in that
//! tree: while accessibility is active, `render_view` publishes every visible
//! semantic node as a synthetic child of the root container (stable hashed
//! `NodeId`, mapped role, label/value/description/state, physical-pixel bounds
//! from the last frame) and registers `on_a11y_action` listeners that translate
//! AccessKit `Click` / `Focus` / `SetValue` requests back into
//! [`ActionEvent`](crate::ActionEvent)s for `RenderOptions::on_action`. Hosts
//! that build their own non-GPUI window (or tests) can still call
//! [`build_tree`] / [`build_tree_with_bounds`] directly; the older custom
//! `trel_platform_windows::UiaBridge` path is only needed for hosts not using
//! GPUI's own adapter.
//!
//! `build_tree_with_bounds` expects bounds `(x0, y0, x1, y1)` in **physical
//! pixels**; `TrelView::node_bounds` returns logical GPUI pixels, so multiply
//! by the window scale factor before passing them to the pure mapper.
//!
//! Transient pointer-only mirrors (`hovered`, `pressed`, `dragging`,
//! `drop_target`) are intentionally not projected, matching the shared mapping.

use std::collections::HashMap;

use accesskit::{Node as AccessKitNode, NodeId};
use trel_core::{Role, SemanticTree};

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

/// Stable AccessKit node id derived from a semantic node id for GPUI synthetic
/// children. Kept independent of GPUI's element-id hashing so it can be shared
/// between the synthetic tree and `Window::on_a11y_action` registration.
pub(crate) fn synthetic_node_id(trel_node_id: &str) -> NodeId {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in b"trel.a11y:".iter().chain(trel_node_id.as_bytes()) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if hash == 0 {
        NodeId(1)
    } else {
        NodeId(hash)
    }
}

/// One AccessKit action request candidate for a semantic node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SyntheticAction {
    pub node_id: String,
    pub role: Role,
    pub a11y_action: accesskit::Action,
    pub action: trel_core::Action,
    pub reads_value_data: bool,
}

/// Builds the flat list of GPUI synthetic children for `tree`.
///
/// `bounds` returns physical-pixel `(x0, y0, x1, y1)` for a semantic node id
/// (usually from the previous frame's painted anchor bounds).
pub(crate) fn synthetic_children<F>(
    tree: &SemanticTree,
    mut bounds: F,
) -> Vec<(NodeId, AccessKitNode)>
where
    F: FnMut(&str) -> Option<(f32, f32, f32, f32)>,
{
    tree.root
        .flatten()
        .into_iter()
        .filter(|(node, _)| !(node.id == tree.root.id && node.role == Role::Window))
        .map(|(node, _)| {
            let id = synthetic_node_id(&node.id);
            let node_data = trel_platform_windows::accessibility::semantic_node_to_accesskit(
                node,
                bounds(&node.id),
            );
            (id, node_data)
        })
        .collect()
}

/// Collects the GPUI `on_a11y_action` registrations for every semantic node.
pub(crate) fn synthetic_actions(tree: &SemanticTree) -> Vec<SyntheticAction> {
    let mut actions = Vec::new();
    for (node, _) in tree.root.flatten() {
        if node.actions.contains(&trel_core::Action::Click)
            || node.actions.contains(&trel_core::Action::Press)
        {
            let action = if node.actions.contains(&trel_core::Action::Click) {
                trel_core::Action::Click
            } else {
                trel_core::Action::Press
            };
            actions.push(SyntheticAction {
                node_id: node.id.clone(),
                role: node.role,
                a11y_action: accesskit::Action::Click,
                action,
                reads_value_data: false,
            });
        }
        if node.actions.contains(&trel_core::Action::Focus) {
            actions.push(SyntheticAction {
                node_id: node.id.clone(),
                role: node.role,
                a11y_action: accesskit::Action::Focus,
                action: trel_core::Action::Focus,
                reads_value_data: false,
            });
        }
        if node.actions.contains(&trel_core::Action::SetValue)
            || node.actions.contains(&trel_core::Action::SetText)
        {
            let action = if node.actions.contains(&trel_core::Action::SetValue) {
                trel_core::Action::SetValue
            } else {
                trel_core::Action::SetText
            };
            actions.push(SyntheticAction {
                node_id: node.id.clone(),
                role: node.role,
                a11y_action: accesskit::Action::SetValue,
                action,
                reads_value_data: true,
            });
        }
        if node.actions.contains(&trel_core::Action::ScrollIntoView) {
            actions.push(SyntheticAction {
                node_id: node.id.clone(),
                role: node.role,
                a11y_action: accesskit::Action::ScrollIntoView,
                action: trel_core::Action::ScrollIntoView,
                reads_value_data: false,
            });
        }
    }
    actions
}

/// Converts the previous frame's logical anchor bounds into the physical-pixel
/// map expected by [`synthetic_children`].
pub(crate) fn physical_bounds_map(
    anchors: &HashMap<String, gpui::Bounds<gpui::Pixels>>,
    scale_factor: f32,
) -> HashMap<String, (f32, f32, f32, f32)> {
    anchors
        .iter()
        .map(|(id, bounds)| {
            let x0 = bounds.origin.x.as_f32() * scale_factor;
            let y0 = bounds.origin.y.as_f32() * scale_factor;
            let x1 = (bounds.origin.x.as_f32() + bounds.size.width.as_f32()) * scale_factor;
            let y1 = (bounds.origin.y.as_f32() + bounds.size.height.as_f32()) * scale_factor;
            (id.clone(), (x0, y0, x1, y1))
        })
        .collect()
}

/// Builds the `ActionEvent` for an AccessKit action request.
pub(crate) fn action_event_for(
    spec: &SyntheticAction,
    data: Option<&accesskit::ActionData>,
) -> crate::ActionEvent {
    let arg = if spec.reads_value_data {
        match data {
            Some(accesskit::ActionData::Value(value)) => Some(value.to_string()),
            Some(accesskit::ActionData::NumericValue(value)) => Some(value.to_string()),
            _ => None,
        }
    } else {
        None
    };
    crate::ActionEvent {
        node_id: spec.node_id.clone(),
        role: spec.role,
        action: spec.action,
        arg,
    }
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

    #[test]
    fn synthetic_children_and_actions_cover_gpui_bridge() {
        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "Demo")
                .child(Node::new("save", Role::Button, "Save").action(Action::Click))
                .child(
                    Node::new("name", Role::TextInput, "Name")
                        .value("Ada")
                        .action(Action::SetText),
                ),
        );
        let children =
            synthetic_children(&tree, |id| (id == "save").then_some((1.0, 2.0, 30.0, 40.0)));
        // The root Window node is represented by the rendered container; the
        // button and input are published as synthetic leaves with stable ids.
        assert_eq!(children.len(), 2);
        let (button_id, button_node) = children
            .iter()
            .find(|(id, _)| *id == synthetic_node_id("save"))
            .expect("save synthetic node");
        assert!(*button_id == synthetic_node_id("save"));
        assert_eq!(button_node.role(), accesskit::Role::Button);
        assert_eq!(button_node.label(), Some("Save"));
        assert!(button_node.supports_action(accesskit::Action::Click));

        let specs = synthetic_actions(&tree);
        let click = specs
            .iter()
            .find(|spec| spec.node_id == "save" && spec.a11y_action == accesskit::Action::Click)
            .expect("click action listener");
        assert_eq!(click.action, Action::Click);
        let event = action_event_for(click, None);
        assert_eq!(event.action, Action::Click);
        assert_eq!(event.arg, None);

        let set_text = specs
            .iter()
            .find(|spec| spec.node_id == "name" && spec.a11y_action == accesskit::Action::SetValue)
            .expect("set value listener");
        assert_eq!(set_text.action, Action::SetText);
        let data = accesskit::ActionData::Value("Grace".into());
        let event = action_event_for(set_text, Some(&data));
        assert_eq!(event.action, Action::SetText);
        assert_eq!(event.arg.as_deref(), Some("Grace"));
    }
}
