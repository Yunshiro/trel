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

/// Placeholder to keep the `Role` import used for future callers.
pub fn is_synthesized_control(role: Role) -> bool {
    matches!(
        role,
        Role::Pagination | Role::Calendar | Role::DatePicker | Role::Rating
    )
}
