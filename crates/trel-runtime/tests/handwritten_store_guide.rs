//! Compiled example for the hand-written `App` + SQLite persistence pattern
//! documented in `docs/HANDWRITTEN_APP.md`: a domain app maps its own collections
//! (`projects`, `tasks`) onto the generic `Store` row API and relies on
//! `Session::launch_with_store` to load at launch and persist after commits.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::{
    Action, HostEvent, IntentSpec, Node, Risk, Role, SemanticTree, TransitionOutcome, UserError,
};
use trel_runtime::{App, Ctx, Session, SessionConfig};
use trel_store::{Store, StoreError};
use trel_store_sqlite::SqliteStore;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Project {
    id: String,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Task {
    id: String,
    project_id: String,
    title: String,
    done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct DomainApp {
    projects: Vec<Project>,
    tasks: Vec<Task>,
}

impl DomainApp {
    fn seed() -> Self {
        Self {
            projects: vec![Project {
                id: "inbox".into(),
                name: "Inbox".into(),
            }],
            tasks: Vec::new(),
        }
    }

    fn store_error(error: StoreError) -> UserError {
        UserError::new("store/error", error.to_string())
    }
}

impl App for DomainApp {
    fn name(&self) -> &'static str {
        "DomainApp"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "DomainApp").children(
                self.tasks
                    .iter()
                    .map(|task| Node::new(format!("task/{}", task.id), Role::ListItem, &task.title))
                    .collect::<Vec<_>>(),
            ),
        )
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "DomainApp",
            "projects": self.projects.len(),
            "tasks": self.tasks.len(),
        })
    }

    fn state(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn snapshot(&self) -> Value {
        self.state()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new("add_task", "Add task", "Add a task to Inbox")
                .schema(json!({
                    "type": "object",
                    "properties": { "title": { "type": "string" } },
                    "required": ["title"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if intent != "add_task" {
            return Err(UserError::unknown_intent(intent));
        }
        let title = input["title"].as_str().unwrap_or_default().trim();
        if title.is_empty() {
            return Err(UserError::field("title", "title must not be empty"));
        }
        let id = format!("task-{}", self.tasks.len() + 1);
        self.tasks.push(Task {
            id: id.clone(),
            project_id: "inbox".into(),
            title: title.to_string(),
            done: false,
        });
        Ok(TransitionOutcome::ok(json!({ "id": id })).undoable(true))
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
        _event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }

    fn load_from_store(&mut self, store: &mut dyn Store) -> Result<bool, UserError> {
        let Some(project_rows) = store.load_rows("projects").map_err(Self::store_error)? else {
            return Ok(false);
        };
        let task_rows = store
            .load_rows("tasks")
            .map_err(Self::store_error)?
            .unwrap_or_default();
        self.projects = project_rows
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<Vec<Project>, _>>()
            .map_err(|error| UserError::new("store/corrupt", format!("project row: {error}")))?;
        self.tasks = task_rows
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<Vec<Task>, _>>()
            .map_err(|error| UserError::new("store/corrupt", format!("task row: {error}")))?;
        Ok(true)
    }

    fn save_to_store(&self, store: &mut dyn Store) -> Result<(), UserError> {
        let project_rows = self
            .projects
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| UserError::internal(error.to_string()))?;
        let task_rows = self
            .tasks
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| UserError::internal(error.to_string()))?;
        store
            .save_rows("projects", &project_rows)
            .map_err(Self::store_error)?;
        store
            .save_rows("tasks", &task_rows)
            .map_err(Self::store_error)?;
        Ok(())
    }
}

fn temp_db(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "trel-domain-{tag}-{:x}-{nanos:x}.sqlite3",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn handwritten_domain_app_persists_commits_and_reloads_across_sessions() {
    let path = temp_db("app");
    {
        let store = SqliteStore::open(&path).expect("open sqlite store");
        let mut session =
            Session::launch_with_store(7, SessionConfig::default(), Box::new(store), |_| {
                DomainApp::seed()
            })
            .expect("launch store-backed session");
        assert_eq!(session.app().projects.len(), 1);
        assert!(session.app().tasks.is_empty());
        session
            .invoke("add_task", json!({ "title": "Buy milk" }))
            .expect("add task");
        assert_eq!(session.app().tasks.len(), 1);
        // Failed transitions do not change the persisted rows.
        assert!(session
            .invoke("add_task", json!({ "title": "   " }))
            .is_err());
        assert_eq!(session.app().tasks.len(), 1);
        // Undo commits and persists the reverted state within the session.
        session.undo().expect("undo add_task");
        assert!(session.app().tasks.is_empty());
        session
            .invoke("add_task", json!({ "title": "Buy milk" }))
            .expect("add task again");
        session
            .invoke("add_task", json!({ "title": "Ship" }))
            .expect("add second task");
    }

    let store = SqliteStore::open(&path).expect("reopen sqlite store");
    let reloaded = Session::launch_with_store(7, SessionConfig::default(), Box::new(store), |_| {
        DomainApp::seed()
    })
    .expect("relaunch store-backed session");
    assert_eq!(reloaded.app().projects.len(), 1);
    assert_eq!(reloaded.app().tasks.len(), 2);
    assert_eq!(reloaded.app().tasks[0].title, "Buy milk");
    assert_eq!(reloaded.app().tasks[1].title, "Ship");
    let _ = std::fs::remove_file(&path);
}
