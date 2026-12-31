//! Обложка трека: разобрать картинку, обрезать до квадрата, найти её главный цвет и отдать в точном размере.
use crate::bar::{shrink, Pic};
use crate::paint::{Paint, C};
use std::collections::HashMap;
use windows::core::Result;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

/// Больше нигде в островке не нужно.
const SIDE: u32 = 256;

pub struct Cover {
    pic: Pic,
    /// Главный цвет обложки, осветлённый: им красятся полоски музыки.
    pub tone: C,
    bmp: HashMap<u32, ID2D1Bitmap1>,
}

impl Cover {
    /// То же из строки `data:image/…;base64,…`: так обложку присылают проверки.
    #[cfg(debug_assertions)]
    pub fn open(url: &str) -> Option<Cover> {
        Cover::of(&plain(url.split_once("base64,")?.1))
    }

    /// Из файла картинки, который отдал плеер. Зовётся не из потока окна: разбор занимает несколько миллисекунд.
    pub fn of(file: &[u8]) -> Option<Cover> {
        let (px, side, all) = unsafe { decode(file) }.ok()?;
        let tone = all.map_or_else(|| tone(&shrink(&px, side, 24).0), |all| tone(&all));
        Some(Cover { tone, pic: std::sync::Arc::new((px, side, side)), bmp: HashMap::new() })
    }

    /// Та же самая картинка.
    pub fn same(&self, o: &Cover) -> bool {
        self.pic == o.pic
    }

    /// Для другого окна: картинка общая, второй раз памяти она не занимает.
    pub fn twin(&self) -> Cover {
        Cover { pic: self.pic.clone(), tone: self.tone, bmp: HashMap::new() }
    }

    #[cfg(test)]
    pub fn weak(&self) -> std::sync::Weak<(Vec<u8>, u32, u32)> {
        std::sync::Arc::downgrade(&self.pic)
    }

    pub fn fresh(&mut self) {
        self.bmp.clear();
    }

    /// Картинка со стороной `side` точек страницы, ровно под размер на экране.
    pub fn at(&mut self, p: &Paint, side: f32) -> Option<ID2D1Bitmap1> {
        let px = ((side * p.scale).round() as u32).clamp(1, self.pic.1);
        if !self.bmp.contains_key(&px) {
            let own = shrink(&self.pic.0, self.pic.1, px);
            self.bmp.insert(px, p.bitmap(&own.0, own.1, own.2).ok()?);
        }
        self.bmp.get(&px).cloned()
    }
}

/// Любая картинка из файла, обрезанная до квадрата. Тоже не из потока окна.
pub fn square(file: &[u8]) -> Option<Pic> {
    let (px, side, _) = unsafe { decode(file) }.ok()?;
    Some(std::sync::Arc::new((px, side, side)))
}

/// Точки, сторона и, если картинка не квадратная, она вся целиком 24 на 24: цвет ищем по всей.
unsafe fn decode(bytes: &[u8]) -> Result<(Vec<u8>, u32, Option<Vec<u8>>)> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let make: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = make.CreateStream()?;
    stream.InitializeFromMemory(bytes)?;
    let frame = make.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    let side = w.min(h);
    if side == 0 {
        return Err(E_FAIL.into());
    }
    // лишнее по краям обрезаем, как background-size: cover
    let cut = make.CreateBitmapClipper()?;
    cut.Initialize(&frame, &WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 })?;
    let take = |from: &IWICBitmapSource, to: u32| -> Result<Vec<u8>> {
        let small = make.CreateBitmapScaler()?;
        small.Initialize(from, to, to, WICBitmapInterpolationModeFant)?;
        let same = make.CreateFormatConverter()?;
        same.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0u8; (to * to * 4) as usize];
        same.CopyPixels(std::ptr::null(), to * 4, &mut px)?;
        Ok(px)
    };
    let to = side.min(SIDE);
    let all = if w == h { None } else { Some(take(&frame, 24)?) };
    Ok((take(&cut, to)?, to, all))
}

/// Средний цвет, в котором насыщенные точки весят больше серых, и не темнее 210 из 255.
pub(super) fn tone(px: &[u8]) -> C {
    let (mut s, mut sum) = ([0.0f32; 3], 0.0);
    for p in px.chunks_exact(4) {
        let (hi, lo) = (p[0].max(p[1]).max(p[2]) as f32, p[0].min(p[1]).min(p[2]) as f32);
        let w = (hi - lo).powi(2) / 255.0 + 0.5;
        (0..3).for_each(|n| s[n] += p[2 - n] as f32 * w);
        sum += w;
    }
    let s = s.map(|v| v / sum.max(0.001));
    let up = (210.0 / s[0].max(s[1]).max(s[2]).max(1.0)).max(1.0);
    s.iter().fold(0, |all, v| all << 8 | (v * up).round().min(255.0) as u32) << 8 | 255
}

#[cfg(debug_assertions)]
fn plain(text: &str) -> Vec<u8> {
    let (mut out, mut hold, mut bits) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        hold = hold << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((hold >> bits) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(debug_assertions)]
    fn text() {
        assert_eq!(plain("0J/RgNC40LLQtdGC"), "Привет".as_bytes());
        assert_eq!(plain("YQ=="), b"a");
    }

    #[test]
    fn color() {
        // BGRA: тёмно-красный осветляется, серые точки почти не мешают
        let mut px = [20u8, 20, 100, 255].repeat(8);
        px.extend([60u8, 60, 60, 255].repeat(8));
        let c = tone(&px);
        assert_eq!(c >> 24, 210);
        assert!((c >> 16 & 255) < 60, "{c:08x}");
    }
}
