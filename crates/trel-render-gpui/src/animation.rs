//! Deterministic motion helpers wired to `trel-theme` motion tokens.
//!
//! GPUI 0.3 exposes [`gpui::AnimationExt`] (`with_animation`/`with_spring`),
//! `App::reduce_motion()`/`App::set_reduce_motion()`, and background timers.
//! This module keeps timing, cubic-bezier easing and spring evaluation as pure,
//! frame-rate independent functions so they can be unit tested without a
//! window; the GPUI renderer consumes them for overlay/toast entry, pressed
//! feedback, spinners and progress indicators.

use std::time::Duration;

use crate::theme::{Color, Easing, Motion, ResolvedTheme};

/// Motion token group used by the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotionSpeed {
    /// `--motion-duration-fast` (short feedback animations).
    Fast,
    /// `--motion-duration-base` (overlays, toasts, larger transitions).
    Base,
}

/// Resolved duration/easing pair for one animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionSpec {
    pub duration: Duration,
    pub easing: Easing,
}

impl MotionSpec {
    /// Builds the spec for one speed token from resolved theme motion tokens.
    pub fn from_tokens(motion: &Motion, speed: MotionSpeed) -> Self {
        let duration = match speed {
            MotionSpeed::Fast => motion.duration_fast,
            MotionSpeed::Base => motion.duration_base,
        };
        Self {
            duration,
            easing: motion.ease,
        }
    }

    /// Normalized eased progress at `elapsed` for a one-shot animation.
    ///
    /// Reduced motion resolves immediately to the end state (`1.0`).
    pub fn progress(&self, elapsed: Duration, reduced_motion: bool) -> f32 {
        transition_progress(elapsed, self.duration, self.easing, reduced_motion)
    }
}

/// Clamps a value to `0.0..=1.0`.
fn clamp01(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else if value > 0.0 {
        1.0
    } else {
        0.0
    }
}

/// Linear interpolation between `from` and `to`.
pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn bezier_axis(t: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - t;
    3.0 * inv * inv * t * p1 + 3.0 * inv * t * t * p2 + t * t * t
}

fn bezier_axis_derivative(t: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - t;
    3.0 * inv * inv * p1 + 6.0 * inv * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
}

/// Evaluates a CSS `cubic-bezier(x1, y1, x2, y2)` curve at normalized time `t`.
///
/// The x coordinate is solved for the bezier parameter with Newton iterations
/// (falling back to bisection when the derivative is flat), then the y
/// coordinate is evaluated with the same parameter. Output may overshoot
/// `0.0..=1.0` when control points lie outside the unit square, matching CSS.
pub fn ease_cubic_bezier(points: [f32; 4], t: f32) -> f32 {
    let t = clamp01(t);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let [x1, y1, x2, y2] = points;
    if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
        return t;
    }
    let mut param = t;
    for _ in 0..8 {
        let x = bezier_axis(param, x1, x2) - t;
        if x.abs() < 1.0e-6 {
            return bezier_axis(param, y1, y2);
        }
        let derivative = bezier_axis_derivative(param, x1, x2);
        if derivative.abs() < 1.0e-6 {
            break;
        }
        let next = param - x / derivative;
        if !next.is_finite() {
            break;
        }
        param = next.clamp(0.0, 1.0);
    }
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        param = (low + high) * 0.5;
        let x = bezier_axis(param, x1, x2);
        if (x - t).abs() < 1.0e-6 {
            break;
        }
        if x < t {
            low = param;
        } else {
            high = param;
        }
    }
    bezier_axis(param, y1, y2)
}

/// Evaluates a parsed [`Easing`] token at normalized time `t`.
pub fn ease(easing: Easing, t: f32) -> f32 {
    ease_cubic_bezier(easing.points, t)
}

/// Returns normalized timed progress in `0.0..=1.0` (before easing).
pub fn linear_progress(elapsed: Duration, duration: Duration) -> f32 {
    if duration.is_zero() {
        return 1.0;
    }
    clamp01(elapsed.as_secs_f32() / duration.as_secs_f32())
}

/// Eased progress of a one-shot transition; reduced motion jumps to `1.0`.
pub fn transition_progress(
    elapsed: Duration,
    duration: Duration,
    easing: Easing,
    reduced_motion: bool,
) -> f32 {
    if reduced_motion {
        return 1.0;
    }
    ease(easing, linear_progress(elapsed, duration))
}

/// Closed-form damped harmonic oscillator value for a spring moving from
/// `from` toward `to`.
///
/// `mass` defaults to `1.0`; stiffness and damping come from theme motion
/// tokens. This mirrors the analytic step used by GPUI's spring animation so
/// interrupted/retargeted springs stay deterministic and frame-rate
/// independent.
pub fn spring_value(
    stiffness: f32,
    damping: f32,
    elapsed: Duration,
    from: f32,
    to: f32,
    initial_velocity: f32,
) -> f32 {
    let stiffness = if stiffness.is_finite() && stiffness > 0.0 {
        stiffness
    } else {
        240.0
    };
    let damping = if damping.is_finite() && damping >= 0.0 {
        damping
    } else {
        28.0
    };
    let t = elapsed.as_secs_f32().max(0.0);
    if t == 0.0 {
        return from;
    }
    let mass = 1.0f32;
    let omega = (stiffness / mass).sqrt();
    let ratio = damping / (2.0 * (stiffness * mass).sqrt());
    let displacement = from - to;
    let offset = if (ratio - 1.0).abs() < 1.0e-4 {
        // Critically damped.
        let exp = (-omega * t).exp();
        exp * (displacement + (initial_velocity + omega * displacement) * t)
    } else if ratio < 1.0 {
        // Under-damped (may overshoot).
        let decay = ratio * omega;
        let damped = omega * (1.0 - ratio * ratio).sqrt();
        let exp = (-decay * t).exp();
        let c1 = displacement;
        let c2 = (initial_velocity + decay * displacement) / damped;
        exp * (c1 * (damped * t).cos() + c2 * (damped * t).sin())
    } else {
        // Over-damped.
        let root = (ratio * ratio - 1.0).sqrt();
        let r1 = -omega * (ratio - root);
        let r2 = -omega * (ratio + root);
        let c1 = (initial_velocity - r2 * displacement) / (r1 - r2);
        let c2 = displacement - c1;
        c1 * (r1 * t).exp() + c2 * (r2 * t).exp()
    };
    to + offset
}

/// Whether a spring has visually settled (distance and velocity below `epsilon`).
pub fn spring_settled(
    stiffness: f32,
    damping: f32,
    elapsed: Duration,
    from: f32,
    to: f32,
    initial_velocity: f32,
    epsilon: f32,
) -> bool {
    let value = spring_value(stiffness, damping, elapsed, from, to, initial_velocity);
    if (value - to).abs() > epsilon {
        return false;
    }
    let dt = Duration::from_millis(1);
    let next = spring_value(stiffness, damping, elapsed + dt, from, to, initial_velocity);
    ((next - value) / dt.as_secs_f32()).abs() <= 30.0 * epsilon.max(0.001)
}

/// Deterministic, cancelable and retargetable scalar animation.
///
/// This is the reusable interruptible-animation primitive for native hosts and
/// renderer helpers. It supports both eased timed transitions (theme `--ease`
/// and duration tokens) and closed-form springs. Calling [`Self::retarget`]
/// starts a new segment from the current value so reversals/retargets never
/// jump; [`Self::cancel`] freezes the current value. With `reduced_motion` all
/// queries and advances resolve immediately to the target.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationController {
    from: f32,
    to: f32,
    elapsed: Duration,
    curve: AnimationCurve,
    active: bool,
    /// Value captured by the last advance/cancel for continuity checks.
    last_value: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AnimationCurve {
    Eased {
        duration: Duration,
        easing: Easing,
    },
    Spring {
        stiffness: f32,
        damping: f32,
        initial_velocity: f32,
    },
}

impl AnimationController {
    /// Creates an eased controller from `from` to `to` using a theme motion spec.
    pub fn eased(from: f32, to: f32, spec: MotionSpec) -> Self {
        Self {
            from,
            to,
            elapsed: Duration::ZERO,
            curve: AnimationCurve::Eased {
                duration: spec.duration,
                easing: spec.easing,
            },
            active: from != to,
            last_value: from,
        }
    }

    /// Creates a spring controller from `from` to `to`.
    pub fn spring(from: f32, to: f32, stiffness: f32, damping: f32, initial_velocity: f32) -> Self {
        Self {
            from,
            to,
            elapsed: Duration::ZERO,
            curve: AnimationCurve::Spring {
                stiffness,
                damping,
                initial_velocity,
            },
            active: from != to || initial_velocity != 0.0,
            last_value: from,
        }
    }

    /// Creates a controller already settled at `value`.
    pub fn settled(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            elapsed: Duration::ZERO,
            curve: AnimationCurve::Eased {
                duration: Duration::ZERO,
                easing: Easing::default(),
            },
            active: false,
            last_value: value,
        }
    }

    /// Whether the controller still advances toward its target.
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn from(&self) -> f32 {
        self.from
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Normalized eased progress (`0.0..=1.0`) for eased controllers; for
    /// springs this is the ratio `(value - from) / (to - from)` clamped to
    /// `0.0..=1.0` when the endpoints differ (otherwise `1.0`).
    pub fn progress(&self, reduced_motion: bool) -> f32 {
        if reduced_motion || !self.active {
            return 1.0;
        }
        match self.curve {
            AnimationCurve::Eased { duration, easing } => {
                transition_progress(self.elapsed, duration, easing, false)
            }
            AnimationCurve::Spring { .. } => {
                if (self.to - self.from).abs() < f32::EPSILON {
                    1.0
                } else {
                    clamp01((self.value(reduced_motion) - self.from) / (self.to - self.from))
                }
            }
        }
    }

    /// Current value at the controller's elapsed time.
    pub fn value(&self, reduced_motion: bool) -> f32 {
        if reduced_motion {
            return self.to;
        }
        if !self.active {
            return self.to;
        }
        match self.curve {
            AnimationCurve::Eased { duration, easing } => {
                let t = transition_progress(self.elapsed, duration, easing, false);
                lerp(self.from, self.to, t)
            }
            AnimationCurve::Spring {
                stiffness,
                damping,
                initial_velocity,
            } => spring_value(
                stiffness,
                damping,
                self.elapsed,
                self.from,
                self.to,
                initial_velocity,
            ),
        }
    }

    fn is_settled(&self) -> bool {
        match self.curve {
            AnimationCurve::Eased { duration, .. } => self.elapsed >= duration,
            AnimationCurve::Spring {
                stiffness,
                damping,
                initial_velocity,
            } => spring_settled(
                stiffness,
                damping,
                self.elapsed,
                self.from,
                self.to,
                initial_velocity,
                0.001,
            ),
        }
    }

    /// Advances by `dt` and returns the new value. In reduced-motion mode the
    /// controller jumps to its target and deactivates.
    pub fn advance(&mut self, dt: Duration, reduced_motion: bool) -> f32 {
        if reduced_motion {
            self.from = self.to;
            self.elapsed = Duration::ZERO;
            self.active = false;
            self.last_value = self.to;
            return self.to;
        }
        if !self.active {
            return self.to;
        }
        self.elapsed = self.elapsed.saturating_add(dt);
        let value = self.value(false);
        self.last_value = value;
        if self.is_settled() {
            self.from = self.to;
            self.active = false;
            self.last_value = self.to;
            return self.to;
        }
        value
    }

    /// Retargets to `target` from the current value, keeping continuity.
    /// Returns `true` when an active animation was (re)started. Reduced motion
    /// snaps immediately to the new target.
    pub fn retarget(&mut self, target: f32, reduced_motion: bool) -> bool {
        if reduced_motion {
            self.from = target;
            self.to = target;
            self.elapsed = Duration::ZERO;
            self.active = false;
            self.last_value = target;
            return false;
        }
        let current = self.value(false);
        if (target - current).abs() < f32::EPSILON {
            self.from = target;
            self.to = target;
            self.elapsed = Duration::ZERO;
            self.active = false;
            self.last_value = target;
            return false;
        }
        self.from = current;
        self.to = target;
        self.elapsed = Duration::ZERO;
        self.last_value = current;
        match &mut self.curve {
            AnimationCurve::Eased { .. } => {}
            AnimationCurve::Spring {
                initial_velocity, ..
            } => {
                // Preserve continuity of value; restart spring velocity from rest.
                *initial_velocity = 0.0;
            }
        }
        self.active = true;
        true
    }

    /// Cancels the animation, freezing the current displayed value.
    pub fn cancel(&mut self) -> f32 {
        let current = if self.active {
            self.value(false)
        } else {
            self.to
        };
        self.from = current;
        self.to = current;
        self.elapsed = Duration::ZERO;
        self.active = false;
        self.last_value = current;
        current
    }

    /// Snaps directly to `value` and stops.
    pub fn snap_to(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.elapsed = Duration::ZERO;
        self.active = false;
        self.last_value = value;
    }

    /// Last value produced by [`Self::advance`] or [`Self::cancel`].
    pub fn last_value(&self) -> f32 {
        self.last_value
    }
}

/// Interruptible color transition between interaction palettes.
///
/// Wraps [`AnimationController`] with [`InteractionGraph`]: call
/// [`Self::retarget`] whenever the resolved interaction state changes and
/// [`Self::colors`] to render the current interpolated palette. On retarget
/// the currently displayed palette becomes the new start, so mid-flight
/// reversals are continuous (the "interruptible" transition contract).
#[derive(Clone, Debug)]
pub struct InteractionTransition {
    graph: InteractionGraph,
    start: InteractionColors,
    to: InteractionTarget,
    controller: AnimationController,
}

impl InteractionTransition {
    /// Starts a settled transition at `state`'s resolved target.
    pub fn new(
        graph: InteractionGraph,
        state: InteractionState,
        motion: &Motion,
        reduced_motion: bool,
    ) -> Self {
        let _ = (motion, reduced_motion);
        let target = InteractionGraph::target(state);
        let colors = graph.colors(target);
        Self {
            graph,
            start: colors,
            to: target,
            controller: AnimationController::settled(1.0),
        }
    }

    pub fn target(&self) -> InteractionTarget {
        self.to
    }

    pub fn is_active(&self) -> bool {
        self.controller.is_active()
    }

    /// Resolves the new state target; if it differs from the current target,
    /// the current interpolated palette becomes the start of a new ease.
    /// With reduced motion the new target snaps into place.
    pub fn retarget(
        &mut self,
        state: InteractionState,
        motion: &Motion,
        reduced_motion: bool,
    ) -> bool {
        let next = InteractionGraph::target(state);
        if next == self.to {
            return false;
        }
        if reduced_motion {
            self.to = next;
            self.start = self.graph.colors(next);
            self.controller.snap_to(1.0);
            return false;
        }
        let current = self.colors(false);
        let spec = MotionSpec::from_tokens(motion, MotionSpeed::Fast);
        self.start = current;
        self.to = next;
        self.controller = AnimationController::eased(0.0, 1.0, spec);
        true
    }

    /// Advances the palette transition by `dt`.
    pub fn advance(&mut self, dt: Duration, reduced_motion: bool) -> f32 {
        self.controller.advance(dt, reduced_motion)
    }

    /// Returns the interpolated palette between the start and current target.
    pub fn colors(&self, reduced_motion: bool) -> InteractionColors {
        let target = self.graph.colors(self.to);
        if reduced_motion {
            return target;
        }
        let progress = self.controller.value(false).clamp(0.0, 1.0);
        self.start.lerp(target, progress)
    }
}

/// Builds a GPUI one-shot [`gpui::Animation`] from a theme motion spec.
///
/// GPUI's `AnimationExt` automatically renders one-shot animations at their end
/// state when `App::reduce_motion()` is set; when `reduced_motion` is true here
/// the caller should skip animation entirely.
pub fn gpui_animation(spec: MotionSpec) -> gpui::Animation {
    gpui::Animation::new(spec.duration).with_easing(move |t| ease(spec.easing, t))
}

/// Builds a GPUI looping [`gpui::Animation`] (repeating) using a motion spec.
pub fn gpui_looping_animation(spec: MotionSpec) -> gpui::Animation {
    gpui_animation(spec).repeat_synced()
}

/// Semantic interaction state input for the reusable transition graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InteractionState {
    pub hovered: bool,
    pub focused: bool,
    pub pressed: bool,
    pub disabled: bool,
}

impl InteractionState {
    /// Combines semantic mirrors with local pointer state. Semantic `hovered`/
    /// `pressed` flags are OR-ed with local renderer state; `focused` is the
    /// caller's resolved focus state and `disabled` inverts `enabled`.
    pub fn from_node(
        node: &trel_core::Node,
        local_hovered: bool,
        local_pressed: bool,
        focused: bool,
    ) -> Self {
        Self {
            hovered: node.state.hovered || local_hovered,
            focused,
            pressed: node.state.pressed || local_pressed,
            disabled: !node.state.enabled,
        }
    }
}

/// Priority-resolved visual target of the interaction state graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InteractionTarget {
    Normal,
    Hover,
    Focus,
    Press,
    Disabled,
}

impl InteractionTarget {
    pub fn index(self) -> usize {
        match self {
            InteractionTarget::Normal => 0,
            InteractionTarget::Hover => 1,
            InteractionTarget::Focus => 2,
            InteractionTarget::Press => 3,
            InteractionTarget::Disabled => 4,
        }
    }
}

/// Colors/opacity for one interaction target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractionColors {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    pub opacity: f32,
}

impl InteractionColors {
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            background: self.background.lerp(other.background, t),
            foreground: self.foreground.lerp(other.foreground, t),
            border: self.border.lerp(other.border, t),
            opacity: lerp(self.opacity, other.opacity, t),
        }
    }
}

/// Reusable state transition graph for buttons, cards and inputs.
///
/// The graph resolves semantic/local interaction flags to a visual target and
/// interpolates between target palettes with the theme's fast motion token
/// (or jumps immediately when reduced motion is active).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractionGraph {
    pub states: [InteractionColors; 5],
}

impl InteractionGraph {
    pub fn new(
        normal: InteractionColors,
        hover: InteractionColors,
        focus: InteractionColors,
        press: InteractionColors,
        disabled: InteractionColors,
    ) -> Self {
        Self {
            states: [normal, hover, focus, press, disabled],
        }
    }

    /// Resolves a state to its highest-priority target: disabled, pressed,
    /// hovered, focused, or normal (matches CSS `:disabled`, `:active`,
    /// `:hover`, `:focus-visible` precedence closely enough for flat themes).
    pub fn target(state: InteractionState) -> InteractionTarget {
        if state.disabled {
            InteractionTarget::Disabled
        } else if state.pressed {
            InteractionTarget::Press
        } else if state.hovered {
            InteractionTarget::Hover
        } else if state.focused {
            InteractionTarget::Focus
        } else {
            InteractionTarget::Normal
        }
    }

    pub fn colors(&self, target: InteractionTarget) -> InteractionColors {
        self.states[target.index()]
    }

    /// Resolves the visual for `state`, optionally transitioning from `from`
    /// with eased progress at `elapsed`. With reduced motion the target colors
    /// are returned immediately.
    pub fn resolve(
        &self,
        state: InteractionState,
        from: Option<InteractionTarget>,
        elapsed: Duration,
        motion: &Motion,
        reduced_motion: bool,
    ) -> InteractionColors {
        let target = Self::target(state);
        let to = self.colors(target);
        let Some(from) = from else {
            return to;
        };
        if from == target {
            return to;
        }
        let spec = MotionSpec::from_tokens(motion, MotionSpeed::Fast);
        let t = spec.progress(elapsed, reduced_motion);
        self.colors(from).lerp(to, t)
    }
}

/// Flat palette kind used by the built-in component wiring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionKind {
    /// Primary or selected button/tag.
    Primary,
    /// Secondary/default button.
    Secondary,
    /// Ghost/transparent button.
    Ghost,
    /// Input/combobox surface.
    Input,
    /// Card/list item surface.
    Card,
}

/// Builds the standard interaction graph from theme tokens.
pub fn interaction_graph(theme: &ResolvedTheme, kind: InteractionKind) -> InteractionGraph {
    let c = &theme.colors;
    let colors = InteractionColors {
        background: Color::TRANSPARENT,
        foreground: c.ink,
        border: c.hairline,
        opacity: 1.0,
    };
    let disabled = InteractionColors {
        opacity: 0.55,
        ..colors
    };
    match kind {
        InteractionKind::Primary => InteractionGraph::new(
            InteractionColors {
                background: c.btn_bg,
                foreground: c.btn_ink,
                border: c.btn_bg,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.btn_hover,
                foreground: c.btn_ink,
                border: c.btn_bg,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.btn_bg,
                foreground: c.btn_ink,
                border: c.focus_ring,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.btn_hover,
                foreground: c.btn_ink,
                border: c.focus_ring,
                opacity: 0.86,
            },
            InteractionColors {
                background: c.btn_bg,
                foreground: c.btn_ink,
                border: c.btn_bg,
                opacity: 0.55,
            },
        ),
        InteractionKind::Secondary => InteractionGraph::new(
            colors,
            InteractionColors {
                background: c.hover,
                foreground: c.ink,
                border: c.strong,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.canvas,
                foreground: c.ink,
                border: c.focus_ring,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.hover,
                foreground: c.ink,
                border: c.strong,
                opacity: 0.88,
            },
            disabled,
        ),
        InteractionKind::Ghost => InteractionGraph::new(
            colors,
            InteractionColors {
                background: c.hover,
                foreground: c.ink,
                border: Color::TRANSPARENT,
                opacity: 1.0,
            },
            InteractionColors {
                background: Color::TRANSPARENT,
                foreground: c.ink,
                border: c.focus_ring,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.hover,
                foreground: c.ink,
                border: c.focus_ring,
                opacity: 0.86,
            },
            InteractionColors {
                foreground: c.ink_muted,
                opacity: 0.55,
                ..colors
            },
        ),
        InteractionKind::Input => InteractionGraph::new(
            colors,
            InteractionColors {
                background: c.canvas,
                foreground: c.ink,
                border: c.strong,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.canvas,
                foreground: c.ink,
                border: c.ink,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.canvas,
                foreground: c.ink,
                border: c.strong,
                opacity: 0.88,
            },
            disabled,
        ),
        InteractionKind::Card => InteractionGraph::new(
            colors,
            InteractionColors {
                background: c.subtle,
                foreground: c.ink,
                border: c.hairline,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.canvas,
                foreground: c.ink,
                border: c.focus_ring,
                opacity: 1.0,
            },
            InteractionColors {
                background: c.hover,
                foreground: c.ink,
                border: c.strong,
                opacity: 1.0,
            },
            disabled,
        ),
    }
}

impl InteractionGraph {
    /// Convenience accessor returning the normal-state colors.
    pub fn normal(&self) -> InteractionColors {
        self.colors(InteractionTarget::Normal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ColorScheme;
    use trel_theme::Theme;

    #[test]
    fn cubic_bezier_hits_endpoints_and_is_monotonic() {
        let points = [0.2, 0.8, 0.2, 1.0];
        assert_eq!(ease_cubic_bezier(points, 0.0), 0.0);
        assert_eq!(ease_cubic_bezier(points, 1.0), 1.0);
        let mut previous = 0.0;
        for step in 1..=100 {
            let value = ease_cubic_bezier(points, step as f32 / 100.0);
            assert!(
                value >= previous - 1.0e-4,
                "easing should be monotonic: {previous} -> {value}"
            );
            previous = value;
        }
        // Standard theme ease is front-loaded compared to linear.
        assert!(ease_cubic_bezier(points, 0.5) > 0.5);
        assert_eq!(ease_cubic_bezier(points, -1.0), 0.0);
        assert_eq!(ease_cubic_bezier(points, 2.0), 1.0);
    }

    #[test]
    fn transitions_respect_duration_and_reduced_motion() {
        let easing = Easing::default();
        let duration = Duration::from_millis(200);
        assert_eq!(
            transition_progress(Duration::ZERO, duration, easing, false),
            0.0
        );
        assert_eq!(transition_progress(duration, duration, easing, false), 1.0);
        assert_eq!(
            transition_progress(duration / 2, duration, easing, false),
            ease(easing, 0.5)
        );
        assert_eq!(
            transition_progress(Duration::ZERO, duration, easing, true),
            1.0,
            "reduced motion resolves immediately to the end state"
        );
        assert_eq!(
            transition_progress(Duration::ZERO, Duration::ZERO, easing, false),
            1.0
        );
        assert_eq!(lerp(10.0, 20.0, 0.25), 12.5);
    }

    #[test]
    fn motion_spec_reads_resolved_theme_tokens() {
        let theme = crate::theme::ResolvedTheme::new(&Theme::light(), ColorScheme::Light);
        let fast = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Fast);
        let base = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Base);
        assert_eq!(fast.duration, Duration::from_millis(150));
        assert_eq!(base.duration, Duration::from_millis(220));
        assert_eq!(fast.easing, theme.motion.ease);
        assert_eq!(base.easing, theme.motion.ease);
        assert_eq!(
            fast.progress(Duration::from_millis(75), false),
            ease(theme.motion.ease, 0.5)
        );
    }

    #[test]
    fn spring_converges_to_target_and_can_overshoot() {
        let settled = spring_value(240.0, 28.0, Duration::from_millis(1200), 0.0, 1.0, 0.0);
        assert!(
            (settled - 1.0).abs() < 0.02,
            "spring should settle: {settled}"
        );
        assert_eq!(
            spring_value(240.0, 28.0, Duration::ZERO, 0.0, 1.0, 0.0),
            0.0
        );
        assert!(spring_settled(
            240.0,
            28.0,
            Duration::from_millis(1500),
            0.0,
            1.0,
            0.0,
            0.01
        ));
        assert!(!spring_settled(
            240.0,
            28.0,
            Duration::from_millis(10),
            0.0,
            1.0,
            0.0,
            0.01
        ));
        // Under-damped spring overshoots 1.0 at some point.
        let peak = (0..=100)
            .map(|step| spring_value(240.0, 8.0, Duration::from_millis(step * 10), 0.0, 1.0, 0.0))
            .fold(0.0f32, f32::max);
        assert!(peak > 1.0, "under-damped spring should overshoot: {peak}");
        // Fallback values keep malformed tokens safe.
        assert!(
            spring_value(f32::NAN, -1.0, Duration::from_millis(100), 0.0, 1.0, 0.0).is_finite()
        );
    }

    #[test]
    fn interaction_graph_resolves_precedence_and_interpolates() {
        let theme = crate::theme::ResolvedTheme::light();
        let graph = interaction_graph(&theme, InteractionKind::Secondary);
        let state = InteractionState {
            hovered: true,
            focused: true,
            pressed: false,
            disabled: false,
        };
        assert_eq!(
            InteractionGraph::target(state),
            InteractionTarget::Hover,
            "hover takes precedence over focus"
        );
        let pressed = InteractionState {
            pressed: true,
            ..state
        };
        assert_eq!(InteractionGraph::target(pressed), InteractionTarget::Press);
        let disabled = InteractionState {
            disabled: true,
            ..pressed
        };
        assert_eq!(
            InteractionGraph::target(disabled),
            InteractionTarget::Disabled
        );

        let normal = graph.colors(InteractionTarget::Normal);
        let hover = graph.colors(InteractionTarget::Hover);
        let spec = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Fast);
        let mid = graph.resolve(
            state,
            Some(InteractionTarget::Normal),
            spec.duration / 2,
            &theme.motion,
            false,
        );
        let expected_t = ease(spec.easing, 0.5);
        assert_eq!(
            mid.background,
            normal.background.lerp(hover.background, expected_t)
        );
        let reduced = graph.resolve(
            state,
            Some(InteractionTarget::Normal),
            Duration::ZERO,
            &theme.motion,
            true,
        );
        assert_eq!(reduced, hover, "reduced motion jumps to target");

        let node = trel_core::Node::new("n", trel_core::Role::Button, "B").with_state(
            trel_core::NodeState {
                hovered: true,
                ..Default::default()
            },
        );
        let from_node = InteractionState::from_node(&node, false, false, true);
        assert!(from_node.hovered && from_node.focused && !from_node.disabled);
        let disabled_node = trel_core::Node::new("d", trel_core::Role::Button, "D").enabled(false);
        assert!(InteractionState::from_node(&disabled_node, false, false, false).disabled);
    }

    #[test]
    fn animation_controller_eases_retargets_cancels_and_respects_reduced_motion() {
        let easing = Easing::default();
        let spec = MotionSpec {
            duration: Duration::from_millis(200),
            easing,
        };
        let mut animation = AnimationController::eased(0.0, 100.0, spec);
        assert!(animation.is_active());
        assert_eq!(animation.value(false), 0.0);
        let mid = animation.advance(Duration::from_millis(100), false);
        let expected_mid = lerp(0.0, 100.0, ease(easing, 0.5));
        assert!((mid - expected_mid).abs() < 1e-4, "{mid} vs {expected_mid}");

        // Retargeting from a mid-flight position keeps value continuity and
        // reverses direction without restarting from zero.
        assert!(animation.retarget(0.0, false));
        assert_eq!(animation.from(), mid);
        assert_eq!(animation.target(), 0.0);
        assert_eq!(animation.elapsed(), Duration::ZERO);
        let after_retarget = animation.advance(Duration::from_millis(100), false);
        assert!(after_retarget < mid, "retarget reversed direction");
        assert!(after_retarget > 0.0);

        // Cancelling freezes at the current displayed value.
        let frozen = animation.cancel();
        assert!(!animation.is_active());
        assert_eq!(animation.value(false), frozen);
        assert_eq!(animation.advance(Duration::from_millis(500), false), frozen);

        // Reduced motion snaps immediately to the target and deactivates.
        let mut reduced = AnimationController::eased(0.0, 10.0, spec);
        assert_eq!(reduced.advance(Duration::ZERO, true), 10.0);
        assert!(!reduced.is_active());
        assert!(!reduced.retarget(4.0, true));
        assert_eq!(reduced.value(true), 4.0);
        assert_eq!(reduced.value(false), 4.0);
    }

    #[test]
    fn animation_controller_spring_settles_and_can_be_retargeted() {
        let mut spring = AnimationController::spring(0.0, 1.0, 240.0, 28.0, 0.0);
        let mut elapsed = Duration::ZERO;
        let mut last = 0.0;
        for _ in 0..200 {
            elapsed += Duration::from_millis(10);
            last = spring.advance(Duration::from_millis(10), false);
            if !spring.is_active() {
                break;
            }
        }
        assert!(
            !spring.is_active(),
            "spring should settle deterministically"
        );
        assert!((last - 1.0).abs() < 0.01, "settled at {last}");
        assert_eq!(spring.value(false), 1.0);

        // Retargeting mid-flight is deterministic and continuous.
        let mut live = AnimationController::spring(0.0, 1.0, 240.0, 20.0, 0.0);
        let before = live.advance(Duration::from_millis(120), false);
        assert!(live.retarget(-1.0, false));
        assert_eq!(live.from(), before);
        let after = live.advance(Duration::from_millis(16), false);
        assert!(after < before, "retargeted spring moves toward new target");
        assert!(after > -1.0);
    }

    #[test]
    fn interaction_transition_retargets_continuously_from_current_palette() {
        let theme = crate::theme::ResolvedTheme::light();
        let graph = interaction_graph(&theme, InteractionKind::Secondary);
        let normal = InteractionState::default();
        let hover = InteractionState {
            hovered: true,
            ..Default::default()
        };
        let mut transition = InteractionTransition::new(graph, normal, &theme.motion, false);
        assert_eq!(
            transition.colors(false),
            graph.colors(InteractionTarget::Normal)
        );
        assert!(transition.retarget(hover, &theme.motion, false));
        let expected_spec = MotionSpec::from_tokens(&theme.motion, MotionSpeed::Fast);
        let mid = transition.advance(expected_spec.duration / 2, false);
        let mid_colors = transition.colors(false);
        let expected_t = ease(expected_spec.easing, 0.5);
        assert!((mid - expected_t).abs() < 1e-4);
        let expected = graph
            .colors(InteractionTarget::Normal)
            .lerp(graph.colors(InteractionTarget::Hover), expected_t);
        assert_eq!(mid_colors, expected);

        // Interrupt with a new target halfway: the new start equals the
        // currently displayed palette, so colors do not jump.
        let pressed = InteractionState {
            pressed: true,
            ..Default::default()
        };
        assert!(transition.retarget(pressed, &theme.motion, false));
        assert_eq!(transition.colors(false), mid_colors);
        assert_eq!(transition.target(), InteractionTarget::Press);
        // Later the pressed palette is reached.
        transition.advance(Duration::from_secs(1), false);
        assert_eq!(
            transition.colors(false),
            graph.colors(InteractionTarget::Press)
        );

        // Reduced motion jumps to the target immediately.
        let mut reduced = InteractionTransition::new(graph, normal, &theme.motion, true);
        assert!(!reduced.retarget(hover, &theme.motion, true));
        assert_eq!(reduced.colors(true), graph.colors(InteractionTarget::Hover));
    }
}
