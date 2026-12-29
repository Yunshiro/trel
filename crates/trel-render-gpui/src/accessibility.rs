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

use std::collections::{HashMap, HashSet};

use accesskit::{Node as AccessKitNode, NodeId};
use trel_core::{Node, Role, SemanticTree};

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

/// GPUI synthetic subtree for a semantic tree.
///
/// `nodes` contains one AccessKit leaf per emitted semantic node, with each
/// node's `children` linked to its semantic children's synthetic ids.
/// `top_level` lists the synthetic ids that become direct children of the
/// rendered root container (the semantic `Window` root itself is represented
/// by that container and is not emitted as a synthetic node).
#[derive(Clone, Debug, Default)]
pub(crate) struct SyntheticSubtree {
    pub top_level: Vec<NodeId>,
    pub nodes: Vec<(NodeId, AccessKitNode)>,
}

/// Builds the hierarchical GPUI synthetic subtree for `tree`.
///
/// `bounds` returns physical-pixel `(x0, y0, x1, y1)` for a semantic node id
/// (usually from the previous frame's painted anchor bounds). A `Window` root
/// maps to the rendered root container and is omitted as a synthetic node; a
/// non-`Window` root is emitted normally as the sole top-level synthetic node.
pub(crate) fn synthetic_subtree<F>(tree: &SemanticTree, mut bounds: F) -> SyntheticSubtree
where
    F: FnMut(&str) -> Option<(f32, f32, f32, f32)>,
{
    let root_is_window = tree.root.role == Role::Window;
    let mut entries: Vec<(&Node, NodeId)> = Vec::new();
    let mut seen_ids: HashSet<NodeId> = HashSet::new();
    for (node, _) in tree.root.flatten() {
        if root_is_window && std::ptr::eq(node, &tree.root) {
            continue;
        }
        let id = synthetic_node_id(&node.id);
        if seen_ids.insert(id) {
            entries.push((node, id));
        }
    }
    let id_by_trel: HashMap<&str, NodeId> = entries
        .iter()
        .map(|(node, id)| (node.id.as_str(), *id))
        .collect();
    let mut nodes = Vec::with_capacity(entries.len());
    for (node, id) in &entries {
        let mut node_data = trel_platform_windows::accessibility::semantic_node_to_accesskit(
            node,
            bounds(&node.id),
        );
        let mut child_ids = Vec::new();
        let mut seen_children = HashSet::new();
        for child in &node.children {
            if let Some(child_id) = id_by_trel.get(child.id.as_str()).copied() {
                if child_id != *id && seen_children.insert(child_id) {
                    child_ids.push(child_id);
                }
            }
        }
        node_data.set_children(child_ids);
        nodes.push((*id, node_data));
    }

    let mut seen_top_level = HashSet::new();
    let top_level = if root_is_window {
        tree.root
            .children
            .iter()
            .filter_map(|child| id_by_trel.get(child.id.as_str()).copied())
            .filter(|id| seen_ids.contains(id) && seen_top_level.insert(*id))
            .collect()
    } else {
        let root_id = synthetic_node_id(&tree.root.id);
        if seen_ids.contains(&root_id) {
            vec![root_id]
        } else {
            Vec::new()
        }
    };
    SyntheticSubtree { top_level, nodes }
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
/// map expected by [`synthetic_subtree`].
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

    fn find_node(nodes: &[(NodeId, AccessKitNode)], id: NodeId) -> &AccessKitNode {
        nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .map(|(_, node)| node)
            .unwrap_or_else(|| panic!("missing synthetic node {id:?}"))
    }

    #[test]
    fn synthetic_subtree_preserves_hierarchy_under_window_root() {
        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "Demo").child(
                Node::new("screen", Role::Screen, "Main")
                    .child(Node::new("title", Role::Heading, "Title"))
                    .child(Node::new("save", Role::Button, "Save").action(Action::Click))
                    .child(
                        Node::new("name", Role::TextInput, "Name")
                            .value("Ada")
                            .action(Action::SetText),
                    ),
            ),
        );
        let subtree =
            synthetic_subtree(&tree, |id| (id == "save").then_some((1.0, 2.0, 30.0, 40.0)));
        // The root Window node maps to the rendered container and is omitted;
        // only its direct semantic child is top-level.
        assert_eq!(subtree.nodes.len(), 4);
        assert_eq!(subtree.top_level, vec![synthetic_node_id("screen")]);
        let screen_id = synthetic_node_id("screen");
        let title_id = synthetic_node_id("title");
        let save_id = synthetic_node_id("save");
        let name_id = synthetic_node_id("name");

        let screen = find_node(&subtree.nodes, screen_id);
        assert_eq!(screen.role(), accesskit::Role::Pane);
        assert_eq!(screen.children(), &[title_id, save_id, name_id]);
        assert!(find_node(&subtree.nodes, title_id).children().is_empty());
        let save = find_node(&subtree.nodes, save_id);
        assert_eq!(save.role(), accesskit::Role::Button);
        assert_eq!(save.label(), Some("Save"));
        assert!(save.supports_action(accesskit::Action::Click));
        let bounds = save.bounds().expect("save bounds");
        assert_eq!(bounds.y1, 40.0);
        assert!(find_node(&subtree.nodes, name_id).children().is_empty());
        // No emitted node is the omitted Window root.
        assert!(subtree
            .nodes
            .iter()
            .all(|(id, _)| *id != synthetic_node_id("app")));
    }

    #[test]
    fn synthetic_subtree_emits_non_window_root_as_top_level() {
        let tree = SemanticTree::new(
            Node::new("screen", Role::Screen, "Main")
                .child(Node::new("title", Role::Heading, "Title"))
                .child(Node::new("save", Role::Button, "Save").action(Action::Click)),
        );
        let subtree = synthetic_subtree(&tree, |_| None);
        let root_id = synthetic_node_id("screen");
        assert_eq!(subtree.nodes.len(), 3);
        assert_eq!(subtree.top_level, vec![root_id]);
        assert_eq!(
            find_node(&subtree.nodes, root_id).children(),
            &[synthetic_node_id("title"), synthetic_node_id("save")]
        );
        assert!(subtree
            .nodes
            .iter()
            .any(|(id, _)| *id == synthetic_node_id("save")));
    }

    #[test]
    fn synthetic_subtree_references_are_valid_unique_and_deterministic() {
        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "Demo")
                .child(Node::new("a", Role::Screen, "A"))
                .child(Node::new("b", Role::Button, "B").child(Node::new("c", Role::Text, "C"))),
        );
        let first = synthetic_subtree(&tree, |_| None);
        let second = synthetic_subtree(&tree, |_| None);
        assert_eq!(first.top_level, second.top_level);
        assert_eq!(
            first
                .nodes
                .iter()
                .map(|(id, node)| (*id, node.role(), node.children().to_vec()))
                .collect::<Vec<_>>(),
            second
                .nodes
                .iter()
                .map(|(id, node)| (*id, node.role(), node.children().to_vec()))
                .collect::<Vec<_>>()
        );
        assert_eq!(synthetic_node_id("a"), synthetic_node_id("a"));
        assert_ne!(synthetic_node_id("a"), synthetic_node_id("b"));

        let all_ids: HashSet<NodeId> = first.nodes.iter().map(|(id, _)| *id).collect();
        assert_eq!(all_ids.len(), first.nodes.len());
        assert!(first.top_level.iter().all(|id| all_ids.contains(id)));
        let mut seen_top = HashSet::new();
        assert!(first.top_level.iter().all(|id| seen_top.insert(*id)));
        for (_, node) in &first.nodes {
            let children = node.children();
            let unique: HashSet<NodeId> = children.iter().copied().collect();
            assert_eq!(unique.len(), children.len(), "duplicate child reference");
            assert!(children.iter().all(|child| all_ids.contains(child)));
        }
    }

    #[test]
    fn synthetic_actions_map_to_action_events() {
        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "Demo")
                .child(Node::new("save", Role::Button, "Save").action(Action::Click))
                .child(
                    Node::new("name", Role::TextInput, "Name")
                        .value("Ada")
                        .action(Action::SetText),
                ),
        );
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
