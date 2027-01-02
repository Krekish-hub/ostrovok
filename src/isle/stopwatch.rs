//! Локальный секундомер. Время берётся из монотонных часов бодрствования Windows,
//! а не из часов, таймера обратного отсчёта или числа нарисованных кадров.
use super::ui::{Key, Part, Skin, MAIN, PLAIN};
use super::*;
use crate::paint::{r, R, TEXT};

const LAP_LIMIT: usize = 10;
const TENTH: u64 = 100;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SplitView {
    #[default]
    Total,
    Lap,
}

#[derive(Default)]
pub(super) struct Stopwatch {
    saved: u64,
    since: Option<u64>,
    laps: Vec<u64>,
    view: SplitView,
}

impl Stopwatch {
    fn running(&self) -> bool {
        self.since.is_some()
    }

    fn elapsed(&self, now: u64) -> u64 {
        self.saved.saturating_add(self.since.map_or(0, |since| now.saturating_sub(since)))
    }

    pub(super) fn toggle(&mut self, now: u64) {
        if self.running() {
            self.saved = self.elapsed(now);
            self.since = None;
        } else {
            self.since = Some(now);
        }
    }

    pub(super) fn lap(&mut self, now: u64) {
        if self.running() && self.laps.len() < LAP_LIMIT {
            self.laps.push(self.elapsed(now));
        }
    }

    fn reset(&mut self) {
        // Reset the measurement, not the way the user chose to view it.
        *self = Self { view: self.view, ..Self::default() };
    }

    fn mark(&self, n: usize) -> u64 {
        let total = self.laps[n];
        match self.view {
            SplitView::Total => total,
            SplitView::Lap => total.saturating_sub(n.checked_sub(1).map_or(0, |prev| self.laps[prev])),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(&mut self, ms: u64, running: bool, laps: &[u64]) {
        self.saved = ms;
        self.since = running.then(crate::log::awake);
        self.laps = laps.to_vec();
    }
}

fn display(ms: u64) -> String {
    let n = ms / TENTH;
    format!("{:02}:{:02}:{:02}.{}", n / 36_000, n / 600 % 60, n / 10 % 60, n % 10)
}

impl Isle {
    fn stopwatch_visible(&self) -> bool {
        self.scene == Open && self.tab == Tab::Stopwatch && !self.spot.covered
    }

    /// Обновляем цифры не чаще десяти раз в секунду и только на видимой странице.
    /// При скрытии или выходе со страницы снимаем единственный срок пробуждения.
    pub(super) fn stopwatch_scene(&mut self) {
        if !self.stopwatch_visible() || !self.stopwatch.running() {
            self.never(Due::Stopwatch);
        } else if !self.due.iter().any(|d| d.0 == Due::Stopwatch) {
            let next = TENTH - self.stopwatch.elapsed(crate::log::awake()) % TENTH;
            self.later(Due::Stopwatch, (next + 8) as f64 / 1000.0);
        }
    }

    pub(super) fn stopwatch_due(&mut self) {
        if self.stopwatch_visible() && self.stopwatch.running() {
            self.live = true;
        }
        self.stopwatch_scene();
    }

    pub(super) fn stopwatch_click(&mut self, key: &str) {
        if !self.stopwatch_visible() {
            return;
        }
        if matches!(key, "watch-view-total" | "watch-view-lap") {
            if !self.stopwatch.laps.is_empty() {
                self.stopwatch.view = if key == "watch-view-total" { SplitView::Total } else { SplitView::Lap };
                self.live = true;
            }
            return; // A display-only change must not wake or reset the stopwatch clock.
        }
        let now = crate::log::awake();
        match key {
            "watch-toggle" => self.stopwatch.toggle(now),
            "watch-reset" => self.stopwatch.reset(),
            "watch-lap" => self.stopwatch.lap(now),
            _ => return,
        }
        self.never(Due::Stopwatch);
        self.stopwatch_scene();
        self.live = true;
    }

    pub(super) fn stopwatch_page(&mut self, p: &mut Paint, a: R) {
        let key = |n| Key(Part::Home, n, 0);
        let text = display(self.stopwatch.elapsed(crate::log::awake()));
        let mut big = TEXT.size(410).bold().num().mid();
        let wide = p.exact(&text, big);
        if wide > a.w - 8.0 {
            big.size = (big.size as f32 * (a.w - 12.0) / wide) as u16;
        }
        ui::say(p, &text, big, r(a.x, a.y + 1.0, a.w, 49.0), INK);
        let start = if self.stopwatch.running() { t!("Пауза", "Pause") }
            else if self.stopwatch.saved > 0 { t!("Дальше", "Resume") }
            else { t!("Старт", "Start") };
        let w = (a.w - 16.0) / 3.0;
        let y = a.y + 54.0;
        self.pill(p, key("watch-toggle"), r(a.x, y, w, 36.0), start, MAIN);
        self.pill(p, key("watch-reset"), r(a.x + w + 8.0, y, w, 36.0), t!("Сброс", "Reset"), PLAIN);
        let lap = r(a.x + 2.0 * (w + 8.0), y, w, 36.0);
        if self.stopwatch.running() && self.stopwatch.laps.len() < LAP_LIMIT {
            self.pill(p, key("watch-lap"), lap, t!("Отметка", "Split"), PLAIN);
        } else {
            let label = if self.stopwatch.laps.len() == LAP_LIMIT { t!("10 из 10", "10 of 10") } else { t!("Отметка", "Split") };
            p.fill(lap, 18.0, FILL);
            ui::say(p, label, TEXT.mid(), lap, DIM);
        }

        ui::say(p, t!("Во сне ПК отсчёт не идёт", "PC sleep is excluded"), TEXT.size(115).mid(), r(a.x, a.y + 97.0, a.w, 25.0), DIM);
        let count = self.stopwatch.laps.len();
        if count == 0 {
            ui::say(p, t!("Отметки появятся здесь", "Splits will appear here"), TEXT.mid(), r(a.x, a.y + 148.0, a.w, 30.0), DIM);
        } else {
            for (n, (mode, id, label)) in [(SplitView::Total, "watch-view-total", t!("От старта", "From start")), (SplitView::Lap, "watch-view-lap", t!("За круг", "Lap time"))].into_iter().enumerate() {
                let active = self.stopwatch.view == mode;
                let how = if active { Skin { s: TEXT.size(115).bold(), ..MAIN } } else { Skin { s: TEXT.size(115), ..PLAIN } };
                self.pill(p, key(id), r(a.x + n as f32 * 119.0, a.y + 121.0, 112.0, 23.0), label, how);
            }
            ui::say(p, &format!("{count}/{LAP_LIMIT}"), TEXT.num().right(), r(a.x + 253.0, a.y + 121.0, a.w - 253.0, 24.0), DIM);
            let half = (a.w - 8.0) / 2.0;
            for n in 0..count {
                let x = a.x + (half + 8.0) * (n / 5) as f32;
                let y = a.y + 145.0 + (n % 5) as f32 * 20.0;
                let row = r(x, y, half, 18.0);
                if n % 2 == 0 { p.fill(row, 7.0, FILL); }
                ui::say(p, &format!("{:02}", n + 1), TEXT.size(110).num().mid(), r(x + 2.0, y, 26.0, 18.0), DIM);
                let text = display(self.stopwatch.mark(n));
                let mut font = TEXT.size(125).num().right();
                let width = p.exact(&text, font);
                if width > half - 38.0 { font.size = (font.size as f32 * (half - 41.0) / width) as u16; }
                ui::say(p, &text, font, r(x + 32.0, y, half - 36.0, 18.0), INK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::isle;

    #[test]
    fn monotonic_pauses_and_splits() {
        let mut s = Stopwatch::default();
        assert_eq!(s.elapsed(10_000), 0);
        s.toggle(1_000);
        assert_eq!(s.elapsed(3_100), 2_100);
        s.lap(3_100);
        s.toggle(3_200);
        assert_eq!(s.elapsed(999_999), 2_200);
        s.lap(999_999);
        assert_eq!(s.laps, [2_100]);
        s.toggle(1_000_000);
        assert_eq!(s.elapsed(1_000_300), 2_500);
        for n in 1..=15 {
            s.lap(1_000_000 + n * 350);
        }
        assert_eq!(s.laps.len(), LAP_LIMIT);
        assert_eq!((s.laps[0], s.laps[9]), (2_100, 5_350));
        s.reset();
        assert!(!s.running());
        assert_eq!(s.elapsed(9_000_000), 0);
        assert!(s.laps.is_empty());
    }

    #[test]
    fn time_format_is_not_frame_based() {
        assert_eq!(display(0), "00:00:00.0");
        assert_eq!(display(3_661_999), "01:01:01.9");
        assert_eq!(display(360_000_100), "100:00:00.1");
        let s = Stopwatch { saved: u64::MAX - 1, since: Some(0), ..Stopwatch::default() };
        assert_eq!(s.elapsed(42), u64::MAX);
    }

    #[test]
    fn lap_view_uses_raw_splits_and_preserves_measurement() {
        let mut s = Stopwatch::default();
        s.toggle(1_000);
        s.lap(1_155);
        s.lap(1_280);
        s.lap(1_280);
        s.toggle(1_400);
        s.toggle(80_000);
        s.lap(80_350);
        let marks = s.laps.clone();
        assert_eq!(marks, [155, 280, 280, 750]);
        assert_eq!((0..4).map(|n| s.mark(n)).collect::<Vec<_>>(), marks);
        s.view = SplitView::Lap;
        assert_eq!((0..4).map(|n| s.mark(n)).collect::<Vec<_>>(), [155, 125, 0, 470]);
        assert_eq!(s.elapsed(80_800), 1_200);
        assert_eq!(s.laps, marks);
        s.view = SplitView::Total;
        assert_eq!(s.mark(3), 750);
        s.view = SplitView::Lap;
        s.reset();
        assert!(s.view == SplitView::Lap && s.laps.is_empty() && !s.running());
        s.toggle(0);
        s.lap(u64::MAX);
        s.lap(u64::MAX);
        assert_eq!((s.mark(0), s.mark(1)), (u64::MAX, 0));
    }

    #[test]
    fn lap_view_click_keeps_timer_and_wake_schedule() {
        let mut i = isle(json!({}));
        i.start(2_000, "");
        let timer = i.pref("timer").clone();
        i.show(Tab::Timer);
        i.clicked(Key(Part::Home, "watch-open", 0));
        i.stopwatch.fixture(83_400, true, &[12_300, 62_800]);
        i.stopwatch_scene();
        let due = |i: &Isle| i.due.iter().find(|d| d.0 == Due::Stopwatch).map(|d| d.1);
        let before = due(&i);
        assert!(before.is_some());
        i.clicked(Key(Part::Home, "watch-view-lap", 0));
        assert_eq!(i.stopwatch.mark(1), 50_500);
        assert_eq!(due(&i), before);
        assert!(i.stopwatch.running());
        i.shut();
        assert!(due(&i).is_none());
        i.show(Tab::Stopwatch);
        assert_eq!(i.stopwatch.mark(1), 50_500);
        i.clicked(Key(Part::Home, "watch-toggle", 0));
        assert!(due(&i).is_none());
        i.clicked(Key(Part::Home, "watch-view-total", 0));
        assert_eq!(i.stopwatch.mark(1), 62_800);
        assert!(due(&i).is_none());
        assert_eq!(i.pref("timer"), &timer);
    }

    #[test]
    fn only_visible_page_schedules_and_timer_is_unchanged() {
        let mut i = isle(json!({}));
        i.start(2_000, "");
        let timer = i.pref("timer").clone();
        i.show(Tab::Timer);
        i.clicked(Key(Part::Home, "watch-open", 0));
        assert_eq!((i.tab, i.from), (Tab::Stopwatch, Tab::Timer));
        i.clicked(Key(Part::Home, "watch-toggle", 0));
        let due = |i: &Isle| i.due.iter().filter(|d| d.0 == Due::Stopwatch).count();
        assert_eq!(due(&i), 1);
        i.stopwatch_scene();
        assert_eq!(due(&i), 1);
        i.spot.covered = true;
        i.stopwatch_scene();
        assert_eq!(due(&i), 0);
        assert!(i.stopwatch.running());
        i.spot.covered = false;
        i.stopwatch_scene();
        assert_eq!(due(&i), 1);
        i.shut();
        assert_eq!(due(&i), 0);
        i.show(Tab::Stopwatch);
        assert_eq!(due(&i), 1);
        i.clicked(Key(Part::Home, "watch-toggle", 0));
        assert_eq!(due(&i), 0);
        i.clicked(Key(Part::Home, "watch-reset", 0));
        assert_eq!(i.pref("timer"), &timer);
        assert!(i.timer.is_some());
        i.show(Tab::Music);
        assert_eq!(due(&i), 0);
        assert!(!i.stopwatch.running());
    }
}
