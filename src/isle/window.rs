//! Окно островка: поток, сообщения, место на экране.
use super::*;
use crate::paint::Card;
use crate::view::window::{calm, easy, eyes, late, quiet, still};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("OstrovokIsle");
const RING: u32 = WM_APP + 7;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Островок есть или вот-вот будет: сообщения для него складываем.
static LIVE: AtomicBool = AtomicBool::new(false);
static INBOX: Mutex<VecDeque<In>> = Mutex::new(VecDeque::new());

enum In {
    Say(Value),
    Art(Option<Cover>),
    Pics(Vec<(String, crate::bar::Pic)>),
    Place(Spot),
    Close,
}

enum Ev {
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    Middle(f32, f32),
    Right(f32, f32),
    /// Доли щелчка, вверх больше нуля; зажат ли Ctrl.
    Wheel(f32, bool),
    Lost,
    Key(VIRTUAL_KEY, bool, bool),
    Letter(u16),
    /// Клавиатура ушла к другому окну.
    Blur,
    #[cfg(debug_assertions)]
    Test(Value),
}

thread_local! {
    static ISLE: RefCell<Option<Isle>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
}

fn put(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

fn with<T>(f: impl FnOnce(&mut Isle) -> T) -> Option<T> {
    ISLE.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

/// В очередь и разбудить окно. Островка нет: пропадает.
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

/// Сообщение островку из любого потока.
pub fn tell(v: Value) {
    hand(In::Say(v));
}

/// Обложка трека. None: её нет.
pub fn art(c: Option<Cover>) {
    hand(In::Art(c));
}

/// Картинки островку из любого потока, цвет в них уже умножен на прозрачность. Имена см. `ui::Pics`.
pub fn pics(list: Vec<(String, crate::bar::Pic)>) {
    hand(In::Pics(list));
}

/// Пока работает `f`, этот поток и окно островка делят одну мышь. Без этого перетаскивание файла с полки
/// сразу кончалось: ведёт его главный поток, а кнопку нажали в окне островка, и он считал её отпущенной.
pub fn share<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let (me, its) = (GetCurrentThreadId(), GetWindowThreadProcessId(HWND(WINDOW.load(Ordering::Acquire) as _), None));
        let on = its != 0 && its != me && AttachThreadInput(me, its, true).as_bool();
        let done = f();
        if on {
            let _ = AttachThreadInput(me, its, false);
        }
        done
    }
}

/// Островок. Пока он жив, окно открыто; `drop` закрывает его и ждёт, пока поток закончит.
pub struct Host {
    thread: Option<JoinHandle<()>>,
    /// Место, о котором островок уже знает.
    last: Cell<Option<Spot>>,
}

impl Host {
    /// `keep`: настройки из `island.json`. `act`: просьбы островка, те же сообщения, что присылала страница.
    pub fn open(spot: Spot, keep: Map<String, Value>, act: impl Fn(Value) + Send + 'static) -> Option<Host> {
        INBOX.lock().unwrap().clear();
        LIVE.store(true, Ordering::Release);
        let (tell, told) = channel();
        let thread = std::thread::Builder::new().name("isle".into()).spawn(move || unsafe {
            let ok = make(spot, keep, Box::new(act)).is_ok();
            let _ = tell.send(ok);
            if ok {
                run();
            }
            LIVE.store(false, Ordering::Release);
            WINDOW.store(0, Ordering::Release);
        });
        let host = Host { thread: Some(thread.ok()?), last: Default::default() };
        told.recv().unwrap_or(false).then_some(host)
    }

    /// Зовётся раз в секунду и при переездах. Под игрой окна не видно, и ради того же места его поток не будим.
    pub fn place(&self, spot: Spot) {
        if self.last.replace(Some(spot)) != Some(spot) || !spot.covered {
            hand(In::Place(spot));
        }
    }
}

impl std::ops::Drop for Host {
    fn drop(&mut self) {
        hand(In::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn make(spot: Spot, keep: Map<String, Value>, act: Box<dyn Fn(Value) + Send>) -> Result<()> {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let card = Card::wake()?;
    let module = GetModuleHandleW(None)?;
    let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
    RegisterClassW(&class);
    // LAYERED вместе с TRANSPARENT пропускает нажатия сквозь окно в чужие программы
    let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    // заголовок не «Островок»: по нему установщик ищет окно, которое закрывает программу
    let h = CreateWindowExW(style, CLASS, w!("OstrovokIsle"), WS_POPUP, spot.x, spot.y, 100, 100, None, None, Some(module.into()), None)?;
    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    let mut i = Isle::new(h, spot, &keep, act, still());
    i.seat();
    if i.renew(Some(card)).is_none() {
        let _ = DestroyWindow(h);
        return Err(E_FAIL.into());
    }
    i.jot_open();
    i.hello();
    i.meet_plan();
    WINDOW.store(h.0 as isize, Ordering::Release);
    ISLE.with(|c| *c.borrow_mut() = Some(i));
    Ok(())
}

unsafe fn run() {
    let (mut m, mut moving) = (MSG::default(), true);
    loop {
        // сначала дождаться экрана, потом разобрать мышь: кадр получается по самому свежему её месту
        if moving {
            with(|i| i.p.as_ref().inspect(|p| p.wait()).is_some());
        }
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT {
                ISLE.with(|v| v.borrow_mut().take());
                return;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let Some((live, wake, close)) = with(|i| {
            let close = i.turn();
            (i.live && i.shown, i.next(), close)
        }) else { continue };
        if close {
            ISLE.with(|v| v.borrow_mut().take());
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
    let (x, y) = ((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16 & 0xFFFF) as i16 as f32);
    match m {
        RING | WM_DPICHANGED => {}
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // из многих движений подряд важно только последнее
        WM_MOUSEMOVE => EVENTS.with(|q| {
            let mut q = q.borrow_mut();
            if let Some(Ev::Move(a, b)) = q.back_mut() {
                (*a, *b) = (x, y);
            } else {
                q.push_back(Ev::Move(x, y));
            }
        }),
        WM_LBUTTONDOWN => {
            SetCapture(h);
            put(Ev::Down(x, y));
        }
        WM_LBUTTONUP => {
            // сначала само отпускание: потеря мыши сняла бы нажатие раньше
            put(Ev::Up(x, y));
            let _ = ReleaseCapture();
        }
        WM_CAPTURECHANGED => put(Ev::Lost),
        WM_MBUTTONUP => put(Ev::Middle(x, y)),
        WM_RBUTTONUP => put(Ev::Right(x, y)),
        WM_MOUSEWHEEL => put(Ev::Wheel((w.0 >> 16) as u16 as i16 as f32, w.0 & 8 != 0)),
        // над полем поиска обычный курсор для текста
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize && with(|v| v.ui.over.is_some_and(|k| k.1 == "find")) == Some(true) => {
            SetCursor(LoadCursorW(None, IDC_IBEAM).ok());
            return LRESULT(1);
        }
        // удержанный Enter не запускает программу второй раз
        WM_KEYDOWN if w.0 == VK_RETURN.0 as usize && l.0 >> 30 & 1 == 1 => {}
        WM_KEYDOWN => put(Ev::Key(VIRTUAL_KEY(w.0 as u16), GetKeyState(VK_CONTROL.0 as i32) < 0, GetKeyState(VK_SHIFT.0 as i32) < 0)),
        WM_CHAR => put(Ev::Letter(w.0 as u16)),
        WM_KILLFOCUS => put(Ev::Blur),
        #[cfg(debug_assertions)]
        WM_COPYDATA => {
            use windows::Win32::System::DataExchange::COPYDATASTRUCT;
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if c.dwData != 9 || c.lpData.is_null() || !quiet() {
                return LRESULT(0);
            }
            let t = String::from_utf16_lossy(std::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2));
            put(Ev::Test(serde_json::from_str(&t).unwrap_or_default()));
            let _ = PostMessageW(Some(h), RING, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
        // Windows выключается: дальше нас просто снимут
        WM_ENDSESSION if w.0 != 0 => {
            crate::log::note("Windows закрывает программы");
            crate::log::close(true);
        }
        // закрывает островок только сама программа
        WM_CLOSE => {}
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

impl Isle {
    /// Разбирает всё, что накопилось, и рисует кадр, если есть что. true: пора закрываться.
    fn turn(&mut self) -> bool {
        let idle = !self.live;
        self.now = self.born.elapsed().as_secs_f64();
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            let up = TOP - self.lift();
            let at = |x: f32, y: f32| (x / self.spot.scale - self.stage.0 / 2.0, y / self.spot.scale - up);
            match e {
                Ev::Move(x, y) => {
                    let (x, y) = at(x, y);
                    self.moved(x, y);
                }
                Ev::Down(x, y) => {
                    let (x, y) = at(x, y);
                    self.pressed(x, y);
                }
                Ev::Up(x, y) => {
                    let (x, y) = at(x, y);
                    self.released(x, y);
                }
                Ev::Middle(x, y) => {
                    let (x, y) = at(x, y);
                    self.middle(x, y);
                }
                Ev::Right(x, y) => {
                    let (x, y) = at(x, y);
                    self.meet_leave();
                    self.second(x, y);
                }
                Ev::Wheel(d, ctrl) => self.wheel(d, ctrl),
                Ev::Lost => self.lost(),
                Ev::Key(k, ctrl, shift) if self.launch_held() => {
                    self.launch_key(k, ctrl, shift);
                    self.live = true;
                }
                Ev::Letter(c) if self.launch_held() => {
                    self.launch_letter(c);
                    self.live = true;
                }
                Ev::Key(k, ctrl, shift) if self.sky_held() => {
                    self.sky_press(k, ctrl, shift);
                    self.live = true;
                }
                Ev::Letter(c) if self.sky_held() => {
                    self.sky_letter(c);
                    self.live = true;
                }
                Ev::Key(k, ctrl, shift) if self.jot_held() => {
                    self.jot_press(k, ctrl, shift);
                    self.live = true;
                }
                Ev::Letter(c) if self.jot_held() => {
                    self.jot_letter(c);
                    self.live = true;
                }
                Ev::Key(k, ctrl, shift) if self.knobs_held() => {
                    self.knobs_key(k, ctrl, shift);
                    self.live = true;
                }
                Ev::Letter(c) if self.knobs_held() => {
                    self.knobs_letter(c);
                    self.live = true;
                }
                Ev::Key(k, ..) if self.meet_held() && k == VK_ESCAPE => self.meet_skip(),
                Ev::Key(k, false, false) if self.scene == Open && self.tab == Tab::Stopwatch && !self.spot.covered => {
                    if k == VK_RETURN { self.stopwatch_click("watch-toggle"); }
                    if k == VK_ESCAPE { self.show(Tab::Timer); }
                }
                Ev::Key(..) | Ev::Letter(_) => {}
                Ev::Blur => {
                    self.launch_blur();
                    self.sky_drop(true);
                    self.jot_drop(true);
                    self.knobs_drop(true);
                }
                #[cfg(debug_assertions)]
                Ev::Test(v) => self.test(&v),
            }
        }
        loop {
            let Some(i) = INBOX.lock().unwrap().pop_front() else { break };
            match i {
                In::Say(v) => self.heard(&v),
                In::Art(c) => self.dressed(c),
                In::Pics(list) => {
                    list.into_iter().for_each(|(id, p)| self.pics.put(id, p));
                    self.live = true;
                }
                In::Place(spot) => self.place(spot),
                In::Close => return true,
            }
        }
        self.overdue();
        self.solidify();
        if !self.live {
            return false;
        }
        // после покоя первый шаг короткий: иначе движение началось бы со скачка
        let dt = if idle { 0.004 } else { (self.now - self.last) as f32 };
        self.last = self.now;
        #[cfg(debug_assertions)]
        self.paces.push(dt * 1000.0);
        let seen = !self.spot.covered;
        self.live = false;
        let busy = self.step(dt.clamp(0.0, 0.05));
        self.live |= busy;
        if self.adapt_stage() { self.seat(); }
        if seen {
            // под игрой окно сворачивали: разворачиваем
            let (size, scale) = (self.size(), self.spot.scale);
            self.p.take_if(|p| p.resize(size, scale).is_err());
        }
        if seen && (self.p.is_none() && self.renew(None).is_none() || self.frame(busy).is_none() && self.renew(None).is_none()) {
            // видеокарты пока нет: попробуем ещё раз через секунду
            self.live = false;
            self.later(Due::Look, 1.0);
            return false;
        }
        if seen != self.shown {
            self.shown = seen;
            let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if seen { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let _ = unsafe { SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
        }
        false
    }

    /// Через сколько миллисекунд проснуться самому.
    fn next(&self) -> u32 {
        let now = self.born.elapsed().as_secs_f64();
        self.due.iter().map(|d| d.1).reduce(f64::min).map_or(u32::MAX, |t| ((t - now).max(0.0) * 1000.0) as u32 + 1)
    }

    /// Новая видеокарта: картинки на ней создаются заново.
    fn renew(&mut self, card: Option<Card>) -> Option<()> {
        self.p = None;
        self.bare();
        let card = card.or_else(|| Card::wake().ok())?;
        self.p = Some(Paint::new(self.h, self.size(), self.spot.scale, card).ok()?);
        self.p.iter_mut().for_each(|p| (p.plain, p.firm) = (self.lite, true));
        (self.easy, self.eyes, self.calm, self.strain.late) = (easy(self.h), eyes(self.h), calm(self.h), late(self.h));
        self.settle(); // ширина часов известна только теперь
        self.live = true;
        Some(())
    }

    /// Готовые картинки больше не нужны: понадобятся, создадим снова.
    fn bare(&mut self) {
        self.pet.fresh();
        if let Some(c) = &mut self.cover {
            c.fresh();
        }
        self.tune.turn = None;
        self.pics.fresh();
    }

    /// Нас давно не видно за игрой, видеопамять ей нужнее.
    pub(super) fn fold(&mut self) {
        if self.spot.covered {
            self.bare();
            self.p.take_if(|p| !p.fold());
        }
    }

    pub(super) fn size(&self) -> (u32, u32) {
        ((self.stage.0 * self.spot.scale).round() as u32, (self.stage.1 * self.spot.scale).round() as u32)
    }

    /// Зовётся раз в секунду: окно трогаем, только если что-то сменилось.
    pub(super) fn place(&mut self, spot: Spot) {
        let new = self.spot != spot;
        // об игре говорят дважды: когда началась и когда кончилась
        let game = std::mem::replace(&mut self.spot, spot).covered || spot.covered;
        if game {
            self.strain.game = Some(Instant::now());
        }
        if self.spot.covered { self.later(Due::Fold, crate::paint::AWAY.as_secs_f64()) } else { self.never(Due::Fold) }
        self.stopwatch_scene();
        // прозрачность выключают в настройках Windows, пока островок работает
        if self.look.bg & 255 < 255 && self.clear == frost::allowed() {
            self.clear = !self.clear;
            self.live = true;
        }
        // The work area may change without a new Spot (e.g. taskbar mode).
        // Reuse the existing Place event only while a larger panel is open.
        let expanding = self.scene == Open && self.open_size_at() != 0;
        if new || expanding {
            let room = expanded::room(self.h, self.spot);
            let changed = self.room != room;
            self.room = room;
            if expanding && (new || changed) { self.go(); }
            if new || changed { self.adapt_stage(); }
        }
        self.seat();
        if new {
            self.live = true;
            (self.easy, self.eyes, self.calm, self.strain.late) = (easy(self.h), eyes(self.h), calm(self.h), late(self.h));
            self.settle();
        }
    }

    /// Ставит окно на место, если оно сбилось.
    fn seat(&mut self) {
        let (w, h) = self.size();
        let (left, top) = (self.spot.x - w as i32 / 2, self.spot.y);
        unsafe {
            let mut a = RECT::default();
            let _ = GetWindowRect(self.h, &mut a);
            if (a.left, a.top, a.right - a.left, a.bottom - a.top) != (left, top, w as i32, h as i32) {
                let _ = SetWindowPos(self.h, None, left, top, w as i32, h as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                self.live = true;
            }
        }
        if let Some(p) = self.p.as_mut().filter(|p| p.scale != self.spot.scale) {
            self.pet.fresh();
            self.live = true;
            if p.resize((w, h), self.spot.scale).is_err() {
                self.p = None;
            }
        }
    }

    /// Пока курсор снаружи, окно прозрачно для нажатий.
    fn solidify(&mut self) {
        let on = self.hover && !self.shelf.out;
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

    /// Где курсор: `x` от середины островка, `y` от его верха. В проверках мышь человека не спрашиваем, место приходит в сообщении.
    pub(super) fn cursor(&self, v: &Value) -> Option<(f32, f32)> {
        if quiet() {
            return Some((v["x"].as_f64()? as f32, v["y"].as_f64()? as f32));
        }
        let (mut c, mut a) = (POINT::default(), RECT::default());
        unsafe {
            GetCursorPos(&mut c).ok()?;
            GetWindowRect(self.h, &mut a).ok()?;
        }
        let k = self.spot.scale;
        Some(((c.x - a.left) as f32 / k - self.stage.0 / 2.0, (c.y - a.top) as f32 / k - TOP + self.lift()))
    }

    pub(super) fn free_mouse(&self) {
        let _ = unsafe { ReleaseCapture() };
    }

    /// Клавиатура у островка? В проверках её никто не отдаёт, и ответ приходит от них: `usual`.
    pub(super) fn focused(&self, usual: bool) -> bool {
        if quiet() { usual } else { unsafe { GetForegroundWindow() == self.h } }
    }

    /// Забрать клавиатуру или вернуть её прежнему окну. `keep`: вперёд сейчас выйдет запущенная программа.
    pub(super) fn focus(&mut self, on: bool, keep: bool) {
        if quiet() {
            return self.ask(json!({"t": "focus", "on": on, "keep": keep}));
        }
        if !on {
            return crate::start::closed(keep);
        }
        crate::start::remember();
        unsafe {
            let _ = SetForegroundWindow(self.h);
            let _ = SetFocus(Some(self.h));
        }
    }
}

// ---------- проверки за краем экрана ----------

/// Островок сам по себе: просьбы никуда не уходят, а только записываются.
#[cfg(debug_assertions)]
static SENT: Mutex<Vec<Value>> = Mutex::new(Vec::new());

#[cfg(debug_assertions)]
pub fn serve() {
    if !quiet() {
        return;
    }
    let scale = std::env::var("OSTROVOK_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let spot = Spot { x: -4000, y: 0, scale, covered: false };
    if let Some(mut h) = Host::open(spot, Map::new(), |v| SENT.lock().unwrap().push(v)) {
        let _ = h.thread.take().map(|t| t.join());
    }
}

#[cfg(debug_assertions)]
impl Isle {
    fn test(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        match v["do"].as_str().unwrap_or("") {
            "feed" if v["m"]["t"] == "art" => self.dressed(v["m"]["url"].as_str().and_then(Cover::open)),
            "feed" => self.heard(&v["m"]),
            "move" => self.moved(n("x"), n("y")),
            "down" => self.pressed(n("x"), n("y")),
            "up" => self.released(n("x"), n("y")),
            "middle" => self.middle(self.mouse.0, self.mouse.1),
            "right" => self.second(self.mouse.0, self.mouse.1),
            "wheel" => self.wheel(n("d"), v["ctrl"] == true),
            "key" if self.sky_held() => {
                self.sky_press(VIRTUAL_KEY(n("k") as u16), v["ctrl"] == true, v["shift"] == true);
                self.live = true;
            }
            "type" if self.sky_held() => {
                v["text"].as_str().unwrap_or("").encode_utf16().for_each(|c| self.sky_letter(c));
                self.live = true;
            }
            "key" if self.jot_held() => {
                self.jot_press(VIRTUAL_KEY(n("k") as u16), v["ctrl"] == true, v["shift"] == true);
                self.live = true;
            }
            "type" if self.jot_held() => {
                v["text"].as_str().unwrap_or("").encode_utf16().for_each(|c| self.jot_letter(c));
                self.live = true;
            }
            "key" if self.knobs_held() => {
                self.knobs_key(VIRTUAL_KEY(n("k") as u16), v["ctrl"] == true, v["shift"] == true);
                self.live = true;
            }
            "type" if self.knobs_held() => {
                v["text"].as_str().unwrap_or("").encode_utf16().for_each(|c| self.knobs_letter(c));
                self.live = true;
            }
            "key" => {
                self.launch_key(VIRTUAL_KEY(n("k") as u16), v["ctrl"] == true, v["shift"] == true);
                self.live = true;
            }
            "type" => {
                v["text"].as_str().unwrap_or("").encode_utf16().for_each(|c| self.launch_letter(c));
                self.live = true;
            }
            "blur" => {
                self.launch_blur();
                self.jot_drop(true);
                self.knobs_drop(true);
            }
            // навести на кнопку по имени и номеру, нажать её, отпустить: `press` и `tap`
            "to" | "press" | "tap" => {
                let (key, n) = (v["key"].as_str().unwrap_or(""), v["n"].as_u64().unwrap_or(0) as usize);
                let find = |i: &Isle| i.ui.hits.iter().rev().find(|h| h.1 .1 == key && h.1 .2 == n).map(|h| h.0);
                // строка настроек может стоять ниже края: сначала прокрутить до неё
                if find(self).is_none() && self.knob_reveal(key) {
                    let _ = self.frame(false);
                    self.live = true;
                }
                if let Some(a) = find(self) {
                    let k = v["at"].as_f64().unwrap_or(0.5) as f32;
                    let (x, y) = (a.x + a.w * k - self.stage.0 / 2.0, a.y + a.h / 2.0 - TOP);
                    self.moved(x, y);
                    if v["do"] != "to" {
                        self.pressed(x, y);
                    }
                    if v["do"] == "tap" {
                        self.released(x, y);
                    }
                }
            }

            // настоящая картинка: значок программы или файл с полки
            "pic" if v["path"].is_string() => {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let (id, path) = (v["id"].as_str().unwrap_or(""), v["path"].as_str().unwrap_or(""));
                let icon = || crate::start::by_path(path).and_then(|i| crate::start::pixels(&i, &[80]).pop());
                if let Some(pic) = if id.starts_with("file:") { crate::shelf::picture(path) } else { icon() } {
                    self.pics.put(id.into(), pic);
                }
                self.live = true;
            }
            "pic" => {
                let side = |k: &str| v[k].as_u64().map_or(64, |n| n.clamp(1, 512) as u32);
                let (id, w, h) = (v["id"].as_str().unwrap_or("").to_string(), side("w"), side("h"));
                let c = v["c"].as_u64().unwrap_or(0xff8844) as u32;
                // со своими сторонами: сверху вниз темнеет, чтобы было видно края и углы
                let k = |n: u32, v: u32| if w == h { v as u8 } else { ((v & 255) * (2 * h - n / w) / (2 * h)) as u8 };
                let px: Vec<u8> = (0..w * h).flat_map(|n| [k(n, c), k(n, c >> 8), k(n, c >> 16), 255]).collect();
                self.pics.put(id, std::sync::Arc::new((px, w, h)));
                self.live = true;
            }
            "time" => {
                self.fixed = v["at"].as_str().and_then(Moment::of);
                self.tick();
            }
            // подложка под снимок
            "back" => {
                self.back = v["c"].as_u64().map(|c| c as C);
                self.live = true;
            }
            "blink" => self.blink(),
            // падение нарочно: панель Windows должна вернуться, а островок открыться заново
            "fall" => panic!("проверка"),
            "crash" => crate::log::drop_dead(),
            "dig" => drop(crate::log::dig(0)),
            "abort" => std::process::abort(),
            "bars" => {
                v["list"].as_array().into_iter().flatten().zip(&mut self.bars).for_each(|(v, b)| *b = v.as_f64().unwrap_or(0.2) as f32);
                self.live = true;
            }
            "trick" => {
                self.played = -9.0;
                self.trick();
            }
            "nap" => {
                self.pet.sleep(self.now, true);
                self.live = true;
            }
            // питомец мог отвести глаза: возвращаем сразу, иначе он сделал бы это посреди замера
            "calm" => {
                if self.due.iter().any(|d| d.0 == Due::Look) {
                    self.pet.look(self.now, 0.0, 0.0);
                    self.live = true;
                }
                self.due.retain(|d| !matches!(d.0, Due::Blink | Due::Nap | Due::Look));
            }
            // плашка остаётся, пока не скажут
            "hold" => self.never(Due::Pop),
            "scale" => {
                let spot = Spot { scale: n("k"), ..self.spot };
                self.place(spot);
            }
            // на минуту на настоящий экран: стекло за его краем не увидеть
            "at" => {
                let spot = Spot { x: n("x") as i32, y: n("y") as i32, ..self.spot };
                self.place(spot);
            }
            "cover" => {
                let spot = Spot { covered: v["on"] == true, ..self.spot };
                self.place(spot);
            }
            "strain" => self.strained(n("n") as usize, n("dt") as f32, n("now") as f64),
            "lose" => {
                self.p = None;
                self.live = true;
            }
            "reset" => {
                self.paces.clear();
                SENT.lock().unwrap().clear();
            }
            "quit" => {
                hand(In::Close);
            }
            _ => {}
        }
        let Some(to) = v["say"].as_str() else { return };
        let now = self.now;
        let mut all = json!({
            "w": [self.w.x, self.w.to], "h": [self.tall.x, self.tall.to], "sat": [self.sat.x, self.sat.to], "round": self.round.x, "scene": format!("{:?}", self.scene),
            "live": self.live, "shown": self.shown, "hover": self.hover, "clock": self.clock.text, "left": self.left.text, "date": self.date,
            "main": self.main(), "ring": self.ring.0.b, "reading": self.reading(), "hand": self.hand.x(now), "bars": self.bars, "alive": self.alive, "hearing": self.hearing,
            "cover": self.cover.as_ref().map(|c| format!("{:08x}", c.tone)), "pet": self.pet.report(now), "sent": *SENT.lock().unwrap(), "paces": self.paces, "press": self.press.x(now),
            "due": self.due.iter().map(|d| d.1 - now).collect::<Vec<_>>(), "solid": self.solid,
            "tab": format!("{:?}", self.tab), "open": self.open, "pop": self.pop.map(|p| format!("{p:?}")), "near": self.near, "over": self.over, "held": self.launch_held(),
            "pops": self.pops_report(),
            "hot": self.ui.over.map(|k| (k.1, k.2)), "keep": self.keep, "vol": self.loud.vol, "bright": self.loud.bright,
            "hits": self.ui.hits.iter().map(|(a, k, kind)| json!([k.1, k.2, a.x, a.y, a.w, a.h, format!("{kind:?}")])).collect::<Vec<_>>(),
        });
        all["vals"] = self.vals.iter().map(|g| json!([g.0, g.1.v, g.1.net])).collect();
        all["launch"] = self.launch_report();
        all["tip"] = json!([self.ui.tip.text, self.ui.tip.seen.x(now)]);
        all["from"] = json!(format!("{:?}", self.from));
        all["shelf"] = self.shelf_report();
        // отдельно: в одном `json!` столько полей уже не помещается
        all["tune"] = self.tune_report();
        all["shot"] = self.shot_report();
        all["feast"] = json!(self.feast);
        all["house"] = self.house_report();
        all["yard"] = self.yard_report();
        all["events"] = self.events_report();
        all["sky"] = self.sky_report();
        all["games"] = self.games_report();
        all["hours"] = self.hours_report();
        all["focus"] = self.focus_report();
        all["clip"] = self.clip_report();
        all["mixer"] = self.mixer_report();
        all["code"] = self.code_report();
        all["words"] = self.words_report();
        all["looks"] = self.looks_report();
        all["wid"] = self.wid_report();
        all["jot"] = self.jot_report();
        all["mods"] = self.mods_report();
        all["knobs"] = self.knobs_report();
        all["edge"] = json!([self.edge.x(now), self.edge.b, self.lift()]);
        all["skin"] = json!(self.skin());
        all["lite"] = json!(self.lite);
        all["frost"] = self.frost.as_ref().map_or(Value::Null, |f| f.report());
        let _ = std::fs::write(to, all.to_string());
    }
}
