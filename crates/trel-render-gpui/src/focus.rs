//! Pure focus-order, modal trap and menu/tab navigation logic.
//!
//! Focus order is derived from the semantic tree so it stays deterministic
//! and testable without a GPUI window. The view layer combines these helpers
//! with GPUI [`FocusHandle`](gpui::FocusHandle)s and keyboard dispatch.

use std::collections::HashSet;

use trel_core::{Action, Node, Role};

use crate::components::ActionEvent;

/// Roles rendered as modal overlays that trap focus.
pub fn is_modal_role(role: Role) -> bool {
    matches!(
        role,
        Role::Dialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::ConfirmDialog
            | Role::CommandPalette
    )
}

/// Roles rendered in the non-modal overlay layer (menus/popovers).
pub fn is_popup_role(role: Role) -> bool {
    matches!(
        role,
        Role::PopupMenu | Role::ContextMenu | Role::Popover | Role::HoverCard | Role::Tooltip
    )
}

/// Whether a node is a toast notification surfaced in the toast stack.
pub fn is_toast_role(role: Role) -> bool {
    role == Role::Toast
}

/// Roles that can receive focus and keyboard interaction.
pub fn is_focusable_role(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::IconButton
            | Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
            | Role::Slider
            | Role::Combobox
            | Role::Checkbox
            | Role::Radio
            | Role::Switch
            | Role::Tab
            | Role::ListItem
            | Role::Popover
            | Role::CommandPalette
            | Role::MultiSelect
            | Role::SegmentedButton
            | Role::Pagination
            | Role::ColumnHeader
            | Role::Chip
            | Role::Upload
            | Role::Rating
            | Role::ExpansionTile
            | Role::Scrollbar
    )
}

/// Whether a node is intrinsically hidden by its own role/state.
pub fn is_hidden(node: &Node, dismissed: &HashSet<String>) -> bool {
    if dismissed.contains(&node.id) {
        return true;
    }
    match node.role {
        Role::PopupMenu | Role::ContextMenu | Role::BottomSheet | Role::ConfirmDialog => {
            node.state.expanded == Some(false)
        }
        Role::TabPanel => !node.state.selected,
        _ => false,
    }
}

/// Whether a node is an editable text field (enabled and not read-only).
pub fn is_editable(node: &Node) -> bool {
    matches!(
        node.role,
        Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
    ) && node.state.enabled
        && !node.state.read_only
}

/// Whether a node can receive focus in the current tree state.
pub fn is_focusable(node: &Node, dismissed: &HashSet<String>) -> bool {
    node.state.enabled && is_focusable_role(node.role) && !is_hidden(node, dismissed)
}

fn active_tab(list: &Node) -> Option<&Node> {
    list.children
        .iter()
        .find(|child| child.role == Role::Tab && child.state.selected && child.state.enabled)
        .or_else(|| {
            list.children
                .iter()
                .find(|child| child.role == Role::Tab && child.state.enabled)
        })
}

fn collect_focusables_into<'a>(
    node: &'a Node,
    dismissed: &HashSet<String>,
    out: &mut Vec<&'a Node>,
) {
    if is_hidden(node, dismissed) {
        return;
    }
    if node.role == Role::TabList {
        if let Some(tab) = active_tab(node) {
            out.push(tab);
        }
        // Non-tab children still participate in focus order.
        for child in &node.children {
            if child.role != Role::Tab {
                collect_focusables_into(child, dismissed, out);
            }
        }
        return;
    }
    if is_focusable(node, dismissed) {
        out.push(node);
    }
    if matches!(node.role, Role::ExpansionTile | Role::ListItem)
        && node.state.expanded == Some(false)
    {
        return;
    }
    for child in &node.children {
        collect_focusables_into(child, dismissed, out);
    }
}

/// Focusable nodes under `node` in depth-first tab order.
pub fn focusable_nodes<'a>(node: &'a Node, dismissed: &HashSet<String>) -> Vec<&'a Node> {
    let mut out = Vec::new();
    collect_focusables_into(node, dismissed, &mut out);
    out
}

/// Focusable node ids under `node` in tab order.
pub fn focusable_ids(node: &Node, dismissed: &HashSet<String>) -> Vec<String> {
    focusable_nodes(node, dismissed)
        .into_iter()
        .map(|node| node.id.clone())
        .collect()
}

/// Finds the topmost visible modal overlay in the tree.
///
/// `dismissed` contains overlay ids the user closed locally with Escape or a
/// scrim click; the host can still close them in the semantic tree. Ordering
/// follows the renderer's z-order (higher wins, later tree order breaks ties).
pub fn active_modal<'a>(root: &'a Node, dismissed: &HashSet<String>) -> Option<&'a Node> {
    fn walk<'a>(node: &'a Node, dismissed: &HashSet<String>, found: &mut Option<(&'a Node, u16)>) {
        if is_hidden(node, dismissed) {
            return;
        }
        if is_modal_role(node.role) {
            let z = crate::overlay::z_order(node.role);
            let replace = match found {
                Some((_, current)) => z >= *current,
                None => true,
            };
            if replace {
                *found = Some((node, z));
            }
        }
        for child in &node.children {
            walk(child, dismissed, found);
        }
    }
    let mut found = None;
    walk(root, dismissed, &mut found);
    found.map(|(node, _)| node)
}

/// Returns the next focusable id, wrapping at the ends of `order`.
pub fn next_in_order(order: &[String], current: Option<&str>, forward: bool) -> Option<String> {
    if order.is_empty() {
        return None;
    }
    let index = current.and_then(|id| order.iter().position(|item| item == id));
    let next = match (index, forward) {
        (Some(index), true) => (index + 1) % order.len(),
        (Some(index), false) => (index + order.len() - 1) % order.len(),
        (None, true) => 0,
        (None, false) => order.len() - 1,
    };
    order.get(next).cloned()
}

/// Resolves the next focus target for Tab / Shift-Tab.
///
/// When a modal overlay is active, traversal is trapped inside that overlay.
/// Otherwise it walks all focusable nodes in the tree.
pub fn next_focus_target(
    root: &Node,
    current: Option<&str>,
    forward: bool,
    dismissed: &HashSet<String>,
) -> Option<String> {
    let scope = match active_modal(root, dismissed) {
        Some(modal) => focusable_ids(modal, dismissed),
        None => focusable_ids(root, dismissed),
    };
    next_in_order(&scope, current, forward)
}

/// The preferred activation action for an enabled node, mirroring click
/// dispatch order.
pub fn activation_action(node: &Node) -> Option<Action> {
    if !node.state.enabled {
        return None;
    }
    let preferred: &[Action] = match node.role {
        Role::Tab => &[Action::Select, Action::Click],
        Role::Combobox => &[Action::SetValue, Action::Select, Action::Click],
        _ => &[
            Action::Click,
            Action::Press,
            Action::Select,
            Action::SetValue,
            Action::SetText,
        ],
    };
    preferred
        .iter()
        .copied()
        .find(|action| node.actions.contains(action))
}

/// Builds the [`ActionEvent`] a keyboard activation of `node` should emit.
pub fn activation_event(node: &Node) -> Option<ActionEvent> {
    let action = activation_action(node)?;
    match node.role {
        // Space/Enter on inputs is handled by the editor, not as a click.
        Role::TextInput | Role::Textarea => None,
        _ => Some(ActionEvent {
            node_id: node.id.clone(),
            role: node.role,
            action,
        }),
    }
}

/// Finds the `(id, role, action)` of a close/cancel button inside an overlay.
pub fn dismiss_action(node: &Node) -> Option<ActionEvent> {
    fn is_cancel_like(node: &Node) -> bool {
        if !node.state.enabled || !node.actions.contains(&Action::Click) {
            return false;
        }
        let id = node.id.to_ascii_lowercase();
        let label = node.label.trim().to_ascii_lowercase();
        id.ends_with("/cancel")
            || id.ends_with("/close")
            || id.contains("/cancel-")
            || id.contains("/close-")
            || label == "cancel"
            || label == "close"
            || label.starts_with("cancel ")
            || label.starts_with("close ")
    }
    node.flatten()
        .into_iter()
        .map(|(child, _)| child)
        .find(|child| child.role == Role::Button && is_cancel_like(child))
        .map(|child| ActionEvent {
            node_id: child.id.clone(),
            role: child.role,
            action: Action::Click,
        })
}

/// Finds the closest ancestor that owns roving navigation for `node_id`.
pub fn nav_group<'a>(root: &'a Node, node_id: &str) -> Option<&'a Node> {
    fn walk<'a>(node: &'a Node, target: &str, current_group: Option<&'a Node>) -> Option<&'a Node> {
        let is_group = matches!(
            node.role,
            Role::PopupMenu | Role::ContextMenu | Role::CommandPalette | Role::TabList | Role::List
        );
        let group = if is_group { Some(node) } else { current_group };
        if node.id == target {
            return if is_group { Some(node) } else { current_group };
        }
        for child in &node.children {
            if let Some(found) = walk(child, target, group) {
                return Some(found);
            }
        }
        None
    }
    walk(root, node_id, None)
}

/// Navigation keys interpreted by menus, lists and tab lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    Next,
    Previous,
    First,
    Last,
}

/// Converts a key name (GPUI keystroke key) into a navigation intent for a
/// group orientation.
pub fn nav_key_from_key(key: &str, horizontal: bool) -> Option<NavKey> {
    match (key, horizontal) {
        ("down", false) | ("right", true) => Some(NavKey::Next),
        ("up", false) | ("left", true) => Some(NavKey::Previous),
        ("home", _) => Some(NavKey::First),
        ("end", _) => Some(NavKey::Last),
        _ => None,
    }
}

/// Nodes participating in roving navigation inside `group`.
pub fn nav_items<'a>(group: &'a Node, dismissed: &HashSet<String>) -> Vec<&'a Node> {
    let wanted = |role: Role| match group.role {
        Role::PopupMenu | Role::ContextMenu | Role::CommandPalette => role == Role::Button,
        Role::TabList => role == Role::Tab,
        Role::List => role == Role::ListItem,
        _ => false,
    };
    group
        .children
        .iter()
        .filter(|child| {
            wanted(child.role)
                && child.state.enabled
                && !is_hidden(child, dismissed)
                && !dismissed.contains(&group.id)
        })
        .collect()
}

/// Computes the roving focus target for arrow/Home/End keys.
///
/// When focus currently sits on the group itself (for example the command
/// palette search input), Down moves to the first item and Up/End to the last.
pub fn navigation_target(
    root: &Node,
    focused_id: &str,
    key: &str,
    dismissed: &HashSet<String>,
) -> Option<String> {
    let group = nav_group(root, focused_id)?;
    let horizontal = group.role == Role::TabList;
    let nav = nav_key_from_key(key, horizontal)?;
    let items = nav_items(group, dismissed);
    if items.is_empty() {
        return None;
    }
    let ids: Vec<String> = items.iter().map(|node| node.id.clone()).collect();
    let current = ids.iter().position(|id| id == focused_id);
    let index = match (nav, current) {
        (NavKey::First, _) => 0,
        (NavKey::Last, _) => ids.len() - 1,
        (NavKey::Next, Some(index)) => (index + 1) % ids.len(),
        (NavKey::Previous, Some(index)) => (index + ids.len() - 1) % ids.len(),
        (NavKey::Next, None) => 0,
        (NavKey::Previous, None) => ids.len() - 1,
    };
    ids.get(index).cloned()
}

/// Roles whose hover/focus can reveal an attached HoverCard.
fn is_hover_trigger_role(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::IconButton
            | Role::ListItem
            | Role::Card
            | Role::Tab
            | Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::Combobox
            | Role::Popover
            | Role::Cell
    )
}

/// Returns the trigger id that should hover-open `hover_card_id`, when the
/// HoverCard is attached to a hoverable parent or previous sibling.
///
/// A HoverCard without such a trigger stays host-visible (backwards compatible
/// with standalone preview specimens).
pub fn hover_card_trigger(root: &Node, hover_card_id: &str) -> Option<String> {
    fn walk(node: &Node, target: &str) -> Option<String> {
        for (index, child) in node.children.iter().enumerate() {
            if child.id == target && child.role == Role::HoverCard {
                if is_hover_trigger_role(node.role) {
                    return Some(node.id.clone());
                }
                if let Some(previous) = index.checked_sub(1).and_then(|i| node.children.get(i)) {
                    if is_hover_trigger_role(previous.role) {
                        return Some(previous.id.clone());
                    }
                }
                return None;
            }
            if child.id == target {
                return None;
            }
            if let Some(found) = walk(child, target) {
                return Some(found);
            }
        }
        None
    }
    walk(root, hover_card_id)
}

/// Finds the ContextMenu a right-click on `clicked_id` should reveal.
///
/// Prefers a direct ContextMenu child of the clicked node, then walks ancestors
/// to find their direct ContextMenu child (for example a context menu attached
/// to a board or screen).
pub fn context_menu_for_click(root: &Node, clicked_id: &str) -> Option<String> {
    fn find_path<'a>(node: &'a Node, target: &str, path: &mut Vec<&'a Node>) -> bool {
        path.push(node);
        if node.id == target {
            return true;
        }
        for child in &node.children {
            if find_path(child, target, path) {
                return true;
            }
        }
        path.pop();
        false
    }
    let mut path = Vec::new();
    if !find_path(root, clicked_id, &mut path) {
        return None;
    }
    for ancestor in path.into_iter().rev() {
        if let Some(menu) = ancestor
            .children
            .iter()
            .find(|child| child.role == Role::ContextMenu && child.state.enabled)
        {
            return Some(menu.id.clone());
        }
    }
    None
}

/// Finds the node that anchors an overlay: the parent trigger for nested
/// tooltips/popovers, otherwise the previous sibling, else the parent.
pub fn overlay_anchor_id(root: &Node, overlay_id: &str) -> Option<String> {
    fn walk(node: &Node, target: &str) -> Option<String> {
        for (index, child) in node.children.iter().enumerate() {
            if child.id == target {
                if matches!(
                    node.role,
                    Role::Button
                        | Role::IconButton
                        | Role::TextInput
                        | Role::Textarea
                        | Role::Combobox
                        | Role::ListItem
                        | Role::Tab
                        | Role::Popover
                ) {
                    return Some(node.id.clone());
                }
                if let Some(previous) = index.checked_sub(1).and_then(|i| node.children.get(i)) {
                    if !is_popup_role(previous.role) && !is_modal_role(previous.role) {
                        return Some(previous.id.clone());
                    }
                }
                return Some(node.id.clone());
            }
            if let Some(found) = walk(child, target) {
                return Some(found);
            }
        }
        None
    }
    walk(root, overlay_id)
}

/// Looks up a node by id.
pub fn find_node<'a>(root: &'a Node, id: &str) -> Option<&'a Node> {
    root.find(id)
}

/// Whether an overlay should render as a dismissible popup layer.
pub fn is_dismissible_overlay(node: &Node) -> bool {
    matches!(
        node.role,
        Role::Dialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::ConfirmDialog
            | Role::CommandPalette
            | Role::PopupMenu
            | Role::ContextMenu
            | Role::Popover
            | Role::HoverCard
    )
}

/// Collects ids of overlay nodes present in the tree, used to clear stale
/// local dismissal state when the host removes/reopens an overlay.
pub fn overlay_ids(root: &Node) -> HashSet<String> {
    root.flatten()
        .into_iter()
        .filter(|(node, _)| is_modal_role(node.role) || is_popup_role(node.role))
        .map(|(node, _)| node.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, role: Role) -> Node {
        Node::new(id, role, id)
    }

    fn tree() -> Node {
        node("window", Role::Window).child(node("screen", Role::Screen).children(vec![
            node("input", Role::TextInput),
            node("disabled", Role::Button).with_state(trel_core::NodeState {
                enabled: false,
                ..Default::default()
            }),
            node("dialog", Role::Dialog).children(vec![
                node("dialog/field", Role::TextInput),
                Node::new("dialog/cancel", Role::Button, "Cancel").action(Action::Click),
                node("dialog/primary", Role::Button),
            ]),
            node("outside", Role::Button),
        ]))
    }

    #[test]
    fn tab_order_skips_disabled_and_traps_inside_modal() {
        let tree = tree();
        let dismissed = HashSet::new();
        assert_eq!(
            focusable_ids(&tree, &dismissed),
            vec![
                "input".to_string(),
                "dialog/field".to_string(),
                "dialog/cancel".to_string(),
                "dialog/primary".to_string(),
                "outside".to_string()
            ]
        );
        assert_eq!(
            next_focus_target(&tree, Some("input"), true, &dismissed).as_deref(),
            Some("dialog/field")
        );
        assert_eq!(
            next_focus_target(&tree, Some("dialog/primary"), true, &dismissed).as_deref(),
            Some("dialog/field"),
            "modal traps Tab and wraps"
        );
        assert_eq!(
            next_focus_target(&tree, Some("dialog/field"), false, &dismissed).as_deref(),
            Some("dialog/primary")
        );
        assert_eq!(
            next_focus_target(&tree, None, true, &dismissed).as_deref(),
            Some("dialog/field")
        );
    }

    #[test]
    fn dismissing_modal_restores_unmasked_order() {
        let tree = tree();
        let mut dismissed = HashSet::new();
        dismissed.insert("dialog".to_string());
        assert!(active_modal(&tree, &dismissed).is_none());
        assert_eq!(
            next_focus_target(&tree, Some("input"), true, &dismissed).as_deref(),
            Some("outside")
        );
        assert!(dismiss_action(tree.find("dialog").unwrap())
            .expect("cancel button")
            .node_id
            .ends_with("cancel"));
    }

    #[test]
    fn hidden_panels_and_unselected_tab_panels_are_skipped() {
        let root = node("root", Role::Window).child(node("stack", Role::Stack).children(vec![
                node("menu", Role::PopupMenu).with_state(trel_core::NodeState {
                    expanded: Some(false),
                    ..Default::default()
                }).child(node("menu/item", Role::Button)),
                node("sheet", Role::BottomSheet).with_state(trel_core::NodeState {
                    expanded: Some(false),
                    ..Default::default()
                }).child(node("sheet/field", Role::TextInput)),
                node("panel", Role::TabPanel).child(node("panel/button", Role::Button)),
                node("visible", Role::Button),
            ]));
        let dismissed = HashSet::new();
        assert_eq!(
            focusable_ids(&root, &dismissed),
            vec!["visible".to_string()]
        );
        assert!(active_modal(&root, &dismissed).is_none());
    }

    #[test]
    fn tab_list_roving_tab_stop_uses_selected_or_first_enabled_tab() {
        let list = node("tabs", Role::TabList).children(vec![
            node("tab1", Role::Tab),
            node("tab2", Role::Tab).selected(true),
            node("tab3", Role::Tab),
        ]);
        let dismissed = HashSet::new();
        assert_eq!(focusable_ids(&list, &dismissed), vec!["tab2".to_string()]);
        let list2 = node("tabs", Role::TabList)
            .children(vec![node("tab1", Role::Tab), node("tab2", Role::Tab)]);
        assert_eq!(focusable_ids(&list2, &dismissed), vec!["tab1".to_string()]);
    }

    #[test]
    fn arrow_home_end_navigation_for_menu_list_and_tabs() {
        let root = node("root", Role::Window).children(vec![
            node("menu", Role::PopupMenu).children(vec![
                node("m1", Role::Button),
                node("m2", Role::Button),
                node("m3", Role::Button),
            ]),
            node("tabs", Role::TabList).children(vec![
                node("t1", Role::Tab),
                node("t2", Role::Tab),
                node("t3", Role::Tab),
            ]),
            node("list", Role::List)
                .children(vec![node("l1", Role::ListItem), node("l2", Role::ListItem)]),
        ]);
        let dismissed = HashSet::new();
        assert_eq!(
            navigation_target(&root, "m1", "down", &dismissed).as_deref(),
            Some("m2")
        );
        assert_eq!(
            navigation_target(&root, "m3", "down", &dismissed).as_deref(),
            Some("m1")
        );
        assert_eq!(
            navigation_target(&root, "m1", "up", &dismissed).as_deref(),
            Some("m3")
        );
        assert_eq!(
            navigation_target(&root, "m2", "home", &dismissed).as_deref(),
            Some("m1")
        );
        assert_eq!(
            navigation_target(&root, "m2", "end", &dismissed).as_deref(),
            Some("m3")
        );
        assert_eq!(
            navigation_target(&root, "t1", "right", &dismissed).as_deref(),
            Some("t2")
        );
        assert_eq!(navigation_target(&root, "t1", "down", &dismissed), None);
        assert_eq!(
            navigation_target(&root, "l2", "down", &dismissed).as_deref(),
            Some("l1")
        );
        // Group focus (e.g. CommandPalette input) enters at first/last item.
        let palette = node("palette", Role::CommandPalette)
            .children(vec![node("p1", Role::Button), node("p2", Role::Button)]);
        assert_eq!(
            navigation_target(&palette, "palette", "down", &dismissed).as_deref(),
            Some("p1")
        );
        assert_eq!(
            navigation_target(&palette, "palette", "up", &dismissed).as_deref(),
            Some("p2")
        );
    }

    #[test]
    fn overlay_anchor_prefers_trigger_parent_or_previous_sibling() {
        let root = node("root", Role::Row).children(vec![
            node("trigger", Role::Button).child(node("tip", Role::Tooltip)),
            node("trigger2", Role::Button),
            node("menu", Role::PopupMenu),
        ]);
        assert_eq!(overlay_anchor_id(&root, "tip").as_deref(), Some("trigger"));
        assert_eq!(
            overlay_anchor_id(&root, "menu").as_deref(),
            Some("trigger2")
        );
    }

    #[test]
    fn hover_card_trigger_and_context_menu_attachment_are_resolved() {
        let root = node("root", Role::Window).child(node("screen", Role::Screen).children(vec![
                node("trigger", Role::Button).child(node("hover", Role::HoverCard)),
                Node::new("menu", Role::ContextMenu, "Menu")
                    .expanded(false)
                    .child(node("menu/item", Role::Button)),
                node("content", Role::Card).child(node("content/text", Role::Text)),
                node("standalone", Role::HoverCard),
            ]));
        assert_eq!(
            hover_card_trigger(&root, "hover").as_deref(),
            Some("trigger")
        );
        // A HoverCard after a hoverable sibling (Card) attaches to it.
        assert_eq!(
            hover_card_trigger(&root, "standalone").as_deref(),
            Some("content")
        );
        let plain = node("root", Role::Window)
            .child(node("screen", Role::Screen).child(node("loose", Role::HoverCard)));
        assert_eq!(hover_card_trigger(&plain, "loose"), None);
        assert_eq!(
            context_menu_for_click(&root, "content").as_deref(),
            Some("menu")
        );
        assert_eq!(
            context_menu_for_click(&root, "trigger").as_deref(),
            Some("menu")
        );
        assert_eq!(context_menu_for_click(&root, "missing"), None);
        assert!(is_focusable_role(Role::Search));
        assert!(is_focusable_role(Role::Slider));
        assert!(is_editable(&node("search", Role::Search)));
    }

    #[test]
    fn keyboard_activation_ignores_inputs_and_disabled_nodes() {
        let button = node("b", Role::Button);
        let mut node = button.clone();
        node.actions = vec![Action::Click];
        assert_eq!(activation_event(&node).unwrap().node_id, "b");
        node.state.enabled = false;
        assert!(activation_event(&node).is_none());
        let input = Node::new("i", Role::TextInput, "Name").action(Action::SetText);
        assert!(activation_event(&input).is_none());
    }

    #[test]
    fn keyboard_activation_uses_role_preferred_action() {
        let mut tab = Node::new("tab", Role::Tab, "Tab")
            .action(Action::Click)
            .action(Action::Select);
        assert_eq!(activation_event(&tab).unwrap().action, Action::Select);
        let combo = Node::new("combo", Role::Combobox, "Status")
            .action(Action::Click)
            .action(Action::SetValue);
        assert_eq!(activation_event(&combo).unwrap().action, Action::SetValue);
        tab.actions.clear();
        assert!(activation_event(&tab).is_none());
    }

    #[test]
    fn active_modal_follows_z_order_not_tree_order() {
        let root = node("root", Role::Window).children(vec![
            node("confirm", Role::ConfirmDialog),
            node("dialog", Role::Dialog),
        ]);
        let dismissed = HashSet::new();
        assert_eq!(active_modal(&root, &dismissed).unwrap().id, "confirm");
    }
}
