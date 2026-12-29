//! Structured, escaping-first Markdown model and HTML renderer for RichText.
//!
//! The parser produces a small public block/inline tree ([`MarkdownDocument`]) that can be
//! parsed once and consumed by multiple renderers (the HTML preview renderer here and a
//! future native rich-text renderer). Parsing is line-oriented and intentionally tolerant:
//! unclosed fences extend to the end of the input and unclosed inline delimiters stay
//! literal, so partial chat content is always renderable.
//!
//! Supported syntax:
//! - blocks: ATX headings (`#`..`######`), paragraphs, nested unordered/ordered lists,
//!   blockquotes, fenced code blocks (```` ``` ```` / `~~~`) with optional language info,
//!   pipe tables with alignment, horizontal rules, and collapsible chat blocks;
//! - inline: emphasis (`*`/`_`), strong (`**`/`__`), strikethrough (`~~`), inline code,
//!   safe links (`[label](href)`), backslash escapes, and soft line breaks (`<br>`);
//! - chat fences (Markdown extensions parsed into [`ChatBlock`], also constructible directly):
//!   `reasoning`/`thinking`, `tool`/`tool_call`, and `patch`/`file_patch`, with optional
//!   `status=running|done|error`, `open`, and kind-specific label attributes;
//! - fenced code blocks are syntax-highlighted by [`crate::highlight`] for common languages
//!   (`rust`, `json`, `js`/`ts`, `python`, `bash`/`shell`, `toml`, `html`/`xml`, `css`,
//!   `diff`) with plain escaped fallback for everything else.
//!
//! Streaming hosts can use [`MarkdownStream`] to feed deltas incrementally: finalized blocks
//! are kept while only the current tail block is re-parsed, and each `feed` returns a
//! block-level [`MarkdownDelta`]. [`MarkdownDocument::diff`] / [`MarkdownDocument::patch`]
//! expose the same delta for callers that already hold full documents; [`Block::stable_hash`]
//! and [`MarkdownDocument::block_hashes`] provide deterministic block identities.
//!
//! Out of scope for this model: raw HTML (always escaped), setext headings, reference
//! links/images, autolinks, and arbitrary nested block containers inside list items (nested
//! lists and indented continuation lines are supported).
//!
//! Security model: source text is never interpreted as raw HTML. Every text, code, link
//! label, table cell, language label, chat title/label/body, and patch line is escaped at
//! render time, and link targets are filtered through the same allowlist as other preview
//! links (`safe_link_href`). The allowed URL check is applied both while parsing and while
//! rendering, so hand-built [`Inline::Link`] values cannot bypass it.

use crate::escape_html;
use crate::highlight::render_highlighted_html;
use crate::util::safe_link_href;
use std::fmt::Write as _;
use trel_core::Node;

/// A parsed Markdown document: an ordered list of top-level blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    pub blocks: Vec<Block>,
}

/// One block-level Markdown element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// ATX heading (`#` through `######`). Levels are normalized to `1..=6`.
    Heading { level: u8, content: Vec<Inline> },
    /// Paragraph, with single source newlines represented as [`Inline::SoftBreak`].
    Paragraph { content: Vec<Inline> },
    /// Ordered or unordered list.
    List(ListBlock),
    /// Blockquote containing nested blocks (paragraphs, lists, headings, code, ...).
    BlockQuote { blocks: Vec<Block> },
    /// Fenced code block with an optional first-word language/info token.
    CodeBlock {
        language: Option<String>,
        code: String,
    },
    /// Pipe table with a header row, column alignments and optional body rows.
    Table(TableBlock),
    /// Thematic break (`---`, `***`, `___`).
    HorizontalRule,
    /// Collapsible chat block (reasoning, tool call, or file patch) rendered as `<details>`.
    Chat(ChatBlock),
}

/// Streaming status for a collapsible [`ChatBlock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatStatus {
    Running,
    Done,
    Error,
}

impl ChatStatus {
    /// Stable lowercase identifier used in HTML `data-status` attributes.
    pub fn as_str(self) -> &'static str {
        match self {
            ChatStatus::Running => "running",
            ChatStatus::Done => "done",
            ChatStatus::Error => "error",
        }
    }

    /// Human-readable status label rendered in the summary.
    pub fn label(self) -> &'static str {
        match self {
            ChatStatus::Running => "Running",
            ChatStatus::Done => "Done",
            ChatStatus::Error => "Error",
        }
    }

    /// Parses `running` / `done` / `error` case-insensitively.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "running" => Some(ChatStatus::Running),
            "done" => Some(ChatStatus::Done),
            "error" => Some(ChatStatus::Error),
            _ => None,
        }
    }
}

/// A public chat-specific block model exported alongside Markdown blocks.
///
/// Chat blocks are Markdown fence extensions (`reasoning`, `tool_call`, `file_patch` and
/// aliases) that parse into this enum, so hosts can also build them directly without going
/// through source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatBlock {
    Reasoning(ReasoningBlock),
    ToolCall(ToolCallBlock),
    FilePatch(FilePatchBlock),
}

/// Collapsible reasoning / thinking transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReasoningBlock {
    /// Optional summary label; defaults to `Reasoning` when absent or empty.
    pub title: Option<String>,
    pub status: Option<ChatStatus>,
    /// Whether the `<details>` element starts expanded.
    pub open: bool,
    pub content: String,
}

/// Collapsible tool invocation details (arguments or result payload text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCallBlock {
    /// Optional call identifier shown next to the summary.
    pub id: Option<String>,
    /// Optional tool name shown in the summary.
    pub name: Option<String>,
    pub status: Option<ChatStatus>,
    /// Whether the `<details>` element starts expanded.
    pub open: bool,
    pub content: String,
}

/// Collapsible file patch rendered line-by-line with diff styling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePatchBlock {
    /// Optional file path label; if absent the `+++` header of the patch is used.
    pub path: Option<String>,
    pub status: Option<ChatStatus>,
    /// Whether the `<details>` element starts expanded.
    pub open: bool,
    pub patch: String,
}

/// Ordered or unordered list metadata and items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListBlock {
    pub kind: ListKind,
    /// Starting number for ordered lists (`Some(n)`), `None` for unordered lists.
    pub start: Option<u64>,
    pub items: Vec<ListItem>,
}

/// List marker style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Unordered,
    Ordered,
}

/// A single list item: inline content plus nested blocks (typically nested lists).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub content: Vec<Inline>,
    pub blocks: Vec<Block>,
}

/// Pipe table: header cells, column alignments and body rows normalized to the header width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableBlock {
    pub header: Vec<Vec<Inline>>,
    pub alignments: Vec<TableAlignment>,
    pub rows: Vec<Vec<Vec<Inline>>>,
}

/// Column alignment declared by the table delimiter row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableAlignment {
    None,
    Left,
    Center,
    Right,
}

/// Inline Markdown node. All text is stored unescaped and escaped only when rendered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Code(String),
    /// Newline inside a paragraph; rendered as a hard break (`<br>`).
    SoftBreak,
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strikethrough(Vec<Inline>),
    /// Link whose `href` passed the safe-link allowlist.
    Link {
        label: Vec<Inline>,
        href: String,
    },
}

impl MarkdownDocument {
    /// Parses Markdown source into structured blocks.
    ///
    /// Tolerates CRLF/LF input, unclosed fenced code blocks (extending to EOF), and
    /// unmatched inline delimiters (kept as literal text). No input is treated as HTML.
    pub fn parse(source: &str) -> Self {
        let lines: Vec<&str> = source.lines().collect();
        Self {
            blocks: parse_blocks(&lines),
        }
    }

    /// Renders this document to escaped HTML with the preview stylesheet's classes.
    pub fn render_html(&self) -> String {
        let mut out = String::new();
        render_blocks(&self.blocks, &mut out);
        out
    }

    /// Deterministic content hashes of all top-level blocks, in document order.
    pub fn block_hashes(&self) -> Vec<u64> {
        self.blocks.iter().map(Block::stable_hash).collect()
    }

    /// Computes a block-level delta from `self` to `next`.
    ///
    /// The delta keeps the common leading prefix and trailing suffix and replaces the
    /// middle range, so streaming chat updates typically touch only the trailing block.
    pub fn diff(&self, next: &Self) -> MarkdownDelta {
        diff_with_prefix(0, &self.blocks, &next.blocks)
    }

    /// Applies a block-level [`MarkdownDelta`] to this document.
    ///
    /// Returns `None` when the delta's unchanged ranges do not fit this document's block
    /// count (for example a stale delta from a different document).
    pub fn patch(&self, delta: &MarkdownDelta) -> Option<Self> {
        let end_of_replaced = delta.prefix.checked_add(delta.removed)?;
        let total = end_of_replaced.checked_add(delta.suffix)?;
        if total != self.blocks.len() {
            return None;
        }
        let mut blocks = Vec::with_capacity(delta.prefix + delta.inserted.len() + delta.suffix);
        blocks.extend_from_slice(&self.blocks[..delta.prefix]);
        blocks.extend(delta.inserted.iter().cloned());
        blocks.extend_from_slice(&self.blocks[end_of_replaced..]);
        Some(Self { blocks })
    }
}

/// A block-level document delta: unchanged prefix, replaced middle, unchanged suffix.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDelta {
    /// Number of leading blocks identical in the old and new document.
    pub prefix: usize,
    /// Number of old blocks replaced starting at `prefix`.
    pub removed: usize,
    /// Blocks inserted in place of the `removed` old blocks.
    pub inserted: Vec<Block>,
    /// Number of trailing blocks identical in the old and new document.
    pub suffix: usize,
}

impl MarkdownDelta {
    /// True when applying this delta cannot change the block list.
    pub fn is_empty(&self) -> bool {
        self.removed == 0 && self.inserted.is_empty()
    }
}

/// Return the common prefix/suffix delta between an unchanged prefix plus two tails.
fn diff_with_prefix(prefix_len: usize, old_tail: &[Block], new_tail: &[Block]) -> MarkdownDelta {
    let min_len = old_tail.len().min(new_tail.len());
    let mut prefix = 0usize;
    while prefix < min_len && old_tail[prefix] == new_tail[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < min_len - prefix
        && old_tail[old_tail.len() - 1 - suffix] == new_tail[new_tail.len() - 1 - suffix]
    {
        suffix += 1;
    }
    MarkdownDelta {
        prefix: prefix_len + prefix,
        removed: old_tail.len() - prefix - suffix,
        inserted: new_tail[prefix..new_tail.len() - suffix].to_vec(),
        suffix,
    }
}

/// Incremental streaming Markdown parser/cursor.
///
/// Feed chunks with [`MarkdownStream::feed`]. Finalized blocks are retained and only the
/// current tail block (which future text can still extend, such as an open paragraph, list,
/// table, or fenced block) is re-parsed, so hosts avoid re-parsing the whole message on
/// every token. `feed` returns the resulting block-level [`MarkdownDelta`]; call
/// [`MarkdownStream::document`] for the updated document.
///
/// The final document is always identical to [`MarkdownDocument::parse`] on the concatenated
/// source, including for partial inline markers and unclosed fences. Call [`clear`] or
/// [`reset`] to reuse the cursor for another message.
///
/// [`clear`]: MarkdownStream::clear
/// [`reset`]: MarkdownStream::reset
#[derive(Clone, Debug, Default)]
pub struct MarkdownStream {
    pending: String,
    document: MarkdownDocument,
    stable_blocks: usize,
}

impl MarkdownStream {
    /// Creates an empty stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a stream already fed with `source`.
    pub fn from_source(source: &str) -> Self {
        let mut stream = Self::new();
        if !source.is_empty() {
            let _ = stream.feed(source);
        }
        stream
    }

    /// Returns the document parsed from everything fed so far.
    pub fn document(&self) -> &MarkdownDocument {
        &self.document
    }

    /// Raw source of the still-mutable tail (diagnostics/benchmarking).
    pub fn pending_source(&self) -> &str {
        &self.pending
    }

    /// Consumes the stream and returns the current document.
    pub fn into_document(self) -> MarkdownDocument {
        self.document
    }

    /// Clears all state so the cursor can stream a new document.
    pub fn clear(&mut self) {
        self.pending.clear();
        self.document = MarkdownDocument::default();
        self.stable_blocks = 0;
    }

    /// Alias for [`MarkdownStream::clear`].
    pub fn reset(&mut self) {
        self.clear();
    }

    /// Appends a text delta and returns the block-level change relative to the previous
    /// document.
    ///
    /// Empty deltas are no-ops and return an empty delta whose `prefix` is the current
    /// block count.
    pub fn feed(&mut self, delta: &str) -> MarkdownDelta {
        if delta.is_empty() {
            return MarkdownDelta {
                prefix: self.document.blocks.len(),
                removed: 0,
                inserted: Vec::new(),
                suffix: 0,
            };
        }
        self.pending.push_str(delta);
        let entries = line_slices_with_offsets(&self.pending);
        let lines: Vec<&str> = entries.iter().map(|(line, _)| *line).collect();
        let (mut tail_blocks, starts) = parse_blocks_depth_tracked(&lines, 0, true);
        let change = diff_with_prefix(
            self.stable_blocks,
            &self.document.blocks[self.stable_blocks..],
            &tail_blocks,
        );
        let tail_count = tail_blocks.len();
        self.document.blocks.truncate(self.stable_blocks);
        self.document.blocks.append(&mut tail_blocks);
        if tail_count >= 2 {
            let last_start_line = starts[tail_count - 1];
            let cut_offset = entries[last_start_line].1;
            self.pending.drain(..cut_offset);
            self.stable_blocks = self.document.blocks.len() - 1;
        }
        change
    }
}

/// Convenience helper: parse Markdown source and render it to escaped HTML.
pub fn render_markdown_html(source: &str) -> String {
    MarkdownDocument::parse(source).render_html()
}

/// Renders inline nodes to escaped HTML. Link targets are re-validated against the
/// safe-link allowlist, so manually constructed models are safe as well.
pub fn render_inline_html(inlines: &[Inline]) -> String {
    let mut out = String::new();
    render_inlines(inlines, &mut out);
    out
}

pub(crate) fn render_markdown_block(node: &Node) -> String {
    let source = node.value.clone().unwrap_or_else(|| node.label.clone());
    render_markdown_html(&source)
}

// ---- Block parsing -------------------------------------------------------------------

const MAX_BLOCK_DEPTH: usize = 32;

fn parse_blocks(lines: &[&str]) -> Vec<Block> {
    parse_blocks_depth(lines, 0)
}

fn parse_blocks_depth(lines: &[&str], depth: usize) -> Vec<Block> {
    parse_blocks_depth_tracked(lines, depth, false).0
}

/// Line contents paired with their starting byte offset in the original buffer.
fn line_slices_with_offsets(text: &str) -> Vec<(&str, usize)> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for segment in text.split_inclusive('\n') {
        let (content, had_newline) = match segment.strip_suffix('\n') {
            Some(rest) => (rest, true),
            None => (segment, false),
        };
        let content = if had_newline {
            content.strip_suffix('\r').unwrap_or(content)
        } else {
            content
        };
        out.push((content, offset));
        offset += segment.len();
    }
    out
}

fn parse_blocks_depth_tracked(
    lines: &[&str],
    depth: usize,
    track_starts: bool,
) -> (Vec<Block>, Vec<usize>) {
    let mut blocks = Vec::new();
    let mut starts = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        let block_start = i;
        if let Some((fence_char, fence_len, info)) = parse_fence_open(line) {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                if is_fence_close(lines[i], fence_char, fence_len) {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            let code = code_lines.join("\n");
            if track_starts {
                starts.push(block_start);
            }
            if let Some(chat) = parse_chat_fence(info, &code) {
                blocks.push(Block::Chat(chat));
                continue;
            }
            let language = info
                .split_whitespace()
                .next()
                .map(|token| token.to_string())
                .filter(|token| !token.is_empty());
            blocks.push(Block::CodeBlock { language, code });
            continue;
        }
        if is_horizontal_rule(line) {
            if track_starts {
                starts.push(block_start);
            }
            blocks.push(Block::HorizontalRule);
            i += 1;
            continue;
        }
        if let Some((level, text)) = parse_heading(line) {
            if track_starts {
                starts.push(block_start);
            }
            blocks.push(Block::Heading {
                level,
                content: parse_inline(text),
            });
            i += 1;
            continue;
        }
        if is_blockquote_line(line) {
            let mut quote_lines = Vec::new();
            while i < lines.len() && is_blockquote_line(lines[i]) {
                quote_lines.push(strip_blockquote_prefix(lines[i]));
                i += 1;
            }
            let inner = if depth < MAX_BLOCK_DEPTH {
                parse_blocks_depth(&quote_lines, depth + 1)
            } else {
                vec![Block::Paragraph {
                    content: parse_inline(&quote_lines.join("\n")),
                }]
            };
            if track_starts {
                starts.push(block_start);
            }
            blocks.push(Block::BlockQuote { blocks: inner });
            continue;
        }
        if is_table_start(lines, i) {
            if let Some((table, next)) = parse_table(lines, i) {
                if track_starts {
                    starts.push(block_start);
                }
                blocks.push(Block::Table(table));
                i = next;
                continue;
            }
        }
        if let Some(marker) = parse_list_marker(line) {
            let (list, next) = parse_list(lines, i, &marker, depth);
            if track_starts {
                starts.push(block_start);
            }
            blocks.push(Block::List(list));
            i = next;
            continue;
        }
        let mut para_lines = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            if next.trim().is_empty()
                || parse_fence_open(next).is_some()
                || is_horizontal_rule(next)
                || parse_heading(next).is_some()
                || is_blockquote_line(next)
                || parse_list_marker(next).is_some()
                || is_table_start(lines, i)
            {
                break;
            }
            para_lines.push(next.trim());
            i += 1;
        }
        if track_starts {
            starts.push(block_start);
        }
        blocks.push(Block::Paragraph {
            content: parse_inline(&para_lines.join("\n")),
        });
    }
    (blocks, starts)
}

fn parse_fence_open(line: &str) -> Option<(char, usize, &str)> {
    let (columns, start) = leading_indent(line);
    if columns > 3 {
        return None;
    }
    let rest = &line[start..];
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = rest.chars().take_while(|ch| *ch == first).count();
    if len < 3 {
        return None;
    }
    let info = &rest[len..];
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, len, info.trim()))
}

fn is_fence_close(line: &str, fence_char: char, min_len: usize) -> bool {
    let (columns, start) = leading_indent(line);
    if columns > 3 {
        return false;
    }
    let rest = &line[start..];
    let run = rest.chars().take_while(|ch| *ch == fence_char).count();
    if run < min_len {
        return false;
    }
    rest[run..].trim().is_empty()
}

#[derive(Default)]
struct ChatAttrs {
    title: Option<String>,
    name: Option<String>,
    id: Option<String>,
    path: Option<String>,
    status: Option<ChatStatus>,
    open: bool,
}

fn parse_chat_attrs(raw: &str) -> ChatAttrs {
    let mut attrs = ChatAttrs::default();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let key_start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '=' {
            i += 1;
        }
        let key: String = chars[key_start..i].iter().collect();
        if key.is_empty() {
            i += 1;
            continue;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let mut value: Option<String> = None;
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i < chars.len() {
                let quote = chars[i];
                if quote == '"' || quote == '\'' {
                    i += 1;
                    let mut parsed = String::new();
                    while i < chars.len() {
                        let ch = chars[i];
                        i += 1;
                        if ch == quote {
                            break;
                        }
                        if ch == '\\' && i < chars.len() {
                            let next = chars[i];
                            i += 1;
                            if next == quote || next == '\\' {
                                parsed.push(next);
                            } else {
                                parsed.push('\\');
                                parsed.push(next);
                            }
                        } else {
                            parsed.push(ch);
                        }
                    }
                    value = Some(parsed);
                } else {
                    let value_start = i;
                    while i < chars.len() && !chars[i].is_whitespace() {
                        i += 1;
                    }
                    value = Some(chars[value_start..i].iter().collect());
                }
            } else {
                value = Some(String::new());
            }
        }
        let value = value.filter(|text| !text.is_empty());
        match key.to_ascii_lowercase().as_str() {
            "title" => attrs.title = value,
            "name" => attrs.name = value,
            "id" => attrs.id = value,
            "path" => attrs.path = value,
            "status" => attrs.status = value.as_deref().and_then(ChatStatus::parse),
            "open" | "expanded" => {
                attrs.open = match value.as_deref() {
                    None => true,
                    Some(flag) => matches!(
                        flag.to_ascii_lowercase().as_str(),
                        "true" | "1" | "yes" | "open"
                    ),
                };
            }
            _ => {}
        }
    }
    attrs
}

fn parse_chat_fence(info: &str, code: &str) -> Option<ChatBlock> {
    let kind_end = info.find(char::is_whitespace).unwrap_or(info.len());
    let kind = info[..kind_end].to_ascii_lowercase();
    let attrs = parse_chat_attrs(&info[kind_end..]);
    match kind.as_str() {
        "reasoning" | "thinking" | "think" => Some(ChatBlock::Reasoning(ReasoningBlock {
            title: attrs.title,
            status: attrs.status,
            open: attrs.open,
            content: code.to_string(),
        })),
        "tool" | "tool_call" | "tool-call" | "toolcall" => {
            Some(ChatBlock::ToolCall(ToolCallBlock {
                id: attrs.id,
                name: attrs.name,
                status: attrs.status,
                open: attrs.open,
                content: code.to_string(),
            }))
        }
        "patch" | "file_patch" | "file-patch" | "filepatch" => {
            Some(ChatBlock::FilePatch(FilePatchBlock {
                path: attrs.path,
                status: attrs.status,
                open: attrs.open,
                patch: code.to_string(),
            }))
        }
        _ => None,
    }
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let (columns, start) = leading_indent(line);
    if columns > 3 {
        return None;
    }
    let rest = &line[start..];
    let hashes = rest.bytes().take_while(|byte| *byte == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after = &rest[hashes..];
    if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    let content = after.trim();
    let without_closing = content.trim_end_matches('#');
    let content = if without_closing.len() != content.len()
        && (without_closing.is_empty() || without_closing.ends_with([' ', '\t']))
    {
        without_closing.trim_end()
    } else {
        content
    };
    Some((hashes as u8, content))
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch == ' ' || ch == '\t' {
            continue;
        }
        if !matches!(ch, '-' | '*' | '_') {
            return false;
        }
        match marker {
            None => {
                marker = Some(ch);
                count = 1;
            }
            Some(expected) if expected == ch => count += 1,
            Some(_) => return false,
        }
    }
    count >= 3
}

fn is_blockquote_line(line: &str) -> bool {
    let (columns, start) = leading_indent(line);
    columns <= 3 && line[start..].starts_with('>')
}

fn strip_blockquote_prefix(line: &str) -> &str {
    let (_, start) = leading_indent(line);
    let rest = line[start..].strip_prefix('>').unwrap_or("").trim_start();
    rest
}

/// Returns `(indent_columns, byte_offset)` for the leading whitespace of `line`.
fn leading_indent(line: &str) -> (usize, usize) {
    let mut columns = 0usize;
    let mut offset = 0usize;
    for (index, ch) in line.char_indices() {
        match ch {
            ' ' => {
                columns += 1;
                offset = index + 1;
            }
            '\t' => {
                columns += 4;
                offset = index + 1;
            }
            _ => break,
        }
    }
    if offset == 0 && !line.is_empty() {
        (0, 0)
    } else {
        (columns, offset)
    }
}

// ---- Tables --------------------------------------------------------------------------

fn is_table_start(lines: &[&str], index: usize) -> bool {
    if index + 1 >= lines.len() {
        return false;
    }
    let header = lines[index];
    let separator = lines[index + 1];
    if !header.contains('|') || !separator.contains('|') {
        return false;
    }
    let header_cells = split_table_row(header);
    if header_cells.is_empty() {
        return false;
    }
    let separator_cells = split_table_row(separator);
    if separator_cells.len() != header_cells.len() {
        return false;
    }
    separator_cells
        .iter()
        .all(|cell| parse_alignment(cell).is_some())
}

fn parse_table(lines: &[&str], start: usize) -> Option<(TableBlock, usize)> {
    let header_cells = split_table_row(lines[start]);
    let separator_cells = split_table_row(lines[start + 1]);
    if header_cells.is_empty() || header_cells.len() != separator_cells.len() {
        return None;
    }
    let alignments: Vec<TableAlignment> = separator_cells
        .iter()
        .map(|cell| parse_alignment(cell))
        .collect::<Option<Vec<_>>>()?;
    let header: Vec<Vec<Inline>> = header_cells.iter().map(|cell| parse_inline(cell)).collect();
    let width = header.len();
    let mut rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() || !line.contains('|') {
            break;
        }
        let cells = split_table_row(line);
        let mut row = Vec::with_capacity(width);
        for column in 0..width {
            let cell = cells.get(column).map(String::as_str).unwrap_or("");
            row.push(parse_inline(cell));
        }
        rows.push(row);
        i += 1;
    }
    Some((
        TableBlock {
            header,
            alignments,
            rows,
        },
        i,
    ))
}

fn parse_alignment(cell: &str) -> Option<TableAlignment> {
    let cell = cell.trim();
    if cell.is_empty() {
        return None;
    }
    let left = cell.starts_with(':');
    let right = cell.ends_with(':');
    let without_left = cell.strip_prefix(':').unwrap_or(cell);
    let core = without_left.strip_suffix(':').unwrap_or(without_left);
    if core.is_empty() || !core.chars().all(|ch| ch == '-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => TableAlignment::Center,
        (true, false) => TableAlignment::Left,
        (false, true) => TableAlignment::Right,
        (false, false) => TableAlignment::None,
    })
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut text = line.trim();
    if let Some(rest) = text.strip_prefix('|') {
        text = rest;
    }
    if text.ends_with('|') {
        let bytes = text.as_bytes();
        let mut backslashes = 0usize;
        let mut index = bytes.len() - 1;
        while index > 0 && bytes[index - 1] == b'\\' {
            backslashes += 1;
            index -= 1;
        }
        if backslashes % 2 == 0 {
            text = &text[..text.len() - 1];
        }
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    let mut in_code = false;
    let mut code_ticks = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if matches!(chars.peek(), Some('|')) && !in_code {
                current.push('|');
                chars.next();
                continue;
            }
            current.push(ch);
            continue;
        }
        if ch == '`' {
            let mut count = 1usize;
            while matches!(chars.peek(), Some('`')) {
                chars.next();
                count += 1;
            }
            for _ in 0..count {
                current.push('`');
            }
            if !in_code {
                in_code = true;
                code_ticks = count;
            } else if count == code_ticks {
                in_code = false;
                code_ticks = 0;
            }
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(current.trim().to_string());
            current.clear();
            continue;
        }
        current.push(ch);
    }
    cells.push(current.trim().to_string());
    cells
}

// ---- Lists ---------------------------------------------------------------------------

struct ListMarker {
    indent: usize,
    kind: ListKind,
    number: Option<u64>,
    content_start: usize,
}

fn parse_list_marker(line: &str) -> Option<ListMarker> {
    let (indent, start) = leading_indent(line);
    let rest = &line[start..];
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    match first {
        '-' | '*' | '+' => {
            let after = start + first.len_utf8();
            let remainder = &line[after..];
            if !remainder.is_empty() && !remainder.starts_with([' ', '\t']) {
                return None;
            }
            Some(ListMarker {
                indent,
                kind: ListKind::Unordered,
                number: None,
                content_start: after + (remainder.len() - remainder.trim_start().len()),
            })
        }
        '0'..='9' => {
            let mut digit_end = 0usize;
            for (index, ch) in rest.char_indices() {
                if ch.is_ascii_digit() {
                    digit_end = index + ch.len_utf8();
                } else {
                    break;
                }
            }
            if digit_end == 0 {
                return None;
            }
            let delimiter = rest[digit_end..].chars().next()?;
            if delimiter != '.' && delimiter != ')' {
                return None;
            }
            let after = start + digit_end + delimiter.len_utf8();
            let remainder = &line[after..];
            if !remainder.is_empty() && !remainder.starts_with([' ', '\t']) {
                return None;
            }
            let number = rest[..digit_end].parse::<u64>().unwrap_or(1);
            Some(ListMarker {
                indent,
                kind: ListKind::Ordered,
                number: Some(number),
                content_start: after + (remainder.len() - remainder.trim_start().len()),
            })
        }
        _ => None,
    }
}

fn parse_list(
    lines: &[&str],
    start: usize,
    first: &ListMarker,
    depth: usize,
) -> (ListBlock, usize) {
    let base_indent = first.indent;
    let kind = first.kind;
    let start_number = first.number;
    let mut items = Vec::new();
    let mut i = start;
    while i < lines.len() {
        // Allow blank lines between items of the same list.
        let mut probe = i;
        while probe < lines.len() && lines[probe].trim().is_empty() {
            probe += 1;
        }
        if probe != i {
            let continues = probe < lines.len()
                && parse_list_marker(lines[probe])
                    .is_some_and(|marker| marker.indent == base_indent && marker.kind == kind);
            if !continues {
                break;
            }
            i = probe;
        }
        let line = lines[i];
        let Some(marker) = parse_list_marker(line) else {
            break;
        };
        if marker.indent != base_indent || marker.kind != kind {
            break;
        }
        let mut content_parts: Vec<String> = Vec::new();
        let first_content = line[marker.content_start..].trim().to_string();
        if !first_content.is_empty() {
            content_parts.push(first_content);
        }
        i += 1;
        let mut item_blocks: Vec<Block> = Vec::new();
        while i < lines.len() {
            let next = lines[i];
            if next.trim().is_empty() {
                let mut look = i + 1;
                while look < lines.len() && lines[look].trim().is_empty() {
                    look += 1;
                }
                if look >= lines.len() {
                    break;
                }
                let (next_indent, _) = leading_indent(lines[look]);
                if next_indent > base_indent {
                    i += 1;
                    continue;
                }
                break;
            }
            let (next_indent, _) = leading_indent(next);
            if next_indent <= base_indent {
                break;
            }
            if depth < MAX_BLOCK_DEPTH {
                if let Some(nested_marker) = parse_list_marker(next) {
                    if nested_marker.indent > base_indent {
                        let (nested, next_i) = parse_list(lines, i, &nested_marker, depth + 1);
                        item_blocks.push(Block::List(nested));
                        i = next_i;
                        continue;
                    }
                }
            }
            content_parts.push(next.trim().to_string());
            i += 1;
        }
        let content = if content_parts.is_empty() {
            Vec::new()
        } else {
            parse_inline(&content_parts.join("\n"))
        };
        items.push(ListItem {
            content,
            blocks: item_blocks,
        });
    }
    (
        ListBlock {
            kind,
            start: start_number,
            items,
        },
        i,
    )
}

// ---- Inline parsing ------------------------------------------------------------------

const MAX_INLINE_DEPTH: usize = 16;

fn parse_inline(text: &str) -> Vec<Inline> {
    parse_inline_depth(text, 0)
}

fn parse_inline_depth(text: &str, depth: usize) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'\\' && i + 1 < bytes.len() {
            let Some(next) = text[i + 1..].chars().next() else {
                break;
            };
            if next.is_ascii_punctuation() {
                buf.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
        }
        if byte == b'\n' {
            flush_text(&mut out, &mut buf);
            out.push(Inline::SoftBreak);
            i += 1;
            continue;
        }
        if byte == b'`' {
            if let Some((code, next)) = parse_code_span(text, i) {
                flush_text(&mut out, &mut buf);
                out.push(Inline::Code(code));
                i = next;
            } else {
                let next = skip_code_span(text, i);
                buf.push_str(&text[i..next]);
                i = next;
            }
            continue;
        }
        if byte == b'[' && depth < MAX_INLINE_DEPTH {
            if let Some((inline, next)) = try_link(text, i, depth) {
                flush_text(&mut out, &mut buf);
                out.push(inline);
                i = next;
                continue;
            }
        }
        if matches!(byte, b'*' | b'_' | b'~') && depth < MAX_INLINE_DEPTH {
            if let Some((inline, next)) = try_emphasis(text, i, depth) {
                flush_text(&mut out, &mut buf);
                out.push(inline);
                i = next;
                continue;
            }
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        buf.push(ch);
        i += ch.len_utf8();
    }
    flush_text(&mut out, &mut buf);
    out
}

fn flush_text(out: &mut Vec<Inline>, buf: &mut String) {
    if buf.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Inline::Text(existing)) => existing.push_str(buf),
        _ => out.push(Inline::Text(std::mem::take(buf))),
    }
    buf.clear();
}

fn parse_code_span(text: &str, start: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] == b'`' {
        i += 1;
    }
    let run_len = i - start;
    let content_start = i;
    let mut search = i;
    while search < bytes.len() {
        if bytes[search] == b'`' {
            let closing_start = search;
            while search < bytes.len() && bytes[search] == b'`' {
                search += 1;
            }
            if search - closing_start == run_len {
                return Some((text[content_start..closing_start].to_string(), search));
            }
        } else {
            search += 1;
        }
    }
    None
}

fn skip_code_span(text: &str, start: usize) -> usize {
    if let Some((_, next)) = parse_code_span(text, start) {
        return next;
    }
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] == b'`' {
        i += 1;
    }
    i
}

fn try_link(text: &str, start: usize, depth: usize) -> Option<(Inline, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let mut bracket_depth = 1usize;
    let mut label_end = None;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'\\' && i + 1 < bytes.len() {
            let next = text[i + 1..].chars().next()?;
            i += 1 + next.len_utf8();
            continue;
        }
        if byte == b'`' {
            let next = skip_code_span(text, i);
            i = if next > i { next } else { i + 1 };
            continue;
        }
        if byte == b'[' {
            bracket_depth += 1;
            i += 1;
            continue;
        }
        if byte == b']' {
            bracket_depth -= 1;
            if bracket_depth == 0 {
                label_end = Some(i);
                break;
            }
            i += 1;
            continue;
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();
    }
    let label_end = label_end?;
    if bytes.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let url_start = label_end + 2;
    let mut j = url_start;
    let mut paren_depth = 1usize;
    let mut url_end = None;
    while j < bytes.len() {
        let byte = bytes[j];
        if byte == b'\\' && j + 1 < bytes.len() {
            let next = text[j + 1..].chars().next()?;
            j += 1 + next.len_utf8();
            continue;
        }
        if byte == b'(' {
            paren_depth += 1;
            j += 1;
            continue;
        }
        if byte == b')' {
            paren_depth -= 1;
            if paren_depth == 0 {
                url_end = Some(j);
                j += 1;
                break;
            }
            j += 1;
            continue;
        }
        if byte == b'\n' || byte == b'\r' || byte == 0 {
            return None;
        }
        if byte == b'`' {
            let next = skip_code_span(text, j);
            j = if next > j { next } else { j + 1 };
            continue;
        }
        let Some(ch) = text[j..].chars().next() else {
            break;
        };
        j += ch.len_utf8();
    }
    let url_end = url_end?;
    let href_raw = text[url_start..url_end].trim();
    if href_raw.chars().any(char::is_control) {
        return None;
    }
    let href = safe_link_href(href_raw)?;
    let label = parse_inline_depth(&text[start + 1..label_end], depth + 1);
    Some((
        Inline::Link {
            label,
            href: href.to_string(),
        },
        j,
    ))
}

fn try_emphasis(text: &str, start: usize, depth: usize) -> Option<(Inline, usize)> {
    let bytes = text.as_bytes();
    let marker_char = bytes[start];
    if marker_char == b'~' {
        if bytes.get(start + 1) != Some(&b'~') {
            return None;
        }
        let inner_start = start + 2;
        let first = text[inner_start..].chars().next()?;
        if first.is_whitespace() {
            return None;
        }
        let end = find_closing(text, inner_start, 2, marker_char)?;
        let inner = parse_inline_depth(&text[inner_start..end], depth + 1);
        if inner.is_empty() {
            return None;
        }
        return Some((Inline::Strikethrough(inner), end + 2));
    }
    if marker_char != b'*' && marker_char != b'_' {
        return None;
    }
    if marker_char == b'_' {
        if let Some(previous) = text[..start].chars().next_back() {
            if previous.is_alphanumeric() {
                return None;
            }
        }
    }
    let mut run = 0usize;
    while start + run < bytes.len() && bytes[start + run] == marker_char {
        run += 1;
    }
    if run == 0 {
        return None;
    }
    let attempts: &[usize] = if run >= 3 { &[3, 2, 1] } else { &[] };
    let single_attempt = [run];
    let candidates = if run <= 3 {
        &single_attempt[..]
    } else {
        attempts
    };
    for &marker_len in candidates {
        if marker_len == 0 || marker_len > run {
            continue;
        }
        let inner_start = start + marker_len;
        if inner_start >= bytes.len() {
            continue;
        }
        let Some(first) = text[inner_start..].chars().next() else {
            continue;
        };
        if first.is_whitespace() {
            continue;
        }
        let Some(end) = find_closing(text, inner_start, marker_len, marker_char) else {
            continue;
        };
        let Some(previous) = text[..end].chars().next_back() else {
            continue;
        };
        if previous.is_whitespace() {
            continue;
        }
        if marker_char == b'_' {
            if let Some(next) = text[end + marker_len..].chars().next() {
                if next.is_alphanumeric() {
                    continue;
                }
            }
        }
        if end <= inner_start {
            continue;
        }
        let inner = parse_inline_depth(&text[inner_start..end], depth + 1);
        if inner.is_empty() {
            continue;
        }
        let inline = match marker_len {
            1 => Inline::Emphasis(inner),
            2 => Inline::Strong(inner),
            _ => Inline::Strong(vec![Inline::Emphasis(inner)]),
        };
        return Some((inline, end + marker_len));
    }
    None
}

fn find_closing(text: &str, from: usize, marker_len: usize, marker_char: u8) -> Option<usize> {
    // Prefer an exact-length run first (so inner `**` does not close a single `*` early);
    // when none exists, allow consuming a suffix of a longer run (e.g. `**bold *nested***`).
    for allow_longer in [false, true] {
        let bytes = text.as_bytes();
        let mut i = from;
        while i < bytes.len() {
            let byte = bytes[i];
            if byte == b'\\' && i + 1 < bytes.len() {
                let next = text[i + 1..].chars().next()?;
                i += 1 + next.len_utf8();
                continue;
            }
            if byte == b'`' {
                let next = skip_code_span(text, i);
                i = if next > i { next } else { i + 1 };
                continue;
            }
            if byte == marker_char {
                let run_start = i;
                while i < bytes.len() && bytes[i] == marker_char {
                    i += 1;
                }
                let run_len = i - run_start;
                let usable = run_len == marker_len || (allow_longer && run_len > marker_len);
                if usable && run_start >= from {
                    let Some(previous) = text[..run_start].chars().next_back() else {
                        continue;
                    };
                    if !previous.is_whitespace() {
                        let closing_start = run_start + (run_len - marker_len);
                        if closing_start > from {
                            return Some(closing_start);
                        }
                    }
                }
                continue;
            }
            let Some(ch) = text[i..].chars().next() else {
                break;
            };
            i += ch.len_utf8();
        }
    }
    None
}

// ---- Stable block hashes --------------------------------------------------------------

struct StableHasher {
    state: u64,
}

impl StableHasher {
    fn new() -> Self {
        Self {
            state: 0xcbf29ce484222325,
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.state ^= u64::from(*byte);
            self.state = self.state.wrapping_mul(0x100000001b3);
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write_bytes(&[value]);
    }

    fn write_bool(&mut self, value: bool) {
        self.write_u8(u8::from(value));
    }

    fn write_usize(&mut self, value: usize) {
        self.write_bytes(&(value as u64).to_le_bytes());
    }

    fn write_str(&mut self, value: &str) {
        self.write_usize(value.len());
        self.write_bytes(value.as_bytes());
    }

    fn write_option_str(&mut self, value: Option<&str>) {
        match value {
            Some(value) => {
                self.write_u8(1);
                self.write_str(value);
            }
            None => self.write_u8(0),
        }
    }

    fn write_option_status(&mut self, value: Option<ChatStatus>) {
        match value {
            Some(ChatStatus::Running) => self.write_u8(1),
            Some(ChatStatus::Done) => self.write_u8(2),
            Some(ChatStatus::Error) => self.write_u8(3),
            None => self.write_u8(0),
        }
    }

    fn finish(&self) -> u64 {
        self.state
    }
}

fn hash_inline(inline: &Inline, hasher: &mut StableHasher) {
    match inline {
        Inline::Text(text) => {
            hasher.write_u8(1);
            hasher.write_str(text);
        }
        Inline::Code(code) => {
            hasher.write_u8(2);
            hasher.write_str(code);
        }
        Inline::SoftBreak => hasher.write_u8(3),
        Inline::Emphasis(children) => {
            hasher.write_u8(4);
            hash_inlines(children, hasher);
        }
        Inline::Strong(children) => {
            hasher.write_u8(5);
            hash_inlines(children, hasher);
        }
        Inline::Strikethrough(children) => {
            hasher.write_u8(6);
            hash_inlines(children, hasher);
        }
        Inline::Link { label, href } => {
            hasher.write_u8(7);
            hash_inlines(label, hasher);
            hasher.write_str(href);
        }
    }
}

fn hash_inlines(inlines: &[Inline], hasher: &mut StableHasher) {
    hasher.write_usize(inlines.len());
    for inline in inlines {
        hash_inline(inline, hasher);
    }
}

fn hash_blocks(blocks: &[Block], hasher: &mut StableHasher) {
    hasher.write_usize(blocks.len());
    for block in blocks {
        hash_block(block, hasher);
    }
}

fn hash_list(list: &ListBlock, hasher: &mut StableHasher) {
    match list.kind {
        ListKind::Unordered => hasher.write_u8(1),
        ListKind::Ordered => hasher.write_u8(2),
    }
    match list.start {
        Some(start) => {
            hasher.write_u8(1);
            hasher.write_usize(start as usize);
        }
        None => hasher.write_u8(0),
    }
    hasher.write_usize(list.items.len());
    for item in &list.items {
        hash_inlines(&item.content, hasher);
        hash_blocks(&item.blocks, hasher);
    }
}

fn hash_table(table: &TableBlock, hasher: &mut StableHasher) {
    hasher.write_usize(table.header.len());
    for cell in &table.header {
        hash_inlines(cell, hasher);
    }
    hasher.write_usize(table.alignments.len());
    for alignment in &table.alignments {
        hasher.write_u8(match alignment {
            TableAlignment::None => 0,
            TableAlignment::Left => 1,
            TableAlignment::Center => 2,
            TableAlignment::Right => 3,
        });
    }
    hasher.write_usize(table.rows.len());
    for row in &table.rows {
        hasher.write_usize(row.len());
        for cell in row {
            hash_inlines(cell, hasher);
        }
    }
}

fn hash_chat(chat: &ChatBlock, hasher: &mut StableHasher) {
    match chat {
        ChatBlock::Reasoning(block) => {
            hasher.write_u8(1);
            hasher.write_option_str(block.title.as_deref());
            hasher.write_option_status(block.status);
            hasher.write_bool(block.open);
            hasher.write_str(&block.content);
        }
        ChatBlock::ToolCall(block) => {
            hasher.write_u8(2);
            hasher.write_option_str(block.id.as_deref());
            hasher.write_option_str(block.name.as_deref());
            hasher.write_option_status(block.status);
            hasher.write_bool(block.open);
            hasher.write_str(&block.content);
        }
        ChatBlock::FilePatch(block) => {
            hasher.write_u8(3);
            hasher.write_option_str(block.path.as_deref());
            hasher.write_option_status(block.status);
            hasher.write_bool(block.open);
            hasher.write_str(&block.patch);
        }
    }
}

fn hash_block(block: &Block, hasher: &mut StableHasher) {
    match block {
        Block::Heading { level, content } => {
            hasher.write_u8(1);
            hasher.write_u8(*level);
            hash_inlines(content, hasher);
        }
        Block::Paragraph { content } => {
            hasher.write_u8(2);
            hash_inlines(content, hasher);
        }
        Block::List(list) => {
            hasher.write_u8(3);
            hash_list(list, hasher);
        }
        Block::BlockQuote { blocks } => {
            hasher.write_u8(4);
            hash_blocks(blocks, hasher);
        }
        Block::CodeBlock { language, code } => {
            hasher.write_u8(5);
            hasher.write_option_str(language.as_deref());
            hasher.write_str(code);
        }
        Block::Table(table) => {
            hasher.write_u8(6);
            hash_table(table, hasher);
        }
        Block::HorizontalRule => hasher.write_u8(7),
        Block::Chat(chat) => {
            hasher.write_u8(8);
            hash_chat(chat, hasher);
        }
    }
}

impl Block {
    /// Deterministic FNV-1a content hash suitable for block identity/diff bookkeeping.
    ///
    /// The hash is computed from model fields only (not rendered HTML), so it stays stable
    /// across renderer/CSS changes and process restarts.
    pub fn stable_hash(&self) -> u64 {
        let mut hasher = StableHasher::new();
        hash_block(self, &mut hasher);
        hasher.finish()
    }
}

// ---- HTML rendering ------------------------------------------------------------------

fn render_blocks(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Heading { level, content } => {
                let level = (*level).clamp(1, 6);
                let _ = write!(out, "<h{level}>{}</h{level}>", render_inline_html(content));
            }
            Block::Paragraph { content } => {
                let _ = write!(out, "<p>{}</p>", render_inline_html(content));
            }
            Block::List(list) => render_list(list, out),
            Block::BlockQuote { blocks } => {
                out.push_str("<blockquote>");
                render_blocks(blocks, out);
                out.push_str("</blockquote>");
            }
            Block::CodeBlock { language, code } => {
                render_code_block(language.as_deref(), code, out)
            }
            Block::Table(table) => render_table(table, out),
            Block::HorizontalRule => out.push_str("<hr>"),
            Block::Chat(chat) => render_chat_block(chat, out),
        }
    }
}

fn render_list(list: &ListBlock, out: &mut String) {
    match list.kind {
        ListKind::Unordered => out.push_str("<ul>"),
        ListKind::Ordered => {
            if let Some(start) = list.start.filter(|start| *start != 1) {
                let _ = write!(out, "<ol start=\"{start}\">");
            } else {
                out.push_str("<ol>");
            }
        }
    }
    for item in &list.items {
        out.push_str("<li>");
        out.push_str(&render_inline_html(&item.content));
        render_blocks(&item.blocks, out);
        out.push_str("</li>");
    }
    out.push_str(match list.kind {
        ListKind::Unordered => "</ul>",
        ListKind::Ordered => "</ol>",
    });
}

fn render_code_block(language: Option<&str>, code: &str, out: &mut String) {
    let language = language.and_then(safe_language_token);
    out.push_str(r#"<div class="trel-codeblock" data-trel-codeblock>"#);
    out.push_str(r#"<div class="trel-codeblock-head">"#);
    if let Some(language) = &language {
        let _ = write!(
            out,
            r#"<span class="trel-codeblock-lang">{}</span>"#,
            escape_html(language)
        );
    }
    out.push_str(
        r#"<button class="trel-codeblock-copy" type="button" data-trel-copy-code aria-label="Copy code">Copy</button>"#,
    );
    out.push_str("</div>");
    out.push_str(r#"<pre class="trel-codeblock-pre"><code"#);
    if let Some(language) = &language {
        let _ = write!(out, r#" class="language-{}""#, escape_html(language));
    }
    out.push('>');
    out.push_str(&render_highlighted_html(language.as_deref(), code));
    out.push_str("</code></pre></div>");
}

fn safe_language_token(raw: &str) -> Option<String> {
    let token: String = raw
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '.' | '#'))
        .take(32)
        .collect();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.trim().is_empty())
}

fn patch_display_path(patch: &str) -> Option<String> {
    for line in patch.lines() {
        let Some(rest) = line.strip_prefix("+++ ") else {
            continue;
        };
        let trimmed = rest.split('\t').next().unwrap_or(rest).trim();
        if trimmed.is_empty() || trimmed == "/dev/null" {
            continue;
        }
        return Some(trimmed.strip_prefix("b/").unwrap_or(trimmed).to_string());
    }
    None
}

fn patch_line_class(line: &str) -> &'static str {
    if line.starts_with("+++")
        || line.starts_with("---")
        || line.starts_with("diff ")
        || line.starts_with("index ")
        || line.starts_with("new file")
        || line.starts_with("deleted file")
        || line.starts_with("rename ")
        || line.starts_with("similarity index")
        || line.starts_with("\\ No newline")
    {
        "trel-code-line is-meta"
    } else if line.starts_with("@@") {
        "trel-code-line is-hunk"
    } else if line.starts_with('+') {
        "trel-code-line is-add"
    } else if line.starts_with('-') {
        "trel-code-line is-del"
    } else {
        "trel-code-line"
    }
}

fn render_chat_details(
    kind: &str,
    title: Option<&str>,
    id: Option<&str>,
    status: Option<ChatStatus>,
    open: bool,
    out: &mut String,
    body: impl FnOnce(&mut String),
) {
    let (css_kind, kind_label) = match kind {
        "reasoning" => ("reasoning", "Reasoning"),
        "tool_call" => ("tool-call", "Tool call"),
        "file_patch" => ("file-patch", "File patch"),
        _ => ("chat", "Chat"),
    };
    let _ = write!(
        out,
        r#"<details class="trel-chat-block trel-chat--{css_kind}" data-trel-chat="{kind}""#
    );
    if let Some(status) = status {
        let _ = write!(out, r#" data-status="{}""#, status.as_str());
    }
    if open {
        out.push_str(" open");
    }
    out.push('>');
    out.push_str(r#"<summary class="trel-chat-summary">"#);
    let _ = write!(out, r#"<span class="trel-chat-kind">{kind_label}</span>"#);
    if let Some(title) = title {
        let _ = write!(
            out,
            r#"<span class="trel-chat-title">{}</span>"#,
            escape_html(title)
        );
    }
    if let Some(id) = id {
        let _ = write!(
            out,
            r#"<span class="trel-chat-id">{}</span>"#,
            escape_html(id)
        );
    }
    if let Some(status) = status {
        let _ = write!(
            out,
            r#"<span class="trel-chat-status" data-status="{}">{}</span>"#,
            status.as_str(),
            status.label()
        );
    }
    out.push_str("</summary>");
    out.push_str(r#"<div class="trel-chat-body">"#);
    body(out);
    out.push_str("</div></details>");
}

fn render_chat_block(chat: &ChatBlock, out: &mut String) {
    match chat {
        ChatBlock::Reasoning(block) => {
            render_chat_details(
                "reasoning",
                non_empty(&block.title),
                None,
                block.status,
                block.open,
                out,
                |out| {
                    out.push_str(r#"<div class="trel-chat-text">"#);
                    out.push_str(&escape_html(&block.content));
                    out.push_str("</div>");
                },
            );
        }
        ChatBlock::ToolCall(block) => {
            render_chat_details(
                "tool_call",
                non_empty(&block.name),
                non_empty(&block.id),
                block.status,
                block.open,
                out,
                |out| {
                    out.push_str(r#"<pre class="trel-chat-pre"><code>"#);
                    out.push_str(&escape_html(&block.content));
                    out.push_str("</code></pre>");
                },
            );
        }
        ChatBlock::FilePatch(block) => {
            let derived_path = if non_empty(&block.path).is_none() {
                patch_display_path(&block.patch)
            } else {
                None
            };
            let title = non_empty(&block.path).or(derived_path.as_deref());
            render_chat_details(
                "file_patch",
                title,
                None,
                block.status,
                block.open,
                out,
                |out| {
                    out.push_str(r#"<pre class="trel-chat-patch"><code>"#);
                    for (index, line) in block.patch.split('\n').enumerate() {
                        if index > 0 {
                            out.push('\n');
                        }
                        let _ = write!(
                            out,
                            r#"<span class="{}">{}</span>"#,
                            patch_line_class(line),
                            escape_html(line)
                        );
                    }
                    out.push_str("</code></pre>");
                },
            );
        }
    }
}

fn render_table(table: &TableBlock, out: &mut String) {
    out.push_str(r#"<div class="trel-md-tablewrap"><table class="trel-md-table"><thead><tr>"#);
    for (index, cell) in table.header.iter().enumerate() {
        let alignment = table
            .alignments
            .get(index)
            .copied()
            .unwrap_or(TableAlignment::None);
        let _ = write!(
            out,
            "<th{}>{}</th>",
            alignment_attr(alignment),
            render_inline_html(cell)
        );
    }
    out.push_str("</tr></thead><tbody>");
    for row in &table.rows {
        out.push_str("<tr>");
        for index in 0..table.header.len() {
            let content = row
                .get(index)
                .map(|cell| render_inline_html(cell))
                .unwrap_or_default();
            let alignment = table
                .alignments
                .get(index)
                .copied()
                .unwrap_or(TableAlignment::None);
            let _ = write!(out, "<td{}>{}</td>", alignment_attr(alignment), content);
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
}

fn alignment_attr(alignment: TableAlignment) -> &'static str {
    match alignment {
        TableAlignment::None => "",
        TableAlignment::Left => r#" data-align="left""#,
        TableAlignment::Center => r#" data-align="center""#,
        TableAlignment::Right => r#" data-align="right""#,
    }
}

fn render_inlines(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text(text) => out.push_str(&escape_html(text)),
            Inline::Code(code) => {
                out.push_str("<code>");
                out.push_str(&escape_html(code));
                out.push_str("</code>");
            }
            Inline::SoftBreak => out.push_str("<br>"),
            Inline::Emphasis(children) => {
                out.push_str("<em>");
                render_inlines(children, out);
                out.push_str("</em>");
            }
            Inline::Strong(children) => {
                out.push_str("<strong>");
                render_inlines(children, out);
                out.push_str("</strong>");
            }
            Inline::Strikethrough(children) => {
                out.push_str("<del>");
                render_inlines(children, out);
                out.push_str("</del>");
            }
            Inline::Link { label, href } => {
                if let Some(safe) = safe_link_href(href) {
                    let _ = write!(
                        out,
                        r#"<a href="{}" rel="noopener noreferrer">"#,
                        escape_html(safe)
                    );
                    render_inlines(label, out);
                    out.push_str("</a>");
                } else {
                    render_inlines(label, out);
                }
            }
        }
    }
}
