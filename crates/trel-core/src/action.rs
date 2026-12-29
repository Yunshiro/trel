use serde::{Deserialize, Serialize};

/// Actions an agent, host or test may perform on a semantic node.
///
/// The set is closed on purpose: a node can only accept the actions it lists.
/// Existing string names and [`Action::ALL`] order are stable; new variants are
/// only appended.
///
/// Every variant carries at most one string argument (see [`Action::needs_arg`]),
/// so actions stay `Copy`, serialize as kebab-case strings, and travel through the
/// CLI (`trel act <node> <action> [arg]`) and session protocol unchanged.
///
/// Argument conventions for the single string argument:
///
/// - [`Action::SetText`]: replacement text.
/// - [`Action::SetValue`]: replacement value (`Option` text, numeric value, date, ...).
/// - [`Action::Key`]: key name or shortcut token.
/// - [`Action::Drag`]: single-string drag payload (for Upload, a newline-separated
///   file-name summary). Structured multi-field drag data (source/target node ids,
///   indices, columns, coordinates and the compatible string payload) travels
///   additively via [`crate::DragPayload`] / [`crate::HostEvent::Drag`] and
///   `Session::act_drag`; the closed `Action` enum stays `Copy` and unchanged.
///   `DragPayload::as_action_arg()` can still encode the structured payload as a
///   string when an app handles it through `Action::Drag`.
/// - [`Action::Resize`]: `WIDTHxHEIGHT` size token in pixels.
/// - [`Action::Scroll`]: scroll position token (`x,y`, `top`, `bottom`, `left`,
///   `right`, or a single offset), interpreted by the app.
/// - [`Action::WindowEvent`]: window lifecycle event name such as `focus`, `blur`,
///   `close-request` or `moved`.
/// - [`Action::ComposeText`]: IME composition text; an empty string cancels the
///   active composition.
///
/// [`Action::Hover`] and [`Action::Close`] take no argument.
///
/// The core model only validates the action kind and argument presence. The HTML
/// preview currently emits JavaScript handlers only for the interactions it
/// implements (`click`, `select`, `set-text`, `set-value`, Upload `drag`); other
/// actions are valid semantic actions for hosts/runtimes but have no built-in
/// browser hook.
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
    /// Pointer hover entered/left a hoverable node (no argument).
    Hover,
    /// Resize request (argument: `WIDTHxHEIGHT`).
    Resize,
    /// Scroll request (argument: position token).
    Scroll,
    /// Close request for a dialog, drawer, overlay, toast or window (no argument).
    Close,
    /// Window lifecycle event (argument: event name).
    WindowEvent,
    /// IME composition update (argument: composition text; empty cancels).
    ComposeText,
}

impl Action {
    pub const ALL: [Action; 15] = [
        Action::Click,
        Action::SetText,
        Action::SetValue,
        Action::Select,
        Action::Press,
        Action::Focus,
        Action::ScrollIntoView,
        Action::Key,
        Action::Drag,
        Action::Hover,
        Action::Resize,
        Action::Scroll,
        Action::Close,
        Action::WindowEvent,
        Action::ComposeText,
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
            Action::Hover => "hover",
            Action::Resize => "resize",
            Action::Scroll => "scroll",
            Action::Close => "close",
            Action::WindowEvent => "window-event",
            Action::ComposeText => "compose-text",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.as_str() == s)
    }

    /// Whether this action carries a string argument.
    pub fn needs_arg(self) -> bool {
        matches!(
            self,
            Action::SetText
                | Action::SetValue
                | Action::Key
                | Action::Drag
                | Action::Resize
                | Action::Scroll
                | Action::WindowEvent
                | Action::ComposeText
        )
    }
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
