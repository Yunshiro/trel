//! Text shaping helpers shared by the stateful editor element.

use std::ops::Range;

use gpui::{
    px, Font, Hsla, Pixels, Point, SharedString, TextRun, UnderlineStyle, Window, WindowTextSystem,
    WrappedLine,
};

/// Single-byte ASCII password mask.
///
/// The view maps logical character offsets into the masked display as
/// `char_count * 1` byte offsets (mirroring the 1-byte ASCII unit), so the mask
/// must stay one byte per character. A multi-byte bullet (`•`) here would
/// misalign selection, composition underlines and caret placement.
pub(crate) const PASSWORD_MASK_CHAR: char = '*';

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
        PASSWORD_MASK_CHAR.to_string().repeat(text.chars().count())
    } else {
        text.to_string()
    }
}

fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn normalize_range(text: &str, range: &Range<usize>) -> Range<usize> {
    let (start, end) = if range.start <= range.end {
        (range.start, range.end)
    } else {
        (range.end, range.start)
    };
    let start = clamp_char_boundary(text, start);
    let end = clamp_char_boundary(text, end);
    start.min(end)..end.max(start)
}

pub(crate) fn build_input_runs(
    text: &str,
    style: &InputVisualStyle,
    selection: &Range<usize>,
    marked: Option<&Range<usize>>,
) -> Vec<TextRun> {
    let selection = normalize_range(text, selection);
    let marked = marked.map(|range| normalize_range(text, range));
    let mut boundaries = vec![0, selection.start, selection.end, text.len()];
    if let Some(marked) = &marked {
        boundaries.push(marked.start);
        boundaries.push(marked.end);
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
            .as_ref()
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
    hit_test_text_index_with(
        window.text_system().as_ref(),
        text,
        style,
        position,
        wrap_width,
    )
}

fn hit_test_text_index_with(
    text_system: &WindowTextSystem,
    text: &str,
    style: &InputVisualStyle,
    position: Point<Pixels>,
    wrap_width: Option<Pixels>,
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
    let Ok(lines) = text_system.shape_text(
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{point, px, NoopTextSystem, TextSystem, WindowTextSystem};

    use super::*;
    use crate::text::{FontStack, BODY_SIZE};

    fn style(password: bool) -> InputVisualStyle {
        InputVisualStyle {
            font: FontStack::parse("'Geist', sans-serif").font(400),
            font_size: BODY_SIZE,
            line_height: 21.0,
            color: gpui::black(),
            muted_color: gpui::black(),
            selection_color: gpui::red(),
            marked_color: gpui::blue(),
            password,
        }
    }

    fn noop_text_system() -> WindowTextSystem {
        WindowTextSystem::new(Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new()))))
    }

    fn shape(
        text_system: &WindowTextSystem,
        text: &str,
        wrap_width: Option<Pixels>,
        line_clamp: Option<usize>,
    ) -> Vec<WrappedLine> {
        let run = TextRun {
            len: text.len(),
            font: FontStack::parse("'Geist'").font(400),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        text_system
            .shape_text(
                SharedString::from(text.to_string()),
                px(BODY_SIZE),
                &[run],
                wrap_width,
                line_clamp,
            )
            .expect("shape text")
            .into_vec()
    }

    #[test]
    fn password_display_uses_single_byte_mask_for_caret_and_selection_mapping() {
        assert_eq!(PASSWORD_MASK_CHAR.len_utf8(), 1);
        assert_eq!(display_text_for("secret", true), "******");
        assert_eq!(display_text_for("密码😀", true), "***");
        assert_eq!(display_text_for("secret", false), "secret");

        let display = display_text_for("secret", true);
        assert_eq!(display.len(), 6);
        let style = style(true);
        // The view maps a logical selection 0..6 to display bytes 0..6.
        let runs = build_input_runs(&display, &style, &(0..6), Some(&(1..3)));
        assert_eq!(
            runs.iter().map(|run| run.len).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(runs
            .iter()
            .all(|run| run.background_color == Some(style.selection_color)));
        assert_eq!(
            runs.iter()
                .filter(|run| run.underline.is_some())
                .map(|run| run.len)
                .sum::<usize>(),
            2
        );

        // Partial selection and composition split the single run at byte offsets.
        let runs = build_input_runs(&display, &style, &(1..3), Some(&(2..5)));
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), display.len());
        assert_eq!(
            runs.iter()
                .filter(|run| run.background_color.is_some())
                .map(|run| run.len)
                .sum::<usize>(),
            2
        );
        assert_eq!(
            runs.iter()
                .filter(|run| run.underline.is_some())
                .map(|run| run.len)
                .sum::<usize>(),
            3
        );
    }

    #[test]
    fn input_runs_keep_utf8_boundaries_for_mixed_cjk_emoji_and_composition() {
        let text = "a中😀b";
        assert_eq!(text.len(), 9);
        let style = style(false);
        let runs = build_input_runs(text, &style, &(1..4), Some(&(4..8)));
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        assert_eq!(runs.len(), 4);
        assert_eq!(runs[0].len, 1);
        assert_eq!(runs[1].len, 3);
        assert_eq!(runs[2].len, 4);
        assert_eq!(runs[3].len, 1);
        assert!(runs[1].background_color.is_some());
        assert!(runs[2].underline.is_some());

        // Reversed/out-of-range ranges are normalized to valid boundaries
        // without panicking or dropping text.
        let reversed = std::ops::Range { start: 8, end: 4 };
        let runs = build_input_runs(text, &style, &reversed, Some(&(99..100)));
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        assert_eq!(
            runs.iter()
                .filter(|run| run.background_color.is_some())
                .map(|run| run.len)
                .sum::<usize>(),
            4
        );
        assert!(runs.iter().all(|run| run.underline.is_none()));

        let empty = build_input_runs("", &style, &(0..0), None);
        assert!(empty.is_empty());
    }

    #[test]
    fn caret_offset_tracks_multiline_and_wrapped_line_height_metrics() {
        let text_system = noop_text_system();
        let line_height = 21.0;
        let lines = shape(&text_system, "ab\n中文", None, None);
        assert_eq!(lines.len(), 2);
        assert_eq!(caret_offset(&[], 0, line_height), (0.0, 0.0));
        let (x, y) = caret_offset(&lines, 0, line_height);
        assert_eq!((x, y), (0.0, 0.0));
        let (x, y) = caret_offset(&lines, 2, line_height);
        assert!(x > 0.0, "caret at end of first line: {x}");
        assert_eq!(y, 0.0);
        let (x, y) = caret_offset(&lines, 3, line_height);
        assert_eq!(x, 0.0);
        assert_eq!(y, line_height);
        let (x, y) = caret_offset(&lines, "ab\n中文".len(), line_height);
        assert!(x > 0.0);
        assert_eq!(y, line_height);

        let lines = shape(&text_system, "abcdefghij", Some(px(30.0)), None);
        assert_eq!(lines.len(), 1);
        let wrapped_rows = lines[0].wrap_boundaries().len() + 1;
        assert!(wrapped_rows >= 2, "expected wrapping, got {wrapped_rows}");
        let expected_height = lines[0].size(px(line_height)).height.as_f32();
        assert!((expected_height - line_height * wrapped_rows as f32).abs() < 0.01);
        let (_, y) = caret_offset(&lines, 10, line_height);
        assert!(
            (y - line_height * (wrapped_rows - 1) as f32).abs() < 0.01,
            "wrapped caret y={y} rows={wrapped_rows}"
        );
    }

    #[test]
    fn hit_test_maps_positions_across_newlines_and_wrapping() {
        let text_system = noop_text_system();
        let style = style(false);
        assert_eq!(
            hit_test_text_index_with(&text_system, "", &style, point(px(0.0), px(0.0)), None),
            0
        );
        let text = "ab\n中文";
        assert_eq!(
            hit_test_text_index_with(&text_system, text, &style, point(px(0.0), px(0.0)), None),
            0
        );
        assert_eq!(
            hit_test_text_index_with(&text_system, text, &style, point(px(400.0), px(0.0)), None),
            2
        );
        assert_eq!(
            hit_test_text_index_with(&text_system, text, &style, point(px(0.0), px(21.0)), None),
            3
        );
        assert_eq!(
            hit_test_text_index_with(&text_system, text, &style, point(px(400.0), px(21.0)), None),
            text.len()
        );

        // Wrapped single logical line: second visual row starts at byte 3.
        let index = hit_test_text_index_with(
            &text_system,
            "abcdefghij",
            &style,
            point(px(0.0), px(21.0)),
            Some(px(30.0)),
        );
        assert_eq!(index, 3);
    }

    #[test]
    fn char_index_to_byte_roundtrips_graphemes_as_chars() {
        let text = "a中😀b";
        assert_eq!(char_index_to_byte(text, 0), 0);
        assert_eq!(char_index_to_byte(text, 1), 1);
        assert_eq!(char_index_to_byte(text, 2), 4);
        assert_eq!(char_index_to_byte(text, 3), 8);
        assert_eq!(char_index_to_byte(text, 4), 9);
        assert_eq!(char_index_to_byte(text, 99), text.len());
    }
}
