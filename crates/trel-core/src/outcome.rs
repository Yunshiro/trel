use crate::Effect;
use serde_json::{json, Value};

/// Value returned by a pure state transition: the result for the caller, the effects to
/// run, an optional domain delta for observation, and whether the operation is undoable.
#[derive(Clone, Debug, Default)]
pub struct TransitionOutcome {
    pub result: Value,
    pub effects: Vec<Effect>,
    pub delta: Option<Value>,
    pub undoable: bool,
}

impl TransitionOutcome {
    pub fn ok(result: Value) -> Self {
        Self {
            result,
            ..Self::default()
        }
    }

    pub fn unit() -> Self {
        Self::ok(json!({}))
    }

    pub fn with_effect(mut self, effect: Effect) -> Self {
        self.effects.push(effect);
        self
    }

    pub fn with_delta(mut self, delta: Value) -> Self {
        self.delta = Some(delta);
        self
    }

    pub fn undoable(mut self, undoable: bool) -> Self {
        self.undoable = undoable;
        self
    }
}
