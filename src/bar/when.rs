//! Время и даты по-русски: часы панели и месяц в календаре.
use windows::Win32::System::SystemInformation::GetLocalTime;
use crate::lang::L;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Moment {
    pub year: i32,
    /// 1…12.
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub min: i32,
    pub sec: i32,
    pub ms: i32,
}

#[cfg(test)]
thread_local! {
    static TEST_TIME: std::cell::Cell<Option<Moment>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) struct TestTime(Option<Moment>, std::marker::PhantomData<std::rc::Rc<()>>);

#[cfg(test)]
impl Drop for TestTime {
    fn drop(&mut self) { TEST_TIME.with(|time| time.set(self.0)); }
}

#[cfg(test)]
pub(super) fn test_clock(at: Moment) -> TestTime {
    TestTime(TEST_TIME.with(|time| time.replace(Some(at))), std::marker::PhantomData)
}

const MONTHS: [L; 12] = [L("Январь", "January"), L("Февраль", "February"), L("Март", "March"), L("Апрель", "April"), L("Май", "May"), L("Июнь", "June"), L("Июль", "July"), L("Август", "August"), L("Сентябрь", "September"), L("Октябрь", "October"), L("Ноябрь", "November"), L("Декабрь", "December")];
const OF: [L; 12] = [L("января", "January"), L("февраля", "February"), L("марта", "March"), L("апреля", "April"), L("мая", "May"), L("июня", "June"), L("июля", "July"), L("августа", "August"), L("сентября", "September"), L("октября", "October"), L("ноября", "November"), L("декабря", "December")];
const SHORT: [L; 12] = [L("янв", "Jan"), L("февр", "Feb"), L("мар", "Mar"), L("апр", "Apr"), L("мая", "May"), L("июн", "Jun"), L("июл", "Jul"), L("авг", "Aug"), L("сент", "Sep"), L("окт", "Oct"), L("нояб", "Nov"), L("дек", "Dec")];
const WEEK: [L; 7] = [L("понедельник", "Monday"), L("вторник", "Tuesday"), L("среда", "Wednesday"), L("четверг", "Thursday"), L("пятница", "Friday"), L("суббота", "Saturday"), L("воскресенье", "Sunday")];

const WEEKDAY: [L; 7] = [L("пн", "Mon"), L("вт", "Tue"), L("ср", "Wed"), L("чт", "Thu"), L("пт", "Fri"), L("сб", "Sat"), L("вс", "Sun")];

/// Сколько дней от 1.1.1970.
fn days(y: i32, m: i32, d: i32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, m) = (y.div_euclid(400), (m + 9) % 12);
    let of = y.rem_euclid(400);
    era * 146097 + of * 365 + of / 4 - of / 100 + (153 * m + 2) / 5 + d - 1 - 719468
}

/// День недели, 0 это понедельник.
pub fn week(day: i32) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// Сколько дней в месяце.
fn long(y: i32, m: i32) -> i32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days(ny, nm, 1) - days(y, m, 1)
}

/// День в сетке месяца.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    pub day: i32,
    /// Номер дня от 1.1.1970.
    pub n: i32,
    /// Соседний месяц.
    pub off: bool,
    /// Суббота или воскресенье. Праздники и переносы знает `days.rs`.
    pub free: bool,
    pub today: bool,
}

impl Moment {
    pub fn now() -> Moment {
        #[cfg(test)]
        if let Some(at) = TEST_TIME.with(|time| time.get()) { return at; }
        let t = unsafe { GetLocalTime() };
        Moment { year: t.wYear as i32, month: t.wMonth as i32, day: t.wDay as i32, hour: t.wHour as i32, min: t.wMinute as i32, sec: t.wSecond as i32, ms: t.wMilliseconds as i32 }
    }
    #[cfg(test)]
    pub(super) fn advance(self, elapsed: std::time::Duration) -> Moment {
        let ms = (self.hour * 3_600_000 + self.min * 60_000 + self.sec * 1000 + self.ms) as u128 + elapsed.as_millis();
        let day = i32::try_from(ms / 86_400_000).expect("bounded test duration");
        let mut at = Moment::from(self.number() + day);
        let ms = (ms % 86_400_000) as i32;
        at.hour = ms / 3_600_000;
        at.min = ms / 60_000 % 60;
        at.sec = ms / 1000 % 60;
        at.ms = ms % 1000;
        at
    }
    /// 2026-12-24T01:38:00
    #[cfg(any(debug_assertions, test))]
    pub fn of(t: &str) -> Option<Moment> {
        let n: Vec<i32> = t.split(['-', 'T', ':']).filter_map(|p| p.parse().ok()).collect();
        (n.len() == 6).then(|| Moment { year: n[0], month: n[1], day: n[2], hour: n[3], min: n[4], sec: n[5], ms: 0 })
    }
    /// Номер дня от 1.1.1970.
    pub fn number(&self) -> i32 {
        days(self.year, self.month, self.day)
    }
    /// Полночь дня с таким номером.
    pub fn from(day: i32) -> Moment {
        // счёт идёт с марта: февраль со своим лишним днём оказывается последним
        let z = day + 719468;
        let (era, of) = (z.div_euclid(146097), z.rem_euclid(146097));
        let y = (of - of / 1460 + of / 36524 - of / 146096) / 365;
        let left = of - (365 * y + y / 4 - y / 100);
        let m = (5 * left + 2) / 153;
        let month = if m < 10 { m + 3 } else { m - 9 };
        Moment { year: y + era * 400 + (month <= 2) as i32, month, day: left - (153 * m + 2) / 5 + 1, ..Default::default() }
    }
    /// 24 декабря
    pub fn plain(&self) -> String {
        format!("{} {}", self.day, OF[self.month as usize - 1])
    }
    /// Месяц через `by` месяцев: номер его первого дня и название.
    pub fn moon(&self, by: i32) -> (i32, &'static str) {
        let (y, m) = self.turned(by);
        (days(y, m, 1), MONTHS[m as usize - 1].t())
    }
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.min)
    }
    pub fn full(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.min, self.sec)
    }
    /// 24 дек
    pub fn short(&self) -> String {
        format!("{} {}", self.day, SHORT[self.month as usize - 1])
    }
    /// чт, 24 дек
    pub fn brief(&self) -> String {
        format!("{}, {}", WEEKDAY[week(days(self.year, self.month, self.day))], self.short())
    }
    /// четверг, 24 декабря
    pub fn long(&self) -> String {
        format!("{}, {} {}", WEEK[week(days(self.year, self.month, self.day))], self.day, OF[self.month as usize - 1])
    }
    /// чт, 24 декабря
    pub fn middle(&self) -> String {
        format!("{}, {}", WEEKDAY[week(self.number())], self.plain())
    }
    /// Год и месяц через `by` месяцев.
    fn turned(&self, by: i32) -> (i32, i32) {
        let n = self.year * 12 + self.month - 1 + by;
        (n.div_euclid(12), n.rem_euclid(12) + 1)
    }
    pub fn title(&self, by: i32) -> String {
        let (y, m) = self.turned(by);
        format!("{} {y}", MONTHS[m as usize - 1])
    }
    /// Шесть недель с понедельника.
    pub fn grid(&self, by: i32) -> [Cell; 42] {
        let (y, m) = self.turned(by);
        let (first, many) = (days(y, m, 1), long(y, m));
        let (lead, today) = (week(first) as i32, days(self.year, self.month, self.day));
        let (py, pm) = self.turned(by - 1);
        let before = long(py, pm);
        std::array::from_fn(|n| {
            let n = n as i32 - lead;
            let day = if n < 0 { before + n + 1 } else if n >= many { n - many + 1 } else { n + 1 };
            Cell { day, n: first + n, off: n < 0 || n >= many, free: week(first + n) > 4, today: first + n == today }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clock_advances_across_minute_and_year() {
        let mut at = Moment::of("2026-12-31T23:59:59").unwrap();
        at.ms = 750;
        let next = at.advance(std::time::Duration::from_millis(500));
        assert_eq!((next.year, next.month, next.day, next.hour, next.min, next.sec, next.ms), (2027, 1, 1, 0, 0, 0, 250));
        let mut at = Moment::of("2026-12-25T14:05:59").unwrap();
        at.ms = 900;
        let next = at.advance(std::time::Duration::from_millis(200));
        assert_eq!((next.hour, next.min, next.sec, next.ms), (14, 6, 0, 100));
    }

    #[test]
    fn nested_test_clocks_restore_without_changing_other_tests() {
        let first = Moment::of("2026-12-25T14:05:56").unwrap();
        let second = first.advance(std::time::Duration::from_secs(5));
        let _outer = test_clock(first);
        assert_eq!(Moment::now(), first);
        {
            let _inner = test_clock(second);
            assert_eq!(Moment::now(), second);
        }
        assert_eq!(Moment::now(), first);
    }

    #[test]
    fn dates() {
        let t = Moment { year: 2026, month: 12, day: 24, hour: 1, min: 38, ..Default::default() };
        assert_eq!((t.clock(), t.full(), t.short(), t.long()), ("01:38".into(), "01:38:00".into(), "24 дек".into(), "четверг, 24 декабря".into()));
        assert_eq!((t.title(0), t.title(1), t.title(-12)), ("Декабрь 2026".into(), "Январь 2027".into(), "Декабрь 2025".into()));
        // 1 декабря 2026 это вторник: перед ним понедельник 30 ноября
        let g = t.grid(0);
        assert_eq!((g[0].day, g[0].off, g[1].day, g[1].off), (30, true, 1, false));
        assert_eq!(g.iter().position(|c| c.today), Some(24));
        assert!(g[5].free && g[6].free && !g[7].free);
        // февраль 2028 високосный, 1 февраля вторник
        let g = t.grid(14);
        assert_eq!((g[1].day, g[29].day, g[29].off, g[30].day, g[30].off), (1, 29, false, 1, true));
        // номер дня и обратно, вместе с концом века и високосным февралём
        for (y, m, d) in [(2026, 12, 24), (2028, 2, 29), (2028, 3, 1), (2000, 1, 1), (1970, 1, 1), (2100, 2, 28)] {
            let at = Moment { year: y, month: m, day: d, ..Default::default() };
            assert_eq!(Moment::from(at.number()), at);
        }
        assert_eq!((t.plain(), t.moon(0), t.moon(-11).1), ("24 декабря".into(), (t.number() - 23, "Декабрь"), "Январь"));
        // месяц, который начинается с воскресенья: ноябрь 2026
        assert_eq!(t.grid(-1)[6], Cell { day: 1, n: t.number() - 53, off: false, free: true, today: false });
    }
}
