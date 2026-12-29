//! Font stacks and the typographic scale shared by all GPUI components.
//!
//! `trel-theme` defines font stacks (`--font-display`, `--font-body`,
//! `--font-mono`) but no pixel sizes, so this module owns the fixed type scale
//! while resolving the family lists from the theme. Every stack appends CJK
//! fallbacks (`Noto Sans SC`, plus `Microsoft YaHei` on Windows) so mixed
//! Latin/CJK labels render with real glyphs on native GPUI backends.

use gpui::{Font, FontFallbacks, FontWeight, SharedString};

use crate::theme::{Color, ResolvedTheme};

/// GPUI's sentinel family name for the platform system UI font.
pub const SYSTEM_UI_FONT: &str = ".SystemUIFont";
/// Primary CJK fallback required on every platform.
pub const NOTO_SANS_SC: &str = "Noto Sans SC";
/// Windows CJK fallback.
pub const MICROSOFT_YAHEI: &str = "Microsoft YaHei";

/// Body text size in logical pixels.
pub const BODY_SIZE: f32 = 14.0;
/// Small/label text size in logical pixels.
pub const SMALL_SIZE: f32 = 13.0;
/// Caption text size in logical pixels.
pub const CAPTION_SIZE: f32 = 12.0;
/// Card/section title size in logical pixels.
pub const TITLE_SIZE: f32 = 16.0;
/// Subheading size in logical pixels.
pub const SUBHEADING_SIZE: f32 = 18.0;
/// Page heading size in logical pixels.
pub const HEADING_SIZE: f32 = 28.0;
/// Display heading size in logical pixels.
pub const DISPLAY_SIZE: f32 = 36.0;

/// Returns the CJK fallback families appended to every parsed font stack.
pub fn cjk_fallbacks() -> Vec<String> {
    let mut families = vec![NOTO_SANS_SC.to_string()];
    if cfg!(target_os = "windows") {
        families.push(MICROSOFT_YAHEI.to_string());
    }
    if cfg!(target_os = "macos") {
        families.push("PingFang SC".to_string());
    }
    families.push("Noto Sans CJK SC".to_string());
    families
}

/// Whether a CSS `<generic-family>` keyword cannot be used as a GPUI family.
pub fn is_generic_family(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "sans-serif"
            | "serif"
            | "monospace"
            | "system-ui"
            | "ui-sans-serif"
            | "ui-serif"
            | "ui-monospace"
            | "ui-rounded"
            | "cursive"
            | "fantasy"
            | "emoji"
            | "math"
            | "fangsong"
    )
}

/// Resolved font family list: a primary GPUI family plus fallback families.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontStack {
    pub primary: String,
    pub fallbacks: Vec<String>,
}

impl FontStack {
    /// Parses a CSS `font-family` list, drops generic keywords, and appends
    /// the platform CJK fallbacks. An empty stack resolves to GPUI's system
    /// UI font.
    pub fn parse(css: &str) -> Self {
        let mut concrete: Vec<String> = Vec::new();
        for raw in css.split(',') {
            let name = raw
                .trim()
                .trim_matches(|c| c == '\'' || c == '"')
                .trim()
                .to_string();
            if name.is_empty() || is_generic_family(&name) {
                continue;
            }
            if !concrete
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&name))
            {
                concrete.push(name);
            }
        }
        let primary = concrete
            .first()
            .cloned()
            .unwrap_or_else(|| SYSTEM_UI_FONT.to_string());
        let mut fallbacks: Vec<String> = concrete.into_iter().skip(1).collect();
        for cjk in cjk_fallbacks() {
            if !cjk.eq_ignore_ascii_case(&primary)
                && !fallbacks
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&cjk))
            {
                fallbacks.push(cjk);
            }
        }
        Self { primary, fallbacks }
    }

    /// Builds a GPUI [`Font`] for this stack at the given CSS weight.
    pub fn font(&self, weight: u16) -> Font {
        Font {
            family: SharedString::from(self.primary.clone()),
            features: Default::default(),
            fallbacks: Some(FontFallbacks::from_fonts(self.fallbacks.clone())),
            weight: FontWeight(weight as f32),
            style: Default::default(),
        }
    }

    /// Whether `family` is the primary or a fallback of this stack.
    pub fn contains(&self, family: &str) -> bool {
        self.primary.eq_ignore_ascii_case(family)
            || self
                .fallbacks
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(family))
    }
}

/// Which theme font token a piece of text uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontKind {
    Display,
    Body,
    Mono,
}

/// Resolved theme font stacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonts {
    pub display: FontStack,
    pub body: FontStack,
    pub mono: FontStack,
}

impl Fonts {
    pub fn stack(&self, kind: FontKind) -> &FontStack {
        match kind {
            FontKind::Display => &self.display,
            FontKind::Body => &self.body,
            FontKind::Mono => &self.mono,
        }
    }
}

/// Semantic type scale entries used by role renderers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeScale {
    Display,
    Heading,
    Subheading,
    Title,
    Body,
    Label,
    Small,
    Caption,
    Mono,
}

/// Concrete typography values (logical pixels, CSS weight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeSpec {
    pub family: FontKind,
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
}

impl TypeScale {
    pub fn spec(self) -> TypeSpec {
        match self {
            TypeScale::Display => TypeSpec {
                family: FontKind::Display,
                size: DISPLAY_SIZE,
                line_height: 42.0,
                weight: 600,
            },
            TypeScale::Heading => TypeSpec {
                family: FontKind::Display,
                size: HEADING_SIZE,
                line_height: 34.0,
                weight: 600,
            },
            TypeScale::Subheading => TypeSpec {
                family: FontKind::Display,
                size: SUBHEADING_SIZE,
                line_height: 24.0,
                weight: 600,
            },
            TypeScale::Title => TypeSpec {
                family: FontKind::Body,
                size: TITLE_SIZE,
                line_height: 22.0,
                weight: 600,
            },
            TypeScale::Body => TypeSpec {
                family: FontKind::Body,
                size: BODY_SIZE,
                line_height: 21.0,
                weight: 400,
            },
            TypeScale::Label => TypeSpec {
                family: FontKind::Body,
                size: SMALL_SIZE,
                line_height: 18.0,
                weight: 500,
            },
            TypeScale::Small => TypeSpec {
                family: FontKind::Body,
                size: SMALL_SIZE,
                line_height: 18.0,
                weight: 400,
            },
            TypeScale::Caption => TypeSpec {
                family: FontKind::Body,
                size: CAPTION_SIZE,
                line_height: 16.0,
                weight: 500,
            },
            TypeScale::Mono => TypeSpec {
                family: FontKind::Mono,
                size: SMALL_SIZE,
                line_height: 19.0,
                weight: 400,
            },
        }
    }
}

impl TypeSpec {
    /// Resolves the GPUI font for this spec from the theme fonts.
    pub fn font(self, fonts: &Fonts) -> Font {
        fonts.stack(self.family).font(self.weight)
    }
}

/// Convenience wrapper pairing the resolved theme font stacks with the scale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typography {
    pub fonts: Fonts,
}

impl Typography {
    pub fn new(fonts: Fonts) -> Self {
        Self { fonts }
    }

    pub fn spec(&self, scale: TypeScale) -> TypeSpec {
        scale.spec()
    }

    pub fn font(&self, scale: TypeScale) -> Font {
        scale.spec().font(&self.fonts)
    }
}

/// Text color for a semantic scale, derived from the resolved theme colors.
pub fn text_color(theme: &ResolvedTheme, scale: TypeScale) -> Color {
    match scale {
        TypeScale::Caption => theme.colors.ink_muted,
        TypeScale::Small | TypeScale::Mono => theme.colors.ink_secondary,
        _ => theme.colors.ink,
    }
}

/// Truncates `text` to at most `max_chars` grapheme clusters, appending `…`
/// when truncation happens. Uses Unicode extended grapheme clusters so
/// combining marks and emoji sequences are never split.
pub fn ellipsize(text: &str, max_chars: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (count, grapheme) in text.graphemes(true).enumerate() {
        if count == max_chars {
            if max_chars == 1 {
                return "…".to_string();
            }
            let mut chars: Vec<&str> = out.graphemes(true).collect();
            chars.truncate(max_chars.saturating_sub(1));
            let mut truncated = chars.concat();
            truncated.push('…');
            return truncated;
        }
        out.push_str(grapheme);
    }
    out
}

/// Font/resource policy note surfaced to hosts: the renderer never bundles or
/// downloads font files; GPUI resolves the theme families from the platform's
/// installed font database (plus the CJK fallbacks above). Hosts may register
/// local `.ttf`/`.otf`/`.ttc` files, directories or in-memory bytes through
/// [`crate::fonts`] / [`crate::RenderOptions`] before creating a window.
pub fn font_resource_policy() -> &'static str {
    "host-provided .ttf/.otf/.ttc resources registered into GPUI text system; GPUI platform fonts + CJK fallbacks; no bundled or network font assets"
}

pub use crate::fonts::{
    font_from_bytes, load_font_file, register_font_assets, register_font_dir, register_font_dir_in,
    register_font_file, register_font_file_in, scan_font_dir, validate_font_file, FontAsset,
    FontDirectoryScan, FontError, FontRegistration, FontWarning, FONT_FILE_EXTENSIONS,
    MAX_FONT_DIR_BYTES, MAX_FONT_DIR_FILES, MAX_FONT_FILE_BYTES,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_theme_font_stack_with_cjk_fallback() {
        let stack = FontStack::parse(
            "'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif",
        );
        assert_eq!(stack.primary, "Geist");
        assert!(stack.contains(NOTO_SANS_SC));
        assert!(stack.contains("PingFang SC"));
        assert!(stack.contains("Helvetica Neue"));
        assert!(!stack.contains("sans-serif"));
        if cfg!(target_os = "windows") {
            assert!(stack.contains(MICROSOFT_YAHEI));
        }
        // Explicit theme families keep their relative order.
        let helvetica_index = stack
            .fallbacks
            .iter()
            .position(|family| family == "Helvetica Neue")
            .unwrap();
        let pingfang_index = stack
            .fallbacks
            .iter()
            .position(|family| family == "PingFang SC")
            .unwrap();
        assert!(helvetica_index < pingfang_index);

        // A stack without CJK families gets them appended after explicit ones.
        let custom = FontStack::parse("'Brand Sans', 'Brand Text', sans-serif");
        assert_eq!(custom.primary, "Brand Sans");
        let brand_text = custom
            .fallbacks
            .iter()
            .position(|family| family == "Brand Text")
            .unwrap();
        let noto_index = custom
            .fallbacks
            .iter()
            .position(|family| family == NOTO_SANS_SC)
            .unwrap();
        assert!(brand_text < noto_index);
    }

    #[test]
    fn injects_cjk_fallbacks_into_custom_stacks() {
        let stack = FontStack::parse("'Brand Sans'");
        assert_eq!(stack.primary, "Brand Sans");
        assert!(stack.contains(NOTO_SANS_SC));
        if cfg!(target_os = "windows") {
            assert!(stack.contains(MICROSOFT_YAHEI));
        }
        // The primary is never duplicated into fallbacks.
        let mono = FontStack::parse("'Noto Sans SC', monospace");
        assert_eq!(mono.primary, NOTO_SANS_SC);
        assert!(!mono.fallbacks.iter().any(|family| family == NOTO_SANS_SC));
    }

    #[test]
    fn empty_or_generic_stacks_resolve_to_system_ui_font() {
        let stack = FontStack::parse("sans-serif, monospace");
        assert_eq!(stack.primary, SYSTEM_UI_FONT);
        assert!(stack.contains(NOTO_SANS_SC));

        let empty = FontStack::parse("   ");
        assert_eq!(empty.primary, SYSTEM_UI_FONT);
        assert!(empty.contains(NOTO_SANS_SC));
    }

    #[test]
    fn gpui_font_carries_weight_and_fallbacks() {
        let stack = FontStack::parse("'Geist', sans-serif");
        let font = stack.font(600);
        assert_eq!(font.family.as_ref(), "Geist");
        assert_eq!(font.weight, FontWeight(600.0));
        let fallbacks = font.fallbacks.expect("fallbacks should be set");
        assert!(fallbacks.fallback_list().iter().any(|f| f == NOTO_SANS_SC));
        if cfg!(target_os = "windows") {
            assert!(fallbacks
                .fallback_list()
                .iter()
                .any(|f| f == MICROSOFT_YAHEI));
        }
    }

    #[test]
    fn type_scale_is_stable_and_monotonic_enough_for_rendering() {
        let display = TypeScale::Display.spec();
        let heading = TypeScale::Heading.spec();
        let body = TypeScale::Body.spec();
        let caption = TypeScale::Caption.spec();
        assert_eq!(display.size, 36.0);
        assert_eq!(heading.size, 28.0);
        assert_eq!(body.size, 14.0);
        assert_eq!(caption.size, 12.0);
        assert!(display.size > heading.size);
        assert!(heading.size > body.size);
        assert!(body.size > caption.size);
        assert_eq!(body.weight, 400);
        assert_eq!(heading.weight, 600);
        assert_eq!(TypeScale::Mono.spec().family, FontKind::Mono);
        for scale in [
            TypeScale::Display,
            TypeScale::Heading,
            TypeScale::Subheading,
            TypeScale::Title,
            TypeScale::Body,
            TypeScale::Label,
            TypeScale::Small,
            TypeScale::Caption,
            TypeScale::Mono,
        ] {
            let spec = scale.spec();
            assert!(spec.line_height >= spec.size, "{scale:?} line height");
            assert!(spec.weight >= 100 && spec.weight <= 900);
        }
    }

    #[test]
    fn typography_uses_theme_font_tokens() {
        let theme = ResolvedTheme::light();
        assert_eq!(theme.fonts.body.primary, "Geist");
        assert_eq!(theme.fonts.mono.primary, "Geist Mono");
        let font = theme.typography.font(TypeScale::Heading);
        assert_eq!(font.family.as_ref(), "Geist");
        assert_eq!(font.weight, FontWeight(600.0));
        let mono = theme.typography.font(TypeScale::Mono);
        assert_eq!(mono.family.as_ref(), "Geist Mono");
        assert!(theme.typography.font(TypeScale::Body).fallbacks.is_some());
    }

    #[test]
    fn ellipsize_keeps_grapheme_clusters_intact() {
        assert_eq!(ellipsize("hello", 10), "hello");
        assert_eq!(ellipsize("hello world", 8), "hello w…");
        assert_eq!(ellipsize("abcdef", 1), "…");
        assert_eq!(ellipsize("abcdef", 0), "");
        // Family emoji is one grapheme cluster and should not be split.
        let family = "👨‍👩‍👧‍👦";
        assert_eq!(ellipsize(family, 1), family);
        assert_eq!(ellipsize(&format!("{family}abc"), 2), format!("{family}…"));
        assert!(!font_resource_policy().is_empty());
    }

    #[test]
    fn semantic_text_colors_follow_theme_tones() {
        let light = ResolvedTheme::light();
        assert_eq!(text_color(&light, TypeScale::Body), light.colors.ink);
        assert_eq!(
            text_color(&light, TypeScale::Small),
            light.colors.ink_secondary
        );
        assert_eq!(
            text_color(&light, TypeScale::Caption),
            light.colors.ink_muted
        );
        let dark = ResolvedTheme::dark();
        assert_eq!(text_color(&dark, TypeScale::Body), dark.colors.ink);
    }
}
