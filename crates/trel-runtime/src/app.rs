use crate::rng::Ctx;
use serde_json::Value;
use std::sync::Arc;
use trel_core::{Action, HostEvent, IntentSpec, SemanticTree, TransitionOutcome, UserError};

/// The contract generated code fulfils for the runtime.
///
/// Implementations are pure state machines plus a `view` function that produces the semantic
/// tree. All I/O-shaped work is returned as `Effect` values.
pub trait App: 'static {
    fn name(&self) -> &'static str;
    fn view(&self) -> SemanticTree;
    /// Optional incremental view hook: return `Some(tree)` to hand the runtime a cached
    /// semantic tree (shared as `Arc<SemanticTree>`) instead of rebuilding the whole tree
    /// through [`App::view`]. The returned tree must faithfully reflect the current state;
    /// the runtime treats it exactly like the result of `view()` and never mutates it.
    /// Returning `None` (the default) keeps the existing behavior and calls `view()`.
    ///
    /// This is a non-breaking contract: apps that rebuild only changed subtrees or reuse a
    /// cached tree can opt in, while generated and existing apps need no changes.
    fn view_shared(&self) -> Option<Arc<SemanticTree>> {
        None
    }
    /// Compact, fixed-shape summary used by `describe`.
    fn describe(&self) -> Value;
    /// Full logical state used by `expect state` queries.
    fn state(&self) -> Value;
    /// Internal snapshot used by undo.
    fn snapshot(&self) -> Value;
    fn restore(&mut self, snapshot: Value) -> Result<(), UserError>;
    fn capabilities(&self) -> Vec<IntentSpec>;
    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError>;
    fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
        cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError>;
    fn on_event(
        &mut self,
        event: HostEvent,
        cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError>;
}

/// Generated applications implement this to tell the runtime how to build the initial state.
pub trait AppInit: App + Sized {
    fn init(cx: &mut Ctx<'_>) -> Self;
}

impl App for Box<dyn App> {
    fn name(&self) -> &'static str {
        (**self).name()
    }

    fn view(&self) -> SemanticTree {
        (**self).view()
    }

    fn view_shared(&self) -> Option<Arc<SemanticTree>> {
        (**self).view_shared()
    }

    fn describe(&self) -> Value {
        (**self).describe()
    }

    fn state(&self) -> Value {
        (**self).state()
    }

    fn snapshot(&self) -> Value {
        (**self).snapshot()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        (**self).restore(snapshot)
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        (**self).capabilities()
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        (**self).invoke(intent, input, cx)
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
        cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        (**self).act(node, action, arg, cx)
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        (**self).on_event(event, cx)
    }
}
