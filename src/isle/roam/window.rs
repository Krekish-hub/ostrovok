//! Окно питомца: лежит на рабочем столе, под окнами программ и поверх значков, мышь пропускает насквозь.
//! Само окно размером с экран, но памяти не занимает: рисуется только маленький лист вокруг питомца,
//! и по экрану его возит DirectComposition.
use super::*;
use crate::bar::when::Moment;
use crate::bar::Spot;
use crate::dock;
use crate::paint::Card;
use crate::view::window::{calm, quiet, still};
use crate::wall::{on_desk, sea::Sea};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Instant;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetDoubleClickTime, GetLastInputInfo, ReleaseCapture, SetCapture, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("OstrovokPal");
const RING: u32 = WM_APP + 7;
/// Сменить только порядок окон.
const KEEP: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0);
/// Сколько секунд стол должен быть закрыт, чтобы питомец ушёл в островок.
const HOME: f64 = 3.0;
/// Через столько миллисекунд без мыши и клавиатуры он ложится спать.
const ALONE: u32 = 180_000;
/// И через столько секунд неподвижного курсора: бывает, что устройство шлёт пустые сигналы, и для Windows человек не отходит никогда.
const STILL: f64 = 300.0;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);
static MUSIC: AtomicBool = AtomicBool::new(false);
static INBOX: Mutex<VecDeque<In>> = Mutex::new(VecDeque::new());

enum In {
    Say(Value),
    /// Экран и середина островка на нём, в пикселях.
    Place(Spot, i32),
    Close,
}

enum Ev {
    Down(i32, i32),
    Up,
    Right,
    Lost,
}

thread_local! {
    static PAL: RefCell<Option<Pal>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
}

fn put(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

fn with<T>(f: impl FnOnce(&mut Pal) -> T) -> Option<T> {
    PAL.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

fn hand(i: In) {
    if !LIVE.load(Ordering::Acquire) {
        return;
    }
    INBOX.lock().unwrap().push_back(i);
    let h = WINDOW.load(Ordering::Acquire);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as _)), RING, WPARAM(0), LPARAM(0)) };
    }
}

/// Сообщение питомцу из любого потока: `on`, `id`, `wear`, `do`.
pub fn tell(v: Value) {
    hand(In::Say(v));
}

/// Играет ли музыка: под неё он танцует.
pub fn music(on: bool) {
    MUSIC.store(on, Ordering::Relaxed);
}

/// Питомец на столе. Окно открывается, когда его попросили в первый раз; ушёл домой: спит и ничего не держит.
pub struct Host {
    thread: Option<JoinHandle<()>>,
    last: Cell<(Spot, i32)>,
}

impl Host {
    /// Просьба островка. `act`: что питомец просит у программы.
    pub fn hang(pal: &mut Option<Host>, v: &Value, at: Option<(Spot, i32)>, act: impl Fn(Value) + Send + 'static) {
        if pal.is_none() && v["on"] == true {
            let Some((spot, isle)) = at else { return };
            *pal = Host::open(spot, isle, Box::new(act));
        }
        tell(v.clone());
    }

    fn open(spot: Spot, isle: i32, act: Box<dyn Fn(Value) + Send>) -> Option<Host> {
        INBOX.lock().unwrap().clear();
        LIVE.store(true, Ordering::Release);
        let (tell, told) = channel();
        let thread = std::thread::Builder::new().name("pal".into()).spawn(move || unsafe {
            let ok = make(spot, isle, act).is_ok();
            let _ = tell.send(ok);
            if ok {
                run();
            }
            LIVE.store(false, Ordering::Release);
            WINDOW.store(0, Ordering::Release);
        });
        let host = Host { thread: Some(thread.ok()?), last: Cell::new((spot, isle)) };
        told.recv().unwrap_or(false).then_some(host)
    }

    /// Зовётся раз в секунду вместе с местом островка. Ничего не сменилось: спящего не будим.
    pub fn place(&self, spot: Spot, isle: i32) {
        if self.last.replace((spot, isle)) != (spot, isle) {
            hand(In::Place(spot, isle));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        hand(In::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn make(spot: Spot, isle: i32, act: Box<dyn Fn(Value) + Send>) -> Result<()> {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let module = GetModuleHandleW(None)?;
    let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_HAND)?, ..Default::default() };
    RegisterClassW(&class);
    let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let h = CreateWindowExW(style, CLASS, w!("OstrovokPal"), WS_POPUP, spot.x, spot.y, 100, 100, None, None, Some(module.into()), None)?;
    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    // окно почти во весь экран, но это не игра: панель задач из-за него прятаться не должна
    let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
    let room = Room { wide: spot.w as f32 / spot.scale as f32, tall: spot.h as f32 / spot.scale as f32, floor: spot.h as f32 / spot.scale as f32, low: 0, high: 0 };
    let mut pal = Pal {
        h, spot, isle, act, p: None, life: Life::new(room, 0x9e3779b9 ^ std::process::id()), born: Instant::now(), now: 0.0, last: 0.0, on: false, out: false, live: false, solid: false, top: false, listens: false,
        looked: -9.0, lost: None, away: 0.0, mouse: None, moved: -9.0, down: None, tapped: -9.0, peak: 0.0, alone: false, night: false, sea: None, leaves: false,
    };
    pal.life.still = still();
    WINDOW.store(h.0 as isize, Ordering::Release);
    PAL.with(|c| *c.borrow_mut() = Some(pal));
    Ok(())
}

unsafe fn run() {
    let (mut m, mut moving) = (MSG::default(), false);
    loop {
        if moving {
            with(|i| i.p.as_ref().inspect(|p| p.wait()).is_some());
        }
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT {
                PAL.with(|v| v.borrow_mut().take());
                return;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let Some((live, wake, close)) = with(|i| {
            let close = i.turn();
            (i.live && i.out, i.wake(), close)
        }) else { continue };
        if close {
            PAL.with(|v| v.borrow_mut().take());
            let _ = DestroyWindow(HWND(WINDOW.swap(0, Ordering::AcqRel) as _));
            continue;
        }
        moving = live;
        if !live {
            with(|i| i.p.as_mut().map(|p| p.doze()).is_some());
            MsgWaitForMultipleObjectsEx(None, wake, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = ((l.0 & 0xFFFF) as i16 as i32, (l.0 >> 16 & 0xFFFF) as i16 as i32);
    match m {
        // само движение ничего не меняет, оно только будит цикл: место курсора спросят там
        RING | WM_DPICHANGED | WM_MOUSEMOVE => {}
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            SetCapture(h);
            put(Ev::Down(x, y));
        }
        WM_LBUTTONUP => {
            put(Ev::Up);
            let _ = ReleaseCapture();
        }
        WM_RBUTTONUP => put(Ev::Right),
        WM_CAPTURECHANGED => put(Ev::Lost),
        #[cfg(debug_assertions)]
        WM_COPYDATA => {
            let c = &*(l.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
            let Ok(v) = serde_json::from_slice::<Value>(crate::sys::mail(c)) else { return LRESULT(0) };
            if c.dwData != 9 || !quiet() {
                return LRESULT(0);
            }
            hand(In::Say(v));
            return LRESULT(1);
        }
        WM_CLOSE => {}
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

struct Pal {
    h: HWND,
    spot: Spot,
    /// Середина островка, пикселей от начала общего стола.
    isle: i32,
    act: Box<dyn Fn(Value) + Send>,
    p: Option<Paint>,
    life: Life,
    born: Instant,
    now: f64,
    last: f64,
    /// Включён в настройках.
    on: bool,
    /// Выключили: доиграет прощание и спрячется.
    leaves: bool,
    /// Сейчас на столе, а не в островке.
    out: bool,
    live: bool,
    /// Окно ловит мышь: курсор на питомце.
    solid: bool,
    /// Поднято вслед за столом, который Windows вынесла вперёд.
    top: bool,
    listens: bool,
    /// Когда в последний раз смотрели, что вокруг, и с какого времени стола не видно.
    looked: f64,
    lost: Option<f64>,
    /// Когда ушёл в островок.
    away: f64,
    mouse: Option<(i32, i32)>,
    moved: f64,
    /// Где нажали.
    down: Option<(i32, i32)>,
    tapped: f64,
    /// Самое громкое за последнее время: тихая музыка тоже музыка.
    peak: f32,
    alone: bool,
    night: bool,
    sea: Option<Sea>,
}

impl Pal {
    fn turn(&mut self) -> bool {
        let idle = !self.live;
        self.now = self.born.elapsed().as_secs_f64();
        loop {
            let Some(i) = INBOX.lock().unwrap().pop_front() else { break };
            match i {
                In::Say(v) => self.heard(&v),
                In::Place(spot, isle) => {
                    let moved = (spot.x, spot.y) != (self.spot.x, self.spot.y);
                    let new = spot != self.spot;
                    (self.spot, self.isle) = (spot, isle);
                    if new {
                        self.looked = -9.0;
                    }
                    // островок ушёл на другой экран: питомец выпрыгнет из него уже там
                    if self.out && moved {
                        self.hide();
                    }
                }
                In::Close => return true,
            }
        }
        // игра на весь экран или выключен: ни кадра и ни одного лишнего пробуждения
        if !self.on || self.spot.covered {
            if self.out {
                self.hide();
            }
            return false;
        }
        if self.now - self.looked > if self.out { 0.5 } else { 0.7 } {
            self.looked = self.now;
            self.look();
        }
        if !self.out {
            return false;
        }
        self.point();
        // после покоя первый шаг короткий: иначе движение началось бы со скачка
        let dt = if idle { 0.004 } else { (self.now - self.last) as f32 }.clamp(0.0, 0.05);
        self.last = self.now;
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            self.click(e);
        }
        if self.life.held() {
            if let Some(at) = self.mouse.map(|m| self.world(m)) {
                self.life.carry(at, dt);
            }
        }
        let near = self.near();
        let busy = self.life.step(self.now, dt, &near);
        if (busy || !idle) && self.frame().is_none() {
            // видеокарта пропала: в следующий раз с новой
            self.p = None;
            self.life.pet.fresh();
            self.live = false;
            return false;
        }
        self.live = busy;
        if self.listens != self.life.listens() {
            self.listens = !self.listens;
            (self.act)(json!({"t": "beat", "on": self.listens && MUSIC.load(Ordering::Relaxed)}));
        }
        if !self.life.pet.on && !busy {
            self.hide();
        }
        false
    }

    /// Через сколько миллисекунд проснуться самому.
    fn wake(&self) -> u32 {
        if !self.on || self.spot.covered {
            return u32::MAX;
        }
        if !self.out {
            return 700;
        }
        let own = ((self.life.next() - self.now).clamp(0.0, 60.0) * 1000.0) as u32 + 1;
        // пока мышь лежит или далеко, спрашивать о ней часто незачем
        let near = self.mouse.map(|m| self.world(m)).is_some_and(|(x, y)| (x - self.life.at.0).hypot(y - self.life.at.1) < 260.0);
        let poll = if self.alone { 1000 } else if self.now - self.moved > 3.0 { 250 } else if near { 40 } else { 120 };
        own.min(poll)
    }

    fn heard(&mut self, v: &Value) {
        match v["on"].as_bool() {
            Some(true) => {
                (self.on, self.looked) = (true, -9.0);
                if std::mem::take(&mut self.leaves) && self.out {
                    self.hide();
                }
            }
            Some(false) if self.out && !self.life.still => {
                (self.leaves, self.live) = (true, true);
                self.life.leave(self.now);
            }
            Some(false) => self.on = false,
            None => {}
        }
        if let Some(id) = v["id"].as_str() {
            self.life.pet.dress(id, v["wear"].as_str().unwrap_or("none"));
            self.live |= self.out;
        }
        if let Some(what) = v["do"].as_str() {
            self.life.ask(what);
            self.live |= self.out;
        }
        #[cfg(debug_assertions)]
        if v["report"] == true {
            crate::log::note(self.life.report().to_string());
        }
    }

    /// Точка экрана в единицах питомца: от левого верхнего угла его экрана.
    fn world(&self, (x, y): (i32, i32)) -> (f32, f32) {
        let k = self.spot.scale as f32;
        ((x - self.spot.x) as f32 / k, (y - self.spot.y) as f32 / k)
    }

    /// Что вокруг: где пол, где видно стол, не ушёл ли человек. Дважды в секунду.
    fn look(&mut self) {
        let s = self.spot;
        let k = s.scale as f32;
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let known = unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x: s.x + s.w / 2, y: s.y + s.h / 2 }, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() };
        let bottom = if known && !quiet() { i.rcWork.bottom.clamp(s.y + s.h / 2, s.y + s.h) } else { s.y + s.h };
        let floor = (bottom - s.y) as f32 / k - 5.0;
        // выехавший док мышь пропускает насквозь, но питомца собой закрывает
        let dock = dock::SHOWN.load(Ordering::Relaxed).then(|| *dock::AREA.lock().unwrap());
        let seen = |y: i32| {
            (0..COLS as i32).fold(0u32, |all, n| {
                let at = POINT { x: s.x + s.w * (2 * n + 1) / (2 * COLS as i32), y };
                let under = dock.is_some_and(|a| (a.left..a.right).contains(&at.x) && (a.top..a.bottom).contains(&y));
                all | ((!under && on_desk(unsafe { WindowFromPoint(at) })) as u32) << n
            })
        };
        // на экране блокировки активного окна нет совсем
        let shut = !quiet() && unsafe { GetForegroundWindow() }.is_invalid();
        let (low, high) = if quiet() { (u32::MAX, u32::MAX) } else if shut { (0, 0) } else { (seen(bottom - (30.0 * k) as i32), seen(s.y + s.h * 45 / 100)) };
        self.life.settle(Room { wide: s.w as f32 / k, tall: s.h as f32 / k, floor, low, high });
        self.life.still = still();
        self.alone = !quiet() && (idle() > ALONE || self.now - self.moved > STILL);
        self.night = {
            let hour = Moment::now().hour;
            !(6..23).contains(&hour)
        };
        // обои могли включить, выключить или перезапустить: память у них каждый раз новая
        self.sea = Sea::open();
        let closed = low == 0 && !self.life.held();
        self.lost = closed.then(|| self.lost.unwrap_or(self.now));
        if self.out && self.lost.is_some_and(|t| self.now - t > HOME) {
            // стол закрыт окнами: смотреть не на что, уходит в островок
            self.hide();
        } else if !self.out && !closed {
            self.show();
        }
        if self.out {
            self.seat();
            self.sink();
        } else if self.p.is_some() && self.now - self.away > 60.0 {
            self.p = None;
            self.life.pet.fresh();
        }
    }

    /// Ставит окно на его экран. Верхнюю строчку не занимаем: окно во весь экран Windows приняла бы за игру.
    fn seat(&self) {
        let (s, mut a) = (self.spot, RECT::default());
        unsafe {
            let _ = GetWindowRect(self.h, &mut a);
            if (a.left, a.top, a.right - a.left, a.bottom - a.top) != (s.x, s.y + 1, s.w, s.h - 1) {
                let _ = SetWindowPos(self.h, None, s.x, s.y + 1, s.w, s.h - 1, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    /// Выходит на стол: выпрыгивает из островка.
    fn show(&mut self) {
        let s = self.spot;
        self.seat();
        let _ = unsafe { SetWindowPos(self.h, Some(HWND_BOTTOM), 0, 0, 0, 0, KEEP) };
        self.top = false;
        self.now = self.born.elapsed().as_secs_f64();
        if self.p.is_none() && self.renew().is_none() {
            return;
        }
        let x = (self.isle - s.x) as f32 / s.scale as f32;
        self.life.arrive(self.now, x);
        // пока был в островке, за курсором не следил
        (self.moved, self.alone) = (self.now, false);
        (self.out, self.live, self.lost) = (true, true, None);
        if self.frame().is_none() {
            (self.p, self.out) = (None, false);
            return;
        }
        let _ = unsafe { ShowWindow(self.h, SW_SHOWNOACTIVATE) };
        self.sink();
        self.told();
    }

    fn hide(&mut self) {
        let _ = unsafe { ShowWindow(self.h, SW_HIDE) };
        if std::mem::take(&mut self.leaves) {
            self.on = false;
        }
        (self.out, self.live, self.down, self.away, self.lost) = (false, false, None, self.now, None);
        EVENTS.with(|q| q.borrow_mut().clear());
        self.solidify(false);
        if std::mem::take(&mut self.listens) {
            (self.act)(json!({"t": "beat", "on": false}));
        }
        if !self.on || self.spot.covered {
            // выключен или идёт игра: видеопамять ей нужнее
            self.p = None;
            self.life.pet.fresh();
        }
        self.told();
    }

    /// Островку: питомец на столе, место в капсуле свободно.
    fn told(&self) {
        (self.act)(json!({"t": "pal", "out": self.out}));
    }

    fn renew(&mut self) -> Option<()> {
        let k = self.spot.scale as f32;
        self.life.pet.fresh();
        let size = ((SHEET.0 * k).round() as u32, (SHEET.1 * k).round() as u32);
        let mut p = Paint::new(self.h, size, k, Card::wake().ok()?).ok()?;
        // долгие движения: шестидесяти кадров в секунду хватает
        p.pace = calm(self.h);
        self.p = Some(p);
        Some(())
    }

    fn frame(&mut self) -> Option<()> {
        if self.p.as_ref().is_none_or(|p| p.scale != self.spot.scale as f32) {
            self.p = None;
            self.renew()?;
        }
        let p = self.p.as_mut()?;
        p.begin();
        self.life.draw(p);
        p.end().ok()?;
        let k = self.spot.scale as f32;
        // окно начинается на строчку ниже экрана
        p.carry((self.life.at.0 - FEET.0) * k, (self.life.at.1 - FEET.1) * k - 1.0).ok()
    }

    /// Держится над самым столом и под всеми окнами.
    fn sink(&mut self) {
        if quiet() {
            return;
        }
        unsafe {
            let front = GetForegroundWindow();
            let ahead = !front.is_invalid() && front != self.h && on_desk(front);
            // Win+D выносит стол над обычными окнами, и питомец оказался бы за ним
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
                None => {}
            }
        }
    }

    // ---------- мышь ----------

    /// Где курсор, и не на питомце ли он.
    fn point(&mut self) {
        let mut c = POINT::default();
        if quiet() || unsafe { GetCursorPos(&mut c) }.is_err() {
            return;
        }
        if self.mouse != Some((c.x, c.y)) {
            (self.mouse, self.moved) = (Some((c.x, c.y)), self.now);
        }
        // чужое окно над питомцем: нажатия принадлежат ему
        let over = self.life.has(self.world((c.x, c.y))) && (self.solid || on_desk(unsafe { WindowFromPoint(c) }));
        self.solidify(over || self.life.held() || self.down.is_some());
    }

    /// Пока курсор не на питомце, окно прозрачно для нажатий.
    fn solidify(&mut self, on: bool) {
        if self.solid == on {
            return;
        }
        self.solid = on;
        unsafe {
            let was = GetWindowLongPtrW(self.h, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.h, GWL_EXSTYLE, if on { was & !bit } else { was | bit });
            if !on && GetCapture() == self.h {
                let _ = ReleaseCapture();
            }
        }
    }

    fn click(&mut self, e: Ev) {
        match e {
            Ev::Down(x, y) => {
                let at = (x + self.spot.x, y + self.spot.y + 1);
                if self.life.has(self.world(at)) {
                    self.down = Some(at);
                }
            }
            Ev::Up | Ev::Lost => {
                let Some(_) = self.down.take() else { return };
                if self.life.held() {
                    self.life.throw();
                } else if matches!(e, Ev::Up) {
                    // второй щелчок подряд: автомат
                    let double = unsafe { GetDoubleClickTime() } as f64 / 1000.0;
                    if self.now - self.tapped < double {
                        self.tapped = -9.0;
                        self.life.ask("gun");
                    } else {
                        self.tapped = self.now;
                        self.life.pat();
                        (self.act)(json!({"t": "pal", "pat": true}));
                    }
                }
                self.live = true;
            }
            Ev::Right => {
                self.life.ask("show");
                self.live = true;
            }
        }
    }

    /// Курсор сдвинулся с нажатой кнопкой: питомца взяли.
    fn drags(&mut self) {
        let (Some(from), Some(to)) = (self.down, self.mouse) else { return };
        if !self.life.held() && ((to.0 - from.0) as f32).hypot((to.1 - from.1) as f32) > 5.0 * self.spot.scale as f32 {
            self.life.grab(self.world(from));
            self.live = true;
        }
    }

    fn near(&mut self) -> Near {
        self.drags();
        let desk = self.mouse.filter(|m| self.solid || !quiet() && on_desk(unsafe { WindowFromPoint(POINT { x: m.0, y: m.1 }) }));
        let inside = |c: &(f32, f32)| c.0 >= 0.0 && c.1 >= 0.0 && c.0 < self.life.room.wide && c.1 < self.life.room.tall;
        let music = MUSIC.load(Ordering::Relaxed).then(|| {
            let v = crate::sys::LEVEL.load(Ordering::Relaxed) as f32;
            self.peak = (self.peak * 0.995).max(v).max(8.0);
            v / self.peak
        });
        Near {
            cursor: desk.map(|m| self.world(m)).filter(inside),
            sea: self.sea.as_ref().and_then(|s| s.look((self.spot.x, self.spot.y))),
            music,
            night: self.night,
            alone: self.alone,
        }
    }
}

/// Сколько миллисекунд никто не трогает мышь и клавиатуру.
fn idle() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let _ = unsafe { GetLastInputInfo(&mut i) };
    unsafe { windows::Win32::System::SystemInformation::GetTickCount() }.wrapping_sub(i.dwTime)
}

/// Проверка: один питомец без остального островка. С `OSTROVOK_QUIET` за краем экрана, просьбы приходят в WM_COPYDATA.
#[cfg(debug_assertions)]
pub fn serve() {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let scale = std::env::var("OSTROVOK_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let spot = Spot { x: if quiet() { -4000 } else { 0 }, y: 0, w, h, scale, covered: false };
    let mut pal = None;
    Host::hang(&mut pal, &json!({"on": true, "id": "cat", "wear": "none"}), Some((spot, spot.x + w / 2)), |v| println!("{v}"));
    while pal.is_some() {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
