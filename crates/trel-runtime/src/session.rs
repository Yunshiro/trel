use crate::app::App;
use crate::diff::{
    estimate_tokens, hash_state, merge_delta, merge_domain_deltas, observe_json, tree_diff,
};
use crate::query;
use crate::rng::{Ctx, Principal, Rng};
use crate::schema::validate_with_defaults;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use trel_core::{
    Action, Actor, Confirm, DragPayload, DragPhase, Effect, HostEvent, HostInputError, IntentSpec,
    Node, Role, SemanticTree, TextCompositionEvent, TreePatch, Trust, UserError, WindowEvent,
};
use trel_store::Store;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimerEntry {
    pub fire_at: u64,
    pub order: u64,
    pub name: String,
}

impl PartialEq for TimerEntry {
    fn eq(&self, other: &Self) -> bool {
        self.fire_at == other.fire_at && self.order == other.order
    }
}

impl Eq for TimerEntry {}

impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TimerEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed so that the earliest (fire_at, order) is popped first.
        other
            .fire_at
            .cmp(&self.fire_at)
            .then_with(|| other.order.cmp(&self.order))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandRecord {
    Invoke {
        intent: String,
        input: Value,
    },
    Act {
        node: String,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arg: Option<String>,
    },
    Timer {
        name: String,
    },
    Signal {
        name: String,
        #[serde(default)]
        payload: Value,
    },
    /// A bounded batch of external host signals applied atomically as one revision commit.
    SignalBatch {
        events: Vec<SignalEvent>,
    },
    /// A structured host input event (drag phase/payload, window lifecycle or IME
    /// composition update) delivered through the deterministic transition pipeline.
    HostEvent {
        event: HostEvent,
    },
    Undo {
        label: String,
    },
    Redo {
        label: String,
    },
}

impl CommandRecord {
    pub fn label(&self) -> String {
        match self {
            CommandRecord::Invoke { intent, .. } => intent.clone(),
            CommandRecord::Act { node, action, .. } => format!("{node}.{action}"),
            CommandRecord::Timer { name } => format!("timer:{name}"),
            CommandRecord::Signal { name, .. } => format!("signal:{name}"),
            CommandRecord::SignalBatch { events } => format!("signal_batch:{}", events.len()),
            CommandRecord::HostEvent { event } => match event {
                HostEvent::Drag { phase, payload } => {
                    format!("drag:{}:{}", phase.as_str(), payload.source_id)
                }
                HostEvent::Window { window } => match &window.window_id {
                    Some(window_id) => format!("window:{}:{window_id}", window.kind),
                    None => format!("window:{}", window.kind),
                },
                HostEvent::TextComposition { composition } => {
                    format!(
                        "text_composition:{}:{}",
                        composition.phase.as_str(),
                        composition.node
                    )
                }
                HostEvent::TimerFired { name } => format!("timer:{name}"),
                HostEvent::Signal { name, .. } => format!("signal:{name}"),
            },
            CommandRecord::Undo { label } => format!("undo:{label}"),
            CommandRecord::Redo { label } => format!("redo:{label}"),
        }
    }
}

/// One external host signal accepted by [`Session::signal_batch`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignalEvent {
    pub name: String,
    #[serde(default = "default_signal_payload")]
    pub payload: Value,
}

fn default_signal_payload() -> Value {
    json!({})
}

impl SignalEvent {
    pub fn new(name: impl Into<String>, payload: Value) -> Self {
        Self {
            name: name.into(),
            payload,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EffectRecord {
    pub id: String,
    pub effect: Effect,
    pub status: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LogEntry {
    pub seq: u64,
    pub rev: u64,
    pub ts_ms: u64,
    pub actor: Actor,
    pub command: CommandRecord,
    pub result: Value,
    pub undoable: bool,
    pub state_hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<EffectRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpReport {
    pub result: Value,
    pub delta: Value,
    pub rev: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<EffectRecord>,
}

impl OpReport {
    /// Payload used by the RPC layer (`{"result", "observation", "effects"?}`).
    pub fn payload_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("result".into(), self.result.clone());
        map.insert(
            "observation".into(),
            json!({ "delta": self.delta, "rev": self.rev }),
        );
        if !self.effects.is_empty() {
            map.insert(
                "effects".into(),
                serde_json::to_value(&self.effects).unwrap_or(Value::Null),
            );
        }
        Value::Object(map)
    }

    /// CLI-facing document: `{"ok": true, "result": ..., "observation": ...}`.
    pub fn to_json(&self) -> Value {
        match self.payload_json() {
            Value::Object(map) => {
                let mut out = Map::new();
                out.insert("ok".into(), Value::Bool(true));
                for (k, v) in map {
                    out.insert(k, v);
                }
                Value::Object(out)
            }
            other => other,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WaitReport {
    pub advanced_ms: u64,
    pub steps: u32,
    pub rev: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<EffectRecord>,
}

/// Parameters for `tree`: filters are applied to a pre-order flattening of the semantic tree.
#[derive(Clone, Debug, Default)]
pub struct TreeQuery {
    pub role: Option<String>,
    pub label: Option<String>,
    pub depth: Option<usize>,
    /// Token budget (rough estimate). Defaults to 4000 tokens, and at most 200 nodes.
    pub budget: Option<usize>,
    pub cursor: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NodeCheck {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

#[derive(Clone, Debug)]
struct UndoFrame {
    label: String,
    snapshot: Value,
    timers: BinaryHeap<TimerEntry>,
    taint: Vec<String>,
}

/// Maximum number of recent revisions retained for `observe --since` and `tree_at`.
pub const MAX_SNAPSHOT_HISTORY: usize = 256;
/// Maximum number of event-log entries retained for `trace` (oldest entries are dropped).
pub const MAX_LOG_ENTRIES: usize = 10_000;
/// Maximum number of undo frames retained (oldest frames are dropped).
pub const MAX_UNDO_ENTRIES: usize = 64;
/// Maximum number of chained host-signal deliveries caused by one command.
pub const MAX_SIGNAL_HOPS: usize = 64;
/// Maximum number of external events accepted by one [`Session::signal_batch`] call.
pub const MAX_SIGNAL_BATCH: usize = 256;
/// Maximum accepted length of a host signal name.
pub const MAX_SIGNAL_NAME_LEN: usize = 128;
/// Current on-disk/JSON checkpoint format version.
pub const SESSION_CHECKPOINT_VERSION: u32 = 1;

/// Hot-path history knobs for a [`Session`]. `SessionConfig::default()` matches the
/// historical runtime behavior (256 tree snapshots, 10,000 log entries, 64 undo/redo
/// frames), so existing sessions and checkpoints are unchanged unless tuned explicitly.
///
/// Limits above the global ceilings ([`MAX_SNAPSHOT_HISTORY`], [`MAX_LOG_ENTRIES`],
/// [`MAX_UNDO_ENTRIES`]) are clamped when a session is launched. Lowering a limit trades
/// history/inspection features for less per-transition overhead and smaller checkpoints:
/// - `snapshot_history` bounds retained tree snapshots for `observe(Some(rev))` and
///   `tree_at(rev)`. The current revision and its tree are always kept; `0` disables
///   historical snapshots (only the current revision is available, like a compact
///   checkpoint), while `observe(None)`, `tree()`, diffs and checkpoints still work.
/// - `log_capacity` bounds `log()` / `trace()`. `0` disables the event log entirely.
/// - `undo_depth` bounds the undo and redo stacks. `0` disables undo and redo.
///
/// `SessionConfig` is serialized into checkpoints only when non-default; restoring a
/// checkpoint validates it against the checkpoint's own limits and then applies the
/// receiving session's configured limits, trimming older history as needed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    pub snapshot_history: usize,
    pub log_capacity: usize,
    pub undo_depth: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            snapshot_history: MAX_SNAPSHOT_HISTORY,
            log_capacity: MAX_LOG_ENTRIES,
            undo_depth: MAX_UNDO_ENTRIES,
        }
    }
}

impl SessionConfig {
    /// Default configuration matching the historical unbounded-by-config behavior.
    pub fn new() -> Self {
        Self::default()
    }

    /// A small-history preset for long streaming sessions: 8 tree snapshots,
    /// 256 log entries and 16 undo/redo frames. Semantics that do not depend on
    /// retained history (state, tree, observe without `since`, checkpoints) are unchanged.
    pub fn lightweight() -> Self {
        Self {
            snapshot_history: 8,
            log_capacity: 256,
            undo_depth: 16,
        }
    }

    pub fn snapshot_history(mut self, limit: usize) -> Self {
        self.snapshot_history = limit;
        self
    }

    pub fn log_capacity(mut self, limit: usize) -> Self {
        self.log_capacity = limit;
        self
    }

    pub fn undo_depth(mut self, limit: usize) -> Self {
        self.undo_depth = limit;
        self
    }

    /// Disables historical tree snapshots (`observe --since` for old revisions and
    /// `tree_at` for revisions before the current one).
    pub fn without_history(self) -> Self {
        self.snapshot_history(0)
    }

    /// Disables the event log (`trace`/`log()` stay empty).
    pub fn without_log(self) -> Self {
        self.log_capacity(0)
    }

    /// Disables undo and redo frames.
    pub fn without_undo(self) -> Self {
        self.undo_depth(0)
    }

    pub(crate) fn normalized(&self) -> Self {
        Self {
            snapshot_history: self.snapshot_history.min(MAX_SNAPSHOT_HISTORY),
            log_capacity: self.log_capacity.min(MAX_LOG_ENTRIES),
            undo_depth: self.undo_depth.min(MAX_UNDO_ENTRIES),
        }
    }

    /// Effective number of stored snapshots: at least the current revision is retained
    /// so checkpoints and `tree()` remain valid even when `snapshot_history` is `0`.
    pub(crate) fn effective_snapshot_cap(&self) -> usize {
        self.normalized().snapshot_history.max(1)
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn validate_checkpoint(&self) -> Result<(), UserError> {
        if self.snapshot_history > MAX_SNAPSHOT_HISTORY
            || self.log_capacity > MAX_LOG_ENTRIES
            || self.undo_depth > MAX_UNDO_ENTRIES
        {
            return Err(invalid_checkpoint(format!(
                "checkpoint session config exceeds supported bounds (snapshots <= {MAX_SNAPSHOT_HISTORY}, log <= {MAX_LOG_ENTRIES}, undo <= {MAX_UNDO_ENTRIES})"
            )));
        }
        Ok(())
    }
}

/// Serializable pending timer record used inside checkpoints.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CheckpointFrame {
    pub label: String,
    pub snapshot: Value,
    pub timers: Vec<TimerEntry>,
    pub taint: Vec<String>,
}

/// Serializable semantic-tree snapshot used inside checkpoints.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CheckpointSnapshot {
    pub rev: u64,
    pub tree: SemanticTree,
}

/// Complete deterministic session state. Restoring a checkpoint (including after a JSON or
/// file round trip) yields a session that continues with the same hashes, trees and logs as
/// the original uninterrupted session.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SessionCheckpoint {
    pub version: u32,
    pub seed: u64,
    pub rng: Rng,
    pub actor: Actor,
    pub principal: Principal,
    pub app: Value,
    pub rev: u64,
    pub clock_ms: u64,
    pub log: Vec<LogEntry>,
    pub next_effect_seq: u64,
    pub next_timer_order: u64,
    pub timers: Vec<TimerEntry>,
    pub undo_stack: Vec<CheckpointFrame>,
    pub redo_stack: Vec<CheckpointFrame>,
    pub taint: Vec<String>,
    pub capabilities: Vec<IntentSpec>,
    pub snapshots: Vec<CheckpointSnapshot>,
    pub state_hash: String,
    /// History limits active when the checkpoint was produced. Omitted from JSON when
    /// default so existing checkpoints stay byte-identical.
    #[serde(default, skip_serializing_if = "SessionConfig::is_default")]
    pub config: SessionConfig,
}

struct ChainRollback {
    app: Value,
    rng: Rng,
    timers: BinaryHeap<TimerEntry>,
    next_timer_order: u64,
    next_effect_seq: u64,
    taint: Vec<String>,
    undo_stack: Vec<UndoFrame>,
    redo_stack: Vec<UndoFrame>,
    rev: u64,
    clock_ms: u64,
    log: Vec<LogEntry>,
    capabilities: Vec<IntentSpec>,
    snapshots: Vec<(u64, Arc<SemanticTree>)>,
    last_tree: Arc<SemanticTree>,
    last_observe_delta: Value,
    state_hash: Option<String>,
}

struct StepResult {
    report: OpReport,
    domain_delta: Option<Value>,
    signals: Vec<(String, Value)>,
    rollback: Option<ChainRollback>,
}

/// The deterministic headless runtime. Owns the app state, virtual clock, seeded RNG,
/// event log, undo/redo stacks and semantic-tree history.
pub struct Session<A: App> {
    seed: u64,
    rng: Rng,
    actor: Actor,
    principal: Principal,
    taint: Vec<String>,
    app: A,
    rev: u64,
    clock_ms: u64,
    log: Vec<LogEntry>,
    next_effect_seq: u64,
    timers: BinaryHeap<TimerEntry>,
    next_timer_order: u64,
    undo_stack: Vec<UndoFrame>,
    redo_stack: Vec<UndoFrame>,
    capabilities: Vec<IntentSpec>,
    snapshots: Vec<(u64, Arc<SemanticTree>)>,
    last_tree: Arc<SemanticTree>,
    /// Tree-only delta from the previous revision to the current one, used by
    /// `observe(None)` so per-step diffs do not depend on retained snapshots.
    last_observe_delta: Value,
    /// Logical-state hash, computed lazily on first access after each commit.
    state_hash: OnceLock<String>,
    config: SessionConfig,
    /// Optional persistent store attached at launch for generated `app.store` apps.
    store: Option<Box<dyn Store>>,
}

/// Minimal rollback state for an atomic [`Session::signal_batch`] that has not committed yet.
struct BatchRollback {
    app: Value,
    rng: Rng,
    timers: BinaryHeap<TimerEntry>,
    next_timer_order: u64,
    next_effect_seq: u64,
}

fn empty_tree_delta() -> Value {
    json!({ "added": [], "removed": [], "changed": [] })
}

impl<A: App> Session<A> {
    pub fn launch(seed: u64, init: impl FnOnce(&mut Ctx<'_>) -> A) -> Self {
        Self::launch_as(seed, Actor::agent(), init)
    }

    /// Launches a session using the default history limits and the given caller actor
    /// (admin principal), mirroring [`Session::launch_as`].
    pub fn launch_as(seed: u64, actor: Actor, init: impl FnOnce(&mut Ctx<'_>) -> A) -> Self {
        Self::launch_with_principal(seed, actor, Principal::admin(), init)
    }

    /// Launches a session with a custom [`SessionConfig`], using the default actor
    /// (`Actor::agent()`) and admin principal. `config` limits are clamped to the global
    /// ceilings; see [`SessionConfig`] for the tradeoffs.
    pub fn launch_with_config(
        seed: u64,
        config: SessionConfig,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Self {
        Self::launch_with_principal_and_config(
            seed,
            Actor::agent(),
            Principal::admin(),
            config,
            init,
        )
    }

    /// Like [`Session::launch_as`], with an explicit [`SessionConfig`] and the default
    /// admin principal.
    pub fn launch_as_with_config(
        seed: u64,
        actor: Actor,
        config: SessionConfig,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Self {
        Self::launch_with_principal_and_config(seed, actor, Principal::admin(), config, init)
    }

    /// Launches a session with an explicit caller principal. The principal is visible to
    /// `app.init` via `Ctx::principal()` and is used for capability enforcement on every
    /// transition.
    pub fn launch_with_principal(
        seed: u64,
        actor: Actor,
        principal: Principal,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Self {
        Self::launch_with_principal_and_config(
            seed,
            actor,
            principal,
            SessionConfig::default(),
            init,
        )
    }

    /// Launches a session with an explicit actor, principal and [`SessionConfig`].
    pub fn launch_with_principal_and_config(
        seed: u64,
        actor: Actor,
        principal: Principal,
        config: SessionConfig,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Self {
        let mut rng = Rng::new(seed);
        let app = {
            let mut ctx = Ctx {
                rng: &mut rng,
                now_ms: 0,
                actor: actor.clone(),
                principal: principal.clone(),
            };
            init(&mut ctx)
        };
        Self::build_session(seed, rng, actor, principal, config, app, None)
    }

    /// Launches a session attached to an explicit persistent store (used by generated apps
    /// with a non-memory `app.store`). The app's [`App::load_from_store`] hook runs first;
    /// when it reports a fresh store (`false`), the runtime persists the initial state via
    /// [`App::save_to_store`]. Both failures are returned as errors before a session exists.
    pub fn launch_with_store(
        seed: u64,
        config: SessionConfig,
        store: Box<dyn Store>,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        Self::launch_with_principal_and_config_and_store(
            seed,
            Actor::agent(),
            Principal::admin(),
            config,
            store,
            init,
        )
    }

    /// Like [`Session::launch_with_store`], with an explicit caller actor and default admin
    /// principal.
    pub fn launch_as_with_config_and_store(
        seed: u64,
        actor: Actor,
        config: SessionConfig,
        store: Box<dyn Store>,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        Self::launch_with_principal_and_config_and_store(
            seed,
            actor,
            Principal::admin(),
            config,
            store,
            init,
        )
    }

    /// Core store-backed launch with explicit actor, principal and [`SessionConfig`].
    pub fn launch_with_principal_and_config_and_store(
        seed: u64,
        actor: Actor,
        principal: Principal,
        config: SessionConfig,
        store: Box<dyn Store>,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        let mut rng = Rng::new(seed);
        let mut app = {
            let mut ctx = Ctx {
                rng: &mut rng,
                now_ms: 0,
                actor: actor.clone(),
                principal: principal.clone(),
            };
            init(&mut ctx)
        };
        let mut store = store;
        let loaded = app.load_from_store(&mut *store)?;
        if !loaded {
            app.save_to_store(&mut *store)?;
        }
        Ok(Self::build_session(
            seed,
            rng,
            actor,
            principal,
            config,
            app,
            Some(store),
        ))
    }

    fn build_session(
        seed: u64,
        rng: Rng,
        actor: Actor,
        principal: Principal,
        config: SessionConfig,
        app: A,
        store: Option<Box<dyn Store>>,
    ) -> Self {
        let tree = shared_view(&app);
        let capabilities = app.capabilities();
        let config = config.normalized();
        Self {
            seed,
            rng,
            actor,
            principal,
            taint: Vec::new(),
            app,
            rev: 0,
            clock_ms: 0,
            log: Vec::new(),
            next_effect_seq: 1,
            timers: BinaryHeap::new(),
            next_timer_order: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            capabilities,
            snapshots: vec![(0, Arc::clone(&tree))],
            last_tree: tree,
            last_observe_delta: empty_tree_delta(),
            state_hash: OnceLock::new(),
            config,
            store,
        }
    }

    /// Whether this session is attached to a persistent store.
    pub fn has_store(&self) -> bool {
        self.store.is_some()
    }

    fn persist_store(&mut self) -> Result<(), UserError> {
        let Self { app, store, .. } = self;
        if let Some(store) = store.as_deref_mut() {
            app.save_to_store(store)?;
        }
        Ok(())
    }

    /// Active history limits for this session (normalized to the global ceilings).
    pub fn config(&self) -> &SessionConfig {
        &self.config
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn clock_ms(&self) -> u64 {
        self.clock_ms
    }

    pub fn pending_timers(&self) -> usize {
        self.timers.len()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    pub fn principal(&self) -> &Principal {
        &self.principal
    }

    pub fn set_principal(&mut self, principal: Principal) {
        self.principal = principal;
    }

    /// Records that untrusted content from `source` entered the session. Sources are
    /// deduplicated and kept in insertion order for deterministic `confirm/required` details.
    pub fn mark_tainted(&mut self, source: impl Into<String>) {
        let source = source.into();
        if !self.taint.contains(&source) {
            self.taint.push(source);
        }
    }

    /// Clears explicit taint sources. Untrusted nodes in the current semantic tree still
    /// taint the session.
    pub fn clear_taint(&mut self) {
        self.taint.clear();
    }

    /// Explicit taint sources recorded with [`Session::mark_tainted`].
    pub fn taint_sources(&self) -> &[String] {
        &self.taint
    }

    /// Whether the session currently carries untrusted content: either an explicit taint
    /// source or a semantic-tree node with `Trust::UserContent` / `Trust::AgentOutput`.
    pub fn is_tainted(&self) -> bool {
        !self.taint.is_empty() || first_untrusted_node(&self.last_tree).is_some()
    }

    fn taint_reasons(&self, input_trust: Trust) -> Vec<String> {
        let mut reasons = self.taint.clone();
        if is_tainted_trust(input_trust) {
            push_unique(&mut reasons, format!("input:{}", input_trust.as_str()));
        }
        if let Some(node) = first_untrusted_node(&self.last_tree) {
            push_unique(
                &mut reasons,
                format!("node:{}:{}", node.id, node.origin.trust.as_str()),
            );
        }
        reasons
    }

    pub fn tree(&self) -> &SemanticTree {
        self.last_tree.as_ref()
    }

    /// Cheap shared handle to the current semantic tree (`Arc::clone`), for renderers or
    /// observers that want to hold the snapshot without borrow-locking the session.
    pub fn tree_arc(&self) -> Arc<SemanticTree> {
        Arc::clone(&self.last_tree)
    }

    /// Cheap shared handle to a retained historical tree snapshot, if `rev` is retained.
    pub fn tree_at_arc(&self, rev: u64) -> Option<Arc<SemanticTree>> {
        self.snapshots
            .iter()
            .find(|(r, _)| *r == rev)
            .map(|(_, tree)| Arc::clone(tree))
    }

    /// Deterministic incremental patch from the retained tree snapshot at `rev` to the
    /// current committed tree. Computed lazily from existing snapshots (no per-step
    /// patch is stored on the hot path or in checkpoints); revisions evicted from
    /// `snapshot_history` fail with `validation/invalid` exactly like `observe(Some(rev))`.
    /// For `rev == self.rev()` this returns an empty patch.
    pub fn tree_patch_since(&self, rev: u64) -> Result<TreePatch, UserError> {
        if rev > self.rev {
            return Err(UserError::invalid(format!(
                "since rev {rev} is ahead of current rev {}",
                self.rev
            )));
        }
        if rev == self.rev {
            return Ok(TreePatch::empty(self.last_tree.root.id.clone()));
        }
        let snapshot = self
            .snapshots
            .iter()
            .find(|(r, _)| *r == rev)
            .map(|(_, tree)| tree.as_ref())
            .ok_or_else(|| {
                let cap = self.config.effective_snapshot_cap();
                UserError::invalid(format!(
                    "snapshot for rev {rev} is no longer retained (history keeps at most {cap} revisions)"
                ))
            })?;
        Ok(snapshot.diff_patch(&self.last_tree))
    }

    /// Incremental patch from the immediately previous committed revision to the current
    /// one (empty at rev 0). Equivalent to `tree_patch_since(self.rev().saturating_sub(1))`
    /// for rev > 0; requires the previous snapshot to still be retained (with
    /// `snapshot_history = 0` only `tree_patch_since(self.rev())` is available).
    pub fn last_patch(&self) -> Result<TreePatch, UserError> {
        if self.rev == 0 {
            return Ok(TreePatch::empty(self.last_tree.root.id.clone()));
        }
        self.tree_patch_since(self.rev - 1)
    }

    pub fn tree_json(&self) -> Value {
        self.last_tree.to_json()
    }

    pub fn state(&self) -> Value {
        self.app.state()
    }

    /// Deterministic short hash of the logical state.
    ///
    /// Computed lazily after each commit: log-disabled sessions that never ask for the
    /// hash (and log-position commits when logging is disabled) avoid `App::state()`.
    /// The value is cached until the next committed transition or rollback.
    pub fn state_hash(&self) -> &str {
        self.state_hash
            .get_or_init(|| compute_state_hash(&self.app))
            .as_str()
    }

    pub fn capabilities(&self) -> &[IntentSpec] {
        &self.capabilities
    }

    pub fn log(&self) -> &[LogEntry] {
        &self.log
    }

    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    pub fn set_actor(&mut self, actor: Actor) {
        self.actor = actor;
    }

    fn record_snapshot(&mut self, rev: u64, tree: Arc<SemanticTree>) {
        let cap = self.config.effective_snapshot_cap();
        self.snapshots.push((rev, tree));
        if self.snapshots.len() > cap {
            let excess = self.snapshots.len() - cap;
            self.snapshots.drain(0..excess);
        }
    }

    fn record_log(&mut self, entry: LogEntry) {
        let cap = self.config.log_capacity;
        if cap == 0 {
            return;
        }
        self.log.push(entry);
        if self.log.len() > cap {
            let excess = self.log.len() - cap;
            self.log.drain(0..excess);
        }
    }

    fn log_enabled(&self) -> bool {
        self.config.log_capacity > 0
    }

    fn capture_batch_rollback(&self) -> BatchRollback {
        BatchRollback {
            app: self.app.snapshot(),
            rng: self.rng.clone(),
            timers: self.timers.clone(),
            next_timer_order: self.next_timer_order,
            next_effect_seq: self.next_effect_seq,
        }
    }

    fn restore_batch_rollback(&mut self, rollback: BatchRollback) -> Result<(), UserError> {
        self.app.restore(rollback.app).map_err(|error| {
            UserError::internal(format!(
                "failed to roll back batch state: {}",
                error.message
            ))
        })?;
        self.rng = rollback.rng;
        self.timers = rollback.timers;
        self.next_timer_order = rollback.next_timer_order;
        self.next_effect_seq = rollback.next_effect_seq;
        Ok(())
    }

    fn run_transition<F>(
        &mut self,
        command: CommandRecord,
        undoable_override: Option<bool>,
        f: F,
    ) -> Result<OpReport, UserError>
    where
        F: FnOnce(&mut A, &mut Ctx<'_>) -> Result<trel_core::TransitionOutcome, UserError>,
    {
        let first = self.run_step(command, undoable_override, f)?;
        if first.signals.is_empty() {
            return Ok(first.report);
        }
        let rollback = first
            .rollback
            .ok_or_else(|| UserError::internal("missing signal rollback state"))?;
        let before_tree = Arc::clone(&rollback.last_tree);
        let mut domain_delta = first.domain_delta;
        let result = first.report.result;
        let mut effects = first.report.effects;
        let mut pending: VecDeque<(String, Value)> = first.signals.into_iter().collect();
        let mut hops = 0usize;

        while let Some((name, payload)) = pending.pop_front() {
            if hops >= MAX_SIGNAL_HOPS {
                self.rollback_chain(rollback)?;
                return Err(UserError::new(
                    "runtime/signal-loop",
                    format!("signal feedback exceeded {MAX_SIGNAL_HOPS} hops"),
                )
                .with_details(json!({ "limit": MAX_SIGNAL_HOPS, "signal": name })));
            }
            hops += 1;
            let event_name = name.clone();
            let event_payload = payload.clone();
            let step = match self.run_step(
                CommandRecord::Signal { name, payload },
                Some(false),
                move |app, cx| {
                    app.on_event(
                        HostEvent::Signal {
                            name: event_name,
                            payload: event_payload,
                        },
                        cx,
                    )
                },
            ) {
                Ok(step) => step,
                Err(error) => {
                    self.rollback_chain(rollback)?;
                    return Err(error);
                }
            };
            pending.extend(step.signals);
            effects.extend(step.report.effects);
            // Every handler in the chain contributes its domain delta; arrays append while
            // scalar/object keys are overridden by the later hop (see `merge_domain_deltas`).
            domain_delta = merge_domain_deltas(domain_delta, step.domain_delta);
        }

        let delta = merge_delta(
            shared_tree_diff(&before_tree, &self.last_tree),
            domain_delta,
        );
        Ok(OpReport {
            result,
            delta,
            rev: self.rev,
            effects,
        })
    }

    fn run_step<F>(
        &mut self,
        command: CommandRecord,
        undoable_override: Option<bool>,
        f: F,
    ) -> Result<StepResult, UserError>
    where
        F: FnOnce(&mut A, &mut Ctx<'_>) -> Result<trel_core::TransitionOutcome, UserError>,
    {
        // Full snapshots are only required when:
        // - the app has not opted into atomic transitions (failure rollback), or
        // - a store is attached (a failed persist must roll back), or
        // - an undo frame may be recorded (undoable transition with undo_depth > 0).
        // Non-undoable signals/timers/host events and read-only intents on atomic apps
        // skip `snapshot()` entirely. See `App::transitions_are_atomic`.
        let needs_failure_snapshot = !self.app.transitions_are_atomic() || self.store.is_some();
        let needs_undo_snapshot = match undoable_override {
            Some(false) => false,
            Some(true) | None => self.config.undo_depth > 0,
        };
        let prev_snapshot = if needs_failure_snapshot || needs_undo_snapshot {
            Some(self.app.snapshot())
        } else {
            None
        };
        let prev_rng = self.rng.clone();

        let outcome = {
            let mut ctx = Ctx {
                rng: &mut self.rng,
                now_ms: self.clock_ms,
                actor: self.actor.clone(),
                principal: self.principal.clone(),
            };
            f(&mut self.app, &mut ctx)
        };
        let outcome = match outcome {
            Ok(o) => o,
            Err(e) => {
                // Roll back everything so a failed operation is unobservable. Atomic apps
                // guarantee they did not mutate their state before returning `Err`.
                if let Some(snapshot) = prev_snapshot {
                    let _ = self.app.restore(snapshot);
                }
                self.rng = prev_rng;
                return Err(e);
            }
        };
        let has_signal = outcome
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::Signal { .. }));
        if has_signal && prev_snapshot.is_none() {
            // The atomic contract forbids signal emission when no rollback snapshot was
            // taken; fail before persisting or committing effects.
            self.rng = prev_rng;
            return Err(UserError::internal(
                "atomic transition emitted Effect::Signal without a rollback snapshot",
            ));
        }

        for effect in &outcome.effects {
            if let Effect::Signal { name, .. } = effect {
                if let Err(error) = validate_signal_name(name) {
                    if let Some(snapshot) = prev_snapshot.clone() {
                        let _ = self.app.restore(snapshot);
                    }
                    self.rng = prev_rng;
                    return Err(error);
                }
            }
        }
        // Persist before committing effects/undo/log/rev; on a store failure roll back the
        // in-memory transition (the collection-level store write is atomic).
        if let Err(error) = self.persist_store() {
            if let Some(snapshot) = prev_snapshot.clone() {
                let _ = self.app.restore(snapshot);
            }
            self.rng = prev_rng;
            return Err(error);
        }
        // Keep every handler's domain delta so signal chains can merge all hops, including
        // the final handler that does not emit another signal.
        let domain_delta = outcome.delta.clone();
        let undoable = undoable_override.unwrap_or(outcome.undoable);
        if undoable && self.config.undo_depth > 0 && prev_snapshot.is_none() {
            return Err(UserError::internal(
                "missing undo snapshot for undoable transition",
            ));
        }
        // Timer frames are only needed for undo frames and multi-step signal rollback; keep
        // them off the common hot path when both undo and signal chains are disabled/unused.
        let prev_timers = if has_signal || (undoable && self.config.undo_depth > 0) {
            Some(self.timers.clone())
        } else {
            None
        };
        // Only signal-emitting transitions can need multi-step chain rollback, so the
        // heavier metadata/log snapshots stay off the common hot path.
        let rollback = if has_signal {
            let Some(app_snapshot) = prev_snapshot.clone() else {
                return Err(UserError::internal(
                    "missing signal rollback snapshot for transition",
                ));
            };
            Some(ChainRollback {
                app: app_snapshot,
                rng: prev_rng.clone(),
                timers: prev_timers.clone().unwrap_or_default(),
                next_timer_order: self.next_timer_order,
                next_effect_seq: self.next_effect_seq,
                taint: self.taint.clone(),
                undo_stack: self.undo_stack.clone(),
                redo_stack: self.redo_stack.clone(),
                rev: self.rev,
                clock_ms: self.clock_ms,
                log: self.log.clone(),
                capabilities: self.capabilities.clone(),
                snapshots: self.snapshots.clone(),
                last_tree: Arc::clone(&self.last_tree),
                last_observe_delta: self.last_observe_delta.clone(),
                state_hash: self.state_hash.get().cloned(),
            })
        } else {
            None
        };

        let mut effect_records = Vec::new();
        let mut signals = Vec::new();
        for effect in outcome.effects {
            let id = format!("ef-{}", self.next_effect_seq);
            self.next_effect_seq += 1;
            let status = match &effect {
                Effect::Notify { .. } => "executed",
                Effect::Timer { name, after_ms } => {
                    let order = self.next_timer_order;
                    self.next_timer_order += 1;
                    self.timers.push(TimerEntry {
                        fire_at: self.clock_ms.saturating_add(*after_ms),
                        order,
                        name: name.clone(),
                    });
                    "scheduled"
                }
                Effect::Signal { name, payload } => {
                    signals.push((name.clone(), payload.clone()));
                    "dispatched"
                }
            };
            effect_records.push(EffectRecord {
                id,
                effect,
                status: status.to_string(),
            });
        }

        let command_label = command.label();
        if undoable {
            if self.config.undo_depth > 0 {
                let Some(snapshot) = prev_snapshot else {
                    return Err(UserError::internal(
                        "missing undo snapshot for undoable transition",
                    ));
                };
                self.undo_stack.push(UndoFrame {
                    label: command_label,
                    snapshot,
                    timers: prev_timers.unwrap_or_default(),
                    taint: self.taint.clone(),
                });
                trim_frames(&mut self.undo_stack, self.config.undo_depth);
            }
            // A new undoable operation invalidates the redo branch.
            self.redo_stack.clear();
        }

        self.rev += 1;
        let new_tree = next_shared_view(&self.app, &self.last_tree);
        let tree_delta = shared_tree_diff(&self.last_tree, &new_tree);
        let delta = merge_delta(tree_delta.clone(), outcome.delta);
        self.last_tree = Arc::clone(&new_tree);
        self.last_observe_delta = tree_delta;
        self.record_snapshot(self.rev, new_tree);
        self.state_hash = OnceLock::new();
        if self.log_enabled() {
            let state_hash = self.state_hash().to_string();
            self.record_log(LogEntry {
                seq: self.rev,
                rev: self.rev,
                ts_ms: self.clock_ms,
                actor: self.actor.clone(),
                command,
                result: outcome.result.clone(),
                undoable,
                state_hash,
                effects: effect_records.clone(),
            });
        }

        Ok(StepResult {
            report: OpReport {
                result: outcome.result,
                delta,
                rev: self.rev,
                effects: effect_records,
            },
            domain_delta,
            signals,
            rollback,
        })
    }

    fn capture_rollback(&self) -> ChainRollback {
        ChainRollback {
            app: self.app.snapshot(),
            rng: self.rng.clone(),
            timers: self.timers.clone(),
            next_timer_order: self.next_timer_order,
            next_effect_seq: self.next_effect_seq,
            taint: self.taint.clone(),
            undo_stack: self.undo_stack.clone(),
            redo_stack: self.redo_stack.clone(),
            rev: self.rev,
            clock_ms: self.clock_ms,
            log: self.log.clone(),
            capabilities: self.capabilities.clone(),
            snapshots: self.snapshots.clone(),
            last_tree: Arc::clone(&self.last_tree),
            last_observe_delta: self.last_observe_delta.clone(),
            state_hash: self.state_hash.get().cloned(),
        }
    }

    fn rollback_chain(&mut self, rollback: ChainRollback) -> Result<(), UserError> {
        self.app.restore(rollback.app).map_err(|error| {
            UserError::internal(format!(
                "failed to roll back session state: {}",
                error.message
            ))
        })?;
        self.rng = rollback.rng;
        self.timers = rollback.timers;
        self.next_timer_order = rollback.next_timer_order;
        self.next_effect_seq = rollback.next_effect_seq;
        self.taint = rollback.taint;
        self.undo_stack = rollback.undo_stack;
        self.redo_stack = rollback.redo_stack;
        self.rev = rollback.rev;
        self.clock_ms = rollback.clock_ms;
        self.log = rollback.log;
        self.capabilities = rollback.capabilities;
        self.snapshots = rollback.snapshots;
        self.last_tree = rollback.last_tree;
        self.last_observe_delta = rollback.last_observe_delta;
        self.state_hash = OnceLock::new();
        if let Some(state_hash) = rollback.state_hash {
            let _ = self.state_hash.set(state_hash);
        }
        // Keep a persistent store in sync with the rolled-back in-memory state.
        self.persist_store()
    }

    /// Invoke a capability by name. The caller's principal must hold the capability
    /// required by the intent (`IntentSpec::capability`, defaulting to the intent name);
    /// otherwise a `forbidden` error is returned. Input is validated (and defaulted)
    /// against the intent's JSON schema before the transition runs. Intents whose manifest
    /// declares `confirm = "always"`, or `when_tainted` while the session is tainted, are
    /// rejected with `confirm/required` until the caller passes `confirmed = true` via
    /// [`Session::invoke_confirmed`].
    pub fn invoke(&mut self, intent: &str, input: Value) -> Result<OpReport, UserError> {
        self.invoke_inner(intent, input, Trust::AppData, false)
    }

    /// Like [`Session::invoke`], but marks the call as explicitly confirmed by the caller.
    pub fn invoke_confirmed(
        &mut self,
        intent: &str,
        input: Value,
        confirmed: bool,
    ) -> Result<OpReport, UserError> {
        self.invoke_inner(intent, input, Trust::AppData, confirmed)
    }

    /// Like [`Session::invoke_confirmed`], with the trust level of the caller-supplied
    /// input. Inputs with `Trust::UserContent` or `Trust::AgentOutput` count as taint for
    /// `confirm = "when_tainted"` intents during this call only.
    pub fn invoke_with_trust(
        &mut self,
        intent: &str,
        input: Value,
        trust: Trust,
        confirmed: bool,
    ) -> Result<OpReport, UserError> {
        self.invoke_inner(intent, input, trust, confirmed)
    }

    fn invoke_inner(
        &mut self,
        intent: &str,
        input: Value,
        trust: Trust,
        confirmed: bool,
    ) -> Result<OpReport, UserError> {
        let spec = self
            .capabilities
            .iter()
            .find(|c| c.name == intent)
            .cloned()
            .ok_or_else(|| {
                let available: Vec<String> =
                    self.capabilities.iter().map(|c| c.name.clone()).collect();
                UserError::unknown_intent(intent).with_details(json!({ "available": available }))
            })?;
        let capability = spec.required_capability();
        if !self.principal.has(capability) {
            return Err(UserError::forbidden(format!(
                "principal `{}` lacks capability `{capability}` required by intent `{intent}`",
                self.principal.id()
            ))
            .with_details(json!({
                "intent": intent,
                "capability": capability,
                "principal": self.principal.id(),
            })));
        }
        let needs_confirm = match spec.confirm {
            Confirm::Never => false,
            Confirm::Always => true,
            // Only policy-relevant calls pay for scanning the semantic tree for taint.
            Confirm::WhenTainted => self.is_tainted() || is_tainted_trust(trust),
        };
        if needs_confirm && !confirmed {
            let mut details = Map::new();
            details.insert("intent".into(), json!(intent));
            details.insert("confirm".into(), json!(spec.confirm.as_str()));
            if spec.confirm == Confirm::WhenTainted {
                details.insert("tainted".into(), Value::Bool(true));
                details.insert("taint_sources".into(), json!(self.taint_reasons(trust)));
            }
            return Err(UserError::new(
                "confirm/required",
                format!(
                    "intent `{intent}` requires explicit confirmation (confirm = \"{}\")",
                    spec.confirm.as_str()
                ),
            )
            .with_details(Value::Object(details)));
        }
        let mut input = if input.is_null() { json!({}) } else { input };
        validate_with_defaults(&spec.input_schema, &mut input)?;

        let intent_name = intent.to_string();
        let payload = input.clone();
        let undoable = spec.undoable;
        self.run_transition(
            CommandRecord::Invoke {
                intent: intent_name.clone(),
                input,
            },
            Some(undoable),
            move |app, cx| app.invoke(&intent_name, payload, cx),
        )
    }

    /// Perform a semantic action on a node. The runtime verifies that the node exists, lists
    /// the action and is enabled before delegating to the app.
    pub fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
    ) -> Result<OpReport, UserError> {
        let (allowed, enabled) = {
            let found = self
                .last_tree
                .find(node)
                .ok_or_else(|| UserError::unknown_node(node))?;
            (found.actions.clone(), found.state.enabled)
        };
        if !allowed.contains(&action) {
            return Err(UserError::action_not_allowed(node, action, &allowed));
        }
        if !enabled {
            return Err(UserError::node_disabled(node));
        }
        if action.needs_arg() && arg.is_none() {
            return Err(UserError::missing_arg(node, action));
        }
        let node_owned = node.to_string();
        let arg_owned = arg.map(|s| s.to_string());
        let command = CommandRecord::Act {
            node: node_owned.clone(),
            action: action.as_str().to_string(),
            arg: arg_owned.clone(),
        };
        self.run_transition(command, None, move |app, cx| {
            app.act(&node_owned, action, arg_owned.as_deref(), cx)
        })
    }

    /// Advances the virtual clock to the next pending timers until the session is idle.
    /// Waiting is atomic: if a timer handler fails, a signal chain loops or the cascade
    /// exceeds 1000 steps, the clock, timer queue, app state, revisions, log and undo/redo
    /// stacks are restored to their pre-`wait` values and the original error is returned.
    pub fn wait(&mut self) -> Result<WaitReport, UserError> {
        if self.timers.is_empty() {
            return Ok(WaitReport {
                advanced_ms: 0,
                steps: 0,
                rev: self.rev,
                effects: Vec::new(),
            });
        }
        let rollback = self.capture_rollback();
        let result = (|| -> Result<WaitReport, UserError> {
            let start = self.clock_ms;
            let mut steps: u32 = 0;
            let mut effects = Vec::new();
            while let Some(timer) = self.timers.pop() {
                if steps >= 1000 {
                    return Err(UserError::new(
                        "runtime/timer-loop",
                        "timer cascade exceeded 1000 steps",
                    ));
                }
                if timer.fire_at > self.clock_ms {
                    self.clock_ms = timer.fire_at;
                }
                let name = timer.name.clone();
                let report = self.run_transition(
                    CommandRecord::Timer { name: name.clone() },
                    Some(false),
                    move |app, cx| app.on_event(HostEvent::TimerFired { name }, cx),
                )?;
                effects.extend(report.effects);
                steps += 1;
            }
            Ok(WaitReport {
                advanced_ms: self.clock_ms - start,
                steps,
                rev: self.rev,
                effects,
            })
        })();
        match result {
            Ok(report) => Ok(report),
            Err(error) => match self.rollback_chain(rollback) {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(UserError::internal(format!(
                    "{}; original wait error: {}",
                    rollback_error.message, error.message
                ))
                .with_details(json!({
                    "rollback": rollback_error.message,
                    "original": error.message,
                }))),
            },
        }
    }

    /// Injects a host signal into the session as a [`HostEvent::Signal`] transition.
    /// Signal transitions are deterministic, logged with `CommandRecord::Signal` and are not
    /// undoable. Invalid names fail with `input/invalid`.
    pub fn signal(&mut self, name: &str, payload: Value) -> Result<OpReport, UserError> {
        validate_signal_name(name)?;
        let event_name = name.to_string();
        let event_payload = payload.clone();
        self.run_transition(
            CommandRecord::Signal {
                name: event_name.clone(),
                payload,
            },
            Some(false),
            move |app, cx| {
                app.on_event(
                    HostEvent::Signal {
                        name: event_name,
                        payload: event_payload,
                    },
                    cx,
                )
            },
        )
    }

    /// Ingests a structured drag lifecycle event (`start`/`over`/`drop`/`cancel`).
    ///
    /// The payload keeps the closed [`Action`] enum untouched while carrying source
    /// and target node ids, indices, columns, coordinates and the compatible string
    /// payload. The runtime verifies that the source node exists, is enabled and lists
    /// [`Action::Drag`], validates finite coordinates and (when present) that the
    /// target node exists before dispatching [`HostEvent::Drag`] to [`App::on_event`].
    /// Drag events are deterministic, non-undoable (they preserve the redo stack) and
    /// logged as `CommandRecord::HostEvent` with the usual one-revision commit.
    pub fn act_drag(
        &mut self,
        phase: DragPhase,
        payload: DragPayload,
    ) -> Result<OpReport, UserError> {
        payload.validate().map_err(host_input_error)?;
        let source = self
            .last_tree
            .find(&payload.source_id)
            .ok_or_else(|| UserError::unknown_node(&payload.source_id))?;
        if !source.actions.contains(&Action::Drag) {
            return Err(UserError::action_not_allowed(
                &payload.source_id,
                Action::Drag,
                &source.actions,
            ));
        }
        if !source.state.enabled {
            return Err(UserError::node_disabled(&payload.source_id));
        }
        if let Some(target_id) = &payload.target_id {
            if self.last_tree.find(target_id).is_none() {
                return Err(UserError::unknown_node(target_id));
            }
        }
        let event = HostEvent::Drag { phase, payload };
        let handler_event = event.clone();
        self.run_transition(
            CommandRecord::HostEvent { event },
            Some(false),
            move |app, cx| app.on_event(handler_event, cx),
        )
    }

    /// Convenience wrapper for a completed structured drop.
    pub fn drag_drop(&mut self, payload: DragPayload) -> Result<OpReport, UserError> {
        self.act_drag(DragPhase::Drop, payload)
    }

    /// Ingests a host window lifecycle event (focus, blur, resize, move, close request,
    /// scale factor change, ...) through [`HostEvent::Window`] and [`App::on_event`].
    /// Events are validated, deterministic, non-undoable and logged as
    /// `CommandRecord::HostEvent`.
    pub fn window_event(&mut self, window: WindowEvent) -> Result<OpReport, UserError> {
        window.validate().map_err(host_input_error)?;
        let event = HostEvent::Window { window };
        let handler_event = event.clone();
        self.run_transition(
            CommandRecord::HostEvent { event },
            Some(false),
            move |app, cx| app.on_event(handler_event, cx),
        )
    }

    /// Ingests an IME text composition update (`start`/`update`/`commit`/`cancel`)
    /// for a semantic node through [`HostEvent::TextComposition`] and
    /// [`App::on_event`]. The target node must exist and be enabled; composition
    /// events are deterministic, non-undoable and logged as `CommandRecord::HostEvent`.
    pub fn text_composition(
        &mut self,
        composition: TextCompositionEvent,
    ) -> Result<OpReport, UserError> {
        composition.validate().map_err(host_input_error)?;
        let node = self
            .last_tree
            .find(&composition.node)
            .ok_or_else(|| UserError::unknown_node(&composition.node))?;
        if !node.state.enabled {
            return Err(UserError::node_disabled(&composition.node));
        }
        let event = HostEvent::TextComposition { composition };
        let handler_event = event.clone();
        self.run_transition(
            CommandRecord::HostEvent { event },
            Some(false),
            move |app, cx| app.on_event(handler_event, cx),
        )
    }

    /// Generic host event entry. Signals delegate to [`Session::signal`] (keeping
    /// their existing log shape); drag/window/composition events delegate to their
    /// validated dedicated methods. Timer events are owned by [`Session::wait`] and
    /// are rejected here with `input/invalid`.
    pub fn host_event(&mut self, event: HostEvent) -> Result<OpReport, UserError> {
        match event {
            HostEvent::Signal { name, payload } => self.signal(&name, payload),
            HostEvent::TimerFired { .. } => Err(UserError::invalid_input(
                "timer_fired events are delivered by wait()",
            )
            .with_field("event")),
            HostEvent::Drag { phase, payload } => self.act_drag(phase, payload),
            HostEvent::Window { window } => self.window_event(window),
            HostEvent::TextComposition { composition } => self.text_composition(composition),
        }
    }

    /// Applies a bounded batch of external host signals as one atomic revision commit.
    ///
    /// Events are delivered in order as [`HostEvent::Signal`] transitions. Unlike calling
    /// [`Session::signal`] once per event, the whole batch shares a single revision bump,
    /// one `view()` call, one tree diff/snapshot, one state hash and (when the log is
    /// enabled) one `CommandRecord::SignalBatch` log entry with result
    /// `{"applied": <count>}`. Feedback signals emitted by handlers are still delivered in
    /// order before the next explicit event; the total number of feedback deliveries across
    /// the batch is capped at [`MAX_SIGNAL_HOPS`] (the handler for each explicit event is
    /// not counted), exceeding it fails with `runtime/signal-loop`.
    ///
    /// Empty batches, batches over [`MAX_SIGNAL_BATCH`] events and invalid signal names
    /// fail with `input/invalid` before any state is touched. Any handler error, invalid
    /// emitted signal or signal loop rolls the entire batch back atomically: app state,
    /// RNG, timers, effect/timer counters, revision, tree, snapshots, log, state hash and
    /// undo/redo stacks are restored to their pre-call values. Batches are never undoable
    /// (like single signals) and do not clear the redo stack. The returned delta merges all
    /// handlers' domain deltas with the same rules as signal chains (object deltas only,
    /// same-name arrays append in order, later scalars/objects win, reserved
    /// `added`/`removed`/`changed` keys are ignored) and merges the final tree diff with
    /// reserved tree keys protected.
    pub fn signal_batch(
        &mut self,
        events: impl IntoIterator<Item = SignalEvent>,
    ) -> Result<OpReport, UserError> {
        let events: Vec<SignalEvent> = events.into_iter().collect();
        validate_signal_batch(&events)?;
        let rollback = self.capture_batch_rollback();
        let result = (|| -> Result<OpReport, UserError> {
            let mut domain_delta: Option<Value> = None;
            let mut effect_records: Vec<EffectRecord> = Vec::new();
            let mut feedback_hops = 0usize;
            for event in &events {
                let mut pending: VecDeque<SignalEvent> = VecDeque::new();
                pending.push_back(event.clone());
                let mut first = true;
                while let Some(signal) = pending.pop_front() {
                    if !first {
                        if feedback_hops >= MAX_SIGNAL_HOPS {
                            return Err(UserError::new(
                                "runtime/signal-loop",
                                format!("signal feedback exceeded {MAX_SIGNAL_HOPS} hops"),
                            )
                            .with_details(json!({
                                "limit": MAX_SIGNAL_HOPS,
                                "signal": signal.name,
                            })));
                        }
                        feedback_hops += 1;
                    }
                    first = false;
                    let outcome = {
                        let mut ctx = Ctx {
                            rng: &mut self.rng,
                            now_ms: self.clock_ms,
                            actor: self.actor.clone(),
                            principal: self.principal.clone(),
                        };
                        self.app.on_event(
                            HostEvent::Signal {
                                name: signal.name,
                                payload: signal.payload,
                            },
                            &mut ctx,
                        )?
                    };
                    for effect in &outcome.effects {
                        if let Effect::Signal { name, .. } = effect {
                            validate_signal_name(name)?;
                        }
                    }
                    domain_delta = merge_domain_deltas(domain_delta, outcome.delta);
                    let mut emitted: Vec<SignalEvent> = Vec::new();
                    for effect in outcome.effects {
                        let id = format!("ef-{}", self.next_effect_seq);
                        self.next_effect_seq += 1;
                        let status = match &effect {
                            Effect::Notify { .. } => "executed",
                            Effect::Timer { name, after_ms } => {
                                let order = self.next_timer_order;
                                self.next_timer_order += 1;
                                self.timers.push(TimerEntry {
                                    fire_at: self.clock_ms.saturating_add(*after_ms),
                                    order,
                                    name: name.clone(),
                                });
                                "scheduled"
                            }
                            Effect::Signal { name, payload } => {
                                emitted.push(SignalEvent::new(name.clone(), payload.clone()));
                                "dispatched"
                            }
                        };
                        effect_records.push(EffectRecord {
                            id,
                            effect,
                            status: status.to_string(),
                        });
                    }
                    pending.extend(emitted);
                }
            }

            self.persist_store()?;
            let new_tree = next_shared_view(&self.app, &self.last_tree);
            let tree_delta = shared_tree_diff(&self.last_tree, &new_tree);
            let delta = merge_delta(tree_delta.clone(), domain_delta);
            self.rev += 1;
            self.last_tree = Arc::clone(&new_tree);
            self.last_observe_delta = tree_delta;
            self.record_snapshot(self.rev, new_tree);
            self.state_hash = OnceLock::new();
            let result = json!({ "applied": events.len() });
            if self.log_enabled() {
                let state_hash = self.state_hash().to_string();
                self.record_log(LogEntry {
                    seq: self.rev,
                    rev: self.rev,
                    ts_ms: self.clock_ms,
                    actor: self.actor.clone(),
                    command: CommandRecord::SignalBatch {
                        events: events.clone(),
                    },
                    result: result.clone(),
                    undoable: false,
                    state_hash,
                    effects: effect_records.clone(),
                });
            }
            Ok(OpReport {
                result,
                delta,
                rev: self.rev,
                effects: effect_records,
            })
        })();
        match result {
            Ok(report) => Ok(report),
            Err(error) => match self.restore_batch_rollback(rollback) {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(UserError::internal(format!(
                    "{}; original batch error: {}",
                    rollback_error.message, error.message
                ))
                .with_details(json!({
                    "rollback": rollback_error.message,
                    "original": error.message,
                }))),
            },
        }
    }

    /// Reverts the most recent undoable operation. Undo is not itself undoable.
    pub fn undo(&mut self) -> Result<OpReport, UserError> {
        let Some(frame) = self.undo_stack.pop() else {
            return Err(UserError::new("undo/empty", "nothing to undo"));
        };
        let redo_frame = UndoFrame {
            label: frame.label.clone(),
            snapshot: self.app.snapshot(),
            timers: self.timers.clone(),
            taint: self.taint.clone(),
        };
        self.app.restore(frame.snapshot.clone())?;
        self.timers = frame.timers.clone();
        self.taint = frame.taint.clone();
        if let Err(error) = self.persist_store() {
            let _ = self.app.restore(redo_frame.snapshot.clone());
            self.timers = redo_frame.timers.clone();
            self.taint = redo_frame.taint.clone();
            self.undo_stack.push(frame);
            return Err(error);
        }
        if self.config.undo_depth > 0 {
            self.redo_stack.push(redo_frame);
            trim_frames(&mut self.redo_stack, self.config.undo_depth);
        }
        self.rev += 1;
        let new_tree = next_shared_view(&self.app, &self.last_tree);
        let tree_delta = shared_tree_diff(&self.last_tree, &new_tree);
        let delta = merge_delta(tree_delta.clone(), None);
        self.last_tree = Arc::clone(&new_tree);
        self.last_observe_delta = tree_delta;
        self.record_snapshot(self.rev, new_tree);
        self.state_hash = OnceLock::new();
        let result = json!({ "undone": frame.label });
        if self.log_enabled() {
            let state_hash = self.state_hash().to_string();
            self.record_log(LogEntry {
                seq: self.rev,
                rev: self.rev,
                ts_ms: self.clock_ms,
                actor: self.actor.clone(),
                command: CommandRecord::Undo {
                    label: frame.label.clone(),
                },
                result: result.clone(),
                undoable: false,
                state_hash,
                effects: Vec::new(),
            });
        }
        Ok(OpReport {
            result,
            delta,
            rev: self.rev,
            effects: Vec::new(),
        })
    }

    /// Re-applies the most recently undone operation. Redo is not itself undoable or redoable
    /// and only exists until a new undoable operation clears the redo stack.
    pub fn redo(&mut self) -> Result<OpReport, UserError> {
        let Some(frame) = self.redo_stack.pop() else {
            return Err(UserError::new("redo/empty", "nothing to redo"));
        };
        let undo_frame = UndoFrame {
            label: frame.label.clone(),
            snapshot: self.app.snapshot(),
            timers: self.timers.clone(),
            taint: self.taint.clone(),
        };
        self.app.restore(frame.snapshot.clone())?;
        self.timers = frame.timers.clone();
        self.taint = frame.taint.clone();
        if let Err(error) = self.persist_store() {
            let _ = self.app.restore(undo_frame.snapshot.clone());
            self.timers = undo_frame.timers.clone();
            self.taint = undo_frame.taint.clone();
            self.redo_stack.push(frame);
            return Err(error);
        }
        if self.config.undo_depth > 0 {
            self.undo_stack.push(undo_frame);
            trim_frames(&mut self.undo_stack, self.config.undo_depth);
        }
        self.rev += 1;
        let new_tree = next_shared_view(&self.app, &self.last_tree);
        let tree_delta = shared_tree_diff(&self.last_tree, &new_tree);
        let delta = merge_delta(tree_delta.clone(), None);
        self.last_tree = Arc::clone(&new_tree);
        self.last_observe_delta = tree_delta;
        self.record_snapshot(self.rev, new_tree);
        self.state_hash = OnceLock::new();
        let result = json!({ "redone": frame.label });
        if self.log_enabled() {
            let state_hash = self.state_hash().to_string();
            self.record_log(LogEntry {
                seq: self.rev,
                rev: self.rev,
                ts_ms: self.clock_ms,
                actor: self.actor.clone(),
                command: CommandRecord::Redo {
                    label: frame.label.clone(),
                },
                result: result.clone(),
                undoable: false,
                state_hash,
                effects: Vec::new(),
            });
        }
        Ok(OpReport {
            result,
            delta,
            rev: self.rev,
            effects: Vec::new(),
        })
    }

    /// Delta since a given rev (or since the previous transition when omitted).
    pub fn observe(&self, since: Option<u64>) -> Result<Value, UserError> {
        if let Some(since) = since {
            if since > self.rev {
                return Err(UserError::invalid(format!(
                    "since rev {since} is ahead of current rev {}",
                    self.rev
                )));
            }
            if since == self.rev {
                return Ok(observe_json(
                    json!({ "added": [], "removed": [], "changed": [] }),
                    self.rev,
                ));
            }
            let snapshot = self
                .snapshots
                .iter()
                .find(|(rev, _)| *rev == since)
                .map(|(_, tree)| tree.as_ref())
                .ok_or_else(|| {
                    let cap = self.config.effective_snapshot_cap();
                    UserError::invalid(format!(
                        "snapshot for rev {since} is no longer retained (history keeps at most {cap} revisions)"
                    ))
                })?;
            return Ok(observe_json(tree_diff(snapshot, &self.last_tree), self.rev));
        }
        Ok(observe_json(self.last_observe_delta.clone(), self.rev))
    }

    /// Compact summary, optionally trimmed to a rough token budget.
    pub fn describe(&self, budget: Option<usize>) -> Value {
        let desc = self.app.describe();
        let screen = desc.get("screen").cloned().unwrap_or(Value::Null);
        let state = desc.get("state").cloned().unwrap_or_else(|| json!({}));
        let intents: Vec<String> = self.capabilities.iter().map(|c| c.name.clone()).collect();

        let mut map = Map::new();
        map.insert("app".into(), json!(self.app.name()));
        map.insert("screen".into(), screen);
        map.insert("rev".into(), json!(self.rev));
        map.insert("intents".into(), json!(intents));
        map.insert("state".into(), state);
        if let Some(budget) = budget {
            trim_describe(&mut map, budget);
        }
        Value::Object(map)
    }

    /// Filtered, budgeted, pre-order flattened semantic tree.
    pub fn query_tree(&self, q: &TreeQuery) -> Result<Value, UserError> {
        if let Some(role) = &q.role {
            if Role::parse(role).is_none() {
                let allowed: Vec<&str> = Role::ALL.iter().map(|r| r.as_str()).collect();
                return Err(UserError::invalid_input(format!("unknown role `{role}`"))
                    .with_field("role")
                    .with_details(json!({ "allowed": allowed })));
            }
        }
        let label_filter = q.label.as_ref().map(|s| s.to_lowercase());
        let flat = self.last_tree.flatten();
        let filtered: Vec<(&Node, usize)> = flat
            .into_iter()
            .filter(|(node, depth)| {
                if let Some(max) = q.depth {
                    if *depth > max {
                        return false;
                    }
                }
                if let Some(role) = &q.role {
                    if node.role.as_str() != role {
                        return false;
                    }
                }
                if let Some(label) = &label_filter {
                    if !node.label.to_lowercase().contains(label) {
                        return false;
                    }
                }
                true
            })
            .collect();
        let total = filtered.len();
        let start = q.cursor.unwrap_or(0);
        let budget = q.budget.unwrap_or(4000);
        let max_nodes = 200usize;
        let mut nodes = Vec::new();
        let mut used = 0usize;
        let mut truncated = false;
        let mut next_cursor: Option<String> = None;

        for (index, (node, depth)) in filtered.into_iter().enumerate().skip(start) {
            let value = self.last_tree.flat_json(node, depth);
            let cost = estimate_tokens(&value);
            if nodes.len() >= max_nodes || (!nodes.is_empty() && used + cost > budget) {
                truncated = true;
                next_cursor = Some(index.to_string());
                break;
            }
            used += cost;
            nodes.push(value);
        }

        let mut out = Map::new();
        out.insert("rev".into(), json!(self.rev));
        out.insert("total".into(), json!(total));
        out.insert("nodes".into(), Value::Array(nodes));
        out.insert("truncated".into(), json!(truncated));
        if let Some(cursor) = next_cursor {
            out.insert("cursor".into(), json!(cursor));
        }
        Ok(Value::Object(out))
    }

    pub fn expect_state(&self, query: &str) -> Result<(), UserError> {
        let holds = query::evaluate(&self.app.state(), query)?;
        if holds {
            Ok(())
        } else {
            Err(
                UserError::expect_failed(format!("expected `{query}` to be true"))
                    .with_details(json!({ "query": query, "rev": self.rev })),
            )
        }
    }

    pub fn expect_node(&self, id: &str, check: &NodeCheck) -> Result<(), UserError> {
        let node = self
            .last_tree
            .find(id)
            .ok_or_else(|| UserError::unknown_node(id))?;
        let fail = |field: &str, expected: String, actual: Value| {
            UserError::expect_failed(format!(
                "node `{id}` field `{field}`: expected {expected}, got {actual}"
            ))
            .with_details(json!({
                "node": id,
                "field": field,
                "expected": expected,
                "actual": actual,
            }))
        };
        if let Some(role) = &check.role {
            if node.role.as_str() != role {
                return Err(fail("role", format!("`{role}`"), json!(node.role.as_str())));
            }
        }
        if let Some(label) = &check.label {
            if &node.label != label {
                return Err(fail("label", format!("`{label}`"), json!(node.label)));
            }
        }
        if let Some(value) = &check.value {
            let actual = node.value.clone().unwrap_or_default();
            if &actual != value {
                return Err(fail("value", format!("`{value}`"), json!(actual)));
            }
        }
        if let Some(enabled) = check.enabled {
            if node.state.enabled != enabled {
                return Err(fail(
                    "enabled",
                    enabled.to_string(),
                    json!(node.state.enabled),
                ));
            }
        }
        if let Some(checked) = check.checked {
            if node.state.checked != Some(checked) {
                return Err(fail(
                    "checked",
                    checked.to_string(),
                    json!(node.state.checked),
                ));
            }
        }
        if let Some(selected) = check.selected {
            if node.state.selected != selected {
                return Err(fail(
                    "selected",
                    selected.to_string(),
                    json!(node.state.selected),
                ));
            }
        }
        if let Some(action) = &check.action {
            let allowed = node.actions_str();
            if !allowed.iter().any(|a| a == action) {
                return Err(fail("action", format!("`{action}`"), json!(allowed)));
            }
        }
        Ok(())
    }

    pub fn trace(&self, last: Option<usize>) -> Vec<LogEntry> {
        match last {
            Some(n) if n < self.log.len() => self.log[self.log.len() - n..].to_vec(),
            _ => self.log.clone(),
        }
    }

    /// Semantic tree snapshot at an earlier revision (for tests and debugging). Only
    /// revisions retained under `SessionConfig::snapshot_history` are available; the
    /// current revision is always present.
    pub fn tree_at(&self, rev: u64) -> Option<&SemanticTree> {
        self.snapshots
            .iter()
            .find(|(r, _)| *r == rev)
            .map(|(_, t)| t.as_ref())
    }

    /// Exports the full deterministic session state, including retained semantic-tree
    /// history, timers, undo/redo frames, taint, RNG state, principal and log.
    pub fn export_checkpoint(&self) -> SessionCheckpoint {
        self.build_checkpoint(true)
    }

    /// Exports a compact checkpoint without older semantic-tree snapshots. Restoring it
    /// preserves all future behavior; only `observe --since` queries for revisions older
    /// than the checkpoint revision are no longer available.
    pub fn export_checkpoint_compact(&self) -> SessionCheckpoint {
        self.build_checkpoint(false)
    }

    fn build_checkpoint(&self, include_history: bool) -> SessionCheckpoint {
        let snapshots = if include_history {
            self.snapshots
                .iter()
                .map(|(rev, tree)| CheckpointSnapshot {
                    rev: *rev,
                    tree: (**tree).clone(),
                })
                .collect()
        } else {
            vec![CheckpointSnapshot {
                rev: self.rev,
                tree: (*self.last_tree).clone(),
            }]
        };
        SessionCheckpoint {
            version: SESSION_CHECKPOINT_VERSION,
            seed: self.seed,
            rng: self.rng.clone(),
            actor: self.actor.clone(),
            principal: self.principal.clone(),
            app: self.app.snapshot(),
            rev: self.rev,
            clock_ms: self.clock_ms,
            log: self.log.clone(),
            next_effect_seq: self.next_effect_seq,
            next_timer_order: self.next_timer_order,
            timers: sorted_timers(&self.timers),
            undo_stack: self.undo_stack.iter().map(frame_to_checkpoint).collect(),
            redo_stack: self.redo_stack.iter().map(frame_to_checkpoint).collect(),
            taint: self.taint.clone(),
            capabilities: self.capabilities.clone(),
            snapshots,
            state_hash: self.state_hash().to_string(),
            config: self.config.clone(),
        }
    }

    /// Restores a checkpoint over this session. Validation is atomic: on error the session
    /// is left unchanged.
    ///
    /// Identity is bound to the receiving session: the checkpoint's `actor` and `principal`
    /// are ignored and the session's current actor/principal are preserved, so restoring a
    /// checkpoint exported by a more privileged principal never elevates this session.
    /// Explicit taint already present on this session is merged with the checkpoint's taint
    /// (and with every restored undo/redo frame's taint), so restore can never clear taint.
    /// Log, timer, snapshot, undo/redo frame shapes are validated, and every undo/redo frame
    /// snapshot must be restorable by the application before any state is committed.
    pub fn restore_checkpoint(&mut self, checkpoint: SessionCheckpoint) -> Result<(), UserError> {
        if checkpoint.version != SESSION_CHECKPOINT_VERSION {
            return Err(UserError::new(
                "checkpoint/version",
                format!(
                    "unsupported checkpoint version {} (expected {})",
                    checkpoint.version, SESSION_CHECKPOINT_VERSION
                ),
            )
            .with_details(json!({
                "expected": SESSION_CHECKPOINT_VERSION,
                "actual": checkpoint.version,
            })));
        }
        validate_checkpoint_shape(&checkpoint)?;

        let existing_taint = self.taint.clone();
        let prev_app = self.app.snapshot();
        let validated = (|| -> Result<(String, Vec<IntentSpec>, Arc<SemanticTree>), UserError> {
            self.app.restore(checkpoint.app.clone()).map_err(|error| {
                UserError::new(
                    "checkpoint/invalid",
                    format!(
                        "application rejected checkpoint snapshot: {}",
                        error.message
                    ),
                )
            })?;
            let hash = compute_state_hash(&self.app);
            if hash != checkpoint.state_hash {
                return Err(UserError::new(
                    "checkpoint/invalid",
                    "checkpoint state hash does not match the restored application state",
                )
                .with_details(json!({
                    "expected": checkpoint.state_hash,
                    "actual": hash,
                })));
            }
            let capabilities = self.app.capabilities();
            if capabilities != checkpoint.capabilities {
                return Err(UserError::new(
                    "checkpoint/invalid",
                    "checkpoint capabilities do not match the application",
                ));
            }
            // Undo/redo frames may only carry snapshots this application can restore.
            for frame in checkpoint
                .undo_stack
                .iter()
                .chain(checkpoint.redo_stack.iter())
            {
                self.app.restore(frame.snapshot.clone()).map_err(|error| {
                    UserError::new(
                        "checkpoint/invalid",
                        format!(
                            "application rejected checkpoint undo/redo snapshot: {}",
                            error.message
                        ),
                    )
                })?;
            }
            // Restore the checkpoint snapshot again after probing undo/redo frames.
            self.app.restore(checkpoint.app.clone()).map_err(|error| {
                UserError::new(
                    "checkpoint/invalid",
                    format!(
                        "application rejected checkpoint snapshot: {}",
                        error.message
                    ),
                )
            })?;
            let final_hash = compute_state_hash(&self.app);
            if final_hash != checkpoint.state_hash {
                return Err(UserError::new(
                    "checkpoint/invalid",
                    "checkpoint state hash does not match the restored application state",
                )
                .with_details(json!({
                    "expected": checkpoint.state_hash,
                    "actual": final_hash,
                })));
            }
            // Checkpoint validation always compares against the full view contract; an
            // app's incremental `view_patch` may assume a previous tree from its own
            // timeline and this restore can originate from another session.
            let tree = shared_view(&self.app);
            let stored_tree = &checkpoint
                .snapshots
                .last()
                .ok_or_else(|| {
                    UserError::new("checkpoint/invalid", "checkpoint has no semantic tree")
                })?
                .tree;
            if stored_tree != tree.as_ref() {
                return Err(UserError::new(
                    "checkpoint/invalid",
                    "checkpoint semantic tree does not match the restored application view",
                ));
            }
            // Persist the validated checkpoint state to any attached store before committing
            // the session fields; a store failure rolls the app back in the caller branch.
            self.persist_store()?;
            Ok((final_hash, capabilities, tree))
        })();
        let (state_hash, capabilities, tree) = match validated {
            Ok(validated) => validated,
            Err(error) => {
                let _ = self.app.restore(prev_app);
                return Err(error);
            }
        };

        let SessionCheckpoint {
            version: _,
            seed,
            rng,
            actor: _checkpoint_actor,
            principal: _checkpoint_principal,
            app: _,
            rev,
            clock_ms,
            log,
            next_effect_seq,
            next_timer_order,
            timers,
            undo_stack,
            redo_stack,
            taint,
            capabilities: _,
            snapshots,
            state_hash: _,
            config: _checkpoint_config,
        } = checkpoint;
        // `self.actor`, `self.principal` and `self.config` are intentionally preserved.
        // The checkpoint's own limits were already validated against its contents; the
        // receiving session now trims retained history to its configured bounds.
        let last_observe_delta = if snapshots.len() >= 2 {
            tree_diff(
                &snapshots[snapshots.len() - 2].tree,
                &snapshots[snapshots.len() - 1].tree,
            )
        } else {
            empty_tree_delta()
        };
        let mut restored_snapshots: Vec<(u64, Arc<SemanticTree>)> = snapshots
            .into_iter()
            .map(|snapshot| (snapshot.rev, Arc::new(snapshot.tree)))
            .collect();
        let snapshot_cap = self.config.effective_snapshot_cap();
        if restored_snapshots.len() > snapshot_cap {
            let excess = restored_snapshots.len() - snapshot_cap;
            restored_snapshots.drain(0..excess);
        }
        let log_cap = self.config.log_capacity;
        let log = if log.len() > log_cap {
            log[log.len() - log_cap..].to_vec()
        } else {
            log
        };
        self.seed = seed;
        self.rng = rng;
        self.rev = rev;
        self.clock_ms = clock_ms;
        self.log = log;
        self.next_effect_seq = next_effect_seq;
        self.next_timer_order = next_timer_order;
        self.timers = timers_to_heap(timers);
        let merge_frame_taint = |frame: CheckpointFrame| {
            let mut frame = frame_from_checkpoint(frame);
            frame.taint = merge_taints(&existing_taint, &frame.taint);
            frame
        };
        self.undo_stack = undo_stack.into_iter().map(merge_frame_taint).collect();
        trim_frames(&mut self.undo_stack, self.config.undo_depth);
        self.redo_stack = redo_stack.into_iter().map(merge_frame_taint).collect();
        trim_frames(&mut self.redo_stack, self.config.undo_depth);
        self.taint = merge_taints(&existing_taint, &taint);
        self.capabilities = capabilities;
        self.snapshots = restored_snapshots;
        self.last_tree = tree;
        self.last_observe_delta = last_observe_delta;
        self.state_hash = OnceLock::new();
        let _ = self.state_hash.set(state_hash);
        Ok(())
    }

    /// Builds a new session of `A` from a checkpoint using the safe-default identity:
    /// [`Actor::agent`] with a `checkpoint` principal that holds no capabilities. The
    /// checkpoint's declared actor/principal are ignored, so an untrusted checkpoint file
    /// cannot grant capabilities. Use [`Session::from_checkpoint_with_principal`] or
    /// [`Session::from_checkpoint_as`] when the caller wants a specific identity that
    /// matches the checkpoint. `init` only constructs the application value before the
    /// checkpoint's app snapshot is restored over it.
    pub fn from_checkpoint(
        checkpoint: SessionCheckpoint,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        Self::from_checkpoint_with_principal(
            checkpoint,
            Actor::agent(),
            Principal::new("checkpoint", Vec::<String>::new()),
            init,
        )
    }

    /// Builds a new session from a checkpoint with an explicit actor and principal. The
    /// checkpoint's declared actor/principal are ignored; `actor` and `principal` become the
    /// restored session's identity.
    pub fn from_checkpoint_with_principal(
        checkpoint: SessionCheckpoint,
        actor: Actor,
        principal: Principal,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        Self::from_checkpoint_with_principal_and_config(
            checkpoint,
            actor,
            principal,
            SessionConfig::default(),
            init,
        )
    }

    /// Builds a new session from a checkpoint with an explicit actor, principal and
    /// [`SessionConfig`]. The checkpoint is validated against its own declared limits and
    /// the global ceilings, then the new session applies `config` and trims retained
    /// history (snapshots, log, undo/redo frames) to those bounds.
    pub fn from_checkpoint_with_principal_and_config(
        checkpoint: SessionCheckpoint,
        actor: Actor,
        principal: Principal,
        config: SessionConfig,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        let seed = checkpoint.seed;
        let mut session =
            Self::launch_with_principal_and_config(seed, actor, principal, config, init);
        session.restore_checkpoint(checkpoint)?;
        Ok(session)
    }

    /// Builds a new session from a checkpoint with an explicit actor and the default admin
    /// principal (mirrors [`Session::launch_as`]). The checkpoint's declared identity is
    /// ignored; prefer [`Session::from_checkpoint_with_principal`] for restricted identities.
    pub fn from_checkpoint_as(
        checkpoint: SessionCheckpoint,
        actor: Actor,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        Self::from_checkpoint_with_principal(checkpoint, actor, Principal::admin(), init)
    }

    /// Saves the full checkpoint as pretty-printed JSON.
    pub fn save_checkpoint(&self, path: impl AsRef<Path>) -> Result<(), UserError> {
        self.save_checkpoint_with(path.as_ref(), true)
    }

    /// Saves a compact checkpoint (no older tree history) as pretty-printed JSON.
    pub fn save_checkpoint_compact(&self, path: impl AsRef<Path>) -> Result<(), UserError> {
        self.save_checkpoint_with(path.as_ref(), false)
    }

    fn save_checkpoint_with(&self, path: &Path, include_history: bool) -> Result<(), UserError> {
        let checkpoint = self.build_checkpoint(include_history);
        let text = serde_json::to_string_pretty(&checkpoint).map_err(|error| {
            UserError::new(
                "checkpoint/io",
                format!("cannot serialize checkpoint: {error}"),
            )
        })?;
        std::fs::write(path, text).map_err(|error| {
            UserError::new(
                "checkpoint/io",
                format!("cannot write checkpoint {}: {error}", path.display()),
            )
        })
    }

    /// Loads a checkpoint JSON file and restores it onto a new session using the same
    /// safe-default identity as [`Session::from_checkpoint`] (agent actor, capability-less
    /// `checkpoint` principal; the file's declared identity is ignored). Prefer
    /// [`Session::from_checkpoint_file_with_principal`] or
    /// [`Session::from_checkpoint_file_as`] for an explicit caller identity.
    pub fn from_checkpoint_file(
        path: impl AsRef<Path>,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        let checkpoint = load_checkpoint(path)?;
        Self::from_checkpoint(checkpoint, init)
    }

    /// Loads a checkpoint JSON file and restores it onto a new session with an explicit
    /// actor and principal (the file's declared identity is ignored).
    pub fn from_checkpoint_file_with_principal(
        path: impl AsRef<Path>,
        actor: Actor,
        principal: Principal,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        let checkpoint = load_checkpoint(path)?;
        Self::from_checkpoint_with_principal(checkpoint, actor, principal, init)
    }

    /// Loads a checkpoint JSON file and restores it onto a new session with an explicit
    /// actor and the default admin principal (mirrors [`Session::launch_as`]).
    pub fn from_checkpoint_file_as(
        path: impl AsRef<Path>,
        actor: Actor,
        init: impl FnOnce(&mut Ctx<'_>) -> A,
    ) -> Result<Self, UserError> {
        let checkpoint = load_checkpoint(path)?;
        Self::from_checkpoint_as(checkpoint, actor, init)
    }
}

/// Reads and parses a checkpoint JSON file.
pub fn load_checkpoint(path: impl AsRef<Path>) -> Result<SessionCheckpoint, UserError> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path).map_err(|error| {
        UserError::new(
            "checkpoint/io",
            format!("cannot read checkpoint {}: {error}", path.display()),
        )
    })?;
    serde_json::from_str(&text).map_err(|error| {
        UserError::new(
            "checkpoint/invalid",
            format!("invalid checkpoint JSON in {}: {error}", path.display()),
        )
    })
}

fn invalid_checkpoint(message: impl Into<String>) -> UserError {
    UserError::new("checkpoint/invalid", message.into())
}

fn is_valid_state_hash(hash: &str) -> bool {
    hash.len() == 16 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn merge_taints(existing: &[String], incoming: &[String]) -> Vec<String> {
    let mut merged = Vec::new();
    for source in existing.iter().chain(incoming.iter()) {
        push_unique(&mut merged, source.clone());
    }
    merged
}

fn validate_checkpoint_timers(
    timers: &[TimerEntry],
    next_timer_order: u64,
    context: &str,
) -> Result<(), UserError> {
    let mut seen = HashSet::new();
    for timer in timers {
        if timer.order == 0 || timer.order >= next_timer_order {
            return Err(invalid_checkpoint(format!(
                "{context} timer order {} is out of range",
                timer.order
            )));
        }
        if !seen.insert(timer.order) {
            return Err(invalid_checkpoint(format!(
                "{context} has duplicate timer order {}",
                timer.order
            )));
        }
    }
    Ok(())
}

fn validate_checkpoint_command(command: &CommandRecord) -> Result<(), UserError> {
    match command {
        CommandRecord::Invoke { intent, .. } => {
            if intent.is_empty() {
                return Err(invalid_checkpoint(
                    "checkpoint log invoke command has an empty intent",
                ));
            }
        }
        CommandRecord::Act { node, action, .. } => {
            if node.is_empty() || action.is_empty() {
                return Err(invalid_checkpoint(
                    "checkpoint log act command is missing node or action",
                ));
            }
        }
        CommandRecord::Signal { name, .. } => {
            validate_signal_name(name).map_err(|error| {
                invalid_checkpoint(format!(
                    "checkpoint log signal command has invalid name: {}",
                    error.message
                ))
            })?;
        }
        CommandRecord::SignalBatch { events } => {
            if events.is_empty() || events.len() > MAX_SIGNAL_BATCH {
                return Err(invalid_checkpoint(format!(
                    "checkpoint log signal batch must contain 1..={MAX_SIGNAL_BATCH} events"
                )));
            }
            for event in events {
                validate_signal_name(&event.name).map_err(|error| {
                    invalid_checkpoint(format!(
                        "checkpoint log signal batch has invalid name: {}",
                        error.message
                    ))
                })?;
            }
        }
        CommandRecord::HostEvent { event } => {
            validate_checkpoint_host_event(event)?;
        }
        CommandRecord::Undo { label } | CommandRecord::Redo { label } => {
            if label.is_empty() {
                return Err(invalid_checkpoint(
                    "checkpoint log undo/redo command has an empty label",
                ));
            }
        }
        CommandRecord::Timer { .. } => {}
    }
    Ok(())
}

fn validate_checkpoint_log_entry(
    entry: &LogEntry,
    clock_ms: u64,
    next_effect_seq: u64,
    prev_effect_seq: &mut u64,
) -> Result<(), UserError> {
    if !is_valid_state_hash(&entry.state_hash) {
        return Err(invalid_checkpoint(
            "checkpoint log entry has a malformed state hash",
        ));
    }
    if entry.ts_ms > clock_ms {
        return Err(invalid_checkpoint(
            "checkpoint log timestamp is ahead of the checkpoint clock",
        ));
    }
    validate_checkpoint_command(&entry.command)?;
    let non_undoable = matches!(
        &entry.command,
        CommandRecord::Timer { .. }
            | CommandRecord::Signal { .. }
            | CommandRecord::SignalBatch { .. }
            | CommandRecord::HostEvent { .. }
            | CommandRecord::Undo { .. }
            | CommandRecord::Redo { .. }
    );
    if non_undoable && entry.undoable {
        return Err(invalid_checkpoint(
            "checkpoint log timer/signal/host-event/undo/redo entries must not be undoable",
        ));
    }
    if matches!(
        &entry.command,
        CommandRecord::Undo { .. } | CommandRecord::Redo { .. }
    ) && !entry.effects.is_empty()
    {
        return Err(invalid_checkpoint(
            "checkpoint log undo/redo entries must not record effects",
        ));
    }
    for record in &entry.effects {
        let seq = record
            .id
            .strip_prefix("ef-")
            .and_then(|raw| raw.parse::<u64>().ok())
            .filter(|seq| *seq >= 1 && *seq < next_effect_seq)
            .ok_or_else(|| {
                invalid_checkpoint(format!(
                    "checkpoint log effect id `{}` is out of range",
                    record.id
                ))
            })?;
        if seq <= *prev_effect_seq {
            return Err(invalid_checkpoint(
                "checkpoint log effect ids must be strictly increasing",
            ));
        }
        *prev_effect_seq = seq;
        let expected_status = match &record.effect {
            Effect::Notify { .. } => "executed",
            Effect::Timer { .. } => "scheduled",
            Effect::Signal { name, .. } => {
                validate_signal_name(name).map_err(|error| {
                    invalid_checkpoint(format!(
                        "checkpoint log signal effect has invalid name: {}",
                        error.message
                    ))
                })?;
                "dispatched"
            }
        };
        if record.status != expected_status {
            return Err(invalid_checkpoint(format!(
                "checkpoint log effect `{}` has an inconsistent status",
                record.id
            )));
        }
    }
    Ok(())
}

fn validate_checkpoint_shape(checkpoint: &SessionCheckpoint) -> Result<(), UserError> {
    if checkpoint.next_effect_seq == 0 {
        return Err(invalid_checkpoint(
            "checkpoint next_effect_seq must be at least 1",
        ));
    }
    if checkpoint.next_timer_order == 0 {
        return Err(invalid_checkpoint(
            "checkpoint next_timer_order must be at least 1",
        ));
    }
    if !is_valid_state_hash(&checkpoint.state_hash) {
        return Err(invalid_checkpoint("checkpoint state hash is malformed"));
    }
    checkpoint.config.validate_checkpoint()?;
    if checkpoint.snapshots.is_empty() {
        return Err(invalid_checkpoint(
            "checkpoint has no semantic tree snapshots",
        ));
    }
    let snapshot_cap = checkpoint.config.effective_snapshot_cap();
    if checkpoint.snapshots.len() > snapshot_cap {
        return Err(invalid_checkpoint(format!(
            "checkpoint retains {} semantic tree snapshots, exceeding its configured limit of {snapshot_cap}",
            checkpoint.snapshots.len()
        )));
    }
    if checkpoint.snapshots.last().map(|snapshot| snapshot.rev) != Some(checkpoint.rev) {
        return Err(invalid_checkpoint(
            "checkpoint last semantic tree snapshot does not match rev",
        ));
    }
    if checkpoint
        .snapshots
        .windows(2)
        .any(|window| window[0].rev >= window[1].rev)
    {
        return Err(invalid_checkpoint(
            "checkpoint semantic tree snapshots must have strictly increasing revs",
        ));
    }
    if checkpoint
        .snapshots
        .windows(2)
        .any(|window| window[0].rev.checked_add(1) != Some(window[1].rev))
    {
        return Err(invalid_checkpoint(
            "checkpoint semantic tree snapshots must have contiguous revs",
        ));
    }
    if checkpoint.log.len() > checkpoint.config.log_capacity {
        return Err(invalid_checkpoint(format!(
            "checkpoint log exceeds its configured limit of {} entries",
            checkpoint.config.log_capacity
        )));
    }
    if checkpoint
        .log
        .windows(2)
        .any(|window| window[0].seq >= window[1].seq)
    {
        return Err(invalid_checkpoint(
            "checkpoint log entries must have strictly increasing seq",
        ));
    }
    if checkpoint
        .log
        .windows(2)
        .any(|window| window[0].seq.checked_add(1) != Some(window[1].seq))
    {
        return Err(invalid_checkpoint(
            "checkpoint log entries must have contiguous revs",
        ));
    }
    if checkpoint
        .log
        .windows(2)
        .any(|window| window[0].ts_ms > window[1].ts_ms)
    {
        return Err(invalid_checkpoint(
            "checkpoint log timestamps must be non-decreasing",
        ));
    }
    if checkpoint
        .log
        .iter()
        .any(|entry| entry.seq == 0 || entry.seq != entry.rev || entry.rev > checkpoint.rev)
    {
        return Err(invalid_checkpoint(
            "checkpoint log entries must be consistent with the current rev",
        ));
    }
    if checkpoint.rev == 0 {
        if !checkpoint.log.is_empty()
            || !checkpoint.timers.is_empty()
            || !checkpoint.undo_stack.is_empty()
            || !checkpoint.redo_stack.is_empty()
        {
            return Err(invalid_checkpoint(
                "checkpoint at rev 0 must not contain log, timers or undo/redo frames",
            ));
        }
    } else if checkpoint.config.log_capacity > 0 && !checkpoint.log.is_empty() {
        // A log-disabled session may be restored into a log-enabled one before any new
        // transition has recorded an entry; an empty log at a non-zero rev stays valid
        // and the next transition resumes the contiguous sequence.
        let last = checkpoint
            .log
            .last()
            .map(|entry| (entry.rev, entry.state_hash.as_str()));
        if last != Some((checkpoint.rev, checkpoint.state_hash.as_str())) {
            return Err(invalid_checkpoint(
                "checkpoint log must end at the current rev and state hash",
            ));
        }
    }
    let mut prev_effect_seq = 0u64;
    for entry in &checkpoint.log {
        validate_checkpoint_log_entry(
            entry,
            checkpoint.clock_ms,
            checkpoint.next_effect_seq,
            &mut prev_effect_seq,
        )?;
    }
    // Snapshots older than the retained log suffix may legitimately have lost their
    // matching log entry (for example with a small log limit); snapshots inside the log
    // range must still match. When the log is disabled entirely there is nothing to check.
    if let Some(first_log_rev) = checkpoint.log.first().map(|entry| entry.rev) {
        if checkpoint.snapshots.iter().any(|snapshot| {
            snapshot.rev > 0
                && snapshot.rev >= first_log_rev
                && !checkpoint.log.iter().any(|entry| entry.rev == snapshot.rev)
        }) {
            return Err(invalid_checkpoint(
                "checkpoint semantic tree snapshots must have matching log entries",
            ));
        }
    }
    validate_checkpoint_timers(
        &checkpoint.timers,
        checkpoint.next_timer_order,
        "checkpoint",
    )?;
    if checkpoint.undo_stack.len() > checkpoint.config.undo_depth
        || checkpoint.redo_stack.len() > checkpoint.config.undo_depth
    {
        return Err(invalid_checkpoint(format!(
            "checkpoint undo/redo stacks exceed its configured limit of {} frames",
            checkpoint.config.undo_depth
        )));
    }
    for (name, frames) in [
        ("undo", &checkpoint.undo_stack),
        ("redo", &checkpoint.redo_stack),
    ] {
        for frame in frames {
            if frame.label.is_empty() {
                return Err(invalid_checkpoint(format!(
                    "checkpoint {name} frame has an empty label"
                )));
            }
            validate_checkpoint_timers(
                &frame.timers,
                checkpoint.next_timer_order,
                &format!("checkpoint {name} frame"),
            )?;
        }
    }
    Ok(())
}

fn validate_signal_name(name: &str) -> Result<(), UserError> {
    if name.is_empty()
        || name.len() > MAX_SIGNAL_NAME_LEN
        || name.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(UserError::invalid_input(format!(
            "signal name must be 1..={MAX_SIGNAL_NAME_LEN} non-whitespace characters"
        ))
        .with_field("name"));
    }
    Ok(())
}

fn validate_signal_batch(events: &[SignalEvent]) -> Result<(), UserError> {
    if events.is_empty() {
        return Err(
            UserError::invalid_input("signal batch must contain at least one event")
                .with_field("events"),
        );
    }
    if events.len() > MAX_SIGNAL_BATCH {
        return Err(UserError::invalid_input(format!(
            "signal batch exceeds {MAX_SIGNAL_BATCH} events"
        ))
        .with_field("events")
        .with_details(json!({
            "limit": MAX_SIGNAL_BATCH,
            "actual": events.len(),
        })));
    }
    for (index, event) in events.iter().enumerate() {
        validate_signal_name(&event.name).map_err(|error| {
            error.with_details(json!({
                "index": index,
                "name": event.name,
                "limit": MAX_SIGNAL_NAME_LEN,
            }))
        })?;
    }
    Ok(())
}

fn host_input_error(error: HostInputError) -> UserError {
    UserError::invalid_input(error.message).with_field(error.field)
}

fn validate_checkpoint_host_event(event: &HostEvent) -> Result<(), UserError> {
    let map_error =
        |message: &str| invalid_checkpoint(format!("checkpoint log host event {message}"));
    match event {
        HostEvent::Drag { payload, .. } => payload
            .validate()
            .map_err(|error| map_error(&format!("has invalid drag payload: {}", error.message))),
        HostEvent::Window { window } => window
            .validate()
            .map_err(|error| map_error(&format!("has invalid window event: {}", error.message))),
        HostEvent::TextComposition { composition } => composition.validate().map_err(|error| {
            map_error(&format!("has invalid text composition: {}", error.message))
        }),
        HostEvent::Signal { .. } | HostEvent::TimerFired { .. } => Err(map_error(
            "must contain a drag, window or text_composition event",
        )),
    }
}

fn compute_state_hash<A: App>(app: &A) -> String {
    app.state_hash()
        .filter(|hash| is_valid_state_hash(hash))
        .unwrap_or_else(|| hash_state(&app.state()))
}

fn shared_view<A: App>(app: &A) -> Arc<SemanticTree> {
    match app.view_shared() {
        Some(tree) => tree,
        None => Arc::new(app.view()),
    }
}

/// Produces the next committed tree. The optional incremental `App::view_patch`
/// contract is tried first against the previous committed tree; rejected/invalid
/// patches fall back to the shared/full view contract so behavior stays safe.
fn next_shared_view<A: App>(app: &A, previous: &Arc<SemanticTree>) -> Arc<SemanticTree> {
    if let Some(patch) = app.view_patch(previous) {
        if patch.ops.is_empty() && patch.root == previous.root.id {
            return Arc::clone(previous);
        }
        if let Ok(tree) = previous.apply_patch_to(&patch) {
            return Arc::new(tree);
        }
    }
    shared_view(app)
}

/// Diffs two shared tree snapshots. Reusing the same `Arc` (for example from an app's
/// cached `view_shared`) is a no-op and avoids a full-tree traversal.
fn shared_tree_diff(before: &Arc<SemanticTree>, after: &Arc<SemanticTree>) -> Value {
    if Arc::ptr_eq(before, after) {
        empty_tree_delta()
    } else {
        tree_diff(before, after)
    }
}

fn sorted_timers(heap: &BinaryHeap<TimerEntry>) -> Vec<TimerEntry> {
    let mut timers = heap.clone().into_vec();
    timers.sort_by_key(|timer| (timer.fire_at, timer.order));
    timers
}

fn timers_to_heap(mut timers: Vec<TimerEntry>) -> BinaryHeap<TimerEntry> {
    timers.sort_by_key(|timer| (timer.fire_at, timer.order));
    BinaryHeap::from(timers)
}

fn frame_to_checkpoint(frame: &UndoFrame) -> CheckpointFrame {
    CheckpointFrame {
        label: frame.label.clone(),
        snapshot: frame.snapshot.clone(),
        timers: sorted_timers(&frame.timers),
        taint: frame.taint.clone(),
    }
}

fn frame_from_checkpoint(frame: CheckpointFrame) -> UndoFrame {
    UndoFrame {
        label: frame.label,
        snapshot: frame.snapshot,
        timers: timers_to_heap(frame.timers),
        taint: frame.taint,
    }
}

fn trim_frames(frames: &mut Vec<UndoFrame>, limit: usize) {
    let limit = limit.min(MAX_UNDO_ENTRIES);
    if frames.len() > limit {
        let excess = frames.len() - limit;
        frames.drain(0..excess);
    }
}

fn is_tainted_trust(trust: Trust) -> bool {
    matches!(trust, Trust::UserContent | Trust::AgentOutput)
}

fn first_untrusted_node(tree: &SemanticTree) -> Option<&Node> {
    fn walk(node: &Node) -> Option<&Node> {
        if is_tainted_trust(node.origin.trust) {
            return Some(node);
        }
        node.children.iter().find_map(walk)
    }
    walk(&tree.root)
}

fn push_unique(items: &mut Vec<String>, value: String) {
    if !items.contains(&value) {
        items.push(value);
    }
}

fn fits_budget(map: &Map<String, Value>, budget: usize) -> bool {
    estimate_tokens(&Value::Object(map.clone())) <= budget
}

fn trim_describe(map: &mut Map<String, Value>, budget: usize) {
    if fits_budget(map, budget) {
        return;
    }
    let mut truncated = false;
    let mut state = match map.remove("state") {
        Some(Value::Object(s)) => Some(s),
        Some(other) => {
            map.insert("state".into(), other);
            None
        }
        None => None,
    };
    let mut intents = match map.remove("intents") {
        Some(Value::Array(a)) => Some(a),
        Some(other) => {
            map.insert("intents".into(), other);
            None
        }
        None => None,
    };

    let fits = |map: &Map<String, Value>,
                state: &Option<Map<String, Value>>,
                intents: &Option<Vec<Value>>,
                truncated: bool|
     -> bool {
        let mut candidate = map.clone();
        if let Some(s) = state {
            candidate.insert("state".into(), Value::Object(s.clone()));
        }
        if let Some(a) = intents {
            candidate.insert("intents".into(), Value::Array(a.clone()));
        }
        if truncated {
            candidate.insert("truncated".into(), Value::Bool(true));
        }
        estimate_tokens(&Value::Object(candidate)) <= budget
    };

    // Drop optional state fields from least to most important, then the state object itself,
    // then intents from the end.
    let preferred_order = ["toast", "sort", "selected", "filters"];
    loop {
        if fits(map, &state, &intents, truncated) {
            break;
        }
        if let Some(s) = state.as_mut() {
            if let Some(key) = preferred_order.iter().find(|k| s.contains_key(**k)) {
                s.remove(*key);
                truncated = true;
                continue;
            }
            if let Some(key) = s.keys().next().cloned() {
                s.remove(&key);
                truncated = true;
                continue;
            }
        }
        if state.is_some() {
            state = None;
            truncated = true;
            continue;
        }
        if let Some(a) = intents.as_mut() {
            if !a.is_empty() {
                a.pop();
                truncated = true;
                continue;
            }
        }
        break;
    }

    if let Some(s) = state {
        map.insert("state".into(), Value::Object(s));
    }
    if let Some(a) = intents {
        map.insert("intents".into(), Value::Array(a));
    }
    if truncated {
        map.insert("truncated".into(), Value::Bool(true));
    }
}
