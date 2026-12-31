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

pub mod style;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

pub use style::{
    role_default_style, shadcn_component_role, size_style, validate_node_style, validate_style,
    validate_tree_style, variant_style, CompiledBackground, CompiledBorder, CompiledFontSize,
    CompiledGradientStop, CompiledRadius, CompiledStyle, CompiledTextStyle, ResolvedColor,
    ResolvedDimension, ResolvedShadow, StyleCache, StyleCacheKey, StyleResolver, ThemeScheme,
    SHADCN_COMPONENTS,
};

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

/// Built-in shadcn/ui Zinc theme (light + paired dark overrides).
///
/// Visual baseline: shadcn/ui New York + Zinc palette, `--radius: 0.625rem`
/// (`10px`), border/input/ring semantics, primary/destructive accents, chart and
/// sidebar tokens. Colors use equivalent hex values so CSS and GPUI resolve the
/// exact same RGBA without an extra color-function parser.
pub const SHADCN_ZINC_TOML: &str = r##"
extends = "light"

[color]
canvas = "#FFFFFF"
subtle = "#F4F4F5"
hover = "#F4F4F5"
ink = "#09090B"
secondary = "#52525B"
muted = "#71717A"
hairline = "#E4E4E7"
strong = "#D4D4D8"
btn_bg = "#18181B"
btn_ink = "#FAFAFA"
btn_hover = "#27272A"
accent_dot = "#18181B"
accent_ink = "#FAFAFA"

[surface]
canvas = "#FFFFFF"
subtle = "#F4F4F5"
sunken = "#F4F4F5"
raised = "#FFFFFF"
overlay = "#FFFFFF"
hover = "#F4F4F5"
active = "#E4E4E7"
selected = "#F4F4F5"

[text]
primary = "#09090B"
secondary = "#52525B"
tertiary = "#71717A"
muted = "#A1A1AA"
inverse = "#FAFAFA"
accent = "#18181B"
link = "#2563EB"

[border]
default = "#E4E4E7"
focus = "#A1A1AA"

[status.info]
bg = "#EFF6FF"
fg = "#1D4ED8"
border = "#BFDBFE"
solid = "#2563EB"
on_solid = "#FFFFFF"

[status.success]
bg = "#F0FDF4"
fg = "#15803D"
border = "#BBF7D0"
solid = "#16A34A"
on_solid = "#FFFFFF"

[status.warning]
bg = "#FFFBEB"
fg = "#B45309"
border = "#FDE68A"
solid = "#D97706"
on_solid = "#FFFFFF"

[status.danger]
bg = "#FEF2F2"
fg = "#B91C1C"
border = "#FECACA"
solid = "#EF4444"
on_solid = "#FAFAFA"

[accent]
default = "#18181B"
soft = "#F4F4F5"
hover = "#27272A"
ink = "#FAFAFA"

[chart]
"1" = "#E76E50"
"2" = "#2A9D90"
"3" = "#274754"
"4" = "#E8C468"
"5" = "#F4A261"

[sidebar]
bg = "#FAFAFA"
fg = "#09090B"
primary = "#18181B"
primary_fg = "#FAFAFA"
accent = "#F4F4F5"
accent_fg = "#09090B"
border = "#E4E4E7"
ring = "#A1A1AA"

[syntax]
bg = "#FAFAFA"
line_number = "#A1A1AA"
keyword = "#7C3AED"
string = "#16A34A"
comment = "#71717A"
diff_add = "#16A34A"
diff_del = "#DC2626"

[chat]
user_bubble_bg = "#18181B"
user_bubble_fg = "#FAFAFA"
assistant_surface = "#FFFFFF"
reasoning_bg = "#F4F4F5"
tool_card_bg = "#FAFAFA"
status_running = "#2563EB"
status_done = "#16A34A"
status_error = "#DC2626"

[effect]
accent_halo = "rgba(24, 24, 27, 0.12)"
accent_soft = "rgba(24, 24, 27, 0.08)"
focus_ring = "rgba(161, 161, 170, 0.5)"
scrim = "rgba(0, 0, 0, 0.5)"
inverse_muted = "rgba(250, 250, 250, 0.72)"
spinner_track = "rgba(24, 24, 27, 0.16)"
spinner_inverse = "rgba(255, 255, 255, 0.24)"
ink_soft = "rgba(24, 24, 27, 0.06)"

[elevation]
"0" = "0 0 0 0 rgba(0, 0, 0, 0)"
"1" = "0 1px 2px 0 rgba(0, 0, 0, 0.05)"
"2" = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"
"3" = "0 2px 4px 0 rgba(0, 0, 0, 0.05), 0 12px 32px 0 rgba(0, 0, 0, 0.12)"

[shadow]
whisper = "0 1px 2px 0 rgba(0, 0, 0, 0.05)"
dialog = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"
focus_halo = "0 0 0 3px rgba(161, 161, 170, 0.5)"
toast = "0 2px 4px 0 rgba(0, 0, 0, 0.05), 0 12px 32px 0 rgba(0, 0, 0, 0.12)"
tooltip = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"
float = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"

[radius]
base = 10
sm = 6
md = 8
lg = 10
xl = 14

[dark.color]
canvas = "#09090B"
subtle = "#18181B"
hover = "#27272A"
ink = "#FAFAFA"
secondary = "#D4D4D8"
muted = "#71717A"
hairline = "#27272A"
strong = "#3F3F46"
btn_bg = "#FAFAFA"
btn_ink = "#18181B"
btn_hover = "#D4D4D8"
accent_dot = "#FAFAFA"
accent_ink = "#18181B"

[dark.surface]
canvas = "#09090B"
subtle = "#18181B"
sunken = "#09090B"
raised = "#09090B"
overlay = "#09090B"
hover = "#27272A"
active = "#3F3F46"
selected = "#27272A"

[dark.text]
primary = "#FAFAFA"
secondary = "#D4D4D8"
tertiary = "#A1A1AA"
muted = "#71717A"
inverse = "#09090B"
accent = "#FAFAFA"
link = "#60A5FA"

[dark.border]
default = "#27272A"
focus = "#D4D4D8"

[dark.status.info]
bg = "#172554"
fg = "#93C5FD"
border = "#1E40AF"
solid = "#3B82F6"
on_solid = "#FFFFFF"

[dark.status.success]
bg = "#052E16"
fg = "#86EFAC"
border = "#166534"
solid = "#22C55E"
on_solid = "#052E16"

[dark.status.warning]
bg = "#451A03"
fg = "#FCD34D"
border = "#92400E"
solid = "#F59E0B"
on_solid = "#1C1404"

[dark.status.danger]
bg = "#450A0A"
fg = "#FCA5A5"
border = "#991B1B"
solid = "#EF4444"
on_solid = "#FAFAFA"

[dark.accent]
default = "#FAFAFA"
soft = "#27272A"
hover = "#3F3F46"
ink = "#18181B"

[dark.chart]
"1" = "#60A5FA"
"2" = "#34D399"
"3" = "#FBBF24"
"4" = "#F87171"
"5" = "#A78BFA"

[dark.sidebar]
bg = "#09090B"
fg = "#FAFAFA"
primary = "#FAFAFA"
primary_fg = "#18181B"
accent = "#27272A"
accent_fg = "#FAFAFA"
border = "#27272A"
ring = "#D4D4D8"

[dark.syntax]
bg = "#09090B"
line_number = "#52525B"
keyword = "#C084FC"
string = "#4ADE80"
comment = "#71717A"
diff_add = "#22C55E"
diff_del = "#F87171"

[dark.effect]
accent_halo = "rgba(250, 250, 250, 0.12)"
accent_soft = "rgba(250, 250, 250, 0.08)"
focus_ring = "rgba(212, 212, 216, 0.4)"
scrim = "rgba(0, 0, 0, 0.6)"
inverse_muted = "rgba(9, 9, 11, 0.72)"
spinner_track = "rgba(250, 250, 250, 0.18)"
spinner_inverse = "rgba(24, 24, 27, 0.24)"
ink_soft = "rgba(250, 250, 250, 0.08)"

[dark.chat]
user_bubble_bg = "#FAFAFA"
user_bubble_fg = "#18181B"
assistant_surface = "#09090B"
reasoning_bg = "#18181B"
tool_card_bg = "#18181B"
status_running = "#60A5FA"
status_done = "#4ADE80"
status_error = "#F87171"

[dark.elevation]
"0" = "0 0 0 0 rgba(0, 0, 0, 0)"
"1" = "0 1px 2px 0 rgba(0, 0, 0, 0.3)"
"2" = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
"3" = "0 2px 4px 0 rgba(0, 0, 0, 0.35), 0 12px 32px 0 rgba(0, 0, 0, 0.5)"

[dark.shadow]
whisper = "0 1px 2px 0 rgba(0, 0, 0, 0.3)"
dialog = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
focus_halo = "0 0 0 3px rgba(212, 212, 216, 0.35)"
toast = "0 2px 4px 0 rgba(0, 0, 0, 0.35), 0 12px 32px 0 rgba(0, 0, 0, 0.5)"
tooltip = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
float = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
"##;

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
    "color",
    "font",
    "radius",
    "space",
    "shadow",
    "motion",
    "effect",
    "surface",
    "text",
    "border",
    "status",
    "accent",
    "chart",
    "sidebar",
    "elevation",
    "syntax",
    "chat",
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
    // ---- Semantic surface scale ---------------------------------------------------------
    optional(
        "surface",
        "canvas",
        "--surface-canvas",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "surface",
        "subtle",
        "--surface-subtle",
        TokenKind::Color,
        "#FAFAFA",
        "#111111",
    ),
    optional(
        "surface",
        "sunken",
        "--surface-sunken",
        TokenKind::Color,
        "#F5F5F5",
        "#050505",
    ),
    optional(
        "surface",
        "raised",
        "--surface-raised",
        TokenKind::Color,
        "#FFFFFF",
        "#141414",
    ),
    optional(
        "surface",
        "overlay",
        "--surface-overlay",
        TokenKind::Color,
        "#FFFFFF",
        "#1C1C1C",
    ),
    optional(
        "surface",
        "hover",
        "--surface-hover",
        TokenKind::Color,
        "#F5F5F5",
        "#1C1C1C",
    ),
    optional(
        "surface",
        "active",
        "--surface-active",
        TokenKind::Color,
        "#EBEBEB",
        "#262626",
    ),
    optional(
        "surface",
        "selected",
        "--surface-selected",
        TokenKind::Color,
        "#F0F0F0",
        "#222222",
    ),
    // ---- Semantic text scale ------------------------------------------------------------
    optional(
        "text",
        "primary",
        "--text-primary",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    optional(
        "text",
        "secondary",
        "--text-secondary",
        TokenKind::Color,
        "#666666",
        "#A1A1A1",
    ),
    optional(
        "text",
        "tertiary",
        "--text-tertiary",
        TokenKind::Color,
        "#737373",
        "#8A8A8A",
    ),
    optional(
        "text",
        "muted",
        "--text-muted",
        TokenKind::Color,
        "#8F8F8F",
        "#737373",
    ),
    optional(
        "text",
        "inverse",
        "--text-inverse",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "text",
        "accent",
        "--text-accent",
        TokenKind::Color,
        "#0070F3",
        "#3B9EFF",
    ),
    optional(
        "text",
        "link",
        "--text-link",
        TokenKind::Color,
        "#0070F3",
        "#3B9EFF",
    ),
    // ---- Semantic border scale (hairline/strong alias the legacy color tokens) ---------
    optional(
        "border",
        "default",
        "--border-default",
        TokenKind::Color,
        "#EAEAEA",
        "#262626",
    ),
    optional(
        "border",
        "focus",
        "--border-focus",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    // ---- Status scale -------------------------------------------------------------------
    optional(
        "status",
        "info.bg",
        "--status-info-bg",
        TokenKind::Color,
        "#EAF4FF",
        "#0F2238",
    ),
    optional(
        "status",
        "info.fg",
        "--status-info-fg",
        TokenKind::Color,
        "#0B5CAD",
        "#8CC8FF",
    ),
    optional(
        "status",
        "info.border",
        "--status-info-border",
        TokenKind::Color,
        "#B9DAFF",
        "#1E4A7A",
    ),
    optional(
        "status",
        "info.solid",
        "--status-info-solid",
        TokenKind::Color,
        "#0070F3",
        "#3B9EFF",
    ),
    optional(
        "status",
        "info.on_solid",
        "--status-info-on-solid",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "status",
        "success.bg",
        "--status-success-bg",
        TokenKind::Color,
        "#ECFDF3",
        "#0D2818",
    ),
    optional(
        "status",
        "success.fg",
        "--status-success-fg",
        TokenKind::Color,
        "#166534",
        "#86EFAC",
    ),
    optional(
        "status",
        "success.border",
        "--status-success-border",
        TokenKind::Color,
        "#BBF7D0",
        "#1E5A3A",
    ),
    optional(
        "status",
        "success.solid",
        "--status-success-solid",
        TokenKind::Color,
        "#16A34A",
        "#22C55E",
    ),
    optional(
        "status",
        "success.on_solid",
        "--status-success-on-solid",
        TokenKind::Color,
        "#FFFFFF",
        "#052E16",
    ),
    optional(
        "status",
        "warning.bg",
        "--status-warning-bg",
        TokenKind::Color,
        "#FFFBEB",
        "#2E2105",
    ),
    optional(
        "status",
        "warning.fg",
        "--status-warning-fg",
        TokenKind::Color,
        "#92400E",
        "#FCD34D",
    ),
    optional(
        "status",
        "warning.border",
        "--status-warning-border",
        TokenKind::Color,
        "#FDE68A",
        "#6B4E12",
    ),
    optional(
        "status",
        "warning.solid",
        "--status-warning-solid",
        TokenKind::Color,
        "#D97706",
        "#F59E0B",
    ),
    optional(
        "status",
        "warning.on_solid",
        "--status-warning-on-solid",
        TokenKind::Color,
        "#FFFFFF",
        "#1C1404",
    ),
    optional(
        "status",
        "danger.bg",
        "--status-danger-bg",
        TokenKind::Color,
        "#FEF2F2",
        "#2E0D0D",
    ),
    optional(
        "status",
        "danger.fg",
        "--status-danger-fg",
        TokenKind::Color,
        "#B91C1C",
        "#FCA5A5",
    ),
    optional(
        "status",
        "danger.border",
        "--status-danger-border",
        TokenKind::Color,
        "#FECACA",
        "#6B1E1E",
    ),
    optional(
        "status",
        "danger.solid",
        "--status-danger-solid",
        TokenKind::Color,
        "#DC2626",
        "#EF4444",
    ),
    optional(
        "status",
        "danger.on_solid",
        "--status-danger-on-solid",
        TokenKind::Color,
        "#FFFFFF",
        "#2E0D0D",
    ),
    // ---- Accent / charts / sidebar -------------------------------------------------------
    optional(
        "accent",
        "default",
        "--accent-default",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    optional(
        "accent",
        "soft",
        "--accent-soft-color",
        TokenKind::Color,
        "#F0F0F0",
        "#262626",
    ),
    optional(
        "accent",
        "hover",
        "--accent-hover",
        TokenKind::Color,
        "#383838",
        "#D4D4D4",
    ),
    optional(
        "accent",
        "ink",
        "--accent-ink-color",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "chart",
        "1",
        "--chart-1",
        TokenKind::Color,
        "#E76E50",
        "#60A5FA",
    ),
    optional(
        "chart",
        "2",
        "--chart-2",
        TokenKind::Color,
        "#2A9D90",
        "#34D399",
    ),
    optional(
        "chart",
        "3",
        "--chart-3",
        TokenKind::Color,
        "#274754",
        "#FBBF24",
    ),
    optional(
        "chart",
        "4",
        "--chart-4",
        TokenKind::Color,
        "#E8C468",
        "#F87171",
    ),
    optional(
        "chart",
        "5",
        "--chart-5",
        TokenKind::Color,
        "#F4A261",
        "#A78BFA",
    ),
    optional(
        "sidebar",
        "bg",
        "--sidebar-bg",
        TokenKind::Color,
        "#FAFAFA",
        "#090909",
    ),
    optional(
        "sidebar",
        "fg",
        "--sidebar-fg",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    optional(
        "sidebar",
        "primary",
        "--sidebar-primary",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    optional(
        "sidebar",
        "primary_fg",
        "--sidebar-primary-fg",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "sidebar",
        "accent",
        "--sidebar-accent",
        TokenKind::Color,
        "#F5F5F5",
        "#1C1C1C",
    ),
    optional(
        "sidebar",
        "accent_fg",
        "--sidebar-accent-fg",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    optional(
        "sidebar",
        "border",
        "--sidebar-border",
        TokenKind::Color,
        "#EAEAEA",
        "#262626",
    ),
    optional(
        "sidebar",
        "ring",
        "--sidebar-ring",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    // ---- Elevation shadows --------------------------------------------------------------
    optional(
        "elevation",
        "0",
        "--elevation-0",
        TokenKind::Shadow,
        "0 0 0 0 rgba(0, 0, 0, 0)",
        "0 0 0 0 rgba(0, 0, 0, 0)",
    ),
    optional(
        "elevation",
        "1",
        "--elevation-1",
        TokenKind::Shadow,
        "0 1px 2px 0 rgba(0, 0, 0, 0.05)",
        "0 1px 2px 0 rgba(0, 0, 0, 0.3)",
    ),
    optional(
        "elevation",
        "2",
        "--elevation-2",
        TokenKind::Shadow,
        "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)",
        "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)",
    ),
    optional(
        "elevation",
        "3",
        "--elevation-3",
        TokenKind::Shadow,
        "0 2px 4px 0 rgba(0, 0, 0, 0.05), 0 12px 32px 0 rgba(0, 0, 0, 0.12)",
        "0 2px 4px 0 rgba(0, 0, 0, 0.35), 0 12px 32px 0 rgba(0, 0, 0, 0.5)",
    ),
    // ---- Syntax highlighting ------------------------------------------------------------
    optional(
        "syntax",
        "bg",
        "--syntax-bg",
        TokenKind::Color,
        "#FAFAFA",
        "#0A0A0A",
    ),
    optional(
        "syntax",
        "line_number",
        "--syntax-line-number",
        TokenKind::Color,
        "#8F8F8F",
        "#737373",
    ),
    optional(
        "syntax",
        "keyword",
        "--syntax-keyword",
        TokenKind::Color,
        "#7C3AED",
        "#C084FC",
    ),
    optional(
        "syntax",
        "string",
        "--syntax-string",
        TokenKind::Color,
        "#16A34A",
        "#4ADE80",
    ),
    optional(
        "syntax",
        "comment",
        "--syntax-comment",
        TokenKind::Color,
        "#71717A",
        "#71717A",
    ),
    optional(
        "syntax",
        "diff_add",
        "--syntax-diff-add",
        TokenKind::Color,
        "#16A34A",
        "#22C55E",
    ),
    optional(
        "syntax",
        "diff_del",
        "--syntax-diff-del",
        TokenKind::Color,
        "#DC2626",
        "#EF4444",
    ),
    // ---- Chat / agent workspace tokens --------------------------------------------------
    optional(
        "chat",
        "user_bubble_bg",
        "--chat-user-bubble-bg",
        TokenKind::Color,
        "#171717",
        "#EDEDED",
    ),
    optional(
        "chat",
        "user_bubble_fg",
        "--chat-user-bubble-fg",
        TokenKind::Color,
        "#FFFFFF",
        "#0A0A0A",
    ),
    optional(
        "chat",
        "assistant_surface",
        "--chat-assistant-surface",
        TokenKind::Color,
        "#FFFFFF",
        "#141414",
    ),
    optional(
        "chat",
        "reasoning_bg",
        "--chat-reasoning-bg",
        TokenKind::Color,
        "#FAFAFA",
        "#111111",
    ),
    optional(
        "chat",
        "tool_card_bg",
        "--chat-tool-card-bg",
        TokenKind::Color,
        "#FAFAFA",
        "#141414",
    ),
    optional(
        "chat",
        "status_running",
        "--chat-status-running",
        TokenKind::Color,
        "#0070F3",
        "#3B9EFF",
    ),
    optional(
        "chat",
        "status_done",
        "--chat-status-done",
        TokenKind::Color,
        "#16A34A",
        "#22C55E",
    ),
    optional(
        "chat",
        "status_error",
        "--chat-status-error",
        TokenKind::Color,
        "#DC2626",
        "#EF4444",
    ),
    // ---- Type scale ---------------------------------------------------------------------
    optional(
        "font",
        "size_xs",
        "--font-size-xs",
        TokenKind::Pixels,
        "12px",
        "12px",
    ),
    optional(
        "font",
        "size_sm",
        "--font-size-sm",
        TokenKind::Pixels,
        "14px",
        "14px",
    ),
    optional(
        "font",
        "size_base",
        "--font-size-base",
        TokenKind::Pixels,
        "16px",
        "16px",
    ),
    optional(
        "font",
        "size_lg",
        "--font-size-lg",
        TokenKind::Pixels,
        "18px",
        "18px",
    ),
    optional(
        "font",
        "size_xl",
        "--font-size-xl",
        TokenKind::Pixels,
        "20px",
        "20px",
    ),
    optional(
        "font",
        "size_2xl",
        "--font-size-2xl",
        TokenKind::Pixels,
        "24px",
        "24px",
    ),
    optional(
        "font",
        "weight_regular",
        "--font-weight-regular",
        TokenKind::Number,
        "400",
        "400",
    ),
    optional(
        "font",
        "weight_medium",
        "--font-weight-medium",
        TokenKind::Number,
        "500",
        "500",
    ),
    optional(
        "font",
        "weight_semibold",
        "--font-weight-semibold",
        TokenKind::Number,
        "600",
        "600",
    ),
    optional(
        "font",
        "weight_bold",
        "--font-weight-bold",
        TokenKind::Number,
        "700",
        "700",
    ),
    optional(
        "font",
        "line_height_tight",
        "--line-height-tight",
        TokenKind::CssValue,
        "1.25",
        "1.25",
    ),
    optional(
        "font",
        "line_height_normal",
        "--line-height-normal",
        TokenKind::CssValue,
        "1.5",
        "1.5",
    ),
    optional(
        "font",
        "line_height_relaxed",
        "--line-height-relaxed",
        TokenKind::CssValue,
        "1.6",
        "1.6",
    ),
    // ---- Shadcn radius scale ------------------------------------------------------------
    optional(
        "radius",
        "base",
        "--radius-base",
        TokenKind::Pixels,
        "10px",
        "10px",
    ),
    optional(
        "radius",
        "xl",
        "--radius-xl",
        TokenKind::Pixels,
        "14px",
        "14px",
    ),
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
    // `border.hairline` / `border.strong` are semantic aliases of the legacy
    // `color.hairline` / `color.strong` tokens so existing themes keep one source of truth.
    if section == "border" {
        match key {
            "hairline" => return spec_from_table("color", "hairline"),
            "strong" => return spec_from_table("color", "strong"),
            _ => {}
        }
    }
    TOKEN_SPECS
        .iter()
        .find(|spec| spec.section == section && spec.key == key)
}

fn section_keys(section: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = TOKEN_SPECS
        .iter()
        .filter(|spec| spec.section == section)
        .map(|spec| spec.key)
        .collect();
    if section == "border" {
        keys.extend(["hairline", "strong"]);
    }
    keys
}

/// Resolves a semantic token name such as `surface.raised`, `status.danger.solid`,
/// `elevation.2` or legacy bare color keys such as `canvas`.
fn spec_from_name(name: &str) -> Option<&'static TokenSpec> {
    if let Some((section, key)) = name.split_once('.') {
        if let Some(spec) = spec_from_table(section, key) {
            return Some(spec);
        }
        return None;
    }
    TOKEN_SPECS
        .iter()
        .find(|spec| spec.section == "color" && spec.key == name)
}

fn is_custom_token_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 96 {
        return false;
    }
    let segments: Vec<&str> = name.split('.').collect();
    !segments.is_empty()
        && segments.iter().all(|segment| {
            let mut chars = segment.chars();
            let Some(first) = chars.next() else {
                return false;
            };
            first.is_ascii_lowercase()
                && chars.all(|ch| {
                    ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-'
                })
        })
}

fn custom_token_css_var(name: &str) -> String {
    if let Some(spec) = spec_from_name(name) {
        return spec.css_var.to_string();
    }
    format!("--trel-token-{}", name.replace(['.', '_'], "-"))
}

fn parse_custom_tokens(
    value: &toml::Value,
    pointer_prefix: &str,
    out: &mut BTreeMap<String, String>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    let Some(table) = value.as_table() else {
        diagnostics.push(ThemeDiagnostic::new(
            pointer_prefix,
            format!(
                "theme section `token` must be a table, found {}",
                toml_type_name(value)
            ),
            "a table such as [token] or [token.surface]",
        ));
        return;
    };
    flatten_custom_table(table, "", pointer_prefix, out, diagnostics);
}

fn flatten_custom_table(
    table: &toml::Table,
    name_prefix: &str,
    pointer_prefix: &str,
    out: &mut BTreeMap<String, String>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    for (key, value) in table {
        let name = if name_prefix.is_empty() {
            key.clone()
        } else {
            format!("{name_prefix}.{key}")
        };
        let pointer = format!(
            "{}/{}",
            pointer_prefix,
            name.split('.').map(ptr_key).collect::<Vec<_>>().join("/")
        );
        if let Some(nested) = value.as_table() {
            flatten_custom_table(nested, &name, pointer_prefix, out, diagnostics);
            continue;
        }
        if !is_custom_token_name(&name) {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!("invalid custom token name `{name}`"),
                "lowercase ASCII segments separated by `.` (letters, digits, `_`, `-`)",
            ));
            continue;
        }
        let Some(raw) = value.as_str() else {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!(
                    "custom token `{name}` must be a string, found {}",
                    toml_type_name(value)
                ),
                "a token reference or `mix(a, b, pct)` / `alpha(a, pct)` expression",
            ));
            continue;
        };
        if raw.trim().is_empty() || raw.len() > 256 {
            diagnostics.push(ThemeDiagnostic::new(
                pointer,
                format!("custom token `{name}` must be a non-empty value (max 256 chars)"),
                "a token reference or `mix(a, b, pct)` / `alpha(a, pct)` expression",
            ));
            continue;
        }
        out.insert(name, raw.trim().to_string());
    }
}

#[derive(Clone, Copy, Debug)]
struct ParsedColor {
    r: u8,
    g: u8,
    b: u8,
    a: f32,
}

fn parse_px_value(raw: &str) -> Option<f32> {
    let raw = raw.trim();
    let number = raw.strip_suffix("px").unwrap_or(raw).trim();
    let value = number.parse::<f32>().ok()?;
    value.is_finite().then_some(value)
}

fn parse_dimension_value(raw: &str) -> Option<ResolvedDimension> {
    let raw = raw.trim();
    if let Some(percent) = raw.strip_suffix('%') {
        let value = percent.trim().parse::<f32>().ok()?;
        return value
            .is_finite()
            .then_some(ResolvedDimension::Percent(value));
    }
    parse_px_value(raw).map(ResolvedDimension::Px)
}

fn parse_theme_color(raw: &str) -> Option<ParsedColor> {
    let raw = raw.trim();
    if let Some(hex) = raw.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .bytes()
            .map(|byte| (byte as char).to_digit(16).map(|v| v as u8))
            .collect::<Option<Vec<u8>>>()?;
        return match digits.len() {
            3 => Some(ParsedColor {
                r: digits[0] * 17,
                g: digits[1] * 17,
                b: digits[2] * 17,
                a: 1.0,
            }),
            4 => Some(ParsedColor {
                r: digits[0] * 17,
                g: digits[1] * 17,
                b: digits[2] * 17,
                a: (digits[3] * 17) as f32 / 255.0,
            }),
            6 => Some(ParsedColor {
                r: digits[0] * 16 + digits[1],
                g: digits[2] * 16 + digits[3],
                b: digits[4] * 16 + digits[5],
                a: 1.0,
            }),
            8 => Some(ParsedColor {
                r: digits[0] * 16 + digits[1],
                g: digits[2] * 16 + digits[3],
                b: digits[4] * 16 + digits[5],
                a: (digits[6] * 16 + digits[7]) as f32 / 255.0,
            }),
            _ => None,
        };
    }
    let lower = raw.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("rgb(")
        .or_else(|| lower.strip_prefix("rgba("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
        if !(parts.len() == 3 || parts.len() == 4) {
            return None;
        }
        let channel = |value: &str| -> Option<u8> {
            if let Some(percent) = value.strip_suffix('%') {
                let pct: f32 = percent.trim().parse().ok()?;
                Some((pct.clamp(0.0, 100.0) * 2.55).round() as u8)
            } else {
                let number: f32 = value.parse().ok()?;
                Some(number.clamp(0.0, 255.0).round() as u8)
            }
        };
        let alpha = if parts.len() == 4 {
            parse_alpha_value(parts[3])?
        } else {
            1.0
        };
        return Some(ParsedColor {
            r: channel(parts[0])?,
            g: channel(parts[1])?,
            b: channel(parts[2])?,
            a: alpha,
        });
    }
    None
}

fn parse_alpha_value(raw: &str) -> Option<f32> {
    let raw = raw.trim();
    if let Some(percent) = raw.strip_suffix('%') {
        return percent
            .trim()
            .parse::<f32>()
            .ok()
            .map(|pct| (pct / 100.0).clamp(0.0, 1.0));
    }
    let value = raw.parse::<f32>().ok()?;
    if !(0.0..=100.0).contains(&value) {
        return None;
    }
    if value > 1.0 {
        Some((value / 100.0).clamp(0.0, 1.0))
    } else {
        Some(value.clamp(0.0, 1.0))
    }
}

fn format_theme_color(color: ParsedColor) -> String {
    if (color.a - 1.0).abs() > f32::EPSILON {
        format!(
            "rgba({}, {}, {}, {})",
            color.r,
            color.g,
            color.b,
            (color.a * 1000.0).round() / 1000.0
        )
    } else {
        format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
    }
}

fn split_function_args(input: &str) -> Option<Vec<&str>> {
    let mut args = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => {
                args.push(input[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    args.push(input[start..].trim());
    Some(args)
}

fn strip_function<'a>(raw: &'a str, names: &[&'a str]) -> Option<(&'a str, &'a str)> {
    let raw = raw.trim();
    for name in names {
        if let Some(rest) = raw.strip_prefix(name) {
            let rest = rest.trim_start();
            if let Some(inner) = rest.strip_prefix('(') {
                if let Some(inner) = inner.strip_suffix(')') {
                    return Some((name, inner.trim()));
                }
            }
        }
    }
    None
}

fn evaluate_custom_tokens(
    expressions: &BTreeMap<String, String>,
    base_values: &BTreeMap<String, String>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
    pointer_prefix: &str,
) -> BTreeMap<String, String> {
    fn lookup(
        name: &str,
        _expressions: &BTreeMap<String, String>,
        resolved: &BTreeMap<String, String>,
        base_values: &BTreeMap<String, String>,
    ) -> Option<String> {
        let name = name.trim();
        if let Some(value) = resolved.get(name) {
            return Some(value.clone());
        }
        if let Some(inner) = name.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
            let inner = inner.trim();
            if let Some(spec) = spec_from_name(inner) {
                if let Some(value) = base_values.get(spec.css_var) {
                    return Some(value.clone());
                }
            }
            if let Some(value) = base_values.get(inner) {
                return Some(value.clone());
            }
            if let Some(value) = resolved.get(inner) {
                return Some(value.clone());
            }
            return None;
        }
        if name.starts_with("--") {
            return base_values.get(name).cloned();
        }
        if let Some(spec) = spec_from_name(name) {
            return base_values.get(spec.css_var).cloned();
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_one(
        name: &str,
        expressions: &BTreeMap<String, String>,
        resolved: &mut BTreeMap<String, String>,
        stack: &mut Vec<String>,
        base_values: &BTreeMap<String, String>,
        diagnostics: &mut Vec<ThemeDiagnostic>,
        pointer_prefix: &str,
        root: bool,
    ) -> Option<String> {
        if let Some(value) = resolved.get(name) {
            return Some(value.clone());
        }
        let Some(expr) = expressions.get(name) else {
            return lookup(name, expressions, resolved, base_values);
        };
        if stack.iter().any(|item| item == name) {
            diagnostics.push(ThemeDiagnostic::new(
                format!("{pointer_prefix}/{}", ptr_key(name)),
                format!("custom token cycle detected at `{name}`"),
                "an acyclic token reference chain",
            ));
            return None;
        }
        stack.push(name.to_string());
        let trimmed = expr.trim();
        let value = if let Some((_, args)) = strip_function(trimmed, &["mix", "color.mix"]) {
            let result = (|| {
                let parts = split_function_args(args)?;
                if parts.len() != 3 {
                    return None;
                }
                let a = resolve_custom_arg(
                    parts[0],
                    expressions,
                    resolved,
                    stack,
                    base_values,
                    diagnostics,
                    pointer_prefix,
                    false,
                )?;
                let b = resolve_custom_arg(
                    parts[1],
                    expressions,
                    resolved,
                    stack,
                    base_values,
                    diagnostics,
                    pointer_prefix,
                    false,
                )?;
                let pct = parse_alpha_value(parts[2])?;
                let mix = |x: u8, y: u8| -> u8 {
                    (x as f32 + (y as f32 - x as f32) * pct)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                Some(format_theme_color(ParsedColor {
                    r: mix(a.r, b.r),
                    g: mix(a.g, b.g),
                    b: mix(a.b, b.b),
                    a: a.a + (b.a - a.a) * pct,
                }))
            })();
            match result {
                Some(value) => Some(value),
                None => {
                    diagnostics.push(ThemeDiagnostic::new(
                        format!("{pointer_prefix}/{}", ptr_key(name)),
                        format!("invalid mix expression for custom token `{name}`"),
                        "mix(color_a, color_b, percent) using token names or hex colors",
                    ));
                    None
                }
            }
        } else if let Some((_, args)) = strip_function(trimmed, &["alpha", "color.alpha"]) {
            let result = (|| {
                let parts = split_function_args(args)?;
                if parts.len() != 2 {
                    return None;
                }
                let mut color = resolve_custom_arg(
                    parts[0],
                    expressions,
                    resolved,
                    stack,
                    base_values,
                    diagnostics,
                    pointer_prefix,
                    false,
                )?;
                color.a = parse_alpha_value(parts[1])?;
                Some(format_theme_color(color))
            })();
            match result {
                Some(value) => Some(value),
                None => {
                    diagnostics.push(ThemeDiagnostic::new(
                        format!("{pointer_prefix}/{}", ptr_key(name)),
                        format!("invalid alpha expression for custom token `{name}`"),
                        "alpha(color, alpha) using a token name or hex color",
                    ));
                    None
                }
            }
        } else {
            // Bare alias: another custom token, a built-in token reference, or a literal raw value.
            if expressions.contains_key(trimmed) && trimmed != name {
                resolve_one(
                    trimmed,
                    expressions,
                    resolved,
                    stack,
                    base_values,
                    diagnostics,
                    pointer_prefix,
                    false,
                )
            } else if let Some(value) = lookup(trimmed, expressions, resolved, base_values) {
                Some(value)
            } else if !trimmed.chars().any(char::is_whitespace) {
                diagnostics.push(ThemeDiagnostic::new(
                    format!("{pointer_prefix}/{}", ptr_key(name)),
                    format!("unknown token reference `{trimmed}` for custom token `{name}`"),
                    "an existing built-in or previously declared custom token",
                ));
                None
            } else {
                // Allow literal CSS values (for example shadows) when safely shaped.
                if is_safe_css_value(trimmed) {
                    Some(trimmed.to_string())
                } else {
                    diagnostics.push(ThemeDiagnostic::new(
                        format!("{pointer_prefix}/{}", ptr_key(name)),
                        format!("unsafe or invalid value for custom token `{name}`"),
                        "a token reference, mix/alpha expression or safe CSS value",
                    ));
                    None
                }
            }
        };
        stack.pop();
        if let Some(value) = &value {
            resolved.insert(name.to_string(), value.clone());
        }
        let _ = root;
        value
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_custom_arg(
        raw: &str,
        expressions: &BTreeMap<String, String>,
        resolved: &mut BTreeMap<String, String>,
        stack: &mut Vec<String>,
        base_values: &BTreeMap<String, String>,
        diagnostics: &mut Vec<ThemeDiagnostic>,
        pointer_prefix: &str,
        is_root: bool,
    ) -> Option<ParsedColor> {
        let raw = raw.trim();
        if let Some(color) = parse_theme_color(raw) {
            return Some(color);
        }
        if expressions.contains_key(raw) {
            let value = resolve_one(
                raw,
                expressions,
                resolved,
                stack,
                base_values,
                diagnostics,
                pointer_prefix,
                is_root,
            )?;
            return parse_theme_color(&value);
        }
        if let Some(value) = lookup(raw, expressions, resolved, base_values) {
            return parse_theme_color(&value);
        }
        let _ = is_root;
        // Try legacy bare color key.
        if let Some(spec) = spec_from_name(raw) {
            if let Some(value) = base_values.get(spec.css_var) {
                return parse_theme_color(value);
            }
        }
        None
    }

    let mut resolved = BTreeMap::new();
    for name in expressions.keys() {
        let mut stack = Vec::new();
        resolve_one(
            name,
            expressions,
            &mut resolved,
            &mut stack,
            base_values,
            diagnostics,
            pointer_prefix,
            true,
        );
    }
    resolved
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
    /// Custom/derived token names (`surface.raised`) mapped to their CSS variable.
    custom_names: BTreeMap<String, String>,
    /// Non-builtin custom token CSS variables emitted after the built-in registry.
    extra_vars: Vec<String>,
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
            custom_names: BTreeMap::new(),
            extra_vars: Vec::new(),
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
            custom_names: BTreeMap::new(),
            extra_vars: Vec::new(),
        }
    }

    /// Selects a built-in theme by name. Unknown names return `None`.
    ///
    /// Supported names: `light`, `geist-light`, `dark`, `geist-dark`, `shadcn-zinc`.
    pub fn builtin(name: &str) -> Option<Self> {
        match name {
            "light" | "geist-light" => Some(Self::light()),
            "dark" | "geist-dark" => Some(Self::dark()),
            "shadcn-zinc" | "shadcn" => Some(Self::shadcn_zinc()),
            _ => None,
        }
    }

    /// The built-in shadcn/ui Zinc theme (light values plus paired dark overrides).
    pub fn shadcn_zinc() -> Self {
        Self::from_toml(SHADCN_ZINC_TOML).expect("built-in shadcn-zinc theme TOML must be valid")
    }

    /// The default UI theme: shadcn/ui New York + Zinc.
    ///
    /// This is the theme new Trel applications and previews should use. It is
    /// equivalent to [`Theme::shadcn_zinc`] and keeps the legacy [`Theme::light`]
    /// and [`Theme::dark`] Geist APIs available separately.
    pub fn shadcn_default() -> Self {
        Self::shadcn_zinc()
    }

    /// Alias for [`Theme::shadcn_default`], the preferred default UI theme.
    pub fn default_ui() -> Self {
        Self::shadcn_zinc()
    }

    /// Resolves a token reference by semantic name (`surface.raised`), legacy flat
    /// color key (`canvas`), or CSS variable (`--bg-canvas`).
    pub fn resolve_token(&self, name: &str, dark: bool) -> Option<&str> {
        let values = if dark {
            &self.dark_values
        } else {
            &self.values
        };
        if let Some(var) = self.custom_names.get(name) {
            return values.get(var).map(String::as_str);
        }
        if name.starts_with("--") {
            return values.get(name).map(String::as_str);
        }
        if let Some(spec) = spec_from_name(name) {
            return values.get(spec.css_var).map(String::as_str);
        }
        None
    }

    /// Returns whether a token reference resolves in this theme.
    pub fn has_token(&self, name: &str) -> bool {
        self.resolve_token(name, false).is_some() || self.resolve_token(name, true).is_some()
    }

    /// Returns the CSS variable for a semantic token name, if it is a known token.
    pub fn token_css_var(&self, name: &str) -> Option<String> {
        if let Some(var) = self.custom_names.get(name) {
            return Some(var.clone());
        }
        if name.starts_with("--") {
            return self.values.contains_key(name).then(|| name.to_string());
        }
        spec_from_name(name).map(|spec| spec.css_var.to_string())
    }

    /// Returns the custom/derived token names declared by this theme.
    pub fn custom_token_names(&self) -> impl Iterator<Item = &str> {
        self.custom_names.keys().map(String::as_str)
    }

    /// Deterministic fingerprint of all token values; used in style cache keys.
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf29ce484222325;
        let mut mix = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        };
        for (name, value) in &self.values {
            mix(name.as_bytes());
            mix(b"=");
            mix(value.as_bytes());
            mix(b";");
        }
        mix(b"|dark|");
        for (name, value) in &self.dark_values {
            mix(name.as_bytes());
            mix(b"=");
            mix(value.as_bytes());
            mix(b";");
        }
        for (name, var) in &self.custom_names {
            mix(name.as_bytes());
            mix(b"->");
            mix(var.as_bytes());
            mix(b";");
        }
        hash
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
        for var in &self.extra_vars {
            if let Some(value) = values.get(var) {
                out.push_str("  ");
                out.push_str(var);
                out.push_str(": ");
                out.push_str(value);
                out.push_str(";\n");
            }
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

fn parse_token_section(
    section: &str,
    table: &toml::Table,
    dark: bool,
    values: &mut BTreeMap<String, String>,
    seen: &mut Vec<&'static str>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    parse_token_table(section, table, "", dark, values, seen, diagnostics);
}

#[allow(clippy::too_many_arguments)]
fn parse_token_table(
    section: &str,
    table: &toml::Table,
    prefix: &str,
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
        let full_key = if prefix.is_empty() {
            token_key.clone()
        } else {
            format!("{prefix}.{token_key}")
        };
        let pointer_suffix = full_key
            .split('.')
            .map(ptr_key)
            .collect::<Vec<_>>()
            .join("/");
        let pointer = if dark {
            format!("/dark/{}/{}", ptr_key(section), pointer_suffix)
        } else {
            format!("/{}/{}", ptr_key(section), pointer_suffix)
        };
        if let Some(spec) = spec_from_table(section, &full_key) {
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
            continue;
        }
        // Nested tables such as `[status.info]` flatten to `info.bg`, `info.fg`, ...
        if let Some(nested) = token_value.as_table() {
            let nested_prefix = format!("{full_key}.");
            let has_nested_specs = TOKEN_SPECS
                .iter()
                .any(|spec| spec.section == section && spec.key.starts_with(&nested_prefix));
            if has_nested_specs {
                parse_token_table(section, nested, &full_key, dark, values, seen, diagnostics);
                continue;
            }
        }
        diagnostics.push(ThemeDiagnostic::new(
            pointer,
            format!("unknown token `{full_key}` in [{table_label}]"),
            format!("one of: {}", section_keys(section).join(", ")),
        ));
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
    dark_custom_exprs: &mut BTreeMap<String, String>,
    diagnostics: &mut Vec<ThemeDiagnostic>,
) {
    let allowed: Vec<&str> = SECTIONS
        .iter()
        .copied()
        .chain(["css", "component", "token"])
        .collect();
    for (section, value) in table {
        if *section == "token" {
            parse_custom_tokens(value, "/dark/token", dark_custom_exprs, diagnostics);
            continue;
        }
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
    let mut custom_light_exprs: BTreeMap<String, String> = BTreeMap::new();
    let mut custom_dark_exprs: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: Vec<&'static str> = base
        .as_ref()
        .map(|_| TOKEN_SPECS.iter().map(|spec| spec.css_var).collect())
        .unwrap_or_default();

    for (key, value) in root {
        if key == "extends" {
            continue;
        }
        if key == "token" {
            parse_custom_tokens(value, "/token", &mut custom_light_exprs, &mut diagnostics);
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
                &mut custom_dark_exprs,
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
                .chain(["css", "component", "dark", "token"])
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

    // Resolve custom/derived tokens after the base light and dark token sets are
    // known. Dark inherits light expressions and re-evaluates them against the dark
    // base values, so derived colors switch with the theme automatically.
    let mut all_light_exprs = custom_light_exprs.clone();
    if !custom_light_exprs.is_empty() {
        let mut base_for_light = values.clone();
        if base.is_none() && !diagnostics.is_empty() {
            // Still fill optional defaults so expression diagnostics are meaningful.
            for spec in TOKEN_SPECS {
                base_for_light
                    .entry(spec.css_var.to_string())
                    .or_insert_with(|| spec.light.to_string());
            }
        }
        let resolved_light = evaluate_custom_tokens(
            &all_light_exprs,
            &base_for_light,
            &mut diagnostics,
            "/token",
        );
        let mut custom_names = BTreeMap::new();
        let mut extra_vars = Vec::new();
        for (name, value) in &resolved_light {
            let var = custom_token_css_var(name);
            if spec_from_name(name).is_none() {
                extra_vars.push(var.clone());
            }
            custom_names.insert(name.clone(), var.clone());
            values.insert(var, value.clone());
        }
        extra_vars.sort();
        extra_vars.dedup();

        let mut dark_exprs = custom_light_exprs;
        dark_exprs.extend(custom_dark_exprs);
        let mut dark_base = dark_values.clone();
        for (name, value) in &resolved_light {
            let var = custom_token_css_var(name);
            dark_base.insert(var.clone(), value.clone());
        }
        // Override dark base with explicit dark built-in tokens for references.
        let resolved_dark =
            evaluate_custom_tokens(&dark_exprs, &dark_base, &mut diagnostics, "/dark/token");
        for (name, value) in &resolved_dark {
            let var = custom_token_css_var(name);
            dark_values.insert(var, value.clone());
        }
        if !diagnostics.is_empty() {
            return Err(ThemeError::new(diagnostics));
        }
        return Ok(Theme {
            values,
            dark_values,
            variables,
            dark_variables,
            overrides,
            dark_overrides,
            custom_names,
            extra_vars,
        });
    }
    // Dark custom expressions without a light declaration still need evaluation.
    if !custom_dark_exprs.is_empty() {
        let dark_base = dark_values.clone();
        let resolved_dark = evaluate_custom_tokens(
            &custom_dark_exprs,
            &dark_base,
            &mut diagnostics,
            "/dark/token",
        );
        let mut custom_names = BTreeMap::new();
        let mut extra_vars = Vec::new();
        for name in custom_dark_exprs.keys() {
            let var = custom_token_css_var(name);
            if spec_from_name(name).is_none() && !extra_vars.contains(&var) {
                extra_vars.push(var.clone());
            }
            custom_names.insert(name.clone(), var);
        }
        for (name, value) in &resolved_dark {
            let var = custom_token_css_var(name);
            dark_values.insert(var, value.clone());
        }
        extra_vars.sort();
        if !diagnostics.is_empty() {
            return Err(ThemeError::new(diagnostics));
        }
        return Ok(Theme {
            values,
            dark_values,
            variables,
            dark_variables,
            overrides,
            dark_overrides,
            custom_names,
            extra_vars,
        });
    }

    let _ = &mut all_light_exprs;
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
        custom_names: BTreeMap::new(),
        extra_vars: Vec::new(),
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
    fn examples_tokens_align_with_builtin_shadcn_zinc() {
        let theme = Theme::from_toml(EXAMPLE_TOKENS).expect("example tokens.toml must load");
        assert_eq!(theme, Theme::shadcn_zinc());
        assert_eq!(theme.css_variables(), Theme::shadcn_zinc().css_variables());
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

    #[test]
    fn semantic_tokens_are_exported_and_can_be_overridden_in_light_and_dark() {
        let css = Theme::light().css_variables();
        for needle in [
            "--surface-raised: #FFFFFF;",
            "--text-primary: #171717;",
            "--border-default: #EAEAEA;",
            "--status-danger-solid: #DC2626;",
            "--accent-default: #171717;",
            "--chart-1: #E76E50;",
            "--sidebar-bg: #FAFAFA;",
            "--elevation-1: 0 1px 2px 0 rgba(0, 0, 0, 0.05);",
            "--syntax-keyword: #7C3AED;",
            "--chat-user-bubble-bg: #171717;",
            "--font-size-lg: 18px;",
            "--font-weight-semibold: 600;",
            "--line-height-normal: 1.5;",
            "--radius-base: 10px;",
            "--radius-xl: 14px;",
        ] {
            assert!(css.contains(needle), "missing `{needle}`");
        }
        let theme = Theme::from_toml(
            r##"
extends = "light"
[surface]
raised = "#F1F1F1"
[status.danger]
solid = "#FF0000"
[border]
hairline = "#DDDDDD"
[dark.surface]
raised = "#101010"
[dark.status.danger]
solid = "#AA0000"
[dark.border]
hairline = "#222222"
"##,
        )
        .unwrap();
        assert_eq!(theme.get("--surface-raised"), Some("#F1F1F1"));
        assert_eq!(theme.get_dark("--surface-raised"), Some("#101010"));
        assert_eq!(theme.get("--status-danger-solid"), Some("#FF0000"));
        assert_eq!(theme.get_dark("--status-danger-solid"), Some("#AA0000"));
        // Semantic border hairline aliases the legacy color token.
        assert_eq!(theme.get("--border-hairline"), Some("#DDDDDD"));
        assert_eq!(theme.get_dark("--border-hairline"), Some("#222222"));
        assert_eq!(
            theme.resolve_token("surface.raised", false),
            Some("#F1F1F1")
        );
        assert_eq!(
            theme.resolve_token("border.hairline", false),
            Some("#DDDDDD")
        );
    }

    #[test]
    fn custom_tokens_support_alias_mix_alpha_and_dark_reevaluation() {
        let theme = Theme::from_toml(
            r##"
extends = "light"
[token]
brand = "mix(surface.canvas, text.primary, 10%)"
veil = "alpha(accent.default, 50%)"
alias_brand = "brand"
surface.raised = "mix(surface.canvas, text.primary, 6%)"
[dark.token]
veil = "alpha(accent.default, 25%)"
"##,
        )
        .unwrap();
        // 10% of #171717 over #FFFFFF: round(255 + (23-255)*0.1) = 232 = 0xE8 per channel.
        assert_eq!(theme.resolve_token("brand", false), Some("#E8E8E8"));
        assert_eq!(theme.resolve_token("alias_brand", false), Some("#E8E8E8"));
        assert_eq!(
            theme.resolve_token("veil", false),
            Some("rgba(23, 23, 23, 0.5)")
        );
        assert_eq!(
            theme.resolve_token("veil", true),
            Some("rgba(237, 237, 237, 0.25)")
        );
        // Built-in semantic token override re-evaluates against dark base in dark mode.
        assert_eq!(
            theme.resolve_token("surface.raised", false),
            Some("#F1F1F1")
        );
        let dark_raised = theme.resolve_token("surface.raised", true).unwrap();
        assert_ne!(dark_raised, "#F1F1F1");
        assert_eq!(dark_raised, "#181818");
        let css = theme.css_variables();
        assert!(css.contains("--trel-token-brand: #E8E8E8;"));
        assert!(css.contains("--trel-token-veil: rgba(23, 23, 23, 0.5);"));
        assert!(css.contains("--surface-raised: #F1F1F1;"));
        let dark_css = theme.css_variables_dark();
        assert!(dark_css.contains("--trel-token-veil: rgba(237, 237, 237, 0.25);"));
        assert!(dark_css.contains("--surface-raised: #181818;"));
        assert!(theme.custom_token_names().any(|name| name == "brand"));
        assert_eq!(
            theme.token_css_var("brand").as_deref(),
            Some("--trel-token-brand")
        );
        assert_eq!(
            theme.token_css_var("surface.raised").as_deref(),
            Some("--surface-raised")
        );
    }

    #[test]
    fn custom_token_cycles_and_unknown_references_are_diagnosed() {
        let error = Theme::from_toml(
            r##"
extends = "light"
[token]
a = "b"
b = "a"
broken = "mix(no.such.token, surface.canvas, 50%)"
"##,
        )
        .unwrap_err();
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer.contains("/token/") && diag.message.contains("cycle")));
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.pointer.contains("/token/broken")));
        let error =
            Theme::from_toml("extends = \"light\"\n[token]\nBad.Name = \"#ffffff\"\n").unwrap_err();
        assert!(error
            .diagnostics
            .iter()
            .any(|diag| diag.message.contains("invalid custom token name")));
    }

    #[test]
    fn builtin_shadcn_theme_resolves_named_tokens_and_css() {
        let theme = Theme::builtin("shadcn-zinc").expect("builtin shadcn theme");
        assert_eq!(theme.get("--surface-canvas"), Some("#FFFFFF"));
        assert_eq!(theme.get_dark("--surface-canvas"), Some("#09090B"));
        assert_eq!(theme.get("--radius-base"), Some("10px"));
        assert_eq!(theme.get("--text-primary"), Some("#09090B"));
        assert_eq!(theme.get_dark("--text-primary"), Some("#FAFAFA"));
        assert_eq!(theme.get("--status-danger-solid"), Some("#EF4444"));
        assert_eq!(
            theme.resolve_token("surface.raised", false),
            Some("#FFFFFF")
        );
        assert_eq!(theme.resolve_token("surface.raised", true), Some("#09090B"));
        assert_eq!(
            theme.resolve_token("accent.default", false),
            Some("#18181B")
        );
        assert_eq!(theme.resolve_token("accent.default", true), Some("#FAFAFA"));
        assert_eq!(
            theme.resolve_token("chat.user_bubble_bg", false),
            Some("#18181B")
        );
        assert_eq!(
            theme.resolve_token("chat.user_bubble_bg", true),
            Some("#FAFAFA")
        );
        assert!(theme.css_variables().contains("--elevation-2:"));
        assert!(theme.css_variables_dark().contains("--elevation-2:"));
        assert_eq!(Theme::builtin("shadcn").unwrap(), theme);
    }
}
