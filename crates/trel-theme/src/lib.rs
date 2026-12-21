//! `trel-theme`: the built-in design system tokens.
//!
//! MVP encodes the "Vercel Geist Light" language — Pure Daylight Canvas, 6-step neutral
//! grayscale, 1px hairlines, tight-tracked display type, solid-ink CTAs — as typed
//! constants plus the CSS custom properties consumed by the HTML preview renderer.

/// Human-readable name of the active design language.
pub const THEME_NAME: &str = "Vercel Geist Light";

// ---- Colors (99% achromatic; the only chromatic token is the 6px signal dot) ----------------
pub const BG_CANVAS: &str = "#FFFFFF";
pub const BG_SUBTLE: &str = "#FAFAFA";
pub const BG_HOVER: &str = "#F5F5F5";
pub const INK_PRIMARY: &str = "#171717";
pub const INK_SECONDARY: &str = "#666666";
pub const INK_MUTED: &str = "#8F8F8F";
pub const BORDER_HAIRLINE: &str = "#EAEAEA";
pub const BORDER_STRONG: &str = "#D4D4D4";
pub const BTN_BG: &str = "#171717";
pub const BTN_INK: &str = "#FFFFFF";
pub const BTN_HOVER: &str = "#383838";
/// Strictly `< 1%` surface area: live / active status micro-dot only.
pub const ACCENT_DOT: &str = "#0070F3";

// ---- Type ----------------------------------------------------------------------------------
pub const FONT_DISPLAY: &str =
    "'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif";
pub const FONT_BODY: &str =
    "'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif";
pub const FONT_MONO: &str = "'Geist Mono', ui-monospace, 'SF Mono', 'Menlo', 'Consolas', monospace";

// ---- Geometry / elevation ------------------------------------------------------------------
pub const RADIUS_SM: &str = "6px";
pub const RADIUS_MD: &str = "8px";
pub const RADIUS_LG: &str = "12px";
pub const SHADOW_WHISPER: &str = "0 1px 2px rgba(0, 0, 0, 0.03)";
pub const SHADOW_DIALOG: &str = "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)";

/// All tokens as `(css-variable, value)` pairs, in stable order.
pub fn tokens() -> Vec<(&'static str, &'static str)> {
    vec![
        ("--bg-canvas", BG_CANVAS),
        ("--bg-subtle", BG_SUBTLE),
        ("--bg-hover", BG_HOVER),
        ("--ink-primary", INK_PRIMARY),
        ("--ink-secondary", INK_SECONDARY),
        ("--ink-muted", INK_MUTED),
        ("--border-hairline", BORDER_HAIRLINE),
        ("--border-strong", BORDER_STRONG),
        ("--btn-bg", BTN_BG),
        ("--btn-ink", BTN_INK),
        ("--btn-hover", BTN_HOVER),
        ("--accent-dot", ACCENT_DOT),
        ("--font-display", FONT_DISPLAY),
        ("--font-body", FONT_BODY),
        ("--font-mono", FONT_MONO),
        ("--radius-sm", RADIUS_SM),
        ("--radius-md", RADIUS_MD),
        ("--radius-lg", RADIUS_LG),
        ("--shadow-whisper", SHADOW_WHISPER),
        ("--shadow-dialog", SHADOW_DIALOG),
        ("--focus-halo", "0 0 0 3px rgba(23, 23, 23, 0.08)"),
        ("--ease", "cubic-bezier(0.2, 0.8, 0.2, 1)"),
    ]
}

/// Dark theme overrides matching the same variable names as [`tokens`].
pub fn tokens_dark() -> Vec<(&'static str, &'static str)> {
    vec![
        ("--bg-canvas", "#0A0A0A"),
        ("--bg-subtle", "#111111"),
        ("--bg-hover", "#1C1C1C"),
        ("--ink-primary", "#EDEDED"),
        ("--ink-secondary", "#A1A1A1"),
        ("--ink-muted", "#737373"),
        ("--border-hairline", "#262626"),
        ("--border-strong", "#3F3F3F"),
        ("--btn-bg", "#EDEDED"),
        ("--btn-ink", "#0A0A0A"),
        ("--btn-hover", "#D4D4D4"),
        ("--accent-dot", "#3B9EFF"),
        ("--font-display", FONT_DISPLAY),
        ("--font-body", FONT_BODY),
        ("--font-mono", FONT_MONO),
        ("--radius-sm", RADIUS_SM),
        ("--radius-md", RADIUS_MD),
        ("--radius-lg", RADIUS_LG),
        ("--shadow-whisper", "0 1px 2px rgba(0, 0, 0, 0.25)"),
        (
            "--shadow-dialog",
            "0 1px 2px rgba(0, 0, 0, 0.3), 0 16px 40px rgba(0, 0, 0, 0.45)",
        ),
        ("--focus-halo", "0 0 0 3px rgba(237, 237, 237, 0.14)"),
        ("--ease", "cubic-bezier(0.2, 0.8, 0.2, 1)"),
    ]
}

/// CSS custom properties block (`:root { ... }`) for embedding in rendered documents.
pub fn css_variables() -> String {
    let mut out = String::from(":root {\n");
    for (name, value) in tokens() {
        out.push_str("  ");
        out.push_str(name);
        out.push_str(": ");
        out.push_str(value);
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

/// Scoped dark-theme variables for `body.trel--dark`.
pub fn css_variables_dark() -> String {
    let mut out = String::from("body.trel--dark {\n  color-scheme: dark;\n");
    for (name, value) in tokens_dark() {
        out.push_str("  ");
        out.push_str(name);
        out.push_str(": ");
        out.push_str(value);
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_tokens_cover_light_variable_names() {
        let light: Vec<&str> = tokens().iter().map(|(name, _)| *name).collect();
        let dark: Vec<&str> = tokens_dark().iter().map(|(name, _)| *name).collect();
        assert_eq!(light, dark);
        assert!(css_variables_dark().contains("--bg-canvas: #0A0A0A"));
    }

    #[test]
    fn tokens_cover_design_md_palette() {
        let css = css_variables();
        for needle in [
            "--bg-canvas: #FFFFFF",
            "--bg-subtle: #FAFAFA",
            "--bg-hover: #F5F5F5",
            "--ink-primary: #171717",
            "--ink-secondary: #666666",
            "--ink-muted: #8F8F8F",
            "--border-hairline: #EAEAEA",
            "--border-strong: #D4D4D4",
            "--btn-bg: #171717",
            "--btn-ink: #FFFFFF",
            "--accent-dot: #0070F3",
            "--radius-sm: 6px",
            "--radius-md: 8px",
            "--radius-lg: 12px",
        ] {
            assert!(css.contains(needle), "missing token `{needle}`");
        }
    }

    #[test]
    fn banned_fonts_are_not_referenced() {
        let css = css_variables();
        assert!(!css.contains("Inter"));
        assert!(css.contains("'Geist'"));
        assert!(css.contains("'Geist Mono'"));
        assert!(css.contains("'Noto Sans SC'"));
    }
}
