//! Pure `trel-core` semantic tree → AccessKit node mapping.
//!
//! This mapping is platform-independent so it can be tested and reused on any
//! target. On Windows [`crate::UiaBridge`] feeds the resulting
//! [`AccessibilityTree`] into `accesskit_windows::Adapter` for UI Automation.
//!
//! Every semantic node receives a deterministic pre-order AccessKit `NodeId`
//! starting at 1. Roles map to the closest ARIA/AccessKit role, declared
//! semantic actions map to AccessKit actions, and `NodeState` fields map to
//! AccessKit state properties. Transient pointer-only states (`hovered`,
//! `pressed`, `dragging`, `drop_target`) are intentionally not projected.

use accesskit::{
    Action as AccessKitAction, Invalid, Live, Node as AccessKitNode, NodeId, Rect,
    Role as AccessKitRole, Toggled, Tree, TreeId, TreeUpdate,
};
use std::collections::HashMap;
use trel_core::{Action, Node, Role, SemanticTree};

/// Result of mapping a [`SemanticTree`] to an AccessKit tree update.
#[derive(Clone, Debug)]
pub struct AccessibilityTree {
    /// The AccessKit update containing every node, the tree root metadata and
    /// the focused node.
    pub update: TreeUpdate,
    pub(crate) id_to_node: HashMap<u64, String>,
    pub(crate) trel_to_id: HashMap<String, NodeId>,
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

/// Maps a Trel semantic [`Role`] to an AccessKit role.
pub fn map_role(role: Role) -> AccessKitRole {
    match role {
        Role::Window => AccessKitRole::Window,
        Role::Screen => AccessKitRole::Pane,
        Role::Toolbar => AccessKitRole::Toolbar,
        Role::Heading => AccessKitRole::Heading,
        Role::Text => AccessKitRole::Label,
        Role::Button | Role::IconButton => AccessKitRole::Button,
        Role::TextInput => AccessKitRole::TextInput,
        Role::Textarea => AccessKitRole::MultilineTextInput,
        Role::Combobox => AccessKitRole::ComboBox,
        Role::Checkbox => AccessKitRole::CheckBox,
        Role::Radio => AccessKitRole::RadioButton,
        Role::Switch => AccessKitRole::Switch,
        Role::Table => AccessKitRole::Table,
        Role::ColumnHeader => AccessKitRole::ColumnHeader,
        Role::Row => AccessKitRole::Row,
        Role::Cell => AccessKitRole::Cell,
        Role::Tag => AccessKitRole::Label,
        Role::Avatar => AccessKitRole::Image,
        Role::Progress | Role::Spinner | Role::LoadingOverlay | Role::RefreshIndicator => {
            AccessKitRole::ProgressIndicator
        }
        Role::Skeleton => AccessKitRole::GenericContainer,
        Role::Scrollbar => AccessKitRole::ScrollBar,
        Role::Card
        | Role::Empty
        | Role::Stack
        | Role::Positioned
        | Role::Wrap
        | Role::Padding
        | Role::FormField
        | Role::Stepper
        | Role::Chip
        | Role::TagInput
        | Role::Carousel
        | Role::Popover
        | Role::Scaffold => AccessKitRole::Group,
        Role::Banner | Role::Toast => AccessKitRole::Alert,
        Role::Tooltip | Role::HoverCard => AccessKitRole::Tooltip,
        Role::Dialog | Role::Drawer | Role::BottomSheet | Role::CommandPalette => {
            AccessKitRole::Dialog
        }
        Role::Status => AccessKitRole::Status,
        Role::List | Role::Timeline => AccessKitRole::List,
        Role::ListItem => AccessKitRole::ListItem,
        Role::TabList => AccessKitRole::TabList,
        Role::Tab => AccessKitRole::Tab,
        Role::Separator => AccessKitRole::Splitter,
        Role::Grid | Role::Calendar => AccessKitRole::Grid,
        Role::Spacer => AccessKitRole::GenericContainer,
        Role::Scroll => AccessKitRole::ScrollView,
        Role::Icon | Role::Image | Role::Chart | Role::Heatmap => AccessKitRole::Image,
        Role::Badge | Role::Statistic => AccessKitRole::Label,
        Role::Slider | Role::Rating => AccessKitRole::Slider,
        Role::NumberInput => AccessKitRole::NumberInput,
        Role::Search => AccessKitRole::SearchInput,
        Role::MultiSelect => AccessKitRole::ListBox,
        Role::SegmentedButton => AccessKitRole::RadioGroup,
        Role::DatePicker => AccessKitRole::DateInput,
        Role::TimePicker => AccessKitRole::TimeInput,
        Role::PopupMenu | Role::ContextMenu => AccessKitRole::Menu,
        Role::ConfirmDialog => AccessKitRole::AlertDialog,
        Role::Form => AccessKitRole::Form,
        Role::Pagination
        | Role::Breadcrumb
        | Role::NavigationBar
        | Role::NavigationRail
        | Role::NavigationDrawer => AccessKitRole::Navigation,
        Role::ExpansionTile => AccessKitRole::Details,
        Role::TreeView => AccessKitRole::Tree,
        Role::Upload => AccessKitRole::Button,
        Role::ColorPicker => AccessKitRole::ColorWell,
        Role::MaskedInput | Role::OtpInput => AccessKitRole::TextInput,
        Role::CodeViewer => AccessKitRole::Code,
        Role::RichText => AccessKitRole::Document,
        Role::TabPanel => AccessKitRole::TabPanel,
        Role::AppBar => AccessKitRole::Toolbar,
        Role::Map | Role::Canvas => AccessKitRole::Canvas,
        Role::WebView => AccessKitRole::WebView,
        Role::Video => AccessKitRole::Video,
    }
}

/// Maps a declared semantic action to an AccessKit action.
///
/// Actions that only make sense for local input/rendering (hover, drag,
/// resize, window events, composition) have no AccessKit equivalent and are
/// omitted.
pub fn map_action(action: Action) -> Option<AccessKitAction> {
    match action {
        Action::Click | Action::Press => Some(AccessKitAction::Click),
        Action::Focus => Some(AccessKitAction::Focus),
        Action::SetText | Action::SetValue => Some(AccessKitAction::SetValue),
        Action::ScrollIntoView => Some(AccessKitAction::ScrollIntoView),
        Action::Select
        | Action::Key
        | Action::Drag
        | Action::Hover
        | Action::Resize
        | Action::Scroll
        | Action::Close
        | Action::WindowEvent
        | Action::ComposeText => None,
    }
}

struct TreeMapper<F> {
    next_id: u64,
    nodes: Vec<(NodeId, AccessKitNode)>,
    id_to_node: HashMap<u64, String>,
    trel_to_id: HashMap<String, NodeId>,
    focused: Option<NodeId>,
    bounds: F,
}

impl<F> TreeMapper<F>
where
    F: FnMut(&str) -> Option<(f32, f32, f32, f32)>,
{
    fn map_node(&mut self, source: &Node) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        self.id_to_node.insert(id.0, source.id.clone());
        self.trel_to_id.insert(source.id.clone(), id);
        if source.state.focused && self.focused.is_none() {
            self.focused = Some(id);
        }
        let children: Vec<NodeId> = source
            .children
            .iter()
            .map(|child| self.map_node(child))
            .collect();
        let bounds = (self.bounds)(&source.id);
        let target = build_node(source, children, bounds);
        self.nodes.push((id, target));
        id
    }
}

fn build_node(
    source: &Node,
    children: Vec<NodeId>,
    bounds: Option<(f32, f32, f32, f32)>,
) -> AccessKitNode {
    let role = map_role(source.role);
    let mut target = AccessKitNode::new(role);
    if role == AccessKitRole::Label {
        let text = source
            .value
            .as_deref()
            .filter(|value| !value.is_empty())
            .or_else(|| (!source.label.is_empty()).then_some(source.label.as_str()));
        if let Some(text) = text {
            target.set_value(text);
        }
    } else {
        if !source.label.is_empty() {
            target.set_label(source.label.as_str());
        }
        if let Some(value) = source.value.as_deref() {
            target.set_value(value);
        }
    }
    if let Some(description) = source.description.as_deref() {
        if !description.is_empty() {
            target.set_description(description);
        }
    }
    if let Some((x0, y0, x1, y1)) = bounds {
        target.set_bounds(Rect {
            x0: f64::from(x0),
            y0: f64::from(y0),
            x1: f64::from(x1),
            y1: f64::from(y1),
        });
    }
    target.set_children(children);

    let state = &source.state;
    if !state.enabled {
        target.set_disabled();
    }
    if state.read_only {
        target.set_read_only();
    }
    if state.required {
        target.set_required();
    }
    if state.busy {
        target.set_busy();
    }
    if let Some(expanded) = state.expanded {
        target.set_expanded(expanded);
    }
    if state.selected {
        target.set_selected(true);
    }
    if let Some(checked) = state.checked {
        target.set_toggled(Toggled::from(checked));
    }
    if state.invalid.is_some() {
        target.set_invalid(Invalid::True);
    }

    for action in &source.actions {
        if let Some(action) = map_action(*action) {
            target.add_action(action);
        }
    }

    if matches!(source.role, Role::Progress | Role::Slider | Role::Rating) {
        if let Some(value) = source.value.as_deref() {
            if let Ok(number) = value.trim().parse::<f64>() {
                if number.is_finite() {
                    target.set_numeric_value(number);
                }
            }
        }
    }

    match source.role {
        Role::Banner | Role::Toast => target.set_live(Live::Assertive),
        Role::Status => target.set_live(Live::Polite),
        _ => {}
    }

    target
}

/// Builds a standalone AccessKit node (no children) for one semantic node.
///
/// Used by platform backends that compose the final tree themselves (for
/// example GPUI's synthetic a11y children on macOS/Windows).
pub fn semantic_node_to_accesskit(
    source: &Node,
    bounds: Option<(f32, f32, f32, f32)>,
) -> AccessKitNode {
    build_node(source, Vec::new(), bounds)
}

/// Maps a semantic tree to an AccessKit update without node bounds.
pub fn map_semantic_tree(tree: &SemanticTree) -> AccessibilityTree {
    map_semantic_tree_with_bounds(tree, |_| None)
}

/// Maps a semantic tree to an AccessKit update, querying optional node bounds
/// `(x0, y0, x1, y1)` in physical pixels by semantic node id. Callers holding
/// logical (CSS/GPUI) coordinates must scale them by the window scale factor
/// before passing them here.
pub fn map_semantic_tree_with_bounds<F>(tree: &SemanticTree, bounds: F) -> AccessibilityTree
where
    F: FnMut(&str) -> Option<(f32, f32, f32, f32)>,
{
    let mut mapper = TreeMapper {
        next_id: 1,
        nodes: Vec::new(),
        id_to_node: HashMap::new(),
        trel_to_id: HashMap::new(),
        focused: None,
        bounds,
    };
    let root = mapper.map_node(&tree.root);
    let focus = mapper.focused.unwrap_or(root);
    let update = TreeUpdate {
        nodes: mapper.nodes,
        tree: Some(Tree {
            root,
            toolkit_name: Some("Trel".to_string()),
            toolkit_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        }),
        tree_id: TreeId::ROOT,
        focus,
    };
    AccessibilityTree {
        update,
        id_to_node: mapper.id_to_node,
        trel_to_id: mapper.trel_to_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::NodeState;

    fn node_by_id<'a>(mapped: &'a AccessibilityTree, trel_id: &str) -> &'a AccessKitNode {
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
    fn maps_roles_properties_actions_focus_and_children() {
        let button = Node {
            actions: vec![Action::Click, Action::Focus, Action::Hover],
            ..Node::new("button", Role::Button, "Save").with_state(NodeState {
                focused: true,
                selected: true,
                checked: Some(true),
                expanded: Some(false),
                required: true,
                read_only: true,
                busy: true,
                invalid: Some("must be valid".into()),
                ..NodeState::default()
            })
        };
        let disabled = Node::new("disabled", Role::TextInput, "Name")
            .value("Ada")
            .enabled(false);
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .description("Root window")
                .child(Node::new("text", Role::Text, "Hello"))
                .child(button)
                .child(disabled),
        );

        let mapped = map_semantic_tree(&tree);
        assert_eq!(mapped.root(), NodeId(1));
        assert_eq!(mapped.node_id(NodeId(1)), Some("root"));
        assert_eq!(
            mapped.focused(),
            mapped.accesskit_node_id("button").unwrap()
        );

        let root = node_by_id(&mapped, "root");
        assert_eq!(root.role(), AccessKitRole::Window);
        assert_eq!(root.label(), Some("Demo"));
        assert_eq!(root.description(), Some("Root window"));
        assert_eq!(root.children().len(), 3);

        let text = node_by_id(&mapped, "text");
        assert_eq!(text.role(), AccessKitRole::Label);
        assert_eq!(text.value(), Some("Hello"));
        assert_eq!(text.label(), None);

        let button = node_by_id(&mapped, "button");
        assert_eq!(button.role(), AccessKitRole::Button);
        assert_eq!(button.label(), Some("Save"));
        assert!(button.supports_action(AccessKitAction::Click));
        assert!(button.supports_action(AccessKitAction::Focus));
        assert!(!button.supports_action(AccessKitAction::ShowTooltip));
        assert_eq!(button.is_selected(), Some(true));
        assert_eq!(button.is_expanded(), Some(false));
        assert_eq!(button.toggled(), Some(Toggled::True));
        assert_eq!(button.invalid(), Some(Invalid::True));
        assert!(button.is_read_only());
        assert!(button.is_required());
        assert!(button.is_busy());
        assert!(!button.is_disabled());

        let disabled = node_by_id(&mapped, "disabled");
        assert_eq!(disabled.role(), AccessKitRole::TextInput);
        assert_eq!(disabled.label(), Some("Name"));
        assert_eq!(disabled.value(), Some("Ada"));
        assert!(disabled.is_disabled());
    }

    #[test]
    fn maps_every_role_and_keeps_deterministic_ids() {
        let mut root = Node::new("root", Role::Window, "All roles");
        for (index, role) in Role::ALL.iter().enumerate() {
            root = root.child(Node::new(
                format!("role-{index}"),
                *role,
                format!("node {index}"),
            ));
        }
        let mapped = map_semantic_tree(&SemanticTree::new(root));
        assert_eq!(mapped.update.nodes.len(), Role::ALL.len() + 1);
        for (index, role) in Role::ALL.iter().enumerate() {
            let id = mapped.accesskit_node_id(&format!("role-{index}")).unwrap();
            assert_eq!(id, NodeId(index as u64 + 2));
            assert_eq!(
                node_by_id(&mapped, &format!("role-{index}")).role(),
                map_role(*role)
            );
        }
        assert_eq!(mapped.accesskit_node_id("root"), Some(NodeId(1)));
        assert_eq!(mapped.focused(), NodeId(1));
        assert_eq!(map_role(Role::Text), AccessKitRole::Label);
        assert_eq!(map_role(Role::Checkbox), AccessKitRole::CheckBox);
        assert_eq!(map_role(Role::RichText), AccessKitRole::Document);
        assert_eq!(map_role(Role::Map), AccessKitRole::Canvas);
    }

    #[test]
    fn maps_numeric_values_live_regions_and_optional_bounds() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("progress", Role::Progress, "Upload").value("42.5"))
                .child(Node::new("bad-progress", Role::Progress, "Upload").value("nope"))
                .child(Node::new("toast", Role::Toast, "Saved"))
                .child(Node::new("status", Role::Status, "Ready")),
        );
        let mapped = map_semantic_tree_with_bounds(&tree, |id| {
            (id == "progress").then_some((1.0, 2.0, 30.0, 40.0))
        });
        assert_eq!(node_by_id(&mapped, "progress").numeric_value(), Some(42.5));
        assert_eq!(
            node_by_id(&mapped, "progress").bounds(),
            Some(Rect {
                x0: 1.0,
                y0: 2.0,
                x1: 30.0,
                y1: 40.0,
            })
        );
        assert_eq!(node_by_id(&mapped, "bad-progress").numeric_value(), None);
        assert_eq!(node_by_id(&mapped, "toast").live(), Some(Live::Assertive));
        assert_eq!(node_by_id(&mapped, "status").live(), Some(Live::Polite));
        assert_eq!(node_by_id(&mapped, "root").bounds(), None);
    }

    #[test]
    fn maps_actions_and_omits_local_only_actions() {
        assert_eq!(map_action(Action::Click), Some(AccessKitAction::Click));
        assert_eq!(map_action(Action::Press), Some(AccessKitAction::Click));
        assert_eq!(map_action(Action::Focus), Some(AccessKitAction::Focus));
        assert_eq!(map_action(Action::SetText), Some(AccessKitAction::SetValue));
        assert_eq!(
            map_action(Action::SetValue),
            Some(AccessKitAction::SetValue)
        );
        assert_eq!(
            map_action(Action::ScrollIntoView),
            Some(AccessKitAction::ScrollIntoView)
        );
        for action in [
            Action::Select,
            Action::Key,
            Action::Drag,
            Action::Hover,
            Action::Resize,
            Action::Scroll,
            Action::Close,
            Action::WindowEvent,
            Action::ComposeText,
        ] {
            assert_eq!(map_action(action), None, "action {action:?}");
        }
    }

    #[test]
    fn first_focused_node_wins_and_root_is_fallback() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("first", Role::Button, "One").with_state(NodeState {
                        focused: true,
                        ..NodeState::default()
                    }),
                )
                .child(
                    Node::new("second", Role::Button, "Two").with_state(NodeState {
                        focused: true,
                        ..NodeState::default()
                    }),
                ),
        );
        let mapped = map_semantic_tree(&tree);
        assert_eq!(mapped.focused(), mapped.accesskit_node_id("first").unwrap());
    }
}
