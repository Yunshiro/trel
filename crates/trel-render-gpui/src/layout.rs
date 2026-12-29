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
    let tokens = node.parse_props();
    let cols = tokens
        .u32("cols")
        .or_else(|| u32_value(node))
        .unwrap_or(2)
        .clamp(1, 12) as u16;
    let gap = tokens.u32("gap").unwrap_or(12).clamp(0, 96);
    GridSpec { cols, gap }
}

/// Parses `gap=N` and `start`/`end` alignment flags for `wrap`.
pub fn wrap_spec(node: &Node) -> WrapSpec {
    let tokens = node.parse_props();
    let gap = tokens.u32("gap").unwrap_or(12).clamp(0, 96);
    let align = if tokens.has_flag("start") {
        Align::Start
    } else if tokens.has_flag("end") {
        Align::End
    } else {
        Align::Center
    };
    WrapSpec { gap, align }
}

/// Parses `p`, `px`, `py`, `pt`, `pr`, `pb`, `pl` (with `value` as fallback for
/// `p`), matching the HTML preview defaults (`p = 12`, clamp `0..=256`).
pub fn padding_spec(node: &Node) -> PaddingSpec {
    let tokens = node.parse_props();
    let base = u32_value(node)
        .or_else(|| tokens.u32("p"))
        .unwrap_or(12)
        .clamp(0, 256) as f32;
    let px = tokens
        .u32("px")
        .map(|value| value.clamp(0, 256) as f32)
        .unwrap_or(base);
    let py = tokens
        .u32("py")
        .map(|value| value.clamp(0, 256) as f32)
        .unwrap_or(base);
    let top = tokens
        .u32("pt")
        .map(|value| value.clamp(0, 256) as f32)
        .unwrap_or(py);
    let right = tokens
        .u32("pr")
        .map(|value| value.clamp(0, 256) as f32)
        .unwrap_or(px);
    let bottom = tokens
        .u32("pb")
        .map(|value| value.clamp(0, 256) as f32)
        .unwrap_or(py);
    let left = tokens
        .u32("pl")
        .map(|value| value.clamp(0, 256) as f32)
        .unwrap_or(px);
    PaddingSpec {
        top,
        right,
        bottom,
        left,
    }
}

/// Parses `max-h=N` / `max-w=N` / `horizontal` with `value` fallback and the
/// HTML preview clamps (`32..=4096`, vertical default `240`).
pub fn scroll_spec(node: &Node) -> ScrollSpec {
    let tokens = node.parse_props();
    let horizontal = tokens.has_flag("horizontal");
    let fallback = u32_value(node);
    if horizontal {
        let max_width = tokens
            .u32("max-w")
            .or(fallback)
            .map(|value| value.clamp(32, 4096) as f32);
        ScrollSpec {
            horizontal: true,
            max_height: None,
            max_width,
        }
    } else {
        let max_height = tokens
            .u32("max-h")
            .or(fallback)
            .unwrap_or(240)
            .clamp(32, 4096) as f32;
        ScrollSpec {
            horizontal: false,
            max_height: Some(max_height),
            max_width: None,
        }
    }
}

/// Parses stack alignment flags; defaults to top-left.
pub fn stack_alignment(node: &Node) -> AlignPair {
    let tokens = node.parse_props();
    AlignPair::from_flags(&tokens.flags).unwrap_or(AlignPair::START)
}

/// Parses an optional pixel extent from a description token such as `w=120`
/// or `h=64`, clamped to `min..=max`.
pub fn extent(node: &Node, key: &str, min: f32, max: f32) -> Option<f32> {
    node.parse_props()
        .u32(key)
        .map(|value| (value as f32).clamp(min, max))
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
}
