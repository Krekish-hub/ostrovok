//! Карточки на рабочем столе: свой поток и одно прозрачное окно на все экраны, под окнами программ и над значками.
//! Памяти оно не занимает: у каждой карточки свой маленький лист, и возит их по столу DirectComposition,
//! рисуя заново, только когда сменилось содержимое. Мышь это окно не ловит. Для неё под каждой карточкой
//! лежит невидимая ловушка точно по её форме, поэтому щелчок мимо достаётся рабочему столу.
use super::cards::{nest, strip, Face, Pen, Strip, AIR};
use super::super::chart::icons;
use super::feed::{bit, Feed};
use super::grid::{clear, first, land, Place, Screen, Size, EDGE};
use super::{spent, *};
use crate::bar::night;
use crate::paint::{Card, R};
use crate::view::window::{calm, quiet, still};
use crate::wall::on_desk;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Instant;
use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

const CLASS: PCWSTR = w!("OstrovokWid");
const RING: u32 = WM_APP + 8;
/// Сменить только порядок окон.
const KEEP: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0);
/// Забытая правка гаснет сама.
const EDIT: f64 = 40.0;
/// Как часто смотрим, не открылся ли стол, если часть карточек закрыта окнами: не о каждом окне Windows сообщает.
const PEEK: f64 = 2.0;
/// Столько никого не видно, и видеокарту отдаём совсем.
const LONG: f64 = 300.0;
/// Чаще этого карточка компьютера не меняется: датчики шлют раз в секунду, а глазу хватает половины.
const LOAD: f64 = 1.9;
/// Как часто перечитываем записи об играх и программах, пока их карточка на виду.
const AGAIN: f64 = 60.0;
const NEVER: f64 = -1e9;
/// Пружина карточки, которую несут: почти без отскока и сразу за курсором.
const CARRY: (f32, f32) = (900.0, 50.0);

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);
/// На столе видно карточку, которой нужна загрузка или заряд. Иначе ради них поток не будим.
static LOADS: AtomicBool = AtomicBool::new(false);
static NETWORK: AtomicBool = AtomicBool::new(false);
static INBOX: Mutex<VecDeque<In>> = Mutex::new(VecDeque::new());
/// Последнее сообщение каждого рода: карточки могут появиться позже, чем оно пришло.
static LAST: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());
static ART: Mutex<Option<Cover>> = Mutex::new(None);

enum In {
    Say(Value),
    Feel(Value, Instant),
    Art(Option<Cover>),
    /// Впереди игра на весь экран.
    Covered(bool),
    /// Значок игры или программы, по пути к ней.
    Icon(String, crate::bar::Pic),
    Close,
}

enum Ev {
    /// Сменилось окно впереди: стол могли закрыть или открыть.
    Around,
    /// Экраны, панель задач или тема Windows.
    Screens,
    Move(isize, (i32, i32)),
    Leave(isize),
    Down(isize, (i32, i32)),
    Up((i32, i32)),
    Lost,
    Right(isize),
    Wheel(isize, f32),
    /// В правке щёлкнули мимо карточек.
    Aside,
}

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static HAND: Cell<PCWSTR> = const { Cell::new(IDC_ARROW) };
}

fn put(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

fn with<T>(f: impl FnOnce(&mut Desk) -> T) -> Option<T> {
    DESK.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

fn hand(i: In, wake: bool) {
    if !LIVE.load(Ordering::Acquire) {
        return;
    }
    let mut all = INBOX.lock().unwrap();
    // спящего ради загрузки не будим, но минуту помним: линия откроется без дыры
    if !wake && all.len() > 90 {
        all.pop_front();
    }
    all.push_back(i);
    drop(all);
    let h = WINDOW.load(Ordering::Acquire);
    if wake && h != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as _)), RING, WPARAM(0), LPARAM(0)) };
    }
}

/// Последнее каждого рода: с ним карточки откроются, когда модуль включат. Прогноз и то, почему свежего нет, живут порознь:
/// пропала связь, а прежний прогноз ещё годится.
fn save(all: &mut BTreeMap<String, Value>, v: &Value) {
    let t = v["t"].as_str().unwrap_or("");
    if t == "sky" && v["state"] != "ok" && v["state"] != "wait" {
        all.insert("sky-no".into(), v.clone());
    } else {
        if t == "sky" {
            all.remove("sky-no");
        }
        all.insert(t.into(), v.clone());
    }
}

/// Всё, что слышит островок, проходит и здесь: берём только своё.
pub fn feel(v: &Value) {
    let t = v["t"].as_str().unwrap_or("");
    if t == "sense" && NETWORK.load(Ordering::Relaxed) && v.get("net").is_some() {
        // Both full and partial sensor messages carry the same pair of aggregate rates.
        // Do not retain it in LAST or overwrite the GPU sample with a partial message.
        hand(In::Feel(json!({"t": "flow", "net": v["net"]}), Instant::now()), true);
    }
    // список городов карточкам ни к чему
    if v["part"] == true || v["state"] == "found" || !["media", "sky", "sys", "sense", "mouse", "keys", "phones", "keep"].contains(&t) {
        return;
    }
    save(&mut LAST.lock().unwrap(), v);
    hand(In::Feel(v.clone(), Instant::now()), !matches!(t, "sys" | "sense") || LOADS.load(Ordering::Relaxed));
}

pub fn art(c: Option<&Cover>) {
    *ART.lock().unwrap() = c.map(Cover::twin);
    hand(In::Art(c.map(Cover::twin)), true);
}

/// Поток с карточками. Открывается, когда модуль включили; выключили: спит и ничего не держит.
pub struct Host {
    thread: Option<JoinHandle<()>>,
    covered: Cell<bool>,
}

impl Host {
    /// Просьба островка. `act`: что карточки просят у программы.
    pub fn hang(all: &mut Option<Host>, v: &Value, covered: bool, act: impl Fn(Value) + Send + 'static) {
        if all.is_none() && v["on"] == true {
            *all = Host::open(covered, Box::new(act));
        }
        hand(In::Say(v.clone()), true);
    }

    fn open(covered: bool, act: Box<dyn Fn(Value) + Send>) -> Option<Host> {
        INBOX.lock().unwrap().clear();
        LIVE.store(true, Ordering::Release);
        let (tell, told) = channel();
        let thread = std::thread::Builder::new().name("wid".into()).spawn(move || unsafe {
            let ok = make(covered, act).inspect_err(|e| crate::log::note(format!("карточки не открылись: {e}"))).is_ok();
            let _ = tell.send(ok);
            if ok {
                run();
            }
            LIVE.store(false, Ordering::Release);
            WINDOW.store(0, Ordering::Release);
        });
        let host = Host { thread: Some(thread.ok()?), covered: Cell::new(covered) };
        told.recv().unwrap_or(false).then_some(host)
    }

    /// Зовётся раз в секунду. Ничего не сменилось: спящего не будим.
    pub fn cover(&self, on: bool) {
        if self.covered.replace(on) != on {
            hand(In::Covered(on), true);
        }
    }
}

impl std::ops::Drop for Host {
    fn drop(&mut self) {
        hand(In::Close, true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn make(covered: bool, act: Box<dyn Fn(Value) + Send>) -> Result<()> {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let module = GetModuleHandleW(None)?;
    let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() };
    RegisterClassW(&class);
    let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let h = CreateWindowExW(style, CLASS, CLASS, WS_POPUP, -12000, 0, 100, 100, None, None, Some(module.into()), None)?;
    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    // окно почти во весь экран, но это не игра: панель задач из-за него прятаться не должна
    let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
    // «Показать рабочий стол» под курсором делает окна стеклянными, а карточки часть стола
    let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &BOOL(1) as *const _ as _, 4);
    let mut feed = Feed::default();
    feed.cover = ART.lock().unwrap().as_ref().map(Cover::twin);
    let mut desk = Desk {
        h, act, on: false, covered, asleep: true, born: Instant::now(), now: 0.0, last: 0.0, moving: false, tiles: Vec::new(), carry: None, edit: None, screens: Vec::new(), queue: Vec::new(), pending_adds: Vec::new(), #[cfg(test)] screen_override: None, told: None, root: (0, 0), pace: 1,
        gear: None, failed: -9.0, look: Look::read(&Value::Null, tint::GRAY), skin: 0, light: false, lite: false, still: still(), looks: VecDeque::new(), looked: -9.0, top: false, wants: (false, false, false), loaded: -9.0, read: [NEVER; 2], asked: HashMap::new(), hidden: None,
        feed: Feed::default(), hooks: Vec::new(), blind: Vec::new(), stiff: false, #[cfg(debug_assertions)] sent: Vec::new(), #[cfg(debug_assertions)] count: [0; 4],
    };
    for v in LAST.lock().unwrap().values() {
        feed.heard(v, 0.0);
        desk.dress(v);
    }
    desk.feed = feed;
    if !quiet() {
        // окно впереди, конец перетаскивания, свёрнуто и развёрнуто: без опроса
        for (from, to) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)] {
            desk.hooks.push(SetWinEventHook(from, to, None, Some(around), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS));
        }
    }
    WINDOW.store(h.0 as isize, Ordering::Release);
    DESK.with(|c| *c.borrow_mut() = Some(desk));
    Ok(())
}

unsafe extern "system" fn around(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 {
        put(Ev::Around);
    }
}

/// Что делать до следующего оборота.
#[derive(PartialEq, Debug)]
enum Next {
    /// Что-то едет: ждём столько обновлений экрана.
    Frames(u32),
    /// Спим, миллисекунды.
    Sleep(u32),
    Close,
}

unsafe fn run() {
    let mut m = MSG::default();
    loop {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT {
                return;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        match with(Desk::turn).unwrap_or(Next::Sleep(20)) {
            Next::Frames(n) => {
                for _ in 0..n {
                    // композитора нет (вышли из сеанса): без паузы цикл крутился бы вхолостую
                    if DwmFlush().is_err() {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                    }
                }
            }
            Next::Sleep(ms) => {
                MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            Next::Close => {
                let Some(d) = DESK.with(|v| v.borrow_mut().take()) else { return };
                for k in &d.hooks {
                    let _ = UnhookWinEvent(*k);
                }
                let h = d.h;
                drop(d);
                WINDOW.store(0, Ordering::Release);
                let _ = DestroyWindow(h);
            }
        }
    }
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let me = h.0 as isize;
    let scene = WINDOW.load(Ordering::Relaxed) == me;
    let at = || {
        let mut p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: (l.0 >> 16 & 0xFFFF) as i16 as i32 };
        let _ = ClientToScreen(h, &mut p);
        (p.x, p.y)
    };
    match m {
        RING | WM_DPICHANGED | WM_CLOSE => {}
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let _ = SetCursor(LoadCursorW(None, if scene { IDC_ARROW } else { HAND.get() }).ok());
            return LRESULT(1);
        }
        WM_MOUSEMOVE if !scene => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            put(Ev::Move(me, at()));
        }
        WM_MOUSELEAVE => put(Ev::Leave(me)),
        WM_LBUTTONDOWN if scene => put(Ev::Aside),
        WM_LBUTTONDOWN => {
            SetCapture(h);
            put(Ev::Down(me, at()));
        }
        WM_LBUTTONUP if !scene => {
            put(Ev::Up(at()));
            let _ = ReleaseCapture();
        }
        WM_RBUTTONUP => put(if scene { Ev::Aside } else { Ev::Right(me) }),
        WM_CAPTURECHANGED => put(Ev::Lost),
        WM_MOUSEWHEEL if !scene => put(Ev::Wheel(me, (w.0 >> 16 & 0xFFFF) as i16 as f32 / 120.0)),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE if scene => put(Ev::Screens),
        #[cfg(debug_assertions)]
        WM_COPYDATA => {
            let c = &*(l.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
            // просьбы проверок бывают в UTF-16, как у островка
            let Ok(v) = serde_json::from_str::<Value>(&crate::sys::letter(c)).or_else(|_| serde_json::from_slice(crate::sys::mail(c))) else { return LRESULT(0) };
            if c.dwData != 9 || !quiet() {
                return LRESULT(0);
            }
            hand(In::Say(v), true);
            return LRESULT(1);
        }
        WM_DESTROY if scene || WINDOW.load(Ordering::Relaxed) == 0 => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

/// Стопка всех листов сцены.
struct Pile {
    root: IDCompositionVisual,
    /// Лист убрали, а композитору ещё не сказали.
    stale: Cell<bool>,
    count: Cell<i32>,
}

/// Лист карточки на столе и как он сейчас лежит. Исчезая, сам уходит со сцены: забытый остался бы на рабочем столе
/// пустым стёклышком, и убрать его было бы некому.
struct Sheet {
    pile: Rc<Pile>,
    face: IDCompositionSurface,
    visual: IDCompositionVisual,
    fog: IDCompositionEffectGroup,
    size: (u32, u32),
    scale: f32,
    /// Маленький лист с полосками звука поверх большого.
    strip: Option<(IDCompositionSurface, IDCompositionVisual, u32, Option<Strip>)>,
    put: Option<(Matrix3x2, f32)>,
}

/// Видеокарта: одна кисть на каждый масштаб экрана и листы.
struct Gear {
    stage: IDCompositionDevice,
    screen: IDCompositionTarget,
    pile: Rc<Pile>,
    paints: Vec<(Paint, (u32, u32))>,
    /// Последней: её отпускаем после всего остального.
    card: Card,
}

impl Gear {
    fn new(h: HWND) -> Result<Gear> {
        unsafe {
            let card = Card::wake()?;
            let make = || -> Result<_> {
                let stage = card.stage()?;
                let screen = stage.CreateTargetForHwnd(h, true)?;
                let root = stage.CreateVisual()?;
                screen.SetRoot(&root)?;
                Ok((stage, screen, root))
            };
            let (stage, screen, root) = make().inspect_err(|_| card.spoil())?;
            Ok(Gear { stage, screen, pile: Rc::new(Pile { root, stale: Cell::new(false), count: Cell::new(0) }), paints: Vec::new(), card })
        }
    }

    /// Кисти долго не понадобятся: готовые листы остаются на столе, остальное отпускаем.
    fn ease(&mut self) {
        self.paints.clear();
        self.card.trim();
    }

    /// Кисть под масштаб, на листе которой поместится `size`.
    fn paint(&mut self, scale: f32, size: (u32, u32)) -> Result<&mut Paint> {
        let n = match self.paints.iter().position(|p| p.0.scale == scale) {
            Some(n) => n,
            None => {
                let mut p = Paint::loose(size, scale, &self.card)?;
                // кадры здесь редкие и разного размера: о рывках компьютера по ним не судят
                p.hush = true;
                self.paints.push((p, size));
                self.paints.len() - 1
            }
        };
        let (p, had) = &mut self.paints[n];
        let need = (had.0.max(size.0), had.1.max(size.1));
        if need != *had {
            p.resize(need, scale)?;
            *had = need;
        }
        Ok(p)
    }

    fn surface(&self, size: (u32, u32)) -> Result<IDCompositionSurface> {
        unsafe { self.stage.CreateSurface(size.0, size.1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED) }
    }

    /// Нарисованное на листе `scale` кладёт на лист композитора.
    fn lay(&self, scale: f32, to: &IDCompositionSurface, size: (u32, u32)) -> Result<()> {
        let Some((p, _)) = self.paints.iter().find(|p| p.0.scale == scale) else { return Ok(()) };
        // композитор на это время берёт видеокарту сам, мимо Direct2D
        let _hold = self.card.hold();
        unsafe {
            let mut at = POINT::default();
            let own: IDXGISurface = to.BeginDraw(None, &mut at)?;
            let done = p.lay(&own, (at.x, at.y), size);
            to.EndDraw()?;
            done
        }
    }

    fn sheet(&self, size: (u32, u32), scale: f32, top: bool) -> Result<Sheet> {
        unsafe {
            let visual = self.stage.CreateVisual()?;
            let (face, fog) = (self.surface(size)?, self.stage.CreateEffectGroup()?);
            visual.SetContent(&face)?;
            visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            fog.SetOpacity2(0.0)?;
            visual.SetEffect(&fog)?;
            // без соседа `false` значит поверх всех, `true`: под всеми
            self.pile.root.AddVisual(&visual, !top, None)?;
            self.pile.count.set(self.pile.count.get() + 1);
            Ok(Sheet { pile: self.pile.clone(), face, visual, fog, size, scale, strip: None, put: None })
        }
    }
}

/// Пока композитору не сказали, что показывать больше нечего, он держит всю видеокарту: каждый сон под игрой
/// оставлял бы за собой двадцать мегабайт.
impl std::ops::Drop for Gear {
    fn drop(&mut self) {
        unsafe {
            let _ = self.pile.root.RemoveAllVisuals();
            let _ = self.screen.SetRoot(None);
            let _ = self.stage.Commit();
        }
    }
}

impl std::ops::Drop for Sheet {
    fn drop(&mut self) {
        let _ = unsafe { self.pile.root.RemoveVisual(&self.visual) };
        self.pile.count.set(self.pile.count.get() - 1);
        self.pile.stale.set(true);
    }
}

impl Sheet {
    /// `at`: левый верхний угол карточки от угла сцены, `half`: её середина, всё в пикселях. Ответ: лист сдвинулся.
    fn put(&mut self, at: (f32, f32), air: f32, half: (f32, f32), big: f32, tilt: f32, seen: f32) -> Result<bool> {
        let (s, c) = (tilt.to_radians().sin() * big, tilt.to_radians().cos() * big);
        // поворот и рост вокруг середины карточки
        let (mx, my) = (air + half.0, air + half.1);
        let to = (at.0 + half.0, at.1 + half.1);
        let m = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: to.0 - mx * c + my * s, M32: to.1 - mx * s - my * c };
        if self.put == Some((m, seen)) {
            return Ok(false);
        }
        unsafe {
            self.visual.SetTransform2(&m)?;
            self.fog.SetOpacity2(seen)?;
        }
        self.put = Some((m, seen));
        Ok(true)
    }
}

/// От чего зависит карточка, в которой идёт время. Сменилось: пора рисовать.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Stamp(i64, i64);

struct Tile {
    slot: Slot,
    /// Экран, на котором карточка лежит сейчас, и её угол там в точках. В памяти может быть другой: он отключён.
    screen: Screen,
    at: (f32, f32),
    trap: HWND,
    /// Угол от начала сцены в пикселях, размер в точках, рост в тысячных, наклон в сотых градуса.
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    big: Spring,
    tilt: Spring,
    seen: Tw,
    /// Какого размера нужен лист: пока карточка меняется, на нём помещаются обе.
    room: (f32, f32),
    face: Face,
    sheet: Option<Sheet>,
    tone: (Tone, Tone, Tw),
    /// Содержимое устарело.
    dirty: bool,
    /// Стол под карточкой видно.
    shown: bool,
    /// Убрана: дотаивает.
    gone: bool,
    /// До какого времени рисовать каждый кадр: человек трогает карточку. Остальное движется реже.
    brisk: f64,
    painted: f64,
    /// Внутри что-то двигалось: после движения нужен ещё один кадр, последний.
    rolls: bool,
    stamp: Stamp,
    mood: u8,
    /// Когда листаемый месяц вернётся к нынешнему.
    back: Option<f64>,
}

impl Tile {
    fn area(&self) -> R {
        let (w, h) = self.slot.size.wh();
        r(self.at.0, self.at.1, w, h)
    }

    /// Поля вокруг карточки на листе: целое число пикселей, иначе она вышла бы мутной.
    fn air(&self) -> f32 {
        (AIR * self.screen.scale).round()
    }

    /// Точка экрана на листе карточки, в точках.
    fn point(&self, root: (i32, i32), (x, y): (i32, i32)) -> (f32, f32) {
        let k = self.screen.scale;
        (((x - root.0) as f32 - self.x.x + self.air()) / k, ((y - root.1) as f32 - self.y.x + self.air()) / k)
    }

    fn springs(&mut self) -> [&mut Spring; 6] {
        [&mut self.x, &mut self.y, &mut self.w, &mut self.h, &mut self.big, &mut self.tilt]
    }

    /// Ложится на стол сверху через `late` секунд.
    fn enter(&mut self, now: f64, late: f64, still: bool) {
        self.seen = Tw::at(0.0);
        self.seen.go(now, 1.0, if still { 0.0 } else { 0.3 }, late as f32, EASE);
        (self.face.since, self.brisk) = (now + late + 0.1, now + late + 1.2);
        if !still {
            self.big = Spring { x: 1220.0, v: 0.0, to: 1000.0 };
            self.y.x = self.y.to - 26.0 * self.screen.scale;
        }
    }

    /// Доехать сразу: движения не видно или его просили убрать.
    fn rest(&mut self) {
        self.springs().into_iter().for_each(|s| *s = Spring::at(s.to));
        self.room = (self.w.to, self.h.to);
    }
}

/// Карточку держат.
struct Hold {
    id: usize,
    /// Где взяли: точка экрана и отступ от угла карточки в пикселях.
    from: (i32, i32),
    grab: (f32, f32),
    mouse: (i32, i32),
    moved: bool,
    /// Куда она ляжет: экран и место на нём.
    to: Option<(Screen, (f32, f32))>,
    nest: Option<Sheet>,
    x: Spring,
    y: Spring,
    seen: Tw,
    /// Отпустили: место дотаивает.
    left: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PendingAdd {
    Manual(Kind),
    Missing(Kind),
}

impl PendingAdd {
    fn kind(self) -> Kind {
        match self { Self::Manual(kind) | Self::Missing(kind) => kind }
    }
}

struct Desk {
    h: HWND,
    act: Box<dyn Fn(Value) + Send>,
    on: bool,
    covered: bool,
    /// Окно спрятано, видеокарта отпущена.
    asleep: bool,
    born: Instant,
    now: f64,
    last: f64,
    moving: bool,
    tiles: Vec<Tile>,
    carry: Option<Hold>,
    /// Идёт правка: до какого времени.
    edit: Option<f64>,
    screens: Vec<Screen>,
    /// Карточки, которым пока негде лечь: Windows не назвала ни одного экрана.
    queue: Vec<Slot>,
    /// Просьбы добавить карточки ждут экрана в исходном порядке, пока ещё без места.
    pending_adds: Vec<PendingAdd>,
    #[cfg(test)]
    screen_override: Option<Vec<Screen>>,
    /// Что о карточках уже записано в журнал: сколько их и сколько без своего экрана.
    told: Option<(u32, u32)>,
    /// Начало сцены на общем столе.
    root: (i32, i32),
    /// Сколько обновлений экрана длится кадр содержимого.
    pace: u32,
    gear: Option<Gear>,
    failed: f64,
    look: Look,
    skin: u8,
    light: bool,
    lite: bool,
    still: bool,
    /// Когда посмотреть, что вокруг: сразу после смены окна и ещё раз, когда оно доедет.
    looks: VecDeque<f64>,
    looked: f64,
    /// Подняты вслед за столом, который Windows вынесла вперёд.
    top: bool,
    /// О чём попросили: уровень звука, датчики.
    wants: (bool, bool, bool),
    loaded: f64,
    /// Когда прочитаны записи об играх и о программах и сколько раз спрашивали чей значок.
    read: [f64; 2],
    asked: HashMap<String, u8>,
    /// С какого времени ни одной карточки не видно.
    hidden: Option<f64>,
    feed: Feed,
    hooks: Vec<HWINEVENTHOOK>,
    /// Проверка: карточки, которые будто бы закрыты окном, и «меньше движения».
    blind: Vec<usize>,
    stiff: bool,
    #[cfg(debug_assertions)]
    sent: Vec<Value>,
    /// Сколько было оборотов, рисунков карточек, рисунков полосок и показов композитора.
    #[cfg(debug_assertions)]
    count: [u32; 4],
}

impl Desk {
    fn turn(&mut self) -> Next {
        self.now = self.born.elapsed().as_secs_f64();
        #[cfg(debug_assertions)]
        {
            self.count[0] += 1;
        }
        loop {
            let Some(i) = INBOX.lock().unwrap().pop_front() else { break };
            match i {
                In::Say(v) => self.said(&v),
                In::Feel(v, at) => self.feel(&v, at.saturating_duration_since(self.born).as_secs_f64()),
                In::Art(c) => self.dressed(c),
                In::Covered(on) => {
                    self.covered = on;
                    self.looks.push_back(self.now);
                }
                In::Icon(path, pic) => {
                    self.feed.icons.put(path, pic);
                    self.soil(bit(Kind::Games) | bit(Kind::Hours), false);
                }
                In::Close => {
                    self.on = false;
                    self.tell();
                    return Next::Close;
                }
            }
        }
        // Даже пустая сцена должна услышать появление экрана, если на нём ждут карточки.
        // Это событие Windows, а не новый периодический опрос.
        if self.on && (self.covered || self.tiles.is_empty()) && (!self.queue.is_empty() || !self.pending_adds.is_empty()) {
            let changed = EVENTS.with(|q| {
                let mut q = q.borrow_mut();
                let changed = q.iter().any(|e| matches!(e, Ev::Screens));
                q.retain(|e| !matches!(e, Ev::Screens));
                changed
            });
            if changed { self.event(Ev::Screens); }
        }
        // игра на весь экран или выключено и всё дотаяло: ни кадра и ни одного лишнего пробуждения
        if self.covered || self.tiles.is_empty() || !self.on && self.tiles.iter().all(|t| !t.shown) {
            self.sleep();
            return Next::Sleep(u32::MAX);
        }
        if std::mem::take(&mut self.asleep) {
            self.rise();
        }
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            self.event(e);
        }
        // о закрытых карточках узнаём, не открылись ли, а перед рисунком, не закрыли ли его
        let doubt = self.top || self.wants.0 || self.tiles.iter().any(|t| !t.shown || t.dirty);
        if self.looks.iter().any(|t| self.now >= *t) || doubt && self.now - self.looked >= PEEK {
            let now = self.now;
            self.looks.retain(|t| *t > now);
            self.look();
        }
        if self.edit.is_some_and(|t| self.now > t) {
            self.edit(false);
        }
        self.clock();
        self.records();
        // после покоя первый шаг короткий: иначе движение началось бы со скачка
        let dt = if self.moving { (self.now - self.last) as f32 } else { 0.004 }.clamp(0.0, 0.05);
        self.last = self.now;
        let next = self.step(dt).unwrap_or_else(|e| {
            crate::log::note(format!("карточки: {e}"));
            // видеокарта пропала: в следующий раз с новой
            self.drop_gear();
            self.failed = self.now;
            Next::Sleep(2000)
        });
        self.moving = matches!(next, Next::Frames(_));
        self.tell();
        next
    }

    // ---------- слова ----------

    fn say(&mut self, v: Value) {
        #[cfg(debug_assertions)]
        self.sent.push(v.clone());
        (self.act)(v);
    }

    fn save(&mut self) {
        if !self.queue.is_empty() {
            return; // ещё не легли: такой список стёр бы их из настроек
        }
        let list: Vec<Value> = self.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.json()).collect();
        self.say(json!({"t": "cards", "list": list}));
    }

    /// Сторожа звука и датчиков работают, только пока их карточки на виду.
    fn demand(&self) -> ((bool, bool, bool), bool) {
        let any = |fits: fn(&Slot) -> bool| self.on && !self.covered && !self.asleep && self.tiles.iter().any(|t| t.shown && !t.gone && fits(&t.slot));
        let gpu = any(|s| s.kind == Kind::Pc && s.face != 2);
        let network = any(|s| s.kind == Kind::Pc && s.face == 2);
        ((any(|s| s.kind == Kind::Tune) && self.feed.playing(), gpu, network), gpu || any(|s| s.kind == Kind::Cells))
    }

    fn tell(&mut self) {
        let (wants, loads) = self.demand();
        LOADS.store(loads, Ordering::Relaxed);
        NETWORK.store(wants.2, Ordering::Relaxed);
        if !wants.2 {
            self.feed.net = None;
        }
        if wants != self.wants {
            self.wants = wants;
            self.say(json!({"t": "cards", "hear": wants.0, "sense": wants.1, "network": wants.2}));
        }
    }

    /// Вид островка: им же одеты карточки.
    fn dress(&mut self, v: &Value) {
        if v["t"] == "keep" {
            self.look = Look::read(&v["look"], tint::Tint::read(&v["tint"]).unwrap_or(tint::GRAY));
        }
    }

    fn recolor(&mut self) {
        self.light = match self.skin {
            1 => true,
            2 => !night(),
            _ => false,
        };
        let to = Tone::new(&self.look, self.light);
        let (now, still) = (self.now, self.still);
        for t in &mut self.tiles {
            if t.tone.1 != to {
                t.tone = (t.tone.0.blend(&t.tone.1, t.tone.2.x(now)), to, Tw::at(0.0));
                t.tone.2.go(now, 1.0, if still { 0.0 } else { 0.4 }, 0.0, EASE);
                (t.dirty, t.brisk) = (true, now + 0.5);
                shape(t);
            }
        }
    }

    fn feel(&mut self, v: &Value, at: f64) {
        if v["t"] == "flow" && !self.demand().0.2 { return; }
        if v["t"] == "keep" {
            self.dress(v);
            return self.recolor();
        }
        let song = self.feed.song.as_ref().map(|s| (s.title.clone(), s.artist.clone()));
        let mut new = self.feed.heard(v, at);
        if v["t"] == "sys" || v["t"] == "sense" {
            if self.now - self.loaded < LOAD {
                new &= !(1 << Kind::Pc as u16);
            } else {
                self.loaded = self.now;
            }
        }
        let other = song.is_some() && self.feed.song.as_ref().map(|s| (s.title.clone(), s.artist.clone())) != song;
        self.soil(new, other);
    }

    /// Карточки из `kinds` устарели. `song`: сменилась песня.
    fn soil(&mut self, kinds: u16, song: bool) {
        let now = self.now;
        for t in self.tiles.iter_mut().filter(|t| kinds >> t.slot.kind as u16 & 1 == 1) {
            t.dirty = true;
            if t.slot.kind == Kind::Tune && song {
                t.face.sung = now;
                t.brisk = now + 1.0;
            }
            let mood = self.feed.mood(t.slot.kind);
            if std::mem::replace(&mut t.mood, mood) != mood {
                t.face.fresh(now);
                t.brisk = now + 1.0;
            }
        }
    }

    fn dressed(&mut self, c: Option<Cover>) {
        let was = std::mem::replace(&mut self.feed.cover, c);
        for t in self.tiles.iter_mut().filter(|t| t.slot.kind == Kind::Tune) {
            t.face.old = was.as_ref().filter(|_| t.shown).map(Cover::twin);
            (t.face.turn, t.dirty, t.brisk) = (self.now, true, self.now + 0.7);
        }
    }

    fn said(&mut self, v: &Value) {
        let new = self.feed.heard(v, self.now);
        self.soil(new, false);
        if let Some(n) = v["skin"].as_u64() {
            self.skin = n as u8;
            self.recolor();
        }
        if let Some(on) = v["lite"].as_bool() {
            if self.lite != on {
                self.lite = on;
                self.tiles.iter_mut().for_each(|t| t.dirty = true);
            }
        }
        if let Some(on) = v["on"].as_bool() {
            if self.on && !on {
                self.edit(false);
                let now = self.now;
                (0..self.tiles.len()).for_each(|n| self.leave(n, now + n as f64 * 0.04));
                // Спящая сцена уже не рисует уход. Иначе при включении до пробуждения
                // старые карточки останутся в tiles и займут места новых.
                if self.asleep {
                    self.tiles.retain(|t| !t.gone);
                    self.carry = None;
                }
            }
            if !on { self.pending_adds.clear(); }
            self.on = on;
        }
        if self.on && v["list"].is_array() {
            self.list(Slot::list(&v["list"]));
        }
        if self.on {
            for k in v["add"].as_array().map(|l| l.as_slice()).unwrap_or_default() {
                if let Some(kind) = KINDS.into_iter().find(|n| *k == n.id()) {
                    self.request_add(PendingAdd::Manual(kind));
                }
            }
            // A preset is idempotent, including earlier requests still waiting for a monitor.
            for k in v["add-missing"].as_array().map(|l| l.as_slice()).unwrap_or_default() {
                if let Some(kind) = KINDS.into_iter().find(|n| *k == n.id()) {
                    self.request_add(PendingAdd::Missing(kind));
                }
            }
            if !self.pending_adds.is_empty() {
                self.screens();
                self.place_pending();
            }
        }
        if let Some(on) = v["edit"].as_bool() {
            self.edit(on);
        }
        #[cfg(debug_assertions)]
        if v["do"].is_string() {
            self.test(v);
        }
    }

    // ---------- карточки ----------

    /// Список из настроек. Свой же, присланный обратно, ничего не меняет.
    fn list(&mut self, all: Vec<Slot>) {
        self.screens();
        if self.screens.is_empty() {
            // Windows ещё не назвала ни одного экрана: ляжем, когда назовёт, иначе карточки пропали бы, а за ними и память о них
            self.queue = all;
            return;
        }
        for n in 0..self.tiles.len() {
            if all.iter().all(|s| s.id != self.tiles[n].slot.id) {
                self.leave(n, self.now);
            }
        }
        let mut late = 0.0;
        for s in all {
            match self.tiles.iter().position(|t| !t.gone && t.slot.id == s.id) {
                Some(n) if self.tiles[n].slot == s => {}
                Some(n) => {
                    let (was, t) = (self.tiles[n].slot.clone(), &mut self.tiles[n]);
                    t.slot = s;
                    if (was.kind, was.face) != (t.slot.kind, t.slot.face) {
                        t.face.fresh(self.now);
                    }
                    t.dirty = true;
                }
                None => {
                    self.lay_new(s, late);
                    late += 0.08;
                }
            }
        }
        self.arrange();
        self.learn();
    }

    /// Прежние версии помнили только номер экрана: дописываем сам монитор. И строка в журнал: все ли карточки дома.
    fn learn(&mut self) {
        let (mut new, mut away, mut all) = (false, 0, 0);
        for t in self.tiles.iter_mut().filter(|t| !t.gone) {
            let home = t.slot.at.home(&self.screens).map(|(s, _)| s.id.clone());
            (all, away) = (all + 1, away + home.is_none() as u32);
            if let Some(id) = home.filter(|id| t.slot.at.id.is_empty() && !id.is_empty()) {
                (t.slot.at.id, new) = (id, true);
            }
        }
        if self.told != Some((all, away)) && !quiet() {
            self.told = Some((all, away));
            crate::log::note(format!("карточки: {all}, без своего экрана {away}, экранов {}", self.screens.len()));
        }
        if new {
            self.save();
        }
    }

    /// Also respect slots waiting for the monitor list; a removed card isn't live.
    fn has_kind(&self, kind: Kind) -> bool {
        self.tiles.iter().any(|t| !t.gone && t.slot.kind == kind) || self.queue.iter().any(|s| s.kind == kind)
    }

    /// Ручные добавления могут повторяться, а набор учитывает уже ожидающие виды.
    fn request_add(&mut self, request: PendingAdd) {
        let kind = request.kind();
        match request {
            PendingAdd::Missing(_) if self.has_kind(kind) || self.pending_adds.iter().any(|a| a.kind() == kind) => return,
            PendingAdd::Manual(_) if self.pending_adds.iter().filter(|a| matches!(a, PendingAdd::Manual(_))).count() >= MANY => {
                return self.say(json!({"t": "cards", "full": true}));
            }
            _ => {}
        }
        self.pending_adds.push(request);
    }

    /// Не более MANY ручных просьб и KINDS видов набора; места назначаем только после восстановления списка.
    fn place_pending(&mut self) {
        if !self.on || self.screens.is_empty() { return; }
        for request in std::mem::take(&mut self.pending_adds) {
            let kind = request.kind();
            if matches!(request, PendingAdd::Manual(_)) || !self.has_kind(kind) { self.add_here(kind); }
        }
    }

    /// Новая карточка со страницы настроек: сама находит свободное место и ложится сверху.
    fn add_here(&mut self, kind: Kind) {
        let Some(s) = self.screens.first().cloned() else { return };
        let others = self.others(&s.name, usize::MAX);
        // не помещается обычная: ляжет малая
        let spot = [kind.own(), Size::S].into_iter().find_map(|z| Some((z, first(z, &s, &others)?)));
        let (Some((size, at)), true) = (spot, self.tiles.len() < MANY) else { return self.say(json!({"t": "cards", "full": true})) };
        let id = self.tiles.iter().map(|t| t.slot.id + 1).max().unwrap_or(1);
        let late = self.tiles.iter().filter(|t| t.face.since > self.now).count() as f64 * 0.12;
        self.lay_new(Slot { id, kind, size, face: 0, at: Place::pin(at, size, &s) }, late);
        self.arrange();
        self.save();
    }

    fn lay_new(&mut self, slot: Slot, late: f64) {
        let Some(s) = self.screens.first().cloned() else { return };
        let (now, tone) = (self.now, Tone::new(&self.look, self.light));
        let (w, h) = slot.size.wh();
        let mut face = Face::default();
        (face.apart, face.edit) = (true, Tw::at(self.edit.is_some() as u8 as f32));
        let mut t = Tile {
            trap: self.trap(), at: slot.at.on(slot.size, &s), screen: s, x: Spring::at(f32::NAN), y: Spring::at(0.0), w: Spring::at(w), h: Spring::at(h), big: Spring::at(1000.0), tilt: Spring::at(0.0), seen: Tw::at(0.0), room: (w, h),
            face, sheet: None, tone: (tone, tone, Tw::at(1.0)), dirty: true, shown: true, gone: false, brisk: 0.0, painted: -9.0, rolls: false, stamp: Stamp::default(), mood: self.feed.mood(slot.kind), back: None, slot,
        };
        t.enter(now, late, self.still);
        self.tiles.push(t);
        self.looks.push_front(now);
    }

    fn leave(&mut self, n: usize, at: f64) {
        let (still, t) = (self.still, &mut self.tiles[n]);
        if t.gone {
            return;
        }
        t.gone = true;
        t.big.to = 820.0;
        t.seen.go(self.now, 0.0, if still || !t.shown { 0.0 } else { 0.22 }, (at - self.now) as f32, EASE_IN);
        let _ = unsafe { DestroyWindow(t.trap) };
        t.trap = HWND::default();
        if let Some(c) = self.carry.as_mut().filter(|c| c.id == t.slot.id) {
            (c.left, c.seen) = (true, Tw::at(0.0));
        }
    }

    /// Карточки, лежащие на экране `name`, кроме `but`.
    fn others(&self, name: &str, but: usize) -> Vec<R> {
        self.tiles.iter().filter(|t| !t.gone && t.slot.id != but && t.screen.name == name).map(|t| t.area()).collect()
    }

    /// Каждой своё место: экран из памяти, а если он отключён, то же место на главном или свободное, если там занято.
    /// Память при этом не меняется.
    fn arrange(&mut self) {
        let mut busy: Vec<(String, R)> = Vec::new();
        // гости с отключённого экрана ищут место последними
        let mut order: Vec<usize> = (0..self.tiles.len()).filter(|n| !self.tiles[*n].gone).collect();
        order.sort_by_key(|n| self.tiles[*n].slot.at.home(&self.screens).map_or(2, |h| !h.1 as u8));
        for n in order {
            let (slot, size) = (&self.tiles[n].slot, self.tiles[n].slot.size);
            let own = slot.at.home(&self.screens).map(|h| h.0);
            let Some(s) = own.or(self.screens.first()).cloned() else { return };
            let others: Vec<R> = busy.iter().filter(|b| b.0 == s.name).map(|b| b.1).collect();
            let ((w, h), at) = (size.wh(), slot.at.on(size, &s));
            let at = if own.is_some() || clear(r(at.0, at.1, w, h), &others) { at } else { first(size, &s, &others).unwrap_or((EDGE, EDGE)) };
            // экран стал меньше, и двое сошлись на одном месте
            let at = if others.iter().any(|o| o.touches(&r(at.0, at.1, w, h))) { land(at, size, &s, &others) } else { at };
            busy.push((s.name.clone(), r(at.0, at.1, w, h)));
            self.seat(n, s, at);
        }
        if !self.asleep {
            self.stack();
        }
    }

    /// Карточка `n` едет на экран `s` в `at`; ловушка для мыши встаёт туда сразу.
    fn seat(&mut self, n: usize, s: Screen, at: (f32, f32)) {
        let root = self.root;
        let t = &mut self.tiles[n];
        let k = s.scale;
        if t.screen.scale != k {
            // на другом масштабе лист новый, а на глаз размер прежний и плавно доходит до нужного
            t.big.x *= t.screen.scale / k;
            t.dirty = true;
        }
        let (w, h) = t.slot.size.wh();
        (t.x.to, t.y.to) = (((s.x - root.0) as f32 + at.0 * k).round(), ((s.y - root.1) as f32 + at.1 * k).round());
        if (t.w.to, t.h.to) != (w, h) {
            (t.w.to, t.h.to) = (w, h);
            t.room = (t.room.0.max(w), t.room.1.max(h));
            t.dirty = true;
        }
        if t.x.x.is_nan() {
            // новая: появляется на месте, чуть выше
            t.x = Spring::at(t.x.to);
            t.y.x = t.y.to - if self.still { 0.0 } else { 26.0 * k };
        }
        (t.screen, t.at) = (s, at);
        if self.still || !t.shown {
            t.rest();
        }
        shape(t);
    }

    fn trap(&self) -> HWND {
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, CLASS, WS_POPUP, -12000, 0, 10, 10, Some(self.h), None, Some(module.into()), None).unwrap_or_default()
        }
    }

    /// Перечитать экраны. Сцена накрывает их все.
    fn screens(&mut self) {
        #[cfg(test)]
        if let Some(all) = self.screen_override.clone() {
            return self.stand(all);
        }
        let all = if quiet() { if self.screens.is_empty() { aside() } else { return } } else { monitors() };
        self.stand(all);
    }

    fn stand(&mut self, all: Vec<Screen>) {
        if all.is_empty() || all == self.screens {
            return;
        }
        self.screens = all;
        unsafe {
            let n = |i| GetSystemMetrics(i);
            let (mut a, mut b) = ((n(SM_XVIRTUALSCREEN), n(SM_YVIRTUALSCREEN)), (n(SM_XVIRTUALSCREEN) + n(SM_CXVIRTUALSCREEN), n(SM_YVIRTUALSCREEN) + n(SM_CYVIRTUALSCREEN)));
            if quiet() {
                let far = |f: fn(&Screen) -> i32| self.screens.iter().map(f);
                a = (far(|s| s.x).min().unwrap_or(0), far(|s| s.y).min().unwrap_or(0));
                b = (far(|s| s.x + s.w).max().unwrap_or(1), far(|s| s.y + s.h).max().unwrap_or(1));
            }
            // на строчку ниже края: окно во весь экран Windows приняла бы за игру
            let root = (a.0, a.1 + 1);
            let by = ((self.root.0 - root.0) as f32, (self.root.1 - root.1) as f32);
            for t in self.tiles.iter_mut().filter(|t| !t.x.x.is_nan()) {
                (t.x.x, t.y.x) = (t.x.x + by.0, t.y.x + by.1);
            }
            self.root = root;
            let _ = SetWindowPos(self.h, None, root.0, root.1, b.0 - a.0, b.1 - a.1 - 1, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.pace = calm(self.h);
        self.arrange();
        self.looks.push_front(self.now);
        let late = std::mem::take(&mut self.queue);
        if late.is_empty() {
            self.learn();
        } else {
            self.list(late);
        }
    }

    // ---------- сон и пробуждение ----------

    fn drop_gear(&mut self) {
        for t in &mut self.tiles {
            (t.sheet, t.dirty) = (None, true);
            t.face.old = None;
        }
        if let Some(c) = &mut self.carry {
            c.nest = None;
        }
        if let Some(c) = &mut self.feed.cover {
            c.fresh();
        }
        self.feed.icons.fresh();
        self.gear = None;
    }

    /// Прячет всё и отпускает видеокарту: игре память нужнее.
    fn sleep(&mut self) {
        if std::mem::replace(&mut self.asleep, true) {
            return;
        }
        let _ = unsafe { ShowWindow(self.h, SW_HIDE) };
        self.carry = None;
        self.drop_gear();
        EVENTS.with(|q| q.borrow_mut().clear());
        if !self.on {
            self.tiles.clear();
        }
        for t in &mut self.tiles {
            t.shown = false;
            let _ = unsafe { ShowWindow(t.trap, SW_HIDE) };
        }
        self.tell();
    }

    fn rise(&mut self) {
        self.still = still() || self.stiff;
        self.screens();
        self.place_pending();
        self.top = false;
        unsafe {
            // показываем уже внизу: ни на миг поверх чужих окон
            let _ = SetWindowPos(self.h, Some(HWND_BOTTOM), 0, 0, 0, 0, KEEP | SWP_SHOWWINDOW);
        }
        self.stack();
        self.look();
    }

    /// Ловушки сразу над сценой.
    fn stack(&self) {
        for t in self.tiles.iter().filter(|t| !t.gone) {
            unsafe {
                let up = GetWindow(self.h, GW_HWNDPREV).unwrap_or(HWND_TOP);
                if up != t.trap {
                    let _ = SetWindowPos(t.trap, Some(up), 0, 0, 0, 0, KEEP | SWP_SHOWWINDOW);
                } else {
                    let _ = ShowWindow(t.trap, SW_SHOWNOACTIVATE);
                }
            }
        }
    }

    /// Что вокруг: какие карточки видно и не вынес ли Win+D стол вперёд.
    fn look(&mut self) {
        self.looked = self.now;
        self.still = still() || self.stiff;
        if self.gear.as_ref().is_some_and(|g| unsafe { g.stage.CheckDeviceState() }.is_ok_and(|ok| !ok.as_bool())) {
            // драйвер перезапустился: листы пропали
            self.drop_gear();
        }
        // на экране блокировки активного окна нет совсем
        let shut = !quiet() && unsafe { GetForegroundWindow() }.is_invalid();
        if !quiet() {
            self.sink();
        }
        let held = self.carry.as_ref().filter(|c| c.moved && !c.left).map(|c| c.id);
        let (now, long) = (self.now, if self.still { 0.0 } else { 0.35 });
        for t in self.tiles.iter_mut().filter(|t| !t.gone) {
            let id = t.slot.id;
            let seen = held == Some(id) || !shut && if quiet() { !self.blind.contains(&id) } else { open(&t.screen, t.area()) };
            if seen && !t.shown {
                // пока её не видели, время шло: рисуем сразу как есть
                t.dirty = true;
                if t.painted < 0.0 {
                    // положили, пока стол был закрыт: ложится теперь, на глазах
                    t.enter(now, 0.0, self.still);
                } else if t.sheet.is_none() {
                    // вернулись после игры или долгой работы: проступает на своём месте
                    t.seen = Tw::at(0.0);
                    t.seen.go(now, 1.0, long, 0.0, EASE);
                }
            }
            if !seen {
                t.rest();
            }
            t.shown = seen;
        }
        let bare = self.tiles.iter().all(|t| !t.shown);
        self.hidden = bare.then(|| self.hidden.unwrap_or(self.now));
        match self.hidden.map_or(0.0, |t| now - t) {
            // давно никого не видно: видеокарта целиком не нужна
            LONG.. => self.drop_gear(),
            60.0.. => self.gear.iter_mut().for_each(Gear::ease),
            _ => {}
        }
    }

    /// Держится над самым столом и под всеми окнами.
    fn sink(&mut self) {
        unsafe {
            let front = GetForegroundWindow();
            let ahead = !front.is_invalid() && front != self.h && on_desk(front);
            // Win+D выносит стол над обычными окнами, и карточки оказались бы за ним
            let mut desk = None;
            let mut up = GetWindow(self.h, GW_HWNDPREV);
            // порядок окон может смениться посреди обхода: дальше тысячи не ходим
            for _ in 0..1000 {
                let Ok(h) = up else { break };
                if IsWindowVisible(h).as_bool() && on_desk(h) && FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok() {
                    desk = Some(h);
                }
                up = GetWindow(h, GW_HWNDPREV);
            }
            match desk {
                // встаём сразу над ним. Не поверх всех: закрывали бы собой док и островок
                Some(d) => {
                    self.top |= ahead;
                    let _ = SetWindowPos(self.h, Some(GetWindow(d, GW_HWNDPREV).unwrap_or(HWND_TOP)), 0, 0, 0, 0, KEEP);
                }
                None if self.top && !ahead => {
                    self.top = false;
                    let _ = SetWindowPos(self.h, Some(HWND_BOTTOM), 0, 0, 0, 0, KEEP);
                }
                None => return,
            }
        }
        self.stack();
    }

    // ---------- время и кадры ----------

    /// Пометить карточки, для которых прошло время.
    fn clock(&mut self) {
        let now = self.feed.time();
        let unix = unix();
        let secs = |ms: f64| (ms / 1000.0).ceil() as i64;
        for t in &mut self.tiles {
            // Hidden tiles do not draw, but their completed cover transition still expires.
            if t.face.old.is_some() && self.now > t.face.turn + 0.7 {
                t.face.old = None;
            }
            if !t.shown || t.gone {
                continue;
            }
            let stamp = match t.slot.kind {
                Kind::Note if t.slot.face == 1 && self.feed.reminder.is_some() && self.feed.has("jot") => Stamp(now.number() as i64, (now.hour * 60 + now.min) as i64),
                Kind::Clock => Stamp(now.number() as i64, (now.hour * 60 + now.min) as i64),
                Kind::Month => Stamp(now.number() as i64, 0),
                Kind::Sky if t.slot.face == 1 => Stamp(self.feed.sky().and_then(|n| n.forecast_start(unix)).map_or(-1, i64::from), 0),
                Kind::Sky => Stamp(self.feed.sky().is_some() as i64, now.hour as i64),
                Kind::Tune if t.slot.size != Size::S => Stamp(self.feed.song.as_ref().map_or(0, |s| s.place(unix) as i64), 0),
                Kind::Focus => Stamp(self.feed.timer.map_or(-1, |w| secs(w.left(unix).max(0.0))), 0),
                _ => t.stamp,
            };
            if stamp != t.stamp {
                (t.stamp, t.dirty) = (stamp, true);
            }
            if t.back.is_some_and(|b| self.now >= b) {
                t.back = None;
                (t.face.by, t.face.day, t.face.app) = (0, None, None);
                (t.face.turn, t.dirty) = (self.now, true);
            }
        }
    }

    /// Записи об играх и программах: читаем, пока их карточка на виду, а нет карточки, и в памяти их нет.
    fn records(&mut self) {
        let mut want = Vec::new();
        for (n, kind) in [Kind::Games, Kind::Hours].into_iter().enumerate() {
            let own = |t: &&Tile| t.slot.kind == kind && !t.gone;
            if !self.tiles.iter().any(|t| own(&t)) {
                if self.read[n] > NEVER {
                    self.read[n] = NEVER;
                    self.feed.spent[n].clear();
                    let left = &self.feed.spent[1 - n];
                    self.feed.icons.keep(|p| left.iter().any(|s| s.path == p));
                    self.asked.retain(|p, _| left.iter().any(|s| s.path == *p));
                }
                continue;
            }
            if self.now - self.read[n] < AGAIN || !self.feed.has(kind.id()) || !self.tiles.iter().any(|t| own(&t) && t.shown) {
                continue;
            }
            self.read[n] = self.now;
            let (new, same) = spent::renew(&self.feed.spent[n], spent::read(kind, self.feed.time().number()));
            if new != self.feed.spent[n] {
                self.feed.spent[n] = new;
                if !same {
                    // номера строк теперь другие
                    self.tiles.iter_mut().filter(|t| t.slot.kind == kind).for_each(|t| t.face.rows.clear());
                }
                self.soil(bit(kind), false);
            }
            want.extend(spent::bare(&self.feed, n));
        }
        // за всеми сразу одним потоком: двум рядом Windows отвечает отказом. Программу могли и удалить, поэтому спрашиваем трижды и отстаём
        want.sort();
        want.dedup();
        want.retain(|p| self.asked.get(p).is_none_or(|n| *n < 3));
        if !want.is_empty() {
            want.iter().for_each(|p| *self.asked.entry(p.clone()).or_default() += 1);
            icons("card icons", 64, want, |path, pic| hand(In::Icon(path, pic), true));
        }
    }

    /// Двигает и рисует всё, что пора. Ответ: когда прийти снова.
    fn step(&mut self, dt: f32) -> Result<Next> {
        let now = self.now;
        // карточку убрали прямо из руки: и место под неё больше ни к чему
        if self.carry.as_ref().is_some_and(|c| !self.tiles.iter().any(|t| t.slot.id == c.id && (t.shown || t.gone))) {
            self.carry = None;
        }
        if self.tiles.iter().all(|t| !t.shown && !t.gone) {
            if let Some(g) = self.gear.as_ref().filter(|g| g.pile.stale.take()) {
                unsafe { g.stage.Commit()? };
            }
            return Ok(Next::Sleep(self.wait()));
        }
        if self.gear.is_none() {
            if now - self.failed < 2.0 {
                return Ok(Next::Sleep(500));
            }
            self.gear = Some(Gear::new(self.h)?);
        }
        let mut level = None;
        if self.wants.0 {
            level = Some(crate::sys::LEVEL.load(Ordering::Relaxed) as f32);
        }
        let (mut glides, mut brisk, mut lazy, mut fresh) = (false, false, false, false);
        let force = self.look.moves;
        for n in 0..self.tiles.len() {
            let t = &mut self.tiles[n];
            if !t.shown && !t.gone {
                continue;
            }
            let held = self.carry.as_ref().is_some_and(|c| c.moved && !c.left && c.id == t.slot.id);
            // пока карточка ждёт своей очереди появиться, пружины стоят
            if t.seen.x(now) > 0.0 || t.gone {
                let grows = t.w.to * t.h.to >= t.w.x * t.h.x;
                let place = if held { CARRY } else { force[0] };
                let mut busy = t.x.go(dt, place) | t.y.go(dt, place) | t.big.go(dt, force[0]) | t.tilt.go(dt, (240.0, 22.0));
                let sizes = t.w.go(dt, force[!grows as usize]) | t.h.go(dt, force[!grows as usize]);
                if sizes {
                    t.dirty = true;
                    busy = true;
                } else if t.room != (t.w.to, t.h.to) {
                    // доехала: лист снова точно по размеру
                    t.room = (t.w.to, t.h.to);
                    t.dirty = true;
                }
                glides |= busy;
            }
            glides |= t.seen.busy(now);
            let hurry = now < t.brisk;
            // сама карточка едет с частотой экрана, а содержимому внутри столько не нужно
            if t.dirty || t.rolls && now - t.painted >= if hurry { 0.011 } else { 0.026 } {
                self.paint(n)?;
                fresh = true;
            }
            let rolls = self.tiles[n].rolls;
            (brisk, lazy) = (brisk || rolls && hurry, lazy || rolls && !hurry);
            let ears = self.ears(n, level)?;
            (fresh, lazy) = (fresh | ears, lazy | ears);
            let t = &mut self.tiles[n];
            let air = t.air();
            let k = t.screen.scale;
            if let Some(s) = &mut t.sheet {
                fresh |= s.put((t.x.x, t.y.x), air, (t.w.x * k / 2.0, t.h.x * k / 2.0), t.big.x / 1000.0, t.tilt.x / 100.0, t.seen.x(now))?;
            }
        }
        glides |= self.nest(dt, &mut fresh)?;
        self.tiles.retain(|t| !(t.gone && !t.seen.busy(now) && t.seen.x(now) <= 0.0));
        fresh |= self.gear.as_ref().is_some_and(|g| g.pile.stale.take());
        if fresh {
            #[cfg(debug_assertions)]
            {
                self.count[3] += 1;
            }
            if let Some(g) = &self.gear {
                unsafe { g.stage.Commit()? };
            }
        }
        if glides {
            return Ok(Next::Frames(1));
        }
        if brisk {
            return Ok(Next::Frames(self.pace));
        }
        // полоскам звука и показаниям хватает тридцати кадров в секунду
        if lazy || self.wants.0 {
            return Ok(Next::Frames(self.pace * 2));
        }
        // все карточки дотаяли: спрятать окно можно сразу
        Ok(Next::Sleep(if self.tiles.is_empty() { 0 } else { self.wait() }))
    }

    /// Сколько миллисекунд до ближайшего дела.
    fn wait(&self) -> u32 {
        let now = self.now;
        let mut to = f64::MAX;
        let mut by = |s: f64| to = to.min(s.max(0.0));
        self.looks.iter().for_each(|t| by(t - now));
        self.edit.iter().for_each(|t| by(t - now));
        if self.top || self.tiles.iter().any(|t| !t.shown) {
            by(self.looked + PEEK - now);
        }
        let unix = unix();
        for t in self.tiles.iter().filter(|t| t.shown && !t.gone) {
            t.back.iter().for_each(|b| by(b - now));
            match t.slot.kind {
                Kind::Note if t.slot.face == 1 && self.feed.reminder.is_some() && self.feed.has("jot") => by((60_000.0 - unix.rem_euclid(60_000.0)) / 1000.0 + 0.01),
                Kind::Clock | Kind::Month | Kind::Sky => by((60_000.0 - unix.rem_euclid(60_000.0)) / 1000.0 + 0.01),
                Kind::Tune if t.slot.size != Size::S => self.feed.song.iter().filter(|s| s.playing && s.place(unix) < s.dur).for_each(|s| by(1.005 - s.place(unix).fract())),
                Kind::Focus => self.feed.timer.iter().filter(|t| t.paused.is_none() && t.left(unix) > 0.0).for_each(|t| by((t.left(unix) / 1000.0).fract() + 0.005)),
                Kind::Games | Kind::Hours if self.feed.has(t.slot.kind.id()) => by(self.read[spent::place(t.slot.kind).unwrap_or(0)] + AGAIN - now),
                _ => {}
            }
        }
        if to == f64::MAX { u32::MAX } else { (to * 1000.0) as u32 + 1 }
    }

    /// Карточка `n` заново на своём листе.
    fn paint(&mut self, n: usize) -> Result<()> {
        let Some(g) = &mut self.gear else { return Ok(()) };
        let t = &mut self.tiles[n];
        let k = t.screen.scale;
        let air = t.air();
        let size = ((t.room.0 * k + air * 2.0).ceil() as u32, (t.room.1 * k + air * 2.0).ceil() as u32);
        let p = g.paint(k, size)?;
        p.plain = self.lite;
        p.begin();
        let air = air / k;
        let shell = r(air, air, t.w.x, t.h.x);
        let (w, h) = t.slot.size.wh();
        let a = r(shell.mid().0 - w / 2.0, shell.mid().1 - h / 2.0, w, h);
        let tone = t.tone.0.blend(&t.tone.1, t.tone.2.x(self.now));
        t.face.draw(&mut Pen { p, f: &mut self.feed, t: tone, now: self.now, still: self.still, size: t.slot.size, face: t.slot.face, a, shell }, t.slot.kind);
        p.end()?;
        if t.sheet.as_ref().is_none_or(|s| s.size != size || s.scale != k) {
            t.sheet = Some(g.sheet(size, k, true)?);
        }
        if let Some(s) = &t.sheet {
            g.lay(k, &s.face, size)?;
        }
        (t.dirty, t.painted, t.rolls) = (false, self.now, t.face.busy(self.now) || t.tone.2.busy(self.now));
        #[cfg(debug_assertions)]
        {
            self.count[1] += 1;
        }
        Ok(())
    }

    /// Полоски звука своим маленьким листом. Ответ: сменились.
    fn ears(&mut self, n: usize, level: Option<f32>) -> Result<bool> {
        let (Some(g), t) = (&mut self.gear, &mut self.tiles[n]) else { return Ok(false) };
        if t.slot.kind != Kind::Tune {
            return Ok(false);
        }
        let was = t.face.bars;
        t.face.hear(level.unwrap_or(0.0), self.now);
        let quiet = was.iter().zip(&t.face.bars).all(|(a, b)| (a - b).abs() < 0.004);
        let Some(sheet) = &mut t.sheet else { return Ok(false) };
        let Some(own) = t.face.strip else {
            if let Some((_, v, ..)) = sheet.strip.take() {
                unsafe { sheet.visual.RemoveVisual(&v)? };
                return Ok(true);
            }
            return Ok(false);
        };
        if quiet && sheet.strip.as_ref().is_some_and(|s| s.3 == Some(own)) {
            return Ok(false);
        }
        let k = sheet.scale;
        let side = (26.0 * k).ceil() as u32;
        // угол листа на целом пикселе, доля остаётся рисунку
        let at = (((own.x - 3.0) * k).floor(), ((own.y - 13.0) * k).floor());
        let p = g.paint(k, (side, side))?;
        p.begin();
        strip(p, &t.face.bars, Strip { x: own.x - at.0 / k, y: own.y - at.1 / k, ..own });
        p.end()?;
        if sheet.strip.is_none() {
            let (face, visual) = (g.surface((side, side))?, unsafe { g.stage.CreateVisual()? });
            unsafe {
                visual.SetContent(&face)?;
                sheet.visual.AddVisual(&visual, false, None)?;
            }
            sheet.strip = Some((face, visual, side, None));
        }
        if let Some((face, visual, side, had)) = &mut sheet.strip {
            unsafe {
                visual.SetOffsetX2(at.0)?;
                visual.SetOffsetY2(at.1)?;
            }
            g.lay(k, face, (*side, *side))?;
            *had = Some(own);
        }
        #[cfg(debug_assertions)]
        {
            self.count[2] += 1;
        }
        Ok(true)
    }

    /// Место, куда ляжет карточка, которую несут. Ответ: ещё движется.
    fn nest(&mut self, dt: f32, fresh: &mut bool) -> Result<bool> {
        let (now, still, light) = (self.now, self.still, self.light);
        let (Some(c), Some(g)) = (&mut self.carry, &mut self.gear) else { return Ok(false) };
        let Some((s, at)) = c.to.clone() else { return Ok(false) };
        if c.left && !c.seen.busy(now) {
            self.carry = None;
            return Ok(false);
        }
        let Some(t) = self.tiles.iter().find(|t| t.slot.id == c.id) else { return Ok(false) };
        let (w, h) = t.slot.size.wh();
        let k = s.scale;
        let size = ((w * k).round() as u32, (h * k).round() as u32);
        if c.nest.as_ref().is_none_or(|n| n.size != size) {
            let p = g.paint(k, size)?;
            p.begin();
            nest(p, r(0.0, 0.0, w, h), &Tone::new(&self.look, light));
            p.end()?;
            let sheet = g.sheet(size, k, false)?;
            g.lay(k, &sheet.face, size)?;
            c.nest = Some(sheet);
        }
        let to = (((s.x - self.root.0) as f32 + at.0 * k).round(), ((s.y - self.root.1) as f32 + at.1 * k).round());
        (c.x.to, c.y.to) = to;
        if still || c.x.x.is_nan() {
            (c.x, c.y) = (Spring::at(to.0), Spring::at(to.1));
        }
        let busy = c.x.go(dt, (520.0, 40.0)) | c.y.go(dt, (520.0, 40.0)) | c.seen.busy(now);
        if let Some(n) = &mut c.nest {
            *fresh |= n.put((c.x.x, c.y.x), 0.0, (w * k / 2.0, h * k / 2.0), 1.0, 0.0, c.seen.x(now))?;
        }
        Ok(busy)
    }

    // ---------- мышь ----------

    fn edit(&mut self, on: bool) {
        let to = on && self.on;
        if to != self.edit.is_some() {
            let (now, still) = (self.now, self.still);
            for t in &mut self.tiles {
                t.face.edit.go(now, to as u8 as f32, if still { 0.0 } else { 0.3 }, 0.0, EASE);
                (t.dirty, t.brisk) = (true, now + 0.5);
            }
            // щелчок мимо карточек заканчивает правку, поэтому на это время мышь ловит вся сцена
            unsafe {
                let was = GetWindowLongPtrW(self.h, GWL_EXSTYLE);
                let bit = WS_EX_TRANSPARENT.0 as isize;
                SetWindowLongPtrW(self.h, GWL_EXSTYLE, if to { was & !bit } else { was | bit });
            }
            self.say(json!({"t": "cards", "edit": to}));
        }
        self.edit = to.then_some(self.now + EDIT);
    }

    fn event(&mut self, e: Ev) {
        let find = |d: &Desk, h: isize| d.tiles.iter().position(|t| !t.gone && t.trap.0 as isize == h);
        if self.edit.is_some() && !matches!(e, Ev::Around | Ev::Screens) {
            self.edit = Some(self.now + EDIT);
        }
        match e {
            Ev::Around => self.looks.extend([0.04, 0.4, 1.2].map(|s| self.now + s)),
            Ev::Screens => {
                self.screens();
                self.place_pending();
                self.recolor();
                self.looks.push_back(self.now + 0.4);
            }
            Ev::Aside => self.edit(false),
            Ev::Move(h, at) => {
                if self.carry.as_ref().is_some_and(|c| !c.left) {
                    self.carried(at);
                } else if let Some(n) = find(self, h) {
                    self.hover(n, Some(at));
                }
            }
            Ev::Leave(h) => {
                if let Some(n) = find(self, h) {
                    self.hover(n, None);
                }
            }
            Ev::Down(h, at) => {
                if let Some(n) = find(self, h) {
                    self.down(n, at);
                }
            }
            Ev::Up(at) => self.up(at),
            Ev::Lost => {
                // мышь забрали: карточка ложится, где была, а кнопка не нажата
                self.tiles.iter_mut().for_each(|t| t.dirty |= t.face.ui.held.take().is_some());
                self.dropped();
            }
            Ev::Right(h) => {
                if find(self, h).is_some() {
                    self.edit(self.edit.is_none());
                }
            }
            Ev::Wheel(h, by) => {
                if let Some(n) = find(self, h) {
                    self.wheel(n, by);
                }
            }
        }
    }

    fn hover(&mut self, n: usize, at: Option<(i32, i32)>) {
        let (root, edit) = (self.root, self.edit.is_some());
        let t = &mut self.tiles[n];
        let over = at.and_then(|at| t.face.ui.at(t.point(root, at), false)).map(|h| h.1);
        HAND.set(if over.is_some() { IDC_HAND } else if edit { IDC_SIZEALL } else { IDC_ARROW });
        if t.face.ui.over != over {
            t.face.ui.over = over;
            (t.dirty, t.brisk) = (true, self.now + 0.5);
        }
    }

    fn down(&mut self, n: usize, at: (i32, i32)) {
        self.hover(n, Some(at));
        let t = &mut self.tiles[n];
        if t.face.ui.over.is_some() {
            t.face.ui.held = t.face.ui.over;
            (t.dirty, t.brisk) = (true, self.now + 0.5);
            return;
        }
        let grab = ((at.0 - self.root.0) as f32 - t.x.x, (at.1 - self.root.1) as f32 - t.y.x);
        self.carry = Some(Hold { id: t.slot.id, from: at, grab, mouse: at, moved: false, to: None, nest: None, x: Spring::at(f32::NAN), y: Spring::at(0.0), seen: Tw::at(0.0), left: false });
    }

    /// Курсор ведёт карточку.
    fn carried(&mut self, at: (i32, i32)) {
        let (root, now, still) = (self.root, self.now, self.still);
        let Some(c) = &mut self.carry else { return };
        let Some(n) = self.tiles.iter().position(|t| t.slot.id == c.id) else { return };
        let k = self.tiles[n].screen.scale;
        if !c.moved {
            if ((at.0 - c.from.0) as f32).hypot((at.1 - c.from.1) as f32) < 6.0 * k {
                return;
            }
            c.moved = true;
            c.seen.go(now, 1.0, if still { 0.0 } else { 0.2 }, 0.0, EASE);
            let t = &mut self.tiles[n];
            t.big.to = 1045.0;
            // та, что в руке, поверх остальных
            if let (Some(g), Some(s)) = (&self.gear, &t.sheet) {
                unsafe {
                    let _ = g.pile.root.RemoveVisual(&s.visual);
                    let _ = g.pile.root.AddVisual(&s.visual, false, None);
                }
            }
        }
        let by = (at.0 - c.mouse.0) as f32 / k;
        c.mouse = at;
        let t = &mut self.tiles[n];
        (t.x.to, t.y.to) = ((at.0 - root.0) as f32 - c.grab.0, (at.1 - root.1) as f32 - c.grab.1);
        // едет вбок: чуть отстаёт низом, как листок
        t.tilt.to = if still { 0.0 } else { (by * 22.0).clamp(-260.0, 260.0) };
        if still {
            t.rest();
        }
        // ляжет на тот экран, где её середина
        let (w, h) = t.slot.size.wh();
        let mid = (at.0 + ((w * k / 2.0) - c.grab.0) as i32, at.1 + ((h * k / 2.0) - c.grab.1) as i32);
        let s = self.screens.iter().find(|s| s.has(mid.0, mid.1)).or_else(|| self.screens.iter().find(|s| s.has(at.0, at.1))).unwrap_or(&t.screen).clone();
        let own = ((mid.0 - s.x) as f32 / s.scale - w / 2.0, (mid.1 - s.y) as f32 / s.scale - h / 2.0);
        let (id, size) = (t.slot.id, t.slot.size);
        let to = land(own, size, &s, &self.others(&s.name, id));
        if let Some(c) = &mut self.carry {
            c.to = Some((s, to));
        }
    }

    fn up(&mut self, at: (i32, i32)) {
        let root = self.root;
        if let Some(n) = self.tiles.iter().position(|t| t.face.ui.held.is_some()) {
            let t = &mut self.tiles[n];
            let held = t.face.ui.held.take();
            let hit = t.face.ui.at(t.point(root, at), false);
            (t.dirty, t.brisk) = (true, self.now + 0.6);
            if let Some((a, k, _)) = hit.filter(|h| Some(h.1) == held) {
                let part = ((t.point(root, at).0 - a.x) / a.w).clamp(0.0, 1.0);
                self.click(n, k.1, k.2, part);
            }
            return;
        }
        if self.carry.as_ref().is_some_and(|c| !c.moved) {
            let id = self.carry.take().map(|c| c.id);
            // простой щелчок по карточке открывает её страницу в островке
            let kind = self.tiles.iter().find(|t| Some(t.slot.id) == id).map(|t| t.slot.kind);
            if let (Some(kind), None) = (kind, self.edit) {
                if let Some(tab) = page(kind) {
                    self.say(json!({"t": "cards", "do": "open", "tab": tab}));
                }
            }
            return;
        }
        self.dropped();
    }

    /// Отпустили: карточка ложится в своё гнездо.
    fn dropped(&mut self) {
        let Some(c) = &mut self.carry else { return };
        if c.left {
            return;
        }
        let (id, to) = (c.id, c.to.clone());
        c.left = true;
        c.seen.go(self.now, 0.0, if self.still { 0.0 } else { 0.25 }, 0.0, EASE);
        let (Some((s, at)), Some(n)) = (to, self.tiles.iter().position(|t| t.slot.id == id)) else {
            self.carry = None;
            return;
        };
        let t = &mut self.tiles[n];
        (t.big.to, t.tilt.to) = (1000.0, 0.0);
        t.slot.at = Place::pin(at, t.slot.size, &s);
        self.seat(n, s, at);
        self.looks.push_back(self.now + 0.3);
        self.save();
    }

    fn wheel(&mut self, n: usize, by: f32) {
        let t = &mut self.tiles[n];
        // с тачпада щелчки приходят дробными и подряд: месяц за раз
        if t.slot.kind == Kind::Month && self.edit.is_none() && by.abs() > 0.2 && self.now - t.face.turn > 0.16 {
            self.click(n, "moon", (by < 0.0) as usize, 0.0);
        }
    }

    fn click(&mut self, n: usize, name: &'static str, num: usize, part: f32) {
        let now = self.now;
        let t = &mut self.tiles[n];
        let kind = t.slot.kind;
        match (name, kind) {
            ("drop", _) => {
                self.leave(n, now);
                if self.tiles.iter().all(|t| t.gone) {
                    self.edit(false);
                }
                self.save();
            }
            ("done", _) => self.edit(false),
            ("size", _) => self.resize(n, grid::SIZES[num.min(2)]),
            ("face", _) => {
                t.slot.face = (t.slot.face + 1) % kind.faces();
                t.face.fresh(now);
                self.save();
            }
            ("moon", _) => {
                t.face.by = (t.face.by + if num == 1 { 1 } else { -1 }).clamp(-120, 120);
                (t.face.turn, t.dirty, t.brisk) = (now, true, now + 0.7);
                t.back = (t.face.by != 0).then_some(now + 25.0);
            }
            ("day" | "app", _) => {
                let Some(which) = spent::place(kind) else { return };
                t.face.choose(name, num, &self.feed.spent[which]);
                (t.face.turn, t.dirty, t.brisk) = (now, true, now + 0.7);
                // на минуту: потом снова общее число
                t.back = (t.face.day.is_some() || t.face.app.is_some()).then_some(now + 60.0);
            }
            ("span", _) => {
                t.slot.face = num.min(1) as u8;
                (t.face.day, t.face.turn, t.dirty, t.brisk) = (None, now, true, now + 0.7);
                self.save();
            }
            ("next", Kind::Note) => {
                t.face.note = (t.face.note + 1) % self.feed.notes.len().max(1);
                t.face.turn = now;
            }
            ("tick", _) => {
                // галочка ставится сразу, а островок пришлёт новый порядок дел
                if let Some(d) = self.feed.notes.iter_mut().find(|d| d.id == num) {
                    d.done = !d.done;
                }
                self.tiles.iter_mut().filter(|t| t.slot.kind == Kind::Note).for_each(|t| t.dirty = true);
                self.say(json!({"t": "cards", "do": "tick", "n": num}));
            }
            ("toggle" | "prev" | "next", _) => self.say(json!({"t": "media", "do": name})),
            ("way", _) => {
                let Some(s) = self.feed.song.as_mut().filter(|s| s.dur > 0.0) else { return };
                let to = s.dur * part as f64;
                s.rebase(to, unix());
                self.say(json!({"t": "media", "do": "seek", "to": to}));
            }
            ("start" | "pause" | "end", _) => self.say(json!({"t": "cards", "do": "focus", "name": name})),
            _ => {
                if let Some(id) = name.strip_prefix("open-") {
                    self.say(json!({"t": "cards", "do": "open", "tab": id, "new": id == "jot"}));
                } else if let Some(id) = name.strip_prefix("turn-") {
                    self.say(json!({"t": "cards", "do": "turn", "id": id}));
                }
            }
        }
    }

    /// Другой размер: растёт от своего угла, а если там тесно, встаёт рядом.
    fn resize(&mut self, n: usize, size: Size) {
        let t = &self.tiles[n];
        if t.slot.size == size {
            return;
        }
        let (s, id) = (t.screen.clone(), t.slot.id);
        // угол, ближний к краю экрана, остаётся на месте
        let near = Place::pin(t.at, t.slot.size, &s).on(size, &s);
        let (w, h) = size.wh();
        let others = self.others(&s.name, id);
        let at = if others.iter().any(|o| o.touches(&r(near.0, near.1, w, h))) { land(near, size, &s, &others) } else { near };
        let t = &mut self.tiles[n];
        t.slot.size = size;
        t.slot.at = Place::pin(at, size, &s);
        t.brisk = self.now + 1.0;
        t.face.fresh(self.now);
        self.seat(n, s, at);
        self.save();
    }
}

/// Проверки: просьбы приходят в WM_COPYDATA, ответ ложится в файл.
#[cfg(debug_assertions)]
impl Desk {
    fn test(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        let id = v["id"].as_u64().unwrap_or(0) as usize;
        let tile = self.tiles.iter().position(|t| !t.gone && t.slot.id == id);
        // точка на карточке, в её точках
        let spot = |d: &Desk, x: f32, y: f32| tile.map(|n| (d.root.0 + (d.tiles[n].x.x + x * d.tiles[n].screen.scale) as i32, d.root.1 + (d.tiles[n].y.x + y * d.tiles[n].screen.scale) as i32));
        match v["do"].as_str().unwrap_or("") {
            "feed" => self.feel(&v["m"], self.now),
            "art" => self.dressed(v["url"].as_str().and_then(Cover::open)),
            "covered" => {
                self.covered = v["v"] == true;
                self.looks.push_back(self.now);
            }
            "blind" => {
                self.blind = v["ids"].as_array().map(|l| l.iter().filter_map(|i| Some(i.as_u64()? as usize)).collect()).unwrap_or_default();
                self.looks.push_front(self.now);
            }
            "stiff" => {
                self.stiff = v["v"] == true;
                self.looks.push_front(self.now);
            }
            "time" => {
                self.feed.fixed = v["v"].as_str().and_then(crate::bar::when::Moment::of);
            }
            "lvl" => crate::sys::LEVEL.store(n("v") as i32, Ordering::Relaxed),
            "screens" => {
                let all = v["all"].as_array().map(|l| l.as_slice()).unwrap_or_default();
                let i = |s: &Value, k: &str| s[k].as_i64().unwrap_or(0) as i32;
                self.stand(all.iter().map(|s| Screen { name: s["name"].as_str().unwrap_or("").into(), id: s["id"].as_str().unwrap_or("").into(), x: i(s, "x"), y: i(s, "y"), w: i(s, "w"), h: i(s, "h"), scale: s["scale"].as_f64().unwrap_or(1.0) as f32 }).collect());
            }
            "over" => {
                if let (Some(n), Some(at)) = (tile, spot(self, n("x"), n("y"))) {
                    self.hover(n, Some(at));
                }
            }
            // нажать в точке карточки, повести на столько пикселей, отпустить
            "down" => {
                if let (Some(n), Some(at)) = (tile, spot(self, n("x"), n("y"))) {
                    self.down(n, at);
                }
            }
            "move" | "up" => {
                let Some(from) = self.carry.as_ref().map(|c| c.from) else { return };
                let at = (from.0 + n("x") as i32, from.1 + n("y") as i32);
                self.carried(at);
                if v["do"] == "up" {
                    self.up(at);
                }
            }
            // нажать и отпустить кнопку по имени
            "tap" => {
                let Some(i) = tile else { return };
                let k = self.tiles[i].face.ui.hits.iter().rev().find(|h| v["key"] == h.1 .1 && h.1 .2 == v["n"].as_u64().unwrap_or(0) as usize).map(|h| h.0);
                let (Some(a), air) = (k, self.tiles[i].air() / self.tiles[i].screen.scale) else { return };
                let part = v["at"].as_f64().unwrap_or(0.5) as f32;
                let Some(at) = spot(self, a.x + a.w * part - air, a.mid().1 - air) else { return };
                self.down(i, at);
                self.up(at);
            }
            "right" => self.edit(self.edit.is_none()),
            // снимкам: одноцветный лист под карточками вместо рабочего стола
            "back" => {
                if let Some(g) = &mut self.gear {
                    let _ = (|| -> Result<()> {
                        let p = g.paint(1.0, (8, 8))?;
                        p.begin();
                        p.fill(r(0.0, 0.0, 8.0, 8.0), 0.0, v["c"].as_u64().unwrap_or(0) as C);
                        p.end()?;
                        let mut s = g.sheet((8, 8), 1.0, false)?;
                        g.lay(1.0, &s.face, (8, 8))?;
                        s.put((0.0, 0.0), 0.0, (0.0, 0.0), 1000.0, 0.0, 1.0)?;
                        std::mem::forget(s);
                        unsafe { g.stage.Commit() }
                    })();
                }
            }
            "wheel" => {
                if let Some(i) = tile {
                    self.wheel(i, n("by"));
                }
            }
            "reset" => {
                self.sent.clear();
                self.count = [0; 4];
            }
            "quit" => INBOX.lock().unwrap().push_back(In::Close),
            _ => {}
        }
        let Some(to) = v["say"].as_str() else { return };
        let rect = |h: HWND| {
            let mut a = RECT::default();
            let _ = unsafe { GetWindowRect(h, &mut a) };
            json!([a.left, a.top, a.right, a.bottom])
        };
        // под точкой рядом с карточкой её ловушки быть не должно, а под серединой должна
        let under = |x: i32, y: i32| unsafe { WindowFromPoint(POINT { x, y }) };
        let tiles: Vec<Value> = self.tiles.iter().map(|t| {
            let mut a = RECT::default();
            let _ = unsafe { GetWindowRect(t.trap, &mut a) };
            let mut one = json!({"id": t.slot.id, "kind": t.slot.kind.id(), "size": t.slot.size as u8, "face": t.slot.face, "screen": t.screen.name, "at": [t.at.0, t.at.1], "px": [t.x.x + self.root.0 as f32, t.y.x + self.root.1 as f32],
                "wh": [t.w.x, t.h.x], "big": t.big.x, "seen": t.seen.x(self.now), "shown": t.shown, "gone": t.gone, "trap": rect(t.trap), "catch": under((a.left + a.right) / 2, (a.top + a.bottom) / 2) == t.trap, "corner": under(a.left + 1, a.top + 1) == t.trap});
            one["sheet"] = json!(t.sheet.as_ref().map(|s| [s.size.0, s.size.1]));
            one["by"] = json!(t.face.by);
            one["pick"] = json!([t.face.day, t.face.app]);
            one["icons"] = json!(spent::place(t.slot.kind).map(|n| spent::bare(&self.feed, n).len()));
            one["bars"] = json!(t.face.bars);
            one["cover_old"] = json!(t.face.old.is_some());
            // обои и питомец должны принимать карточку за рабочий стол
            one["desk"] = json!(on_desk(under((a.left + a.right) / 2, (a.top + a.bottom) / 2)));
            one["hits"] = t.face.ui.hits.iter().map(|h| json!([h.1 .1, h.1 .2])).collect();
            one
        }).collect();
        let all = json!({"tiles": tiles, "count": self.count, "sent": self.sent, "edit": self.edit.is_some(), "asleep": self.asleep, "gear": self.gear.is_some(), "paints": self.gear.as_ref().map_or(0, |g| g.paints.len()), "sheets": self.gear.as_ref().map_or(0, |g| g.pile.count.get()), "moving": self.moving,
            "wants": [self.wants.0, self.wants.1, self.wants.2], "nest": self.carry.as_ref().and_then(|c| c.to.as_ref()).map(|t| json!([t.0.name, t.1 .0, t.1 .1])), "root": [self.root.0, self.root.1], "light": self.light, "scene": rect(self.h), "wait": self.wait(),
            "load": self.feed.load, "network_sample": self.feed.net.is_some(), "timer": self.feed.timer.is_some(), "notes": self.feed.notes.len(), "reminder": self.feed.reminder.as_ref().map(|n| json!({"at": n.at, "chars": n.text.chars().count()})), "aside": on_desk(under(self.root.0 + 3, self.root.1 + 3)),
            "visible": unsafe { IsWindowVisible(self.h).as_bool() }, "clicks": unsafe { GetWindowLongPtrW(self.h, GWL_EXSTYLE) } & WS_EX_TRANSPARENT.0 as isize == 0, "songs": self.feed.song.as_ref().map(|s| s.place(unix()))});
        let _ = std::fs::write(to, all.to_string());
    }
}

/// Проверка: одни карточки без остального островка. С `OSTROVOK_QUIET` за краем экрана.
#[cfg(debug_assertions)]
pub fn serve() {
    let mut all = None;
    Host::hang(&mut all, &json!({"on": true, "list": []}), false, |_| {});
    while LIVE.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Страница островка о том же, что и карточка.
fn page(k: Kind) -> Option<&'static str> {
    Some(match k {
        Kind::Sky => "sky",
        Kind::Tune => "tune",
        Kind::Note => "jot",
        Kind::Focus => "focus",
        Kind::Games => "games",
        Kind::Hours => "hours",
        _ => return None,
    })
}

/// Ловушка для мыши встаёт на место карточки и принимает её форму.
fn shape(t: &Tile) {
    if t.trap.is_invalid() {
        return;
    }
    let k = t.screen.scale;
    let (w, h) = t.slot.size.wh();
    let (x, y) = (t.screen.x + (t.at.0 * k).round() as i32, t.screen.y + (t.at.1 * k).round() as i32);
    let (w, h, d) = ((w * k).round() as i32, (h * k).round() as i32, (t.tone.1.round * k * 2.0) as i32);
    unsafe {
        let _ = SetWindowPos(t.trap, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        // окно забирает форму себе, удалять её не нужно
        SetWindowRgn(t.trap, Some(CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)), false);
    }
}

/// Видно ли стол там, где лежит карточка: хватит середины или одного из углов.
fn open(s: &Screen, a: R) -> bool {
    [(0.5, 0.5), (0.12, 0.12), (0.88, 0.12), (0.12, 0.88), (0.88, 0.88)].into_iter().any(|(x, y)| {
        let at = POINT { x: s.x + ((a.x + a.w * x) * s.scale) as i32, y: s.y + ((a.y + a.h * y) * s.scale) as i32 };
        on_desk(unsafe { WindowFromPoint(at) })
    })
}

/// Все экраны, главный первым.
fn monitors() -> Vec<Screen> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        let all = &mut *(to.0 as *mut Vec<(bool, Screen)>);
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut i.monitorInfo).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let (a, name) = (i.monitorInfo.rcWork, String::from_utf16_lossy(&i.szDevice));
            let name = name.trim_end_matches('\0').to_string();
            all.push((i.monitorInfo.dwFlags & 1 == 1, Screen { id: crate::sys::panel(&name), name, x: a.left, y: a.top, w: a.right - a.left, h: a.bottom - a.top, scale: x as f32 / 96.0 }));
        }
        true.into()
    }
    let mut all: Vec<(bool, Screen)> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut all as *mut _ as isize)) };
    all.sort_by_key(|s| !s.0);
    all.into_iter().map(|s| s.1).collect()
}

/// Экран для проверок: за краем настоящих и в стороне от остальных наших окон, которые в это же время проверяют рядом.
fn aside() -> Vec<Screen> {
    let scale = std::env::var("OSTROVOK_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    vec![Screen { name: "A".into(), id: String::new(), x: -12000, y: 0, w: 1920, h: 1032, scale }]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Модуль включили позже, чем пришёл прогноз: карточка обязана его знать.
    #[test]
    fn remembers() {
        let after = |all: &[Value]| {
            let (mut kept, mut f) = (BTreeMap::new(), Feed::default());
            all.iter().for_each(|v| save(&mut kept, v));
            kept.values().for_each(|v| { f.heard(v, 0.0); });
            f.heard(&json!({"t": "wid", "off": []}), 0.0);
            f.sky().map(|n| n.v)
        };
        let ok = json!({"t": "sky", "state": "ok", "v": 5, "feel": 4, "code": 0, "day": true, "at": crate::isle::unix()});
        let say = |state: &str| json!({"t": "sky", "state": state});
        assert_eq!(after(&[say("wait"), ok.clone()]), Some(5));
        assert_eq!(after(&[ok.clone(), say("net")]), Some(5), "связь пропала, прогноз ещё годится");
        assert_eq!(after(&[ok.clone(), say("wait")]), None, "город сменили");
        assert_eq!(after(&[say("net"), ok]), Some(5));
    }
}

#[cfg(test)]
#[path = "hidden_cover_tests.rs"]
mod hidden_cover_tests;
