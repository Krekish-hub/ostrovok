//! Плашки: уведомление, питание, обновление, конец таймера. Здесь же страница уведомлений и вид «Положить на полку».
//! Плашка устройства в `gear.rs`.
use super::ui::{Kind, Roller, Skin, MAIN, NEW, PLAIN};
use super::*;
use crate::paint::{r, R, S, TEXT};

const SMALL: S = TEXT.size(120);

/// Правый конец батарейки.
const NUB: &str = "M0 0A2 2 0 0 1 2 2V3A2 2 0 0 1 0 5Z";
pub(super) const PALETTE: &str = "M12 3.5a8.5 8.5 0 0 0 0 17c1.6 0 2.1-1.1 1.7-2.2-.5-1.4.3-2.8 1.9-2.8h1.900a3 3 0 0 0 3-3c0-5-3.800-9-8.500-9M8 11.500h.01M10.500 7.800h.01M15 8.200h.01";
const CLOUD: &str = "M7 18.5a4.5 4.5 0 0 1-.5-8.97A6 6 0 0 1 18 10.5a4 4 0 0 1-.5 8";
const DOWN: &str = "M12 11.5v8M9 16.7l3 3 3-3";
const UP: &str = "M12 19.7v-8M9 14.5l3-3 3 3";
const TICK: &str = "m8.8 14.8 2.4 2.4 4.3-4.6";
const INTO: &str = "M12 3.5v10M8 9.5l4 4 4-4";
/// Окно с крестиком.
const SHUT: &str = "M6.5 4h11A2.5 2.5 0 0 1 20 6.5v11a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 17.5v-11A2.5 2.5 0 0 1 6.5 4zM9.2 9.2l5.6 5.6M14.8 9.2l-5.6 5.6";
const TRAY: &str = "M4 14v4a2.5 2.5 0 0 0 2.5 2.5h11A2.5 2.5 0 0 0 20 18v-4";

/// Дела на потом: предложить обновление снова, вернуть кнопке обычную надпись, рассказать о новой версии, качнуть колокольчик.
const OFFER: u8 = 0;
const LABEL: u8 = 1;
const FRESH: u8 = 2;
const RING: u8 = 3;
/// Прочитанные уведомления, накопленные за «Фокус», отпустить.
const SPARE: u8 = 4;

/// Сколько уведомлений помним обычно и пока идёт «Фокус».
const FEW: usize = 3;
const LOT: usize = 20;
/// Строка списка; больше трёх: видно четыре с половиной, и понятно, что ниже есть ещё.
const NOTE: f32 = 46.0;

/// Уведомление Windows.
#[derive(Clone, Default)]
pub(super) struct News {
    app: String,
    title: String,
    text: String,
    at: String,
    /// Имя картинки в `pics`.
    icon: Option<String>,
}

impl News {
    /// Только имя и картинка, без самого уведомления.
    pub(super) fn new(app: &str, icon: Option<&str>) -> News {
        News { app: app.into(), icon: icon.map(String::from), ..News::default() }
    }
    pub(super) fn name(&self) -> &str {
        &self.app
    }
    pub(super) fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }
}

/// Что на плашке обновления: просто слова, вопрос с кнопками, идёт загрузка, уже обновились.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub(super) enum Mode {
    #[default]
    Info,
    /// Надели вид из файла; такой надеть не вышло.
    Look,
    Torn,
    /// Программа не закрылась.
    Stays,
    Ask,
    /// Можно ли отправлять отчёты.
    Share,
    Busy,
    Fresh,
}

#[derive(Default)]
pub struct Pops {
    /// Последние, новые впереди: `FEW`, а накопленных за «Фокус» до `LOT`.
    list: Vec<News>,
    lot: bool,
    /// Список на виду и как он прокручен.
    seen: bool,
    roll: Roller,
    /// Сколько из них ещё не видели.
    new: usize,
    /// Windows не даёт читать уведомления.
    denied: bool,
    /// То, что на плашке.
    note: News,
    /// Питание: слова, заряд, цвет.
    power: (&'static str, f32, C),
    /// Номер найденной новой версии.
    newer: Option<String>,
    /// Что пока написано на кнопке «Обновления» вместо обычного.
    said: Option<&'static str>,
    name: String,
    pub(super) sub: String,
    pub(super) mode: Mode,
    /// Каким был вид до того, как надели его из файла.
    pub(super) was: Value,
    /// Спросили про подробный отчёт, а не про первый.
    more: bool,
    /// Когда узнали, что обновились: отсюда рисуется галочка.
    fresh: f64,
    /// Файл держали прямо над островком. Пока вид уходит, помним последнее.
    over: bool,
    pub gear: gear::Gear,
    pub after: after::After,
}

/// Движение по точкам, как @keyframes: `t` от 0 до 1, между соседними точками ease-in-out.
pub(super) fn keys(t: f32, all: &[(f32, f32)]) -> f32 {
    let n = all.iter().rposition(|k| k.0 <= t).unwrap_or(0).min(all.len().saturating_sub(2));
    match all.get(n..n + 2) {
        Some([a, b]) => a.1 + (b.1 - a.1) * bend(EASE_BOTH, (t - a.0) / (b.0 - a.0)),
        _ => 0.0,
    }
}

/// Стрелка загрузки качается `times` раз и мягко встаёт на место.
fn sway(t: f32, times: f32) -> f32 {
    let end = 1.3 * times;
    if t < end { keys(t / 1.3 % 1.0, &[(0.0, -2.0), (0.5, 2.5), (1.0, -2.0)]) } else { -2.0 * (1.0 - bend(EASE_BOTH, (t - end) / 0.4)) }
}

/// Колокольчик: чуть больше полсекунды звенит, потом до конца круга ждёт.
pub(super) const BELLS: [(f32, f32); 7] = [(0.0, 0.0), (0.1, 14.0), (0.2, -14.0), (0.3, 14.0), (0.4, -14.0), (0.55, 0.0), (1.0, 0.0)];

/// Оттенок кружка с буквой по имени программы.
fn hue(app: &str) -> u32 {
    app.chars().fold(7, |a, c| (a * 31 + c.encode_utf16(&mut [0; 2])[0] as u32) % 360)
}

/// `oklch(.5 .11 hue)` обычным цветом.
fn tint(hue: u32) -> C {
    let (s, c) = (hue as f32).to_radians().sin_cos();
    let (a, b) = (0.11 * c, 0.11 * s);
    let [l, m, s] = [0.396_337_78 * a + 0.215_803_76 * b, -0.105_561_346 * a - 0.063_854_17 * b, -0.089_484_18 * a - 1.291_485_5 * b].map(|v| (0.5 + v).powi(3));
    [4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s, -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s, -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s]
        .iter()
        .map(|v| if *v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
        .fold(0, |all, v| all << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32) << 8 | 255
}

/// Строки одна под другой, все вместе посередине высоты `y`. Пустых как будто нет.
/// Браузер ставит буквы чуть выше середины строки, отсюда `lift`.
pub(super) fn lines(p: &mut Paint, (x, y): (f32, f32), w: f32, all: &[(&str, S, C)]) {
    let tall = |s: S| s.size as f32 * 0.13;
    let all = || all.iter().filter(|l| !l.0.is_empty());
    let mut y = y - all().map(|l| tall(l.1)).sum::<f32>() / 2.0;
    for (t, s, c) in all() {
        p.text(t, *s, r(x, y - draw::lift(*s), w, tall(*s)), *c);
        y += tall(*s);
    }
}

/// Значок программы, а без него первая буква её имени.
pub(super) fn avatar(p: &mut Paint, pics: &mut ui::Pics, a: R, round: f32, size: u16, n: &News) {
    if let Some(b) = n.icon.as_deref().and_then(|id| pics.at(p, id, a.w)) {
        p.fill(a, round, 0x2c2c30ff);
        return p.image(&b, a, round, 1.0);
    }
    p.fill(a, round, tint(hue(&n.app)));
    let t: String = n.app.chars().next().unwrap_or('?').to_uppercase().collect();
    let s = TEXT.size(size).bold().mid();
    p.text(&t, s, R { y: a.y - draw::lift(s), ..a }, INK);
}

fn or<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() { b } else { a }
}

impl Isle {
    /// Сообщения `note`, `access`, `device`, `charge`, `mouse`, `update`, `version`.
    pub(super) fn pops_heard(&mut self, v: &Value) {
        match v["t"].as_str().unwrap_or("") {
            "note" => self.noted(v),
            "access" => {
                self.pops.denied = v["ok"] == false;
                self.go();
            }
            "device" => self.plugged(v),
            "charge" => self.charged(v),
            "mouse" | "keys" | "phones" => self.drained(v),
            "update" => self.updating(v),
            // не под руку: программа спросит ещё раз
            "share" if self.hushed() => {}
            "share" if !self.hover && self.pop.is_none() && !self.engaged() => {
                self.store("share-asked", json!(unix().round()));
                // кто согласился на прежний, короткий отчёт, про подробный отвечает отдельно
                self.pops.more = v["more"] == true;
                let (name, sub) = if self.pops.more {
                    (t!("Сделать отчёты подробнее?", "More detailed reports?"), t!("Ещё USB-устройства, экраны и\nсчёт нажатий на островок", "Also USB devices, displays and\na count of clicks on the island"))
                } else {
                    (t!("Отправлять отчёты автору?", "Send reports to the author?"), t!("Железо, USB, плавность, счёт\nнажатий на островок. Без имён", "Hardware, USB, smoothness, click\ncounts on the island. No names"))
                };
                self.updated(name, sub, Mode::Share, 25.0);
            }
            "version" => self.versioned(v["v"].as_str().unwrap_or("")),
            _ => {}
        }
    }

    /// Пришли новые показания питания; `was`: прошлые.
    pub(super) fn power_told(&mut self, was: &Value) {
        let Some(batt) = self.sys["batt"].as_f64() else { return };
        let ac = self.sys["ac"] == true;
        let text = if ac != (was["ac"] == true) {
            if ac { t!("Заряжается", "Charging") } else { t!("От батареи", "On battery") }
        } else if !ac && batt <= 20.0 && was["batt"].as_f64().is_some_and(|b| b > 20.0) {
            t!("Низкий заряд", "Low battery")
        } else {
            return;
        };
        self.pops.power = (text, batt as f32, if ac { GOOD } else if batt <= 20.0 { WARN } else { INK });
        self.popup(Power, 3.2);
    }

    pub(super) fn pops_due(&mut self, n: u8) {
        match n {
            OFFER => self.offer(),
            LABEL => self.pops.said = None,
            after::AFTER => self.after_show(),
            // список смотрят или снова копим: отпустим потом
            SPARE if !self.pops.seen && !self.hushed() => {
                self.pops.lot = false;
                self.notes_trim();
                self.go();
            }
            FRESH if self.pop != Some(Done) => {
                let now = f!("Теперь версия {}", "Now version {}", self.pref("version").as_str().unwrap_or(""));
                self.updated(t!("Островок обновлён", "Ostrovok updated"), &now, Mode::Fresh, 4.5);
            }
            _ => {}
        }
    }

    /// Сколько секунд назад появилась плашка: от этого идут её движения. Если анимации выключены, все они давно кончились.
    pub(super) fn been(&self, s: Scene) -> f32 {
        if self.still { 99.0 } else { (self.now - self.views[s as usize].since) as f32 }
    }

    pub(super) fn pops_step(&mut self, dt: f32) -> bool {
        let t = self.been(self.scene);
        if self.scene != Done {
            self.never(Due::Own(Part::Pops, RING));
        }
        match self.scene {
            _ if self.still => false,
            Power => t < 1.15,
            Update => self.pops.mode == Mode::Fresh && self.ticked() < 0.85,
            Device => self.gear_moves(),
            Game => t < 1.7,
            Soon => t < 1.3,
            Done if self.focus_size().is_some() || self.jot_size().is_some() => t < 1.2,
            Open => self.tab == Tab::Notes && self.pops.roll.step(if self.still { 1.0 } else { dt }),
            Done => {
                // пока колокольчик ждёт следующего круга, кадры не нужны
                let wait = 1.1 - t % 1.1;
                if wait < 0.49 {
                    self.later(Due::Own(Part::Pops, RING), wait as f64);
                }
                wait >= 0.49
            }
            _ => false,
        }
    }

    /// Стрелка на плашке покачивается: пока держат файл, качают обновление или ждут ответа.
    pub(super) fn pops_spin(&self) -> bool {
        !self.still && match self.scene {
            Drop => true,
            Update => match self.pops.mode {
                Mode::Busy => true,
                Mode::Fresh => false,
                _ => self.been(Update) < 6.9,
            },
            _ => false,
        }
    }

    pub(super) fn pops_click(&mut self, k: Key) {
        match k.1 {
            "later" | "keep" => self.unpop(),
            "undo" => self.style_undo(),
            "missed" => self.show(Tab::Notes),
            "go" => self.fetch(),
            "yes" => {
                self.store("share", json!(true));
                self.store("share-more", json!(true));
                self.updated(t!("Спасибо, это помогает", "Thank you, this helps"), t!("Выключить: «Обновления и отчёты»", "To turn it off: Updates and reports"), Mode::Fresh, 5.0);
            }
            "no" => {
                self.store(if self.pops.more { "share-more" } else { "share" }, json!(false));
                self.unpop();
            }
            "privacy" => self.ask(json!({"t": "privacy"})),
            _ => {}
        }
    }

    // ---------- уведомления ----------

    /// Модуль убрали: список и число в шапке больше не нужны.
    pub(super) fn notes_drop(&mut self) {
        let gone: Vec<String> = std::mem::take(&mut self.pops.list).into_iter().filter_map(|n| n.icon).collect();
        self.pics.keep(|id| !gone.iter().any(|g| g == id));
        (self.pops.new, self.pops.lot, self.focus.missed) = (0, false, 0);
    }

    /// Лишние уходят из списка вместе с картинками.
    fn notes_trim(&mut self) {
        let most = if self.pops.lot { LOT } else { FEW };
        if self.pops.list.len() > most {
            // убираем картинку только у ушедшего: у следующего уведомления она могла прийти раньше его слов
            let old = self.pops.list.split_off(most);
            let used = |id: &str| self.pops.list.iter().chain([&self.pops.note]).any(|n| n.icon.as_deref() == Some(id));
            let gone: Vec<String> = old.into_iter().filter_map(|n| n.icon).filter(|id| !used(id)).collect();
            self.pics.keep(|id| !gone.iter().any(|g| g == id));
        }
        self.pops.roll.fit(self.pops.list.len() as f32 * NOTE - self.notes_tall());
    }

    /// Накопленное за «Фокус» отпустить через `secs` секунд.
    pub(super) fn notes_spare(&mut self, secs: f64) {
        if self.pops.lot {
            self.later(Due::Own(Part::Pops, SPARE), secs);
        }
    }

    /// Зовётся из `go`: со страницы ушли, прочитанное больше не нужно.
    pub(super) fn notes_scene(&mut self) {
        let on = self.scene == Open && self.tab == Tab::Notes;
        if self.pops.seen && !on {
            self.notes_spare(1.0);
        }
        self.pops.seen = on;
    }

    pub(super) fn notes_tall(&self) -> f32 {
        match self.pops.list.len() {
            0 => 104.0,
            n => (n as f32).min(4.5) * NOTE + if n > FEW { 0.0 } else { 6.0 },
        }
    }

    pub(super) fn notes_scroll(&mut self, d: f32) {
        self.pops.roll.turn(-d * NOTE / 120.0 * 1.5);
    }

    fn noted(&mut self, v: &Value) {
        // последнее могло прийти, когда модуль уже убрали
        if !self.has("notes") {
            return;
        }
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let n = News { app: s("app"), title: s("title"), text: s("text"), at: self.time().clock(), icon: v["icon"].as_str().map(String::from) };
        self.pops.list.insert(0, n.clone());
        let unseen = !(self.open && self.tab == Tab::Notes) as usize;
        self.pops.new += unseen;
        let hush = self.hushed();
        if hush {
            self.pops.lot = true;
            self.focus.missed += unseen;
        }
        // не перебиваем, пока островок открыт или человек работает
        let show = !self.open && !hush && self.flag("notes", true);
        if show {
            self.pops.note = n;
        }
        self.notes_trim();
        if show { self.popup(Note, 5.0) } else { self.go() }
    }

    pub(super) fn note_view(&mut self, p: &mut Paint, a: R) {
        let (k, was, y) = (bend(OUT, (self.been(Note) - 0.08) / 0.6), p.alpha, a.y + a.h / 2.0);
        let b = r(a.x + 16.0, y - 21.0, 42.0, 42.0);
        let n = &self.pops.note;
        p.alpha = was * k;
        p.push(b.mid(), (0.4 + 0.6 * k, 0.4 + 0.6 * k), (0.0, 0.0));
        avatar(p, &mut self.pics, b, 11.0, 180, n);
        p.pop();
        p.alpha = was;
        lines(p, (a.x + 71.0, y), a.w - 89.0, &[(&n.app, SMALL, DIM), (or(&n.title, &n.app), TEXT.size(140).bold(), INK), (&n.text, TEXT, DIM)]);
    }

    /// Сколько уведомлений в списке; сколько ещё не видели (в шапке).
    pub(super) fn notes_count(&self) -> usize {
        self.pops.list.len()
    }
    pub(super) fn notes_new(&self) -> usize {
        self.pops.new
    }
    /// Открыли страницу уведомлений.
    pub(super) fn notes_seen(&mut self) {
        self.pops.new = 0;
        self.focus.missed = 0;
        self.pops.roll.home();
        self.notes_trim();
    }

    pub(super) fn notes_page(&mut self, p: &mut Paint, a: R) {
        let long = self.pops.list.len() > FEW;
        let view = r(a.x, a.y, a.w, self.notes_tall());
        if long {
            self.ui.hit(view, Key(Part::Pops, "list", 0), Kind::Scroll);
            p.clip(view);
        }
        let shift = if long { p.snap(self.pops.roll.x()) } else { 0.0 };
        for (i, n) in self.pops.list.iter().enumerate() {
            let b = r(a.x, a.y + NOTE * i as f32 - shift, a.w, NOTE);
            if long && !b.touches(&view) {
                continue;
            }
            avatar(p, &mut self.pics, r(b.x, b.y + 6.0, 34.0, 34.0), 9.0, 150, n);
            let time = p.exact(&n.at, SMALL);
            p.text(&n.at, SMALL, r(b.right() - time, b.y + 5.0 - draw::lift(SMALL), time + 9.0, 15.6), DIM);
            lines(p, (b.x + 45.0, b.y + 23.0), b.w - 56.0 - time, &[(or(&n.title, &n.app), TEXT, INK), (or(&n.text, &n.app), TEXT, DIM)]);
        }
        if long {
            p.unclip();
        }
        if !self.pops.list.is_empty() {
            return;
        }
        let open = t!("Открыть настройки Windows", "Open Windows settings");
        let line = |y: f32| r(a.x, a.y + y - draw::lift(TEXT), a.w, 16.9);
        if !self.pops.denied {
            // как и другие пустые страницы: значок, что здесь и чего ждать
            p.icon(draw::BELL, r(a.mid().0 - 13.0, a.y + 9.0, 26.0, 26.0), DIM, 1.7);
            p.text(t!("Новых уведомлений нет", "No new notifications"), TEXT.mid(), line(47.0), INK);
            return p.text(t!("Здесь будут три последних", "The last three will show up here"), SMALL.mid(), line(67.0), DIM);
        }
        p.text(t!("Windows не даёт читать уведомления", "Windows doesn’t let us read notifications"), TEXT.mid(), line(14.55), DIM);
        let w = p.exact(open, TEXT) + 30.0;
        self.pill(p, Key(Part::Pops, "privacy", 0), r(a.x + (a.w - w) / 2.0, a.y + 41.45, w, 36.0), open, PLAIN);
    }

    // ---------- питание ----------

    pub(super) fn power_view(&mut self, p: &mut Paint, a: R) {
        let (t, batt, c) = self.pops.power;
        let (y, right) = (a.y + a.h / 2.0, a.right() - 16.0);
        lines(p, (a.x + 16.0, y), 150.0, &[(t, TEXT, INK)]);
        let num = TEXT.bold().num().show();
        p.text(&format!("{batt}%"), num.right(), r(right - 97.0, y - 10.0 - draw::lift(num), 60.0, 20.0), c);
        let b = r(right - 28.0, y - 7.0, 28.0, 14.0);
        p.border(b, 4.5, 1.0, c);
        p.push((0.0, 0.0), (1.0, 1.0), (b.right() + 1.0, b.y + 4.0));
        p.figure(NUB, c);
        p.pop();
        let full = b.grow(-2.5);
        let k = bend(OUT, (self.been(Power) - 0.15) / 1.0);
        p.push((full.x, y), (k, 1.0), (0.0, 0.0));
        p.fill(R { w: full.w * batt / 100.0, ..full }, 1.5, c);
        p.pop();
    }

    // ---------- обновление ----------

    /// Надпись на кнопке «Обновления» в настройках и есть ли новая версия.
    pub(super) fn update_label(&self) -> (String, bool) {
        match (self.pops.said, &self.pops.newer) {
            (Some(t), _) => (t.into(), false),
            (None, Some(v)) => (f!("Обновить до {v}", "Update to {v}"), true),
            _ => (options::UPDATES.t().into(), false),
        }
    }

    /// Нажали на кнопку «Обновления» в настройках.
    pub(super) fn update_press(&mut self) {
        if self.pops.newer.is_some() {
            return self.fetch();
        }
        self.say(t!("Проверяю…", "Checking…"), 60.0);
        self.ask(json!({"t": "update", "do": "check"}));
    }

    /// Слова на кнопке «Обновления» на `long` секунд.
    fn say(&mut self, t: &'static str, long: f64) {
        self.pops.said = Some(t);
        self.later(Due::Own(Part::Pops, LABEL), long);
    }

    /// Скачать и поставить.
    fn fetch(&mut self) {
        self.open = false;
        self.updated(t!("Скачиваю обновление", "Downloading the update"), t!("Островок сам откроется снова", "Ostrovok will reopen by itself"), Mode::Busy, 180.0);
        self.ask(json!({"t": "update", "do": "install"}));
    }

    pub(super) fn updated(&mut self, name: &str, sub: &str, mode: Mode, long: f64) {
        if mode == Mode::Fresh && self.pops.mode != mode {
            self.pops.fresh = self.now;
        }
        (self.pops.name, self.pops.sub, self.pops.mode) = (name.into(), sub.into(), mode);
        self.popup(Update, long);
    }

    /// Предложить новую версию, но не под руку и не чаще раза в день. Зовут и настройки, когда выключают обновление без вопросов.
    pub(super) fn offer(&mut self) {
        let Some(v) = self.pops.newer.clone() else { return };
        if self.hover || self.pop.is_some() || self.engaged() || self.hushed() {
            return self.later(Due::Own(Part::Pops, OFFER), 60.0);
        }
        let was = self.pref("later");
        if was["v"] == v.as_str() && unix() - was["at"].as_f64().unwrap_or(0.0) < 864e5 {
            return;
        }
        self.store("later", json!({"v": v, "at": unix().round()}));
        self.updated(&f!("Островок {v}", "Ostrovok {v}"), t!("Новая версия", "New version"), Mode::Ask, 15.0);
    }

    fn updating(&mut self, v: &Value) {
        match v["state"].as_str().unwrap_or("") {
            "found" => {
                self.pops.newer = v["v"].as_str().map(String::from);
                self.pops.said = None;
                // own: поставится само, когда за компьютером никого нет
                if v["asked"] != true && v["own"] != true {
                    self.offer();
                }
            }
            "none" => {
                self.pops.newer = None;
                self.say(t!("Новее нет", "Up to date"), 3.0);
            }
            "offline" => self.say(t!("Нет связи", "No connection"), 3.0),
            // ставится само сразу после включения: сказать, куда островок сейчас денется
            "self" => self.updated(t!("Обновляюсь", "Updating"), t!("Островок сам откроется снова", "Ostrovok will reopen by itself"), Mode::Busy, 180.0),
            "busy" => self.updated(t!("Проводник ещё копирует", "Files is still copying"), t!("Обновите, когда он закончит", "Update when it is done"), Mode::Info, 6.0),
            "forged" => self.updated(t!("Обновление не поставили", "The update was not installed"), t!("На нём нет подписи автора", "It isn’t signed by the author"), Mode::Info, 6.0),
            "failed" => self.updated(t!("Не удалось обновить", "The update failed"), t!("Проверьте интернет и попробуйте позже", "Check the internet and try later"), Mode::Info, 6.0),
            _ => {}
        }
    }

    /// Программа сообщила свою версию: если прошлый раз была другая, значит, обновились.
    fn versioned(&mut self, v: &str) {
        let new = self.pref("version").as_str().is_some_and(|was| !was.is_empty() && was != v);
        self.store("version", json!(v));
        if new {
            self.later(Due::Own(Part::Pops, FRESH), 1.5);
        }
    }

    /// Сколько секунд рисуется галочка.
    fn ticked(&self) -> f32 {
        self.been(Update).min(if self.still { 99.0 } else { (self.now - self.pops.fresh) as f32 })
    }

    pub(super) fn update_view(&mut self, p: &mut Paint, a: R) {
        let (y, c, mode) = (a.y + a.h / 2.0, self.look.shelf, self.pops.mode);
        let b = r(a.x + 18.0, y - 14.0, 28.0, 28.0);
        let look = matches!(mode, Mode::Look | Mode::Torn);
        p.icon(if look { PALETTE } else if mode == Mode::Stays { SHUT } else { CLOUD }, b, c, 1.8);
        if look || mode == Mode::Stays {
        } else if mode == Mode::Fresh {
            p.trace(TICK, b, GOOD, 2.2, bend(EASE_OUT, (self.ticked() - 0.25) / 0.6));
        } else {
            let times = if mode == Mode::Busy && !self.still { f32::INFINITY } else { 5.0 };
            let by = sway(self.been(Update), times) * 28.0 / 24.0;
            p.icon(if mode == Mode::Share { UP } else { DOWN }, r(b.x, b.y + by, 28.0, 28.0), c, 1.8);
        }
        let mut right = a.right() - 16.0;
        let main = Skin { bg: c, ..NEW };
        let ask = match mode {
            Mode::Ask => [("go", t!("Обновить", "Update"), main), ("later", t!("Позже", "Later"), PLAIN)],
            Mode::Look => [("keep", t!("Оставить", "Keep"), main), ("undo", t!("Вернуть", "Undo"), PLAIN)],
            _ => [("yes", t!("Да", "Yes"), main), ("no", t!("Нет", "No"), PLAIN)],
        };
        if matches!(mode, Mode::Ask | Mode::Share | Mode::Look) {
            for (name, t, how) in ask {
                let w = p.exact(t, how.s) + 30.0;
                self.pill(p, Key(Part::Pops, name, 0), r(right - w, y - 18.0, w, 36.0), t, how);
                right -= w + 12.0;
            }
        }
        let n = &self.pops;
        let (sub, last) = n.sub.split_once('\n').unwrap_or((&n.sub, ""));
        lines(p, (a.x + 58.0, y), right - a.x - 58.0, &[(&n.name, TEXT.size(140).bold(), INK), (sub, TEXT, DIM), (last, TEXT, DIM)]);
    }

    // ---------- конец таймера ----------

    pub(super) fn done_view(&mut self, p: &mut Paint, a: R) {
        if let Some((w, h, _)) = self.jot_size() {
            return self.jot_view(p, r(a.mid().0 - w / 2.0, a.y, w, h));
        }
        if let Some((w, h, _)) = self.focus_size() {
            return self.focus_card(p, r(a.mid().0 - w / 2.0, a.y, w, h));
        }
        let completed = self.timer_done().map(|(total, name)| (total, name.to_owned()));
        let y = if completed.is_some() { a.y + 25.0 } else { a.y + a.h / 2.0 };
        let b = r(a.x + 20.0, y - 13.0, 26.0, 26.0);
        let turn = if self.still { 0.0 } else { keys(self.been(Done) / 1.1 % 1.0, &BELLS) };
        p.spin((b.mid().0, b.y + 2.6), turn);
        p.icon(draw::BELL, b, AMBER, 1.8);
        p.pop();
        if let Some((total, name)) = completed {
            lines(p, (a.x + 60.0, y), 160.0, &[(t!("Время вышло", "Time’s up"), TEXT.size(150).bold(), INK), (&name, TEXT.size(120), DIM)]);
            let span = span((total / 1000.0).ceil() as u64);
            let mut font = TEXT.size(190).num().bold().right();
            let need = p.exact(&span, font);
            if need > 104.0 { font.size = (font.size as f32 * 102.0 / need) as u16; }
            ui::say(p, &span, font, r(a.right() - 124.0, y - 18.0, 108.0, 36.0), DIM);
            let w = (a.w - 48.0) / 3.0;
            let completion = self.timer_done_key();
            for (n, (key, text, how)) in [("repeat", t!("Повтор", "Repeat"), PLAIN), ("more", t!("+1 мин", "+1 min"), PLAIN), ("ok", t!("Готово", "Done"), MAIN)].into_iter().enumerate() {
                self.pill(p, Key(Part::Home, key, completion), r(a.x + 16.0 + n as f32 * (w + 8.0), a.y + 52.0, w, 32.0), text, how);
            }
            return;
        }
        lines(p, (a.x + 60.0, y), 130.0, &[(t!("Время вышло", "Time’s up"), TEXT.size(150).bold(), INK), (&self.house.name.clone(), TEXT.size(120), DIM)]);
        let mut right = a.right() - 16.0;
        // кнопки таймера: их нажатия придут прямо в `home_click`
        for (name, t, how) in [("ok", t!("Готово", "Done"), MAIN), ("more", t!("+1 мин", "+1 min"), PLAIN)] {
            let w = p.exact(t, how.s) + 30.0;
            self.pill(p, Key(Part::Home, name, 0), r(right - w, y - 18.0, w, 36.0), t, how);
            right -= w + 8.0;
        }
    }

    // ---------- файл над островком ----------

    pub(super) fn drop_view(&mut self, p: &mut Paint, a: R) {
        if self.scene == Drop {
            self.pops.over = self.over;
        }
        let (over, key, y) = (self.pops.over, Key(Part::Pops, "drop", 0), a.y + a.h / 2.0);
        let c = mix(DIM, self.look.shelf, self.ui.tw(key, 0, over as u8 as f32, 0.25, EASE));
        let k = self.ui.tw(key, 1, if over { 1.18 } else { 1.0 }, 0.45, OUT);
        let b = r(a.x + 22.0, y - 17.0, 34.0, 34.0);
        let by = if self.still { 0.0 } else { sway(self.been(Drop), f32::INFINITY) * 34.0 / 24.0 };
        p.push(b.mid(), (k, k), (0.0, 0.0));
        p.icon(INTO, r(b.x, b.y + by, 34.0, 34.0), c, 1.8);
        p.icon(TRAY, b, c, 1.8);
        p.pop();
        let t = if over { t!("Отпустите файл", "Drop the file") } else { t!("Положить на полку", "Put on the shelf") };
        lines(p, (a.x + 72.0, y), a.w - 94.0, &[(t, TEXT.size(150).bold(), INK), (t!("Сами файлы останутся на месте", "The files stay where they are"), TEXT, DIM)]);
    }

    /// Для проверок.
    #[cfg(debug_assertions)]
    pub(super) fn pops_report(&self) -> Value {
        let n = &self.pops;
        json!({
            "list": n.list.iter().map(|n| json!([n.app, n.title, n.text, n.at, n.icon])).collect::<Vec<_>>(), "new": n.new, "denied": n.denied, "note": n.note.title,
            "power": [n.power.0, n.power.1], "label": self.update_label(), "update": [n.name, n.sub, format!("{:?}", n.mode)], "gear": self.gear_report(), "after": self.after_report(),
            "pics": n.list.iter().filter_map(|n| n.icon.as_deref()).filter(|id| self.pics.has(id)).count(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    #[test]
    fn letters() {
        assert_eq!((hue(""), hue("Почта"), hue("Telegram")), (7, 335, 344));
        // эти цвета сняты с браузера; на единицу он иногда округляет иначе
        for (h, c) in [(7, 0x964558ff_u32), (40, 0x964a2fff), (90, 0x7c5f00ff), (140, 0x3e7232ff), (195, 0x007677ff), (217, 0x00718cff), (264, 0x4261a2ff), (300, 0x6d5398ff), (340, 0x8c4877ff)] {
            let near = tint(h).to_be_bytes().iter().zip(c.to_be_bytes()).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near, "оттенок {h}: {:08x}", tint(h));
        }
    }

    #[test]
    fn swinging() {
        assert_eq!((keys(0.1, &BELLS), keys(0.2, &BELLS), keys(0.7, &BELLS)), (14.0, -14.0, 0.0));
        assert!(keys(0.05, &BELLS) > 6.9 && keys(0.05, &BELLS) < 7.1);
        assert_eq!((sway(0.0, 5.0), sway(0.65, 5.0), sway(7.0, 5.0)), (-2.0, 2.5, 0.0));
    }

    #[test]
    fn news() {
        let mut i = isle(json!({}));
        let say = |i: &mut Isle, n: u32| i.heard(&json!({"t": "note", "app": "Почта", "title": format!("№{n}"), "text": "", "icon": format!("note:{n}")}));
        for n in 0..5 {
            i.pics.put(format!("note:{n}"), std::sync::Arc::new((vec![0; 4], 1, 1)));
            say(&mut i, n);
        }
        assert_eq!((i.scene, i.notes_count(), i.notes_new(), i.pops.note.title.as_str()), (Note, 3, 5, "№4"));
        assert_eq!([0, 1, 2, 3, 4].map(|n| i.pics.has(&format!("note:{n}"))), [false, false, true, true, true], "картинки ушедших не держим");
        i.show(Tab::Notes);
        say(&mut i, 5);
        assert_eq!((i.scene, i.notes_new(), i.tall.to), (Open, 0, 194.0), "читают: не перебиваем и не считаем");
        i.shut();
        i.heard(&json!({"t": "keeps", "k": "notes", "v": false}));
        say(&mut i, 6);
        assert_eq!((i.scene, i.notes_new()), (Idle, 1));
    }

    #[test]
    fn power() {
        let mut i = isle(json!({}));
        let mut say = |batt: Value, ac: bool| {
            i.unpop();
            i.heard(&json!({"t": "sys", "cpu": 1, "ram": 1, "batt": batt, "ac": ac}));
            i.pop.map(|_| (i.pops.power.0, i.pops.power.2))
        };
        assert_eq!(say(json!(50), true), None, "первые показания: молчим");
        assert_eq!(say(json!(50), false), Some(("От батареи", INK)));
        assert_eq!(say(json!(21), false), None);
        assert_eq!(say(json!(20), false), Some(("Низкий заряд", WARN)));
        assert_eq!(say(json!(19), false), None);
        assert_eq!(say(json!(19), true), Some(("Заряжается", GOOD)));
        assert_eq!(say(Value::Null, false), None, "батареи нет");
    }

    #[test]
    fn updates() {
        let mut i = isle(json!({}));
        let found = |own: bool| json!({"t": "update", "state": "found", "v": "9.9.9", "asked": false, "own": own});
        i.heard(&found(true));
        assert_eq!((i.pop, i.update_label()), (None, ("Обновить до 9.9.9".into(), true)), "поставится само");
        i.heard(&found(false));
        assert_eq!((i.pop, i.pops.mode), (Some(Update), Mode::Ask));
        i.pops_click(Key(Part::Pops, "later", 0));
        i.heard(&found(false));
        assert_eq!(i.pop, None, "раз в день");
        i.store("later", json!({"v": "9.9.9", "at": unix() - 9e7}));
        i.hover(true);
        i.heard(&found(false));
        assert!(i.pop.is_none() && i.due.iter().any(|d| d.0 == Due::Own(Part::Pops, OFFER)), "под руку не лезем");
        i.update_press();
        assert_eq!((i.pop, i.pops.mode), (Some(Update), Mode::Busy));
        i.heard(&json!({"t": "update", "state": "none"}));
        assert_eq!(i.update_label(), ("Новее нет".into(), false));
        i.pops_due(LABEL);
        assert_eq!(i.update_label(), ("Обновления".into(), false));
    }

    #[test]
    fn versions() {
        let mut i = isle(json!({}));
        let told = |i: &Isle| i.due.iter().any(|d| d.0 == Due::Own(Part::Pops, FRESH));
        i.heard(&json!({"t": "version", "v": "1.0"}));
        assert!(!told(&i), "первый запуск");
        i.heard(&json!({"t": "version", "v": "1.0"}));
        assert!(!told(&i));
        i.heard(&json!({"t": "version", "v": "1.1"}));
        assert!(told(&i) && i.pref("version") == "1.1");
        i.pops_due(FRESH);
        assert_eq!((i.pop, i.pops.sub.as_str()), (Some(Update), "Теперь версия 1.1"));
    }
}
