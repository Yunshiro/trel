use serde::{Deserialize, Serialize};

/// Actions an agent or a test may perform on a semantic node.
///
/// The set is closed on purpose: a node can only accept the actions it lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Click,
    SetText,
    SetValue,
    Select,
    Press,
    Focus,
    ScrollIntoView,
    Key,
    Drag,
}

impl Action {
    pub const ALL: [Action; 9] = [
        Action::Click,
        Action::SetText,
        Action::SetValue,
        Action::Select,
        Action::Press,
        Action::Focus,
        Action::ScrollIntoView,
        Action::Key,
        Action::Drag,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Action::Click => "click",
            Action::SetText => "set-text",
            Action::SetValue => "set-value",
            Action::Select => "select",
            Action::Press => "press",
            Action::Focus => "focus",
            Action::ScrollIntoView => "scroll-into-view",
            Action::Key => "key",
            Action::Drag => "drag",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.as_str() == s)
    }

    /// Whether this action carries a string argument.
    pub fn needs_arg(self) -> bool {
        matches!(
            self,
            Action::SetText | Action::SetValue | Action::Key | Action::Drag
        )
    }
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
