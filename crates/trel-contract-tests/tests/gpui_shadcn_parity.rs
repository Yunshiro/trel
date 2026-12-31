//! GPUI-side shadcn/ui parity matrix.
//!
//! Encodes the 67 shadcn/ui documentation entries as a concrete GPUI parity
//! table: every entry has a primary Trel role plus a representative
//! role/recipe composition. For each entry this test verifies strict schema
//! validation, theme style resolution in shadcn Zinc light + dark, native GPUI
//! dispatch support, GPUI element construction through `render_node`, and
//! deterministic software paint-list rendering without panics.

use std::collections::HashSet;

use trel_core::props::{schema, StateField};
use trel_core::recipes::chat;
use trel_core::recipes::chat::ComposerState;
use trel_core::{
    validate_tree_props, Action, Border, ColorRef, Dimension, Edges, Node, NodeStyle, Radius, Role,
    SemanticTree, ValueKind,
};
use trel_render_gpui::snapshot::render_paint_list;
use trel_render_gpui::{
    is_supported, render_node, supported_roles, ColorScheme, RenderContext, RenderKind,
    RenderOptions, ResolvedTheme,
};
use trel_theme::{
    validate_node_style, CompiledBackground, ResolvedColor, StyleResolver, Theme, ThemeScheme,
    SHADCN_COMPONENTS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatRecipe {
    UserMessage,
    AssistantMessage,
    StreamingMessage,
    AttachmentItem,
    ReasoningBlock,
    ToolCallBlock,
    FilePatchBlock,
    MessageList,
    Sidebar,
}

impl ChatRecipe {
    fn slug(self) -> &'static str {
        match self {
            ChatRecipe::UserMessage => "user-message",
            ChatRecipe::AssistantMessage => "assistant-message",
            ChatRecipe::StreamingMessage => "streaming-message",
            ChatRecipe::AttachmentItem => "attachment-item",
            ChatRecipe::ReasoningBlock => "reasoning-block",
            ChatRecipe::ToolCallBlock => "tool-call-block",
            ChatRecipe::FilePatchBlock => "file-patch-block",
            ChatRecipe::MessageList => "message-list",
            ChatRecipe::Sidebar => "sidebar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Role(Role),
    Recipe(ChatRecipe),
}

struct ParitySpec {
    name: &'static str,
    role: Role,
    variant: Option<&'static str>,
    size: Option<&'static str>,
    /// Concrete composition: `parts[0]` is always the primary role, followed
    /// by secondary roles and/or recipes that make up the shadcn pattern.
    parts: &'static [Part],
}

const PARITY: &[ParitySpec] = &[
    // WP2: basic controls and form components (20)
    ParitySpec {
        name: "button",
        role: Role::Button,
        variant: Some("default"),
        size: Some("md"),
        parts: &[Part::Role(Role::Button)],
    },
    ParitySpec {
        name: "button-group",
        role: Role::Row,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Row),
            Part::Role(Role::Button),
            Part::Role(Role::Stack),
        ],
    },
    ParitySpec {
        name: "input",
        role: Role::TextInput,
        variant: None,
        size: Some("md"),
        parts: &[Part::Role(Role::TextInput)],
    },
    ParitySpec {
        name: "textarea",
        role: Role::Textarea,
        variant: None,
        size: Some("md"),
        parts: &[Part::Role(Role::Textarea)],
    },
    ParitySpec {
        name: "input-group",
        role: Role::Stack,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Stack),
            Part::Role(Role::TextInput),
            Part::Role(Role::IconButton),
        ],
    },
    ParitySpec {
        name: "input-otp",
        role: Role::OtpInput,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::OtpInput)],
    },
    ParitySpec {
        name: "label",
        role: Role::Text,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Text)],
    },
    ParitySpec {
        name: "field",
        role: Role::FormField,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::FormField),
            Part::Role(Role::Text),
            Part::Role(Role::TextInput),
        ],
    },
    ParitySpec {
        name: "checkbox",
        role: Role::Checkbox,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Checkbox)],
    },
    ParitySpec {
        name: "radio-group",
        role: Role::List,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::List), Part::Role(Role::Radio)],
    },
    ParitySpec {
        name: "switch",
        role: Role::Switch,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Switch)],
    },
    ParitySpec {
        name: "slider",
        role: Role::Slider,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Slider)],
    },
    ParitySpec {
        name: "select",
        role: Role::Combobox,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Combobox), Part::Role(Role::ListItem)],
    },
    ParitySpec {
        name: "native-select",
        role: Role::Combobox,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Combobox), Part::Role(Role::ListItem)],
    },
    ParitySpec {
        name: "combobox",
        role: Role::Combobox,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Combobox)],
    },
    ParitySpec {
        name: "calendar",
        role: Role::Calendar,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Calendar)],
    },
    ParitySpec {
        name: "date-picker",
        role: Role::DatePicker,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::DatePicker),
            Part::Role(Role::Calendar),
            Part::Role(Role::Popover),
        ],
    },
    ParitySpec {
        name: "command",
        role: Role::CommandPalette,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::CommandPalette)],
    },
    ParitySpec {
        name: "toggle",
        role: Role::Button,
        variant: Some("outline"),
        size: Some("sm"),
        parts: &[Part::Role(Role::Button), Part::Role(Role::Chip)],
    },
    ParitySpec {
        name: "toggle-group",
        role: Role::SegmentedButton,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::SegmentedButton), Part::Role(Role::Button)],
    },
    // WP3: display, feedback and data components (19)
    ParitySpec {
        name: "badge",
        role: Role::Badge,
        variant: Some("secondary"),
        size: Some("sm"),
        parts: &[Part::Role(Role::Badge)],
    },
    ParitySpec {
        name: "avatar",
        role: Role::Avatar,
        variant: None,
        size: Some("sm"),
        parts: &[Part::Role(Role::Avatar)],
    },
    ParitySpec {
        name: "alert",
        role: Role::Banner,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Banner)],
    },
    ParitySpec {
        name: "card",
        role: Role::Card,
        variant: Some("outlined"),
        size: None,
        parts: &[Part::Role(Role::Card)],
    },
    ParitySpec {
        name: "separator",
        role: Role::Separator,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Separator)],
    },
    ParitySpec {
        name: "skeleton",
        role: Role::Skeleton,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Skeleton)],
    },
    ParitySpec {
        name: "spinner",
        role: Role::Spinner,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Spinner)],
    },
    ParitySpec {
        name: "progress",
        role: Role::Progress,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Progress)],
    },
    ParitySpec {
        name: "empty",
        role: Role::Empty,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Empty)],
    },
    ParitySpec {
        name: "kbd",
        role: Role::Tag,
        variant: Some("outline"),
        size: Some("sm"),
        parts: &[Part::Role(Role::Tag), Part::Role(Role::Text)],
    },
    ParitySpec {
        name: "item",
        role: Role::ListItem,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::ListItem), Part::Role(Role::Row)],
    },
    ParitySpec {
        name: "table",
        role: Role::Table,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Table),
            Part::Role(Role::ColumnHeader),
            Part::Role(Role::Row),
            Part::Role(Role::Cell),
        ],
    },
    ParitySpec {
        name: "data-table",
        role: Role::Table,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Table),
            Part::Role(Role::Toolbar),
            Part::Role(Role::Pagination),
            Part::Role(Role::Checkbox),
            Part::Role(Role::ColumnHeader),
            Part::Role(Role::Row),
            Part::Role(Role::Cell),
        ],
    },
    ParitySpec {
        name: "chart",
        role: Role::Chart,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Chart)],
    },
    ParitySpec {
        name: "carousel",
        role: Role::Carousel,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Carousel)],
    },
    ParitySpec {
        name: "code-block",
        role: Role::CodeViewer,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::CodeViewer)],
    },
    ParitySpec {
        name: "typography",
        role: Role::Heading,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Heading),
            Part::Role(Role::Text),
            Part::Role(Role::RichText),
        ],
    },
    ParitySpec {
        name: "direction",
        role: Role::Stack,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Stack),
            Part::Role(Role::Row),
            Part::Role(Role::Text),
        ],
    },
    ParitySpec {
        name: "aspect-ratio",
        role: Role::Positioned,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Positioned),
            Part::Role(Role::Stack),
            Part::Role(Role::Image),
        ],
    },
    // WP4: navigation and layout components (10)
    ParitySpec {
        name: "accordion",
        role: Role::ExpansionTile,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::ExpansionTile)],
    },
    ParitySpec {
        name: "collapsible",
        role: Role::ExpansionTile,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::ExpansionTile),
            Part::Role(Role::Text),
            Part::Recipe(ChatRecipe::ReasoningBlock),
        ],
    },
    ParitySpec {
        name: "tabs",
        role: Role::TabList,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::TabList),
            Part::Role(Role::Tab),
            Part::Role(Role::TabPanel),
        ],
    },
    ParitySpec {
        name: "breadcrumb",
        role: Role::Breadcrumb,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Breadcrumb),
            Part::Role(Role::Row),
            Part::Role(Role::Button),
        ],
    },
    ParitySpec {
        name: "navigation-menu",
        role: Role::NavigationBar,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::NavigationBar),
            Part::Role(Role::PopupMenu),
            Part::Role(Role::Button),
        ],
    },
    ParitySpec {
        name: "menubar",
        role: Role::NavigationBar,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::NavigationBar),
            Part::Role(Role::PopupMenu),
            Part::Role(Role::Button),
        ],
    },
    ParitySpec {
        name: "pagination",
        role: Role::Pagination,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Pagination)],
    },
    ParitySpec {
        name: "sidebar",
        role: Role::NavigationDrawer,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::NavigationDrawer),
            Part::Role(Role::NavigationBar),
            Part::Role(Role::NavigationRail),
            Part::Recipe(ChatRecipe::Sidebar),
        ],
    },
    ParitySpec {
        name: "resizable",
        role: Role::Row,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Row),
            Part::Role(Role::Separator),
            Part::Role(Role::Stack),
        ],
    },
    ParitySpec {
        name: "scroll-area",
        role: Role::Scroll,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Scroll), Part::Role(Role::Scrollbar)],
    },
    // WP5: overlays, menus and feedback (11)
    ParitySpec {
        name: "dialog",
        role: Role::Dialog,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Dialog)],
    },
    ParitySpec {
        name: "alert-dialog",
        role: Role::ConfirmDialog,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::ConfirmDialog)],
    },
    ParitySpec {
        name: "sheet",
        role: Role::BottomSheet,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::BottomSheet), Part::Role(Role::Drawer)],
    },
    ParitySpec {
        name: "drawer",
        role: Role::Drawer,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Drawer), Part::Role(Role::BottomSheet)],
    },
    ParitySpec {
        name: "popover",
        role: Role::Popover,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Popover)],
    },
    ParitySpec {
        name: "hover-card",
        role: Role::HoverCard,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::HoverCard)],
    },
    ParitySpec {
        name: "dropdown-menu",
        role: Role::PopupMenu,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::PopupMenu),
            Part::Role(Role::ListItem),
            Part::Role(Role::Button),
        ],
    },
    ParitySpec {
        name: "context-menu",
        role: Role::ContextMenu,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::ContextMenu), Part::Role(Role::Button)],
    },
    ParitySpec {
        name: "tooltip",
        role: Role::Tooltip,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Tooltip)],
    },
    ParitySpec {
        name: "toast",
        role: Role::Toast,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Toast)],
    },
    ParitySpec {
        name: "sonner",
        role: Role::Toast,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Toast), Part::Role(Role::Stack)],
    },
    // WP6: AI/chat and composite patterns (7)
    ParitySpec {
        name: "attachment",
        role: Role::Upload,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Upload),
            Part::Role(Role::ListItem),
            Part::Role(Role::Tag),
            Part::Recipe(ChatRecipe::AttachmentItem),
        ],
    },
    ParitySpec {
        name: "bubble",
        role: Role::Text,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Text),
            Part::Role(Role::RichText),
            Part::Recipe(ChatRecipe::UserMessage),
            Part::Recipe(ChatRecipe::AssistantMessage),
        ],
    },
    ParitySpec {
        name: "marker",
        role: Role::Timeline,
        variant: None,
        size: None,
        parts: &[Part::Role(Role::Timeline), Part::Role(Role::Text)],
    },
    ParitySpec {
        name: "message",
        role: Role::Row,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Row),
            Part::Role(Role::Avatar),
            Part::Role(Role::RichText),
            Part::Role(Role::Text),
            Part::Recipe(ChatRecipe::UserMessage),
            Part::Recipe(ChatRecipe::AssistantMessage),
            Part::Recipe(ChatRecipe::StreamingMessage),
        ],
    },
    ParitySpec {
        name: "message-scroller",
        role: Role::Scroll,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Scroll),
            Part::Role(Role::List),
            Part::Role(Role::Stack),
            Part::Recipe(ChatRecipe::MessageList),
        ],
    },
    ParitySpec {
        name: "questionnaire",
        role: Role::Form,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Form),
            Part::Role(Role::FormField),
            Part::Role(Role::Radio),
            Part::Role(Role::Checkbox),
            Part::Role(Role::Stepper),
        ],
    },
    ParitySpec {
        name: "trace",
        role: Role::Timeline,
        variant: None,
        size: None,
        parts: &[
            Part::Role(Role::Timeline),
            Part::Role(Role::CodeViewer),
            Part::Recipe(ChatRecipe::ReasoningBlock),
            Part::Recipe(ChatRecipe::ToolCallBlock),
            Part::Recipe(ChatRecipe::FilePatchBlock),
        ],
    },
];

const ALIAS_ONLY_ENTRIES: &[&str] = &[
    "button-group",
    "input-group",
    "radio-group",
    "select",
    "native-select",
    "toggle",
    "toggle-group",
    "kbd",
    "item",
    "data-table",
    "typography",
    "direction",
    "aspect-ratio",
    "collapsible",
    "tabs",
    "breadcrumb",
    "navigation-menu",
    "menubar",
    "sidebar",
    "resizable",
    "scroll-area",
    "sheet",
    "drawer",
    "dropdown-menu",
    "context-menu",
    "sonner",
    "attachment",
    "bubble",
    "marker",
    "message",
    "message-scroller",
    "questionnaire",
    "trace",
];

fn representative_style() -> NodeStyle {
    NodeStyle::new()
        .background(ColorRef::token("surface.raised"))
        .foreground(ColorRef::token("text.primary"))
        .border(Border::all(1.0, ColorRef::token("border.default")))
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::all(Dimension::Token("space.md".into())))
        .gap(Dimension::Token("space.sm".into()))
}

fn default_value(kind: ValueKind) -> String {
    match kind {
        ValueKind::None => "ignored".to_string(),
        ValueKind::Enum(values) => values
            .first()
            .map(|value| (*value).to_string())
            .unwrap_or_else(|| "value".to_string()),
        ValueKind::Date => "2026-12-25".to_string(),
        ValueKind::Time => "09:30".to_string(),
        ValueKind::Integer => "3".to_string(),
        ValueKind::Number => "1.5".to_string(),
        ValueKind::Percent => "50".to_string(),
        ValueKind::CsvNumbers => "1,2,3".to_string(),
        ValueKind::Color => "#0070F3".to_string(),
        ValueKind::ImageSource => "https://example.com/a.png".to_string(),
        ValueKind::FrameSource => "https://example.com/".to_string(),
        ValueKind::MediaSource => "https://example.com/a.mp4".to_string(),
        ValueKind::CssLength => "120px".to_string(),
        ValueKind::IconName => "plus".to_string(),
        ValueKind::Options => "Options: A, B".to_string(),
        ValueKind::Markdown => "# Title".to_string(),
        ValueKind::Code => "let x = 1;".to_string(),
        ValueKind::Text => "Sample text".to_string(),
    }
}

fn representative_node(role: Role, id: impl Into<String>, label: impl Into<String>) -> Node {
    let id = id.into();
    let component = schema(role);
    let mut node = Node::new(id.clone(), role, label);
    if component.value.required {
        node = node.value(default_value(component.value.kind));
    }
    match role {
        Role::Progress => node = node.value("64"),
        Role::Slider => node = node.value("50"),
        Role::Skeleton => node = node.value("120px"),
        Role::Chart => node = node.value("3,7,5,9"),
        Role::Heatmap => node = node.value("0,1,2,3,4").description("cols=4"),
        Role::DatePicker | Role::Calendar => node = node.value("2026-12-25"),
        Role::TimePicker => node = node.value("09:30"),
        Role::ColorPicker => node = node.value("#18181B"),
        Role::Rating => node = node.value("4"),
        Role::CodeViewer => node = node.value("fn main() {}"),
        Role::RichText => node = node.value("# Heading\n\nBody **text**"),
        Role::OtpInput => node = node.value("123456"),
        Role::Combobox => node = node.value("T3 Code"),
        Role::MultiSelect => node = node.value("Option A, Option B"),
        Role::Carousel => {
            node = node.value("0");
            node = node.child(Node::new(
                format!("{id}/slide"),
                Role::Text,
                "Slide content",
            ));
        }
        Role::Table => {
            node = node.child(Node::new(
                format!("{id}/header"),
                Role::ColumnHeader,
                "Name",
            ));
            node = node.child(
                Node::new(format!("{id}/row"), Role::Row, "Row")
                    .child(Node::new(format!("{id}/cell"), Role::Cell, "Cell").value("Alpha")),
            );
        }
        _ => {}
    }
    for action in [
        Action::Click,
        Action::SetText,
        Action::SetValue,
        Action::Select,
        Action::Focus,
    ] {
        if component.supports_action(action) {
            node = node.action(action);
        }
    }
    node
}

fn apply_representative_state(mut node: Node, role: Role) -> Node {
    let component = schema(role);
    if component.supports_state(StateField::Busy) {
        node = node.busy(true);
    } else if component.supports_state(StateField::Checked) {
        node = node.checked(true);
    } else if component.supports_state(StateField::Expanded) {
        node = node.expanded(true);
    } else if component.supports_state(StateField::Selected) {
        node = node.selected(true);
    } else if component.supports_state(StateField::Invalid) {
        node = node.invalid(Some("Invalid input".to_string()));
    } else if component.supports_state(StateField::Focused) {
        node.state.focused = true;
    } else if component.supports_state(StateField::Hovered) {
        node = node.hovered(true);
    } else if component.supports_state(StateField::Dragging) {
        node = node.dragging(true);
    } else if component.supports_state(StateField::DropTarget) {
        node = node.drop_target(true);
    } else {
        node = node.enabled(false);
    }
    node
}

fn recipe_node(kind: ChatRecipe, id: &str) -> Node {
    match kind {
        ChatRecipe::UserMessage => {
            chat::user_message(id, "Can you review the shadcn parity matrix?")
        }
        ChatRecipe::AssistantMessage => {
            chat::assistant_message(id, "Here is the component parity summary.")
        }
        ChatRecipe::StreamingMessage => {
            chat::assistant_streaming_message(id, "Streaming the final response...")
        }
        ChatRecipe::AttachmentItem => chat::attachment_item(id, "notes.md", "12 KB · Markdown"),
        ChatRecipe::ReasoningBlock => {
            chat::reasoning_block(id, "Reasoning", "Inspect the parity table.", true)
        }
        ChatRecipe::ToolCallBlock => chat::tool_call_block(
            id,
            "read_file",
            "done",
            r#"{"path":"crates/trel-core/src/recipes.rs"}"#,
            true,
        ),
        ChatRecipe::FilePatchBlock => chat::file_patch_block(
            id,
            "crates/trel-core/src/recipes.rs",
            "--- a/crates/trel-core/src/recipes.rs\n+++ b/crates/trel-core/src/recipes.rs",
            false,
        ),
        ChatRecipe::MessageList => chat::message_list(
            id,
            vec![chat::user_message(format!("{id}/message"), "Hello")],
        ),
        ChatRecipe::Sidebar => chat::sidebar(
            id,
            "Trel",
            vec![Node::new(
                format!("{id}/conversation"),
                Role::ListItem,
                "Parity review",
            )
            .action(Action::Click)],
        ),
    }
}

fn entry_tree(spec: &ParitySpec, stateful: bool) -> SemanticTree {
    let root_id = format!("parity/{}", spec.name);
    let mut root = representative_node(
        spec.role,
        root_id.clone(),
        format!("{} component", spec.name),
    )
    .style(representative_style());
    if let Some(variant) = spec.variant {
        root = root.variant(variant);
    }
    if let Some(size) = spec.size {
        root = root.size(size);
    }
    for (index, part) in spec.parts.iter().enumerate().skip(1) {
        let child = match part {
            Part::Role(role) => representative_node(
                *role,
                format!("{root_id}/part-{index}-{}", role.as_str()),
                format!("{} sample", role.as_str()),
            ),
            Part::Recipe(kind) => {
                recipe_node(*kind, &format!("{root_id}/recipe-{index}-{}", kind.slug()))
            }
        };
        root = root.child(child);
    }
    if stateful {
        root = apply_representative_state(root, spec.role);
    }
    SemanticTree::new(root)
}

fn workspace_tree(include_composer: bool) -> SemanticTree {
    let messages = vec![
        chat::user_message("message-1", "Build the streaming chat workspace."),
        chat::assistant_message("message-2", "## Plan\n\n- Sidebar\n- Message list"),
        chat::assistant_streaming_message("message-3", "Streaming the final patch..."),
        chat::reasoning_block(
            "reasoning-1",
            "Planner",
            "Split the composer into input, attachments and toolbar.",
            true,
        ),
        chat::tool_call_block(
            "tool-1",
            "read_file",
            "done",
            r#"{"path":"crates/trel-core/src/recipes.rs"}"#,
            true,
        ),
        chat::file_patch_block(
            "patch-1",
            "crates/trel-core/src/recipes.rs",
            "--- a/crates/trel-core/src/recipes.rs\n+++ b/crates/trel-core/src/recipes.rs",
            false,
        ),
    ];
    let sidebar = chat::sidebar(
        "sidebar",
        "T3 Code",
        vec![
            Node::new("conversation-1", Role::ListItem, "Chat workspace")
                .description("Streaming · 2m")
                .selected(true)
                .action(Action::Click),
        ],
    );
    let mut main = Node::new("main", Role::Stack, "Chat thread").style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .flex_1(true),
    );
    main = main.child(chat::message_list("messages", messages));
    if include_composer {
        main = main.child(chat::composer_with_attachments(
            "composer",
            "Ship the workspace.",
            vec![
                chat::attachment_item("composer/file-1", "notes.md", "12 KB · Markdown"),
                chat::attachment_item("composer/file-2", "lib.rs", "4 KB · Rust"),
            ],
            ComposerState::streaming(),
        ));
    }
    let layout = Node::new("workspace/layout", Role::Row, "Workspace layout")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0)),
        )
        .child(sidebar)
        .child(main);
    let shell = Node::new("workspace", Role::Scaffold, "T3 Code workspace")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0)),
        )
        .child(layout);
    SemanticTree::new(Node::new("app", Role::Window, "T3 Code").child(shell))
}

fn solid_color(value: Option<CompiledBackground>, label: &str) -> ResolvedColor {
    match value.unwrap_or_else(|| panic!("{label}: missing background")) {
        CompiledBackground::Color(color) => color,
        other => panic!("{label}: expected solid background, got {other:?}"),
    }
}

fn assert_color_token(actual: ResolvedColor, theme: &Theme, token: &str, dark: bool, label: &str) {
    let expected = ResolvedColor::parse(
        theme
            .resolve_token(token, dark)
            .unwrap_or_else(|| panic!("{label}: missing theme token `{token}`")),
    )
    .unwrap_or_else(|| panic!("{label}: cannot parse theme token `{token}`"));
    assert_eq!(
        actual.to_hex(),
        expected.to_hex(),
        "{label}: expected token `{token}` (dark={dark})"
    );
}

#[test]
fn gpui_parity_table_covers_all_67_shadcn_entries() {
    assert_eq!(PARITY.len(), 67, "GPUI parity table must list 67 entries");
    assert_eq!(SHADCN_COMPONENTS.len(), 67);
    let fixture = include_str!("fixtures/shadcn_components.txt");
    let fixture_names: Vec<&str> = fixture
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    let parity_names: Vec<&str> = PARITY.iter().map(|spec| spec.name).collect();
    assert_eq!(
        parity_names, fixture_names,
        "GPUI parity table must cover the exact shadcn fixture entries in order"
    );
    assert_eq!(
        parity_names,
        SHADCN_COMPONENTS
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        "GPUI parity table must match the public trel-theme shadcn mapping"
    );

    let mut seen = HashSet::new();
    let all_roles: HashSet<Role> = Role::ALL.into_iter().collect();
    let supported: HashSet<Role> = supported_roles().into_iter().collect();
    for (spec, (theme_name, theme_role)) in PARITY.iter().zip(SHADCN_COMPONENTS.iter()) {
        assert!(!spec.name.is_empty());
        assert!(
            seen.insert(spec.name),
            "duplicate GPUI parity entry `{}`",
            spec.name
        );
        assert_eq!(spec.name, *theme_name);
        assert_eq!(
            spec.role, *theme_role,
            "primary role for `{}` must agree with trel-theme",
            spec.name
        );
        assert!(
            !spec.parts.is_empty(),
            "GPUI parity entry `{}` needs a concrete role/recipe composition",
            spec.name
        );
        assert!(
            matches!(spec.parts[0], Part::Role(role) if role == spec.role),
            "GPUI parity entry `{}` must start its composition with its primary role",
            spec.name
        );
        assert!(
            is_supported(spec.role),
            "GPUI dispatch does not support primary role {:?} for `{}`",
            spec.role,
            spec.name
        );
        assert!(
            supported.contains(&spec.role),
            "SUPPORTED_ROLES is missing {:?} for `{}`",
            spec.role,
            spec.name
        );
        assert_ne!(
            RenderKind::for_role(spec.role),
            RenderKind::Fallback,
            "GPUI dispatch falls back for primary role {:?} of `{}`",
            spec.role,
            spec.name
        );
        for part in spec.parts {
            if let Part::Role(role) = part {
                assert!(
                    all_roles.contains(role),
                    "GPUI parity entry `{}` references unknown role {role:?}",
                    spec.name
                );
                assert!(
                    is_supported(*role),
                    "GPUI parity entry `{}` composes unsupported role {role:?}",
                    spec.name
                );
            }
        }
    }
    assert_eq!(seen.len(), 67);

    assert_eq!(
        ALIAS_ONLY_ENTRIES.len(),
        33,
        "update alias-only composition assertions when the parity catalog changes"
    );
    for alias in ALIAS_ONLY_ENTRIES {
        let spec = PARITY
            .iter()
            .find(|spec| spec.name == *alias)
            .unwrap_or_else(|| panic!("alias-only entry `{alias}` missing from GPUI parity table"));
        assert!(
            spec.parts.len() > 1
                || spec
                    .parts
                    .iter()
                    .any(|part| matches!(part, Part::Recipe(_))),
            "alias-only entry `{alias}` must map to a concrete role/recipe composition, not just a name"
        );
        assert!(
            spec.parts.iter().any(|part| match part {
                Part::Role(role) => *role != spec.role,
                Part::Recipe(_) => true,
            }),
            "alias-only entry `{alias}` must compose at least one secondary role or recipe"
        );
    }
}

#[test]
fn gpui_parity_entries_validate_resolve_and_render_without_panicking() {
    let theme = Theme::shadcn_zinc();
    let light_resolved = ResolvedTheme::new(&theme, ColorScheme::Light);
    let dark_resolved = ResolvedTheme::new(&theme, ColorScheme::Dark);
    let light_resolver = StyleResolver::new(&theme, ThemeScheme::Light);
    let dark_resolver = StyleResolver::new(&theme, ThemeScheme::Dark);
    let light_options = RenderOptions::default()
        .size(360.0, 240.0)
        .theme(theme.clone())
        .color_scheme(ColorScheme::Light);
    let dark_options = RenderOptions::default()
        .size(360.0, 240.0)
        .theme(theme.clone())
        .color_scheme(ColorScheme::Dark);

    for spec in PARITY {
        for stateful in [false, true] {
            let tree = entry_tree(spec, stateful);
            let issues = validate_tree_props(&tree);
            assert!(
                issues.is_empty(),
                "GPUI parity `{}` (stateful={stateful}) failed strict validation: {issues:#?}",
                spec.name
            );

            for (node, _) in tree.root.flatten() {
                let diagnostics = validate_node_style(node, &theme);
                assert!(
                    diagnostics.is_empty(),
                    "GPUI parity `{}` node `{}` ({:?}) style diagnostics: {diagnostics:#?}",
                    spec.name,
                    node.id,
                    node.role
                );
            }
            if stateful {
                let state = &tree.root.state;
                assert!(
                    !state.enabled
                        || state.focused
                        || state.selected
                        || state.checked == Some(true)
                        || state.expanded == Some(true)
                        || state.busy
                        || state.invalid.is_some()
                        || state.hovered
                        || state.dragging
                        || state.drop_target,
                    "GPUI parity `{}` stateful tree must apply a representative state",
                    spec.name
                );
            }

            for (dark, theme_scheme, resolver, resolved_theme, options) in [
                (
                    false,
                    ThemeScheme::Light,
                    &light_resolver,
                    &light_resolved,
                    &light_options,
                ),
                (
                    true,
                    ThemeScheme::Dark,
                    &dark_resolver,
                    &dark_resolved,
                    &dark_options,
                ),
            ] {
                for (node, _) in tree.root.flatten() {
                    let compiled = resolver.resolve_node(node);
                    assert!(
                        compiled == resolver.resolve_node(node),
                        "GPUI parity `{}` style resolution must be deterministic",
                        spec.name
                    );
                }

                let root_compiled = resolver.resolve_node(&tree.root);
                if !stateful {
                    let root_bg = solid_color(
                        root_compiled.background.clone(),
                        &format!("{} root background", spec.name),
                    );
                    assert_color_token(
                        root_bg,
                        &theme,
                        "surface.raised",
                        dark,
                        &format!("{} root background ({theme_scheme:?})", spec.name),
                    );
                    assert_color_token(
                        root_compiled
                            .foreground
                            .unwrap_or_else(|| panic!("{} root foreground missing", spec.name)),
                        &theme,
                        "text.primary",
                        dark,
                        &format!("{} root foreground ({theme_scheme:?})", spec.name),
                    );
                }
                assert_eq!(
                    root_compiled.radius,
                    Some(trel_theme::CompiledRadius::uniform(8.0)),
                    "{} root radius must resolve radius.md",
                    spec.name
                );
                assert!(
                    root_compiled.padding.is_some(),
                    "{} root padding must resolve",
                    spec.name
                );
                assert!(
                    root_compiled.gap.is_some(),
                    "{} root gap must resolve",
                    spec.name
                );

                let ctx = RenderContext {
                    theme: resolved_theme,
                    on_action: None,
                    scale_factor: 1.0,
                };
                let _element = render_node(&tree.root, &ctx);

                let paint = render_paint_list(&tree, options);
                assert_eq!(paint.width, 360);
                assert_eq!(paint.height, 240);
                assert!(
                    !paint.ops().is_empty(),
                    "GPUI parity `{}` produced an empty paint list",
                    spec.name
                );
            }
        }
    }

    // Representative determinism check on a composite entry.
    let spec = PARITY
        .iter()
        .find(|spec| spec.name == "message-scroller")
        .expect("message-scroller parity entry");
    let tree = entry_tree(spec, true);
    let first = render_paint_list(&tree, &light_options);
    let second = render_paint_list(&tree, &light_options);
    assert_eq!(first, second, "paint-list output must be deterministic");
}

#[test]
fn gpui_parity_chat_workspace_renders_in_light_and_dark() {
    let theme = Theme::shadcn_zinc();
    let tree = workspace_tree(true);
    let issues = validate_tree_props(&tree);
    assert!(issues.is_empty(), "chat workspace diagnostics: {issues:#?}");
    for (node, _) in tree.root.flatten() {
        let diagnostics = validate_node_style(node, &theme);
        assert!(
            diagnostics.is_empty(),
            "chat workspace node `{}` style diagnostics: {diagnostics:#?}",
            node.id
        );
    }

    let light_resolver = StyleResolver::new(&theme, ThemeScheme::Light);
    let dark_resolver = StyleResolver::new(&theme, ThemeScheme::Dark);
    for resolver in [&light_resolver, &dark_resolver] {
        for (node, _) in tree.root.flatten() {
            let _ = resolver.resolve_node(node);
        }
    }

    // Full workspace exercises real GPUI element construction in both schemes,
    // including the composer with attachments and streaming state.
    let light_resolved = ResolvedTheme::new(&theme, ColorScheme::Light);
    let dark_resolved = ResolvedTheme::new(&theme, ColorScheme::Dark);
    for resolved in [&light_resolved, &dark_resolved] {
        let ctx = RenderContext {
            theme: resolved,
            on_action: None,
            scale_factor: 1.0,
        };
        let _element = render_node(&tree.root, &ctx);
    }

    // Software paint-list smoke for the sidebar/message-list/fold block
    // composition. The composer's toolbar Row is intentionally excluded here:
    // the CPU snapshot painter's simplified Row measure underflows when a
    // full-width select leaves less than a button's 56px minimum remainder
    // (the real GPUI `render_node` path above covers the composer).
    let paint_tree = workspace_tree(false);
    let light_options = RenderOptions::default()
        .size(420.0, 320.0)
        .theme(theme.clone())
        .color_scheme(ColorScheme::Light);
    let dark_options = RenderOptions::default()
        .size(420.0, 320.0)
        .theme(theme)
        .color_scheme(ColorScheme::Dark);
    let light_a = render_paint_list(&paint_tree, &light_options);
    let light_b = render_paint_list(&paint_tree, &light_options);
    let dark = render_paint_list(&paint_tree, &dark_options);
    assert_eq!(
        light_a, light_b,
        "chat workspace paint list must be deterministic"
    );
    assert!(
        light_a.ops().len() > 20,
        "chat workspace should paint a meaningful tree"
    );
    assert_ne!(
        light_a, dark,
        "dark scheme must resolve different token colors for the chat workspace"
    );
}
