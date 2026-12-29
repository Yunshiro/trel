use crate::input::{DragPayload, DragPhase, TextCompositionEvent, WindowEvent};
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
///
/// Existing `timer_fired` and `signal` JSON shapes are unchanged. New structured
/// host entries are additive variants with snake_case tags:
///
/// - `{"event":"drag","phase":"drop","payload":{...}}` carries a
///   [`DragPayload`] and [`DragPhase`] without changing the closed, `Copy`
///   [`crate::Action`] enum.
/// - `{"event":"window","window":{...}}` carries a [`WindowEvent`] such as
///   focus/blur/resize/move/close-request/scale-factor changes.
/// - `{"event":"text_composition","composition":{...}}` carries host IME
///   preedit/commit/cancel updates for a semantic text node.
///
/// Hosts dispatch these through `Session::act_drag`, `Session::window_event`,
/// `Session::text_composition` or the generic `Session::host_event` entry.
/// Implementations that exhaustively match `HostEvent` should add a wildcard
/// arm or handle the new variants.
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
    /// Structured drag lifecycle update (`start`/`over`/`drop`/`cancel`).
    Drag {
        phase: DragPhase,
        payload: DragPayload,
    },
    /// Host window lifecycle update (focus, blur, resize, move, close request, ...).
    Window {
        window: WindowEvent,
    },
    /// Host IME composition update targeting a semantic text node.
    TextComposition {
        composition: TextCompositionEvent,
    },
}

impl HostEvent {
    /// Stable event tag name used in logs, docs and protocol diagnostics.
    pub fn kind(&self) -> &'static str {
        match self {
            HostEvent::TimerFired { .. } => "timer_fired",
            HostEvent::Signal { .. } => "signal",
            HostEvent::Drag { .. } => "drag",
            HostEvent::Window { .. } => "window",
            HostEvent::TextComposition { .. } => "text_composition",
        }
    }
}
