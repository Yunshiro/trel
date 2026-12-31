//! Theme bridge from `trel-theme` CSS tokens to native GPUI values.
//!
//! `trel-theme` exposes tokens as CSS custom-property strings (`#171717`,
//! `8px`, `0 1px 2px rgba(0, 0, 0, 0.03)`, `150ms`, font stacks). This module
//! parses those strings once into backend-neutral Rust values ([`Color`],
//! [`Shadow`], [`FontStack`], ...) and converts them to GPUI types on demand.
//! Keeping the parsed representation independent of GPUI makes the mapping
//! testable without a windowing system.

use std::time::Duration;

use gpui::{px, BoxShadow, Hsla, Rgba};
use trel_core::Node;
use trel_theme::{CompiledStyle, StyleResolver, Theme, ThemeScheme};

use crate::text::{FontStack, Fonts, Typography};

/// Light or dark token set selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    #[default]
    Light,
    Dark,
}

/// Straight-alpha RGBA color in the 0.0..=1.0 range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Color = Color::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: r.clamp(0.0, 1.0),
            g: g.clamp(0.0, 1.0),
            b: b.clamp(0.0, 1.0),
            a: a.clamp(0.0, 1.0),
        }
    }

    /// Returns a copy of this color with the alpha channel replaced.
    pub const fn with_alpha(self, a: f32) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a: if a < 0.0 {
                0.0
            } else if a > 1.0 {
                1.0
            } else {
                a
            },
        }
    }

    /// Parses hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`), `rgb()`/`rgba()`
    /// and `hsl()`/`hsla()` colors as accepted in theme token values.
    pub fn parse(input: &str) -> Option<Self> {
        let text = input.trim().to_ascii_lowercase();
        if text.is_empty() {
            return None;
        }
        match text.as_str() {
            "transparent" => return Some(Color::TRANSPARENT),
            "black" => return Some(Color::new(0.0, 0.0, 0.0, 1.0)),
            "white" => return Some(Color::new(1.0, 1.0, 1.0, 1.0)),
            _ => {}
        }
        if let Some(hex) = text.strip_prefix('#') {
            return parse_hex(hex);
        }
        let open = text.find('(')?;
        if !text.ends_with(')') {
            return None;
        }
        let name = text[..open].trim();
        let inner = &text[open + 1..text.len() - 1];
        let parts: Vec<&str> = inner
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|part| !part.is_empty())
            .collect();
        match name {
            "rgb" | "rgba" => parse_rgb(&parts),
            "hsl" | "hsla" => parse_hsl(&parts),
            _ => None,
        }
    }

    /// Linear interpolation between two colors (`t` clamped to `0.0..=1.0`).
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Color::new(
            self.r + (other.r - self.r) * t,
            self.g + (other.g - self.g) * t,
            self.b + (other.b - self.b) * t,
            self.a + (other.a - self.a) * t,
        )
    }

    /// Converts to a GPUI RGBA color.
    pub fn to_gpui(self) -> Rgba {
        Rgba {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }

    /// Converts to a GPUI HSLA color (used by borders, text and shadows).
    pub fn to_hsla(self) -> Hsla {
        self.to_gpui().into()
    }
}

fn parse_hex(hex: &str) -> Option<Color> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |b: u8| -> f32 {
        let value = (b as char).to_digit(16).unwrap_or(0) as f32;
        value / 15.0
    };
    let pair = |i: usize| -> f32 {
        let value = u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f32;
        value / 255.0
    };
    let bytes = hex.as_bytes();
    match bytes.len() {
        3 => Some(Color::new(
            digit(bytes[0]),
            digit(bytes[1]),
            digit(bytes[2]),
            1.0,
        )),
        4 => Some(Color::new(
            digit(bytes[0]),
            digit(bytes[1]),
            digit(bytes[2]),
            digit(bytes[3]),
        )),
        6 => Some(Color::new(pair(0), pair(2), pair(4), 1.0)),
        8 => Some(Color::new(pair(0), pair(2), pair(4), pair(6))),
        _ => None,
    }
}

fn parse_unit(value: &str) -> Option<f32> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        let number = percent.trim().parse::<f32>().ok()?;
        number.is_finite().then_some(number / 100.0)
    } else {
        let number = value.parse::<f32>().ok()?;
        number.is_finite().then_some(number)
    }
}

fn parse_rgb(parts: &[&str]) -> Option<Color> {
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let channel = |part: &str| -> Option<f32> {
        if let Some(percent) = part.strip_suffix('%') {
            let number = percent.trim().parse::<f32>().ok()?;
            number
                .is_finite()
                .then_some((number / 100.0).clamp(0.0, 1.0))
        } else {
            let number = part.parse::<f32>().ok()?;
            number
                .is_finite()
                .then_some((number / 255.0).clamp(0.0, 1.0))
        }
    };
    let r = channel(parts[0])?;
    let g = channel(parts[1])?;
    let b = channel(parts[2])?;
    let a = match parts.get(3) {
        Some(alpha) => parse_unit(alpha)?.clamp(0.0, 1.0),
        None => 1.0,
    };
    Some(Color::new(r, g, b, a))
}

fn parse_hsl(parts: &[&str]) -> Option<Color> {
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let hue_text = parts[0].trim();
    let hue = if let Some(deg) = hue_text.strip_suffix("deg") {
        deg.trim().parse::<f32>().ok()?
    } else if let Some(turn) = hue_text.strip_suffix("turn") {
        turn.trim().parse::<f32>().ok()? * 360.0
    } else {
        hue_text.parse::<f32>().ok()?
    };
    if !hue.is_finite() {
        return None;
    }
    let h = (hue.rem_euclid(360.0)) / 360.0;
    let s = parse_percent_fraction(parts[1])?.clamp(0.0, 1.0);
    let l = parse_percent_fraction(parts[2])?.clamp(0.0, 1.0);
    let a = match parts.get(3) {
        Some(alpha) => parse_unit(alpha)?.clamp(0.0, 1.0),
        None => 1.0,
    };
    let (r, g, b) = hsl_to_rgb(h, s, l);
    Some(Color::new(r, g, b, a))
}

fn parse_percent_fraction(value: &str) -> Option<f32> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        Some(percent.trim().parse::<f32>().ok()? / 100.0)
    } else {
        // CSS requires `%` here, but tolerating fractions keeps hand-written
        // custom themes ergonomic.
        Some(value.parse::<f32>().ok()?)
    }
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= f32::EPSILON {
        return (l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue_to_channel = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (
        hue_to_channel(h + 1.0 / 3.0),
        hue_to_channel(h),
        hue_to_channel(h - 1.0 / 3.0),
    )
}

/// One CSS box-shadow layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLayer {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
    pub inset: bool,
}

impl ShadowLayer {
    /// Converts to GPUI's box shadow used by [`gpui::Styled::shadow`].
    pub fn to_gpui(self) -> BoxShadow {
        let shadow = BoxShadow::new(px(self.offset_x), px(self.offset_y), self.color.to_hsla())
            .blur_radius(px(self.blur.max(0.0)))
            .spread_radius(px(self.spread));
        if self.inset {
            shadow.inset()
        } else {
            shadow
        }
    }
}

/// A parsed CSS `box-shadow` token (zero or more layers).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shadow {
    pub layers: Vec<ShadowLayer>,
}

impl Shadow {
    pub fn parse(input: &str) -> Option<Self> {
        let layers = split_top_level(input, ',')
            .into_iter()
            .map(str::trim)
            .filter(|layer| !layer.is_empty())
            .map(parse_shadow_layer)
            .collect::<Option<Vec<_>>>()?;
        if layers.is_empty() {
            return None;
        }
        Some(Self { layers })
    }

    /// Converts every layer to a GPUI box shadow.
    pub fn to_gpui(&self) -> Vec<BoxShadow> {
        self.layers.iter().map(|layer| layer.to_gpui()).collect()
    }
}

fn parse_shadow_layer(layer: &str) -> Option<ShadowLayer> {
    let mut inset = false;
    let mut lengths: Vec<f32> = Vec::new();
    let mut color: Option<Color> = None;
    for token in split_whitespace_top_level(layer) {
        let lower = token.to_ascii_lowercase();
        if lower == "inset" {
            inset = true;
            continue;
        }
        if let Some(parsed) = Color::parse(token) {
            color = Some(parsed);
            continue;
        }
        if let Some(parsed) = parse_px(token) {
            lengths.push(parsed);
            continue;
        }
        return None;
    }
    if lengths.len() < 2 {
        return None;
    }
    let color = color?;
    Some(ShadowLayer {
        offset_x: lengths[0],
        offset_y: lengths[1],
        blur: lengths.get(2).copied().unwrap_or(0.0).max(0.0),
        spread: lengths.get(3).copied().unwrap_or(0.0),
        color,
        inset,
    })
}

fn split_top_level(input: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if ch == separator && depth == 0 {
            parts.push(&input[start..index]);
            start = index + ch.len_utf8();
        }
    }
    parts.push(&input[start..]);
    parts
}

fn split_whitespace_top_level(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start: Option<usize> = None;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if ch.is_whitespace() && depth == 0 {
            if let Some(begin) = start.take() {
                parts.push(&input[begin..index]);
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(begin) = start {
        parts.push(&input[begin..]);
    }
    parts
}

/// Parses a CSS pixel length such as `"12px"` or `"12"` into logical pixels.
pub fn parse_px(input: &str) -> Option<f32> {
    let trimmed = input.trim();
    let number = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed)
        .trim();
    let value = number.parse::<f32>().ok()?;
    value.is_finite().then_some(value)
}

/// Parses a CSS duration such as `"150ms"`, `"150"` or `"0.15s"` into a
/// [`Duration`], clamping negatives to zero.
pub fn parse_duration(input: &str) -> Option<Duration> {
    let trimmed = input.trim().to_ascii_lowercase();
    let (number, scale) = if let Some(ms) = trimmed.strip_suffix("ms") {
        (ms.trim(), 1.0)
    } else if let Some(seconds) = trimmed.strip_suffix('s') {
        (seconds.trim(), 1000.0)
    } else {
        (trimmed.as_str(), 1.0)
    };
    let value = number.parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some(Duration::from_secs_f64((value.max(0.0) * scale) / 1000.0))
}

/// Parsed `cubic-bezier(x1, y1, x2, y2)` easing curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Easing {
    pub points: [f32; 4],
}

impl Default for Easing {
    fn default() -> Self {
        Self {
            points: [0.2, 0.8, 0.2, 1.0],
        }
    }
}

impl Easing {
    pub fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim().to_ascii_lowercase();
        let inner = trimmed.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
        let values: Vec<f32> = inner
            .split(',')
            .map(str::trim)
            .map(str::parse::<f32>)
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if values.len() != 4 || values.iter().any(|value| !value.is_finite()) {
            return None;
        }
        Some(Self {
            points: [values[0], values[1], values[2], values[3]],
        })
    }
}

/// Macro motion tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub duration_fast: Duration,
    pub duration_base: Duration,
    pub spring_stiffness: f32,
    pub spring_damping: f32,
    pub ease: Easing,
}

/// Semantic surface scale resolves for one color scheme.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceColors {
    pub canvas: Color,
    pub subtle: Color,
    pub sunken: Color,
    pub raised: Color,
    pub overlay: Color,
    pub hover: Color,
    pub active: Color,
    pub selected: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextColors {
    pub primary: Color,
    pub secondary: Color,
    pub tertiary: Color,
    pub muted: Color,
    pub inverse: Color,
    pub accent: Color,
    pub link: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BorderColors {
    pub default: Color,
    pub focus: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusColors {
    pub bg: Color,
    pub fg: Color,
    pub border: Color,
    pub solid: Color,
    pub on_solid: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusPalette {
    pub info: StatusColors,
    pub success: StatusColors,
    pub warning: StatusColors,
    pub danger: StatusColors,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccentColors {
    pub default: Color,
    pub soft: Color,
    pub hover: Color,
    pub ink: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SidebarColors {
    pub bg: Color,
    pub fg: Color,
    pub primary: Color,
    pub primary_fg: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub border: Color,
    pub ring: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyntaxColors {
    pub bg: Color,
    pub line_number: Color,
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub diff_add: Color,
    pub diff_del: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatColors {
    pub user_bubble_bg: Color,
    pub user_bubble_fg: Color,
    pub assistant_surface: Color,
    pub reasoning_bg: Color,
    pub tool_card_bg: Color,
    pub status_running: Color,
    pub status_done: Color,
    pub status_error: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticColors {
    pub surface: SurfaceColors,
    pub text: TextColors,
    pub border: BorderColors,
    pub status: StatusPalette,
    pub accent: AccentColors,
    pub chart: [Color; 5],
    pub sidebar: SidebarColors,
    pub syntax: SyntaxColors,
    pub chat: ChatColors,
}

/// Type scale tokens resolved for one color scheme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontSizes {
    pub xs: f32,
    pub sm: f32,
    pub base: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontWeights {
    pub regular: u16,
    pub medium: u16,
    pub semibold: u16,
    pub bold: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineHeights {
    pub tight: f32,
    pub normal: f32,
    pub relaxed: f32,
}

/// Color tokens resolved for one color scheme.
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    pub canvas: Color,
    pub subtle: Color,
    pub hover: Color,
    pub ink: Color,
    pub ink_secondary: Color,
    pub ink_muted: Color,
    pub hairline: Color,
    pub strong: Color,
    pub btn_bg: Color,
    pub btn_ink: Color,
    pub btn_hover: Color,
    pub accent_dot: Color,
    pub accent_ink: Color,
    pub video_canvas: Color,
    pub accent_halo: Color,
    pub accent_soft: Color,
    pub focus_ring: Color,
    pub scrim: Color,
    pub inverse_muted: Color,
    pub spinner_track: Color,
    pub spinner_inverse: Color,
    pub ink_soft: Color,
    pub semantic: SemanticColors,
}

/// Border radius tokens in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub base: f32,
    pub xl: f32,
}

/// Spacing scale tokens in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub xxs: f32,
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
    pub xxxl: f32,
}

/// Shadow tokens.
#[derive(Clone, Debug, PartialEq)]
pub struct Shadows {
    pub whisper: Shadow,
    pub dialog: Shadow,
    pub focus_halo: Shadow,
    pub toast: Shadow,
    pub tooltip: Shadow,
    pub float: Shadow,
    pub drawer: Shadow,
    pub drawer_left: Shadow,
    pub sheet: Shadow,
    pub knob: Shadow,
    pub elevation: [Shadow; 4],
}

/// All tokens needed to render Trel components with GPUI for one scheme.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTheme {
    pub scheme: ColorScheme,
    pub colors: Colors,
    pub fonts: Fonts,
    pub typography: Typography,
    pub font_sizes: FontSizes,
    pub font_weights: FontWeights,
    pub line_heights: LineHeights,
    pub radii: Radii,
    pub spacing: Spacing,
    pub shadows: Shadows,
    pub motion: Motion,
    /// Non-fatal parse problems found while mapping custom token values.
    pub warnings: Vec<String>,
    /// Source token theme used to resolve [`NodeStyle`](trel_core::NodeStyle)
    /// layers (`StyleResolver`) for each rendered node.
    pub source: Theme,
}

impl ResolvedTheme {
    /// Resolves `theme` for `scheme`, falling back to the built-in
    /// `shadcn-zinc` token set for any token whose value cannot be parsed
    /// natively.
    pub fn new(theme: &Theme, scheme: ColorScheme) -> Self {
        // Missing/unparsable tokens fall back to the shadcn/ui Zinc baseline
        // regardless of scheme; `shadcn-zinc` carries paired dark values.
        let builtin = Theme::shadcn_zinc();
        let mut warnings = Vec::new();
        let colors = {
            let mut c = |var: &str| color_token(theme, &builtin, scheme, var, &mut warnings);
            let mut status = |prefix: &str| StatusColors {
                bg: c(&format!("--status-{prefix}-bg")),
                fg: c(&format!("--status-{prefix}-fg")),
                border: c(&format!("--status-{prefix}-border")),
                solid: c(&format!("--status-{prefix}-solid")),
                on_solid: c(&format!("--status-{prefix}-on-solid")),
            };
            let info = status("info");
            let success = status("success");
            let warning = status("warning");
            let danger = status("danger");
            Colors {
                canvas: c("--bg-canvas"),
                subtle: c("--bg-subtle"),
                hover: c("--bg-hover"),
                ink: c("--ink-primary"),
                ink_secondary: c("--ink-secondary"),
                ink_muted: c("--ink-muted"),
                hairline: c("--border-hairline"),
                strong: c("--border-strong"),
                btn_bg: c("--btn-bg"),
                btn_ink: c("--btn-ink"),
                btn_hover: c("--btn-hover"),
                accent_dot: c("--accent-dot"),
                accent_ink: c("--accent-ink"),
                video_canvas: c("--video-canvas"),
                accent_halo: c("--accent-halo"),
                accent_soft: c("--accent-soft"),
                focus_ring: c("--focus-ring"),
                scrim: c("--scrim"),
                inverse_muted: c("--inverse-muted"),
                spinner_track: c("--spinner-track"),
                spinner_inverse: c("--spinner-inverse"),
                ink_soft: c("--ink-soft"),
                semantic: SemanticColors {
                    surface: SurfaceColors {
                        canvas: c("--surface-canvas"),
                        subtle: c("--surface-subtle"),
                        sunken: c("--surface-sunken"),
                        raised: c("--surface-raised"),
                        overlay: c("--surface-overlay"),
                        hover: c("--surface-hover"),
                        active: c("--surface-active"),
                        selected: c("--surface-selected"),
                    },
                    text: TextColors {
                        primary: c("--text-primary"),
                        secondary: c("--text-secondary"),
                        tertiary: c("--text-tertiary"),
                        muted: c("--text-muted"),
                        inverse: c("--text-inverse"),
                        accent: c("--text-accent"),
                        link: c("--text-link"),
                    },
                    border: BorderColors {
                        default: c("--border-default"),
                        focus: c("--border-focus"),
                    },
                    status: StatusPalette {
                        info,
                        success,
                        warning,
                        danger,
                    },
                    accent: AccentColors {
                        default: c("--accent-default"),
                        soft: c("--accent-soft-color"),
                        hover: c("--accent-hover"),
                        ink: c("--accent-ink-color"),
                    },
                    chart: [
                        c("--chart-1"),
                        c("--chart-2"),
                        c("--chart-3"),
                        c("--chart-4"),
                        c("--chart-5"),
                    ],
                    sidebar: SidebarColors {
                        bg: c("--sidebar-bg"),
                        fg: c("--sidebar-fg"),
                        primary: c("--sidebar-primary"),
                        primary_fg: c("--sidebar-primary-fg"),
                        accent: c("--sidebar-accent"),
                        accent_fg: c("--sidebar-accent-fg"),
                        border: c("--sidebar-border"),
                        ring: c("--sidebar-ring"),
                    },
                    syntax: SyntaxColors {
                        bg: c("--syntax-bg"),
                        line_number: c("--syntax-line-number"),
                        keyword: c("--syntax-keyword"),
                        string: c("--syntax-string"),
                        comment: c("--syntax-comment"),
                        diff_add: c("--syntax-diff-add"),
                        diff_del: c("--syntax-diff-del"),
                    },
                    chat: ChatColors {
                        user_bubble_bg: c("--chat-user-bubble-bg"),
                        user_bubble_fg: c("--chat-user-bubble-fg"),
                        assistant_surface: c("--chat-assistant-surface"),
                        reasoning_bg: c("--chat-reasoning-bg"),
                        tool_card_bg: c("--chat-tool-card-bg"),
                        status_running: c("--chat-status-running"),
                        status_done: c("--chat-status-done"),
                        status_error: c("--chat-status-error"),
                    },
                },
            }
        };
        let fonts = Fonts {
            display: font_token(theme, &builtin, scheme, "--font-display", &mut warnings),
            body: font_token(theme, &builtin, scheme, "--font-body", &mut warnings),
            mono: font_token(theme, &builtin, scheme, "--font-mono", &mut warnings),
        };
        let typography = Typography::new(fonts.clone());
        let font_sizes = FontSizes {
            xs: px_token(
                theme,
                &builtin,
                scheme,
                "--font-size-xs",
                0.0,
                512.0,
                &mut warnings,
            ),
            sm: px_token(
                theme,
                &builtin,
                scheme,
                "--font-size-sm",
                0.0,
                512.0,
                &mut warnings,
            ),
            base: px_token(
                theme,
                &builtin,
                scheme,
                "--font-size-base",
                0.0,
                512.0,
                &mut warnings,
            ),
            lg: px_token(
                theme,
                &builtin,
                scheme,
                "--font-size-lg",
                0.0,
                512.0,
                &mut warnings,
            ),
            xl: px_token(
                theme,
                &builtin,
                scheme,
                "--font-size-xl",
                0.0,
                512.0,
                &mut warnings,
            ),
            xxl: px_token(
                theme,
                &builtin,
                scheme,
                "--font-size-2xl",
                0.0,
                512.0,
                &mut warnings,
            ),
        };
        let font_weights = FontWeights {
            regular: number_token(
                theme,
                &builtin,
                scheme,
                "--font-weight-regular",
                &mut warnings,
            ) as u16,
            medium: number_token(
                theme,
                &builtin,
                scheme,
                "--font-weight-medium",
                &mut warnings,
            ) as u16,
            semibold: number_token(
                theme,
                &builtin,
                scheme,
                "--font-weight-semibold",
                &mut warnings,
            ) as u16,
            bold: number_token(theme, &builtin, scheme, "--font-weight-bold", &mut warnings) as u16,
        };
        let line_heights = LineHeights {
            tight: number_token(
                theme,
                &builtin,
                scheme,
                "--line-height-tight",
                &mut warnings,
            ),
            normal: number_token(
                theme,
                &builtin,
                scheme,
                "--line-height-normal",
                &mut warnings,
            ),
            relaxed: number_token(
                theme,
                &builtin,
                scheme,
                "--line-height-relaxed",
                &mut warnings,
            ),
        };
        let radii = Radii {
            sm: px_token(
                theme,
                &builtin,
                scheme,
                "--radius-sm",
                0.0,
                256.0,
                &mut warnings,
            ),
            md: px_token(
                theme,
                &builtin,
                scheme,
                "--radius-md",
                0.0,
                256.0,
                &mut warnings,
            ),
            lg: px_token(
                theme,
                &builtin,
                scheme,
                "--radius-lg",
                0.0,
                256.0,
                &mut warnings,
            ),
            base: px_token(
                theme,
                &builtin,
                scheme,
                "--radius-base",
                0.0,
                256.0,
                &mut warnings,
            ),
            xl: px_token(
                theme,
                &builtin,
                scheme,
                "--radius-xl",
                0.0,
                256.0,
                &mut warnings,
            ),
        };
        let spacing = Spacing {
            xxs: px_token(
                theme,
                &builtin,
                scheme,
                "--space-xxs",
                0.0,
                256.0,
                &mut warnings,
            ),
            xs: px_token(
                theme,
                &builtin,
                scheme,
                "--space-xs",
                0.0,
                256.0,
                &mut warnings,
            ),
            sm: px_token(
                theme,
                &builtin,
                scheme,
                "--space-sm",
                0.0,
                256.0,
                &mut warnings,
            ),
            md: px_token(
                theme,
                &builtin,
                scheme,
                "--space-md",
                0.0,
                256.0,
                &mut warnings,
            ),
            lg: px_token(
                theme,
                &builtin,
                scheme,
                "--space-lg",
                0.0,
                256.0,
                &mut warnings,
            ),
            xl: px_token(
                theme,
                &builtin,
                scheme,
                "--space-xl",
                0.0,
                256.0,
                &mut warnings,
            ),
            xxl: px_token(
                theme,
                &builtin,
                scheme,
                "--space-2xl",
                0.0,
                256.0,
                &mut warnings,
            ),
            xxxl: px_token(
                theme,
                &builtin,
                scheme,
                "--space-3xl",
                0.0,
                256.0,
                &mut warnings,
            ),
        };
        let shadows = Shadows {
            whisper: shadow_token(theme, &builtin, scheme, "--shadow-whisper", &mut warnings),
            dialog: shadow_token(theme, &builtin, scheme, "--shadow-dialog", &mut warnings),
            focus_halo: shadow_token(theme, &builtin, scheme, "--focus-halo", &mut warnings),
            toast: shadow_token(theme, &builtin, scheme, "--shadow-toast", &mut warnings),
            tooltip: shadow_token(theme, &builtin, scheme, "--shadow-tooltip", &mut warnings),
            float: shadow_token(theme, &builtin, scheme, "--shadow-float", &mut warnings),
            drawer: shadow_token(theme, &builtin, scheme, "--shadow-drawer", &mut warnings),
            drawer_left: shadow_token(
                theme,
                &builtin,
                scheme,
                "--shadow-drawer-left",
                &mut warnings,
            ),
            sheet: shadow_token(theme, &builtin, scheme, "--shadow-sheet", &mut warnings),
            knob: shadow_token(theme, &builtin, scheme, "--shadow-knob", &mut warnings),
            elevation: std::array::from_fn(|index| {
                shadow_token(
                    theme,
                    &builtin,
                    scheme,
                    &format!("--elevation-{index}"),
                    &mut warnings,
                )
            }),
        };
        let motion = Motion {
            duration_fast: duration_token(
                theme,
                &builtin,
                scheme,
                "--motion-duration-fast",
                &mut warnings,
            ),
            duration_base: duration_token(
                theme,
                &builtin,
                scheme,
                "--motion-duration-base",
                &mut warnings,
            ),
            spring_stiffness: number_token(
                theme,
                &builtin,
                scheme,
                "--motion-spring-stiffness",
                &mut warnings,
            ),
            spring_damping: number_token(
                theme,
                &builtin,
                scheme,
                "--motion-spring-damping",
                &mut warnings,
            ),
            ease: ease_token(theme, &builtin, scheme, "--ease", &mut warnings),
        };
        Self {
            scheme,
            colors,
            fonts,
            typography,
            font_sizes,
            font_weights,
            line_heights,
            radii,
            spacing,
            shadows,
            motion,
            warnings,
            source: theme.clone(),
        }
    }

    /// The style resolver configured for this resolved theme's scheme.
    pub fn style_resolver(&self) -> StyleResolver<'_> {
        StyleResolver::new(
            &self.source,
            match self.scheme {
                ColorScheme::Light => ThemeScheme::Light,
                ColorScheme::Dark => ThemeScheme::Dark,
            },
        )
    }

    /// Resolves a node's `NodeStyle` layers (role default < variant/size <
    /// explicit style < active states) against this theme and scheme.
    pub fn resolve_style(&self, node: &Node) -> CompiledStyle {
        self.style_resolver().resolve_node(node)
    }

    /// Built-in shadcn/ui Zinc Light tokens (the default UI baseline).
    pub fn light() -> Self {
        Self::new(&Theme::shadcn_zinc(), ColorScheme::Light)
    }

    /// Built-in shadcn/ui Zinc Dark tokens (the default UI baseline).
    pub fn dark() -> Self {
        Self::new(&Theme::shadcn_zinc(), ColorScheme::Dark)
    }
}

fn token<'a>(theme: &'a Theme, scheme: ColorScheme, var: &str) -> Option<&'a str> {
    match scheme {
        ColorScheme::Light => theme.get(var),
        ColorScheme::Dark => theme.get_dark(var),
    }
}

fn color_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    warnings: &mut Vec<String>,
) -> Color {
    if let Some(raw) = token(theme, scheme, var) {
        if let Some(color) = Color::parse(raw) {
            return color;
        }
        warnings.push(format!(
            "{var}: cannot parse `{raw}` as a color; using the built-in default"
        ));
    }
    token(builtin, scheme, var)
        .and_then(Color::parse)
        .unwrap_or(Color::TRANSPARENT)
}

fn px_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    min: f32,
    max: f32,
    warnings: &mut Vec<String>,
) -> f32 {
    if let Some(raw) = token(theme, scheme, var) {
        if let Some(value) = parse_px(raw) {
            return value.clamp(min, max);
        }
        warnings.push(format!(
            "{var}: cannot parse `{raw}` as a pixel length; using the built-in default"
        ));
    }
    token(builtin, scheme, var)
        .and_then(parse_px)
        .map(|value| value.clamp(min, max))
        .unwrap_or(0.0)
}

fn font_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    warnings: &mut Vec<String>,
) -> FontStack {
    let raw = token(theme, scheme, var)
        .or_else(|| token(builtin, scheme, var))
        .unwrap_or_default();
    if raw.trim().is_empty() {
        warnings.push(format!("{var}: empty font stack; using the system UI font"));
    }
    FontStack::parse(raw)
}

fn shadow_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    warnings: &mut Vec<String>,
) -> Shadow {
    if let Some(raw) = token(theme, scheme, var) {
        if let Some(shadow) = Shadow::parse(raw) {
            return shadow;
        }
        warnings.push(format!(
            "{var}: cannot parse `{raw}` as a box shadow; using the built-in default"
        ));
    }
    token(builtin, scheme, var)
        .and_then(Shadow::parse)
        .unwrap_or_default()
}

fn duration_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    warnings: &mut Vec<String>,
) -> Duration {
    let parse =
        |raw: &str| parse_duration(raw).map(|duration| duration.min(Duration::from_secs(10)));
    if let Some(raw) = token(theme, scheme, var) {
        if let Some(duration) = parse(raw) {
            return duration;
        }
        warnings.push(format!(
            "{var}: cannot parse `{raw}` as a duration; using the built-in default"
        ));
    }
    token(builtin, scheme, var)
        .and_then(parse)
        .unwrap_or(Duration::from_millis(150))
}

fn number_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    warnings: &mut Vec<String>,
) -> f32 {
    let parse = |raw: &str| {
        raw.trim()
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
    };
    if let Some(raw) = token(theme, scheme, var) {
        if let Some(value) = parse(raw) {
            return value;
        }
        warnings.push(format!(
            "{var}: cannot parse `{raw}` as a number; using the built-in default"
        ));
    }
    token(builtin, scheme, var).and_then(parse).unwrap_or(0.0)
}

fn ease_token(
    theme: &Theme,
    builtin: &Theme,
    scheme: ColorScheme,
    var: &str,
    warnings: &mut Vec<String>,
) -> Easing {
    if let Some(raw) = token(theme, scheme, var) {
        if let Some(easing) = Easing::parse(raw) {
            return easing;
        }
        warnings.push(format!(
            "{var}: cannot parse `{raw}` as cubic-bezier easing; using the built-in default"
        ));
    }
    token(builtin, scheme, var)
        .and_then(Easing::parse)
        .unwrap_or_default()
}

impl From<Color> for Rgba {
    fn from(color: Color) -> Self {
        color.to_gpui()
    }
}

impl From<Color> for Hsla {
    fn from(color: Color) -> Self {
        color.to_hsla()
    }
}

impl From<Color> for gpui::Fill {
    fn from(color: Color) -> Self {
        gpui::Fill::Color(color.to_hsla().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 0.002, "expected {b}, got {a}");
    }

    #[test]
    fn parses_hex_colors_in_all_lengths() {
        let c = Color::parse("#171717").unwrap();
        approx(c.r, 0x17 as f32 / 255.0);
        approx(c.g, 0x17 as f32 / 255.0);
        approx(c.b, 0x17 as f32 / 255.0);
        approx(c.a, 1.0);

        let short = Color::parse("#fff").unwrap();
        approx(short.r, 1.0);
        approx(short.g, 1.0);
        approx(short.b, 1.0);

        let with_alpha = Color::parse("#FF000080").unwrap();
        approx(with_alpha.r, 1.0);
        approx(with_alpha.g, 0.0);
        approx(with_alpha.b, 0.0);
        approx(with_alpha.a, 0x80 as f32 / 255.0);

        let short_alpha = Color::parse("#0f08").unwrap();
        approx(short_alpha.g, 1.0);
        approx(short_alpha.a, 8.0 / 15.0);
        assert_eq!(Color::parse("#12345"), None);
        assert_eq!(Color::parse("#ggg"), None);
    }

    #[test]
    fn parses_rgb_rgba_and_hsl_functions() {
        let rgba = Color::parse("rgba(23, 23, 23, 0.08)").unwrap();
        approx(rgba.r, 23.0 / 255.0);
        approx(rgba.a, 0.08);

        let rgb_percent = Color::parse("rgb(100%, 0%, 50%)").unwrap();
        approx(rgb_percent.r, 1.0);
        approx(rgb_percent.b, 0.5);

        let modern = Color::parse("rgb(255 0 0 / 50%)").unwrap();
        approx(modern.r, 1.0);
        approx(modern.a, 0.5);

        let hsl = Color::parse("hsl(0, 100%, 50%)").unwrap();
        approx(hsl.r, 1.0);
        approx(hsl.g, 0.0);
        approx(hsl.b, 0.0);

        let blue = Color::parse("hsla(240deg, 100%, 50%, 0.5)").unwrap();
        approx(blue.b, 1.0);
        approx(blue.a, 0.5);

        assert_eq!(Color::parse("rgb(1, 2)"), None);
        assert_eq!(Color::parse("var(--x)"), None);
        assert_eq!(Color::parse("not a color"), None);
    }

    #[test]
    fn parses_px_and_durations() {
        approx(parse_px("12px").unwrap(), 12.0);
        approx(parse_px("8").unwrap(), 8.0);
        assert_eq!(parse_px("1rem"), None);
        assert_eq!(parse_duration("150ms").unwrap(), Duration::from_millis(150));
        assert_eq!(parse_duration("150").unwrap(), Duration::from_millis(150));
        assert_eq!(parse_duration("0.22s").unwrap(), Duration::from_millis(220));
        assert_eq!(parse_duration("-5ms").unwrap(), Duration::ZERO);
        assert_eq!(parse_duration("fast"), None);
    }

    #[test]
    fn parses_single_and_multiple_shadows() {
        let single = Shadow::parse("0 1px 2px rgba(0, 0, 0, 0.03)").unwrap();
        assert_eq!(single.layers.len(), 1);
        let layer = single.layers[0];
        approx(layer.offset_x, 0.0);
        approx(layer.offset_y, 1.0);
        approx(layer.blur, 2.0);
        approx(layer.spread, 0.0);
        approx(layer.color.a, 0.03);
        assert!(!layer.inset);

        let dialog =
            Shadow::parse("0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)")
                .unwrap();
        assert_eq!(dialog.layers.len(), 2);
        approx(dialog.layers[1].offset_y, 16.0);
        approx(dialog.layers[1].blur, 40.0);
        approx(dialog.layers[1].color.a, 0.08);

        let halo = Shadow::parse("0 0 0 3px rgba(23, 23, 23, 0.08)").unwrap();
        approx(halo.layers[0].spread, 3.0);

        let inset = Shadow::parse("inset 0 2px 4px #000000").unwrap();
        assert!(inset.layers[0].inset);
        assert_eq!(inset.to_gpui().len(), 1);

        assert_eq!(Shadow::parse("0 1px"), None);
        assert_eq!(Shadow::parse("rgba(0, 0, 0, 0.1)"), None);
    }

    #[test]
    fn parses_cubic_bezier_easing() {
        let ease = Easing::parse("cubic-bezier(0.2, 0.8, 0.2, 1)").unwrap();
        assert_eq!(ease.points, [0.2, 0.8, 0.2, 1.0]);
        assert_eq!(Easing::parse("ease-in"), None);
        assert_eq!(Easing::parse("cubic-bezier(0.2, 0.8)"), None);
    }

    #[test]
    fn builtin_light_theme_maps_shadcn_zinc_tokens() {
        let theme = ResolvedTheme::light();
        assert_eq!(theme.scheme, ColorScheme::Light);
        assert!(theme.warnings.is_empty(), "{:?}", theme.warnings);
        assert_eq!(theme.colors.canvas, Color::parse("#FFFFFF").unwrap());
        assert_eq!(theme.colors.ink, Color::parse("#09090B").unwrap());
        assert_eq!(theme.colors.accent_dot, Color::parse("#18181B").unwrap());
        approx(theme.radii.sm, 6.0);
        approx(theme.radii.md, 8.0);
        approx(theme.radii.lg, 10.0);
        approx(theme.spacing.xxs, 2.0);
        approx(theme.spacing.sm, 8.0);
        approx(theme.spacing.xxxl, 48.0);
        assert_eq!(theme.shadows.dialog.layers.len(), 2);
        approx(theme.shadows.focus_halo.layers[0].spread, 3.0);
        assert_eq!(theme.motion.duration_fast, Duration::from_millis(150));
        assert_eq!(theme.motion.duration_base, Duration::from_millis(220));
        approx(theme.motion.spring_stiffness, 240.0);
        approx(theme.motion.spring_damping, 28.0);
        assert_eq!(theme.motion.ease.points, [0.2, 0.8, 0.2, 1.0]);
    }

    #[test]
    fn builtin_dark_theme_uses_shadcn_zinc_dark_colors() {
        let theme = ResolvedTheme::dark();
        assert_eq!(theme.scheme, ColorScheme::Dark);
        assert!(theme.warnings.is_empty(), "{:?}", theme.warnings);
        assert_eq!(theme.colors.canvas, Color::parse("#09090B").unwrap());
        assert_eq!(theme.colors.ink, Color::parse("#FAFAFA").unwrap());
        assert_eq!(theme.colors.btn_bg, Color::parse("#FAFAFA").unwrap());
        assert_eq!(theme.colors.accent_dot, Color::parse("#FAFAFA").unwrap());
    }

    #[test]
    fn legacy_geist_light_and_dark_themes_still_resolve() {
        let light = ResolvedTheme::new(&Theme::light(), ColorScheme::Light);
        assert_eq!(light.colors.canvas, Color::parse("#FFFFFF").unwrap());
        assert_eq!(light.colors.ink, Color::parse("#171717").unwrap());
        assert_eq!(light.colors.accent_dot, Color::parse("#0070F3").unwrap());
        approx(light.radii.lg, 12.0);

        let dark = ResolvedTheme::new(&Theme::dark(), ColorScheme::Dark);
        assert_eq!(dark.colors.canvas, Color::parse("#0A0A0A").unwrap());
        assert_eq!(dark.colors.ink, Color::parse("#EDEDED").unwrap());
        assert_eq!(dark.colors.btn_bg, Color::parse("#EDEDED").unwrap());
        assert_eq!(dark.colors.accent_dot, Color::parse("#3B9EFF").unwrap());
    }

    #[test]
    fn render_options_default_to_shadcn_zinc_and_missing_tokens_fall_back_to_it() {
        let options = crate::view::RenderOptions::default();
        assert_eq!(options.theme, Theme::shadcn_zinc());
        let resolved = options.resolved_theme();
        assert_eq!(resolved.colors.ink, Color::parse("#09090B").unwrap());

        // A partial theme with a missing token uses the shadcn-zinc builtin.
        let partial = Theme::overrides_from_toml("[color]\ncanvas = \"#FEFEFE\"\n")
            .expect("partial theme extends light");
        let resolved = ResolvedTheme::new(&partial, ColorScheme::Light);
        assert_eq!(resolved.colors.canvas, Color::parse("#FEFEFE").unwrap());
        assert_eq!(resolved.colors.ink, Color::parse("#171717").unwrap());
        let sparse = Theme::shadcn_zinc();
        assert!(sparse.has_token("surface.raised"));
    }

    #[test]
    fn custom_theme_overrides_and_dark_tokens_are_respected() {
        let theme = Theme::overrides_from_toml(
            r##"
[color]
canvas = "#FEFEFE"
accent_dot = "#FF5500"
[radius]
md = 10
[space]
sm = 10
[dark.color]
canvas = "#050505"
[dark.shadow]
dialog = "0 16px 40px rgba(0, 0, 0, 0.6)"
"##,
        )
        .unwrap();

        let light = ResolvedTheme::new(&theme, ColorScheme::Light);
        assert_eq!(light.colors.canvas, Color::parse("#FEFEFE").unwrap());
        assert_eq!(light.colors.accent_dot, Color::parse("#FF5500").unwrap());
        // Untouched tokens keep built-in Geist Light values.
        assert_eq!(light.colors.ink, Color::parse("#171717").unwrap());
        approx(light.radii.md, 10.0);
        approx(light.spacing.sm, 10.0);

        let dark = ResolvedTheme::new(&theme, ColorScheme::Dark);
        assert_eq!(dark.colors.canvas, Color::parse("#050505").unwrap());
        assert_eq!(dark.colors.ink, Color::parse("#EDEDED").unwrap());
        assert_eq!(dark.shadows.dialog.layers.len(), 1);
        approx(dark.shadows.dialog.layers[0].blur, 40.0);
        approx(dark.shadows.dialog.layers[0].color.a, 0.6);
    }

    #[test]
    fn unparsable_custom_effect_value_falls_back_with_warning() {
        let theme = Theme::overrides_from_toml(
            r##"
[effect]
accent_halo = "linear-gradient(90deg, #000 0%, #fff 100%)"
scrim = "rgba(1, 2, 3, 0.75)"
"##,
        )
        .unwrap();
        let resolved = ResolvedTheme::new(&theme, ColorScheme::Light);
        assert_eq!(
            resolved.colors.accent_halo,
            Color::parse("rgba(24, 24, 27, 0.12)").unwrap()
        );
        assert_eq!(
            resolved.colors.scrim,
            Color::parse("rgba(1, 2, 3, 0.75)").unwrap()
        );
        assert_eq!(resolved.warnings.len(), 1);
        assert!(resolved.warnings[0].contains("--accent-halo"));
    }

    #[test]
    fn color_converts_to_gpui_types() {
        let color = Color::new(1.0, 0.5, 0.25, 0.75);
        let rgba = color.to_gpui();
        approx(rgba.r, 1.0);
        approx(rgba.g, 0.5);
        approx(rgba.b, 0.25);
        approx(rgba.a, 0.75);
        let hsla: Hsla = color.into();
        let back: Rgba = hsla.into();
        approx(back.r, 1.0);
        approx(back.g, 0.5);
        approx(back.b, 0.25);
        approx(back.a, 0.75);
    }
}
