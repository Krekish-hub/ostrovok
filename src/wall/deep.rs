//! Две сцены, которым музыка к лицу: сияние над озером и медузы в глубине. И общая для сцен пачка кусочков:
//! видеокарта рисует её одним вызовом, поэтому тысяча отрезков стоит как один.
use std::rc::Rc;
use super::ear::Song;
use super::scenes::*;
use crate::paint::{color, ease, mix, Paint, C};
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Matrix3x2;

// ---------- пачка ----------

pub struct Batch {
    dc: ID2D1DeviceContext3,
    set: ID2D1SpriteBatch,
    to: Vec<D2D_RECT_F>,
    ink: Vec<D2D1_COLOR_F>,
    lean: Vec<Matrix3x2>,
}

/// Поперечник тонкой линии: мягкие края, полная середина.
pub fn thread(p: &Paint) -> Result<ID2D1Bitmap1> {
    let mut px = Vec::new();
    for a in [0u8, 0, 14, 184, 184, 14, 0, 0] {
        px.extend([a; 32]);
    }
    p.bitmap(&px, 8, 8)
}

impl Batch {
    pub fn new(p: &Paint) -> Result<Batch> {
        let dc: ID2D1DeviceContext3 = windows::core::Interface::cast(&p.dc)?;
        let set = unsafe { dc.CreateSpriteBatch()? };
        Ok(Batch { dc, set, to: Vec::new(), ink: Vec::new(), lean: Vec::new() })
    }

    pub fn push(&mut self, to: D2D_RECT_F, ink: D2D1_COLOR_F, lean: Matrix3x2) {
        self.to.push(to);
        self.ink.push(ink);
        self.lean.push(lean);
    }

    /// Отрезок толщиной `w`: рисовать картинкой `thread`.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: C) {
        if c & 255 == 0 {
            return;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = dx.hypot(dy).max(0.01);
        let (k, s) = (dx / long, dy / long);
        self.push(D2D_RECT_F { left: 0.0, top: -w * 2.1, right: long, bottom: w * 2.1 }, color(c, 1.0), Matrix3x2 { M11: k, M12: s, M21: -s, M22: k, M31: a.0, M32: a.1 });
    }

    #[cfg(test)]
    pub fn geometry_bits(&self) -> Vec<[u32; 14]> {
        self.to.iter().zip(&self.ink).zip(&self.lean).map(|((r, c), m)| {
            [r.left, r.top, r.right, r.bottom, c.r, c.g, c.b, c.a,
                m.M11, m.M12, m.M21, m.M22, m.M31, m.M32].map(f32::to_bits)
        }).collect()
    }

    /// Нарисовать всё накопленное одной картинкой. `glow`: свет складывается, как в жизни.
    pub fn flush(&mut self, pic: &ID2D1Bitmap1, glow: bool) {
        let n = self.to.len() as u32;
        if n == 0 {
            return;
        }
        unsafe {
            self.set.Clear();
            if self.set.AddSprites(n, self.to.as_ptr(), None, Some(self.ink.as_ptr()), Some(self.lean.as_ptr()), size_of::<D2D_RECT_F>() as u32, 0, size_of::<D2D1_COLOR_F>() as u32, size_of::<Matrix3x2>() as u32).is_ok() {
                self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                if glow {
                    self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_ADD);
                }
                self.dc.DrawSpriteBatch(&self.set, 0, n, pic, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_SPRITE_OPTIONS_NONE);
                self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }
        self.to.clear();
        self.ink.clear();
        self.lean.clear();
    }
}

// ---------- занавес света ----------

/// Полоса света: в ширину плавная, так что соседние складываются без швов, снизу яркая, кверху тает.
fn strip(p: &Paint) -> Result<ID2D1Bitmap1> {
    const W: usize = 16;
    const H: usize = 64;
    let mut px = vec![0u8; W * H * 4];
    for (n, q) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((n % W) as f32 + 0.5, (n / W) as f32 / (H - 1) as f32);
        let side = (x / W as f32 * std::f32::consts::PI).sin().powi(2);
        q.fill((side * y.powf(1.9) * soft((1.0 - y) / 0.17) * 255.0) as u8);
    }
    p.bitmap(&px, W as u32, H as u32)
}

pub struct Veil {
    batch: Batch,
    strip: ID2D1Bitmap1,
    /// Цвет у нижнего края и вверху.
    inks: (C, C),
}

/// Два соседних цвета к главному: зелёный и фиолетовый к синему, как в настоящем сиянии.
pub fn pair(t: &Tone) -> (C, C) {
    (mix(turned(t.haze, -68.0, 1.7), t.light, 0.20), beside(t, 48.0, 1.5))
}

/// Сосед главного цвета. Тёмный жёлтый смотрится болотным: такой осветляем до золотого.
pub fn beside(t: &Tone, deg: f32, rich: f32) -> C {
    let c = turned(t.haze, deg, rich);
    let v = rgb(c);
    let swamp = soft((v[0].min(v[1]) / v[0].max(v[1]).max(1.0) - 0.45) / 0.3) * (v[0].min(v[1]) > v[2] * 1.4) as u8 as f32;
    mix(c, mix(0xffc36aff, t.light, 0.25), 0.62 * swamp)
}

const SLOT: f32 = 11.0;

impl Veil {
    pub fn new(p: &Paint, tone: &Tone) -> Result<Veil> {
        Ok(Veil { batch: Batch::new(p)?, strip: strip(p)?, inks: pair(tone) })
    }

    #[allow(clippy::too_many_arguments)]
    /// `base`: где у занавеса нижний край, `power`: насколько он яркий, `pool`: отражение, если под ним вода.
    pub fn draw(&mut self, kit: &Kit, p: &Paint, (wide, base): (f32, f32), t: f32, power: f32, s: &Song, m: &Mouse, pool: Option<f32>) {
        if power < 0.01 {
            return;
        }
        // рассеянный свет вокруг: без него нижний край читался бы как силуэт горы
        if pool.is_none() {
            for i in 0..11 {
                let x = (i as f32 + 0.5) / 11.0 * wide;
                let own = s.at((x / wide - 0.5).abs() * 1.9);
                let seen = 0.5 + 0.5 * wave(461, x / 430.0 + t * 0.055);
                kit.glow(p, x, base + 10.0, wide / 7.0, 190.0 + 60.0 * own, see(self.inks.0, power * (0.05 + 0.16 * seen * seen) * (1.0 + 0.9 * own)));
            }
        }
        let turn = |shift: f32| match pool {
            // в воде всё вверх ногами, короче и дрожит
            Some(at) => Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: -0.62, M31: shift, M32: at * 1.62 },
            None => Matrix3x2::identity(),
        };
        for n in 0..3u32 {
            let c = n as f32;
            let mut x = -SLOT * 4.0;
            while x < wide + SLOT * 4.0 {
                let fold = 46.0 * (x * 0.0031 + t * 0.11 + c * 2.1).sin() + 26.0 * (x * 0.0077 - t * 0.17 + c * 4.0).sin() + 9.0 * (x * 0.021 + t * 0.4 + c).sin();
                let y = base - c * 62.0 + fold;
                let (ray, thin) = (wave(n * 13 + 401, x / 36.0 + t * 0.32), wave(n * 7 + 431, x / 13.0 - t * 0.5));
                let seen = 0.5 + 0.5 * wave(n * 5 + 461, x / 430.0 + t * 0.055 + c * 3.0);
                // бас посередине, верха по краям
                let own = s.at((x / wide - 0.5).abs() * 1.9);
                let near = m.here.x * (1.0 - (x - m.sx.x).abs() / 260.0).max(0.0);
                let tall = (170.0 + 190.0 * seen + 60.0 * ray) * (1.0 + 1.0 * own + 0.18 * s.kick * s.on + 0.22 * near);
                // у каждого занавеса своя сила: передний яркий, дальние едва видны
                let k = power * (0.05 + 1.25 * seen * seen) * [1.0, 0.62, 0.38][n as usize] * (0.72 + 0.28 * ray + 0.18 * thin) * (1.0 + 1.3 * own + 0.4 * s.kick * s.on + 0.7 * near) * if pool.is_some() { 0.50 } else { 1.0 };
                let shift = if pool.is_some() { 5.0 * (y * 0.06 + t * 1.7 + x * 0.02).sin() } else { 0.0 };
                for (high, bright, ink) in [(1.35, 0.55, self.inks.1), (0.72, 1.0, self.inks.0)] {
                    self.batch.push(D2D_RECT_F { left: x - SLOT, top: y - tall * high, right: x + SLOT, bottom: y }, color(see(ink, k * bright), 1.0), turn(shift));
                }
                x += SLOT;
            }
        }
        self.batch.flush(&self.strip, true);
    }

    /// Луч сверху: место у поверхности, наклон, ширина и длина.
    fn beam(&mut self, x: f32, lean: f32, w: f32, long: f32, c: C) {
        self.batch.push(D2D_RECT_F { left: -w, top: 0.0, right: w, bottom: long }, color(c, 1.0), Matrix3x2 { M11: 1.0, M12: 0.0, M21: -lean, M22: -1.0, M31: x + lean * long * 0.92, M32: long * 0.92 });
    }
}

// ---------- сияние ----------

/// Где вода начинается.
const POOL: f32 = 806.0;

pub struct Lights {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    rows: Vec<Layer>,
    stars: Vec<Star>,
    veil: Veil,
    batch: Batch,
    thread: ID2D1Bitmap1,
}

impl Lights {
    pub fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Lights> {
        let (top, low, haze) = (rgb(tone.top), rgb(tone.low), rgb(tone.haze));
        let sky = kit.sky(p, wide, k, super::scenes::SkyKind::Lights, tone, [0; 4], move |x, y| {
            // вода повторяет небо, но темнее
            let v = if y < POOL { y / POOL } else { 1.0 - (y - POOL) / (TALL - POOL) * 0.8 };
            let c = blend(top, low, v.powi(2) * 0.8);
            let c = blend(c, haze, 0.34 * (1.0 - (y - POOL).abs() / 230.0).clamp(0.0, 1.0).powi(2));
            blend(c, top, if y > POOL { 0.30 } else { 0.04 * wave(19, x / 300.0 + y / 500.0).max(0.0) })
        })?;
        let mut rows = Vec::new();
        for n in 0..2u32 {
            let near = n as f32;
            let top = |x: f32| {
                let side = ((x / wide - 0.5).abs() * 2.0).powi(2);
                let hill = 0.5 + 0.5 * wave(n * 9 + 71, x / (320.0 - 90.0 * near) + near * 5.0);
                // лес по гребню
                let tree = (x / (9.0 - 2.0 * near)).fract();
                let spike = (1.0 - (tree * 2.0 - 1.0).abs()) * (7.0 + 13.0 * near * side + 6.0 * wave(n + 83, (x / (9.0 - 2.0 * near)).floor() * 1.3));
                POOL + 2.0 - (26.0 + 74.0 * hill * (1.0 - 0.55 * near)) * (0.35 + 0.65 * side.max(1.0 - near)) - spike
            };
            let c = mix(mix(tone.haze, tone.low, 0.7), tone.ink, 0.62 + 0.36 * near);
            rows.push(kit.layer(p, wide, k, POOL - 150.0, |dc| unsafe {
                let mut line: Vec<_> = (0..=((wide + EDGE * 2.0) / 2.0) as i32).map(|i| at(i as f32 * 2.0 - EDGE, top(i as f32 * 2.0 - EDGE))).collect();
                line.extend([at(wide + EDGE, POOL), at(-EDGE, POOL)]);
                let brush = dc.CreateSolidColorBrush(&color(c, 1.0), None)?;
                dc.FillGeometry(&kit.path(&line, true)?, &brush, None);
                // и их тёмное отражение
                for (q, a) in [(0.75, 0.30), (0.45, 0.35)] {
                    let line: Vec<_> = line.iter().map(|v| at(v.X, POOL + (POOL - v.Y) * q)).collect();
                    let brush = dc.CreateSolidColorBrush(&color(see(c, a), 1.0), None)?;
                    dc.FillGeometry(&kit.path(&line, true)?, &brush, None);
                }
                Ok(())
            })?);
        }
        Ok(Lights { wide, k, tone, sky, rows, stars: starry(&mut Dice::new(61), 130, wide, 640.0), veil: Veil::new(p, &tone)?, batch: Batch::new(p)?, thread: thread(p)? })
    }

    pub fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, m: &Mouse, s: &Song) {
        let lamp = self.tone.lamp();
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 3.0), 0.0);
        let night = see(self.tone.light, lamp * lamp);
        twinkle(kit, p, &self.stars, night, t, drift(m, self.wide, 5.0), m, s);
        let power = 0.12 + 0.88 * lamp;
        self.veil.draw(kit, p, (self.wide, 640.0), t, power, s, m, None);
        self.veil.draw(kit, p, (self.wide, 640.0), t, power, s, m, Some(POOL));
        meteors(kit, p, self.wide, t, m, night);
        birds(kit, p, self.wide, t, m, &self.tone);
        for (n, row) in self.rows.iter().enumerate() {
            kit.put(p, &row.b, self.k, drift(m, self.wide, 6.0 + 9.0 * n as f32), row.top);
        }
        // туман над водой и блики
        for i in 0..3 {
            let span = self.wide + 1400.0;
            let x = (t * 6.0 + i as f32 * span / 3.0).rem_euclid(span) - 700.0;
            kit.glow(p, x, POOL + 4.0, 640.0, 26.0, see(self.tone.haze, 0.20 + 0.12 * s.low * s.on));
        }
        let shine = mix(self.veil.inks.0, self.tone.light, 0.35);
        for i in 0..64u32 {
            let near = (i as f32 + 0.5) / 64.0;
            let y = POOL + 8.0 + (TALL - POOL - 6.0) * near.powf(1.5);
            let x = (wave(i * 3 + 7, t * 0.05 + i as f32) * 0.5 + 0.5) * self.wide * 1.04 - 20.0;
            let own = s.at(i as f32 / 64.0);
            let k = (0.5 + 0.5 * (t * (0.6 + 0.5 * near) + i as f32 * 1.9).sin()).powi(2) * (0.10 + 0.34 * own + 0.12 * s.kick * s.on);
            let long = (16.0 + 70.0 * near) * (1.0 + 0.6 * own);
            self.batch.line((x - long, y), (x, y), 0.9 + 0.9 * near, see(shine, k * 0.7));
            self.batch.line((x, y), (x + long * 0.6, y), 0.9 + 0.9 * near, see(shine, k));
        }
        // щелчок по воде пускает круги
        for &(x, y, age) in m.taps.iter().filter(|q| q.1 > POOL) {
            for n in 0..3 {
                let u = age - n as f32 * 0.26;
                if u > 0.0 {
                    let size = 170.0 * ease(u / 1.9);
                    unsafe { p.dc.DrawEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: size, radiusY: size * 0.24 }, p.ink(see(shine, 0.5 * soft((1.7 - u) / 1.4))), 1.3, None) };
                }
            }
        }
        self.batch.flush(&self.thread, true);
        kit.glow(p, m.sx.x, m.sy.x, 300.0, 300.0, see(self.tone.light, 0.06 * m.here.x));
    }
}

// ---------- глубина ----------

struct Jelly {
    /// Дом, возле которого плавает.
    home: (f32, f32),
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    /// Где она в своём взмахе, от 0 до 1.
    beat: f32,
    pace: f32,
    /// Какую высоту звука она слушает.
    ear: f32,
    ink: C,
    lit: f32,
}

/// Самая далёкая медуза и насколько крупнее самая близкая.
const SMALL: f32 = 30.0;
const GROW: f32 = 104.0;

/// Взмах купола: сжимается быстро, раскрывается не спеша.
fn squeeze(beat: f32) -> f32 {
    if beat < 0.22 { soft(beat / 0.22) } else { soft(1.0 - (beat - 0.22) / 0.62) }
}

pub struct Deep {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    thread: ID2D1Bitmap1,
    batch: Batch,
    veil: Veil,
    jellies: Vec<Jelly>,
    motes: Vec<Star>,
    hits: u32,
}

impl Deep {
    pub fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Deep> {
        // днём вода светлее, но медузам нужен тёмный фон
        let (top, low, haze) = (rgb(tone.top), rgb(mix(tone.low, tone.top, 0.35 * tone.day)), rgb(mix(tone.haze, tone.low, 0.45 * tone.day)));
        let dark = rgb(tone.ink);
        let sky = kit.sky(p, wide, k, super::scenes::SkyKind::Deep, tone, [0; 4], move |x, y| {
            let v = y / TALL;
            let c = blend(blend(haze, low, 0.35), low, soft(v / 0.46).powf(0.75));
            let c = blend(c, top, soft((v - 0.22) / 0.62) * 0.9);
            let c = blend(c, dark, 0.45 * soft((v - 0.55) / 0.45));
            let far = ((x / wide - 0.5).abs() * 1.6).powi(2);
            blend(c, dark, (0.30 * far + 0.05 * wave(27, x / 260.0 + y / 340.0)).clamp(0.0, 1.0))
        })?;
        let (a, b) = pair(&tone);
        let mut dice = Dice::new(5);
        let many = (wide / 190.0).round().max(6.0) as usize;
        let mut jellies: Vec<Jelly> = (0..many).map(|n| {
            let near = (n as f32 + 0.5) / many as f32;
            // расставлены вразброс, но ровно: ни строя, ни кучи
            let (place, deep) = ((n as f32 * 0.618 + 0.23).fract(), (n as f32 * 0.755 + 0.31).fract());
            let home = ((0.05 + 0.90 * place) * wide, 270.0 + 560.0 * deep);
            let ink = mix(if n % 3 == 1 { b } else { a }, tone.light, dice.between(0.12, 0.42));
            Jelly { home, x: home.0, y: home.1, vx: 0.0, vy: 0.0, size: SMALL + GROW * near.powf(1.7), beat: dice.one(), pace: dice.between(0.26, 0.38), ear: dice.between(0.0, 0.75), ink, lit: 0.0 }
        }).collect();
        jellies.sort_by(|a, b| a.size.total_cmp(&b.size));
        let motes = starry(&mut Dice::new(33), 90, wide, TALL);
        Ok(Deep { wide, k, tone, sky, thread: thread(p)?, batch: Batch::new(p)?, veil: Veil::new(p, &tone)?, jellies, motes, hits: 0 })
    }

    pub fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, dt: f32, m: &Mouse, s: &Song) -> bool {
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 5.0), 0.0);
        // свет с поверхности
        for i in 0..7 {
            let c = i as f32;
            let x = (c + 0.5) / 7.0 * self.wide + 70.0 * (t * 0.07 + c * 2.0).sin() + drift(m, self.wide, 16.0);
            let k = (0.055 + 0.05 * (t * 0.21 + c * 1.7).sin()) * (1.0 + 2.4 * s.at(c / 9.0));
            self.veil.beam(x, 0.20 + 0.10 * (t * 0.09 + c).sin(), 90.0 + 34.0 * (c * 2.3).sin(), 760.0 + 130.0 * (c * 1.3).sin(), see(self.tone.light, k));
        }
        self.veil.batch.flush(&self.veil.strip, true);
        kit.glow(p, self.wide / 2.0, 0.0, self.wide * 0.6, 420.0, see(self.tone.haze, 0.16 + 0.20 * s.kick * s.on));
        // взвесь медленно поднимается
        for (n, q) in self.motes.iter().enumerate() {
            let far = 0.3 + 0.7 * (n % 5) as f32 / 4.0;
            let y = (q.y - t * (5.0 + 11.0 * far) * q.pace).rem_euclid(TALL + 40.0) - 20.0;
            let x = (q.x + 16.0 * (t * 0.3 * q.pace + q.shift).sin() + drift(m, self.wide, 22.0 * far)).rem_euclid(self.wide);
            let near = m.here.x * (1.0 - (x - m.sx.x).hypot(y - m.sy.x) / 240.0).max(0.0);
            let k = (0.16 + 0.12 * (t * q.pace + q.shift).sin()) * far + 0.45 * near + 0.5 * s.at(0.55 + 0.45 * (n % 9) as f32 / 9.0);
            kit.dot(p, x, y, q.size * (0.7 + 0.6 * far), see(self.tone.light, k));
        }
        let tap = m.taps.last().filter(|q| q.2 < dt * 1.5 + 0.001).copied();
        let hit = s.hits != self.hits && s.on > 0.2;
        self.hits = s.hits;
        let mut busy = false;
        for (n, a) in self.jellies.iter_mut().enumerate() {
            let near = (a.size - SMALL) / GROW;
            // на удар музыки сжимаются все разом, если успели раскрыться
            if hit && a.beat > 0.34 {
                a.beat = 0.0;
            }
            let own = s.at(a.ear);
            a.beat += dt * a.pace * (1.0 + 0.5 * s.on);
            if a.beat >= 1.0 {
                a.beat -= 1.0;
            }
            let q = squeeze(a.beat);
            let push = if a.beat < 0.22 { 95.0 } else { 0.0 };
            let (hx, hy) = (a.home.0 + 90.0 * (t * 0.06 + n as f32 * 1.7).sin(), a.home.1 + 60.0 * (t * 0.085 + n as f32 * 2.9).sin());
            let (mut ax, mut ay) = ((hx - a.x) * 0.10, (hy - a.y) * 0.30 + 9.0 - push * (0.7 + 0.5 * near));
            // к свету курсора тянутся, но близко не подплывают
            let (dx, dy) = (m.sx.x - a.x, m.sy.x - a.y);
            let d = dx.hypot(dy).max(1.0);
            let pull = m.here.x * (1.0 - d / 620.0).max(0.0) * ((d - 90.0 - a.size) / 90.0).clamp(-1.0, 1.0) * 62.0;
            (ax, ay) = (ax + dx / d * pull, ay + dy / d * pull);
            if let Some((tx, ty, _)) = tap {
                let (dx, dy) = (a.x - tx, a.y - ty);
                let d = dx.hypot(dy).max(10.0);
                let k = 300.0 * (1.0 - d / 520.0).max(0.0);
                (a.vx, a.vy) = (a.vx + dx / d * k, a.vy + dy / d * k);
                if k > 0.0 {
                    (a.beat, a.lit) = (0.0, 1.0);
                }
            }
            a.vx += (ax - a.vx * 1.1) * dt;
            a.vy += (ay - a.vy * 1.1) * dt;
            a.x += a.vx * dt;
            a.y += a.vy * dt;
            a.lit += ((0.75 * own + 0.35 * s.kick * s.on) - a.lit) * (1.0 - (-dt * if own > a.lit { 18.0 } else { 3.0 }).exp());
            busy |= a.vx.hypot(a.vy) > 40.0;
            a.show(kit, p, &mut self.batch, t, q, near, drift(m, self.wide, 10.0 + 34.0 * near), self.tone.light);
        }
        self.batch.flush(&self.thread, true);
        // щелчок выпускает пузыри
        for (n, &(x, y, age)) in m.taps.iter().enumerate() {
            let mut dice = Dice::new(n as u32 * 31 + x as u32);
            for _ in 0..11 {
                let (ax, size, pace, late) = (dice.between(-34.0, 34.0), dice.between(2.0, 7.5), dice.between(70.0, 190.0), dice.between(0.0, 0.5));
                let u = age - late;
                if u > 0.0 {
                    let k = soft(u / 0.15) * soft((2.4 - u) / 0.9);
                    let to = at(x + ax * ease(u / 1.2) + 5.0 * (u * 6.0 + ax).sin(), y - pace * u);
                    unsafe { p.dc.DrawEllipse(&D2D1_ELLIPSE { point: to, radiusX: size, radiusY: size }, p.ink(see(self.tone.light, 0.5 * k)), 1.1, None) };
                    kit.dot(p, to.X - size * 0.35, to.Y - size * 0.35, size * 0.22, see(0xffffffff, 0.6 * k));
                }
            }
        }
        kit.glow(p, m.sx.x, m.sy.x, 300.0, 300.0, see(self.tone.light, 0.09 * m.here.x));
        busy
    }
}

impl Jelly {
    /// `q`: насколько сжат купол, `near`: близко ли она, `by`: сдвиг за курсором.
    #[allow(clippy::too_many_arguments)]
    fn show(&self, kit: &Kit, p: &Paint, batch: &mut Batch, t: f32, q: f32, near: f32, by: f32, light: C) {
        let (x, y) = (self.x + by, self.y);
        let (w, h) = (self.size * (1.0 - 0.20 * q), self.size * (0.86 + 0.20 * q));
        let k = (0.42 + 0.58 * near) * (1.0 + 0.9 * self.lit);
        let lean = (self.vx * 0.006).clamp(-0.5, 0.5);
        // точка купола: наклон ведёт верх в сторону движения
        let spot = |u: f32, v: f32| at(x + u * w - v * h * lean, y + v * h + u * w * lean * 0.5);
        // щупальца: каждое своей длины, волна бежит сверху вниз, концы отстают
        let many = 9;
        for i in 0..many {
            let u = (i as f32 + 0.5) / many as f32 * 2.0 - 1.0;
            let long = self.size * (2.1 + 1.1 * ((i * 5 % 7) as f32 / 6.0)) * (1.0 - 0.12 * q);
            let root = spot(u * 0.86, 0.10);
            let mut last = (root.X, root.Y);
            const PARTS: usize = 15;
            for n in 1..=PARTS {
                let v = n as f32 / PARTS as f32;
                let sway = (t * 1.25 + i as f32 * 0.55 + self.ear * 9.0 - v * 4.6).sin() * self.size * 0.26 * v.powf(1.1) + (t * 0.45 + self.ear * 20.0 - v * 2.6).sin() * self.size * 0.34 * v * v;
                let to = (root.X + sway - self.vx * 0.55 * v * v - u * w * 0.30 * v * (1.0 - 0.6 * q), root.Y + long * v - self.vy * 0.35 * v * v);
                batch.line(last, to, (1.7 - 1.0 * v) * (0.7 + 0.6 * near), see(self.ink, (1.0 - v).powf(1.1) * 0.62 * k));
                last = to;
            }
        }
        // мягкая бахрома посередине: пучки нитей, которые вьются почти вместе
        for i in 0..12 {
            let (u, own) = ((i / 4) as f32 - 1.0, (i % 4) as f32);
            let root = spot(u * 0.20 + (own - 1.5) * 0.035, 0.04);
            let mut last = (root.X, root.Y);
            for n in 1..=14 {
                let v = n as f32 / 14.0;
                let sway = (t * 1.5 + u * 1.9 + self.ear * 5.0 - v * 5.5).sin() * self.size * 0.17 * v + (t * 2.3 + own * 1.7 - v * 13.0).sin() * self.size * 0.055 * v.sqrt();
                let to = (root.X + sway + u * self.size * 0.12 * v - self.vx * 0.4 * v * v, root.Y + self.size * (1.25 + 0.12 * own) * v - self.vy * 0.25 * v * v);
                batch.line(last, to, 1.0 + 0.9 * near, see(mix(self.ink, light, 0.35), 0.34 * k * (1.0 - v).powf(0.8)));
                last = to;
            }
        }
        kit.glow(p, x, y - h * 0.2, w * 2.3, h * 2.3, see(self.ink, 0.15 * k + 0.30 * self.lit * (0.4 + 0.6 * near)));
        // купол: дуга сверху и волнистый край снизу
        let mut line: Vec<_> = (0..=22).map(|n| {
            let a = std::f32::consts::PI * (1.0 - n as f32 / 22.0);
            // выше середины купол круглее, у края чуть подвёрнут
            spot(a.cos() * (1.0 - 0.07 * (1.0 - a.sin()).powi(3)), 0.12 - 1.12 * a.sin().max(0.0).powf(0.9))
        }).collect();
        let rim = line.len();
        for n in 1..28 {
            let u = 1.0 - n as f32 / 14.0;
            line.push(spot(u * 0.95, 0.12 + 0.075 * (u * 22.0 + t * 1.1).sin() * (1.0 - u * u) + 0.05 * (1.0 - u * u)));
        }
        let Ok(bell) = kit.path(&line, true) else { return };
        unsafe {
            p.dc.FillGeometry(&bell, p.ink(see(self.ink, 0.30 * k)), None);
            // внутри светится, а к куполу собирается блик
            kit.glow(p, x - h * lean * -0.4, y - h * 0.38, w * 0.86, h * 0.72, see(mix(self.ink, light, 0.4), (0.46 * k).min(0.85)));
            kit.glow(p, x - w * 0.22, y - h * 0.70, w * 0.44, h * 0.20, see(light, 0.26 * k));
            if let Ok(arc) = kit.path(&line[..rim], false) {
                p.dc.DrawGeometry(&arc, p.ink(see(mix(self.ink, light, 0.5), 0.50 * k)), 1.1 + 0.5 * near, None);
            }
        }
        // прожилки
        for i in 0..5 {
            let u = (i as f32 - 2.0) / 2.7;
            let mut last = None;
            for n in 0..=9 {
                let v = n as f32 / 9.0;
                let turn = v * std::f32::consts::FRAC_PI_2;
                let a = spot(u * turn.sin() * 0.97, 0.12 - 1.10 * turn.cos().max(0.0).powf(0.9));
                if let Some(b) = last {
                    batch.line(b, (a.X, a.Y), 0.9, see(light, 0.22 * k * v));
                }
                last = Some((a.X, a.Y));
            }
        }
    }
}
