//! Окно диспетчера и его связь с Windows: сообщения, потоки с данными и значками, показ по просьбе других процессов.
use super::*;
use crate::view::window::{down, easy, front, inner, make, quiet, scale_of, seat, still};
use crate::{files, log, tasks};
use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::sync::Mutex;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId, WaitForSingleObject};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("OstrovokManager");
/// Пришёл ответ из другого потока.
const RING: u32 = WM_APP + 7;
/// Просьба выйти вперёд. Ответ 1: вышли.
const SHOW: u32 = WM_APP + 8;
/// Размер окна в первый раз.
const SIZE: (f32, f32) = (956.0, 699.0);

enum Ev {
    Key(VIRTUAL_KEY, bool, bool),
    Letter(u16),
    Move(f32, f32),
    Down(bool, f32, f32, bool),
    Up(bool, f32, f32),
    Wheel(f32),
    Leave,
    Size,
    Lost,
    /// Показать автозагрузку.
    Boot,
    #[cfg(debug_assertions)]
    Test(Value),
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
}

static INBOX: Mutex<VecDeque<In>> = Mutex::new(VecDeque::new());

fn put(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

/// Из другого потока: ответ в очередь и будим окно.
fn hand(h: isize, i: In) {
    INBOX.lock().unwrap().push_back(i);
    unsafe {
        let _ = PostMessageW(Some(HWND(h as _)), RING, WPARAM(0), LPARAM(0));
    }
}

/// Окно, если оно сейчас не занято собой.
fn with<T>(f: impl FnOnce(&mut View) -> T) -> Option<T> {
    VIEW.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

fn tick() {
    with(|v| v.turn());
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || {
        let k = scale_of(h);
        ((l.0 & 0xFFFF) as i16 as f32 / k, (l.0 >> 16 & 0xFFFF) as i16 as f32 / k)
    };
    let press = |right: bool, twice: bool| {
        let (x, y) = at();
        SetCapture(h);
        put(Ev::Down(right, x, y, twice));
    };
    let release = |right: bool| {
        let (x, y) = at();
        // сначала само отпускание: потеря мыши сняла бы нажатие раньше
        put(Ev::Up(right, x, y));
        let _ = ReleaseCapture();
    };
    match m {
        RING => {}
        SHOW => {
            // ещё невидимое окно покажется само, как только нарисует список: пусть попросят ещё раз
            if !IsWindowVisible(h).as_bool() {
                return LRESULT(0);
            }
            if w.0 == 1 {
                put(Ev::Boot);
            }
            front(h);
            startup::shown();
            return LRESULT(1);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(Some(h), None);
            put(Ev::Size);
        }
        // под чужим окном Windows заменяет стекло серым; наше остаётся стеклом всегда
        WM_NCACTIVATE => return DefWindowProcW(h, m, WPARAM(1), l),
        WM_SIZE => {
            let small = w.0 == SIZE_MINIMIZED as usize;
            // из свёрнутого: цифры за это время устарели
            with(|v| {
                if std::mem::replace(&mut v.small, small) && !small {
                    v.ask(Cmd::Now);
                }
            });
            put(Ev::Size);
            // сразу, а не со следующим кадром: иначе край окна уезжал бы вперёд содержимого
            tick();
        }
        WM_DPICHANGED => {
            let a = &*(l.0 as *const RECT);
            let _ = SetWindowPos(h, None, a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOZORDER | SWP_NOACTIVATE);
            put(Ev::Size);
        }
        WM_GETMINMAXINFO => {
            let k = scale_of(h);
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (696.0 * k) as i32, y: (459.0 * k) as i32 };
        }
        // пока окно тянут, цикл сообщений крутит Windows: кадры рисуем по таймеру
        WM_ENTERSIZEMOVE => drop(SetTimer(Some(h), 1, 8, None)),
        WM_EXITSIZEMOVE => {
            let _ = KillTimer(Some(h), 1);
            // могли унести на другой экран
            put(Ev::Size);
        }
        WM_TIMER if w.0 == 1 => tick(),
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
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
        WM_MOUSELEAVE => put(Ev::Leave),
        WM_LBUTTONDOWN => press(false, false),
        WM_LBUTTONDBLCLK => press(false, true),
        WM_LBUTTONUP => release(false),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => press(true, false),
        WM_RBUTTONUP => release(true),
        WM_CAPTURECHANGED => put(Ev::Lost),
        WM_MOUSEWHEEL => put(Ev::Wheel((w.0 >> 16) as i16 as f32)),
        WM_KEYDOWN => {
            let k = VIRTUAL_KEY(w.0 as u16);
            // удержание клавиши не второе нажатие: иначе «Точно?» ответило бы само себе
            let again = l.0 >> 30 & 1 != 0 && matches!(k, VK_DELETE | VK_RETURN | VK_SPACE) && with(|v| v.focus == Focus::List) != Some(false);
            if !again {
                // правый Alt на некоторых раскладках приходит вместе с Ctrl
                put(Ev::Key(k, down(VK_CONTROL) && !down(VK_MENU), down(VK_SHIFT)));
            }
        }
        WM_CHAR => {
            if !down(VK_CONTROL) || down(VK_MENU) {
                put(Ev::Letter(w.0 as u16));
            }
        }
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
            let text = with(|v| v.hot == Some(Id::Find)).unwrap_or(false);
            SetCursor(LoadCursorW(None, if text { IDC_IBEAM } else { IDC_ARROW }).ok());
            return LRESULT(1);
        }
        #[cfg(debug_assertions)]
        WM_COPYDATA => {
            use windows::Win32::System::DataExchange::COPYDATASTRUCT;
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if c.dwData != 9 || c.lpData.is_null() {
                return LRESULT(0);
            }
            let t = String::from_utf16_lossy(std::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2));
            put(Ev::Test(serde_json::from_str(&t).unwrap_or_default()));
            let _ = PostMessageW(Some(h), RING, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
        WM_CLOSE => {
            with(|v| v.remember());
            let _ = DestroyWindow(h);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

impl View {
    /// Разбирает всё, что накопилось, и рисует кадр, если есть что.
    fn turn(&mut self) {
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            self.acted = Instant::now();
            match e {
                Ev::Key(k, c, s) => self.key(k, c, s),
                Ev::Letter(c) => self.letter(c),
                Ev::Move(x, y) => self.moved(x, y),
                Ev::Down(right, x, y, twice) => self.down(right, x, y, twice),
                Ev::Up(right, x, y) => self.up(right, x, y),
                Ev::Wheel(by) => {
                    let mut lines = 3u32;
                    let _ = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut _ as _), Default::default()) };
                    // «по странице» Windows записывает как очень большое число
                    self.wheel(by / 120.0 * lines.min(20) as f32 * 34.0);
                }
                Ev::Leave => self.left(),
                Ev::Size => self.sized(),
                Ev::Boot => self.choose(4),
                Ev::Lost => {
                    self.press = None;
                    self.live = true;
                }
                #[cfg(debug_assertions)]
                Ev::Test(v) => self.test(&v),
            }
        }
        loop {
            let Some(i) = INBOX.lock().unwrap().pop_front() else { break };
            match i {
                In::Say(_) if self.fed => {}
                In::Say(v) => self.heard(v),
                // видеокарта пропала, пока значок готовили: спросим его ещё раз
                In::Icon(..) if self.p.is_none() => {}
                In::Icon(key, px, got) => {
                    let bmp = got.and_then(|(b, w, h)| self.p.as_ref()?.bitmap(&b, w, h).ok());
                    self.live |= bmp.is_some();
                    self.pics.insert((key, px), Pic { bmp, born: Instant::now() });
                }
            }
        }
        if self.p.is_none() && self.card.is_some() {
            self.renew();
        }
        if unsafe { IsIconic(self.h) }.as_bool() {
            (self.live, self.wake) = (false, None);
            return;
        }
        if self.p.is_some() && self.live || self.wake.is_some_and(|t| Instant::now() >= t) {
            if self.draw().is_none() {
                self.renew();
            }
            // строка под курсором могла смениться
            if self.press.is_none() {
                self.aim();
            }
        }
    }

    fn sized(&mut self) {
        let (size, k) = (inner(self.h), scale_of(self.h));
        // свёрнутое окно размера не имеет
        if unsafe { IsIconic(self.h) }.as_bool() {
            return;
        }
        if k != self.scale {
            // картинки графиков нарисованы под прежний масштаб
            self.cards.iter_mut().for_each(|c| c.drawn = 0.0);
            self.big_drawn = 0.0;
        }
        (self.w, self.tall, self.scale) = (size.0 as f32 / k, size.1 as f32 / k, k);
        // строки и графики двигаются сами каждую секунду: без человека им хватает 100–120 кадров
        self.easy = easy(self.h);
        if self.p.as_mut().is_some_and(|p| p.resize(size, k).is_err()) {
            self.p = None;
        }
        if self.p.is_none() {
            self.renew();
        }
        self.clamp();
        self.live = true;
    }

    /// Рисовальщик заново: первый раз или когда видеокарта пропала.
    fn renew(&mut self) {
        self.p = None;
        self.pics.clear();
        self.big_bmp = None;
        self.big_drawn = 0.0;
        for c in &mut self.cards {
            (c.small, c.drawn) = (None, 0.0);
        }
        // ещё просыпается: о готовности скажет сама
        let ready = self.card.as_ref().map(|c| c.try_recv());
        if matches!(ready, Some(Err(std::sync::mpsc::TryRecvError::Empty))) {
            self.live = false;
            return;
        }
        self.card = None;
        let card = ready.and_then(|c| c.ok()).unwrap_or_else(Card::wake);
        self.p = card.and_then(|c| Paint::new(self.h, inner(self.h), self.scale, c)).ok();
        self.live = self.p.is_some();
        if !self.live {
            self.wake = Some(Instant::now() + Duration::from_millis(500));
        }
    }

    fn remember(&mut self) {
        let mut a = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if unsafe { GetWindowPlacement(self.h, &mut a) }.is_ok() {
            let n = a.rcNormalPosition;
            self.place = Some([n.left, n.top, n.right, n.bottom]);
            self.full = a.showCmd == SW_SHOWMAXIMIZED.0 as u32 || a.flags == WPF_RESTORETOMAXIMIZED && a.showCmd == SW_SHOWMINIMIZED.0 as u32;
            self.save();
        }
    }
}

// ---------- запуск ----------

/// Открыто ли окно сейчас.
pub fn here() -> bool {
    unsafe { FindWindowW(CLASS, None) }.is_ok()
}

/// Просит уже открытое окно выйти вперёд. false: окна нет или оно не отвечает.
fn call(boot: bool) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let mut said = 0;
        SendMessageTimeoutW(h, SHOW, WPARAM(boot as usize), LPARAM(0), SMTO_ABORTIFHUNG, 2000, Some(&mut said));
        said == 1
    }
}

/// Показать диспетчер из любого процесса: открытое окно выходит вперёд, иначе запускается новый процесс.
/// false: не получилось ни то, ни другое.
pub fn open() -> bool {
    open_at(false)
}

/// `boot`: сразу на странице автозагрузки.
pub fn open_at(boot: bool) -> bool {
    if call(boot) {
        return true;
    }
    // помощник вместо диспетчера Windows работает с правами администратора: наше окно с ними открываться не должно
    let Some(exe) = std::env::current_exe().ok().filter(|e| !e.ends_with("ostrovok-tm.exe")) else { return false };
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    const NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(exe).arg("--tasks").args(boot.then_some("--boot")).creation_flags(NO_WINDOW).spawn().is_ok()
}

/// `--tasks`: открывает окно и живёт, пока оно открыто.
pub fn serve() -> bool {
    run().is_ok()
}

fn run() -> Result<()> {
    let boot = std::env::args().any(|a| a == "--boot");
    crate::tint::adopt();
    unsafe {
        // два запуска подряд: второй ждёт, пока появится окно первого, и просит его выйти вперёд
        let one = CreateMutexW(None, true, w!("Local\\OstrovokManager"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(5) {
                if call(boot) {
                    return Ok(());
                }
                // прежнее окно как раз закрылось
                if WaitForSingleObject(one, 25) != WAIT_TIMEOUT {
                    break;
                }
            }
        }
        log::open("диспетчер", false);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let me = GetCurrentThreadId();
        let (tell, card) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(Card::wake());
            let _ = PostThreadMessageW(me, RING, WPARAM(0), LPARAM(0));
        });
        // своя кнопка на панели задач и в доке, отдельно от островка
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("Ostrovok.Tasks"));
        // под этим названием окно видно в списках Windows, доке и в самом диспетчере
        let (h, glass) = make(CLASS, w!("Диспетчер"), Some(heard))?;
        let _ = SetWindowTextW(h, &HSTRING::from(t!("Диспетчер", "Task manager")));
        let id = h.0 as isize;
        let (to, commands) = std::sync::mpsc::channel();
        std::thread::spawn(move || tasks::watch(std::sync::Arc::new(move |v| hand(id, In::Say(v))), commands, id));
        let (icons, wanted) = std::sync::mpsc::channel::<(String, u32)>();
        std::thread::spawn(move || {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            for (key, px) in wanted {
                let got = files::pixels(&key, px as i32, false);
                hand(id, In::Icon(key, px, got));
            }
        });
        let (size, k) = (inner(h), scale_of(h));
        let mut view = View::new(h, (size.0 as f32 / k, size.1 as f32 / k), k, glass, still(), to, icons);
        let full = seat(h, view.place, view.full, SIZE);
        view.card = Some(card);
        view.sized();
        if boot {
            view.choose(4);
        }
        VIEW.with(|v| *v.borrow_mut() = Some(view));
        if quiet() {
            // ровно 940 на 660 точек внутри рамки
            let mut a = RECT { left: 0, top: 0, right: (940.0 * k) as i32, bottom: (660.0 * k) as i32 };
            let _ = AdjustWindowRectExForDpi(&mut a, WS_OVERLAPPEDWINDOW, false, Default::default(), GetDpiForWindow(h));
            let _ = SetWindowPos(h, None, -4000, 100, a.right - a.left, a.bottom - a.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        // показываем уже со списком; Windows отвечает долго: дальше ждать нельзя
        let (mut shown, mut late, limit) = (false, false, Instant::now() + Duration::from_millis(900));
        let (mut m, mut moving) = (MSG::default(), true);
        loop {
            // сначала дождаться экрана, потом разобрать мышь: кадр получается по самому свежему её месту
            if moving {
                with(|v| v.p.as_ref().inspect(|p| p.wait()).is_some());
            }
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    VIEW.with(|v| v.borrow_mut().take());
                    crate::paint::close();
                    log::close(false);
                    return Ok(());
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let Some((live, wake, whole)) = with(|v| {
                v.turn();
                (v.live, v.wake, v.whole)
            }) else { continue };
            if !shown && (whole || Instant::now() >= limit) {
                shown = true;
                let _ = ShowWindow(h, if quiet() { SW_SHOWNOACTIVATE } else if full { SW_SHOWMAXIMIZED } else { SW_SHOW });
                front(h);
                log::seen();
                startup::shown();
                late = !whole;
            }
            // показали пустым, потому что списка не дождались: в отчёте видно, сколько его пришлось ждать
            if late && whole {
                late = false;
                log::note("список диспетчера появился позже окна");
            }
            moving = live;
            if !live {
                let wake = if shown { wake } else { Some(wake.map_or(limit, |t| t.min(limit))) };
                let ms = wake.map_or(u32::MAX, |t| t.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
                with(|v| v.p.as_mut().map(|p| p.doze()).is_some());
                MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}
