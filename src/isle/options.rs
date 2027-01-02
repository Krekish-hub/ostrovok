//! Настройки, вид островка, живые обои, нижняя панель, кружки.
use super::ui::{fade, gauge_name, say, Key, Kind, Part, Skin, PLAIN};
use super::*;
use crate::paint::{mix, r, Align, R, S, TEXT};
use crate::lang::L;
use super::own::PIC;
use crate::wall::own::ID;
use crate::wall::sun::{ALL, COVER, DAY};

const SMALL: S = TEXT.size(120);
/// Фон выбранного: такой же, как у движка в `seg`.
const PICKED: C = 0x5a5a61ff;
/// Цвета значков в доке: свои, все одного цвета, белые на стекле.
pub(super) const PAINTS: [&str; 3] = ["own", "one", "glass"];
pub(super) const LOADS: &str = "*downloads";
/// Настройка `lang`; первая: как в Windows.
pub(super) const LANGS: [&str; 3] = ["auto", "ru", "en"];
const BARS: [&str; 3] = ["win", "none", "dock"];
/// Слова кнопки обновлений, пока сказать нечего.
pub(super) const UPDATES: L = L("Обновления", "Updates");

/// Живые обои: имя для программы, подпись и рисунок в клетке 120 на 64. Толщина 0: заливка.
pub(super) type Art = &'static [(&'static str, C, f32)];
pub(super) const WALLS: [(&str, L, Art); 11] = [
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
    ("aurora", L("Сияние", "Aurora"), &[
        ("M0 34V6C14 14 20 2 34 8C50 14 56 0 72 6C90 12 100 2 120 10V30C104 22 92 32 74 26C56 20 46 34 30 30C18 27 10 34 0 34z", 0x3b2f8f55, 0.0),
        ("M0 36V20C14 26 20 14 34 20C50 26 56 12 72 18C90 24 100 14 120 22V33C104 25 92 35 74 29C56 23 46 37 30 33C18 30 10 37 0 36z", 0x3fae9c77, 0.0),
        ("M0 36C10 37 18 30 30 33C46 37 56 23 74 29C92 35 104 25 120 33", 0x6fe0bfff, 1.6),
        ("M0 45L8 42 16 45 26 41 36 44 48 42 60 45 74 42 86 44 98 40 110 44 120 41V50H0z", 0x0a1127ff, 0.0),
        ("M10 55H34M52 58H84M92 54H112", 0x4f9fb088, 1.2),
    ]),
    ("deep", L("Глубина", "The deep"), &[
        ("M0 0H120V30C80 40 40 22 0 34z", 0x2c4a9e66, 0.0),
        ("M34 33C34 12 62 12 62 33C58 31 55 35 52 33C49 31 46 35 43 33C40 31 37 35 34 33z", 0x4fb4b8cc, 0.0),
        ("M38 34C36 42 41 46 38 56M45 35C44 44 49 48 46 60M52 35C53 43 48 48 52 58M58 34C60 42 55 46 59 54", 0x4fb4b8aa, 1.1),
        ("M80 27C80 14 98 14 98 27C95 25 92 29 89 27C86 25 83 29 80 27z", 0x9a5fe0bb, 0.0),
        ("M83 28C82 33 85 36 83 42M89 29C89 35 91 38 89 45M95 28C96 33 93 36 95 41", 0x9a5fe099, 1.0),
        ("O16 44 1.2O24 22 0.9O72 50 1.1O108 40 1.3O104 12 0.8O12 14 0.9", 0xbfd8ffaa, 0.0),
    ]),
    ("rain", L("Дождь", "Rain"), &[
        ("M0 0L52 37 0 40zM120 0L68 37 120 40z", 0x0a1024cc, 0.0),
        ("O16 14 6O32 24 3.6O42 30 2.2O49 34 1.4O104 14 6O88 24 3.6O78 30 2.2O71 34 1.4", 0xffb25acc, 0.0),
        ("M16 46V62M32 42V52M42 40V46M104 46V62M88 42V52M78 40V46", 0xffb25a44, 3.0),
        ("O65 41 1.6O72 41 1.6", 0xff5a4aff, 0.0),
        ("O47 44 1.9O55 44 1.9", 0xfff1d6ff, 0.0),
        ("M10 24L8 34M60 4L58 16M94 40L92 52M66 48L64 58M26 2L24 10M112 26L110 36", 0xbfd0ff66, 0.8),
    ]),

    ("neon-horizon", L("Неоновый горизонт", "Neon Horizon"), &[
        ("M0 0H240V64H0Z", 0x182043ff, 0.0),
        ("O120 23 13", 0xffaa9bff, 0.0),
        ("M108 27H132M109 32H131", 0x36234dff, 1.3),
        ("M0 39L34 24 62 35 86 29 120 40 154 30 176 35 210 24 240 39V64H0Z", 0x252044ff, 0.0),
        ("M0 42L44 36 84 43 120 40 166 42 206 34 240 42V64H0Z", 0x11162fff, 0.0),
        ("M0 46H240M0 52H240M0 59H240M120 42L0 64M120 42L60 64M120 42V64M120 42L180 64M120 42L240 64", 0xa977d0aa, 0.6),
    ]),
    // пока файла нет или показываем чужую тему; у выбранного на карточке его уменьшенная копия
    ("own", L("Своё", "Your own"), &[
        ("M0 0H120V64H0Z", 0x26396fff, 0.0),
        ("O86 19 8", 0xdfe8ffcc, 0.0),
        ("M0 64V50L34 22 62 46 80 32 120 60V64z", 0x4d6cc0ff, 0.0),
        ("M0 64V58L34 32 66 60 80 48 104 64z", 0x7f9cf0ff, 0.0),
    ]),
];
/// Высота карточки обоев. Ниже четырёх рядов выглядывает следующая строка: видно, что страница листается.
const CARD: f32 = 57.0;
/// Номер своих обоев в `WALLS`.
pub(super) const OWN: usize = WALLS.len() - 1;
pub(super) const TONES: [C; 5] = [0x3f64c8ff, 0x8455c9ff, 0x2f9478ff, 0xc2584fff, 0x7a8194ff];

/// Главный цвет живых обоев. None: стоят обычные обои Windows.
/// `sky`: цвет неба в этот час, `hue`: цвет обложки, если хоть одна уже была.
pub(super) fn wall_color(wall: &Value, sky: C, hue: Option<C>) -> Option<C> {
    let tone = Isle::chosen(wall, "tone", ALL, 0);
    let c = match wall["id"].as_str()? {
        "peaks" => 0x35539fff,
        "forest" => 0x2f4f9eff,
        "city" => 0x33509fff,
        "stars" => 0x7f9cf0ff,
        "waves" => 0x5849dfff,
        "aurora" => 0x37a08fff,
        "deep" => 0x3f74c4ff,
        "rain" => 0x4a62b4ff,
        "neon-horizon" => 0x9a6bcaff,
        // у своих цвет один: тот, что на картинке
        ID => return wall["dye"].as_u64().map(|c| c as C),
        _ => return None,
    };
    Some(match (tone, hue) {
        (DAY, _) => sky,
        (COVER, Some(hue)) => hue,
        _ => tinted(c, tone),
    })
}

/// Тот же цвет в другом оттенке обоев, как hue-rotate и saturate в CSS.
pub(super) fn tinted(c: C, tone: usize) -> C {
    // доли яркости красного, зелёного и синего
    const L: [f32; 3] = [0.213, 0.715, 0.072];
    let part = |n: u32| (c >> n & 255) as f32;
    let from = [part(24), part(16), part(8)];
    // окна, светлячки и фонари на обоях тёплые в любом оттенке
    if from[0] > from[2] + 70.0 {
        return c;
    }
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
    pub report: Option<&'static str>,
    /// Отчётам есть куда уходить самим, и номер этого компьютера в них.
    pub can: bool,
    pub code: String,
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

    pub(super) fn options_due(&mut self, n: u8) {
        match n {
            super::knobs::BLINK => self.live = true,
            _ => self.opts.report = None,
        }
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
            // уведомления убраны из модулей: переключатель возвращает и сам модуль
            "notes" if !self.has("notes") => {
                self.store("notes", json!(true));
                self.mod_turn("notes");
            }
            "notes" | "track" => drop(self.flip(k.1, true)),
            "words.rest" => {
                self.flip("words.rest", false);
                self.go();
            }
            "rain" => {
                self.flip("rain", true);
                self.rain_plan();
            }
            "events" => {
                let on = self.flip("events", true);
                self.events_flip(on);
            }
            "lead" => self.knob_lead(n),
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
                crate::lang::set(Some(want));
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
            "meet" => self.show(Tab::Meet),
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
            "rest.width" => self.rest_width_pick(n),
            "open.size" => self.open_size_pick(n),
            "style" => self.style_send(),
            _ if k.1.starts_with("set") || k.1.starts_with("dusk") => self.looks_click(k),
            "wall" => {
                let id = WALLS[n.min(WALLS.len() - 1)].0;
                if id == ID && self.own_file().is_none() {
                    self.own_ask();
                } else if self.whole("wall")["id"] != id {
                    self.rehang("id", json!(id));
                }
            }
            "wall.pick" => self.own_ask(),
            "fit" => self.rehang("fit", json!(n)),
            "tone" => self.rehang("tone", json!(n)),
            "calm" => self.rehang("calm", json!(n == 0)),
            "beat" => {
                let on = self.whole("wall")["beat"] != false;
                self.rehang("beat", json!(!on));
            }
            "hide" => self.redock("hide", |on| json!(on != true)),
            "live" | "snow" | "pour" => self.redock(k.1, |on| json!(on == false)),
            "contrast-marks" => self.redock(k.1, |on| json!(on != true)),
            "tall" => self.redock("size", |_| json!(n)),
            "grow" => self.redock("grow", |_| json!(n)),
            // одного цвета значки бывают только на плитках: вернули свою форму, вернулись и цвета
            "shape" if n == 0 && self.paint_at() > 0 => {
                let mut dock = self.whole("dock");
                (dock["shape"], dock["paint"]) = (json!("own"), json!("own"));
                self.store("dock", dock);
                self.share();
            }
            "shape" => self.redock("shape", |_| json!(if n == 1 { "even" } else { "own" })),
            "paint" => self.redock("paint", |_| json!(PAINTS.get(n).unwrap_or(&"own"))),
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
        // от выбранного зависит, какие строки стоят ниже
        if self.open && super::knobs::listed(self.tab) {
            self.go();
        }
    }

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
    pub(super) fn chosen(v: &Value, k: &str, all: usize, usual: usize) -> usize {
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
        self.wall_ask(&wall);
        self.wall_sing();
        self.repaint();
    }

    /// Попросить программу повесить обои. Путь к своим лежит отдельно от остального: ни в отчёт, ни в файл с видом он не попадёт.
    pub(super) fn wall_ask(&self, wall: &Value) {
        let mut v = json!({"t": "wall", "id": wall["id"], "tone": wall["tone"], "calm": wall["calm"]});
        if wall["id"] == ID {
            (v["file"], v["fit"]) = (json!(self.own_file()), wall["fit"].clone());
        }
        self.ask(v);
    }

    /// Живым обоям: играет ли музыка и какого цвета её обложка. Говорим, только когда что-то сменилось.
    pub(super) fn wall_sing(&mut self) {
        let wall = self.whole("wall");
        let play = self.playing && !self.still && wall["id"] != "none" && wall["id"] != ID && wall["calm"] != true && wall["beat"] != false;
        let now = (play, self.hue);
        if self.sung != now {
            self.sung = now;
            self.ask(json!({"t": "sing", "play": play, "hue": self.hue.unwrap_or(0)}));
        }
    }

    /// Пришла обложка: обои и цвета, взятые от них, перекрашиваются вслед за ней.
    pub(super) fn wall_dress(&mut self, c: C) {
        if self.hue == Some(c) {
            return;
        }
        self.hue = Some(c);
        self.wall_sing();
        let wall = self.whole("wall");
        if wall["tone"] == COVER && wall["id"] != "none" {
            self.repaint();
        }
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

    /// Каких цветов значки в доке, номер из `PAINTS`.
    pub(super) fn paint_at(&self) -> usize {
        let dock = self.whole("dock");
        PAINTS.iter().position(|p| dock["paint"] == *p).unwrap_or(0)
    }

    /// Папки с диска, стоящие в доке. Пока их не трогали, там одни «Загрузки».
    pub(super) fn stacks(&self) -> Vec<String> {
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
    pub(super) fn own(name: &'static str) -> Key {
        Key(Part::Options, name, 0)
    }

    /// Какие обои стоят: номер в `WALLS`, 0: обои Windows.
    pub(super) fn wall_at(&self) -> usize {
        WALLS.iter().position(|w| self.pref("wall")["id"] == w.0).unwrap_or(0)
    }

    /// Что внизу экрана: номер в `BARS`.
    pub(super) fn bar_at(&self) -> usize {
        BARS.iter().position(|b| *b == self.bar_mode()).unwrap_or(0)
    }

    pub(super) fn wall_cards(&mut self, p: &mut Paint, a: R) {
        let tone = Isle::chosen(&self.whole("wall"), "tone", ALL, 0);
        let (at, one) = (self.wall_at(), (a.w - 14.0) / 3.0);
        for n in 0..WALLS.len() {
            let cell = if n == OWN { OWN.div_ceil(3) * 3 } else { n };
            let width = if WALLS[n].0 == "neon-horizon" { one * 2.0 + 7.0 } else { one };
            let b = r(a.x + (one + 7.0) * (cell % 3) as f32, a.y + (CARD + 7.0) * (cell / 3) as f32, width, CARD);
            self.wall_card(p, b, n, tone, n == at);
        }
        // рядом со своими: что это и кнопка
        let b = r(a.x + one + 7.0, a.y + (CARD + 7.0) * OWN.div_ceil(3) as f32, a.w - one - 7.0, CARD);
        self.own_side(p, r(b.x + 9.0, b.y, b.w - 9.0, b.h));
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
        let hue = self.hue.filter(|_| tone == COVER);
        let paint = |c: C| match hue {
            Some(hue) => mix(tinted(c, 4), hue & !255 | c & 255, 0.42),
            _ if day => mix(c, 0xc4def2ff & !255 | c & 255, 0.55),
            _ => tinted(c, tone),
        };
        let pic = p.sketch(("wall", n * ALL + tone + hue.map_or(0, |c| (c >> 8) as usize * 100)), size, |p| {
            p.fill(r(0.0, 0.0, size.0, size.1), 0.0, if day { 0x4682bfff } else { 0x0a0d18ff });
            p.push((0.0, 0.0), (1.0, 1.0), (size.0 / 2.0 - if id == "neon-horizon" { 120.0 } else { 60.0 }, 0.0));
            for (d, c, bold) in art {
                if *bold > 0.0 {
                    p.icon(d, r(0.0, 0.0, 24.0, 24.0), paint(*c), *bold);
                } else {
                    p.figure(d, paint(*c));
                }
            }
            p.pop();
        });
        let own = if id == ID { self.pics.at(p, PIC, 0.0) } else { None };
        let shade = p.sketch(("shade", 0), size, |p| drop(p.fade(r(0.0, CARD - 28.3, size.0, 28.3), 0x00000000, 0x000000aa, 28.3)));
        match own {
            Some(b) => p.photo(&b, a, 14.0, 1.0 + 0.07 * zoom),
            None => pic.iter().for_each(|b| p.crop(b, a, 14.0, 1.0 + 0.07 * zoom)),
        }
        shade.iter().for_each(|b| p.crop(b, a, 14.0, 1.0));
        if ring > 0.0 {
            p.border(a.grow(2.0 * ring), 14.0 + 2.0 * ring, 2.0 * ring, fade(self.look.main, ring));
        }
        say(p, &name, TEXT.size(110).mid(), r(a.x, a.y + CARD - 18.3, a.w, 14.3), INK);
        p.pop();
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
        let Some((v, c, net)) = self.vals.iter().find(|g| g.0 == id).map(|g| (g.1.v, g.1.tone, g.1.net)) else { return };
        self.ui.hit(a, key, Kind::Push);
        let sink = self.ui.sink(key, 0.95);
        let k = self.ui.tw(key, 0, on as u8 as f32, 0.25, EASE);
        let over = self.ui.over == Some(key);
        let ink = self.ui.lit(key, 1, on || over);
        let grown = self.ui.tw(key, 2, if on { 1.06 } else { 1.0 }, 0.45, OUT);
        let part = self.ui.dial(key, 3, v, 0.7, OUT) / 100.0;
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
        if let Some([_, up]) = net {
            let up = self.ui.dial(key, 4, rush(up), 0.7, OUT) / 100.0;
            home::halves(p, at, SIDE, (part, c), up, 3.4);
        } else {
            p.arc(at, 15.5 * SIDE, 1.0, FILL, 3.4 * SIDE);
            p.arc(at, 15.5 * SIDE, part.clamp(0.0, 1.0), c, 3.4 * SIDE);
        }
        let s = TEXT.size(110).bold().num().show();
        p.text(&net.map_or_else(|| format!("{v}{unit}"), |n| quick(n[0])), S { align: Align::Mid, ..s }, r(at.0 - 20.0, at.1 - 10.0 - draw::lift(s), 40.0, 20.0), ink);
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
    fn neon_registration_and_legacy_ids() {
        let ids = WALLS.map(|w| w.0);
        assert_eq!(&ids[..9], &["none", "peaks", "forest", "city", "stars", "waves", "aurora", "deep", "rain"]);
        assert_eq!(ids[OWN], "own");
        for (n, id) in ids.into_iter().enumerate() {
            let (i, _) = isle(json!({"wall": {"id": id, "tone": 3, "calm": true}}));
            assert_eq!(i.wall_at(), n);
        }
        let (mut i, log) = isle(json!({"wall": {"id": "city", "tone": 3, "calm": true}}));
        let n = ids.iter().position(|id| *id == "neon-horizon").unwrap();
        let said = tap(&mut i, &log, "wall", n);
        assert_eq!(i.whole("wall")["id"], "neon-horizon");
        assert!(said.iter().any(|m| m["t"] == "wall" && m["id"] == "neon-horizon" && m["tone"] == 3 && m["calm"] == true), "{said:?}");
        assert!(wall_color(&i.whole("wall"), 0, None).is_some());
        tap(&mut i, &log, "wall", 0);
        assert_eq!(i.whole("wall")["id"], "none");
    }

    #[test]
    fn hues() {
        // те же числа, что у фильтров браузера
        let far = |a: C, b: C| (0..4).map(|n| ((a >> (n * 8) & 255) as i32 - (b >> (n * 8) & 255) as i32).abs()).max().unwrap();
        assert_eq!(tinted(0x26396fff, 0), 0x26396fff);
        assert!(far(tinted(0x808080ff, 3), 0x808080ff) <= 1, "серый не меняется");
        assert_eq!((tinted(0x0000ff80, 4), tinted(0xffb25acc, 3)), (0x10102f80, 0xffb25acc), "огни всегда тёплые");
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
    fn sings() {
        let (mut i, log) = isle(json!({"wall": {"id": "waves", "tone": COVER}, "look": {"acc": AUTO}}));
        let said = |log: &Log| std::mem::take(&mut *log.lock().unwrap()).into_iter().filter(|v| v["t"] == "sing").collect::<Vec<_>>();
        let song = |on: bool| json!({"t": "media", "title": "Проба", "artist": "Проба", "playing": on, "pos": 1.0, "dur": 100.0, "at": 0});
        i.heard(&song(true));
        assert_eq!(said(&log), [json!({"t": "sing", "play": true, "hue": 0})]);
        i.heard(&song(true));
        assert!(said(&log).is_empty(), "одно и то же не повторяем");
        // пришла обложка: обоям её цвет, а от них он достаётся и кнопкам островка
        let before = i.paints().acc;
        i.wall_dress(0xd23a2cff);
        assert_eq!(said(&log), [json!({"t": "sing", "play": true, "hue": 0xd23a2cffu32})]);
        assert_ne!(i.paints().acc, before);
        i.heard(&song(false));
        assert_eq!(said(&log)[0]["play"], false);
        i.heard(&song(true));
        said(&log);
        // выключили «Под музыку», «Тихо» или сами обои: слушать незачем
        for (name, back) in [("beat", "beat"), ("calm", "calm")] {
            tap(&mut i, &log, name, 0);
            assert!(!i.sung.0, "{name}");
            tap(&mut i, &log, back, 1);
            assert!(i.sung.0, "{name}");
        }
        tap(&mut i, &log, "wall", 0);
        assert!(!i.sung.0 && i.whole("wall")["id"] == "none");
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
    fn contrast_markers_preference_is_optional_and_reversible() {
        let (mut i, log) = isle(json!({"bar": "dock", "dock": {"size": 2, "grow": 0}}));
        assert_ne!(i.whole("dock")["contrast-marks"], true);
        let said = tap(&mut i, &log, "contrast-marks", 0);
        assert!(said.iter().any(|m| m["t"] == "keep" && m["dock"]["contrast-marks"] == true), "{said:?}");
        assert_eq!(i.whole("dock")["contrast-marks"], true);
        assert_eq!(i.whole("dock")["size"], 2);
        assert_eq!(i.whole("dock")["grow"], 0);
        let saved = i.whole("dock");
        let (mut restored, log) = isle(json!({"bar": "dock", "dock": saved}));
        assert_eq!(restored.whole("dock")["contrast-marks"], true);
        let said = tap(&mut restored, &log, "contrast-marks", 0);
        assert!(said.iter().any(|m| m["t"] == "keep" && m["dock"]["contrast-marks"] == false), "{said:?}");
        assert_eq!(restored.whole("dock")["contrast-marks"], false);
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
