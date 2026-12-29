//! Mutable interaction state owned by [`crate::TrelView`].
//!
//! The semantic tree stays the single source of truth; this state only tracks
//! transient UI concerns (focus handles, local edit drafts, overlay dismissal
//! and bounds probes) until the host applies a new tree.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{Bounds, FocusHandle, Pixels, Point};

use crate::drag::DragState;
use crate::interaction::EditBuffer;
use crate::virtual_scroll::VirtualListState;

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
    /// Local preview values for sliders/pagination/date pickers until host sync.
    pub value_previews: HashMap<String, String>,
    /// Slider node currently receiving pointer drag updates.
    pub slider_drag: Option<String>,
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
        }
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
