//! Windowed list/table layout math and renderer configuration.
//!
//! Rendering thousands of chat messages or table rows must not build GPUI
//! elements for rows outside the viewport. [`VirtualListModel`] tracks item
//! heights (estimated first, refined by GPUI layout probes as rows render) and
//! computes the visible range in `O(log n)` without scanning every row.
//! Scroll offset handling, anchoring and stick-to-bottom behavior are pure and
//! unit tested here; the stateful renderer applies them.

use std::collections::BTreeMap;
use std::ops::Range;

/// User-facing virtualization settings (see `RenderOptions::virtual_scroll`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualScrollOptions {
    /// Virtualize lists/tables once they reach this many rows.
    pub threshold: usize,
    /// Default estimated row height in logical pixels.
    pub estimated_row_height: f32,
    /// Extra rows rendered above and below the viewport.
    pub overscan: usize,
    /// Default viewport height when a virtualized node has no `max-h`.
    pub default_viewport_height: f32,
    /// Follow new rows at the bottom while the user is already at the bottom.
    pub stick_to_bottom: bool,
}

impl Default for VirtualScrollOptions {
    fn default() -> Self {
        Self {
            threshold: 80,
            estimated_row_height: 36.0,
            overscan: 4,
            default_viewport_height: 320.0,
            stick_to_bottom: false,
        }
    }
}

/// Per-node virtualization options parsed from description tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualNodeConfig {
    /// Height used for unmeasured rows.
    pub estimated_row_height: f32,
    /// Number of extra rows rendered outside the viewport.
    pub overscan: usize,
    /// Fixed viewport height used for windowing.
    pub viewport_height: f32,
    /// Follow the tail when already at the bottom.
    pub stick_to_bottom: bool,
    /// Minimum row count before windowing kicks in.
    pub threshold: usize,
}

impl VirtualNodeConfig {
    /// Whether `item_count` rows should use windowed rendering.
    pub fn should_virtualize(&self, item_count: usize) -> bool {
        item_count >= self.threshold.max(1) && self.viewport_height > 0.0
    }
}

/// Parses node-level virtual list/table tokens with global option defaults.
///
/// Recognized flags/tokens: `virtual`, `stick-bottom`, `max-h=N`,
/// `item-h=N` (row estimate), `overscan=N`.
pub fn node_virtual_config(
    node: &trel_core::Node,
    options: VirtualScrollOptions,
    default_viewport: f32,
) -> VirtualNodeConfig {
    let tokens = node.parse_props();
    let estimated_row_height = tokens
        .u32("item-h")
        .map(|value| value.clamp(16, 512) as f32)
        .unwrap_or(options.estimated_row_height.max(1.0));
    let overscan = tokens
        .u32("overscan")
        .map(|value| value.clamp(0, 64) as usize)
        .unwrap_or(options.overscan);
    let viewport_height = tokens
        .u32("max-h")
        .map(|value| value.clamp(32, 4096) as f32)
        .unwrap_or(default_viewport);
    let threshold = if tokens.has_flag("virtual") {
        1
    } else {
        options.threshold
    };
    let stick_to_bottom = options.stick_to_bottom || tokens.has_flag("stick-bottom");
    VirtualNodeConfig {
        estimated_row_height,
        overscan,
        viewport_height,
        stick_to_bottom,
        threshold,
    }
}

/// Anchored scroll position: top visible row plus offset inside that row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListAnchor {
    pub index: usize,
    pub offset_in_item: f32,
}

/// Snapshot of one virtualized render pass, exposed for diagnostics/tests.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualRenderStats {
    pub node_id: String,
    pub total_items: usize,
    pub scroll_offset: f32,
    pub max_offset: f32,
    pub viewport_height: f32,
    pub visible_range: Range<usize>,
    pub rendered_range: Range<usize>,
    pub total_height: f32,
}

/// Pure variable-height list model.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualListModel {
    item_count: usize,
    estimated_height: f32,
    /// Measured row heights keyed by row index (only rows that rendered get probed).
    measured: BTreeMap<usize, f32>,
}

impl VirtualListModel {
    pub fn new(estimated_height: f32) -> Self {
        Self {
            item_count: 0,
            estimated_height: if estimated_height.is_finite() && estimated_height > 0.0 {
                estimated_height
            } else {
                36.0
            },
            measured: BTreeMap::new(),
        }
    }

    pub fn item_count(&self) -> usize {
        self.item_count
    }

    pub fn estimated_height(&self) -> f32 {
        self.estimated_height
    }

    /// Resizes the item list; measured heights for removed tail rows are dropped.
    pub fn set_item_count(&mut self, count: usize) -> bool {
        if count == self.item_count {
            return false;
        }
        self.item_count = count;
        self.measured.retain(|index, _| *index < count);
        true
    }

    /// Updates the fallback row height; explicit measurements stay intact.
    pub fn set_estimated_height(&mut self, height: f32) -> bool {
        if !(height.is_finite() && height > 0.0) || (height - self.estimated_height).abs() < 1.0e-4
        {
            return false;
        }
        self.estimated_height = height;
        true
    }

    /// Records a measured row height and returns `true` when it changed.
    pub fn set_measured(&mut self, index: usize, height: f32) -> bool {
        if index >= self.item_count || !height.is_finite() || height <= 0.0 {
            return false;
        }
        let height = height.clamp(1.0, 100_000.0);
        let previous = self.row_height(index);
        if (height - previous).abs() < 0.5 {
            return false;
        }
        self.measured.insert(index, height);
        true
    }

    /// Height of one row (measured when available, otherwise the estimate).
    pub fn row_height(&self, index: usize) -> f32 {
        if index >= self.item_count {
            return 0.0;
        }
        self.measured
            .get(&index)
            .copied()
            .unwrap_or(self.estimated_height)
    }

    /// Pixel offset of the top of `index` from the list start.
    pub fn offset_of(&self, index: usize) -> f32 {
        let index = index.min(self.item_count);
        let mut offset = index as f32 * self.estimated_height;
        for (row, height) in self.measured.range(..index) {
            let _ = row;
            offset += *height - self.estimated_height;
        }
        offset
    }

    /// Total scrollable content height.
    pub fn total_height(&self) -> f32 {
        self.offset_of(self.item_count)
    }

    /// Index of the row containing `y` (clamped to the last row when past it).
    pub fn index_at(&self, y: f32) -> usize {
        if self.item_count == 0 {
            return 0;
        }
        let y = y.max(0.0);
        let mut low = 0usize;
        let mut high = self.item_count;
        while low + 1 < high {
            let mid = (low + high) / 2;
            if self.offset_of(mid) <= y {
                low = mid;
            } else {
                high = mid;
            }
        }
        low.min(self.item_count - 1)
    }

    /// Maximum scroll offset for `viewport_height`.
    pub fn max_offset(&self, viewport_height: f32) -> f32 {
        (self.total_height() - viewport_height.max(0.0)).max(0.0)
    }

    /// Clamps a scroll offset into the valid range.
    pub fn clamp_offset(&self, offset: f32, viewport_height: f32) -> f32 {
        if !offset.is_finite() {
            return 0.0;
        }
        offset.clamp(0.0, self.max_offset(viewport_height))
    }

    /// Computes the rows intersecting `[offset, offset + viewport_height)` with
    /// `overscan` extra rows on both sides. Never scans all rows.
    pub fn visible_range(
        &self,
        offset: f32,
        viewport_height: f32,
        overscan: usize,
    ) -> Range<usize> {
        if self.item_count == 0 || viewport_height <= 0.0 {
            return 0..0;
        }
        let offset = self.clamp_offset(offset, viewport_height);
        let first = self.index_at(offset);
        // Half-open viewport `[offset, offset + viewport_height)`.
        let last_y = (offset + viewport_height - 0.001).max(0.0);
        let last = self.index_at(last_y);
        let start = first.saturating_sub(overscan);
        // Include `last` plus overscan, clamped to item_count.
        let end = (last + 1 + overscan).min(self.item_count);
        start..end.max(start)
    }

    /// Captures the current top visible row for anchoring.
    pub fn anchor_at(&self, offset: f32, viewport_height: f32) -> ListAnchor {
        let offset = self.clamp_offset(offset, viewport_height);
        let index = self.index_at(offset);
        let row_top = self.offset_of(index);
        ListAnchor {
            index,
            offset_in_item: (offset - row_top).max(0.0),
        }
    }

    /// Converts an anchor back into a scroll offset after height changes.
    pub fn offset_for_anchor(&self, anchor: ListAnchor, viewport_height: f32) -> f32 {
        if self.item_count == 0 {
            return 0.0;
        }
        let index = anchor.index.min(self.item_count - 1);
        let offset = self.offset_of(index) + anchor.offset_in_item.max(0.0);
        self.clamp_offset(offset, viewport_height)
    }

    /// Applies a scroll delta (positive delta scrolls content up / offset down,
    /// matching GPUI's `ScrollEvent` convention) and returns the new clamped
    /// offset.
    pub fn apply_scroll_delta(&self, offset: f32, delta_y: f32, viewport_height: f32) -> f32 {
        if !delta_y.is_finite() {
            return self.clamp_offset(offset, viewport_height);
        }
        self.clamp_offset(offset - delta_y, viewport_height)
    }

    /// Syncs layout after item count / measurement changes and returns the new
    /// offset, preserving the anchor unless stick-to-bottom is active and the
    /// list was already at the bottom.
    pub fn resolve_offset(
        &self,
        previous_offset: f32,
        viewport_height: f32,
        previous_anchor: Option<ListAnchor>,
        stick_to_bottom: bool,
        was_at_bottom: bool,
    ) -> f32 {
        if stick_to_bottom && was_at_bottom {
            return self.max_offset(viewport_height);
        }
        match previous_anchor {
            Some(anchor) => self.offset_for_anchor(anchor, viewport_height),
            None => self.clamp_offset(previous_offset, viewport_height),
        }
    }

    /// Whether `offset` is at (or within `threshold` px of) the bottom.
    pub fn is_at_bottom(&self, offset: f32, viewport_height: f32, threshold: f32) -> bool {
        let max = self.max_offset(viewport_height);
        max - self.clamp_offset(offset, viewport_height) <= threshold.max(0.0)
    }

    /// Removes measurements for rows that are no longer present.
    pub fn clear_measurements(&mut self) {
        self.measured.clear();
    }

    /// Number of measured overrides (diagnostics for tests).
    pub fn measured_count(&self) -> usize {
        self.measured.len()
    }
}

/// Mutable scroll state stored per virtualized node by the renderer.
#[derive(Clone, Debug)]
pub struct VirtualListState {
    pub model: VirtualListModel,
    pub offset: f32,
    pub anchor: Option<ListAnchor>,
    pub was_at_bottom: bool,
    pub stick_to_bottom: bool,
    pub viewport_height: f32,
    pub last_stats: Option<VirtualRenderStats>,
}

impl VirtualListState {
    pub fn new(config: VirtualNodeConfig) -> Self {
        Self {
            model: VirtualListModel::new(config.estimated_row_height),
            offset: 0.0,
            anchor: None,
            was_at_bottom: config.stick_to_bottom,
            stick_to_bottom: config.stick_to_bottom,
            viewport_height: config.viewport_height,
            last_stats: None,
        }
    }

    /// Applies a wheel delta and records the new anchor.
    pub fn scroll_by(&mut self, delta_y: f32) -> f32 {
        let next = self
            .model
            .apply_scroll_delta(self.offset, delta_y, self.viewport_height);
        self.set_offset(next);
        next
    }

    /// Jumps to an absolute offset and records the anchor.
    pub fn set_offset(&mut self, offset: f32) {
        self.offset = self.model.clamp_offset(offset, self.viewport_height);
        self.anchor = Some(self.model.anchor_at(self.offset, self.viewport_height));
        self.was_at_bottom = self
            .model
            .is_at_bottom(self.offset, self.viewport_height, 1.0);
    }

    /// Syncs item count/heights from the host tree before rendering.
    pub fn sync(&mut self, item_count: usize, config: VirtualNodeConfig) {
        let anchor = self.anchor;
        let was_at_bottom = self.was_at_bottom;
        let previous_offset = self.offset;
        self.model.set_item_count(item_count);
        self.model.set_estimated_height(config.estimated_row_height);
        self.stick_to_bottom = config.stick_to_bottom;
        self.viewport_height = config.viewport_height;
        self.offset = self.model.resolve_offset(
            previous_offset,
            self.viewport_height,
            anchor,
            self.stick_to_bottom,
            was_at_bottom,
        );
        self.anchor = Some(self.model.anchor_at(self.offset, self.viewport_height));
        self.was_at_bottom = self
            .model
            .is_at_bottom(self.offset, self.viewport_height, 1.0);
    }

    /// Records a measured row height while preserving the visible anchor.
    pub fn measure_row(&mut self, index: usize, height: f32) -> bool {
        let anchor = self.anchor;
        let previous_offset = self.offset;
        let was_at_bottom = self.was_at_bottom;
        let changed = self.model.set_measured(index, height);
        if changed {
            self.offset = self.model.resolve_offset(
                previous_offset,
                self.viewport_height,
                anchor,
                self.stick_to_bottom,
                was_at_bottom,
            );
            self.anchor = Some(self.model.anchor_at(self.offset, self.viewport_height));
            self.was_at_bottom = self
                .model
                .is_at_bottom(self.offset, self.viewport_height, 1.0);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{Node, Role};

    fn approx(left: f32, right: f32) {
        assert!((left - right).abs() < 0.01, "expected {left} ≈ {right}");
    }

    #[test]
    fn visible_range_is_bounded_for_thousands_of_rows() {
        let mut model = VirtualListModel::new(30.0);
        model.set_item_count(10_000);
        approx(model.total_height(), 300_000.0);
        let range = model.visible_range(0.0, 300.0, 2);
        assert_eq!(range, 0..12);
        let range = model.visible_range(30_000.0, 300.0, 2);
        assert_eq!(range.start, 998);
        assert_eq!(range.end, 1012);
        assert!(range.len() <= 16, "only visible + overscan rows: {range:?}");
        // Clamped near bottom.
        let range = model.visible_range(400_000.0, 300.0, 2);
        assert_eq!(range.end, 10_000);
        assert_eq!(range.len(), 12);
        assert_eq!(model.visible_range(0.0, 300.0, 2).len(), 12);
        // Empty list and non-finite offsets are safe.
        let empty = VirtualListModel::new(30.0);
        assert_eq!(empty.visible_range(0.0, 300.0, 2), 0..0);
        assert_eq!(model.visible_range(f32::NAN, 300.0, 2), 0..12);
        assert_eq!(model.max_offset(300.0), 299_700.0);
    }

    #[test]
    fn variable_heights_refine_offsets_and_visible_range() {
        let mut model = VirtualListModel::new(20.0);
        model.set_item_count(1000);
        assert!(model.set_measured(0, 100.0));
        assert!(model.set_measured(2, 60.0));
        assert!(!model.set_measured(0, 100.2), "sub-pixel noise is ignored");
        assert!(!model.set_measured(5000, 50.0), "out-of-range rows ignored");
        approx(model.offset_of(0), 0.0);
        approx(model.row_height(0), 100.0);
        approx(model.offset_of(1), 100.0);
        approx(model.offset_of(2), 120.0);
        approx(model.offset_of(3), 180.0);
        approx(model.offset_of(4), 200.0);
        approx(model.total_height(), 1000.0 * 20.0 + 80.0 + 40.0);
        assert_eq!(model.index_at(0.0), 0);
        assert_eq!(model.index_at(99.0), 0);
        assert_eq!(model.index_at(100.0), 1);
        assert_eq!(model.index_at(119.0), 1);
        assert_eq!(model.index_at(120.0), 2);
        assert_eq!(model.index_at(179.0), 2);
        assert_eq!(model.index_at(180.0), 3);
        let range = model.visible_range(100.0, 80.0, 0);
        assert_eq!(range, 1..3, "rows intersecting [100, 180) are 1 and 2");
    }

    #[test]
    fn scroll_delta_clamps_and_offset_round_trips() {
        let mut model = VirtualListModel::new(25.0);
        model.set_item_count(100);
        approx(model.max_offset(100.0), 2400.0);
        assert_eq!(model.apply_scroll_delta(0.0, 40.0, 100.0), 0.0);
        assert_eq!(model.apply_scroll_delta(0.0, -40.0, 100.0), 40.0);
        assert_eq!(model.apply_scroll_delta(2400.0, -100.0, 100.0), 2400.0);
        assert_eq!(model.apply_scroll_delta(10.0, f32::NAN, 100.0), 10.0);
        let anchor = model.anchor_at(137.0, 100.0);
        assert_eq!(anchor.index, 5);
        approx(anchor.offset_in_item, 12.0);
        approx(model.offset_for_anchor(anchor, 100.0), 137.0);
        assert!(model.is_at_bottom(2400.0, 100.0, 1.0));
        assert!(!model.is_at_bottom(2390.0, 100.0, 1.0));
    }

    #[test]
    fn anchoring_and_stick_to_bottom_are_stable() {
        let mut state = VirtualListState::new(VirtualNodeConfig {
            estimated_row_height: 30.0,
            overscan: 2,
            viewport_height: 300.0,
            stick_to_bottom: false,
            threshold: 1,
        });
        state.sync(
            1000,
            VirtualNodeConfig {
                estimated_row_height: 30.0,
                overscan: 2,
                viewport_height: 300.0,
                stick_to_bottom: false,
                threshold: 1,
            },
        );
        // Scroll to row 20 (offset 600) and grow rows above it.
        state.set_offset(600.0);
        assert_eq!(state.anchor.unwrap().index, 20);
        assert!(state.measure_row(0, 90.0));
        // Anchor row 20 moves down by 60px; offset follows (still within range).
        approx(state.offset, 660.0);
        assert_eq!(state.model.anchor_at(state.offset, 300.0).index, 20);

        // Stick-to-bottom follows new rows only when already at bottom.
        let mut tail = VirtualListState::new(VirtualNodeConfig {
            estimated_row_height: 20.0,
            overscan: 0,
            viewport_height: 100.0,
            stick_to_bottom: true,
            threshold: 1,
        });
        let config = VirtualNodeConfig {
            estimated_row_height: 20.0,
            overscan: 0,
            viewport_height: 100.0,
            stick_to_bottom: true,
            threshold: 1,
        };
        tail.sync(10, config);
        approx(tail.offset, 100.0);
        tail.sync(20, config);
        approx(tail.offset, 300.0);
        // Scroll up; adding rows no longer yanks the viewport.
        tail.set_offset(40.0);
        tail.sync(30, config);
        approx(tail.offset, 40.0);
        // Scrolling back to the bottom resumes tail-following.
        tail.set_offset(tail.model.max_offset(tail.viewport_height));
        tail.sync(40, config);
        approx(tail.offset, 700.0);
    }

    #[test]
    fn node_config_parses_tokens_and_threshold() {
        let options = VirtualScrollOptions::default();
        let plain = Node::new("list", Role::List, "L");
        let cfg = node_virtual_config(&plain, options, 320.0);
        assert_eq!(cfg.estimated_row_height, 36.0);
        assert_eq!(cfg.overscan, 4);
        assert_eq!(cfg.viewport_height, 320.0);
        assert!(!cfg.should_virtualize(79));
        assert!(cfg.should_virtualize(80));

        let tuned = Node::new("list", Role::List, "L")
            .description("virtual max-h=200 item-h=48 overscan=9 stick-bottom");
        let cfg = node_virtual_config(&tuned, options, 320.0);
        assert_eq!(cfg.estimated_row_height, 48.0);
        assert_eq!(cfg.overscan, 9);
        assert_eq!(cfg.viewport_height, 200.0);
        assert!(cfg.stick_to_bottom);
        assert!(cfg.should_virtualize(1));

        let clamped =
            Node::new("list", Role::List, "L").description("item-h=9999 overscan=999 max-h=1");
        let cfg = node_virtual_config(&clamped, options, 320.0);
        assert_eq!(cfg.estimated_row_height, 512.0);
        assert_eq!(cfg.overscan, 64);
        assert_eq!(cfg.viewport_height, 32.0);
    }
}
