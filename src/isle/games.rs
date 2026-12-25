//! Страница «История игр»: сколько играли по дням и во что. Собирает её `src/played.rs`, и только пока человек её включил.
//! Прочитанное держим в памяти, пока страница открыта.
use super::after::long;
use super::chart::{self, days, even, Bar, Chart, Sheet};
use super::ui::{Key, Part};
use super::*;
use crate::paint::R;
use crate::lang::L;
use crate::played::{self, Day, Game};

const SPANS: [L; 3] = [L("7 дней", "7 days"), L("30 дней", "30 days"), L("Год", "Year")];
/// С чего начинаются имена картинок этой страницы.
const PIC: &str = "play:";

#[derive(Clone, PartialEq, Debug)]
struct Row {
    path: String,
    name: String,
    secs: f64,
    times: u32,
    last: i32,
    hot: u32,
}

/// Всё, что показываем за выбранный срок.
#[derive(Clone, Default, PartialEq, Debug)]
struct Sums {
    total: f64,
    /// В среднем за день: с первой записи, а не с начала срока, если собирать начали позже.
    even: f64,
    bars: Vec<Bar>,
    rows: Vec<Row>,
}

fn sums(all: &[Game], span: usize, today: i32) -> Sums {
    let now = Moment::from(today);
    // начало каждого столбика; последний тянется до сегодня
    let starts: Vec<(i32, String)> = match span {
        2 => (0..12).rev().map(|n| now.moon(-n)).map(|(d, name)| (d, name.to_string())).collect(),
        n => days(today, if n == 0 { 7 } else { 30 }),
    };
    let from = starts[0].0;
    let mut bars: Vec<Bar> = starts.iter().map(|s| Bar { name: s.1.clone(), secs: 0.0 }).collect();
    let mut rows = Vec::new();
    for g in all {
        // время на часах могли перевести назад: дни из будущего не показываем
        let days: Vec<&Day> = g.days.iter().filter(|d| d.day >= from && d.day <= today).collect();
        for d in &days {
            let n = starts.iter().rposition(|s| s.0 <= d.day).unwrap_or(0);
            bars[n].secs += d.secs;
        }
        if let Some(last) = days.iter().map(|d| d.day).max() {
            rows.push(Row { path: g.path.clone(), name: g.name.clone(), secs: days.iter().map(|d| d.secs).sum(), times: days.iter().map(|d| d.times).sum::<u32>().max(1), last, hot: days.iter().map(|d| d.hot).max().unwrap_or(0) });
        }
    }
    rows.sort_by(|a, b| b.secs.total_cmp(&a.secs));
    let total = rows.iter().map(|r| r.secs).sum::<f64>();
    let first = all.iter().flat_map(|g| &g.days).map(|d| d.day).min().unwrap_or(today).max(from);
    Sums { total, even: total / (today - first + 1).max(1) as f64, bars, rows }
}

/// «1 раз», «3 раза», «12 раз».
fn times(n: u32) -> String {
    format!("{n} {}", if matches!(n % 10, 2..=4) && !matches!(n % 100, 12..=14) { t!("раза", "times") } else { t!("раз", "times") })
}

fn when(day: i32, today: i32) -> String {
    match today - day {
        0 => t!("сегодня", "today").into(),
        1 => t!("вчера", "yesterday").into(),
        _ => Moment::from(day).plain(),
    }
}

pub struct Games {
    all: Vec<Game>,
    sums: Sums,
    today: i32,
    chart: Chart,
}

impl Default for Games {
    fn default() -> Games {
        Games { all: Vec::new(), sums: Sums::default(), today: 0, chart: Chart::new(1) }
    }
}

impl Isle {
    fn games_key(name: &'static str, n: usize) -> Key {
        Key(Part::Games, name, n)
    }

    pub(super) fn games_on(&self) -> bool {
        self.flag("games", false)
    }

    /// Страницу открывают: читаем файл.
    pub(super) fn games_open(&mut self) {
        self.games.all = played::read();
        self.games.chart.roll.home();
        self.games_sum();
        self.chart_icons("played", PIC, sums(&self.games.all, 2, self.games.today).rows.into_iter().map(|r| r.path));
    }

    fn games_sum(&mut self) {
        let today = self.time().number();
        let g = &mut self.games;
        (g.sums, g.today) = (sums(&g.all, g.chart.span, today), today);
        g.chart.fresh(self.now, g.sums.rows.len());
    }

    pub(super) fn games_scene(&mut self) {
        self.chart_scene(Tab::Games, Part::Games, !self.games.all.is_empty());
    }

    pub(super) fn games_due(&mut self, n: u8) {
        if n == chart::GONE {
            self.games = Games { chart: Chart::new(self.games.chart.span), ..Default::default() };
            self.pics.keep(|k| !k.starts_with(PIC));
        }
        self.live = true;
    }

    pub(super) fn games_step(&mut self, dt: f32) -> bool {
        self.scene == Open && self.tab == Tab::Games && self.games.chart.step(self.now, dt, self.still, !self.games.all.is_empty())
    }

    pub(super) fn games_scroll(&mut self, d: f32) {
        self.games.chart.turn(d);
    }

    pub(super) fn games_click(&mut self, k: Key) {
        match k.1 {
            "open" => self.show(Tab::Games),
            "on" => {
                let on = !self.games_on();
                self.store("games", json!(on));
                played::turn(on);
            }
            "span" if self.games.chart.pick(k.2) => self.games_sum(),
            "wipe" => {
                let mut c = self.games.chart;
                let sure = self.chart_wipe(Part::Games, &mut c);
                self.games.chart = c;
                if sure {
                    played::wipe();
                    self.games.all.clear();
                    self.games_sum();
                    self.pics.keep(|k| !k.starts_with(PIC));
                    self.go();
                }
            }
            _ => {}
        }
    }

    pub(super) fn games_tall(&self) -> f32 {
        chart::height((!self.games.all.is_empty()).then_some(self.games.sums.rows.len()))
    }

    pub(super) fn games_page(&mut self, p: &mut Paint, a: R) {
        let (on, empty) = (self.games_on(), self.games.all.is_empty());
        let text = if on {
            [t!("Пока пусто. Считаются игры на весь экран, от пяти минут.", "Empty for now. Full-screen games count, from five minutes."), t!("История остаётся на этом компьютере.", "The history stays on this computer.")]
        } else {
            [t!("Время по дням и по играм, за неделю, месяц и год.", "Time by day and by game, for a week, a month and a year."), t!("Пока выключено, ничего не считает и места не занимает.", "While it’s off, it counts nothing and takes no space.")]
        };
        self.chart_head(p, a, Isle::games_key("on", 0), t!("Запоминать, во что и сколько играли", "Remember what I played and how long"), on, empty.then_some(text));
        if empty {
            return;
        }
        let (s, c, today) = (std::mem::take(&mut self.games.sums), self.games.chart, self.games.today);
        let row = |n: usize| {
            let r = &s.rows[n];
            let hot = if r.hot > 0 { f!(", до {}°", ", up to {}°", r.hot) } else { String::new() };
            chart::Row { path: &r.path, name: &r.name, secs: r.secs, about: format!("{}, {}{hot}", times(r.times), when(r.last, today)) }
        };
        self.chart_page(p, a, &c, &Sheet {
            part: Part::Games,
            pic: PIC,
            spans: SPANS.map(L::t),
            total: s.total,
            none: t!("Не играли", "No games"),
            bars: &s.bars,
            now: s.bars.len().saturating_sub(1),
            said: |secs| if secs < 60.0 { t!("не играли", "no games").into() } else { long(secs as f32) },
            note: if s.total < 60.0 { t!("За этот срок записей нет", "No records for this period").into() } else { f!("В среднем {} в день", "{} a day on average", even(s.even)) },
            many: s.rows.len(),
            row: &row,
            wipe: t!("Стереть историю", "Erase the history"),
        });
        self.games.sums = s;
    }

    #[cfg(debug_assertions)]
    pub(super) fn games_report(&self) -> Value {
        let s = &self.games.sums;
        json!({"on": self.games_on(), "all": self.games.all.len(), "span": SPANS[self.games.chart.span].t(), "total": long(s.total as f32), "even": even(s.even), "scroll": self.games.chart.roll.x(),
            "bars": s.bars.iter().map(|b| json!([b.name, b.secs])).collect::<Vec<_>>(), "rows": s.rows.iter().map(|r| json!([r.name, long(r.secs as f32), times(r.times), when(r.last, self.games.today), r.hot, self.pics.has(&format!("{PIC}{}", r.path))])).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    fn game(name: &str, days: &[(i32, f64, u32, u32)]) -> Game {
        Game { path: format!("D:\\{name}.exe"), name: name.into(), days: days.iter().map(|d| Day { day: d.0, secs: d.1, times: d.2, hot: d.3 }).collect() }
    }

    #[test]
    fn counting() {
        let today = Moment { year: 2026, month: 12, day: 25, ..Default::default() }.number();
        let all = [game("А", &[(today, 3600.0, 1, 71), (today - 3, 1800.0, 2, 78)]), game("Б", &[(today - 29, 7200.0, 3, 0), (today + 5, 9000.0, 1, 0)]), game("В", &[(today - 60, 600.0, 1, 0)])];
        let week = sums(&all, 0, today);
        assert_eq!((week.bars.len(), week.rows.len(), week.total), (7, 1, 5400.0));
        assert_eq!((week.bars[6].name.as_str(), week.bars[6].secs, week.bars[3].name.as_str(), week.bars[3].secs), ("Сегодня", 3600.0, "22 декабря", 1800.0));
        assert_eq!((week.rows[0].times, week.rows[0].hot, week.rows[0].last), (3, 78, today));
        let month = sums(&all, 1, today);
        assert_eq!((month.bars.len(), month.bars[0].secs, month.rows[0].name.as_str(), month.total), (30, 7200.0, "Б", 12600.0), "день из будущего не считаем");
        assert_eq!(month.even, 420.0);
        let year = sums(&all, 2, today);
        assert_eq!((year.bars.len(), year.bars[11].name.as_str(), year.bars[11].secs, year.bars[10].secs, year.bars[9].secs), (12, "Декабрь", 5400.0, 7200.0, 600.0));
        assert_eq!(sums(&[], 1, today).rows, vec![]);
        // собирать начали вчера: среднее за два дня, а не за тридцать
        assert_eq!(sums(&[game("А", &[(today - 1, 7200.0, 1, 0)])], 1, today).even, 3600.0);
    }

    #[test]
    fn words() {
        assert_eq!([1, 2, 5, 11, 12, 21, 24, 111].map(times), ["1 раз", "2 раза", "5 раз", "11 раз", "12 раз", "21 раз", "24 раза", "111 раз"]);
        assert_eq!([0, 1].map(|n| when(100 - n, 100)), ["сегодня", "вчера"]);
        assert_eq!(even(20.0), "меньше минуты");
    }

    #[test]
    fn page() {
        let mut i = isle(json!({}));
        i.show(Tab::Games);
        assert!(!i.games_on() && i.games.all.is_empty() && i.games_tall() == 80.0 && i.from == Tab::Settings);
        i.games_click(Isle::games_key("on", 0));
        assert_eq!(i.pref("games"), &json!(true));
        played::turn(false);
        let today = i.time().number();
        i.games.all = (0..9).map(|n| game(&format!("Игра {n}"), &[(today - n, 600.0 * (n + 1) as f64, 1, 0)])).collect();
        i.games_sum();
        i.go();
        assert!(i.tall.to <= 292.0, "{}", i.tall.to);
        assert_eq!((i.games_tall(), i.games.sums.rows.len()), (130.0 + chart::VIEW, 9));
        i.games_click(Isle::games_key("span", 0));
        assert_eq!((i.games.chart.span, i.games.sums.rows.len()), (0, 7));
        // стирает только второе нажатие, и только пока спрашивает
        i.games_click(Isle::games_key("wipe", 0));
        assert_eq!(i.games.all.len(), 9);
        i.now += chart::SURE + 1.0;
        i.games_click(Isle::games_key("wipe", 0));
        assert_eq!(i.games.all.len(), 9);
        i.games_click(Isle::games_key("wipe", 0));
        assert!(i.games.all.is_empty() && i.games_tall() == 80.0);
        assert_eq!(i.pref("games"), &json!(true), "стёрли прошлое, а считать не бросили");
        // ушли со страницы: прочитанное в памяти не остаётся
        i.games.all = vec![game("А", &[(today, 600.0, 1, 0)])];
        i.show(Tab::Home);
        i.show(Tab::Games);
        i.games.all = vec![game("А", &[(today, 600.0, 1, 0)])];
        i.show(Tab::Home);
        assert_eq!(i.games.all.len(), 1);
        i.now += 2.0;
        i.overdue();
        assert!(i.games.all.is_empty());
    }
}
