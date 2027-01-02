//! Рисование без веб-страницы: Direct2D рисует видеокартой, DirectWrite пишет, DirectComposition кладёт кадр
//! на прозрачное окно, под которым Windows показывает матовое стекло.
use crate::log;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows_numerics::{Matrix3x2, Vector2};

/// Прямоугольник в точках, не зависящих от масштаба экрана.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    /// Шире на `d` со всех сторон.
    pub fn grow(&self, d: f32) -> R {
        r(self.x - d, self.y - d, self.w + d * 2.0, self.h + d * 2.0)
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn mid(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn touches(&self, o: &R) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

/// Цвет как в CSS: 0xRRGGBBAA.
pub type C = u32;

pub fn color(c: C, k: f32) -> D2D1_COLOR_F {
    let f = |n: u32| (c >> n & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: f(24), g: f(16), b: f(8), a: f(0) * k }
}

/// Цвет между двумя.
pub fn mix(a: C, b: C, k: f32) -> C {
    (0..4).fold(0, |all, n| {
        let (x, y) = ((a >> (n * 8) & 255) as f32, (b >> (n * 8) & 255) as f32);
        all | ((x + (y - x) * k.clamp(0.0, 1.0)).round() as u32) << (n * 8)
    })
}

/// Пружина без колебаний: из любого места и с любой скоростью плавно приходит к цели.
#[derive(Clone, Copy, Default, Debug)]
pub struct Glide {
    pub x: f32,
    pub v: f32,
}

impl Glide {
    pub fn at(x: f32) -> Glide {
        Glide { x, v: 0.0 }
    }
    /// Шаг к `to` за `dt` секунд, `w`: быстрота. true, пока движется.
    pub fn go(&mut self, to: f32, dt: f32, w: f32) -> bool {
        let d = self.x - to;
        if d.abs() < 0.003 && self.v.abs() < 0.03 {
            *self = Glide::at(to);
            return false;
        }
        let (e, t) = ((-w * dt).exp(), (self.v + w * d) * dt);
        self.x = to + (d + t) * e;
        self.v = (self.v - w * t) * e;
        true
    }
}

/// Быстрый старт и мягкая остановка: та же кривая, что в остальном островке.
pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

/// Начертание текста.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct S {
    /// Размер в десятых долях точки.
    pub size: u16,
    pub weight: u16,
    pub align: Align,
    pub mono: bool,
    /// Цифры одной ширины.
    pub num: bool,
    /// Крупное начертание шрифта, как у часов островка.
    pub show: bool,
    /// Сколько строк: 1, больше или 0 (без ограничения).
    pub lines: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Mid,
    Right,
}

pub const TEXT: S = S { size: 130, weight: 500, align: Align::Left, mono: false, num: false, show: false, lines: 1 };

impl S {
    pub const fn size(self, size: u16) -> S {
        S { size, ..self }
    }
    pub const fn bold(self) -> S {
        S { weight: 600, ..self }
    }
    pub const fn mid(self) -> S {
        S { align: Align::Mid, ..self }
    }
    pub const fn right(self) -> S {
        S { align: Align::Right, ..self }
    }
    pub const fn num(self) -> S {
        S { num: true, ..self }
    }
    pub const fn show(self) -> S {
        S { show: true, ..self }
    }
}

/// Чем закрашен готовый рисунок: одним цветом или переходом сверху вниз.
pub enum Ink {
    Flat(C),
    Down(C, C),
}

/// Готовый рисунок, см. `stamp`.
pub struct Stamp {
    form: ID2D1GeometryRealization,
    brush: ID2D1Brush,
}

/// Надпись: что, как, ширина и высота в четвертях точки, выделенное.
type Said = (String, S, i32, i32, u32);

/// Картинка надписи, её место от угла надписи и в каком кадре её видели.
struct Sticker {
    art: ID2D1Bitmap1,
    at: R,
    used: u32,
}

/// Есть ли в надписи цветные знаки. Сердечко, галочку и ноту рисуем сами, они обычные.
fn vivid(t: &str) -> bool {
    !t.is_ascii() && t.chars().any(|c| matches!(c as u32, 0x1F000..=0x1FAFF | 0xFE0F | 0x231A..=0x23F3 | 0x2600..=0x27BF | 0x2B1B..=0x2B55) && !matches!(c, '♥' | '✓' | '♪'))
}

struct Words {
    layout: IDWriteTextLayout,
    used: u32,
}

pub(crate) mod present;

/// Всё, что нужно окну для рисования. Пропала видеокарта (обновление драйвера): создаётся заново.
pub struct Paint {
    pub scale: f32,
    /// Общая прозрачность того, что рисуется сейчас.
    pub alpha: f32,
    /// То, что рисуется сейчас, стоит на месте. В движении значок не прижимаем к точкам экрана: он дрожал бы.
    pub rest: bool,
    pub frame: u32,
    /// Сколько обновлений экрана держится один кадр.
    pub pace: u32,
    /// Экран уже ждёт кадр.
    free: std::cell::Cell<bool>,
    /// Сколько кадров ушло на экран без разрешения: он спал или был занят игрой и вовремя не ответил.
    owed: std::cell::Cell<u32>,
    /// Этот кадр как раз такой.
    rush: std::cell::Cell<bool>,
    /// Для журнала: чьё окно, сколько длится кадр экрана, когда начали рисовать и когда показали прошлый.
    name: &'static str,
    /// Что в этом окне открыто: видно, какая страница рисовалась в худшем кадре.
    pub place: &'static str,
    due: f32,
    from: Instant,
    last: Option<Instant>,
    /// Сколько ждали экрана с прошлого кадра, мс.
    stood: std::cell::Cell<f32>,
    /// Сколько занял прошлый кадр вместе с ожиданием экрана, мс.
    pub took: f32,
    /// Кадров никто не видит: в журнал плавности они не идут.
    pub hush: bool,
    present_stats: present::Tracker,
    /// Для проверок: столько мс экран «не отвечает» на следующий кадр.
    #[cfg(debug_assertions)]
    pub stuck: u64,
    size: (u32, u32),
    d2: ID2D1Factory1,
    pub dc: ID2D1DeviceContext1,
    /// Нет только в проверках: там рисуем в картинку, см. `off`.
    swap: Option<IDXGISwapChain2>,
    ready: HANDLE,
    _hold: Option<(IDCompositionDevice, IDCompositionTarget, IDCompositionVisual)>,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle1,
    write: IDWriteFactory,
    family: HSTRING,
    fluent: bool,
    formats: HashMap<S, IDWriteTextFormat>,
    words: HashMap<Said, Words>,
    lookup_text: String,
    shapes: HashMap<&'static str, ID2D1PathGeometry1>,
    folders: HashMap<u32, ID2D1Bitmap1>,
    /// Готовые тени: скругление, размытие и стороны в пикселях (0: сторона любая, середина растягивается).
    casts: HashMap<[u32; 4], ID2D1Bitmap1>,
    /// Почти неподвижные рисунки, см. `still`.
    stills: [Option<(u64, ID2D1Bitmap1)>; 2],
    /// Рисунки, готовые навсегда, и в каком кадре их видели, см. `sketch`.
    sketches: HashMap<(&'static str, usize), (ID2D1Bitmap1, u32)>,
    /// Надписи со смайликами, готовые к движению, см. `sticker`.
    stickers: HashMap<(Said, C), Sticker>,
    /// Прозрачные листы размером с окно, см. `pane`.
    pane: Option<ID2D1Bitmap1>,
    /// Листы под размытие, см. `mist`.
    mists: [Option<ID2D1Bitmap1>; 6],
    /// Слабый компьютер: без размытия и мягких теней.
    pub plain: bool,
    /// Текст как на прежней странице островка: в готовом «Segoe UI Variable Text» нет начертания 500, и она брала 600,
    /// а мелкость букв там одна на все размеры.
    pub firm: bool,
    haze: Option<ID2D1Effect>,
    /// Кисти для `light` по цветам.
    lamps: HashMap<C, ID2D1RadialGradientBrush>,
    moved: Vec<Matrix3x2>,
    /// Рамки `clip`, которые сейчас обрезают рисунок, и сдвиг, при котором каждую поставили.
    clips: std::cell::RefCell<Vec<(R, Matrix3x2)>>,
    /// Холст для картинок, которые рисуются отдельно от кадра.
    aside: Option<ID2D1DeviceContext>,
    /// Для проверок: надписи, которые не поместились, и сколько им нужно места.
    #[cfg(test)]
    pub cut: std::collections::BTreeMap<String, (u32, u32)>,
    /// Хоть один кадр на этой видеокарте уже вышел.
    fine: bool,
    /// Свёрнут, см. `fold`.
    folded: bool,
    /// Последнее поле: видеокарту отпускаем после всего, что на ней нарисовано.
    card: Card,
}

/// Видеокарта, одна на все окна процесса: каждое подключение стоит десятков мегабайт, и назад драйвер их не отдаёт.
/// Общие у окон устройство и Direct2D, а холст и цепочка кадров у каждого свои. Без настоящей видеокарты рисует процессор,
/// прямо в потоке окна: делить тут нечего, а ждать друг друга окнам пришлось бы, поэтому подключение у каждого своё.
/// Драйвер просыпается дольше, чем открывается всё остальное окно: можно разбудить его заранее в другом потоке.
pub struct Card(Arc<Core>);

struct Core {
    d3: ID3D11Device,
    now: ID3D11DeviceContext,
    dxgi: IDXGIDevice1,
    d2: ID2D1Factory1,
    dev: ID2D1Device,
    lock: ID2D1Multithread,
    born: Instant,
    /// На ней не вышел и первый кадр: что-то с ней самой.
    bad: AtomicBool,
    /// Сколько окон на ней свёрнуто, см. `Paint::fold`.
    folded: AtomicU32,
}

// Direct2D сам пускает на устройство по одному, а прямые вызовы Direct3D и DXGI идут под его же замком, см. `Hold`
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

/// Общая видеокарта. Держим её, пока жив процесс: закрытое и открытое заново подключение памяти только прибавляет.
static ONE: Mutex<Option<Arc<Core>>> = Mutex::new(None);

/// Программа закрывается, окон больше нет: отпускаем видеокарту сами, не оставляя этого Windows.
pub fn close() {
    if let Ok(mut one) = ONE.lock() {
        *one = None;
    }
}

/// Столько окно не видно за игрой подряд, прежде чем свернётся: на миг свернули игру и вернулись, не в счёт.
pub const AWAY: Duration = Duration::from_secs(20);

/// Пока он жив, видеокартой пользуется только этот поток. Direct2D берёт тот же замок сам на каждый свой вызов,
/// а о прямых вызовах Direct3D и DXGI не знает. Ждать с ним экран или чужое окно нельзя: встали бы все наши окна.
pub struct Hold(ID2D1Multithread);

impl Drop for Hold {
    fn drop(&mut self) {
        unsafe { self.0.Leave() };
    }
}

struct Held(IDXGIAdapter3);

// описание видеокарты, а не устройство: ему всё равно, какой поток спрашивает
unsafe impl Send for Held {}

/// Последняя видеокарта, на которой мы рисовали.
static CARD: Mutex<Option<Held>> = Mutex::new(None);

/// Сколько видеопамяти занимает эта программа, МБ.
pub fn video() -> Option<u64> {
    let all = CARD.lock().ok()?;
    let mut m = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    unsafe { all.as_ref()?.0.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut m).ok()? };
    Some(m.CurrentUsage >> 20)
}

/// Годится ли видеокарта новому окну. Пропавшая нет. Ту, на которой не рисуется, меняем не чаще раза в десять секунд:
/// каждое подключение навсегда оставляет за собой память.
fn fit(alive: bool, bad: bool, age: Duration) -> bool {
    alive && !(bad && age > Duration::from_secs(10))
}

impl Card {
    /// Общая видеокарта. Если она пропала, будит новую кто-то один, остальные подождут его и возьмут готовую.
    pub fn wake() -> Result<Card> {
        let mut one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = one.as_ref().filter(|c| c.fit()) {
            return Ok(Card(c.clone()));
        }
        *one = None;
        let (new, hard) = Core::new()?;
        let new = Arc::new(new);
        if hard || cfg!(test) {
            *one = Some(new.clone());
        }
        Ok(Card(new))
    }

    /// Общая, если она есть. Рисует процессор: делить нечего, и нет её ни у кого.
    pub fn shared() -> Option<Card> {
        if ONE.lock().ok()?.is_none() {
            return None;
        }
        Card::wake().ok().filter(Card::common)
    }

    fn common(&self) -> bool {
        ONE.lock().is_ok_and(|one| one.as_ref().is_some_and(|c| Arc::ptr_eq(c, &self.0)))
    }

    /// Для тех, кто рисует сам, без Direct2D. Команды `ID3D11DeviceContext` и показ кадров только под `hold`.
    pub fn bare(&self) -> (ID3D11Device, ID3D11DeviceContext) {
        (self.0.d3.clone(), self.0.now.clone())
    }

    /// Она же для соседнего листа того же окна.
    fn twin(&self) -> Card {
        Card(self.0.clone())
    }

    /// Взять видеокарту себе, пока жив ответ.
    pub fn hold(&self) -> Hold {
        self.0.hold()
    }

    /// Нарисовать на ней не вышло ничего: следующему, кто попросит, дадим новую.
    pub fn spoil(&self) {
        self.0.bad.store(true, Ordering::Relaxed);
    }

    /// Сколько ещё окон на ней рисует, кроме нашего.
    fn near(&self) -> usize {
        Arc::strong_count(&self.0).saturating_sub(1 + self.common() as usize + self.0.folded.load(Ordering::Relaxed) as usize)
    }

    /// Рисовать пока нечего: отдать запасы Direct2D и драйвера. Есть соседи: запасы у нас общие, им они ещё нужны.
    pub fn trim(&self) {
        if self.near() == 0 {
            self.clean();
        }
    }

    fn clean(&self) {
        let _hold = self.hold();
        unsafe {
            let _ = self.0.dev.ClearResources(0);
            if let Ok(d) = self.0.dxgi.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    /// Композитор на той же видеокарте: листы с карточками он возит по экрану без перерисовки.
    pub fn stage(&self) -> Result<IDCompositionDevice> {
        unsafe { DCompositionCreateDevice(&self.0.dxgi) }
    }
}

/// Окно закрылось или уснуло. Direct3D откладывает расставание с картинками до ближайшей команды, а соседи могут молчать часами.
/// Рисовать больше некому: последний отдаёт и общие запасы.
impl Drop for Card {
    fn drop(&mut self) {
        if self.near() == 0 {
            return self.clean();
        }
        let _hold = self.hold();
        unsafe { self.0.now.Flush() };
    }
}

impl Core {
    /// Вместе с ответом: настоящая ли это видеокарта и можно ли её делить.
    fn new() -> Result<(Core, bool)> {
        unsafe {
            let (mut d3, mut now) = (None, None);
            // потоков своих драйвер не заводит: рисуем понемногу, и делить нечего
            let mut make = |kind| D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, None, D3D11_SDK_VERSION, Some(&mut d3), None, Some(&mut now));
            // без видеокарты (удалённый рабочий стол, виртуальная машина) рисует процессор
            let hard = make(D3D_DRIVER_TYPE_HARDWARE).is_ok();
            if !hard {
                make(D3D_DRIVER_TYPE_WARP)?;
            }
            let (d3, now): (ID3D11Device, ID3D11DeviceContext) = (d3.ok_or(E_FAIL)?, now.ok_or(E_FAIL)?);
            // композитор и показ кадров зовут её и сами, мимо замка Direct2D
            let safe = now.cast::<ID3D11Multithread>().map(|m| m.SetMultithreadProtected(true)).is_ok();
            let dxgi: IDXGIDevice1 = d3.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let adapter = dxgi.GetAdapter()?;
            // «базовый видеоадаптер» Windows называет себя видеокартой, а рисует тоже процессором
            let hard = hard && safe && adapter.cast::<IDXGIAdapter1>().and_then(|a| a.GetDesc1()).is_ok_and(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0);
            if let Ok(mut c) = CARD.lock() {
                *c = adapter.cast().ok().map(Held);
            }
            let d2: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let (dev, lock) = (d2.CreateDevice(&dxgi)?, d2.cast()?);
            Ok((Core { d3, now, dxgi, d2, dev, lock, born: Instant::now(), bad: AtomicBool::new(false), folded: AtomicU32::new(0) }, hard))
        }
    }

    fn hold(&self) -> Hold {
        unsafe { self.lock.Enter() };
        Hold(self.lock.clone())
    }

    fn fit(&self) -> bool {
        fit(unsafe { self.d3.GetDeviceRemovedReason() }.is_ok(), self.bad.load(Ordering::Relaxed), self.born.elapsed())
    }
}

const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

impl Paint {
    /// См. `Card::trim`.
    pub fn trim(&self) {
        self.card.trim();
    }

    /// Окно на общей видеокарте. Не вышло: дело, скорее всего, в ней.
    pub fn new(h: HWND, size: (u32, u32), scale: f32, card: Card) -> Result<Paint> {
        let same = card.twin();
        Paint::open(h, size, scale, card).inspect_err(|_| same.spoil())
    }

    fn open(h: HWND, size: (u32, u32), scale: f32, card: Card) -> Result<Paint> {
        let hold = card.hold();
        unsafe {
            let dxgi = &card.0.dxgi;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let size = (size.0.max(1), size.1.max(1));
            let want = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: FLAGS.0 as u32,
                ..Default::default()
            };
            let swap: IDXGISwapChain2 = factory.CreateSwapChainForComposition(dxgi, &want, None)?.cast()?;
            swap.SetMaximumFrameLatency(1)?;
            let screen = card.stage()?;
            let target = screen.CreateTargetForHwnd(h, true)?;
            let visual = screen.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            screen.Commit()?;
            drop(hold); // дальше шрифты: они просыпаются долго, а соседи рисуют
            Paint::ready(card, (h, size, scale), Some(swap), Some((screen, target, visual)))
        }
    }

    /// Без своего экрана: рисует на листе в памяти видеокарты, а готовое `lay` кладёт на чужие. Так у нескольких карточек одна кисть на всех.
    pub fn loose(size: (u32, u32), scale: f32, card: &Card) -> Result<Paint> {
        Paint::ready(card.twin(), (HWND::default(), (size.0.max(1), size.1.max(1)), scale), None, None)
    }

    /// Левый верхний угол своего листа, `size` пикселей, на лист `to` начиная с `at`.
    pub fn lay(&self, to: &IDXGISurface, at: (i32, i32), size: (u32, u32)) -> Result<()> {
        unsafe {
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
            let to = self.dc.CreateBitmapFromDxgiSurface(to, Some(&how))?;
            let from: ID2D1Bitmap1 = self.dc.GetTarget()?.cast()?;
            to.CopyFromBitmap(Some(&D2D_POINT_2U { x: at.0.max(0) as u32, y: at.1.max(0) as u32 }), &from, Some(&D2D_RECT_U { left: 0, top: 0, right: size.0, bottom: size.1 }))
        }
    }

    fn ready(card: Card, (h, size, scale): (HWND, (u32, u32), f32), swap: Option<IDXGISwapChain2>, hold: Option<(IDCompositionDevice, IDCompositionTarget, IDCompositionVisual)>) -> Result<Paint> {
        unsafe {
            let d2 = card.0.d2.clone();
            let dc: ID2D1DeviceContext1 = card.0.dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?.cast()?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&color(0, 1.0), None)?;
            let round = d2.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 4.0, ..Default::default() }, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // шрифт Windows 11 с плавной толщиной; в Windows 10 его нет
            let mut all = None;
            write.GetSystemFontCollection(&mut all, false)?;
            let (mut n, mut fluent) = (0, windows::core::BOOL(0));
            if let Some(all) = &all {
                all.FindFamilyName(w!("Segoe UI Variable Text"), &mut n, &mut fluent)?;
            }
            let fluent = fluent.as_bool();
            let ready = swap.as_ref().map_or(HANDLE::default(), |s| s.GetFrameLatencyWaitableObject());
            let mut me = Paint {
                scale, alpha: 1.0, rest: true, frame: 0, pace: 1, free: Default::default(), owed: Default::default(), rush: Default::default(), name: log::name(h), place: "", due: log::period(), from: Instant::now(), last: None, stood: Default::default(), took: 0.0, hush: false, present_stats: Default::default(), #[cfg(debug_assertions)] stuck: 0, size, d2, dc, swap, ready, _hold: hold, brush, round, write, fluent,
                family: if fluent { "Segoe UI Variable Text" } else { "Segoe UI" }.into(),
                formats: HashMap::new(), words: HashMap::new(), lookup_text: String::new(), shapes: HashMap::new(), folders: HashMap::new(), casts: HashMap::new(), stills: Default::default(), sketches: HashMap::new(), stickers: HashMap::new(), pane: None, mists: Default::default(), haze: None, plain: false, firm: false, lamps: HashMap::new(), moved: Vec::new(), clips: Default::default(), aside: None,
                #[cfg(test)]
                cut: Default::default(),
                fine: false, folded: false, card,
            };
            me.attach()?;
            Ok(me)
        }
    }

    fn attach(&mut self) -> Result<()> {
        let _hold = self.card.hold();
        unsafe {
            let dpi = self.scale * 96.0;
            let Some(swap) = &self.swap else { return self.canvas(dpi) };
            let back: IDXGISurface = swap.GetBuffer(0)?;
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: dpi, dpiY: dpi, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
            let b = self.dc.CreateBitmapFromDxgiSurface(&back, Some(&how))?;
            self.dc.SetTarget(&b);
            self.dc.SetDpi(dpi, dpi);
            Ok(())
        }
    }

    /// Вместо экрана картинка: проверкам не нужны ни окно, ни композитор.
    fn canvas(&self, dpi: f32) -> Result<()> {
        unsafe {
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: dpi, dpiY: dpi, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let b = self.dc.CreateBitmap(D2D_SIZE_U { width: self.size.0, height: self.size.1 }, None, 0, &how)?;
            self.dc.SetTarget(&b);
            self.dc.SetDpi(dpi, dpi);
            Ok(())
        }
    }

    /// Release full-surface transition buffers when the island shrinks.
    pub fn release_stage_buffers(&mut self) {
        (self.pane, self.mists, self.haze) = Default::default();
    }

    pub fn resize(&mut self, size: (u32, u32), scale: f32) -> Result<()> {
        let size = (size.0.max(1), size.1.max(1));
        if size == self.size && scale == self.scale {
            return Ok(());
        }
        if scale != self.scale {
            self.folders.clear();
            self.sketches.clear();
            self.stickers.clear();
        }
        self.count(false);
        (self.size, self.scale) = (size, scale);
        let _hold = self.card.hold();
        unsafe {
            self.dc.SetTarget(None);
            if let Some(s) = &self.swap {
                s.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, FLAGS)?;
            }
        }
        self.attach()
    }

    /// Окна не видно и ещё долго не будет: кадры, листы и готовые рисунки отдаём, а видеокарта, шрифты и мерки остаются.
    /// Разворачивает `resize`: это много быстрее, чем открыть окно заново. false: видеокарта пропала.
    pub fn fold(&mut self) -> bool {
        if self.folded {
            return true;
        }
        (self.pane, self.mists, self.haze, self.stills, self.aside) = Default::default();
        self.folders.clear();
        self.casts.clear();
        self.sketches.clear();
        self.stickers.clear();
        let done = self.resize((1, 1), self.scale).is_ok();
        if self.card.near() == 0 {
            self.card.clean();
        } else {
            let _hold = self.card.hold();
            unsafe { self.card.0.now.Flush() };
        }
        self.count(true);
        done
    }

    #[cfg(test)]
    pub fn folded(&self) -> bool {
        self.folded
    }

    fn count(&mut self, on: bool) {
        if std::mem::replace(&mut self.folded, on) != on {
            let all = &self.card.0.folded;
            if on { all.fetch_add(1, Ordering::Relaxed) } else { all.fetch_sub(1, Ordering::Relaxed) };
        }
    }

    /// Сдвигает всю картинку внутри окна, в пикселях и их долях: само окно при этом стоит.
    pub fn carry(&self, x: f32, y: f32) -> Result<()> {
        let Some((screen, _, visual)) = &self._hold else { return Ok(()) };
        unsafe {
            visual.SetOffsetX2(x)?;
            visual.SetOffsetY2(y)?;
            screen.Commit()
        }
    }

    /// Ждёт, пока экран будет готов принять следующий кадр. На каждый кадр ровно одно ожидание. Экран спит или занят
    /// игрой и не отвечает: показываем без него. Но обычный показ оставил бы такой кадр в очереди навсегда, и всё, что
    /// мы рисуем, отставало бы от курсора: монитор поспал семь минут, набралось сорок кадров. Поэтому он вытесняет
    /// прежние (`rush`), а когда экран снова отвечает, лишние разрешения забираем.
    pub fn wait(&self) {
        if self.free.replace(true) {
            return;
        }
        let from = Instant::now();
        let ready = |ms| unsafe { WaitForSingleObject(self.ready, ms) };
        match ready(60) {
            WAIT_OBJECT_0 => {
                // разрешение всегда одно, и мы его уже взяли: остальные от лишних кадров
                let mut more = self.owed.take();
                while ready(if more > 0 { 20 } else { 0 }) == WAIT_OBJECT_0 {
                    more = more.saturating_sub(1);
                }
            }
            WAIT_TIMEOUT => self.miss(),
            _ => {}
        }
        self.stood.set(self.stood.get() + from.elapsed().as_secs_f32() * 1000.0);
    }

    fn miss(&self) {
        self.owed.set(self.owed.get() + 1);
        self.rush.set(true);
        log::missed(self.name);
    }

    /// Разность счётчиков DXGI и признаки качества наблюдения. Это не глубина очереди.
    fn present_sample(&self) -> present::Sample {
        let Some(s) = self.swap.as_ref() else { return present::Sample::Unavailable };
        let mut done = DXGI_FRAME_STATISTICS::default();
        let _hold = self.card.hold();
        let counts = unsafe {
            s.GetFrameStatistics(&mut done).and_then(|_| s.GetLastPresentCount()).ok()
        }.map(|submitted| present::Counts {
            submitted, presented: done.PresentCount, refresh: done.PresentRefreshCount,
            sync_refresh: done.SyncRefreshCount, qpc: done.SyncQPCTime,
        });
        self.present_stats.observe(counts)
    }

    /// Двигаться больше нечему, поток засыпает. Следующий кадр будет началом нового движения: перерыв до него не рывок.
    pub fn doze(&mut self) {
        self.last = None;
    }

    /// Режим экрана сменился: обновляем бюджет кадра и начинаем отсчёт заново.
    pub fn refresh(&mut self, hz: u32) {
        if hz > 1 {
            self.due = 1000.0 / hz as f32;
            self.doze();
        }
    }

    pub fn begin(&mut self) {
        // экрана ещё не ждали: движение только началось, и прошлый кадр мог быть когда угодно
        if !self.free.get() {
            self.last = None;
        }
        self.wait();
        self.from = Instant::now();
        self.free.set(false);
        self.frame = self.frame.wrapping_add(1);
        self.alpha = 1.0;
        unsafe {
            self.dc.BeginDraw();
            self.dc.Clear(Some(&color(0, 1.0)));
        }
    }

    pub fn end(&mut self) -> Result<()> {
        // Only active, logged Dock frames. No new locks or GPU calls.
        let trace = self.name == log::DOCK && !self.hush && self.last.is_some();
        let mut present = None;
        let ours = Instant::now();
        let card;
        let end_draw;
        unsafe {
            let done = self.dc.EndDraw(None, None);
            #[cfg(debug_assertions)]
            { end_draw = Instant::now(); }
            #[cfg(debug_assertions)]
            std::thread::sleep(std::time::Duration::from_millis(std::mem::take(&mut self.stuck)));
            card = Instant::now();
            #[cfg(not(debug_assertions))]
            { end_draw = card; }
            // экрана уже дождались в `wait`, поэтому показ не ждёт ничего и соседей не держит
            let show = |s: &IDXGISwapChain2| {
                let lock_from = trace.then(Instant::now);
                let _hold = self.card.hold();
                let call_from = trace.then(Instant::now);
                let result = s.Present(if self.rush.take() { 0 } else { self.pace }, DXGI_PRESENT(0)).ok();
                if let (Some(a), Some(b)) = (lock_from, call_from) { present = Some([a, b, Instant::now()]); }
                result
            };
            done.and_then(|_| self.swap.as_ref().map_or(Ok(()), show)).inspect_err(|e| {
                log::note(format!("видеокарта пропала: {}, код {:08X}", self.name, e.code().0));
                if !self.fine {
                    self.card.spoil();
                }
            })?;
        }
        self.fine = true;
        log::DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = Instant::now();
        let ms = |t: Instant| (now - t).as_secs_f32() * 1000.0;
        let parts = [self.stood.take(), ms(self.from) - ms(ours), ms(ours) - ms(card), ms(card)];
        self.took = parts.iter().sum();
        // секунды без кадра это сон компьютера, а не рывок
        if let Some(gap) = self.last.map(ms).filter(|g| *g < 5000.0 && !self.hush) {
            let api = if gap > 50.0 { present.map(|p| log::FrameApi::from_instants(ours, end_draw, p)) } else { None };
            log::frame_with_api(self.name, self.place, gap, self.due * self.pace.max(1) as f32, ms(self.from), parts, api);
        }
        self.last = Some(now);
        if self.frame % 32 == 0 && !self.hush && self.swap.is_some() {
            log::dxgi(self.name, self.present_sample());
        }
        // надписи, которых давно нет на экране, больше не держим
        if self.frame % 256 == 0 || self.words.len() > 3000 {
            // кадры могут идти раз в секунду: тогда двухсот ждать долго
            let (now, keep) = (self.frame, if self.words.len() > 3000 { 2 } else { 200 });
            self.words.retain(|_, w| now.wrapping_sub(w.used) < keep);
            self.sketches.retain(|_, s| now.wrapping_sub(s.1) < 200);
            self.stickers.retain(|_, s| now.wrapping_sub(s.used) < 200);
        }
        Ok(())
    }

    pub fn ink(&self, c: C) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(c, self.alpha)) };
        &self.brush
    }

    // ---------- фигуры ----------

    pub fn fill(&self, a: R, round: f32, c: C) {
        if c & 255 == 0 || a.w <= 0.0 || a.h <= 0.0 {
            return;
        }
        let k = round.min(a.w / 2.0).min(a.h / 2.0);
        unsafe {
            if k <= 0.0 {
                self.dc.FillRectangle(&a.d2d(), self.ink(c));
            } else {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: k, radiusY: k }, self.ink(c));
            }
        }
    }

    pub fn oval(&self, a: R, c: C) {
        let (x, y) = a.mid();
        unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: a.w / 2.0, radiusY: a.h / 2.0 }, self.ink(c)) };
    }

    /// Рамка внутри прямоугольника.
    pub fn border(&self, a: R, round: f32, width: f32, c: C) {
        let a = a.grow(-width / 2.0);
        let k = (round - width / 2.0).max(0.0);
        unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: k, radiusY: k }, self.ink(c), width, None) };
    }

    /// Мягкая тень: несколько слоёв, каждый чуть шире прежнего.
    pub fn shadow(&self, a: R, round: f32, wide: f32, drop: f32, c: C) {
        let n = 12;
        let part = c & !255 | ((c & 255) as f32 * 0.17) as u32;
        for i in 0..n {
            let k = i as f32 / n as f32;
            self.fill(r(a.x, a.y + drop, a.w, a.h).grow(wide * k * k - 1.0), round + wide * k * k, part);
        }
    }

    /// Чёрная тень с настоящим размытием, как box-shadow: `a` уже сдвинут и сжат, `soft` это сигма, `k` непрозрачность.
    /// Размывается один раз, дальше берётся готовой: углы как есть, середина растягивается.
    pub fn cast(&mut self, a: R, round: f32, soft: f32, k: f32) {
        let px = |v: f32| (v * self.scale).round().max(0.0) as u32;
        let (far, corner) = (px(soft * 3.0), px(round + soft * 3.0));
        // короткая сторона целиком, без растягивания
        let side = |v: f32| if px(v) < corner * 2 + 2 { px(v).max(1) } else { 0 };
        let key = [px(round), px(soft), side(a.w), side(a.h)];
        if self.casts.len() > 48 {
            self.casts.clear();
        }
        if !self.casts.contains_key(&key) {
            let Ok(b) = self.blur(key, far, corner) else { return };
            self.casts.insert(key, b);
        }
        let Some(b) = self.casts.get(&key) else { return };
        let s = self.scale;
        let cuts = |from: f32, long: f32, own: u32| -> Vec<(f32, f32, f32, f32)> {
            let (far, q) = (far as f32, (far + corner) as f32);
            if own > 0 {
                return vec![(from - far / s, from + long + far / s, 0.0, own as f32 + far * 2.0)];
            }
            let (lo, hi) = (from - far / s, from + long + far / s);
            vec![(lo, lo + q / s, 0.0, q), (lo + q / s, hi - q / s, q, q + 2.0), (hi - q / s, hi, q + 2.0, q * 2.0 + 2.0)]
        };
        unsafe {
            // части стыкуются по целым пикселям, без швов
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            for (t, d, st, sd) in cuts(a.y, a.h, key[3]) {
                for (l, rt, sl, sr) in cuts(a.x, a.w, key[2]) {
                    self.dc.DrawBitmap(b, Some(&D2D_RECT_F { left: l, top: t, right: rt, bottom: d }), k * self.alpha, D2D1_INTERPOLATION_MODE_LINEAR, Some(&D2D_RECT_F { left: sl, top: st, right: sr, bottom: sd }), None);
                }
            }
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    fn blur(&self, [round, soft, w, h]: [u32; 4], far: u32, corner: u32) -> Result<ID2D1Bitmap1> {
        let long = |v: u32| if v > 0 { v } else { corner * 2 + 2 };
        let (w, h) = (long(w), long(h));
        unsafe {
            let dev = self.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let size = D2D_SIZE_U { width: w + far * 2, height: h + far * 2 };
            let (sharp, done) = (dev.CreateBitmap(size, None, 0, &how)?, dev.CreateBitmap(size, None, 0, &how)?);
            let a = r(far as f32, far as f32, w as f32, h as f32);
            dev.SetTarget(&sharp);
            dev.BeginDraw();
            dev.Clear(Some(&color(0, 1.0)));
            dev.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round as f32, radiusY: round as f32 }, &dev.CreateSolidColorBrush(&color(0xff, 1.0), None)?);
            dev.EndDraw(None, None)?;
            let effect = dev.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            effect.SetInput(0, &sharp, true);
            effect.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(soft as f32).to_le_bytes())?;
            dev.SetTarget(&done);
            dev.BeginDraw();
            dev.Clear(Some(&color(0, 1.0)));
            dev.DrawImage(&effect.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            dev.EndDraw(None, None)?;
            dev.SetTarget(None);
            Ok(done)
        }
    }

    /// Переход цвета сверху вниз.
    pub fn fade(&self, a: R, from: C, to: C, tall: f32) -> Result<()> {
        unsafe {
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(from, self.alpha) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(to, self.alpha) }];
            let stops = ID2D1RenderTarget::CreateGradientStopCollection(&self.dc, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let b = self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: a.y }, endPoint: Vector2 { X: 0.0, Y: a.y + tall } }, None, &stops)?;
            self.dc.FillRectangle(&a.d2d(), &b);
            Ok(())
        }
    }

    /// То же для прямоугольника с круглыми углами.
    pub fn rise(&self, a: R, round: f32, from: C, to: C) {
        unsafe {
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(from, self.alpha) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(to, self.alpha) }];
            let Ok(stops) = ID2D1RenderTarget::CreateGradientStopCollection(&self.dc, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let Ok(b) = self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: a.y }, endPoint: Vector2 { X: 0.0, Y: a.bottom() } }, None, &stops) else { return };
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &b);
        }
    }

    /// Стирает нарисованное внутри прямоугольника с круглыми углами.
    pub fn hole(&self, a: R, round: f32) {
        self.replace(a, round, 0, 1.0);
    }

    /// Кладёт цвет вместо того, что было, а не поверх: с `k` меньше единицы сквозь него видно, что под окном.
    pub fn replace(&self, a: R, round: f32, c: C, k: f32) {
        unsafe {
            self.brush.SetColor(&color(c, k));
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &self.brush);
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    pub fn clip(&self, a: R) {
        self.clips.borrow_mut().push((a, self.moved.last().copied().unwrap_or(Matrix3x2::identity())));
        unsafe { self.dc.PushAxisAlignedClip(&a.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn unclip(&self) {
        self.clips.borrow_mut().pop();
        unsafe { self.dc.PopAxisAlignedClip() };
    }

    /// Дальше рисуем сдвинутым на `by` и сжатым в `k` раз вокруг точки `at`.
    pub fn push(&mut self, at: (f32, f32), k: (f32, f32), by: (f32, f32)) {
        let was = self.moved.last().copied().unwrap_or(Matrix3x2::identity());
        let m = Matrix3x2 { M11: k.0, M12: 0.0, M21: 0.0, M22: k.1, M31: at.0 * (1.0 - k.0) + by.0, M32: at.1 * (1.0 - k.1) + by.1 } * was;
        self.moved.push(m);
        unsafe { self.dc.SetTransform(&m) };
    }

    /// Рисунок внутри `a`, который почти не меняется: рисуется на своей картинке, когда сменился `key`, а в кадр идёт готовым.
    /// Звать вне `clip`.
    pub fn still(&mut self, slot: usize, key: u64, a: R, f: impl FnOnce(&mut Paint)) {
        let s = self.scale;
        let px = D2D_SIZE_U { width: (a.w * s).ceil().max(1.0) as u32, height: (a.h * s).ceil().max(1.0) as u32 };
        if self.stills[slot].as_ref().is_none_or(|b| b.0 != key) {
            unsafe {
                let old = self.stills[slot].take().map(|b| b.1).filter(|b| b.GetPixelSize() == px);
                let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: s * 96.0, dpiY: s * 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
                let Some(b) = old.or_else(|| self.dc.CreateBitmap(px, None, 0, &how).ok()) else { return };
                let Ok(was) = self.dc.GetTarget() else { return };
                let alpha = std::mem::replace(&mut self.alpha, 1.0);
                let m = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: -a.x, M32: -a.y };
                self.moved.push(m);
                self.dc.SetTarget(&b);
                self.dc.SetTransform(&m);
                self.dc.Clear(Some(&color(0, 1.0)));
                f(self);
                self.dc.SetTarget(&was);
                self.pop();
                self.alpha = alpha;
                self.stills[slot] = Some((key, b));
            }
        }
        if let Some((_, b)) = &self.stills[slot] {
            let to = r(a.x, a.y, px.width as f32 / s, px.height as f32 / s);
            unsafe { self.dc.DrawBitmap(b, Some(&to.d2d()), self.alpha, D2D1_INTERPOLATION_MODE_LINEAR, None, None) };
        }
    }

    /// Рисунок размером `w` на `h`, который не меняется: рисуется один раз на своей картинке, вдвое плотнее экрана,
    /// и дальше берётся готовым. Кладут его `crop`: чуть увеличенный, он остаётся резким.
    pub fn sketch(&mut self, key: (&'static str, usize), (w, h): (f32, f32), f: impl FnOnce(&mut Paint)) -> Option<ID2D1Bitmap1> {
        let now = self.frame;
        if let Some(s) = self.sketches.get_mut(&key) {
            s.1 = now;
            return Some(s.0.clone());
        }
        let px = |v: f32| (v * self.scale * 2.0).ceil().max(1.0) as u32;
        let b = self.sheet(None, D2D_SIZE_U { width: px(w), height: px(h) })?;
        unsafe {
            let was = self.dc.GetTarget().ok()?;
            let alpha = std::mem::replace(&mut self.alpha, 1.0);
            // рамки кадра обрезали бы и этот лист
            let clips = self.clips.take();
            clips.iter().for_each(|_| self.dc.PopAxisAlignedClip());
            let m = Matrix3x2 { M11: 2.0, M12: 0.0, M21: 0.0, M22: 2.0, M31: 0.0, M32: 0.0 };
            self.moved.push(m);
            self.dc.SetTarget(&b);
            self.dc.SetTransform(&m);
            self.dc.Clear(Some(&color(0, 1.0)));
            f(self);
            self.dc.SetTarget(&was);
            for (a, m) in &clips {
                self.dc.SetTransform(m);
                self.dc.PushAxisAlignedClip(&a.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            self.clips.replace(clips);
            self.pop();
            self.alpha = alpha;
        }
        self.sketches.insert(key, (b.clone(), now));
        Some(b)
    }

    /// Рисунок уже готов: `sketch` отдаст его сразу.
    pub fn sketched(&self, key: (&'static str, usize)) -> bool {
        self.sketches.contains_key(&key)
    }

    /// Рисунок из `sketch` на своём месте `a`, увеличенный в `k` раз от середины. Что вышло за круглые углы, обрезано.
    pub fn crop(&self, b: &ID2D1Bitmap1, a: R, round: f32, k: f32) {
        unsafe {
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
            let Ok(brush) = self.dc.CreateBitmapBrush(b, Some(&how), None) else { return };
            let brush: ID2D1BitmapBrush1 = brush;
            let (x, y) = a.mid();
            brush.SetOpacity(self.alpha);
            brush.SetTransform(&Matrix3x2 { M11: k / 2.0, M12: 0.0, M21: 0.0, M22: k / 2.0, M31: x - a.w * k / 2.0, M32: y - a.h * k / 2.0 });
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &brush);
        }
    }

    /// Любая картинка на всю рамку: лишнее срезано, `k` увеличивает её от середины.
    pub fn photo(&self, b: &ID2D1Bitmap1, a: R, round: f32, k: f32) {
        unsafe {
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let Ok(brush) = self.dc.CreateBitmapBrush(b, Some(&how), None) else { return };
            let brush: ID2D1BitmapBrush1 = brush;
            let (own, (x, y)) = (b.GetSize(), a.mid());
            let k = (a.w / own.width).max(a.h / own.height) * k;
            brush.SetOpacity(self.alpha);
            brush.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x - own.width * k / 2.0, M32: y - own.height * k / 2.0 });
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &brush);
        }
    }

    /// Кладёт цвет под всё, что уже нарисовано. Нужно только снимкам: Windows отдаёт их без прозрачности.
    #[cfg(debug_assertions)]
    pub fn under(&self, c: C) {
        unsafe {
            let Ok(e) = self.dc.CreateEffect(&CLSID_D2D1Flood) else { return };
            let k = color(c, 1.0);
            let all: Vec<u8> = [k.r, k.g, k.b, k.a].iter().flat_map(|v| v.to_ne_bytes()).collect();
            let _ = e.SetValue(D2D1_FLOOD_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &all);
            if let Ok(out) = e.GetOutput() {
                self.dc.DrawImage(&out, None, None, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_COMPOSITE_MODE_DESTINATION_OVER);
            }
        }
    }

    /// Прозрачный лист размером `px`: прежний, если подходит.
    fn sheet(&self, old: Option<ID2D1Bitmap1>, px: D2D_SIZE_U) -> Option<ID2D1Bitmap1> {
        let dpi = self.scale * 96.0;
        let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: dpi, dpiY: dpi, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
        let fits = |b: &ID2D1Bitmap1| unsafe {
            let (mut x, mut y) = (0.0, 0.0);
            b.GetDpi(&mut x, &mut y);
            b.GetPixelSize() == px && x == dpi
        };
        old.filter(fits).or_else(|| unsafe { self.dc.CreateBitmap(px, None, 0, &how).ok() })
    }

    /// Рисует `f` на отдельном листе и кладёт в кадр обрезанным по прямоугольнику с круглыми углами. Звать вне `clip`.
    pub fn within(&mut self, a: R, round: f32, f: impl FnOnce(&mut Paint)) {
        unsafe {
            let px = D2D_SIZE_U { width: self.size.0, height: self.size.1 };
            let Some(b) = self.sheet(self.pane.clone(), px) else { return };
            let Ok(was) = self.dc.GetTarget() else { return };
            self.dc.SetTarget(&b);
            self.dc.Clear(Some(&color(0, 1.0)));
            f(self);
            self.dc.SetTarget(&was);
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
            if let Ok(brush) = self.dc.CreateBitmapBrush(&b, Some(&how), None) {
                let brush: ID2D1BitmapBrush1 = brush;
                // лист уже нарисован со сдвигом и сжатием, второй раз их не применяем
                brush.SetTransform(&back(self.moved.last().copied().unwrap_or(Matrix3x2::identity())));
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &brush);
            }
            self.pane = Some(b);
        }
    }

    /// То, что `f` рисует внутри `a`, размытым на `soft` точек, как filter: blur. Звать вне `clip`.
    pub fn mist(&mut self, slot: usize, a: R, soft: f32, f: impl FnOnce(&mut Paint)) {
        if soft < 0.08 || self.plain {
            return f(self);
        }
        unsafe {
            let px = D2D_SIZE_U { width: (a.w * self.scale).ceil().max(1.0) as u32, height: (a.h * self.scale).ceil().max(1.0) as u32 };
            let old = self.mists[slot].take();
            let Some(b) = self.sheet(old, px) else { return };
            let Ok(was) = self.dc.GetTarget() else { return };
            let m = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: -a.x, M32: -a.y };
            self.moved.push(m);
            self.dc.SetTarget(&b);
            self.dc.SetTransform(&m);
            self.dc.Clear(Some(&color(0, 1.0)));
            f(self);
            self.dc.SetTarget(&was);
            self.pop();
            if self.haze.is_none() {
                self.haze = self.dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
            }
            if let Some(e) = &self.haze {
                e.SetInput(0, &b, true);
                let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &soft.to_ne_bytes());
                if let Ok(out) = e.GetOutput() {
                    self.dc.DrawImage(&out, Some(&Vector2 { X: a.x, Y: a.y }), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                }
                e.SetInput(0, None, true);
            }
            self.mists[slot] = Some(b);
        }
    }

    /// Мягкое пятно света на прямоугольнике с круглыми углами: в середине цвет `c`, на расстоянии `far` по ширине и высоте сходит на нет.
    pub fn light(&mut self, a: R, round: f32, (x, y): (f32, f32), far: (f32, f32), c: C) {
        unsafe {
            if !self.lamps.contains_key(&c) {
                if self.lamps.len() > 12 {
                    self.lamps.clear();
                }
                let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(c, 1.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(c & !255, 0.0) }];
                let Ok(stops) = ID2D1RenderTarget::CreateGradientStopCollection(&self.dc, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
                let Ok(b) = self.dc.CreateRadialGradientBrush(&Default::default(), None, &stops) else { return };
                self.lamps.insert(c, b);
            }
            let b = &self.lamps[&c];
            b.SetCenter(Vector2 { X: x, Y: y });
            b.SetRadiusX(far.0);
            b.SetRadiusY(far.1);
            b.SetOpacity(self.alpha);
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, b);
        }
    }

    /// Полоса света поперёк направления `(x, y)`: `at` от 0 до 1 проводит её через весь прямоугольник с круглыми углами.
    pub fn glint(&self, a: R, round: f32, (x, y): (f32, f32), at: f32, wide: f32, c: C) {
        let far = a.w * x + a.h * y;
        let from = a.x * x + a.y * y - wide + (far + wide) * at;
        let spot = |s: f32| Vector2 { X: x * s, Y: y * s };
        let stop = |position: f32, k: f32| D2D1_GRADIENT_STOP { position, color: color(c, self.alpha * k) };
        unsafe {
            let Ok(stops) = ID2D1RenderTarget::CreateGradientStopCollection(&self.dc, &[stop(0.0, 0.0), stop(0.5, 1.0), stop(1.0, 0.0)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let Ok(b) = self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: spot(from), endPoint: spot(from + wide) }, None, &stops) else { return };
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &b);
        }
    }

    /// Дуга кольца от верха по часовой стрелке, `part` от 0 до 1.
    pub fn arc(&self, (x, y): (f32, f32), far: f32, part: f32, c: C, bold: f32) {
        if part >= 0.999 {
            return unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: far, radiusY: far }, self.ink(c), bold, None) };
        }
        if part <= 0.0 {
            return;
        }
        unsafe {
            let Ok(g) = self.d2.CreatePathGeometry() else { return };
            let Ok(sink) = g.Open() else { return };
            let (s, k) = (part * std::f32::consts::TAU).sin_cos();
            sink.BeginFigure(Vector2 { X: x, Y: y - far }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: x + far * s, Y: y - far * k }, size: D2D_SIZE_F { width: far, height: far }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if part > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                self.dc.DrawGeometry(&g, self.ink(c), bold, &self.round);
            }
        }
    }

    // ---------- рисунки из путей ----------

    /// Путь, записанный как в SVG: команды M, L, C, Z.
    pub fn path(&self, d: &str) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.d2.CreatePathGeometry().ok()?;
            let sink = g.Open().ok()?;
            outline(d, &sink);
            sink.Close().ok()?;
            Some(g)
        }
    }

    pub fn solid(&self, g: &ID2D1PathGeometry1, c: C) {
        unsafe { self.dc.FillGeometry(g, self.ink(c), None) };
    }

    /// То же, но вместо того, что было, как `replace`.
    pub fn cover(&self, g: &ID2D1PathGeometry1, c: C) {
        unsafe {
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.dc.FillGeometry(g, self.ink(c), None);
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    pub fn stroke(&self, g: &ID2D1PathGeometry1, c: C, bold: f32) {
        unsafe { self.dc.DrawGeometry(g, self.ink(c), bold, None) };
    }

    /// Готовит путь к частому рисованию: на треугольники он разбирается один раз, а не в каждом кадре.
    /// `bold`: не заливка, а линия такой толщины. `big`: во сколько раз его потом самое большее увеличат.
    pub fn stamp(&self, g: &ID2D1PathGeometry1, bold: Option<f32>, ink: Ink, big: f32) -> Option<Stamp> {
        let fine = 0.25 / (self.scale * big).max(1.0);
        unsafe {
            let form = match bold {
                Some(w) => self.dc.CreateStrokedGeometryRealization(g, fine, w, &self.round),
                None => self.dc.CreateFilledGeometryRealization(g, fine),
            };
            let brush = match ink {
                Ink::Flat(c) => self.dc.CreateSolidColorBrush(&color(c, 1.0), None).ok()?.cast().ok()?,
                Ink::Down(from, to) => {
                    let a = g.GetBounds(None).ok()?;
                    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(from, 1.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(to, 1.0) }];
                    let stops = ID2D1RenderTarget::CreateGradientStopCollection(&self.dc, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
                    let how = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: a.top }, endPoint: Vector2 { X: 0.0, Y: a.bottom } };
                    self.dc.CreateLinearGradientBrush(&how, None, &stops).ok()?.cast().ok()?
                }
            };
            Some(Stamp { form: form.ok()?, brush })
        }
    }

    /// `c`: другой цвет вместо своего.
    pub fn press(&self, s: &Stamp, c: Option<C>) {
        unsafe {
            s.brush.SetOpacity(self.alpha);
            match c {
                Some(c) => self.dc.DrawGeometryRealization(&s.form, self.ink(c)),
                None => self.dc.DrawGeometryRealization(&s.form, &s.brush),
            }
        }
    }

    /// Дальше рисуем через любое преобразование: растяжение, наклон и сдвиг.
    pub fn bend(&mut self, m: [f32; 6]) {
        let was = self.moved.last().copied().unwrap_or(Matrix3x2::identity());
        let m = Matrix3x2 { M11: m[0], M12: m[1], M21: m[2], M22: m[3], M31: m[4], M32: m[5] } * was;
        self.moved.push(m);
        unsafe { self.dc.SetTransform(&m) };
    }

    /// Дальше рисуем повёрнутым на `deg` градусов вокруг точки `at`.
    pub fn spin(&mut self, at: (f32, f32), deg: f32) {
        let was = self.moved.last().copied().unwrap_or(Matrix3x2::identity());
        let (s, c) = deg.to_radians().sin_cos();
        let m = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: at.0 - at.0 * c + at.1 * s, M32: at.1 - at.0 * s - at.1 * c } * was;
        self.moved.push(m);
        unsafe { self.dc.SetTransform(&m) };
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), c: C, bold: f32) {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        unsafe { self.dc.DrawLine(v(from), v(to), self.ink(c), bold, &self.round) };
    }

    pub fn pop(&mut self) {
        self.moved.pop();
        let m = self.moved.last().copied().unwrap_or(Matrix3x2::identity());
        unsafe { self.dc.SetTransform(&m) };
    }

    // ---------- значки ----------

    /// Контурный значок: `shape` в клетке 24 на 24.
    pub fn icon(&mut self, shape: &'static str, a: R, c: C, bold: f32) {
        let Some(g) = self.shape(shape) else { return };
        let k = a.w / 24.0;
        self.push((0.0, 0.0), (k, k), (a.x, a.y));
        unsafe { self.dc.DrawGeometry(&g, self.ink(c), bold, &self.round) };
        self.pop();
    }

    /// Значок, прорисованный на долю `part` своей длины, как `pathLength` вместе со `stroke-dashoffset`: каждая линия идёт от своего начала.
    pub fn trace(&mut self, shape: &'static str, a: R, c: C, bold: f32, part: f32) {
        if part >= 1.0 {
            return self.icon(shape, a, c, bold);
        }
        let Some(g) = self.shape(shape).filter(|_| part > 0.0) else { return };
        let k = a.w / 24.0;
        unsafe {
            let Ok(long) = g.ComputeLength(None, 0.05) else { return };
            // одна черта и бесконечный пропуск; меряются они толщиной линии
            let how = D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 4.0, dashStyle: D2D1_DASH_STYLE_CUSTOM, ..Default::default() };
            let Ok(pen) = self.d2.CreateStrokeStyle(&how, Some(&[long * part / bold, 1e4])) else { return };
            self.push((0.0, 0.0), (k, k), (a.x, a.y));
            self.dc.DrawGeometry(&g, self.ink(c), bold, &pen);
            self.pop();
        }
    }

    /// Рисует `f` только внутри залитого контура `shape`, в его же точках.
    pub fn inside(&mut self, shape: &'static str, f: impl FnOnce(&mut Paint)) {
        let Some(g) = self.shape(shape).and_then(|g| g.cast::<ID2D1Geometry>().ok()) else { return };
        let all = D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 };
        let mut how = D2D1_LAYER_PARAMETERS1 { contentBounds: all, geometricMask: ManuallyDrop::new(Some(g)), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: 1.0, ..Default::default() };
        unsafe {
            self.dc.PushLayer(&how, None);
            ManuallyDrop::drop(&mut how.geometricMask);
            f(self);
            self.dc.PopLayer();
        }
    }

    /// Залитый рисунок из того же короткого языка, в своих точках.
    pub fn figure(&mut self, shape: &'static str, c: C) {
        if let Some(g) = self.shape(shape) {
            self.solid(&g, c);
        }
    }

    fn shape(&mut self, text: &'static str) -> Option<ID2D1PathGeometry1> {
        if let Some(g) = self.shapes.get(text) {
            return Some(g.clone());
        }
        let g = unsafe { self.d2.CreatePathGeometry().ok()? };
        unsafe {
            let sink = g.Open().ok()?;
            outline(text, &sink);
            sink.Close().ok()?;
        }
        self.shapes.insert(text, g.clone());
        Some(g)
    }

    /// Папка. Рисуется один раз для каждого размера и дальше берётся готовой.
    pub fn folder(&mut self, a: R, opacity: f32) {
        let px = ((a.w * self.scale / 8.0).ceil() as u32 * 8).clamp(16, 512);
        if !self.folders.contains_key(&px) {
            let made = self.bake(px);
            if let Ok(b) = made {
                self.folders.insert(px, b);
            }
        }
        if let Some(b) = self.folders.get(&px).cloned() {
            self.image(&b, a, 0.0, opacity);
        }
    }

    fn bake(&mut self, px: u32) -> Result<ID2D1Bitmap1> {
        let back = self.shape("M8 26c0-6 4-10 10-10h17c3 0 5.5 1.2 7.4 3.4l4.6 5.6H78c6 0 10 4 10 10v34H8z").ok_or(E_FAIL)?;
        let front = self.shape("M8 40c0-5 4-9 9-9h62c5 0 9 4 9 9v31c0 6-4 10-10 10H18c-6 0-10-4-10-10z").ok_or(E_FAIL)?;
        let edge = self.shape("M8.8 41c0-5 3.7-8.7 8.7-8.7h61c5 0 8.7 3.7 8.7 8.7").ok_or(E_FAIL)?;
        unsafe {
            // своя картинка рисуется отдельным холстом: основной сейчас занят кадром
            let dev = self.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let b = dev.CreateBitmap(D2D_SIZE_U { width: px, height: px }, None, 0, &how)?;
            let grad = |from: C, to: C, y0: f32, y1: f32| {
                let s = [D2D1_GRADIENT_STOP { position: 0.0, color: color(from, 1.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(to, 1.0) }];
                let s = ID2D1RenderTarget::CreateGradientStopCollection(&dev, &s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                dev.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: y0 }, endPoint: Vector2 { X: 0.0, Y: y1 } }, None, &s)
            };
            dev.SetTarget(&b);
            dev.BeginDraw();
            dev.Clear(Some(&color(0, 1.0)));
            let k = px as f32 / 96.0;
            dev.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
            // папка того же цвета, что и кнопки. Обычный голубой подобран вручную
            let acc = crate::tint::acc();
            let own = |usual: C, to: C, k: f32| if acc == crate::tint::ACCENTS[0] { usual } else { mix(acc, to, k) };
            dev.FillGeometry(&back, &grad(own(0x5b93e8ff, 0x000000ff, 0.16), own(0x4a7fd4ff, 0x000000ff, 0.26), 16.0, 69.0)?, None);
            dev.FillGeometry(&front, &grad(own(0x9cc6ffff, 0xffffffff, 0.3), own(0x6ea8ffff, acc, 0.0), 31.0, 81.0)?, None);
            dev.DrawGeometry(&edge, &dev.CreateSolidColorBrush(&color(0xffffff80, 1.0), None)?, 1.4, None);
            dev.EndDraw(None, None)?;
            dev.SetTarget(None);
            Ok(b)
        }
    }

    /// Кривая нагрузки с заливкой до низа, на своей картинке: рисуется раз в секунду, а двигается уже готовой.
    /// `was`: прежняя картинка, `lines`: высоты тонких линий сетки.
    pub fn curve(&mut self, was: Option<ID2D1Bitmap1>, size: (f32, f32), dots: &[(f32, f32)], c: C, bold: f32, lines: &[f32]) -> Result<ID2D1Bitmap1> {
        let v = |d: (f32, f32)| Vector2 { X: d.0, Y: d.1 };
        let px = D2D_SIZE_U { width: ((size.0 * self.scale).ceil() as u32).clamp(1, 8192), height: ((size.1 * self.scale).ceil() as u32).clamp(1, 4096) };
        unsafe {
            if self.aside.is_none() {
                self.aside = Some(self.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?);
            }
            let dev = self.aside.clone().ok_or(E_FAIL)?;
            let b = match was.filter(|b| b.GetPixelSize() == px) {
                Some(b) => b,
                None => dev.CreateBitmap(px, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() })?,
            };
            let shape = |area: bool| -> Result<ID2D1PathGeometry1> {
                let g = self.d2.CreatePathGeometry()?;
                let sink = g.Open()?;
                if let (Some(first), Some(last)) = (dots.first(), dots.last()) {
                    sink.BeginFigure(v(*first), if area { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                    for d in dots.windows(2) {
                        let m = (d[0].0 + d[1].0) / 2.0;
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v((m, d[0].1)), point2: v((m, d[1].1)), point3: v(d[1]) });
                    }
                    if area {
                        sink.AddLine(v((last.0, size.1)));
                        sink.AddLine(v((first.0, size.1)));
                    }
                    sink.EndFigure(if area { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                }
                sink.Close()?;
                Ok(g)
            };
            let (area, line) = (shape(true)?, shape(false)?);
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(c & !255 | 0x55, 1.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(c & !255 | 0x05, 1.0) }];
            let stops = ID2D1RenderTarget::CreateGradientStopCollection(&dev, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let top = dots.iter().map(|d| d.1).fold(size.1, f32::min);
            let fill = dev.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v((0.0, top.min(size.1 - 24.0))), endPoint: v((0.0, size.1)) }, None, &stops)?;
            dev.SetTarget(&b);
            dev.BeginDraw();
            dev.Clear(Some(&color(0, 1.0)));
            dev.SetTransform(&Matrix3x2 { M11: self.scale, M12: 0.0, M21: 0.0, M22: self.scale, M31: 0.0, M32: 0.0 });
            let ink = dev.CreateSolidColorBrush(&color(0xffffff0d, 1.0), None)?;
            for y in lines {
                dev.DrawLine(v((0.0, *y)), v((size.0, *y)), &ink, 1.0, None);
            }
            if dots.len() > 1 {
                dev.FillGeometry(&area, &fill, None);
                ink.SetColor(&color(c, 1.0));
                dev.DrawGeometry(&line, &ink, bold, &self.round);
            }
            let done = dev.EndDraw(None, None);
            dev.SetTarget(None);
            done.map(|_| b)
        }
    }

    /// Готовая картинка в рамке со скруглением; `by`: на сколько она сдвинута влево.
    pub fn peep(&self, b: &ID2D1Bitmap1, a: R, round: f32, by: f32, opacity: f32) {
        if a.h <= 0.0 || a.w <= 0.0 {
            return;
        }
        unsafe {
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
            let Ok(brush) = self.dc.CreateBitmapBrush(b, Some(&how), None) else { return };
            let brush: ID2D1BitmapBrush1 = brush;
            brush.SetOpacity(opacity * self.alpha);
            brush.SetTransform(&Matrix3x2 { M11: 1.0 / self.scale, M12: 0.0, M21: 0.0, M22: 1.0 / self.scale, M31: a.x - by, M32: a.y });
            let k = round.min(a.h / 2.0);
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: k, radiusY: k }, &brush);
        }
    }

    // ---------- картинки ----------

    /// Точки BGRA, уже умноженные на прозрачность.
    pub fn bitmap(&self, px: &[u8], w: u32, h: u32) -> Result<ID2D1Bitmap1> {
        let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &how) }
    }

    /// Ближайшая целая точка экрана.
    pub fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    /// Картинка посередине прямоугольника, точка в точку, какого бы размера он ни был. В движении едет вместе со всем вокруг.
    pub fn crisp(&self, b: &ID2D1Bitmap1, a: R) {
        let m = self.moved.last().copied().unwrap_or(Matrix3x2::identity());
        let (x, y) = a.mid();
        let own = unsafe { b.GetPixelSize() };
        let (w, h) = (own.width as f32 / self.scale, own.height as f32 / self.scale);
        // с увеличением точек всё равно не сохранить
        let plain = self.rest && m.M11 == 1.0 && m.M22 == 1.0;
        let (x, y) = if plain { (self.snap(x - w / 2.0 + m.M31) - m.M31, self.snap(y - h / 2.0 + m.M32) - m.M32) } else { (x - w / 2.0, y - h / 2.0) };
        unsafe { self.dc.DrawBitmap(b, Some(&r(x, y, w, h).d2d()), self.alpha, if plain { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_LINEAR }, None, None) };
    }

    pub fn image(&self, b: &ID2D1Bitmap1, a: R, round: f32, opacity: f32) {
        let k = opacity * self.alpha;
        if k <= 0.0 {
            return;
        }
        unsafe {
            let own = b.GetSize();
            // точка в точку без сглаживания: значки остаются резкими
            let same = (own.width - a.w * self.scale).abs() < 0.6 && (own.height - a.h * self.scale).abs() < 0.6;
            let how = if same { D2D1_INTERPOLATION_MODE_LINEAR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            if round <= 0.0 {
                let snap = |v: f32| (v * self.scale).round() / self.scale;
                let a = if same && self.moved.is_empty() { r(snap(a.x), snap(a.y), own.width / self.scale, own.height / self.scale) } else { a };
                self.dc.DrawBitmap(b, Some(&a.d2d()), k, how, None, None);
            } else if let Ok(brush) = self.dc.CreateBitmapBrush(b, Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: how }), None) {
                let brush: ID2D1BitmapBrush1 = brush;
                brush.SetOpacity(k);
                brush.SetTransform(&Matrix3x2 { M11: a.w / own.width, M12: 0.0, M21: 0.0, M22: a.h / own.height, M31: a.x, M32: a.y });
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a.d2d(), radiusX: round, radiusY: round }, &brush);
            }
        }
    }

    // ---------- текст ----------

    fn format(&mut self, s: S) -> Result<IDWriteTextFormat> {
        if let Some(f) = self.formats.get(&s) {
            return Ok(f.clone());
        }
        let size = s.size as f32 / 10.0;
        let weight = if self.firm && s.weight == 500 { 600 } else { s.weight };
        let fine = if s.show { 36.0 } else if self.firm { 10.5 } else { (size * 0.75).clamp(8.0, 36.0) };
        let f = unsafe {
            let axis = |tag: &[u8; 4], value| DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(*tag)), value };
            let new = match self.write.cast::<IDWriteFactory6>() {
                Ok(six) if self.fluent && !s.mono => six.CreateTextFormat(w!("Segoe UI Variable"), None, &[axis(b"wght", weight as f32), axis(b"opsz", fine)], size, w!("ru")).and_then(|f| f.cast::<IDWriteTextFormat>()),
                _ => Err(E_NOTIMPL.into()),
            };
            let f = match new {
                Ok(f) => f,
                Err(_) => {
                    let family = if s.mono { "Consolas".into() } else { self.family.clone() };
                    self.write.CreateTextFormat(PCWSTR(family.as_ptr()), None, DWRITE_FONT_WEIGHT(if s.mono { 400 } else { s.weight as i32 }), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ru"))?
                }
            };
            f.SetTextAlignment(match s.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Mid => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetWordWrapping(if s.lines == 1 { DWRITE_WORD_WRAPPING_NO_WRAP } else { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK })?;
            f.SetParagraphAlignment(if s.lines == 1 { DWRITE_PARAGRAPH_ALIGNMENT_CENTER } else { DWRITE_PARAGRAPH_ALIGNMENT_NEAR })?;
            if s.lines > 0 {
                let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &dots)?;
            }
            if s.mono {
                f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * 1.5, size * 1.15)?;
            }
            f
        };
        self.formats.insert(s, f.clone());
        Ok(f)
    }

    /// Готовая надпись; `mark`: первая и последняя буква выделенного цветом (упаковано).
    pub fn words(&mut self, t: &str, s: S, w: f32, h: f32, mark: u32) -> Option<IDWriteTextLayout> {
        // Повторный поиск не выделяет строку заново. При промахе ключ переходит в кеш.
        let mut text = std::mem::take(&mut self.lookup_text);
        text.push_str(t);
        let key = (text, s, (w * 4.0) as i32, (h * 4.0) as i32, mark);
        let now = self.frame;
        if let Some(l) = self.words.get_mut(&key) {
            if key.0.capacity() <= 256 {
                self.lookup_text = key.0;
                self.lookup_text.clear();
            }
            l.used = now;
            return Some(l.layout.clone());
        }
        let f = self.format(s).ok()?;
        let wide: Vec<u16> = t.encode_utf16().collect();
        let layout = unsafe {
            let mut l = self.write.CreateTextLayout(&wide, &f, w.max(0.0), h.max(0.0)).ok()?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
            // не помещается по высоте: оставляем столько строк, сколько видно, и ставим многоточие
            if s.lines > 1 {
                let mut lines = vec![DWRITE_LINE_METRICS::default(); 32];
                let mut n = 0;
                let _ = l.GetLineMetrics(Some(&mut lines), &mut n);
                if n > s.lines as u32 {
                    let end: usize = lines.iter().take(s.lines as usize).map(|m| m.length as usize).sum();
                    let mut cut = end.saturating_sub(2).max(1);
                    while cut > 1 && (0xDC00..0xE000).contains(&wide[cut]) {
                        cut -= 1;
                    }
                    let short: Vec<u16> = wide[..cut].iter().copied().chain("…".encode_utf16()).collect();
                    l = self.write.CreateTextLayout(&short, &f, w, h).ok()?;
                }
            }
            if s.num {
                let how = self.write.CreateTypography().ok()?;
                let _ = how.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 });
                let _ = l.SetTypography(&how, all);
            }
            if mark > 0 {
                if let Ok(b) = self.dc.CreateSolidColorBrush(&color(0x6ea8ffff, 1.0), None) {
                    let _ = l.SetDrawingEffect(&b, DWRITE_TEXT_RANGE { startPosition: mark >> 16, length: mark & 0xFFFF });
                }
            }
            l
        };
        self.words.insert(key, Words { layout: layout.clone(), used: now });
        Some(layout)
    }

    pub fn text(&mut self, t: &str, s: S, a: R, c: C) {
        self.marked(t, s, a, c, 0);
    }

    pub fn marked(&mut self, t: &str, s: S, a: R, c: C, mark: u32) {
        if t.is_empty() || a.w <= 0.0 {
            return;
        }
        let Some(l) = self.words(t, s, a.w, a.h, mark) else { return };
        #[cfg(test)]
        self.fits(t, s, a);
        // едущая вбок попадает между точками экрана, и это для Windows тоже новый вид знака
        let slides = self.moved.last().is_some_and(|m| (m.M31 * self.scale).fract().abs() > 0.001);
        if (slides || self.alpha < 1.0 || self.zoomed()) && vivid(t) && self.sticker(&l, (t.to_string(), s, (a.w * 4.0) as i32, (a.h * 4.0) as i32, mark), a, c).is_some() {
            return;
        }
        self.layout(&l, a.x, a.y, c);
    }

    /// Рисуем не в натуральную величину или под углом.
    fn zoomed(&self) -> bool {
        self.moved.last().is_some_and(|m| m.M11 != 1.0 || m.M22 != 1.0)
    }

    /// Надпись со смайликами, пока она едет, тает, растёт или вертится: готовая картинка вдвое плотнее экрана.
    /// Цветной знак Direct2D запоминает заново для каждого размера, поворота и сдвига и уже не отдаёт: одно летящее угощение занимало 5–10 МБ.
    fn sticker(&mut self, l: &IDWriteTextLayout, said: Said, a: R, c: C) -> Option<()> {
        let (now, key) = (self.frame, (said, c));
        if !self.stickers.contains_key(&key) {
            // цвет меняется плавно: каждый оттенок это своя картинка, отжившие не копим
            if self.stickers.len() > 60 {
                self.stickers.retain(|_, s| now.wrapping_sub(s.used) < 2);
            }
            let made = unsafe {
                let o = l.GetOverhangMetrics().ok()?;
                let k = self.scale * 2.0;
                let (x, y) = (-o.left - 1.0, -o.top - 1.0);
                let px = |v: f32| (v * k).ceil().clamp(1.0, 4096.0) as u32;
                let px = D2D_SIZE_U { width: px(a.w + o.right + 1.0 - x), height: px(a.h + o.bottom + 1.0 - y) };
                if self.aside.is_none() {
                    self.aside = Some(self.dc.GetDevice().ok()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok()?);
                }
                // свой холст: основной занят кадром, и обрезка на нём может быть любой
                let dev = self.aside.clone()?;
                let art = self.sheet(None, px)?;
                let ink = dev.CreateSolidColorBrush(&color(c, 1.0), None).ok()?;
                dev.SetTarget(&art);
                dev.BeginDraw();
                dev.SetDpi(96.0, 96.0);
                dev.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                dev.Clear(Some(&color(0, 1.0)));
                dev.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: -x * k, M32: -y * k });
                dev.DrawTextLayout(Vector2 { X: 0.0, Y: 0.0 }, l, &ink, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
                let done = dev.EndDraw(None, None);
                dev.SetTransform(&Matrix3x2::identity());
                dev.SetTarget(None);
                done.ok()?;
                Sticker { art, at: r(x, y, px.width as f32 / k, px.height as f32 / k), used: now }
            };
            self.stickers.insert(key.clone(), made);
        }
        let s = self.stickers.get_mut(&key)?;
        s.used = now;
        let (art, at) = (s.art.clone(), s.at);
        self.crop(&art, r(a.x + at.x, a.y + at.y, at.w, at.h), 0.0, 1.0);
        Some(())
    }

    pub fn layout(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: C) {
        // увеличенный текст растёт плавно, а не ступеньками по целым точкам
        let how = if self.zoomed() { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP } else { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT };
        unsafe { self.dc.DrawTextLayout(Vector2 { X: x, Y: y }, l, self.ink(c), how) };
    }

    /// Надпись, которая едет: `by` это сдвиг от места, где она стоит. Едет плавно, а не по целым точкам, и на месте не вздрагивает.
    pub fn drift(&mut self, t: &str, s: S, a: R, by: f32, c: C) {
        if by == 0.0 {
            return self.text(t, s, a, c);
        }
        let Some(l) = self.words(t, s, a.w, a.h, 0) else { return };
        unsafe {
            // места мало: Windows не скажет ничего и о первой строке
            let (mut m, mut line, mut n) = (DWRITE_TEXT_METRICS::default(), [DWRITE_LINE_METRICS::default(); 16], 0);
            let _ = l.GetMetrics(&mut m);
            let _ = l.GetLineMetrics(Some(&mut line), &mut n);
            // стоящую надпись Windows ставит нижней линией букв на целую точку: туда же и приезжаем
            let base = m.top + line[0].baseline;
            let y = self.snap(a.y + base) - base + by;
            self.dc.DrawTextLayout(Vector2 { X: a.x, Y: y }, &l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        }
    }

    /// Точная ширина, без округления: по ней стоят прокручивающиеся цифры.
    pub fn exact(&mut self, t: &str, s: S) -> f32 {
        let Some(l) = self.words(t, s, 10_000.0, 10_000.0, 0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { l.GetMetrics(&mut m) };
        m.widthIncludingTrailingWhitespace
    }

    /// Ширина и высота надписи.
    pub fn measure(&mut self, t: &str, s: S, w: f32) -> (f32, f32) {
        let Some(l) = self.words(t, s, w, 10_000.0, 0) else { return (0.0, 0.0) };
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { l.GetMetrics(&mut m) };
        (m.widthIncludingTrailingWhitespace.ceil(), m.height)
    }

    pub fn wide(&mut self, t: &str, s: S) -> f32 {
        self.measure(t, S { align: Align::Left, ..s }, 10_000.0).0
    }
}

/// Приговор снимкам на двух языках: чему не хватило места. None: рисовать здесь нечем.
#[cfg(test)]
pub fn judge(ru: Option<Vec<String>>, en: Option<Vec<String>>) {
    let (Some(mut cut), Some(en)) = (ru, en) else { return println!("Direct2D не ответил, снимков нет") };
    cut.extend(en);
    // мерить есть смысл только настоящим шрифтом Windows
    if !Paint::off((8.0, 8.0), 1.0).is_some_and(|p| p.native()) {
        return println!("шрифта Windows нет, не поместилось бы:\n{}", cut.join("\n"));
    }
    assert!(cut.is_empty(), "не поместилось:\n{}", cut.join("\n"));
}

/// Для проверок: рисуем в картинку, смотрим, что куда не поместилось, и при желании складываем кадры в папку.
#[cfg(test)]
impl Paint {
    /// Без окна и экрана. None: Direct2D на этой машине не ответил.
    pub fn off(size: (f32, f32), scale: f32) -> Option<Paint> {
        let px = ((size.0 * scale) as u32, (size.1 * scale) as u32);
        Paint::ready(Card::wake().ok()?, (HWND::default(), px, scale), None, None).ok()
    }

    /// Есть ли шрифт Windows: без него ширина надписей не та.
    pub fn native(&self) -> bool {
        let (mut all, mut n, mut has) = (None, 0, windows::core::BOOL(0));
        unsafe { self.write.GetSystemFontCollection(&mut all, false).and_then(|_| all.as_ref().map_or(Ok(()), |a| a.FindFamilyName(w!("Segoe UI"), &mut n, &mut has))) }.is_ok() && has.as_bool()
    }

    /// Запоминает надпись, которой не хватило места.
    fn fits(&mut self, t: &str, s: S, a: R) {
        let (need, have) = if s.lines == 1 { (self.exact(t, S { align: Align::Left, ..s }), a.w) } else { (self.measure(t, S { lines: 0, ..s }, a.w).1, if s.lines == 0 { a.h } else { self.measure("Ay", S { lines: 0, ..s }, a.w).1 * s.lines as f32 }) };
        if need > have + 0.05 {
            self.cut.insert(t.into(), (need.ceil() as u32, have as u32));
        }
    }

    /// Точки кадра BGRA, цвет в них уже умножен на прозрачность.
    pub fn dots(&self) -> Vec<[u8; 4]> {
        let (w, h) = self.size;
        unsafe {
            let how = D2D1_BITMAP_PROPERTIES1 { pixelFormat: BGRA, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
            let b = self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &how).unwrap();
            b.CopyFromBitmap(None, &self.dc.GetTarget().unwrap().cast::<ID2D1Bitmap1>().unwrap(), None).unwrap();
            let m = b.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let all = (0..h as usize).flat_map(|y| std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize) as *const [u8; 4], w as usize)).copied().collect();
            let _ = b.Unmap();
            all
        }
    }

    /// Кадр в файл bmp на синеватом фоне, если в `OSTROVOK_FILM` названа папка.
    pub fn dump(&self, name: &str) {
        let Some(dir) = std::env::var_os("OSTROVOK_FILM") else { return };
        let (w, h) = self.size;
        let mut out = b"BM".to_vec();
        for n in [54 + w * h * 4, 0, 54, 40, w, h.wrapping_neg(), 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0] {
            out.extend(n.to_le_bytes());
        }
        for c in self.dots() {
            let on = |n: usize, back: u32| (c[n] as u32 + back * (255 - c[3] as u32) / 255).min(255) as u8;
            out.extend([on(0, 104), on(1, 72), on(2, 56), 255]);
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.bmp")), out).unwrap();
    }
}

impl Drop for Paint {
    fn drop(&mut self) {
        self.count(false);
        unsafe {
            let _ = CloseHandle(self.ready);
            // пока композитору не сказали, что показывать больше нечего, он держит кадры, а с ними и видеопамять
            if let Some((screen, target, visual)) = &self._hold {
                let _ = visual.SetContent(None);
                let _ = target.SetRoot(None);
                let _ = screen.Commit();
            }
        }
    }
}

pub const BGRA: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

/// Контур из записи SVG (M L H V C A Z, большие и маленькие). Сверх неё `O x y r`: круг, `Q x y w h r`: прямоугольник.
unsafe fn outline(text: &str, sink: &ID2D1GeometrySink) {
    let mut all = Vec::new();
    let mut n = String::new();
    let put = |n: &mut String, all: &mut Vec<(char, Vec<f32>)>| {
        if let (Ok(v), Some(cmd)) = (n.parse(), all.last_mut()) {
            cmd.1.push(v);
        }
        n.clear();
    };
    for c in text.chars() {
        match c {
            'a'..='z' | 'A'..='Z' => {
                put(&mut n, &mut all);
                all.push((c, Vec::new()));
            }
            '-' => {
                put(&mut n, &mut all);
                n.push(c);
            }
            '.' if n.contains('.') => {
                put(&mut n, &mut all);
                n.push(c);
            }
            '0'..='9' | '.' => n.push(c),
            _ => put(&mut n, &mut all),
        }
    }
    put(&mut n, &mut all);
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let (mut x, mut y, mut x0, mut y0, mut open) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, false);
    let shut = |open: &mut bool, how| {
        if std::mem::take(open) {
            sink.EndFigure(how);
        }
    };
    let arc = |to: Vector2, rx: f32, ry: f32, turn: f32, big: bool, sweep: bool| {
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: to,
            size: D2D_SIZE_F { width: rx, height: ry },
            rotationAngle: turn,
            sweepDirection: if sweep { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: if big { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
        })
    };
    for (c, a) in &all {
        let near = c.is_ascii_lowercase();
        match c.to_ascii_uppercase() {
            'M' => {
                for (i, p) in a.chunks_exact(2).enumerate() {
                    let (dx, dy) = if near { (x, y) } else { (0.0, 0.0) };
                    (x, y) = (p[0] + dx, p[1] + dy);
                    if i == 0 {
                        shut(&mut open, D2D1_FIGURE_END_OPEN);
                        sink.BeginFigure(v(x, y), D2D1_FIGURE_BEGIN_FILLED);
                        (x0, y0, open) = (x, y, true);
                    } else {
                        sink.AddLine(v(x, y));
                    }
                }
            }
            'L' => a.chunks_exact(2).for_each(|p| {
                let (dx, dy) = if near { (x, y) } else { (0.0, 0.0) };
                (x, y) = (p[0] + dx, p[1] + dy);
                sink.AddLine(v(x, y));
            }),
            'H' => a.iter().for_each(|p| {
                x = if near { x + p } else { *p };
                sink.AddLine(v(x, y));
            }),
            'V' => a.iter().for_each(|p| {
                y = if near { y + p } else { *p };
                sink.AddLine(v(x, y));
            }),
            'C' => a.chunks_exact(6).for_each(|p| {
                let (dx, dy) = if near { (x, y) } else { (0.0, 0.0) };
                (x, y) = (p[4] + dx, p[5] + dy);
                sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(p[0] + dx, p[1] + dy), point2: v(p[2] + dx, p[3] + dy), point3: v(x, y) });
            }),
            'A' => a.chunks_exact(7).for_each(|p| {
                let (dx, dy) = if near { (x, y) } else { (0.0, 0.0) };
                (x, y) = (p[5] + dx, p[6] + dy);
                arc(v(x, y), p[0], p[1], p[2], p[3] != 0.0, p[4] != 0.0);
            }),
            'Z' => {
                shut(&mut open, D2D1_FIGURE_END_CLOSED);
                (x, y) = (x0, y0);
            }
            'O' if a.len() == 3 => {
                shut(&mut open, D2D1_FIGURE_END_OPEN);
                sink.BeginFigure(v(a[0] - a[2], a[1]), D2D1_FIGURE_BEGIN_FILLED);
                arc(v(a[0] + a[2], a[1]), a[2], a[2], 0.0, false, true);
                arc(v(a[0] - a[2], a[1]), a[2], a[2], 0.0, false, true);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            'Q' if a.len() == 5 => {
                shut(&mut open, D2D1_FIGURE_END_OPEN);
                let (l, t, r, b, k) = (a[0], a[1], a[0] + a[2], a[1] + a[3], a[4]);
                sink.BeginFigure(v(l + k, t), D2D1_FIGURE_BEGIN_FILLED);
                for (line, to) in [(v(r - k, t), v(r, t + k)), (v(r, b - k), v(r - k, b)), (v(l + k, b), v(l, b - k)), (v(l, t + k), v(l + k, t))] {
                    sink.AddLine(line);
                    arc(to, k, k, 0.0, false, true);
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            _ => {}
        }
    }
    shut(&mut open, D2D1_FIGURE_END_OPEN);
}

/// Обратное преобразование.
fn back(m: Matrix3x2) -> Matrix3x2 {
    let d = m.M11 * m.M22 - m.M12 * m.M21;
    if d.abs() < 1e-6 {
        return Matrix3x2::identity();
    }
    let (a, b, c, e) = (m.M22 / d, -m.M12 / d, -m.M21 / d, m.M11 / d);
    Matrix3x2 { M11: a, M12: b, M21: c, M22: e, M31: -(m.M31 * a + m.M32 * c), M32: -(m.M31 * b + m.M32 * e) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse() {
        let m = Matrix3x2 { M11: 0.8, M12: 0.3, M21: -0.2, M22: 1.1, M31: 12.0, M32: -5.0 };
        let one = m * back(m);
        for (got, want) in [(one.M11, 1.0), (one.M12, 0.0), (one.M21, 0.0), (one.M22, 1.0), (one.M31, 0.0), (one.M32, 0.0)] {
            assert!((got - want as f32).abs() < 1e-4, "{one:?}");
        }
    }

    /// Пружина приходит точно в цель и не перелетает её, сколько бы кадров ни пропустили.
    #[test]
    fn glide() {
        for dt in [1.0 / 240.0, 1.0 / 60.0, 1.0 / 15.0] {
            let mut g = Glide::at(0.0);
            let (mut n, mut top) = (0, 0.0f32);
            while g.go(100.0, dt, 16.0) {
                top = top.max(g.x);
                n += 1;
                assert!(n < 2000);
            }
            assert_eq!(g.x, 100.0);
            assert!(top <= 100.01, "перелёт {top}");
        }
    }

    #[test]
    fn colors() {
        assert_eq!(mix(0x000000ff, 0xffffffff, 0.0), 0x000000ff);
        assert_eq!(mix(0x000000ff, 0xffffffff, 1.0), 0xffffffff);
        assert_eq!(mix(0xff000000, 0x00ff00ff, 0.5), 0x80800080);
    }
}

/// Одна видеокарта на все окна.
#[cfg(test)]
mod one {
    use super::*;
    use windows::Win32::System::Threading::CreateEventW;

    #[test]
    fn fits() {
        let s = Duration::from_secs;
        assert!(fit(true, false, s(0)) && fit(true, false, s(90_000)));
        // пропавшую меняем сразу, а упрямую не чаще раза в десять секунд
        assert!(!fit(false, false, s(0)) && !fit(false, true, s(0)));
        assert!(fit(true, true, s(9)) && !fit(true, true, s(11)));
    }

    /// Сравнивать один и тот же профиль сборки на одной машине, без параллельных тестов.
    #[test]
    #[ignore]
    fn cached_labels() {
        let mut p = Paint::off((240.0, 120.0), 1.0).expect("Direct2D");
        let labels: Vec<_> = (0..128).map(|i| format!("Виджет {i} · 12:34")).collect();
        let measure = |p: &mut Paint| {
            let mut sum = 0.0;
            for label in &labels {
                sum += std::hint::black_box(p.wide(label, TEXT));
            }
            sum
        };
        let expected = measure(&mut p);
        assert!(expected > 0.0);
        let mut samples = Vec::new();
        for _ in 0..9 {
            let start = Instant::now();
            for _ in 0..1000 {
                assert_eq!(measure(&mut p), expected);
            }
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        assert_eq!(p.words.len(), labels.len());
        println!("128000 hits, us {samples:?}");
    }

    #[test]
    fn reused_label() {
        let Some(mut p) = Paint::off((240.0, 120.0), 1.0) else { return };
        for t in ["Часы", "Погода", "Часы", "Погода", "Часы"] {
            assert!(p.wide(t, TEXT) > 0.0);
        }
        assert_eq!(p.words.len(), 2);
        assert!(p.lookup_text.is_empty() && p.lookup_text.capacity() > 0);
        let long = "а".repeat(512);
        let width = p.wide(&long, TEXT);
        assert_eq!(p.wide(&long, TEXT), width);
        assert!(p.lookup_text.capacity() <= 256);
    }

    /// Окна открываются разом, а видеокарту будит кто-то один.
    #[test]
    fn single() {
        let Ok(card) = Card::wake() else { return println!("Direct2D не ответил") };
        let all: Vec<_> = (0..6).map(|_| std::thread::spawn(|| Card::wake().unwrap())).collect();
        for t in all {
            assert!(Arc::ptr_eq(&t.join().unwrap().0, &card.0));
        }
        // соседи на месте: их запасов не трогаем, а сами после этого рисуем как прежде
        card.trim();
        let mut p = Paint::off((8.0, 8.0), 1.0).unwrap();
        p.begin();
        p.fill(r(0.0, 0.0, 8.0, 8.0), 0.0, 0x336699ff);
        p.end().unwrap();
        assert_eq!(p.dots()[27], [0x99, 0x66, 0x33, 0xff]);
    }

    /// Свёрнутое окно отдаёт листы и картинки, а мерить надписи умеет; развёрнутое рисует то же, что и прежде.
    #[test]
    fn folds() {
        let Some(mut p) = Paint::off((120.0, 60.0), 1.5) else { return println!("Direct2D не ответил") };
        let draw = |p: &mut Paint| {
            p.begin();
            p.fill(r(0.0, 0.0, 120.0, 60.0), 0.0, 0x203040ff);
            p.cast(r(20.0, 20.0, 40.0, 20.0), 6.0, 3.0, 0.6);
            p.mist(0, r(60.0, 10.0, 50.0, 30.0), 2.0, |p| p.fill(r(70.0, 16.0, 30.0, 14.0), 4.0, 0xffffffff));
            p.within(r(0.0, 40.0, 60.0, 20.0), 6.0, |p| p.fill(r(0.0, 40.0, 60.0, 20.0), 0.0, 0xc03020ff));
            p.text("Окно", TEXT, r(64.0, 42.0, 50.0, 16.0), 0xffffffff);
            p.end().unwrap();
            p.dots()
        };
        let (size, was, wide) = (p.size, draw(&mut p), p.exact("Окно", TEXT));
        for _ in 0..3 {
            assert!(p.fold() && p.fold());
            assert!(p.size == (1, 1) && p.pane.is_none() && p.mists.iter().all(Option::is_none) && p.casts.is_empty() && p.stills.iter().all(Option::is_none));
            assert!(p.card.0.folded.load(Ordering::Relaxed) >= 1);
            assert_eq!(p.exact("Окно", TEXT), wide);
            p.resize(size, 1.5).unwrap();
            assert!(!p.folded);
            assert!(draw(&mut p) == was, "после разворота картинка другая");
        }
        // свёрнутое закрыли: в счёте его больше нет
        let card = p.card.twin();
        p.fold();
        let with = card.0.folded.load(Ordering::Relaxed);
        drop(p);
        assert!(card.0.folded.load(Ordering::Relaxed) < with);
    }

    /// Окна рисуют одновременно, рядом открываются и закрываются другие: у каждого своя картинка и своя кисть.
    #[test]
    fn together() {
        if Card::wake().is_err() {
            return println!("Direct2D не ответил");
        }
        let work = |n: u32| {
            let c = [0xc03020ff, 0x20c030ff, 0x3020c0ff, 0xc0c020ff][n as usize];
            let mut p = Paint::off((240.0, 120.0), 1.5).unwrap();
            for i in 0..60 {
                p.begin();
                p.fill(r(0.0, 0.0, 240.0, 120.0), 0.0, c);
                p.cast(r(150.0, 40.0, 40.0, 30.0), 8.0, 4.0, 0.5);
                p.text(&format!("Окно {n}, кадр {i}"), TEXT, r(10.0, 90.0, 220.0, 20.0), 0xffffffff);
                p.mist(0, r(120.0, 10.0, 60.0, 20.0), 3.0, |p| p.fill(r(130.0, 14.0, 40.0, 10.0), 4.0, 0xffffffff));
                p.still(0, i as u64 / 10, r(60.0, 10.0, 20.0, 20.0), |p| p.fill(r(60.0, 10.0, 20.0, 20.0), 0.0, 0x102030ff));
                p.fill(r(10.0, 10.0, 20.0, 20.0), 0.0, 0x00000080);
                p.end().unwrap();
                if i % 12 == 11 {
                    let dots = p.dots();
                    let at = |x: f32, y: f32| dots[(y * 1.5) as usize * 360 + (x * 1.5) as usize];
                    let own = |k: f32| [c >> 8, c >> 16, c >> 24].map(|v| (v as u8 as f32 * k).round() as i32);
                    let near = |a: [u8; 4], b: [i32; 3]| (0..3).all(|i| (a[i] as i32 - b[i]).abs() < 3);
                    assert!(near(at(100.0, 60.0), own(1.0)) && near(at(20.0, 20.0), own(0.498)) && near(at(70.0, 20.0), [0x30, 0x20, 0x10]), "окно {n}, кадр {i}");
                }
            }
        };
        std::thread::scope(|s| {
            (0..4).for_each(|n| drop(s.spawn(move || work(n))));
            s.spawn(|| {
                for _ in 0..30 {
                    let mut p = Paint::off((60.0, 60.0), 1.0).unwrap();
                    p.begin();
                    p.folder(r(0.0, 0.0, 60.0, 60.0), 1.0);
                    p.end().unwrap();
                    p.resize((90, 90), 1.5).unwrap();
                }
            });
        });
    }

    /// Окно ждёт экрана, который не отвечает, а соседи тем временем рисуют.
    #[test]
    fn waits_alone() {
        let Some(mut slow) = Paint::off((8.0, 8.0), 1.0) else { return println!("Direct2D не ответил") };
        slow.ready = unsafe { CreateEventW(None, true, false, None).unwrap() };
        // чужие проверки рисуют на той же видеокарте и могли занять её как раз в этот миг
        let many = (0..10).any(|_| {
            // 1: сосед готов, 2: ждём экран, 3: дождались
            let (step, drawn) = (AtomicU32::new(0), AtomicU32::new(0));
            let is = |n| step.load(Ordering::Acquire) == n;
            std::thread::scope(|s| {
                s.spawn(|| {
                    let mut p = Paint::off((8.0, 8.0), 1.0).unwrap();
                    step.store(1, Ordering::Release);
                    while !is(3) {
                        let from = is(2);
                        p.begin();
                        p.end().unwrap();
                        drawn.fetch_add((from && is(2)) as u32, Ordering::Relaxed);
                    }
                });
                while !is(1) {
                    std::thread::yield_now();
                }
                slow.free.set(false);
                let from = Instant::now();
                step.store(2, Ordering::Release);
                slow.wait();
                step.store(3, Ordering::Release);
                assert!(from.elapsed().as_millis() >= 50, "экран не отвечает, а его не ждали");
            });
            drawn.into_inner() > 1
        });
        assert!(many, "пока одно окно ждало экран, стояли все");
    }
}

/// Историческая аппаратная проверка расхождения DXGI, не измеритель глубины очереди. Окно 8 на 8: только вручную.
#[cfg(test)]
mod queue {
    use super::*;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn paint() -> Paint {
        let h = unsafe {
            let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(style, w!("Static"), w!(""), WS_POPUP, 2, 2, 8, 8, None, None, None, None).unwrap();
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            h
        };
        Paint::new(h, (8, 8), 1.0, Card::wake().unwrap()).unwrap()
    }

    /// Средняя наблюдаемая разность DXGI во второй половине прогона; это не число ожидающих кадров.
    fn run(p: &mut Paint, n: u32) -> f32 {
        let mut all = Vec::new();
        for i in 0..n {
            p.wait();
            p.begin();
            p.fill(r(0.0, 0.0, 8.0, 8.0), 0.0, if i % 2 == 0 { 0x10101020 } else { 0x20202020 });
            p.end().unwrap();
            if let present::Sample::Observed { gap, .. } = p.present_sample() { all.push(gap as f32); }
        }
        assert!(!all.is_empty(), "DXGI statistics unavailable; queue depth was not measured" );
        let end = &all[all.len() / 2..];
        end.iter().sum::<f32>() / end.len() as f32
    }

    /// Экран не ответил `n` раз подряд.
    fn asleep(p: &mut Paint, n: u32) {
        for _ in 0..n {
            p.free.set(true);
            p.miss();
            p.begin();
            p.end().unwrap();
        }
    }

    #[test]
    #[ignore = "нужен экран"]
    fn drains() {
        let mut p = paint();
        for pace in [1, 2] {
            p.pace = pace;
            let usual = run(&mut p, 120);
            for miss in [1, 5, 40] {
                asleep(&mut p, miss);
                let from = Instant::now();
                let first = run(&mut p, 4);
                let long = from.elapsed().as_millis();
                // чужая заминка набирает очередь на пару секунд, а лишний кадр остался бы в ней навсегда: смотрим до трёх раз
                let mut after = Vec::new();
                while after.len() < 3 && after.last().is_none_or(|a| *a >= usual + 0.5) {
                    after.push(run(&mut p, 120));
                }
                println!("шаг {pace}, экран не ответил {miss}: DXGI разность была {usual:.1}, сразу после {first:.1} ({long} мс на 4 кадра), стало {after:.1?}");
                assert!(after.last().is_some_and(|a| *a < usual + 0.5), "расхождение DXGI не вернулось к исходному; глубина очереди не измерена");
            }
            // пропажу не заметили: рассасывается в первом же перерыве
            asleep(&mut p, 3);
            p.owed.set(0);
            p.free.set(true);
            p.begin();
            p.end().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(150));
            assert!(run(&mut p, 120) < usual + 0.5, "расхождение DXGI осталось после перерыва; глубина очереди не измерена");
        }
    }

    /// Два окна на одной видеокарте: одно рисует долго и пропускает кадры, второе идёт своим ходом.
    #[test]
    #[ignore = "нужен экран"]
    fn pair() {
        let from = Instant::now();
        let lone = pace();
        let busy = AtomicBool::new(true);
        let both = std::thread::scope(|s| {
            s.spawn(|| {
                let mut p = paint();
                while busy.load(Ordering::Relaxed) && from.elapsed().as_secs() < 60 {
                    p.wait();
                    p.begin();
                    (0..40).for_each(|n| p.fill(r(0.0, 0.0, 8.0, 8.0), 2.0, 0x10101020 + n));
                    // считает долго, а видеокарту не держит
                    std::thread::sleep(Duration::from_millis(40));
                    p.end().unwrap();
                }
            });
            let both = pace();
            busy.store(false, Ordering::Relaxed);
            both
        });
        println!("кадр, мс, в среднем и худший из ста: одно окно {lone:?}, рядом с медленным {both:?}");
        assert!(both.0 < lone.0 * 1.5 + 1.0, "медленное окно держит соседа");
    }

    /// Сколько миллисекунд между кадрами: в среднем и у худшего из ста.
    fn pace() -> (f32, f32) {
        let mut p = paint();
        run(&mut p, 30);
        let mut all: Vec<f32> = (0..300)
            .map(|_| {
                let from = Instant::now();
                run(&mut p, 1);
                from.elapsed().as_secs_f32() * 1000.0
            })
            .collect();
        all.sort_by(f32::total_cmp);
        (all.iter().sum::<f32>() / 300.0, all[296])
    }

    /// Смена размера разрешения не теряет и лишнего не даёт.
    #[test]
    #[ignore = "нужен экран"]
    fn resized() {
        let mut p = paint();
        let usual = run(&mut p, 120);
        for n in 0..20 {
            p.resize((8 + n % 3, 8), 1.0).unwrap();
            let from = Instant::now();
            run(&mut p, 6);
            assert!(from.elapsed().as_millis() < 300, "после смены размера экран не отвечает");
        }
        // то же после игры: окно сворачивали
        for _ in 0..5 {
            assert!(p.fold());
            std::thread::sleep(Duration::from_millis(50));
            let from = Instant::now();
            p.resize((8, 8), 1.0).unwrap();
            run(&mut p, 1);
            let first = from.elapsed().as_secs_f32() * 1000.0;
            run(&mut p, 6);
            println!("развернулось и показало кадр за {first:.1} мс");
            assert!(from.elapsed().as_millis() < 300, "после разворота экран не отвечает");
        }
        assert!(run(&mut p, 120) < usual + 0.5);
    }
}
