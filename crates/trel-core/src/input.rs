//! Structured host input model shared by runtimes, protocols and renderers.
//!
//! The closed [`crate::Action`] enum keeps its historical single-string argument
//! transport (`Copy` and string-serialized). Richer host input that does not fit a
//! single string travels as [`HostEvent`](crate::HostEvent) payloads defined here:
//! structured drag/drop phases, window lifecycle events and IME composition updates.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Structured validation failure for a host input value.
///
/// The field name mirrors [`trel_core::UserError::field`](crate::UserError) so
/// runtime and protocol layers can report the same structured error shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostInputError {
    pub field: &'static str,
    pub message: String,
}

impl HostInputError {
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

impl fmt::Display for HostInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HostInputError {}

/// Phase of a structured drag-and-drop interaction.
///
/// `Start` and `Over` are transient pointer feedback; `Drop` carries the
/// committed target; `Cancel` ends a drag without applying a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DragPhase {
    Start,
    Over,
    Drop,
    Cancel,
}

impl DragPhase {
    pub const ALL: [DragPhase; 4] = [
        DragPhase::Start,
        DragPhase::Over,
        DragPhase::Drop,
        DragPhase::Cancel,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DragPhase::Start => "start",
            DragPhase::Over => "over",
            DragPhase::Drop => "drop",
            DragPhase::Cancel => "cancel",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|phase| phase.as_str() == s)
    }
}

impl fmt::Display for DragPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Structured drag-and-drop payload delivered by hosts and renderers.
///
/// This is the multi-field sibling of `Action::Drag`'s historical single-string
/// argument. It records source and target node ids, optional parent ids and
/// sibling indices, optional source/target column identifiers (for boards and
/// tables) and optional pointer coordinates, plus the compatible string payload.
/// Coordinates are logical pixels; indices are zero-based sibling positions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DragPayload {
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Single-string payload compatible with `Action::Drag` transports.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub payload: String,
    /// Optional multi-selection drag ids (all selected sources moved together).
    /// Kept empty for single-item drags so legacy JSON shapes are unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected_ids: Vec<String>,
}

impl DragPayload {
    /// Creates a payload with a required drag source and compatible string payload.
    pub fn new(source_id: impl Into<String>, payload: impl Into<String>) -> Self {
        Self {
            source_id: source_id.into(),
            payload: payload.into(),
            ..Self::default()
        }
    }

    pub fn with_source_parent(mut self, parent_id: impl Into<String>) -> Self {
        self.source_parent_id = Some(parent_id.into());
        self
    }

    pub fn with_source_index(mut self, index: usize) -> Self {
        self.source_index = Some(index);
        self
    }

    pub fn with_source_column(mut self, column: impl Into<String>) -> Self {
        self.source_column = Some(column.into());
        self
    }

    pub fn with_target(mut self, target_id: impl Into<String>) -> Self {
        self.target_id = Some(target_id.into());
        self
    }

    pub fn with_target_parent(mut self, parent_id: impl Into<String>) -> Self {
        self.target_parent_id = Some(parent_id.into());
        self
    }

    pub fn with_target_index(mut self, index: usize) -> Self {
        self.target_index = Some(index);
        self
    }

    pub fn with_target_column(mut self, column: impl Into<String>) -> Self {
        self.target_column = Some(column.into());
        self
    }

    /// Convenience alias for [`Self::with_target_column`] (the drop column).
    pub fn with_column(self, column: impl Into<String>) -> Self {
        self.with_target_column(column)
    }

    pub fn with_coordinates(mut self, x: f64, y: f64) -> Self {
        self.x = Some(x);
        self.y = Some(y);
        self
    }

    /// Attaches optional multi-selection ids (deduplicated, source included).
    pub fn with_selected_ids<I, S>(mut self, ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut selected: Vec<String> = Vec::new();
        for id in ids {
            let id = id.into();
            if !id.is_empty() && !selected.contains(&id) {
                selected.push(id);
            }
        }
        self.selected_ids = selected;
        self
    }

    /// Whether this payload represents a multi-item drag.
    pub fn is_multi_select(&self) -> bool {
        self.selected_ids.len() > 1
    }

    /// Whether source and target share the same known parent (an in-list reorder).
    pub fn same_parent(&self) -> bool {
        self.source_parent_id.is_some() && self.source_parent_id == self.target_parent_id
    }

    /// Encodes this payload as a single string for the legacy `Action::Drag` argument.
    pub fn as_action_arg(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Alias for [`Self::as_action_arg`].
    pub fn to_action_arg(&self) -> String {
        self.as_action_arg()
    }

    /// Decodes a structured payload previously encoded with [`Self::as_action_arg`].
    /// Plain non-JSON strings return `None`; callers keep treating those as legacy
    /// single-string drag payloads.
    pub fn from_action_arg(raw: &str) -> Option<Self> {
        let payload: Self = serde_json::from_str(raw).ok()?;
        payload.validate().ok()?;
        Some(payload)
    }

    /// Validates ids and finite coordinates before dispatching a drag event.
    pub fn validate(&self) -> Result<(), HostInputError> {
        if self.source_id.is_empty() {
            return Err(HostInputError::new(
                "source_id",
                "drag source_id must not be empty",
            ));
        }
        for (field, value) in [
            ("source_parent_id", self.source_parent_id.as_deref()),
            ("source_column", self.source_column.as_deref()),
            ("target_id", self.target_id.as_deref()),
            ("target_parent_id", self.target_parent_id.as_deref()),
            ("target_column", self.target_column.as_deref()),
        ] {
            if value == Some("") {
                return Err(HostInputError::new(
                    field,
                    format!("drag {field} must not be empty when present"),
                ));
            }
        }
        if self.x.is_some_and(|x| !x.is_finite()) || self.y.is_some_and(|y| !y.is_finite()) {
            return Err(HostInputError::new(
                "coordinates",
                "drag coordinates must be finite numbers",
            ));
        }
        if self.selected_ids.iter().any(|id| id.is_empty()) {
            return Err(HostInputError::new(
                "selected_ids",
                "drag selected_ids entries must not be empty",
            ));
        }
        Ok(())
    }
}

/// Structured host window event.
///
/// `kind` is a host-defined token such as `focus`, `blur`, `resize`, `moved`,
/// `close-request`, `scale-factor-changed`, `theme-changed` or `minimized`.
/// Width/height/coordinates are logical pixels; `scale_factor` is the display
/// scale (for example `1.5`). Unknown kinds are accepted as long as they are
/// non-empty, bounded tokens, so hosts can add lifecycle events without changing
/// the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowEvent {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_factor: Option<f64>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub payload: serde_json::Value,
}

impl WindowEvent {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            window_id: None,
            width: None,
            height: None,
            x: None,
            y: None,
            scale_factor: None,
            payload: serde_json::Value::Null,
        }
    }

    pub fn focus() -> Self {
        Self::new("focus")
    }

    pub fn blur() -> Self {
        Self::new("blur")
    }

    pub fn resize(width: f64, height: f64) -> Self {
        Self {
            width: Some(width),
            height: Some(height),
            ..Self::new("resize")
        }
    }

    pub fn moved(x: f64, y: f64) -> Self {
        Self {
            x: Some(x),
            y: Some(y),
            ..Self::new("moved")
        }
    }

    pub fn close_requested() -> Self {
        Self::new("close-request")
    }

    pub fn scale_factor_changed(scale_factor: f64) -> Self {
        Self {
            scale_factor: Some(scale_factor),
            ..Self::new("scale-factor-changed")
        }
    }

    pub fn with_window_id(mut self, window_id: impl Into<String>) -> Self {
        self.window_id = Some(window_id.into());
        self
    }

    pub fn with_payload(mut self, payload: serde_json::Value) -> Self {
        self.payload = payload;
        self
    }

    /// Validates the event kind, optional window id and numeric geometry.
    pub fn validate(&self) -> Result<(), HostInputError> {
        if self.kind.trim().is_empty() {
            return Err(HostInputError::new(
                "kind",
                "window event kind must not be empty",
            ));
        }
        if self.kind.chars().count() > 128 || self.kind.chars().any(char::is_control) {
            return Err(HostInputError::new(
                "kind",
                "window event kind must be at most 128 characters without control characters",
            ));
        }
        if self.window_id.as_deref() == Some("") {
            return Err(HostInputError::new(
                "window_id",
                "window_id must not be empty when present",
            ));
        }
        for (field, value) in [("width", self.width), ("height", self.height)] {
            if let Some(value) = value {
                if !value.is_finite() || value < 0.0 {
                    return Err(HostInputError::new(
                        field,
                        format!("window {field} must be a finite non-negative number"),
                    ));
                }
            }
        }
        for (field, value) in [("x", self.x), ("y", self.y)] {
            if value.is_some_and(|value| !value.is_finite()) {
                return Err(HostInputError::new(
                    field,
                    format!("window {field} must be a finite number"),
                ));
            }
        }
        if self
            .scale_factor
            .is_some_and(|value| !value.is_finite() || value <= 0.0)
        {
            return Err(HostInputError::new(
                "scale_factor",
                "window scale_factor must be a finite positive number",
            ));
        }
        Ok(())
    }
}

/// Lifecycle phase of an IME text composition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompositionPhase {
    Start,
    Update,
    Commit,
    Cancel,
}

impl CompositionPhase {
    pub const ALL: [CompositionPhase; 4] = [
        CompositionPhase::Start,
        CompositionPhase::Update,
        CompositionPhase::Commit,
        CompositionPhase::Cancel,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CompositionPhase::Start => "start",
            CompositionPhase::Update => "update",
            CompositionPhase::Commit => "commit",
            CompositionPhase::Cancel => "cancel",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|phase| phase.as_str() == s)
    }
}

impl fmt::Display for CompositionPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Host IME composition update targeting a semantic text node.
///
/// `text` is the current preedit text for `Start`/`Update` and the committed text
/// for `Commit` (empty for `Cancel`). The optional `cursor` is an offset in
/// Unicode scalar values inside `text` (0..=character count).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextCompositionEvent {
    pub node: String,
    pub phase: CompositionPhase,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<usize>,
}

impl TextCompositionEvent {
    pub fn new(node: impl Into<String>, phase: CompositionPhase, text: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            phase,
            text: text.into(),
            cursor: None,
        }
    }

    pub fn start(node: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(node, CompositionPhase::Start, text)
    }

    pub fn update(node: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(node, CompositionPhase::Update, text)
    }

    pub fn commit(node: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(node, CompositionPhase::Commit, text)
    }

    pub fn cancel(node: impl Into<String>) -> Self {
        Self::new(node, CompositionPhase::Cancel, "")
    }

    pub fn with_cursor(mut self, cursor: usize) -> Self {
        self.cursor = Some(cursor);
        self
    }

    /// Validates the target node id and optional character cursor offset.
    pub fn validate(&self) -> Result<(), HostInputError> {
        if self.node.is_empty() {
            return Err(HostInputError::new(
                "node",
                "text composition node must not be empty",
            ));
        }
        if let Some(cursor) = self.cursor {
            if cursor > self.text.chars().count() {
                return Err(HostInputError::new(
                    "cursor",
                    "text composition cursor must not exceed the text length in characters",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_payload_round_trips_json_and_action_arg() {
        let payload = DragPayload::new("card-a", "Task A")
            .with_source_parent("todo")
            .with_source_index(2)
            .with_source_column("todo")
            .with_target("card-b")
            .with_target_parent("done")
            .with_target_index(0)
            .with_target_column("done")
            .with_coordinates(12.5, 40.0);
        let value = serde_json::to_value(&payload).unwrap();
        let back: DragPayload = serde_json::from_value(value).unwrap();
        assert_eq!(back, payload);
        assert!(!payload.same_parent());
        assert_eq!(
            DragPayload::from_action_arg(&payload.as_action_arg()),
            Some(payload.clone())
        );
        assert!(DragPayload::from_action_arg("plain legacy argument").is_none());
        assert!(DragPayload::from_action_arg(
            &serde_json::json!({ "source_id": "", "payload": "x" }).to_string()
        )
        .is_none());

        let reordered = DragPayload::new("a", "A")
            .with_source_parent("list")
            .with_target("b")
            .with_target_parent("list");
        assert!(reordered.same_parent());
        assert!(reordered.validate().is_ok());
        let multi = DragPayload::new("a", "A")
            .with_selected_ids(["a", "b", "a", ""])
            .with_target("c");
        assert_eq!(multi.selected_ids, vec!["a", "b"]);
        assert!(multi.is_multi_select());
        assert!(multi.validate().is_ok());
        assert!(!multi.same_parent());
        // Empty selection serializes identically to legacy payloads.
        let legacy = DragPayload::new("a", "A");
        assert!(serde_json::to_value(&legacy)
            .unwrap()
            .get("selected_ids")
            .is_none());
    }

    #[test]
    fn drag_payload_rejects_empty_ids_and_non_finite_coordinates() {
        let empty_source = DragPayload::new("", "x");
        assert_eq!(empty_source.validate().unwrap_err().field, "source_id");
        let empty_target = DragPayload::new("a", "x").with_target("");
        assert_eq!(empty_target.validate().unwrap_err().field, "target_id");
        let mut broken = DragPayload::new("a", "x");
        broken.x = Some(f64::NAN);
        assert_eq!(broken.validate().unwrap_err().field, "coordinates");
    }

    #[test]
    fn window_events_validate_geometry_and_round_trip() {
        let resize = WindowEvent::resize(1024.0, 768.0)
            .with_window_id("main")
            .with_payload(serde_json::json!({ "maximized": false }));
        assert!(resize.validate().is_ok());
        let back: WindowEvent =
            serde_json::from_str(&serde_json::to_string(&resize).unwrap()).unwrap();
        assert_eq!(back, resize);
        assert!(WindowEvent::new("  ").validate().is_err());
        assert!(WindowEvent::resize(-1.0, 10.0).validate().is_err());
        assert_eq!(
            WindowEvent::scale_factor_changed(0.0)
                .validate()
                .unwrap_err()
                .field,
            "scale_factor"
        );
    }

    #[test]
    fn composition_events_validate_cursor_and_round_trip() {
        let event = TextCompositionEvent::update("input", "ni").with_cursor(2);
        assert!(event.validate().is_ok());
        let back: TextCompositionEvent =
            serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();
        assert_eq!(back, event);
        let too_far = TextCompositionEvent::update("input", "ni").with_cursor(3);
        assert_eq!(too_far.validate().unwrap_err().field, "cursor");
        assert_eq!(
            CompositionPhase::parse("commit"),
            Some(CompositionPhase::Commit)
        );
        assert_eq!(DragPhase::parse("drop"), Some(DragPhase::Drop));
        assert_eq!(DragPhase::parse("nope"), None);
    }
}
