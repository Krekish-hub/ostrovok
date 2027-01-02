//! Карточка снимка экрана: картинка прилетает большой, садится на своё место, следом выезжают кнопки.
//! Сами снимки замечает, хранит и сохраняет служба `src/shots.rs`, сюда приходит только уменьшенная картинка.
use super::pops::{keys, lines};
use super::ui::{fade, say, Carry, Key, Kind, Part, PLAIN};
use super::*;
use crate::paint::{r, Align, R, S, TEXT};
use crate::lang::many;

/// Место картинки: больше она не бывает, а тоньше `THIN` её не разглядеть и не взять мышью.
const BOX: (f32, f32) = (148.0, 84.0);
const THIN: f32 = 28.0;
/// Узкой картинке место всё равно оставляем: кнопки у разных снимков стоят почти одинаково.
const ROOM: f32 = 60.0;
const PAD: f32 = 12.0;
const GAP: f32 = 14.0;
/// Уже правая половина не бывает: в ней название и питомец.
const LEAST: f32 = 158.0;
const TALL: f32 = BOX.1 + PAD * 2.0;
const HEAD: S = TEXT.size(150).bold();
/// Сколько карточка держится и сколько ждёт, пока островок занят более важным.
const HOLD: f64 = 6.0;
const PATIENCE: f64 = 8.0;
/// Картинка мгновение висит большой, потом садится на пружине.
const HANG: f64 = 0.13;
const FORCE: (f32, f32) = (190.0, 20.0);
/// Блик бежит по севшей картинке.
const SHINE: (f64, f64) = (0.34, 0.72);
/// Пока Windows читает текст, по картинке сверху вниз ходит полоса. Дольше `LATE` ответа не ждём.
const SCAN: f64 = 1.15;
const PATIENT: f64 = 20.0;
/// Уходящая сжимается вместе с островком, прежняя уступает место новой, копия летит к кнопке полки.
const AWAY: f64 = 0.26;
const YIELD: f64 = 0.22;
const FLING: f64 = 0.52;
/// Строка под названием сменяется.
const TURN: f64 = 0.3;

/// Дела на потом.
const WAIT: u8 = 0;
const GONE: u8 = 1;
const LATE: u8 = 2;
const LAND: u8 = 3;

pub(super) const FRAME: &str = "M4 8.500V6.500A2.500 2.500 0 0 1 6.500 4h2M15.500 4h2A2.500 2.500 0 0 1 20 6.500v2M20 15.500v2a2.500 2.500 0 0 1-2.500 2.500h-2M8.500 20h-2A2.500 2.500 0 0 1 4 17.500v-2O12 12 3";
const PIC: Key = Key(Part::Shot, "pic", 0);
const TRAY: &str = "M4 13.500h4.500l1 2.500h5l1-2.500H20M4 13.500 6.500 6h11L20 13.500V19H4z";
const DONE: &str = "M5.500 12.600l4.400 4.400L18.700 7.600";

/// Что написано под названием.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Said {
    #[default]
    Size,
    /// Курсор на картинке.
    Hint,
    Reading,
    Copied(usize),
    Empty,
    Saved,
    Shelf,
    Busy,
    Failed,
}

impl Said {
    fn words(self, (w, h): (u32, u32)) -> String {
        match self {
            Said::Size => format!("{w} × {h}"),
            Said::Hint => t!("Тяните в чат или папку", "Drag into a chat or folder").into(),
            Said::Reading => t!("Читаю текст…", "Reading the text…").into(),
            Said::Copied(n) => f!("Скопировано {n} {}", "Copied {n} {}", many(n, t!("слово", "word"), t!("слова", "words"), t!("слов", "words"))),
            Said::Empty => t!("Текста не нашлось", "No text found").into(),
            Said::Saved => t!("Сохранено", "Saved").into(),
            Said::Shelf => t!("Лежит на полке", "On the shelf").into(),
            Said::Busy => t!("Буфер обмена занят", "The clipboard is busy").into(),
            Said::Failed => t!("Не получилось", "It didn’t work").into(),
        }
    }

    /// С галочкой.
    fn good(self) -> bool {
        matches!(self, Said::Copied(_) | Said::Saved | Said::Shelf)
    }
}

struct One {
    id: u64,
    /// Размер снимка и место картинки в карточке.
    full: (u32, u32),
    side: (f32, f32),
    /// Файл, если он уже есть.
    path: Option<String>,
    since: f64,
    /// 0 большая посреди сцены, 100 на своём месте.
    fly: Spring,
    left: Option<f64>,
    /// Служба уже готовит файл.
    warm: bool,
    /// Свет за картинкой, её же цветом.
    tone: C,
}

impl One {
    fn pic(&self) -> String {
        format!("shot:{}", self.id)
    }

    /// Во сколько раз больше своего места картинка появляется.
    fn big(&self) -> f32 {
        (330.0 / self.side.0).min(205.0 / self.side.1).min(3.0)
    }
}

#[derive(Default)]
pub struct Card {
    now: Option<One>,
    /// Прежняя: ещё уходит.
    old: Option<One>,
    /// Карточка на островке.
    up: bool,
    /// Windows умеет читать текст.
    read: bool,
    /// Ширина правой половины: названия и кнопок.
    col: f32,
    /// Ждать, пока островок освободится, не дольше этого.
    until: f64,
    said: Said,
    /// Что на виду, что было до этого и когда сменилось.
    line: (Said, Said, f64),
    /// Чего ждём от службы.
    work: Option<&'static str>,
    /// Когда начали читать текст.
    scan: f64,
    /// С какого времени копия летит к кнопке полки и где эта кнопка.
    fling: Option<f64>,
    tray: (f32, f32),
    /// Картинку тянут: дальше перетаскивание ведёт Windows.
    pub(super) out: bool,
}

/// Место картинки: стороны верные, мелкую не растягиваем, но и тоньше `THIN` не делаем.
fn fit((w, h): (u32, u32), scale: f32) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let most = (BOX.0 / w).min(BOX.1 / h);
    let k = most.min((1.0 / scale).max(THIN / w.min(h)));
    (w * k, h * k)
}

/// Место картинки на сцене: посреди левой части карточки. `col`: ширина правой.
fn seat(side: (f32, f32), col: f32) -> R {
    let left = STAGE.0 / 2.0 - wide(side, col) / 2.0 + PAD + (side.0.max(ROOM) - side.0) / 2.0;
    r(left, TOP + (TALL - side.1) / 2.0, side.0, side.1)
}

fn wide(side: (f32, f32), col: f32) -> f32 {
    (PAD + side.0.max(ROOM) + GAP + col.max(LEAST) + GAP).ceil()
}

impl Isle {
    pub(super) fn shot_on(&self) -> bool {
        self.flag("shot", false)
    }

    /// Размер карточки: по картинке и кнопкам.
    pub(super) fn shot_size(&self) -> (f32, f32, f32) {
        (wide(self.shot_one().map_or(BOX, |o| o.side), self.shot.col), TALL, 30.0)
    }

    /// Нынешняя, а если карточка уходит, прежняя.
    fn shot_one(&self) -> Option<&One> {
        self.shot.now.as_ref().or(self.shot.old.as_ref())
    }

    /// Питомец сидит справа от названия.
    pub(super) fn shot_seat(&self) -> (f32, f32, f32) {
        (self.shot_size().0 / 2.0 - 28.0, 30.0, 28.0)
    }

    pub(super) fn shot_glow(&self) -> Option<C> {
        self.shot_one().map(|o| fade(o.tone, 0.2))
    }

    /// Новый снимок или новости о прежнем.
    pub(super) fn shot_heard(&mut self, v: &Value) {
        let Some(id) = v["id"].as_u64() else { return };
        self.live = true;
        if let (Some(w), Some(h)) = (v["w"].as_u64(), v["h"].as_u64()) {
            return self.shot_new(id, (w as u32, h as u32), v);
        }
        let Some(one) = self.shot.now.as_mut().filter(|o| o.id == id) else { return };
        if let Some(p) = v["path"].as_str() {
            one.path = Some(p.into());
        }
        if let Some(what) = v["fail"].as_str() {
            self.shot.out = false;
            self.shot_done(if what == "busy" { Said::Busy } else { Said::Failed }, 3.0);
        } else if let Some(n) = v["words"].as_u64() {
            self.shot_done(if n > 0 { Said::Copied(n as usize) } else { Said::Empty }, 3.0);
        } else if v["did"] == "save" {
            self.shot_done(Said::Saved, 4.0);
        } else if let (true, Some(p)) = (v["did"] == "shelf", v["path"].as_str()) {
            self.shelf_take(p);
            // пусть копия сначала долетит
            self.shot_done(Said::Shelf, 1.9);
        }
    }

    fn shot_new(&mut self, id: u64, full: (u32, u32), v: &Value) {
        if !self.shot_on() || self.spot.covered {
            return self.ask(json!({"t": "shot", "do": "gone", "id": id}));
        }
        let pic = format!("shot:{id}");
        let (side, tone) = match self.pics.pic(&pic) {
            Some(p) => {
                let some: Vec<u8> = p.0.chunks_exact(4).step_by(37).flatten().copied().collect();
                (fit((p.1, p.2), self.spot.scale), cover::tone(&some))
            }
            None => (fit(full, self.spot.scale), INK),
        };
        let one = One { id, full, side, path: v["path"].as_str().map(String::from), since: self.now, fly: Spring::at(if self.still { 100.0 } else { 0.0 }), left: None, warm: false, tone };
        // показать прежнюю могли и не успеть
        if let Some(was) = self.shot.now.replace(one).filter(|_| self.shot.up) {
            self.shot_leaves(was, YIELD);
        }
        let s = &mut self.shot;
        (s.read, s.work, s.fling, s.out, s.until) = (v["read"] == true, None, None, false, self.now + PATIENCE);
        (s.said, s.line) = (Said::Size, (Said::Size, Said::Size, -9.0));
        self.shot_wide();
        self.shot_show();
    }

    /// Правая половина по словам самой длинной кнопки: «Сохранить» становится «Показать в папке», и ничего не дёргается.
    fn shot_wide(&mut self) {
        let (read, shelf) = (self.shot.read, self.has("shelf"));
        if let Some(p) = &mut self.p {
            let more = if read { p.exact(t!("Текст", "Text"), TEXT) + 34.0 } else { 0.0 } + if shelf { 38.0 } else { 0.0 };
            self.shot.col = p.exact(t!("Показать в папке", "Show in folder"), TEXT) + 28.0 + more;
        }
    }

    fn shot_show(&mut self) {
        self.never(Due::Own(Part::Shot, WAIT));
        let Some(one) = &mut self.shot.now else { return };
        (one.since, self.shot.up) = (self.now, false);
        self.popup(Shot, HOLD);
        self.shot.up = self.pop == Some(Shot);
        if self.shot.up {
            self.pet.look(self.now, -2.2, 0.7);
            self.later(Due::Own(Part::Shot, LAND), 0.34);
        } else if self.now > self.shot.until {
            self.shot_drop();
        } else {
            self.later(Due::Own(Part::Shot, WAIT), 0.5);
        }
    }

    /// Зовётся из `go`: карточка ушла или её вытеснила другая, и картинка уходит вместе с ней.
    pub(super) fn shot_scene(&mut self) {
        if self.scene == Drop && self.pop == Some(Shot) {
            // к островку несут файл: место нужно ему
            self.pop = None;
            self.never(Due::Pop);
        }
        if self.shot.up && self.pop != Some(Shot) {
            self.shot.up = false;
            if let Some(one) = self.shot.now.take() {
                self.shot_leaves(one, AWAY);
            }
        }
    }

    fn shot_leaves(&mut self, mut one: One, long: f64) {
        self.ask(json!({"t": "shot", "do": "gone", "id": one.id}));
        one.left = Some(self.now);
        self.shot.old = Some(one);
        self.shot.work = None;
        if self.still {
            return self.shot_due(GONE);
        }
        self.later(Due::Own(Part::Shot, GONE), long + 0.05);
    }

    /// Модуль убрали, или показать снимок так и не вышло: забыть его сразу.
    pub(super) fn shot_drop(&mut self) {
        [WAIT, LATE, LAND].into_iter().for_each(|n| self.never(Due::Own(Part::Shot, n)));
        self.shot.out = false;
        if self.pop == Some(Shot) {
            return self.unpop();
        }
        if let Some(one) = self.shot.now.take() {
            self.ask(json!({"t": "shot", "do": "gone", "id": one.id}));
            self.shot_due(GONE);
        }
    }

    pub(super) fn shot_due(&mut self, n: u8) {
        match n {
            WAIT => self.shot_show(),
            GONE => {
                self.shot.old = None;
                let own = self.shot.now.as_ref().map(One::pic);
                self.pics.keep(|k| !k.starts_with("shot:") || own.as_deref() == Some(k));
            }
            LATE => self.shot_done(Said::Failed, 3.0),
            // картинка села: питомец рад
            LAND if self.shot.up => self.hop(5.0, 0.9),
            _ => {}
        }
    }

    /// Карточке рано уходить: на ней курсор, картинку тянут или служба ещё не ответила.
    pub(super) fn shot_stays(&self) -> bool {
        self.hover || self.shot.out || self.shot.work.is_some()
    }

    /// Ответ получен: сказать об этом и уйти через `long` секунд.
    fn shot_done(&mut self, said: Said, long: f64) {
        self.shot.work = None;
        self.never(Due::Own(Part::Shot, LATE));
        self.shot.said = said;
        if self.pop == Some(Shot) {
            self.later(Due::Pop, long);
        }
    }

    /// Файл отдали или передумали.
    pub(super) fn shot_back(&mut self) {
        self.shot.out = false;
        self.live = true;
        self.pet.look(self.now, -2.2, 0.7);
        if self.pop == Some(Shot) {
            self.later(Due::Pop, 2.5);
        }
    }

    // ---------- мышь ----------

    pub(super) fn shot_about(&self, name: &str) -> Option<&'static str> {
        match name {
            // подсказка встаёт на место ответа, а он сейчас важнее
            "text" if self.shot.said == Said::Size => Some(t!("Скопировать текст", "Copy the text")),
            "shelf" if self.shot.said != Said::Shelf => Some(t!("На полку", "To shelf")),
            _ => None,
        }
    }

    fn shot_ask(&mut self, what: &'static str) {
        let Some(id) = self.shot.now.as_ref().map(|o| o.id) else { return };
        self.ask(json!({"t": "shot", "do": what, "id": id}));
        if !matches!(what, "open" | "warm" | "drag") {
            (self.shot.work, self.shot.scan) = (Some(what), self.now);
            self.later(Due::Own(Part::Shot, LATE), PATIENT);
        }
    }

    pub(super) fn shot_click(&mut self, k: Key) {
        let path = self.shot.now.as_ref().and_then(|o| o.path.clone());
        match (k.1, path) {
            ("pic", _) => {
                self.shot_ask("open");
                self.unpop();
            }
            ("keep", Some(p)) => {
                self.ask(json!({"t": "events", "do": "reveal", "path": p}));
                self.unpop();
            }
            // прошлая просьба ещё не исполнена
            _ if self.shot.work.is_some() => {}
            ("keep", None) => self.shot_ask("save"),
            ("text", _) => {
                self.shot.said = Said::Reading;
                self.shot_ask("text");
            }
            ("shelf", _) if self.shot.said != Said::Shelf => {
                if !self.still {
                    self.shot.fling = Some(self.now);
                }
                self.shot_ask("shelf");
            }
            _ => {}
        }
    }

    pub(super) fn shot_carry(&mut self, what: Carry) {
        if what != Carry::Start || self.shot.now.is_none() {
            return;
        }
        self.unhand();
        self.shot.out = true;
        self.shot_ask("drag");
    }

    // ---------- движение ----------

    pub(super) fn shot_step(&mut self, dt: f32) -> bool {
        // взяли мышью: пока сдвинут, служба успеет сжать картинку
        if self.ui.held == Some(PIC) {
            if let Some(o) = self.shot.now.as_mut().filter(|o| o.path.is_none() && !o.warm) {
                o.warm = true;
                self.shot_ask("warm");
            }
        }
        let (now, s) = (self.now, &mut self.shot);
        if self.still {
            return false;
        }
        let mut busy = s.old.is_some() || now < s.line.2 + TURN + 0.2 || s.fling.is_some_and(|t| now < t + FLING + 0.35);
        if let Some(o) = s.now.as_mut().filter(|_| s.up) {
            let went = now - o.since;
            if went > HANG {
                o.fly.to = 100.0;
                busy |= o.fly.go(dt, FORCE);
            }
            busy |= went < SHINE.0 + SHINE.1 || s.work == Some("text");
        }
        busy
    }

    // ---------- рисунок ----------

    /// Правая половина: название, ответ и кнопки. Сама картинка рисуется поверх всего, см. `shot_over`.
    pub(super) fn shot_view(&mut self, p: &mut Paint, a: R) {
        let t = self.been(Shot);
        let Some((full, saved)) = self.shot_one().map(|o| (o.full, o.path.is_some())) else { return };
        let (col, was) = (self.shot.col.max(LEAST), p.alpha);
        let x = a.right() - GAP - col;
        let (seen, by) = self.rise(t, 0.16, 0.45);
        p.alpha = was * seen;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        let w = col - if self.pet_in() { 34.0 } else { 0.0 };
        lines(p, (x, a.y + 25.0), w, &[(t!("Снимок экрана", "Screenshot"), HEAD, INK)]);
        self.shot_line(p, r(x, a.y + 36.0, w, 18.0), full);
        p.pop();
        let y = a.y + TALL - PAD - 32.0;
        // первая кнопка: сохранить, а сохранённое показать. Слова сменяют друг друга, проезжая вверх
        let (key, wide) = (Key(Part::Shot, "keep", 0), p.exact(t!("Показать в папке", "Show in folder"), TEXT) + 28.0);
        let k = self.ui.tw(key, 0, saved as u8 as f32, 0.32, EASE);
        let (seen, by) = self.rise(t, 0.26, 0.45);
        let b = r(x, y, wide, 32.0);
        self.ui.hit(b, key, Kind::Push);
        let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.94));
        p.alpha = was * seen;
        p.push(b.mid(), (sink, sink), (0.0, by));
        p.fill(b, 16.0, mix(PLAIN.bg, PLAIN.hot, hot));
        for (t, seen, dy) in [(t!("Сохранить", "Save"), 1.0 - 2.0 * k, -9.0 * k), (t!("Показать в папке", "Show in folder"), 2.0 * k - 1.0, 9.0 * (1.0 - k))] {
            if seen > 0.01 {
                let own = p.alpha;
                p.alpha = own * seen;
                say(p, t, S { align: Align::Mid, ..TEXT }, r(b.x, b.y + dy, b.w, b.h), INK);
                p.alpha = own;
            }
        }
        p.pop();
        let mut at = x + wide + 6.0;
        if self.shot.read {
            let (seen, by) = self.rise(t, 0.33, 0.45);
            let w = p.exact(t!("Текст", "Text"), TEXT) + 28.0;
            p.alpha = was * seen;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            self.pill(p, Key(Part::Shot, "text", 0), r(at, y, w, 32.0), t!("Текст", "Text"), PLAIN);
            p.pop();
            at += w + 6.0;
        }
        if self.has("shelf") {
            let (seen, by) = self.rise(t, 0.4, 0.45);
            let (key, b) = (Key(Part::Shot, "shelf", 0), r(at, y, 32.0, 32.0));
            self.ui.hit(b, key, Kind::Push);
            self.shot.tray = b.mid();
            let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.9));
            // копия долетела: лоток проседает под ней и загорается цветом полки
            let fell = self.shot.fling.map_or(-1.0, |t| (self.now - t - FLING * 0.86) as f32);
            let bump = if (0.0..0.42).contains(&fell) { keys(fell / 0.42, &[(0.0, 0.0), (0.3, 1.0), (0.65, -0.35), (1.0, 0.0)]) } else { 0.0 };
            let lit = self.ui.tw(key, 0, (fell >= 0.0) as u8 as f32, 0.25, EASE);
            p.alpha = was * seen;
            p.push(b.mid(), (sink * (1.0 + 0.1 * bump), sink * (1.0 - 0.12 * bump)), (0.0, by + 3.0 * bump));
            p.fill(b, 16.0, mix(PLAIN.bg, PLAIN.hot, hot));
            p.icon(TRAY, r(b.x + 7.0, b.y + 7.0, 18.0, 18.0), mix(INK, self.look.shelf, lit), 1.8);
            p.pop();
        }
        p.alpha = was;
    }

    /// Строка под названием: прежние слова уезжают вверх и гаснут, новые приходят снизу, уже когда тех не видно.
    fn shot_line(&mut self, p: &mut Paint, a: R, full: (u32, u32)) {
        let now = self.now;
        let over = self.ui.over == Some(PIC) && self.scene == Shot;
        let want = if self.shot.said == Said::Size && (over || self.shot.out) { Said::Hint } else { self.shot.said };
        if want != self.shot.line.0 && (self.still || now >= self.shot.line.2 + TURN) {
            self.shot.line = (want, self.shot.line.0, now);
            self.live = true;
        }
        let (new, old, since) = self.shot.line;
        let k = if self.still { 1.0 } else { ((now - since) / TURN) as f32 };
        let was = p.alpha;
        for (what, seen, dy) in [(old, 1.0 - k / 0.4, -7.0 * bend(EASE_IN, k / 0.4)), (new, (k - 0.35) / 0.4, 8.0 * (1.0 - bend(OUT, (k - 0.35) / 0.65)))] {
            if seen <= 0.0 {
                continue;
            }
            p.alpha = was * seen.min(1.0);
            let mut x = a.x;
            if what.good() {
                let part = if self.still { 1.0 } else { bend(EASE_BOTH, ((now - since - 0.12) / 0.32) as f32) };
                p.trace(DONE, r(x - 1.0, a.y + dy + 1.5, 15.0, 15.0), GOOD, 2.4, part);
                x += 18.0;
            }
            say(p, &what.words(full), TEXT, r(x, a.y + dy, a.right() - x, a.h), if matches!(what, Said::Failed | Said::Busy) { AMBER } else { DIM });
        }
        p.alpha = was;
    }

    /// Поверх всего: картинка. Она прилетает больше самого островка и уходит, когда тот уже сжимается.
    pub(super) fn shot_over(&mut self, p: &mut Paint) {
        let mut s = std::mem::take(&mut self.shot);
        let k = self.press.x(self.now);
        p.push((self.stage.0 / 2.0, TOP), (k, k), (0.0, 0.0));
        if let Some(o) = &s.old {
            self.shot_pic(p, o, &s);
        }
        if let Some(o) = s.now.as_ref().filter(|_| s.up) {
            self.shot_pic(p, o, &s);
        }
        s.fling = s.fling.filter(|_| s.now.is_some());
        self.shot = s;
        // и подсказка: места в карточке мало, питомец не должен её закрывать
        if self.scene == Shot {
            self.tips(p);
        }
        p.pop();
    }

    fn shot_pic(&mut self, p: &mut Paint, o: &One, s: &Card) {
        let (now, mut a, was) = (self.now, seat(o.side, s.col), p.alpha);
        a.x += (self.stage.0 - STAGE.0) / 2.0;
        let ((cx, cy), big, round) = (a.mid(), o.big(), (a.w.min(a.h) * 0.22).min(13.0));
        let Some(pic) = self.pics.at(p, &o.pic(), a.h * big) else { return };
        // полёт: от большой, висящей под самым краем экрана, к месту в карточке
        let (f, went) = (o.fly.x / 100.0, if self.still { 99.0 } else { (now - o.since) as f32 });
        let from = (self.stage.0 / 2.0, TOP + 12.0 + a.h * big / 2.0);
        let (mut x, mut y) = (from.0 + (cx - from.0) * f, from.1 + (cy - from.1) * f);
        let mut k = (big + (1.0 - big) * f) * (0.93 + 0.07 * bend(OUT, went / 0.24));
        let mut seen = bend(EASE, went / 0.11);
        let mut lift = 1.0 - f.clamp(0.0, 1.0);
        if let Some(t) = o.left {
            let (t, mid) = ((now - t) as f32, self.stage.0 / 2.0);
            let (w, h) = ((self.w.x / wide(o.side, s.col)).min(1.0), (self.tall.x / TALL).min(1.0));
            if s.now.is_none() && matches!(self.scene, Idle | Peek | Track) {
                // сжимается вместе с самим островком, не выглядывая из него
                (x, y, k) = (mid + (x - mid) * w, TOP + (y - TOP) * h, k * w.min(h));
                seen *= 1.0 - bend(EASE_BOTH, (t / AWAY as f32 - 0.25) / 0.75);
            } else {
                let e = bend(EASE, t / YIELD as f32);
                (x, y, k, seen) = (mid + (x - mid) * w, y + 8.0 * e, k * (1.0 - 0.22 * e), seen * (1.0 - e));
            }
        } else {
            if self.scene == Shot {
                self.ui.hit(a, PIC, Kind::Carry);
            }
            let (hot, sink, out) = (self.ui.warm(PIC), self.ui.sink(PIC, 0.965), self.ui.tw(PIC, 0, s.out as u8 as f32, 0.4, OUT));
            (k, y) = (k * sink * (1.0 + 0.03 * hot + 0.04 * out), y - 1.5 * hot - 5.0 * out);
            (seen, lift) = (seen * (1.0 - 0.5 * out), lift.max(0.45 * hot).max(out));
        }
        p.alpha = was * seen;
        p.push((cx, cy), (k, k), (x - cx, y - cy));
        if lift > 0.01 && !p.plain {
            p.cast(r(a.x + 3.0, a.y + 6.0, a.w - 6.0, a.h - 5.0), round, 8.0, 0.6 * lift);
        }
        p.image(&pic, a, round, 1.0);
        let shine = (went - SHINE.0 as f32) / SHINE.1 as f32;
        if o.left.is_none() && (0.0..1.0).contains(&shine) {
            p.glint(a, round, (0.94, 0.34), bend(EASE_BOTH, shine), a.w.max(a.h) * 0.6, 0xffffff70);
        }
        // читают: полоса идёт сверху вниз, как в сканере
        let scan = self.ui.tw(PIC, 1, (s.work == Some("text")) as u8 as f32, 0.25, EASE);
        if scan > 0.004 && !self.still {
            p.alpha = was * seen * scan;
            p.glint(a, round, (0.0, 1.0), ((now - s.scan) / SCAN).fract() as f32, a.h * 0.7, 0x8fc0ffa0);
            p.alpha = was * seen;
        }
        p.border(a, round, 1.0 / k.max(0.2), 0xffffff26);
        p.pop();
        // копия летит к кнопке полки дугой
        let e = s.fling.filter(|_| o.left.is_none()).map_or(1.0, |t| ((now - t) / FLING) as f32);
        if e < 1.0 {
            let q = bend([0.45, 0.0, 0.3, 1.0], e);
            let ((tx, ty), small) = (s.tray, 14.0 / a.w.max(a.h));
            p.alpha = was * (1.0 - ((e - 0.78) / 0.22).max(0.0));
            let k = 1.0 + (small - 1.0) * q;
            p.push((cx, cy), (k, k), ((tx - cx) * q, (ty - cy) * q - 30.0 * 4.0 * q * (1.0 - q)));
            p.image(&pic, a, round, 1.0);
            p.border(a, round, 1.0, 0xffffff40);
            p.pop();
        }
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub(super) fn shot_report(&self) -> Value {
        let s = &self.shot;
        json!({
            "on": self.shot_on(), "id": s.now.as_ref().map(|o| o.id), "old": s.old.as_ref().map(|o| o.id), "up": s.up, "read": s.read, "out": s.out, "work": s.work,
            "side": s.now.as_ref().map(|o| o.side), "path": s.now.as_ref().and_then(|o| o.path.as_deref()), "fly": s.now.as_ref().map(|o| o.fly.x), "since": s.now.as_ref().map(|o| self.now - o.since),
            "said": s.now.as_ref().map(|o| s.line.0.words(o.full)), "wide": self.shot_size().0, "fling": s.fling.map(|t| self.now - t),
        })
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

    /// Прошло `secs` секунд: дела делаются по одному, движения успевают.
    fn wait(i: &mut Isle, secs: f64) {
        let till = i.now + secs;
        while i.now < till {
            i.now = (i.now + 0.05).min(till);
            i.overdue();
            i.step(0.05);
        }
    }

    fn give(i: &mut Isle, id: u64) {
        i.heard(&json!({"t": "shot", "id": id, "w": 1920, "h": 1080, "path": null, "read": true}));
    }

    fn click(i: &mut Isle, name: &'static str) {
        i.clicked(Key(Part::Shot, name, 0));
    }

    /// О чём с прошлого раза просили службу.
    fn asks(log: &Log) -> Vec<String> {
        log.lock().unwrap().drain(..).filter(|v| v["t"] == "shot").map(|v| format!("{} {}", v["do"].as_str().unwrap(), v["id"])).collect()
    }

    fn id(i: &Isle) -> Option<u64> {
        i.shot.now.as_ref().filter(|_| i.shot.up && i.pop == Some(Shot)).map(|o| o.id)
    }

    #[test]
    fn places() {
        for (size, side) in [((1920, 1080), (148.0, 83.25)), ((800, 600), (112.0, 84.0)), ((40, 30), (40.0, 30.0)), ((8, 8), (28.0, 28.0))] {
            assert_eq!(fit(size, 1.0), side, "{size:?}");
        }
        // точек экрана в точке сцены две: мелкая картинка там вдвое меньше
        assert_eq!(fit((100, 80), 2.0), (50.0, 40.0));
        for size in [(5000, 1), (1, 5000), (0, 0), (520, 104), (113, 340), (3000, 3000)] {
            let s = fit(size, 1.0);
            assert!(s.0 > 0.0 && s.1 > 0.0 && s.0 <= BOX.0 && s.1 <= BOX.1, "{size:?} {s:?}");
            let (a, w) = (seat(s, 200.0), wide(s, 200.0));
            assert!(a.x >= (STAGE.0 - w) / 2.0 + PAD - 0.01 && a.right() <= (STAGE.0 + w) / 2.0 - 200.0 - GAP - GAP + 1.0 && a.y >= TOP + PAD - 0.01 && w <= STAGE.0, "{size:?} {a:?}");
        }
    }

    /// Прилетел, постоял шесть секунд и ушёл. Как только ушёл, служба его забывает, а рисовать нечего.
    #[test]
    fn comes_and_goes() {
        let (mut i, log) = isle(json!({"shot": true}));
        give(&mut i, 1);
        assert!(id(&i) == Some(1) && i.shot.now.as_ref().unwrap().fly.x == 0.0 && i.shot_step(0.016));
        wait(&mut i, 2.0);
        assert!(i.shot.now.as_ref().unwrap().fly.x == 100.0 && !i.shot_step(0.016), "села и замерла");
        wait(&mut i, 3.8);
        assert!(id(&i) == Some(1) && asks(&log).is_empty());
        wait(&mut i, 0.4);
        assert!(id(&i).is_none() && i.scene == Idle && asks(&log) == ["gone 1"]);
        wait(&mut i, 0.5);
        assert!(i.shot.old.is_none() && !i.shot_step(0.016));
    }

    #[test]
    fn next_one() {
        let (mut i, log) = isle(json!({"shot": true}));
        give(&mut i, 1);
        wait(&mut i, 3.0);
        give(&mut i, 2);
        assert!(id(&i) == Some(2) && i.shot.old.as_ref().is_some_and(|o| o.id == 1) && asks(&log) == ["gone 1"]);
        // новости о прежнем уже ни к чему
        i.heard(&json!({"t": "shot", "id": 1, "path": "C:\\а.png"}));
        wait(&mut i, 4.0);
        assert!(id(&i) == Some(2) && i.shot.old.is_none() && i.shot.now.as_ref().unwrap().path.is_none(), "держится свои шесть секунд");
        // под курсором не уходит
        i.hover = true;
        wait(&mut i, 9.0);
        assert_eq!(id(&i), Some(2));
        i.hover = false;
        wait(&mut i, 2.0);
        assert!(id(&i).is_none() && asks(&log) == ["gone 2"]);
    }

    /// Модуль выключен или сверху игра: снимок сразу забыт.
    #[test]
    fn not_now() {
        let (mut i, log) = isle(json!({}));
        give(&mut i, 1);
        assert!(id(&i).is_none() && i.shot.now.is_none() && asks(&log) == ["gone 1"]);
        let (mut i, log) = isle(json!({"shot": true}));
        i.spot.covered = true;
        give(&mut i, 1);
        assert!(i.shot.now.is_none() && asks(&log) == ["gone 1"]);
        i.spot.covered = false;
        give(&mut i, 2);
        i.kept("shot", &json!(false));
        assert!(id(&i).is_none() && asks(&log) == ["gone 2"], "выключили при карточке");
    }

    /// Карточки таймера, «Фокуса» и напоминаний главнее, а сообщения подождут.
    #[test]
    fn manners() {
        let (mut i, log) = isle(json!({"shot": true}));
        i.popup(Done, 3.0);
        give(&mut i, 1);
        assert!(i.pop == Some(Done) && id(&i).is_none() && asks(&log).is_empty());
        wait(&mut i, 4.0);
        assert_eq!(id(&i), Some(1), "дождался");
        for s in [Note, Track, Device, Live, Game] {
            i.popup(s, 2.0);
            assert_eq!(id(&i), Some(1));
        }
        i.popup(Done, 20.0);
        assert!(id(&i).is_none() && asks(&log) == ["gone 1"]);
        // слишком долго занято: показывать уже поздно
        give(&mut i, 2);
        wait(&mut i, 10.0);
        assert!(i.shot.now.is_none() && asks(&log) == ["gone 2"]);
        // к островку поднесли файл
        i.unpop();
        give(&mut i, 3);
        i.heard(&json!({"t": "near", "on": true, "catch": true}));
        assert!(i.scene == Drop && i.pop.is_none() && i.shot.now.is_none() && asks(&log) == ["gone 3"]);
        i.heard(&json!({"t": "near", "on": false}));
        assert_eq!(i.scene, Idle);
    }

    #[test]
    fn buttons() {
        let (mut i, log) = isle(json!({"shot": true}));
        give(&mut i, 1);
        wait(&mut i, 1.0);
        click(&mut i, "text");
        click(&mut i, "text");
        click(&mut i, "keep");
        assert!(i.shot_about("text").is_none(), "подсказка закрыла бы ответ");
        assert_eq!(asks(&log), ["text 1"], "пока читает, других дел не берёт");
        wait(&mut i, 9.0);
        assert!(id(&i) == Some(1) && i.shot.said == Said::Reading, "без ответа не уходит");
        i.heard(&json!({"t": "shot", "id": 1, "words": 21}));
        assert_eq!(i.shot.said.words((1, 1)), "Скопировано 21 слово");
        i.heard(&json!({"t": "shot", "id": 1, "words": 0}));
        assert_eq!(i.shot.said, Said::Empty);
        i.heard(&json!({"t": "shot", "id": 1, "fail": "busy"}));
        assert_eq!(i.shot.said, Said::Busy);
        click(&mut i, "keep");
        i.heard(&json!({"t": "shot", "id": 1, "path": "C:\\а.png", "did": "save"}));
        assert!(i.shot.said == Said::Saved && asks(&log) == ["save 1"]);
        // уже сохранён: показать, а не сохранять снова
        click(&mut i, "keep");
        assert!(log.lock().unwrap().contains(&json!({"t": "events", "do": "reveal", "path": "C:\\а.png"})) && id(&i).is_none());
        // служба молчит: не ждём вечно
        give(&mut i, 2);
        click(&mut i, "keep");
        wait(&mut i, PATIENT + 0.2);
        assert_eq!(i.shot.said, Said::Failed);
        wait(&mut i, 4.0);
        assert!(id(&i).is_none());
    }

    #[test]
    fn to_shelf() {
        let (mut i, log) = isle(json!({"shot": true}));
        give(&mut i, 1);
        wait(&mut i, 1.0);
        click(&mut i, "shelf");
        assert!(i.shot.fling.is_some() && asks(&log) == ["shelf 1"] && i.shot_about("shelf").is_some());
        i.heard(&json!({"t": "shot", "id": 1, "path": "C:\\а.png", "did": "shelf"}));
        assert!(i.shot_about("shelf").is_none() && i.shot.said == Said::Shelf && log.lock().unwrap().iter().any(|v| v["k"] == "files" && v["v"] == json!(["C:\\а.png"])));
        click(&mut i, "shelf");
        assert!(asks(&log).is_empty(), "второй раз класть нечего");
        wait(&mut i, 3.0);
        assert!(id(&i).is_none() && !i.shot_step(0.016));
    }

    /// Взяли мышью: файл готовится заранее, карточка ждёт, пока его не отдадут.
    #[test]
    fn dragging() {
        let (mut i, log) = isle(json!({"shot": true}));
        give(&mut i, 1);
        i.ui.held = Some(PIC);
        wait(&mut i, 0.5);
        i.ui.held = None;
        i.shot_carry(Carry::Start);
        assert!(i.shot.out && asks(&log) == ["warm 1", "drag 1"]);
        wait(&mut i, 15.0);
        assert_eq!(id(&i), Some(1));
        i.heard(&json!({"t": "dragged", "ok": true}));
        assert!(!i.shot.out);
        wait(&mut i, 3.0);
        assert!(id(&i).is_none() && asks(&log) == ["gone 1"]);
        // щелчок открывает
        give(&mut i, 2);
        click(&mut i, "pic");
        assert!(asks(&log) == ["open 2", "gone 2"] && id(&i).is_none());
    }

    /// Без анимаций: всё сразу на своих местах, кадры не нужны.
    #[test]
    fn quiet() {
        let (mut i, _) = isle(json!({"shot": true}));
        i.still = true;
        give(&mut i, 1);
        assert!(i.shot.now.as_ref().unwrap().fly.x == 100.0 && !i.shot_step(0.016));
        click(&mut i, "shelf");
        assert!(i.shot.fling.is_none());
        give(&mut i, 2);
        assert!(i.shot.old.is_none() && !i.shot_step(0.016));
    }
}
