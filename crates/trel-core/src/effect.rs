use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Side effects are plain values returned by pure state transitions.
/// The runtime executes them and feeds results back as [`HostEvent`]s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// Deliver a host-level notification (recorded in the log; never changes UI state directly).
    Notify { level: NotifyLevel, message: String },
    /// Schedule a host event `timer_fired { name }` after `after_ms` on the (virtual) clock.
    Timer { name: String, after_ms: u64 },
    /// Emit a named host signal. The runtime records it in the log and feeds it back to the
    /// application as [`HostEvent::Signal`] within a bounded per-command delivery chain.
    Signal { name: String, payload: Value },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// Events produced by the host (runtime) and fed back into the state machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum HostEvent {
    TimerFired {
        name: String,
    },
    /// An external host signal injected via `Session::signal` or relayed from
    /// [`Effect::Signal`].
    Signal {
        name: String,
        payload: Value,
    },
}
