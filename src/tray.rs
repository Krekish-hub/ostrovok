//! Значки у часов. Программы отдают их окну класса `Shell_TrayWnd`, поэтому ставим своё такое окно впереди
//! окна Проводника, запоминаем значок и передаём каждое сообщение дальше. У Windows остаётся полная копия:
//! выключили панель или упали, и её значки на месте.
use crate::{start, taskbar, tasks, Msg};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use tao::event_loop::EventLoopProxy;
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Cmd {
    /// Список на экране: прислать его и присылать изменения.
    Open(bool),
    /// Кнопка: 0 левая, 1 средняя, 2 правая.
    Click { id: u32, button: u8, double: bool },
    Off,
}

/// Нужно ли окно. Панель могли выключить раньше, чем оно успело появиться.
pub static WANT: AtomicBool = AtomicBool::new(false);
static HOST: AtomicIsize = AtomicIsize::new(0);
static QUEUE: Mutex<Vec<Cmd>> = Mutex::new(Vec::new());
const WAKE: u32 = WM_APP + 1;
const TOP: usize = 1; // таймер: наше окно должно оставаться первым
const SAY: usize = 2; // таймер: собрать частые изменения в одно
const BACK: usize = 3; // таймер: вернуть клавиатуру, если на щелчок никто не ответил

/// Так Shell_NotifyIcon передаёт значок окну панели: все поля по 32 бита и в 64-битной Windows.
#[repr(C)]
#[derive(Clone, Copy)]
struct Notify {
    magic: u32,
    what: u32,
    size: u32,
    hwnd: i32,
    uid: u32,
    flags: u32,
    call: u32,
    icon: i32,
    tip: [u16; 128],
    state: u32,
    mask: u32,
    info: [u16; 256],
    version: u32,
    title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon: u32,
}

/// Вопрос «где на экране мой значок».
#[repr(C)]
#[derive(Clone, Copy)]
struct Where {
    magic: u32,
    what: u32,
    size: u32,
    pad: u32,
    hwnd: i32,
    uid: u32,
    guid: GUID,
}

struct Icon {
    id: u32,
    hwnd: isize,
    uid: u32,
    guid: GUID,
    call: u32,
    version: u32,
    tip: String,
    hidden: bool,
    px: Vec<u8>,
    side: i32,
    /// Готовая картинка. Делаем её, только когда список открыли.
    url: Option<String>,
}

struct State {
    ui: EventLoopProxy<Msg>,
    list: Vec<Icon>,
    next: u32,
    open: bool,
    at: POINT,
    explorer: isize,
    created: u32,
}

thread_local! {
    // Пока ждём ответа Проводника, Windows может отдать нам следующее сообщение, поэтому во время ожидания не занято
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

pub fn send(cmd: Cmd) {
    QUEUE.lock().unwrap().push(cmd);
    let h = HOST.load(Ordering::Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as _)), WAKE, WPARAM(0), LPARAM(0)) };
    }
}

/// Убрать своё окно и дождаться этого: дальше сообщения панели идут прямо Проводнику.
pub fn stop() {
    WANT.store(false, Ordering::Relaxed);
    if HOST.load(Ordering::Relaxed) == 0 {
        return;
    }
    send(Cmd::Off);
    for _ in 0..100 {
        if HOST.load(Ordering::Relaxed) == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Картинка из значка любого вида: рисуем на чёрном и на белом, разница и есть прозрачность.
fn image(icon: HICON) -> Option<(Vec<u8>, i32)> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let mut b = BITMAP::default();
        let one = if info.hbmColor.is_invalid() { info.hbmMask } else { info.hbmColor };
        GetObjectW(one.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        let side = b.bmWidth.clamp(16, 48);
        let mut head = BITMAPINFO::default();
        head.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side, biHeight: -side, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &head, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let was = SelectObject(dc, bmp.into());
        let n = (side * side * 4) as usize;
        let draw = |back: u8| {
            std::ptr::write_bytes(bits as *mut u8, back, n);
            let _ = DrawIconEx(dc, 0, 0, icon, side, side, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            std::slice::from_raw_parts(bits as *const u8, n).to_vec()
        };
        let (mut px, white) = (draw(0), draw(255));
        SelectObject(dc, was);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        for (p, w) in px.chunks_exact_mut(4).zip(white.chunks_exact(4)) {
            let a = 255 - (0..3).map(|i| w[i].saturating_sub(p[i])).max().unwrap_or(0) as u32;
            (0..3).for_each(|i| p[i] = (p[i] as u32 * 255 / a.max(1)).min(255) as u8);
            p[3] = a as u8;
        }
        Some((px, side))
    }
}

fn text(s: &[u16]) -> String {
    let n = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n]).lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ")
}

impl State {
    fn find(&mut self, hwnd: isize, uid: u32, guid: GUID) -> Option<usize> {
        self.list.iter().position(|i| if guid != GUID::zeroed() { i.guid == guid } else { i.hwnd == hwnd && i.uid == uid })
    }

    /// Запомнить значок. Ответ «нет» просит программу прислать его целиком.
    fn take(&mut self, n: &Notify) -> bool {
        let (hwnd, guid) = (n.hwnd as isize, if n.flags & 0x20 != 0 { n.guid } else { GUID::zeroed() });
        let at = self.find(hwnd, n.uid, guid);
        match n.what {
            0 | 1 => {
                let new = at.is_none();
                let at = at.unwrap_or_else(|| {
                    self.next += 1;
                    self.list.push(Icon { id: self.next, hwnd, uid: n.uid, guid, call: 0, version: 0, tip: String::new(), hidden: false, px: Vec::new(), side: 0, url: None });
                    self.list.len() - 1
                });
                let i = &mut self.list[at];
                let mut changed = new;
                if hwnd != 0 {
                    (i.hwnd, i.uid) = (hwnd, n.uid);
                }
                if n.flags & 1 != 0 {
                    i.call = n.call;
                }
                if n.flags & 2 != 0 && n.icon != 0 {
                    if let Some((px, side)) = image(HICON(n.icon as isize as _)) {
                        if px != i.px {
                            (i.px, i.side, i.url) = (px, side, None);
                            changed = true;
                        }
                    }
                }
                if n.flags & 4 != 0 {
                    let tip = text(&n.tip);
                    changed |= tip != i.tip;
                    i.tip = tip;
                }
                if n.flags & 8 != 0 && n.mask & 1 != 0 {
                    changed |= i.hidden != (n.state & 1 != 0);
                    i.hidden = n.state & 1 != 0;
                }
                let ok = i.call != 0;
                if changed {
                    self.later();
                }
                ok
            }
            2 => {
                if let Some(at) = at {
                    self.list.remove(at);
                    self.later();
                }
                at.is_some()
            }
            4 => {
                if let (Some(at), true) = (at, n.version <= 4) {
                    self.list[at].version = n.version;
                }
                at.is_some()
            }
            _ => false,
        }
    }

    fn later(&self) {
        if self.open {
            unsafe { SetTimer(Some(HWND(HOST.load(Ordering::Relaxed) as _)), SAY, 120, None) };
        }
    }

    fn say(&mut self) {
        // программа закрылась и не убрала за собой значок
        self.list.retain(|i| unsafe { IsWindow(Some(HWND(i.hwnd as _))) }.as_bool());
        let list: Vec<Value> = self
            .list
            .iter_mut()
            .filter(|i| !i.hidden)
            .map(|i| {
                if i.url.is_none() && !i.px.is_empty() {
                    i.url = start::picture(&i.px, i.side);
                }
                if i.tip.is_empty() {
                    i.tip = start::window_exe(HWND(i.hwnd as _)).and_then(|e| tasks::describe(&e)).unwrap_or("Без названия".into());
                }
                json!({"id": i.id, "tip": i.tip, "url": i.url})
            })
            .collect();
        let _ = self.ui.send_event(Msg::ToDock(json!({"t": "tray", "list": list})));
    }

    fn click(&mut self, id: u32, button: u8, double: bool) {
        let Some(i) = self.list.iter().find(|i| i.id == id && i.call != 0) else { return };
        let (to, call, version, uid) = (HWND(i.hwnd as _), i.call, i.version, i.uid);
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(to, Some(&mut pid));
            // меню закроется по щелчку мимо, только если программа сможет выйти вперёд
            if AllowSetForegroundWindow(pid).is_err() {
                let host = HWND(HOST.load(Ordering::Relaxed) as _);
                SwitchToThisWindow(host, true);
                let _ = AllowSetForegroundWindow(pid);
                SetTimer(Some(host), BACK, 700, None);
            }
            let _ = GetCursorPos(&mut self.at);
            let place = ((self.at.y as u32) << 16 | self.at.x as u32 & 0xFFFF) as usize;
            let tell = |what: u32| {
                let (w, l) = if version >= 4 { (place, uid << 16 | what) } else { (uid as usize, what) };
                let _ = SendNotifyMessageW(to, call, WPARAM(w), LPARAM(l as i32 as isize));
            };
            let (down, up, twice) = match button {
                0 => (WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK),
                1 => (WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MBUTTONDBLCLK),
                _ => (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_RBUTTONDBLCLK),
            };
            tell(if double { twice } else { down });
            tell(up);
            if version >= 3 && button != 1 {
                tell(if button == 0 { WM_USER } else { WM_CONTEXTMENU }); // NIN_SELECT
            }
        }
    }
}

/// Окно Проводника могло смениться: тогда программы заново пришлют значки, и важно успеть встать первыми.
fn stay_first(host: HWND) {
    let old = with(|s| s.explorer).unwrap_or(0);
    let now = taskbar::main_bar().map_or(0, |h| h.0 as isize);
    unsafe {
        if FindWindowW(w!("Shell_TrayWnd"), None).ok() != Some(host) {
            let _ = SetWindowPos(host, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if now != old {
            with(|s| s.explorer = now);
            // по этой метке программы находят, куда сообщать ход загрузки
            const BAND: PCWSTR = w!("TaskbandHWND");
            if now != 0 {
                let _ = SetPropW(host, BAND, Some(GetPropW(HWND(now as _), BAND)));
            }
            let created = with(|s| s.created).unwrap_or(0);
            let _ = SendNotifyMessageW(HWND_BROADCAST, created, WPARAM(0), LPARAM(0));
        }
    }
}

fn forward(msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let to = with(|s| s.explorer).unwrap_or(0);
    let mut out = 0usize;
    if to != 0 {
        unsafe { SendMessageTimeoutW(HWND(to as _), msg, w, l, SMTO_ABORTIFHUNG, 3000, Some(&mut out)) };
    }
    LRESULT(out as isize)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COPYDATA if l.0 != 0 => {
                let c = *(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 1 && c.cbData as usize >= size_of::<Notify>() {
                    let n = (c.lpData as *const Notify).read_unaligned();
                    let theirs = forward(msg, w, l);
                    let ours = with(|s| s.take(&n)).unwrap_or(false);
                    // изменение неизвестного значка: «нет», и программа добавит его заново, уже целиком
                    return if n.what == 1 { LRESULT(ours as isize) } else { LRESULT((ours || theirs.0 != 0) as isize) };
                }
                if c.dwData == 3 && c.cbData as usize >= size_of::<Where>() {
                    let q = (c.lpData as *const Where).read_unaligned();
                    let at = with(|s| s.find(q.hwnd as isize, q.uid, q.guid).map(|_| s.at)).flatten();
                    if let Some(at) = at.filter(|a| a.x != 0 || a.y != 0) {
                        let d = if q.what == 1 { -12 } else { 12 };
                        return LRESULT((((at.y + d) as u32) << 16 | (at.x + d) as u32 & 0xFFFF) as isize);
                    }
                }
                return forward(msg, w, l);
            }
            WAKE => {
                for cmd in std::mem::take(&mut *QUEUE.lock().unwrap()) {
                    match cmd {
                        Cmd::Open(on) => {
                            with(|s| {
                                s.open = on;
                                if on {
                                    s.say();
                                }
                            });
                        }
                        Cmd::Click { id, button, double } => {
                            with(|s| s.click(id, button, double));
                        }
                        Cmd::Off => {
                            let _ = DestroyWindow(h);
                            return LRESULT(0);
                        }
                    }
                }
            }
            WM_TIMER => match w.0 {
                TOP if !WANT.load(Ordering::Relaxed) => {
                    let _ = DestroyWindow(h);
                }
                TOP => stay_first(h),
                SAY => {
                    let _ = KillTimer(Some(h), SAY);
                    with(|s| if s.open { s.say() });
                }
                _ => {
                    let _ = KillTimer(Some(h), BACK);
                    if GetForegroundWindow() == h {
                        start::front();
                    }
                }
            },
            WM_DESTROY => {
                let _ = HOST.compare_exchange(h.0 as isize, 0, Ordering::Relaxed, Ordering::Relaxed);
                PostQuitMessage(0);
            }
            // команды панели задач: «показать рабочий стол» и другие. Сообщения всем окнам Проводник получает и сам
            WM_COMMAND | WM_USER..=0x7FFF => return forward(msg, w, l),
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}

/// Поток со своим окном. Живёт, пока включена наша панель.
pub fn watch(ui: EventLoopProxy<Msg>) {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&class); // при повторном включении класс уже есть
        let (wide, high) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        STATE.with(|s| *s.borrow_mut() = Some(State { ui, list: Vec::new(), next: 0, open: false, at: POINT::default(), explorer: 0, created }));
        let Ok(host) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("Shell_TrayWnd"), None, WS_POPUP, 0, high - 48, wide, 48, None, None, Some(module.into()), None) else { return };
        // программы с меньшими правами тоже должны достучаться
        let _ = ChangeWindowMessageFilterEx(host, WM_COPYDATA, MSGFLT_ALLOW, None);
        HOST.store(host.0 as isize, Ordering::Relaxed);
        stay_first(host);
        SetTimer(Some(host), TOP, 500, None);
        let _ = PostMessageW(Some(host), WAKE, WPARAM(0), LPARAM(0));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        STATE.with(|s| *s.borrow_mut() = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(size_of::<Notify>(), 964); // столько присылает shell32
        assert_eq!(size_of::<Where>(), 40);
        assert_eq!(text(&"Почта\r\n\r\n3 новых\0мусор".encode_utf16().collect::<Vec<_>>()), "Почта · 3 новых");
    }

    #[test]
    fn transparency() {
        let icon = unsafe { LoadIconW(None, IDI_WARNING) }.unwrap();
        let (px, side) = image(icon).unwrap();
        assert_eq!(px.len(), (side * side * 4) as usize);
        assert_eq!(px[3], 0); // угол треугольника прозрачный
        assert!(px.chunks_exact(4).any(|p| p[3] == 255)); // а середина нет
    }
}
