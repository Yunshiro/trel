use crate::Action;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt;

/// Structured error returned by handlers, the runtime and the protocol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl UserError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            field: None,
            details: None,
        }
    }

    /// Validation failure attached to a specific field (used by form hooks).
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: "validation/field".into(),
            message: message.into(),
            field: Some(field.into()),
            details: None,
        }
    }

    /// Domain-level invalid operation, e.g. bulk action with nothing selected.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("validation/invalid", message)
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new("input/invalid", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not-found", message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new("forbidden", message)
    }

    pub fn unknown_intent(intent: &str) -> Self {
        Self::new("intent/unknown", format!("unknown intent `{intent}`"))
    }

    pub fn unknown_node(node: &str) -> Self {
        Self::new("node/unknown", format!("no semantic node with id `{node}`"))
    }

    pub fn action_not_allowed(node: &str, action: Action, allowed: &[Action]) -> Self {
        let allowed: Vec<&str> = allowed.iter().map(|a| a.as_str()).collect();
        Self::new(
            "node/action-not-allowed",
            format!(
                "action `{action}` is not available on `{node}` (allowed: {})",
                if allowed.is_empty() {
                    "none".to_string()
                } else {
                    allowed.join(", ")
                }
            ),
        )
        .with_details(json!({ "allowed": allowed }))
    }

    pub fn node_disabled(node: &str) -> Self {
        Self::new("node/disabled", format!("node `{node}` is disabled"))
    }

    pub fn missing_arg(node: &str, action: Action) -> Self {
        Self::new(
            "input/missing-arg",
            format!("action `{action}` on `{node}` requires an argument"),
        )
        .with_field("arg")
    }

    pub fn expect_failed(message: impl Into<String>) -> Self {
        Self::new("expect/failed", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }

    pub fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl fmt::Display for UserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)?;
        if let Some(field) = &self.field {
            write!(f, " (field: {field})")?;
        }
        Ok(())
    }
}

impl std::error::Error for UserError {}
