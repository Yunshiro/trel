use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use trel_core::{
    Action, Confirm, HostEvent, IntentSpec, Node, Risk, Role, SemanticTree, TransitionOutcome,
    UserError,
};
use trel_runtime::{App, Ctx, Session, SessionConfig};
use trel_store::{Store, StoreError};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct RowApp {
    rows: Vec<String>,
}

impl RowApp {
    fn new() -> Self {
        Self {
            rows: vec!["seed".to_string()],
        }
    }
}

impl App for RowApp {
    fn name(&self) -> &'static str {
        "RowApp"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(Node::new("app", Role::Window, "RowApp"))
    }

    fn describe(&self) -> Value {
        json!({ "rows": self.rows.len() })
    }

    fn state(&self) -> Value {
        json!({ "rows": self.rows })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![IntentSpec::new("add", "Add row", "Add a row")
            .schema(json!({ "type": "object", "properties": {}, "additionalProperties": false }))
            .risk(Risk::Write)
            .confirm(Confirm::Never)
            .undoable(true)]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        if intent != "add" {
            return Err(UserError::unknown_intent(intent));
        }
        let id = format!("row-{}", self.rows.len() + 1);
        self.rows.push(id.clone());
        Ok(TransitionOutcome::ok(json!({ "id": id })).undoable(true))
    }

    fn act(
        &mut self,
        node: &str,
        _action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_node(node))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }

    fn load_from_store(&mut self, store: &mut dyn Store) -> Result<bool, UserError> {
        let Some(rows) = store
            .load_rows("rows")
            .map_err(|error| UserError::new("store/error", error.to_string()))?
        else {
            return Ok(false);
        };
        let mut loaded = Vec::new();
        for row in rows {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| UserError::new("store/corrupt", "missing id"))?;
            loaded.push(id.to_string());
        }
        self.rows = loaded;
        Ok(true)
    }

    fn save_to_store(&self, store: &mut dyn Store) -> Result<(), UserError> {
        let rows: Vec<Value> = self.rows.iter().map(|id| json!({ "id": id })).collect();
        store
            .save_rows("rows", &rows)
            .map_err(|error| UserError::new("store/error", error.to_string()))
    }
}

#[derive(Clone)]
struct SharedStore {
    rows: Arc<Mutex<Option<Vec<Value>>>>,
    fail_load: Arc<AtomicBool>,
    fail_save: Arc<AtomicBool>,
}

impl SharedStore {
    fn new() -> Self {
        Self {
            rows: Arc::new(Mutex::new(None)),
            fail_load: Arc::new(AtomicBool::new(false)),
            fail_save: Arc::new(AtomicBool::new(false)),
        }
    }

    fn ids(&self) -> Option<Vec<String>> {
        self.rows.lock().unwrap().as_ref().map(|rows| {
            rows.iter()
                .map(|row| row["id"].as_str().unwrap().to_string())
                .collect()
        })
    }
}

impl Store for SharedStore {
    fn load_rows(&mut self, collection: &str) -> Result<Option<Vec<Value>>, StoreError> {
        if collection != "rows" {
            return Err(StoreError::InvalidConfig(format!(
                "unknown collection `{collection}`"
            )));
        }
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(StoreError::Backend("simulated load failure".into()));
        }
        Ok(self.rows.lock().unwrap().clone())
    }

    fn save_rows(&mut self, collection: &str, rows: &[Value]) -> Result<(), StoreError> {
        if collection != "rows" {
            return Err(StoreError::InvalidConfig(format!(
                "unknown collection `{collection}`"
            )));
        }
        trel_store::validate_rows(rows)?;
        if self.fail_save.load(Ordering::SeqCst) {
            return Err(StoreError::Backend("simulated save failure".into()));
        }
        *self.rows.lock().unwrap() = Some(rows.to_vec());
        Ok(())
    }
}

fn launch(store: SharedStore) -> Result<Session<RowApp>, UserError> {
    Session::launch_with_store(7, SessionConfig::default(), Box::new(store), |_| {
        RowApp::new()
    })
}

#[test]
fn launch_seeds_fresh_store_and_loads_existing_rows() {
    let store = SharedStore::new();
    let session = launch(store.clone()).unwrap();
    assert!(session.has_store());
    assert_eq!(session.app().rows, vec!["seed"]);
    assert_eq!(store.ids(), Some(vec!["seed".to_string()]));

    // A forced failure loading persisted data fails the launch.
    let failing = SharedStore::new();
    failing.fail_load.store(true, Ordering::SeqCst);
    let error = launch(failing)
        .err()
        .expect("load failure must fail launch");
    assert_eq!(error.code, "store/error");
    assert!(error.message.contains("simulated load failure"));

    // Reopening uses the persisted rows instead of re-seeding.
    let fresh = SharedStore::new();
    let mut first = launch(fresh.clone()).unwrap();
    first.invoke("add", json!({})).unwrap();
    assert_eq!(store_ids(&first), vec!["seed", "row-2"]);
    drop(first);
    let second = launch(fresh).unwrap();
    assert_eq!(second.app().rows, vec!["seed", "row-2"]);
}

fn store_ids(session: &Session<RowApp>) -> Vec<String> {
    session.app().rows.clone()
}

#[test]
fn mutations_undo_redo_and_checkpoint_restore_sync_the_store() {
    let store = SharedStore::new();
    let mut session = launch(store.clone()).unwrap();
    session.invoke("add", json!({})).unwrap();
    assert_eq!(
        store.ids(),
        Some(vec!["seed".to_string(), "row-2".to_string()])
    );
    session.invoke("add", json!({})).unwrap();
    assert_eq!(
        store.ids(),
        Some(vec![
            "seed".to_string(),
            "row-2".to_string(),
            "row-3".to_string()
        ])
    );
    let checkpoint = session.export_checkpoint();

    session.undo().unwrap();
    assert_eq!(session.app().rows, vec!["seed", "row-2"]);
    assert_eq!(
        store.ids(),
        Some(vec!["seed".to_string(), "row-2".to_string()])
    );
    session.redo().unwrap();
    assert_eq!(session.app().rows, vec!["seed", "row-2", "row-3"]);
    assert_eq!(
        store.ids(),
        Some(vec![
            "seed".to_string(),
            "row-2".to_string(),
            "row-3".to_string()
        ])
    );

    session.invoke("add", json!({})).unwrap();
    assert_eq!(store.ids().unwrap().len(), 4);
    session.restore_checkpoint(checkpoint).unwrap();
    assert_eq!(session.app().rows, vec!["seed", "row-2", "row-3"]);
    assert_eq!(
        store.ids(),
        Some(vec![
            "seed".to_string(),
            "row-2".to_string(),
            "row-3".to_string()
        ])
    );
}

#[test]
fn failed_store_save_rolls_back_transition_undo_redo_and_restore() {
    let store = SharedStore::new();
    let mut session = launch(store.clone()).unwrap();
    let before_hash = session.state_hash().to_string();
    let before_rev = session.rev();
    let before_rows = session.app().rows.clone();
    let before_store = store.ids().unwrap();

    store.fail_save.store(true, Ordering::SeqCst);
    let error = session.invoke("add", json!({})).unwrap_err();
    assert_eq!(error.code, "store/error");
    assert!(error.message.contains("simulated save failure"));
    assert_eq!(session.state_hash(), before_hash);
    assert_eq!(session.rev(), before_rev);
    assert_eq!(session.app().rows, before_rows);
    assert_eq!(store.ids().unwrap(), before_store);
    assert_eq!(session.undo_depth(), 0);

    // A successful transition followed by undo whose store save fails also rolls back.
    store.fail_save.store(false, Ordering::SeqCst);
    session.invoke("add", json!({})).unwrap();
    let after_add_hash = session.state_hash().to_string();
    let after_add_rows = session.app().rows.clone();
    let after_add_store = store.ids().unwrap();
    store.fail_save.store(true, Ordering::SeqCst);
    let error = session.undo().unwrap_err();
    assert_eq!(error.code, "store/error");
    assert_eq!(session.state_hash(), after_add_hash);
    assert_eq!(session.app().rows, after_add_rows);
    assert_eq!(store.ids().unwrap(), after_add_store);
    assert_eq!(session.undo_depth(), 1);

    // Redo failure leaves the undone state intact as well.
    store.fail_save.store(false, Ordering::SeqCst);
    session.undo().unwrap();
    let undone_hash = session.state_hash().to_string();
    let undone_rows = session.app().rows.clone();
    let undone_store = store.ids().unwrap();
    store.fail_save.store(true, Ordering::SeqCst);
    let error = session.redo().unwrap_err();
    assert_eq!(error.code, "store/error");
    assert_eq!(session.state_hash(), undone_hash);
    assert_eq!(session.app().rows, undone_rows);
    assert_eq!(store.ids().unwrap(), undone_store);
    assert_eq!(session.redo_depth(), 1);
}
