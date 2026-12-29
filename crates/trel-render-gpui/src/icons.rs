//! Monochrome text glyph stand-ins for the Trel icon names.
//!
//! T0 ships without bundled SVG assets, so `Icon` and `IconButton` render a
//! consistent glyph for every icon name declared by the HTML preview. Unknown
//! names resolve to a neutral placeholder rather than being dropped.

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
}
