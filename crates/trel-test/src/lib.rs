//! `trel-test`: in-process, headless test driver over the same runtime engine and protocol
//! the CLI uses.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use trel_core::{
    validate_tree_props, Action, Actor, DragPayload, DragPhase, HostEvent, PropIssue,
    TextCompositionEvent, TreePatch, UserError, WindowEvent,
};
use trel_runtime::{
    App, AppInit, EffectRecord, LogEntry, NodeCheck, Session, SessionConfig, SignalEvent,
};

/// Headless test harness. Non-generic: it drives the generated app through the object-safe
/// runtime trait, so test functions can simply take `&mut TestApp`.
pub struct TestApp {
    session: Session<Box<dyn App>>,
}

impl TestApp {
    /// Creates a fresh deterministic session for the generated app type with the given seed.
    pub fn new<A: AppInit>(seed: u64) -> Self {
        Self::new_with_config::<A>(seed, SessionConfig::default())
    }

    /// Creates a fresh deterministic session with custom history limits (see
    /// [`SessionConfig`]), using the same test identity as [`TestApp::new`].
    pub fn new_with_config<A: AppInit>(seed: u64, config: SessionConfig) -> Self {
        let session = Session::launch_with_principal_and_config(
            seed,
            Actor::test(),
            trel_runtime::Principal::admin(),
            config,
            |cx| Box::new(A::init(cx)) as Box<dyn App>,
        );
        Self { session }
    }

    /// Creates a fresh deterministic session attached to an explicit persistent store.
    ///
    /// The generated app's [`trel_runtime::App::load_from_store`] hook runs at launch
    /// (loading existing rows or returning `false` so the runtime persists initial rows),
    /// and every committed mutation (including undo/redo/checkpoint restore) persists through
    /// [`trel_runtime::App::save_to_store`]. [`TestApp::new`] remains memory-only so
    /// generated in-memory tests stay isolated and deterministic.
    pub fn new_with_store<A: AppInit>(
        seed: u64,
        store: Box<dyn trel_store::Store>,
    ) -> Result<Self, UserError> {
        Self::new_with_config_and_store::<A>(seed, SessionConfig::default(), store)
    }

    /// Like [`TestApp::new_with_store`] with an explicit [`SessionConfig`].
    pub fn new_with_config_and_store<A: AppInit>(
        seed: u64,
        config: SessionConfig,
        store: Box<dyn trel_store::Store>,
    ) -> Result<Self, UserError> {
        let session = Session::launch_with_principal_and_config_and_store(
            seed,
            Actor::test(),
            trel_runtime::Principal::admin(),
            config,
            store,
            |cx| Box::new(A::init(cx)) as Box<dyn App>,
        )?;
        Ok(Self { session })
    }

    pub fn session(&self) -> &Session<Box<dyn App>> {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut Session<Box<dyn App>> {
        &mut self.session
    }

    pub fn try_invoke(&mut self, intent: &str, input: Value) -> Result<Value, UserError> {
        self.session
            .invoke(intent, input)
            .map(|report| report.result)
    }

    /// Invokes an intent and returns its result. Panics with a structured message on error.
    pub fn invoke(&mut self, intent: &str, input: Value) -> Value {
        self.try_invoke(intent, input)
            .unwrap_or_else(|error| panic!("invoke `{intent}` failed: {error}"))
    }

    pub fn try_invoke_confirmed(
        &mut self,
        intent: &str,
        input: Value,
        confirmed: bool,
    ) -> Result<Value, UserError> {
        self.session
            .invoke_confirmed(intent, input, confirmed)
            .map(|report| report.result)
    }

    /// Invokes an intent that requires confirmation (`confirm = "always"`).
    pub fn invoke_confirmed(&mut self, intent: &str, input: Value) -> Value {
        self.try_invoke_confirmed(intent, input, true)
            .unwrap_or_else(|error| panic!("confirmed invoke `{intent}` failed: {error}"))
    }

    pub fn try_act(&mut self, node: &str, action: &str) -> Result<(), UserError> {
        let parsed = Action::parse(action)
            .ok_or_else(|| UserError::invalid_input(format!("unknown action `{action}`")))?;
        self.session.act(node, parsed, None).map(|_| ())
    }

    pub fn try_act_with(&mut self, node: &str, action: &str, arg: &str) -> Result<(), UserError> {
        let parsed = Action::parse(action)
            .ok_or_else(|| UserError::invalid_input(format!("unknown action `{action}`")))?;
        self.session.act(node, parsed, Some(arg)).map(|_| ())
    }

    /// Performs a semantic action on a node. Panics on error.
    pub fn act(&mut self, node: &str, action: &str) -> &mut Self {
        self.try_act(node, action)
            .unwrap_or_else(|error| panic!("act `{action}` on `{node}` failed: {error}"));
        self
    }

    /// Performs a semantic action with a string argument (`set-text`, `set-value`). Panics on error.
    pub fn act_with(&mut self, node: &str, action: &str, arg: &str) -> &mut Self {
        self.try_act_with(node, action, arg)
            .unwrap_or_else(|error| {
                panic!("act `{action}` on `{node}` with `{arg}` failed: {error}")
            });
        self
    }

    /// Asserts a state query, e.g. `tasks.items | any(.title == "Buy milk")`. Panics on failure.
    pub fn expect_state(&mut self, query: &str) -> &mut Self {
        if let Err(error) = self.session.expect_state(query) {
            let state = serde_json::to_string(&self.session.state()).unwrap_or_default();
            panic!(
                "expect_state failed: {error}\n  query: {query}\n  state: {}",
                truncate(&state, 1200)
            );
        }
        self
    }

    /// Asserts fields of a semantic node. Panics on failure.
    pub fn expect_node(&mut self, node: &str, check: NodeCheck) -> &mut Self {
        if let Err(error) = self.session.expect_node(node, &check) {
            panic!("expect_node failed: {error}");
        }
        self
    }

    pub fn undo(&mut self) -> &mut Self {
        if let Err(error) = self.session.undo() {
            panic!("undo failed: {error}");
        }
        self
    }

    pub fn try_redo(&mut self) -> Result<Value, UserError> {
        self.session.redo().map(|report| report.result)
    }

    pub fn redo(&mut self) -> &mut Self {
        if let Err(error) = self.session.redo() {
            panic!("redo failed: {error}");
        }
        self
    }

    pub fn try_signal(&mut self, name: &str, payload: Value) -> Result<Value, UserError> {
        self.session
            .signal(name, payload)
            .map(|report| report.result)
    }

    pub fn signal(&mut self, name: &str, payload: Value) -> &mut Self {
        if let Err(error) = self.session.signal(name, payload) {
            panic!("signal `{name}` failed: {error}");
        }
        self
    }

    /// Applies a bounded batch of host signals atomically (one revision/log commit).
    pub fn try_signal_batch(
        &mut self,
        events: impl IntoIterator<Item = SignalEvent>,
    ) -> Result<Value, UserError> {
        self.session
            .signal_batch(events)
            .map(|report| report.result)
    }

    pub fn signal_batch(&mut self, events: impl IntoIterator<Item = SignalEvent>) -> &mut Self {
        if let Err(error) = self.session.signal_batch(events) {
            panic!("signal_batch failed: {error}");
        }
        self
    }

    /// Dispatches a structured drag lifecycle event; panics on error.
    pub fn drag(&mut self, phase: DragPhase, payload: DragPayload) -> &mut Self {
        if let Err(error) = self.session.act_drag(phase, payload) {
            panic!("drag {phase} failed: {error}");
        }
        self
    }

    /// Dispatches a structured drag lifecycle event and returns its result.
    pub fn try_drag(&mut self, phase: DragPhase, payload: DragPayload) -> Result<Value, UserError> {
        self.session
            .act_drag(phase, payload)
            .map(|report| report.result)
    }

    /// Dispatches a host window event; panics on error.
    pub fn window_event(&mut self, event: WindowEvent) -> &mut Self {
        if let Err(error) = self.session.window_event(event) {
            panic!("window_event failed: {error}");
        }
        self
    }

    /// Dispatches an IME text composition event; panics on error.
    pub fn text_composition(&mut self, event: TextCompositionEvent) -> &mut Self {
        if let Err(error) = self.session.text_composition(event) {
            panic!("text_composition failed: {error}");
        }
        self
    }

    /// Dispatches any structured [`HostEvent`] through the generic runtime entry.
    pub fn try_host_event(&mut self, event: HostEvent) -> Result<Value, UserError> {
        self.session.host_event(event).map(|report| report.result)
    }

    pub fn export_checkpoint(&self) -> trel_runtime::SessionCheckpoint {
        self.session.export_checkpoint()
    }

    pub fn restore_checkpoint(
        &mut self,
        checkpoint: trel_runtime::SessionCheckpoint,
    ) -> Result<(), UserError> {
        self.session.restore_checkpoint(checkpoint)
    }

    /// Restores a new [`TestApp`] with the same default identity as [`TestApp::new`]
    /// (`Actor::test()` and `Principal::admin()`). The checkpoint's declared identity is
    /// ignored; use [`Session::from_checkpoint`] for the capability-less safe default when
    /// loading untrusted files, or the explicit principal constructors for restricted
    /// callers.
    pub fn from_checkpoint<A: AppInit>(
        checkpoint: trel_runtime::SessionCheckpoint,
    ) -> Result<Self, UserError> {
        Self::from_checkpoint_with_config::<A>(checkpoint, SessionConfig::default())
    }

    /// Restores a [`TestApp`] with the same test identity as [`TestApp::new`] and an
    /// explicit [`SessionConfig`]; the checkpoint is validated against its own limits and
    /// retained history is trimmed to `config`.
    pub fn from_checkpoint_with_config<A: AppInit>(
        checkpoint: trel_runtime::SessionCheckpoint,
        config: SessionConfig,
    ) -> Result<Self, UserError> {
        let session = Session::from_checkpoint_with_principal_and_config(
            checkpoint,
            Actor::test(),
            trel_runtime::Principal::admin(),
            config,
            |cx| Box::new(A::init(cx)) as Box<dyn App>,
        )?;
        Ok(Self { session })
    }

    /// Advances the virtual clock through all pending timers until the session is idle.
    pub fn wait(&mut self) -> &mut Self {
        if let Err(error) = self.session.wait() {
            panic!("wait failed: {error}");
        }
        self
    }

    pub fn state_hash(&self) -> String {
        self.session.state_hash().to_string()
    }

    /// Validates the current semantic tree against every node's component schema.
    pub fn validate_props(&self) -> Vec<PropIssue> {
        validate_tree_props(self.session.tree())
    }

    /// Panics with structured diagnostics if any node in the current semantic tree uses
    /// undeclared props, an unsupported state/action, an invalid value or a missing field.
    pub fn assert_valid_props(&mut self) -> &mut Self {
        let issues = self.validate_props();
        if !issues.is_empty() {
            panic!(
                "semantic tree has invalid component props:\n{}",
                format_issues(&issues)
            );
        }
        self
    }

    pub fn tree_json(&self) -> Value {
        #[cfg(debug_assertions)]
        {
            let issues = self.validate_props();
            if !issues.is_empty() {
                panic!(
                    "semantic tree has invalid component props:\n{}",
                    format_issues(&issues)
                );
            }
        }
        self.session.tree_json()
    }

    pub fn state(&self) -> Value {
        self.session.state()
    }

    pub fn describe(&self) -> Value {
        self.session.describe(None)
    }

    pub fn node_exists(&self, id: &str) -> bool {
        self.session.tree().find(id).is_some()
    }

    /// Incremental semantic-tree patch from a retained revision to the current tree.
    pub fn tree_patch_since(&self, rev: u64) -> Result<TreePatch, UserError> {
        self.session.tree_patch_since(rev)
    }

    /// Incremental semantic-tree patch from the previous committed revision to the current one.
    pub fn last_patch(&self) -> Result<TreePatch, UserError> {
        self.session.last_patch()
    }

    pub fn last_effects(&self) -> Vec<EffectRecord> {
        self.session
            .log()
            .last()
            .map(|entry| entry.effects.clone())
            .unwrap_or_default()
    }

    pub fn trace(&self, last: Option<usize>) -> Vec<LogEntry> {
        self.session.trace(last)
    }

    /// Compares the current semantic tree with `tests/snapshots/<name>.json`.
    /// Set `TREL_BLESS=1` (or run `trel bless`) to create/update the snapshot.
    pub fn snapshot_tree(&mut self, name: &str) -> &mut Self {
        let snapshot = self.tree_json();
        let mut desired = serde_json::to_string_pretty(&snapshot).unwrap_or_default();
        desired.push('\n');
        let dir = PathBuf::from("tests").join("snapshots");
        let path = dir.join(format!("{name}.json"));
        let bless = std::env::var("TREL_BLESS")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if bless {
            if let Err(error) = fs::create_dir_all(&dir).and_then(|_| fs::write(&path, &desired)) {
                panic!("failed to write snapshot {}: {error}", path.display());
            }
            return self;
        }
        match fs::read_to_string(&path) {
            Err(_) => panic!(
                "semantic snapshot `{name}` is missing at {}; run `trel bless` to create it",
                path.display()
            ),
            Ok(existing) if existing.replace("\r\n", "\n") == desired => self,
            Ok(existing) => {
                let hint = first_difference(&existing.replace("\r\n", "\n"), &desired);
                panic!(
                    "semantic snapshot `{name}` changed ({}). {hint}\nRun `trel bless` after reviewing the change.",
                    path.display()
                );
            }
        }
    }
}

fn format_issues(issues: &[PropIssue]) -> String {
    issues
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn first_difference(existing: &str, desired: &str) -> String {
    let old_lines: Vec<&str> = existing.lines().collect();
    let new_lines: Vec<&str> = desired.lines().collect();
    for (i, (a, b)) in old_lines.iter().zip(new_lines.iter()).enumerate() {
        if a != b {
            return format!(
                "first difference at line {}:\n  - {}\n  + {}",
                i + 1,
                a.trim(),
                b.trim()
            );
        }
    }
    format!(
        "line count changed: {} -> {}",
        old_lines.len(),
        new_lines.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{Action, HostEvent, IntentSpec, Node, Role, SemanticTree, TransitionOutcome};
    use trel_runtime::{CommandRecord, Ctx};

    #[derive(Clone, Debug)]
    struct TinyApp {
        count: i64,
        text: String,
    }

    impl AppInit for TinyApp {
        fn init(_cx: &mut Ctx) -> Self {
            Self {
                count: 0,
                text: String::new(),
            }
        }
    }

    impl App for TinyApp {
        fn name(&self) -> &'static str {
            "Tiny"
        }

        fn view(&self) -> SemanticTree {
            SemanticTree::new(Node::new("app", Role::Window, "Tiny").children(vec![
                Node::new("count", Role::Text, "Count").value(self.count.to_string()),
                Node::new("text", Role::Text, "Text").value(self.text.clone()),
                Node::new("card", Role::Card, "Card").action(Action::Drag),
                Node::new("input", Role::TextInput, "Input").action(Action::ComposeText),
            ]))
        }

        fn describe(&self) -> Value {
            serde_json::json!({ "screen": "Tiny", "state": { "count": self.count, "text": self.text } })
        }

        fn state(&self) -> Value {
            serde_json::json!({ "tiny": { "count": self.count, "text": self.text } })
        }

        fn snapshot(&self) -> Value {
            serde_json::json!({ "count": self.count, "text": self.text })
        }

        fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
            self.count = snapshot["count"].as_i64().unwrap_or(0);
            self.text = snapshot["text"].as_str().unwrap_or_default().to_string();
            Ok(())
        }

        fn capabilities(&self) -> Vec<IntentSpec> {
            vec![IntentSpec::new("bump", "Bump", "Increment.")
                .schema(serde_json::json!({ "type": "object" }))
                .risk(trel_core::Risk::Write)
                .undoable(true)]
        }

        fn invoke(
            &mut self,
            intent: &str,
            _input: Value,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            if intent == "bump" {
                self.count += 1;
                Ok(
                    TransitionOutcome::ok(serde_json::json!({ "count": self.count }))
                        .undoable(true),
                )
            } else {
                Err(UserError::unknown_intent(intent))
            }
        }

        fn act(
            &mut self,
            node: &str,
            action: Action,
            _arg: Option<&str>,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            Err(UserError::action_not_allowed(node, action, &[]))
        }

        fn on_event(
            &mut self,
            event: HostEvent,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            match event {
                HostEvent::Signal { name, payload } => {
                    if name == "token" {
                        self.text
                            .push_str(payload["text"].as_str().unwrap_or_default());
                    }
                }
                HostEvent::Drag { phase, .. } => {
                    self.count += 1;
                    self.text = format!("drag:{}", phase.as_str());
                }
                HostEvent::Window { window } => {
                    self.text = format!("window:{}", window.kind);
                }
                HostEvent::TextComposition { composition } => {
                    self.text = format!("text:{}", composition.text);
                }
                HostEvent::TimerFired { .. } => {}
            }
            Ok(TransitionOutcome::unit())
        }
    }

    #[test]
    fn new_with_config_and_signal_batch_drive_the_session() {
        let config = SessionConfig::lightweight()
            .snapshot_history(0)
            .log_capacity(0)
            .undo_depth(0);
        let mut app = TestApp::new_with_config::<TinyApp>(7, config.clone());
        assert_eq!(app.session().config(), &config);
        app.invoke("bump", serde_json::json!({}));
        assert_eq!(
            app.try_signal_batch(Vec::<SignalEvent>::new())
                .unwrap_err()
                .code,
            "input/invalid"
        );
        app.signal_batch(vec![
            SignalEvent::new("token", serde_json::json!({ "text": "a" })),
            SignalEvent::new("token", serde_json::json!({ "text": "b" })),
        ]);
        assert_eq!(app.state()["tiny"]["text"], "ab");
        assert_eq!(app.state()["tiny"]["count"], 1);
        assert_eq!(app.session().rev(), 2);
        assert!(app.session().log().is_empty());
        assert_eq!(app.session_mut().undo().unwrap_err().code, "undo/empty");

        let checkpoint = app.export_checkpoint();
        let restored =
            TestApp::from_checkpoint_with_config::<TinyApp>(checkpoint, config.clone()).unwrap();
        assert_eq!(restored.state_hash(), app.state_hash());
        assert_eq!(restored.state(), app.state());
        assert_eq!(restored.session().config(), &config);
    }

    #[test]
    fn drag_window_and_text_composition_helpers_drive_the_session() {
        let mut app = TestApp::new::<TinyApp>(7);
        app.drag(
            DragPhase::Drop,
            DragPayload::new("card", "Card").with_target("card"),
        );
        assert_eq!(app.state()["tiny"]["count"], 1);
        assert_eq!(app.state()["tiny"]["text"], "drag:drop");
        app.window_event(WindowEvent::focus());
        assert_eq!(app.state()["tiny"]["text"], "window:focus");
        app.text_composition(TextCompositionEvent::update("input", "ni").with_cursor(2));
        assert_eq!(app.state()["tiny"]["text"], "text:ni");
        assert_eq!(app.session().rev(), 3);
        assert!(app
            .session()
            .log()
            .iter()
            .all(|entry| matches!(entry.command, CommandRecord::HostEvent { .. })));
        assert_eq!(
            app.try_drag(DragPhase::Drop, DragPayload::new("missing", "x"))
                .unwrap_err()
                .code,
            "node/unknown"
        );
        let report = app
            .try_host_event(HostEvent::Window {
                window: WindowEvent::blur(),
            })
            .unwrap();
        assert_eq!(report, serde_json::json!({}));
        assert_eq!(app.state()["tiny"]["text"], "window:blur");
    }
}
