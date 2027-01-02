//! Строка поиска умеет больше, чем искать программы: первой строкой ответ (счёт, единицы, таймер),
//! под программами открытые окна, настройки и файлы. Рисуем и помним только здесь: запросы никуда не пишутся.
use super::pages::{Go, PAGES};
use super::{again, count, cut, money, pages, slip, swap, towns, units, wait, when, Slide, CELL, COLS, FAINT, PANEL, STEP, VIEW};
use crate::isle::ui::{fade, Key, Kind, Part};
use crate::isle::*;
use crate::jot::Note;
use crate::paint::{r, Align, R, S, TEXT};

/// Высота ответа вместе с промежутком под ним.
const TOPS: f32 = 60.0;
/// На сколько список выше, пока ищут: строка окон внизу уступает ему место.
const MORE: f32 = 44.0;
/// Строка, шаг между строками и подпись раздела над первой.
const ROW: f32 = 34.0;
const NEXT: f32 = 36.0;
const HEAD: f32 = 22.0;

const HINT: S = TEXT.size(115);
/// Лист бумаги, пока значок файла не пришёл.
const SHEET: &str = "M7 3.500h7l4 4V20.500H7zM14 3.500v4h4";

/// Дела на потом: см. `launch_due`.
pub const DONE: u8 = 6;
pub const EMPTY: u8 = 7;
pub const CLEAN: u8 = 8;
/// Курсов так и не дождались.
pub const LATE: u8 = 9;
/// Чей переход: видна ли полоска окон внизу. См. `PANEL`.
pub const WINS: u8 = 8;

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// Положить в буфер обмена.
    Copy(String),
    /// Поставить таймер: секунды и для чего.
    Wait(u32, String),
    /// Начать круг «Фокуса»: сколько минут работать и сколько отдыхать.
    Focus(u32, u32),
    /// Записать заметку.
    Note(Note),
    /// Показать эти слова QR-кодом.
    Code(String),
    /// Курсов ещё нет: см. `Stage`.
    Rates(Stage),
}

/// Почему курсов нет: не включены, спрашиваем, банк не ответил.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Off,
    Wait,
    Miss,
}

/// Первая строка: ответ на пример, перевод единиц или таймер.
#[derive(Clone, PartialEq, Debug)]
pub struct Answer {
    /// Крупно, цифры прокручиваются.
    pub big: String,
    pub unit: String,
    /// Справа: второе значение или на сколько таймер.
    pub also: String,
    pub act: Act,
    /// Точно спрашивали это. Просто «5 м» может быть и началом имени: тогда Enter остаётся программе.
    pub sure: bool,
}

/// Что за строка. Пока это то же самое, она не появляется заново, а переезжает.
#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Win(i64),
    Page(usize),
    File(String),
    /// Скопированное раньше: номер записи в журнале.
    Clip(u64),
    /// Тема: её номер в списке «Тем».
    Set(usize),
}

pub struct Row {
    pub what: What,
    pub name: String,
    pub sub: String,
    pic: String,
    /// Подпись раздела над строкой.
    pub head: Option<&'static str>,
    pub y: f32,
    pub slide: Option<Slide>,
}

struct File {
    path: String,
    name: String,
    dir: String,
    pic: String,
}

#[derive(Default)]
pub struct Seek {
    pub answer: Option<Answer>,
    /// Что рисуем, пока ответ уходит.
    last: Option<Answer>,
    digits: Roll,
    /// Ответ скопирован.
    copied: bool,
    pub money: money::Rates,
    pub rows: Vec<Row>,
    /// Страницы, похожие на набранное: ни одна не подошла точно.
    slips: Vec<usize>,
    files: Vec<File>,
    /// Номер вопроса о файлах и сами слова: у каждого одно или два написания.
    pub n: u64,
    words: Vec<Vec<String>>,
    /// До какого времени ждём файлов и не говорим «ничего не нашлось».
    wait: f64,
    /// Поток поиска работает: закрываясь, его надо отпустить.
    on: bool,
}

/// Место в списке: ответ, программа или строка под ними.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Answer,
    App(usize),
    Row(usize),
}

/// Сколько чего в списке: ответ, программы, строки.
#[derive(Clone, Copy)]
pub struct Shape {
    pub answer: bool,
    pub apps: usize,
    pub rows: usize,
}

impl Shape {
    pub fn all(&self) -> usize {
        self.answer as usize + self.apps + self.rows
    }

    pub fn item(&self, n: usize) -> Item {
        let first = self.answer as usize;
        match n {
            n if n < first => Item::Answer,
            n if n < first + self.apps => Item::App(n - first),
            n => Item::Row(n - first - self.apps),
        }
    }

    /// Куда ведёт стрелка вниз или вверх: программы стоят по пять в ряд, остальное по одному.
    pub fn line(&self, n: usize, down: bool) -> usize {
        let (first, last) = (self.answer as usize, self.all().saturating_sub(1));
        let below = first + self.apps;
        let to = match (self.item(n), down) {
            (Item::Answer, true) => n + 1,
            (Item::Answer, false) => n,
            (Item::App(a), true) => {
                let lines = self.apps.div_ceil(COLS);
                if a / COLS + 1 < lines { (n + COLS).min(below - 1) } else if self.rows > 0 { below } else { below - 1 }
            }
            (Item::App(a), false) if a < COLS => 0,
            (Item::App(_), false) => n - COLS,
            // к программам: на первую в их последнем ряду
            (Item::Row(0), false) if self.apps > 0 => first + (self.apps - 1) / COLS * COLS,
            (Item::Row(_), true) => n + 1,
            (Item::Row(_), false) => n.saturating_sub(1),
        };
        to.min(last)
    }
}

/// То же в другой раскладке, но точка, запятая и двоеточие внутри числа остаются собой.
pub fn turned(q: &str) -> String {
    let c: Vec<char> = q.to_lowercase().chars().collect();
    let digit = |n: usize| c.get(n).is_some_and(|c| c.is_ascii_digit());
    // часы и минуты, а не степень: иначе «99999999^99999» посчиталось бы как деление
    let time = |n: usize| matches!((0..n).rev().take_while(|n| digit(*n)).count(), 1 | 2) && (n + 1..c.len()).take_while(|n| digit(*n)).count() == 2;
    let one = |(n, one): (usize, &char)| match one {
        ',' | '.' | ':' if digit(n + 1) => one.to_string(),
        // двоеточие русской раскладки: «18:30» вслепую выходит «18^30»
        '^' if time(n) => ":".into(),
        _ => swap(&one.to_string()),
    };
    c.iter().enumerate().map(one).collect()
}

/// Ответ первой строкой. Не вышло: пробуем, будто забыли переключить раскладку.
pub fn answer(q: &str) -> Option<Answer> {
    if !q.chars().any(char::is_alphanumeric) || q.chars().count() > 80 {
        return None;
    }
    twice(q, |q| {
        if let Some(w) = wait::read(q) {
            // «час» может быть и началом «часов»
            let sure = q.trim().contains([' ', '1', '2', '3', '4', '5', '6', '7', '8', '9']);
            return Some(Answer { big: span(w.secs as u64), unit: String::new(), also: f!("Таймер на {}", "Timer for {}", wait::say(w.secs)), act: Act::Wait(w.secs, w.name), sure });
        }
        let low = q.to_lowercase();
        if let Some(t) = units::convert(&low) {
            return Some(Answer { act: Act::Copy(count::plain(&t.num)), sure: t.sure, big: t.num, unit: t.unit, also: t.also.map_or(String::new(), |a| f!("или {a}", "or {a}")) });
        }
        let big = count::show(count::count(&low)?);
        Some(Answer { act: Act::Copy(count::plain(&big)), big, unit: String::new(), also: String::new(), sure: true })
    })
}

/// «Время в Токио»: крупно который там час, рядом город и разница.
fn town_answer(q: &str) -> Option<Answer> {
    let c = twice(q, towns::read)?;
    Some(Answer { act: Act::Copy(c.time.clone()), big: c.time, unit: String::new(), also: format!("{}, {}", c.town, c.gap), sure: c.sure })
}

/// «https://…» или «qr слова»: показать кодом, чтобы открыть телефоном.
fn code_answer(q: &str) -> Option<Answer> {
    let text = code::asked(q)?;
    let also = crate::clips::link(&text).unwrap_or(&text).chars().take(80).collect();
    Some(Answer { big: t!("QR-код", "QR code").into(), unit: String::new(), also, act: Act::Code(text), sure: true })
}

/// Как набрано и в другой раскладке: что раньше подошло.
fn twice<T>(q: &str, f: impl Fn(&str) -> Option<T>) -> Option<T> {
    f(q).or_else(|| f(&turned(q)))
}

/// Слова для поиска файлов. Меньше трёх букв: не ищем.
fn words(q: &str) -> Vec<Vec<String>> {
    if q.chars().filter(|c| c.is_alphanumeric()).count() < 3 || q.chars().count() > 100 {
        return Vec::new();
    }
    q.split_whitespace()
        .map(|w| {
            let other = swap(w);
            if other == w { vec![w.to_string()] } else { vec![w.to_string(), other] }
        })
        .collect()
}

/// Имя всё ещё подходит под то, что набрали: такие строки не гаснут, пока ищем заново.
fn fits(name: &str, words: &[Vec<String>]) -> bool {
    let same = |t: &str| t.to_lowercase().replace('ё', "е");
    let low = same(name);
    !words.is_empty() && words.iter().all(|w| w.iter().any(|w| low.contains(&same(w))))
}

impl Isle {
    pub(super) fn shape(&self) -> Shape {
        let l = &self.launch;
        Shape { answer: l.seek.answer.is_some(), apps: l.list.len(), rows: l.seek.rows.len() }
    }

    /// Высота видимой части списка.
    pub(super) fn launch_view(&self) -> f32 {
        let l = &self.launch;
        if l.find.string().trim().is_empty() { VIEW } else { VIEW + MORE - if l.seek.answer.is_some() { TOPS } else { 0.0 } }
    }

    /// Собрать всё, кроме программ, под новый запрос. Зовётся из `launch_sift`, список программ уже готов.
    pub(super) fn seek_sift(&mut self) {
        let q = self.launch.find.string();
        let low = q.trim().to_lowercase();
        self.seek_say(q.trim());
        let now = self.now;
        // список программ мог прийти и к закрытому «Пуску»: тогда искать не для кого
        let words = if self.launch.held { words(&low) } else { Vec::new() };
        let s = &mut self.launch.seek;
        s.files.retain(|f| fits(&f.name, &words));
        if words != s.words {
            s.n += 1;
            s.wait = now + if words.is_empty() { 0.0 } else { 0.5 };
            s.words = words.clone();
            if !words.is_empty() {
                s.on = true;
                let ask = json!({"t": "seek", "do": "find", "n": s.n, "words": words});
                self.ask(ask);
                self.later(Due::Own(Part::Launch, EMPTY), 0.51);
            }
        }
        self.never(Due::Own(Part::Launch, DONE));
        self.launch.seek.slips.clear();
        self.seek_rows();
    }

    /// Как набрано не нашлось ничего: показываем страницы, похожие на это.
    pub(super) fn seek_slips(&mut self, low: &str) {
        self.launch.seek.slips = pages::slips(low, |t| self.has_tab(t));
        self.seek_rows();
    }

    /// Ответ первой строкой.
    fn seek_say(&mut self, q: &str) {
        let new = self.focus_answer(q).or_else(|| self.jot_answer(q)).or_else(|| code_answer(q)).or_else(|| town_answer(q));
        let new = new.or_else(|| self.rates_answer(q)).or_else(|| answer(q)).or_else(|| self.slip_answer(q));
        let (now, still) = (self.now, self.still);
        let s = &mut self.launch.seek;
        if let Some(a) = &new {
            // первый ответ сразу на месте, следующий прокручивается из прежнего
            s.digits.set(now, &a.big, s.answer.is_some() && !still);
            s.last = new.clone();
        }
        (s.answer, s.copied) = (new, false);
    }

    /// Никто не понял: может быть, в словах ошибка. Рядом с ответом пишем, что поняли: «10 $».
    fn slip_answer(&mut self, q: &str) -> Option<Answer> {
        for q in [slip::fix(&q.to_lowercase()), slip::fix(&turned(q))].into_iter().flatten() {
            if let Some(a) = town_answer(&q) {
                return Some(Answer { sure: false, ..a });
            }
            if let Some(a) = self.rates_answer(&q) {
                let own = money::read(&q).filter(|_| matches!(a.act, Act::Copy(_))).map(|m| format!("{} {}, {}", count::show(m.v), m.from.mark(), a.also));
                return Some(Answer { sure: false, also: own.unwrap_or(a.also), ..a });
            }
            if let Some(a) = answer(&q) {
                let own = units::convert(&q).filter(|_| matches!(a.act, Act::Copy(_))).map(|t| t.own);
                return Some(Answer { sure: false, also: own.unwrap_or(a.also), ..a });
            }
        }
        None
    }

    /// «100 долларов» по курсу Банка России. Пока курсы не включили, предлагаем их включить: сами в сеть не ходим.
    fn rates_answer(&mut self, q: &str) -> Option<Answer> {
        let ask = twice(q, money::read)?;
        let on = self.flag("rates", false);
        if on && self.launch.held && self.launch.seek.money.old(self.now) {
            self.rates_ask();
        }
        let m = &self.launch.seek.money;
        if let Some(v) = m.turn(&ask).filter(|_| on) {
            let big = money::sum(v);
            return Some(Answer { act: Act::Copy(count::plain(&big)), big, unit: ask.to.mark().into(), also: f!("курс на {}", "rate for {}", m.day()), sure: ask.sure });
        }
        let (stage, also) = match () {
            _ if !on => (Stage::Off, t!("Курсы Банка России", "Bank of Russia rates")),
            _ if m.wait.is_some() => (Stage::Wait, t!("Курсы Банка России", "Bank of Russia rates")),
            // банк ответил, но такой валюты у него нет
            _ if m.at.is_some() && m.miss.is_none() => return None,
            _ => (Stage::Miss, t!("cbr.ru не отвечает", "cbr.ru doesn’t answer")),
        };
        Some(Answer { big: count::show(ask.v), unit: ask.from.mark().into(), also: also.into(), act: Act::Rates(stage), sure: ask.sure })
    }

    fn rates_ask(&mut self) {
        let m = &mut self.launch.seek.money;
        (m.wait, m.miss) = (Some(self.now), None);
        self.ask(json!({"t": "rates"}));
        self.later(Due::Own(Part::Launch, LATE), money::LONG + 0.05);
    }

    /// Банк ответил: сумма на экране пересчитывается.
    pub(in crate::isle) fn rates_heard(&mut self, v: &Value) {
        self.launch.seek.money.heard(v, self.now);
        if self.launch.held && !self.launch.seek.copied {
            let q = self.launch.find.string();
            self.seek_say(q.trim());
            self.live = true;
        }
    }

    pub(super) fn rates_late(&mut self) {
        if self.launch.seek.money.wait.is_some_and(|t| self.now - t > money::LONG) {
            self.rates_heard(&json!({"state": "net"}));
        }
    }

    /// Модуль убрали: курсы забываем.
    pub(in crate::isle) fn rates_drop(&mut self) {
        self.launch.seek.money = Default::default();
    }

    /// «Фокус 50 10». Модуль убран: такого ответа нет.
    fn focus_answer(&self, q: &str) -> Option<Answer> {
        let (a, sure) = twice(q, focus::read).filter(|_| self.focus_on())?;
        let usual = self.focus_long();
        let (work, rest) = (a.0.unwrap_or(usual.0), a.1.unwrap_or(usual.1));
        Some(Answer { big: f!("{work} мин", "{work} min"), unit: String::new(), also: f!("Фокус, отдых {rest} мин", "Focus, {rest} min of rest"), act: Act::Focus(work, rest), sure })
    }

    /// Что получится: крупно время, рядом текст, каким он станет в списке.
    fn jot_answer(&self, q: &str) -> Option<Answer> {
        let now = self.time();
        let note = twice(q, |q| jot::asked(q, &now)).filter(|_| self.jot_on())?;
        let (big, unit) = match (note.again, note.at) {
            (Some(a), _) => again::brief(a),
            (_, Some(at)) => (when::brief(at, &now), String::new()),
            _ => (t!("Заметка", "Note").into(), String::new()),
        };
        // «note pad» может быть и началом имени программы
        Some(Answer { big, unit, also: note.text.clone(), act: Act::Note(note), sure: !q.to_lowercase().starts_with("note ") })
    }

    /// Строки под программами: окна, настройки, файлы. Файлы последние: они приходят позже, и под курсором ничего не прыгает.
    fn seek_rows(&mut self) {
        let low = self.launch.find.string().trim().to_lowercase();
        let mut pages = if low.chars().count() > 1 { pages::find(&low, |t| self.has_tab(t)) } else { Vec::new() };
        if pages.is_empty() {
            pages = self.launch.seek.slips.clone();
        }
        let clips = self.clip_find(&low).into_iter().chain(self.clip_find(&turned(&low)));
        let sets: Vec<_> = if low.chars().count() > 1 { self.looks_find(&low).into_iter().map(|n| (n, self.looks_name(n), self.looks_worn() == Some(n))).collect() } else { Vec::new() };
        let l = &mut self.launch;
        let mut rows = Vec::new();
        let mut put = |what, name: &str, sub: &str, pic: &str| rows.push(Row { what, name: name.into(), sub: sub.into(), pic: pic.into(), head: None, y: 0.0, slide: None });
        if low.chars().count() > 1 {
            for (id, text, at) in clips {
                put(What::Clip(id), &text, &at, "");
            }
            let other = swap(&low);
            for w in l.wins.iter().filter(|w| [&low, &other].iter().any(|q| super::matches(&w.title.to_lowercase(), q) > 1)).take(3) {
                put(What::Win(w.h), &w.title, "", &w.pic);
            }
            for n in pages {
                put(What::Page(n), &PAGES[n].name, if matches!(PAGES[n].go, Go::Win(_)) { "Windows" } else { t!("Островок", "Ostrovok") }, "");
            }
            for (n, name, on) in sets {
                put(What::Set(n), &name, if on { t!("Уже надета", "Already on") } else { t!("Надеть", "Put on") }, "");
            }
            for f in &l.seek.files {
                put(What::File(f.path.clone()), &f.name, &f.dir, &f.pic);
            }
        }
        let mut y = l.list.len().div_ceil(COLS) as f32 * STEP.1;
        let mut was = "";
        for row in &mut rows {
            let name = match row.what {
                What::Clip(_) => t!("Скопированное", "Copied"),
                What::Win(_) => t!("Открытые окна", "Open windows"),
                What::Page(_) => t!("Настройки", "Settings"),
                What::Set(_) => t!("Темы", "Themes"),
                What::File(_) => t!("Файлы", "Files"),
            };
            if name != was {
                y += HEAD + if y > 0.0 && !was.is_empty() { 4.0 } else { 0.0 };
                (row.head, was) = (Some(name), name);
            }
            row.y = y;
            y += NEXT;
        }
        l.seek.rows = rows;
    }

    /// Длина списка, как она есть сейчас.
    pub(super) fn seek_long(&self) -> f32 {
        let l = &self.launch;
        l.seek.rows.last().map_or(l.list.len().div_ceil(COLS) as f32 * STEP.1 - (STEP.1 - CELL.1), |r| r.y + ROW)
    }

    /// Пришли файлы на вопрос `n`. Ответы на прежние вопросы не нужны.
    pub(super) fn seek_heard(&mut self, v: &Value) {
        let l = &mut self.launch;
        if !l.held || v["n"].as_u64() != Some(l.seek.n) || l.seek.words.is_empty() {
            return;
        }
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        l.seek.files = v["list"].as_array().into_iter().flatten().map(|f| File { path: text(&f["path"]), name: text(&f["name"]), dir: text(&f["dir"]), pic: text(&f["pic"]) }).filter(|f| !f.path.is_empty() && !f.name.is_empty()).take(6).collect();
        l.seek.wait = 0.0;
        let was = self.seek_seats();
        let picked = self.launch.sel.and_then(|n| if let Item::Row(n) = self.shape().item(n) { self.launch.seek.rows.get(n).map(|r| r.what.clone()) } else { None });
        self.seek_rows();
        let (long, view) = (self.seek_long(), self.launch_view());
        self.launch.roll.fit(long - view);
        // выбран тот же файл, даже если он сменил место; пропал: снова первое в списке
        let (all, rows) = (self.shape(), &self.launch.seek.rows);
        let same = picked.map(|w| rows.iter().position(|r| r.what == w).map_or(0, |n| all.all() - all.rows + n));
        self.launch.sel = same.or(self.launch.sel).or(Some(0)).filter(|_| all.all() > 0);
        self.seek_flow(&was, 0);
        self.live = true;
    }

    /// Где сейчас строки: от верха видимой части списка.
    pub(super) fn seek_seats(&self) -> Vec<(What, f32)> {
        let l = &self.launch;
        l.seek.rows.iter().map(|w| (w.what.clone(), w.y - l.roll.x() + Slide::now(&w.slide, self.now).0 .1)).collect()
    }

    /// Прежние строки переезжают на новые места, новые появляются волной снизу. `first`: какие они по счёту в этой волне.
    pub(super) fn seek_flow(&mut self, was: &[(What, f32)], first: usize) {
        if self.still {
            return;
        }
        let (now, view) = (self.now, self.launch_view());
        let l = &mut self.launch;
        let (shift, mut wave) = (l.roll.x(), first);
        for row in &mut l.seek.rows {
            let to = row.y - shift;
            if to > view {
                break;
            }
            let from = was.iter().find(|w| w.0 == row.what).map(|w| w.1).filter(|y| *y > -ROW && *y < view);
            row.slide = match from {
                Some(y) => Slide::new((0.0, y), (0.0, to), now, 0.26, 1.0),
                None => {
                    wave += 1;
                    Slide::new((0.0, to + 12.0), (0.0, to), now + (wave.min(9) as f64 - 1.0) * 0.022, 0.34, 0.0)
                }
            };
        }
        l.until = l.until.max(now + 0.56);
    }

    // ---------- дела ----------

    /// Enter или щелчок по месту `n`. `other`: вместе с Ctrl или правой кнопкой.
    pub(super) fn launch_run(&mut self, n: usize, other: bool) {
        match self.shape().item(n) {
            Item::App(a) => {
                if let Some(i) = self.launch.list.get(a).copied() {
                    self.launch_start(i);
                }
            }
            Item::Answer => self.seek_answer(),
            Item::Row(n) => {
                let Some(what) = self.launch.seek.rows.get(n).map(|r| r.what.clone()) else { return };
                match what {
                    What::Win(h) => {
                        self.ask(json!({"t": "start", "do": "window", "h": h}));
                        self.launch_close(true);
                    }
                    What::File(path) => {
                        self.ask(json!({"t": "seek", "do": if other { "reveal" } else { "open" }, "path": path}));
                        self.launch_close(true);
                    }
                    What::Page(n) => self.seek_page(PAGES[n].go),
                    What::Set(n) => {
                        self.launch_close(false);
                        self.looks_put(n);
                    }
                    What::Clip(id) => {
                        // запись снова в буфере, а клавиатура у прежнего окна: осталось вставить
                        self.ask(json!({"t": "clip", "do": "put", "id": id}));
                        self.launch_close(false);
                    }
                }
            }
        }
    }

    fn seek_page(&mut self, go: Go) {
        match go {
            Go::Win(page) => self.ask(json!({"t": "seek", "do": "page", "page": page})),
            Go::Boot | Go::Tasks => self.ask(json!({"t": "tasks", "boot": go == Go::Boot})),
            Go::Isle(tab) => {
                self.launch.keep = false;
                self.show(tab);
                // открыли с клавиатуры, и курсора здесь может не быть вовсе: сам он тогда не свернётся
                return self.later(Due::Forget, 10.0);
            }
        }
        self.launch_close(true);
    }

    fn seek_answer(&mut self) {
        let Some(a) = self.launch.seek.answer.clone() else { return };
        match a.act {
            Act::Copy(text) => {
                self.ask(json!({"t": "seek", "do": "copy", "text": text}));
                self.launch.seek.copied = true;
                // видно, что скопировано, и сразу назад: вставлять
                self.later(Due::Own(Part::Launch, DONE), 0.65);
            }
            Act::Wait(secs, name) => {
                self.launch_close(false);
                self.start(secs, &name);
            }
            Act::Focus(work, rest) => {
                self.launch_close(false);
                self.focus_keep(work, rest);
                self.focus_go();
            }
            Act::Rates(Stage::Wait) => {}
            Act::Rates(stage) => {
                if stage == Stage::Off {
                    self.store("rates", json!(true));
                }
                self.rates_ask();
                let q = self.launch.find.string();
                self.seek_say(q.trim());
            }
            Act::Code(text) => {
                self.launch.keep = false;
                self.code_show(text);
                // открыли с клавиатуры: курсора здесь может не быть вовсе
                self.later(Due::Forget, 20.0);
            }
            Act::Note(note) => {
                self.launch_close(false);
                // видно, как заметка легла в список, и островок закрывается сам
                self.jot_put(note, 0.3);
                self.show(Tab::Jot);
                self.later(Due::Leave, 2.6);
            }
        }
    }

    /// «Пуск» закрыли: поиск файлов больше не нужен.
    pub(super) fn seek_off(&mut self) {
        if std::mem::take(&mut self.launch.seek.on) {
            self.ask(json!({"t": "seek", "do": "off"}));
            // забываем, когда страница уже погасла
            self.later(Due::Own(Part::Launch, CLEAN), 0.7);
        }
        self.launch.seek.words.clear();
        self.launch.seek.n += 1;
    }

    pub(super) fn seek_clean(&mut self) {
        let s = &mut self.launch.seek;
        (s.files, s.rows, s.answer, s.last) = Default::default();
        self.launch.find.set("");
        self.pics.keep(|id| !id.starts_with("find:"));
    }

    // ---------- рисунок ----------

    /// Ответ стоит над списком и вместе с ним не едет. `a`: место шириной 384. Возвращает, сколько он занял.
    pub(super) fn seek_top(&mut self, p: &mut Paint, a: R) -> f32 {
        let typed = !self.launch.power;
        let on = self.launch.seek.answer.is_some();
        let room = TOPS * self.ui.tw(PANEL, 4, on as u8 as f32, 0.3, OUT);
        let seen = self.ui.tw(PANEL, 5, (on && typed) as u8 as f32, 0.2, EASE);
        let up = self.ui.tw(PANEL, 6, if on { 0.0 } else { 10.0 }, 0.4, OUT);
        if seen <= 0.004 {
            return room;
        }
        let Some(s) = self.launch.seek.last.clone() else { return room };
        let (now, was, deaf) = (self.now, p.alpha, self.ui.deaf);
        let (key, copied) = (Key(Part::Launch, "sum", 0), self.launch.seek.copied);
        self.ui.deaf |= !on || !typed;
        p.alpha = was * seen;
        let a = r(a.x, a.y, a.w, TOPS - 6.0);
        self.ui.hit(a, key, Kind::Push);
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.98));
        let lit = self.ui.lit(key, 1, self.launch.sel == Some(0));
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(r(a.x, a.y + up, a.w, a.h), 16.0, mix(mix(FAINT, 0xffffff24, hot), FILL, lit));
        // справа две строки: второе значение и что сделает Enter
        let wait = !matches!(s.act, Act::Copy(_));
        let lap = matches!(s.act, Act::Focus(..));
        let name = if let Act::Wait(_, name) = &s.act { name.as_str() } else { "" };
        let hint = match () {
            _ if copied => t!("Скопировано", "Copied"),
            _ if !wait => t!("Enter скопирует", "Enter copies"),
            _ if s.act == Act::Rates(Stage::Off) => t!("Enter спросит cbr.ru", "Enter asks cbr.ru"),
            _ if s.act == Act::Rates(Stage::Wait) => t!("Спрашиваю", "Asking"),
            _ if s.act == Act::Rates(Stage::Miss) => t!("Enter спросит ещё раз", "Enter asks again"),
            _ if matches!(s.act, Act::Note(..)) => t!("Enter запишет", "Enter saves"),
            _ if matches!(s.act, Act::Code(..)) => t!("Enter покажет", "Enter shows it"),
            _ => match (lap, self.timer.is_some(), self.focusing().is_some()) {
                (false, true, false) => t!("Enter заменит идущий", "Enter replaces the running one"),
                (false, _, true) => t!("Enter заменит фокус", "Enter replaces focus"),
                (true, true, false) => t!("Enter заменит таймер", "Enter replaces the timer"),
                (true, _, true) => t!("Enter начнёт заново", "Enter starts over"),
                _ => t!("Enter запустит", "Enter starts it"),
            },
        };
        let hint = if name.is_empty() { hint.to_string() } else { format!("{name} · {hint}") };
        let unit = TEXT.size(150);
        let tail = if s.unit.is_empty() { 0.0 } else { p.exact(&s.unit, unit) + 7.0 };
        // «10:00 каждое воскресенье» важнее длинного текста: он уступает место и кончается многоточием
        let most = if matches!(s.act, Act::Note(..) | Act::Code(..)) { (a.w - 104.0 - tail).clamp(96.0, 210.0) } else { 210.0 };
        let side = if s.also.is_empty() { 0.0 } else { p.exact(&s.also, TEXT) }.max(p.exact(&hint, HINT)).min(most) + 2.0;
        let (right, y) = (a.right() - 14.0, a.mid().1);
        let line = |p: &mut Paint, t: &str, s: S, y: f32, c: C| p.drift(t, S { align: Align::Right, ..s }, r(right - side, y - 9.0, side, 18.0), up, c);
        let ink = if copied { GOOD } else { fade(DIM, 0.35 + 0.65 * lit) };
        if s.also.is_empty() {
            line(p, &hint, HINT, y - 0.5, ink);
        } else {
            line(p, &s.also, TEXT, y - 9.0, if wait { INK } else { DIM });
            line(p, &hint, HINT, y + 9.0, ink);
        }
        // число во всю свободную ширину, длинное мельче
        let free = a.w - 28.0 - side - 12.0 - tail;
        let big = [300, 250, 210, 170, 140].into_iter().map(|n| TEXT.size(n).bold().num().show()).find(|s2| draw::wide(p, &s.big, *s2) <= free).unwrap_or(TEXT.size(120).bold().num().show());
        let w = draw::roll(p, &self.launch.seek.digits, big, now, (a.x + 14.0, y), up, if lap { self.look.main } else if wait && !matches!(s.act, Act::Rates(_)) { AMBER } else { INK });
        self.live |= self.launch.seek.digits.busy(now);
        if tail > 0.0 {
            // подпись единицы стоит на той же линии, что и число
            p.drift(&s.unit, unit, r(a.x + 21.0 + w, y - 10.0 + big.size as f32 * 0.012 - 1.8, tail + 10.0, 20.0), up, DIM);
        }
        p.pop();
        (p.alpha, self.ui.deaf) = (was, deaf);
        room
    }

    /// На сколько список сейчас выше обычного и насколько видна строка окон под ним.
    pub(super) fn seek_more(&mut self) -> (f32, f32) {
        let on = !self.launch.power && !self.launch.find.string().trim().is_empty();
        let k = self.ui.tw(PANEL, 7, on as u8 as f32, 0.3, OUT);
        (MORE * k, self.ui.tw(PANEL, WINS, 1.0 - on as u8 as f32, 0.2, EASE))
    }

    /// Строки под программами. `view`: видимая часть списка, `shift`: на сколько он прокручен.
    pub(super) fn seek_draw(&mut self, p: &mut Paint, view: R, shift: f32) {
        let file = matches!(self.launch.sel.map(|n| self.shape().item(n)), Some(Item::Row(n)) if matches!(self.launch.seek.rows.get(n), Some(Row { what: What::File(_), .. })));
        let tip = self.ui.tw(PANEL, 9, file as u8 as f32, 0.25, EASE);
        let rows = std::mem::take(&mut self.launch.seek.rows);
        let first = self.shape().all();
        for (n, row) in rows.iter().enumerate() {
            let top = row.y - shift - if row.head.is_some() { HEAD } else { 0.0 };
            if top > view.h || row.y - shift + ROW < -12.0 {
                continue;
            }
            self.seek_row(p, n, row, r(view.x, view.y + row.y - shift, view.w, ROW), view, self.launch.sel == Some(first + n));
            if let (Some(_), What::File(_), true) = (row.head, &row.what, tip > 0.004) {
                p.text(t!("Ctrl + Enter: в папке", "Ctrl + Enter: in folder"), HINT.right(), r(view.right() - 170.0, view.y + top + 1.0, 160.0, 18.0), fade(DIM, tip));
            }
        }
        self.launch.seek.rows = rows;
        // ничего нет и ждать больше нечего
        let none = self.launch.list.is_empty() && self.launch.seek.rows.is_empty() && self.launch.seek.answer.is_none();
        if none && (self.launch.all.is_empty() || self.now >= self.launch.seek.wait) {
            let t = if self.launch.all.is_empty() { t!("Собираю список программ", "Collecting the list of apps") } else { t!("Ничего не нашлось", "Nothing found") };
            p.text(t, TEXT.mid(), r(view.x, view.y + 43.1, view.w, 17.0), DIM);
        }
    }

    fn seek_row(&mut self, p: &mut Paint, n: usize, row: &Row, a: R, view: R, sel: bool) {
        let ((_, by), seen) = Slide::now(&row.slide, self.now);
        let (was, key) = (p.alpha, Key(Part::Launch, "row", n));
        self.ui.hit(cut(r(a.x, a.y + by, a.w, a.h), view), key, Kind::Push);
        let (hot, lit, k) = (self.ui.warm(key), self.ui.lit(key, 1, sel), self.ui.sink(key, 0.98));
        p.alpha = was * seen;
        if let Some(head) = row.head {
            p.drift(head, HINT, r(a.x + 10.0, a.y - HEAD + 1.0, 200.0, 18.0), by, DIM);
        }
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(r(a.x, a.y + by, a.w, a.h), 11.0, mix(fade(FAINT, hot), FILL, lit));
        let mid = (a.x + 20.0, a.y + a.h / 2.0 + by);
        match row.what {
            What::Page(n) => {
                let own = !matches!(PAGES[n].go, Go::Win(_));
                p.fill(r(mid.0 - 12.0, mid.1 - 12.0, 24.0, 24.0), 7.5, if own { fade(self.look.shelf, 0.32) } else { FILL });
                p.icon(PAGES[n].icon, r(mid.0 - 8.0, mid.1 - 8.0, 16.0, 16.0), INK, 1.7);
            }
            What::Set(n) => self.looks_badge(p, r(mid.0 - 12.0, mid.1 - 12.0, 24.0, 24.0), n),
            What::Clip(_) => {
                p.fill(r(mid.0 - 12.0, mid.1 - 12.0, 24.0, 24.0), 7.5, fade(self.look.shelf, 0.32));
                p.icon(crate::isle::clip::BOARD, r(mid.0 - 8.0, mid.1 - 8.0, 16.0, 16.0), INK, 1.7);
            }
            _ => match self.pics.at(p, &row.pic, 22.0) {
                Some(b) => super::badge(p, &b, mid, 22.0, 0.0, by == 0.0 && k == 1.0),
                None => p.icon(SHEET, r(mid.0 - 9.0, mid.1 - 9.0, 18.0, 18.0), DIM, 1.6),
            },
        }
        let side = if row.sub.is_empty() { 0.0 } else { (p.exact(&row.sub, HINT) + 1.0).min(130.0) };
        p.drift(&row.name, TEXT, r(a.x + 41.0, a.y, a.w - 41.0 - 12.0 - side - if side > 0.0 { 12.0 } else { 0.0 }, a.h - 1.0), by, INK);
        if side > 0.0 {
            p.drift(&row.sub, HINT, r(a.right() - 12.0 - side, a.y, side + 0.5, a.h - 0.5), by, DIM);
        }
        p.pop();
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub(super) fn seek_report(&self) -> Value {
        let s = &self.launch.seek;
        json!({
            "n": s.n, "on": s.on, "copied": s.copied, "files": s.files.len(), "view": self.launch_view(),
            "answer": s.answer.as_ref().map(|a| json!({
                "big": a.big, "unit": a.unit, "also": a.also, "sure": a.sure,
                "copy": if let Act::Copy(t) = &a.act { t.as_str() } else { "" },
                "secs": if let Act::Wait(n, _) = a.act { n } else { 0 },
                "focus": if let Act::Focus(w, r) = a.act { json!([w, r]) } else { Value::Null },
                "name": if let Act::Wait(_, t) = &a.act { t.as_str() } else { "" },
                "note": if let Act::Note(t) = &a.act { t.text.as_str() } else { "" },
            })),
            "rows": s.rows.iter().map(|r| json!({"kind": match r.what { What::Win(_) => "win", What::Page(_) => "page", What::File(_) => "file", What::Clip(_) => "clip", What::Set(_) => "set" }, "name": r.name, "sub": r.sub, "head": r.head, "y": r.y})).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big(q: &str) -> String {
        answer(q).map_or("-".into(), |a| format!("{} {}", a.big, a.unit).trim().replace(['\u{a0}', '\u{202f}'], " "))
    }

    #[test]
    fn answers() {
        for (q, want) in [
            ("1290*12", "15 480"), ("15% от 2400", "360"), ("корень 144", "12"), ("таймер 10", "10:00"), ("10 мин", "10:00"), ("час", "1:00:00"), ("таймер 1:30", "1:30"),
            // забыли переключить раскладку
            ("nfqvth 10", "10:00"), ("10 vby", "10:00"), ("rjhtym 144", "12"), ("15% jn 2400", "360"), ("72 а шт с", "22,2 °C"), ("7,5*2", "15"), ("7.5*2", "15"),
        ] {
            assert_eq!(big(q), want, "{q}");
        }
        for q in ["", "chrome", "хром", "7-zip", "3d", "3d viewer", "word 2016", "1/0", "2048", "/", "блокнот", "office 365", "а", "c++", "что такое 5", "2024-05"] {
            assert_eq!(big(q), "-", "{q}");
        }
    }

    /// Любая чушь: без паник и сразу.
    #[test]
    fn nonsense() {
        let since = std::time::Instant::now();
        for q in ["9".repeat(400), "(".repeat(300), "1+".repeat(200) + "1", "😀".repeat(20), "км в ".repeat(50), "1 км в ".repeat(12), "таймер ".repeat(12), "-".repeat(80) + "5", "5%".repeat(40), "корень ".repeat(12) + "4", "2^".repeat(39) + "2", "час ".repeat(20)] {
            for q in [q.clone(), swap(&q), q.chars().rev().collect(), q.chars().take(80).collect(), q.chars().take(39).collect()] {
                answer(&q);
                pages::find(&q.to_lowercase(), |_| true);
            }
        }
        assert!(since.elapsed().as_secs() < 2);
    }

    /// Кому достанется Enter, если нашлась и программа.
    #[test]
    fn certain() {
        for (q, want) in [("5+5", true), ("10 км в милях", true), ("10 км", false), ("час", false), ("таймер 5", true), ("5 мин", true)] {
            assert_eq!(answer(q).map(|a| a.sure), Some(want), "{q}");
        }
    }

    /// Курсы: без разрешения ни одного вопроса наружу, с ним один на всех, а ответ сразу пересчитывает сумму.
    #[test]
    fn rates() {
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let own = log.clone();
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, json!({}).as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false);
        let asked = || log.lock().unwrap().iter().filter(|v| **v == json!({"t": "rates"})).count();
        fn put(i: &mut Isle, q: &str) -> String {
            i.launch.find.set(q);
            i.launch_sift();
            told(i)
        }
        fn told(i: &Isle) -> String {
            i.launch.seek.answer.as_ref().map_or("-".into(), |a| format!("{} {} | {} | {:?}", a.big, a.unit, a.also, a.act).replace('\u{a0}', " "))
        }
        i.show(Tab::Start);
        assert_eq!(put(&mut i, "100 долларов"), "100 $ | Курсы Банка России | Rates(Off)");
        assert_eq!(asked(), 0, "пока не включили, не спрашиваем");
        i.seek_answer();
        assert!(i.flag("rates", false));
        assert_eq!((told(&i).as_str(), asked()), ("100 $ | Курсы Банка России | Rates(Wait)", 1));
        put(&mut i, "100 долларов в евро");
        assert_eq!(asked(), 1, "второй раз не спрашиваем");
        i.heard(&json!({"t": "rates", "state": "ok", "day": "25.12.2026", "list": {"USD": 80.0, "EUR": 100.0}}));
        assert_eq!(told(&i), "80 € | курс на 25 декабря | Copy(\"80\")");
        assert_eq!((put(&mut i, "100 usd"), put(&mut i, "10 йен")), ("8 000 ₽ | курс на 25 декабря | Copy(\"8000\")".into(), "-".into()));
        // опечатка понята, и рядом видно как; Enter при этом остаётся программам
        assert_eq!((put(&mut i, "10 долар"), put(&mut i, "10 доларов в евро")), ("800 ₽ | 10 $, курс на 25 декабря | Copy(\"800\")".into(), "8 € | 10 $, курс на 25 декабря | Copy(\"8\")".into()));
        assert_eq!((put(&mut i, "5 киллограм в грамах"), put(&mut i, "10 долл")), ("5 000 г | 5 кг | Copy(\"5000\")".into(), "800 ₽ | курс на 25 декабря | Copy(\"800\")".into()));
        assert!(put(&mut i, "тамер 5").contains("Таймер на") && !i.launch.seek.answer.as_ref().unwrap().sure);
        assert_eq!((put(&mut i, "долар"), put(&mut i, "3 карты")), ("-".into(), "-".into()));
        // через три часа курсы стареют; ответа нет: показываем прежние, а без них так и говорим
        i.now += 11_000.0;
        assert!(put(&mut i, "100 usd").starts_with("8 000") && asked() == 2);
        i.now += money::LONG + 0.1;
        i.rates_late();
        assert!(told(&i).starts_with("8 000"));
        i.rates_drop();
        i.launch.seek.money.heard(&json!({"state": "net"}), i.now);
        assert_eq!(put(&mut i, "100 usd"), "100 $ | cbr.ru не отвечает | Rates(Miss)");
        i.seek_answer();
        assert_eq!((told(&i).as_str(), asked()), ("100 $ | Курсы Банка России | Rates(Wait)", 3));
        // «Пуск» закрыт: спрашивать не для кого
        i.rates_drop();
        i.shut();
        put(&mut i, "100 usd");
        assert_eq!(asked(), 3);
    }

    /// Ссылка целиком, даже длинная, и любые слова после «qr».
    #[test]
    fn codes() {
        let code = |q: &str| match code_answer(q).map(|a| (a.act, a.also)) {
            Some((Act::Code(t), also)) => format!("{t} | {also}"),
            _ => "-".into(),
        };
        let long = format!("https://example.com/{}", "a".repeat(300));
        assert_eq!(code("https://example.com/a"), "https://example.com/a | example.com/a");
        assert_eq!(code("qr Привет, мир"), "Привет, мир | Привет, мир");
        assert!(code(&long).starts_with(&format!("{long} | example.com/a")));
        assert_eq!(["qr код", "chrome", "2+2"].map(code), ["-"; 3]);
    }

    #[test]
    fn copying() {
        let copy = |q: &str| match answer(q).unwrap().act {
            Act::Copy(t) => t,
            Act::Wait(n, name) => format!("{n} {name}"),
            Act::Focus(..) | Act::Note(..) | Act::Code(..) | Act::Rates(..) => String::new(),
        };
        // без пробелов между тысячами: чтобы вставлялось и в таблицу, и в калькулятор
        assert_eq!([copy("1290*1000"), copy("10/4"), copy("5-10"), copy("таймер 90 сек Пицца")], ["1290000", "2,5", "-5", "90 Пицца"]);
    }

    #[test]
    fn copied_scientific_answer_can_continue() {
        let check = || {
            for q in ["2^64", "2^-64", "-2^64", "1.7976931348623157e308*1"] {
                let first = answer(q).unwrap();
                let Act::Copy(copied) = first.act else { panic!("expected numeric copy") };
                assert!(copied.contains('E'));
                assert!(answer(&copied).is_none());
                let next = answer(&format!("{copied}/2")).unwrap();
                let want = count::show(count::count(&format!("{copied}/2")).unwrap());
                assert_eq!(next.big, want);
                assert!(matches!(next.act, Act::Copy(_)) && next.sure && next.unit.is_empty());
            }
            for invalid in ["1e2kg+1", "1e+*2", "1e309+1", "1e2e3+1"] {
                assert!(answer(invalid).is_none(), "{invalid}");
            }
        };
        check();
        crate::lang::english(check);
    }

    #[test]
    fn scientific_boundary_answer_native_fit() {
        let check = || {
            let Some(mut p) = Paint::off((384.0, 80.0), 2.0) else { return };
            let first = answer("1.7976931348623157e308*1").unwrap();
            let Act::Copy(copied) = first.act else { panic!("expected numeric copy") };
            assert_eq!(count::count(&format!("{copied}/2")), Some(f64::MAX / 2.0));
            let next = answer(&format!("{copied}/2")).unwrap();
            assert!(matches!(next.act, Act::Copy(_)));
            let hint = t!("Enter скопирует", "Enter copies");
            let side = p.exact(hint, HINT).min(210.0) + 2.0;
            let free = 384.0 - 28.0 - side - 12.0;
            assert!(draw::wide(&mut p, &first.big, TEXT.size(120).bold().num().show()) <= free, "{}", first.big);
        };
        check();
        crate::lang::english(check);
    }

    #[test]
    fn asking() {
        assert!(words("до").is_empty() && words("а б").is_empty());
        assert_eq!(words("отчёт 7"), [vec!["отчёт".to_string(), "jnx`n".into()], vec!["7".into()]]);
        assert!(fits("Отчет за май 7.docx", &words("отчёт 7")) && fits("Отчёт 7.docx", &words("jnxtn")));
        assert!(!fits("Отчёт.docx", &words("отчёт 7")) && !fits("Отчёт.docx", &[]));
        assert_eq!(["yfgjvyb d 18^30", "18:30", "2^100", "^30", "18^"].map(turned), ["напомни в 18:30", "18:30", "2^100", "^30", "18^"].map(String::from));
        assert!(answer("99999999^99999").is_none());
    }

    /// Стрелки проходят весь список подряд, и нигде не застревают.
    #[test]
    fn arrows() {
        let go = |s: Shape, down: bool, mut n: usize| {
            let mut way = vec![n];
            loop {
                let to = s.line(n, down);
                if to == n {
                    return way;
                }
                n = to;
                way.push(n);
            }
        };
        let s = Shape { answer: true, apps: 7, rows: 3 };
        assert_eq!((s.all(), s.item(0), s.item(1), s.item(7), s.item(8)), (11, Item::Answer, Item::App(0), Item::App(6), Item::Row(0)));
        assert_eq!(go(s, true, 0), [0, 1, 6, 8, 9, 10]);
        assert_eq!(go(s, false, 10), [10, 9, 8, 6, 1, 0]);
        assert_eq!(go(s, true, 4), [4, 7, 8, 9, 10], "под последней плиткой пусто: на последнюю в ряду");
        // только программы: как было до строк
        let s = Shape { answer: false, apps: 12, rows: 0 };
        assert_eq!((go(s, true, 1), go(s, true, 4), go(s, false, 11)), (vec![1, 6, 11], vec![4, 9, 11], vec![11, 6, 1, 0]));
        // только строки и только ответ
        assert_eq!(go(Shape { answer: false, apps: 0, rows: 3 }, true, 0), [0, 1, 2]);
        assert_eq!(go(Shape { answer: true, apps: 0, rows: 2 }, false, 2), [2, 1, 0]);
        assert_eq!(go(Shape { answer: true, apps: 0, rows: 0 }, true, 0), [0]);
        assert_eq!(Shape { answer: false, apps: 0, rows: 0 }.line(0, true), 0);
    }
}
