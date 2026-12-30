//! Дождь за окном: вечерняя улица уходит вдаль размытыми огнями, по стеклу бегут капли.
//! Под музыку фонари дышат каждый своей нотой: ближние басом, дальние верхами.
use std::rc::Rc;
use super::deep::{pair, thread, Batch};
use super::ear::Song;
use super::scenes::*;
use crate::paint::{color, ease, mix, Paint, C};
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Matrix3x2;

/// Окно дома вдалеке, размытое до кружка.
struct Lamp {
    x: f32,
    y: f32,
    size: f32,
    ink: C,
    k: f32,
    ear: f32,
    shift: f32,
}

/// Где улица сходится в точку.
const FAR: f32 = 632.0;
/// Сколько фонарей на каждой стороне и сколько машин в каждую сторону.
const POSTS: usize = 11;
const CARS: usize = 7;

/// Капля на стекле. Ползёт рывками: копится, срывается и снова стоит.
struct Drop {
    x: f32,
    size: f32,
    pace: f32,
    shift: f32,
}

pub struct Rain {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    disc: ID2D1Bitmap1,
    bead: ID2D1Bitmap1,
    thread: ID2D1Bitmap1,
    batch: Batch,
    lamps: Vec<Lamp>,
    drops: Vec<Drop>,
    /// Капельки, которые просто сидят.
    still: Vec<(f32, f32, f32)>,
}

/// Кружок размытого огня: ровная середина и чуть более яркий ободок, как у настоящего объектива.
fn disc(p: &Paint) -> Result<ID2D1Bitmap1> {
    const N: usize = 96;
    let mut px = vec![0u8; N * N * 4];
    for (n, q) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((n % N) as f32 - 47.5, (n / N) as f32 - 47.5);
        let d = x.hypot(y) / 46.0;
        q.fill((soft((1.0 - d) / 0.10) * (0.66 + 0.34 * soft((d - 0.72) / 0.22)) * 255.0) as u8);
    }
    p.bitmap(&px, N as u32, N as u32)
}

/// Капля: тёмный верх, светлый низ и блик, потому что стекло переворачивает улицу.
fn bead(p: &Paint) -> Result<ID2D1Bitmap1> {
    const N: usize = 48;
    let mut px = vec![0u8; N * N * 4];
    for (n, q) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((n % N) as f32 - 23.5, (n / N) as f32 - 23.5);
        let d = x.hypot(y) / 22.5;
        let shape = soft((1.0 - d) / 0.12);
        let low = soft((y / 22.5 + 0.35) / 1.1) * soft(1.25 - d * 0.8);
        let shine = soft(1.0 - (x + 7.5).hypot(y + 9.0) / 5.5);
        let (light, solid) = ((0.62 * low + shine).min(1.0) * shape, shape * (0.34 + 0.5 * low + shine).min(1.0));
        q[..3].fill((light * 255.0) as u8);
        q[3] = (solid.max(light) * 255.0) as u8;
    }
    p.bitmap(&px, N as u32, N as u32)
}

impl Rain {
    pub fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Rain> {
        let (top, low, haze, ink) = (rgb(tone.top), rgb(tone.low), rgb(tone.haze), rgb(tone.ink));
        let sky = kit.sky(p, wide, k, super::scenes::SkyKind::Rain, tone, [0; 4], move |x, y| {
            let u = (x / wide - 0.5).abs() * 2.0;
            let c = blend(top, low, soft(y / 700.0) * 0.8);
            // в конце улицы стоит зарево
            let near = 1.0 - ((x - wide * 0.5) / wide).hypot((y - FAR) / 700.0) * 2.1;
            let c = blend(c, haze, 0.62 * soft(near) + 0.04 * wave(41, x / 260.0 + y / 300.0).max(0.0));
            // дома по сторонам, чем ближе, тем выше; края размыты, как и всё за стеклом
            let house = |side: f32| {
                let n = ((x + side) / 150.0).floor();
                FAR - (40.0 + 560.0 * u.powf(1.25)) * (0.80 + 0.26 * wave(83, n * 1.7))
            };
            let roof = (house(0.0) + house(26.0) + house(-26.0) + house(13.0) + house(-13.0)) / 5.0;
            let c = blend(c, ink, 0.62 * soft((y - roof) / 60.0 + 0.5) * soft((FAR + 70.0 - y) / 90.0) * soft(u * 5.0));
            // мокрая дорога светлее к середине
            let road = soft((y - FAR) / 60.0);
            blend(c, blend(ink, haze, 0.20 * (1.0 - u)), 0.8 * road)
        })?;
        let (a, b) = pair(&tone);
        let mut dice = Dice::new(17);
        let warm = [0xffb45cff, 0xffd59aff, mix(tone.light, 0xffffffff, 0.3), a, b, mix(a, tone.light, 0.4)];
        let many = (wide / 17.0) as usize;
        let mut lamps: Vec<Lamp> = (0..many).map(|_| {
            // окна горят на домах, а не в небе над улицей
            let side = dice.one().powf(0.6);
            let x = wide * 0.5 * (1.0 + side * if dice.one() < 0.5 { 1.04 } else { -1.04 });
            Lamp {
                x,
                y: FAR - 14.0 - (30.0 + 470.0 * side.powf(1.25)) * dice.one(),
                size: 4.0 + 13.0 * side * dice.between(0.6, 1.2),
                ink: warm[(dice.one() * 5.99) as usize],
                k: dice.between(0.05, 0.24),
                ear: dice.one(),
                shift: dice.between(0.0, 6.3),
            }
        }).collect();
        // крупные и бледные позади мелких и ярких
        lamps.sort_by(|a, b| b.size.total_cmp(&a.size));
        let drops = (0..(wide / 62.0) as usize).map(|_| Drop { x: dice.between(0.0, wide), size: 4.0 + 6.5 * dice.one().powi(2), pace: dice.between(0.018, 0.055), shift: dice.between(0.0, 40.0) }).collect();
        let still = (0..(wide / 6.0) as usize).map(|_| (dice.between(0.0, wide), dice.between(0.0, TALL), 1.2 + 5.2 * dice.one().powi(4))).collect();
        Ok(Rain { wide, k, tone, sky, disc: disc(p)?, bead: bead(p)?, thread: thread(p)?, batch: Batch::new(p)?, lamps, drops, still })
    }

    fn round(&mut self, x: f32, y: f32, w: f32, h: f32, c: C) {
        self.batch.push(D2D_RECT_F { left: x - w, top: y - h, right: x + w, bottom: y + h }, color(c, 1.0), Matrix3x2::identity());
    }

    pub fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, m: &Mouse, s: &Song) {
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 5.0), 0.0);
        let mid = self.wide / 2.0 + drift(m, self.wide, 8.0);
        kit.glow(p, mid, FAR, self.wide * 0.42, 260.0, see(self.tone.haze, (0.55 * s.low + 0.25 * s.kick) * s.on));
        let dim = 0.45 + 0.55 * self.tone.lamp();
        // курсор как фонарик: огни рядом с ним ярче
        let by = |x: f32, y: f32| m.here.x * (1.0 - (x - m.sx.x).hypot(y - m.sy.x) / 300.0).max(0.0);
        let lamps = std::mem::take(&mut self.lamps);
        for q in &lamps {
            let x = q.x + drift(m, self.wide, 8.0 + q.size);
            let (own, near) = (s.at(q.ear), by(x, q.y));
            let k = q.k * (0.86 + 0.14 * (t * 0.9 + q.shift).sin()) * (1.0 - 0.3 * s.on + 2.6 * own + 0.9 * near);
            self.round(x, q.y, q.size * (1.0 + 0.25 * own), q.size * (1.0 + 0.25 * own), see(q.ink, (k * dim).min(0.9)));
        }
        self.lamps = lamps;
        // огонь на расстоянии `f` (1 рядом, 0 в бесконечности) и его полоса на мокром асфальте
        let mut fire = |x: f32, y: f32, size: f32, wet: f32, k: f32, c: C| {
            kit.glow(p, x, y, size * 3.2, size * 3.2, see(c, 0.22 * k));
            kit.glow(p, x, wet, size * 1.25, size * 5.2, see(c, 0.46 * k));
            self.batch.push(D2D_RECT_F { left: x - size, top: y - size, right: x + size, bottom: y + size }, color(see(c, k.min(0.92)), 1.0), Matrix3x2::identity());
        };
        for i in (0..POSTS).rev() {
            let f = 1.0 / (1.12 + 0.92 * i as f32);
            let own = s.at(i as f32 / POSTS as f32);
            for side in [-1.0, 1.0] {
                let (x, y) = (mid + side * self.wide * 0.60 * f + drift(m, self.wide, 26.0 * f), FAR - 505.0 * f);
                let near = by(x, y);
                let k = dim * (0.34 + 0.22 * (1.0 - f)) * (1.0 - 0.35 * s.on + 1.7 * own + 0.5 * near);
                fire(x, y, (56.0 * f + 2.5) * (1.0 + 0.30 * own + 0.08 * near), FAR + 470.0 * f, k, if i % 3 == 1 { 0xffd9a0ff } else { 0xffb25aff });
            }
        }
        // машины: от нас красные огни, навстречу белые
        for i in 0..CARS * 2 {
            let away = i % 2 == 0;
            let u = (t * (0.034 + 0.004 * (i % 5) as f32) + i as f32 * 0.137 + 0.09 * (i % 3) as f32).fract();
            let f = 1.0 / (0.92 + 15.0 * if away { u } else { 1.0 - u });
            let lane = if away { 0.16 } else { -0.16 } * self.wide * f;
            let k = dim * soft((1.0 - u) / 0.12) * soft(u / 0.05) * (0.62 + 0.5 * s.kick * s.on);
            for side in [-1.0, 1.0] {
                let x = mid + lane + side * 72.0 * f + drift(m, self.wide, 30.0 * f);
                fire(x, FAR + 250.0 * f, 27.0 * f + 1.6, FAR + 420.0 * f, k, if away { 0xff4a3cff } else { 0xfff1d6ff });
            }
        }
        self.batch.flush(&self.disc, true);
        // сам дождь: наискосок, дальний мельче и бледнее
        let fast = 1.0 + 0.25 * s.on * s.mid;
        for i in 0..110u32 {
            let far = (i % 4) as f32 / 3.0;
            let (seed, v) = (Dice::new(i + 700).one(), 780.0 + 620.0 * far);
            let u = (t * v * fast.min(1.0) + seed * 9000.0).rem_euclid(TALL + 260.0);
            let x = (seed * 7919.0 + (i as f32 * 131.7)).rem_euclid(self.wide + 200.0) - u * 0.10;
            let long = 34.0 + 52.0 * far;
            self.batch.line((x, u - 130.0), (x - long * 0.10, u - 130.0 + long), 0.8 + 0.5 * far, see(self.tone.light, 0.05 + 0.10 * far + 0.12 * s.high * s.on));
        }
        // капли бегут по стеклу и оставляют мокрый след
        let drops = std::mem::take(&mut self.drops);
        let mut heads = Vec::new();
        for (n, q) in drops.iter().enumerate() {
            let way = t * q.pace + q.shift;
            // ступеньки: почти стоит, потом скользит
            let part = way.fract() * 7.0;
            let y = (part.floor() + soft((part.fract() - 0.45) / 0.55)) / 7.0 * (TALL + 220.0) - 90.0;
            let seed = n as u32 * 17 + way.floor() as u32 * 97;
            let home = (q.x + way.floor() * 211.0).rem_euclid(self.wide);
            let at = |y: f32| home + 9.0 * wave(seed, y / 70.0) + 3.0 * wave(seed + 1, y / 19.0);
            let mut last = (at(y), y);
            for i in 1..=12 {
                let up = y - i as f32 * 15.0;
                let to = (at(up), up);
                self.batch.line(last, to, q.size * 0.55 * (1.0 - i as f32 / 13.0) + 0.5, see(self.tone.light, 0.10 * (1.0 - i as f32 / 12.5)));
                last = to;
            }
            heads.push((last, (at(y), y), q.size));
        }
        self.drops = drops;
        self.batch.flush(&self.thread, true);
        let still = std::mem::take(&mut self.still);
        for &(x, y, size) in &still {
            let near = m.here.x * (1.0 - (x - m.sx.x).hypot(y - m.sy.x) / 220.0).max(0.0);
            self.round(x, y, size, size * 1.08, see(self.tone.light, 0.42 + 0.4 * near));
        }
        self.still = still;
        for (tail, head, size) in heads {
            self.round(head.0, head.1, size, size * 1.28, see(self.tone.light, 0.80));
            self.round(tail.0, tail.1, size * 0.34, size * 0.36, see(self.tone.light, 0.30));
        }
        // щелчок разбивается о стекло брызгами, и они стекают
        for &(x, y, age) in &m.taps {
            let mut dice = Dice::new(x as u32 * 7 + y as u32);
            for _ in 0..20 {
                let (turn, far, size) = (dice.between(0.0, 6.3), dice.between(12.0, 92.0), dice.between(1.2, 4.6));
                let out = ease(age / 0.35) * far;
                let run = (age - 0.4 - dice.one() * 0.5).max(0.0).powi(2) * 34.0 * size;
                self.round(x + turn.cos() * out, y + turn.sin() * out * 0.8 + run, size, size * (1.0 + 0.1 * age), see(self.tone.light, 0.6 * soft((2.8 - age) / 1.0)));
            }
        }
        self.batch.flush(&self.bead, false);
        kit.glow(p, m.sx.x, m.sy.x, 260.0, 260.0, see(self.tone.light, 0.05 * m.here.x));
    }
}
