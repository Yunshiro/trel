//! Runnable kanban board wired to a deterministic `trel-runtime::Session`.
//!
//! Three columns (Backlog / In Progress / Done) are rendered as `Card` columns
//! containing `Card` children. Cards declare `Action::Drag` and carry their
//! stable card id as the drag payload; columns are drop targets too (columns
//! are `Role::Card`), so dropping on empty column space targets the column
//! node itself.
//!
//! The host loop is the same one used by `session_counter`:
//!
//! ```text
//! pointer drag -> DragDropEvent -> HostEvent::Drag { phase: Drop, payload }
//!              -> Session::act_drag -> BoardApp::on_event mutates columns
//!              -> Session::tree() -> TrelView::set_tree
//! ```
//!
//! `RenderOptions::on_host_event` receives the already-converted
//! `HostEvent::Drag`; the host pushes it into a queue that a foreground task
//! drains into `Session::act_drag` and republishes `Session::tree()`.
//!
//! # Insertion-index formula
//!
//! * Target is a card at index `t` in column `D`: remove the source from its
//!   column, then insert at `t` in `D` (before the target card). If the source
//!   and target share a column and `t > s` (source index), removing the
//!   source shifted later siblings left by one, so insert at `t - 1`.
//!   `[A, B, C]` dragging `A` onto `C`: `t = 2 > s = 0` -> `[B, C]`, insert at
//!   `1` -> `[B, A, C]`.
//! * Target is a column node (empty column or column padding/body): append at
//!   the end (`insert_index = column.len()` before removal; the same `t > s`
//!   adjustment handles dropping onto the source's own column).
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example board_drag`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_render_gpui::{open_window, RenderOptions};
use trel_runtime::*;

const COLUMN_IDS: [&str; 3] = ["col/backlog", "col/doing", "col/done"];
const COLUMN_TITLES: [&str; 3] = ["Backlog", "In Progress", "Done"];

fn card_label(id: &str) -> String {
    match id {
        "card-a" => "Design schema".to_string(),
        "card-b" => "Wire drag hooks".to_string(),
        "card-c" => "Write recipe".to_string(),
        "card-d" => "Implement move".to_string(),
        "card-e" => "Review PR".to_string(),
        other => format!("Card {other}"),
    }
}

fn column_index_by_id(column_id: &str) -> Option<usize> {
    COLUMN_IDS.iter().position(|id| *id == column_id)
}

fn find_card(columns: &[Vec<String>], card_id: &str) -> Option<(usize, usize)> {
    for (column_index, cards) in columns.iter().enumerate() {
        if let Some(card_index) = cards.iter().position(|id| id == card_id) {
            return Some((column_index, card_index));
        }
    }
    None
}

/// Applies one completed drop to the board model (see the module docs for the
/// insertion-index formula).
fn apply_drop(columns: &mut [Vec<String>], payload: &DragPayload) -> bool {
    let Some((source_column, source_index)) = find_card(columns, &payload.source_id) else {
        return false;
    };
    let Some(target_id) = payload.target_id.as_deref() else {
        return false;
    };
    let (target_column, mut insert_index) =
        if let Some(column_index) = column_index_by_id(target_id) {
            // Column target: append at the end.
            (column_index, columns[column_index].len())
        } else if let Some((column_index, card_index)) = find_card(columns, target_id) {
            // Card target: insert before the target card.
            (column_index, card_index)
        } else {
            return false;
        };

    let card = columns[source_column].remove(source_index);
    if target_column == source_column && insert_index > source_index {
        // Same-column move past the source: the removal shifted the target
        // (and the insertion slot) one position toward the front.
        insert_index -= 1;
    }
    let insert_index = insert_index.min(columns[target_column].len());
    columns[target_column].insert(insert_index, card);
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BoardApp {
    columns: Vec<Vec<String>>,
}

impl AppInit for BoardApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            columns: vec![
                vec![
                    "card-a".to_string(),
                    "card-b".to_string(),
                    "card-c".to_string(),
                ],
                vec!["card-d".to_string(), "card-e".to_string()],
                Vec::new(),
            ],
        }
    }
}

impl App for BoardApp {
    fn name(&self) -> &'static str {
        "Board"
    }

    fn view(&self) -> SemanticTree {
        let columns = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, cards)| {
                let children = cards
                    .iter()
                    .map(|card_id| {
                        Node::new(card_id.clone(), Role::Card, card_label(card_id))
                            .description("wide")
                            .value(card_id.clone())
                            .action(Action::Drag)
                    })
                    .collect();
                Node::new(COLUMN_IDS[index], Role::Card, COLUMN_TITLES[index])
                    .description("w=270")
                    .children(children)
            })
            .collect();
        SemanticTree::new(
            Node::new("board/window", Role::Window, "Trel Board").child(
                Node::new("board", Role::Screen, "Board")
                    .child(Node::new("board/title", Role::Heading, "Kanban board"))
                    .child(Node::new("board/columns", Role::Row, "Columns").children(columns)),
            ),
        )
    }

    fn describe(&self) -> Value {
        json!({ "screen": "Board", "columns": self.columns })
    }

    fn state(&self) -> Value {
        json!({ "columns": self.columns })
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
        Vec::new()
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent(intent))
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
            HostEvent::Drag {
                phase: DragPhase::Drop,
                payload,
            } => {
                let moved = apply_drop(&mut self.columns, &payload);
                Ok(TransitionOutcome::ok(json!({
                    "moved": moved,
                    "columns": self.columns,
                })))
            }
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

fn main() {
    let application = gpui_platform::application();
    application.run(|cx| {
        let session = Rc::new(RefCell::new(Session::launch(7, BoardApp::init)));
        let queue: Rc<RefCell<VecDeque<HostEvent>>> = Rc::new(RefCell::new(VecDeque::new()));
        let options = {
            let host_queue = Rc::clone(&queue);
            RenderOptions::default()
                .title("Trel Kanban Board")
                .size(940.0, 620.0)
                .on_host_event(move |event| {
                    if matches!(event, HostEvent::Drag { .. }) {
                        host_queue.borrow_mut().push_back(event);
                    }
                })
        };
        let tree = session.borrow().tree().clone();
        let task = open_window(cx, tree, options);
        cx.spawn(async move |cx| {
            let handle = match task.await {
                Ok(handle) => handle,
                Err(error) => {
                    eprintln!("failed to open window: {error}");
                    return;
                }
            };
            let _ = handle.update(cx, |_view, window, cx| {
                cx.spawn_in(window, async move |this, cx| loop {
                    const FRAME: Duration = Duration::from_millis(16);
                    cx.background_executor().timer(FRAME).await;
                    let events: Vec<HostEvent> = queue.borrow_mut().drain(..).collect();
                    if events.is_empty() {
                        continue;
                    }
                    for event in events {
                        let HostEvent::Drag { phase, payload } = event else {
                            continue;
                        };
                        let result = session.borrow_mut().act_drag(phase, payload);
                        if let Err(error) = result {
                            eprintln!("session drag failed: {error}");
                        }
                    }
                    let tree = session.borrow().tree().clone();
                    if this.update(cx, |view, cx| view.set_tree(tree, cx)).is_err() {
                        break;
                    }
                })
                .detach();
            });
        })
        .detach();
        cx.activate(true);
    });
}
