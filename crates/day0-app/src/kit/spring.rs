use std::time::{Duration, Instant};

use gpui::{App, ElementId, SpringConfig, SpringState, Window};

/// Default settling tolerance in the target's own units.
const DEFAULT_SPRING_EPSILON: f32 = 1e-3;
/// Clamp elapsed frame delta to 50ms so frame drops or window sleep never destabilize motion.
const MAX_FRAME_DT_SECS: f32 = 0.05;

/// Physical damped harmonic oscillator policy parameterized by perceptual response time and damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    response: Duration,
    damping: f32,
    epsilon: f32,
    travel: bool,
}

impl Spring {
    /// Creates a critically damped (`damping = 1.0`) spring with the given response duration.
    pub const fn new(response: Duration) -> Self {
        Self {
            response,
            damping: 1.0,
            epsilon: DEFAULT_SPRING_EPSILON,
            travel: true,
        }
    }

    /// Sets the damping ratio (`1.0` = critically damped / zero overshoot, `< 1.0` = underdamped).
    pub const fn with_damping(mut self, ratio: f32) -> Self {
        assert!(
            ratio.is_finite() && ratio >= 0.0,
            "spring damping ratio must be finite and non-negative"
        );
        self.damping = ratio;
        self
    }

    /// Sets the positional settling tolerance.
    pub const fn with_epsilon(mut self, epsilon: f32) -> Self {
        assert!(
            epsilon.is_finite() && epsilon > 0.0,
            "spring epsilon must be finite and positive"
        );
        self.epsilon = epsilon;
        self
    }

    /// Controls whether the spring animates toward targets (`true`) or adopts them immediately (`false`).
    pub const fn with_travel(mut self, travel: bool) -> Self {
        self.travel = travel;
        self
    }

    /// Returns the settling tolerance.
    pub const fn epsilon(self) -> f32 {
        self.epsilon
    }

    #[inline]
    fn config(self) -> SpringConfig {
        let w = std::f32::consts::TAU / self.response.as_secs_f32();
        SpringConfig::new(w * w, 2.0 * self.damping * w, 1.0)
    }
}

#[derive(Clone, Copy, Debug)]
struct SpringTrack {
    position: f32,
    velocity: f32,
    target: f32,
    updated_at: Instant,
}

#[inline]
fn is_settled(state: SpringState, target: f32, epsilon: f32) -> bool {
    (state.position - target).abs() <= epsilon && state.velocity.abs() <= epsilon * 10.0
}

#[inline]
fn step_analytic(
    policy: Spring,
    position: f32,
    velocity: f32,
    prev_target: f32,
    dt_secs: f32,
) -> SpringState {
    let dt = dt_secs.clamp(0.0, MAX_FRAME_DT_SECS);
    if dt == 0.0 {
        return SpringState { position, velocity };
    }
    policy
        .config()
        .step(SpringState { position, velocity }, prev_target, dt)
}

/// Evaluates a stateful spring channel keyed by `id` toward `target`.
///
/// - On first render, adopts `target` immediately with zero velocity.
/// - Respects `cx.reduce_motion()` and zero response durations by snapping immediately without RAF.
/// - Resting fast-path performs zero state writes and schedules zero animation frames.
/// - Preserves velocity across mid-flight target changes for seamless retargeting.
pub fn spring(
    id: impl Into<ElementId>,
    target: f32,
    policy: Spring,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let key = ElementId::NamedChild(std::sync::Arc::new(id.into()), "__day0-kit-spring".into());
    let now = Instant::now();

    let state = window.use_keyed_state(key, cx, |_, _| SpringTrack {
        position: target,
        velocity: 0.0,
        target,
        updated_at: now,
    });

    let snap = *state.read(cx);

    // Resting fast-path: zero writes, zero RAF.
    if snap.position == target && snap.velocity == 0.0 {
        return target;
    }

    if cx.reduce_motion() || !policy.travel || policy.response.is_zero() || !target.is_finite() {
        state.update(cx, |s, _| {
            s.position = target;
            s.velocity = 0.0;
            s.target = target;
            s.updated_at = now;
        });
        return target;
    }

    // Advance over the elapsed frame governed by the previous target, then adopt the new target.
    let elapsed = now.saturating_duration_since(snap.updated_at).as_secs_f32();
    let stepped = step_analytic(policy, snap.position, snap.velocity, snap.target, elapsed);

    if is_settled(stepped, target, policy.epsilon) {
        state.update(cx, |s, _| {
            s.position = target;
            s.velocity = 0.0;
            s.target = target;
            s.updated_at = now;
        });
        return target;
    }

    state.update(cx, |s, _| {
        s.position = stepped.position;
        s.velocity = stepped.velocity;
        s.target = target;
        s.updated_at = now;
    });
    window.request_animation_frame();
    stepped.position
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        let policy = Spring::new(Duration::from_millis(320)).with_damping(0.92);
        let target = 100.0_f32;
        let mut state = SpringState {
            position: 0.0,
            velocity: 0.0,
        };

        let mut settled = false;
        for _ in 0..180 {
            state = step_analytic(policy, state.position, state.velocity, target, 1.0 / 60.0);
            if is_settled(state, target, policy.epsilon) {
                settled = true;
                break;
            }
        }

        assert!(settled, "spring failed to settle within 3s: {state:?}");
        assert!((state.position - target).abs() <= policy.epsilon);
    }

    #[test]
    fn critically_damped_spring_has_zero_overshoot() {
        let policy = Spring::new(Duration::from_millis(320)).with_damping(1.0);
        let target = 1.0_f32;
        let mut state = SpringState {
            position: 0.0,
            velocity: 0.0,
        };

        let mut max_pos = 0.0_f32;
        let mut settled = false;
        for _ in 0..180 {
            state = step_analytic(policy, state.position, state.velocity, target, 1.0 / 120.0);
            max_pos = max_pos.max(state.position);
            assert!(
                state.position <= target + 1e-5,
                "critically damped spring overshot target: {}",
                state.position
            );
            if is_settled(state, target, policy.epsilon) {
                settled = true;
                break;
            }
        }

        assert!(settled, "critically damped spring did not settle");
        assert!(max_pos <= target + 1e-5);
    }

    #[test]
    fn large_frame_drop_dt_is_clamped_and_stable() {
        let policy = Spring::new(Duration::from_millis(220)).with_damping(1.0);
        let stepped = step_analytic(policy, 0.0, 0.0, 240.0, 10.0);
        assert!(stepped.position.is_finite());
        assert!(stepped.velocity.is_finite());
        assert!(stepped.position > 0.0 && stepped.position <= 240.0);
    }
}
