use crate::app::App;
use crate::diff::{estimate_tokens, hash_state, merge_delta, observe_json, tree_diff};
use crate::query;
use crate::rng::{Ctx, Principal, Rng};
use crate::schema::validate_with_defaults;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Arc;
use trel_core::{
    Action, Actor, Confirm, Effect, HostEvent, IntentSpec, Node, Role, SemanticTree, Trust,
    UserError,
};

#[derive(Clone, Debug)]
struct TimerEntry {
    fire_at: u64,
    order: u64,
    name: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    Undo {
        label: String,
    },
}

impl CommandRecord {
    pub fn label(&self) -> String {
        match self {
            CommandRecord::Invoke { intent, .. } => intent.clone(),
            CommandRecord::Act { node, action, .. } => format!("{node}.{action}"),
            CommandRecord::Timer { name } => format!("timer:{name}"),
            CommandRecord::Undo { label } => format!("undo:{label}"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectRecord {
    pub id: String,
    pub effect: Effect,
    pub status: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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

/// The deterministic headless runtime. Owns the app state, virtual clock, seeded RNG,
/// event log, undo stack and semantic-tree history.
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
    capabilities: Vec<IntentSpec>,
    snapshots: Vec<(u64, Arc<SemanticTree>)>,
    last_tree: Arc<SemanticTree>,
    state_hash: String,
}

impl<A: App> Session<A> {
    pub fn launch(seed: u64, init: impl FnOnce(&mut Ctx<'_>) -> A) -> Self {
        Self::launch_as(seed, Actor::agent(), init)
    }

    pub fn launch_as(seed: u64, actor: Actor, init: impl FnOnce(&mut Ctx<'_>) -> A) -> Self {
        Self::launch_with_principal(seed, actor, Principal::admin(), init)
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
        let tree = Arc::new(app.view());
        let state_hash = hash_state(&app.state());
        let capabilities = app.capabilities();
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
            capabilities,
            snapshots: vec![(0, Arc::clone(&tree))],
            last_tree: tree,
            state_hash,
        }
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

    pub fn tree_json(&self) -> Value {
        self.last_tree.to_json()
    }

    pub fn state(&self) -> Value {
        self.app.state()
    }

    pub fn state_hash(&self) -> &str {
        &self.state_hash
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
        self.snapshots.push((rev, tree));
        if self.snapshots.len() > MAX_SNAPSHOT_HISTORY {
            let excess = self.snapshots.len() - MAX_SNAPSHOT_HISTORY;
            self.snapshots.drain(0..excess);
        }
    }

    fn record_log(&mut self, entry: LogEntry) {
        self.log.push(entry);
        if self.log.len() > MAX_LOG_ENTRIES {
            let excess = self.log.len() - MAX_LOG_ENTRIES;
            self.log.drain(0..excess);
        }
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
        let prev_snapshot = self.app.snapshot();
        let prev_rng = self.rng.clone();
        let prev_timers = self.timers.clone();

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
                // Roll back everything so a failed operation is unobservable.
                let _ = self.app.restore(prev_snapshot);
                self.rng = prev_rng;
                return Err(e);
            }
        };

        let mut effect_records = Vec::new();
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
            };
            effect_records.push(EffectRecord {
                id,
                effect,
                status: status.to_string(),
            });
        }

        let undoable = undoable_override.unwrap_or(outcome.undoable);
        if undoable {
            self.undo_stack.push(UndoFrame {
                label: command.label(),
                snapshot: prev_snapshot,
                timers: prev_timers,
                taint: self.taint.clone(),
            });
            if self.undo_stack.len() > 64 {
                self.undo_stack.remove(0);
            }
        }

        self.rev += 1;
        let new_tree = Arc::new(self.app.view());
        let delta = merge_delta(tree_diff(&self.last_tree, &new_tree), outcome.delta);
        self.last_tree = Arc::clone(&new_tree);
        self.record_snapshot(self.rev, new_tree);
        self.state_hash = hash_state(&self.app.state());
        self.record_log(LogEntry {
            seq: self.rev,
            rev: self.rev,
            ts_ms: self.clock_ms,
            actor: self.actor.clone(),
            command,
            result: outcome.result.clone(),
            undoable,
            state_hash: self.state_hash.clone(),
            effects: effect_records.clone(),
        });

        Ok(OpReport {
            result: outcome.result,
            delta,
            rev: self.rev,
            effects: effect_records,
        })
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
    pub fn wait(&mut self) -> Result<WaitReport, UserError> {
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
    }

    /// Reverts the most recent undoable operation. Undo is not itself undoable.
    pub fn undo(&mut self) -> Result<OpReport, UserError> {
        let Some(frame) = self.undo_stack.pop() else {
            return Err(UserError::new("undo/empty", "nothing to undo"));
        };
        self.app.restore(frame.snapshot)?;
        self.timers = frame.timers;
        self.taint = frame.taint;
        self.rev += 1;
        let new_tree = Arc::new(self.app.view());
        let delta = merge_delta(tree_diff(&self.last_tree, &new_tree), None);
        self.last_tree = Arc::clone(&new_tree);
        self.record_snapshot(self.rev, new_tree);
        self.state_hash = hash_state(&self.app.state());
        let result = json!({ "undone": frame.label });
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
            state_hash: self.state_hash.clone(),
            effects: Vec::new(),
        });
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
                    UserError::invalid(format!(
                        "snapshot for rev {since} is no longer retained (history keeps at most {MAX_SNAPSHOT_HISTORY} revisions)"
                    ))
                })?;
            return Ok(observe_json(tree_diff(snapshot, &self.last_tree), self.rev));
        }
        let prev = if self.snapshots.len() >= 2 {
            self.snapshots[self.snapshots.len() - 2].1.as_ref()
        } else {
            self.snapshots[0].1.as_ref()
        };
        Ok(observe_json(tree_diff(prev, &self.last_tree), self.rev))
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

    /// Semantic tree snapshot at an earlier revision (for tests and debugging).
    pub fn tree_at(&self, rev: u64) -> Option<&SemanticTree> {
        self.snapshots
            .iter()
            .find(|(r, _)| *r == rev)
            .map(|(_, t)| t.as_ref())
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
