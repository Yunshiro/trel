use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Read,
    Write,
    Destructive,
    External,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Risk::Read => "read",
            Risk::Write => "write",
            Risk::Destructive => "destructive",
            Risk::External => "external",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "read" => Some(Risk::Read),
            "write" => Some(Risk::Write),
            "destructive" => Some(Risk::Destructive),
            "external" => Some(Risk::External),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confirm {
    Never,
    Always,
    WhenTainted,
}

impl Confirm {
    pub fn as_str(self) -> &'static str {
        match self {
            Confirm::Never => "never",
            Confirm::Always => "always",
            Confirm::WhenTainted => "when_tainted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "never" => Some(Confirm::Never),
            "always" => Some(Confirm::Always),
            "when_tainted" => Some(Confirm::WhenTainted),
            _ => None,
        }
    }
}

/// Capability manifest entry for an intent. Exported as `capabilities.json` and used
/// by the runtime to validate `invoke` input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentSpec {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub risk: Risk,
    pub confirm: Confirm,
    pub undoable: bool,
    /// Capability a principal must hold to invoke this intent. When omitted the
    /// intent's own `name` is the required capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps_to: Option<String>,
}

impl IntentSpec {
    pub fn new(
        name: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            title: title.into(),
            description: description.into(),
            input_schema: json!({ "type": "object", "properties": {} }),
            risk: Risk::Read,
            confirm: Confirm::Never,
            undoable: false,
            capability: None,
            maps_to: None,
        }
    }

    pub fn schema(mut self, schema: Value) -> Self {
        self.input_schema = schema;
        self
    }

    pub fn risk(mut self, risk: Risk) -> Self {
        self.risk = risk;
        self
    }

    pub fn confirm(mut self, confirm: Confirm) -> Self {
        self.confirm = confirm;
        self
    }

    pub fn undoable(mut self, undoable: bool) -> Self {
        self.undoable = undoable;
        self
    }

    pub fn capability(mut self, capability: impl Into<String>) -> Self {
        self.capability = Some(capability.into());
        self
    }

    pub fn maps_to(mut self, maps_to: impl Into<String>) -> Self {
        self.maps_to = Some(maps_to.into());
        self
    }

    /// Capability required to invoke this intent: an explicit override when present,
    /// otherwise the intent name itself.
    pub fn required_capability(&self) -> &str {
        self.capability.as_deref().unwrap_or(&self.name)
    }
}
