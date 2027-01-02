//! Островок: что показывать, какого размера, куда попало нажатие. Как это выглядит, лежит в `draw.rs`,
//! общие кнопки в `ui.rs`, а каждая вкладка и плашка в своём файле.
#![allow(dead_code)]
use crate::bar::when::Moment;
use crate::days;
use crate::lang::L;
use crate::paint::{mix, Glide, Paint, C};
use crate::wall::sun::{self, ALL, COVER, DAY};
use crate::tint::{self, Tint};
use anim::*;
use pet::Pet;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::HWND;

mod after;
mod cells;
pub mod anim;
mod chart;
mod clip;
mod code;
mod cover;
mod draw;
mod expanded;
mod events;
#[cfg(test)]
mod film;
mod focus;
mod jot;
mod knobs;
mod frost;
mod games;
mod hours;
mod history;
mod mods;
mod meet;
mod mixer;
mod gear;
mod home;
mod stopwatch;
mod launch;
mod looks;
mod loud;
mod options;
mod own;
pub mod pet;
mod pops;
mod rest;
pub mod roam;
mod shelf;
mod shot;
mod sky;
mod strain;
pub mod style;
mod tune;
mod words;
mod ui;
pub mod wid;
mod window;
mod yard;
pub use cover::{square, Cover};
use ui::{Carry, Key, Kind, Part, Ui};
#[cfg(debug_assertions)]
pub use window::serve;
pub use window::{art, pics, share, tell, Host};

/// Сколько верим прогнозу погоды, мс.
pub const SKY_STALE: f64 = sky::STALE;

/// Отступ от верха экрана.
pub const TOP: f32 = 8.0;
/// Сцена: островок в ней висит посередине верхнего края. Самому высокому, «Обзору» со всеми рядами, под ним ещё нужно место на тень.
const STAGE: (f32, f32) = (480.0, 360.0);

const INK: C = 0xf5f5f7ff;
const DIM: C = 0x98989fff;
const FILL: C = 0xffffff1c;
const AMBER: C = 0xffa630ff;
const GOOD: C = 0x3ddc75ff;
const WARN: C = 0xff5d55ff;

/// Место на экране: середина островка и верх экрана в пикселях, масштаб вместе с размером из настроек.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub scale: f32,
    /// На экране игра.
    pub covered: bool,
}

/// Вид из настроек.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    bg: C,
    /// Цвет переключателей и цвет полки: по умолчанию зелёный и синий, иначе один выбранный.
    main: C,
    shelf: C,
    /// Во сколько раз углы острее обычных.
    round: f32,
    /// Прирос к верхнему краю экрана, как вырез у ноутбука.
    notch: bool,
    light: C,
    /// Характер пружины: жёсткость и трение, когда растёт и когда сжимается.
    moves: [(f32, f32); 2],
}

/// Цвета островка и кнопок, между которыми выбирают в настройках. Первый цвет кнопок значит «как есть».
const BG: [C; 6] = [0x000000ff, 0x18191eff, 0x0c1533ff, 0x20112fff, 0x0a2019ff, 0x0b0b0fbd];
const ACC: [C; 6] = [GOOD, 0x5b9dffff, 0xa98bffff, 0xff7eb6ff, 0xffa04dff, 0x3fcfc0ff];

/// Стекло в `BG`.
const GLASS: usize = 5;

/// Выбран цвет от обоев: в обоих списках он идёт за готовыми.
const AUTO: usize = 6;

impl Look {
    fn read(v: &Value, tint: Tint) -> Look {
        const LIGHT: [C; 3] = [0xffffff00, 0xffffff12, 0xffffff26];
        const MOVES: [[(f32, f32); 2]; 3] = [[(230.0, 30.0), (330.0, 36.0)], [(260.0, 23.0), (330.0, 31.0)], [(300.0, 17.0), (330.0, 24.0)]];
        let n = |k: &str, d: usize| v[k].as_u64().map_or(d, |n| n as usize);
        let acc = Some(n("acc", 0)).filter(|n| *n > 0).and_then(|n| if n == AUTO { Some(&tint.acc) } else { ACC.get(n) }).copied();
        Look {
            bg: if n("bg", 0) == AUTO { tint.deep } else { BG.get(n("bg", 0)).copied().unwrap_or(BG[0]) },
            main: acc.unwrap_or(GOOD),
            shelf: acc.unwrap_or(0x6ea8ffff),
            round: if n("round", 0) == 1 { 0.58 } else { 1.0 },
            notch: n("form", 0) == 1,
            light: LIGHT.get(n("light", 1)).copied().unwrap_or(LIGHT[1]),
            moves: MOVES.get(n("move", 1)).copied().unwrap_or(MOVES[1]),
        }
    }
}

/// Что сейчас на островке: покой, наведение, раскрытая вкладка или плашка.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Scene {
    Idle,
    Peek,
    Track,
    Open,
    Drop,
    Note,
    Vol,
    Bright,
    Power,
    Device,
    Update,
    Done,
    /// Живые события.
    Live,
    /// Карточка после игры.
    Game,
    /// Снимок экрана.
    Shot,
    /// Скоро дождь.
    Soon,
}
use Scene::*;
const SCENES: [Scene; 16] = [Idle, Peek, Track, Open, Drop, Note, Vol, Bright, Power, Device, Update, Done, Live, Game, Shot, Soon];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Start,
    Home,
    Music,
    Timer,
    Shelf,
    Notes,
    Settings,
    Look,
    Pet,
    Wall,
    Dock,
    Alerts,
    Rings,
    Report,
    Sky,
    Games,
    Mods,
    Hours,
    Focus,
    Clip,
    Jot,
    /// Громкость программ.
    Loud,
    /// QR-код ссылки.
    Code,
    /// Знакомство: без шапки и не из настроек.
    Meet,
    /// Слова песни.
    Words,
    /// Темы.
    Sets,
    Wid,
    History,
    Stopwatch,
}
const TABS: [Tab; 29] = [Tab::Start, Tab::Home, Tab::Music, Tab::Timer, Tab::Shelf, Tab::Notes, Tab::Settings, Tab::Look, Tab::Pet, Tab::Wall, Tab::Dock, Tab::Alerts, Tab::Rings, Tab::Report, Tab::Sky, Tab::Games, Tab::Mods, Tab::Hours, Tab::Focus, Tab::Clip, Tab::Jot, Tab::Loud, Tab::Code, Tab::Meet, Tab::Words, Tab::Sets, Tab::Wid, Tab::History, Tab::Stopwatch];

impl Tab {
    /// Открывается из настроек: в шапке горят они.
    fn inner(self) -> bool {
        self as usize > Tab::Settings as usize && self != Tab::Meet
    }

    fn name(self) -> &'static str {
        self.both().t()
    }

    fn both(self) -> L {
        match self {
            Tab::Start => L("Пуск", "Start"),
            Tab::Home => L("Обзор", "Overview"),
            Tab::Music => L("Музыка", "Music"),
            Tab::Timer => L("Таймер", "Timer"),
            Tab::Shelf => L("Полка", "Shelf"),
            Tab::Notes => L("Уведомления", "Notifications"),
            Tab::Settings => L("Настройки", "Settings"),
            Tab::Look => L("Вид", "Look"),
            Tab::Pet => L("Питомец", "Pet"),
            Tab::Wall => L("Обои", "Wallpaper"),
            Tab::Dock => L("Панель внизу", "Bottom bar"),
            Tab::Alerts => L("Уведомления и события", "Notifications and events"),
            Tab::Rings => L("Кружки", "Rings"),
            Tab::Report => L("Обновления и отчёты", "Updates and reports"),
            Tab::Sky => L("Погода", "Weather"),
            Tab::Games => L("История игр", "Game history"),
            Tab::Mods => L("Модули", "Modules"),
            Tab::Hours => L("Экранное время", "Screen time"),
            Tab::Focus => L("Фокус", "Focus"),
            Tab::Clip => L("Буфер обмена", "Clipboard"),
            Tab::Jot => L("Заметки", "Notes"),
            Tab::Loud => L("Громкость", "Volume"),
            Tab::Code => L("QR-код", "QR code"),
            Tab::Meet => L("Знакомство", "Introduction"),
            Tab::Words => L("Слова песни", "Lyrics"),
            Tab::Sets => L("Темы", "Themes"),
            Tab::Wid => L("Виджеты", "Widgets"),
            Tab::History => L("История", "History"),
            Tab::Stopwatch => L("Секундомер", "Stopwatch"),
        }
    }
}

/// Вкладка: приезжает сбоку из размытия, прошлая уезжает в другую сторону.
struct Page {
    on: bool,
    since: f64,
    seen: Tw,
    soft: Tw,
    by: Tw,
}

impl Page {
    fn new(on: bool) -> Page {
        Page { on, since: -9.0, seen: Tw::at(on as u8 as f32), soft: Tw::at(if on { 0.0 } else { 4.0 }), by: Tw::at(if on { 0.0 } else { 14.0 }) }
    }

    /// `side`: с какой стороны от открытой вкладки стоит эта, -14 или 14.
    fn show(&mut self, now: f64, on: bool, side: f32, still: bool) {
        if self.on == on {
            if !on && !self.busy(now) {
                self.by = Tw::at(side);
            }
            return;
        }
        self.on = on;
        if on {
            self.since = now;
        }
        if still {
            *self = Page::new(on);
        } else if on {
            self.seen.go(now, 1.0, 0.28, 0.05, EASE);
            self.soft.go(now, 0.0, 0.3, 0.0, EASE);
            self.by.go(now, 0.0, 0.45, 0.0, OUT);
        } else {
            self.seen.go(now, 0.0, 0.12, 0.0, EASE);
            self.soft.go(now, 4.0, 0.2, 0.0, EASE);
            self.by.go(now, side, 0.2, 0.0, EASE);
        }
    }

    fn busy(&self, now: f64) -> bool {
        [&self.seen, &self.soft, &self.by].iter().any(|t| t.busy(now)) || self.on && now < self.since + 1.1
    }
}

/// Содержимое одного размера: проявляется из размытия и уходит в него.
struct View {
    on: bool,
    /// Когда появился: от этого идут его внутренние движения.
    since: f64,
    seen: Tw,
    soft: Tw,
    size: Tw,
}

impl View {
    fn new(on: bool) -> View {
        View { on, since: -9.0, seen: Tw::at(on as u8 as f32), soft: Tw::at(if on { 0.0 } else { 8.0 }), size: Tw::at(if on { 1.0 } else { 0.9 }) }
    }

    fn show(&mut self, now: f64, on: bool, still: bool) {
        if self.on == on {
            return;
        }
        let new = View::new(on);
        self.on = on;
        if still {
            return (self.seen, self.soft, self.size) = (new.seen, new.soft, new.size);
        }
        if on {
            self.since = now;
            self.seen.go(now, 1.0, 0.3, 0.07, EASE);
            self.soft.go(now, 0.0, 0.36, 0.05, EASE);
            self.size.go(now, 1.0, 0.5, 0.03, OUT);
        } else {
            self.seen.go(now, 0.0, 0.14, 0.0, EASE);
            self.soft.go(now, 8.0, 0.18, 0.0, EASE);
            self.size.go(now, 0.9, 0.22, 0.0, EASE);
        }
    }

    fn busy(&self, now: f64) -> bool {
        [&self.seen, &self.soft, &self.size].iter().any(|t| t.busy(now)) || self.on && now < self.since + 1.05
    }
}

/// Надпись из цифр, которые прокручиваются по одной.
#[derive(Default)]
struct Roll {
    text: String,
    /// С конца: какая буква была раньше и когда сменилась.
    cells: Vec<(char, Option<char>, f64)>,
    /// Число уменьшили: новые цифры приходят сверху.
    back: bool,
}

/// Сколько прокручивается цифра.
const TURN: f64 = 0.38;

impl Roll {
    /// `slow`: сменить на глазах.
    fn set(&mut self, now: f64, text: &str, slow: bool) {
        if self.text == text {
            return;
        }
        self.text = text.into();
        let was = std::mem::take(&mut self.cells);
        for (n, c) in text.chars().rev().enumerate() {
            let old = was.len().checked_sub(n + 1).map(|i| was[i]);
            self.cells.push(match old {
                Some(o) if o.0 == c => o,
                Some(o) if slow => (c, Some(o.0), now),
                _ => (c, None, now - TURN),
            });
        }
        self.cells.reverse();
    }

    fn busy(&self, now: f64) -> bool {
        self.cells.iter().any(|c| c.1.is_some() && now < c.2 + TURN)
    }
}

/// Показание, которое может стоять в кольце.
#[derive(Clone, PartialEq, Debug)]
struct Gauge {
    v: f32,
    tone: C,
    /// Сеть: загрузка и отдача, МБ/с.
    net: Option<[f32; 2]>,
}

/// Отдача в кружке сети.
const UPWARD: C = 0xff9d7aff;

/// Скорость как доля кружка, в процентах. Шкала не прямая: 0,1 МБ/с это четверть, 1 половина, 100 весь кружок.
/// На прямой всё, кроме самых больших загрузок, было бы точкой у начала.
fn rush(mb: f32) -> f32 {
    ((mb.max(0.01) * 100.0).log10() * 25.0).min(100.0)
}

/// «0,3», «12»: МБ/с.
fn quick(mb: f32) -> String {
    if mb < 0.05 {
        "0".into()
    } else if mb < 9.95 {
        format!("{mb:.1}").replace('.', t!(",", "."))
    } else {
        format!("{mb:.0}")
    }
}

/// Имена показаний в том порядке, в каком их предлагают настройки.
const GAUGES: [&str; 12] = ["cpu", "ram", "temp", "gpu", "fan", "vram", "disk", "net", "mouse", "keys", "phones", "batt"];

fn tone(id: &str, v: f32) -> C {
    let full = |c| if v >= 90.0 { WARN } else { c };
    match id {
        "cpu" => 0x5cc8ffff,
        "ram" => 0xb69cffff,
        "temp" => if v >= 83.0 { WARN } else if v >= 70.0 { AMBER } else { 0x4fd8c4ff },
        "gpu" => 0xff8fc7ff,
        "fan" => 0x8fd3ffff,
        "vram" => full(0xffd166ff),
        "disk" => full(0xc3c7d1ff),
        "net" => 0x8f9bffff,
        "mouse" | "keys" | "phones" => if v <= 15.0 { WARN } else if v < 30.0 { AMBER } else { GOOD },
        _ => GOOD,
    }
}

/// Идущий таймер. Время по часам Windows: сон и перезапуск его не сбивают.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Timer {
    total: f64,
    end: f64,
    paused: Option<f64>,
    /// Обычный он или это круг «Фокуса». Место на островке одно, поэтому и таймер один.
    lap: focus::Lap,
}

impl Timer {
    /// На `total` миллисекунд с этой минуты.
    fn new(total: f64, lap: focus::Lap) -> Timer {
        Timer { total, end: unix() + total, paused: None, lap }
    }
    fn read(v: &Value) -> Option<Timer> {
        Some(Timer { total: v["total"].as_f64().filter(|t| *t > 0.0)?, end: v["end"].as_f64()?, paused: v["paused"].as_f64(), lap: focus::Lap::read(&v["lap"]) })
    }
    /// Сколько миллисекунд осталось.
    fn left(&self, unix: f64) -> f64 {
        self.paused.unwrap_or(self.end - unix)
    }
}

fn unix() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// 5:00, 1:05:00
fn span(s: u64) -> String {
    match s {
        3600.. => format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60),
        _ => format!("{}:{:02}", s / 60, s % 60),
    }
}

/// Дела на потом: номер, когда.
#[derive(Clone, Copy, PartialEq)]
enum Due {
    Clock,
    Timer,
    Stopwatch,
    Blink,
    Nap,
    /// Посмотреть снова прямо.
    Look,
    /// Перестать улыбаться.
    Joy,
    /// После паузы музыка ещё полминуты на виду.
    Calm,
    Party,
    /// Плашке пора уйти.
    Pop,
    /// Курсор ушёл: свернуть раскрытый островок.
    Leave,
    /// Колесо остановилось.
    Wheel,
    /// Полку открыли броском, а курсор мог уже уйти.
    Forget,
    /// Игра идёт давно: отдать ей видеопамять.
    Fold,
    /// Своё дело вкладки: придёт в её `…_due` с этим номером.
    Own(Part, u8),
}

/// Что держат мышью: место кнопки, она сама и откуда потянули.
#[derive(Clone, Copy)]
struct Grab {
    a: crate::paint::R,
    key: Key,
    kind: Kind,
    from: (f32, f32),
    moved: bool,
}

struct Press {
    x: f32,
    y: f32,
    pet: bool,
    moved: bool,
}

pub struct Isle {
    h: HWND,
    spot: Spot,
    stage: (f32, f32),
    room: (f32, f32),
    act: Box<dyn Fn(Value) + Send>,
    /// В Windows выключены анимации.
    still: bool,
    born: Instant,
    now: f64,
    last: f64,
    p: Option<Paint>,
    live: bool,
    /// Сколько обновлений экрана держать кадр, когда движутся одни цифры.
    easy: u32,
    /// То же, когда питомец моргает и косится сам по себе.
    eyes: u32,
    /// То же, когда движение идёт долго.
    calm: u32,
    shown: bool,
    solid: bool,
    due: Vec<(Due, f64)>,

    look: Look,
    /// Краски от картинки рабочего стола и откуда к новым цветам переходим.
    tint: Tint,
    dye: (Look, Look, Tw),
    /// Насколько островок прирос к краю экрана: 0 капсула, 1 вырез.
    edge: Tw,
    /// Размытый фон под прозрачным островком.
    frost: Option<frost::Frost>,
    /// Стекла не будет: старая Windows или прозрачность выключена.
    clear: bool,
    w: Spring,
    tall: Spring,
    round: Spring,
    sat: Spring,
    force: (f32, f32),
    scene: Scene,
    tab: Tab,
    /// Откуда зашли на страницу из настроек: туда ведёт «назад».
    from: Tab,
    /// Вся дорога сюда, последней стоит `from`.
    trail: Vec<Tab>,
    /// Раскрыт на вкладке `tab`.
    open: bool,
    /// Плашка поверх всего остального.
    pop: Option<Scene>,
    /// К островку несут файл; файл прямо над ним.
    near: bool,
    over: bool,
    views: [View; SCENES.len()],
    pages: [Page; TABS.len()],
    ui: Ui,
    pics: ui::Pics,
    grab: Option<Grab>,
    /// Цветной свет слева за содержимым.
    glow: (C, Tw),
    /// Просим ли показания датчиков и нужна ли среди них видеокарта.
    sensing: (bool, bool),
    /// Все настройки из `island.json`.
    keep: Map<String, Value>,
    /// Без размытия и мягких теней: компьютеру тяжело.
    lite: bool,
    strain: strain::Strain,
    hover: bool,
    press: Tw,
    down: Option<Press>,
    /// Свет под курсором и где он: от середины островка и от его верха.
    lit: Tw,
    /// Видна ли сама капсула, см. `rest.rs`.
    veil: Tw,
    mouse: (f32, f32),

    clock: Roll,
    left: Roll,
    date: String,
    /// Сегодня праздник.
    feast: Option<&'static str>,
    vals: Vec<(&'static str, Gauge)>,
    /// Какие вещи сейчас на зарядке и как называется каждая.
    charging: Vec<&'static str>,
    names: HashMap<&'static str, String>,
    rings: Option<Vec<String>>,
    sys: Value,
    ring: (Tw, C),
    timer: Option<Timer>,
    hand: Tw,

    media: bool,
    playing: bool,
    alive: bool,
    cover: Option<Cover>,
    /// Цвет последней обложки и что про музыку уже сказано живым обоям.
    hue: Option<C>,
    sung: (bool, Option<C>),
    bars: [f32; 4],
    peak: f32,
    hearing: bool,

    pops: pops::Pops,
    tune: tune::Tune,
    house: home::House,
    stopwatch: stopwatch::Stopwatch,
    loud: loud::Loud,
    launch: launch::Launch,
    shelf: shelf::Shelf,
    opts: options::Options,
    history: history::History,
    own: own::Own,
    knobs: knobs::Knobs,
    yard: yard::Yard,
    sky: sky::Sky,
    games: games::Games,
    hours: hours::Hours,
    mods: mods::Mods,
    events: events::Events,
    focus: focus::Focus,
    clip: clip::Clip,
    jot: jot::Jot,
    meet: meet::Meet,
    mixer: mixer::Mixer,
    code: code::Sheet,
    words: words::Words,
    looks: looks::Looks,
    wids: wid::Wids,
    shot: shot::Card,

    pet: Pet,
    pet_on: bool,
    /// Питомец гуляет по рабочему столу: в покое и при наведении места на островке ему не нужно.
    out: bool,
    love: Map<String, Value>,
    stroked: (f32, f64),
    played: f64,
    tapped: f64,
    luck: u32,
    #[cfg(any(debug_assertions, test))]
    fixed: Option<Moment>,
    #[cfg(debug_assertions)]
    paces: Vec<f32>,
    #[cfg(debug_assertions)]
    back: Option<C>,
}

impl Isle {
    fn new(h: HWND, spot: Spot, keep: &Map<String, Value>, act: Box<dyn Fn(Value) + Send>, still: bool) -> Isle {
        let mut me = Isle {
            h, spot, stage: STAGE, room: expanded::room(h, spot), act, still, born: Instant::now(), now: 0.0, last: 0.0, p: None, live: true, easy: 1, eyes: 1, calm: 1, shown: false, solid: false, due: Vec::new(),
            look: Look::read(&Value::Null, tint::GRAY), tint: tint::GRAY, dye: (Look::read(&Value::Null, tint::GRAY), Look::read(&Value::Null, tint::GRAY), Tw::at(1.0)), edge: Tw::at(0.0), frost: None, clear: !frost::allowed(), w: Spring::at(140.0), tall: Spring::at(34.0), round: Spring::at(17.0), sat: Spring::at(0.0), force: (260.0, 23.0),
            scene: Idle, tab: Tab::Home, from: Tab::Settings, trail: Vec::new(), open: false, pop: None, near: false, over: false, views: SCENES.map(|s| View::new(s == Idle)), pages: TABS.map(|t| Page::new(t == Tab::Home)),
            ui: Ui::default(), pics: Default::default(), grab: None, glow: (0, Tw::at(0.0)), sensing: (false, false), keep: keep.clone(), lite: false, strain: Default::default(), hover: false, press: Tw::at(1.0), down: None, lit: Tw::at(0.0), veil: Tw::at(1.0), mouse: (0.0, 0.0),
            clock: Roll::default(), left: Roll::default(), date: String::new(), feast: None, vals: Vec::new(), charging: Vec::new(), names: HashMap::new(), rings: None, sys: Value::Null, ring: (Tw::at(0.0), GOOD), timer: None, hand: Tw::at(100.0),
            media: false, playing: false, alive: false, cover: None, hue: None, sung: (false, None), bars: [0.2; 4], peak: 1.0, hearing: false,
            pops: Default::default(), tune: Default::default(), house: Default::default(), stopwatch: Default::default(), loud: Default::default(), launch: Default::default(), shelf: Default::default(), opts: Default::default(), history: Default::default(), own: Default::default(), knobs: Default::default(), yard: Default::default(), events: Default::default(), sky: Default::default(), games: Default::default(), hours: Default::default(), mods: Default::default(), focus: Default::default(), clip: Default::default(), jot: Default::default(), meet: Default::default(), mixer: Default::default(), code: Default::default(), words: Default::default(), looks: Default::default(), wids: Default::default(), shot: Default::default(),
            pet: Pet::new("cloud", "none"), pet_on: true, out: false, love: Map::new(), stroked: (0.0, 0.0), played: -9.0, tapped: -9.0, luck: 0x9e3779b9 ^ std::process::id(),
            #[cfg(any(debug_assertions, test))]
            fixed: None,
            #[cfg(debug_assertions)]
            paces: Vec::new(),
            #[cfg(debug_assertions)]
            back: None,
        };
        me.ui.still = still;
        keep.iter().for_each(|(k, v)| me.kept(k, v));
        me.tick();
        me.wake();
        me.go();
        // сразу на месте, без выезда из случайного размера
        (me.w, me.tall, me.round, me.sat) = (Spring::at(me.w.to), Spring::at(me.tall.to), Spring::at(me.round.to), Spring::at(me.sat.to));
        me.veil = Tw::at(me.veil.b);
        me
    }

    /// Случайное число от 0 до 1.
    fn luck(&mut self) -> f32 {
        lucky(&mut self.luck)
    }

    fn time(&self) -> Moment {
        #[cfg(any(debug_assertions, test))]
        if let Some(t) = self.fixed {
            return t;
        }
        Moment::now()
    }

    fn later(&mut self, what: Due, after: f64) {
        self.never(what);
        self.due.push((what, self.now + after));
    }

    fn never(&mut self, what: Due) {
        self.due.retain(|d| d.0 != what);
    }

    /// Дела, которым пришло время.
    fn overdue(&mut self) {
        while let Some(n) = self.due.iter().position(|d| d.1 <= self.now) {
            let what = self.due.swap_remove(n).0;
            match what {
                Due::Clock => self.tick(),
                Due::Timer => self.count(),
                Due::Stopwatch => self.stopwatch_due(),
                Due::Blink => self.blink(),
                Due::Pop if self.hover && matches!(self.pop, Some(Note | Game | Soon)) => self.popup(self.pop.unwrap_or(Note), 1.2),
                Due::Pop if self.hover && self.pop == Some(Live) => self.popup(Live, 0.6),
                Due::Pop if self.pop == Some(Shot) && self.shot_stays() => self.popup(Shot, 1.2),
                // карточка ждёт человека неподвижно, кадр ради проверки не нужен
                Due::Pop => match self.focus_waits().or_else(|| self.jot_waits()) {
                    Some(n) => {
                        self.later(Due::Pop, n);
                        continue;
                    }
                    None => self.unpop(),
                },
                Due::Leave | Due::Forget if self.hover => {}
                Due::Leave if self.launch_stays() || self.sky_stays() || self.jot_stays() || self.knobs_stay() || self.meet_stays() => {}
                Due::Leave | Due::Forget => self.shut(),
                Due::Wheel => self.wheel_over(),
                // звонок таймера ничего не рисует, кадр ради него не нужен
                Due::Own(Part::Home, n) => {
                    self.home_due(n);
                    continue;
                }
                Due::Own(part, n) => match part {
                    Part::Pops => self.pops_due(n),
                    Part::Tune => self.tune_due(n),
                    Part::Launch => self.launch_due(n),
                    Part::Shelf => self.shelf_due(n),
                    Part::Options => self.options_due(n),
                    Part::Meet => self.meet_due(n),
                    Part::Yard => self.yard_due(n),
                    Part::Sky => self.sky_due(n),
                    Part::Games => self.games_due(n),
                    Part::Hours => self.hours_due(n),
                    Part::Events => self.events_due(n),
                    Part::Focus => self.focus_due(n),
                    Part::Clip => self.clip_due(n),
                    Part::Jot => self.jot_due(n),
                    Part::Shot => self.shot_due(n),
                    Part::Words => self.words_due(n),
                    Part::Home | Part::Nav | Part::Loud | Part::Mods | Part::Code | Part::Wid | Part::History => {}
                },
                Due::Nap if self.hover || self.hearing || self.hushed() => self.wake(),
                Due::Nap => {
                    self.pet.sleep(self.now, true);
                    self.pet.look(self.now, 0.0, 0.0);
                    self.never(Due::Blink);
                }
                Due::Look => self.pet.look(self.now, 0.0, 0.0),
                Due::Joy => {}
                Due::Fold => {
                    self.fold();
                    continue;
                }
                Due::Calm => {
                    self.alive = false;
                    self.go();
                }
                Due::Party => {
                    self.hop(13.0, 1.8);
                    let (now, luck) = (self.now, &mut self.luck);
                    self.pet.stars(now, 8, &mut || lucky(luck));
                }
            }
            self.live = true;
        }
    }

    // ---------- что показывать ----------

    /// Приводит сцену, размер и место питомца в соответствие с тем, что происходит.
    fn go(&mut self) {
        let (now, still) = (self.now, self.still);
        let (timing, music) = (self.timer.is_some(), self.music_on());
        if self.tab == Tab::Music && !self.media || self.tab == Tab::Focus && !self.focus_on() || self.tab == Tab::Clip && !self.clip_on() || self.tab == Tab::Jot && !self.jot_on() {
            self.tab = Tab::Home;
        }
        let was = self.scene;
        self.scene = match self.pop {
            _ if self.near && !(self.open && self.tab == Tab::Shelf) => Drop,
            Some(s) => s,
            None if self.open => Open,
            None if self.hover && music => Track,
            None if self.hover => Peek,
            None => Idle,
        };
        let pet = self.pet_in() as u8 as f32;
        let (w, h, round) = match self.scene {
            Idle if self.rest_size().is_some() => self.rest_size().unwrap_or_default(),
            Idle if timing => (176.0 + 18.0 * pet, 34.0, 17.0),
            Idle if music => match self.words_wide() {
                Some(line) => (90.0 + self.clock_wide() + 29.0 * pet + line, 34.0, 17.0),
                None => (152.0 + 18.0 * pet, 34.0, 17.0),
            },
            Idle => (124.0 + 16.0 * pet, 34.0, 17.0),
            Peek => (self.peek_wide(), 40.0, 20.0),
            Track => (364.0, 56.0, 28.0),
            Open => (self.open_width(), 50.0 + self.page_tall(), 30.0),
            Drop if self.over => (356.0, 92.0, 32.0),
            Drop => (340.0, 84.0, 30.0),
            Note => (380.0, 74.0, 28.0),
            Vol | Bright => (260.0, 40.0, 20.0),
            Power => (270.0, 40.0, 20.0),
            Device => (320.0, 64.0, 30.0),
            Update => (392.0, 72.0, 30.0),
            Done => self.jot_size().or_else(|| self.focus_size()).unwrap_or_else(|| self.timer_done_size()),
            Live => self.events_size(),
            Game => (self.after_wide(), 82.0, 32.0),
            Shot => self.shot_size(),
            Soon => (self.rain_wide(), 68.0, 30.0),
        };
        let w = self.rest_wide(w);
        for (n, v) in self.views.iter_mut().enumerate() {
            v.show(now, n == self.scene as usize, still);
        }
        let at = self.tab as usize;
        for (n, v) in self.pages.iter_mut().enumerate() {
            v.show(now, n == at, if n < at { -14.0 } else { 14.0 }, still);
        }
        self.rest_veil();
        let out = if self.events_sat() && !self.rest_hidden() { 100.0 } else { 0.0 };
        let open = (was == Open) != (self.scene == Open);
        if open || (self.w.to, self.tall.to, self.sat.to) != (w, h, out) {
            if (self.w.to, self.tall.to) != (w, h) {
                self.force = self.look.moves[(w * h <= self.w.to * self.tall.to) as usize];
            }
            (self.w.to, self.tall.to, self.round.to, self.sat.to) = (w, h, round, out);
            if still {
                (self.w, self.tall, self.round, self.sat) = (Spring::at(w), Spring::at(h), Spring::at(round), Spring::at(out));
            }
            self.tell_size();
        }
        let glow = match self.scene {
            Note => Some(0xffffff14),
            Update => Some(0x6ea8ff30),
            Device => Some(self.device_glow()),
            Drop => Some(if self.over { 0x6ea8ff40 } else { 0x6ea8ff1c }),
            Power => Some(if self.sys["ac"] == true { 0x3ddc7530 } else { 0xff5d5530 }),
            Done => Some(self.focus_glow().unwrap_or(0xffa63038)),
            Live => Some(self.events_glow()),
            Game => Some(0xa98bff34),
            Shot => self.shot_glow(),
            Soon => Some(0x6fb7ff34),
            Track => self.tune_glow(),
            Open if self.tab == Tab::Music || self.tab == Tab::Words && self.words_head() => self.tune_glow(),
            _ => None,
        };
        if let Some(c) = glow {
            self.glow.0 = c;
        }
        self.glow.1.go(now, glow.is_some() as u8 as f32, if still { 0.0 } else { 0.6 }, 0.0, EASE);
        let hearing = self.playing && (self.scene == Track || self.scene == Idle && music && matches!(self.resting(), rest::Rest::Full | rest::Rest::Pet) || self.scene == Open && self.tab == Tab::Music);
        if hearing != self.hearing {
            self.hearing = hearing;
            (self.act)(json!({"t": "meter", "on": hearing}));
        }
        if !hearing {
            self.pet.sway = (0.0, 0.0);
        }
        let sensing = self.wants_sense();
        if sensing != self.sensing {
            self.sensing = sensing;
            self.ask(json!({"t": "sense", "on": sensing.0, "video": sensing.1}));
        }
        self.settle();
        self.tune_scene();
        self.launch_scene(self.scene == Open && self.tab == Tab::Start);
        self.sky_scene();
        self.mixer_scene();
        self.knobs_scene();
        self.games_scene();
        self.hours_scene();
        self.notes_scene();
        self.focus_scene();
        self.jot_scene();
        self.shot_scene();
        self.wid_scene();
        self.live = true;
        self.events_scene();
        // последним: от новой строки островок меняет ширину и зовёт `go` ещё раз
        self.words_scene();
        self.stopwatch_scene();
    }

    /// Музыка на виду, и место не занял таймер.
    fn music_on(&self) -> bool {
        self.alive && self.timer.is_none()
    }

    /// Высота открытой вкладки без шапки.
    fn page_tall(&self) -> f32 {
        match self.tab {
            Tab::Start => 232.0,
            Tab::Shelf => match self.shelf_rows().min(2) {
                // под словами ещё и вход в буфер обмена
                0 if self.clip_on() => 142.0,
                0 => 104.0,
                n => n as f32 * 86.0 + 50.0,
            },
            Tab::Home => (if self.loud.bright.is_none() { 128.0 } else { 164.0 }) + self.home_rows() + self.home_foot() + self.home_room_extra(),
            Tab::Sky => self.sky_tall(),
            Tab::Games => self.games_tall(),
            Tab::Hours => self.hours_tall(),
            Tab::Mods => self.mods_tall(),
            Tab::Focus => self.focus_tall(),
            Tab::Clip => self.clip_tall(),
            Tab::Jot => self.jot_tall(),
            Tab::Loud => self.mixer_tall(),
            Tab::Code => self.code_tall(),
            Tab::Words => self.words_tall(),
            Tab::Wid => self.wid_tall(),
            Tab::History => self.history_tall(),
            Tab::Meet => self.meet_tall(),
            Tab::Music => 190.0,
            // на странице было 120: строка со звуком внизу не помещалась
            Tab::Timer => 184.0 + 38.0 * (self.focus_on() as u8 + self.jot_on() as u8) as f32,
            Tab::Stopwatch => 254.0,
            Tab::Notes => self.notes_tall(),
            t if knobs::listed(t) => self.knobs_tall(t),
            Tab::Pet => 226.0,
            Tab::Rings => 32.0 + 51.0 * self.vals.len().div_ceil(3) as f32,
            Tab::Settings | Tab::Look | Tab::Wall | Tab::Dock | Tab::Alerts | Tab::Report | Tab::Sets => 0.0,
        }
    }

    /// Сколько места в «Обзоре» занимают строки с зарядом и погодой. Когда есть обе, стоят плотнее: иначе тень не помещается в окно.
    fn home_rows(&self) -> f32 {
        match (self.sky_on(), self.spare_cells().is_empty()) {
            (true, false) => 72.0,
            (false, true) => 0.0,
            _ => 38.0,
        }
    }

    /// Кружки, которые показываем в «Обзоре», до четырёх.
    fn shown_rings(&self) -> Vec<&'static str> {
        let has = |id: &&str| self.vals.iter().any(|g| g.0 == *id);
        match &self.rings {
            None => ["cpu", "ram"].into_iter().chain(self.first_cell()).chain(["batt"]).filter(has).collect(),
            Some(l) => l.iter().filter_map(|id| GAUGES.into_iter().find(|g| g == id)).filter(has).take(4).collect(),
        }
    }

    /// Датчики видеокарты, диск и сеть опрашиваем, только пока они на виду. Второе: нужна ли видеокарта.
    fn wants_sense(&self) -> (bool, bool) {
        let video = |id: &String| ["temp", "gpu", "fan", "vram"].contains(&id.as_str());
        let deep = |id: &String| video(id) || id == "disk" || id == "net";
        let picked = self.rings.as_deref().unwrap_or(&[]);
        let open = self.scene == Open;
        // в покое на виду только первый кружок
        let seen = if open && self.tab == Tab::Home { picked } else { &picked[..picked.len().min(1)] };
        let all = open && self.tab == Tab::Rings;
        (all || seen.iter().any(deep), all || seen.iter().any(video))
    }

    /// Просьба программе.
    fn ask(&self, v: Value) {
        (self.act)(v);
    }

    /// Запомнить настройку: и здесь, и в файле.
    fn store(&mut self, k: &str, v: Value) {
        self.ask(json!({"t": "keeps", "k": k, "v": v}));
        self.keep.insert(k.into(), v);
    }

    /// Настройка, если она записана.
    fn pref(&self, k: &str) -> &Value {
        self.keep.get(k).unwrap_or(&Value::Null)
    }

    /// Настройка «да или нет».
    fn flag(&self, k: &str, usual: bool) -> bool {
        self.pref(k).as_bool().unwrap_or(usual)
    }

    /// Нижняя панель сама настроек не читает: закреплённые программы и вид рассказываем ей.
    fn share(&self) {
        self.ask(json!({"t": "keep", "pins": self.pref("pins"), "look": self.whole("look"), "dock": self.whole("dock"), "tint": self.paints().json(), "pet": {"id": self.pet.id, "wear": self.pet.wear, "walk": self.pet_on && self.flag("pet.walk", false)}, "off": self.gone_tools()}));
    }

    /// Краски от того, что сейчас на столе: от живых обоев или от картинки Windows.
    fn paints(&self) -> Tint {
        let wall = self.whole("wall");
        options::wall_color(&wall, self.sky(), self.hue).map_or(self.tint, Tint::of)
    }

    /// Главный цвет неба, когда обои идут по часам.
    fn sky(&self) -> C {
        let t = self.time();
        let (hour, day) = sun::when(t.month, t.day, t.hour, t.min);
        sun::at(hour, day).1
    }

    /// Вид из настроек вступает в силу. `slow`: цвета перетекают, а не меняются разом.
    fn dress_up(&mut self, slow: bool) {
        let (was, new) = (self.look, Look::read(&self.whole("look"), self.paints()));
        self.live = true;
        self.look = new;
        self.dye = (was, new, Tw::at(1.0));
        if slow && new.bg & 255 < 255 && was.bg & 255 == 255 {
            self.insist();
        }
        if was.notch != new.notch {
            self.edge.go(self.now, new.notch as u8 as f32, if slow && !self.still { 0.6 } else { 0.0 }, 0.0, OUT);
            self.tell_size();
        }
        if slow && !self.still && (was.bg, was.main, was.shelf) != (new.bg, new.main, new.shelf) {
            self.dye.2 = Tw::at(0.0);
            self.dye.2.go(self.now, 1.0, 0.9, 0.0, EASE_BOTH);
            (self.look.bg, self.look.main, self.look.shelf) = (was.bg, was.main, was.shelf);
        }
    }

    /// Обои сменились: спросить их цвет, если он кому-то нужен, и перекраситься.
    fn repaint(&mut self) {
        let look = self.whole("look");
        if look["bg"] != AUTO && look["acc"] != AUTO {
            return;
        }
        self.ask(json!({"t": "tint"}));
        self.dress_up(true);
        // проводник и диспетчер берут цвет из файла настроек
        let now = self.paints().json();
        if *self.pref("tint") != now {
            self.store("tint", now);
        }
        self.share();
    }

    /// Настройка из нескольких частей вместе с обычными значениями тех, которых не трогали.
    fn whole(&self, k: &str) -> Value {
        let mut all = match k {
            "look" => json!({"bg": 0, "acc": 0, "size": 0, "form": 0, "round": 0, "light": 1, "move": 1}),
            "dock" => json!({"hide": true, "size": 1, "grow": 2}),
            "wall" => json!({"id": "none", "tone": 0, "calm": false}),
            _ => json!({}),
        };
        if let (Some(all), Some(own)) = (all.as_object_mut(), self.pref(k).as_object()) {
            own.iter().for_each(|(k, v)| drop(all.insert(k.clone(), v.clone())));
        }
        all
    }

    /// Первое, что островок просит у программы: всё, что зависит от его настроек.
    fn hello(&mut self) {
        self.tell_size();
        self.ask(json!({"t": "ready"}));
        let wall = self.whole("wall");
        if wall["id"] != "none" {
            self.wall_ask(&wall);
        }
        if self.sky_on() {
            self.sky_ask(false);
        }
        self.ask(json!({"t": "update", "do": "auto", "on": self.flag("upd", true)}));
        self.ask(json!({"t": "events", "on": self.flag("events", true)}));
        if self.flag("win", false) {
            self.ask(json!({"t": "instead", "on": true}));
        }
        if self.flag("pet.desk", false) && self.pet_on {
            self.roam();
        }
        self.share();
        self.wid_hello();
        // «win» вернёт панель Windows, если прошлый запуск оборвался
        self.ask(json!({"t": "taskbar", "mode": self.bar_mode()}));
    }

    /// Что внизу экрана: «win», «none» или «dock».
    fn bar_mode(&self) -> &'static str {
        match self.pref("bar").as_str() {
            Some("none") => "none",
            Some("dock") => "dock",
            _ => "win",
        }
    }

    // ---------- вкладки и плашки ----------

    /// Раскрыть на вкладке.
    fn show(&mut self, tab: Tab) {
        if !self.h.is_invalid() && self.open_size_at() != 0 { self.room = expanded::room(self.h, self.spot); }
        let same = self.open && self.tab == tab;
        // назад всегда туда, откуда пришли, а потом той же дорогой дальше
        let was = self.trail.iter().position(|t| *t == tab);
        if let Some(n) = was {
            self.trail.truncate(n);
        } else if !same {
            let here = self.tab;
            match tab {
                _ if !tab.inner() => self.trail.clear(),
                // разделы лежат рядом, друг в друга не вложены
                Tab::Mods => self.trail = vec![Tab::Settings],
                Tab::History => self.trail = vec![Tab::Settings, Tab::Report],
                Tab::Stopwatch => self.trail = vec![Tab::Timer],
                _ if self.open && (matches!(here, Tab::Settings | Tab::Mods) || here == Tab::Look && matches!(tab, Tab::Rings | Tab::Sets)) => self.trail.push(here),
                Tab::Focus | Tab::Jot => self.trail = vec![if self.open && here == Tab::Home { Tab::Home } else { Tab::Timer }],
                Tab::Clip => self.trail = vec![if self.open && here == Tab::Shelf { Tab::Shelf } else { Tab::Home }],
                Tab::Loud => self.trail = vec![if self.open && here == Tab::Music { Tab::Music } else { Tab::Home }],
                Tab::Words if self.media => self.trail = vec![Tab::Music],
                Tab::Code if self.open && here == Tab::Clip => self.trail.push(Tab::Clip),
                Tab::Code => self.trail = vec![Tab::Home],
                // пока модуль стоит, дверь к нему в «Обзоре»
                Tab::Games if self.games_on() => self.trail = vec![Tab::Home],
                Tab::Hours if self.hours_on() => self.trail = vec![Tab::Home],
                _ if self.open && here == Tab::Home => self.trail = vec![Tab::Home],
                Tab::Rings | Tab::Sets => self.trail = vec![Tab::Settings, Tab::Look],
                _ => self.trail = vec![Tab::Settings],
            }
        }
        self.from = self.trail.last().copied().unwrap_or(Tab::Settings);
        // о буфере обмена в отчёт не идёт ничего, даже сколько раз его открывали
        if (self.tab != tab || !self.open) && !matches!(tab, Tab::Clip | Tab::Code | Tab::History | Tab::Stopwatch) {
            crate::log::more::used(&format!("страница {}", tab.both().0));
        }
        self.house.repeat_ready = false;
        (self.tab, self.open, self.pop) = (tab, true, None);
        self.never(Due::Pop);
        match tab {
            Tab::Games => self.games_open(),
            Tab::Hours => self.hours_open(),
            Tab::Mods => self.mods_open(was.is_some() || same),
            Tab::Clip => self.clip_open(),
            Tab::Notes => self.notes_seen(),
            Tab::Code => self.code_open(),
            Tab::Meet => self.meet_open(),
            Tab::History if !same => self.history_open(),
            Tab::Shelf => self.shelf_check(),
            t if knobs::listed(t) => {
                self.knobs_open(t, was.is_some() || same);
                if matches!(t, Tab::Look | Tab::Sets) {
                    // точка «от обоев» показывает настоящий цвет ещё до выбора
                    self.ask(json!({"t": "tint"}));
                }
            }
            Tab::Home | Tab::Sky if self.sky_on() => self.ask(json!({"t": "sky", "do": "look"})),
            _ => {}
        }
        self.go();
    }

    /// Свернуть.
    fn shut(&mut self) {
        self.never(Due::Leave);
        if std::mem::take(&mut self.open) {
            self.go();
        }
    }

    /// Плашка на `long` секунд, 0: пока не закроют. Таймер важнее остальных, а «Пуск» не прерываем на полуслове.
    fn popup(&mut self, s: Scene, long: f64) {
        if s != Done && (self.pop == Some(Done) || self.launch_held() || self.sky_held() || self.jot_held() || self.knobs_held() || self.meet_held()) {
            return;
        }
        // снимок человек сделал сам и сейчас, а сообщения подождут в списке. Громкость тоже его рук дело
        if self.pop == Some(Shot) && !matches!(s, Shot | Done | Vol | Bright) {
            return;
        }
        // A reminder/Focus card can share the Done scene, but not a plain timer's snapshot.
        if s == Done && (self.jot_size().is_some() || self.focus_size().is_some()) {
            self.timer_done_forget();
        } else if s != Done {
            self.house.repeat_ready = false;
        }
        self.pop = Some(s);
        self.never(Due::Pop);
        if long > 0.0 {
            self.later(Due::Pop, long);
        }
        self.go();
    }

    fn unpop(&mut self) {
        self.never(Due::Pop);
        if self.pop.take().is_some() {
            self.house.repeat_ready = false;
            self.go();
        }
    }

    /// Островок занят чем-то, что человек сейчас смотрит: с мелочами не лезем.
    fn engaged(&self) -> bool {
        self.open || self.near || self.pop.is_some_and(|s| s != Track)
    }

    /// Где островок ловит мышь.
    fn tell_size(&self) {
        let (w, h) = self.rest_edge();
        (self.act)(json!({"t": "rect", "w": w, "h": h, "right": self.events_side(), "open": self.scene == Open}));
    }

    /// На сколько весь рисунок поднят к краю экрана. На месте это целое число точек экрана: иначе буквы размыло бы.
    fn lift(&self) -> f32 {
        let k = self.spot.scale;
        (TOP * k).round() / k * self.edge.x(self.now)
    }

    /// Ширина часов в покое.
    fn clock_wide(&mut self) -> f32 {
        self.p.as_mut().map_or(36.0, |p| draw::wide(p, "00:00", draw::CLOCK))
    }

    /// Сажает питомца на его место. Место считаем от конечной ширины: сам островок ещё только растёт.
    fn settle(&mut self) {
        let at = match self.scene {
            _ if !self.pet_in() => None,
            Idle if self.rest_size().is_some() => self.rest_nest(),
            Idle => {
                let art = if self.music_on() { 24.0 } else { 0.0 };
                Some((13.0 + art + self.clock_wide() + 6.0 + 12.0 - self.w.to / 2.0, 17.0, 24.0))
            }
            Peek => Some((16.0 + self.p.as_mut().map_or(36.0, |p| draw::wide(p, "00:00", draw::LARGE)) + 7.0 + 14.0 - self.w.to / 2.0, 20.0, 28.0)),
            Track => self.track_nest(),
            Open => match self.tab {
                Tab::Pet => Some(self.yard_nest()),
                Tab::Home if self.shown_rings().len() < 4 => self.home_nest(),
                Tab::Focus => Some(self.focus_nest()),
                Tab::Meet => Some(self.meet_nest()),
                _ => self.nav_nest(),
            },
            Done => self.jot_seat().or_else(|| self.focus_seat()),
            Shot => Some(self.shot_seat()),
            _ => None,
        };
        if self.yard_holds() {
            return;
        }
        // на целой точке экрана рисунок резче
        let k = self.spot.scale;
        self.pet.sit(self.now, at.map(|(x, y, side)| ((x * k).round() / k, y, side)), self.still);
    }

    // ---------- показания ----------

    fn gauge(&mut self, id: &'static str, v: Option<f32>, c: Option<C>) {
        self.measure(id, v.map(|v| Gauge { v, tone: c.unwrap_or_else(|| tone(id, v)), net: None }));
    }

    /// Скорость сети дрожит всегда: в покое ради мелочи кадр не рисуем.
    fn flow(&mut self, v: &Value) {
        let n = |n: usize| v[n].as_f64().map(|v| v.max(0.0) as f32);
        let new = n(0).zip(n(1)).map(|(down, up)| Gauge { v: rush(down).round(), tone: tone("net", 0.0), net: Some([down, up]) });
        let was = self.vals.iter().find(|g| g.0 == "net").map(|g| g.1.v);
        if self.scene != Open && was.zip(new.as_ref()).is_some_and(|(was, new)| (was - new.v).abs() < 8.0 && new.v > 0.0) {
            return;
        }
        self.measure("net", new);
    }

    fn measure(&mut self, id: &'static str, new: Option<Gauge>) {
        let had = self.vals.len();
        let new = new.map(|g| (id, g));
        match (self.vals.iter().position(|g| g.0 == id), new) {
            (Some(n), Some(g)) => {
                // показания на виду: в раскрытом «Обзоре» и на странице кружков
                self.live |= self.vals[n] != g && self.scene == Open && matches!(self.tab, Tab::Home | Tab::Rings);
                self.vals[n] = g;
            }
            (Some(n), None) => drop(self.vals.remove(n)),
            (None, Some(g)) => self.vals.push(g),
            (None, None) => {}
        }
        self.main_ring();
        if had != self.vals.len() && self.scene == Open {
            self.go();
        }
    }

    /// Показание для кольца: заряд ноутбука, а если выбор меняли, то первое выбранное.
    fn main(&self) -> &'static str {
        let has = |id: &str| self.vals.iter().any(|g| g.0 == id);
        match &self.rings {
            None if has("batt") => "batt",
            None => ["cpu", "ram", "mouse"].into_iter().find(|id| has(id)).unwrap_or("cpu"),
            Some(l) => l.iter().filter_map(|id| GAUGES.into_iter().find(|g| g == id)).find(|id| has(id)).unwrap_or("cpu"),
        }
    }

    fn main_ring(&mut self) {
        let id = self.main();
        let Some((_, g)) = self.vals.iter().find(|g| g.0 == id) else { return };
        if self.ring.0.b != g.v || self.ring.1 != g.tone {
            self.ring = (Tw::at(g.v), g.tone);
            self.live = true;
        }
    }

    /// Загрузка дрожит на процент-другой каждую секунду: в покое ради этого кадр не рисуем.
    fn system(&mut self, all: bool) {
        let v = |k: &str| self.sys[k].as_f64().map(|v| v as f32);
        let (cpu, ram, batt, ac) = (v("cpu"), v("ram"), v("batt"), self.sys["ac"] == true);
        let id = self.main();
        let had = |id: &str| self.vals.iter().find(|g| g.0 == id).map(|g| g.1.v);
        let main = match id {
            "cpu" => cpu,
            "ram" => ram,
            _ => None,
        };
        if !all && batt == had("batt") && had(id).zip(main).is_some_and(|(was, new)| (was - new).abs() <= 2.0) {
            return;
        }
        self.gauge("cpu", cpu, None);
        self.gauge("ram", ram, None);
        let c = batt.map(|b| if ac { GOOD } else if b <= 20.0 { WARN } else { INK });
        self.gauge("batt", batt, c);
    }

    // ---------- время ----------

    fn tick(&mut self) {
        let t = self.time();
        let slow = !self.still;
        self.clock.set(self.now, &t.clock(), slow);
        self.date = t.brief();
        self.feast = days::of(t.number()).name;
        self.later(Due::Clock, 60.015 - t.sec as f64 - t.ms as f64 / 1000.0);
        self.live = true;
        self.jot_count();
        self.dusk_tick();
        // обои по часам: вслед за небом меняется и цвет, взятый от обоев
        let wall = self.whole("wall");
        if wall["tone"] == DAY && wall["id"] != "none" && *self.pref("tint") != self.paints().json() {
            self.repaint();
        }
    }

    fn count(&mut self) {
        self.count_in(TURN as f32);
    }

    /// `long`: сколько секунд кольцо идёт к новому месту.
    fn count_in(&mut self, long: f32) {
        let Some(t) = self.timer else { return };
        let left = t.left(unix());
        if left <= 0.0 && t.lap != focus::Lap::Plain {
            return self.focus_over(t);
        }
        if left <= 0.0 {
            self.timer = None;
            self.store("timer", Value::Null);
            self.never(Due::Timer);
            self.go();
            return self.rang(Some(t.total));
        }
        let slow = !self.still;
        let (text, next) = focus::shown(t.lap, left, self.focus_fine());
        self.left.set(self.now, &text, slow);
        self.hand.go(self.now, (left / t.total * 100.0) as f32, if slow { long } else { 0.0 }, 0.0, OUT);
        if t.paused.is_none() {
            self.later(Due::Timer, (next + 8.0) / 1000.0);
        }
        self.live = true;
    }

    fn set_timer(&mut self, t: Option<Timer>) {
        let new = t.map(|t| t.lap) != self.timer.map(|t| t.lap);
        if self.timer.is_none() || t.is_none() {
            self.left = Roll::default();
            self.hand = Tw::at(100.0);
        }
        self.timer = t;
        self.never(Due::Timer);
        match t {
            // новый круг: кольцо наполняется с пустого
            Some(t) if new && t.lap != focus::Lap::Plain => {
                self.hand = Tw::at(0.0);
                self.count_in(focus::POUR);
            }
            _ => self.count(),
        }
    }

    // ---------- питомец ----------

    fn wake(&mut self) {
        self.later(Due::Nap, 180.0);
        if self.pet.nap {
            self.pet.sleep(self.now, false);
        }
        if !self.due.iter().any(|d| d.0 == Due::Blink) {
            let after = 3.0 + self.luck() * 5.0;
            self.later(Due::Blink, after as f64);
        }
    }

    fn blink(&mut self) {
        if self.focus_typed() {
            return;
        }
        if self.pet_on && !self.still {
            let (times, more) = (if self.luck() < 0.25 { 2 } else { 1 }, self.luck());
            self.pet.blink(self.now, times);
            self.live = true;
            if self.hover && more < 0.5 {
                self.pet.wiggle(self.now, 1);
            } else if !self.hover && more < 0.4 {
                let side = if self.luck() < 0.5 { -1.8 } else { 1.8 };
                self.pet.look(self.now, side, 0.0);
                self.later(Due::Look, 0.9);
            }
        }
        let after = 3.0 + self.luck() * 5.0;
        self.later(Due::Blink, after as f64);
    }

    fn smile(&mut self, long: f64) {
        self.live = true;
        self.pet.joy = self.now + long;
        self.later(Due::Joy, long + 0.001);
    }

    fn hop(&mut self, high: f32, joy: f64) {
        self.wake();
        if joy > 0.0 {
            self.smile(joy);
        }
        if self.still {
            return;
        }
        self.pet.hop(self.now, high);
        if joy > 0.0 {
            self.pet.wiggle(self.now, 2);
        }
    }

    /// Дружба растёт от внимания и никогда не убывает.
    fn care(&mut self, n: u64) {
        use pet::level;
        let was = self.love.get(&self.pet.id).and_then(|v| v.as_u64()).unwrap_or(0);
        let new = (was + n).min(999);
        self.love.insert(self.pet.id.clone(), json!(new));
        self.store("pet.love", json!(self.love));
        if level(new) > level(was) {
            self.later(Due::Party, 0.3);
        }
    }

    fn trick(&mut self) {
        if !self.pet.on || self.now - self.played < 0.9 {
            return;
        }
        self.played = self.now;
        self.wake();
        self.smile(1.5);
        if !self.still {
            let (now, luck) = (self.now, &mut self.luck);
            self.pet.show(now, &mut || lucky(luck));
        }
    }

    /// Гладят: курсор водят прямо по питомцу.
    fn stroke(&mut self, by: f32) {
        if self.now > self.stroked.1 + 0.5 {
            self.stroked.0 = 0.0;
        }
        self.stroked = (self.stroked.0 + by, self.now);
        if self.stroked.0 < 70.0 * self.pet.place().2.max(1.0) || self.now - self.played < 0.7 {
            return;
        }
        (self.stroked.0, self.played) = (0.0, self.now);
        self.wake();
        self.smile(1.1);
        self.care(1);
        if !self.still {
            self.pet.wiggle(self.now, 1);
            self.pet.purr(self.now);
            let (now, luck) = (self.now, &mut self.luck);
            self.pet.hearts(now, 1 + self.open as u32, &mut || lucky(luck));
        }
    }

    // ---------- мышь ----------

    fn hover(&mut self, on: bool) {
        if self.hover == on {
            return;
        }
        self.hover = on;
        self.never(Due::Leave);
        if on && self.sys.is_object() {
            self.system(true);
        }
        if !on {
            self.lit.go(self.now, 0.0, 0.5, 0.0, EASE);
            self.pet.look(self.now, 0.0, 0.0);
            self.yard_let_go();
            self.ui.over = None;
            if self.open {
                self.later(Due::Leave, self.code_stays().max(0.45));
            }
        }
        if on && self.on_event(self.mouse.0, self.mouse.1) {
            return self.events_open();
        }
        self.go();
        if on && !self.open && self.pop.is_none() && !self.near {
            if !self.still {
                // лёгкий толчок навстречу курсору
                self.w.v += 420.0;
                self.tall.v += 130.0;
            }
            self.hop(6.0, 0.9);
        }
    }

    /// Точка сцены под курсором: в этих точках рисуется всё и лежат кнопки.
    fn point(&self) -> (f32, f32) {
        (self.stage.0 / 2.0 + self.mouse.0, TOP + self.mouse.1)
    }

    /// `x` от середины островка, `y` от его верха.
    fn moved(&mut self, x: f32, y: f32) {
        let was = std::mem::replace(&mut self.mouse, (x, y));
        let at = self.point();
        if let Some(mut g) = self.grab {
            self.ui.over = self.ui.at(at, false).map(|h| h.1);
            match g.kind {
                Kind::Slide => self.slid(g.key, slide(g.a, at.0), false),
                Kind::Carry => {
                    if !g.moved && (at.0 - g.from.0).hypot(at.1 - g.from.1) > 6.0 {
                        g.moved = true;
                        self.grab = Some(g);
                        self.carried(g.key, Carry::Start, g.from);
                    }
                    if g.moved && self.grab.is_some() {
                        self.carried(g.key, Carry::Move, at);
                    }
                }
                _ => {}
            }
            self.live = true;
            return;
        }
        if let Some(d) = &mut self.down {
            if d.pet && self.open {
                return self.yard_carry(at);
            }
            if !d.moved && !self.open && (x - d.x).abs() >= 8.0 {
                d.moved = true;
                self.press.go(self.now, 1.0, 0.4, 0.0, OUT);
            }
            if d.moved {
                (self.act)(json!({"t": "drag", "grab": d.x, "end": false}));
            }
            return;
        }
        if !self.hover {
            return;
        }
        if self.scene != Live && self.on_event(x, y) {
            self.events_open();
        }
        self.ui.over = self.ui.at(at, false).map(|h| h.1);
        if was != (x, y) {
            self.words_near();
        }
        self.lit.go(self.now, 1.0, 0.5, 0.0, EASE);
        if self.pet.on {
            let (px, py, _) = self.pet.place();
            let (dx, dy) = (x - px, y - py);
            let d = dx.hypot(dy).max(1.0);
            let k = (d / 40.0).min(1.0);
            // шагами по десятой: взгляд не гоняет кадры из-за каждой точки пути
            let near = |v: f32| (v * 10.0).round() / 10.0;
            self.pet.look(self.now, near(dx / d * 2.4 * k), near(dy / d * 1.8 * k));
            if self.pet.has(x, y) {
                self.stroke((x - was.0).abs() + (y - was.1).abs());
            }
        }
        self.live = true;
    }

    fn inside(&self, x: f32, y: f32) -> bool {
        x.abs() <= self.w.to / 2.0 && (0.0..=self.tall.to).contains(&y)
    }

    fn pressed(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        self.live = true;
        let (at, pet) = (self.point(), self.pet.has(x, y));
        if let Some((a, key, kind)) = self.ui.at(at, false).filter(|_| !pet) {
            (self.ui.held, self.ui.over) = (Some(key), Some(key));
            self.grab = Some(Grab { a, key, kind, from: at, moved: false });
            if kind == Kind::Slide {
                self.slid(key, slide(a, at.0), false);
            }
        } else if self.inside(x, y) {
            self.down = Some(Press { x, y, pet, moved: false });
            if !self.still {
                self.press.go(self.now, 0.965, 0.12, 0.0, OUT);
            }
        } else if self.on_event(x, y) {
            self.events_open();
        } else if self.on_sat(x, y) {
            self.show(Tab::Music);
        }
    }

    /// Точка на кружке рядом с островком.
    fn on_sat(&self, x: f32, y: f32) -> bool {
        self.sat.to > 0.0 && (x - self.w.to / 2.0 - 25.0).hypot(y - 17.0 - events::sat_low(self.tall.to, self.edge.b)) <= 17.0
    }

    fn released(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        self.press.go(self.now, 1.0, 0.4, 0.0, OUT);
        self.live = true;
        let at = self.point();
        if let Some(g) = self.grab.take() {
            self.ui.held = None;
            return match g.kind {
                Kind::Slide => self.slid(g.key, slide(g.a, at.0), true),
                Kind::Carry if g.moved => self.carried(g.key, Carry::Drop, at),
                _ if self.ui.at(at, false).is_some_and(|h| h.1 == g.key) => self.clicked(g.key),
                _ => {}
            };
        }
        let Some(d) = self.down.take() else { return };
        if d.pet && self.open && self.yard_put() {
            return;
        }
        if d.moved {
            return (self.act)(json!({"t": "drag", "grab": d.x, "end": true}));
        }
        if !self.inside(x, y) || (x - d.x).hypot(y - d.y) > 12.0 {
            return;
        }
        if d.pet {
            if self.now - self.tapped < 0.5 {
                self.tapped = -9.0;
                self.trick();
                self.care(1);
            } else if self.now - self.played > 0.5 {
                self.tapped = self.now;
                self.hop(if self.open { 13.0 } else { 6.0 }, 1.3);
                if self.open {
                    self.puff(1);
                }
            }
            return;
        }
        match self.pop {
            Some(Note) => self.show(Tab::Notes),
            Some(Power) => self.show(Tab::Home),
            Some(Soon) => self.show(Tab::Sky),
            Some(Vol) => self.show(Tab::Loud),
            Some(Done) if self.jot_size().is_some() => self.jot_body(),
            Some(Done) => self.focus_body(),
            Some(Live) => self.events_open(),
            Some(Game | Shot) => self.unpop(),
            _ if self.open => {}
            _ if self.meet_waits() => self.show(Tab::Meet),
            Some(Track) => self.show(Tab::Music),
            _ => self.show(if self.focusing().is_some() { Tab::Focus } else if self.timer.is_some() { Tab::Timer } else if self.alive { Tab::Music } else { Tab::Home }),
        }
    }

    /// Нажатие прервали: мышь забрало другое окно.
    fn lost(&mut self) {
        if let Some(g) = self.grab.take() {
            self.ui.held = None;
            match g.kind {
                Kind::Slide => self.slid(g.key, slide(g.a, self.point().0), true),
                Kind::Carry if g.moved => self.carried(g.key, Carry::Lost, self.point()),
                _ => {}
            }
            self.live = true;
        }
        if let Some(d) = self.down.take() {
            self.press.go(self.now, 1.0, 0.4, 0.0, OUT);
            if d.moved {
                (self.act)(json!({"t": "drag", "grab": d.x, "end": true}));
            }
            self.yard_let_go();
            self.live = true;
        }
    }

    /// Отпустить кнопку мыши без последствий: дальше ею займётся перетаскивание Windows.
    fn unhand(&mut self) {
        (self.grab, self.ui.held) = (None, None);
        self.free_mouse();
        self.live = true;
    }

    /// Средняя кнопка: пауза.
    fn middle(&mut self, x: f32, y: f32) {
        if self.media && (self.inside(x, y) || self.on_sat(x, y)) {
            self.toggle();
            if !self.open && !matches!(self.pop, Some(Note | Done | Live | Shot)) {
                self.popup(Track, 1.5);
            }
        }
    }

    /// Правая кнопка.
    fn second(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        if let Some((_, k, _)) = self.ui.at(self.point(), false).filter(|h| h.1 .0 == Part::Launch) {
            self.launch_second(k);
            self.live = true;
        } else if !self.launch_held() {
            // правая кнопка по островку: его настройки, как у любого значка Windows
            self.show(Tab::Settings);
        }
    }

    fn clicked(&mut self, k: Key) {
        // только имя кнопки из программы: что она открывает, не записываем
        // о буфере обмена, заметках и снимках не считаем ничего: по нажатиям видно, сколько у человека дел
        if !matches!(k.0, Part::Clip | Part::Code | Part::Jot | Part::Shot | Part::History) && !(k.0 == Part::Options && k.1 == "to" && k.2 == Tab::History as usize)
            && !(k.0 == Part::Home && k.1.starts_with("watch-")) {
            crate::log::more::used(&format!("{:?}.{}", k.0, k.1));
        }
        match k.0 {
            Part::Nav => self.show(if k.1 == "back" { self.from } else { TABS[k.2] }),
            Part::Pops => self.pops_click(k),
            Part::Tune => self.tune_click(k),
            Part::Home => self.home_click(k),
            Part::Loud => self.loud_click(k),
            Part::Launch => self.launch_click(k),
            Part::Shelf => self.shelf_click(k),
            Part::Options => self.options_click(k),
            Part::Yard => self.yard_click(k),
            Part::Sky => self.sky_click(k),
            Part::Games => self.games_click(k),
            Part::Hours => self.hours_click(k),
            Part::Mods => self.mods_click(k),
            Part::Events => self.events_click(k),
            Part::Focus => self.focus_click(k),
            Part::Clip => self.clip_click(k),
            Part::Jot => self.jot_click(k),
            Part::Shot => self.shot_click(k),
            Part::Meet => self.meet_click(k),
            Part::Code => self.code_click(k),
            Part::Words => self.words_click(k),
            Part::Wid => self.wid_click(k),
            Part::History => self.history_click(k),
        }
        self.live = true;
    }

    /// Ползунок `k` стоит на доле `x`. `done`: отпустили.
    fn slid(&mut self, k: Key, x: f32, done: bool) {
        match k.0 {
            Part::Loud => self.loud_slid(k, x, done),
            Part::Tune => self.tune_slid(k, x, done),
            Part::Launch => self.launch_slid(k, x, done),
            Part::Sky => self.sky_slid(k, x, done),
            Part::Jot => self.jot_slid(k, x, done),
            // имя темы под её карточкой
            Part::Options if k.2 > 0 => self.looks_slid(x, done),
            Part::Options => self.knobs_slid(x, done),
            _ => {}
        }
        self.live = true;
    }

    fn carried(&mut self, k: Key, what: Carry, at: (f32, f32)) {
        match k.0 {
            Part::Launch => self.launch_carry(k, what, at),
            Part::Shelf => self.shelf_carry(k, what, at),
            Part::Shot => self.shot_carry(what),
            _ => {}
        }
        self.live = true;
    }

    /// Крутят список `k`; `d` в долях щелчка (120), вверх больше нуля.
    fn scrolled(&mut self, k: Key, d: f32) {
        match k.0 {
            Part::Launch => self.launch_scroll(k, d),
            Part::Loud => self.mixer_scroll(d),
            Part::Shelf => self.shelf_scroll(k, d),
            Part::Options => self.knobs_scroll(d),
            Part::Yard => self.yard_scroll(k, d),
            Part::Games => self.games_scroll(d),
            Part::Hours => self.hours_scroll(d),
            Part::Mods => self.mods_scroll(d),
            Part::Pops => self.notes_scroll(d),
            Part::Clip => self.clip_scroll(d),
            Part::Jot => self.jot_scroll(d),
            Part::Words => self.words_scroll(d),
            Part::History => self.history_scroll(d),
            _ => {}
        }
        self.live = true;
    }

    // ---------- сообщения ----------

    fn kept(&mut self, k: &str, v: &Value) {
        self.keep.insert(k.into(), v.clone());
        match k {
            "look" => {
                self.dress_up(false);
            }
            "tired" => self.judged(v),
            "pet" => self.pet_on = v != false,
            "pet.id" => self.pet.dress(v.as_str().unwrap_or("cloud"), &self.pet.wear.clone()),
            "pet.wear" => self.pet.dress(&self.pet.id.clone(), v.as_str().unwrap_or("none")),
            "pet.love" => self.love = v.as_object().cloned().unwrap_or_default(),
            "rings" => {
                self.rings = v.as_array().map(|l| l.iter().filter_map(|i| i.as_str().map(String::from)).collect());
                self.main_ring();
            }
            "timer" => self.set_timer(Timer::read(v).filter(|t| t.lap == focus::Lap::Plain || self.focus_on())),
            "focus" if v != true => self.focus_drop(),
            "clip" if v != true => self.clip_drop(),
            "words" if v != true => self.words_drop(),
            "jot" => if v == true { self.jot_open() } else { self.jot_away() },
            "shot" if v != true => self.shot_drop(),
            "looks" => self.looks_kept(v),
            "games" => crate::played::turn(v == true),
            "files" => self.shelf_kept(v),
            _ => return,
        }
        self.live = true;
    }

    fn heard(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().map(|v| v as f32);
        let on = v["on"] == true;
        match v["t"].as_str().unwrap_or("") {
            "hover" => {
                self.never(Due::Own(Part::Shelf, 0));
                // у кружка справа своё раскрытие, поэтому важно и то, где именно курсор
                if let Some(at) = self.cursor(v).filter(|_| on) {
                    self.mouse = at;
                }
                self.hover(on);
            }
            "near" => {
                self.over &= v["catch"] == true;
                self.shelf.hint = on;
                self.near = on || self.over;
                self.go();
            }
            "over" => {
                self.over = on;
                self.near = self.shelf.hint || on;
                self.go();
            }
            // полки нет: свой файл (отчёт, вид) показываем в папке
            "drop" if !self.has("shelf") && (v["style"] == true || v["report"] == true) => {
                self.report_says(None, 0.0);
                self.ask(json!({"t": "events", "do": "reveal", "path": v["paths"][0]}));
            }
            // чужой вид не хранят, а надевают
            "drop" if v["style"] != true && v["paths"].as_array().is_some_and(|l| l.len() == 1 && l[0].as_str().is_some_and(style::is)) => {
                (self.shelf.hint, self.near, self.over) = (false, false, false);
                self.go();
                self.ask(json!({"t": "style", "open": v["paths"][0]}));
            }
            "style" => self.style_heard(v),
            "own" => self.own_heard(v),
            "mixer" => self.mixer_heard(v),
            "rates" => self.rates_heard(v),
            "words" => self.words_heard(v),
            "cards" => self.wid_heard(v),
            // «Буфер обмена» прислал ссылку целиком
            "code" => self.code_show(v["text"].as_str().unwrap_or("").into()),
            "drop" => {
                (self.shelf.hint, self.near, self.over) = (false, false, false);
                if self.pop != Some(Done) {
                    self.show(Tab::Shelf);
                }
                self.shelf_heard(v);
                self.go();
                self.later(Due::Forget, 2.5);
            }
            "share" if v["ask"] == true => self.pops_heard(v),
            "game" => self.after_heard(v),
            "tint" => {
                if let Some(t) = Tint::read(v) {
                    self.tint = t;
                    self.live = true;
                    let look = self.whole("look");
                    if look["bg"] == AUTO || look["acc"] == AUTO {
                        self.dress_up(true);
                        self.store("tint", self.paints().json());
                        self.share();
                    }
                }
            }
            "report" | "share" => self.options_heard(v),
            "dragged" if self.shot.out => self.shot_back(),
            "file" | "gone" | "dragged" => self.shelf_heard(v),
            "keeps" => {
                self.kept(v["k"].as_str().unwrap_or(""), &v["v"]);
                self.go();
            }
            "place" => {
                self.store("shift", v["x"].clone());
                self.store("screen", v["screen"].clone());
                self.store("panel", v["panel"].clone());
            }
            "sys" => {
                let was = std::mem::replace(&mut self.sys, v.clone());
                self.system(self.hover);
                if was.is_object() {
                    self.power_told(&was);
                }
            }
            "sense" => {
                // `part`: видеокарту не спрашивали, прежние её показания остаются
                let all = ["temp", "gpu", "fan", "vram", "disk"].into_iter().skip(if v["part"] == true { 4 } else { 0 });
                all.for_each(|id| self.gauge(id, n(id), None));
                self.flow(&v["net"]);
            }
            "mouse" | "keys" | "phones" if !v["v"].is_null() && !self.has("cells") => {}
            "mouse" | "keys" | "phones" if v["asleep"] != true => {
                let Some(id) = cells::CELLS.into_iter().find(|id| v["t"] == *id) else { return };
                self.charging.retain(|c| *c != id);
                if v["charging"] == true {
                    self.charging.push(id);
                }
                self.names.insert(id, v["name"].as_str().unwrap_or("").into());
                self.gauge(id, n("v"), (v["charging"] == true).then_some(GOOD));
                self.pops_heard(v);
            }
            "vol" | "bright" => self.loud_heard(v),
            "note" | "access" | "device" | "charge" | "update" | "version" => self.pops_heard(v),
            "media" => {
                self.music(v);
                self.tune_heard(v);
                self.words_song();
            }
            "pal" => self.yard_heard(v),
            "lvl" if self.playing && self.hearing => self.level(n("v").unwrap_or(0.0)),
            "hotkey" | "apps" | "icons" | "wins" | "nodock" | "pins" | "found" => self.launch_heard(v),
            "autostart" | "stacks" => self.options_heard(v),
            // «Настроить док» в меню дока. Курсор внизу экрана: ждём, пока до островка доведут мышь
            "tune" => {
                self.show(Tab::Dock);
                self.later(Due::Forget, 12.0);
            }
            // просили закрыть программу целиком, а она осталась
            "stays" => {
                let name = f!("{} не закрылась", "{} is still open", v["name"].as_str().unwrap_or(""));
                let why = if v["why"] == "admin" { t!("Она запущена с правами администратора", "It runs as administrator") } else { t!("Просит сначала закончить дела в ней", "It wants you to finish something first") };
                self.updated(&name, why, pops::Mode::Stays, 6.0);
            }
            "event" => self.events_heard(v),
            "sky" => self.sky_heard(v),
            "clips" => self.clip_heard(v),
            "shot" => self.shot_heard(v),
            // программа просит раскрыться на вкладке (только проверки)
            #[cfg(debug_assertions)]
            "tab" => {
                if let Some(t) = TABS.into_iter().find(|t| format!("{t:?}").to_lowercase() == v["id"].as_str().unwrap_or("")) {
                    self.show(t);
                }
            }
            _ => {}
        }
        self.live |= self.scene != Idle && v["t"] != "sys" && v["t"] != "lvl";
    }

    fn music(&mut self, v: &Value) {
        self.media = v["title"].as_str().is_some_and(|t| !t.is_empty());
        self.playing = self.media && v["playing"] == true;
        self.never(Due::Calm);
        if !self.media {
            (self.alive, self.cover) = (false, None);
        } else if self.playing {
            self.alive = true;
        } else if self.alive {
            self.later(Due::Calm, 30.0);
        }
        if !self.playing {
            self.bars = [0.2; 4];
        }
        self.wall_sing();
        self.go();
    }

    /// Полоски: вверх быстро, вниз мягко. Подстраиваются под громкость, чтобы жили и на тихом звуке.
    fn level(&mut self, v: f32) {
        if self.still {
            return;
        }
        self.peak = (self.peak * 0.99).max(v).max(8.0);
        let (x, was) = (v / self.peak, self.bars);
        for (n, part) in [0.55, 0.8, 0.65, 0.45].into_iter().enumerate() {
            let to = 0.2 + 0.8 * x * x * (part + self.luck() * 0.45);
            let was = self.bars[n];
            self.bars[n] = if v > 0.0 { was + (to - was) * if to > was { 0.6 } else { 0.28 } } else { 0.2 };
        }
        let swing = (self.now / 0.33).sin() as f32;
        let was = (was, self.pet.sway);
        self.pet.sway = if v > 0.0 { (3.5 * self.bars[0], swing * 11.0 * self.bars[1]) } else { (0.0, 0.0) };
        // тишина: полоски уже легли
        self.live |= self.hearing && was != (self.bars, self.pet.sway);
    }


    /// Шаг на `dt` секунд. true, пока что-то движется.
    fn step(&mut self, dt: f32) -> bool {
        let now = self.now;
        let mut busy = false;
        for s in [&mut self.w, &mut self.tall, &mut self.round] {
            busy |= s.go(dt, self.force);
        }
        busy |= self.sat_step(dt);
        self.ui.now = now;
        busy |= self.views.iter().any(|v| v.busy(now)) || self.ui.busy();
        let pet = self.pet.busy(now);
        busy |= pet && !self.pet.slight(now);
        busy |= self.press.busy(now) || self.lit.busy(now) || self.veil.busy(now) || self.glow.1.busy(now) || self.edge.busy(now);
        if self.scene == Open || self.views[Open as usize].busy(now) {
            busy |= self.pages.iter().any(|v| v.busy(now));
        }
        busy |= self.pops_step(dt) | self.tune_step(dt) | self.home_step(dt) | self.launch_step(dt) | self.shelf_step(dt) | self.options_step(dt) | self.knobs_step(dt) | self.history_step(dt) | self.yard_step(dt) | self.events_step(dt) | self.games_step(dt) | self.hours_step(dt) | self.mods_step(dt) | self.focus_step(dt) | self.clip_step(dt) | self.jot_step(dt) | self.shot_step(dt) | self.meet_step(dt) | self.mixer_step(dt) | self.code_step() | self.words_step(dt) | self.looks_step() | self.wid_step() | self.sky_step();
        let (a, b) = (self.dye.0, self.dye.1);
        if (self.look.bg, self.look.main, self.look.shelf) != (b.bg, b.main, b.shelf) {
            let k = self.dye.2.x(now);
            (self.look.bg, self.look.main, self.look.shelf) = (mix(a.bg, b.bg, k), mix(a.main, b.main, k), mix(a.shelf, b.shelf, k));
            busy = true;
        }
        self.judge(dt, busy);
        // цифрам, стрелке таймера и взгляду за курсором хватает половины частоты быстрого экрана
        let small = pet && self.hover || self.clip_blinks() || self.clock.busy(now) || self.timer.is_some() && (self.hand.busy(now) || self.left.busy(now));
        // а показаниям и украшениям хватает шестидесяти кадров в секунду на любом экране
        let spin = self.events_spin() || self.sky_spin() || self.home_spin() || self.pops_spin() || self.ui.slow();
        if let Some(p) = &mut self.p {
            // сам по себе питомец моргает и косится каждые несколько секунд: в покое это почти все кадры
            p.pace = if busy { 1 } else if small || !pet && !spin { self.easy } else if pet { self.eyes } else { self.calm };
        }
        busy | small | pet | spin
    }
}

/// Масштаб для размеров «Обычный», «Крупнее» и «Крупный».
const ZOOMS: [f64; 3] = [1.0, 1.12, 1.25];

/// Масштаб из настроек: программе он нужен раньше, чем откроется сам островок.
pub fn zoom(keep: &Map<String, Value>) -> f64 {
    keep.get("look").and_then(|l| l["size"].as_u64()).and_then(|n| ZOOMS.get(n as usize)).copied().unwrap_or(1.0)
}

/// Какой доле ползунка соответствует точка `x`.
fn slide(a: crate::paint::R, x: f32) -> f32 {
    ((x - a.x) / a.w.max(1.0)).clamp(0.0, 1.0)
}

fn lucky(n: &mut u32) -> f32 {
    *n ^= *n << 13;
    *n ^= *n >> 17;
    *n ^= *n << 5;
    (*n >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn isle(keep: Value) -> Isle {
        Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(|_| {}), false)
    }

    #[test]
    fn times() {
        assert_eq!([5, 60, 299, 3600, 7325].map(span), ["0:05", "1:00", "4:59", "1:00:00", "2:02:05"]);
    }

    #[test]
    fn rolling() {
        let mut r = Roll::default();
        r.set(1.0, "9:59", true);
        assert!(!r.busy(1.0));
        r.set(2.0, "10:00", true);
        // совпали только двоеточие; новая десятка появляется сразу, у остальных есть откуда катиться
        assert_eq!(r.cells.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(), [('1', None), ('0', Some('9')), (':', None), ('0', Some('5')), ('0', Some('9'))]);
        assert!(r.busy(2.1) && !r.busy(2.5));
        r.set(3.0, "9:59", false);
        assert!(!r.busy(3.0) && r.cells.len() == 4);
    }

    #[test]
    fn sizes() {
        let mut i = isle(json!({}));
        assert_eq!((i.w.x, i.tall.x), (140.0, 34.0));
        i.hover(true);
        assert_eq!((i.w.to, i.tall.to), (300.0, 40.0));
        i.hover(false);
        i.heard(&json!({"t": "media", "title": "а", "playing": true}));
        assert_eq!((i.w.to, i.sat.to, i.hearing), (170.0, 0.0, true));
        i.heard(&json!({"t": "keeps", "k": "timer", "v": {"total": 6e4, "end": unix() + 6e4}}));
        assert_eq!((i.w.to, i.sat.to, i.hearing), (194.0, 100.0, false));
        i.heard(&json!({"t": "keeps", "k": "pet", "v": false}));
        assert_eq!(i.w.to, 176.0);
        i.heard(&json!({"t": "keeps", "k": "timer", "v": null}));
        i.heard(&json!({"t": "media", "title": null}));
        assert_eq!((i.w.to, i.sat.to), (124.0, 0.0));
    }

    #[test]
    fn rings() {
        let mut i = isle(json!({}));
        i.heard(&json!({"t": "sys", "cpu": 30, "ram": 50, "batt": null, "ac": true}));
        assert_eq!((i.main(), i.ring.0.b), ("cpu", 30.0));
        i.heard(&json!({"t": "sys", "cpu": 31, "ram": 50, "batt": null, "ac": true}));
        assert_eq!(i.ring.0.b, 30.0, "мелкое дрожание не показываем");
        i.heard(&json!({"t": "sys", "cpu": 40, "ram": 50, "batt": 15, "ac": false}));
        assert_eq!((i.main(), i.ring.0.b, i.ring.1), ("batt", 15.0, WARN));
        i.heard(&json!({"t": "keeps", "k": "rings", "v": ["ram", "cpu"]}));
        assert_eq!((i.main(), i.ring.0.b), ("ram", 50.0));
        i.heard(&json!({"t": "keeps", "k": "rings", "v": ["temp"]}));
        assert_eq!(i.main(), "cpu", "датчик ещё молчит");
    }

    /// Кружок сети: видеокарту ради него не будим, в покое по мелочам не рисуем.
    #[test]
    fn network() {
        assert_eq!([0.0, 0.01, 0.1, 1.0, 10.0, 100.0, 900.0].map(|v| rush(v).round()), [0.0, 0.0, 25.0, 50.0, 75.0, 100.0, 100.0]);
        assert_eq!([0.0, 0.04, 0.05, 1.26, 9.94, 9.96, 112.4].map(quick), ["0", "0", "0,1", "1,3", "9,9", "10", "112"]);
        let mut i = isle(json!({"rings": ["net", "gpu"]}));
        assert_eq!(i.sensing, (true, false), "в покое виден только первый");
        i.heard(&json!({"t": "sense", "gpu": 40, "disk": 50, "net": [1.0, 0.1]}));
        assert_eq!((i.main(), i.ring.0.b), ("net", 50.0));
        i.heard(&json!({"t": "sense", "part": true, "disk": 50, "net": [1.5, 0.1]}));
        assert_eq!((i.ring.0.b, i.vals.iter().any(|g| g.0 == "gpu")), (50.0, true), "видеокарта никуда не делась");
        i.heard(&json!({"t": "sense", "part": true, "disk": 50, "net": [0.0, 0.0]}));
        assert_eq!(i.ring.0.b, 0.0, "затихла: это видно сразу");
        i.show(Tab::Home);
        assert_eq!(i.sensing, (true, true));
        i.heard(&json!({"t": "sense", "gpu": 41, "net": [1.5, 0.2]}));
        assert_eq!(i.vals.iter().find(|g| g.0 == "net").unwrap().1.net, Some([1.5, 0.2]));
        for net in [json!(null), json!("x"), json!([1])] {
            i.heard(&json!({"t": "sense", "net": net}));
            assert!(!i.vals.iter().any(|g| g.0 == "net"), "карт нет, и кружка нет");
        }
        assert_eq!(isle(json!({})).sensing, (false, false));
    }

    #[test]
    fn spoiled() {
        // чужие числа в настройках не роняют и дают обычный вид
        let i = isle(json!({"look": {"bg": 77, "move": -1, "light": "x"}, "pet.id": 5, "rings": "нет", "timer": {"total": 0}}));
        assert_eq!(i.look, Look::read(&Value::Null, tint::GRAY));
        assert!(i.timer.is_none() && i.pet.id == "cloud");
    }
}
