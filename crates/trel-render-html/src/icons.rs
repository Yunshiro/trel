//! Line icon set and inline status SVG glyphs.

pub(crate) const CHECK_SVG: &str = r#"<svg width="11" height="9" viewBox="0 0 11 9" fill="none" aria-hidden="true"><path d="M1.5 4.5 4.2 7.2 9.5 1.8" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub(crate) const CHEVRON_SVG: &str = r#"<svg width="10" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true"><path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

/// Line icons drawn on a 24px grid with `currentColor`, matching the Geist stroke weight.
pub(crate) fn icon_svg(name: &str, size: u32) -> String {
    let body = match name {
        "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "x" => r#"<path d="M6 6l12 12M18 6 6 18"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="M16.5 16.5 21 21"/>"#,
        "more" => {
            r#"<circle cx="5" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.4" fill="currentColor" stroke="none"/>"#
        }
        "check" => r#"<path d="M5 12.5l4.5 4.5L19 7"/>"#,
        "chevron-down" => r#"<path d="M6 9l6 6 6-6"/>"#,
        "chevron-right" => r#"<path d="M9 6l6 6-6 6"/>"#,
        "pencil" => {
            r#"<path d="M4 20l4.2-.9L19 8.3 15.7 5 5 15.8 4 20z"/><path d="M13.5 7.2l3.3 3.3"/>"#
        }
        "trash" => r#"<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>"#,
        "filter" => r#"<path d="M4 5h16l-6 7v6l-4 2v-8L4 5z"/>"#,
        "sliders" => {
            r#"<path d="M4 7h8M16 7h4M4 17h4M12 17h8"/><circle cx="14" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>"#
        }
        "download" => r#"<path d="M12 4v10M7 10l5 5 5-5M5 20h14"/>"#,
        "upload" => r#"<path d="M12 20V10M7 14l5-5 5 5M5 4h14"/>"#,
        "refresh" => r#"<path d="M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5"/>"#,
        "external" => {
            r#"<path d="M14 4h6v6M20 4l-9 9M10 6H5a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5"/>"#
        }
        "menu" => r#"<path d="M4 7h16M4 12h16M4 17h16"/>"#,
        "inbox" => {
            r#"<path d="M4 13l2.2-7h11.6L20 13v6H4v-6z"/><path d="M4 13h4.6l1.2 2.2h4.4L15.4 13H20"/>"#
        }
        "home" => r#"<path d="M4 11l8-7 8 7"/><path d="M6 10v10h12V10"/>"#,
        "user" => {
            r#"<circle cx="12" cy="8" r="3.5"/><path d="M5 20c1-4 4-5.5 7-5.5S18 16 19 20"/>"#
        }
        "calendar" => {
            r#"<rect x="4" y="6" width="16" height="14" rx="2"/><path d="M8 3v4M16 3v4M4 11h16"/>"#
        }
        "clock" => r#"<circle cx="12" cy="12" r="8"/><path d="M12 7v5l3 2"/>"#,
        "star" => {
            r#"<path d="M12 3.5l2.7 5.4 6 .9-4.3 4.2 1 6-5.4-2.8-5.4 2.8 1-6L3.3 9.8l6-.9L12 3.5z"/>"#
        }
        "info" => r#"<circle cx="12" cy="12" r="8"/><path d="M12 11v5M12 8h.01"/>"#,
        "warning" => r#"<path d="M12 4l8 14H4L12 4z"/><path d="M12 10v4M12 16h.01"/>"#,
        "lock" => {
            r#"<rect x="5" y="10" width="14" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>"#
        }
        "chevron-left" => r#"<path d="M15 6l-6 6 6 6"/>"#,
        "chevron-up" => r#"<path d="M6 15l6-6 6 6"/>"#,
        "arrow-right" => r#"<path d="M5 12h14M13 6l6 6-6 6"/>"#,
        "location" => {
            r#"<path d="M12 21s7-6.2 7-11a7 7 0 1 0-14 0c0 4.8 7 11 7 11z"/><circle cx="12" cy="10" r="2.5"/>"#
        }
        _ => r#"<path d="M5 12h14M12 5v14"/>"#,
    };
    format!(
        r#"<svg width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{body}</svg>"#
    )
}
