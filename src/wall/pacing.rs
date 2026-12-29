use std::time::{Duration, Instant};

/// Refresh rate may change without changing desktop pixel dimensions.
/// Child windows may miss display broadcasts, so also check infrequently.
pub(super) struct Refresh {
    hz: u32,
    checked: Instant,
    again: Option<Instant>,
}

impl Refresh {
    pub(super) fn new(now: Instant, hz: Option<u32>) -> Self {
        Self { hz: hz.filter(|hz| *hz > 1).unwrap_or(60), checked: now, again: None }
    }

    pub(super) fn hz(&self) -> u32 { self.hz }

    pub(super) fn update(&mut self, now: Instant, changed: bool, read: impl FnOnce() -> Option<u32>) -> bool {
        let again = self.again.is_some_and(|at| now >= at);
        if !changed && !again && now.duration_since(self.checked) < Duration::from_secs(5) { return false; }
        self.checked = now;
        // Broadcasts can precede the restored mode, even when the first query succeeds.
        self.again = if changed { Some(now + Duration::from_millis(500)) } else { None };
        let Some(hz) = read().filter(|hz| *hz > 1) else { return false };
        let changed = self.hz != hz;
        self.hz = hz;
        changed
    }
}

/// Preserve the existing choice of integral VSync intervals.
pub(super) fn pace(refresh: u32, fps: u32) -> u32 {
    ((refresh as f32 / fps as f32).round() as u32).clamp(1, 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_changes_with_same_resolution() {
        let now = Instant::now();
        let mut refresh = Refresh::new(now, Some(60));
        let intervals: Vec<_> = [60, 240, 165, 60].into_iter().map(|hz| {
            refresh.update(now, true, || Some(hz));
            pace(refresh.hz(), 60)
        }).collect();
        assert_eq!(intervals, [1, 4, 3, 1]);
    }

    #[test]
    fn fallback_checks_are_infrequent_and_keep_last_valid_rate() {
        let now = Instant::now();
        let mut refresh = Refresh::new(now, Some(240));
        let mut reads = 0;
        for n in 1..=240 {
            refresh.update(now + Duration::from_millis(n * 250), false, || { reads += 1; None });
        }
        assert_eq!(reads, 12);
        assert_eq!(refresh.hz(), 240);
        assert!(refresh.update(now + Duration::from_secs(61), true, || Some(60)));
        assert_eq!(refresh.hz(), 60);
    }

    #[test]
    fn invalid_or_unchanged_modes_do_not_reset_animation_timing() {
        let now = Instant::now();
        for bad in [None, Some(0), Some(1)] {
            assert_eq!(Refresh::new(now, bad).hz(), 60);
            let mut refresh = Refresh::new(now, Some(165));
            assert!(!refresh.update(now, true, || bad));
            assert!(!refresh.update(now, true, || Some(165)));
            assert_eq!(refresh.hz(), 165);
        }
    }

    #[test]
    fn rechecks_after_early_or_failed_mode_notification() {
        let now = Instant::now();
        for early in [None, Some(0), Some(1), Some(240)] {
            let mut refresh = Refresh::new(now, Some(240));
            assert!(!refresh.update(now, true, || early));
            assert!(!refresh.update(now + Duration::from_millis(250), false, || panic!("too soon")));
            assert!(refresh.update(now + Duration::from_millis(500), false, || Some(60)));
            assert_eq!(refresh.hz(), 60);
            assert!(!refresh.update(now + Duration::from_secs(1), false, || panic!("unnecessary query")));
        }
    }
}
