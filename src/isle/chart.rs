//! Общее у «Истории игр» и «Экранного времени»: крупный итог, срок, столбики, список программ и «Стереть» со вторым нажатием.
//! Что считать и какими словами об этом сказать, решает сама страница (`Sheet`).
use super::after::long;
use super::pops::lines;
use super::ui::{fade, say, Key, Kind, Part, Roller, Skin, PLAIN};
use super::*;
use crate::paint::{mix, r, R, S, TEXT};

const BIG: S = TEXT.size(210).bold().show();
const SMALL: S = TEXT.size(110);
/// Высота столбиков, строки списка и видимой его части.
const COLUMNS: f32 = 42.0;
const ROW: f32 = 38.0;
pub const VIEW: f32 = 108.0;
/// Столько ждём второго нажатия на «Стереть».
pub const SURE: f64 = 4.0;
/// Номера дел: «Стереть» больше не спрашивает, страница уехала.
const ASKED: u8 = 0;
pub const GONE: u8 = 1;

/// Столбик: подпись и сколько секунд.
#[derive(Clone, PartialEq, Debug)]
pub struct Bar {
    pub name: String,
    pub secs: f64,
}

/// Строка списка: файл программы, имя, время и слова под именем.
pub struct Row<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub secs: f64,
    pub about: String,
}

/// Всё, что показать.
pub struct Sheet<'a> {
    pub part: Part,
    /// С чего начинаются имена картинок этой страницы.
    pub pic: &'static str,
    pub spans: [&'static str; 3],
    pub total: f64,
    /// Вместо итога, когда он меньше минуты.
    pub none: &'static str,
    pub bars: &'a [Bar],
    /// Главный столбик: сегодня или этот час.
    pub now: usize,
    /// Время столбика под курсором словами.
    pub said: fn(f64) -> String,
    /// Слова под столбиками, пока курсор не на них.
    pub note: String,
    pub many: usize,
    pub row: &'a dyn Fn(usize) -> Row<'a>,
    pub wipe: &'static str,
}

/// Состояние страницы: выбранный срок, прокрутка, второе нажатие.
#[derive(Clone, Copy)]
pub struct Chart {
    pub span: usize,
    /// Когда столбики начали расти.
    since: f64,
    pub roll: Roller,
    /// До какого времени «Стереть» ждёт второго нажатия.
    sure: f64,
}

impl Chart {
    pub fn new(span: usize) -> Chart {
        Chart { span, since: -9.0, roll: Roller::default(), sure: -1.0 }
    }

    /// Содержимое сменилось: столбики растут заново.
    pub fn fresh(&mut self, now: f64, rows: usize) {
        self.since = now;
        self.roll.fit(tall(rows) - VIEW);
    }

    /// Выбрали срок. false: он уже выбран.
    pub fn pick(&mut self, span: usize) -> bool {
        let new = span.min(2) != self.span;
        if new {
            self.span = span.min(2);
            self.roll.home();
        }
        new
    }

    pub fn turn(&mut self, d: f32) {
        self.roll.turn(-d * ROW / 120.0 * 1.5);
    }

    /// `full`: на странице есть чему двигаться.
    pub fn step(&mut self, now: f64, dt: f32, still: bool, full: bool) -> bool {
        self.roll.step(if still { 1.0 } else { dt }) | (!still && full && now - self.since < 1.1)
    }
}

/// Высота списка из `n` строк вместе с кнопкой под ним.
fn tall(n: usize) -> f32 {
    n as f32 * ROW + 32.0
}

/// Высота страницы. None: показывать пока нечего, только переключатель и пояснение.
pub fn height(rows: Option<usize>) -> f32 {
    rows.map_or(80.0, |n| 130.0 + tall(n).min(VIEW))
}

/// Среднее за день. Меньше минуты бывает, когда было один раз и давно.
pub fn even(secs: f64) -> String {
    if secs < 60.0 { t!("меньше минуты", "less than a minute").into() } else { long(secs as f32) }
}

/// Последние `many` дней с названиями.
pub fn days(today: i32, many: i32) -> Vec<(i32, String)> {
    (0..many).rev().map(|n| (today - n, if n == 0 { t!("Сегодня", "Today").into() } else { Moment::from(today - n).plain() })).collect()
}

/// Значки программ Windows достаёт небыстро, поэтому в своём потоке `who`. Программу могли удалить: тогда первая буква.
/// Готовые, со стороной `side`, по одному уходят в `give` вместе с путём.
pub fn icons(who: &str, side: u32, list: Vec<String>, give: impl Fn(String, crate::bar::Pic) + Send + 'static) {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    let _ = std::thread::Builder::new().name(who.into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        for path in list {
            // «#files» и «#tasks»: окна самого островка
            let own = path.starts_with('#').then(|| std::env::current_exe().ok()).flatten().map(|p| p.to_string_lossy().into_owned());
            if let Some(px) = crate::start::by_path(own.as_ref().unwrap_or(&path)).and_then(|i| crate::start::pixels(&i, &[side]).pop()) {
                give(path, px);
            }
        }
    });
}

impl Isle {
    /// Достать недостающие значки. В самом низу списка разглядывать их некому.
    pub(super) fn chart_icons(&self, who: &str, pic: &'static str, paths: impl Iterator<Item = String>) {
        let want: Vec<String> = paths.take(40).filter(|p| !self.pics.has(&format!("{pic}{p}"))).collect();
        if !want.is_empty() && !cfg!(test) {
            icons(who, 96, want, move |path, px| super::pics(vec![(format!("{pic}{path}"), px)]));
        }
    }

    /// Зовётся в конце `go`: страницу закрыли. Память освобождаем, когда она совсем уедет с глаз. `full`: есть что освобождать.
    pub(super) fn chart_scene(&mut self, tab: Tab, part: Part, full: bool) {
        let gone = Due::Own(part, GONE);
        if self.scene == Open && self.tab == tab {
            self.never(gone);
        } else if full && !self.due.iter().any(|d| d.0 == gone) {
            self.later(gone, 1.5);
        }
    }

    /// Нажали «Стереть». true: второй раз подряд, пора.
    pub(super) fn chart_wipe(&mut self, part: Part, c: &mut Chart) -> bool {
        let sure = self.now < c.sure;
        c.sure = if sure { -1.0 } else { self.now + SURE };
        if !sure {
            self.later(Due::Own(part, ASKED), SURE + 0.01);
        }
        sure
    }

    /// Верх страницы: что она запоминает и переключатель. `text`: пояснение, пока показывать нечего.
    pub(super) fn chart_head(&mut self, p: &mut Paint, a: R, key: Key, t: &str, on: bool, text: Option<[&str; 2]>) {
        self.label(p, r(a.x, a.y, a.w, 26.0), t);
        self.switch(p, key, (a.right(), a.y + 13.0), on);
        for (n, t) in text.into_iter().flatten().enumerate() {
            say(p, t, TEXT, r(a.x, a.y + 36.0 + 19.0 * n as f32, a.w, 17.0), DIM);
        }
    }

    pub(super) fn chart_page(&mut self, p: &mut Paint, a: R, c: &Chart, s: &Sheet) {
        let (was, now) = (p.alpha, self.now);
        let went = if self.still { 9.0 } else { (now - c.since) as f32 };
        // всего за срок: минуты набегают
        let k = bend(OUT, (went / 0.9).clamp(0.0, 1.0));
        let total = if s.total < 60.0 { s.none.into() } else { long(s.total as f32 * k) };
        p.text(&total, BIG, r(a.x, a.y + 46.0 - 14.0 - draw::lift(BIG), 180.0, 28.0), if s.total < 60.0 { DIM } else { INK });
        self.seg(p, Key(s.part, "span", 0), (a.right(), a.y + 46.0), &s.spans, c.span);
        // столбики растут снизу один за другим
        let (foot, many) = (a.y + 68.0 + COLUMNS, s.bars.len());
        let (step, top) = (a.w / many as f32, s.bars.iter().map(|b| b.secs).fold(1.0, f64::max));
        let wide = (step * 0.66).min(26.0);
        let mut said = None;
        for (n, b) in s.bars.iter().enumerate() {
            let key = Key(s.part, "day", n);
            self.ui.hit(r(a.x + step * n as f32, a.y + 64.0, step, COLUMNS + 4.0), key, Kind::Push);
            let hot = self.ui.warm(key);
            if self.ui.over == Some(key) {
                said = Some(b);
            }
            let k = bend(OUT, ((went - 0.35 * n as f32 / many as f32) / 0.6).clamp(0.0, 1.0));
            // пусто: точка на полу
            let h = 3.0 + (COLUMNS - 3.0) * (b.secs / top) as f32 * k;
            let c = if b.secs < 1.0 { mix(FILL, 0xffffff50, hot) } else { fade(self.look.main, if n == s.now { 1.0 } else { 0.62 + 0.38 * hot }) };
            p.fill(r(a.x + step * (n as f32 + 0.5) - wide / 2.0, foot - h, wide, h), (wide / 2.0).min(5.0).min(h / 2.0), c);
        }
        let t = said.map_or_else(|| s.note.clone(), |b| format!("{}: {}", b.name, (s.said)(b.secs)));
        say(p, &t, SMALL, r(a.x, foot + 3.0, a.w, 15.0), DIM);
        // из чего это сложилось
        let view = r(a.x, a.y + 130.0, a.w, tall(s.many).min(VIEW));
        if c.roll.long() {
            self.ui.hit(view, Key(s.part, "list", 0), Kind::Scroll);
        }
        let shift = p.snap(c.roll.x());
        p.clip(view);
        let most = if s.many > 0 { (s.row)(0).secs.max(1.0) } else { 1.0 };
        for n in 0..s.many {
            let b = r(a.x, view.y + ROW * n as f32 - shift, a.w, ROW - 4.0);
            if b.bottom() < view.y || b.y > view.bottom() {
                continue;
            }
            let row = (s.row)(n);
            let (k, by) = self.rise(went, 0.12 + 0.05 * n.min(4) as f32, 0.5);
            p.alpha = was * k;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            p.fill(b, 11.0, fade(FILL, 0.55));
            // доля от самой любимой
            let share = (b.w * (row.secs / most) as f32 * k).max(22.0);
            p.fill(r(b.x, b.y, share, b.h), 11.0, fade(self.look.main, 0.2));
            let (icon, mid) = (r(b.x + 6.0, b.mid().1 - 12.0, 24.0, 24.0), b.mid().1);
            match self.pics.at(p, &format!("{}{}", s.pic, row.path), icon.w) {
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
            lines(p, (b.x + 38.0, mid), b.w - w - 62.0, &[(row.name, TEXT.bold(), INK), (&row.about, SMALL, DIM)]);
            p.pop();
            p.alpha = was;
        }
        let y = view.y + ROW * s.many as f32 - shift;
        if y < view.bottom() {
            let sure = now < c.sure;
            let t = if sure { t!("Точно стереть всё?", "Erase everything?") } else { s.wipe };
            let w = p.exact(t!("Точно стереть всё?", "Erase everything?"), SMALL) + 26.0;
            self.pill(p, Key(s.part, "wipe", 0), r(a.x + (a.w - w) / 2.0, y + 4.0, w, 24.0), t, Skin { s: SMALL, ink: if sure { WARN } else { DIM }, ..PLAIN });
        }
        p.unclip();
    }
}
