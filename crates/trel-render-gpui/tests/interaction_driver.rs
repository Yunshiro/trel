//! Native interaction test driver coverage on GPUI's mock platform.
//!
//! Complements the existing `interaction.rs` / `advanced.rs` tests with a
//! reusable [`support::Driver`] and focused end-to-end scenarios for pointer
//! drag/reorder, wheel/virtual-list scrolling (no built-in inertia), keyboard
//! navigation/focus trap, IME composition handler, context menu overlay and
//! external file drop / file dialog hooks. Everything runs headless without a
//! GPU or display.

mod support;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    point, px, size, Bounds, EntityInputHandler, ExternalPaths, FileDropEvent, Modifiers,
    MouseButton, ScrollDelta,
};
use support::Driver;
use trel_core::{Action, DragPhase, HostEvent, Node, NodeState, Role, SemanticTree};
use trel_render_gpui::{
    pick_files, ActionEvent, DragDropEvent, FileDialogOptions, FileDialogResult, RenderOptions,
    TextChangeEvent,
};

#[test]
fn pointer_drag_reorders_and_respects_threshold_and_cancel() {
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
            Node::new("c", Role::Card, "Card C")
                .description("wide")
                .value("payload-c")
                .action(Action::Drag),
        ]),
    ));
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();

    // Below-threshold movement is a pending press, not a drag-and-drop.
    let a = driver.center_of("a");
    driver.mouse_down(a);
    assert!(driver.is_dragging());
    assert_eq!(driver.drag_source_id().as_deref(), Some("a"));
    driver.mouse_move(point(a.x + px(2.0), a.y), Some(MouseButton::Left));
    assert_eq!(driver.drag_target_id(), None);
    driver.mouse_up(point(a.x + px(2.0), a.y));
    assert!(!driver.is_dragging());
    assert!(events.borrow().is_empty(), "no drop below threshold");

    // Full drag from A to C produces one structured payload.
    driver.drag_between("a", "c");
    assert!(!driver.is_dragging());
    let recorded = events.borrow();
    assert_eq!(recorded.len(), 1, "one drop event expected: {recorded:?}");
    let event = &recorded[0];
    assert_eq!(event.source_id, "a");
    assert_eq!(event.source_role, Role::Card);
    assert_eq!(event.target_id, "c");
    assert_eq!(event.target_role, Role::Card);
    assert_eq!(event.source_parent_id.as_deref(), Some("board"));
    assert_eq!(event.target_parent_id.as_deref(), Some("board"));
    assert_eq!(event.source_index, Some(0));
    assert_eq!(event.target_index, Some(2));
    assert_eq!(event.payload, "payload-a");
    assert!(event.same_parent());
    drop(recorded);

    // The renderer never mutates the host tree; the host applies the reorder.
    let tree_after = driver
        .view
        .update(&mut driver.cx, |view, _| view.tree().clone());
    assert_eq!(tree_after.root.find("a").unwrap().label, "Card A");
    assert_eq!(
        tree_after.root.children[0].children[0].id, "a",
        "tree order must remain unchanged until the host reorders it"
    );

    // A second drag works after the first completion (state was reset).
    driver.drag_between("c", "b");
    let recorded = events.borrow();
    assert_eq!(recorded.len(), 2, "second drop expected: {recorded:?}");
    assert_eq!(recorded[1].source_id, "c");
    assert_eq!(recorded[1].target_id, "b");
    assert_eq!(recorded[1].payload, "payload-c");
}

#[test]
fn wheel_scrolls_virtual_list_clamps_and_has_no_builtin_inertia() {
    let items: Vec<Node> = (0..300)
        .map(|index| {
            Node::new(
                format!("row-{index}"),
                Role::ListItem,
                format!("Row {index}"),
            )
        })
        .collect();
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Wheel").child(
            Node::new("list", Role::List, "Items")
                .description("virtual max-h=120 item-h=28")
                .children(items),
        ),
    );
    let mut driver = Driver::open(tree, &RenderOptions::default());
    driver.draw_until_settled();
    let list_center = driver.center_of("list");

    let initial = driver.virtual_stats("list");
    assert_eq!(initial.total_items, 300);
    assert_eq!(initial.scroll_offset, 0.0);
    assert!(initial.rendered_range.len() <= 24, "{initial:?}");

    // Pixel deltas and line deltas (24px per line) both update the offset;
    // negative y scrolls down (GPUI convention, positive delta scrolls up).
    driver.wheel(list_center, ScrollDelta::Pixels(point(px(0.0), px(-56.0))));
    let pixel_scrolled = driver.virtual_stats("list");
    assert!(
        (pixel_scrolled.scroll_offset - 56.0).abs() < 0.5,
        "{pixel_scrolled:?}"
    );
    driver.wheel(list_center, ScrollDelta::Lines(point(0.0, -2.0)));
    let line_scrolled = driver.virtual_stats("list");
    assert!(
        (line_scrolled.scroll_offset - pixel_scrolled.scroll_offset - 48.0).abs() < 0.5,
        "{line_scrolled:?}"
    );

    // Overscrolling in both directions is clamped to [0, max_offset]. Layout
    // probes may refine measured row heights near the bottom, so issue a
    // second overscroll after settling and assert the final clamped offset.
    driver.wheel(
        list_center,
        ScrollDelta::Pixels(point(px(0.0), px(-1_000_000.0))),
    );
    driver.wheel(
        list_center,
        ScrollDelta::Pixels(point(px(0.0), px(-1_000_000.0))),
    );
    let bottom = driver.virtual_stats("list");
    assert!(bottom.scroll_offset >= 0.0);
    assert!(
        (bottom.scroll_offset - bottom.max_offset).abs() < 0.5,
        "expected clamp at max_offset: {bottom:?}"
    );
    assert_eq!(bottom.visible_range.end, bottom.total_items);
    assert!(bottom.rendered_range.len() <= 24, "{bottom:?}");
    driver.wheel(
        list_center,
        ScrollDelta::Pixels(point(px(0.0), px(1_000_000.0))),
    );
    let top = driver.virtual_stats("list");
    assert_eq!(top.scroll_offset, 0.0);
    assert_eq!(top.rendered_range.start, 0);

    // There is no custom inertial/kinetic scroll timer: advancing the virtual
    // clock leaves the offset untouched (trackpad momentum is owned by GPUI /
    // the platform, not the renderer).
    driver.wheel(list_center, ScrollDelta::Pixels(point(px(0.0), px(-112.0))));
    let before_wait = driver.virtual_stats("list");
    driver.advance_clock(750);
    let after_wait = driver.virtual_stats("list");
    assert_eq!(before_wait.scroll_offset, after_wait.scroll_offset);
    assert_eq!(before_wait.rendered_range, after_wait.rendered_range);

    // Programmatic scrolling uses the same clamped model.
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("list", 1_000_000.0, cx);
    });
    driver.draw();
    let programmatic = driver.virtual_stats("list");
    assert!(
        (programmatic.scroll_offset - programmatic.max_offset).abs() < 0.5,
        "{programmatic:?}"
    );
    assert!(programmatic.rendered_range.len() <= 24, "{programmatic:?}");
    assert_eq!(programmatic.visible_range.end, programmatic.total_items);
}

#[test]
fn keyboard_navigation_roving_tabs_focus_trap_and_activation() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let initial = SemanticTree::new(Node::new("window", Role::Window, "Keyboard").children(vec![
        Node::new("trigger", Role::Button, "Open").action(Action::Click),
        Node::new("tabs", Role::TabList, "Views").children(vec![
            Node::new("t1", Role::Tab, "One").selected(true).action(Action::Select),
            Node::new("t2", Role::Tab, "Two").action(Action::Select),
            Node::new("t3", Role::Tab, "Three").action(Action::Select),
        ]),
        Node::new("field", Role::TextInput, "Name").value(""),
    ]));
    let modal = SemanticTree::new(Node::new("window", Role::Window, "Keyboard").children(vec![
        Node::new("trigger", Role::Button, "Open").action(Action::Click),
        Node::new("tabs", Role::TabList, "Views").children(vec![
            Node::new("t1", Role::Tab, "One").selected(true).action(Action::Select),
            Node::new("t2", Role::Tab, "Two").action(Action::Select),
            Node::new("t3", Role::Tab, "Three").action(Action::Select),
        ]),
        Node::new("field", Role::TextInput, "Name").value(""),
        Node::new("dialog", Role::Dialog, "Edit").children(vec![
            Node::new("dialog/name", Role::TextInput, "Name").value("Ada"),
            Node::new("dialog/cancel", Role::Button, "Cancel").action(Action::Click),
            Node::new("dialog/ok", Role::Button, "OK").action(Action::Click),
        ]),
    ]));
    let mut driver = Driver::open(initial, &options);
    driver.draw_until_settled();

    // Tab/Shift-Tab traverse focusable controls; TabList contributes only its
    // selected roving tab stop.
    driver.click_node("trigger");
    assert_eq!(driver.focused().as_deref(), Some("trigger"));
    driver.keystrokes("tab");
    assert_eq!(driver.focused().as_deref(), Some("t1"));
    driver.keystrokes("tab");
    assert_eq!(driver.focused().as_deref(), Some("field"));
    driver.keystrokes("shift-tab");
    assert_eq!(driver.focused().as_deref(), Some("t1"));

    // Roving arrow/Home/End navigation within the TabList.
    driver.keystrokes("right");
    assert_eq!(driver.focused().as_deref(), Some("t2"));
    driver.keystrokes("end");
    assert_eq!(driver.focused().as_deref(), Some("t3"));
    driver.keystrokes("right");
    assert_eq!(driver.focused().as_deref(), Some("t1"));
    driver.keystrokes("left");
    assert_eq!(driver.focused().as_deref(), Some("t3"));
    driver.keystrokes("home");
    assert_eq!(driver.focused().as_deref(), Some("t1"));
    driver.keystrokes("enter");
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "t1".to_string(),
            role: Role::Tab,
            action: Action::Select,
            arg: None,
        })
    );

    // Space also activates a focused button; focus the trigger first.
    driver.keystrokes("shift-tab");
    assert_eq!(driver.focused().as_deref(), Some("trigger"));
    driver.keystrokes("space");
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "trigger".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );

    // Opening a host-driven modal moves focus inside, traps Tab and restores
    // the previous focus on Escape (emitting the cancel action).
    driver.set_tree(modal);
    driver.draw();
    assert_eq!(driver.focused().as_deref(), Some("dialog/name"));
    driver.keystrokes("tab");
    assert_eq!(driver.focused().as_deref(), Some("dialog/cancel"));
    driver.keystrokes("tab");
    assert_eq!(driver.focused().as_deref(), Some("dialog/ok"));
    driver.keystrokes("tab");
    assert_eq!(driver.focused().as_deref(), Some("dialog/name"));
    driver.keystrokes("escape");
    assert_eq!(driver.focused().as_deref(), Some("trigger"));
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "dialog/cancel".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );
}

#[test]
fn ime_composition_handler_tracks_surrogates_and_commit_unmark() {
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = changes.clone();
    let options =
        RenderOptions::default().on_text_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "IME").children(vec![
        Node::new("name", Role::TextInput, "Name").value("A\u{1f600}B"),
        Node::new("other", Role::TextInput, "Other").value("x"),
    ]));
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    driver.click_node("name");
    assert_eq!(driver.focused().as_deref(), Some("name"));
    assert_eq!(driver.text_value("name").as_deref(), Some("A\u{1f600}B"));

    // Replace the emoji (UTF-16 range 1..3) with a preedit character.
    driver.cx.update(|window, cx| {
        driver.view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(1..3), "\u{4f60}", Some(0..1), window, cx);
        });
    });
    driver.draw();
    assert_eq!(driver.text_value("name").as_deref(), Some("A\u{4f60}B"));
    assert_eq!(
        changes.borrow().last(),
        Some(&TextChangeEvent {
            node_id: "name".to_string(),
            text: "A\u{4f60}B".to_string(),
            composing: true,
        })
    );
    let marked = driver.cx.update(|window, cx| {
        driver
            .view
            .update(cx, |view, cx| view.marked_text_range(window, cx))
    });
    assert_eq!(marked, Some(1..2));

    // Update the marked region with a multi-scalar preedit.
    driver.cx.update(|window, cx| {
        driver.view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(
                Some(1..2),
                "\u{4f60}\u{597d}",
                Some(0..2),
                window,
                cx,
            );
        });
    });
    driver.draw();
    assert_eq!(
        driver.text_value("name").as_deref(),
        Some("A\u{4f60}\u{597d}B")
    );
    let marked = driver.cx.update(|window, cx| {
        driver
            .view
            .update(cx, |view, cx| view.marked_text_range(window, cx))
    });
    assert_eq!(marked, Some(1..3));
    let bounds = driver.cx.update(|window, cx| {
        driver.view.update(cx, |view, cx| {
            view.bounds_for_range(
                0..1,
                Bounds::new(point(px(10.0), px(20.0)), size(px(240.0), px(32.0))),
                window,
                cx,
            )
        })
    });
    let bounds = bounds.expect("caret bounds for IME candidate window");
    assert!(bounds.size.height.as_f32() > 0.0);

    // Moving focus cancels the mark on the old field without discarding its draft.
    driver.click_node("other");
    assert_eq!(driver.focused().as_deref(), Some("other"));
    assert_eq!(
        driver.text_value("name").as_deref(),
        Some("A\u{4f60}\u{597d}B")
    );
    driver.click_node("name");
    let marked = driver.cx.update(|window, cx| {
        driver
            .view
            .update(cx, |view, cx| view.marked_text_range(window, cx))
    });
    assert_eq!(marked, None, "focus change must unmark composition");

    // New composition followed by unmark_text commits it to the host callback.
    driver.cx.update(|window, cx| {
        driver.view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(4..4), "\u{5427}", Some(0..1), window, cx);
        });
    });
    driver.draw();
    let composing = changes.borrow().last().cloned().expect("composition event");
    assert_eq!(
        composing,
        TextChangeEvent {
            node_id: "name".to_string(),
            text: "A\u{4f60}\u{597d}B\u{5427}".to_string(),
            composing: true,
        }
    );
    driver.cx.update(|window, cx| {
        driver
            .view
            .update(cx, |view, cx| view.unmark_text(window, cx));
    });
    driver.draw();
    assert_eq!(
        changes.borrow().last(),
        Some(&TextChangeEvent {
            node_id: "name".to_string(),
            text: "A\u{4f60}\u{597d}B\u{5427}".to_string(),
            composing: false,
        })
    );
    let marked = driver.cx.update(|window, cx| {
        driver
            .view
            .update(cx, |view, cx| view.marked_text_range(window, cx))
    });
    assert_eq!(marked, None);
    // Host tree remains untouched.
    let tree_value = driver.view.update(&mut driver.cx, |view, _| {
        view.tree().find("name").and_then(|node| node.value.clone())
    });
    assert_eq!(tree_value.as_deref(), Some("A\u{1f600}B"));
}

#[test]
fn context_menu_opens_at_pointer_navigates_and_dismisses() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Context").children(vec![
        Node::new("anchor", Role::Button, "Anchor").action(Action::Click),
        Node::new("card", Role::Card, "Target")
            .description("wide")
            .child(
                Node::new("menu", Role::ContextMenu, "Menu")
                    .expanded(false)
                    .children(vec![
                        Node::new("menu/copy", Role::Button, "Copy").action(Action::Click),
                        Node::new("menu/paste", Role::Button, "Paste").action(Action::Click),
                    ]),
            ),
    ]));
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    assert!(!driver.is_node_visible("menu"));

    // Focus the anchor, then right-click opens the attached ContextMenu
    // locally (host tree untouched).
    driver.click_node("anchor");
    assert_eq!(driver.focused().as_deref(), Some("anchor"));
    driver.right_click_node("card");
    assert!(driver.is_node_visible("menu"));
    let menu_bounds = driver.bounds("menu");
    let window_size = driver.cx.update(|window, _| window.viewport_size());
    assert!(menu_bounds.origin.x >= px(0.0) && menu_bounds.origin.y >= px(0.0));
    assert!(menu_bounds.origin.x + menu_bounds.size.width <= window_size.width + px(0.5));
    assert!(menu_bounds.origin.y + menu_bounds.size.height <= window_size.height + px(0.5));

    // Escape while a control is focused dismisses the locally opened overlay
    // (focus traversal only includes host-expanded menus, since the semantic
    // tree is the source of truth for visibility).
    driver.keystrokes("escape");
    assert!(!driver.is_node_visible("menu"));

    // A click outside the menu dismisses it without inventing actions.
    let before = actions.borrow().len();
    driver.right_click_node("card");
    assert!(driver.is_node_visible("menu"));
    let outside = point(px(860.0), px(660.0));
    driver.cx.simulate_click(outside, Modifiers::default());
    driver.draw();
    assert!(!driver.is_node_visible("menu"));
    assert_eq!(actions.borrow().len(), before);

    // With a host-expanded ContextMenu, Tab/arrow/Enter keyboard navigation
    // reaches the menu items and emits their action.
    let expanded_tree =
        SemanticTree::new(Node::new("window", Role::Window, "Context").children(vec![
        Node::new("anchor", Role::Button, "Anchor").action(Action::Click),
        Node::new("card", Role::Card, "Target")
            .description("wide")
            .child(
                Node::new("menu", Role::ContextMenu, "Menu")
                    .expanded(true)
                    .children(vec![
                        Node::new("menu/copy", Role::Button, "Copy").action(Action::Click),
                        Node::new("menu/paste", Role::Button, "Paste").action(Action::Click),
                    ]),
            ),
    ]));
    // Removing the menu node once clears local dismissal from the earlier
    // right-click dismissal (the renderer keeps local dismissal keyed by id).
    // Focus the anchor while no menu is present, then host-expand the menu so
    // the outside click does not dismiss it.
    let reset = SemanticTree::new(
        Node::new("window", Role::Window, "Context")
            .child(Node::new("anchor", Role::Button, "Anchor").action(Action::Click)),
    );
    driver.set_tree(reset);
    driver.click_node("anchor");
    assert_eq!(driver.focused().as_deref(), Some("anchor"));
    driver.set_tree(expanded_tree);
    assert!(driver.is_node_visible("menu"));
    assert_eq!(driver.focused().as_deref(), Some("anchor"));
    driver.keystrokes("tab");
    assert_eq!(driver.focused().as_deref(), Some("menu/copy"));
    driver.keystrokes("down");
    assert_eq!(driver.focused().as_deref(), Some("menu/paste"));
    driver.keystrokes("enter");
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "menu/paste".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );
    // The renderer did not mutate the host tree's expanded state.
    let expanded = driver.view.update(&mut driver.cx, |view, _| {
        view.tree()
            .find("menu")
            .and_then(|node| node.state.expanded)
    });
    assert_eq!(expanded, Some(true));
}

#[test]
fn external_file_drop_and_file_dialog_hooks() {
    let dropped: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = dropped.clone();
    let options = RenderOptions::default().on_files_dropped(move |event| {
        sink.borrow_mut().extend(event.paths);
    });
    let upload_state = NodeState {
        drop_target: true,
        ..NodeState::default()
    };
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Files")
            .child(Node::new("upload", Role::Upload, "Drop files").with_state(upload_state)),
    );
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    let target = driver.center_of("upload");

    // Enter -> Pending -> Submit delivers the file paths once.
    let first = PathBuf::from("C:/tmp/first.txt");
    let second = PathBuf::from("C:/tmp/second.png");
    let paths = ExternalPaths([first.clone(), second.clone()].into_iter().collect());
    driver.cx.simulate_event(FileDropEvent::Entered {
        position: target,
        paths,
    });
    driver.draw();
    driver
        .cx
        .simulate_event(FileDropEvent::Pending { position: target });
    driver.draw();
    driver
        .cx
        .simulate_event(FileDropEvent::Submit { position: target });
    driver.draw();
    assert_eq!(*dropped.borrow(), vec![first.clone(), second.clone()]);

    // Enter -> Exited -> Submit cancels the drag and must not call the hook.
    let cancelled = PathBuf::from("C:/tmp/cancelled.txt");
    driver.cx.simulate_event(FileDropEvent::Entered {
        position: target,
        paths: ExternalPaths([cancelled].into_iter().collect()),
    });
    driver.draw();
    driver.cx.simulate_event(FileDropEvent::Exited);
    driver.draw();
    driver
        .cx
        .simulate_event(FileDropEvent::Submit { position: target });
    driver.draw();
    assert_eq!(*dropped.borrow(), vec![first, second]);

    // Upload node state in the host tree is preserved (renderer never mutates it).
    let drop_target = driver.view.update(&mut driver.cx, |view, _| {
        view.tree()
            .find("upload")
            .map(|node| node.state.drop_target)
    });
    assert_eq!(drop_target, Some(true));

    // File dialog helper: selected, cancelled, and empty selection.
    let result: Rc<RefCell<Option<FileDialogResult>>> = Rc::new(RefCell::new(None));
    let result_sink = result.clone();
    driver.cx.update(|_, cx| {
        let task = pick_files(
            cx,
            FileDialogOptions::open_files(true).prompt("Pick files"),
            move |value| *result_sink.borrow_mut() = Some(value),
        );
        task.detach();
    });
    let picked = vec![PathBuf::from("C:/tmp/a.txt"), PathBuf::from("C:/tmp/b.txt")];
    driver
        .cx
        .simulate_path_prompt_response(move |_| Some(picked.clone()));
    driver.cx.run_until_parked();
    assert_eq!(
        *result.borrow(),
        Some(FileDialogResult::Selected(vec![
            PathBuf::from("C:/tmp/a.txt"),
            PathBuf::from("C:/tmp/b.txt"),
        ]))
    );

    let result_sink = result.clone();
    driver.cx.update(|_, cx| {
        let task = pick_files(cx, FileDialogOptions::pick_directory(), move |value| {
            *result_sink.borrow_mut() = Some(value);
        });
        task.detach();
    });
    driver.cx.simulate_path_prompt_response(|_| None);
    driver.cx.run_until_parked();
    assert_eq!(*result.borrow(), Some(FileDialogResult::Cancelled));

    let _ = driver.window;
}

#[test]
fn drag_drop_bridges_to_core_host_event_with_multi_select() {
    let drops: Rc<RefCell<Vec<DragDropEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let host_events: Rc<RefCell<Vec<HostEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let drop_sink = drops.clone();
    let host_sink = host_events.clone();
    let options = RenderOptions::default()
        .on_drag_drop(move |event| drop_sink.borrow_mut().push(event))
        .forward_drag_drop_to_host_event(move |event| host_sink.borrow_mut().push(event));
    let card = |id: &str, selected: bool| {
        Node::new(id, Role::Card, format!("Card {id}"))
            .description("wide")
            .value(format!("payload-{id}"))
            .selected(selected)
            .action(Action::Drag)
    };
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Board").child(
        Node::new("board", Role::Stack, "Board").children(vec![
            card("a", true),
            card("b", true),
            card("c", false),
            card("d", false),
        ]),
    ));
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    driver.drag_between("a", "d");
    let recorded = drops.borrow();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].selected_ids, vec!["a", "b"]);
    let payload = recorded[0].to_payload();
    assert!(payload.is_multi_select());
    assert_eq!(payload.selected_ids, vec!["a", "b"]);
    let host = host_events.borrow();
    assert_eq!(host.len(), 1);
    match &host[0] {
        HostEvent::Drag {
            phase,
            payload: inner,
        } => {
            assert_eq!(*phase, DragPhase::Drop);
            assert_eq!(inner, &payload);
            assert_eq!(inner.target_id.as_deref(), Some("d"));
            assert_eq!(inner.source_parent_id.as_deref(), Some("board"));
        }
        other => panic!("expected HostEvent::Drag, got {other:?}"),
    }
    drop(recorded);
    drop(host);

    // Unselected single-item drag keeps the legacy shape (empty selected_ids).
    driver.drag_between("c", "d");
    let recorded = drops.borrow();
    assert_eq!(recorded.len(), 2);
    assert!(recorded[1].selected_ids.is_empty());
    assert!(!recorded[1].to_payload().is_multi_select());
    let host = host_events.borrow();
    match &host[1] {
        HostEvent::Drag { payload, .. } => {
            assert!(payload.selected_ids.is_empty());
            assert_eq!(payload.source_id, "c");
        }
        other => panic!("expected HostEvent::Drag, got {other:?}"),
    }
}

#[test]
fn menu_keyboard_enters_cascading_submenu_and_typeahead_selects() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Menu").child(
        Node::new("menu", Role::PopupMenu, "Menu").children(vec![
            Node::new("menu/copy", Role::Button, "Copy").action(Action::Click),
            Node::new("menu/more", Role::Button, "More").children(vec![
                Node::new("menu/sub", Role::Button, "Sub action").action(Action::Click),
                Node::new("menu/sub2", Role::Button, "Sub two").action(Action::Click),
            ]),
            Node::new("menu/paste", Role::Button, "Paste").action(Action::Click),
            Node::new("menu/print", Role::Button, "Print").action(Action::Click),
        ]),
    ));
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    driver.click_node("menu/copy");
    assert_eq!(driver.focused().as_deref(), Some("menu/copy"));

    // Typeahead picks the first P item and repeated P cycles to the next.
    driver.keystrokes("p");
    assert_eq!(driver.focused().as_deref(), Some("menu/paste"));
    driver.keystrokes("p");
    assert_eq!(driver.focused().as_deref(), Some("menu/print"));

    // Rove to the submenu parent, open with Right and move inside it.
    driver.keystrokes("home");
    assert_eq!(driver.focused().as_deref(), Some("menu/copy"));
    driver.keystrokes("down");
    assert_eq!(driver.focused().as_deref(), Some("menu/more"));
    driver.keystrokes("right");
    assert_eq!(driver.focused().as_deref(), Some("menu/sub"));
    driver.keystrokes("down");
    assert_eq!(driver.focused().as_deref(), Some("menu/sub2"));
    driver.keystrokes("up");
    assert_eq!(driver.focused().as_deref(), Some("menu/sub"));
    // Left closes the submenu and restores focus to the parent entry.
    driver.keystrokes("left");
    assert_eq!(driver.focused().as_deref(), Some("menu/more"));
    // Enter on a submenu parent also opens it; Enter on the leaf activates.
    driver.keystrokes("enter");
    assert_eq!(driver.focused().as_deref(), Some("menu/sub"));
    driver.keystrokes("enter");
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "menu/sub".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );
    // Roving in the submenu stays inside its children while open; closing
    // returns to the root list.
    driver.keystrokes("right"); // leaf has no submenu, ignored
    assert_eq!(driver.focused().as_deref(), Some("menu/sub"));
    driver.keystrokes("left");
    driver.keystrokes("down");
    assert_eq!(driver.focused().as_deref(), Some("menu/paste"));
}

#[test]
fn opt_in_kinetic_scroll_continues_after_wheel_then_settles() {
    let items: Vec<Node> = (0..300)
        .map(|index| {
            Node::new(
                format!("row-{index}"),
                Role::ListItem,
                format!("Row {index}"),
            )
        })
        .collect();
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Kinetic").child(
            Node::new("list", Role::List, "Items")
                .description("virtual max-h=120 item-h=28")
                .children(items),
        ),
    );
    let mut driver = Driver::open(tree, &RenderOptions::default().kinetic_scroll(true));
    driver.draw_until_settled();
    let list_center = driver.center_of("list");
    driver.wheel(list_center, ScrollDelta::Pixels(point(px(0.0), px(-56.0))));
    let immediate = driver.virtual_stats("list").scroll_offset;
    assert!((immediate - 56.0).abs() < 0.5, "{immediate}");
    for _ in 0..40 {
        driver.advance_clock(16);
    }
    let settled = driver.virtual_stats("list").scroll_offset;
    assert!(
        settled > immediate + 10.0,
        "kinetic tail should advance past wheel delta: {immediate} -> {settled}"
    );
    // Once settled, further clock ticks do not move the list.
    for _ in 0..10 {
        driver.advance_clock(50);
    }
    let after = driver.virtual_stats("list").scroll_offset;
    assert!(
        (after - settled).abs() < 1.0,
        "kinetic motion must settle: {settled} -> {after}"
    );
}

#[test]
fn rich_text_streaming_cache_feeds_appended_delta_incrementally() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Chat")
            .child(Node::new("rich", Role::RichText, "Chat").value("# Title\n\nHello")),
    );
    let mut driver = Driver::open(tree, &RenderOptions::default());
    driver.draw_until_settled();
    let initial = driver
        .view
        .update(&mut driver.cx, |view, _| view.rich_cache_stats("rich"))
        .expect("rich cache stats after render");
    assert_eq!(initial.full_parses, 1);
    assert_eq!(initial.incremental_feeds, 0);

    let updated = SemanticTree::new(Node::new("window", Role::Window, "Chat").child(
        Node::new("rich", Role::RichText, "Chat").value("# Title\n\nHello world\n\n- item"),
    ));
    driver.set_tree(updated);
    driver.draw();
    let stats = driver
        .view
        .update(&mut driver.cx, |view, _| view.rich_cache_stats("rich"))
        .expect("rich cache stats after append");
    assert_eq!(stats.full_parses, 1, "append must not reparse from scratch");
    assert!(stats.incremental_feeds >= 1);
    assert!(stats.appended_bytes > 0);

    // Non-append replacement resets with one full parse.
    let replaced = SemanticTree::new(
        Node::new("window", Role::Window, "Chat")
            .child(Node::new("rich", Role::RichText, "Chat").value("Replaced")),
    );
    driver.set_tree(replaced);
    driver.draw();
    let reset = driver
        .view
        .update(&mut driver.cx, |view, _| view.rich_cache_stats("rich"))
        .unwrap();
    assert_eq!(reset.full_parses, 2);
}
