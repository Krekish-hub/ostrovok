//! Островок без веб-страницы. Рисует то же, что рисовала страница, и слушает те же сообщения.
//! Пока умеет покой: часы, кольцо, таймер, полоски музыки, питомца и наведение. Остальное переезжает по частям,
//! поэтому на столе по-прежнему живёт островок-страница, а этот открывается только для проверок (`--isle`).
#![allow(dead_code)]
use crate::bar::when::Moment;
use crate::paint::{Paint, C};
use anim::*;
use cover::Cover;
use pet::Pet;
use serde_json::{json, Map, Value};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::HWND;

mod anim;
mod cover;
mod draw;
mod pet;
mod window;
#[cfg(debug_assertions)]
pub use window::serve;

/// Отступ от верха экрана.
const TOP: f32 = 8.0;
/// Сцена: островок в ней висит посередине верхнего края.
const STAGE: (f32, f32) = (480.0, 300.0);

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
    /// Во сколько раз углы острее обычных.
    round: f32,
    light: C,
    /// Характер пружины: жёсткость и трение, когда растёт и когда сжимается.
    moves: [(f32, f32); 2],
}

impl Look {
    fn read(v: &Value) -> Look {
        const BG: [C; 6] = [0x000000ff, 0x18191eff, 0x0c1533ff, 0x20112fff, 0x0a2019ff, 0x0b0b0fbd];
        const LIGHT: [C; 3] = [0xffffff00, 0xffffff12, 0xffffff26];
        const MOVES: [[(f32, f32); 2]; 3] = [[(230.0, 30.0), (330.0, 36.0)], [(260.0, 23.0), (330.0, 31.0)], [(300.0, 17.0), (330.0, 24.0)]];
        let n = |k: &str, d: usize| v[k].as_u64().map_or(d, |n| n as usize);
        Look {
            bg: BG.get(n("bg", 0)).copied().unwrap_or(BG[0]),
            round: if n("round", 0) == 1 { 0.58 } else { 1.0 },
            light: LIGHT.get(n("light", 1)).copied().unwrap_or(LIGHT[1]),
            moves: MOVES.get(n("move", 1)).copied().unwrap_or(MOVES[1]),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scene {
    Idle,
    Peek,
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
}

/// Имена показаний в том порядке, в каком их предлагают настройки.
const GAUGES: [&str; 9] = ["cpu", "ram", "temp", "gpu", "fan", "vram", "disk", "mouse", "batt"];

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
        "mouse" => if v <= 15.0 { WARN } else if v < 30.0 { AMBER } else { GOOD },
        _ => GOOD,
    }
}

/// Идущий таймер. Время по часам Windows: сон и перезапуск его не сбивают.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Timer {
    total: f64,
    end: f64,
    paused: Option<f64>,
}

impl Timer {
    fn read(v: &Value) -> Option<Timer> {
        Some(Timer { total: v["total"].as_f64().filter(|t| *t > 0.0)?, end: v["end"].as_f64()?, paused: v["paused"].as_f64() })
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
    Blink,
    Nap,
    /// Посмотреть снова прямо.
    Look,
    /// Перестать улыбаться.
    Joy,
    /// После паузы музыка ещё полминуты на виду.
    Calm,
    Party,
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
    shown: bool,
    solid: bool,
    due: Vec<(Due, f64)>,

    look: Look,
    w: Spring,
    tall: Spring,
    round: Spring,
    sat: Spring,
    force: (f32, f32),
    scene: Scene,
    idle: View,
    peek: View,
    hover: bool,
    press: Tw,
    down: Option<Press>,
    /// Свет под курсором и где он: от середины островка и от его верха.
    lit: Tw,
    mouse: (f32, f32),

    clock: Roll,
    left: Roll,
    date: String,
    vals: Vec<(&'static str, Gauge)>,
    rings: Option<Vec<String>>,
    sys: Value,
    ring: (Tw, C),
    timer: Option<Timer>,
    hand: Tw,

    media: bool,
    playing: bool,
    alive: bool,
    cover: Option<Cover>,
    bars: [f32; 4],
    loud: f32,
    hearing: bool,

    pet: Pet,
    pet_on: bool,
    love: Map<String, Value>,
    stroked: (f32, f64),
    played: f64,
    tapped: f64,
    luck: u32,
    #[cfg(debug_assertions)]
    fixed: Option<Moment>,
    #[cfg(debug_assertions)]
    paces: Vec<f32>,
    #[cfg(debug_assertions)]
    back: Option<C>,
}

impl Isle {
    fn new(h: HWND, spot: Spot, keep: &Map<String, Value>, act: Box<dyn Fn(Value) + Send>, still: bool) -> Isle {
        let mut me = Isle {
            h, spot, act, still, born: Instant::now(), now: 0.0, last: 0.0, p: None, live: true, easy: 1, shown: false, solid: false, due: Vec::new(),
            look: Look::read(&Value::Null), w: Spring::at(140.0), tall: Spring::at(34.0), round: Spring::at(17.0), sat: Spring::at(0.0), force: (260.0, 23.0),
            scene: Scene::Idle, idle: View::new(true), peek: View::new(false), hover: false, press: Tw::at(1.0), down: None, lit: Tw::at(0.0), mouse: (0.0, 0.0),
            clock: Roll::default(), left: Roll::default(), date: String::new(), vals: Vec::new(), rings: None, sys: Value::Null, ring: (Tw::at(0.0), GOOD), timer: None, hand: Tw::at(100.0),
            media: false, playing: false, alive: false, cover: None, bars: [0.2; 4], loud: 1.0, hearing: false,
            pet: Pet::new("cloud", "none"), pet_on: true, love: Map::new(), stroked: (0.0, 0.0), played: -9.0, tapped: -9.0, luck: 0x9e3779b9 ^ std::process::id(),
            #[cfg(debug_assertions)]
            fixed: None,
            #[cfg(debug_assertions)]
            paces: Vec::new(),
            #[cfg(debug_assertions)]
            back: None,
        };
        keep.iter().for_each(|(k, v)| me.kept(k, v));
        me.tick();
        me.wake();
        me.go();
        // сразу на месте, без выезда из случайного размера
        (me.w, me.tall, me.round, me.sat) = (Spring::at(me.w.to), Spring::at(me.tall.to), Spring::at(me.round.to), Spring::at(me.sat.to));
        me
    }

    /// Случайное число от 0 до 1.
    fn luck(&mut self) -> f32 {
        lucky(&mut self.luck)
    }

    fn time(&self) -> Moment {
        #[cfg(debug_assertions)]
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
                Due::Blink => self.blink(),
                Due::Nap if self.hover || self.hearing => self.wake(),
                Due::Nap => {
                    self.pet.sleep(self.now, true);
                    self.pet.look(self.now, 0.0, 0.0);
                    self.never(Due::Blink);
                }
                Due::Look => self.pet.look(self.now, 0.0, 0.0),
                Due::Joy => {}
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
        let (timing, music) = (self.timer.is_some(), self.alive && self.timer.is_none());
        self.scene = if self.hover { Scene::Peek } else { Scene::Idle };
        let pet = self.pet_on as u8 as f32;
        let (w, h, round) = match self.scene {
            Scene::Idle if timing => (176.0 + 18.0 * pet, 34.0, 17.0),
            Scene::Idle if music => (152.0 + 18.0 * pet, 34.0, 17.0),
            Scene::Idle => (124.0 + 16.0 * pet, 34.0, 17.0),
            Scene::Peek if timing => (288.0 + 32.0 * pet, 40.0, 20.0),
            Scene::Peek => (268.0 + 32.0 * pet, 40.0, 20.0),
        };
        self.idle.show(now, self.scene == Scene::Idle, still);
        self.peek.show(now, self.scene == Scene::Peek, still);
        let out = if timing && self.alive { 100.0 } else { 0.0 };
        if (self.w.to, self.tall.to, self.sat.to) != (w, h, out) {
            if (self.w.to, self.tall.to) != (w, h) {
                self.force = self.look.moves[(w * h <= self.w.to * self.tall.to) as usize];
            }
            (self.w.to, self.tall.to, self.round.to, self.sat.to) = (w, h, round, out);
            if still {
                (self.w, self.tall, self.round, self.sat) = (Spring::at(w), Spring::at(h), Spring::at(round), Spring::at(out));
            }
            self.tell_size();
        }
        let hearing = self.playing && music && self.scene == Scene::Idle;
        if hearing != self.hearing {
            self.hearing = hearing;
            (self.act)(json!({"t": "meter", "on": hearing}));
        }
        if !hearing {
            self.pet.sway = (0.0, 0.0);
        }
        self.settle();
        self.live = true;
    }

    /// Где островок ловит мышь.
    fn tell_size(&self) {
        (self.act)(json!({"t": "rect", "w": self.w.to, "h": self.tall.to, "right": if self.sat.to > 0.0 { 42 } else { 0 }, "open": false}));
    }

    /// Сажает питомца на его место. Место считаем от конечной ширины: сам островок ещё только растёт.
    fn settle(&mut self) {
        let clock = |me: &mut Isle, size| me.p.as_mut().map_or(36.0, |p| draw::wide(p, "00:00", size));
        let at = self.pet_on.then(|| match self.scene {
            Scene::Idle => {
                let art = if self.alive && self.timer.is_none() { 24.0 } else { 0.0 };
                (13.0 + art + clock(self, draw::CLOCK) + 6.0 + 12.0 - self.w.to / 2.0, 17.0, 24.0)
            }
            Scene::Peek => (16.0 + clock(self, draw::LARGE) + 7.0 + 14.0 - self.w.to / 2.0, 20.0, 28.0),
        });
        // на целой точке экрана рисунок резче
        let k = self.spot.scale;
        self.pet.sit(self.now, at.map(|(x, y, side)| ((x * k).round() / k, y, side)), self.still);
    }

    // ---------- показания ----------

    fn gauge(&mut self, id: &'static str, v: Option<f32>, c: Option<C>) {
        self.vals.retain(|g| g.0 != id);
        if let Some(v) = v {
            self.vals.push((id, Gauge { v, tone: c.unwrap_or_else(|| tone(id, v)) }));
        }
        self.main_ring();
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
        self.later(Due::Clock, 60.015 - t.sec as f64 - t.ms as f64 / 1000.0);
        self.live = true;
    }

    fn count(&mut self) {
        let Some(t) = self.timer else { return };
        let left = t.left(unix());
        if left <= 0.0 {
            self.timer = None;
            (self.act)(json!({"t": "keeps", "k": "timer", "v": null}));
            self.never(Due::Timer);
            return self.go();
        }
        let slow = !self.still;
        self.left.set(self.now, &span((left / 1000.0).ceil() as u64), slow);
        self.hand.go(self.now, (left / t.total * 100.0) as f32, if slow { TURN as f32 } else { 0.0 }, 0.0, OUT);
        if t.paused.is_none() {
            self.later(Due::Timer, (left % 1000.0 + 8.0) / 1000.0);
        }
        self.live = true;
    }

    fn set_timer(&mut self, t: Option<Timer>) {
        if self.timer.is_none() || t.is_none() {
            self.left = Roll::default();
            self.hand = Tw::at(100.0);
        }
        self.timer = t;
        self.never(Due::Timer);
        self.count();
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
        let level = |n: u64| [0, 12, 40, 100, 220].iter().filter(|l| n >= **l).count();
        let was = self.love.get(&self.pet.id).and_then(|v| v.as_u64()).unwrap_or(0);
        let new = (was + n).min(999);
        self.love.insert(self.pet.id.clone(), json!(new));
        (self.act)(json!({"t": "keeps", "k": "pet.love", "v": self.love}));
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
        if self.stroked.0 < 70.0 || self.now - self.played < 0.7 {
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
            self.pet.hearts(now, 1, &mut || lucky(luck));
        }
    }

    // ---------- мышь ----------

    fn hover(&mut self, on: bool) {
        if self.hover == on {
            return;
        }
        self.hover = on;
        if on && self.sys.is_object() {
            self.system(true);
        }
        if !on {
            self.lit.go(self.now, 0.0, 0.5, 0.0, EASE);
            self.pet.look(self.now, 0.0, 0.0);
        }
        self.go();
        if on {
            if !self.still {
                // лёгкий толчок навстречу курсору
                self.w.v += 420.0;
                self.tall.v += 130.0;
            }
            self.hop(6.0, 0.9);
        }
    }

    /// `x` от середины островка, `y` от его верха.
    fn moved(&mut self, x: f32, y: f32) {
        let was = std::mem::replace(&mut self.mouse, (x, y));
        if let Some(d) = &mut self.down {
            if !d.moved && (x - d.x).abs() >= 8.0 {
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
        if self.inside(x, y) {
            self.down = Some(Press { x, y, pet: self.pet.has(x, y), moved: false });
            if !self.still {
                self.press.go(self.now, 0.965, 0.12, 0.0, OUT);
            }
        } else if self.sat.to > 0.0 && (x - self.w.to / 2.0 - 25.0).hypot(y - 17.0) <= 17.0 {
            self.open("music");
        }
        self.live = true;
    }

    fn released(&mut self, x: f32, y: f32) {
        self.press.go(self.now, 1.0, 0.4, 0.0, OUT);
        self.live = true;
        let Some(d) = self.down.take() else { return };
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
                self.hop(6.0, 1.3);
            }
            return;
        }
        self.open(if self.timer.is_some() { "timer" } else if self.alive { "music" } else { "home" });
    }

    /// Нажатие прервали: мышь забрало другое окно.
    fn lost(&mut self) {
        if let Some(d) = self.down.take() {
            self.press.go(self.now, 1.0, 0.4, 0.0, OUT);
            if d.moved {
                (self.act)(json!({"t": "drag", "grab": d.x, "end": true}));
            }
            self.live = true;
        }
    }

    /// Раскрытого островка здесь ещё нет: просьбу слышит программа.
    fn open(&self, tab: &str) {
        (self.act)(json!({"t": "open", "tab": tab}));
    }

    // ---------- сообщения ----------

    fn kept(&mut self, k: &str, v: &Value) {
        match k {
            "look" => {
                self.look = Look::read(v);
                self.live = true;
            }
            "pet" => self.pet_on = v != false,
            "pet.id" => self.pet.dress(v.as_str().unwrap_or("cloud"), &self.pet.wear.clone()),
            "pet.wear" => self.pet.dress(&self.pet.id.clone(), v.as_str().unwrap_or("none")),
            "pet.love" => self.love = v.as_object().cloned().unwrap_or_default(),
            "rings" => {
                self.rings = v.as_array().map(|l| l.iter().filter_map(|i| i.as_str().map(String::from)).collect());
                self.main_ring();
            }
            "timer" => self.set_timer(Timer::read(v)),
            _ => return,
        }
        self.live = true;
    }

    fn heard(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().map(|v| v as f32);
        match v["t"].as_str().unwrap_or("") {
            "hover" => self.hover(v["on"] == true),
            "keeps" => {
                self.kept(v["k"].as_str().unwrap_or(""), &v["v"]);
                self.go();
            }
            "sys" => {
                self.sys = v.clone();
                self.system(self.hover);
            }
            "sense" => ["temp", "gpu", "fan", "vram", "disk"].into_iter().for_each(|id| self.gauge(id, n(id), None)),
            "mouse" if v["asleep"] != true => self.gauge("mouse", n("v"), (v["charging"] == true).then_some(GOOD)),
            "media" => self.music(v),
            "lvl" if self.playing => self.level(n("v").unwrap_or(0.0)),
            _ => {}
        }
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
        self.go();
    }

    /// Полоски: вверх быстро, вниз мягко. Подстраиваются под громкость, чтобы жили и на тихом звуке.
    fn level(&mut self, v: f32) {
        if self.still {
            return;
        }
        self.loud = (self.loud * 0.99).max(v).max(8.0);
        let x = v / self.loud;
        for (n, part) in [0.55, 0.8, 0.65, 0.45].into_iter().enumerate() {
            let to = 0.2 + 0.8 * x * x * (part + self.luck() * 0.45);
            let was = self.bars[n];
            self.bars[n] = if v > 0.0 { was + (to - was) * if to > was { 0.6 } else { 0.28 } } else { 0.2 };
        }
        let swing = (self.now / 0.33).sin() as f32;
        self.pet.sway = if v > 0.0 { (3.5 * self.bars[0], swing * 11.0 * self.bars[1]) } else { (0.0, 0.0) };
        self.live |= self.hearing;
    }

    /// Шаг на `dt` секунд. true, пока что-то движется.
    fn step(&mut self, dt: f32) -> bool {
        let now = self.now;
        let mut busy = false;
        for s in [&mut self.w, &mut self.tall, &mut self.round, &mut self.sat] {
            busy |= s.go(dt, self.force);
        }
        busy |= self.idle.busy(now) || self.peek.busy(now) || self.pet.busy(now);
        busy |= self.press.busy(now) || self.lit.busy(now);
        // цифрам и стрелке таймера хватает половины частоты быстрого экрана
        if let Some(p) = &mut self.p {
            p.pace = if busy { 1 } else { self.easy };
        }
        busy | self.clock.busy(now) | (self.timer.is_some() && (self.hand.busy(now) || self.left.busy(now)))
    }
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

    fn isle(keep: Value) -> Isle {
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

    #[test]
    fn spoiled() {
        // чужие числа в настройках не роняют и дают обычный вид
        let i = isle(json!({"look": {"bg": 77, "move": -1, "light": "x"}, "pet.id": 5, "rings": "нет", "timer": {"total": 0}}));
        assert_eq!(i.look, Look::read(&Value::Null));
        assert!(i.timer.is_none() && i.pet.id == "cloud");
    }
}
