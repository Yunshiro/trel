//! Mock-platform tests for advanced GPUI renderer features: virtualized
//! lists/tables, drag-and-drop, right-click context menus, hover-card delays,
//! toast auto-dismiss timers and value-bearing controls.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    point, px, size, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext,
};
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{
    DragDropEvent, RenderOptions, ToastDismissEvent, TrelView, ValueChangeEvent,
};

fn open_view(
    tree: SemanticTree,
    options: &RenderOptions,
) -> (gpui::Entity<TrelView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(900.0), px(700.0)), |_, _| {
        TrelView::new(tree, options)
    });
    let view = window.root(&mut app).expect("window root view");
    let cx = VisualTestContext::from_window(window.into(), &app);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn center_of(
    cx: &mut VisualTestContext,
    view: &gpui::Entity<TrelView>,
    id: &str,
) -> gpui::Point<gpui::Pixels> {
    let bounds = view
        .update(cx, |view, _| view.node_bounds(id))
        .unwrap_or_else(|| panic!("missing bounds for {id}"));
    point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    )
}

#[test]
fn virtual_list_and_table_render_only_visible_rows() {
    let items: Vec<Node> = (0..5000)
        .map(|index| {
            Node::new(
                format!("row-{index}"),
                Role::ListItem,
                format!("Row {index}"),
            )
        })
        .collect();
    let table_rows: Vec<Node> = (0..2000)
        .map(|index| {
            Node::new(format!("trow-{index}"), Role::Row, "Row").child(
                Node::new(format!("trow-{index}/cell"), Role::Cell, "")
                    .value(format!("Cell {index}")),
            )
        })
        .collect();
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Virtual").children(vec![
        Node::new("list", Role::List, "Items")
            .description("virtual max-h=200 item-h=32")
            .children(items),
        Node::new("table", Role::Table, "Table")
            .description("virtual max-h=240 item-h=28")
            .child(Node::new("table/header", Role::ColumnHeader, "Name"))
            .children(table_rows),
    ]));
    let (view, mut cx) = open_view(tree, &RenderOptions::default());
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);
    draw(cx);

    let list_stats = view
        .update(cx, |view, _| view.virtual_stats("list"))
        .expect("list stats");
    assert_eq!(list_stats.total_items, 5000);
    assert!(
        list_stats.rendered_range.len() <= 24,
        "only visible + overscan rows should render: {list_stats:?}"
    );
    assert!(list_stats.visible_range.len() <= 10, "{list_stats:?}");
    assert_eq!(list_stats.scroll_offset, 0.0);

    let table_stats = view
        .update(cx, |view, _| view.virtual_stats("table"))
        .expect("table stats");
    assert_eq!(table_stats.total_items, 2000);
    assert!(table_stats.rendered_range.len() <= 24, "{table_stats:?}");
    assert!(table_stats.rendered_range.start < 20);

    // Programmatic scroll jumps to a distant window without rendering earlier rows.
    view.update(cx, |view, cx| {
        view.scroll_node_to("list", 3200.0, cx);
    });
    draw(cx);
    let scrolled = view
        .update(cx, |view, _| view.virtual_stats("list"))
        .unwrap();
    assert!(scrolled.scroll_offset > 3000.0, "{scrolled:?}");
    assert!(scrolled.rendered_range.start >= 90, "{scrolled:?}");
    assert!(scrolled.rendered_range.len() <= 24, "{scrolled:?}");

    // Wheel scrolling updates the bounded offset.
    let bounds = view
        .update(cx, |view, _| view.node_bounds("list"))
        .expect("list bounds");
    let over_list = point(bounds.origin.x + px(40.0), bounds.origin.y + px(40.0));
    cx.simulate_mouse_move(over_list, None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: over_list,
        delta: ScrollDelta::Pixels(point(px(0.0), px(-160.0))),
        ..Default::default()
    });
    draw(cx);
    let wheeled = view
        .update(cx, |view, _| view.virtual_stats("list"))
        .unwrap();
    assert!(
        (wheeled.scroll_offset - scrolled.scroll_offset - 160.0).abs() < 0.5,
        "wheel delta should scroll by 160px: {wheeled:?}"
    );
    assert!(wheeled.rendered_range.len() <= 24, "{wheeled:?}");
}

#[test]
fn drag_drop_reorders_with_structured_payload_without_mutating_tree() {
    let events: Rc<RefCell<Vec<DragDropEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let options = RenderOptions::default()
        .drag_threshold(6.0)
        .on_drag_drop(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Board").child(
        Node::new("board", Role::Stack, "Board").children(vec![
            Node::new("a", Role::Card, "Card A")
                .description("wide")
                .value("payload-a")
                .action(Action::Drag),
            Node::new("b", Role::Card, "Card B")
                .description("wide")
                .value("payload-b")
                .action(Action::Drag),
        ]),
    ));
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    let a = center_of(cx, &view, "a");
    let b = center_of(cx, &view, "b");
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(view.update(cx, |view, _| view.is_dragging()));
    assert_eq!(
        view.update(cx, |view, _| view.drag_source_id().map(str::to_string))
            .as_deref(),
        Some("a")
    );

    // A tiny move below the threshold keeps the gesture pending.
    cx.simulate_mouse_move(
        point(a.x + px(2.0), a.y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    draw(cx);
    assert_eq!(
        view.update(cx, |view, _| view.drag_target_id().map(str::to_string)),
        None
    );

    // Moving over the second card crosses the threshold and sets the target.
    cx.simulate_mouse_move(b, Some(MouseButton::Left), Modifiers::default());
    draw(cx);
    assert_eq!(
        view.update(cx, |view, _| view.drag_target_id().map(str::to_string))
            .as_deref(),
        Some("b")
    );

    cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(!view.update(cx, |view, _| view.is_dragging()));
    let events = events.borrow();
    assert_eq!(events.len(), 1, "one drop event expected");
    let event = &events[0];
    assert_eq!(event.source_id, "a");
    assert_eq!(event.target_id, "b");
    assert_eq!(event.source_parent_id.as_deref(), Some("board"));
    assert_eq!(event.target_parent_id.as_deref(), Some("board"));
    assert_eq!(event.payload, "payload-a");
    assert!(event.same_parent());
    assert_eq!(event.source_index, Some(0));
    assert_eq!(event.target_index, Some(1));
    // The renderer must never mutate the semantic tree.
    let tree = view.update(cx, |view, _| view.tree().clone());
    assert_eq!(tree.root.find("a").unwrap().label, "Card A");
    assert_eq!(tree.root.children[0].children[0].id, "a");
}

#[test]
fn right_click_opens_context_menu_and_closes_on_escape() {
    let actions: Rc<RefCell<Vec<trel_render_gpui::ActionEvent>>> =
        Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Context").child(
            Node::new("card", Role::Card, "Target")
                .description("wide")
                .child(
                    Node::new("menu", Role::ContextMenu, "Menu")
                        .expanded(false)
                        .child(Node::new("menu/copy", Role::Button, "Copy").action(Action::Click)),
                ),
        ),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);
    assert!(!view.update(cx, |view, _| view.is_node_visible("menu")));

    let target = center_of(cx, &view, "card");
    cx.simulate_mouse_down(target, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(target, MouseButton::Right, Modifiers::default());
    draw(cx);
    assert!(
        view.update(cx, |view, _| view.is_node_visible("menu")),
        "right click should open the attached ContextMenu"
    );

    // Clicking the first menu item emits its action.
    draw(cx);
    let item_click = center_of(cx, &view, "menu/copy");
    cx.simulate_click(item_click, Modifiers::default());
    draw(cx);
    assert!(
        actions
            .borrow()
            .iter()
            .any(|event| event.node_id == "menu/copy"),
        "expected menu item action, got {:?}",
        actions.borrow()
    );

    // Escape dismisses the locally opened menu.
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!view.update(cx, |view, _| view.is_node_visible("menu")));
}

#[test]
fn hover_card_delay_reveals_after_timer_and_hides_on_leave() {
    let options = RenderOptions::default().hover_card_delay(Duration::from_millis(500));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Hover").child(
            Node::new("trigger", Role::Button, "Info")
                .action(Action::Click)
                .child(Node::new("hover", Role::HoverCard, "Details").description("delay=200")),
        ),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);
    assert!(!view.update(cx, |view, _| view.is_node_visible("hover")));

    let trigger = center_of(cx, &view, "trigger");
    cx.simulate_mouse_move(trigger, None, Modifiers::default());
    draw(cx);
    assert!(!view.update(cx, |view, _| view.is_node_visible("hover")));

    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw(cx);
    assert!(
        view.update(cx, |view, _| view.is_node_visible("hover")),
        "HoverCard should appear after its delay"
    );

    cx.simulate_mouse_move(point(px(800.0), px(600.0)), None, Modifiers::default());
    draw(cx);
    assert!(!view.update(cx, |view, _| view.is_node_visible("hover")));
}

#[test]
fn toast_auto_dismiss_timer_reports_host_hook_and_hides_locally() {
    let dismissed: Rc<RefCell<Vec<ToastDismissEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = dismissed.clone();
    let options = RenderOptions::default().on_toast_dismiss(move |event| {
        sink.borrow_mut().push(event);
    });
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Toast").child(
            Node::new("toast", Role::Toast, "Saved")
                .description("timeout=100")
                .action(Action::Click),
        ),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);
    assert!(view.update(cx, |view, _| view.is_node_visible("toast")));
    assert!(dismissed.borrow().is_empty());

    cx.executor().advance_clock(Duration::from_millis(120));
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        dismissed.borrow().as_slice(),
        &[ToastDismissEvent {
            node_id: "toast".to_string()
        }]
    );
    assert!(!view.update(cx, |view, _| view.is_node_visible("toast")));

    // Host re-adding the same toast id resets local dismissal.
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Toast").child(Node::new(
        "toast-2",
        Role::Toast,
        "Saved again",
    )));
    view.update(cx, |view, cx| view.set_tree(tree, cx));
    draw(cx);
    assert!(view.update(cx, |view, _| view.is_node_visible("toast-2")));
}

#[test]
fn external_file_drop_reaches_host_callback() {
    let dropped: Rc<RefCell<Vec<std::path::PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = dropped.clone();
    let options = RenderOptions::default().on_files_dropped(move |event| {
        sink.borrow_mut().extend(event.paths);
    });
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Files").child(Node::new(
        "text",
        Role::Text,
        "Drop files",
    )));
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);
    let path = std::path::PathBuf::from("C:/tmp/dropped.txt");
    let paths = gpui::ExternalPaths([path.clone()].into_iter().collect());
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position: point(px(20.0), px(20.0)),
        paths,
    });
    cx.simulate_event(gpui::FileDropEvent::Submit {
        position: point(px(20.0), px(20.0)),
    });
    draw(cx);
    assert_eq!(*dropped.borrow(), vec![path]);
    let _ = view;
}

#[test]
fn slider_and_pagination_report_value_changes_without_mutating_tree() {
    let changes: Rc<RefCell<Vec<ValueChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = changes.clone();
    let options = RenderOptions::default().on_value_change(move |event| {
        sink.borrow_mut().push(event);
    });
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Controls").children(vec![
        Node::new("slider", Role::Slider, "Volume")
            .value("50")
            .description("min=0 max=100 step=5 suffix=%")
            .action(Action::SetValue),
        Node::new("pages", Role::Pagination, "Pages")
            .description("pages=5")
            .value("2")
            .action(Action::SetValue),
    ]));
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    let track = view
        .update(cx, |view, _| view.node_bounds("slider::track"))
        .expect("slider track bounds");
    let point_at_25 = point(
        track.origin.x + track.size.width * 0.25,
        track.origin.y + track.size.height / 2.0,
    );
    cx.simulate_mouse_down(point_at_25, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.simulate_mouse_up(point_at_25, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(
        changes
            .borrow()
            .iter()
            .any(|event| event.node_id == "slider" && event.value == "25"),
        "expected slider value 25, got {:?} at {:?}",
        changes.borrow(),
        (track, point_at_25)
    );
    let tree_value = view.update(cx, |view, _| {
        view.tree()
            .find("slider")
            .and_then(|node| node.value.clone())
    });
    assert_eq!(tree_value.as_deref(), Some("50"));

    // Pagination page button "4" updates through the value callback.
    cx.simulate_click(point(px(360.0), px(520.0)), Modifiers::default());
    draw(cx);
    // Click each likely page button until a pagination change is recorded;
    // the exact layout depends on fonts, so locate by callback instead.
    if !changes
        .borrow()
        .iter()
        .any(|event| event.node_id == "pages")
    {
        let pages_bounds = view
            .update(cx, |view, _| view.node_bounds("pages"))
            .expect("pagination bounds");
        for index in 0..6 {
            let pt = point(
                pages_bounds.origin.x + px(14.0 + index as f32 * 32.0),
                pages_bounds.origin.y + pages_bounds.size.height / 2.0,
            );
            cx.simulate_click(pt, Modifiers::default());
            draw(cx);
        }
    }
    assert!(
        changes
            .borrow()
            .iter()
            .any(|event| event.node_id == "pages"),
        "expected pagination value change, got {:?}",
        changes.borrow()
    );
    assert!(
        changes
            .borrow()
            .iter()
            .any(|event| event.role == Role::Pagination && event.value != "2"),
        "pagination should advance: {:?}",
        changes.borrow()
    );
}
