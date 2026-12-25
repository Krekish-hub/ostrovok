//! Страница «Буфер обмена»: журнал скопированного и значок, который мелькает на островке, когда что-то скопировали.
//! Сами записи держит служба `src/clips.rs`, сюда приходит только начало каждой и маленькая картинка.
use super::launch::cut;
use super::pops::lines;
use super::ui::{fade, say, Key, Kind, Part, Roller, Skin, PLAIN};
use super::*;
use crate::clips::{BOX, PINS};
use crate::lang::many;
use crate::paint::{r, Align, R, S, TEXT};

const SMALL: S = TEXT.size(110);
/// Слова записи: одной строкой или двумя.
const WORDS: S = TEXT.size(120);
/// Шаг между строками и сама строка.
const ROW: f32 = 42.0;
const CARD: f32 = 38.0;
/// Видно четыре строки с половиной: понятно, что ниже есть ещё.
const VIEW: f32 = 187.0;
/// Под списком: «Очистить» и слова о паролях. Последней в самом списке идёт строка с выключателем значка.
const FOOT: f32 = 52.0;
const TAIL: f32 = 38.0;
/// Высота страницы, пока показывать нечего, без строки с выключателем.
const EMPTY: f32 = 100.0;
/// Место справа в строке: сколько времени назад, кнопки или ответ на нажатие.
const SIDE: f32 = 106.0;
/// У ссылки кнопок на одну больше.
const CODE: f32 = 29.0;
/// Пружина, на которой ездят строки.
const FORCE: (f32, f32) = (280.0, 26.0);
/// Сколько держится ответ на нажатие и сколько «Очистить» ждёт второго.
const SAID: f64 = 1.5;
const SURE: f64 = 4.0;
/// Строка сжимается и пропадает.
const LEFT: f64 = 0.17;
/// Строка переезжает поверх остальных.
const LIFT: f64 = 0.55;
/// Значок на островке: держится столько и чаще этого не появляется.
const BLIP: f64 = 0.75;
const OFTEN: f64 = 2.0;

/// Дела на потом.
const GONE: u8 = 0;
const TICK: u8 = 1;
const HUSH: u8 = 2;
const ASKED: u8 = 3;
const FADE: u8 = 4;

pub(super) const BOARD: &str = "Q5 5 14 15.500 2.500M9.200 5V4.700a1.200 1.200 0 0 1 1.200-1.200h3.200a1.200 1.200 0 0 1 1.200 1.200V7H9.200zM9 11.500h6M9 15.500h4";
const LINES: &str = "M5 7.500h14M5 12h14M5 16.500h8";
const CHAIN: &str = "M10 13.500a4 4 0 0 0 5.700 0l2.600-2.600a4 4 0 0 0-5.700-5.700l-1.200 1.200M14 10.500a4 4 0 0 0-5.700 0l-2.600 2.600a4 4 0 0 0 5.700 5.700l1.200-1.200";
const SHEET: &str = "M7 3.500h7l4 4V20.500H7zM14 3.500v4h4";
const PHOTO: &str = "Q4 5 16 14 2.500M4 16l5-5 5 5 2.500-2.500L20 17O15.500 9 1.300";
const ENTER: &str = "M19 6v5.500a3 3 0 0 1-3 3H5.500M9.500 10.500l-4 4 4 4";
const PIN: &str = "M8.500 4h7M9.700 4v5.800L7 13.500h10L14.300 9.800V4M12 13.500V20.500";
const CROSS: &str = "M6.500 6.500l11 11M17.500 6.500l-11 11";
const DONE: &str = "M5.500 12.600l4.400 4.400L18.700 7.600";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    Text,
    Link,
    Color(C),
    Pic,
    Files,
}

/// Что ответила строка на нажатие.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Said {
    Copied,
    Pasted,
    Busy,
    Full,
}

impl Said {
    fn words(self) -> (&'static str, bool) {
        match self {
            Said::Copied => (t!("Скопировано", "Copied"), true),
            Said::Pasted => (t!("Вставлено", "Pasted"), true),
            Said::Busy => (t!("Буфер занят", "Clipboard busy"), false),
            Said::Full => (t!("Места больше нет", "No more room"), false),
        }
    }
}

struct Row {
    /// Номер у службы: он же и номер кнопок, чтобы переезд не сбивал их переходы.
    id: u64,
    look: Look,
    text: String,
    note: String,
    /// Когда скопировали, миллисекунды по часам Windows.
    at: f64,
    pin: bool,
    y: Spring,
    /// Появилась; уходит; переезжает поверх остальных: с какого времени.
    born: Option<f64>,
    left: Option<f64>,
    lift: Option<f64>,
}

impl Row {
    fn read(v: &Value) -> Option<Row> {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let look = match v["kind"].as_str()? {
            "link" => Look::Link,
            "color" => Look::Color(u32::from_str_radix(v["text"].as_str()?.trim_start_matches('#'), 16).ok()? << 8 | 255),
            "pic" => Look::Pic,
            "files" => Look::Files,
            _ => Look::Text,
        };
        Some(Row { id: v["id"].as_u64()?, look, text: text("text"), note: text("note"), at: v["at"].as_f64()?, pin: v["pin"] == true, y: Spring::at(-ROW), born: None, left: None, lift: None })
    }

    fn pic(&self) -> String {
        format!("clip:{}", self.id)
    }
}

pub struct Clip {
    rows: Vec<Row>,
    /// Убранные: ещё сжимаются.
    gone: Vec<Row>,
    roll: Roller,
    since: f64,
    /// До какого времени что-то движется само.
    until: f64,
    /// Кому ответили, что и когда.
    said: Option<(u64, Said, f64)>,
    /// До какого времени «Очистить» ждёт второго нажатия.
    sure: f64,
    blip: Tw,
    blipped: f64,
}

impl Default for Clip {
    fn default() -> Clip {
        Clip { rows: Vec::new(), gone: Vec::new(), roll: Roller::default(), since: -9.0, until: 0.0, said: None, sure: -1.0, blip: Tw::at(0.0), blipped: -9.0 }
    }
}

/// Сколько времени прошло, миллисекунды.
fn ago(ms: f64) -> String {
    let mins = (ms / 60_000.0).max(0.0) as usize;
    match mins {
        0 => t!("сейчас", "now").into(),
        1..60 => f!("{mins} мин назад", "{mins} min ago"),
        60..1440 => f!("{} ч назад", "{} h ago", mins / 60),
        _ => f!("{} {} назад", "{} {} ago", mins / 1440, many(mins / 1440, t!("день", "day"), t!("дня", "days"), t!("дней", "days"))),
    }
}

impl Isle {
    pub(super) fn clip_on(&self) -> bool {
        self.flag("clip", false)
    }

    /// Страница на виду: движения есть кому показывать.
    fn clip_seen(&self) -> bool {
        self.scene == Open && self.tab == Tab::Clip
    }

    /// Модуль убрали: забыть всё, что знали.
    pub(super) fn clip_drop(&mut self) {
        self.clip = Clip::default();
        self.pics.keep(|k| !k.starts_with("clip:"));
        [GONE, TICK, HUSH, ASKED, FADE].into_iter().for_each(|n| self.never(Due::Own(Part::Clip, n)));
    }

    /// Страницу открывают: всё уже на своих местах, строки только проявляются.
    pub(super) fn clip_open(&mut self) {
        (self.clip.since, self.clip.said, self.clip.sure) = (self.now, None, -1.0);
        self.clip.gone.clear();
        self.clip.rows.iter_mut().for_each(|r| (r.born, r.lift) = (None, None));
        self.clip.roll.home();
        self.clip_place(false);
        self.later(Due::Own(Part::Clip, TICK), 30.0);
    }

    /// Служба прислала список. `new`: что скопировали только что.
    pub(super) fn clip_heard(&mut self, v: &Value) {
        if let Some(id) = v["busy"].as_u64() {
            return self.clip_say(id, Said::Busy);
        }
        // вставить оказалось некуда, но в буфере запись уже есть
        if let Some(id) = v["kept"].as_u64() {
            return self.clip_say(id, Said::Copied);
        }
        // запоздавший список от службы, которую уже выключили
        if !self.clip_on() {
            return;
        }
        let (new, seen, now) = (v["new"].as_u64(), self.clip_seen() && !self.still, self.now);
        let mut was = std::mem::take(&mut self.clip.rows);
        for own in v["list"].as_array().into_iter().flatten().filter_map(Row::read) {
            let old = was.iter().position(|r| r.id == own.id).map(|n| (n, was.remove(n)));
            self.clip.rows.push(match old {
                // скопировали то же самое ещё раз: строка едет наверх поверх остальных
                Some((n, old)) => Row { y: old.y, born: old.born, lift: if seen && new == Some(own.id) && n > 0 && !own.pin { Some(now) } else { old.lift }, ..own },
                None => Row { born: seen.then_some(now), ..own },
            });
        }
        was.into_iter().for_each(|r| self.clip_leave(r, 0.0));
        let c = &mut self.clip;
        self.pics.keep(|k| !k.starts_with("clip:") || c.rows.iter().chain(&c.gone).any(|r| r.pic() == k));
        if new.is_some() {
            self.clip.roll.turn(-1e6);
            self.clip_blip();
        }
        self.clip_place(true);
        if self.clip_seen() {
            self.go();
        }
    }

    /// Строка уходит: сжимается там, где стояла.
    fn clip_leave(&mut self, row: Row, wait: f64) {
        if self.clip_seen() && !self.still {
            self.clip.until = self.clip.until.max(self.now + wait + LEFT);
            self.clip.gone.push(Row { left: Some(self.now + wait), ..row });
            self.later(Due::Own(Part::Clip, GONE), self.clip.until - self.now + 0.01);
        }
    }

    /// Назначить каждой строке её место. `slow`: едут туда на глазах.
    fn clip_place(&mut self, slow: bool) {
        let slow = slow && self.clip_seen() && !self.still;
        let c = &mut self.clip;
        for (n, r) in c.rows.iter_mut().enumerate() {
            r.y.to = n as f32 * ROW;
            if !slow {
                r.y = Spring::at(r.y.to);
            }
            if let Some(t) = r.born.map(|t| t + 0.3).into_iter().chain(r.lift.map(|t| t + LIFT + 0.12)).reduce(f64::max) {
                c.until = c.until.max(t);
            }
        }
        let long = self.clip_long();
        self.clip.roll.fit(long - VIEW);
    }

    /// Длина списка вместе со строкой выключателя.
    fn clip_long(&self) -> f32 {
        self.clip.rows.len() as f32 * ROW + TAIL
    }

    pub(super) fn clip_tall(&self) -> f32 {
        if self.clip.rows.is_empty() { EMPTY + TAIL + 8.0 } else { self.clip_long().min(VIEW) + FOOT }
    }

    fn clip_say(&mut self, id: u64, what: Said) {
        self.clip.said = Some((id, what, self.now));
        self.clip.until = self.clip.until.max(self.now + 0.4);
        self.later(Due::Own(Part::Clip, HUSH), SAID);
        self.live = true;
    }

    /// Что-то скопировали: свёрнутый островок на секунду показывает листок. Не чаще раза в две секунды, не в игре и не во время
    /// «Фокуса». Капелька, питомец и спрятанный островок просили их не трогать.
    fn clip_blip(&mut self) {
        let quiet = self.scene != Idle || self.spot.covered || self.resting() != rest::Rest::Full || self.focusing().is_some() || !self.flag("clip.blip", true);
        if quiet || self.now - self.clip.blipped < OFTEN {
            return;
        }
        self.clip.blipped = self.now;
        self.clip.blip.go(self.now, 1.0, if self.still { 0.0 } else { 0.24 }, 0.0, OUT);
        self.later(Due::Own(Part::Clip, FADE), BLIP);
        self.live = true;
    }

    /// Насколько листок виден на островке. Он встаёт на место кольца, поэтому капсула не растёт.
    pub(super) fn clip_blink(&self) -> f32 {
        self.clip.blip.x(self.now)
    }

    pub(super) fn clip_blinks(&self) -> bool {
        self.clip.blip.busy(self.now)
    }

    /// Кольцо или полоски музыки уступают листку место. Возвращает прежнюю видимость.
    pub(super) fn clip_aside(&self, p: &mut Paint) -> f32 {
        let was = p.alpha;
        p.alpha = was * (1.0 - self.clip_blink());
        was
    }

    /// Листок на месте кольца с серединой в точке.
    pub(super) fn clip_leaf(&self, p: &mut Paint, (x, y): (f32, f32)) {
        let (k, was) = (self.clip_blink(), p.alpha);
        if k <= 0.004 {
            return;
        }
        // приходит снизу и вырастает, а уходит, чуть поднимаясь
        let away = self.clip.blip.b == 0.0;
        p.alpha = was * k;
        p.push((x, y), (0.6 + 0.4 * k, 0.6 + 0.4 * k), (0.0, if away { -3.0 } else { 4.0 } * (1.0 - k)));
        p.icon(BOARD, r(x - 8.5, y - 8.5, 17.0, 17.0), INK, 1.9);
        p.pop();
        p.alpha = was;
    }

    pub(super) fn clip_due(&mut self, n: u8) {
        match n {
            GONE => {
                let now = self.now;
                self.clip.gone.retain(|r| r.left.is_some_and(|t| now < t + LEFT));
                let c = &self.clip;
                self.pics.keep(|k| !k.starts_with("clip:") || c.rows.iter().chain(&c.gone).any(|r| r.pic() == k));
            }
            // «5 мин назад» стареет, только пока на него смотрят
            TICK if self.clip_seen() => self.later(Due::Own(Part::Clip, TICK), 30.0),
            // сначала ответ растворяется, потом забываем его
            HUSH if self.clip.said.is_some_and(|s| self.now - s.2 < SAID + 0.2) => self.later(Due::Own(Part::Clip, HUSH), 0.25),
            HUSH => self.clip.said = None,
            FADE => self.clip.blip.go(self.now, 0.0, if self.still { 0.0 } else { 0.38 }, 0.0, EASE),
            _ => {}
        }
        self.live = true;
    }

    pub(super) fn clip_step(&mut self, dt: f32) -> bool {
        if !self.clip_seen() {
            return false;
        }
        let (still, now) = (self.still, self.now);
        let c = &mut self.clip;
        let mut busy = c.roll.step(if still { 1.0 } else { dt }) | (now < c.until) | (!still && now - c.since < 0.8);
        for r in &mut c.rows {
            busy |= r.y.go(dt, FORCE);
        }
        busy
    }

    pub(super) fn clip_scroll(&mut self, d: f32) {
        self.clip.roll.turn(-d * ROW / 120.0 * 1.5);
    }

    // ---------- нажатия ----------

    pub(super) fn clip_click(&mut self, k: Key) {
        let id = k.2 as u64;
        let ask = |what: &str| json!({"t": "clip", "do": what, "id": id});
        match k.1 {
            "open" => self.show(Tab::Clip),
            "blip" => self.store("clip.blip", json!(!self.flag("clip.blip", true))),
            "row" => {
                self.ask(ask("put"));
                self.clip_say(id, Said::Copied);
            }
            "paste" => {
                self.ask(ask("paste"));
                self.clip_say(id, Said::Pasted);
            }
            "code" => self.ask(ask("code")),
            "pin" => self.clip_pin(id),
            "drop" => {
                self.ask(ask("drop"));
                if let Some(n) = self.clip.rows.iter().position(|r| r.id == id) {
                    let row = self.clip.rows.remove(n);
                    self.clip_leave(row, 0.0);
                    self.clip_moved();
                }
            }
            "wipe" => {
                let sure = self.now < self.clip.sure;
                self.clip.sure = if sure { -1.0 } else { self.now + SURE };
                if !sure {
                    return self.later(Due::Own(Part::Clip, ASKED), SURE + 0.01);
                }
                self.ask(ask("clear"));
                let (pins, rest): (Vec<Row>, Vec<Row>) = std::mem::take(&mut self.clip.rows).into_iter().partition(|r| r.pin);
                self.clip.rows = pins;
                // уходят волной сверху вниз
                rest.into_iter().enumerate().for_each(|(n, r)| self.clip_leave(r, n.min(6) as f64 * 0.025));
                self.clip_moved();
            }
            _ => {}
        }
    }

    /// Закрепить или открепить: строка едет на своё место. Служба ставит её туда же, см. `Store::pin`.
    fn clip_pin(&mut self, id: u64) {
        let rows = &self.clip.rows;
        let Some(n) = rows.iter().position(|r| r.id == id) else { return };
        let (on, pins) = (!rows[n].pin, rows.iter().filter(|r| r.pin).count());
        if on && pins >= PINS {
            return self.clip_say(id, Said::Full);
        }
        self.ask(json!({"t": "clip", "do": "pin", "id": id, "on": on}));
        let row = Row { pin: on, lift: Some(self.now), ..self.clip.rows.remove(n) };
        let to = if on { 0 } else { self.clip.rows.iter().position(|r| !r.pin && r.at <= row.at).unwrap_or(self.clip.rows.len()) };
        self.clip.rows.insert(to, row);
        self.clip_moved();
    }

    fn clip_moved(&mut self) {
        self.clip_place(true);
        self.go();
    }

    /// Подпись у маленькой кнопки.
    pub(super) fn clip_about(&self, name: &str, id: usize) -> Option<&'static str> {
        let pin = self.clip.rows.iter().any(|r| r.id == id as u64 && r.pin);
        Some(match name {
            "open" => t!("Буфер обмена", "Clipboard"),
            "paste" => t!("Вставить в окно, где вы работаете", "Paste into the window you work in"),
            "pin" => if pin { t!("Открепить", "Unpin") } else { t!("Закрепить: останется и после перезапуска", "Pin: stays after a restart") },
            "code" => t!("Показать QR-кодом для телефона", "Show as a QR code for your phone"),
            "drop" => t!("Убрать", "Remove"),
            _ => return None,
        })
    }

    /// «буфер привет»: подходящие записи для строки поиска. Ищем в том, что видно: в начале каждой.
    pub(super) fn clip_find(&self, q: &str) -> Vec<(u64, String, String)> {
        let same = |t: &str| t.to_lowercase().replace('ё', "е");
        let Some((first, rest)) = q.trim().split_once(char::is_whitespace).filter(|_| self.clip_on()) else { return Vec::new() };
        // «буфер обмена»: ещё не слово для поиска, а название страницы
        if !["буфер", "clipboard"].contains(&first) || "обмена".starts_with(rest.trim()) {
            return Vec::new();
        }
        let words: Vec<String> = rest.split_whitespace().map(same).collect();
        let fits = |r: &&Row| {
            let own = same(&format!("{} {}", r.text, r.note));
            words.iter().all(|w| own.contains(w.as_str()))
        };
        self.clip.rows.iter().filter(fits).take(5).map(|r| (r.id, if r.look == Look::Pic { format!("{}, {}", r.text, r.note) } else { r.text.clone() }, ago(unix() - r.at))).collect()
    }

    // ---------- рисунок ----------

    /// Сколько места занимает кнопка в строке громкости.
    pub(super) fn clip_room(&self) -> f32 {
        if self.clip_on() { 42.0 } else { 0.0 }
    }

    /// Круглая кнопка на других страницах: отсюда сюда.
    pub(super) fn clip_door(&mut self, p: &mut Paint, (x, y): (f32, f32), side: f32) {
        let a = r(x - side / 2.0, y - side / 2.0, side, side);
        p.fill(a, side / 2.0, FILL);
        self.round(p, Key(Part::Clip, "open", 0), a, BOARD, 17.0, 1.8, INK);
    }

    pub(super) fn clip_page(&mut self, p: &mut Paint, a: R) {
        let (now, was) = (self.now, p.alpha);
        let went = if self.still { 9.0 } else { (now - self.clip.since) as f32 };
        let bare = self.clip.rows.is_empty();
        let none = self.ui.tw(Key(Part::Clip, "list", 0), 0, bare as u8 as f32, 0.3, EASE);
        if none > 0.004 {
            let (k, by) = self.rise(went, 0.05, 0.5);
            p.alpha = was * none * k;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            p.icon(BOARD, r(a.x + a.w / 2.0 - 14.0, a.y + 6.0, 28.0, 28.0), DIM, 1.6);
            say(p, t!("Скопируйте что-нибудь, и оно появится здесь", "Copy something and it appears here"), TEXT.mid(), r(a.x, a.y + 44.0, a.w, 17.0), INK);
            say(p, t!("Помеченное как секретное не запоминаем", "Items marked as secret are not remembered"), SMALL.mid(), r(a.x, a.y + 65.0, a.w, 15.0), DIM);
            p.pop();
            p.alpha = was;
        }
        // список растёт вместе с островком, а не прыгает
        let tall = self.ui.tw(Key(Part::Clip, "list", 0), 1, if bare { EMPTY } else { self.clip_long().min(VIEW) }, 0.42, OUT);
        let view = r(a.x, a.y, a.w, if bare { tall + TAIL } else { tall });
        if self.clip.roll.long() {
            self.ui.hit(view, Key(Part::Clip, "list", 0), Kind::Scroll);
        }
        let shift = p.snap(self.clip.roll.x());
        p.clip(view);
        let rows = std::mem::take(&mut self.clip.rows);
        for row in std::mem::take(&mut self.clip.gone) {
            // соседка снизу наезжает и закрывает уходящую, а не ложится поверх её слов
            let edge = rows.iter().map(|r| r.y.x).filter(|y| *y > row.y.x).fold(f32::INFINITY, f32::min);
            p.clip(cut(view, r(view.x, view.y - 9.0, view.w, (edge - shift + 5.0).clamp(0.0, 999.0))));
            self.clip_row(p, view, shift, &row, 9.0);
            p.unclip();
            self.clip.gone.push(row);
        }
        // та, что переезжает, рисуется последней: она поверх
        let up = |row: &Row| row.lift.is_some_and(|t| now < t + LIFT + 0.12);
        for over in [false, true] {
            for (n, row) in rows.iter().enumerate().filter(|(_, row)| up(row) == over) {
                self.clip_row(p, view, shift, row, went - 0.04 * n.min(5) as f32);
            }
        }
        self.clip.rows = rows;
        self.clip_switch(p, view, shift, went);
        p.unclip();
        self.clip_foot(p, r(a.x, view.bottom() + 10.0, a.w, 30.0), was * (1.0 - none));
        p.alpha = was;
    }

    /// Последняя строка списка: показывать ли листок на островке.
    fn clip_switch(&mut self, p: &mut Paint, view: R, shift: f32, went: f32) {
        let to = if self.clip.rows.is_empty() { EMPTY } else { self.clip.rows.len() as f32 * ROW };
        let y = self.ui.tw(Key(Part::Clip, "blip", 0), 9, to, 0.42, OUT);
        let a = r(view.x, view.y + p.snap(y) - shift, view.w, TAIL - 4.0);
        if a.y >= view.bottom() || a.bottom() <= view.y {
            return;
        }
        let was = p.alpha;
        p.alpha = was * self.rise(went, 0.2, 0.5).0;
        self.label(p, r(a.x + 2.0, a.y, a.w, a.h), t!("Показывать листок, когда что-то скопировано", "Show a small card when something is copied"));
        let deaf = self.ui.deaf;
        // полувыглянувший переключатель не нажимается
        self.ui.deaf |= a.mid().1 + 8.0 > view.bottom() || a.mid().1 - 8.0 < view.y;
        self.switch(p, Key(Part::Clip, "blip", 0), (a.right() - 2.0, a.mid().1), self.flag("clip.blip", true));
        self.ui.deaf = deaf;
        p.alpha = was;
    }

    /// Под списком: слова о паролях и «Очистить», которое спрашивает второй раз.
    fn clip_foot(&mut self, p: &mut Paint, a: R, was: f32) {
        if was <= 0.004 {
            return;
        }
        let (key, sure) = (Key(Part::Clip, "wipe", 0), self.now < self.clip.sure);
        let (some, pins) = (self.clip.rows.iter().any(|r| !r.pin), self.clip.rows.iter().any(|r| r.pin));
        let (seen, asks) = (self.ui.tw(key, 5, some as u8 as f32, 0.2, EASE), self.ui.tw(key, 6, sure as u8 as f32, 0.2, EASE));
        let text = if sure { t!("Точно очистить?", "Clear for sure?") } else { t!("Очистить", "Clear") };
        let wide = p.exact(text, TEXT) + 30.0;
        let wide = self.ui.tw(key, 7, wide, 0.32, OUT);
        for (t, k) in [(t!("Помеченное как секретное не запоминаем", "Items marked as secret are not remembered"), 1.0 - 2.0 * asks), (if pins { t!("Закреплённые останутся", "Pinned items stay") } else { t!("Вернуть будет нельзя", "This can’t be undone") }, 2.0 * asks - 1.0)] {
            if k > 0.004 {
                p.alpha = was * k;
                say(p, t, SMALL, r(a.x + 2.0, a.y, a.w - 40.0, a.h), DIM);
            }
        }
        if seen > 0.004 {
            p.alpha = was * seen;
            let deaf = self.ui.deaf;
            self.ui.deaf |= !some;
            self.pill(p, key, r(a.right() - wide, a.y, wide, a.h), text, Skin { ink: if sure { WARN } else { INK }, ..PLAIN });
            self.ui.deaf = deaf;
        }
    }

    fn clip_row(&mut self, p: &mut Paint, view: R, shift: f32, row: &Row, went: f32) {
        let (now, was, id) = (self.now, p.alpha, row.id as usize);
        // вся строка стоит на целых точках экрана: буквы не дрожат относительно карточки
        let b = r(view.x, view.y + p.snap(row.y.x) - shift, view.w, CARD);
        if b.y >= view.bottom() || b.bottom() <= view.y {
            return;
        }
        let (rise, by) = self.rise(went, 0.04, 0.45);
        let mut seen = rise * row.born.map_or(1.0, |t| bend(EASE, ((now - t) / 0.25) as f32));
        let left = row.left.map_or(0.0, |t| bend(EASE_IN, ((now - t) / LEFT) as f32));
        seen *= 1.0 - left;
        if seen <= 0.004 {
            return;
        }
        let key = |name| Key(Part::Clip, name, id);
        let live = row.left.is_none();
        // нажать можно только то, что видно, а краешек строки не в счёт
        let part = cut(b, view);
        if live && part.h > CARD * 0.35 {
            self.ui.hit(part, key("row"), Kind::Push);
        }
        let mine = |k: Option<Key>| live && k.is_some_and(|k| k.0 == Part::Clip && k.2 == id && ["row", "code", "paste", "pin", "drop"].contains(&k.1));
        let over = mine(self.ui.over) && (self.ui.held.is_none() || mine(self.ui.held));
        let hot = self.ui.tw(key("row"), 0, over as u8 as f32, 0.22, EASE);
        let sink = self.ui.sink(key("row"), 0.985);
        let said = self.clip.said.filter(|s| s.0 == row.id && live);
        let fresh = said.filter(|s| now - s.2 < SAID);
        let told = self.ui.tw(key("row"), 1, fresh.is_some() as u8 as f32, 0.2, EASE);
        let good = self.ui.tw(key("row"), 2, fresh.is_some_and(|s| s.1.words().1) as u8 as f32, 0.2, EASE);
        let lift = row.lift.map_or(0.0, |t| {
            let t = (now - t) as f32;
            bend(EASE, t / 0.1) * (1.0 - bend(EASE, (t - LIFT as f32) / 0.12))
        });
        let size = sink * (1.0 - 0.14 * left) * (1.0 + 0.012 * lift);
        p.alpha = was * seen;
        p.push(b.mid(), (size, size), (0.0, by));
        if lift > 0.0 {
            // под строкой, которая переезжает, соседей не видно
            p.fill(b, 12.0, fade(self.look.bg | 255, lift));
        }
        p.fill(b, 12.0, mix(fade(FILL, 0.5 + 0.4 * hot + 0.3 * lift), fade(self.look.main, 0.2), good));
        let x = self.clip_face(p, b, row);
        let side = SIDE + if row.look == Look::Link { CODE } else { 0.0 };
        self.clip_words(p, r(x, b.y, b.right() - side - x, b.h), row);
        self.clip_side(p, r(b.right() - side, b.y, side, b.h), row, view, (hot, told, over && fresh.is_none()), said);
        p.pop();
        p.alpha = was;
    }

    /// Слева: значок вида, цвет или сама картинка. Возвращает, откуда начинаются слова.
    fn clip_face(&mut self, p: &mut Paint, b: R, row: &Row) -> f32 {
        let y = b.mid().1;
        let a = r(b.x + 5.0, y - 14.0, 28.0, 28.0);
        let tile = |p: &mut Paint, bg: C, ink: C, icon: &'static str| {
            p.fill(a, 8.0, bg);
            p.icon(icon, a.grow(-5.5), ink, 1.9);
        };
        match row.look {
            Look::Text => tile(p, 0xffffff12, DIM, LINES),
            Look::Link => tile(p, fade(self.look.shelf, 0.24), self.look.shelf, CHAIN),
            Look::Files => tile(p, fade(AMBER, 0.22), AMBER, SHEET),
            Look::Color(c) => {
                p.oval(a.grow(-2.0), c);
                p.border(a.grow(-2.0), 12.0, 1.0, 0xffffff38);
            }
            Look::Pic => {
                let c = r(b.x + 5.0, y - BOX.1 / 2.0, BOX.0, BOX.1);
                let name = row.pic();
                let own = self.pics.pic(&name).map(|p| (p.1 as f32, p.2 as f32));
                let Some((pic, w, h)) = own.and_then(|(w, h)| Some((self.pics.at(p, &name, h.min(BOX.1))?, w, h))) else {
                    p.fill(c, 7.0, 0xffffff12);
                    p.icon(PHOTO, r(c.mid().0 - 9.0, y - 9.0, 18.0, 18.0), DIM, 1.7);
                    return c.right() + 10.0;
                };
                // большая картинка сама и есть карточка, мелкая стоит посередине как есть
                let k = (BOX.0 / w).min(BOX.1 / h);
                let (w, h) = (w * k.min(1.0), h * k.min(1.0));
                let own = r(p.snap(c.mid().0 - w / 2.0), p.snap(c.mid().1 - h / 2.0), w, h);
                let (card, round) = if k <= 1.0 { (own, 6f32.min(w.min(h) / 3.0)) } else { (c, 7.0) };
                if k > 1.0 {
                    p.fill(c, 7.0, 0xffffff12);
                }
                p.image(&pic, own, if k <= 1.0 { round } else { 2.0 }, 1.0);
                p.border(card, round, 1.0, 0xffffff24);
                return c.right() + 10.0;
            }
        }
        a.right() + 10.0
    }

    fn clip_words(&mut self, p: &mut Paint, a: R, row: &Row) {
        if !row.note.is_empty() {
            return lines(p, (a.x, a.mid().1), a.w, &[(&row.text, WORDS, INK), (&row.note, SMALL, DIM)]);
        }
        // длиннее двух строк всё равно не видно
        let t: String = row.text.chars().take(140).collect();
        if p.exact(&t, WORDS) <= a.w {
            return say(p, &t, WORDS, a, INK);
        }
        p.text(&t, S { lines: 2, ..WORDS }, r(a.x, a.y + 2.6, a.w, 34.0), INK);
    }

    /// Справа: сколько времени назад, под курсором кнопки, после нажатия ответ.
    fn clip_side(&mut self, p: &mut Paint, a: R, row: &Row, view: R, (hot, told, over): (f32, f32, bool), said: Option<(u64, Said, f64)>) {
        let (was, id, y, right) = (p.alpha, row.id as usize, a.mid().1, a.right() - 12.0);
        // одно гаснет раньше, чем проступит другое: вместе они нечитаемы
        let calm = (1.0 - 2.5 * hot).max(0.0) * (1.0 - told);
        if calm > 0.004 {
            p.alpha = was * calm;
            let time = ago(unix() - row.at);
            let w = p.exact(&time, SMALL);
            say(p, &time, SMALL.right(), r(a.x, a.y, right - a.x, a.h), DIM);
            if row.pin {
                p.icon(PIN, r(right - w - 18.0, y - 6.5, 13.0, 13.0), self.look.main, 2.2);
            }
        }
        let on = ((hot - 0.3) / 0.7).max(0.0) * (1.0 - 2.0 * told).max(0.0);
        if on > 0.004 {
            // выезжают по одной, ближняя к краю первой
            let all = [("drop", CROSS, 14.0), ("pin", PIN, 15.0), ("paste", ENTER, 15.0), ("code", super::code::QR, 15.0)];
            for (n, (name, icon, side)) in all.into_iter().take(if row.look == Look::Link { 4 } else { 3 }).enumerate() {
                let k = (on * 1.4 - 0.2 * n as f32).clamp(0.0, 1.0);
                let b = r(right - 24.0 - 29.0 * n as f32 + 7.0 * (1.0 - k), y - 13.0, 26.0, 26.0);
                let ink = if name == "pin" && row.pin { self.look.main } else { INK };
                p.alpha = was * k;
                let deaf = self.ui.deaf;
                self.ui.deaf |= !over || b.mid().1 + 6.0 > view.bottom() || b.mid().1 - 6.0 < view.y;
                self.round(p, Key(Part::Clip, name, id), b, icon, side, 2.0, ink);
                self.ui.deaf = deaf;
            }
        }
        if let Some((_, what, since)) = said.filter(|_| told > 0.004) {
            let (t, good) = what.words();
            let w = p.exact(t, SMALL);
            p.alpha = was * ((told - 0.3) / 0.7).max(0.0);
            let slide = if self.still { 0.0 } else { 6.0 * (1.0 - bend(OUT, ((self.now - since) / 0.35) as f32)) };
            p.drift(t, S { align: Align::Right, ..SMALL }, r(a.x, a.y, right - a.x, a.h), 0.0, if good { self.look.main } else { WARN });
            if good {
                let part = if self.still { 1.0 } else { bend(EASE, ((self.now - since - 0.05) / 0.34) as f32) };
                p.trace(DONE, r(right - w - 19.0 - slide, y - 7.0, 14.0, 14.0), self.look.main, 2.6, part);
            }
        }
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub(super) fn clip_report(&self) -> Value {
        let c = &self.clip;
        json!({"on": self.clip_on(), "scroll": c.roll.x(), "gone": c.gone.len(), "said": c.said.map(|s| json!([s.0, format!("{:?}", s.1)])), "sure": self.now < c.sure, "blip": c.blip.x(self.now),
            "rows": c.rows.iter().map(|r| json!({"id": r.id, "look": format!("{:?}", r.look), "text": r.text, "note": r.note, "pin": r.pin, "y": [r.y.x, r.y.to], "ago": ago(unix() - r.at)})).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<Value>>>;

    fn isle(keep: Value) -> (Isle, Log) {
        let log = Log::default();
        let own = log.clone();
        let spot = Spot { x: 0, y: 0, scale: 1.0, covered: false };
        (Isle::new(HWND::default(), spot, keep.as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false), log)
    }

    fn feed(i: &mut Isle, list: &[(u64, &str, bool)], new: Option<u64>) {
        let list: Vec<Value> = list.iter().map(|(id, t, pin)| json!({"id": id, "kind": "text", "text": t, "note": "", "at": unix() - *id as f64 * 60_000.0, "pin": pin})).collect();
        i.heard(&json!({"t": "clips", "list": list, "new": new}));
    }

    fn ids(i: &Isle) -> Vec<u64> {
        i.clip.rows.iter().map(|r| r.id).collect()
    }

    fn press(i: &mut Isle, name: &'static str, id: usize) {
        i.clicked(Key(Part::Clip, name, id));
    }

    /// Дождаться покоя: сколько шагов по 4 мс это заняло.
    fn rest(i: &mut Isle) -> usize {
        for n in 0..1000 {
            i.now += 0.004;
            i.overdue();
            if !i.clip_step(0.004) {
                return n;
            }
        }
        panic!("движение не кончается")
    }

    #[test]
    fn times() {
        assert_eq!([-5.0, 59_000.0, 60_000.0, 3_599_000.0, 3.6e6, 8.6e7, 8.64e7, 1.8e8, 5e8].map(ago), ["сейчас", "сейчас", "1 мин назад", "59 мин назад", "1 ч назад", "23 ч назад", "1 день назад", "2 дня назад", "5 дней назад"]);
    }

    /// Выключено: страницы нет, и запоздавший список никуда не попадает.
    #[test]
    fn off() {
        let (mut i, _) = isle(json!({}));
        feed(&mut i, &[(1, "а", false)], Some(1));
        i.show(Tab::Clip);
        assert!(i.clip.rows.is_empty() && i.tab == Tab::Home && !i.has_tab(Tab::Clip));
        let (mut i, _) = isle(json!({"clip": true}));
        feed(&mut i, &[(1, "а", false)], Some(1));
        i.show(Tab::Clip);
        assert_eq!((i.tab, i.from, ids(&i)), (Tab::Clip, Tab::Home, vec![1]));
        i.heard(&json!({"t": "keeps", "k": "clip", "v": false}));
        assert!(i.clip.rows.is_empty() && i.tab == Tab::Home);
    }

    #[test]
    fn coming_and_going() {
        let (mut i, log) = isle(json!({"clip": true}));
        i.show(Tab::Shelf);
        feed(&mut i, &[(1, "а", false), (2, "б", false)], None);
        press(&mut i, "open", 0);
        assert_eq!((i.tab, i.from), (Tab::Clip, Tab::Shelf), "«назад» ведёт на полку");
        rest(&mut i);
        // новая едет сверху, остальные расступаются
        feed(&mut i, &[(3, "в", false), (1, "а", false), (2, "б", false)], Some(3));
        assert_eq!(i.clip.rows.iter().map(|r| (r.y.x, r.y.to)).collect::<Vec<_>>(), [(-ROW, 0.0), (0.0, ROW), (ROW, 2.0 * ROW)]);
        let n = rest(&mut i);
        assert!((60..400).contains(&n) && i.clip.rows.iter().all(|r| r.y.x == r.y.to), "{n}");
        log.lock().unwrap().clear();
        press(&mut i, "row", 2);
        press(&mut i, "paste", 1);
        assert_eq!(log.lock().unwrap()[..], [json!({"t": "clip", "do": "put", "id": 2}), json!({"t": "clip", "do": "paste", "id": 1})]);
        assert_eq!((i.clip.said.map(|s| (s.0, s.1)), ids(&i)), (Some((1, Said::Pasted)), vec![3, 1, 2]), "строка не убегает из-под курсора");
        i.heard(&json!({"t": "clips", "busy": 1}));
        assert_eq!(i.clip.said.map(|s| s.1), Some(Said::Busy));
        i.now += SAID + 0.1;
        i.overdue();
        assert!(i.clip.said.is_some(), "ещё растворяется");
        i.now += 0.3;
        i.overdue();
        assert!(i.clip.said.is_none());
        i.heard(&json!({"t": "clips", "kept": 1}));
        assert_eq!((i.clip.said.map(|s| s.1), i.clip.rows.len()), (Some(Said::Copied), 3), "вставить некуда: хотя бы скопировано");
        // закрепили нижнюю: она первая, а открепили: вернулась к своему времени
        press(&mut i, "pin", 2);
        assert_eq!((ids(&i), i.clip.rows[0].y.x, i.clip.rows[0].lift.is_some()), (vec![2, 3, 1], 2.0 * ROW, true));
        rest(&mut i);
        press(&mut i, "drop", 1);
        assert_eq!((ids(&i), i.clip.gone.len()), (vec![2, 3], 1), "убранная ещё сжимается");
        rest(&mut i);
        i.now += 0.1;
        i.overdue();
        assert!(i.clip.gone.is_empty());
        // «Очистить» слушается второго нажатия и закреплённых не трогает
        press(&mut i, "wipe", 0);
        i.now += SURE + 0.1;
        press(&mut i, "wipe", 0);
        assert_eq!(ids(&i), [2, 3], "опоздал: спрашивает снова");
        press(&mut i, "wipe", 0);
        assert_eq!(ids(&i), [2]);
        assert!(log.lock().unwrap().iter().any(|v| v["do"] == "clear"));
        press(&mut i, "pin", 2);
        assert!(!i.clip.rows[0].pin);
        press(&mut i, "drop", 99);
    }

    #[test]
    fn full() {
        let (mut i, log) = isle(json!({"clip": true}));
        let list: Vec<(u64, &str, bool)> = (1..=50).map(|n| (n, "а", n <= PINS as u64)).collect();
        feed(&mut i, &list, None);
        i.show(Tab::Clip);
        assert!(i.tall.to <= 292.0, "{}", i.tall.to);
        log.lock().unwrap().clear();
        press(&mut i, "pin", 30);
        assert_eq!((i.clip.said.map(|s| s.1), log.lock().unwrap().len()), (Some(Said::Full), 0));
        // докрутили до низа: строка с выключателем видна целиком
        (0..60).for_each(|_| i.clip_scroll(-120.0));
        rest(&mut i);
        assert_eq!(i.clip.roll.x(), 50.0 * ROW + TAIL - VIEW);
        feed(&mut i, &list[..2], Some(2));
        rest(&mut i);
        assert_eq!(i.clip.roll.x(), 0.0);
        // анимации в Windows выключены: всё сразу на месте
        i.still = true;
        feed(&mut i, &list[..5], Some(3));
        assert!(i.clip.rows.iter().all(|r| r.y.x == r.y.to && r.born.is_none()));
    }

    /// Листок мелькает только на свёрнутом островке, и островок от него не растёт.
    #[test]
    fn blinking() {
        let one = |i: &mut Isle, n: u64| {
            feed(i, &[(n, "а", false)], Some(n));
            i.clip.blip.b == 1.0
        };
        let (mut i, _) = isle(json!({"clip": true}));
        i.now = 10.0;
        let size = i.w.to;
        assert!(one(&mut i, 1) && i.w.to == size);
        i.now += BLIP + 0.01;
        i.overdue();
        assert!(i.clip.blip.b == 0.0 && i.clip_blinks());
        i.now += 0.5;
        assert!(!i.clip_blinks() && !one(&mut i, 2), "не чаще раза в две секунды");
        i.now += OFTEN;
        assert!(one(&mut i, 3));
        let quiet = |keep: Value, how: &dyn Fn(&mut Isle)| {
            let (mut i, _) = isle(keep);
            i.now = 10.0;
            how(&mut i);
            assert!(!one(&mut i, 1));
        };
        quiet(json!({"clip": true, "clip.blip": false}), &|_| {});
        quiet(json!({"clip": true, "rest": "drop"}), &|_| {});
        quiet(json!({"clip": true}), &|i| i.spot.covered = true);
        quiet(json!({"clip": true}), &|i| i.hover(true));
        quiet(json!({"clip": true}), &|i| i.show(Tab::Clip));
        quiet(json!({"clip": true, "focus": true}), &|i| {
            i.focus_go();
            i.shut();
        });
        // просто список, без нового: повода нет
        let (mut i, _) = isle(json!({"clip": true}));
        i.now = 10.0;
        feed(&mut i, &[(1, "а", false)], None);
        assert_eq!(i.clip.blip.b, 0.0);
    }

    #[test]
    fn finding() {
        let (mut i, _) = isle(json!({"clip": true}));
        feed(&mut i, &[(1, "Привет, мир", false), (2, "Ёлка и привет", true), (3, "другое", false)], None);
        let find = |i: &Isle, q: &str| i.clip_find(q).into_iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!([find(&i, "буфер привет"), find(&i, "буфер елка"), find(&i, "буфер мир привет")], [vec![1, 2], vec![2], vec![1]]);
        for q in ["буфер", "буфер ", "буфер об", "буфер обмена", "привет", "буфер йцукен"] {
            assert!(find(&i, q).is_empty(), "{q}");
        }
        i.heard(&json!({"t": "keeps", "k": "clip", "v": false}));
        assert!(find(&i, "буфер привет").is_empty());
    }

    /// Чужое и испорченное не роняет.
    #[test]
    fn nonsense() {
        let (mut i, _) = isle(json!({"clip": true}));
        i.heard(&json!({"t": "clips", "list": [null, 5, {"id": 1}, {"id": 2, "kind": "color", "text": "#я", "at": 0}, {"id": 3, "kind": "color", "text": "#FF8800", "at": 0}, {"id": 4, "kind": "?", "at": 1e300}]}));
        assert_eq!((ids(&i), i.clip.rows[0].look), (vec![3, 4], Look::Color(0xff8800ff)));
        i.heard(&json!({"t": "clips"}));
        assert!(i.clip.rows.is_empty());
    }
}
