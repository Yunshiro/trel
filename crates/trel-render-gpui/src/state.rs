//! Mutable interaction state owned by [`crate::TrelView`].
//!
//! The semantic tree stays the single source of truth; this state only tracks
//! transient UI concerns (focus handles, local edit drafts, overlay dismissal
//! and bounds probes) until the host applies a new tree.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Bounds, FocusHandle, Pixels, Point};
use trel_core::Node;

use crate::drag::DragState;
use crate::interaction::EditBuffer;
use crate::rich::StreamingMarkdownCache;
use crate::virtual_scroll::VirtualListState;

/// Local preview of a boolean control state with the semantic-tree baseline it
/// was derived from. If the host updates the tree, the preview is discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TogglePreview {
    pub value: bool,
    pub base: bool,
}

/// Local preview of an expandable/collapsible region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ExpandPreview {
    pub value: bool,
    pub base: Option<bool>,
}

/// Cached geometry of the focused input's last paint, used for IME candidate
/// positioning and mouse hit testing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InputLayoutCache {
    pub bounds: Bounds<Pixels>,
    pub line_height: f32,
    /// Caret offset relative to `bounds.origin`, in logical pixels.
    pub caret_x: f32,
    pub caret_y: f32,
}

/// Transient view state. Not part of the public semantic model.
pub(crate) struct ViewState {
    pub focus_handles: HashMap<String, FocusHandle>,
    pub focused: Option<String>,
    pub edits: HashMap<String, EditBuffer>,
    pub dismissed: HashSet<String>,
    /// Overlays opened locally (for example ContextMenu from a right click)
    /// even when the host tree marks them `expanded=false`.
    pub forced_open: HashSet<String>,
    /// Right-click screen position used to anchor a locally opened ContextMenu.
    pub context_anchors: HashMap<String, Point<Pixels>>,
    pub previous_focus: Option<String>,
    pub known_modal: Option<String>,
    pub hovered: Option<String>,
    pub drag_select: Option<String>,
    pub palette_selection: HashMap<String, usize>,
    pub anchor_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    pub input_layouts: Rc<RefCell<HashMap<String, InputLayoutCache>>>,
    pub virtual_lists: Rc<RefCell<HashMap<String, VirtualListState>>>,
    pub drag: DragState,
    /// HoverCard ids whose hover delay has elapsed.
    pub hover_cards: HashSet<String>,
    /// Anchor id currently hovered (for cancelling stale hover timers).
    pub hover_anchor: Option<String>,
    /// Toast ids for which an auto-dismiss timer has been scheduled.
    pub toast_scheduled: HashSet<String>,
    /// Local preview values for sliders/pagination/date pickers/comboboxes
    /// until host sync.
    pub value_previews: HashMap<String, String>,
    /// Slider node currently receiving pointer drag updates.
    pub slider_drag: Option<String>,
    /// Local checkbox/radio/switch preview state.
    pub toggle_previews: HashMap<String, TogglePreview>,
    /// Local expansion preview state (ExpansionTile/TreeView rows).
    pub expanded_previews: HashMap<String, ExpandPreview>,
    /// HoverCard currently hovered (keeps it visible across leave grace).
    pub hover_card_entered: Option<String>,
    /// Generation counter used to cancel stale HoverCard hide timers.
    pub hover_serial: u64,
    /// Toasts currently hovered by the pointer (auto-dismiss paused).
    pub hovered_toasts: HashSet<String>,
    /// Remaining auto-dismiss durations for active timed toasts.
    pub toast_remaining: HashMap<String, Duration>,
    /// Locally opened cascading submenu item id.
    pub submenu_open: Option<String>,
    /// Local chat fold open/closed overrides keyed by `node::chat::index`.
    pub chat_folds: HashMap<String, bool>,
    /// Files accepted locally for Upload nodes (external drops / picker).
    pub upload_files: HashMap<String, Vec<PathBuf>>,
    /// Virtualized list ids with an active kinetic-scroll timer task.
    pub kinetic_lists: HashSet<String>,
    /// Incremental Markdown caches keyed by `RichText` node id.
    pub rich_markdown: Rc<RefCell<HashMap<String, StreamingMarkdownCache>>>,
    /// Typeahead buffer for the active menu/submenu group.
    pub menu_typeahead: String,
    /// Active menu group that owns `menu_typeahead`.
    pub menu_typeahead_group: Option<String>,
}

impl ViewState {
    pub fn new() -> Self {
        Self {
            focus_handles: HashMap::new(),
            focused: None,
            edits: HashMap::new(),
            dismissed: HashSet::new(),
            forced_open: HashSet::new(),
            context_anchors: HashMap::new(),
            previous_focus: None,
            known_modal: None,
            hovered: None,
            drag_select: None,
            palette_selection: HashMap::new(),
            anchor_bounds: Rc::new(RefCell::new(HashMap::new())),
            input_layouts: Rc::new(RefCell::new(HashMap::new())),
            virtual_lists: Rc::new(RefCell::new(HashMap::new())),
            drag: DragState::default(),
            hover_cards: HashSet::new(),
            hover_anchor: None,
            toast_scheduled: HashSet::new(),
            value_previews: HashMap::new(),
            slider_drag: None,
            toggle_previews: HashMap::new(),
            expanded_previews: HashMap::new(),
            hover_card_entered: None,
            hover_serial: 0,
            hovered_toasts: HashSet::new(),
            toast_remaining: HashMap::new(),
            submenu_open: None,
            chat_folds: HashMap::new(),
            upload_files: HashMap::new(),
            kinetic_lists: HashSet::new(),
            rich_markdown: Rc::new(RefCell::new(HashMap::new())),
            menu_typeahead: String::new(),
            menu_typeahead_group: None,
        }
    }

    /// Effective checked state for checkbox/radio/switch controls, honoring a
    /// local preview only while the semantic tree baseline has not changed.
    pub fn effective_checked(&self, node: &Node) -> bool {
        let base = node.state.checked.unwrap_or(false);
        self.toggle_previews
            .get(&node.id)
            .filter(|preview| preview.base == base)
            .map(|preview| preview.value)
            .unwrap_or(base)
    }

    /// Effective expanded state for expansion tiles/tree rows.
    pub fn effective_expanded(&self, node: &Node, default: bool) -> bool {
        self.expanded_previews
            .get(&node.id)
            .filter(|preview| preview.base == node.state.expanded)
            .map(|preview| preview.value)
            .unwrap_or_else(|| node.state.expanded.unwrap_or(default))
    }

    /// Drops local previews whose nodes disappeared or whose tree baseline
    /// changed (host wins after applying an update).
    pub fn prune_previews(&mut self, nodes: &HashMap<String, Node>) {
        self.toggle_previews.retain(|id, preview| {
            nodes.get(id).is_some_and(|node| {
                node.state.checked.unwrap_or(false) == preview.base
                    && matches!(
                        node.role,
                        trel_core::Role::Checkbox
                            | trel_core::Role::Radio
                            | trel_core::Role::Switch
                    )
            })
        });
        self.expanded_previews.retain(|id, preview| {
            nodes
                .get(id)
                .is_some_and(|node| node.state.expanded == preview.base)
        });
    }

    /// Returns an existing focus handle or creates one through the view
    /// context.
    pub fn focus_handle(&mut self, id: &str, cx: &mut gpui::App) -> FocusHandle {
        if let Some(handle) = self.focus_handles.get(id) {
            return handle.clone();
        }
        let handle = cx.focus_handle();
        self.focus_handles.insert(id.to_string(), handle.clone());
        handle
    }

    /// Syncs our focused id from the window's actual focus so GPUI-internal
    /// focus transfers (for example click-to-focus on tracked elements) stay
    /// reflected in our focus ring and editing target.
    pub fn sync_focus_from_window(&mut self, window: &gpui::Window) {
        let mut found = None;
        for (id, handle) in &self.focus_handles {
            if handle.is_focused(window) {
                found = Some(id.clone());
                break;
            }
        }
        if found == self.focused {
            return;
        }
        if let Some(new_id) = &found {
            // Finishing composition when focus moves prevents a stale preedit
            // from being committed into another field.
            if let Some(old_id) = &self.focused {
                if old_id != new_id {
                    if let Some(edit) = self.edits.get_mut(old_id) {
                        edit.unmark();
                    }
                }
            }
        }
        self.focused = found;
    }
}
