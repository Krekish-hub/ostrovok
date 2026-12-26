//! Свои обои: картинка, GIF или видео человека. Картинка стоит и процессор не занимает, рисуем её, только пока она
//! чуть сдвигается за курсором. Файл не копируем, помним, где он лежит. В журнал его имя не пишем.
use super::reel::{film, gif, why, Facts, Frame, Reel, Same, Word, SHEETS};
use super::scenes::{Mouse, TALL};
use crate::paint::Paint;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TryRecvError};
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub const ID: &str = "own";
/// Что умеем показать. Чего в Windows не хватает (нет кодека), станет ясно при открытии.
pub const PICS: [&str; 11] = ["jpg", "jpeg", "jfif", "png", "bmp", "webp", "gif", "heic", "heif", "avif", "tif"];
pub const FILMS: [&str; 7] = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv"];

/// На сколько точек сцены картинка уходит за курсором в каждую сторону.
const DRIFT: (f32, f32) = (13.0, 8.0);
/// Уменьшенная копия для карточки в настройках.
const CARD: (u32, u32) = (320, 168);
/// Размытая подложка под картинкой, которая стоит целиком: мелкая, потому что резкой ей быть незачем.
const MIST: (u32, u32) = (96, 54);

fn ext(path: &str) -> String {
    path.rsplit(['\\', '/']).next().and_then(|n| n.rsplit_once('.')).map_or(String::new(), |(_, e)| e.to_lowercase())
}

/// Такой файл можно поставить обоями.
pub fn fits(path: &str) -> bool {
    let e = ext(path);
    PICS.contains(&e.as_str()) || is_film(path)
}

pub fn is_film(path: &str) -> bool {
    FILMS.contains(&ext(path).as_str())
}

/// Почему файл не показать.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Why {
    /// Файла нет или до него не добраться: удалили, вынули флешку.
    Gone,
    /// В этой Windows нет нужного кодека.
    Codec,
    Bad,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::Gone => "gone",
            Why::Codec => "codec",
            Why::Bad => "bad",
        }
    }
}

/// Что показывать и для каких экранов.
#[derive(Clone, Default)]
pub struct Want {
    pub file: String,
    /// Целиком, а не на весь экран.
    pub whole: bool,
    /// Стоит на месте, за курсором не идёт.
    pub calm: bool,
    /// Размеры экранов в пикселях.
    pub screens: Vec<(u32, u32)>,
}

/// До какого размера ужать картинку, чтобы её хватило самому требовательному экрану. Больше своего не делаем.
/// `lying`: повёрнута боком, ширина и высота меняются местами.
pub fn fitted((w, h): (u32, u32), screens: &[(u32, u32)], whole: bool, lying: bool) -> (u32, u32) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let need = |&(a, b): &(u32, u32)| {
        let (a, b) = if lying { (b as f64, a as f64) } else { (a as f64, b as f64) };
        if whole { (a / w).min(b / h) } else { (a / w).max(b / h) }
    };
    let k = screens.iter().map(need).fold(0.0, f64::max).min(1.0);
    // кодекам и видеокартам нужны чётные стороны
    let even = |v: f64| ((v * k / 2.0).round() as u32 * 2).max(2);
    if k <= 0.0 { (w as u32, h as u32) } else { (even(w), even(h)) }
}

/// Где лежит картинка размером `w` на `h` на экране `wide` на `tall`: середина на середине.
fn lay((w, h): (f32, f32), (wide, tall): (f32, f32), whole: bool) -> D2D_RECT_F {
    let k = if whole { (wide / w).min(tall / h) } else { (wide / w).max(tall / h) };
    let (w, h) = (w * k, h * k);
    D2D_RECT_F { left: (wide - w) / 2.0, top: (tall - h) / 2.0, right: (wide + w) / 2.0, bottom: (tall + h) / 2.0 }
}

// ---------- открытие ----------

/// Чем кончилась прошлая попытка: код ошибки или 0.
static LAST: AtomicI32 = AtomicI32::new(0);

/// Файл открывается в своём потоке: на медленном диске это секунды, а обои тем временем живут дальше.
pub struct Load {
    want: Want,
    from: Option<Receiver<Word>>,
    back: Sender<usize>,
    open: Option<(Facts, [isize; SHEETS])>,
}

impl Load {
    pub fn start(p: &Paint, want: Want, spot: f64) -> Load {
        let (say, from) = sync_channel(SHEETS);
        let (back, free) = channel();
        (0..SHEETS).for_each(|n| back.send(n).unwrap_or(()));
        let (card, own) = (Same::of(p), want.clone());
        std::thread::spawn(move || {
            let end = say.clone();
            if let Err(e) = card.and_then(|card| work(&card, &own, spot, say, free)) {
                // пропавший файл пробуем каждые 15 секунд: в журнале хватит и одной строки
                if LAST.swap(e.code().0, Relaxed) != e.code().0 {
                    crate::log::note(format!("свои обои не открылись, код {:08X}", e.code().0));
                }
                // такие файлы Windows открывает всегда: значит, дело в самом файле
                let plain = ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "avi"].contains(&ext(&own.file).as_str()) || e.code() == MF_E_UNSUPPORTED_BYTESTREAM_TYPE && !["mkv", "webm"].contains(&ext(&own.file).as_str());
                let _ = end.send(Word::Fail(match why(&e) {
                    Why::Codec if plain => Why::Bad,
                    w => w,
                }));
            }
        });
        Load { want, from: Some(from), back, open: None }
    }

    /// Готово ли. Второй раз после ответа не зовут.
    pub fn poll(&mut self, p: &Paint) -> Option<std::result::Result<Own, Why>> {
        loop {
            return Some(match self.from.as_ref()?.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err(Why::Bad),
                Ok(Word::Fail(why)) => Err(why),
                Ok(Word::Open(facts, all)) => {
                    self.open = Some((facts, all));
                    continue;
                }
                Ok(Word::Pic(all)) => Own::pic(p, &self.want, &all).map_err(|e| why(&e)),
                Ok(Word::Frame(f)) => self.reel(p, f).map_err(|e| why(&e)),
            });
        }
    }

    fn reel(&mut self, p: &Paint, first: Frame) -> Result<Own> {
        let ((facts, all), from) = (self.open.ok_or(E_FAIL)?, self.from.take().ok_or(E_FAIL)?);
        let reel = Reel::new(p, facts, all, from, self.back.clone(), first)?;
        let mut mist = None;
        if self.want.whole {
            reel.with(None, |b| mist = blur(p, b).ok());
        }
        Ok(Own { kind: Kind::Reel(reel), whole: self.want.whole, calm: self.want.calm, mist })
    }
}

fn work(card: &Same, want: &Want, spot: f64, say: SyncSender<Word>, free: Receiver<usize>) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if is_film(&want.file) {
            return film(card, want, spot, say, free);
        }
        let make = crate::clips::factory()?;
        let file = make.CreateDecoderFromFilename(&HSTRING::from(want.file.as_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        if file.GetContainerFormat()? == GUID_ContainerFormatGif && file.GetFrameCount()? > 1 {
            return gif(card, &make, &file, spot, say, free);
        }
        let _ = say.send(Word::Pic(picture(&make, &file.GetFrame(0)?.cast()?, want)?));
    }
    Ok(())
}

/// Картинка под каждый экран, точка в точку. Одинаковым экранам хватает одной.
unsafe fn picture(make: &IWICImagingFactory, own: &IWICBitmapFrameDecode, want: &Want) -> Result<Vec<(Vec<u8>, u32, u32)>> {
    let turn = turned(own);
    let from: IWICBitmapSource = own.cast()?;
    let (mut w, mut h) = (0, 0);
    from.GetSize(&mut w, &mut h)?;
    let mut all: Vec<(Vec<u8>, u32, u32)> = Vec::new();
    let mut done: Vec<(u32, u32)> = Vec::new();
    for screen in &want.screens {
        if done.contains(screen) {
            continue;
        }
        done.push(*screen);
        // запас по краям, чтобы было куда сдвигаться
        let k = if want.whole || want.calm { 1.0 } else { 1.0 + 2.0 * (DRIFT.0 / (screen.0 as f32 / screen.1 as f32 * TALL)).max(DRIFT.1 / TALL) };
        let need = ((screen.0 as f32 * k).ceil() as u32, (screen.1 as f32 * k).ceil() as u32);
        // у снимка с телефона, лежащего боком, стороны поменяны местами
        let (a, b) = fitted((w, h), &[need], want.whole, turn.0 & 1 == 1);
        let less = make.CreateBitmapScaler()?;
        less.Initialize(&from, a, b, WICBitmapInterpolationModeFant)?;
        let same = make.CreateFormatConverter()?;
        same.Initialize(&less, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0u8; a as usize * b as usize * 4];
        same.CopyPixels(std::ptr::null(), a * 4, &mut px)?;
        // поворачиваем уже готовую: разборщик JPEG отдаёт строки по порядку, и поворот на лету шёл бы минутами
        let own = make.CreateBitmapFromMemory(a, b, &GUID_WICPixelFormat32bppPBGRA, a * 4, &px)?;
        if turn.0 != 0 {
            let to = make.CreateBitmapFlipRotator()?;
            to.Initialize(&own, WICBitmapTransformOptions(turn.0))?;
            let (mut a, mut b) = (0, 0);
            to.GetSize(&mut a, &mut b)?;
            to.CopyPixels(std::ptr::null(), a * 4, &mut px)?;
            all.push((px, a, b));
        } else {
            all.push((px, a, b));
        }
    }
    if all.is_empty() { Err(E_FAIL.into()) } else { Ok(all) }
}

/// Как телефон держали при съёмке: метка в самом файле.
unsafe fn turned(own: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let read = || -> Result<u16> {
        let mut v = Default::default();
        own.GetMetadataQueryReader()?.GetMetadataByName(windows::core::w!("System.Photo.Orientation"), &mut v)?;
        u16::try_from(&v)
    };
    let (flip, a, b, c) = (WICBitmapTransformFlipHorizontal.0, WICBitmapTransformRotate90.0, WICBitmapTransformRotate180.0, WICBitmapTransformRotate270.0);
    WICBitmapTransformOptions(match read().unwrap_or(1) {
        2 => flip,
        3 => b,
        4 => b | flip,
        5 => c | flip,
        6 => a,
        7 => a | flip,
        8 => c,
        _ => WICBitmapTransformRotate0.0,
    })
}

// ---------- показ ----------

enum Kind {
    Pic(Vec<ID2D1Bitmap1>),
    Reel(Reel),
}

pub struct Own {
    kind: Kind,
    whole: bool,
    calm: bool,
    /// Она же, размытая: ложится под картинку, которая стоит целиком.
    mist: Option<ID2D1Bitmap1>,
}

/// Одна на все экраны: кадр разбираем один раз.
pub type Shared = Rc<RefCell<Own>>;

impl Own {
    fn pic(p: &Paint, want: &Want, all: &[(Vec<u8>, u32, u32)]) -> Result<Own> {
        let pics: Vec<_> = all.iter().map(|(px, w, h)| p.bitmap(px, *w, *h)).collect::<Result<_>>()?;
        let mist = pics.first().filter(|_| want.whole).and_then(|b| blur(p, b).ok());
        Ok(Own { kind: Kind::Pic(pics), whole: want.whole, calm: want.calm, mist })
    }

    pub fn reel(&mut self) -> Option<&mut Reel> {
        match &mut self.kind {
            Kind::Reel(r) => Some(r),
            _ => None,
        }
    }

    /// Уменьшенная копия того, что сейчас на экране: для карточки в настройках и чтобы взять с неё цвет.
    pub fn small(&self, p: &Paint) -> Option<Vec<u8>> {
        let mut px = None;
        match &self.kind {
            Kind::Pic(all) => px = all.first().and_then(|b| shrink(p, b).ok()),
            Kind::Reel(r) => r.with(None, |b| px = shrink(p, b).ok()),
        }
        px
    }

    /// Не двигается никогда, даже за курсором.
    pub fn stands(&self) -> bool {
        self.whole || self.calm
    }

    pub fn about(&self) -> String {
        LAST.store(0, Relaxed);
        match &self.kind {
            Kind::Pic(all) => format!("свои обои: картинка, готовых {}", all.len()),
            Kind::Reel(r) => format!("свои обои: ролик {}x{}, {:.0} кадров в секунду, разбирает {}", r.facts.size.0, r.facts.size.1, 1.0 / r.facts.each, if r.facts.hard { "видеокарта" } else { "процессор" }),
        }
    }
}

/// Свои обои на одном экране.
pub struct View {
    pub own: Shared,
    pub wide: f32,
    pub k: f32,
}

impl View {
    pub fn draw(&self, p: &Paint, m: &Mouse) {
        let own = self.own.borrow();
        let screen = (self.wide, TALL);
        if let Some(b) = &own.mist {
            // края размытой подложки светлеют, поэтому кладём её шире экрана
            let a = lay((MIST.0 as f32, MIST.1 as f32), (self.wide * 1.12, TALL * 1.12), false);
            let (x, y) = (self.wide * 0.06, TALL * 0.06);
            unsafe { p.dc.DrawBitmap(b, Some(&D2D_RECT_F { left: a.left - x, top: a.top - y, right: a.right - x, bottom: a.bottom - y }), 1.0, D2D1_INTERPOLATION_MODE_CUBIC, None, None) };
            p.fill(crate::paint::r(0.0, 0.0, self.wide, TALL), 0.0, 0x00000066);
        }
        match &own.kind {
            Kind::Pic(all) => {
                // у рисунка бывает прозрачный фон, под ним чёрное, а не прежние обои
                if own.mist.is_none() {
                    p.fill(crate::paint::r(0.0, 0.0, self.wide, TALL), 0.0, 0x000000ff);
                }
                // та, что готовили для этого экрана
                let size = |b: &ID2D1Bitmap1| unsafe { b.GetPixelSize() };
                let far = |b: &&ID2D1Bitmap1| {
                    let (s, a) = (size(b), lay((size(b).width as f32, size(b).height as f32), screen, own.whole));
                    (((a.right - a.left) * self.k - s.width as f32).abs() * 10.0) as i64
                };
                let Some(b) = all.iter().min_by_key(far) else { return };
                let s = size(b);
                if own.stands() {
                    return self.put(p, b, lay((s.width as f32, s.height as f32), screen, own.whole));
                }
                let (dx, dy) = DRIFT;
                let big = 1.0 + 2.0 * (dx / self.wide).max(dy / TALL);
                let a = lay((s.width as f32, s.height as f32), (self.wide * big, TALL * big), false);
                let (x, y) = (self.wide * (big - 1.0) / 2.0 + (m.sx.x / self.wide - 0.5) * 2.0 * dx, TALL * (big - 1.0) / 2.0 + (m.sy.x / TALL - 0.5) * 2.0 * dy);
                // на месте картинка стоит точка в точку: сдвиг на долю точки её мылил бы
                let near = |v: f32, speed: f32| {
                    let whole = (v * self.k).round() / self.k;
                    whole + (v - whole) * (speed.abs() / 40.0).min(1.0)
                };
                let (x, y) = (near(a.left - x, m.sx.v), near(a.top - y, m.sy.v));
                self.put(p, b, D2D_RECT_F { left: x, top: y, right: x + a.right - a.left, bottom: y + a.bottom - a.top });
            }
            Kind::Reel(r) => {
                let size = (r.facts.size.0 as f32, r.facts.size.1 as f32);
                r.with(Some(p), |b| self.put(p, b, lay(size, screen, own.whole)));
            }
        }
    }

    /// Картинка на своё место.
    fn put(&self, p: &Paint, b: &ID2D1Bitmap1, a: D2D_RECT_F) {
        unsafe {
            let same = ((a.right - a.left) * self.k - b.GetPixelSize().width as f32).abs() < 1.5;
            let how = if same { D2D1_INTERPOLATION_MODE_LINEAR } else { D2D1_INTERPOLATION_MODE_CUBIC };
            p.dc.DrawBitmap(b, Some(&a), 1.0, how, None, None);
        }
    }
}

/// Картинка на лист для карточки, точки BGRA.
fn shrink(p: &Paint, b: &ID2D1Bitmap1) -> Result<Vec<u8>> {
    unsafe {
        let dc = p.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let how = |o| D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: o, ..Default::default() };
        let size = D2D_SIZE_U { width: CARD.0, height: CARD.1 };
        let sheet = dc.CreateBitmap(size, None, 0, &how(D2D1_BITMAP_OPTIONS_TARGET))?;
        let own = b.GetPixelSize();
        dc.SetTarget(&sheet);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
        dc.DrawBitmap(b, Some(&lay((own.width as f32, own.height as f32), (CARD.0 as f32, CARD.1 as f32), false)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        dc.EndDraw(None, None)?;
        let copy = dc.CreateBitmap(size, None, 0, &how(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
        copy.CopyFromBitmap(None, &sheet, None)?;
        let m = copy.Map(D2D1_MAP_OPTIONS_READ)?;
        let line = CARD.0 as usize * 4;
        let px = (0..CARD.1 as usize).flat_map(|y| std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), line)).copied().collect();
        copy.Unmap()?;
        Ok(px)
    }
}

/// Почти чёрный кадр: так начинается половина роликов, для карточки он не годится.
pub fn dark(px: &[u8]) -> bool {
    px.chunks_exact(4).map(|c| *c[..3].iter().max().unwrap_or(&0) as u64).sum::<u64>() < px.len() as u64 / 4 * 28
}

fn card() -> std::path::PathBuf {
    crate::sys::data_dir().join("wall.pic")
}

/// Копия для карточки лежит на диске: обои рисует другой процесс, да и после перезапуска она нужна сразу.
pub fn keep(px: &[u8]) {
    let (path, new) = (card(), card().with_extension("new"));
    if std::fs::write(&new, px).and_then(|_| std::fs::rename(&new, &path)).is_err() {
        let _ = std::fs::remove_file(new);
    }
}

pub fn kept() -> Option<crate::bar::Pic> {
    let px = std::fs::read(card()).ok()?;
    (px.len() == (CARD.0 * CARD.1 * 4) as usize).then(|| std::sync::Arc::new((px, CARD.0, CARD.1)))
}

/// Маленькая размытая копия на весь экран.
fn blur(p: &Paint, b: &ID2D1Bitmap1) -> Result<ID2D1Bitmap1> {
    unsafe {
        let dc = p.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
        let sheet = || dc.CreateBitmap(D2D_SIZE_U { width: MIST.0, height: MIST.1 }, None, 0, &how);
        let (small, out) = (sheet()?, sheet()?);
        let own = b.GetPixelSize();
        let a = lay((own.width as f32, own.height as f32), (MIST.0 as f32, MIST.1 as f32), false);
        dc.SetTarget(&small);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
        dc.DrawBitmap(b, Some(&a), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        dc.EndDraw(None, None)?;
        let soft = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        soft.SetInput(0, &small, true);
        soft.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &5.0f32.to_ne_bytes())?;
        // края не темнеют: за ними будто продолжается то же самое
        soft.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &D2D1_BORDER_MODE_HARD.0.to_ne_bytes())?;
        dc.SetTarget(&out);
        dc.BeginDraw();
        dc.DrawImage(&soft.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_COPY);
        dc.EndDraw(None, None)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::reel::tests::{shoot, SOFT};
    use super::*;
    use windows_numerics::Matrix3x2;
    use std::time::{Duration, Instant};

    const SCREEN: (u32, u32) = (960, 540);

    /// Точка готового рисунка: красный, зелёный, синий.
    fn dot(p: &Paint, x: u32, y: u32) -> [u8; 3] {
        unsafe {
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
            let b = p.dc.CreateBitmap(D2D_SIZE_U { width: SCREEN.0, height: SCREEN.1 }, None, 0, &how).unwrap();
            b.CopyFromBitmap(None, &p.dc.GetTarget().unwrap().cast::<ID2D1Bitmap1>().unwrap(), None).unwrap();
            let m = b.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let c = std::slice::from_raw_parts(m.bits.add((y * m.pitch + x * 4) as usize), 4);
            let c = [c[2], c[1], c[0]];
            let _ = b.Unmap();
            c
        }
    }

    fn open(p: &Paint, file: &str, whole: bool, spot: f64) -> std::result::Result<Shared, Why> {
        let mut l = Load::start(p, Want { file: file.into(), whole, calm: false, screens: vec![SCREEN] }, spot);
        let from = Instant::now();
        loop {
            if let Some(got) = l.poll(p) {
                println!("открыто за {:.0} мс", from.elapsed().as_secs_f32() * 1000.0);
                return got.map(|o| Rc::new(RefCell::new(o)));
            }
            // на только что поднятой Windows первое обращение к видео бывает долгим
            assert!(from.elapsed() < Duration::from_secs(120), "не дождались");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn draw(p: &mut Paint, own: &Shared, name: &str) {
        let k = SCREEN.1 as f32 / TALL;
        let v = View { own: own.clone(), wide: SCREEN.0 as f32 / k, k };
        let mut m = Mouse { x: v.wide / 2.0, y: TALL / 2.0, ..Default::default() };
        (m.sx.x, m.sy.x) = (m.x, m.y);
        p.begin();
        unsafe { p.dc.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 }) };
        v.draw(p, &m);
        unsafe { p.dc.SetTransform(&Matrix3x2::identity()) };
        p.end().unwrap();
        p.dump(name);
    }

    fn red(c: [u8; 3]) -> bool {
        c[0] > 170 && c[1] < 80 && c[2] < 80
    }
    fn blue(c: [u8; 3]) -> bool {
        c[2] > 170 && c[0] < 80 && c[1] < 80
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ostrovok-own-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Видео: углы на местах, кадры идут вовремя, конец переходит в начало без заминки, поворот из файла учтён.
    #[test]
    fn films() {
        let Some(mut p) = Paint::off((SCREEN.0 as f32, SCREEN.1 as f32), 1.0) else { return println!("Direct2D не ответил") };
        let dir = folder("film");
        let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
        if let Err(e) = shoot(&path("a.mp4"), (640, 360), 30, 30, 0) {
            return println!("видео не снять: {e}");
        }
        let own = open(&p, &path("a.mp4"), false, 0.0).unwrap();
        println!("{}", own.borrow().about());
        draw(&mut p, &own, "видео");
        let (a, b) = (dot(&p, 30, 30), dot(&p, 930, 510));
        assert!(red(a) && blue(b), "{a:?} {b:?}");
        // две с половиной секунды: круг кончится дважды
        let (from, mut shown, mut worst, mut last) = (Instant::now(), 0, 0.0f64, Instant::now());
        // на GitHub видеокарты нет, и рисованием заняты все ядра сразу: там ждём те же два круга, сколько бы они ни шли
        let ci = std::env::var_os("CI").is_some();
        while if ci { shown < 70 && from.elapsed() < Duration::from_secs(60) } else { from.elapsed() < Duration::from_millis(2500) } {
            let new = own.borrow_mut().reel().unwrap().turn(Instant::now(), true).unwrap();
            if new {
                worst = worst.max(last.elapsed().as_secs_f64());
                (last, shown) = (Instant::now(), shown + 1);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("кадров {shown}, самый длинный перерыв {:.0} мс", worst * 1000.0);
        assert!((70..=78).contains(&shown) && (ci || worst < 0.09), "{shown} {worst}");
        // с середины
        let own = open(&p, &path("a.mp4"), false, 0.5).unwrap();
        let spot = own.borrow_mut().reel().unwrap().spot();
        assert!((0.45..0.6).contains(&spot), "{spot}");
        // телефон держали стоймя: в файле кадр лежит, и показать его надо повёрнутым. И видеокартой, и процессором
        shoot(&path("b.mp4"), (640, 360), 30, 6, 90).unwrap();
        for soft in [false, true] {
            SOFT.store(soft, std::sync::atomic::Ordering::Relaxed);
            let own = open(&p, &path("b.mp4"), true, 0.0).unwrap();
            println!("{}", own.borrow().about());
            draw(&mut p, &own, if soft { "видео-стоймя-процессором" } else { "видео-стоймя" });
            // стоит целиком посередине: ширина 304 точки из 960
            let ends = [dot(&p, 960 / 2 - 304 / 2 + 15, 20), dot(&p, 960 / 2 + 304 / 2 - 15, 20), dot(&p, 960 / 2 - 304 / 2 + 15, 520), dot(&p, 960 / 2 + 304 / 2 - 15, 520)];
            println!("углы {ends:?}");
            assert!(ends.iter().any(|c| red(*c)) && ends.iter().any(|c| blue(*c)), "{ends:?}");
        }
        SOFT.store(false, std::sync::atomic::Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// GIF из двух кадров 4 на 2 точки: красный слева, потом поверх него синий квадрат справа.
    fn tiny() -> Vec<u8> {
        let mut out = b"GIF89a\x04\0\x02\0\x91\0\0".to_vec();
        out.extend([255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0]);
        let mut frame = |x: u8, w: u8, dots: &[u8]| {
            out.extend([0x21, 0xF9, 4, 4, 20, 0, 0, 0, 0x2C, x, 0, 0, 0, w, 0, 2, 0, 0, 2]);
            // сброс таблицы после каждых двух точек: коды остаются трёхбитными
            let mut codes: Vec<u32> = dots.chunks(2).flat_map(|c| std::iter::once(4).chain(c.iter().map(|d| *d as u32))).collect();
            codes.push(5);
            let bits: u64 = codes.iter().enumerate().fold(0, |all, (n, c)| all | (*c as u64) << (n * 3));
            let long = (codes.len() * 3).div_ceil(8);
            out.push(long as u8);
            out.extend(&bits.to_le_bytes()[..long]);
            out.push(0);
        };
        frame(0, 4, &[0; 8]);
        frame(2, 2, &[1; 4]);
        out.push(0x3B);
        out
    }

    #[test]
    fn gifs_and_pictures() {
        let Some(mut p) = Paint::off((SCREEN.0 as f32, SCREEN.1 as f32), 1.0) else { return println!("Direct2D не ответил") };
        let dir = folder("pic");
        let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
        std::fs::write(path("a.gif"), tiny()).unwrap();
        let own = open(&p, &path("a.gif"), false, 0.0).unwrap();
        draw(&mut p, &own, "gif-1");
        assert!(red(dot(&p, 100, 270)) && red(dot(&p, 860, 270)), "первый кадр красный весь");
        let from = Instant::now();
        while !own.borrow_mut().reel().unwrap().turn(Instant::now(), true).unwrap() {
            assert!(from.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(2));
        }
        let late = if std::env::var_os("CI").is_some() { 1.0 } else { 0.3 };
        assert!((0.17..late).contains(&from.elapsed().as_secs_f64()), "второй через 0,2 с, а не через {:?}", from.elapsed());
        draw(&mut p, &own, "gif-2");
        assert!(red(dot(&p, 100, 270)) && blue(dot(&p, 860, 270)), "второй меняет только правую половину");

        // картинка 300 на 200: слева красная, справа синяя
        let mut bmp = b"BM".to_vec();
        for n in [54 + 300 * 200 * 4u32, 0, 54, 40, 300, 200u32.wrapping_neg(), 1 | 32 << 16, 0, 300 * 200 * 4, 0, 0, 0, 0] {
            bmp.extend(n.to_le_bytes());
        }
        (0..300 * 200).for_each(|i| bmp.extend(if i % 300 < 150 { [0u8, 0, 255, 255] } else { [255, 0, 0, 255] }));
        std::fs::write(path("a.bmp"), bmp).unwrap();
        for whole in [false, true] {
            let own = open(&p, &path("a.bmp"), whole, 0.0).unwrap();
            assert!(own.borrow_mut().reel().is_none() && own.borrow().stands() == whole);
            draw(&mut p, &own, if whole { "картинка-целиком" } else { "картинка" });
            let px = own.borrow().small(&p).unwrap();
            assert!(px.len() == (CARD.0 * CARD.1 * 4) as usize && !dark(&px) && px[2] == 255 && px[CARD.0 as usize * 4 - 4] == 255, "копия для карточки: слева красное, справа синее");
            assert!(red(dot(&p, 300, 20)) && blue(dot(&p, 660, 520)));
            let edge = dot(&p, 5, 270);
            assert_eq!(red(edge), !whole, "по краям подложка темнее: {edge:?}");
            assert!(edge[0] > 60, "{edge:?}");
        }
        // чего нет и что испорчено
        assert_eq!(open(&p, &path("нет.jpg"), false, 0.0).err(), Some(Why::Gone));
        assert_eq!(open(&p, &path("нет.mp4"), false, 0.0).err(), Some(Why::Gone));
        // испорченному не хватает не кодека: советовать его ставить не надо
        for (n, why) in [("b.jpg", Why::Bad), ("b.mp4", Why::Bad), ("b.heic", Why::Codec), ("b.webm", Why::Codec)] {
            std::fs::write(path(n), "это не картинка").unwrap();
            assert_eq!(open(&p, &path(n), false, 0.0).err(), Some(why), "{n}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Большие файлы для набора `own-check`: `OSTROVOK_FILM=папка cargo test wall::own::tests::samples -- --ignored`.
    #[test]
    #[ignore]
    fn samples() {
        let Some(dir) = std::env::var_os("OSTROVOK_FILM").map(std::path::PathBuf::from) else { return };
        let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
        shoot(&path("hd60.mp4"), (1920, 1080), 60, 300, 0).unwrap();
        shoot(&path("uhd30.mp4"), (3840, 2160), 30, 90, 0).unwrap();
        std::fs::write(path("a.gif"), tiny()).unwrap();
        std::fs::write(path("broken.mp4"), "это не видео").unwrap();
        let (w, h) = (3840u32, 2160u32);
        let mut bmp = b"BM".to_vec();
        for n in [54 + w * h * 4, 0, 54, 40, w, h.wrapping_neg(), 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0] {
            bmp.extend(n.to_le_bytes());
        }
        (0..w * h).for_each(|i| bmp.extend(if i % w < w / 2 { [40u8, 40, 230, 255] } else { [200, (i / w / 16) as u8, 30, 255] }));
        std::fs::write(path("pic.bmp"), bmp).unwrap();
    }

    #[test]
    fn sizes() {
        let two = [(1920, 1080), (2560, 1440)];
        assert_eq!(fitted((3840, 2160), &two, false, false), (2560, 1440), "4K ужимается до большего экрана");
        assert_eq!(fitted((1280, 720), &two, false, false), (1280, 720), "маленькое не растягиваем");
        assert_eq!(fitted((4000, 6000), &two[..1], false, false), (1920, 2880), "стоячая на весь экран");
        assert_eq!(fitted((4000, 6000), &two[..1], true, false), (720, 1080), "стоячая целиком");
        assert_eq!(fitted((3840, 2160), &two[..1], true, true), (1080, 608), "видео с телефона лежит боком");
        assert!(fits("C:\\Фото\\Море.JPG") && fits("D:\\a.b\\кино.mkv") && !fits("C:\\папка.jpg\\текст") && !fits("C:\\a.exe") && is_film("a.MP4") && !is_film("a.gif"));
    }
}
