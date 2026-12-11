//! Small, time-based animation helpers. Times are egui input times (seconds).

use egui::{Rect, lerp};

/// Fast start, gentle stop; `t` is clamped to 0..=1.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Slow start, fast middle, gentle stop; `t` is clamped to 0..=1.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Linear 0..=1 progress of an animation that started at `start` and lasts
/// `duration` seconds.
fn linear_progress(start: f64, now: f64, duration: f32) -> f32 {
    if duration <= 0.0 {
        return 1.0;
    }
    (((now - start) as f32) / duration).clamp(0.0, 1.0)
}

/// Eased 0..=1 progress of an animation that started at `start` and lasts
/// `duration` seconds.
pub fn progress(start: f64, now: f64, duration: f32) -> f32 {
    if duration <= 0.0 {
        return 1.0;
    }
    ease_out_cubic(((now - start) as f32) / duration)
}

/// Values a `Tween` can animate.
pub trait Lerp: Copy + PartialEq {
    fn lerp(a: Self, b: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        lerp(a..=b, t)
    }
}

impl Lerp for Rect {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
    }
}

/// Animates towards a target (ease-out by default); retargeting mid-flight
/// continues smoothly from wherever the value currently is.
#[derive(Debug, Clone, Copy)]
pub struct Tween<T: Lerp> {
    from: T,
    to: T,
    start: f64,
    duration: f32,
    ease: fn(f32) -> f32,
}

impl<T: Lerp> PartialEq for Tween<T> {
    /// Compares the animation, not the easing function.
    fn eq(&self, other: &Self) -> bool {
        self.from == other.from
            && self.to == other.to
            && self.start == other.start
            && self.duration == other.duration
    }
}

impl<T: Lerp> Tween<T> {
    pub fn new(value: T) -> Self {
        Self {
            from: value,
            to: value,
            start: 0.0,
            duration: 0.0,
            ease: ease_out_cubic,
        }
    }

    pub fn with_easing(mut self, ease: fn(f32) -> f32) -> Self {
        self.ease = ease;
        self
    }

    pub fn value(&self, now: f64) -> T {
        let t = (self.ease)(linear_progress(self.start, now, self.duration));
        T::lerp(self.from, self.to, t)
    }

    pub fn target(&self) -> T {
        self.to
    }

    /// Starts moving to `to`, unless it is already the target.
    pub fn set(&mut self, to: T, now: f64, duration: f32) {
        if to == self.to {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.start = now;
        self.duration = duration;
    }

    /// Jumps straight to `value`.
    pub fn snap(&mut self, value: T) {
        *self = Self::new(value).with_easing(self.ease);
    }

    pub fn is_animating(&self, now: f64) -> bool {
        linear_progress(self.start, now, self.duration) < 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2};

    #[test]
    fn ease_out_cubic_hits_endpoints_and_clamps() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
        // Ease-out: more than half way at the midpoint.
        assert!(ease_out_cubic(0.5) > 0.8);
    }

    #[test]
    fn ease_in_out_cubic_starts_slow_and_is_symmetric() {
        assert_eq!(ease_in_out_cubic(0.0), 0.0);
        assert_eq!(ease_in_out_cubic(1.0), 1.0);
        assert_eq!(ease_in_out_cubic(0.5), 0.5);
        assert!(ease_in_out_cubic(0.1) < 0.05);
        assert!((ease_in_out_cubic(0.2) + ease_in_out_cubic(0.8) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_tween_can_use_another_easing() {
        let mut t = Tween::new(0.0_f32).with_easing(ease_in_out_cubic);
        t.set(100.0, 0.0, 1.0);
        assert!((t.value(0.5) - 50.0).abs() < 1e-3);
        assert!(t.value(0.1) < 5.0);
    }

    #[test]
    fn progress_runs_from_start_for_duration() {
        assert_eq!(progress(10.0, 10.0, 0.2), 0.0);
        assert_eq!(progress(10.0, 10.2, 0.2), 1.0);
        assert_eq!(progress(10.0, 11.0, 0.2), 1.0);
        assert!(progress(10.0, 10.1, 0.2) > 0.5);
    }

    #[test]
    fn tween_starts_settled_then_moves_to_new_target() {
        let mut t = Tween::new(0.0_f32);
        assert_eq!(t.value(0.0), 0.0);
        t.set(100.0, 1.0, 0.2);
        assert_eq!(t.value(1.0), 0.0);
        assert_eq!(t.value(1.2), 100.0);
        assert!(!t.is_animating(1.2));
        assert!(t.is_animating(1.1));
    }

    #[test]
    fn retargeting_mid_flight_continues_from_the_current_value() {
        let mut t = Tween::new(0.0_f32);
        t.set(100.0, 0.0, 0.2);
        let mid = t.value(0.1);
        t.set(0.0, 0.1, 0.2);
        assert_eq!(t.value(0.1), mid);
    }

    #[test]
    fn setting_the_same_target_does_not_restart() {
        let mut t = Tween::new(0.0_f32);
        t.set(100.0, 0.0, 0.2);
        let before = t.value(0.1);
        t.set(100.0, 0.1, 0.2);
        assert_eq!(t.value(0.1), before);
        assert_eq!(t.value(0.2), 100.0);
    }

    #[test]
    fn snap_jumps_without_animating() {
        let mut t = Tween::new(0.0_f32);
        t.set(100.0, 0.0, 0.2);
        t.snap(5.0);
        assert_eq!(t.value(0.05), 5.0);
        assert!(!t.is_animating(0.05));
    }

    #[test]
    fn rects_interpolate_corner_by_corner() {
        let mut t = Tween::new(Rect::from_min_max(pos2(0., 0.), pos2(10., 10.)));
        t.set(
            Rect::from_min_max(pos2(100., 100.), pos2(110., 110.)),
            0.0,
            0.2,
        );
        assert_eq!(
            t.value(0.2),
            Rect::from_min_max(pos2(100., 100.), pos2(110., 110.))
        );
        let mid = t.value(0.1);
        assert!(mid.min.x > 0. && mid.min.x < 100.);
        assert!((mid.width() - 10.).abs() < 0.001);
    }
}
