//! Pointer drag-and-drop state machine and structured drop payloads.
//!
//! The renderer never mutates the semantic tree during a drag. It tracks local
//! pointer state (start threshold, current hover target), highlights the
//! source/destination, and reports a structured [`DragDropEvent`] to the host
//! when a drag completes over a valid target. Hosts apply reordering or
//! cross-column moves and call `set_tree`.

use gpui::Point;
use trel_core::{Action, DragPayload, DragPhase, HostEvent, Node, Role};

use crate::overlay::Rect;

/// Default pointer travel (logical px) before a press becomes a drag.
pub const DEFAULT_DRAG_THRESHOLD: f32 = 6.0;

/// Roles that can act as drop targets in the native drag state machine.
pub fn is_drop_target_role(role: Role) -> bool {
    matches!(
        role,
        Role::Card
            | Role::ListItem
            | Role::Row
            | Role::Grid
            | Role::List
            | Role::ColumnHeader
            | Role::Cell
            | Role::Upload
    )
}

/// Whether a node is an eligible drag source: enabled and declaring `drag`.
pub fn is_drag_source(node: &Node) -> bool {
    node.state.enabled && node.actions.contains(&Action::Drag)
}

/// Phase of the local drag state machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DragStatus {
    #[default]
    Idle,
    /// Mouse button is down on a source, below the start threshold.
    Pending,
    /// Threshold crossed; pointer movement updates the drop target.
    Dragging,
}

/// Structured drop event delivered to `RenderOptions::on_drag_drop`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragDropEvent {
    pub source_id: String,
    pub source_role: Role,
    pub source_parent_id: Option<String>,
    pub source_index: Option<usize>,
    pub target_id: String,
    pub target_role: Role,
    pub target_parent_id: Option<String>,
    pub target_index: Option<usize>,
    /// Single-string drag payload (source `value`, falling back to `label`).
    /// This is the transport value compatible with `Action::Drag`.
    pub payload: String,
    /// Optional multi-selection drag ids (includes source and selected drag
    /// source siblings when the source is selected). Empty for single drags.
    pub selected_ids: Vec<String>,
}

impl DragDropEvent {
    /// Builds a structured payload by locating source and target in `root`.
    pub fn from_tree(root: &Node, source_id: &str, target_id: &str) -> Option<Self> {
        let source = root.find(source_id)?;
        let target = root.find(target_id)?;
        let (source_parent_id, source_index) = parent_and_index(root, source_id)?;
        let (target_parent_id, target_index) = parent_and_index(root, target_id)?;
        let payload = source
            .value
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| source.label.clone());
        let selected_ids = selected_drag_ids(root, source_id);
        Some(Self {
            source_id: source.id.clone(),
            source_role: source.role,
            source_parent_id,
            source_index: Some(source_index),
            target_id: target.id.clone(),
            target_role: target.role,
            target_parent_id,
            target_index: Some(target_index),
            payload,
            selected_ids,
        })
    }

    /// Whether both nodes share the same parent (an in-list reorder).
    pub fn same_parent(&self) -> bool {
        self.source_parent_id.is_some() && self.source_parent_id == self.target_parent_id
    }

    /// Converts this renderer event to the core structured drag payload
    /// (`trel_core::DragPayload`). Columns and coordinates are left unset
    /// because the pointer state machine only tracks node relationships; use
    /// [`Self::to_payload_with_coordinates`] when the host has pointer data.
    pub fn to_payload(&self) -> DragPayload {
        let mut payload = DragPayload::new(self.source_id.clone(), self.payload.clone())
            .with_target(self.target_id.clone());
        if let Some(parent) = &self.source_parent_id {
            payload = payload.with_source_parent(parent.clone());
        }
        if let Some(index) = self.source_index {
            payload = payload.with_source_index(index);
        }
        if let Some(parent) = &self.target_parent_id {
            payload = payload.with_target_parent(parent.clone());
        }
        if let Some(index) = self.target_index {
            payload = payload.with_target_index(index);
        }
        if !self.selected_ids.is_empty() {
            payload = payload.with_selected_ids(self.selected_ids.clone());
        }
        payload
    }

    /// Converts to a core payload including logical pointer coordinates.
    pub fn to_payload_with_coordinates(&self, x: f64, y: f64) -> DragPayload {
        let payload = self.to_payload();
        if x.is_finite() && y.is_finite() {
            payload.with_coordinates(x, y)
        } else {
            payload
        }
    }

    /// Converts this event to a core `HostEvent::Drag` ready for
    /// `Session::act_drag`/`Session::host_event` or a host event callback.
    pub fn to_host_event(&self, phase: DragPhase) -> HostEvent {
        HostEvent::Drag {
            phase,
            payload: self.to_payload(),
        }
    }

    /// Structured drag event plus its single-string `Action::Drag` transport
    /// encoding (`DragPayload::as_action_arg`).
    pub fn action_arg(&self) -> String {
        self.to_payload().as_action_arg()
    }
}

/// Collects enabled drag-source siblings selected together with `source_id`.
///
/// Returns empty for unselected singles or when only one item is selected, so
/// single-item drag payloads keep their existing shape.
pub fn selected_drag_ids(root: &Node, source_id: &str) -> Vec<String> {
    let Some(source) = root.find(source_id) else {
        return Vec::new();
    };
    if !source.state.selected || !is_drag_source(source) {
        return Vec::new();
    }
    let Some((Some(parent_id), _)) = parent_and_index(root, source_id) else {
        return Vec::new();
    };
    let Some(parent) = root.find(&parent_id) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = parent
        .children
        .iter()
        .filter(|child| child.state.selected && is_drag_source(child))
        .map(|child| child.id.clone())
        .collect();
    if ids.len() <= 1 {
        return Vec::new();
    }
    if !ids.iter().any(|id| id == source_id) {
        ids.insert(0, source_id.to_string());
    }
    ids
}

/// Finds a node's parent id and its index among the parent's children.
pub fn parent_and_index(root: &Node, target_id: &str) -> Option<(Option<String>, usize)> {
    fn walk(node: &Node, target: &str) -> Option<(Option<String>, usize)> {
        for (index, child) in node.children.iter().enumerate() {
            if child.id == target {
                return Some((Some(node.id.clone()), index));
            }
            if let Some(found) = walk(child, target) {
                return Some(found);
            }
        }
        None
    }
    if root.id == target_id {
        return Some((None, 0));
    }
    walk(root, target_id)
}

/// Local drag state stored in the view.
#[derive(Clone, Debug, PartialEq)]
pub struct DragState {
    status: DragStatus,
    source_id: Option<String>,
    start: Option<Point<gpui::Pixels>>,
    current: Option<Point<gpui::Pixels>>,
    target_id: Option<String>,
}

impl Default for DragState {
    fn default() -> Self {
        Self {
            status: DragStatus::Idle,
            source_id: None,
            start: None,
            current: None,
            target_id: None,
        }
    }
}

impl DragState {
    pub fn status(&self) -> DragStatus {
        self.status
    }

    pub fn is_active(&self) -> bool {
        self.status != DragStatus::Idle
    }

    pub fn is_dragging(&self) -> bool {
        self.status == DragStatus::Dragging
    }

    pub fn source_id(&self) -> Option<&str> {
        self.source_id.as_deref()
    }

    pub fn target_id(&self) -> Option<&str> {
        self.target_id.as_deref()
    }

    /// Begins a pending drag on a source node.
    pub fn begin(&mut self, source_id: impl Into<String>, start: Point<gpui::Pixels>) {
        self.status = DragStatus::Pending;
        self.source_id = Some(source_id.into());
        self.start = Some(start);
        self.current = Some(start);
        self.target_id = None;
    }

    /// Updates the pointer; returns `true` when the drag phase or target
    /// changed (callers notify/redraw). Pending becomes Dragging once the
    /// pointer moves at least `threshold` logical pixels from the press point.
    pub fn pointer_moved(&mut self, position: Point<gpui::Pixels>, threshold: f32) -> bool {
        if self.status == DragStatus::Idle {
            return false;
        }
        let previous_status = self.status;
        let previous_target = self.target_id.clone();
        self.current = Some(position);
        if self.status == DragStatus::Pending {
            if let Some(start) = self.start {
                let dx = (position.x - start.x).as_f32();
                let dy = (position.y - start.y).as_f32();
                let threshold = if threshold.is_finite() && threshold > 0.0 {
                    threshold
                } else {
                    DEFAULT_DRAG_THRESHOLD
                };
                if (dx * dx + dy * dy).sqrt() >= threshold {
                    self.status = DragStatus::Dragging;
                }
            }
        }
        self.status != previous_status || self.target_id != previous_target
    }

    /// Sets the hovered drop target; returns `true` when it changed.
    pub fn set_target(&mut self, target_id: Option<String>) -> bool {
        if self.status != DragStatus::Dragging {
            return false;
        }
        if self.target_id == target_id {
            return false;
        }
        self.target_id = target_id;
        true
    }

    /// Completes the drag, returning `(source_id, target_id)` when a drag was
    /// active over a different target. Always resets to `Idle`.
    pub fn finish(&mut self) -> Option<(String, String)> {
        let source = self.source_id.take();
        let target = self.target_id.take();
        let status = self.status;
        self.status = DragStatus::Idle;
        self.start = None;
        self.current = None;
        if status != DragStatus::Dragging {
            return None;
        }
        let source = source?;
        let target = target?;
        if source == target {
            return None;
        }
        Some((source, target))
    }

    /// Cancels pending/dragging state.
    pub fn cancel(&mut self) {
        *self = Self::default();
    }

    pub fn current_position(&self) -> Option<Point<gpui::Pixels>> {
        self.current
    }
}

/// Hit-tests drop candidates, preferring the smallest containing rectangle
/// (innermost target) and ignoring the drag source itself.
pub fn hit_test_drop_target(
    pointer: Point<gpui::Pixels>,
    candidates: &[(String, Rect)],
    source_id: Option<&str>,
) -> Option<String> {
    let x = pointer.x.as_f32();
    let y = pointer.y.as_f32();
    let mut best: Option<(f32, &str)> = None;
    for (id, rect) in candidates {
        if source_id == Some(id.as_str()) {
            continue;
        }
        let inside =
            x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height;
        if !inside {
            continue;
        }
        let area = rect.width.max(0.0) * rect.height.max(0.0);
        match best {
            Some((best_area, _)) if best_area <= area => {}
            _ => best = Some((area, id.as_str())),
        }
    }
    best.map(|(_, id)| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    fn pt(x: f32, y: f32) -> Point<gpui::Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn threshold_gates_drag_transitions() {
        let mut drag = DragState::default();
        assert_eq!(drag.status(), DragStatus::Idle);
        drag.begin("card-a", pt(10.0, 10.0));
        assert_eq!(drag.status(), DragStatus::Pending);
        assert!(!drag.is_dragging());
        // Small move below threshold stays pending.
        assert!(!drag.pointer_moved(pt(12.0, 11.0), 6.0));
        assert_eq!(drag.status(), DragStatus::Pending);
        // Crossing the threshold transitions once.
        assert!(drag.pointer_moved(pt(16.5, 10.0), 6.0));
        assert_eq!(drag.status(), DragStatus::Dragging);
        assert!(drag.is_dragging());
        assert!(!drag.pointer_moved(pt(17.0, 10.0), 6.0));
    }

    #[test]
    fn target_updates_finish_and_cancel_are_clean() {
        let mut drag = DragState::default();
        drag.begin("a", pt(0.0, 0.0));
        // Targets are ignored before the threshold is crossed.
        assert!(!drag.set_target(Some("b".into())));
        drag.pointer_moved(pt(20.0, 0.0), 6.0);
        assert!(drag.set_target(Some("column-b".into())));
        assert!(!drag.set_target(Some("column-b".into())));
        assert_eq!(drag.target_id(), Some("column-b"));
        assert_eq!(
            drag.finish(),
            Some(("a".to_string(), "column-b".to_string()))
        );
        assert_eq!(drag.status(), DragStatus::Idle);
        assert_eq!(drag.target_id(), None);
        assert_eq!(drag.finish(), None);

        // Dropping on self or finishing without crossing threshold yields nothing.
        drag.begin("a", pt(0.0, 0.0));
        drag.pointer_moved(pt(20.0, 0.0), 6.0);
        drag.set_target(Some("a".into()));
        assert_eq!(drag.finish(), None);
        drag.begin("a", pt(0.0, 0.0));
        drag.pointer_moved(pt(1.0, 0.0), 6.0);
        drag.set_target(Some("b".into()));
        assert_eq!(drag.finish(), None);

        drag.begin("a", pt(0.0, 0.0));
        drag.pointer_moved(pt(20.0, 0.0), 6.0);
        drag.set_target(Some("b".into()));
        drag.cancel();
        assert_eq!(drag.status(), DragStatus::Idle);
        assert_eq!(drag.source_id(), None);
    }

    #[test]
    fn hit_test_prefers_smallest_containing_target_and_skips_source() {
        let candidates = vec![
            ("grid".to_string(), Rect::new(0.0, 0.0, 400.0, 400.0)),
            ("card-a".to_string(), Rect::new(10.0, 10.0, 100.0, 80.0)),
            ("card-b".to_string(), Rect::new(10.0, 110.0, 100.0, 80.0)),
        ];
        assert_eq!(
            hit_test_drop_target(pt(50.0, 50.0), &candidates, None).as_deref(),
            Some("card-a")
        );
        assert_eq!(
            hit_test_drop_target(pt(50.0, 50.0), &candidates, Some("card-a")).as_deref(),
            Some("grid")
        );
        assert_eq!(
            hit_test_drop_target(pt(50.0, 150.0), &candidates, Some("card-a")).as_deref(),
            Some("card-b")
        );
        assert_eq!(
            hit_test_drop_target(pt(900.0, 900.0), &candidates, None),
            None
        );
    }

    #[test]
    fn event_payload_locates_parents_and_indices() {
        let card = |id: &str, value: &str| {
            Node::new(id, Role::Card, format!("Card {id}"))
                .value(value)
                .action(Action::Drag)
        };
        let root = Node::new("window", Role::Window, "Board").child(
            Node::new("board", Role::Grid, "Board")
                .child(card("a", "payload-a"))
                .child(card("b", "payload-b")),
        );
        let event = DragDropEvent::from_tree(&root, "a", "b").expect("event");
        assert_eq!(event.source_id, "a");
        assert_eq!(event.target_id, "b");
        assert_eq!(event.source_parent_id.as_deref(), Some("board"));
        assert_eq!(event.target_parent_id.as_deref(), Some("board"));
        assert_eq!(event.source_index, Some(0));
        assert_eq!(event.target_index, Some(1));
        assert_eq!(event.payload, "payload-a");
        assert!(event.same_parent());
        assert!(is_drag_source(root.find("a").unwrap()));
        assert!(!is_drag_source(&Node::new("x", Role::Card, "X")));
        assert!(is_drop_target_role(Role::ListItem));
        assert!(!is_drop_target_role(Role::Button));
        assert_eq!(
            parent_and_index(&root, "a"),
            Some((Some("board".into()), 0))
        );
        assert_eq!(parent_and_index(&root, "window"), Some((None, 0)));
        assert_eq!(parent_and_index(&root, "missing"), None);
    }

    #[test]
    fn drop_event_converts_to_core_payload_and_host_event() {
        let root = Node::new("window", Role::Window, "Board").child(
            Node::new("board", Role::Grid, "Board")
                .child(
                    Node::new("a", Role::Card, "Card A")
                        .value("payload-a")
                        .selected(true)
                        .action(Action::Drag),
                )
                .child(
                    Node::new("b", Role::Card, "Card B")
                        .selected(true)
                        .action(Action::Drag),
                )
                .child(
                    Node::new("c", Role::Card, "Card C")
                        .value("payload-c")
                        .action(Action::Drag),
                ),
        );
        let event = DragDropEvent::from_tree(&root, "a", "c").expect("event");
        assert_eq!(event.selected_ids, vec!["a", "b"]);
        let payload = event.to_payload();
        assert_eq!(payload.source_id, "a");
        assert_eq!(payload.source_parent_id.as_deref(), Some("board"));
        assert_eq!(payload.source_index, Some(0));
        assert_eq!(payload.target_id.as_deref(), Some("c"));
        assert_eq!(payload.target_index, Some(2));
        assert_eq!(payload.payload, "payload-a");
        assert_eq!(payload.selected_ids, vec!["a", "b"]);
        assert!(payload.is_multi_select());
        assert!(payload.validate().is_ok());
        assert_eq!(
            DragPayload::from_action_arg(&event.action_arg()),
            Some(payload.clone())
        );
        let host = event.to_host_event(DragPhase::Drop);
        match &host {
            HostEvent::Drag {
                phase,
                payload: inner,
            } => {
                assert_eq!(*phase, DragPhase::Drop);
                assert_eq!(inner, &payload);
            }
            other => panic!("expected drag host event, got {other:?}"),
        }
        let with_xy = event.to_payload_with_coordinates(12.0, 34.0);
        assert_eq!((with_xy.x, with_xy.y), (Some(12.0), Some(34.0)));

        // Unselected source drags only itself (legacy payload unchanged).
        let single = DragDropEvent::from_tree(&root, "c", "a").expect("single");
        assert!(single.selected_ids.is_empty());
        let single_payload = single.to_payload();
        assert!(single_payload.selected_ids.is_empty());
        assert!(!single_payload.is_multi_select());
        assert!(single_payload.validate().is_ok());
    }
}
