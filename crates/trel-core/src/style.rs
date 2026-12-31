//! First-class style data model for semantic nodes.
//!
//! [`NodeStyle`] is renderer-agnostic and serializable. It describes *what* a node
//! should look like using symbolic token references (`ColorRef::Token`), explicit
//! hex colors, dimensions and state overrides. Theme resolution, validation against
//! a concrete token registry and rendering live in `trel-theme` and the renderers.

use crate::props::{PropDiagnostic, PropDiagnosticKind};
use crate::semantic::{Node, NodeState, Role, SemanticTree};
use serde::{Deserialize, Serialize};

/// A color reference: a theme token (optionally with alpha) or an explicit hex value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorRef {
    /// Theme token reference, for example `surface.raised` or `accent.default`.
    Token {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alpha: Option<f32>,
    },
    /// Explicit hex color (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`).
    Hex(String),
}

impl ColorRef {
    pub fn token(name: impl Into<String>) -> Self {
        ColorRef::Token {
            name: name.into(),
            alpha: None,
        }
    }

    pub fn hex(value: impl Into<String>) -> Self {
        ColorRef::Hex(value.into())
    }

    /// Sets an alpha multiplier on a token color.
    pub fn with_alpha(mut self, alpha: f32) -> Self {
        if let ColorRef::Token { alpha: slot, .. } = &mut self {
            *slot = Some(alpha);
        }
        self
    }

    pub fn token_name(&self) -> Option<&str> {
        match self {
            ColorRef::Token { name, .. } => Some(name),
            ColorRef::Hex(_) => None,
        }
    }
}

/// A linear gradient stop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub color: ColorRef,
    /// Position in percent (`0.0..=100.0`).
    pub position: f32,
}

/// Background paint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    Color(ColorRef),
    LinearGradient {
        /// Degrees, `0` = left-to-right, `90` = top-to-bottom.
        angle: f32,
        stops: Vec<GradientStop>,
    },
}

impl From<ColorRef> for Background {
    fn from(value: ColorRef) -> Self {
        Background::Color(value)
    }
}

/// A length that can be a pixel value, a percentage or a theme token.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    Px(f32),
    Percent(f32),
    Token(String),
}

impl Dimension {
    pub fn px(value: f32) -> Self {
        Dimension::Px(value)
    }

    pub fn percent(value: f32) -> Self {
        Dimension::Percent(value)
    }

    pub fn token(name: impl Into<String>) -> Self {
        Dimension::Token(name.into())
    }
}

/// Four-sided edge values (padding/margin/border widths). Missing sides are inherited.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edges<T> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<T>,
}

impl<T> Default for Edges<T> {
    fn default() -> Self {
        Self {
            top: None,
            right: None,
            bottom: None,
            left: None,
        }
    }
}

impl<T: Clone> Edges<T> {
    pub fn all(value: T) -> Self {
        Self {
            top: Some(value.clone()),
            right: Some(value.clone()),
            bottom: Some(value.clone()),
            left: Some(value),
        }
    }

    pub fn xy(x: T, y: T) -> Self {
        Self {
            top: Some(y.clone()),
            right: Some(x.clone()),
            bottom: Some(y),
            left: Some(x),
        }
    }

    pub fn symmetric(horizontal: T, vertical: T) -> Self {
        Self::xy(horizontal, vertical)
    }

    pub fn is_empty(&self) -> bool {
        self.top.is_none() && self.right.is_none() && self.bottom.is_none() && self.left.is_none()
    }
}

/// Which border sides are painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorderSides {
    #[serde(default)]
    pub top: bool,
    #[serde(default)]
    pub right: bool,
    #[serde(default)]
    pub bottom: bool,
    #[serde(default)]
    pub left: bool,
}

impl BorderSides {
    pub const fn all() -> Self {
        Self {
            top: true,
            right: true,
            bottom: true,
            left: true,
        }
    }

    pub const fn none() -> Self {
        Self {
            top: false,
            right: false,
            bottom: false,
            left: false,
        }
    }
}

impl Default for BorderSides {
    fn default() -> Self {
        Self::all()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BorderStyle {
    Solid,
    Dashed,
}

/// A border description. Missing fields inherit from lower style layers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Border {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<BorderStyle>,
    /// Painted sides; omitted means all sides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<BorderSides>,
}

impl Border {
    pub fn all(width: f32, color: ColorRef) -> Self {
        Self {
            width: Some(width),
            color: Some(color),
            style: None,
            sides: None,
        }
    }
}

/// Corner radius: one uniform value, per-corner values, or a theme radius token.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Radius {
    Uniform(f32),
    Token(String),
    Corners {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top_left: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top_right: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom_right: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom_left: Option<f32>,
    },
}

impl Radius {
    pub fn uniform(px: f32) -> Self {
        Radius::Uniform(px)
    }
}

impl From<f32> for Radius {
    fn from(value: f32) -> Self {
        Radius::Uniform(value)
    }
}

/// Shadow / elevation reference.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowRef {
    /// Explicitly no shadow (removes a lower-layer default).
    None,
    /// Elevation token `elevation.0..=3`.
    Elevation(u8),
    /// Named shadow token, for example `elevation.2` or `shadow.whisper`.
    Token(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlignSelf {
    Auto,
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wrap {
    NoWrap,
    Wrap,
    WrapReverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Overflow {
    Visible,
    Hidden,
    Clip,
    Scroll,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cursor {
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    NotAllowed,
    Wait,
    Help,
    Move,
    Crosshair,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontSize {
    /// Named type scale (`xs`, `sm`, `base`, `lg`, `xl`, ...).
    Scale(String),
    Px(f32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineHeight {
    /// Multiplier of the resolved font size.
    Multiple(f32),
    Px(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextTransform {
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Truncate {
    Ellipsis,
    Clamp(u32),
}

/// Text style override for text-bearing nodes and their rendered descendants.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<FontSize>,
    /// Weight in `400..=800`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<LineHeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_transform: Option<TextTransform>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<TextAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncate: Option<Truncate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorRef>,
}

impl TextStyle {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Interactive/visual states with independent style overrides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleState {
    Hover,
    Pressed,
    Focused,
    Selected,
    Disabled,
    Invalid,
    Dragging,
    DropTarget,
}

impl StyleState {
    pub const ALL: [StyleState; 8] = [
        StyleState::Hover,
        StyleState::Pressed,
        StyleState::Focused,
        StyleState::Selected,
        StyleState::Disabled,
        StyleState::Invalid,
        StyleState::Dragging,
        StyleState::DropTarget,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            StyleState::Hover => "hover",
            StyleState::Pressed => "pressed",
            StyleState::Focused => "focused",
            StyleState::Selected => "selected",
            StyleState::Disabled => "disabled",
            StyleState::Invalid => "invalid",
            StyleState::Dragging => "dragging",
            StyleState::DropTarget => "drop_target",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }
}

/// State-specific style overlays. Each overlay only declares the fields it changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StateStyles {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dragging: Option<Box<NodeStyle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop_target: Option<Box<NodeStyle>>,
}

impl StateStyles {
    pub fn get(&self, state: StyleState) -> Option<&NodeStyle> {
        match state {
            StyleState::Hover => self.hover.as_deref(),
            StyleState::Pressed => self.pressed.as_deref(),
            StyleState::Focused => self.focused.as_deref(),
            StyleState::Selected => self.selected.as_deref(),
            StyleState::Disabled => self.disabled.as_deref(),
            StyleState::Invalid => self.invalid.as_deref(),
            StyleState::Dragging => self.dragging.as_deref(),
            StyleState::DropTarget => self.drop_target.as_deref(),
        }
    }

    pub fn set(&mut self, state: StyleState, style: NodeStyle) {
        let slot = match state {
            StyleState::Hover => &mut self.hover,
            StyleState::Pressed => &mut self.pressed,
            StyleState::Focused => &mut self.focused,
            StyleState::Selected => &mut self.selected,
            StyleState::Disabled => &mut self.disabled,
            StyleState::Invalid => &mut self.invalid,
            StyleState::Dragging => &mut self.dragging,
            StyleState::DropTarget => &mut self.drop_target,
        };
        *slot = Some(Box::new(style));
    }

    pub fn is_empty(&self) -> bool {
        StyleState::ALL
            .into_iter()
            .all(|state| self.get(state).is_none())
    }
}

/// First-class node style. Every field is optional; lower layers provide defaults
/// and higher layers override only the fields they declare.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<ColorRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Radius>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<Edges<Dimension>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<Edges<Dimension>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_1: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shrink: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_self: Option<AlignSelf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justify: Option<Justify>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<Wrap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overflow: Option<Overflow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Cursor>,
    /// Stacking order (`z-index`); higher values paint on top. Range `-1000..=1000`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub states: Option<StateStyles>,
}

impl NodeStyle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn background(mut self, color: impl Into<ColorRef>) -> Self {
        self.background = Some(Background::Color(color.into()));
        self
    }

    pub fn foreground(mut self, color: ColorRef) -> Self {
        self.foreground = Some(color);
        self
    }

    pub fn border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }

    pub fn radius(mut self, radius: impl Into<Radius>) -> Self {
        self.radius = Some(radius.into());
        self
    }

    pub fn with_width(mut self, width: Dimension) -> Self {
        self.width = Some(width);
        self
    }

    pub fn with_height(mut self, height: Dimension) -> Self {
        self.height = Some(height);
        self
    }

    pub fn with_radius(mut self, radius: Radius) -> Self {
        self.radius = Some(radius);
        self
    }

    pub fn shadow(mut self, shadow: ShadowRef) -> Self {
        self.shadow = Some(shadow);
        self
    }

    pub fn padding(mut self, padding: Edges<Dimension>) -> Self {
        self.padding = Some(padding);
        self
    }

    pub fn margin(mut self, margin: Edges<Dimension>) -> Self {
        self.margin = Some(margin);
        self
    }

    pub fn min_width(mut self, width: Dimension) -> Self {
        self.min_width = Some(width);
        self
    }

    pub fn max_width(mut self, width: Dimension) -> Self {
        self.max_width = Some(width);
        self
    }

    pub fn min_height(mut self, height: Dimension) -> Self {
        self.min_height = Some(height);
        self
    }

    pub fn max_height(mut self, height: Dimension) -> Self {
        self.max_height = Some(height);
        self
    }

    pub fn gap(mut self, gap: Dimension) -> Self {
        self.gap = Some(gap);
        self
    }

    pub fn grow(mut self, grow: f32) -> Self {
        self.grow = Some(grow);
        self
    }

    pub fn shrink(mut self, shrink: f32) -> Self {
        self.shrink = Some(shrink);
        self
    }

    pub fn flex_1(mut self, flex_1: bool) -> Self {
        self.flex_1 = Some(flex_1);
        self
    }

    pub fn align_self(mut self, align_self: AlignSelf) -> Self {
        self.align_self = Some(align_self);
        self
    }

    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = Some(justify);
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = Some(align);
        self
    }

    pub fn wrap(mut self, wrap: Wrap) -> Self {
        self.wrap = Some(wrap);
        self
    }

    pub fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = Some(overflow);
        self
    }

    pub fn cursor(mut self, cursor: Cursor) -> Self {
        self.cursor = Some(cursor);
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity);
        self
    }

    pub fn z_index(mut self, z_index: i32) -> Self {
        self.z_index = Some(z_index);
        self
    }

    pub fn text(mut self, text: TextStyle) -> Self {
        self.text = Some(text);
        self
    }

    pub fn state(mut self, state: StyleState, style: NodeStyle) -> Self {
        let states = self.states.get_or_insert_with(StateStyles::default);
        states.set(state, style);
        self
    }

    pub fn state_style(&self, state: StyleState) -> Option<&NodeStyle> {
        self.states.as_ref().and_then(|states| states.get(state))
    }

    /// Returns true when no fields are declared.
    pub fn is_empty(&self) -> bool {
        self == &NodeStyle::default()
    }

    /// Merges `overlay` on top of `self` field-by-field. Nested edges/border/text/states
    /// merge their declared fields as well.
    pub fn merge_from(&mut self, overlay: &NodeStyle) {
        if overlay.background.is_some() {
            self.background = overlay.background.clone();
        }
        if overlay.foreground.is_some() {
            self.foreground = overlay.foreground.clone();
        }
        if let Some(border) = &overlay.border {
            self.border = Some(merge_border(self.border.take(), border));
        }
        if overlay.radius.is_some() {
            self.radius = overlay.radius.clone();
        }
        if overlay.shadow.is_some() {
            self.shadow = overlay.shadow.clone();
        }
        if let Some(padding) = &overlay.padding {
            self.padding = Some(merge_edges(self.padding.take(), padding));
        }
        if let Some(margin) = &overlay.margin {
            self.margin = Some(merge_edges(self.margin.take(), margin));
        }
        if overlay.width.is_some() {
            self.width = overlay.width.clone();
        }
        if overlay.height.is_some() {
            self.height = overlay.height.clone();
        }
        if overlay.min_width.is_some() {
            self.min_width = overlay.min_width.clone();
        }
        if overlay.max_width.is_some() {
            self.max_width = overlay.max_width.clone();
        }
        if overlay.min_height.is_some() {
            self.min_height = overlay.min_height.clone();
        }
        if overlay.max_height.is_some() {
            self.max_height = overlay.max_height.clone();
        }
        if overlay.grow.is_some() {
            self.grow = overlay.grow;
        }
        if overlay.flex_1.is_some() {
            self.flex_1 = overlay.flex_1;
        }
        if overlay.shrink.is_some() {
            self.shrink = overlay.shrink;
        }
        if overlay.align_self.is_some() {
            self.align_self = overlay.align_self;
        }
        if overlay.justify.is_some() {
            self.justify = overlay.justify;
        }
        if overlay.align.is_some() {
            self.align = overlay.align;
        }
        if overlay.wrap.is_some() {
            self.wrap = overlay.wrap;
        }
        if overlay.gap.is_some() {
            self.gap = overlay.gap.clone();
        }
        if overlay.opacity.is_some() {
            self.opacity = overlay.opacity;
        }
        if overlay.overflow.is_some() {
            self.overflow = overlay.overflow;
        }
        if overlay.cursor.is_some() {
            self.cursor = overlay.cursor;
        }
        if overlay.z_index.is_some() {
            self.z_index = overlay.z_index;
        }
        if let Some(text) = &overlay.text {
            self.text = Some(merge_text(self.text.take(), text));
        }
        if let Some(states) = &overlay.states {
            let target = self.states.get_or_insert_with(StateStyles::default);
            for state in StyleState::ALL {
                if let Some(style) = states.get(state) {
                    let mut merged = target.get(state).cloned().unwrap_or_default();
                    merged.merge_from(style);
                    target.set(state, merged);
                }
            }
        }
    }

    /// Builds the layered style: `self` (base) overlaid by `overlay`.
    pub fn layered(&self, overlay: &NodeStyle) -> NodeStyle {
        let mut out = self.clone();
        out.merge_from(overlay);
        out
    }

    /// Validates style values. When `tokens` is provided, token references are also
    /// checked against the registry; without it only syntax/ranges are checked.
    pub fn validate(
        &self,
        role: Role,
        tokens: Option<&dyn StyleTokenLookup>,
    ) -> Vec<PropDiagnostic> {
        let mut diagnostics = Vec::new();
        self.validate_into(role, "", tokens, &mut diagnostics);
        diagnostics
    }

    fn validate_into(
        &self,
        role: Role,
        prefix: &str,
        tokens: Option<&dyn StyleTokenLookup>,
        out: &mut Vec<PropDiagnostic>,
    ) {
        let key = |name: &str| {
            if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}.{name}")
            }
        };
        if let Some(background) = &self.background {
            match background {
                Background::Color(color) => {
                    validate_color_ref(role, &key("background"), color, tokens, out)
                }
                Background::LinearGradient { angle, stops } => {
                    if !angle.is_finite() || !(-360.0..=360.0).contains(angle) {
                        out.push(style_range(
                            role,
                            key("background.angle"),
                            angle.to_string(),
                            "a finite angle in -360..=360",
                        ));
                    }
                    if stops.len() < 2 {
                        out.push(style_invalid(
                            role,
                            key("background.stops"),
                            stops.len().to_string(),
                            "at least two gradient stops",
                        ));
                    }
                    for (index, stop) in stops.iter().enumerate() {
                        if !stop.position.is_finite() || !(0.0..=100.0).contains(&stop.position) {
                            out.push(style_range(
                                role,
                                key(&format!("background.stops[{index}].position")),
                                stop.position.to_string(),
                                "a finite position in 0..=100",
                            ));
                        }
                        validate_color_ref(
                            role,
                            &key(&format!("background.stops[{index}].color")),
                            &stop.color,
                            tokens,
                            out,
                        );
                    }
                }
            }
        }
        if let Some(foreground) = &self.foreground {
            validate_color_ref(role, &key("foreground"), foreground, tokens, out);
        }
        if let Some(border) = &self.border {
            if let Some(width) = border.width {
                if !width.is_finite() || !(0.0..=64.0).contains(&width) {
                    out.push(style_range(
                        role,
                        key("border.width"),
                        width.to_string(),
                        "a finite width in 0..=64",
                    ));
                }
            }
            if let Some(color) = &border.color {
                validate_color_ref(role, &key("border.color"), color, tokens, out);
            }
        }
        if let Some(radius) = &self.radius {
            match radius {
                Radius::Uniform(value) => validate_radius(role, &key("radius"), *value, out),
                Radius::Token(token) => {
                    validate_token_name(role, &key("radius"), token, tokens, out)
                }
                Radius::Corners {
                    top_left,
                    top_right,
                    bottom_right,
                    bottom_left,
                } => {
                    for (name, value) in [
                        ("top_left", top_left),
                        ("top_right", top_right),
                        ("bottom_right", bottom_right),
                        ("bottom_left", bottom_left),
                    ] {
                        if let Some(value) = value {
                            validate_radius(role, &key(&format!("radius.{name}")), *value, out);
                        }
                    }
                }
            }
        }
        if let Some(shadow) = &self.shadow {
            match shadow {
                ShadowRef::Elevation(level) if *level > 3 => out.push(style_range(
                    role,
                    key("shadow"),
                    level.to_string(),
                    "an elevation in 0..=3",
                )),
                ShadowRef::Token(token) => {
                    validate_token_name(role, &key("shadow"), token, tokens, out)
                }
                ShadowRef::None | ShadowRef::Elevation(_) => {}
            }
        }
        if let Some(padding) = &self.padding {
            for (name, value) in [
                ("top", &padding.top),
                ("right", &padding.right),
                ("bottom", &padding.bottom),
                ("left", &padding.left),
            ] {
                if let Some(value) = value {
                    validate_dimension(
                        role,
                        &key(&format!("padding.{name}")),
                        value,
                        false,
                        tokens,
                        out,
                    );
                }
            }
        }
        if let Some(margin) = &self.margin {
            for (name, value) in [
                ("top", &margin.top),
                ("right", &margin.right),
                ("bottom", &margin.bottom),
                ("left", &margin.left),
            ] {
                if let Some(value) = value {
                    validate_dimension(
                        role,
                        &key(&format!("margin.{name}")),
                        value,
                        true,
                        tokens,
                        out,
                    );
                }
            }
        }
        for (name, value) in [
            ("width", &self.width),
            ("height", &self.height),
            ("min_width", &self.min_width),
            ("max_width", &self.max_width),
            ("min_height", &self.min_height),
            ("max_height", &self.max_height),
        ] {
            if let Some(value) = value {
                validate_dimension(role, &key(name), value, false, tokens, out);
            }
        }
        for (name, value) in [("grow", self.grow), ("shrink", self.shrink)] {
            if let Some(value) = value {
                if !value.is_finite() || !(0.0..=1000.0).contains(&value) {
                    out.push(style_range(
                        role,
                        key(name),
                        value.to_string(),
                        "a finite value in 0..=1000",
                    ));
                }
            }
        }
        if let Some(gap) = &self.gap {
            validate_dimension(role, &key("gap"), gap, false, tokens, out);
        }
        if let Some(opacity) = self.opacity {
            if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                out.push(style_range(
                    role,
                    key("opacity"),
                    opacity.to_string(),
                    "a finite value in 0..=1",
                ));
            }
        }
        if let Some(z_index) = self.z_index {
            if !(-1000..=1000).contains(&z_index) {
                out.push(style_range(
                    role,
                    key("z_index"),
                    z_index.to_string(),
                    "an integer in -1000..=1000",
                ));
            }
        }
        if let Some(text) = &self.text {
            if !role_supports_text_style(role) {
                out.push(PropDiagnostic {
                    role,
                    kind: PropDiagnosticKind::StyleWarning { key: key("text") },
                    message: format!(
                        "text style on {} has no effect on a non-text role",
                        role.as_str()
                    ),
                });
            }
            if let Some(font_size) = &text.font_size {
                match font_size {
                    FontSize::Scale(scale) => {
                        if scale.is_empty() || scale.len() > 64 {
                            out.push(style_invalid(
                                role,
                                key("text.font_size"),
                                scale.clone(),
                                "a named type scale",
                            ));
                        }
                    }
                    FontSize::Px(px) => {
                        if !px.is_finite() || !(6.0..=512.0).contains(px) {
                            out.push(style_range(
                                role,
                                key("text.font_size"),
                                px.to_string(),
                                "a finite size in 6..=512",
                            ));
                        }
                    }
                }
            }
            if let Some(weight) = text.font_weight {
                if !(400..=800).contains(&weight) {
                    out.push(style_range(
                        role,
                        key("text.font_weight"),
                        weight.to_string(),
                        "a weight in 400..=800",
                    ));
                }
            }
            if let Some(line_height) = &text.line_height {
                match line_height {
                    LineHeight::Multiple(value) => {
                        if !value.is_finite() || !(0.5..=4.0).contains(value) {
                            out.push(style_range(
                                role,
                                key("text.line_height"),
                                value.to_string(),
                                "a finite multiplier in 0.5..=4",
                            ));
                        }
                    }
                    LineHeight::Px(px) => {
                        if !px.is_finite() || !(0.0..=512.0).contains(px) {
                            out.push(style_range(
                                role,
                                key("text.line_height"),
                                px.to_string(),
                                "a finite pixel value in 0..=512",
                            ));
                        }
                    }
                }
            }
            if let Some(spacing) = text.letter_spacing {
                if !spacing.is_finite() || !(-20.0..=100.0).contains(&spacing) {
                    out.push(style_range(
                        role,
                        key("text.letter_spacing"),
                        spacing.to_string(),
                        "a finite value in -20..=100",
                    ));
                }
            }
            if let Some(Truncate::Clamp(lines)) = text.truncate {
                if lines == 0 || lines > 100 {
                    out.push(style_range(
                        role,
                        key("text.truncate"),
                        lines.to_string(),
                        "a line count in 1..=100",
                    ));
                }
            }
            if let Some(color) = &text.color {
                validate_color_ref(role, &key("text.color"), color, tokens, out);
            }
            if let Some(family) = &text.font_family {
                // Font families may be theme font tokens (`display`/`body`/`mono`) or
                // host-registered family names, so only syntax is validated here.
                let valid = !family.is_empty()
                    && family.len() <= 128
                    && family
                        .chars()
                        .all(|ch| !ch.is_control() && ch != ';' && ch != '{' && ch != '}');
                if !valid {
                    out.push(style_invalid(
                        role,
                        key("text.font_family"),
                        family.clone(),
                        "a font token name or registered font family",
                    ));
                }
            }
        }
        if let Some(states) = &self.states {
            for state in StyleState::ALL {
                if let Some(style) = states.get(state) {
                    let nested = key(&format!("states.{}", state.as_str()));
                    style.validate_into(role, &nested, tokens, out);
                }
            }
        }
    }
}

fn validate_radius(role: Role, key: &str, value: f32, out: &mut Vec<PropDiagnostic>) {
    if !value.is_finite() || !(0.0..=1000.0).contains(&value) {
        out.push(style_range(
            role,
            key.to_string(),
            value.to_string(),
            "a finite radius in 0..=1000",
        ));
    }
}

fn validate_dimension(
    role: Role,
    key: &str,
    value: &Dimension,
    allow_negative: bool,
    tokens: Option<&dyn StyleTokenLookup>,
    out: &mut Vec<PropDiagnostic>,
) {
    match value {
        Dimension::Px(px) => {
            let ok = px.is_finite()
                && if allow_negative {
                    (-10_000.0..=10_000.0).contains(px)
                } else {
                    (0.0..=10_000.0).contains(px)
                };
            if !ok {
                out.push(style_range(
                    role,
                    key.to_string(),
                    px.to_string(),
                    if allow_negative {
                        "a finite length in -10000..=10000"
                    } else {
                        "a finite length in 0..=10000"
                    },
                ));
            }
        }
        Dimension::Percent(percent) => {
            let ok = percent.is_finite()
                && if allow_negative {
                    (-1000.0..=1000.0).contains(percent)
                } else {
                    (0.0..=1000.0).contains(percent)
                };
            if !ok {
                out.push(style_range(
                    role,
                    key.to_string(),
                    percent.to_string(),
                    if allow_negative {
                        "a finite percentage in -1000..=1000"
                    } else {
                        "a finite percentage in 0..=1000"
                    },
                ));
            }
        }
        Dimension::Token(token) => validate_token_name(role, key, token, tokens, out),
    }
}

fn validate_color_ref(
    role: Role,
    key: &str,
    color: &ColorRef,
    tokens: Option<&dyn StyleTokenLookup>,
    out: &mut Vec<PropDiagnostic>,
) {
    match color {
        ColorRef::Token { name, alpha } => {
            if let Some(alpha) = alpha {
                if !alpha.is_finite() || !(0.0..=1.0).contains(alpha) {
                    out.push(style_range(
                        role,
                        key.to_string(),
                        alpha.to_string(),
                        "a finite alpha in 0..=1",
                    ));
                }
            }
            validate_token_name(role, key, name, tokens, out);
        }
        ColorRef::Hex(value) => {
            if !is_valid_hex_color(value) {
                out.push(style_invalid(
                    role,
                    key.to_string(),
                    value.clone(),
                    "a hex color such as #RRGGBB or #RRGGBBAA",
                ));
            }
        }
    }
}

fn validate_token_name(
    role: Role,
    key: &str,
    token: &str,
    tokens: Option<&dyn StyleTokenLookup>,
    out: &mut Vec<PropDiagnostic>,
) {
    let valid_name = !token.is_empty()
        && token.len() <= 128
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if !valid_name {
        out.push(style_invalid(
            role,
            key.to_string(),
            token.to_string(),
            "an ASCII token name (letters, digits, `.`, `_`, `-`)",
        ));
        return;
    }
    if let Some(tokens) = tokens {
        if !tokens.has_token(token) {
            out.push(PropDiagnostic {
                role,
                kind: PropDiagnosticKind::UnknownStyleToken {
                    key: key.to_string(),
                    token: token.to_string(),
                },
                message: format!("unknown style token `{token}` for `{key}`"),
            });
        }
    }
}

fn is_valid_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn style_invalid(role: Role, key: String, value: String, expected: &str) -> PropDiagnostic {
    let message = format!("invalid style value `{value}` for `{key}`: expected {expected}");
    PropDiagnostic {
        role,
        kind: PropDiagnosticKind::InvalidStyleValue {
            key,
            value,
            expected: expected.to_string(),
        },
        message,
    }
}

fn style_range(role: Role, key: String, value: String, expected: &str) -> PropDiagnostic {
    let message = format!("style value `{value}` for `{key}` is out of range: expected {expected}");
    PropDiagnostic {
        role,
        kind: PropDiagnosticKind::StyleOutOfRange {
            key,
            value,
            expected: expected.to_string(),
        },
        message,
    }
}

/// Token lookup used by style validation. `trel-theme` implements this over its
/// resolved token registry; `trel-core` itself does not depend on any theme.
pub trait StyleTokenLookup {
    fn has_token(&self, name: &str) -> bool;
}

fn role_supports_text_style(role: Role) -> bool {
    !matches!(
        role,
        Role::Separator
            | Role::Stack
            | Role::Positioned
            | Role::Grid
            | Role::Wrap
            | Role::Padding
            | Role::Spacer
            | Role::Scroll
            | Role::Image
            | Role::Slider
            | Role::Progress
            | Role::Spinner
            | Role::Skeleton
            | Role::Scrollbar
            | Role::Map
            | Role::WebView
            | Role::Video
            | Role::Canvas
    )
}

fn merge_edges<T: Clone>(base: Option<Edges<T>>, overlay: &Edges<T>) -> Edges<T> {
    let mut out = base.unwrap_or_default();
    if overlay.top.is_some() {
        out.top = overlay.top.clone();
    }
    if overlay.right.is_some() {
        out.right = overlay.right.clone();
    }
    if overlay.bottom.is_some() {
        out.bottom = overlay.bottom.clone();
    }
    if overlay.left.is_some() {
        out.left = overlay.left.clone();
    }
    out
}

fn merge_border(base: Option<Border>, overlay: &Border) -> Border {
    let mut out = base.unwrap_or(Border {
        width: None,
        color: None,
        style: None,
        sides: None,
    });
    if overlay.width.is_some() {
        out.width = overlay.width;
    }
    if overlay.color.is_some() {
        out.color = overlay.color.clone();
    }
    if overlay.style.is_some() {
        out.style = overlay.style;
    }
    if overlay.sides.is_some() {
        out.sides = overlay.sides;
    }
    out
}

fn merge_text(base: Option<TextStyle>, overlay: &TextStyle) -> TextStyle {
    let mut out = base.unwrap_or_default();
    if overlay.font_family.is_some() {
        out.font_family = overlay.font_family.clone();
    }
    if overlay.font_size.is_some() {
        out.font_size = overlay.font_size.clone();
    }
    if overlay.font_weight.is_some() {
        out.font_weight = overlay.font_weight;
    }
    if overlay.line_height.is_some() {
        out.line_height = overlay.line_height.clone();
    }
    if overlay.letter_spacing.is_some() {
        out.letter_spacing = overlay.letter_spacing;
    }
    if overlay.italic.is_some() {
        out.italic = overlay.italic;
    }
    if overlay.text_transform.is_some() {
        out.text_transform = overlay.text_transform;
    }
    if overlay.text_align.is_some() {
        out.text_align = overlay.text_align;
    }
    if overlay.truncate.is_some() {
        out.truncate = overlay.truncate;
    }
    if overlay.underline.is_some() {
        out.underline = overlay.underline;
    }
    if overlay.color.is_some() {
        out.color = overlay.color.clone();
    }
    out
}

impl NodeState {
    /// Style states active on this semantic state, in stable cascade order.
    pub fn active_style_states(&self) -> Vec<StyleState> {
        let mut states = Vec::new();
        if self.hovered {
            states.push(StyleState::Hover);
        }
        if self.pressed {
            states.push(StyleState::Pressed);
        }
        if self.focused {
            states.push(StyleState::Focused);
        }
        if self.selected || self.checked == Some(true) {
            states.push(StyleState::Selected);
        }
        if !self.enabled {
            states.push(StyleState::Disabled);
        }
        if self.invalid.is_some() {
            states.push(StyleState::Invalid);
        }
        if self.dragging {
            states.push(StyleState::Dragging);
        }
        if self.drop_target {
            states.push(StyleState::DropTarget);
        }
        states
    }
}

impl Node {
    /// Sets the first-class node style.
    pub fn style(mut self, style: NodeStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Sets the component variant name (for example `primary`, `outlined`, `ghost`).
    pub fn variant(mut self, variant: impl Into<String>) -> Self {
        self.variant = Some(variant.into());
        self
    }

    /// Sets the component size name (`xs`, `sm`, `md`, `lg`, ...).
    pub fn size(mut self, size: impl Into<String>) -> Self {
        self.size = Some(size.into());
        self
    }

    /// Applies an overlay onto the node's explicit style.
    pub fn merge_style(mut self, overlay: &NodeStyle) -> Self {
        let mut style = self.style.take().unwrap_or_default();
        style.merge_from(overlay);
        self.style = Some(style);
        self
    }

    /// Validates style syntax/ranges plus token existence when a registry is available.
    pub fn validate_style(&self, tokens: Option<&dyn StyleTokenLookup>) -> Vec<PropDiagnostic> {
        let mut diagnostics = Vec::new();
        if let Some(style) = &self.style {
            diagnostics.extend(style.validate(self.role, tokens));
        }
        for (key, value) in [("variant", &self.variant), ("size", &self.size)] {
            if let Some(value) = value {
                if value.is_empty()
                    || value.len() > 64
                    || !value
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                {
                    diagnostics.push(style_invalid(
                        self.role,
                        key.to_string(),
                        value.clone(),
                        "an ASCII variant/size name (letters, digits, `-`, `_`)",
                    ));
                }
            }
        }
        diagnostics
    }
}

impl SemanticTree {
    /// Validates style syntax/ranges for every node in the tree.
    pub fn validate_styles(&self, tokens: Option<&dyn StyleTokenLookup>) -> Vec<PropDiagnostic> {
        let mut diagnostics = Vec::new();
        for (node, _depth) in self.root.flatten() {
            diagnostics.extend(node.validate_style(tokens));
        }
        diagnostics
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button_style() -> NodeStyle {
        NodeStyle::new()
            .background(ColorRef::token("surface.raised"))
            .foreground(ColorRef::token("text.primary"))
            .border(Border::all(1.0, ColorRef::token("border.default")))
            .radius(8.0)
            .padding(Edges::xy(Dimension::px(16.0), Dimension::px(8.0)))
            .shadow(ShadowRef::Elevation(1))
            .text(TextStyle {
                font_size: Some(FontSize::Scale("sm".into())),
                font_weight: Some(500),
                line_height: Some(LineHeight::Multiple(1.4)),
                truncate: Some(Truncate::Ellipsis),
                ..TextStyle::default()
            })
    }

    #[test]
    fn style_round_trips_through_json_and_omits_defaults() {
        let style = button_style();
        let json = serde_json::to_string(&style).unwrap();
        let back: NodeStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(back, style);
        assert!(!json.contains("states"));
        assert_eq!(serde_json::to_string(&NodeStyle::default()).unwrap(), "{}");

        let node = Node::new("save", Role::Button, "Save")
            .style(style.clone())
            .variant("primary")
            .size("sm");
        let node_json = serde_json::to_value(&node).unwrap();
        assert_eq!(node_json["variant"], "primary");
        assert_eq!(node_json["size"], "sm");
        assert_eq!(node_json["style"]["radius"]["uniform"], 8.0);
        let decoded: Node = serde_json::from_value(node_json).unwrap();
        assert_eq!(decoded, node);
    }

    #[test]
    fn old_node_json_without_style_still_deserializes() {
        let json = r##"{
            "id":"t","role":"text","label":"Hello","state":{"enabled":true,"focused":false},
            "origin":{"trust":"chrome","source":"framework","author":"system"}
        }"##;
        let node: Node = serde_json::from_str(json).unwrap();
        assert!(node.style.is_none());
        assert!(node.variant.is_none());
        assert!(node.size.is_none());
    }

    #[test]
    fn layered_style_merges_fields_and_states() {
        let base = NodeStyle::new()
            .background(ColorRef::token("surface.raised"))
            .radius(8.0)
            .state(
                StyleState::Hover,
                NodeStyle::new().background(ColorRef::token("surface.hover")),
            );
        let overlay = NodeStyle::new().radius(12.0).opacity(0.8).state(
            StyleState::Hover,
            NodeStyle::new().foreground(ColorRef::token("text.primary")),
        );
        let merged = base.layered(&overlay);
        assert_eq!(merged.background, base.background);
        assert_eq!(merged.radius, Some(Radius::Uniform(12.0)));
        assert_eq!(merged.opacity, Some(0.8));
        let hover = merged.state_style(StyleState::Hover).unwrap();
        assert_eq!(
            hover.background,
            base.state_style(StyleState::Hover).unwrap().background
        );
        assert_eq!(
            hover.foreground,
            overlay.state_style(StyleState::Hover).unwrap().foreground
        );
    }

    #[test]
    fn validation_reports_invalid_colors_ranges_and_tokens() {
        struct Tokens;
        impl StyleTokenLookup for Tokens {
            fn has_token(&self, name: &str) -> bool {
                matches!(name, "surface.raised" | "text.primary")
            }
        }
        let style = NodeStyle::new()
            .background(ColorRef::hex("#12"))
            .foreground(ColorRef::token("missing.token"))
            .radius(-1.0)
            .opacity(1.5)
            .shadow(ShadowRef::Elevation(9));
        let diagnostics = style.validate(Role::Card, Some(&Tokens));
        let codes: Vec<&str> = diagnostics.iter().map(|d| d.code()).collect();
        assert!(codes.contains(&"style/invalid-value"), "{codes:?}");
        assert!(codes.contains(&"style/unknown-token"), "{codes:?}");
        assert!(codes.contains(&"style/out-of-range"), "{codes:?}");

        // Without a token registry only syntax/ranges are checked.
        let no_registry = style.validate(Role::Card, None);
        assert!(!no_registry
            .iter()
            .any(|d| d.code() == "style/unknown-token"));
    }

    #[test]
    fn validation_rejects_nan_infinity_and_bad_token_names() {
        let mut style = NodeStyle::new()
            .padding(Edges::all(Dimension::px(f32::NAN)))
            .margin(Edges::all(Dimension::Percent(f32::INFINITY)))
            .gap(Dimension::token("bad token"));
        style.width = Some(Dimension::px(-4.0));
        let diagnostics = style.validate(Role::Stack, None);
        assert!(diagnostics.len() >= 4, "{diagnostics:?}");
        assert!(diagnostics.iter().all(|d| d.code() != ""));
    }

    #[test]
    fn text_style_on_non_text_role_is_a_warning() {
        let style = NodeStyle::new().text(TextStyle::new());
        let separator = style.validate(Role::Separator, None);
        assert_eq!(separator.len(), 1);
        assert_eq!(separator[0].code(), "style/warning");
        let button = style.validate(Role::Button, None);
        assert!(button.is_empty());
    }

    #[test]
    fn node_validate_props_includes_style_checks() {
        let node = Node::new("card", Role::Card, "Card")
            .style(NodeStyle::new().opacity(2.0))
            .variant("bad variant");
        let diagnostics = node.validate_props();
        assert!(diagnostics.iter().any(|d| d.code() == "style/out-of-range"));
        assert!(diagnostics
            .iter()
            .any(|d| d.code() == "style/invalid-value"));
    }

    #[test]
    fn z_index_round_trips_merges_and_validates() {
        let base = NodeStyle::new().z_index(2);
        let overlay = NodeStyle::new().z_index(-5);
        let merged = base.layered(&overlay);
        assert_eq!(merged.z_index, Some(-5));
        let kept = base.layered(&NodeStyle::new().opacity(0.5));
        assert_eq!(kept.z_index, Some(2));

        let json = serde_json::to_string(&base).unwrap();
        assert_eq!(json, r#"{"z_index":2}"#);
        let back: NodeStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(back.z_index, Some(2));
        assert_eq!(NodeStyle::new().z_index(0).z_index, Some(0));

        assert!(NodeStyle::new()
            .z_index(-1000)
            .validate(Role::Stack, None)
            .is_empty());
        assert!(NodeStyle::new()
            .z_index(1000)
            .validate(Role::Stack, None)
            .is_empty());
        for value in [-1001, 1001] {
            let diagnostics = NodeStyle::new().z_index(value).validate(Role::Stack, None);
            assert_eq!(diagnostics.len(), 1, "z_index={value}");
            assert_eq!(diagnostics[0].code(), "style/out-of-range");
            assert!(matches!(
                &diagnostics[0].kind,
                PropDiagnosticKind::StyleOutOfRange { key, .. } if key == "z_index"
            ));
        }
    }

    #[test]
    fn active_style_states_follow_semantic_state() {
        let state = NodeState {
            hovered: true,
            focused: true,
            selected: true,
            invalid: Some("bad".into()),
            enabled: false,
            ..NodeState::default()
        };
        assert_eq!(
            state.active_style_states(),
            vec![
                StyleState::Hover,
                StyleState::Focused,
                StyleState::Selected,
                StyleState::Disabled,
                StyleState::Invalid,
            ]
        );

        // A checked checkbox/switch/radio activates the selected visual state.
        let checked = NodeState {
            checked: Some(true),
            ..NodeState::default()
        };
        assert_eq!(checked.active_style_states(), vec![StyleState::Selected]);
        let unchecked = NodeState {
            checked: Some(false),
            ..NodeState::default()
        };
        assert!(unchecked.active_style_states().is_empty());
    }

    #[test]
    fn every_style_state_is_reachable_from_semantic_flags() {
        let all = NodeState {
            enabled: false,
            focused: true,
            selected: true,
            checked: None,
            expanded: None,
            required: false,
            read_only: false,
            busy: false,
            invalid: Some("bad".into()),
            hovered: true,
            pressed: true,
            dragging: true,
            drop_target: true,
        };
        let active = all.active_style_states();
        for state in StyleState::ALL {
            assert!(active.contains(&state), "missing state {state:?}");
            assert_eq!(StyleState::parse(state.as_str()), Some(state));
        }
    }
}
