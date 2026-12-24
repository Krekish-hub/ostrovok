//! Что программы просят показать на своей кнопке панели задач: ход загрузки, метку с числом, «обратите внимание».
//! Просьбы приходят окну, на которое указывает метка `TaskbandHWND` у `Shell_TrayWnd` (наше такое окно в tray.rs).
//! Запоминаем и передаём дальше Проводнику: выключили док, и на его кнопках всё на месте.
//! Сюда же Windows сообщает о новых, закрытых и сменившихся окнах: доку не нужно всё время их пересматривать.
use crate::{bar, dock, tray};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

/// По этой метке программы находят, куда сообщать ход загрузки.
pub const BAND: PCWSTR = w!("TaskbandHWND");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// Сколько ещё ждать, неизвестно.
    Busy,
    Going,
    Stuck,
    Paused,
}

/// Что показать на значке программы.
#[derive(Clone, Default, PartialEq)]
pub struct Sign {
    pub load: Option<(Phase, u16)>,
    pub badge: Option<bar::Pic>,
    /// Зовёт: Windows просит мигать кнопкой.
    pub call: bool,
}

/// По окнам. Живёт дольше дока: его пересоздают, а программы повторять не станут.
static ALL: Mutex<Option<HashMap<isize, Sign>>> = Mutex::new(None);

thread_local! {
    static REAL: Cell<isize> = const { Cell::new(0) };
    static HOOK: Cell<u32> = const { Cell::new(0) };
}

/// Всё, что программы успели прислать.
pub fn all() -> Vec<(isize, Sign)> {
    ALL.lock().unwrap().iter().flatten().map(|(h, s)| (*h, s.clone())).collect()
}

fn change(h: isize, f: impl FnOnce(&mut Sign)) {
    let mut all = ALL.lock().unwrap();
    let map = all.get_or_insert_default();
    let was = map.get(&h).cloned().unwrap_or_default();
    let mut now = was.clone();
    f(&mut now);
    if now == was {
        return;
    }
    if now == Sign::default() { map.remove(&h) } else { map.insert(h, now.clone()) };
    // закрытые окна сами о себе не напомнят
    map.retain(|h, _| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
    drop(all);
    if now.load != was.load {
        crate::events::sign(h, now.load);
    }
    bar::sign(h, now);
}

/// Ход загрузки в тысячных. `state`: что говорит программа о нём самом, `None`: прислала только число.
fn progress(was: Option<(Phase, u16)>, state: Option<isize>, value: Option<isize>) -> Option<(Phase, u16)> {
    let part = |v: isize| (v.clamp(0, 65534) * 1000 / 65534) as u16;
    match (state, value) {
        (Some(s), _) => {
            let phase = match s & 15 {
                0 => return None,
                s if s & 1 != 0 => Phase::Busy,
                s if s & 4 != 0 => Phase::Stuck,
                s if s & 8 != 0 => Phase::Paused,
                _ => Phase::Going,
            };
            Some((phase, was.map_or(0, |w| w.1)))
        }
        // число без состояния само включает обычную полосу
        (None, Some(v)) => Some((was.map(|w| w.0).filter(|p| *p != Phase::Busy).unwrap_or(Phase::Going), part(v))),
        _ => was,
    }
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    if m != 0 && m == HOOK.get() {
        match w.0 as u32 & 0xFFFF {
            // открылось, закрылось, вышло вперёд, сменило название, сменили раскладку
            1 | 2 | 8 | 16 => dock::stir(),
            4 | 0x8004 => {
                change(l.0, |s| s.call = false);
                dock::stir();
            }
            6 => dock::stir(),
            0x8006 if GetForegroundWindow().0 as isize != l.0 => change(l.0, |s| s.call = true),
            _ => {}
        }
        return LRESULT(0);
    }
    const FIRST: u32 = WM_USER;
    if !(FIRST..WM_APP).contains(&m) {
        return DefSubclassProc(h, m, w, l);
    }
    match m - FIRST {
        64 => change(w.0 as isize, |s| s.load = progress(s.load, None, Some(l.0))),
        65 => change(w.0 as isize, |s| s.load = progress(s.load, Some(l.0), None)),
        79 => {
            // значок живёт, пока программа ждёт ответа: картинку снимаем сразу
            let pic = if l.0 == 0 { None } else { tray::image(HICON(l.0 as _)) };
            change(w.0 as isize, |s| s.badge = pic);
        }
        _ => {}
    }
    let mut out = 0usize;
    let to = REAL.get();
    if to != 0 {
        SendMessageTimeoutW(HWND(to as _), m, w, l, SMTO_ABORTIFHUNG, 3000, Some(&mut out));
    }
    LRESULT(out as isize)
}

/// Невидимое окно в потоке значков у часов; закрывается вместе с их окном `host`.
pub unsafe fn make(host: HWND) -> Option<HWND> {
    let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), None, WS_POPUP, 0, 0, 0, 0, Some(host), None, None, None).ok()?;
    let _ = SetWindowSubclass(h, Some(heard), 1, 0);
    HOOK.set(RegisterWindowMessageW(w!("SHELLHOOK")));
    let _ = RegisterShellHookWindow(h);
    // программы с меньшими правами тоже должны достучаться
    for m in 50..=90 {
        let _ = ChangeWindowMessageFilterEx(h, WM_USER + m, MSGFLT_ALLOW, None);
    }
    Some(h)
}

/// Окно Проводника сменилось: настоящее место для просьб теперь `real`. Программы присылают их заново по этому сообщению.
pub unsafe fn aim(host: HWND, band: HWND, real: HWND) {
    REAL.set(real.0 as isize);
    let _ = SetPropW(host, BAND, Some(HANDLE(band.0)));
    let made = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
    for (h, _) in crate::start::windows() {
        let _ = SendNotifyMessageW(h, made, WPARAM(0), LPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading() {
        let p = progress(None, Some(2), None);
        assert_eq!(p, Some((Phase::Going, 0)));
        assert_eq!(progress(p, None, Some(32767)), Some((Phase::Going, 500)));
        assert_eq!(progress(None, None, Some(65534)), Some((Phase::Going, 1000))); // без состояния
        assert_eq!(progress(Some((Phase::Going, 430)), Some(8), None), Some((Phase::Paused, 430)));
        assert_eq!(progress(Some((Phase::Paused, 430)), None, Some(29491)), Some((Phase::Paused, 450)));
        assert_eq!(progress(Some((Phase::Busy, 0)), None, Some(6554)), Some((Phase::Going, 100)));
        assert_eq!(progress(Some((Phase::Stuck, 430)), Some(0), None), None);
    }
}
