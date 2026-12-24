//! Питомец на рабочем столе: бегает, танцует, палит вверх из игрушечного автомата, летает на шарике
//! и катается по волнам живых обоев. Здесь его жизнь: чем занят и где сейчас. Игрушки рисует `toys.rs`,
//! окно и мышь в `window.rs`. Сидит или спит: ни одного кадра.
use super::anim::*;
use super::pet::Pet;
use super::lucky;
use crate::paint::{r, Paint, C};
use crate::wall::sea::{self, Water};
use toys::{Bit, What};

mod toys;
mod window;
#[cfg(debug_assertions)]
pub use window::serve;
pub use window::{music, Host};

/// Сторона питомца в точках экрана.
pub const SIDE: f32 = 72.0;
/// Лист, на котором он нарисован, и где на листе его ноги. Лист ездит по экрану вместе с ним.
pub const SHEET: (f32, f32) = (380.0, 430.0);
pub const FEET: (f32, f32) = (190.0, 380.0);
/// Ближе к краю экрана не подходит.
const EDGE: f32 = 46.0;
/// Как быстро падает, точек в секунду за секунду.
const PULL: f32 = 2300.0;
/// На сколько столбцов делим экран, когда смотрим, где видно стол.
pub const COLS: u32 = 24;

/// Экран, по которому он гуляет, в точках от левого верхнего угла.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    pub wide: f32,
    pub tall: f32,
    /// Где пол: верх панели задач или низ экрана.
    pub floor: f32,
    /// Столбцы, где стол не закрыт окнами: у пола и посередине высоты.
    pub low: u32,
    pub high: u32,
}

/// Что вокруг в эту минуту.
#[derive(Default)]
pub struct Near {
    /// Курсор, пока он над столом.
    pub cursor: Option<(f32, f32)>,
    pub sea: Option<Water>,
    /// Играет музыка, и насколько громко: от 0 до 1.
    pub music: Option<f32>,
    pub night: bool,
    /// За компьютером давно никого.
    pub alone: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    Walk,
    Run,
    Chase,
    Dance,
    Gun,
    Balloon,
    Ride,
    Show,
    Nap,
}

impl Wish {
    /// Просьбы со страницы питомца.
    fn read(id: &str) -> Option<Wish> {
        Some(match id {
            "dance" => Wish::Dance,
            "gun" => Wish::Gun,
            "balloon" => Wish::Balloon,
            "ride" => Wish::Ride,
            "run" => Wish::Run,
            "show" => Wish::Show,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Deed {
    Sit,
    Nap,
    /// Идёт или бежит. `chase`: за курсором.
    Go { to: f32, fast: bool, chase: bool },
    Dance { long: f32 },
    /// `side`: в какую сторону смотрит автомат. `shot`: сколько уже выстрелил.
    Gun { side: f32, shot: u32 },
    Balloon { up: f32, way: f32, long: f32 },
    Ride { row: usize, way: f32, till: f64, left: u8 },
    Leap { from: (f32, f32), size: f32, long: f32, high: f32, roll: f32, goal: Goal },
    Fall,
    /// Номер самого питомца: ждём, пока закончит.
    Act { long: f32 },
    /// Держат мышью: `grab` от курсора до ног.
    Held { grab: (f32, f32) },
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Goal {
    Floor(f32),
    Wave { row: usize, x: f32, way: f32, left: u8 },
}

/// Стрельба: достаёт, поднимает, три очереди по пять, убирает.
const DRAW: f32 = 0.35;
const READY: f32 = 0.9;
const BURSTS: u32 = 3;
const EACH: u32 = 5;
const GAP: f32 = 0.085;
const CYCLE: f32 = GAP * EACH as f32 + 0.45;
const EMPTY: f32 = READY + CYCLE * BURSTS as f32;
const PUT: f32 = 0.6;

/// Сколько выстрелов сделано через `t` секунд от начала сценки.
fn shots(t: f32) -> u32 {
    let t = t - READY;
    if t < 0.0 {
        return 0;
    }
    let n = (t / CYCLE) as u32;
    if n >= BURSTS { BURSTS * EACH } else { n * EACH + (((t - n as f32 * CYCLE) / GAP) as u32 + 1).min(EACH) }
}

/// Когда был выстрел номер `n`, считая с единицы.
fn fired(n: u32) -> f32 {
    let n = n.max(1) - 1;
    READY + (n / EACH) as f32 * CYCLE + (n % EACH) as f32 * GAP
}

/// Автомат через `t` секунд: насколько виден и куда смотрит, в градусах от горизонта вверх.
fn aim(t: f32) -> (f32, f32) {
    let seen = bend([0.3, 1.5, 0.4, 1.0], t / DRAW) * (1.0 - bend(EASE_IN, (t - EMPTY - PUT + 0.25) / 0.25));
    let up = bend(OUT, (t - DRAW) / (READY - DRAW)) * (1.0 - bend(EASE_BOTH, (t - EMPTY) / 0.35));
    (seen.max(0.0), 8.0 + (72.0 + 7.0 * (t * 2.6).sin()) * up)
}

/// Как долго надувает шарик.
const BLOW: f32 = 0.9;

pub struct Life {
    pub pet: Pet,
    now: f64,
    luck: u32,
    pub room: Room,
    /// Ноги.
    pub at: (f32, f32),
    v: (f32, f32),
    deed: Deed,
    since: f64,
    pose: Pose,
    /// Дальние волны мельче, и он на них тоже.
    size: f32,
    tilt: f32,
    turn: f32,
    /// Мягкость: приседает после прыжка и выпрямляется, как на пружине.
    soft: (f32, f32),
    stride: f32,
    bits: Vec<Bit>,
    /// Когда следующее дело, когда моргнуть, когда сыпать брызги и ноты.
    next: f64,
    wink: f64,
    drip: f64,
    wish: Option<Wish>,
    last: Option<Wish>,
    /// Сколько дел подряд без сна.
    tired: f32,
    /// Анимации в Windows выключены: сам не ходит.
    pub still: bool,
    beat: f32,
    /// Громкость на виду: сгладили, чтобы не дёргался.
    loud: f32,
}

impl Life {
    pub fn new(room: Room, seed: u32) -> Life {
        Life {
            pet: Pet::new("cloud", "none"), now: 0.0, luck: seed | 1, room, at: (room.wide / 2.0, room.floor), v: (0.0, 0.0), deed: Deed::Sit, since: 0.0, pose: REST, size: 1.0, tilt: 0.0, turn: 0.0,
            soft: (0.0, 0.0), stride: 0.0, bits: Vec::new(), next: 2.0, wink: 3.0, drip: 0.0, wish: None, last: None, tired: 0.0, still: false, beat: 0.0, loud: 0.0,
        }
    }

    fn luck(&mut self) -> f32 {
        lucky(&mut self.luck)
    }

    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.luck()
    }

    /// Сколько секунд идёт это дело.
    fn t(&self) -> f32 {
        (self.now - self.since) as f32
    }

    /// Экран поменялся: за его край не выходит.
    pub fn settle(&mut self, room: Room) {
        self.room = room;
        self.at.0 = self.at.0.clamp(0.0, room.wide);
    }

    /// Выпрыгивает из островка: `x` его середина.
    pub fn arrive(&mut self, now: f64, x: f32) {
        self.now = now;
        self.bits.clear();
        (self.soft, self.tilt, self.turn, self.size) = ((0.0, 0.0), 0.0, 0.0, 1.0);
        self.pet.sleep(now, false);
        self.pet.sit(now, Some((0.0, -12.16 * SIDE / 32.0, SIDE)), true);
        let x = x.clamp(EDGE, (self.room.wide - EDGE).max(EDGE));
        if self.still {
            self.at = (x, self.room.floor);
            return self.begin(Deed::Sit);
        }
        self.pet.appear(now);
        let side = if self.luck() < 0.5 { -1.0 } else { 1.0 };
        (self.at, self.v) = ((x, 78.0), (side * self.between(90.0, 260.0), -160.0));
        self.begin(Deed::Fall);
    }

    /// Возвращается в островок: ныряет вниз и гаснет.
    pub fn leave(&mut self, now: f64) {
        self.now = now;
        self.begin(Deed::Sit);
        self.next = f64::MAX;
        self.pet.sit(now, None, self.still);
    }

    /// Просьба со страницы питомца или щелчком.
    pub fn ask(&mut self, id: &str) {
        self.wish = Wish::read(id);
        if matches!(self.deed, Deed::Sit | Deed::Nap | Deed::Go { .. } | Deed::Dance { .. } | Deed::Act { .. }) {
            self.rest(0.0);
        }
    }

    fn begin(&mut self, d: Deed) {
        if self.deed == Deed::Nap && d != Deed::Nap {
            self.pet.sleep(self.now, false);
        }
        (self.deed, self.since) = (d, self.now);
        self.pose = REST;
    }

    /// Дело кончилось: посидеть `long` секунд.
    fn rest(&mut self, long: f32) {
        self.begin(Deed::Sit);
        self.v = (0.0, 0.0);
        self.next = self.now + long as f64;
        self.wink = self.now + self.between(1.5, 5.0) as f64;
        self.pet.look(self.now, 0.0, 0.0);
    }

    fn done(&mut self) {
        self.tired += 1.0;
        // о чём-то попросили, пока был занят: не тянет
        let long = if self.wish.is_some() { 0.3 } else { self.between(5.0, 13.0) };
        self.rest(long);
    }

    /// Есть ли смысл рисовать его здесь: не закрыт ли стол окном.
    fn open(&self, mask: u32, x: f32) -> bool {
        let n = (x / self.room.wide * COLS as f32).clamp(0.0, COLS as f32 - 1.0) as u32;
        mask >> n & 1 == 1
    }

    pub fn hidden(&self) -> bool {
        let r = &self.room;
        !self.open(if self.at.1 > r.floor - r.tall * 0.25 { r.low } else { r.high }, self.at.0)
    }

    /// Где-нибудь на виду, не ближе `far`.
    fn spot(&mut self, far: f32) -> Option<f32> {
        (0..14).find_map(|_| {
            let x = self.between(EDGE, (self.room.wide - EDGE).max(EDGE + 1.0));
            ((x - self.at.0).abs() > far && self.open(self.room.low, x)).then_some(x)
        })
    }

    // ---------- что делать дальше ----------

    fn start(&mut self, w: Wish, near: &Near) -> Option<Deed> {
        self.last = Some(w);
        let side = if self.at.0 > self.room.wide / 2.0 { -1.0 } else { 1.0 };
        Some(match w {
            Wish::Walk => Deed::Go { to: self.spot(60.0)?, fast: false, chase: false },
            Wish::Run => Deed::Go { to: self.spot(self.room.wide * 0.3)?, fast: true, chase: false },
            Wish::Chase => Deed::Go { to: near.cursor?.0, fast: true, chase: true },
            Wish::Dance => Deed::Dance { long: if near.music.is_some() { self.between(12.0, 20.0) } else { self.between(5.0, 8.0) } },
            Wish::Gun => Deed::Gun { side, shot: 0 },
            Wish::Balloon => {
                let up = self.between(0.3, 0.55) * self.room.floor;
                Deed::Balloon { up, way: side * self.between(14.0, 34.0), long: self.between(8.0, 12.0) }
            }
            Wish::Ride => {
                near.sea.as_ref()?;
                let row = self.wave(None)?;
                let x = (self.at.0 + side * 220.0).clamp(EDGE * 2.0, (self.room.wide - EDGE * 2.0).max(EDGE * 2.0));
                let left = 2 + (self.luck() * 4.0) as u8;
                self.leap(Goal::Wave { row, x, way: side, left }, 0.0)
            }
            Wish::Show => {
                let (now, luck) = (self.now, &mut self.luck);
                self.pet.joy = now + 1.5;
                self.pet.show(now, &mut || lucky(luck));
                Deed::Act { long: 1.7 }
            }
            Wish::Nap => {
                self.tired = 0.0;
                self.pet.sleep(self.now, true);
                self.next = self.now + self.between(60.0, 180.0) as f64;
                Deed::Nap
            }
        })
    }

    /// Линия моря, на которой его видно целиком; `from`: соседняя с этой.
    fn wave(&mut self, from: Option<usize>) -> Option<usize> {
        let (tall, floor) = (self.room.tall, self.room.floor);
        let fits = |n: &usize| {
            let y = Water::calm(*n, tall);
            y > tall * 0.36 && y < floor - 60.0
        };
        let all: Vec<usize> = (0..sea::ROWS).filter(fits).filter(|n| from.is_none_or(|f| (2..=6).contains(&n.abs_diff(f)))).collect();
        let n = (self.luck() * all.len() as f32) as usize;
        all.get(n).copied()
    }

    fn leap(&self, goal: Goal, roll: f32) -> Deed {
        let to = match goal {
            Goal::Floor(x) => (x, self.room.floor),
            Goal::Wave { row, x, .. } => (x, Water::calm(row, self.room.tall)),
        };
        let far = (to.0 - self.at.0).hypot(to.1 - self.at.1);
        Deed::Leap { from: self.at, size: self.size, long: (0.5 + far / 1100.0).min(1.05), high: 70.0 + (far * 0.22).min(110.0), roll, goal }
    }

    fn choose(&mut self, near: &Near) -> Deed {
        if self.still {
            self.next = f64::MAX;
            return Deed::Sit;
        }
        if let Some(d) = self.wish.take().and_then(|w| self.start(w, near)) {
            return d;
        }
        // стоит за чужим окном: выходит на вид
        if self.hidden() {
            let own = self.at.0;
            let step = self.room.wide / COLS as f32;
            let out = (0..COLS).filter(|n| self.room.low >> n & 1 == 1).map(|n| (n as f32 + 0.5) * step).min_by(|a, b| (a - own).abs().total_cmp(&(b - own).abs()));
            if let Some(x) = out {
                return Deed::Go { to: x.clamp(EDGE, (self.room.wide - EDGE).max(EDGE)), fast: true, chase: false };
            }
        }
        let close = near.cursor.is_some_and(|c| c.1 > self.room.floor - 320.0 && (c.0 - self.at.0).abs() > 120.0);
        let seen = self.room.high.count_ones() as f32 / COLS as f32;
        let list = [
            (Wish::Walk, 3.0),
            (Wish::Run, 2.2),
            (Wish::Chase, if close { 3.0 } else { 0.0 }),
            (Wish::Dance, if near.music.is_some() { 7.0 } else { 1.2 }),
            (Wish::Gun, 1.3),
            (Wish::Balloon, if seen > 0.5 { 1.1 } else { 0.0 }),
            (Wish::Ride, if near.sea.is_some() && seen > 0.5 { 3.2 } else { 0.0 }),
            (Wish::Show, 1.6),
            (Wish::Nap, (self.tired - 5.0).max(0.0) * 0.8 + if near.night { 6.0 } else { 0.0 }),
        ];
        let last = self.last;
        let list = list.map(|(w, k)| (w, if last == Some(w) && w != Wish::Dance { 0.0 } else { k }));
        let mut n = self.luck() * list.iter().map(|l| l.1).sum::<f32>();
        let pick = list.iter().find(|l| {
            n -= l.1;
            n < 0.0
        });
        pick.and_then(|l| self.start(l.0, near)).unwrap_or(Deed::Act { long: 0.1 })
    }

    // ---------- время идёт ----------

    /// Когда проснуться самому.
    pub fn next(&self) -> f64 {
        match self.deed {
            Deed::Nap => self.next,
            _ => self.next.min(self.wink),
        }
    }

    /// Ему сейчас нужна громкость музыки.
    pub fn listens(&self) -> bool {
        matches!(self.deed, Deed::Dance { .. })
    }

    /// Шаг времени. true: ещё движется, нужен следующий кадр.
    pub fn step(&mut self, now: f64, dt: f32, near: &Near) -> bool {
        self.now = now;
        let floor = self.room.floor;
        let rolls = matches!(self.deed, Deed::Fall | Deed::Held { .. } | Deed::Ride { .. } | Deed::Leap { .. });
        if !rolls {
            self.tilt *= (-14.0 * dt).exp();
            self.size += (1.0 - self.size) * (1.0 - (-10.0 * dt).exp());
            if self.tilt.abs() < 0.1 {
                self.tilt = 0.0;
            }
        }
        let live = match self.deed {
            Deed::Sit => self.sit(near),
            Deed::Nap => {
                if near.alone {
                    self.next = now + 2.0;
                } else if now >= self.next {
                    self.pet.hop(now, 9.0);
                    self.pet.sleep(now, false);
                    self.begin(Deed::Act { long: 0.7 });
                }
                // первое время сопит, потом замирает совсем
                if self.t() < 6.0 && now >= self.drip {
                    self.drip = now + 1.5;
                    self.bit(What::Snore, (SIDE * 0.3, -SIDE * 0.8), (14.0, -26.0), 1.4, 1.0, 0xffffffcc);
                }
                self.t() < 6.0
            }
            Deed::Go { to, fast, chase } => self.go(to, fast, chase, dt, near),
            Deed::Dance { long } => self.dance(long, dt, near),
            Deed::Gun { side, shot } => self.shoot(side, shot),
            Deed::Balloon { up, way, long } => self.fly(up, way, long, dt),
            Deed::Ride { row, way, till, left } => self.ride(row, way, till, left, dt, near),
            Deed::Leap { from, size, long, high, roll, goal } => self.jump(from, size, long, high, roll, goal, near),
            Deed::Fall => self.fall(dt),
            Deed::Act { long } => {
                if self.t() >= long {
                    self.done();
                }
                true
            }
            Deed::Held { .. } => true,
        };
        // пол поднялся или опустился: панель задач показали или убрали
        if matches!(self.deed, Deed::Sit | Deed::Nap | Deed::Go { .. } | Deed::Dance { .. } | Deed::Gun { .. } | Deed::Act { .. }) && self.at.1 != floor {
            if self.still || self.at.1 > floor {
                self.at.1 = floor;
            } else {
                self.begin(Deed::Fall);
            }
        }
        let (mut left, soft) = (dt, self.soft);
        while left > 0.0 && soft != (0.0, 0.0) {
            let h = left.min(0.004);
            self.soft.1 += (-520.0 * self.soft.0 - 17.0 * self.soft.1) * h;
            self.soft.0 += self.soft.1 * h;
            left -= 0.004;
        }
        if self.soft.0.abs() < 0.002 && self.soft.1.abs() < 0.04 {
            self.soft = (0.0, 0.0);
        }
        self.bits.retain_mut(|b| b.step(now, dt, floor));
        self.pet.busy(now) | live | (self.soft != (0.0, 0.0)) | !self.bits.is_empty() | (self.tilt != 0.0) | ((self.size - 1.0).abs() > 0.004)
    }

    fn sit(&mut self, near: &Near) -> bool {
        let now = self.now;
        // смотрит на курсор, если тот рядом; взгляд ступеньками, чтобы не рисовать кадр на каждое движение мыши
        let (x, y) = near.cursor.map_or((0.0, 0.0), |c| (c.0 - self.at.0, c.1 - self.at.1 + SIDE * 0.5));
        let far = x.hypot(y);
        let step = |v: f32, k: f32| if !(1.0..=420.0).contains(&far) { 0.0 } else { (v / far * 2.0).round() / 2.0 * k };
        if !self.still {
            self.pet.look(now, step(x, 2.2), step(y, 1.6));
        }
        if near.alone && self.next < f64::MAX && !self.still {
            let d = self.start(Wish::Nap, near).unwrap_or(Deed::Sit);
            self.begin(d);
            return true;
        }
        if now >= self.wink {
            let times = if self.luck() < 0.25 { 2 } else { 1 };
            if !self.still {
                self.pet.blink(now, times);
                if self.luck() < 0.4 {
                    self.pet.wiggle(now, 1);
                }
            }
            self.wink = if self.still { f64::MAX } else { now + self.between(2.5, 7.0) as f64 };
        }
        if now >= self.next {
            let d = self.choose(near);
            if d != Deed::Sit {
                self.begin(d);
                return true;
            }
        }
        false
    }

    fn go(&mut self, to: f32, fast: bool, chase: bool, dt: f32, near: &Near) -> bool {
        let edge = (self.room.wide - EDGE).max(EDGE);
        let mut to = to;
        if chase {
            match near.cursor.filter(|_| self.t() < 7.0) {
                Some(c) => to = c.0.clamp(EDGE, edge),
                None => {
                    self.done();
                    return true;
                }
            }
            self.deed = Deed::Go { to, fast, chase };
        }
        let gap = to - self.at.0;
        let (top, near_by, long, high) = if fast { (290.0, 80.0, 64.0, 15.0) } else { (78.0, 20.0, 19.0, 3.4) };
        let want = gap.signum() * top * (gap.abs() / near_by).clamp(0.22, 1.0);
        self.v.0 += (want - self.v.0) * (1.0 - (-6.5 * dt).exp());
        self.at.0 = (self.at.0 + self.v.0 * dt).clamp(EDGE.min(self.at.0), edge.max(self.at.0));
        let (k, was) = ((self.v.0.abs() / top).min(1.0), self.stride);
        self.stride += self.v.0.abs() * dt / long;
        let f = self.stride.fract();
        let lean = self.v.0 / top;
        let press = 0.09 * (f * std::f32::consts::TAU).cos() * k;
        self.pose = Pose {
            y: -4.0 * f * (1.0 - f) * high * k,
            turn: if fast { 9.0 * lean } else { 5.5 * k * (self.stride * std::f32::consts::PI).sin() },
            sx: 1.0 + press * if fast { 1.0 } else { 0.3 },
            sy: 1.0 - press * if fast { 1.0 } else { 0.3 },
            ..REST
        };
        self.pet.look(self.now, gap.signum() * 2.2, 0.0);
        if fast && was as u32 != self.stride as u32 && k > 0.5 {
            self.dust(1, -self.v.0 * 0.2);
        }
        if gap.abs() < if chase { 26.0 } else { 3.0 } {
            if fast {
                // тормозит с пылью
                self.tilt = -7.0 * lean;
                self.dust(3, self.v.0 * 0.5);
                self.soft.1 += 2.2;
            }
            if chase {
                let (now, luck) = (self.now, &mut self.luck);
                self.pet.joy = now + 1.2;
                self.pet.hop(now, 16.0);
                self.pet.hearts(now, 3, &mut || lucky(luck));
                self.tired += 1.0;
                self.begin(Deed::Act { long: 0.9 });
            } else {
                self.done();
            }
        }
        true
    }

    fn dance(&mut self, long: f32, dt: f32, near: &Near) -> bool {
        use std::f32::consts::{PI, TAU};
        let (t, own) = (self.t(), near.music.is_none());
        let loud = near.music.unwrap_or(0.75).clamp(0.0, 1.0);
        self.loud += (loud - self.loud) * (1.0 - (-9.0 * dt).exp());
        // вход и выход плавные
        let k = (t / 0.4).min(1.0) * ((long - t) / 0.4).clamp(0.0, 1.0) * (0.35 + 0.65 * self.loud);
        let was = self.beat;
        self.beat += dt * 2.0;
        let (b, f) = (self.beat, self.beat.fract());
        let bar = b % 8.0;
        // в конце каждых восьми долей крутится
        let spin = if bar >= 7.0 { (f * TAU).cos() } else { 1.0 };
        let press = 0.10 * k * (f * TAU).cos();
        self.pose = Pose {
            x: 17.0 * k * (b * PI / 2.0).sin(),
            y: -(b * PI).sin().abs() * 10.0 * k,
            turn: 13.0 * k * (b * PI).sin(),
            sx: spin.signum() * spin.abs().max(0.12) * (1.0 + press),
            sy: 1.0 - press,
            seen: 1.0,
        };
        self.pet.joy = self.now + 0.3;
        if was as u32 != b as u32 {
            self.pet.wiggle(self.now, 1);
            let (side, c) = (self.between(-0.7, 0.7), toys::PARTY[(b as usize) % toys::PARTY.len()]);
            let size = self.between(0.8, 1.2);
            self.bit(What::Note, (side * SIDE, -SIDE * 0.75), (side * 40.0, -58.0), 1.5, size, c);
        }
        if t >= long || !own && self.loud < 0.02 && t > 3.0 {
            self.done();
        }
        true
    }

    fn shoot(&mut self, side: f32, shot: u32) -> bool {
        let (t, (_, up)) = (self.t(), aim(self.t()));
        self.pet.look(self.now, side * 1.2, -1.8 * ((t - DRAW) / 0.4).clamp(0.0, 1.0));
        let all = shots(t);
        for n in shot..all {
            let (at, (dx, dy)) = toys::muzzle(side, up);
            self.bit(What::Flash, (at.0 + dx * 8.0, at.1 + dy * 8.0), (0.0, 0.0), 0.09, 1.0, 0xffe27aff);
            let (wild, tint) = (self.between(-60.0, 60.0), toys::PARTY[n as usize % toys::PARTY.len()]);
            let last = n % EACH == EACH - 1;
            let speed = if last { 640.0 } else { self.between(760.0, 880.0) };
            let v = (dx * speed + wild, dy * speed);
            // последний в очереди: хлопушка. Остальные: пробки и звёздочки
            let (what, long) = if last { (What::Rocket, 0.42) } else if n % 2 == 0 { (What::Cork, 2.4) } else { (What::Star, 0.8) };
            self.bit(what, at, v, long, 1.0, tint);
            self.soft.1 += 1.1;
            self.tilt = -side * 3.0;
        }
        self.deed = Deed::Gun { side, shot: all };
        let gone: Vec<(f32, f32)> = self.bits.iter().filter(|b| b.what == What::Rocket && self.now + 0.02 >= b.end()).map(|b| b.at).collect();
        self.bits.retain(|b| b.what != What::Rocket || self.now + 0.02 < b.end());
        for at in gone {
            self.burst(at, 26);
        }
        if t >= EMPTY + PUT {
            let (now, luck) = (self.now, &mut self.luck);
            self.pet.joy = now + 1.4;
            self.pet.hop(now, 14.0);
            self.pet.cheer(now, &mut || lucky(luck));
            self.tired += 1.0;
            self.begin(Deed::Act { long: 1.0 });
        }
        true
    }

    fn fly(&mut self, up: f32, way: f32, long: f32, dt: f32) -> bool {
        let t = self.t() - BLOW;
        self.pet.look(self.now, 0.0, -1.8);
        if t < 0.0 {
            return true;
        }
        let high = self.room.floor - self.at.1;
        // отрывается плавно и наверху зависает
        let v = -78.0 * (t / 0.9).min(1.0) * ((up - high) / 70.0).clamp(0.0, 1.0) + 7.0 * (t * 1.9).sin();
        self.at.1 = (self.at.1 + v * dt).min(self.room.floor);
        self.v.0 = way * (t / 1.2).min(1.0) + 16.0 * (t * 1.2).cos();
        self.at.0 = (self.at.0 + self.v.0 * dt).clamp(EDGE, (self.room.wide - EDGE).max(EDGE));
        self.pose = Pose { turn: 7.0 * (t * 1.5).sin() * (t / 0.9).min(1.0), ..REST };
        if t >= long {
            self.pop();
        }
        true
    }

    /// Шарик лопнул.
    fn pop(&mut self) {
        let at = toys::BALLOON;
        for n in 0..14 {
            let a = n as f32 / 14.0 * std::f32::consts::TAU;
            let speed = self.between(120.0, 300.0);
            let size = self.between(0.7, 1.3);
            self.bit(What::Scrap, at, (a.cos() * speed, a.sin() * speed), 0.9, size, toys::RED);
        }
        self.bit(What::Flash, at, (0.0, 0.0), 0.14, 2.2, 0xffffffff);
        self.v = (self.v.0, -40.0);
        self.pet.look(self.now, 0.0, 1.8);
        self.begin(Deed::Fall);
    }

    fn ride(&mut self, row: usize, way: f32, till: f64, left: u8, dt: f32, near: &Near) -> bool {
        let edge = EDGE * 1.6;
        let Some(sea) = &near.sea else {
            // обои сменили или закрыли: назад на берег
            let to = self.leap(Goal::Floor(self.at.0), 0.0);
            self.begin(to);
            return true;
        };
        let (y, slope) = sea.wave(row, self.at.0, self.room.tall);
        // под горку быстрее
        let want = way * 125.0 + slope * 420.0;
        self.v.0 += (want - self.v.0) * (1.0 - (-2.6 * dt).exp());
        self.at.0 += self.v.0 * dt;
        let mut way = way;
        if self.at.0 < edge && way < 0.0 || self.at.0 > self.room.wide - edge && way > 0.0 {
            way = -way;
            self.soft.1 += 3.0;
            self.splash(5, 0.7);
        }
        self.at = (self.at.0.clamp(EDGE.min(self.room.wide), (self.room.wide - EDGE).max(EDGE)), y);
        self.size = toys::depth(sea::near(row));
        let lean = slope.atan().to_degrees();
        self.tilt += (lean - self.tilt) * (1.0 - (-14.0 * dt).exp());
        // держит равновесие
        self.pose = Pose { turn: 4.0 * (self.t() * 3.1).sin() + 5.0 * self.v.0 / 200.0, y: -toys::BOARD, ..REST };
        self.pet.look(self.now, way * 2.2, 0.4);
        if self.now >= self.drip {
            self.drip = self.now + 0.05;
            let (vx, up, size) = (-self.v.0 * 0.3 + self.between(-20.0, 20.0), self.between(40.0, 130.0), self.between(0.5, 1.0));
            self.bit(What::Drop, (-way * 38.0 * self.size, -2.0), (vx, -up), 0.55, size * self.size, 0xd8e6ffcc);
        }
        self.deed = Deed::Ride { row, way, till, left };
        if self.now >= till {
            let x = self.at.0 + way * 170.0;
            let turned = (edge..self.room.wide - edge).contains(&x);
            let x = if turned { x } else { self.at.0 - way * 150.0 };
            let next = if left > 0 { self.wave(Some(row)) } else { None };
            let goal = next.map_or(Goal::Floor(x), |row| Goal::Wave { row, x, way: if turned { way } else { -way }, left: left - 1 });
            let roll = if self.luck() < 0.6 { 360.0 * way } else { 0.0 };
            self.splash(6, 0.8);
            let d = self.leap(goal, roll);
            self.begin(d);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn jump(&mut self, from: (f32, f32), size: f32, long: f32, high: f32, roll: f32, goal: Goal, near: &Near) -> bool {
        let k = self.t() / long;
        let (to, big, lean) = match goal {
            Goal::Floor(x) => ((x, self.room.floor), 1.0, 0.0),
            Goal::Wave { row, x, .. } => match &near.sea {
                Some(s) => {
                    let (y, slope) = s.wave(row, x, self.room.tall);
                    ((x, y), toys::depth(sea::near(row)), slope.atan().to_degrees())
                }
                // пока летел, волны кончились
                None => ((x, Water::calm(row, self.room.tall)), 1.0, 0.0),
            },
        };
        if k >= 1.0 {
            self.at = (to.0.clamp(EDGE, (self.room.wide - EDGE).max(EDGE)), to.1);
            (self.tilt, self.size) = (lean, big);
            match goal {
                Goal::Wave { .. } if near.sea.is_none() => {
                    self.v = (0.0, 0.0);
                    self.begin(Deed::Fall);
                }
                Goal::Wave { row, way, left, .. } => {
                    self.v.0 = way * 90.0;
                    self.soft.1 += 4.5;
                    self.splash(12, 1.0);
                    self.pet.joy = self.now + 1.0;
                    let till = self.now + self.between(2.4, 4.0) as f64;
                    self.begin(Deed::Ride { row, way, till, left });
                }
                Goal::Floor(_) => self.land(900.0),
            }
            return true;
        }
        let m = |a: f32, b: f32| a + (b - a) * k;
        self.at = (m(from.0, to.0), m(from.1, to.1) - 4.0 * high * k * (1.0 - k));
        self.size = m(size, big);
        self.tilt = roll * bend(EASE_BOTH, k) + lean * k;
        let stretch = 0.10 * (k * std::f32::consts::PI).sin();
        self.pose = Pose { sx: 1.0 - stretch, sy: 1.0 + stretch, y: -toys::BOARD * self.boarded(), ..REST };
        true
    }

    /// Насколько под ним доска: появляется в первом прыжке и исчезает в последнем.
    fn boarded(&self) -> f32 {
        match self.deed {
            Deed::Ride { .. } => 1.0,
            Deed::Leap { from, long, goal, .. } => {
                let (k, sea) = ((self.t() / long).clamp(0.0, 1.0), from.1 < self.room.floor - 1.0);
                match goal {
                    Goal::Wave { .. } if sea => 1.0,
                    Goal::Wave { .. } => (k / 0.5).min(1.0),
                    Goal::Floor(_) => 1.0 - (k / 0.5).min(1.0),
                }
            }
            _ => 0.0,
        }
    }

    fn fall(&mut self, dt: f32) -> bool {
        let edge = (self.room.wide - EDGE).max(EDGE);
        self.v.1 += PULL * dt;
        self.at = (self.at.0 + self.v.0 * dt, self.at.1 + self.v.1 * dt);
        if self.at.0 < EDGE && self.v.0 < 0.0 || self.at.0 > edge && self.v.0 > 0.0 {
            self.v.0 *= -0.6;
            self.turn *= -0.6;
        }
        self.at.0 = self.at.0.clamp(EDGE, edge);
        self.tilt += self.v.0 * 0.45 * dt;
        let stretch = (self.v.1.abs() / 9000.0).min(0.16);
        self.pose = Pose { sx: 1.0 - stretch, sy: 1.0 + stretch, ..REST };
        if self.at.1 >= self.room.floor {
            self.at.1 = self.room.floor;
            let hit = self.v.1;
            self.tilt = (self.tilt + 180.0).rem_euclid(360.0) - 180.0;
            if hit > 430.0 {
                self.v = (self.v.0 * 0.62, -hit * 0.40);
                self.tilt *= 0.45;
                self.soft.1 += (hit / 260.0).min(7.5);
                self.dust((hit / 500.0).min(4.0) as u32 + 1, 0.0);
                if hit > 1500.0 {
                    let (now, luck) = (self.now, &mut self.luck);
                    self.pet.stars(now, 4, &mut || lucky(luck));
                }
            } else {
                self.land(hit);
            }
        }
        true
    }

    fn land(&mut self, hit: f32) {
        self.v = (0.0, 0.0);
        self.soft.1 += (hit / 200.0).clamp(1.0, 5.0);
        self.dust(2, 0.0);
        self.pet.look(self.now, 0.0, 0.0);
        self.tired += 0.5;
        self.begin(Deed::Act { long: 0.6 });
    }

    // ---------- мышь ----------

    /// Попал ли курсор в самого питомца.
    pub fn has(&self, (x, y): (f32, f32)) -> bool {
        let half = SIDE * 0.5 * self.size;
        let (dx, dy) = (x - self.at.0 - self.pose.x, y - self.at.1 - self.pose.y + half * 0.8);
        self.pet.on && dx.hypot(dy) < half * 1.08
    }

    /// Щелчок: погладили. На шарике он лопается.
    pub fn pat(&mut self) {
        let now = self.now;
        match self.deed {
            Deed::Balloon { .. } if self.t() > BLOW => return self.pop(),
            Deed::Sit | Deed::Nap | Deed::Act { .. } | Deed::Go { .. } => {
                self.begin(Deed::Act { long: 1.3 });
                self.v = (0.0, 0.0);
                if !self.still {
                    self.pet.hop(now, 12.0);
                    self.pet.wiggle(now, 2);
                }
            }
            _ => {}
        }
        self.pet.joy = now + 1.3;
        if !self.still {
            let luck = &mut self.luck;
            self.pet.hearts(now, 4, &mut || lucky(luck));
        }
    }

    /// Взяли мышью.
    pub fn grab(&mut self, (x, y): (f32, f32)) {
        if matches!(self.deed, Deed::Balloon { .. }) && self.t() > BLOW {
            self.pop();
        }
        self.pet.lift(self.now);
        (self.v, self.turn) = ((0.0, 0.0), 0.0);
        self.begin(Deed::Held { grab: (self.at.0 - x, self.at.1 - y) });
    }

    pub fn held(&self) -> bool {
        matches!(self.deed, Deed::Held { .. })
    }

    /// Несут за курсором: тянется следом и качается.
    pub fn carry(&mut self, (x, y): (f32, f32), dt: f32) {
        let Deed::Held { grab } = self.deed else { return };
        let to = ((x + grab.0).clamp(0.0, self.room.wide), (y + grab.1).min(self.room.floor + 4.0));
        let (was, mut left) = (self.at, dt);
        while left > 0.0 {
            let h = left.min(0.004);
            let k = 1.0 - (-26.0 * h).exp();
            let (dx, dy) = (to.0 - self.at.0, to.1 - self.at.1);
            self.at = (self.at.0 + dx * k, self.at.1 + dy * k);
            self.turn += (-190.0 * self.tilt - 9.0 * self.turn - (dx * 60.0).clamp(-5400.0, 5400.0)) * h;
            self.tilt = (self.tilt + self.turn * h).clamp(-38.0, 38.0);
            left -= 0.004;
        }
        if dt > 0.0 {
            // скорость руки: с ней он и полетит, когда отпустят
            let k = 1.0 - (-18.0 * dt).exp();
            let v = ((self.at.0 - was.0) / dt, (self.at.1 - was.1) / dt);
            self.v = (self.v.0 + (v.0 - self.v.0) * k, self.v.1 + (v.1 - self.v.1) * k);
        }
    }

    pub fn throw(&mut self) {
        if !self.held() {
            return;
        }
        self.pet.sit(self.now, Some((0.0, -12.16 * SIDE / 32.0, SIDE)), true);
        self.v = (self.v.0.clamp(-1700.0, 1700.0), self.v.1.clamp(-1900.0, 1200.0));
        if self.still {
            self.at.1 = self.room.floor;
            (self.tilt, self.size) = (0.0, 1.0);
            return self.rest(0.0);
        }
        self.begin(Deed::Fall);
    }

    // ---------- частицы ----------

    /// `at` от ног питомца.
    fn bit(&mut self, what: What, at: (f32, f32), v: (f32, f32), long: f32, size: f32, c: C) {
        if self.bits.len() < 220 {
            let (turn, spin) = (self.between(0.0, 360.0), self.between(-420.0, 420.0));
            self.bits.push(Bit { what, at: (self.at.0 + at.0, self.at.1 + at.1), v, turn, spin, born: self.now, long, size, c });
        }
    }

    fn dust(&mut self, n: u32, v: f32) {
        for _ in 0..n {
            let (x, vx, size) = (self.between(-16.0, 16.0), self.between(-34.0, 34.0), self.between(0.7, 1.3));
            self.bit(What::Dust, (x, -3.0), (v + vx, -16.0), 0.5, size, 0xffffff6e);
        }
    }

    fn splash(&mut self, n: u32, k: f32) {
        for i in 0..n {
            let a = (i as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let (up, size) = (self.between(120.0, 270.0) * k, self.between(0.7, 1.3) * self.size);
            self.bit(What::Drop, (a * 34.0 * self.size, -2.0), (a * 170.0 * k, -up * (1.0 - a * a * 0.5)), 0.7, size, 0xd8e6ffe0);
        }
    }

    /// Хлопушка: конфетти во все стороны из точки экрана.
    fn burst(&mut self, at: (f32, f32), n: usize) {
        let by = (at.0 - self.at.0, at.1 - self.at.1);
        self.bit(What::Flash, by, (0.0, 0.0), 0.16, 2.4, 0xfff6cfff);
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let (speed, long, size) = (self.between(110.0, 330.0), self.between(1.5, 2.6), self.between(0.8, 1.3));
            self.bit(What::Paper, by, (a.cos() * speed, a.sin() * speed - 40.0), long, size, toys::PARTY[i % toys::PARTY.len()]);
        }
    }

    // ---------- рисунок ----------

    /// Один кадр на листе: ноги питомца всегда в точке `FEET`.
    pub fn draw(&mut self, p: &mut Paint) {
        let (now, (fx, fy)) = (self.now, FEET);
        let up = (self.room.floor - self.at.1).max(0.0);
        let lift = up - self.pose.y;
        if up < 40.0 && self.pet.on {
            // тень: чем выше прыжок, тем она меньше и бледнее
            let k = (1.0 - lift / 90.0).clamp(0.0, 1.0);
            let (w, h) = (SIDE * 0.46 * (0.7 + 0.3 * k), 5.5);
            p.alpha = k;
            let y = fy + up + 1.0;
            p.light(r(fx + self.pose.x - w, y - h, w * 2.0, h * 2.0), 0.0, (fx + self.pose.x, y), (w, h), 0x0000007a);
            p.alpha = 1.0;
        }
        if let Deed::Dance { long } = self.deed {
            let k = (self.t() / 0.4).min(1.0) * ((long - self.t()) / 0.4).clamp(0.0, 1.0);
            toys::floor(p, FEET, self.beat, k * (0.45 + 0.55 * self.loud));
        }
        p.push(FEET, (self.size, self.size), (self.pose.x, 0.0));
        p.spin(FEET, self.tilt);
        let boarded = self.boarded();
        if boarded > 0.0 {
            toys::board(p, FEET, boarded, if self.v.0 < 0.0 { -1.0 } else { 1.0 });
        }
        if let Deed::Balloon { .. } = self.deed {
            toys::balloon(p, FEET, bend([0.3, 1.4, 0.5, 1.0], self.t() / BLOW), self.pose.turn, self.t());
        }
        let soft = self.soft.0.clamp(-0.4, 0.4);
        p.push(FEET, (1.0, 1.0), (0.0, self.pose.y));
        p.spin(FEET, self.pose.turn);
        p.push(FEET, (self.pose.sx * (1.0 + soft), self.pose.sy * (1.0 - soft)), (0.0, 0.0));
        self.pet.draw(p, now, fx, fy);
        p.pop();
        if let Deed::Gun { side, shot } = self.deed {
            let (seen, turn) = aim(self.t());
            let kick = if shot > 0 { (-(self.t() - fired(shot)) * 24.0).exp().min(1.0) } else { 0.0 };
            toys::gun(p, FEET, side, turn, seen, kick, self.pet.paw());
        }
        p.pop();
        p.pop();
        p.pop();
        p.pop();
        let by = (fx - self.at.0, fy - self.at.1);
        for b in &self.bits {
            b.draw(p, now, by);
        }
        p.alpha = 1.0;
    }

    #[cfg(debug_assertions)]
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({"deed": format!("{:?}", self.deed), "at": [self.at.0, self.at.1], "v": [self.v.0, self.v.1], "tilt": self.tilt, "size": self.size, "bits": self.bits.len(), "floor": self.room.floor, "low": self.room.low, "high": self.room.high})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room { wide: 1920.0, tall: 1080.0, floor: 1032.0, low: (1 << COLS) - 1, high: (1 << COLS) - 1 };

    fn near(t: f64, sea: bool, music: bool) -> Near {
        Near { sea: sea.then(|| Water::at(t as f32)), music: music.then_some(0.7), ..Default::default() }
    }

    /// Проживает `long` секунд, на каждом шаге зовёт `see`. Ответ: сколько из них рисовал.
    fn live(l: &mut Life, from: f64, long: f64, sea: bool, music: bool, mut see: impl FnMut(&Life)) -> f64 {
        let (mut t, mut drawn) = (from, 0.0);
        while t < from + long {
            let busy = l.step(t, 1.0 / 60.0, &near(t, sea, music));
            see(l);
            let dt = if busy { 1.0 / 60.0 } else { (l.next() - t).clamp(1.0 / 60.0, 0.5) };
            drawn += if busy { dt } else { 0.0 };
            t += dt;
        }
        drawn
    }

    #[test]
    fn burst() {
        // очередь: ровно пятнадцать выстрелов, и каждый в своё время
        assert_eq!([0.0, READY - 0.01, READY, READY + GAP * 4.01, READY + CYCLE - 0.01, READY + CYCLE, EMPTY + 1.0].map(shots), [0, 0, 1, 5, 5, 6, 15]);
        for n in 1..=BURSTS * EACH {
            assert_eq!((shots(fired(n) + 0.001), shots(fired(n) - 0.001)), (n, n - 1));
        }
        // ствол смотрит вверх всё время, пока стреляет, и в стороны не целится никогда
        for n in 0..200 {
            let t = READY + (EMPTY - READY) * n as f32 / 200.0;
            assert!((64.0..90.0).contains(&aim(t).1), "{t}: {:?}", aim(t));
        }
        for side in [-1.0, 1.0] {
            let ((x, y), (dx, dy)) = toys::muzzle(side, 80.0);
            assert!(y < -40.0 && x * side > 0.0 && x.abs() < 60.0 && dy < -0.9 && dx * side > 0.0, "{x} {y}");
        }
    }

    #[test]
    fn alone() {
        // час жизни с морем: всё перепробовал, за экран и под пол не вышел, больше половины времени не рисует
        let mut l = Life::new(ROOM, 7);
        l.arrive(0.0, 960.0);
        let mut seen = std::collections::HashSet::new();
        let (mut was, mut far) = (l.at, 0.0f32);
        let drawn = live(&mut l, 0.0, 3600.0, true, false, |l| {
            let kind = format!("{:?}", l.deed);
            seen.insert(kind.split([' ', '{']).next().unwrap().to_string());
            assert!((EDGE - 0.1..=1920.0 - EDGE + 0.1).contains(&l.at.0) && l.at.1 <= 1032.01 && l.at.1.is_finite(), "{:?} {:?}", l.at, l.deed);
            assert!(l.bits.len() <= 220 && l.size > 0.6 && l.size < 1.3, "{} {:?}", l.size, l.deed);
            far = far.max((l.at.0 - was.0).hypot(l.at.1 - was.1));
            was = l.at;
        });
        for d in ["Sit", "Nap", "Go", "Dance", "Gun", "Balloon", "Ride", "Leap", "Fall", "Act"] {
            assert!(seen.contains(d), "{d} {seen:?}");
        }
        assert!(far < 40.0, "нигде не перескакивает рывком: {far}");
        assert!(drawn < 3600.0 * 0.6, "{drawn}");
    }

    #[test]
    fn calm() {
        // спит и сидит без кадров: просыпается только сам, когда подошло время
        let mut l = Life::new(ROOM, 5);
        l.arrive(0.0, 600.0);
        l.still = true;
        l.arrive(0.0, 600.0);
        assert_eq!(l.at, (600.0, 1032.0));
        let mut t = 0.0;
        while l.step(t, 1.0 / 60.0, &Near::default()) {
            t += 1.0 / 60.0;
            assert!(t < 1.0, "успокаивается сразу");
        }
        for _ in 0..50 {
            t += 5.0;
            assert!(!l.step(t, 1.0 / 60.0, &Near::default()) && l.deed == Deed::Sit);
        }
        // за компьютером никого: засыпает и не просыпается, пока не вернутся
        let mut l = Life::new(ROOM, 5);
        l.arrive(0.0, 600.0);
        let away = Near { alone: true, ..Default::default() };
        let mut busy = 0;
        for n in 0..60 * 120 {
            busy += l.step(n as f64 / 60.0, 1.0 / 60.0, &away) as u32;
        }
        assert!(l.deed == Deed::Nap && busy < 60 * 14, "{:?} {busy}", l.deed);
    }

    #[test]
    fn rides() {
        let mut l = Life::new(ROOM, 11);
        l.arrive(0.0, 960.0);
        live(&mut l, 0.0, 4.0, true, false, |_| {});
        l.ask("ride");
        let (mut on, mut off) = (0, 0.0f32);
        live(&mut l, 4.0, 60.0, true, false, |l| {
            if let Deed::Ride { row, .. } = l.deed {
                on += 1;
                off = off.max((l.at.1 - Water::at(l.now as f32).wave(row, l.at.0, 1080.0).0).abs());
            }
        });
        assert!(on > 120 && off < 2.5, "стоит ровно на волне: {on} {off}");
        // волны пропали прямо под ним: спрыгивает на пол
        l.ask("ride");
        let mut t = 64.0;
        while !matches!(l.deed, Deed::Ride { .. }) {
            l.wish = Some(Wish::Ride);
            l.step(t, 1.0 / 60.0, &near(t, true, false));
            t += 1.0 / 60.0;
            assert!(t < 200.0);
        }
        l.wish = None;
        live(&mut l, t, 3.0, false, false, |_| {});
        assert_eq!(l.at.1, 1032.0);
        // попросили посреди танца: бросает его и берётся за автомат
        l.ask("dance");
        live(&mut l, t + 3.0, 1.0, false, false, |_| {});
        assert!(matches!(l.deed, Deed::Dance { .. }));
        l.ask("gun");
        live(&mut l, t + 4.0, 1.0, false, false, |_| {});
        assert!(matches!(l.deed, Deed::Gun { .. }), "{:?}", l.deed);
        live(&mut l, t + 5.0, 6.0, false, false, |_| {});
        t += 8.0;
        // без живых волн кататься не идёт
        l.ask("ride");
        live(&mut l, t + 3.0, 30.0, false, false, |l| assert!(!matches!(l.deed, Deed::Ride { .. })));
    }

    #[test]
    fn hands() {
        let mut l = Life::new(ROOM, 3);
        l.arrive(0.0, 960.0);
        live(&mut l, 0.0, 3.0, false, false, |_| {});
        let at = (l.at.0, l.at.1 - 30.0);
        assert!(l.has(at) && !l.has((at.0 + 90.0, at.1)));
        l.grab(at);
        let mut t = 3.0;
        for n in 0..30 {
            l.carry((at.0 + n as f32 * 14.0, at.1 - n as f32 * 12.0), 1.0 / 60.0);
            l.step(t, 1.0 / 60.0, &Near::default());
            t += 1.0 / 60.0;
        }
        assert!(l.held() && l.at.1 < 900.0 && l.tilt != 0.0);
        l.throw();
        let (from, mut top) = (l.at, l.at.1);
        live(&mut l, t, 5.0, false, false, |l| top = top.min(l.at.1));
        assert!(top < from.1 - 20.0, "летит дальше, куда кинули");
        assert!(l.at.1 == 1032.0 && l.tilt == 0.0 && l.at.0 > from.0, "{:?} {}", l.at, l.tilt);
        // погладили: сердечки и радость, а дело прервалось
        l.pat();
        assert!(l.pet.joy > l.now && matches!(l.deed, Deed::Act { .. }));
    }

    #[test]
    fn windows() {
        // стол виден только справа: идёт туда и там остаётся
        let mut l = Life::new(Room { low: 0b111 << 20, high: 0b111 << 20, ..ROOM }, 9);
        l.arrive(0.0, 300.0);
        live(&mut l, 0.0, 30.0, false, false, |_| {});
        let from = 1920.0 / COLS as f32 * 20.0;
        live(&mut l, 30.0, 300.0, false, false, |l| assert!(l.at.0 > from - 60.0, "{:?} {:?}", l.at, l.deed));
        // панель задач убрали: пол опустился, питомец на нём
        l.room.floor = 1080.0;
        live(&mut l, 330.0, 20.0, false, false, |_| {});
        assert!(l.at.1 == 1080.0 || !matches!(l.deed, Deed::Sit), "{:?} {:?}", l.at, l.deed);
    }
}
