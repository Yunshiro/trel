//! Structured Markdown rendering helpers for native `RichText`.
//!
//! Reuses the shared `trel-render-html::markdown` parser so native and HTML
//! previews consume the exact same block/inline model. Rendering maps the
//! structured blocks to GPUI elements; no HTML is ever emitted or interpreted.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Bounds, Entity, Pixels, SharedString};
use trel_render_html::markdown::{
    Block, ChatBlock, ChatStatus, Inline, ListItem as MdListItem, ListKind, MarkdownDelta,
    MarkdownDocument, MarkdownStream, TableAlignment,
};

use crate::components::render::styled_text;
use crate::text::TypeScale;
use crate::theme::{Color, ResolvedTheme};
use crate::view::TrelView;

/// Stable local fold-state key for a top-level chat block in a RichText node.
pub fn chat_fold_key(node_id: &str, block_index: usize) -> String {
    format!("{node_id}::chat::{block_index}")
}

/// Diagnostics for an incremental native `RichText` Markdown cache.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownCacheStats {
    /// Number of times the source was parsed from scratch (new node or reset
    /// after a non-append edit).
    pub full_parses: usize,
    /// Number of appended tails fed through `trel_render_html::markdown::MarkdownStream`.
    pub incremental_feeds: usize,
    /// Total bytes fed incrementally.
    pub appended_bytes: usize,
    /// Block delta produced by the most recent source update.
    pub last_delta: MarkdownDelta,
}

/// Incremental native Markdown cache for one `RichText` semantic node.
///
/// The host supplies the full `RichText.value` string (the semantic tree has
/// no per-block child nodes). When the new value extends the previous value
/// (streaming chat tokens), only the appended tail is fed through the shared
/// [`MarkdownStream`], which retains finalized blocks and re-parses just the
/// mutable tail block; otherwise the cache resets with one full parse. Rendering
/// always consumes the cached [`MarkdownDocument`] so the displayed blocks are
/// byte-for-byte the same structured model as a one-shot parse.
#[derive(Clone, Debug)]
pub struct StreamingMarkdownCache {
    source: String,
    stream: MarkdownStream,
    full_parses: usize,
    incremental_feeds: usize,
    appended_bytes: usize,
    last_delta: MarkdownDelta,
}

impl Default for StreamingMarkdownCache {
    fn default() -> Self {
        Self {
            source: String::new(),
            stream: MarkdownStream::new(),
            full_parses: 0,
            incremental_feeds: 0,
            appended_bytes: 0,
            last_delta: MarkdownDelta::default(),
        }
    }
}

impl StreamingMarkdownCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a cache pre-populated with `source` (one full parse when non-empty).
    pub fn from_source(source: &str) -> Self {
        let mut cache = Self::new();
        cache.update(source);
        cache
    }

    pub fn document(&self) -> &MarkdownDocument {
        self.stream.document()
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn stats(&self) -> MarkdownCacheStats {
        MarkdownCacheStats {
            full_parses: self.full_parses,
            incremental_feeds: self.incremental_feeds,
            appended_bytes: self.appended_bytes,
            last_delta: self.last_delta.clone(),
        }
    }

    pub fn last_delta(&self) -> &MarkdownDelta {
        &self.last_delta
    }

    /// Updates the cached source and returns `true` when the source changed.
    ///
    /// Identical input is a no-op (no parse, no feed). Prefix appends are fed
    /// incrementally; resets/edits elsewhere trigger one full re-parse.
    pub fn update(&mut self, source: &str) -> bool {
        if source == self.source {
            return false;
        }
        let old_blocks = self.stream.document().blocks.clone();
        if self.source.is_empty() && !source.is_empty() {
            // First meaningful content counts as a full parse.
            self.stream = MarkdownStream::from_source(source);
            self.full_parses += 1;
            self.last_delta = MarkdownDocument { blocks: old_blocks }.diff(self.stream.document());
        } else if let Some(tail) = source.strip_prefix(self.source.as_str()) {
            if tail.is_empty() {
                return false;
            }
            self.last_delta = self.stream.feed(tail);
            self.incremental_feeds += 1;
            self.appended_bytes += tail.len();
        } else {
            // Non-append edit (truncate/replace): reset with one full parse.
            self.stream = MarkdownStream::from_source(source);
            self.full_parses += 1;
            self.last_delta = MarkdownDocument { blocks: old_blocks }.diff(self.stream.document());
        }
        self.source.clear();
        self.source.push_str(source);
        true
    }
}

/// Stateful fold wiring passed by the stateful RichText renderer. Static
/// previews pass `None` and render chat blocks non-interactively.
pub(crate) struct FoldController<'a> {
    pub node_id: &'a str,
    pub view: Entity<TrelView>,
    pub folds: &'a HashMap<String, bool>,
    pub anchor_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

type FoldRef<'a> = Option<(&'a FoldController<'a>, usize)>;

fn inline_color(theme: &ResolvedTheme) -> Color {
    theme.colors.accent_dot
}

fn render_inlines(inlines: &[Inline], theme: &ResolvedTheme) -> Vec<AnyElement> {
    let mut out = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Text(text) => {
                if !text.is_empty() {
                    out.push(
                        styled_text(
                            div().child(SharedString::from(text.clone())),
                            theme,
                            TypeScale::Body,
                            theme.colors.ink,
                        )
                        .into_any_element(),
                    );
                }
            }
            Inline::Code(code) => {
                out.push(
                    styled_text(
                        div()
                            .px(px(4.0))
                            .rounded(px(theme.radii.sm))
                            .bg(theme.colors.subtle.to_gpui())
                            .child(SharedString::from(code.clone())),
                        theme,
                        TypeScale::Mono,
                        theme.colors.ink,
                    )
                    .into_any_element(),
                );
            }
            Inline::SoftBreak => {
                out.push(
                    styled_text(
                        div().child(SharedString::from("\n")),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink,
                    )
                    .into_any_element(),
                );
            }
            Inline::Emphasis(children) => {
                let element = styled_text(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .italic()
                        .children(render_inlines(children, theme)),
                    theme,
                    TypeScale::Body,
                    theme.colors.ink,
                );
                out.push(element.into_any_element());
            }
            Inline::Strong(children) => {
                out.push(
                    styled_text(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .font(theme.fonts.body.font(700))
                            .children(render_inlines(children, theme)),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink,
                    )
                    .into_any_element(),
                );
            }
            Inline::Strikethrough(children) => {
                out.push(
                    styled_text(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .line_through()
                            .children(render_inlines(children, theme)),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink_muted,
                    )
                    .into_any_element(),
                );
            }
            Inline::Link { label, href } => {
                let mut row = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .children(render_inlines(label, theme));
                row = row.child(
                    styled_text(
                        div().child(SharedString::from(format!(" ({href})"))),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    )
                    .into_any_element(),
                );
                out.push(
                    styled_text(row.underline(), theme, TypeScale::Body, inline_color(theme))
                        .into_any_element(),
                );
            }
        }
    }
    out
}

fn render_inline_block(inlines: &[Inline], theme: &ResolvedTheme) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .children(render_inlines(inlines, theme))
        .into_any_element()
}

fn render_list_item(
    item: &MdListItem,
    marker: String,
    theme: &ResolvedTheme,
    depth: usize,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(theme.spacing.xs))
        .pl(px(depth as f32 * theme.spacing.lg))
        .child(styled_text(
            div().min_w(px(18.0)).child(SharedString::from(marker)),
            theme,
            TypeScale::Body,
            theme.colors.ink_muted,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .flex_1()
                .child(render_inline_block(&item.content, theme)),
        );
    if !item.blocks.is_empty() {
        let nested: Vec<AnyElement> = item
            .blocks
            .iter()
            .map(|block| render_block(block, theme, depth + 1, None))
            .collect();
        row = row.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .flex_1()
                .children(nested),
        );
    }
    row.into_any_element()
}

fn render_block(
    block: &Block,
    theme: &ResolvedTheme,
    depth: usize,
    fold: FoldRef<'_>,
) -> AnyElement {
    match block {
        Block::Heading { level, content } => {
            let scale = match level {
                1 => TypeScale::Display,
                2 => TypeScale::Heading,
                3 => TypeScale::Title,
                _ => TypeScale::Label,
            };
            styled_text(
                div().w_full().child(render_inline_block(content, theme)),
                theme,
                scale,
                theme.colors.ink,
            )
            .into_any_element()
        }
        Block::Paragraph { content } => styled_text(
            div().w_full().child(render_inline_block(content, theme)),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        )
        .into_any_element(),
        Block::List(list) => {
            let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
            for (index, item) in list.items.iter().enumerate() {
                let marker = match list.kind {
                    ListKind::Unordered => "•".to_string(),
                    ListKind::Ordered => format!("{}.", list.start.unwrap_or(1) + index as u64),
                };
                column = column.child(render_list_item(item, marker, theme, depth));
            }
            column.into_any_element()
        }
        Block::BlockQuote { blocks } => div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .pl(px(theme.spacing.md))
            .border_l_2()
            .border_color(theme.colors.hairline.to_hsla())
            .children(
                blocks
                    .iter()
                    .map(|block| render_block(block, theme, depth, None)),
            )
            .into_any_element(),
        Block::CodeBlock { language, code } => {
            let mut panel = div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .bg(theme.colors.subtle.to_gpui())
                .p(px(theme.spacing.sm));
            if let Some(language) = language.as_deref().filter(|lang| !lang.is_empty()) {
                panel = panel.child(styled_text(
                    div().child(SharedString::from(language.to_string())),
                    theme,
                    TypeScale::Caption,
                    theme.colors.ink_muted,
                ));
            }
            let lines = crate::syntax::render_shared_code_lines(language.as_deref(), code, theme);
            panel
                .child(div().flex().flex_col().children(lines))
                .into_any_element()
        }
        Block::Table(table) => {
            let mut rows = Vec::new();
            let header_cells: Vec<AnyElement> = table
                .header
                .iter()
                .enumerate()
                .map(|(index, cell)| {
                    let align = table
                        .alignments
                        .get(index)
                        .copied()
                        .unwrap_or(TableAlignment::None);
                    table_cell(cell, theme, true, align)
                })
                .collect();
            rows.push(
                div()
                    .flex()
                    .flex_row()
                    .w_full()
                    .border_b_1()
                    .border_color(theme.colors.hairline.to_hsla())
                    .children(header_cells)
                    .into_any_element(),
            );
            for row in &table.rows {
                let cells: Vec<AnyElement> = row
                    .iter()
                    .enumerate()
                    .map(|(index, cell)| {
                        let align = table
                            .alignments
                            .get(index)
                            .copied()
                            .unwrap_or(TableAlignment::None);
                        table_cell(cell, theme, false, align)
                    })
                    .collect();
                rows.push(
                    div()
                        .flex()
                        .flex_row()
                        .w_full()
                        .border_b_1()
                        .border_color(theme.colors.hairline.to_hsla())
                        .children(cells)
                        .into_any_element(),
                );
            }
            div()
                .flex()
                .flex_col()
                .w_full()
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .overflow_hidden()
                .children(rows)
                .into_any_element()
        }
        Block::HorizontalRule => div()
            .w_full()
            .h(px(1.0))
            .bg(theme.colors.hairline.to_gpui())
            .into_any_element(),
        Block::Chat(chat) => render_chat_block(chat, theme, fold),
    }
}

fn status_label(status: Option<ChatStatus>) -> Option<&'static str> {
    status.map(ChatStatus::label)
}

fn render_chat_block(chat: &ChatBlock, theme: &ResolvedTheme, fold: FoldRef<'_>) -> AnyElement {
    let (kind, title, status, body, is_patch, open_default) = match chat {
        ChatBlock::Reasoning(block) => (
            "Reasoning",
            block
                .title
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "Reasoning".to_string()),
            block.status,
            block.content.clone(),
            false,
            block.open,
        ),
        ChatBlock::ToolCall(block) => {
            let title = match (block.name.as_deref(), block.id.as_deref()) {
                (Some(name), Some(id)) => format!("{name} ({id})"),
                (Some(name), None) => name.to_string(),
                (None, Some(id)) => format!("Tool ({id})"),
                (None, None) => "Tool call".to_string(),
            };
            (
                "Tool call",
                title,
                block.status,
                block.content.clone(),
                false,
                block.open,
            )
        }
        ChatBlock::FilePatch(block) => {
            let path = block
                .path
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "File patch".to_string());
            (
                "File patch",
                path,
                block.status,
                block.patch.clone(),
                true,
                block.open,
            )
        }
    };
    let key = fold.map(|(controller, index)| chat_fold_key(controller.node_id, index));
    let open = match (fold, key.as_deref()) {
        (Some((controller, _)), Some(key)) => {
            controller.folds.get(key).copied().unwrap_or(open_default)
        }
        _ => open_default,
    };
    let chevron = if open { "▾" } else { "▸" };
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .child(styled_text(
            div().child(SharedString::from(chevron)),
            theme,
            TypeScale::Caption,
            theme.colors.ink_muted,
        ))
        .child(styled_text(
            div().child(SharedString::from(format!("{kind}: {title}"))),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if let Some(label) = status_label(status) {
        let tone = match status {
            Some(ChatStatus::Error) => theme.colors.ink,
            Some(ChatStatus::Done) => theme.colors.ink_muted,
            _ => theme.colors.accent_dot,
        };
        header = header.child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Caption,
            tone,
        ));
    }
    let mut header: AnyElement = header.into_any_element();
    if let (Some((controller, _)), Some(key)) = (fold, key.as_deref()) {
        let view = controller.view.clone();
        let toggle_key = key.to_string();
        let probe_key = format!("{key}::summary");
        let bounds_map = controller.anchor_bounds.clone();
        let view_id = view.entity_id();
        let probe = gpui::canvas(
            move |bounds, _window, cx| {
                let changed = {
                    let mut map = bounds_map.borrow_mut();
                    match map.get(&probe_key) {
                        Some(previous) if *previous == bounds => false,
                        _ => {
                            map.insert(probe_key.clone(), bounds);
                            true
                        }
                    }
                };
                if changed {
                    cx.notify(view_id);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full();
        header = div()
            .relative()
            .w_full()
            .id(format!("{key}::summary"))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let key = toggle_key.clone();
                view.update(cx, |view, cx| {
                    view.toggle_chat_fold(&key, open_default, cx);
                });
            })
            .child(header)
            .child(probe)
            .into_any_element();
    }
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .p(px(theme.spacing.sm))
        .child(header);
    if open {
        let body: AnyElement = if is_patch {
            let lines = crate::syntax::render_shared_code_lines(Some("diff"), &body, theme);
            div().flex().flex_col().children(lines).into_any_element()
        } else {
            styled_text(
                div().child(SharedString::from(body)),
                theme,
                TypeScale::Small,
                theme.colors.ink_secondary,
            )
            .into_any_element()
        };
        card = card.child(body);
    }
    card.into_any_element()
}

fn table_cell(
    content: &[Inline],
    theme: &ResolvedTheme,
    header: bool,
    align: TableAlignment,
) -> AnyElement {
    let mut cell = styled_text(
        div()
            .flex_1()
            .px(px(theme.spacing.sm))
            .py(px(6.0))
            .child(render_inline_block(content, theme)),
        theme,
        if header {
            TypeScale::Label
        } else {
            TypeScale::Small
        },
        if header {
            theme.colors.ink
        } else {
            theme.colors.ink_secondary
        },
    );
    if header {
        cell = cell.font(theme.fonts.body.font(650));
    }
    let justify = match align {
        TableAlignment::Center => cell.justify_center(),
        TableAlignment::Right => cell.justify_end(),
        TableAlignment::Left | TableAlignment::None => cell.justify_start(),
    };
    justify.into_any_element()
}

/// Renders already-parsed structured Markdown blocks for a `RichText` node.
fn render_markdown_document(doc: &MarkdownDocument, theme: &ResolvedTheme) -> AnyElement {
    if doc.blocks.is_empty() {
        return styled_text(
            div().child(SharedString::from("")),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        )
        .into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .children(
            doc.blocks
                .iter()
                .map(|block| render_block(block, theme, 0, None)),
        )
        .into_any_element()
}

/// Renders structured Markdown blocks for a `RichText` node.
pub fn render_markdown_blocks(source: &str, theme: &ResolvedTheme) -> AnyElement {
    let cache = StreamingMarkdownCache::from_source(source);
    render_markdown_document(cache.document(), theme)
}

/// Renders a cached Markdown document with locally interactive chat folds.
pub(crate) fn render_markdown_blocks_interactive(
    doc: &MarkdownDocument,
    theme: &ResolvedTheme,
    controller: &FoldController<'_>,
) -> AnyElement {
    if doc.blocks.is_empty() {
        return styled_text(
            div().child(SharedString::from("")),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        )
        .into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .children(
            doc.blocks
                .iter()
                .enumerate()
                .map(|(index, block)| render_block(block, theme, 0, Some((controller, index)))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, ResolvedTheme};
    use trel_theme::Theme;

    #[test]
    fn markdown_model_is_reused_for_native_blocks() {
        let doc = trel_render_html::markdown::MarkdownDocument::parse(
            "# Title\n\n- **bold** and `code`\n\n```rust\nlet x = 1;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n> quote\n\n---",
        );
        assert!(matches!(doc.blocks[0], Block::Heading { level: 1, .. }));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::List(_))));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::CodeBlock { .. })));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table(_))));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::BlockQuote { .. })));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::HorizontalRule)));
        let theme = ResolvedTheme::new(&Theme::light(), ColorScheme::Light);
        let _ = render_markdown_blocks("plain", &theme);
    }

    #[test]
    fn streaming_cache_only_reparses_appended_tail_and_matches_one_shot_document() {
        let mut cache = StreamingMarkdownCache::from_source("# Title\n\nHello");
        assert_eq!(cache.stats().full_parses, 1);
        assert_eq!(cache.stats().incremental_feeds, 0);
        assert_eq!(cache.stats().appended_bytes, 0);

        // Identical source is a no-op.
        assert!(!cache.update("# Title\n\nHello"));
        assert_eq!(cache.stats().full_parses, 1);
        assert_eq!(cache.stats().incremental_feeds, 0);

        // Stream token chunks that keep an open paragraph and then a fence.
        let chunks = [
            " world",
            "\n\n- one\n- two",
            "\n\n```rust\nfn main() {",
            "\n    println!(\"hi\");\n}\n```",
            "\n\n## End",
        ];
        let mut full = String::from("# Title\n\nHello");
        for chunk in chunks {
            full.push_str(chunk);
            let before_blocks = cache.document().blocks.clone();
            assert!(cache.update(&full));
            let one_shot = MarkdownDocument::parse(&full);
            assert_eq!(cache.document(), &one_shot, "chunk {chunk:?}");
            assert_eq!(cache.document().block_hashes(), one_shot.block_hashes());
            assert_eq!(
                cache.document().render_html(),
                one_shot.render_html(),
                "final HTML blocks match one-shot parse"
            );
            // The reported block delta applies cleanly to the previous doc.
            let previous = MarkdownDocument {
                blocks: before_blocks,
            };
            assert_eq!(
                previous.patch(cache.last_delta()),
                Some(cache.document().clone()),
                "delta reconstructs the cached doc for chunk {chunk:?}"
            );
        }
        let stats = cache.stats();
        assert_eq!(
            stats.full_parses, 1,
            "append streaming never re-parses from scratch"
        );
        assert_eq!(stats.incremental_feeds, chunks.len());
        assert_eq!(
            stats.appended_bytes,
            chunks.iter().map(|chunk| chunk.len()).sum::<usize>()
        );

        // Non-append edits (truncate or replace) reset with a single full parse.
        let replaced = "# Other\n\nBody";
        assert!(cache.update(replaced));
        assert_eq!(cache.stats().full_parses, 2);
        assert_eq!(cache.document(), &MarkdownDocument::parse(replaced));
        assert!(cache.update(""));
        assert_eq!(cache.stats().full_parses, 3);
        assert!(cache.document().blocks.is_empty());
        assert!(cache.update("fresh"));
        assert_eq!(cache.stats().full_parses, 4);
        assert_eq!(cache.document(), &MarkdownDocument::parse("fresh"));
    }

    #[test]
    fn streaming_cache_preserves_chat_blocks_and_highlights_during_updates() {
        let mut cache = StreamingMarkdownCache::new();
        let first = "```reasoning status=running\nthinking";
        cache.update(first);
        assert!(matches!(cache.document().blocks[0], Block::Chat(_)));
        let complete = format!("{first}\nmore\n```\n\n```rust\nlet x = 1;\n```\n");
        cache.update(&complete);
        let one_shot = MarkdownDocument::parse(&complete);
        assert_eq!(cache.document(), &one_shot);
        assert_eq!(cache.document().render_html(), one_shot.render_html());
        assert!(cache.stats().incremental_feeds >= 1);
        assert_eq!(cache.stats().full_parses, 1);
    }
}
