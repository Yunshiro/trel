//! Deterministic motion helpers wired to `trel-theme` motion tokens.
//!
//! GPUI 0.3 exposes [`gpui::AnimationExt`] (`with_animation`/`with_spring`),
//! `App::reduce_motion()`/`App::set_reduce_motion()`, and background timers.
//! This module keeps timing, cubic-bezier easing and spring evaluation as pure,
//! frame-rate independent functions so they can be unit tested without a
//! window; the GPUI renderer consumes them for overlay/toast entry, pressed
//! feedback, spinners and progress indicators.

use std::time::Duration;

use crate::theme::{Easing, Motion};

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
}
