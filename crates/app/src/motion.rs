//! Curvas e estado de movimento compartilhados pela interface.

use std::sync::atomic::{AtomicBool, Ordering};

static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

pub fn set_reduce_motion(enabled: bool) {
    REDUCE_MOTION.store(enabled, Ordering::Relaxed);
}

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

pub(crate) fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

pub fn spring_overshoot(t: f32, overshoot: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    if overshoot <= 1e-4 {
        return ease_out_cubic(t);
    }
    let mp = overshoot.clamp(1e-4, 0.95);
    let omega_d = 2.5 * std::f32::consts::PI;
    let alpha = -mp.ln() / std::f32::consts::PI;
    let raw = |u: f32| -> f32 {
        let phase = omega_d * u;
        let decay = (-alpha * phase).exp();
        1.0 - decay * (phase.cos() + alpha * phase.sin())
    };
    let end_residual = 1.0 - raw(1.0);
    raw(t) + end_residual * (t * t * t)
}

/// Avalia uma curva cubic-bezier CSS para progresso X, retornando Y.
pub fn bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let target = t.clamp(0.0, 1.0);
    let coordinate = |u: f32, p1: f32, p2: f32| {
        let inverse = 1.0 - u;
        3.0 * inverse * inverse * u * p1 + 3.0 * inverse * u * u * p2 + u * u * u
    };
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..20 {
        let middle = (low + high) * 0.5;
        if coordinate(middle, x1, x2) < target {
            low = middle;
        } else {
            high = middle;
        }
    }
    coordinate((low + high) * 0.5, y1, y2)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScalarTween {
    from: f32,
    current: f32,
    target: f32,
    elapsed_ms: f32,
    duration_ms: f32,
}

impl ScalarTween {
    pub(crate) fn new(initial: f32) -> Self {
        Self {
            from: initial,
            current: initial,
            target: initial,
            elapsed_ms: 0.0,
            duration_ms: 0.0,
        }
    }

    pub(crate) fn current(&self) -> f32 {
        self.current
    }

    pub(crate) fn target(&self) -> f32 {
        self.target
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.elapsed_ms < self.duration_ms
    }

    pub(crate) fn set_target(&mut self, next_target: f32, duration_ms: f32) {
        if (next_target - self.target).abs() <= 0.001 {
            return;
        }
        self.from = self.current;
        self.target = next_target;
        self.elapsed_ms = 0.0;
        self.duration_ms = duration_ms.max(0.0);
        if self.duration_ms <= 0.0 {
            self.current = next_target;
        }
    }

    pub(crate) fn step(&mut self, dt_ms: f32) -> f32 {
        if !self.is_animating() {
            self.current = self.target;
            return self.current;
        }
        self.elapsed_ms = (self.elapsed_ms + dt_ms.max(0.0)).min(self.duration_ms);
        if self.elapsed_ms >= self.duration_ms || self.duration_ms <= 0.0 {
            self.elapsed_ms = self.duration_ms;
            self.current = self.target;
            return self.current;
        }
        let eased = ease_out_cubic(self.elapsed_ms / self.duration_ms);
        self.current = lerp(self.from, self.target, eased);
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_endpoints_and_linear_curve_are_preserved() {
        assert!(bezier(0.0, 0.0, 0.0, 1.0, 1.0).abs() < 1e-5);
        assert!((bezier(1.0, 0.0, 0.0, 1.0, 1.0) - 1.0).abs() < 1e-5);
        assert!((bezier(0.5, 1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn reduce_motion_accessor_tracks_the_global_setting() {
        set_reduce_motion(true);
        assert!(reduce_motion());
        set_reduce_motion(false);
        assert!(!reduce_motion());
    }
}
