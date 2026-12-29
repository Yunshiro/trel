//! Monochrome vector icons for the Trel icon names.
//!
//! The T0 renderer used text glyph stand-ins; T1 ships inline SVG source for
//! every known icon and renders it through GPUI's `svg()` element (which tints
//! the alpha mask with the text color, so no external asset files are needed).
//! The glyph helpers remain available for callers that still want text fallbacks.

use gpui::{px, AnyElement, Hsla, IntoElement, Styled};

/// Glyph used when an icon name is not recognized.
pub const FALLBACK_GLYPH: &str = "◆";

/// Maps a Trel icon name to a monochrome text glyph.
pub fn glyph(name: &str) -> &'static str {
    match name.trim().to_ascii_lowercase().as_str() {
        "plus" => "+",
        "minus" => "−",
        "search" => "⌕",
        "filter" => "≡",
        "trash" => "⌫",
        "more" | "more-horizontal" => "⋯",
        "more-vertical" => "⋮",
        "refresh" => "↻",
        "x" | "close" => "✕",
        "check" => "✓",
        "pencil" | "edit" => "✎",
        "sliders" | "settings" => "☰",
        "download" => "↓",
        "upload" => "↑",
        "external" => "↗",
        "menu" => "☰",
        "inbox" => "▣",
        "chevron-right" => "›",
        "chevron-left" => "‹",
        "chevron-up" => "⌃",
        "chevron-down" => "⌄",
        "home" => "⌂",
        "user" => "☺",
        "calendar" => "▦",
        "clock" => "◷",
        "star" => "★",
        "info" => "ⓘ",
        "warning" => "⚠",
        "lock" => "▤",
        "mail" => "✉",
        "link" => "↗",
        "copy" => "⧉",
        "play" => "▶",
        "pause" => "❚",
        _ => FALLBACK_GLYPH,
    }
}

/// Returns the glyph plus whether the name was recognized.
pub fn glyph_or_fallback(name: &str) -> (&'static str, bool) {
    let glyph = glyph(name);
    (glyph, glyph != FALLBACK_GLYPH)
}

/// Default icon name used when `IconButton.value` is absent.
pub const DEFAULT_ICON: &str = "plus";

const SVG_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>"#;
const SVG_MINUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M5 12h14"/></svg>"#;
const SVG_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>"#;
const SVG_FILTER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M4 7h16M7 12h10M10 17h4"/></svg>"#;
const SVG_TRASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/></svg>"#;
const SVG_MORE_HORIZONTAL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill='#000'><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>"#;
const SVG_MORE_VERTICAL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill='#000'><circle cx="12" cy="5" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="12" cy="19" r="1.8"/></svg>"#;
const SVG_REFRESH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M20 12a8 8 0 1 1-2.3-5.7L20 8M20 3v5h-5"/></svg>"#;
const SVG_X: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>"#;
const SVG_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 4.5 4.5L19 7"/></svg>"#;
const SVG_PENCIL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M4 20l4-1L19 8l-3-3L5 16l-1 4zM14 7l3 3"/></svg>"#;
const SVG_SLIDERS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h16"/><circle cx="8" cy="6" r="2" fill='#fff'/><circle cx="16" cy="12" r="2" fill='#fff'/><circle cx="10" cy="18" r="2" fill='#fff'/></svg>"#;
const SVG_DOWNLOAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M12 4v11M7 11l5 5 5-5M4 20h16"/></svg>"#;
const SVG_UPLOAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M12 16V5M7 9l5-5 5 5M4 20h16"/></svg>"#;
const SVG_EXTERNAL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M14 4h6v6M20 4l-9 9M10 5H5v14h14v-5"/></svg>"#;
const SVG_MENU: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M4 7h16M4 12h16M4 17h16"/></svg>"#;
const SVG_INBOX: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><path d="M4 5h16v14H4zM4 13h5l1 2h4l1-2h5"/></svg>"#;
const SVG_CHEVRON_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 5 7 7-7 7"/></svg>"#;
const SVG_CHEVRON_LEFT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 5-7 7 7 7"/></svg>"#;
const SVG_CHEVRON_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 15 7-7 7 7"/></svg>"#;
const SVG_CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 9 7 7 7-7"/></svg>"#;
const SVG_HOME: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><path d="m4 11 8-7 8 7v9h-5v-6H9v6H4z"/></svg>"#;
const SVG_USER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><circle cx="12" cy="8" r="4"/><path d="M4 21c1.5-4 4.5-6 8-6s6.5 2 8 6"/></svg>"#;
const SVG_CALENDAR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><rect x="4" y="6" width="16" height="14" rx="2"/><path d="M4 10h16M8 4v4M16 4v4"/></svg>"#;
const SVG_CLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8"/><path d="M12 7v5l3 2"/></svg>"#;
const SVG_STAR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><path d="m12 4 2.5 5 5.5.8-4 3.9.9 5.5L12 16.6 7.1 19.2 8 13.7 4 9.8 9.5 9z"/></svg>"#;
const SVG_INFO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8"/><path d="M12 11v5M12 8h.01"/></svg>"#;
const SVG_WARNING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4 3 20h18zM12 10v5M12 17.5h.01"/></svg>"#;
const SVG_LOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><rect x="5" y="10" width="14" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg>"#;
const SVG_MAIL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><rect x="4" y="5" width="16" height="14" rx="2"/><path d="m4 7 8 6 8-6"/></svg>"#;
const SVG_LINK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linecap="round"><path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/></svg>"#;
const SVG_COPY: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><rect x="8" y="8" width="11" height="11" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/></svg>"#;
const SVG_PLAY: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill='#000'><path d="M7 4v16l13-8z"/></svg>"#;
const SVG_PAUSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill='#000'><rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/></svg>"#;
const SVG_FALLBACK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke='#000' stroke-width="2" stroke-linejoin="round"><path d="m12 4 8 14H4z"/></svg>"#;

/// Maps a Trel icon name to inline SVG markup, or `None` when unknown.
pub fn svg_source(name: &str) -> Option<&'static str> {
    let source = match name.trim().to_ascii_lowercase().as_str() {
        "plus" => SVG_PLUS,
        "minus" => SVG_MINUS,
        "search" => SVG_SEARCH,
        "filter" => SVG_FILTER,
        "trash" => SVG_TRASH,
        "more" | "more-horizontal" => SVG_MORE_HORIZONTAL,
        "more-vertical" => SVG_MORE_VERTICAL,
        "refresh" => SVG_REFRESH,
        "x" | "close" => SVG_X,
        "check" => SVG_CHECK,
        "pencil" | "edit" => SVG_PENCIL,
        "sliders" | "settings" => SVG_SLIDERS,
        "download" => SVG_DOWNLOAD,
        "upload" => SVG_UPLOAD,
        "external" => SVG_EXTERNAL,
        "menu" => SVG_MENU,
        "inbox" => SVG_INBOX,
        "chevron-right" => SVG_CHEVRON_RIGHT,
        "chevron-left" => SVG_CHEVRON_LEFT,
        "chevron-up" => SVG_CHEVRON_UP,
        "chevron-down" => SVG_CHEVRON_DOWN,
        "home" => SVG_HOME,
        "user" => SVG_USER,
        "calendar" => SVG_CALENDAR,
        "clock" => SVG_CLOCK,
        "star" => SVG_STAR,
        "info" => SVG_INFO,
        "warning" => SVG_WARNING,
        "lock" => SVG_LOCK,
        "mail" => SVG_MAIL,
        "link" => SVG_LINK,
        "copy" => SVG_COPY,
        "play" => SVG_PLAY,
        "pause" => SVG_PAUSE,
        _ => return None,
    };
    Some(source)
}

/// SVG markup for `name`, falling back to a neutral warning-triangle mark.
pub fn svg_or_fallback(name: &str) -> &'static str {
    svg_source(name).unwrap_or(SVG_FALLBACK)
}

/// Builds a tinted vector icon element sized to `size` logical pixels.
pub fn icon_element(name: &str, size: f32, color: Hsla) -> AnyElement {
    let source = svg_or_fallback(name);
    gpui::svg()
        .data(source.as_bytes())
        .w(px(size))
        .h(px(size))
        .text_color(color)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_icons_map_to_distinct_glyphs() {
        let names = [
            "plus",
            "search",
            "filter",
            "trash",
            "more",
            "refresh",
            "x",
            "check",
            "pencil",
            "sliders",
            "download",
            "external",
            "menu",
            "inbox",
            "chevron-right",
            "chevron-left",
            "chevron-up",
            "chevron-down",
            "home",
            "user",
            "calendar",
            "clock",
            "star",
            "info",
            "warning",
            "lock",
        ];
        for name in names {
            let (glyph, known) = glyph_or_fallback(name);
            assert!(known, "{name} should be a known icon");
            assert_ne!(glyph, FALLBACK_GLYPH);
        }
        assert_eq!(glyph("plus"), "+");
        assert_eq!(glyph("  PLUS "), "+");
    }

    #[test]
    fn unknown_icons_use_the_neutral_placeholder() {
        let (glyph, known) = glyph_or_fallback("does-not-exist");
        assert!(!known);
        assert_eq!(glyph, FALLBACK_GLYPH);
        assert_eq!(glyph_or_fallback("").0, FALLBACK_GLYPH);
    }

    #[test]
    fn vector_svg_icons_cover_known_names_and_fall_back() {
        for name in ["plus", "search", "trash", "check", "chevron-down", "copy"] {
            let source = svg_source(name).unwrap_or_else(|| panic!("missing SVG for {name}"));
            assert!(source.starts_with("<svg"), "{name} should be inline SVG");
        }
        assert!(svg_source("does-not-exist").is_none());
        assert_eq!(svg_or_fallback("does-not-exist"), SVG_FALLBACK);
        assert!(SVG_FALLBACK.starts_with("<svg"));
    }
}
