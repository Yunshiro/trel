//! Tests for the final role set, local interaction previews, cascading
//! submenus, chat folds, upload drop wiring, hover/toast timers, shortcuts and
//! layout constraints.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    point, px, size, ExternalPaths, FileDropEvent, Modifiers, MouseButton, TestAppContext,
    VisualTestContext,
};
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{
    chat_fold_key, ActionEvent, FilesDroppedEvent, RenderOptions, Shortcut, ShortcutEvent,
    ShortcutRegistry, ToastDismissEvent, TrelView, ValueChangeEvent,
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

fn bounds_of(
    cx: &mut VisualTestContext,
    view: &gpui::Entity<TrelView>,
    id: &str,
) -> gpui::Bounds<gpui::Pixels> {
    view.update(cx, |view, _| view.node_bounds(id))
        .unwrap_or_else(|| panic!("missing bounds for {id}"))
}

fn center_of(
    cx: &mut VisualTestContext,
    view: &gpui::Entity<TrelView>,
    id: &str,
) -> gpui::Point<gpui::Pixels> {
    let bounds = bounds_of(cx, view, id);
    point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    )
}

#[test]
fn local_toggle_previews_for_checkbox_switch_radio_and_combobox() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let values: Rc<RefCell<Vec<ValueChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let action_sink = actions.clone();
    let value_sink = values.clone();
    let options = RenderOptions::default()
        .on_action(move |event| action_sink.borrow_mut().push(event))
        .on_value_change(move |event| value_sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Controls").children(vec![
        Node::new("cb", Role::Checkbox, "Remember").action(Action::Click),
        Node::new("sw", Role::Switch, "Notify").action(Action::Click),
        Node::new("r1", Role::Radio, "One")
            .checked(true)
            .action(Action::Click),
        Node::new("r2", Role::Radio, "Two")
            .checked(false)
            .action(Action::Click),
        Node::new("combo", Role::Combobox, "Status")
            .value("A")
            .description("Options: A, B, C")
            .action(Action::SetValue),
    ]));
    let (view, mut cx) = open_view(tree, &options);
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);

    let cb = center_of(&mut cx, &view, "cb");
    cx.simulate_click(cb, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_checked("cb")),
        Some(true)
    );
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .tree()
            .find("cb")
            .unwrap()
            .state
            .checked),
        None,
        "renderer must never mutate the semantic tree"
    );
    assert!(values
        .borrow()
        .iter()
        .any(|event| event.node_id == "cb" && event.value == "true"));
    assert!(actions
        .borrow()
        .iter()
        .any(|event| event.node_id == "cb" && event.action == Action::Click));

    let sw = center_of(&mut cx, &view, "sw");
    cx.simulate_click(sw, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_checked("sw")),
        Some(true)
    );
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .tree()
            .find("sw")
            .unwrap()
            .state
            .checked),
        None
    );

    let r2 = center_of(&mut cx, &view, "r2");
    cx.simulate_click(r2, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_checked("r2")),
        Some(true)
    );
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_checked("r1")),
        Some(false)
    );

    let combo = center_of(&mut cx, &view, "combo");
    cx.simulate_click(combo, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .control_value("combo")
            .map(str::to_string)),
        Some("B".to_string())
    );
    cx.simulate_click(combo, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .control_value("combo")
            .map(str::to_string)),
        Some("C".to_string())
    );
    assert!(actions
        .borrow()
        .iter()
        .any(|event| event.node_id == "combo" && event.action == Action::SetValue));
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .tree()
            .find("combo")
            .unwrap()
            .value
            .clone()),
        Some("A".to_string())
    );

    // Host update wins and drops the local preview.
    let updated = SemanticTree::new(Node::new("window", Role::Window, "Controls").children(vec![
        Node::new("cb", Role::Checkbox, "Remember")
            .checked(true)
            .action(Action::Click),
        Node::new("sw", Role::Switch, "Notify").action(Action::Click),
        Node::new("r1", Role::Radio, "One").checked(true),
        Node::new("r2", Role::Radio, "Two").checked(false),
        Node::new("combo", Role::Combobox, "Status")
            .value("B")
            .description("Options: A, B, C"),
    ]));
    view.update(&mut cx, |view, cx| view.set_tree(updated, cx));
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_checked("cb")),
        Some(true)
    );
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .tree()
            .find("cb")
            .unwrap()
            .state
            .checked),
        Some(true)
    );
}

#[test]
fn scrollbar_rating_carousel_color_expansion_and_tree_update_locally() {
    let values: Rc<RefCell<Vec<ValueChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = values.clone();
    let options =
        RenderOptions::default().on_value_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Values").children(vec![
        Node::new("scroll", Role::Scrollbar, "Scroll")
            .value("0.0")
            .action(Action::SetValue),
        Node::new("rating", Role::Rating, "Score")
            .value("2")
            .description("max=5")
            .action(Action::SetValue),
        Node::new("carousel", Role::Carousel, "Slides")
            .value("0")
            .action(Action::SetValue)
            .children(vec![
                Node::new("carousel/a", Role::Text, "A"),
                Node::new("carousel/b", Role::Text, "B"),
            ]),
        Node::new("color", Role::ColorPicker, "Accent")
            .value("#171717")
            .action(Action::SetValue),
        Node::new("exp", Role::ExpansionTile, "Advanced")
            .expanded(false)
            .action(Action::Click)
            .child(Node::new("exp/body", Role::Text, "Hidden body")),
        Node::new("tree", Role::TreeView, "Tree").child(
            Node::new("tree/folder", Role::ListItem, "Folder")
                .child(Node::new("tree/leaf", Role::ListItem, "Leaf")),
        ),
    ]));
    let (view, mut cx) = open_view(tree, &options);
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);

    let track = bounds_of(&mut cx, &view, "scroll::track");
    let pt = point(
        track.origin.x + track.size.width / 2.0,
        track.origin.y + track.size.height * 0.75,
    );
    cx.simulate_mouse_down(pt, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(pt, MouseButton::Left, Modifiers::default());
    draw(&mut cx);
    let scroll_value = view.update(&mut cx, |view, _| {
        view.control_value("scroll").map(str::to_string)
    });
    assert_eq!(scroll_value.as_deref(), Some("0.75"));
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .tree()
            .find("scroll")
            .unwrap()
            .value
            .clone()),
        Some("0.0".to_string())
    );

    let star4 = center_of(&mut cx, &view, "rating::star::4");
    cx.simulate_click(star4, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .control_value("rating")
            .map(str::to_string)),
        Some("4".to_string())
    );

    let next = center_of(&mut cx, &view, "carousel::next");
    cx.simulate_click(next, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .control_value("carousel")
            .map(str::to_string)),
        Some("1".to_string())
    );

    let swatch = center_of(&mut cx, &view, "color::swatch");
    cx.simulate_click(swatch, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .control_value("color")
            .map(str::to_string)),
        Some("#0070f3".to_string())
    );

    let exp_bounds = bounds_of(&mut cx, &view, "exp");
    let exp_header = point(
        exp_bounds.origin.x + exp_bounds.size.width / 2.0,
        exp_bounds.origin.y + exp_bounds.size.height / 2.0,
    );
    cx.simulate_click(exp_header, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_expanded("exp")),
        Some(true)
    );
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .tree()
            .find("exp")
            .unwrap()
            .state
            .expanded),
        Some(false)
    );

    let folder = center_of(&mut cx, &view, "tree/folder");
    cx.simulate_click(folder, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.control_expanded("tree/folder")),
        Some(false)
    );
    assert!(values
        .borrow()
        .iter()
        .any(|event| event.node_id == "scroll" && event.role == Role::Scrollbar));
}

#[test]
fn hover_card_leave_grace_delays_hide_after_pointer_leaves() {
    let options = RenderOptions::default().hover_card_leave_delay(Duration::from_millis(200));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Hover").child(
            Node::new("trigger", Role::Button, "Info")
                .action(Action::Click)
                .child(
                    Node::new("hover", Role::HoverCard, "Details")
                        .description("delay=100 leave-delay=200"),
                ),
        ),
    );
    let (view, mut cx) = open_view(tree, &options);
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    assert!(!view.update(&mut cx, |view, _| view.is_node_visible("hover")));
    let trigger = center_of(&mut cx, &view, "trigger");
    cx.simulate_mouse_move(trigger, None, Modifiers::default());
    draw(&mut cx);
    cx.executor().advance_clock(Duration::from_millis(120));
    cx.run_until_parked();
    draw(&mut cx);
    assert!(view.update(&mut cx, |view, _| view.is_node_visible("hover")));
    cx.simulate_mouse_move(point(px(800.0), px(600.0)), None, Modifiers::default());
    draw(&mut cx);
    assert!(
        view.update(&mut cx, |view, _| view.is_node_visible("hover")),
        "leave grace should keep the card visible immediately after leaving"
    );
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    draw(&mut cx);
    assert!(view.update(&mut cx, |view, _| view.is_node_visible("hover")));
    cx.executor().advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    draw(&mut cx);
    assert!(!view.update(&mut cx, |view, _| view.is_node_visible("hover")));
}

#[test]
fn toast_hover_pauses_auto_dismiss() {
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
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let toast = center_of(&mut cx, &view, "toast");
    cx.simulate_mouse_move(toast, None, Modifiers::default());
    draw(&mut cx);
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw(&mut cx);
    assert!(dismissed.borrow().is_empty());
    assert!(view.update(&mut cx, |view, _| view.is_node_visible("toast")));
    cx.simulate_mouse_move(point(px(800.0), px(600.0)), None, Modifiers::default());
    draw(&mut cx);
    cx.executor().advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    draw(&mut cx);
    assert_eq!(
        dismissed.borrow().as_slice(),
        &[ToastDismissEvent {
            node_id: "toast".to_string()
        }]
    );
    assert!(!view.update(&mut cx, |view, _| view.is_node_visible("toast")));
}

#[test]
fn cascading_submenu_opens_and_emits_item_action() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Menu").child(
        Node::new("menu", Role::PopupMenu, "Menu").children(vec![
                Node::new("more", Role::Button, "More").child(
                    Node::new("sub", Role::Button, "Sub action").action(Action::Click),
                ),
                Node::new("after", Role::Button, "After").action(Action::Click),
            ]),
    ));
    let (view, mut cx) = open_view(tree, &options);
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let more = center_of(&mut cx, &view, "more");
    cx.simulate_mouse_move(more, None, Modifiers::default());
    draw(&mut cx);
    let sub = center_of(&mut cx, &view, "sub");
    cx.simulate_click(sub, Modifiers::default());
    draw(&mut cx);
    assert!(
        actions
            .borrow()
            .iter()
            .any(|event| event.node_id == "sub" && event.action == Action::Click),
        "expected nested submenu action, got {:?}",
        actions.borrow()
    );
}

#[test]
fn rich_text_chat_fold_toggles_locally() {
    let source = "```reasoning title=\"Think\"\nstep 1\n```";
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Chat")
            .child(Node::new("rich", Role::RichText, "Chat").value(source)),
    );
    let (view, mut cx) = open_view(tree, &RenderOptions::default());
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let key = chat_fold_key("rich", 0);
    assert_eq!(
        view.update(&mut cx, |view, _| view.chat_fold_open(&key)),
        None
    );
    let summary = center_of(&mut cx, &view, &format!("{key}::summary"));
    cx.simulate_click(summary, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.chat_fold_open(&key)),
        Some(true)
    );
    let summary = center_of(&mut cx, &view, &format!("{key}::summary"));
    cx.simulate_click(summary, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        view.update(&mut cx, |view, _| view.chat_fold_open(&key)),
        Some(false)
    );
}

#[test]
fn upload_accepts_external_drop_paths_filtered_by_accept() {
    let dropped: Rc<RefCell<Vec<FilesDroppedEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = dropped.clone();
    let options = RenderOptions::default().on_files_dropped(move |event| {
        sink.borrow_mut().push(event);
    });
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Upload").child(
        Node::new("upload", Role::Upload, "Upload files").description("Drop files accept=.txt"),
    ));
    let (view, mut cx) = open_view(tree, &options);
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let txt = std::path::PathBuf::from("C:/tmp/drop.txt");
    let png = std::path::PathBuf::from("C:/tmp/drop.png");
    let paths = ExternalPaths([txt.clone(), png.clone()].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered {
        position: point(px(20.0), px(20.0)),
        paths,
    });
    cx.simulate_event(FileDropEvent::Submit {
        position: point(px(20.0), px(20.0)),
    });
    draw(&mut cx);
    assert_eq!(dropped.borrow().len(), 1);
    assert_eq!(dropped.borrow()[0].paths, vec![txt.clone(), png]);
    let uploaded = view
        .update(&mut cx, |view, _| {
            view.uploaded_files("upload").map(|files| files.to_vec())
        })
        .expect("upload files recorded locally");
    assert_eq!(uploaded, vec![txt]);
}

#[test]
fn shortcut_registry_dispatches_before_builtin_keys() {
    let events: Rc<RefCell<Vec<ShortcutEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Keys")
            .child(Node::new("button", Role::Button, "Click").action(Action::Click)),
    );
    let (view, mut cx) = open_view(tree, &RenderOptions::default());
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let mut registry = ShortcutRegistry::new();
    assert!(registry.bind(Shortcut::parse("ctrl+shift+p").unwrap(), "palette.open"));
    view.update(&mut cx, |view, cx| {
        view.set_shortcuts(
            registry,
            Some(Rc::new(move |event| sink.borrow_mut().push(event))),
            cx,
        );
    });
    let button = center_of(&mut cx, &view, "button");
    cx.simulate_click(button, Modifiers::default());
    draw(&mut cx);
    cx.simulate_keystrokes("ctrl-shift-p");
    draw(&mut cx);
    assert_eq!(
        events.borrow().as_slice(),
        &[ShortcutEvent {
            action_id: "palette.open".to_string(),
            shortcut: "ctrl+shift+p".to_string()
        }]
    );
}

#[test]
fn native_editor_path_edits_number_masked_and_otp_inputs_with_length_limits() {
    let changes: Rc<RefCell<Vec<trel_render_gpui::TextChangeEvent>>> =
        Rc::new(RefCell::new(Vec::new()));
    let sink = changes.clone();
    let options =
        RenderOptions::default().on_text_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Inputs").children(vec![
        Node::new("number", Role::NumberInput, "").value("12"),
        Node::new("masked", Role::MaskedInput, "")
            .value("")
            .description("XXX-XXXX"),
        Node::new("otp", Role::OtpInput, "")
            .value("12")
            .description("length=4"),
    ]));
    let (view, mut cx) = open_view(tree, &options);
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);

    for (id, input, expected) in [
        ("number", "3", "123"),
        ("masked", "abcdefgh", "abcdefg"),
        ("otp", "345678", "1234"),
    ] {
        let bounds = bounds_of(&mut cx, &view, id);
        let point = point(
            if id == "otp" {
                bounds.origin.x + px(90.0)
            } else {
                bounds.origin.x + bounds.size.width / 2.0
            },
            bounds.origin.y + bounds.size.height - px(16.0),
        );
        cx.simulate_click(point, Modifiers::default());
        draw(&mut cx);
        assert_eq!(
            view.update(&mut cx, |view, _| view
                .focused_node_id()
                .map(str::to_string)),
            Some(id.to_string()),
            "click should focus {id}"
        );
        cx.simulate_keystrokes(input);
        draw(&mut cx);
        assert_eq!(
            view.update(&mut cx, |view, _| view.text_value(id).map(str::to_string)),
            Some(expected.to_string()),
            "{id} edit result"
        );
    }
    assert!(changes
        .borrow()
        .iter()
        .any(|event| event.node_id == "otp" && event.text.chars().count() <= 4));
    // Masked input mask limits to 7 slots (XXX-XXXX); otp limits to 4.
    assert_eq!(
        view.update(&mut cx, |view, _| view
            .text_value("otp")
            .map(str::to_string)),
        Some("1234".to_string())
    );
}

#[test]
fn percentage_and_max_constraints_and_positioned_offsets_layout() {
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Layout").child(
            Node::new("row", Role::Row, "Row")
                .description("w=400")
                .children(vec![
                    Node::new("half", Role::Card, "Half").description("w=50%"),
                    Node::new("capped", Role::Card, "Capped").description("w=50% max-w=120"),
                    Node::new("pos", Role::Positioned, "Offset")
                        .description("left=30 top=10")
                        .child(Node::new("pos/text", Role::Text, "Here")),
                ]),
        ),
    );
    let (view, mut cx) = open_view(tree, &RenderOptions::default());
    cx.update(|window, _| window.activate_window());
    draw(&mut cx);
    let row = bounds_of(&mut cx, &view, "row");
    assert!((row.size.width.as_f32() - 400.0).abs() < 1.0, "row={row:?}");
    let half = bounds_of(&mut cx, &view, "half");
    assert!(
        (half.size.width.as_f32() - 200.0).abs() < 4.0,
        "half={half:?}"
    );
    let capped = bounds_of(&mut cx, &view, "capped");
    assert!(
        (capped.size.width.as_f32() - 120.0).abs() < 4.0,
        "capped={capped:?}"
    );
    let pos = bounds_of(&mut cx, &view, "pos");
    assert!(
        (pos.origin.x.as_f32() - row.origin.x.as_f32() - 30.0).abs() < 4.0,
        "pos={pos:?} row={row:?}"
    );
    assert!(
        (pos.origin.y.as_f32() - row.origin.y.as_f32() - 10.0).abs() < 4.0,
        "pos={pos:?} row={row:?}"
    );
}
