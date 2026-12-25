//! Страница «Экранное время»: сколько часов в день и на какие программы. Считает `src/hours.rs`, и только пока человек
//! это включил. Прочитанное держим в памяти, пока страница открыта.
use super::chart::{self, days, even, Bar, Chart, Sheet};
use super::ui::{Key, Part};
use super::*;
use crate::hours::{self as clock, Store};
use crate::lang::L;
use crate::paint::R;

const SPANS: [L; 3] = [L("Сегодня", "Today"), L("7 дней", "7 days"), L("30 дней", "30 days")];
/// С чего начинаются имена картинок этой страницы.
const PIC: &str = "hour:";

#[derive(Clone, PartialEq, Debug)]
struct Row {
    path: String,
    name: String,
    secs: f64,
}

/// Всё, что показываем за выбранный срок.
#[derive(Clone, Default, PartialEq, Debug)]
struct Sums {
    total: f64,
    note: String,
    bars: Vec<Bar>,
    /// Который из столбиков идёт сейчас.
    now: usize,
    rows: Vec<Row>,
}

/// Сколько вышло за дни от `from` до `to` и сколько в среднем за день, считая с первой записи.
fn span(all: &Store, from: i32, to: i32) -> (f64, f64) {
    let days = || all.apps.iter().flat_map(|a| &a.days);
    let total: f64 = days().filter(|d| (from..=to).contains(&d.0)).map(|d| d.1).sum();
    let first = days().map(|d| d.0).min().unwrap_or(to).max(from);
    (total, total / (to - first + 1).max(1) as f64)
}

fn sums(all: &Store, n: usize, today: i32, hour: i32) -> Sums {
    let many = [1, 7, 30][n.min(2)];
    // время на часах могли перевести назад: дни из будущего не показываем
    let of = |d: &&(i32, f64)| d.0 > today - many && d.0 <= today;
    let mut rows: Vec<Row> = all.apps.iter().map(|a| Row { path: a.path.clone(), name: a.name.clone(), secs: a.days.iter().filter(of).map(|d| d.1).sum() }).collect();
    let (total, usual) = span(all, today - many + 1, today);
    // мелькнувшее на несколько секунд в итог входит, а в списке только мешает
    rows.retain(|r| r.secs >= 60.0);
    rows.sort_by(|a, b| b.secs.total_cmp(&a.secs));
    let bars: Vec<Bar> = if many == 1 {
        let hours = if all.day == today { all.hours } else { [0.0; 24] };
        hours.iter().enumerate().map(|(n, s)| Bar { name: f!("С {n} до {}", "{n}:00 to {}:00", n + 1), secs: *s }).collect()
    } else {
        days(today, many).into_iter().map(|(day, name)| Bar { name, secs: span(all, day, day).0 }).collect()
    };
    // сегодняшний день ещё идёт, поэтому рядом с ним обычный за прошлую неделю
    let past = span(all, today - 7, today - 1);
    let note = match many {
        1 if past.0 < 60.0 => t!("Первый день записей", "The first day of records").into(),
        1 => f!("Обычно {} в день", "Usually {} a day", even(past.1)),
        _ => f!("В среднем {} в день", "{} a day on average", even(usual)),
    };
    Sums { total, note, now: if many == 1 { hour.clamp(0, 23) as usize } else { bars.len() - 1 }, bars, rows }
}

/// Какая это часть всего времени.
fn share(secs: f64, total: f64) -> String {
    let k = (secs / total.max(1.0) * 100.0).round();
    if k < 1.0 { t!("меньше 1 % времени", "less than 1% of the time").into() } else { f!("{k} % времени", "{k}% of the time") }
}

pub struct Hours {
    all: Store,
    sums: Sums,
    chart: Chart,
}

impl Default for Hours {
    fn default() -> Hours {
        Hours { all: Store::default(), sums: Sums::default(), chart: Chart::new(0) }
    }
}

impl Isle {
    pub(super) fn hours_on(&self) -> bool {
        self.flag("hours", false)
    }

    /// Пока не набралось и минуты, показывать нечего.
    fn hours_full(&self) -> bool {
        self.hours.all.apps.iter().flat_map(|a| &a.days).map(|d| d.1).sum::<f64>() >= 60.0
    }

    /// Страницу открывают: читаем файл.
    pub(super) fn hours_open(&mut self) {
        self.hours.all = clock::read();
        self.hours.chart.roll.home();
        self.hours_sum();
        let t = self.time();
        self.chart_icons("hours icons", PIC, sums(&self.hours.all, 2, t.number(), t.hour).rows.into_iter().map(|r| r.path));
    }

    fn hours_sum(&mut self) {
        let t = self.time();
        let h = &mut self.hours;
        h.sums = sums(&h.all, h.chart.span, t.number(), t.hour);
        h.chart.fresh(self.now, h.sums.rows.len());
    }

    pub(super) fn hours_scene(&mut self) {
        self.chart_scene(Tab::Hours, Part::Hours, !self.hours.all.apps.is_empty());
    }

    pub(super) fn hours_due(&mut self, n: u8) {
        if n == chart::GONE {
            self.hours = Hours { chart: Chart::new(self.hours.chart.span), ..Default::default() };
            self.pics.keep(|k| !k.starts_with(PIC));
        }
        self.live = true;
    }

    pub(super) fn hours_step(&mut self, dt: f32) -> bool {
        self.scene == Open && self.tab == Tab::Hours && self.hours.chart.step(self.now, dt, self.still, self.hours_full())
    }

    pub(super) fn hours_scroll(&mut self, d: f32) {
        self.hours.chart.turn(d);
    }

    pub(super) fn hours_click(&mut self, k: Key) {
        match k.1 {
            // служба узнаёт из той же просьбы, которой пишется настройка
            "on" => self.store("hours", json!(!self.hours_on())),
            "span" if self.hours.chart.pick(k.2) => {
                self.hours_sum();
                // за месяц программ больше, чем за день: страница подрастает
                self.go();
            }
            "wipe" => {
                let mut c = self.hours.chart;
                let sure = self.chart_wipe(Part::Hours, &mut c);
                self.hours.chart = c;
                if sure {
                    clock::wipe();
                    self.hours.all = Store::default();
                    self.hours_sum();
                    self.pics.keep(|k| !k.starts_with(PIC));
                    self.go();
                }
            }
            _ => {}
        }
    }

    pub(super) fn hours_tall(&self) -> f32 {
        chart::height(self.hours_full().then_some(self.hours.sums.rows.len()))
    }

    pub(super) fn hours_page(&mut self, p: &mut Paint, a: R) {
        let (on, full) = (self.hours_on(), self.hours_full());
        let text = if on {
            [t!("Пока пусто, загляните через пару минут.", "Empty for now, look again in a couple of minutes."), t!("Сайты и названия окон не записываются.", "Websites and window titles are not recorded.")]
        } else {
            [t!("Время по программам за день, неделю и месяц.", "Time by app for a day, a week and a month."), t!("Пока выключено, ничего не считает и места не занимает.", "While it’s off, it counts nothing and takes no space.")]
        };
        self.chart_head(p, a, Key(Part::Hours, "on", 0), t!("Считать время за компьютером", "Count time at the computer"), on, (!full).then_some(text));
        if !full {
            return;
        }
        let (s, c) = (std::mem::take(&mut self.hours.sums), self.hours.chart);
        let row = |n: usize| chart::Row { path: &s.rows[n].path, name: &s.rows[n].name, secs: s.rows[n].secs, about: share(s.rows[n].secs, s.total) };
        self.chart_page(p, a, &c, &Sheet {
            part: Part::Hours,
            pic: PIC,
            spans: SPANS.map(L::t),
            total: s.total,
            none: t!("Меньше минуты", "Less than a minute"),
            bars: &s.bars,
            now: s.now,
            said: |secs| if secs < 1.0 { t!("без компьютера", "away from the computer").into() } else { even(secs) },
            note: s.note.clone(),
            many: s.rows.len(),
            row: &row,
            wipe: t!("Стереть записи", "Erase the records"),
        });
        self.hours.sums = s;
    }

    #[cfg(debug_assertions)]
    pub(super) fn hours_report(&self) -> Value {
        let s = &self.hours.sums;
        json!({"on": self.hours_on(), "all": self.hours.all.apps.len(), "span": SPANS[self.hours.chart.span].t(), "total": super::after::long(s.total as f32), "note": s.note, "now": s.now, "scroll": self.hours.chart.roll.x(),
            "bars": s.bars.iter().map(|b| json!([b.name, b.secs])).collect::<Vec<_>>(), "rows": s.rows.iter().map(|r| json!([r.name, super::after::long(r.secs as f32), share(r.secs, s.total), self.pics.has(&format!("{PIC}{}", r.path))])).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;
    use crate::hours::App;

    fn app(name: &str, days: &[(i32, f64)]) -> App {
        App { path: format!("D:\\{name}.exe"), name: name.into(), days: days.to_vec() }
    }

    #[test]
    fn counting() {
        let today = Moment { year: 2026, month: 12, day: 25, ..Default::default() }.number();
        let mut all = Store { day: today, apps: vec![app("А", &[(today, 3600.0), (today - 3, 1800.0)]), app("Б", &[(today, 1200.0), (today - 29, 7200.0), (today + 5, 9000.0)]), app("В", &[(today, 20.0)])], ..Default::default() };
        (all.hours[9], all.hours[14]) = (3600.0, 1220.0);
        let day = sums(&all, 0, today, 14);
        assert_eq!((day.bars.len(), day.now, day.rows.len(), day.total), (24, 14, 2, 4820.0), "мелькнувшее в итоге есть, в списке нет");
        assert_eq!((day.bars[14].name.as_str(), day.bars[14].secs, day.note.as_str()), ("С 14 до 15", 1220.0, "Обычно 4 мин в день"));
        let week = sums(&all, 1, today, 14);
        assert_eq!((week.bars.len(), week.now, week.total, week.bars[6].name.as_str(), week.bars[6].secs, week.bars[3].secs), (7, 6, 6620.0, "Сегодня", 4820.0, 1800.0));
        let month = sums(&all, 2, today, 14);
        assert_eq!((month.bars.len(), month.bars[0].secs, month.rows[0].name.as_str(), month.total), (30, 7200.0, "Б", 13820.0), "день из будущего не считаем");
        // столбики по часам остались от вчерашнего дня
        all.day = today - 1;
        assert!(sums(&all, 0, today, 0).bars.iter().all(|b| b.secs == 0.0));
        // считать начали вчера: среднее за два дня
        let new = Store { apps: vec![app("А", &[(today - 1, 7200.0), (today, 3600.0)])], ..Default::default() };
        assert_eq!((sums(&new, 2, today, 1).note, sums(&new, 0, today, 1).note), ("В среднем 1 ч 30 мин в день".into(), "Обычно 2 ч в день".into()));
        assert_eq!(sums(&Store::default(), 0, today, 1).note, "Первый день записей");
    }

    #[test]
    fn shares() {
        assert_eq!([(50.0, 100.0), (0.4, 100.0), (100.0, 100.0), (0.0, 0.0)].map(|(a, b)| share(a, b)), ["50 % времени", "меньше 1 % времени", "100 % времени", "меньше 1 % времени"]);
    }

    #[test]
    fn page() {
        let mut i = isle(json!({}));
        i.show(Tab::Hours);
        assert!(!i.hours_on() && !i.hours_full() && i.hours_tall() == 80.0 && i.from == Tab::Settings);
        i.hours_click(Key(Part::Hours, "on", 0));
        assert_eq!(i.pref("hours"), &json!(true));
        let today = i.time().number();
        let all = Store { day: today, apps: (0..9).map(|n| app(&format!("П{n}"), &[(today - n, 600.0 * (n + 1) as f64)])).collect(), ..Default::default() };
        i.hours.all = all.clone();
        i.hours_sum();
        i.go();
        assert_eq!((i.hours.sums.rows.len(), i.hours_tall()), (1, 200.0));
        i.hours_click(Key(Part::Hours, "span", 2));
        assert!(i.hours.sums.rows.len() == 9 && i.tall.to <= 292.0, "{}", i.tall.to);
        // стирает только второе нажатие, и только пока спрашивает
        i.hours_click(Key(Part::Hours, "wipe", 0));
        i.now += chart::SURE + 1.0;
        i.hours_click(Key(Part::Hours, "wipe", 0));
        assert_eq!(i.hours.all.apps.len(), 9);
        i.hours_click(Key(Part::Hours, "wipe", 0));
        assert!(!i.hours_full() && i.hours_tall() == 80.0);
        assert_eq!(i.pref("hours"), &json!(true), "стёрли прошлое, а считать не бросили");
        // ушли со страницы: прочитанное в памяти не остаётся
        i.hours.all = all;
        i.show(Tab::Home);
        assert_eq!(i.hours.all.apps.len(), 9);
        i.now += 2.0;
        i.overdue();
        assert!(i.hours.all.apps.is_empty());
    }
}
