//! Страница «Виджеты» и всё, что связывает карточки с островком: он хранит их список, рассказывает им о заметках
//! и таймере, исполняет их просьбы. Сами карточки живут в `desk.rs`.
use super::super::ui::{fade, say, Key, Kind as Hit, Part, Skin, PLAIN};
use super::super::*;
use super::cards::{key, Face, Pen};
use super::feed::Feed;
use super::grid::{Size, CELL};
use super::{over, Kind, Slot, Tone, KINDS};
use crate::paint::{mix, r, Align, Paint, R, S, TEXT};

pub(in super::super) const ICON: &str = "Q3.500 3.500 7.500 7.500 2.200Q13 3.500 7.500 7.500 2.200Q3.500 13 7.500 7.500 2.200M16.750 13.500v6.500M13.500 16.750H20";
/// Сторона маленькой карточки, сколько их в ряду и расстояние между рядами.
const MINI: f32 = 62.0;
const SIDE: usize = 5;
const ROW: f32 = 87.0;
/// Подсказка сверху и строка с кнопками снизу. Выше 260 островок раскрываться не умеет.
const HEAD: f32 = 23.0;
const FOOT: f32 = 63.0;
/// Quick sets add only cards that aren't already on the desktop.
const PRESETS: [[Kind; 3]; 2] = [
    [Kind::Clock, Kind::Month, Kind::Focus],
    [Kind::Clock, Kind::Pc, Kind::Cells],
];
/// Сколько секунд вместо «+» видна галочка: легла.
const LAID: f64 = 1.1;
/// Сколько дел отдаём карточкам: на самой большой помещается меньше.
const NOTES: usize = 12;

/// Модули, о которых карточки спрашивают, стоят ли они: убранный можно вернуть с самой карточки.
const OWN: [&str; 6] = ["sky", "jot", "focus", "cells", "games", "hours"];

#[derive(Default)]
pub struct Wids {
    list: Vec<Slot>,
    /// Что карточкам уже рассказали.
    told: Map<String, Value>,
    edit: bool,
    /// Когда стол оказался полон и когда положили каждую из карточек.
    full: f64,
    laid: [f64; KINDS.len()],
}

impl Isle {
    pub(in super::super) fn wid_on(&self) -> bool {
        self.flag("wid", false)
    }

    /// Островок открылся: карточки ложатся на свои места.
    pub(in super::super) fn wid_hello(&mut self) {
        self.wids.list = Slot::list(self.pref("wid.list"));
        if self.wid_on() {
            self.wid_ask(None, false);
        }
    }

    /// Включить модуль или заново рассказать о нём окну. `add`: что положить ещё.
    fn wid_ask(&mut self, add: Option<Vec<Kind>>, missing: bool) {
        self.wids.told.clear();
        let mut v = json!({"t": "wid", "on": true, "skin": self.wid_skin(), "list": self.wids.list.iter().map(Slot::json).collect::<Vec<_>>()});
        if let Some(all) = self.wid_news() {
            all.into_iter().for_each(|(k, n)| v[k] = n);
        }
        if let Some(add) = add {
            v[if missing { "add-missing" } else { "add" }] = add.into_iter().map(Kind::id).collect();
        }
        self.ask(v);
    }

    pub(in super::super) fn wid_turn(&mut self, on: bool) {
        self.store("wid", json!(on));
        if !on {
            self.wids.edit = false;
            return self.ask(json!({"t": "wid", "on": false}));
        }
        // в первый раз стол не должен остаться пустым
        let first = self.pref("wid.list").is_null();
        let more = if self.has("sky") { Kind::Sky } else { Kind::Pc };
        self.wid_ask(first.then(|| vec![Kind::Clock, Kind::Month, more]), false);
    }

    fn wid_skin(&self) -> usize {
        self.pref("wid.skin").as_u64().unwrap_or(0).min(2) as usize
    }

    /// То из заметок, таймера и настроек, чего карточки ещё не знают.
    fn wid_news(&mut self) -> Option<Map<String, Value>> {
        let mut all = Map::new();
        all.insert("off".into(), OWN.into_iter().filter(|m| !self.has(m)).collect());
        all.insert("lite".into(), json!(self.lite));
        all.insert("en".into(), json!(crate::lang::en()));
        all.insert("work".into(), json!(self.focus_long().0));
        all.insert("timer".into(), self.timer.map_or(Value::Null, |_| self.pref("timer").clone()));
        // без карточки с делами их слова не покидают островок
        if self.wids.list.iter().any(|s| s.kind == Kind::Note) {
            all.insert("notes".into(), self.jot_brief(NOTES));
        }
        let reminder = self.wids.list.iter().any(|s| s.kind == Kind::Note && s.face == 1);
        if reminder || self.wids.told.contains_key("reminder") {
            all.insert("reminder".into(), if reminder { self.jot_next_reminder() } else { Value::Null });
        }
        all.retain(|k, v| self.wids.told.get(k) != Some(v));
        self.wids.told.extend(all.clone());
        (!all.is_empty()).then_some(all)
    }

    /// Зовётся в конце `go`: сменилось то, что показывают карточки.
    pub(in super::super) fn wid_scene(&mut self) {
        if self.wid_on() {
            if let Some(mut all) = self.wid_news() {
                all.insert("t".into(), json!("wid"));
                self.ask(Value::Object(all));
            }
        }
    }

    /// Просьбы карточек.
    pub(in super::super) fn wid_heard(&mut self, v: &Value) {
        if v["list"].is_array() {
            self.wids.list = Slot::list(&v["list"]);
            self.store("wid.list", v["list"].clone());
            self.wid_scene();
        }
        if let Some(on) = v["edit"].as_bool() {
            self.wids.edit = on;
        }
        if v["full"] == true {
            self.wids.full = self.now + 3.0;
            self.wids.laid = [0.0; KINDS.len()];
        }
        let open = |me: &mut Isle, t: Tab| {
            me.show(t);
            // курсор ещё на карточке: ждём, пока до островка доведут мышь
            me.later(Due::Forget, 12.0);
        };
        match v["do"].as_str().unwrap_or("") {
            "tick" => self.jot_tick(v["n"].as_u64().unwrap_or(0) as usize),
            "focus" => {
                if let Some(name) = ["start", "pause", "end"].into_iter().find(|n| v["name"] == *n) {
                    self.focus_click(Key(Part::Focus, name, 0));
                }
            }
            "turn" => {
                if let Some(id) = OWN.into_iter().find(|m| v["id"] == *m && !self.has(m)) {
                    self.mod_turn(id);
                    // погода сначала спросит о месте
                    if self.open {
                        self.later(Due::Forget, 12.0);
                    }
                }
            }
            "open" => match v["tab"].as_str().unwrap_or("") {
                "sky" => open(self, Tab::Sky),
                "tune" if self.media => open(self, Tab::Music),
                "focus" => open(self, Tab::Focus),
                "games" => open(self, Tab::Games),
                "hours" => open(self, Tab::Hours),
                "jot" => {
                    open(self, Tab::Jot);
                    if v["new"] == true {
                        self.jot_take();
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    pub(in super::super) fn wid_click(&mut self, k: Key) {
        match k.1 {
            "add" => {
                let Some(kind) = KINDS.get(k.2).copied() else { return };
                crate::log::more::used(&format!("виджет {}", kind.id()));
                (self.wids.laid[k.2], self.wids.full) = (self.now, 0.0);
                if self.wid_on() {
                    return self.ask(json!({"t": "wid", "add": [kind.id()]}));
                }
                // первая карточка сама включает модуль
                self.store("wid", json!(true));
                self.wid_ask(Some(vec![kind]), false);
            }
            "preset" => {
                let Some(kinds) = PRESETS.get(k.2) else { return };
                if self.wid_on() && self.wid_preset_missing(kinds) == 0 { return }
                self.wids.full = 0.0;
                for kind in kinds.iter().filter(|kind| !self.wids.list.iter().any(|s| s.kind == **kind)) {
                    self.wids.laid[*kind as usize] = self.now;
                }
                // Send the whole set to the host: its live list is authoritative, including
                // other clicks whose replies have not yet returned to the island.
                if self.wid_on() {
                    return self.ask(json!({"t": "wid", "add-missing": kinds.map(Kind::id)}));
                }
                self.store("wid", json!(true));
                self.wid_ask(Some(kinds.to_vec()), true);
            }
            "edit" => self.ask(json!({"t": "wid", "edit": !self.wids.edit})),
            "skin" => {
                self.store("wid.skin", json!(k.2.min(2)));
                self.ask(json!({"t": "wid", "skin": k.2.min(2)}));
            }
            _ => {}
        }
    }

    fn wid_preset_missing(&self, kinds: &[Kind]) -> usize {
        kinds.iter().filter(|kind| !self.wids.list.iter().any(|s| s.kind == **kind)).count()
    }

    pub(in super::super) fn wid_about(&self, name: &str, n: usize) -> Option<&'static str> {
        Some(match (name, n) {
            ("edit", _) if !self.wids.edit => t!("Или правой кнопкой по самой карточке", "Or right-click a card"),
            ("skin", 0) => t!("Цвета островка", "The island’s colors"),
            ("skin", 2) => t!("Светлые или тёмные вместе с Windows", "Light or dark, following Windows"),
            ("preset", 0) => t!("Часы, календарь и Фокус. Только недостающие карточки", "Clock, calendar and Focus. Adds missing cards only"),
            ("preset", 1) => t!("Часы, компьютер и заряд. Только недостающие карточки", "Clock, computer and batteries. Adds missing cards only"),
            _ => return None,
        })
    }

    pub(in super::super) fn wid_step(&self) -> bool {
        let w = &self.wids;
        // галочка сменяется плюсом, а просьба потесниться уходит сама
        self.scene == Open && self.tab == Tab::Wid && (self.now < w.full || w.laid.iter().any(|t| self.now - t < LAID && self.now >= *t) || !self.still && self.went(Tab::Wid) < 0.9)
    }

    pub(in super::super) fn wid_tall(&self) -> f32 {
        HEAD + ROW * 2.0 + FOOT
    }

    pub(in super::super) fn wid_report(&self) -> Value {
        json!({"on": self.wid_on(), "list": self.wids.list.iter().map(Slot::json).collect::<Vec<_>>(), "edit": self.wids.edit, "full": self.now < self.wids.full, "skin": self.wid_skin()})
    }

    pub(in super::super) fn wid_page(&mut self, p: &mut Paint, a: R) {
        let (now, full) = (self.now, self.now < self.wids.full);
        let k = self.ui.tw(key("hint", 0), 0, full as u8 as f32, 0.25, EASE);
        for (seen, t, c) in [(1.0 - k, t!("Нажмите, и карточка ляжет на рабочий стол", "Click a card to put it on the desktop"), DIM), (k, t!("На столе больше нет места", "There is no more room on the desktop"), AMBER)] {
            if seen > 0.0 {
                say(p, t, TEXT, r(a.x, a.y - 2.0, a.w, 17.0), fade(c, seen));
            }
        }
        // светлая она или тёмная, видно и здесь: такой и ляжет
        let light = match self.wid_skin() {
            1 => true,
            2 => !crate::bar::night(),
            _ => false,
        };
        let tone = Tone::new(&self.look, light);
        let (went, gap, was) = (self.went(Tab::Wid), (a.w - MINI * SIDE as f32) / (SIDE - 1) as f32, p.alpha);
        for (n, kind) in KINDS.into_iter().enumerate() {
            let b = r(a.x + (n % SIDE) as f32 * (MINI + gap), a.y + HEAD + (n / SIDE) as f32 * ROW, MINI, MINI);
            let (seen, by) = self.rise(went, 0.03 + 0.035 * (n % SIDE + n / SIDE) as f32, 0.5);
            p.alpha = was * seen;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            self.wid_mini(p, b, n, kind, &tone, now);
            p.pop();
        }
        let (seen, by) = self.rise(went, 0.2, 0.5);
        p.alpha = was * seen;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        let y = a.y + HEAD + ROW * 2.0 + 13.0;
        if self.wid_on() && !self.wids.list.is_empty() {
            let on = self.wids.edit;
            let text = if on { t!("Готово", "Done") } else { t!("Двигать и менять", "Move and resize") };
            let main = self.look.main;
            let how = if on { Skin { bg: main, hot: mix(main, 0xffffffff, 0.16), ink: over(main), s: TEXT.bold() } } else { PLAIN };
            let wide = p.exact(text, how.s) + 28.0;
            let wide = self.ui.tw(key("edit", 0), 5, wide, 0.35, OUT);
            self.pill(p, key("edit", 0), r(a.x, y - 13.0, wide, 26.0), text, how);
        }
        self.seg(p, key("skin", 0), (a.right(), y), &[t!("Островок", "Island"), t!("Светлые", "Light"), "Windows"], self.wid_skin());
        let y = y + 28.0;
        say(p, t!("Добавить набор", "Add quick set"), TEXT.size(115), r(a.x, y - 11.0, a.w - 240.0, 22.0), DIM);
        for (n, name) in [t!("Время", "Time"), t!("ПК", "PC")].into_iter().enumerate() {
            let missing = self.wid_preset_missing(&PRESETS[n]);
            let label = if missing > 0 { format!("{name} +{missing}") }
                else if self.wid_on() { format!("{name} ✓") }
                else { name.into() };
            let how = Skin { s: TEXT.size(115), ..PLAIN };
            self.pill(p, key("preset", n), r(a.right() - 112.0 - (1 - n) as f32 * 120.0, y - 11.0, 112.0, 22.0), &label, how);
        }
        p.pop();
        p.alpha = was;
    }

    /// Маленькая карточка: сама она рисуется один раз, а поднимается и сжимается готовой картинкой.
    fn wid_mini(&mut self, p: &mut Paint, b: R, n: usize, kind: Kind, tone: &Tone, now: f64) {
        let k = key("add", n);
        self.ui.hit(r(b.x, b.y, b.w, b.h + 20.0), k, Hit::Push);
        let (hot, sink) = (self.ui.warm(k), self.ui.sink(k, 0.93));
        let laid = self.wids.laid[n];
        let just = laid > 0.0 && now - laid < LAID;
        let s = sink * (1.0 + 0.045 * hot);
        p.push(b.mid(), (s, s), (0.0, -2.0 * hot));
        let round = tone.round * MINI / CELL;
        if let Some(pic) = mini(p, kind, tone) {
            p.crop(&pic, b, round, 1.0);
        }
        // на тёмном островке тёмную карточку видно только по кайме
        p.border(b.grow(-0.5), round - 0.5, 1.0, fade(0xffffffff, 0.1 + 0.16 * hot));
        // «+» приходит под курсор, а когда карточка легла, на миг становится галочкой
        let on = self.ui.tw(k, 3, (self.ui.over == Some(k) || just) as u8 as f32, 0.28, OUT);
        if on > 0.0 {
            let c = r(b.right() - 24.0, b.y - 4.0, 28.0, 28.0);
            let was = p.alpha;
            p.alpha = was * on;
            p.push(c.mid(), (0.6 + 0.4 * on, 0.6 + 0.4 * on), (0.0, 0.0));
            // просвет цветом островка отделяет кружок от карточки
            p.fill(c, 14.0, self.look.bg | 255);
            p.fill(c.grow(-2.5), 11.5, self.look.main);
            let done = self.ui.tw(k, 4, just as u8 as f32, 0.25, EASE);
            let ink = over(self.look.main);
            for (seen, shape) in [(1.0 - done, "M12 6v12M6 12h12"), (done, "M6 12.500l4 4 8-9")] {
                if seen > 0.0 {
                    p.icon(shape, r(c.x + 6.5, c.y + 6.5, 15.0, 15.0), fade(ink, seen), 2.8);
                }
            }
            p.pop();
            p.alpha = was;
        }
        p.pop();
        let many = self.wids.list.iter().filter(|s| s.kind == kind).count() * self.wid_on() as usize;
        let line = r(b.x - 7.0, b.bottom() + 3.0, b.w + 14.0, 16.0);
        const NAME: S = TEXT.size(110);
        let wide = p.exact(kind.name(), NAME);
        // точка у имени: такая на столе уже есть
        let there = self.ui.tw(k, 5, (many > 0) as u8 as f32, 0.35, OUT);
        let at = line.mid().0 - wide / 2.0 + 5.0 * there;
        say(p, kind.name(), NAME, r(at, line.y, wide + 4.0, line.h), mix(DIM, INK, hot.max(there)));
        if there > 0.0 {
            let c = (at - 8.0, line.mid().1);
            if many > 1 {
                p.text(&many.to_string(), S { align: Align::Mid, ..TEXT.size(100).bold() }, r(c.0 - 9.0, line.y - 0.5, 14.0, line.h), fade(self.look.main, there));
            } else {
                p.fill(r(c.0 - 2.5, c.1 - 2.5, 5.0, 5.0), 2.5, fade(self.look.main, there));
            }
        }
    }
}

/// Картинка маленькой карточки. Имя у неё из всего, от чего зависит вид: сменился цвет или язык, рисуем другую.
fn mini(p: &mut Paint, kind: Kind, tone: &Tone) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1> {
    let mut id = kind as usize + 16 * crate::lang::en() as usize;
    for v in [tone.bg, tone.main, tone.round.to_bits(), tone.light as u32] {
        id = id.wrapping_mul(0x0100_0193) ^ v as usize;
    }
    p.sketch(("wid", id), (MINI, MINI), |p| {
        let (k, a) = (MINI / CELL, r(0.0, 0.0, CELL, CELL));
        let plain = std::mem::replace(&mut p.plain, true);
        p.push((0.0, 0.0), (k, k), (0.0, 0.0));
        Face::default().draw(&mut Pen { p, f: &mut Feed::sample(), t: *tone, now: 0.0, still: true, size: Size::S, face: 0, a, shell: a }, kind);
        p.pop();
        p.plain = plain;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<Value>>>;

    fn isle(keep: Value) -> (Isle, Log) {
        let log: Log = Default::default();
        let to = log.clone();
        let i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(move |v| to.lock().unwrap().push(v)), false);
        log.lock().unwrap().clear();
        (i, log)
    }

    /// Что за это время попросили у карточек.
    fn asked(log: &Log) -> Vec<Value> {
        std::mem::take(&mut *log.lock().unwrap()).into_iter().filter(|v| v["t"] == "wid").collect()
    }

    fn slot(id: usize, kind: &str) -> Value {
        json!({"id": id, "kind": kind, "size": 0, "screen": "A", "x": 20, "y": 20})
    }

    #[test]
    fn turning() {
        let (mut i, log) = isle(json!({}));
        i.go();
        assert!(asked(&log).is_empty(), "выключенный молчит");
        // первый раз стол не остаётся пустым, а погода без спроса не включается
        i.wid_turn(true);
        let all = asked(&log);
        assert_eq!((all.len(), &all[0]["on"], &all[0]["add"]), (1, &json!(true), &json!(["clock", "month", "pc"])));
        assert_eq!(all[0]["off"], json!(["sky", "jot", "focus", "games", "hours"]));
        i.heard(&json!({"t": "cards", "list": [slot(1, "clock"), {"id": 2, "kind": "bank"}]}));
        assert!(i.pref("wid.list").as_array().is_some_and(|l| l.len() == 2) && i.wids.list.len() == 1);
        i.go();
        assert!(asked(&log).is_empty(), "свой же список обратно не шлём");
        i.wid_turn(false);
        assert_eq!(asked(&log), [json!({"t": "wid", "on": false})]);
        // вернули: лежит то же, нового не добавляем
        i.wid_turn(true);
        let all = asked(&log);
        assert_eq!((all.len(), all[0]["list"].as_array().map(|l| l.len()), &all[0]["add"]), (1, Some(1), &Value::Null));
    }

    #[test]
    fn adding() {
        let (mut i, log) = isle(json!({}));
        i.show(Tab::Wid);
        i.wid_click(key("add", 3));
        let all = asked(&log);
        assert!(i.wid_on() && all[0]["on"] == true && all[0]["add"] == json!(["tune"]), "первая карточка сама включает модуль");
        i.wid_click(key("add", 0));
        assert_eq!(asked(&log), [json!({"t": "wid", "add": ["clock"]})]);
        i.heard(&json!({"t": "cards", "full": true}));
        assert!(i.wids.laid.iter().all(|t| *t == 0.0) && i.wid_step(), "не легла: вместо галочки просьба");
        i.wid_click(key("edit", 0));
        i.heard(&json!({"t": "cards", "edit": true}));
        i.wid_click(key("edit", 0));
        assert_eq!(asked(&log), [json!({"t": "wid", "edit": true}), json!({"t": "wid", "edit": false})]);
        i.now += 9.0;
        assert!(!i.wid_step());
    }

    #[test]
    fn quick_sets_add_missing_without_replacing_saved_slots() {
        let (mut i, log) = isle(json!({}));
        i.show(Tab::Wid);
        i.wid_click(key("preset", 0));
        let all = asked(&log);
        assert!(i.wid_on() && all.len() == 1 && all[0]["on"] == true);
        assert_eq!(all[0]["add-missing"], json!(["clock", "month", "focus"]));
        assert!(all[0]["add"].is_null());

        let old = json!({"id": 71, "kind": "clock", "size": 2, "face": 4, "screen": "B", "x": 70, "y": 90});
        let saved = json!([old.clone(), slot(72, "month")]);
        i.heard(&json!({"t": "cards", "list": saved}));
        let _ = asked(&log);
        assert_eq!(i.wid_preset_missing(&PRESETS[0]), 1);
        i.wid_click(key("preset", 0));
        i.wid_click(key("preset", 0)); // Host can receive both before reporting its new list.
        assert_eq!(asked(&log), vec![json!({"t":"wid", "add-missing":["clock", "month", "focus"]}); 2]);
        assert_eq!(i.pref("wid.list"), &saved);
        i.heard(&json!({"t": "cards", "list": [old.clone(), slot(72, "month"), slot(73, "focus")]}));
        let _ = asked(&log);
        assert_eq!(i.wid_preset_missing(&PRESETS[0]), 0);
        i.wid_click(key("preset", 0));
        assert!(asked(&log).is_empty());
        i.wid_click(key("preset", 1));
        assert_eq!(asked(&log), [json!({"t":"wid", "add-missing":["clock", "pc", "cells"]})]);
        i.wid_click(key("add", 0)); // Manual add remains allowed to create a second clock.
        assert_eq!(asked(&log), [json!({"t":"wid", "add":["clock"]})]);
        i.wid_click(key("preset", 99));
        assert!(asked(&log).is_empty());

        i.wid_turn(false);
        let _ = asked(&log);
        let before = i.pref("wid.list").clone();
        i.wid_click(key("preset", 0));
        let all = asked(&log);
        assert!(all.len() == 1 && all[0]["on"] == true && all[0]["list"].as_array().unwrap().len() == 3);
        assert_eq!(all[0]["add-missing"], json!(["clock", "month", "focus"]));
        assert_eq!(i.pref("wid.list"), &before);
    }

    /// Дела уходят к карточкам, только пока там есть карточка с делами, и только когда сменились.
    #[test]
    fn reminder_face_only_sends_nearest_pending() {
        let (mut i, log) = isle(json!({"wid":true,"jot":true,"wid.list":[slot(1,"note")]}));
        i.wid_hello();
        assert_eq!(asked(&log)[0]["reminder"], Value::Null);
        let now = super::super::super::launch::when::secs(&i.time());
        for (text, at, done, told) in [("later", now + 900, false, false), ("done", now + 20, true, false), ("told", now + 30, false, true), ("soon", now + 300, false, false)] {
            i.jot_put(crate::jot::Note { text:text.into(), at:Some(at), done, told, ..Default::default() }, 0.0);
        }
        let mut face = slot(1,"note");
        face["face"] = json!(1);
        i.heard(&json!({"t":"cards","list":[face]}));
        assert_eq!(i.jot_next_reminder()["text"], "soon");
        let all = asked(&log);
        assert!(all.iter().any(|v| v["reminder"]["text"] == "soon"));
        i.heard(&json!({"t":"cards","list":[slot(1,"note")]}));
        assert!(asked(&log).iter().any(|v| v.get("reminder") == Some(&Value::Null)));
    }

    #[test]
    fn reminder_privacy_limits_and_hidden_rows() {
        let (mut i, log) = isle(json!({"wid":true,"jot":true,"wid.list":[slot(1,"note")]}));
        i.wid_hello();
        assert!(asked(&log).iter().all(|v| v.get("reminder").is_none()));
        let now = super::super::super::launch::when::secs(&i.time());
        let text = format!("target {}", "x".repeat(200));
        assert!(i.jot_put(crate::jot::Note { text:text.clone(), at:Some(now+300), ..Default::default() }, 0.0));
        for n in 0..NOTES+2 {
            assert!(i.jot_put(crate::jot::Note { text:format!("plain {n}"), ..Default::default() }, 0.0));
        }
        assert!(i.jot_brief(NOTES).as_array().unwrap().iter().all(|n| !n["text"].as_str().unwrap().starts_with("target ")));
        assert!(asked(&log).iter().all(|v| v.get("reminder").is_none()), "legacy face must not receive extra reminder data");
        let mut face = slot(1,"note"); face["face"] = json!(1);
        i.heard(&json!({"t":"cards","list":[face]}));
        assert_eq!(i.jot_next_reminder()["text"].as_str().unwrap().chars().count(), 160);
        assert!(asked(&log).iter().any(|v| v["reminder"]["at"] == now+300));
        i.store("jot", json!(false));
        i.wid_scene();
        assert!(i.jot_next_reminder().is_null());
        assert!(asked(&log).iter().any(|v| v.get("reminder") == Some(&Value::Null)));
    }

    #[test]
    fn telling() {
        let (mut i, log) = isle(json!({"wid": true, "jot": true, "wid.list": [slot(1, "clock")]}));
        i.wid_hello();
        assert_eq!(asked(&log)[0]["notes"], Value::Null);
        i.jot_put(crate::jot::Note { text: "молоко".into(), ..Default::default() }, 0.0);
        i.go();
        assert!(asked(&log).is_empty());
        i.heard(&json!({"t": "cards", "list": [slot(1, "clock"), slot(2, "note")]}));
        let all = asked(&log);
        assert_eq!((all.len(), &all[0]["notes"][0]["text"], &all[0]["off"]), (1, &json!("молоко"), &Value::Null));
        let id = all[0]["notes"][0]["id"].clone();
        i.heard(&json!({"t": "cards", "do": "tick", "n": id}));
        assert_eq!(asked(&log)[0]["notes"][0]["done"], true);
        i.heard(&json!({"t": "cards", "do": "open", "tab": "jot", "new": true}));
        assert!(i.open && i.tab == Tab::Jot && i.jot_held(), "плюс сразу зовёт писать");
        // просьба включить модуль с самой карточки
        i.heard(&json!({"t": "cards", "do": "turn", "id": "focus"}));
        assert!(i.focus_on() && asked(&log).iter().any(|v| v["off"] == json!(["sky", "games", "hours"])));
        i.heard(&json!({"t": "cards", "do": "focus", "name": "start"}));
        assert!(i.timer.is_some() && asked(&log).iter().any(|v| v["timer"]["lap"] == "work"));
        // с карточки времени на его страницу, а оттуда назад в «Обзор»: там дверь к нему же
        i.heard(&json!({"t": "cards", "do": "turn", "id": "hours"}));
        i.heard(&json!({"t": "cards", "do": "open", "tab": "hours"}));
        assert!(i.has("hours") && i.tab == Tab::Hours && i.from == Tab::Home);
        // чужое и лишнее
        i.heard(&json!({"t": "cards", "do": "turn", "id": "wall"}));
        i.heard(&json!({"t": "cards", "do": "open", "tab": "?"}));
        assert!(!i.has("wall"));
    }
}
