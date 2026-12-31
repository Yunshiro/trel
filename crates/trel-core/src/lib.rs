//! `trel-core`: platform-independent core types. Everything here can be constructed in
//! `const` context where practical and has no OS or GPU dependency.

pub mod action;
pub mod builders;
pub mod effect;
pub mod error;
pub mod id;
pub mod input;
pub mod intent;
pub mod outcome;
pub mod params;
pub mod patch;
pub mod props;
pub mod recipes;
pub mod semantic;
pub mod style;

pub use action::Action;
pub use builders::*;
pub use effect::{Effect, HostEvent, NotifyLevel};
pub use error::UserError;
pub use id::{Actor, Date, Uuid};
pub use input::{
    CompositionPhase, DragPayload, DragPhase, HostInputError, TextCompositionEvent, WindowEvent,
};
pub use intent::{Confirm, IntentSpec, Risk};
pub use outcome::TransitionOutcome;
pub use patch::{
    NodeFields, NodeLocation, NodePatch, PatchError, PatchErrorKind, TreePatch, MAX_PATCH_DEPTH,
    MAX_PATCH_NODES, MAX_PATCH_OPS,
};
pub use props::*;
pub use semantic::{Node, NodeState, Origin, Role, SemanticTree, Source, Trust};
pub use style::*;

/// Sort direction shared by generated table states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

impl SortDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            SortDirection::Asc => "asc",
            SortDirection::Desc => "desc",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "asc" => Some(SortDirection::Asc),
            "desc" => Some(SortDirection::Desc),
            _ => None,
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            SortDirection::Asc => SortDirection::Desc,
            SortDirection::Desc => SortDirection::Asc,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_round_trips_through_text() {
        let id = Uuid::from_u128(1);
        assert_eq!(id.to_string(), "00000000-0000-0000-0000-000000000001");
        assert_eq!(Uuid::parse_str(&id.to_string()), Some(id));
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"00000000-0000-0000-0000-000000000001\"");
        let back: Uuid = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
        assert!(Uuid::parse_str("not-a-uuid").is_none());
    }

    #[test]
    fn date_validation_is_strict() {
        assert!(Date::parse("2026-12-20").is_some());
        assert!(Date::parse("2024-02-29").is_some()); // leap year
        assert!(Date::parse("2026-02-29").is_none());
        assert!(Date::parse("2026-13-01").is_none());
        assert!(Date::parse("2026-1-1").is_none());
        assert!(Date::parse("2026/01/01").is_none());
        let d = Date::parse("2026-12-25").unwrap();
        assert_eq!(d.to_string(), "2026-12-25");
        assert!(Date::parse("2026-12-24").unwrap() < d);
    }

    #[test]
    fn roles_round_trip_through_text_and_json() {
        for role in Role::ALL {
            assert_eq!(Role::parse(role.as_str()), Some(role), "{role:?}");
            let json = serde_json::to_string(&role).unwrap();
            let back: Role = serde_json::from_str(&json).unwrap();
            assert_eq!(back, role);
        }
        assert_eq!(Role::parse("not-a-role"), None);
        assert_eq!(Role::ALL.len(), 94);
    }

    #[test]
    fn actions_round_trip() {
        for action in Action::ALL {
            assert_eq!(Action::parse(action.as_str()), Some(action));
        }
        assert_eq!(
            serde_json::to_string(&Action::SetText).unwrap(),
            "\"set-text\""
        );
        assert_eq!(Action::ScrollIntoView.as_str(), "scroll-into-view");
        assert!(Action::SetText.needs_arg());
        assert!(!Action::Click.needs_arg());
    }

    #[test]
    fn semantic_node_finds_and_flattens_children() {
        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "App")
                .child(Node::new("a", Role::Button, "A").action(Action::Click))
                .child(Node::new("b", Role::TextInput, "B").value("hello")),
        );
        let found = tree.find("a").unwrap();
        assert_eq!(found.actions_str(), vec!["click"]);
        let flat = tree.flatten();
        assert_eq!(flat.len(), 3);
        assert_eq!(flat[1].0.id, "a");
        assert_eq!(flat[1].1, 1);
        assert_eq!(tree.find("b").unwrap().value.as_deref(), Some("hello"));
        assert!(tree.find("missing").is_none());
    }

    #[test]
    fn user_error_serializes_without_none_fields() {
        let err = UserError::field("title", "title cannot be empty");
        let value = serde_json::to_value(&err).unwrap();
        assert_eq!(value["code"], "validation/field");
        assert_eq!(value["field"], "title");
        assert!(value.get("details").is_none());
    }

    #[test]
    fn param_helpers_handle_missing_and_null() {
        let input = serde_json::json!({ "title": "x", "due": null, "done": true });
        assert_eq!(params::req_str(&input, "title").unwrap(), "x");
        assert!(params::opt_str(&input, "missing").unwrap().is_none());
        assert_eq!(params::opt_bool_patch(&input, "due").unwrap(), Some(None));
        assert_eq!(
            params::opt_bool_patch(&input, "done").unwrap(),
            Some(Some(true))
        );
        assert_eq!(params::opt_bool_patch(&input, "missing").unwrap(), None);
        assert_eq!(
            params::req_str(&input, "missing").unwrap_err().code,
            "input/invalid"
        );
    }
}
