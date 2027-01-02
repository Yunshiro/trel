//! Deterministic interaction motion transitions for renderer-local states.
//!
//! `MotionController` keeps renderer-local progress values for hover, press and
//! focus (and entrance progress for overlay nodes). Progress advances on a
//! fixed duration with an ease-out curve so animation is fully deterministic
//! and independent of wall-clock timing in headless tests.

use std::collections::{HashMap, HashSet};

use trel_core::Role;
use trel_theme::{
    CompiledBackground, CompiledBorder, CompiledFontSize, CompiledGradientStop, CompiledRadius,
    CompiledStyle, CompiledTextStyle, ResolvedColor,
};

use crate::types::Color;

/// Duration of one interaction state transition (hover / press / focus).
pub const MOTION_DURATION: f32 = 0.18;

/// Duration of an overlay entrance fade.
pub const OVERLAY_ENTRANCE_DURATION: f32 = 0.18;

/// Half-period of the caret blink cycle in seconds (visible then hidden).
pub const CARET_BLINK_HALF_PERIOD: f32 = 0.53;

/// Returns whether the text caret is visible at `elapsed_seconds` since the
/// last caret activity. Disabling blinking (or passing a non-finite elapsed
/// time) keeps the caret steadily visible.
pub fn caret_visible_at(elapsed_seconds: f32, blink_enabled: bool) -> bool {
    if !blink_enabled || !elapsed_seconds.is_finite() {
        return true;
    }
    let elapsed = elapsed_seconds.max(0.0);
    let period = CARET_BLINK_HALF_PERIOD * 2.0;
    (elapsed % period) < CARET_BLINK_HALF_PERIOD
}

/// Seconds until the next caret blink phase flip, or `None` when blinking is
/// disabled.
pub fn next_caret_flip(elapsed_seconds: f32, blink_enabled: bool) -> Option<f32> {
    if !blink_enabled {
        return None;
    }
    let elapsed = if elapsed_seconds.is_finite() {
        elapsed_seconds.max(0.0)
    } else {
        0.0
    };
    let phase = elapsed % (CARET_BLINK_HALF_PERIOD * 2.0);
    let remaining = if phase < CARET_BLINK_HALF_PERIOD {
        CARET_BLINK_HALF_PERIOD - phase
    } else {
        CARET_BLINK_HALF_PERIOD * 2.0 - phase
    };
    Some(remaining.max(0.001))
}

/// Largest time step accepted by one `advance` call. Larger frame deltas are
/// clamped so a stalled frame does not jump the animation to completion in one
/// step (the platform and renderer subdivide larger deltas if needed).
const MAX_STEP_SECONDS: f32 = 0.1;

const EPSILON: f32 = 1e-4;

/// Eased renderer-local interaction progress for one node.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionProgress {
    pub hover: f32,
    pub press: f32,
    pub focus: f32,
}

#[derive(Clone, Debug, Default)]
struct NodeMotion {
    hover: f32,
    press: f32,
    focus: f32,
    target_hover: f32,
    target_press: f32,
    target_focus: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct OverlayMotion {
    progress: f32,
    duration: f32,
    slide: f32,
}

/// Role-specific HTML overlay entrance timing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayEntranceSpec {
    pub duration: f32,
    pub slide: f32,
}

/// Maps overlay roles to their HTML animation timing:
/// dialog/confirm/popover/command fade in over 160ms, bottom sheet slides up
/// 12px over 200ms, toast slides up 12px over 180ms. Drawer, menus and
/// tooltips have no overlay entrance animation in the HTML baseline.
pub fn overlay_entrance_spec(role: Role) -> Option<OverlayEntranceSpec> {
    match role {
        Role::Dialog
        | Role::ConfirmDialog
        | Role::Popover
        | Role::HoverCard
        | Role::CommandPalette => Some(OverlayEntranceSpec {
            duration: 0.16,
            slide: 0.0,
        }),
        Role::BottomSheet => Some(OverlayEntranceSpec {
            duration: 0.20,
            slide: 12.0,
        }),
        Role::Toast => Some(OverlayEntranceSpec {
            duration: 0.18,
            slide: 12.0,
        }),
        Role::Tooltip => Some(OverlayEntranceSpec {
            duration: 0.15,
            slide: 2.0,
        }),
        _ => None,
    }
}

/// Deterministic motion state for renderer-local interaction states and
/// overlay appearance.
#[derive(Clone, Debug, Default)]
pub struct MotionController {
    nodes: HashMap<String, NodeMotion>,
    overlays: HashMap<String, OverlayMotion>,
    live_nodes: HashSet<String>,
    initialized: bool,
}

impl MotionController {
    /// Creates an empty controller. The first target synchronization snaps all
    /// progress values to their targets so static rendering is immediately
    /// final-state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all progress and target state. The next synchronization is
    /// treated as an initial frame.
    pub fn reset(&mut self) {
        self.nodes.clear();
        self.overlays.clear();
        self.live_nodes.clear();
        self.initialized = false;
    }

    /// Updates the targets for renderer-local hover/press/focus and overlay
    /// entrance state.
    ///
    /// `live_nodes` contains every node currently present in the semantic tree;
    /// state for nodes that disappeared is removed. `overlay_nodes` contains
    /// the IDs of overlay-role nodes currently in the tree. When `snap` is
    /// `true` (or this is the first synchronization), current progress snaps to
    /// the targets instead of animating.
    pub fn sync_targets(
        &mut self,
        hovered: Option<&str>,
        pressed: Option<&str>,
        focused: Option<&str>,
        live_nodes: &[String],
        overlay_nodes: &[String],
        snap: bool,
    ) {
        let specs: Vec<(String, f32, f32)> = overlay_nodes
            .iter()
            .map(|id| (id.clone(), OVERLAY_ENTRANCE_DURATION, 0.0))
            .collect();
        self.sync_targets_with_overlays(hovered, pressed, focused, live_nodes, &specs, snap);
    }

    /// Role-aware overlay synchronization: each entry carries
    /// `(node id, duration seconds, slide-up distance)`.
    pub fn sync_targets_with_overlays(
        &mut self,
        hovered: Option<&str>,
        pressed: Option<&str>,
        focused: Option<&str>,
        live_nodes: &[String],
        overlay_nodes: &[(String, f32, f32)],
        snap: bool,
    ) {
        let first = !self.initialized;
        self.initialized = true;
        let snap_now = snap || first;

        self.live_nodes = live_nodes.iter().cloned().collect();
        let live = &self.live_nodes;
        self.nodes.retain(|id, _| live.contains(id));

        for (id, node) in &mut self.nodes {
            let id = id.as_str();
            node.target_hover = if hovered == Some(id) { 1.0 } else { 0.0 };
            node.target_press = if pressed == Some(id) { 1.0 } else { 0.0 };
            node.target_focus = if focused == Some(id) { 1.0 } else { 0.0 };
        }
        for candidate in [hovered, pressed, focused].into_iter().flatten() {
            if !self.live_nodes.contains(candidate) {
                continue;
            }
            let node = self.nodes.entry(candidate.to_string()).or_default();
            node.target_hover = if hovered == Some(candidate) { 1.0 } else { 0.0 };
            node.target_press = if pressed == Some(candidate) { 1.0 } else { 0.0 };
            node.target_focus = if focused == Some(candidate) { 1.0 } else { 0.0 };
        }
        if snap_now {
            for node in self.nodes.values_mut() {
                node.hover = node.target_hover;
                node.press = node.target_press;
                node.focus = node.target_focus;
            }
        }

        let overlay_live: HashSet<&str> =
            overlay_nodes.iter().map(|(id, _, _)| id.as_str()).collect();
        self.overlays
            .retain(|id, _| overlay_live.contains(id.as_str()));
        for (id, duration, slide) in overlay_nodes {
            let duration = if duration.is_finite() && *duration > 0.0 {
                *duration
            } else {
                OVERLAY_ENTRANCE_DURATION
            };
            if let Some(existing) = self.overlays.get_mut(id) {
                existing.duration = duration;
                existing.slide = *slide;
            } else {
                let progress = if snap_now { 1.0 } else { 0.0 };
                self.overlays.insert(
                    id.clone(),
                    OverlayMotion {
                        progress,
                        duration,
                        slide: *slide,
                    },
                );
            }
        }
        if snap_now {
            for overlay in self.overlays.values_mut() {
                overlay.progress = 1.0;
            }
        }
    }

    /// Convenience wrapper that updates hover/press/focus targets using the
    /// already-tracked live node set while keeping existing overlays.
    pub fn set_targets(
        &mut self,
        hovered: Option<&str>,
        pressed: Option<&str>,
        focused: Option<&str>,
        snap: bool,
    ) {
        let mut live: Vec<String> = self.live_nodes.iter().cloned().collect();
        for id in [hovered, pressed, focused].into_iter().flatten() {
            if !live.iter().any(|existing| existing == id) {
                live.push(id.to_string());
            }
        }
        let overlays: Vec<String> = self.overlays.keys().cloned().collect();
        self.sync_targets(hovered, pressed, focused, &live, &overlays, snap);
    }

    /// Advances progress by `dt_seconds` (clamped to `0.0..=0.1`) and returns
    /// whether any transition is still active.
    pub fn advance(&mut self, dt_seconds: f32) -> bool {
        let dt = if dt_seconds.is_finite() {
            dt_seconds.clamp(0.0, MAX_STEP_SECONDS)
        } else {
            0.0
        };
        let step = dt / MOTION_DURATION;
        if step > 0.0 {
            for node in self.nodes.values_mut() {
                node.hover = approach(node.hover, node.target_hover, step);
                node.press = approach(node.press, node.target_press, step);
                node.focus = approach(node.focus, node.target_focus, step);
            }
            for overlay in self.overlays.values_mut() {
                let duration = if overlay.duration > 0.0 {
                    overlay.duration
                } else {
                    OVERLAY_ENTRANCE_DURATION
                };
                let overlay_step = dt / duration;
                overlay.progress = approach(overlay.progress, 1.0, overlay_step);
            }
        }
        self.nodes.retain(|_, node| {
            !(node.hover <= 0.0
                && node.press <= 0.0
                && node.focus <= 0.0
                && node.target_hover <= 0.0
                && node.target_press <= 0.0
                && node.target_focus <= 0.0)
        });
        self.is_active()
    }

    /// Whether any interaction or overlay transition is currently in flight.
    pub fn is_active(&self) -> bool {
        if self.nodes.values().any(|node| {
            (node.hover - node.target_hover).abs() > EPSILON
                || (node.press - node.target_press).abs() > EPSILON
                || (node.focus - node.target_focus).abs() > EPSILON
        }) {
            return true;
        }
        self.overlays
            .values()
            .any(|overlay| overlay.progress < 1.0 - EPSILON)
    }

    /// Eased progress for one node. Unknown nodes report zero progress.
    pub fn progress(&self, node_id: &str) -> MotionProgress {
        match self.nodes.get(node_id) {
            Some(node) => MotionProgress {
                hover: ease_out_cubic(node.hover),
                press: ease_out_cubic(node.press),
                focus: ease_out_cubic(node.focus),
            },
            None => MotionProgress::default(),
        }
    }

    /// Whether an overlay node is still fading/scaling in.
    pub fn is_entering(&self, node_id: &str) -> bool {
        self.overlays
            .get(node_id)
            .is_some_and(|overlay| overlay.progress < 1.0 - EPSILON)
    }

    /// Eased entrance progress for an overlay node (`1.0` when not tracked).
    pub fn entrance_progress(&self, node_id: &str) -> f32 {
        self.overlays
            .get(node_id)
            .map(|overlay| ease_out_cubic(overlay.progress))
            .unwrap_or(1.0)
    }

    /// Slide-up offset in logical pixels (positive = shifted down) for an
    /// entering overlay. Static/finished overlays report `0.0`.
    pub fn overlay_slide_offset(&self, node_id: &str) -> f32 {
        match self.overlays.get(node_id) {
            Some(overlay) if overlay.progress < 1.0 - EPSILON => {
                (1.0 - ease_out_cubic(overlay.progress)) * overlay.slide
            }
            _ => 0.0,
        }
    }

    /// All currently non-zero slide offsets keyed by overlay node id.
    pub fn slide_offsets(&self) -> HashMap<String, f32> {
        self.overlays
            .keys()
            .filter_map(|id| {
                let offset = self.overlay_slide_offset(id);
                (offset.abs() > EPSILON).then(|| (id.clone(), offset))
            })
            .collect()
    }
}

/// Cubic ease-out curve used for all motion progress.
pub fn ease_out_cubic(t: f32) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let t = t.clamp(0.0, 1.0);
    let inverse = 1.0 - t;
    1.0 - inverse * inverse * inverse
}

fn approach(current: f32, target: f32, step: f32) -> f32 {
    if (current - target).abs() <= EPSILON {
        return target;
    }
    let step = step.clamp(0.0, 1.0);
    if target > current {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Roles treated as overlay surfaces for entrance transitions.
pub fn is_overlay_role(role: Role) -> bool {
    crate::overlay::is_overlay_role(role)
}

fn blend_resolved(base: ResolvedColor, target: ResolvedColor, t: f32) -> ResolvedColor {
    let blended = Color::from_resolved(base).lerp(Color::from_resolved(target), t);
    ResolvedColor {
        r: (blended.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        g: (blended.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        b: (blended.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        a: blended.a.clamp(0.0, 1.0),
    }
}

fn blend_background(
    base: Option<&CompiledBackground>,
    target: Option<&CompiledBackground>,
    t: f32,
) -> Option<CompiledBackground> {
    match (base, target) {
        (None, None) => None,
        (Some(CompiledBackground::Color(a)), Some(CompiledBackground::Color(b))) => {
            Some(CompiledBackground::Color(blend_resolved(*a, *b, t)))
        }
        (None, Some(CompiledBackground::Color(b))) => {
            Some(CompiledBackground::Color(ResolvedColor {
                a: b.a * t.clamp(0.0, 1.0),
                ..*b
            }))
        }
        (Some(CompiledBackground::Color(a)), None) => {
            Some(CompiledBackground::Color(ResolvedColor {
                a: a.a * (1.0 - t.clamp(0.0, 1.0)),
                ..*a
            }))
        }
        (
            Some(CompiledBackground::LinearGradient {
                angle: base_angle,
                stops: base_stops,
            }),
            Some(CompiledBackground::LinearGradient {
                angle: target_angle,
                stops: target_stops,
            }),
        ) if base_stops.len() == target_stops.len() => {
            let stops = base_stops
                .iter()
                .zip(target_stops.iter())
                .map(|(a, b)| CompiledGradientStop {
                    color: blend_resolved(a.color, b.color, t),
                    position: a.position + (b.position - a.position) * t.clamp(0.0, 1.0),
                })
                .collect();
            Some(CompiledBackground::LinearGradient {
                angle: base_angle + (target_angle - base_angle) * t.clamp(0.0, 1.0),
                stops,
            })
        }
        _ => {
            if t >= 0.5 {
                target.cloned()
            } else {
                base.cloned()
            }
        }
    }
}

fn blend_optional_color(
    base: Option<ResolvedColor>,
    target: Option<ResolvedColor>,
    t: f32,
) -> Option<ResolvedColor> {
    match (base, target) {
        (Some(a), Some(b)) => Some(blend_resolved(a, b, t)),
        _ => {
            if t >= 0.5 {
                target
            } else {
                base
            }
        }
    }
}

fn blend_border(
    base: Option<&CompiledBorder>,
    target: Option<&CompiledBorder>,
    t: f32,
) -> Option<CompiledBorder> {
    if base.is_none() && target.is_none() {
        return None;
    }
    let t = t.clamp(0.0, 1.0);
    let width = match (
        base.and_then(|border| border.width),
        target.and_then(|border| border.width),
    ) {
        (Some(a), Some(b)) => Some(a + (b - a) * t),
        (Some(a), None) => Some(a * (1.0 - t)),
        (None, Some(b)) => Some(b * t),
        (None, None) => None,
    };
    let color = match (
        base.and_then(|border| border.color),
        target.and_then(|border| border.color),
    ) {
        (Some(a), Some(b)) => Some(blend_resolved(a, b, t)),
        (Some(a), None) => Some(a.with_alpha(1.0 - t)),
        (None, Some(b)) => Some(b.with_alpha(t)),
        (None, None) => None,
    };
    let pick_target = t >= 0.5;
    let (style, sides) = if pick_target {
        (
            target
                .and_then(|border| border.style)
                .or_else(|| base.and_then(|b| b.style)),
            target
                .and_then(|border| border.sides)
                .or_else(|| base.and_then(|b| b.sides)),
        )
    } else {
        (
            base.and_then(|border| border.style)
                .or_else(|| target.and_then(|b| b.style)),
            base.and_then(|border| border.sides)
                .or_else(|| target.and_then(|b| b.sides)),
        )
    };
    Some(CompiledBorder {
        width,
        color,
        style,
        sides,
    })
}

fn blend_radius(
    base: Option<&CompiledRadius>,
    target: Option<&CompiledRadius>,
    t: f32,
) -> Option<CompiledRadius> {
    if base.is_none() && target.is_none() {
        return None;
    }
    let t = t.clamp(0.0, 1.0);
    let corner = |a: Option<f32>, b: Option<f32>| -> Option<f32> {
        if a.is_none() && b.is_none() {
            None
        } else {
            let a = a.unwrap_or(0.0);
            let b = b.unwrap_or(0.0);
            Some(a + (b - a) * t)
        }
    };
    Some(CompiledRadius {
        top_left: corner(
            base.and_then(|r| r.top_left),
            target.and_then(|r| r.top_left),
        ),
        top_right: corner(
            base.and_then(|r| r.top_right),
            target.and_then(|r| r.top_right),
        ),
        bottom_right: corner(
            base.and_then(|r| r.bottom_right),
            target.and_then(|r| r.bottom_right),
        ),
        bottom_left: corner(
            base.and_then(|r| r.bottom_left),
            target.and_then(|r| r.bottom_left),
        ),
    })
}

fn blend_text(
    base: Option<&CompiledTextStyle>,
    target: Option<&CompiledTextStyle>,
    t: f32,
) -> Option<CompiledTextStyle> {
    let pick_target = t >= 0.5;
    match (base, target) {
        (None, None) => None,
        (Some(a), Some(b)) => {
            let font_size = match (a.font_size, b.font_size) {
                (Some(CompiledFontSize::Px(x)), Some(CompiledFontSize::Px(y))) => {
                    Some(CompiledFontSize::Px(x + (y - x) * t.clamp(0.0, 1.0)))
                }
                _ => {
                    if pick_target {
                        b.font_size
                    } else {
                        a.font_size
                    }
                }
            };
            let font_weight = match (a.font_weight, b.font_weight) {
                (Some(x), Some(y)) => Some(
                    (f32::from(x) + (f32::from(y) - f32::from(x)) * t.clamp(0.0, 1.0)).round()
                        as u16,
                ),
                _ => {
                    if pick_target {
                        b.font_weight
                    } else {
                        a.font_weight
                    }
                }
            };
            let letter_spacing = match (a.letter_spacing, b.letter_spacing) {
                (Some(x), Some(y)) => Some(x + (y - x) * t.clamp(0.0, 1.0)),
                _ => {
                    if pick_target {
                        b.letter_spacing
                    } else {
                        a.letter_spacing
                    }
                }
            };
            Some(CompiledTextStyle {
                font_family: if pick_target {
                    b.font_family.clone()
                } else {
                    a.font_family.clone()
                },
                font_size,
                font_weight,
                line_height: if pick_target {
                    b.line_height.clone()
                } else {
                    a.line_height.clone()
                },
                letter_spacing,
                italic: if pick_target { b.italic } else { a.italic },
                text_transform: if pick_target {
                    b.text_transform
                } else {
                    a.text_transform
                },
                text_align: if pick_target {
                    b.text_align
                } else {
                    a.text_align
                },
                truncate: if pick_target { b.truncate } else { a.truncate },
                underline: if pick_target {
                    b.underline
                } else {
                    a.underline
                },
                color: blend_optional_color(a.color, b.color, t),
            })
        }
        _ => {
            if pick_target {
                target.cloned()
            } else {
                base.cloned()
            }
        }
    }
}

/// Blends two compiled styles by `progress` (`0.0` = base, `1.0` = target).
///
/// Colors (background, gradient stops, foreground, border color, text color),
/// border width, radius, opacity and text size/weight are interpolated. Fields
/// without a meaningful interpolation (shadows, layout boxes, enums) switch to
/// the target at the midpoint.
pub fn blend_compiled_style(
    base: &CompiledStyle,
    target: &CompiledStyle,
    progress: f32,
) -> CompiledStyle {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pick_target = t >= 0.5;
    let mut out = base.clone();
    out.background = blend_background(base.background.as_ref(), target.background.as_ref(), t);
    out.foreground = blend_optional_color(base.foreground, target.foreground, t);
    out.border = blend_border(base.border.as_ref(), target.border.as_ref(), t);
    out.radius = blend_radius(base.radius.as_ref(), target.radius.as_ref(), t);
    out.shadow = if pick_target {
        target.shadow.clone()
    } else {
        base.shadow.clone()
    };
    let opacity_base = base.opacity.unwrap_or(1.0);
    let opacity_target = target.opacity.unwrap_or(1.0);
    out.opacity = if base.opacity.is_some() || target.opacity.is_some() {
        Some((opacity_base + (opacity_target - opacity_base) * t).clamp(0.0, 1.0))
    } else {
        None
    };
    out.text = blend_text(base.text.as_ref(), target.text.as_ref(), t);
    out.padding = if pick_target {
        target.padding.clone()
    } else {
        base.padding.clone()
    };
    out.margin = if pick_target {
        target.margin.clone()
    } else {
        base.margin.clone()
    };
    out.width = if pick_target {
        target.width
    } else {
        base.width
    };
    out.height = if pick_target {
        target.height
    } else {
        base.height
    };
    out.min_width = if pick_target {
        target.min_width
    } else {
        base.min_width
    };
    out.max_width = if pick_target {
        target.max_width
    } else {
        base.max_width
    };
    out.min_height = if pick_target {
        target.min_height
    } else {
        base.min_height
    };
    out.max_height = if pick_target {
        target.max_height
    } else {
        base.max_height
    };
    out.grow = if pick_target { target.grow } else { base.grow };
    out.flex_1 = if pick_target {
        target.flex_1
    } else {
        base.flex_1
    };
    out.shrink = if pick_target {
        target.shrink
    } else {
        base.shrink
    };
    out.align_self = if pick_target {
        target.align_self
    } else {
        base.align_self
    };
    out.justify = if pick_target {
        target.justify
    } else {
        base.justify
    };
    out.align = if pick_target {
        target.align
    } else {
        base.align
    };
    out.wrap = if pick_target { target.wrap } else { base.wrap };
    out.gap = if pick_target { target.gap } else { base.gap };
    out.overflow = if pick_target {
        target.overflow
    } else {
        base.overflow
    };
    out.cursor = if pick_target {
        target.cursor
    } else {
        base.cursor
    };
    out.z_index = if pick_target {
        target.z_index
    } else {
        base.z_index
    };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn first_sync_snaps_and_later_changes_animate_with_easing() {
        let mut motion = MotionController::new();
        motion.sync_targets(Some("a"), None, None, &ids(&["a"]), &[], false);
        assert_eq!(motion.progress("a").hover, 1.0);
        assert!(!motion.is_active(), "initial frame is final-state");

        motion.sync_targets(Some("b"), None, None, &ids(&["a", "b"]), &[], false);
        assert!(motion.is_active());
        // `b` starts from zero and `a` starts easing out.
        assert_eq!(motion.progress("b").hover, 0.0);
        assert_eq!(motion.progress("a").hover, 1.0);

        motion.advance(0.09);
        let mid_b = motion.progress("b").hover;
        assert!(mid_b > 0.5 && mid_b < 1.0, "eased midpoint {mid_b}");
        assert!(motion.is_active());

        let still_active = motion.advance(0.09);
        assert!(!still_active);
        assert_eq!(motion.progress("b").hover, 1.0);
        assert_eq!(motion.progress("a").hover, 0.0);
    }

    #[test]
    fn press_and_focus_track_independently() {
        let mut motion = MotionController::new();
        motion.sync_targets(None, None, None, &ids(&["a"]), &[], false);
        motion.sync_targets(Some("a"), Some("a"), None, &ids(&["a"]), &[], false);
        motion.advance(0.1);
        motion.advance(0.1);
        let progress = motion.progress("a");
        assert_eq!(progress.hover, 1.0);
        assert_eq!(progress.press, 1.0);
        assert_eq!(progress.focus, 0.0);
        assert!(!motion.is_active());

        motion.sync_targets(None, None, Some("a"), &ids(&["a"]), &[], false);
        motion.advance(0.09);
        let progress = motion.progress("a");
        assert!(progress.focus > 0.0 && progress.focus < 1.0);
        assert!(progress.hover < 1.0 && progress.hover > 0.0);
        motion.advance(0.09);
        let progress = motion.progress("a");
        assert_eq!(progress.focus, 1.0);
        assert_eq!(progress.hover, 0.0);
        assert_eq!(progress.press, 0.0);
    }

    #[test]
    fn advance_clamps_large_and_non_finite_deltas() {
        let mut motion = MotionController::new();
        motion.sync_targets(None, None, None, &ids(&["a"]), &[], false);
        motion.sync_targets(Some("a"), None, None, &ids(&["a"]), &[], false);

        motion.advance(f32::NAN);
        assert_eq!(motion.progress("a").hover, 0.0);
        motion.advance(f32::INFINITY);
        assert_eq!(motion.progress("a").hover, 0.0);

        // A single huge step is clamped to 0.1s, not the full 0.18s duration.
        motion.advance(10.0);
        let progress = motion.progress("a").hover;
        assert!(progress > 0.5 && progress < 1.0, "clamped step {progress}");
        assert!(motion.is_active());
    }

    #[test]
    fn overlay_entrance_progresses_and_removes_on_disappear() {
        let mut motion = MotionController::new();
        motion.sync_targets(None, None, None, &ids(&["root"]), &[], false);
        assert_eq!(motion.entrance_progress("dialog"), 1.0);
        assert!(!motion.is_entering("dialog"));

        motion.sync_targets(
            None,
            None,
            None,
            &ids(&["root", "dialog"]),
            &ids(&["dialog"]),
            false,
        );
        assert!(motion.is_entering("dialog"));
        assert_eq!(motion.entrance_progress("dialog"), 0.0);
        assert!(motion.is_active());

        motion.advance(0.09);
        let mid = motion.entrance_progress("dialog");
        assert!(mid > 0.0 && mid < 1.0);
        assert!(motion.is_entering("dialog"));
        motion.advance(0.09);
        assert_eq!(motion.entrance_progress("dialog"), 1.0);
        assert!(!motion.is_entering("dialog"));
        assert!(!motion.is_active());

        // Removal drops overlay state; a later re-appearance animates again.
        motion.sync_targets(None, None, None, &ids(&["root"]), &[], false);
        assert_eq!(motion.entrance_progress("dialog"), 1.0);
        motion.sync_targets(
            None,
            None,
            None,
            &ids(&["root", "dialog"]),
            &ids(&["dialog"]),
            false,
        );
        assert!(motion.is_entering("dialog"));
        assert_eq!(motion.entrance_progress("dialog"), 0.0);
    }

    #[test]
    fn role_specific_overlay_timing_and_slide_offsets() {
        let dialog = overlay_entrance_spec(Role::Dialog).unwrap();
        assert_eq!(dialog.duration, 0.16);
        assert_eq!(dialog.slide, 0.0);
        let sheet = overlay_entrance_spec(Role::BottomSheet).unwrap();
        assert_eq!(sheet.duration, 0.20);
        assert_eq!(sheet.slide, 12.0);
        let toast = overlay_entrance_spec(Role::Toast).unwrap();
        assert_eq!(toast.duration, 0.18);
        assert_eq!(toast.slide, 12.0);
        assert!(overlay_entrance_spec(Role::Drawer).is_none());
        assert!(overlay_entrance_spec(Role::PopupMenu).is_none());
        let tooltip = overlay_entrance_spec(Role::Tooltip).unwrap();
        assert_eq!(tooltip.duration, 0.15);
        assert_eq!(tooltip.slide, 2.0);

        let mut motion = MotionController::new();
        motion.sync_targets(None, None, None, &ids(&["root"]), &[], false);
        motion.sync_targets_with_overlays(
            None,
            None,
            None,
            &ids(&["root", "dialog", "sheet", "toast"]),
            &[
                ("dialog".to_string(), dialog.duration, dialog.slide),
                ("sheet".to_string(), sheet.duration, sheet.slide),
                ("toast".to_string(), toast.duration, toast.slide),
            ],
            false,
        );
        assert_eq!(motion.overlay_slide_offset("sheet"), 12.0);
        assert_eq!(motion.overlay_slide_offset("toast"), 12.0);
        assert_eq!(motion.overlay_slide_offset("dialog"), 0.0);

        motion.advance(0.08);
        let dialog_progress = motion.entrance_progress("dialog");
        let toast_progress = motion.entrance_progress("toast");
        let sheet_progress = motion.entrance_progress("sheet");
        assert!(dialog_progress > toast_progress && toast_progress > sheet_progress);
        assert!((motion.overlay_slide_offset("dialog")).abs() < 1e-6);
        assert!(motion.overlay_slide_offset("sheet") > 0.0);
        assert!(motion.overlay_slide_offset("sheet") < 12.0);

        motion.advance(0.08);
        assert!(!motion.is_entering("dialog"));
        assert!(motion.is_entering("sheet"));
        assert!(motion.is_entering("toast"));
        motion.advance(0.04);
        assert!(!motion.is_entering("sheet"));
        assert!(!motion.is_entering("toast"));
        assert_eq!(motion.overlay_slide_offset("sheet"), 0.0);
        assert!(!motion.is_active());
    }

    #[test]
    fn first_sync_snaps_overlays_and_snap_overrides_animations() {
        let mut motion = MotionController::new();
        motion.sync_targets(
            Some("go"),
            None,
            None,
            &ids(&["go", "dialog"]),
            &ids(&["dialog"]),
            false,
        );
        assert_eq!(motion.progress("go").hover, 1.0);
        assert_eq!(motion.entrance_progress("dialog"), 1.0);
        assert!(!motion.is_active());

        // Snap=true forces any in-flight transition to its final state.
        motion.sync_targets(None, None, None, &ids(&["go"]), &[], false);
        motion.sync_targets(None, None, None, &ids(&["go"]), &[], true);
        assert_eq!(motion.progress("go").hover, 0.0);
        assert!(!motion.is_active());
    }

    #[test]
    fn disappeared_nodes_are_cleaned_up() {
        let mut motion = MotionController::new();
        motion.sync_targets(Some("a"), Some("a"), None, &ids(&["a"]), &[], false);
        motion.sync_targets(None, None, None, &ids(&["a"]), &[], false);
        motion.advance(0.05);
        assert!(motion.progress("a").hover > 0.0);
        motion.sync_targets(None, None, None, &[], &[], false);
        assert_eq!(motion.progress("a"), MotionProgress::default());
        assert!(!motion.is_active());
        assert!(motion.nodes.is_empty());

        motion.reset();
        assert!(!motion.initialized);
        assert!(motion.nodes.is_empty() && motion.overlays.is_empty());
    }

    #[test]
    fn caret_blink_is_deterministic_and_can_be_disabled() {
        assert!(caret_visible_at(0.0, true));
        assert!(caret_visible_at(CARET_BLINK_HALF_PERIOD - 0.01, true));
        assert!(!caret_visible_at(CARET_BLINK_HALF_PERIOD, true));
        assert!(!caret_visible_at(CARET_BLINK_HALF_PERIOD * 1.5, true));
        assert!(caret_visible_at(CARET_BLINK_HALF_PERIOD * 2.0, true));
        assert!(caret_visible_at(0.0, false));
        assert!(caret_visible_at(CARET_BLINK_HALF_PERIOD, false));
        assert!(caret_visible_at(f32::NAN, true));

        let first = next_caret_flip(0.0, true).expect("flip");
        assert!((first - CARET_BLINK_HALF_PERIOD).abs() < 1e-5);
        let after_visible = next_caret_flip(CARET_BLINK_HALF_PERIOD + 0.03, true).expect("flip");
        assert!((after_visible - (CARET_BLINK_HALF_PERIOD - 0.03)).abs() < 1e-5);
        assert_eq!(next_caret_flip(0.0, false), None);
    }

    #[test]
    fn blend_compiled_style_interpolates_colors_border_opacity_and_text() {
        let base = CompiledStyle {
            background: Some(CompiledBackground::Color(ResolvedColor::new(0, 0, 0, 1.0))),
            foreground: Some(ResolvedColor::new(0, 0, 0, 1.0)),
            opacity: Some(1.0),
            border: Some(CompiledBorder {
                width: Some(2.0),
                color: Some(ResolvedColor::new(0, 0, 0, 1.0)),
                style: None,
                sides: None,
            }),
            radius: Some(CompiledRadius::uniform(2.0)),
            text: Some(CompiledTextStyle {
                font_family: None,
                font_size: Some(CompiledFontSize::Px(12.0)),
                font_weight: Some(400),
                line_height: None,
                letter_spacing: None,
                italic: None,
                text_transform: None,
                text_align: None,
                truncate: None,
                underline: None,
                color: Some(ResolvedColor::new(0, 0, 0, 1.0)),
            }),
            ..Default::default()
        };

        let mut target = base.clone();
        target.background = Some(CompiledBackground::Color(ResolvedColor::new(
            200, 100, 0, 1.0,
        )));
        target.foreground = Some(ResolvedColor::new(100, 200, 255, 1.0));
        target.opacity = Some(0.5);
        target.border = Some(CompiledBorder {
            width: Some(4.0),
            color: Some(ResolvedColor::new(200, 100, 0, 1.0)),
            style: None,
            sides: None,
        });
        target.radius = Some(CompiledRadius::uniform(10.0));
        target.text.as_mut().unwrap().font_size = Some(CompiledFontSize::Px(20.0));
        target.text.as_mut().unwrap().font_weight = Some(700);
        target.text.as_mut().unwrap().color = Some(ResolvedColor::new(200, 100, 0, 1.0));

        let mid = blend_compiled_style(&base, &target, 0.5);
        assert_eq!(
            mid.background,
            Some(CompiledBackground::Color(ResolvedColor::new(
                100, 50, 0, 1.0
            )))
        );
        assert_eq!(mid.foreground, Some(ResolvedColor::new(50, 100, 128, 1.0)));
        assert_eq!(mid.opacity, Some(0.75));
        let border = mid.border.unwrap();
        assert_eq!(border.width, Some(3.0));
        assert_eq!(border.color, Some(ResolvedColor::new(100, 50, 0, 1.0)));
        assert_eq!(mid.radius.unwrap().top_left, Some(6.0));
        let text = mid.text.unwrap();
        assert_eq!(text.font_size, Some(CompiledFontSize::Px(16.0)));
        assert_eq!(text.font_weight, Some(550));
        assert_eq!(text.color, Some(ResolvedColor::new(100, 50, 0, 1.0)));

        let gradient_a = CompiledBackground::LinearGradient {
            angle: 0.0,
            stops: vec![
                CompiledGradientStop {
                    color: ResolvedColor::new(0, 0, 0, 1.0),
                    position: 0.0,
                },
                CompiledGradientStop {
                    color: ResolvedColor::new(0, 0, 0, 1.0),
                    position: 1.0,
                },
            ],
        };
        let gradient_b = CompiledBackground::LinearGradient {
            angle: 90.0,
            stops: vec![
                CompiledGradientStop {
                    color: ResolvedColor::new(100, 100, 100, 1.0),
                    position: 0.0,
                },
                CompiledGradientStop {
                    color: ResolvedColor::new(200, 200, 200, 1.0),
                    position: 1.0,
                },
            ],
        };
        let blended = blend_background(Some(&gradient_a), Some(&gradient_b), 0.5);
        match blended {
            Some(CompiledBackground::LinearGradient { angle, stops }) => {
                assert_eq!(angle, 45.0);
                assert_eq!(stops[0].color, ResolvedColor::new(50, 50, 50, 1.0));
                assert_eq!(stops[1].color, ResolvedColor::new(100, 100, 100, 1.0));
            }
            other => panic!("expected gradient, got {other:?}"),
        }
    }
}
