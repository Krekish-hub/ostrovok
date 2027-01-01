//! Часы, месяц и «Фокус»: карточки, в которых идёт время.
use super::super::focus::Lap;
use super::super::ui::{fade, Kind as Hit};
use super::super::*;
use super::cards::{key, mid, Face, Pen, HEAD, PAD, SMALL};
use super::grid::Size;
use super::over;
use crate::lang::plural;
use crate::paint::{mix, r, C, R, S, TEXT};

const PREV: &str = "M14.5 6l-6 6 6 6";
const NEXT: &str = "M9.5 6l6 6-6 6";
const RING: &str = "O12 12 8.500O12 12 4.500M12 12h.01";
const PLAY: &str = "M8.500 5.500v13l10.500-6.500z";
const PAUSE: &str = "M9 6.500v11M15 6.500v11";
/// Красный день календаря.
const FREE: C = 0xff7a72ff;

const BIG: S = TEXT.bold().num().show();

/// «пятница» → «Пятница»: одна на строке, она начинается с большой буквы.
fn title(t: &str) -> String {
    let mut all = t.chars();
    all.next().map(|c| c.to_uppercase().chain(all).collect()).unwrap_or_default()
}

/// День недели целиком и «25 декабря» отдельно.
fn day(t: &Moment) -> (String, String) {
    let long = t.long();
    let week = long.split_once(", ").map_or("", |l| l.0);
    (title(week), t.plain())
}

/// Ближайший праздник: имя и сколько до него.
fn feast(t: &Moment) -> Option<(&'static str, String)> {
    let (at, name) = days::ahead(t.number())?;
    Some((name, match at - t.number() {
        0 => t!("сегодня", "today").into(),
        1 => t!("завтра", "tomorrow").into(),
        n => [f!("через {n} день", "in {n} day"), f!("через {n} дня", "in {n} days"), f!("через {n} дней", "in {n} days")][plural(n as u64)].clone(),
    }))
}


/// Three selectable groups in the clock widget. The Windows zone database
/// applies seasonal clock changes; fixed UTC is used only for preview/tests.
const WORLD: [[(L, &str); 3]; 3] = [
    [(L("Лондон", "London"), "GMT"), (L("Москва", "Moscow"), "Russian"), (L("Токио", "Tokyo"), "Tokyo")],
    [(L("Москва", "Moscow"), "Russian"), (L("Екатеринбург", "Yekaterinburg"), "Ekaterinburg"), (L("Чита", "Chita"), "Transbaikal")],
    [(L("Нью-Йорк", "New York"), "Eastern"), (L("Дубай", "Dubai"), "Arabian"), (L("Сингапур", "Singapore"), "Singapore")],
];

use windows::Win32::Foundation::SYSTEMTIME;

fn day_number(t: &SYSTEMTIME) -> i32 {
    Moment { year: t.wYear as i32, month: t.wMonth as i32, day: t.wDay as i32, ..Default::default() }.number()
}

/// Convert the *same* UTC instant to the current Windows time zone, with
/// dynamic DST. A failed conversion is unknown, not an assumed UTC date.
fn local_day(utc: &SYSTEMTIME) -> Option<i32> {
    use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION};
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if GetDynamicTimeZoneInformation(&mut zone) == u32::MAX { return None }
        SystemTimeToTzSpecificLocalTimeEx(Some(&zone), utc, &mut local).ok()?;
    }
    Some(day_number(&local))
}

fn day_marker(offset: i32) -> Option<String> {
    if offset == 0 { return None }
    let sign = if offset < 0 { "−" } else { "+" };
    let n = offset.unsigned_abs();
    Some(format!("{sign}{n} {}", t!("д", "d")))
}

#[derive(Default)]
pub(super) struct WorldCache {
    key: Option<([u16; 5], usize, bool)>,
    times: [Option<(u16, u16)>; 3],
    days: [Option<i32>; 3],
    here: Option<i32>,
}

impl WorldCache {
    fn get(&mut self, utc: SYSTEMTIME, group: usize, fixed: bool) -> [Option<(u16, u16)>; 3] {
        let key = ([utc.wYear, utc.wMonth, utc.wDay, utc.wHour, utc.wMinute], group, fixed);
        if self.key != Some(key) {
            // Derive date and time together from the existing three Windows conversions.
            let cities = WORLD[group].map(|(_, zone)| super::super::launch::towns::there(zone, &utc));
            self.times = cities.map(|t| t.map(|t| (t.wHour, t.wMinute)));
            self.days = cities.map(|t| t.map(|t| day_number(&t)));
            self.here = if fixed { Some(day_number(&utc)) } else { local_day(&utc) };
            self.key = Some(key);
        }
        self.times
    }

    fn offset(&self, n: usize) -> Option<i32> {
        Some(self.days.get(n).copied().flatten()? - self.here?)
    }
}

impl Face {
    fn world_clock(&mut self, c: &mut Pen) {
        let fixed = c.f.fixed.is_some();
        let utc = if let Some(t) = c.f.fixed {
            SYSTEMTIME { wYear: t.year as u16, wMonth: t.month as u16, wDay: t.day as u16, wHour: t.hour as u16, wMinute: t.min as u16, ..Default::default() }
        } else {
            unsafe { windows::Win32::System::SystemInformation::GetSystemTime() }
        };
        let group = (c.face.saturating_sub(3) as usize).min(WORLD.len() - 1);
        let times = self.world.get(utc, group, fixed);
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let small = c.size == Size::S;
        let big = c.size == Size::L;
        let title = t!("Мировое время", "World time");
        c.after(went, 0.02, |c| c.say(title, SMALL.bold().mid(), r(a.x + 10.0, a.y + 10.0, a.w - 20.0, 20.0), t.dim));
        let top = if big { 53.0 } else { 36.0 };
        let step = if big { 78.0 } else { 33.0 };
        for (i, ((name, _), time)) in WORLD[group].into_iter().zip(times).enumerate() {
            let y = a.y + top + step * i as f32;
            let name = if small && group == 1 && i == 1 { t!("Екатеринб.", "Yekaterinb.") } else { name.t() };
            let marker = self.world.offset(i).and_then(day_marker);
            let time = time.map_or_else(|| "--:--".into(), |(h, m)| format!("{h:02}:{m:02}"));
            c.after(went, 0.08 + i as f32 * 0.06, |c| {
                let b = r(a.x + 12.0, y, a.w - 24.0, step - 3.0);
                c.p.fill(b, if big { 14.0 } else { 8.0 }, t.fill);
                let label = if big { TEXT.size(170).bold() } else { SMALL };
                let digits = if big { BIG.size(290).right() } else { BIG.size(144).right() };
                let width = if big { 110.0 } else { 49.0 };
                let label_w = b.w - width - 18.0;
                if let Some(marker) = marker.as_ref() {
                    let sub = if big { 23.0 } else { 12.0 };
                    let tiny = TEXT.size(if big { 135 } else { 95 });
                    c.say(name, label, r(b.x + 7.0, b.y, label_w, b.h - sub), t.ink);
                    c.say(marker, tiny, r(b.x + 7.0, b.bottom() - sub, label_w, sub), t.dim);
                } else {
                    c.say(name, label, r(b.x + 7.0, b.y, label_w, b.h), t.ink);
                }
                c.num(&time, digits, r(b.right() - width - 6.0, b.y, width, b.h), t.main);
            });
        }
    }
}

#[cfg(test)]
mod world_tests {
    use super::*;
    use windows::Win32::Foundation::SYSTEMTIME;

    #[test]
    fn exact_dst_boundaries_2026() {
        let mut cache = WorldCache::default();
        // London and New York are the first cities of groups 0 and 2.
        for (group, month, day, hour, before, after) in [
            (0, 3, 29, 1, (0, 59), (2, 0)),
            (0, 10, 25, 1, (1, 59), (1, 0)),
            (2, 3, 8, 7, (1, 59), (3, 0)),
            (2, 11, 1, 6, (1, 59), (1, 0)),
        ] {
            let at = SYSTEMTIME { wYear: 2026, wMonth: month, wDay: day, wHour: hour, ..Default::default() };
            let prev = SYSTEMTIME { wHour: hour - 1, wMinute: 59, ..at };
            assert_eq!(cache.get(prev, group, true)[0], Some(before), "before {month}/{day}");
            assert_eq!(cache.get(at, group, true)[0], Some(after), "at {month}/{day}");
        }
    }

    #[test]
    fn utc_year_rollover_and_same_minute_on_different_dates() {
        let mut cache = WorldCache::default();
        let utc = |year, month, day, hour, minute| SYSTEMTIME {
            wYear: year, wMonth: month, wDay: day, wHour: hour, wMinute: minute, ..Default::default()
        };
        assert_eq!(cache.get(utc(2026, 12, 31, 23, 59), 0, true), [Some((23, 59)), Some((2, 59)), Some((8, 59))]);
        assert_eq!(cache.get(utc(2027, 1, 1, 0, 0), 0, true), [Some((0, 0)), Some((3, 0)), Some((9, 0))]);

        // London changes on March 29 in 2026 and March 28 in 2027.
        assert_eq!(cache.get(utc(2026, 3, 29, 1, 0), 0, true)[0], Some((2, 0)));
        assert_eq!(cache.get(utc(2026, 3, 28, 1, 0), 0, true)[0], Some((1, 0)));
        assert_eq!(cache.get(utc(2027, 3, 28, 1, 0), 0, true)[0], Some((2, 0)));
    }

    #[test]
    fn calendar_offsets_cross_midnight_year_and_leap_day() {
        let utc = |year, month, day, hour, minute| SYSTEMTIME {
            wYear: year, wMonth: month, wDay: day, wHour: hour, wMinute: minute, ..Default::default()
        };
        let mut cache = WorldCache::default();
        let at = utc(2026, 12, 31, 23, 59);
        cache.get(at, 0, true);
        let offsets = |c: &WorldCache| [c.offset(0), c.offset(1), c.offset(2)];
        assert_eq!(offsets(&cache), [Some(0), Some(1), Some(1)]);
        // The same instant relative to a local PC already on January 1.
        cache.here = cache.days[2];
        assert_eq!(offsets(&cache), [Some(-1), Some(0), Some(0)]);
        // An unknown local zone or a failed city conversion must not fabricate a marker.
        cache.here = None;
        assert_eq!(offsets(&cache), [None; 3]);

        cache.get(utc(2027, 1, 1, 0, 0), 2, true);
        assert_eq!(offsets(&cache), [Some(-1), Some(0), Some(0)]);
        cache.get(utc(2028, 2, 29, 23, 59), 0, true);
        assert_eq!(offsets(&cache), [Some(0), Some(1), Some(1)]);
        cache.get(utc(2028, 3, 1, 0, 0), 2, true);
        assert_eq!(offsets(&cache), [Some(-1), Some(0), Some(0)]);
        cache.days[0] = None;
        assert_eq!(cache.offset(0), None);
        assert!(day_marker(0).is_none());
        assert_eq!(day_marker(1).as_deref(), Some(t!("+1 д", "+1 d")));
        assert_eq!(day_marker(-1).as_deref(), Some(t!("−1 д", "−1 d")));
        crate::lang::english(|| {
            assert_eq!(day_marker(1).as_deref(), Some("+1 d"));
            assert_eq!(day_marker(-1).as_deref(), Some("−1 d"));
        });
    }

    #[test]
    fn local_calendar_conversion_uses_same_utc_sample() {
        let at = SYSTEMTIME { wYear: 2027, wMonth: 1, wDay: 1, wHour: 0, wMinute: 30, ..Default::default() };
        let here = local_day(&at).expect("Windows local time zone conversion");
        let utc = day_number(&at);
        assert!((here - utc).abs() <= 1);
        let mut cache = WorldCache::default();
        cache.get(at, 0, false);
        assert_eq!(cache.here, Some(here));
        // Preview mode uses UTC as its fixed reference, never the CI machine's time zone.
        cache.get(at, 0, true);
        assert_eq!(cache.here, Some(utc));
    }

    #[test]
    fn world_cache_seasons_and_selection() {
        let mut cache = WorldCache::default();
        let mut utc = SYSTEMTIME { wYear: 2026, wMonth: 1, wDay: 15, wHour: 12, wMinute: 0, ..Default::default() };
        assert_eq!(cache.get(utc, 0, true), [Some((12, 0)), Some((15, 0)), Some((21, 0))]);
        utc.wMonth = 7;
        assert_eq!(cache.get(utc, 0, true), [Some((13, 0)), Some((15, 0)), Some((21, 0))]);
        assert_eq!(cache.get(utc, 1, true), [Some((15, 0)), Some((17, 0)), Some((21, 0))]);
        assert_eq!(cache.get(utc, 2, true), [Some((8, 0)), Some((16, 0)), Some((20, 0))]);
        utc.wMinute = 1;
        assert_eq!(cache.get(utc, 2, true)[0], Some((8, 1)));
    }
}
impl Face {
    // ---------- часы ----------

    pub(super) fn clock(&mut self, c: &mut Pen) {
        match c.face {
            0 => self.numbers(c),
            1 => self.hands(c),
            2 => self.date(c),
            _ => self.world_clock(c),
        }
    }

    /// Крупные цифры: на средней карточке в строку, на остальных одни над другими.
    fn numbers(&mut self, c: &mut Pen) {
        let (a, t, now, went) = (c.a, c.t, c.f.time(), self.went(c.now));
        let (h, m) = (format!("{:02}", now.hour), format!("{:02}", now.min));
        let (x, y) = a.mid();
        if c.size == Size::M {
            const TIME: S = BIG.size(880);
            let (w, e, l) = (draw::wide(c.p, &h, TIME), draw::wide(c.p, ":", TIME), draw::wide(c.p, &m, TIME));
            let (left, y) = (x - (w + e + l) / 2.0, a.y + 62.0);
            c.after(went, 0.05, |c| {
                self.digits(c, 0, &h, TIME, (left, y), t.ink);
                // двоеточие стоит по середине цифр, а не на строке
                c.num(":", TIME, r(left + w, y - 66.0, e + 20.0, 120.0), t.dim);
                self.digits(c, 1, &m, TIME, (left + w + e, y), t.main);
            });
            let (week, date) = day(&now);
            c.after(went, 0.14, |c| c.say(&format!("{week}, {date}"), mid(TEXT.size(150)), r(a.x, a.y + 110.0, a.w, 22.0), t.dim));
            return;
        }
        let big = c.size == Size::L;
        let s = BIG.size(if big { 1520 } else { 690 });
        let (step, y) = if big { (61.0, a.y + 136.0) } else { (28.5, y) };
        for (n, (text, ink)) in [(&h, t.ink), (&m, t.main)].into_iter().enumerate() {
            let w = draw::wide(c.p, text, s);
            c.after(went, 0.05 + 0.07 * n as f32, |c| self.digits(c, n, text, s, (x - w / 2.0, y + step * (n as f32 * 2.0 - 1.0)), ink));
        }
        if big {
            let (week, date) = day(&now);
            c.after(went, 0.2, |c| c.say(&format!("{week}, {date}"), mid(TEXT.size(160)), r(a.x, a.bottom() - 48.0, a.w, 24.0), t.dim));
        }
    }

    /// Стрелки. Раз в минуту они доезжают до нового места и замирают.
    fn hands(&mut self, c: &mut Pen) {
        let (a, t, now, went) = (c.a, c.t, c.f.time(), self.went(c.now));
        let (at, far) = match c.size {
            Size::S => (a.mid(), 61.0),
            Size::M => ((a.x + 78.0, a.mid().1), 61.0),
            Size::L => (a.mid(), 138.0),
        };
        let big = c.size == Size::L;
        // стрелки не крутятся назад: полный счёт минут, а не остаток от круга
        let all = (now.number() - 20_000) as f32 * 2.0 * 720.0 + (now.hour * 60 + now.min) as f32;
        let turn = all.rem_euclid(720.0);
        let was = self.ui.seen(key("hand", 0), 0);
        // прошла полночь, полдень или сменилось лицо: без пробега через весь круг
        if (turn - was).abs() > 90.0 {
            self.ui.put(key("hand", 0), 0, turn - 2.0);
        }
        let go = self.ui.tw(key("hand", 0), 0, turn, 0.7, [0.3, 1.5, 0.5, 1.0]);
        let point = |deg: f32, long: f32| {
            let (s, k) = deg.to_radians().sin_cos();
            (at.0 + long * s, at.1 - long * k)
        };
        for n in 0..60 {
            let (hour, main) = (n % 5 == 0, n % 15 == 0);
            if !hour && !big {
                continue;
            }
            let (long, bold, ink) = if big { (if hour { 11.0 } else { 5.0 }, if hour { 3.2 } else { 1.6 }, if main { t.ink } else if hour { t.dim } else { fade(t.dim, 0.45) }) } else { (if main { 8.0 } else { 4.5 }, 2.6, if main { t.ink } else { fade(t.dim, 0.75) }) };
            // штрихи встают по кругу один за другим
            c.after(went, 0.05 + n as f32 * 0.004, |c| c.p.line(point(n as f32 * 6.0, far - long), point(n as f32 * 6.0, far), ink, bold));
        }
        if big {
            const N: S = BIG.size(270).mid();
            for (n, l) in ["12", "3", "6", "9"].into_iter().enumerate() {
                let (x, y) = point(n as f32 * 90.0, far - 33.0);
                c.after(went, 0.1 + 0.05 * n as f32, |c| c.num(l, N, r(x - 30.0, y - 20.0, 60.0, 40.0), t.ink));
            }
            c.after(went, 0.2, |c| {
                let text = now.brief();
                let w = c.width(&text, TEXT.bold()) + 22.0;
                let b = r(at.0 - w / 2.0, at.1 + 34.0, w, 24.0);
                c.p.fill(b, 12.0, t.fill);
                c.say(&text, TEXT.bold().mid(), b, t.main);
            });
        }
        let k = far / 61.0;
        c.after(went, 0.12, |c| {
            // короткая тень под стрелками отрывает их от цифр
            for (deg, long, bold, ink) in [(go / 2.0, 30.0 * k, 5.6 * k.sqrt(), t.ink), (go * 6.0, 46.0 * k, 4.0 * k.sqrt(), t.main)] {
                let (from, to) = (point(deg + 180.0, 7.0 * k), point(deg, long));
                c.p.line((from.0, from.1 + 1.0), (to.0, to.1 + 1.0), 0x00000030, bold + 1.0);
                c.p.line(from, to, ink, bold);
            }
            c.p.fill(r(at.0 - 4.5 * k, at.1 - 4.5 * k, 9.0 * k, 9.0 * k), 4.5 * k, t.main);
            c.p.fill(r(at.0 - 1.8 * k, at.1 - 1.8 * k, 3.6 * k, 3.6 * k), 1.8 * k, t.bg | 255);
        });
        if c.size == Size::M {
            self.beside(c, &now, went);
        }
    }

    /// Справа на средней карточке: время, день и ближайший праздник.
    fn beside(&mut self, c: &mut Pen, now: &Moment, went: f32) {
        let (a, t) = (c.a, c.t);
        let (x, w) = (a.x + 164.0, a.w - 164.0 - PAD);
        let (week, date) = day(now);
        let feast = feast(now);
        let y = a.mid().1 - if feast.is_some() { 47.0 } else { 22.0 };
        c.after(went, 0.12, |c| c.say(&week, TEXT.size(140).bold(), r(x, y, w, 20.0), t.main));
        c.after(went, 0.17, |c| c.say(&date, TEXT.size(200).bold().show(), r(x, y + 19.0, w + 4.0, 28.0), t.ink));
        if let Some((name, when)) = feast {
            c.after(went, 0.23, |c| {
                c.say(name, SMALL.bold(), r(x, y + 60.0, w, 17.0), t.ink);
                c.say(&when, SMALL, r(x, y + 77.0, w, 17.0), t.dim);
            });
        }
    }

    /// День крупно, как листок календаря.
    fn date(&mut self, c: &mut Pen) {
        let (a, t, now, went) = (c.a, c.t, c.f.time(), self.went(c.now));
        let (week, date) = day(&now);
        let month = date.split_once(' ').map_or("", |d| d.1).to_string();
        let free = days::of(now.number()).free;
        let red = if free { t.data(FREE) } else { t.main };
        let x = a.x + PAD + 2.0;
        let n = now.day.to_string();
        if c.size != Size::L {
            const N: S = BIG.size(760);
            c.after(went, 0.05, |c| c.say(&week, TEXT.size(150).bold(), r(x, a.y + 15.0, 128.0, 22.0), red));
            c.after(went, 0.1, |c| self.digits(c, 0, &n, N, (x - 3.0, a.y + 77.0), t.ink));
            c.after(went, 0.15, |c| c.say(&month, TEXT.size(150), r(x, a.bottom() - 37.0, 128.0, 22.0), t.dim));
            if c.size == Size::M {
                const TIME: S = BIG.size(400);
                let x = a.x + 172.0;
                let w = a.w - 172.0 - PAD;
                let time = now.clock();
                c.after(went, 0.15, |c| self.digits(c, 1, &time, TIME, (x - 1.0, a.y + 41.0), t.ink));
                if let Some((name, when)) = feast(&now) {
                    c.after(went, 0.21, |c| {
                        let high = c.p.measure(name, S { lines: 2, ..SMALL.bold() }, w).1;
                        c.p.text(name, S { lines: 2, ..SMALL.bold() }, r(x, a.bottom() - 37.0 - high, w, high + 1.0), t.ink);
                        c.say(&when, SMALL, r(x, a.bottom() - 36.0, w, 18.0), t.dim);
                    });
                }
            }
            return;
        }
        const N: S = BIG.size(1450);
        c.after(went, 0.05, |c| c.say(&week, TEXT.size(230).bold().show(), r(x + 2.0, a.y + 18.0, a.w - 40.0, 32.0), red));
        c.after(went, 0.1, |c| self.digits(c, 0, &n, N, (x - 5.0, a.y + 125.0), t.ink));
        c.after(went, 0.15, |c| {
            c.p.text(&month, TEXT.size(180).right(), r(a.x + 170.0, a.y + 23.0, a.w - 170.0 - PAD - 4.0, 26.0), t.dim);
            let time = now.clock();
            let w = draw::wide(c.p, &time, BIG.size(300));
            self.digits(c, 1, &time, BIG.size(300), (a.right() - PAD - 4.0 - w, a.y + 167.0), t.dim);
        });
        // неделя, в которой мы сейчас
        let step = (a.w - PAD * 2.0) / 7.0;
        let first = now.number() - (now.number() + 3).rem_euclid(7);
        for n in 0..7 {
            let (own, here) = (Moment::from(first + n), first + n == now.number());
            let b = r(a.x + PAD + step * n as f32, a.y + 212.0, step, 48.0);
            let ink = if days::of(first + n).free { t.data(FREE) } else { t.ink };
            c.after(went, 0.18 + 0.03 * n as f32, |c| {
                if here {
                    c.p.fill(r(b.x + 2.0, b.y - 2.0, b.w - 4.0, b.h + 2.0), 14.0, t.main);
                }
                c.say(super::super::sky::WEEK[n as usize].t(), SMALL.size(110).mid(), r(b.x, b.y + 3.0, b.w, 16.0), if here { fade(over(t.main), 0.75) } else { t.dim });
                c.num(&own.day.to_string(), BIG.size(160).mid(), r(b.x, b.y + 20.0, b.w, 22.0), if here { over(t.main) } else { ink });
            });
        }
        if let Some((name, when)) = feast(&now) {
            let w = c.width(&when, SMALL) + 2.0;
            let b = r(a.x + PAD + 4.0, a.bottom() - 40.0, a.w - PAD * 2.0 - 8.0, 20.0);
            c.after(went, 0.4, |c| {
                c.say(name, SMALL.size(120).bold(), r(b.x, b.y, b.w - w - 10.0, b.h), t.ink);
                c.say(&when, SMALL, r(b.right() - w, b.y, w, b.h), t.dim);
            });
        }
    }

    // ---------- месяц ----------

    pub(super) fn month(&mut self, c: &mut Pen) {
        let (a, t, now, went) = (c.a, c.t, c.f.time(), self.went(c.now));
        let by = self.by;
        let name = title(now.moon(by).1);
        // от листания сетка въезжает заново, а заголовок и сегодняшний день стоят
        let turned = if c.still { 9.0 } else { (c.now - self.turn) as f32 };
        match c.size {
            Size::S => {
                c.after(went, 0.05, |c| c.say(&name, TEXT.bold(), r(a.x + 15.0, a.y + 11.0, 90.0, 18.0), t.main));
                let year = (now.month != 1 || by != 0).then(String::new).unwrap_or_else(|| now.year.to_string());
                c.say(&year, SMALL.right(), r(a.right() - 60.0, a.y + 11.0, 45.0, 18.0), t.dim);
                self.weeks(c, r(a.x + 9.0, a.y + 31.0, a.w - 18.0, a.h - 40.0), (105, 13.0), false, went);
            }
            Size::M => {
                let (week, date) = day(&now);
                let today = days::of(now.number());
                let red = if today.free { t.data(FREE) } else { t.main };
                let x = a.x + PAD + 2.0;
                let n = now.day.to_string();
                c.after(went, 0.05, |c| c.say(&week, TEXT.size(150).bold(), r(x, a.y + 15.0, 128.0, 22.0), red));
                c.after(went, 0.1, |c| self.digits(c, 0, &n, BIG.size(700), (x - 3.0, a.y + 73.0), t.ink));
                let under = today.name.map_or_else(|| date.split_once(' ').map_or("", |d| d.1).to_string(), |n| n.to_string());
                let s = if today.name.is_some() { SMALL } else { TEXT.size(150) };
                c.after(went, 0.15, |c| c.say(&under, s, r(x, a.bottom() - 37.0, 122.0, 22.0), t.dim));
                self.weeks(c, r(a.x + 146.0, a.y + 11.0, a.w - 146.0 - 12.0, a.h - 21.0), (110, 14.0), false, went);
            }
            Size::L => {
                let full = title(&now.title(by));
                c.after(went, 0.05, |c| c.say(&full, TEXT.size(190).bold().show(), r(a.x + PAD + 2.0, a.y + 13.0, 200.0, 28.0), t.ink));
                for (n, shape) in [PREV, NEXT].into_iter().enumerate() {
                    let b = r(a.right() - 78.0 + 32.0 * n as f32, a.y + 12.0, 30.0, 30.0);
                    self.knob(c, key("moon", n), b, 0, t.hot, |c, at| c.icon(shape, at, 17.0, t.ink, 2.3));
                }
                let next = feast(&now);
                let foot = if next.is_some() { 34.0 } else { 8.0 };
                self.weeks(c, r(a.x + 12.0, a.y + 50.0, a.w - 24.0, a.h - 50.0 - foot), (145, 20.0), true, went.min(turned));
                if let Some((name, when)) = next {
                    let w = c.width(&when, SMALL) + 2.0;
                    let b = r(a.x + PAD + 4.0, a.bottom() - 34.0, a.w - PAD * 2.0 - 8.0, 20.0);
                    c.after(went, 0.4, |c| {
                        c.say(name, SMALL.bold(), r(b.x, b.y, b.w - w - 10.0, b.h), t.ink);
                        c.say(&when, SMALL, r(b.right() - w, b.y, w, b.h), t.dim);
                    });
                }
            }
        }
    }

    /// Недели месяца в `a`. `size`: буквы и высота строки с днями недели, `all`: показывать ли соседние месяцы.
    fn weeks(&mut self, c: &mut Pen, a: R, (size, head): (u16, f32), all: bool, went: f32) {
        let (t, grid) = (c.t, c.f.time().grid(self.by));
        // пустую последнюю неделю не показываем: строки просторнее
        let rows = grid.iter().rposition(|d| !d.off).unwrap_or(34) / 7 + 1;
        let (w, h) = (a.w / 7.0, (a.h - head) / rows as f32);
        let s = BIG.size(size).mid();
        for (n, l) in super::super::sky::WEEK.iter().enumerate() {
            // в тесноте одной буквы хватает
            let short: String = title(l.t()).chars().take(if w < 26.0 { 1 } else { 3 }).collect();
            c.say(&short, TEXT.size((size - 15).max(105)).bold().mid(), r(a.x + w * n as f32 - 4.0, a.y, w + 8.0, head), if n > 4 { fade(t.data(FREE), 0.75) } else { t.dim });
        }
        for (n, d) in grid.iter().take(rows * 7).enumerate() {
            if d.off && !all {
                continue;
            }
            let (row, col) = (n / 7, n % 7);
            let b = r(a.x + w * col as f32, a.y + head + h * row as f32, w, h);
            let own = days::of(d.n);
            let ink = if own.free { t.data(FREE) } else { t.ink };
            c.after(went, 0.08 + 0.02 * (row + col) as f32, |c| {
                let mut s = s;
                if d.today {
                    let side = w.min(h).min(34.0) + 1.0;
                    let (x, y) = b.mid();
                    c.p.fill(r(x - side / 2.0, y - side / 2.0, side, side), side / 2.0, t.main);
                } else if d.off || !own.free {
                    s.weight = 500;
                }
                let ink = if d.today { over(t.main) } else if d.off { fade(ink, 0.32) } else { ink };
                c.num(&d.day.to_string(), s, r(b.x - 6.0, b.y - 6.0, b.w + 12.0, b.h + 12.0), ink);
            });
        }
    }

    // ---------- «Фокус» ----------

    pub(super) fn focus(&mut self, c: &mut Pen) {
        if !c.f.has("focus") {
            return self.empty(c, RING, t!("Фокус убран", "Focus is off"), t!("Круги работы и отдыха, а сообщения ждут", "Work and rest rounds, messages wait"), Some(("turn-focus", t!("Включить", "Turn on"))));
        }
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let timer = c.f.timer;
        let left = timer.map(|t| t.left(unix()).max(0.0));
        let (rest, plain) = (timer.is_some_and(|t| t.lap == Lap::Rest), timer.is_some_and(|t| t.lap == Lap::Plain));
        let paused = timer.is_some_and(|t| t.paused.is_some());
        let tone = t.data(if rest { GOOD } else { AMBER });
        let secs = left.map_or(c.f.work as u64 * 60, |l| (l / 1000.0).ceil() as u64);
        let text = format!("{}:{:02}", secs / 60, secs % 60);
        // доля по целым секундам: иначе цель перехода уходила бы каждый кадр и он бы не кончался
        let part = timer.map_or(1.0, |t| (secs as f64 * 1000.0 / t.total).min(1.0) as f32);
        let (at, far, bold, s) = match c.size {
            Size::S => (a.mid(), 56.0, 8.0, BIG.size(if text.len() > 5 { 240 } else { 290 })),
            Size::M => ((a.x + 76.0, a.mid().1), 54.0, 8.0, BIG.size(if text.len() > 5 { 240 } else { 280 })),
            Size::L => ((a.mid().0, a.y + 122.0), 92.0, 12.0, BIG.size(520)),
        };
        // круг не начат: кольцо целое и тихое
        let seen = self.ui.tw(key("run", 0), 0, timer.is_some() as u8 as f32, 0.4, EASE);
        // каждую секунду круг короче на волосок: его не анимируем, а большой шаг едет плавно
        if (self.ui.seen(key("run", 0), 1) - part).abs() < 0.03 && !self.ui.busy() {
            self.ui.put(key("run", 0), 1, part);
        }
        let go = self.ui.tw(key("run", 0), 1, part, 0.8, OUT);
        let pour = if c.still { 1.0 } else { bend(OUT, went / 0.9) };
        c.ring(at, far, bold, go * pour, mix(fade(tone, 0.5), tone, seen));
        let w = draw::wide(c.p, &text, s);
        let up = if c.size == Size::L { 6.0 } else { 7.0 };
        c.after(went, 0.1, |c| self.digits(c, 2, &text, s, (at.0 - w / 2.0, at.1 - up), if paused { t.dim } else { t.ink }));
        // пуск и пауза прямо в кольце
        let side = if c.size == Size::L { 40.0 } else { 28.0 };
        let b = r(at.0 - side / 2.0, at.1 + if c.size == Size::L { 28.0 } else { 12.0 }, side, side);
        let run = timer.is_some() && !paused;
        self.knob(c, key(if timer.is_some() { "pause" } else { "start" }, 0), b, 0, t.hot, |c, at| {
            if run {
                c.icon(PAUSE, at, side * 0.68, tone, 3.2);
            } else {
                c.p.push((0.0, 0.0), (side * 0.72 / 24.0, side * 0.72 / 24.0), (at.0 - side * 0.375, at.1 - side * 0.353));
                c.p.figure(PLAY, tone);
                c.p.pop();
            }
        });
        if c.size == Size::S {
            return;
        }
        let name = match (paused, rest, plain, timer.is_some()) {
            (true, ..) => t!("Пауза", "Paused"),
            (_, true, ..) => t!("Отдых", "Rest"),
            (_, _, true, _) => t!("Таймер", "Timer"),
            (.., true) => t!("Работа", "Work"),
            _ => t!("Фокус", "Focus"),
        };
        let more = match left {
            Some(_) if paused => t!("Время ждёт вас", "Time is waiting").to_string(),
            Some(l) => {
                let end = c.f.fixed.map_or_else(|| Moment::now().number() as f64 * 86400.0 + { let t = Moment::now(); (t.hour * 3600 + t.min * 60 + t.sec) as f64 }, |t| (t.hour * 3600 + t.min * 60) as f64) + l / 1000.0;
                let min = (end / 60.0) as i64 % 1440;
                f!("До {:02}:{:02}", "Until {:02}:{:02}", min / 60, min % 60)
            }
            None => t!("Сообщения подождут", "Messages will wait").to_string(),
        };
        let end = timer.is_some();
        if c.size == Size::M {
            let x = a.x + 154.0;
            let w = a.right() - PAD - x;
            c.after(went, 0.12, |c| c.say(name, TEXT.size(190).bold().show(), r(x, a.y + 26.0, w, 26.0), t.ink));
            c.after(went, 0.16, |c| c.say(&more, SMALL.size(120), r(x, a.y + 52.0, w + 4.0, 18.0), t.dim));
            let b = r(x, a.y + 92.0, w, 32.0);
            c.after(went, 0.22, |c| match end {
                true => self.pill(c, key("end", 0), b, t!("Закончить", "Finish"), None),
                false => self.pill(c, key("start", 1), b, t!("Начать", "Start"), Some(tone)),
            });
            return;
        }
        c.after(went, 0.12, |c| c.say(name, mid(HEAD.size(180)), r(a.x, a.y + 224.0, a.w, 24.0), t.ink));
        c.after(went, 0.16, |c| c.say(&more, mid(SMALL.size(120)), r(a.x, a.y + 246.0, a.w, 18.0), t.dim));
        let b = r(a.mid().0 - 80.0, a.bottom() - 47.0, 160.0, 32.0);
        c.after(went, 0.22, |c| match end {
            true => self.pill(c, key("end", 0), b, t!("Закончить", "Finish"), None),
            false => self.pill(c, key("start", 1), b, t!("Начать", "Start"), Some(tone)),
        });
    }

    /// Заметка на малой карточке листается щелчком по стрелке.
    pub(super) fn leaf(&mut self, c: &mut Pen, a: R, n: usize) {
        let t = c.t;
        self.ui.hit(a, key("next", n), Hit::Push);
        let hot = self.ui.warm(key("next", n));
        c.p.fill(a, a.h / 2.0, fade(t.hot, hot));
        c.icon(NEXT, a.mid(), 15.0, t.dim, 2.3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let t = Moment { year: 2026, month: 12, day: 25, hour: 14, min: 5, ..Default::default() };
        assert_eq!(day(&t), ("Пятница".into(), "25 декабря".into()));
        assert_eq!(feast(&t), Some(("Новый год", "через 7 дней".into())));
        assert_eq!(feast(&Moment { day: 31, ..t }).map(|f| f.1), Some("завтра".into()));
        assert_eq!(feast(&Moment { year: 2027, month: 1, day: 1, ..t }).map(|f| f.1), Some("сегодня".into()));
        assert_eq!(feast(&Moment { day: 30, ..t }).map(|f| f.1), Some("через 2 дня".into()));
        assert_eq!(title("май"), "Май");
        assert_eq!(title(""), "");
    }
}
