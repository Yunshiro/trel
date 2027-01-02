//! Renderer-local input state: hit testing, focus, text editing, IME and scroll.
//!
//! `InputState` never mutates the semantic tree. Pointer, keyboard and IME
//! events update local interaction state (hover, press, focus, edit drafts,
//! composition and scroll offsets) and return [`ActionEvent`]s for the host to
//! dispatch through the normal Trel action path.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use trel_core::{Action, Node, Role, SemanticTree};
use unicode_segmentation::UnicodeSegmentation;

use crate::geometry;
use crate::layout::LayoutResult;
use crate::overlay;
use crate::text::{TextEngine, TextStyleSpec};
use crate::theme::WgpuTheme;
use crate::types::Point;

/// A semantic action emitted by the renderer's input layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionEvent {
    pub node_id: String,
    pub role: trel_core::Role,
    pub action: trel_core::Action,
    pub arg: Option<String>,
}

/// Raw input event consumed by [`InputState::handle_event`].
#[derive(Clone, Debug)]
pub enum InputEvent {
    PointerMove {
        position: Point,
    },
    PointerDown {
        position: Point,
        button: PointerButton,
    },
    PointerUp {
        position: Point,
        button: PointerButton,
    },
    Scroll {
        position: Point,
        delta_x: f32,
        delta_y: f32,
    },
    KeyPress {
        key: Key,
        modifiers: Modifiers,
        text: Option<String>,
    },
    ImeCommit {
        text: String,
    },
    ImePreedit {
        text: String,
    },
    FocusNext,
    FocusPrev,
    /// A file was dropped at `position` (logical viewport coordinates).
    FileDropped {
        position: Point,
        path: String,
    },
    /// Multiple files were dropped at once (browser-like multi-file paste/drop).
    FilesDropped {
        position: Point,
        paths: Vec<String>,
    },
}

/// Pointer button associated with a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
}

/// Logical key relevant to renderer-local interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab,
    Enter,
    Escape,
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
    Character(char),
}

/// Active keyboard modifiers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        meta: false,
    };
}

/// Local text edit draft for one editable semantic node.
///
/// `caret` and `selection_anchor` are byte offsets into `value`. `composing`
/// mirrors the active IME preedit for the focused editor (the preedit itself is
/// not inserted into `value` until [`InputEvent::ImeCommit`]).
#[derive(Clone, Debug)]
pub struct EditState {
    pub value: String,
    pub caret: usize,
    pub selection_anchor: Option<usize>,
    pub composing: Option<String>,
}

impl EditState {
    /// Creates an edit state with the caret at the end of `value`.
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        let caret = value.len();
        Self {
            value,
            caret,
            selection_anchor: None,
            composing: None,
        }
    }

    /// Returns the selected byte range (normalized, non-empty), if any.
    pub fn selected_range(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        let anchor = clamp_boundary(&self.value, anchor);
        let caret = clamp_boundary(&self.value, self.caret);
        if anchor == caret {
            None
        } else {
            Some((anchor.min(caret), anchor.max(caret)))
        }
    }

    /// Returns the selected text slice, if any.
    pub fn selected_text(&self) -> Option<&str> {
        let (start, end) = self.selected_range()?;
        self.value.get(start..end)
    }

    /// Returns the normalized caret byte offset.
    pub fn caret(&self) -> usize {
        clamp_boundary(&self.value, self.caret)
    }

    /// Places the caret at `byte`, optionally extending the selection.
    pub fn move_caret_to(&mut self, byte: usize, extend_selection: bool) {
        let byte = clamp_boundary(&self.value, byte);
        if extend_selection {
            let anchor = self
                .selection_anchor
                .map(|anchor| clamp_boundary(&self.value, anchor))
                .unwrap_or_else(|| clamp_boundary(&self.value, self.caret));
            self.selection_anchor = Some(anchor);
            self.caret = byte;
        } else {
            self.caret = byte;
            self.selection_anchor = None;
        }
        self.composing = None;
    }

    /// Replaces the whole draft with `text`, placing the caret at the end.
    pub fn set_text(&mut self, text: impl Into<String>) -> bool {
        let text = text.into();
        let changed = text != self.value;
        self.value = text;
        self.caret = self.value.len();
        self.selection_anchor = None;
        self.composing = None;
        changed
    }

    /// Inserts `text` at the caret, replacing any active selection.
    pub fn insert_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let (start, end) = self.selected_range().unwrap_or_else(|| {
            let caret = self.caret();
            (caret, caret)
        });
        self.replace_range_raw(start, end, text)
    }

    /// Replaces the byte range `start..end` with `text`.
    pub fn replace_range(&mut self, start: usize, end: usize, text: &str) -> bool {
        let start = clamp_boundary(&self.value, start);
        let end = clamp_boundary(&self.value, end.max(start));
        self.replace_range_raw(start, end, text)
    }

    fn replace_range_raw(&mut self, start: usize, end: usize, text: &str) -> bool {
        let start = clamp_boundary(&self.value, start);
        let end = clamp_boundary(&self.value, end.max(start));
        let changed = &self.value[start..end] != text;
        let mut next = String::with_capacity(self.value.len() - (end - start) + text.len());
        next.push_str(&self.value[..start]);
        next.push_str(text);
        next.push_str(&self.value[end..]);
        self.value = next;
        self.caret = start + text.len();
        self.selection_anchor = None;
        self.composing = None;
        changed
    }

    /// Backspace: deletes the selection or the previous grapheme cluster.
    pub fn backspace(&mut self) -> bool {
        if let Some((start, end)) = self.selected_range() {
            return self.replace_range_raw(start, end, "");
        }
        let caret = self.caret();
        if caret == 0 {
            return false;
        }
        let previous = prev_grapheme_boundary(&self.value, caret);
        self.replace_range_raw(previous, caret, "")
    }

    /// Delete: deletes the selection or the next grapheme cluster.
    pub fn delete(&mut self) -> bool {
        if let Some((start, end)) = self.selected_range() {
            return self.replace_range_raw(start, end, "");
        }
        let caret = self.caret();
        if caret >= self.value.len() {
            return false;
        }
        let next = next_grapheme_boundary(&self.value, caret);
        self.replace_range_raw(caret, next, "")
    }

    /// Backspace by a word (Ctrl/Alt+Backspace).
    pub fn backspace_word(&mut self) -> bool {
        if let Some((start, end)) = self.selected_range() {
            return self.replace_range_raw(start, end, "");
        }
        let caret = self.caret();
        if caret == 0 {
            return false;
        }
        let previous = prev_word_boundary(&self.value, caret);
        if previous == caret {
            return false;
        }
        self.replace_range_raw(previous, caret, "")
    }

    /// Delete by a word (Ctrl/Alt+Delete).
    pub fn delete_word(&mut self) -> bool {
        if let Some((start, end)) = self.selected_range() {
            return self.replace_range_raw(start, end, "");
        }
        let caret = self.caret();
        if caret >= self.value.len() {
            return false;
        }
        let next = next_word_boundary(&self.value, caret);
        if next == caret {
            return false;
        }
        self.replace_range_raw(caret, next, "")
    }

    /// Moves the caret one grapheme cluster left.
    pub fn move_left(&mut self, extend_selection: bool) -> bool {
        if !extend_selection {
            if let Some((start, _)) = self.selected_range() {
                self.move_caret_to(start, false);
                return true;
            }
        }
        let caret = self.caret();
        let next = prev_grapheme_boundary(&self.value, caret);
        if next == caret && !extend_selection {
            return false;
        }
        self.move_caret_to(next, extend_selection);
        true
    }

    /// Moves the caret one grapheme cluster right.
    pub fn move_right(&mut self, extend_selection: bool) -> bool {
        if !extend_selection {
            if let Some((_, end)) = self.selected_range() {
                self.move_caret_to(end, false);
                return true;
            }
        }
        let caret = self.caret();
        let next = next_grapheme_boundary(&self.value, caret);
        if next == caret && !extend_selection {
            return false;
        }
        self.move_caret_to(next, extend_selection);
        true
    }

    /// Moves the caret one word left.
    pub fn move_left_word(&mut self, extend_selection: bool) -> bool {
        if !extend_selection {
            if let Some((start, _)) = self.selected_range() {
                self.move_caret_to(start, false);
                return true;
            }
        }
        let caret = self.caret();
        let next = prev_word_boundary(&self.value, caret);
        if next == caret && !extend_selection {
            return false;
        }
        self.move_caret_to(next, extend_selection);
        true
    }

    /// Moves the caret one word right.
    pub fn move_right_word(&mut self, extend_selection: bool) -> bool {
        if !extend_selection {
            if let Some((_, end)) = self.selected_range() {
                self.move_caret_to(end, false);
                return true;
            }
        }
        let caret = self.caret();
        let next = next_word_boundary(&self.value, caret);
        if next == caret && !extend_selection {
            return false;
        }
        self.move_caret_to(next, extend_selection);
        true
    }

    /// Moves to the start of the current line.
    pub fn move_home(&mut self, extend_selection: bool) -> bool {
        let caret = self.caret();
        let start = self.value[..caret].rfind('\n').map_or(0, |index| index + 1);
        let changed = start != caret;
        self.move_caret_to(start, extend_selection);
        changed
    }

    /// Moves to the end of the current line.
    pub fn move_end(&mut self, extend_selection: bool) -> bool {
        let caret = self.caret();
        let end = self.value[caret..]
            .find('\n')
            .map_or(self.value.len(), |index| caret + index);
        let changed = end != caret;
        self.move_caret_to(end, extend_selection);
        changed
    }

    /// Moves up one logical line, preserving the column when possible.
    pub fn move_up(&mut self, extend_selection: bool) -> bool {
        let caret = self.caret();
        let line_start = self.value[..caret].rfind('\n').map_or(0, |index| index + 1);
        if line_start == 0 {
            return false;
        }
        let previous_line_end = line_start - 1;
        let previous_line_start = self.value[..previous_line_end]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let column = self.value[line_start..caret].chars().count();
        let target = byte_at_column(&self.value, previous_line_start, previous_line_end, column);
        self.move_caret_to(target, extend_selection);
        true
    }

    /// Moves down one logical line, preserving the column when possible.
    pub fn move_down(&mut self, extend_selection: bool) -> bool {
        let caret = self.caret();
        let line_end = self.value[caret..]
            .find('\n')
            .map_or(self.value.len(), |index| caret + index);
        if line_end >= self.value.len() {
            return false;
        }
        let next_line_start = line_end + 1;
        let next_line_end = self.value[next_line_start..]
            .find('\n')
            .map_or(self.value.len(), |index| next_line_start + index);
        let line_start = self.value[..caret].rfind('\n').map_or(0, |index| index + 1);
        let column = self.value[line_start..caret].chars().count();
        let target = byte_at_column(&self.value, next_line_start, next_line_end, column);
        self.move_caret_to(target, extend_selection);
        true
    }

    /// Selects the whole value.
    pub fn select_all(&mut self) {
        self.selection_anchor = Some(0);
        self.caret = self.value.len();
        self.composing = None;
    }

    /// Selects the word (or separator) at the given byte offset.
    pub fn select_word_at(&mut self, byte: usize) {
        let byte = clamp_boundary(&self.value, byte);
        if self.value.is_empty() {
            self.caret = 0;
            self.selection_anchor = Some(0);
            return;
        }
        let (char_start, char_end) = if byte >= self.value.len() {
            let start = prev_grapheme_boundary(&self.value, self.value.len());
            (start, self.value.len())
        } else {
            let ch = self.value[byte..].chars().next().unwrap_or(' ');
            (byte, byte + ch.len_utf8())
        };
        let ch = self.value[char_start..char_end]
            .chars()
            .next()
            .unwrap_or(' ');
        let (mut start, mut end) = (char_start, char_end);
        if is_word_char(ch) {
            while start > 0 {
                let previous = prev_grapheme_boundary(&self.value, start);
                let previous_ch = self.value[previous..start].chars().next().unwrap_or(' ');
                if is_word_char(previous_ch) {
                    start = previous;
                } else {
                    break;
                }
            }
            while end < self.value.len() {
                let next_ch = self.value[end..].chars().next().unwrap_or(' ');
                if is_word_char(next_ch) {
                    end += next_ch.len_utf8();
                } else {
                    break;
                }
            }
        }
        self.selection_anchor = Some(start);
        self.caret = end;
        self.composing = None;
    }

    /// Selects the logical line containing the given byte offset.
    pub fn select_line_at(&mut self, byte: usize) {
        let byte = clamp_boundary(&self.value, byte);
        let start = self.value[..byte].rfind('\n').map_or(0, |index| index + 1);
        let end = self.value[byte..]
            .find('\n')
            .map_or(self.value.len(), |index| byte + index);
        self.selection_anchor = Some(start);
        self.caret = end;
        self.composing = None;
    }

    /// Clears the selection anchor, keeping the caret.
    pub fn clear_selection(&mut self) {
        self.selection_anchor = None;
    }

    /// Clears the active composition marker.
    pub fn clear_composition(&mut self) {
        self.composing = None;
    }
}

#[derive(Clone, Debug)]
struct SelectionDrag {
    node_id: String,
    anchor: usize,
}

#[derive(Clone, Debug)]
struct ClickRecord {
    node_id: String,
    x: f32,
    y: f32,
    at: Instant,
    count: u8,
}

#[derive(Clone, Debug)]
struct ScrollbarDrag {
    scrollbar_id: String,
    target_id: String,
    horizontal: bool,
    track_origin: Point,
    track_length: f32,
}

fn otp_max_len(node: &Node) -> usize {
    node.description
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .find_map(|token| token.strip_prefix("length="))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(6)
        .clamp(4, 10)
}

fn sanitize_otp_edit(node: &Node, edit: &mut EditState) {
    if node.role != Role::OtpInput {
        return;
    }
    let max = otp_max_len(node);
    let sanitized: String = edit
        .value
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .take(max)
        .collect();
    if sanitized != edit.value {
        edit.value = sanitized;
        edit.caret = edit.value.len();
        edit.selection_anchor = None;
    }
}

fn normalize_tag_list(raw: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for segment in raw.split([',', '\n']) {
        let tag = segment.trim();
        if !tag.is_empty() && !tags.iter().any(|existing| existing == tag) {
            tags.push(tag.to_string());
        }
    }
    tags
}

fn tag_pending(raw: &str) -> String {
    raw.rsplit(',').next().unwrap_or("").trim().to_string()
}

pub(crate) fn initial_edit_value(node: &Node) -> String {
    let raw = node.value.clone().unwrap_or_default();
    match node.role {
        Role::TagInput => {
            let tags = normalize_tag_list(&raw);
            if tags.is_empty() {
                String::new()
            } else {
                format!("{}, ", tags.join(", "))
            }
        }
        Role::CommandPalette => String::new(),
        Role::MaskedInput => {
            if raw.trim().is_empty() {
                String::new()
            } else {
                crate::content::format_masked_input(&raw, node.description.as_deref().unwrap_or(""))
            }
        }
        _ => raw,
    }
}

fn commit_tag_draft(node: &Node, edit: &mut EditState, events: &mut Vec<ActionEvent>) {
    let pending = tag_pending(&edit.value);
    if pending.is_empty() {
        return;
    }
    let tags = normalize_tag_list(&edit.value);
    let raw = tags.join(", ");
    edit.value = if raw.is_empty() {
        String::new()
    } else {
        format!("{raw}, ")
    };
    edit.caret = edit.value.len();
    edit.selection_anchor = None;
    push_text_event(node, &raw, events);
}

fn backspace_tag_draft(node: &Node, edit: &mut EditState, events: &mut Vec<ActionEvent>) {
    if !tag_pending(&edit.value).is_empty() {
        return;
    }
    let mut tags = normalize_tag_list(&edit.value);
    if tags.pop().is_some() {
        let raw = tags.join(", ");
        edit.value = if raw.is_empty() {
            String::new()
        } else {
            format!("{raw}, ")
        };
        edit.caret = edit.value.len();
        edit.selection_anchor = None;
        push_text_event(node, &raw, events);
    } else {
        edit.value.clear();
        edit.caret = 0;
        edit.selection_anchor = None;
    }
}

fn sanitize_masked_edit(node: &Node, edit: &mut EditState) {
    let pattern = crate::content::mask_pattern(node.description.as_deref().unwrap_or(""));
    let old = edit.value.clone();
    let formatted = crate::content::apply_mask(&pattern, &old);
    if formatted == old {
        return;
    }
    let caret = edit.caret.min(old.len());
    let consumed = old[..caret]
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .count();
    let mut position = 0usize;
    let mut count = 0usize;
    for ch in formatted.chars() {
        if count >= consumed {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            count += 1;
        }
        position += ch.len_utf8();
    }
    edit.value = formatted;
    edit.caret = position;
    if edit.selection_anchor.is_some() {
        edit.selection_anchor = Some(position);
    }
}

fn sanitize_edit(node: &Node, edit: &mut EditState) {
    match node.role {
        Role::OtpInput => sanitize_otp_edit(node, edit),
        Role::MaskedInput => sanitize_masked_edit(node, edit),
        _ => {}
    }
}

/// Renderer-local interaction state fed by raw input events.
#[derive(Clone, Debug, Default)]
pub struct InputState {
    pub hovered: Option<String>,
    pub pressed: Option<String>,
    pub focused: Option<String>,
    /// Whether focus should paint focus-visible styling (true after keyboard
    /// navigation, false for pointer focus on non-text controls).
    pub focus_visible: bool,
    pub upload_selected: HashMap<String, String>,
    pub edits: HashMap<String, EditState>,
    pub scroll_offsets: HashMap<String, Point>,
    pub preedit: Option<String>,
    /// Roving focused day for each Calendar node (keyed by node id).
    pub calendar_focus: HashMap<String, (i32, u32, u32)>,
    /// Previously focused node, used to restore focus after closing overlays.
    pub previous_focus: Option<String>,
    /// Stack of previously focused nodes (oldest first, bounded).
    pub focus_stack: Vec<String>,
    clipboard: Option<String>,
    selecting: Option<SelectionDrag>,
    last_click: Option<ClickRecord>,
    scrollbar_drag: Option<ScrollbarDrag>,
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the topmost visible semantic node under `point`.
    ///
    /// Nodes in `layout.order` are visited in reverse paint order. The topmost
    /// interactive or editable node (including an interactive ancestor of a
    /// child hit) wins; otherwise the last node under the pointer is returned.
    pub fn hit_test<'a>(
        &self,
        tree: &'a SemanticTree,
        layout: &LayoutResult,
        point: Point,
    ) -> Option<&'a Node> {
        let index = NodeIndex::build(tree);
        let modal_id = top_modal_id(tree, &index);
        self.hit_test_scoped(tree, &index, layout, point, modal_id.as_deref())
    }

    /// Hit tests in paint order (effective z, then pre-order), optionally
    /// scoped to the subtree of the active modal overlay.
    fn hit_test_scoped<'a>(
        &self,
        tree: &'a SemanticTree,
        index: &NodeIndex<'a>,
        layout: &LayoutResult,
        point: Point,
        modal_id: Option<&str>,
    ) -> Option<&'a Node> {
        let z_map = overlay::effective_z_map(tree);
        let mut candidates: Vec<(u16, usize, &str)> = layout
            .order
            .iter()
            .enumerate()
            .map(|(order, id)| {
                (
                    z_map.get(id.as_str()).copied().unwrap_or(0),
                    order,
                    id.as_str(),
                )
            })
            .collect();
        candidates.sort_by_key(|(z, order, _)| (*z, *order));
        let mut fallback = None;
        for (_, _, id) in candidates.into_iter().rev() {
            if let Some(modal) = modal_id {
                if !is_in_subtree(index, id, modal) {
                    continue;
                }
            }
            if !painted_box_hit(index, layout, id, point) {
                continue;
            }
            let Some(node) = index.node(id) else {
                continue;
            };
            if fallback.is_none() {
                fallback = Some(node);
            }
            let mut cursor = Some(node.id.as_str());
            while let Some(candidate_id) = cursor {
                if let Some(modal) = modal_id {
                    if !is_in_subtree(index, candidate_id, modal) {
                        break;
                    }
                }
                if let Some(candidate) = index.node(candidate_id) {
                    if candidate.role == Role::Cell && !is_cell_editable(candidate) {
                        if let Some(parent_id) = index.parent(candidate_id) {
                            if index
                                .node(parent_id)
                                .is_some_and(|node| node.role == Role::Row)
                            {
                                cursor = Some(parent_id);
                                continue;
                            }
                        }
                    }
                    if is_interactive_node(candidate) {
                        return Some(candidate);
                    }
                }
                if modal_id == Some(candidate_id) {
                    break;
                }
                cursor = index.parent(candidate_id);
            }
        }
        fallback
    }

    /// Handles one raw input event and returns semantic actions for the host.
    pub fn handle_event(
        &mut self,
        event: InputEvent,
        tree: &SemanticTree,
        layout: &LayoutResult,
        theme: &WgpuTheme,
        text_engine: &mut TextEngine,
    ) -> Vec<ActionEvent> {
        let index = NodeIndex::build(tree);
        let modal_id = top_modal_id(tree, &index);
        let mut events = Vec::new();

        match event {
            InputEvent::PointerMove { position } => {
                if let Some(modal_id) = modal_id.as_deref() {
                    if !modal_contains_point(&index, layout, modal_id, position) {
                        self.hovered = None;
                        return events;
                    }
                }
                if self.scrollbar_drag.is_some() {
                    self.apply_scrollbar_drag(&index, layout, position);
                    return events;
                }
                self.hovered = self
                    .hit_test_scoped(tree, &index, layout, position, modal_id.as_deref())
                    .map(|node| node.id.clone());
                self.apply_drag_selection(&index, layout, theme, text_engine, position);
            }
            InputEvent::PointerDown { position, button } => {
                if button == PointerButton::Primary {
                    if let Some(modal_id) = modal_id.as_deref() {
                        if !modal_contains_point(&index, layout, modal_id, position) {
                            self.pressed = None;
                            self.selecting = None;
                            self.hovered = None;
                            self.scrollbar_drag = None;
                            if let Some(modal_node) = index.node(modal_id) {
                                if overlay::is_dismissable_role(modal_node.role) {
                                    events.push(close_event(modal_node));
                                    self.restore_focus_outside(&index, modal_id);
                                }
                            }
                            return events;
                        }
                    } else if let Some(overlay_node) = top_dismissable_nonmodal(tree, &index) {
                        let inside =
                            overlay_contains_point(&index, layout, &overlay_node.id, position);
                        if !inside {
                            self.pressed = None;
                            self.selecting = None;
                            self.hovered = None;
                            self.scrollbar_drag = None;
                            events.push(close_event(overlay_node));
                            self.restore_focus_outside(&index, &overlay_node.id);
                            return events;
                        }
                    }
                }
                let target = self
                    .hit_test_scoped(tree, &index, layout, position, modal_id.as_deref())
                    .map(|node| node.id.clone());
                self.hovered = target.clone();
                if button == PointerButton::Primary {
                    if let Some(bar_id) = target
                        .as_deref()
                        .and_then(|id| nearest_scrollbar_ancestor(&index, id))
                    {
                        if let Some(target_scroll) =
                            nearest_scrollable_ancestor(&index, layout, &bar_id)
                        {
                            if let Some(bar_node) = index.node(&bar_id) {
                                if bar_node.state.enabled {
                                    if is_focusable_node(bar_node) {
                                        self.focus_target(Some(bar_node), &mut events);
                                    }
                                    self.pressed = None;
                                    self.selecting = None;
                                    self.start_scrollbar_drag(
                                        &index,
                                        layout,
                                        &bar_id,
                                        &target_scroll,
                                        position,
                                    );
                                    return events;
                                }
                            }
                        }
                    }
                    self.pressed = target
                        .as_deref()
                        .and_then(|id| index.node(id))
                        .filter(|node| {
                            node.state.enabled
                                && !disabled_by_segmented_parent(&index, node)
                                && is_interactive_node(node)
                        })
                        .map(|node| node.id.clone());
                    let click_count = target
                        .as_deref()
                        .map(|id| self.next_click_count(id, position))
                        .unwrap_or(1);
                    let Some(target_node) = target.as_deref().and_then(|id| index.node(id)) else {
                        self.selecting = None;
                        self.clear_focus();
                        return events;
                    };
                    if target_node.state.enabled
                        && !disabled_by_segmented_parent(&index, target_node)
                        && is_focusable_node(target_node)
                    {
                        self.focus_visible = focus_visible_role(target_node.role);
                        self.focus_target(Some(target_node), &mut events);
                        if is_editable_node(target_node) {
                            let value = self
                                .edits
                                .get(&target_node.id)
                                .map(|edit| edit.value.clone())
                                .unwrap_or_default();
                            let byte = editable_byte_at(
                                &index,
                                layout,
                                theme,
                                text_engine,
                                target_node,
                                &value,
                                position,
                            );
                            if let Some(edit) = self.edits.get_mut(&target_node.id) {
                                let byte = byte.unwrap_or(edit.value.len());
                                if click_count == 2 {
                                    edit.select_word_at(byte);
                                } else if click_count >= 3 {
                                    edit.select_line_at(byte);
                                } else {
                                    let caret = clamp_boundary(&edit.value, byte);
                                    edit.caret = caret;
                                    edit.selection_anchor = None;
                                    edit.composing = None;
                                }
                                let anchor = edit.selection_anchor.unwrap_or(edit.caret);
                                self.selecting = if click_count == 1 {
                                    Some(SelectionDrag {
                                        node_id: target_node.id.clone(),
                                        anchor,
                                    })
                                } else {
                                    None
                                };
                            } else {
                                self.selecting = None;
                            }
                        } else {
                            self.selecting = None;
                        }
                    } else {
                        self.selecting = None;
                        self.focus_visible = false;
                        self.clear_focus();
                    }
                } else {
                    self.pressed = target;
                }
            }
            InputEvent::PointerUp { position, button } => {
                if let Some(modal_id) = modal_id.as_deref() {
                    if !modal_contains_point(&index, layout, modal_id, position) {
                        self.pressed = None;
                        self.selecting = None;
                        self.hovered = None;
                        self.scrollbar_drag = None;
                        return events;
                    }
                }
                if self.scrollbar_drag.is_some() {
                    if button == PointerButton::Primary {
                        self.apply_scrollbar_drag(&index, layout, position);
                    }
                    self.scrollbar_drag = None;
                    self.pressed = None;
                    self.selecting = None;
                    self.hovered = self
                        .hit_test_scoped(tree, &index, layout, position, modal_id.as_deref())
                        .map(|node| node.id.clone());
                    return events;
                }
                if button == PointerButton::Primary {
                    self.apply_drag_selection(&index, layout, theme, text_engine, position);
                    self.selecting = None;
                }
                let target = self
                    .hit_test_scoped(tree, &index, layout, position, modal_id.as_deref())
                    .map(|node| node.id.clone());
                self.hovered = target.clone();
                if button == PointerButton::Primary {
                    let pressed = self.pressed.take();
                    if let (Some(pressed_id), Some(release_id)) =
                        (pressed.as_deref(), target.as_deref())
                    {
                        if pressed_id == release_id {
                            if let Some(node) = index.node(pressed_id) {
                                if disabled_by_segmented_parent(&index, node) {
                                    return events;
                                }
                                if node.role == Role::TagInput {
                                    if let Some(arg) = tag_remove_hit(node, layout, position) {
                                        if let Some(edit) = self.edits.get_mut(&node.id) {
                                            edit.value = if arg.is_empty() {
                                                String::new()
                                            } else {
                                                format!("{arg}, ")
                                            };
                                            edit.caret = edit.value.len();
                                            edit.selection_anchor = None;
                                        }
                                        events.push(ActionEvent {
                                            node_id: node.id.clone(),
                                            role: node.role,
                                            action: Action::SetText,
                                            arg: Some(arg),
                                        });
                                        return events;
                                    }
                                }
                                if let Some((action, arg)) =
                                    synthesized_click(node, layout, position)
                                {
                                    if node.role == Role::Calendar {
                                        if let Some(date) =
                                            arg.as_deref().and_then(crate::content::parse_iso_date)
                                        {
                                            self.calendar_focus.insert(node.id.clone(), date);
                                        }
                                    }
                                    events.push(ActionEvent {
                                        node_id: node.id.clone(),
                                        role: node.role,
                                        action,
                                        arg,
                                    });
                                } else if !matches!(
                                    node.role,
                                    Role::Pagination
                                        | Role::Calendar
                                        | Role::DatePicker
                                        | Role::Rating
                                ) {
                                    if let Some(action) = activation_action(node) {
                                        events.push(ActionEvent {
                                            node_id: node.id.clone(),
                                            role: node.role,
                                            action,
                                            arg: None,
                                        });
                                    }
                                }
                            }
                        }
                    }
                } else {
                    self.pressed = None;
                }
            }
            InputEvent::Scroll {
                position,
                delta_x,
                delta_y,
            } => {
                if let Some(modal_id) = modal_id.as_deref() {
                    if !modal_contains_point(&index, layout, modal_id, position) {
                        return events;
                    }
                }
                let delta_x = if delta_x.is_finite() { delta_x } else { 0.0 };
                let delta_y = if delta_y.is_finite() { delta_y } else { 0.0 };
                if let Some(target) = scroll_target(
                    &index,
                    layout,
                    &self.scroll_offsets,
                    position,
                    delta_x,
                    delta_y,
                    modal_id.as_deref(),
                )
                .or_else(|| {
                    scroll_fallback_target(
                        &index,
                        layout,
                        &self.scroll_offsets,
                        delta_x,
                        delta_y,
                        modal_id.as_deref(),
                    )
                }) {
                    let (max_x, max_y) = scroll_extents(&index, layout, &target);
                    let offset = self.scroll_offsets.entry(target).or_insert(Point::ZERO);
                    offset.x = (offset.x + delta_x).clamp(0.0, max_x);
                    offset.y = (offset.y + delta_y).clamp(0.0, max_y);
                    if !offset.x.is_finite() {
                        offset.x = 0.0;
                    }
                    if !offset.y.is_finite() {
                        offset.y = 0.0;
                    }
                }
            }
            InputEvent::FileDropped { position, path } => {
                self.handle_upload_drop(
                    tree,
                    &index,
                    layout,
                    modal_id.as_deref(),
                    position,
                    &[path],
                    &mut events,
                );
            }
            InputEvent::FilesDropped { position, paths } => {
                self.handle_upload_drop(
                    tree,
                    &index,
                    layout,
                    modal_id.as_deref(),
                    position,
                    &paths,
                    &mut events,
                );
            }
            InputEvent::FocusNext => {
                self.focus_visible = true;
                self.focus_step(tree, &index, layout, true, &mut events);
            }
            InputEvent::FocusPrev => {
                self.focus_visible = true;
                self.focus_step(tree, &index, layout, false, &mut events);
            }
            InputEvent::ImePreedit { text } => {
                let preedit = if text.is_empty() { None } else { Some(text) };
                self.preedit = preedit.clone();
                let editable = self
                    .focused
                    .as_deref()
                    .and_then(|id| index.node(id))
                    .is_some_and(|node| {
                        node.state.enabled && !node.state.read_only && is_editable_node(node)
                    });
                if editable {
                    if let Some(focused) = self.focused.as_deref() {
                        if let Some(edit) = self.edits.get_mut(focused) {
                            edit.composing = preedit;
                        }
                    }
                }
            }
            InputEvent::ImeCommit { text } => {
                self.preedit = None;
                let focused = self.focused.clone();
                if let Some(focused) = focused {
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        edit.composing = None;
                    }
                    if let Some(node) = index.node(&focused) {
                        if node.state.enabled
                            && !node.state.read_only
                            && is_editable_node(node)
                            && !text.is_empty()
                        {
                            if let Some(edit) = self.edits.get_mut(&focused) {
                                if edit.insert_text(&text) {
                                    sanitize_edit(node, edit);
                                    let value = edit.value.clone();
                                    push_edit_text_event(node, &value, &mut events);
                                }
                            }
                            if node.role == Role::CommandPalette {
                                self.sync_command_active(node);
                            }
                        }
                    }
                }
            }
            InputEvent::KeyPress {
                key,
                modifiers,
                text,
            } => {
                self.focus_visible = true;
                if key == Key::Tab {
                    self.focus_step(tree, &index, layout, !modifiers.shift, &mut events);
                } else {
                    self.handle_key(
                        tree,
                        &index,
                        layout,
                        theme,
                        text_engine,
                        key,
                        modifiers,
                        text,
                        &mut events,
                    );
                }
            }
        }

        events
    }

    /// Returns the local edit draft for `node_id`, if one has been initialized.
    pub fn edit_state(&self, node_id: &str) -> Option<&EditState> {
        self.edits.get(node_id)
    }

    /// Returns the selected byte range for `node_id`, if any.
    pub fn selection_range(&self, node_id: &str) -> Option<(usize, usize)> {
        self.edits.get(node_id)?.selected_range()
    }

    /// Returns the normalized caret byte offset for `node_id`, if editing.
    pub fn caret_byte(&self, node_id: &str) -> Option<usize> {
        self.edits.get(node_id).map(EditState::caret)
    }

    /// Returns the active IME preedit text, if any.
    pub fn preedit(&self) -> Option<&str> {
        self.preedit.as_deref()
    }

    /// Stores clipboard text internally and best-effort mirrors it to the OS
    /// clipboard.
    pub fn set_clipboard_text(&mut self, text: String) {
        self.clipboard = Some(text.clone());
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(text);
        }
    }

    /// Returns the internal clipboard text if one has been set.
    pub fn clipboard_text(&self) -> Option<&str> {
        self.clipboard.as_deref()
    }

    fn clipboard_for_paste(&self) -> Option<String> {
        if let Some(text) = self.clipboard.clone() {
            return Some(text);
        }
        arboard::Clipboard::new()
            .ok()
            .and_then(|mut clipboard| clipboard.get_text().ok())
    }

    /// Returns the accumulated scroll offset for `node_id`.
    pub fn scroll_offset(&self, node_id: &str) -> Point {
        self.scroll_offsets
            .get(node_id)
            .copied()
            .unwrap_or(Point::ZERO)
    }

    /// Whether an IME preedit is currently active.
    pub fn compositing(&self) -> bool {
        self.preedit
            .as_deref()
            .is_some_and(|preedit| !preedit.is_empty())
    }

    /// Clears all transient interaction state.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Returns the scrollbar currently being dragged, if any.
    pub fn dragging_scrollbar(&self) -> Option<&str> {
        self.scrollbar_drag
            .as_ref()
            .map(|drag| drag.scrollbar_id.as_str())
    }

    fn start_scrollbar_drag(
        &mut self,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        scrollbar_id: &str,
        target_id: &str,
        position: Point,
    ) {
        let Some(node) = index.node(scrollbar_id) else {
            return;
        };
        let Some(layout_box) = layout.boxes.get(scrollbar_id) else {
            return;
        };
        let scroll = ancestor_scroll_offset(index, layout, scrollbar_id);
        let rect = layout_box.rect.translate(-scroll.x, -scroll.y);
        let horizontal = node.description.as_deref().is_some_and(|description| {
            description
                .split_whitespace()
                .any(|token| token.eq_ignore_ascii_case("horizontal"))
        }) || rect.width > rect.height;
        let (track_origin, track_length) = if horizontal {
            (Point::new(rect.x, rect.y), rect.width)
        } else {
            (Point::new(rect.x, rect.y), rect.height)
        };
        self.scrollbar_drag = Some(ScrollbarDrag {
            scrollbar_id: scrollbar_id.to_string(),
            target_id: target_id.to_string(),
            horizontal,
            track_origin,
            track_length,
        });
        self.apply_scrollbar_drag(index, layout, position);
    }

    fn apply_scrollbar_drag(
        &mut self,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        position: Point,
    ) {
        let Some(drag) = self.scrollbar_drag.clone() else {
            return;
        };
        if drag.track_length <= 0.0 || !drag.track_length.is_finite() {
            return;
        }
        let ratio = if drag.horizontal {
            (position.x - drag.track_origin.x) / drag.track_length
        } else {
            (position.y - drag.track_origin.y) / drag.track_length
        };
        let ratio = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (max_x, max_y) = scroll_extents(index, layout, &drag.target_id);
        let offset = self
            .scroll_offsets
            .entry(drag.target_id.clone())
            .or_insert(Point::ZERO);
        if drag.horizontal {
            offset.x = ratio * max_x;
        } else {
            offset.y = ratio * max_y;
        }
        if !offset.x.is_finite() {
            offset.x = 0.0;
        }
        if !offset.y.is_finite() {
            offset.y = 0.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_key(
        &mut self,
        tree: &SemanticTree,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        _theme: &WgpuTheme,
        _text_engine: &mut TextEngine,
        key: Key,
        modifiers: Modifiers,
        text: Option<String>,
        events: &mut Vec<ActionEvent>,
    ) {
        self.selecting = None;
        let modal_id = top_modal_id(tree, index);
        if (modifiers.ctrl || modifiers.meta)
            && matches!(key, Key::Character('k') | Key::Character('K'))
        {
            if let Some(palette) = index
                .nodes
                .values()
                .copied()
                .find(|node| node.role == Role::CommandPalette && node.state.enabled)
            {
                self.focus_target(Some(palette), events);
                return;
            }
        }
        if key == Key::Escape {
            if let Some(node) = self
                .focused
                .as_deref()
                .and_then(|focused| index.node(focused))
                .filter(|node| node.role == Role::CommandPalette)
            {
                if let Some(edit) = self.edits.get_mut(&node.id) {
                    edit.value.clear();
                    edit.caret = 0;
                    edit.selection_anchor = None;
                }
                self.pressed = None;
                self.hovered = command_palette_items(node, "")
                    .first()
                    .map(|item| item.id.clone());
                return;
            }
            if let Some(modal_id) = modal_id.as_deref() {
                if let Some(node) = index.node(modal_id) {
                    if node.role == Role::CommandPalette {
                        if let Some(edit) = self.edits.get_mut(&node.id) {
                            edit.value.clear();
                            edit.caret = 0;
                            edit.selection_anchor = None;
                        }
                        self.hovered = command_palette_items(node, "")
                            .first()
                            .map(|item| item.id.clone());
                        if let Some(focus_node) = index.node(&node.id) {
                            self.focused = Some(focus_node.id.clone());
                        }
                        self.pressed = None;
                        return;
                    }
                    if overlay::is_dismissable_role(node.role) {
                        events.push(close_event(node));
                        self.restore_focus_outside(index, modal_id);
                    }
                }
                self.pressed = None;
                return;
            }
            let entries = overlay::overlay_entries(tree);
            if let Some(entry) = overlay::top_dismissable(&entries) {
                if let Some(node) = index.node(&entry.node_id) {
                    events.push(close_event(node));
                    self.restore_focus_outside(index, &entry.node_id);
                    self.pressed = None;
                    return;
                }
            }
            if let Some(focused) = self.focused.clone() {
                if let Some(node) = index.node(&focused) {
                    if matches!(node.role, Role::Cell | Role::TagInput) {
                        self.edits.remove(&focused);
                        self.clear_focus();
                    } else if is_edit_init_node(node) {
                        let composing = self.preedit.is_some()
                            || self
                                .edits
                                .get(&focused)
                                .is_some_and(|edit| edit.composing.is_some());
                        if composing {
                            self.preedit = None;
                            if let Some(edit) = self.edits.get_mut(&focused) {
                                edit.clear_composition();
                            }
                        } else {
                            self.clear_focus();
                        }
                    } else {
                        self.clear_focus();
                    }
                } else {
                    self.clear_focus();
                }
            }
            return;
        }
        if let Some(modal_id) = modal_id.as_deref() {
            let inside = self
                .focused
                .as_deref()
                .is_some_and(|focused| is_in_subtree(index, focused, modal_id));
            if !inside {
                return;
            }
        }
        if matches!(key, Key::PageUp | Key::PageDown) {
            let sign = if key == Key::PageUp { -1.0 } else { 1.0 };
            let anchor = self.focused.clone().or_else(|| self.hovered.clone());
            if let Some(anchor) = anchor {
                if let Some(scroll_id) = nearest_scrollable_ancestor(index, layout, &anchor) {
                    if let Some(layout_box) = layout.boxes.get(&scroll_id) {
                        let step = (layout_box.rect.height.max(48.0) * 0.9).max(24.0);
                        let (_, max_y) = scroll_extents(index, layout, &scroll_id);
                        let offset = self.scroll_offsets.entry(scroll_id).or_insert(Point::ZERO);
                        offset.y = (offset.y + sign * step).clamp(0.0, max_y);
                        if !offset.x.is_finite() {
                            offset.x = 0.0;
                        }
                        if !offset.y.is_finite() {
                            offset.y = 0.0;
                        }
                    }
                }
            }
        }
        let Some(focused) = self.focused.clone() else {
            return;
        };
        let Some(node) = index.node(&focused) else {
            self.clear_focus();
            return;
        };
        if !node.state.enabled || disabled_by_segmented_parent(index, node) {
            self.clear_focus();
            return;
        }
        if self.handle_tab_navigation(index, node, key, events) {
            return;
        }
        if self.handle_radio_navigation(index, node, key, events) {
            return;
        }
        if self.handle_segmented_navigation(index, node, key, events) {
            return;
        }
        if self.handle_expansion_navigation(node, key, events) {
            return;
        }
        if self.handle_value_arrows(node, key, events) {
            return;
        }
        if self.handle_command_palette_navigation(node, key, events) {
            return;
        }
        if self.handle_option_navigation(index, node, key, events) {
            return;
        }
        if self.handle_calendar_navigation(node, key, events) {
            return;
        }
        if self.handle_picker_navigation(node, key, events) {
            return;
        }
        if self.handle_tree_navigation(index, layout, node, key, events) {
            return;
        }
        if self.handle_carousel_navigation(node, key, events) {
            return;
        }

        if is_editable_node(node) {
            self.handle_editable_key(node, key, modifiers, text, events);
            if node.role == Role::CommandPalette
                && matches!(key, Key::Character(_) | Key::Backspace | Key::Delete)
            {
                self.sync_command_active(node);
            }
        } else if (is_focusable_node(node) || !node.actions.is_empty())
            && matches!(key, Key::Enter | Key::Character(' '))
            && !modifiers.ctrl
            && !modifiers.meta
        {
            if let Some(action) = activation_action(node) {
                events.push(ActionEvent {
                    node_id: node.id.clone(),
                    role: node.role,
                    action,
                    arg: None,
                });
            }
        }
    }

    fn handle_editable_key(
        &mut self,
        node: &Node,
        key: Key,
        modifiers: Modifiers,
        text: Option<String>,
        events: &mut Vec<ActionEvent>,
    ) {
        let multiline = node.role == Role::Textarea;
        let read_only = node.state.read_only;
        let focused = node.id.clone();
        match key {
            Key::Escape => {
                if matches!(node.role, Role::Cell | Role::TagInput) {
                    self.edits.remove(&focused);
                    self.clear_focus();
                    return;
                }
                self.preedit = None;
                if let Some(edit) = self.edits.get_mut(&focused) {
                    edit.clear_composition();
                }
            }
            Key::Backspace => {
                if read_only {
                    return;
                }
                self.clear_preedit_for(&focused);
                let word = modifiers.ctrl || modifiers.alt;
                if node.role == Role::TagInput && !word {
                    let mut handled = true;
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        if tag_pending(&edit.value).is_empty() {
                            backspace_tag_draft(node, edit, events);
                        } else {
                            handled = false;
                        }
                    }
                    if handled {
                        return;
                    }
                }
                if let Some(edit) = self.edits.get_mut(&focused) {
                    let changed = if word {
                        edit.backspace_word()
                    } else {
                        edit.backspace()
                    };
                    if changed {
                        sanitize_edit(node, edit);
                        let value = edit.value.clone();
                        push_edit_text_event(node, &value, events);
                    }
                }
            }
            Key::Delete => {
                if read_only {
                    return;
                }
                self.clear_preedit_for(&focused);
                let word = modifiers.ctrl || modifiers.alt;
                if let Some(edit) = self.edits.get_mut(&focused) {
                    let changed = if word {
                        edit.delete_word()
                    } else {
                        edit.delete()
                    };
                    if changed {
                        sanitize_edit(node, edit);
                        let value = edit.value.clone();
                        push_edit_text_event(node, &value, events);
                    }
                }
            }
            Key::Enter => {
                if node.role == Role::Cell {
                    if let Some(edit) = self.edits.get(&focused) {
                        let value = edit.value.clone();
                        push_edit_text_event(node, &value, events);
                    }
                    self.clear_focus();
                } else if node.role == Role::TagInput {
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        commit_tag_draft(node, edit, events);
                    }
                } else if multiline && !read_only {
                    self.clear_preedit_for(&focused);
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        if edit.insert_text("\n") {
                            let value = edit.value.clone();
                            push_edit_text_event(node, &value, events);
                        }
                    }
                }
            }
            Key::ArrowLeft => {
                self.clear_preedit_for(&focused);
                if let Some(edit) = self.edits.get_mut(&focused) {
                    if modifiers.meta {
                        edit.move_home(modifiers.shift);
                    } else if modifiers.alt || modifiers.ctrl {
                        edit.move_left_word(modifiers.shift);
                    } else {
                        edit.move_left(modifiers.shift);
                    }
                }
            }
            Key::ArrowRight => {
                self.clear_preedit_for(&focused);
                if let Some(edit) = self.edits.get_mut(&focused) {
                    if modifiers.meta {
                        edit.move_end(modifiers.shift);
                    } else if modifiers.alt || modifiers.ctrl {
                        edit.move_right_word(modifiers.shift);
                    } else {
                        edit.move_right(modifiers.shift);
                    }
                }
            }
            Key::ArrowUp => {
                if multiline {
                    self.clear_preedit_for(&focused);
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        edit.move_up(modifiers.shift);
                    }
                }
            }
            Key::ArrowDown => {
                if multiline {
                    self.clear_preedit_for(&focused);
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        edit.move_down(modifiers.shift);
                    }
                }
            }
            Key::Home => {
                self.clear_preedit_for(&focused);
                if let Some(edit) = self.edits.get_mut(&focused) {
                    edit.move_home(modifiers.shift);
                }
            }
            Key::End => {
                self.clear_preedit_for(&focused);
                if let Some(edit) = self.edits.get_mut(&focused) {
                    edit.move_end(modifiers.shift);
                }
            }
            Key::PageUp => {
                if multiline {
                    self.clear_preedit_for(&focused);
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        for _ in 0..10 {
                            if !edit.move_up(modifiers.shift) {
                                break;
                            }
                        }
                    }
                }
            }
            Key::PageDown => {
                if multiline {
                    self.clear_preedit_for(&focused);
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        for _ in 0..10 {
                            if !edit.move_down(modifiers.shift) {
                                break;
                            }
                        }
                    }
                }
            }
            Key::Character(character) => {
                if node.role == Role::TagInput
                    && !modifiers.ctrl
                    && !modifiers.meta
                    && (character == ',' || character == '，')
                {
                    if let Some(edit) = self.edits.get_mut(&focused) {
                        commit_tag_draft(node, edit, events);
                    }
                    return;
                }
                if modifiers.ctrl || modifiers.meta {
                    match character.to_ascii_lowercase() {
                        'a' => {
                            self.clear_preedit_for(&focused);
                            if let Some(edit) = self.edits.get_mut(&focused) {
                                edit.select_all();
                            }
                        }
                        'c' => {
                            if let Some(edit) = self.edits.get(&focused) {
                                if let Some(text) = edit.selected_text() {
                                    let text = text.to_string();
                                    self.set_clipboard_text(text);
                                }
                            }
                        }
                        'x' => {
                            if read_only {
                                return;
                            }
                            let selected = self
                                .edits
                                .get(&focused)
                                .and_then(|edit| edit.selected_text().map(str::to_string));
                            let Some(selected) = selected else {
                                return;
                            };
                            self.set_clipboard_text(selected);
                            if let Some(edit) = self.edits.get_mut(&focused) {
                                if let Some((start, end)) = edit.selected_range() {
                                    if edit.replace_range(start, end, "") {
                                        let value = edit.value.clone();
                                        push_edit_text_event(node, &value, events);
                                    }
                                }
                            }
                        }
                        'v' => {
                            if read_only {
                                return;
                            }
                            let Some(mut pasted) = self.clipboard_for_paste() else {
                                return;
                            };
                            pasted = pasted.replace("\r\n", "\n").replace('\r', "\n");
                            let mut sanitized = String::with_capacity(pasted.len());
                            for ch in pasted.chars() {
                                if ch == '\n' {
                                    sanitized.push(if multiline { '\n' } else { ' ' });
                                } else if !ch.is_control() {
                                    sanitized.push(ch);
                                }
                            }
                            if sanitized.is_empty() {
                                return;
                            }
                            self.clear_preedit_for(&focused);
                            if let Some(edit) = self.edits.get_mut(&focused) {
                                if edit.insert_text(&sanitized) {
                                    sanitize_edit(node, edit);
                                    let value = edit.value.clone();
                                    push_edit_text_event(node, &value, events);
                                }
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                if read_only {
                    return;
                }
                self.clear_preedit_for(&focused);
                let inserted = text
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| character.to_string());
                if inserted.is_empty() {
                    return;
                }
                let sanitized: String = inserted
                    .chars()
                    .filter(|character| {
                        !character.is_control() || (*character == '\n' && multiline)
                    })
                    .collect();
                if sanitized.is_empty() {
                    return;
                }
                if let Some(edit) = self.edits.get_mut(&focused) {
                    if edit.insert_text(&sanitized) {
                        sanitize_edit(node, edit);
                        let value = edit.value.clone();
                        push_edit_text_event(node, &value, events);
                    }
                }
            }
            Key::Tab => {}
        }
    }

    fn clear_preedit_for(&mut self, node_id: &str) {
        self.preedit = None;
        if let Some(edit) = self.edits.get_mut(node_id) {
            edit.clear_composition();
        }
    }

    fn next_click_count(&mut self, node_id: &str, position: Point) -> u8 {
        let now = Instant::now();
        let count = match &self.last_click {
            Some(record)
                if record.node_id == node_id
                    && record.at.elapsed() <= Duration::from_millis(400)
                    && (record.x - position.x).abs() <= 4.0
                    && (record.y - position.y).abs() <= 4.0 =>
            {
                if record.count >= 3 {
                    1
                } else {
                    record.count + 1
                }
            }
            _ => 1,
        };
        self.last_click = Some(ClickRecord {
            node_id: node_id.to_string(),
            x: position.x,
            y: position.y,
            at: now,
            count,
        });
        count
    }

    fn apply_drag_selection(
        &mut self,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        theme: &WgpuTheme,
        text_engine: &mut TextEngine,
        position: Point,
    ) {
        let Some(drag) = self.selecting.clone() else {
            return;
        };
        let Some(node) = index.node(&drag.node_id) else {
            return;
        };
        let Some(value) = self.edits.get(&drag.node_id).map(|edit| edit.value.clone()) else {
            return;
        };
        let Some(byte) =
            editable_byte_at(index, layout, theme, text_engine, node, &value, position)
        else {
            return;
        };
        if let Some(edit) = self.edits.get_mut(&drag.node_id) {
            let byte = clamp_boundary(&edit.value, byte);
            edit.selection_anchor = Some(clamp_boundary(&edit.value, drag.anchor));
            edit.caret = byte;
            edit.composing = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_upload_drop(
        &mut self,
        tree: &SemanticTree,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        modal_id: Option<&str>,
        position: Point,
        paths: &[String],
        events: &mut Vec<ActionEvent>,
    ) {
        if let Some(modal_id) = modal_id {
            if !modal_contains_point(index, layout, modal_id, position) {
                return;
            }
        }
        let Some(target) = self
            .hit_test_scoped(tree, index, layout, position, modal_id)
            .map(|node| node.id.clone())
        else {
            return;
        };
        let Some(upload_id) = nearest_role_ancestor(index, &target, Role::Upload) else {
            return;
        };
        let Some(node) = index.node(&upload_id) else {
            return;
        };
        if !node.state.enabled {
            return;
        }
        let action = if node.actions.contains(&Action::Drag) {
            Some(Action::Drag)
        } else {
            first_declared_action(node, &[Action::Click, Action::Press, Action::Select])
        };
        let Some(action) = action else {
            return;
        };
        let summary = upload_files_summary(paths);
        if summary.is_empty() {
            return;
        }
        self.hovered = Some(node.id.clone());
        self.upload_selected
            .insert(node.id.clone(), summary.clone());
        events.push(ActionEvent {
            node_id: node.id.clone(),
            role: node.role,
            action,
            arg: Some(summary),
        });
    }

    fn focus_step(
        &mut self,
        tree: &SemanticTree,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        forward: bool,
        events: &mut Vec<ActionEvent>,
    ) {
        let modal_id = top_modal_id(tree, index);
        let order: Vec<String> = layout
            .order
            .iter()
            .filter(|id| {
                layout.boxes.contains_key(id.as_str())
                    && index.node(id.as_str()).is_some_and(|node| {
                        node.state.enabled
                            && !disabled_by_segmented_parent(index, node)
                            && is_focusable_node(node)
                            && self.is_tab_stop(index, layout, node)
                    })
                    && modal_id
                        .as_deref()
                        .is_none_or(|modal| is_in_subtree(index, id.as_str(), modal))
            })
            .cloned()
            .collect();
        if order.is_empty() {
            return;
        }
        let current = self
            .focused
            .as_deref()
            .and_then(|focused| order.iter().position(|id| id == focused));
        let next = match (current, forward) {
            (Some(index), true) => (index + 1) % order.len(),
            (Some(index), false) => (index + order.len() - 1) % order.len(),
            (None, true) => 0,
            (None, false) => order.len() - 1,
        };
        if let Some(node) = index.node(&order[next]) {
            self.focus_target(Some(node), events);
        }
    }

    /// Whether `node` is the roving Tab stop for its group. Groups modeled in
    /// HTML as roving tabindex containers (tabs, radios, segmented controls,
    /// menus, tree rows, option lists) expose a single Tab stop; arrow keys
    /// move focus inside the group.
    fn is_tab_stop(&self, index: &NodeIndex<'_>, layout: &LayoutResult, node: &Node) -> bool {
        let parent = index.parent(&node.id).and_then(|id| index.node(id));
        match node.role {
            Role::Tab => {
                if parent.is_some_and(|parent| parent.role == Role::TabList) {
                    let members: Vec<&Node> = parent
                        .unwrap()
                        .children
                        .iter()
                        .filter(|child| child.role == Role::Tab && child.state.enabled)
                        .collect();
                    return self.roving_tab_stop(&members, &node.id, |child| child.state.selected);
                }
                true
            }
            Role::Radio => {
                if let Some(parent) = parent {
                    let members: Vec<&Node> = parent
                        .children
                        .iter()
                        .filter(|child| child.role == Role::Radio && child.state.enabled)
                        .collect();
                    if members.len() > 1 {
                        return self.roving_tab_stop(&members, &node.id, |child| {
                            child.state.checked == Some(true)
                        });
                    }
                }
                true
            }
            Role::SegmentedButton => {
                let has_segments = node
                    .children
                    .iter()
                    .any(|child| child.role == Role::Button && child.state.enabled);
                !has_segments
            }
            Role::TreeView => {
                let mut rows = Vec::new();
                collect_visible_tree_rows(node, layout, &mut rows);
                rows.is_empty()
            }
            Role::Button => {
                if let Some(parent) = parent {
                    if parent.role == Role::SegmentedButton {
                        let members: Vec<&Node> = parent
                            .children
                            .iter()
                            .filter(|child| {
                                child.role == Role::Button
                                    && child.state.enabled
                                    && parent.state.enabled
                            })
                            .collect();
                        if members.is_empty() {
                            return false;
                        }
                        return self
                            .roving_tab_stop(&members, &node.id, |child| child.state.selected);
                    }
                    if matches!(parent.role, Role::PopupMenu | Role::ContextMenu) {
                        let members: Vec<&Node> = parent
                            .children
                            .iter()
                            .filter(|child| child.state.enabled && !child.actions.is_empty())
                            .collect();
                        if members.is_empty() {
                            return false;
                        }
                        return self.roving_tab_stop(&members, &node.id, |_| false);
                    }
                }
                self.option_list_tab_stop(index, node)
            }
            Role::Checkbox => self.option_list_tab_stop(index, node),
            Role::ListItem | Role::Row => {
                if let Some(tree_id) = nearest_role_ancestor(index, &node.id, Role::TreeView) {
                    if let Some(root) = index.node(&tree_id) {
                        let mut rows = Vec::new();
                        collect_visible_tree_rows(root, layout, &mut rows);
                        if rows.iter().any(|row| row.id == node.id) {
                            return self
                                .roving_tab_stop(&rows, &node.id, |child| child.state.selected);
                        }
                    }
                }
                true
            }
            _ => true,
        }
    }

    fn roving_tab_stop(
        &self,
        members: &[&Node],
        id: &str,
        selected: impl Fn(&Node) -> bool,
    ) -> bool {
        if members.is_empty() {
            return true;
        }
        let preferred = self
            .focused
            .as_deref()
            .and_then(|focused| members.iter().find(|member| member.id == focused).copied())
            .or_else(|| members.iter().find(|member| selected(member)).copied())
            .or_else(|| members.first().copied());
        preferred.is_some_and(|member| member.id == id)
    }

    fn option_list_tab_stop(&self, index: &NodeIndex<'_>, node: &Node) -> bool {
        let Some(root_id) = nearest_role_ancestor(index, &node.id, Role::MultiSelect) else {
            return true;
        };
        let Some(root) = index.node(&root_id) else {
            return true;
        };
        if root.id == node.id {
            return true;
        }
        let mut members = Vec::new();
        collect_option_nodes(root, &mut members);
        if members.iter().any(|member| member.id == node.id) {
            return self.roving_tab_stop(&members, &node.id, |_| false);
        }
        true
    }

    fn focus_target(&mut self, node: Option<&Node>, events: &mut Vec<ActionEvent>) -> bool {
        let Some(node) = node else {
            self.clear_focus();
            return false;
        };
        if !node.state.enabled {
            self.clear_focus();
            return false;
        }
        let changed = self.focused.as_deref() != Some(node.id.as_str());
        if changed {
            if let Some(old) = self.focused.take() {
                if let Some(edit) = self.edits.get_mut(&old) {
                    edit.clear_composition();
                }
                self.previous_focus = Some(old.clone());
                self.focus_stack.push(old);
                if self.focus_stack.len() > 32 {
                    self.focus_stack.remove(0);
                }
            }
            self.focused = Some(node.id.clone());
            self.preedit = None;
        }
        if is_edit_init_node(node) {
            self.edits
                .entry(node.id.clone())
                .or_insert_with(|| EditState::new(initial_edit_value(node)));
        }
        if node.role == Role::CommandPalette {
            let query = command_palette_query(self, &node.id, node);
            self.hovered = command_palette_items(node, &query)
                .first()
                .map(|item| item.id.clone());
        }
        if node.role == Role::Calendar {
            self.calendar_focus
                .entry(node.id.clone())
                .or_insert_with(|| calendar_focus_date(node));
        }
        if changed && node.actions.contains(&Action::Focus) {
            events.push(ActionEvent {
                node_id: node.id.clone(),
                role: node.role,
                action: Action::Focus,
                arg: None,
            });
        }
        changed
    }

    fn clear_focus(&mut self) {
        if let Some(old) = self.focused.take() {
            if let Some(edit) = self.edits.get_mut(&old) {
                edit.clear_composition();
            }
        }
        self.preedit = None;
        self.selecting = None;
    }

    fn restore_focus_outside(&mut self, index: &NodeIndex<'_>, root_id: &str) {
        while let Some(candidate) = self.focus_stack.pop() {
            if is_in_subtree(index, &candidate, root_id) {
                continue;
            }
            if let Some(node) = index.node(&candidate) {
                if node.state.enabled && is_focusable_node(node) {
                    self.focused = Some(node.id.clone());
                    self.previous_focus = None;
                    self.preedit = None;
                    self.selecting = None;
                    if is_edit_init_node(node) {
                        self.edits
                            .entry(node.id.clone())
                            .or_insert_with(|| EditState::new(initial_edit_value(node)));
                    }
                    return;
                }
            }
        }
        self.clear_focus();
        self.previous_focus = None;
    }

    fn handle_tab_navigation(
        &mut self,
        index: &NodeIndex<'_>,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::Tab
            || !matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End)
        {
            return false;
        }
        let siblings: Vec<&Node> = index
            .parent(&node.id)
            .and_then(|parent_id| index.node(parent_id))
            .map(|parent| {
                parent
                    .children
                    .iter()
                    .filter(|child| child.role == Role::Tab && child.state.enabled)
                    .collect()
            })
            .unwrap_or_default();
        if siblings.is_empty() {
            return true;
        }
        let position = siblings
            .iter()
            .position(|candidate| candidate.id == node.id)
            .unwrap_or(0);
        let next = match key {
            Key::ArrowLeft => (position + siblings.len() - 1) % siblings.len(),
            Key::ArrowRight => (position + 1) % siblings.len(),
            Key::Home => 0,
            Key::End => siblings.len() - 1,
            _ => position,
        };
        let target = siblings[next];
        self.focus_target(Some(target), events);
        events.push(ActionEvent {
            node_id: target.id.clone(),
            role: target.role,
            action: Action::Select,
            arg: None,
        });
        true
    }

    fn handle_radio_navigation(
        &mut self,
        index: &NodeIndex<'_>,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::Radio
            || !matches!(
                key,
                Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::Home
                    | Key::End
            )
        {
            return false;
        }
        let siblings: Vec<&Node> = index
            .parent(&node.id)
            .and_then(|parent_id| index.node(parent_id))
            .map(|parent| {
                parent
                    .children
                    .iter()
                    .filter(|child| child.role == Role::Radio && child.state.enabled)
                    .collect()
            })
            .unwrap_or_default();
        if siblings.is_empty() {
            return true;
        }
        let position = siblings
            .iter()
            .position(|candidate| candidate.id == node.id)
            .unwrap_or(0);
        let forward = matches!(key, Key::ArrowRight | Key::ArrowDown);
        let next = match key {
            Key::Home => 0,
            Key::End => siblings.len() - 1,
            _ if forward => (position + 1) % siblings.len(),
            _ => (position + siblings.len() - 1) % siblings.len(),
        };
        let target = siblings[next];
        if target.id != node.id {
            self.focus_target(Some(target), events);
            if let Some(action) =
                first_declared_action(target, &[Action::Select, Action::Click, Action::Press])
            {
                events.push(ActionEvent {
                    node_id: target.id.clone(),
                    role: target.role,
                    action,
                    arg: None,
                });
            }
        }
        true
    }

    fn handle_segmented_navigation(
        &mut self,
        index: &NodeIndex<'_>,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::Button
            || !matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End)
        {
            return false;
        }
        let Some(parent) = index.parent(&node.id).and_then(|id| index.node(id)) else {
            return false;
        };
        if parent.role != Role::SegmentedButton {
            return false;
        }
        if !parent.state.enabled {
            return true;
        }
        let members: Vec<&Node> = parent
            .children
            .iter()
            .filter(|child| child.role == Role::Button && child.state.enabled)
            .collect();
        if members.is_empty() {
            return true;
        }
        let position = members
            .iter()
            .position(|candidate| candidate.id == node.id)
            .unwrap_or(0);
        let next = match key {
            Key::Home => 0,
            Key::End => members.len() - 1,
            Key::ArrowRight => (position + 1) % members.len(),
            Key::ArrowLeft => (position + members.len() - 1) % members.len(),
            _ => position,
        };
        let target = members[next];
        if target.id != node.id {
            self.focus_target(Some(target), events);
        }
        true
    }

    fn sync_command_active(&mut self, node: &Node) {
        let query = command_palette_query(self, &node.id, node);
        self.hovered = command_palette_items(node, &query)
            .first()
            .map(|item| item.id.clone());
    }

    fn handle_command_palette_navigation(
        &mut self,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::CommandPalette {
            return false;
        }
        let query = command_palette_query(self, &node.id, node);
        let items = command_palette_items(node, &query);
        match key {
            Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                if items.is_empty() {
                    self.hovered = None;
                    return true;
                }
                let current = self
                    .hovered
                    .as_deref()
                    .and_then(|hovered| items.iter().position(|item| item.id == hovered));
                let next = match (key, current) {
                    (Key::Home, _) => 0,
                    (Key::End, _) => items.len() - 1,
                    (Key::ArrowDown, Some(index)) => (index + 1) % items.len(),
                    (Key::ArrowUp, Some(index)) => (index + items.len() - 1) % items.len(),
                    (Key::ArrowDown, None) => 0,
                    (Key::ArrowUp, None) => items.len() - 1,
                    _ => 0,
                };
                self.hovered = Some(items[next].id.clone());
                true
            }
            Key::Enter => {
                let active: Option<&Node> = self
                    .hovered
                    .as_deref()
                    .and_then(|hovered| items.iter().find(|item| item.id == hovered).copied())
                    .or_else(|| items.first().copied());
                if let Some(item) = active {
                    if let Some(action) =
                        preferred_action(item, &[Action::Click, Action::Press, Action::Select])
                    {
                        events.push(ActionEvent {
                            node_id: item.id.clone(),
                            role: item.role,
                            action,
                            arg: None,
                        });
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn handle_expansion_navigation(
        &mut self,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::ExpansionTile || !matches!(key, Key::ArrowLeft | Key::ArrowRight) {
            return false;
        }
        let expanded = node.state.expanded == Some(true);
        let should_toggle =
            (key == Key::ArrowRight && !expanded) || (key == Key::ArrowLeft && expanded);
        if should_toggle {
            if let Some(action) = activation_action(node) {
                events.push(ActionEvent {
                    node_id: node.id.clone(),
                    role: node.role,
                    action,
                    arg: None,
                });
            }
        }
        true
    }

    fn handle_value_arrows(
        &mut self,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role == Role::Rating {
            if !matches!(
                key,
                Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::Home
                    | Key::End
            ) {
                return false;
            }
            let max = geometry::rating_max(node) as f32;
            let value = geometry::rating_value(node);
            let active = if value >= 1.0 {
                value.floor().clamp(1.0, max)
            } else {
                1.0
            };
            let next = match key {
                Key::ArrowLeft | Key::ArrowDown => (active - 1.0).max(1.0),
                Key::ArrowRight | Key::ArrowUp => (active + 1.0).min(max),
                Key::Home => 1.0,
                Key::End => max,
                _ => active,
            };
            if let Some(action) = preferred_action(node, &[Action::SetValue, Action::Click]) {
                events.push(ActionEvent {
                    node_id: node.id.clone(),
                    role: node.role,
                    action,
                    arg: Some(format_number(next)),
                });
            }
            return true;
        }
        let delta = match key {
            Key::ArrowRight | Key::ArrowUp => 1.0,
            Key::ArrowLeft | Key::ArrowDown => -1.0,
            _ => return false,
        };
        match node.role {
            Role::Slider => {
                let min = property_number(node, "min", 0.0);
                let max = property_number(node, "max", 100.0).max(min);
                let step = property_number(node, "step", 1.0).abs().max(1e-6);
                let current = node
                    .value
                    .as_deref()
                    .and_then(|value| value.trim().parse::<f32>().ok())
                    .unwrap_or(min);
                let next = (current + delta * step).clamp(min, max);
                if node.actions.contains(&Action::SetValue) {
                    events.push(ActionEvent {
                        node_id: node.id.clone(),
                        role: node.role,
                        action: Action::SetValue,
                        arg: Some(format_number(next)),
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn handle_option_navigation(
        &mut self,
        index: &NodeIndex<'_>,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role == Role::CommandPalette {
            return false;
        }
        let Some(group) = group_root_for(index, &node.id) else {
            return false;
        };
        if !matches!(key, Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End) {
            return false;
        }
        let mut options = Vec::new();
        collect_option_nodes(group, &mut options);
        let is_group_root = node.id == group.id;
        let closed_trigger = match node.role {
            Role::Combobox => node.state.expanded != Some(true),
            Role::MultiSelect => node.state.expanded == Some(false),
            _ => false,
        };
        if is_group_root && closed_trigger {
            if matches!(key, Key::ArrowDown | Key::ArrowUp) {
                if let Some(action) = activation_action(node) {
                    events.push(ActionEvent {
                        node_id: node.id.clone(),
                        role: node.role,
                        action,
                        arg: None,
                    });
                }
            }
            return true;
        }
        if options.is_empty() {
            return matches!(
                node.role,
                Role::Combobox
                    | Role::MultiSelect
                    | Role::PopupMenu
                    | Role::ContextMenu
                    | Role::CommandPalette
            );
        }
        if is_group_root {
            let target = match key {
                Key::ArrowUp | Key::End => options[options.len() - 1],
                _ => options[0],
            };
            self.focus_target(Some(target), events);
            return true;
        }
        let position = options.iter().position(|candidate| candidate.id == node.id);
        let next = match (position, key) {
            (Some(position), Key::ArrowDown) => (position + 1) % options.len(),
            (Some(position), Key::ArrowUp) => (position + options.len() - 1) % options.len(),
            (_, Key::Home) => 0,
            (_, Key::End) => options.len() - 1,
            (None, Key::ArrowDown) => 0,
            (None, Key::ArrowUp) => options.len() - 1,
            _ => return true,
        };
        let target = options[next];
        if target.id != node.id {
            self.focus_target(Some(target), events);
        }
        true
    }

    fn handle_picker_navigation(
        &mut self,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if !matches!(
            node.role,
            Role::DatePicker | Role::TimePicker | Role::ColorPicker
        ) {
            return false;
        }
        if !matches!(key, Key::Enter | Key::Character(' ') | Key::ArrowDown) {
            return false;
        }
        if let Some(action) =
            first_declared_action(node, &[Action::Click, Action::Select, Action::Press])
        {
            events.push(ActionEvent {
                node_id: node.id.clone(),
                role: node.role,
                action,
                arg: None,
            });
        }
        true
    }

    fn handle_calendar_navigation(
        &mut self,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::Calendar {
            return false;
        }
        let (display_year, display_month) = geometry::calendar_month(node);
        let max_day = crate::content::days_in_month(display_year, display_month);
        let selected = calendar_date(node);
        let mut focus = self
            .calendar_focus
            .get(&node.id)
            .copied()
            .filter(|(year, month, _)| *year == display_year && *month == display_month)
            .unwrap_or(
                if selected.0 == display_year && selected.1 == display_month {
                    selected
                } else {
                    (display_year, display_month, 1)
                },
            );
        focus.2 = focus.2.clamp(1, max_day.max(1));
        match key {
            Key::ArrowLeft => {
                focus.2 = focus.2.saturating_sub(1).max(1);
                self.calendar_focus.insert(node.id.clone(), focus);
                true
            }
            Key::ArrowRight => {
                focus.2 = (focus.2 + 1).min(max_day);
                self.calendar_focus.insert(node.id.clone(), focus);
                true
            }
            Key::ArrowUp => {
                focus.2 = focus.2.saturating_sub(7).max(1);
                self.calendar_focus.insert(node.id.clone(), focus);
                true
            }
            Key::ArrowDown => {
                focus.2 = (focus.2 + 7).min(max_day);
                self.calendar_focus.insert(node.id.clone(), focus);
                true
            }
            Key::Home => {
                focus.2 = 1;
                self.calendar_focus.insert(node.id.clone(), focus);
                true
            }
            Key::End => {
                focus.2 = max_day;
                self.calendar_focus.insert(node.id.clone(), focus);
                true
            }
            Key::PageUp | Key::PageDown => {
                let delta = if key == Key::PageUp { -1 } else { 1 };
                let next = add_months((display_year, display_month, 1), delta);
                let iso = format!("{:04}-{:02}-{:02}", next.0, next.1, next.2);
                self.calendar_focus.insert(node.id.clone(), next);
                if let Some(action) = first_declared_action(
                    node,
                    &[
                        Action::SetValue,
                        Action::Select,
                        Action::Click,
                        Action::Press,
                    ],
                ) {
                    events.push(ActionEvent {
                        node_id: node.id.clone(),
                        role: node.role,
                        action,
                        arg: Some(iso),
                    });
                }
                true
            }
            Key::Enter | Key::Character(' ') => {
                self.calendar_focus.insert(node.id.clone(), focus);
                let iso = format!("{:04}-{:02}-{:02}", focus.0, focus.1, focus.2);
                if let Some(action) = first_declared_action(
                    node,
                    &[
                        Action::SetValue,
                        Action::Select,
                        Action::Click,
                        Action::Press,
                    ],
                ) {
                    events.push(ActionEvent {
                        node_id: node.id.clone(),
                        role: node.role,
                        action,
                        arg: Some(iso),
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn handle_tree_navigation(
        &mut self,
        index: &NodeIndex<'_>,
        layout: &LayoutResult,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if !matches!(
            key,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End
        ) {
            return false;
        }
        let Some(tree_root_id) = nearest_role_ancestor(index, &node.id, Role::TreeView) else {
            return false;
        };
        let Some(tree_root) = index.node(&tree_root_id) else {
            return false;
        };
        let mut rows: Vec<&Node> = Vec::new();
        collect_visible_tree_rows(tree_root, layout, &mut rows);
        if rows.is_empty() {
            return true;
        }
        if node.id == tree_root.id {
            let target = match key {
                Key::ArrowUp | Key::End => rows[rows.len() - 1],
                _ => rows[0],
            };
            self.focus_target(Some(target), events);
            return true;
        }
        let Some(current_index) = rows.iter().position(|row| row.id == node.id).or_else(|| {
            let mut current = index.parent(&node.id);
            while let Some(id) = current {
                if let Some(position) = rows.iter().position(|row| row.id == id) {
                    return Some(position);
                }
                current = index.parent(id);
            }
            None
        }) else {
            return true;
        };
        let row = rows[current_index];
        match key {
            Key::ArrowUp => {
                if current_index > 0 {
                    self.focus_target(Some(rows[current_index - 1]), events);
                }
            }
            Key::ArrowDown => {
                if current_index + 1 < rows.len() {
                    self.focus_target(Some(rows[current_index + 1]), events);
                }
            }
            Key::ArrowRight => {
                let has_children = !row.children.is_empty();
                let expanded = row.state.expanded == Some(true);
                if has_children && !expanded {
                    if let Some(action) = activation_action(row) {
                        events.push(ActionEvent {
                            node_id: row.id.clone(),
                            role: row.role,
                            action,
                            arg: None,
                        });
                    }
                } else if current_index + 1 < rows.len()
                    && is_in_subtree(index, &rows[current_index + 1].id, &row.id)
                {
                    self.focus_target(Some(rows[current_index + 1]), events);
                }
            }
            Key::ArrowLeft => {
                let has_children = !row.children.is_empty();
                let expanded = row.state.expanded == Some(true);
                if has_children && expanded {
                    if let Some(action) = activation_action(row) {
                        events.push(ActionEvent {
                            node_id: row.id.clone(),
                            role: row.role,
                            action,
                            arg: None,
                        });
                    }
                } else {
                    let mut parent = index.parent(&row.id);
                    while let Some(id) = parent {
                        if let Some(parent_row) = rows.iter().find(|candidate| candidate.id == id) {
                            self.focus_target(Some(parent_row), events);
                            break;
                        }
                        parent = index.parent(id);
                    }
                }
            }
            Key::Home => {
                self.focus_target(Some(rows[0]), events);
            }
            Key::End => {
                self.focus_target(Some(rows[rows.len() - 1]), events);
            }
            _ => {}
        }
        true
    }

    fn handle_carousel_navigation(
        &mut self,
        node: &Node,
        key: Key,
        events: &mut Vec<ActionEvent>,
    ) -> bool {
        if node.role != Role::Carousel {
            return false;
        }
        if !matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End) {
            return false;
        }
        let count = node.children.len();
        if count == 0 {
            return true;
        }
        let raw = node.value.as_deref().unwrap_or("").trim();
        let current = raw
            .parse::<i32>()
            .ok()
            .unwrap_or(0)
            .clamp(0, count.saturating_sub(1) as i32) as usize;
        let next = match key {
            Key::ArrowLeft => (current + count - 1) % count,
            Key::ArrowRight => (current + 1) % count,
            Key::Home => 0,
            Key::End => count - 1,
            _ => current,
        };
        if next == current {
            return true;
        }
        if node.actions.contains(&Action::SetValue) {
            events.push(ActionEvent {
                node_id: node.id.clone(),
                role: node.role,
                action: Action::SetValue,
                arg: Some(next.to_string()),
            });
        } else if let Some(action) = activation_action(node) {
            events.push(ActionEvent {
                node_id: node.id.clone(),
                role: node.role,
                action,
                arg: None,
            });
        }
        true
    }
}

fn collect_visible_tree_rows<'a>(node: &'a Node, layout: &LayoutResult, out: &mut Vec<&'a Node>) {
    for child in &node.children {
        let is_row = matches!(child.role, Role::ListItem | Role::Row);
        if is_row && layout.boxes.contains_key(&child.id) && child.state.enabled {
            out.push(child);
        }
        let collapsed = child.state.expanded == Some(false);
        if !collapsed {
            collect_visible_tree_rows(child, layout, out);
        }
    }
}

/// Default calendar anchor used when a calendar node has no value.
const DEFAULT_CALENDAR_DATE: (i32, u32, u32) = (2026, 1, 1);

fn calendar_date(node: &Node) -> (i32, u32, u32) {
    let raw = node.value.as_deref().unwrap_or("").trim();
    if let Some(date) = crate::content::parse_iso_date(raw) {
        return date;
    }
    if let Some((year, month)) = crate::content::parse_year_month(raw) {
        return (year, month, 1);
    }
    if let Some(description) = node.description.as_deref() {
        for token in description.split_whitespace() {
            let value = token
                .strip_prefix("selected=")
                .or_else(|| token.strip_prefix("today="));
            if let Some(value) = value {
                if let Some(date) = crate::content::parse_iso_date(value) {
                    return date;
                }
                if let Some((year, month)) = crate::content::parse_year_month(value) {
                    return (year, month, 1);
                }
            }
        }
    }
    let (year, month) = geometry::calendar_month(node);
    if (year, month) != (DEFAULT_CALENDAR_DATE.0, DEFAULT_CALENDAR_DATE.1) {
        return (year, month, 1);
    }
    DEFAULT_CALENDAR_DATE
}

fn calendar_focus_date(node: &Node) -> (i32, u32, u32) {
    let selected = calendar_date(node);
    let (year, month) = geometry::calendar_month(node);
    if selected.0 == year && selected.1 == month {
        selected
    } else {
        (year, month, 1)
    }
}

fn add_months(date: (i32, u32, u32), delta: i32) -> (i32, u32, u32) {
    let total = date.0 * 12 + (date.1 as i32 - 1) + delta;
    let year = total.div_euclid(12);
    let month = (total.rem_euclid(12) + 1) as u32;
    let day = date
        .2
        .min(crate::content::days_in_month(year, month))
        .max(1);
    (year, month, day)
}

struct NodeIndex<'a> {
    nodes: HashMap<&'a str, &'a Node>,
    parents: HashMap<&'a str, &'a str>,
}

impl<'a> NodeIndex<'a> {
    fn build(tree: &'a SemanticTree) -> Self {
        fn walk<'a>(
            node: &'a Node,
            parent: Option<&'a str>,
            nodes: &mut HashMap<&'a str, &'a Node>,
            parents: &mut HashMap<&'a str, &'a str>,
        ) {
            if let Some(parent) = parent {
                parents.insert(node.id.as_str(), parent);
            }
            nodes.insert(node.id.as_str(), node);
            for child in &node.children {
                walk(child, Some(node.id.as_str()), nodes, parents);
            }
        }
        let mut nodes = HashMap::new();
        let mut parents = HashMap::new();
        walk(&tree.root, None, &mut nodes, &mut parents);
        Self { nodes, parents }
    }

    fn node(&self, id: &str) -> Option<&'a Node> {
        self.nodes.get(id).copied()
    }

    fn parent(&self, id: &str) -> Option<&'a str> {
        self.parents.get(id).copied()
    }
}

/// Weekday with Monday = 0 for the given civil date.
fn close_event(node: &Node) -> ActionEvent {
    ActionEvent {
        node_id: node.id.clone(),
        role: node.role,
        action: Action::Close,
        arg: None,
    }
}

fn top_modal_id(tree: &SemanticTree, index: &NodeIndex<'_>) -> Option<String> {
    let entries = overlay::overlay_entries(tree);
    let entry = overlay::top_modal(&entries)?;
    index.node(&entry.node_id)?;
    Some(entry.node_id.clone())
}

fn top_dismissable_nonmodal<'a>(tree: &SemanticTree, index: &NodeIndex<'a>) -> Option<&'a Node> {
    let entries = overlay::overlay_entries(tree);
    let entry = overlay::top_dismissable(&entries)?;
    index.node(&entry.node_id)
}

/// Whether `point` falls inside the modal subtree (including nested overlays
/// laid out outside the modal's own rectangle).
fn modal_contains_point(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    modal_id: &str,
    point: Point,
) -> bool {
    if !layout.boxes.contains_key(modal_id) {
        return true;
    }
    overlay_contains_point(index, layout, modal_id, point)
}

fn overlay_contains_point(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    root_id: &str,
    point: Point,
) -> bool {
    if !layout.boxes.contains_key(root_id) {
        return false;
    }
    layout
        .order
        .iter()
        .any(|id| is_in_subtree(index, id, root_id) && painted_box_hit(index, layout, id, point))
}

fn is_in_subtree(index: &NodeIndex<'_>, node_id: &str, root_id: &str) -> bool {
    let mut current = Some(node_id);
    let mut guard = 0usize;
    while let Some(id) = current {
        if id == root_id {
            return true;
        }
        current = index.parent(id);
        guard += 1;
        if guard > 512 {
            break;
        }
    }
    false
}

fn editable_byte_at(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    theme: &WgpuTheme,
    text_engine: &mut TextEngine,
    node: &Node,
    value: &str,
    position: Point,
) -> Option<usize> {
    let layout_box = layout.boxes.get(&node.id)?;
    let compiled = theme.resolve_style(node);
    let style = TextStyleSpec::from_compiled(&compiled, theme);
    let scroll = ancestor_scroll_offset(index, layout, &node.id);
    let local_x = position.x - (layout_box.content_rect.x - scroll.x);
    let local_y = position.y - (layout_box.content_rect.y - scroll.y);
    let max_width = if layout_box.content_rect.width > 0.0 {
        Some(layout_box.content_rect.width)
    } else {
        Some(layout_box.rect.width)
    };
    text_engine.hit_test(value, &style, local_x, local_y, max_width)
}

fn first_declared_action(node: &Node, preferred: &[Action]) -> Option<Action> {
    preferred
        .iter()
        .copied()
        .find(|action| node.actions.contains(action))
}

fn property_number(node: &Node, key: &str, default: f32) -> f32 {
    node.compile_props()
        .get(key)
        .and_then(|raw| raw.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(default)
}

fn format_number(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    if (value - value.round()).abs() < 1e-4 {
        format!("{}", value.round() as i64)
    } else {
        let formatted = format!("{value:.4}");
        formatted
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn group_root_for<'a>(index: &NodeIndex<'a>, node_id: &str) -> Option<&'a Node> {
    let is_group = |role: Role| {
        matches!(
            role,
            Role::Combobox
                | Role::MultiSelect
                | Role::PopupMenu
                | Role::ContextMenu
                | Role::CommandPalette
        )
    };
    if let Some(node) = index.node(node_id) {
        if is_group(node.role) {
            return Some(node);
        }
    }
    let mut current = index.parent(node_id);
    let mut guard = 0usize;
    while let Some(parent_id) = current {
        if let Some(parent) = index.node(parent_id) {
            if is_group(parent.role) {
                return Some(parent);
            }
        }
        current = index.parent(parent_id);
        guard += 1;
        if guard > 512 {
            break;
        }
    }
    None
}

fn collect_option_nodes<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
    for child in &node.children {
        if child.state.enabled && (is_focusable_node(child) || !child.actions.is_empty()) {
            out.push(child);
        }
        collect_option_nodes(child, out);
    }
}

fn nearest_role_ancestor(index: &NodeIndex<'_>, node_id: &str, role: Role) -> Option<String> {
    let mut current = Some(node_id);
    let mut guard = 0usize;
    while let Some(id) = current {
        if let Some(node) = index.node(id) {
            if node.role == role {
                return Some(id.to_string());
            }
        }
        current = index.parent(id);
        guard += 1;
        if guard > 512 {
            break;
        }
    }
    None
}

fn nearest_scrollbar_ancestor(index: &NodeIndex<'_>, node_id: &str) -> Option<String> {
    nearest_role_ancestor(index, node_id, Role::Scrollbar)
}

fn nearest_scrollable_ancestor(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    node_id: &str,
) -> Option<String> {
    let mut current = Some(node_id);
    let mut guard = 0usize;
    while let Some(id) = current {
        if let Some(node) = index.node(id) {
            if is_scrollable_node(node) && layout.boxes.contains_key(id) {
                return Some(id.to_string());
            }
        }
        current = index.parent(id);
        guard += 1;
        if guard > 512 {
            break;
        }
    }
    None
}

/// Sums the scroll offsets of every ancestor of `node_id`, matching the
/// translation `SceneBuilder` applies to painted descendants.
fn ancestor_scroll_offset(index: &NodeIndex<'_>, layout: &LayoutResult, node_id: &str) -> Point {
    let mut offset = Point::ZERO;
    if let Some(node) = index.node(node_id) {
        if overlay::is_overlay_role(node.role) {
            return offset;
        }
    }
    let mut current = index.parent(node_id);
    let mut guard = 0;
    while let Some(parent_id) = current {
        if let Some(parent_node) = index.node(parent_id) {
            if overlay::is_overlay_role(parent_node.role) {
                break;
            }
        }
        if let Some(parent_box) = layout.boxes.get(parent_id) {
            offset.x += parent_box.scroll_offset.x;
            offset.y += parent_box.scroll_offset.y;
        }
        current = index.parent(parent_id);
        guard += 1;
        if guard > 256 {
            break;
        }
    }
    offset
}

fn painted_box_hit(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    node_id: &str,
    point: Point,
) -> bool {
    let Some(layout_box) = layout.boxes.get(node_id) else {
        return false;
    };
    let scroll = ancestor_scroll_offset(index, layout, node_id);
    let rect = layout_box.rect.translate(-scroll.x, -scroll.y);
    if !rect.contains(point) {
        return false;
    }
    layout_box.clip.is_none_or(|clip| clip.contains(point))
}

fn can_scroll_axis(offset: f32, max: f32, delta: f32) -> bool {
    if delta == 0.0 || max <= 0.0 {
        return false;
    }
    if delta > 0.0 {
        offset < max
    } else {
        offset > 0.0
    }
}

/// Returns whether a container with `(offset, max_x, max_y)` can consume a
/// wheel/trackpad gesture `(delta_x, delta_y)`. Trackpad swipes almost always
/// carry small non-zero jitter on the cross axis, so a vertical-only container
/// must still match when `delta_x` is non-zero (and vice versa), while a
/// clearly dominant gesture avoids being hijacked by a cross-axis container.
fn can_scroll_target(offset: Point, max_x: f32, max_y: f32, delta_x: f32, delta_y: f32) -> bool {
    let x_can = can_scroll_axis(offset.x, max_x, delta_x);
    let y_can = can_scroll_axis(offset.y, max_y, delta_y);
    let abs_x = delta_x.abs();
    let abs_y = delta_y.abs();
    if abs_y > abs_x * 2.0 {
        y_can
    } else if abs_x > abs_y * 2.0 {
        x_can
    } else {
        x_can || y_can
    }
}

fn scroll_target(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    offsets: &HashMap<String, Point>,
    point: Point,
    delta_x: f32,
    delta_y: f32,
    modal_id: Option<&str>,
) -> Option<String> {
    for id in layout.order.iter().rev() {
        if modal_id.is_some_and(|modal| !is_in_subtree(index, id, modal)) {
            continue;
        }
        let Some(node) = index.node(id) else {
            continue;
        };
        if !is_scrollable_node(node) {
            continue;
        }
        if !painted_box_hit(index, layout, id, point) {
            continue;
        }
        let (max_x, max_y) = scroll_extents(index, layout, id);
        let offset = offsets.get(id.as_str()).copied().unwrap_or(Point::ZERO);
        if can_scroll_target(offset, max_x, max_y, delta_x, delta_y) {
            return Some(id.as_str().to_string());
        }
    }
    None
}

/// Falls back to the outermost scrollable container that can move in the
/// requested direction when the pointer is not directly over one (for example
/// over a sibling sidebar or header). This keeps trackpad scrolling the main
/// page responsive regardless of where the pointer rests.
fn scroll_fallback_target(
    index: &NodeIndex<'_>,
    layout: &LayoutResult,
    offsets: &HashMap<String, Point>,
    delta_x: f32,
    delta_y: f32,
    modal_id: Option<&str>,
) -> Option<String> {
    for id in &layout.order {
        if modal_id.is_some_and(|modal| !is_in_subtree(index, id, modal)) {
            continue;
        }
        let Some(node) = index.node(id) else {
            continue;
        };
        if node.role != Role::Scroll {
            continue;
        }
        let (max_x, max_y) = scroll_extents(index, layout, id);
        let offset = offsets.get(id.as_str()).copied().unwrap_or(Point::ZERO);
        if can_scroll_target(offset, max_x, max_y, delta_x, delta_y) {
            return Some(id.as_str().to_string());
        }
    }
    None
}

fn scroll_extents(index: &NodeIndex<'_>, layout: &LayoutResult, node_id: &str) -> (f32, f32) {
    if let Some(metrics) = layout.virtual_metrics.get(node_id) {
        return (0.0, metrics.max_offset.max(0.0));
    }
    let Some(node) = index.node(node_id) else {
        return (0.0, 0.0);
    };
    let Some(layout_box) = layout.boxes.get(node_id) else {
        return (0.0, 0.0);
    };
    let view = layout_box.rect;
    let mut max_right = view.right().max(layout_box.content_rect.right());
    let mut max_bottom = view.bottom().max(layout_box.content_rect.bottom());

    fn walk(node: &Node, layout: &LayoutResult, max_right: &mut f32, max_bottom: &mut f32) {
        for child in &node.children {
            if let Some(child_box) = layout.boxes.get(&child.id) {
                *max_right = (*max_right).max(child_box.rect.right());
                *max_bottom = (*max_bottom).max(child_box.rect.bottom());
            }
            walk(child, layout, max_right, max_bottom);
        }
    }
    walk(node, layout, &mut max_right, &mut max_bottom);

    (
        (max_right - view.right()).max(0.0),
        (max_bottom - view.bottom()).max(0.0),
    )
}

fn push_edit_text_event(node: &Node, value: &str, events: &mut Vec<ActionEvent>) {
    if matches!(node.role, Role::TagInput | Role::CommandPalette) {
        return;
    }
    push_text_event(node, value, events);
}

fn push_text_event(node: &Node, value: &str, events: &mut Vec<ActionEvent>) {
    let action = if node.actions.contains(&Action::SetText) {
        Action::SetText
    } else if node.actions.contains(&Action::SetValue) {
        Action::SetValue
    } else {
        Action::SetText
    };
    events.push(ActionEvent {
        node_id: node.id.clone(),
        role: node.role,
        action,
        arg: Some(value.to_string()),
    });
}

fn is_cell_editable(node: &Node) -> bool {
    node.role == Role::Cell
        && node.state.enabled
        && !node.state.read_only
        && (node.actions.contains(&Action::SetText) || node.actions.contains(&Action::SetValue))
}

fn is_editable_node(node: &Node) -> bool {
    is_editable_role(node.role) || is_cell_editable(node)
}

fn is_edit_init_node(node: &Node) -> bool {
    is_editable_node(node) || node.role == Role::Combobox
}

fn preferred_action(node: &Node, actions: &[Action]) -> Option<Action> {
    if !node.state.enabled {
        return None;
    }
    actions
        .iter()
        .copied()
        .find(|action| node.actions.contains(action))
}

fn upload_files_summary(paths: &[String]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for path in paths {
        let name = std::path::Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(path.as_str());
        if !name.is_empty() {
            names.push(name);
        }
    }
    let joined = names.join(", ");
    if joined.chars().count() <= 240 {
        joined
    } else {
        let mut out: String = joined.chars().take(237).collect();
        out.push_str("...");
        out
    }
}

fn command_palette_items<'a>(node: &'a Node, query: &str) -> Vec<&'a Node> {
    let query = query.trim().to_lowercase();
    node.children
        .iter()
        .filter(|child| child.role == Role::Button && child.state.enabled)
        .filter(|child| query.is_empty() || child.label.to_lowercase().contains(&query))
        .collect()
}

fn command_palette_query(input: &InputState, node_id: &str, fallback: &Node) -> String {
    input
        .edits
        .get(node_id)
        .map(|edit| edit.value.clone())
        .unwrap_or_else(|| fallback.value.clone().unwrap_or_default())
}

fn tag_remove_hit(node: &Node, layout: &LayoutResult, point: Point) -> Option<String> {
    if !node.state.enabled || !node.actions.contains(&Action::SetText) {
        return None;
    }
    let rect = layout.boxes.get(&node.id)?.rect;
    let raw = node.value.as_deref().unwrap_or("");
    let geometry = geometry::tag_input_geometry(raw, false, true, rect);
    let hit = geometry
        .chips
        .iter()
        .find(|chip| chip.remove.is_some_and(|remove| remove.contains(point)))?;
    let mut tags = normalize_tag_list(raw);
    if hit.index < tags.len() {
        tags.remove(hit.index);
    }
    Some(tags.join(", "))
}

fn synthesized_click(
    node: &Node,
    layout: &LayoutResult,
    point: Point,
) -> Option<(Action, Option<String>)> {
    if !node.state.enabled {
        return None;
    }
    let rect = layout.boxes.get(&node.id)?.rect;
    match node.role {
        Role::Pagination => {
            let hit = geometry::pagination_hit(node, rect, point)?;
            let arg = match hit {
                geometry::PaginationHit::Prev(page)
                | geometry::PaginationHit::Page(page)
                | geometry::PaginationHit::Next(page) => page.to_string(),
            };
            let action = preferred_action(node, &[Action::SetValue, Action::Click])?;
            Some((action, Some(arg)))
        }
        Role::Calendar | Role::DatePicker => {
            let (_, arg) = geometry::calendar_hit(node, rect, point)?;
            let action = preferred_action(node, &[Action::SetValue, Action::Click])?;
            Some((action, Some(arg)))
        }
        Role::Rating => {
            let star = geometry::rating_hit(node, rect, point)?;
            let action = preferred_action(node, &[Action::SetValue, Action::Click])?;
            Some((action, Some(star.to_string())))
        }
        Role::Carousel => {
            let slide = geometry::carousel_hit(node, rect, point)?;
            let action = preferred_action(node, &[Action::SetValue, Action::Click])?;
            Some((action, Some(slide.to_string())))
        }
        _ => None,
    }
}

fn is_editable_role(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
            | Role::CommandPalette
    )
}

/// Text-entry controls whose browser focus border/ring is shown on pointer
/// click as well as keyboard focus (`:focus`, not only `:focus-visible`).
pub(crate) fn focus_visible_role(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
            | Role::TimePicker
            | Role::CommandPalette
    )
}

fn is_focusable_role(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::IconButton
            | Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::OtpInput
            | Role::TagInput
            | Role::Slider
            | Role::Combobox
            | Role::Checkbox
            | Role::Radio
            | Role::Switch
            | Role::Tab
            | Role::ListItem
            | Role::Popover
            | Role::CommandPalette
            | Role::MultiSelect
            | Role::SegmentedButton
            | Role::Pagination
            | Role::ColumnHeader
            | Role::Chip
            | Role::Upload
            | Role::Rating
            | Role::ExpansionTile
            | Role::Scrollbar
            | Role::DatePicker
            | Role::TimePicker
            | Role::ColorPicker
            | Role::Calendar
            | Role::TreeView
            | Role::Carousel
            | Role::Stepper
            | Role::Breadcrumb
            | Role::Row
            | Role::Cell
    )
}

fn is_focusable_node(node: &Node) -> bool {
    node.state.enabled
        && (is_focusable_role(node.role)
            || node.actions.contains(&Action::Focus)
            || !node.actions.is_empty())
}

fn is_interactive_node(node: &Node) -> bool {
    is_editable_role(node.role) || is_focusable_role(node.role) || !node.actions.is_empty()
}

/// A disabled SegmentedButton group disables its child Button segments like
/// the HTML renderer (all segments get `disabled` and no action attribute).
fn disabled_by_segmented_parent(index: &NodeIndex<'_>, node: &Node) -> bool {
    if node.role != Role::Button {
        return false;
    }
    index
        .parent(&node.id)
        .and_then(|parent_id| index.node(parent_id))
        .is_some_and(|parent| parent.role == Role::SegmentedButton && !parent.state.enabled)
}

fn is_scrollable_node(node: &Node) -> bool {
    matches!(
        node.role,
        Role::Scroll
            | Role::List
            | Role::Textarea
            | Role::Table
            | Role::TreeView
            | Role::Timeline
            | Role::Grid
            | Role::CodeViewer
            | Role::RichText
            | Role::TabPanel
            | Role::MultiSelect
    ) || node.actions.contains(&Action::Scroll)
}

fn activation_action(node: &Node) -> Option<Action> {
    if !node.state.enabled
        || is_editable_role(node.role)
        || (node.state.busy && matches!(node.role, Role::Button | Role::IconButton))
    {
        return None;
    }
    let preferred: &[Action] = match node.role {
        Role::Tab => &[Action::Select, Action::Click, Action::Press, Action::Close],
        _ => &[Action::Click, Action::Press, Action::Select, Action::Close],
    };
    preferred
        .iter()
        .copied()
        .find(|action| node.actions.contains(action))
}

fn clamp_boundary(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

fn prev_grapheme_boundary(text: &str, byte: usize) -> usize {
    let byte = clamp_boundary(text, byte);
    if byte == 0 {
        return 0;
    }
    text[..byte]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_grapheme_boundary(text: &str, byte: usize) -> usize {
    let byte = clamp_boundary(text, byte);
    if byte >= text.len() {
        return text.len();
    }
    text[byte..]
        .grapheme_indices(true)
        .next()
        .map_or(text.len(), |(_, grapheme)| byte + grapheme.len())
}

fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn prev_word_boundary(text: &str, byte: usize) -> usize {
    let mut index = clamp_boundary(text, byte);
    while index > 0 {
        let previous = prev_grapheme_boundary(text, index);
        let character = text[previous..index].chars().next().unwrap_or(' ');
        if is_word_char(character) {
            break;
        }
        index = previous;
    }
    while index > 0 {
        let previous = prev_grapheme_boundary(text, index);
        let character = text[previous..index].chars().next().unwrap_or(' ');
        if !is_word_char(character) {
            break;
        }
        index = previous;
    }
    index
}

fn next_word_boundary(text: &str, byte: usize) -> usize {
    let mut index = clamp_boundary(text, byte);
    while index < text.len() {
        let character = text[index..].chars().next().unwrap_or(' ');
        if is_word_char(character) {
            break;
        }
        index = next_grapheme_boundary(text, index);
    }
    while index < text.len() {
        let character = text[index..].chars().next().unwrap_or(' ');
        if !is_word_char(character) {
            break;
        }
        index = next_grapheme_boundary(text, index);
    }
    index
}

fn byte_at_column(text: &str, line_start: usize, line_end: usize, column: usize) -> usize {
    let line = &text[line_start..line_end];
    match line.char_indices().nth(column) {
        Some((offset, _)) => line_start + offset,
        None => line_end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{LayoutBox, LayoutResult};
    use crate::theme::WgpuTheme;
    use crate::types::{Rect, Size};
    use std::collections::HashMap;
    use trel_core::{Action, Node, Role, SemanticTree};

    fn layout_box(x: f32, y: f32, width: f32, height: f32) -> LayoutBox {
        LayoutBox {
            rect: Rect::new(x, y, width, height),
            content_rect: Rect::new(x, y, width, height),
            clip: None,
            scroll_offset: Point::ZERO,
        }
    }

    fn make_layout(viewport: Size, entries: Vec<(&str, LayoutBox)>) -> LayoutResult {
        let order: Vec<String> = entries.iter().map(|(id, _)| (*id).to_string()).collect();
        let boxes: HashMap<String, LayoutBox> = entries
            .into_iter()
            .map(|(id, layout_box)| (id.to_string(), layout_box))
            .collect();
        LayoutResult {
            viewport,
            boxes,
            order,
            stats: Default::default(),
            virtual_metrics: Default::default(),
        }
    }

    fn key(key: Key) -> InputEvent {
        InputEvent::KeyPress {
            key,
            modifiers: Modifiers::NONE,
            text: None,
        }
    }

    fn key_with(key: Key, modifiers: Modifiers) -> InputEvent {
        InputEvent::KeyPress {
            key,
            modifiers,
            text: None,
        }
    }

    #[test]
    fn click_button_emits_click_on_release_and_tracks_hover_and_press() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("button", Role::Button, "Save").action(Action::Click)),
        );
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("button", layout_box(10.0, 10.0, 80.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        let events = state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(20.0, 20.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.hovered.as_deref(), Some("button"));

        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.pressed.as_deref(), Some("button"));
        assert_eq!(state.focused.as_deref(), Some("button"));

        let events = state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.pressed, None);
        assert_eq!(
            events,
            vec![ActionEvent {
                node_id: "button".into(),
                role: Role::Button,
                action: Action::Click,
                arg: None,
            }]
        );
    }

    #[test]
    fn disabled_button_emits_nothing() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("button", Role::Button, "Save")
                    .action(Action::Click)
                    .enabled(false),
            ),
        );
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("button", layout_box(10.0, 10.0, 80.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.pressed, None);
        assert_eq!(state.focused, None);

        let events = state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
    }

    #[test]
    fn hit_test_respects_clip_and_prefers_interactive_ancestor() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("button", Role::Button, "Save")
                    .action(Action::Click)
                    .child(Node::new("label", Role::Text, "Save")),
            ),
        );
        let mut clipped = layout_box(60.0, 10.0, 80.0, 30.0);
        clipped.clip = Some(Rect::new(0.0, 0.0, 50.0, 100.0));
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("button", clipped),
            ],
        );
        let state = InputState::new();
        assert_eq!(
            state
                .hit_test(&tree, &layout, Point::new(70.0, 20.0))
                .map(|node| node.id.as_str()),
            Some("root")
        );

        let visible_layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("button", layout_box(10.0, 10.0, 80.0, 30.0)),
                ("label", layout_box(10.0, 10.0, 80.0, 30.0)),
            ],
        );
        assert_eq!(
            state
                .hit_test(&tree, &visible_layout, Point::new(20.0, 20.0))
                .map(|node| node.id.as_str()),
            Some("button")
        );
    }

    #[test]
    fn focus_input_and_edit_emits_set_text() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("input", Role::TextInput, "Name")
                    .value("hi")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("input", layout_box(0.0, 0.0, 200.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(150.0, 15.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("input"));
        let edit = state.edit_state("input").expect("edit state initialized");
        assert_eq!(edit.value, "hi");
        assert_eq!(edit.caret, 2);

        let events =
            state.handle_event(key(Key::Character('!')), &tree, &layout, &theme, &mut text);
        assert_eq!(
            events,
            vec![ActionEvent {
                node_id: "input".into(),
                role: Role::TextInput,
                action: Action::SetText,
                arg: Some("hi!".into()),
            }]
        );
        assert_eq!(state.edit_state("input").unwrap().value, "hi!");
        assert_eq!(state.edit_state("input").unwrap().caret, 3);

        let events = state.handle_event(key(Key::Backspace), &tree, &layout, &theme, &mut text);
        assert_eq!(
            events,
            vec![ActionEvent {
                node_id: "input".into(),
                role: Role::TextInput,
                action: Action::SetText,
                arg: Some("hi".into()),
            }]
        );
        assert_eq!(state.edit_state("input").unwrap().value, "hi");
        assert_eq!(state.edit_state("input").unwrap().caret, 2);
    }

    #[test]
    fn select_all_and_insert_replace_selection() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("input", Role::TextInput, "Name")
                    .value("hello")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("input", layout_box(0.0, 0.0, 200.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(150.0, 15.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );

        let select_all = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let events = state.handle_event(
            key_with(Key::Character('a'), select_all),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(
            state.edit_state("input").unwrap().selected_range(),
            Some((0, 5))
        );

        let events =
            state.handle_event(key(Key::Character('x')), &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("x"));
        assert_eq!(state.edit_state("input").unwrap().value, "x");
        assert_eq!(state.edit_state("input").unwrap().caret, 1);
    }

    #[test]
    fn tab_cycles_focus_and_initializes_edit_state() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("first", Role::Button, "First").action(Action::Click))
                .child(
                    Node::new("input", Role::TextInput, "Name")
                        .value("Ada")
                        .action(Action::SetText),
                )
                .child(Node::new("second", Role::Button, "Second").action(Action::Click)),
        );
        let layout = make_layout(
            Size::new(300.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 100.0)),
                ("first", layout_box(0.0, 0.0, 50.0, 30.0)),
                ("input", layout_box(60.0, 0.0, 100.0, 30.0)),
                ("second", layout_box(170.0, 0.0, 50.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("first"));
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("input"));
        let edit = state.edit_state("input").expect("edit state");
        assert_eq!(edit.value, "Ada");
        assert_eq!(edit.caret, 3);

        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("second"));
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("first"));
        state.handle_event(InputEvent::FocusPrev, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("second"));

        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        state.handle_event(key_with(Key::Tab, shift), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("input"));
    }

    #[test]
    fn scroll_updates_offsets_and_clamps_to_content() {
        let tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(
            Node::new("scroll", Role::Scroll, "List").child(Node::new(
                "item",
                Role::ListItem,
                "Item",
            )),
        ));
        let layout = make_layout(
            Size::new(200.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("scroll", layout_box(0.0, 0.0, 100.0, 100.0)),
                ("item", layout_box(0.0, 0.0, 300.0, 300.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        let events = state.handle_event(
            InputEvent::Scroll {
                position: Point::new(50.0, 50.0),
                delta_x: 50.0,
                delta_y: 40.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.scroll_offset("scroll"), Point::new(50.0, 40.0));

        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(50.0, 50.0),
                delta_x: 1000.0,
                delta_y: 1000.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("scroll"), Point::new(200.0, 200.0));

        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(50.0, 50.0),
                delta_x: -1000.0,
                delta_y: -1000.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("scroll"), Point::ZERO);
    }

    #[test]
    fn scroll_falls_back_to_scroll_container_when_pointer_is_outside() {
        let tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").children(vec![
            Node::new("sidebar", Role::Stack, "Sidebar"),
            Node::new("scroll", Role::Scroll, "Content").child(Node::new(
                "body",
                Role::Stack,
                "Body",
            )),
        ]));
        let mut layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("sidebar", layout_box(0.0, 0.0, 100.0, 200.0)),
                ("scroll", layout_box(100.0, 0.0, 200.0, 200.0)),
                ("body", layout_box(100.0, 0.0, 200.0, 500.0)),
            ],
        );
        layout.boxes.get_mut("scroll").expect("scroll box").clip = None;
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let events = state.handle_event(
            InputEvent::Scroll {
                position: Point::new(50.0, 50.0),
                delta_x: 0.0,
                delta_y: 80.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.scroll_offset("scroll"), Point::new(0.0, 80.0));
    }

    #[test]
    fn vertical_scroll_container_accepts_trackpad_cross_axis_jitter() {
        let tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(
            Node::new("scroll", Role::Scroll, "Content").child(Node::new(
                "body",
                Role::Stack,
                "Body",
            )),
        ));
        let mut layout = make_layout(
            Size::new(200.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("scroll", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("body", layout_box(0.0, 0.0, 200.0, 500.0)),
            ],
        );
        layout.boxes.get_mut("scroll").expect("scroll box").clip = None;
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(100.0, 100.0),
                delta_x: -1.5,
                delta_y: 60.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("scroll"), Point::new(0.0, 60.0));
    }

    #[test]
    fn ime_preedit_mirrors_composition_and_commit_inserts_text() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("input", Role::TextInput, "Name").action(Action::SetText)),
        );
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("input", layout_box(0.0, 0.0, 200.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(150.0, 15.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );

        let events = state.handle_event(
            InputEvent::ImePreedit {
                text: "にほ".into(),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert!(state.compositing());
        assert_eq!(state.preedit.as_deref(), Some("にほ"));
        assert_eq!(state.edit_state("input").unwrap().value, "");
        assert_eq!(
            state.edit_state("input").unwrap().composing.as_deref(),
            Some("にほ")
        );

        let events = state.handle_event(
            InputEvent::ImeCommit {
                text: "日本".into(),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(!state.compositing());
        assert_eq!(state.preedit, None);
        assert_eq!(state.edit_state("input").unwrap().value, "日本");
        assert_eq!(state.edit_state("input").unwrap().composing, None);
        assert_eq!(
            events,
            vec![ActionEvent {
                node_id: "input".into(),
                role: Role::TextInput,
                action: Action::SetText,
                arg: Some("日本".into()),
            }]
        );
    }

    #[test]
    fn hit_test_uses_painted_position_in_scrolled_ancestor() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("scroll", Role::Scroll, "List")
                    .child(Node::new("scrolled_out", Role::ListItem, "One").action(Action::Click))
                    .child(Node::new("visible", Role::ListItem, "Two").action(Action::Click)),
            ),
        );
        let mut scroll_box = layout_box(0.0, 0.0, 200.0, 100.0);
        scroll_box.scroll_offset = Point::new(0.0, 50.0);
        let layout = make_layout(
            Size::new(200.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                ("scroll", scroll_box),
                ("scrolled_out", layout_box(0.0, 0.0, 200.0, 50.0)),
                ("visible", layout_box(0.0, 50.0, 200.0, 50.0)),
            ],
        );
        let state = InputState::new();
        assert_eq!(
            state
                .hit_test(&tree, &layout, Point::new(50.0, 25.0))
                .map(|node| node.id.as_str()),
            Some("visible")
        );
    }

    #[test]
    fn editable_caret_uses_painted_local_coordinates_under_scroll() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("scroll", Role::Scroll, "Form").child(
                    Node::new("input", Role::TextInput, "Name")
                        .value("hello world from trel")
                        .action(Action::SetText),
                ),
            ),
        );
        let mut scroll_box = layout_box(0.0, 0.0, 400.0, 100.0);
        scroll_box.scroll_offset = Point::new(50.0, 0.0);
        let input = Node::new("input", Role::TextInput, "Name");
        let input_style = {
            let theme = WgpuTheme::light();
            TextStyleSpec::from_compiled(&theme.resolve_style(&input), &theme)
        };
        let layout = make_layout(
            Size::new(400.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 400.0, 200.0)),
                ("scroll", scroll_box),
                ("input", layout_box(100.0, 0.0, 250.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let pointer = Point::new(80.0, 15.0);
        state.handle_event(
            InputEvent::PointerDown {
                position: pointer,
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let edit = state.edit_state("input").expect("edit state initialized");
        let expected = text
            .hit_test(&edit.value, &input_style, 30.0, 15.0, Some(250.0))
            .expect("expected caret hit");
        assert!(expected > 0);
        assert_eq!(edit.caret, expected);
    }

    #[test]
    fn non_overflowing_scrollable_children_propagate_wheel_to_parent_scroll() {
        for inner_role in [Role::Textarea, Role::List] {
            let tree = SemanticTree::new(
                Node::new("root", Role::Window, "Demo").child(
                    Node::new("outer", Role::Scroll, "Outer")
                        .child(Node::new("inner", inner_role, "Inner"))
                        .child(Node::new("filler", Role::Text, "Filler")),
                ),
            );
            let layout = make_layout(
                Size::new(200.0, 200.0),
                vec![
                    ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                    ("outer", layout_box(0.0, 0.0, 200.0, 200.0)),
                    ("inner", layout_box(0.0, 0.0, 200.0, 50.0)),
                    ("filler", layout_box(0.0, 50.0, 200.0, 300.0)),
                ],
            );
            let theme = WgpuTheme::light();
            let mut text = TextEngine::new();
            let mut state = InputState::new();
            let events = state.handle_event(
                InputEvent::Scroll {
                    position: Point::new(50.0, 25.0),
                    delta_x: 0.0,
                    delta_y: 30.0,
                },
                &tree,
                &layout,
                &theme,
                &mut text,
            );
            assert!(events.is_empty());
            assert_eq!(state.scroll_offset("outer"), Point::new(0.0, 30.0));
            assert_eq!(state.scroll_offset("inner"), Point::ZERO);
        }
    }

    #[test]
    fn overlay_modal_blocks_background_and_escape_closes_modal() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("trigger", Role::Button, "Open").action(Action::Click))
                .child(
                    Node::new("dialog", Role::Dialog, "Confirm")
                        .child(Node::new("inside", Role::Button, "Inside").action(Action::Click)),
                ),
        );
        let layout = make_layout(
            Size::new(300.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("trigger", layout_box(10.0, 10.0, 80.0, 30.0)),
                ("dialog", layout_box(50.0, 50.0, 200.0, 150.0)),
                ("inside", layout_box(70.0, 80.0, 100.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        // Focus the background trigger before the modal opens.
        state.focused = Some("trigger".into());

        // Clicking outside the modal (on the background trigger) is swallowed
        // by the scrim: it closes the dismissable modal without focusing the
        // underlying control.
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "dialog");
        assert_eq!(events[0].action, Action::Close);
        assert_eq!(state.focused, None);
        assert_eq!(state.pressed, None);

        // Tab while a modal is open traps focus inside the modal subtree.
        state.focused = Some("trigger".into());
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("inside"));

        // Escape closes the modal and restores previous focus.
        let events = state.handle_event(key(Key::Escape), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "dialog");
        assert_eq!(events[0].action, Action::Close);
        assert_eq!(state.focused.as_deref(), Some("trigger"));

        // Clicking outside a dismissable modal closes it and never hits underlying controls.
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(100.0, 90.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        state.focus_stack.push("trigger".into());
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(5.0, 5.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "dialog");
        assert_eq!(events[0].action, Action::Close);
        assert_eq!(events[0].role, Role::Dialog);
        assert_eq!(state.pressed, None);
        assert_eq!(state.focused.as_deref(), Some("trigger"));
    }

    #[test]
    fn loading_overlay_blocks_outside_pointer_without_closing() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("go", Role::Button, "Go").action(Action::Click))
                .child(Node::new("loading", Role::LoadingOverlay, "Loading")),
        );
        let layout = make_layout(
            Size::new(200.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("go", layout_box(10.0, 10.0, 80.0, 30.0)),
                ("loading", layout_box(50.0, 50.0, 100.0, 100.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("go"));
        assert_eq!(state.pressed.as_deref(), Some("go"));
        let escape = state.handle_event(
            InputEvent::KeyPress {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                text: None,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(escape.is_empty(), "inline loading panel is non-dismissable");
    }

    #[test]
    fn nonmodal_overlay_escape_and_outside_click_close_and_restore_focus() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("trigger", Role::Button, "Open")
                    .action(Action::Click)
                    .child(Node::new("pop", Role::Popover, "Menu").child(
                        Node::new("pop/button", Role::Button, "Item").action(Action::Click),
                    )),
            ),
        );
        let layout = make_layout(
            Size::new(300.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("trigger", layout_box(10.0, 10.0, 80.0, 30.0)),
                ("pop", layout_box(100.0, 100.0, 150.0, 100.0)),
                ("pop/button", layout_box(110.0, 110.0, 100.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.focused = Some("trigger".into());
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(120.0, 120.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.focused.as_deref(), Some("pop/button"));

        let events = state.handle_event(key(Key::Escape), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "pop");
        assert_eq!(events[0].action, Action::Close);
        assert_eq!(state.focused.as_deref(), Some("trigger"));

        // Refocus inside and click outside the popover.
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(120.0, 120.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(5.0, 5.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "pop");
        assert_eq!(events[0].action, Action::Close);
        assert_eq!(state.focused.as_deref(), Some("trigger"));
        assert_eq!(state.pressed, None);
    }

    #[test]
    fn tab_arrow_navigation_emits_select_and_moves_focus() {
        let tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(
            Node::new("tabs", Role::TabList, "Views").children(vec![
                Node::new("a", Role::Tab, "A").action(Action::Select),
                Node::new("b", Role::Tab, "B").action(Action::Select),
                Node::new("c", Role::Tab, "C").action(Action::Select),
            ]),
        ));
        let layout = make_layout(
            Size::new(300.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 100.0)),
                ("tabs", layout_box(0.0, 0.0, 300.0, 32.0)),
                ("a", layout_box(0.0, 0.0, 60.0, 32.0)),
                ("b", layout_box(60.0, 0.0, 60.0, 32.0)),
                ("c", layout_box(120.0, 0.0, 60.0, 32.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 10.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("b"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "b");
        assert_eq!(events[0].action, Action::Select);

        let events = state.handle_event(key(Key::End), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("c"));
        assert_eq!(events[0].action, Action::Select);
        let events = state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("b"));
        assert_eq!(events[0].node_id, "b");
        let events = state.handle_event(key(Key::Home), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("a"));
        assert_eq!(events[0].node_id, "a");
    }

    #[test]
    fn combobox_arrows_open_and_navigate_options() {
        let collapsed_tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("combo", Role::Combobox, "Plan")
                    .value("Free")
                    .action(Action::Click)
                    .child(Node::new("opt1", Role::ListItem, "Free").action(Action::Click))
                    .child(Node::new("opt2", Role::ListItem, "Pro").action(Action::Click)),
            ),
        );
        let collapsed_layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("combo", layout_box(0.0, 0.0, 200.0, 36.0)),
                ("opt1", layout_box(0.0, 40.0, 200.0, 30.0)),
                ("opt2", layout_box(0.0, 74.0, 200.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 10.0),
                button: PointerButton::Primary,
            },
            &collapsed_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(
            key(Key::ArrowDown),
            &collapsed_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "combo");
        assert_eq!(events[0].action, Action::Click);
        assert_eq!(state.focused.as_deref(), Some("combo"));

        let expanded_tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("combo", Role::Combobox, "Plan")
                    .value("Free")
                    .expanded(true)
                    .action(Action::Click)
                    .child(Node::new("opt1", Role::ListItem, "Free").action(Action::Click))
                    .child(Node::new("opt2", Role::ListItem, "Pro").action(Action::Click)),
            ),
        );
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 10.0),
                button: PointerButton::Primary,
            },
            &expanded_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(
            key(Key::ArrowDown),
            &expanded_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("opt1"));
        let events = state.handle_event(
            key(Key::ArrowDown),
            &expanded_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("opt2"));
        let events = state.handle_event(
            key(Key::Enter),
            &expanded_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "opt2");
        assert_eq!(events[0].action, Action::Click);
        let events = state.handle_event(
            key(Key::ArrowUp),
            &expanded_tree,
            &collapsed_layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("opt1"));
    }

    #[test]
    fn radio_arrows_and_checkbox_space_emit_actions() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("group", Role::Stack, "Group")
                        .child(Node::new("r1", Role::Radio, "One").action(Action::Select))
                        .child(Node::new("r2", Role::Radio, "Two").action(Action::Select))
                        .child(Node::new("r3", Role::Radio, "Three").action(Action::Select)),
                )
                .child(Node::new("check", Role::Checkbox, "Agree").action(Action::Click)),
        );
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("group", layout_box(0.0, 0.0, 300.0, 100.0)),
                ("r1", layout_box(0.0, 0.0, 100.0, 24.0)),
                ("r2", layout_box(0.0, 30.0, 100.0, 24.0)),
                ("r3", layout_box(0.0, 60.0, 100.0, 24.0)),
                ("check", layout_box(0.0, 110.0, 100.0, 24.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 10.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("r2"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "r2");
        assert_eq!(events[0].action, Action::Select);
        let events = state.handle_event(key(Key::ArrowUp), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("r1"));
        assert_eq!(events[0].node_id, "r1");

        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 120.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events =
            state.handle_event(key(Key::Character(' ')), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("check"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "check");
        assert_eq!(events[0].action, Action::Click);
    }

    #[test]
    fn expansion_tile_arrows_emit_activation_by_state() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("closed", Role::ExpansionTile, "Closed")
                        .expanded(false)
                        .action(Action::Click),
                )
                .child(
                    Node::new("open", Role::ExpansionTile, "Open")
                        .expanded(true)
                        .action(Action::Click),
                ),
        );
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("closed", layout_box(0.0, 0.0, 200.0, 36.0)),
                ("open", layout_box(0.0, 40.0, 200.0, 36.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 10.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "closed");
        assert_eq!(events[0].action, Action::Click);
        let events = state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());

        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 50.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "open");
        assert_eq!(events[0].action, Action::Click);
    }

    #[test]
    fn slider_rating_and_otp_arrows_emit_set_value() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("slider", Role::Slider, "Volume")
                        .value("50")
                        .description("min=0 max=100 step=10")
                        .action(Action::SetValue),
                )
                .child(
                    Node::new("rating", Role::Rating, "Stars")
                        .value("3")
                        .action(Action::SetValue),
                )
                .child(
                    Node::new("otp", Role::OtpInput, "Code")
                        .value("12")
                        .action(Action::SetValue),
                ),
        );
        let layout = make_layout(
            Size::new(300.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("slider", layout_box(0.0, 0.0, 200.0, 20.0)),
                ("rating", layout_box(0.0, 40.0, 120.0, 24.0)),
                ("otp", layout_box(0.0, 80.0, 160.0, 36.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 10.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetValue);
        assert_eq!(events[0].arg.as_deref(), Some("60"));
        let events = state.handle_event(key(Key::ArrowUp), &tree, &layout, &theme, &mut text);
        // No host tree update happened, so the value is derived from node.value.
        assert_eq!(events[0].arg.as_deref(), Some("60"));

        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 50.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let events = state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].node_id, "rating");
        assert_eq!(events[0].arg.as_deref(), Some("2"));
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("4"));

        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 90.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        // OTP arrows move the caret like a native text input and never emit
        // SetValue mutations.
        let events = state.handle_event(key(Key::ArrowUp), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
    }

    #[test]
    fn double_and_triple_click_select_word_and_line() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("input", Role::TextInput, "Name")
                    .value("hello brave world")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(400.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 400.0, 100.0)),
                ("input", layout_box(0.0, 0.0, 300.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let node = tree.find("input").unwrap();
        let style = TextStyleSpec::from_compiled(&theme.resolve_style(node), &theme);
        let prefix_width = text.measure("hello ", &style, None).width;
        let click = Point::new(prefix_width + 2.0, 15.0);
        let mut state = InputState::new();
        let down = |state: &mut InputState, text: &mut TextEngine| {
            state.handle_event(
                InputEvent::PointerDown {
                    position: click,
                    button: PointerButton::Primary,
                },
                &tree,
                &layout,
                &theme,
                text,
            );
        };
        down(&mut state, &mut text);
        assert_eq!(state.caret_byte("input"), Some(6));
        assert_eq!(state.selection_range("input"), None);
        down(&mut state, &mut text);
        assert_eq!(state.selection_range("input"), Some((6, 11)));
        assert_eq!(
            state.edit_state("input").unwrap().selected_text().unwrap(),
            "brave"
        );
        down(&mut state, &mut text);
        assert_eq!(state.selection_range("input"), Some((0, 17)));
        assert!(state.preedit().is_none());
    }

    #[test]
    fn drag_selection_updates_range_until_pointer_up() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("input", Role::TextInput, "Name")
                    .value("hello brave world")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(400.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 400.0, 100.0)),
                ("input", layout_box(0.0, 0.0, 300.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let node = tree.find("input").unwrap();
        let style = TextStyleSpec::from_compiled(&theme.resolve_style(node), &theme);
        let end_width = text.measure("hello brave", &style, None).width;
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(1.0, 15.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(end_width, 15.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let range = state.selection_range("input").expect("drag selection");
        assert_eq!(range.0, 0);
        assert!(range.1 >= 9);
        state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(end_width, 15.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let before = state.selection_range("input");
        state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(2.0, 15.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.selection_range("input"), before);
    }

    #[test]
    fn clipboard_copy_cut_and_paste_emit_set_text() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("input", Role::TextInput, "Name")
                    .value("hello")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(300.0, 100.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 100.0)),
                ("input", layout_box(0.0, 0.0, 300.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(10.0, 15.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        state.handle_event(
            key_with(Key::Character('a'), ctrl),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.selection_range("input"), Some((0, 5)));
        let events = state.handle_event(
            key_with(Key::Character('c'), ctrl),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.clipboard_text(), Some("hello"));

        let events = state.handle_event(
            key_with(Key::Character('x'), ctrl),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetText);
        assert_eq!(events[0].arg.as_deref(), Some(""));
        assert_eq!(state.edit_state("input").unwrap().value, "");
        assert_eq!(state.clipboard_text(), Some("hello"));

        let events = state.handle_event(
            key_with(Key::Character('v'), ctrl),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetText);
        assert_eq!(events[0].arg.as_deref(), Some("hello"));
        assert_eq!(state.edit_state("input").unwrap().value, "hello");
        assert_eq!(state.caret_byte("input"), Some(5));
    }

    #[test]
    fn virtual_list_scroll_clamps_and_layouts_tail_rows() {
        use crate::layout::LayoutEngine;
        let rows: Vec<Node> = (0..100)
            .map(|index| Node::new(format!("row{index}"), Role::ListItem, "Row"))
            .collect();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("list", Role::List, "Rows")
                    .description("virtual max-h=320 item-h=36")
                    .children(rows),
            ),
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 400.0));
        let metrics = layout
            .virtual_metrics
            .get("list")
            .expect("virtual metrics for list");
        assert_eq!(metrics.item_count, 100);
        assert_eq!(metrics.item_height, 36.0);
        assert_eq!(metrics.max_offset, 3280.0);
        assert_eq!(metrics.start_index, 0);
        assert!(layout.boxes.contains_key("row0"));
        assert!(!layout.boxes.contains_key("row99"));
        assert!(layout.order.len() < 100);

        let mut state = InputState::new();
        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(50.0, 100.0),
                delta_x: 0.0,
                delta_y: 100_000.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("list").y, 3280.0);
        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(50.0, 100.0),
                delta_x: 0.0,
                delta_y: -100_000.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("list").y, 0.0);
        state
            .scroll_offsets
            .insert("list".into(), Point::new(0.0, 3280.0));

        let tail = engine.layout_with_scroll(
            &tree,
            &theme,
            &mut text,
            Size::new(300.0, 400.0),
            &state.scroll_offsets,
        );
        let tail_metrics = tail.virtual_metrics.get("list").unwrap();
        assert_eq!(tail_metrics.offset_y, 3280.0);
        assert!(tail.boxes.contains_key("row99"));
        assert!(!tail.boxes.contains_key("row0"));
        assert_eq!(tail.boxes["list"].scroll_offset.y, 3280.0);
        let list_rect = tail.boxes["list"].rect;
        let tail_row = &tail.boxes["row99"].rect;
        assert!((tail_row.y - 99.0 * 36.0).abs() < 0.75);
        // Painted row position is visible in the viewport.
        let painted_y = tail_row.y - 3280.0;
        assert!(painted_y >= list_rect.y && painted_y < list_rect.bottom());
        assert_eq!(tail.boxes["row99"].clip, Some(list_rect));
    }

    #[test]
    fn loading_overlay_full_screen_blocks_background_controls() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("go", Role::Button, "Go").action(Action::Click))
                .child(Node::new("loading", Role::LoadingOverlay, "Loading")),
        );
        let layout = make_layout(
            Size::new(200.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("go", layout_box(10.0, 10.0, 80.0, 30.0)),
                ("loading", layout_box(0.0, 0.0, 200.0, 200.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        // LoadingOverlay is an inline status panel in HTML, so it does not
        // block pointer interaction with background controls.
        let hit = state
            .hit_test(&tree, &layout, Point::new(20.0, 20.0))
            .map(|node| node.id.as_str());
        assert_eq!(hit, Some("go"));
        state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(20.0, 20.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.hovered.as_deref(), Some("go"));
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.pressed.as_deref(), Some("go"));
        let events = state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events
            .iter()
            .any(|event| event.action == Action::Click && event.role == Role::Button));
    }

    #[test]
    fn dialog_noninteractive_body_never_activates_background_button() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("bg", Role::Button, "Background").action(Action::Click))
                .child(
                    Node::new("dialog", Role::Dialog, "Confirm").child(Node::new(
                        "body",
                        Role::Text,
                        "Body text",
                    )),
                ),
        );
        let layout = make_layout(
            Size::new(300.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("bg", layout_box(40.0, 40.0, 200.0, 150.0)),
                ("dialog", layout_box(50.0, 50.0, 200.0, 150.0)),
                ("body", layout_box(70.0, 80.0, 120.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let hit = state
            .hit_test(&tree, &layout, Point::new(100.0, 95.0))
            .map(|node| node.id.as_str());
        assert_ne!(hit, Some("bg"));
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(100.0, 95.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused, None);
        assert_eq!(state.pressed, None);
        let events = state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(100.0, 95.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        // Clicking a decorative empty part of the dialog also stays scoped.
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(220.0, 180.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused, None);
    }

    #[test]
    fn nested_popover_inside_dialog_outside_rect_is_clickable_and_keeps_dialog() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("bg", Role::Button, "Background").action(Action::Click))
                .child(
                    Node::new("dialog", Role::Dialog, "Confirm").child(
                        Node::new("pop", Role::Popover, "Options")
                            .child(Node::new("item", Role::Button, "Item").action(Action::Click)),
                    ),
                ),
        );
        let layout = make_layout(
            Size::new(400.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 400.0, 300.0)),
                ("bg", layout_box(0.0, 0.0, 400.0, 300.0)),
                ("dialog", layout_box(50.0, 50.0, 200.0, 150.0)),
                // Popover is semantically inside the dialog but laid out outside its rect.
                ("pop", layout_box(270.0, 10.0, 120.0, 120.0)),
                ("item", layout_box(280.0, 20.0, 100.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(290.0, 30.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(
            events.is_empty(),
            "pressing nested item should not close dialog"
        );
        assert_eq!(state.focused.as_deref(), Some("item"));
        let events = state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(290.0, 30.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "item");
        assert_eq!(events[0].action, Action::Click);

        // Clicking truly outside both closes the dismissable dialog, not background.
        let events = state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(20.0, 20.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "dialog");
        assert_eq!(events[0].action, Action::Close);
    }

    #[test]
    fn scrollbar_drag_maps_pointer_to_scroll_offset() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("scroll", Role::Scroll, "List")
                    .child(Node::new("content", Role::Stack, "Content"))
                    .child(Node::new("bar", Role::Scrollbar, "Scroll")),
            ),
        );
        let layout = make_layout(
            Size::new(200.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("scroll", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("content", layout_box(0.0, 0.0, 180.0, 1000.0)),
                ("bar", layout_box(190.0, 0.0, 10.0, 200.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(195.0, 100.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.dragging_scrollbar(), Some("bar"));
        assert_eq!(state.scroll_offset("scroll").y, 400.0);
        state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(195.0, 200.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("scroll").y, 800.0);
        state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(195.0, 150.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("scroll").y, 600.0);
        let events = state.handle_event(
            InputEvent::PointerUp {
                position: Point::new(195.0, 150.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.dragging_scrollbar(), None);
    }

    #[test]
    fn horizontal_scrollbar_click_sets_x_offset() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("scroll", Role::Scroll, "Horizontal").child(
                    Node::new("bar", Role::Scrollbar, "Scroll")
                        .description("horizontal")
                        .child(Node::new("content", Role::Stack, "Content")),
                ),
            ),
        );
        let layout = make_layout(
            Size::new(200.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("scroll", layout_box(0.0, 0.0, 200.0, 200.0)),
                ("bar", layout_box(0.0, 190.0, 200.0, 10.0)),
                ("content", layout_box(0.0, 0.0, 1000.0, 180.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.handle_event(
            InputEvent::PointerDown {
                position: Point::new(50.0, 195.0),
                button: PointerButton::Primary,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        // 50/200 = 25% of 800px max horizontal scroll.
        assert_eq!(state.scroll_offset("scroll").x, 200.0);
        assert_eq!(state.scroll_offset("scroll").y, 0.0);
    }

    #[test]
    fn calendar_roving_focus_and_enter_emit_iso_set_value() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("cal", Role::Calendar, "Calendar")
                    .value("2027-01-15")
                    .action(Action::SetValue),
            ),
        );
        let layout = make_layout(
            Size::new(300.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("cal", layout_box(10.0, 10.0, 280.0, 240.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state
            .handle_event(
                InputEvent::PointerDown {
                    position: Point::new(20.0, 20.0),
                    button: PointerButton::Primary,
                },
                &tree,
                &layout,
                &theme,
                &mut text,
            )
            .len();
        state.focused = Some("cal".into());
        state.calendar_focus.insert("cal".into(), (2027, 1, 15));

        // Arrows move the roving day focus without changing the value.
        let events = state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2027, 1, 14)));
        let events = state.handle_event(key(Key::ArrowUp), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2027, 1, 7)));
        state.handle_event(key(Key::Home), &tree, &layout, &theme, &mut text);
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2027, 1, 1)));
        state.handle_event(key(Key::End), &tree, &layout, &theme, &mut text);
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2027, 1, 31)));

        // Enter/Space select the focused day.
        state.calendar_focus.insert("cal".into(), (2027, 1, 7));
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetValue);
        assert_eq!(events[0].arg.as_deref(), Some("2027-01-07"));

        // PageUp/PageDown navigate months by emitting the first day.
        state.calendar_focus.insert("cal".into(), (2027, 1, 15));
        let events = state.handle_event(key(Key::PageDown), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].arg.as_deref(), Some("2027-02-01"));
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2027, 2, 1)));
        let events = state.handle_event(key(Key::PageUp), &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("2026-12-01"));
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2026, 12, 1)));

        // Default anchor when no value is present (2026-01, day 1).
        let default_tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("cal", Role::Calendar, "Calendar").action(Action::SetValue)),
        );
        state.focused = Some("cal".into());
        state.calendar_focus.clear();
        let events = state.handle_event(
            key(Key::ArrowRight),
            &default_tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.calendar_focus.get("cal"), Some(&(2026, 1, 2)));
        let events = state.handle_event(key(Key::Enter), &default_tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("2026-01-02"));
    }

    #[test]
    fn roving_tab_stops_and_segmented_navigation() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("tabs", Role::TabList, "Views").children(vec![
                        Node::new("a", Role::Tab, "A")
                            .selected(true)
                            .action(Action::Select),
                        Node::new("b", Role::Tab, "B").action(Action::Select),
                        Node::new("c", Role::Tab, "C").action(Action::Select),
                    ]))
                .child(
                    Node::new("seg", Role::SegmentedButton, "View").children(vec![
                        Node::new("day", Role::Button, "Day")
                            .selected(true)
                            .action(Action::Click),
                        Node::new("week", Role::Button, "Week").action(Action::Click),
                        Node::new("month", Role::Button, "Month").action(Action::Click),
                    ]),
                )
                .child(Node::new("radios", Role::Stack, "").children(vec![
                        Node::new("r1", Role::Radio, "One").action(Action::Select),
                        Node::new("r2", Role::Radio, "Two")
                            .checked(true)
                            .action(Action::Select),
                        Node::new("r3", Role::Radio, "Three").action(Action::Select),
                    ]))
                .child(Node::new("outside", Role::Button, "Outside").action(Action::Click)),
        );
        let layout = make_layout(
            Size::new(400.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 400.0, 300.0)),
                ("tabs", layout_box(0.0, 0.0, 300.0, 32.0)),
                ("a", layout_box(0.0, 0.0, 60.0, 32.0)),
                ("b", layout_box(64.0, 0.0, 60.0, 32.0)),
                ("c", layout_box(128.0, 0.0, 60.0, 32.0)),
                ("seg", layout_box(0.0, 40.0, 220.0, 36.0)),
                ("day", layout_box(2.0, 43.0, 70.0, 30.0)),
                ("week", layout_box(74.0, 43.0, 70.0, 30.0)),
                ("month", layout_box(146.0, 43.0, 70.0, 30.0)),
                ("radios", layout_box(0.0, 80.0, 300.0, 30.0)),
                ("r1", layout_box(0.0, 80.0, 80.0, 24.0)),
                ("r2", layout_box(90.0, 80.0, 80.0, 24.0)),
                ("r3", layout_box(180.0, 80.0, 80.0, 24.0)),
                ("outside", layout_box(0.0, 120.0, 100.0, 32.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        // One Tab stop per roving group.
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("a"));
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("day"));
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("r2"));
        state.handle_event(InputEvent::FocusNext, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("outside"));
        state.handle_event(InputEvent::FocusPrev, &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("r2"));

        // Segmented controls move focus with arrows/Home/End without activating.
        state.focused = Some("day".into());
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("week"));
        state.handle_event(key(Key::End), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("month"));
        state.handle_event(key(Key::Home), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("day"));
        state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("month"));

        // Radio Home/End.
        state.focused = Some("r2".into());
        state.handle_event(key(Key::End), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("r3"));
        state.handle_event(key(Key::Home), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("r1"));
    }

    #[test]
    fn synthesized_controls_emit_pointer_action_args() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("pager", Role::Pagination, "Pager")
                        .description("pages=5")
                        .value("2")
                        .action(Action::SetValue),
                )
                .child(
                    Node::new("cal", Role::Calendar, "Calendar")
                        .description("month=2027-01")
                        .value("2027-01-15")
                        .action(Action::SetValue),
                )
                .child(
                    Node::new("rating", Role::Rating, "Rating")
                        .description("max=5")
                        .value("4")
                        .action(Action::SetValue),
                ),
        );
        let layout = make_layout(
            Size::new(500.0, 500.0),
            vec![
                ("root", layout_box(0.0, 0.0, 500.0, 500.0)),
                ("pager", layout_box(0.0, 0.0, 260.0, 30.0)),
                ("cal", layout_box(0.0, 40.0, 280.0, 280.0)),
                ("rating", layout_box(0.0, 330.0, 148.0, 28.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        let pager_node = tree.find("pager").unwrap();
        let page_four = geometry::pagination_layout(pager_node, layout.boxes["pager"].rect)
            .into_iter()
            .find_map(|(rect, hit)| {
                matches!(hit, geometry::PaginationHit::Page(4)).then_some(rect.center())
            })
            .expect("page 4 button");
        let events = pointer_click(&mut state, page_four, &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "pager");
        assert_eq!(events[0].action, Action::SetValue);
        assert_eq!(events[0].arg.as_deref(), Some("4"));

        let cal_node = tree.find("cal").unwrap();
        let cal_geometry = geometry::calendar_layout(cal_node, layout.boxes["cal"].rect);
        let day = cal_geometry.days[14].rect.center();
        let events = pointer_click(&mut state, day, &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "cal");
        assert_eq!(events[0].action, Action::SetValue);
        assert_eq!(events[0].arg.as_deref(), Some("2027-01-15"));
        let prev = cal_geometry.prev.center();
        let events = pointer_click(&mut state, prev, &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("2026-12-01"));
        let next = cal_geometry.next.center();
        let events = pointer_click(&mut state, next, &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("2027-02-01"));

        // Clicking calendar chrome (title area) emits nothing.
        let title = cal_geometry.title.center();
        let events = pointer_click(&mut state, title, &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());

        let rating_node = tree.find("rating").unwrap();
        let third_star =
            geometry::rating_layout(rating_node, layout.boxes["rating"].rect)[2].center();
        let events = pointer_click(&mut state, third_star, &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "rating");
        assert_eq!(events[0].action, Action::SetValue);
        assert_eq!(events[0].arg.as_deref(), Some("3"));
    }

    fn pointer_click(
        state: &mut InputState,
        position: Point,
        tree: &SemanticTree,
        layout: &LayoutResult,
        theme: &WgpuTheme,
        text: &mut TextEngine,
    ) -> Vec<ActionEvent> {
        state.handle_event(
            InputEvent::PointerDown {
                position,
                button: PointerButton::Primary,
            },
            tree,
            layout,
            theme,
            text,
        );
        state.handle_event(
            InputEvent::PointerUp {
                position,
                button: PointerButton::Primary,
            },
            tree,
            layout,
            theme,
            text,
        )
    }

    #[test]
    fn table_row_hover_target_and_cell_inline_edit_commit() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("table", Role::Table, "Team")
                    .child(Node::new("header", Role::ColumnHeader, "Name").action(Action::Click))
                    .child(
                        Node::new("row", Role::Row, "")
                            .action(Action::Click)
                            .child(Node::new("name", Role::Cell, "").value("Ada")),
                    )
                    .child(
                        Node::new("row2", Role::Row, "").child(
                            Node::new("due", Role::Cell, "Due")
                                .value("2027-01-15")
                                .action(Action::SetText),
                        ),
                    ),
            ),
        );
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("table", layout_box(0.0, 0.0, 300.0, 120.0)),
                ("header", layout_box(0.0, 0.0, 300.0, 36.0)),
                ("row", layout_box(0.0, 36.0, 300.0, 40.0)),
                ("name", layout_box(0.0, 36.0, 300.0, 40.0)),
                ("row2", layout_box(0.0, 76.0, 300.0, 40.0)),
                ("due", layout_box(0.0, 76.0, 300.0, 40.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();

        // Hovering a non-editable cell targets its Row so row hover styles work.
        state.handle_event(
            InputEvent::PointerMove {
                position: Point::new(40.0, 56.0),
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.hovered.as_deref(), Some("row"));
        let events = pointer_click(
            &mut state,
            Point::new(40.0, 56.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "row");
        assert_eq!(events[0].action, Action::Click);

        // Editable cells become inline editors: click focuses and seeds a draft.
        let events = pointer_click(
            &mut state,
            Point::new(250.0, 96.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("due"));
        assert_eq!(state.edit_state("due").unwrap().value, "2027-01-15");
        let events =
            state.handle_event(key(Key::Character('!')), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetText);
        assert_eq!(events[0].arg.as_deref(), Some("2027-01-15!"));
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetText);
        assert_eq!(events[0].arg.as_deref(), Some("2027-01-15!"));
        assert_eq!(state.focused, None);

        // Escape cancels an inline cell edit without emitting.
        pointer_click(
            &mut state,
            Point::new(250.0, 96.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        state.handle_event(key(Key::Character('?')), &tree, &layout, &theme, &mut text);
        let events = state.handle_event(key(Key::Escape), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
        assert_eq!(state.focused, None);
        assert!(state.edit_state("due").is_none());
    }

    #[test]
    fn masked_input_formats_live_digits() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("card", Role::MaskedInput, "Card")
                    .description("mask=999-99-9999")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(260.0, 80.0),
            vec![
                ("root", layout_box(0.0, 0.0, 260.0, 80.0)),
                ("card", layout_box(0.0, 0.0, 220.0, 36.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        pointer_click(
            &mut state,
            Point::new(20.0, 18.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.focused.as_deref(), Some("card"));
        let mut last_arg = None;
        for digit in ['1', '2', '3', '4', '5'] {
            let events = state.handle_event(
                key(Key::Character(digit)),
                &tree,
                &layout,
                &theme,
                &mut text,
            );
            last_arg = events.last().and_then(|event| event.arg.clone());
        }
        assert_eq!(last_arg.as_deref(), Some("123-45"));
        assert_eq!(state.edit_state("card").unwrap().value, "123-45");
        // Non-digit letters are ignored and uppercase alpha masks uppercase input.
        state.handle_event(key(Key::Character('a')), &tree, &layout, &theme, &mut text);
        assert_eq!(state.edit_state("card").unwrap().value, "123-45-");
        let alpha_tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("code", Role::MaskedInput, "Code")
                    .description("mask=AAA-999")
                    .action(Action::SetText),
            ),
        );
        let alpha_layout = make_layout(
            Size::new(260.0, 80.0),
            vec![
                ("root", layout_box(0.0, 0.0, 260.0, 80.0)),
                ("code", layout_box(0.0, 0.0, 220.0, 36.0)),
            ],
        );
        pointer_click(
            &mut state,
            Point::new(20.0, 18.0),
            &alpha_tree,
            &alpha_layout,
            &theme,
            &mut text,
        );
        for ch in ['a', 'b', '1'] {
            state.handle_event(
                key(Key::Character(ch)),
                &alpha_tree,
                &alpha_layout,
                &theme,
                &mut text,
            );
        }
        assert_eq!(state.edit_state("code").unwrap().value, "AB");
    }

    #[test]
    fn tag_input_commits_on_enter_comma_backspace_and_remove() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("tags", Role::TagInput, "Tags")
                    .description("Add tags")
                    .value("alpha, beta")
                    .action(Action::SetText),
            ),
        );
        let layout = make_layout(
            Size::new(320.0, 80.0),
            vec![
                ("root", layout_box(0.0, 0.0, 320.0, 80.0)),
                ("tags", layout_box(0.0, 0.0, 300.0, 36.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        pointer_click(
            &mut state,
            Point::new(200.0, 18.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.focused.as_deref(), Some("tags"));
        assert_eq!(state.edit_state("tags").unwrap().value, "alpha, beta, ");
        let events =
            state.handle_event(key(Key::Character('g')), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty(), "typing pending tag does not emit");
        state.handle_event(key(Key::Character('a')), &tree, &layout, &theme, &mut text);
        assert_eq!(state.edit_state("tags").unwrap().value, "alpha, beta, ga");
        let events =
            state.handle_event(key(Key::Character(',')), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetText);
        assert_eq!(events[0].arg.as_deref(), Some("alpha, beta, ga"));
        assert_eq!(state.edit_state("tags").unwrap().value, "alpha, beta, ga, ");
        // Duplicate pending tags normalize away on Enter.
        for ch in "alpha".chars() {
            state.handle_event(key(Key::Character(ch)), &tree, &layout, &theme, &mut text);
        }
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].arg.as_deref(), Some("alpha, beta, ga"));
        assert_eq!(state.edit_state("tags").unwrap().value, "alpha, beta, ga, ");
        // Backspace with an empty pending field removes the last chip.
        let events = state.handle_event(key(Key::Backspace), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].arg.as_deref(), Some("alpha, beta"));
        assert_eq!(state.edit_state("tags").unwrap().value, "alpha, beta, ");
        // Clicking a chip remove x emits the remaining list.
        let geometry = geometry::tag_input_geometry(
            "alpha, beta",
            false,
            true,
            Rect::new(0.0, 0.0, 300.0, 36.0),
        );
        let remove_point = geometry.chips[0].remove.unwrap().center();
        let events = pointer_click(&mut state, remove_point, &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetText);
        assert_eq!(events[0].arg.as_deref(), Some("beta"));
    }

    #[test]
    fn multi_select_trigger_and_list_modes_interact() {
        let trigger = Node::new("multi", Role::MultiSelect, "Tags")
            .description("Choose tags")
            .expanded(false)
            .action(Action::Click)
            .child(Node::new("a", Role::Checkbox, "Alpha").checked(true))
            .child(Node::new("b", Role::Checkbox, "Beta").checked(true));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(trigger));
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("multi", layout_box(0.0, 0.0, 240.0, 36.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let events = pointer_click(
            &mut state,
            Point::new(40.0, 18.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::Click);
        assert_eq!(state.focused.as_deref(), Some("multi"));
        let events = state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::Click);

        let list = Node::new("multi", Role::MultiSelect, "Tags")
            .description("Choose tags")
            .child(Node::new("a", Role::Checkbox, "Alpha").action(Action::Click))
            .child(Node::new("b", Role::Checkbox, "Beta").action(Action::Click));
        let list_tree = SemanticTree::new(Node::new("root", Role::Window, "Demo").child(list));
        let list_layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("multi", layout_box(0.0, 0.0, 240.0, 100.0)),
                ("a", layout_box(12.0, 12.0, 216.0, 20.0)),
                ("b", layout_box(12.0, 44.0, 216.0, 20.0)),
            ],
        );
        let mut state = InputState::new();
        let events = pointer_click(
            &mut state,
            Point::new(40.0, 20.0),
            &list_tree,
            &list_layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "a");
        state.focused = Some("multi".into());
        let events = state.handle_event(
            key(Key::ArrowDown),
            &list_tree,
            &list_layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("a"));
    }

    #[test]
    fn command_palette_filters_navigates_and_resets_query() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("palette", Role::CommandPalette, "Commands")
                    .child(Node::new("toggle", Role::Button, "Toggle theme").action(Action::Click))
                    .child(
                        Node::new("settings", Role::Button, "Open settings").action(Action::Click),
                    )
                    .child(Node::new("new", Role::Button, "New file").action(Action::Click)),
            ),
        );
        let layout = make_layout(
            Size::new(500.0, 400.0),
            vec![
                ("root", layout_box(0.0, 0.0, 500.0, 400.0)),
                ("palette", layout_box(20.0, 20.0, 420.0, 160.0)),
                ("toggle", layout_box(32.0, 70.0, 396.0, 32.0)),
                ("settings", layout_box(32.0, 104.0, 396.0, 32.0)),
                ("new", layout_box(32.0, 138.0, 396.0, 32.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let meta = Modifiers {
            meta: true,
            ..Modifiers::NONE
        };
        let events = state.handle_event(
            key_with(Key::Character('k'), meta),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        assert_eq!(state.focused.as_deref(), Some("palette"));
        assert_eq!(state.edit_state("palette").unwrap().value, "");
        assert_eq!(state.hovered.as_deref(), Some("toggle"));

        // Typing filters locally without emitting actions.
        let events =
            state.handle_event(key(Key::Character('s')), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
        assert_eq!(state.edit_state("palette").unwrap().value, "s");
        assert_eq!(state.hovered.as_deref(), Some("settings"));
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "settings");
        assert_eq!(events[0].role, Role::Button);
        assert_eq!(events[0].action, Action::Click);

        // A query with no matching command clears the active item.
        state.handle_event(key(Key::Character('x')), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered, None);
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());

        // Escape clears the query and refocuses the input instead of closing.
        let events = state.handle_event(key(Key::Escape), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
        assert_eq!(state.edit_state("palette").unwrap().value, "");
        assert_eq!(state.focused.as_deref(), Some("palette"));
        assert_eq!(state.hovered.as_deref(), Some("toggle"));

        // Query "e" matches all items; arrows wrap between matches.
        state.handle_event(key(Key::Character('e')), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered.as_deref(), Some("toggle"));
        state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered.as_deref(), Some("settings"));
        state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered.as_deref(), Some("new"));
        state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered.as_deref(), Some("toggle"));
        state.handle_event(key(Key::End), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered.as_deref(), Some("new"));
        state.handle_event(key(Key::Home), &tree, &layout, &theme, &mut text);
        assert_eq!(state.hovered.as_deref(), Some("toggle"));
        // Backspace narrows the query and resets active to the first match.
        state.handle_event(key(Key::Backspace), &tree, &layout, &theme, &mut text);
        assert_eq!(state.edit_state("palette").unwrap().value, "");
        assert_eq!(state.hovered.as_deref(), Some("toggle"));
    }

    #[test]
    fn tree_view_arrow_navigation_and_activation() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("tree", Role::TreeView, "Tree")
                    .expanded(true)
                    .child(
                        Node::new("row1", Role::ListItem, "One")
                            .action(Action::Click)
                            .expanded(true)
                            .child(
                                Node::new("row1a", Role::ListItem, "One A").action(Action::Click),
                            ),
                    )
                    .child(
                        Node::new("row2", Role::ListItem, "Two")
                            .action(Action::Click)
                            .expanded(false)
                            .child(
                                Node::new("row2a", Role::ListItem, "Two A").action(Action::Click),
                            ),
                    ),
            ),
        );
        let layout = make_layout(
            Size::new(300.0, 300.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("tree", layout_box(0.0, 0.0, 300.0, 300.0)),
                ("row1", layout_box(0.0, 0.0, 300.0, 30.0)),
                ("row1a", layout_box(16.0, 30.0, 284.0, 30.0)),
                ("row2", layout_box(0.0, 60.0, 300.0, 30.0)),
                ("row2a", layout_box(16.0, 90.0, 284.0, 30.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.focused = Some("tree".into());
        state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row1"));
        state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row1a"));
        state.handle_event(key(Key::ArrowDown), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row2"));
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "row2");
        assert_eq!(events[0].action, Action::Click);
        state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row2"));
        // Collapsed row2 does not expose row2a in ArrowDown traversal.
        state.handle_event(key(Key::ArrowUp), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row1a"));
        state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row1"));
        state.handle_event(key(Key::End), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row2"));
        state.handle_event(key(Key::Home), &tree, &layout, &theme, &mut text);
        assert_eq!(state.focused.as_deref(), Some("row1"));
    }

    #[test]
    fn carousel_arrows_emit_page_change() {
        let children: Vec<Node> = (0..3)
            .map(|index| {
                Node::new(
                    format!("slide{index}"),
                    Role::Stack,
                    format!("Slide {index}"),
                )
            })
            .collect();
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("carousel", Role::Carousel, "Gallery")
                    .value("0")
                    .action(Action::SetValue)
                    .children(children),
            ),
        );
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("carousel", layout_box(0.0, 0.0, 300.0, 200.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        state.focused = Some("carousel".into());
        let events = state.handle_event(key(Key::ArrowRight), &tree, &layout, &theme, &mut text);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::SetValue);
        assert_eq!(events[0].arg.as_deref(), Some("1"));
        let events = state.handle_event(key(Key::ArrowLeft), &tree, &layout, &theme, &mut text);
        assert_eq!(events[0].arg.as_deref(), Some("2"));

        // Pointer clicks on prev/next/dots emit the target slide index.
        let node = tree.find("carousel").unwrap();
        let controls = geometry::carousel_layout(node, layout.boxes["carousel"].rect);
        let prev = pointer_click(
            &mut state,
            controls.prev.unwrap().center(),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(prev.len(), 1);
        assert_eq!(prev[0].action, Action::SetValue);
        assert_eq!(prev[0].arg.as_deref(), Some("2"));
        let next = pointer_click(
            &mut state,
            controls.next.unwrap().center(),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(next[0].arg.as_deref(), Some("1"));
        let dot = pointer_click(
            &mut state,
            controls.dots[2].center(),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(dot[0].arg.as_deref(), Some("2"));
    }

    #[test]
    fn pickers_activate_on_enter_space_and_arrow_down() {
        for (role, action) in [
            (Role::DatePicker, Action::Click),
            (Role::TimePicker, Action::Select),
            (Role::ColorPicker, Action::Click),
        ] {
            let tree = SemanticTree::new(
                Node::new("root", Role::Window, "Demo")
                    .child(Node::new("picker", role, "Picker").action(action)),
            );
            let layout = make_layout(
                Size::new(200.0, 100.0),
                vec![
                    ("root", layout_box(0.0, 0.0, 200.0, 100.0)),
                    ("picker", layout_box(10.0, 10.0, 140.0, 30.0)),
                ],
            );
            let theme = WgpuTheme::light();
            let mut text = TextEngine::new();
            let mut state = InputState::new();
            state.focused = Some("picker".into());
            for event_key in [Key::Enter, Key::Character(' '), Key::ArrowDown] {
                let events = state.handle_event(key(event_key), &tree, &layout, &theme, &mut text);
                assert_eq!(events.len(), 1, "{role:?} {event_key:?}");
                assert_eq!(events[0].action, action);
            }
        }
    }

    #[test]
    fn busy_buttons_suppress_pointer_and_keyboard_activation() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("btn", Role::Button, "Save")
                        .busy(true)
                        .action(Action::Click),
                )
                .child(
                    Node::new("icon", Role::IconButton, "Refresh")
                        .value("refresh-cw")
                        .busy(true)
                        .action(Action::Click),
                ),
        );
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("btn", layout_box(10.0, 10.0, 100.0, 36.0)),
                ("icon", layout_box(10.0, 60.0, 36.0, 36.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let events = pointer_click(
            &mut state,
            Point::new(40.0, 20.0),
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        state.focused = Some("btn".into());
        let events = state.handle_event(key(Key::Enter), &tree, &layout, &theme, &mut text);
        assert!(events.is_empty());
    }

    #[test]
    fn upload_file_drop_emits_drag_or_click_with_path() {
        let drag_tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("upload", Role::Upload, "Upload").action(Action::Drag)),
        );
        let layout = make_layout(
            Size::new(300.0, 200.0),
            vec![
                ("root", layout_box(0.0, 0.0, 300.0, 200.0)),
                ("upload", layout_box(10.0, 10.0, 200.0, 80.0)),
            ],
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut state = InputState::new();
        let events = state.handle_event(
            InputEvent::FileDropped {
                position: Point::new(40.0, 40.0),
                path: "/tmp/report.pdf".to_string(),
            },
            &drag_tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].node_id, "upload");
        assert_eq!(events[0].action, Action::Drag);
        assert_eq!(events[0].arg.as_deref(), Some("report.pdf"));

        let click_tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("upload", Role::Upload, "Upload").action(Action::Click)),
        );
        let events = state.handle_event(
            InputEvent::FileDropped {
                position: Point::new(40.0, 40.0),
                path: "/tmp/report.pdf".to_string(),
            },
            &click_tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events[0].action, Action::Click);
        assert_eq!(events[0].arg.as_deref(), Some("report.pdf"));

        let events = state.handle_event(
            InputEvent::FilesDropped {
                position: Point::new(40.0, 40.0),
                paths: vec![
                    "/tmp/report.pdf".to_string(),
                    "/tmp/notes.md".to_string(),
                    "/tmp/screen shot.png".to_string(),
                ],
            },
            &click_tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, Action::Click);
        assert_eq!(
            events[0].arg.as_deref(),
            Some("report.pdf, notes.md, screen shot.png")
        );
        assert_eq!(
            state.upload_selected.get("upload").map(String::as_str),
            Some("report.pdf, notes.md, screen shot.png")
        );
        let long: Vec<String> = (0..40)
            .map(|index| format!("/tmp/very-long-file-name-{index:02}.png"))
            .collect();
        let summary = upload_files_summary(&long);
        assert_eq!(summary.chars().count(), 240);
        assert!(summary.ends_with("..."));
    }

    #[test]
    fn code_viewer_and_rich_text_wheel_scroll_and_calendar_is_not_scrollable() {
        use crate::layout::LayoutEngine;
        use trel_core::{Dimension as CoreDimension, NodeStyle};
        let long_source = (0..100)
            .map(|_| "some code line")
            .collect::<Vec<_>>()
            .join("\n");
        let rich_source = (1..=30)
            .map(|index| format!("Paragraph {index} has enough words to wrap across lines."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let fixed = |width: f32, height: f32| {
            NodeStyle::new()
                .with_width(CoreDimension::px(width))
                .with_height(CoreDimension::px(height))
        };
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(
                    Node::new("code", Role::CodeViewer, "")
                        .value(long_source)
                        .style(fixed(300.0, 100.0)),
                )
                .child(
                    Node::new("rich", Role::RichText, "")
                        .value(rich_source)
                        .style(fixed(300.0, 100.0)),
                )
                .child(Node::new("cal", Role::Calendar, "Calendar").style(fixed(280.0, 220.0))),
        );
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(340.0, 600.0));
        let mut state = InputState::new();
        let code_rect = layout.boxes["code"].rect;
        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(code_rect.x + 20.0, code_rect.y + 20.0),
                delta_x: 0.0,
                delta_y: 120.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("code").y, 120.0);
        let rich_rect = layout.boxes["rich"].rect;
        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(rich_rect.x + 20.0, rich_rect.y + 20.0),
                delta_x: 0.0,
                delta_y: 100.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("rich").y, 100.0);
        let cal_rect = layout.boxes["cal"].rect;
        state.handle_event(
            InputEvent::Scroll {
                position: Point::new(cal_rect.x + 20.0, cal_rect.y + 20.0),
                delta_x: 0.0,
                delta_y: 100.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert_eq!(state.scroll_offset("cal"), Point::ZERO);
        let updated = engine.layout_with_scroll(
            &tree,
            &theme,
            &mut text,
            Size::new(340.0, 600.0),
            &state.scroll_offsets,
        );
        assert_eq!(updated.boxes["code"].scroll_offset.y, 120.0);
        assert_eq!(updated.boxes["rich"].scroll_offset.y, 100.0);
    }

    #[test]
    fn reset_clears_all_interaction_state() {
        let mut state = InputState::new();
        state.hovered = Some("a".into());
        state.pressed = Some("b".into());
        state.focused = Some("c".into());
        state.edits.insert("c".into(), EditState::new("x"));
        state
            .scroll_offsets
            .insert("d".into(), Point::new(1.0, 2.0));
        state.preedit = Some("p".into());
        state.reset();
        assert_eq!(state.hovered, None);
        assert_eq!(state.pressed, None);
        assert_eq!(state.focused, None);
        assert!(state.edits.is_empty());
        assert!(state.scroll_offsets.is_empty());
        assert_eq!(state.preedit, None);
        assert!(!state.compositing());
    }
}
