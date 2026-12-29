use crate::rng::Ctx;
use serde_json::Value;
use std::sync::Arc;
use trel_core::{
    Action, HostEvent, IntentSpec, SemanticTree, TransitionOutcome, TreePatch, UserError,
};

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
    /// Optional incremental view hook (`ViewPatch` contract). Return `Some(patch)` to
    /// transform the runtime's previous committed semantic tree into the current view.
    /// The runtime applies the patch with [`SemanticTree::apply_patch`] (bounded,
    /// validated, atomic); if the patch is rejected it falls back to [`App::view_shared`]
    /// / [`App::view`]. Returning `None` (the default) keeps the existing behavior.
    ///
    /// This is additive and non-breaking: apps that only update a few nodes can return
    /// an `UpdateFields`/`UpdateState` patch (for example one changed row) without
    /// rebuilding the whole tree, while all existing/generated apps need no changes.
    /// The returned tree must faithfully reflect the current state, exactly like `view`;
    /// return `None` when the current state cannot be expressed as a patch of `previous`.
    /// Launch and checkpoint validation still use the full `view_shared()`/`view()` path.
    fn view_patch(&self, _previous: &SemanticTree) -> Option<TreePatch> {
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

    /// Loads persisted state from an attached store during a store-backed session launch.
    ///
    /// Return `Ok(true)` when an existing persisted collection was loaded, or `Ok(false)`
    /// when the store has no state for this app yet (the runtime then calls
    /// [`App::save_to_store`] to persist the initial seeded state). The default is a no-op
    /// used by hand-written apps and the default in-memory generated output.
    fn load_from_store(&mut self, _store: &mut dyn trel_store::Store) -> Result<bool, UserError> {
        Ok(false)
    }

    /// Persists the app's current records to the attached store after a committed mutation
    /// (including undo, redo and checkpoint restore). The default is a no-op used by
    /// hand-written apps and the default in-memory generated output.
    fn save_to_store(&self, _store: &mut dyn trel_store::Store) -> Result<(), UserError> {
        Ok(())
    }
}

/// Generated applications implement this to tell the runtime how to build the initial state.
pub trait AppInit: App + Sized {
    fn init(cx: &mut Ctx<'_>) -> Self;

    /// Persistent store binding generated from `app.store`. `None` keeps the default
    /// in-memory behavior; `Some(StoreConfig)` is returned by generated apps using
    /// `app.store = "sqlite"` or `"memory"` with an explicit store binding.
    fn store_config() -> Option<trel_store::StoreConfig> {
        None
    }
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

    fn view_patch(&self, previous: &SemanticTree) -> Option<TreePatch> {
        (**self).view_patch(previous)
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

    fn load_from_store(&mut self, store: &mut dyn trel_store::Store) -> Result<bool, UserError> {
        (**self).load_from_store(store)
    }

    fn save_to_store(&self, store: &mut dyn trel_store::Store) -> Result<(), UserError> {
        (**self).save_to_store(store)
    }
}
