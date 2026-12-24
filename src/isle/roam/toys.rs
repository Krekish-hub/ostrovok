//! Игрушки питомца: автомат с пробками, шарик, доска, свет на полу и всё, что летит и сыплется.
use super::SIDE;
use crate::isle::anim::*;
use crate::paint::{mix, r, Paint, C, R};

/// Праздничные цвета: конфетти, ноты, свет на полу.
pub const PARTY: [C; 6] = [0xff6f91ff, 0xffd45eff, 0x5fe0a4ff, 0x6fb6ffff, 0xc79bffff, 0xff9a5aff];
pub const RED: C = 0xff5a6eff;

const GUN: f32 = 0.66;
/// Дуло автомата, от места, где его держат.
const MUZZLE: (f32, f32) = (67.0 * GUN, -10.5 * GUN);
/// Середина шарика и толщина доски, от ног.
pub const BALLOON: (f32, f32) = (0.0, -SIDE - 74.0);
pub const BOARD: f32 = 4.4;

/// Насколько мельче всё на дальних волнах.
pub fn depth(near: f32) -> f32 {
    0.70 + 0.32 * near
}

fn see(c: C, k: f32) -> C {
    c & !255 | ((c & 255) as f32 * k.clamp(0.0, 1.0)) as u32
}

// ---------- автомат ----------

/// Игрушечный: мятный пластик, жёлтый рожок, оранжевый кончик, как у водяных пистолетов. Клетка 100 на 44, смотрит вправо.
const AK: [(&str, C); 17] = [
    ("M2 15.5C2 13.6 3.4 12.8 5.2 13.1L24 16V23.2L8 28.6C4.4 29.8 2 28.2 2 25Z", 0xf2a35aff),
    ("M3.4 24.4C5 25.6 6.6 25.6 8.4 25L24 20.4V23.2L8 28.6C4.7 29.7 2.7 28.4 3.4 24.4Z", 0xd98440ff),
    ("M28 23H35.4L32.7 33C32.1 35.3 30 36.2 27.9 35.5C25.8 34.8 25.1 33.1 25.7 31Z", 0xe0904aff),
    ("M39.4 23H49.6C50.1 29 52.6 33.9 56.9 38C57.9 39 57.6 40.2 56.4 40.7L51.6 42.6C50.4 43.1 49.4 42.8 48.6 42C43 36.5 39.8 30 39.4 23Z", 0xffd45eff),
    ("M42.7 23H45.2C45.7 30 48.4 36 53.3 41.9L51.6 42.6C46.4 36.8 43.3 30.2 42.7 23Z", 0xffe59aff),
    ("M55 8.6H73.5V13H55Z", 0x45a596ff),
    ("M55 12.2H74C75.8 12.2 77 13.4 77 15.2V19.2C77 21 75.8 22.2 74 22.2H55Z", 0xf2a35aff),
    ("M57 18.8H76.9V19.2C76.9 21 75.7 22.2 74 22.2H57Z", 0xd98440ff),
    ("M76.5 15H91V19.2H76.5Z", 0x7c8aa5ff),
    ("M81.7 15.3L82.9 8.4H86.1L87.3 15.3Z", 0x7c8aa5ff),
    ("Q88.5 11.9 9.5 10.4 3.4", 0xff6b3dff),
    ("Q90.2 13.5 6.1 2.6 1.3", 0xffa27eff),
    ("M22 13.7C22 12 23.1 10.9 24.8 10.9H53.2C54.9 10.9 56 12 56 13.7V21.5C56 23.2 54.9 24.2 53.2 24.2H24.8C23.1 24.2 22 23.2 22 21.5Z", 0x5cc8b5ff),
    ("M25 11C25.2 8.9 26.8 7.8 29 7.8H47.5C50.3 7.8 52 9 52.6 11Z", 0x8fe3d3ff),
    ("M22 20.8H56V21.5C56 23.2 54.9 24.2 53.2 24.2H24.8C23.1 24.2 22 23.2 22 21.5Z", 0x45a596ff),
    ("M30.5 12.7L31.9 15.8L35.3 16.1L32.7 18.3L33.5 21.6L30.5 19.8L27.5 21.6L28.3 18.3L25.7 16.1L29.1 15.8Z", 0xfff3c4ff),
    ("O49.5 17.2 1.9", 0x2f8a7cff),
];
/// Скоба, рёбра на рожке и рычажок.
const LINES: [(&str, C, f32); 3] = [
    ("M35.3 24.2V27.2C35.3 29.2 37.2 29.9 39.7 29", 0x3f9a8bff, 1.7),
    ("M41 28.7L50.2 27.8M43 33.2L52 31.6M46.2 37.6L54.7 35.6", 0xe5b23cff, 1.1),
    ("M40 14.6H46.5", 0x2f8a7cff, 1.6),
];
/// Рукоятка и цевьё: за них и держит.
const GRIP: (f32, f32) = (31.0, 28.0);
const FORE: (f32, f32) = (65.0, 21.0);

/// Где его держат, от ног. Поднятый отводит вбок, иначе ствол закрывал бы мордочку.
fn hold(up: f32) -> (f32, f32) {
    let k = (up / 80.0).clamp(0.0, 1.0);
    (9.0 + 20.0 * k, -17.0 - 1.0 * k)
}

/// Дуло, от ног питомца, и куда оно смотрит.
pub fn muzzle(side: f32, up: f32) -> ((f32, f32), (f32, f32)) {
    let (s, c) = (-up).to_radians().sin_cos();
    let (at, (x, y)) = (hold(up), MUZZLE);
    ((side * (at.0 + x * c - y * s), at.1 + x * s + y * c), (side * c, s))
}

/// `up`: куда смотрит, в градусах вверх; `kick`: отдача от 0 до 1.
pub fn gun(p: &mut Paint, feet: (f32, f32), side: f32, up: f32, seen: f32, kick: f32, paw: C) {
    if seen <= 0.01 {
        return;
    }
    let own = hold(up);
    let (x, y) = (feet.0 + side * own.0, feet.1 + own.1);
    let k = GUN * seen;
    let (s, c) = (-up).to_radians().sin_cos();
    // отдача назад вдоль ствола
    let back = -5.0 * kick;
    let (bx, by) = (x + side * back * c, y + back * s);
    // повернуть вокруг рукоятки, уменьшить и, если смотрит влево, отразить
    p.bend([side * c * k, s * k, -side * s * k, c * k, bx - side * k * (GRIP.0 * c - GRIP.1 * s), by - k * (GRIP.0 * s + GRIP.1 * c)]);
    // белая обводка наклейки: на любых обоях видно, что это игрушка
    for (d, _) in AK {
        p.icon(d, r(0.0, 0.0, 24.0, 24.0), 0xffffffff, 4.0);
    }
    for (d, c) in AK {
        p.figure(d, c);
    }
    for (d, c, bold) in LINES {
        p.icon(d, r(0.0, 0.0, 24.0, 24.0), c, bold);
    }
    for (x, y) in [FORE, GRIP] {
        let a = |far: f32| r(x - far, y - far, far * 2.0, far * 2.0);
        p.oval(a(7.4), mix(paw, 0x000000ff, 0.22));
        p.oval(a(6.2), paw);
    }
    p.pop();
}

// ---------- шарик и доска ----------

/// `k`: насколько надут, `lean`: как качнуло самого питомца.
pub fn balloon(p: &mut Paint, feet: (f32, f32), k: f32, lean: f32, t: f32) {
    let k = k.max(0.05);
    let hand = (feet.0, feet.1 - SIDE * 0.62);
    let knot = (feet.0 + lean * 0.7, feet.1 + BALLOON.1 + 27.0 * k + (1.0 - k) * 34.0);
    // нитка чуть провисает и колышется
    let mut was = hand;
    for n in 1..=10 {
        let f = n as f32 / 10.0;
        let to = (hand.0 + (knot.0 - hand.0) * f + (f * 6.0 + t * 2.2).sin() * 2.4 * (f * std::f32::consts::PI).sin(), hand.1 + (knot.1 - hand.1) * f);
        p.line(was, to, 0xffffffcc, 1.3);
        was = to;
    }
    p.spin(knot, lean * 0.6);
    p.bend([1.25 * k, 0.0, 0.0, 1.25 * k, knot.0 - 20.0 * 1.25 * k, knot.1 - 42.0 * 1.25 * k]);
    p.figure("M20 2C30 2 37 9.5 37 19C37 29.5 28 38 20 40C12 38 3 29.5 3 19C3 9.5 10 2 20 2Z", RED);
    p.figure("M20 40C28 38 37 29.5 37 19C37 14.5 35.4 10.4 32.8 7.4C34 21 27 32 12.5 36.3C14.9 38.1 17.5 39.4 20 40Z", 0xe0405aff);
    p.figure("M16.8 43.6L20 39.3L23.2 43.6C21.2 44.5 18.8 44.5 16.8 43.6Z", 0xe0405aff);
    p.figure("M10 17C9.4 12.5 12.2 8.3 16 7.2C17.6 6.8 18 8.6 16.6 9.3C13.9 10.7 12.6 13.3 12.7 16.7C12.7 18.5 10.3 18.7 10 17Z", 0xffffffb0);
    p.pop();
    p.pop();
}

pub fn board(p: &mut Paint, feet: (f32, f32), k: f32, side: f32) {
    let s = 0.92 * k;
    p.bend([side * s, 0.0, 0.0, s, feet.0 - side * 50.0 * s, feet.1 - 7.5 * s]);
    p.figure("M20 10L13 18.5C12.6 19.2 13.3 19.7 14 19.4L29 12Z", 0x2f8fc0ff);
    p.figure("M1.5 4.5C16 1.5 66 .5 98 0C99.2 0 99.5 1.2 98.7 2C89 10 62 13 40 13C20 13 6.5 11 1.2 6.2C.3 5.4 .5 4.7 1.5 4.5Z", 0xfff4e0ff);
    p.figure("M1.2 6.2C6.5 11 20 13 40 13C62 13 89 10 98.7 2C80 7.5 60 9 40 9C20 9 8 8 1.2 6.2Z", 0xe8cfa8ff);
    p.figure("M56 1.2L66 1C62.5 5 60.5 8.5 60 12C56.5 12.5 53.5 12.7 50.5 12.85C51 8.5 53 4.5 56 1.2Z", 0xff6f91ff);
    p.figure("M70 .9L74 .8C70.7 4.4 68.9 7.7 68.3 10.9L64.3 11.5C65 7.7 67 4.2 70 .9Z", 0x5fe0a4ff);
    p.pop();
}

/// Цветной свет под танцором: на каждую долю три пятна меняются местами.
pub fn floor(p: &mut Paint, (x, y): (f32, f32), beat: f32, k: f32) {
    if k <= 0.01 {
        return;
    }
    let was = p.alpha;
    for n in 0..3 {
        let turn = beat * 0.8 + n as f32 * std::f32::consts::TAU / 3.0;
        let (dx, dy) = (turn.sin() * 46.0, turn.cos() * 5.0);
        let c = PARTY[(n * 2 + beat as usize / 2) % PARTY.len()];
        let wide = 62.0 + 10.0 * (beat * std::f32::consts::PI).sin().abs();
        p.alpha = was * k;
        p.light(r(x + dx - wide, y + dy - 15.0, wide * 2.0, 30.0), 0.0, (x + dx, y + dy), (wide, 15.0), see(c, 0.62));
    }
    p.alpha = was;
}

// ---------- то, что летит ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Cork,
    Star,
    /// Последний выстрел очереди: разлетается конфетти.
    Rocket,
    Paper,
    Flash,
    Scrap,
    Drop,
    Dust,
    Note,
    Snore,
}

/// Одна частица. Место на экране, а не на листе: питомец убежит, а она останется.
pub struct Bit {
    pub what: What,
    pub at: (f32, f32),
    pub v: (f32, f32),
    pub turn: f32,
    pub spin: f32,
    pub born: f64,
    pub long: f32,
    pub size: f32,
    pub c: C,
}

impl Bit {
    pub fn end(&self) -> f64 {
        self.born + self.long as f64
    }

    /// false: погасла.
    pub fn step(&mut self, now: f64, dt: f32, floor: f32) -> bool {
        // тяжесть и сопротивление воздуха
        let (pull, drag) = match self.what {
            What::Cork => (1150.0, 0.2),
            What::Star => (0.0, 2.4),
            What::Rocket => (300.0, 0.6),
            What::Paper => (230.0, 2.3),
            What::Scrap => (900.0, 1.6),
            What::Drop => (1300.0, 0.0),
            What::Dust => (-30.0, 5.0),
            What::Note | What::Snore => (0.0, 0.7),
            What::Flash => (0.0, 0.0),
        };
        self.v.1 += pull * dt;
        let k = (-drag * dt).exp();
        self.v = (self.v.0 * k, self.v.1 * k);
        self.at = (self.at.0 + self.v.0 * dt, self.at.1 + self.v.1 * dt);
        self.turn += self.spin * dt;
        let t = (now - self.born) as f32;
        if self.what == What::Paper {
            // бумажка планирует из стороны в сторону
            self.at.0 += (t * 5.0 + self.spin).sin() * 26.0 * dt;
        }
        let rest = floor - if self.what == What::Cork { 3.0 } else { 1.0 };
        if self.at.1 > rest && matches!(self.what, What::Cork | What::Paper | What::Scrap) {
            self.at.1 = rest;
            // пробка подпрыгивает, остальное ложится
            if self.what == What::Cork && self.v.1 > 90.0 {
                (self.v, self.spin) = ((self.v.0 * 0.6, -self.v.1 * 0.42), self.spin * 0.6);
            } else {
                (self.v, self.spin) = ((0.0, 0.0), 0.0);
            }
        }
        now < self.end()
    }

    /// `by`: сдвиг с экрана на лист.
    pub fn draw(&self, p: &mut Paint, now: f64, by: (f32, f32)) {
        let t = (now - self.born) as f32 / self.long;
        let (x, y, s) = (self.at.0 + by.0, self.at.1 + by.1, self.size);
        // к концу гаснет
        p.alpha = ((1.0 - t) / 0.3).clamp(0.0, 1.0);
        let cell = |p: &mut Paint, k: f32, turn: f32| {
            p.bend([k, 0.0, 0.0, k, x - 7.0 * k, y - 7.0 * k]);
            p.spin((7.0, 7.0), turn);
        };
        match self.what {
            What::Cork => {
                cell(p, 0.95 * s, self.turn);
                p.figure("M4 2.5H10L11.2 11.5H2.8Z", 0xe2b27aff);
                p.figure("M4 2.5H10L10.4 5.3H3.6Z", 0xff6b3dff);
            }
            What::Star | What::Rocket => {
                cell(p, if self.what == What::Star { 1.15 * s } else { 0.8 * s }, self.turn);
                p.figure("M7 .8L8.7 5L13.2 5.3L9.7 8.2L10.8 12.6L7 10.2L3.2 12.6L4.3 8.2L.8 5.3L5.3 5Z", self.c);
            }
            What::Flash => {
                p.alpha = 1.0;
                cell(p, s * (1.6 + 1.4 * t), self.turn);
                p.figure("M7 -2L8.6 4.2L14.5 2L10.5 6.9L16 9L9.9 9.6L11 15.5L7 11L3 15.5L4.1 9.6L-2 9L3.5 6.9L-.5 2L5.4 4.2Z", see(self.c, 1.0 - t * 0.8));
                p.figure("O7 7 3", 0xffffffff);
            }
            What::Paper => {
                // переворачивается на лету: то шире, то уже
                let k = (self.turn.to_radians() * 1.7).cos();
                p.push((x, y), (1.0, k.abs().max(0.15)), (0.0, 0.0));
                p.spin((x, y), self.turn);
                p.fill(R { x: x - 3.4 * s, y: y - 2.1 * s, w: 6.8 * s, h: 4.2 * s }, 0.8, if k > 0.0 { self.c } else { mix(self.c, 0xffffffff, 0.35) });
            }
            What::Scrap => {
                cell(p, 0.7 * s, self.turn);
                p.figure("M3 2C8 0 12 3 12 7C9 6 6 8 5 12C2 10 1 5 3 2Z", self.c);
            }
            What::Drop => {
                // капля вытянута туда, куда летит
                cell(p, 0.55 * s, self.v.1.atan2(self.v.0).to_degrees() - 90.0);
                p.figure("M7 1C9.4 4.6 10.6 6.7 10.6 8.7A3.6 3.6 0 0 1 3.4 8.7C3.4 6.7 4.6 4.6 7 1Z", self.c);
            }
            What::Dust => {
                p.alpha = 1.0 - t;
                cell(p, s * (0.8 + 1.1 * bend(OUT, t)), 0.0);
                p.figure("O7 7 5", self.c);
            }
            What::Note => {
                p.alpha = (t / 0.12).min(1.0) * ((1.0 - t) / 0.4).min(1.0);
                cell(p, 1.35 * s, 14.0 * (t * 9.0 + self.spin).sin());
                p.figure(if self.spin > 0.0 { "M5.3 2.2L12.3 .7V9.4A2.2 1.8 0 1 1 10.9 7.7V4.1L6.7 5V10.8A2.2 1.8 0 1 1 5.3 9.1Z" } else { "M6.6 1H8C8.2 3.3 11 3.9 10.9 7C10.4 5.7 9.2 5.2 8 5.2V10.6A2.3 1.9 0 1 1 6.6 8.9Z" }, self.c);
            }
            What::Snore => {
                p.alpha = (t / 0.2).min(1.0) * ((1.0 - t) / 0.5).min(1.0);
                cell(p, 0.6 * s * (0.7 + 0.8 * t), 8.0 * (t * 5.0).sin());
                p.icon("M3 3H11L3 11H11", r(0.0, 0.0, 24.0, 24.0), self.c, 2.2);
            }
        }
        p.pop();
        p.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falling() {
        // пробка подпрыгивает и ложится на пол, конфетти под пол не проваливается, и всё гаснет вовремя
        for (what, long) in [(What::Cork, 2.4), (What::Paper, 2.0), (What::Scrap, 0.9), (What::Dust, 0.5)] {
            let mut b = Bit { what, at: (100.0, 700.0), v: (30.0, -600.0), turn: 0.0, spin: 200.0, born: 0.0, long, size: 1.0, c: RED };
            let (mut t, mut n) = (0.0, 0);
            while b.step(t, 1.0 / 60.0, 900.0) {
                assert!(b.at.1 <= 900.0 && b.at.0.is_finite(), "{what:?} {:?}", b.at);
                t += 1.0 / 60.0;
                n += 1;
            }
            assert!((n as f32 / 60.0 - long).abs() < 0.05, "{what:?} {n}");
        }
        assert!(depth(0.0) < depth(1.0) && depth(1.0) <= 1.05);
    }
}
