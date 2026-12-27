//! Окно проводника и его связь с Windows: сообщения, перетаскивание файлов, просьбы других процессов.
use super::*;
use crate::paint::Card;
use crate::{log, shelf};
use std::cell::RefCell;
use windows::core::{implement, w, Ref, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId, WaitForSingleObject};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("OstrovokFiles");
/// Пришёл ответ из другого потока.
const RING: u32 = WM_APP + 7;

enum Ev {
    Key(VIRTUAL_KEY, bool, bool, bool),
    Letter(u16),
    Move(f32, f32),
    Down(u8, f32, f32, bool, bool, bool),
    Up(u8, f32, f32, bool),
    Wheel(f32, bool, f32, f32),
    Leave,
    Size,
    Away,
    Lost,
    Side(bool),
    Go(String),
    Pick(Vec<String>),
    #[cfg(debug_assertions)]
    Test(Value),
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    /// Windows крутит свой цикл (размер окна, перетаскивание): кадры рисуем по таймеру.
    static MODAL: RefCell<bool> = const { RefCell::new(false) };
}

pub fn ring(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(h as _)), RING, WPARAM(0), LPARAM(0));
    }
}

fn put(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}

pub fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

/// Окно, если оно сейчас не занято собой.
fn with<T>(f: impl FnOnce(&mut View) -> T) -> Option<T> {
    VIEW.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

pub fn scale_of(h: HWND) -> f32 {
    unsafe { GetDpiForWindow(h) as f32 / 96.0 }
}

pub fn inner(h: HWND) -> (u32, u32) {
    let mut a = RECT::default();
    let _ = unsafe { GetClientRect(h, &mut a) };
    (a.right.max(1) as u32, a.bottom.max(1) as u32)
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || {
        let k = scale_of(h);
        ((l.0 & 0xFFFF) as i16 as f32 / k, (l.0 >> 16 & 0xFFFF) as i16 as f32 / k)
    };
    let press = |b: u8, twice: bool| {
        let (x, y) = at();
        SetCapture(h);
        put(Ev::Down(b, x, y, twice, down(VK_CONTROL), down(VK_SHIFT)));
    };
    let release = |b: u8| {
        let (x, y) = at();
        let _ = ReleaseCapture();
        put(Ev::Up(b, x, y, down(VK_SHIFT)));
    };
    match m {
        RING => {}
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(Some(h), None);
            put(Ev::Size);
        }
        // под чужим окном Windows заменяет стекло серым; наше остаётся стеклом всегда
        WM_NCACTIVATE => return DefWindowProcW(h, m, WPARAM(1), l),
        WM_SIZE => {
            put(Ev::Size);
            // сразу, а не со следующим кадром: иначе край окна уезжал бы вперёд содержимого
            tick(false);
        }
        WM_DPICHANGED => {
            let a = &*(l.0 as *const RECT);
            let _ = SetWindowPos(h, None, a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOZORDER | SWP_NOACTIVATE);
            put(Ev::Size);
        }
        WM_GETMINMAXINFO => {
            let k = scale_of(h);
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (656.0 * k) as i32, y: (460.0 * k) as i32 };
        }
        WM_ENTERSIZEMOVE => modal(h, true),
        WM_EXITSIZEMOVE => modal(h, false),
        WM_TIMER if w.0 == 1 => tick(true),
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
        WM_LBUTTONDOWN => press(1, false),
        WM_LBUTTONDBLCLK => press(1, true),
        WM_LBUTTONUP => release(1),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => press(2, false),
        WM_RBUTTONUP => release(2),
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => press(3, false),
        WM_MBUTTONUP => release(3),
        WM_XBUTTONUP => {
            put(Ev::Side(w.0 >> 16 & 1 != 0));
            return LRESULT(1);
        }
        WM_CAPTURECHANGED => put(Ev::Lost),
        WM_MOUSEWHEEL => {
            let (mut a, k) = (POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: (l.0 >> 16 & 0xFFFF) as i16 as i32 }, scale_of(h));
            let _ = ScreenToClient(h, &mut a);
            put(Ev::Wheel((w.0 >> 16) as i16 as f32, w.0 & 8 != 0, a.x as f32 / k, a.y as f32 / k));
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            put(Ev::Key(VIRTUAL_KEY(w.0 as u16), down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU)));
            if m == WM_SYSKEYDOWN && !(matches!(VIRTUAL_KEY(w.0 as u16), VK_LEFT | VK_RIGHT | VK_UP | VK_RETURN | VK_D)) {
                return DefWindowProcW(h, m, w, l);
            }
        }
        // Alt + буква иначе пищит
        WM_SYSCHAR if w.0 != 32 => {}
        WM_CHAR => {
            if !down(VK_CONTROL) || down(VK_MENU) {
                put(Ev::Letter(w.0 as u16));
            }
        }
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
            let text = with(|v| matches!(v.hot, Some(Id::Find | Id::Name)) || v.hot == Some(Id::Path) && v.focus == Focus::Path).unwrap_or(false);
            SetCursor(LoadCursorW(None, if text { IDC_IBEAM } else { IDC_ARROW }).ok());
            return LRESULT(1);
        }
        WM_ACTIVATE if w.0 & 0xFFFF == 0 => put(Ev::Away),
        WM_COPYDATA if l.0 != 0 => {
            let d = &*(l.0 as *const COPYDATASTRUCT);
            let text = crate::sys::letter(d);
            match d.dwData {
                1 => {
                    put(Ev::Go(text));
                    front(h);
                }
                2 => put(Ev::Pick(text.split('\n').map(String::from).collect())),
                #[cfg(debug_assertions)]
                9 => put(Ev::Test(serde_json::from_str(&text).unwrap_or_default())),
                _ => return LRESULT(0),
            }
            return LRESULT(1);
        }
        WM_CLOSE => {
            let _ = with(|v| v.remember());
            // копирование ещё идёт: окно прячем, а сами остаёмся, пока оно не закончится
            if files::WORK.load(std::sync::atomic::Ordering::Relaxed) > 0 {
                let _ = ShowWindow(h, SW_HIDE);
                SetTimer(Some(h), 2, 300, None);
            } else {
                let _ = DestroyWindow(h);
            }
        }
        WM_TIMER if w.0 == 2 => {
            if IsWindowVisible(h).as_bool() {
                let _ = KillTimer(Some(h), 2);
            } else if files::WORK.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                let _ = DestroyWindow(h);
            }
        }
        WM_DESTROY => {
            let _ = RevokeDragDrop(h);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

fn modal(h: HWND, on: bool) {
    MODAL.with(|m| *m.borrow_mut() = on);
    unsafe {
        if on {
            SetTimer(Some(h), 1, 8, None);
        } else {
            let _ = KillTimer(Some(h), 1);
        }
    }
}

/// Проверки, пока за компьютером работают: окно далеко за краем экрана и вперёд не лезет.
pub fn quiet() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OSTROVOK_QUIET").is_some()
}

/// Окно вперёд. Просит об этом другой процесс, поэтому Windows может отказать: тогда как в tao, через нажатие Alt.
pub fn front(h: HWND) {
    if quiet() {
        return;
    }
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        } else if !IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_SHOW);
        }
        if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
            let key = |up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LMENU, dwFlags: if up { KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY } else { KEYEVENTF_EXTENDEDKEY }, ..Default::default() } } };
            SendInput(&[key(false), key(true)], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(h);
        }
    }
}

impl View {
    /// Разбирает всё, что накопилось, и рисует кадр, если есть что. Возвращает, когда проснуться.
    fn turn_over(&mut self) {
        while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            match e {
                Ev::Key(k, c, s, a) => self.key(k, c, s, a),
                Ev::Letter(c) => self.letter(c),
                Ev::Move(x, y) => self.moved(x, y),
                Ev::Down(b, x, y, t, c, s) => self.down(b, x, y, t, c, s),
                Ev::Up(b, x, y, s) => self.up_(b, x, y, s),
                Ev::Wheel(by, ctrl, x, y) => {
                    self.mouse = (x, y);
                    let mut lines = 3u32;
                    let _ = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut _ as _), Default::default()) };
                    // «по странице» Windows записывает как очень большое число
                    self.wheel(if ctrl { by } else { by / 120.0 * lines.min(20) as f32 * 34.0 }, ctrl);
                }
                Ev::Leave => {
                    self.hot = None;
                    self.mouse = (-1.0, -1.0);
                    self.live = true;
                }
                Ev::Size => self.sized(),
                Ev::Away => self.shut_menu(),
                Ev::Lost => {
                    // рамку и нажатие прервали снаружи
                    if self.press.as_ref().is_some_and(|g| g.on) {
                        self.press = None;
                        self.live = true;
                    }
                }
                Ev::Side(back) => if back { self.back() } else { self.stride(false) },
                Ev::Go(p) => self.called_in(&p),
                Ev::Pick(l) => {
                    self.wish = Some(l);
                    self.grant();
                }
                #[cfg(debug_assertions)]
                Ev::Test(v) => self.test(&v),
            }
        }
        loop {
            let Some(v) = INBOX.lock().unwrap().pop_front() else { break };
            self.heard(&v);
        }
        self.take_pics();
        if self.p.is_none() && self.card.is_some() {
            self.renew();
        }
        if unsafe { IsIconic(self.h) }.as_bool() {
            self.live = false;
            self.wake = None;
            return;
        }
        if self.p.is_some() && self.live || self.wake.is_some_and(|t| Instant::now() >= t) {
            // место под мышью могло уехать вместе с прокруткой
            if self.draw().is_none() {
                self.renew();
            }
            if self.mouse.0 >= 0.0 && self.press.as_ref().is_none_or(|g| !g.on) {
                let hot = self.hit(self.mouse.0, self.mouse.1).map(|h| h.id);
                if hot != self.hot {
                    (self.hot, self.hot_at, self.live) = (hot, Instant::now(), true);
                }
            }
        }
    }

    fn sized(&mut self) {
        let (size, k) = (inner(self.h), scale_of(self.h));
        (self.w, self.tall, self.scale) = (size.0 as f32 / k, size.1 as f32 / k, k);
        if self.p.as_mut().is_none_or(|p| p.resize(size, k).is_err()) {
            self.renew();
        }
        self.live = true;
    }

    /// Рисовальщик заново: первый раз или когда видеокарта пропала.
    fn renew(&mut self) {
        self.p = None;
        self.pics.clear();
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
            self.keep.place = Some([n.left, n.top, n.right, n.bottom]);
            self.keep.full = a.showCmd == SW_SHOWMAXIMIZED.0 as u32 || a.flags == WPF_RESTORETOMAXIMIZED && a.showCmd == SW_SHOWMINIMIZED.0 as u32;
            self.keep.save();
        }
    }

    /// Просьбы проверок: нажатия и состояние в файл.
    #[cfg(debug_assertions)]
    fn test(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        match v["do"].as_str().unwrap_or("") {
            "go" => self.go(v["path"].as_str().unwrap_or(""), 1.0, true, None),
            "fresh" => self.fresh(v["path"].as_str().unwrap_or(""), false),
            "tab" => self.tab(n("n") as usize),
            "drop" => self.drop_tab(n("n") as usize),
            "pick" => drop(self.pick_one(v["path"].as_str().unwrap_or(""))),
            "open" => self.act(Act::Open),
            "view" => self.act(Act::View),
            "look" => self.look(),
            "shut" => self.shut_look(),
            "file" => self.act(Act::File),
            "unzip" => self.act(Act::Unzip(None)),
            "del" => self.act(Act::Drop),
            "undo" => self.act(Act::Undo),
            "ours" => self.act(Act::Ours),
            "rename" => self.act(Act::Rename),
            "sort" => self.sort_by(n("n") as u8),
            "wheel" => self.wheel(n("by"), v["ctrl"] == true),
            "type" => v["text"].as_str().unwrap_or("").encode_utf16().for_each(|c| self.letter(c)),
            "key" => self.key(VIRTUAL_KEY(n("k") as u16), v["ctrl"] == true, v["shift"] == true, v["alt"] == true),
            "move" => self.moved(n("x"), n("y")),
            "clear" => self.paces.clear(),
            // то же, что делает Target, но без мыши
            "over" => {
                let paths = v["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect();
                self.over = Some(Over { paths, own: v["own"] == true, x: 0.0, y: 0.0, to: None, el: None, copy: true, since: Instant::now() });
                self.aim(n("x"), n("y"), v["ctrl"] == true, v["shift"] == true);
            }
            "land" => self.landed(),
            "down" => self.down(1, n("x"), n("y"), false, v["ctrl"] == true, v["shift"] == true),
            "up" => self.up_(1, n("x"), n("y"), false),
            "click" => {
                let b = if v["right"] == true { 2 } else if v["mid"] == true { 3 } else { 1 };
                self.moved(n("x"), n("y"));
                self.down(b, n("x"), n("y"), v["twice"] == true, v["ctrl"] == true, v["shift"] == true);
                self.up_(b, n("x"), n("y"), false);
            }
            _ => {}
        }
        if let Some(f) = v["say"].as_str() {
            let _ = std::fs::write(format!("{f}.part"), self.report().to_string());
            let _ = std::fs::rename(format!("{f}.part"), f);
        }
    }
}

/// Кадр изнутри чужого цикла сообщений.
fn tick(timer: bool) {
    if timer && !MODAL.with(|m| *m.borrow()) {
        return;
    }
    with(|v| v.turn_over());
}

// ---------- перетаскивание ----------

#[implement(IDropTarget)]
struct Target {
    h: HWND,
    /// Картинку под курсором рисует Windows.
    image: Option<IDropTargetHelper>,
}

/// Файлы, которые сейчас тянут из нашего окна.
static OWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl Target_Impl {
    fn aim(&self, at: &POINTL, keys: MODIFIERKEYS_FLAGS, effect: *mut DROPEFFECT) {
        let mut p = POINT { x: at.x, y: at.y };
        let k = scale_of(self.h);
        let _ = unsafe { ScreenToClient(self.h, &mut p) };
        let ok = with(|v| v.aim(p.x as f32 / k, p.y as f32 / k, keys.0 & MK_CONTROL.0 != 0, keys.0 & MK_SHIFT.0 != 0)).unwrap_or(false);
        // источнику всегда отвечаем «копия»: переносим мы сами через Windows, иначе он удалил бы свои файлы ещё раз
        unsafe { *effect = if ok { *effect & DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        tick(false);
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let own = OWN.lock().unwrap().clone();
        let paths = if own.is_empty() { shelf::carried(data.as_ref()) } else { own.clone() };
        if !paths.is_empty() {
            with(|v| v.over = Some(Over { paths, own: !own.is_empty(), x: 0.0, y: 0.0, to: None, el: None, copy: true, since: Instant::now() }));
        }
        self.aim(at, keys, effect);
        if let Some(i) = &self.image {
            unsafe {
                let _ = i.DragEnter(self.h, data.as_ref(), &POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.aim(at, keys, effect);
        if let Some(i) = &self.image {
            unsafe {
                let _ = i.DragOver(&POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        with(|v| {
            v.over = None;
            v.live = true;
        });
        ring(self.h.0 as isize);
        if let Some(i) = &self.image {
            unsafe {
                let _ = i.DragLeave();
            }
        }
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.aim(at, keys, effect);
        if let Some(i) = &self.image {
            unsafe {
                let _ = i.Drop(data.as_ref(), &POINT { x: at.x, y: at.y }, *effect);
            }
        }
        with(|v| v.landed());
        ring(self.h.0 as isize);
        Ok(())
    }
}

/// Тянем файлы: дальше их ведёт сама Windows, и бросить их можно в любую программу.
fn carry(h: HWND, paths: Vec<String>) {
    let Ok(data) = shelf::data_object(&paths) else { return };
    *OWN.lock().unwrap() = paths;
    modal(h, true);
    unsafe {
        let _ = ReleaseCapture();
        let _ = SHDoDragDrop(Some(h), &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE);
    }
    // унесённый файл должен пропасть сразу. Переносит его чужая программа, иногда уже после броска,
    // а Проводник о переносе честно не говорит (отвечает «ничего»), поэтому перечитываем всегда
    std::thread::spawn(|| {
        for ms in [0, 350, 700] {
            std::thread::sleep(Duration::from_millis(ms));
            files::POKE.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    modal(h, false);
    OWN.lock().unwrap().clear();
    with(|v| {
        v.over = None;
        v.press = None;
        v.live = true;
    });
}

// ---------- запуск ----------

/// Открыто ли окно сейчас.
pub fn here() -> bool {
    unsafe { FindWindowW(CLASS, None) }.is_ok()
}

/// Просит уже открытое окно. `kind`: 1 показать папку, 2 выделить файлы. false: окна нет.
pub fn ask(kind: usize, text: &str) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let text: Vec<u16> = text.encode_utf16().collect();
        let data = COPYDATASTRUCT { dwData: kind, cbData: text.len() as u32 * 2, lpData: text.as_ptr() as _ };
        let mut said = 0;
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as _), SMTO_ABORTIFHUNG, 3000, Some(&mut said));
        said == 1
    }
}

/// Открывает окно и живёт, пока оно открыто.
pub fn run(path: &str, begin: impl FnOnce(isize)) -> Result<()> {
    crate::tint::adopt();
    unsafe {
        // два запуска подряд: второй ждёт, пока появится окно первого, и отдаёт папку ему
        let one = CreateMutexW(None, true, w!("Local\\OstrovokFiles"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(5) {
                if ask(1, path) {
                    begin(0);
                    return Ok(());
                }
                // прежнее окно как раз закрылось
                if WaitForSingleObject(one, 25) != WAIT_TIMEOUT {
                    break;
                }
            }
        }
        log::open("проводник", false);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        let me = GetCurrentThreadId();
        let (tell, card) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(Card::wake());
            let _ = PostThreadMessageW(me, RING, WPARAM(0), LPARAM(0));
        });
        // своя кнопка на панели задач и в доке, отдельно от островка
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("Ostrovok.Files"));
        let (h, glass) = make(CLASS, w!("Проводник"), Some(heard))?;
        let _ = SetWindowTextW(h, &HSTRING::from(t!("Проводник", "Files")));
        let (size, k) = (inner(h), scale_of(h));
        let mut view = View::new(h, size.0 as f32 / k, size.1 as f32 / k, k, glass, still(), path.into(), None);
        let full = seat(h, view.keep.place, view.keep.full, (1076.0, 739.0));
        view.card = Some(card);
        view.sized();
        VIEW.with(|v| *v.borrow_mut() = Some(view));
        let target: IDropTarget = Target { h, image: CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_ALL).ok() }.into();
        let _ = RegisterDragDrop(h, &target);
        begin(h.0 as isize);
        if quiet() {
            let _ = SetWindowPos(h, None, -4000, 100, 1076, 739, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        // Окно показываем уже с содержимым. Пустое стекло со своим заголовком выглядело чужим окном,
        // которое сменяется нашим. Папка отвечает долго (сеть, уснувший диск): дальше ждать нельзя
        let (mut shown, limit) = (false, Instant::now() + Duration::from_millis(if glass { 700 } else { 3000 }));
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
            let Some((live, wake, later)) = with(|v| {
                v.turn_over();
                (v.live, v.wake, std::mem::take(&mut v.later))
            }) else { continue };
            for job in later {
                match job {
                    Later::Drag(l) => carry(h, l),
                    Later::Close => drop(PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))),
                    Later::Title(t) => drop(SetWindowTextW(h, &HSTRING::from(t))),
                }
            }
            if !shown && (Instant::now() >= limit || with(|v| v.whole).unwrap_or(true)) {
                shown = true;
                with(|v| v.whole = true);
                let _ = ShowWindow(h, if quiet() { SW_SHOWNOACTIVATE } else if full { SW_SHOWMAXIMIZED } else { SW_SHOW });
                front(h);
                log::seen();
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

/// Своё окно с матовым стеклом, пока невидимое. Второе: получилось ли стекло (в Windows 10 его нет).
pub unsafe fn make(name: PCWSTR, title: PCWSTR, heard: WNDPROC) -> Result<(HWND, bool)> {
    let module = GetModuleHandleW(None)?;
    let icon = |side: i32| LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, side, side, LR_DEFAULTCOLOR).ok().map(|i| HICON(i.0)).unwrap_or_default();
    let class = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: CS_DBLCLKS, lpfnWndProc: heard, hInstance: module.into(), lpszClassName: name, hIcon: icon(GetSystemMetrics(SM_CXICON)), hIconSm: icon(GetSystemMetrics(SM_CXSMICON)), ..Default::default() };
    RegisterClassExW(&class);
    let h = CreateWindowExW(if quiet() { WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE } else { WS_EX_NOREDIRECTIONBITMAP }, name, title, WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, 0, 100, 100, None, None, Some(module.into()), None)?;
    let set = |what, v: u32| DwmSetWindowAttribute(h, what, &v as *const _ as _, 4).is_ok();
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    let glass = set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0 as u32);
    set(DWMWA_CAPTION_COLOR, if glass { 0xFFFF_FFFF } else { 0x120F0F });
    if glass {
        let _ = DwmExtendFrameIntoClientArea(h, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
    }
    Ok((h, glass))
}

/// Сколько обновлений экрана держать кадр, чтобы вышло 100–120 кадров в секунду: мелким движениям больше не нужно.
pub fn easy(h: HWND) -> u32 {
    rate(h).map_or(1, |hz| (hz / 100).clamp(1, 4))
}

/// То же для глаз питомца, который ничем не занят: им хватает 50–75 кадров в секунду.
pub fn eyes(h: HWND) -> u32 {
    rate(h).map_or(1, |hz| (hz.saturating_add(5) / 50).clamp(1, 4))
}

/// То же для движений, которые идут долго: не больше 60 кадров в секунду.
pub fn calm(h: HWND) -> u32 {
    rate(h).map_or(1, |hz| hz.saturating_sub(5).div_ceil(60).clamp(1, 4))
}

/// С какой длины кадр на этом экране медленный, с: на экране с 30 кадрами в секунду и ровный длится 33 мс.
pub fn late(h: HWND) -> f32 {
    rate(h).map_or(0.0, |hz| 1.7 / hz as f32).max(0.028)
}

/// Сколько раз в секунду обновляется экран, на котором окно.
fn rate(h: HWND) -> Option<u32> {
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let mut screen = MONITORINFOEXW::default();
    screen.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let known = unsafe {
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut screen as *mut _ as _).as_bool()
            && EnumDisplaySettingsW(PCWSTR(screen.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool()
    };
    // 0 и 1 значат «как решит видеокарта»
    Some(mode.dmDisplayFrequency).filter(|hz| known && *hz > 1)
}

/// В настройках Windows анимации выключены.
pub fn still() -> bool {
    let mut moves = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut moves as *mut _ as _), Default::default()) };
    !moves.as_bool()
}

/// Ставит окно туда, где оно было, если это место ещё на экране; иначе посередине экрана с курсором.
/// `size`: размер в первый раз. Ответ: развернуть ли на весь экран.
pub unsafe fn seat(h: HWND, was: Option<[i32; 4]>, full: bool, size: (f32, f32)) -> bool {
    let k = scale_of(h);
    if let Some([l, t, r, b]) = was {
        let a = RECT { left: l, top: t, right: r, bottom: b };
        let m = MonitorFromRect(&a, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !m.is_invalid() && GetMonitorInfoW(m, &mut i).as_bool() && t >= i.rcMonitor.top - 8 && t < i.rcWork.bottom - 60 && r - l > 200 && b - t > 200 {
            let _ = SetWindowPos(h, None, l, t, r - l, b - t, SWP_NOZORDER | SWP_NOACTIVATE);
            return full;
        }
    }
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut i);
    let a = i.rcWork;
    let (w, t) = (((size.0 * k) as i32).min(a.right - a.left), ((size.1 * k) as i32).min(a.bottom - a.top));
    let _ = SetWindowPos(h, None, a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - t) / 2, w, t, SWP_NOZORDER | SWP_NOACTIVATE);
    false
}
