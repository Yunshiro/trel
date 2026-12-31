//! Theme-backed style resolution, validation and caching for `NodeStyle`.
//!
//! The resolution order is fixed: role default style < variant/size < explicit
//! [`NodeStyle`] < active state overlays. [`CompiledStyle`] contains resolved colors,
//! dimensions and shadows so renderers never re-parse token strings per frame.

use std::collections::{BTreeMap, HashMap};

use trel_core::{
    Align, AlignSelf, Background, Border, BorderSides, BorderStyle, ColorRef, Cursor, Dimension,
    Edges, FontSize, GradientStop, Justify, LineHeight, Node, NodeState, NodeStyle, Overflow,
    PropDiagnostic, Radius, ShadowRef, StyleState, StyleTokenLookup, TextAlign, TextStyle,
    TextTransform, Truncate, Wrap,
};

use crate::Theme;

/// Color scheme used to resolve theme tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeScheme {
    Light,
    Dark,
}

/// Resolved straight-alpha RGBA color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl ResolvedColor {
    pub fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r,
            g,
            b,
            a: a.clamp(0.0, 1.0),
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        crate::parse_theme_color(raw).map(|color| Self {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a,
        })
    }

    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (self.a * alpha).clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// CSS color string: hex when opaque, `rgba(...)` otherwise.
    pub fn to_css(self) -> String {
        if (self.a - 1.0).abs() < 1e-4 {
            self.to_hex()
        } else {
            format!(
                "rgba({}, {}, {}, {})",
                self.r,
                self.g,
                self.b,
                (self.a * 1000.0).round() / 1000.0
            )
        }
    }
}

/// Resolved length (tokens have been expanded to pixels or percentages).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResolvedDimension {
    Px(f32),
    Percent(f32),
}

impl ResolvedDimension {
    pub fn px(&self) -> Option<f32> {
        match self {
            ResolvedDimension::Px(value) => Some(*value),
            ResolvedDimension::Percent(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompiledFontSize {
    Px(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompiledGradientStop {
    pub color: ResolvedColor,
    pub position: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompiledBackground {
    Color(ResolvedColor),
    LinearGradient {
        angle: f32,
        stops: Vec<CompiledGradientStop>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompiledBorder {
    pub width: Option<f32>,
    pub color: Option<ResolvedColor>,
    pub style: Option<BorderStyle>,
    pub sides: Option<BorderSides>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompiledRadius {
    pub top_left: Option<f32>,
    pub top_right: Option<f32>,
    pub bottom_right: Option<f32>,
    pub bottom_left: Option<f32>,
}

impl CompiledRadius {
    pub fn uniform(value: f32) -> Self {
        Self {
            top_left: Some(value),
            top_right: Some(value),
            bottom_right: Some(value),
            bottom_left: Some(value),
        }
    }
}

/// Resolved shadow. `css` is `none` or a CSS box-shadow list shared by HTML and GPUI.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedShadow {
    pub css: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompiledTextStyle {
    pub font_family: Option<String>,
    pub font_size: Option<CompiledFontSize>,
    pub font_weight: Option<u16>,
    pub line_height: Option<LineHeight>,
    pub letter_spacing: Option<f32>,
    pub italic: Option<bool>,
    pub text_transform: Option<TextTransform>,
    pub text_align: Option<TextAlign>,
    pub truncate: Option<Truncate>,
    pub underline: Option<bool>,
    pub color: Option<ResolvedColor>,
}

/// Fully resolved style for one node/state/scheme.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompiledStyle {
    pub background: Option<CompiledBackground>,
    pub foreground: Option<ResolvedColor>,
    pub border: Option<CompiledBorder>,
    pub radius: Option<CompiledRadius>,
    pub shadow: Option<ResolvedShadow>,
    pub padding: Option<Edges<ResolvedDimension>>,
    pub margin: Option<Edges<ResolvedDimension>>,
    pub width: Option<ResolvedDimension>,
    pub height: Option<ResolvedDimension>,
    pub min_width: Option<ResolvedDimension>,
    pub max_width: Option<ResolvedDimension>,
    pub min_height: Option<ResolvedDimension>,
    pub max_height: Option<ResolvedDimension>,
    pub grow: Option<f32>,
    pub flex_1: Option<bool>,
    pub shrink: Option<f32>,
    pub align_self: Option<AlignSelf>,
    pub justify: Option<Justify>,
    pub align: Option<Align>,
    pub wrap: Option<Wrap>,
    pub gap: Option<ResolvedDimension>,
    pub opacity: Option<f32>,
    pub overflow: Option<Overflow>,
    pub cursor: Option<Cursor>,
    pub text: Option<CompiledTextStyle>,
    /// Compiled state overlays declared by the style chain (for renderer-local hover etc.).
    pub states: BTreeMap<StyleState, CompiledStyle>,
}

impl CompiledStyle {
    pub fn state(&self, state: StyleState) -> Option<&CompiledStyle> {
        self.states.get(&state)
    }

    pub fn is_empty(&self) -> bool {
        self == &CompiledStyle::default()
    }
}

/// Resolves [`NodeStyle`] layers into [`CompiledStyle`] values for one theme/scheme.
#[derive(Clone, Copy, Debug)]
pub struct StyleResolver<'a> {
    theme: &'a Theme,
    scheme: ThemeScheme,
}

impl<'a> StyleResolver<'a> {
    pub fn new(theme: &'a Theme, scheme: ThemeScheme) -> Self {
        Self { theme, scheme }
    }

    pub fn theme(&self) -> &'a Theme {
        self.theme
    }

    pub fn scheme(&self) -> ThemeScheme {
        self.scheme
    }

    /// Theme revision used by [`StyleCacheKey`].
    pub fn revision(&self) -> u64 {
        self.theme.fingerprint()
    }

    /// Resolves a node's complete style (including its active semantic states).
    pub fn resolve_node(&self, node: &Node) -> CompiledStyle {
        self.resolve(
            node.role,
            node.variant.as_deref(),
            node.size.as_deref(),
            &node.state,
            node.style.as_ref(),
        )
    }

    /// Resolves role default < variant/size < explicit style < active state overlays.
    pub fn resolve(
        &self,
        role: trel_core::Role,
        variant: Option<&str>,
        size: Option<&str>,
        state: &NodeState,
        explicit: Option<&NodeStyle>,
    ) -> CompiledStyle {
        let mut base = role_default_style(role);
        if let Some(variant) = variant {
            base.merge_from(&variant_style(role, variant));
        }
        if let Some(size) = size {
            base.merge_from(&size_style(role, size));
        }
        if let Some(explicit) = explicit {
            base.merge_from(explicit);
        }
        let declared_states = base.states.clone().unwrap_or_default();
        for active in state.active_style_states() {
            if let Some(overlay) = declared_states.get(active) {
                let mut overlay = overlay.clone();
                // Nested states on a state overlay are not re-applied recursively here.
                overlay.states = None;
                base.merge_from(&overlay);
            }
        }
        let mut compiled = self.compile_style(&base, 0);
        for state in StyleState::ALL {
            if let Some(overlay) = declared_states.get(state) {
                let mut overlay = overlay.clone();
                overlay.states = None;
                compiled
                    .states
                    .insert(state, self.compile_style(&overlay, 0));
            }
        }
        compiled
    }

    /// Builds a stable cache key for a node under this theme/scheme.
    pub fn cache_key(&self, node: &Node) -> StyleCacheKey {
        StyleCacheKey {
            theme_revision: self.revision(),
            scheme: self.scheme,
            role: node.role,
            variant: node.variant.clone(),
            size: node.size.clone(),
            state_bits: state_bits(&node.state),
            style_fingerprint: style_fingerprint(node.style.as_ref()),
        }
    }

    fn compile_style(&self, style: &NodeStyle, depth: usize) -> CompiledStyle {
        let mut states = BTreeMap::new();
        if let Some(declared) = &style.states {
            if depth < 8 {
                for state in StyleState::ALL {
                    if let Some(overlay) = declared.get(state) {
                        states.insert(state, self.compile_style(overlay, depth + 1));
                    }
                }
            }
        }
        CompiledStyle {
            background: style.background.as_ref().and_then(|bg| match bg {
                Background::Color(color) => {
                    self.resolve_color(color).map(CompiledBackground::Color)
                }
                Background::LinearGradient { angle, stops } => {
                    let stops: Option<Vec<CompiledGradientStop>> = stops
                        .iter()
                        .map(|GradientStop { color, position }| {
                            self.resolve_color(color).map(|color| CompiledGradientStop {
                                color,
                                position: *position,
                            })
                        })
                        .collect();
                    stops.map(|stops| CompiledBackground::LinearGradient {
                        angle: *angle,
                        stops,
                    })
                }
            }),
            foreground: style
                .foreground
                .as_ref()
                .and_then(|c| self.resolve_color(c)),
            border: style.border.as_ref().and_then(|b| self.compile_border(b)),
            radius: style.radius.as_ref().and_then(|r| self.compile_radius(r)),
            shadow: style.shadow.as_ref().and_then(|s| self.resolve_shadow(s)),
            padding: style
                .padding
                .as_ref()
                .and_then(|edges| self.resolve_edges(edges)),
            margin: style
                .margin
                .as_ref()
                .and_then(|edges| self.resolve_edges(edges)),
            width: style.width.as_ref().and_then(|d| self.resolve_dimension(d)),
            height: style
                .height
                .as_ref()
                .and_then(|d| self.resolve_dimension(d)),
            min_width: style
                .min_width
                .as_ref()
                .and_then(|d| self.resolve_dimension(d)),
            max_width: style
                .max_width
                .as_ref()
                .and_then(|d| self.resolve_dimension(d)),
            min_height: style
                .min_height
                .as_ref()
                .and_then(|d| self.resolve_dimension(d)),
            max_height: style
                .max_height
                .as_ref()
                .and_then(|d| self.resolve_dimension(d)),
            grow: style.grow,
            flex_1: style.flex_1,
            shrink: style.shrink,
            align_self: style.align_self,
            justify: style.justify,
            align: style.align,
            wrap: style.wrap,
            gap: style.gap.as_ref().and_then(|d| self.resolve_dimension(d)),
            opacity: style.opacity,
            overflow: style.overflow,
            cursor: style.cursor,
            text: style.text.as_ref().and_then(|t| self.compile_text(t)),
            states,
        }
    }

    fn compile_border(&self, border: &Border) -> Option<CompiledBorder> {
        Some(CompiledBorder {
            width: border.width,
            color: match &border.color {
                Some(color) => Some(self.resolve_color(color)?),
                None => None,
            },
            style: border.style,
            sides: border.sides,
        })
    }

    fn compile_radius(&self, radius: &Radius) -> Option<CompiledRadius> {
        match radius {
            Radius::Uniform(value) => Some(CompiledRadius::uniform(*value)),
            Radius::Token(name) => {
                let raw = self.theme.resolve_token(name, self.dark())?;
                let value = crate::parse_px_value(raw)?;
                Some(CompiledRadius::uniform(value))
            }
            Radius::Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            } => Some(CompiledRadius {
                top_left: *top_left,
                top_right: *top_right,
                bottom_right: *bottom_right,
                bottom_left: *bottom_left,
            }),
        }
    }

    fn resolve_edges(&self, edges: &Edges<Dimension>) -> Option<Edges<ResolvedDimension>> {
        Some(Edges {
            top: match &edges.top {
                Some(value) => Some(self.resolve_dimension(value)?),
                None => None,
            },
            right: match &edges.right {
                Some(value) => Some(self.resolve_dimension(value)?),
                None => None,
            },
            bottom: match &edges.bottom {
                Some(value) => Some(self.resolve_dimension(value)?),
                None => None,
            },
            left: match &edges.left {
                Some(value) => Some(self.resolve_dimension(value)?),
                None => None,
            },
        })
    }

    fn resolve_dimension(&self, dimension: &Dimension) -> Option<ResolvedDimension> {
        match dimension {
            Dimension::Px(value) => Some(ResolvedDimension::Px(*value)),
            Dimension::Percent(value) => Some(ResolvedDimension::Percent(*value)),
            Dimension::Token(name) => {
                let raw = self.theme.resolve_token(name, self.dark())?;
                crate::parse_dimension_value(raw)
            }
        }
    }

    pub fn resolve_color(&self, color: &ColorRef) -> Option<ResolvedColor> {
        match color {
            ColorRef::Hex(raw) => ResolvedColor::parse(raw),
            ColorRef::Token { name, alpha } => {
                let raw = self.theme.resolve_token(name, self.dark())?;
                let mut color = ResolvedColor::parse(raw)?;
                if let Some(alpha) = alpha {
                    color = color.with_alpha(*alpha);
                }
                Some(color)
            }
        }
    }

    fn resolve_shadow(&self, shadow: &ShadowRef) -> Option<ResolvedShadow> {
        match shadow {
            ShadowRef::None => Some(ResolvedShadow {
                css: "none".to_string(),
            }),
            ShadowRef::Elevation(level) => {
                let raw = self
                    .theme
                    .resolve_token(&format!("elevation.{level}"), self.dark())?;
                Some(ResolvedShadow {
                    css: raw.to_string(),
                })
            }
            ShadowRef::Token(name) => {
                let raw = self.theme.resolve_token(name, self.dark())?;
                Some(ResolvedShadow {
                    css: raw.to_string(),
                })
            }
        }
    }

    fn compile_text(&self, text: &TextStyle) -> Option<CompiledTextStyle> {
        let font_family = text.font_family.as_ref().map(|name| {
            self.theme
                .resolve_token(&format!("font.{name}"), self.dark())
                .or_else(|| self.theme.resolve_token(name, self.dark()))
                .unwrap_or(name)
                .to_string()
        });
        let font_size = text.font_size.as_ref().and_then(|size| match size {
            FontSize::Px(px) => Some(CompiledFontSize::Px(*px)),
            FontSize::Scale(scale) => {
                let raw = self
                    .theme
                    .resolve_token(&format!("font.size_{scale}"), self.dark())
                    .map(str::to_string)
                    .or_else(|| match scale.as_str() {
                        "xs" => Some("12px".to_string()),
                        "sm" => Some("14px".to_string()),
                        "base" | "md" => Some("16px".to_string()),
                        "lg" => Some("18px".to_string()),
                        "xl" => Some("20px".to_string()),
                        "2xl" => Some("24px".to_string()),
                        _ => None,
                    });
                raw.and_then(|raw| crate::parse_px_value(&raw))
                    .map(CompiledFontSize::Px)
            }
        });
        Some(CompiledTextStyle {
            font_family,
            font_size,
            font_weight: text.font_weight,
            line_height: text.line_height.clone(),
            letter_spacing: text.letter_spacing,
            italic: text.italic,
            text_transform: text.text_transform,
            text_align: text.text_align,
            truncate: text.truncate,
            underline: text.underline,
            color: match &text.color {
                Some(color) => Some(self.resolve_color(color)?),
                None => None,
            },
        })
    }

    fn dark(&self) -> bool {
        self.scheme == ThemeScheme::Dark
    }
}

fn state_bits(state: &NodeState) -> u16 {
    let mut bits = 0u16;
    bits |= u16::from(state.enabled);
    bits |= u16::from(state.focused) << 1;
    bits |= u16::from(state.selected) << 2;
    bits |= u16::from(state.checked.unwrap_or(false)) << 3;
    bits |= u16::from(state.expanded.unwrap_or(false)) << 4;
    bits |= u16::from(state.required) << 5;
    bits |= u16::from(state.read_only) << 6;
    bits |= u16::from(state.busy) << 7;
    bits |= u16::from(state.invalid.is_some()) << 8;
    bits |= u16::from(state.hovered) << 9;
    bits |= u16::from(state.pressed) << 10;
    bits |= u16::from(state.dragging) << 11;
    bits |= u16::from(state.drop_target) << 12;
    bits
}

fn style_fingerprint(style: Option<&NodeStyle>) -> u64 {
    let Some(style) = style else {
        return 0;
    };
    let text = format!("{style:?}");
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Cache key for [`StyleCache`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StyleCacheKey {
    pub theme_revision: u64,
    pub scheme: ThemeScheme,
    pub role: trel_core::Role,
    pub variant: Option<String>,
    pub size: Option<String>,
    pub state_bits: u16,
    pub style_fingerprint: u64,
}

/// Optional compiled-style cache keyed by theme revision, node identity fields, state
/// bits and explicit style fingerprint.
#[derive(Clone, Debug, Default)]
pub struct StyleCache {
    entries: HashMap<StyleCacheKey, CompiledStyle>,
}

impl StyleCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn get_or_resolve<'a>(
        &'a mut self,
        resolver: &StyleResolver<'_>,
        node: &Node,
    ) -> &'a CompiledStyle {
        let key = resolver.cache_key(node);
        if !self.entries.contains_key(&key) {
            let compiled = resolver.resolve_node(node);
            self.entries.insert(key.clone(), compiled);
        }
        self.entries.get(&key).expect("just inserted")
    }
}

impl StyleTokenLookup for Theme {
    fn has_token(&self, name: &str) -> bool {
        Theme::has_token(self, name)
    }
}

/// Validates a style against a concrete theme token registry.
pub fn validate_style(
    role: trel_core::Role,
    style: &NodeStyle,
    theme: &Theme,
) -> Vec<PropDiagnostic> {
    style.validate(role, Some(theme as &dyn StyleTokenLookup))
}

/// Validates a node's style and variant/size against a theme.
pub fn validate_node_style(node: &Node, theme: &Theme) -> Vec<PropDiagnostic> {
    node.validate_style(Some(theme as &dyn StyleTokenLookup))
}

/// Validates every node's style in a tree against a theme.
pub fn validate_tree_style(tree: &trel_core::SemanticTree, theme: &Theme) -> Vec<PropDiagnostic> {
    let mut diagnostics = Vec::new();
    for (node, _depth) in tree.root.flatten() {
        diagnostics.extend(validate_node_style(node, theme));
    }
    diagnostics
}

// ---- Role defaults, variants and sizes -------------------------------------------------

fn role_default_style(role: trel_core::Role) -> NodeStyle {
    use trel_core::Role::*;
    match role {
        Button | IconButton => NodeStyle::new()
            .background(ColorRef::token("accent.default"))
            .foreground(ColorRef::token("accent.ink"))
            .border(Border::all(1.0, ColorRef::token("border.default")))
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::xy(Dimension::px(16.0), Dimension::px(8.0)))
            .gap(Dimension::px(8.0))
            .with_height(Dimension::px(36.0))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(ColorRef::token("accent.hover")),
            )
            .state(
                StyleState::Pressed,
                NodeStyle::new().background(ColorRef::token("accent.hover")),
            )
            .state(
                StyleState::Focused,
                NodeStyle::new().border(Border::all(1.0, ColorRef::token("border.focus"))),
            )
            .state(StyleState::Disabled, NodeStyle::new().opacity(0.5)),
        Card => NodeStyle::new()
            .background(ColorRef::token("surface.raised"))
            .foreground(ColorRef::token("text.primary"))
            .border(Border::all(1.0, ColorRef::token("border.default")))
            .radius(Radius::Token("radius.xl".into()))
            .padding(Edges::all(Dimension::px(24.0)))
            .gap(Dimension::px(24.0))
            .shadow(ShadowRef::Elevation(1)),
        Heading => NodeStyle::new()
            .foreground(ColorRef::token("text.primary"))
            .text(TextStyle {
                font_family: Some("display".into()),
                font_size: Some(FontSize::Scale("xl".into())),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.3)),
                ..TextStyle::default()
            }),
        Text | Status | Banner | Tooltip | Tag => NodeStyle::new()
            .foreground(ColorRef::token("text.primary"))
            .text(TextStyle {
                font_family: Some("body".into()),
                font_size: Some(FontSize::Scale("base".into())),
                font_weight: Some(400),
                line_height: Some(LineHeight::Multiple(1.5)),
                ..TextStyle::default()
            }),
        TextInput | Textarea | Search | NumberInput | MaskedInput | OtpInput | TagInput => {
            NodeStyle::new()
                .background(ColorRef::token("surface.canvas"))
                .foreground(ColorRef::token("text.primary"))
                .border(Border::all(1.0, ColorRef::token("border.default")))
                .radius(Radius::Token("radius.md".into()))
                .padding(Edges::xy(Dimension::px(12.0), Dimension::px(8.0)))
                .with_height(Dimension::px(36.0))
                .state(
                    StyleState::Hover,
                    NodeStyle::new().border(Border::all(1.0, ColorRef::token("border.strong"))),
                )
                .state(
                    StyleState::Focused,
                    NodeStyle::new().border(Border::all(1.0, ColorRef::token("border.focus"))),
                )
                .state(
                    StyleState::Invalid,
                    NodeStyle::new()
                        .border(Border::all(1.0, ColorRef::token("status.danger.solid"))),
                )
                .state(StyleState::Disabled, NodeStyle::new().opacity(0.5))
        }
        ListItem => NodeStyle::new()
            .foreground(ColorRef::token("text.primary"))
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::xy(Dimension::px(12.0), Dimension::px(8.0)))
            .gap(Dimension::px(8.0))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(ColorRef::token("surface.hover")),
            )
            .state(
                StyleState::Selected,
                NodeStyle::new().background(ColorRef::token("surface.selected")),
            )
            .state(StyleState::Disabled, NodeStyle::new().opacity(0.5)),
        Badge => NodeStyle::new()
            .background(ColorRef::token("accent.soft"))
            .foreground(ColorRef::token("text.primary"))
            .radius(Radius::Token("radius.sm".into()))
            .padding(Edges::xy(Dimension::px(8.0), Dimension::px(2.0))),
        Dialog | Drawer | Popover | PopupMenu | ContextMenu | CommandPalette | HoverCard
        | BottomSheet | ConfirmDialog | Toast => NodeStyle::new()
            .background(ColorRef::token("surface.overlay"))
            .foreground(ColorRef::token("text.primary"))
            .border(Border::all(1.0, ColorRef::token("border.default")))
            .radius(Radius::Token("radius.lg".into()))
            .shadow(ShadowRef::Elevation(2)),
        _ => NodeStyle::new(),
    }
}

fn variant_style(role: trel_core::Role, variant: &str) -> NodeStyle {
    use trel_core::Role::*;
    let variant = variant.to_ascii_lowercase();
    match role {
        Button | IconButton => match variant.as_str() {
            "default" | "primary" | "" => NodeStyle::new(),
            "destructive" | "danger" => NodeStyle::new()
                .background(ColorRef::token("status.danger.solid"))
                .foreground(ColorRef::token("status.danger.on_solid"))
                .border(Border::all(1.0, ColorRef::token("status.danger.solid"))),
            "outline" => NodeStyle::new()
                .background(ColorRef::token("surface.canvas"))
                .foreground(ColorRef::token("text.primary"))
                .border(Border::all(1.0, ColorRef::token("border.default"))),
            "secondary" => NodeStyle::new()
                .background(ColorRef::token("surface.subtle"))
                .foreground(ColorRef::token("text.primary"))
                .border(Border::all(1.0, ColorRef::token("surface.subtle"))),
            "ghost" => NodeStyle::new()
                .background(ColorRef::hex("#00000000"))
                .foreground(ColorRef::token("text.primary"))
                .border(Border::all(0.0, ColorRef::hex("#00000000")))
                .state(
                    StyleState::Hover,
                    NodeStyle::new().background(ColorRef::token("surface.hover")),
                ),
            "link" => NodeStyle::new()
                .background(ColorRef::hex("#00000000"))
                .foreground(ColorRef::token("text.link"))
                .border(Border::all(0.0, ColorRef::hex("#00000000")))
                .text(TextStyle {
                    underline: Some(true),
                    ..TextStyle::default()
                }),
            _ => NodeStyle::new(),
        },
        Card => match variant.as_str() {
            "default" | "" => NodeStyle::new(),
            "plain" => NodeStyle::new()
                .border(Border::all(0.0, ColorRef::hex("#00000000")))
                .shadow(ShadowRef::None)
                .padding(Edges::all(Dimension::px(0.0)))
                .gap(Dimension::px(0.0)),
            "outlined" => NodeStyle::new().shadow(ShadowRef::None),
            "elevated" => NodeStyle::new()
                .border(Border::all(0.0, ColorRef::hex("#00000000")))
                .shadow(ShadowRef::Elevation(2)),
            "ghost" => NodeStyle::new()
                .background(ColorRef::hex("#00000000"))
                .border(Border::all(0.0, ColorRef::hex("#00000000")))
                .shadow(ShadowRef::None),
            "interactive" => NodeStyle::new()
                .state(
                    StyleState::Hover,
                    NodeStyle::new()
                        .border(Border::all(1.0, ColorRef::token("border.strong")))
                        .shadow(ShadowRef::Elevation(2)),
                )
                .state(
                    StyleState::Selected,
                    NodeStyle::new()
                        .border(Border::all(1.0, ColorRef::token("border.focus")))
                        .background(ColorRef::token("surface.selected")),
                ),
            _ => NodeStyle::new(),
        },
        Badge | Tag => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "secondary" => NodeStyle::new()
                .background(ColorRef::token("surface.subtle"))
                .foreground(ColorRef::token("text.secondary")),
            "destructive" | "danger" => NodeStyle::new()
                .background(ColorRef::token("status.danger.bg"))
                .foreground(ColorRef::token("status.danger.fg")),
            "outline" => NodeStyle::new()
                .background(ColorRef::hex("#00000000"))
                .border(Border::all(1.0, ColorRef::token("border.default"))),
            "success" => NodeStyle::new()
                .background(ColorRef::token("status.success.bg"))
                .foreground(ColorRef::token("status.success.fg")),
            "warning" => NodeStyle::new()
                .background(ColorRef::token("status.warning.bg"))
                .foreground(ColorRef::token("status.warning.fg")),
            "info" => NodeStyle::new()
                .background(ColorRef::token("status.info.bg"))
                .foreground(ColorRef::token("status.info.fg")),
            _ => NodeStyle::new(),
        },
        _ => NodeStyle::new(),
    }
}

fn size_style(role: trel_core::Role, size: &str) -> NodeStyle {
    // (see tests at the bottom for layering expectations)
    use trel_core::Role::*;
    let size = size.to_ascii_lowercase();
    match role {
        Button | IconButton => match size.as_str() {
            "xs" => NodeStyle::new()
                .with_height(Dimension::px(28.0))
                .padding(Edges::xy(Dimension::px(8.0), Dimension::px(2.0))),
            "sm" => NodeStyle::new()
                .with_height(Dimension::px(32.0))
                .padding(Edges::xy(Dimension::px(12.0), Dimension::px(4.0))),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new()
                .with_height(Dimension::px(40.0))
                .padding(Edges::xy(Dimension::px(24.0), Dimension::px(8.0))),
            "icon" => NodeStyle::new()
                .with_width(Dimension::px(36.0))
                .with_height(Dimension::px(36.0))
                .padding(Edges::all(Dimension::px(0.0))),
            _ => NodeStyle::new(),
        },
        Textarea | TextInput | Search => match size.as_str() {
            "sm" => NodeStyle::new().with_height(Dimension::px(32.0)),
            "lg" => NodeStyle::new().with_height(Dimension::px(40.0)),
            _ => NodeStyle::new(),
        },
        Card => match size.as_str() {
            "sm" => NodeStyle::new()
                .padding(Edges::all(Dimension::px(16.0)))
                .gap(Dimension::px(16.0)),
            "lg" => NodeStyle::new()
                .padding(Edges::all(Dimension::px(32.0)))
                .gap(Dimension::px(32.0)),
            _ => NodeStyle::new(),
        },
        Badge | Tag => match size.as_str() {
            "sm" => NodeStyle::new()
                .radius(Radius::Token("radius.sm".into()))
                .padding(Edges::xy(Dimension::px(6.0), Dimension::px(1.0))),
            "lg" => NodeStyle::new()
                .radius(Radius::Token("radius.md".into()))
                .padding(Edges::xy(Dimension::px(10.0), Dimension::px(4.0))),
            _ => NodeStyle::new(),
        },
        _ => NodeStyle::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Theme, ThemeScheme};
    use trel_core::{Border, Node, NodeState, Role, ShadowRef, StyleState, TextStyle};

    #[test]
    fn resolver_applies_role_variant_explicit_and_state_in_order() {
        let theme = Theme::light();
        let resolver = StyleResolver::new(&theme, ThemeScheme::Light);

        let default_button = Node::new("b", Role::Button, "Save");
        let compiled = resolver.resolve_node(&default_button);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#171717").unwrap()
            ))
        );
        assert_eq!(compiled.radius, Some(CompiledRadius::uniform(8.0)));

        let destructive = Node::new("b", Role::Button, "Delete").variant("destructive");
        let compiled = resolver.resolve_node(&destructive);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#DC2626").unwrap()
            ))
        );
        let danger = Node::new("b", Role::Button, "Delete").variant("danger");
        assert_eq!(
            resolver.resolve_node(&danger).background,
            compiled.background
        );

        let explicit = Node::new("b", Role::Button, "Delete")
            .variant("destructive")
            .style(NodeStyle::new().background(ColorRef::hex("#010203")));
        let compiled = resolver.resolve_node(&explicit);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#010203").unwrap()
            ))
        );
        assert_eq!(compiled.radius, Some(CompiledRadius::uniform(8.0)));

        let hovered = Node::new("b", Role::Button, "Save")
            .style(NodeStyle::new().background(ColorRef::hex("#010203")).state(
                StyleState::Hover,
                NodeStyle::new().background(ColorRef::token("accent.hover")),
            ))
            .hovered(true);
        let compiled = resolver.resolve_node(&hovered);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#383838").unwrap()
            ))
        );
        assert!(compiled.state(StyleState::Hover).is_some());
        assert!(compiled
            .state(StyleState::Hover)
            .unwrap()
            .background
            .is_some());
    }

    #[test]
    fn resolver_resolves_tokens_alpha_dimensions_radius_shadow_and_text() {
        let theme = Theme::shadcn_zinc();
        let resolver = StyleResolver::new(&theme, ThemeScheme::Light);
        let node = Node::new("card", Role::Card, "Card").style(
            NodeStyle::new()
                .background(ColorRef::token("surface.raised"))
                .foreground(ColorRef::token("text.primary").with_alpha(0.5))
                .radius(Radius::Token("radius.xl".into()))
                .padding(Edges::all(Dimension::Token("space.lg".into())))
                .shadow(ShadowRef::Elevation(2))
                .text(TextStyle {
                    font_family: Some("display".into()),
                    font_size: Some(FontSize::Scale("lg".into())),
                    font_weight: Some(600),
                    line_height: Some(LineHeight::Multiple(1.5)),
                    ..TextStyle::default()
                }),
        );
        let compiled = resolver.resolve_node(&node);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#FFFFFF").unwrap()
            ))
        );
        let fg = compiled.foreground.unwrap();
        assert_eq!((fg.r, fg.g, fg.b), (0x09, 0x09, 0x0B));
        assert!((fg.a - 0.5).abs() < 1e-6);
        assert_eq!(compiled.radius, Some(CompiledRadius::uniform(14.0)));
        assert_eq!(
            compiled.padding.unwrap().top,
            Some(ResolvedDimension::Px(16.0))
        );
        assert_eq!(
            compiled.shadow.as_ref().unwrap().css,
            theme.resolve_token("elevation.2", false).unwrap()
        );
        let text = compiled.text.unwrap();
        assert!(text.font_family.unwrap().contains("Geist"));
        assert_eq!(text.font_size, Some(CompiledFontSize::Px(18.0)));
        assert_eq!(text.font_weight, Some(600));

        let dark = StyleResolver::new(&theme, ThemeScheme::Dark).resolve_node(&node);
        assert_eq!(
            dark.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#09090B").unwrap()
            ))
        );
    }

    #[test]
    fn cache_key_tracks_theme_revision_state_and_explicit_style() {
        let theme = Theme::light();
        let resolver = StyleResolver::new(&theme, ThemeScheme::Light);
        let mut cache = StyleCache::new();
        let node = Node::new("b", Role::Button, "Save");
        let first = cache.get_or_resolve(&resolver, &node).clone();
        assert_eq!(cache.len(), 1);
        let second = cache.get_or_resolve(&resolver, &node);
        assert_eq!(second, &first);
        assert_eq!(cache.len(), 1);

        let restyled = Node::new("b", Role::Button, "Save").style(NodeStyle::new().opacity(0.5));
        let _ = cache.get_or_resolve(&resolver, &restyled).clone();
        assert_eq!(cache.len(), 2);

        let hovered = Node::new("b", Role::Button, "Save").with_state(NodeState {
            hovered: true,
            ..NodeState::default()
        });
        let _ = cache.get_or_resolve(&resolver, &hovered).clone();
        assert_eq!(cache.len(), 3);

        let custom = Theme::overrides_from_toml("[color]\ncanvas = \"#FEFEFE\"\n").unwrap();
        assert_ne!(theme.fingerprint(), custom.fingerprint());
        let other_scheme = StyleResolver::new(&theme, ThemeScheme::Dark);
        assert_ne!(
            resolver.cache_key(&node).scheme,
            other_scheme.cache_key(&node).scheme
        );
    }

    #[test]
    fn theme_validation_reports_unknown_tokens_and_accepts_valid_styles() {
        let theme = Theme::shadcn_zinc();
        let bad = Node::new("bad", Role::Card, "Bad")
            .style(NodeStyle::new().background(ColorRef::token("surface.nope")));
        let diagnostics = validate_node_style(&bad, &theme);
        assert!(diagnostics
            .iter()
            .any(|d| d.code() == "style/unknown-token"));

        let good = Node::new("good", Role::Card, "Good").style(
            NodeStyle::new()
                .background(ColorRef::token("surface.raised"))
                .foreground(ColorRef::token("text.primary"))
                .border(Border::all(1.0, ColorRef::token("border.default")))
                .radius(Radius::Token("radius.xl".into()))
                .shadow(ShadowRef::Elevation(2))
                .padding(Edges::all(Dimension::Token("space.lg".into()))),
        );
        assert_eq!(validate_node_style(&good, &theme), Vec::new());
    }

    #[test]
    fn shadcn_theme_is_available_by_name_with_light_and_dark_pairs() {
        let shadcn = Theme::builtin("shadcn-zinc").expect("builtin theme");
        assert_eq!(shadcn.get("--surface-canvas"), Some("#FFFFFF"));
        assert_eq!(shadcn.get_dark("--surface-canvas"), Some("#09090B"));
        assert_eq!(shadcn.get("--radius-base"), Some("10px"));
        assert_eq!(shadcn.get("--text-primary"), Some("#09090B"));
        assert_eq!(shadcn.get_dark("--text-primary"), Some("#FAFAFA"));
        assert_eq!(shadcn.get("--status-danger-solid"), Some("#EF4444"));
        assert_eq!(shadcn.get_dark("--status-danger-solid"), Some("#EF4444"));
        assert!(Theme::builtin("does-not-exist").is_none());
        assert_eq!(Theme::builtin("geist-light").unwrap(), Theme::light());
        assert_eq!(Theme::builtin("geist-dark").unwrap(), Theme::dark());
    }

    #[test]
    fn tree_style_validation_collects_every_node() {
        let theme = Theme::light();
        let tree = trel_core::SemanticTree::new(
            Node::new("root", Role::Window, "Root")
                .child(Node::new("btn", Role::Button, "Bad").style(NodeStyle::new().opacity(2.0))),
        );
        let diagnostics = validate_tree_style(&tree, &theme);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code(), "style/out-of-range");
    }
}
