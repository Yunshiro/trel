//! Streamed long-session chat demo for `trel-render-gpui`.
//!
//! Renders a virtualized list of 1000 messages with Markdown `RichText` rows
//! (reasoning / tool call / file patch / prose + code) and periodically
//! appends streamed chunks to the latest message, feeding `RichText`'s
//! incremental Markdown cache while stick-to-bottom follows the tail.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example chat_stream`

use std::time::Duration;

use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::{open_window, RenderOptions};

const MESSAGES: usize = 1000;
const TICK: Duration = Duration::from_millis(80);

fn streaming_prefix(index: usize) -> String {
    format!(
        "```reasoning title=\"Streaming {index}\" status=running\nInspecting chat history for message {index}.\n```\n\n## Answer {index}\n\nStarting"
    )
}

fn message_markdown(index: usize) -> String {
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
    chunks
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
        Node::new("chat-window", Role::Window, "Trel Chat Stream").child(
            Node::new("chat-screen", Role::Screen, "Chat").child(
                Node::new("chat-list", Role::List, "Chat messages")
                    .description("virtual max-h=320 item-h=72 stick-bottom")
                    .children(items),
            ),
        ),
    )
}

fn main() {
    let application = gpui_platform::application();
    application.run(|cx| {
        let mut messages: Vec<String> = (0..MESSAGES).map(message_markdown).collect();
        messages[MESSAGES - 1] = streaming_prefix(MESSAGES - 1);
        let tree = chat_tree(&messages);
        let options = RenderOptions::default()
            .title("Trel Chat Stream")
            .size(820.0, 520.0);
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
                cx.spawn_in(window, async move |this, cx| {
                    let chunks = streaming_chunks();
                    let mut messages = messages;
                    let mut chunk_index = 0usize;
                    let mut next_id = MESSAGES;
                    loop {
                        cx.background_executor().timer(TICK).await;
                        if chunk_index >= chunks.len() {
                            messages.push(streaming_prefix(next_id));
                            next_id += 1;
                            chunk_index = 0;
                        }
                        let target = messages.len() - 1;
                        messages[target].push_str(&chunks[chunk_index]);
                        chunk_index += 1;
                        let tree = chat_tree(&messages);
                        if this.update(cx, |view, cx| view.set_tree(tree, cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            });
        })
        .detach();
        cx.activate(true);
    });
}
