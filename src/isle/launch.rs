//! «Пуск»: поиск, программы, открытые окна, питание.
//! Что и в каком порядке показать, решает `launch_sift`, и только когда что-то сменилось: кадр берёт готовый список и рисует видимые строки.
use super::ui::fade;
use super::*;
use crate::field::Field;
use crate::lang::L;
use crate::paint::{r, Align, R, S, TEXT};
use seek::Item;
use std::cmp::Reverse;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

mod count;
mod english;
mod money;
mod pages;
mod seek;
mod slip;
pub(super) mod towns;
pub(super) mod units;
mod wait;
pub(super) mod again;
pub(super) mod when;

const NAME: S = TEXT.size(110).mid();

/// Сетка: пять в ряд, видно два ряда. Шаг вправо и вниз больше самой плитки на промежуток.
const COLS: usize = 5;
const CELL: (f32, f32) = (73.6, 66.0);
const STEP: (f32, f32) = (77.6, 70.0);
const VIEW: f32 = 136.0;

const OFF: &str = "M12 4v7M7.5 6.8a7 7 0 1 0 9 0";
const BAR: &str = "M12 4v8M8.5 7.5 12 4l3.5 3.5Q3.5 15.5 17 5 2";
/// Кнопки питания: что просим у программы, подпись, значок.
const POWERS: [(&str, L, &str); 5] = [
    ("lock", L("Блокировка", "Lock"), "Q5.5 11 13 9 2.5M8.5 11V8a3.5 3.5 0 0 1 7 0v3"),
    ("sleep", L("Сон", "Sleep"), "M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z"),
    ("restart", L("Перезагрузка", "Restart"), "M19 12a7 7 0 1 1-2-4.9L19.5 9.5M19.5 5v4.5H15"),
    ("off", L("Выключение", "Shut down"), OFF),
    ("real", L("Пуск Windows", "Windows Start"), "M5 5h6v6H5zM13 5h6v6h-6zM5 13h6v6H5zM13 13h6v6h-6z"),
];

/// Дела на потом.
const BLINK: u8 = 0;
const GONE: u8 = 1;
const BLUR: u8 = 2;
const REAL: u8 = 3;
/// Передумали подтверждать: 4 для перезагрузки, 5 для выключения.
const SURE: u8 = 4;

/// Пока человек ничего не закрепил сам, показываем самое ходовое из того, что у него стоит. Звёздочка: дальше что угодно.
const COMMON: [&[&str]; 12] = [
    &["file explorer", "проводник"],
    &["google chrome", "yandex", "яндекс браузер", "яндекс.браузер", "яндекс-браузер", "яндексбраузер", "firefox", "opera*"],
    &["microsoft edge"],
    &["telegram*"],
    &["discord"],
    &["steam"],
    &["spotify", "яндекс музыка"],
    &["visual studio code"],
    &["notepad", "блокнот"],
    &["calculator", "калькулятор"],
    &["settings", "параметры"],
    &["terminal", "терминал"],
];

/// Едет со старого места на новое.
#[derive(Clone, Copy)]
pub struct Slide {
    by: (f32, f32),
    at: f64,
    long: f32,
    /// Насколько видна в начале пути.
    seen: f32,
}

impl Slide {
    /// None: места совпали, ехать некуда.
    pub fn new(from: (f32, f32), to: (f32, f32), now: f64, long: f32, seen: f32) -> Option<Slide> {
        let by = (from.0 - to.0, from.1 - to.1);
        (by.0.abs() + by.1.abs() > 0.05).then_some(Slide { by, at: now, long, seen })
    }
    /// Сдвиг от нового места и насколько видна.
    pub fn now(s: &Option<Slide>, now: f64) -> ((f32, f32), f32) {
        let Some(s) = s else { return ((0.0, 0.0), 1.0) };
        let k = bend(OUT, ((now - s.at) / s.long as f64) as f32);
        ((s.by.0 * (1.0 - k), s.by.1 * (1.0 - k)), s.seen + (1.0 - s.seen) * k)
    }
}

struct App {
    id: String,
    name: String,
    /// Имя маленькими буквами: по нему ищем.
    low: String,
    /// Имя значка в `Isle::pics`.
    pic: String,
    /// Сколько раз запускали отсюда.
    used: u64,
    pin: bool,
    slide: Option<Slide>,
}

struct Win {
    h: i64,
    title: String,
    pic: String,
}

/// Закреплённую несут мышью: какую, за какую её точку и где сейчас курсор.
struct Drag {
    app: usize,
    hold: (f32, f32),
    at: (f32, f32),
}

#[derive(Default)]
pub struct Launch {
    /// Клавиатура сейчас у «Пуска».
    pub held: bool,
    /// Вперёд сейчас выйдет запущенное: прежнее окно не возвращать.
    keep: bool,
    /// Клавиатуру забрало другое окно.
    away: bool,
    /// Когда закрылся.
    gone: f64,
    all: Vec<App>,
    /// Что показано, по порядку: номера в `all`.
    list: Vec<usize>,
    /// Сколько первых в `list` закреплены и их можно переставлять. При поиске 0.
    pins: usize,
    sel: Option<usize>,
    find: Field,
    /// Поле ведут мышью; true: выделяют словами, двойным щелчком.
    pick: Option<bool>,
    tapped: f64,
    power: bool,
    sure: [bool; 2],
    wins: Vec<Win>,
    roll: ui::Roller,
    /// Когда открылся: программы появляются по очереди.
    enter: f64,
    /// До какого времени что-то едет.
    until: f64,
    /// Кого запускают и с какого времени: значок взлетает.
    go: Option<(usize, f64)>,
    /// Едет поверх остальных.
    top: Option<usize>,
    drag: Option<Drag>,
    /// Ответ первой строкой и строки под программами.
    seek: seek::Seek,
}

/// Где плитка номер `n` от начала списка.
fn slot(n: usize) -> (f32, f32) {
    ((n % COLS) as f32 * STEP.0, (n / COLS) as f32 * STEP.1)
}

/// Общая часть двух прямоугольников: за краем списка нажимать нельзя.
pub fn cut(a: R, b: R) -> R {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    r(x, y, (a.right().min(b.right()) - x).max(0.0), (a.bottom().min(b.bottom()) - y).max(0.0))
}

/// Забыли переключить раскладку: «сркщьу» это chrome.
fn swap(q: &str) -> String {
    const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
    const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";
    let to = |c: char, a: &str, b: &str| a.chars().position(|x| x == c).and_then(|n| b.chars().nth(n));
    q.chars().map(|c| to(c, RU, EN).or_else(|| to(c, EN, RU)).unwrap_or(c)).collect()
}

/// Подходит ли название к набранному, тем же умом, каким ищет «Пуск»: чем больше, тем лучше, 0: совсем нет.
/// Длинное это уже не название: сравнивать его со всем списком на каждую букву слишком долго.
pub(super) fn fits(name: crate::lang::L, also: &str, q: &str) -> u32 {
    let q = q.trim().to_lowercase().replace('ё', "е");
    if q.is_empty() || q.chars().count() > pages::LONG { 0 } else { pages::rate(name, also, &q) }
}

/// То же для имени, которое человек придумал сам: второго языка у него нет.
pub(super) fn holds(name: &str, q: &str) -> bool {
    let same = |t: &str| t.trim().to_lowercase().replace('ё', "е");
    let (name, q) = (same(name), same(q));
    !q.is_empty() && (name.contains(&q) || name.contains(&swap(&q)))
}

/// 3: имя начинается с `q`, 2: с него начинается слово, 1: встречается где-то внутри.
fn matches(low: &str, q: &str) -> u32 {
    match low.find(q) {
        None => 0,
        Some(0) => 3,
        Some(n) if low[..n].ends_with(|c: char| c.is_whitespace() || "(«\".-".contains(c)) => 2,
        Some(_) => 1,
    }
}

/// Порядок программ: номера и сколько первых закреплены.
fn order(all: &[App], pins: &[String], q: &str) -> (Vec<usize>, usize) {
    if !q.is_empty() {
        let other = swap(q);
        // при равном совпадении раскладка, в которой набрали, важнее
        let rate = |a: &App| Some(matches(&a.low, q) * 2).map(|n| n + (n > 0) as u32).max(Some(matches(&a.low, &other) * 2)).unwrap_or(0);
        let mut found: Vec<_> = all.iter().enumerate().map(|(n, a)| (rate(a), n)).filter(|x| x.0 > 0).collect();
        found.sort_by_key(|&(k, n)| (Reverse(k), Reverse(all[n].used), all[n].name.encode_utf16().count()));
        return (found.into_iter().take(20).map(|x| x.1).collect(), 0);
    }
    let mut list: Vec<usize> = pins.iter().filter_map(|id| all.iter().position(|a| a.id == *id)).collect();
    let count = list.len();
    let rest: Vec<usize> = (0..all.len()).filter(|&n| !pins.contains(&all[n].id)).collect();
    let mut often: Vec<usize> = rest.iter().copied().filter(|&n| all[n].used > 0).collect();
    often.sort_by_key(|&n| Reverse(all[n].used));
    often.truncate(COLS);
    list.extend(&often);
    list.extend(rest.into_iter().filter(|n| !often.contains(n)));
    (list, count)
}

/// Как набрано не нашлось ничего: прощаем опечатки. Из одинаково похожих имён верим тому, что открывают чаще.
fn slips(all: &[App], q: &str) -> Vec<usize> {
    let mut often: Vec<&App> = all.iter().collect();
    often.sort_by_key(|a| Reverse(a.used));
    let mend = |q: &str| slip::mend(q, often.iter().map(|a| a.low.as_str()));
    mend(q).or_else(|| mend(&swap(q))).map_or(Vec::new(), |q| order(all, &[], &q).0)
}

/// Закреплённые после перестановки. Те, которых в списке нет (папка, программа, которую удалили), остаются на своих местах.
fn placed(pins: &[String], here: &[String]) -> Vec<String> {
    let mut new = here.iter();
    pins.iter().map(|p| if here.contains(p) { new.next().unwrap_or(p) } else { p }.clone()).collect()
}

/// По алфавиту, как это делал браузер: знаки, цифры, буквы; `ru`: кириллица раньше латиницы.
fn letters(low: &str, ru: bool) -> Vec<(u8, u32)> {
    const SIGNS: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    low.chars()
        .map(|c| match c {
            c if c.is_whitespace() => (0, 0),
            '0'..='9' => (2, c as u32),
            'ё' => (3 + !ru as u8, 'е' as u32),
            'а'..='я' => (3 + !ru as u8, c as u32),
            c if c.is_alphabetic() => (3 + ru as u8, c as u32),
            c => (1, SIGNS.chars().position(|s| s == c).map_or(c as u32 + 99, |n| n as u32)),
        })
        .collect()
}

impl Isle {
    /// Сообщения `hotkey`, `apps`, `wins`, `nodock`, `pins`, `found`.
    pub(super) fn launch_heard(&mut self, v: &Value) {
        let list = || v["list"].as_array().into_iter().flatten();
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        match v["t"].as_str().unwrap_or("") {
            // Win при открытом «Пуске»: системный на миг забирает клавиатуру, и наш мог закрыться сам чуть раньше сообщения
            "hotkey" => {
                if self.launch.held || v["win"] == true && self.now - self.launch.gone < 0.4 {
                    self.launch_close(false);
                } else {
                    self.show(Tab::Start);
                }
            }
            "apps" => {
                let ru = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x19;
                let mut all: Vec<App> = list()
                    .map(|a| (text(&a["id"]), text(&a["name"])))
                    .filter(|(id, name)| !id.is_empty() && !name.is_empty())
                    .map(|(id, name)| App { low: name.to_lowercase(), pic: format!("app:{id}"), id, name, used: 0, pin: false, slide: None })
                    .collect();
                all.sort_by_cached_key(|a| letters(&a.low, ru));
                self.launch.all = all;
                self.launch_share();
                let was = self.launch.sel;
                self.launch_sift();
                if let Some(n) = was.filter(|n| *n > 0 && self.launch.held) {
                    self.launch_pick(n as i32);
                }
            }
            "wins" => self.launch.wins = list().take(7).map(|w| Win { h: w["h"].as_i64().unwrap_or(0), title: text(&w["title"]), pic: text(&w["pic"]) }).collect(),
            "found" => self.seek_heard(v),
            // своя панель не открылась: программа уже вернула панель Windows
            "nodock" => self.set_bar("win"),
            // закрепили в нижней панели
            "pins" => {
                self.store("pins", v["list"].clone());
                if self.launch.held && self.launch.find.text.is_empty() {
                    self.launch_sift();
                }
            }
            _ => {}
        }
    }

    // ---------- открыть и закрыть ----------

    /// Зовётся в конце `go`: открыта ли страница «Пуска». Клавиатуру берём, когда он показан, и отдаём, когда закрыт.
    pub(super) fn launch_scene(&mut self, on: bool) {
        if self.launch.held == on {
            return;
        }
        self.launch.held = on;
        if !on {
            self.launch.gone = self.now;
            [BLINK, GONE, BLUR, seek::DONE, seek::EMPTY].into_iter().for_each(|n| self.never(Due::Own(Part::Launch, n)));
            self.seek_off();
            return self.focus(false, self.launch.keep);
        }
        (self.launch.keep, self.launch.away, self.launch.pick) = (false, false, None);
        self.never(Due::Own(Part::Launch, seek::CLEAN));
        self.seek_clean();
        self.launch_power(false);
        (0..10).for_each(|n| self.ui.put(PANEL, n, if n == seek::WINS { 1.0 } else { 0.0 }));
        self.launch_sift();
        self.launch.enter = self.now;
        self.focus(true, false);
        self.ask(json!({"t": "start", "do": "open"}));
    }

    fn launch_close(&mut self, keep: bool) {
        self.launch.keep = keep;
        self.shut();
    }

    pub(super) fn launch_held(&self) -> bool {
        self.launch.held
    }

    /// Курсор ушёл, а «Пуск» с клавиатурой остаётся: true.
    pub(super) fn launch_stays(&self) -> bool {
        self.launch.held && self.focused(!self.launch.away)
    }

    /// Клавиатуру забрало другое окно: «Пуск» закроется, если её сразу не вернули.
    pub(super) fn launch_blur(&mut self) {
        if self.launch.held {
            self.launch.away = true;
            self.later(Due::Own(Part::Launch, BLUR), 0.12);
        }
    }

    pub(super) fn launch_due(&mut self, n: u8) {
        match n {
            GONE if self.launch.held => self.launch_close(true),
            BLUR if self.launch.held => {
                self.launch.away = !self.launch_stays();
                if self.launch.away {
                    self.launch_close(true);
                }
            }
            REAL => self.ask(json!({"t": "instead", "do": "real"})),
            4 | 5 => self.launch.sure[(n - SURE) as usize] = false,
            // скопировали: пора назад, вставлять
            seek::DONE if self.launch.held => self.launch_close(false),
            seek::CLEAN if !self.launch.held => self.seek_clean(),
            seek::LATE => self.rates_late(),
            // каретка мигает, файлов не дождались: нужен только кадр
            _ => {}
        }
    }

    pub(super) fn launch_step(&mut self, dt: f32) -> bool {
        // без анимаций список сразу на месте
        self.launch.roll.step(if self.still { 1.0 } else { dt }) | (self.now < self.launch.until)
    }

    // ---------- список ----------

    /// Закреплённые программы, как их помнят настройки.
    fn launch_pins(&self) -> Vec<String> {
        if let Some(l) = self.pref("pins").as_array() {
            return l.iter().filter_map(|p| p.as_str().map(String::from)).collect();
        }
        let is = |low: &str, want: &&str| want.strip_suffix('*').map_or(low == *want, |w| low.starts_with(w));
        COMMON.iter().filter_map(|l| self.launch.all.iter().find(|a| l.iter().any(|w| is(&a.low, w)))).map(|a| a.id.clone()).take(10).collect()
    }

    fn launch_set_pins(&mut self, list: Vec<String>) {
        self.store("pins", json!(list));
        self.share();
    }

    /// Нижней панели нужен список закреплённых. Звать и тогда, когда её включили.
    pub(super) fn launch_share(&mut self) {
        if self.bar_mode() == "dock" && self.pref("pins").is_null() && !self.launch.all.is_empty() {
            self.launch_set_pins(self.launch_pins());
        }
    }

    /// Собрать список заново: сменились программы, закреплённые или запрос.
    fn launch_sift(&mut self) {
        let (pins, used) = (self.launch_pins(), self.pref("used").clone());
        let l = &mut self.launch;
        for a in &mut l.all {
            (a.pin, a.slide, a.used) = (pins.contains(&a.id), None, used[&a.id].as_u64().unwrap_or(0));
        }
        let q = l.find.string().trim().to_lowercase();
        (l.list, l.pins) = order(&l.all, &pins, &q);
        (l.enter, l.go, l.top, l.drag) = (-9.0, None, None, None);
        l.roll.home();
        self.seek_sift();
        if !q.is_empty() && self.shape().all() == 0 {
            self.launch.list = slips(&self.launch.all, &q);
            self.seek_slips(&q);
        }
        let (long, view, all) = (self.seek_long(), self.launch_view(), self.shape().all());
        let l = &mut self.launch;
        l.roll.fit(long - view);
        // «10 км» может быть и началом имени: тогда Enter достаётся программе, а до ответа один шаг вверх
        let below = l.seek.answer.as_ref().is_some_and(|a| !a.sure) && !l.list.is_empty();
        l.sel = (!q.is_empty() && all > 0).then_some(below as usize);
        self.live = true;
    }

    /// Запрос сменился: что осталось, переезжает, новое появляется волной снизу.
    fn launch_typed(&mut self) {
        let (apps, rows) = (self.launch_seats(), self.seek_seats());
        self.launch_power(false);
        self.launch_sift();
        if self.still {
            return;
        }
        let (now, view, l) = (self.now, self.launch_view(), &mut self.launch);
        let mut wave = 0;
        for (at, i) in l.list.iter().enumerate() {
            let to = slot(at);
            if to.1 > view {
                break;
            }
            l.all[*i].slide = match apps[*i].filter(|y| y.1 > -CELL.1 && y.1 < view) {
                Some(from) => Slide::new(from, to, now, 0.26, 1.0),
                None => {
                    wave += 1;
                    Slide::new((to.0, to.1 + 12.0), to, now + (wave - 1) as f64 * 0.016, 0.34, 0.0)
                }
            };
        }
        l.until = now + 0.58;
        self.seek_flow(&rows, wave);
    }

    fn launch_pick(&mut self, n: i32) {
        let (all, view, long) = (self.shape(), self.launch_view(), self.seek_long());
        let Some(last) = all.all().checked_sub(1) else { return };
        let n = n.clamp(0, last as i32) as usize;
        let l = &mut self.launch;
        l.sel = Some(n);
        let (from, to) = match all.item(n) {
            // ответ всегда на виду, под ним начало списка
            Item::Answer => (0.0, 0.0),
            Item::App(n) => (slot(n).1, slot(n).1 + CELL.1),
            // вместе с подписью раздела; у последней видно, что дальше ничего нет
            Item::Row(n) => l.seek.rows.get(n).map_or((0.0, 0.0), |r| (r.y - r.head.map_or(0.0, |_| 22.0), (r.y + 36.0).min(long))),
        };
        l.roll.reveal(from, to, view);
    }

    fn launch_power(&mut self, on: bool) {
        (self.launch.power, self.launch.sure) = (on, [false; 2]);
        (0..2).for_each(|n| self.never(Due::Own(Part::Launch, SURE + n)));
    }

    /// Запустить программу номер `n` из `all`: значок взлетает, и «Пуск» закрывается.
    fn launch_start(&mut self, n: usize) {
        let Some(a) = self.launch.all.get_mut(n) else { return };
        a.used += 1;
        let (id, count) = (a.id.clone(), a.used);
        let mut used = self.pref("used").as_object().cloned().unwrap_or_default();
        used.insert(id.clone(), json!(count));
        self.store("used", json!(used));
        self.ask(json!({"t": "start", "do": "launch", "id": id}));
        self.launch.go = Some((n, self.now));
        self.launch.until = self.now + 0.4;
        self.later(Due::Own(Part::Launch, GONE), if self.still { 0.0 } else { 0.17 });
    }

    /// Где сейчас видна каждая программа: от левого верха списка, вместе с прокруткой и движением.
    fn launch_seats(&self) -> Vec<Option<(f32, f32)>> {
        let l = &self.launch;
        let mut out = vec![None; l.all.len()];
        for (n, i) in l.list.iter().enumerate() {
            let ((x, y), (dx, dy)) = (slot(n), Slide::now(&l.all[*i].slide, self.now).0);
            out[*i] = Some((x + dx, y + dy - l.roll.x()));
        }
        out
    }

    /// Закрепить или открепить. Видно, куда программа переехала: соседи расступаются, она летит на своё место.
    fn launch_pin(&mut self, n: usize) {
        let Some(id) = self.launch.all.get(n).map(|a| a.id.clone()) else { return };
        let mut ids = self.launch_pins();
        let on = !ids.contains(&id);
        if on { ids.push(id) } else { ids.retain(|p| *p != id) }
        self.launch_set_pins(ids);
        if !self.launch.find.string().trim().is_empty() {
            self.launch.all[n].pin = on;
            return;
        }
        let was = self.launch_seats();
        self.launch_sift();
        if self.still {
            return;
        }
        let (now, l) = (self.now, &mut self.launch);
        for (at, i) in l.list.iter().enumerate() {
            let (to, me) = (slot(at), *i == n);
            if to.1 > VIEW {
                break;
            }
            let Some(from) = was[*i] else { continue };
            // издалека летит не дольше и не быстрее, чем с соседнего ряда
            let from = (from.0, to.1 + (from.1 - to.1).clamp(-140.0, 200.0));
            l.all[*i].slide = Slide::new(from, to, now, if me { 0.42 } else { 0.32 }, if me { 1.0 } else { 0.6 });
        }
        (l.top, l.until) = (Some(n), now + 0.42);
    }

    // ---------- мышь ----------

    pub(super) fn launch_click(&mut self, k: Key) {
        match k.1 {
            "app" => self.launch_start(k.2),
            "pin" => self.launch_pin(k.2),
            "sum" => self.launch_run(0, false),
            "row" => self.launch_run(self.launch_row(k.2), false),
            "power" => self.launch_power(!self.launch.power),
            "pw" => self.launch_pw(k.2),
            "win" => {
                if let Some(w) = self.launch.wins.get(k.2) {
                    self.ask(json!({"t": "start", "do": "window", "h": w.h}));
                    self.launch_close(true);
                }
            }
            "peek" => {
                self.ask(json!({"t": "taskbar", "do": "peek"}));
                self.launch_close(true);
            }
            _ => {}
        }
    }

    fn launch_pw(&mut self, n: usize) {
        let what = POWERS[n.min(4)].0;
        // перезагрузку и выключение подтверждает второе нажатие
        if let Some(n) = n.checked_sub(2).filter(|n| *n < 2 && !self.launch.sure[*n]) {
            self.launch.sure[n] = true;
            return self.later(Due::Own(Part::Launch, SURE + n as u8), 3.0);
        }
        if what == "real" {
            self.launch_close(false);
            return self.later(Due::Own(Part::Launch, REAL), 0.2);
        }
        self.ask(json!({"t": "start", "do": "power", "id": what}));
        self.launch_close(false);
    }

    /// Правая кнопка.
    pub(super) fn launch_second(&mut self, k: Key) {
        match k.1 {
            "app" | "pin" => self.launch_pin(k.2),
            "row" if matches!(self.launch.seek.rows.get(k.2), Some(r) if matches!(r.what, seek::What::File(_))) => self.launch_run(self.launch_row(k.2), true),
            _ => {}
        }
    }

    /// Какая по счёту во всём списке строка номер `n`.
    fn launch_row(&self, n: usize) -> usize {
        let s = self.shape();
        s.all() - s.rows + n
    }

    /// Закреплённые переставляют мышью: плитка едет за курсором, соседи расступаются.
    pub(super) fn launch_carry(&mut self, k: Key, what: Carry, at: (f32, f32)) {
        // от точки сцены к точке видимой части списка
        let at = (at.0 - (self.stage.0 / 2.0 - 192.0), at.1 - (TOP + 92.0));
        let now = self.now;
        let seats = self.launch_seats();
        let l = &mut self.launch;
        let own = |l: &Launch, app: usize| l.list[..l.pins].iter().position(|i| *i == app);
        match what {
            Carry::Start => {
                if let (Some(_), Some(a)) = (own(l, k.2), seats.get(k.2).copied().flatten()) {
                    l.drag = Some(Drag { app: k.2, hold: (at.0 - a.0, at.1 - a.1), at });
                    l.top = None;
                }
            }
            Carry::Move => {
                let Some(d) = &mut l.drag else { return };
                d.at = at;
                let app = d.app;
                let y = at.1 + l.roll.x();
                let over = (0..l.pins).find(|n| (0.0..VIEW).contains(&at.1) && r(slot(*n).0, slot(*n).1, CELL.0, CELL.1).has(at.0, y));
                let (Some(to), Some(from)) = (over, own(l, app)) else { return };
                if to == from {
                    return;
                }
                l.list.remove(from);
                l.list.insert(to, app);
                if !self.still {
                    let y = l.roll.x();
                    for n in from.min(to)..=from.max(to) {
                        let (i, p) = (l.list[n], slot(n));
                        l.all[i].slide = seats[i].and_then(|was| Slide::new(was, (p.0, p.1 - y), now, 0.26, 1.0));
                    }
                    l.until = now + 0.26;
                }
            }
            // мышь забрали: порядок, который уже на экране, и запоминаем
            Carry::Drop | Carry::Lost => {
                let Some(d) = l.drag.take() else { return };
                if let Some(n) = own(l, d.app).filter(|_| !self.still) {
                    let (from, to) = (floating(&d), slot(n));
                    l.all[d.app].slide = Slide::new(from, (to.0, to.1 - l.roll.x()), now, 0.32, 1.0);
                    (l.top, l.until) = (Some(d.app), now + 0.32);
                }
                let here: Vec<String> = l.list[..l.pins].iter().map(|i| l.all[*i].id.clone()).collect();
                self.launch_set_pins(placed(&self.launch_pins(), &here));
            }
        }
    }

    /// Щелчок колеса прокручивает 100 точек, как в браузере.
    pub(super) fn launch_scroll(&mut self, _k: Key, d: f32) {
        self.launch.roll.turn(-d / 1.2);
    }

    /// Поле поиска ведут мышью: каретка, выделение, двойной щелчок выделяет слово.
    pub(super) fn launch_slid(&mut self, k: Key, x: f32, done: bool) {
        if k.1 != "find" {
            return;
        }
        let Some(mut p) = self.p.take() else { return };
        let (l, x) = (&mut self.launch, x * TYPE);
        match l.pick {
            _ if done => l.pick = None,
            None => {
                l.find.press(&mut p, ui::TYPED, x, false);
                let twice = self.now - l.tapped < 0.5;
                if twice {
                    l.find.pick_word();
                }
                (l.pick, l.tapped) = (Some(twice), self.now);
            }
            Some(false) => l.find.press(&mut p, ui::TYPED, x, true),
            Some(true) => {}
        }
        self.p = Some(p);
    }

    // ---------- клавиатура ----------

    /// Клавиатура приходит, только пока она у островка.
    pub(super) fn launch_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let l = &mut self.launch;
        l.away = false;
        let (typed, sel, power) = (!l.find.text.is_empty(), l.sel, l.power);
        // левее первого найденного ходит уже каретка в поле, а пока она не вернулась в конец, и правее тоже
        let typing = typed && (sel.unwrap_or(0) == 0 && vk == VK_LEFT || !l.find.ended() && vk == VK_RIGHT);
        let arrow = matches!(vk, VK_RIGHT | VK_LEFT | VK_DOWN | VK_UP) && !power && !typing;
        match vk {
            VK_ESCAPE if power => self.launch_power(false),
            VK_ESCAPE if typed => {
                l.find.set("");
                self.launch_typed();
            }
            VK_ESCAPE => self.launch_close(false),
            VK_RETURN => {
                if let Some(n) = sel.filter(|_| !power) {
                    self.launch_run(n, ctrl);
                }
            }
            _ if arrow => {
                let to = match (sel, vk) {
                    (None, _) => 0,
                    (Some(n), VK_DOWN | VK_UP) => self.shape().line(n, vk == VK_DOWN) as i32,
                    (Some(n), _) => n as i32 + if vk == VK_RIGHT { 1 } else { -1 },
                };
                self.launch_pick(to);
            }
            _ => {
                if l.find.key(vk, ctrl, shift) {
                    self.launch_typed();
                }
            }
        }
    }

    pub(super) fn launch_letter(&mut self, c: u16) {
        self.launch.away = false;
        if self.launch.find.letter(c) {
            self.launch_typed();
        }
    }

    // ---------- рисунок ----------

    pub(super) fn start_page(&mut self, p: &mut Paint, a: R) {
        self.launch_search(p, r(a.x, a.y, a.w - 42.0, 34.0));
        let (key, b) = (Key(Part::Launch, "power", 0), r(a.right() - 34.0, a.y, 34.0, 34.0));
        self.ui.hit(b, key, Kind::Push);
        let (hot, on, k) = (self.ui.warm(key), self.ui.tw(key, 0, self.launch.power as u8 as f32, 0.2, EASE), self.ui.sink(key, 0.9));
        p.push(b.mid(), (k, k), (0.0, 0.0));
        p.fill(b, 17.0, mix(mix(FILL, HOT, hot), WARN, on));
        p.icon(OFF, b.grow(-9.0), INK, 1.8);
        p.pop();
        let stage = r(a.x - 8.0, a.y + 42.0, a.w + 16.0, VIEW);
        let (more, wins) = self.seek_more();
        let top = self.seek_top(p, stage);
        self.launch_grid(p, r(stage.x, stage.y + top, stage.w, stage.h + more - top));
        self.launch_powers(p, stage);
        // пока ищут, на месте окон продолжается список
        if wins > 0.004 {
            let (was, deaf) = (p.alpha, self.ui.deaf);
            p.alpha = was * wins;
            self.ui.deaf |= more > 0.0;
            self.launch_wins(p, r(a.x, a.y + 186.0, a.w, 36.0));
            (p.alpha, self.ui.deaf) = (was, deaf);
        }
    }

    fn launch_search(&mut self, p: &mut Paint, a: R) {
        let key = Key(Part::Launch, "find", 0);
        let mut field = std::mem::take(&mut self.launch.find);
        let wait = self.find_box(p, a, key, &mut field, self.launch.held && !self.launch.away, t!("Поиск, пример или таймер", "Search, math or a timer"));
        self.launch.find = field;
        if let Some(wait) = wait {
            self.later(Due::Own(Part::Launch, BLINK), wait);
        }
    }

    fn launch_grid(&mut self, p: &mut Paint, a: R) {
        let on = self.launch.power as u8 as f32;
        let seen = 1.0 - self.ui.tw(PANEL, 0, on, 0.2, EASE);
        let size = 1.0 + 0.05 * self.ui.tw(PANEL, 1, on, 0.35, OUT);
        if seen <= 0.004 {
            return;
        }
        let (was, deaf) = (p.alpha, self.ui.deaf);
        p.alpha = was * seen;
        self.ui.deaf |= self.launch.power;
        if self.launch.roll.long() {
            self.ui.hit(a, Key(Part::Launch, "list", 0), Kind::Scroll);
        }
        p.push(a.mid(), (size, size), (0.0, 0.0));
        p.clip(a);
        let l = &self.launch;
        // прокрутка стоит на целых точках экрана: значки и буквы не мылятся
        let shift = p.snap(l.roll.x());
        let first = (shift / STEP.1).max(0.0) as usize * COLS;
        let last = l.list.len().min(((shift + a.h) / STEP.1).ceil().max(0.0) as usize * COLS);
        let above = l.drag.as_ref().map(|d| d.app).or(l.top);
        for n in first..last {
            let i = self.launch.list[n];
            if above != Some(i) {
                self.launch_cell(p, n, i, shift, a);
            }
        }
        if let Some((n, i)) = above.and_then(|i| Some((self.launch.list.iter().position(|x| *x == i)?, i))) {
            if (first..last).contains(&n) || self.launch.drag.is_some() {
                self.launch_cell(p, n, i, shift, a);
            }
        }
        self.seek_draw(p, a, shift);
        p.unclip();
        p.pop();
        (p.alpha, self.ui.deaf) = (was, deaf);
    }

    /// Плитка программы `i`, которая стоит в списке под номером `n`.
    fn launch_cell(&mut self, p: &mut Paint, n: usize, i: usize, shift: f32, view: R) {
        let (now, was, l) = (self.now, p.alpha, &self.launch);
        let app = &l.all[i];
        let ((dx, dy), seen) = Slide::now(&app.slide, now);
        let ((x, y), drag) = (slot(n), l.drag.as_ref().filter(|d| d.app == i));
        let (mut a, mut by) = (r(view.x + x + dx, view.y + y - shift, CELL.0, CELL.1), dy);
        let mut alpha = seen;
        if n < 10 {
            let (k, down) = self.rise((now - l.enter) as f32, n as f32 * 0.016, 0.45);
            (alpha, by) = (alpha * k, by + down);
        }
        if let Some(d) = drag {
            let f = floating(d);
            (a.x, a.y, by) = (view.x + f.0, view.y + f.1, 0.0);
        }
        let still = by == 0.0 && dx == 0.0 && drag.is_none();
        let (key, off) = (Key(Part::Launch, "app", i), Key(Part::Launch, "pin", i));
        self.ui.hit(cut(a, view), key, if n < l.pins { Kind::Carry } else { Kind::Push });
        self.ui.hit(cut(r(a.right() - 25.0, a.y + 2.0, 22.0, 22.0), view), off, Kind::Push);
        let mine = |k: Option<Key>| k == Some(key) || k == Some(off);
        let down = mine(self.ui.held);
        let over = mine(self.ui.over) && (self.ui.held.is_none() || down) || drag.is_some();
        let sel = l.sel == Some(n + l.seek.answer.is_some() as usize);
        let hot = self.ui.lit(key, 0, over);
        let lit = self.ui.lit(key, 1, sel);
        let to = if drag.is_some() { (1.12, 0.0) } else if down { (0.9, 0.0) } else if over || sel { (1.08, -2.0) } else { (1.0, 0.0) };
        let (mut size, mut up) = (self.ui.tw(key, 2, to.0, 0.35, OUT), self.ui.tw(key, 3, to.1, 0.35, OUT));
        p.alpha = was * alpha;
        let body = r(a.x, a.y + by, a.w, a.h);
        p.fill(body, 12.0, mix(fade(FAINT, hot), FILL, lit));
        let mid = (a.x + a.w / 2.0, a.y + by + ICON);
        if let Some(b) = self.pics.at(p, &app.pic, if to.0 > 1.0 { 32.0 * to.0 } else { 32.0 }) {
            let fly = l.go.filter(|g| g.0 == i && !self.still).map(|g| (now - g.1) as f32);
            if let Some(t) = fly {
                let k = bend(OUT, t / 0.4);
                (size, up) = (size + (1.35 - size) * k, up + (-16.0 - up) * k);
                p.alpha *= 1.0 - bend(EASE, t / 0.3);
            }
            badge(p, &b, (mid.0, mid.1 + up), 32.0 * size, 9.0 * size, still && fly.is_none() && size == to.0);
            p.alpha = was * alpha;
        } else {
            let s = r(mid.0 - 16.0, mid.1 - 16.0, 32.0, 32.0);
            p.fill(s, 9.0, FILL);
            p.text(&app.name.chars().take(1).collect::<String>(), TEXT.size(140).bold().mid(), r(s.x, s.y - 0.6, s.w, s.h), INK);
        }
        caption(p, &app.name, NAME, r(a.x + 3.0, a.y + LABEL, a.w - 6.0, 14.3), by);
        // точка у закреплённой, а под курсором вместо неё кнопка
        let dot = self.ui.tw(key, 4, (app.pin && !over) as u8 as f32, 0.15, EASE);
        p.fill(r(body.right() - 14.0, body.y + 8.0, 5.0, 5.0), 2.5, fade(self.look.shelf, dot));
        let over = over && drag.is_none();
        let (k, size) = (self.ui.lit(off, 0, over), self.ui.tw(off, 1, if over { 1.0 } else { 0.5 }, 0.3, OUT));
        let plus = self.ui.tw(off, 2, !app.pin as u8 as f32, 0.2, EASE);
        if k > 0.004 {
            let b = r(body.right() - 25.0, body.y + 2.0, 22.0, 22.0);
            let ((x, y), hot) = (b.mid(), self.ui.warm(off));
            p.alpha = was * alpha * k;
            p.push((x, y), (size, size), (0.0, 0.0));
            p.fill(b, 11.0, mix(0x3a3a40ff, self.look.shelf, hot));
            let ink = mix(INK, 0x000000ff, hot);
            p.line((x - 4.0, y), (x + 4.0, y), ink, 1.8);
            p.line((x, y - 4.0), (x, y + 4.0), fade(ink, plus), 1.8);
            p.pop();
        }
        p.alpha = was;
    }

    /// Кнопки питания на месте списка.
    fn launch_powers(&mut self, p: &mut Paint, a: R) {
        let on = self.launch.power;
        let seen = self.ui.tw(PANEL, 2, on as u8 as f32, if on { 0.25 } else { 0.2 }, EASE);
        let size = 0.92 + 0.08 * self.ui.tw(PANEL, 3, on as u8 as f32, if on { 0.45 } else { 0.35 }, OUT);
        if seen <= 0.004 {
            return;
        }
        let (was, deaf) = (p.alpha, self.ui.deaf);
        p.alpha = was * seen;
        self.ui.deaf |= !on;
        p.push(a.mid(), (size, size), (0.0, 0.0));
        let five = self.flag("win", false);
        let y = a.y + if five { 7.5 } else { 26.0 };
        for (n, (_, name, shape)) in POWERS.into_iter().enumerate().take(4 + five as usize) {
            let key = Key(Part::Launch, "pw", n);
            let b = if n < 4 {
                r(a.x + 8.0 + 93.75 * n as f32, y, 86.75, 84.0)
            } else {
                let w = p.exact(&name, SMALL) + 48.0;
                r(a.mid().0 - w / 2.0, y + 91.0, w, 30.0)
            };
            self.ui.hit(b, key, Kind::Push);
            let sure = n.checked_sub(2).and_then(|n| self.launch.sure.get(n)) == Some(&true);
            let (hot, red, k) = (self.ui.warm(key), self.ui.tw(key, 0, sure as u8 as f32, 0.2, EASE), self.ui.sink(key, 0.94));
            p.push(b.mid(), (k, k), (0.0, 0.0));
            p.fill(b, if n < 4 { 16.0 } else { 15.0 }, mix(mix(FILL, HOT, hot), WARN, red));
            if n < 4 {
                p.icon(shape, r(b.mid().0 - 10.0, b.y + 20.75, 20.0, 20.0), INK, 1.8);
                p.text(if sure { t!("Точно?", "Sure?") } else { name.t() }, SMALL.mid(), r(b.x, b.y + 47.5, b.w, 15.0), INK);
            } else {
                p.icon(shape, r(b.x + 10.0, b.y + 7.0, 16.0, 16.0), INK, 1.8);
                p.text(&name, SMALL, r(b.x + 34.0, b.y - 1.0, b.w, b.h), INK);
            }
            p.pop();
        }
        p.pop();
        (p.alpha, self.ui.deaf) = (was, deaf);
    }

    /// Открытые окна и, если панели задач нет совсем, кнопка, которая её ненадолго покажет.
    fn launch_wins(&mut self, p: &mut Paint, a: R) {
        let wins = std::mem::take(&mut self.launch.wins);
        let mut name = if wins.is_empty() { t!("Нет открытых окон", "No open windows") } else { t!("Открытые окна", "Open windows") };
        let mut x = a.x;
        for (n, w) in wins.iter().enumerate() {
            let (key, b) = (Key(Part::Launch, "win", n), r(x, a.y + 1.5, 33.0, 33.0));
            self.ui.hit(b, key, Kind::Push);
            let over = self.ui.over == Some(key);
            if over {
                name = &w.title;
            }
            let hot = self.ui.warm(key);
            p.fill(b, 10.0, fade(FILL, hot));
            let (size, up) = (self.ui.tw(key, 0, if over { 1.12 } else { 1.0 }, 0.35, OUT), self.ui.tw(key, 1, if over { -1.0 } else { 0.0 }, 0.35, OUT));
            match self.pics.at(p, &w.pic, if over { 22.0 * 1.12 } else { 22.0 }) {
                Some(pic) => badge(p, &pic, (b.mid().0, b.mid().1 + up), 22.0 * size, 0.0, size == 1.0 || size == 1.12),
                None => p.text(&w.title.chars().take(1).collect::<String>(), TEXT.mid(), r(b.x, b.y - 0.25, b.w, b.h), INK),
            }
            x += 37.0;
        }
        let mut right = a.right();
        if self.bar_mode() == "none" {
            let (key, b) = (Key(Part::Launch, "peek", 0), r(right - 33.0, a.y + 1.5, 33.0, 33.0));
            self.ui.hit(b, key, Kind::Push);
            let hot = self.ui.warm(key);
            p.fill(b, 10.0, fade(FILL, hot));
            p.icon(BAR, b.grow(-7.5), INK, 1.8);
            right -= 37.0;
        }
        p.text(name, TEXT.size(120), r(x + 5.0, a.y - 0.9, right - x - 5.0, a.h), DIM);
        self.launch.wins = wins;
    }

    #[cfg(debug_assertions)]
    pub(super) fn launch_report(&self) -> Value {
        let l = &self.launch;
        json!({
            "list": l.list.iter().map(|i| &l.all[*i].name).collect::<Vec<_>>(), "ids": l.list, "pins": l.pins, "sel": l.sel, "find": l.find.string(), "power": l.power, "sure": l.sure,
            "scroll": l.roll.x(), "away": l.away, "drag": l.drag.is_some(), "all": l.all.len(), "wins": l.wins.len(), "seek": self.seek_report(),
        })
    }
}

/// Подпись под картинкой: посередине, а длинная, как в браузере, от левого края и с многоточием.
pub fn caption(p: &mut Paint, t: &str, s: S, a: R, by: f32) {
    let long = p.exact(t, s) > a.w;
    // буквы здесь чуть шире, чем в браузере: с небольшим запасом имя обрывается на той же букве
    let (s, a) = if long { (S { align: Align::Left, ..s }, r(a.x, a.y, a.w + 0.8, a.h)) } else { (s, a) };
    p.drift(t, s, a, by, INK);
}

/// Где плитка, которую несут: под курсором, но не дальше края списка.
fn floating(d: &Drag) -> (f32, f32) {
    ((d.at.0 - d.hold.0).clamp(0.0, 384.0 - CELL.0), (d.at.1 - d.hold.1).clamp(0.0, VIEW - CELL.1))
}

/// Картинка со стороной `side` и серединой в точке. `rest`: стоит на месте, и её точки ложатся ровно на точки экрана.
fn badge(p: &Paint, b: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap1, (x, y): (f32, f32), side: f32, round: f32, rest: bool) {
    let own = unsafe { b.GetPixelSize() }.width as f32 / p.scale;
    let a = if rest && (own - side).abs() * p.scale < 1.0 { r(p.snap(x - own / 2.0), p.snap(y - own / 2.0), own, own) } else { r(x - side / 2.0, y - side / 2.0, side, side) };
    p.image(b, a, round, 1.0);
}

/// Чьи переходы между списком и кнопками питания.
const PANEL: Key = Key(Part::Launch, "panel", 0);
/// Ширина самого текста в поле поиска, см. `find_box`.
const TYPE: f32 = 276.0;
const SMALL: S = TEXT.size(115);
const FAINT: C = 0xffffff14;
const HOT: C = 0xffffff2b;
/// Середина значка и верх подписи от верха плитки.
const ICON: f32 = 26.85;
const LABEL: f32 = 47.45;

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(list: &[(&str, u64)]) -> Vec<App> {
        list.iter().map(|(n, used)| App { id: format!("id {n}"), name: n.to_string(), low: n.to_lowercase(), pic: String::new(), used: *used, pin: false, slide: None }).collect()
    }
    fn names(all: &[App], pins: &[&str], q: &str) -> Vec<String> {
        let pins: Vec<String> = pins.iter().map(|p| format!("id {p}")).collect();
        order(all, &pins, q).0.into_iter().map(|n| all[n].name.clone()).collect()
    }

    #[test]
    fn searching() {
        assert_eq!([swap("сркщьу"), swap("црфе ы"), swap("Ghbdtn7")], ["chrome", "what s", "Gривет7"]);
        assert_eq!([matches("google chrome", "goo"), matches("google chrome", "chr"), matches("google chrome", "ogl"), matches("google chrome", "x")], [3, 2, 1, 0]);
        let all = apps(&[("Adobe Chroma", 0), ("Chrome Remote", 0), ("Google Chrome", 9), ("Chrome", 0), ("Schrom", 5), ("Проводник", 0)]);
        // сначала с начала имени (короче раньше), потом с начала слова (чаще раньше), потом внутри
        assert_eq!(names(&all, &[], "chrom"), ["Chrome", "Chrome Remote", "Google Chrome", "Adobe Chroma", "Schrom"]);
        assert_eq!(names(&all, &[], "сркщьу")[0], "Chrome", "не та раскладка");
        assert_eq!(names(&all, &[], "ghjdj"), ["Проводник"]);
        assert!(names(&all, &[], "йцу").is_empty());
        // с опечаткой: порядок тот же, что у верного слова, и раскладка по-прежнему любая
        let slip = |q: &str| slips(&all, q).into_iter().map(|n| all[n].name.as_str()).collect::<Vec<_>>().join("|");
        assert_eq!((slip("chorme"), slip("срщкьу"), slip("праводник"), slip("йцу")), ("Chrome|Chrome Remote|Google Chrome".into(), "Chrome|Chrome Remote|Google Chrome".into(), "Проводник".into(), String::new()));
    }

    #[test]
    fn ordering() {
        let all = apps(&[("А", 1), ("Б", 0), ("В", 7), ("Г", 3), ("Д", 0)]);
        // закреплённые в своём порядке, потом частые, потом остальные; удалённая программа не мешает
        assert_eq!(names(&all, &["Д", "нет такой", "В"], ""), ["Д", "В", "Г", "А", "Б"]);
        assert_eq!(order(&all, &["id Д".into(), "нет".into()], "").1, 1);
    }

    #[test]
    fn placing() {
        let l = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(placed(&l("a |u1 b +1=x c"), &l("c a b")), l("c |u1 a +1=x b"));
        assert_eq!(placed(&l("a b"), &[]), l("a b"));
    }

    #[test]
    fn alphabet() {
        let sort = |ru| {
            let mut l = ["Zoom", "Яндекс", "7-Zip", "_a", "ёж", "еда", "(b", "AMD", "amd b", "amdb", "C++", "C#", "Word 2", "Word-pad", "Word"];
            l.sort_by_cached_key(|n| letters(&n.to_lowercase(), ru));
            l.join("|")
        };
        // так же расставляет Edge
        assert_eq!(sort(false), "_a|(b|7-Zip|AMD|amd b|amdb|C#|C++|Word|Word 2|Word-pad|Zoom|еда|ёж|Яндекс");
        assert_eq!(sort(true), "_a|(b|7-Zip|еда|ёж|Яндекс|AMD|amd b|amdb|C#|C++|Word|Word 2|Word-pad|Zoom");
    }

    #[test]
    fn sliding() {
        assert!(Slide::new((5.0, 5.0), (5.0, 5.0), 0.0, 1.0, 1.0).is_none());
        let s = Slide::new((10.0, 0.0), (0.0, 0.0), 1.0, 1.0, 0.6);
        assert_eq!(Slide::now(&s, 1.0), ((10.0, 0.0), 0.6));
        assert_eq!(Slide::now(&s, 2.0), ((0.0, 0.0), 1.0));
    }

    #[test]
    fn cutting() {
        assert_eq!(cut(r(0.0, -10.0, 20.0, 30.0), r(0.0, 0.0, 10.0, 100.0)), r(0.0, 0.0, 10.0, 20.0));
        assert_eq!(cut(r(0.0, 200.0, 20.0, 30.0), r(0.0, 0.0, 10.0, 100.0)).h, 0.0);
    }
}
