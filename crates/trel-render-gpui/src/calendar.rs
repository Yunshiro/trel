//! Minimal calendar math for native `DatePicker` rendering.
//!
//! Dates are stored in the semantic tree as `YYYY-MM-DD`; this module converts
//! them to a month grid without pulling in a date/time crate.

/// A parsed civil date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl CivilDate {
    /// Parses strict `YYYY-MM-DD` dates (including leap-year validation).
    pub fn parse(input: &str) -> Option<Self> {
        let mut parts = input.trim().split('-');
        let year = parts.next()?.parse::<i32>().ok()?;
        let month = parts.next()?.parse::<u8>().ok()?;
        let day = parts.next()?.parse::<u8>().ok()?;
        if parts.next().is_some() || !(1..=12).contains(&month) {
            return None;
        }
        if day == 0 || day > days_in_month(year, month) {
            return None;
        }
        Some(Self { year, month, day })
    }

    pub fn format(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Days since 1970-01-01 (Howard Hinnant's civil calendar algorithm).
    pub fn days_since_epoch(self) -> i64 {
        let year = i64::from(self.year) - if self.month <= 2 { 1 } else { 0 };
        let era = if year >= 0 { year } else { year - 399 } / 400;
        let yoe = year - era * 400;
        let month = i64::from(self.month);
        let doy =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// Weekday with Monday = 0 .. Sunday = 6.
    pub fn weekday_monday_zero(self) -> usize {
        // 1970-01-01 was Thursday (index 3 with Monday = 0).
        ((self.days_since_epoch() + 3).rem_euclid(7)) as usize
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Parses a `YYYY-MM` month token.
pub fn parse_year_month(input: &str) -> Option<(i32, u8)> {
    let mut parts = input.trim().split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    Some((year, month))
}

/// One cell in a month grid; `day == None` for leading/trailing padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarCell {
    pub date: Option<CivilDate>,
}

/// Builds a Monday-first month grid (whole weeks covering the month).
pub fn month_grid(year: i32, month: u8) -> Vec<CalendarCell> {
    if !(1..=12).contains(&month) {
        return Vec::new();
    }
    let first = CivilDate {
        year,
        month,
        day: 1,
    };
    let lead = first.weekday_monday_zero();
    let total = days_in_month(year, month) as usize;
    let mut cells = Vec::with_capacity((lead + total).div_ceil(7) * 7);
    for _ in 0..lead {
        cells.push(CalendarCell { date: None });
    }
    for day in 1..=total {
        cells.push(CalendarCell {
            date: Some(CivilDate {
                year,
                month,
                day: day as u8,
            }),
        });
    }
    while cells.len() % 7 != 0 {
        cells.push(CalendarCell { date: None });
    }
    cells
}

/// Chooses the displayed month for a DatePicker value/token pair.
pub fn picker_month(value: Option<&str>, month_token: Option<&str>) -> (i32, u8) {
    if let Some(date) = value.and_then(CivilDate::parse) {
        return (date.year, date.month);
    }
    if let Some((year, month)) = month_token.and_then(parse_year_month) {
        return (year, month);
    }
    (2026, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates_dates() {
        assert_eq!(
            CivilDate::parse("2026-12-25"),
            Some(CivilDate {
                year: 2026,
                month: 12,
                day: 25
            })
        );
        assert_eq!(CivilDate::parse("2024-02-29").map(|d| d.day), Some(29));
        assert_eq!(CivilDate::parse("2026-02-29"), None);
        assert_eq!(CivilDate::parse("2026-13-01"), None);
        assert_eq!(CivilDate::parse("2026-12-25 extra"), None);
        assert_eq!(CivilDate::parse("bad"), None);
        assert_eq!(
            CivilDate::parse("2026-12-25").unwrap().format(),
            "2026-12-25"
        );
    }

    #[test]
    fn weekdays_and_month_grid_follow_calendar() {
        // 2026-12-25 is a Friday (Monday = 0 => 4).
        assert_eq!(
            CivilDate::parse("2026-12-25")
                .unwrap()
                .weekday_monday_zero(),
            4
        );
        // 1970-01-01 was a Thursday.
        assert_eq!(
            CivilDate::parse("1970-01-01")
                .unwrap()
                .weekday_monday_zero(),
            3
        );
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2100));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 4), 30);
        let grid = month_grid(2026, 12);
        assert_eq!(grid.len() % 7, 0);
        let first = grid.iter().position(|cell| cell.date.is_some()).unwrap();
        assert_eq!(first, 1); // 2026-12-01 is Tuesday.
        assert_eq!(grid.iter().filter_map(|cell| cell.date).count(), 31);
        assert_eq!(month_grid(2026, 13), Vec::new());
        assert_eq!(parse_year_month("2026-02"), Some((2026, 2)));
        assert_eq!(parse_year_month("2026-2-1"), None);
        assert_eq!(picker_month(Some("2024-02-29"), Some("2020-01")), (2024, 2));
        assert_eq!(picker_month(Some("bad"), Some("2020-05")), (2020, 5));
        assert_eq!(picker_month(None, None), (2026, 1));
    }
}
