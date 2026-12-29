//! Pure overlay placement and layering calculations.
//!
//! The GPUI renderer uses GPUI's `anchored` element for live layout and these
//! helpers for deterministic placement tests plus modal/overlay ordering.

use trel_core::{Node, Role};

/// Logical-pixel rectangle used by the placement helpers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.width / 2.0
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.height / 2.0
    }
}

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

fn place_on_side(anchor: Rect, width: f32, height: f32, side: OverlaySide, gap: f32) -> Rect {
    match side {
        OverlaySide::Top => Rect::new(
            anchor.center_x() - width / 2.0,
            anchor.y - height - gap,
            width,
            height,
        ),
        OverlaySide::Bottom => Rect::new(
            anchor.center_x() - width / 2.0,
            anchor.bottom() + gap,
            width,
            height,
        ),
        OverlaySide::Left => Rect::new(
            anchor.x - width - gap,
            anchor.center_y() - height / 2.0,
            width,
            height,
        ),
        OverlaySide::Right => Rect::new(
            anchor.right() + gap,
            anchor.center_y() - height / 2.0,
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
    let width = size.0.max(0.0);
    let height = size.1.max(0.0);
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
        Role::CommandPalette => 400,
        _ => 0,
    }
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
        assert_eq!(placement.rect.x, 140.0 - 100.0);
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
        assert!(z_order(Role::Toast) < z_order(Role::Dialog));
        assert!(z_order(Role::Dialog) < z_order(Role::ConfirmDialog));
        assert!(z_order(Role::ConfirmDialog) < z_order(Role::CommandPalette));
        assert_eq!(toast_window(0), (0, 0));
        assert_eq!(toast_window(5), (5, 0));
        assert_eq!(toast_window(8), (5, 3));
    }
}
