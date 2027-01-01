//! Панель задач, спрятанная целиком. Уезжает и выезжает её сама Windows (режим автоскрытия),
//! а мы убираем окно, когда оно уже за краем: иначе внизу остаётся полоска.
//! Прежний режим лежит в файле, пока панель спрятана: по нему вернём всё и после сбоя.
use crate::{log, start, sys, tray, Msg};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Cmd {
    Hide(bool),
    /// Показать ненадолго: понадобились значки у часов.
    Peek,
    /// Windows показала своё окно или открыла Проводник заново.
    Look,
}

/// Сюда `tray` шлёт известия о панели Windows.
pub static BELL: OnceLock<Sender<Cmd>> = OnceLock::new();

/// Панель показалась: посмотреть на неё сейчас, а не по часам.
pub fn look() {
    let _ = BELL.get().map(|b| b.send(Cmd::Look));
}

/// Панель прячем только после записи прежнего режима. Ждущую просьбу может разбудить `Look`, но не закрытие.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hiding {
    Off,
    WaitingShell,
    WaitingMarker,
    On,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Remember {
    Ready,
    MissingTray,
    Blocked,
}

impl Hiding {
    fn attempt(&mut self, explicit: bool, remember: impl FnOnce() -> Remember) -> bool {
        if !explicit && !matches!(*self, Self::WaitingShell | Self::WaitingMarker) { return false; }
        *self = match remember() {
            Remember::Ready => Self::On,
            Remember::MissingTray => Self::WaitingShell,
            Remember::Blocked => Self::WaitingMarker,
        };
        *self == Self::On
    }

    fn cancel(&mut self) {
        *self = Self::Off;
    }
}

static HIDING: Mutex<Hiding> = Mutex::new(Hiding::Off);

fn hiding_now() -> Hiding {
    *HIDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Без дока нет собственного окна трея. Даём Проводнику немного времени при первой просьбе,
/// затем ждём только явного повторного включения или уже имеющегося события Look.
const SHELL_TRIES: u8 = 5;
const SHELL_WAIT: Duration = Duration::from_secs(1);

#[derive(Default)]
struct ShellRetry(u8);

impl ShellRetry {
    fn begin(&mut self, state: Hiding) {
        self.0 = if state == Hiding::WaitingShell { SHELL_TRIES } else { 0 };
    }

    fn delay(&self, state: Hiding) -> Option<Duration> {
        (self.0 > 0 && state == Hiding::WaitingShell).then_some(SHELL_WAIT)
    }

    fn tick(&mut self, state: Hiding) -> bool {
        if self.delay(state).is_none() {
            self.cancel();
            return false;
        }
        self.0 -= 1;
        true
    }

    fn cancel(&mut self) { self.0 = 0; }
}

/// Показывать панель, если задержать курсор у нижнего края. Со своей нижней панелью это только мешает.
pub static EDGE: AtomicBool = AtomicBool::new(true);

fn note() -> PathBuf {
    sys::data_dir().join("taskbar")
}

/// Панель Проводника. Окно такого же класса есть и у нас (`tray.rs`), его пропускаем.
pub fn main_bar() -> Option<HWND> {
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("Shell_TrayWnd"), None) } {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid != 0 && pid != std::process::id() {
            return Some(h);
        }
        last = Some(h);
    }
    None
}

/// Панели на всех мониторах.
fn bars() -> Vec<HWND> {
    let mut all: Vec<HWND> = main_bar().into_iter().collect();
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) } {
        all.push(h);
        last = Some(h);
    }
    all
}

fn mode() -> u32 {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 }
}

fn valid_mode(state: u32) -> bool {
    state & !(ABS_AUTOHIDE | ABS_ALWAYSONTOP) == 0
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Capture {
    State(u32),
    MissingTray,
    Unknown,
}

/// Ноль у GETSTATE годится только тогда, когда реальная панель не исчезла за время запроса.
fn capture_mode<T: PartialEq>(mut main: impl FnMut() -> Option<T>, read: impl FnOnce() -> u32) -> Capture {
    let Some(h) = main() else { return Capture::MissingTray };
    let state = read();
    if main() != Some(h) { return Capture::MissingTray; }
    if valid_mode(state) { Capture::State(state) } else { Capture::Unknown }
}

fn read_marker(path: &Path) -> io::Result<Option<u32>> {
    match std::fs::read_to_string(path) {
        Ok(text) => text.trim().parse::<u32>().ok().filter(|state| valid_mode(*state)).map(Some)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn set_mode(state: u32) {
    // пока Проводник занят или меняются окна панели, просьба может потеряться: убеждаемся, что она дошла
    for _ in 0..20 {
        if let Some(h) = main_bar() {
            ask_mode(state, h);
            if mode() & ABS_AUTOHIDE == state & ABS_AUTOHIDE && main_bar() == Some(h) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn ask_mode(state: u32, h: HWND) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, lParam: LPARAM(state as isize), ..Default::default() };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}

fn show(on: bool) {
    for h in bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() != on {
                let _ = ShowWindowAsync(h, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}

/// Три наблюдения подряд: настоящая панель на месте, окна видны и режим вернулся.
fn restore_seen(seen: &mut usize, count: usize, visible: bool, actual: Option<u32>, wanted: u32) -> bool {
    let ready = count > 0 && visible && actual.is_some_and(|state| state & ABS_AUTOHIDE == wanted & ABS_AUTOHIDE);
    *seen = if ready { *seen + 1 } else { 0 };
    *seen >= 3
}

/// Не забываем прежний режим, пока Проводник действительно его не вернул.
fn finish_restore(path: &Path, confirmed: bool) -> bool {
    confirmed && std::fs::remove_file(path).is_ok()
}

/// Вернуть панель, как была. Ничего не делает, если мы её не прятали.
pub fn restore() {
    let mut hiding = HIDING.lock().unwrap_or_else(|e| e.into_inner());
    hiding.cancel();
    let path = note();
    let wanted = match read_marker(&path) {
        Ok(Some(wanted)) => wanted,
        Ok(None) => return,
        Err(_) => {
            // Прежний режим неизвестен: не угадываем его и не стираем запись.
            tray::stop();
            show(true);
            log::note("не удалось прочитать прежний режим панели Windows; её окно возвращено без смены режима");
            return;
        }
    };
    {
        tray::stop(); // просьбы к панели идут через первое окно её класса, а это могло быть наше
        show(true);
        set_mode(wanted);
        // прошлая просьба спрятать панель могла ещё не выполниться и сработать уже после нашей
        let mut seen = 0;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(50));
            let main = main_bar();
            let all = bars();
            let visible = all.iter().all(|&h| unsafe { IsWindowVisible(h) }.as_bool());
            // GETSTATE без панели может вернуть ноль, как будто автоскрытие выключено.
            let actual = main.filter(|h| all.contains(h)).and_then(|h| {
                let state = mode();
                (main_bar() == Some(h) && valid_mode(state)).then_some(state)
            });
            if restore_seen(&mut seen, all.len(), visible, actual, wanted) {
                break;
            }
            show(true);
        }
        if !finish_restore(&path, seen >= 3) {
            log::note("не удалось подтвердить возврат панели Windows или убрать запись о прежнем режиме");
        }
    }
}

fn remember(path: &Path, read: impl FnOnce() -> Capture) -> Remember {
    match read_marker(path) {
        Ok(Some(_)) => Remember::Ready, // в оставшейся записи настоящий прежний режим, а не наш
        Ok(None) => {
            let state = match read() {
                Capture::State(state) if valid_mode(state) => state,
                Capture::MissingTray => return Remember::MissingTray,
                _ => return Remember::Blocked,
            };
            // Не подменяем запись, если она появилась за время запроса.
            let wrote = match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut file) => file.write_all(state.to_string().as_bytes()).and_then(|_| file.sync_all()).is_ok(),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => read_marker(path).is_ok_and(|state| state.is_some()),
                Err(_) => false,
            };
            if wrote { Remember::Ready } else { Remember::Blocked }
        }
        Err(_) => Remember::Blocked, // неопределённое прошлое: не прячем панель
    }
}

fn hide(explicit: bool) -> bool {
    let mut hiding = HIDING.lock().unwrap_or_else(|e| e.into_inner());
    hiding.attempt(explicit, || remember(&note(), || capture_mode(main_bar, mode)))
}

fn monitor(p: POINT) -> RECT {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut i);
    }
    i.rcMonitor
}

fn inside(p: POINT, r: RECT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

/// Видимая часть панели на её мониторе. None: панель уже за краем.
fn on_screen(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    let m = monitor(POINT { x: (r.left + r.right) / 2, y: r.top.min(r.bottom - 1) });
    let seen = m.bottom.min(r.bottom) - r.top;
    (seen > 6).then_some(r)
}

/// Открыто то, что выезжает из самой панели: скрытые значки, быстрые настройки, «Пуск».
fn flyout() -> bool {
    let mut name = [0u16; 80];
    let front = unsafe { GetForegroundWindow() };
    let n = unsafe { GetClassNameW(front, &mut name) } as usize;
    match String::from_utf16_lossy(&name[..n]).as_str() {
        "TopLevelWindowForOverflowXamlIsland" | "NotifyIconOverflowWindow" | "XamlExplorerHostIslandWindow" | "ControlCenterWindow" | "#32768" => true,
        // такой же класс у экрана блокировки и у приложений, поэтому смотрим, чьё окно
        "Windows.UI.Core.CoreWindow" => start::window_exe(front).is_some_and(|exe| {
            let exe = exe.to_lowercase();
            ["startmenuexperiencehost.exe", "searchhost.exe", "shellexperiencehost.exe"].iter().any(|n| exe.ends_with(n))
        }),
        _ => false,
    }
}

/// Пора ли убрать окно панели. Без дока с ней работают мышью: ждём, пока курсор уйдёт и закроется то, что из неё выехало.
/// С доком она не нужна никогда. Раньше, если Windows показывала её сама, пока курсор внизу, над доком, они так и стояли вдвоём.
fn away(dock: bool, over: bool, flyout: bool, gone: bool, since: Duration) -> bool {
    (dock || !over && !flyout) && (gone || since > Duration::from_millis(1500))
}

/// Как часто смотреть на панель. `calm`: она спрятана, и край экрана ей не нужен; `told`: о её окне скажет сама Windows;
/// `game`: на экране игра, и у края панель всё равно не покажем.
fn pace(calm: bool, told: bool, game: bool) -> Duration {
    Duration::from_millis(match (calm, told, game) {
        (true, true, _) => 5000,
        (true, false, false) => 400,
        (_, _, true) => 1000,
        _ => 80,
    })
}

pub fn watch(_: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    let mut said: Option<Instant> = None;
    let mut on = false;
    let mut retry = ShellRetry::default();
    let mut peek: Option<Instant> = None; // до какого времени показываем
    let mut slide = Instant::now(); // даём анимации доиграть
    let mut edge = 0;
    let mut calm = false; // панель спрятана, и за краем экрана следить не нужно
    loop {
        // Выключено: просто ждём. Только первая просьба без Проводника имеет короткий предел ожидания.
        let pace = pace(calm, tray::TOLD.load(Ordering::Relaxed), peek.is_none() && crate::HIDDEN.load(Ordering::Relaxed));
        let cmd = if on { commands.recv_timeout(pace) } else if let Some(wait) = retry.delay(hiding_now()) {
            commands.recv_timeout(wait)
        } else { commands.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        calm = false;
        match cmd {
            Ok(Cmd::Hide(true)) => {
                on = hide(true);
                retry.begin(hiding_now());
                slide = Instant::now();
                if !on {
                    peek = None;
                    show(true);
                    log::note("панель Windows не спрятана: прежний режим не подтверждён");
                }
            }
            Ok(Cmd::Hide(false)) => {
                on = false;
                retry.cancel();
                peek = None;
                restore();
            }
            Ok(Cmd::Peek) if on => {
                peek = Some(Instant::now() + Duration::from_secs(5));
                show(true);
                if let Some(h) = main_bar() {
                    std::thread::sleep(Duration::from_millis(60));
                    unsafe {
                        let _ = SetForegroundWindow(h); // активная панель выезжает сама
                    }
                }
            }
            Ok(Cmd::Look) if !on => {
                if hide(false) {
                    on = true;
                    slide = Instant::now();
                }
                if hiding_now() != Hiding::WaitingShell { retry.cancel(); }
            }
            Err(RecvTimeoutError::Timeout) if !on => {
                if retry.tick(hiding_now()) && hide(false) {
                    on = true;
                    slide = Instant::now();
                }
                if hiding_now() != Hiding::WaitingShell { retry.cancel(); }
            }
            Ok(Cmd::Peek | Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !on {
            continue;
        }
        let hiding = HIDING.lock().unwrap_or_else(|e| e.into_inner());
        if *hiding != Hiding::On {
            return; // программа закрывается
        }
        if mode() & ABS_AUTOHIDE == 0 {
            set_mode(ABS_AUTOHIDE); // и в первый раз, и после перезапуска Проводника
            slide = Instant::now();
        }
        let mut c = POINT::default();
        let _ = unsafe { GetCursorPos(&mut c) };
        let bars = bars();
        let over = bars.iter().any(|&h| unsafe { IsWindowVisible(h) }.as_bool() && on_screen(h).is_some_and(|r| inside(c, r)));
        if let Some(until) = peek {
            if over || flyout() {
                peek = Some(until.max(Instant::now() + Duration::from_millis(600)));
            } else if Instant::now() > until {
                peek = None;
                slide = Instant::now();
                // активная панель сама не уедет: отдаём клавиатуру последнему окну
                if bars.contains(&unsafe { GetForegroundWindow() }) {
                    start::front();
                }
            }
            continue;
        }
        // курсор задержался у самого нижнего края
        let pressed = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
        edge = if c.y >= monitor(c).bottom - 1 && !pressed { edge + 1 } else { 0 };
        if edge >= 4 && EDGE.load(Ordering::Relaxed) && !sys::fullscreen() {
            edge = 0;
            peek = Some(Instant::now() + Duration::from_millis(1500));
            show(true);
            continue;
        }
        let gone = bars.iter().all(|&h| on_screen(h).is_none());
        let seen = bars.iter().any(|&h| unsafe { IsWindowVisible(h) }.as_bool());
        let dock = !EDGE.load(Ordering::Relaxed);
        calm = dock && !seen;
        if seen && away(dock, over, flyout(), gone, slide.elapsed()) {
            // только что просили спрятать, это ещё не «вылезла сама»
            if dock && !gone && slide.elapsed() > Duration::from_secs(5) && said.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
                said = Some(Instant::now());
                log::note("панель Windows показалась сама рядом с доком, спрятали");
            }
            show(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_needs_real_visible_tray_and_original_mode() {
        for wanted in [0, ABS_AUTOHIDE] {
            let other = wanted ^ ABS_AUTOHIDE;
            let mut seen = 0;
            // Windows can return 0 for GETSTATE while Explorer is absent.
            // all() on zero windows is true, but that is not a restored tray.
            for _ in 0..20 {
                assert!(!restore_seen(&mut seen, 0, true, None, wanted));
                assert!(!restore_seen(&mut seen, 1, true, None, wanted));
                assert!(!restore_seen(&mut seen, 1, true, Some(other), wanted));
            }
            assert_eq!(seen, 0);
            assert!(!restore_seen(&mut seen, 2, true, Some(wanted), wanted));
            assert!(!restore_seen(&mut seen, 2, true, Some(wanted), wanted));
            assert!(!restore_seen(&mut seen, 2, false, Some(wanted), wanted));
            assert_eq!(seen, 0, "a hidden or replaced bar resets confirmation");
            assert!(!restore_seen(&mut seen, 2, true, Some(wanted), wanted));
            assert!(!restore_seen(&mut seen, 2, true, Some(wanted), wanted));
            assert!(restore_seen(&mut seen, 2, true, Some(wanted), wanted));
        }
    }

    #[test]
    fn deferred_taskbar_restore_keeps_original_marker_through_next_hide() {
        let dir = std::env::temp_dir().join(format!("ostrovok-taskbar-recovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("taskbar");
        std::fs::write(&path, ABS_AUTOHIDE.to_string()).unwrap();
        assert!(!finish_restore(&path, false), "unconfirmed restoration must retain the marker");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ABS_AUTOHIDE.to_string());
        assert_eq!(remember(&path, || panic!("do not replace original mode on next hide")), Remember::Ready);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ABS_AUTOHIDE.to_string());
        assert!(finish_restore(&path, true), "confirmed recovery may remove the marker");
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn first_hide_waits_for_real_original_mode_and_retries_only_pending_intent() {
        let dir = std::env::temp_dir().join(format!("ostrovok-taskbar-capture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("taskbar");
        let mut state = Hiding::Off;
        assert!(!state.attempt(false, || panic!("disabled state must not retry")));
        let reads = std::cell::Cell::new(0);
        assert!(!state.attempt(true, || remember(&path, || capture_mode(|| None::<u8>, || {
            reads.set(reads.get() + 1);
            0
        }))));
        assert_eq!(reads.get(), 0, "no GETSTATE without a real tray");
        assert_eq!(state, Hiding::WaitingShell);
        assert!(!path.exists());
        state.cancel(); // Hide(false) calls restore, which cancels even a waiting request
        assert!(!state.attempt(false, || panic!("canceled waiting request must not retry")));
        assert!(!state.attempt(true, || remember(&path, || capture_mode(|| None::<u8>, || 0))));
        let mut changing = [Some(1u8), Some(2u8)].into_iter();
        assert!(!state.attempt(false, || remember(&path, || capture_mode(|| changing.next().flatten(), || 0))));
        assert!(!path.exists(), "a shell change during GETSTATE is not a capture");
        assert!(!state.attempt(false, || remember(&path, || capture_mode(|| Some(2u8), || 1 << 31))));
        assert_eq!(state, Hiding::WaitingMarker, "an unknown mode is blocked, not a missing tray");
        assert!(!path.exists());
        assert!(state.attempt(false, || remember(&path, || capture_mode(|| Some(2u8), || ABS_AUTOHIDE))));
        assert_eq!(state, Hiding::On);
        assert_eq!(read_marker(&path).unwrap(), Some(ABS_AUTOHIDE));
        assert_eq!(remember(&path, || panic!("later hides keep the captured original")), Remember::Ready);
        state.cancel(); // disable or restore cancels any future Look retry
        assert!(!state.attempt(false, || panic!("restore canceled pending intent")));
        assert_eq!(read_marker(&path).unwrap(), Some(ABS_AUTOHIDE));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn corrupt_or_unreadable_taskbar_marker_is_not_a_valid_original_mode() {
        let dir = std::env::temp_dir().join(format!("ostrovok-taskbar-invalid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("taskbar");
        for bad in ["", "not a mode", "2147483648"] {
            std::fs::write(&path, bad).unwrap();
            assert!(read_marker(&path).is_err(), "never invent a default prior state");
            assert_eq!(remember(&path, || panic!("do not replace a corrupt marker")), Remember::Blocked);
            assert!(!finish_restore(&path, false));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(read_marker(&path).is_err());
        assert_eq!(remember(&path, || panic!("do not overwrite an unreadable marker")), Remember::Blocked);
        assert!(path.is_dir());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, "corrupt").unwrap();
        let mut state = Hiding::Off;
        assert!(!state.attempt(true, || remember(&path, || panic!("invalid marker must not be overwritten"))));
        assert_eq!(state, Hiding::WaitingMarker);
        std::fs::write(&path, ABS_AUTOHIDE.to_string()).unwrap(); // restored valid original from backup
        assert!(state.attempt(false, || remember(&path, || panic!("valid prior marker must be preserved"))));
        assert_eq!(state, Hiding::On);
        assert_eq!(read_marker(&path).unwrap(), Some(ABS_AUTOHIDE));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn waiting_without_tray_events_retries_only_with_a_short_budget() {
        let mut state = Hiding::Off;
        let mut retry = ShellRetry::default();
        for ready in [Hiding::Off, Hiding::On, Hiding::WaitingMarker] {
            retry.begin(ready);
            assert_eq!(retry.delay(ready), None);
            assert!(!retry.tick(ready));
        }
        assert!(!state.attempt(true, || Remember::MissingTray));
        retry.begin(state);
        // No Look events (the Windows taskbar is hidden without our Dock).
        for _ in 0..SHELL_TRIES {
            assert_eq!(retry.delay(state), Some(SHELL_WAIT));
            assert!(retry.tick(state));
            assert!(!state.attempt(false, || Remember::MissingTray));
        }
        assert_eq!(retry.delay(state), None, "expired retry budget must block for commands");
        assert!(!retry.tick(state));
        assert!(state.attempt(false, || Remember::Ready), "an existing Look can still retry after the cap");
        retry.cancel();
        assert_eq!(retry.delay(state), None);

        // A new explicit hide can wait again; a successful timer wake stops waiting.
        assert!(!state.attempt(true, || Remember::MissingTray));
        retry.begin(state);
        assert!(retry.tick(state));
        assert!(state.attempt(false, || Remember::Ready));
        retry.cancel();
        assert_eq!(retry.delay(state), None);

        assert!(!state.attempt(true, || Remember::MissingTray));
        retry.begin(state);
        assert!(!state.attempt(false, || Remember::Blocked));
        assert_eq!(retry.delay(state), None, "invalid marker is never polled");
        assert!(!retry.tick(state));
        assert!(!state.attempt(true, || Remember::MissingTray));
        retry.begin(state);
        state.cancel(); // Hide(false) / terminal restore
        assert_eq!(retry.delay(state), None);
        assert!(!retry.tick(state));
        assert!(!state.attempt(false, || panic!("a late Look must not hide after cancellation")));
    }

    #[test]
    fn paces() {
        let ms = |calm, told, game| pace(calm, told, game).as_millis();
        // курсор у края ждём часто, а спрятанную рядом с доком панель стережёт сама Windows
        assert_eq!((ms(false, true, false), ms(true, true, false), ms(true, true, true)), (80, 5000, 5000));
        // не взялась: смотрим сами, как раньше
        assert_eq!((ms(true, false, false), ms(true, false, true), ms(false, false, true)), (400, 1000, 1000));
    }

    #[test]
    fn leaving() {
        let (new, old) = (Duration::from_millis(200), Duration::from_secs(9));
        // без дока: пока на панели курсор или открыт её список, не трогаем
        assert!(!away(false, true, false, false, old) && !away(false, false, true, true, old) && away(false, false, false, false, old));
        // только что попросили уехать: даём доехать
        assert!(!away(false, false, false, false, new) && away(false, false, false, true, new) && !away(true, true, true, false, new));
        // с доком: курсор внизу её больше не держит
        assert!(away(true, true, false, false, old) && away(true, true, true, false, old));
    }
}
