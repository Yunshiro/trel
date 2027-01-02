//! Shared pure geometry for synthesized controls (pagination, calendar,
//! rating) so scene painting and input hit-testing stay in lockstep.

use trel_core::{Node, Role};

use crate::content;
use crate::types::{Point, Rect};

/// Padding inside the date-picker card (`.trel-datepicker`).
pub const CALENDAR_PADDING: f32 = 16.0;
/// Gap between the header, grid, and footer.
pub const CALENDAR_GAP: f32 = 12.0;
/// Header/nav button height.
pub const CALENDAR_HEAD_H: f32 = 28.0;
/// Weekday label row height (mono 10px * 1.5 + 4px padding).
pub const CALENDAR_WEEK_H: f32 = 19.0;
/// Day cell height.
pub const CALENDAR_DAY_H: f32 = 30.0;
/// Grid gap between rows/columns.
pub const CALENDAR_CELL_GAP: f32 = 2.0;
/// Footer line height (mono 10.5px * 1.5).
pub const CALENDAR_FOOT_H: f32 = 15.75;

pub const PAGINATION_BUTTON_W: f32 = 30.0;
pub const PAGINATION_BUTTON_H: f32 = 30.0;
pub const PAGINATION_GAP: f32 = 4.0;

pub const RATING_STAR: f32 = 28.0;
pub const RATING_GAP: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaginationHit {
    Prev(u32),
    Page(u32),
    Next(u32),
}

/// Parses `pages=` from the description (default 1) and the current page from
/// `value` (default 1, clamped). Supports legacy `"page,total"` values.
pub fn pagination_model(node: &Node) -> (u32, u32) {
    let props = node.compile_props();
    let mut pages = props.int("pages").unwrap_or(1).max(1);
    let mut current = 1u32;
    if let Some(raw) = node
        .value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if let Some((page_raw, total_raw)) = raw.split_once(',') {
            if let Ok(page) = page_raw.trim().parse::<u32>() {
                current = page;
            }
            if props.int("pages").is_none() {
                if let Ok(total) = total_raw.trim().parse::<u32>() {
                    pages = total.max(1);
                }
            }
        } else if let Ok(page) = raw.parse::<u32>() {
            current = page;
        }
    }
    (pages, current.clamp(1, pages))
}

/// Lays out pagination buttons (prev, pages 1..=pages, next) inside `rect`,
/// wrapping at `rect.width`. Every button has an associated hit/arg.
pub fn pagination_layout(node: &Node, rect: Rect) -> Vec<(Rect, PaginationHit)> {
    let (pages, current) = pagination_model(node);
    let total = pages + 2;
    let max_per_row = (((rect.width + PAGINATION_GAP) / (PAGINATION_BUTTON_W + PAGINATION_GAP))
        .floor()
        .max(1.0)) as usize;
    let mut hits = Vec::with_capacity(total as usize);
    for index in 0..total {
        let row = index as usize / max_per_row;
        let col = index as usize % max_per_row;
        let x = rect.x + col as f32 * (PAGINATION_BUTTON_W + PAGINATION_GAP);
        let y = rect.y + row as f32 * (PAGINATION_BUTTON_H + PAGINATION_GAP);
        let button = Rect::new(x, y, PAGINATION_BUTTON_W, PAGINATION_BUTTON_H);
        let hit = match index {
            0 => PaginationHit::Prev(current.saturating_sub(1).max(1)),
            n if n == total - 1 => PaginationHit::Next((current + 1).min(pages)),
            n => PaginationHit::Page(n),
        };
        hits.push((button, hit));
    }
    hits
}

pub fn pagination_hit(node: &Node, rect: Rect, point: Point) -> Option<PaginationHit> {
    pagination_layout(node, rect)
        .into_iter()
        .find_map(|(button, hit)| button.contains(point).then_some(hit))
}

/// Calendar month (`value` date, else `month=YYYY-MM`, else 2026-01).
pub fn calendar_month(node: &Node) -> (i32, u32) {
    if let Some((year, month, _)) = node.value.as_deref().and_then(content::parse_iso_date) {
        return (year, month);
    }
    if let Some(month) = node.value.as_deref().and_then(content::parse_year_month) {
        return month;
    }
    if let Some(description) = node.description.as_deref() {
        for token in description.split_whitespace() {
            for prefix in ["month=", "selected="] {
                if let Some(raw) = token.strip_prefix(prefix) {
                    if let Some((year, month)) = content::parse_year_month(raw) {
                        return (year, month);
                    }
                }
            }
        }
    }
    (2026, 1)
}

pub fn calendar_selected(node: &Node) -> Option<(i32, u32, u32)> {
    node.value.as_deref().and_then(content::parse_iso_date)
}

fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

fn first_weekday_monday(year: i32, month: u32) -> u32 {
    // 1970-01-01 was Thursday (Monday = 3).
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m as i32;
    let doy = (153 * mp + 2) / 5 + 1 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    (days + 3).rem_euclid(7) as u32
}

fn rows_for_month(year: i32, month: u32) -> u32 {
    let blanks = first_weekday_monday(year, month);
    let days = content::days_in_month(year, month);
    (blanks + days).div_ceil(7).max(1)
}

/// Preferred card height for the current month and optional selected footer.
pub fn calendar_preferred_height(node: &Node) -> f32 {
    let (year, month) = calendar_month(node);
    let rows = rows_for_month(year, month) as f32;
    let grid_h = CALENDAR_WEEK_H
        + CALENDAR_CELL_GAP
        + rows * CALENDAR_DAY_H
        + (rows - 1.0) * CALENDAR_CELL_GAP;
    let footer = if calendar_selected(node).is_some() {
        CALENDAR_GAP + CALENDAR_FOOT_H
    } else {
        0.0
    };
    CALENDAR_PADDING * 2.0 + CALENDAR_HEAD_H + CALENDAR_GAP + grid_h + footer
}

#[derive(Clone, Debug)]
pub struct CalendarDay {
    pub rect: Rect,
    pub day: u32,
    pub iso: String,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct CalendarGeometry {
    pub year: i32,
    pub month: u32,
    pub prev: Rect,
    pub next: Rect,
    pub prev_arg: String,
    pub next_arg: String,
    pub title: Rect,
    pub weekdays: [Rect; 7],
    pub days: Vec<CalendarDay>,
    pub footer: Option<Rect>,
}

pub fn calendar_layout(node: &Node, rect: Rect) -> CalendarGeometry {
    let (year, month) = calendar_month(node);
    let selected = calendar_selected(node);
    let inset = rect.inset(CALENDAR_PADDING);
    let inner = Rect::new(
        inset.x.max(rect.x),
        inset.y.max(rect.y),
        inset.width.max(0.0).min(rect.width),
        inset.height.max(0.0).min(rect.height),
    );
    let nav = CALENDAR_HEAD_H;
    let prev = Rect::new(inner.x, inner.y, nav, nav);
    let next = Rect::new(inner.right() - nav, inner.y, nav, nav);
    let title = Rect::new(
        prev.right() + 8.0,
        inner.y,
        (next.x - prev.right() - 16.0).max(0.0),
        nav,
    );
    let (prev_year, prev_month) = shift_month(year, month, -1);
    let (next_year, next_month) = shift_month(year, month, 1);
    let prev_arg = format!("{prev_year:04}-{prev_month:02}-01");
    let next_arg = format!("{next_year:04}-{next_month:02}-01");
    let cell_w = ((inner.width - CALENDAR_CELL_GAP * 6.0) / 7.0).max(1.0);
    let grid_y = inner.y + CALENDAR_HEAD_H + CALENDAR_GAP;
    let mut weekdays = [Rect::ZERO; 7];
    for (col, slot) in weekdays.iter_mut().enumerate() {
        *slot = Rect::new(
            inner.x + col as f32 * (cell_w + CALENDAR_CELL_GAP),
            grid_y,
            cell_w,
            CALENDAR_WEEK_H,
        );
    }
    let days_y = grid_y + CALENDAR_WEEK_H + CALENDAR_CELL_GAP;
    let blanks = first_weekday_monday(year, month) as usize;
    let total_days = content::days_in_month(year, month);
    let mut days = Vec::with_capacity(total_days as usize);
    for day in 1..=total_days {
        let slot = blanks + (day as usize - 1);
        let row = slot / 7;
        let col = slot % 7;
        let day_rect = Rect::new(
            inner.x + col as f32 * (cell_w + CALENDAR_CELL_GAP),
            days_y + row as f32 * (CALENDAR_DAY_H + CALENDAR_CELL_GAP),
            cell_w,
            CALENDAR_DAY_H,
        );
        let iso = format!("{year:04}-{month:02}-{day:02}");
        days.push(CalendarDay {
            rect: day_rect,
            day,
            selected: selected == Some((year, month, day)),
            iso,
        });
    }
    let rows = rows_for_month(year, month) as f32;
    let grid_bottom = days_y + rows * CALENDAR_DAY_H + (rows - 1.0) * CALENDAR_CELL_GAP;
    let footer = selected.map(|_| {
        Rect::new(
            inner.x,
            grid_bottom + CALENDAR_GAP,
            inner.width,
            CALENDAR_FOOT_H,
        )
    });
    CalendarGeometry {
        year,
        month,
        prev,
        next,
        prev_arg,
        next_arg,
        title,
        weekdays,
        days,
        footer,
    }
}

/// Calendar sub-target under `point`, with its `data-trel-arg`.
pub fn calendar_hit(node: &Node, rect: Rect, point: Point) -> Option<(ActionKind, String)> {
    let geometry = calendar_layout(node, rect);
    if geometry.prev.contains(point) {
        return Some((ActionKind::Nav, geometry.prev_arg));
    }
    if geometry.next.contains(point) {
        return Some((ActionKind::Nav, geometry.next_arg));
    }
    geometry.days.into_iter().find_map(|day| {
        day.rect
            .contains(point)
            .then_some((ActionKind::Day, day.iso))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Nav,
    Day,
}

/// Rating max (`max` prop/description) clamped to 1..=10, default 5.
pub fn rating_max(node: &Node) -> usize {
    let props = node.compile_props();
    let prop = props
        .int("max")
        .map(|value| value as usize)
        .or_else(|| {
            node.description
                .as_deref()
                .unwrap_or("")
                .split_whitespace()
                .find_map(|token| token.strip_prefix("max="))
                .and_then(|raw| raw.parse::<usize>().ok())
        })
        .unwrap_or(5);
    prop.clamp(1, 10)
}

/// Rating value parsed from `value` (ignoring any legacy `/max` suffix).
pub fn rating_value(node: &Node) -> f32 {
    let raw = node.value.as_deref().unwrap_or("").trim();
    let main = raw
        .split_once('/')
        .map(|(left, _)| left.trim())
        .unwrap_or(raw);
    main.parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .max(0.0)
}

pub fn rating_preferred_width(node: &Node) -> f32 {
    let max = rating_max(node) as f32;
    max * RATING_STAR + (max - 1.0).max(0.0) * RATING_GAP
}

/// 28x28 star button rectangles laid out inline from `rect.x`, vertically
/// centered in `rect`.
pub fn rating_layout(node: &Node, rect: Rect) -> Vec<Rect> {
    let max = rating_max(node);
    let total = max as f32 * RATING_STAR + (max.saturating_sub(1)) as f32 * RATING_GAP;
    let start_x = if total <= rect.width + 0.01 {
        rect.x
    } else {
        rect.x + (rect.width - total) / 2.0
    };
    let y = rect.y + ((rect.height - RATING_STAR) / 2.0).max(0.0);
    (0..max)
        .map(|index| {
            Rect::new(
                start_x + index as f32 * (RATING_STAR + RATING_GAP),
                y,
                RATING_STAR,
                RATING_STAR,
            )
        })
        .collect()
}

/// Star index (1-based) under `point`.
pub fn rating_hit(node: &Node, rect: Rect, point: Point) -> Option<usize> {
    rating_layout(node, rect)
        .into_iter()
        .position(|star| star.contains(point))
        .map(|index| index + 1)
}

/// Active stars use the strict `index <= value` threshold (1-based).
pub fn rating_active(value: f32, index_one_based: usize) -> bool {
    value >= index_one_based as f32
}

const CAROUSEL_BUTTON_SIZE: f32 = 28.0;
const CAROUSEL_BUTTON_INSET: f32 = 8.0;
const CAROUSEL_DOT_SIZE: f32 = 6.0;
const CAROUSEL_DOT_GAP: f32 = 6.0;

/// Child-button geometry for a Carousel (previous/next nav and slide dots).
#[derive(Clone, Debug, PartialEq)]
pub struct CarouselControls {
    pub prev: Option<Rect>,
    pub next: Option<Rect>,
    pub dots: Vec<Rect>,
    pub active: usize,
}

pub fn carousel_layout(node: &Node, rect: Rect) -> CarouselControls {
    let count = node.children.len();
    let active = {
        let raw = node.value.as_deref().unwrap_or("").trim();
        raw.parse::<i32>()
            .ok()
            .unwrap_or(0)
            .clamp(0, count.saturating_sub(1) as i32) as usize
    };
    if count <= 1 {
        return CarouselControls {
            prev: None,
            next: None,
            dots: Vec::new(),
            active,
        };
    }
    let button = CAROUSEL_BUTTON_SIZE
        .min((rect.height - 8.0).max(0.0))
        .min((rect.width / 3.0).max(0.0))
        .clamp(12.0, 28.0);
    let cy = rect.center().y - button / 2.0;
    let left = Rect::new(rect.x + CAROUSEL_BUTTON_INSET, cy, button, button);
    let right = Rect::new(
        rect.right() - CAROUSEL_BUTTON_INSET - button,
        cy,
        button,
        button,
    );
    let valid = |r: Rect| r.width >= 12.0 && r.x >= rect.x && r.right() <= rect.right();
    let prev = valid(left).then_some(left);
    let next = valid(right).then_some(right);
    let total = count as f32 * CAROUSEL_DOT_SIZE + (count as f32 - 1.0) * CAROUSEL_DOT_GAP;
    let start_x = rect.center().x - total / 2.0;
    let y = rect.bottom() - 14.0;
    let dots = if y >= rect.y && y + CAROUSEL_DOT_SIZE <= rect.bottom() {
        (0..count)
            .map(|index| {
                Rect::new(
                    start_x + index as f32 * (CAROUSEL_DOT_SIZE + CAROUSEL_DOT_GAP),
                    y,
                    CAROUSEL_DOT_SIZE,
                    CAROUSEL_DOT_SIZE,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    CarouselControls {
        prev,
        next,
        dots,
        active,
    }
}

/// Slide index (0-based) targeted by a Carousel pointer click.
pub fn carousel_hit(node: &Node, rect: Rect, point: Point) -> Option<usize> {
    let count = node.children.len();
    if count <= 1 {
        return None;
    }
    let controls = carousel_layout(node, rect);
    if controls.prev.is_some_and(|prev| prev.contains(point)) {
        return Some((controls.active + count - 1) % count);
    }
    if controls.next.is_some_and(|next| next.contains(point)) {
        return Some((controls.active + 1) % count);
    }
    // Dots are tiny; accept a padded 12px hit target around each dot.
    for (index, dot) in controls.dots.iter().enumerate() {
        if dot.inset(-4.0).contains(point) {
            return Some(index);
        }
    }
    None
}

/// Placeholder to keep the `Role` import used for future callers.
pub fn is_synthesized_control(role: Role) -> bool {
    matches!(
        role,
        Role::Pagination | Role::Calendar | Role::DatePicker | Role::Rating
    )
}

/// Reserved height inside an Upload card for the synthetic icon/title/desc
/// stack (does not include the card's 24px top/bottom padding).
pub fn upload_reserved_height(node: &Node) -> f32 {
    const GAP: f32 = 8.0;
    const ICON: f32 = 22.0;
    const TITLE_H: f32 = 20.25;
    const DESC_H: f32 = 18.0;
    let title = {
        let label = node.label.trim();
        if !label.is_empty() {
            label.to_string()
        } else {
            node.value.as_deref().unwrap_or("").trim().to_string()
        }
    };
    let desc = node
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some();
    let mut height = ICON;
    if !title.is_empty() {
        height += GAP + TITLE_H;
    }
    if desc {
        height += GAP + DESC_H;
    }
    if !node.children.is_empty() {
        // Flex gap before the actions wrapper plus its 8px top margin.
        height += GAP + 8.0;
    }
    height
}

#[derive(Clone, Debug)]
pub struct TagChipGeometry {
    pub rect: Rect,
    pub label: Rect,
    pub remove: Option<Rect>,
    pub tag: String,
    pub index: usize,
}

#[derive(Clone, Debug)]
pub struct TagInputGeometry {
    pub chips: Vec<TagChipGeometry>,
    pub field: Rect,
    pub pending: String,
}

pub const TAG_CHIP_HEIGHT: f32 = 24.0;
pub const TAG_CHIP_RADIUS: f32 = 999.0;
pub const TAG_FIELD_HEIGHT: f32 = 36.0;
pub const TAG_FIELD_MIN_WIDTH: f32 = 96.0;

/// Splits a tag-input value into committed chips and the pending input text.
/// When focused, the last comma-delimited segment is the editable input text.
pub fn tag_value_parts(value: &str, focused: bool) -> (Vec<String>, String) {
    let raw = value.trim_end();
    let mut tags = Vec::new();
    let pending;
    if focused {
        let mut segments = raw.split(',').collect::<Vec<_>>();
        let last = segments.pop().unwrap_or("");
        pending = last.trim().to_string();
        for segment in segments {
            let tag = segment.trim();
            if !tag.is_empty() && !tags.iter().any(|existing| existing == tag) {
                tags.push(tag.to_string());
            }
        }
    } else {
        pending = String::new();
        for segment in raw.split([',', '\n']) {
            let tag = segment.trim();
            if !tag.is_empty() && !tags.iter().any(|existing| existing == tag) {
                tags.push(tag.to_string());
            }
        }
    }
    (tags, pending)
}

fn tag_text_width(tag: &str) -> f32 {
    // Approximate Geist 11.5px advances closely enough for pill sizing; wide
    // glyphs (`m`, `w`) must not be truncated inside a chip.
    tag.chars()
        .map(|ch| match ch {
            'i' | 'l' | 'I' | 'j' | '.' | ',' | '\'' | '!' | '|' | ':' | ';' => 2.8,
            'f' | 't' | 'r' | '(' | ')' | '-' | '/' => 4.2,
            'm' | 'w' | 'M' | 'W' => 10.0,
            ' ' => 3.0,
            ch if ch.is_ascii_uppercase() => 7.6,
            ch if ch.is_ascii() => 6.6,
            _ => 11.5,
        })
        .sum()
}

pub fn tag_chip_width(tag: &str, has_remove: bool) -> f32 {
    // Border-box: padding-left 8 + label + [gap 4 + remove 16] + padding-right 4 + borders 2.
    let base = 8.0 + tag_text_width(tag) + 4.0 + 2.0;
    if has_remove {
        base + 4.0 + 16.0
    } else {
        base
    }
}

/// Lays out wrapped tag chips and the trailing auto-width input field inside
/// the control rectangle.
pub fn tag_input_geometry(
    value: &str,
    focused: bool,
    has_remove: bool,
    rect: Rect,
) -> TagInputGeometry {
    let (tags, pending) = tag_value_parts(value, focused);
    let gap = 8.0f32;
    let max_right = rect.right().max(rect.x);
    let mut rows: Vec<Vec<(usize, f32, f32)>> = Vec::new();
    let mut row_end = rect.x;
    let mut current: Vec<(usize, f32, f32)> = Vec::new();
    let widths: Vec<f32> = tags
        .iter()
        .map(|tag| tag_chip_width(tag, has_remove))
        .collect();
    for (index, width) in widths.iter().enumerate() {
        let width = width.min((rect.width).max(0.0));
        let start = if current.is_empty() {
            rect.x
        } else {
            row_end + gap
        };
        if !current.is_empty() && start + width > max_right + 0.01 {
            rows.push(std::mem::take(&mut current));
            let start = rect.x;
            row_end = start + width;
            current.push((index, start, width));
        } else {
            row_end = start + width;
            current.push((index, start, width));
        }
    }
    if !current.is_empty() {
        rows.push(current);
    }
    // Decide whether the input field fits on the last chip row.
    let last_end = rows
        .last()
        .and_then(|row| row.last())
        .map(|(_, x, width)| x + width)
        .unwrap_or(rect.x);
    let has_chips = !rows.is_empty();
    let gap_before_field = if has_chips { gap } else { 0.0 };
    let remaining = max_right - (last_end + gap_before_field);
    let field_on_last_row = remaining >= TAG_FIELD_MIN_WIDTH;
    if has_chips && !field_on_last_row {
        rows.push(Vec::new());
    }
    let row_count = rows.len().max(1);
    let field_row = if !has_chips {
        0
    } else if field_on_last_row {
        rows.len() - 1
    } else {
        row_count - 1
    };
    let row_heights: Vec<f32> = (0..row_count)
        .map(|row| {
            if row == field_row {
                TAG_FIELD_HEIGHT
            } else {
                TAG_CHIP_HEIGHT
            }
        })
        .collect();
    let mut row_tops = Vec::with_capacity(row_count);
    let mut y = rect.y;
    for height in &row_heights {
        row_tops.push(y);
        y += height + gap;
    }
    let mut chips = Vec::new();
    if has_chips {
        for (row_index, items) in rows.iter().enumerate() {
            for &(index, x, width) in items {
                let row_top = row_tops.get(row_index).copied().unwrap_or(rect.y);
                let row_height = row_heights
                    .get(row_index)
                    .copied()
                    .unwrap_or(TAG_CHIP_HEIGHT);
                let chip_y = row_top + ((row_height - TAG_CHIP_HEIGHT) / 2.0).max(0.0);
                let chip_rect = Rect::new(x, chip_y, width, TAG_CHIP_HEIGHT);
                let remove = has_remove.then(|| {
                    Rect::new(
                        chip_rect.right() - 1.0 - 4.0 - 16.0,
                        chip_rect.y + 4.0,
                        16.0,
                        16.0,
                    )
                });
                let label_width =
                    (chip_rect.width - 8.0 - 4.0 - 2.0 - if has_remove { 4.0 + 16.0 } else { 0.0 })
                        .max(0.0);
                let label = Rect::new(
                    chip_rect.x + 1.0 + 8.0,
                    chip_rect.y,
                    label_width,
                    chip_rect.height,
                );
                chips.push(TagChipGeometry {
                    rect: chip_rect,
                    label,
                    remove,
                    tag: tags[index].clone(),
                    index,
                });
            }
        }
    }
    let field_y = row_tops.get(field_row).copied().unwrap_or(rect.y);
    let field_x = if has_chips && field_on_last_row {
        last_end + gap
    } else {
        rect.x
    };
    let field_width = if has_chips && field_on_last_row {
        (max_right - field_x).max(0.0)
    } else {
        rect.width.max(0.0)
    };
    TagInputGeometry {
        chips,
        field: Rect::new(field_x, field_y, field_width, TAG_FIELD_HEIGHT),
        pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_tag_chips_keep_room_for_their_label() {
        let geometry = tag_input_geometry(
            "alpha, beta, gamma",
            false,
            true,
            Rect::new(0.0, 0.0, 337.0, 36.0),
        );
        let gamma = geometry
            .chips
            .iter()
            .find(|chip| chip.tag == "gamma")
            .expect("gamma chip");
        assert!(
            gamma.label.width >= 39.3,
            "label width {}",
            gamma.label.width
        );
        assert_eq!(geometry.chips.len(), 3);
        assert!(
            geometry.field.width >= 110.0 && geometry.field.right() <= 337.5,
            "field {:?}",
            geometry.field
        );
    }
}
