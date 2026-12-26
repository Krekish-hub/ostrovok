//! Тянет ли компьютер красоту. Рывки бывают и у быстрого: грузится игра, кончилась память. Поэтому размытие и мягкие тени
//! сначала убираем ненадолго и пробуем снова, а на неделю лишь тогда, когда рывки возвращаются раз за разом.
//! Рывки рядом с игрой не в счёт: по отчётам, из-за них без размытия на неделю оставались и мощные компьютеры.
use super::{unix, Isle};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Дольше этого кадр считается медленным, с.
pub const LATE: f32 = 0.028;
/// На сколько убираем в первый раз, с. Дальше каждый раз вчетверо дольше.
const REST: f64 = 120.0;
/// После стольких раз верим, что компьютер слабый.
const SURE: u32 = 4;
/// Столько ровных движений прощают один такой раз.
const GOOD: u32 = 30;
const WEEK: f64 = 7.0 * 864e5;
/// Столько после игры на весь экран о самом компьютере не судим: её могли свернуть, и видеокарта всё ещё занята ею.
const GAME: Duration = Duration::from_secs(600);

/// Что решили.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Turn {
    /// Убрать тяжёлое на столько секунд.
    Rest(f64),
    /// Компьютер слабый.
    Weak,
    /// Попробовать всё снова.
    Full,
}

pub(super) struct Strain {
    /// Граница медленного кадра: у экрана с 30 кадрами в секунду она своя.
    pub late: f32,
    /// Медленные и все кадры этого движения.
    frames: (u32, u32),
    bad: f32,
    good: u32,
    times: u32,
    /// До какого времени обходимся без тяжёлого.
    until: Option<f64>,
    /// Когда в последний раз видели игру на весь экран.
    pub game: Option<Instant>,
}

impl Default for Strain {
    fn default() -> Strain {
        Strain { late: LATE, frames: (0, 0), bad: 0.0, good: 0, times: 0, until: None, game: None }
    }
}

impl Strain {
    /// `game`: рядом игра. Тяжёлое убираем и тогда, но ненадолго, и слабым компьютер из-за этого не считаем.
    fn step(&mut self, now: f64, dt: f32, busy: bool, game: bool) -> Option<Turn> {
        if busy {
            let first = self.frames.1 == 0;
            self.frames.0 += (dt > self.late) as u32;
            self.frames.1 += 1;
            // возвращаем в начале движения: так перемены не видно
            if first && self.until.is_some_and(|t| now >= t) {
                self.until = None;
                return Some(Turn::Full);
            }
            return None;
        }
        let (slow, all) = std::mem::take(&mut self.frames);
        // сразу после запуска подтормаживает у всех
        if self.until.is_some() || all < 6 || now < 15.0 {
            return None;
        }
        if slow as f32 / all as f32 <= 0.3 {
            self.bad = (self.bad - 0.5).max(0.0);
            self.good += 1;
            if self.good >= GOOD {
                self.good = 0;
                self.times = self.times.saturating_sub(1);
            }
            return None;
        }
        self.good = 0;
        self.bad += 1.0;
        if self.bad < 2.0 {
            return None;
        }
        self.bad = 0.0;
        if game {
            self.until = Some(now + REST);
            return Some(Turn::Rest(REST));
        }
        self.times += 1;
        if self.times >= SURE {
            self.until = Some(f64::INFINITY);
            return Some(Turn::Weak);
        }
        let rest = REST * 4f64.powi(self.times as i32 - 1);
        self.until = Some(now + rest);
        Some(Turn::Rest(rest))
    }
}

impl Isle {
    fn light(&mut self, on: bool) {
        self.lite = on;
        self.live = true;
        if let Some(p) = &mut self.p {
            p.plain = on;
        }
    }

    /// Шаг движения: замечаем рывки и решаем, хватает ли сил на размытие и тени.
    pub(super) fn judge(&mut self, dt: f32, busy: bool) {
        let game = self.strain.game.is_some_and(|t| t.elapsed() < GAME);
        let Some(turn) = self.strain.step(self.now, dt, busy, game) else { return };
        self.light(turn != Turn::Full);
        match turn {
            Turn::Rest(s) => self.jot(&format!("рывки: без размытия и теней на {} мин", (s / 60.0).round())),
            Turn::Weak => {
                self.jot("рывки возвращаются: без размытия и теней на неделю");
                self.store("tired", json!(unix()));
            }
            Turn::Full => self.jot("размытие и тени снова включены"),
        }
    }

    fn jot(&self, text: &str) {
        if !cfg!(test) {
            crate::log::note(text);
        }
    }

    /// Прошлое решение из настроек. Через неделю пробуем снова, но верим рывкам быстрее.
    pub(super) fn judged(&mut self, v: &Value) {
        let Some(t) = v.as_f64() else { return };
        let on = unix() - t < WEEK;
        self.strain = Strain { late: self.strain.late, game: self.strain.game, times: 2, until: on.then_some(f64::INFINITY), ..Strain::default() };
        self.light(on);
    }

    /// Человек сам выбрал стекло: показываем его сразу, что бы мы ни решили раньше.
    pub(super) fn insist(&mut self) {
        if !self.lite {
            return;
        }
        self.strain = Strain { late: self.strain.late, game: self.strain.game, ..Strain::default() };
        self.light(false);
        if self.pref("tired").is_number() {
            self.store("tired", Value::Null);
        }
    }

    /// Проверка: `n` движений подряд, медленных или ровных, будто островок работает уже `now` секунд.
    #[cfg(any(test, debug_assertions))]
    pub(super) fn strained(&mut self, n: usize, dt: f32, now: f64) {
        let was = std::mem::replace(&mut self.now, now);
        for _ in 0..n {
            (0..10).for_each(|_| self.judge(dt, true));
            self.judge(dt, false);
        }
        self.now = was;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    /// Одно движение из десяти кадров.
    fn go(s: &mut Strain, now: f64, dt: f32) -> Vec<Turn> {
        let mut all: Vec<Turn> = (0..10).filter_map(|_| s.step(now, dt, true, false)).collect();
        all.extend(s.step(now, dt, false, false));
        all
    }

    #[test]
    fn plays() {
        // сколько бы игра ни мешала, отдых короткий, а после неё счёт с начала
        let mut s = Strain::default();
        let mut turns = Vec::new();
        for n in 0..20 {
            let now = 20.0 + n as f64 * 130.0;
            for _ in 0..2 {
                turns.extend((0..10).filter_map(|_| s.step(now, 0.05, true, true)));
                turns.extend(s.step(now, 0.05, false, true));
            }
        }
        assert!(turns.len() > 10 && turns.iter().all(|t| [Turn::Rest(REST), Turn::Full].contains(t)), "{turns:?}");
        assert_eq!(s.times, 0);
        let mut i = isle(json!({}));
        i.strain.game = Some(Instant::now());
        (0..9).for_each(|n| i.strained(2, 0.05, 1000.0 * (n + 1) as f64));
        assert!(i.lite && i.pref("tired").is_null());
    }

    #[test]
    fn rests() {
        let mut s = Strain::default();
        assert_eq!((go(&mut s, 5.0, 0.05), go(&mut s, 6.0, 0.05), go(&mut s, 7.0, 0.05)), (vec![], vec![], vec![]), "сразу после запуска не судим");
        assert_eq!(go(&mut s, 20.0, 0.05), []);
        assert_eq!(go(&mut s, 21.0, 0.05), [Turn::Rest(120.0)]);
        assert_eq!(go(&mut s, 100.0, 0.05), [], "пока отдыхаем, рывки не считаем");
        assert_eq!(go(&mut s, 142.0, 0.004), [Turn::Full]);
        assert_eq!((go(&mut s, 150.0, 0.05), go(&mut s, 151.0, 0.05)), (vec![], vec![Turn::Rest(480.0)]));
        assert_eq!(go(&mut s, 640.0, 0.05), [Turn::Full]);
        assert_eq!(go(&mut s, 641.0, 0.05), [Turn::Rest(1920.0)]);
        assert_eq!(go(&mut s, 2600.0, 0.05), [Turn::Full]);
        assert_eq!(go(&mut s, 2601.0, 0.05), [Turn::Weak]);
        assert_eq!(go(&mut s, 1e9, 0.004), [], "слабый: сами больше не пробуем");
    }

    #[test]
    fn forgives() {
        let mut s = Strain::default();
        go(&mut s, 20.0, 0.05);
        assert_eq!(go(&mut s, 21.0, 0.05), [Turn::Rest(120.0)]);
        assert_eq!(go(&mut s, 200.0, 0.004), [Turn::Full]);
        (0..GOOD).for_each(|_| assert_eq!(go(&mut s, 201.0, 0.004), []));
        go(&mut s, 300.0, 0.05);
        assert_eq!(go(&mut s, 301.0, 0.05), [Turn::Rest(120.0)], "давний случай забыт");
        // экран с 30 кадрами в секунду не слабый компьютер
        let mut s = Strain { late: 1.7 / 30.0, ..Strain::default() };
        (0..9).for_each(|_| assert_eq!(go(&mut s, 50.0, 0.0334), []));
    }

    #[test]
    fn keeps() {
        // прежние отметки ставились после двух движений и из-за игр: им не верим
        assert!(!isle(json!({"lite": unix()})).lite && !isle(json!({"weak": unix()})).lite);
        assert!(isle(json!({"tired": unix() - 6.0 * 864e5})).lite);
        let mut i = isle(json!({"tired": unix() - 8.0 * 864e5}));
        assert!(!i.lite);
        // неделя прошла, а рывки те же: хватит двух раз вместо четырёх
        i.strained(2, 0.05, 100.0);
        assert!(i.lite && unix() - i.pref("tired").as_f64().unwrap() > WEEK);
        i.strained(1, 0.05, 2100.0);
        assert!(!i.lite);
        i.strained(1, 0.05, 2101.0);
        assert!(i.lite && unix() - i.pref("tired").as_f64().unwrap() < 1e4);
        // выбрал стекло сам
        i.keep.insert("look".into(), json!({"bg": 5}));
        i.dress_up(true);
        assert!(!i.lite && i.pref("tired").is_null());
        assert!(isle(json!({"tired": unix(), "look": {"bg": 5}})).lite, "при запуске стекло не настаивает");
    }
}
