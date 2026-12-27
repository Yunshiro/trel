//! `trel-theme`: the design token model, built-in themes and CSS custom properties.
//!
//! The built-in "Vercel Geist Light" language — Pure Daylight Canvas, 6-step neutral
//! grayscale, 1px hairlines, tight-tracked display type, solid-ink CTAs — is encoded
//! as typed constants. Themes can also be loaded from the TOML token files declared by
//! `app.toml`:
//!
//! - `[color]`, `[font]`, `[radius]`, `[space]`, `[shadow]`, `[motion]` and `[effect]`
//!   declare the light token set. Without `extends` every required token must be
//!   present (a standalone custom theme); with `extends = "light"` omitted tokens
//!   inherit the built-in Light values (a partial override).
//! - `[dark.color]`, `[dark.font]`, `[dark.radius]`, `[dark.space]`, `[dark.shadow]`,
//!   `[dark.motion]` and `[dark.effect]` optionally override the built-in dark token
//!   set. Any token not overridden inherits the built-in Geist Dark value, so existing
//!   themes keep working and new themes can tailor just the dark surfaces they need.
//! - `[css] name = "value"` declares safe custom CSS custom properties emitted as
//!   `--trel-<name>` on `:root`; `[dark.css]` overrides them on `body.trel--dark`.
//! - `[component.<key>] property = "value"` emits safe component-level overrides for
//!   a whitelisted component selector (`[dark.component.<key>]` for dark mode).
//!   Keys and properties are validated against [`COMPONENT_TARGETS`] and
//!   [`COMPONENT_PROPERTIES`], and values reject resource-loading CSS functions,
//!   remote/protocol-relative URLs, markup, comments, unbalanced quotes/brackets
//!   and declaration-breaking characters.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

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
pub const SPACE_XXS: &str = "2px";
pub const SPACE_XS: &str = "4px";
pub const SPACE_SM: &str = "8px";
pub const SPACE_MD: &str = "12px";
pub const SPACE_LG: &str = "16px";
pub const SPACE_XL: &str = "24px";
pub const SPACE_2XL: &str = "32px";
pub const SPACE_3XL: &str = "48px";
pub const SHADOW_WHISPER: &str = "0 1px 2px rgba(0, 0, 0, 0.03)";
pub const SHADOW_DIALOG: &str = "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)";
pub const FOCUS_HALO: &str = "0 0 0 3px rgba(23, 23, 23, 0.08)";

// ---- Motion --------------------------------------------------------------------------------
pub const MOTION_DURATION_FAST: &str = "150ms";
pub const MOTION_DURATION_BASE: &str = "220ms";
pub const MOTION_SPRING_STIFFNESS: &str = "240";
pub const MOTION_SPRING_DAMPING: &str = "28";
pub const EASE: &str = "cubic-bezier(0.2, 0.8, 0.2, 1)";

#[derive(Clone, Copy)]
enum TokenKind {
    Color,
    Font,
    Shadow,
    Ease,
    Pixels,
    Duration,
    Number,
    CssValue,
}

struct TokenSpec {
    section: &'static str,
    key: &'static str,
    css_var: &'static str,
    kind: TokenKind,
    light: &'static str,
    dark: &'static str,
    required: bool,
}

const fn required_color(
    key: &'static str,
    css_var: &'static str,
    light: &'static str,
    dark: &'static str,
) -> TokenSpec {
    TokenSpec {
        section: "color",
        key,
        css_var,
        kind: TokenKind::Color,
        light,
        dark,
        required: true,
    }
}

const fn required_font(key: &'static str, css_var: &'static str, value: &'static str) -> TokenSpec {
    TokenSpec {
        section: "font",
        key,
        css_var,
        kind: TokenKind::Font,
        light: value,
        dark: value,
        required: true,
    }
}

const fn required_pixels(
    section: &'static str,
    key: &'static str,
    css_var: &'static str,
    value: &'static str,
) -> TokenSpec {
    TokenSpec {
        section,
        key,
        css_var,
        kind: TokenKind::Pixels,
        light: value,
        dark: value,
        required: true,
    }
}

const fn required_shadow(
    key: &'static str,
    css_var: &'static str,
    light: &'static str,
    dark: &'static str,
) -> TokenSpec {
    TokenSpec {
        section: "shadow",
        key,
        css_var,
        kind: TokenKind::Shadow,
        light,
        dark,
        required: true,
    }
}

const fn optional(
    section: &'static str,
    key: &'static str,
    css_var: &'static str,
    kind: TokenKind,
    light: &'static str,
    dark: &'static str,
) -> TokenSpec {
    TokenSpec {
        section,
        key,
        css_var,
        kind,
        light,
        dark,
        required: false,
    }
}

/// All sections accepted inside a theme document (light tokens and `[dark.<section>]`).
pub const SECTIONS: &[&str] = &[
    "color", "font", "radius", "space", "shadow", "motion", "effect",
];

/// Stable component keys accepted by `[component.<key>]` and their CSS selectors.
pub const COMPONENT_TARGETS: &[(&str, &str)] = &[
    ("page", ".page"),
    ("topbar", ".topbar"),
    ("button", ".btn"),
    ("icon_button", ".icon-btn"),
    ("input", ".input, .textarea, .select"),
    ("checkbox", ".checkbox"),
    ("radio", ".radio"),
    ("switch", ".switch"),
    ("table", ".table"),
    ("badge", ".badge"),
    ("tag", ".tag"),
    ("chip", ".trel-chip"),
    ("card", ".card"),
    ("banner", ".banner"),
    ("tooltip", ".tip-bubble"),
    ("dialog", ".dialog"),
    ("drawer", ".drawer"),
    ("sheet", ".sheet"),
    ("toast", ".toast"),
    ("tabs", ".tab"),
    ("empty", ".empty-state"),
    ("scrollbar", ".scrollbar"),
    ("statistic", ".trel-stat"),
    ("chart", ".trel-chart"),
    ("code_viewer", ".trel-code"),
    ("popover", ".trel-popover"),
    ("menu", ".trel-menu"),
    ("confirm", ".confirm-dialog"),
    ("form", ".trel-form"),
];

/// Component override keys accepted inside `[component.<key>]` and the CSS property
/// each emits. TOML keys use underscores; CSS receives the standard property name.
pub const COMPONENT_PROPERTIES: &[(&str, &str)] = &[
    ("background", "background"),
    ("color", "color"),
    ("border_color", "border-color"),
    ("border_radius", "border-radius"),
    ("border_width", "border-width"),
    ("shadow", "box-shadow"),
    ("padding", "padding"),
    ("gap", "gap"),
    ("font", "font-family"),
    ("font_size", "font-size"),
    ("font_weight", "font-weight"),
    ("letter_spacing", "letter-spacing"),
];

/// Returns the CSS selector for a stable component key, if it is overridable.
pub fn component_selector(key: &str) -> Option<&'static str> {
    COMPONENT_TARGETS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, selector)| *selector)
}

/// Returns the CSS property emitted for a component override key, if accepted.
pub fn component_property(key: &str) -> Option<&'static str> {
    COMPONENT_PROPERTIES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, property)| *property)
}

const TOKEN_SPECS: &[TokenSpec] = &[
    required_color("canvas", "--bg-canvas", BG_CANVAS, "#0A0A0A"),
    required_color("subtle", "--bg-subtle", BG_SUBTLE, "#111111"),
    required_color("hover", "--bg-hover", BG_HOVER, "#1C1C1C"),
    required_color("ink", "--ink-primary", INK_PRIMARY, "#EDEDED"),
    required_color("secondary", "--ink-secondary", INK_SECONDARY, "#A1A1A1"),
    required_color("muted", "--ink-muted", INK_MUTED, "#737373"),
    required_color("hairline", "--border-hairline", BORDER_HAIRLINE, "#262626"),
    required_color("strong", "--border-strong", BORDER_STRONG, "#3F3F3F"),
    required_color("btn_bg", "--btn-bg", BTN_BG, "#EDEDED"),
    required_color("btn_ink", "--btn-ink", BTN_INK, "#0A0A0A"),
    required_color("btn_hover", "--btn-hover", BTN_HOVER, "#D4D4D4"),
    required_color("accent_dot", "--accent-dot", ACCENT_DOT, "#3B9EFF"),
    optional(
        "color",
        "accent_ink",
        "--accent-ink",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "color",
        "video",
        "--video-canvas",
        TokenKind::Color,
        "#000000",
        "#000000",
    ),
    required_font("display", "--font-display", FONT_DISPLAY),
    required_font("body", "--font-body", FONT_BODY),
    required_font("mono", "--font-mono", FONT_MONO),
    required_pixels("radius", "sm", "--radius-sm", RADIUS_SM),
    required_pixels("radius", "md", "--radius-md", RADIUS_MD),
    required_pixels("radius", "lg", "--radius-lg", RADIUS_LG),
    optional(
        "space",
        "xxs",
        "--space-xxs",
        TokenKind::Pixels,
        SPACE_XXS,
        SPACE_XXS,
    ),
    required_pixels("space", "xs", "--space-xs", SPACE_XS),
    required_pixels("space", "sm", "--space-sm", SPACE_SM),
    required_pixels("space", "md", "--space-md", SPACE_MD),
    required_pixels("space", "lg", "--space-lg", SPACE_LG),
    required_pixels("space", "xl", "--space-xl", SPACE_XL),
    optional(
        "space",
        "2xl",
        "--space-2xl",
        TokenKind::Pixels,
        SPACE_2XL,
        SPACE_2XL,
    ),
    optional(
        "space",
        "3xl",
        "--space-3xl",
        TokenKind::Pixels,
        SPACE_3XL,
        SPACE_3XL,
    ),
    required_shadow(
        "whisper",
        "--shadow-whisper",
        SHADOW_WHISPER,
        "0 1px 2px rgba(0, 0, 0, 0.25)",
    ),
    required_shadow(
        "dialog",
        "--shadow-dialog",
        SHADOW_DIALOG,
        "0 1px 2px rgba(0, 0, 0, 0.3), 0 16px 40px rgba(0, 0, 0, 0.45)",
    ),
    required_shadow(
        "focus_halo",
        "--focus-halo",
        FOCUS_HALO,
        "0 0 0 3px rgba(237, 237, 237, 0.14)",
    ),
    optional(
        "shadow",
        "toast",
        "--shadow-toast",
        TokenKind::Shadow,
        "0 1px 2px rgba(0, 0, 0, 0.03), 0 8px 24px rgba(23, 23, 23, 0.06)",
        "0 1px 2px rgba(0, 0, 0, 0.25), 0 8px 24px rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "shadow",
        "tooltip",
        "--shadow-tooltip",
        TokenKind::Shadow,
        "0 4px 12px rgba(23, 23, 23, 0.16)",
        "0 4px 12px rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "shadow",
        "float",
        "--shadow-float",
        TokenKind::Shadow,
        "0 8px 24px rgba(23, 23, 23, 0.16)",
        "0 8px 24px rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "shadow",
        "drawer",
        "--shadow-drawer",
        TokenKind::Shadow,
        "-16px 0 40px rgba(23, 23, 23, 0.08)",
        "-16px 0 40px rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "shadow",
        "drawer_left",
        "--shadow-drawer-left",
        TokenKind::Shadow,
        "16px 0 40px rgba(23, 23, 23, 0.08)",
        "16px 0 40px rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "shadow",
        "sheet",
        "--shadow-sheet",
        TokenKind::Shadow,
        "0 -16px 40px rgba(23, 23, 23, 0.1)",
        "0 -16px 40px rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "shadow",
        "knob",
        "--shadow-knob",
        TokenKind::Shadow,
        "0 1px 2px rgba(0, 0, 0, 0.08)",
        "0 1px 2px rgba(0, 0, 0, 0.3)",
    ),
    optional(
        "effect",
        "accent_halo",
        "--accent-halo",
        TokenKind::CssValue,
        "rgba(0, 112, 243, 0.12)",
        "rgba(59, 158, 255, 0.22)",
    ),
    optional(
        "effect",
        "accent_soft",
        "--accent-soft",
        TokenKind::CssValue,
        "rgba(0, 112, 243, 0.08)",
        "rgba(59, 158, 255, 0.16)",
    ),
    optional(
        "effect",
        "focus_ring",
        "--focus-ring",
        TokenKind::CssValue,
        "rgba(23, 23, 23, 0.18)",
        "rgba(237, 237, 237, 0.24)",
    ),
    optional(
        "effect",
        "scrim",
        "--scrim",
        TokenKind::CssValue,
        "rgba(23, 23, 23, 0.32)",
        "rgba(0, 0, 0, 0.6)",
    ),
    optional(
        "effect",
        "inverse_muted",
        "--inverse-muted",
        TokenKind::CssValue,
        "rgba(255, 255, 255, 0.72)",
        "rgba(10, 10, 10, 0.72)",
    ),
    optional(
        "effect",
        "spinner_track",
        "--spinner-track",
        TokenKind::CssValue,
        "rgba(23, 23, 23, 0.16)",
        "rgba(237, 237, 237, 0.18)",
    ),
    optional(
        "effect",
        "spinner_inverse",
        "--spinner-inverse",
        TokenKind::CssValue,
        "rgba(255, 255, 255, 0.24)",
        "rgba(10, 10, 10, 0.24)",
    ),
    optional(
        "effect",
        "ink_soft",
        "--ink-soft",
        TokenKind::CssValue,
        "rgba(23, 23, 23, 0.06)",
        "rgba(237, 237, 237, 0.08)",
    ),
    TokenSpec {
        section: "motion",
        key: "duration_fast",
        css_var: "--motion-duration-fast",
        kind: TokenKind::Duration,
        light: MOTION_DURATION_FAST,
        dark: MOTION_DURATION_FAST,
        required: true,
    },
    TokenSpec {
        section: "motion",
        key: "duration_base",
        css_var: "--motion-duration-base",
        kind: TokenKind::Duration,
        light: MOTION_DURATION_BASE,
        dark: MOTION_DURATION_BASE,
        required: true,
    },
    TokenSpec {
        section: "motion",
        key: "spring_stiffness",
        css_var: "--motion-spring-stiffness",
        kind: TokenKind::Number,
        light: MOTION_SPRING_STIFFNESS,
        dark: MOTION_SPRING_STIFFNESS,
        required: true,
    },
    TokenSpec {
        section: "motion",
        key: "spring_damping",
        css_var: "--motion-spring-damping",
        kind: TokenKind::Number,
        light: MOTION_SPRING_DAMPING,
        dark: MOTION_SPRING_DAMPING,
        required: true,
    },
    TokenSpec {
        section: "motion",
        key: "ease",
        css_var: "--ease",
        kind: TokenKind::Ease,
        light: EASE,
        dark: EASE,
        required: true,
    },
];

/// All built-in light tokens as `(css-variable, value)` pairs, in stable `:root` order.
pub fn tokens() -> Vec<(&'static str, &'static str)> {
    TOKEN_SPECS
        .iter()
        .map(|spec| (spec.css_var, spec.light))
        .collect()
}

/// Dark theme overrides matching the same variable names as [`tokens`].
pub fn tokens_dark() -> Vec<(&'static str, &'static str)> {
    TOKEN_SPECS
        .iter()
        .map(|spec| (spec.css_var, spec.dark))
        .collect()
}

fn spec_from_table(section: &str, key: &str) -> Option<&'static TokenSpec> {
    TOKEN_SPECS
        .iter()
        .find(|spec| spec.section == section && spec.key == key)
}

fn section_keys(section: &str) -> Vec<&'static str> {
    TOKEN_SPECS
        .iter()
        .filter(|spec| spec.section == section)
        .map(|spec| spec.key)
        .collect()
}

fn builtin_values(dark: bool) -> BTreeMap<String, String> {
    TOKEN_SPECS
        .iter()
        .map(|spec| {
            (
                spec.css_var.to_string(),
                if dark { spec.dark } else { spec.light }.to_string(),
            )
        })
        .collect()
}

/// A parsed set of design tokens keyed by CSS custom property name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    values: BTreeMap<String, String>,
    dark_values: BTreeMap<String, String>,
    variables: BTreeMap<String, String>,
    dark_variables: BTreeMap<String, String>,
    overrides: Vec<ComponentOverride>,
    dark_overrides: Vec<ComponentOverride>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ComponentOverride {
    selector: &'static str,
    property: &'static str,
    value: String,
}

/// One error found while loading or validating a theme file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeDiagnostic {
    /// JSON-pointer-like location inside the theme TOML (`/color/canvas`); the dark
    /// token set uses `/dark/<section>/<key>`.
    /// Empty when the file as a whole could not be read or parsed.
    pub pointer: String,
    /// Human-readable description of the problem.
    pub message: String,
    /// What the schema expected at `pointer`, when applicable.
    pub expected: Option<String>,
}

impl ThemeDiagnostic {
    fn new(
        pointer: impl Into<String>,
        message: impl Into<String>,
        expected: impl Into<String>,
    ) -> Self {
        Self {
            pointer: pointer.into(),
            message: message.into(),
            expected: Some(expected.into()),
        }
    }

    fn root(message: impl Into<String>) -> Self {
        Self {
            pointer: String::new(),
            message: message.into(),
            expected: None,
        }
    }
}

/// Structured errors returned by [`Theme::from_toml`] and friends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeError {
    pub diagnostics: Vec<ThemeDiagnostic>,
}

impl ThemeError {
    fn new(diagnostics: Vec<ThemeDiagnostic>) -> Self {
        Self { diagnostics }
    }

    fn single(message: impl Into<String>) -> Self {
        Self::new(vec![ThemeDiagnostic::root(message)])
    }
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, diag) in self.diagnostics.iter().enumerate() {
            if index > 0 {
                f.write_str("; ")?;
            }
            if !diag.pointer.is_empty() {
                write!(f, "{}: ", diag.pointer)?;
            }
            f.write_str(&diag.message)?;
            if let Some(expected) = &diag.expected {
                if !diag.message.contains("expected") {
                    write!(f, " (expected {expected})")?;
                }
            }
        }
        Ok(())
    }
}

impl std::error::Error for ThemeError {}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}

impl Theme {
    /// The built-in Geist Light token set.
    pub fn light() -> Self {
        Self {
            values: builtin_values(false),
            dark_values: builtin_values(true),
            variables: BTreeMap::new(),
            dark_variables: BTreeMap::new(),
            overrides: Vec::new(),
            dark_overrides: Vec::new(),
        }
    }

    /// The built-in dark token set (matching the same CSS variables as [`Theme::light`]).
    pub fn dark() -> Self {
        let values = builtin_values(true);
        Self {
            dark_values: values.clone(),
            values,
            variables: BTreeMap::new(),
            dark_variables: BTreeMap::new(),
            overrides: Vec::new(),
            dark_overrides: Vec::new(),
        }
    }

    /// Looks up a light token by CSS custom property name, e.g. `--bg-canvas`.
    pub fn get(&self, css_var: &str) -> Option<&str> {
        self.values.get(css_var).map(String::as_str)
    }

    /// Looks up a dark token by CSS custom property name, e.g. `--bg-canvas`.
    ///
    /// The dark set always contains every token: `[dark.<section>]` entries override
    /// the built-in Geist Dark values, and anything omitted inherits them.
    pub fn get_dark(&self, css_var: &str) -> Option<&str> {
        self.dark_values.get(css_var).map(String::as_str)
    }

    /// Parses a theme document.
    ///
    /// A standalone theme (no top-level `extends`) must define every required light
    /// token; missing tokens are reported with their `/section/key` pointer. Optional
    /// semantic tokens (`[color] accent_ink`/`video`, `[shadow]` extras, `[effect]`)
    /// fall back to built-in defaults. `[dark.*]` sections are optional partial
    /// overrides over the built-in dark token set. With `extends = "light"` the
    /// document is a partial override over the built-in Light token set.
    pub fn from_toml(source: &str) -> Result<Self, ThemeError> {
        parse_theme(source, false)
    }

    /// Parses a partial override applied on top of the built-in Light token set.
    /// Missing tokens inherit their built-in values; `extends = "light"` is optional.
    pub fn overrides_from_toml(source: &str) -> Result<Self, ThemeError> {
        parse_theme(source, true)
    }

    /// Reads and parses a theme file. See [`Theme::from_toml`] for schema rules.
    pub fn from_file(path: &Path) -> Result<Self, ThemeError> {
        let source = std::fs::read_to_string(path).map_err(|error| {
            ThemeError::single(format!(
                "cannot read theme file `{}`: {error}",
                path.display()
            ))
        })?;
        Self::from_toml(&source)
    }

    /// Reads and parses a partial override theme file over the built-in Light tokens.
    pub fn overrides_from_file(path: &Path) -> Result<Self, ThemeError> {
        let source = std::fs::read_to_string(path).map_err(|error| {
            ThemeError::single(format!(
                "cannot read theme file `{}`: {error}",
                path.display()
            ))
        })?;
        Self::overrides_from_toml(&source)
    }

    /// CSS custom properties block (`:root { ... }`) for embedding in rendered documents.
    pub fn css_variables(&self) -> String {
        self.css_block(":root", false)
    }

    /// Scoped dark-theme CSS block (including `color-scheme: dark` and all token values).
    pub fn css_variables_dark(&self) -> String {
        self.css_block("body.trel--dark", true)
    }

    /// Dark-theme CSS wrapped in `@media (prefers-color-scheme: dark)` for `--theme auto`.
    pub fn css_variables_dark_media(&self) -> String {
        let inner = self.css_block(":root", true);
        wrap_media_dark(&inner)
    }

    /// CSS custom properties block with an arbitrary scope selector (light tokens).
    pub fn css_variables_scoped(&self, selector: &str) -> String {
        self.css_block(selector, false)
    }

    /// Safe component-level CSS overrides from `[component.<key>]` (light scope).
    pub fn css_components(&self) -> String {
        render_component_overrides(&self.overrides, None)
    }

    /// Safe component-level CSS overrides from `[dark.component.<key>]` under
    /// `body.trel--dark`.
    pub fn css_components_dark(&self) -> String {
        render_component_overrides(&self.dark_overrides, Some("body.trel--dark"))
    }

    /// Dark component overrides wrapped in `@media (prefers-color-scheme: dark)`.
    pub fn css_components_dark_media(&self) -> String {
        if self.dark_overrides.is_empty() {
            return String::new();
        }
        wrap_media_dark(&render_component_overrides(&self.dark_overrides, None))
    }

    fn css_block(&self, selector: &str, dark: bool) -> String {
        let mut out = String::new();
        out.push_str(selector);
        out.push_str(" {\n");
        if dark {
            out.push_str("  color-scheme: dark;\n");
        }
        let values = if dark {
            &self.dark_values
        } else {
            &self.values
        };
        for spec in TOKEN_SPECS {
            let value = values
                .get(spec.css_var)
                .map(String::as_str)
                .unwrap_or(if dark { spec.dark } else { spec.light });
            out.push_str("  ");
            out.push_str(spec.css_var);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        let variables = if dark {
            &self.dark_variables
        } else {
            &self.variables
        };
        for (name, value) in variables {
            out.push_str("  ");
            out.push_str(name);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
        out
    }
}

fn wrap_media_dark(inner: &str) -> String {
    let mut out = String::from("@media (prefers-color-scheme: dark) {\n");
    for line in inner.lines() {
        out.push_str("  ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

fn scoped_selector(selector: &str, scope: Option<&str>) -> String {
    match scope {
        None => selector.to_string(),
        Some(scope) => selector
            .split(',')
            .map(|part| format!("{scope} {}", part.trim()))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn render_component_overrides(overrides: &[ComponentOverride], scope: Option<&str>) -> String {
    if overrides.is_empty() {
        return String::new();
    }
    let mut grouped: Vec<(&'static str, Vec<(&'static str, &str)>)> = Vec::new();
    for item in overrides {
        let values = match grouped
            .iter_mut()
            .find(|(selector, _)| *selector == item.selector)
        {
            Some((_, values)) => values,
            None => {
                grouped.push((item.selector, Vec::new()));
                &mut grouped.last_mut().expect("just pushed").1
            }
        };
        values.push((item.property, item.value.as_str()));
    }
    let mut out = String::new();
    for (selector, values) in grouped {
        out.push_str(&scoped_selector(selector, scope));
        out.push_str(" {\n");
        for (property, value) in values {
            out.push_str("  ");
            out.push_str(property);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
    }
    out
}

/// CSS custom properties block (`:root { ... }`) for the built-in light theme.
pub fn css_variables() -> String {
    Theme::light().css_variables()
}

/// Scoped dark-theme variables for `body.trel--dark`.
pub fn css_variables_dark() -> String {
    Theme::dark().css_variables_dark()
}

fn toml_type_name(value: &toml::Value) -> &'static str {
    match value {
        toml::Value::String(_) => "string",
        toml::Value::Integer(_) => "integer",
        toml::Value::Float(_) => "float",
        toml::Value::Boolean(_) => "boolean",
        toml::Value::Datetime(_) => "datetime",
        toml::Value::Array(_) => "array",
        toml::Value::Table(_) => "table",
    }
}

fn ptr_key(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn is_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Rejects values whose quotes or brackets never close; they would otherwise let a
/// single custom value swallow declarations inside the generated stylesheet.
fn has_balanced_delimiters(value: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut stack: Vec<char> = Vec::new();
    for ch in value.chars() {
        match quote {
            Some(open) => {
                if ch == open {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' => quote = Some(ch),
                '(' => stack.push('('),
                '[' => stack.push('['),
                ')' if stack.pop() != Some('(') => return false,
                ']' if stack.pop() != Some('[') => return false,
                _ => {}
            },
        }
    }
    quote.is_none() && stack.is_empty()
}

/// Rejects values that could break out of a CSS declaration or load remote/local resources.
fn is_safe_css_value(value: &str) -> bool {
    if value.trim().is_empty() {
        return false;
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, ';' | '{' | '}' | '<' | '>' | '\\'))
    {
        return false;
    }
    if !has_balanced_delimiters(value) {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("/*") || lower.contains("*/") {
        return false;
    }
    // Whitespace and case cannot be used to hide a resource-loading function or
    // scheme (`IMAGE-SET (`, `@ import`, `url (`). Backslashes were already rejected,
    // so CSS escape sequences cannot reconstruct these tokens either.
    let compact: String = lower
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect();
    const BLOCKED: &[&str] = &[
        "url(",
        "image-set(",
        "-webkit-image-set(",
        "cross-fade(",
        "image(",
        "src(",
        "expression(",
        "@import",
        "javascript:",
        "vbscript:",
        "data:",
        "://",
        "//",
    ];
    !BLOCKED.iter().any(|needle| compact.contains(needle))
}

fn is_custom_var_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 64 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn validate_string_value(spec: &TokenSpec, raw: &str) -> Result<String, String> {
    let expected = expected_for_kind(spec.kind);
    if matches!(spec.kind, TokenKind::Color) && !is_hex_color(raw) {
        return Err(format!(
            "invalid color `{raw}` for token `{}.{}` (expected {expected})",
            spec.section, spec.key
        ));
    }
    if !is_safe_css_value(raw) {
        return Err(format!(
            "unsafe or empty value for token `{}.{}` (expected {expected})",
            spec.section, spec.key
        ));
    }
    Ok(raw.to_string())
}

fn expected_for_kind(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Color => "a hex color such as \"#171717\"",
        TokenKind::Font => "a CSS font-family stack",
        TokenKind::Shadow => "a CSS shadow value",
        TokenKind::Ease => "a CSS easing function",
        TokenKind::Pixels => "a non-negative integer (pixels)",
        TokenKind::Duration => "a non-negative integer (milliseconds)",
        TokenKind::Number => "a non-negative integer",
        TokenKind::CssValue => {
            "a safe CSS value (no resource-loading functions/URLs, comments, markup or `;`)"
        }
    }
}

fn parse_token_value(spec: &TokenSpec, value: &toml::Value) -> Result<String, (String, String)> {
    let expected = expected_for_kind(spec.kind);
    match spec.kind {
        TokenKind::Color
        | TokenKind::Font
        | TokenKind::Shadow
        | TokenKind::Ease
        | TokenKind::CssValue => {
            let Some(raw) = value.as_str() else {
                return Err((
                    format!(
                        "token `{}.{}` must be a string, found {}",
                        spec.section,
                        spec.key,
                        toml_type_name(value)
                    ),
                    expected.to_string(),
                ));
            };
            validate_string_value(spec, raw).map_err(|message| (message, expected.to_string()))
        }
        TokenKind::Pixels | TokenKind::Duration | TokenKind::Number => {
            let Some(number) = value.as_integer() else {
                return Err((
                    format!(
                        "token `{}.{}` must be an integer, found {}",
                        spec.section,
                        spec.key,
                        toml_type_name(value)
                    ),
                    expected.to_string(),
                ));
            };
            let max = match spec.kind {
                TokenKind::Pixels => 999,
                TokenKind::Duration => 600_000,
                _ => 1_000_000,
            };
            if number < 0 || number > max {
                return Err((
                    format!(
                        "token `{}.{}` value {number} is out of range 0..={max}",
                        spec.section, spec.key
                    ),
                    expected.to_string(),
                ));
            }
            Ok(match spec.kind {
                TokenKind::Pixels => format!("{number}px"),
                TokenKind::Duration => format!("{number}ms"),
                _ => number.to_string(),
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_token_section(
    section: &str,
    table: &toml::Table,
    dark: bool,
    values: &mut BTreeMap<String, String>,
    seen: &mut Vec<&'static str>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    let table_label = if dark {
        format!("dark.{section}")
    } else {
        section.to_string()
    };
    for (token_key, token_value) in table {
        let pointer = if dark {
            format!("/dark/{}/{}", ptr_key(section), ptr_key(token_key))
        } else {
            format!("/{}/{}", ptr_key(section), ptr_key(token_key))
        };
        let Some(spec) = spec_from_table(section, token_key) else {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!("unknown token `{token_key}` in [{table_label}]"),
                format!("one of: {}", section_keys(section).join(", ")),
            ));
            continue;
        };
        if !dark && !seen.contains(&spec.css_var) {
            seen.push(spec.css_var);
        }
        match parse_token_value(spec, token_value) {
            Ok(parsed) => {
                values.insert(spec.css_var.to_string(), parsed);
            }
            Err((message, expected)) => {
                diagnostics.push(ThemeDiagnostic::new(pointer, message, expected));
            }
        }
    }
}

fn parse_css_table(
    table: &toml::Table,
    prefix: &str,
    out: &mut BTreeMap<String, String>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    for (name, value) in table {
        let pointer = format!("{prefix}/{}", ptr_key(name));
        if !is_custom_var_name(name) {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!("invalid custom variable name `{name}`"),
                "an ASCII letter or `_` followed by letters, digits, `-` or `_` (max 64 chars)",
            ));
            continue;
        }
        let Some(raw) = value.as_str() else {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!(
                    "custom variable `{name}` must be a string, found {}",
                    toml_type_name(value)
                ),
                "a safe CSS value string",
            ));
            continue;
        };
        if !is_safe_css_value(raw) {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!("unsafe or empty value for custom variable `{name}`"),
                "a safe CSS value (no resource-loading functions/URLs, comments, markup or `;`)",
            ));
            continue;
        }
        out.insert(format!("--trel-{name}"), raw.to_string());
    }
}

fn parse_component_table(
    table: &toml::Table,
    prefix: &str,
    out: &mut Vec<ComponentOverride>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    let component_keys: Vec<&str> = COMPONENT_TARGETS.iter().map(|(key, _)| *key).collect();
    let property_keys: Vec<&str> = COMPONENT_PROPERTIES.iter().map(|(key, _)| *key).collect();
    for (component, value) in table {
        let pointer = format!("{prefix}/{}", ptr_key(component));
        let Some(selector) = component_selector(component) else {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!("unknown component key `{component}`"),
                format!("one of: {}", component_keys.join(", ")),
            ));
            continue;
        };
        let Some(props) = value.as_table() else {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!(
                    "component `{component}` overrides must be a table, found {}",
                    toml_type_name(value)
                ),
                format!("a table such as [component.{component}]"),
            ));
            continue;
        };
        for (property_key, property_value) in props {
            let property_pointer =
                format!("{prefix}/{}/{}", ptr_key(component), ptr_key(property_key));
            let Some(property) = component_property(property_key) else {
                diagnostics.push(ThemeDiagnostic::new(
                    property_pointer,
                    format!("unknown component property `{property_key}` for `{component}`"),
                    format!("one of: {}", property_keys.join(", ")),
                ));
                continue;
            };
            let Some(raw) = property_value.as_str() else {
                diagnostics.push(ThemeDiagnostic::new(
                    property_pointer,
                    format!(
                        "component property `{component}.{property_key}` must be a string, found {}",
                        toml_type_name(property_value)
                    ),
                    "a safe CSS value string",
                ));
                continue;
            };
            if !is_safe_css_value(raw) {
                diagnostics.push(ThemeDiagnostic::new(
                    property_pointer,
                    format!(
                        "unsafe or empty value for component property `{component}.{property_key}`"
                    ),
                    "a safe CSS value (no resource-loading functions/URLs, comments, markup or `;`)",
                ));
                continue;
            }
            out.push(ComponentOverride {
                selector,
                property,
                value: raw.to_string(),
            });
        }
    }
}

fn parse_dark_table(
    table: &toml::Table,
    dark_values: &mut BTreeMap<String, String>,
    dark_variables: &mut BTreeMap<String, String>,
    dark_overrides: &mut Vec<ComponentOverride>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    let allowed: Vec<&str> = SECTIONS
        .iter()
        .copied()
        .chain(["css", "component"])
        .collect();
    for (section, value) in table {
        if *section == "css" {
            let Some(css_table) = value.as_table() else {
                diagnostics.push(ThemeDiagnostic::new(
                    "/dark/css",
                    format!(
                        "theme section `dark.css` must be a table, found {}",
                        toml_type_name(value)
                    ),
                    "a table such as [dark.css]",
                ));
                continue;
            };
            parse_css_table(css_table, "/dark/css", dark_variables, diagnostics);
            continue;
        }
        if *section == "component" {
            let Some(component_table) = value.as_table() else {
                diagnostics.push(ThemeDiagnostic::new(
                    "/dark/component",
                    format!(
                        "theme section `dark.component` must be a table, found {}",
                        toml_type_name(value)
                    ),
                    "a table such as [dark.component.button]",
                ));
                continue;
            };
            parse_component_table(
                component_table,
                "/dark/component",
                dark_overrides,
                diagnostics,
            );
            continue;
        }
        if !SECTIONS.contains(&section.as_str()) {
            diagnostics.push(ThemeDiagnostic::new(
                format!("/dark/{}", ptr_key(section)),
                format!("unknown dark theme section `{section}`"),
                format!("one of: {}", allowed.join(", ")),
            ));
            continue;
        }
        let Some(section_table) = value.as_table() else {
            diagnostics.push(ThemeDiagnostic::new(
                format!("/dark/{}", ptr_key(section)),
                format!(
                    "dark theme section `{section}` must be a table, found {}",
                    toml_type_name(value)
                ),
                format!("a table such as [dark.{section}]"),
            ));
            continue;
        };
        let mut seen = Vec::new();
        parse_token_section(
            section,
            section_table,
            true,
            dark_values,
            &mut seen,
            diagnostics,
        );
    }
}

fn parse_theme(source: &str, force_overrides: bool) -> Result<Theme, ThemeError> {
    let root: toml::Value = match toml::from_str(source) {
        Ok(value) => value,
        Err(error) => return Err(ThemeError::single(format!("invalid theme TOML: {error}"))),
    };
    let Some(root) = root.as_table() else {
        return Err(ThemeError::single("theme root must be a table"));
    };

    let mut diagnostics: Vec<ThemeDiagnostic> = Vec::new();
    let mut base = if force_overrides {
        Some(Theme::light())
    } else {
        None
    };

    if let Some(extends) = root.get("extends") {
        match extends {
            toml::Value::String(name) if name == "light" => base = Some(Theme::light()),
            toml::Value::String(name) => diagnostics.push(ThemeDiagnostic::new(
                "/extends",
                format!("unsupported theme base `{name}`"),
                "one of: light",
            )),
            other => diagnostics.push(ThemeDiagnostic::new(
                "/extends",
                format!(
                    "`extends` must be a string, found {}",
                    toml_type_name(other)
                ),
                "one of: light",
            )),
        }
    }

    let mut values = base.clone().map(|theme| theme.values).unwrap_or_default();
    let mut dark_values = builtin_values(true);
    let mut variables = BTreeMap::new();
    let mut dark_variables = BTreeMap::new();
    let mut overrides = Vec::new();
    let mut dark_overrides = Vec::new();
    let mut seen: Vec<&'static str> = base
        .as_ref()
        .map(|_| TOKEN_SPECS.iter().map(|spec| spec.css_var).collect())
        .unwrap_or_default();

    for (key, value) in root {
        if key == "extends" {
            continue;
        }
        if key == "dark" {
            let Some(dark_table) = value.as_table() else {
                diagnostics.push(ThemeDiagnostic::new(
                    "/dark",
                    format!(
                        "`dark` must be a table of dark token sections, found {}",
                        toml_type_name(value)
                    ),
                    "a table such as [dark.color]",
                ));
                continue;
            };
            parse_dark_table(
                dark_table,
                &mut dark_values,
                &mut dark_variables,
                &mut dark_overrides,
                &mut diagnostics,
            );
            continue;
        }
        if key == "css" {
            let Some(css_table) = value.as_table() else {
                diagnostics.push(ThemeDiagnostic::new(
                    "/css",
                    format!(
                        "theme section `css` must be a table, found {}",
                        toml_type_name(value)
                    ),
                    "a table such as [css]",
                ));
                continue;
            };
            parse_css_table(css_table, "/css", &mut variables, &mut diagnostics);
            continue;
        }
        if key == "component" {
            let Some(component_table) = value.as_table() else {
                diagnostics.push(ThemeDiagnostic::new(
                    "/component",
                    format!(
                        "theme section `component` must be a table, found {}",
                        toml_type_name(value)
                    ),
                    "a table such as [component.button]",
                ));
                continue;
            };
            parse_component_table(
                component_table,
                "/component",
                &mut overrides,
                &mut diagnostics,
            );
            continue;
        }
        if !SECTIONS.contains(&key.as_str()) {
            let allowed: Vec<&str> = SECTIONS
                .iter()
                .copied()
                .chain(["css", "component", "dark"])
                .collect();
            diagnostics.push(ThemeDiagnostic::new(
                format!("/{}", ptr_key(key)),
                format!("unknown theme section `{key}`"),
                format!("one of: {}", allowed.join(", ")),
            ));
            continue;
        }
        let Some(table) = value.as_table() else {
            diagnostics.push(ThemeDiagnostic::new(
                format!("/{}", ptr_key(key)),
                format!(
                    "theme section `{key}` must be a table, found {}",
                    toml_type_name(value)
                ),
                format!("a table such as [{key}]"),
            ));
            continue;
        };
        parse_token_section(key, table, false, &mut values, &mut seen, &mut diagnostics);
    }

    if base.is_none() {
        for spec in TOKEN_SPECS {
            if !seen.contains(&spec.css_var) {
                if spec.required {
                    diagnostics.push(ThemeDiagnostic::new(
                        format!("/{}/{}", spec.section, spec.key),
                        format!(
                            "missing required token `{}.{}` (add it or set `extends = \"light\"` for a partial override)",
                            spec.section, spec.key
                        ),
                        expected_for_kind(spec.kind),
                    ));
                } else {
                    values.insert(spec.css_var.to_string(), spec.light.to_string());
                }
            }
        }
    }

    if !diagnostics.is_empty() {
        return Err(ThemeError::new(diagnostics));
    }
    Ok(Theme {
        values,
        dark_values,
        variables,
        dark_variables,
        overrides,
        dark_overrides,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_TOKENS: &str = include_str!("../../../examples/tasks/design/tokens.toml");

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
            "--btn-hover: #383838",
            "--accent-dot: #0070F3",
            "--radius-sm: 6px",
            "--radius-md: 8px",
            "--radius-lg: 12px",
            "--space-xxs: 2px",
            "--space-xs: 4px",
            "--space-md: 12px",
            "--space-xl: 24px",
            "--space-2xl: 32px",
            "--space-3xl: 48px",
            "--motion-duration-fast: 150ms",
            "--scrim: rgba(23, 23, 23, 0.32)",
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

    #[test]
    fn model_backs_the_builtin_helpers() {
        assert_eq!(Theme::light().css_variables(), css_variables());
        assert_eq!(Theme::dark().css_variables_dark(), css_variables_dark());
        assert_eq!(Theme::dark().get("--bg-canvas"), Some("#0A0A0A"));
        assert_eq!(Theme::light().get("--bg-canvas"), Some("#FFFFFF"));
        assert_eq!(Theme::light().get_dark("--bg-canvas"), Some("#0A0A0A"));
        assert_eq!(Theme::light().get_dark("--ink-primary"), Some("#EDEDED"));
        assert_eq!(Theme::default(), Theme::light());
        assert_eq!(
            css_variables_dark().matches("color-scheme: dark").count(),
            1
        );
    }

    #[test]
    fn examples_tokens_align_with_builtin_light() {
        let theme = Theme::from_toml(EXAMPLE_TOKENS).expect("example tokens.toml must load");
        assert_eq!(theme, Theme::light());
        assert_eq!(theme.css_variables(), css_variables());
    }

    #[test]
    fn partial_override_inherits_light_tokens() {
        let theme = Theme::from_toml(
            r##"
extends = "light"
[color]
canvas = "#F7F1E3"
[font]
display = "'Iowan Old Style', serif"
[radius]
md = 10
"##,
        )
        .unwrap();
        assert_eq!(theme.get("--bg-canvas"), Some("#F7F1E3"));
        assert_eq!(
            theme.get("--font-display"),
            Some("'Iowan Old Style', serif")
        );
        assert_eq!(theme.get("--radius-md"), Some("10px"));
        // Untouched tokens stay at built-in values.
        assert_eq!(theme.get("--bg-subtle"), Some("#FAFAFA"));
        assert_eq!(theme.get("--ink-primary"), Some("#171717"));

        let inline = Theme::overrides_from_toml("[color]\ncanvas = \"#101010\"\n").unwrap();
        assert_eq!(inline.get("--bg-canvas"), Some("#101010"));
        assert_eq!(inline.get("--ink-primary"), Some("#171717"));
        assert_eq!(inline.get("--space-xl"), Some("24px"));
    }

    #[test]
    fn missing_token_is_reported_for_standalone_themes() {
        let error = Theme::from_toml("[color]\ncanvas = \"#000000\"\n").unwrap_err();
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer == "/color/subtle" && diag.message.contains("missing")));
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer == "/font/display"));
        // Optional semantic tokens never report as missing; they fall back to defaults.
        let error = Theme::from_toml(EXAMPLE_TOKENS_CORE_ONLY).unwrap();
        assert_eq!(error.get("--scrim"), Some("rgba(23, 23, 23, 0.32)"));
        assert_eq!(error.get("--accent-ink"), Some("#FFFFFF"));
        // The override variant accepts the same document because Light fills the gaps.
        assert!(Theme::overrides_from_toml("[color]\ncanvas = \"#000000\"\n").is_ok());
    }

    const EXAMPLE_TOKENS_CORE_ONLY: &str = r##"
[color]
canvas = "#FFFFFF"
subtle = "#FAFAFA"
hover = "#F5F5F5"
ink = "#171717"
secondary = "#666666"
muted = "#8F8F8F"
hairline = "#EAEAEA"
strong = "#D4D4D4"
btn_bg = "#171717"
btn_ink = "#FFFFFF"
btn_hover = "#383838"
accent_dot = "#0070F3"
[font]
display = "'Geist', sans-serif"
body = "'Geist', sans-serif"
mono = "'Geist Mono', monospace"
[radius]
sm = 6
md = 8
lg = 12
[space]
xs = 4
sm = 8
md = 12
lg = 16
xl = 24
[shadow]
whisper = "0 1px 2px rgba(0, 0, 0, 0.03)"
dialog = "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)"
focus_halo = "0 0 0 3px rgba(23, 23, 23, 0.08)"
[motion]
duration_fast = 150
duration_base = 220
spring_stiffness = 240
spring_damping = 28
ease = "cubic-bezier(0.2, 0.8, 0.2, 1)"
"##;

    #[test]
    fn custom_dark_tokens_override_builtin_dark_only() {
        let theme = Theme::from_toml(
            r##"
extends = "light"
[color]
canvas = "#FFFFFF"
accent_ink = "#101010"
[effect]
scrim = "rgba(0, 0, 0, 0.5)"
[dark.color]
canvas = "#050505"
accent_dot = "#FF5500"
[dark.shadow]
dialog = "0 16px 40px rgba(0, 0, 0, 0.6)"
[dark.effect]
scrim = "rgba(1, 2, 3, 0.75)"
"##,
        )
        .unwrap();
        assert_eq!(theme.get("--bg-canvas"), Some("#FFFFFF"));
        assert_eq!(theme.get("--accent-ink"), Some("#101010"));
        assert_eq!(theme.get("--accent-dot"), Some("#0070F3"));
        assert_eq!(theme.get("--scrim"), Some("rgba(0, 0, 0, 0.5)"));
        // Overridden dark values.
        assert_eq!(theme.get_dark("--bg-canvas"), Some("#050505"));
        assert_eq!(theme.get_dark("--accent-dot"), Some("#FF5500"));
        assert_eq!(
            theme.get_dark("--shadow-dialog"),
            Some("0 16px 40px rgba(0, 0, 0, 0.6)")
        );
        assert_eq!(theme.get_dark("--scrim"), Some("rgba(1, 2, 3, 0.75)"));
        // Non-overridden dark tokens inherit built-in Geist Dark.
        assert_eq!(theme.get_dark("--ink-primary"), Some("#EDEDED"));
        assert_eq!(theme.get_dark("--font-body"), Some(FONT_BODY));
        assert_eq!(theme.get_dark("--radius-md"), Some("8px"));
        // Dark block carries the custom values; light block does not.
        let dark_css = theme.css_variables_dark();
        assert!(dark_css.contains("--bg-canvas: #050505;"));
        assert!(dark_css.contains("--accent-dot: #FF5500;"));
        assert!(dark_css.contains("--scrim: rgba(1, 2, 3, 0.75);"));
        assert!(!dark_css.contains("--bg-canvas: #FFFFFF;"));
        let light_css = theme.css_variables();
        assert!(light_css.contains("--bg-canvas: #FFFFFF;"));
        assert!(light_css.contains("--accent-dot: #0070F3;"));
        assert!(!light_css.contains("#050505"));

        let media = theme.css_variables_dark_media();
        assert!(media.starts_with("@media (prefers-color-scheme: dark) {\n"));
        assert!(media.contains("color-scheme: dark;"));
        assert!(media.contains("--bg-canvas: #050505;"));
        assert!(media.trim_end().ends_with('}'));
    }

    #[test]
    fn standalone_themes_can_declare_dark_tokens_too() {
        let theme = Theme::from_toml(&format!(
            "{EXAMPLE_TOKENS_CORE_ONLY}\n[dark.color]\ncanvas = \"#010203\"\n"
        ))
        .unwrap();
        assert_eq!(theme.get("--bg-canvas"), Some("#FFFFFF"));
        assert_eq!(theme.get_dark("--bg-canvas"), Some("#010203"));
        assert_eq!(theme.get_dark("--bg-subtle"), Some("#111111"));
    }

    #[test]
    fn invalid_dark_tokens_are_reported_with_dark_pointers() {
        let error = Theme::from_toml(
            r##"
extends = "light"
[dark.color]
canvas = "red"
banana = "#000000"
[dark.colors]
canvas = "#000000"
[dark.radius]
md = -2
"##,
        )
        .unwrap_err();
        let has = |pointer: &str, needle: &str| {
            error
                .diagnostics
                .iter()
                .any(|diag| diag.pointer == pointer && diag.message.contains(needle))
        };
        assert!(has("/dark/color/canvas", "invalid color"));
        assert!(has("/dark/color/banana", "unknown token"));
        assert!(has("/dark/colors", "unknown dark theme section"));
        assert!(has("/dark/radius/md", "out of range"));
    }

    #[test]
    fn custom_css_variables_and_component_overrides_are_emitted() {
        let theme = Theme::from_toml(
            r##"
extends = "light"
[css]
brand = "#FF5500"
glow = "0 0 12px rgba(255, 85, 0, 0.4)"
[dark.css]
brand = "#33AAFF"
[component.button]
background = "#FF5500"
border_radius = "10px"
[component.input]
border_color = "#FF5500"
[dark.component.button]
background = "#33AAFF"
"##,
        )
        .unwrap();
        let light_css = theme.css_variables();
        assert!(light_css.contains("--trel-brand: #FF5500;"));
        assert!(light_css.contains("--trel-glow: 0 0 12px rgba(255, 85, 0, 0.4);"));
        assert!(!light_css.contains("--trel-brand: #33AAFF;"));
        let dark_css = theme.css_variables_dark();
        assert!(dark_css.contains("--trel-brand: #33AAFF;"));
        // Light custom variables stay inherited in dark unless overridden.
        assert!(!dark_css.contains("--trel-glow"));

        let components = theme.css_components();
        assert!(components.contains(".btn {\n  background: #FF5500;\n  border-radius: 10px;\n}\n"));
        assert!(components.contains(".input, .textarea, .select {\n  border-color: #FF5500;\n}\n"));
        let dark_components = theme.css_components_dark();
        assert!(dark_components.contains("body.trel--dark .btn {\n  background: #33AAFF;\n}\n"));
        let media = theme.css_components_dark_media();
        assert!(media.starts_with("@media (prefers-color-scheme: dark) {\n"));
        assert!(media.contains(".btn {\n    background: #33AAFF;\n  }"));
        // Built-in defaults emit no component rules.
        assert_eq!(Theme::light().css_components(), "");
        assert_eq!(Theme::light().css_components_dark(), "");
        assert_eq!(Theme::light().css_components_dark_media(), "");
    }

    #[test]
    fn unsafe_extension_values_are_rejected() {
        // See `resource_loading_css_values_are_rejected_with_case_and_whitespace_variants`
        // for the broader resource-loading function matrix.
        let error = Theme::from_toml(
            r##"
extends = "light"
[css]
"bad name" = "#FF0000"
bad_value = "url(https://evil.example/x)"
bad_markup = "</style><script>alert(1)</script>"
[component.unknown_component]
color = "#FF0000"
[component.button]
not_a_property = "#FF0000"
background = "red; display: none"
border_color = 12
"##,
        )
        .unwrap_err();
        let has = |pointer: &str, needle: &str| {
            error
                .diagnostics
                .iter()
                .any(|diag| diag.pointer == pointer && diag.message.contains(needle))
        };
        assert!(has("/css/bad name", "invalid custom variable name"));
        assert!(has("/css/bad_value", "unsafe or empty value"));
        assert!(has("/css/bad_markup", "unsafe or empty value"));
        assert!(has("/component/unknown_component", "unknown component key"));
        assert!(has(
            "/component/button/not_a_property",
            "unknown component property"
        ));
        assert!(has("/component/button/background", "unsafe or empty value"));
        assert!(has("/component/button/border_color", "must be a string"));
        // No emitted rule may carry the rejected declarations.
        assert!(Theme::from_toml(
            "extends = \"light\"\n[component.button]\nbackground = \"red; display: none\"\n"
        )
        .is_err());
    }

    #[test]
    fn resource_loading_css_values_are_rejected_with_case_and_whitespace_variants() {
        let blocked = [
            "image-set(\"https://evil.example/track.png\" 1x)",
            "IMAGE-SET(\"https://evil.example/track.png\" 1x)",
            "image-set (\"https://evil.example/track.png\" 1x)",
            "-webkit-image-set(\"https://evil.example/track.png\" 1x)",
            "-WEBKIT-IMAGE-SET (\"https://evil.example/track.png\" 1x)",
            "cross-fade(url(a), url(b), 50%)",
            "CROSS-FADE (linear-gradient(red, blue) 50%, none)",
            "image(\"relative.png\")",
            "IMAGE (\"relative.png\")",
            "src(\"local.woff2\")",
            "SRC (\"https://evil.example/font.woff2\")",
            "url(https://evil.example/x)",
            "URL (https://evil.example/x)",
            "image-set(\"//evil.example/track.png\" 1x)",
            "\"https://evil.example/track.png\"",
            "\"//evil.example/track.png\"",
            "expression(alert(1))",
            "EXPRESSION (alert(1))",
            "@import \"https://evil.example/x.css\"",
            "@ import \"x.css\"",
            "JAVASCRIPT:alert(1)",
            "image-set(\"data:image/png;base64,AAAA\" 1x)",
            "\\75 rl(https://evil.example/x)",
            "image-set/*x*/(\"local.png\" 1x)",
            "\"unterminated",
            "'unterminated",
            "rgba(0, 0, 0, 1",
            "red)",
            "calc(1px]",
            "\"mismatched'",
        ];
        for value in blocked {
            assert!(
                !is_safe_css_value(value),
                "accepted resource-loading CSS value `{value}`"
            );
        }
        let allowed = [
            "linear-gradient(90deg, #000 0%, #fff 100%)",
            "'Geist', 'Noto Sans SC', sans-serif",
            "cubic-bezier(0.2, 0.8, 0.2, 1)",
            "rgba(23, 23, 23, 0.08)",
            "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)",
            "clamp(2.25rem, 5.5vw, 4rem)",
            "calc(var(--space-sm) + 1px)",
            "#FFFFFF",
        ];
        for value in allowed {
            assert!(
                is_safe_css_value(value),
                "rejected safe CSS value `{value}`"
            );
        }

        let error = Theme::from_toml(
            r##"
extends = "light"
[css]
tracking = "image-set(\"https://evil.example/track.png\" 1x)"
[component.button]
background = "image-set (\"https://evil.example/track.png\" 1x)"
shadow = "cross-fade(linear-gradient(red, blue) 50%, none)"
[dark.css]
dark_tracking = "src(\"local.woff2\")"
[dark.component.button]
background = "image(\"local.png\")"
"##,
        )
        .unwrap_err();
        let has = |pointer: &str| {
            error
                .diagnostics
                .iter()
                .any(|diag| diag.pointer == pointer && diag.message.contains("unsafe"))
        };
        assert!(has("/css/tracking"));
        assert!(has("/component/button/background"));
        assert!(has("/component/button/shadow"));
        assert!(has("/dark/css/dark_tracking"));
        assert!(has("/dark/component/button/background"));
        assert!(Theme::from_toml(
            "extends = \"light\"\n[css]\nbad = \"src(https://evil.example/font)\"\n"
        )
        .is_err());
    }

    #[test]
    fn extended_spacing_tokens_are_optional_and_overridable() {
        // Existing standalone themes with only xs..xl keep loading; the extra steps
        // inherit built-in defaults.
        let standalone = Theme::from_toml(EXAMPLE_TOKENS_CORE_ONLY).unwrap();
        assert_eq!(standalone.get("--space-xxs"), Some("2px"));
        assert_eq!(standalone.get("--space-2xl"), Some("32px"));
        assert_eq!(standalone.get("--space-3xl"), Some("48px"));

        let custom = Theme::from_toml(
            r##"
extends = "light"
[space]
xxs = 3
"2xl" = 36
"3xl" = 52
[dark.space]
xxs = 5
"3xl" = 60
"##,
        )
        .unwrap();
        assert_eq!(custom.get("--space-xxs"), Some("3px"));
        assert_eq!(custom.get("--space-2xl"), Some("36px"));
        assert_eq!(custom.get("--space-3xl"), Some("52px"));
        assert_eq!(custom.get_dark("--space-xxs"), Some("5px"));
        assert_eq!(custom.get_dark("--space-2xl"), Some("32px"));
        assert_eq!(custom.get_dark("--space-3xl"), Some("60px"));
    }

    #[test]
    fn unknown_sections_and_keys_are_reported_with_pointers() {
        let error = Theme::from_toml(
            r##"
extends = "light"
[color]
canvas = "#FFFFFF"
canvasx = "#000000"
[colors]
canvas = "#000000"
"##,
        )
        .unwrap_err();
        let pointers: Vec<&str> = error
            .diagnostics
            .iter()
            .map(|diag| diag.pointer.as_str())
            .collect();
        assert!(pointers.contains(&"/color/canvasx"));
        assert!(pointers.contains(&"/colors"));
        assert!(error.to_string().contains("unknown token `canvasx`"));
        assert!(error.to_string().contains("unknown theme section `colors`"));
    }

    #[test]
    fn invalid_types_colors_and_ranges_are_rejected() {
        let error = Theme::from_toml(
            r##"
extends = "light"
[color]
canvas = "red"
ink = 17
[radius]
sm = "6px"
md = -1
[shadow]
whisper = "0 1px 2px; color: red"
[effect]
scrim = "red; display: none"
[font]
body = "'Geist' </style><script>"
"##,
        )
        .unwrap_err();
        let has = |pointer: &str| error.diagnostics.iter().any(|diag| diag.pointer == pointer);
        assert!(has("/color/canvas"));
        assert!(has("/color/ink"));
        assert!(has("/radius/sm"));
        assert!(has("/radius/md"));
        assert!(has("/shadow/whisper"));
        assert!(has("/effect/scrim"));
        assert!(has("/font/body"));
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer == "/color/canvas" && diag.message.contains("invalid color")));
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer == "/radius/md" && diag.message.contains("out of range")));
    }

    #[test]
    fn unsupported_extends_and_invalid_toml_are_rejected() {
        let error = Theme::from_toml("extends = \"dark\"\n").unwrap_err();
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer == "/extends" && diag.message.contains("unsupported")));

        let error = Theme::from_toml("extends = 1\n").unwrap_err();
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer == "/extends" && diag.message.contains("must be a string")));

        let error = Theme::from_toml("[color\n").unwrap_err();
        assert_eq!(error.diagnostics.len(), 1);
        assert!(error.to_string().contains("invalid theme TOML"));
    }

    #[test]
    fn scoped_css_block_uses_requested_selector() {
        let css = Theme::light().css_variables_scoped(".custom");
        assert!(css.starts_with(".custom {\n"));
        assert!(css.contains("  --bg-canvas: #FFFFFF;\n"));
        assert!(!css.contains("color-scheme"));
    }
}
