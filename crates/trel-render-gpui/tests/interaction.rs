//! Interactive behavior tests on GPUI's mock platform.
//!
//! These drive the real element tree, focus handles, keyboard dispatch, input
//! handler and clipboard with `TestAppContext` (no GPU or display required).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    point, px, size, ClipboardItem, Entity, EntityInputHandler, Modifiers, TestAppContext,
    VisualTestContext,
};
use trel_core::{Action, Node, NodeState, Role, SemanticTree};
use trel_render_gpui::{
    is_local_image_path, ActionEvent, RenderOptions, TextChangeEvent, TrelView,
};

fn open_view(tree: SemanticTree, options: &RenderOptions) -> (Entity<TrelView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(900.0), px(700.0)), |_, _| {
        TrelView::new(tree, options)
    });
    let view = window.root(&mut app).expect("window root view");
    let cx = VisualTestContext::from_window(window.into(), &app);
    (view, cx)
}

fn primary_modifier() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    }
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn focused(cx: &mut VisualTestContext, view: &gpui::Entity<TrelView>) -> Option<String> {
    view.update(cx, |view, _| view.focused_node_id().map(str::to_string))
}

fn text_value(
    cx: &mut VisualTestContext,
    view: &gpui::Entity<TrelView>,
    id: &str,
) -> Option<String> {
    view.update(cx, |view, _| view.text_value(id).map(str::to_string))
}

fn tree_node_value(
    cx: &mut VisualTestContext,
    view: &gpui::Entity<TrelView>,
    id: &str,
) -> Option<String> {
    view.update(cx, |view, _| {
        view.tree().find(id).and_then(|node| node.value.clone())
    })
}

#[test]
fn text_input_edits_locally_reports_changes_and_keeps_tree_intact() {
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = changes.clone();
    let options =
        RenderOptions::default().on_text_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Input").child(
            Node::new("input", Role::TextInput, "")
                .value("hello")
                .action(Action::SetText),
        ),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    cx.simulate_click(point(px(100.0), px(17.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("input"));

    cx.simulate_keystrokes("a");
    draw(cx);
    assert_eq!(text_value(cx, &view, "input").as_deref(), Some("helloa"));
    assert_eq!(
        tree_node_value(cx, &view, "input").as_deref(),
        Some("hello"),
        "renderer must not mutate the host's semantic tree"
    );
    assert_eq!(
        changes.borrow().last(),
        Some(&TextChangeEvent {
            node_id: "input".to_string(),
            text: "helloa".to_string(),
            composing: false,
        })
    );

    cx.simulate_keystrokes("backspace");
    draw(cx);
    assert_eq!(text_value(cx, &view, "input").as_deref(), Some("hello"));
    assert_eq!(
        changes.borrow().last().map(|event| event.text.as_str()),
        Some("hello")
    );

    // Clipboard: select all, copy, paste over selection.
    let primary = primary_modifier();
    cx.simulate_keystrokes(&format!("{primary}-a {primary}-c"));
    draw(cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("hello".to_string())
    );
    cx.write_to_clipboard(ClipboardItem::new_string("world".to_string()));
    cx.simulate_keystrokes(&format!("{primary}-v"));
    draw(cx);
    assert_eq!(text_value(cx, &view, "input").as_deref(), Some("world"));
    assert_eq!(
        tree_node_value(cx, &view, "input").as_deref(),
        Some("hello")
    );

    // Host updates win on the next sync.
    let updated = SemanticTree::new(
        Node::new("window", Role::Window, "Input")
            .child(Node::new("input", Role::TextInput, "").value("host")),
    );
    view.update(cx, |view, cx| view.set_tree(updated, cx));
    draw(cx);
    assert_eq!(text_value(cx, &view, "input").as_deref(), Some("host"));
}

#[test]
fn textarea_ime_composition_marks_tracks_and_commits() {
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = changes.clone();
    let options =
        RenderOptions::default().on_text_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "IME")
            .child(Node::new("notes", Role::Textarea, "").value("ab")),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    cx.simulate_click(point(px(100.0), px(24.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("notes"));

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(2..2), "ni", Some(0..2), window, cx);
        });
    });
    draw(cx);
    assert_eq!(text_value(cx, &view, "notes").as_deref(), Some("abni"));
    assert_eq!(
        changes.borrow().last(),
        Some(&TextChangeEvent {
            node_id: "notes".to_string(),
            text: "abni".to_string(),
            composing: true,
        })
    );
    let marked =
        cx.update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx)));
    assert_eq!(marked, Some(2..4));

    // Composition update replaces the marked range with a Chinese character.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(2..4), "\u{4f60}", None, window, cx);
        });
    });
    draw(cx);
    assert_eq!(
        text_value(cx, &view, "notes").as_deref(),
        Some("ab\u{4f60}")
    );
    assert_eq!(
        cx.update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx))),
        Some(2..3)
    );
    assert_eq!(
        changes.borrow().last().map(|event| event.composing),
        Some(true)
    );

    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.unmark_text(window, cx));
    });
    draw(cx);
    assert_eq!(
        cx.update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx))),
        None
    );
    assert_eq!(
        changes.borrow().last(),
        Some(&TextChangeEvent {
            node_id: "notes".to_string(),
            text: "ab\u{4f60}".to_string(),
            composing: false,
        })
    );
    assert_eq!(tree_node_value(cx, &view, "notes").as_deref(), Some("ab"));

    // Caret placement and UTF-16 bounds are available for the IME candidate window.
    let bounds = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.bounds_for_range(
                0..1,
                gpui::Bounds::new(point(px(0.0), px(0.0)), gpui::size(px(200.0), px(96.0))),
                window,
                cx,
            )
        })
    });
    assert!(bounds.is_some());
    assert!(bounds.unwrap().size.height.as_f32() > 0.0);
}

#[test]
fn read_only_and_disabled_inputs_never_accept_edits() {
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = changes.clone();
    let options =
        RenderOptions::default().on_text_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Readonly")
            .child(
                Node::new("disabled", Role::TextInput, "")
                    .value("locked")
                    .with_state(NodeState {
                        enabled: false,
                        ..NodeState::default()
                    }),
            )
            .child(
                Node::new("readonly", Role::TextInput, "")
                    .value("fixed")
                    .with_state(NodeState {
                        read_only: true,
                        ..NodeState::default()
                    }),
            ),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    cx.simulate_click(point(px(100.0), px(17.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view), None, "disabled input cannot take focus");
    cx.simulate_keystrokes("x");
    draw(cx);
    assert_eq!(text_value(cx, &view, "disabled").as_deref(), Some("locked"));

    cx.simulate_click(point(px(100.0), px(51.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("readonly"));
    cx.simulate_keystrokes("x backspace");
    draw(cx);
    assert_eq!(text_value(cx, &view, "readonly").as_deref(), Some("fixed"));
    assert!(changes.borrow().is_empty());
}

#[test]
fn tab_shift_tab_and_enter_activate_focusable_nodes() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Focus").children(vec![
        Node::new("first", Role::Button, "First").action(Action::Click),
        Node::new("second", Role::Button, "Second").action(Action::Click),
        Node::new("field", Role::TextInput, "").value(""),
    ]));
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    cx.simulate_click(point(px(40.0), px(16.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("first"));

    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("second"));

    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("field"));

    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("second"));

    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "second".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );
}

#[test]
fn modal_traps_focus_restores_it_and_dismisses_on_escape_and_scrim() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let initial = SemanticTree::new(Node::new("window", Role::Window, "Modal").children(vec![
        Node::new("trigger", Role::Button, "Open").action(Action::Click),
        Node::new("outside", Role::Button, "Outside").action(Action::Click),
    ]));
    let with_dialog = SemanticTree::new(Node::new("window", Role::Window, "Modal").children(vec![
        Node::new("trigger", Role::Button, "Open").action(Action::Click),
        Node::new("outside", Role::Button, "Outside").action(Action::Click),
        Node::new("dialog", Role::Dialog, "Edit").children(vec![
            Node::new("dialog/field", Role::TextInput, "").value("x"),
            Node::new("dialog/cancel", Role::Button, "Cancel").action(Action::Click),
            Node::new("dialog/ok", Role::Button, "OK").action(Action::Click),
        ]),
    ]));
    let (view, mut cx) = open_view(initial, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    cx.simulate_click(point(px(40.0), px(16.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));

    view.update(cx, |view, cx| view.set_tree(with_dialog.clone(), cx));
    draw(cx);
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("dialog/field"));

    // Tab is trapped inside the modal and wraps.
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("dialog/cancel"));
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("dialog/ok"));
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("dialog/field"));
    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("dialog/ok"));

    // Escape triggers the cancel control and restores focus to the trigger.
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "dialog/cancel".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        })
    );

    // Removing the dialog clears local dismissal; re-opening focuses it again.
    let without_dialog =
        SemanticTree::new(Node::new("window", Role::Window, "Modal").children(vec![
            Node::new("trigger", Role::Button, "Open").action(Action::Click),
            Node::new("outside", Role::Button, "Outside").action(Action::Click),
        ]));
    view.update(cx, |view, cx| view.set_tree(without_dialog, cx));
    draw(cx);
    view.update(cx, |view, cx| view.set_tree(with_dialog, cx));
    draw(cx);
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("dialog/field"));

    // Clicking the scrim dismisses the modal and restores focus.
    cx.simulate_click(point(px(8.0), px(8.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
}

#[test]
fn command_palette_filters_clears_on_escape_and_resets_when_reopened() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let palette_tree = || {
        SemanticTree::new(Node::new("window", Role::Window, "Palette").child(
            Node::new("palette", Role::CommandPalette, "Commands").children(vec![
                Node::new("palette/open", Role::Button, "Open file").action(Action::Click),
                Node::new("palette/close", Role::Button, "Close window").action(Action::Click),
            ]),
        ))
    };
    let empty_tree = SemanticTree::new(
        Node::new("window", Role::Window, "Palette").child(Node::new(
            "placeholder",
            Role::Text,
            "Empty",
        )),
    );
    let (view, mut cx) = open_view(palette_tree(), &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("palette"));

    cx.simulate_keystrokes("f");
    draw(cx);
    assert_eq!(text_value(cx, &view, "palette").as_deref(), Some("f"));
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        actions.borrow().last().map(|event| event.node_id.as_str()),
        Some("palette/open")
    );

    // Escape clears a non-empty query first and keeps the palette open.
    cx.simulate_keystrokes("c");
    draw(cx);
    assert_eq!(text_value(cx, &view, "palette").as_deref(), Some("fc"));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("palette"));
    assert_eq!(text_value(cx, &view, "palette").as_deref(), Some(""));

    // With an empty query, "c" filters to Close; a second Escape closes the
    // palette without running a command.
    cx.simulate_keystrokes("c");
    draw(cx);
    let before = actions.borrow().len();
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        actions.borrow().last().map(|event| event.node_id.as_str()),
        Some("palette/close")
    );
    assert_eq!(actions.borrow().len(), before + 1);
    cx.simulate_keystrokes("escape escape");
    draw(cx);
    assert_eq!(focused(cx, &view), None);

    // Host removal/re-add resets the local query as well.
    view.update(cx, |view, cx| view.set_tree(palette_tree(), cx));
    draw(cx);
    draw(cx);
    cx.simulate_keystrokes("c");
    draw(cx);
    view.update(cx, |view, cx| view.set_tree(empty_tree.clone(), cx));
    draw(cx);
    view.update(cx, |view, cx| view.set_tree(palette_tree(), cx));
    draw(cx);
    draw(cx);
    assert_eq!(text_value(cx, &view, "palette").as_deref(), Some(""));
    let before = actions.borrow().len();
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        actions.borrow().last().map(|event| event.node_id.as_str()),
        Some("palette/open")
    );
    assert_eq!(actions.borrow().len(), before + 1);
}

#[test]
fn popup_menu_supports_arrow_navigation_escape_and_click_outside() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let make_tree = || {
        SemanticTree::new(Node::new("window", Role::Window, "Menu").children(vec![
            Node::new("trigger", Role::Button, "Menu").action(Action::Click),
            Node::new("menu", Role::PopupMenu, "Menu").children(vec![
                Node::new("m1", Role::Button, "One").action(Action::Click),
                Node::new("m2", Role::Button, "Two").action(Action::Click),
                Node::new("m3", Role::Button, "Three").action(Action::Click),
            ]),
            Node::new("after", Role::Button, "After").action(Action::Click),
        ]))
    };
    let empty = SemanticTree::new(
        Node::new("window", Role::Window, "Menu")
            .child(Node::new("trigger", Role::Button, "Menu").action(Action::Click))
            .child(Node::new("after", Role::Button, "After").action(Action::Click)),
    );
    let (view, mut cx) = open_view(empty.clone(), &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    // Focus the trigger while the popup is closed, then open it from the host.
    cx.simulate_click(point(px(40.0), px(16.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
    view.update(cx, |view, cx| view.set_tree(make_tree(), cx));
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("m1"));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("m2"));
    cx.simulate_keystrokes("end");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("m3"));
    cx.simulate_keystrokes("home up");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("m3"));
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        actions.borrow().last().map(|event| event.node_id.as_str()),
        Some("m3")
    );

    // Escape closes the popup and restores focus to its trigger.
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("after"));

    // Reopen the popup and dismiss it with an outside click.
    view.update(cx, |view, cx| view.set_tree(empty, cx));
    draw(cx);
    cx.simulate_click(point(px(40.0), px(16.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
    view.update(cx, |view, cx| view.set_tree(make_tree(), cx));
    draw(cx);
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("m1"));
    cx.simulate_click(point(px(500.0), px(400.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("trigger"));
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("after"));
}

#[test]
fn tab_list_supports_roving_arrow_home_end_and_keyboard_activation() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Tabs")
            .child(Node::new("tabs", Role::TabList, "Views").children(vec![
                    Node::new("t1", Role::Tab, "One")
                        .selected(true)
                        .action(Action::Select),
                    Node::new("t2", Role::Tab, "Two").action(Action::Select),
                    Node::new("t3", Role::Tab, "Three").action(Action::Select),
                ]))
            .child(Node::new("panel", Role::TabPanel, "One").selected(true)),
    );
    let (view, mut cx) = open_view(tree, &options);
    let cx = &mut cx;
    cx.update(|window, _| window.activate_window());
    draw(cx);

    cx.simulate_click(point(px(20.0), px(12.0)), Modifiers::default());
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("t1"));

    cx.simulate_keystrokes("right");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("t2"));
    cx.simulate_keystrokes("right right");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("t1"));
    cx.simulate_keystrokes("left");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("t3"));
    cx.simulate_keystrokes("home");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("t1"));
    cx.simulate_keystrokes("end");
    draw(cx);
    assert_eq!(focused(cx, &view).as_deref(), Some("t3"));
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        actions.borrow().last(),
        Some(&ActionEvent {
            node_id: "t3".to_string(),
            role: Role::Tab,
            action: Action::Select,
            arg: None,
        })
    );
}

#[test]
fn local_image_paths_are_distinguished_from_remote_sources() {
    assert!(is_local_image_path("assets/logo.png"));
    assert!(is_local_image_path("C:\\images\\photo.png"));
    assert!(!is_local_image_path(""));
    assert!(!is_local_image_path("https://example.com/a.png"));
    assert!(!is_local_image_path("http://example.com/a.png"));
    assert!(!is_local_image_path("file:///tmp/a.png"));
    assert!(!is_local_image_path("data:image/png;base64,AAAA"));
    assert!(!is_local_image_path("//example.com/a.png"));
}
