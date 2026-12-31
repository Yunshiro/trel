//! Compiled reference for the recommended hand-written host-owned SQLite
//! pattern in `docs/HANDWRITTEN_APP.md` section 6.1: the app owns domain tables in
//! a `rusqlite::Connection` (explicit schema, foreign key, index), loads rows
//! into `App` state at launch, and the host persists `session.app()` in a SQL
//! transaction after each successful commit.
//!
//! Session commits and SQLite commits are separate transactions. This test
//! demonstrates the simple post-commit write plus a compensating rollback
//! (undo the committed transition and re-persist) when the host write fails.

use rusqlite::{params, Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::{
    Action, HostEvent, IntentSpec, Node, Risk, Role, SemanticTree, TransitionOutcome, UserError,
};
use trel_runtime::{App, Ctx, Session};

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct DomainApp {
    projects: Vec<Project>,
    tasks: Vec<Task>,
    next_task_id: u32,
}

impl DomainApp {
    fn seed() -> Self {
        Self {
            projects: vec![Project {
                id: "inbox".into(),
                name: "Inbox".into(),
            }],
            tasks: Vec::new(),
            next_task_id: 1,
        }
    }

    fn from_rows(projects: Vec<Project>, tasks: Vec<Task>) -> Self {
        let next_task_id = tasks
            .iter()
            .filter_map(|task| task.id.strip_prefix("task-")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            + 1;
        Self {
            projects,
            tasks,
            next_task_id,
        }
    }

    fn toggle(&mut self, id: &str) -> Result<TransitionOutcome, UserError> {
        let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) else {
            return Err(UserError::not_found(format!("task {id} not found")));
        };
        task.done = !task.done;
        Ok(TransitionOutcome::ok(json!({ "id": id, "done": task.done })).undoable(true))
    }
}

impl App for DomainApp {
    fn name(&self) -> &'static str {
        "DomainApp"
    }

    fn view(&self) -> SemanticTree {
        let tasks = self
            .tasks
            .iter()
            .map(|task| {
                Node::new(format!("task/{}", task.id), Role::Checkbox, &task.title)
                    .checked(task.done)
                    .action(Action::Click)
            })
            .collect();
        SemanticTree::new(
            Node::new("app", Role::Window, "DomainApp")
                .child(Node::new("tasks", Role::List, "Tasks").children(tasks)),
        )
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "DomainApp",
            "state": { "projects": self.projects.len(), "tasks": self.tasks.len() },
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
            IntentSpec::new("add_task", "Add task", "Add a task to a project.")
                .schema(json!({
                    "type": "object",
                    "properties": {
                        "project_id": { "type": "string" },
                        "title": { "type": "string" }
                    },
                    "required": ["project_id", "title"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("toggle_task", "Toggle task", "Toggle a task's done flag.")
                .schema(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"],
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
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "add_task" => {
                let title = input["title"].as_str().unwrap_or_default().trim();
                if title.is_empty() {
                    return Err(UserError::field("title", "title must not be empty"));
                }
                let project_id = input["project_id"].as_str().unwrap_or_default();
                if !self.projects.iter().any(|project| project.id == project_id) {
                    return Err(UserError::not_found(format!(
                        "project {project_id} not found"
                    )));
                }
                let id = format!("task-{}", self.next_task_id);
                self.next_task_id += 1;
                self.tasks.push(Task {
                    id: id.clone(),
                    project_id: project_id.to_string(),
                    title: title.to_string(),
                    done: false,
                });
                Ok(TransitionOutcome::ok(json!({ "id": id })).undoable(true))
            }
            "toggle_task" => {
                let id = input["id"].as_str().unwrap_or_default();
                self.toggle(id)
            }
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        if action == Action::Click {
            if let Some(id) = node.strip_prefix("task/") {
                return self.toggle(id);
            }
        }
        Err(UserError::action_not_allowed(
            node,
            action,
            &[Action::Click],
        ))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }
}

fn init_schema(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS projects (
             id   TEXT PRIMARY KEY,
             name TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS tasks (
             id         TEXT PRIMARY KEY,
             project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
             title      TEXT NOT NULL,
             done       INTEGER NOT NULL DEFAULT 0,
             position   INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_tasks_project ON tasks(project_id);",
    )
}

fn load_domain(conn: &Connection) -> SqlResult<DomainApp> {
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    let projects = {
        let mut stmt = conn.prepare("SELECT id, name FROM projects ORDER BY id ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        rows.collect::<SqlResult<Vec<_>>>()?
    };
    let tasks = {
        let mut stmt =
            conn.prepare("SELECT id, project_id, title, done FROM tasks ORDER BY position ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(Task {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                done: row.get::<_, i64>(3)? != 0,
            })
        })?;
        rows.collect::<SqlResult<Vec<_>>>()?
    };
    Ok(DomainApp::from_rows(projects, tasks))
}

fn save_domain(conn: &mut Connection, app: &DomainApp) -> SqlResult<()> {
    let tx = conn.transaction()?;
    // Replace the persisted snapshot atomically; children first for the FK.
    tx.execute("DELETE FROM tasks", [])?;
    tx.execute("DELETE FROM projects", [])?;
    {
        let mut insert_project = tx.prepare("INSERT INTO projects (id, name) VALUES (?1, ?2)")?;
        for project in &app.projects {
            insert_project.execute(params![project.id, project.name])?;
        }
    }
    {
        let mut insert_task = tx.prepare(
            "INSERT INTO tasks (id, project_id, title, done, position)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (position, task) in app.tasks.iter().enumerate() {
            insert_task.execute(params![
                task.id,
                task.project_id,
                task.title,
                task.done as i64,
                position as i64
            ])?;
        }
    }
    tx.commit()
}

/// Host-owned database handle. `commit` writes the committed `Session` state
/// in one SQL transaction; `fail_next_write` injects a deterministic transient
/// failure so the test can exercise the compensating rollback path.
struct HostDb {
    conn: Connection,
    fail_next_write: bool,
}

impl HostDb {
    fn commit(&mut self, session: &Session<DomainApp>) -> SqlResult<()> {
        if self.fail_next_write {
            self.fail_next_write = false;
            return Err(rusqlite::Error::InvalidQuery);
        }
        save_domain(&mut self.conn, session.app())
    }

    fn task_rows(&self) -> Vec<(String, String, bool)> {
        let mut stmt = self
            .conn
            .prepare("SELECT title, project_id, done FROM tasks ORDER BY position ASC")
            .expect("prepare task rows");
        stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? != 0,
            ))
        })
        .expect("query task rows")
        .collect::<SqlResult<Vec<_>>>()
        .expect("task rows")
    }
}

fn temp_db(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "trel-handwritten-rusqlite-{tag}-{:x}-{nanos:x}.sqlite3",
        std::process::id()
    ));
    remove_db_files(&path);
    path
}

fn remove_db_files(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut aux = path.as_os_str().to_os_string();
        aux.push(suffix);
        let _ = std::fs::remove_file(std::path::PathBuf::from(aux));
    }
}

#[test]
fn handwritten_rusqlite_domain_app_persists_and_compensates_failed_host_write() {
    let path = temp_db("app");
    let mut host = HostDb {
        conn: Connection::open(&path).expect("open sqlite"),
        fail_next_write: false,
    };
    init_schema(&host.conn).expect("init schema");
    let seed = DomainApp::seed();
    save_domain(&mut host.conn, &seed).expect("persist seed rows");
    let initial = load_domain(&host.conn).expect("load seed rows");
    let mut session = Session::launch(7, |_| DomainApp::from_rows(initial.projects, initial.tasks));
    assert_eq!(session.app().projects.len(), 1);
    assert!(session.app().tasks.is_empty());

    // 1. Successful commit: Session reflects state and host persists it.
    session
        .invoke(
            "add_task",
            json!({ "project_id": "inbox", "title": "Buy milk" }),
        )
        .expect("add task");
    host.commit(&session).expect("persist add_task");
    assert_eq!(session.app().tasks.len(), 1);
    assert_eq!(session.app().tasks[0].id, "task-1");
    assert_eq!(
        host.task_rows(),
        vec![("Buy milk".to_string(), "inbox".to_string(), false)]
    );

    // 2. Failed domain transition: neither Session nor SQLite changes.
    let rev_before = session.rev();
    let err = session
        .invoke("add_task", json!({ "project_id": "inbox", "title": "   " }))
        .expect_err("blank title rejected by domain app");
    assert_eq!(err.code, "validation/field");
    let err = session
        .invoke("toggle_task", json!({ "id": "missing" }))
        .expect_err("unknown task rejected");
    assert_eq!(err.code, "not-found");
    assert_eq!(session.rev(), rev_before);
    assert_eq!(session.app().tasks.len(), 1);
    assert_eq!(
        host.task_rows(),
        vec![("Buy milk".to_string(), "inbox".to_string(), false)]
    );

    // 3. Undo/redo commits are persisted just like forward transitions.
    let task_node = "task/task-1";
    session
        .act(task_node, Action::Click, None)
        .expect("toggle done");
    host.commit(&session).expect("persist toggle");
    assert!(session.app().tasks[0].done);
    assert_eq!(
        host.task_rows(),
        vec![("Buy milk".to_string(), "inbox".to_string(), true)]
    );
    session.undo().expect("undo toggle");
    host.commit(&session).expect("persist undo");
    assert!(!session.app().tasks[0].done);
    assert_eq!(
        host.task_rows(),
        vec![("Buy milk".to_string(), "inbox".to_string(), false)]
    );
    session.redo().expect("redo toggle");
    host.commit(&session).expect("persist redo");
    assert!(session.app().tasks[0].done);
    assert_eq!(
        host.task_rows(),
        vec![("Buy milk".to_string(), "inbox".to_string(), true)]
    );

    // 4. Host SQL failure after a Session commit: Session and SQLite diverge
    // until the host compensates. Because `add_task` is undoable, the stable
    // recovery path is to undo the in-memory commit and persist the reverted
    // state again. (Non-undoable signal/on_event commits cannot use undo; log
    // and retry, or switch to the section 6.2 Store hook for in-commit saving.)
    host.fail_next_write = true;
    session
        .invoke(
            "add_task",
            json!({ "project_id": "inbox", "title": "Ship" }),
        )
        .expect("session commit succeeds before host write");
    assert_eq!(session.app().tasks.len(), 2);
    assert!(
        host.commit(&session).is_err(),
        "injected host write failure"
    );
    assert_eq!(
        host.task_rows().len(),
        1,
        "SQLite still has last persisted state"
    );
    session
        .undo()
        .expect("compensate failed host write by undoing session commit");
    host.commit(&session).expect("persist reverted state");
    assert_eq!(session.app().tasks.len(), 1);
    assert_eq!(host.task_rows().len(), 1);

    // Retry the same transition once persistence is healthy.
    session
        .invoke(
            "add_task",
            json!({ "project_id": "inbox", "title": "Ship" }),
        )
        .expect("add task retry");
    host.commit(&session).expect("persist retried add_task");
    assert_eq!(session.app().tasks.len(), 2);

    // 5. Restart: a fresh Session built from domain rows matches persisted state.
    let persisted = session.app().clone();
    let reloaded = load_domain(&host.conn).expect("reload rows");
    let fresh = Session::launch(7, |_| reloaded);
    assert_eq!(fresh.app(), &persisted);
    assert_eq!(fresh.app().tasks[0].title, "Buy milk");
    assert!(fresh.app().tasks[0].done);
    assert_eq!(fresh.app().tasks[1].title, "Ship");
    assert!(!fresh.app().tasks[1].done);
    assert_eq!(fresh.state_hash(), session.state_hash());

    // 6. Referential integrity: unknown project rows are rejected by the FK.
    let bad = host.conn.execute(
        "INSERT INTO tasks (id, project_id, title, done, position)
             VALUES ('task-bad', 'ghost', 'orphan', 0, 99)",
        [],
    );
    assert!(
        bad.is_err(),
        "tasks.project_id must enforce projects(id) FK"
    );

    drop(session);
    drop(fresh);
    drop(host);
    remove_db_files(&path);
}
