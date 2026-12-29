//! Long-session streaming chat coverage on GPUI's mock platform: a 1000-message
//! virtualized `List` whose rows contain interactive Markdown `RichText`
//! messages, incremental token appends and stick-to-bottom behavior.

mod support;

use support::Driver;
use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::{MarkdownCacheStats, RenderOptions};

const MESSAGES: usize = 1000;
const LAST: usize = MESSAGES - 1;

fn streaming_prefix(index: usize) -> String {
    format!(
        "```reasoning title=\"Streaming {index}\" status=running\nInspecting chat history for message {index}.\n```\n\n## Answer {index}\n\nStarting"
    )
}

fn message_markdown(index: usize) -> String {
    if index == LAST {
        return streaming_prefix(index);
    }
    match index % 4 {
        0 => format!(
            "```reasoning title=\"Plan {index}\" status=done\nChecking row {index}.\n```\n\nSummary of step {index}."
        ),
        1 => format!(
            "```tool_call name=search id=call-{index} status=done\n{{\"query\":\"message {index}\"}}\n```"
        ),
        2 => format!(
            "```file_patch path=\"src/file_{index}.rs\" status=done\n--- a/src/file_{index}.rs\n+++ b/src/file_{index}.rs\n@@ -1 +1 @@\n-old_{index}\n+new_{index}\n```"
        ),
        _ => format!(
            "## Update {index}\n\nParagraph {index} with **bold** and `code`.\n\n- item {index}\n\n```rust\nlet value = {index};\n```"
        ),
    }
}

fn streaming_chunks() -> Vec<String> {
    let mut chunks: Vec<String> = (0..44).map(|index| format!(" token{index}")).collect();
    chunks.push("\n\n- point one".to_string());
    chunks.push("\n- point two".to_string());
    chunks.push("\n\n```rust\n".to_string());
    chunks.push("let streamed = true;\n".to_string());
    chunks.push("println!(\"{streamed}\");\n".to_string());
    chunks.push("```\n\nDone.".to_string());
    assert_eq!(chunks.len(), 50);
    chunks
}

fn chat_messages() -> Vec<String> {
    (0..MESSAGES).map(message_markdown).collect()
}

fn chat_tree(messages: &[String]) -> SemanticTree {
    let items: Vec<Node> = messages
        .iter()
        .enumerate()
        .map(|(index, markdown)| {
            Node::new(
                format!("message-{index}"),
                Role::ListItem,
                format!("Message {index}"),
            )
            .value(format!("Message {index}"))
            .child(
                Node::new(
                    format!("message-{index}/rich"),
                    Role::RichText,
                    format!("Message {index}"),
                )
                .value(markdown.clone()),
            )
        })
        .collect();
    SemanticTree::new(
        Node::new("chat-window", Role::Window, "Chat").child(
            Node::new("chat-screen", Role::Screen, "Chat").child(
                Node::new("chat-list", Role::List, "Chat messages")
                    .description("virtual max-h=320 item-h=72 stick-bottom")
                    .children(items),
            ),
        ),
    )
}

fn rich_stats(driver: &mut Driver, node_id: &str) -> Option<MarkdownCacheStats> {
    driver
        .view
        .update(&mut driver.cx, |view, _| view.rich_cache_stats(node_id))
}

#[test]
fn virtual_chat_list_renders_only_bottom_window() {
    let messages = chat_messages();
    let mut driver = Driver::open(chat_tree(&messages), &RenderOptions::default());
    driver.draw_until_settled();

    let stats = driver.virtual_stats("chat-list");
    assert_eq!(stats.total_items, MESSAGES, "{stats:?}");
    assert!(
        stats.visible_range.len() <= 12,
        "only a viewport of rows should be visible: {stats:?}"
    );
    assert!(
        stats.rendered_range.len() <= 32,
        "rendered rows must stay far below 1000: {stats:?}"
    );
    assert_eq!(
        stats.visible_range.end, MESSAGES,
        "stick-bottom initially shows the tail: {stats:?}"
    );
    assert_eq!(stats.rendered_range.end, MESSAGES, "{stats:?}");
    assert!(
        (stats.scroll_offset - stats.max_offset).abs() < 0.5,
        "stick-bottom starts at max offset: {stats:?}"
    );

    let last_bounds = driver.view.update(&mut driver.cx, |view, _| {
        view.node_bounds("message-999/rich")
    });
    assert!(
        last_bounds.is_some(),
        "last chat row must be painted at stick-bottom"
    );
    let first_bounds = driver
        .view
        .update(&mut driver.cx, |view, _| view.node_bounds("message-0/rich"));
    assert!(
        first_bounds.is_none(),
        "off-window first row must not be painted"
    );

    let first_stats = rich_stats(&mut driver, "message-0/rich");
    assert!(
        first_stats.is_none(),
        "off-window RichText must not be parsed"
    );
    let last_stats = rich_stats(&mut driver, "message-999/rich").expect("last RichText stats");
    assert_eq!(last_stats.full_parses, 1);
    assert_eq!(last_stats.incremental_feeds, 0);
}

#[test]
fn streaming_chat_appends_incrementally_and_sticks_until_scrolled_up() {
    let mut messages = chat_messages();
    let mut driver = Driver::open(chat_tree(&messages), &RenderOptions::default());
    driver.draw_until_settled();
    let last_rich = "message-999/rich";

    let initial = rich_stats(&mut driver, last_rich).expect("initial last RichText stats");
    assert_eq!(initial.full_parses, 1);
    assert_eq!(initial.incremental_feeds, 0);

    let chunks = streaming_chunks();
    let mut appended_bytes = 0usize;
    for chunk in &chunks {
        messages[LAST].push_str(chunk);
        appended_bytes += chunk.len();
        driver.set_tree(chat_tree(&messages));
        driver.draw();
    }
    driver.draw_until_settled();

    let streamed = rich_stats(&mut driver, last_rich).expect("streamed RichText stats");
    assert_eq!(
        streamed.full_parses, 1,
        "pure appends must never re-parse from scratch"
    );
    assert_eq!(streamed.incremental_feeds, chunks.len());
    assert_eq!(streamed.appended_bytes, appended_bytes);
    assert!(
        !streamed.last_delta.is_empty(),
        "appended chunks update the cached block tail"
    );

    let bottom = driver.virtual_stats("chat-list");
    assert_eq!(bottom.total_items, MESSAGES, "{bottom:?}");
    assert_eq!(
        bottom.visible_range.end, MESSAGES,
        "stick-bottom keeps the tail visible after growth: {bottom:?}"
    );
    assert_eq!(bottom.rendered_range.end, MESSAGES, "{bottom:?}");
    assert!(
        bottom.rendered_range.len() <= 32,
        "virtual window stays bounded while streaming: {bottom:?}"
    );
    assert!(
        (bottom.scroll_offset - bottom.max_offset).abs() < 0.5,
        "stick-bottom offset tracks the grown content: {bottom:?}"
    );

    // Scrolling away disables tail following: appended tokens must not yank
    // the viewport back to the bottom.
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("chat-list", 400.0, cx);
    });
    driver.draw_until_settled();
    let scrolled = driver.virtual_stats("chat-list");
    assert!(
        scrolled.scroll_offset > 0.0 && scrolled.scroll_offset < 1_000.0,
        "programmatic scroll lands near the requested offset (row measurements may refine it): {scrolled:?}"
    );
    assert!(
        scrolled.scroll_offset < scrolled.max_offset - 100.0,
        "{scrolled:?}"
    );
    assert!(scrolled.rendered_range.end < MESSAGES, "{scrolled:?}");
    let feeds_before_offscreen = rich_stats(&mut driver, last_rich)
        .expect("streamed RichText stats")
        .incremental_feeds;

    messages[LAST].push_str("\n\nOffscreen tail token.");
    driver.set_tree(chat_tree(&messages));
    driver.draw_until_settled();
    let after_offscreen = driver.virtual_stats("chat-list");
    assert!(
        (after_offscreen.scroll_offset - scrolled.scroll_offset).abs() < 1.0,
        "scrolled-up viewport must not jump to the bottom: {after_offscreen:?}"
    );
    assert!(after_offscreen.scroll_offset < after_offscreen.max_offset - 100.0);
    assert!(after_offscreen.rendered_range.end < MESSAGES);
    assert_eq!(
        rich_stats(&mut driver, last_rich)
            .expect("streamed RichText stats")
            .incremental_feeds,
        feeds_before_offscreen,
        "offscreen RichText is not updated until it renders again"
    );

    // Returning to the bottom resumes stick-to-bottom and feeds the missed
    // tail once, still without a full re-parse.
    driver.view.update(&mut driver.cx, |view, cx| {
        view.scroll_node_to("chat-list", 1_000_000.0, cx);
    });
    driver.draw_until_settled();
    let resumed = rich_stats(&mut driver, last_rich).expect("resumed RichText stats");
    assert_eq!(resumed.full_parses, 1);
    assert_eq!(resumed.incremental_feeds, feeds_before_offscreen + 1);
    let resumed_view = driver.virtual_stats("chat-list");
    assert_eq!(resumed_view.visible_range.end, MESSAGES, "{resumed_view:?}");
    assert_eq!(
        resumed_view.rendered_range.end, MESSAGES,
        "{resumed_view:?}"
    );
    assert!(
        (resumed_view.scroll_offset - resumed_view.max_offset).abs() < 1.0,
        "{resumed_view:?}"
    );
}
