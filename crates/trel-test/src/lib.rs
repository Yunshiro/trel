//! `trel-test`: in-process, headless test driver over the same runtime engine and protocol
//! the CLI uses.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use trel_core::{validate_tree_props, Action, Actor, PropIssue, UserError};
use trel_runtime::{App, AppInit, EffectRecord, LogEntry, NodeCheck, Session};

/// Headless test harness. Non-generic: it drives the generated app through the object-safe
/// runtime trait, so test functions can simply take `&mut TestApp`.
pub struct TestApp {
    session: Session<Box<dyn App>>,
}

impl TestApp {
    /// Creates a fresh deterministic session for the generated app type with the given seed.
    pub fn new<A: AppInit>(seed: u64) -> Self {
        let session = Session::launch_as(seed, Actor::test(), |cx| {
            Box::new(A::init(cx)) as Box<dyn App>
        });
        Self { session }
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
        let session = Session::from_checkpoint_with_principal(
            checkpoint,
            Actor::test(),
            trel_runtime::Principal::admin(),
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
