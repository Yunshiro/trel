//! `trel-theme`: the design token model, built-in themes and CSS custom properties.
//!
//! The built-in "Vercel Geist Light" language — Pure Daylight Canvas, 6-step neutral
//! grayscale, 1px hairlines, tight-tracked display type, solid-ink CTAs — is encoded
//! as typed constants. Themes can also be loaded from the TOML token files declared by
//! `app.toml` (`[color]`, `[font]`, `[radius]`, `[space]`, `[shadow]`, `[motion]`):
//! without `extends` every token is required (a standalone custom theme); with
//! `extends = "light"` omitted tokens inherit the built-in Light values (a partial
//! override).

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
pub const SPACE_XS: &str = "4px";
pub const SPACE_SM: &str = "8px";
pub const SPACE_MD: &str = "12px";
pub const SPACE_LG: &str = "16px";
pub const SPACE_XL: &str = "24px";
pub const SHADOW_WHISPER: &str = "0 1px 2px rgba(0, 0, 0, 0.03)";
pub const SHADOW_DIALOG: &str = "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)";
pub const FOCUS_HALO: &str = "0 0 0 3px rgba(23, 23, 23, 0.08)";

// ---- Motion --------------------------------------------------------------------------------
pub const MOTION_DURATION_FAST: &str = "150ms";
pub const MOTION_DURATION_BASE: &str = "220ms";
pub const MOTION_SPRING_STIFFNESS: &str = "240";
pub const MOTION_SPRING_DAMPING: &str = "28";
pub const EASE: &str = "cubic-bezier(0.2, 0.8, 0.2, 1)";

/// All built-in light tokens as `(css-variable, value)` pairs, in stable `:root` order.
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
        ("--focus-halo", FOCUS_HALO),
        ("--ease", EASE),
        ("--space-xs", SPACE_XS),
        ("--space-sm", SPACE_SM),
        ("--space-md", SPACE_MD),
        ("--space-lg", SPACE_LG),
        ("--space-xl", SPACE_XL),
        ("--motion-duration-fast", MOTION_DURATION_FAST),
        ("--motion-duration-base", MOTION_DURATION_BASE),
        ("--motion-spring-stiffness", MOTION_SPRING_STIFFNESS),
        ("--motion-spring-damping", MOTION_SPRING_DAMPING),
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
        ("--ease", EASE),
        ("--space-xs", SPACE_XS),
        ("--space-sm", SPACE_SM),
        ("--space-md", SPACE_MD),
        ("--space-lg", SPACE_LG),
        ("--space-xl", SPACE_XL),
        ("--motion-duration-fast", MOTION_DURATION_FAST),
        ("--motion-duration-base", MOTION_DURATION_BASE),
        ("--motion-spring-stiffness", MOTION_SPRING_STIFFNESS),
        ("--motion-spring-damping", MOTION_SPRING_DAMPING),
    ]
}

/// A parsed set of design tokens keyed by CSS custom property name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    values: BTreeMap<String, String>,
}

/// One error found while loading or validating a theme file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeDiagnostic {
    /// JSON-pointer-like location inside the theme TOML (`/color/canvas`);
    /// empty when the file as a whole could not be read or parsed.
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

#[derive(Clone, Copy)]
enum TokenKind {
    Color,
    Font,
    Shadow,
    Ease,
    Pixels,
    Duration,
    Number,
}

struct TokenSpec {
    section: &'static str,
    key: &'static str,
    css_var: &'static str,
    kind: TokenKind,
}

const SECTIONS: &[&str] = &["color", "font", "radius", "space", "shadow", "motion"];

const TOKEN_SPECS: &[TokenSpec] = &[
    TokenSpec {
        section: "color",
        key: "canvas",
        css_var: "--bg-canvas",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "subtle",
        css_var: "--bg-subtle",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "hover",
        css_var: "--bg-hover",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "ink",
        css_var: "--ink-primary",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "secondary",
        css_var: "--ink-secondary",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "muted",
        css_var: "--ink-muted",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "hairline",
        css_var: "--border-hairline",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "strong",
        css_var: "--border-strong",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "btn_bg",
        css_var: "--btn-bg",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "btn_ink",
        css_var: "--btn-ink",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "btn_hover",
        css_var: "--btn-hover",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "color",
        key: "accent_dot",
        css_var: "--accent-dot",
        kind: TokenKind::Color,
    },
    TokenSpec {
        section: "font",
        key: "display",
        css_var: "--font-display",
        kind: TokenKind::Font,
    },
    TokenSpec {
        section: "font",
        key: "body",
        css_var: "--font-body",
        kind: TokenKind::Font,
    },
    TokenSpec {
        section: "font",
        key: "mono",
        css_var: "--font-mono",
        kind: TokenKind::Font,
    },
    TokenSpec {
        section: "radius",
        key: "sm",
        css_var: "--radius-sm",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "radius",
        key: "md",
        css_var: "--radius-md",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "radius",
        key: "lg",
        css_var: "--radius-lg",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "space",
        key: "xs",
        css_var: "--space-xs",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "space",
        key: "sm",
        css_var: "--space-sm",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "space",
        key: "md",
        css_var: "--space-md",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "space",
        key: "lg",
        css_var: "--space-lg",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "space",
        key: "xl",
        css_var: "--space-xl",
        kind: TokenKind::Pixels,
    },
    TokenSpec {
        section: "shadow",
        key: "whisper",
        css_var: "--shadow-whisper",
        kind: TokenKind::Shadow,
    },
    TokenSpec {
        section: "shadow",
        key: "dialog",
        css_var: "--shadow-dialog",
        kind: TokenKind::Shadow,
    },
    TokenSpec {
        section: "shadow",
        key: "focus_halo",
        css_var: "--focus-halo",
        kind: TokenKind::Shadow,
    },
    TokenSpec {
        section: "motion",
        key: "duration_fast",
        css_var: "--motion-duration-fast",
        kind: TokenKind::Duration,
    },
    TokenSpec {
        section: "motion",
        key: "duration_base",
        css_var: "--motion-duration-base",
        kind: TokenKind::Duration,
    },
    TokenSpec {
        section: "motion",
        key: "spring_stiffness",
        css_var: "--motion-spring-stiffness",
        kind: TokenKind::Number,
    },
    TokenSpec {
        section: "motion",
        key: "spring_damping",
        css_var: "--motion-spring-damping",
        kind: TokenKind::Number,
    },
    TokenSpec {
        section: "motion",
        key: "ease",
        css_var: "--ease",
        kind: TokenKind::Ease,
    },
];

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

fn theme_from_pairs(pairs: Vec<(&'static str, &'static str)>) -> Theme {
    let mut values = BTreeMap::new();
    for (name, value) in pairs {
        values.insert(name.to_string(), value.to_string());
    }
    Theme { values }
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}

impl Theme {
    /// The built-in Geist Light token set.
    pub fn light() -> Self {
        theme_from_pairs(tokens())
    }

    /// The built-in dark token set (matching the same CSS variables as [`Theme::light`]).
    pub fn dark() -> Self {
        theme_from_pairs(tokens_dark())
    }

    /// Looks up a token by CSS custom property name, e.g. `--bg-canvas`.
    pub fn get(&self, css_var: &str) -> Option<&str> {
        self.values.get(css_var).map(String::as_str)
    }

    /// Parses a theme document.
    ///
    /// A standalone theme (no top-level `extends`) must define every token; missing
    /// tokens are reported with their `/section/key` pointer. With `extends = "light"`
    /// the document is a partial override over the built-in Light token set.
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

    /// CSS custom properties block with an arbitrary scope selector.
    pub fn css_variables_scoped(&self, selector: &str) -> String {
        self.css_block(selector, false)
    }

    fn css_block(&self, selector: &str, dark: bool) -> String {
        let mut out = String::new();
        out.push_str(selector);
        out.push_str(" {\n");
        if dark {
            out.push_str("  color-scheme: dark;\n");
        }
        for spec in TOKEN_SPECS {
            let value = self
                .values
                .get(spec.css_var)
                .map(String::as_str)
                .unwrap_or("");
            out.push_str("  ");
            out.push_str(spec.css_var);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
        out
    }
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

/// Rejects values that could break out of a CSS declaration or pull in remote resources.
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
    let lower = value.to_ascii_lowercase();
    !(lower.contains("/*") || lower.contains("*/") || lower.contains("url("))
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
    }
}

fn parse_token_value(spec: &TokenSpec, value: &toml::Value) -> Result<String, (String, String)> {
    let expected = expected_for_kind(spec.kind);
    match spec.kind {
        TokenKind::Color | TokenKind::Font | TokenKind::Shadow | TokenKind::Ease => {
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
    let mut seen: Vec<&'static str> = base
        .as_ref()
        .map(|_| TOKEN_SPECS.iter().map(|spec| spec.css_var).collect())
        .unwrap_or_default();

    for (key, value) in root {
        if key == "extends" {
            continue;
        }
        if !SECTIONS.contains(&key.as_str()) {
            diagnostics.push(ThemeDiagnostic::new(
                format!("/{}", ptr_key(key)),
                format!("unknown theme section `{key}`"),
                format!("one of: {}", SECTIONS.join(", ")),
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
        for (token_key, token_value) in table {
            let pointer = format!("/{}/{}", ptr_key(key), ptr_key(token_key));
            let Some(spec) = spec_from_table(key, token_key) else {
                diagnostics.push(ThemeDiagnostic::new(
                    pointer,
                    format!("unknown token `{token_key}` in [{key}]"),
                    format!("one of: {}", section_keys(key).join(", ")),
                ));
                continue;
            };
            if !seen.contains(&spec.css_var) {
                seen.push(spec.css_var);
            }
            match parse_token_value(spec, token_value) {
                Ok(parsed) => {
                    values.insert(spec.css_var.to_string(), parsed);
                }
                Err((message, expected)) => {
                    diagnostics.push(ThemeDiagnostic::new(
                        format!("/{}/{}", key, ptr_key(token_key)),
                        message,
                        expected,
                    ));
                }
            }
        }
    }

    if base.is_none() {
        for spec in TOKEN_SPECS {
            if !seen.contains(&spec.css_var) {
                diagnostics.push(ThemeDiagnostic::new(
                    format!("/{}/{}", spec.section, spec.key),
                    format!(
                        "missing required token `{}.{}` (add it or set `extends = \"light\"` for a partial override)",
                        spec.section, spec.key
                    ),
                    expected_for_kind(spec.kind),
                ));
            }
        }
    }

    if !diagnostics.is_empty() {
        return Err(ThemeError::new(diagnostics));
    }
    Ok(Theme { values })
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
            "--accent-dot: #0070F3",
            "--radius-sm: 6px",
            "--radius-md: 8px",
            "--radius-lg: 12px",
            "--space-md: 12px",
            "--motion-duration-fast: 150ms",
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
        // The override variant accepts the same document because Light fills the gaps.
        assert!(Theme::overrides_from_toml("[color]\ncanvas = \"#000000\"\n").is_ok());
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
