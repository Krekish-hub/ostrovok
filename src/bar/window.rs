//! Окно дока и его связь с Windows: поток, сообщения, место на экране, живые миниатюры.
use super::*;
use crate::paint::Card;
use crate::view::window::{quiet, still};
use crate::{dock, start, Hit as Zone};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("OstrovokBar");
const RING: u32 = WM_APP + 7;
/// Окно в точках экрана: запас по высоте нужен увеличенным значкам и карточкам.
const SIZE: (f64, f64) = (1500.0, 520.0);
/// Сколько места внизу экрана панель занимает у остальных окон.
const ROOM: f64 = 76.0;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Док есть или вот-вот будет: сообщения для него складываем.
static LIVE: AtomicBool = AtomicBool::new(false);
static INBOX: Mutex<VecDeque<In>> = Mutex::new(VecDeque::new());

enum Ev {
    Move(f32, f32),
    Down(u8, f32, f32),
    Up(u8, f32, f32),
    Wheel(f32),
    Lost,
    #[cfg(debug_assertions)]
    Test(Value),
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
}

fn put(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

fn with<T>(f: impl FnOnce(&mut View) -> T) -> Option<T> {
    VIEW.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

/// В очередь и разбудить окно. Дока нет: пропадает.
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

/// Сообщение доку из любого потока: `names`, `run`, `vol`, `bright`, `quick`, `nets`, `join`, `hover`, `keep`.
pub fn tell(v: Value) {
    hand(In::Say(v));
}

/// Занят ли компьютер и играет ли музыка: это важно питомцу, который гуляет по доку.
static MOOD: AtomicU8 = AtomicU8::new(0);

/// Всё, что программа рассказывает островку. Док будим, только когда ответ на эти два вопроса сменился.
pub fn feel(v: &Value) {
    let was = MOOD.load(Ordering::Relaxed);
    let now = felt(was, v);
    if now != was {
        MOOD.store(now, Ordering::Relaxed);
        tell(json!({"t": "mood", "busy": now & 1 != 0, "music": now & 2 != 0}));
    }
}

pub(super) fn felt(was: u8, v: &Value) -> u8 {
    match v["t"].as_str() {
        // с запасом: иначе у самой границы питомец то бежал бы, то шёл
        Some("sys") => was & 2 | (v["cpu"].as_f64().unwrap_or(0.0) >= if was & 1 != 0 { 45.0 } else { 65.0 }) as u8,
        Some("media") => was & 1 | ((v["playing"] == true && v["title"].is_string()) as u8) << 1,
        _ => was,
    }
}

pub(super) fn mood() -> (bool, bool) {
    let m = MOOD.load(Ordering::Relaxed);
    (m & 1 != 0, m & 2 != 0)
}

/// Готовые значки программ в тех размерах, которые просили; пусто: значка нет.
pub fn pics(list: Vec<(String, Vec<Pic>)>) {
    hand(In::Pics(list));
}

/// Значки у часов: номер, подпись, картинка.
pub fn tray(list: Vec<(u32, String, Option<Pic>)>) {
    hand(In::Tray(list));
}

/// Ход загрузки, метка или просьба обратить внимание от программы с этим окном.
pub fn sign(h: isize, s: crate::band::Sign) {
    hand(In::Sign(h, s));
}

/// Свежие файлы папки, сколько их всего и сколько новых.
pub fn files(key: String, list: Vec<File>, total: u32, fresh: u32) {
    hand(In::Files(key, list, total, fresh));
}

/// Где сейчас значок этого окна. Дока нет или он занят: `None`.
pub fn mark(h: isize) -> Option<crate::pour::Mark> {
    let (tell, told) = channel();
    hand(In::Mark(h, tell));
    told.recv_timeout(Duration::from_millis(120)).ok().flatten()
}

/// Окно утекло в свой значок: он чуть вздрагивает.
pub fn gulp(h: isize) {
    hand(In::Gulp(h));
}

/// Сколько миллисекунд никто не трогает мышь и клавиатуру. Некоторые из них шлют пустой сигнал каждую секунду, и для Windows
/// человек никогда не уходит, поэтому смотрим и на курсор, с запасом в четыре минуты: за это время можно долго печатать.
pub(super) fn idle() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let _ = unsafe { GetLastInputInfo(&mut i) };
    // обе отметки прочитать раньше, чем часы: иначе разность перевернулась бы
    let moved = dock::MOVED.load(Ordering::Relaxed);
    let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
    let still = if moved == 0 { 0 } else { now.wrapping_sub(moved).saturating_sub(240_000) };
    now.wrapping_sub(i.dwTime).max(still)
}

/// Окно, которое сейчас впереди.
pub(super) fn front() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Держат ли Shift. При проверках за краем экрана клавиши человека ни при чём.
pub(super) fn shift() -> bool {
    !quiet() && unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0
}

pub(super) fn double_time() -> Duration {
    Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

/// Док. Пока он жив, окно открыто; `drop` закрывает его и ждёт, пока поток закончит.
pub struct Bar {
    thread: Option<JoinHandle<()>>,
    /// Место, о котором док уже знает.
    last: Cell<Option<Spot>>,
}

impl Bar {
    /// `act`: просьбы дока, те же сообщения, что присылала страница. `keep`: сообщение `keep` с закреплёнными и видом.
    pub fn open(spot: Spot, keep: Value, act: impl Fn(Value) + Send + 'static) -> Option<Bar> {
        INBOX.lock().unwrap().clear();
        LIVE.store(true, Ordering::Release);
        let (tell, told) = channel();
        let thread = std::thread::Builder::new().name("bar".into()).spawn(move || unsafe {
            let made = make(spot, keep, Box::new(act));
            let ok = made.is_ok();
            let _ = tell.send(ok);
            if ok {
                run();
            }
            LIVE.store(false, Ordering::Release);
            WINDOW.store(0, Ordering::Release);
        });
        let bar = Bar { thread: Some(thread.ok()?), last: Default::default() };
        told.recv().unwrap_or(false).then_some(bar)
    }

    /// Зовётся раз в секунду и при переездах; окно трогает, только если место сменилось. Под игрой и поток его не будим.
    pub fn place(&self, spot: Spot) {
        if self.last.replace(Some(spot)) != Some(spot) || !spot.covered {
            hand(In::Place(spot));
        }
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        hand(In::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn make(spot: Spot, keep: Value, act: Box<dyn Fn(Value) + Send>) -> Result<()> {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let card = Card::wake()?;
    let module = GetModuleHandleW(None)?;
    let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
    RegisterClassW(&class); // при повторном включении класс уже есть
    // LAYERED вместе с TRANSPARENT пропускает нажатия сквозь окно в чужие программы
    let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let h = CreateWindowExW(style, CLASS, w!("Островок: панель"), WS_POPUP, spot.x, spot.y, 100, 100, None, None, Some(module.into()), None)?;
    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    let mut v = View::new(h, spot, keep, act, still());
    v.seat();
    let made = v.renew(Some(card));
    if made.is_none() {
        v.leave();
        let _ = DestroyWindow(h);
        return Err(E_FAIL.into());
    }
    if !quiet() {
        dock::ON.store(true, Ordering::Relaxed);
    }
    // программы прислали это ещё до нас и повторять не станут
    crate::band::all().into_iter().for_each(|(h, s)| v.sign(h, s));
    v.gather();
    v.dock("ready");
    WINDOW.store(h.0 as isize, Ordering::Release);
    VIEW.with(|c| *c.borrow_mut() = Some(v));
    Ok(())
}

unsafe fn run() {
    let (mut m, mut moving) = (MSG::default(), true);
    loop {
        // сначала дождаться экрана, потом разобрать мышь: кадр получается по самому свежему её месту
        if moving {
            with(|v| v.p.as_ref().inspect(|p| p.wait()).is_some());
        }
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT {
                VIEW.with(|v| v.borrow_mut().take());
                return;
            }
            DispatchMessageW(&m);
        }
        let Some((live, wake, close)) = with(|v| {
            let close = v.turn();
            (v.live && v.shown, v.next(), close)
        }) else { continue };
        if close {
            with(|v| v.leave());
            VIEW.with(|v| v.borrow_mut().take());
            let _ = DestroyWindow(HWND(WINDOW.swap(0, Ordering::AcqRel) as _));
            continue;
        }
        moving = live;
        if !live {
            let ms = wake.map_or(u32::MAX, |t| t.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
            with(|v| v.p.as_mut().map(|p| p.doze()).is_some());
            MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || ((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16 & 0xFFFF) as i16 as f32);
    let press = |b: u8| {
        let (x, y) = at();
        SetCapture(h);
        put(Ev::Down(b, x, y));
    };
    let release = |b: u8| {
        let (x, y) = at();
        // сначала само отпускание: потеря мыши сняла бы нажатие раньше
        put(Ev::Up(b, x, y));
        let _ = ReleaseCapture();
    };
    match m {
        RING | WM_DPICHANGED => {}
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let (x, y) = at();
            // из многих движений подряд важно только последнее
            EVENTS.with(|q| {
                let mut q = q.borrow_mut();
                if let Some(Ev::Move(a, b)) = q.back_mut() {
                    (*a, *b) = (x, y);
                } else {
                    q.push_back(Ev::Move(x, y));
                }
            });
        }
        WM_LBUTTONDOWN => press(0),
        WM_LBUTTONUP => release(0),
        WM_MBUTTONDOWN => press(1),
        WM_MBUTTONUP => release(1),
        WM_RBUTTONDOWN => press(2),
        WM_RBUTTONUP => release(2),
        WM_CAPTURECHANGED => put(Ev::Lost),
        WM_MOUSEWHEEL => put(Ev::Wheel((w.0 >> 16) as i16 as f32)),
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
        // закрывает док только сам островок
        WM_CLOSE => {}
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

impl View {
    /// Точек окна в одной точке страницы.
    pub(super) fn unit(&self) -> f32 {
        self.spot.scale as f32 * self.z
    }

    /// Разбирает всё, что накопилось, и рисует кадр, если есть что. true: пора закрываться.
    fn turn(&mut self) -> bool {
        let idle = !self.live;
        let k = self.unit();
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            match e {
                Ev::Move(x, y) => self.moved(x / k, y / k),
                Ev::Down(b, x, y) => self.down(b, x / k, y / k),
                Ev::Up(b, x, y) => self.up(b, x / k, y / k),
                Ev::Wheel(by) => self.wheel(by),
                Ev::Lost => self.lost(),
                #[cfg(debug_assertions)]
                Ev::Test(v) => self.test(&v),
            }
        }
        loop {
            let Some(i) = INBOX.lock().unwrap().pop_front() else { break };
            match i {
                In::Say(v) if v["t"] == "hover" => {
                    let ((left, top), k) = (self.corner(), self.unit());
                    let part = |v: &Value, from: i32| v.as_f64().map(|v| (v as f32 - from as f32) / k);
                    self.hover(v["on"] == true, part(&v["x"], left), part(&v["y"], top));
                }
                In::Say(v) if v["t"] == "mood" => self.mood(v["busy"] == true, v["music"] == true),
                In::Say(v) => self.heard(v),
                In::Pics(list) => {
                    let fresh = !self.calm && self.recast.elapsed() < super::PROOF;
                    for (key, pics) in list.into_iter().filter(|l| !l.1.is_empty()) {
                        let was = self.icons.get(&key).filter(|_| fresh).and_then(|i| i.bmp.last().cloned());
                        self.icons.insert(key, super::Icon { pics, bmp: Vec::new(), was, seen: 0.0 });
                    }
                    self.live = true;
                }
                In::Tray(list) => self.marks(list),
                In::Sign(h, s) => self.sign(h, s),
                In::Files(key, list, total, fresh) => self.filed(key, list, total, fresh),
                In::Mark(h, tell) => drop(tell.send(self.hole(h))),
                In::Gulp(h) => {
                    if let Some(i) = self.key_of(h).and_then(|k| self.item_mut(&k)) {
                        i.gulp = 1.0;
                        self.live = true;
                    }
                }
                In::Place(spot) => self.place(spot),
                In::Close => return true,
            }
        }
        let now = Instant::now();
        self.due(now);
        if self.soon.take_if(|t| now >= *t).is_some() {
            self.live = true;
        }
        if std::mem::take(&mut self.refit) {
            self.seat();
        }
        self.solidify();
        if !self.live {
            return false;
        }
        if idle {
            self.last = now - Duration::from_millis(4);
        }
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        #[cfg(debug_assertions)]
        self.paces.push(dt * 1000.0);
        self.live = false;
        // панель понадобилась не сразу: экран давно в порядке
        self.probe.take_if(|p| p.from.elapsed() > super::ENOUGH);
        // спрятанной панели ехать некуда: всё сразу становится на места
        let hidden = !self.up && self.slide.x == 0.0;
        self.step(now, if hidden { 9.0 } else { dt.min(0.05) });
        if self.gone && self.slide.x == 0.0 {
            // уехала с прежнего экрана: выезжает на новом
            if let Some(next) = self.next.take() {
                self.spot = next;
            }
            (self.gone, self.over, self.mouse) = (false, false, None);
            self.seat();
            self.show_off(1800);
        }
        let seen = !self.spot.covered && (self.up || self.slide.x > 0.0);
        if seen {
            // под игрой окно сворачивали: разворачиваем
            let (size, k) = (self.size(), self.unit());
            self.p.take_if(|p| p.resize(size, k).is_err());
            if let Some(p) = &mut self.p {
                p.hush = self.probe.is_some();
            }
            if self.p.is_none() && self.renew(None).is_none() || self.draw(now).is_none() && self.renew(None).is_none() {
                // видеокарты пока нет: попробуем ещё раз через секунду
                (self.live, self.soon) = (false, Some(now + Duration::from_secs(1)));
                return false;
            }
            self.probed(self.p.as_ref().map_or(0.0, |p| p.took));
            // место кнопки под курсором могло смениться
            if self.press.is_none() && self.over {
                self.aim();
            }
        }
        if seen != self.shown {
            self.shown = seen;
            unsafe {
                let _ = if seen {
                    SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW)
                } else {
                    SetWindowPos(self.h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_HIDEWINDOW)
                };
            }
            if !seen {
                (self.live, self.soon) = (false, None);
                // игра могла накрыть панель вместе с открытыми миниатюрами: подложка не должна остаться поверх неё
                self.thumbs = Some(Vec::new());
            }
        }
        self.area();
        self.glass(dt);
        false
    }

    /// Новая видеокарта: картинки на ней создаются заново из сохранённых точек.
    fn renew(&mut self, card: Option<Card>) -> Option<()> {
        self.p = None;
        self.unload();
        let card = card.or_else(|| Card::wake().ok())?;
        self.p = Some(Paint::new(self.h, self.size(), self.unit(), card).ok()?);
        self.live = true;
        Some(())
    }

    /// Панели давно не видно за игрой, видеопамять ей нужнее.
    pub(super) fn fold(&mut self) {
        if self.spot.covered {
            self.unload();
            self.p.take_if(|p| !p.fold());
        }
    }

    /// Картинки на видеокарте: понадобятся, создадим снова из сохранённых точек.
    fn unload(&mut self) {
        self.icons.values_mut().for_each(|i| (i.bmp, i.was) = (Vec::new(), None));
        self.marks.iter_mut().filter_map(|m| m.icon.as_mut()).for_each(|i| i.bmp.clear());
        self.items.iter_mut().filter_map(|i| i.live.icon.as_mut()).for_each(|i| i.bmp.clear());
        self.files.values_mut().flat_map(|f| f.0.iter_mut()).filter_map(|f| f.1.as_mut()).for_each(|i| i.bmp.clear());
        self.walk_fresh();
    }

    pub(super) fn size(&self) -> (u32, u32) {
        let s = &self.spot;
        (((SIZE.0 * s.scale) as i32).min(s.w) as u32, ((SIZE.1 * s.scale) as i32).min(s.h) as u32)
    }

    /// Левый верхний угол окна на экране.
    fn corner(&self) -> (i32, i32) {
        let mut a = RECT::default();
        let _ = unsafe { GetWindowRect(self.h, &mut a) };
        (a.left, a.top)
    }

    fn key_of(&self, h: isize) -> Option<String> {
        self.run.iter().find(|w| w.h == h as i64).map(|w| w.key.clone())
    }

    /// Куда течь окну: в середину значка, а если док спрятан, то за край экрана под ним.
    fn hole(&self, h: isize) -> Option<crate::pour::Mark> {
        let key = self.key_of(h)?;
        let i = self.items.iter().find(|i| i.key == key && !i.gone)?;
        let (s, k, (left, _)) = (&self.spot, self.unit(), self.corner());
        if s.covered || self.gone {
            return None;
        }
        let bottom = s.y + s.h;
        let y = if self.up { bottom - (41.0 * k) as i32 } else { bottom };
        let (x, half) = (left + ((i.x + i.off.x) * k) as i32, (17.0 * i.s * k) as i32);
        let icon = RECT { left: x - half, top: y - (6.0 * k) as i32, right: x + half, bottom: y + (6.0 * k) as i32 };
        Some(crate::pour::Mark { icon, over: self.h.0 as isize, screen: RECT { left: s.x, top: s.y, right: s.x + s.w, bottom } })
    }

    /// Окна утекают в док. При проверках за краем экрана чужие окна не трогаем.
    pub(super) fn pour(&self, on: bool) {
        if !quiet() {
            crate::pour::set(on && !self.calm);
        }
    }

    pub(super) fn place(&mut self, spot: Spot) {
        let other = (spot.x, spot.y) != (self.spot.x, self.spot.y);
        if other && self.shown && self.slide.x > 0.0 {
            // если панель на виду, сначала плавно уезжает на прежнем экране, потом выезжает на новом
            self.next = Some(spot);
            if !self.gone {
                (self.gone, self.over, self.drag, self.press) = (true, false, None, None);
                self.shut();
            }
            return;
        }
        let was = std::mem::replace(&mut self.spot, spot);
        if was.covered && !spot.covered && !self.calm {
            self.probe = Some(super::Probe { from: Instant::now(), calm: None, worst: 0.0 });
            // под игрой кадров нет, а доля выезда от случайных сообщений копилась: начинаем от края
            self.slide = crate::paint::Glide::at(0.0);
        }
        if was.covered != spot.covered {
            self.later.fold = spot.covered.then(|| Instant::now() + crate::paint::AWAY);
        }
        self.night = super::night();
        let tile = self.tile;
        if let Some(Dye::Own { night }) = &mut self.tile {
            *night = self.night;
        }
        if was.scale != spot.scale || tile != self.tile {
            self.gather(); // значки нужны под новый масштаб или под другую тему
        }
        self.live |= was != spot;
        self.seat();
        if other {
            self.show_off(1800);
        }
    }

    /// Ставит окно на место, если оно сбилось, и просит у Windows полосу внизу экрана.
    pub(super) fn seat(&mut self) {
        let (s, size, k) = (self.spot, self.size(), self.unit());
        let bottom = s.y + s.h;
        let want = RECT { left: s.x + (s.w - size.0 as i32) / 2, top: bottom - size.1 as i32, right: 0, bottom };
        (self.w, self.tall) = (size.0 as f32 / k, size.1 as f32 / k);
        unsafe {
            let mut a = RECT::default();
            let _ = GetWindowRect(self.h, &mut a);
            if (a.left, a.top, a.right - a.left, a.bottom - a.top) != (want.left, want.top, size.0 as i32, size.1 as i32) {
                let _ = SetWindowPos(self.h, None, want.left, want.top, size.0 as i32, size.1 as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                self.live = true;
            }
        }
        if self.p.as_ref().is_some_and(|p| p.scale != k) {
            self.walk_fresh();
        }
        if let Some(p) = self.p.as_mut() {
            self.live |= p.scale != k;
            if p.resize(size, k).is_err() {
                self.p = None;
                self.live = true;
            }
        }
        if quiet() {
            return;
        }
        dock::HIDDEN.store(s.covered, Ordering::Relaxed);
        dock::HIDE.store(self.hide, Ordering::Relaxed);
        *dock::EDGE.lock().unwrap() = Zone { left: s.x, right: s.x + s.w, top: bottom - 2, bottom };
        // спрятанной панели место не нужно: окна раскрываются на весь экран
        let height = (ROOM * s.scale * self.z as f64) as i32;
        let room = (!self.hide).then_some([s.x, s.w, bottom, height]);
        if self.room != room {
            if self.room.is_some() {
                dock::release(self.h.0 as isize);
            }
            self.room = room;
            if room.is_some() {
                dock::reserve(self.h.0 as isize, height, RECT { left: s.x, top: s.y, right: s.x + s.w, bottom });
            }
        }
        self.area();
    }

    /// Где панель ловит мышь. Выделяя место, Windows сама сдвигает окна, и наше тоже, поэтому считаем от настоящего угла.
    fn area(&mut self) {
        let k = self.unit();
        let (left, top) = self.corner();
        let tall = self.size().1 as i32;
        // до самого края экрана: в край попасть легче всего
        self.area = self.grip().map_or([0; 4], |(l, t, rt)| [left + (l * k) as i32, top + (t * k) as i32, left + (rt * k) as i32, top + tall]);
        if !quiet() {
            let [left, top, right, bottom] = self.area;
            *dock::AREA.lock().unwrap() = Zone { left, right, top, bottom };
            let [left, top, right, bottom] = self.walk_area();
            *dock::PET.lock().unwrap() = Zone { left, right, top, bottom };
            dock::SHOWN.store(self.up, Ordering::Relaxed);
        }
    }

    /// Питомец стоит выше панели, поэтому у него своё место для мыши: ровно он сам, а не вся полоса над значками.
    pub(super) fn walk_area(&self) -> [i32; 4] {
        let (k, (left, top)) = (self.unit(), self.corner());
        self.walk_grip().map_or([0; 4], |a| [left + (a.x * k) as i32, top + (a.y * k) as i32, left + (a.right() * k) as i32, top + (a.bottom() * k) as i32])
    }

    /// Пока курсор снаружи, окно прозрачно для нажатий.
    fn solidify(&mut self) {
        let on = self.over && !self.gone;
        if self.solid != on {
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
    }

    /// Программа, на значок которой нажали, показывает меню. Оно бывает и не меню Windows, а её собственным окном (Steam).
    pub(super) fn menu_out(&self) -> bool {
        #[cfg(debug_assertions)]
        if quiet() {
            return self.out_test;
        }
        let popup = |h: HWND| unsafe {
            let (mut pid, mut class) = (0, [0u16; 64]);
            GetWindowThreadProcessId(h, Some(&mut pid));
            let n = GetClassNameW(h, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            const SHELL: [&str; 5] = ["Shell_TrayWnd", "Progman", "WorkerW", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"];
            // обычное окно программы не меню
            h.0 as isize != self.out_was && pid != 0 && pid != GetCurrentProcessId() && IsWindowVisible(h).as_bool() && !SHELL.contains(&class.as_str()) && !start::windows().iter().any(|w| w.0 == h)
        };
        unsafe {
            let mut last = None;
            while let Ok(h) = FindWindowExW(None, last, w!("#32768"), None) {
                if IsWindowVisible(h).as_bool() {
                    return true;
                }
                last = Some(h);
            }
            let mut c = POINT::default();
            let _ = GetCursorPos(&mut c);
            popup(GetForegroundWindow()) || popup(GetAncestor(WindowFromPoint(c), GA_ROOT))
        }
    }

    // ---------- живые миниатюры: их рисует сама Windows в окне-подложке сразу под нашим ----------

    /// Подложка под карточкой. Прямо в нашем окне Windows кладёт миниатюры поверх кадра, с острыми углами; отсюда они
    /// видны сквозь окошки, которые вырезаем мы. Возвращает её левый верхний угол в пикселях нашего окна.
    fn rear(&mut self, list: &[(isize, R)]) -> Option<(i32, i32)> {
        let k = self.unit();
        let edge = |f: fn(&R) -> f32, pick: fn(f32, f32) -> f32| list.iter().map(|l| f(&l.1) * k).reduce(pick);
        let (l, t) = (edge(|a| a.x, f32::min)?.floor() as i32, edge(|a| a.y, f32::min)?.floor() as i32);
        let (r, b) = (edge(|a| a.right(), f32::max)?.ceil() as i32, edge(|a| a.bottom(), f32::max)?.ceil() as i32);
        unsafe {
            if self.rear.is_invalid() {
                let module = GetModuleHandleW(None).ok()?;
                let class = WNDCLASSW { lpfnWndProc: Some(plain), hInstance: module.into(), lpszClassName: w!("OstrovokGlass"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
                RegisterClassW(&class);
                let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                self.rear = CreateWindowExW(style, w!("OstrovokGlass"), None, WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None).ok()?;
                let _ = DwmSetWindowAttribute(self.rear, DWMWA_TRANSITIONS_FORCEDISABLED, &1i32 as *const i32 as _, 4);
            }
            let mut o = RECT::default();
            GetWindowRect(self.h, &mut o).ok()?;
            SetWindowPos(self.rear, Some(self.h), o.left + l, o.top + t, r - l, b - t, SWP_NOACTIVATE | SWP_SHOWWINDOW).ok()?;
        }
        Some((l, t))
    }

    /// Кадр уже показан. Миниатюры видны сквозь окошки, которые вырезает `peek_card`, поэтому сначала окошко
    /// закрывается, а миниатюру убираем двумя кадрами позже: иначе на мгновение был бы виден рабочий стол.
    fn glass(&mut self, dt: f32) {
        if let Some(list) = self.thumbs.take() {
            self.stale.extend(self.panes.drain(..).map(|p| (p.id, 3)));
            if let Some(from) = self.rear(&list) {
                for (h, a) in list {
                    self.panes.extend(unsafe { pane(self.rear, from, h, a, self.unit()) });
                }
            }
            (self.pane_k, self.live) = (0.0, true);
        }
        self.stale.retain_mut(|s| {
            s.1 -= 1;
            if s.1 == 0 {
                let _ = unsafe { DwmUnregisterThumbnail(s.0) };
            }
            s.1 > 0
        });
        self.live |= !self.stale.is_empty();
        if self.panes.is_empty() && self.stale.is_empty() && !self.rear.is_invalid() {
            let _ = unsafe { ShowWindow(self.rear, SW_HIDE) };
        }
        if !self.panes.is_empty() && self.pane_k < 1.0 {
            self.pane_k = (self.pane_k + dt * 7.0).min(1.0);
            self.live = true;
        }
    }

    /// Док выключают.
    fn leave(&mut self) {
        let all = self.panes.drain(..).map(|p| p.id).chain(self.stale.drain(..).map(|s| s.0));
        all.for_each(|t| drop(unsafe { DwmUnregisterThumbnail(t) }));
        if !self.rear.is_invalid() {
            let _ = unsafe { DestroyWindow(std::mem::take(&mut self.rear)) };
        }
        if quiet() {
            return;
        }
        crate::pour::set(false);
        crate::piles::send(crate::piles::Cmd::Off);
        dock::ON.store(false, Ordering::Relaxed);
        dock::SHOWN.store(false, Ordering::Relaxed);
        for place in [&dock::AREA, &dock::PET] {
            *place.lock().unwrap() = Zone { left: 0, right: 0, top: 0, bottom: 0 };
        }
        if self.room.take().is_some() {
            dock::release(self.h.0 as isize);
        }
    }
}

/// Окно целиком, без искажений и не крупнее настоящего.
unsafe fn pane(to: HWND, by: (i32, i32), from: isize, a: R, k: f32) -> Option<super::Pane> {
    let t = DwmRegisterThumbnail(to, HWND(from as _)).ok()?;
    let own = DwmQueryThumbnailSourceSize(t).unwrap_or_default();
    let s = (a.w * k / own.cx.max(1) as f32).min(a.h * k / own.cy.max(1) as f32).min(1.0);
    let (w, h) = (own.cx as f32 * s, own.cy as f32 * s);
    let (x, y) = a.mid();
    let (left, top) = ((x * k - w / 2.0) as i32, (y * k - h / 2.0) as i32);
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
        rcDestination: RECT { left: left - by.0, top: top - by.1, right: left - by.0 + w as i32, bottom: top - by.1 + h as i32 },
        fVisible: true.into(),
        opacity: 255,
        ..Default::default()
    };
    if w < 1.0 || h < 1.0 || DwmUpdateThumbnailProperties(t, &p).is_err() {
        let _ = DwmUnregisterThumbnail(t);
        return None;
    }
    Some(super::Pane { id: t, h: from, at: a, seen: r(left as f32 / k, top as f32 / k, w.floor() / k, h.floor() / k) })
}

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE { LRESULT(MA_NOACTIVATE as isize) } else { DefWindowProcW(h, m, w, l) }
}

// ---------- проверки за краем экрана ----------

/// Док сам по себе, без островка: просьбы никуда не уходят, а только записываются.
#[cfg(debug_assertions)]
pub fn serve() {
    if !quiet() {
        return;
    }
    let spot = Spot { x: -4000, y: 0, w: 1920, h: 1080, scale: 1.0, covered: false };
    if let Some(mut b) = Bar::open(spot, serde_json::json!({"t": "keep", "pins": [], "look": {}, "dock": {}}), |_| {}) {
        let _ = b.thread.take().map(|t| t.join());
    }
}

#[cfg(debug_assertions)]
impl View {
    fn test(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        // простые квадраты: цвет зависит от имени, чтобы и старая страница рисовала такие же
        let square = |id: &str| -> Pic {
            const ALL: [u32; 12] = [0xe5484d, 0xf76b15, 0xffb224, 0x46a758, 0x12a594, 0x00a2c7, 0x0090ff, 0x3e63dd, 0x6e56cf, 0xab4aba, 0xe93d82, 0x8d8d86];
            let c = ALL[id.bytes().map(|b| b as usize).sum::<usize>() % 12] | 0xff000000;
            Arc::new((c.to_le_bytes().repeat(64 * 64), 64, 64))
        };
        match v["do"].as_str().unwrap_or("") {
            "walk" => self.walk_test(v),
            "feed" if v["m"]["t"] == "mood" => self.mood(v["m"]["busy"] == true, v["m"]["music"] == true),
            "feed" if v["m"]["t"] == "hover" => self.hover(v["m"]["on"] == true, v["m"]["x"].as_f64().map(|x| x as f32), v["m"]["y"].as_f64().map(|y| y as f32)),
            "feed" => self.heard(v["m"].clone()),
            "pics" => {
                for id in v["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str()) {
                    let p = square(id);
                    let k = ICON * self.unit();
                    let pics = [k, k * (1.0 + GROWS[2])].map(|to| shrink(&p.0, p.1, to.round() as u32)).to_vec();
                    self.icons.insert(id.into(), super::Icon::of(pics));
                }
                self.live = true;
            }
            // настоящие программы этого компьютера: проверить чёткость значков
            "real" => unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
                let want: Vec<String> = v["names"].as_array().into_iter().flatten().map(text).collect();
                let k = ICON * self.unit();
                self.pins.clear();
                for a in start::apps().unwrap_or_default().into_iter().filter(|a| want.contains(&a.name)) {
                    let sides = [k.round() as u32, (k * (1.0 + GROWS[2])).round() as u32];
                    let pics = self.tile.map_or_else(|| start::pixels(&a.item, &sides), |dye| start::tiles(&a.item, &sides, dye));
                    self.icons.insert(a.id.clone(), super::Icon::of(pics));
                    self.names.insert(a.id.clone(), a.name);
                    self.pins.push(a.id);
                }
                self.gather();
            },
            "tray" => {
                let list = v["list"].as_array().into_iter().flatten().map(|i| (i["id"].as_u64().unwrap_or(0) as u32, text(&i["tip"]), Some(square(&format!("tray:{}", i["id"]))))).collect();
                self.marks(list);
            }
            // то, что прислала бы программа: {h, load: [вид, тысячные], badge: имя, call}
            "sign" => {
                use crate::band::{Phase, Sign};
                let load = v["load"].as_array().map(|l| ([Phase::Busy, Phase::Going, Phase::Stuck, Phase::Paused][l[0].as_u64().unwrap_or(1) as usize], l[1].as_u64().unwrap_or(0) as u16));
                let badge = v["badge"].as_str().map(|b| { let p = square(b); shrink(&p.0, p.1, 16) });
                self.sign(v["h"].as_i64().unwrap_or(0) as isize, Sign { load, badge, call: v["call"] == true });
            }
            "files" => {
                let list = v["list"].as_array().into_iter().flatten().map(|f| {
                    let photo = f["photo"] == true;
                    let p = square(&text(&f["name"]));
                    File { path: format!(r"C:\Test\{}", text(&f["name"])), name: text(&f["name"]), pic: Some(if photo { Arc::new((p.0[..64 * 40 * 4].to_vec(), 64, 40)) } else { shrink(&p.0, p.1, 40) }), photo }
                });
                self.filed(text(&v["key"]), list.collect(), n("total") as u32, n("fresh") as u32);
            }
            "place" => {
                let s = self.spot;
                self.place(Spot { x: v["x"].as_i64().map_or(s.x, |x| x as i32), scale: v["scale"].as_f64().unwrap_or(s.scale), covered: v["covered"] == true, ..s });
            }
            "move" => self.moved(n("x"), n("y")),
            "leave" => self.hover(false, None, None),
            "wheel" => self.wheel(n("by")),
            "down" => self.down(n("button") as u8, n("x"), n("y")),
            "up" => self.up(n("button") as u8, n("x"), n("y")),
            "lost" => self.lost(),
            "menu" => self.out_test = v["on"] == true,
            "clock" => {
                self.fixed = v["at"].as_str().and_then(Moment::of);
                self.live = true;
            }
            "feasts" => {
                self.feasts = v["on"] == true;
                self.live = true;
            }
            "stuck" => {
                if let Some(p) = &mut self.p {
                    p.stuck = v["ms"].as_u64().unwrap_or(700);
                }
            }
            "clear" => {
                self.paces.clear();
                self.sent.borrow_mut().clear();
            }
            // цвет под окном: снимки Windows отдаёт без прозрачности
            "back" => (self.back, self.live) = (v["c"].as_u64().map(|c| c as u32), true),
            "close" => INBOX.lock().unwrap().push_back(In::Close),
            _ => {}
        }
        if let Some(f) = v["say"].as_str() {
            let _ = std::fs::write(format!("{f}.part"), self.report().to_string());
            let _ = std::fs::rename(format!("{f}.part"), f);
        }
    }

    fn report(&self) -> Value {
        let name = |id: Id| match id {
            Id::Tile(w) => format!("Tile({})", if w { "wifi" } else { "bt" }),
            Id::More(w) => format!("More({})", if w { "nets" } else { "outs" }),
            Id::Level(w) => format!("Level({})", if w { "vol" } else { "bright" }),
            id => format!("{id:?}"),
        };
        let mut items: Vec<&Item> = self.items.iter().collect();
        items.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut hits: Vec<Value> = items.iter().filter(|i| !i.sep && !i.gone).map(|i| json!([format!("Item({})", i.key), i.x - i.w / 2.0, self.tall - 74.0, i.w, 74.0])).collect();
        hits.extend(self.hits.iter().map(|h| json!([name(h.id), h.a.x, h.a.y, h.a.w, h.a.h])));
        let t = self.time();
        let open = |p: Pop| self.leaf(p).on;
        let card = [(Pop::Tray, "tray"), (Pop::Cal, "cal"), (Pop::Peek, "peek"), (Pop::Fan, "fan"), (Pop::Group, "group")].into_iter().find(|b| open(b.0)).map(|b| b.1);
        json!({
            "w": self.w, "h": self.tall, "order": self.order, "pins": self.pins, "left": self.left, "width": self.width, "wake": self.wake, "eye": self.eye, "up": self.up, "slide": self.slide.x, "probe": self.probe.is_some(), "over": self.over, "shown": self.shown,
            "items": items.iter().map(|i| json!({"key": i.key, "x": i.x, "off": i.off.x, "s": i.s, "a": i.a, "w": i.w, "lift": i.lift, "back": i.back, "run": i.run, "front": i.front, "gone": i.gone, "hop": i.hop.is_some(), "live": i.live.report(), "name": i.name})).collect::<Vec<_>>(),
            "menu": open(Pop::Menu).then(|| json!({"x": self.at_x[0], "lines": self.rows.iter().filter(|r| !matches!(r.deed, Deed::Line)).map(|r| json!({"text": r.text, "bad": matches!(r.deed, Deed::Close)})).collect::<Vec<_>>()})),
            "box": card, "quick": open(Pop::Quick), "lists": {"nets": self.q.fold[0], "outs": self.q.fold[1]},
            "leaf": self.open().map(|p| json!([self.at_x[p as usize], self.leaf(p).w, self.leaf(p).h])), "cap": self.cap.0,
            "level": {"vol": self.q.level[0], "bright": self.q.level[1], "mute": self.q.mute}, "note": self.q.note, "peek": self.peek, "panes": self.panes.len(),
            "tip": self.tip.on.then(|| json!({"text": self.tip.text, "x": self.tip.x})), "hits": hits, "area": self.area,
            "cal": {"feasts": self.feasts, "line": self.feast[0], "odd": t.grid(self.month).iter().filter(|c| !c.off && days::of(c.n).odd).map(|c| c.day).collect::<Vec<_>>(), "title": t.title(self.month), "days": t.grid(self.month).iter().map(|c| json!([c.day, format!("{}{}{}", if c.off { "off " } else { "" }, if c.free { "free " } else { "" }, if c.today { "today" } else { "" }).trim()])).collect::<Vec<_>>()},
            "stacks": self.stacks, "groups": self.groups, "packed": self.packed(), "into": self.into, "festive": self.festive(), "snow": self.snow_report(), "blink": self.blink().is_some(), "walk": self.walk_report(),
            "sent": *self.sent.borrow(), "live": self.live, "paces": self.paces,
        })
    }
}
