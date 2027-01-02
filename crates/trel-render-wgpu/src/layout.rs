//! Taffy-backed layout for semantic trees.
//!
//! The semantic tree is mapped onto a reusable [`TaffyTree`] keyed by stable
//! node ids, resolved through [`WgpuTheme::resolve_style`], and measured with
//! the shared [`TextEngine`]. Results are exposed as logical-pixel
//! [`LayoutBox`] entries in pre-order traversal (`order`) so scene building,
//! accessibility and input hit-testing can share one deterministic layout.

use std::collections::{HashMap, HashSet};

use taffy::style::{
    AlignContent, AlignItems, AlignSelf as TaffyAlignSelf, Dimension as TaffyDimension, Display,
    FlexDirection, FlexWrap, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Overflow as TaffyOverflow, Position,
};
use taffy::{
    compute_leaf_layout, style_helpers::evenly_sized_tracks, AvailableSpace, NodeId,
    Size as TaffySize, Style as TaffyStyle, TaffyTree,
};
use trel_core::{
    Align as CoreAlign, AlignSelf as CoreAlignSelf, Justify as CoreJustify, Node,
    Overflow as CoreOverflow, Role, SemanticTree, Wrap as CoreWrap,
};
use trel_theme::{size_style, variant_style, CompiledStyle, ResolvedDimension};

use crate::geometry;
use crate::overlay;
use crate::text::{TextEngine, TextMetrics, TextStyleSpec};
use crate::theme::WgpuTheme;
use crate::tree::{flatten_tree, hash_str, Fnv, TreeReconciler, TreeSnapshot, TreeStats};
use crate::types::{Point, Rect, Size};
use crate::virtualize::{compute_virtual_metrics, VirtualMetrics};

const VIRTUAL_OVERSCAN: usize = 4;

#[derive(Clone, Copy, Debug)]
enum TableChildPlan {
    Hidden,
    Width(TaffyDimension),
}

fn table_child_plans(snapshots: &[TreeSnapshot<'_>]) -> HashMap<usize, TableChildPlan> {
    let mut plans = HashMap::new();
    for snapshot in snapshots {
        if snapshot.node.role != Role::Table {
            continue;
        }
        let headers: Vec<usize> = snapshot
            .children
            .iter()
            .copied()
            .filter(|&index| snapshots[index].node.role == Role::ColumnHeader)
            .collect();
        let rows: Vec<usize> = snapshot
            .children
            .iter()
            .copied()
            .filter(|&index| snapshots[index].node.role == Role::Row)
            .collect();
        let max_cells = rows
            .iter()
            .map(|&row| snapshots[row].children.len())
            .max()
            .unwrap_or(0);
        let cols = headers.len().max(max_cells).max(1);
        let mut hidden = vec![false; cols];
        let mut widths: Vec<Option<f32>> = vec![None; cols];
        for (column, &header) in headers.iter().enumerate() {
            if column >= cols {
                break;
            }
            let props = snapshots[header].node.compile_props().column_header_props();
            hidden[column] = props.hidden;
            widths[column] = props.width.map(|value| value as f32);
        }
        let visible = (0..cols).filter(|&column| !hidden[column]).count().max(1) as f32;
        let mut dimensions = vec![TaffyDimension::auto(); cols];
        for column in 0..cols {
            if hidden[column] {
                continue;
            }
            dimensions[column] = match widths[column] {
                Some(width) => TaffyDimension::length(width),
                None => TaffyDimension::percent((1.0 / visible) * 0.9999),
            };
        }
        for (column, &header) in headers.iter().enumerate() {
            if column >= cols || hidden[column] {
                plans.insert(header, TableChildPlan::Hidden);
            } else {
                plans.insert(header, TableChildPlan::Width(dimensions[column]));
            }
        }
        for &row in &rows {
            for (column, &cell) in snapshots[row].children.iter().enumerate() {
                if column >= cols || hidden[column] {
                    plans.insert(cell, TableChildPlan::Hidden);
                } else {
                    plans.insert(cell, TableChildPlan::Width(dimensions[column]));
                }
            }
        }
    }
    plans
}

/// One laid-out semantic node in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutBox {
    /// Border-box rectangle in window coordinates.
    pub rect: Rect,
    /// Content box (border box minus border and padding).
    pub content_rect: Rect,
    /// Intersection of all clipping ancestors' viewports, if any ancestor clips.
    pub clip: Option<Rect>,
    /// Current scroll offset for scrollable nodes (zero until scrolling is managed).
    pub scroll_offset: Point,
}

/// Complete layout snapshot for one semantic tree at a viewport size.
#[derive(Clone, Debug, Default)]
pub struct LayoutResult {
    pub viewport: Size,
    pub boxes: HashMap<String, LayoutBox>,
    /// Pre-order semantic traversal order including containers.
    pub order: Vec<String>,
    pub stats: TreeStats,
    /// Virtual list metrics for virtualized nodes keyed by semantic node id.
    pub virtual_metrics: HashMap<String, VirtualMetrics>,
}

/// Additional layout-engine counters (cumulative over the engine lifetime).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutStats {
    pub layout_runs: usize,
    pub cache_hits: usize,
    pub created_taffy_nodes: usize,
    pub reused_taffy_nodes: usize,
    pub updated_taffy_nodes: usize,
    pub removed_taffy_nodes: usize,
    pub text_measurements: usize,
}

#[derive(Clone, Debug)]
struct TaffyEntry {
    taffy_id: NodeId,
    signature: u64,
    children_keys: Vec<String>,
}

struct LeafMeasure {
    text: String,
    style: TextStyleSpec,
    description: Option<(String, TextStyleSpec)>,
    leading_inset: f32,
}

impl LeafMeasure {
    fn measure(&self, text_engine: &mut TextEngine, max_width: Option<f32>) -> TextMetrics {
        let available = max_width.map(|width| (width - self.leading_inset).max(0.0));
        let title = text_engine.measure(&self.text, &self.style, available);
        let mut width = title.width + self.leading_inset;
        let mut height = title.height;
        let mut line_count = title.line_count;
        if let Some((description, style)) = self.description.as_ref() {
            let desc = text_engine.measure(description, style, available);
            width = width.max(desc.width + self.leading_inset);
            height += 2.0 + desc.height;
            line_count += desc.line_count;
        }
        TextMetrics {
            width,
            height,
            line_count,
        }
    }
}

/// Taffy-backed layout engine with incremental node reuse and result caching.
pub struct LayoutEngine {
    reconciler: TreeReconciler,
    taffy: TaffyTree<()>,
    entries: HashMap<String, TaffyEntry>,
    tree_stats: TreeStats,
    layout_stats: LayoutStats,
    last_fingerprint: Option<u64>,
    last_theme_key: u64,
    last_viewport: Size,
    last_scrolls: HashMap<String, Point>,
    last_clip_flags: HashMap<String, bool>,
    last_result: Option<LayoutResult>,
    virtual_viewports: HashMap<String, f32>,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutEngine {
    pub fn new() -> Self {
        let mut taffy = TaffyTree::new();
        // Keep sub-pixel geometry like browsers. Taffy's default integer
        // rounding can shrink a hug-content box below its measured text width
        // (for example a Card or Button) and wrap single-line labels.
        taffy.disable_rounding();
        Self {
            reconciler: TreeReconciler::new(),
            taffy,
            entries: HashMap::new(),
            tree_stats: TreeStats::default(),
            layout_stats: LayoutStats::default(),
            last_fingerprint: None,
            last_theme_key: 0,
            last_viewport: Size::ZERO,
            last_scrolls: HashMap::new(),
            last_clip_flags: HashMap::new(),
            last_result: None,
            virtual_viewports: HashMap::new(),
        }
    }

    /// Reconcile and compute layout for `tree` at `viewport` (logical px).
    /// Reuses the existing Taffy tree for matching ids and returns the cached
    /// result when the tree fingerprint, theme revision and viewport are all
    /// unchanged.
    pub fn layout(
        &mut self,
        tree: &SemanticTree,
        theme: &WgpuTheme,
        text: &mut TextEngine,
        viewport: Size,
    ) -> LayoutResult {
        let empty = HashMap::new();
        self.layout_with_scroll(tree, theme, text, viewport, &empty)
    }

    /// Like [`LayoutEngine::layout`] but windows virtualized lists using
    /// `scroll_offsets` (keyed by scroll container node id) so only the
    /// visible overscanned rows are laid out.
    pub fn layout_with_scroll(
        &mut self,
        tree: &SemanticTree,
        theme: &WgpuTheme,
        text: &mut TextEngine,
        viewport: Size,
        scroll_offsets: &HashMap<String, Point>,
    ) -> LayoutResult {
        let stats = self.reconciler.reconcile(tree);
        self.tree_stats = stats.clone();
        let fingerprint = self.reconciler.fingerprint();
        let theme_key = theme_fingerprint(theme);
        let viewport = sanitize_viewport(viewport);
        // Only virtualized lists depend on scroll offsets for geometry. Regular
        // scroll containers translate painted content in the scene/input layers,
        // so their offsets must not invalidate the (expensive) layout result.
        let scroll_key: HashMap<String, Point> = scroll_offsets
            .iter()
            .filter(|(id, _)| tree.find(id).is_some_and(scroll_offset_affects_layout))
            .map(|(id, offset)| (id.clone(), *offset))
            .collect();

        if self.last_fingerprint == Some(fingerprint)
            && self.last_theme_key == theme_key
            && self.last_viewport == viewport
            && self.last_scrolls == scroll_key
        {
            if let Some(mut cached) = self.last_result.clone() {
                cached.viewport = viewport;
                cached.stats = stats;
                attach_scroll_offsets(&mut cached, scroll_offsets);
                refresh_scroll_clips(tree, &mut cached, &self.last_clip_flags, scroll_offsets);
                self.last_result = Some(cached.clone());
                self.layout_stats.cache_hits += 1;
                return cached;
            }
        }

        self.layout_stats.layout_runs += 1;
        let (result, clip_flags) =
            self.recompute(tree, theme, text, viewport, stats, scroll_offsets);
        self.last_fingerprint = Some(fingerprint);
        self.last_theme_key = theme_key;
        self.last_viewport = viewport;
        self.last_scrolls = scroll_key;
        self.last_clip_flags = clip_flags;
        self.last_result = Some(result.clone());
        result
    }

    pub fn tree_stats(&self) -> &TreeStats {
        &self.tree_stats
    }

    pub fn layout_stats(&self) -> &LayoutStats {
        &self.layout_stats
    }

    fn recompute(
        &mut self,
        tree: &SemanticTree,
        theme: &WgpuTheme,
        text: &mut TextEngine,
        viewport: Size,
        stats: TreeStats,
        scroll_offsets: &HashMap<String, Point>,
    ) -> (LayoutResult, HashMap<String, bool>) {
        let snapshots = flatten_tree(tree);
        let collapsed_hidden = collapsed_expansion_descendants(tree);
        let table_plans = table_child_plans(&snapshots);
        let mut command_hidden: HashSet<usize> = HashSet::new();
        for snapshot in &snapshots {
            if snapshot.node.role != Role::CommandPalette {
                continue;
            }
            let query = snapshot
                .node
                .value
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if query.is_empty() {
                continue;
            }
            for &child_index in &snapshot.children {
                let child = &snapshots[child_index];
                if child.node.role == Role::Button
                    && !child.node.label.to_lowercase().contains(&query)
                {
                    command_hidden.insert(child_index);
                }
            }
        }
        let mut new_keys = HashSet::with_capacity(snapshots.len());
        for snapshot in &snapshots {
            new_keys.insert(snapshot.key.clone());
        }

        let last_virtual_viewports = self.virtual_viewports.clone();
        let mut virtual_metrics_by_key: HashMap<String, VirtualMetrics> = HashMap::new();
        let mut virtual_by_node_id: HashMap<String, VirtualMetrics> = HashMap::new();
        let mut virtual_child_tops: HashMap<usize, (f32, f32)> = HashMap::new();
        for snapshot in &snapshots {
            let node = snapshot.node;
            if !is_virtual_node(node) {
                continue;
            }
            let compiled = resolve_compiled(theme, node);
            let spec = list_spec(node);
            let item_height = spec.item_height.unwrap_or(36.0);
            let viewport_height = virtual_viewport_height(
                node,
                &compiled,
                viewport,
                last_virtual_viewports.get(&node.id).copied(),
            );
            let offset_y = scroll_offsets
                .get(&node.id)
                .map(|point| point.y)
                .unwrap_or(0.0);
            let metrics = compute_virtual_metrics(
                node.children.len(),
                item_height,
                viewport_height,
                offset_y,
                VIRTUAL_OVERSCAN,
            );
            for (local_index, &child_index) in snapshot.children.iter().enumerate() {
                if local_index >= metrics.start_index && local_index < metrics.end_index {
                    virtual_child_tops
                        .insert(child_index, (local_index as f32 * item_height, item_height));
                }
            }
            virtual_metrics_by_key.insert(snapshot.key.clone(), metrics.clone());
            virtual_by_node_id.insert(node.id.clone(), metrics);
        }

        let LayoutEngine {
            taffy,
            entries,
            layout_stats,
            virtual_viewports,
            ..
        } = self;

        // Remove Taffy nodes whose semantic ids disappeared.
        let removed_keys: Vec<String> = entries
            .keys()
            .filter(|key| !new_keys.contains(*key))
            .cloned()
            .collect();
        for key in removed_keys {
            if let Some(entry) = entries.remove(&key) {
                let _ = taffy.remove(entry.taffy_id);
                layout_stats.removed_taffy_nodes += 1;
            }
        }

        let mut created_ids: HashSet<NodeId> = HashSet::new();
        let mut updated_ids: HashSet<NodeId> = HashSet::new();
        let mut leaf_measures: HashMap<NodeId, LeafMeasure> = HashMap::new();
        let mut clip_flags = vec![false; snapshots.len()];

        for (index, snapshot) in snapshots.iter().enumerate() {
            let node = snapshot.node;
            let compiled = resolve_compiled(theme, node);
            // Overlay children (tooltip, popover, …) are hoisted to the root by
            // the overlay layout pass; they must not suppress a control's own
            // label measurement (e.g. a Button with a Tooltip child).
            let has_children = snapshot
                .children
                .iter()
                .any(|&child| !overlay::is_overlay_role(snapshots[child].node.role));
            let parent_role = snapshot.parent.map(|parent| snapshots[parent].node.role);
            let mut taffy_style =
                build_node_style(node, &compiled, theme, index == 0, parent_role, viewport);
            if matches!(
                node.role,
                Role::Dialog
                    | Role::ConfirmDialog
                    | Role::Drawer
                    | Role::BottomSheet
                    | Role::Popover
                    | Role::HoverCard
                    | Role::CommandPalette
                    | Role::Toast
            ) {
                if let Some((top, right, bottom, left)) = overlay_layout_padding(node, theme, text)
                {
                    taffy_style.padding = taffy::Rect {
                        left: LengthPercentage::length(left),
                        right: LengthPercentage::length(right),
                        top: LengthPercentage::length(top),
                        bottom: LengthPercentage::length(bottom),
                    };
                }
            }
            if node.role == Role::Card {
                let base_top = compiled
                    .padding
                    .as_ref()
                    .and_then(|padding| padding.top)
                    .map(|dim| match dim {
                        ResolvedDimension::Px(value) => value.max(0.0),
                        ResolvedDimension::Percent(_) => 0.0,
                    })
                    .unwrap_or(24.0);
                let title = !node.label.trim().is_empty();
                taffy_style.padding.top =
                    LengthPercentage::length(base_top + if title { 24.0 + 16.0 } else { 0.0 });
            }
            if command_hidden.contains(&index) {
                taffy_style.display = Display::None;
            }
            if let Some(plan) = table_plans.get(&index) {
                match plan {
                    TableChildPlan::Hidden => {
                        taffy_style.display = Display::None;
                    }
                    TableChildPlan::Width(width) => {
                        taffy_style.flex_direction = FlexDirection::Row;
                        taffy_style.size.width = *width;
                        taffy_style.flex_shrink = 0.0;
                        taffy_style.flex_grow = 0.0;
                        taffy_style.flex_basis = TaffyDimension::auto();
                    }
                }
            }
            if collapsed_hidden.contains(&node.id) {
                taffy_style.display = Display::None;
            }
            if node.role == Role::AppBar && !node.label.trim().is_empty() {
                let mut title_style = TextStyleSpec::from_compiled(&compiled, theme);
                title_style.families = theme.font_families(crate::theme::FontRole::Body);
                title_style.size = 14.0;
                title_style.weight = 600;
                title_style.line_height = 1.4;
                title_style.letter_spacing = -0.14;
                let title_width = text
                    .measure(node.label.trim(), &title_style, None)
                    .width
                    .max(0.0);
                let base_left = compiled
                    .padding
                    .as_ref()
                    .and_then(|padding| padding.left)
                    .map(|dim| match dim {
                        ResolvedDimension::Px(value) => value.max(0.0),
                        ResolvedDimension::Percent(_) => 0.0,
                    })
                    .unwrap_or(16.0);
                taffy_style.padding.left = LengthPercentage::length(base_left + title_width + 12.0);
                taffy_style.justify_content = JustifyContent::FLEX_END;
            }
            let (field_top, field_bottom) = field_wrapper_metrics(node);
            if field_top > 0.0 {
                taffy_style.margin.top = LengthPercentageAuto::length(field_top);
            }
            if field_bottom > 0.0 {
                taffy_style.margin.bottom = LengthPercentageAuto::length(field_bottom);
            }
            let (field_field_top, field_field_bottom) = form_field_metrics(node);
            if field_field_top > 0.0 {
                taffy_style.padding.top = LengthPercentage::length(field_field_top);
            }
            if field_field_bottom > 0.0 {
                taffy_style.padding.bottom = LengthPercentage::length(field_field_bottom);
            }
            if let Some(metrics) = virtual_metrics_by_key.get(&snapshot.key) {
                let explicit_height = compiled.height.is_some() || box_spec(node).height.is_some();
                let flex_fills =
                    compiled.flex_1 == Some(true) || compiled.grow.is_some_and(|grow| grow > 0.0);
                if !explicit_height && !flex_fills {
                    taffy_style.size.height =
                        TaffyDimension::length(metrics.viewport_height.max(0.0));
                }
                if compiled.max_height.is_none() && box_spec(node).max_height.is_none() {
                    if let Some(max_height) = list_spec(node).max_height {
                        taffy_style.max_size.height = dimension_to_lpa(max_height);
                    }
                }
                taffy_style.flex_direction = FlexDirection::Column;
                taffy_style.overflow.y = TaffyOverflow::Scroll;
            }
            if let Some(&(top, item_height)) = virtual_child_tops.get(&index) {
                taffy_style.position = Position::Absolute;
                taffy_style.inset.left = LengthPercentageAuto::length(0.0);
                taffy_style.inset.top = LengthPercentageAuto::length(top);
                taffy_style.inset.right = LengthPercentageAuto::auto();
                taffy_style.inset.bottom = LengthPercentageAuto::auto();
                let box_constraints = box_spec(node);
                if compiled.width.is_none() && box_constraints.width.is_none() {
                    taffy_style.size.width = TaffyDimension::percent(1.0);
                }
                if compiled.height.is_none() && box_constraints.height.is_none() {
                    taffy_style.size.height = TaffyDimension::length(item_height);
                }
                taffy_style.flex_shrink = 0.0;
            }
            if matches!(parent_role, Some(Role::Scroll | Role::List)) && compiled.shrink.is_none() {
                // Scroll/list content must be able to overflow its viewport instead of
                // shrinking to fit the bounded max height/width.
                taffy_style.flex_shrink = 0.0;
            }
            clip_flags[index] = role_clips_children(node.role)
                || virtual_metrics_by_key.contains_key(&snapshot.key)
                || taffy_style.overflow.x != TaffyOverflow::Visible
                || taffy_style.overflow.y != TaffyOverflow::Visible;

            let leaf_text = if has_children {
                None
            } else {
                display_text(node).filter(|text| !text.is_empty())
            };
            let choice_role = matches!(node.role, Role::Checkbox | Role::Radio | Role::Switch);
            let leaf_measure = if choice_role && !has_children {
                let mut title_style = TextStyleSpec::from_compiled(&compiled, theme);
                title_style.families = theme.font_families(crate::theme::FontRole::Body);
                title_style.size = 14.0;
                title_style.weight = 500;
                title_style.line_height = 1.5;
                title_style.letter_spacing = -0.07;
                title_style.color = theme.foreground();
                let description = node
                    .description
                    .as_deref()
                    .map(str::trim)
                    .filter(|description| !description.is_empty())
                    .map(|description| {
                        let mut desc_style = title_style.clone();
                        desc_style.size = 12.5;
                        desc_style.weight = 400;
                        desc_style.line_height = 1.55;
                        desc_style.letter_spacing = 0.0;
                        desc_style.color =
                            theme.token_color_or("--text-secondary", theme.muted_foreground());
                        (description.to_string(), desc_style)
                    });
                Some(LeafMeasure {
                    text: node.label.trim().to_string(),
                    style: title_style,
                    description,
                    leading_inset: if node.role == Role::Switch {
                        56.0
                    } else {
                        32.0
                    },
                })
            } else {
                leaf_text.as_ref().map(|text| {
                    let style = TextStyleSpec::from_compiled(&compiled, theme);
                    let description = if node.role == Role::ListItem {
                        node.description
                            .as_deref()
                            .map(str::trim)
                            .filter(|description| !description.is_empty())
                            .map(|description| {
                                let mut desc_style = style.clone();
                                desc_style.size = 12.5;
                                desc_style.weight = 400;
                                desc_style.line_height = 1.4;
                                desc_style.letter_spacing = 0.0;
                                desc_style.color = theme
                                    .token_color_or("--text-secondary", theme.muted_foreground());
                                (description.to_string(), desc_style)
                            })
                    } else {
                        None
                    };
                    LeafMeasure {
                        text: text.clone(),
                        style,
                        description,
                        leading_inset: match node.role {
                            Role::Status => 14.0,
                            Role::RefreshIndicator => 24.0,
                            _ => 0.0,
                        },
                    }
                })
            };
            let signature_text = leaf_measure
                .as_ref()
                .map(|leaf| {
                    let description = leaf
                        .description
                        .as_ref()
                        .map(|(text, _)| text.as_str())
                        .unwrap_or("");
                    format!("{}\u{1f}{description}", leaf.text)
                })
                .or_else(|| leaf_text.clone());
            let signature = layout_signature(&taffy_style, signature_text.as_deref(), &compiled);

            if let Some(entry) = entries.get_mut(&snapshot.key) {
                layout_stats.reused_taffy_nodes += 1;
                let taffy_id = entry.taffy_id;
                if entry.signature != signature {
                    entry.signature = signature;
                    let _ = taffy.set_style(taffy_id, taffy_style);
                    let _ = taffy.mark_dirty(taffy_id);
                    updated_ids.insert(taffy_id);
                }
                if let Some(measure) = leaf_measure {
                    leaf_measures.insert(taffy_id, measure);
                }
            } else if let Ok(taffy_id) = taffy.new_leaf(taffy_style) {
                layout_stats.created_taffy_nodes += 1;
                created_ids.insert(taffy_id);
                entries.insert(
                    snapshot.key.clone(),
                    TaffyEntry {
                        taffy_id,
                        signature,
                        children_keys: Vec::new(),
                    },
                );
                if let Some(measure) = leaf_measure {
                    leaf_measures.insert(taffy_id, measure);
                }
            }
        }

        let clip_flags_by_id: HashMap<String, bool> = snapshots
            .iter()
            .enumerate()
            .map(|(index, snapshot)| (snapshot.node.id.clone(), clip_flags[index]))
            .collect();

        let root_overlay_indices: Vec<usize> = snapshots
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, snapshot)| overlay::is_overlay_role(snapshot.node.role))
            .map(|(index, _)| index)
            .collect();

        // Sync child lists/reorderings. Overlay nodes are attached to the root
        // (outside normal flow) so they do not affect sibling layout and are
        // measured against the full viewport. Virtual nodes only attach their
        // visible window of children.
        for (snap_index, snapshot) in snapshots.iter().enumerate() {
            let is_root = snap_index == 0;
            let virtual_range = virtual_metrics_by_key
                .get(&snapshot.key)
                .map(|metrics| (metrics.start_index, metrics.end_index));
            let mut child_indices = Vec::new();
            for (local_index, &child_index) in snapshot.children.iter().enumerate() {
                if let Some((start, end)) = virtual_range {
                    if local_index < start || local_index >= end {
                        continue;
                    }
                }
                if overlay::is_overlay_role(snapshots[child_index].node.role) {
                    continue;
                }
                child_indices.push(child_index);
            }
            if is_root {
                child_indices.extend(root_overlay_indices.iter().copied());
            }
            let child_keys: Vec<String> = child_indices
                .iter()
                .map(|&child_index| snapshots[child_index].key.clone())
                .collect();
            let child_ids: Vec<NodeId> = child_indices
                .iter()
                .filter_map(|&child_index| {
                    entries
                        .get(&snapshots[child_index].key)
                        .map(|entry| entry.taffy_id)
                })
                .collect();
            if let Some(entry) = entries.get_mut(&snapshot.key) {
                if entry.children_keys != child_keys {
                    let _ = taffy.set_children(entry.taffy_id, &child_ids);
                    entry.children_keys = child_keys;
                    if !created_ids.contains(&entry.taffy_id) {
                        updated_ids.insert(entry.taffy_id);
                    }
                }
            }
        }
        layout_stats.updated_taffy_nodes += updated_ids.len();

        let Some(root_id) = entries.get(&snapshots[0].key).map(|entry| entry.taffy_id) else {
            return (
                LayoutResult {
                    viewport,
                    boxes: HashMap::new(),
                    order: Vec::new(),
                    stats,
                    virtual_metrics: HashMap::new(),
                },
                clip_flags_by_id,
            );
        };

        let mut text_measurements = 0usize;
        let available = TaffySize {
            width: AvailableSpace::Definite(viewport.width),
            height: AvailableSpace::Definite(viewport.height),
        };
        let _ = taffy.compute_layout_with_measure(
            root_id,
            available,
            |inputs, node_id, _context, style| {
                if let Some(leaf) = leaf_measures.get(&node_id) {
                    compute_leaf_layout(
                        inputs,
                        style,
                        |_, _| 0.0,
                        |known, space| {
                            text_measurements += 1;
                            let max_width = known
                                .width
                                .or_else(|| space.width.into_option())
                                .filter(|width| width.is_finite())
                                .map(|width| width.max(0.0));
                            let metrics = leaf.measure(text, max_width);
                            TaffySize {
                                width: metrics.width,
                                height: metrics.height,
                            }
                        },
                    )
                } else {
                    compute_leaf_layout(inputs, style, |_, _| 0.0, |_, _| TaffySize::ZERO)
                }
            },
        );
        layout_stats.text_measurements += text_measurements;

        let mut boxes = HashMap::with_capacity(snapshots.len());
        let mut order = Vec::with_capacity(snapshots.len());
        if !snapshots.is_empty() {
            let mut collector = BoxCollector {
                snapshots: &snapshots,
                entries,
                taffy,
                clip_flags: &clip_flags,
                virtual_metrics: &virtual_metrics_by_key,
                scroll_offsets,
                boxes: &mut boxes,
                order: &mut order,
            };
            collector.collect(0, Point::ZERO, None, Point::ZERO);
        }

        post_process_overlays(&snapshots, &mut boxes, theme, viewport);

        compute_internal_scroll_metrics(
            &snapshots,
            &mut boxes,
            theme,
            text,
            scroll_offsets,
            &virtual_metrics_by_key,
            &mut virtual_by_node_id,
        );

        for id in virtual_by_node_id.keys() {
            if let Some(layout_box) = boxes.get(id) {
                if layout_box.rect.height.is_finite() && layout_box.rect.height > 0.0 {
                    virtual_viewports.insert(id.clone(), layout_box.rect.height);
                }
            }
        }

        // Scrollable containers that are not virtualized still expose their
        // input scroll offset on the layout box for scene translation.
        for (id, offset) in scroll_offsets {
            if virtual_metrics_by_key.contains_key(id) || virtual_by_node_id.contains_key(id) {
                continue;
            }
            if let Some(layout_box) = boxes.get_mut(id) {
                if offset.x.is_finite() && offset.y.is_finite() {
                    layout_box.scroll_offset = *offset;
                }
            }
        }

        (
            LayoutResult {
                viewport,
                boxes,
                order,
                stats,
                virtual_metrics: virtual_by_node_id,
            },
            clip_flags_by_id,
        )
    }
}

/// Applies non-virtual scroll offsets to layout boxes for scene/input layers.
fn attach_scroll_offsets(layout: &mut LayoutResult, scroll_offsets: &HashMap<String, Point>) {
    for (id, offset) in scroll_offsets {
        if layout.virtual_metrics.contains_key(id) {
            continue;
        }
        if let Some(layout_box) = layout.boxes.get_mut(id) {
            if offset.x.is_finite() && offset.y.is_finite() {
                layout_box.scroll_offset = *offset;
            }
        }
    }
}

/// Recomputes screen-space clip rectangles when regular scroll offsets change
/// without rerunning Taffy layout. `LayoutBox::clip` is stored in painted
/// coordinates, so cached geometry alone is not enough: descendants of a
/// clipping container inside a scroll viewport must move their clip with the
/// scrolled container.
fn refresh_scroll_clips(
    tree: &SemanticTree,
    layout: &mut LayoutResult,
    clip_flags: &HashMap<String, bool>,
    scroll_offsets: &HashMap<String, Point>,
) {
    fn walk(
        node: &Node,
        layout: &mut LayoutResult,
        clip_flags: &HashMap<String, bool>,
        scroll_offsets: &HashMap<String, Point>,
        inherited_clip: Option<Rect>,
        ancestor_scroll: Point,
    ) {
        let Some(layout_box) = layout.boxes.get(&node.id) else {
            return;
        };
        let rect = layout_box.rect;
        let virtual_scroll = layout
            .virtual_metrics
            .get(&node.id)
            .map(|metrics| Point::new(0.0, metrics.offset_y));
        let is_overlay = overlay::is_overlay_role(node.role);
        let (inherited_clip, ancestor_scroll) = if is_overlay {
            (None, Point::ZERO)
        } else {
            (inherited_clip, ancestor_scroll)
        };
        let own_scroll = virtual_scroll
            .or_else(|| scroll_offsets.get(&node.id).copied())
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .unwrap_or(Point::ZERO);
        if let Some(layout_box) = layout.boxes.get_mut(&node.id) {
            layout_box.clip = inherited_clip;
            layout_box.scroll_offset = own_scroll;
        }
        let painted_rect = rect.translate(-ancestor_scroll.x, -ancestor_scroll.y);
        let child_clip = if clip_flags.get(&node.id).copied().unwrap_or(false) {
            Some(match inherited_clip {
                Some(clip) => intersect_rect(clip, painted_rect),
                None => painted_rect,
            })
        } else {
            inherited_clip
        };
        let child_ancestor_scroll = Point::new(
            ancestor_scroll.x + own_scroll.x,
            ancestor_scroll.y + own_scroll.y,
        );
        for child in &node.children {
            if layout.boxes.contains_key(&child.id) {
                walk(
                    child,
                    layout,
                    clip_flags,
                    scroll_offsets,
                    child_clip,
                    child_ancestor_scroll,
                );
            }
        }
    }

    walk(
        &tree.root,
        layout,
        clip_flags,
        scroll_offsets,
        None,
        Point::ZERO,
    );
}

struct BoxCollector<'a> {
    snapshots: &'a [TreeSnapshot<'a>],
    entries: &'a HashMap<String, TaffyEntry>,
    taffy: &'a TaffyTree<()>,
    clip_flags: &'a [bool],
    virtual_metrics: &'a HashMap<String, VirtualMetrics>,
    scroll_offsets: &'a HashMap<String, Point>,
    boxes: &'a mut HashMap<String, LayoutBox>,
    order: &'a mut Vec<String>,
}

impl BoxCollector<'_> {
    fn collect(
        &mut self,
        index: usize,
        origin: Point,
        inherited_clip: Option<Rect>,
        ancestor_scroll: Point,
    ) {
        let Some(snapshot) = self.snapshots.get(index) else {
            return;
        };
        let Some(entry) = self.entries.get(&snapshot.key) else {
            return;
        };
        let Ok(layout) = self.taffy.layout(entry.taffy_id) else {
            return;
        };
        let is_overlay = overlay::is_overlay_role(snapshot.node.role);
        let (origin, inherited_clip, ancestor_scroll) = if is_overlay {
            (Point::ZERO, None, Point::ZERO)
        } else {
            (origin, inherited_clip, ancestor_scroll)
        };

        let rect = Rect::new(
            origin.x + layout.location.x,
            origin.y + layout.location.y,
            layout.size.width.max(0.0),
            layout.size.height.max(0.0),
        );
        let inset_left = layout.border.left + layout.padding.left;
        let inset_top = layout.border.top + layout.padding.top;
        let inset_right = layout.border.right + layout.padding.right;
        let inset_bottom = layout.border.bottom + layout.padding.bottom;
        let content_rect = Rect::new(
            rect.x + inset_left,
            rect.y + inset_top,
            (rect.width - inset_left - inset_right).max(0.0),
            (rect.height - inset_top - inset_bottom).max(0.0),
        );
        let virtual_metric = self.virtual_metrics.get(&snapshot.key);
        let scroll_offset = virtual_metric
            .map(|metrics| Point::new(0.0, metrics.offset_y))
            .or_else(|| self.scroll_offsets.get(&snapshot.node.id).copied())
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .unwrap_or(Point::ZERO);

        self.boxes.insert(
            snapshot.node.id.clone(),
            LayoutBox {
                rect,
                content_rect,
                clip: inherited_clip,
                scroll_offset,
            },
        );
        self.order.push(snapshot.node.id.clone());

        // Clips live in painted/screen coordinates. The node rect is stored in
        // model coordinates and translated by ancestor scroll offsets at paint
        // time, so intersect the painted rect with the inherited clip.
        let painted_rect = rect.translate(-ancestor_scroll.x, -ancestor_scroll.y);
        let child_clip = if self.clip_flags.get(index).copied().unwrap_or(false) {
            Some(match inherited_clip {
                Some(clip) => intersect_rect(clip, painted_rect),
                None => painted_rect,
            })
        } else {
            inherited_clip
        };
        let child_ancestor_scroll = Point::new(
            ancestor_scroll.x + scroll_offset.x,
            ancestor_scroll.y + scroll_offset.y,
        );
        if let Some(metrics) = virtual_metric {
            let start = metrics.start_index.min(snapshot.children.len());
            let end = metrics.end_index.min(snapshot.children.len()).max(start);
            for &child_index in &snapshot.children[start..end] {
                self.collect(
                    child_index,
                    Point::new(rect.x, rect.y),
                    child_clip,
                    child_ancestor_scroll,
                );
            }
        } else {
            for &child_index in &snapshot.children {
                self.collect(
                    child_index,
                    Point::new(rect.x, rect.y),
                    child_clip,
                    child_ancestor_scroll,
                );
            }
        }
    }
}

/// Computes vertical scroll metrics for roles that scroll internal content
/// (code viewers and rich text) rather than virtualising child rows.
fn compute_internal_scroll_metrics(
    snapshots: &[TreeSnapshot<'_>],
    boxes: &mut HashMap<String, LayoutBox>,
    theme: &WgpuTheme,
    text: &mut TextEngine,
    scroll_offsets: &HashMap<String, Point>,
    virtual_metrics: &HashMap<String, VirtualMetrics>,
    virtual_by_node_id: &mut HashMap<String, VirtualMetrics>,
) {
    for snapshot in snapshots {
        let node = snapshot.node;
        if !matches!(node.role, Role::CodeViewer | Role::RichText) {
            continue;
        }
        if virtual_metrics.contains_key(&snapshot.key) {
            continue;
        }
        let Some(layout_box) = boxes.get(&node.id).cloned() else {
            continue;
        };
        let viewport_height = layout_box.rect.height.max(0.0);
        let total_height =
            internal_content_height(node, theme, text, layout_box.rect.width.max(1.0));
        let offset_y = scroll_offsets
            .get(&node.id)
            .map(|point| point.y)
            .filter(|value| value.is_finite())
            .unwrap_or(0.0);
        let metrics = compute_virtual_metrics(1, total_height, viewport_height, offset_y, 0);
        if let Some(box_mut) = boxes.get_mut(&node.id) {
            box_mut.scroll_offset = Point::new(0.0, metrics.offset_y);
        }
        virtual_by_node_id.insert(node.id.clone(), metrics);
    }
}

/// Shared constants for code viewer layout metrics.
pub(crate) const CODE_VIEWER_LINE_HEIGHT: f32 = 19.0;
pub(crate) const CODE_VIEWER_PADDING: f32 = 8.0;

fn internal_content_height(
    node: &Node,
    theme: &WgpuTheme,
    text: &mut TextEngine,
    width: f32,
) -> f32 {
    match node.role {
        Role::CodeViewer => {
            let raw = node
                .value
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| node.label.clone());
            if raw.trim().is_empty() {
                return 0.0;
            }
            let description = node.description.as_deref().unwrap_or("");
            let diff_mode = description
                .split_whitespace()
                .any(|token| token.eq_ignore_ascii_case("diff"));
            let language = crate::content::language_from_description(description)
                .unwrap_or_else(|| "text".to_string());
            let lines = crate::content::parse_code_lines(&raw, &language, diff_mode);
            if lines.is_empty() {
                return 0.0;
            }
            CODE_VIEWER_PADDING * 2.0 + lines.len() as f32 * CODE_VIEWER_LINE_HEIGHT
        }
        Role::RichText => {
            let source = node
                .value
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| node.label.clone());
            if source.trim().is_empty() {
                return 0.0;
            }
            let blocks = crate::content::parse_markdown_blocks(&source);
            let compiled = resolve_compiled(theme, node);
            let mut base = TextStyleSpec::from_compiled(&compiled, theme);
            base.size = 12.5;
            base.weight = 400;
            rich_text_content_height(text, &blocks, width.max(1.0), &base)
        }
        _ => 0.0,
    }
}

fn rich_text_content_height(
    text: &mut TextEngine,
    blocks: &[crate::content::MarkdownBlock],
    width: f32,
    base: &TextStyleSpec,
) -> f32 {
    let line_h = (base.size * base.line_height.max(1.2)).max(15.0);
    let mut y = 0.0f32;
    for block in blocks {
        match block {
            crate::content::MarkdownBlock::Heading {
                level,
                text: content,
            } => {
                let size = match level {
                    1 => 21.0,
                    2 => 18.0,
                    3 => 16.0,
                    _ => 14.0,
                };
                let mut style = base.clone();
                style.size = size;
                style.weight = 700;
                style.line_height = 1.25;
                let h = text
                    .measure(content, &style, Some(width))
                    .height
                    .max(size * 1.2);
                y += h + 6.0;
            }
            crate::content::MarkdownBlock::Paragraph(content) => {
                let h = text.measure(content, base, Some(width)).height.max(line_h);
                y += h + 6.0;
            }
            crate::content::MarkdownBlock::Bullet(content) => {
                let h = text
                    .measure(content, base, Some((width - 16.0).max(4.0)))
                    .height
                    .max(line_h);
                y += h + 4.0;
            }
            crate::content::MarkdownBlock::Numbered { text: content, .. } => {
                let h = text
                    .measure(content, base, Some((width - 26.0).max(4.0)))
                    .height
                    .max(line_h);
                y += h + 4.0;
            }
            crate::content::MarkdownBlock::CodeBlock { text: content, .. } => {
                let lines = content.split('\n').count().max(1);
                y += 16.0 + lines as f32 * 16.0 + 8.0;
            }
            crate::content::MarkdownBlock::Quote(content) => {
                let h = text
                    .measure(content, base, Some((width - 14.0).max(4.0)))
                    .height
                    .max(line_h);
                y += h + 6.0;
            }
            crate::content::MarkdownBlock::Rule => y += 12.0,
            crate::content::MarkdownBlock::Table { headers, rows } => {
                if headers.is_empty() {
                    continue;
                }
                y += (1 + rows.len()) as f32 * 18.0 + 3.0 + 6.0;
            }
        }
    }
    y
}

/// Roles whose HTML renderer wraps the control in a `.field` column with an
/// external label/hint row and optional error line.
pub(crate) fn field_wrapper_role(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::Textarea
            | Role::NumberInput
            | Role::Search
            | Role::Combobox
            | Role::TimePicker
            | Role::ColorPicker
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
            | Role::MultiSelect
    )
}

/// Free-form hint text rendered beside the field label / as placeholder.
pub(crate) fn field_wrapper_hint(node: &Node) -> String {
    if matches!(
        node.role,
        Role::TextInput | Role::Textarea | Role::Search | Role::Combobox | Role::MultiSelect
    ) {
        node.compile_props().free_text().trim().to_string()
    } else {
        String::new()
    }
}

/// Vertical space reserved above/below a wrapped control for the label row
/// (21px + 6px gap) and error row (6px gap + 18px line).
pub(crate) fn field_wrapper_metrics(node: &Node) -> (f32, f32) {
    if !field_wrapper_role(node.role) {
        return (0.0, 0.0);
    }
    let has_top = !node.label.trim().is_empty() || !field_wrapper_hint(node).is_empty();
    let has_error = node
        .state
        .invalid
        .as_deref()
        .map(str::trim)
        .is_some_and(|message| !message.is_empty());
    (
        if has_top { 27.0 } else { 0.0 },
        if has_error { 24.0 } else { 0.0 },
    )
}

/// Vertical space reserved for a `FormField` container's flow label row and
/// error row (children sit between them).
pub(crate) fn form_field_metrics(node: &Node) -> (f32, f32) {
    if node.role != Role::FormField {
        return (0.0, 0.0);
    }
    let has_top = !node.label.trim().is_empty()
        || node
            .description
            .as_deref()
            .map(str::trim)
            .is_some_and(|text| !text.is_empty());
    let has_error = node
        .state
        .invalid
        .as_deref()
        .map(str::trim)
        .is_some_and(|message| !message.is_empty());
    (
        if has_top { 27.0 } else { 0.0 },
        if has_error { 24.0 } else { 0.0 },
    )
}

fn overlay_is_primary(node: &Node) -> bool {
    let label = node.label.to_ascii_lowercase();
    node.id.ends_with("/primary")
        || node.id.ends_with("/new")
        || label.starts_with("save")
        || label.starts_with("create")
        || label.starts_with("new ")
}

/// Full padding override for overlay roles whose HTML anatomy is a flow of
/// header/body/footer rows rather than a single padded surface.
fn overlay_layout_padding(
    node: &Node,
    theme: &WgpuTheme,
    text: &mut TextEngine,
) -> Option<(f32, f32, f32, f32)> {
    let has_children = !node.children.is_empty();
    let label = !node.label.trim().is_empty();
    let description = node
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match node.role {
        Role::Dialog => {
            let has_footer = node.children.iter().any(|child| child.role == Role::Button);
            let title_h = if label { 18.0 * 1.4 } else { 0.0 };
            let top = 24.0 + 18.0 + if label { 8.0 + title_h } else { 0.0 } + 16.0;
            let bottom = 24.0 + if has_footer { 16.0 + 36.0 } else { 0.0 };
            Some((top, 24.0, bottom, 24.0))
        }
        Role::ConfirmDialog => {
            let title_h = 17.0 * 1.5;
            let message_h = if description.is_some() {
                13.5 * 1.6
            } else {
                0.0
            };
            let mut top = 24.0 + title_h;
            if description.is_some() {
                top += 12.0 + message_h;
            }
            let has_actions = has_children;
            if has_actions {
                top += 12.0 + 8.0;
            }
            let bottom = 24.0 + if has_actions { 36.0 } else { 0.0 };
            Some((top, 24.0, bottom, 24.0))
        }
        Role::Drawer => {
            let title_h = if label { 24.0 * 1.12 } else { 0.0 };
            let top = 24.0 + 18.0 + 12.0 + title_h + 24.0 + 1.0;
            Some((top, 24.0, 32.0, 24.0))
        }
        Role::BottomSheet => {
            let title_h = 19.0 * 1.5;
            let subtitle_h = if description.is_some() {
                8.0 + 13.0 * 1.5
            } else {
                0.0
            };
            let top = 24.0 + title_h + subtitle_h + 16.0 + 1.0 + 16.0;
            Some((top, 24.0, 24.0, 24.0))
        }
        Role::Popover | Role::HoverCard => {
            let title_h = if label { 13.0 * 1.5 } else { 0.0 };
            let desc_h = if description.is_some() {
                12.5 * 1.55
            } else {
                0.0
            };
            let mut header = 0.0;
            if label {
                header += title_h;
            }
            if description.is_some() {
                if header > 0.0 {
                    header += 8.0;
                }
                header += desc_h;
            }
            if has_children && header > 0.0 {
                header += 8.0;
            }
            Some((4.0 + header, 4.0, 4.0, 4.0))
        }
        Role::CommandPalette => {
            let top = 12.0 + 36.0 + if has_children { 8.0 } else { 0.0 };
            Some((top, 12.0, 12.0, 12.0))
        }
        Role::Toast => {
            let mut hint_style = TextStyleSpec {
                families: theme.font_families(crate::theme::FontRole::Mono),
                size: 10.0,
                weight: 400,
                line_height: 1.35,
                letter_spacing: 0.7,
                text_transform: trel_core::TextTransform::Uppercase,
                ..TextStyleSpec::default()
            };
            hint_style.color = theme.muted_foreground();
            let hint_w = text
                .measure("CLICK TO DISMISS", &hint_style, None)
                .width
                .max(0.0);
            let left = 16.0 + 6.0 + 12.0;
            let right = 16.0 + 12.0 + 4.0 + 1.0 + 12.0 + hint_w;
            Some((12.0, right, 12.0, left))
        }
        _ => None,
    }
}

/// Returns the ids of descendants hidden by a collapsed `ExpansionTile`.
pub(crate) fn collapsed_expansion_descendants(tree: &SemanticTree) -> HashSet<String> {
    fn walk(node: &Node, hidden: bool, out: &mut HashSet<String>) {
        let expanded_hidden = matches!(
            node.role,
            Role::BottomSheet | Role::ConfirmDialog | Role::PopupMenu | Role::ContextMenu
        ) && node.state.expanded == Some(false);
        let panel_hidden = node.role == Role::TabPanel && !node.state.selected;
        if hidden || expanded_hidden || panel_hidden {
            out.insert(node.id.clone());
        }
        let child_hidden = hidden
            || expanded_hidden
            || panel_hidden
            || (node.role == Role::MultiSelect && node.state.expanded == Some(false))
            || (node.role == Role::ExpansionTile && node.state.expanded != Some(true))
            || (node.role == Role::ListItem && node.state.expanded == Some(false));
        for child in &node.children {
            walk(child, child_hidden, out);
        }
    }
    let mut out = HashSet::new();
    walk(&tree.root, false, &mut out);
    out
}

/// Whether changing this node's scroll offset must run layout again.
///
/// Virtualized row lists reposition their visible child window and code/rich
/// text containers recompute internal scroll metrics. Ordinary `Scroll`
/// containers only translate painted content and clip it at scene time, so
/// their offsets can reuse the cached layout geometry.
fn scroll_offset_affects_layout(node: &Node) -> bool {
    matches!(node.role, Role::CodeViewer | Role::RichText) || is_virtual_node(node)
}

fn is_virtual_node(node: &Node) -> bool {
    if !matches!(node.role, Role::List | Role::Table | Role::TreeView) {
        return false;
    }
    let props = node.compile_props();
    let explicit_item_height = props.get("item-h").is_some()
        || node.description.as_deref().is_some_and(|description| {
            description
                .split_whitespace()
                .any(|token| token == "item-h" || token.starts_with("item-h="))
        });
    if explicit_item_height || node.children.len() > 32 {
        return true;
    }
    let marked_virtual = props.has_flag("virtual")
        || node.description.as_deref().is_some_and(|description| {
            description
                .split_whitespace()
                .any(|token| token == "virtual" || token.starts_with("virtual="))
        });
    // Fixed-row virtualization positions children by index * item height.
    // Only apply it to uniform leaf rows when no explicit item height is
    // given; complex scroll content (for example chat messages with varying
    // heights) must stay in normal flow and use the scroll container instead.
    marked_virtual
        && !node.children.is_empty()
        && node.children.iter().all(|child| child.children.is_empty())
}

fn virtual_viewport_height(
    node: &Node,
    compiled: &CompiledStyle,
    viewport: Size,
    last_measured: Option<f32>,
) -> f32 {
    if let Some(dimension) = compiled.height {
        match dimension {
            ResolvedDimension::Px(value) if value.is_finite() && value > 0.0 => return value,
            ResolvedDimension::Percent(percent) if percent.is_finite() && percent > 0.0 => {
                return viewport.height * percent / 100.0;
            }
            _ => {}
        }
    }
    if let Some(dimension) = box_spec(node).height {
        match dimension {
            Dimension::Pixels(value) if value.is_finite() && value > 0.0 => return value,
            Dimension::Percent(fraction) if fraction.is_finite() && fraction > 0.0 => {
                return viewport.height * fraction;
            }
            _ => {}
        }
    }
    if let Some(dimension) = list_spec(node).max_height {
        match dimension {
            Dimension::Pixels(value) if value.is_finite() && value > 0.0 => return value,
            Dimension::Percent(fraction) if fraction.is_finite() && fraction > 0.0 => {
                return viewport.height * fraction;
            }
            _ => {}
        }
    }
    if let Some(measured) = last_measured {
        if measured.is_finite() && measured > 0.0 {
            return measured;
        }
    }
    320.0
}

fn post_process_overlays(
    snapshots: &[TreeSnapshot<'_>],
    boxes: &mut HashMap<String, LayoutBox>,
    theme: &WgpuTheme,
    viewport: Size,
) {
    let viewport_rect = Rect::new(0.0, 0.0, viewport.width.max(0.0), viewport.height.max(0.0));

    // Stack toast siblings from the bottom edge, newest (last) lowest.
    let mut toast_groups: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for (index, snapshot) in snapshots.iter().enumerate() {
        if snapshot.node.role == Role::Toast {
            toast_groups.entry(snapshot.parent).or_default().push(index);
        }
    }
    let mut toast_targets: HashMap<usize, Rect> = HashMap::new();
    for group in toast_groups.values() {
        let mut cursor_y = viewport_rect.bottom() - 28.0;
        for &index in group.iter().rev() {
            let snapshot = &snapshots[index];
            let Some(layout_box) = boxes.get(&snapshot.node.id) else {
                continue;
            };
            let measured = layout_box.rect;
            let mut width = if measured.width.is_finite() && measured.width > 0.0 {
                measured.width
            } else {
                360.0
            };
            width = width.min((viewport_rect.width - 32.0).max(0.0));
            let height = if measured.height.is_finite() {
                measured.height.max(0.0)
            } else {
                0.0
            };
            let x = viewport_rect.x + (viewport_rect.width - width) / 2.0;
            let y = cursor_y - height;
            toast_targets.insert(index, Rect::new(x, y, width, height));
            cursor_y = y - 8.0;
        }
    }

    for (index, snapshot) in snapshots.iter().enumerate() {
        let node = snapshot.node;
        if !overlay::is_overlay_role(node.role) {
            continue;
        }
        let Some(measured_box) = boxes.get(&node.id).cloned() else {
            continue;
        };
        let measured = measured_box.rect;
        let size = (measured.width, measured.height);
        let parent_rect = snapshot.parent.and_then(|parent| {
            let parent_snapshot = snapshots.get(parent)?;
            let layout_box = boxes.get(&parent_snapshot.node.id)?;
            if overlay::is_overlay_role(parent_snapshot.node.role) {
                return Some(layout_box.rect);
            }
            let mut scroll = Point::ZERO;
            let mut current = parent_snapshot.parent;
            let mut guard = 0usize;
            while let Some(ancestor_index) = current {
                let ancestor = snapshots.get(ancestor_index)?;
                if overlay::is_overlay_role(ancestor.node.role) {
                    break;
                }
                if let Some(ancestor_box) = boxes.get(&ancestor.node.id) {
                    scroll.x += ancestor_box.scroll_offset.x;
                    scroll.y += ancestor_box.scroll_offset.y;
                }
                current = ancestor.parent;
                guard += 1;
                if guard > 256 {
                    break;
                }
            }
            Some(layout_box.rect.translate(-scroll.x, -scroll.y))
        });
        let fallback_anchor = Rect::new(
            viewport_rect.x + viewport_rect.width / 2.0,
            viewport_rect.y + viewport_rect.height / 2.0,
            0.0,
            0.0,
        );
        let anchor = parent_rect.unwrap_or(fallback_anchor);
        let compiled = resolve_compiled(theme, node);

        let target = match node.role {
            Role::Toast => toast_targets.get(&index).copied().unwrap_or(measured),
            Role::Dialog | Role::ConfirmDialog => {
                let mut width = measured.width;
                if !width.is_finite() || width <= 0.0 {
                    width = compiled
                        .max_width
                        .and_then(|dimension| match dimension {
                            ResolvedDimension::Px(value) => Some(value),
                            ResolvedDimension::Percent(_) => None,
                        })
                        .unwrap_or(420.0);
                }
                let max_width = (viewport_rect.width - 32.0).max(0.0);
                width = width.max(0.0).min(max_width);
                let mut height = if measured.height.is_finite() {
                    measured.height.max(0.0)
                } else {
                    0.0
                };
                height = height.min((viewport_rect.height - 32.0).max(0.0));
                let x = viewport_rect.x + (viewport_rect.width - width) / 2.0;
                let y = viewport_rect.y + (viewport_rect.height - height) / 2.0;
                Rect::new(x, y, width, height)
            }
            Role::Drawer => {
                let mut width = measured.width;
                if !width.is_finite() || width <= 0.0 {
                    width = 420.0;
                }
                width = width.min(420.0).min(viewport_rect.width.max(0.0));
                let x = if overlay::drawer_side(node) == overlay::OverlaySide::Left {
                    viewport_rect.x
                } else {
                    viewport_rect.right() - width
                };
                Rect::new(x, viewport_rect.y, width, viewport_rect.height)
            }
            Role::BottomSheet => {
                let mut width = if measured.width.is_finite() && measured.width > 0.0 {
                    measured.width
                } else {
                    viewport_rect.width.min(680.0)
                };
                width = width.min(viewport_rect.width).min(680.0);
                let mut height = if measured.height.is_finite() {
                    measured.height.max(0.0)
                } else {
                    0.0
                };
                height = height.min(viewport_rect.height * 0.75);
                let x = viewport_rect.x + (viewport_rect.width - width) / 2.0;
                let y = viewport_rect.bottom() - height;
                Rect::new(x, y, width, height)
            }
            Role::CommandPalette => {
                let mut width = if measured.width.is_finite() && measured.width > 0.0 {
                    measured.width
                } else {
                    460.0
                };
                width = width.min((viewport_rect.width - 32.0).max(0.0)).min(460.0);
                let y = viewport_rect.y + viewport_rect.height * 0.12;
                let mut height = if measured.height.is_finite() {
                    measured.height.max(0.0)
                } else {
                    0.0
                };
                height = height.min((viewport_rect.bottom() - y - 8.0).max(0.0));
                let x = viewport_rect.x + (viewport_rect.width - width) / 2.0;
                Rect::new(x, y, width, height)
            }
            Role::Tooltip => {
                let preferred = overlay::tooltip_side(node);
                overlay::place_overlay(anchor, size, viewport_rect, preferred, 9.0, 8.0).rect
            }
            Role::Popover | Role::HoverCard => {
                let preferred = overlay::anchored_side(node, overlay::OverlaySide::Bottom);
                overlay::place_overlay(anchor, size, viewport_rect, preferred, 6.0, 8.0).rect
            }
            Role::PopupMenu | Role::ContextMenu => {
                let preferred = overlay::anchored_side(node, overlay::OverlaySide::Bottom);
                let mut rect =
                    overlay::place_overlay(anchor, size, viewport_rect, preferred, 4.0, 8.0).rect;
                if snapshot.parent.is_some() {
                    let margin = 8.0;
                    let min_x = viewport_rect.x + margin;
                    let max_x = (viewport_rect.right() - margin - rect.width).max(min_x);
                    rect.x = anchor.x.clamp(min_x, max_x);
                }
                rect
            }
            _ => {
                overlay::place_overlay(
                    anchor,
                    size,
                    viewport_rect,
                    overlay::OverlaySide::Bottom,
                    6.0,
                    8.0,
                )
                .rect
            }
        };

        let dx = target.x - measured.x;
        let dy = target.y - measured.y;
        if let Some(layout_box) = boxes.get_mut(&node.id) {
            let inset_left = layout_box.content_rect.x - layout_box.rect.x;
            let inset_top = layout_box.content_rect.y - layout_box.rect.y;
            let inset_right = layout_box.rect.right() - layout_box.content_rect.right();
            let inset_bottom = layout_box.rect.bottom() - layout_box.content_rect.bottom();
            layout_box.rect = target;
            layout_box.content_rect = Rect::new(
                target.x + inset_left,
                target.y + inset_top,
                (target.width - inset_left - inset_right).max(0.0),
                (target.height - inset_top - inset_bottom).max(0.0),
            );
            layout_box.clip = None;
        }
        if dx.abs() > f32::EPSILON || dy.abs() > f32::EPSILON {
            shift_overlay_descendants(snapshots, index, dx, dy, boxes);
        }
        if matches!(node.role, Role::Dialog | Role::ConfirmDialog) {
            position_overlay_footer_buttons(snapshots, index, boxes);
        }
    }
}

fn position_overlay_footer_buttons(
    snapshots: &[TreeSnapshot<'_>],
    index: usize,
    boxes: &mut HashMap<String, LayoutBox>,
) {
    let Some(parent) = snapshots.get(index) else {
        return;
    };
    let Some(parent_box) = boxes.get(&parent.node.id) else {
        return;
    };
    let target = parent_box.rect;
    let mut buttons: Vec<usize> = parent
        .children
        .iter()
        .copied()
        .filter(|&child_index| {
            snapshots
                .get(child_index)
                .is_some_and(|child| child.node.role == Role::Button)
        })
        .collect();
    if buttons.is_empty() {
        return;
    }
    if parent.node.role == Role::Dialog {
        buttons.sort_by_key(|&child_index| {
            usize::from(overlay_is_primary(snapshots[child_index].node))
        });
    }
    let padding = 24.0;
    let gap = 8.0;
    let button_h = 36.0;
    let mut widths = Vec::new();
    for &child_index in &buttons {
        let child = &snapshots[child_index];
        let width = boxes
            .get(&child.node.id)
            .map(|layout_box| layout_box.rect.width)
            .unwrap_or(0.0);
        widths.push(if width.is_finite() && width > 0.0 {
            width
        } else {
            72.0
        });
    }
    let total: f32 = widths.iter().sum::<f32>() + gap * (buttons.len().saturating_sub(1) as f32);
    let mut x = target.right() - padding - total;
    if x < target.x + padding {
        x = target.x + padding;
    }
    let y = target.bottom() - padding - button_h;
    for (child_index, width) in buttons.into_iter().zip(widths) {
        let child = &snapshots[child_index];
        if let Some(layout_box) = boxes.get_mut(&child.node.id) {
            let height = if layout_box.rect.height.is_finite() && layout_box.rect.height > 0.0 {
                layout_box.rect.height.max(button_h)
            } else {
                button_h
            };
            layout_box.rect = Rect::new(x, y, width, height);
            layout_box.content_rect = layout_box.rect;
            layout_box.clip = None;
        }
        x += width + gap;
    }
}

fn shift_overlay_descendants(
    snapshots: &[TreeSnapshot<'_>],
    index: usize,
    dx: f32,
    dy: f32,
    boxes: &mut HashMap<String, LayoutBox>,
) {
    let Some(snapshot) = snapshots.get(index) else {
        return;
    };
    for &child_index in &snapshot.children {
        let Some(child) = snapshots.get(child_index) else {
            continue;
        };
        if overlay::is_overlay_role(child.node.role) {
            continue;
        }
        if let Some(layout_box) = boxes.get_mut(&child.node.id) {
            layout_box.rect = layout_box.rect.translate(dx, dy);
            layout_box.content_rect = layout_box.content_rect.translate(dx, dy);
            layout_box.clip = layout_box.clip.map(|clip| clip.translate(dx, dy));
        }
        shift_overlay_descendants(snapshots, child_index, dx, dy, boxes);
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    if x1 <= x0 || y1 <= y0 {
        Rect::new(x0, y0, 0.0, 0.0)
    } else {
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
}

fn sanitize_viewport(viewport: Size) -> Size {
    Size::new(
        if viewport.width.is_finite() {
            viewport.width.max(0.0)
        } else {
            0.0
        },
        if viewport.height.is_finite() {
            viewport.height.max(0.0)
        } else {
            0.0
        },
    )
}

fn theme_fingerprint(theme: &WgpuTheme) -> u64 {
    let mut hasher = Fnv::new();
    hasher.write_u64(theme.style_resolver().revision());
    hasher.write_u64(match theme.scheme {
        crate::theme::ColorScheme::Light => 0,
        crate::theme::ColorScheme::Dark => 1,
    });
    hasher.finish()
}

fn layout_signature(style: &TaffyStyle, leaf_text: Option<&str>, compiled: &CompiledStyle) -> u64 {
    let mut hasher = Fnv::new();
    hash_str(&mut hasher, &format!("{style:?}"));
    hash_str(&mut hasher, leaf_text.unwrap_or(""));
    // Text shaping inputs can change without changing the Taffy box style.
    match compiled.text.as_ref() {
        Some(text) => hash_str(&mut hasher, &format!("{text:?}")),
        None => hash_str(&mut hasher, ""),
    }
    hasher.finish()
}

fn resolve_compiled(theme: &WgpuTheme, node: &Node) -> CompiledStyle {
    let base_overlay = if matches!(node.role, Role::Window | Role::Screen | Role::Scaffold) {
        description_style_overrides(node)
    } else {
        None
    };
    let Some(mut overlay) = base_overlay else {
        return theme.resolve_style(node);
    };
    if let Some(variant) = node.variant.as_deref() {
        overlay.merge_from(&variant_style(node.role, variant));
    }
    if let Some(size) = node.size.as_deref() {
        overlay.merge_from(&size_style(node.role, size));
    }
    if let Some(style) = node.style.as_ref() {
        overlay.merge_from(style);
    }
    let resolver = theme.style_resolver();
    if overlay.is_empty() {
        resolver.resolve(node.role, None, None, &node.state, None)
    } else {
        resolver.resolve(node.role, None, None, &node.state, Some(&overlay))
    }
}

fn role_clips_children(role: Role) -> bool {
    matches!(role, Role::Scroll | Role::List)
}

fn build_node_style(
    node: &Node,
    compiled: &CompiledStyle,
    theme: &WgpuTheme,
    is_root: bool,
    parent_role: Option<Role>,
    viewport: Size,
) -> TaffyStyle {
    let role = node.role;
    let is_overlay = overlay::is_overlay_role(role);
    let mut style = TaffyStyle {
        display: Display::Flex,
        position: Position::Relative,
        flex_direction: default_flex_direction(role),
        align_items: AlignItems::STRETCH,
        ..TaffyStyle::default()
    };

    let mut horizontal_scroll = false;

    match role {
        Role::Window | Role::Screen | Role::Scaffold => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::percent(1.0);
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.min_size.height = LengthPercentageAuto::length(0.0);
        }
        Role::Row => {
            style.flex_direction = FlexDirection::Row;
            if matches!(parent_role, Some(Role::Table | Role::TreeView)) {
                style.align_items = AlignItems::STRETCH;
                style.size.width = TaffyDimension::percent(1.0);
            } else {
                style.align_items = AlignItems::CENTER;
                style.flex_wrap = FlexWrap::Wrap;
            }
            style.gap = square_lp(theme.space("sm", 8.0));
        }
        Role::ColumnHeader | Role::Cell => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
        }
        Role::Toolbar | Role::AppBar | Role::NavigationBar => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::NavigationDrawer => {
            style.flex_direction = FlexDirection::Column;
            style.size.height = TaffyDimension::percent(1.0);
        }
        Role::NavigationRail => {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::CENTER;
            style.size.height = TaffyDimension::percent(1.0);
        }
        Role::TabList => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::TabPanel => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::SegmentedButton => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
        }
        Role::Status
        | Role::Button
        | Role::IconButton
        | Role::Badge
        | Role::Tag
        | Role::Chip
        | Role::Checkbox
        | Role::Radio
        | Role::Switch
        | Role::TextInput
        | Role::Search
        | Role::NumberInput
        | Role::Combobox
        | Role::MultiSelect
        | Role::TimePicker
        | Role::ColorPicker
        | Role::MaskedInput
        | Role::TagInput
        | Role::OtpInput
        | Role::Rating
        | Role::Slider
        | Role::Progress
        | Role::Scrollbar => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
        }
        Role::Stack => {
            style.flex_direction = FlexDirection::Column;
            let align = stack_alignment(node);
            style.align_items = align_to_items(align.items);
            style.justify_content = align_to_justify(align.justify);
            style.gap = square_lp(theme.space("sm", 8.0));
        }
        Role::Padding => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            let spec = padding_spec(node);
            style.padding = taffy::Rect {
                left: LengthPercentage::length(spec.left),
                right: LengthPercentage::length(spec.right),
                top: LengthPercentage::length(spec.top),
                bottom: LengthPercentage::length(spec.bottom),
            };
        }
        Role::Grid => {
            style.display = Display::Grid;
            let spec = grid_spec(node);
            style.grid_template_columns = evenly_sized_tracks(spec.cols);
            style.gap = square_lp(spec.gap as f32);
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::Wrap => {
            style.flex_direction = FlexDirection::Row;
            style.flex_wrap = FlexWrap::Wrap;
            let spec = wrap_spec(node);
            style.gap = square_lp(spec.gap as f32);
            style.align_items = align_to_items(spec.align);
        }
        Role::Scroll => {
            let spec = scroll_spec(node);
            horizontal_scroll = spec.horizontal;
            style.flex_direction = if spec.horizontal {
                FlexDirection::Row
            } else {
                FlexDirection::Column
            };
            style.size.width = TaffyDimension::percent(1.0);
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.min_size.height = LengthPercentageAuto::length(0.0);
            let default_gap = theme.space("md", 12.0);
            if compiled.gap.is_none() {
                style.gap = square_lp(default_gap);
            }
            let has_padding = compiled.padding.is_some();
            if !has_padding
                || compiled
                    .padding
                    .as_ref()
                    .is_some_and(|padding| padding.right.is_none())
            {
                style.padding.right = LengthPercentage::length(4.0);
            }
            if spec.horizontal {
                if !has_padding
                    || compiled
                        .padding
                        .as_ref()
                        .is_some_and(|padding| padding.bottom.is_none())
                {
                    style.padding.bottom = LengthPercentage::length(4.0);
                }
                style.overflow.x = TaffyOverflow::Scroll;
                style.overflow.y = TaffyOverflow::Visible;
                if let Some(max_width) = spec.max_width {
                    let flex_fills = compiled.width.is_some()
                        || compiled.flex_1 == Some(true)
                        || compiled.grow.is_some_and(|grow| grow > 0.0);
                    if compiled.max_width.is_none() && !flex_fills {
                        style.max_size.width = dimension_to_lpa(max_width);
                    }
                }
            } else {
                style.overflow.y = TaffyOverflow::Scroll;
                style.overflow.x = TaffyOverflow::Visible;
                if let Some(max_height) = spec.max_height {
                    let flex_fills = compiled.height.is_some()
                        || compiled.flex_1 == Some(true)
                        || compiled.grow.is_some_and(|grow| grow > 0.0);
                    if compiled.max_height.is_none() && !flex_fills {
                        style.max_size.height = dimension_to_lpa(max_height);
                    }
                }
            }
        }
        Role::List => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.min_size.height = LengthPercentageAuto::length(0.0);
            let spec = list_spec(node);
            if let Some(max_height) = spec.max_height {
                // Treat the list viewport bound as a CSS max-height cap: it
                // applies even when the list itself is a flex_1/sized child,
                // without changing its flex shrinking behavior.
                if compiled.max_height.is_none() {
                    style.max_size.height = dimension_to_lpa(max_height);
                }
                style.overflow.y = TaffyOverflow::Scroll;
            }
        }
        Role::ListItem => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::Table => {
            // Headers flow as one wrapped row followed by full-width body rows.
            style.flex_direction = FlexDirection::Row;
            style.flex_wrap = FlexWrap::Wrap;
            style.align_items = AlignItems::STRETCH;
            style.align_content = AlignContent::START;
            style.size.width = TaffyDimension::percent(1.0);
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.gap = square_lp(0.0);
        }
        Role::Form => {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.size.width = TaffyDimension::percent(1.0);
            style.gap = square_lp(12.0);
        }
        Role::FormField => {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.size.width = TaffyDimension::percent(1.0);
            style.gap = square_lp(6.0);
        }
        Role::Calendar | Role::DatePicker => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::length(280.0);
            if compiled.max_width.is_none() {
                style.max_size.width = LengthPercentageAuto::length(320.0);
            }
            style.size.height = TaffyDimension::length(geometry::calendar_preferred_height(node));
        }
        Role::Pagination => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            let (pages, _) = geometry::pagination_model(node);
            let width = (pages as f32 + 2.0) * geometry::PAGINATION_BUTTON_W
                + (pages as f32 + 1.0) * geometry::PAGINATION_GAP;
            style.size.width = TaffyDimension::length(width);
            style.size.height = TaffyDimension::length(geometry::PAGINATION_BUTTON_H);
        }
        Role::Breadcrumb => {
            style.flex_direction = FlexDirection::Row;
            style.flex_wrap = FlexWrap::Wrap;
            style.align_items = AlignItems::CENTER;
            style.gap = square_lp(20.0);
        }
        Role::Stepper => {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.size.width = TaffyDimension::percent(1.0);
            style.gap = square_lp(12.0);
        }
        Role::Chart => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::length(220.0);
        }
        Role::Heatmap => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::length(160.0);
        }
        Role::Image => {
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::length(160.0);
        }
        Role::Carousel => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::length(200.0);
        }
        Role::CodeViewer => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            if compiled.min_height.is_none() {
                style.min_size.height = LengthPercentageAuto::length(80.0);
            }
        }
        Role::TreeView => {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::Timeline => {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::Statistic => {
            style.flex_direction = FlexDirection::Column;
            style.gap = square_lp(4.0);
        }
        Role::Upload => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::length(120.0);
        }
        Role::RichText => {
            style.flex_direction = FlexDirection::Column;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::LoadingOverlay => {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.justify_content = JustifyContent::CENTER;
            style.size.width = TaffyDimension::percent(1.0);
        }
        Role::Card
        | Role::Dialog
        | Role::Drawer
        | Role::BottomSheet
        | Role::Banner
        | Role::Tooltip
        | Role::Toast
        | Role::Empty
        | Role::Popover
        | Role::HoverCard
        | Role::PopupMenu
        | Role::ContextMenu
        | Role::CommandPalette
        | Role::ExpansionTile
        | Role::ConfirmDialog => {
            style.flex_direction = FlexDirection::Column;
        }
        Role::Textarea => {
            style.flex_direction = FlexDirection::Column;
        }
        Role::Avatar => {
            style.align_items = AlignItems::CENTER;
            style.justify_content = JustifyContent::CENTER;
        }
        Role::Spacer => {
            style.flex_grow = 1.0;
            style.flex_basis = TaffyDimension::length(0.0);
            style.min_size.width = LengthPercentageAuto::length(4.0);
            style.min_size.height = LengthPercentageAuto::length(4.0);
        }
        Role::Positioned => {
            style.flex_direction = FlexDirection::Column;
            let spec = positioned_spec(node);
            if spec.has_offsets() {
                style.position = Position::Absolute;
                if let Some(top) = spec.top {
                    style.inset.top = dimension_to_lpa(top);
                }
                if let Some(right) = spec.right {
                    style.inset.right = dimension_to_lpa(right);
                }
                if let Some(bottom) = spec.bottom {
                    style.inset.bottom = dimension_to_lpa(bottom);
                }
                if let Some(left) = spec.left {
                    style.inset.left = dimension_to_lpa(left);
                }
            } else {
                style.align_self = Some(align_to_items(spec.align.items));
                style.justify_content = align_to_justify(spec.align.justify);
            }
        }
        _ => {
            style.flex_direction = FlexDirection::Column;
        }
    }

    if is_overlay {
        // Overlays are measured out of flow against the viewport, then
        // positioned by `post_process_overlays`.
        style.flex_direction = FlexDirection::Column;
        style.size.width = if matches!(
            role,
            Role::Dialog
                | Role::ConfirmDialog
                | Role::Drawer
                | Role::BottomSheet
                | Role::CommandPalette
        ) {
            TaffyDimension::percent(1.0)
        } else {
            TaffyDimension::auto()
        };
        style.size.height = TaffyDimension::auto();
        if !is_root {
            style.position = Position::Absolute;
            style.inset.left = LengthPercentageAuto::length(0.0);
            style.inset.top = LengthPercentageAuto::length(0.0);
            style.inset.right = LengthPercentageAuto::auto();
            style.inset.bottom = LengthPercentageAuto::auto();
        }
    }

    if is_root && matches!(role, Role::Window | Role::Screen | Role::Scaffold) {
        // Already filled above; kept explicit for clarity.
    } else if is_root && role_fills_root(role) && !is_overlay {
        style.size.width = TaffyDimension::percent(1.0);
        style.size.height = TaffyDimension::percent(1.0);
    }

    apply_compiled_style(&mut style, compiled, role, horizontal_scroll);

    if matches!(
        role,
        Role::PopupMenu | Role::ContextMenu | Role::CommandPalette
    ) {
        style.flex_direction = FlexDirection::Column;
        if role == Role::CommandPalette {
            style.gap = square_lp(2.0);
        }
    }
    if role == Role::Toast {
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.gap = square_lp(12.0);
    }
    if matches!(
        parent_role,
        Some(Role::PopupMenu | Role::ContextMenu | Role::CommandPalette)
    ) && matches!(role, Role::Button | Role::ListItem)
    {
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::SPACE_BETWEEN;
        style.size.width = TaffyDimension::percent(1.0);
        style.size.height = TaffyDimension::auto();
        style.min_size.height = LengthPercentageAuto::length(0.0);
        style.padding = taffy::Rect {
            left: LengthPercentage::length(8.0),
            right: LengthPercentage::length(8.0),
            top: LengthPercentage::length(6.0),
            bottom: LengthPercentage::length(6.0),
        };
        style.flex_shrink = 0.0;
    }
    if matches!(parent_role, Some(Role::Dialog | Role::ConfirmDialog)) && role == Role::Button {
        style.position = Position::Absolute;
        style.size.height = TaffyDimension::length(36.0);
        style.flex_shrink = 0.0;
    }

    if role == Role::NavigationDrawer && !node.label.trim().is_empty() {
        let title_height = 24.0_f32;
        style.padding.top = LengthPercentage::length(16.0 + title_height + 8.0);
    }
    if matches!(
        parent_role,
        Some(Role::NavigationBar | Role::NavigationRail)
    ) && matches!(role, Role::Button | Role::IconButton)
    {
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        style.padding.top = LengthPercentage::length(8.0);
        style.padding.bottom = LengthPercentage::length(8.0);
        style.padding.left = LengthPercentage::length(12.0);
        style.padding.right = LengthPercentage::length(12.0);
        style.gap = square_lp(4.0);
        style.flex_grow = 1.0;
        if parent_role == Some(Role::NavigationRail) {
            style.size.width = TaffyDimension::percent(1.0);
            style.size.height = TaffyDimension::length(52.0);
        } else {
            style.size.width = TaffyDimension::auto();
            style.size.height = TaffyDimension::length(36.0);
        }
    }
    if role == Role::NavigationBar {
        style.justify_content = JustifyContent::SPACE_AROUND;
        style.align_items = AlignItems::CENTER;
    }

    if role == Role::ExpansionTile {
        let base = compiled
            .padding
            .as_ref()
            .and_then(|padding| padding.top)
            .map(|dim| match dim {
                ResolvedDimension::Px(value) => value.max(0.0),
                ResolvedDimension::Percent(_) => 0.0,
            })
            .unwrap_or(8.0);
        let bottom = compiled
            .padding
            .as_ref()
            .and_then(|padding| padding.bottom)
            .map(|dim| match dim {
                ResolvedDimension::Px(value) => value.max(0.0),
                ResolvedDimension::Percent(_) => 0.0,
            })
            .unwrap_or(8.0);
        // The painted header occupies a fixed 22px row inside the padding, so
        // keep at least header + vertical padding even when collapsed or when
        // the body children are hidden.
        style.min_size.height = LengthPercentageAuto::length(base + 22.0 + bottom);
        if !node.children.is_empty() && node.state.expanded == Some(true) {
            // Reserve header space for the painted title above the expanded body.
            style.padding.top = LengthPercentage::length(base + 24.0);
        }
    }

    if role == Role::ListItem && !node.children.is_empty() {
        // Tree rows draw their own label in a reserved header row and flow
        // nested rows beneath it.
        let base = compiled
            .padding
            .as_ref()
            .and_then(|padding| padding.top)
            .map(|dim| match dim {
                ResolvedDimension::Px(value) => value.max(0.0),
                ResolvedDimension::Percent(_) => 0.0,
            })
            .unwrap_or(8.0);
        style.padding.top = LengthPercentage::length(base + 22.0);
    }

    if role == Role::TagInput {
        style.flex_direction = FlexDirection::Row;
        style.flex_wrap = FlexWrap::Wrap;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::FLEX_START;
        style.size.width = TaffyDimension::percent(1.0);
        style.size.height = TaffyDimension::auto();
        style.min_size.height = LengthPercentageAuto::length(36.0);
        style.gap = square_lp(8.0);
    }
    if role == Role::Upload {
        let reserved = geometry::upload_reserved_height(node);
        style.flex_direction = FlexDirection::Row;
        style.flex_wrap = FlexWrap::Wrap;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        style.size.width = TaffyDimension::percent(1.0);
        style.size.height = TaffyDimension::auto();
        let selected = !node
            .value
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty();
        let selected_extra = if selected { 8.0 + 16.5 } else { 0.0 };
        style.padding = taffy::Rect {
            left: LengthPercentage::length(24.0),
            right: LengthPercentage::length(24.0),
            top: LengthPercentage::length(24.0 + reserved),
            bottom: LengthPercentage::length(24.0 + selected_extra),
        };
        style.gap = square_lp(8.0);
        if node.children.is_empty() {
            style.min_size.height =
                LengthPercentageAuto::length(24.0 + reserved + 24.0 + selected_extra);
        } else {
            style.min_size.height = LengthPercentageAuto::length(0.0);
        }
    }
    if role == Role::MultiSelect {
        style.size.width = TaffyDimension::percent(1.0);
        if node.state.expanded == Some(false) {
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.justify_content = JustifyContent::SPACE_BETWEEN;
            style.size.height = TaffyDimension::length(36.0);
            style.min_size.height = LengthPercentageAuto::length(0.0);
            style.max_size.height = LengthPercentageAuto::auto();
            style.padding = taffy::Rect {
                left: LengthPercentage::length(12.0),
                right: LengthPercentage::length(12.0),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            };
            style.gap = square_lp(12.0);
            style.overflow.x = TaffyOverflow::Visible;
            style.overflow.y = TaffyOverflow::Visible;
        } else {
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::STRETCH;
            style.justify_content = JustifyContent::FLEX_START;
            style.size.height = TaffyDimension::auto();
            style.min_size.height = LengthPercentageAuto::length(0.0);
            style.max_size.height = LengthPercentageAuto::length(180.0);
            style.padding = taffy::Rect::length(12.0);
            style.gap = square_lp(12.0);
            style.overflow.x = TaffyOverflow::Visible;
            style.overflow.y = TaffyOverflow::Scroll;
        }
    }
    if role == Role::Rating {
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.gap = square_lp(geometry::RATING_GAP);
        if compiled.width.is_none() && box_spec(node).width.is_none() {
            style.size.width = TaffyDimension::length(geometry::rating_preferred_width(node));
        }
        if compiled.height.is_none() && box_spec(node).height.is_none() {
            style.size.height = TaffyDimension::length(geometry::RATING_STAR);
        }
    }
    if role == Role::Slider {
        let has_head = !node.label.trim().is_empty()
            || node
                .value
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty());
        style.size.width = TaffyDimension::percent(1.0);
        style.size.height = TaffyDimension::length(if has_head { 47.0 } else { 20.0 });
        style.flex_direction = FlexDirection::Column;
    }
    if role == Role::FormField {
        style.gap = square_lp(6.0);
    }
    if parent_role == Some(Role::Breadcrumb) {
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::FLEX_START;
        style.size.width = TaffyDimension::auto();
        style.size.height = TaffyDimension::length(18.75);
        style.min_size.height = LengthPercentageAuto::length(0.0);
        style.min_size.width = LengthPercentageAuto::length(0.0);
        style.padding = taffy::Rect::length(0.0);
        style.position = Position::Relative;
        style.flex_shrink = 0.0;
    }
    if parent_role == Some(Role::Stepper) {
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::FLEX_START;
        style.size.width = TaffyDimension::percent(1.0);
        let has_desc = !node.compile_props().free_text().trim().is_empty()
            || node
                .description
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty());
        style.size.height = TaffyDimension::length(if has_desc { 43.5 } else { 24.0 });
        style.padding = taffy::Rect::length(0.0);
        style.gap = square_lp(0.0);
        style.flex_shrink = 0.0;
        style.position = Position::Relative;
    }
    if parent_role == Some(Role::Table) && role == Role::Row {
        style.gap = square_lp(0.0);
    }
    if parent_role == Some(Role::Table) && role == Role::ColumnHeader {
        style.flex_shrink = 0.0;
        style.size.height = TaffyDimension::auto();
        style.min_size.height = LengthPercentageAuto::length(0.0);
        style.padding.top = LengthPercentage::length(8.0);
        style.padding.bottom = LengthPercentage::length(8.0);
        style.padding.left = LengthPercentage::length(12.0);
        style.padding.right = LengthPercentage::length(12.0);
    }
    if parent_role == Some(Role::Row) && role == Role::Cell {
        style.flex_shrink = 0.0;
    }
    if parent_role == Some(Role::SegmentedButton) && role == Role::Button {
        style.size.height = TaffyDimension::length(30.0);
        style.padding.top = LengthPercentage::length(0.0);
        style.padding.bottom = LengthPercentage::length(0.0);
        style.padding.left = LengthPercentage::length(12.0);
        style.padding.right = LengthPercentage::length(12.0);
        style.flex_shrink = 0.0;
    }
    if role == Role::Row && !matches!(parent_role, Some(Role::Table | Role::TreeView)) {
        style.flex_wrap = FlexWrap::Wrap;
        if matches!(compiled.gap, Some(ResolvedDimension::Px(value)) if value <= 0.01) {
            style.gap = square_lp(12.0);
        }
    }
    if role == Role::Row && !matches!(parent_role, Some(Role::Table | Role::TreeView)) {
        style.flex_wrap = FlexWrap::Wrap;
        if matches!(compiled.gap, Some(ResolvedDimension::Px(value)) if value <= 0.01) {
            style.gap = square_lp(12.0);
        }
    }
    if parent_role == Some(Role::Row) {
        if matches!(role, Role::Button) {
            style.flex_shrink = 0.0;
        }
        if field_wrapper_role(role) {
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.flex_basis = TaffyDimension::length(220.0);
            style.size.width = TaffyDimension::auto();
            style.min_size.width = LengthPercentageAuto::length(0.0);
        }
    }
    if matches!(role, Role::Checkbox | Role::Radio | Role::Switch) {
        style.size.width = TaffyDimension::percent(1.0);
        style.size.height = TaffyDimension::auto();
        style.min_size.height =
            LengthPercentageAuto::length(if role == Role::Switch { 24.0 } else { 20.0 });
        style.flex_direction = FlexDirection::Row;
        if role == Role::Switch {
            style.align_items = AlignItems::CENTER;
            style.justify_content = JustifyContent::SPACE_BETWEEN;
        } else {
            style.align_items = AlignItems::FLEX_START;
        }
    }

    if role == Role::IconButton {
        // Icon buttons are fixed square hit targets; never let a flex row
        // squeeze them into wrapping their accessible label.
        style.flex_shrink = 0.0;
        if compiled.width.is_none() && style.size.width == TaffyDimension::auto() {
            style.size.width = TaffyDimension::length(32.0);
        }
        if compiled.height.is_none() && style.size.height == TaffyDimension::auto() {
            style.size.height = TaffyDimension::length(32.0);
        }
        style.justify_content = JustifyContent::CENTER;
    }

    let desc_gap = description_gap(node);
    for token_gap_role in [Role::Stack, Role::Row] {
        if role == token_gap_role {
            if let Some(gap) = desc_gap {
                style.gap = square_lp(gap);
            }
        }
    }
    if role == Role::Row
        && !matches!(parent_role, Some(Role::Table | Role::TreeView))
        && desc_gap.is_none()
        && !has_explicit_gap(node)
        && matches!(compiled.gap, Some(ResolvedDimension::Px(value)) if value == 0.0)
    {
        // `Role::Row` carries table-row defaults (gap 0); generic layout rows
        // use the same theme spacing fallback as the HTML renderer.
        style.gap = square_lp(theme.space("sm", 8.0));
    }

    let box_constraints = box_spec(node);
    if (box_constraints.width.is_some() || box_constraints.height.is_some())
        && compiled.shrink.is_none()
        && compiled.flex_1 != Some(true)
    {
        style.flex_shrink = 0.0;
    }
    if let Some(width) = box_constraints.width {
        style.size.width = dimension_to_taffy(width);
    }
    if let Some(height) = box_constraints.height {
        style.size.height = dimension_to_taffy(height);
    }
    if let Some(min_width) = box_constraints.min_width {
        style.min_size.width = dimension_to_lpa(min_width);
    }
    if let Some(min_height) = box_constraints.min_height {
        style.min_size.height = dimension_to_lpa(min_height);
    }
    if let Some(max_width) = box_constraints.max_width {
        style.max_size.width = dimension_to_lpa(max_width);
    }
    if let Some(max_height) = box_constraints.max_height {
        style.max_size.height = dimension_to_lpa(max_height);
    }

    if is_input_like(role) && compiled.width.is_none() && box_constraints.width.is_none() {
        // HTML Trel Zinc CSS gives `.input`, `.textarea` and `.select`
        // `width: 100%`; mirror that default while keeping the field
        // shrinkable inside flex rows (`min-width: 0`, default flex_shrink 1).
        style.size.width = TaffyDimension::percent(1.0);
        if compiled.min_width.is_none() && box_constraints.min_width.is_none() {
            style.min_size.width = LengthPercentageAuto::length(0.0);
        }
        if compiled.shrink.is_none() {
            style.flex_shrink = 1.0;
        }
    }

    if role == Role::Scrollbar {
        let horizontal = node.compile_props().has_flag("horizontal")
            || node
                .value
                .as_deref()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("horizontal"))
            || node.description.as_deref().is_some_and(|description| {
                description
                    .split_whitespace()
                    .any(|token| token.eq_ignore_ascii_case("horizontal"))
            });
        if horizontal {
            if box_constraints.width.is_none() {
                style.size.width = TaffyDimension::percent(1.0);
            }
            if box_constraints.height.is_none() {
                style.size.height = TaffyDimension::length(8.0);
            }
            if box_constraints.min_height.is_none() {
                style.min_size.height = LengthPercentageAuto::length(0.0);
            }
        } else {
            if compiled.width.is_none() && box_constraints.width.is_none() {
                style.size.width = TaffyDimension::length(8.0);
            }
            if compiled.height.is_none() && box_constraints.height.is_none() {
                style.size.height = TaffyDimension::percent(1.0);
            }
        }
    }

    if is_overlay {
        let width_explicit = compiled.width.is_some() || box_constraints.width.is_some();
        let height_explicit = compiled.height.is_some() || box_constraints.height.is_some();
        match role {
            Role::LoadingOverlay => {
                style.size.width = TaffyDimension::percent(1.0);
                style.size.height = TaffyDimension::percent(1.0);
            }
            Role::Drawer => {
                if !width_explicit {
                    style.size.width = TaffyDimension::length(360.0);
                }
                if !height_explicit {
                    style.size.height = TaffyDimension::percent(1.0);
                }
            }
            Role::BottomSheet => {
                if !width_explicit {
                    style.size.width = TaffyDimension::length(viewport.width.clamp(0.0, 640.0));
                }
                if compiled.max_height.is_none() && box_constraints.max_height.is_none() {
                    style.max_size.height = LengthPercentageAuto::percent(0.85);
                }
            }
            Role::Toast => {
                if !width_explicit {
                    style.size.width = TaffyDimension::length(360.0);
                }
            }
            Role::CommandPalette if !width_explicit => {
                style.size.width =
                    TaffyDimension::length((viewport.width - 32.0).clamp(0.0, 560.0));
            }
            _ => {}
        }
    }

    // Guarantee non-zero default geometry for fixture-less rendering of
    // complex controls that have no theme dimensions of their own.
    let default_min_height = |style: &mut TaffyStyle, value: f32| {
        if compiled.height.is_none() && box_constraints.height.is_none() {
            style.min_size.height = LengthPercentageAuto::length(value);
        }
    };
    match role {
        Role::MultiSelect
        | Role::DatePicker
        | Role::TimePicker
        | Role::ColorPicker
        | Role::TagInput
        | Role::MaskedInput
        | Role::OtpInput => default_min_height(&mut style, 36.0),
        Role::SegmentedButton => default_min_height(&mut style, 32.0),
        Role::Pagination | Role::Breadcrumb | Role::Stepper => default_min_height(&mut style, 24.0),
        Role::TreeView | Role::Timeline | Role::Statistic | Role::Table => {
            default_min_height(&mut style, 24.0)
        }
        Role::Rating => {
            default_min_height(&mut style, 20.0);
            if compiled.width.is_none() && box_constraints.width.is_none() {
                style.min_size.width = LengthPercentageAuto::length(24.0);
            }
        }
        _ => {}
    }

    style
}

fn is_input_like(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::TagInput
            | Role::OtpInput
            | Role::Textarea
            | Role::RichText
            | Role::Combobox
            | Role::MultiSelect
            | Role::DatePicker
            | Role::TimePicker
            | Role::ColorPicker
    )
}

fn apply_compiled_style(
    style: &mut TaffyStyle,
    compiled: &CompiledStyle,
    role: Role,
    horizontal_scroll: bool,
) {
    if let Some(padding) = &compiled.padding {
        if let Some(dim) = padding.top {
            style.padding.top = resolved_lp(dim);
        }
        if let Some(dim) = padding.right {
            style.padding.right = resolved_lp(dim);
        }
        if let Some(dim) = padding.bottom {
            style.padding.bottom = resolved_lp(dim);
        }
        if let Some(dim) = padding.left {
            style.padding.left = resolved_lp(dim);
        }
    }
    if let Some(margin) = &compiled.margin {
        if let Some(dim) = margin.top {
            style.margin.top = resolved_lpa(dim);
        }
        if let Some(dim) = margin.right {
            style.margin.right = resolved_lpa(dim);
        }
        if let Some(dim) = margin.bottom {
            style.margin.bottom = resolved_lpa(dim);
        }
        if let Some(dim) = margin.left {
            style.margin.left = resolved_lpa(dim);
        }
    }
    if let Some(width) = compiled.width {
        style.size.width = resolved_taffy_dim(width);
    }
    if let Some(height) = compiled.height {
        style.size.height = resolved_taffy_dim(height);
    }
    if let Some(min_width) = compiled.min_width {
        style.min_size.width = resolved_lpa(min_width);
    }
    if let Some(max_width) = compiled.max_width {
        style.max_size.width = resolved_lpa(max_width);
    }
    if let Some(min_height) = compiled.min_height {
        style.min_size.height = resolved_lpa(min_height);
    }
    if let Some(max_height) = compiled.max_height {
        style.max_size.height = resolved_lpa(max_height);
    }
    if let Some(gap) = compiled.gap {
        style.gap = square_lp_resolved(gap);
    }
    if let Some(grow) = compiled.grow {
        style.flex_grow = finite_or_zero(grow).max(0.0);
    }
    if compiled.flex_1 == Some(true) {
        if compiled.grow.is_none() {
            style.flex_grow = 1.0;
        }
        style.flex_shrink = 1.0;
        if style.flex_basis == TaffyDimension::auto() {
            style.flex_basis = TaffyDimension::length(0.0);
        }
        if compiled.min_width.is_none() {
            style.min_size.width = LengthPercentageAuto::length(0.0);
        }
        if compiled.min_height.is_none() {
            style.min_size.height = LengthPercentageAuto::length(0.0);
        }
    }
    if let Some(shrink) = compiled.shrink {
        style.flex_shrink = finite_or_zero(shrink).max(0.0);
    }
    if let Some(align_self) = compiled.align_self {
        if let Some(mapped) = core_align_self(align_self) {
            style.align_self = Some(mapped);
        }
    }
    if let Some(justify) = compiled.justify {
        style.justify_content = core_justify(justify);
    }
    if let Some(align) = compiled.align {
        style.align_items = core_align_items(align);
    }
    if let Some(wrap) = compiled.wrap {
        style.flex_wrap = match wrap {
            CoreWrap::NoWrap => FlexWrap::NoWrap,
            CoreWrap::Wrap => FlexWrap::Wrap,
            CoreWrap::WrapReverse => FlexWrap::WrapReverse,
        };
    }
    if let Some(overflow) = compiled.overflow {
        match overflow {
            CoreOverflow::Visible => {
                style.overflow.x = TaffyOverflow::Visible;
                style.overflow.y = TaffyOverflow::Visible;
            }
            CoreOverflow::Hidden => {
                style.overflow.x = TaffyOverflow::Hidden;
                style.overflow.y = TaffyOverflow::Hidden;
            }
            CoreOverflow::Clip => {
                style.overflow.x = TaffyOverflow::Clip;
                style.overflow.y = TaffyOverflow::Clip;
            }
            CoreOverflow::Scroll | CoreOverflow::Auto => {
                if role == Role::Scroll {
                    if horizontal_scroll {
                        style.overflow.x = TaffyOverflow::Scroll;
                        style.overflow.y = TaffyOverflow::Visible;
                    } else {
                        style.overflow.x = TaffyOverflow::Visible;
                        style.overflow.y = TaffyOverflow::Scroll;
                    }
                } else {
                    style.overflow.x = TaffyOverflow::Scroll;
                    style.overflow.y = TaffyOverflow::Scroll;
                }
            }
        }
    }
}

fn default_flex_direction(role: Role) -> FlexDirection {
    match role {
        Role::Row
        | Role::Toolbar
        | Role::AppBar
        | Role::NavigationBar
        | Role::TabList
        | Role::Wrap
        | Role::Breadcrumb
        | Role::Pagination
        | Role::Stepper
        | Role::SegmentedButton
        | Role::Status
        | Role::Button
        | Role::IconButton
        | Role::Badge
        | Role::Tag
        | Role::Chip
        | Role::Checkbox
        | Role::Radio
        | Role::Switch
        | Role::TextInput
        | Role::Search
        | Role::NumberInput
        | Role::Combobox
        | Role::MultiSelect
        | Role::TimePicker
        | Role::ColorPicker
        | Role::MaskedInput
        | Role::TagInput
        | Role::OtpInput
        | Role::Rating
        | Role::Slider
        | Role::Progress
        | Role::Scrollbar => FlexDirection::Row,
        _ => FlexDirection::Column,
    }
}

fn role_fills_root(role: Role) -> bool {
    matches!(
        role,
        Role::Window
            | Role::Screen
            | Role::Scaffold
            | Role::Stack
            | Role::Row
            | Role::Padding
            | Role::Grid
            | Role::Wrap
            | Role::Scroll
            | Role::List
            | Role::Card
            | Role::Dialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::ConfirmDialog
            | Role::Banner
            | Role::Toast
            | Role::Popover
            | Role::HoverCard
            | Role::PopupMenu
            | Role::ContextMenu
            | Role::CommandPalette
            | Role::Form
            | Role::FormField
            | Role::TabList
            | Role::TabPanel
            | Role::Table
            | Role::NavigationDrawer
            | Role::NavigationRail
            | Role::Toolbar
            | Role::AppBar
            | Role::NavigationBar
    )
}

fn align_to_items(align: Align) -> AlignItems {
    match align {
        Align::Start => AlignItems::START,
        Align::Center => AlignItems::CENTER,
        Align::End => AlignItems::END,
        Align::Stretch => AlignItems::STRETCH,
    }
}

fn align_to_justify(align: Align) -> JustifyContent {
    match align {
        Align::Start | Align::Stretch => AlignContent::START,
        Align::Center => AlignContent::CENTER,
        Align::End => AlignContent::END,
    }
}

fn core_align_items(align: CoreAlign) -> AlignItems {
    match align {
        CoreAlign::Start => AlignItems::START,
        CoreAlign::Center => AlignItems::CENTER,
        CoreAlign::End => AlignItems::END,
        CoreAlign::Stretch => AlignItems::STRETCH,
        CoreAlign::Baseline => AlignItems::BASELINE,
    }
}

fn core_justify(justify: CoreJustify) -> JustifyContent {
    match justify {
        CoreJustify::Start => AlignContent::START,
        CoreJustify::Center => AlignContent::CENTER,
        CoreJustify::End => AlignContent::END,
        CoreJustify::SpaceBetween => AlignContent::SPACE_BETWEEN,
        CoreJustify::SpaceAround => AlignContent::SPACE_AROUND,
        CoreJustify::SpaceEvenly => AlignContent::SPACE_EVENLY,
    }
}

fn core_align_self(align_self: CoreAlignSelf) -> Option<TaffyAlignSelf> {
    match align_self {
        CoreAlignSelf::Auto => None,
        CoreAlignSelf::Start => Some(AlignItems::START),
        CoreAlignSelf::Center => Some(AlignItems::CENTER),
        CoreAlignSelf::End => Some(AlignItems::END),
        CoreAlignSelf::Stretch => Some(AlignItems::STRETCH),
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn finite_non_negative(value: f32) -> f32 {
    finite_or_zero(value).max(0.0)
}

fn square_lp(value: f32) -> TaffySize<LengthPercentage> {
    let value = LengthPercentage::length(finite_non_negative(value));
    TaffySize {
        width: value,
        height: value,
    }
}

fn square_lp_resolved(dim: ResolvedDimension) -> TaffySize<LengthPercentage> {
    let value = resolved_lp(dim);
    TaffySize {
        width: value,
        height: value,
    }
}

fn resolved_lp(dim: ResolvedDimension) -> LengthPercentage {
    match dim {
        ResolvedDimension::Px(value) => LengthPercentage::length(finite_non_negative(value)),
        ResolvedDimension::Percent(value) => {
            LengthPercentage::percent((finite_or_zero(value) / 100.0).max(0.0))
        }
    }
}

fn resolved_lpa(dim: ResolvedDimension) -> LengthPercentageAuto {
    match dim {
        ResolvedDimension::Px(value) => LengthPercentageAuto::length(finite_or_zero(value)),
        ResolvedDimension::Percent(value) => {
            LengthPercentageAuto::percent(finite_or_zero(value) / 100.0)
        }
    }
}

fn resolved_taffy_dim(dim: ResolvedDimension) -> TaffyDimension {
    match dim {
        ResolvedDimension::Px(value) => TaffyDimension::length(finite_or_zero(value)),
        ResolvedDimension::Percent(value) => TaffyDimension::percent(finite_or_zero(value) / 100.0),
    }
}

fn dimension_to_taffy(dim: Dimension) -> TaffyDimension {
    match dim {
        Dimension::Pixels(value) => TaffyDimension::length(finite_or_zero(value)),
        Dimension::Percent(fraction) => TaffyDimension::percent(finite_or_zero(fraction)),
    }
}

fn dimension_to_lpa(dim: Dimension) -> LengthPercentageAuto {
    match dim {
        Dimension::Pixels(value) => LengthPercentageAuto::length(finite_or_zero(value)),
        Dimension::Percent(fraction) => LengthPercentageAuto::percent(finite_or_zero(fraction)),
    }
}

// ---- Display text extraction ------------------------------------------------

fn join_label_value(node: &Node) -> String {
    match node.value.as_deref().filter(|value| !value.is_empty()) {
        Some(value) if !node.label.is_empty() => format!("{} {}", node.label, value),
        Some(value) => value.to_string(),
        None => node.label.clone(),
    }
}

fn initials(label: &str) -> String {
    let mut letters = Vec::new();
    for word in label.split_whitespace() {
        if let Some(ch) = word.chars().next() {
            letters.extend(ch.to_uppercase());
            if letters.len() >= 2 {
                break;
            }
        }
    }
    if letters.is_empty() {
        "?".to_string()
    } else {
        letters.into_iter().take(2).collect()
    }
}

/// Maps common icon names to a single glyph used both for layout measurement
/// and scene text painting.
pub(crate) fn icon_glyph(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_lowercase().as_str() {
        "x" | "close" | "cancel" => Some("×"),
        "plus" | "add" => Some("+"),
        "upload" | "attach" | "paperclip" => Some("↑"),
        "send" | "arrow-up" => Some("↑"),
        "search" | "magnifying-glass" => Some("⌕"),
        "check" => Some("✓"),
        "chevron-down" | "down" => Some("⌄"),
        "chevron-right" | "right" => Some("›"),
        "chevron-left" | "left" => Some("‹"),
        "more" | "more-horizontal" | "ellipsis" => Some("⋯"),
        "settings" | "gear" => Some("⚙"),
        _ => None,
    }
}

/// Role-appropriate display text used for leaf measurement (and mirrored by
/// the scene renderer). Returns `None` for structural container roles that do
/// not paint their own label.
fn display_text(node: &Node) -> Option<String> {
    let label = node.label.trim();
    let value = node.value.as_deref().unwrap_or("").trim();
    let props = node.compile_props();
    let free_text = props.free_text().trim();
    let text = match node.role {
        Role::Window
        | Role::Screen
        | Role::Scaffold
        | Role::Toolbar
        | Role::AppBar
        | Role::NavigationBar
        | Role::NavigationDrawer
        | Role::NavigationRail
        | Role::Stack
        | Role::Row
        | Role::Padding
        | Role::Grid
        | Role::Wrap
        | Role::Scroll
        | Role::List
        | Role::TabList
        | Role::TabPanel
        | Role::Table
        | Role::Spacer
        | Role::Separator
        | Role::Icon
        | Role::Image
        | Role::Skeleton
        | Role::Spinner
        | Role::Scrollbar
        | Role::Map
        | Role::WebView
        | Role::Video
        | Role::Canvas
        | Role::Slider => return None,
        Role::IconButton => icon_glyph(value).map(str::to_string).unwrap_or_else(|| {
            if !value.is_empty() {
                value.to_string()
            } else {
                label.to_string()
            }
        }),
        Role::Button | Role::Tab => {
            if !label.is_empty() {
                label.to_string()
            } else {
                value.to_string()
            }
        }
        Role::Badge | Role::Tag | Role::Chip => {
            if !value.is_empty() {
                value.to_string()
            } else {
                label.to_string()
            }
        }
        Role::DatePicker | Role::Upload | Role::MultiSelect | Role::Card => return None,
        Role::TextInput
        | Role::Search
        | Role::NumberInput
        | Role::MaskedInput
        | Role::TagInput
        | Role::OtpInput
        | Role::Textarea
        | Role::RichText
        | Role::Combobox
        | Role::TimePicker
        | Role::ColorPicker => {
            if !value.is_empty() {
                value.to_string()
            } else if field_wrapper_role(node.role) {
                free_text.to_string()
            } else if !label.is_empty() {
                label.to_string()
            } else {
                free_text.to_string()
            }
        }
        Role::Avatar => {
            if !label.is_empty() {
                initials(label)
            } else {
                initials(value)
            }
        }
        Role::ListItem => {
            let joined = join_label_value(node);
            if !joined.trim().is_empty() {
                joined
            } else {
                free_text.to_string()
            }
        }
        Role::Tooltip
        | Role::Banner
        | Role::Toast
        | Role::Empty
        | Role::Progress
        | Role::Statistic
        | Role::ExpansionTile
        | Role::CodeViewer
        | Role::Dialog
        | Role::Drawer
        | Role::BottomSheet
        | Role::ConfirmDialog
        | Role::Popover
        | Role::HoverCard
        | Role::PopupMenu
        | Role::ContextMenu
        | Role::CommandPalette
        | Role::FormField
        | Role::Checkbox
        | Role::Radio
        | Role::Switch
        | Role::Status
        | Role::Text
        | Role::Heading => {
            let joined = join_label_value(node);
            if !joined.trim().is_empty() {
                joined
            } else {
                free_text.to_string()
            }
        }
        _ => {
            if !value.is_empty() || !label.is_empty() {
                join_label_value(node)
            } else {
                free_text.to_string()
            }
        }
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

// ---- Description-token helpers (mirrors HTML layout descriptors) ------------

/// Cross/main axis alignment keyword.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// Stack alignment pair (`align-items`, `justify-content`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlignPair {
    pub items: Align,
    pub justify: Align,
}

impl AlignPair {
    pub const START: AlignPair = AlignPair {
        items: Align::Start,
        justify: Align::Start,
    };

    /// Matches the alignment flags accepted by the `stack` role.
    pub fn from_flags(flags: &[&str]) -> Option<Self> {
        for flag in flags {
            let pair = match *flag {
                "top-left" => AlignPair {
                    items: Align::Start,
                    justify: Align::Start,
                },
                "top-right" => AlignPair {
                    items: Align::Start,
                    justify: Align::End,
                },
                "bottom-left" => AlignPair {
                    items: Align::End,
                    justify: Align::Start,
                },
                "bottom-right" => AlignPair {
                    items: Align::End,
                    justify: Align::End,
                },
                "center" => AlignPair {
                    items: Align::Center,
                    justify: Align::Center,
                },
                "top" => AlignPair {
                    items: Align::Start,
                    justify: Align::Center,
                },
                "bottom" => AlignPair {
                    items: Align::End,
                    justify: Align::Center,
                },
                "left" => AlignPair {
                    items: Align::Center,
                    justify: Align::Start,
                },
                "right" => AlignPair {
                    items: Align::Center,
                    justify: Align::End,
                },
                "stretch" => AlignPair {
                    items: Align::Stretch,
                    justify: Align::Stretch,
                },
                _ => continue,
            };
            return Some(pair);
        }
        None
    }

    /// Maps a compiled `trel_core::Alignment` token/view to renderer axes.
    pub fn from_alignment(alignment: trel_core::Alignment) -> Self {
        use trel_core::Alignment as Core;
        match alignment {
            Core::TopLeft => Self {
                items: Align::Start,
                justify: Align::Start,
            },
            Core::TopRight => Self {
                items: Align::Start,
                justify: Align::End,
            },
            Core::BottomLeft => Self {
                items: Align::End,
                justify: Align::Start,
            },
            Core::BottomRight => Self {
                items: Align::End,
                justify: Align::End,
            },
            Core::Center => Self {
                items: Align::Center,
                justify: Align::Center,
            },
            Core::Top => Self {
                items: Align::Start,
                justify: Align::Center,
            },
            Core::Bottom => Self {
                items: Align::End,
                justify: Align::Center,
            },
            Core::Left => Self {
                items: Align::Center,
                justify: Align::Start,
            },
            Core::Right => Self {
                items: Align::Center,
                justify: Align::End,
            },
            Core::Stretch => Self {
                items: Align::Stretch,
                justify: Align::Stretch,
            },
        }
    }
}

/// Parsed `grid` specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSpec {
    pub cols: u16,
    pub gap: u32,
}

/// Parsed `wrap` specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapSpec {
    pub gap: u32,
    pub align: Align,
}

/// Parsed `padding` specification in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaddingSpec {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// Parsed `scroll` specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollSpec {
    pub horizontal: bool,
    /// Vertical scroll viewport max height, when bounded.
    pub max_height: Option<Dimension>,
    /// Horizontal scroll viewport max width, when bounded.
    pub max_width: Option<Dimension>,
}

/// Parsed list virtualization/viewport specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListSpec {
    pub virtualized: bool,
    pub max_height: Option<Dimension>,
    pub item_height: Option<f32>,
}

fn u32_value(node: &Node) -> Option<u32> {
    node.value
        .as_deref()
        .and_then(|value| value.trim().parse::<u32>().ok())
}

/// Parses `cols=N gap=N` (with `value` as a fallback for `cols`).
pub fn grid_spec(node: &Node) -> GridSpec {
    let props = node.compile_props();
    let grid = props.grid_props(u32_value(node));
    GridSpec {
        cols: grid.columns as u16,
        gap: grid.gap,
    }
}

/// Parses `gap=N` and `start`/`end` alignment flags for `wrap`.
pub fn wrap_spec(node: &Node) -> WrapSpec {
    let props = node.compile_props();
    let wrap = props.wrap_props();
    let align = match wrap.alignment {
        trel_core::WrapAlignment::Start => Align::Start,
        trel_core::WrapAlignment::Center => Align::Center,
        trel_core::WrapAlignment::End => Align::End,
    };
    WrapSpec {
        gap: wrap.gap,
        align,
    }
}

/// Parses `p`, `px`, `py`, `pt`, `pr`, `pb`, `pl` (with `value` fallback).
pub fn padding_spec(node: &Node) -> PaddingSpec {
    let props = node.compile_props();
    let edges = props.padding(u32_value(node));
    PaddingSpec {
        top: edges.top as f32,
        right: edges.right as f32,
        bottom: edges.bottom as f32,
        left: edges.left as f32,
    }
}

/// Parses optional `gap=N` and padding shorthand tokens from free-form
/// descriptions such as Window, Screen and Scaffold.
pub fn description_style_overrides(node: &Node) -> Option<trel_core::NodeStyle> {
    let description = node.description.as_deref()?;
    let mut values: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    for token in description.split_whitespace() {
        let Some((key, raw)) = token.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !matches!(key, "p" | "px" | "py" | "pt" | "pr" | "pb" | "pl" | "gap") {
            continue;
        }
        let Ok(value) = raw.trim().parse::<u32>() else {
            continue;
        };
        values.insert(key, value);
    }
    if values.is_empty() {
        return None;
    }
    let mut style = trel_core::NodeStyle::new();
    let p = values.get("p").copied().map(|v| v.clamp(0, 256));
    let px = values.get("px").copied().map(|v| v.clamp(0, 256)).or(p);
    let py = values.get("py").copied().map(|v| v.clamp(0, 256)).or(p);
    let top = values.get("pt").copied().map(|v| v.clamp(0, 256)).or(py);
    let right = values.get("pr").copied().map(|v| v.clamp(0, 256)).or(px);
    let bottom = values.get("pb").copied().map(|v| v.clamp(0, 256)).or(py);
    let left = values.get("pl").copied().map(|v| v.clamp(0, 256)).or(px);
    if top.is_some() || right.is_some() || bottom.is_some() || left.is_some() {
        let dim = |v: Option<u32>| v.map(|v| trel_core::Dimension::px(v as f32));
        style = style.padding(trel_core::Edges {
            top: dim(top),
            right: dim(right),
            bottom: dim(bottom),
            left: dim(left),
        });
    }
    if let Some(gap) = values.get("gap") {
        style = style.gap(trel_core::Dimension::px((*gap).clamp(0, 96) as f32));
    }
    (!style.is_empty()).then_some(style)
}

fn has_explicit_gap(node: &Node) -> bool {
    if node
        .style
        .as_ref()
        .and_then(|style| style.gap.as_ref())
        .is_some()
    {
        return true;
    }
    if let Some(variant) = node.variant.as_deref() {
        if variant_style(node.role, variant).gap.is_some() {
            return true;
        }
    }
    if let Some(size) = node.size.as_deref() {
        if size_style(node.role, size).gap.is_some() {
            return true;
        }
    }
    false
}

fn description_gap(node: &Node) -> Option<f32> {
    let description = node.description.as_deref()?;
    let mut gap = None;
    for token in description.split_whitespace() {
        let Some((key, raw)) = token.split_once('=') else {
            continue;
        };
        if key.trim() != "gap" {
            continue;
        }
        if let Ok(value) = raw.trim().parse::<f32>() {
            if value.is_finite() {
                gap = Some(value.clamp(0.0, 96.0));
            }
        }
    }
    gap
}

fn parse_pixel_or_percent(raw: &str, min: f32, max: f32) -> Option<Dimension> {
    Dimension::parse(raw, min, max)
}

/// Parses `max-h=N` / `max-w=N` / `horizontal` with `value` fallback. Pixel
/// extents clamp to `32..=4096`; percentages are accepted as parent fractions.
pub fn scroll_spec(node: &Node) -> ScrollSpec {
    let props = node.compile_props();
    let fallback_extent = u32_value(node);
    let bound = |key: &str| -> Option<Dimension> {
        let parsed = props
            .get(key)
            .and_then(|raw| parse_pixel_or_percent(raw, 32.0, 4096.0));
        parsed.or_else(|| {
            fallback_extent.map(|value| Dimension::Pixels(value.clamp(32, 4096) as f32))
        })
    };
    if props.has_flag("horizontal") {
        ScrollSpec {
            horizontal: true,
            max_height: None,
            max_width: bound("max-w"),
        }
    } else {
        ScrollSpec {
            horizontal: false,
            max_height: bound("max-h").or(Some(Dimension::Pixels(240.0))),
            max_width: None,
        }
    }
}

/// Parses list virtualization tokens and viewport height bounds.
pub fn list_spec(node: &Node) -> ListSpec {
    let props = node.compile_props();
    let virtualized = props.has_flag("virtual");
    let item_height = props
        .get("item-h")
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .map(|value| (value as f32).clamp(16.0, 512.0));
    let explicit_max = props
        .get("max-h")
        .and_then(|raw| Dimension::parse(raw, 32.0, 4096.0));
    let max_height = explicit_max.or_else(|| {
        if virtualized {
            let viewport = item_height
                .map(|height| (height * 8.0).clamp(32.0, 4096.0))
                .unwrap_or(320.0);
            Some(Dimension::Pixels(viewport))
        } else {
            None
        }
    });
    ListSpec {
        virtualized,
        max_height,
        item_height,
    }
}

/// Parses stack alignment flags; defaults to top-left.
pub fn stack_alignment(node: &Node) -> AlignPair {
    let props = node.compile_props();
    AlignPair::from_alignment(props.alignment())
}

/// A resolved length: either logical pixels or a fraction of the parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dimension {
    Pixels(f32),
    /// Fraction in `0.0..=1.0` (parsed from `50%`).
    Percent(f32),
}

impl Dimension {
    pub const fn pixels(px: f32) -> Self {
        Dimension::Pixels(px)
    }

    pub const fn percent(fraction: f32) -> Self {
        Dimension::Percent(fraction)
    }

    /// Resolves the dimension against an available parent extent.
    pub fn resolve(self, available: f32) -> f32 {
        match self {
            Dimension::Pixels(px) => px,
            Dimension::Percent(fraction) => available * fraction,
        }
    }

    /// Parses `120`, `120px` or `50%` (percent values are clamped to `0..=100`).
    /// Pixel values are clamped to `min..=max`.
    pub fn parse(raw: &str, min: f32, max: f32) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        if let Some(percent) = raw.strip_suffix('%') {
            let value = percent.trim().parse::<f32>().ok()?;
            if !value.is_finite() {
                return None;
            }
            return Some(Dimension::Percent((value / 100.0).clamp(0.0, 1.0)));
        }
        let raw = raw
            .strip_suffix("px")
            .or_else(|| raw.strip_suffix("PX"))
            .unwrap_or(raw)
            .trim();
        let value = raw.parse::<f32>().ok()?;
        if !value.is_finite() {
            return None;
        }
        Some(Dimension::Pixels(value.clamp(min, max)))
    }

    /// Parses a positioned offset, allowing negative pixels and percentages.
    pub fn parse_offset(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        if let Some(percent) = raw.strip_suffix('%') {
            let value = percent.trim().parse::<f32>().ok()?;
            if !value.is_finite() {
                return None;
            }
            return Some(Dimension::Percent((value / 100.0).clamp(-1.0, 1.0)));
        }
        let raw = raw
            .strip_suffix("px")
            .or_else(|| raw.strip_suffix("PX"))
            .unwrap_or(raw)
            .trim();
        let value = raw.parse::<f32>().ok()?;
        if !value.is_finite() {
            return None;
        }
        Some(Dimension::Pixels(value.clamp(-8192.0, 8192.0)))
    }
}

/// Size constraints parsed from `w/h/min-w/min-h/max-w/max-h` tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxSpec {
    pub width: Option<Dimension>,
    pub height: Option<Dimension>,
    pub min_width: Option<Dimension>,
    pub min_height: Option<Dimension>,
    pub max_width: Option<Dimension>,
    pub max_height: Option<Dimension>,
}

impl BoxSpec {
    pub fn is_empty(&self) -> bool {
        self.width.is_none()
            && self.height.is_none()
            && self.min_width.is_none()
            && self.min_height.is_none()
            && self.max_width.is_none()
            && self.max_height.is_none()
    }
}

fn dimension_token(node: &Node, key: &str, min: f32, max: f32) -> Option<Dimension> {
    node.compile_props()
        .get(key)
        .and_then(|raw| Dimension::parse(raw, min, max))
}

/// Parses box size constraints. Pixel tokens clamp to `0..=8192`; `%` tokens
/// resolve relative to the parent container.
pub fn box_spec(node: &Node) -> BoxSpec {
    BoxSpec {
        width: dimension_token(node, "w", 0.0, 8192.0),
        height: dimension_token(node, "h", 0.0, 8192.0),
        min_width: dimension_token(node, "min-w", 0.0, 8192.0),
        min_height: dimension_token(node, "min-h", 0.0, 8192.0),
        max_width: dimension_token(node, "max-w", 0.0, 8192.0),
        max_height: dimension_token(node, "max-h", 0.0, 8192.0),
    }
}

/// Parsed `Positioned` specification: alignment plus optional offsets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedSpec {
    pub align: AlignPair,
    pub top: Option<Dimension>,
    pub right: Option<Dimension>,
    pub bottom: Option<Dimension>,
    pub left: Option<Dimension>,
}

impl PositionedSpec {
    /// Whether explicit absolute offsets (or `x`/`y` shorthands) were given.
    pub fn has_offsets(&self) -> bool {
        self.top.is_some() || self.right.is_some() || self.bottom.is_some() || self.left.is_some()
    }
}

/// Parses alignment flags and optional `top/right/bottom/left` (or `x`/`y`)
/// offsets for `Positioned`. Offsets may be pixels or percentages.
pub fn positioned_spec(node: &Node) -> PositionedSpec {
    let props = node.compile_props();
    let align = AlignPair::from_alignment(props.alignment());
    let offset = |keys: &[&str]| -> Option<Dimension> {
        keys.iter()
            .find_map(|key| props.get(key).and_then(Dimension::parse_offset))
    };
    PositionedSpec {
        align,
        top: offset(&["top", "y", "offset-y"]),
        right: offset(&["right", "right-offset"]),
        bottom: offset(&["bottom"]),
        left: offset(&["left", "x", "offset-x"]),
    }
}

// ---- Tests -----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::Size;
    use trel_core::{Dimension as CoreDimension, NodeStyle, Role};

    fn fixed_text(id: &str, width: f32, height: f32) -> Node {
        Node::new(id, Role::Text, "x").style(
            NodeStyle::new()
                .with_width(CoreDimension::Px(width))
                .with_height(CoreDimension::px(height)),
        )
    }

    fn approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 0.75,
            "expected {expected}, got {actual}"
        );
    }

    fn approx_rect(rect: Rect, x: f32, y: f32, w: f32, h: f32) {
        approx(rect.x, x);
        approx(rect.y, y);
        approx(rect.width, w);
        approx(rect.height, h);
    }

    #[test]
    fn viewport_fill_window_and_scaffold() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();

        let window_tree = SemanticTree::new(Node::new("root", Role::Window, "App"));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&window_tree, &theme, &mut text, Size::new(400.0, 300.0));
        let root = &result.boxes["root"];
        approx_rect(root.rect, 0.0, 0.0, 400.0, 300.0);
        approx_rect(root.content_rect, 0.0, 0.0, 400.0, 300.0);
        assert_eq!(result.order, vec!["root".to_string()]);
        assert_eq!(result.stats.created, 1);
        assert!(result.stats.dirty);

        let scaffold_tree = SemanticTree::new(
            Node::new("root", Role::Scaffold, "App")
                .child(Node::new("body", Role::Stack, "Body").style(NodeStyle::new().flex_1(true))),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&scaffold_tree, &theme, &mut text, Size::new(320.0, 200.0));
        approx_rect(result.boxes["root"].rect, 0.0, 0.0, 320.0, 200.0);
        approx_rect(result.boxes["body"].rect, 0.0, 0.0, 320.0, 200.0);
    }

    #[test]
    fn stack_and_row_order_and_gaps() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();

        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("stack", Role::Stack, "Stack")
                    .description("top-left")
                    .style(NodeStyle::new().gap(CoreDimension::px(12.0)))
                    .children(vec![
                        fixed_text("a", 40.0, 20.0),
                        Node::new("row", Role::Row, "Row")
                            .style(NodeStyle::new().gap(CoreDimension::px(10.0)))
                            .children(vec![
                                fixed_text("b", 40.0, 20.0),
                                fixed_text("c", 40.0, 20.0),
                            ]),
                    ]),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        approx_rect(result.boxes["a"].rect, 0.0, 0.0, 40.0, 20.0);
        // Row is the second Stack child, 12px gap after the 20px tall first child.
        approx_rect(result.boxes["row"].rect, 0.0, 32.0, 90.0, 20.0);
        approx_rect(result.boxes["b"].rect, 0.0, 32.0, 40.0, 20.0);
        approx_rect(result.boxes["c"].rect, 50.0, 32.0, 40.0, 20.0);
        let expected_order: Vec<String> = ["root", "stack", "a", "row", "b", "c"]
            .iter()
            .map(|id| id.to_string())
            .collect();
        assert_eq!(result.order, expected_order);
    }

    #[test]
    fn padding_and_content_rect() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("pad", Role::Padding, "Pad")
                    .description("p=16 px=24")
                    .child(fixed_text("child", 50.0, 20.0)),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let pad = &result.boxes["pad"];
        approx_rect(pad.rect, 0.0, 0.0, 400.0, 52.0);
        approx_rect(pad.content_rect, 24.0, 16.0, 352.0, 20.0);
        approx_rect(result.boxes["child"].rect, 24.0, 16.0, 50.0, 20.0);

        // Screen uses role default padding 24 / gap 16 overridden by description tokens.
        let screen_tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("screen", Role::Screen, "Screen")
                    .description("p=10 gap=6")
                    .children(vec![
                        fixed_text("s1", 20.0, 10.0),
                        fixed_text("s2", 20.0, 10.0),
                    ]),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&screen_tree, &theme, &mut text, Size::new(200.0, 100.0));
        let screen = &result.boxes["screen"];
        approx_rect(screen.rect, 0.0, 0.0, 200.0, 100.0);
        approx_rect(screen.content_rect, 10.0, 10.0, 180.0, 80.0);
        approx_rect(result.boxes["s1"].rect, 10.0, 10.0, 20.0, 10.0);
        approx_rect(result.boxes["s2"].rect, 10.0, 26.0, 20.0, 10.0);
    }

    #[test]
    fn fixed_and_percent_sizes() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(
                    Node::new("fixed", Role::Text, "Fixed").style(
                        NodeStyle::new()
                            .with_width(CoreDimension::px(120.0))
                            .with_height(CoreDimension::px(40.0)),
                    ),
                )
                .child(
                    Node::new("percent", Role::Text, "Percent").style(
                        NodeStyle::new()
                            .with_width(CoreDimension::percent(50.0))
                            .with_height(CoreDimension::percent(50.0)),
                    ),
                ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        approx_rect(result.boxes["fixed"].rect, 0.0, 0.0, 120.0, 40.0);
        approx_rect(result.boxes["percent"].rect, 0.0, 40.0, 200.0, 150.0);
    }

    #[test]
    fn grid_columns_and_gap() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let cells: Vec<Node> = (0..6)
            .map(|index| {
                Node::new(format!("c{index}"), Role::Text, "Cell")
                    .style(NodeStyle::new().with_height(CoreDimension::px(20.0)))
            })
            .collect();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("grid", Role::Grid, "Grid")
                    .description("cols=3 gap=10")
                    .children(cells),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(320.0, 200.0));
        approx_rect(result.boxes["grid"].rect, 0.0, 0.0, 320.0, 50.0);
        approx_rect(result.boxes["c0"].rect, 0.0, 0.0, 100.0, 20.0);
        approx_rect(result.boxes["c1"].rect, 110.0, 0.0, 100.0, 20.0);
        approx_rect(result.boxes["c2"].rect, 220.0, 0.0, 100.0, 20.0);
        approx_rect(result.boxes["c3"].rect, 0.0, 30.0, 100.0, 20.0);
        approx_rect(result.boxes["c5"].rect, 220.0, 30.0, 100.0, 20.0);
    }

    #[test]
    fn positioned_absolute_px_and_percent_offsets() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(
                    Node::new("p1", Role::Positioned, "P1").description("top=12 left=10 w=80 h=30"),
                )
                .child(Node::new("p2", Role::Positioned, "P2").description("x=50% y=25% w=40 h=20"))
                .child(
                    Node::new("p3", Role::Positioned, "P3").description("top=-4 left=-6 w=30 h=16"),
                )
                .child(
                    Node::new("p4", Role::Positioned, "P4")
                        .description("right=10 bottom=20 w=40 h=20"),
                ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        approx_rect(result.boxes["p1"].rect, 10.0, 12.0, 80.0, 30.0);
        approx_rect(result.boxes["p2"].rect, 200.0, 75.0, 40.0, 20.0);
        approx_rect(result.boxes["p3"].rect, -6.0, -4.0, 30.0, 16.0);
        approx_rect(result.boxes["p4"].rect, 350.0, 260.0, 40.0, 20.0);
    }

    #[test]
    fn scroll_max_height_and_clip_propagation() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("scroll", Role::Scroll, "Scroll")
                    .description("max-h=100")
                    .children(vec![
                        fixed_text("c1", 60.0, 60.0),
                        fixed_text("c2", 60.0, 60.0),
                        fixed_text("c3", 60.0, 60.0),
                    ]),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 400.0));
        let scroll_box = &result.boxes["scroll"];
        approx_rect(scroll_box.rect, 0.0, 0.0, 300.0, 100.0);
        // Children overflow the 100px scroll viewport; last child extends below.
        approx_rect(result.boxes["c3"].rect, 0.0, 144.0, 60.0, 60.0);
        assert_eq!(result.boxes["c2"].clip, Some(scroll_box.rect));
        assert_eq!(result.boxes["c3"].clip, Some(scroll_box.rect));
        assert_eq!(scroll_box.scroll_offset, Point::ZERO);
    }

    #[test]
    fn text_measure_leaf_width_and_height() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let label = "Hello wgpu layout";
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("stack", Role::Stack, "Stack")
                    .description("top-left")
                    .child(Node::new("text", Role::Text, label))
                    .child(Node::new("button", Role::Button, "Save")),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));

        let text_node = tree.find("text").unwrap();
        let compiled = theme.resolve_style(text_node);
        let spec = TextStyleSpec::from_compiled(&compiled, &theme);
        let metrics = text.measure(label, &spec, None);
        let text_rect = result.boxes["text"].rect;
        approx(text_rect.width, metrics.width);
        approx(text_rect.height, metrics.height);

        let button_node = tree.find("button").unwrap();
        let button_compiled = theme.resolve_style(button_node);
        let button_spec = TextStyleSpec::from_compiled(&button_compiled, &theme);
        let button_metrics = text.measure("Save", &button_spec, None);
        let button_rect = result.boxes["button"].rect;
        approx(button_rect.height, 36.0);
        approx(button_rect.width, button_metrics.width + 32.0);
    }

    #[test]
    fn reconcile_stats_and_cache_hits() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(fixed_text("a", 40.0, 20.0))
                .child(Node::new("b", Role::Button, "Save")),
        );
        let mut engine = LayoutEngine::new();
        let first = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        assert_eq!(first.stats.created, 3);
        assert_eq!(engine.layout_stats().layout_runs, 1);
        assert_eq!(engine.layout_stats().cache_hits, 0);

        // Same tree + viewport: result cached, no Taffy recompute.
        let second = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        assert_eq!(second.stats.reused, 3);
        assert_eq!(second.stats.created, 0);
        assert!(!second.stats.dirty);
        assert_eq!(engine.layout_stats().layout_runs, 1);
        assert_eq!(engine.layout_stats().cache_hits, 1);
        assert_eq!(second.boxes["a"].rect, first.boxes["a"].rect);

        // Changed viewport invalidates the cache and recomputes without new Taffy nodes.
        let third = engine.layout(&tree, &theme, &mut text, Size::new(500.0, 300.0));
        assert_eq!(third.viewport, Size::new(500.0, 300.0));
        assert_eq!(engine.layout_stats().layout_runs, 2);
        assert_eq!(engine.layout_stats().cache_hits, 1);

        // Content update reuses ids, updates the changed node and removes/adds others.
        let changed = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(fixed_text("a", 40.0, 20.0))
                .child(Node::new("c", Role::Button, "New")),
        );
        let fourth = engine.layout(&changed, &theme, &mut text, Size::new(500.0, 300.0));
        assert_eq!(fourth.stats.created, 1);
        assert_eq!(fourth.stats.removed, 1);
        assert_eq!(fourth.stats.updated, 1);
        assert_eq!(fourth.stats.reused, 2);
        assert!(fourth.stats.dirty);
        assert!(engine.layout_stats().updated_taffy_nodes >= 1);
        assert!(engine.layout_stats().removed_taffy_nodes >= 1);
    }

    #[test]
    fn description_helpers_match_html_semantics() {
        let grid = Node::new("g", Role::Grid, "G").description("cols=4 gap=16");
        assert_eq!(grid_spec(&grid), GridSpec { cols: 4, gap: 16 });
        assert_eq!(grid_spec(&Node::new("g", Role::Grid, "G")).cols, 2);
        let padding = Node::new("p", Role::Padding, "P").description("p=4 pt=12 pr=6 pb=2 pl=10");
        assert_eq!(
            padding_spec(&padding),
            PaddingSpec {
                top: 12.0,
                right: 6.0,
                bottom: 2.0,
                left: 10.0
            }
        );
        let scroll = Node::new("s", Role::Scroll, "S").description("max-h=50%");
        assert_eq!(
            scroll_spec(&scroll).max_height,
            Some(Dimension::Percent(0.5))
        );
        let positioned =
            Node::new("p", Role::Positioned, "P").description("bottom-right x=-12 y=50%");
        let spec = positioned_spec(&positioned);
        assert!(spec.has_offsets());
        assert_eq!(spec.left, Some(Dimension::Pixels(-12.0)));
        assert_eq!(spec.top, Some(Dimension::Percent(0.5)));
        let list = Node::new("l", Role::List, "L").description("virtual item-h=40");
        let spec = list_spec(&list);
        assert!(spec.virtualized);
        assert_eq!(spec.item_height, Some(40.0));
        assert_eq!(spec.max_height, Some(Dimension::Pixels(320.0)));
    }

    #[test]
    fn icon_button_measures_icon_glyph_and_positions_tooltip_overlay() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let button = Node::new("btn", Role::IconButton, "Attach files")
            .value("upload")
            .style(
                NodeStyle::new()
                    .with_width(CoreDimension::px(32.0))
                    .with_height(CoreDimension::px(32.0)),
            )
            .child(Node::new(
                "btn/tooltip",
                Role::Tooltip,
                "Attach files from your computer",
            ));
        assert_eq!(display_text(&button), Some("↑".to_string()));
        assert_eq!(icon_glyph("upload"), Some("↑"));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(button));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let rect = result.boxes["btn"].rect;
        approx_rect(rect, 0.0, 0.0, 32.0, 32.0);
        // The tooltip is an overlay: it does not affect the button box but is
        // laid out and anchored to it.
        let tooltip = result.boxes["btn/tooltip"].rect;
        assert!(tooltip.width > 0.0 && tooltip.height > 0.0);
        // Top placement overflows the viewport top, so it flips below the button.
        approx(tooltip.y, 32.0 + 9.0);
        assert!(tooltip.x >= 8.0);
        assert!(result.order.iter().any(|id| id == "btn/tooltip"));
        assert_eq!(result.boxes["btn/tooltip"].clip, None);
    }

    #[test]
    fn input_like_fields_fill_parent_content_width() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("screen", Role::Screen, "Screen").child(
                    Node::new("stack", Role::Stack, "Form")
                        .style(NodeStyle::new().gap(CoreDimension::px(8.0)))
                        .children(vec![
                            Node::new("text", Role::TextInput, "Name").value("Ada"),
                            Node::new("search", Role::Search, "Search"),
                            Node::new("combo", Role::Combobox, "Plan").value("Pro"),
                            Node::new("area", Role::Textarea, "Bio").value("Hello"),
                        ]),
                ),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 600.0));
        let stack = &result.boxes["stack"];
        approx_rect(stack.rect, 24.0, 24.0, 352.0, stack.rect.height);
        approx_rect(
            stack.content_rect,
            24.0,
            24.0,
            352.0,
            stack.content_rect.height,
        );
        for id in ["text", "search", "combo", "area"] {
            let rect = result.boxes[id].rect;
            approx(rect.x, stack.content_rect.x);
            approx(rect.width, stack.content_rect.width);
        }
    }

    #[test]
    fn explicit_input_width_overrides_html_fill_default() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("stack", Role::Stack, "Form")
                    .child(
                        Node::new("styled", Role::TextInput, "Styled")
                            .style(NodeStyle::new().with_width(CoreDimension::percent(50.0))),
                    )
                    .child(Node::new("token", Role::TextInput, "Token").description("w=120"))
                    .child(Node::new("auto", Role::TextInput, "Auto")),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        approx(result.boxes["styled"].rect.width, 200.0);
        approx(result.boxes["token"].rect.width, 120.0);
        approx(result.boxes["auto"].rect.width, 400.0);
    }

    #[test]
    fn slider_progress_and_spinner_dimensions() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("stack", Role::Stack, "Stack")
                    .description("stretch")
                    .children(vec![
                        Node::new("slider", Role::Slider, "Volume"),
                        Node::new("progress", Role::Progress, "Progress").value("40"),
                        Node::new("spinner", Role::Spinner, "Loading"),
                    ]),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let slider = &result.boxes["slider"];
        approx(slider.rect.width, 400.0);
        approx(slider.rect.height, 47.0);
        let progress = &result.boxes["progress"];
        approx(progress.rect.width, 400.0);
        approx(progress.rect.height, 35.0);
        let spinner = &result.boxes["spinner"];
        approx(spinner.rect.width, 18.0);
        approx(spinner.rect.height, 18.0);
    }

    #[test]
    fn row_inputs_shrink_instead_of_overflowing() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("screen", Role::Screen, "Screen").child(
                    Node::new("row", Role::Row, "Row")
                        .style(NodeStyle::new().gap(CoreDimension::px(8.0)))
                        .children(vec![
                            Node::new("first", Role::TextInput, "First"),
                            Node::new("second", Role::Search, "Second"),
                        ]),
                ),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let row = &result.boxes["row"];
        let first = &result.boxes["first"];
        let second = &result.boxes["second"];
        approx_rect(row.rect, 24.0, 24.0, 352.0, row.rect.height);
        assert!(first.rect.width >= 140.0);
        assert!(second.rect.width >= 140.0);
        assert!(first.rect.x >= row.content_rect.x - 0.5);
        assert!(first.rect.right() <= row.rect.right() + 0.75);
        assert!(second.rect.x >= row.content_rect.x - 0.5);
        assert!(second.rect.right() <= row.rect.right() + 0.75);
        assert!(
            row.rect.height > 36.0,
            "wide field rows wrap like CSS flex-wrap"
        );
    }

    #[test]
    fn list_flex_child_caps_height_and_clips_children() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let list = Node::new("list", Role::List, "List")
            .description("max-h=100")
            .style(NodeStyle::new().flex_1(true))
            .children(vec![
                fixed_text("c1", 60.0, 60.0),
                fixed_text("c2", 60.0, 60.0),
                fixed_text("c3", 60.0, 60.0),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(list));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 400.0));
        let list_rect = result.boxes["list"].rect;
        approx_rect(list_rect, 0.0, 0.0, 300.0, 100.0);
        // The theme List style contributes a 4px gap between children.
        approx_rect(result.boxes["c1"].rect, 0.0, 0.0, 60.0, 60.0);
        approx_rect(result.boxes["c2"].rect, 0.0, 64.0, 60.0, 60.0);
        approx_rect(result.boxes["c3"].rect, 0.0, 128.0, 60.0, 60.0);
        assert_eq!(result.boxes["c2"].clip, Some(list_rect));
        assert_eq!(result.boxes["c3"].clip, Some(list_rect));
    }

    #[test]
    fn table_headers_and_cells_share_columns() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(
            Node::new("table", Role::Table, "Team").children(vec![
                    Node::new("h-name", Role::ColumnHeader, "Name")
                        .action(trel_core::Action::Click),
                    Node::new("h-role", Role::ColumnHeader, "Role"),
                    Node::new("r1", Role::Row, "")
                        .child(Node::new("c1-name", Role::Cell, "").value("Ada"))
                        .child(Node::new("c1-role", Role::Cell, "").value("Engineer")),
                    Node::new("r2", Role::Row, "")
                        .child(Node::new("c2-name", Role::Cell, "").value("Grace"))
                        .child(Node::new("c2-role", Role::Cell, "").value("Admiral")),
                ]),
        ));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 400.0));
        let h_name = result.boxes["h-name"].rect;
        let h_role = result.boxes["h-role"].rect;
        assert!((h_name.y - h_role.y).abs() < 0.75, "headers share a row");
        assert!(h_name.right() <= h_role.x + 0.75);
        assert!(h_name.width > 150.0 && h_role.width > 150.0);
        let r1 = result.boxes["r1"].rect;
        assert!(r1.y >= h_name.bottom() - 0.75, "rows wrap below headers");
        for (header, cell) in [
            ("h-name", "c1-name"),
            ("h-role", "c1-role"),
            ("h-name", "c2-name"),
            ("h-role", "c2-role"),
        ] {
            let h = result.boxes[header].rect;
            let c = result.boxes[cell].rect;
            approx(c.x, h.x);
            approx(c.width, h.width);
        }
    }

    #[test]
    fn stepper_flows_vertically_with_row_heights() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(
            Node::new("steps", Role::Stepper, "Checkout").children(vec![
                Node::new("s1", Role::ListItem, "Account").description("Details"),
                Node::new("s2", Role::ListItem, "Profile").selected(true),
                Node::new("s3", Role::ListItem, "Done"),
            ]),
        ));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let s1 = result.boxes["s1"].rect;
        let s2 = result.boxes["s2"].rect;
        let s3 = result.boxes["s3"].rect;
        approx(s1.x, s2.x);
        approx(s2.x, s3.x);
        approx(s2.y - s1.bottom(), 12.0);
        approx(s3.y - s2.bottom(), 12.0);
        approx(s1.height, 43.5);
        approx(s2.height, 24.0);
        approx(s3.height, 24.0);
    }

    #[test]
    fn overlay_dialog_is_centered_and_shifts_descendants() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("dialog", Role::Dialog, "Confirm")
                    .child(Node::new("ok", Role::Button, "OK").action(trel_core::Action::Click)),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let dialog = result.boxes["dialog"].rect;
        approx(dialog.center().x, 200.0);
        approx(dialog.center().y, 150.0);
        assert!(dialog.width > 0.0 && dialog.width <= 368.0);
        assert!(dialog.height > 0.0);
        let ok = result.boxes["ok"].rect;
        approx(ok.right(), dialog.right() - 24.0);
        assert!(ok.x >= dialog.x);
        assert!(ok.y >= dialog.y);
        assert!(ok.bottom() <= dialog.bottom() + 0.75);
        approx(ok.bottom(), dialog.bottom() - 24.0);
        assert_eq!(result.boxes["ok"].clip, None);
        assert_eq!(result.boxes["dialog"].clip, None);
    }

    #[test]
    fn overlay_drawer_edges_and_bottom_sheet_anchor() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(Node::new("right", Role::Drawer, "Filters"))
                .child(Node::new("left", Role::Drawer, "Nav").description("left")),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(800.0, 600.0));
        let right = result.boxes["right"].rect;
        approx_rect(right, 440.0, 0.0, 360.0, 600.0);
        let left = result.boxes["left"].rect;
        approx_rect(left, 0.0, 0.0, 360.0, 600.0);

        let sheet_tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(
            Node::new("sheet", Role::BottomSheet, "Actions").child(Node::new(
                "share",
                Role::Button,
                "Share",
            )),
        ));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&sheet_tree, &theme, &mut text, Size::new(400.0, 300.0));
        let sheet = result.boxes["sheet"].rect;
        approx(sheet.x, 0.0);
        approx(sheet.width, 400.0);
        approx(sheet.bottom(), 300.0);
        assert!(sheet.height > 0.0 && sheet.height <= 255.0);
        let share = result.boxes["share"].rect;
        assert!(share.y >= sheet.y && share.y < sheet.bottom());
        assert_eq!(result.boxes["share"].clip, None);
    }

    #[test]
    fn overlay_toasts_stack_center_bottom() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(Node::new("toast1", Role::Toast, "Saved"))
                .child(Node::new("toast2", Role::Toast, "Failed")),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let first = result.boxes["toast1"].rect;
        let second = result.boxes["toast2"].rect;
        approx(first.x, 20.0);
        approx(second.x, 20.0);
        approx(first.width, 360.0);
        approx(second.bottom(), 272.0);
        approx(second.y - first.bottom(), 8.0);
        assert!(first.height > 0.0);
    }

    #[test]
    fn overlay_popover_flips_and_tooltip_sides() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("anchor", Role::Positioned, "Anchor")
                    .description("top=270 left=10 w=80 h=20")
                    .child(Node::new("pop", Role::Popover, "Menu")),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 300.0));
        let pop = result.boxes["pop"].rect;
        // Preferred bottom overflows the viewport and flips above the anchor.
        approx(pop.bottom(), 264.0);
        approx(pop.center().x, 50.0);
        assert!(pop.x >= 8.0 && pop.width > 0.0 && pop.width <= 300.0);

        let tooltip_tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("anchor", Role::Positioned, "Anchor")
                    .description("top=180 left=100 w=80 h=20")
                    .child(Node::new("tip", Role::Tooltip, "Help").description("right"))
                    .child(Node::new("top", Role::Tooltip, "Above").description("top")),
            ),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tooltip_tree, &theme, &mut text, Size::new(400.0, 300.0));
        let tip = result.boxes["tip"].rect;
        approx(tip.x, 189.0);
        approx(tip.center().y, 190.0);
        let top = result.boxes["top"].rect;
        approx(top.bottom(), 171.0);
    }

    #[test]
    fn overlay_loading_covers_viewport() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(Node::new(
            "loading",
            Role::LoadingOverlay,
            "Loading",
        )));
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 200.0));
        let loading = result.boxes["loading"].rect;
        approx(loading.x, 0.0);
        approx(loading.y, 0.0);
        approx(loading.width, 300.0);
        approx(loading.height, 120.0);
    }

    #[test]
    fn new_roles_have_default_nonzero_geometry() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let cases: &[(Role, Option<f32>, Option<f32>)] = &[
            (Role::Chart, Some(220.0), None),
            (Role::Calendar, Some(251.0), Some(280.0)),
            (Role::Heatmap, Some(160.0), None),
            (Role::Image, Some(160.0), None),
            (Role::Carousel, Some(200.0), None),
            (Role::Upload, Some(98.25), None),
            (Role::CodeViewer, None, None),
            (Role::RichText, None, None),
            (Role::TreeView, None, None),
            (Role::Timeline, None, None),
            (Role::Statistic, None, None),
            (Role::Form, None, None),
            (Role::FormField, None, None),
            (Role::Table, None, None),
            (Role::Rating, None, None),
            (Role::OtpInput, None, None),
            (Role::SegmentedButton, None, None),
            (Role::Pagination, None, None),
            (Role::Breadcrumb, None, None),
            (Role::Stepper, None, None),
            (Role::TagInput, None, None),
            (Role::MultiSelect, None, None),
            (Role::DatePicker, None, None),
            (Role::TimePicker, None, None),
            (Role::ColorPicker, None, None),
            (Role::MaskedInput, None, None),
        ];
        for &(role, expected_height, expected_width) in cases {
            let tree = SemanticTree::new(
                Node::new("root", Role::Window, "App").child(Node::new("node", role, "Content")),
            );
            let mut engine = LayoutEngine::new();
            let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 600.0));
            let rect = result.boxes["node"].rect;
            assert!(
                rect.width > 0.0 && rect.height > 0.0,
                "{role:?} produced empty rect {rect:?}"
            );
            if let Some(height) = expected_height {
                approx(rect.height, height);
            }
            if let Some(width) = expected_width {
                approx(rect.width, width);
            }
            if role == Role::CodeViewer {
                assert!(rect.height >= 80.0);
                approx(rect.width, 400.0);
            }
            if matches!(
                role,
                Role::TreeView | Role::Timeline | Role::Form | Role::FormField | Role::Table
            ) {
                approx(rect.width, 400.0);
            }
        }
        // Horizontal scrollbar fills width with an 8px thickness.
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(Node::new("bar", Role::Scrollbar, "Scroll").description("horizontal")),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 100.0));
        let bar = result.boxes["bar"].rect;
        approx(bar.width, 400.0);
        approx(bar.height, 8.0);
    }

    #[test]
    fn regular_scroll_offsets_reuse_layout_without_recomputing() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(
            Node::new("scroll", Role::Scroll, "Content").child(fixed_text("item", 100.0, 1000.0)),
        ));
        let mut engine = LayoutEngine::new();
        let initial =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 200.0), &{
                let mut offsets = HashMap::new();
                offsets.insert("scroll".to_string(), Point::ZERO);
                offsets
            });
        let baseline_runs = engine.layout_stats().layout_runs;
        let mut offsets = HashMap::new();
        offsets.insert("scroll".to_string(), Point::new(0.0, 120.0));
        let scrolled =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 200.0), &offsets);
        assert_eq!(engine.layout_stats().layout_runs, baseline_runs);
        assert_eq!(
            scrolled.boxes["scroll"].scroll_offset,
            Point::new(0.0, 120.0)
        );
        assert_eq!(scrolled.boxes["item"].rect, initial.boxes["item"].rect);
    }

    #[test]
    fn cached_scroll_refreshes_descendant_clips() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let list = Node::new("list", Role::List, "Rows")
            .style(
                NodeStyle::new()
                    .with_width(CoreDimension::percent(100.0))
                    .with_height(CoreDimension::px(100.0))
                    .margin(trel_core::Edges {
                        top: Some(CoreDimension::px(150.0)),
                        ..trel_core::Edges::default()
                    }),
            )
            .child(fixed_text("item", 100.0, 40.0));
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("scroll", Role::Scroll, "Content")
                    .style(
                        NodeStyle::new()
                            .with_width(CoreDimension::percent(100.0))
                            .with_height(CoreDimension::px(200.0)),
                    )
                    .child(list),
            ),
        );
        let mut engine = LayoutEngine::new();
        let initial = engine.layout_with_scroll(
            &tree,
            &theme,
            &mut text,
            Size::new(300.0, 200.0),
            &HashMap::new(),
        );
        let initial_clip = initial.boxes["item"].clip.expect("item clip");
        approx(initial_clip.y, 150.0);
        approx(initial_clip.bottom(), 200.0);
        let baseline_runs = engine.layout_stats().layout_runs;

        let mut offsets = HashMap::new();
        offsets.insert("scroll".to_string(), Point::new(0.0, 50.0));
        let scrolled =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 200.0), &offsets);
        assert_eq!(engine.layout_stats().layout_runs, baseline_runs);
        let scrolled_clip = scrolled.boxes["item"].clip.expect("item clip");
        approx(scrolled_clip.y, 100.0);
        approx(scrolled_clip.bottom(), 200.0);
        approx(scrolled.boxes["item"].rect.y, 150.0);
    }

    #[test]
    fn complex_virtual_lists_flow_instead_of_fixed_row_virtualization() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let message = |id: &str, body: &str| {
            Node::new(id, Role::Stack, "").child(Node::new(format!("{id}/text"), Role::Text, body))
        };
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("messages", Role::List, "Messages")
                    .description("virtual max-h=600")
                    .children(vec![
                        message("m1", "First message body"),
                        message("m2", "Second message body"),
                    ]),
            ),
        );
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 800.0));
        assert!(!layout.virtual_metrics.contains_key("messages"));
        let first = layout.boxes["m1"].rect;
        let second = layout.boxes["m2"].rect;
        assert!(
            second.y >= first.y + first.height,
            "complex messages should not overlap: {first:?} vs {second:?}"
        );
    }

    #[test]
    fn collapsed_expansion_tile_keeps_header_height_and_hides_body_space() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let collapsed = Node::new("tile", Role::ExpansionTile, "Advanced settings")
            .description("Optional configuration")
            .child(Node::new("tile/body", Role::Text, "Hidden body"));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(collapsed));
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 200.0));
        let tile = layout.boxes["tile"].rect;
        assert!(tile.height >= 44.0, "collapsed tile height {}", tile.height);
        let body = layout.boxes["tile/body"].rect;
        assert!(
            body.height <= 0.5,
            "collapsed body should occupy no layout space: {body:?}"
        );
    }

    #[test]
    fn virtual_list_windows_visible_rows_and_scroll_offsets() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let rows: Vec<Node> = (0..100)
            .map(|index| Node::new(format!("row{index}"), Role::ListItem, "Row"))
            .collect();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("list", Role::List, "Rows")
                    .description("virtual max-h=320 item-h=36")
                    .children(rows),
            ),
        );
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 400.0));
        let metrics = layout.virtual_metrics.get("list").expect("virtual metrics");
        assert_eq!(metrics.item_count, 100);
        assert_eq!(metrics.max_offset, 3280.0);
        assert_eq!((metrics.start_index, metrics.end_index), (0, 13));
        assert_eq!(layout.boxes["list"].rect.height, 320.0);
        assert!(layout.boxes.contains_key("row0"));
        assert!(layout.boxes.contains_key("row12"));
        assert!(!layout.boxes.contains_key("row13"));
        assert_eq!(layout.order.len(), 15);
        approx(layout.boxes["row12"].rect.y, 12.0 * 36.0);
        assert_eq!(layout.boxes["row12"].clip, Some(layout.boxes["list"].rect));

        let mut scrolls = std::collections::HashMap::new();
        scrolls.insert("list".to_string(), Point::new(0.0, 1000.0));
        let mid =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 400.0), &scrolls);
        let mid_metrics = mid.virtual_metrics.get("list").expect("metrics");
        assert_eq!(mid_metrics.offset_y, 1000.0);
        assert_eq!((mid_metrics.start_index, mid_metrics.end_index), (23, 41));
        assert!(mid.boxes.contains_key("row23"));
        assert!(!mid.boxes.contains_key("row22"));
        assert!(mid.boxes.contains_key("row40"));
        assert!(!mid.boxes.contains_key("row41"));
        assert_eq!(mid.boxes["list"].scroll_offset, Point::new(0.0, 1000.0));
        let runs_before = engine.layout_stats().layout_runs;
        let cached =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 400.0), &scrolls);
        assert_eq!(engine.layout_stats().layout_runs, runs_before);
        assert_eq!(cached.virtual_metrics.get("list").unwrap().offset_y, 1000.0);

        scrolls.insert("list".to_string(), Point::new(0.0, 99_999.0));
        let tail =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 400.0), &scrolls);
        let tail_metrics = tail.virtual_metrics.get("list").expect("metrics");
        assert_eq!(tail_metrics.offset_y, 3280.0);
        assert_eq!(
            (tail_metrics.start_index, tail_metrics.end_index),
            (87, 100)
        );
        assert!(tail.boxes.contains_key("row99"));
        assert!(!tail.boxes.contains_key("row0"));
        let tail_rect = tail.boxes["row99"].rect;
        approx(tail_rect.y, 99.0 * 36.0);
        assert_eq!(tail.boxes["row99"].clip, Some(tail.boxes["list"].rect));
        // Painted position after the scroll offset remains inside the list viewport.
        let painted_y = tail_rect.y - tail_metrics.offset_y;
        assert!(painted_y >= tail.boxes["list"].rect.y);
        assert!(painted_y < tail.boxes["list"].rect.bottom());

        // Large non-virtual lists keep all children.
        let small_rows: Vec<Node> = (0..10)
            .map(|index| Node::new(format!("s{index}"), Role::ListItem, "Row"))
            .collect();
        let small_tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(Node::new("list", Role::List, "Rows").children(small_rows)),
        );
        let mut engine = LayoutEngine::new();
        let small = engine.layout(&small_tree, &theme, &mut text, Size::new(300.0, 400.0));
        assert!(small.virtual_metrics.is_empty());
        assert!(small.boxes.contains_key("s9"));
    }

    #[test]
    fn virtual_table_layouts_rows_absolute_with_fixed_height() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let rows: Vec<Node> = (0..40)
            .map(|index| {
                Node::new(format!("row{index}"), Role::Row, "").child(Node::new(
                    format!("cell{index}"),
                    Role::Cell,
                    "Cell",
                ))
            })
            .collect();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(Node::new("table", Role::Table, "Table").children(rows)),
        );
        let mut engine = LayoutEngine::new();
        let result = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 400.0));
        let metrics = result.virtual_metrics.get("table").expect("table metrics");
        assert_eq!(metrics.item_count, 40);
        assert_eq!(metrics.item_height, 36.0);
        assert_eq!(metrics.start_index, 0);
        assert!(result.boxes.contains_key("row0"));
        assert!(!result.boxes.contains_key("row39"));
        approx(result.boxes["row0"].rect.height, 36.0);
        approx(result.boxes["row0"].rect.width, 300.0);
        assert_eq!(result.boxes["row0"].clip, Some(result.boxes["table"].rect));
    }

    #[test]
    fn clip_under_scrolled_parent_uses_painted_coordinates() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let scroll = Node::new("scroll", Role::Scroll, "Scroll")
            .style(
                NodeStyle::new()
                    .with_width(CoreDimension::px(200.0))
                    .with_height(CoreDimension::px(200.0)),
            )
            .children(vec![
                fixed_text("spacer", 180.0, 200.0),
                Node::new("clip", Role::Stack, "")
                    .style(
                        NodeStyle::new()
                            .with_width(CoreDimension::px(180.0))
                            .with_height(CoreDimension::px(40.0))
                            .overflow(CoreOverflow::Hidden),
                    )
                    .child(fixed_text("inner", 100.0, 20.0)),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(scroll));
        let mut offsets = HashMap::new();
        offsets.insert("scroll".to_string(), Point::new(0.0, 180.0));
        let mut engine = LayoutEngine::new();
        let result =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 400.0), &offsets);
        let scroll_rect = result.boxes["scroll"].rect;
        approx_rect(scroll_rect, 0.0, 0.0, 200.0, 200.0);
        // Model rect is y=212 (200 + 12px gap), painted rect is y=32 (offset 180).
        approx_rect(result.boxes["clip"].rect, 0.0, 212.0, 180.0, 40.0);
        // A node's stored clip is its ancestor clip; its own overflow clip is
        // inherited by descendants in painted coordinates.
        assert_eq!(result.boxes["clip"].clip, Some(scroll_rect));
        let clip = result.boxes["inner"].clip.expect("overflow hidden clip");
        assert!(!clip.is_empty(), "clip under scroll must stay non-empty");
        approx(clip.y, 32.0);
        approx(clip.height, 40.0);
    }

    #[test]
    fn code_viewer_and_rich_text_emit_internal_scroll_metrics() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let source: String = (1..=100)
            .map(|index| format!("let value_{index} = {index};"))
            .collect::<Vec<_>>()
            .join("\n");
        let rich_source: String = (1..=30)
            .map(|index| format!("Paragraph {index} has enough words to wrap across lines."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(
                    Node::new("code", Role::CodeViewer, "").value(source).style(
                        NodeStyle::new()
                            .with_width(CoreDimension::px(300.0))
                            .with_height(CoreDimension::px(100.0)),
                    ),
                )
                .child(
                    Node::new("rich", Role::RichText, "")
                        .value(rich_source)
                        .style(
                            NodeStyle::new()
                                .with_width(CoreDimension::px(300.0))
                                .with_height(CoreDimension::px(80.0)),
                        ),
                )
                .child(
                    Node::new("cal", Role::Calendar, "Calendar").style(
                        NodeStyle::new()
                            .with_width(CoreDimension::px(280.0))
                            .with_height(CoreDimension::px(220.0)),
                    ),
                ),
        );
        let mut offsets = HashMap::new();
        offsets.insert("code".to_string(), Point::new(0.0, 100_000.0));
        offsets.insert("rich".to_string(), Point::new(0.0, 50.0));
        let mut engine = LayoutEngine::new();
        let result =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(320.0, 500.0), &offsets);
        let code_metrics = result.virtual_metrics.get("code").expect("code metrics");
        assert_eq!(code_metrics.total_height, 16.0 + 100.0 * 19.0);
        approx(code_metrics.max_offset, 1816.0);
        assert_eq!(code_metrics.offset_y, code_metrics.max_offset);
        assert_eq!(
            result.boxes["code"].scroll_offset,
            Point::new(0.0, code_metrics.max_offset)
        );
        let rich_metrics = result.virtual_metrics.get("rich").expect("rich metrics");
        assert!(rich_metrics.total_height > 80.0);
        assert!(rich_metrics.max_offset > 0.0);
        assert!(rich_metrics.offset_y > 0.0);
        assert_eq!(
            result.boxes["rich"].scroll_offset,
            Point::new(0.0, rich_metrics.offset_y)
        );
        assert!(!result.virtual_metrics.contains_key("cal"));
    }

    #[test]
    fn description_size_flags_select_component_sizes() {
        let theme = WgpuTheme::light();
        let small = Node::new("small", Role::Button, "Next").description("small");
        let style = theme.resolve_style(&small);
        assert_eq!(style.height, Some(ResolvedDimension::Px(32.0)));
        assert_eq!(
            style.text.as_ref().and_then(|text| text.font_size),
            Some(trel_theme::CompiledFontSize::Px(13.0))
        );
        let icon = Node::new("icon", Role::IconButton, "Search")
            .description("sm")
            .value("search");
        let style = theme.resolve_style(&icon);
        assert_eq!(style.width, Some(ResolvedDimension::Px(32.0)));
        assert_eq!(style.height, Some(ResolvedDimension::Px(32.0)));
        let avatar = Node::new("avatar", Role::Avatar, "Ada Lovelace").description("lg");
        let style = theme.resolve_style(&avatar);
        assert_eq!(style.width, Some(ResolvedDimension::Px(44.0)));

        let spinner = Node::new("spinner", Role::Spinner, "Loading");
        let style = theme.resolve_style(&spinner);
        assert_eq!(style.width, Some(ResolvedDimension::Px(18.0)));
        let small_spinner = Node::new("spinner", Role::Spinner, "Loading").description("sm");
        let style = theme.resolve_style(&small_spinner);
        assert_eq!(style.width, Some(ResolvedDimension::Px(14.0)));
        let large_spinner = Node::new("spinner", Role::Spinner, "Loading").description("lg");
        let style = theme.resolve_style(&large_spinner);
        assert_eq!(style.width, Some(ResolvedDimension::Px(26.0)));

        let line = Node::new("s", Role::Skeleton, "");
        let style = theme.resolve_style(&line);
        assert_eq!(style.height, Some(ResolvedDimension::Px(10.0)));
        assert_eq!(style.radius.and_then(|radius| radius.top_left), Some(6.0));
        let circle = Node::new("s", Role::Skeleton, "").description("circle");
        let style = theme.resolve_style(&circle);
        assert_eq!(style.width, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(style.height, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(style.radius.and_then(|radius| radius.top_left), Some(999.0));
        let title = Node::new("s", Role::Skeleton, "").description("title");
        assert_eq!(
            theme.resolve_style(&title).height,
            Some(ResolvedDimension::Px(18.0))
        );
        let pill = Node::new("s", Role::Skeleton, "").description("pill");
        assert_eq!(
            theme.resolve_style(&pill).height,
            Some(ResolvedDimension::Px(26.0))
        );
        let block = Node::new("s", Role::Skeleton, "")
            .description("block")
            .value("46%");
        let style = theme.resolve_style(&block);
        assert_eq!(style.height, Some(ResolvedDimension::Px(64.0)));
        assert_eq!(style.width, Some(ResolvedDimension::Percent(46.0)));
    }

    #[test]
    fn toolbar_min_height_grows_around_field_wrapped_controls() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("toolbar", Role::Toolbar, "Toolbar")
                    .style(NodeStyle::new().padding(trel_core::Edges::all(CoreDimension::px(10.0))))
                    .child(
                        Node::new("search", Role::Search, "Search")
                            .description("Filter")
                            .style(NodeStyle::new().with_width(CoreDimension::px(220.0))),
                    ),
            ),
        );
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 200.0));
        let toolbar = layout.boxes["toolbar"].rect;
        let search = layout.boxes["search"].rect;
        assert!(search.bottom() <= toolbar.bottom() + 0.01);
        assert!(toolbar.height > 70.0, "toolbar should grow: {toolbar:?}");
    }

    #[test]
    fn overlay_child_does_not_collapse_button_label_width() {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App").child(
                Node::new("trigger", Role::Button, "Hover or focus me").child(
                    Node::new("tip", Role::Tooltip, "More info").style(
                        NodeStyle::new()
                            .with_width(CoreDimension::px(180.0))
                            .with_height(CoreDimension::px(52.0)),
                    ),
                ),
            ),
        );
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(400.0, 200.0));
        let trigger = layout.boxes["trigger"].rect;
        assert!(trigger.width > 110.0, "trigger: {trigger:?}");
        assert!((trigger.height - 36.0).abs() < 0.01, "trigger: {trigger:?}");
    }
}
