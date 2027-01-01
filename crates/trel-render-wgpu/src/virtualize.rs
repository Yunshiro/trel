//! Deterministic fixed-height virtual list metrics.
//!
//! The model is pure integer/float math so layout, input scroll clamping and
//! tests agree on visible item ranges without allocating per-item state.

/// Snapshot of the visible/overscanned item range for a fixed-height list.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualMetrics {
    pub item_count: usize,
    pub item_height: f32,
    pub total_height: f32,
    pub viewport_height: f32,
    pub offset_y: f32,
    pub start_index: usize,
    /// Exclusive end index of the rendered window (visible + overscan).
    pub end_index: usize,
    pub visible_start: usize,
    /// Exclusive end index of the strictly visible window.
    pub visible_end: usize,
    pub max_offset: f32,
    pub overscan: usize,
}

/// Computes clamped virtual metrics for `item_count` fixed-height items.
pub fn compute_virtual_metrics(
    item_count: usize,
    item_height: f32,
    viewport_height: f32,
    offset_y: f32,
    overscan: usize,
) -> VirtualMetrics {
    let item_height = if item_height.is_finite() {
        item_height.max(0.0)
    } else {
        0.0
    };
    let viewport_height = if viewport_height.is_finite() {
        viewport_height.max(0.0)
    } else {
        0.0
    };
    if item_count == 0 || item_height <= 0.0 {
        return VirtualMetrics {
            item_count,
            item_height,
            total_height: 0.0,
            viewport_height,
            offset_y: 0.0,
            start_index: 0,
            end_index: 0,
            visible_start: 0,
            visible_end: 0,
            max_offset: 0.0,
            overscan,
        };
    }

    let total_height = item_count as f32 * item_height;
    let max_offset = (total_height - viewport_height).max(0.0);
    let offset_y = if offset_y.is_finite() {
        offset_y.clamp(0.0, max_offset)
    } else {
        0.0
    };

    let visible_start = ((offset_y / item_height).floor() as usize).min(item_count);
    let visible_end = if viewport_height <= 0.0 {
        visible_start
    } else {
        let end = ((offset_y + viewport_height) / item_height).ceil();
        if !end.is_finite() || end <= 0.0 {
            visible_start
        } else {
            (end as usize).min(item_count).max(visible_start)
        }
    };
    let start_index = visible_start.saturating_sub(overscan);
    let end_index = visible_end.saturating_add(overscan).min(item_count);

    VirtualMetrics {
        item_count,
        item_height,
        total_height,
        viewport_height,
        offset_y,
        start_index,
        end_index,
        visible_start,
        visible_end,
        max_offset,
        overscan,
    }
}

/// Model-space top offset of item `index` in logical pixels.
pub fn item_top(metrics: &VirtualMetrics, index: usize) -> f32 {
    index as f32 * metrics.item_height
}

/// Offset that scrolls item `index` into view (no-op if already visible),
/// clamped to the scrollable range.
pub fn scroll_to_index(metrics: &VirtualMetrics, index: usize) -> f32 {
    if metrics.item_count == 0 || metrics.item_height <= 0.0 || metrics.viewport_height <= 0.0 {
        return 0.0;
    }
    let index = index.min(metrics.item_count - 1);
    let item_start = item_top(metrics, index);
    let item_end = item_start + metrics.item_height;
    if item_start < metrics.offset_y {
        item_start.clamp(0.0, metrics.max_offset)
    } else if item_end > metrics.offset_y + metrics.viewport_height {
        (item_end - metrics.viewport_height).clamp(0.0, metrics.max_offset)
    } else {
        metrics.offset_y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_height_and_count_are_safe() {
        let empty = compute_virtual_metrics(0, 36.0, 300.0, 50.0, 2);
        assert_eq!((empty.start_index, empty.end_index), (0, 0));
        assert_eq!(empty.total_height, 0.0);
        assert_eq!(empty.offset_y, 0.0);
        let zero_height = compute_virtual_metrics(10, 0.0, 300.0, 10.0, 2);
        assert_eq!((zero_height.start_index, zero_height.end_index), (0, 0));
        let zero_viewport = compute_virtual_metrics(10, 30.0, 0.0, 0.0, 1);
        assert_eq!(
            (zero_viewport.visible_start, zero_viewport.visible_end),
            (0, 0)
        );
        // Overscan still yields a rendered window even with no visible pixels.
        assert_eq!(zero_viewport.end_index, 1);
    }

    #[test]
    fn visible_range_with_offset_and_overscan() {
        let metrics = compute_virtual_metrics(100, 20.0, 100.0, 200.0, 2);
        assert_eq!(metrics.total_height, 2000.0);
        assert_eq!(metrics.max_offset, 1900.0);
        assert_eq!(metrics.visible_start, 10);
        assert_eq!(metrics.visible_end, 15);
        assert_eq!(metrics.start_index, 8);
        assert_eq!(metrics.end_index, 17);
        assert_eq!(metrics.offset_y, 200.0);
    }

    #[test]
    fn tail_range_clamps_offset_and_end() {
        let metrics = compute_virtual_metrics(10, 30.0, 120.0, 9999.0, 2);
        assert_eq!(metrics.max_offset, 180.0);
        assert_eq!(metrics.offset_y, 180.0);
        assert_eq!(metrics.visible_start, 6);
        assert_eq!(metrics.visible_end, 10);
        assert_eq!(metrics.start_index, 4);
        assert_eq!(metrics.end_index, 10);
    }

    #[test]
    fn scroll_to_index_reveals_top_and_bottom() {
        let metrics = compute_virtual_metrics(100, 20.0, 100.0, 200.0, 2);
        // Already visible.
        assert_eq!(scroll_to_index(&metrics, 12), 200.0);
        // Above the viewport.
        assert_eq!(scroll_to_index(&metrics, 2), 40.0);
        // Below the viewport: item bottom 420 - viewport 100.
        assert_eq!(scroll_to_index(&metrics, 20), 320.0);
        // Tail clamps to max offset.
        assert_eq!(scroll_to_index(&metrics, 99), 1900.0);
    }

    #[test]
    fn huge_count_uses_no_large_allocation() {
        let metrics = compute_virtual_metrics(100_000, 24.0, 600.0, 1_000_000.0, 3);
        assert_eq!(metrics.total_height, 2_400_000.0);
        assert_eq!(metrics.end_index - metrics.start_index, 26 + 6);
        assert_eq!(metrics.item_count, 100_000);
        assert!(metrics.end_index <= 100_000);
        assert!(metrics.start_index < metrics.end_index);
    }

    #[test]
    fn item_top_scales_by_fixed_height() {
        let metrics = compute_virtual_metrics(10, 36.0, 100.0, 0.0, 0);
        assert_eq!(item_top(&metrics, 0), 0.0);
        assert_eq!(item_top(&metrics, 3), 108.0);
    }
}
