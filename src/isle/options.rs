//! Настройки, вид островка, живые обои, нижняя панель, кружки.
use super::ui::{fade, gauge_name, say, Key, Kind, Part, Skin, NEW, PLAIN};
use super::*;
use crate::paint::{mix, r, Align, R, S, TEXT};
use crate::lang::L;
use crate::wall::sun::DAY;

const SMALL: S = TEXT.size(120);
/// Фон выбранного: такой же, как у движка в `seg`.
const PICKED: C = 0x5a5a61ff;
const LOADS: &str = "*downloads";
/// Настройка `lang`; пусто: как в Windows.
const LANGS: [Option<&str>; 3] = [None, Some("ru"), Some("en")];
const BARS: [&str; 3] = ["win", "none", "dock"];

/// Живые обои: имя для программы, подпись и рисунок в клетке 120 на 64. Толщина 0: заливка.
pub(super) type Art = &'static [(&'static str, C, f32)];
pub(super) const WALLS: [(&str, L, Art); 6] = [
    ("none", L("Обои Windows", "Windows wallpaper"), &[
        ("M0 0H120V64H0Z", 0x2a5bd7ff, 0.0),
        ("M20 64C30 20 60 10 74 30C88 50 66 60 74 64Z", 0x4d86ffff, 0.0),
        ("M60 64C54 40 80 24 100 42C120 60 100 62 106 64Z", 0x7fb0ffff, 0.0),
    ]),
    ("peaks", L("Горы", "Mountains"), &[
        ("O88 17 7", 0xdfe8ffff, 0.0),
        ("M0 40L22 22 40 36 62 16 84 38 100 26 120 42V64H0Z", 0x26396fff, 0.0),
        ("M0 52L26 36 50 52 78 34 120 56V64H0Z", 0x17244cff, 0.0),
        ("M0 60L40 50 80 60 120 50V64H0Z", 0x0b1229ff, 0.0),
    ]),
    ("forest", L("Лес", "Forest"), &[
        ("M0 64V36l6-12 6 12 6-16 7 16 6-10 7 12 7-18 7 18 6-10 7 10 7-16 7 16 6-12 7 12 7-14 7 14 5-8 6 10V64z", 0x1b2d5aff, 0.0),
        ("M0 64V50l8-14 8 14 9-18 9 18 10-12 9 14 10-20 10 20 10-12 9 12 10-16 10 16 8-8v20z", 0x0a1127ff, 0.0),
        ("O24 40 1.5O52 30 1.2O70 44 1.6O96 34 1.3", 0xffe08aff, 0.0),
    ]),
    ("city", L("Город", "City"), &[
        ("M0 64V34h12V24h14v14h10V18h16v20h10V28h14v12h12V20h14v16h18v28z", 0x1a2752ff, 0.0),
        ("M0 64V46h18V36h16v12h14V32h18v18h16V40h14v10h24v14z", 0x0a1127ff, 0.0),
        ("M22 40h3v3h-3zM28 46h3v3h-3zM52 37h3v3h-3zM58 44h3v3h-3zM86 45h3v3h-3zM41 24h2v2h-2zM93 27h2v2h-2zM17 29h2v2h-2z", 0xffd27aff, 0.0),
    ]),
    ("stars", L("Созвездия", "Constellations"), &[
        ("M18 18L38 30 62 14 84 26 104 12M38 30L48 50 84 26M48 50L76 52 104 40 84 26", 0x7f9cf0b3, 0.7),
        ("O18 18 1.7O38 30 2.2O62 14 1.7O84 26 2.4O104 12 1.5O48 50 1.9O76 52 1.4O104 40 1.7", 0xdfe8ffff, 0.0),
    ]),
    ("waves", L("Волны", "Waves"), &[
        ("M0 14C20 4 40 26 60 15C80 4 100 4 120 16", 0x1a3e93ff, 1.3),
        ("M0 21C20 11 40 32 60 22C80 12 100 11 120 23", 0x1f3badff, 1.3),
        ("M0 28C20 18 40 38 60 29C80 20 100 18 120 30", 0x2334c7ff, 1.3),
        ("M0 35C20 25 40 44 60 36C80 28 100 25 120 37", 0x2f2fdaff, 1.3),
        ("M0 42C20 32 40 50 60 43C80 36 100 32 120 44", 0x5849dfff, 1.3),
        ("M0 49C20 39 40 56 60 50C80 44 100 39 120 51", 0x7d63e3ff, 1.3),
        ("M0 56C20 46 40 62 60 57C80 52 100 46 120 58", 0x9d7de8ff, 1.3),
    ]),
];
const TONES: [C; 5] = [0x3f64c8ff, 0x8455c9ff, 0x2f9478ff, 0xc2584fff, 0x7a8194ff];

/// Главный цвет живых обоев. None: стоят обычные обои Windows.
pub(super) fn wall_color(wall: &Value, sky: C) -> Option<C> {
    let tone = Isle::chosen(wall, "tone", DAY + 1, 0);
    let c = match wall["id"].as_str()? {
        "peaks" => 0x35539fff,
        "forest" => 0x2f4f9eff,
        "city" => 0x33509fff,
        "stars" => 0x7f9cf0ff,
        "waves" => 0x5849dfff,
        _ => return None,
    };
    Some(if tone == DAY { sky } else { tinted(c, tone) })
}

/// Тот же цвет в другом оттенке обоев, как hue-rotate и saturate в CSS.
fn tinted(c: C, tone: usize) -> C {
    // доли яркости красного, зелёного и синего
    const L: [f32; 3] = [0.213, 0.715, 0.072];
    let part = |n: u32| (c >> n & 255) as f32;
    let from = [part(24), part(16), part(8)];
    let gray: f32 = (0..3).map(|n| L[n] * from[n]).sum();
    let turn = |deg: f32| {
        let (s, k) = deg.to_radians().sin_cos();
        let by = [[-0.213, -0.715, 0.928], [0.143, 0.140, -0.283], [-0.787, 0.715, 0.072]];
        [0, 1, 2].map(|n| gray + (from[n] - gray) * k + s * (0..3).map(|m| by[n][m] * from[m]).sum::<f32>())
    };
    let to = match tone {
        1 => turn(42.0),
        2 => turn(-62.0),
        3 => turn(138.0),
        4 => from.map(|v| gray + (v - gray) * 0.12),
        _ => return c,
    };
    to.into_iter().fold(0, |all, v| all << 8 | v.round().clamp(0.0, 255.0) as u32) << 8 | c & 255
}

/// Кнопка не приняла нажатие: качает головой. `t`: секунды с нажатия.
fn refuse(t: f32) -> f32 {
    const AT: [f32; 5] = [0.0, -4.0, 4.0, -2.0, 0.0];
    let k = t / 0.3 * 4.0;
    if !(0.0..4.0).contains(&k) {
        return 0.0;
    }
    let n = k as usize;
    AT[n] + (AT[n + 1] - AT[n]) * k.fract()
}

#[derive(Default)]
pub struct Options {
    /// Островок запускается вместе с Windows.
    pub auto: bool,
    /// Какой кружок не принял нажатие и когда.
    no: Option<(usize, f64)>,
    /// Слова на кнопке отчёта, пока он собирается.
    report: Option<&'static str>,
    /// Отчётам есть куда уходить самим, и номер этого компьютера в них.
    can: bool,
    code: String,
}

impl Isle {
    /// Сообщения `autostart` и `stacks` (папку поставили в док или убрали прямо там).
    pub(super) fn options_heard(&mut self, v: &Value) {
        if v["t"] == "report" {
            return self.report_says(Some(t!("Не вышло", "It didn’t work")), 3.0);
        }
        if v["t"] == "share" {
            (self.opts.can, self.opts.code) = (v["can"] == true, v["code"].as_str().unwrap_or("").into());
            return self.go();
        }
        if v["t"] == "stacks" {
            let mut dock = self.whole("dock");
            dock["stacks"] = v["list"].clone();
            return self.store("dock", dock);
        }
        self.opts.auto = v["on"] == true;
    }

    pub(super) fn options_due(&mut self, _n: u8) {
        self.opts.report = None;
    }

    /// Отчёт готов (`None`) или ещё нет: слова на его кнопке на `long` секунд.
    pub(super) fn report_says(&mut self, t: Option<&'static str>, long: f64) {
        self.opts.report = t;
        self.later(Due::Own(Part::Options, 0), long);
    }

    pub(super) fn options_step(&mut self, _dt: f32) -> bool {
        self.opts.no = self.opts.no.filter(|n| self.now < n.1 + 0.3);
        self.opts.no.is_some()
    }

    pub(super) fn options_click(&mut self, k: Key) {
        let n = k.2;
        match k.1 {
            "auto" => {
                self.opts.auto = !self.opts.auto;
                self.ask(json!({"t": "autostart", "on": self.opts.auto}));
            }
            "notes" | "track" => drop(self.flip(k.1, true)),
            "events" => {
                let on = self.flip("events", true);
                self.events_flip(on);
            }
            "win" => {
                let on = self.flip("win", false);
                self.ask(json!({"t": "instead", "on": on}));
            }
            "upd" => {
                let on = self.flip("upd", true);
                self.ask(json!({"t": "update", "do": "auto", "on": on}));
                if !on {
                    self.offer();
                }
            }
            "lang" => {
                let want = LANGS[n.min(2)];
                self.store("lang", json!(want));
                crate::lang::set(want);
                self.tick();
                self.share();
                self.go();
            }
            "bar" => {
                if let Some(v) = BARS.get(n).filter(|v| **v != self.bar_mode()) {
                    self.set_bar(v);
                }
            }
            "to" => self.show(TABS[n]),
            "update" => self.update_press(),
            "share" => {
                // второй переключатель тут же, под рукой: плашкой об этом сразу не спрашиваем
                if self.flip("share", false) {
                    self.store("share-asked", json!(unix().round()));
                }
                self.go();
            }
            "more" => drop(self.flip("share-more", false)),
            // мышь отвечает не сразу; готовый отчёт прилетит на полку
            "report" if self.opts.report.is_none() => {
                self.report_says(Some(t!("Собираю…", "Collecting…")), 20.0);
                self.ask(json!({"t": "report"}));
            }
            "quit" => self.ask(json!({"t": "quit"})),
            "files" | "tasks" => {
                self.ask(json!({"t": k.1}));
                self.shut();
            }
            "bg" | "acc" | "size" | "form" | "round" | "light" | "move" => self.reskin(k.1, n),
            "rest" => self.rest_pick(n),
            "style" => self.style_send(),
            "wall" => {
                let id = WALLS[n.min(WALLS.len() - 1)].0;
                if self.whole("wall")["id"] != id {
                    self.rehang("id", json!(id));
                }
            }
            "tone" => self.rehang("tone", json!(n)),
            "calm" => self.rehang("calm", json!(n == 0)),
            "hide" => self.redock("hide", |on| json!(on != true)),
            "live" | "snow" => self.redock(k.1, |on| json!(on == false)),
            "tall" => self.redock("size", |_| json!(n)),
            "grow" => self.redock("grow", |_| json!(n)),
            "shape" => self.redock("shape", |_| json!(if n == 1 { "even" } else { "own" })),
            // пока не выбирали, стоит стрелка
            "tray" => self.redock("tray", |was| if n == 1 { json!("dock") } else if was == "dock" { json!("arrow") } else { was.clone() }),
            "load" => {
                let mut list = self.stacks();
                if list.iter().any(|k| k == LOADS) {
                    list.retain(|k| k != LOADS);
                } else {
                    list.insert(0, LOADS.into());
                }
                self.redock("stacks", |_| json!(list));
            }
            "pick" => self.pick(n),
            _ => {}
        }
    }

    pub(super) fn options_scroll(&mut self, _k: Key, _d: f32) {}

    /// Перевернуть настройку «да или нет». Возвращает, что вышло.
    fn flip(&mut self, k: &str, usual: bool) -> bool {
        let on = !self.flag(k, usual);
        self.store(k, json!(on));
        on
    }

    /// Что стоит внизу экрана: `win`, `none` или `dock`.
    pub(super) fn set_bar(&mut self, v: &str) {
        self.store("bar", json!(v));
        self.launch_share();
        self.ask(json!({"t": "taskbar", "mode": v}));
    }

    /// Номер выбранного в настройке `k`; испорченный: обычный.
    fn chosen(v: &Value, k: &str, all: usize, usual: usize) -> usize {
        v[k].as_u64().map(|n| n as usize).filter(|n| *n < all).unwrap_or(usual)
    }

    /// Поменять вид. Сразу видно и здесь, и в нижней панели.
    fn reskin(&mut self, k: &str, n: usize) {
        let mut look = self.whole("look");
        if look[k] == n {
            return;
        }
        look[k] = json!(n);
        self.store("look", look);
        self.dress_up(true);
        self.share();
        self.repaint();
        if k == "size" {
            self.ask(json!({"t": "zoom", "k": ZOOMS.get(n).unwrap_or(&1.0)}));
        }
        if k == "move" && !self.still {
            // показать, как теперь движется
            self.w.v += 500.0;
            self.tall.v += 160.0;
            self.force = self.look.moves[0];
        }
    }

    fn rehang(&mut self, k: &str, v: Value) {
        let mut wall = self.whole("wall");
        wall[k] = v;
        self.hang(wall);
    }

    pub(super) fn hang(&mut self, wall: Value) {
        self.store("wall", wall.clone());
        self.ask(json!({"t": "wall", "id": wall["id"], "tone": wall["tone"], "calm": wall["calm"]}));
        self.repaint();
    }

    /// Поменять настройку дока: `f` получает прежнее значение.
    fn redock(&mut self, k: &str, f: impl FnOnce(&Value) -> Value) {
        let mut dock = self.whole("dock");
        let new = f(&dock[k]);
        if dock[k] == new {
            return;
        }
        dock[k] = new;
        self.store("dock", dock);
        self.share();
    }

    /// Папки с диска, стоящие в доке. Пока их не трогали, там одни «Загрузки».
    fn stacks(&self) -> Vec<String> {
        match self.pref("dock")["stacks"].as_array() {
            Some(l) => l.iter().filter_map(|k| k.as_str().map(String::from)).collect(),
            None => vec![LOADS.into()],
        }
    }

    /// Показывать кружок или убрать: хотя бы один остаётся, больше четырёх не помещается.
    fn pick(&mut self, n: usize) {
        let (id, mut list) = (GAUGES[n.min(GAUGES.len() - 1)], self.shown_rings());
        let on = list.contains(&id);
        if if on { list.len() < 2 } else { list.len() >= 4 } {
            if !self.still {
                self.opts.no = Some((n, self.now));
            }
            return;
        }
        if on {
            list.retain(|k| *k != id);
        } else {
            list.push(id);
        }
        self.store("rings", json!(list));
        self.rings = Some(list.into_iter().map(String::from).collect());
        self.main_ring();
        self.go();
    }

    // ---------- страницы ----------

    /// Имя кнопки этого файла.
    fn own(name: &'static str) -> Key {
        Key(Part::Options, name, 0)
    }

    pub(super) fn settings_page(&mut self, p: &mut Paint, a: R) {
        let row = |n: f32| r(a.x, a.y + 26.0 * n, a.w, 26.0);
        let list = [
            ("auto", t!("Запускать вместе с Windows", "Start with Windows"), self.opts.auto, 0.0),
            ("win", t!("Клавиша Win открывает наш «Пуск»", "Win key opens our Start"), self.flag("win", false), 3.0),
            ("upd", t!("Обновляться без вопросов", "Update without asking"), self.flag("upd", true), 4.0),
        ];
        for (key, name, on, n) in list {
            self.toggle_row(p, row(n), Isle::own(key), name, on);
        }
        let show = row(1.0);
        self.label(p, show, t!("Показывать", "Show"));
        let mut x = a.right();
        for (key, name) in [("events", t!("События", "Events")), ("track", t!("Треки", "Tracks")), ("notes", t!("Уведомления", "Notifications"))] {
            // модуль убрали: выключать нечего
            if key == "notes" && !self.has("notes") {
                continue;
            }
            let (w, on) = (p.exact(name, SMALL) + 22.0, self.flag(key, true));
            self.tick_pill(p, Isle::own(key), r(x - w, show.y + 1.0, w, 24.0), name, on);
            x -= w + 6.0;
        }
        let (bar, mode) = (row(2.0), self.bar_mode());
        self.label(p, bar, t!("Панель внизу", "Bottom bar"));
        self.seg(p, Isle::own("bar"), (a.right(), bar.mid().1), &["Windows", t!("Нет", "None"), t!("Док", "Dock")], BARS.iter().position(|b| *b == mode).unwrap_or(0));
        if mode == "dock" {
            let s = TEXT.size(110);
            let b = r(a.x + p.exact(t!("Панель внизу", "Bottom bar"), TEXT) + 7.0, bar.y + 3.0, p.exact(t!("Настроить", "Set up"), s) + 18.0, 20.0);
            self.pill(p, Key(Part::Options, "to", Tab::Dock as usize), b, t!("Настроить", "Set up"), Skin { s, ..PLAIN });
        }
        let at = LANGS.iter().position(|l| *l == self.pref("lang").as_str()).unwrap_or(0);
        self.choice(p, row(5.0), "lang", t!("Язык", "Language"), &["Windows", "Русский", "English"], at);
        let five = (a.w - 24.0) / 5.0;
        for (n, (to, name)) in [(Tab::Look, t!("Вид", "Look")), (Tab::Pet, t!("Питомец", "Pet")), (Tab::Wall, t!("Обои", "Wallpaper")), (Tab::Rings, t!("Кружки", "Rings")), (Tab::Sky, t!("Погода", "Weather"))].into_iter().enumerate() {
            self.pill(p, Key(Part::Options, "to", to as usize), r(a.x + (five + 6.0) * n as f32, a.y + 165.0, five, 32.0), name, PLAIN);
        }
        // под столбцами верхнего ряда: «Обновления» шириной в два
        let (y, wide) = (a.y + 203.0, five * 2.0 + 6.0);
        let (name, new) = self.update_label();
        self.pill(p, Isle::own("update"), r(a.x, y, wide, 32.0), &name, if new { Skin { bg: self.look.shelf, ..NEW } } else { PLAIN });
        for (n, (to, name)) in [(Tab::Mods, t!("Модули", "Modules")), (Tab::Report, t!("Отчёт", "Report"))].into_iter().enumerate() {
            self.pill(p, Key(Part::Options, "to", to as usize), r(a.x + (five + 6.0) * (n + 2) as f32, y, five, 32.0), name, PLAIN);
        }
        self.pill(p, Isle::own("quit"), r(a.right() - five, y, five, 32.0), t!("Выход", "Quit"), PLAIN);
    }

    pub(super) fn report_tall(&self) -> f32 {
        90.0 + if !self.opts.can { 0.0 } else if self.flag("share", false) { 68.0 } else { 34.0 }
    }

    pub(super) fn report_page(&mut self, p: &mut Paint, a: R) {
        let mut y = a.y;
        if self.opts.can {
            self.toggle_row(p, r(a.x, y, a.w, 26.0), Isle::own("share"), t!("Отправлять автору раз в день, не во время игры", "Send to the author once a day, never while you play"), self.flag("share", false));
            y += 34.0;
            if self.flag("share", false) {
                self.toggle_row(p, r(a.x, y, a.w, 26.0), Isle::own("more"), t!("Подробно: USB, экраны, нажатия на островок", "Detailed: USB, displays, clicks on the island"), self.flag("share-more", false));
                y += 34.0;
            }
        }
        for line in [t!("В отчёте железо, плавность, нагрузка и сбои.", "The report holds hardware, smoothness, load and crashes."), t!("Имён, названий окон, файлов и программ в нём нет.", "No names, window titles, files or programs.")] {
            say(p, line, TEXT, r(a.x, y, a.w, 17.0), DIM);
            y += 19.0;
        }
        y += 14.0;
        let t = self.opts.report.unwrap_or(if self.has("shelf") { t!("Положить на полку", "Put on the shelf") } else { t!("Показать файл", "Show the file") });
        // ширина по самым длинным словам: кнопка не прыгает, пока отчёт собирается
        let w = p.exact(t!("Положить на полку", "Put on the shelf"), TEXT) + 30.0;
        self.pill(p, Isle::own("report"), r(a.right() - w, y, w, 32.0), t, PLAIN);
        if !self.opts.code.is_empty() {
            p.text(&f!("Этот компьютер: {}", "This computer: {}", self.opts.code), TEXT, r(a.x, y, a.w - w - 8.0, 32.0), DIM);
        }
    }

    fn toggle_row(&mut self, p: &mut Paint, a: R, key: Key, name: &str, on: bool) {
        self.label(p, a, name);
        self.switch(p, key, (a.right(), a.mid().1), on);
    }

    /// Строка: подпись и выбор одного из нескольких.
    fn choice(&mut self, p: &mut Paint, a: R, key: &'static str, name: &str, names: &[&str], at: usize) {
        self.label(p, a, name);
        self.seg(p, Isle::own(key), (a.right(), a.mid().1), names, at);
    }

    /// Строка: подпись и цвета точками.
    fn colors(&mut self, p: &mut Paint, a: R, key: &'static str, name: &str, list: &[C], at: usize) {
        self.label(p, a, name);
        self.dots(p, Isle::own(key), (a.right(), a.mid().1), list, at);
    }

    pub(super) fn look_page(&mut self, p: &mut Paint, a: R) {
        let look = self.whole("look");
        let row = |n: f32| r(a.x, a.y + 28.0 * n, a.w, 28.0);
        // последняя точка: цвет от обоев
        let own = self.paints();
        let (mut bg, mut acc) = (BG.to_vec(), ACC.to_vec());
        bg.push(own.deep);
        acc.push(own.acc);
        self.colors(p, row(0.0), "bg", t!("Цвет островка", "Island color"), &bg, Isle::chosen(&look, "bg", AUTO + 1, 0));
        self.colors(p, row(1.0), "acc", t!("Цвет кнопок", "Button color"), &acc, Isle::chosen(&look, "acc", AUTO + 1, 0));
        self.choice(p, row(2.0), "size", t!("Размер", "Size"), &[t!("Обычный", "Normal"), t!("Больше", "Bigger"), t!("Большой", "Large")], Isle::chosen(&look, "size", 3, 0));
        // форма и углы про одно и то же, им хватает одной строки
        let (own, ends) = (row(3.0), Isle::own("form"));
        self.label(p, own, t!("Форма", "Shape"));
        self.seg(p, ends, (own.x + 180.0, own.mid().1), &[t!("Капсула", "Capsule"), t!("Вырез", "Notch")], Isle::chosen(&look, "form", 2, 0));
        self.label(p, r(own.right() - 180.0, own.y, 52.0, own.h), t!("Углы", "Corners"));
        self.seg(p, Isle::own("round"), (own.right(), own.mid().1), &[t!("Круглые", "Round"), t!("Мягкие", "Soft")], Isle::chosen(&look, "round", 2, 0));
        self.choice(p, row(4.0), "light", t!("Свет под мышкой", "Glow under cursor"), &[t!("Нет", "None"), t!("Слабый", "Faint"), t!("Яркий", "Bright")], Isle::chosen(&look, "light", 3, 1));
        self.choice(p, row(5.0), "move", t!("Движение", "Motion"), &[t!("Ровное", "Smooth"), t!("Живое", "Lively"), t!("Упругое", "Springy")], Isle::chosen(&look, "move", 3, 1));
        self.rest_row(p, row(6.0));
        let own = row(7.0);
        self.label(p, own, t!("Весь вид одним файлом", "The whole look in one file"));
        let w = p.exact(t!("Отдать другу", "Share"), TEXT) + 24.0;
        self.pill(p, Isle::own("style"), r(own.right() - w, own.y + 2.0, w, 26.0), t!("Отдать другу", "Share"), PLAIN);
    }

    pub(super) fn wall_page(&mut self, p: &mut Paint, a: R) {
        let wall = self.whole("wall");
        let at = WALLS.iter().position(|w| wall["id"] == w.0).unwrap_or(0);
        let tone = Isle::chosen(&wall, "tone", DAY + 1, 0);
        let one = (a.w - 14.0) / 3.0;
        for n in 0..WALLS.len() {
            let b = r(a.x + (one + 7.0) * (n % 3) as f32, a.y + 71.0 * (n / 3) as f32, one, 64.0);
            self.wall_card(p, b, n, tone, n == at);
        }
        // последняя точка: небо по часам
        let mut tones = TONES.to_vec();
        tones.push(self.sky());
        self.colors(p, r(a.x, a.y + 144.0, a.w, 30.0), "tone", t!("Оттенок", "Tint"), &tones, tone);
        self.choice(p, r(a.x, a.y + 174.0, a.w, 30.0), "calm", t!("Движение", "Motion"), &[t!("Тихо", "Calm"), t!("Живо", "Lively")], (wall["calm"] != true) as usize);
    }

    fn wall_card(&mut self, p: &mut Paint, a: R, n: usize, tone: usize, on: bool) {
        let (key, (id, name, art)) = (Key(Part::Options, "wall", n), WALLS[n]);
        self.ui.hit(a, key, Kind::Push);
        let sink = self.ui.sink(key, 0.96);
        let zoom = self.ui.tw(key, 0, (self.ui.over == Some(key)) as u8 as f32, 0.7, OUT);
        let ring = self.ui.tw(key, 1, on as u8 as f32, 0.25, EASE);
        p.push(a.mid(), (sink, sink), (0.0, 0.0));
        // обои Windows оттенка не меняют
        let tone = if id == "none" { 0 } else { tone };
        let size = (a.w, a.h);
        let day = tone == DAY;
        // по часам: показываем днём
        let paint = |c: C| if day { mix(c, 0xc4def2ff, 0.55) } else { tinted(c, tone) };
        let pic = p.sketch(("wall", n * (DAY + 1) + tone), size, |p| {
            p.fill(r(0.0, 0.0, size.0, size.1), 0.0, if day { 0x4682bfff } else { 0x0a0d18ff });
            p.push((0.0, 0.0), (1.0, 1.0), (size.0 / 2.0 - 60.0, 0.0));
            for (d, c, bold) in art {
                if *bold > 0.0 {
                    p.icon(d, r(0.0, 0.0, 24.0, 24.0), paint(*c), *bold);
                } else {
                    p.figure(d, paint(*c));
                }
            }
            p.pop();
        });
        let shade = p.sketch(("shade", 0), size, |p| drop(p.fade(r(0.0, 35.7, size.0, 28.3), 0x00000000, 0x000000aa, 28.3)));
        pic.iter().for_each(|b| p.crop(b, a, 14.0, 1.0 + 0.07 * zoom));
        shade.iter().for_each(|b| p.crop(b, a, 14.0, 1.0));
        if ring > 0.0 {
            p.border(a.grow(2.0 * ring), 14.0 + 2.0 * ring, 2.0 * ring, fade(self.look.main, ring));
        }
        say(p, &name, TEXT.size(110).mid(), r(a.x, a.y + 45.7, a.w, 14.3), INK);
        p.pop();
    }

    pub(super) fn dock_page(&mut self, p: &mut Paint, a: R) {
        let dock = self.whole("dock");
        let row = |n: f32| r(a.x, a.y + 26.0 * n, a.w, 26.0);
        let (hide, beside) = (dock["hide"] == true, dock["tray"] == "dock");
        self.toggle_row(p, row(0.0), Isle::own("hide"), t!("Прятать панель", "Hide the dock"), hide);
        self.choice(p, row(1.0), "tall", t!("Размер", "Size"), &[t!("Малый", "Small"), t!("Средний", "Medium"), t!("Большой", "Large")], Isle::chosen(&dock, "size", 3, 1));
        self.choice(p, row(2.0), "grow", t!("Увеличение", "Magnify"), &[t!("Нет", "None"), t!("Немного", "A little"), t!("Сильное", "Strong")], Isle::chosen(&dock, "grow", 3, 2));
        self.choice(p, row(3.0), "shape", t!("Форма значков", "Icon shape"), &[t!("Своя", "Own"), t!("Плитка", "Tile")], (dock["shape"] == "even") as usize);
        self.choice(p, row(4.0), "tray", t!("Программы в фоне", "Background apps"), &[t!("Стрелка", "Arrow"), t!("В доке", "In the dock")], beside as usize);
        let last = row(5.0);
        self.label(p, last, t!("Показывать", "Show"));
        let (t, loads) = (self.time(), self.stacks().iter().any(|k| k == LOADS));
        // снег только с середины декабря до середины января
        let snow = t.month == 12 && t.day >= 15 || t.month == 1 && t.day <= 14;
        let mut x = a.right();
        for (key, name, on) in [("snow", t!("Снег", "Snow"), dock["snow"] != false), ("load", t!("Загрузки", "Downloads"), loads), ("live", t!("Метки", "Badges"), dock["live"] != false)] {
            if key == "snow" && !snow {
                continue;
            }
            let w = p.exact(name, SMALL) + 22.0;
            self.tick_pill(p, Isle::own(key), r(x - w, last.y + 1.0, w, 24.0), name, on);
            x -= w + 6.0;
        }
        let hint = if beside {
            t!("Колечко под значком: открыта в фоне. Правая кнопка: её меню", "A ring under an icon: running in the background. Right-click: its menu")
        } else if hide {
            t!("Подведите курсор к нижнему краю, и она выедет", "Move the cursor to the bottom edge and it slides out")
        } else {
            t!("Под панель внизу экрана выделено место", "Space at the bottom of the screen is reserved for the dock")
        };
        say(p, hint, SMALL, r(a.x, a.y + 162.0, a.w, 15.6), DIM);
    }

    /// Кнопка, которая остаётся нажатой.
    fn tick_pill(&mut self, p: &mut Paint, key: Key, a: R, name: &str, on: bool) {
        let k = self.ui.tw(key, 0, on as u8 as f32, 0.2, EASE);
        let bg = |c| mix(c, PICKED, k);
        self.pill(p, key, a, name, Skin { bg: bg(FILL), hot: bg(PLAIN.hot), ink: if on { INK } else { DIM }, s: SMALL });
    }

    pub(super) fn rings_page(&mut self, p: &mut Paint, a: R) {
        let list = self.shown_rings();
        let mut x = a.right();
        for (key, name) in [("tasks", t!("Диспетчер", "Task manager")), ("files", t!("Проводник", "Files"))] {
            if !self.has(key) {
                continue;
            }
            let w = p.exact(name, SMALL) + 22.0;
            self.pill(p, Isle::own(key), r(x - w, a.y, w, 22.0), name, Skin { s: SMALL, ..PLAIN });
            x -= w + 6.0;
        }
        let hint = if list.len() >= 4 { t!("Выбрано четыре, больше не влезет", "Four picked, no room for more") } else { t!("Выберите до четырёх", "Pick up to four") };
        say(p, hint, TEXT, r(a.x, a.y, x + 6.0 - a.x, 22.0), DIM);
        let one = (a.w - 14.0) / 3.0;
        let all: Vec<usize> = (0..GAUGES.len()).filter(|n| self.vals.iter().any(|g| g.0 == GAUGES[*n])).collect();
        for (at, n) in all.into_iter().enumerate() {
            let b = r(a.x + (one + 7.0) * (at % 3) as f32, a.y + 31.0 + 51.0 * (at / 3) as f32, one, 44.0);
            self.ring_card(p, b, n, list.contains(&GAUGES[n]));
        }

    }

    fn ring_card(&mut self, p: &mut Paint, a: R, n: usize, on: bool) {
        let (key, id) = (Key(Part::Options, "pick", n), GAUGES[n]);
        let Some((v, c)) = self.vals.iter().find(|g| g.0 == id).map(|g| (g.1.v, g.1.tone)) else { return };
        self.ui.hit(a, key, Kind::Push);
        let sink = self.ui.sink(key, 0.95);
        let k = self.ui.tw(key, 0, on as u8 as f32, 0.25, EASE);
        let ink = self.ui.tw(key, 1, (on || self.ui.over == Some(key)) as u8 as f32, 0.25, EASE);
        let grown = self.ui.tw(key, 2, if on { 1.06 } else { 1.0 }, 0.45, OUT);
        let part = self.ui.tw(key, 3, v, 0.7, OUT) / 100.0;
        let no = self.opts.no.filter(|o| o.0 == n).map_or(0.0, |o| refuse((self.now - o.1) as f32));
        p.push(a.mid(), (sink, sink), (no, 0.0));
        p.fill(a, 14.0, mix(0xffffff14, FILL, k));
        if k > 0.0 {
            p.border(a, 14.0, 1.5 * k, fade(0xffffff38, k));
        }
        let (name, unit) = gauge_name(id);
        let (at, ink, was) = ((a.x + 22.0, a.mid().1), mix(DIM, INK, ink), p.alpha);
        p.alpha = was * (0.5 + 0.5 * k);
        p.push(at, (grown, grown), (0.0, 0.0));
        const SIDE: f32 = 30.0 / 36.0;
        p.arc(at, 15.5 * SIDE, 1.0, FILL, 3.4 * SIDE);
        p.arc(at, 15.5 * SIDE, part.clamp(0.0, 1.0), c, 3.4 * SIDE);
        let s = TEXT.size(110).bold().num().show();
        p.text(&format!("{v}{unit}"), S { align: Align::Mid, ..s }, r(at.0 - 20.0, at.1 - 10.0 - draw::lift(s), 40.0, 20.0), ink);
        p.pop();
        p.alpha = was;
        say(p, name, SMALL, r(a.x + 45.0, a.y, a.w - 53.0, a.h), ink);
        p.pop();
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

    /// Нажать и посмотреть, что после этого попросили у программы.
    fn tap(i: &mut Isle, log: &Log, name: &'static str, n: usize) -> Vec<Value> {
        log.lock().unwrap().clear();
        i.options_click(Key(Part::Options, name, n));
        std::mem::take(&mut *log.lock().unwrap())
    }

    #[test]
    fn hues() {
        // те же числа, что у фильтров браузера
        let far = |a: C, b: C| (0..4).map(|n| ((a >> (n * 8) & 255) as i32 - (b >> (n * 8) & 255) as i32).abs()).max().unwrap();
        assert_eq!(tinted(0x26396fff, 0), 0x26396fff);
        assert!(far(tinted(0x808080ff, 3), 0x808080ff) <= 1, "серый не меняется");
        assert!(far(tinted(0xff000080, 4), 0x4e302f80) <= 32);
        let (r, g, b) = (tinted(0x26396fff, 2) >> 24, tinted(0x26396fff, 2) >> 16 & 255, tinted(0x26396fff, 2) >> 8 & 255);
        assert!(g > r && g > b, "хвоя зелёная: {r} {g} {b}");
    }

    #[test]
    fn refusing() {
        assert_eq!([-1.0, 0.0, 0.075, 0.15, 0.3, 5.0].map(refuse), [0.0, 0.0, -4.0, 4.0, 0.0, 0.0]);
    }

    #[test]
    fn looks() {
        let (mut i, log) = isle(json!({"look": {"bg": 77}}));
        let said = tap(&mut i, &log, "size", 2);
        assert_eq!((said[0]["k"].as_str(), said[0]["v"]["size"].as_u64(), said[1]["t"].as_str(), said[2]["k"].as_f64()), (Some("look"), Some(2), Some("keep"), Some(1.25)));
        assert!(tap(&mut i, &log, "size", 2).is_empty(), "то же самое не повторяем");
        tap(&mut i, &log, "acc", 1);
        i.now += 5.0;
        i.step(0.01);
        assert_eq!(i.look.main, ACC[1]);
        // цвет от обоев: просим его у программы, а живые обои важнее картинки Windows
        let said = tap(&mut i, &log, "acc", AUTO);
        assert!(said.iter().any(|m| m["t"] == "tint"), "{said:?}");
        let sky = Tint::of(0x2f7fe0ff);
        let mut told = sky.json();
        told["t"] = json!("tint");
        i.heard(&told);
        i.now += 5.0;
        i.step(0.01);
        assert_eq!((i.look.main, i.look.shelf, i.look.bg), (sky.acc, sky.acc, BG[0]));
        i.keep.insert("wall".into(), json!({"id": "waves", "tone": 2}));
        i.repaint();
        i.now += 5.0;
        i.step(0.01);
        assert!(i.look.main != sky.acc && i.look.main == i.paints().acc);
        i.keep.remove("wall");
        tap(&mut i, &log, "move", 2);
        assert!(i.w.v > 0.0 && i.force == (300.0, 17.0));
    }

    #[test]
    fn docking() {
        let (mut i, log) = isle(json!({}));
        let said = tap(&mut i, &log, "load", 0);
        assert_eq!((&said[0]["v"]["stacks"], &said[1]["t"]), (&json!([]), &json!("keep")));
        i.heard(&json!({"t": "stacks", "list": ["C:\\a"]}));
        assert_eq!(tap(&mut i, &log, "load", 0)[0]["v"]["stacks"], json!([LOADS, "C:\\a"]));
        for (name, n, k, want) in [("hide", 0, "hide", json!(false)), ("live", 0, "live", json!(false)), ("live", 0, "live", json!(true)), ("tray", 1, "tray", json!("dock")), ("tall", 0, "size", json!(0))] {
            assert_eq!(tap(&mut i, &log, name, n)[0]["v"][k], want, "{name}");
        }
        assert!(tap(&mut i, &log, "tall", 0).is_empty());
        let (mut i, log) = isle(json!({}));
        assert!(tap(&mut i, &log, "tray", 0).is_empty(), "стрелка и так выбрана");
    }

    #[test]
    fn picking() {
        let (mut i, log) = isle(json!({}));
        i.heard(&json!({"t": "sys", "cpu": 30, "ram": 50, "batt": null, "ac": true}));
        i.heard(&json!({"t": "sense", "temp": 40, "gpu": 5, "fan": 6, "vram": 7, "disk": 8}));
        assert_eq!(tap(&mut i, &log, "pick", 0)[0]["v"], json!(["ram"]));
        assert!(tap(&mut i, &log, "pick", 1).is_empty() && i.opts.no.is_some(), "последний не убрать");
        for (n, len) in [(2, 2), (3, 3), (4, 4), (5, 4)] {
            tap(&mut i, &log, "pick", n);
            assert_eq!(i.shown_rings().len(), len);
        }
        assert_eq!(i.main(), "ram");
    }

    #[test]
    fn switching() {
        let (mut i, log) = isle(json!({"win": true}));
        assert_eq!(tap(&mut i, &log, "win", 0), [json!({"t": "keeps", "k": "win", "v": false}), json!({"t": "instead", "on": false})]);
        assert_eq!(tap(&mut i, &log, "bar", 2), [json!({"t": "keeps", "k": "bar", "v": "dock"}), json!({"t": "taskbar", "mode": "dock"})]);
        assert!(tap(&mut i, &log, "bar", 2).is_empty());
        assert_eq!(tap(&mut i, &log, "tone", 3)[1], json!({"t": "wall", "id": "none", "tone": 3, "calm": false}));
        assert_eq!(tap(&mut i, &log, "calm", 0)[0]["v"], json!({"id": "none", "tone": 3, "calm": true}));
    }
}
