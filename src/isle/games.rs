//! Страница «История игр»: сколько играли по дням и во что. Собирает её `src/played.rs`, и только пока человек её включил.
//! Прочитанное держим в памяти, пока страница открыта.
use super::after::long;
use super::pops::lines;
use super::ui::{fade, say, Key, Kind, Part, Roller, Skin, PLAIN};
use super::*;
use crate::paint::{mix, r, R, S, TEXT};
use crate::played::{self, Day, Game};

const BIG: S = TEXT.size(210).bold().show();
const SMALL: S = TEXT.size(110);
const SPANS: [&str; 3] = ["7 дней", "30 дней", "Год"];
/// Высота столбиков, строки с игрой и видимой части списка.
const CHART: f32 = 42.0;
const ROW: f32 = 38.0;
const VIEW: f32 = 108.0;
/// Столько ждём второго нажатия на «Стереть».
const SURE: f64 = 4.0;
/// Номера дел: «Стереть» больше не спрашивает, страница уехала.
const ASKED: u8 = 0;
const GONE: u8 = 1;
/// Имя картинок этой страницы.
const PIC: &str = "play:";

/// Столбик: подпись и сколько секунд играли.
#[derive(Clone, PartialEq, Debug)]
struct Bar {
    name: String,
    secs: f64,
}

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
        n => (0..if n == 0 { 7 } else { 30 }).rev().map(|n| (today - n, if n == 0 { "Сегодня".into() } else { Moment::from(today - n).plain() })).collect(),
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
    format!("{n} {}", if matches!(n % 10, 2..=4) && !matches!(n % 100, 12..=14) { "раза" } else { "раз" })
}

fn when(day: i32, today: i32) -> String {
    match today - day {
        0 => "сегодня".into(),
        1 => "вчера".into(),
        _ => Moment::from(day).plain(),
    }
}

/// Меньше минуты в день бывает, когда играли один раз и давно.
fn even(secs: f64) -> String {
    if secs < 60.0 { "меньше минуты".into() } else { long(secs as f32) }
}

/// Высота списка из `n` игр вместе с кнопкой под ним.
fn tall(n: usize) -> f32 {
    n as f32 * ROW + 32.0
}

pub struct Games {
    all: Vec<Game>,
    sums: Sums,
    span: usize,
    today: i32,
    /// Когда столбики начали расти.
    since: f64,
    roll: Roller,
    /// До какого времени «Стереть» ждёт второго нажатия.
    sure: f64,
}

impl Default for Games {
    fn default() -> Games {
        Games { all: Vec::new(), sums: Sums::default(), span: 1, today: 0, since: -9.0, roll: Roller::default(), sure: -1.0 }
    }
}

/// Значки игр Windows достаёт небыстро, поэтому в своём потоке. Игру могли удалить: тогда первая буква.
fn icons(list: Vec<String>) {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    let _ = std::thread::Builder::new().name("played".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        for path in list {
            if let Some(pic) = crate::start::by_path(&path).and_then(|i| crate::start::pixels(&i, &[96]).pop()) {
                super::pics(vec![(format!("{PIC}{path}"), pic)]);
            }
        }
    });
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
        self.games.roll.home();
        self.games_sum();
        // в самом низу годового списка значки разглядывать некому
        let want: Vec<String> = sums(&self.games.all, 2, self.games.today).rows.into_iter().take(40).map(|r| r.path).filter(|p| !self.pics.has(&format!("{PIC}{p}"))).collect();
        if !want.is_empty() && !cfg!(test) {
            icons(want);
        }
    }

    fn games_sum(&mut self) {
        let today = self.time().number();
        let g = &mut self.games;
        (g.sums, g.today, g.since) = (sums(&g.all, g.span, today), today, self.now);
        g.roll.fit(tall(g.sums.rows.len()) - VIEW);
    }

    /// Зовётся в конце `go`: страницу закрыли. Память освобождаем, когда она совсем уедет с глаз.
    pub(super) fn games_scene(&mut self) {
        let on = self.scene == Open && self.tab == Tab::Games;
        if on {
            self.never(Due::Own(Part::Games, GONE));
        } else if !self.games.all.is_empty() && !self.due.iter().any(|d| d.0 == Due::Own(Part::Games, GONE)) {
            self.later(Due::Own(Part::Games, GONE), 1.5);
        }
    }

    pub(super) fn games_due(&mut self, n: u8) {
        if n == GONE {
            self.games = Games { span: self.games.span, ..Default::default() };
            self.pics.keep(|k| !k.starts_with(PIC));
        }
        self.live = true;
    }

    pub(super) fn games_step(&mut self, dt: f32) -> bool {
        let on = self.scene == Open && self.tab == Tab::Games;
        on && (self.games.roll.step(if self.still { 1.0 } else { dt }) | (!self.still && !self.games.all.is_empty() && self.now - self.games.since < 1.1))
    }

    pub(super) fn games_scroll(&mut self, d: f32) {
        self.games.roll.turn(-d * ROW / 120.0 * 1.5);
    }

    pub(super) fn games_click(&mut self, k: Key) {
        match k.1 {
            "open" => self.show(Tab::Games),
            "on" => {
                let on = !self.games_on();
                self.store("games", json!(on));
                played::turn(on);
            }
            "span" if k.2 != self.games.span => {
                self.games.span = k.2.min(SPANS.len() - 1);
                self.games.roll.home();
                self.games_sum();
            }
            "wipe" if self.now < self.games.sure => {
                played::wipe();
                self.games.all.clear();
                self.games.sure = -1.0;
                self.games_sum();
                self.pics.keep(|k| !k.starts_with(PIC));
                self.go();
            }
            "wipe" => {
                self.games.sure = self.now + SURE;
                self.later(Due::Own(Part::Games, ASKED), SURE + 0.01);
            }
            _ => {}
        }
    }

    pub(super) fn games_tall(&self) -> f32 {
        if self.games.all.is_empty() { 80.0 } else { 130.0 + tall(self.games.sums.rows.len()).min(VIEW) }
    }

    pub(super) fn games_page(&mut self, p: &mut Paint, a: R) {
        self.label(p, r(a.x, a.y, a.w, 26.0), "Запоминать, во что и сколько играли");
        self.switch(p, Isle::games_key("on", 0), (a.right(), a.y + 13.0), self.games_on());
        if self.games.all.is_empty() {
            let text = if self.games_on() {
                ["Пока пусто. Считаются игры на весь экран, от пяти минут.", "История остаётся на этом компьютере."]
            } else {
                ["Время по дням и по играм, за неделю, месяц и год.", "Пока выключено, ничего не считает и места не занимает."]
            };
            for (n, t) in text.into_iter().enumerate() {
                say(p, t, TEXT, r(a.x, a.y + 36.0 + 19.0 * n as f32, a.w, 17.0), DIM);
            }
            return;
        }
        let (was, now) = (p.alpha, self.now);
        let went = if self.still { 9.0 } else { (now - self.games.since) as f32 };
        let s = std::mem::take(&mut self.games.sums);
        // всего за срок: минуты набегают
        let k = bend(OUT, (went / 0.9).clamp(0.0, 1.0));
        let total = if s.total < 60.0 { "Не играли".into() } else { long(s.total as f32 * k) };
        p.text(&total, BIG, r(a.x, a.y + 46.0 - 14.0 - draw::lift(BIG), 180.0, 28.0), if s.total < 60.0 { DIM } else { INK });
        self.seg(p, Isle::games_key("span", 0), (a.right(), a.y + 46.0), &SPANS, self.games.span);
        // столбики растут снизу один за другим
        let (foot, many) = (a.y + 68.0 + CHART, s.bars.len());
        let (step, top) = (a.w / many as f32, s.bars.iter().map(|b| b.secs).fold(1.0, f64::max));
        let wide = (step * 0.66).min(26.0);
        let mut said = None;
        for (n, b) in s.bars.iter().enumerate() {
            let key = Isle::games_key("day", n);
            self.ui.hit(r(a.x + step * n as f32, a.y + 64.0, step, CHART + 4.0), key, Kind::Push);
            let hot = self.ui.warm(key);
            if self.ui.over == Some(key) {
                said = Some(b);
            }
            let k = bend(OUT, ((went - 0.35 * n as f32 / many as f32) / 0.6).clamp(0.0, 1.0));
            // день без игр: точка на полу
            let h = 3.0 + (CHART - 3.0) * (b.secs / top) as f32 * k;
            let c = if b.secs < 1.0 { mix(FILL, 0xffffff50, hot) } else { fade(self.look.main, if n + 1 == many { 1.0 } else { 0.62 + 0.38 * hot }) };
            p.fill(r(a.x + step * (n as f32 + 0.5) - wide / 2.0, foot - h, wide, h), (wide / 2.0).min(5.0).min(h / 2.0), c);
        }
        let t = match said {
            Some(b) if b.secs < 60.0 => format!("{}: не играли", b.name),
            Some(b) => format!("{}: {}", b.name, long(b.secs as f32)),
            None if s.total < 60.0 => "За этот срок записей нет".into(),
            None => format!("В среднем {} в день", even(s.even)),
        };
        say(p, &t, SMALL, r(a.x, foot + 3.0, a.w, 15.0), DIM);
        // во что играли
        let view = r(a.x, a.y + 130.0, a.w, tall(s.rows.len()).min(VIEW));
        if self.games.roll.long() {
            self.ui.hit(view, Isle::games_key("list", 0), Kind::Scroll);
        }
        let shift = p.snap(self.games.roll.x());
        p.clip(view);
        let most = s.rows.first().map_or(1.0, |r| r.secs).max(1.0);
        for (n, row) in s.rows.iter().enumerate() {
            let b = r(a.x, view.y + ROW * n as f32 - shift, a.w, ROW - 4.0);
            if b.bottom() < view.y || b.y > view.bottom() {
                continue;
            }
            let (k, by) = self.rise(went, 0.12 + 0.05 * n.min(4) as f32, 0.5);
            p.alpha = was * k;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            p.fill(b, 11.0, fade(FILL, 0.55));
            // доля от самой любимой
            let share = (b.w * (row.secs / most) as f32 * k).max(22.0);
            p.fill(r(b.x, b.y, share, b.h), 11.0, fade(self.look.main, 0.2));
            let (icon, mid) = (r(b.x + 6.0, b.mid().1 - 12.0, 24.0, 24.0), b.mid().1);
            match self.pics.at(p, &format!("{PIC}{}", row.path), icon.w) {
                Some(pic) => p.image(&pic, icon, 0.0, 1.0),
                None => {
                    p.fill(icon, 7.0, 0xffffff24);
                    let t: String = row.name.chars().next().unwrap_or('?').to_uppercase().collect();
                    say(p, &t, TEXT.bold().mid(), icon, INK);
                }
            }
            let time = long(row.secs as f32);
            let w = p.exact(&time, TEXT.bold().num());
            say(p, &time, TEXT.bold().num(), r(b.right() - w - 10.0, b.y, w + 4.0, b.h), INK);
            let hot = if row.hot > 0 { format!(", до {}°", row.hot) } else { String::new() };
            lines(p, (b.x + 38.0, mid), b.w - w - 62.0, &[(&row.name, TEXT.bold(), INK), (&format!("{}, {}{hot}", times(row.times), when(row.last, self.games.today)), SMALL, DIM)]);
            p.pop();
            p.alpha = was;
        }
        let y = view.y + ROW * s.rows.len() as f32 - shift;
        if y < view.bottom() {
            let sure = now < self.games.sure;
            let t = if sure { "Точно стереть всё?" } else { "Стереть историю" };
            let w = p.exact("Точно стереть всё?", SMALL) + 26.0;
            self.pill(p, Isle::games_key("wipe", 0), r(a.x + (a.w - w) / 2.0, y + 4.0, w, 24.0), t, Skin { s: SMALL, ink: if sure { WARN } else { DIM }, ..PLAIN });
        }
        p.unclip();
        self.games.sums = s;
    }


    #[cfg(debug_assertions)]
    pub(super) fn games_report(&self) -> Value {
        let s = &self.games.sums;
        json!({"on": self.games_on(), "all": self.games.all.len(), "span": SPANS[self.games.span], "total": long(s.total as f32), "even": even(s.even), "scroll": self.games.roll.x(),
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
        assert_eq!((i.games_tall(), i.games.sums.rows.len()), (130.0 + VIEW, 9));
        i.games_click(Isle::games_key("span", 0));
        assert_eq!((i.games.span, i.games.sums.rows.len()), (0, 7));
        // стирает только второе нажатие, и только пока спрашивает
        i.games_click(Isle::games_key("wipe", 0));
        assert_eq!(i.games.all.len(), 9);
        i.now += SURE + 1.0;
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
