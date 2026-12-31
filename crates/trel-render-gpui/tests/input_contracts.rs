//! Input contract tests: Enter submit semantics, IME composition guards,
//! macOS-style line/document editing keys and streaming `set_tree` preservation.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::EntityInputHandler;
use support::Driver;
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{ActionEvent, RenderOptions, TextChangeEvent};

fn focused(driver: &mut Driver) -> Option<String> {
    driver.view.update(&mut driver.cx, |view, _| {
        view.focused_node_id().map(str::to_string)
    })
}

fn text_value(driver: &mut Driver, id: &str) -> Option<String> {
    driver.view.update(&mut driver.cx, |view, _| {
        view.text_value(id).map(str::to_string)
    })
}

fn marked_range(driver: &mut Driver) -> Option<std::ops::Range<usize>> {
    let view = driver.view.clone();
    driver
        .cx
        .update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx)))
}

#[test]
fn enter_submits_with_action_event_and_shift_enter_keeps_newline_in_textarea() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&actions);
    let options = RenderOptions::default()
        .submit_on_enter(true)
        .on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(Node::new("win", Role::Window, "Composer").children(vec![
            Node::new("message", Role::TextInput, "Message")
                .value("hello")
                .action(Action::Press),
            Node::new("notes", Role::Textarea, "Notes")
                .value("line1")
                .action(Action::Press),
            Node::new("fallback", Role::TextInput, "Fallback")
                .value("x")
                .action(Action::Click),
        ]));
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();

    // Single-line: Enter emits Press and keeps focus (no blur).
    driver.click_node("message");
    assert_eq!(focused(&mut driver).as_deref(), Some("message"));
    driver.keystrokes("enter");
    assert_eq!(
        actions.borrow().as_slice(),
        &[ActionEvent {
            node_id: "message".to_string(),
            role: Role::TextInput,
            action: Action::Press,
            arg: None,
        }]
    );
    assert_eq!(focused(&mut driver).as_deref(), Some("message"));
    assert_eq!(text_value(&mut driver, "message").as_deref(), Some("hello"));

    // Textarea: Shift+Enter inserts a newline without submitting; plain Enter
    // and Cmd/Ctrl+Enter submit and do not add another newline.
    driver.click_node("notes");
    assert_eq!(focused(&mut driver).as_deref(), Some("notes"));
    driver.keystrokes("shift-enter");
    assert_eq!(text_value(&mut driver, "notes").as_deref(), Some("line1\n"));
    assert_eq!(actions.borrow().len(), 1);

    driver.keystrokes("enter");
    assert_eq!(actions.borrow().len(), 2);
    assert_eq!(
        actions.borrow()[1],
        ActionEvent {
            node_id: "notes".to_string(),
            role: Role::Textarea,
            action: Action::Press,
            arg: None,
        }
    );
    assert_eq!(text_value(&mut driver, "notes").as_deref(), Some("line1\n"));

    driver.keystrokes("cmd-enter");
    assert_eq!(actions.borrow().len(), 3);
    assert_eq!(actions.borrow()[2].action, Action::Press);
    assert_eq!(text_value(&mut driver, "notes").as_deref(), Some("line1\n"));

    // A node that only declares Click falls back to Click.
    driver.click_node("fallback");
    driver.keystrokes("enter");
    assert_eq!(actions.borrow().len(), 4);
    assert_eq!(
        actions.borrow()[3],
        ActionEvent {
            node_id: "fallback".to_string(),
            role: Role::TextInput,
            action: Action::Click,
            arg: None,
        }
    );
}

#[test]
fn enter_during_ime_composition_never_submits_or_blurs() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let action_sink = Rc::clone(&actions);
    let change_sink = Rc::clone(&changes);
    let options = RenderOptions::default()
        .submit_on_enter(true)
        .on_action(move |event| action_sink.borrow_mut().push(event));
    let options = options.on_text_change(move |event| change_sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("win", Role::Window, "IME Submit").child(
            Node::new("message", Role::TextInput, "Message")
                .value("hi")
                .action(Action::Press),
        ),
    );
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    driver.click_node("message");
    let view = driver.view.clone();
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(2..2), "ni", Some(0..2), window, cx);
        });
    });
    driver.draw();
    assert_eq!(text_value(&mut driver, "message").as_deref(), Some("hini"));
    assert_eq!(marked_range(&mut driver), Some(2..4));
    assert!(changes.borrow().last().is_some_and(|event| event.composing));

    // Enter while composing is left to the input method: no action, no blur,
    // and the marked range remains intact.
    driver.keystrokes("enter");
    assert!(
        actions.borrow().is_empty(),
        "Enter during IME composition must not submit: {:?}",
        actions.borrow()
    );
    assert_eq!(focused(&mut driver).as_deref(), Some("message"));
    assert_eq!(text_value(&mut driver, "message").as_deref(), Some("hini"));
    assert_eq!(marked_range(&mut driver), Some(2..4));

    // After composition ends, Enter submits normally.
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| view.unmark_text(window, cx));
    });
    driver.draw();
    driver.keystrokes("enter");
    assert_eq!(actions.borrow().len(), 1);
    assert_eq!(actions.borrow()[0].action, Action::Press);
}

#[test]
fn command_and_option_editing_keys_follow_macos_line_document_semantics() {
    let tree = SemanticTree::new(
        Node::new("win", Role::Window, "Keys").child(
            Node::new("notes", Role::Textarea, "Notes")
                .value("one two three\nfour five six")
                .action(Action::SetText),
        ),
    );
    let mut driver = Driver::open(tree, &RenderOptions::default());
    driver.draw_until_settled();
    driver.click_node("notes");
    assert_eq!(focused(&mut driver).as_deref(), Some("notes"));
    // Caret starts at the end of the value.
    driver.keystrokes("x");
    assert_eq!(
        text_value(&mut driver, "notes").as_deref(),
        Some("one two three\nfour five sixx")
    );

    // Cmd+Left: start of the current line.
    driver.keystrokes("cmd-left");
    driver.keystrokes("L");
    assert_eq!(
        text_value(&mut driver, "notes").as_deref(),
        Some("one two three\nLfour five sixx")
    );

    // Cmd+Up: start of the document.
    driver.keystrokes("cmd-up");
    driver.keystrokes("D");
    assert_eq!(
        text_value(&mut driver, "notes").as_deref(),
        Some("Done two three\nLfour five sixx")
    );

    // Cmd+Down: end of the document; Cmd+Right: end of the current line.
    driver.keystrokes("cmd-down");
    driver.keystrokes("cmd-right");
    driver.keystrokes("E");
    assert_eq!(
        text_value(&mut driver, "notes").as_deref(),
        Some("Done two three\nLfour five sixxE")
    );

    // Option+Backspace deletes the previous word.
    driver.keystrokes("alt-backspace");
    assert_eq!(
        text_value(&mut driver, "notes").as_deref(),
        Some("Done two three\nLfour five ")
    );

    // Cmd+Backspace deletes to the start of the current line.
    driver.keystrokes("cmd-backspace");
    assert_eq!(
        text_value(&mut driver, "notes").as_deref(),
        Some("Done two three\n")
    );
}

#[test]
fn streaming_set_tree_preserves_draft_focus_and_ime_until_that_node_changes() {
    let make_tree = |log: &str, composer_value: &str| {
        SemanticTree::new(
            Node::new("win", Role::Window, "Chat")
                .child(Node::new("chat", Role::List, "Messages").child(
                    Node::new("chat/log", Role::RichText, "Assistant").value(log.to_string()),
                ))
                .child(
                    Node::new("composer", Role::TextInput, "Message")
                        .value(composer_value.to_string())
                        .action(Action::SetText),
                ),
        )
    };
    let mut driver = Driver::open(make_tree("hello", "draft"), &RenderOptions::default());
    driver.draw_until_settled();
    driver.click_node("composer");
    assert_eq!(focused(&mut driver).as_deref(), Some("composer"));
    // Type a character and start an IME composition.
    driver.keystrokes("x");
    assert_eq!(
        text_value(&mut driver, "composer").as_deref(),
        Some("draftx")
    );
    let view = driver.view.clone();
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(6..6), "ni", Some(0..2), window, cx);
        });
    });
    driver.draw();
    assert_eq!(
        text_value(&mut driver, "composer").as_deref(),
        Some("draftxni")
    );
    assert_eq!(marked_range(&mut driver), Some(6..8));

    // Streaming token updates touch only the chat log node: draft, focus and
    // marked IME composition must survive.
    driver.set_tree(make_tree("hello world", "draft"));
    assert_eq!(focused(&mut driver).as_deref(), Some("composer"));
    assert_eq!(
        text_value(&mut driver, "composer").as_deref(),
        Some("draftxni")
    );
    assert_eq!(marked_range(&mut driver), Some(6..8));

    // Host echoes the exact local draft value: still no clobber or unmark.
    driver.set_tree(make_tree("hello world!", "draftxni"));
    assert_eq!(
        text_value(&mut driver, "composer").as_deref(),
        Some("draftxni")
    );
    assert_eq!(marked_range(&mut driver), Some(6..8));

    // Changing that input node's value to a different host value replaces the
    // draft and cancels composition (documented host-wins semantics).
    driver.set_tree(make_tree("hello world!", "normalized"));
    assert_eq!(
        text_value(&mut driver, "composer").as_deref(),
        Some("normalized")
    );
    assert_eq!(marked_range(&mut driver), None);
    assert_eq!(focused(&mut driver).as_deref(), Some("composer"));
}

#[test]
fn windows_style_none_range_ime_updates_replace_the_marked_range() {
    // GPUI on Windows calls replace_and_mark_text_in_range(None, ...) for each
    // GCS_COMPSTR update and replace_text_in_range(None, ...) for GCS_RESULTSTR.
    // The replacement must target the active marked range, not the caret after it.
    let changes: Rc<RefCell<Vec<TextChangeEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&changes);
    let options = RenderOptions::default()
        .submit_on_enter(true)
        .on_text_change(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("win", Role::Window, "IME").child(
            Node::new("notes", Role::Textarea, "Notes")
                .value("")
                .actions(&[Action::Press, Action::SetText]),
        ),
    );
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    driver.click_node("notes");
    let view = driver.view.clone();

    for (preedit, caret) in [
        ("n", 1..1),
        ("ni", 2..2),
        ("ni's", 4..4),
        ("ni'sh", 5..5),
        ("ni'shi", 6..6),
    ] {
        driver.cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.replace_and_mark_text_in_range(None, preedit, Some(caret), window, cx);
            });
        });
        driver.draw();
    }
    assert_eq!(text_value(&mut driver, "notes").as_deref(), Some("ni'shi"));
    assert_eq!(marked_range(&mut driver), Some(0..6));

    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_text_in_range(None, "你是", window, cx);
        });
    });
    driver.draw();
    assert_eq!(text_value(&mut driver, "notes").as_deref(), Some("你是"));
    assert_eq!(marked_range(&mut driver), None);
    assert!(changes.borrow().iter().any(|event| event.composing));
    assert_eq!(
        changes.borrow().last().map(|event| event.text.as_str()),
        Some("你是")
    );
    assert_eq!(
        changes.borrow().last().map(|event| event.composing),
        Some(false)
    );
}
