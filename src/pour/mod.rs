//! Окна утекают в свой значок в доке и выливаются обратно.
//!
//! Сворачивание чужих окон рисует Windows, вмешаться в него нельзя, а подсаживать свой код в чужие программы мы не станем.
//! Поэтому прямо под окно заранее ложится его точная картинка. Окно исчезает, картинка остаётся на том же месте, и дальше
//! движется уже она. Заранее, это когда щёлкнули по значку в доке или подвели курсор к кнопке «Свернуть».
//! Не успели или не вышло: окно сворачивает сама Windows, как обычно.
//!
//! Картинка живёт в видеопамяти доли секунды, никуда не пишется и не отправляется.
mod lens;
mod mesh;
mod veil;

use crate::{bar, dock, log};
use lens::Lens;
use mesh::{Gpu, Mesh, Spot};
pub use veil::holds;
use veil::{Hidden, Veil};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Сколько длится путь туда и обратно, секунды.
const DOWN: f32 = 0.27;
const UP: f32 = 0.24;
/// Сколько миллисекунд нужно вернувшемуся окну, чтобы дорисовать себя. Обычно они проходят, пока картинка ещё летит.
const LAND: Duration = Duration::from_millis(130);
/// Курсор пробегает по значкам дока: столько он должен простоять, чтобы готовить картинку.
const STAY: u64 = 30;
/// Столько видеокарта ждёт следующего раза.
const IDLE: Duration = Duration::from_secs(60);

/// Куда течь: значок в доке, окно дока и экран под ним. Всё в пикселях экрана.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub icon: RECT,
    pub over: isize,
    pub screen: RECT,
}

enum Ask {
    Down(isize),
    Up(isize),
    /// Курсор у кнопки «Свернуть» этого окна.
    Near(isize),
    Far,
    /// Курсор на значке дока. Что сделает щелчок: `true` свернёт это окно, `false` вернёт. 0: курсор ушёл.
    Soon(isize, bool),
    /// Курсор на доке: разбудить видеокарту, пока не щёлкнули.
    Warm,
    Close,
}

static ON: AtomicBool = AtomicBool::new(false);
static ASKS: Mutex<VecDeque<Ask>> = Mutex::new(VecDeque::new());
/// Номер потока; 0: его нет.
static WHO: AtomicU32 = AtomicU32::new(0);
/// С какого мгновения поток занят просьбой; 0: свободен. Застрял: окнами снова занимается Windows.
static BUSY: AtomicU64 = AtomicU64::new(0);
static WORK: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// Для отчёта: туда, обратно, обычным путём.
static DONE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Включить или выключить. Выключая, ждёт, пока поток вернёт всё, как было.
pub fn set(on: bool) {
    let Ok(mut work) = WORK.lock() else { return };
    if on == work.is_some() {
        return;
    }
    if on {
        ASKS.lock().unwrap().clear();
        ON.store(true, Ordering::Release);
        *work = std::thread::Builder::new().name("pour".into()).spawn(run).ok();
    } else {
        ask(Ask::Close);
        ON.store(false, Ordering::Release);
        let _ = work.take().map(|t| t.join());
    }
}

fn ask(a: Ask) -> bool {
    let since = BUSY.load(Ordering::Acquire);
    if !ON.load(Ordering::Acquire) || since != 0 && unsafe { GetTickCount64() }.saturating_sub(since) > 3000 {
        return false;
    }
    ASKS.lock().unwrap().push_back(a);
    let who = WHO.load(Ordering::Acquire);
    // поток ещё просыпается: просьбы он прочтёт сам, как только сможет
    who == 0 || unsafe { PostThreadMessageW(who, WM_APP, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Свернуть окно в док. false: сделать это обычным путём.
pub fn down(h: HWND) -> bool {
    ask(Ask::Down(h.0 as isize))
}

/// Вернуть свёрнутое окно. false: сделать это обычным путём.
pub fn up(h: HWND) -> bool {
    ask(Ask::Up(h.0 as isize))
}

pub fn warm() {
    ask(Ask::Warm);
}

/// Курсор встал на значок дока: приготовить картинку окна до щелчка. 0: ушёл.
pub fn soon(h: isize, min: bool) {
    ask(Ask::Soon(h, min));
}

/// Курсор сдвинулся. `was`: у чьей кнопки он был.
pub fn over(c: POINT, moved: bool, was: &mut isize) {
    if !ON.load(Ordering::Relaxed) || !moved && *was == 0 {
        return;
    }
    let now = unsafe { button(c) }.map_or(0, |h| h.0 as isize);
    if std::mem::replace(was, now) != now {
        ask(if now != 0 { Ask::Near(now) } else { Ask::Far });
    }
}

/// На экране игра: у кнопки никого нет.
pub fn far(was: &mut isize) {
    if std::mem::take(was) != 0 {
        ask(Ask::Far);
    }
}

/// Окно, к чьей кнопке «Свернуть» подвели курсор.
unsafe fn button(c: POINT) -> Option<HWND> {
    let at = WindowFromPoint(c);
    let h = GetAncestor(at, GA_ROOT);
    let f = frame(h)?;
    let k = GetDpiForWindow(h).max(96) as f32 / 96.0;
    let (x, y) = ((f.right - c.x) as f32 / k, (c.y - f.top) as f32 / k);
    if !(0.0..46.0).contains(&y) || !(44.0..200.0).contains(&x) || GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0 == 0 {
        return None;
    }
    let hit = |h: HWND| {
        let mut out = 0usize;
        let l = LPARAM(((c.y as u16 as u32) << 16 | c.x as u16 as u32) as isize);
        let ok = SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), l, SMTO_ABORTIFHUNG | SMTO_BLOCK, 30, Some(&mut out)).0 != 0;
        if ok { out as i32 } else { 0 }
    };
    let said = [hit(at), if at == h { 0 } else { hit(h) }];
    if said.contains(&(HTMINBUTTON as i32)) {
        return Some(h);
    }
    // обычный заголовок Windows: чужим она про него отвечает по меркам старых узких кнопок, но помнит, где нарисовала их
    if said.contains(&(HTCAPTION as i32)) {
        let (mut all, mut win) = (RECT::default(), RECT::default());
        let known = DwmGetWindowAttribute(h, DWMWA_CAPTION_BUTTON_BOUNDS, &mut all as *mut _ as _, size_of::<RECT>() as u32).is_ok() && GetWindowRect(h, &mut win).is_ok();
        return (known && first(all, POINT { x: c.x - win.left, y: c.y - win.top })).then_some(h);
    }
    // программа рисует кнопки сама и Windows о них не говорит (Discord, Steam): третья справа обычно «Свернуть»
    let own = said[0] == HTCLIENT as i32 && (56.0..150.0).contains(&x) && y < 38.0;
    own.then_some(h)
}

/// Точка на первой из трёх кнопок заголовка. `all`: место всех трёх.
fn first(all: RECT, c: POINT) -> bool {
    let one = (all.right - all.left) / 3;
    one > 0 && (all.left..=all.left + one).contains(&c.x) && (all.top..all.bottom).contains(&c.y)
}

/// Видимые края окна, без невидимых полей вокруг.
fn frame(h: HWND) -> Option<RECT> {
    let mut f = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as _, size_of::<RECT>() as u32) }.ok()?;
    (f.right - f.left > 60 && f.bottom - f.top > 30).then_some(f)
}

fn iconic(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool()
}

/// Своя анимация Windows у этого окна. Отвечает, послушалась ли: окну с правами администратора мы не указ.
fn still(h: HWND, on: bool) -> bool {
    let off = BOOL(on as i32);
    unsafe { DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4) }.is_ok()
}

thread_local! {
    /// Окно, которое только что начало сворачиваться.
    static FELL: Cell<isize> = const { Cell::new(0) };
}

unsafe extern "system" fn fell(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 {
        FELL.set(h.0 as isize);
    }
}

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn pump() {
    let mut m = MSG::default();
    unsafe {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

/// Ждать, пока сбудется, но не дольше `ms`.
fn until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let from = Instant::now();
    loop {
        pump();
        if f() {
            return true;
        }
        if from.elapsed() > Duration::from_millis(ms) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn run() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        pump(); // очередь сообщений появляется с первым вопросом о ней
        WHO.store(GetCurrentThreadId(), Ordering::Release);
    }
    let mut all = Pour::new(bar::mark, dock::show, restore);
    all.veil = Veil::new().ok();
    match &all.veil {
        Some(v) => v.heal(),
        None => log::note("окна в док: прятать окна оболочка не умеет"),
    }
    loop {
        pump();
        while let Some(a) = next() {
            BUSY.store(unsafe { GetTickCount64() }.max(1), Ordering::Release);
            let go = all.answer(a);
            // пока окно текло, курсор ушёл на другое место: это важнее всего, что было раньше
            if let Some(a) = all.after.take() {
                ASKS.lock().unwrap().push_back(a);
            }
            BUSY.store(0, Ordering::Release);
            if !go {
                WHO.store(0, Ordering::Release);
                return;
            }
        }
        all.tend();
        let ms = if all.ready.is_some() { 30 } else if all.mesh.is_some() { 5000 } else { u32::MAX };
        unsafe { MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}

fn next() -> Option<Ask> {
    ASKS.lock().unwrap().pop_front()
}

/// Есть ли просьба поважнее, чем готовиться заранее.
fn asked() -> bool {
    ASKS.lock().unwrap().iter().any(|a| !matches!(a, Ask::Warm))
}

fn restore(h: HWND) {
    let _ = unsafe { ShowWindowAsync(h, SW_RESTORE) };
}

/// Картинка окна наготове.
struct Ready {
    h: HWND,
    lens: Lens,
    at: RECT,
    mark: Mark,
    hook: HWINEVENTHOOK,
}

/// Лист, на котором течёт окно: где он на экране и куда по нему течь.
#[derive(Clone, Copy)]
struct Sheet {
    at: RECT,
    win: Spot,
    to: Spot,
    k: f32,
}

struct Pour {
    glass: HWND,
    mesh: Option<Mesh>,
    ready: Option<Ready>,
    /// Картинка свёрнутого окна, на значке которого стоит курсор.
    early: Option<(HWND, Lens)>,
    /// Приготовились по просьбе дока, а не у кнопки «Свернуть».
    docked: bool,
    veil: Option<Veil>,
    /// Спрятанное окно показалось раньше времени: на этом компьютере так больше не делаем.
    slipped: bool,
    /// Когда окно вернулось: рисовать себя оно начинает ещё спрятанным.
    back: Option<Instant>,
    /// Последнее, что случилось с курсором, пока текло окно.
    after: Option<Ask>,
    used: Instant,
    /// Где стояли окна, которые сворачивали мы: прижатое к краю Windows возвращает туда же, а сказать об этом не может.
    was: HashMap<isize, RECT>,
    /// Пустой край у картинок окон, см. `gap` и `Lens::edge`: он одинаков у похожих, и меряем его один раз.
    gaps: HashMap<(bool, i32), (i32, i32)>,
    mark: fn(isize) -> Option<Mark>,
    /// Вернуть окно и сделать его активным.
    show: fn(HWND),
    /// Только вернуть: оно ещё спрятано.
    open: fn(HWND),
    /// Сколько ждали от щелчка до первого движения: всего миллисекунд, сколько раз, дольше всего.
    wait: [u32; 3],
    /// О чём уже написали в журнал.
    told: Vec<&'static str>,
    /// Сколько раз подряд не успели.
    late: u32,
    count: Instant,
}

/// Почему сворачивает Windows.
type No = &'static str;

impl Pour {
    fn new(mark: fn(isize) -> Option<Mark>, show: fn(HWND), open: fn(HWND)) -> Pour {
        let now = Instant::now();
        Pour {
            glass: HWND::default(), mesh: None, ready: None, early: None, docked: false, veil: None, slipped: false, back: None, after: None, used: now, was: HashMap::new(), gaps: HashMap::new(), mark, show, open,
            wait: [0; 3], told: Vec::new(), late: 0, count: now,
        }
    }

    fn answer(&mut self, a: Ask) -> bool {
        match a {
            Ask::Down(h) => self.down(HWND(h as _)),
            Ask::Up(h) => self.up(HWND(h as _)),
            Ask::Near(h) => {
                if self.ready.as_ref().is_none_or(|r| r.h.0 as isize != h) {
                    self.part();
                    if let Err(why) = self.arm(HWND(h as _)) {
                        self.tell(why);
                    }
                }
                self.docked = false;
            }
            Ask::Far => self.part(),
            Ask::Soon(h, min) => self.soon(HWND(h as _), min),
            Ask::Warm => drop(self.wake()),
            Ask::Close => {
                self.free();
                self.mesh = None;
                if !self.glass.is_invalid() {
                    let _ = unsafe { DestroyWindow(self.glass) };
                }
                return false;
            }
        }
        true
    }

    /// Дела между просьбами.
    fn tend(&mut self) {
        if self.fallen() {
            return self.fall();
        }
        if let Some(r) = &self.ready {
            if frame(r.h) != Some(r.at) {
                return self.part(); // подвинули или закрыли
            }
            // в окне что-то сменилось: картинка под ним должна быть такой же
            if let (Some(pic), Some(m)) = (r.lens.look(), &mut self.mesh) {
                let s = Sheet::of(r.at, &r.mark);
                let _ = m.take(&pic, r.lens.size).and_then(|_| m.draw(s.win, s.to, 0.0, 1.0, s.k, false));
            }
        } else if self.mesh.is_some() && self.used.elapsed() > IDLE {
            (self.early, self.mesh) = (None, None);
            if self.count.elapsed() > Duration::from_secs(1200) {
                self.count = Instant::now();
                let [a, b, c] = [0, 1, 2].map(|n| DONE[n].swap(0, Ordering::Relaxed));
                let [sum, n, most] = std::mem::take(&mut self.wait);
                log::note(format!("окна в док: туда {a}, обратно {b}, обычным путём {c}, до движения {} мс, дольше всего {most} мс", sum / n.max(1)));
            }
        }
    }

    /// Курсор на значке дока: приготовить то, что понадобится при щелчке. Не вышло: по щелчку попробуем ещё раз.
    fn soon(&mut self, h: HWND, min: bool) {
        if h.is_invalid() && !self.docked {
            return; // картинка ждёт у кнопки «Свернуть», док тут ни при чём
        }
        let small = iconic(h);
        if if small { self.early.as_ref().is_some_and(|e| e.0 == h) } else { min && self.ready.as_ref().is_some_and(|r| r.h == h) } {
            return;
        }
        self.part();
        (self.early, self.docked) = (None, false);
        if h.is_invalid() || !small && !min || until(STAY, asked) {
            return;
        }
        self.docked = true;
        if !small {
            let _ = self.arm(h);
        } else if self.late < 3 {
            self.early = self.snap(h).ok().map(|l| (h, l));
        }
    }

    /// Картинка свёрнутого окна.
    fn snap(&mut self, h: HWND) -> Result<Lens, No> {
        let full = whole(h);
        self.shoot(h, full.map(|a| (a.right - a.left, a.bottom - a.top)), full.is_some())
    }

    /// Спрятать окно, пока вместо него движется картинка. Не вышло: вернётся, когда она долетит.
    fn cloak(&mut self, h: HWND) -> Option<Hidden> {
        // уже спрятано не нами: окно с другого рабочего стола
        if self.slipped || veil::cloaked(h) {
            return None;
        }
        if self.veil.is_none() {
            self.veil = Veil::new().ok(); // проводник перезапускали, и прежняя связь с ним оборвалась
        }
        let it = self.veil.as_ref()?.hide(h);
        if it.is_err() {
            self.veil = None;
        }
        it.ok()
    }

    /// Картинка тронулась с места. `from`: когда попросили.
    fn moved(&mut self, from: Instant) {
        let ms = from.elapsed().as_millis() as u32;
        self.wait = [self.wait[0] + ms, self.wait[1] + 1, self.wait[2].max(ms)];
    }

    fn tell(&mut self, why: No) {
        DONE[2].fetch_add(1, Ordering::Relaxed);
        if !why.is_empty() && !self.told.contains(&why) {
            self.told.push(why);
            log::note(format!("окна в док, обычным путём: {why}"));
        }
    }

    /// Видеокарта и окно, на котором рисуем.
    fn wake(&mut self) -> Result<(), No> {
        self.used = Instant::now();
        if self.mesh.is_some() {
            return Ok(());
        }
        unsafe {
            if self.glass.is_invalid() {
                let module = GetModuleHandleW(None).map_err(|_| "окно")?;
                let class = WNDCLASSW { lpfnWndProc: Some(plain), hInstance: module.into(), lpszClassName: w!("OstrovokPour"), ..Default::default() };
                RegisterClassW(&class);
                let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                self.glass = CreateWindowExW(style, w!("OstrovokPour"), None, WS_POPUP, 0, 0, 8, 8, None, None, Some(module.into()), None).map_err(|_| "окно")?;
                let _ = SetLayeredWindowAttributes(self.glass, COLORREF(0), 255, LWA_ALPHA);
                still(self.glass, true);
            }
            let gpu = Gpu::wake().map_err(|_| "нет видеокарты")?;
            self.mesh = Some(Mesh::new(self.glass, (8, 8), gpu).map_err(|_| "видеокарта отказала")?);
        }
        Ok(())
    }

    /// Снять окно и запомнить картинку. `size`: видимая часть, если известна; `full`: окно развёрнуто.
    fn shoot(&mut self, h: HWND, size: Option<(i32, i32)>, full: bool) -> Result<Lens, No> {
        self.wake()?;
        self.early = None;
        let from = Instant::now();
        let mut hidden = 0;
        // окно просило не показывать себя на снимках: вместо него вышел бы чёрный прямоугольник
        if unsafe { GetWindowDisplayAffinity(h, &mut hidden) }.is_ok() && hidden != 0 {
            return Err("окно закрыто от снимков");
        }
        let m = self.mesh.as_mut().ok_or("")?;
        let (gaps, known) = (&self.gaps, Cell::new(false));
        let skip = |s| {
            let was = gaps.get(&gap(h, s, full));
            known.set(was.is_some());
            was.copied().unwrap_or_default()
        };
        let mut lens = Lens::new(h, size, skip, &m.gpu.d).map_err(|_| "картинку не дали")?;
        let mut pic = None;
        until(150, || {
            pic = lens.look();
            pic.is_some()
        });
        let mut pic = pic.ok_or("картинка не пришла")?;
        // чтобы посмотреть на точки, приходится ждать видеокарту: второй раз у похожих окон не меряем
        let room = if full { i32::MAX } else { field(h) };
        let empty = if known.get() || room == 0 { (0, 0) } else { lens.edge(&m.gpu, &pic).unwrap_or_default() };
        let empty = if fits(empty, room) { empty } else { (0, 0) };
        if empty != (0, 0) && lens.shift(empty).is_ok() {
            self.gaps.insert(gap(h, (lens.size.0 as i32, lens.size.1 as i32), full), lens.from);
            // первой ещё может прийти прежняя, несдвинутая
            until(100, || {
                let fresh = lens.look();
                let good = fresh.as_ref().is_some_and(|p| lens.edge(&m.gpu, p).is_ok_and(|e| e == (0, 0)));
                pic = fresh.unwrap_or_else(|| pic.clone());
                good
            });
        }
        if m.take(&pic, lens.size).is_err() {
            self.mesh = None; // видеокарту перезапустили: в следующий раз возьмём новую
            return Err("видеокарта пропала");
        }
        self.late = if from.elapsed() > Duration::from_millis(220) { self.late + 1 } else { 0 };
        Ok(lens)
    }

    /// Положить картинку окна точно под него.
    fn arm(&mut self, h: HWND) -> Result<(), No> {
        if self.late >= 3 {
            return Err("компьютер не успевает");
        }
        if iconic(h) || !unsafe { IsWindowVisible(h) }.as_bool() {
            return Err("");
        }
        let at = frame(h).ok_or("")?;
        let mark = (self.mark)(h.0 as isize).ok_or("")?; // такого окна в доке нет
        let mid = POINT { x: (at.left + at.right) / 2, y: (at.top + at.bottom) / 2 };
        if !within(mark.screen, mid) {
            return Err("другой экран");
        }
        let lens = self.shoot(h, Some((at.right - at.left, at.bottom - at.top)), unsafe { IsZoomed(h) }.as_bool())?;
        if frame(h) != Some(at) || iconic(h) {
            return Err(""); // пока снимали, окно ушло
        }
        let s = Sheet::of(at, &mark);
        self.lay(&s, h, 0.0, false).map_err(|_| "видеокарта отказала")?;
        if !still(h, true) {
            self.hide();
            return Err("окно не слушается");
        }
        let hook = unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, None, Some(fell), pid, 0, WINEVENT_OUTOFCONTEXT)
        };
        FELL.set(0);
        self.ready = Some(Ready { h, lens, at, mark, hook });
        Ok(())
    }

    /// Показать лист сразу под окном `under` в первом положении `t`.
    fn lay(&mut self, s: &Sheet, under: HWND, t: f32, shade: bool) -> windows::core::Result<()> {
        let (w, h) = (s.at.right - s.at.left, s.at.bottom - s.at.top);
        let m = self.mesh.as_mut().ok_or(E_FAIL)?;
        m.resize((w as u32, h as u32))?;
        m.draw(s.win, s.to, t, 1.0, s.k, shade)?;
        unsafe {
            let _ = SetWindowPos(self.glass, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetWindowPos(self.glass, Some(under), s.at.left, s.at.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            let _ = DwmFlush();
        }
        Ok(())
    }

    /// Поверх всех окон и виджетов, но под самим доком: окно ныряет за значок.
    fn lift(&self, dock: isize) {
        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            // просто «сразу под доком» мало: Windows кладёт такое окно к обычным, и всплывшее окно его закрывает.
            // А «поверх всех» она со второго раза молча пропускает, пока окно не вернёшь к обычным
            let _ = SetWindowPos(self.glass, Some(HWND_NOTOPMOST), 0, 0, 0, 0, keep);
            let _ = SetWindowPos(self.glass, Some(HWND_TOPMOST), 0, 0, 0, 0, keep);
            let _ = SetWindowPos(self.glass, Some(HWND(dock as _)), 0, 0, 0, 0, keep);
            if GetWindowLongPtrW(self.glass, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
                let _ = SetWindowPos(self.glass, Some(HWND_TOPMOST), 0, 0, 0, 0, keep);
            }
        }
    }

    fn hide(&mut self) {
        let _ = unsafe { ShowWindow(self.glass, SW_HIDE) };
        if let Some(m) = &mut self.mesh {
            m.forget();
        }
    }

    /// Окно, под которым лежит картинка, свернули.
    fn fallen(&self) -> bool {
        let told = FELL.replace(0);
        self.ready.as_ref().is_some_and(|r| told == r.h.0 as isize || iconic(r.h))
    }

    /// Курсора у кнопки больше нет. Но бывает, что это окно исчезло из-под него: свернулось, а известие об этом ещё в пути.
    fn part(&mut self) {
        if self.fallen() { self.fall() } else { self.free() }
    }

    /// Убрать картинку и вернуть окну анимацию Windows.
    fn free(&mut self) {
        if let Some(r) = self.ready.take() {
            let _ = unsafe { UnhookWinEvent(r.hook) };
            still(r.h, false);
            self.hide();
        }
    }

    fn down(&mut self, h: HWND) {
        let from = Instant::now();
        if self.ready.as_ref().is_none_or(|r| r.h != h) {
            self.free();
            if let Err(why) = self.arm(h) {
                self.tell(why);
                let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
                return;
            }
        }
        let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
        if until(400, || iconic(h)) {
            self.moved(from);
            self.fall();
        } else {
            self.free(); // программа задумалась или не захотела
        }
    }

    /// Окно исчезло, под ним осталась картинка: она и утекает.
    fn fall(&mut self) {
        let Some(r) = self.ready.take() else { return };
        let _ = unsafe { UnhookWinEvent(r.hook) };
        self.was.retain(|h, _| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        self.was.insert(r.h.0 as isize, r.at);
        let s = Sheet::of(r.at, &r.mark);
        self.lift(r.mark.over);
        drop(r.lens);
        let back = self.flow(r.h, &s, 0.0, 1.0);
        if back {
            self.land(r.h, &s, None);
        } else {
            self.hide();
            bar::gulp(r.h.0 as isize);
        }
        still(r.h, false);
        DONE[0].fetch_add(1, Ordering::Relaxed);
        self.used = Instant::now();
    }

    fn up(&mut self, h: HWND) {
        self.free();
        if let Err(why) = self.rise(h) {
            self.tell(why);
            still(h, false);
            self.hide();
            (self.show)(h);
        }
        self.used = Instant::now();
    }

    fn rise(&mut self, h: HWND) -> Result<(), No> {
        let from = Instant::now();
        if self.late >= 3 {
            return Err("компьютер не успевает");
        }
        if !iconic(h) {
            return Err("");
        }
        let mark = (self.mark)(h.0 as isize).ok_or("")?;
        let lens = match self.early.take() {
            Some((of, lens)) if of == h => lens,
            _ => self.snap(h)?,
        };
        let size = (lens.size.0 as i32, lens.size.1 as i32);
        let at = whole(h).or_else(|| self.home(h, size)).ok_or("неизвестно, где стояло окно")?;
        drop(lens);
        if !within(mark.screen, POINT { x: (at.left + at.right) / 2, y: (at.top + at.bottom) / 2 }) {
            return Err("другой экран");
        }
        if !still(h, true) {
            return Err("окно не слушается");
        }
        let s = Sheet::of(at, &mark);
        self.lay(&s, HWND_TOP, 1.0, true).map_err(|_| "видеокарта отказала")?;
        self.lift(mark.over);
        // само окно возвращается сразу, но спрятанным: пока картинка летит, программа успевает проснуться и нарисовать себя
        let hidden = self.cloak(h);
        if hidden.is_some() {
            (self.open)(h);
        }
        self.moved(from);
        if self.flow(h, &s, 1.0, -1.0) {
            self.land(h, &s, hidden);
        } else {
            // передумали по дороге: окно остаётся свёрнутым
            if hidden.is_some() {
                let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
                until(400, || iconic(h));
            }
            drop(hidden);
            self.hide();
            bar::gulp(h.0 as isize);
        }
        still(h, false);
        DONE[1].fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Картинка на месте: под ней появляется само окно, и она тает.
    fn land(&mut self, h: HWND, s: &Sheet, hidden: Option<Hidden>) {
        if let Some(it) = hidden {
            until(500, || !iconic(h));
            if !it.holds() && !std::mem::replace(&mut self.slipped, true) {
                log::note("окна в док: спрятанное окно показалось раньше времени");
            }
        }
        (self.show)(h);
        until(500, || !iconic(h));
        // новые программы Windows рисуют заголовок на несколько кадров позже остального: пока закрываем их картинкой
        let back = self.back.unwrap_or_else(Instant::now);
        until(500, || back.elapsed() >= LAND);
        let _ = unsafe { DwmFlush() };
        let from = Instant::now();
        while let Some(m) = &self.mesh {
            m.wait();
            let k = 1.0 - from.elapsed().as_secs_f32() / 0.07;
            if k <= 0.0 || m.draw(s.win, s.to, 0.0, k, s.k, true).is_err() {
                break;
            }
        }
        self.hide();
    }

    /// Где окно стояло до того, как его свернули.
    fn home(&self, h: HWND, size: (i32, i32)) -> Option<RECT> {
        let of = |a: &RECT| (a.right - a.left, a.bottom - a.top);
        if let Some(a) = self.was.get(&(h.0 as isize)).filter(|a| of(a) == size) {
            return Some(*a);
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
        let i = screen(p.rcNormalPosition)?;
        seat(p.rcNormalPosition, size, (i.rcWork.left - i.rcMonitor.left, i.rcWork.top - i.rcMonitor.top))
    }

    /// Кадры от `t` в сторону `way`. true: картинка пришла на место окна, false: в значок.
    fn flow(&mut self, h: HWND, s: &Sheet, mut t: f32, mut way: f32) -> bool {
        let (due, mut last, mut hurry) = (log::period(), Instant::now(), 1.0);
        let mut first = true;
        self.back = None;
        loop {
            // сначала дождаться экрана, потом считать: на нём окажется самое свежее место
            let from = Instant::now();
            self.mesh.iter().for_each(Mesh::wait);
            let stood = from.elapsed().as_secs_f32() * 1000.0;
            pump();
            let mut keep = VecDeque::new();
            while let Some(a) = next() {
                match a {
                    // щёлкнули ещё раз, пока течёт: поворачиваем с того же места
                    Ask::Down(x) if x == h.0 as isize => way = 1.0,
                    Ask::Up(x) if x == h.0 as isize => way = -1.0,
                    Ask::Near(_) | Ask::Far | Ask::Soon(..) => self.after = Some(a),
                    Ask::Warm => {}
                    other => {
                        hurry = 4.0;
                        keep.push_back(other);
                    }
                }
            }
            if !keep.is_empty() {
                let mut all = ASKS.lock().unwrap();
                keep.into_iter().rev().for_each(|a| all.push_front(a));
            }
            if way < 0.0 && self.back.is_none() && !iconic(h) {
                self.back = Some(Instant::now());
            }
            let gap = last.elapsed().as_secs_f32();
            last = Instant::now();
            t += way * hurry * gap.min(0.04) / if way > 0.0 { DOWN } else { UP };
            if !(0.0..=1.0).contains(&t) {
                t = t.clamp(0.0, 1.0);
            }
            let from = Instant::now();
            let fade = ((1.0 - t) / 0.14).min(1.0);
            let Some(Ok(())) = self.mesh.as_ref().map(|m| m.draw(s.win, s.to, t, fade, s.k, true)) else {
                self.mesh = None;
                return way < 0.0;
            };
            if !std::mem::take(&mut first) {
                let draw = from.elapsed().as_secs_f32() * 1000.0;
                log::frame("окна", "", gap * 1000.0, due, draw, [stood, draw, 0.0, 0.0]);
            }
            if way > 0.0 && t >= 1.0 {
                return false;
            }
            if way < 0.0 && t <= 0.0 {
                return true;
            }
        }
    }
}

fn within(a: RECT, p: POINT) -> bool {
    p.x >= a.left && p.x < a.right && p.y >= a.top && p.y < a.bottom
}

fn screen(a: RECT) -> Option<MONITORINFO> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromRect(&a, MONITOR_DEFAULTTONEAREST), &mut i) }.as_bool().then_some(i)
}

/// Ширина невидимого поля слева, за которое Windows даёт тянуть окно. 0: размер окна не меняют, и поля нет.
fn field(h: HWND) -> i32 {
    unsafe {
        if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0 {
            return 0;
        }
        let dpi = GetDpiForWindow(h);
        GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) - 1
    }
}

/// Пустой край это и есть невидимое поле, а не тень, которую программа рисует внутри своего окна сама: та есть и сверху.
fn fits(empty: (i32, i32), room: i32) -> bool {
    room == i32::MAX || (empty.0 - room).abs() <= 1 && empty.1 <= 1
}

/// Приметы окна, по которым у него такой же пустой край, как у похожих: на сколько оно шире своей видимой части.
fn gap(h: HWND, size: (i32, i32), full: bool) -> (bool, i32) {
    unsafe {
        if full {
            return (true, GetDpiForWindow(h) as i32);
        }
        let (mut r, mut p) = (RECT::default(), WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() });
        if !iconic(h) {
            let _ = GetWindowRect(h, &mut r);
        } else if GetWindowPlacement(h, &mut p).is_ok() {
            r = p.rcNormalPosition;
        }
        (false, r.right - r.left - size.0)
    }
}

/// Свёрнутое окно вернётся развёрнутым: место, которое оно займёт.
fn whole(h: HWND) -> Option<RECT> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
    if !p.flags.contains(WPF_RESTORETOMAXIMIZED) {
        return None;
    }
    Some(screen(p.rcNormalPosition)?.rcWork)
}

/// Видимая часть окна размером `size` внутри его полного места. Невидимые поля у окон по бокам и снизу, сверху их нет.
/// `by`: Windows отсчитывает это место от рабочей области, а не от угла экрана. Размер не сходится: окно было прижато к краю.
fn seat(a: RECT, size: (i32, i32), by: (i32, i32)) -> Option<RECT> {
    let (x, y) = (a.right - a.left - size.0, a.bottom - a.top - size.1);
    if !(0..=60).contains(&x) || !(0..=40).contains(&y) {
        return None;
    }
    let (left, top) = (a.left + x / 2 + by.0, a.top + by.1);
    Some(RECT { left, top, right: left + size.0, bottom: top + size.1 })
}

impl Sheet {
    /// Лист закрывает и окно, и значок, и тень, но не больше экрана.
    fn of(win: RECT, mark: &Mark) -> Sheet {
        let (i, m) = (mark.icon, mark.screen);
        let k = (m.bottom - m.top) as f32 / 1080.0;
        let pad = (56.0 * k.max(1.0)) as i32;
        let at = RECT {
            left: (win.left.min(i.left) - pad).max(m.left),
            top: (win.top.min(i.top) - pad).max(m.top),
            right: (win.right.max(i.right) + pad).min(m.right),
            bottom: (win.bottom.max(i.bottom) + pad).min(m.bottom),
        };
        let on = |a: RECT| Spot { l: (a.left - at.left) as f32, t: (a.top - at.top) as f32, r: (a.right - at.left) as f32, b: (a.bottom - at.top) as f32 };
        Sheet { at, win: on(win), to: on(i), k }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    /// Обычное окно: по 7 невидимых точек слева, справа и снизу.
    #[test]
    fn first_of_three() {
        let all = rc(923, 0, 1069, 30);
        let on = |x, y| first(all, POINT { x, y });
        assert!(on(925, 5) && on(952, 15) && on(970, 29));
        assert!(!on(922, 15) && !on(975, 15) && !on(1060, 15) && !on(952, 30) && !on(952, -1));
        assert!(!first(rc(0, 0, 0, 0), POINT { x: 0, y: 0 }), "кнопок нет");
    }

    #[test]
    fn seats() {
        assert_eq!(seat(rc(100, 50, 1114, 757), (1000, 700), (0, 0)), Some(rc(107, 50, 1107, 750)));
        assert_eq!(seat(rc(100, 50, 1114, 757), (1000, 700), (0, 40)), Some(rc(107, 90, 1107, 790)));
        // прижатое к половине экрана: картинка другого размера, чем обычное место
        assert_eq!(seat(rc(100, 50, 1114, 757), (960, 1040), (0, 0)), None);
        assert_eq!(seat(rc(100, 50, 1114, 757), (700, 700), (0, 0)), None);
    }

    #[test]
    fn sheet_holds_both() {
        let mark = Mark { icon: rc(900, 1030, 944, 1040), over: 0, screen: rc(0, 0, 1920, 1080) };
        let s = Sheet::of(rc(200, 100, 1200, 800), &mark);
        assert_eq!(s.at, rc(144, 44, 1256, 1080));
        assert_eq!((s.win.l, s.win.t, s.to.l, s.to.t), (56.0, 56.0, 756.0, 986.0));
        // окно на весь экран: лист не вылезает на соседний
        let s = Sheet::of(rc(0, 0, 1920, 1080), &mark);
        assert_eq!(s.at, rc(0, 0, 1920, 1080));
    }

    // ---------- вживую, за краем экрана ----------

    static DOCK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    fn away(_: isize) -> Option<Mark> {
        Some(Mark { icon: rc(-5300, 984, -5256, 996), over: DOCK.load(Ordering::Relaxed), screen: rc(-6200, 0, -4280, 1080) })
    }

    /// Окна сверху вниз; у каждого, поверх ли оно всех.
    fn order(list: &[HWND]) -> Vec<(usize, bool)> {
        let top = unsafe { GetTopWindow(None) }.ok();
        let all = std::iter::successors(top, |h| unsafe { GetWindow(*h, GW_HWNDNEXT) }.ok());
        all.filter_map(|h| list.iter().position(|l| *l == h)).map(|n| (n, unsafe { GetWindowLongPtrW(list[n], GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0)).collect()
    }

    /// С `OSTROVOK_DOCK` рядом открыты остальные окна, и видеокарта с ними общая. Без него картинка берёт свою.
    fn dock() -> Option<crate::paint::Card> {
        std::env::var_os("OSTROVOK_DOCK").map(|_| crate::paint::Card::wake().unwrap())
    }

    fn quietly(h: HWND) {
        let _ = unsafe { ShowWindowAsync(h, SW_SHOWNOACTIVATE) };
    }

    /// Чужое окно в своём потоке: сворачивается и возвращается, никого не трогая.
    fn other(kind: WINDOW_EX_STYLE) -> (HWND, u32) {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                DefWindowProcW(h, m, w, l)
            }
            let module = GetModuleHandleW(None).unwrap();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: w!("PourTest"), ..Default::default() });
            let h = CreateWindowExW(WS_EX_NOACTIVATE | kind, w!("PourTest"), w!("проба: ни одной одинаковой буквы, чтобы сдвиг даже на точку было видно, XYZ 0123456789"), WS_OVERLAPPEDWINDOW, -6000, 100, 1000, 700, None, None, Some(module.into()), None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            tell.send((h.0 as isize, GetCurrentThreadId())).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
        let (h, id) = told.recv().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        (HWND(h as _), id)
    }

    /// Без съёмки окон проверять нечего. Говорим, какие окна снять не вышло: такие же, как в проверках, обычные или никакие.
    fn blind() -> bool {
        let tries = [("за краем экрана", WS_EX_TOOLWINDOW, -6000), ("обычное за краем", WS_EX_APPWINDOW, -6000), ("обычное на экране", WS_EX_APPWINDOW, 60)];
        let all = tries.map(|(what, kind, x)| {
            let (h, id) = other(kind);
            let _ = unsafe { SetWindowPos(h, Some(HWND_BOTTOM), x, 100, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
            std::thread::sleep(Duration::from_millis(100));
            let got = lens::able(h);
            let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            (what, got.err().map(|e| format!("{:08X}", e.code().0)))
        });
        if all[0].1.is_some() {
            println!("окна здесь не снять, пропускаем: {all:?}, съёмка вообще {:?}", windows::Graphics::Capture::GraphicsCaptureSession::IsSupported());
        }
        all[0].1.is_some()
    }

    /// Сколько ждать картинку каждого окна, которое сейчас открыто. Окна не трогает, картинки никуда не идут.
    #[test]
    #[ignore = "меряет на окнах человека"]
    fn how_long() {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let _dock = dock();
        let mut p = Pour::new(away, quietly, quietly);
        let t = Instant::now();
        p.wake().unwrap();
        println!("видеокарта {} мс", t.elapsed().as_millis());
        for (h, _) in crate::start::windows() {
            for _ in 0..3 {
                let (small, full) = (iconic(h), if iconic(h) { whole(h) } else { unsafe { IsZoomed(h) }.as_bool().then(|| frame(h)).flatten() });
                let size = if small { full } else { frame(h) }.map(|a| (a.right - a.left, a.bottom - a.top));
                let t = Instant::now();
                let done = p.shoot(h, size, full.is_some());
                println!("{} свёрнуто {small}, развёрнуто {}: {} мс, {:?} {:?}", log::class(h), full.is_some(), t.elapsed().as_millis(), done.as_ref().map(|l| l.size).ok(), done.err());
            }
        }
    }

    /// Поправка только для настоящего поля Windows.
    #[test]
    fn whose_edge() {
        assert!(fits((7, 0), 7) && fits((8, 1), 7) && fits((9, 0), 9), "поле, и на другом масштабе");
        assert!(!fits((10, 10), 7) && !fits((7, 6), 7) && !fits((3, 0), 7), "своя тень программы");
        assert!(fits((8, 8), i32::MAX), "развёрнутое выходит за экран со всех сторон");
    }

    /// Картинка на месте окна неотличима от самого окна: ни сдвига, ни других углов. И у открытого, и у свёрнутого.
    #[test]
    #[ignore = "открывает окна за краем экрана"]
    fn same_pixels() {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        if blind() {
            return;
        }
        let (h, id) = other(WS_EX_TOOLWINDOW);
        let at = frame(h).unwrap();
        let _dock = dock();
        let mut p = Pour::new(away, quietly, quietly);
        p.wake().unwrap();
        let d = p.mesh.as_ref().unwrap().gpu.d.clone();
        let (real, w, tall) = lens::grab(h, &d).unwrap();
        let size = (at.right - at.left, at.bottom - at.top);
        assert_eq!((w as i32, tall as i32), size);
        // первый раз край меряем, потом помним: от этого ничего не меняется
        for (what, small) in [("открыто", false), ("открыто, край известен", false), ("свёрнуто", true)] {
            if small {
                let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
                assert!(until(500, || iconic(h)));
                std::thread::sleep(Duration::from_millis(400));
            }
            let from = Instant::now();
            let l = p.shoot(h, (!small).then_some(size), false).unwrap();
            println!("{what}: {} мс, край {:?}", from.elapsed().as_millis(), l.from);
            assert_eq!((l.size.0 as i32, l.size.1 as i32), size);
            if small {
                assert_eq!(p.home(h, size), Some(at), "вернётся туда же");
            }
            let s = Sheet::of(at, &away(0).unwrap());
            p.lay(&s, HWND_BOTTOM, 0.0, false).unwrap();
            let sheet = lens::grab(p.glass, &d).unwrap();
            let on = |x: i32, y: i32| {
                let i = ((y + at.top - s.at.top) as usize * sheet.1 + (x + at.left - s.at.left) as usize) * 4;
                [0, 1, 2, 3].map(|c| sheet.0[i + c] as i32)
            };
            let own = |x: i32, y: i32| [0, 1, 2, 3].map(|c| real[(y as usize * w + x as usize) * 4 + c] as i32);
            let off = |sx: i32, sy: i32| (4..28).flat_map(|y| (8..600).map(move |x| (x, y))).map(|(x, y)| (0..3).map(|c| (own(x, y)[c] - on(x + sx, y + sy)[c]).abs()).sum::<i32>()).sum::<i32>();
            // свёрнутому окну Windows рисует заголовок неактивным, как и этому
            assert!(off(0, 0) * 8 < off(1, 0).min(off(-1, 0)).min(off(0, 1)), "{what}: {} против {} {} {}", off(0, 0), off(1, 0), off(-1, 0), off(0, 1));
            for (x, y, dx, dy) in [(0, 0, 1, 1), (size.0 - 1, 0, -1, 1), (0, size.1 - 1, 1, -1), (size.0 - 1, size.1 - 1, -1, -1)] {
                let line = |f: &dyn Fn(i32, i32) -> [i32; 4]| (0..10).map(|i| f(x + dx * i, y + dy * i)[3]).collect::<Vec<_>>();
                let (a, b) = (line(&own), line(&on));
                assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 60), "{what}, угол {x},{y}: {a:?} {b:?}");
            }
            p.hide();
        }
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }

    /// Окно возвращается спрятанным, пока летит картинка, и к её посадке уже нарисовало себя.
    #[test]
    #[ignore = "открывает окна за краем экрана"]
    fn wakes_under_the_veil() {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        if blind() {
            return;
        }
        let (h, id) = other(WS_EX_APPWINDOW);
        let place = frame(h).unwrap();
        let _dock = dock();
        let mut p = Pour::new(away, quietly, quietly);
        p.wake().unwrap();
        // со стороны: свёрнуто ли, спрятано ли, знаем ли мы, что прячем его сами
        let (raw, stop) = (h.0 as isize, std::sync::Arc::new(AtomicBool::new(false)));
        let end = stop.clone();
        let eye = std::thread::spawn(move || {
            let (h, from, mut seen) = (HWND(raw as _), Instant::now(), Vec::new());
            while !end.load(Ordering::Relaxed) {
                let hid = veil::cloaked(h);
                let now = (iconic(h), hid);
                assert!(!hid || holds(h) || { std::thread::sleep(Duration::from_millis(3)); !veil::cloaked(h) }, "из списка окон не пропадёт");
                if seen.last().is_none_or(|l: &(u128, (bool, bool))| l.1 != now) {
                    seen.push((from.elapsed().as_millis(), now));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            seen
        });
        for round in 0..2 {
            p.soon(h, true);
            assert!(p.ready.is_some(), "картинка готова до щелчка");
            let t = Instant::now();
            p.down(h);
            println!("{round} туда {} мс", t.elapsed().as_millis());
            p.soon(h, false);
            assert!(p.early.is_some(), "и обратно тоже");
            let t = Instant::now();
            p.up(h);
            println!("{round} обратно {} мс", t.elapsed().as_millis());
            assert!(!iconic(h) && frame(h) == Some(place) && !holds(h), "{:?}", p.told);
            std::thread::sleep(Duration::from_millis(60));
        }
        println!("до движения: {:?}", p.wait);
        // передумали на полпути: осталось свёрнутым и не спрятанным
        p.down(h);
        ASKS.lock().unwrap().push_back(Ask::Down(raw));
        p.up(h);
        assert!(iconic(h) && !holds(h));
        p.soon(h, false);
        p.soon(HWND::default(), false);
        assert!(p.early.is_none() && p.ready.is_none(), "курсор ушёл");
        stop.store(true, Ordering::Relaxed);
        let seen = eye.join().unwrap();
        println!("мс, (свёрнуто, спрятано): {seen:?}");
        assert!(seen.iter().any(|s| !s.1 .0 && s.1 .1), "вернулось ещё спрятанным");
        assert!(p.told.is_empty() && !p.slipped, "{:?}", p.told);
        p.answer(Ask::Close);
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }

    #[test]
    #[ignore = "открывает окна за краем экрана"]
    fn pours_for_real() {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        if blind() {
            return;
        }
        let (h, id) = other(WS_EX_TOOLWINDOW);
        let place = frame(h).unwrap();
        let _dock = dock();
        let mut p = Pour::new(away, quietly, quietly);
        let dock = unsafe { CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("STATIC"), None, WS_POPUP, -5500, 960, 400, 60, None, None, None, None) }.unwrap();
        DOCK.store(dock.0 as isize, Ordering::Relaxed);
        let seen = |p: &Pour| unsafe { IsWindowVisible(p.glass) }.as_bool();
        let took = |what: &str, f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            println!("{what}: {} мс", t.elapsed().as_millis());
        };
        let heavy = || unsafe {
            use windows::Win32::System::ProcessStatus::*;
            let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            GetProcessMemoryInfo(windows::Win32::System::Threading::GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).unwrap();
            m.PrivateUsage as f32 / 1048576.0
        };
        let empty = heavy();
        took("видеокарта", &mut || p.wake().unwrap());
        println!("память: было {empty:.1}, с видеокартой {:.1} МБ", heavy());
        // щелчок по значку
        took("туда", &mut || p.down(h));
        assert!(iconic(h) && !seen(&p) && p.ready.is_none() && p.told.is_empty(), "{:?}", p.told);
        took("обратно", &mut || p.up(h));
        assert!(!iconic(h) && !seen(&p) && frame(h) == Some(place), "{:?}", p.told);
        // курсор у кнопки: картинка ждёт под окном, а сворачивает его сама программа
        took("подвели курсор", &mut || p.arm(h).unwrap());
        let below = std::iter::successors(Some(h), |h| unsafe { GetWindow(*h, GW_HWNDNEXT) }.ok()).skip(1).find(|h| unsafe { IsWindowVisible(*h) }.as_bool());
        assert!(seen(&p) && below == Some(p.glass), "картинка прямо под окном: {:?}", below.map(log::class));
        assert_eq!(order(&[dock, h, p.glass]), [(0, true), (1, false), (2, false)], "ждёт под окном, а не поверх всех");
        p.lift(dock.0 as isize);
        assert_eq!(order(&[dock, h, p.glass]), [(0, true), (2, true), (1, false)], "течёт поверх окон, но под доком");
        p.free();
        p.arm(h).unwrap();
        assert_eq!(order(&[dock, h, p.glass]), [(0, true), (1, false), (2, false)], "и снова под окном");
        let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
        assert!(until(500, || FELL.get() != 0));
        took("утекло", &mut || p.tend());
        assert!(iconic(h) && !seen(&p) && p.ready.is_none());
        // окно исчезло из-под курсора, и об этом узнали раньше, чем о том, что его свернули
        p.up(h);
        p.arm(h).unwrap();
        let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
        assert!(until(500, || iconic(h)));
        let t = Instant::now();
        p.answer(Ask::Far);
        assert!(t.elapsed().as_secs_f32() > DOWN * 0.8 && iconic(h) && !seen(&p), "утекло, а не пропало");
        // и во второй раз поверх всех, а не только в первый
        p.up(h);
        p.arm(h).unwrap();
        p.lift(dock.0 as isize);
        assert_eq!(order(&[dock, h, p.glass]), [(0, true), (2, true), (1, false)], "и снова поверх окон");
        p.free();
        let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
        assert!(until(500, || iconic(h)));
        // передумали на полпути
        ASKS.lock().unwrap().push_back(Ask::Down(h.0 as isize));
        took("обратно и снова туда", &mut || p.up(h));
        assert!(iconic(h) && !seen(&p));
        p.up(h);
        // курсор ушёл: ничего не осталось
        p.arm(h).unwrap();
        p.free();
        assert!(!seen(&p) && !iconic(h));
        // подвинули окно, пока картинка ждала
        p.arm(h).unwrap();
        unsafe { SetWindowPos(h, None, -5900, 120, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap() };
        p.tend();
        assert!(!seen(&p) && p.ready.is_none());
        assert!(![h, p.glass, dock].contains(&unsafe { GetForegroundWindow() }), "проба не отобрала клавиатуру");
        assert!(p.told.is_empty() && p.late == 0, "{:?}", p.told);
        println!("память после всего {:.1} МБ", heavy());
        p.mesh = None;
        println!("память без видеокарты {:.1} МБ", heavy());
        took("видеокарта снова", &mut || p.wake().unwrap());
        assert!(!p.answer(Ask::Close));
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}
