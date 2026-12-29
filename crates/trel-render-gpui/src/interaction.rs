//! Pure text-editing state for native inputs.
//!
//! This module deliberately has no GPUI dependency so caret movement,
//! selection, UTF-16 conversion and IME composition state can be unit tested
//! deterministically. The GPUI view layer feeds platform input events into an
//! [`EditBuffer`] and paints the resulting selection/marked ranges.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// A caret or selection in UTF-8 byte offsets.
///
/// `anchor` is the fixed end and `head` is the moving caret. When they are
/// equal the selection is collapsed to a caret.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextSelection {
    pub anchor: usize,
    pub head: usize,
}

impl TextSelection {
    pub const ZERO: TextSelection = TextSelection { anchor: 0, head: 0 };

    pub fn caret(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// Normalized `start..end` byte range.
    pub fn range(&self) -> Range<usize> {
        let start = self.anchor.min(self.head);
        let end = self.anchor.max(self.head);
        start..end
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.head
    }

    pub fn is_reversed(&self) -> bool {
        self.head < self.anchor
    }

    pub fn collapse(&mut self, pos: usize) {
        self.anchor = pos;
        self.head = pos;
    }

    /// Clamps both ends to valid char boundaries of `text`.
    pub fn clamp(&mut self, text: &str) {
        self.anchor = clamp_to_char_boundary(text, self.anchor);
        self.head = clamp_to_char_boundary(text, self.head);
    }
}

fn clamp_to_char_boundary(text: &str, mut index: usize) -> usize {
    if index > text.len() {
        return text.len();
    }
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Converts a UTF-8 byte offset into a UTF-16 code unit offset, clamped.
pub fn byte_to_utf16(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char_boundary(text, byte);
    text[..byte].encode_utf16().count()
}

/// Converts a UTF-16 code unit offset into a UTF-8 byte offset, clamped to a
/// valid char boundary (a split surrogate pair snaps to its start).
pub fn utf16_to_byte(text: &str, utf16: usize) -> usize {
    let mut units = 0usize;
    for (byte, ch) in text.char_indices() {
        if units >= utf16 {
            return byte;
        }
        units += ch.len_utf16();
        if units > utf16 {
            return byte;
        }
    }
    text.len()
}

/// Converts a UTF-16 range to a byte range, clamping both ends.
pub fn utf16_range_to_byte(text: &str, range: Range<usize>) -> Range<usize> {
    let start = utf16_to_byte(text, range.start);
    let end = utf16_to_byte(text, range.end.max(range.start));
    start..end.max(start)
}

/// Snapshot used by undo/redo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EditSnapshot {
    text: String,
    selection: TextSelection,
}

/// Editing buffer for one input node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditBuffer {
    /// Current local draft text.
    pub text: String,
    /// Selection/caret in UTF-8 byte offsets.
    pub selection: TextSelection,
    /// Active IME composition range in UTF-8 bytes, if any.
    pub marked: Option<Range<usize>>,
    /// Last value observed from the semantic tree, used to detect host updates.
    external_value: String,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
}

const MAX_HISTORY: usize = 128;

impl EditBuffer {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            external_value: text.clone(),
            text,
            selection: TextSelection::caret(end),
            marked: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Replaces the entire draft with `text`, placing the caret at the end and
    /// clearing any IME composition. Enforces optional `max_chars` and returns
    /// `true` when the draft text changed.
    pub fn set_text(&mut self, text: &str, max_chars: Option<u32>) -> bool {
        let mut next = text.to_string();
        if let Some(max) = max_chars.map(|value| value as usize) {
            if next.chars().count() > max {
                next = next.chars().take(max).collect();
            }
        }
        let changed = next != self.text;
        if changed {
            self.push_undo();
            self.text = next;
        }
        self.selection = TextSelection::caret(self.text.len());
        self.marked = None;
        changed
    }

    /// Synchronizes with a new semantic-tree value.
    ///
    /// If the tree value changed since the last sync, the local draft is
    /// replaced (host wins), the selection is clamped and any composition is
    /// cancelled. Returns `true` when the draft changed.
    pub fn sync_external(&mut self, value: &str) -> bool {
        if value == self.external_value {
            return false;
        }
        self.external_value = value.to_string();
        if value == self.text {
            return false;
        }
        self.text = value.to_string();
        self.selection.clamp(&self.text);
        self.marked = None;
        true
    }

    /// The selected byte range.
    pub fn selected_range(&self) -> Range<usize> {
        self.selection.range()
    }

    pub fn selected_text(&self) -> &str {
        let range = self.selected_range();
        &self.text[range]
    }

    pub fn select_all(&mut self) {
        self.selection = TextSelection::new(0, self.text.len());
        self.marked = None;
    }

    pub fn select_word_at(&mut self, byte: usize) {
        let byte = clamp_to_char_boundary(&self.text, byte);
        if self.text.is_empty() {
            self.selection = TextSelection::ZERO;
            self.marked = None;
            return;
        }
        let (char_start, char_end) = if byte >= self.text.len() {
            let start = char_prev(&self.text, self.text.len());
            (start, self.text.len())
        } else {
            let ch = self.text[byte..].chars().next().unwrap_or(' ');
            (byte, byte + ch.len_utf8())
        };
        let ch = self.text[char_start..char_end]
            .chars()
            .next()
            .unwrap_or(' ');
        let (mut start, mut end) = (char_start, char_end);
        if is_word_char(ch) {
            while start > 0 {
                let prev = char_prev(&self.text, start);
                let prev_ch = self.text[prev..start].chars().next().unwrap_or(' ');
                if is_word_char(prev_ch) {
                    start = prev;
                } else {
                    break;
                }
            }
            while end < self.text.len() {
                let next_ch = self.text[end..].chars().next().unwrap_or(' ');
                if is_word_char(next_ch) {
                    end += next_ch.len_utf8();
                } else {
                    break;
                }
            }
        }
        self.selection = TextSelection::new(start, end);
        self.marked = None;
    }

    pub fn select_line_at(&mut self, byte: usize) {
        let byte = clamp_to_char_boundary(&self.text, byte);
        let start = self.text[..byte].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[byte..]
            .find('\n')
            .map_or(self.text.len(), |i| byte + i + 1);
        self.selection = TextSelection::new(start, end);
        self.marked = None;
    }

    /// Places the caret at `byte`, optionally extending the selection.
    pub fn move_caret_to(&mut self, byte: usize, extend_selection: bool) {
        let byte = clamp_to_char_boundary(&self.text, byte);
        if extend_selection {
            self.selection.head = byte;
        } else {
            self.selection.collapse(byte);
        }
        self.marked = None;
    }

    /// Starts a mouse selection at `byte` (anchor) and places the head there.
    pub fn begin_selection(&mut self, byte: usize) {
        let byte = clamp_to_char_boundary(&self.text, byte);
        self.selection = TextSelection::new(byte, byte);
        self.marked = None;
    }

    /// Updates the moving end of a mouse selection.
    pub fn extend_selection_to(&mut self, byte: usize) {
        let byte = clamp_to_char_boundary(&self.text, byte);
        self.selection.head = byte;
        self.marked = None;
    }

    /// Starts a new transaction point so the next edit can be undone.
    fn push_undo(&mut self) {
        self.undo_stack.push(EditSnapshot {
            text: self.text.clone(),
            selection: self.selection,
        });
        if self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo_stack.pop() else {
            return false;
        };
        let current = EditSnapshot {
            text: std::mem::replace(&mut self.text, snapshot.text),
            selection: std::mem::replace(&mut self.selection, snapshot.selection),
        };
        self.redo_stack.push(current);
        self.selection.clamp(&self.text);
        self.marked = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo_stack.pop() else {
            return false;
        };
        let current = EditSnapshot {
            text: std::mem::replace(&mut self.text, snapshot.text),
            selection: std::mem::replace(&mut self.selection, snapshot.selection),
        };
        self.undo_stack.push(current);
        self.selection.clamp(&self.text);
        self.marked = None;
        true
    }

    /// Replaces `range` with `replacement`, enforcing optional `max_chars`.
    /// Returns the resulting byte range of inserted text.
    fn replace_raw(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        max_chars: Option<u32>,
    ) -> Range<usize> {
        let start = clamp_to_char_boundary(&self.text, range.start);
        let end = clamp_to_char_boundary(&self.text, range.end.max(range.start));
        let mut inserted = replacement.to_string();
        if let Some(max) = max_chars.map(|value| value as usize) {
            let outside = char_count(&self.text[..start]) + char_count(&self.text[end..]);
            let available = max.saturating_sub(outside);
            if char_count(&inserted) > available {
                inserted = inserted.chars().take(available).collect();
            }
        }
        self.text.replace_range(start..end, &inserted);
        start..start + inserted.len()
    }

    /// Replaces the current selection with `text` and collapses the caret at
    /// the end of the inserted text. Returns `true` if the edit changed the
    /// buffer (it may still be rejected by `max_chars`).
    pub fn insert_text(&mut self, text: &str, max_chars: Option<u32>) -> bool {
        if text.is_empty() {
            return false;
        }
        let before = self.text.clone();
        self.push_undo();
        let range = self.replace_raw(self.selection.range(), text, max_chars);
        if self.text == before {
            // Nothing fit (for example an input already at max length).
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection = TextSelection::caret(range.end);
        self.marked = None;
        true
    }

    /// Replaces an explicit byte range with `text`, used by IME commits and
    /// programmatic edits.
    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        text: &str,
        max_chars: Option<u32>,
    ) -> bool {
        let before = self.text.clone();
        self.push_undo();
        let inserted = self.replace_raw(range, text, max_chars);
        if self.text == before {
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection = TextSelection::caret(inserted.end);
        self.marked = None;
        true
    }

    /// Replaces a range and marks the inserted text as an active IME
    /// composition. `selected_within_utf16` is relative to the inserted text.
    pub fn replace_and_mark(
        &mut self,
        range: Range<usize>,
        text: &str,
        selected_within_utf16: Option<Range<usize>>,
        max_chars: Option<u32>,
    ) -> bool {
        let before = self.text.clone();
        let previous_marked = self.marked.clone();
        self.push_undo();
        let inserted = self.replace_raw(range, text, max_chars);
        let inserted_text = self.text[inserted.clone()].to_string();
        let (anchor, head) = match selected_within_utf16 {
            Some(selected) => {
                let start = inserted.start + utf16_to_byte(&inserted_text, selected.start);
                let end = inserted.start + utf16_to_byte(&inserted_text, selected.end);
                (start, end)
            }
            None => (inserted.end, inserted.end),
        };
        if self.text == before && previous_marked.as_ref() == Some(&inserted) {
            self.undo_stack.pop();
            self.redo_stack.clear();
            self.selection = TextSelection::new(anchor, head);
            return false;
        }
        self.selection = TextSelection::new(anchor, head);
        self.marked = if inserted.is_empty() {
            None
        } else {
            Some(inserted)
        };
        true
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Ensures the marked range still points to valid char boundaries.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        let range = self.marked.clone()?;
        if range.end > self.text.len() {
            return None;
        }
        if !self.text.is_char_boundary(range.start) || !self.text.is_char_boundary(range.end) {
            return None;
        }
        Some(range)
    }

    /// Backspace: delete the selection, or the previous grapheme cluster.
    pub fn backspace(&mut self, max_chars: Option<u32>) -> bool {
        let range = self.selection.range();
        if range.is_empty() {
            if range.start == 0 {
                return false;
            }
            let prev = grapheme_prev(&self.text, range.start);
            self.push_undo();
            let new = self.replace_raw(prev..range.start, "", max_chars);
            self.selection.collapse(new.start);
            self.marked = None;
            return true;
        }
        let before = self.text.clone();
        self.push_undo();
        let new = self.replace_raw(range, "", max_chars);
        if self.text == before {
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection.collapse(new.start);
        self.marked = None;
        true
    }

    /// Delete key: delete the selection, or the next char.
    pub fn delete(&mut self, max_chars: Option<u32>) -> bool {
        let range = self.selection.range();
        if !range.is_empty() {
            return self.backspace(max_chars);
        }
        if range.start >= self.text.len() {
            return false;
        }
        let next = grapheme_next(&self.text, range.start);
        self.push_undo();
        let before = self.text.clone();
        self.replace_raw(range.start..next, "", max_chars);
        if self.text == before {
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection.collapse(range.start);
        self.marked = None;
        true
    }

    /// Option+Backspace / Ctrl+Backspace: delete the selection or the previous word.
    pub fn backspace_word(&mut self, max_chars: Option<u32>) -> bool {
        let range = self.selection.range();
        if !range.is_empty() {
            return self.backspace(max_chars);
        }
        if range.start == 0 {
            return false;
        }
        let prev = word_prev(&self.text, range.start);
        if prev == range.start {
            return false;
        }
        self.push_undo();
        let before = self.text.clone();
        let new = self.replace_raw(prev..range.start, "", max_chars);
        if self.text == before {
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection.collapse(new.start);
        self.marked = None;
        true
    }

    /// Option+Delete / Ctrl+Delete: delete the selection or the next word.
    pub fn delete_word(&mut self, max_chars: Option<u32>) -> bool {
        let range = self.selection.range();
        if !range.is_empty() {
            return self.backspace(max_chars);
        }
        if range.start >= self.text.len() {
            return false;
        }
        let next = word_next(&self.text, range.start);
        if next == range.start {
            return false;
        }
        self.push_undo();
        let before = self.text.clone();
        self.replace_raw(range.start..next, "", max_chars);
        if self.text == before {
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection.collapse(range.start);
        self.marked = None;
        true
    }

    fn move_horizontal(&mut self, forward: bool, extend: bool, by_word: bool) {
        self.marked = None;
        if !extend {
            let range = self.selection.range();
            if !range.is_empty() {
                self.selection
                    .collapse(if forward { range.end } else { range.start });
                return;
            }
        }
        let current = self.selection.head;
        let next = match (forward, by_word) {
            (true, false) => grapheme_next(&self.text, current),
            (false, false) => grapheme_prev(&self.text, current),
            (true, true) => word_next(&self.text, current),
            (false, true) => word_prev(&self.text, current),
        };
        if extend {
            self.selection.head = next;
        } else {
            self.selection.collapse(next);
        }
    }

    pub fn move_left(&mut self, extend: bool, by_word: bool) {
        self.move_horizontal(false, extend, by_word);
    }

    pub fn move_right(&mut self, extend: bool, by_word: bool) {
        self.move_horizontal(true, extend, by_word);
    }

    pub fn move_home(&mut self, extend: bool) {
        self.marked = None;
        let head = self.selection.head;
        let line_start = self.text[..clamp_to_char_boundary(&self.text, head)]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        if extend {
            self.selection.head = line_start;
        } else {
            self.selection.collapse(line_start);
        }
    }

    pub fn move_end(&mut self, extend: bool) {
        self.marked = None;
        let head = clamp_to_char_boundary(&self.text, self.selection.head);
        let line_end = self.text[head..]
            .find('\n')
            .map_or(self.text.len(), |index| head + index);
        if extend {
            self.selection.head = line_end;
        } else {
            self.selection.collapse(line_end);
        }
    }

    /// Moves the caret to the start (0) or end of the whole buffer.
    pub fn move_document_boundary(&mut self, start: bool, extend: bool) {
        self.marked = None;
        let target = if start { 0 } else { self.text.len() };
        if extend {
            self.selection.head = target;
        } else {
            self.selection.collapse(target);
        }
    }

    /// Deletes the current selection, or from the caret to the start/end of
    /// its line (`Cmd+Backspace` / `Cmd+Delete` on macOS).
    pub fn delete_to_line_boundary(&mut self, forward: bool, max_chars: Option<u32>) -> bool {
        let range = self.selection.range();
        let (start, end) = if !range.is_empty() {
            (range.start, range.end)
        } else {
            let head = clamp_to_char_boundary(&self.text, self.selection.head);
            if forward {
                let line_end = self.text[head..]
                    .find('\n')
                    .map_or(self.text.len(), |index| head + index);
                (head, line_end)
            } else {
                let line_start = self.text[..head].rfind('\n').map_or(0, |index| index + 1);
                (line_start, head)
            }
        };
        if start == end {
            return false;
        }
        let before = self.text.clone();
        self.push_undo();
        let new = self.replace_raw(start..end, "", max_chars);
        if self.text == before {
            self.undo_stack.pop();
            self.redo_stack.clear();
            return false;
        }
        self.selection.collapse(new.start);
        self.marked = None;
        true
    }

    /// Moves caret vertically across explicit newlines, preserving the
    /// character column where possible. Returns `false` at the first/last
    /// line so callers can decide whether to keep the key.
    pub fn move_vertical(&mut self, down: bool, extend: bool) -> bool {
        self.marked = None;
        let head = clamp_to_char_boundary(&self.text, self.selection.head);
        let line_start = self.text[..head].rfind('\n').map_or(0, |i| i + 1);
        let line_end = self.text[head..]
            .find('\n')
            .map_or(self.text.len(), |i| head + i);
        let column = self.text[line_start..head].chars().count();
        let target_line = if down {
            if line_end >= self.text.len() {
                return false;
            }
            line_end + 1
        } else {
            if line_start == 0 {
                return false;
            }
            let previous_end = line_start - 1;
            self.text[..previous_end].rfind('\n').map_or(0, |i| i + 1)
        };
        let target_end = self.text[target_line..]
            .find('\n')
            .map_or(self.text.len(), |i| target_line + i);
        let target = target_line
            + self.text[target_line..target_end]
                .char_indices()
                .nth(column)
                .map_or(target_end - target_line, |(index, _)| index);
        if extend {
            self.selection.head = target;
        } else {
            self.selection.collapse(target);
        }
        true
    }

    /// Selects everything when a shortcut fires.
    pub fn select_all_for_shortcut(&mut self) {
        self.select_all();
    }

    /// Returns the current selection in UTF-16 units for GPUI.
    pub fn utf16_selection(&self) -> (Range<usize>, bool) {
        let range = self.selection.range();
        let start = byte_to_utf16(&self.text, range.start);
        let end = byte_to_utf16(&self.text, range.end);
        (start..end, self.selection.is_reversed())
    }

    /// Returns the marked range in UTF-16 units for GPUI.
    pub fn marked_utf16_range(&self) -> Option<Range<usize>> {
        let range = self.marked_range()?;
        Some(byte_to_utf16(&self.text, range.start)..byte_to_utf16(&self.text, range.end))
    }
}

fn char_count(text: &str) -> usize {
    text.chars().count()
}

pub fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Previous Unicode scalar value boundary.
pub fn char_prev(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char_boundary(text, byte);
    if byte == 0 {
        return 0;
    }
    let mut index = byte - 1;
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Next Unicode scalar value boundary.
pub fn char_next(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char_boundary(text, byte);
    if byte >= text.len() {
        return text.len();
    }
    let ch = text[byte..].chars().next().unwrap_or('\0');
    byte + ch.len_utf8()
}

/// Previous extended grapheme cluster boundary (UAX #29 via
/// `unicode-segmentation`). Combines marks, ZWJ emoji and flags stay intact.
pub fn grapheme_prev(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char_boundary(text, byte);
    if byte == 0 {
        return 0;
    }
    text[..byte]
        .grapheme_indices(true)
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0)
}

/// Next extended grapheme cluster boundary.
pub fn grapheme_next(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char_boundary(text, byte);
    if byte >= text.len() {
        return text.len();
    }
    text[byte..]
        .graphemes(true)
        .next()
        .map(|grapheme| byte + grapheme.len())
        .unwrap_or(text.len())
}

pub fn word_prev(text: &str, byte: usize) -> usize {
    let mut index = clamp_to_char_boundary(text, byte);
    while index > 0 {
        let prev = grapheme_prev(text, index);
        let ch = text[prev..index].chars().next().unwrap_or(' ');
        if is_word_char(ch) {
            break;
        }
        index = prev;
    }
    while index > 0 {
        let prev = grapheme_prev(text, index);
        let ch = text[prev..index].chars().next().unwrap_or(' ');
        if !is_word_char(ch) {
            break;
        }
        index = prev;
    }
    index
}

pub fn word_next(text: &str, byte: usize) -> usize {
    let mut index = clamp_to_char_boundary(text, byte);
    while index < text.len() {
        let ch = text[index..].chars().next().unwrap_or(' ');
        if is_word_char(ch) {
            break;
        }
        index = grapheme_next(text, index);
    }
    while index < text.len() {
        let ch = text[index..].chars().next().unwrap_or(' ');
        if !is_word_char(ch) {
            break;
        }
        index = grapheme_next(text, index);
    }
    index
}

/// Whether a key press should be routed to the text editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKey {
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Enter,
    Undo,
    Redo,
    SelectAll,
}

/// Applies a non-character edit key to a buffer. Returns `true` when the key
/// was consumed and the UI should redraw.
pub fn apply_edit_key(
    buffer: &mut EditBuffer,
    key: EditKey,
    shift: bool,
    word: bool,
    multiline: bool,
    max_chars: Option<u32>,
) -> bool {
    match key {
        EditKey::Backspace => {
            if word {
                buffer.backspace_word(max_chars)
            } else {
                buffer.backspace(max_chars)
            }
        }
        EditKey::Delete => {
            if word {
                buffer.delete_word(max_chars)
            } else {
                buffer.delete(max_chars)
            }
        }
        EditKey::Left => {
            buffer.move_left(shift, word);
            true
        }
        EditKey::Right => {
            buffer.move_right(shift, word);
            true
        }
        EditKey::Up => {
            if multiline {
                buffer.move_vertical(false, shift)
            } else {
                false
            }
        }
        EditKey::Down => {
            if multiline {
                buffer.move_vertical(true, shift)
            } else {
                false
            }
        }
        EditKey::Home => {
            buffer.move_home(shift);
            true
        }
        EditKey::End => {
            buffer.move_end(shift);
            true
        }
        EditKey::Enter => {
            if multiline {
                buffer.insert_text("\n", max_chars)
            } else {
                false
            }
        }
        EditKey::Undo => buffer.undo(),
        EditKey::Redo => buffer.redo(),
        EditKey::SelectAll => {
            buffer.select_all();
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_and_cjk_utf16_conversions_roundtrip() {
        let text = "a中😀b";
        assert_eq!(text.len(), 1 + 3 + 4 + 1);
        assert_eq!(byte_to_utf16(text, 0), 0);
        assert_eq!(byte_to_utf16(text, 1), 1);
        assert_eq!(byte_to_utf16(text, 4), 2);
        assert_eq!(byte_to_utf16(text, 8), 4);
        assert_eq!(byte_to_utf16(text, 9), 5);
        assert_eq!(utf16_to_byte(text, 0), 0);
        assert_eq!(utf16_to_byte(text, 1), 1);
        assert_eq!(utf16_to_byte(text, 2), 4);
        assert_eq!(utf16_to_byte(text, 3), 4);
        assert_eq!(utf16_to_byte(text, 4), 8);
        assert_eq!(utf16_to_byte(text, 5), 9);
        assert_eq!(utf16_range_to_byte(text, 1..4), 1..8);
        // Split surrogate snaps to the start of the emoji.
        assert_eq!(utf16_to_byte(text, 3), 4);
        // Out-of-range clamps to the end.
        assert_eq!(utf16_to_byte(text, 999), text.len());
    }

    #[test]
    fn insert_and_backspace_update_caret_and_undo() {
        let mut buffer = EditBuffer::new("ab");
        assert_eq!(buffer.selection, TextSelection::caret(2));
        assert!(buffer.insert_text("中", None));
        assert_eq!(buffer.text, "ab中");
        assert_eq!(buffer.selection, TextSelection::caret(5));
        assert!(buffer.backspace(None));
        assert_eq!(buffer.text, "ab");
        assert_eq!(buffer.selection, TextSelection::caret(2));
        assert!(buffer.undo());
        assert_eq!(buffer.text, "ab中");
        assert!(buffer.redo());
        assert_eq!(buffer.text, "ab");
    }

    #[test]
    fn max_chars_truncates_insert_and_respects_existing_text() {
        let mut buffer = EditBuffer::new("abc");
        assert!(!buffer.insert_text("def", Some(3)));
        assert_eq!(buffer.text, "abc");
        assert!(!buffer.undo());
        buffer.selection.collapse(1);
        assert!(buffer.insert_text("XY", Some(4)));
        assert_eq!(buffer.text, "aXbc");
        buffer.select_all();
        assert!(buffer.insert_text("12345", Some(4)));
        assert_eq!(buffer.text, "1234");
        assert_eq!(buffer.selection, TextSelection::caret(4));
    }

    #[test]
    fn selection_replacement_and_backspace_delete() {
        let mut buffer = EditBuffer::new("hello world");
        buffer.selection = TextSelection::new(0, 5);
        assert_eq!(buffer.selected_text(), "hello");
        assert!(buffer.insert_text("hi", None));
        assert_eq!(buffer.text, "hi world");
        assert_eq!(buffer.selection, TextSelection::caret(2));
        buffer.selection = TextSelection::new(3, 8);
        assert!(buffer.delete(None));
        assert_eq!(buffer.text, "hi ");
        buffer.selection.collapse(1);
        assert!(buffer.delete(None));
        assert_eq!(buffer.text, "h ");
        assert!(buffer.backspace(None));
        assert_eq!(buffer.text, " ");
    }

    #[test]
    fn move_home_end_and_word_boundaries() {
        let mut buffer = EditBuffer::new("hello big 世界\nsecond line");
        buffer.selection.collapse(0);
        buffer.move_right(false, true);
        assert_eq!(buffer.selection.head, 5);
        buffer.move_right(false, true);
        assert_eq!(buffer.selection.head, 9);
        buffer.move_right(false, true);
        assert_eq!(buffer.selection.head, 16);
        buffer.move_right(false, true);
        assert_eq!(buffer.selection.head, 23);
        buffer.move_left(false, true);
        assert_eq!(buffer.selection.head, 17);
        buffer.move_end(false);
        assert_eq!(buffer.selection.head, 28);
        buffer.move_home(false);
        assert_eq!(buffer.selection.head, 17);
        buffer.selection.collapse(0);
        buffer.move_end(false);
        assert_eq!(buffer.selection.head, 16);
        buffer.move_caret_to(17, false);
        buffer.move_home(false);
        assert_eq!(buffer.selection.head, 17);
        buffer.move_end(false);
        assert_eq!(buffer.selection.head, buffer.text.len());
    }

    #[test]
    fn shift_arrows_and_vertical_navigation() {
        let mut buffer = EditBuffer::new("abcd\nxy\nlonger");
        buffer.selection.collapse(4);
        buffer.move_right(true, false);
        assert_eq!(buffer.selection.range(), 4..5);
        assert!(!buffer.selection.is_reversed());
        buffer.move_left(true, false);
        assert_eq!(buffer.selection.range(), 4..4);
        buffer.move_left(true, false);
        assert_eq!(buffer.selection.range(), 3..4);
        buffer.selection.collapse(2);
        assert!(apply_edit_key(
            &mut buffer,
            EditKey::Down,
            false,
            false,
            true,
            None
        ));
        assert_eq!(buffer.selection.head, 7); // line 2 column 2 -> "xy" end
        buffer.selection.collapse(1);
        assert!(apply_edit_key(
            &mut buffer,
            EditKey::Down,
            false,
            false,
            true,
            None
        ));
        assert_eq!(buffer.selection.head, 6);
        assert!(apply_edit_key(
            &mut buffer,
            EditKey::Down,
            false,
            false,
            true,
            None
        ));
        assert_eq!(buffer.selection.head, 9);
        assert!(!apply_edit_key(
            &mut buffer,
            EditKey::Down,
            false,
            false,
            true,
            None
        ));
        assert!(!apply_edit_key(
            &mut buffer,
            EditKey::Up,
            false,
            false,
            false,
            None
        ));
    }

    #[test]
    fn enter_inserts_newline_only_in_multiline() {
        let mut multiline = EditBuffer::new("a中");
        assert!(apply_edit_key(
            &mut multiline,
            EditKey::Enter,
            false,
            false,
            true,
            None
        ));
        assert_eq!(multiline.text, "a中\n");
        let mut single = EditBuffer::new("a");
        assert!(!apply_edit_key(
            &mut single,
            EditKey::Enter,
            false,
            false,
            false,
            None
        ));
        assert_eq!(single.text, "a");
    }

    #[test]
    fn ime_marking_tracks_utf16_ranges_and_unmark() {
        let mut buffer = EditBuffer::new("ab");
        buffer.selection.collapse(1);
        assert!(buffer.replace_and_mark(1..1, "ni", Some(0..2), None));
        assert_eq!(buffer.text, "anib");
        assert_eq!(buffer.marked_range(), Some(1..3));
        assert_eq!(buffer.marked_utf16_range(), Some(1..3));
        assert_eq!(buffer.selection, TextSelection::new(1, 3));
        // Composition update replaces the previous marked range.
        assert!(buffer.replace_and_mark(1..3, "你", None, None));
        assert_eq!(buffer.text, "a你b");
        assert_eq!(buffer.marked_range(), Some(1..4));
        buffer.unmark();
        assert_eq!(buffer.marked_range(), None);
        assert_eq!(buffer.selection, TextSelection::caret(4));
    }

    #[test]
    fn ime_marked_range_handles_surrogate_pairs_and_selection_within() {
        let mut buffer = EditBuffer::new("x");
        buffer.selection.collapse(1);
        assert!(buffer.replace_and_mark(1..1, "a😀b", Some(1..3), None));
        assert_eq!(buffer.text, "xa😀b");
        // selected_within = UTF-16 1..3 (emoji uses two UTF-16 code units).
        let range = buffer.selection.range();
        assert_eq!(&buffer.text[range], "😀");
        assert_eq!(buffer.marked_range(), Some(1..7));
    }

    #[test]
    fn select_word_and_line_at() {
        let mut buffer = EditBuffer::new("one two\nthree");
        buffer.select_word_at(5);
        assert_eq!(buffer.selected_text(), "two");
        buffer.select_word_at(3);
        assert_eq!(buffer.selected_text(), " ");
        buffer.select_line_at(10);
        assert_eq!(buffer.selected_text(), "three");
        buffer.select_line_at(1);
        assert_eq!(buffer.selected_text(), "one two\n");
    }

    #[test]
    fn sync_external_only_replaces_on_actual_change() {
        let mut buffer = EditBuffer::new("one");
        assert!(!buffer.sync_external("one"));
        buffer.insert_text("!", None);
        assert_eq!(buffer.text, "one!");
        // Tree value unchanged since last sync => keep local draft.
        assert!(!buffer.sync_external("one"));
        // Host updates tree => accept new value and clamp selection.
        assert!(buffer.sync_external("two"));
        assert_eq!(buffer.text, "two");
        assert_eq!(buffer.selection.head, 3);
    }

    #[test]
    fn sync_external_matches_local_draft_without_clobbering() {
        let mut buffer = EditBuffer::new("abc");
        buffer.select_all();
        buffer.insert_text("xyz", None);
        assert!(!buffer.sync_external("xyz"));
        assert_eq!(buffer.text, "xyz");
        assert_eq!(buffer.selection, TextSelection::caret(3));
    }

    #[test]
    fn grapheme_movement_and_deletion_keep_clusters_intact() {
        // e + combining acute accent is one grapheme cluster.
        let combined = "e\u{301}x";
        assert_eq!(grapheme_next(combined, 0), 3);
        assert_eq!(grapheme_prev(combined, 3), 0);
        assert_eq!(grapheme_prev(combined, 4), 3);
        let mut buffer = EditBuffer::new(combined);
        buffer.move_left(false, false);
        assert_eq!(buffer.selection.head, 3);
        assert!(buffer.backspace(None));
        assert_eq!(buffer.text, "x");
        assert_eq!(buffer.selection.head, 0);
        assert!(buffer.delete(None));
        assert_eq!(buffer.text, "");

        // ZWJ family emoji and regional-indicator flag stay one cluster.
        let family = "👨‍👩‍👧‍👦";
        let flag = "🇨🇳";
        let text = format!("a{family}{flag}b");
        let after_a = 1;
        let after_family = after_a + family.len();
        let after_flag = after_family + flag.len();
        assert_eq!(grapheme_next(&text, after_a), after_family);
        assert_eq!(grapheme_next(&text, after_family), after_flag);
        assert_eq!(grapheme_prev(&text, after_flag), after_family);
        assert_eq!(grapheme_prev(&text, after_family), after_a);

        let mut buffer = EditBuffer::new(text);
        buffer.move_left(false, false);
        assert_eq!(buffer.selection.head, after_flag);
        buffer.move_left(false, false);
        assert_eq!(buffer.selection.head, after_family);
        buffer.backspace(None);
        assert_eq!(buffer.text, format!("a{flag}b"));
    }

    #[test]
    fn set_text_replaces_draft_resets_selection_and_unmarks_ime() {
        let mut buffer = EditBuffer::new("old");
        buffer.replace_and_mark(0..3, "compose", None, None);
        assert!(buffer.marked.is_some());
        assert!(buffer.set_text("new value", None));
        assert_eq!(buffer.text, "new value");
        assert_eq!(buffer.selection, TextSelection::caret(9));
        assert_eq!(buffer.marked, None);
        // Re-applying the same value still resets selection and unmarks.
        buffer.replace_and_mark(0..9, "new value", None, None);
        assert!(buffer.marked.is_some());
        buffer.move_home(false);
        assert!(!buffer.set_text("new value", None));
        assert_eq!(buffer.selection, TextSelection::caret(9));
        assert_eq!(buffer.marked, None);
        // Optional max_chars is enforced.
        let mut limited = EditBuffer::new("ab");
        assert!(limited.set_text("abcdef", Some(4)));
        assert_eq!(limited.text, "abcd");
        assert_eq!(limited.selection, TextSelection::caret(4));
    }
}
