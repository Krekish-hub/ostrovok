//! Живые события: загрузки, копирование, звонок. Началось: плашка на пару секунд, потом событие каплей отрывается
//! от островка и живёт кружком справа. Кончилось: кольцо замыкается, рисуется галочка, и плашка говорит «Готово».
//! Что происходит на компьютере, узнаёт `src/events`, здесь только вид.
use super::pops::lines;
use super::shelf::weigh;
use super::ui::{fade, Key, Part, Skin, NEW, PLAIN};
use super::*;
use crate::paint::{r, R, S, TEXT};

const ARROW: &str = "M12 4.5v14M6 12.7l6 6 6-6";
const SHEETS: &str = "M9 9h10.5v10.5H9zM15 9V4.5H4.5V15H9";
const WINDOW: &str = "M4 5.5h16v13H4zM4 10h16";
const MIC: &str = "M12 3a3 3 0 0 0-3 3v5.5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5.8 11.5a6.2 6.2 0 0 0 12.4 0M12 17.7v3.3";
const SLASH: &str = "M4.2 3.8L19.8 20.2";
const MIC_OFF: &str = "M12 3a3 3 0 0 0-3 3v5.5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5.8 11.5a6.2 6.2 0 0 0 12.4 0M12 17.7v3.3M4.2 3.8L19.8 20.2";
const TICK: &str = "M5.5 12.6l4.4 4.4L18.7 7.6";
const PAUSE: &str = "M9 6.5v11M15 6.5v11";
const CROSS: &str = "M7 7l10 10M17 7L7 17";
const PROMPT: &str = "M5 6.5l5.5 5.5L5 17.5M13 18h6.5";
const OPEN: &str = "M10 5H5v14h14v-5M14 4.5h5.5V10M19.5 4.5L11 13";
const SHELF: &str = "M4 14v4a2.5 2.5 0 0 0 2.5 2.5h11A2.5 2.5 0 0 0 20 18v-4M12 3.5v10M8 9.5l4 4 4-4";
const FOLDER: &str = "M3.5 7.2A1.7 1.7 0 0 1 5.2 5.5h4l2.2 2.6h7.4a1.7 1.7 0 0 1 1.7 1.7v7.5a1.7 1.7 0 0 1-1.7 1.7H5.2a1.7 1.7 0 0 1-1.7-1.7z";

/// Плашка о начале и о конце, секунды. Конец держим дольше: на нём кнопки.
const HELLO: f64 = 2.4;
const BYE: f64 = 4.0;
/// Сколько кружок показывает галочку, прежде чем скажет плашка.
const TICKED: f64 = 1.0;
/// Мелкие файлы говорят о себе не чаще.
const RARE: f64 = 10.0;
/// Плашку не раскрыть (смотрят другое): столько ждём, потом событие просто уходит. Дольше карточки после игры.
const PATIENCE: f64 = 12.0;
/// На сколько точек капля отходит, прежде чем оторваться.
const BREAK: f32 = 6.6;

/// Та же программа снова взяла микрофон раньше, чем через столько: о ней уже говорили.
const AGAIN: f64 = 600.0;

/// Номера дел.
const TOLD: u8 = 0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Call,
    Load,
    Copy,
    App,
    /// Из чужого сценария, `--live`.
    Own,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    On,
    Wait,
    Stuck,
    Done,
}

#[derive(Clone)]
struct One {
    id: String,
    what: What,
    state: State,
    /// Имя файла или программы и что с ним делают (`copy`, `move`, `extract`, `explorer`).
    name: String,
    how: String,
    /// Доля от 0 до 1, если известна; сама стрелка кольца.
    part: Option<f32>,
    ring: Tw,
    size: f64,
    speed: f64,
    left: Option<f64>,
    path: String,
    muted: bool,
    many: bool,
    /// Слова сценария и чем у него кончилось.
    note: String,
    failed: bool,
    /// Мелкий файл: было только «Готово».
    small: bool,
    ended: f64,
}

impl One {
    fn read(v: &Value) -> Option<One> {
        let (t, n) = (|k: &str| v[k].as_str().unwrap_or("").to_string(), |k: &str| v[k].as_f64().filter(|n| n.is_finite() && *n >= 0.0));
        let what = match v["kind"].as_str()? {
            "call" => What::Call,
            "load" => What::Load,
            "copy" => What::Copy,
            "app" => What::App,
            "own" => What::Own,
            _ => return None,
        };
        let state = match v["state"].as_str()? {
            "on" => State::On,
            "wait" => State::Wait,
            "stuck" => State::Stuck,
            "done" => State::Done,
            _ => return None,
        };
        let part = n("part").map(|p| p.min(1.0) as f32);
        Some(One { id: t("id"), what, state, name: t("name"), how: t("what"), part, ring: Tw::at(part.unwrap_or(0.0)), size: n("size").unwrap_or(0.0), speed: n("speed").unwrap_or(0.0), left: n("left"), path: t("path"), muted: v["muted"] == true, many: v["many"] == true, note: t("note"), failed: v["failed"] == true, small: v["small"] == true, ended: 0.0 })
    }

    fn done(&self) -> bool {
        self.state == State::Done
    }

    fn title(&self) -> &str {
        match self.what {
            What::Load if self.name.is_empty() => t!("Загрузка файла", "File download"),
            What::Copy if self.name.is_empty() => t!("Файлы", "Files"),
            What::App if self.name.is_empty() => t!("Программа", "App"),
            _ => &self.name,
        }
    }

    /// Вторая строка плашки.
    fn sub(&self) -> String {
        if !self.note.is_empty() {
            return self.note.clone();
        }
        if self.failed {
            return t!("Не вышло", "It didn’t work").into();
        }
        let size = if self.size > 0.0 { weigh(self.size) } else { String::new() };
        let speed = if self.speed >= 1000.0 { f!("{}/с", "{}/s", weigh(self.speed)) } else { String::new() };
        let left = self.left.map(|s| f!("осталось {}", "{} left", term(s))).unwrap_or_default();
        let act = match (self.how.as_str(), self.done()) {
            ("move", false) => t!("Перемещение", "Moving"),
            ("move", true) => t!("Перемещено", "Moved"),
            ("extract", false) => t!("Распаковка", "Unpacking"),
            ("extract", true) => t!("Распаковано", "Unpacked"),
            ("explorer", false) => t!("Работает с файлами", "Working with files"),
            (_, true) if self.what == What::Copy => t!("Скопировано", "Copied"),
            (_, true) => t!("Готово", "Done"),
            _ if self.what == What::Copy => t!("Копирование", "Copying"),
            _ => "",
        };
        match (self.what, self.state) {
            (What::Call, _) if self.muted => t!("микрофон выключен", "microphone is off").into(),
            (What::Call, _) if self.many => t!("слушают микрофон", "are using the microphone").into(),
            (What::Call, _) => t!("слушает микрофон", "is using the microphone").into(),
            (What::Load, State::Done) => join(&[t!("Скачано", "Downloaded"), &size]),
            (_, State::Done) => act.into(),
            (What::Load, State::Wait) => join(&[t!("Ждёт", "Waiting"), &size]),
            (_, State::Wait) => t!("Пауза", "Pause").into(),
            (_, State::Stuck) => t!("Не получается, посмотрите в окне", "Something’s wrong, check its window").into(),
            (What::Load, _) if self.left.is_some() => join(&[&left, &speed]),
            (What::Load, _) if size.is_empty() => t!("Начинается", "Starting").into(),
            (What::Load, _) => join(&[&size, &speed]),
            _ if act.is_empty() && left.is_empty() => t!("Идёт работа", "Working").into(),
            _ if act.is_empty() => left,
            _ => join(&[act, &left]),
        }
    }

    /// Крутится без процента.
    fn blind(&self) -> bool {
        self.what != What::Call && self.state == State::On && self.part.is_none()
    }

    fn percent(&self) -> Option<String> {
        self.part.filter(|_| !self.done() && self.what != What::Call).map(|p| format!("{}%", (p * 100.0).floor()))
    }

    fn shape(&self) -> &'static str {
        match self.what {
            What::Call => MIC,
            What::Load => ARROW,
            What::Copy => SHEETS,
            What::App => WINDOW,
            What::Own => PROMPT,
        }
    }

    /// Нужно внимание человека: вторая строка цветом.
    fn sore(&self) -> bool {
        self.muted || self.failed || self.state == State::Stuck
    }
}

fn join(all: &[&str]) -> String {
    all.iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

/// Сколько осталось, словами: «12 с», «3 мин», «1 ч 20 мин».
fn term(s: f64) -> String {
    match s.round() as u64 {
        s @ 0..=59 => f!("{} с", "{} s", s.max(1)),
        s @ 60..=3599 => f!("{} мин", "{} min", (s + 30) / 60),
        s => f!("{} ч {} мин", "{} h {} min", s / 3600, s % 3600 / 60),
    }
}

/// Что в кружке: музыка или событие.
#[derive(Clone, PartialEq, Debug)]
enum Face {
    Music,
    Event(String),
}

#[derive(Default)]
pub struct Events {
    all: Vec<One>,
    /// О чём плашка, которую раскрыл сам островок. Пусто: плашку раскрыл человек, и на ней всё.
    told: Vec<String>,
    /// Что на плашке: пока она уходит, событий уже может не быть.
    plate: Vec<One>,
    /// Плашку раскрыли из кружка: он остаётся под курсором, хоть его и не видно.
    hand: bool,
    face: Option<Face>,
    /// Когда сменилось содержимое кружка и вид плашки.
    turned: f64,
    laid: (usize, bool, f64),
    roll: Roll,
    /// Когда последний раз говорили о мелком файле.
    rare: Option<f64>,
    /// Чей звонок был последним и когда его видели.
    rang: Option<(String, f64)>,
    /// Капля уже оторвалась.
    free: bool,
}

impl Isle {
    fn event_key(name: &'static str, n: usize) -> Key {
        Key(Part::Events, name, n)
    }

    fn events_on(&self) -> bool {
        self.flag("events", true)
    }

    /// Можно ли раскрыться самим. Важнее всё, чем человек занят, уведомления и таймер.
    fn events_may(&self) -> bool {
        !self.hover && !self.open && !self.near && !self.spot.covered && matches!(self.pop, None | Some(Track | Live)) && !self.launch_held() && !self.sky_held() && !self.knobs_held()
    }

    // ---------- сообщения ----------

    pub(super) fn events_heard(&mut self, v: &Value) {
        let id = v["id"].as_str().unwrap_or("");
        let at = self.events.all.iter().position(|o| o.id == id);
        if v["state"] == "gone" || !self.events_on() {
            if let Some(n) = at {
                let o = self.events.all.remove(n);
                if o.what == What::Call {
                    self.events.rang = Some((o.name, self.now));
                }
                self.events_left();
            }
            return;
        }
        let Some(mut new) = One::read(v) else { return };
        if new.done() {
            return self.event_done(at, new);
        }
        let now = self.now;
        let Some(n) = at else {
            let id = new.id.clone();
            let mut told = false;
            if new.what == What::Call {
                told = self.events.rang.as_ref().is_some_and(|(who, t)| *who == new.name && now - t < AGAIN);
                self.events.rang = Some((new.name.clone(), now));
            }
            self.events.all.push(new);
            if !told && self.events_may() {
                self.tell_event(id, HELLO);
            }
            return self.go();
        };
        let was = &mut self.events.all[n];
        // кольцо двигаем, когда это видно на глаз: доля приходит чаще, чем меняется картинка
        new.ring = was.ring;
        if let Some(p) = new.part {
            let by = (p - was.ring.b).abs();
            if was.part.is_none() || by > 0.03 {
                new.ring.go(now, p, if self.still { 0.0 } else { 0.5 }, 0.0, OUT);
            } else if by >= 0.004 {
                new.ring = Tw::at(p);
            }
        }
        let moved = new.ring.b != was.ring.b;
        let other = (was.state, was.muted, was.part.is_some()) != (new.state, new.muted, new.part.is_some());
        *was = new;
        let face = self.events_face();
        if other || face != self.events.face {
            return self.go();
        }
        // плашка на виду: на ней ещё и числа
        self.live |= self.scene == Live || moved && self.sat.to > 0.0 && face == Some(Face::Event(id.into()));
    }

    fn event_done(&mut self, at: Option<usize>, mut new: One) {
        (new.ended, new.part) = (self.now, Some(1.0));
        let shown = self.pop == Some(Live);
        match at {
            Some(n) => {
                let was = &mut self.events.all[n];
                new.ring = was.ring;
                new.ring.go(self.now, 1.0, if self.still { 0.0 } else { 0.45 }, 0.0, OUT);
                if new.name.is_empty() {
                    new.name = std::mem::take(&mut was.name);
                }
                *was = new;
            }
            // сценарий сказал только о конце: кольцо замыкается у нас на глазах, а дальше всё как обычно
            None if new.what == What::Own => {
                new.ring = Tw::at(0.0);
                new.ring.go(self.now, 1.0, if self.still { 0.0 } else { 0.45 }, 0.0, OUT);
                self.events.all.push(new);
            }
            // о мелком файле раньше не говорили. Без спешки: десять картинок подряд не должны мелькать десятью плашками
            None => {
                let early = self.events.rare.is_some_and(|t| self.now - t < RARE);
                if !self.events_may() || early && !shown {
                    return;
                }
                self.events.rare = Some(self.now);
                self.events.all.retain(|o| !(o.small && o.done()));
                self.events.told.clear();
                new.ring = Tw::at(1.0);
                let id = new.id.clone();
                self.events.all.push(new);
                self.tell_event(id, BYE - 1.0);
                return self.go();
            }
        }
        self.later(Due::Own(Part::Events, TOLD), if shown { 0.0 } else { TICKED });
        self.go();
    }

    /// Раскрыть плашку об одном событии. Предыдущая ещё на виду: теперь на ней оба.
    fn tell_event(&mut self, id: String, long: f64) {
        if self.pop != Some(Live) {
            self.events.told.clear();
            self.events.hand = false;
        } else if self.events.told.is_empty() {
            return; // раскрыл человек, там и так всё
        }
        if !self.events.told.contains(&id) {
            self.events.told.push(id);
        }
        self.popup(Live, long);
    }

    pub(super) fn events_due(&mut self, n: u8) {
        if n != TOLD {
            return;
        }
        let now = self.now;
        let ready: Vec<String> = self.events.all.iter().filter(|o| o.done()).map(|o| o.id.clone()).collect();
        if ready.is_empty() {
            return;
        }
        if self.pop == Some(Live) && self.events.told.is_empty() {
            // человек смотрит список: готовое побудет на нём, пока он не уйдёт
            return;
        }
        if self.events_may() || self.pop == Some(Live) {
            return ready.into_iter().for_each(|id| self.tell_event(id, BYE));
        }
        self.events.all.retain(|o| !o.done() || now - o.ended < PATIENCE);
        if self.events.all.iter().any(|o| o.done()) {
            self.later(Due::Own(Part::Events, TOLD), 1.0);
        }
        self.events_left();
    }

    /// Какие-то события ушли.
    fn events_left(&mut self) {
        let all = &self.events.all;
        self.events.told.retain(|id| all.iter().any(|o| o.id == *id));
        if self.pop == Some(Live) && (all.is_empty() || self.events.told.is_empty() && !self.events.hand) {
            return self.unpop();
        }
        self.go();
    }

    /// Настройку «Показывать события» переключили.
    pub(super) fn events_flip(&mut self, on: bool) {
        self.ask(json!({"t": "events", "on": on}));
        if !on {
            self.events.all.clear();
            self.events_left();
        }
    }

    // ---------- что в кружке ----------

    /// Главное: только что закончившееся, выключенный микрофон, потом то, что кончится раньше. Обычный звонок
    /// в покое не показываем: сказали о нём один раз, и хватит. Навели на островок, и кружок с выключателем рядом.
    fn events_face(&self) -> Option<Face> {
        let all = &self.events.all;
        let own = |o: &One| Some(Face::Event(o.id.clone()));
        if let Some(o) = all.iter().rfind(|o| o.done()).or_else(|| all.iter().find(|o| o.what == What::Call && o.muted)) {
            return own(o);
        }
        let call = all.iter().find(|o| o.what == What::Call).filter(|_| self.scene == Peek);
        let rest = |o: &One| match o.left {
            // на виду остаётся прежнее, пока другое не обгонит его заметно: иначе кружок прыгал бы туда и обратно
            Some(s) if self.events.face == own(o) => s * 0.7,
            Some(s) => s,
            None => 1e9,
        };
        all.iter().filter(|o| o.what != What::Call).min_by(|a, b| rest(a).total_cmp(&rest(b))).or(call).and_then(own)
    }

    /// Зовётся из `go`: выходит ли кружок при этой сцене.
    pub(super) fn events_sat(&mut self) -> bool {
        let music = self.timer.is_some() && self.alive;
        let face = self.events_face();
        // рядом с низкими плашками кружку место есть: выключенный микрофон видно и пока крутят громкость
        let room = matches!(self.scene, Idle | Peek) || face.is_some() && matches!(self.scene, Track | Vol | Bright | Power);
        let face = face.or(music.then_some(Face::Music));
        if face.is_some() && face != self.events.face {
            self.events.turned = self.now;
        }
        // без событий и музыки в кружке остаётся прежнее, пока он прячется
        self.events.face = face.clone().or(self.events.face.take().filter(|_| self.sat.x > 0.0));
        room && face.is_some()
    }

    /// Зовётся в конце `go`.
    pub(super) fn events_scene(&mut self) {
        if self.scene == Live {
            let list = self.events_list();
            let laid = (list.len(), list.iter().any(One::done));
            if (self.events.laid.0, self.events.laid.1) != laid {
                self.events.laid = (laid.0, laid.1, self.now);
            }
            self.events.plate = list;
            return;
        }
        // о конце уже сказали или плашку перебило другое
        let told = std::mem::take(&mut self.events.told);
        let had = self.events.all.len();
        if self.pop != Some(Live) {
            let hand = std::mem::take(&mut self.events.hand);
            self.events.all.retain(|o| !o.done() || !hand && !told.contains(&o.id));
            let all = &self.events.all;
            self.pics.keep(|k| !k.starts_with("event:") || all.iter().any(|o| k[6..] == *o.id));
        } else {
            self.events.told = told;
        }
        if had != self.events.all.len() {
            self.go();
        }
    }

    /// В кружке музыка.
    pub(super) fn sat_tune(&self) -> bool {
        self.sat.to > 0.0 && self.events.face == Some(Face::Music)
    }

    /// Точка на кружке, а в нём событие.
    pub(super) fn on_event(&self, x: f32, y: f32) -> bool {
        self.on_sat(x, y) && matches!(self.events.face, Some(Face::Event(_)))
    }

    /// Навели на кружок или щёлкнули по нему: плашка обо всём, что идёт.
    pub(super) fn events_open(&mut self) {
        if self.open || self.near || !matches!(self.pop, None | Some(Track | Vol | Scene::Bright | Power | Live)) {
            return;
        }
        self.events.told.clear();
        self.events.hand = true;
        self.popup(Live, 0.6);
    }

    /// Сколько места справа от островка тоже его: кружок или то место, где он был под курсором.
    pub(super) fn events_side(&self) -> u32 {
        if self.sat.to > 0.0 || self.scene == Live && self.events.hand { 42 } else { 0 }
    }

    fn events_list(&self) -> Vec<One> {
        let mut all: Vec<One> = self.events.all.iter().filter(|o| self.events.told.is_empty() || self.events.told.contains(&o.id)).cloned().collect();
        all.sort_by(|a, b| (!a.done(), a.what != What::Call, a.left.unwrap_or(1e9)).partial_cmp(&(!b.done(), b.what != What::Call, b.left.unwrap_or(1e9))).unwrap_or(std::cmp::Ordering::Equal));
        all.truncate(3);
        all
    }

    pub(super) fn events_size(&self) -> (f32, f32, f32) {
        match &self.events_list()[..] {
            [] | [_] if !self.events_list().first().is_some_and(One::buttons) => (364.0, 66.0, 30.0),
            [] | [_] => (364.0, 112.0, 32.0),
            all => (380.0, 16.0 + 46.0 * all.len() as f32, 30.0),
        }
    }

    pub(super) fn events_glow(&self) -> C {
        self.events_list().first().map_or(0, |o| self.event_tone(o) & !255 | 0x2c)
    }

    fn event_tone(&self, o: &One) -> C {
        match (o.what, o.state) {
            (What::Call, _) => if o.muted { WARN } else { GOOD },
            _ if o.failed => WARN,
            (_, State::Done) => GOOD,
            (_, State::Stuck) => WARN,
            (_, State::Wait) => AMBER,
            (What::Load, _) => 0x8fd0ffff,
            (What::Copy, _) => self.look.shelf,
            (What::App, _) => 0xb69cffff,
            (What::Own, _) => 0xff9ecbff,
        }
    }

    // ---------- движение ----------

    /// Капля отрывается, когда островок почти сжался, и мягче, чем движется он сам.
    pub(super) fn sat_step(&mut self, dt: f32) -> bool {
        let out = self.sat.to > self.sat.x;
        if out && self.sat.x <= 0.0 && self.tall.x > 58.0 {
            return true;
        }
        let busy = self.sat.go(dt, if self.sat.to > 0.0 { (115.0, 14.6) } else { (300.0, 32.0) });
        let gap = sat_gap(self.sat.x / 100.0);
        if gap > BREAK && !self.events.free && !self.still {
            // оторвалась: островок чуть отдаёт назад
            self.w.v -= 90.0;
        }
        self.events.free = gap > BREAK;
        busy
    }

    pub(super) fn events_step(&mut self, _dt: f32) -> bool {
        let now = self.now;
        let sat = self.sat.x > 0.0;
        let all = &self.events.all;
        let live = self.scene == Live || self.views[Live as usize].busy(now);
        (sat || live) && (all.iter().any(|o| o.ring.busy(now) || o.done() && now < o.ended + 1.0) || now < self.events.turned + 0.4)
            || live && (self.events.roll.busy(now) || now < self.events.laid.2 + 0.3)
    }

    /// Кольцо без процента на виду: крутится, но не чаще 60 кадров.
    pub(super) fn events_spin(&self) -> bool {
        if self.still || self.spot.covered {
            return false;
        }
        let face = |o: &One| self.sat.x > 0.0 && self.events.face == Some(Face::Event(o.id.clone()));
        self.scene == Live && self.events_list().iter().any(One::blind) || self.events.all.iter().any(|o| o.blind() && face(o))
    }

    // ---------- кружок ----------

    /// Место кружка: отступ от правого края островка растёт вместе с `sat`.
    fn sat_place(&self, right: f32) -> (R, f32) {
        let out = self.sat.x / 100.0;
        (r(right - 38.0 + 46.0 * out, TOP + sat_low(self.tall.x, self.edge.x(self.now)), 34.0, 34.0), 0.45 + 0.55 * out.min(1.0))
    }

    /// Кружок целиком: середина, величина, вытянут ли на ходу и насколько виден.
    pub(super) fn sat_shape(&self, right: f32) -> ((f32, f32), f32, f32, f32) {
        let out = self.sat.x / 100.0;
        let (a, k) = self.sat_place(right);
        let long = if self.still { 0.0 } else { (self.sat.v.abs() * 0.0003).min(0.12) };
        (a.mid(), k, long, if out <= 0.02 { 0.0 } else { (out * 2.5).min(1.0) })
    }

    /// Сам кружок, под островком.
    pub(super) fn beside(&mut self, p: &mut Paint, right: f32) {
        let (mid, k, long, seen) = self.sat_shape(right);
        if seen <= 0.0 {
            return;
        }
        let a = r(mid.0 - 17.0, mid.1 - 17.0, 34.0, 34.0);
        p.alpha = seen;
        // на ходу капля вытянута
        p.push(mid, (k * (1.0 + long), k * (1.0 - long)), (0.0, 0.0));
        draw::shell(p, a, 17.0, self.skin());
        p.border(a, 17.0, 1.0, self.rim());
        p.pop();
        p.alpha = 1.0;
    }

    /// Перемычка и то, что в кружке: поверх островка.
    pub(super) fn beside_over(&mut self, p: &mut Paint, right: f32) {
        let out = self.sat.x / 100.0;
        if out <= 0.02 {
            return;
        }
        let (a, k) = self.sat_place(right);
        let (x, y) = a.mid();
        let gap = sat_gap(out);
        // к высокой плашке капля просто прячется за край
        if self.tall.x < 46.0 && self.veil.x(self.now) > 0.99 {
            let half = (self.tall.x / 2.0).min(20.0);
            if let Some([body, over, under]) = neck((right - half, TOP + half), half, (x, y), 17.0 * k, gap) {
                if let Some(g) = p.path(&body) {
                    p.cover(&g, self.look.bg);
                }
                // бок выреза прямой, а перемычка считает его круглым: внутрь островка её край не пускаем
                let cut = self.edge.b > 0.0;
                if cut {
                    p.clip(r(right - 0.5, 0.0, 90.0, 90.0));
                }
                for side in [over, under] {
                    if let Some(g) = p.path(&side) {
                        p.stroke(&g, self.rim(), 1.0);
                    }
                }
                if cut {
                    p.unclip();
                }
            }
        }
        // пока кружок под островком, содержимого не видно
        let seen = ((gap + 9.0) / 12.0).clamp(0.0, 1.0);
        if seen <= 0.0 {
            return;
        }
        let new = if self.still { 1.0 } else { bend(OUT, ((self.now - self.events.turned) / 0.4) as f32) };
        let size = k * (0.6 + 0.4 * new);
        p.alpha = seen * new;
        p.push((x, y), (size, size), (0.0, 0.0));
        match self.events.face.clone() {
            Some(Face::Music) => self.art(p, a.grow(-5.0), 12.0),
            Some(Face::Event(id)) => {
                if let Some(o) = self.events.all.iter().find(|o| o.id == id).cloned() {
                    self.dial_of(p, &o, (x, y), 34.0);
                }
            }
            None => {}
        }
        p.pop();
        p.alpha = 1.0;
    }

    /// Кольцо события со значком внутри, на круге стороной `side`.
    fn dial_of(&mut self, p: &mut Paint, o: &One, (x, y): (f32, f32), side: f32) {
        let (now, c, k) = (self.now, self.event_tone(o), side / 34.0);
        let mid = |side: f32| r(x - side / 2.0, y - side / 2.0, side, side);
        if o.what == What::Call {
            // у звонка нет хода: только значок, и выключенный микрофон заметен сразу
            p.fill(mid(26.0 * k), 13.0 * k, fade(c, 0.2));
            let b = mid(17.0 * k);
            p.icon(MIC, b, c, 2.0);
            if o.muted {
                p.icon(SLASH, b, self.look.bg | 255, 5.0);
                p.icon(SLASH, b, c, 2.0);
            }
            return;
        }
        let (far, bold) = (12.4 * k, 2.7 * k);
        p.arc((x, y), far, 1.0, fade(c, 0.22), bold);
        if o.blind() {
            // дуга бежит по кругу и сама то короче, то длиннее
            let t = if self.still { 0.3 } else { now % 1200.0 };
            let part = 0.27 + 0.13 * (t * 2.1).sin() as f32;
            p.spin((x, y), (t * 290.0 % 360.0) as f32);
            p.arc((x, y), far, part, c, bold);
            p.pop();
        } else {
            p.arc((x, y), far, o.ring.x(now), c, bold);
        }
        if o.done() {
            let part = if self.still { 1.0 } else { bend(EASE_OUT, ((now - o.ended - 0.3) / 0.4) as f32) };
            return p.trace(if o.failed { CROSS } else { TICK }, mid(15.0 * k), c, 2.8, part);
        }
        let b = mid(12.5 * k);
        if o.state == State::Wait {
            return p.icon(PAUSE, b, c, 2.8);
        }
        match self.pics.at(p, &format!("event:{}", o.id), 14.0 * k).filter(|_| o.what == What::App) {
            Some(pic) => p.image(&pic, mid(14.0 * k), 3.0 * k, 1.0),
            None => p.icon(o.shape(), b, INK, 2.4),
        }
    }

    // ---------- плашка ----------

    pub(super) fn live_view(&mut self, p: &mut Paint) {
        if self.scene == Live {
            self.events.plate = self.events_list();
        }
        let list = std::mem::take(&mut self.events.plate);
        let was = p.alpha;
        // вид сменился на ходу: новое проявляется
        p.alpha *= if self.still { 1.0 } else { bend(EASE, ((self.now - self.events.laid.2) / 0.3) as f32) };
        let mid = self.stage.0 / 2.0;
        match &list[..] {
            [] => {}
            [one] => self.live_one(p, one, r(mid - 182.0, TOP, 364.0, 66.0)),
            all => {
                for (n, o) in all.iter().enumerate() {
                    self.live_row(p, o, n, r(mid - 190.0, TOP + 8.0 + 46.0 * n as f32, 380.0, 46.0));
                }
            }
        }
        p.alpha = was;
        self.events.plate = list;
    }

    /// Картинка события: значок программы, сам файл или кольцо.
    fn portrait(&mut self, p: &mut Paint, o: &One, at: (f32, f32), side: f32) {
        // кольцо сначала замыкается, и только потом на его место приходит картинка
        let since = if self.still { 9.0 } else { (self.now - o.ended) as f32 };
        let k = if o.done() && !o.small { bend(OUT, (since - 0.9) / 0.4) } else { 1.0 };
        let pic = if o.done() || o.what == What::Call { self.pics.at(p, &format!("event:{}", o.id), side) } else { None };
        let Some(pic) = pic.filter(|_| k > 0.0) else { return self.dial_of(p, o, at, side) };
        let was = p.alpha;
        if k < 1.0 {
            p.alpha = was * (1.0 - k);
            self.dial_of(p, o, at, side);
            self.live = true;
        }
        p.alpha = was * k;
        let a = r(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
        p.push(at, (0.7 + 0.3 * k, 0.7 + 0.3 * k), (0.0, 0.0));
        p.image(&pic, a, side * 0.22, 1.0);
        // значок поменьше в углу: галочка или микрофон
        let (c, d) = (self.event_tone(o), side * 0.46);
        let b = r(a.right() - d * 0.72, a.bottom() - d * 0.72, d, d);
        p.fill(b.grow(2.0), d / 2.0 + 2.0, self.look.bg | 255);
        p.fill(b, d / 2.0, c);
        let ink = 0x06140bff;
        if o.done() {
            p.icon(TICK, b.grow(-d * 0.17), ink, 3.4);
        } else {
            p.icon(MIC, b.grow(-d * 0.17), ink, 2.6);
            if o.muted {
                p.icon(SLASH, b.grow(-d * 0.17), ink, 2.8);
            }
        }
        p.pop();
        p.alpha = was;
    }

    fn live_one(&mut self, p: &mut Paint, o: &One, a: R) {
        let y = a.mid().1;
        self.portrait(p, o, (a.x + 37.0, y), 40.0);
        let mut right = a.right() - 20.0;
        if let Some(t) = o.percent() {
            const BIG: S = TEXT.size(220).bold().num().show();
            let slow = !self.still && self.scene == Live;
            self.events.roll.set(self.now, &t, slow);
            let w = draw::wide(p, &t, BIG);
            draw::roll(p, &self.events.roll, BIG, self.now, (right - w, y), 0.0, INK);
            right -= w + 14.0;
        }
        let c = if o.sore() { WARN } else { DIM };
        lines(p, (a.x + 68.0, y), right - a.x - 68.0, &[(o.title(), TEXT.size(140).bold(), INK), (&o.sub(), TEXT, c)]);
        let row = r(a.x + 14.0, a.y + 66.0, a.w - 28.0, 34.0);
        let half = |n: f32| r(row.x + n * (row.w + 8.0) / 2.0, row.y, (row.w - 8.0) / 2.0, row.h);
        match o.what {
            What::Call => {
                let (t, how) = if o.muted { (t!("Включить микрофон", "Unmute the microphone"), Skin { bg: WARN, hot: 0xff7a73ff, ink: 0x2a0503ff, ..NEW }) } else { (t!("Выключить микрофон", "Mute the microphone"), PLAIN) };
                self.pill(p, Isle::event_key("mute", 0), row, t, how);
            }
            What::Load if o.buttons() => {
                self.pill(p, Isle::event_key("open", 0), half(0.0), t!("Открыть", "Open"), Skin { bg: self.look.shelf, ..NEW });
                self.pill(p, Isle::event_key("shelf", 0), half(1.0), t!("На полку", "To shelf"), PLAIN);
            }
            _ if o.buttons() => self.pill(p, Isle::event_key("reveal", 0), row, t!("Показать в папке", "Show in folder"), PLAIN),
            _ => {}
        }
    }

    /// Строка списка: то же, но теснее, и кнопки значками.
    fn live_row(&mut self, p: &mut Paint, o: &One, n: usize, a: R) {
        let y = a.mid().1;
        self.portrait(p, o, (a.x + 32.0, y), 32.0);
        let mut right = a.right() - 14.0;
        let mut button = |me: &mut Isle, p: &mut Paint, name: &'static str, shape: &'static str, c: C| {
            me.round(p, Isle::event_key(name, n), r(right - 32.0, y - 16.0, 32.0, 32.0), shape, 17.0, 2.0, c);
            right -= 34.0;
        };
        match o.what {
            What::Call if o.muted => button(self, p, "mute", MIC_OFF, WARN),
            What::Call => button(self, p, "mute", MIC, INK),
            What::Load if o.buttons() => {
                button(self, p, "shelf", SHELF, INK);
                button(self, p, "open", OPEN, INK);
            }
            _ if o.buttons() => button(self, p, "reveal", FOLDER, INK),
            _ => {}
        }
        if let Some(t) = o.percent() {
            const NUM: S = TEXT.size(150).bold().num().show();
            let w = draw::wide(p, &t, NUM);
            p.text(&t, NUM, r(right - 6.0 - w, y - 10.0 - draw::lift(NUM), w + 20.0, 20.0), INK);
            right -= w + 12.0;
        }
        let c = if o.sore() { WARN } else { DIM };
        lines(p, (a.x + 60.0, y), right - a.x - 64.0, &[(o.title(), TEXT.bold(), INK), (&o.sub(), TEXT.size(120), c)]);
    }

    pub(super) fn events_click(&mut self, k: Key) {
        let Some(o) = self.events.plate.get(k.2).cloned() else { return };
        match k.1 {
            // ответ придёт сообщением: вдруг Windows не разрешит
            "mute" => self.ask(json!({"t": "events", "do": "mute", "on": !o.muted})),
            "open" => {
                self.ask(json!({"t": "shelf", "do": "open", "paths": [o.path]}));
                self.event_over(&o.id);
            }
            "reveal" => {
                self.ask(json!({"t": "events", "do": "reveal", "path": o.path}));
                self.event_over(&o.id);
            }
            "shelf" => {
                self.event_over(&o.id);
                self.heard(&json!({"t": "drop", "paths": [o.path]}));
            }
            _ => {}
        }
    }

    /// С событием разобрались.
    fn event_over(&mut self, id: &str) {
        self.events.all.retain(|o| o.id != id);
        self.events_left();
    }

    #[cfg(debug_assertions)]
    pub(super) fn events_report(&self) -> Value {
        let e = &self.events;
        json!({
            "all": e.all.iter().map(|o| json!({"id": o.id, "state": format!("{:?}", o.state), "part": o.part, "ring": o.ring.b, "title": o.title(), "sub": o.sub(), "percent": o.percent()})).collect::<Vec<_>>(),
            "face": e.face.as_ref().map(|f| match f { Face::Music => "music", Face::Event(id) => id }), "told": e.told, "hand": e.hand, "spin": self.events_spin(), "tune": self.sat_tune(), "free": e.free,
            "plate": e.plate.iter().map(|o| &o.id).collect::<Vec<_>>(),
        })
    }
}

impl One {
    /// Под строками есть кнопки.
    fn buttons(&self) -> bool {
        self.what == What::Call || self.done() && !self.path.is_empty()
    }
}

/// На сколько кружок опущен, чтобы стоять против середины островка высотой `tall`.
/// `edge`: у выреза кружок не прижат к краю экрана, а висит чуть ниже.
pub(super) fn sat_low(tall: f32, edge: f32) -> f32 {
    ((tall - 34.0) / 2.0).clamp(-3.0, 12.0) + 5.0 * edge
}

/// Просвет между островком и кружком, когда тот вышел на долю `out`. Меньше нуля: они ещё слиты.
fn sat_gap(out: f32) -> f32 {
    -21.0 + 46.0 * out - 17.0 * (0.45 + 0.55 * out.min(1.0))
}

/// Перемычка между двумя кругами, как у капель: края выходят из кругов по касательной и сходятся, чем дальше капля.
/// Возвращает саму перемычку и её верхний и нижний край. None: капля оторвалась или ещё внутри.
fn neck(a: (f32, f32), ra: f32, b: (f32, f32), rb: f32, gap: f32) -> Option<[String; 3]> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let d = dx.hypot(dy);
    if gap >= BREAK || d <= (ra - rb).abs() + 0.5 {
        return None;
    }
    // круги ещё пересекаются: перемычка начинается за точками пересечения
    let (ua, ub) = if d < ra + rb {
        let side = |r: f32, o: f32| ((r * r + d * d - o * o) / (2.0 * r * d)).clamp(-1.0, 1.0).acos();
        (side(ra, rb), side(rb, ra))
    } else {
        (0.0, 0.0)
    };
    let v = 0.55 * (1.0 - (gap.max(0.0) / BREAK).powi(2)).max(0.0).sqrt();
    let (turn, open) = (dy.atan2(dx), ((ra - rb) / d).clamp(-1.0, 1.0).acos());
    let (fa, fb) = (ua + (open - ua) * v, PI - ub - (PI - ub - open) * v);
    let on = |c: (f32, f32), r: f32, at: f32| (c.0 + r * at.cos(), c.1 + r * at.sin());
    let (a1, a2) = (on(a, ra, turn - fa), on(a, ra, turn + fa));
    let (b1, b2) = (on(b, rb, turn - fb), on(b, rb, turn + fb));
    let k = (v * 2.4).min((a1.0 - b1.0).hypot(a1.1 - b1.1) / (ra + rb)) * (d * 2.0 / (ra + rb)).min(1.0);
    let by = |p: (f32, f32), r: f32, at: f32| (p.0 + r * k * at.cos(), p.1 + r * k * at.sin());
    let (h1, h2) = (by(a1, ra, turn - fa + FRAC_PI_2), by(b1, rb, turn - fb - FRAC_PI_2));
    let (h3, h4) = (by(b2, rb, turn + fb + FRAC_PI_2), by(a2, ra, turn + fa - FRAC_PI_2));
    let t = |p: (f32, f32)| format!("{:.2} {:.2} ", p.0, p.1);
    let over = format!("M{}C{}{}{}", t(a1), t(h1), t(h2), t(b1));
    let under = format!("M{}C{}{}{}", t(b2), t(h3), t(h4), t(a2));
    // внутрь кругов заходим на точку, чтобы между ними и перемычкой не просвечивал шов
    let deep = |c: (f32, f32), p: (f32, f32)| (p.0 + (c.0 - p.0) * 0.12, p.1 + (c.1 - p.1) * 0.12);
    let body = format!("{over}L{}L{}L{}C{}{}{}L{}L{}Z", t(deep(b, b1)), t(deep(b, b2)), t(b2), t(h3), t(h4), t(a2), t(deep(a, a2)), t(deep(a, a1)));
    Some([body, over, under])
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    fn load(id: &str, more: Value) -> Value {
        let mut v = json!({"t": "event", "id": id, "kind": "load", "state": "on", "name": "Снег.zip", "size": 124e6, "speed": 8e6});
        more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        v
    }

    fn wait(i: &mut Isle, s: f64) {
        let to = i.now + s;
        while i.now < to {
            i.now += 0.01;
            i.overdue();
            i.step(0.01);
        }
    }

    #[test]
    fn words() {
        let one = |v: Value| One::read(&load("a", v)).unwrap();
        assert_eq!(one(json!({})).sub(), "118 МБ, 7,6 МБ/с");
        assert_eq!(one(json!({"left": 12, "part": 0.439})).sub(), "осталось 12 с, 7,6 МБ/с");
        assert_eq!(one(json!({"part": 0.439})).percent().as_deref(), Some("43%"));
        assert_eq!((one(json!({"name": null})).title(), one(json!({"state": "wait"})).sub().as_str()), ("Загрузка файла", "Ждёт, 118 МБ"));
        assert_eq!(one(json!({"state": "done"})).sub(), "Скачано, 118 МБ");
        assert_eq!(one(json!({"kind": "copy", "what": "move", "left": 90})).sub(), "Перемещение, осталось 2 мин");
        assert_eq!([one(json!({"kind": "app"})).sub(), one(json!({"kind": "app", "left": 4000})).sub()], ["Идёт работа", "осталось 1 ч 6 мин"]);
        assert_eq!(one(json!({"kind": "call", "name": "Discord"})).sub(), "слушает микрофон");
        assert!(One::read(&load("a", json!({"kind": "x"}))).is_none() && One::read(&json!({})).is_none());
        assert_eq!(one(json!({"part": 7, "left": -3, "size": "x"})).part, Some(1.0));
    }

    #[test]
    fn life() {
        let mut i = isle(json!({}));
        i.heard(&load("a", json!({})));
        assert_eq!((i.scene, i.w.to, i.tall.to, i.sat.to), (Live, 364.0, 66.0, 0.0));
        wait(&mut i, 3.0);
        assert_eq!((i.scene, i.sat.to, i.events.free), (Idle, 100.0, true), "ушла в кружок и оторвалась");
        assert!(i.events_spin() && !i.sat_tune());
        // кончилась: кольцо, галочка, плашка с кнопками, и всё убралось
        i.heard(&load("a", json!({"state": "done", "path": "C:\\Снег.zip"})));
        assert_eq!((i.scene, i.events_spin()), (Idle, false));
        wait(&mut i, 1.1);
        assert_eq!((i.scene, i.tall.to), (Live, 112.0));
        wait(&mut i, 4.5);
        assert_eq!((i.scene, i.sat.to, i.events.all.len()), (Idle, 0.0, 0));
        wait(&mut i, 2.0);
        assert!(!i.events_step(0.01) && i.sat.x == 0.0);
    }

    #[test]
    fn quiet() {
        // питомец моргает, когда вздумается, и тоже просит кадр
        let mut i = isle(json!({"pet": false}));
        i.heard(&load("a", json!({"part": 0.5})));
        wait(&mut i, 5.0);
        i.live = false;
        i.heard(&load("a", json!({"part": 0.502, "size": 125e6})));
        assert!(!i.live, "на глаз ничего не изменилось");
        i.heard(&load("a", json!({"part": 0.505})));
        assert!(i.live && !i.step(0.01), "один кадр");
        // мелкие файлы: первая плашка и тишина
        let mut i = isle(json!({}));
        let small = |n: usize| load(&format!("s{n}"), json!({"state": "done", "small": true, "path": "C:\\a"}));
        i.heard(&small(0));
        assert_eq!(i.scene, Live);
        wait(&mut i, 4.0);
        assert_eq!((i.scene, i.events.all.len()), (Idle, 0));
        i.heard(&small(1));
        assert_eq!((i.scene, i.events.all.len()), (Idle, 0), "слишком часто");
        wait(&mut i, 8.0);
        i.heard(&small(2));
        i.heard(&small(3));
        assert_eq!((i.scene, i.events.plate.len(), i.events.plate[0].id.as_str()), (Live, 1, "s3"), "на том же месте");
    }

    #[test]
    fn first() {
        let mut i = isle(json!({}));
        i.heard(&load("a", json!({"left": 50, "part": 0.1})));
        i.heard(&load("b", json!({"left": 40, "part": 0.1})));
        assert_eq!((i.events.plate.len(), i.tall.to), (2, 108.0), "обе на одной плашке");
        wait(&mut i, 4.0);
        assert_eq!(i.events.face, Some(Face::Event("a".into())), "немного раньше не повод прыгать");
        i.heard(&load("b", json!({"left": 20, "part": 0.6})));
        assert_eq!(i.events.face, Some(Face::Event("b".into())));
        i.heard(&json!({"t": "event", "id": "call", "kind": "call", "state": "on", "name": "Discord"}));
        assert_eq!(i.events.face, Some(Face::Event("b".into())), "обычный звонок загрузке не мешает");
        i.heard(&json!({"t": "event", "id": "call", "kind": "call", "state": "on", "name": "Discord", "muted": true}));
        assert_eq!(i.events.face, Some(Face::Event("call".into())), "выключенный микрофон важнее всего");
        // уведомление перебивает плашку, а события остаются
        i.popup(Note, 5.0);
        assert_eq!((i.scene, i.events.all.len()), (Note, 3));
        i.heard(&json!({"t": "event", "id": "call", "state": "gone"}));
        assert_eq!((i.scene, i.events.all.len()), (Note, 2));
        i.heard(&load("c", json!({})));
        assert_eq!(i.scene, Note, "новое событие уведомлению не мешает");
        i.unpop();
        assert_eq!((i.scene, i.sat.to), (Idle, 100.0));
    }

    #[test]
    fn hand() {
        let mut i = isle(json!({}));
        i.heard(&load("a", json!({"part": 0.3})));
        wait(&mut i, 4.0);
        let x = i.w.to / 2.0 + 25.0;
        i.mouse = (x, 17.0);
        i.hover(true);
        assert_eq!((i.scene, i.events.hand, i.events_side()), (Live, true, 42), "навели на кружок");
        wait(&mut i, 3.0);
        assert_eq!(i.scene, Live, "пока смотрят, не уходит");
        i.hover(false);
        wait(&mut i, 1.0);
        assert_eq!((i.scene, i.sat.to), (Idle, 100.0));
        // навели на сам островок: обычный вид, кружок рядом
        i.mouse = (0.0, 17.0);
        i.hover(true);
        assert_eq!((i.scene, i.sat.to), (Peek, 100.0));
        i.moved(i.w.to / 2.0 + 25.0, 17.0);
        assert_eq!(i.scene, Live);
    }

    #[test]
    fn calls() {
        let mut i = isle(json!({}));
        let call = |muted: bool| json!({"t": "event", "id": "call", "kind": "call", "state": "on", "name": "Discord", "muted": muted});
        i.heard(&call(false));
        assert_eq!(i.scene, Live, "сказал один раз");
        wait(&mut i, 4.0);
        assert_eq!((i.scene, i.sat.to, i.events_side()), (Idle, 0.0, 0), "и спрятался");
        // выключатель под рукой: навели на островок, потом на кружок
        i.mouse = (0.0, 17.0);
        i.hover(true);
        assert_eq!((i.scene, i.sat.to, i.events_side()), (Peek, 100.0, 42));
        i.moved(i.w.to / 2.0 + 25.0, 17.0);
        assert_eq!((i.scene, i.tall.to), (Live, 112.0));
        i.heard(&call(true));
        i.hover(false);
        wait(&mut i, 2.0);
        assert_eq!((i.scene, i.sat.to), (Idle, 100.0), "выключенный микрофон остаётся на виду");
        i.heard(&call(false));
        assert_eq!((i.scene, i.sat.to), (Idle, 0.0));
        // вышел из канала и вернулся: второй раз не говорим, а о другой программе скажем
        i.heard(&json!({"t": "event", "id": "call", "state": "gone"}));
        wait(&mut i, 5.0);
        i.heard(&call(false));
        assert_eq!((i.scene, i.sat.to), (Idle, 0.0));
        i.heard(&json!({"t": "event", "id": "call", "state": "gone"}));
        i.heard(&json!({"t": "event", "id": "call", "kind": "call", "state": "on", "name": "Zoom"}));
        assert_eq!(i.scene, Live);
    }

    #[test]
    fn off() {
        let mut i = isle(json!({"events": false}));
        i.heard(&load("a", json!({})));
        assert_eq!((i.scene, i.events.all.len()), (Idle, 0));
        // музыка с таймером живут в кружке, как раньше
        i.heard(&json!({"t": "media", "title": "а", "playing": true}));
        i.heard(&json!({"t": "keeps", "k": "timer", "v": {"total": 6e4, "end": unix() + 6e4}}));
        assert!(i.sat.to == 100.0 && i.sat_tune());
        i.heard(&json!({"t": "keeps", "k": "events", "v": true}));
        i.heard(&load("a", json!({})));
        wait(&mut i, 3.0);
        assert!(i.sat.to == 100.0 && !i.sat_tune(), "событие важнее музыки");
        i.heard(&json!({"t": "event", "id": "a", "state": "gone"}));
        assert!(i.sat.to == 100.0 && i.sat_tune());
    }

    #[test]
    fn drops() {
        assert!((sat_gap(1.0) - 8.0).abs() < 0.01 && sat_gap(0.0) < -20.0);
        let at = |out: f32| neck((100.0, 17.0), 17.0, (117.0 - 21.0 + 46.0 * out, 17.0), 17.0 * (0.45 + 0.55 * out), sat_gap(out));
        assert!(at(1.0).is_none() && at(0.0).is_none());
        for n in 40..94 {
            let all = at(n as f32 / 100.0).unwrap();
            assert!(all.iter().all(|t| !t.contains("NaN") && !t.contains("inf")), "{all:?}");
        }
        // чем дальше капля, тем тоньше перемычка
        let thick = |out: f32| {
            let t = at(out).unwrap()[1].clone();
            let y: f32 = t[1..].split(' ').nth(1).unwrap().parse().unwrap();
            17.0 - y
        };
        assert!(thick(0.85) > thick(0.92) && thick(0.92) > thick(0.96), "{} {} {}", thick(0.85), thick(0.92), thick(0.96));
    }
}
