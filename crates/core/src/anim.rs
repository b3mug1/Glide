//! Тайминги анимаций (раздел 6 ТЗ) и функции сглаживания. Чистая логика без UI.

use std::time::Duration;

/// Длительности анимаций с учётом Reduce Motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimTimings {
    pub appear: Duration,
    pub select: Duration,
    pub disappear: Duration,
}

impl AnimTimings {
    /// Defaults из ТЗ: появление 120–180 мс, выбор 90–140 мс; исчезновение короче появления.
    pub const DEFAULT: AnimTimings = AnimTimings {
        appear: Duration::from_millis(150),
        select: Duration::from_millis(110),
        disappear: Duration::from_millis(100),
    };
    /// Reduce Motion (FR-08): ни одной анимации, состояние переключается мгновенно.
    pub const NONE: AnimTimings = AnimTimings {
        appear: Duration::ZERO,
        select: Duration::ZERO,
        disappear: Duration::ZERO,
    };

    /// Умножает все длительности на `factor` (настройка `animation.duration_scale`).
    pub fn scaled(self, factor: f32) -> AnimTimings {
        AnimTimings {
            appear: self.appear.mul_f32(factor),
            select: self.select.mul_f32(factor),
            disappear: self.disappear.mul_f32(factor),
        }
    }

    pub fn for_motion(enabled: bool) -> AnimTimings {
        if enabled {
            Self::DEFAULT
        } else {
            Self::NONE
        }
    }
}

/// Прогресс 0..=1; нулевая длительность — сразу 1.
pub fn progress(elapsed: Duration, total: Duration) -> f32 {
    if total.is_zero() {
        return 1.0;
    }
    (elapsed.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
}

/// Плавное замедление к концу (cubic ease-out).
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_clamped_and_zero_duration_is_instant() {
        let d = Duration::from_millis(100);
        assert_eq!(progress(Duration::ZERO, d), 0.0);
        assert_eq!(progress(Duration::from_millis(50), d), 0.5);
        assert_eq!(progress(Duration::from_secs(5), d), 1.0);
        assert_eq!(progress(Duration::ZERO, Duration::ZERO), 1.0);
    }

    #[test]
    fn easing_endpoints_and_monotonic() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=10 {
            let v = ease_out(i as f32 / 10.0);
            assert!(v >= prev);
            prev = v;
        }
    }

    #[test]
    fn reduce_motion_disables_all_durations() {
        assert_eq!(AnimTimings::for_motion(false), AnimTimings::NONE);
        assert!(AnimTimings::for_motion(true).appear >= Duration::from_millis(120));
        assert!(AnimTimings::for_motion(true).select <= Duration::from_millis(140));
    }
}
