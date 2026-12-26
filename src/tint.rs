//! Цвет от обоев: главный оттенок картинки рабочего стола и готовые краски для островка, дока и окон.
//! Картинку читаем один раз и потом, только когда Windows сообщила, что настройки рабочего стола сменились.
use crate::paint::C;
use crate::sys::Flag;
use crate::Msg;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};
use tao::event_loop::EventLoopProxy;
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;

const SIDE: u32 = 32;

/// Готовые краски. `acc` для кнопок и переключателей, `deep` для самого островка: почти чёрный, но с тем же оттенком.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tint {
    pub acc: C,
    /// Темнее `acc`: на нём читаются белые значки.
    pub mid: C,
    pub deep: C,
}

/// Пока цвет обоев не известен.
pub const GRAY: Tint = Tint { acc: 0xb5b7bcff, mid: 0x7d8087ff, deep: 0x111112ff };

/// Цвет, который человек выбрал для кнопок: им же красятся окна проводника и диспетчера. Это отдельные процессы.
static ACC: AtomicU32 = AtomicU32::new(0x6ea8ffff);
/// Островок попросил цвет обоев.
pub static WANTED: Flag = Flag::new();

pub fn acc() -> C {
    ACC.load(Ordering::Relaxed)
}

/// Цвет кнопок из файла настроек островка. `list`: готовые цвета, первый значит «как есть».
pub fn adopt() {
    let all = crate::prefs::peek();
    let c = match all["look"]["acc"].as_u64() {
        Some(6) => Tint::read(&all["tint"]).map(|t| t.acc),
        Some(n @ 1..6) => Some(ACCENTS[n as usize]),
        _ => None,
    };
    ACC.store(c.unwrap_or(ACCENTS[0]), Ordering::Relaxed);
}

/// Цвета кнопок из настроек, как их показывают док и окна.
pub const ACCENTS: [C; 6] = [0x6ea8ffff, 0x5b9dffff, 0xa98bffff, 0xff7eb6ff, 0xffa04dff, 0x3fcfc0ff];

/// Светлота, насыщенность и оттенок (в радианах) в OKLCH.
fn split(c: [f32; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let x = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let y = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, x.hypot(y), y.atan2(x))
}

/// Обратно. Слишком насыщенное для экрана бледнеет, а оттенок остаётся.
fn join(l: f32, mut c: f32, h: f32) -> C {
    loop {
        let (a, b) = (c * h.cos(), c * h.sin());
        let [x, y, z] = [0.396_337_78 * a + 0.215_803_76 * b, -0.105_561_346 * a - 0.063_854_17 * b, -0.089_484_18 * a - 1.291_485_5 * b].map(|v| (l + v).powi(3));
        let all = [4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z, -1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z, -0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z];
        if c < 0.002 || all.iter().all(|v| (-0.0005..=1.0005).contains(v)) {
            let byte = |v: f32| ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }).clamp(0.0, 1.0) * 255.0).round() as u32;
            return all.into_iter().fold(0, |sum, v| sum << 8 | byte(v)) << 8 | 255;
        }
        c -= 0.004;
    }
}

impl Tint {
    fn new(chroma: f32, hue: f32) -> Tint {
        // серые обои: краски почти без цвета
        let k = (chroma / 0.05).min(1.0);
        Tint { acc: join(0.77, 0.135 * k, hue), mid: join(0.6, 0.17 * k, hue), deep: join(0.17, 0.04 * k, hue) }
    }

    /// Из одного цвета: у живых обоев он известен заранее.
    pub fn of(c: C) -> Tint {
        let (_, chroma, hue) = split([c >> 24, c >> 16 & 255, c >> 8 & 255].map(|v| v as f32 / 255.0));
        Tint::new(chroma, hue)
    }

    pub fn read(v: &Value) -> Option<Tint> {
        let n = |k: &str| v[k].as_u64().map(|c| c as C);
        Some(Tint { acc: n("acc")?, mid: n("mid")?, deep: n("deep")? })
    }

    pub fn json(self) -> Value {
        json!({"acc": self.acc, "mid": self.mid, "deep": self.deep})
    }
}

fn main(px: &[u8]) -> Tint {
    let (chroma, hue) = lead(px);
    Tint::new(chroma, hue)
}

/// Он же одним цветом, из которого `Tint::of` соберёт те же краски.
pub fn one(px: &[u8]) -> C {
    let (chroma, hue) = lead(px);
    join(0.6, chroma.min(0.17), hue)
}

/// Главный оттенок картинки, его насыщенность и угол: точки раскладываем по кругу оттенков, насыщенные весят больше. Точки BGRA.
fn lead(px: &[u8]) -> (f32, f32) {
    const PARTS: usize = 36;
    let mut all = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); PARTS]; // вес, насыщенность, косинус и синус оттенка
    let mut count = 0.0;
    for p in px.chunks_exact(4) {
        let (l, c, h) = split([p[2], p[1], p[0]].map(|v| v as f32 / 255.0));
        count += 1.0;
        // почти чёрное и почти белое глазу кажется бесцветным
        let k = c * ((l - 0.12) / 0.2).clamp(0.0, 1.0) * ((0.99 - l) / 0.08).clamp(0.0, 1.0);
        let n = ((h / std::f32::consts::TAU).rem_euclid(1.0) * PARTS as f32) as usize % PARTS;
        let a = &mut all[n];
        *a = (a.0 + k, a.1 + k * c, a.2 + k * h.cos(), a.3 + k * h.sin());
    }
    // соседние доли круга складываем: один цвет часто ложится на границу
    let near = |n: usize| [PARTS - 2, PARTS - 1, 0, 1, 2].map(|d| all[(n + d) % PARTS]).into_iter().fold((0.0, 0.0, 0.0, 0.0), |s, a| (s.0 + a.0, s.1 + a.1, s.2 + a.2, s.3 + a.3));
    let best = (0..PARTS).map(near).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    if best.0 <= 0.0 || count == 0.0 {
        return (0.0, 0.0);
    }
    // цвет, которого на картинке совсем мало, красит слабее
    let share = (best.0 / count / 0.012).min(1.0);
    (best.1 / best.0 * share, best.3.atan2(best.2))
}

/// Какая картинка сейчас на столе. Windows хранит готовую копию и для слайдов, и для «Windows: интересное».
fn file() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(f) = std::env::var_os("OSTROVOK_PAPER") {
        return Some(f.into());
    }
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper"))
}

/// Сплошной цвет вместо картинки: «0 120 215» в реестре.
fn solid() -> Option<C> {
    let text = |key, name| {
        let mut buf = [0u16; 300];
        let mut n = size_of_val(&buf) as u32;
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut n)) }.is_ok().then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
    };
    if !text(w!("Control Panel\\Desktop"), w!("WallPaper"))?.is_empty() {
        return None;
    }
    let all: Vec<u32> = text(w!("Control Panel\\Colors"), w!("Background"))?.split(' ').filter_map(|v| v.parse().ok()).collect();
    (all.len() == 3).then(|| all.iter().fold(0, |s, v| s << 8 | v.min(&255)) << 8 | 255)
}

unsafe fn small(path: &PathBuf) -> Result<Vec<u8>> {
    let make: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let frame = make.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
    let less = make.CreateBitmapScaler()?;
    less.Initialize(&frame, SIDE, SIDE, WICBitmapInterpolationModeFant)?;
    let same = make.CreateFormatConverter()?;
    same.Initialize(&less, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut px = vec![0u8; (SIDE * SIDE * 4) as usize];
    same.CopyPixels(std::ptr::null(), SIDE * 4, &mut px)?;
    Ok(px)
}

pub fn read() -> Option<Tint> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    #[cfg(debug_assertions)]
    let solid = || solid().filter(|_| std::env::var_os("OSTROVOK_PAPER").is_none());
    solid().map(Tint::of).or_else(|| Some(main(&unsafe { small(&file()?) }.ok()?)))
}

pub fn watch(p: EventLoopProxy<Msg>) {
    let mark = || std::fs::metadata(file()?).ok()?.modified().ok();
    let mut sent = None;
    let mut key = HKEY::default();
    let _ = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\Desktop"), None, KEY_NOTIFY, &mut key) };
    // выбраны готовые цвета: картинку не трогаем
    WANTED.wait(None);
    let mut seen: Option<SystemTime>;
    loop {
        seen = mark();
        if let Some(t) = read().filter(|t| Some(*t) != sent) {
            sent = Some(t);
            let mut v = t.json();
            v["t"] = json!("tint");
            if p.send_event(Msg::ToUi(v)).is_err() {
                return;
            }
        }
        // спим, пока не сменится что-то в настройках рабочего стола
        if key.is_invalid() || unsafe { RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_LAST_SET, None, false) }.is_err() {
            std::thread::sleep(Duration::from_secs(60));
            continue;
        }
        // картинку Windows дописывает чуть позже записи в реестре
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(300));
            if mark() != seen {
                std::thread::sleep(Duration::from_millis(300));
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn many(all: &[([u8; 3], usize)]) -> Vec<u8> {
        all.iter().flat_map(|([r, g, b], n)| [*b, *g, *r, 255].repeat(*n)).collect()
    }
    fn hue(c: C) -> f32 {
        split([c >> 24, c >> 16 & 255, c >> 8 & 255].map(|v| v as f32 / 255.0)).2.to_degrees().rem_euclid(360.0)
    }

    #[test]
    fn there_and_back() {
        for c in [0x5b9dffffu32, 0x3ddc75ff, 0xffa630ff, 0x808080ff, 0x0a2019ff] {
            let (l, k, h) = split([c >> 24, c >> 16 & 255, c >> 8 & 255].map(|v| v as f32 / 255.0));
            let to = join(l, k, h);
            for n in [8, 16, 24] {
                assert!((to >> n & 255).abs_diff(c >> n & 255) <= 1, "{c:08x} {to:08x}");
            }
        }
    }

    #[test]
    fn picks() {
        // небо и немного травы: синий
        let t = main(&many(&[([70, 130, 220], 700), ([60, 120, 50], 200), ([240, 240, 240], 100)]));
        assert!((240.0..275.0).contains(&hue(t.acc)), "{:08x} {}", t.acc, hue(t.acc));
        // закат на чёрном: чёрное не считается
        let t = main(&many(&[([5, 5, 8], 800), ([235, 110, 40], 200)]));
        assert!((30.0..70.0).contains(&hue(t.acc)), "{:08x} {}", t.acc, hue(t.acc));
        // серое остаётся серым
        let t = main(&many(&[([120, 120, 122], 900), ([200, 200, 200], 100)]));
        let (hi, lo) = ([24, 16, 8].map(|n| t.acc >> n & 255).into_iter().max().unwrap(), [24, 16, 8].map(|n| t.acc >> n & 255).into_iter().min().unwrap());
        assert!(hi - lo < 12, "{:08x}", t.acc);
        assert_eq!(main(&[]), Tint::new(0.0, 0.0));
    }

    /// Цвет настоящих обоев и сколько на это ушло: `cargo test -- --ignored paper --nocapture`.
    #[test]
    #[ignore]
    fn paper() {
        let at = std::time::Instant::now();
        let t = read().unwrap();
        println!("{:08x} {:08x} {:08x} за {} мс", t.acc, t.mid, t.deep, at.elapsed().as_millis());
    }

    #[test]
    fn readable() {
        // белые буквы на островке и тёмные на кнопке видны при любом оттенке
        for h in 0..72 {
            let t = Tint::new(0.3, h as f32 * 5.0f32.to_radians());
            let l = |c: C| split([c >> 24, c >> 16 & 255, c >> 8 & 255].map(|v| v as f32 / 255.0)).0;
            assert!(l(t.acc) > 0.74 && l(t.deep) < 0.2, "{h}: {:08x} {:08x}", t.acc, t.deep);
        }
        assert_eq!(Tint::read(&Tint::of(0x5b9dffff).json()), Some(Tint::of(0x5b9dffff)));
    }
}
