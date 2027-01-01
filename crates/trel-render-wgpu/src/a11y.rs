//! AccessKit projection for the wgpu renderer.
//!
//! The pure semantic-tree → AccessKit mapping lives in
//! `trel-platform-windows::accessibility` and is shared with the GPUI
//! renderer. This module adapts it to wgpu layout bounds and provides the
//! stable node-id and action helpers used by the winit/AccessKit adapter.

use std::collections::HashMap;

use accesskit::{NodeId, TreeUpdate};
use trel_core::{Action, Node, SemanticTree};

use crate::layout::LayoutResult;

pub use trel_platform_windows::accessibility::{map_action, map_role};

/// AccessKit projection using stable semantic-hash node ids.
///
/// The shared `trel-platform-windows` mapper assigns deterministic pre-order
/// ids; we remap them to the FNV-1a ids from [`node_id_for`] so inserting a node
/// earlier in the tree does not renumber unrelated nodes and both native
/// renderers agree on accessibility identity.
#[derive(Clone, Debug)]
pub struct AccessibilityTree {
    pub update: TreeUpdate,
    id_to_node: HashMap<u64, String>,
    trel_to_id: HashMap<String, NodeId>,
}

impl AccessibilityTree {
    /// Looks up the semantic node id for an AccessKit node id.
    pub fn node_id(&self, id: NodeId) -> Option<&str> {
        self.id_to_node.get(&id.0).map(String::as_str)
    }

    /// Looks up the AccessKit node id assigned to a semantic node id.
    pub fn accesskit_node_id(&self, trel_node_id: &str) -> Option<NodeId> {
        self.trel_to_id.get(trel_node_id).copied()
    }

    /// Returns the AccessKit root node id.
    pub fn root(&self) -> NodeId {
        self.update
            .tree
            .as_ref()
            .map_or(NodeId(1), |tree| tree.root)
    }

    /// Returns the focused AccessKit node id.
    pub fn focused(&self) -> NodeId {
        self.update.focus
    }
}

fn remap_tree(
    shared: trel_platform_windows::accessibility::AccessibilityTree,
) -> AccessibilityTree {
    let mut update = shared.update.clone();
    let mut id_map: HashMap<NodeId, NodeId> = HashMap::new();
    let mut id_to_node = HashMap::new();
    let mut trel_to_id = HashMap::new();
    for (old_id, _) in &update.nodes {
        if let Some(semantic_id) = shared.node_id(*old_id) {
            let new_id = node_id_for(semantic_id);
            id_map.insert(*old_id, new_id);
            id_to_node.insert(new_id.0, semantic_id.to_string());
            trel_to_id.insert(semantic_id.to_string(), new_id);
        }
    }
    for (old_id, node) in &mut update.nodes {
        if let Some(new_id) = id_map.get(old_id).copied() {
            *old_id = new_id;
        }
        let children: Vec<NodeId> = node
            .children()
            .iter()
            .map(|child| id_map.get(child).copied().unwrap_or(*child))
            .collect();
        node.set_children(children);
    }
    update.focus = id_map.get(&update.focus).copied().unwrap_or(update.focus);
    if let Some(tree) = update.tree.as_mut() {
        if let Some(new_root) = id_map.get(&tree.root).copied() {
            tree.root = new_root;
        }
    }
    AccessibilityTree {
        update,
        id_to_node,
        trel_to_id,
    }
}

/// Builds an AccessKit tree update for `tree` without node bounds.
pub fn build_tree(tree: &SemanticTree) -> AccessibilityTree {
    remap_tree(trel_platform_windows::accessibility::map_semantic_tree(
        tree,
    ))
}

/// Builds an AccessKit tree update for `tree`, querying optional node bounds
/// `(x0, y0, x1, y1)` in physical pixels by semantic node id.
pub fn build_tree_with_bounds<F>(tree: &SemanticTree, bounds: F) -> AccessibilityTree
where
    F: FnMut(&str) -> Option<(f32, f32, f32, f32)>,
{
    remap_tree(trel_platform_windows::accessibility::map_semantic_tree_with_bounds(tree, bounds))
}

/// Returns a bounds lookup closure over `layout`, scaling logical layout
/// rectangles into physical pixels by `scale_factor`.
pub fn bounds_from_layout(
    layout: &LayoutResult,
    scale_factor: f32,
) -> impl FnMut(&str) -> Option<(f32, f32, f32, f32)> + '_ {
    move |node_id: &str| {
        let layout_box = layout.boxes.get(node_id)?;
        let rect = layout_box.rect;
        Some((
            rect.x * scale_factor,
            rect.y * scale_factor,
            rect.right() * scale_factor,
            rect.bottom() * scale_factor,
        ))
    }
}

/// Returns a bounds lookup closure over `layout` that accounts for ancestor
/// scroll offsets and clipping, scaling logical rectangles into physical
/// pixels by `scale_factor`.
pub fn bounds_from_layout_for_tree<'a>(
    tree: &SemanticTree,
    layout: &'a LayoutResult,
    scale_factor: f32,
) -> impl FnMut(&str) -> Option<(f32, f32, f32, f32)> + 'a {
    let mut parents: HashMap<String, String> = HashMap::new();
    let mut roles: HashMap<String, trel_core::Role> = HashMap::new();
    fn collect(
        node: &Node,
        parent: Option<&str>,
        parents: &mut HashMap<String, String>,
        roles: &mut HashMap<String, trel_core::Role>,
    ) {
        roles.insert(node.id.clone(), node.role);
        for child in &node.children {
            if let Some(parent) = parent {
                parents.insert(child.id.clone(), parent.to_string());
            }
            collect(child, Some(child.id.as_str()), parents, roles);
        }
    }
    collect(&tree.root, None, &mut parents, &mut roles);

    move |node_id: &str| {
        let layout_box = layout.boxes.get(node_id)?;
        let self_role = roles.get(node_id).copied();
        let mut scroll_x = 0.0f32;
        let mut scroll_y = 0.0f32;
        if !self_role.is_some_and(crate::overlay::is_overlay_role) {
            let mut current = parents.get(node_id).map(String::as_str);
            let mut guard = 0;
            while let Some(parent_id) = current {
                if roles
                    .get(parent_id)
                    .copied()
                    .is_some_and(crate::overlay::is_overlay_role)
                {
                    break;
                }
                if let Some(parent_box) = layout.boxes.get(parent_id) {
                    scroll_x += parent_box.scroll_offset.x;
                    scroll_y += parent_box.scroll_offset.y;
                }
                current = parents.get(parent_id).map(String::as_str);
                guard += 1;
                if guard > 256 {
                    break;
                }
            }
        }
        let rect = layout_box.rect.translate(-scroll_x, -scroll_y);
        let rect = match layout_box.clip {
            Some(clip) => rect.intersect(clip)?,
            None => rect,
        };
        if rect.is_empty() {
            return None;
        }
        Some((
            rect.x * scale_factor,
            rect.y * scale_factor,
            rect.right() * scale_factor,
            rect.bottom() * scale_factor,
        ))
    }
}

/// Stable AccessKit node id derived from a semantic node id.
///
/// Uses the same FNV-1a hash and domain prefix as the GPUI renderer so the two
/// native backends assign identical ids for the same semantic node.
pub fn node_id_for(semantic_id: &str) -> NodeId {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in b"trel.a11y:".iter().chain(semantic_id.as_bytes()) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if hash == 0 {
        NodeId(1)
    } else {
        NodeId(hash)
    }
}

/// Maps an AccessKit action request to the matching declared Trel action on
/// `node`, if the node is enabled and actually declares that action.
pub fn action_for_a11y(node: &Node, action: accesskit::Action) -> Option<Action> {
    if !node.state.enabled {
        return None;
    }
    match action {
        accesskit::Action::Click => {
            for candidate in [Action::Click, Action::Press, Action::Select] {
                if node.actions.contains(&candidate) {
                    return Some(candidate);
                }
            }
            None
        }
        accesskit::Action::Focus => node
            .actions
            .contains(&Action::Focus)
            .then_some(Action::Focus),
        accesskit::Action::SetValue => {
            for candidate in [Action::SetValue, Action::SetText] {
                if node.actions.contains(&candidate) {
                    return Some(candidate);
                }
            }
            None
        }
        accesskit::Action::ScrollIntoView => node
            .actions
            .contains(&Action::ScrollIntoView)
            .then_some(Action::ScrollIntoView),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::Node as AccessKitNode;
    use trel_core::{NodeState, Role};

    fn mapped_node<'a>(mapped: &'a AccessibilityTree, trel_id: &str) -> &'a AccessKitNode {
        let id = mapped
            .accesskit_node_id(trel_id)
            .unwrap_or_else(|| panic!("missing node {trel_id}"));
        mapped
            .update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .map(|(_, node)| node)
            .expect("node in update")
    }

    #[test]
    fn build_tree_projects_roles_actions_values_and_state() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("text", Role::Text, "Hello"))
                .child(
                    Node::new("save", Role::Button, "Save")
                        .action(Action::Click)
                        .action(Action::Focus)
                        .with_state(NodeState {
                            focused: true,
                            ..NodeState::default()
                        }),
                )
                .child(
                    Node::new("name", Role::TextInput, "Name")
                        .value("Ada")
                        .action(Action::SetText),
                )
                .child(
                    Node::new("disabled", Role::Button, "Disabled")
                        .action(Action::Click)
                        .enabled(false),
                ),
        );

        let mapped = build_tree(&tree);
        assert_eq!(mapped.root(), mapped.accesskit_node_id("root").unwrap());
        assert_eq!(mapped.focused(), mapped.accesskit_node_id("save").unwrap());
        let tree_meta = mapped.update.tree.as_ref().expect("tree metadata");
        assert_eq!(tree_meta.root, mapped.root());
        assert_eq!(tree_meta.toolkit_name.as_deref(), Some("Trel"));
        assert!(tree_meta.toolkit_version.is_some());

        let save = mapped_node(&mapped, "save");
        assert_eq!(save.role(), accesskit::Role::Button);
        assert_eq!(save.label(), Some("Save"));
        assert!(save.supports_action(accesskit::Action::Click));
        assert!(save.supports_action(accesskit::Action::Focus));

        let name = mapped_node(&mapped, "name");
        assert_eq!(name.role(), accesskit::Role::TextInput);
        assert_eq!(name.value(), Some("Ada"));
        assert!(name.supports_action(accesskit::Action::SetValue));

        let disabled = mapped_node(&mapped, "disabled");
        assert!(disabled.is_disabled());
        assert!(disabled.supports_action(accesskit::Action::Click));

        assert_eq!(map_role(Role::TextInput), accesskit::Role::TextInput);
        assert_eq!(map_role(Role::Scroll), accesskit::Role::ScrollView);
        assert_eq!(map_action(Action::Click), Some(accesskit::Action::Click));
        assert_eq!(map_action(Action::Hover), None);
    }

    #[test]
    fn bounds_are_scaled_to_physical_pixels() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("save", Role::Button, "Save").action(Action::Click)),
        );
        let mapped = build_tree_with_bounds(&tree, |id| {
            (id == "save").then_some((10.0, 20.0, 100.0, 44.0))
        });
        let bounds = mapped_node(&mapped, "save")
            .bounds()
            .expect("bounds projected");
        assert_eq!(bounds.x0, 10.0);
        assert_eq!(bounds.y0, 20.0);
        assert_eq!(bounds.x1, 100.0);
        assert_eq!(bounds.y1, 44.0);
        assert!(mapped_node(&mapped, "root").bounds().is_none());
    }

    #[test]
    fn node_id_for_is_stable_and_unique() {
        let first = node_id_for("window/button");
        assert_eq!(first, node_id_for("window/button"));
        assert_ne!(first, node_id_for("window/other"));
        assert_ne!(first, NodeId(0));
        assert_ne!(node_id_for(""), NodeId(1));
    }

    #[test]
    fn bounds_from_layout_converts_logical_rect_to_physical_pixels() {
        use crate::layout::{LayoutBox, LayoutResult};
        use crate::types::{Point, Rect, Size};
        use std::collections::HashMap;

        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("save", Role::Button, "Save").action(Action::Click)),
        );
        let layout = LayoutResult {
            viewport: Size::new(320.0, 200.0),
            boxes: HashMap::from([
                (
                    "root".to_string(),
                    LayoutBox {
                        rect: Rect::new(0.0, 0.0, 320.0, 200.0),
                        content_rect: Rect::new(0.0, 0.0, 320.0, 200.0),
                        clip: None,
                        scroll_offset: Point::ZERO,
                    },
                ),
                (
                    "save".to_string(),
                    LayoutBox {
                        rect: Rect::new(10.0, 20.0, 90.0, 24.0),
                        content_rect: Rect::new(10.0, 20.0, 90.0, 24.0),
                        clip: Some(Rect::new(0.0, 0.0, 200.0, 100.0)),
                        scroll_offset: Point::ZERO,
                    },
                ),
            ]),
            order: vec!["root".into(), "save".into()],
            stats: Default::default(),
            virtual_metrics: Default::default(),
        };
        let mapped = build_tree_with_bounds(&tree, bounds_from_layout(&layout, 2.0));
        let bounds = mapped_node(&mapped, "save")
            .bounds()
            .expect("layout bounds projected");
        assert_eq!(bounds.x0, 20.0);
        assert_eq!(bounds.y0, 40.0);
        assert_eq!(bounds.x1, 200.0);
        assert_eq!(bounds.y1, 88.0);
        let root_bounds = mapped_node(&mapped, "root").bounds().expect("root bounds");
        assert_eq!(root_bounds.x1, 640.0);
        assert_eq!(root_bounds.y1, 400.0);
    }

    #[test]
    fn bounds_from_layout_for_tree_applies_scroll_and_clip() {
        use crate::layout::{LayoutBox, LayoutResult};
        use crate::types::{Point, Rect, Size};
        use std::collections::HashMap;

        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("scroll", Role::Scroll, "List")
                    .child(Node::new("visible", Role::Button, "Visible").action(Action::Click))
                    .child(Node::new("partial", Role::Button, "Partial").action(Action::Click))
                    .child(Node::new("hidden", Role::Button, "Hidden").action(Action::Click)),
            ),
        );
        let scroll_clip = Rect::new(0.0, 0.0, 100.0, 100.0);
        let make_box = |rect: Rect, clip: Option<Rect>, scroll_offset: Point| LayoutBox {
            rect,
            content_rect: rect,
            clip,
            scroll_offset,
        };
        let layout = LayoutResult {
            viewport: Size::new(200.0, 200.0),
            boxes: HashMap::from([
                (
                    "root".to_string(),
                    make_box(Rect::new(0.0, 0.0, 200.0, 200.0), None, Point::ZERO),
                ),
                (
                    "scroll".to_string(),
                    make_box(scroll_clip, None, Point::new(0.0, 40.0)),
                ),
                (
                    "visible".to_string(),
                    make_box(
                        Rect::new(10.0, 60.0, 50.0, 20.0),
                        Some(scroll_clip),
                        Point::ZERO,
                    ),
                ),
                (
                    "partial".to_string(),
                    make_box(
                        Rect::new(10.0, 130.0, 50.0, 20.0),
                        Some(scroll_clip),
                        Point::ZERO,
                    ),
                ),
                (
                    "hidden".to_string(),
                    make_box(
                        Rect::new(10.0, 150.0, 50.0, 20.0),
                        Some(scroll_clip),
                        Point::ZERO,
                    ),
                ),
            ]),
            order: vec![
                "root".into(),
                "scroll".into(),
                "visible".into(),
                "partial".into(),
                "hidden".into(),
            ],
            stats: Default::default(),
            virtual_metrics: Default::default(),
        };
        let mapped =
            build_tree_with_bounds(&tree, bounds_from_layout_for_tree(&tree, &layout, 2.0));

        let visible = mapped_node(&mapped, "visible")
            .bounds()
            .expect("visible bounds");
        assert_eq!(visible.x0, 20.0);
        assert_eq!(visible.y0, 40.0);
        assert_eq!(visible.x1, 120.0);
        assert_eq!(visible.y1, 80.0);

        let partial = mapped_node(&mapped, "partial")
            .bounds()
            .expect("partial bounds");
        assert_eq!(partial.y0, 180.0);
        assert_eq!(partial.y1, 200.0);

        assert!(mapped_node(&mapped, "hidden").bounds().is_none());
    }

    #[test]
    fn a11y_actions_map_to_declared_semantic_actions() {
        let button = Node::new("save", Role::Button, "Save").action(Action::Press);
        assert_eq!(
            action_for_a11y(&button, accesskit::Action::Click),
            Some(Action::Press)
        );
        assert_eq!(action_for_a11y(&button, accesskit::Action::Focus), None);

        let click_and_press = Node::new("save", Role::Button, "Save")
            .action(Action::Press)
            .action(Action::Click);
        assert_eq!(
            action_for_a11y(&click_and_press, accesskit::Action::Click),
            Some(Action::Click)
        );

        let input = Node::new("name", Role::TextInput, "Name")
            .value("Ada")
            .action(Action::SetText);
        assert_eq!(
            action_for_a11y(&input, accesskit::Action::SetValue),
            Some(Action::SetText)
        );
        assert_eq!(action_for_a11y(&input, accesskit::Action::Focus), None);

        let focusable = Node::new("link", Role::Button, "Link")
            .action(Action::Focus)
            .action(Action::ScrollIntoView);
        assert_eq!(
            action_for_a11y(&focusable, accesskit::Action::Focus),
            Some(Action::Focus)
        );
        assert_eq!(
            action_for_a11y(&focusable, accesskit::Action::ScrollIntoView),
            Some(Action::ScrollIntoView)
        );

        let disabled = Node::new("disabled", Role::Button, "Disabled")
            .action(Action::Click)
            .enabled(false);
        assert_eq!(action_for_a11y(&disabled, accesskit::Action::Click), None);
    }
}
