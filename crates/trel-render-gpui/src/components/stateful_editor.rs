//! Text shaping helpers shared by the stateful editor element.

use std::ops::Range;

use gpui::{
    px, Font, Hsla, Pixels, Point, SharedString, TextRun, UnderlineStyle, Window, WrappedLine,
};

#[derive(Clone)]
pub(crate) struct InputVisualStyle {
    pub font: Font,
    pub font_size: f32,
    pub line_height: f32,
    pub color: Hsla,
    pub muted_color: Hsla,
    pub selection_color: Hsla,
    pub marked_color: Hsla,
    pub password: bool,
}

pub(crate) fn display_text_for(text: &str, password: bool) -> String {
    if password {
        "•".repeat(text.chars().count())
    } else {
        text.to_string()
    }
}

pub(crate) fn build_input_runs(
    text: &str,
    style: &InputVisualStyle,
    selection: &Range<usize>,
    marked: Option<&Range<usize>>,
) -> Vec<TextRun> {
    let mut boundaries = vec![0, text.len()];
    let push = |boundaries: &mut Vec<usize>, value: usize| {
        if value <= text.len() && text.is_char_boundary(value) {
            boundaries.push(value);
        }
    };
    push(&mut boundaries, selection.start);
    push(&mut boundaries, selection.end);
    if let Some(marked) = marked {
        push(&mut boundaries, marked.start);
        push(&mut boundaries, marked.end);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut runs = Vec::new();
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if end <= start {
            continue;
        }
        let in_selection = start >= selection.start && end <= selection.end;
        let in_marked = marked
            .map(|range| start >= range.start && end <= range.end)
            .unwrap_or(false);
        runs.push(TextRun {
            len: end - start,
            font: style.font.clone(),
            color: style.color,
            background_color: in_selection.then_some(style.selection_color),
            underline: in_marked.then_some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(style.marked_color),
                wavy: false,
            }),
            strikethrough: None,
        });
    }
    runs
}

/// Returns `(x, y)` of the caret relative to the shaped text origin.
pub(crate) fn caret_offset(
    lines: &[WrappedLine],
    caret_byte: usize,
    line_height: f32,
) -> (f32, f32) {
    if lines.is_empty() {
        return (0.0, 0.0);
    }
    let line_height = px(line_height);
    let mut source_start = 0usize;
    let mut y = 0.0f32;
    for (index, line) in lines.iter().enumerate() {
        let line_len = line.len();
        let line_end = source_start + line_len;
        let last = index + 1 == lines.len();
        if caret_byte <= line_end || last {
            let local = caret_byte.saturating_sub(source_start).min(line_len);
            let position = line
                .position_for_index(local, line_height)
                .unwrap_or_else(|| Point::new(px(0.0), px(0.0)));
            return (position.x.as_f32(), y + position.y.as_f32());
        }
        y += line.size(line_height).height.as_f32();
        source_start = line_end + 1;
    }
    (0.0, y)
}

pub(crate) fn hit_test_text_index(
    text: &str,
    style: &InputVisualStyle,
    position: Point<Pixels>,
    wrap_width: Option<Pixels>,
    window: &Window,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let run = TextRun {
        len: text.len(),
        font: style.font.clone(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let Ok(lines) = window.text_system().shape_text(
        SharedString::from(text.to_string()),
        px(style.font_size),
        &[run],
        wrap_width,
        None,
    ) else {
        return 0;
    };
    if lines.is_empty() {
        return 0;
    }
    let line_height = px(style.line_height);
    let y = position.y.as_f32().max(0.0);
    let mut source_start = 0usize;
    let mut line_top = 0.0f32;
    let last_index = lines.len() - 1;
    for (index, line) in lines.iter().enumerate() {
        let height = line.size(line_height).height.as_f32().max(1.0);
        let in_line = y < line_top + height || index == last_index;
        if in_line {
            let local_y = (y - line_top).clamp(0.0, height - 0.5);
            let local_point = Point::new(position.x, px(local_y));
            let local = line
                .closest_index_for_position(local_point, line_height)
                .unwrap_or_else(|index| index)
                .min(line.text.len());
            let mut index = (source_start + local).min(text.len());
            while index > 0 && !text.is_char_boundary(index) {
                index -= 1;
            }
            return index;
        }
        line_top += height;
        source_start += line.text.len() + 1;
    }
    text.len()
}

pub(crate) fn char_index_to_byte(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}
