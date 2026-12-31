//! Layout descriptors parsed from Trel component `description` tokens.
//!
//! These helpers mirror the token semantics of `trel-render-html` (grid
//! columns, wrap gaps, padding shorthand, scroll bounds and stack alignment)
//! without depending on GPUI, so they can be unit tested in isolation.

use trel_core::Node;

/// Cross/main axis alignment keyword.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// Stack alignment pair (`align-items`, `justify-content`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlignPair {
    pub items: Align,
    pub justify: Align,
}

impl AlignPair {
    pub const START: AlignPair = AlignPair {
        items: Align::Start,
        justify: Align::Start,
    };

    /// Matches the alignment flags accepted by the `stack` role.
    pub fn from_flags(flags: &[&str]) -> Option<Self> {
        for flag in flags {
            let pair = match *flag {
                "top-left" => AlignPair {
                    items: Align::Start,
                    justify: Align::Start,
                },
                "top-right" => AlignPair {
                    items: Align::Start,
                    justify: Align::End,
                },
                "bottom-left" => AlignPair {
                    items: Align::End,
                    justify: Align::Start,
                },
                "bottom-right" => AlignPair {
                    items: Align::End,
                    justify: Align::End,
                },
                "center" => AlignPair {
                    items: Align::Center,
                    justify: Align::Center,
                },
                "top" => AlignPair {
                    items: Align::Start,
                    justify: Align::Center,
                },
                "bottom" => AlignPair {
                    items: Align::End,
                    justify: Align::Center,
                },
                "left" => AlignPair {
                    items: Align::Center,
                    justify: Align::Start,
                },
                "right" => AlignPair {
                    items: Align::Center,
                    justify: Align::End,
                },
                "stretch" => AlignPair {
                    items: Align::Stretch,
                    justify: Align::Stretch,
                },
                _ => continue,
            };
            return Some(pair);
        }
        None
    }

    /// Maps a compiled `trel_core::Alignment` token/view to renderer axes.
    pub fn from_alignment(alignment: trel_core::Alignment) -> Self {
        use trel_core::Alignment as Core;
        match alignment {
            Core::TopLeft => Self {
                items: Align::Start,
                justify: Align::Start,
            },
            Core::TopRight => Self {
                items: Align::Start,
                justify: Align::End,
            },
            Core::BottomLeft => Self {
                items: Align::End,
                justify: Align::Start,
            },
            Core::BottomRight => Self {
                items: Align::End,
                justify: Align::End,
            },
            Core::Center => Self {
                items: Align::Center,
                justify: Align::Center,
            },
            Core::Top => Self {
                items: Align::Start,
                justify: Align::Center,
            },
            Core::Bottom => Self {
                items: Align::End,
                justify: Align::Center,
            },
            Core::Left => Self {
                items: Align::Center,
                justify: Align::Start,
            },
            Core::Right => Self {
                items: Align::Center,
                justify: Align::End,
            },
            Core::Stretch => Self {
                items: Align::Stretch,
                justify: Align::Stretch,
            },
        }
    }
}

/// Logical thickness of one physical device pixel at `scale_factor`.
///
/// GPUI draws in logical pixels; on HiDPI displays a 1px border becomes 2+ physical
/// pixels. Use this helper for separators/hairlines so they stay crisp at 1 device
/// pixel. Non-finite or non-positive scale factors fall back to 1.0.
pub fn hairline_px(scale_factor: f32) -> f32 {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    1.0 / scale
}

/// Snaps a logical-pixel coordinate/thickness to the nearest physical device pixel.
pub fn snap_device_pixel(value: f32, scale_factor: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (value * scale).round() / scale
}

/// Parsed `grid` specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSpec {
    pub cols: u16,
    pub gap: u32,
}

/// Parsed `wrap` specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapSpec {
    pub gap: u32,
    pub align: Align,
}

/// Parsed `padding` specification in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaddingSpec {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl PaddingSpec {
    pub const ZERO: PaddingSpec = PaddingSpec {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };
}

/// Parsed `scroll` specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollSpec {
    pub horizontal: bool,
    /// Vertical scroll viewport max height, when bounded.
    pub max_height: Option<f32>,
    /// Horizontal scroll viewport max width, when bounded.
    pub max_width: Option<f32>,
}

fn u32_value(node: &Node) -> Option<u32> {
    node.value
        .as_deref()
        .and_then(|value| value.trim().parse::<u32>().ok())
}

/// Parses `cols=N gap=N` (with `value` as a fallback for `cols`), matching the
/// HTML preview defaults (`cols = 2`, `gap = 12`, clamp ranges from the role
/// schema).
pub fn grid_spec(node: &Node) -> GridSpec {
    let props = node.compile_props();
    let grid = props.grid_props(u32_value(node));
    GridSpec {
        cols: grid.columns as u16,
        gap: grid.gap,
    }
}

/// Parses `gap=N` and `start`/`end` alignment flags for `wrap`.
pub fn wrap_spec(node: &Node) -> WrapSpec {
    let props = node.compile_props();
    let wrap = props.wrap_props();
    let align = match wrap.alignment {
        trel_core::WrapAlignment::Start => Align::Start,
        trel_core::WrapAlignment::Center => Align::Center,
        trel_core::WrapAlignment::End => Align::End,
    };
    WrapSpec {
        gap: wrap.gap,
        align,
    }
}

/// Parses `p`, `px`, `py`, `pt`, `pr`, `pb`, `pl` (with `value` as fallback for
/// `p`), matching the HTML preview defaults (`p = 12`, clamp `0..=256`).
pub fn padding_spec(node: &Node) -> PaddingSpec {
    let props = node.compile_props();
    let edges = props.padding(u32_value(node));
    PaddingSpec {
        top: edges.top as f32,
        right: edges.right as f32,
        bottom: edges.bottom as f32,
        left: edges.left as f32,
    }
}

/// Parses optional `gap=N` and padding shorthand tokens (`p`, `px`, `py`,
/// `pt`, `pr`, `pb`, `pl`) from free-form descriptions such as Window, Screen
/// and Scaffold. Returns a `NodeStyle` overlay containing only the spacing
/// fields actually declared, so role defaults stay in effect for absent sides.
pub fn description_style_overrides(node: &Node) -> Option<trel_core::NodeStyle> {
    let description = node.description.as_deref()?;
    let mut values: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    for token in description.split_whitespace() {
        let Some((key, raw)) = token.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !matches!(key, "p" | "px" | "py" | "pt" | "pr" | "pb" | "pl" | "gap") {
            continue;
        }
        let Ok(value) = raw.trim().parse::<u32>() else {
            continue;
        };
        values.insert(key, value);
    }
    if values.is_empty() {
        return None;
    }
    let mut style = trel_core::NodeStyle::new();
    let p = values.get("p").copied().map(|v| v.clamp(0, 256));
    let px = values.get("px").copied().map(|v| v.clamp(0, 256)).or(p);
    let py = values.get("py").copied().map(|v| v.clamp(0, 256)).or(p);
    let top = values.get("pt").copied().map(|v| v.clamp(0, 256)).or(py);
    let right = values.get("pr").copied().map(|v| v.clamp(0, 256)).or(px);
    let bottom = values.get("pb").copied().map(|v| v.clamp(0, 256)).or(py);
    let left = values.get("pl").copied().map(|v| v.clamp(0, 256)).or(px);
    if top.is_some() || right.is_some() || bottom.is_some() || left.is_some() {
        let dim = |v: Option<u32>| v.map(|v| trel_core::Dimension::px(v as f32));
        style = style.padding(trel_core::Edges {
            top: dim(top),
            right: dim(right),
            bottom: dim(bottom),
            left: dim(left),
        });
    }
    if let Some(gap) = values.get("gap") {
        style = style.gap(trel_core::Dimension::px((*gap).clamp(0, 96) as f32));
    }
    (!style.is_empty()).then_some(style)
}

/// Parses `max-h=N` / `max-w=N` / `horizontal` with `value` fallback and the
/// HTML preview clamps (`32..=4096`, vertical default `240`).
pub fn scroll_spec(node: &Node) -> ScrollSpec {
    let props = node.compile_props();
    let scroll = props.scroll_props(u32_value(node));
    ScrollSpec {
        horizontal: scroll.horizontal,
        max_height: scroll.max_height.map(|value| value as f32),
        max_width: scroll.max_width.map(|value| value as f32),
    }
}

/// Parses stack alignment flags; defaults to top-left.
pub fn stack_alignment(node: &Node) -> AlignPair {
    let props = node.compile_props();
    AlignPair::from_alignment(props.alignment())
}

/// Parses an optional pixel extent from a description token such as `w=120`
/// or `h=64`, clamped to `min..=max`.
pub fn extent(node: &Node, key: &str, min: f32, max: f32) -> Option<f32> {
    node.compile_props()
        .int(key)
        .map(|value| (value as f32).clamp(min, max))
}

/// A resolved length: either logical pixels or a fraction of the parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dimension {
    Pixels(f32),
    /// Fraction in `0.0..=1.0` (parsed from `50%`).
    Percent(f32),
}

impl Dimension {
    pub const fn pixels(px: f32) -> Self {
        Dimension::Pixels(px)
    }

    pub const fn percent(fraction: f32) -> Self {
        Dimension::Percent(fraction)
    }

    /// Resolves the dimension against an available parent extent.
    pub fn resolve(self, available: f32) -> f32 {
        match self {
            Dimension::Pixels(px) => px,
            Dimension::Percent(fraction) => available * fraction,
        }
    }

    /// Parses `120`, `120px` or `50%` (percent values are clamped to `0..=100`).
    /// Pixel values are clamped to `min..=max`.
    pub fn parse(raw: &str, min: f32, max: f32) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        if let Some(percent) = raw.strip_suffix('%') {
            let value = percent.trim().parse::<f32>().ok()?;
            if !value.is_finite() {
                return None;
            }
            return Some(Dimension::Percent((value / 100.0).clamp(0.0, 1.0)));
        }
        let raw = raw
            .strip_suffix("px")
            .or_else(|| raw.strip_suffix("PX"))
            .unwrap_or(raw)
            .trim();
        let value = raw.parse::<f32>().ok()?;
        if !value.is_finite() {
            return None;
        }
        Some(Dimension::Pixels(value.clamp(min, max)))
    }
}

/// Size constraints parsed from `w/h/min-w/min-h/max-w/max-h` tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxSpec {
    pub width: Option<Dimension>,
    pub height: Option<Dimension>,
    pub min_width: Option<Dimension>,
    pub min_height: Option<Dimension>,
    pub max_width: Option<Dimension>,
    pub max_height: Option<Dimension>,
}

impl BoxSpec {
    pub fn is_empty(&self) -> bool {
        self.width.is_none()
            && self.height.is_none()
            && self.min_width.is_none()
            && self.min_height.is_none()
            && self.max_width.is_none()
            && self.max_height.is_none()
    }
}

fn dimension_token(node: &Node, key: &str, min: f32, max: f32) -> Option<Dimension> {
    node.compile_props()
        .get(key)
        .and_then(|raw| Dimension::parse(raw, min, max))
}

/// Parses box size constraints. Pixel tokens clamp to `0..=8192`; `%`
/// tokens resolve relative to the parent container in GPUI.
pub fn box_spec(node: &Node) -> BoxSpec {
    BoxSpec {
        width: dimension_token(node, "w", 0.0, 8192.0),
        height: dimension_token(node, "h", 0.0, 8192.0),
        min_width: dimension_token(node, "min-w", 0.0, 8192.0),
        min_height: dimension_token(node, "min-h", 0.0, 8192.0),
        max_width: dimension_token(node, "max-w", 0.0, 8192.0),
        max_height: dimension_token(node, "max-h", 0.0, 8192.0),
    }
}

/// Parsed `Positioned` specification: alignment plus optional offsets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedSpec {
    pub align: AlignPair,
    pub top: Option<Dimension>,
    pub right: Option<Dimension>,
    pub bottom: Option<Dimension>,
    pub left: Option<Dimension>,
}

impl PositionedSpec {
    /// Whether explicit absolute offsets (or `x`/`y` shorthands) were given.
    pub fn has_offsets(&self) -> bool {
        self.top.is_some() || self.right.is_some() || self.bottom.is_some() || self.left.is_some()
    }
}

/// Parses alignment flags and optional `top/right/bottom/left` (or `x`/`y`)
/// offsets for `Positioned`. Offsets may be pixels or percentages.
pub fn positioned_spec(node: &Node) -> PositionedSpec {
    let props = node.compile_props();
    let align = AlignPair::from_alignment(props.alignment());
    let offset = |keys: &[&str]| -> Option<Dimension> {
        keys.iter().find_map(|key| {
            props
                .get(key)
                .and_then(|raw| Dimension::parse(raw, -8192.0, 8192.0))
        })
    };
    PositionedSpec {
        align,
        top: offset(&["top", "y", "offset-y"]),
        right: offset(&["right", "right-offset"]),
        bottom: offset(&["bottom"]),
        left: offset(&["left", "x", "offset-x"]),
    }
}

/// Whether a `Scroll` node should reserve space / paint a scrollbar track.
/// `no-scrollbar` or `hide-scrollbar` opts out; `scrollbar` forces it on.
pub fn scrollbar_visible(node: &Node) -> bool {
    let props = node.compile_props();
    !(props.has_flag("no-scrollbar") || props.has_flag("hide-scrollbar"))
}

/// Parses a custom scrollbar thumb ratio from `node.value` (clamped to `0..=1`).
pub fn scrollbar_ratio(node: &Node) -> f32 {
    node.value
        .as_deref()
        .and_then(|raw| raw.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::Role;

    fn node(role: Role, description: &str) -> Node {
        Node::new("n", role, "N").description(description)
    }

    #[test]
    fn stack_alignment_flags_cover_all_directions() {
        assert_eq!(
            stack_alignment(&node(Role::Stack, "center")),
            AlignPair {
                items: Align::Center,
                justify: Align::Center
            }
        );
        assert_eq!(
            stack_alignment(&node(Role::Stack, "top-right")),
            AlignPair {
                items: Align::Start,
                justify: Align::End
            }
        );
        assert_eq!(
            stack_alignment(&node(Role::Stack, "bottom-left")),
            AlignPair {
                items: Align::End,
                justify: Align::Start
            }
        );
        assert_eq!(
            stack_alignment(&node(Role::Stack, "left")),
            AlignPair {
                items: Align::Center,
                justify: Align::Start
            }
        );
        assert_eq!(stack_alignment(&node(Role::Stack, "")), AlignPair::START);
        assert_eq!(
            AlignPair::from_flags(&["unknown", "stretch"]),
            Some(AlignPair {
                items: Align::Stretch,
                justify: Align::Stretch
            })
        );
    }

    #[test]
    fn grid_uses_defaults_and_schema_clamps() {
        assert_eq!(
            grid_spec(&node(Role::Grid, "")),
            GridSpec { cols: 2, gap: 12 }
        );
        assert_eq!(
            grid_spec(&node(Role::Grid, "cols=4 gap=16")),
            GridSpec { cols: 4, gap: 16 }
        );
        // `value` is a fallback for cols; out-of-range values clamp like HTML.
        let mut with_value = node(Role::Grid, "gap=200");
        with_value.value = Some("9".into());
        assert_eq!(grid_spec(&with_value), GridSpec { cols: 9, gap: 96 });
        let mut extreme = node(Role::Grid, "cols=99 gap=0");
        extreme.value = Some("0".into());
        assert_eq!(grid_spec(&extreme), GridSpec { cols: 12, gap: 0 });
    }

    #[test]
    fn wrap_parses_gap_and_alignment() {
        assert_eq!(
            wrap_spec(&node(Role::Wrap, "")),
            WrapSpec {
                gap: 12,
                align: Align::Center
            }
        );
        assert_eq!(
            wrap_spec(&node(Role::Wrap, "start gap=8")),
            WrapSpec {
                gap: 8,
                align: Align::Start
            }
        );
        assert_eq!(
            wrap_spec(&node(Role::Wrap, "end gap=500")),
            WrapSpec {
                gap: 96,
                align: Align::End
            }
        );
    }

    #[test]
    fn padding_shorthand_expands_like_css() {
        assert_eq!(
            padding_spec(&node(Role::Padding, "")),
            PaddingSpec {
                top: 12.0,
                right: 12.0,
                bottom: 12.0,
                left: 12.0
            }
        );
        assert_eq!(
            padding_spec(&node(Role::Padding, "p=16 px=24 py=8")),
            PaddingSpec {
                top: 8.0,
                right: 24.0,
                bottom: 8.0,
                left: 24.0
            }
        );
        assert_eq!(
            padding_spec(&node(Role::Padding, "p=4 pt=12 pr=6 pb=2 pl=10")),
            PaddingSpec {
                top: 12.0,
                right: 6.0,
                bottom: 2.0,
                left: 10.0
            }
        );
        let mut with_value = node(Role::Padding, "pl=999");
        with_value.value = Some("20".into());
        assert_eq!(
            padding_spec(&with_value),
            PaddingSpec {
                top: 20.0,
                right: 20.0,
                bottom: 20.0,
                left: 256.0
            }
        );
    }

    #[test]
    fn description_style_overrides_parse_only_declared_spacing() {
        assert!(description_style_overrides(&node(Role::Screen, "plain text")).is_none());
        let styled = node(Role::Screen, "p=16 gap=24");
        let overlay = description_style_overrides(&styled).expect("spacing overlay");
        assert_eq!(overlay.gap, Some(trel_core::Dimension::px(24.0)));
        let padding = overlay.padding.expect("padding");
        assert_eq!(padding.top, Some(trel_core::Dimension::px(16.0)));
        assert_eq!(padding.right, Some(trel_core::Dimension::px(16.0)));
        assert_eq!(padding.bottom, Some(trel_core::Dimension::px(16.0)));
        assert_eq!(padding.left, Some(trel_core::Dimension::px(16.0)));

        let partial = node(Role::Window, "px=20 pl=8 gap=500");
        let overlay = description_style_overrides(&partial).expect("partial spacing");
        let padding = overlay.padding.expect("padding");
        assert_eq!(padding.top, None, "unset sides keep role defaults");
        assert_eq!(padding.bottom, None);
        assert_eq!(padding.left, Some(trel_core::Dimension::px(8.0)));
        assert_eq!(padding.right, Some(trel_core::Dimension::px(20.0)));
        assert_eq!(overlay.gap, Some(trel_core::Dimension::px(96.0)));
    }

    #[test]
    fn scroll_defaults_and_bounds() {
        assert_eq!(
            scroll_spec(&node(Role::Scroll, "")),
            ScrollSpec {
                horizontal: false,
                max_height: Some(240.0),
                max_width: None
            }
        );
        assert_eq!(
            scroll_spec(&node(Role::Scroll, "max-h=400")),
            ScrollSpec {
                horizontal: false,
                max_height: Some(400.0),
                max_width: None
            }
        );
        assert_eq!(
            scroll_spec(&node(Role::Scroll, "horizontal max-w=600")),
            ScrollSpec {
                horizontal: true,
                max_height: None,
                max_width: Some(600.0)
            }
        );
        assert_eq!(
            scroll_spec(&node(Role::Scroll, "max-h=10")),
            ScrollSpec {
                horizontal: false,
                max_height: Some(32.0),
                max_width: None
            }
        );
        let mut with_value = node(Role::Scroll, "horizontal");
        with_value.value = Some("800".into());
        assert_eq!(
            scroll_spec(&with_value),
            ScrollSpec {
                horizontal: true,
                max_height: None,
                max_width: Some(800.0)
            }
        );
    }

    #[test]
    fn extent_reads_optional_pixel_tokens() {
        assert_eq!(
            extent(&node(Role::Image, "w=120 h=80"), "w", 16.0, 1024.0),
            Some(120.0)
        );
        assert_eq!(
            extent(&node(Role::Image, "w=120 h=80"), "h", 16.0, 1024.0),
            Some(80.0)
        );
        assert_eq!(
            extent(&node(Role::Image, "w=4"), "w", 16.0, 1024.0),
            Some(16.0)
        );
        assert_eq!(extent(&node(Role::Image, ""), "w", 16.0, 1024.0), None);
    }

    #[test]
    fn dimensions_parse_pixels_percent_and_clamp() {
        assert_eq!(
            Dimension::parse("120", 0.0, 1000.0),
            Some(Dimension::Pixels(120.0))
        );
        assert_eq!(
            Dimension::parse("120px", 0.0, 1000.0),
            Some(Dimension::Pixels(120.0))
        );
        assert_eq!(
            Dimension::parse("50%", 0.0, 1000.0),
            Some(Dimension::Percent(0.5))
        );
        assert_eq!(
            Dimension::parse("200%", 0.0, 1000.0),
            Some(Dimension::Percent(1.0))
        );
        assert_eq!(Dimension::Percent(0.5).resolve(400.0), 200.0);
        assert_eq!(Dimension::parse("NaN", 0.0, 10.0), None);
        assert_eq!(Dimension::parse("", 0.0, 10.0), None);
    }

    #[test]
    fn box_spec_reads_size_constraints() {
        let spec = box_spec(&node(
            Role::Card,
            "w=240 h=50% min-w=80 max-w=90% min-h=40 max-h=600",
        ));
        assert_eq!(spec.width, Some(Dimension::Pixels(240.0)));
        assert_eq!(spec.height, Some(Dimension::Percent(0.5)));
        assert_eq!(spec.min_width, Some(Dimension::Pixels(80.0)));
        assert_eq!(spec.max_width, Some(Dimension::Percent(0.9)));
        assert_eq!(spec.min_height, Some(Dimension::Pixels(40.0)));
        assert_eq!(spec.max_height, Some(Dimension::Pixels(600.0)));
        assert!(box_spec(&node(Role::Card, "")).is_empty());
    }

    #[test]
    fn positioned_parses_alignment_and_offsets() {
        let spec = positioned_spec(&node(Role::Positioned, "bottom-right x=12 y=50%"));
        assert_eq!(spec.align.items, Align::End);
        assert_eq!(spec.align.justify, Align::End);
        assert_eq!(spec.left, Some(Dimension::Pixels(12.0)));
        assert_eq!(spec.top, Some(Dimension::Percent(0.5)));
        assert!(spec.has_offsets());
        let aligned = positioned_spec(&node(Role::Positioned, "center"));
        assert_eq!(aligned.align.items, Align::Center);
        assert!(!aligned.has_offsets());
        let edge = positioned_spec(&node(Role::Positioned, "top=8 right=10%"));
        assert_eq!(edge.top, Some(Dimension::Pixels(8.0)));
        assert_eq!(edge.right, Some(Dimension::Percent(0.1)));
    }

    #[test]
    fn hidpi_hairline_and_pixel_snapping_are_device_pixel_aware() {
        assert_eq!(hairline_px(1.0), 1.0);
        assert_eq!(hairline_px(2.0), 0.5);
        assert!((hairline_px(1.5) - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(hairline_px(0.0), 1.0);
        assert_eq!(hairline_px(f32::NAN), 1.0);
        assert_eq!(snap_device_pixel(10.4, 1.0), 10.0);
        assert_eq!(snap_device_pixel(10.4, 2.0), 10.5);
        assert_eq!(snap_device_pixel(10.6, 2.0), 10.5);
        assert_eq!(snap_device_pixel(f32::NAN, 2.0), 0.0);
        // A snapped hairline still resolves to exactly one physical pixel.
        for scale in [1.0f32, 1.25, 1.5, 2.0, 3.0] {
            let t = snap_device_pixel(hairline_px(scale), scale);
            assert!((t * scale - 1.0).abs() < 1e-4, "scale {scale}: {t}");
        }
    }

    #[test]
    fn scrollbar_ratio_and_visibility() {
        let mut custom = node(Role::Scrollbar, "horizontal");
        custom.value = Some("0.25".into());
        assert_eq!(scrollbar_ratio(&custom), 0.25);
        assert!(scrollbar_visible(&node(Role::Scroll, "")));
        assert!(!scrollbar_visible(&node(Role::Scroll, "no-scrollbar")));
        let mut bad = node(Role::Scrollbar, "");
        bad.value = Some("9".into());
        assert_eq!(scrollbar_ratio(&bad), 1.0);
    }
}
