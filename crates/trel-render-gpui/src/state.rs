//! Mutable interaction state owned by [`crate::TrelView`].
//!
//! The semantic tree stays the single source of truth; this state only tracks
//! transient UI concerns (focus handles, local edit drafts, overlay dismissal
//! and bounds probes) until the host applies a new tree.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{Bounds, FocusHandle, Pixels};

use crate::interaction::EditBuffer;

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
    pub previous_focus: Option<String>,
    pub known_modal: Option<String>,
    pub hovered: Option<String>,
    pub drag_select: Option<String>,
    pub palette_selection: HashMap<String, usize>,
    pub anchor_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    pub input_layouts: Rc<RefCell<HashMap<String, InputLayoutCache>>>,
}

impl ViewState {
    pub fn new() -> Self {
        Self {
            focus_handles: HashMap::new(),
            focused: None,
            edits: HashMap::new(),
            dismissed: HashSet::new(),
            previous_focus: None,
            known_modal: None,
            hovered: None,
            drag_select: None,
            palette_selection: HashMap::new(),
            anchor_bounds: Rc::new(RefCell::new(HashMap::new())),
            input_layouts: Rc::new(RefCell::new(HashMap::new())),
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
