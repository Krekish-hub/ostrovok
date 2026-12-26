//! Закрыть программу целиком, даже если у неё нет окон: сидит у часов или работает в фоне.
//!
//! Сначала закрываем её окна как крестиком: о несохранённом она спросит сама, и тогда больше ничего не трогаем.
//! Потом просим так же, как просит Windows, когда выключают компьютер: на это отвечают и те, кто от крестика только прячется.
//! Кто согласился, но так и не вышел, того завершаем.
use crate::{isle, start, tasks};
use serde_json::json;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// «Закрывают программу, а не компьютер».
const APP: LPARAM = LPARAM(1);

/// На этих работают чужие сценарии: по имени файла не понять, чей именно, поэтому закрываем только тот, чей значок у часов.
const HOSTS: [&str; 10] = ["python.exe", "pythonw.exe", "java.exe", "javaw.exe", "node.exe", "powershell.exe", "pwsh.exe", "cmd.exe", "autohotkey64.exe", "autohotkey32.exe"];

/// Чем кончилось.
#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    Gone,
    /// Спрашивает о чём-то или попросила подождать.
    Asks,
    /// Не хватило прав.
    Denied,
}

/// Можно ли предлагать закрыть эту программу. `path` маленькими буквами; `one`: известно, какой именно процесс.
pub fn may(path: &str, one: bool) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let own = std::env::current_exe().is_ok_and(|e| e.to_string_lossy().to_lowercase() == path);
    let name = path.rsplit('\\').next().unwrap_or("");
    !own && !path.starts_with(&format!("{root}\\")) && (one || !HOSTS.contains(&name))
}

pub fn start(name: String, all: Vec<(u32, i64)>) {
    if all.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        match quit(&all, Duration::from_secs(5)) {
            End::Gone => {}
            End::Asks => isle::tell(json!({"t": "stays", "name": name, "why": "asks"})),
            End::Denied => isle::tell(json!({"t": "stays", "name": name, "why": "admin"})),
        }
        let _ = super::BELL.get().map(|b| b.send(super::Cmd::Gone));
    });
}

fn wait(long: Duration, mut f: impl FnMut() -> bool) -> bool {
    let from = Instant::now();
    loop {
        if f() {
            return true;
        }
        if from.elapsed() > long {
            return false;
        }
        sleep(Duration::from_millis(80));
    }
}

/// Все окна верхнего уровня у этих процессов, и спрятанные тоже.
fn tops(all: &[(u32, i64)]) -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        (*(l.0 as *mut Vec<HWND>)).push(h);
        true.into()
    }
    let mut list: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize)) };
    list.retain(|h| owned(*h, all));
    list
}

fn owned(h: HWND, all: &[(u32, i64)]) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    all.iter().any(|p| p.0 == pid)
}

fn left(all: &[(u32, i64)]) -> Vec<(u32, i64)> {
    let now = tasks::processes();
    all.iter().copied().filter(|a| now.iter().any(|p| (p.pid, p.created) == *a)).collect()
}

fn quit(all: &[(u32, i64)], long: Duration) -> End {
    // номер закрытого процесса мог уже достаться другому: чужие окна не трогаем
    let all = &left(all)[..];
    let seen = || start::windows().into_iter().filter(|w| owned(w.0, all)).map(|w| w.0).collect::<Vec<_>>();
    for h in seen() {
        let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    if !wait(Duration::from_millis(2500), || seen().is_empty()) {
        return End::Asks;
    }
    let ask = |h: HWND, m: u32, w: usize| {
        let mut out = 1usize;
        let ok = unsafe { SendMessageTimeoutW(h, m, WPARAM(w), APP, SMTO_ABORTIFHUNG | SMTO_BLOCK, 3000, Some(&mut out)) }.0 != 0;
        !ok || out != 0
    };
    let list = tops(all);
    if let Some(n) = list.iter().position(|h| !ask(*h, WM_QUERYENDSESSION, 0)) {
        // остальные уже приготовились: сказать им, что всё отменилось
        list[..=n].iter().for_each(|h| { ask(*h, WM_ENDSESSION, 0); });
        return End::Asks;
    }
    list.iter().for_each(|h| { ask(*h, WM_ENDSESSION, 1); });
    let mut rest = Vec::new();
    if wait(long, || {
        rest = left(all);
        rest.is_empty()
    }) {
        return End::Gone;
    }
    if !seen().is_empty() {
        return End::Asks;
    }
    tasks::end(&rest);
    if wait(Duration::from_secs(1), || left(&rest).is_empty()) { End::Gone } else { End::Denied }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    #[test]
    fn who_may_go() {
        assert!(may("c:\\program files (x86)\\steam\\steam.exe", false));
        assert!(!may("c:\\windows\\system32\\taskmgr.exe", true) && !may(&std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase().to_string().add("\\explorer.exe"), true));
        assert!(!may("c:\\tools\\python\\pythonw.exe", false) && may("c:\\tools\\python\\pythonw.exe", true));
        assert!(!may(&std::env::current_exe().unwrap().to_string_lossy().to_lowercase(), true));
    }

    use std::ops::Add;

    /// Чужая программа: 1 выходит, когда просят, 2 соглашается и остаётся, 3 просит подождать.
    #[test]
    #[ignore = "второй процесс для проверки ниже"]
    fn stranger() {
        if std::env::var_os("OSTROVOK_QUIT").is_none() {
            return;
        }
        unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            let kind = std::env::var("OSTROVOK_QUIT").unwrap_or_default();
            match m {
                WM_CLOSE => return LRESULT(0),
                WM_QUERYENDSESSION => return LRESULT((kind != "3") as isize),
                WM_ENDSESSION if w.0 == 1 && kind == "1" => std::process::exit(0),
                _ => {}
            }
            DefWindowProcW(h, m, w, l)
        }
        unsafe {
            let module = GetModuleHandleW(None).unwrap();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: w!("QuitTest"), ..Default::default() });
            // окно спрятано: программа «сидит у часов»
            let _h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("QuitTest"), w!("проба"), WS_POPUP, -9000, 100, 100, 100, None, None, Some(module.into()), None).unwrap();
            let (mut m, from) = (MSG::default(), Instant::now());
            while from.elapsed() < Duration::from_secs(12) {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    #[ignore = "запускает второй процесс со спрятанным окном"]
    fn quits() {
        for (kind, want) in [("1", End::Gone), ("2", End::Gone), ("3", End::Asks)] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap()).args(["dock::quit::tests::stranger", "--exact", "--include-ignored"]).env("OSTROVOK_QUIT", kind).stdout(std::process::Stdio::null()).spawn().unwrap();
            let me = |c: &std::process::Child| tasks::processes().into_iter().find(|p| p.pid == c.id()).map(|p| (p.pid, p.created));
            let it = [me(&child).unwrap()];
            assert!(wait(Duration::from_secs(5), || !tops(&it).is_empty()), "окно появилось");
            let t = Instant::now();
            assert_eq!(quit(&it, Duration::from_millis(1200)), want, "{kind}");
            println!("{kind}: {want:?} за {} мс", t.elapsed().as_millis());
            assert_eq!(left(&it).is_empty(), want == End::Gone, "{kind}");
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
