//! «Пуск» Windows уступает место нашему. Клавиши не слушаем и в чужие программы не встраиваемся: Windows сама
//! рассылает событие, когда её «Пуск» показывается. Его окно на это мгновение делаем прозрачным, чтобы не мелькнуло,
//! просим Windows закрыть его (той же просьбой, что открывает) и показываем свой. Клавиатуру другим программам
//! открытый системный «Пуск» не отдаёт, поэтому сначала закрыть, потом открывать. Процесс «Пуска» не трогаем:
//! Windows запустила бы его снова.
use crate::{folders, game, sys, tasks, Msg};
use serde_json::json;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Поток, который следит, пока настройка включена.
static THREAD: AtomicU32 = AtomicU32::new(0);
static SAY: OnceLock<EventLoopProxy<Msg>> = OnceLock::new();
/// Просили именно «Пуск» Windows.
static REAL: Mutex<Option<Instant>> = Mutex::new(None);
static VEILED: AtomicIsize = AtomicIsize::new(0);

pub fn set(on: bool, p: &EventLoopProxy<Msg>) {
    let _ = SAY.set(p.clone());
    let now = THREAD.load(Relaxed);
    if on && now == 0 {
        THREAD.store(1, Relaxed); // поток ещё не назвал свой номер
        let _ = std::thread::Builder::new().name("instead".into()).spawn(|| unsafe { watch() });
    } else if !on && now > 1 {
        THREAD.store(0, Relaxed);
        let _ = unsafe { PostThreadMessageW(now, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

/// Открыть «Пуск» Windows, не подменяя его.
pub fn real() {
    *REAL.lock().unwrap() = Some(Instant::now());
    unsafe { toggle() };
}

/// Просьба «покажи „Пуск“». Открытый она закрывает.
unsafe fn toggle() {
    if let Ok(h) = FindWindowW(w!("Progman"), None) {
        let _ = PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0));
    }
}

unsafe fn core(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = GetClassNameW(h, &mut name) as usize;
    String::from_utf16_lossy(&name[..n]) == "Windows.UI.Core.CoreWindow"
}

unsafe fn menu(h: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    core(h) && tasks::path(pid).is_some_and(|p| p.ends_with("\\StartMenuExperienceHost.exe"))
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    if event == EVENT_OBJECT_CLOAKED {
        if VEILED.load(Relaxed) == h.0 as isize {
            reveal();
        }
    } else if core(h) && (!crate::HIDDEN.load(Relaxed) || game::on()) && menu(h) && !REAL.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
        folders::veil(h, true);
        VEILED.store(h.0 as isize, Relaxed);
        // Из игры на весь экран выходим, как и без островка: игра сворачивается, а «Пуск» уже наш.
        // Под видео или презентацией остаётся «Пуск» Windows: сворачивать их человек не просил
        if crate::HIDDEN.load(Relaxed) {
            if !game::tuck() {
                return reveal();
            }
            sys::AGAIN.store(true, Relaxed);
            for m in [Msg::Game(None), Msg::Reposition] {
                let _ = SAY.get().map(|p| p.send_event(m));
            }
        }
        toggle();
        let since = Instant::now();
        while core(GetForegroundWindow()) && since.elapsed() < Duration::from_millis(150) {
            std::thread::sleep(Duration::from_millis(2));
        }
        if SAY.get().is_none_or(|p| p.send_event(Msg::ToUi(json!({"t": "hotkey", "win": true}))).is_err()) {
            reveal();
        }
    }
}

unsafe fn reveal() {
    let h = VEILED.swap(0, Relaxed);
    if h != 0 {
        folders::veil(HWND(h as _), false);
    }
}

unsafe fn watch() {
    // прошлый островок оборвался, не успев вернуть окну обычный вид
    let mut h = HWND::default();
    while let Ok(next) = FindWindowExW(None, Some(h), w!("Windows.UI.Core.CoreWindow"), None) {
        h = next;
        if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize != 0 && menu(h) {
            folders::veil(h, true);
            folders::veil(h, false);
        }
    }
    let mut m = MSG::default();
    let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // заводит очередь: дальше потоку можно писать
    if THREAD.swap(GetCurrentThreadId(), Relaxed) == 0 {
        THREAD.store(0, Relaxed);
        return;
    }
    let hook = SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(moved), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    if hook.is_invalid() {
        crate::log::note("клавиша Win: Windows не даёт следить за «Пуском»");
    }
    let (mut timer, mut since) = (0, 0);
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        let now = VEILED.load(Relaxed);
        if m.message == WM_TIMER && m.wParam.0 == timer {
            // наш так и не открылся: пусть будет видно хотя бы системный
            let mut hidden = 0u32;
            let _ = DwmGetWindowAttribute(HWND(now as _), DWMWA_CLOAKED, &mut hidden as *mut _ as _, 4);
            if now != 0 && hidden == 0 && now == since {
                reveal();
            }
            let _ = KillTimer(None, timer);
            (timer, since) = (0, 0);
        }
        DispatchMessageW(&m);
        let now = VEILED.load(Relaxed);
        if now != 0 && since == 0 {
            (timer, since) = (SetTimer(None, 0, 700, None), now);
        }
    }
    let _ = UnhookWinEvent(hook);
    reveal();
}
