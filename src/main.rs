//! Островок: окно поверх всех, интерфейс в WebView2, данные из Windows API.
#![windows_subsystem = "windows"]

mod audio;
mod bright;
mod dock;
mod files;
mod folders;
mod media;
mod mouse;
mod pose;
mod quick;
mod sensors;
mod shelf;
mod start;
mod startup;
mod sys;
mod taskbar;
mod tasks;
mod tray;
mod update;

use serde_json::{json, Value};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::monitor::MonitorHandle;
use tao::window::{Window, WindowBuilder};
use windows::Win32::Foundation::RECT;
use wry::{MemoryUsageLevel, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const HTML: &str = include_str!("../ui/index.html");
/// Окно всегда одного размера, меняется только островок внутри: так анимация не дёргается.
const STAGE: (f64, f64) = (480.0, 300.0);
const TOP: f64 = 8.0;
const DOCK_HTML: &str = include_str!("../ui/dock.html");
const TASKS_HTML: &str = include_str!("../ui/tasks.html");
/// Окно нижней панели: запас по высоте нужен увеличенным значкам и меню.
const DOCK: (f64, f64) = (1500.0, 520.0);
/// Сколько места внизу экрана панель занимает у остальных окон.
const DOCK_ROOM: f64 = 76.0;

pub enum Msg {
    ToUi(Value),
    Hover(bool),
    /// К островку что-то несут с нажатой кнопкой. `hint`: точно перетаскивание, пора раскрыться.
    Near { catch: bool, hint: bool },
    /// Игра или видео на весь экран: левый верхний угол этого экрана.
    Game(Option<(i32, i32)>),
    Ipc(Value),
    Reposition,
    ToDock(Value),
    ToTasks(Value),
    ToFiles(Value),
    /// Курсор над нижней панелью и его место по горизонтали, в пикселях экрана.
    DockHover(bool, i32),
    DockReady,
}

/// Область островка в пикселях экрана, по ней решаем, чьи сейчас клики.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Hit {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// На сколько человек сдвинул островок от середины вдоль верхнего края.
static SHIFT: AtomicI32 = AtomicI32::new(0);
/// Экран, на который его перенесли. Пусто или экран отключён: живёт на главном.
static SCREEN: Mutex<String> = Mutex::new(String::new());
/// Экран, занятый игрой: левый верхний угол.
static GAME: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// Островок спрятан под игрой: свободного экрана нет.
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Островок раскрыт: если вкладка окажется ниже прошлой, курсор ещё считается внутри.
pub static OPEN: AtomicBool = AtomicBool::new(false);

/// Экран: левый верхний угол, размер в пикселях и масштаб.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f64,
}

/// Куда встанет островок, если его тянут: номер экрана под курсором и сдвиг от его середины.
/// `grab`: за какое место взялись, считая от середины островка.
fn settle(screens: &[Area], (cx, cy): (i32, i32), grab: f64) -> Option<(usize, i32)> {
    let away = |a: &Area| {
        let far = |v: i32, from: i32, len: i32| (from - v).max(v - (from + len - 1)).max(0) as i64;
        far(cx, a.x, a.w) + far(cy, a.y, a.h)
    };
    let (n, a) = screens.iter().enumerate().min_by_key(|(_, a)| away(a))?;
    // раскрытый островок (404) всегда остаётся на экране целиком
    let room = (a.w as f64 / 2.0 / a.scale - 212.0).max(0.0);
    let shift = ((cx as f64 - a.x as f64 - a.w as f64 / 2.0) / a.scale - grab).clamp(-room, room);
    // у середины прилипает
    Some((n, if shift.abs() < 24.0 { 0 } else { shift.round() as i32 }))
}

fn area(m: &MonitorHandle) -> Area {
    Area { x: m.position().x, y: m.position().y, w: m.size().width as i32, h: m.size().height as i32, scale: m.scale_factor() }
}

/// Какой экран взять: свой, а если на нём игра, то ближайший свободный. `true`: свободных нет.
fn free(screens: &[Area], own: usize, game: Option<(i32, i32)>) -> (usize, bool) {
    let busy = |a: &Area| game == Some((a.x, a.y));
    let Some(home) = screens.get(own) else { return (own, false) };
    if !busy(home) {
        return (own, false);
    }
    let near = |a: &Area| (a.x + a.w / 2 - home.x - home.w / 2).abs() + (a.y + a.h / 2 - home.y - home.h / 2).abs();
    screens.iter().enumerate().filter(|(_, a)| !busy(a)).min_by_key(|(_, a)| near(a)).map_or((own, true), |(n, _)| (n, false))
}

/// Все подключённые экраны с именами.
fn screens(window: &Window) -> Vec<(String, Area)> {
    let all = window.available_monitors().map(|m| (m.name().unwrap_or_default(), area(&m)));
    // проверка на одном мониторе: делаем вид, что его половины это два экрана
    if cfg!(debug_assertions) && std::env::var_os("OSTROVOK_HALVES").is_some() {
        return all.flat_map(|(n, a)| [(n.clone(), Area { w: a.w / 2, ..a }), (n + "+", Area { x: a.x + a.w / 2, w: a.w / 2, ..a })]).collect();
    }
    all.collect()
}

/// Экран, где живёт островок: выбранный, если он подключён, иначе главный. Экран с игрой уступаем ей.
fn monitor(window: &Window) -> Option<(Area, bool)> {
    let all = screens(window);
    let main = window.primary_monitor().and_then(|m| m.name()).unwrap_or_default();
    let name = SCREEN.lock().unwrap().clone();
    let find = |n: &str| all.iter().position(|(own, _)| !n.is_empty() && own == n);
    let own = find(&name).or_else(|| find(&main)).unwrap_or(0);
    let areas: Vec<_> = all.iter().map(|(_, a)| *a).collect();
    let (n, covered) = free(&areas, own, *GAME.lock().unwrap());
    areas.get(n).map(|a| (*a, covered))
}

/// Островок тянут мышью: ставит его под курсор, хоть на другой экран.
fn drag(window: &Window, grab: f64) {
    let mut c = Default::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut c) }.is_err() {
        return;
    }
    let all = screens(window);
    let areas: Vec<_> = all.iter().map(|(_, a)| *a).collect();
    if let Some((n, shift)) = settle(&areas, (c.x, c.y), grab) {
        *SCREEN.lock().unwrap() = all[n].0.clone();
        SHIFT.store(shift, Ordering::Relaxed);
        place(window);
    }
}

/// Ставит окно на его место вверху экрана. Если оно уже там, ничего не трогает.
fn place(window: &Window) {
    if let Some((m, covered)) = monitor(window) {
        HIDDEN.store(covered, Ordering::Relaxed);
        let size: PhysicalSize<u32> = LogicalSize::new(STAGE.0, STAGE.1).to_physical(m.scale);
        let room = (m.w / 2 - (212.0 * m.scale) as i32).max(0);
        let shift = ((SHIFT.load(Ordering::Relaxed) as f64 * m.scale) as i32).clamp(-room, room);
        let target = PhysicalPosition::new(m.x + (m.w - size.width as i32) / 2 + shift, m.y);
        if window.outer_position().ok() != Some(target) {
            window.set_outer_position(target);
        }
        if window.inner_size() != size {
            window.set_inner_size(size);
        }
    }
}

/// Нижняя панель: окно, страница в нём и место, которое для неё выделено.
struct Dock {
    webview: WebView,
    window: Window,
    room: Option<(i32, i32, i32, i32)>,
    /// Где панель внутри окна: слева, сверху, ширина.
    rect: (f64, f64, f64),
    thumbs: Vec<isize>,
    rest: Rest,
    /// Левый верхний угол экрана, на котором панель стоит.
    spot: Option<(i32, i32)>,
    /// Уезжает за край, чтобы появиться на другом экране: с какого времени.
    leaving: Option<Instant>,
    proxy: EventLoopProxy<Msg>,
}

/// Сколько панель уезжает за край перед переездом (в dock.html это .38 с).
const LEAVE: Duration = Duration::from_millis(400);

/// Страница, на которую давно не смотрят, отдаёт память: браузерный движок чистит кэш рисования и скриптов.
#[derive(Default)]
struct Rest {
    since: Option<Instant>,
    low: bool,
}

impl Rest {
    fn level(&mut self, view: &WebView, low: bool) {
        if self.low != low {
            self.low = low;
            let _ = view.set_memory_usage_level(if low { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal });
        }
    }
    fn touch(&mut self, view: &WebView, used: bool) {
        if used {
            self.level(view, false);
            self.since = None;
        } else {
            self.since = self.since.or(Some(Instant::now()));
        }
    }
    /// Зовётся раз в секунду.
    fn tick(&mut self, view: &WebView) {
        if self.since.is_some_and(|t| t.elapsed() > Duration::from_secs(20)) {
            self.level(view, true);
        }
    }
}

impl Dock {
    fn new(target: &EventLoopWindowTarget<Msg>, context: &mut WebContext, proxy: &EventLoopProxy<Msg>) -> Option<Dock> {
        let window = WindowBuilder::new()
            .with_title("Островок: панель")
            .with_inner_size(LogicalSize::new(DOCK.0, DOCK.1))
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top(true)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_focused(false)
            .with_focusable(false)
            .with_visible(false)
            .build(target)
            .ok()?;
        let _ = window.set_ignore_cursor_events(true);
        let ipc = proxy.clone();
        let webview = WebViewBuilder::new_with_web_context(context)
            .with_transparent(true)
            .with_focused(false)
            .with_browser_accelerator_keys(false)
            .with_custom_protocol("island".into(), |_, _| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(Cow::Borrowed(DOCK_HTML.as_bytes()))
                    .unwrap()
            })
            .with_ipc_handler(move |req| {
                if let Ok(v) = serde_json::from_str(req.body()) {
                    let _ = ipc.send_event(Msg::Ipc(v));
                }
            })
            .with_url("island://localhost/dock")
            .build(&window)
            .ok()?;
        let mut dock = Dock { webview, window, room: None, rect: (0.0, 0.0, 0.0), thumbs: Vec::new(), rest: Rest::default(), spot: None, leaving: None, proxy: proxy.clone() };
        dock.place();
        tray::WANT.store(true, Ordering::Relaxed);
        spawn(proxy, "tray", tray::watch);
        Some(dock)
    }

    /// Живые миниатюры окон рисует сама Windows поверх нашего окна: (окно, место в точках страницы).
    fn thumbs(&mut self, list: &[(isize, [f64; 4])]) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::*;
        for t in self.thumbs.drain(..) {
            let _ = unsafe { DwmUnregisterThumbnail(t) };
        }
        let s = self.window.scale_factor() * self.zoom();
        let mut ready = Vec::new();
        for (h, [x, y, w, tall]) in list {
            unsafe {
                let Ok(t) = DwmRegisterThumbnail(HWND(self.window.hwnd() as _), HWND(*h as _)) else { continue };
                let own = DwmQueryThumbnailSourceSize(t).unwrap_or_default();
                // окно целиком, без искажений и не крупнее настоящего
                let k = (w * s / own.cx.max(1) as f64).min(tall * s / own.cy.max(1) as f64).min(1.0);
                let (rw, rh) = (own.cx as f64 * k, own.cy as f64 * k);
                let (left, top) = ((x * s + (w * s - rw) / 2.0) as i32, (y * s + (tall * s - rh) / 2.0) as i32);
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                    rcDestination: RECT { left, top, right: left + rw as i32, bottom: top + rh as i32 },
                    fVisible: true.into(),
                    opacity: 0,
                    ..Default::default()
                };
                let _ = DwmUpdateThumbnailProperties(t, &p);
                self.thumbs.push(t);
                ready.push(t);
            }
        }
        // проявляются плавно
        if !ready.is_empty() {
            std::thread::spawn(move || {
                for step in 1..=12u32 {
                    std::thread::sleep(Duration::from_millis(12));
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_OPACITY, opacity: (255 * step / 12) as u8, ..Default::default() };
                    // миниатюру уже убрали: ошибка здесь безвредна
                    ready.retain(|t| unsafe { DwmUpdateThumbnailProperties(*t, &p) }.is_ok());
                }
            });
        }
    }

    /// Низ экрана, на котором островок. Зовётся раз в секунду и трогает окно, только если место сбилось.
    fn place(&mut self) {
        let Some((m, covered)) = monitor(&self.window) else { return };
        let spot = Some((m.x, m.y));
        let moved = self.spot.is_some() && self.spot != spot;
        // если панель на виду, сначала плавно уезжает на прежнем экране, потом выезжает на новом
        if moved && dock::SHOWN.load(Ordering::Relaxed) && screens(&self.window).iter().any(|(_, a)| Some((a.x, a.y)) == self.spot) {
            match self.leaving {
                None => {
                    self.leaving = Some(Instant::now());
                    self.thumbs(&[]);
                    self.say(&json!({"t": "away"}));
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(LEAVE + Duration::from_millis(20));
                        let _ = proxy.send_event(Msg::Reposition);
                    });
                    return;
                }
                Some(t) if t.elapsed() < LEAVE => return,
                _ => {}
            }
        }
        let back = self.leaving.take().is_some() || moved;
        self.spot = spot;
        dock::HIDDEN.store(covered, Ordering::Relaxed);
        let (scale, full) = (m.scale, m.w as u32);
        let w = ((DOCK.0 * scale) as u32).min(full);
        let size = PhysicalSize::new(w, (DOCK.1 * scale) as u32);
        let bottom = m.y + m.h;
        let target = PhysicalPosition::new(m.x + (m.w - w as i32) / 2, bottom - size.height as i32);
        if self.window.inner_size() != size {
            self.window.set_inner_size(size);
        }
        if self.window.outer_position().ok() != Some(target) {
            self.window.set_outer_position(target);
        }
        *dock::EDGE.lock().unwrap() = Hit { left: m.x, right: m.x + m.w, top: bottom - 2, bottom };
        let height = (DOCK_ROOM * scale * self.zoom()) as i32;
        // спрятанной панели место не нужно: окна раскрываются на весь экран
        let room = (!dock::HIDE.load(Ordering::Relaxed)).then_some((m.x, m.w, bottom, height));
        if self.room != room {
            if self.room.is_some() {
                dock::release(self.window.hwnd());
            }
            self.room = room;
            if room.is_some() {
                dock::reserve(self.window.hwnd(), height, RECT { left: m.x, top: m.y, right: m.x + m.w, bottom });
            }
        }
        self.area();
        if back {
            self.say(&json!({"t": "here"}));
        }
    }

    fn zoom(&self) -> f64 {
        dock::SIZE.load(Ordering::Relaxed) as f64 / 100.0
    }

    fn say(&self, v: &Value) {
        let _ = self.webview.evaluate_script(&format!("fromNative({v})"));
    }

    /// Считаем заново при каждой сверке: выделяя место, Windows сама сдвигает окна, и наше тоже.
    fn area(&self) {
        let (s, at) = (self.window.scale_factor() * self.zoom(), self.window.outer_position().unwrap_or_default());
        let (x, y, w) = self.rect;
        let left = at.x + (x * s) as i32;
        // до самого края экрана: в край попасть легче всего
        let bottom = at.y + self.window.inner_size().height as i32;
        *dock::AREA.lock().unwrap() = Hit { left, right: left + (w * s) as i32, top: at.y + (y * s) as i32, bottom };
    }
}

/// Окно диспетчера: обычное, со своей страницей и своим потоком. Закрыли, и от него ничего не остаётся.
struct Tasks {
    webview: WebView,
    window: Window,
    to: std::sync::mpsc::Sender<tasks::Cmd>,
}

impl Tasks {
    fn new(target: &EventLoopWindowTarget<Msg>, context: &mut WebContext, proxy: &EventLoopProxy<Msg>) -> Option<Tasks> {
        let window = frame(target, "Диспетчер", (940.0, 660.0), (680.0, 420.0), false)?;
        let ipc = proxy.clone();
        let webview = WebViewBuilder::new_with_web_context(context)
            .with_background_color((15, 15, 18, 255))
            .with_browser_accelerator_keys(false)
            .with_custom_protocol("island".into(), |_, _| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(Cow::Borrowed(TASKS_HTML.as_bytes()))
                    .unwrap()
            })
            .with_ipc_handler(move |req| {
                if let Ok(v) = serde_json::from_str(req.body()) {
                    let _ = ipc.send_event(Msg::Ipc(v));
                }
            })
            .with_url("island://localhost/tasks")
            .build(&window)
            .ok()?;
        let (to, commands) = std::sync::mpsc::channel();
        let h = window.hwnd();
        spawn(proxy, "tasks", move |p| tasks::watch(p, commands, h));
        Some(Tasks { webview, window, to })
    }
}

/// Обычное окно со своей страницей: на экране без игры, заголовок одного цвета с содержимым.
fn frame(target: &EventLoopWindowTarget<Msg>, title: &str, size: (f64, f64), min: (f64, f64), clear: bool) -> Option<Window> {
    let window = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(LogicalSize::new(size.0, size.1))
        .with_min_inner_size(LogicalSize::new(min.0, min.1))
        .with_transparent(clear)
        .with_visible(false)
        .build(target)
        .ok()?;
    if let Some((m, _)) = monitor(&window) {
        let own = window.outer_size();
        window.set_outer_position(PhysicalPosition::new(m.x + (m.w - own.width as i32) / 2, m.y + (m.h - own.height as i32) / 2));
    }
    unsafe {
        use windows::Win32::Graphics::Dwm::*;
        let h = windows::Win32::Foundation::HWND(window.hwnd() as _);
        let (dark, back) = (1i32, 0x120F0Fu32);
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &back as *const _ as _, 4);
    }
    Some(window)
}

/// Матовое стекло Windows 11 под страницей. false: эта Windows его не умеет, и страница остаётся непрозрачной.
/// Выключены «Эффекты прозрачности»: Windows сама рисует вместо стекла ровный цвет.
fn glass(window: &Window) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    // под чужим окном Windows заменяет стекло серым; наше остаётся стеклом всегда
    unsafe extern "system" fn awake(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        if m == windows::Win32::UI::WindowsAndMessaging::WM_ERASEBKGND {
            return clear(h, w);
        }
        DefSubclassProc(h, m, if m == windows::Win32::UI::WindowsAndMessaging::WM_NCACTIVATE { WPARAM(1) } else { w }, l)
    }
    unsafe {
        let h = HWND(window.hwnd() as _);
        let (kind, own) = (DWMSBT_TRANSIENTWINDOW.0, 0xFFFF_FFFFu32);
        if DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &kind as *const _ as _, 4).is_err() {
            return false;
        }
        let all = windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(h, &all);
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &own as *const _ as _, 4);
        let _ = SetWindowSubclass(h, Some(awake), 1, 0);
        true
    }
}

/// Чёрное для Windows здесь и есть прозрачное. Незакрашенное окно под страницей осталось бы белым.
unsafe fn clear(h: windows::Win32::Foundation::HWND, dc: windows::Win32::Foundation::WPARAM) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Graphics::Gdi::{FillRect, GetStockObject, BLACK_BRUSH, HBRUSH, HDC};
    let mut r = Default::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(h, &mut r);
    FillRect(HDC(dc.0 as _), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
    windows::Win32::Foundation::LRESULT(1)
}

/// Между нашим окном и страницей есть ещё одно, от wry: его тоже надо закрасить.
fn glass_inside(window: &Window) {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, WM_ERASEBKGND};
    unsafe extern "system" fn see(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        if m == WM_ERASEBKGND { clear(h, w) } else { DefSubclassProc(h, m, w, l) }
    }
    unsafe {
        let h = HWND(window.hwnd() as _);
        if let Ok(c) = FindWindowExW(Some(h), None, windows::core::w!("WRY_WEBVIEW"), None) {
            let _ = SetWindowSubclass(c, Some(see), 1, 0);
        }
        let _ = RedrawWindow(Some(h), None, None, RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

/// Файлы, брошенные в окно из других программ: сама страница их путей не знает, их знает WebView2.
fn dropped(webview: &WebView, proxy: &EventLoopProxy<Msg>) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::{Interface, PWSTR};
    use wry::WebViewExtWindows;
    let to = proxy.clone();
    let hear = webview2_com::WebMessageReceivedEventHandler::create(Box::new(move |_, args| unsafe {
        let Some(args) = args else { return Ok(()) };
        let Ok(files) = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>().and_then(|a| a.AdditionalObjects()) else { return Ok(()) };
        let (mut n, mut text) = (0, PWSTR::null());
        files.Count(&mut n)?;
        args.TryGetWebMessageAsString(&mut text)?;
        let mut v: Value = serde_json::from_str(&webview2_com::take_pwstr(text)).unwrap_or_default();
        let paths: Vec<String> = (0..n).filter_map(|i| {
            let mut p = PWSTR::null();
            files.GetValueAtIndex(i).ok()?.cast::<ICoreWebView2File>().ok()?.Path(&mut p).ok()?;
            Some(webview2_com::take_pwstr(p)).filter(|p| !p.is_empty())
        }).collect();
        if v["do"] == "dropped" {
            v["do"] = "move".into();
            v["paths"] = paths.into();
            let _ = to.send_event(Msg::Ipc(v));
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe { webview.webview().add_WebMessageReceived(&hear, &mut token) }
}

/// Окно проводника. Живёт, только пока открыто.
struct Files {
    webview: WebView,
    window: Window,
    /// С какой папки начать: страница спросит, когда будет готова.
    path: String,
    glass: bool,
    ready: bool,
    pick: Value,
}

impl Files {
    fn new(target: &EventLoopWindowTarget<Msg>, context: &mut WebContext, proxy: &EventLoopProxy<Msg>, path: String) -> Option<Files> {
        let window = frame(target, "Проводник", (1060.0, 700.0), (640.0, 420.0), true)?;
        let glass = glass(&window);
        let ipc = proxy.clone();
        let webview = WebViewBuilder::new_with_web_context(context)
            .with_transparent(true)
            .with_browser_accelerator_keys(false)
            .with_asynchronous_custom_protocol("island".into(), |_, req, answer| files::serve(req.uri(), answer))
            .with_ipc_handler(move |req| {
                if let Ok(v) = serde_json::from_str(req.body()) {
                    let _ = ipc.send_event(Msg::Ipc(v));
                }
            })
            .with_url("island://localhost/files")
            .build(&window)
            .ok()?;
        if glass {
            glass_inside(&window);
        }
        let _ = dropped(&webview, proxy);
        Some(Files { webview, window, path, glass, ready: false, pick: Value::Null })
    }

    fn say(&self, v: &Value) {
        let _ = self.webview.evaluate_script(&format!("fromNative({v})"));
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        files::closed();
    }
}

impl Drop for Tasks {
    fn drop(&mut self) {
        let _ = self.to.send(tasks::Cmd::Close);
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        dock::ON.store(false, Ordering::Relaxed);
        self.thumbs(&[]);
        dock::release(self.window.hwnd());
        tray::stop();
    }
}

/// `extra`: место справа под кружок рядом с островком.
fn hit_area(window: &Window, (w, h, extra): (f64, f64, f64)) -> Hit {
    let scale = window.scale_factor();
    let pos = window.inner_position().unwrap_or_default();
    let center = pos.x as f64 + window.inner_size().width as f64 / 2.0;
    Hit {
        left: (center - w / 2.0 * scale) as i32,
        right: (center + (w / 2.0 + extra) * scale) as i32,
        // до самого края экрана: курсор, прижатый к верху, тоже считается
        top: pos.y,
        bottom: pos.y + ((TOP + h) * scale) as i32,
    }
}

/// ERROR_BUSY и ERROR_INVALID_STATE: папку с данными держит другой экземпляр движка.
fn busy(e: &wry::Error) -> bool {
    let text = format!("{e:?}").to_uppercase();
    text.contains("0X800700AA") || text.contains("0X8007139F")
}

/// Имя потока видно в любом измерителе: сразу понятно, кто из них тратит процессор.
fn spawn(proxy: &EventLoopProxy<Msg>, name: &str, f: impl FnOnce(EventLoopProxy<Msg>) + Send + 'static) {
    let proxy = proxy.clone();
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || f(proxy));
}

fn main() {
    if std::env::args().any(|a| a == "--selftest") {
        sys::selftest();
        return;
    }
    if std::env::args().any(|a| a == "--sense") {
        sensors::serve();
        return;
    }
    if let Some(code) = startup::job() {
        std::process::exit(code);
    }
    if !sys::single_instance() {
        return;
    }

    sys::free_engine();

    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Островок")
        .with_inner_size(LogicalSize::new(STAGE.0, STAGE.1))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_always_on_top(true)
        .with_skip_taskbar(true)
        .with_undecorated_shadow(false)
        .with_focused(false)
        .with_focusable(false)
        .with_visible(false)
        .build(&event_loop)
        .expect("window");
    place(&window);
    let _ = window.set_ignore_cursor_events(true);

    let mut size = (124.0, 34.0, 0.0);
    let hit = Arc::new(Mutex::new(hit_area(&window, size)));

    let mut context = WebContext::new(Some(sys::data_dir()));
    let ipc = proxy.clone();

    // движок прежнего островка закрывается чуть позже его самого, и папка с данными ещё занята:
    // так бывает сразу после обновления или сбоя
    let began = Instant::now();
    let webview = loop {
        let ipc = ipc.clone();
        let made = WebViewBuilder::new_with_web_context(&mut context)
            .with_transparent(true)
            .with_focused(false)
            // Ctrl+R, F5 и печать страницы островку не нужны
            .with_browser_accelerator_keys(false)
            .with_custom_protocol("island".into(), |_, _| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(Cow::Borrowed(HTML.as_bytes()))
                    .unwrap()
            })
            .with_ipc_handler(move |req| {
                if let Ok(v) = serde_json::from_str(req.body()) {
                    let _ = ipc.send_event(Msg::Ipc(v));
                }
            })
            .with_url("island://localhost/")
            .build(&window);
        match made {
            Err(e) if busy(&e) && began.elapsed() < Duration::from_secs(60) => {
                #[cfg(debug_assertions)]
                eprintln!("busy after {} ms: {e:?}", began.elapsed().as_millis());
                // общие настройки движка запомнили прошлую попытку: начинаем с чистых
                context = WebContext::new(Some(sys::data_dir()));
                std::thread::sleep(Duration::from_millis(300));
            }
            r => break r,
        }
    };
    let webview = match webview {
        Ok(w) => w,
        Err(e) if busy(&e) => {
            sys::alert("Прежний островок ещё закрывается. Запустите новый через минуту, а если не поможет, перезагрузите компьютер.");
            return;
        }
        Err(e) => {
            sys::alert(&format!(
                "Не удалось запустить WebView2.\n\nУстановите «Microsoft Edge WebView2 Runtime» с сайта Microsoft и запустите островок снова.\n\n{e}"
            ));
            return;
        }
    };

    let (brightness, wanted) = std::sync::mpsc::channel::<u32>();
    let (player, commands) = std::sync::mpsc::channel::<media::Cmd>();
    let (keeper, files) = std::sync::mpsc::channel::<shelf::Cmd>();
    let (updater, updates) = std::sync::mpsc::channel::<update::Cmd>();
    let (starter, starts) = std::sync::mpsc::channel::<start::Cmd>();
    let (hider, hides) = std::sync::mpsc::channel::<taskbar::Cmd>();
    let (docker, docks) = std::sync::mpsc::channel::<dock::Cmd>();
    let mut queues = Some((wanted, commands, files, updates, starts, hides, docks));
    let mut dock: Option<Dock> = None;
    let mut manager: Option<Tasks> = None;
    let mut explorer: Option<Files> = None;
    let main_proxy = proxy.clone();
    let mut meter = false; // интерфейс показывает полоски музыки
    let mut fullscreen = false;
    // громкость и яркость для быстрых настроек панели: их открывают и тогда, когда ничего не менялось
    let mut levels = [Value::Null, Value::Null];
    let mut quick = false;
    let mut started = false;
    let mut rest = Rest { since: Some(Instant::now()), low: false };

    event_loop.run(move |event, target, flow| {
        // контекст WebView живёт до конца программы и общий для островка и панели
        let context = &mut context;
        if !matches!(event, Event::NewEvents(StartCause::Poll)) {
            *flow = ControlFlow::Wait;
        }
        let to_ui = |v: Value| {
            let _ = webview.evaluate_script(&format!("fromNative({v})"));
        };
        // без островка панель задач должна быть на месте
        if let Event::LoopDestroyed = event {
            dock = None;
            taskbar::restore();
            bright::restore();
            return;
        }
        // установщик просит закрыться перед обновлением или удалением
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, window_id, .. } = &event {
            if manager.as_ref().is_some_and(|m| m.window.id() == *window_id) {
                manager = None;
                return;
            }
            if explorer.as_ref().is_some_and(|m| m.window.id() == *window_id) {
                explorer = None;
                return;
            }
            *flow = ControlFlow::Exit;
            return;
        }
        let Event::UserEvent(msg) = event else { return };
        match msg {
            // островок спрятан под игрой: предупреждение о заряде никто не увидит, через минуту придёт новое
            Msg::ToUi(v) if fullscreen && v["t"] == "mouse" => {}
            Msg::ToUi(mut v) => {
                if let Some(n) = ["vol", "bright"].iter().position(|t| v["t"] == *t) {
                    levels[n] = v.clone();
                    if quick {
                        v["quiet"] = json!(true); // ползунок и так перед глазами, плашка островка не нужна
                        if let Some(d) = &dock {
                            d.say(&v);
                        }
                    }
                }
                to_ui(v)
            }
            Msg::Hover(on) => {
                let _ = window.set_ignore_cursor_events(!on);
                to_ui(json!({"t": "hover", "on": on}));
            }
            Msg::Near { catch, hint } => to_ui(json!({"t": "near", "on": hint, "catch": catch})),
            Msg::Game(at) => {
                *GAME.lock().unwrap() = at;
                let _ = main_proxy.send_event(Msg::Reposition);
            }
            Msg::Reposition => {
                place(&window);
                let on = HIDDEN.load(Ordering::Relaxed);
                if on != fullscreen {
                    fullscreen = on;
                    window.set_visible(!on);
                    sys::METER.set(meter && !on);
                }
                *hit.lock().unwrap() = hit_area(&window, size);
                rest.tick(&webview);
                if let Some(d) = &mut dock {
                    d.rest.tick(&d.webview);
                    let was = dock::HIDDEN.load(Ordering::Relaxed);
                    d.place();
                    let on = dock::HIDDEN.load(Ordering::Relaxed);
                    if on != was {
                        d.window.set_visible(!on);
                    }
                }
            }
            Msg::ToDock(v) => {
                if let Some(d) = &dock {
                    d.say(&v);
                }
            }
            Msg::ToTasks(v) => {
                if let Some(m) = &manager {
                    let _ = m.webview.evaluate_script(&format!("fromNative({v})"));
                }
            }
            Msg::ToFiles(v) => {
                if let Some(f) = &explorer {
                    f.say(&v);
                }
            }
            Msg::DockHover(on, x) => {
                if let Some(d) = &dock {
                    let _ = d.window.set_ignore_cursor_events(!on);
                    let left = d.window.outer_position().unwrap_or_default().x;
                    let x = (x - left) as f64 / d.window.scale_factor() / d.zoom();
                    d.say(&json!({"t": "hover", "on": on, "x": x}));
                }
            }
            Msg::DockReady => {
                let _ = docker.send(dock::Cmd::Ready);
            }
            Msg::Ipc(v) => match v["t"].as_str().unwrap_or("") {
                "ready" => {
                    to_ui(json!({"t": "autostart", "on": sys::autostart()}));
                    to_ui(json!({"t": "version", "v": update::VERSION}));
                    if !fullscreen {
                        window.set_visible(true);
                    }
                    if !started {
                        started = true;
                        let area = hit.clone();
                        spawn(&proxy, "sys watch_cursor", move |p| sys::watch_cursor(p, area));
                        spawn(&proxy, "sys watch_system", sys::watch_system);
                        spawn(&proxy, "sys watch_volume", sys::watch_volume);
                        spawn(&proxy, "audio watch", audio::watch);
                        spawn(&proxy, "mouse watch", mouse::watch);
                        spawn(&proxy, "sensors watch", sensors::watch);
                        spawn(&proxy, "sys watch_meter", sys::watch_meter);
                        spawn(&proxy, "start watch_hotkey", start::watch_hotkey);
                        spawn(&proxy, "dock watch_cursor", dock::watch_cursor);
                        spawn(&proxy, "startup watch", startup::watch);
                        spawn(&proxy, "folders", folders::watch);
                        spawn(&proxy, "folders eye", folders::eye);
                        if let Some((wanted, commands, files, updates, starts, hides, docks)) = queues.take() {
                            spawn(&proxy, "dock", move |p| dock::watch(p, docks));
                            spawn(&proxy, "taskbar", move |p| taskbar::watch(p, hides));
                            spawn(&proxy, "start", move |p| start::watch(p, starts));
                            spawn(&proxy, "update", move |p| update::watch(p, updates));
                            spawn(&proxy, "shelf", move |p| shelf::watch(p, files));
                            spawn(&proxy, "bright", move |p| bright::watch(p, wanted));
                            spawn(&proxy, "media", move |p| media::watch(p, commands));
                        }
                        spawn(&proxy, "sys watch_notifications", sys::watch_notifications);
                        spawn(&proxy, "shelf watch_drops", shelf::watch_drops);
                    }
                }
                "rect" => {
                    OPEN.store(v["open"] == true, Ordering::Relaxed);
                    rest.touch(&webview, v["open"] == true);
                    size = (v["w"].as_f64().unwrap_or(124.0), v["h"].as_f64().unwrap_or(34.0), v["right"].as_f64().unwrap_or(0.0));
                    *hit.lock().unwrap() = hit_area(&window, size);
                }
                "move" => {
                    SHIFT.store(v["x"].as_f64().unwrap_or(0.0) as i32, Ordering::Relaxed);
                    *SCREEN.lock().unwrap() = v["screen"].as_str().unwrap_or_default().into();
                    place(&window);
                    *hit.lock().unwrap() = hit_area(&window, size);
                }
                "drag" => {
                    drag(&window, v["grab"].as_f64().unwrap_or(0.0));
                    *hit.lock().unwrap() = hit_area(&window, size);
                    if v["end"] == true {
                        to_ui(json!({"t": "place", "x": SHIFT.load(Ordering::Relaxed), "screen": *SCREEN.lock().unwrap()}));
                        if let Some(d) = &mut dock {
                            d.place(); // нижняя панель переезжает вместе с островком
                        }
                    }
                }
                "volume" => sys::set_volume(v["v"].as_f64().unwrap_or(0.0) as f32 / 100.0),
                "bright" => {
                    let _ = brightness.send(v["v"].as_u64().unwrap_or(50).min(100) as u32);
                }
                "media" => {
                    let _ = player.send(match v["do"].as_str().unwrap_or("") {
                        "next" => media::Cmd::Next,
                        "prev" => media::Cmd::Prev,
                        "seek" => media::Cmd::Seek(v["to"].as_f64().unwrap_or(0.0)),
                        _ => media::Cmd::Toggle,
                    });
                }
                "shelf" => match v["do"].as_str().unwrap_or("") {
                    "open" => shelf::paths(&v).iter().for_each(|p| sys::open(p)),
                    "check" => {
                        let _ = keeper.send(shelf::Cmd::Check(shelf::paths(&v)));
                    }
                    "drag" => {
                        // пока тянут, окно не должно заслонять то, что под ним
                        let _ = window.set_ignore_cursor_events(true);
                        let ok = shelf::drag(&shelf::paths(&v));
                        // курсор снаружи: watch_cursor сразу вернёт прозрачность и закроет островок
                        let _ = window.set_ignore_cursor_events(false);
                        to_ui(json!({"t": "dragged", "ok": ok}));
                    }
                    _ => {
                        let _ = keeper.send(shelf::Cmd::Info(shelf::paths(&v)));
                    }
                },
                "meter" => {
                    meter = v["on"].as_bool().unwrap_or(false);
                    sys::METER.set(meter && !fullscreen);
                }
                "sense" => sensors::WANTED.set(v["on"] == true),
                "mute" => sys::set_mute(v["on"].as_bool().unwrap_or(false)),
                "autostart" => {
                    sys::set_autostart(v["on"].as_bool().unwrap_or(false));
                    to_ui(json!({"t": "autostart", "on": sys::autostart()}));
                }
                "taskbar" => {
                    if v["do"] == "peek" {
                        let _ = hider.send(taskbar::Cmd::Peek);
                        return;
                    }
                    // «win»: панель Windows, «none»: никакой, «dock»: наша
                    let want = v["mode"].as_str().unwrap_or("win");
                    let _ = hider.send(taskbar::Cmd::Hide(want != "win"));
                    taskbar::EDGE.store(want == "none", Ordering::Relaxed);
                    if want != "dock" {
                        quick = false;
                        if dock.take().is_some() {
                            let _ = docker.send(dock::Cmd::Off);
                        }
                    } else if dock.is_none() {
                        dock = Dock::new(target, context, &main_proxy);
                        if dock.is_none() {
                            // без своей панели человек не должен остаться совсем без панели
                            let _ = hider.send(taskbar::Cmd::Hide(false));
                            to_ui(json!({"t": "nodock"}));
                        }
                    }
                }
                "files" => {
                    let path = v["path"].as_str().unwrap_or("").to_string();
                    let Some(f) = &mut explorer else {
                        if v["do"].is_null() {
                            explorer = Files::new(target, context, &main_proxy, path);
                            if explorer.is_some() && v["call"] == true {
                                folders::shown();
                            }
                        }
                        return;
                    };
                    match v["do"].as_str() {
                        None => {
                            f.window.set_minimized(false);
                            f.window.set_focus();
                            if v["call"] == true {
                                folders::shown();
                            }
                            if !path.is_empty() || v["tab"] == true {
                                f.say(&json!({"t": "go", "path": path, "tab": v["tab"]}));
                            }
                        }
                        Some("ready") => {
                            f.window.set_visible(true);
                            f.window.set_focus();
                            let _ = f.webview.focus();
                            f.ready = true;
                            f.say(&json!({"t": "start", "path": f.path, "glass": f.glass, "pick": f.pick}));
                        }
                        Some("title") => f.window.set_title(v["text"].as_str().unwrap_or("Проводник")),
                        Some("close") => explorer = None,
                        // «Показать в папке»: что выделить. Страница ещё не готова, тогда скажем вместе с началом
                        Some("pick") if f.ready => f.say(&json!({"t": "pick", "paths": v["paths"]})),
                        Some("pick") => f.pick = v["paths"].clone(),
                        // наружу: дальше файлы ведёт сама Windows
                        Some("drag") => {
                            let ok = shelf::drag(&shelf::paths(&v));
                            f.say(&json!({"t": "dragged", "ok": ok}));
                        }
                        _ => files::handle(&main_proxy, f.window.hwnd(), &v),
                    }
                }
                "tasks" => {
                    let Some(what) = v["do"].as_str() else {
                        // открыть, а если уже открыт, показать
                        if manager.is_none() {
                            manager = Tasks::new(target, context, &main_proxy);
                        } else if let Some(m) = &manager {
                            m.window.set_minimized(false);
                            m.window.set_focus();
                            startup::shown();
                        }
                        return;
                    };
                    let Some(m) = &manager else { return };
                    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
                    let _ = m.to.send(match what {
                        "ready" => {
                            m.window.set_visible(true);
                            m.window.set_focus();
                            let _ = m.webview.focus();
                            startup::shown();
                            tasks::Cmd::Ready
                        }
                        "boot" => tasks::Cmd::Boot,
                        "mark" => tasks::Cmd::Mark(text("id"), v["on"] == true),
                        "replace" => tasks::Cmd::Replace(v["on"] == true),
                        "original" => return startup::real(),
                        "icons" => tasks::Cmd::Icons(v["keys"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect()),
                        "end" | "force" => {
                            let list = v["list"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_u64()? as u32, p[1].as_str()?.parse().ok()?))).collect();
                            if what == "end" { tasks::Cmd::End(list) } else { tasks::Cmd::Force(list) }
                        }
                        "reveal" => tasks::Cmd::Reveal(text("key")),
                        _ => return,
                    });
                }
                "dock" => {
                    let h = || v["h"].as_i64().unwrap_or(0) as isize;
                    let _ = docker.send(match v["do"].as_str().unwrap_or("") {
                        "ready" => {
                            if let Some(d) = dock.as_ref().filter(|_| !dock::HIDDEN.load(Ordering::Relaxed)) {
                                d.window.set_visible(true);
                            }
                            dock::ON.store(true, Ordering::Relaxed);
                            dock::Cmd::Ready
                        }
                        "rect" => {
                            if let Some(d) = &mut dock {
                                let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
                                d.rect = (n("x"), n("y"), n("w"));
                                d.area();
                                d.rest.touch(&d.webview, d.rect.2 > 0.0);
                            }
                            let shown = v["w"].as_f64().unwrap_or(0.0) > 0.0;
                            if dock::SHOWN.swap(shown, Ordering::Relaxed) || !shown {
                                return;
                            }
                            dock::Cmd::Look
                        }
                        "icons" => dock::Cmd::Icons(v["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect()),
                        "show" => dock::Cmd::Show(h()),
                        "min" => dock::Cmd::Min(h()),
                        "close" => dock::Cmd::Close(h()),
                        "lang" => dock::Cmd::Lang,
                        "launch" => {
                            let _ = starter.send(start::Cmd::Launch(v["id"].as_str().unwrap_or("").to_string()));
                            return;
                        }
                        // программы без ярлыка: запомнить или забыть, затем прислать список заново
                        "own" => {
                            start::adopt(v["id"].as_str().unwrap_or(""), v["on"] == true);
                            dock::Cmd::Ready
                        }
                        "start" => return to_ui(json!({"t": "hotkey"})),
                        // вид панели: прятать ли её и какого она размера
                        "look" => {
                            dock::HIDE.store(v["hide"] != false, Ordering::Relaxed);
                            dock::SIZE.store((v["size"].as_f64().unwrap_or(0.8) * 100.0).clamp(50.0, 120.0) as i32, Ordering::Relaxed);
                            if let Some(d) = &mut dock {
                                let _ = d.webview.zoom(d.zoom());
                                d.place();
                            }
                            return;
                        }
                        "quick" => {
                            quick = v["on"] == true;
                            if quick {
                                quick::send(&main_proxy, quick::Cmd::State);
                                if let Some(d) = &dock {
                                    levels.iter().filter(|l| !l.is_null()).for_each(|l| d.say(l));
                                }
                            }
                            return;
                        }
                        "radio" => return quick::send(&main_proxy, quick::Cmd::Radio { wifi: v["wifi"] == true, on: v["on"] == true }),
                        "nets" => return quick::send(&main_proxy, quick::Cmd::Nets),
                        "join" => return quick::send(&main_proxy, quick::Cmd::Join(v["name"].as_str().unwrap_or("").into())),
                        "output" => return quick::send(&main_proxy, quick::Cmd::Output(v["id"].as_str().unwrap_or("").into())),
                        "settings" => {
                            return sys::open(match v["page"].as_str().unwrap_or("") {
                                "nets" => "ms-availablenetworks:",
                                "place" => "ms-settings:privacy-location",
                                "bt" => "ms-settings:bluetooth",
                                "sound" => "ms-settings:sound",
                                "net" => "ms-settings:network",
                                _ => "ms-settings:",
                            })
                        }
                        "thumbs" => {
                            if let Some(d) = &mut dock {
                                let list: Vec<_> = v["list"].as_array().into_iter().flatten().filter_map(|t| Some((t[0].as_i64()? as isize, [t[1].as_f64()?, t[2].as_f64()?, t[3].as_f64()?, t[4].as_f64()?]))).collect();
                                d.thumbs(&list);
                            }
                            return;
                        }
                        "tray" => return tray::send(tray::Cmd::Open(v["on"] == true)),
                        "icon" => {
                            return tray::send(tray::Cmd::Click { id: v["id"].as_u64().unwrap_or(0) as u32, button: v["button"].as_u64().unwrap_or(0) as u8, double: v["double"] == true })
                        }
                        // панель Windows ненадолго: если какой-то значок к нам не попал
                        "windows" => {
                            let _ = hider.send(taskbar::Cmd::Peek);
                            return;
                        }
                        "center" => return sys::open("ms-actioncenter:"),
                        _ => return,
                    });
                }
                "start" => {
                    let id = || v["id"].as_str().unwrap_or("").to_string();
                    let _ = starter.send(match v["do"].as_str().unwrap_or("") {
                        "launch" => start::Cmd::Launch(id()),
                        "window" => start::Cmd::Window(v["h"].as_i64().unwrap_or(0) as isize),
                        "power" => start::Cmd::Power(id()),
                        _ => start::Cmd::Open,
                    });
                }
                // клавиатура нужна островку только в «Пуске», в остальное время он её не забирает
                "focus" => {
                    if v["on"].as_bool().unwrap_or(false) {
                        start::remember();
                        window.set_focusable(true);
                        window.set_focus();
                        let _ = webview.focus();
                    } else {
                        start::closed(v["keep"].as_bool().unwrap_or(false));
                        window.set_focusable(false);
                    }
                }
                "update" if v["do"] == "auto" => update::AUTO.store(v["on"].as_bool().unwrap_or(false), Ordering::Relaxed),
                "update" => {
                    let _ = updater.send(if v["do"] == "install" { update::Cmd::Install } else { update::Cmd::Check });
                }
                "privacy" => sys::open("ms-settings:privacy-notifications"),
                "quit" => {
                    window.set_visible(false);
                    std::thread::sleep(Duration::from_millis(50));
                    *flow = ControlFlow::Exit;
                }
                _ => {}
            },
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens() {
        let one = Area { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0 };
        let right = Area { x: 1920, y: 200, w: 3840, h: 2160, scale: 1.5 };
        let left = Area { x: -1280, y: 0, w: 1280, h: 1024, scale: 1.0 };
        let all = [one, right, left];
        assert_eq!(settle(&all, (960, 10), 0.0), Some((0, 0)));
        assert_eq!(settle(&all, (980, 10), 0.0), Some((0, 0))); // у середины прилипает
        assert_eq!(settle(&all, (1400, 10), 40.0), Some((0, 400)));
        assert_eq!(settle(&all, (1919, 10), 0.0), Some((0, 748))); // раскрытый не вылезет за край
        assert_eq!(settle(&all, (3840 + 300, 210), 0.0), Some((1, 200))); // масштаб 150 %
        assert_eq!(settle(&all, (-640, 5), 0.0), Some((2, 0)));
        assert_eq!(settle(&all, (3000, 20), 0.0).unwrap().0, 1); // над вторым экраном пусто, он ближе
        assert_eq!(settle(&[], (0, 0), 0.0), None);

        assert_eq!(free(&all, 0, None), (0, false));
        assert_eq!(free(&all, 0, Some((1920, 200))), (0, false)); // игра на чужом экране не мешает
        assert_eq!(free(&all, 0, Some((0, 0))), (2, false)); // уходим на ближайший
        assert_eq!(free(&all, 1, Some((1920, 200))), (0, false));
        assert_eq!(free(&all[..1], 0, Some((0, 0))), (0, true)); // деться некуда, прячемся
    }
}
