//! Погода, музыка, компьютер, заметки и заряд: карточки, которые живут от сообщений программы.
use super::super::cells;
use super::super::sky::{self, Kindly, Now, WEEK};
use super::super::tune;
use super::super::ui::{fade, Kind as Hit};
use super::super::*;
use super::cards::{key, mid, strip, Face, Pen, Strip, PAD, SMALL};
use super::feed::{Air, LONG};
use super::grid::Size;
use crate::lang::{cent, many};
use crate::paint::{mix, r, Paint, C, R, S, TEXT};

const SUN: &str = "O12 12 4M12 3.500v2M12 18.500v2M3.500 12h2M18.500 12h2M6 6l1.400 1.400M16.600 16.600 18 18M18 6l-1.400 1.400M7.400 16.600 6 18";
const NOTE: &str = "M9 17.500V6l10-2v11.500O6.500 17.500 2.500O16.500 15.500 2.500";
const LIST: &str = "M3.500 7l2 2 3.500-4M3.500 16l2 2 3.500-4M12.500 7.500h8M12.500 16.500h8";
const TICK: &str = "M7 12.400l3.400 3.400 6.600-7.200";
const PLUS: &str = "M12 6v12M6 12h12";
const PLUG: &str = "Q3 8 15 8 2M21 11v2M6 11v2M9 11v2";
const BOLT: &str = "M13.2 7.5 8.8 13.6h2.7L10.8 18.5l4.4-6.1h-2.7z";
const LAPTOP: [&str; 2] = ["M5.500 5.500h13A1.500 1.500 0 0 1 20 7v8.500H4V7A1.500 1.500 0 0 1 5.500 5.500z", "M2.500 18.500h19"];

const BIG: S = TEXT.bold().num().show();
fn network_rate(v: f32) -> String {
    let v = if v < 10.0 { format!("{v:.2}") } else if v < 100.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    v.replace('.', t!(",", "."))
}

const WHITE: C = 0xffffffff;
/// Тихие слова поверх неба и обложки.
const PALE: C = 0xffffffc4;

/// Верх и низ неба на карточке погоды.
fn heaven(kind: Kindly, day: bool) -> (C, C) {
    use Kindly::*;
    match (kind, day) {
        (Clear, true) => (0x2a74d9ff, 0x74b8f4ff),
        (Few, true) => (0x3b78c4ff, 0x86b2deff),
        (Clear | Few, false) => (0x0b1034ff, 0x303d82ff),
        (Cloud, true) => (0x536478ff, 0x8b9bafff),
        (Fog, true) => (0x606b79ff, 0x98a1acff),
        (Snow, true) => (0x55708fff, 0x9db3caff),
        (Rain, true) => (0x31445cff, 0x647b93ff),
        (Storm, _) => (0x1f2338ff, 0x4d5473ff),
        (_, false) => (0x161c2dff, 0x3b4660ff),
    }
}

/// Точки линии в мягкую кривую. Наклон в точке как у соседей, а на вершине ровный: выше настоящего числа она не поднимется.
fn curve(dots: &[(f32, f32)]) -> String {
    let Some(first) = dots.first() else { return String::new() };
    let slope = |n: usize| {
        let (Some(a), Some(c)) = (n.checked_sub(1).map(|n| dots[n]), dots.get(n + 1)) else { return 0.0 };
        let b = dots[n];
        let (one, two) = ((b.1 - a.1) / (b.0 - a.0).max(0.01), (c.1 - b.1) / (c.0 - b.0).max(0.01));
        if one * two <= 0.0 { 0.0 } else { 2.0 * one * two / (one + two) }
    };
    let mut d = format!("M{:.2} {:.2}", first.0, first.1);
    for (n, w) in dots.windows(2).enumerate() {
        let ((x, y), (to, low)) = (w[0], w[1]);
        let third = (to - x) / 3.0;
        d += &format!("C{:.2} {:.2} {:.2} {:.2} {to:.2} {low:.2}", x + third, y + slope(n) * third, to - third, low - slope(n + 1) * third);
    }
    d
}

impl Face {
    // ---------- погода ----------

    pub(super) fn sky(&mut self, c: &mut Pen) {
        let Some(n) = c.f.sky().cloned() else {
            let (title, more, ask) = match c.f.air {
                Air::Off => (t!("Погода убрана", "Weather is off"), t!("Выберите город, и прогноз ляжет сюда", "Pick a city and the forecast lands here"), Some(("open-sky", t!("Включить", "Turn on")))),
                Air::Lost => (t!("Где мы?", "Where are we?"), t!("Город можно вписать самому", "You can type the city yourself"), Some(("open-sky", t!("Выбрать", "Choose")))),
                Air::Net => (t!("Нет связи", "No connection"), t!("Служба погоды молчит, спрошу ещё раз", "The weather service is silent, will ask again"), None),
                Air::Wait => (t!("Узнаю погоду…", "Checking the sky…"), "", None),
            };
            return self.empty(c, SUN, title, more, ask);
        };
        if c.face == 1 {
            return self.forecast(c, &n);
        }
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let (kind, word) = sky::meaning(n.code);
        let (top, low) = heaven(kind, n.day);
        // рядом с чёрным островком небо спокойнее, на светлой карточке в полный цвет
        let calm = if t.light { 0.0 } else { 0.24 };
        self.wash(c, mix(top, t.bg | 255, calm), mix(low, t.bg | 255, calm));
        // мягкий свет от солнца или луны
        let lit = matches!(kind, Kindly::Clear | Kindly::Few);
        let at = if c.size == Size::S { (a.right() - 33.0, a.y + 38.0) } else { (a.x + 44.0, a.y + 42.0) };
        if lit && !c.p.plain {
            c.p.light(a, t.round, at, (110.0, 110.0), if n.day { 0xffefc644 } else { 0xb9c4ff2c });
        }
        let place = if n.place.is_empty() { t!("Сейчас", "Now") } else { &n.place };
        let deg = sky::deg(n.v);
        if c.size == Size::S {
            c.after(went, 0.05, |c| sky::glyph(c.p, n.code, n.day, at, 36.0, None));
            c.after(went, 0.1, |c| c.num(&deg, BIG.size(380), r(a.x + PAD - 1.0, a.y + 13.0, 92.0, 50.0), WHITE));
            let s = S { lines: 2, ..SMALL.size(125).bold() };
            let high = c.p.measure(word, s, a.w - PAD * 2.0).1;
            c.after(went, 0.15, |c| {
                c.p.text(word, s, r(a.x + PAD, a.bottom() - 34.0 - high, a.w - PAD * 2.0, high + 1.0), WHITE);
                c.say(place, SMALL, r(a.x + PAD, a.bottom() - 32.0, a.w - PAD * 2.0, 18.0), PALE);
            });
            return;
        }
        c.after(went, 0.05, |c| sky::glyph(c.p, n.code, n.day, at, 50.0, None));
        let s = BIG.size(400);
        let w = draw::wide(c.p, &deg, s);
        let x = a.x + 78.0;
        c.after(went, 0.1, |c| c.num(&deg, s, r(x, at.1 - 26.0, w + 20.0, 52.0), WHITE));
        let x = x + w + 14.0;
        let more = f!("Ощущается {}", "Feels like {}", sky::deg(n.feel));
        c.after(went, 0.14, |c| {
            let w = a.right() - PAD + 4.0 - x;
            // длинные слова в две строки, и тогда место уступает им
            let s = S { lines: 2, ..TEXT.size(130).bold() };
            let high = c.p.measure(word, s, w).1;
            let two = high > 24.0;
            let y = at.1 - (high + if two { 17.0 } else { 34.0 }) / 2.0;
            c.p.text(word, s, r(x, y, w, high + 1.0), WHITE);
            c.say(&more, SMALL, r(x, y + high, w, 17.0), PALE);
            if !two {
                c.say(place, SMALL, r(x, y + high + 17.0, w, 17.0), PALE);
            }
        });
        let hours = r(a.x + 10.0, a.y + 80.0, a.w - 20.0, 62.0);
        self.hours(c, &n, hours, went);
        if c.size == Size::L {
            self.days(c, &n, r(a.x + PAD, a.y + 156.0, a.w - PAD * 2.0, a.h - 156.0 - 10.0), went);
        }
    }

    /// Dated forecast, from the same feed as the current weather.
    fn forecast(&mut self, c: &mut Pen, n: &Now) {
        let Some(start) = n.forecast_start(unix()) else {
            return self.empty(c, SUN, t!("Нет прогноза", "No forecast"), t!("Ждём свежих данных", "Waiting for fresh data"), None);
        };
        let first = n.forecast_day(start).unwrap();
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let (kind, word) = sky::meaning(first.code);
        let (top, low) = heaven(kind, true);
        let calm = if t.light { 0.0 } else { 0.24 };
        self.wash(c, mix(top, t.bg | 255, calm), mix(low, t.bg | 255, calm));
        let date = |day| Moment::from(day).short();
        let title = t!("Прогноз", "Forecast");
        if c.size == Size::S {
            c.after(went, 0.05, |c| {
                c.say(title, SMALL.bold(), r(a.x + PAD, a.y + 13.0, a.w - PAD * 2.0, 17.0), PALE);
                c.say(&date(start), TEXT.size(145).bold(), r(a.x + PAD, a.y + 35.0, 86.0, 19.0), WHITE);
                sky::glyph(c.p, first.code, true, (a.right() - 34.0, a.y + 49.0), 33.0, None);
            });
            c.after(went, 0.1, |c| {
                let both = format!("{} / {}", sky::deg(first.min), sky::deg(first.max));
                let s = BIG.size(if both.chars().count() > 10 { 155 } else { 190 });
                c.num(&both, s, r(a.x + PAD, a.y + 68.0, a.w - PAD * 2.0, 27.0), WHITE);
                let s = S { lines: 2, ..SMALL.size(115).bold() };
                c.p.text(word, s, r(a.x + PAD, a.y + 105.0, a.w - PAD * 2.0, 36.0), PALE);
            });
            return;
        }
        c.after(went, 0.05, |c| c.say(title, TEXT.size(145).bold(), r(a.x + PAD, a.y + 13.0, a.w - PAD * 2.0, 19.0), WHITE));
        let count = if c.size == Size::M { 3 } else { 5 };
        if c.size == Size::M {
            let wide = (a.w - PAD * 2.0) / count as f32;
            for k in 0..count {
                let day = start + k;
                let x = a.x + PAD + wide * k as f32;
                c.after(went, 0.09 + 0.04 * k as f32, |c| {
                    let b = r(x + 2.0, a.y + 41.0, wide - 4.0, 98.0);
                    c.p.fill(b, 14.0, 0xffffff1c);
                    c.say(&date(day), SMALL.size(120).bold().mid(), r(x, b.y + 6.0, wide, 18.0), WHITE);
                    if let Some(d) = n.forecast_day(day) {
                        sky::glyph(c.p, d.code, true, (b.mid().0, b.y + 45.0), 29.0, None);
                        let both = format!("{} / {}", sky::deg(d.min), sky::deg(d.max));
                        let s = BIG.size(if both.chars().count() > 10 { 120 } else { 140 }).mid();
                        c.num(&both, s, r(x + 3.0, b.y + 72.0, wide - 6.0, 18.0), WHITE);
                    } else {
                        c.say("—", TEXT.mid(), r(x, b.y + 42.0, wide, 20.0), PALE);
                    }
                });
            }
        } else {
            c.after(went, 0.09, |c| {
                sky::glyph(c.p, first.code, true, (a.x + 43.0, a.y + 69.0), 44.0, None);
                c.say(&date(start), TEXT.size(160).bold(), r(a.x + 76.0, a.y + 44.0, a.w - 92.0, 23.0), WHITE);
                c.p.text(word, S {lines: 2, ..SMALL}, r(a.x + 76.0, a.y + 68.0, a.w - 92.0, 34.0), PALE);
            });
            let fields = r(a.x + PAD, a.y + 111.0, a.w - PAD * 2.0, a.h - 111.0 - PAD);
            let step = fields.h / count as f32;
            let (lo, hi) = (0..count).filter_map(|k| n.forecast_day(start + k))
                .fold((first.min, first.max), |(lo, hi), d| (lo.min(d.min), hi.max(d.max)));
            let span = (hi - lo).max(1) as f32;
            for k in 0..count {
                let day = start + k;
                let b = r(fields.x, fields.y + step * k as f32, fields.w, step);
                c.after(went, 0.15 + 0.04 * k as f32, |c| {
                    c.say(&date(day), TEXT.bold(), r(b.x + 3.0, b.y, 74.0, b.h), WHITE);
                    if let Some(d) = n.forecast_day(day) {
                        sky::glyph(c.p, d.code, true, (b.x + 85.0, b.mid().1), 22.0, None);
                        let small = d.min.abs() >= 100 || d.max.abs() >= 100;
                        let s = if small { TEXT.size(115) } else { TEXT };
                        c.say(&sky::deg(d.min), s.num().right(), r(b.x + 100.0, b.y, 40.0, b.h), PALE);
                        c.say(&sky::deg(d.max), s.bold().num().right(), r(b.right() - 42.0, b.y, 40.0, b.h), WHITE);
                        let bar = r(b.x + 151.0, b.mid().1 - 2.5, (b.w - 201.0).max(8.0), 5.0);
                        c.p.fill(bar, 2.5, 0xffffff26);
                        let from = (d.min - lo) as f32 / span;
                        let to = (d.max - lo) as f32 / span;
                        c.p.fill(r(bar.x + (bar.w - 5.0) * from, bar.y, ((bar.w - 5.0) * (to - from)).max(5.0), 5.0), 2.5, 0xffd98cff);
                    } else {
                        c.say("—", TEXT.right(), r(b.right() - 42.0, b.y, 40.0, b.h), PALE);
                    }
                });
            }
        }
    }

    /// Ближайшие часы.
    fn hours(&mut self, c: &mut Pen, n: &Now, a: R, went: f32) {
        c.p.fill(a, 16.0, 0xffffff1c);
        let list: Vec<_> = n.hours.iter().take(6).collect();
        let one = a.w / list.len().max(1) as f32;
        for (i, h) in list.iter().enumerate() {
            let x = a.x + one * i as f32;
            c.after(went, 0.16 + 0.03 * i as f32, |c| {
                c.say(&format!("{:02}", h.h), SMALL.size(105).num().mid(), r(x, a.y + 5.0, one, 14.0), PALE);
                sky::glyph(c.p, h.code, h.day, (x + one / 2.0, a.y + 31.0), 21.0, None);
                c.num(&sky::deg(h.v), BIG.size(120).mid(), r(x, a.y + 43.0, one, 16.0), WHITE);
            });
        }
    }

    /// Дни с полосой от холода к теплу: длина и место на ней сравнимы от дня ко дню.
    fn days(&mut self, c: &mut Pen, n: &Now, a: R, went: f32) {
        let list: Vec<_> = n.days.iter().skip(1).take(5).collect();
        let (low, high) = list.iter().fold((99, -99), |s, d| (s.0.min(d.min), s.1.max(d.max)));
        let (step, wide) = (a.h / 5.0, (high - low).max(1) as f32);
        for (i, d) in list.iter().enumerate() {
            let b = r(a.x, a.y + step * i as f32, a.w, step);
            c.after(went, 0.24 + 0.05 * i as f32, |c| {
                c.say(WEEK[d.d].t(), TEXT.bold(), r(b.x + 4.0, b.y, 40.0, b.h), WHITE);
                sky::glyph(c.p, d.code, true, (b.x + 62.0, b.mid().1), 21.0, None);
                c.say(&sky::deg(d.min), TEXT.num().right(), r(b.x + 78.0, b.y, 40.0, b.h), PALE);
                c.say(&sky::deg(d.max), TEXT.bold().num().right(), r(b.right() - 44.0, b.y, 40.0, b.h), WHITE);
                let way = r(b.x + 130.0, b.mid().1 - 2.5, b.w - 130.0 - 48.0, 5.0);
                c.p.fill(way, 2.5, 0xffffff26);
                let (from, to) = ((d.min - low) as f32 / wide, (d.max - low) as f32 / wide);
                c.p.fill(r(way.x + way.w * from, way.y, (way.w * (to - from)).max(5.0), 5.0), 2.5, 0xffd98cff);
            });
        }
    }

    // ---------- музыка ----------

    pub(super) fn tune(&mut self, c: &mut Pen) {
        let Some(song) = c.f.song.clone() else {
            return self.empty(c, NOTE, t!("Тишина", "Silence"), t!("Включите песню, и она появится здесь", "Play a song and it shows up here"), None);
        };
        // новая песня: слова всплывают заново
        let (a, t, went) = (c.a, c.t, self.went(c.now).min((c.now - self.sung) as f32));
        // прежняя обложка тает, новая проступает из неё
        let turn = if c.still { 1.0 } else { bend(OUT, ((c.now - self.turn) / 0.55) as f32) };
        let tone = c.f.cover.as_ref().map_or(t.main, |k| k.tone);
        let own = t.data(tone);
        if c.size == Size::S {
            self.sleeve(c, a, t.round, turn);
            c.p.rise(a, t.round, 0x00000010, 0x000000dc);
            c.p.border(a.grow(-0.5), t.round - 0.5, 1.0, 0xffffff1c);
            c.after(went, 0.1, |c| {
                c.say(&song.title, TEXT.size(140).bold(), r(a.x + 14.0, a.bottom() - 48.0, a.w - 28.0, 19.0), WHITE);
                c.say(&song.artist, SMALL, r(a.x + 14.0, a.bottom() - 30.0, a.w - 28.0, 17.0), PALE);
            });
            self.waves(c, (a.x + 15.0, a.y + 29.0), 16.0, WHITE);
            self.control(c, "toggle", &song, r(a.right() - 48.0, a.y + 11.0, 36.0, 36.0), 0x00000066, 0x000000a0, WHITE);
            return;
        }
        // цвет обложки растворён в карточке
        let glow = fade(own, if t.light { 0.26 } else { 0.32 });
        c.p.rise(a, t.round, glow, own & !255);
        c.p.border(a.grow(-0.5), t.round - 0.5, 1.0, t.rim);
        if c.size == Size::M {
            let art = r(a.x + PAD, a.y + PAD, 120.0, 120.0);
            self.framed(c, art, 16.0, turn, song.playing);
            let (x, w) = (art.right() + 16.0, a.right() - PAD - art.right() - 16.0);
            c.after(went, 0.08, |c| c.say(&song.title, TEXT.size(150).bold(), r(x, a.y + 17.0, w - 26.0, 21.0), t.ink));
            c.after(went, 0.12, |c| c.say(&song.artist, TEXT, r(x, a.y + 38.0, w, 18.0), t.dim));
            self.waves(c, (a.right() - PAD - 20.0, a.y + 28.0), 15.0, own);
            let row = r(x, a.y + 66.0, w, 12.0);
            self.way(c, &song, row, own, went);
            for (n, name) in ["prev", "toggle", "next"].into_iter().enumerate() {
                let side = if n == 1 { 40.0 } else { 34.0 };
                let mid = (x + w / 2.0 + (n as f32 - 1.0) * 46.0, a.y + 115.0);
                c.after(went, 0.16 + 0.04 * n as f32, |c| self.control(c, name, &song, r(mid.0 - side / 2.0, mid.1 - side / 2.0, side, side), 0, t.hot, t.ink));
            }
            return;
        }
        let art = r(a.mid().0 - 82.0, a.y + 20.0, 164.0, 164.0);
        self.framed(c, art, 20.0, turn, song.playing);
        let title = TEXT.size(175).bold();
        let w = (c.width(&song.title, title) + 1.0).min(a.w - 84.0);
        let x = a.mid().0 - w / 2.0;
        c.after(went, 0.08, |c| c.say(&song.title, title, r(x, a.y + 194.0, w, 24.0), t.ink));
        self.waves(c, (a.right() - PAD - 22.0, a.y + 213.0), 18.0, own);
        c.after(went, 0.12, |c| c.say(&song.artist, mid(TEXT), r(a.x + 30.0, a.y + 217.0, a.w - 60.0, 18.0), t.dim));
        self.way(c, &song, r(a.x + PAD + 4.0, a.y + 243.0, a.w - PAD * 2.0 - 8.0, 12.0), own, went);
        for (n, name) in ["prev", "toggle", "next"].into_iter().enumerate() {
            let side = if n == 1 { 44.0 } else { 38.0 };
            let mid = (a.mid().0 + (n as f32 - 1.0) * 58.0, a.y + 288.0);
            c.after(went, 0.16 + 0.04 * n as f32, |c| self.control(c, name, &song, r(mid.0 - side / 2.0, mid.1 - side / 2.0, side, side), 0, t.hot, t.ink));
        }
    }

    /// Обложка с тенью; на паузе чуть меньше.
    fn framed(&mut self, c: &mut Pen, a: R, round: f32, turn: f32, playing: bool) {
        let k = self.ui.tw(key("art", 0), 0, if playing { 1.0 } else { 0.92 }, 0.5, OUT);
        c.p.push(a.mid(), (k, k), (0.0, 0.0));
        if !c.p.plain {
            c.p.cast(r(a.x + 6.0, a.y + 8.0, a.w - 12.0, a.h - 8.0), round - 4.0, 5.0, 0.32);
        }
        self.sleeve(c, a, round, turn);
        c.p.pop();
    }

    fn sleeve(&mut self, c: &mut Pen, a: R, round: f32, turn: f32) {
        let was = c.p.alpha;
        if let Some(b) = self.old.as_mut().filter(|_| turn < 1.0).and_then(|o| o.at(c.p, a.w)) {
            c.p.image(&b, a, round, 1.0);
            c.p.alpha = was * turn;
        }
        match c.f.cover.as_mut().and_then(|k| k.at(c.p, a.w)) {
            Some(b) => c.p.image(&b, a, round, 1.0),
            None => {
                // без обложки: тот же лист с нотой, что и у островка, только цветной
                c.p.rise(a, round, mix(c.t.main, 0x000000ff, 0.35), mix(c.t.main, 0x000000ff, 0.72));
                c.icon(NOTE, (a.mid().0, a.mid().1 - a.h * 0.03), a.w * 0.36, 0xffffffb0, 1.5);
            }
        }
        c.p.alpha = was;
    }

    /// Полоски звука: `x`, середина и высота.
    fn waves(&mut self, c: &mut Pen, (x, y): (f32, f32), h: f32, ink: C) {
        let on = c.f.playing();
        let seen = self.ui.tw(key("waves", 0), 0, on as u8 as f32, 0.3, EASE);
        let s = Strip { x, y, h, ink: fade(ink, 0.35 + 0.65 * seen) };
        if self.apart {
            self.strip = Some(Strip { ink: fade(s.ink, c.p.alpha), ..s });
        } else {
            strip(c.p, &self.bars, s);
        }
    }

    /// Ход песни: полоса и время. Щелчок по полосе перематывает, если плеер умеет.
    fn way(&mut self, c: &mut Pen, song: &tune::Song, a: R, tone: C, went: f32) {
        if song.dur <= 0.0 {
            return;
        }
        let t = c.t;
        let at = song.place(unix());
        let k = key("way", 0);
        if song.seek {
            self.ui.hit(r(a.x, a.y - 5.0, a.w, a.h + 10.0), k, Hit::Slide);
        }
        let hot = self.ui.warm(k);
        let h = 4.0 + 3.0 * hot;
        let y = a.mid().1;
        c.after(went, 0.14, |c| {
            c.p.fill(r(a.x, y - h / 2.0, a.w, h), h / 2.0, t.fill);
            let w = a.w * (at / song.dur).clamp(0.0, 1.0) as f32;
            c.p.fill(r(a.x, y - h / 2.0, w.max(h), h), h / 2.0, tone);
            const TIME: S = SMALL.size(105).num();
            c.say(&span(at as u64), TIME, r(a.x, y + 6.0, 60.0, 15.0), t.dim);
            c.say(&span(song.dur.round() as u64), TIME.right(), r(a.right() - 60.0, y + 6.0, 60.0, 15.0), t.dim);
        });
    }

    fn control(&mut self, c: &mut Pen, name: &'static str, song: &tune::Song, a: R, bg: C, hot: C, ink: C) {
        let (on, shape) = match name {
            "prev" => (song.prev, tune::PREV),
            "next" => (song.next, tune::NEXT),
            _ => (true, if song.playing { tune::PAUSE } else { tune::PLAY }),
        };
        let k = key(name, 0);
        let deaf = self.ui.deaf;
        self.ui.deaf |= !on;
        let flip = self.ui.tw(k, 3, song.playing as u8 as f32, 0.3, OUT);
        let side = a.w * 0.56;
        self.knob(c, k, a, bg, hot, |c, at| {
            // новый значок вырастает на месте прежнего
            let grown = if name == "toggle" { 0.6 + 0.4 * (flip * 2.0 - 1.0).abs() } else { 1.0 };
            c.p.push(at, (grown, grown), (0.0, 0.0));
            c.p.push((0.0, 0.0), (side / 24.0, side / 24.0), (at.0 - side / 2.0, at.1 - side / 2.0));
            c.p.figure(shape, if on { ink } else { fade(ink, 0.3) });
            c.p.pop();
            c.p.pop();
        });
        self.ui.deaf = deaf;
    }

    // ---------- компьютер ----------

    pub(super) fn pc(&mut self, c: &mut Pen) {
        if c.face == 2 { return self.network(c); }
        let (a, went) = (c.a, self.went(c.now));
        let names = ["cpu", "ram", "gpu"].map(|id| (ui::gauge_name(id).0, id));
        // видеокарты может и не быть, или Windows о ней молчит
        let list: Vec<(usize, &str, f32, C)> = names.iter().enumerate().filter_map(|(n, (name, id))| c.f.load[n].map(|v| (n, *name, v, c.t.data(tone(id, v))))).collect();
        if list.is_empty() {
            return self.empty(c, "M3.5 12.5h4l2.5-7 4 13 2.5-6h4", t!("Считаю…", "Measuring…"), "", None);
        }
        match (c.size, c.face) {
            (Size::S, 0) => self.nested(c, &list, went),
            (Size::M, 0) => self.dials(c, &list, a, went),
            (Size::L, 0) => {
                self.dials(c, &list, r(a.x, a.y, a.w, 156.0), went);
                self.lines(c, &list, r(a.x + PAD, a.y + 164.0, a.w - PAD * 2.0, a.h - 164.0 - PAD), went);
            }
            (Size::S, _) => {
                let (_, name, v, tone) = list[0];
                let t = c.t;
                c.after(went, 0.05, |c| c.say(name, TEXT.bold(), r(a.x + PAD, a.y + 13.0, 100.0, 18.0), t.dim));
                c.after(went, 0.1, |c| self.digits(c, 0, &cent(v.round()), BIG.size(340), (a.x + PAD - 1.0, a.y + 50.0), t.ink));
                self.lines(c, &[(0, name, v, tone)], r(a.x + 1.0, a.y + 74.0, a.w - 2.0, a.h - 75.0), went);
            }
            _ => {
                let t = c.t;
                let one = (a.w - PAD * 2.0) / 3.0;
                let big = c.size == Size::L;
                for (n, name, v, tone) in &list {
                    let x = a.x + PAD + 2.0 + one * *n as f32;
                    c.after(went, 0.05 + 0.05 * *n as f32, |c| {
                        c.p.fill(r(x, a.y + 20.0, 7.0, 7.0), 3.5, *tone);
                        c.say(name, SMALL.bold(), r(x + 12.0, a.y + 15.0, one - 14.0, 17.0), t.dim);
                        self.digits(c, *n, &cent(v.round()), BIG.size(if big { 300 } else { 220 }), (x - 1.0, a.y + if big { 54.0 } else { 46.0 }), t.ink);
                    });
                }
                let top = if big { 84.0 } else { 68.0 };
                self.lines(c, &list, r(a.x + PAD, a.y + top, a.w - PAD * 2.0, a.h - top - PAD + 2.0), went);
            }
        }
    }

    /// Два текущих направления сети: без выдуманной шкалы или истории.
    fn network(&mut self, c: &mut Pen) {
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let small = c.size == Size::S;
        let wide = c.size == Size::M;
        let unit = t!("МиБ/с", "MiB/s");
        c.after(went, 0.02, |c| c.say(t!("Сеть", "Network"), TEXT.bold(), r(a.x + 14.0, a.y + 10.0, a.w - 28.0, 20.0), t.ink));
        let panels = if wide {
            [r(a.x + 12.0, a.y + 35.0, (a.w - 30.0) / 2.0, a.h - 47.0),
             r(a.mid().0 + 3.0, a.y + 35.0, (a.w - 30.0) / 2.0, a.h - 47.0)]
        } else {
            let h = (a.h - 53.0) / 2.0;
            [r(a.x + 12.0, a.y + 35.0, a.w - 24.0, h),
             r(a.x + 12.0, a.y + 41.0 + h, a.w - 24.0, h)]
        };
        let rates = c.f.net;
        for (i, b) in panels.into_iter().enumerate() {
            let down = i == 0;
            let arrow = if down { "M12 4v15M5 12l7 7 7-7" } else { "M12 20V5M5 12l7-7 7 7" };
            let label = if down { t!("Загрузка", "Download") } else { t!("Отдача", "Upload") };
            c.after(went, 0.05 + i as f32 * 0.06, |c| {
                c.p.fill(b, if small { 10.0 } else { 14.0 }, t.fill);
                let icon = if small { 15.0 } else { 22.0 };
                c.icon(arrow, (b.x + if small { 13.0 } else { 22.0 }, b.y + if small { 12.0 } else { 23.0 }), icon, t.data(if down { tone("net", 0.0) } else { UPWARD }), 1.8);
                c.say(label, SMALL.bold(), r(b.x + if small { 24.0 } else { 38.0 }, b.y + if small { 3.0 } else { 14.0 }, b.w - if small { 30.0 } else { 44.0 }, 18.0), t.dim);
                let value = rates.map(|v| network_rate(v[i])).unwrap_or_else(|| "—".into());
                let y = if small { b.bottom() - 23.0 } else { b.bottom() - 44.0 };
                let unit_w = if small { 43.0 } else { 50.0 };
                c.num(&value, BIG.size(if small { 170 } else if wide && value.len() > 4 { 190 } else if wide { 270 } else { 420 }), r(b.x + 10.0, y, b.w - unit_w - 17.0, if small { 22.0 } else { 42.0 }), t.ink);
                c.say(unit, SMALL, r(b.right() - unit_w - 6.0, y + if small { 2.0 } else { 15.0 }, unit_w, 18.0), t.dim);
            });
        }
    }

    /// Три кольца одно в другом, под ними числа тех же цветов.
    fn nested(&mut self, c: &mut Pen, list: &[(usize, &str, f32, C)], went: f32) {
        let (a, t) = (c.a, c.t);
        let pour = if c.still { 1.0 } else { bend(OUT, went / 0.9) };
        let at = (a.mid().0, a.y + 58.0);
        let one = (a.w - 20.0) / list.len() as f32;
        for (i, (n, name, v, tone)) in list.iter().enumerate() {
            let part = self.ui.tw(key("load", *n), 0, v / 100.0, 0.6, OUT) * pour;
            c.ring(at, 42.0 - 11.0 * i as f32, 8.0, part, *tone);
            let x = a.x + 10.0 + one * i as f32;
            c.after(went, 0.1 + 0.05 * i as f32, |c| {
                c.num(&format!("{}", v.round()), BIG.size(150).mid(), r(x, a.bottom() - 43.0, one, 18.0), *tone);
                c.say(name, SMALL.size(110).mid(), r(x - 6.0, a.bottom() - 26.0, one + 12.0, 15.0), t.dim);
            });
        }
    }

    /// Кольца в ряд с числом внутри.
    fn dials(&mut self, c: &mut Pen, list: &[(usize, &str, f32, C)], a: R, went: f32) {
        let t = c.t;
        let pour = if c.still { 1.0 } else { bend(OUT, went / 0.9) };
        let one = (a.w - 16.0) / list.len() as f32;
        for (i, (n, name, v, tone)) in list.iter().enumerate() {
            let at = (a.x + 8.0 + one * (i as f32 + 0.5), a.y + 64.0);
            let part = self.ui.tw(key("load", *n), 0, v / 100.0, 0.6, OUT) * pour;
            c.ring(at, 38.0, 8.0, part, *tone);
            let text = format!("{}", v.round());
            let s = BIG.size(250);
            let w = draw::wide(c.p, &text, s);
            c.after(went, 0.08 + 0.05 * i as f32, |c| self.digits(c, i, &text, s, (at.0 - w / 2.0, at.1), t.ink));
            let name = match c.f.temp.filter(|_| *n == 2) {
                Some(d) => format!("{name} {}°", d.round()),
                None => name.to_string(),
            };
            c.after(went, 0.12 + 0.05 * i as f32, |c| c.say(&name, mid(TEXT.bold()), r(at.0 - one / 2.0, a.y + 116.0, one, 20.0), t.dim));
        }
    }

    /// Последняя минута линиями. Время идёт само: новая точка пришла, и всё сдвинулось.
    fn lines(&mut self, c: &mut Pen, list: &[(usize, &str, f32, C)], a: R, went: f32) {
        let end = c.f.trail.back().map_or(c.now, |d| d.0);
        let end = if c.f.fixed.is_some() { end } else { end.max(c.now - 3.0) };
        let whole = a.x < c.a.x + PAD;
        let round = if whole { c.t.round - 1.0 } else { 14.0 };
        if !whole {
            c.p.fill(a, round, fade(c.t.fill, 0.55));
        }
        let k = if c.still { 1.0 } else { bend(OUT, (went - 0.15) / 0.8) };
        // снизу у карточки круглые углы: линия у самого дна в них не упирается
        let (top, low) = (a.y + 7.0, a.bottom() - if whole { 14.0 } else { 7.0 });
        let place = |at: f64, v: f32| (a.right() - ((end - at) / LONG) as f32 * a.w, low - (low - top) * (v / 100.0).clamp(0.0, 1.0) * k);
        for (n, _, _, tone) in list.iter().rev() {
            let mut dots: Vec<(f32, f32)> = c.f.trail.iter().map(|(at, v)| place(*at, v[*n])).filter(|d| d.0 >= a.x - 40.0).collect();
            let Some(last) = dots.last().copied() else { continue };
            // точка за левым краем: линия начинается ровно на нём
            if let [(x, y), (to, high), ..] = dots[..] {
                if x < a.x && to > x {
                    dots[0] = (a.x, y + (high - y) * (a.x - x) / (to - x));
                }
            }
            if last.0 < a.right() {
                dots.push((a.right(), last.1));
            }
            let d = curve(&dots);
            let foot = if whole { a.bottom() } else { low + 7.0 };
            let shade = format!("{d}L{:.2} {foot:.2}L{:.2} {foot:.2}Z", a.right(), dots[0].0);
            c.p.within(a, round, |p| {
                if list.len() == 1 || *n == 0 {
                    p.path(&shade).inspect(|g| p.solid(g, fade(*tone, 0.16)));
                }
                p.path(&d).inspect(|g| p.stroke(g, *tone, 2.0));
            });
        }
    }

    // ---------- заметки ----------

    pub(super) fn note(&mut self, c: &mut Pen) {
        if !c.f.has("jot") {
            return self.empty(c, LIST, t!("Заметки убраны", "Notes are off"), t!("Дела с галочками и напоминания вовремя", "To-dos and reminders on time"), Some(("turn-jot", t!("Включить", "Turn on"))));
        }
        if c.face == 1 { return self.reminder(c); }
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let live = c.f.notes.iter().filter(|n| !n.done).count();
        if c.f.notes.is_empty() {
            return self.empty(c, LIST, t!("Дел пока нет", "Nothing to do yet"), t!("Запишите первое, и оно ляжет сюда", "Write the first one and it lands here"), Some(("open-jot", t!("Записать", "Write"))));
        }
        if c.size == Size::S {
            self.note = self.note.min(c.f.notes.len() - 1);
            let n = c.f.notes[self.note].clone();
            let done = self.check(c, (a.x + 27.0, a.y + 28.0), n.id, n.done);
            let turned = if c.still { 9.0 } else { (c.now - self.turn) as f32 };
            // короткое дело крупнее
            let big = TEXT.size(180).bold();
            let s = if c.p.measure(&n.text, S { lines: 0, ..big }, a.w - PAD * 2.0).1 < 52.0 { S { lines: 2, ..big } } else { S { lines: 4, ..TEXT.size(145).bold() } };
            c.after(went.min(turned), 0.06, |c| c.p.text(&n.text, s, r(a.x + PAD, a.y + 47.0, a.w - PAD * 2.0, 84.0), mix(t.ink, t.dim, done)));
            let many = c.f.notes.len();
            if many > 1 {
                let text = f!("{} из {many}", "{} of {many}", self.note + 1);
                c.say(&text, SMALL.num().right(), r(a.right() - 100.0, a.y + 19.0, 60.0, 18.0), t.dim);
                self.leaf(c, r(a.right() - 39.0, a.y + 14.0, 28.0, 28.0), 0);
            }
            return;
        }
        let rows = match c.size {
            Size::M => 3,
            // последняя строка говорит, сколько не поместилось
            _ if c.f.notes.len() > 7 => 6,
            _ => 7,
        };
        c.after(went, 0.04, |c| {
            c.say(t!("Заметки", "Notes"), TEXT.size(150).bold(), r(a.x + PAD + 2.0, a.y + 12.0, 120.0, 22.0), t.ink);
        });
        let text = if live == 0 { t!("всё сделано", "all done").to_string() } else { format!("{live} {}", many(live, t!("дело", "to-do"), t!("дела", "to-dos"), t!("дел", "to-dos"))) };
        c.say(&text, SMALL.right(), r(a.right() - 170.0, a.y + 14.0, 126.0, 20.0), t.dim);
        self.knob(c, key("open-jot", 0), r(a.right() - 40.0, a.y + 9.0, 28.0, 28.0), t.fill, t.hot, |c, at| c.icon(PLUS, at, 16.0, t.ink, 2.3));
        let (top, step) = (a.y + 42.0, if c.size == Size::M { 33.0 } else { 37.0 });
        let list: Vec<_> = c.f.notes.iter().take(rows).cloned().collect();
        for (i, n) in list.iter().enumerate() {
            // сделанная уезжает вниз, остальные поднимаются на её место
            let y = self.ui.tw(key("row", n.id), 0, top + step * i as f32 - a.y, 0.45, OUT) + a.y;
            let b = r(a.x + PAD, y, a.w - PAD * 2.0, step);
            c.after(went, 0.08 + 0.04 * i as f32, |c| {
                let done = self.check(c, (b.x + 11.0, b.mid().1), n.id, n.done);
                let s = TEXT.size(140);
                let own = r(b.x + 31.0, b.y, b.w - 31.0, b.h);
                c.say(&n.text, s, own, mix(t.ink, fade(t.dim, 0.75), done));
                if done > 0.0 {
                    let w = c.width(&n.text, s).min(own.w);
                    c.p.fill(r(own.x, own.mid().1 + 0.3, w * done, 1.5), 0.7, t.dim);
                }
            });
        }
        let left = c.f.notes.len() - list.len();
        if left > 0 && c.size == Size::L {
            c.say(&f!("и ещё {left}", "and {left} more"), SMALL, r(a.x + PAD + 31.0, top + step * rows as f32, 200.0, step), t.dim);
        }
    }

    /// Кружок с галочкой. Ответ: насколько дело уже зачёркнуто.
    fn reminder(&mut self, c: &mut Pen) {
        use super::super::launch::when;
        let Some(reminder) = c.f.reminder.clone() else {
            return self.empty(c, LIST, t!("Нет напоминаний", "No reminders"), t!("Добавьте дело со сроком", "Add a timed to-do"), Some(("open-jot", t!("Записать", "Write"))));
        };
        let now = c.f.time();
        let minutes = (reminder.at - when::secs(&now)).max(0).saturating_add(59) / 60;
        let left = if minutes == 0 { t!("Пора", "Due now").into() }
            else if minutes >= 1440 { f!("{} д {} ч", "{}d {}h", minutes / 1440, minutes / 60 % 24) }
            else if minutes >= 60 { f!("{} ч {} мин", "{}h {}m", minutes / 60, minutes % 60) }
            else { f!("{} мин", "{}m", minutes) };
        let date = when::brief(reminder.at, &now);
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let big = c.size == Size::L;
        let small = c.size == Size::S;
        let w = a.w - PAD * 2.0;
        c.after(went, 0.02, |c| c.say(t!("Ближайшее", "Next reminder"), SMALL.bold().mid(), r(a.x + PAD, a.y + 10.0, w, 20.0), t.dim));
        let shift = if big { 2.0 } else { 1.0 };
        c.after(went, 0.08, |c| c.p.text(&left, S { lines: 1, ..BIG.size(if small { 175 } else if big { 340 } else { 220 }).mid() }, r(a.x + PAD, a.y + 31.0, w, 35.0 * shift), t.main));
        c.after(went, 0.12, |c| c.p.text(&date, S { lines: 1, ..SMALL.mid() }, r(a.x + PAD, a.y + 67.0 * shift, w, 23.0), t.dim));
        c.after(went, 0.18, |c| c.p.text(&reminder.text, S { lines: if small { 3 } else if big { 5 } else { 2 }, ..TEXT.size(if big { 200 } else { 135 }).bold().mid() }, r(a.x + PAD, a.y + 94.0 * shift, w, a.h - 94.0 * shift - PAD), t.ink));
    }

    fn check(&mut self, c: &mut Pen, at: (f32, f32), id: usize, on: bool) -> f32 {
        let k = key("tick", id);
        self.ui.hit(r(at.0 - 15.0, at.1 - 15.0, 30.0, 30.0), k, Hit::Push);
        let (hot, s) = (self.ui.warm(k), self.ui.sink(k, 0.85));
        let done = self.ui.tw(k, 0, on as u8 as f32, 0.3, OUT);
        let line = self.ui.tw(k, 1, on as u8 as f32, 0.45, EASE_BOTH);
        let t = c.t;
        c.p.push(at, (s, s), (0.0, 0.0));
        let b = r(at.0 - 10.0, at.1 - 10.0, 20.0, 20.0);
        c.p.border(b.grow(-0.9), 9.1, 1.8, mix(mix(fade(t.dim, 0.7), t.main, hot), t.main, done));
        if done > 0.0 {
            c.p.push(at, (done, done), (0.0, 0.0));
            c.p.fill(b, 10.0, t.main);
            c.p.pop();
            c.p.trace(TICK, b, super::over(t.main), 2.8, done);
        }
        c.p.pop();
        line
    }

    // ---------- заряд ----------

    pub(super) fn cells(&mut self, c: &mut Pen) {
        let list = c.f.things.clone();
        if list.is_empty() {
            let (title, more, ask) = if c.f.has("cells") {
                (t!("Никого не вижу", "Nothing in sight"), t!("Мышь, клавиатура и наушники появятся сами", "Mouse, keyboard and headphones appear by themselves"), None)
            } else {
                (t!("Заряд убран", "Batteries are off"), t!("Мышь, клавиатура и наушники", "Mouse, keyboard and headphones"), Some(("turn-cells", t!("Включить", "Turn on"))))
            };
            return self.empty(c, PLUG, title, more, ask);
        }
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let many = list.len().min(4);
        let pour = |me: &mut Face, c: &Pen, n: usize, v: f32| me.ui.tw(key("cell", n), 0, v / 100.0, 0.8, OUT) * if c.still { 1.0 } else { bend(OUT, (went - 0.05 * n as f32) / 0.9) };
        for (n, d) in list.iter().take(many).enumerate() {
            let tone = t.data(if d.charging { GOOD } else { tone(d.id, d.v) });
            let part = pour(self, c, n, d.v);
            let wait = 0.08 + 0.05 * n as f32;
            match (c.size, many) {
                (Size::S, 1) => {
                    let at = (a.mid().0, a.y + 62.0);
                    c.ring(at, 40.0, 8.0, part, tone);
                    c.after(went, wait, |c| gadget(c.p, d.id, at, 38.0, t.ink));
                    self.charge(c, at, 40.0, d.charging, tone, n);
                    c.after(went, wait, |c| c.num(&cent(d.v), BIG.size(170).mid(), r(a.x, a.bottom() - 37.0, a.w, 22.0), t.ink));
                }
                (Size::S, 2) => {
                    let at = (a.x + 44.0, a.y + 43.0 + 66.0 * n as f32);
                    c.ring(at, 24.0, 6.0, part, tone);
                    c.after(went, wait, |c| gadget(c.p, d.id, at, 23.0, t.ink));
                    self.charge(c, at, 24.0, d.charging, tone, n);
                    c.after(went, wait, |c| c.num(&cent(d.v), BIG.size(190), r(at.0 + 35.0, at.1 - 13.0, 70.0, 26.0), t.ink));
                }
                (Size::S, _) => {
                    let at = (a.x + 44.0 + 64.0 * (n % 2) as f32, a.y + 44.0 + 64.0 * (n / 2) as f32);
                    c.ring(at, 24.0, 6.0, part, tone);
                    c.after(went, wait, |c| gadget(c.p, d.id, at, 23.0, t.ink));
                    self.charge(c, at, 24.0, d.charging, tone, n);
                }
                (Size::M, 2..) => {
                    let one = (a.w - 24.0) / many as f32;
                    let at = (a.x + 12.0 + one * (n as f32 + 0.5), a.y + 52.0);
                    c.ring(at, 28.0, 6.5, part, tone);
                    c.after(went, wait, |c| gadget(c.p, d.id, at, 28.0, t.ink));
                    self.charge(c, at, 28.0, d.charging, tone, n);
                    c.after(went, wait, |c| {
                        c.num(&cent(d.v), BIG.size(160).mid(), r(at.0 - one / 2.0, a.y + 95.0, one, 20.0), t.ink);
                        c.say(called(d.id), mid(SMALL), r(at.0 - one / 2.0, a.y + 116.0, one, 17.0), t.dim);
                    });
                }
                _ => {
                    // вещей мало: они крупнее
                    let k = [1.75, 1.5, 1.2, 1.0][many - 1];
                    let step = 72.0 * k;
                    let top = a.y + (a.h - step * many as f32) / 2.0;
                    let at = (a.x + 24.0 + 24.0 * k, top + step * (n as f32 + 0.5));
                    c.ring(at, 24.0 * k, 6.0 * k, part, tone);
                    c.after(went, wait, |c| gadget(c.p, d.id, at, 23.0 * k, t.ink));
                    self.charge(c, at, 24.0 * k, d.charging, tone, n);
                    c.after(went, wait, |c| {
                        let text = cent(d.v);
                        let s = BIG.size((200.0 * k.sqrt()) as u16);
                        let w = c.width(&text, s) + 2.0;
                        c.num(&text, s, r(a.right() - PAD - 4.0 - w, at.1 - 14.0, w, 28.0), t.ink);
                        let left = 42.0 + 48.0 * k;
                        let (x, wide) = (a.x + left, a.w - left - PAD - w - 14.0);
                        let more = if d.charging { t!("Заряжается", "Charging") } else { d.name.as_str() };
                        let up = if more.is_empty() { 11.0 } else { 20.0 };
                        c.say(called(d.id), TEXT.size((150.0 * k.sqrt()) as u16).bold(), r(x, at.1 - up, wide, 22.0), t.ink);
                        c.say(more, SMALL, r(x, at.1 + 2.0, wide, 17.0), if d.charging { tone } else { t.dim });
                    });
                }
            }
        }
    }

    /// Молния на кольце, пока вещь заряжается.
    fn charge(&mut self, c: &mut Pen, (x, y): (f32, f32), far: f32, on: bool, tone: C, n: usize) {
        let k = self.ui.tw(key("bolt", n), 0, on as u8 as f32, 0.45, [0.3, 1.5, 0.4, 1.0]);
        if k <= 0.01 {
            return;
        }
        let (x, y) = (x + far * 0.72, y + far * 0.72);
        c.p.push((x, y), (k, k), (0.0, 0.0));
        c.p.fill(r(x - 10.0, y - 10.0, 20.0, 20.0), 10.0, c.t.bg | 255);
        c.p.push((0.0, 0.0), (1.1, 1.1), (x - 13.2, y - 14.3));
        c.p.figure(BOLT, tone);
        c.p.pop();
        c.p.pop();
    }
}

fn called(id: &str) -> &'static str {
    if id == "batt" { t!("Компьютер", "Computer") } else { cells::shape(id).1 }
}

/// Мышь, клавиатура, наушники или сам ноутбук контуром.
fn gadget(p: &mut Paint, id: &str, (x, y): (f32, f32), side: f32, c: C) {
    let shape = if id == "batt" { LAPTOP } else { cells::shape(id).0 };
    for d in shape {
        p.icon(d, r(x - side / 2.0, y - side / 2.0, side, side), c, 1.7);
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_line() {
        assert_eq!(curve(&[]), "");
        assert_eq!(curve(&[(0.0, 1.0), (9.0, 4.0)]), "M0.00 1.00C3.00 1.00 6.00 4.00 9.00 4.00");
        // прямая остаётся прямой, а вершина не выше своей точки
        assert_eq!(curve(&[(0.0, 0.0), (3.0, 3.0), (6.0, 6.0), (9.0, 0.0)]).split('C').nth(2), Some("4.00 4.00 5.00 6.00 6.00 6.00"));
    }
}
