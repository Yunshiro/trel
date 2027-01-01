//! Pure overlay placement, layering and classification helpers.
//!
//! Mirrors the GPUI renderer's deterministic overlay math using the wgpu
//! renderer's [`Rect`] geometry type so layout post-processing, input routing
//! and scene z-ordering share one source of truth.

use trel_core::{Node, Role, SemanticTree};

use crate::types::Rect;

/// Preferred side of the anchor to place an overlay on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlaySide {
    Top,
    Bottom,
    Left,
    Right,
}

impl OverlaySide {
    pub fn opposite(self) -> Self {
        match self {
            OverlaySide::Top => OverlaySide::Bottom,
            OverlaySide::Bottom => OverlaySide::Top,
            OverlaySide::Left => OverlaySide::Right,
            OverlaySide::Right => OverlaySide::Left,
        }
    }
}

/// Result of placing an overlay, including whether it flipped sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayPlacement {
    pub side: OverlaySide,
    pub flipped: bool,
    pub rect: Rect,
}

fn center_x(rect: Rect) -> f32 {
    rect.x + rect.width / 2.0
}

fn center_y(rect: Rect) -> f32 {
    rect.y + rect.height / 2.0
}

/// Parses tooltip placement flags (`top` default, `bottom`, `left`, `right`).
pub fn tooltip_side(node: &Node) -> OverlaySide {
    let tokens = node.compile_props();
    if tokens.has_flag("bottom") {
        OverlaySide::Bottom
    } else if tokens.has_flag("left") {
        OverlaySide::Left
    } else if tokens.has_flag("right") {
        OverlaySide::Right
    } else {
        OverlaySide::Top
    }
}

/// Drawer side: `description = "left"` anchors left, otherwise right.
pub fn drawer_side(node: &Node) -> OverlaySide {
    if node.compile_props().has_flag("left") {
        OverlaySide::Left
    } else {
        OverlaySide::Right
    }
}

/// Preferred side for non-tooltip anchored overlays (popover/hover card).
pub fn anchored_side(node: &Node, default: OverlaySide) -> OverlaySide {
    let tokens = node.compile_props();
    if tokens.has_flag("top") {
        OverlaySide::Top
    } else if tokens.has_flag("left") {
        OverlaySide::Left
    } else if tokens.has_flag("right") {
        OverlaySide::Right
    } else if tokens.has_flag("bottom") {
        OverlaySide::Bottom
    } else {
        default
    }
}

fn place_on_side(anchor: Rect, width: f32, height: f32, side: OverlaySide, gap: f32) -> Rect {
    match side {
        OverlaySide::Top => Rect::new(
            center_x(anchor) - width / 2.0,
            anchor.y - height - gap,
            width,
            height,
        ),
        OverlaySide::Bottom => Rect::new(
            center_x(anchor) - width / 2.0,
            anchor.bottom() + gap,
            width,
            height,
        ),
        OverlaySide::Left => Rect::new(
            anchor.x - width - gap,
            center_y(anchor) - height / 2.0,
            width,
            height,
        ),
        OverlaySide::Right => Rect::new(
            anchor.right() + gap,
            center_y(anchor) - height / 2.0,
            width,
            height,
        ),
    }
}

fn overflow(rect: Rect, viewport: Rect) -> f32 {
    (viewport.x - rect.x).max(0.0)
        + (rect.right() - viewport.right()).max(0.0)
        + (viewport.y - rect.y).max(0.0)
        + (rect.bottom() - viewport.bottom()).max(0.0)
}

/// Places an overlay next to `anchor`, flipping to the opposite side when the
/// preferred side overflows the viewport and the opposite side fits better.
/// The result is always clamped inside `viewport` with `margin` padding.
pub fn place_overlay(
    anchor: Rect,
    size: (f32, f32),
    viewport: Rect,
    preferred: OverlaySide,
    gap: f32,
    margin: f32,
) -> OverlayPlacement {
    let width = if size.0.is_finite() {
        size.0.max(0.0)
    } else {
        0.0
    };
    let height = if size.1.is_finite() {
        size.1.max(0.0)
    } else {
        0.0
    };
    let gap = if gap.is_finite() { gap } else { 0.0 };
    let margin = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let mut side = preferred;
    let mut flipped = false;
    let preferred_rect = place_on_side(anchor, width, height, side, gap);
    let preferred_overflow = overflow(preferred_rect, viewport);
    if preferred_overflow > 0.0 {
        let opposite = side.opposite();
        let opposite_rect = place_on_side(anchor, width, height, opposite, gap);
        if overflow(opposite_rect, viewport) < preferred_overflow {
            side = opposite;
            flipped = true;
        }
    }
    let mut rect = place_on_side(anchor, width, height, side, gap);
    let min_x = viewport.x + margin;
    let max_x = (viewport.right() - margin - width).max(min_x);
    let min_y = viewport.y + margin;
    let max_y = (viewport.bottom() - margin - height).max(min_y);
    rect.x = rect.x.clamp(min_x, max_x);
    rect.y = rect.y.clamp(min_y, max_y);
    OverlayPlacement {
        side,
        flipped,
        rect,
    }
}

/// Paints above normal content, in ascending order.
pub fn z_order(role: Role) -> u16 {
    match role {
        Role::Tooltip | Role::Popover | Role::HoverCard | Role::PopupMenu | Role::ContextMenu => {
            100
        }
        Role::Toast => 200,
        Role::Drawer | Role::BottomSheet => 300,
        Role::Dialog => 320,
        Role::ConfirmDialog => 360,
        Role::LoadingOverlay => 380,
        Role::CommandPalette => 400,
        _ => 0,
    }
}

fn clamp_z(value: i32) -> u16 {
    value.clamp(0, i32::from(u16::MAX)) as u16
}

/// Computes the effective paint layer for a node.
///
/// `ancestor_overlay_z` is the effective z of the nearest ancestor overlay, if
/// any. Descendants of an overlay inherit the overlay's layer so they paint
/// above its surface/scrim; nested overlays always stack above their host
/// overlay. Explicit `z_index` style offsets are additive (clamped to the valid
/// range, and never pushed below an ancestor overlay surface).
pub fn effective_z_with_style(
    node: &Node,
    ancestor_overlay_z: Option<u16>,
    style_z: Option<i32>,
) -> u16 {
    let style_z = style_z.unwrap_or(0);
    match ancestor_overlay_z {
        Some(ancestor) => {
            let host = i32::from(ancestor);
            let base = if is_overlay_role(node.role) {
                host.saturating_add(1).max(i32::from(z_order(node.role)))
            } else {
                host
            };
            clamp_z(base.saturating_add(style_z).max(host))
        }
        None => clamp_z(i32::from(z_order(node.role)).saturating_add(style_z)),
    }
}

/// Computes the effective paint layer for `node`, reading `node.style`'s
/// explicit `z_index` offset.
pub fn effective_z(node: &Node, ancestor_overlay_z: Option<u16>) -> u16 {
    let style_z = node.style.as_ref().and_then(|style| style.z_index);
    effective_z_with_style(node, ancestor_overlay_z, style_z)
}

/// Pre-order effective paint layers keyed by semantic node id.
pub fn effective_z_map(tree: &SemanticTree) -> std::collections::HashMap<String, u16> {
    fn walk(
        node: &Node,
        ancestor_overlay_z: Option<u16>,
        out: &mut std::collections::HashMap<String, u16>,
    ) {
        let z = effective_z(node, ancestor_overlay_z);
        out.insert(node.id.clone(), z);
        let next = if is_overlay_role(node.role) {
            Some(z)
        } else {
            ancestor_overlay_z
        };
        for child in &node.children {
            walk(child, next, out);
        }
    }
    let mut out = std::collections::HashMap::new();
    walk(&tree.root, None, &mut out);
    out
}

/// Maximum number of toasts shown in the stack; extra toasts collapse into a
/// "+N more" counter.
pub const MAX_VISIBLE_TOASTS: usize = 5;

/// Splits a toast list into visible and overflow counts (newest last).
pub fn toast_window(total: usize) -> (usize, usize) {
    if total <= MAX_VISIBLE_TOASTS {
        (total, 0)
    } else {
        (MAX_VISIBLE_TOASTS, total - MAX_VISIBLE_TOASTS)
    }
}

/// Whether `role` is an overlay layer (painted above normal content and
/// excluded from normal flow layout).
pub fn is_overlay_role(role: Role) -> bool {
    matches!(
        role,
        Role::Tooltip
            | Role::Dialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::ConfirmDialog
            | Role::CommandPalette
            | Role::Toast
            | Role::PopupMenu
            | Role::ContextMenu
            | Role::Popover
            | Role::HoverCard
            | Role::LoadingOverlay
    )
}

/// Whether `role` traps focus / blocks interaction with content underneath.
pub fn is_modal_role(role: Role) -> bool {
    matches!(
        role,
        Role::Dialog
            | Role::ConfirmDialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::CommandPalette
            | Role::LoadingOverlay
    )
}

/// Whether Escape / outside-clicks may dismiss the overlay.
pub fn is_dismissable_role(role: Role) -> bool {
    is_overlay_role(role) && role != Role::LoadingOverlay && role != Role::Tooltip
}

/// One overlay node in paint/stacking order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayEntry {
    pub node_id: String,
    pub role: Role,
    pub z: u16,
    pub modal: bool,
}

fn collect_overlays(
    node: &Node,
    ancestor_overlay_z: Option<u16>,
    out: &mut Vec<OverlayEntry>,
    occurrences: &mut std::collections::HashMap<String, usize>,
) {
    let occurrence = occurrences.entry(node.id.clone()).or_insert(0);
    let key = if *occurrence == 0 {
        node.id.clone()
    } else {
        format!("{}\u{1}{}", node.id, *occurrence)
    };
    *occurrence += 1;
    let z = effective_z(node, ancestor_overlay_z);
    let is_overlay = is_overlay_role(node.role);
    if is_overlay {
        out.push(OverlayEntry {
            node_id: key.clone(),
            role: node.role,
            z,
            modal: is_modal_role(node.role),
        });
    }
    let next = if is_overlay {
        Some(z)
    } else {
        ancestor_overlay_z
    };
    for child in &node.children {
        collect_overlays(child, next, out, occurrences);
    }
}

/// Pre-order overlay entries sorted by effective z ascending (stable within
/// equal z).
pub fn overlay_entries(tree: &SemanticTree) -> Vec<OverlayEntry> {
    let mut entries = Vec::new();
    let mut occurrences = std::collections::HashMap::new();
    collect_overlays(&tree.root, None, &mut entries, &mut occurrences);
    entries.sort_by_key(|entry| entry.z);
    entries
}

/// Topmost modal overlay (highest z, later in pre-order wins ties).
pub fn top_modal(entries: &[OverlayEntry]) -> Option<&OverlayEntry> {
    entries.iter().rev().find(|entry| entry.modal)
}

/// Topmost dismissable non-modal overlay.
pub fn top_dismissable(entries: &[OverlayEntry]) -> Option<&OverlayEntry> {
    entries
        .iter()
        .rev()
        .find(|entry| !entry.modal && is_dismissable_role(entry.role))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

    #[test]
    fn places_below_anchor_when_room_exists() {
        let anchor = Rect::new(100.0, 100.0, 80.0, 30.0);
        let placement = place_overlay(
            anchor,
            (200.0, 120.0),
            VIEWPORT,
            OverlaySide::Bottom,
            6.0,
            8.0,
        );
        assert!(!placement.flipped);
        assert_eq!(placement.side, OverlaySide::Bottom);
        // Centered horizontally on the anchor, 6px below it.
        assert_eq!(placement.rect.y, 136.0);
        assert_eq!(placement.rect.x, 40.0);
    }

    #[test]
    fn flips_from_bottom_to_top_near_bottom_edge() {
        let anchor = Rect::new(300.0, 520.0, 80.0, 30.0);
        let placement = place_overlay(
            anchor,
            (200.0, 120.0),
            VIEWPORT,
            OverlaySide::Bottom,
            6.0,
            8.0,
        );
        assert!(placement.flipped);
        assert_eq!(placement.side, OverlaySide::Top);
        assert_eq!(placement.rect.bottom(), 520.0 - 6.0);
    }

    #[test]
    fn flips_tooltip_from_top_to_bottom_near_top_edge() {
        let anchor = Rect::new(300.0, 4.0, 40.0, 20.0);
        let placement = place_overlay(anchor, (180.0, 40.0), VIEWPORT, OverlaySide::Top, 4.0, 8.0);
        assert!(placement.flipped);
        assert_eq!(placement.side, OverlaySide::Bottom);
        // Bottom placement would start at 28, which fits without clamping.
        assert_eq!(placement.rect.y, 28.0);
    }

    #[test]
    fn clamps_horizontally_inside_viewport_margin() {
        let anchor = Rect::new(760.0, 200.0, 30.0, 24.0);
        let placement = place_overlay(
            anchor,
            (240.0, 100.0),
            VIEWPORT,
            OverlaySide::Bottom,
            4.0,
            8.0,
        );
        assert_eq!(placement.rect.right(), 792.0);
        let left_anchor = Rect::new(0.0, 200.0, 20.0, 24.0);
        let left = place_overlay(
            left_anchor,
            (200.0, 100.0),
            VIEWPORT,
            OverlaySide::Top,
            4.0,
            8.0,
        );
        assert_eq!(left.rect.x, 8.0);
    }

    #[test]
    fn oversized_overlay_aligns_to_viewport_origin() {
        let anchor = Rect::new(100.0, 100.0, 20.0, 20.0);
        let placement = place_overlay(
            anchor,
            (1200.0, 900.0),
            VIEWPORT,
            OverlaySide::Bottom,
            6.0,
            12.0,
        );
        assert_eq!(placement.rect.x, 12.0);
        assert_eq!(placement.rect.y, 12.0);
    }

    #[test]
    fn respects_left_right_side_preference_and_flip() {
        let anchor = Rect::new(100.0, 200.0, 40.0, 24.0);
        let right = place_overlay(
            anchor,
            (160.0, 80.0),
            VIEWPORT,
            OverlaySide::Right,
            8.0,
            8.0,
        );
        assert_eq!(right.side, OverlaySide::Right);
        assert_eq!(right.rect.x, 148.0);
        let left_near_edge = Rect::new(4.0, 200.0, 40.0, 24.0);
        let flipped = place_overlay(
            left_near_edge,
            (160.0, 80.0),
            VIEWPORT,
            OverlaySide::Left,
            8.0,
            8.0,
        );
        assert!(flipped.flipped);
        assert_eq!(flipped.side, OverlaySide::Right);
        assert_eq!(flipped.rect.x, 52.0);
    }

    #[test]
    fn tooltip_and_drawer_tokens_match_html_renderer() {
        let top = Node::new("t", Role::Tooltip, "tip");
        assert_eq!(tooltip_side(&top), OverlaySide::Top);
        let bottom = Node::new("t", Role::Tooltip, "tip").description("bottom");
        assert_eq!(tooltip_side(&bottom), OverlaySide::Bottom);
        let left = Node::new("t", Role::Tooltip, "tip").description("left");
        assert_eq!(tooltip_side(&left), OverlaySide::Left);
        let right = Node::new("t", Role::Tooltip, "tip").description("right");
        assert_eq!(tooltip_side(&right), OverlaySide::Right);
        let drawer = Node::new("d", Role::Drawer, "Filters");
        assert_eq!(drawer_side(&drawer), OverlaySide::Right);
        let left_drawer = Node::new("d", Role::Drawer, "Filters").description("left");
        assert_eq!(drawer_side(&left_drawer), OverlaySide::Left);
    }

    #[test]
    fn z_order_and_toast_window_are_stable() {
        assert!(z_order(Role::Button) < z_order(Role::Tooltip));
        assert!(z_order(Role::Tooltip) < z_order(Role::Toast));
        assert!(z_order(Role::Toast) < z_order(Role::Drawer));
        assert!(z_order(Role::Drawer) < z_order(Role::Dialog));
        assert!(z_order(Role::Dialog) < z_order(Role::ConfirmDialog));
        assert!(z_order(Role::ConfirmDialog) < z_order(Role::CommandPalette));
        assert_eq!(toast_window(0), (0, 0));
        assert_eq!(toast_window(5), (5, 0));
        assert_eq!(toast_window(8), (5, 3));
    }

    #[test]
    fn overlay_entries_are_ordered_and_classified() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("tip", Role::Tooltip, "Tip"))
                .child(Node::new("pop", Role::Popover, "Pop"))
                .child(Node::new("toast", Role::Toast, "Saved"))
                .child(
                    Node::new("dialog", Role::Dialog, "Confirm").child(Node::new(
                        "inner",
                        Role::Popover,
                        "Nested",
                    )),
                ),
        );
        let entries = overlay_entries(&tree);
        let ids: Vec<&str> = entries.iter().map(|entry| entry.node_id.as_str()).collect();
        assert_eq!(ids, ["tip", "pop", "toast", "dialog", "inner"]);
        assert_eq!(
            top_modal(&entries).map(|e| e.node_id.as_str()),
            Some("dialog")
        );
        assert_eq!(
            top_dismissable(&entries).map(|e| e.node_id.as_str()),
            Some("inner")
        );
        let inner = entries
            .iter()
            .find(|entry| entry.node_id == "inner")
            .unwrap();
        let dialog = entries
            .iter()
            .find(|entry| entry.node_id == "dialog")
            .unwrap();
        assert!(inner.z > dialog.z, "nested overlay above host overlay");
        assert!(is_overlay_role(Role::CommandPalette));
        assert!(is_modal_role(Role::LoadingOverlay));
        assert!(!is_dismissable_role(Role::LoadingOverlay));
        assert!(is_dismissable_role(Role::Toast));
    }

    #[test]
    fn loading_overlay_and_dialog_ordering_is_unified() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("dialog", Role::Dialog, "Dialog"))
                .child(Node::new("loading", Role::LoadingOverlay, "Loading")),
        );
        let entries = overlay_entries(&tree);
        let ids: Vec<&str> = entries.iter().map(|entry| entry.node_id.as_str()).collect();
        assert_eq!(ids, ["dialog", "loading"]);
        assert_eq!(entries[0].z, z_order(Role::Dialog));
        assert_eq!(entries[1].z, z_order(Role::LoadingOverlay));
        assert_eq!(
            top_modal(&entries).map(|entry| entry.node_id.as_str()),
            Some("loading")
        );
    }

    #[test]
    fn style_z_index_orders_overlay_entries_additively() {
        let styled = Node::new("pop", Role::Popover, "Styled")
            .style(trel_core::NodeStyle::new().z_index(150));
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("toast", Role::Toast, "Saved"))
                .child(styled),
        );
        let entries = overlay_entries(&tree);
        let ids: Vec<&str> = entries.iter().map(|entry| entry.node_id.as_str()).collect();
        assert_eq!(ids, ["toast", "pop"]);
        assert_eq!(entries[0].z, z_order(Role::Toast));
        assert_eq!(entries[1].z, z_order(Role::Popover) + 150);
        assert_eq!(
            effective_z(&Node::new("plain", Role::Button, "Go"), None),
            0
        );
        assert_eq!(
            effective_z(
                &Node::new("plain", Role::Button, "Go")
                    .style(trel_core::NodeStyle::new().z_index(7)),
                None
            ),
            7
        );
    }

    #[test]
    fn nested_overlays_always_stack_above_host_and_style_is_capped() {
        let same_role = Node::new("outer", Role::Dialog, "Outer").child(Node::new(
            "inner",
            Role::Dialog,
            "Inner",
        ));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(same_role));
        let entries = overlay_entries(&tree);
        assert_eq!(entries[0].z, z_order(Role::Dialog));
        assert_eq!(entries[1].z, z_order(Role::Dialog) + 1);

        let child = Node::new("text", Role::Text, "Body");
        let dialog = Node::new("dialog", Role::Dialog, "Host").child(child);
        assert_eq!(effective_z(&dialog, None), z_order(Role::Dialog));
        let body = &dialog.children[0];
        assert_eq!(
            effective_z(body, Some(z_order(Role::Dialog))),
            z_order(Role::Dialog)
        );
        let offset_child =
            Node::new("text", Role::Text, "Body").style(trel_core::NodeStyle::new().z_index(12));
        assert_eq!(
            effective_z(&offset_child, Some(z_order(Role::Dialog))),
            z_order(Role::Dialog) + 12
        );
        let huge =
            Node::new("text", Role::Text, "Body").style(trel_core::NodeStyle::new().z_index(1000));
        assert_eq!(effective_z(&huge, Some(u16::MAX)), u16::MAX);
    }
}
