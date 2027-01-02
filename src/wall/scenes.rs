//! Рисунки живых обоев. Высота экрана всегда 1080 единиц, ширина по его форме.
//! Тяжёлое (небо, горы, дома) рисуется один раз и дальше только двигается готовыми картинками.
use super::own;
use super::horizon::Horizon;
use super::deep::{beside, thread, Batch, Deep, Lights, Veil};
use super::ear::{self, Song};
use super::rain::Rain;
use crate::paint::{color, ease, mix, r, Glide, Paint, BGRA, C};
use windows::core::{Interface, IUnknown, Result};
use std::cell::RefCell;
#[cfg(test)]
use std::cell::Cell;
use std::rc::{Rc, Weak};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::{Matrix3x2, Vector2};

pub const TALL: f32 = 1080.0;
/// Запас по краям у слоёв, которые ходят за курсором.
pub(super) const EDGE: f32 = 48.0;

/// Цвета сцены.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub top: C,
    pub low: C,
    pub haze: C,
    pub ink: C,
    pub light: C,
    /// Насколько светло: 0 ночь, 1 день. Днём нет ни звёзд, ни луны, ни огней.
    pub day: f32,
    /// Место солнца от восхода (-1) до заката (1).
    pub sun: Option<f32>,
}

impl Tone {
    const fn dark(top: C, low: C, haze: C, ink: C, light: C) -> Tone {
        Tone { top, low, haze, ink, light, day: 0.0, sun: None }
    }
    /// Ночные огни: чем светлее, тем слабее.
    pub(super) fn lamp(&self) -> f32 {
        1.0 - self.day
    }
}

pub const TONES: [Tone; 5] = [
    Tone::dark(0x05070fff, 0x182750ff, 0x3a55a8ff, 0x04060dff, 0xb4c7ffff),
    Tone::dark(0x0a0612ff, 0x30204fff, 0x7448aeff, 0x06030cff, 0xdcc0ffff),
    Tone::dark(0x030a0aff, 0x0e332eff, 0x2c8571ff, 0x020807ff, 0xaef2d8ff),
    Tone::dark(0x10070aff, 0x431c2dff, 0xb3524bff, 0x090306ff, 0xffcba8ff),
    Tone::dark(0x07080aff, 0x22262cff, 0x555c67ff, 0x040506ff, 0xe2e7efff),
];

/// Тот же цвет, повёрнутый по кругу на `deg` градусов. `rich`: во сколько раз насыщеннее.
pub(super) fn turned(c: C, deg: f32, rich: f32) -> C {
    let v = rgb(c);
    let (hi, lo) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
    let d = hi - lo;
    let hue = if d < 0.5 { 0.0 } else if hi == v[0] { (v[1] - v[2]) / d } else if hi == v[1] { 2.0 + (v[2] - v[0]) / d } else { 4.0 + (v[0] - v[1]) / d };
    let (h, d) = (hue + deg / 60.0, (d * rich).min(hi));
    let part = |n: f32| {
        let k = (n + h).rem_euclid(6.0);
        hi - d * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [part(5.0), part(3.0), part(1.0)].iter().fold(0, |all, v| all << 8 | v.round() as u32) << 8 | c & 255
}

/// Краски обоев от цвета обложки: тон её, а темнота и свет как у остальных оттенков.
pub fn cover(c: C) -> Tone {
    let v = rgb(c);
    let (hi, lo) = (v[0].max(v[1]).max(v[2]).max(1.0), v[0].min(v[1]).min(v[2]));
    let own = (hi - lo) / hi;
    // чёрно-белая обложка так и остаётся серой, а едва цветной добавляем цвета
    let full = if own < 0.08 { own } else { (own * 1.25 + 0.12).min(0.86) };
    // цвет обложки при такой яркости и доле насыщенности
    let make = |deg: f32, light: f32, part: f32| {
        let k = 255.0 * light / hi;
        let c = v.iter().fold(0, |all, x| all << 8 | (x * k).round().min(255.0) as u32) << 8 | 255;
        turned(c, deg, full * part / own.max(0.01))
    };
    Tone::dark(make(-8.0, 0.050, 0.85), make(-4.0, 0.29, 0.80), make(6.0, 0.67, 0.74), make(-8.0, 0.045, 0.7), make(10.0, 1.0, 0.33))
}

#[test]
fn covers() {
    // круг цвета: на треть оборота красный зелёный, а полный оборот ничего не меняет
    assert_eq!([120.0, 240.0, 360.0, 0.0].map(|d| turned(0xff0000ff, d, 1.0)), [0x00ff00ff, 0x0000ffff, 0xff0000ff, 0xff0000ff]);
    assert_eq!(turned(0x808080ff, 77.0, 2.0), 0x808080ff);
    let light = |c: C| rgb(c).iter().sum::<f32>();
    for c in [0xd23a2cff, 0x3ad26aff, 0x4050d2ff, 0xd2cfc8ff, 0xd2d2d2ff, 0x000000ff, 0xffffffff] {
        let t = cover(c);
        assert!(light(t.ink) <= light(t.top) && light(t.top) < light(t.low) || c == 0xff, "{c:08x} {t:x?}");
        assert!(light(t.low) < light(t.haze) && light(t.haze) < light(t.light) || c == 0xff, "{c:08x} {t:x?}");
        assert!(light(t.top) < 60.0);
    }
    // красная обложка даёт красные обои
    let v = rgb(cover(0xd23a2cff).haze);
    assert!(v[0] > 2.0 * v[1] && v[0] > 2.0 * v[2], "{v:?}");
}

pub(super) fn see(c: C, k: f32) -> C {
    c & !255 | ((c & 255) as f32 * k.clamp(0.0, 1.0)) as u32
}

/// Свои случайные числа: рисунок каждый раз одинаковый.
#[derive(Clone)]
pub struct Dice(u32);

impl Dice {
    pub fn new(seed: u32) -> Dice {
        Dice(seed.wrapping_mul(2654435769) | 1)
    }
    /// От 0 до 1.
    pub(super) fn one(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16777216.0
    }
    pub(super) fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.one()
    }
}

/// Курсор в единицах сцены и то, что с ним связано.
#[derive(Clone, Default)]
pub struct Mouse {
    pub x: f32,
    pub y: f32,
    /// Сглаженное место: за ним ходят слои и свет.
    pub sx: Glide,
    pub sy: Glide,
    /// Насколько он сейчас над рабочим столом, 0..1.
    pub here: Glide,
    pub on: bool,
    /// Щелчки: место и сколько секунд назад.
    pub taps: Vec<(f32, f32, f32)>,
}

impl Mouse {
    /// Шаг времени. true, пока что-то ещё движется.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut live = self.here.go(self.on as u8 as f32, dt, 5.0);
        live |= self.sx.go(self.x, dt, 7.0);
        live |= self.sy.go(self.y, dt, 7.0);
        self.taps.iter_mut().for_each(|t| t.2 += dt);
        self.taps.retain(|t| t.2 < 3.0);
        live || !self.taps.is_empty()
    }
}

/// Готовый слой: картинка и на какой высоте она начинается.
pub(super) struct Layer {
    pub b: ID2D1Bitmap1,
    pub top: f32,
}

/// Чем рисуем: холст, мягкое пятно и размеры экрана.
/// Identity of the immutable rasterizer and its complete captured inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SkyKind { Night, Stars, Waves, Lights, Deep, Rain, Horizon }

#[derive(Clone, Debug, PartialEq, Eq)]
struct SkyKey {
    device: usize,
    kind: SkyKind,
    colors: [C; 5],
    day: u32,
    sun: Option<u32>,
    wide: u32,
    scale: u32,
    detail: [u32; 4],
}

impl SkyKey {
    fn new(p: &Paint, wide: f32, k: f32, kind: SkyKind, tone: Tone, detail: [u32; 4]) -> Result<Self> {
        // Canonical COM identity, not context/factory identity. A live bitmap retains
        // its device, so its address cannot be recycled while Weak::upgrade succeeds.
        let device: IUnknown = unsafe { p.dc.GetDevice()? }.cast()?;
        Ok(Self { device: device.as_raw() as usize, kind,
            colors: [tone.top, tone.low, tone.haze, tone.ink, tone.light],
            day: tone.day.to_bits(), sun: tone.sun.map(f32::to_bits),
            wide: wide.to_bits(), scale: k.to_bits(), detail })
    }
}
pub struct Kit {
    // Weak entries never keep a GPU bitmap alive; only active scenes own it.
    sky_cache: RefCell<Vec<(SkyKey, Weak<ID2D1Bitmap1>)>>,
    #[cfg(test)]
    sky_cache_enabled: Cell<bool>,
    #[cfg(test)]
    sky_builds: Cell<usize>,
    blob: ID2D1Bitmap1,
    round: ID2D1StrokeStyle1,
    d2: ID2D1Factory1,
}

pub(super) type Dc = ID2D1DeviceContext;

pub(super) fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl Kit {
    pub fn new(p: &Paint) -> Result<Kit> {
        const N: usize = 128;
        let mut px = vec![0u8; N * N * 4];
        for (n, q) in px.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((n % N) as f32 - 63.5, (n / N) as f32 - 63.5);
            let k = (1.0 - x.hypot(y) / 63.0).clamp(0.0, 1.0);
            q.fill((k * k * (3.0 - 2.0 * k) * 255.0) as u8);
        }
        unsafe {
            let d2: ID2D1Factory1 = windows::core::Interface::cast(&p.dc.GetFactory()?)?;
            let round = d2.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 4.0, ..Default::default() }, None)?;
            Ok(Kit { sky_cache: RefCell::new(Vec::new()), #[cfg(test)] sky_cache_enabled: Cell::new(true), #[cfg(test)] sky_builds: Cell::new(0), blob: p.bitmap(&px, N as u32, N as u32)?, round, d2 })
        }
    }

    /// Мягкое пятно света.
    pub(super) fn glow(&self, p: &Paint, x: f32, y: f32, w: f32, h: f32, c: C) {
        if c & 255 == 0 {
            return;
        }
        let to = D2D_RECT_F { left: x - w, top: y - h, right: x + w, bottom: y + h };
        unsafe {
            p.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            p.dc.FillOpacityMask(&self.blob, p.ink(c), Some(&to), None);
            p.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub(super) fn dot(&self, p: &Paint, x: f32, y: f32, size: f32, c: C) {
        if c & 255 > 0 {
            unsafe { p.dc.FillEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: size, radiusY: size }, p.ink(c)) };
        }
    }

    pub(super) fn line(&self, p: &Paint, a: (f32, f32), b: (f32, f32), w: f32, c: C) {
        if c & 255 > 0 {
            unsafe { p.dc.DrawLine(at(a.0, a.1), at(b.0, b.1), p.ink(c), w, &self.round) };
        }
    }

    /// Фигура по точкам: замкнутая, если `fill`.
    pub(super) fn path(&self, points: &[Vector2], fill: bool) -> Result<ID2D1PathGeometry1> {
        unsafe {
            let g = self.d2.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(points[0], if fill { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            s.AddLines(&points[1..]);
            s.EndFigure(if fill { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            s.Close()?;
            Ok(g)
        }
    }

    /// Готовая картинка шириной с экран и запасом по краям. `k`: пикселей в единице сцены.
    /// Выше `top` в ней пусто: это место не держим, на экране 4K оно занимало бы десятки мегабайт.
    pub(super) fn layer(&self, p: &Paint, wide: f32, k: f32, top: f32, draw: impl FnOnce(&Dc) -> Result<()>) -> Result<Layer> {
        unsafe {
            let skip = (top.max(0.0) * k).floor();
            let dc = p.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let size = D2D_SIZE_U { width: ((wide + EDGE * 2.0) * k).ceil() as u32, height: ((TALL * k).ceil() - skip).max(1.0) as u32 };
            let b = dc.CreateBitmap(size, None, 0, &how)?;
            dc.SetTarget(&b);
            dc.BeginDraw();
            dc.Clear(Some(&color(0, 1.0)));
            dc.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: EDGE * k, M32: -skip });
            draw(&dc)?;
            dc.EndDraw(None, None)?;
            dc.SetTarget(None);
            Ok(Layer { b, top: skip / k })
        }
    }

    pub(super) fn put(&self, p: &Paint, b: &ID2D1Bitmap1, k: f32, by: f32, down: f32) {
        unsafe {
            let s = b.GetSize();
            let to = D2D_RECT_F { left: by - EDGE, top: down, right: by - EDGE + s.width / k, bottom: down + s.height / k };
            p.dc.DrawBitmap(b, Some(&to), p.alpha, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        }
    }

    /// Фон без полосок: переходы тёмных цветов считаем сами и чуть подмешиваем шум.
    pub(super) fn sky(&self, p: &Paint, wide: f32, k: f32, kind: SkyKind, tone: Tone, detail: [u32; 4], paint: impl Fn(f32, f32) -> [f32; 3] + Sync) -> Result<Rc<ID2D1Bitmap1>> {
        let key = SkyKey::new(p, wide, k, kind, tone, detail)?;
        #[cfg(test)]
        let enabled = self.sky_cache_enabled.get();
        #[cfg(not(test))]
        let enabled = true;
        if enabled {
            let mut cache = self.sky_cache.borrow_mut();
            if let Some(bitmap) = cache.iter().find_map(|(old, weak)| (old == &key).then(|| weak.upgrade()).flatten()) {
                return Ok(bitmap);
            }
            cache.retain(|(_, weak)| weak.strong_count() > 0);
        }
        let (w, h) = (((wide + EDGE * 2.0) * k).ceil() as usize, (TALL * k).ceil() as usize);
        let mut px = vec![255u8; w * h * 4];
        let rows = h.div_ceil(4);
        std::thread::scope(|s| {
            for (part, rows_px) in px.chunks_mut(rows * w * 4).enumerate() {
                let paint = &paint;
                s.spawn(move || {
                    let mut dice = Dice::new(part as u32 * 77 + 5);
                    for (n, q) in rows_px.chunks_exact_mut(4).enumerate() {
                        let c = paint((n % w) as f32 / k - EDGE, (n / w + part * rows) as f32 / k);
                        let noise = dice.one() + dice.one() - 0.5;
                        for (to, v) in q.iter_mut().zip([c[2], c[1], c[0]]) {
                            *to = (v + noise).clamp(0.0, 255.0) as u8;
                        }
                    }
                });
            }
        });
        let bitmap = Rc::new(p.bitmap(&px, w as u32, h as u32)?);
        #[cfg(test)]
        self.sky_builds.set(self.sky_builds.get() + 1);
        if enabled {
            let mut cache = self.sky_cache.borrow_mut();
            if cache.len() >= 16 { cache.remove(0); }
            cache.push((key, Rc::downgrade(&bitmap)));
        }
        Ok(bitmap)
    }
}

pub(super) fn rgb(c: C) -> [f32; 3] {
    [(c >> 24) as f32, (c >> 16 & 255) as f32, (c >> 8 & 255) as f32]
}

pub(super) fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    let k = k.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

pub(super) fn soft(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Плавная случайная линия от -1 до 1.
pub(super) fn wave(seed: u32, x: f32) -> f32 {
    let f = |n: f32| Dice::new((n as i32 as u32).wrapping_mul(374761393) ^ seed).one() * 2.0 - 1.0;
    let n = x.floor();
    f(n) + (f(n + 1.0) - f(n)) * soft(x - n)
}

/// Небо с луной: общее у гор, леса и города.
fn night(kit: &Kit, p: &Paint, wide: f32, k: f32, t: Tone, moon: (f32, f32, f32), line: f32) -> Result<Rc<ID2D1Bitmap1>> {
    let (top, low, haze, light) = (rgb(t.top), rgb(t.low), rgb(t.haze), rgb(t.light));
    kit.sky(p, wide, k, SkyKind::Night, t, [moon.0.to_bits(), moon.1.to_bits(), moon.2.to_bits(), line.to_bits()], move |x, y| {
        let d = (y / line).min(1.0);
        let mut c = blend(top, low, d * d * 0.95);
        // дымка у горизонта и рыхлые полосы облаков
        c = blend(c, haze, 0.42 * (1.0 - ((y - line) / 300.0).abs()).clamp(0.0, 1.0).powi(2));
        let cloud = wave(11, x / 420.0 + y / 900.0) + 0.5 * wave(23, x / 170.0) + wave(31, y / 90.0 + x / 1300.0);
        c = blend(c, haze, 0.05 * cloud.max(0.0) * soft(y / 260.0));
        if let Some(u) = t.sun {
            // солнце поднимается слева, садится справа и у горизонта краснеет
            let low = u * u;
            let far = (x - wide * (0.5 + 0.36 * u)).hypot(y - (150.0 + (line - 130.0) * low));
            c = blend(c, light, 0.55 * (1.0 - far / 620.0).clamp(0.0, 1.0).powi(3));
            let face = blend([255.0, 250.0, 236.0], [255.0, 206.0, 150.0], low);
            c = blend(c, face, 0.5 * (1.0 - far / 130.0).clamp(0.0, 1.0).powi(2));
            c = blend(c, face, (46.7 - far) / 1.4);
        }
        if t.day > 0.98 {
            return c;
        }
        let far = (x - moon.0).hypot(y - moon.1);
        c = blend(c, light, 0.30 * (1.0 - t.day) * (1.0 - far / (moon.2 * 9.0)).clamp(0.0, 1.0).powi(3));
        if far < moon.2 + 1.5 {
            // пятна на луне
            let spot = [(-0.32, -0.2, 0.30), (0.25, 0.12, 0.22), (-0.05, 0.45, 0.18), (0.38, -0.38, 0.14)].iter().map(|(a, b, s)| soft(1.3 - (x - moon.0 - a * moon.2).hypot(y - moon.1 - b * moon.2) / (s * moon.2))).fold(0.0, f32::max);
            let face = blend(blend(light, [255.0; 3], 0.45), haze, 0.16 * spot + 0.10 * soft((x - moon.0 + y - moon.1) / moon.2 * 0.5 + 0.4));
            c = blend(c, face, ((moon.2 + 0.7 - far) / 1.4).clamp(0.0, 1.0) * (1.0 - t.day).powi(2));
        }
        c
    })
}

pub(super) struct Star {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub pace: f32,
    pub shift: f32,
}

pub(super) fn starry(dice: &mut Dice, n: usize, wide: f32, low: f32) -> Vec<Star> {
    (0..n).map(|_| Star { x: dice.between(0.0, wide), y: low * dice.one().powf(1.25), size: 0.6 + 1.3 * dice.one().powi(3), pace: dice.between(0.35, 1.3), shift: dice.between(0.0, 6.3) }).collect()
}

pub(super) fn twinkle(kit: &Kit, p: &Paint, stars: &[Star], c: C, t: f32, by: f32, m: &Mouse, song: &Song) {
    if c & 255 < 6 {
        return;
    }
    for (n, s) in stars.iter().enumerate() {
        let (x, y) = (s.x + by, s.y);
        // под курсором звёзды разгораются
        let near = m.here.x * (1.0 - (x - m.sx.x).hypot(y - m.sy.x) / 260.0).max(0.0);
        // а под музыку вспыхивают на верхах
        let near = near.max(song.at(0.5 + (n % 16) as f32 / 32.0) * 0.8);
        kit.dot(p, x, y, s.size * (1.0 + 0.7 * near), see(c, 0.40 + 0.28 * (t * s.pace + s.shift).sin() + 0.6 * near));
    }
}

/// Падающая звезда: сама изредка и от щелчка.
fn meteor(kit: &Kit, p: &Paint, x: f32, y: f32, t: f32, c: C) {
    if !(0.0..1.1).contains(&t) {
        return;
    }
    let (go, k) = (ease(t / 1.1) * 520.0, soft(t / 0.12) * soft((1.1 - t) / 0.6));
    let (hx, hy) = (x + go, y + go * 0.42);
    for n in 0..14 {
        let (a, b) = (n as f32 / 14.0, (n + 1) as f32 / 14.0);
        let long = 210.0 * soft(t / 0.3);
        kit.line(p, (hx - long * a, hy - long * 0.42 * a), (hx - long * b, hy - long * 0.42 * b), 2.4 * (1.0 - a), see(c, k * (1.0 - a).powi(2) * 0.9));
    }
    kit.glow(p, hx, hy, 16.0, 16.0, see(c, k * 0.8));
}

pub(super) fn meteors(kit: &Kit, p: &Paint, wide: f32, t: f32, m: &Mouse, c: C) {
    for &(x, y, age) in &m.taps {
        meteor(kit, p, x, y, age, c);
    }
    if c & 255 < 6 {
        return;
    }
    let n = (t / 17.0).floor();
    let mut d = Dice::new(n as u32 + 900);
    let (x, y, wait) = (d.between(0.05, 0.7) * wide, d.between(40.0, 260.0), d.between(3.0, 13.0));
    meteor(kit, p, x, y, t - n * 17.0 - wait, see(c, 0.8));
}

/// Стайка: вспархивает от щелчка и изредка пролетает сама. Днём вместо падающих звёзд.
fn flock(kit: &Kit, p: &Paint, x: f32, y: f32, t: f32, long: f32, (vx, vy): (f32, f32), c: C, seed: u32) {
    if !(0.0..long).contains(&t) {
        return;
    }
    let mut d = Dice::new(seed);
    let k = soft(t / 0.25) * soft((long - t) / (long * 0.4));
    for _ in 0..7 {
        let (ax, ay, own, beat, size) = (d.between(-70.0, 70.0), d.between(-34.0, 34.0), d.between(0.8, 1.2), d.between(0.0, 6.3), d.between(4.5, 7.5));
        // разлетаются из одной точки
        let out = soft(t / 0.9);
        let (cx, cy) = (x + ax * out + vx * own * t, y + ay * out + vy * own * t + 5.0 * (t * 2.0 + beat).sin());
        let wing = (t * 11.0 * own + beat).sin();
        for side in [-1.0, 1.0] {
            let elbow = (cx + side * size * 0.55, cy - size * (0.28 + 0.34 * wing));
            kit.line(p, (cx, cy), elbow, 1.5, see(c, 0.75 * k));
            kit.line(p, elbow, (cx + side * size * 1.25, cy - size * 0.55 * wing), 1.2, see(c, 0.75 * k));
        }
    }
}

pub(super) fn birds(kit: &Kit, p: &Paint, wide: f32, t: f32, m: &Mouse, tone: &Tone) {
    let c = see(tone.ink, soft((tone.day - 0.45) / 0.3));
    if c & 255 < 6 {
        return;
    }
    for &(x, y, age) in &m.taps {
        let away = if x > wide / 2.0 { -1.0 } else { 1.0 };
        flock(kit, p, x, y, age, 2.4, (170.0 * away, -120.0), c, x as u32 ^ y as u32);
    }
    let n = (t / 47.0).floor();
    let mut d = Dice::new(n as u32 + 70);
    let (y, wait) = (d.between(130.0, 330.0), d.between(4.0, 20.0));
    flock(kit, p, -60.0, y, t - n * 47.0 - wait, 26.0, ((wide + 160.0) / 26.0, -1.5), c, n as u32 + 5);
}

pub enum Scene {
    Peaks(Peaks),
    Forest(Forest),
    City(City),
    Links(Links),
    Waves(Waves),
    Lights(Lights),
    Deep(Deep),
    Rain(Rain),
    Horizon(Horizon),
    /// Своя картинка или видео.
    Own(own::View),
    /// Обои не видны, картинки отданы.
    Gone,
}

impl Scene {
    pub fn new(kit: &Kit, p: &Paint, id: &str, t: Tone, wide: f32, k: f32) -> Result<Scene> {
        Ok(match id {
            "forest" => Scene::Forest(Forest::new(kit, p, t, wide, k)?),
            "city" => Scene::City(City::new(kit, p, t, wide, k)?),
            "stars" => Scene::Links(Links::new(kit, p, t, wide, k)?),
            "waves" => Scene::Waves(Waves::new(kit, p, t, wide, k)?),
            "aurora" => Scene::Lights(Lights::new(kit, p, t, wide, k)?),
            "deep" => Scene::Deep(Deep::new(kit, p, t, wide, k)?),
            "rain" => Scene::Rain(Rain::new(kit, p, t, wide, k)?),
            "neon-horizon" => Scene::Horizon(Horizon::new(kit, p, t, wide, k)?),
            _ => Scene::Peaks(Peaks::new(kit, p, t, wide, k)?),
        })
    }

    /// `t`: время сцены, `dt`: шаг с прошлого кадра, `song`: музыка. true: внутри ещё что-то успокаивается.
    pub fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, dt: f32, m: &Mouse, song: &Song) -> bool {
        match self {
            Scene::Peaks(s) => s.draw(kit, p, t, m, song),
            Scene::Forest(s) => return s.draw(kit, p, t, dt, m, song),
            Scene::City(s) => return s.draw(kit, p, t, dt, m, song),
            Scene::Links(s) => return s.draw(kit, p, t, dt, m, song),
            Scene::Waves(s) => s.draw(kit, p, t, m, song),
            Scene::Lights(s) => s.draw(kit, p, t, m, song),
            Scene::Rain(s) => s.draw(kit, p, t, m, song),
            Scene::Horizon(s) => s.draw(kit, p, t, song),
            Scene::Own(s) => s.draw(p, m),
            Scene::Deep(s) => return s.draw(kit, p, t, dt, m, song),
            Scene::Gone => {}
        }
        false
    }
}

/// Насколько слой уезжает от курсора: дальние меньше, ближние больше.
pub(super) fn drift(m: &Mouse, wide: f32, far: f32) -> f32 {
    -(m.sx.x / wide - 0.5) * 2.0 * far
}

// ---------- горы ----------

pub struct Peaks {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    rows: Vec<Layer>,
    stars: Vec<Star>,
    /// Под музыку над горами загорается сияние.
    veil: Veil,
}

impl Peaks {
    fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Peaks> {
        let sky = night(kit, p, wide, k, tone, (wide * 0.72, 235.0, 52.0), 640.0)?;
        let mut rows = Vec::new();
        for n in 0..5u32 {
            let far = n as f32 / 4.0;
            let (base, rise, step) = (560.0 + 112.0 * n as f32, 205.0 - 30.0 * n as f32, 330.0 - 42.0 * n as f32);
            let top = |x: f32| {
                let u = x / step + n as f32 * 7.3;
                // острые вершины вдали, пологие холмы вблизи
                let sharp = 1.0 - wave(n * 97 + 3, u).abs();
                let v = 0.62 * sharp * sharp + 0.24 * (1.0 - wave(n * 31 + 9, u * 2.3).abs()) + 0.09 * wave(n + 50, u * 6.1) + 0.045 * wave(n + 70, u * 15.0);
                base - rise * (v * (1.0 - far * 0.35) - 0.25)
            };
            let c = mix(mix(tone.haze, tone.low, 0.52 + 0.4 * far), tone.ink, (0.24 + 0.80 * far).min(1.0));
            // выше самой высокой вершины и толщины гребня не бывает ничего
            rows.push(kit.layer(p, wide, k, base - rise * (0.995 * (1.0 - far * 0.35) - 0.25) - 4.0, |dc| unsafe {
                let mut line: Vec<Vector2> = (0..=((wide + EDGE * 2.0) / 4.0) as i32).map(|i| at(i as f32 * 4.0 - EDGE, top(i as f32 * 4.0 - EDGE))).collect();
                line.extend([at(wide + EDGE, TALL), at(-EDGE, TALL)]);
                let g = kit.path(&line, true)?;
                dc.FillGeometry(&g, &shade(dc, base - rise, TALL.min(base + 260.0), c, mix(c, tone.haze, 0.30 * (1.0 - far)))?, None);
                // лунный свет по гребню
                let rim = dc.CreateSolidColorBrush(&color(see(tone.light, 0.20 * (1.0 - far) + 0.05), 1.0), None)?;
                dc.DrawGeometry(&kit.path(&line[..line.len() - 2], false)?, &rim, 1.3, None);
                Ok(())
            })?);
        }
        Ok(Peaks { wide, k, tone, sky, rows, stars: starry(&mut Dice::new(4), 110, wide, 520.0), veil: Veil::new(p, &tone)? })
    }

    fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, m: &Mouse, s: &Song) {
        let rise = -(m.sy.x / TALL - 0.5) * 2.0;
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 4.0), 0.0);
        let night = see(self.tone.light, self.tone.lamp().powi(2));
        twinkle(kit, p, &self.stars, night, t, drift(m, self.wide, 6.0), m, s);
        self.veil.draw(kit, p, (self.wide, 530.0), t, s.on * (0.10 + 0.80 * self.tone.lamp()), s, m, None);
        meteors(kit, p, self.wide, t, m, night);
        birds(kit, p, self.wide, t, m, &self.tone);
        for (n, row) in self.rows.iter().enumerate() {
            let far = n as f32 / 4.0;
            kit.put(p, &row.b, self.k, drift(m, self.wide, 7.0 + 36.0 * far), row.top + rise * (1.0 + 7.0 * far) + 8.0 * far);
            // туман между хребтами медленно плывёт
            if n < 4 {
                for i in 0..3 {
                    let span = self.wide + 1400.0;
                    let x = (t * (5.0 + 3.0 * n as f32) + i as f32 * span / 3.0 + n as f32 * 330.0).rem_euclid(span) - 700.0;
                    let lift = s.at(0.08 * n as f32 + 0.05);
                    kit.glow(p, x, 690.0 + 105.0 * n as f32 - 14.0 * lift, 620.0, 62.0 + 46.0 * lift, see(self.tone.haze, (0.17 - 0.028 * n as f32) * (1.0 + 0.9 * lift)));
                }
            }
        }
        kit.glow(p, m.sx.x, m.sy.x, 330.0, 330.0, see(self.tone.light, 0.075 * m.here.x));
    }
}

/// Кисть с переходом сверху вниз.
fn shade(dc: &Dc, from: f32, to: f32, a: C, b: C) -> Result<ID2D1LinearGradientBrush> {
    unsafe {
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(a, 1.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(b, 1.0) }];
        let stops = ID2D1RenderTarget::CreateGradientStopCollection(dc, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: at(0.0, from), endPoint: at(0.0, to) }, None, &stops)
    }
}

// ---------- лес ----------

struct Fly {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    shift: f32,
    pace: f32,
}

pub struct Forest {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    rows: Vec<Layer>,
    stars: Vec<Star>,
    flies: Vec<Fly>,
    boom: f32,
}

impl Forest {
    fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Forest> {
        let sky = night(kit, p, wide, k, tone, (wide * 0.30, 300.0, 78.0), 760.0)?;
        let mut rows = Vec::new();
        for n in 0..4u32 {
            let far = n as f32 / 3.0;
            let mut dice = Dice::new(40 + n);
            let c = mix(mix(tone.haze, tone.low, 0.45 + 0.4 * far), tone.ink, (0.28 + 0.80 * far).min(1.0));
            let sky_to = 830.0 + 62.0 * n as f32 - 29.0 + 14.0 - (150.0 + 92.0 * n as f32) * 1.22 - 4.0;
            rows.push(kit.layer(p, wide, k, sky_to, |dc| unsafe {
                let ground = |x: f32| 830.0 + 62.0 * n as f32 + 22.0 * wave(n + 5, x / 260.0) + 7.0 * wave(n + 15, x / 60.0);
                let brush = shade(dc, 430.0 + 70.0 * n as f32, TALL, c, mix(c, tone.haze, 0.24 * (1.0 - far)))?;
                let mut x = -EDGE - 30.0;
                while x < wide + EDGE + 40.0 {
                    // поляна посередине: ближние деревья расступаются
                    let open = soft(((x / wide - 0.5).abs() - 0.10 * far) / (0.12 + 0.34 * far));
                    let tall = (150.0 + 92.0 * n as f32) * dice.between(0.62, 1.22) * (0.30 + 0.70 * open);
                    let half = tall * dice.between(0.17, 0.23);
                    let (foot, crown) = (ground(x) + 14.0, ground(x) + 14.0 - tall);
                    let mut left = vec![at(x, crown)];
                    let mut right = Vec::new();
                    let floors = 5 + n as i32;
                    for f in 1..=floors {
                        let u = f as f32 / floors as f32;
                        let (y, w) = (crown + tall * 0.94 * u, half * u.powf(0.86));
                        let lean = dice.between(0.88, 1.12);
                        left.extend([at(x - w * lean, y + tall * 0.022), at(x - w * 0.46, y - tall * 0.004)]);
                        right.extend([at(x + w * (2.0 - lean), y + tall * 0.022), at(x + w * 0.46, y - tall * 0.004)]);
                    }
                    left.extend([at(x - half * 0.09, foot), at(x + half * 0.09, foot)]);
                    right.reverse();
                    // ветки справа идут снизу вверх: у пары сначала выемка, потом кончик
                    left.extend(right);
                    dc.FillGeometry(&kit.path(&left, true)?, &brush, None);
                    x += half * dice.between(0.75, 1.55) + 8.0;
                }
                let mut line: Vec<Vector2> = (0..=((wide + EDGE * 2.0) / 8.0) as i32).map(|i| at(i as f32 * 8.0 - EDGE, ground(i as f32 * 8.0 - EDGE))).collect();
                line.extend([at(wide + EDGE, TALL), at(-EDGE, TALL)]);
                dc.FillGeometry(&kit.path(&line, true)?, &brush, None);
                if n == 3 {
                    // трава у самого края
                    let grass = dc.CreateSolidColorBrush(&color(mix(c, tone.haze, 0.10), 1.0), None)?;
                    let mut x = -EDGE;
                    while x < wide + EDGE {
                        let (tall, bend, y) = (dice.between(10.0, 34.0), dice.between(-9.0, 9.0), ground(x) + 6.0);
                        dc.FillGeometry(&kit.path(&[at(x - 1.6, y), at(x + bend, y - tall), at(x + 1.6, y)], true)?, &grass, None);
                        x += dice.between(3.0, 9.0);
                    }
                }
                Ok(())
            })?);
        }
        let mut dice = Dice::new(99);
        let flies = (0..38).map(|_| Fly { x: dice.between(0.0, wide), y: dice.between(620.0, 980.0), vx: 0.0, vy: 0.0, shift: dice.between(0.0, 6.3), pace: dice.between(0.7, 1.6) }).collect();
        Ok(Forest { wide, k, tone, sky, rows, stars: starry(&mut Dice::new(8), 90, wide, 560.0), flies, boom: 9.0 })
    }

    fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, dt: f32, m: &Mouse, song: &Song) -> bool {
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 4.0), 0.0);
        twinkle(kit, p, &self.stars, see(self.tone.light, self.tone.lamp().powi(2)), t, drift(m, self.wide, 6.0), m, song);
        birds(kit, p, self.wide, t, m, &self.tone);
        // под музыку луна дышит басом, а из-за леса поднимается зарево: у каждой высоты звука своё место
        if song.on > 0.01 {
            let lamp = 0.25 + 0.75 * self.tone.lamp();
            kit.glow(p, self.wide * 0.30 + drift(m, self.wide, 4.0), 300.0, 330.0 + 130.0 * song.kick, 330.0 + 130.0 * song.kick, see(self.tone.light, 0.42 * song.low * song.on * lamp));
            for n in 0..9 {
                let own = song.at((n as f32 / 8.0 - 0.5).abs() * 1.7);
                let x = (n as f32 + 0.5) / 9.0 * self.wide;
                kit.glow(p, x, 700.0, self.wide / 7.0, 110.0 + 330.0 * own, see(mix(self.tone.haze, self.tone.light, 0.25), 0.62 * own * lamp));
            }
        }
        self.boom += dt;
        let tap = m.taps.last().filter(|q| q.2 < dt * 1.5 + 0.001).copied();
        if tap.is_some() {
            self.boom = 0.0;
        }
        for (n, row) in self.rows.iter().enumerate() {
            let far = n as f32 / 3.0;
            kit.put(p, &row.b, self.k, drift(m, self.wide, 7.0 + 38.0 * far), row.top + 6.0 * far);
            if n < 3 {
                for i in 0..2 {
                    let span = self.wide + 1500.0;
                    let x = (t * (4.0 + 3.0 * n as f32) + i as f32 * span / 2.0 + n as f32 * 410.0).rem_euclid(span) - 750.0;
                    kit.glow(p, x, 850.0 + 60.0 * n as f32, 680.0, 70.0, see(self.tone.haze, 0.16 - 0.03 * n as f32));
                }
            }
        }
        let warm = mix(0xffdf8aff, self.tone.light, 0.22);
        // днём светлячков почти не видно: остаётся лёгкая пыльца
        let lamp = 0.15 + 0.85 * self.tone.lamp();
        for (n, f) in self.flies.iter_mut().enumerate() {
            // бродят сами по себе, а к курсору слетаются и кружат вокруг
            let (a, b) = (t * f.pace * 0.55 + f.shift, t * f.pace * 0.43 + f.shift * 2.1);
            let (mut ax, mut ay) = (26.0 * a.sin() + 14.0 * (b * 2.3).cos(), 20.0 * b.cos() + 10.0 * (a * 1.9).sin());
            ay += (780.0 + 90.0 * (f.shift * 3.0).sin() - f.y) * 0.10;
            let (dx, dy) = (m.sx.x - f.x, m.sy.x - f.y);
            let d = dx.hypot(dy).max(1.0);
            let pull = m.here.x * (1.0 - d / 520.0).max(0.0) * soft((self.boom - 0.7) / 1.2);
            let ring = 46.0 + 34.0 * (f.shift * 5.0).sin();
            ax += pull * (dx / d * (d - ring) * 3.2 - dy / d * 130.0);
            ay += pull * (dy / d * (d - ring) * 3.2 + dx / d * 130.0);
            if let Some((tx, ty, _)) = tap {
                let (dx, dy) = (f.x - tx, f.y - ty);
                let d = dx.hypot(dy).max(8.0);
                let k = 620.0 * (1.0 - d / 520.0).max(0.0);
                f.vx += dx / d * k;
                f.vy += dy / d * k;
            }
            f.vx += (ax - f.vx * 1.9) * dt;
            f.vy += (ay - f.vy * 1.9) * dt;
            f.x += f.vx * dt;
            f.y += f.vy * dt;
            if f.x < -40.0 { f.x = self.wide + 30.0 } else if f.x > self.wide + 40.0 { f.x = -30.0 }
            // под музыку светлячок горит своей нотой, а на ударе всех подбрасывает
            let own = song.at((n * 7 % 38) as f32 / 40.0);
            f.vy -= song.kick * song.on * (90.0 + 80.0 * (n % 3) as f32) * dt * 4.0;
            let k = (0.50 + 0.50 * (t * f.pace * 1.5 + f.shift * 4.0).sin()).powf(1.5) * (0.8 - 0.4 * song.on) + 0.2 * pull + 0.5 * soft(1.0 - self.boom) + 0.95 * own;
            let s = (0.75 + 0.5 * (n % 3) as f32 / 2.0) * (1.0 + 0.7 * own);
            kit.glow(p, f.x, f.y, 30.0 * s, 30.0 * s, see(warm, 0.42 * k * lamp));
            kit.dot(p, f.x, f.y, 1.9 * s, see(0xfff6d8ff, k * lamp.sqrt()));
        }
        kit.glow(p, m.sx.x, m.sy.x, 260.0, 260.0, see(self.tone.light, 0.06 * m.here.x));
        self.boom < 2.0
    }
}

// ---------- город ----------

struct Pane {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    layer: usize,
    /// Горит ли сам по себе и насколько ярко сейчас.
    own: bool,
    k: f32,
    seed: f32,
}

pub struct City {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    rows: Vec<Layer>,
    stars: Vec<Star>,
    panes: Vec<Pane>,
    masts: Vec<(f32, f32, usize)>,
    /// Горящие окна одной пачкой: под музыку их больше тысячи.
    lit: Batch,
    pane: ID2D1Bitmap1,
    /// Цвет самых высоких окон, когда музыка громкая.
    hot: C,
}

impl City {
    fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<City> {
        let sky = night(kit, p, wide, k, tone, (wide * 0.80, 190.0, 40.0), 800.0)?;
        let (mut rows, mut panes, mut masts, mut front) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for n in 0..3usize {
            let far = n as f32 / 2.0;
            let mut dice = Dice::new(300 + n as u32);
            let c = mix(mix(tone.haze, tone.low, 0.42 + 0.4 * far), tone.ink, (0.30 + 0.78 * far).min(1.0));
            let mut boxes = Vec::new();
            let mut x = -EDGE - 20.0;
            while x < wide + EDGE {
                let w = dice.between(52.0, 118.0) * (1.0 + 0.35 * far);
                let hill = 0.55 + 0.45 * (1.0 - ((x / wide - 0.5) * 2.0).powi(2) * 0.55) - 0.22 * far;
                let tall = (420.0 - 60.0 * far) * hill * dice.between(0.42, 1.12);
                boxes.push((x, TALL - 70.0 - tall, w, dice.one()));
                x += w + if dice.one() < 0.3 { dice.between(4.0, 26.0) } else { 0.0 };
            }
            front.push(boxes.iter().map(|b| (b.0, b.0 + b.2, b.1)).collect::<Vec<_>>());
            for &(x, y, w, kind) in &boxes {
                let (gap, pw, ph) = (15.0 + 3.0 * far, 5.6 + 1.6 * far, 7.6 + 2.2 * far);
                let count = ((w - 14.0) / gap).floor().max(1.0);
                let left = x + (w - (count - 1.0) * gap - pw) / 2.0;
                let mut py = y + 18.0;
                while py < TALL - 60.0 {
                    for i in 0..count as i32 {
                        if dice.one() < 0.88 {
                            panes.push(Pane { x: left + i as f32 * gap, y: py, w: pw, h: ph, layer: n, own: dice.one() < 0.15, k: 0.0, seed: dice.one() });
                        }
                    }
                    py += gap * 1.25;
                }
                if kind > 0.80 {
                    masts.push((x + w / 2.0, y - 52.0, n));
                }
            }
            // мачты и скаты поднимаются над крышами не больше чем на 60
            let sky_to = boxes.iter().fold(TALL, |a, b| a.min(b.1)) - 60.0;
            rows.push(kit.layer(p, wide, k, sky_to, |dc| unsafe {
                let brush = shade(dc, 380.0, TALL, c, mix(c, tone.haze, 0.30 * (1.0 - far)))?;
                let edge = dc.CreateSolidColorBrush(&color(see(tone.light, 0.10 * (1.0 - far) + 0.035), 1.0), None)?;
                for &(x, y, w, kind) in &boxes {
                    dc.FillRectangle(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: TALL }, &brush);
                    if (0.45..0.62).contains(&kind) {
                        // уступ на крыше
                        dc.FillRectangle(&D2D_RECT_F { left: x + w * 0.2, top: y - 20.0, right: x + w * 0.8, bottom: y + 1.0 }, &brush);
                    } else if (0.62..0.72).contains(&kind) {
                        dc.FillGeometry(&kit.path(&[at(x, y + 0.5), at(x + w, y + 0.5), at(x + w, y - w * 0.32)], true)?, &brush, None);
                    } else if kind > 0.80 {
                        dc.FillRectangle(&D2D_RECT_F { left: x + w / 2.0 - 1.2, top: y - 52.0, right: x + w / 2.0 + 1.2, bottom: y + 1.0 }, &brush);
                    }
                    dc.DrawLine(at(x, y + 0.6), at(x + w, y + 0.6), &edge, 1.2, None);
                }
                // тёмные окна есть всегда: загораются поверх них
                let glass = dc.CreateSolidColorBrush(&color(see(mix(tone.haze, tone.light, 0.3), 0.09), 1.0), None)?;
                for q in panes.iter().filter(|q| q.layer == n) {
                    dc.FillRectangle(&D2D_RECT_F { left: q.x, top: q.y, right: q.x + q.w, bottom: q.y + q.h }, &glass);
                }
                Ok(())
            })?);
        }
        // окна, которые закрыл ближний дом, не рисуем
        panes.retain(|q: &Pane| !front[q.layer + 1..].iter().flatten().any(|b: &(f32, f32, f32)| q.x > b.0 + 30.0 && q.x + q.w < b.1 - 30.0 && q.y > b.2));
        for q in &mut panes {
            q.k = q.own as u8 as f32;
        }
        let hot = mix(beside(&tone, 40.0, 1.6), tone.light, 0.30);
        Ok(City { wide, k, tone, sky, rows, stars: starry(&mut Dice::new(12), 70, wide, 460.0), panes, masts, lit: Batch::new(p)?, pane: p.bitmap(&[255; 64], 4, 4)?, hot })
    }

    fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, dt: f32, m: &Mouse, song: &Song) -> bool {
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 4.0), 0.0);
        let lamp = self.tone.lamp();
        twinkle(kit, p, &self.stars, see(self.tone.light, lamp * lamp), t, drift(m, self.wide, 5.0), m, song);
        // зарево города над крышами
        kit.glow(p, self.wide / 2.0, 790.0, self.wide * 0.62, 250.0 + 150.0 * song.low, see(self.tone.haze, 0.85 * song.low * song.on));
        let warm = [0xffd38aff, 0xffe3b0ff, 0xffbe73ff, mix(0xcfe0ffff, self.tone.light, 0.5)];
        let mut busy = false;
        let mut n = 0;
        for (layer, row) in self.rows.iter().enumerate() {
            let far = layer as f32 / 2.0;
            let by = drift(m, self.wide, 6.0 + 26.0 * far);
            kit.put(p, &row.b, self.k, by, row.top);
            while n < self.panes.len() && self.panes[n].layer == layer {
                let q = &mut self.panes[n];
                n += 1;
                let (cx, cy) = (q.x + by, q.y);
                // люди включают и гасят свет сами
                let turn = ((t / (26.0 + 40.0 * q.seed) + q.seed * 9.0).sin() > 0.93) as u8 as f32;
                let mut to = if q.own { 0.85 - turn } else { turn * 0.7 }.max(0.0) * lamp;
                // под музыку весь город показывает звук: бас посередине, верха по краям, чем громче, тем выше огни
                let mut hot = 0.0;
                if song.on > 0.01 {
                    let high = (TALL - 62.0 - q.y) / (330.0 + 130.0 * (1.0 - far));
                    let own = song.at((q.x + q.w / 2.0 - self.wide / 2.0).abs() / self.wide * 1.9);
                    let lit = soft((own * 1.12 - high) * 7.0 + 0.5) * (own * 6.0).min(1.0);
                    to = to * (1.0 - 0.72 * song.on) + lit * song.on * (0.45 + 0.55 * lamp);
                    hot = soft((high - 0.42) / 0.5) * song.on;
                }
                let d = (cx - m.sx.x).hypot(cy - m.sy.x);
                to = to.max(m.here.x * (1.35 - d / (125.0 + 90.0 * q.seed)).clamp(0.0, 1.0));
                for &(tx, ty, age) in &m.taps {
                    let ring = (cx - tx).hypot(cy - ty) - age * 620.0;
                    to = to.max((1.0 - (ring / 90.0).abs()).max(0.0) * soft((2.0 - age) / 0.8));
                }
                // загорается быстро, гаснет медленно
                let was = q.k;
                q.k += (to - q.k) * (dt * if to > q.k { 13.0 + 14.0 * song.on } else { 1.1 + 1.2 * q.seed + 6.0 * song.on }).min(1.0);
                busy |= (was - q.k).abs() > 0.002;
                if q.k > 0.02 {
                    let c = mix(warm[(q.seed * 3.99) as usize], self.hot, hot);
                    self.lit.push(D2D_RECT_F { left: cx, top: cy, right: cx + q.w, bottom: cy + q.h }, color(see(c, q.k * (0.42 + 0.40 * far) * (1.0 + 0.35 * song.on)), 1.0), Matrix3x2::identity());
                }
            }
            self.lit.flush(&self.pane, false);
            if layer < 2 {
                let span = self.wide + 1400.0;
                let x = (t * 6.0 + layer as f32 * 900.0).rem_euclid(span) - 700.0;
                kit.glow(p, x, 860.0, 760.0, 90.0, see(self.tone.haze, 0.17));
            }
        }
        for &(x, y, layer) in &self.masts {
            let k = soft(((t * 0.8 + x * 0.01).sin() - 0.2) / 0.5);
            let x = x + drift(m, self.wide, 13.0 * layer as f32 + 6.0);
            kit.glow(p, x, y, 13.0, 13.0, see(0xff4a4aff, 0.55 * k));
            kit.dot(p, x, y, 1.8, see(0xff7a70ff, 0.35 + 0.65 * k));
        }
        // машины по набережной
        let by = drift(m, self.wide, 36.0);
        p.fill(r(-EDGE, TALL - 56.0, self.wide + EDGE * 2.0, 60.0), 0.0, self.tone.ink);
        for i in 0..16 {
            let right = i % 2 == 0;
            let v = 46.0 + 9.0 * (i % 5) as f32;
            let span = self.wide + 300.0;
            let u = (t * v + i as f32 * 377.0).rem_euclid(span) - 150.0;
            let (x, y, c) = if right { (u, TALL - 34.0, 0xfff0ccff) } else { (self.wide - u, TALL - 44.0, 0xff5a4aff) };
            kit.glow(p, x + by, y, 22.0, 6.0, see(c, 0.55 * (0.25 + 0.75 * lamp)));
            kit.dot(p, x + by, y, 1.6, see(c, 0.95));
        }
        kit.glow(p, m.sx.x, m.sy.x, 240.0, 240.0, see(0xffd9a0ff, 0.055 * m.here.x));
        busy
    }
}

// ---------- созвездия ----------

struct Node {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    /// Собственное медленное движение.
    dx: f32,
    dy: f32,
    size: f32,
}

pub struct Links {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    stars: Vec<Star>,
    nodes: Vec<Node>,
    /// Где курсор был в прошлый раз и сколько секунд он там лежит.
    rest: (f32, f32, f32),
    /// Круги света от ударов музыки: место и сколько секунд назад.
    rings: Vec<(f32, f32, f32)>,
    hits: u32,
    batch: Batch,
    thread: ID2D1Bitmap1,
}

/// Насколько курсор притягивает звёзды, если лежит уже столько секунд. Без этого они сбивались вокруг него в кучу,
/// линий становилось всё больше, и обои не успокаивались никогда.
fn charm(rest: f32) -> f32 {
    1.0 - soft((rest - 2.0) / 2.0)
}

// Scene coordinates are finite. Once the pointer has fully faded out, its
// contribution is exactly zero; keep music rings and node motion independent.
fn pointer_light(strength: f32, dx: f32, dy: f32) -> f32 {
    if strength == 0.0 { strength } else { strength * (1.0 - dx.hypot(dy) / 340.0).max(0.0) }
}

#[test]
fn charms() {
    assert_eq!([0.0, 2.0, 3.0, 4.0, 900.0].map(charm), [1.0, 1.0, 0.5, 0.0, 0.0]);
}

impl Links {
    fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Links> {
        let (top, low, haze) = (rgb(tone.top), rgb(tone.low), rgb(tone.haze));
        let sky = kit.sky(p, wide, k, SkyKind::Stars, tone, [0; 4], move |x, y| {
            // туманность наискосок
            let u = (y - 250.0 - x * 0.32) / 330.0;
            let fog = wave(3, x / 310.0 + y / 700.0) * 0.5 + wave(9, x / 130.0 - y / 240.0) * 0.28 + wave(17, y / 95.0 + x / 400.0) * 0.2;
            let band = (1.0 - (u + fog * 0.6).abs()).clamp(0.0, 1.0);
            let c = blend(top, low, 0.25 + 0.35 * y / TALL);
            blend(blend(c, low, band * 0.6), haze, band * band * 0.26 * (0.7 + 0.5 * fog))
        })?;
        let mut dice = Dice::new(21);
        let count = (wide * TALL / 17500.0) as usize;
        let nodes = (0..count).map(|_| {
            let (a, v) = (dice.between(0.0, 6.3), dice.between(4.0, 13.0));
            Node { x: dice.between(0.0, wide), y: dice.between(0.0, TALL), vx: 0.0, vy: 0.0, dx: a.cos() * v, dy: a.sin() * v, size: 1.1 + 1.7 * dice.one().powi(2) }
        }).collect();
        Ok(Links { wide, k, tone, sky, stars: starry(&mut Dice::new(77), 130, wide, TALL), nodes, rest: (0.0, 0.0, 9.0), rings: Vec::new(), hits: 0, batch: Batch::new(p)?, thread: thread(p)? })
    }

    fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, dt: f32, m: &Mouse, song: &Song) -> bool {
        kit.put(p, &self.sky, self.k, drift(m, self.wide, 9.0), 0.0);
        twinkle(kit, p, &self.stars, see(self.tone.light, 0.55 * self.tone.lamp()), t, drift(m, self.wide, 14.0), m, song);
        // удар музыки пускает от одной из звёзд круг света
        self.rings.iter_mut().for_each(|q| q.2 += dt);
        self.rings.retain(|q| q.2 < 1.9);
        if song.hits != self.hits && song.on > 0.2 && self.rings.len() < 5 {
            let mut dice = Dice::new(song.hits * 13 + 5);
            let from = &self.nodes[((dice.one() * self.nodes.len() as f32) as usize).min(self.nodes.len() - 1)];
            self.rings.push((from.x, from.y, 0.0));
        }
        self.hits = song.hits;
        let rings = std::mem::take(&mut self.rings);
        let wash = |x: f32, y: f32| rings.iter().map(|q| {
            let d = ((x - q.0).hypot(y - q.1) - q.2 * 620.0) / 105.0;
            (-d * d).exp() * soft((1.9 - q.2) / 1.5)
        }).fold(0.0, f32::max) * song.on;
        let tap = m.taps.last().filter(|q| q.2 < dt * 1.5 + 0.001).copied();
        let mut busy = false;
        self.rest = (m.x, m.y, if (m.x, m.y) == (self.rest.0, self.rest.1) { self.rest.2 + dt } else { 0.0 });
        let charm = m.here.x * charm(self.rest.2);
        for a in &mut self.nodes {
            let (dx, dy) = (m.sx.x - a.x, m.sy.x - a.y);
            let d = dx.hypot(dy).max(1.0);
            // рядом с курсором звёзды чуть расступаются, подальше тянутся к нему
            let k = charm * ((1.0 - d / 330.0).max(0.0) * 70.0 - (1.0 - d / 95.0).max(0.0) * 420.0);
            a.vx += (dx / d * k - a.vx * 1.6) * dt;
            a.vy += (dy / d * k - a.vy * 1.6) * dt;
            if let Some((tx, ty, _)) = tap {
                let (dx, dy) = (a.x - tx, a.y - ty);
                let d = dx.hypot(dy).max(10.0);
                let k = 520.0 * (1.0 - d / 460.0).max(0.0);
                a.vx += dx / d * k;
                a.vy += dy / d * k;
            }
            busy |= a.vx.abs() + a.vy.abs() > 1.0;
            a.x += (a.vx + a.dx) * dt;
            a.y += (a.vy + a.dy) * dt;
            for (v, end) in [(&mut a.x, self.wide), (&mut a.y, TALL)] {
                if *v < -60.0 { *v = end + 50.0 } else if *v > end + 60.0 { *v = -50.0 }
            }
        }
        const FAR: f32 = 168.0;
        for (n, a) in self.nodes.iter().enumerate() {
            let near = |x: f32, y: f32| pointer_light(m.here.x, x - m.sx.x, y - m.sy.x).max(wash(x, y));
            for b in &self.nodes[n + 1..] {
                let (dx, dy) = (a.x - b.x, a.y - b.y);
                if dx.abs() < FAR && dy.abs() < FAR {
                    let d = dx.hypot(dy);
                    if d < FAR {
                        let lit = near((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                        self.batch.line((a.x, a.y), (b.x, b.y), 1.0 + 0.5 * lit, see(self.tone.light, (1.0 - d / FAR).powf(1.3) * (0.20 + 0.34 * song.low * song.on + 0.60 * lit)));
                    }
                }
            }
            if m.here.x > 0.01 {
                let d = (a.x - m.sx.x).hypot(a.y - m.sy.x);
                if d < 210.0 {
                    self.batch.line((a.x, a.y), (m.sx.x, m.sy.x), 1.1, see(self.tone.light, m.here.x * (1.0 - d / 210.0) * 0.6));
                }
            }
        }
        self.batch.flush(&self.thread, false);
        for (n, a) in self.nodes.iter().enumerate() {
            // у каждой звезды своя высота звука
            let own = song.at((n * 11 % 32) as f32 / 32.0);
            let lit = pointer_light(m.here.x, a.x - m.sx.x, a.y - m.sy.x).max(wash(a.x, a.y)).max(own * 0.9);
            let big = 1.0 + 0.4 * lit + 1.1 * own;
            kit.glow(p, a.x, a.y, a.size * 7.0 * big, a.size * 7.0 * big, see(self.tone.light, 0.16 + 0.35 * lit));
            kit.dot(p, a.x, a.y, a.size * big, see(mix(self.tone.light, 0xffffffff, 0.4), 0.72 + 0.28 * lit));
        }
        self.rings = rings;
        for &(x, y, age) in &m.taps {
            let k = soft((1.1 - age) / 0.8);
            if k > 0.0 {
                let size = 30.0 + 430.0 * ease(age / 1.1);
                unsafe { p.dc.DrawEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: size, radiusY: size }, p.ink(see(self.tone.light, 0.30 * k)), 1.4, None) };
            }
        }
        kit.glow(p, m.sx.x, m.sy.x, 230.0, 230.0, see(self.tone.light, 0.07 * m.here.x));
        busy
    }
}

// ---------- волны ----------

pub struct Waves {
    wide: f32,
    k: f32,
    tone: Tone,
    sky: Rc<ID2D1Bitmap1>,
    /// Поперечник линии: из его кусочков видеокарта складывает все волны одним вызовом.
    thread: ID2D1Bitmap1,
    batch: Batch,
    #[cfg(test)]
    fast: bool,
    #[cfg(test)]
    geometry: Option<Vec<[u32; 14]>>,
}

/// Сколько в море линий.
pub const ROWS: usize = 24;

/// Одна линия моря: насколько она близко (0 у горизонта, 1 у берега) и где стоит в штиль.
#[derive(Clone, Copy)]
pub struct Row {
    pub near: f32,
    pub base: f32,
}

impl Row {
    pub fn new(n: usize) -> Row {
        let near = n as f32 / (ROWS - 1) as f32;
        Row { near, base: 215.0 + 800.0 * near.powf(1.12) }
    }

    /// Насколько музыка поднимает линию в месте `u` ширины экрана: бас посередине, верха по краям.
    /// `bands`: звук, который дошёл до этой линии.
    pub fn lift(&self, u: f32, bands: &ear::Bands) -> f32 {
        let side = (u - 0.5).abs() * 2.0;
        let own = ear::between(bands, side * 0.96);
        // у самых краёв и у горизонта спокойнее
        own * (70.0 + 96.0 * self.near) * (1.0 - 0.45 * side)
    }

    /// Высота над точкой `x`. По этой же формуле на волнах стоит питомец.
    /// `hill`: сглаженное место курсора и насколько он сейчас над столом.
    pub fn y(&self, x: f32, t: f32, hill: (f32, f32, f32), taps: &[(f32, f32, f32)]) -> f32 {
        self.y_with::<true>(x, t, hill, taps)
    }

    fn y_with<const FAST: bool>(&self, x: f32, t: f32, hill: (f32, f32, f32), taps: &[(f32, f32, f32)]) -> f32 {
        let (u, base) = (self.near, self.base);
        let mut y = base
            + (26.0 + 30.0 * u) * (x * 0.0021 + t * 0.21 + u * 2.6).sin()
            + (13.0 + 12.0 * u) * (x * 0.0052 - t * 0.29 + u * 5.1).sin()
            + 5.0 * (x * 0.0127 + t * 0.52 + u * 9.0).sin();
        // под курсором линии поднимаются холмом
        if !FAST || hill.2 != 0.0 {
            let (dx, dy) = ((x - hill.0) / 190.0, (base - hill.1) / 250.0);
            y -= 76.0 * hill.2 * (-dx * dx - dy * dy).exp();
        }
        for &(tx, ty, age) in taps {
            let d = (x - tx).hypot((base - ty) * 1.5);
            let ring = (d - age * 430.0) / 80.0;
            y -= 40.0 * (-ring * ring).exp() * (ring * 1.7).cos() * soft((2.4 - age) / 1.8);
        }
        y
    }
}

const REACH: f32 = 360.0;
/// Длина одного кусочка волны.
const STEP: f32 = 12.0;

impl Waves {
    fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32) -> Result<Waves> {
        let (top, low, haze) = (rgb(tone.top), rgb(tone.low), rgb(tone.haze));
        let sky = kit.sky(p, wide, k, SkyKind::Waves, tone, [0; 4], move |x, y| {
            let c = blend(top, low, soft(y / TALL) * 0.50);
            blend(c, haze, 0.20 * (1.0 - (x - wide * 0.68).hypot((y - 620.0) * 1.6) / 1050.0).clamp(0.0, 1.0).powi(2))
        })?;
        Ok(Waves { wide, k, tone, sky, thread: thread(p)?, batch: Batch::new(p)?, #[cfg(test)] fast: true, #[cfg(test)] geometry: None })
    }

    fn draw(&mut self, kit: &Kit, p: &Paint, t: f32, m: &Mouse, song: &Song) {
        #[cfg(test)]
        if !self.fast { return self.draw_with::<false>(kit, p, t, m, song); }
        self.draw_with::<true>(kit, p, t, m, song);
    }

    fn draw_with<const FAST: bool>(&mut self, kit: &Kit, p: &Paint, t: f32, m: &Mouse, song: &Song) {
        kit.put(p, &self.sky, self.k, 0.0, 0.0);
        if song.on > 0.01 {
            kit.glow(p, self.wide / 2.0, 640.0, self.wide * 0.55, 420.0, see(self.tone.haze, (0.30 * song.low + 0.16 * song.kick) * song.on));
        }
        let light = rgb(self.tone.light);
        // гребни звука другого цвета, чем свет курсора
        let crest = rgb(mix(beside(&self.tone, 52.0, 1.7), self.tone.light, 0.35));
        for n in 0..ROWS {
            let row = Row::new(n);
            let u = row.near;
            let own = rgb(mix(self.tone.haze, self.tone.light, 0.45 * u));
            let mut last: Option<f32> = None;
            let mut x = -STEP;
            // звук рождается у берега и уходит к горизонту
            let heard = song.reaches(n);
            let silent = FAST && heard.iter().all(|v| *v == 0.0);
            while x < self.wide + STEP * 2.0 {
                let up = if silent { 0.0 } else { row.lift(x / self.wide, &heard) };
                let y = row.y_with::<FAST>(x, t, (m.sx.x, m.sy.x, m.here.x), &m.taps) - up;
                if let Some(was) = last {
                    // возле курсора и на гребне звука линия светлеет и становится чуть толще
                    let lit = if FAST && m.here.x == 0.0 { 0.75 * m.here.x } else {
                        0.75 * m.here.x * (1.0 - (x - STEP / 2.0 - m.sx.x).hypot((y + was) / 2.0 - m.sy.x) / REACH).max(0.0)
                    };
                    let high = (up / (58.0 + 50.0 * u)).powi(2).min(1.0) * 0.85 * (0.45 + 0.55 * u);
                    let (a, lean) = ((0.18 + 0.30 * u) * (1.0 - lit) * (1.0 - high), (y - was) / STEP);
                    let c = |i: usize| (light[i] * lit + crest[i] * high + own[i] * a) / (lit + high + a) / 255.0;
                    let lit = (lit + high).min(1.0 - a);
                    // картинка рассчитана на линию в полтора пикселя, в ней восемь строк
                    let half = (1.2 + 0.7 * u + 0.5 * lit) * lean.hypot(1.0) * 8.0 / 3.0;
                    self.batch.push(D2D_RECT_F { left: 0.0, top: -half, right: STEP, bottom: half }, D2D1_COLOR_F { r: c(0), g: c(1), b: c(2), a: (lit + a) * p.alpha }, Matrix3x2 { M11: 1.0, M12: lean, M21: 0.0, M22: 1.0, M31: x - STEP, M32: was });
                }
                last = Some(y);
                x += STEP;
            }
        }
        #[cfg(test)]
        if let Some(geometry) = &mut self.geometry { *geometry = self.batch.geometry_bits(); }
        self.batch.flush(&self.thread, false);
        kit.glow(p, m.sx.x, m.sy.x, 300.0, 300.0, see(self.tone.haze, 0.16 * m.here.x));
    }
}



#[cfg(test)]
#[path = "background_tests.rs"]
mod background_tests;

#[cfg(test)]
#[path = "waves_idle_tests.rs"]
mod waves_idle_tests;

#[cfg(test)]
#[path = "sky_creation_probe.rs"]
mod sky_creation_probe;

#[cfg(test)]
#[path = "stars_pointer_tests.rs"]
mod stars_pointer_tests;
