//! T3-Code-style chat workspace demo for `trel-render-gpui`.
//!
//! Shows a full-window `Scaffold` shell with a conversation sidebar, a
//! virtualized chat thread built from the reusable `trel_core::recipes::chat`
//! message builders (including Markdown reasoning / tool-call / file-patch
//! fences), and a bottom composer with model picker, attachment, stop and send
//! controls. The initial tree is fully deterministic.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example chat_workspace`

use trel_core::recipes::chat;
use trel_core::{
    Action, Align, Border, ColorRef, Dimension, Edges, FontSize, Justify, LineHeight, Node,
    NodeStyle, Radius, Role, SemanticTree, TextStyle,
};
use trel_render_gpui::{run, ColorScheme, RenderOptions};
use trel_theme::Theme;

const ASSISTANT_IMPLEMENTATION: &str = r#"```reasoning title="Planning the workspace" status=done
The semantic tree already models the chat primitives; the workspace only needs a Scaffold shell, a sidebar and a bottom composer that fill the native window.
```

```tool_call name=read_file id=call-1 status=done
{"path":"crates/trel-core/src/recipes.rs"}
```

```file_patch path="crates/trel-render-gpui/examples/chat_workspace.rs" status=done
--- a/crates/trel-render-gpui/examples/chat_workspace.rs
+++ b/crates/trel-render-gpui/examples/chat_workspace.rs
@@ -1 +1 @@
-old placeholder
+full-window chat workspace
```

## Workspace shell

The window renders a **Scaffold** with an explicit full-width, full-height style and a horizontal layout row:

- **Sidebar** — recent conversations with selected state
- **Thread** — virtualized message list with markdown chat fences
- **Composer** — textarea, model picker, attach / stop / send actions

```rust
let shell = Node::new("workspace", Role::Scaffold, "Workspace")
    .style(NodeStyle::new().with_width(Dimension::Percent(100.0)));
```
"#;

const ASSISTANT_STREAMING: &str = r#"```reasoning title="Validating the composer" status=running
Checking the composer toolbar ordering and token contrast in both schemes.
```

Streaming the final polish — the composer now pins its toolbar under the textarea and keeps the send action aligned to the trailing edge.
"#;

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

fn dim(name: &str) -> Dimension {
    Dimension::Token(name.to_string())
}

fn clear_color() -> ColorRef {
    token("surface.canvas").with_alpha(0.0)
}

fn clear_border() -> Border {
    Border::all(0.0, clear_color())
}

fn body_text(size: &str, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_size: Some(FontSize::Scale(size.to_string())),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

fn conversation_item(id: &str, title: &str, detail: &str, selected: bool) -> Node {
    let mut style = NodeStyle::new()
        .background(clear_color())
        .foreground(token("sidebar.fg"))
        .border(clear_border())
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::xy(dim("space.sm"), dim("space.xs")))
        .gap(Dimension::Px(2.0))
        .text(body_text("sm", if selected { 500 } else { 400 }, 1.35))
        .state(
            trel_core::StyleState::Hover,
            NodeStyle::new().background(token("sidebar.accent")),
        );
    if selected {
        style = style.background(token("sidebar.accent"));
    }
    Node::new(id, Role::ListItem, title)
        .description(detail)
        .selected(selected)
        .action(Action::Click)
        .style(style)
}

fn sidebar() -> Node {
    let conversations = vec![
        conversation_item(
            "conversation-1",
            "Chat workspace shell",
            "Streaming · 2m",
            true,
        ),
        conversation_item(
            "conversation-2",
            "Composer toolbar polish",
            "Model picker · 1h",
            false,
        ),
        conversation_item(
            "conversation-3",
            "Markdown fences review",
            "Reasoning · yesterday",
            false,
        ),
        conversation_item(
            "conversation-4",
            "Theme token audit",
            "Dark mode · yesterday",
            false,
        ),
    ];
    chat::sidebar("sidebar", "T3 Code", conversations)
}

fn thread_messages() -> Vec<Node> {
    vec![
        chat::user_message(
            "message-1",
            "Turn the streaming chat demo into a reusable full-window workspace.",
        ),
        chat::assistant_message("message-2", ASSISTANT_IMPLEMENTATION),
        chat::user_message(
            "message-3",
            "Add a composer with a model picker, attachment button and stop state.",
        ),
        chat::assistant_message("message-4", ASSISTANT_STREAMING),
    ]
}

fn thread_header() -> Node {
    let row_style = NodeStyle::new()
        .background(clear_color())
        .foreground(token("text.primary"))
        .border(Border::all(0.0, token("border.default").with_alpha(0.0)))
        .padding(Edges::xy(Dimension::Px(0.0), dim("space.xs")))
        .gap(dim("space.sm"))
        .with_width(Dimension::Percent(100.0))
        .align(Align::Center)
        .justify(Justify::SpaceBetween);
    let title_style = NodeStyle::new()
        .foreground(token("text.primary"))
        .text(body_text("lg", 600, 1.25));
    let status_style = NodeStyle::new().foreground(token("text.secondary"));
    Node::new("thread/header", Role::Row, "Thread header")
        .style(row_style)
        .child(Node::new("thread/title", Role::Heading, "Chat workspace shell").style(title_style))
        .child(
            Node::new(
                "thread/status",
                Role::Status,
                "Connected · streaming response",
            )
            .style(status_style),
        )
}

fn main_panel() -> Node {
    let main_style = NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(clear_border())
        .padding(Edges::all(dim("space.lg")))
        .gap(dim("space.md"))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .min_width(Dimension::Px(0.0))
        .flex_1(true)
        .align(Align::Stretch)
        .justify(Justify::Start);
    Node::new("thread", Role::Stack, "Chat thread")
        .style(main_style)
        .child(thread_header())
        .child(chat::message_list("messages", thread_messages()))
        .child(chat::composer(
            "composer",
            "Outline the remaining composer tests.",
        ))
}

fn workspace_tree() -> SemanticTree {
    let shell_style = NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(clear_border())
        .padding(Edges::all(Dimension::Px(0.0)))
        .gap(Dimension::Px(0.0))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .flex_1(true);
    let layout_style = NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(clear_border())
        .padding(Edges::all(Dimension::Px(0.0)))
        .gap(Dimension::Px(0.0))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .flex_1(true)
        .align(Align::Stretch)
        .justify(Justify::Start);
    let layout = Node::new("workspace/layout", Role::Row, "Workspace layout")
        .style(layout_style)
        .child(sidebar())
        .child(main_panel());
    let shell = Node::new("workspace", Role::Scaffold, "T3 Code chat workspace")
        .style(shell_style)
        .child(layout);
    SemanticTree::new(Node::new("app", Role::Window, "T3 Code — Trel chat workspace").child(shell))
}

fn main() {
    let tree = workspace_tree();
    // The bundled shadcn/ui Zinc theme has both light and dark schemes; default to
    // the light one (the same default as HTML previews) and allow opting into dark
    // without editing the example: `TREL_COLOR_SCHEME=dark cargo run ...`.
    let color_scheme = match std::env::var("TREL_COLOR_SCHEME").as_deref() {
        Ok("dark" | "Dark" | "DARK") => ColorScheme::Dark,
        _ => ColorScheme::Light,
    };
    let options = RenderOptions::default()
        .title("T3 Code — Trel chat workspace")
        .size(1180.0, 820.0)
        .theme(Theme::shadcn_zinc())
        .color_scheme(color_scheme);
    run(tree, options);
}
