//! Питомец. Рисунки лежат в `pets.json`: пути, цвета и какая часть чем двигает. Клетка 32 на 32, ноги у y=28.
use super::anim::*;
use crate::paint::{Ink, Paint, Stamp, C};
use serde_json::Value;
use std::sync::OnceLock;

mod study;
mod fox;
pub use study::TYPING;

/// Что с этой частью бывает.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    /// Открытые глаза: моргают, а когда питомец радуется или спит, их нет.
    Open,
    Smile,
    Shut,
    Mouth,
    Wag,
    Flap(f32),
    Bulb,
}

struct Part {
    d: String,
    fill: Option<C>,
    /// Заливка цветом самого питомца.
    body: bool,
    line: Option<(C, f32)>,
    kind: Kind,
    /// Вокруг чего поворачивается.
    at: (f32, f32),
    /// Двигается вместе со взглядом.
    eyes: bool,
    m: Option<[f32; 6]>,
    /// Заливка и линия, готовые к рисованию.
    ready: Option<(Option<Stamp>, Option<Stamp>)>,
}

pub struct Pet {
    pub id: String,
    pub wear: String,
    parts: Vec<Part>,
    tint: (C, C),
    /// Место на островке: от его середины и верха.
    x: Tw,
    y: Tw,
    s: Tw,
    seen: Tw,
    pub on: bool,
    jump: Option<Act>,
    blink: Option<(f64, u8)>,
    /// Хвост, крылья и лампочка: когда начали и сколько раз.
    fidget: Option<(f64, u8)>,
    look: (Tw, Tw),
    pub joy: f64,
    pub nap: bool,
    flat: (Tw, Tw),
    /// Под музыку: на сколько подпрыгнул и наклонился.
    pub sway: (f32, f32),
    puffs: Vec<Puff>,
    trick: &'static str,
    /// Native props are tied to the current Act; alternate special and original tricks.
    rope: bool,
    orange: bool,
    slide: bool,
    special_next: bool,
    /// Его держат мышью: висит и качается, глаза шире.
    held: bool,
    tilt: Tw,
    /// Когда угощение попадёт в рот: к этому времени рот открывается, потом жуёт.
    bite: f64,
    /// Когда надели наряд: он падает сверху.
    worn: f64,
    /// Очки и ноутбук: идёт «Фокус».
    study: study::Study,
    fox: fox::Bow,
}

/// Сердечко, капля или искра: вылетает и гаснет.
struct Puff {
    kind: usize,
    at: f64,
    long: f32,
    from: (f32, f32),
    side: f32,
    up: f32,
    size: f32,
}

/// Что вылетает: рисунок в клетке 14 на 14 и цвет.
const PUFFS: [(&str, C); 7] = [
    ("M7 12.5C2 9 1 6.5 1 4.6 1 1.5 5 .6 7 3.5 9 .6 13 1.5 13 4.6 13 6.5 12 9 7 12.5Z", 0xff6fa8ff),
    ("M7 1.5C9.4 4.8 10.8 6.7 10.8 8.7A3.8 3.8 0 0 1 3.2 8.7C3.2 6.7 4.6 4.8 7 1.5Z", 0x7fc3ffff),
    ("M7 .8L8.7 5L13.2 5.3L9.7 8.2L10.8 12.6L7 10.2L3.2 12.6L4.3 8.2L.8 5.3L5.3 5Z", 0xffd45eff),
    ("M8.5 .5L2.5 8H6.2L5.2 13.5L11.5 5.8H7.7Z", 0x7ff3ffff),
    ("O7 7 3.5", 0x5fe0a4ff),
    ("O7 7 5", 0xcbbcffb3),
    ("M7 7C5.2 5.2 5 1.2 7 1.2C9 1.2 8.8 5.2 7 7C8.2 4.7 11.9 3.3 12.5 5.2C13.1 7.1 9.4 8.1 7 7C9.6 7.4 12 10.5 10.4 11.7C8.8 12.9 6.700 9.600 7 7C7.300 9.600 5.200 12.900 3.600 11.700C2 10.500 4.400 7.400 7 7C4.600 8.100 .900 7.100 1.500 5.200C2.100 3.300 5.800 4.700 7 7Z", 0xffa6c9ff),
];
/// Крупнее двух клеток питомец не бывает, с запасом на прыжок.
const BIG: f32 = 2.4;

const HEART: usize = 0;
const DROP: usize = 1;
const STAR: usize = 2;
const SPARK: usize = 3;
const JELLY: usize = 4;
const BOO: usize = 5;
const BLOOM: usize = 6;

fn all() -> &'static Value {
    static ALL: OnceLock<Value> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("pets.json")).unwrap_or_default())
}

/// «#rrggbbaa».
fn tone(v: &Value) -> Option<C> {
    let t = v.as_str()?.strip_prefix('#')?;
    let n = u32::from_str_radix(t, 16).ok()?;
    Some(if t.len() == 6 { n << 8 | 255 } else { n })
}

/// Сколько сердечек дружбы дают `n` добрых дел.
pub fn level(n: u64) -> usize {
    [0, 12, 40, 100, 220].iter().filter(|l| n >= **l).count()
}

/// Как зовут и чем угощать.
pub fn who(id: &str) -> (&'static str, &'static str) {
    let pet = &all()["pets"][id];
    (pet[if crate::lang::en() { "en" } else { "name" }].as_str().unwrap_or(""), pet["food"].as_str().unwrap_or(""))
}

/// Рисунок для кнопки, без движения: питомец в клетке 32 на 32 или один наряд, как он сидит на облачке.
pub fn portrait(p: &mut Paint, id: &str, wear: &str) {
    let pet = &all()["pets"][id];
    let list = if wear == "none" { &pet["parts"] } else { &all()["wear"][wear]["on"][id] };
    let tint = tints(pet);
    for one in list.as_array().into_iter().flatten().map(part).filter(|o| !matches!(o.kind, Kind::Smile | Kind::Shut | Kind::Mouth)) {
        p.bend(one.m.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        let (fill, line) = one.ink(p, tint).unwrap_or_default();
        fill.iter().chain(&line).for_each(|s| p.press(s, None));
        p.pop();
    }
}

fn tints(pet: &Value) -> (C, C) {
    (tone(&pet["from"]).unwrap_or(!0), tone(&pet["to"]).unwrap_or(!0))
}

/// Насколько открыт рот через `t` секунд после того, как в него попало угощение: растянут вширь и ввысь.
fn gape(t: f64) -> Option<(f32, f32)> {
    let t = t as f32;
    if (-0.38..-0.12).contains(&t) {
        let k = (t + 0.38) / 0.26 * 1.5;
        Some((k, k))
    } else if (-0.12..0.0).contains(&t) {
        Some((1.5, 1.5))
    } else if (0.0..CHEW).contains(&t) {
        // шесть раз закрывает и открывает
        let k = (t / 0.3).fract() * 2.0;
        Some((1.0, 1.0 - 0.8 * if k < 1.0 { k } else { 2.0 - k }))
    } else {
        None
    }
}

/// Сколько секунд жуёт.
const CHEW: f32 = 0.9;
/// Как садится на место: с лёгким перелётом.
const SEAT: Bez = [0.3, 1.35, 0.4, 1.0];

fn part(v: &Value) -> Part {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
    let list = |v: &Value| v.as_array().map(|l| l.iter().map(n).collect::<Vec<_>>());
    Part {
        d: v["d"].as_str().unwrap_or("").into(),
        fill: tone(&v["f"]),
        body: v["f"].as_str().is_some_and(|f| f.starts_with("body")),
        line: tone(&v["s"]).map(|c| (c, n(&v["w"]))),
        kind: match v["g"].as_str().unwrap_or("") {
            "open" => Kind::Open,
            "smile" => Kind::Smile,
            "shut" => Kind::Shut,
            "mouth" => Kind::Mouth,
            "wag" => Kind::Wag,
            "flap" => Kind::Flap(1.0),
            "flapr" => Kind::Flap(-1.0),
            "bulb" => Kind::Bulb,
            _ => Kind::Plain,
        },
        at: list(&v["at"]).filter(|l| l.len() == 2).map_or((16.0, 28.0), |l| (l[0], l[1])),
        eyes: v["e"] == 1,
        m: list(&v["m"]).and_then(|l| l.try_into().ok()),
        ready: None,
    }
}

impl Part {
    /// Заливка и линия, готовые к рисованию.
    fn ink(&self, p: &Paint, tint: (C, C)) -> Option<(Option<Stamp>, Option<Stamp>)> {
        let ink = if self.body { Some(Ink::Down(tint.0, tint.1)) } else { self.fill.map(Ink::Flat) };
        p.path(&self.d).map(|g| (ink.and_then(|i| p.stamp(&g, None, i, BIG)), self.line.and_then(|(c, w)| p.stamp(&g, Some(w), Ink::Flat(c), BIG))))
    }
}

impl Pet {
    pub fn new(id: &str, wear: &str) -> Pet {
        let still = Tw::at(0.0);
        let mut p = Pet {
            id: String::new(), wear: String::new(), parts: Vec::new(), tint: (0, 0), x: still, y: Tw::at(20.0), s: Tw::at(0.375), seen: still, on: false,
            jump: None, blink: None, fidget: None, look: (still, still), joy: 0.0, nap: false, flat: (Tw::at(1.0), Tw::at(1.0)), sway: (0.0, 0.0), puffs: Vec::new(), trick: "", rope: false, orange: false, slide: false, special_next: true, held: false, tilt: still, bite: -9.0, worn: -9.0, study: Default::default(),
            fox: Default::default(),
        };
        p.dress(id, wear);
        p
    }

    pub fn dress(&mut self, id: &str, wear: &str) {
        let id = if all()["pets"][id].is_object() { id } else { "cloud" };
        if (self.id.as_str(), self.wear.as_str()) == (id, wear) {
            return;
        }
        if self.id != id { self.fox_reset(); }
        let pet = &all()["pets"][id];
        self.trick = pet["trick"].as_str().unwrap_or("");
        if self.id != id {
            self.stop_prop();
            self.special_next = true;
        }
        self.tint = tints(pet);
        let on = &all()["wear"][wear]["on"][id];
        self.parts = [&pet["parts"], on].into_iter().filter_map(|l| l.as_array()).flatten().map(part).collect();
        (self.id, self.wear) = (id.into(), wear.into());
    }

    /// Видеокарта сменилась: пути строятся заново.
    pub fn fresh(&mut self) {
        self.parts.iter_mut().for_each(|p| p.ready = None);
    }

    /// Садится на место `at` размером `side`. None: места нет, ныряет вниз.
    pub fn sit(&mut self, now: f64, at: Option<(f32, f32, f32)>, calm: bool) {
        if at.is_none() { self.fox_stop(); }
        let was = self.on;
        (self.on, self.held) = (at.is_some(), false);
        if !self.on {
            self.stop_prop();
        }
        let (x, y, s) = at.map_or((self.x.b, if was { self.y.b + 16.0 } else { self.y.b }, if was { self.s.b * 0.5 } else { self.s.b }), |(x, y, side)| (x, y, side / 32.0));
        let (long, how) = if calm { (0.01, LINE) } else if self.on { (0.6, SEAT) } else { (0.3, EASE_IN) };
        for (t, v) in [(&mut self.x, x), (&mut self.y, y), (&mut self.s, s)] {
            t.go(now, v, long, 0.0, how);
        }
        self.tilt.go(now, 0.0, long, 0.0, how);
        self.seen.go(now, self.on as u8 as f32, if self.on { 0.2 } else { 0.18 }, 0.0, EASE);
    }

    /// Цвет лапки, которой он держит игрушку.
    pub fn paw(&self) -> C {
        crate::paint::mix(self.tint.0, self.tint.1, 0.75)
    }

    pub fn place(&self) -> (f32, f32, f32) {
        (self.x.b, self.y.b, self.s.b)
    }

    /// Взяли в руки: замирает там, где был. Возвращает это место.
    pub fn lift(&mut self, now: f64) -> (f32, f32) {
        self.fox_stop();
        (self.held, self.jump) = (true, None);
        self.rope = false;
        self.orange = false;
        self.slide = false;
        let at = (self.x.x(now), self.y.x(now));
        self.carry(at, 0.0, self.s.b);
        at
    }

    /// Держат на весу: место, наклон в градусах, размер.
    pub fn carry(&mut self, (x, y): (f32, f32), tilt: f32, s: f32) {
        (self.x, self.y, self.s, self.tilt) = (Tw::at(x), Tw::at(y), Tw::at(s), Tw::at(tilt));
    }

    /// Угощение долетит в `at`: к этому времени рот открыт.
    pub fn eat(&mut self, at: f64) {
        self.fox_stop();
        if self.orange || self.slide {
            self.stop_prop();
        }
        self.bite = at;
    }

    pub fn chew(&mut self, now: f64) {
        // каждый раз «ease-in-out» целиком, а поза посередине делит его кривую пополам
        const HALF: [Bez; 2] = [[0.42, 0.0, 0.71, 0.5], [0.29, 0.5, 0.58, 1.0]];
        let mut keys: Vec<_> = (0..4).flat_map(|n| [(n as f32 / 4.0, REST, HALF[0]), ((n as f32 + 0.5) / 4.0, pose(0.0, 0.0, 1.08, 0.92), HALF[1])]).collect();
        keys.push((1.0, REST, LINE));
        self.act(now, 0.88, LINE, keys);
    }

    /// Пришёл новый: вырастает с поворотом.
    pub fn appear(&mut self, now: f64) {
        let from = Pose { seen: 0.0, ..pose(0.0, -20.0, 0.2, 0.2) };
        self.act(now, 0.52, [0.3, 0.9, 0.4, 1.0], vec![(0.0, from, LINE), (0.6, pose(0.0, 0.0, 1.15, 1.15), LINE), (1.0, REST, LINE)]);
    }

    /// Надели наряд.
    pub fn wear_on(&mut self, now: f64) {
        self.worn = now;
    }

    pub fn has(&self, x: f32, y: f32) -> bool {
        let half = 16.0 * self.s.b;
        self.on && (x - self.x.b).abs() < half && (y - self.y.b).abs() < half
    }

    pub fn hop(&mut self, now: f64, high: f32) {
        self.act(now, 0.64, LINE, vec![
            (0.0, REST, EASE_OUT), (0.16, pose(0.0, 0.0, 1.16, 0.76), [0.2, 0.7, 0.4, 1.0]), (0.45, pose(-high, 0.0, 0.92, 1.12), [0.6, 0.0, 0.8, 0.4]),
            (0.72, pose(0.0, 0.0, 1.14, 0.8), EASE_OUT), (0.87, pose(0.0, 0.0, 0.97, 1.05), LINE), (1.0, REST, LINE),
        ]);
    }

    /// Гладят: жмурится и покачивается.
    pub fn purr(&mut self, now: f64) {
        let p = |turn| pose(0.0, turn, 1.07, 0.93);
        self.act(now, 0.62, EASE_BOTH, vec![(0.0, REST, LINE), (1.0 / 3.0, p(-3.0), LINE), (2.0 / 3.0, p(3.0), LINE), (1.0, REST, LINE)]);
    }

    fn stop_prop(&mut self) {
        if self.rope || self.orange || self.slide {
            self.jump = None;
            self.rope = false;
            self.orange = false;
            self.slide = false;
        }
    }

    fn act(&mut self, now: f64, long: f32, how: Bez, keys: Vec<(f32, Pose, Bez)>) {
        self.rope = false;
        self.orange = false;
        self.slide = false;
        self.fox_clear();
        self.jump = self.on.then_some(Act { keys, at: now, long, how });
    }

    pub fn wiggle(&mut self, now: f64, times: u8) {
        if self.on {
            self.fidget = Some((now, times));
        }
    }

    pub fn blink(&mut self, now: f64, times: u8) {
        if self.on && self.joy <= now && !self.nap {
            self.blink = Some((now, times));
        }
    }

    /// Куда смотрит, до 2,4 вбок и 1,8 вниз.
    pub fn look(&mut self, now: f64, x: f32, y: f32) {
        self.look.0.go(now, x, 0.18, 0.0, OUT);
        self.look.1.go(now, y, 0.18, 0.0, OUT);
    }

    pub fn sleep(&mut self, now: f64, on: bool) {
        if on { self.fox_stop(); }
        self.nap = on;
        if on {
            self.stop_prop();
        }
        self.flat.0.go(now, if on { 1.05 } else { 1.0 }, 0.8, 0.0, OUT);
        self.flat.1.go(now, if on { 0.9 } else { 1.0 }, 0.8, 0.0, OUT);
    }

    /// Сердечки. `luck`: случайные числа от 0 до 1.
    pub fn hearts(&mut self, now: f64, n: u32, luck: &mut dyn FnMut() -> f32) {
        self.puff(now, HEART, n, 16.0, 26.0, luck);
    }

    pub fn stars(&mut self, now: f64, n: u32, luck: &mut dyn FnMut() -> f32) {
        self.puff(now, STAR, n, 34.0, 26.0, luck);
    }

    /// Поймал мяч.
    pub fn cheer(&mut self, now: f64, luck: &mut dyn FnMut() -> f32) {
        self.puff(now, STAR, 4, 16.0, 26.0, luck);
    }

    /// `high` меньше нуля: падают вниз.
    fn puff(&mut self, at: f64, kind: usize, n: u32, wide: f32, high: f32, luck: &mut dyn FnMut() -> f32) {
        let (x, y, s) = self.place();
        let k = s.clamp(0.7, 1.5);
        for i in 0..if self.on { n } else { 0 } {
            let side = ((i as f32 + 0.5) / n as f32 - 0.5) * 2.0 * wide * k + (luck() - 0.5) * 8.0;
            let up = (high.abs() + luck() * 12.0) * k * high.signum();
            self.puffs.push(Puff { kind, at: at + i as f64 * 0.055, long: 0.85 + luck() * 0.35, from: (x, y - 8.0 * k), side, up, size: (0.55 + luck() * 0.45) * k });
        }
    }

    /// Three short skips. Rope and jump use the same normalized clock; no extra worker or timer.
    fn skip_rope(&mut self, now: f64) {
        const SKIPS: usize = 3;
        let mut keys = Vec::with_capacity(SKIPS * 4 + 1);
        for n in 0..SKIPS {
            let at = |t: f32| (n as f32 + t) / SKIPS as f32;
            keys.extend([
                (at(0.0), REST, LINE),
                (at(0.22), pose(0.0, 0.0, 1.10, 0.83), EASE_OUT),
                (at(0.50), pose(-7.0, 0.0, 0.96, 1.04), EASE_IN),
                (at(0.80), pose(0.0, 0.0, 1.12, 0.86), EASE_OUT),
            ]);
        }
        keys.push((1.0, REST, LINE));
        self.act(now, 1.56, LINE, keys);
        self.rope = self.jump.is_some();
        // Keep the wings still so the rope stays attached to their tips.
        self.fidget = None;
    }

    /// The same Act drives a three-turn rope. Negative swing passes behind/over the head.
    fn rope_frame(&self, now: f64) -> Option<(f32, f32)> {
        let act = self.jump.as_ref().filter(|_| self.rope && self.id == "owl")?;
        let t = ((now - act.at) / act.long as f64) as f32;
        if !(0.0..1.0).contains(&t) { return None }
        let swing = -(t * 3.0 * std::f32::consts::TAU).cos();
        Some((swing, (t * 12.0).min((1.0 - t) * 12.0).min(1.0)))
    }

    /// A cached native path rotates around the two wing tips; its thin outline reads on both themes.
    fn draw_rope(p: &mut Paint, swing: f32, visibility: f32) {
        use crate::paint::r;
        const CORD: &str = "M7 22C3.6 27.1 8.5 34 16 34C23.5 34 28.4 27.1 25 22";
        let was = p.alpha;
        p.alpha *= visibility;
        if swing.abs() < 0.06 {
            p.line((7.0, 22.0), (25.0, 22.0), 0x29495dff, 2.4);
            p.line((7.0, 22.0), (25.0, 22.0), 0x69e1caff, 1.45);
        } else {
            // The high half reaches just above the owl's ears; the low half passes beneath its feet.
            p.push((16.0, 22.0), (1.0, if swing < 0.0 { swing * 1.5 } else { swing }), (0.0, 0.0));
            p.icon(CORD, r(0.0, 0.0, 24.0, 24.0), 0x29495dff, 2.4);
            p.icon(CORD, r(0.0, 0.0, 24.0, 24.0), 0x69e1caff, 1.45);
            p.pop();
        }
        p.alpha = was;
    }

    fn draw_rope_handles(p: &mut Paint, visibility: f32) {
        let was = p.alpha;
        p.alpha *= visibility;
        for (x, dx) in [(7.0, 0.6), (25.0, -0.6)] {
            p.line((x - dx, 20.6), (x + dx, 23.2), 0x29495dff, 2.5);
            p.line((x - dx, 20.8), (x + dx, 22.9), 0xffc972ff, 1.5);
        }
        p.alpha = was;
    }

    /// One toss and catch. A seated capybara rocks with the fruit instead of jumping outside the capsule.
    fn toss_orange(&mut self, now: f64) {
        self.act(now, 1.65, LINE, vec![
            (0.0, REST, LINE),
            (0.18, pose(0.0, 5.0, 1.05, 0.95), EASE_OUT),
            (0.42, pose(0.0, 0.0, 0.98, 1.04), EASE_BOTH),
            (0.68, pose(0.0, -5.0, 1.06, 0.94), EASE_OUT),
            (0.82, pose(0.0, 0.0, 1.02, 0.98), EASE_BOTH),
            (1.0, REST, LINE),
        ]);
        self.orange = self.jump.is_some();
    }

    /// In the same 32px pet coordinate space: pick up, arc over the forehead, catch and roll inward.
    fn orange_frame(&self, now: f64) -> Option<((f32, f32), f32, f32)> {
        let act = self.jump.as_ref().filter(|_| self.orange && self.id == "capybara")?;
        let t = ((now - act.at) / act.long as f64) as f32;
        if !(0.0..1.0).contains(&t) { return None }
        let (x, y, turn) = if t < 0.18 {
            let u = t / 0.18;
            (26.0 - u, 25.0 - 2.0 * u, -35.0 * u)
        } else if t < 0.68 {
            let u = (t - 0.18) / 0.5;
            (25.0 - 18.0 * u, 23.0 - 16.0 * 4.0 * u * (1.0 - u), -35.0 - 230.0 * u)
        } else {
            let u = (t - 0.68) / 0.32;
            (7.0 + 5.0 * u, 23.0 + 2.0 * u - 3.2 * (u * std::f32::consts::PI).sin(), -265.0 - 55.0 * u)
        };
        Some(((x, y), turn, (t * 10.0).min((1.0 - t) * 8.0).min(1.0)))
    }

    /// Original vector orange: warm peel, highlight, stem and leaf with a dark rim for either theme.
    fn draw_orange(p: &mut Paint, at: (f32, f32), turn: f32, fade: f32) {
        use crate::paint::r;
        let was = p.alpha;
        p.alpha *= fade;
        p.push((0.0, 0.0), (1.0, 1.0), at);
        p.spin((0.0, 0.0), turn);
        p.oval(r(-4.3, -4.3, 8.6, 8.6), 0x984d23ff);
        p.oval(r(-3.7, -3.8, 7.4, 7.4), 0xffa52aff);
        p.oval(r(-2.8, -2.8, 2.6, 1.6), 0xffdc83ff);
        p.line((-0.15, -3.35), (-0.15, -4.7), 0x6f4a24ff, 0.95);
        p.figure("M0 -3.8C.7 -5.9 2.9 -6 4 -5C3.6 -3.1 1.1 -3 0 -3.8Z", 0x2d814dff);
        p.figure("M.5 -4.2C1.5 -5.1 2.6 -5.3 3.5 -5C2.5 -4.5 1.6 -4.2 .5 -4.2Z", 0x8dd470ff);
        p.pop();
        p.pop();
        p.alpha = was;
    }

    /// Коронный номер, у каждого свой.
    /// A short, seated belly slide on the original penguin silhouette.
    fn belly_slide(&mut self, now: f64) {
        let at = |x, turn, sx, sy| Pose { x, ..pose(0.0, turn, sx, sy) };
        self.act(now, 1.36, LINE, vec![
            (0.0, REST, EASE_BOTH),
            (0.18, at(-2.5, -5.0, 1.03, 0.88), EASE_IN),
            (0.36, at(-2.0, 6.0, 1.08, 0.58), LINE),
            (0.67, at(2.5, 6.0, 1.08, 0.58), EASE_OUT),
            (0.82, at(2.0, -3.0, 1.02, 0.88), EASE_BOTH),
            (1.0, REST, LINE),
        ]);
        self.slide = self.jump.is_some();
        self.fidget = None;
    }

    fn slide_fade(&self, now: f64) -> f32 {
        let Some(act) = self.jump.as_ref().filter(|_| self.slide && self.id == "penguin") else { return 0.0 };
        let t = ((now - act.at) / act.long as f64) as f32;
        // A little frost trail during the low glide, not an independently animated particle.
        ((t - 0.19) * 9.0).min((0.82 - t) * 9.0).clamp(0.0, 1.0)
    }

    pub fn show(&mut self, now: f64, luck: &mut dyn FnMut() -> f32) {
        if matches!(self.id.as_str(), "owl" | "capybara" | "penguin") && self.on && !self.held && !self.nap {
            let special = self.special_next;
            self.special_next = !special;
            if special {
                if self.id == "owl" {
                    self.skip_rope(now);
                } else if self.id == "capybara" {
                    self.toss_orange(now);
                } else {
                    self.belly_slide(now);
                }
                return;
            }
        }
        if self.fox_show(now) { return; }
        const HOW: Bez = [0.3, 0.9, 0.4, 1.0];
        let (p, trick) = (pose, self.trick);
        let mut go = |long: f32, how: Bez, keys: &[(f32, Pose)]| self.act(now, long, how, keys.iter().map(|k| (k.0, k.1, LINE)).collect());
        match trick {
            "rain" => {
                go(1.3, HOW, &[(0.0, REST), (0.25, p(-7.0, 0.0, 1.1, 0.94)), (0.75, p(-7.0, 0.0, 1.1, 0.94)), (1.0, REST)]);
                self.puff(now, DROP, 9, 13.0, -20.0, luck);
            }
            "purr" => {
                let shake: Vec<_> = (0..=16).map(|n| (n as f32 / 16.0, Pose { x: if n % 2 == 0 { -0.7 } else { 0.7 }, ..p(0.0, 0.0, 1.05, 0.96) })).collect();
                go(0.96, LINE, &shake);
                self.puff(now, HEART, 4, 16.0, 26.0, luck);
            }
            "spin" => {
                go(0.9, HOW, &[(0.0, REST), (0.14, p(0.0, 0.0, 1.12, 0.8)), (0.5, p(-11.0, 200.0, 1.0, 1.0)), (0.8, p(0.0, 360.0, 1.12, 0.84)), (1.0, p(0.0, 360.0, 1.0, 1.0))]);
                self.puff(now, STAR, 4, 16.0, 26.0, luck);
            }
            "flap" => {
                go(1.15, HOW, &[(0.0, REST), (0.4, p(-13.0, -5.0, 1.0, 1.0)), (0.7, p(-9.0, 5.0, 1.0, 1.0)), (0.88, p(0.0, 0.0, 1.1, 0.86)), (1.0, REST)]);
                self.wiggle(now, 5);
                self.puff(now, STAR, 3, 16.0, 26.0, luck);
            }
            "splat" => {
                go(1.05, HOW, &[(0.0, REST), (0.28, p(-12.0, 0.0, 0.8, 1.25)), (0.5, p(0.0, 0.0, 1.55, 0.38)), (0.68, p(0.0, 0.0, 0.78, 1.3)), (0.84, p(0.0, 0.0, 1.12, 0.88)), (1.0, REST)]);
                self.puff(now + 0.48, JELLY, 7, 26.0, 12.0, luck);
            }
            "vanish" => {
                let gone = |y, k| Pose { seen: 0.0, ..p(y, 0.0, k, k) };
                go(1.5, HOW, &[(0.0, REST), (0.3, gone(-6.0, 1.35)), (0.62, gone(0.0, 0.3)), (0.84, p(0.0, 0.0, 1.14, 1.14)), (1.0, REST)]);
                self.puff(now, BOO, 6, 22.0, 26.0, luck);
            }
            // козочка скачет боком, как настоящая
            "caper" => {
                let at = |x, y, turn, k: f32| Pose { x, ..p(y, turn, k, 2.0 - k) };
                go(1.5, LINE, &[
                    (0.0, REST), (0.08, at(0.0, 0.0, 0.0, 1.12)), (0.2, at(-5.0, -12.0, -14.0, 0.93)), (0.32, at(-8.0, 0.0, -4.0, 1.14)),
                    (0.48, at(1.0, -14.0, 13.0, 0.92)), (0.62, at(8.0, 0.0, 5.0, 1.14)), (0.77, at(3.0, -10.0, -9.0, 0.94)), (0.9, at(0.0, 0.0, 0.0, 1.12)), (1.0, REST),
                ]);
                self.wiggle(now, 3);
                self.puff(now + 0.3, BLOOM, 6, 24.0, 20.0, luck);
            }
            // козлик разбегается и бодает воздух
            "butt" => {
                let at = |x, y, turn, k: f32| Pose { x, ..p(y, turn, k, 2.0 - k) };
                go(1.3, LINE, &[
                    (0.0, REST), (0.14, at(-4.0, 0.0, -7.0, 1.04)), (0.3, at(-7.0, 0.0, -11.0, 1.1)), (0.4, at(8.0, -3.0, 17.0, 0.92)), (0.48, at(4.0, 0.0, 6.0, 1.08)),
                    (0.6, at(-3.0, 0.0, -9.0, 1.08)), (0.69, at(9.0, -3.0, 19.0, 0.92)), (0.8, at(4.0, 0.0, 5.0, 1.1)), (1.0, REST),
                ]);
                self.wiggle(now, 2);
                self.puff(now + 0.5, STAR, 3, 20.0, 24.0, luck);
                self.puff(now + 0.88, STAR, 4, 24.0, 24.0, luck);
            }
            "boot" => {
                go(1.1, HOW, &[(0.0, REST), (0.12, p(0.0, -8.0, 1.0, 1.0)), (0.24, p(0.0, 8.0, 1.0, 1.0)), (0.5, p(-9.0, 0.0, -1.0, 1.0)), (0.75, p(-9.0, 0.0, 1.0, 1.0)), (1.0, REST)]);
                self.wiggle(now, 4);
                self.puff(now, SPARK, 5, 20.0, 26.0, luck);
            }
            _ => {
                go(1.0, HOW, &[(0.0, REST), (0.3, p(0.0, 0.0, -1.0, 1.0)), (0.6, p(0.0, -10.0, -1.0, 1.0)), (1.0, REST)]);
                self.wiggle(now, 3);
                self.puff(now, STAR, 3, 16.0, 26.0, luck);
            }
        }
    }

    /// Ещё движется. Кадры сейчас не нужны: false.
    pub fn busy(&mut self, now: f64) -> bool {
        let over = |a: &Option<Act>| a.as_ref().is_some_and(|a| now >= a.at + a.long as f64);
        if over(&self.jump) {
            self.fox_clear();
            self.rope = false;
            self.orange = false;
            self.slide = false;
            self.jump = None;
        }
        self.blink = self.blink.filter(|b| now < b.0 + 0.19 * b.1 as f64);
        self.fidget = self.fidget.filter(|f| now < f.0 + 0.42 * f.1 as f64 + 0.3);
        self.puffs.retain(|p| now < p.at + p.long as f64);
        let moves = [&self.x, &self.y, &self.s, &self.seen, &self.look.0, &self.look.1, &self.flat.0, &self.flat.1, &self.tilt].iter().any(|t| t.busy(now));
        let eats = now > self.bite - 0.4 && now < self.bite + CHEW as f64 + 0.05;
        moves || eats || self.study.busy(now) || now < self.worn + 0.42 || self.jump.is_some() || self.blink.is_some() || self.fidget.is_some() || !self.puffs.is_empty()
    }

    /// Движется только взгляд и веки: на быстром экране им хватает половины кадров.
    pub fn slight(&self, now: f64) -> bool {
        let moves = [&self.x, &self.y, &self.s, &self.seen, &self.flat.0, &self.flat.1, &self.tilt].iter().any(|t| t.busy(now));
        !moves && !self.study.busy(now) && now > self.bite + CHEW as f64 && now > self.worn + 0.42 && self.jump.is_none() && self.fidget.is_none() && self.puffs.is_empty()
    }

    /// `mid`: середина островка, `top`: его верх.
    pub fn draw(&mut self, p: &mut Paint, now: f64, mid: f32, top: f32) {
        let seen = self.seen.x(now);
        if seen <= 0.004 {
            return;
        }
        let was = p.alpha;
        let jump = self.jump.as_ref().and_then(|a| a.now(now)).unwrap_or(REST);
        p.alpha = was * seen * jump.seen;
        let (x, y, s) = (mid + self.x.x(now), top + self.y.x(now), self.s.x(now));
        p.bend([s, 0.0, 0.0, s, x - 16.0 * s, y - 16.0 * s]);
        p.spin((16.0, 16.0), self.tilt.x(now));
        // прыжок и дыхание считаются от ног
        const FEET: (f32, f32) = (16.0, 32.0 * 0.88);
        let frost = self.slide_fade(now);
        if frost > 0.0 {
            let alpha = p.alpha;
            p.alpha *= frost;
            // Stay inside the 32px pet footprint, under rather than attached to the wings.
            p.line((4.0, 28.7), (15.0, 28.7), 0x85d7f6ff, 1.5);
            p.line((7.0, 30.5), (24.0, 30.5), 0x85d7f6ff, 1.5);
            p.alpha = alpha;
        }
        p.push(FEET, (1.0, 1.0), (jump.x, jump.y));
        p.spin(FEET, jump.turn);
        p.push(FEET, (jump.sx, jump.sy), (0.0, 0.0));
        p.push(FEET, (self.flat.0.x(now), self.flat.1.x(now)), (0.0, 0.0));
        p.push(FEET, (1.0, 1.0), (0.0, -self.sway.0));
        p.spin(FEET, self.sway.1);
        let fox = self.fox_frame(now);
        let joy = now < self.joy || fox.is_some_and(|(_, smile)| smile);
        // моргание в четыре ступеньки туда и обратно
        let lid = self.blink.map_or(1.0, |(at, _)| {
            let t = ((now - at) / 0.19).fract() as f32 * 2.0;
            let k = if t < 1.0 { t } else { 2.0 - t };
            1.0 - 0.92 * (k * 4.0).floor() / 4.0
        });
        // взмахи: сколько прошло от начала в своих периодах
        let wave = |long: f64, extra: u8| self.fidget.and_then(|(at, n)| Some((now - at) / long).filter(|t| *t < (n + extra) as f64)).map(|t| t.fract() as f32);
        let deep = self.study.deep(now);
        // за работой смотрит в экран, а тёмные очки снимает: поверх них обычных не надеть
        let look = (self.look.0.x(now), self.look.1.x(now) + 0.9 * deep);
        let dark = if self.wear == "glasses" { 1.0 - deep } else { 1.0 };
        let mouth = gape(now - self.bite);
        let wide = if self.held { 1.18 } else { 1.0 };
        // наряд падает на место сверху
        let worn = bend([0.3, 1.5, 0.4, 1.0], ((now - self.worn) / 0.42) as f32);
        let all = p.alpha;
        let rope = self.rope_frame(now);
        if let Some((swing, fade)) = rope.filter(|(swing, _)| *swing < 0.0) {
            Self::draw_rope(p, swing, fade);
        }
        for part in &mut self.parts {
            let shown = match part.kind {
                Kind::Open => !joy && !self.nap,
                Kind::Smile => joy,
                Kind::Shut => self.nap && !joy,
                Kind::Mouth => mouth.is_some(),
                _ => true,
            };
            if !shown {
                continue;
            }
            let turn = match part.kind {
                Kind::Wag if fox.is_some() => fox.map(|(turn, _)| turn),
                Kind::Wag => wave(0.42, 0).map(|t| {
                    let k = t * 3.0;
                    let (a, b) = [(0.0, -16.0), (-16.0, 12.0), (12.0, 0.0)][(k as usize).min(2)];
                    a + (b - a) * k.fract()
                }),
                Kind::Flap(side) => wave(0.26, 1).map(|t| 48.0 * side * (1.0 - (t * 2.0 - 1.0).abs())),
                _ => None,
            };
            if part.eyes {
                p.push((0.0, 0.0), (1.0, 1.0), look);
            }
            if part.kind == Kind::Open {
                p.push(part.at, (wide, wide * lid), (0.0, 0.0));
            }
            if let (Kind::Mouth, Some(k)) = (part.kind, mouth) {
                p.push(part.at, k, (0.0, 0.0));
            }
            if let Some(t) = turn {
                p.spin(part.at, t);
            }
            if let Some(m) = part.m {
                // падает отвесно, как бы сам ни был повёрнут
                p.push((0.0, 0.0), (1.0, 1.0), (0.0, -16.0 * (1.0 - worn)));
                p.bend(m);
            }
            p.alpha = if part.m.is_some() { all * worn.min(1.0) * dark } else { all };
            if part.ready.is_none() {
                part.ready = part.ink(p, self.tint);
            }
            let glow = wave(0.3, 1).filter(|_| part.kind == Kind::Bulb).map(|t| crate::paint::mix(0xff7a6bff, 0xfff3a0ff, 1.0 - (t * 2.0 - 1.0).abs()));
            if let Some((fill, line)) = &part.ready {
                fill.iter().for_each(|s| p.press(s, glow));
                line.iter().for_each(|s| p.press(s, None));
            }
            for _ in 0..2 * part.m.is_some() as u8 + turn.is_some() as u8 + matches!(part.kind, Kind::Open | Kind::Mouth) as u8 + part.eyes as u8 {
                p.pop();
            }
        }
        p.alpha = all;
        if let Some((swing, fade)) = rope {
            if swing >= 0.0 {
                Self::draw_rope(p, swing, fade);
            }
            Self::draw_rope_handles(p, fade);
        }
        if let Some((at, turn, fade)) = self.orange_frame(now) {
            Self::draw_orange(p, at, turn, fade);
        }
        self.draw_study(p, now, look);
        (0..8).for_each(|_| p.pop());
        p.alpha = was;
        for f in self.puffs.iter().filter(|f| now >= f.at) {
            let t = bend([0.2, 0.7, 0.4, 1.0], ((now - f.at) / f.long as f64) as f32);
            // сначала вырастает, потом тает
            let (k, a, b) = if t < 0.35 { (t / 0.35, (0.4, 0.0, 0.0, 0.0), (0.8, 0.5, 1.0, 1.0)) } else { ((t - 0.35) / 0.65, (0.8, 0.5, 1.0, 1.0), (1.0, 1.0, 0.7, 1.6)) };
            let m = |a: f32, b: f32| a + (b - a) * k;
            let (x, y) = (mid + f.from.0 + f.side * m(a.0, b.0), top + f.from.1 - f.up * m(a.1, b.1));
            let s = f.size * m(a.2, b.2);
            p.alpha = was * if t < 0.35 { 1.0 } else { 1.0 - k };
            p.bend([s, 0.0, 0.0, s, x - 7.0 * s, y - 7.0 * s]);
            p.spin((7.0, 7.0), f.side * m(a.3, b.3));
            let (d, c) = PUFFS[f.kind];
            p.figure(d, c);
            p.pop();
            p.pop();
        }
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub fn report(&self, now: f64) -> Value {
        serde_json::json!({"id": self.id, "wear": self.wear, "on": self.on, "x": self.x.x(now), "y": self.y.x(now), "s": self.s.x(now), "seen": self.seen.x(now), "to": self.place(), "nap": self.nap, "study": self.study.deep(now), "joy": now < self.joy, "act": self.jump.is_some(), "tilt": self.tilt.x(now), "held": self.held, "mouth": gape(now - self.bite).map(|k| k.1), "worn": now < self.worn + 0.42, "blink": self.blink.is_some(), "puffs": self.puffs.len(), "look": [self.look.0.b, self.look.1.b]})
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named() {
        for id in all()["pets"].as_object().unwrap().keys() {
            let (ru, en) = (who(id).0, crate::lang::english(|| who(id).0));
            assert!(!ru.is_empty() && !en.is_empty() && ru != en && en.is_ascii(), "{id}: {ru}, {en}");
        }
    }

    #[test]
    fn everyone() {
        let ids: Vec<&String> = all()["pets"].as_object().unwrap().keys().collect();
        assert_eq!(ids.len(), super::super::yard::KINDS.len());
        let registered: std::collections::BTreeSet<&str> = super::super::yard::KINDS.into_iter().collect();
        assert_eq!(registered, ids.iter().map(|id| id.as_str()).collect());
        for id in ids {
            for wear in ["none", "hat", "bow", "crown", "cap", "glasses"] {
                let p = Pet::new(id, wear);
                assert!(p.parts.iter().all(|p| !p.d.is_empty() && (p.fill.is_some() || p.body || p.line.is_some())), "{id} {wear}");
                assert!([Kind::Open, Kind::Smile, Kind::Shut].iter().all(|k| p.parts.iter().any(|p| p.kind == *k)), "{id}");
                assert_eq!(p.parts.iter().any(|p| p.m.is_some()), wear != "none", "{id} {wear}");
            }
        }
        assert_eq!(Pet::new("нет такого", "none").id, "cloud");
    }

    /// Test the native vector renderer, all outfits and compact-scale portraits.
    #[test]
    fn capybara_native_poses() {
        use crate::paint::{r, TEXT};
        let Some(mut p) = Paint::off((720.0, 330.0), 2.0) else { return };
        let pet = Pet::new("capybara", "none");
        assert_eq!(pet.trick, "purr");
        assert!(pet.parts.iter().any(|q| q.kind == Kind::Mouth));
        p.begin();
        for wear in super::super::yard::WEARS {
            let pet = Pet::new("capybara", wear);
            for part in &pet.parts {
                let (fill, stroke) = part.ink(&p, pet.tint).expect("valid vector geometry");
                assert!(fill.is_some() || stroke.is_some(), "{wear}: missing native vector stamp");
            }
        }
        for dark in [false, true] {
            let y = if dark { 165.0 } else { 0.0 };
            p.fill(r(0.0, y, 720.0, 165.0), 0.0, if dark { 0x202534ff } else { 0xf3e9dbff });
            let tint = if dark { 0xfff0dbff } else { 0x493120ff };
            for (n, pose) in ["Rest", "Happy", "Sleep", "Eating", "Trick"].into_iter().enumerate() {
                let x = 70.0 + 145.0 * n as f32;
                let mut pet = Pet::new("capybara", "none");
                pet.sit(0.0, Some((x, y + 58.0, 78.0)), true);
                match pose {
                    "Happy" => pet.joy = 4.0,
                    "Sleep" => pet.sleep(0.5, true),
                    "Eating" => pet.eat(2.05),
                    "Trick" => pet.show(1.7, &mut || 0.45),
                    _ => {}
                }
                pet.draw(&mut p, 2.0, 0.0, 0.0);
                assert!(pet.parts.iter().any(|q| q.ready.is_some()));
                p.text(pose, TEXT, r(x - 50.0, y + 99.0, 100.0, 20.0), tint);
            }
            for (n, wear) in super::super::yard::WEARS.into_iter().enumerate() {
                let x = 22.0 + n as f32 * 112.0;
                let mut mini = Pet::new("capybara", wear);
                mini.sit(0.0, Some((x + 16.0, y + 139.0, 32.0)), true);
                mini.draw(&mut p, 2.0, 0.0, 0.0);
                p.text(wear, TEXT, r(x + 36.0, y + 128.0, 71.0, 18.0), tint);
            }
        }
        p.end().expect("native capybara frame");
        let pixels = p.dots();
        assert!(pixels.iter().any(|q| q[0] == 0x20 && q[1] == 0x31 && q[2] == 0x49 && q[3] == 255), "actual eyes were not rendered");
        p.dump("capybara-native-poses");
    }

    #[test]
    fn eating() {
        assert!(gape(-0.5).is_none() && gape(0.95).is_none(), "в покое рта не видно");
        assert_eq!(gape(-0.05), Some((1.5, 1.5)));
        let (open, shut) = (gape(0.3001).unwrap().1, gape(0.15).unwrap().1);
        assert!(open > 0.98 && shut < 0.21, "{open} {shut}");
        assert_eq!([0, 11, 12, 99, 100, 999].map(level), [1, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn special_tricks_stay_independent_when_switching_pet() {
        let mut p = Pet::new("fox", "none");
        p.sit(0.0, Some((16.0, 20.0, 32.0)), true);
        p.show(1.0, &mut || 0.4);
        assert!(p.fox_frame(1.1).is_some() && !p.orange && !p.rope);
        // Change species while the old trick is active, then request the new one.
        p.dress("capybara", "none");
        assert!(p.jump.is_none());
        p.show(1.2, &mut || 0.4);
        assert!(p.orange_frame(1.3).is_some() && !p.rope && p.fox_frame(1.3).is_none());
        p.dress("owl", "none");
        assert!(p.jump.is_none() && !p.orange);
        p.show(1.4, &mut || 0.4);
        assert!(p.rope_frame(1.5).is_some() && !p.orange && p.fox_frame(1.5).is_none());
        p.dress("fox", "none");
        assert!(p.jump.is_none() && !p.rope && !p.orange);
        p.show(1.6, &mut || 0.4);
        assert!(p.fox_frame(1.7).is_some() && !p.rope && !p.orange);
        p.show(3.2, &mut || 0.4);
        assert!(p.fox_frame(3.3).is_none() && p.jump.as_ref().unwrap().long == 0.9);
    }

    #[test]
    fn capybara_orange_lifecycle() {
        let mut pet = Pet::new("capybara", "none");
        pet.sit(0.0, Some((16.0, 17.0, 32.0)), true);
        pet.show(1.0, &mut || 0.4);
        assert!(pet.orange && !pet.rope && !pet.special_next && pet.busy(1.1) && !pet.slight(1.1));
        let long = pet.jump.as_ref().unwrap().long as f64;
        let (start, _, _) = pet.orange_frame(1.0 + long * 0.18).unwrap();
        let (peak, _, _) = pet.orange_frame(1.0 + long * 0.43).unwrap();
        let (catch, _, _) = pet.orange_frame(1.0 + long * 0.68).unwrap();
        assert!((start.0 - 25.0).abs() < 0.001 && (start.1 - 23.0).abs() < 0.001);
        assert!((peak.0 - 16.0).abs() < 0.001 && (peak.1 - 7.0).abs() < 0.001);
        assert!((catch.0 - 7.0).abs() < 0.001 && (catch.1 - 23.0).abs() < 0.001);
        let mut last = (26.0f32, 25.0f32, 0.0f32);
        for n in 0..1650 {
            let at = 1.0 + n as f64 * 0.001;
            let ((x, y), turn, alpha) = pet.orange_frame(at).unwrap();
            assert!((6.9..=26.0).contains(&x) && (6.99..=25.001).contains(&y));
            assert!((-320.01..=0.0).contains(&turn) && (0.0..=1.0).contains(&alpha));
            assert!((x - last.0).abs() < 0.04 && (y - last.1).abs() < 0.09 && (turn - last.2).abs() < 0.3);
            let pose = pet.jump.as_ref().unwrap().now(at).unwrap();
            assert_eq!(pose.y, 0.0); // compact capsule never needs to move its pet vertically
            assert!(pose.turn.abs() <= 5.01);
            last = (x, y, turn);
        }
        assert!(pet.orange_frame(0.99).is_none() && pet.orange_frame(2.66).is_none());
        assert!(!pet.busy(2.66) && !pet.orange);
        pet.show(3.0, &mut || 0.4);
        assert!(pet.special_next && !pet.orange && pet.orange_frame(3.2).is_none());
        assert_eq!(pet.jump.as_ref().unwrap().long, 0.96); // original purr
        assert!(pet.puffs.iter().any(|p| p.kind == HEART));
        for n in 0..7 {
            let mut pet = Pet::new("capybara", "hat");
            pet.sit(0.0, Some((16.0, 17.0, 32.0)), true);
            pet.show(1.0, &mut || 0.4);
            assert!(pet.orange_frame(1.2).is_some());
            match n {
                0 => pet.sit(1.2, None, true),
                1 => { pet.lift(1.2); }
                2 => pet.sleep(1.2, true),
                3 => pet.dress("cat", "hat"),
                4 => pet.hop(1.2, 6.0),
                5 => pet.eat(1.5),
                _ => pet.show(1.2, &mut || 0.4),
            }
            assert!(!pet.orange && pet.orange_frame(1.3).is_none(), "{n}");
        }
        for id in super::super::yard::KINDS.into_iter().filter(|id| *id != "capybara") {
            let mut pet = Pet::new(id, "none");
            pet.sit(0.0, Some((16.0, 17.0, 32.0)), true);
            pet.show(1.0, &mut || 0.4);
            assert!(!pet.orange && pet.orange_frame(1.2).is_none(), "{id}");
        }
    }

    /// Render real Direct2D frames at desktop, 32px pet-rest and 24px compact clock sizes on both themes.
    #[test]
    fn capybara_orange_native_frames() {
        use crate::paint::{r, TEXT};
        let Some(mut p) = Paint::off((720.0, 414.0), 2.0) else { return };
        p.begin();
        for dark in [false, true] {
            let y = if dark { 207.0 } else { 0.0 };
            p.fill(r(0.0, y, 720.0, 207.0), 0.0, if dark { 0x202534ff } else { 0xf3e9dbff });
            let tint = if dark { 0xfff0dbff } else { 0x493120ff };
            let capsule = if dark { 0x11151dff } else { 0xfffcf8ff };
            for (n, time) in [0.20, 0.43, 0.71, 0.95, 1.14, 1.40].into_iter().enumerate() {
                let x = 56.0 + n as f32 * 120.0;
                p.fill(r(x - 26.0, y + 118.0, 52.0, 34.0), 17.0, capsule);
                p.fill(r(x - 36.0, y + 160.0, 72.0, 34.0), 17.0, capsule);
                for (cy, size) in [(y + 60.0, 78.0), (y + 135.0, 32.0), (y + 177.0, 24.0)] {
                    let mut pet = Pet::new("capybara", "none");
                    pet.sit(0.0, Some((x, cy, size)), true);
                    pet.show(1.0, &mut || 0.4);
                    assert!(pet.orange_frame(1.0 + time).is_some());
                    pet.draw(&mut p, 1.0 + time, 0.0, 0.0);
                }
                p.text(&format!("{time:.2}s"), TEXT, r(x - 26.0, y + 95.0, 64.0, 18.0), tint);
            }
        }
        p.end().expect("native capybara orange frames");
        let pixels = p.dots();
        // Each cell must have real orange pixels in each of the three scales, rather than only a large preview.
        for theme in 0..2 {
            for n in 0..6 {
                for (top, bottom) in [(8, 94), (118, 152), (160, 194)] {
                    let x = (56 + n * 120) * 2;
                    let y = theme * 414;
                    let painted = ((y + top * 2)..(y + bottom * 2)).any(|row| {
                        pixels[row * 1440 + x - 80..row * 1440 + x + 80].iter().any(|p| p == &[0x2a, 0xa5, 0xff, 0xff])
                    });
                    assert!(painted, "orange missing: theme={theme}, frame={n}, row={top}");
                }
            }
        }
        p.dump("capybara-orange-native-frames");
    }

    #[test]
    fn penguin_slide_lifecycle() {
        let mut penguin = Pet::new("penguin", "none");
        penguin.sit(0.0, Some((16.0, 20.0, 32.0)), true);
        penguin.show(1.0, &mut || 0.4);
        assert!(penguin.slide && !penguin.special_next && penguin.busy(1.1) && !penguin.slight(1.1));
        assert_eq!(penguin.slide_fade(0.99), 0.0);
        let act = penguin.jump.as_ref().unwrap();
        let start = act.now(1.0).unwrap();
        assert_eq!((start.x, start.y, start.turn, start.sx, start.sy), (0.0, 0.0, 0.0, 1.0, 1.0));
        let mid = act.now(1.65).unwrap();
        assert!(mid.sy < 0.6 && mid.y == 0.0 && penguin.slide_fade(1.65) > 0.99);
        for n in 0..1360 {
            let t = 1.0 + n as f64 * 0.001;
            let pose = act.now(t).unwrap();
            assert!(pose.x.abs() <= 2.51 && pose.y == 0.0 && pose.turn.abs() <= 6.01);
            assert!((0.57..=1.001).contains(&pose.sy) && (0.999..=1.081).contains(&pose.sx));
            assert!((0.0..=1.0).contains(&penguin.slide_fade(t)));
        }
        let end = act.now(2.3599).unwrap();
        assert!(end.x.abs() < 0.01 && end.turn.abs() < 0.01 && (end.sx - 1.0).abs() < 0.01 && (end.sy - 1.0).abs() < 0.01);
        assert_eq!(penguin.slide_fade(2.37), 0.0);
        assert!(!penguin.busy(2.37) && !penguin.slide && penguin.jump.is_none());
        penguin.show(3.0, &mut || 0.4);
        assert!(penguin.special_next && !penguin.slide);
        assert_eq!(penguin.jump.as_ref().unwrap().long, 1.15); // original flap
        for interruption in 0..7 {
            let mut penguin = Pet::new("penguin", "hat");
            penguin.sit(0.0, Some((16.0, 20.0, 32.0)), true);
            penguin.show(1.0, &mut || 0.4);
            match interruption {
                0 => penguin.sit(1.65, None, true),
                1 => { penguin.lift(1.65); },
                2 => penguin.sleep(1.65, true),
                3 => penguin.dress("cat", "hat"),
                4 => penguin.hop(1.65, 6.0),
                5 => penguin.eat(1.8),
                _ => penguin.show(1.65, &mut || 0.4),
            }
            assert!(!penguin.slide && penguin.slide_fade(1.7) == 0.0, "{interruption}");
        }
        for id in super::super::yard::KINDS.into_iter().filter(|id| *id != "penguin") {
            let mut pet = Pet::new(id, "none");
            pet.sit(0.0, Some((16.0, 20.0, 32.0)), true);
            pet.show(1.0, &mut || 0.4);
            assert!(!pet.slide && pet.slide_fade(1.65) == 0.0, "{id}");
        }
    }

    #[test]
    fn penguin_slide_native_frames() {
        use crate::paint::{r, TEXT};
        let Some(mut p) = Paint::off((720.0, 414.0), 2.0) else { return };
        p.begin();
        for dark in [false, true] {
            let y = if dark { 207.0 } else { 0.0 };
            p.fill(r(0.0, y, 720.0, 207.0), 0.0, if dark { 0x202534ff } else { 0xf3e9dbff });
            let tint = if dark { 0xfff0dbff } else { 0x493120ff };
            let capsule = if dark { 0x11151dff } else { 0xfffcf8ff };
            for (n, time) in [0.0, 0.25, 0.49, 0.82, 1.12, 1.37].into_iter().enumerate() {
                let x = 56.0 + n as f32 * 120.0;
                p.fill(r(x - 26.0, y + 118.0, 52.0, 34.0), 17.0, capsule);
                p.fill(r(x - 36.0, y + 160.0, 72.0, 34.0), 17.0, capsule);
                for (cy, size) in [(y + 54.0, 78.0), (y + 135.0, 32.0), (y + 177.0, 24.0)] {
                    let mut pet = Pet::new("penguin", "none");
                    pet.sit(0.0, Some((x, cy, size)), true);
                    pet.show(1.0, &mut || 0.4);
                    pet.draw(&mut p, 1.0 + time, 0.0, 0.0);
                }
                p.text(&format!("{time:.2}s"), TEXT, r(x - 26.0, y + 95.0, 64.0, 18.0), tint);
            }
        }
        p.end().expect("native penguin slide frames");
        let pixels = p.dots();
        for theme in 0..2 {
            for n in 0..6 {
                for (top, bottom) in [(8, 94), (118, 152), (160, 194)] {
                    let x = (56 + n * 120) * 2;
                    let y = theme * 414;
                    let cell = ((y + top * 2)..(y + bottom * 2)).flat_map(|row| pixels[row * 1440 + x - 80..row * 1440 + x + 80].iter());
                    assert!(cell.clone().any(|q| q == &[0xff, 0xfa, 0xf7, 0xff]), "penguin belly missing: {theme}, {n}, {top}");
                    // At full frost opacity the native trail is present at every scale.
                    assert_eq!(cell.clone().any(|q| q[0].abs_diff(0xf6) <= 3 && q[1].abs_diff(0xd7) <= 3 && q[2].abs_diff(0x85) <= 3 && q[3] == 255), n == 2 || n == 3, "frost: {theme}, {n}, {top}");
                }
            }
        }
        p.dump("penguin-slide-native-frames");
    }

    #[test]
    fn owl_rope_lifecycle() {
        let mut owl = Pet::new("owl", "none");
        owl.sit(0.0, Some((16.0, 20.0, 32.0)), true);
        owl.show(1.0, &mut || 0.4);
        assert!(owl.rope && !owl.special_next && owl.busy(1.1) && !owl.slight(1.1));
        for n in 0..3 {
            let at = 1.0 + n as f64 * 0.52;
            let (front, fade) = owl.rope_frame(at + 0.26).unwrap();
            assert!(front > 0.99 && (0.0..=1.0).contains(&fade));
            assert!(owl.jump.as_ref().unwrap().now(at + 0.26).unwrap().y < -6.9);
            if n > 0 {
                assert!(owl.rope_frame(at).unwrap().0 < -0.99);
            }
        }
        assert!(owl.rope_frame(0.99).is_none());
        assert!(owl.rope_frame(2.57).is_none());
        assert!(!owl.busy(2.57) && !owl.rope);
        owl.show(3.0, &mut || 0.4);
        assert!(owl.special_next && !owl.rope && owl.rope_frame(3.5).is_none());
        assert_eq!(owl.jump.as_ref().unwrap().long, 1.0); // original owl turn
        assert!(owl.jump.as_ref().unwrap().now(3.2).unwrap().sx < 0.0);
        owl.show(5.0, &mut || 0.4);
        assert!(owl.rope_frame(5.3).is_some());
        owl.lift(5.3);
        assert!(!owl.rope && owl.rope_frame(5.4).is_none());
        for interruption in 0..4 {
            let mut other = Pet::new("owl", "hat");
            other.sit(0.0, Some((16.0, 20.0, 32.0)), true);
            other.show(1.0, &mut || 0.4);
            match interruption {
                0 => other.sit(1.2, None, true),
                1 => other.sleep(1.2, true),
                2 => other.dress("cat", "hat"),
                _ => other.hop(1.2, 6.0),
            }
            assert!(!other.rope && other.rope_frame(1.3).is_none(), "{interruption}");
        }
        for id in super::super::yard::KINDS.into_iter().filter(|id| *id != "owl") {
            let mut pet = Pet::new(id, "none");
            pet.sit(0.0, Some((16.0, 20.0, 32.0)), true);
            pet.show(1.0, &mut || 0.4);
            assert!(!pet.rope && pet.rope_frame(1.2).is_none(), "{id}");
        }
    }

    /// The real Direct2D compositor captures successive rope positions, both sizes and themes.
    #[test]
    fn owl_rope_native_frames() {
        use crate::paint::{r, TEXT};
        let Some(mut p) = Paint::off((720.0, 326.0), 2.0) else { return };
        p.begin();
        for dark in [false, true] {
            let y = if dark { 163.0 } else { 0.0 };
            p.fill(r(0.0, y, 720.0, 163.0), 0.0, if dark { 0x202534ff } else { 0xf3e9dbff });
            let tint = if dark { 0xfff0dbff } else { 0x493120ff };
            for (n, time) in [0.07, 0.13, 0.26, 0.39, 0.52, 0.78].into_iter().enumerate() {
                let x = 56.0 + n as f32 * 120.0;
                for (cy, size) in [(y + 61.0, 78.0), (y + 133.0, 32.0)] {
                    let mut pet = Pet::new("owl", "none");
                    pet.sit(0.0, Some((x, cy, size)), true);
                    pet.show(1.0, &mut || 0.4);
                    assert!(pet.rope_frame(1.0 + time).is_some());
                    pet.draw(&mut p, 1.0 + time, 0.0, 0.0);
                }
                p.text(&format!("{time:.2}s"), TEXT, r(x - 24.0, y + 97.0, 64.0, 18.0), tint);
            }
        }
        p.end().expect("native owl rope frames");
        let pixels = p.dots();
        assert!(pixels.iter().any(|q| q[0] == 0xca && q[1] == 0xe1 && q[2] == 0x69 && q[3] == 255), "actual rope pixels missing");
        p.dump("owl-rope-native-frames");
    }
    #[test]
    fn carrying() {
        let mut p = Pet::new("cat", "hat");
        p.sit(0.0, Some((10.0, 20.0, 64.0)), true);
        assert_eq!(p.lift(1.0), (10.0, 20.0));
        p.carry((50.0, 60.0), 12.0, 2.1);
        assert!(p.has(60.0, 70.0) && p.place().0 == 50.0);
        p.sit(2.0, Some((10.0, 20.0, 64.0)), false);
        assert!(!p.held && p.busy(2.1), "возвращается не рывком");
        assert_eq!(p.tilt.x(3.0), 0.0);
    }
}
