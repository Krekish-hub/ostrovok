//! Видео и GIF для своих обоев. Кадры готовит отдельный поток на своём устройстве видеокарты, рисованию он не мешает.
//! Разбирает файл сама Windows (Media Foundation), кодеков с собой не носим. Звук не открываем вовсе: занятая
//! звуковая карта не дала бы компьютеру уснуть.
use super::own::{fitted, Want, Why};
use crate::paint::Paint;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError};
use std::sync::OnceLock;
use std::time::Instant;
use windows::core::{s, w, Interface, Result, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

/// Готовых кадров держим столько: один на экране, два впереди. Запас прячет переход с конца на начало.
pub const SHEETS: usize = 3;

/// Что известно о ролике, когда он открылся.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    /// Размер готовых кадров.
    pub size: (u32, u32),

    /// Сколько секунд держится кадр, если верить файлу.
    pub each: f64,
    /// Кадры разбирает видеокарта.
    pub hard: bool,
}

/// Вести из потока с роликом.
pub enum Word {
    /// Готовая картинка под каждый экран.
    Pic(Vec<(Vec<u8>, u32, u32)>),
    /// Ролик открылся; листы с кадрами общие для двух устройств видеокарты.
    Open(Facts, [isize; SHEETS]),
    Frame(Frame),
    Fail(Why),
}

#[derive(Clone, Copy)]
pub struct Frame {
    n: usize,
    /// Когда показать, от начала показа.
    at: f64,
    /// То же место в файле.
    spot: f64,
}

/// Лист с кадром на нашей стороне.
struct Sheet {
    pic: ID2D1Bitmap1,
    lock: IDXGIKeyedMutex,
}

/// Ролик, который сейчас показывают.
pub struct Reel {
    pub facts: Facts,
    from: Receiver<Word>,
    back: Sender<usize>,
    sheets: Vec<Sheet>,
    now: Option<Frame>,
    next: VecDeque<Frame>,
    clock: f64,
    last: Option<Instant>,
    /// Показано и пропущено кадров.
    count: (u32, u32),
}

/// Устройство видеокарты, на котором рисует этот холст.
fn card(p: &Paint) -> Result<ID3D11Device> {
    unsafe { p.dc.GetDevice()?.cast::<ID2D1Device2>()?.GetDxgiDevice()?.cast() }
}

/// Та же видеокарта для второго потока. Интерфейсами DXGI можно пользоваться из любого.
pub struct Same(IDXGIAdapter);
unsafe impl Send for Same {}

impl Same {
    pub fn of(p: &Paint) -> Result<Same> {
        unsafe { Ok(Same(card(p)?.cast::<IDXGIDevice>()?.GetAdapter()?)) }
    }
}

impl Reel {
    pub fn new(p: &Paint, facts: Facts, all: [isize; SHEETS], from: Receiver<Word>, back: Sender<usize>, first: Frame) -> Result<Reel> {
        let d3 = card(p)?;
        // у кадров видео четвёртый байт пустой, у GIF бывает настоящая прозрачность, но под обоями показывать нечего
        let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let mut sheets = Vec::new();
        for h in all {
            unsafe {
                let mut t: Option<ID3D11Texture2D> = None;
                d3.OpenSharedResource(HANDLE(h as _), &mut t)?;
                let t = t.ok_or(E_FAIL)?;
                sheets.push(Sheet { pic: p.dc.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>()?, Some(&how))?, lock: t.cast()? });
            }
        }
        Ok(Reel { facts, from, back, sheets, now: Some(first), next: VecDeque::new(), clock: first.at, last: None, count: (1, 0) })
    }

    /// Время идёт, если `run`. true: пора показать новый кадр. Ошибка: ролик оборвался.
    pub fn turn(&mut self, now: Instant, run: bool) -> std::result::Result<bool, Why> {
        loop {
            match self.from.try_recv() {
                Ok(Word::Frame(f)) => self.next.push_back(f),
                Ok(Word::Fail(why)) => return Err(why),
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) if self.next.is_empty() => return Err(Why::Bad),
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let gap = self.last.replace(now).map_or(0.0, |t| (now - t).as_secs_f64());
        if !run {
            self.last = None;
            return Ok(false);
        }
        // после долгого перерыва идём с того же места, а не догоняем
        self.clock += if gap < 0.3 { gap } else { 0.0 };
        let mut new = false;
        while let Some(f) = self.next.front().copied().filter(|f| f.at <= self.clock + 0.001) {
            self.next.pop_front();
            if let Some(was) = self.now.replace(f) {
                let _ = self.back.send(was.n);
            }
            self.count.0 += 1;
            self.count.1 += new as u32;
            new = true;
        }
        // видеокарта не успевает готовить: ролик идёт медленнее, но не скачет
        if let Some(f) = self.now.filter(|f| self.next.is_empty() && self.clock > f.at + self.facts.each * 3.0) {
            self.clock = f.at + self.facts.each;
        }
        Ok(new)
    }

    /// Через сколько секунд следующий кадр.
    pub fn due(&self) -> f64 {
        self.next.front().map_or(0.004, |f| (f.at - self.clock).clamp(0.0, 0.25))
    }

    pub fn spot(&self) -> f64 {
        self.now.map_or(0.0, |f| f.spot)
    }

    /// Нынешний кадр. Пока его рисуют, поток с роликом к этому листу не притронется. `p`: холст, на котором рисуют внутри кадра.
    pub fn with(&self, p: Option<&Paint>, f: impl FnOnce(&ID2D1Bitmap1)) {
        let Some(s) = self.now.and_then(|f| self.sheets.get(f.n)) else { return };
        unsafe {
            if s.lock.AcquireSync(0, 1000).is_ok() {
                f(&s.pic);
                // рисунок должен уйти видеокарте раньше, чем мы отдадим лист
                if let Some(p) = p {
                    let _ = p.dc.Flush(None, None);
                }
                let _ = s.lock.ReleaseSync(0);
            }
        }
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        let (all, lost) = self.count;
        if all > 100 {
            crate::log::note(format!("своё видео: кадров {all}, пропущено {lost}"));
        }
    }
}

// ---------- поток с роликом ----------

/// Вызовы Media Foundation. Ищем их сами: в Windows без медиакомпонентов (издания N) этих библиотек нет,
/// и программа, которой они нужны с порога, не запустилась бы вовсе.
struct Kit {
    attributes: unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT,
    kind: unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT,
    file: unsafe extern "system" fn(MF_FILE_ACCESSMODE, MF_FILE_OPENMODE, MF_FILE_FLAGS, PCWSTR, *mut Option<IMFByteStream>) -> HRESULT,
    reader: unsafe extern "system" fn(*mut std::ffi::c_void, *mut std::ffi::c_void, *mut Option<IMFSourceReader>) -> HRESULT,
}

fn kit() -> Option<&'static Kit> {
    static KIT: OnceLock<Option<Kit>> = OnceLock::new();
    KIT.get_or_init(|| unsafe {
        let lib = |name| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok();
        let (plat, read) = (lib(w!("mfplat.dll"))?, lib(w!("mfreadwrite.dll"))?);
        let get = |lib, name: PCSTR| GetProcAddress(lib, name);
        let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(get(plat, s!("MFStartup"))?);
        start(MF_VERSION, MFSTARTUP_LITE).ok().ok()?;
        Some(Kit {
            attributes: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(get(plat, s!("MFCreateAttributes"))?),
            kind: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(get(plat, s!("MFCreateMediaType"))?),
            manager: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(get(plat, s!("MFCreateDXGIDeviceManager"))?),
            file: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(get(plat, s!("MFCreateFile"))?),
            reader: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(get(read, s!("MFCreateSourceReaderFromByteStream"))?),
        })
    })
    .as_ref()
}

/// Почему не вышло, по коду Windows.
pub fn why(e: &windows::core::Error) -> Why {
    const ACCESS: HRESULT = HRESULT(0x8007_0005u32 as i32);
    let c = e.code();
    if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_NOT_READY, ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_INVALID_DRIVE, ERROR_NETWORK_UNREACHABLE].iter().any(|w| w.to_hresult() == c) || c == ACCESS {
        Why::Gone
    } else if [MF_E_TOPO_CODEC_NOT_FOUND, MF_E_INVALIDMEDIATYPE, MF_E_UNSUPPORTED_BYTESTREAM_TYPE, WINCODEC_ERR_COMPONENTNOTFOUND, REGDB_E_CLASSNOTREG].contains(&c) {
        Why::Codec
    } else {
        Why::Bad
    }
}

/// Свои листы: рисует поток с роликом, а показывает поток обоев.
struct Press {
    d3: ID3D11Device,
    dc: ID3D11DeviceContext,
    sheets: Vec<(ID3D11Texture2D, IDXGIKeyedMutex)>,
    size: (u32, u32),
    say: SyncSender<Word>,
    free: Receiver<usize>,
}

/// Обои ушли, ролик больше никому не нужен.
struct Over;

impl Press {
    fn new(card: &Same, say: SyncSender<Word>, free: Receiver<usize>) -> Result<Press> {
        unsafe {
            let make = |how| {
                let (mut d3, mut dc) = (None, None);
                D3D11CreateDevice(&card.0, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), how, None, D3D11_SDK_VERSION, Some(&mut d3), None, Some(&mut dc))?;
                Ok::<_, windows::core::Error>((d3.ok_or(E_FAIL)?, dc.ok_or(E_FAIL)?))
            };
            // без видеокарты разбирать видео нечем, но GIF и так покажем
            let (d3, dc) = make(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT).or_else(|_| make(D3D11_CREATE_DEVICE_BGRA_SUPPORT))?;
            // разбором занимаются и потоки самой Windows
            let _ = d3.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            Ok(Press { d3, dc, sheets: Vec::new(), size: (0, 0), say, free })
        }
    }

    /// Готовит листы и рассказывает о них.
    fn open(&mut self, facts: Facts) -> Result<()> {
        let mut all = [0; SHEETS];
        for h in &mut all {
            unsafe {
                let how = D3D11_TEXTURE2D_DESC {
                    Width: facts.size.0, Height: facts.size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, CPUAccessFlags: 0, MiscFlags: D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32,
                };
                let mut t = None;
                self.d3.CreateTexture2D(&how, None, Some(&mut t))?;
                let t = t.ok_or(E_FAIL)?;
                *h = t.cast::<IDXGIResource>()?.GetSharedHandle()?.0 as isize;
                let lock = t.cast()?;
                self.sheets.push((t, lock));
            }
        }
        self.size = facts.size;
        let _ = self.say.send(Word::Open(facts, all));
        Ok(())
    }

    /// Ждёт свободный лист, кладёт в него кадр и отдаёт показывать.
    fn put(&self, at: f64, spot: f64, f: impl FnOnce(&ID3D11DeviceContext, &ID3D11Texture2D) -> Result<()>) -> Result<std::result::Result<(), Over>> {
        let Ok(n) = self.free.recv() else { return Ok(Err(Over)) };
        let (t, lock) = &self.sheets[n];
        unsafe {
            lock.AcquireSync(0, 2000)?;
            let done = f(&self.dc, t);
            lock.ReleaseSync(0)?;
            done?;
        }
        Ok(self.say.send(Word::Frame(Frame { n, at, spot })).map_err(|_| Over))
    }
}

/// Пара чисел, упакованная в одно.
fn pair(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

/// Крутит видео по кругу, пока обоям оно нужно. `from`: с какой секунды начать.
pub fn film(card: &Same, want: &Want, from: f64, say: SyncSender<Word>, free: Receiver<usize>) -> Result<()> {
    const PICS: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let mf = kit().ok_or(MF_E_TOPO_CODEC_NOT_FOUND)?;
    unsafe {
        // сначала файл: пропавший ищем раз за разом, и будить ради него видеокарту незачем
        let mut file = None;
        (mf.file)(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE, PCWSTR(HSTRING::from(want.file.as_str()).as_ptr()), &mut file).ok()?;
        let file = file.ok_or(E_FAIL)?;
        let mut press = Press::new(card, say, free)?;
        let (mut token, mut manager) = (0, None);
        (mf.manager)(&mut token, &mut manager).ok()?;
        let manager = manager.ok_or(E_FAIL)?;
        let hard = manager.ResetDevice(&press.d3, token).is_ok() && press.d3.cast::<ID3D11VideoDevice>().is_ok();
        #[cfg(test)]
        let hard = hard && !tests::SOFT.load(std::sync::atomic::Ordering::Relaxed);
        let open = |hard: bool| -> Result<IMFSourceReader> {
            let mut how = None;
            (mf.attributes)(&mut how, 4).ok()?;
            let how = how.ok_or(E_FAIL)?;
            how.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            if hard {
                how.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
            }
            file.SetCurrentPosition(0)?;
            let mut r = None;
            (mf.reader)(file.as_raw(), how.as_raw(), &mut r).ok()?;
            let r = r.ok_or(E_FAIL)?;
            r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            r.SetStreamSelection(PICS, true)?;
            Ok(r)
        };
        // размер кадра. Снятое телефоном боком Windows поворачивает сама, нам остаётся поменять стороны местами
        let look = |r: &IMFSourceReader| -> Result<Facts> {
            let own = r.GetNativeMediaType(PICS, 0)?;
            let (w, h) = pair(own.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let (a, b) = own.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).map_or((1, 1), pair);
            let (n, d) = own.GetUINT64(&MF_MT_FRAME_RATE).map_or((30, 1), pair);
            // точки бывают не квадратными: старые записи с телевизора
            let wide = (if a > 0 && b > 0 { w as f64 * a as f64 / b as f64 } else { w as f64 }).round() as u32;
            let size = if own.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) / 90 % 2 == 1 { (h, wide) } else { (wide, h) };
            let rate = if d > 0 && n > 0 { (n as f64 / d as f64).clamp(1.0, 240.0) } else { 30.0 };
            Ok(Facts { size: fitted(size, &want.screens, want.whole, false), each: 1.0 / rate, hard: false })
        };
        let aim = |r: &IMFSourceReader, size: (u32, u32)| -> Result<()> {
            let mut to = None;
            (mf.kind)(&mut to).ok()?;
            let to = to.ok_or(E_FAIL)?;
            to.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            to.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_ARGB32)?;
            to.SetUINT64(&MF_MT_FRAME_SIZE, (size.0 as u64) << 32 | size.1 as u64)?;
            to.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
            to.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            r.SetCurrentMediaType(PICS, None, &to)
        };
        let start = |hard: bool| -> Result<(IMFSourceReader, Facts)> {
            let r = open(hard)?;
            let mut facts = look(&r)?;
            aim(&r, facts.size)?;
            facts.hard = hard;
            Ok((r, facts))
        };
        // видеокарта такое не умеет: разберёт процессор
        let (r, facts) = if hard { start(true).or_else(|e| start(false).map_err(|_| e))? } else { start(false)? };
        let goto = |s: f64| r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((s * 1e7) as i64));
        if from > 0.0 {
            let _ = goto(from);
        }
        let (mut skip, mut last, mut base, mut got) = (from, -facts.each, None::<f64>, false);
        loop {
            let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
            r.ReadSample(PICS, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(E_FAIL.into());
            }
            if let Some(sample) = sample {
                let spot = ts as f64 / 1e7;
                // после перемотки первым приходит опорный кадр, он бывает заметно раньше
                if spot + facts.each * 0.5 >= skip {
                    skip = 0.0;
                    if press.sheets.is_empty() {
                        press.open(facts)?;
                    }
                    let at = spot + *base.get_or_insert(last + facts.each - spot);
                    if press.put(at, spot, |dc, to| copy(&sample, dc, to, facts.size))?.is_err() {
                        return Ok(());
                    }
                    (last, got) = (at, true);
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if !got && skip <= 0.0 {
                    return Err(E_FAIL.into());
                }
                // круг кончился, начинаем новый
                (base, got, skip) = (None, false, 0.0);
                goto(0.0)?;
            }
        }
    }
}

unsafe fn copy(sample: &IMFSample, dc: &ID3D11DeviceContext, to: &ID3D11Texture2D, size: (u32, u32)) -> Result<()> {
    let part = D3D11_BOX { left: 0, top: 0, front: 0, right: size.0, bottom: size.1, back: 1 };
    let own = sample.GetBufferByIndex(0)?;
    if let Ok(own) = own.cast::<IMFDXGIBuffer>() {
        let mut t: Option<ID3D11Texture2D> = None;
        own.GetResource(&ID3D11Texture2D::IID, &mut t as *mut _ as _)?;
        dc.CopySubresourceRegion(to, 0, 0, 0, 0, &t.ok_or(E_FAIL)?, own.GetSubresourceIndex()?, Some(&part));
        return Ok(());
    }
    let own: IMF2DBuffer = sample.ConvertToContiguousBuffer()?.cast()?;
    let (mut from, mut pitch) = (std::ptr::null_mut(), 0);
    own.Lock2D(&mut from, &mut pitch)?;
    // строки могут идти снизу вверх
    if pitch > 0 {
        dc.UpdateSubresource(to, 0, Some(&part), from as _, pitch as u32, 0);
    } else {
        let line = size.0 as usize * 4;
        let px: Vec<u8> = (0..size.1 as isize).flat_map(|y| std::slice::from_raw_parts(from.offset(y * pitch as isize), line)).copied().collect();
        dc.UpdateSubresource(to, 0, Some(&part), px.as_ptr() as _, line as u32, 0);
    }
    own.Unlock2D()
}

// ---------- GIF ----------

/// Крутит GIF. Каждый его кадр меняет только часть картинки, поэтому собираем её сами.
pub fn gif(card: &Same, make: &IWICImagingFactory, film: &IWICBitmapDecoder, from: f64, say: SyncSender<Word>, free: Receiver<usize>) -> Result<()> {
    unsafe {
        let all = film.GetFrameCount()?;
        let head = film.GetMetadataQueryReader()?;
        let (w, h) = (number(&head, w!("/logscrdesc/Width")).unwrap_or(0) as usize, number(&head, w!("/logscrdesc/Height")).unwrap_or(0) as usize);
        if w == 0 || h == 0 || w * h > 8192 * 8192 {
            return Err(E_FAIL.into());
        }
        let mut press = Press::new(card, say, free)?;
        press.open(Facts { size: (w as u32, h as u32), each: 0.1, hard: false })?;
        let mut desk = vec![0u8; w * h * 4];
        let (mut at, mut spot) = (-from, 0.0);
        for n in (0..all).cycle() {
            if n == 0 {
                desk.fill(0);
                spot = 0.0;
            }
            let one = film.GetFrame(n)?;
            let m = one.GetMetadataQueryReader()?;
            let get = |k| number(&m, k).unwrap_or(0) as usize;
            let (x, y, after) = (get(w!("/imgdesc/Left")), get(w!("/imgdesc/Top")), get(w!("/grctlext/Disposal")));
            // сотые доли секунды; нулевые браузеры показывают как десятую
            let long = match get(w!("/grctlext/Delay")) { 0 | 1 => 0.1, d => d as f64 / 100.0 };
            let same = make.CreateFormatConverter()?;
            same.Initialize(&one, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut a, mut b) = (0, 0);
            same.GetSize(&mut a, &mut b)?;
            let (a, b) = (a as usize, b as usize);
            let mut px = vec![0u8; a * b * 4];
            same.CopyPixels(std::ptr::null(), a as u32 * 4, &mut px)?;
            let was = (after == 3).then(|| desk.clone());
            let (wide, tall) = (a.min(w.saturating_sub(x)), b.min(h.saturating_sub(y)));
            for row in 0..tall {
                let to = &mut desk[((y + row) * w + x) * 4..][..wide * 4];
                for (to, from) in to.chunks_exact_mut(4).zip(px[row * a * 4..].chunks_exact(4)) {
                    if from[3] > 0 {
                        to.copy_from_slice(from);
                    }
                }
            }
            if at + long > 0.0 || spot + long >= from {
                let done = press.put(at.max(0.0), spot, |dc, to| {
                    dc.UpdateSubresource(to, 0, None, desk.as_ptr() as _, w as u32 * 4, 0);
                    Ok(())
                })?;
                if done.is_err() {
                    return Ok(());
                }
            }
            match (after, was) {
                (3, Some(was)) => desk = was,
                (2, _) => (0..tall).for_each(|row| desk[((y + row) * w + x) * 4..][..wide * 4].fill(0)),
                _ => {}
            }
            at += long;
            spot += long;
        }
        Ok(())
    }
}

unsafe fn number(m: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u32> {
    let mut v = PROPVARIANT::default();
    m.GetMetadataByName(name, &mut v).ok()?;
    u32::try_from(&v).ok().or_else(|| u16::try_from(&v).ok().map(u32::from)).or_else(|| {
        // один байт сама библиотека не переводит
        let raw = &v.Anonymous.Anonymous;
        (raw.vt.0 == 17).then(|| raw.Anonymous.bVal as u32)
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Разбирать видео процессором, даже если видеокарта умеет.
    pub static SOFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Снимает проверочное видео: вертикальная полоса едет вправо, слева вверху красный угол, справа внизу синий.
    /// `turn`: какой поворот записать в файл.
    pub fn shoot(path: &str, (w, h): (u32, u32), rate: u32, frames: u32, turn: u32) -> Result<()> {
        unsafe {
            kit().ok_or(E_FAIL)?;
            let file = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None)?;
            let kind = |sub: &GUID| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
                t.SetUINT64(&MF_MT_FRAME_RATE, (rate as u64) << 32 | 1)?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(t)
            };
            let out = kind(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, 8_000_000)?;
            if turn > 0 {
                out.SetUINT32(&MF_MT_VIDEO_ROTATION, turn)?;
            }
            let n = file.AddStream(&out)?;
            let own = kind(&MFVideoFormat_RGB32)?;
            own.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
            file.SetInputMediaType(n, &own, None)?;
            file.BeginWriting()?;
            for f in 0..frames {
                let buf = MFCreateMemoryBuffer(w * h * 4)?;
                let mut to = std::ptr::null_mut();
                buf.Lock(&mut to, None, None)?;
                let px = std::slice::from_raw_parts_mut(to, (w * h * 4) as usize);
                let bar = (w - w / 8) * f / frames.max(2);
                for (i, c) in px.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    c.copy_from_slice(&match () {
                        _ if x < w / 6 && y < h / 6 => [0, 0, 255, 0],
                        _ if x >= w - w / 6 && y >= h - h / 6 => [255, 0, 0, 0],
                        _ if x >= bar && x < bar + w / 8 => [255, 255, 255, 0],
                        _ => [90, 60 + (y * 80 / h) as u8, 30, 0],
                    });
                }
                buf.Unlock()?;
                buf.SetCurrentLength(w * h * 4)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&buf)?;
                s.SetSampleTime(f as i64 * 10_000_000 / rate as i64)?;
                s.SetSampleDuration(10_000_000 / rate as i64)?;
                file.WriteSample(n, &s)?;
            }
            file.Finalize()
        }
    }
}
