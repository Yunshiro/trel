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

/// Resolved shadow. `css` is `none` or a CSS box-shadow list shared by HTML and native renderers.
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
    pub z_index: Option<i32>,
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
            z_index: style.z_index,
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

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

fn clear_color() -> ColorRef {
    ColorRef::hex("#00000000")
}

fn px(value: f32) -> Dimension {
    Dimension::px(value)
}

fn edges(x: f32, y: f32) -> Edges<Dimension> {
    Edges::xy(px(x), px(y))
}

fn all_edges(value: f32) -> Edges<Dimension> {
    Edges::all(px(value))
}

fn border(name: &str) -> Border {
    Border::all(1.0, token(name))
}

fn transparent_border() -> Border {
    Border::all(1.0, clear_color())
}

fn no_border() -> Border {
    Border::all(0.0, clear_color())
}

fn dashed_border(name: &str) -> Border {
    Border {
        width: Some(1.0),
        color: Some(token(name)),
        style: Some(BorderStyle::Dashed),
        sides: None,
    }
}

fn sides(top: bool, right: bool, bottom: bool, left: bool) -> BorderSides {
    BorderSides {
        top,
        right,
        bottom,
        left,
    }
}

fn border_side(name: &str, width: f32, edge_sides: BorderSides) -> Border {
    Border {
        width: Some(width),
        color: Some(token(name)),
        style: None,
        sides: Some(edge_sides),
    }
}

fn bottom_border(name: &str) -> Border {
    border_side(name, 1.0, sides(false, false, true, false))
}

fn radius_tok(name: &str) -> Radius {
    Radius::Token(format!("radius.{name}"))
}

fn shadow_tok(name: &str) -> ShadowRef {
    ShadowRef::Token(format!("shadow.{name}"))
}

fn body_text(size: &str, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_family: Some("body".into()),
        font_size: Some(FontSize::Scale(size.into())),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

fn mono_text(size: &str, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_family: Some("mono".into()),
        font_size: Some(FontSize::Scale(size.into())),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

fn body_text_px(size: f32, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_family: Some("body".into()),
        font_size: Some(FontSize::Px(size)),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

fn mono_text_px(size: f32, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_family: Some("mono".into()),
        font_size: Some(FontSize::Px(size)),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

fn focus_style() -> NodeStyle {
    NodeStyle::new()
        .border(border("border.focus"))
        .shadow(shadow_tok("focus_halo"))
}

fn disabled_style() -> NodeStyle {
    NodeStyle::new().opacity(0.5)
}

fn input_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok("md"))
        .padding(edges(12.0, 4.0))
        .gap(px(8.0))
        .with_height(px(36.0))
        .shadow(ShadowRef::Elevation(1))
        .cursor(Cursor::Text)
        .text(body_text("sm", 400, 1.4))
        .state(
            StyleState::Hover,
            NodeStyle::new().border(border("border.strong")),
        )
        .state(StyleState::Focused, focus_style())
        .state(
            StyleState::Invalid,
            NodeStyle::new().border(border("status.danger.solid")),
        )
        .state(StyleState::Disabled, disabled_style())
}

fn select_style() -> NodeStyle {
    input_style()
        .padding(edges(12.0, 0.0))
        .justify(Justify::SpaceBetween)
        .align(Align::Center)
        .cursor(Cursor::Pointer)
        .text(body_text_px(14.0, 400, 1.5))
}

fn textarea_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok("md"))
        .padding(edges(12.0, 8.0))
        .gap(px(8.0))
        .min_height(px(80.0))
        .shadow(ShadowRef::Elevation(1))
        .cursor(Cursor::Text)
        .text(body_text("sm", 400, 1.5))
        .state(
            StyleState::Hover,
            NodeStyle::new().border(border("border.strong")),
        )
        .state(StyleState::Focused, focus_style())
        .state(
            StyleState::Invalid,
            NodeStyle::new().border(border("status.danger.solid")),
        )
        .state(StyleState::Disabled, disabled_style())
}

fn button_style(icon_only: bool) -> NodeStyle {
    let style = NodeStyle::new()
        .background(token("accent.default"))
        .foreground(token("accent.ink"))
        .border(transparent_border())
        .radius(radius_tok("md"))
        .with_height(px(36.0))
        .padding(edges(16.0, 8.0))
        .gap(px(8.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .cursor(Cursor::Pointer)
        .text(body_text_px(14.0, 500, 1.0))
        .state(
            StyleState::Hover,
            NodeStyle::new().background(token("accent.hover")),
        )
        .state(
            StyleState::Pressed,
            NodeStyle::new()
                .background(token("accent.hover"))
                .opacity(0.9),
        )
        .state(StyleState::Focused, focus_style())
        .state(StyleState::Disabled, disabled_style())
        .state(
            StyleState::Invalid,
            NodeStyle::new().border(border("status.danger.solid")),
        );
    if icon_only {
        style.with_width(px(36.0)).padding(all_edges(0.0))
    } else {
        style
    }
}

fn icon_button_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok("md"))
        .with_width(px(36.0))
        .with_height(px(36.0))
        .padding(all_edges(0.0))
        .gap(px(0.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .cursor(Cursor::Pointer)
        .text(body_text("sm", 400, 1.4))
        .state(
            StyleState::Hover,
            NodeStyle::new().background(token("surface.hover")),
        )
        .state(
            StyleState::Pressed,
            NodeStyle::new().background(token("surface.active")),
        )
        .state(StyleState::Focused, focus_style())
        .state(StyleState::Disabled, disabled_style())
        .state(
            StyleState::Invalid,
            NodeStyle::new().border(border("status.danger.solid")),
        )
}

fn selection_control_style(radius: Radius) -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas"))
        .foreground(token("accent.ink"))
        .border(border("border.strong"))
        .radius(radius)
        .with_width(px(20.0))
        .with_height(px(20.0))
        .padding(all_edges(0.0))
        .gap(px(0.0))
        .cursor(Cursor::Pointer)
        .state(
            StyleState::Hover,
            NodeStyle::new().border(border("text.primary")),
        )
        .state(StyleState::Focused, focus_style())
        .state(
            StyleState::Selected,
            NodeStyle::new()
                .background(token("accent.default"))
                .foreground(token("accent.ink"))
                .border(border("accent.default")),
        )
        .state(
            StyleState::Invalid,
            NodeStyle::new().border(border("status.danger.solid")),
        )
        .state(StyleState::Disabled, NodeStyle::new().opacity(0.45))
}

fn badge_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("accent.default"))
        .foreground(token("accent.ink"))
        .border(transparent_border())
        .radius(radius_tok("md"))
        .padding(edges(4.0, 0.0))
        .gap(px(4.0))
        .with_height(px(18.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .text(body_text_px(12.0, 500, 1.0))
}

fn tag_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.subtle"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok("md"))
        .padding(edges(8.0, 0.0))
        .gap(px(4.0))
        .with_height(px(24.0))
        .justify(Justify::Center)
        .align(Align::Center)
        .text(body_text_px(12.0, 500, 1.0))
        .state(
            StyleState::Hover,
            NodeStyle::new().background(token("surface.hover")),
        )
        .state(
            StyleState::Selected,
            NodeStyle::new()
                .background(token("accent.default"))
                .foreground(token("accent.ink"))
                .border(border("accent.default")),
        )
        .state(StyleState::Disabled, disabled_style())
}

fn chip_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.subtle"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(Radius::Uniform(999.0))
        .padding(edges(8.0, 2.0))
        .gap(px(4.0))
        .text(body_text("xs", 500, 1.3))
        .state(
            StyleState::Hover,
            NodeStyle::new().background(token("surface.hover")),
        )
        .state(
            StyleState::Selected,
            NodeStyle::new()
                .background(token("accent.default"))
                .foreground(token("accent.ink"))
                .border(border("accent.default")),
        )
        .state(StyleState::Disabled, disabled_style())
}

fn card_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.raised"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok("xl"))
        .padding(all_edges(24.0))
        .gap(px(16.0))
        .shadow(ShadowRef::Elevation(1))
        .text(body_text("sm", 400, 1.5))
}

fn alert_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.raised"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok("lg"))
        .padding(edges(16.0, 12.0))
        .gap(px(12.0))
        .text(body_text("sm", 400, 1.5))
}

fn tooltip_style() -> NodeStyle {
    NodeStyle::new()
        .background(token("accent.default"))
        .foreground(token("accent.ink"))
        .border(no_border())
        .radius(radius_tok("sm"))
        .padding(edges(8.0, 8.0))
        .gap(px(4.0))
        .max_width(px(260.0))
        .shadow(shadow_tok("tooltip"))
        .text(body_text("xs", 500, 1.35))
}

fn overlay_style(radius: &str, padding: f32, gap: f32, shadow: ShadowRef) -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.overlay"))
        .foreground(token("text.primary"))
        .border(border("border.default"))
        .radius(radius_tok(radius))
        .padding(all_edges(padding))
        .gap(px(gap))
        .shadow(shadow)
        .text(body_text("sm", 400, 1.5))
}

fn role_default_style_impl(role: trel_core::Role) -> NodeStyle {
    use trel_core::Role::*;
    match role {
        Window => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .text(body_text("base", 400, 1.5)),
        Screen => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .padding(all_edges(24.0))
            .gap(px(16.0))
            .text(body_text("base", 400, 1.5)),
        Scaffold => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .gap(px(0.0)),
        Toolbar => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(bottom_border("border.default"))
            .padding(edges(8.0, 4.0))
            .gap(px(4.0))
            .min_height(px(40.0))
            .align(Align::Center)
            .text(body_text("sm", 400, 1.4)),
        AppBar => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(bottom_border("border.default"))
            .padding(edges(16.0, 0.0))
            .gap(px(8.0))
            .min_height(px(52.0))
            .align(Align::Center)
            .text(body_text("sm", 500, 1.4)),
        NavigationBar => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(4.0))
            .gap(px(4.0))
            .align(Align::Center)
            .text(body_text("sm", 500, 1.4)),
        NavigationDrawer => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("lg"))
            .with_width(px(240.0))
            .padding(all_edges(16.0))
            .gap(px(8.0))
            .text(body_text("sm", 400, 1.4)),
        NavigationRail => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .with_width(px(76.0))
            .padding(all_edges(8.0))
            .gap(px(4.0))
            .text(body_text("sm", 400, 1.4)),
        Heading => NodeStyle::new()
            .foreground(token("text.primary"))
            .text(TextStyle {
                font_family: Some("display".into()),
                font_size: Some(FontSize::Px(15.0)),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.4)),
                letter_spacing: Some(-0.3),
                ..TextStyle::default()
            }),
        Text => NodeStyle::new()
            .foreground(token("text.secondary"))
            .text(body_text_px(13.5, 400, 1.65)),
        Status => NodeStyle::new()
            .foreground(token("text.tertiary"))
            .text(TextStyle {
                font_family: Some("mono".into()),
                font_size: Some(FontSize::Px(11.5)),
                font_weight: Some(400),
                line_height: Some(LineHeight::Multiple(1.5)),
                letter_spacing: Some(0.69),
                text_transform: Some(TextTransform::Uppercase),
                ..TextStyle::default()
            }),
        Banner => alert_style(),
        Button => button_style(false),
        IconButton => icon_button_style(),
        TextInput | NumberInput => input_style(),
        MaskedInput => input_style().padding(edges(12.0, 0.0)).text(TextStyle {
            font_family: Some("mono".into()),
            font_size: Some(FontSize::Px(13.0)),
            font_weight: Some(400),
            line_height: Some(LineHeight::Multiple(1.5)),
            letter_spacing: Some(0.0),
            ..TextStyle::default()
        }),
        TagInput => NodeStyle::new()
            .foreground(token("text.primary"))
            .border(no_border())
            .radius(Radius::Uniform(0.0))
            .padding(all_edges(0.0))
            .gap(px(8.0))
            .min_height(px(36.0))
            .align(Align::Center)
            .cursor(Cursor::Text)
            .text(body_text("sm", 400, 1.5)),
        Search => input_style().padding(Edges {
            top: Some(px(4.0)),
            right: Some(px(12.0)),
            bottom: Some(px(4.0)),
            left: Some(px(32.0)),
        }),
        OtpInput => input_style()
            .padding(edges(12.0, 0.0))
            .max_width(px(200.0))
            .justify(Justify::Start)
            .align(Align::Center)
            .text(TextStyle {
                font_family: Some("mono".into()),
                font_size: Some(FontSize::Px(13.0)),
                font_weight: Some(400),
                line_height: Some(LineHeight::Multiple(1.5)),
                letter_spacing: Some(4.55),
                ..TextStyle::default()
            }),
        Textarea => textarea_style(),
        Combobox | TimePicker | ColorPicker => select_style(),
        MultiSelect => NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(12.0))
            .gap(px(12.0))
            .max_height(px(180.0))
            .with_width(Dimension::Percent(100.0))
            .overflow(Overflow::Auto)
            .align(Align::Start)
            .text(body_text_px(13.0, 400, 1.5)),
        RichText => textarea_style()
            .min_height(px(96.0))
            .text(body_text("sm", 400, 1.6)),
        Checkbox => selection_control_style(Radius::Uniform(6.0)),
        Radio => selection_control_style(Radius::Uniform(999.0)),
        Switch => NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("accent.ink"))
            .border(border("border.default"))
            .radius(Radius::Uniform(999.0))
            .with_width(px(40.0))
            .with_height(px(24.0))
            .padding(all_edges(0.0))
            .gap(px(0.0))
            .cursor(Cursor::Pointer)
            .state(
                StyleState::Hover,
                NodeStyle::new().border(border("border.strong")),
            )
            .state(StyleState::Focused, focus_style())
            .state(
                StyleState::Selected,
                NodeStyle::new()
                    .background(token("accent.default"))
                    .border(border("accent.default")),
            )
            .state(StyleState::Disabled, NodeStyle::new().opacity(0.45)),
        Slider => NodeStyle::new()
            .background(token("surface.canvas").with_alpha(0.0))
            .foreground(token("accent.default"))
            .border(no_border())
            .radius(Radius::Uniform(0.0))
            .with_width(Dimension::Percent(100.0))
            .with_height(px(47.0))
            .padding(all_edges(0.0))
            .cursor(Cursor::Pointer)
            .state(StyleState::Disabled, disabled_style()),
        Progress => NodeStyle::new()
            .background(token("surface.canvas").with_alpha(0.0))
            .foreground(token("accent.default"))
            .border(no_border())
            .radius(Radius::Uniform(0.0))
            .with_width(Dimension::Percent(100.0))
            .with_height(px(35.0))
            .padding(all_edges(0.0))
            .overflow(Overflow::Visible),
        Skeleton => NodeStyle::new()
            .background(token("surface.subtle"))
            .border(no_border())
            .radius(radius_tok("sm"))
            .with_width(Dimension::Percent(100.0))
            .with_height(px(10.0))
            .overflow(Overflow::Hidden),
        Spinner => NodeStyle::new()
            .foreground(token("text.secondary"))
            .border(no_border())
            .radius(Radius::Uniform(999.0))
            .with_width(px(18.0))
            .with_height(px(18.0))
            .padding(all_edges(0.0)),
        RefreshIndicator => NodeStyle::new()
            .foreground(token("text.secondary"))
            .border(no_border())
            .radius(Radius::Uniform(999.0))
            .with_height(px(20.0))
            .padding(all_edges(0.0))
            .text(TextStyle {
                font_family: Some("mono".into()),
                font_size: Some(FontSize::Px(11.0)),
                font_weight: Some(400),
                line_height: Some(LineHeight::Multiple(1.5)),
                letter_spacing: Some(0.44),
                ..TextStyle::default()
            }),
        Avatar => NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(Radius::Uniform(999.0))
            .with_width(px(34.0))
            .with_height(px(34.0))
            .padding(all_edges(0.0))
            .overflow(Overflow::Hidden)
            .text(TextStyle {
                letter_spacing: Some(0.23),
                ..mono_text_px(11.5, 500, 1.4)
            }),
        Badge => badge_style(),
        Tag => tag_style(),
        Chip => chip_style(),
        Card => card_style(),
        List => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(4.0))
            .text(body_text("sm", 400, 1.4)),
        ListItem => NodeStyle::new()
            .foreground(token("text.primary"))
            .border(no_border())
            .radius(radius_tok("md"))
            .padding(edges(12.0, 8.0))
            .gap(px(8.0))
            .cursor(Cursor::Pointer)
            .text(body_text("sm", 400, 1.4))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("surface.hover")),
            )
            .state(
                StyleState::Pressed,
                NodeStyle::new().background(token("surface.active")),
            )
            .state(StyleState::Focused, focus_style())
            .state(
                StyleState::Selected,
                NodeStyle::new().background(token("surface.selected")),
            )
            .state(StyleState::Disabled, disabled_style())
            .state(StyleState::Dragging, NodeStyle::new().opacity(0.6))
            .state(
                StyleState::DropTarget,
                NodeStyle::new()
                    .background(token("surface.selected"))
                    .border(border("border.focus")),
            ),
        Table => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(0.0))
            .with_width(Dimension::Percent(100.0))
            .overflow(Overflow::Auto)
            .text(body_text_px(14.0, 400, 1.5)),
        ColumnHeader => NodeStyle::new()
            .foreground(token("text.muted"))
            .border(no_border())
            .padding(edges(12.0, 8.0))
            .min_height(px(36.0))
            .align(Align::Center)
            .text(body_text_px(13.0, 500, 1.5)),
        Row => NodeStyle::new()
            .foreground(token("text.primary"))
            .border(no_border())
            .gap(px(0.0))
            .text(body_text_px(14.0, 400, 1.5))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("surface.hover")),
            )
            .state(
                StyleState::Selected,
                NodeStyle::new().background(token("surface.selected")),
            )
            .state(
                StyleState::DropTarget,
                NodeStyle::new().background(token("surface.selected")),
            )
            .state(StyleState::Disabled, disabled_style()),
        Cell => NodeStyle::new()
            .foreground(token("text.primary"))
            .padding(edges(12.0, 10.0))
            .align(Align::Center)
            .text(body_text_px(14.0, 400, 1.5)),
        TabList => NodeStyle::new()
            .background(token("surface.canvas").with_alpha(0.0))
            .foreground(token("text.secondary"))
            .border(bottom_border("border.default"))
            .radius(Radius::Uniform(0.0))
            .padding(all_edges(0.0))
            .gap(px(4.0))
            .text(body_text_px(14.0, 500, 1.5)),
        Tab => NodeStyle::new()
            .background(token("surface.canvas").with_alpha(0.0))
            .foreground(token("text.secondary"))
            .border(no_border())
            .radius(radius_tok("md"))
            .padding(edges(12.0, 0.0))
            .gap(px(6.0))
            .with_height(px(36.0))
            .justify(Justify::Center)
            .align(Align::Center)
            .cursor(Cursor::Pointer)
            .text(body_text_px(14.0, 500, 1.5))
            .state(
                StyleState::Hover,
                NodeStyle::new().foreground(token("text.primary")),
            )
            .state(StyleState::Focused, focus_style())
            .state(
                StyleState::Selected,
                NodeStyle::new().foreground(token("text.primary")),
            )
            .state(StyleState::Disabled, disabled_style()),
        TabPanel => NodeStyle::new()
            .foreground(token("text.primary"))
            .padding(Edges {
                top: Some(px(12.0)),
                right: Some(px(0.0)),
                bottom: Some(px(0.0)),
                left: Some(px(0.0)),
            })
            .gap(px(0.0))
            .text(body_text("sm", 400, 1.5)),
        Separator => NodeStyle::new()
            .background(token("border.default"))
            .border(no_border())
            .radius(Radius::Uniform(999.0))
            .with_width(Dimension::Percent(100.0))
            .with_height(px(1.0))
            .padding(all_edges(0.0))
            .shrink(0.0),
        Dialog => overlay_style("lg", 24.0, 16.0, shadow_tok("dialog")).max_width(px(540.0)),
        ConfirmDialog => overlay_style("lg", 24.0, 12.0, shadow_tok("dialog")).max_width(px(420.0)),
        Drawer => NodeStyle::new()
            .background(token("surface.overlay"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("lg"))
            .padding(all_edges(24.0))
            .gap(px(16.0))
            .shadow(shadow_tok("dialog"))
            .max_width(px(420.0))
            .text(body_text("sm", 400, 1.5)),
        BottomSheet => overlay_style("lg", 24.0, 16.0, shadow_tok("dialog")).max_width(px(680.0)),
        Toast => overlay_style("md", 12.0, 12.0, shadow_tok("toast"))
            .padding(edges(16.0, 12.0))
            .text(TextStyle {
                font_size: Some(FontSize::Px(13.0)),
                font_weight: Some(400),
                line_height: Some(LineHeight::Multiple(1.5)),
                ..body_text("sm", 400, 1.5)
            }),
        Tooltip => tooltip_style(),
        Popover | HoverCard => {
            overlay_style("md", 4.0, 8.0, shadow_tok("float")).max_width(px(300.0))
        }
        PopupMenu | ContextMenu => overlay_style("md", 4.0, 2.0, shadow_tok("float"))
            .min_width(px(200.0))
            .max_width(px(320.0))
            .text(TextStyle {
                font_size: Some(FontSize::Px(13.0)),
                font_weight: Some(400),
                line_height: Some(LineHeight::Multiple(1.5)),
                ..body_text("sm", 400, 1.5)
            }),
        CommandPalette => overlay_style("lg", 12.0, 8.0, shadow_tok("dialog")).max_width(px(460.0)),
        Empty => NodeStyle::new()
            .foreground(token("text.muted"))
            .border(dashed_border("border.default"))
            .radius(radius_tok("lg"))
            .padding(all_edges(24.0))
            .gap(px(12.0))
            .align(Align::Center)
            .justify(Justify::Center)
            .text(TextStyle {
                text_align: Some(TextAlign::Center),
                ..body_text("sm", 400, 1.5)
            }),
        Form => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(16.0))
            .text(body_text("sm", 400, 1.5)),
        FormField => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(6.0))
            .text(body_text("sm", 400, 1.4))
            .state(
                StyleState::Invalid,
                NodeStyle::new().foreground(token("status.danger.fg")),
            ),
        Pagination => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(4.0))
            .padding(all_edges(0.0))
            .min_height(px(30.0))
            .align(Align::Center)
            .text(body_text("sm", 400, 1.4)),
        Breadcrumb => NodeStyle::new()
            .foreground(token("text.secondary"))
            .gap(px(8.0))
            .padding(all_edges(0.0))
            .align(Align::Center)
            .text(body_text_px(12.5, 400, 1.5)),
        Calendar | DatePicker => NodeStyle::new()
            .background(token("surface.raised"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("lg"))
            .padding(all_edges(16.0))
            .gap(px(12.0))
            .shadow(ShadowRef::Elevation(1))
            .text(body_text("sm", 400, 1.4)),
        Carousel => NodeStyle::new()
            .foreground(token("text.primary"))
            .border(no_border())
            .radius(radius_tok("lg"))
            .gap(px(8.0))
            .overflow(Overflow::Hidden),
        Chart => NodeStyle::new()
            .background(token("surface.raised"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(16.0))
            .gap(px(8.0))
            .text(body_text("sm", 400, 1.4)),
        CodeViewer => NodeStyle::new()
            .background(token("syntax.bg"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(16.0))
            .gap(px(4.0))
            .overflow(Overflow::Auto)
            .text(mono_text("sm", 400, 1.6)),
        ExpansionTile => NodeStyle::new()
            .foreground(token("text.primary"))
            .border(bottom_border("border.default"))
            .padding(edges(12.0, 12.0))
            .gap(px(8.0))
            .with_width(Dimension::Percent(100.0))
            .cursor(Cursor::Pointer)
            .text(body_text("base", 500, 1.4))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("surface.hover")),
            )
            .state(StyleState::Focused, focus_style())
            .state(StyleState::Disabled, disabled_style()),
        TreeView => NodeStyle::new()
            .foreground(token("text.primary"))
            .padding(all_edges(4.0))
            .gap(px(2.0))
            .text(body_text("sm", 400, 1.4)),
        Stepper => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(12.0))
            .align(Align::Start)
            .text(body_text("sm", 400, 1.5)),
        Timeline => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(12.0))
            .text(body_text("sm", 400, 1.5)),
        Statistic => NodeStyle::new()
            .background(token("surface.raised"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("lg"))
            .padding(all_edges(16.0))
            .gap(px(4.0))
            .text(body_text("sm", 400, 1.4)),
        Heatmap => NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(12.0))
            .gap(px(4.0))
            .text(body_text("xs", 400, 1.3)),
        Upload => NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.primary"))
            .border(no_border())
            .radius(radius_tok("lg"))
            .padding(all_edges(24.0))
            .gap(px(8.0))
            .align(Align::Center)
            .justify(Justify::Center)
            .cursor(Cursor::Pointer)
            .text(body_text("sm", 400, 1.5))
            .state(
                StyleState::Dragging,
                NodeStyle::new().background(token("surface.hover")),
            )
            .state(
                StyleState::DropTarget,
                NodeStyle::new().background(token("surface.hover")),
            )
            .state(StyleState::Focused, NodeStyle::new())
            .state(StyleState::Invalid, NodeStyle::new())
            .state(StyleState::Disabled, disabled_style()),
        Rating => NodeStyle::new()
            .foreground(token("text.primary"))
            .gap(px(2.0))
            .align(Align::Center),
        SegmentedButton => NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.secondary"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .padding(all_edges(2.0))
            .gap(px(2.0))
            .justify(Justify::Center)
            .align(Align::Center)
            .cursor(Cursor::Default)
            .text(body_text_px(12.5, 500, 1.4))
            .state(StyleState::Disabled, NodeStyle::new().opacity(0.45)),
        LoadingOverlay => NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.secondary"))
            .border(border("border.default"))
            .radius(radius_tok("lg"))
            .padding(all_edges(24.0))
            .gap(px(12.0))
            .min_height(px(120.0))
            .align(Align::Center)
            .justify(Justify::Center)
            .text(body_text("sm", 400, 1.5)),
        Scrollbar => NodeStyle::new()
            .background(token("surface.active"))
            .border(no_border())
            .radius(Radius::Uniform(999.0))
            .with_width(px(8.0))
            .min_height(px(24.0))
            .padding(all_edges(0.0))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("text.muted")),
            )
            .state(
                StyleState::Dragging,
                NodeStyle::new().background(token("text.secondary")),
            ),
        Icon => NodeStyle::new()
            .foreground(token("text.primary"))
            .with_width(px(18.0))
            .with_height(px(18.0))
            .gap(px(0.0)),
        Image => NodeStyle::new()
            .background(token("surface.subtle"))
            .border(no_border())
            .radius(radius_tok("md"))
            .overflow(Overflow::Hidden),
        Map | WebView | Video | Canvas => NodeStyle::new()
            .background(token("surface.subtle"))
            .border(border("border.default"))
            .radius(radius_tok("md"))
            .overflow(Overflow::Hidden),
        Scroll => NodeStyle::new().overflow(Overflow::Auto),
        Stack | Positioned | Grid | Wrap | Padding | Spacer => NodeStyle::new(),
    }
}

/// All 67 component documentation entries and the primary Trel [`trel_core::Role`] that
/// renders each one. Composite entries (for example `data-table` or
/// `button-group`) compose the mapped role with layout primitives and
/// [`NodeStyle`] variants/sizes.
pub const COMPONENT_CATALOG: &[(&str, trel_core::Role)] = &[
    ("button", trel_core::Role::Button),
    ("button-group", trel_core::Role::Row),
    ("input", trel_core::Role::TextInput),
    ("textarea", trel_core::Role::Textarea),
    ("input-group", trel_core::Role::Stack),
    ("input-otp", trel_core::Role::OtpInput),
    ("label", trel_core::Role::Text),
    ("field", trel_core::Role::FormField),
    ("checkbox", trel_core::Role::Checkbox),
    ("radio-group", trel_core::Role::List),
    ("switch", trel_core::Role::Switch),
    ("slider", trel_core::Role::Slider),
    ("select", trel_core::Role::Combobox),
    ("native-select", trel_core::Role::Combobox),
    ("combobox", trel_core::Role::Combobox),
    ("calendar", trel_core::Role::Calendar),
    ("date-picker", trel_core::Role::DatePicker),
    ("command", trel_core::Role::CommandPalette),
    ("toggle", trel_core::Role::Button),
    ("toggle-group", trel_core::Role::SegmentedButton),
    ("badge", trel_core::Role::Badge),
    ("avatar", trel_core::Role::Avatar),
    ("alert", trel_core::Role::Banner),
    ("card", trel_core::Role::Card),
    ("separator", trel_core::Role::Separator),
    ("skeleton", trel_core::Role::Skeleton),
    ("spinner", trel_core::Role::Spinner),
    ("progress", trel_core::Role::Progress),
    ("empty", trel_core::Role::Empty),
    ("kbd", trel_core::Role::Tag),
    ("item", trel_core::Role::ListItem),
    ("table", trel_core::Role::Table),
    ("data-table", trel_core::Role::Table),
    ("chart", trel_core::Role::Chart),
    ("carousel", trel_core::Role::Carousel),
    ("code-block", trel_core::Role::CodeViewer),
    ("typography", trel_core::Role::Heading),
    ("direction", trel_core::Role::Stack),
    ("aspect-ratio", trel_core::Role::Positioned),
    ("accordion", trel_core::Role::ExpansionTile),
    ("collapsible", trel_core::Role::ExpansionTile),
    ("tabs", trel_core::Role::TabList),
    ("breadcrumb", trel_core::Role::Breadcrumb),
    ("navigation-menu", trel_core::Role::NavigationBar),
    ("menubar", trel_core::Role::NavigationBar),
    ("pagination", trel_core::Role::Pagination),
    ("sidebar", trel_core::Role::NavigationDrawer),
    ("resizable", trel_core::Role::Row),
    ("scroll-area", trel_core::Role::Scroll),
    ("dialog", trel_core::Role::Dialog),
    ("alert-dialog", trel_core::Role::ConfirmDialog),
    ("sheet", trel_core::Role::BottomSheet),
    ("drawer", trel_core::Role::Drawer),
    ("popover", trel_core::Role::Popover),
    ("hover-card", trel_core::Role::HoverCard),
    ("dropdown-menu", trel_core::Role::PopupMenu),
    ("context-menu", trel_core::Role::ContextMenu),
    ("tooltip", trel_core::Role::Tooltip),
    ("toast", trel_core::Role::Toast),
    ("sonner", trel_core::Role::Toast),
    ("attachment", trel_core::Role::Upload),
    ("bubble", trel_core::Role::Text),
    ("marker", trel_core::Role::Timeline),
    ("message", trel_core::Role::Row),
    ("message-scroller", trel_core::Role::Scroll),
    ("questionnaire", trel_core::Role::Form),
    ("trace", trel_core::Role::Timeline),
];

/// Resolves a component documentation entry name to its primary Trel role.
pub fn component_role(name: &str) -> Option<trel_core::Role> {
    COMPONENT_CATALOG
        .iter()
        .find(|(component, _)| *component == name)
        .map(|(_, role)| *role)
}

/// The default `NodeStyle` for a semantic role (Trel Zinc visual baseline).
pub fn role_default_style(role: trel_core::Role) -> NodeStyle {
    role_default_style_impl(role)
}

/// Variant overlay for a role (`default`, `secondary`, `destructive`, `outline`,
/// `ghost`, `link`, ...). Unknown variant names resolve to an empty overlay.
pub fn variant_style(role: trel_core::Role, variant: &str) -> NodeStyle {
    use trel_core::Role::*;
    let variant = variant.to_ascii_lowercase();
    if role == IconButton && matches!(variant.as_str(), "default" | "primary") {
        return NodeStyle::new()
            .background(token("accent.default"))
            .foreground(token("accent.ink"))
            .border(transparent_border())
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("accent.hover")),
            )
            .state(
                StyleState::Pressed,
                NodeStyle::new()
                    .background(token("accent.hover"))
                    .opacity(0.9),
            )
            .state(StyleState::Focused, focus_style())
            .state(StyleState::Disabled, disabled_style());
    }
    match role {
        Button | IconButton => match variant.as_str() {
            "default" | "primary" | "" => NodeStyle::new(),
            "destructive" | "danger" => NodeStyle::new()
                .background(token("status.danger.solid"))
                .foreground(token("status.danger.on_solid"))
                .border(border("status.danger.solid"))
                .state(
                    StyleState::Hover,
                    NodeStyle::new()
                        .background(token("status.danger.solid"))
                        .opacity(0.9),
                )
                .state(
                    StyleState::Pressed,
                    NodeStyle::new()
                        .background(token("status.danger.solid"))
                        .opacity(0.85),
                )
                .state(StyleState::Focused, focus_style())
                .state(StyleState::Disabled, disabled_style()),
            "outline" => NodeStyle::new()
                .background(token("surface.canvas"))
                .foreground(token("text.primary"))
                .border(border("border.default"))
                .state(
                    StyleState::Hover,
                    NodeStyle::new().background(token("surface.hover")),
                )
                .state(
                    StyleState::Pressed,
                    NodeStyle::new().background(token("surface.active")),
                )
                .state(StyleState::Focused, focus_style())
                .state(
                    StyleState::Invalid,
                    NodeStyle::new().border(border("status.danger.solid")),
                )
                .state(StyleState::Disabled, disabled_style()),
            "secondary" => NodeStyle::new()
                .background(token("surface.subtle"))
                .foreground(token("text.primary"))
                .border(border("border.default"))
                .shadow(ShadowRef::None)
                .state(
                    StyleState::Hover,
                    NodeStyle::new()
                        .background(token("surface.hover"))
                        .border(border("border.default")),
                )
                .state(
                    StyleState::Pressed,
                    NodeStyle::new()
                        .background(token("surface.hover"))
                        .border(border("border.default")),
                )
                .state(StyleState::Focused, focus_style())
                .state(StyleState::Disabled, disabled_style()),
            "ghost" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .foreground(token("text.primary"))
                .border(no_border())
                .state(
                    StyleState::Hover,
                    NodeStyle::new().background(token("surface.hover")),
                )
                .state(
                    StyleState::Pressed,
                    NodeStyle::new().background(token("surface.active")),
                )
                .state(StyleState::Focused, focus_style())
                .state(StyleState::Disabled, disabled_style()),
            "link" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .foreground(token("text.link"))
                .border(no_border())
                .text(TextStyle {
                    underline: Some(true),
                    ..TextStyle::default()
                })
                .state(
                    StyleState::Hover,
                    NodeStyle::new()
                        .background(token("accent.default").with_alpha(0.0))
                        .foreground(token("text.link")),
                )
                .state(
                    StyleState::Pressed,
                    NodeStyle::new()
                        .background(token("accent.default").with_alpha(0.0))
                        .opacity(0.8),
                )
                .state(StyleState::Focused, focus_style())
                .state(StyleState::Disabled, disabled_style()),
            _ => NodeStyle::new(),
        },
        Card => match variant.as_str() {
            "default" | "" => NodeStyle::new(),
            "plain" => NodeStyle::new()
                .border(no_border())
                .shadow(ShadowRef::None)
                .padding(all_edges(0.0))
                .gap(px(0.0)),
            "outlined" => NodeStyle::new().shadow(ShadowRef::None),
            "elevated" => NodeStyle::new()
                .border(no_border())
                .shadow(ShadowRef::Elevation(2)),
            "ghost" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(no_border())
                .shadow(ShadowRef::None),
            "secondary" | "muted" => NodeStyle::new().background(token("surface.subtle")),
            "interactive" => NodeStyle::new()
                .cursor(Cursor::Pointer)
                .state(
                    StyleState::Hover,
                    NodeStyle::new()
                        .border(border("border.strong"))
                        .shadow(ShadowRef::Elevation(2)),
                )
                .state(
                    StyleState::Pressed,
                    NodeStyle::new().background(token("surface.hover")),
                )
                .state(
                    StyleState::Selected,
                    NodeStyle::new()
                        .border(border("border.focus"))
                        .background(token("surface.selected")),
                )
                .state(StyleState::Dragging, NodeStyle::new().opacity(0.6))
                .state(
                    StyleState::DropTarget,
                    NodeStyle::new()
                        .border(border("border.focus"))
                        .background(token("surface.selected")),
                ),
            _ => NodeStyle::new(),
        },
        Badge | Tag | Chip => match variant.as_str() {
            "" | "default" | "primary" => NodeStyle::new()
                .background(token("accent.default"))
                .foreground(token("accent.ink"))
                .border(transparent_border()),
            "secondary" => NodeStyle::new()
                .background(token("surface.subtle"))
                .foreground(token("text.primary"))
                .border(transparent_border()),
            "destructive" | "danger" => NodeStyle::new()
                .background(token("status.danger.solid"))
                .foreground(token("status.danger.on_solid"))
                .border(border("status.danger.solid")),
            "outline" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .foreground(token("text.primary"))
                .border(border("border.default")),
            "success" => NodeStyle::new()
                .background(token("status.success.bg"))
                .foreground(token("status.success.fg"))
                .border(border("status.success.border")),
            "warning" => NodeStyle::new()
                .background(token("status.warning.bg"))
                .foreground(token("status.warning.fg"))
                .border(border("status.warning.border")),
            "info" => NodeStyle::new()
                .background(token("status.info.bg"))
                .foreground(token("status.info.fg"))
                .border(border("status.info.border")),
            "muted" => NodeStyle::new()
                .background(token("surface.subtle"))
                .foreground(token("text.muted"))
                .border(transparent_border()),
            "ghost" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .foreground(token("text.secondary"))
                .border(transparent_border()),
            "link" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .foreground(token("text.link"))
                .border(transparent_border())
                .text(TextStyle {
                    underline: Some(true),
                    ..TextStyle::default()
                }),
            _ => NodeStyle::new(),
        },
        Banner | Toast => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "info" => NodeStyle::new()
                .background(token("status.info.bg"))
                .foreground(token("status.info.fg"))
                .border(border("status.info.border")),
            "success" => NodeStyle::new()
                .background(token("status.success.bg"))
                .foreground(token("status.success.fg"))
                .border(border("status.success.border")),
            "warning" => NodeStyle::new()
                .background(token("status.warning.bg"))
                .foreground(token("status.warning.fg"))
                .border(border("status.warning.border")),
            "danger" | "destructive" => NodeStyle::new()
                .background(token("status.danger.bg"))
                .foreground(token("status.danger.fg"))
                .border(border("status.danger.border")),
            _ => NodeStyle::new(),
        },
        Status => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "info" => NodeStyle::new().foreground(token("status.info.fg")),
            "success" => NodeStyle::new().foreground(token("status.success.fg")),
            "warning" => NodeStyle::new().foreground(token("status.warning.fg")),
            "danger" | "destructive" | "error" => {
                NodeStyle::new().foreground(token("status.danger.fg"))
            }
            "muted" => NodeStyle::new().foreground(token("text.muted")),
            _ => NodeStyle::new(),
        },
        Text => match variant.as_str() {
            "" | "default" | "body" => NodeStyle::new(),
            "muted" => NodeStyle::new().foreground(token("text.muted")),
            "secondary" => NodeStyle::new().foreground(token("text.secondary")),
            "lead" => NodeStyle::new()
                .foreground(token("text.secondary"))
                .text(body_text("lg", 400, 1.6)),
            "small" => NodeStyle::new().text(body_text("xs", 400, 1.4)),
            "mono" => NodeStyle::new().text(mono_text("sm", 400, 1.5)),
            "link" => NodeStyle::new()
                .foreground(token("text.link"))
                .text(TextStyle {
                    underline: Some(true),
                    ..TextStyle::default()
                }),
            "danger" | "destructive" | "error" => {
                NodeStyle::new().foreground(token("status.danger.fg"))
            }
            "blockquote" => NodeStyle::new()
                .foreground(token("text.secondary"))
                .text(TextStyle {
                    italic: Some(true),
                    ..body_text("base", 400, 1.6)
                }),
            _ => NodeStyle::new(),
        },
        Heading => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "h1" => NodeStyle::new().text(TextStyle {
                font_family: Some("display".into()),
                font_size: Some(FontSize::Scale("2xl".into())),
                font_weight: Some(700),
                line_height: Some(LineHeight::Multiple(1.2)),
                ..TextStyle::default()
            }),
            "h2" => NodeStyle::new().text(TextStyle {
                font_family: Some("display".into()),
                font_size: Some(FontSize::Scale("xl".into())),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.3)),
                ..TextStyle::default()
            }),
            "h3" => NodeStyle::new().text(TextStyle {
                font_family: Some("display".into()),
                font_size: Some(FontSize::Scale("lg".into())),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.35)),
                ..TextStyle::default()
            }),
            "h4" => NodeStyle::new().text(TextStyle {
                font_family: Some("display".into()),
                font_size: Some(FontSize::Scale("base".into())),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.4)),
                ..TextStyle::default()
            }),
            "muted" => NodeStyle::new().foreground(token("text.muted")),
            _ => NodeStyle::new(),
        },
        TextInput | Search | NumberInput | MaskedInput | TagInput | OtpInput | Textarea
        | RichText | Combobox | MultiSelect | DatePicker | TimePicker | ColorPicker => {
            match variant.as_str() {
                "" | "default" | "outline" => NodeStyle::new(),
                "filled" => NodeStyle::new()
                    .background(token("surface.subtle"))
                    .border(transparent_border()),
                "ghost" => NodeStyle::new()
                    .background(token("surface.canvas").with_alpha(0.0))
                    .border(no_border()),
                "destructive" | "danger" | "invalid" => {
                    NodeStyle::new().border(border("status.danger.solid"))
                }
                _ => NodeStyle::new(),
            }
        }
        TabList => match variant.as_str() {
            "" | "default" | "pills" => NodeStyle::new(),
            "line" | "underline" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(bottom_border("border.default"))
                .radius(Radius::Uniform(0.0))
                .padding(all_edges(0.0))
                .gap(px(4.0)),
            "ghost" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(no_border()),
            _ => NodeStyle::new(),
        },
        Tab => match variant.as_str() {
            "" | "default" | "pills" => NodeStyle::new(),
            "line" | "underline" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .border(no_border())
                .radius(Radius::Uniform(0.0))
                .with_height(px(36.0))
                .padding(edges(12.0, 8.0))
                .state(
                    StyleState::Hover,
                    NodeStyle::new().background(token("surface.hover")),
                )
                .state(
                    StyleState::Selected,
                    NodeStyle::new()
                        .background(token("accent.default").with_alpha(0.0))
                        .shadow(ShadowRef::None)
                        .border(border_side(
                            "border.focus",
                            2.0,
                            sides(false, false, true, false),
                        )),
                ),
            "ghost" => NodeStyle::new()
                .background(token("accent.default").with_alpha(0.0))
                .border(no_border()),
            _ => NodeStyle::new(),
        },
        Separator => match variant.as_str() {
            "" | "default" | "horizontal" => NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(px(1.0)),
            "vertical" => NodeStyle::new()
                .with_width(px(1.0))
                .with_height(Dimension::Percent(100.0)),
            "strong" => NodeStyle::new().background(token("border.strong")),
            "subtle" => NodeStyle::new().background(token("border.default").with_alpha(0.6)),
            _ => NodeStyle::new(),
        },
        Progress => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "success" => NodeStyle::new().foreground(token("status.success.solid")),
            "warning" => NodeStyle::new().foreground(token("status.warning.solid")),
            "danger" | "destructive" | "error" => {
                NodeStyle::new().foreground(token("status.danger.solid"))
            }
            "info" => NodeStyle::new().foreground(token("status.info.solid")),
            _ => NodeStyle::new(),
        },
        Spinner | RefreshIndicator => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "primary" => NodeStyle::new().foreground(token("accent.default")),
            "muted" => NodeStyle::new().foreground(token("text.muted")),
            "inverse" => NodeStyle::new().foreground(token("text.inverse")),
            "danger" | "destructive" | "error" => {
                NodeStyle::new().foreground(token("status.danger.solid"))
            }
            "success" => NodeStyle::new().foreground(token("status.success.solid")),
            _ => NodeStyle::new(),
        },
        Dialog | ConfirmDialog | Drawer | BottomSheet => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "destructive" | "danger" => NodeStyle::new().border(border("status.danger.border")),
            "sheet" => NodeStyle::new().radius(radius_tok("lg")),
            _ => NodeStyle::new(),
        },
        Tooltip => match variant.as_str() {
            "" | "default" | "inverse" => NodeStyle::new(),
            "light" => NodeStyle::new()
                .background(token("surface.overlay"))
                .foreground(token("text.primary"))
                .border(border("border.default"))
                .shadow(ShadowRef::Elevation(2)),
            _ => NodeStyle::new(),
        },
        Calendar => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "plain" | "ghost" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(no_border())
                .shadow(ShadowRef::None),
            _ => NodeStyle::new(),
        },
        Chart => match variant.as_str() {
            "" | "default" | "card" => NodeStyle::new(),
            "plain" | "minimal" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(no_border())
                .padding(all_edges(0.0)),
            _ => NodeStyle::new(),
        },
        CodeViewer => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "plain" | "minimal" => NodeStyle::new().border(no_border()).padding(all_edges(0.0)),
            _ => NodeStyle::new(),
        },
        Empty => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "plain" => NodeStyle::new().border(no_border()).padding(all_edges(0.0)),
            _ => NodeStyle::new(),
        },
        Upload => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "plain" => NodeStyle::new().border(no_border()),
            "solid" => NodeStyle::new().background(token("surface.subtle")),
            _ => NodeStyle::new(),
        },
        ListItem => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "muted" => NodeStyle::new().foreground(token("text.secondary")),
            "destructive" | "danger" => NodeStyle::new()
                .foreground(token("status.danger.fg"))
                .state(
                    StyleState::Hover,
                    NodeStyle::new().background(token("status.danger.bg")),
                ),
            "outline" => NodeStyle::new().border(border("border.default")),
            _ => NodeStyle::new(),
        },
        Table => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "bordered" => NodeStyle::new()
                .border(border("border.default"))
                .radius(radius_tok("md")),
            "borderless" | "plain" => NodeStyle::new()
                .border(no_border())
                .radius(Radius::Uniform(0.0)),
            _ => NodeStyle::new(),
        },
        Row => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "selected" => NodeStyle::new().background(token("surface.selected")),
            "striped" => NodeStyle::new().background(token("surface.subtle").with_alpha(0.5)),
            _ => NodeStyle::new(),
        },
        Cell | ColumnHeader => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "end" | "right" => NodeStyle::new().text(TextStyle {
                text_align: Some(TextAlign::End),
                ..TextStyle::default()
            }),
            "center" => NodeStyle::new().text(TextStyle {
                text_align: Some(TextAlign::Center),
                ..TextStyle::default()
            }),
            "muted" => NodeStyle::new().foreground(token("text.muted")),
            _ => NodeStyle::new(),
        },
        FormField => match variant.as_str() {
            "" | "default" | "vertical" => NodeStyle::new(),
            "horizontal" | "inline" => NodeStyle::new()
                .justify(Justify::SpaceBetween)
                .align(Align::Center),
            _ => NodeStyle::new(),
        },
        NavigationDrawer | NavigationRail => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "floating" => NodeStyle::new()
                .border(border(border_token_for_sidebar()))
                .radius(radius_tok("lg"))
                .margin(all_edges(8.0))
                .shadow(ShadowRef::Elevation(1)),
            "inset" => NodeStyle::new().border(no_border()),
            _ => NodeStyle::new(),
        },
        NavigationBar | AppBar | Toolbar => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "floating" => NodeStyle::new()
                .border(border("border.default"))
                .radius(radius_tok("lg"))
                .margin(all_edges(8.0))
                .shadow(ShadowRef::Elevation(1)),
            "ghost" | "transparent" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(no_border()),
            _ => NodeStyle::new(),
        },
        SegmentedButton => match variant.as_str() {
            "" | "default" | "ghost" => NodeStyle::new(),
            "outline" => NodeStyle::new().border(border("border.default")),
            "secondary" => NodeStyle::new()
                .background(token("surface.subtle"))
                .border(transparent_border()),
            _ => NodeStyle::new(),
        },
        ExpansionTile => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "ghost" => NodeStyle::new().border(no_border()),
            "outline" => NodeStyle::new()
                .border(border("border.default"))
                .radius(radius_tok("md")),
            _ => NodeStyle::new(),
        },
        Statistic => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "plain" | "ghost" => NodeStyle::new()
                .background(token("surface.canvas").with_alpha(0.0))
                .border(no_border()),
            _ => NodeStyle::new(),
        },
        List => match variant.as_str() {
            "" | "default" => NodeStyle::new(),
            "bordered" => NodeStyle::new().border(border("border.default")),
            _ => NodeStyle::new(),
        },
        _ => NodeStyle::new(),
    }
}

/// Size overlay for a role (`xs`, `sm`, `md`/`default`, `lg`, `icon`, ...).
/// Unknown size names resolve to an empty overlay.
pub fn size_style(role: trel_core::Role, size: &str) -> NodeStyle {
    // (see tests at the bottom for layering expectations)
    use trel_core::Role::*;
    let size = size.to_ascii_lowercase();
    match role {
        Button => match size.as_str() {
            "xs" => NodeStyle::new()
                .with_height(px(24.0))
                .padding(edges(8.0, 2.0))
                .gap(px(4.0))
                .text(TextStyle {
                    font_size: Some(FontSize::Scale("xs".into())),
                    ..TextStyle::default()
                }),
            "sm" => NodeStyle::new()
                .with_height(px(32.0))
                .padding(edges(12.0, 4.0))
                .gap(px(8.0))
                .text(body_text_px(13.0, 500, 1.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new()
                .with_height(px(40.0))
                .padding(edges(24.0, 8.0))
                .gap(px(8.0)),
            "icon" => NodeStyle::new()
                .with_width(px(36.0))
                .with_height(px(36.0))
                .padding(all_edges(0.0)),
            "icon-xs" => NodeStyle::new()
                .with_width(px(24.0))
                .with_height(px(24.0))
                .padding(all_edges(0.0)),
            "icon-sm" => NodeStyle::new()
                .with_width(px(32.0))
                .with_height(px(32.0))
                .padding(all_edges(0.0)),
            "icon-lg" => NodeStyle::new()
                .with_width(px(40.0))
                .with_height(px(40.0))
                .padding(all_edges(0.0)),
            _ => NodeStyle::new(),
        },
        IconButton => match size.as_str() {
            "xs" | "icon-xs" => NodeStyle::new()
                .with_width(px(24.0))
                .with_height(px(24.0))
                .padding(all_edges(0.0)),
            "sm" | "icon-sm" => NodeStyle::new()
                .with_width(px(32.0))
                .with_height(px(32.0))
                .padding(all_edges(0.0)),
            "lg" | "icon-lg" => NodeStyle::new()
                .with_width(px(40.0))
                .with_height(px(40.0))
                .padding(all_edges(0.0)),
            _ => NodeStyle::new(),
        },
        Textarea => match size.as_str() {
            "sm" => NodeStyle::new().min_height(px(48.0)),
            "lg" => NodeStyle::new().min_height(px(96.0)),
            _ => NodeStyle::new(),
        },
        RichText => match size.as_str() {
            "sm" => NodeStyle::new().min_height(px(64.0)),
            "lg" => NodeStyle::new().min_height(px(160.0)),
            _ => NodeStyle::new(),
        },
        TextInput | Search | NumberInput | MaskedInput | TagInput | OtpInput | Combobox
        | MultiSelect | DatePicker | TimePicker | ColorPicker => match size.as_str() {
            "sm" => NodeStyle::new()
                .with_height(px(32.0))
                .padding(edges(10.0, 4.0)),
            "lg" => NodeStyle::new()
                .with_height(px(40.0))
                .padding(edges(14.0, 6.0)),
            _ => NodeStyle::new(),
        },
        Card => match size.as_str() {
            "sm" => NodeStyle::new().padding(all_edges(16.0)).gap(px(16.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(all_edges(32.0)).gap(px(32.0)),
            _ => NodeStyle::new(),
        },
        Badge | Tag | Chip => match size.as_str() {
            "sm" => NodeStyle::new()
                .radius(radius_tok("sm"))
                .padding(edges(6.0, 1.0))
                .text(TextStyle {
                    font_size: Some(FontSize::Scale("xs".into())),
                    ..TextStyle::default()
                }),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new()
                .radius(radius_tok("md"))
                .padding(edges(10.0, 4.0))
                .text(TextStyle {
                    font_size: Some(FontSize::Scale("sm".into())),
                    ..TextStyle::default()
                }),
            _ => NodeStyle::new(),
        },
        Avatar => match size.as_str() {
            "xs" => NodeStyle::new().with_width(px(20.0)).with_height(px(20.0)),
            "sm" => NodeStyle::new().with_width(px(26.0)).with_height(px(26.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(44.0)).with_height(px(44.0)),
            "xl" => NodeStyle::new().with_width(px(48.0)).with_height(px(48.0)),
            _ => NodeStyle::new(),
        },
        Checkbox | Radio => match size.as_str() {
            "sm" => NodeStyle::new().with_width(px(14.0)).with_height(px(14.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(20.0)).with_height(px(20.0)),
            _ => NodeStyle::new(),
        },
        Switch => match size.as_str() {
            "sm" => NodeStyle::new().with_width(px(28.0)).with_height(px(16.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(44.0)).with_height(px(24.0)),
            _ => NodeStyle::new(),
        },
        Slider => match size.as_str() {
            "sm" => NodeStyle::new().with_height(px(4.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_height(px(8.0)),
            _ => NodeStyle::new(),
        },
        Progress => match size.as_str() {
            "sm" => NodeStyle::new().with_height(px(4.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_height(px(12.0)),
            _ => NodeStyle::new(),
        },
        Skeleton => match size.as_str() {
            "sm" => NodeStyle::new().with_height(px(12.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_height(px(24.0)),
            _ => NodeStyle::new(),
        },
        Spinner | RefreshIndicator => match size.as_str() {
            "xs" => NodeStyle::new().with_width(px(10.0)).with_height(px(10.0)),
            "sm" => NodeStyle::new().with_width(px(14.0)).with_height(px(14.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(26.0)).with_height(px(26.0)),
            "xl" => NodeStyle::new().with_width(px(32.0)).with_height(px(32.0)),
            _ => NodeStyle::new(),
        },
        Icon => match size.as_str() {
            "xs" => NodeStyle::new().with_width(px(12.0)).with_height(px(12.0)),
            "sm" => NodeStyle::new().with_width(px(14.0)).with_height(px(14.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(22.0)).with_height(px(22.0)),
            "xl" => NodeStyle::new().with_width(px(24.0)).with_height(px(24.0)),
            _ => NodeStyle::new(),
        },
        SegmentedButton => match size.as_str() {
            "sm" => NodeStyle::new()
                .with_height(px(32.0))
                .padding(edges(10.0, 4.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new()
                .with_height(px(40.0))
                .padding(edges(16.0, 8.0)),
            _ => NodeStyle::new(),
        },
        ListItem => match size.as_str() {
            "sm" => NodeStyle::new().padding(edges(8.0, 6.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(edges(16.0, 12.0)),
            _ => NodeStyle::new(),
        },
        Cell | ColumnHeader => match size.as_str() {
            "sm" => NodeStyle::new().padding(edges(6.0, 6.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(edges(12.0, 12.0)),
            _ => NodeStyle::new(),
        },
        Calendar => match size.as_str() {
            "sm" => NodeStyle::new().padding(all_edges(8.0)).gap(px(6.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(all_edges(16.0)).gap(px(12.0)),
            _ => NodeStyle::new(),
        },
        CodeViewer => match size.as_str() {
            "sm" => NodeStyle::new().padding(all_edges(12.0)).text(TextStyle {
                font_size: Some(FontSize::Scale("xs".into())),
                ..TextStyle::default()
            }),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(all_edges(24.0)),
            _ => NodeStyle::new(),
        },
        Empty => match size.as_str() {
            "sm" => NodeStyle::new().padding(all_edges(16.0)).gap(px(8.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(all_edges(40.0)).gap(px(16.0)),
            _ => NodeStyle::new(),
        },
        Upload => match size.as_str() {
            "sm" => NodeStyle::new().padding(all_edges(16.0)).gap(px(6.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(all_edges(32.0)).gap(px(12.0)),
            _ => NodeStyle::new(),
        },
        Dialog | ConfirmDialog | Drawer | BottomSheet | Toast | Popover | HoverCard | PopupMenu
        | ContextMenu | CommandPalette => match size.as_str() {
            "sm" => NodeStyle::new().padding(all_edges(16.0)).gap(px(12.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().padding(all_edges(32.0)).gap(px(20.0)),
            _ => NodeStyle::new(),
        },
        Tab => match size.as_str() {
            "sm" => NodeStyle::new()
                .with_height(px(28.0))
                .padding(edges(10.0, 4.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new()
                .with_height(px(36.0))
                .padding(edges(16.0, 8.0)),
            _ => NodeStyle::new(),
        },
        NavigationDrawer => match size.as_str() {
            "sm" => NodeStyle::new().with_width(px(208.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(320.0)),
            "icon" => NodeStyle::new()
                .with_width(px(56.0))
                .padding(edges(8.0, 12.0)),
            _ => NodeStyle::new(),
        },
        NavigationRail => match size.as_str() {
            "sm" => NodeStyle::new().with_width(px(48.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(72.0)),
            _ => NodeStyle::new(),
        },
        NavigationBar | AppBar => match size.as_str() {
            "sm" => NodeStyle::new().with_height(px(48.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_height(px(64.0)),
            _ => NodeStyle::new(),
        },
        Toolbar => match size.as_str() {
            "sm" => NodeStyle::new().min_height(px(32.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().min_height(px(48.0)),
            _ => NodeStyle::new(),
        },
        Scrollbar => match size.as_str() {
            "sm" | "thin" => NodeStyle::new().with_width(px(4.0)),
            "md" | "default" | "" => NodeStyle::new(),
            "lg" => NodeStyle::new().with_width(px(12.0)),
            _ => NodeStyle::new(),
        },
        _ => NodeStyle::new(),
    }
}

fn border_token_for_sidebar() -> &'static str {
    "sidebar.border"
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
    fn resolver_propagates_z_index_and_state_overlays() {
        let theme = Theme::zinc();
        let resolver = StyleResolver::new(&theme, ThemeScheme::Light);
        assert_eq!(
            resolver
                .resolve_node(&Node::new("plain", Role::Stack, "Plain"))
                .z_index,
            None
        );

        let node = Node::new("overlay", Role::Stack, "Overlay").style(
            NodeStyle::new()
                .z_index(12)
                .state(StyleState::Hover, NodeStyle::new().z_index(30)),
        );
        let compiled = resolver.resolve_node(&node);
        assert_eq!(compiled.z_index, Some(12));
        assert_eq!(
            compiled.state(StyleState::Hover).and_then(|s| s.z_index),
            Some(30)
        );

        let hovered = node.clone().hovered(true);
        assert_eq!(resolver.resolve_node(&hovered).z_index, Some(30));

        let merged = resolver.resolve(
            Role::Stack,
            None,
            None,
            &NodeState::default(),
            Some(&NodeStyle::new().z_index(-3)),
        );
        assert_eq!(merged.z_index, Some(-3));
    }

    #[test]
    fn resolver_resolves_tokens_alpha_dimensions_radius_shadow_and_text() {
        let theme = Theme::zinc();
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
        let theme = Theme::zinc();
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
    fn zinc_theme_is_available_by_name_with_light_and_dark_pairs() {
        let zinc = Theme::builtin("zinc").expect("builtin theme");
        assert_eq!(zinc.get("--surface-canvas"), Some("#FFFFFF"));
        assert_eq!(zinc.get_dark("--surface-canvas"), Some("#09090B"));
        assert_eq!(zinc.get("--radius-base"), Some("10px"));
        assert_eq!(zinc.get("--text-primary"), Some("#09090B"));
        assert_eq!(zinc.get_dark("--text-primary"), Some("#FAFAFA"));
        assert_eq!(zinc.get("--status-danger-solid"), Some("#EF4444"));
        assert_eq!(zinc.get_dark("--status-danger-solid"), Some("#EF4444"));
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

    fn merged_style(role: Role, variant: Option<&str>, size: Option<&str>) -> NodeStyle {
        let mut style = role_default_style(role);
        if let Some(variant) = variant {
            style.merge_from(&variant_style(role, variant));
        }
        if let Some(size) = size {
            style.merge_from(&size_style(role, size));
        }
        style
    }

    fn assert_style_valid_on_all_themes(role: Role, style: &NodeStyle, context: &str) {
        for (label, theme) in [
            ("zinc", Theme::zinc()),
            ("light", Theme::light()),
            ("dark", Theme::dark()),
        ] {
            let diagnostics = style.validate(role, Some(&theme));
            assert!(
                diagnostics.is_empty(),
                "{role:?} {context} on {label}: {diagnostics:?}"
            );
        }
    }

    #[test]
    fn component_catalog_list_covers_all_67_entries() {
        assert_eq!(COMPONENT_CATALOG.len(), 67);
        let mut names: Vec<&str> = COMPONENT_CATALOG.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 67);
        for (name, role) in COMPONENT_CATALOG {
            assert_eq!(component_role(name), Some(*role));
            // Every mapped component has a non-empty baseline or is a raw layout container.
            let style = role_default_style(*role);
            assert_style_valid_on_all_themes(*role, &style, &format!("component {name}"));
        }
        assert_eq!(component_role("not-a-component"), None);
    }

    #[test]
    fn zinc_default_helpers_select_the_complete_zinc_theme() {
        let zinc = Theme::zinc();
        assert_eq!(Theme::zinc_default(), zinc);
        assert_eq!(Theme::default_ui(), zinc);
        for (name, _) in crate::tokens() {
            assert!(zinc.has_token(name), "missing Trel Zinc token {name}");
        }
        assert_eq!(zinc.get("--focus-ring"), Some("rgba(161, 161, 170, 0.5)"));
        assert_eq!(
            zinc.get_dark("--focus-ring"),
            Some("rgba(212, 212, 216, 0.4)")
        );
        assert_eq!(zinc.get("--scrim"), Some("rgba(0, 0, 0, 0.5)"));
        assert_eq!(
            zinc.resolve_token("shadow.focus_halo", false),
            Some("0 0 0 3px rgba(161, 161, 170, 0.5)")
        );
        assert_eq!(zinc.resolve_token("sidebar.ring", false), Some("#A1A1AA"));
        // Effects are themed by zinc instead of leaking Geist blue.
        assert_ne!(
            zinc.get("--accent-halo"),
            Theme::light().get("--accent-halo")
        );
        assert_ne!(
            zinc.get("--accent-soft"),
            Theme::light().get("--accent-soft")
        );
    }

    #[test]
    fn every_role_default_compiles_without_diagnostics() {
        for role in Role::ALL {
            let style = role_default_style(role);
            assert_style_valid_on_all_themes(role, &style, "default");
        }
    }

    #[test]
    fn component_variant_and_size_matrix_compiles_without_diagnostics() {
        let matrix: &[(Role, &[&str], &[&str])] = &[
            (
                Role::Button,
                &[
                    "default",
                    "primary",
                    "secondary",
                    "destructive",
                    "danger",
                    "outline",
                    "ghost",
                    "link",
                ],
                &[
                    "xs", "sm", "md", "default", "lg", "icon", "icon-xs", "icon-sm", "icon-lg",
                ],
            ),
            (
                Role::IconButton,
                &["default", "secondary", "destructive", "outline", "ghost"],
                &["xs", "sm", "md", "lg", "icon"],
            ),
            (
                Role::Badge,
                &[
                    "default",
                    "primary",
                    "secondary",
                    "destructive",
                    "danger",
                    "outline",
                    "success",
                    "warning",
                    "info",
                    "muted",
                    "ghost",
                    "link",
                ],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Tag,
                &["default", "secondary", "destructive", "outline"],
                &["sm", "md", "lg"],
            ),
            (
                Role::Chip,
                &[
                    "default",
                    "secondary",
                    "outline",
                    "success",
                    "warning",
                    "info",
                ],
                &["sm", "md", "lg"],
            ),
            (
                Role::Card,
                &[
                    "default",
                    "plain",
                    "outlined",
                    "elevated",
                    "ghost",
                    "secondary",
                    "muted",
                    "interactive",
                ],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Banner,
                &[
                    "default",
                    "info",
                    "success",
                    "warning",
                    "danger",
                    "destructive",
                ],
                &["sm", "md", "lg"],
            ),
            (
                Role::Toast,
                &[
                    "default",
                    "info",
                    "success",
                    "warning",
                    "danger",
                    "destructive",
                ],
                &["sm", "md", "lg"],
            ),
            (
                Role::Status,
                &["default", "info", "success", "warning", "danger", "muted"],
                &[],
            ),
            (
                Role::Text,
                &[
                    "default",
                    "muted",
                    "secondary",
                    "lead",
                    "small",
                    "mono",
                    "link",
                    "danger",
                    "blockquote",
                ],
                &[],
            ),
            (
                Role::Heading,
                &["default", "h1", "h2", "h3", "h4", "muted"],
                &[],
            ),
            (
                Role::TextInput,
                &["default", "outline", "filled", "ghost", "destructive"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Search,
                &["default", "filled", "ghost"],
                &["sm", "md", "lg"],
            ),
            (
                Role::NumberInput,
                &["default", "filled"],
                &["sm", "md", "lg"],
            ),
            (Role::MaskedInput, &["default"], &["sm", "md", "lg"]),
            (Role::TagInput, &["default"], &["sm", "md", "lg"]),
            (Role::OtpInput, &["default"], &["sm", "md", "lg"]),
            (
                Role::Textarea,
                &["default", "filled", "ghost", "invalid"],
                &["sm", "md", "lg"],
            ),
            (Role::RichText, &["default", "ghost"], &["sm", "md", "lg"]),
            (
                Role::Combobox,
                &["default", "outline", "filled", "ghost"],
                &["sm", "md", "lg"],
            ),
            (
                Role::MultiSelect,
                &["default", "filled"],
                &["sm", "md", "lg"],
            ),
            (
                Role::DatePicker,
                &["default", "outline"],
                &["sm", "md", "lg"],
            ),
            (
                Role::TimePicker,
                &["default", "outline"],
                &["sm", "md", "lg"],
            ),
            (Role::ColorPicker, &["default"], &["sm", "md", "lg"]),
            (
                Role::TabList,
                &["default", "pills", "line", "underline", "ghost"],
                &[],
            ),
            (
                Role::Tab,
                &["default", "pills", "line", "underline", "ghost"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Separator,
                &["default", "horizontal", "vertical", "strong", "subtle"],
                &[],
            ),
            (
                Role::Progress,
                &["default", "success", "warning", "danger", "info"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Spinner,
                &[
                    "default", "primary", "muted", "inverse", "success", "danger",
                ],
                &["xs", "sm", "md", "default", "lg", "xl"],
            ),
            (
                Role::RefreshIndicator,
                &["default", "primary", "muted"],
                &["sm", "md", "lg"],
            ),
            (
                Role::Avatar,
                &["default"],
                &["xs", "sm", "md", "default", "lg", "xl"],
            ),
            (Role::Checkbox, &["default"], &["sm", "md", "lg"]),
            (Role::Radio, &["default"], &["sm", "md", "lg"]),
            (Role::Switch, &["default"], &["sm", "md", "lg"]),
            (Role::Slider, &["default"], &["sm", "md", "lg"]),
            (Role::Skeleton, &["default"], &["sm", "md", "lg"]),
            (
                Role::ListItem,
                &["default", "muted", "destructive", "outline"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Table,
                &["default", "bordered", "borderless", "plain"],
                &[],
            ),
            (Role::Row, &["default", "selected", "striped"], &[]),
            (
                Role::Cell,
                &["default", "end", "center", "muted"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::ColumnHeader,
                &["default", "end", "center", "muted"],
                &["sm", "md", "lg"],
            ),
            (
                Role::FormField,
                &["default", "vertical", "horizontal", "inline"],
                &[],
            ),
            (
                Role::Dialog,
                &["default", "destructive"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::ConfirmDialog,
                &["default", "destructive", "danger"],
                &["sm", "md", "lg"],
            ),
            (Role::Drawer, &["default", "sheet"], &["sm", "md", "lg"]),
            (Role::BottomSheet, &["default"], &["sm", "md", "lg"]),
            (Role::Popover, &["default"], &["sm", "md", "lg"]),
            (Role::HoverCard, &["default"], &["sm", "md", "lg"]),
            (Role::PopupMenu, &["default"], &["sm", "md", "lg"]),
            (Role::ContextMenu, &["default"], &["sm", "md", "lg"]),
            (Role::CommandPalette, &["default"], &["sm", "md", "lg"]),
            (Role::Tooltip, &["default", "inverse", "light"], &[]),
            (
                Role::Calendar,
                &["default", "plain", "ghost"],
                &["sm", "md", "lg"],
            ),
            (Role::Chart, &["default", "card", "plain", "minimal"], &[]),
            (
                Role::CodeViewer,
                &["default", "plain", "minimal"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Empty,
                &["default", "plain"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::Upload,
                &["default", "plain", "solid"],
                &["sm", "md", "default", "lg"],
            ),
            (Role::ExpansionTile, &["default", "ghost", "outline"], &[]),
            (
                Role::NavigationDrawer,
                &["default", "floating", "inset"],
                &["sm", "md", "default", "lg", "icon"],
            ),
            (
                Role::NavigationRail,
                &["default", "floating"],
                &["sm", "md", "lg"],
            ),
            (
                Role::NavigationBar,
                &["default", "floating", "ghost"],
                &["sm", "md", "default", "lg"],
            ),
            (
                Role::AppBar,
                &["default", "floating", "ghost"],
                &["sm", "md", "lg"],
            ),
            (
                Role::Toolbar,
                &["default", "floating", "ghost"],
                &["sm", "md", "lg"],
            ),
            (
                Role::SegmentedButton,
                &["default", "ghost", "outline", "secondary"],
                &["sm", "md", "default", "lg"],
            ),
            (Role::Statistic, &["default", "plain", "ghost"], &[]),
            (Role::List, &["default", "bordered"], &[]),
            (Role::Icon, &["default"], &["xs", "sm", "md", "lg", "xl"]),
            (Role::Scrollbar, &["default"], &["sm", "thin", "md", "lg"]),
        ];

        for (role, variants, sizes) in matrix {
            let mut variants_with_none: Vec<Option<&str>> =
                variants.iter().copied().map(Some).collect();
            variants_with_none.push(None);
            let mut sizes_with_none: Vec<Option<&str>> = sizes.iter().copied().map(Some).collect();
            sizes_with_none.push(None);
            for variant in &variants_with_none {
                for size in &sizes_with_none {
                    let style = merged_style(*role, *variant, *size);
                    let context = format!("variant={variant:?} size={size:?}");
                    assert_style_valid_on_all_themes(*role, &style, &context);
                }
            }
        }
    }

    #[test]
    fn all_boolean_node_states_resolve_for_every_role() {
        let zinc = Theme::zinc();
        let light = StyleResolver::new(&zinc, ThemeScheme::Light);
        let dark = StyleResolver::new(&zinc, ThemeScheme::Dark);

        let mut states = vec![NodeState::default()];
        // Each individual boolean flag toggled on, plus the fully-active state.
        states.push(NodeState {
            focused: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            selected: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            required: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            read_only: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            busy: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            hovered: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            pressed: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            dragging: true,
            ..NodeState::default()
        });
        states.push(NodeState {
            drop_target: true,
            ..NodeState::default()
        });
        let all = NodeState {
            enabled: false,
            focused: true,
            selected: true,
            checked: Some(true),
            expanded: Some(true),
            required: true,
            read_only: true,
            busy: true,
            invalid: Some("bad".into()),
            hovered: true,
            pressed: true,
            dragging: true,
            drop_target: true,
        };
        states.push(all);

        for role in Role::ALL {
            for state in &states {
                let node = Node::new("node", role, "Node").with_state(state.clone());
                let _ = light.resolve_node(&node);
                let _ = dark.resolve_node(&node);
            }
        }
    }

    #[test]
    fn all_boolean_combinations_compile_for_interactive_roles() {
        let zinc = Theme::zinc();
        let light = StyleResolver::new(&zinc, ThemeScheme::Light);
        let dark = StyleResolver::new(&zinc, ThemeScheme::Dark);
        let roles = [
            Role::Button,
            Role::TextInput,
            Role::Checkbox,
            Role::Switch,
            Role::ListItem,
            Role::Dialog,
            Role::Card,
            Role::Row,
            Role::Upload,
            Role::Tab,
        ];
        for bits in 0u16..1024 {
            let state = NodeState {
                enabled: bits & 1 != 0,
                focused: bits & 2 != 0,
                selected: bits & 4 != 0,
                required: bits & 8 != 0,
                read_only: bits & 16 != 0,
                busy: bits & 32 != 0,
                hovered: bits & 64 != 0,
                pressed: bits & 128 != 0,
                dragging: bits & 256 != 0,
                drop_target: bits & 512 != 0,
                checked: None,
                expanded: None,
                invalid: None,
            };
            for role in roles {
                let node = Node::new("node", role, "Node").with_state(state.clone());
                let _ = light.resolve_node(&node);
                let _ = dark.resolve_node(&node);
            }
        }
    }

    #[test]
    fn zinc_resolved_defaults_match_visual_baseline_in_light_and_dark() {
        let theme = Theme::zinc();
        let light = StyleResolver::new(&theme, ThemeScheme::Light);
        let dark = StyleResolver::new(&theme, ThemeScheme::Dark);

        let button = Node::new("b", Role::Button, "Save");
        let compiled = light.resolve_node(&button);
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#18181B").unwrap()
            ))
        );
        assert_eq!(
            compiled.foreground,
            Some(ResolvedColor::parse("#FAFAFA").unwrap())
        );
        assert_eq!(compiled.radius, Some(CompiledRadius::uniform(8.0)));
        assert_eq!(compiled.height, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(
            compiled.text.as_ref().and_then(|t| t.font_size),
            Some(CompiledFontSize::Px(14.0))
        );

        let dark_button = dark.resolve_node(&button);
        assert_eq!(
            dark_button.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#FAFAFA").unwrap()
            ))
        );
        assert_eq!(
            dark_button.foreground,
            Some(ResolvedColor::parse("#18181B").unwrap())
        );

        let input = Node::new("i", Role::TextInput, "Email");
        let compiled = light.resolve_node(&input);
        assert_eq!(compiled.height, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(compiled.radius, Some(CompiledRadius::uniform(8.0)));
        assert_eq!(
            compiled.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#FFFFFF").unwrap()
            ))
        );
        assert_eq!(
            compiled.border.unwrap().color,
            Some(ResolvedColor::parse("#E4E4E7").unwrap())
        );
        let focused = light.resolve(
            Role::TextInput,
            None,
            None,
            &NodeState {
                focused: true,
                ..NodeState::default()
            },
            None,
        );
        assert_eq!(
            focused.shadow.as_ref().map(|s| s.css.as_str()),
            Some("0 0 0 3px rgba(161, 161, 170, 0.5)")
        );
        assert_eq!(
            focused.border.as_ref().and_then(|border| border.color),
            Some(ResolvedColor::parse("#A1A1AA").unwrap())
        );
        let dark_input = dark.resolve_node(&input);
        assert_eq!(
            dark_input.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#09090B").unwrap()
            ))
        );

        let card = light.resolve_node(&Node::new("c", Role::Card, "Card"));
        assert_eq!(card.radius, Some(CompiledRadius::uniform(14.0)));
        assert_eq!(
            card.padding.as_ref().and_then(|p| p.top),
            Some(ResolvedDimension::Px(24.0))
        );

        let dialog = light.resolve_node(&Node::new("d", Role::Dialog, "Dialog"));
        assert_eq!(dialog.radius, Some(CompiledRadius::uniform(10.0)));
        assert_eq!(dialog.max_width, Some(ResolvedDimension::Px(540.0)));

        let checkbox = light.resolve_node(&Node::new("cb", Role::Checkbox, "Accept").with_state(
            NodeState {
                checked: Some(true),
                ..NodeState::default()
            },
        ));
        assert_eq!(
            checkbox.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#18181B").unwrap()
            ))
        );
        assert_eq!(checkbox.width, Some(ResolvedDimension::Px(20.0)));
    }

    #[test]
    fn size_and_variant_layers_match_zinc_geometry() {
        let theme = Theme::zinc();
        let light = StyleResolver::new(&theme, ThemeScheme::Light);
        for (size, height) in [("xs", 24.0), ("sm", 32.0), ("md", 36.0), ("lg", 40.0)] {
            let node = Node::new("b", Role::Button, "Button").size(size);
            let compiled = light.resolve_node(&node);
            assert_eq!(
                compiled.height,
                Some(ResolvedDimension::Px(height)),
                "button size {size}"
            );
        }
        let icon = light.resolve_node(
            &Node::new("b", Role::Button, "Button")
                .size("icon")
                .variant("outline"),
        );
        assert_eq!(icon.width, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(icon.height, Some(ResolvedDimension::Px(36.0)));
        assert_eq!(
            icon.padding.as_ref().and_then(|p| p.left),
            Some(ResolvedDimension::Px(0.0))
        );

        let destructive =
            light.resolve_node(&Node::new("b", Role::Button, "Delete").variant("destructive"));
        assert_eq!(
            destructive.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#EF4444").unwrap()
            ))
        );
        let hovered_destructive = light.resolve(
            Role::Button,
            Some("destructive"),
            None,
            &NodeState {
                hovered: true,
                ..NodeState::default()
            },
            None,
        );
        assert_eq!(
            hovered_destructive.background,
            Some(CompiledBackground::Color(
                ResolvedColor::parse("#EF4444").unwrap()
            ))
        );

        let ghost = light.resolve_node(&Node::new("b", Role::Button, "Ghost").variant("ghost"));
        let Some(CompiledBackground::Color(ghost_bg)) = ghost.background else {
            panic!("ghost button should have a resolved transparent background");
        };
        assert_eq!(ghost_bg.a, 0.0);
    }
}
