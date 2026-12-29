//! Kanban/board drag-and-drop recipe on GPUI's mock platform.
//!
//! Shows the full host loop a board needs with the native GPUI renderer:
//!
//! 1. `BoardApp` owns `columns: Vec<Vec<CardId>>` and renders one `Card`
//!    column per list, with each card a `Card` node carrying `Action::Drag`
//!    and its stable card id as the drag payload.
//! 2. The renderer never mutates the tree during a drag. On pointer release it
//!    reports a structured `DragDropEvent` through `on_drag_drop` and converts
//!    it with `DragDropEvent::to_host_event(DragPhase::Drop)` for
//!    `on_host_event` (a `HostEvent::Drag { phase: Drop, payload }`).
//! 3. The host drains that queue into `Session::act_drag(DragPhase::Drop,
//!    payload)`, whose `App::on_event` applies the move to `columns`, then
//!    publishes `Session::tree()` back through `TrelView::set_tree`.
//!
//! # Insertion-index formula (also documented in `examples/board_drag.rs`)
//!
//! A drop target is either a **card** node or a **column** node (columns are
//! `Role::Card`, which `is_drop_target_role` accepts; dropping on empty column
//! space hit-tests to the column itself).
//!
//! * **Target is a card** at index `t` in target column `D`: remove the source
//!   from its column first, then insert the card at `t` in `D` (i.e. before
//!   the target card). In the same column, removing the source shifts every
//!   later sibling left by one, so if `t > s` (source index) the insertion
//!   index becomes `t - 1`. Example: `[A, B, C]`, drag `A` onto `C`:
//!   `t = 2 > s = 0` -> post-removal `[B, C]`, insert at `1` -> `[B, A, C]`.
//! * **Target is a column** (empty column, or the column's own padding/body):
//!   append at the end of that column (`insert_index = D.len()` before source
//!   removal; if source and target are the same column, the post-removal
//!   length is `len - 1`, which the same `t > s` adjustment produces).
//!
//! Cross-column card drops use the same formula with `t` unchanged because
//! removing the source from another column does not shift `D`.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{point, px, MouseButton, Pixels, Point};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use support::Driver;
use trel_render_gpui::{DragDropEvent, RenderOptions};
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

/// Applies one completed drop to the board model.
///
/// Returns `true` when the board changed. See the module docs for the
/// insertion-index formula; column nodes append, card nodes insert before the
/// target card with the same-column `t > s` shift.
fn apply_drop(columns: &mut [Vec<String>], payload: &DragPayload) -> bool {
    let Some((source_column, source_index)) = find_card(columns, &payload.source_id) else {
        return false;
    };
    let Some(target_id) = payload.target_id.as_deref() else {
        return false;
    };

    // Resolve the destination column and insertion index in the pre-removal
    // list: a column target appends (`len`), a card target inserts before the
    // target card at its current index.
    let (target_column, mut insert_index) =
        if let Some(column_index) = column_index_by_id(target_id) {
            (column_index, columns[column_index].len())
        } else if let Some((column_index, card_index)) = find_card(columns, target_id) {
            (column_index, card_index)
        } else {
            return false;
        };

    let card = columns[source_column].remove(source_index);
    if target_column == source_column && insert_index > source_index {
        // Removing the source shifted every later sibling one slot toward the
        // front, so the pre-removal insertion index is one too large.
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

struct Host {
    session: Rc<RefCell<Session<BoardApp>>>,
    host_events: Rc<RefCell<Vec<HostEvent>>>,
    drops: Rc<RefCell<Vec<DragDropEvent>>>,
}

impl Host {
    fn new() -> Self {
        Self {
            session: Rc::new(RefCell::new(Session::launch(7, BoardApp::init))),
            host_events: Rc::new(RefCell::new(Vec::new())),
            drops: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn options(&self) -> RenderOptions {
        let host_events = Rc::clone(&self.host_events);
        let drops = Rc::clone(&self.drops);
        RenderOptions::default()
            .on_host_event(move |event| host_events.borrow_mut().push(event))
            .on_drag_drop(move |event| drops.borrow_mut().push(event))
    }

    fn tree(&self) -> SemanticTree {
        self.session.borrow().tree().clone()
    }

    fn columns(&self) -> Vec<Vec<String>> {
        let state = self.session.borrow().state();
        serde_json::from_value(state["columns"].clone()).expect("columns in session state")
    }

    /// Drains renderer events into `Session::act_drag`, republishes the
    /// session tree into the view and returns the recorded drop events.
    fn pump(&self, driver: &mut Driver) -> Vec<DragDropEvent> {
        let host_events: Vec<HostEvent> = self.host_events.borrow_mut().drain(..).collect();
        let drops: Vec<DragDropEvent> = self.drops.borrow_mut().drain(..).collect();
        assert_eq!(
            host_events.len(),
            drops.len(),
            "on_host_event and on_drag_drop must report the same drops"
        );
        for (event, drop) in host_events.iter().zip(drops.iter()) {
            assert_eq!(
                drop.to_host_event(DragPhase::Drop),
                *event,
                "DragDropEvent must convert to the forwarded HostEvent::Drag"
            );
            match event {
                HostEvent::Drag { phase, payload } => {
                    assert_eq!(*phase, DragPhase::Drop);
                    assert_eq!(drop.to_payload(), *payload);
                    self.session
                        .borrow_mut()
                        .act_drag(*phase, payload.clone())
                        .unwrap_or_else(|error| panic!("session act_drag failed: {error}"));
                }
                other => panic!("expected HostEvent::Drag, got {other:?}"),
            }
        }
        let tree = self.tree();
        driver.set_tree(tree);
        let published = self.session.borrow().tree().clone();
        let rendered = driver
            .view
            .update(&mut driver.cx, |view, _| view.tree().clone());
        assert_eq!(
            rendered, published,
            "TrelView must render exactly the Session tree published by the host"
        );
        drops
    }
}

fn column_cards(tree: &SemanticTree, column_id: &str) -> Vec<String> {
    tree.root
        .find(column_id)
        .unwrap_or_else(|| panic!("missing column {column_id}"))
        .children
        .iter()
        .map(|child| child.id.clone())
        .collect()
}

fn open_host() -> (Host, Driver) {
    let host = Host::new();
    let mut driver = Driver::open(host.tree(), &host.options());
    driver.cx.update(|window, _| window.activate_window());
    driver.draw_until_settled();
    (host, driver)
}

/// Drags from the center of `from` to an explicit logical target point (used
/// for column-body padding areas that are not the center of a card node).
fn drag_to_point(driver: &mut Driver, from: &str, target: Point<Pixels>) {
    let start = driver.center_of(from);
    driver.mouse_down(start);
    driver.mouse_move(point(start.x + px(10.0), start.y), Some(MouseButton::Left));
    driver.mouse_move(target, Some(MouseButton::Left));
    driver.mouse_up(target);
}

#[test]
fn same_column_reorder_inserts_before_target_card() {
    let (host, mut driver) = open_host();
    assert_eq!(
        host.columns(),
        vec![
            vec!["card-a", "card-b", "card-c"],
            vec!["card-d", "card-e"],
            vec![],
        ]
    );

    // [A, B, C]: drag C (index 2) onto A (index 0) -> [C, A, B].
    driver.drag_between("card-c", "card-a");
    let drops = host.pump(&mut driver);
    assert_eq!(drops.len(), 1);
    let drop = &drops[0];
    assert_eq!(drop.source_id, "card-c");
    assert_eq!(drop.target_id, "card-a");
    assert_eq!(drop.source_parent_id.as_deref(), Some("col/backlog"));
    assert_eq!(drop.target_parent_id.as_deref(), Some("col/backlog"));
    assert_eq!(drop.source_index, Some(2));
    assert_eq!(drop.target_index, Some(0));
    assert_eq!(drop.payload, "card-c");
    assert!(drop.same_parent());

    let expected = vec![
        vec!["card-c", "card-a", "card-b"],
        vec!["card-d", "card-e"],
        vec![],
    ];
    assert_eq!(host.columns(), expected);
    let tree = host.tree();
    assert_eq!(
        column_cards(&tree, "col/backlog"),
        vec!["card-c", "card-a", "card-b"]
    );
    assert_eq!(column_cards(&tree, "col/doing"), vec!["card-d", "card-e"]);
    assert!(column_cards(&tree, "col/done").is_empty());

    // Forward reorder: [C, A, B], drag C (index 0) onto B (index 2) ->
    // [A, C, B] (insert before B after the source shift).
    driver.drag_between("card-c", "card-b");
    let drops = host.pump(&mut driver);
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].source_index, Some(0));
    assert_eq!(drops[0].target_index, Some(2));
    let expected = vec![
        vec!["card-a", "card-c", "card-b"],
        vec!["card-d", "card-e"],
        vec![],
    ];
    assert_eq!(host.columns(), expected);
    assert_eq!(
        column_cards(&host.tree(), "col/backlog"),
        vec!["card-a", "card-c", "card-b"]
    );
}

#[test]
fn cross_column_drop_on_card_moves_card_before_target() {
    let (host, mut driver) = open_host();

    // Backlog [A, B, C], In Progress [D, E]: drag C onto E (index 1 in
    // In Progress) -> insert before E -> In Progress [D, C, E].
    driver.drag_between("card-c", "card-e");
    let drops = host.pump(&mut driver);
    assert_eq!(drops.len(), 1);
    let drop = &drops[0];
    assert_eq!(drop.source_id, "card-c");
    assert_eq!(drop.source_parent_id.as_deref(), Some("col/backlog"));
    assert_eq!(drop.source_index, Some(2));
    assert_eq!(drop.target_id, "card-e");
    assert_eq!(drop.target_parent_id.as_deref(), Some("col/doing"));
    assert_eq!(drop.target_index, Some(1));
    assert!(!drop.same_parent());

    let expected = vec![
        vec!["card-a", "card-b"],
        vec!["card-d", "card-c", "card-e"],
        vec![],
    ];
    assert_eq!(host.columns(), expected);
    let tree = host.tree();
    assert_eq!(column_cards(&tree, "col/backlog"), vec!["card-a", "card-b"]);
    assert_eq!(
        column_cards(&tree, "col/doing"),
        vec!["card-d", "card-c", "card-e"]
    );

    // Drag the first card of In Progress (D) onto the first card of Backlog
    // (A): insert before A -> Backlog [D, A, B].
    driver.drag_between("card-d", "card-a");
    let drops = host.pump(&mut driver);
    assert_eq!(drops.len(), 1);
    let expected = vec![
        vec!["card-d", "card-a", "card-b"],
        vec!["card-c", "card-e"],
        vec![],
    ];
    assert_eq!(host.columns(), expected);
    assert_eq!(
        column_cards(&host.tree(), "col/backlog"),
        vec!["card-d", "card-a", "card-b"]
    );
}

#[test]
fn drop_onto_empty_column_appends_the_card() {
    let (host, mut driver) = open_host();

    // Done is empty, so the center hit-tests to the column Card node itself.
    // Dragging E from In Progress appends it to Done.
    driver.drag_between("card-e", "col/done");
    let drops = host.pump(&mut driver);
    assert_eq!(drops.len(), 1);
    let drop = &drops[0];
    assert_eq!(drop.source_id, "card-e");
    assert_eq!(drop.source_parent_id.as_deref(), Some("col/doing"));
    assert_eq!(drop.source_index, Some(1));
    assert_eq!(drop.target_id, "col/done");
    assert_eq!(drop.target_role, Role::Card);
    assert_eq!(drop.target_parent_id.as_deref(), Some("board/columns"));
    assert_eq!(drop.target_index, Some(2));
    assert_eq!(drop.payload, "card-e");

    let expected = vec![
        vec!["card-a", "card-b", "card-c"],
        vec!["card-d"],
        vec!["card-e"],
    ];
    assert_eq!(host.columns(), expected);
    let tree = host.tree();
    assert_eq!(column_cards(&tree, "col/doing"), vec!["card-d"]);
    assert_eq!(column_cards(&tree, "col/done"), vec!["card-e"]);

    // Dropping another card onto the now non-empty Done column body (its
    // bottom padding, not a card child) appends at the end.
    let bounds = driver.bounds("col/done");
    let padding_target = point(
        bounds.origin.x + bounds.size.width - px(8.0),
        bounds.origin.y + bounds.size.height - px(6.0),
    );
    drag_to_point(&mut driver, "card-a", padding_target);
    let drops = host.pump(&mut driver);
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].target_id, "col/done");
    let expected = vec![
        vec!["card-b", "card-c"],
        vec!["card-d"],
        vec!["card-e", "card-a"],
    ];
    assert_eq!(host.columns(), expected);
    assert_eq!(
        column_cards(&host.tree(), "col/done"),
        vec!["card-e", "card-a"]
    );
}
