//! Разница счётчиков DXGI не измеряет глубину очереди и не определяет видимость окна.
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) submitted: u32,
    pub(crate) presented: u32,
    pub(crate) refresh: u32,
    pub(crate) sync_refresh: u32,
    pub(crate) qpc: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sample {
    Observed { gap: u32, repeated: bool },
    Unavailable,
    Reset,
}

#[derive(Default)]
pub(crate) struct Tracker(Cell<Option<Counts>>);

impl Tracker {
    pub(crate) fn observe(&self, counts: Option<Counts>) -> Sample {
        let Some(now) = counts.filter(|c| c.qpc > 0) else {
            self.0.set(None);
            return Sample::Unavailable;
        };
        // После разрыва сравниваем следующий снимок уже с новой точкой отсчёта.
        let previous = self.0.replace(Some(now));
        let Some(gap) = now.submitted.checked_sub(now.presented) else {
            return Sample::Reset;
        };
        if previous.is_some_and(|p| {
            now.submitted < p.submitted || now.presented < p.presented || now.qpc < p.qpc
        }) {
            return Sample::Reset;
        }
        // submitted получен отдельно и не входит в снимок статистики показа.
        let repeated = previous.is_some_and(|p| {
            now.presented == p.presented
                && now.refresh == p.refresh
                && now.sync_refresh == p.sync_refresh
                && now.qpc == p.qpc
        });
        Sample::Observed { gap, repeated }
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, Sample::*, Tracker};

    fn counts(submitted: u32, presented: u32) -> Counts {
        Counts { submitted, presented, refresh: 80, sync_refresh: 81, qpc: 100 }
    }

    #[test]
    fn zero_gap_and_progress() {
        let t = Tracker::default();
        assert_eq!(t.observe(Some(counts(7, 7))), Observed { gap: 0, repeated: false });
        assert_eq!(t.observe(Some(counts(11, 8))), Observed { gap: 3, repeated: false });
    }

    #[test]
    fn unchanged_statistics_keep_every_raw_gap() {
        let t = Tracker::default();
        for (gap, repeated) in [(1030, false), (1510, true), (1766, true)] {
            assert_eq!(t.observe(Some(counts(10 + gap, 10))), Observed { gap, repeated });
        }
    }

    #[test]
    fn unchanged_counters_do_not_imply_visibility() {
        let t = Tracker::default();
        let c = Some(counts(8, 8));
        assert_eq!(t.observe(c), Observed { gap: 0, repeated: false });
        assert_eq!(t.observe(c), Observed { gap: 0, repeated: true });
    }

    #[test]
    fn every_statistics_field_matters() {
        let t = Tracker::default();
        let c = Counts { refresh: 81, sync_refresh: 82, ..counts(20, 10) };
        for snapshot in [
            counts(20, 10),
            Counts { sync_refresh: 81, ..c },
            c,
            Counts { qpc: 101, ..c },
            Counts { presented: 11, qpc: 101, ..c },
        ] {
            assert!(matches!(t.observe(Some(snapshot)), Observed { repeated: false, .. }));
        }
    }

    #[test]
    fn unavailable_clears_history() {
        let t = Tracker::default();
        let c = counts(12, 11);
        for missing in [None, Some(Counts { qpc: 0, ..c }), Some(Counts { qpc: -1, ..c })] {
            assert_eq!(t.observe(Some(c)), Observed { gap: 1, repeated: false });
            assert_eq!(t.observe(missing), Unavailable);
        }
        assert_eq!(t.observe(Some(c)), Observed { gap: 1, repeated: false });
    }

    #[test]
    fn presented_ahead_resets_without_faking_zero() {
        let t = Tracker::default();
        assert_eq!(t.observe(Some(counts(4, 5))), Reset);
        assert_eq!(t.observe(Some(counts(6, 5))), Observed { gap: 1, repeated: true });
    }

    #[test]
    fn backwards_counters_start_a_new_sequence() {
        let first = counts(12, 8);
        for next in [counts(11, 8), counts(12, 7), Counts { qpc: 99, ..first }] {
            let t = Tracker::default();
            assert!(matches!(t.observe(Some(first)), Observed { .. }));
            assert_eq!(t.observe(Some(next)), Reset);
            assert!(matches!(t.observe(Some(next)), Observed { repeated: true, .. }));
        }
    }

    #[test]
    fn maximum_gap_and_wraparound() {
        let t = Tracker::default();
        assert_eq!(t.observe(Some(counts(u32::MAX, 0))), Observed { gap: u32::MAX, repeated: false });
        assert_eq!(t.observe(Some(counts(0, 0))), Reset);
        assert_eq!(t.observe(Some(counts(1, 0))), Observed { gap: 1, repeated: true });
    }
}
