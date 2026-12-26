//! Наш проводник вместо Проводника Windows. Записи только для этого пользователя (HKCU\Software\Classes),
//! права администратора не нужны. Папки, которых мы не умеем (Корзина, телефон, Панель управления), остаются за Windows.
//! Здесь же меню Windows с пунктами чужих программ: оно живёт в отдельном процессе, чтобы их сбой не закрыл островок.
use crate::{parts, pose, shelf, sys, tasks, view};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{s, w, Interface, Result, HSTRING, PCWSTR, PSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------- записи ----------

const CLASSES: &str = "Software\\Classes\\";
/// Папка и диск. У Windows для них записи нет, они идут как «любая папка вообще»; наша запись ближе и потому главнее.
const KINDS: [&str; 2] = ["Directory", "Drive"];
/// Архивы, которые Windows открывает как папки: zip и, в новых Windows, остальные.
/// Открывает их только тот, у кого для архивов не выбрана своя программа.
const PACKS: [&str; 2] = ["CompressedFolder", "ArchiveFolder"];
/// Win + E и «Этот компьютер».
const NEW_WINDOW: &str = "CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow\\command";
const COMPUTER: &str = "CLSID\\{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
const BEFORE: &str = "OstrovokBefore";

fn read(path: &str, name: &str) -> Option<String> {
    let mut b = [0u16; 2048];
    let mut n = size_of_val(&b) as u32;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{CLASSES}{path}")), &HSTRING::from(name), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, None, Some(b.as_mut_ptr() as _), Some(&mut n)) };
    ok.is_ok().then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
}

fn write(path: &str, name: &str, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{CLASSES}{path}")), &HSTRING::from(name), REG_SZ.0, Some(wide.as_ptr() as _), wide.len() as u32 * 2) }.is_ok()
}

fn remove(path: &str, name: &str) {
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{CLASSES}{path}")), &HSTRING::from(name)) };
}

/// Убирает раздел и пустые разделы над ним, но не дальше самих классов. Чужое остаётся.
fn prune(path: &str) {
    let mut p = path;
    loop {
        let mut key = HKEY::default();
        let (mut keys, mut values) = (1, 1);
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(format!("{CLASSES}{p}")), None, KEY_READ, &mut key).is_ok() {
                let _ = RegQueryInfoKeyW(key, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None);
                let _ = RegCloseKey(key);
                if keys + values > 0 || RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(format!("{CLASSES}{p}"))).is_err() {
                    return;
                }
            }
        }
        match p.rsplit_once('\\') {
            Some((up, _)) => p = up,
            None => return,
        }
    }
}

fn ours(command: &str) -> bool {
    command.to_lowercase().contains("ostrovok") && command.contains("--open")
}

/// Команда, которой сейчас открываются папки, если она наша.
fn current() -> Option<String> {
    read("Directory\\shell\\open\\command", "").filter(|c| ours(c))
}

pub fn replaced() -> bool {
    current().is_some()
}

/// Ставит значение, запомнив прежнее чужое.
fn put(path: &str, text: &str) -> bool {
    if let Some(old) = read(path, "").filter(|t| !t.is_empty() && t != text && !ours(t)) {
        write(path, BEFORE, &old);
    }
    write(path, "", text)
}

fn take(path: &str) {
    match read(path, BEFORE) {
        Some(old) => {
            write(path, "", &old);
            remove(path, BEFORE);
        }
        None => remove(path, ""),
    }
}

pub fn replace(on: bool) -> bool {
    let done = if on { install() } else { uninstall() };
    // дождаться, пока Проводник услышит: свои копии этих записей он иначе не обновит
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST | SHCNF_FLUSH, None, None) };
    ON.store(replaced(), Ordering::Relaxed);
    tell(4);
    done
}

fn install() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.display();
    KINDS.iter().chain([&COMPUTER]).all(|k| {
        let home = if *k == COMPUTER { "" } else { " \"%1\"" };
        let call = format!("\"{exe}\" --open{home}");
        put(&format!("{k}\\shell\\open\\command"), &call) && put(&format!("{k}\\shell\\explore\\command"), &call) && put(&format!("{k}\\shell"), "open")
    }) && put(NEW_WINDOW, &format!("\"{exe}\" --open"))
        // пустое значение перекрывает обработчик Windows, иначе команда не действует
        && write(NEW_WINDOW, "DelegateExecute", "")
        && PACKS.iter().map(|k| format!("{k}\\shell\\open\\command")).all(|k| put(&k, &format!("\"{exe}\" --open \"%1\"")) && write(&k, "DelegateExecute", ""))
}

fn uninstall() -> bool {
    for k in KINDS.iter().chain([&COMPUTER]) {
        let (shell, command, explore) = (format!("{k}\\shell"), format!("{k}\\shell\\open\\command"), format!("{k}\\shell\\explore\\command"));
        if read(&explore, "").is_some_and(|c| ours(&c)) {
            take(&explore);
        }
        prune(&explore);
        // поверх нас мог встать кто-то другой: его записи не трогаем
        if read(&command, "").is_some_and(|c| ours(&c)) {
            take(&command);
            if read(&shell, "").as_deref() == Some("open") {
                take(&shell);
            }
        }
        prune(&command);
    }
    for k in PACKS.iter().map(|k| format!("{k}\\shell\\open\\command")).chain([NEW_WINDOW.to_string()]) {
        if read(&k, "").is_some_and(|c| ours(&c)) {
            take(&k);
            remove(&k, "DelegateExecute");
        }
        prune(&k);
    }
    !replaced()
}

/// Островок переехал (обновление, другая папка): поправить путь в записях.
pub fn refresh() {
    let (Some(now), Ok(exe)) = (current(), std::env::current_exe()) else { return };
    // записи прежней версии: об архивах она ещё не знала
    let short = read(&format!("{}\\shell\\open\\command", PACKS[0]), "").is_none();
    if short || !now.to_lowercase().contains(&exe.to_string_lossy().to_lowercase()) {
        replace(true);
    }
}

// ---------- папку открыли в Windows ----------

const CLASS: PCWSTR = w!("OstrovokFolders");


/// Путь из командной строки. У корня диска последняя черта съедает кавычку: `"C:\"` приходит как `C:"`.
fn clean(arg: &str) -> String {
    let p = arg.trim().trim_matches('"').replace('/', "\\");
    match p.trim_end_matches('\\') {
        d if d.len() == 2 && d.ends_with(':') => format!("{d}\\"),
        d if d.starts_with("\\\\") || d.len() > 2 => d.to_string(),
        _ => p,
    }
}

/// `--open`: просим островок показать папку. Островок закрыт или занят: открывает Проводник Windows,
/// без папок человек остаться не должен.
pub fn open(arg: Option<&str>) {
    let path = clean(arg.unwrap_or(""));
    let called = path.clone();
    // «Показать в папке»: Windows ждёт окно с этой папкой и говорит ему, что выделить
    let answer = move || unsafe {
        let _ = OleInitialize(None);
        if let Some(list) = pose::pose(&called).filter(|_| !called.is_empty()) {
            view::ask(2, &list.join("\n"));
        }
    };
    // папку открывают внутри окна самого Проводника: пусть откроет у себя
    let there = path.clone();
    if !path.is_empty() && std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        inside(&there).is_some()
    }).join().unwrap_or(false) {
        return;
    }
    if view::ask(1, &path) {
        return answer();
    }
    // окна ещё нет: им станет этот процесс
    if view::run(&path, |_| drop(std::thread::spawn(answer))).is_err() {
        original(&path);
    }
}

/// Наш проводник из островка и дока: в своём процессе, чтобы закрытое окно не стоило ничего.
pub fn show(path: &str, picked: &[String]) {
    // наш проводник убрали: показывает Windows
    if !parts::on(parts::Part::Files) {
        return match picked {
            [] => original(path),
            // выделить она умеет только один файл
            [one, ..] => {
                spare();
                let _ = Command::new(sys::windows() + "\\explorer.exe").raw_arg(format!("/select,\"{one}\"")).spawn();
            }
        };
    }
    if view::ask(1, path) {
        if !picked.is_empty() {
            view::ask(2, &picked.join("\n"));
        }
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    // длиннее 32 тысяч знаков строка запуска быть не может
    let mut room = 30_000;
    let _ = Command::new(exe).arg("--files").arg(path).args(picked.iter().take_while(|p| {
        room -= p.encode_utf16().count() as i32 + 3;
        room > 0
    })).spawn();
}

/// Сообщение островку. Ответ 0: он закрыт или занят. `wait`: сколько мс ждать ответа.
unsafe fn send(to: HWND, kind: usize, text: &str, wait: u32) -> usize {
    let text: Vec<u16> = text.encode_utf16().collect();
    let data = COPYDATASTRUCT { dwData: kind, cbData: text.len() as u32 * 2, lpData: text.as_ptr() as _ };
    let mut said = 0;
    SendMessageTimeoutW(to, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as _), SMTO_ABORTIFHUNG, wait, Some(&mut said));
    said
}

/// Впереди окно Проводника Windows: переходим в нём.
fn inside(path: &str) -> Option<()> {
    unsafe {
        let front = GetForegroundWindow();
        let mut name = [0u16; 32];
        let n = GetClassNameW(front, &mut name) as usize;
        if String::from_utf16_lossy(&name[..n]) != "CabinetWClass" {
            return None;
        }
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        // у окна может быть несколько вкладок с одним номером окна: видна та, чья страница не спрятана
        (0..all.Count().ok()?).filter_map(|i| all.Item(&VARIANT::from(i)).ok()?.cast::<IWebBrowser2>().ok()).find_map(|b| {
            if b.HWND().ok()?.0 != front.0 as isize {
                return None;
            }
            let site: IServiceProvider = b.cast().ok()?;
            let view: IShellBrowser = site.QueryService(&SID_STopLevelBrowser).ok()?;
            let shown = IsWindowVisible(view.QueryActiveShellView().ok()?.GetWindow().ok()?).as_bool();
            shown.then(|| b.Navigate2(&VARIANT::from(path), None, None, None, None).ok())?
        })
    }
}

/// Окна самого Проводника на экране, кроме этого.
fn others(than: HWND) -> bool {
    let mut h = HWND::default();
    while let Ok(next) = unsafe { FindWindowExW(None, Some(h), w!("CabinetWClass"), None) } {
        if next != than && unsafe { IsWindowVisible(next) }.as_bool() {
            return true;
        }
        h = next;
    }
    false
}

/// Что показывает окно Проводника: путь (пусто для «Главной» и «Этого компьютера») и выделенное.
/// Err: папка не наша (Корзина, Панель управления). None: окно ещё не готово.
unsafe fn shows(all: &IShellWindows, h: HWND) -> Option<std::result::Result<(String, Vec<String>), ()>> {
    let b = (0..all.Count().ok()?).filter_map(|i| all.Item(&VARIANT::from(i)).ok()?.cast::<IWebBrowser2>().ok()).find(|b| b.HWND().is_ok_and(|w| w.0 == h.0 as isize))?;
    let view: IFolderView = b.cast::<IServiceProvider>().ok()?.QueryService::<IShellBrowser>(&SID_STopLevelBrowser).ok()?.QueryActiveShellView().ok()?.cast().ok()?;
    let place: IPersistFolder2 = view.GetFolder().ok()?;
    let id = place.GetCurFolder().ok()?;
    let name = |id, how| {
        let t = SHGetNameFromIDList(id, how).ok()?;
        let s = t.to_string().ok();
        CoTaskMemFree(Some(t.0 as _));
        s
    };
    let (path, own) = (name(id, SIGDN_FILESYSPATH), name(id, SIGDN_DESKTOPABSOLUTEPARSING).unwrap_or_default().to_lowercase());
    ILFree(Some(id));
    // «Главная», быстрый доступ, «Этот компьютер»
    const HOMES: [&str; 3] = ["::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}", "::{679f85cb-0220-4080-b29b-5540cc05aab6}", "::{20d04fe0-3aea-1069-a2d8-08002b30309d}"];
    let Some(path) = path.filter(|p| Path::new(p).is_dir() || crate::files::archive(p).is_some()).or(HOMES.contains(&own.as_str()).then(String::new)) else { return Some(Err(())) };
    let picked = view.Items::<IShellItemArray>(SVGIO_SELECTION).ok().map(|a| {
        (0..a.GetCount().unwrap_or(0)).filter_map(|i| {
            let t = a.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = t.to_string().ok();
            CoTaskMemFree(Some(t.0 as _));
            s
        }).collect()
    });
    Some(Ok((path, picked.unwrap_or_default())))
}

/// Новое окно Проводника, пока папки открываем мы: `explorer.exe путь`, `/select`, Win + E. Записи в реестре
/// на них не действуют, поэтому прячем окно, узнаём, что в нём, и открываем то же у себя.
unsafe fn swap(all: &IShellWindows, h: HWND) {
    let began = Instant::now();
    let mut told: Option<(Instant, String)> = None;
    while began.elapsed() < Duration::from_millis(2500) && IsWindow(Some(h)).as_bool() {
        match shows(all, h) {
            Some(Err(())) => break,
            Some(Ok((path, picked))) => {
                let first = told.as_ref().is_none_or(|t| t.1 != path);
                if first {
                    // папку открываем сразу, не дожидаясь выделения
                    show(&path, &picked);
                    told = Some((Instant::now(), path));
                }
                let since = told.as_ref().map(|t| t.0.elapsed()).unwrap_or_default();
                if !first && !picked.is_empty() {
                    // выделение появляется чуть позже самой папки, а наше окно может ещё только открываться
                    while !view::ask(2, &picked.join("\n")) && began.elapsed() < Duration::from_millis(2500) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                if !picked.is_empty() || told.as_ref().is_some_and(|t| t.1.is_empty()) || since > Duration::from_millis(250) {
                    break;
                }
            }
            None => {}
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if told.is_some() {
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        return;
    }
    veil(h, false);
    let _ = ShowWindow(h, SW_SHOW);
    let _ = SetForegroundWindow(h);
}

/// Открываются ли папки у нас и когда последний раз просили именно Проводник Windows.
static ON: AtomicBool = AtomicBool::new(false);
static REAL: Mutex<Option<Instant>> = Mutex::new(None);
const CAUGHT: u32 = WM_APP + 1;

/// Окна, которые мы сделали прозрачными. Оставлять их такими нельзя: человек не увидел бы своё окно.
static VEILS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Островок закрывается или папки снова за Windows: вернуть окнам Проводника обычный вид.
pub fn unveil() {
    let all = VEILS.lock().unwrap().clone();
    all.into_iter().for_each(|h| unsafe { veil(HWND(h as _), false) });
}

/// Окна Проводника, которые мы уже видели, и когда. Прячем только новое: к прежнему человек просто вернулся.
/// Windows держит ещё одно окно скрытым про запас: пока его не показали, оно не считается.
static KNOWN: Mutex<Vec<(isize, Instant)>> = Mutex::new(Vec::new());

unsafe extern "system" fn appeared(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || !cabinet(h) {
        return;
    }
    if event != EVENT_OBJECT_CREATE {
        return spotted(h);
    }
    // окно только создано, на экране его ещё нет: делаем прозрачным, чтобы оно не мелькнуло, пока мы узнаём, что в нём
    if wanted(h) {
        veil(h, true);
    }
}

unsafe fn cabinet(h: HWND) -> bool {
    // зовётся на каждое новое окно в системе, поэтому без лишней работы
    let mut name = [0u16; 16];
    GetClassNameW(h, &mut name) == 13 && name[..13].iter().zip(b"CabinetWClass").all(|(a, b)| *a == *b as u16)
}

/// Это окно должно стать нашим. Рядом уже есть окно Проводника: человек работает в нём, не мешаем.
unsafe fn wanted(h: HWND) -> bool {
    let asked = REAL.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(8));
    ON.load(Ordering::Relaxed) && !asked && !others(h)
}

/// Прозрачность чужого окна. Прятать его нельзя, пока Проводник не закончил: он просто покажет его снова.
pub unsafe fn veil(h: HWND, on: bool) {
    let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
    let layer = WS_EX_LAYERED.0 as isize;
    let mut veils = VEILS.lock().unwrap();
    let ours = veils.contains(&(h.0 as isize));
    veils.retain(|w| *w != h.0 as isize);
    if on {
        veils.push(h.0 as isize);
        SetWindowLongPtrW(h, GWL_EXSTYLE, style | layer);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
    } else if ours {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, style & !layer);
    }
}

/// Новое окно. О каждом узнаём дважды, второй раз отсеет `KNOWN`.
unsafe fn spotted(h: HWND) {
    if !cabinet(h) {
        return;
    }
    let mut known = KNOWN.lock().unwrap();
    // скрытое помним недолго: это мы сами его только что спрятали, а закрытое Windows может показать снова
    known.retain(|(w, at)| IsWindowVisible(HWND(*w as _)).as_bool() || at.elapsed() < Duration::from_secs(4) && IsWindow(Some(HWND(*w as _))).as_bool());
    if known.iter().any(|k| k.0 == h.0 as isize) {
        return;
    }
    known.push((h.0 as isize, Instant::now()));
    if wanted(h) {
        let _ = ShowWindow(h, SW_HIDE);
        let _ = PostThreadMessageW(GetCurrentThreadId(), CAUGHT, WPARAM(h.0 as usize), LPARAM(0));
    } else {
        veil(h, false);
    }
}

/// Скрытые окна про запас. По Win + E Windows показывает такое сразу, не спрашивая, чем открывать папки, и оно
/// мелькало перед нашим. Без запаса она смотрит в записи и сразу зовёт нас. Недавно созданное не трогаем: на
/// медленном компьютере обычное окно тоже какое-то время скрыто.
unsafe fn spares(hidden: &mut Vec<(isize, Instant)>, age: Duration) {
    let (mut now, mut h) = (Vec::new(), HWND::default());
    while let Ok(next) = FindWindowExW(None, Some(h), w!("CabinetWClass"), None) {
        h = next;
        let id = h.0 as isize;
        if IsWindowVisible(h).as_bool() {
            // показалось, а нам о нём не сказали: пусть его видно
            veil(h, false);
            continue;
        }
        let since = hidden.iter().find(|w| w.0 == id).map_or_else(Instant::now, |w| w.1);
        if since.elapsed() >= age {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        now.push((id, since));
    }
    VEILS.lock().unwrap().retain(|w| IsWindow(Some(HWND(*w as _))).as_bool());
    *hidden = now;
}

/// Ждёт новых окон Проводника. Клавиши при этом никто не слушает.
pub fn eye() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        loop {
            while !ON.load(Ordering::Relaxed) {
                if !parts::on(parts::Part::Files) {
                    return CoUninitialize();
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
            let mut old = HWND::default();
            while let Ok(next) = FindWindowExW(None, Some(old), w!("CabinetWClass"), None) {
                if IsWindowVisible(next).as_bool() {
                    KNOWN.lock().unwrap().push((next.0 as isize, Instant::now()));
                }
                old = next;
            }
            // окно выходит вперёд: событие редкое, и приходит оно из любого процесса Проводника, а их бывает несколько
            let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(appeared), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let born = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_CREATE, None, Some(appeared), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            // «вышло вперёд» приходит до трети секунды позже, чем окно показалось
            let shown = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(appeared), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            if [hook, born, shown].iter().any(|h| h.is_invalid()) {
                crate::log::note("проводник: Windows не даёт следить за окнами");
            }
            let mut hidden = Vec::new();
            spares(&mut hidden, Duration::ZERO);
            // а если впереди осталась другая программа, о новом окне скажет сама оболочка
            let ear = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None).unwrap_or_default();
            let shell = RegisterWindowMessageW(w!("SHELLHOOK"));
            let _ = RegisterShellHookWindow(ear);
            let timer = SetTimer(None, 0, 3000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == shell && m.wParam.0 as u32 == HSHELL_WINDOWCREATED {
                    spotted(HWND(m.lParam.0 as _));
                }
                if m.message == CAUGHT {
                    // список окон спрашиваем каждый раз заново: Проводник могли перезапустить
                    match CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) {
                        Ok(all) => swap(&all, HWND(m.wParam.0 as _)),
                        Err(_) => drop(ShowWindow(HWND(m.wParam.0 as _), SW_SHOW)),
                    }
                }
                if m.message == WM_TIMER {
                    if !ON.load(Ordering::Relaxed) {
                        break;
                    }
                    spares(&mut hidden, Duration::from_secs(8));
                }
                DispatchMessageW(&m);
            }
            unveil();
            let _ = UnhookWinEvent(born);
            let _ = UnhookWinEvent(shown);
            let _ = DeregisterShellHookWindow(ear);
            let _ = DestroyWindow(ear);
            let _ = KillTimer(None, timer);
            let _ = UnhookWinEvent(hook);
        }
    }
}

/// Папку просят показать именно в Проводнике Windows: следующее его окно не трогаем.
pub fn spare() {
    *REAL.lock().unwrap() = Some(Instant::now());
    tell(3);
}

/// Следит за окнами островок, а просят из проводника, то есть из другого процесса.
fn tell(kind: usize) {
    unsafe {
        if let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, None) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != std::process::id() {
                send(h, kind, "", 4000);
            }
        }
    }
}

/// Настоящий Проводник. Своей программой он открывает папку сам, на наши записи не глядя.
pub fn original(path: &str) {
    spare();
    let mut c = Command::new(sys::windows() + "\\explorer.exe");
    if !path.is_empty() {
        c.raw_arg(format!("\"{path}\""));
    }
    let _ = c.spawn();
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m != WM_COPYDATA || l.0 == 0 {
        return DefWindowProcW(h, m, w, l);
    }
    let d = &*(l.0 as *const COPYDATASTRUCT);
    match d.dwData {
        3 => *REAL.lock().unwrap() = Some(Instant::now()),
        4 => ON.store(replaced() && !view::window::quiet(), Ordering::Relaxed),
        5 => {
            crate::bar::tell(serde_json::json!({"t": "stack", "path": sys::letter(d)}));
        }
        6 => crate::events::told(&sys::letter(d)),
        7 => crate::isle::tell(serde_json::json!({"t": "style", "open": sys::letter(d)})),
        8 => crate::isle::tell(serde_json::json!({"t": "own", "pick": sys::letter(d)})),
        _ => return LRESULT(0),
    }
    LRESULT(1)
}

/// Док на экране: в него можно поставить папку.
pub fn docked() -> bool {
    unsafe { FindWindowW(w!("OstrovokBar"), None) }.is_ok()
}

/// Просьба из окна проводника: поставить папку в док.
pub fn dock(path: &str) {
    unsafe {
        if let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, None) {
            send(h, 5, path, 4000);
        }
    }
}

/// Файл с видом открыли двойным щелчком: пусть его наденет работающий островок. `false`: его нет.
pub fn style(path: &str) -> bool {
    own(7, path, 4000)
}

/// Просьба из окна проводника: поставить картинку или видео обоями.
pub fn wall(path: &str) {
    own(8, path, 4000);
}

/// Ход копирования из окна проводника, см. `events::Work`, или слово сценария, см. `events::word`. `false`: островок закрыт.
pub fn report(text: &str) -> bool {
    own(6, text, 300)
}

/// Сообщение своему островку: рядом может работать другая копия программы, проверочная. `true`: он ответил.
fn own(kind: usize, text: &str, wait: u32) -> bool {
    let own = tasks::path(std::process::id());
    let (mut h, mut said) = (HWND::default(), false);
    unsafe {
        while let Ok(next) = FindWindowExW(Some(HWND_MESSAGE), Some(h), CLASS, None) {
            h = next;
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if tasks::path(pid) == own {
                said |= send(h, kind, text, wait) == 1;
            }
        }
    }
    said
}

/// Ждёт вестей из окна проводника.
pub fn watch() {
    // проверочная копия записей не трогает: иначе папки человека открывались бы ею, а не его островком
    let own = !cfg!(debug_assertions) || std::env::var_os("OSTROVOK_SIDE").is_none();
    if own && !view::window::quiet() {
        refresh();
        ON.store(replaced(), Ordering::Relaxed);
    }
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
        if CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None).is_err() {
            return;
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

// ---------- меню Windows ----------

/// Показать меню Windows у курсора: для файлов или, если их нет, для пустого места папки.
pub fn menu(paths: &[String], dir: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(mut child) = Command::new(exe).arg("--menu").stdin(Stdio::piped()).spawn() else { return };
    unsafe {
        let _ = AllowSetForegroundWindow(child.id());
    }
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(json!({"paths": paths, "dir": dir}).to_string().as_bytes());
    }
}

static MENU: Mutex<Option<isize>> = Mutex::new(None);

/// Вложенные меню («Отправить», «Создать») чужие программы наполняют и рисуют сами.
unsafe extern "system" fn menu_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR | WM_MENUSELECT) {
        let raw = MENU.lock().unwrap().unwrap_or(0) as *mut std::ffi::c_void;
        if let Some(c) = IContextMenu::from_raw_borrowed(&raw) {
            let mut r = LRESULT(0);
            if let Ok(c) = c.cast::<IContextMenu3>() {
                if c.HandleMenuMsg2(m, w, l, Some(&mut r)).is_ok() {
                    return r;
                }
            } else if let Ok(c) = c.cast::<IContextMenu2>() {
                if c.HandleMenuMsg(m, w, l).is_ok() {
                    return LRESULT(0);
                }
            }
        }
    }
    DefWindowProcW(h, m, w, l)
}

/// `--menu`: сам показ, в отдельном процессе.
pub fn show_menu() -> Result<()> {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        dark();
        let module = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(menu_proc), hInstance: module.into(), lpszClassName: w!("OstrovokMenu"), ..Default::default() });
        let mut at = POINT::default();
        GetCursorPos(&mut at)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("OstrovokMenu"), None, WS_POPUP, at.x, at.y, 1, 1, None, None, Some(module.into()), None)?;
        // пока жива хоть одна работа чужой программы (окно свойств, архивация), процесс закрывать нельзя
        let mut busy = 0;
        let mut alive = None;
        SHCreateThreadRef(&mut busy, &mut alive)?;
        SHSetInstanceExplorer(alive.as_ref());
        let paths = shelf::paths(&v);
        let c: IContextMenu = if paths.is_empty() {
            let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(v["dir"].as_str().unwrap_or("")), None)?;
            i.BindToHandler::<_, IShellFolder>(None, &BHID_SFObject)?.CreateViewObject(h)?
        } else {
            shelf::items(&paths)?.BindToHandler(None, &BHID_SFUIObject)?
        };
        let menu = CreatePopupMenu()?;
        let more = if windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(16) < 0 { CMF_EXTENDEDVERBS } else { 0 };
        c.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE | more).ok()?;
        *MENU.lock().unwrap() = Some(c.as_raw() as isize);
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let n = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, h, None).0;
        *MENU.lock().unwrap() = None;
        if n > 0 {
            let dir = HSTRING::from(v["dir"].as_str().unwrap_or(""));
            let i = CMINVOKECOMMANDINFOEX {
                cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                hwnd: h,
                lpVerb: windows::core::PCSTR(PSTR((n - 1) as usize as *mut u8).0),
                lpVerbW: PCWSTR((n - 1) as usize as *const u16),
                lpDirectoryW: PCWSTR(dir.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: at,
                ..Default::default()
            };
            let _ = c.InvokeCommand(&i as *const _ as _);
        }
        let _ = ShowWindow(h, SW_HIDE);
        let mut quiet = Instant::now();
        let mut m = MSG::default();
        while n > 0 && quiet.elapsed() < Duration::from_secs(2) {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if std::ptr::read_volatile(&busy) > 1 || visible() {
                quiet = Instant::now();
            }
            MsgWaitForMultipleObjectsEx(None, 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        let _ = DestroyMenu(menu);
    }
    Ok(())
}

/// Есть ли у процесса окна на экране: свойства, вопросы, ход архивации.
fn visible() -> bool {
    unsafe extern "system" fn look(h: HWND, l: LPARAM) -> windows::core::BOOL {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() && IsWindowVisible(h).as_bool() {
            *(l.0 as *mut bool) = true;
        }
        true.into()
    }
    let mut any = false;
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&mut any as *mut _ as _)) };
    any
}

/// Тёмное меню под цвет нашего окна. Открытого способа у Windows нет; не вышло, останется светлым.
unsafe fn dark() {
    let own = |name| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32);
    let Ok(lib) = own(w!("uxtheme.dll")) else { return };
    let by = |n: usize| GetProcAddress(lib, windows::core::PCSTR(n as *const u8));
    // SetPreferredAppMode(ForceDark), FlushMenuThemes; есть с Windows 10 1903
    if GetProcAddress(own(w!("ntdll.dll")).unwrap_or_default(), s!("RtlGetVersion")).is_some() && build() >= 18362 {
        if let (Some(mode), Some(flush)) = (by(135), by(136)) {
            let mode: extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
            let flush: extern "system" fn() = std::mem::transmute(flush);
            mode(2);
            flush();
        }
    }
}

fn build() -> u32 {
    let mut b = [0u16; 16];
    let mut n = size_of_val(&b) as u32;
    let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) };
    if ok.is_ok() { String::from_utf16_lossy(&b).trim_matches('\0').parse().unwrap_or(0) } else { 0 }
}

// ---------- мелочи, которых ждут от проводника ----------

/// Терминал в этой папке: новый, если он есть, иначе PowerShell.
pub fn terminal(dir: &str) {
    const NEW_CONSOLE: u32 = 0x10;
    if Command::new("wt.exe").args(["-d", dir]).spawn().is_err() {
        let _ = Command::new(sys::windows() + "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe").arg("-NoLogo").current_dir(dir).creation_flags(NEW_CONSOLE).spawn();
    }
}

/// Сколько весит папка: байты и число файлов. `say` отвечает, продолжать ли.
pub fn weigh(dir: &Path, say: &dyn Fn(u64, u64, bool) -> bool) {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let (mut size, mut n, mut told, mut left) = (0, 0, Instant::now(), vec![dir.to_path_buf()]);
    while let Some(d) = left.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = f.metadata() else { continue };
            // ссылка ведёт в другое место, и её содержимое здесь места не занимает
            if m.is_dir() {
                if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                    left.push(f.path());
                }
            } else {
                size += m.len();
                n += 1;
            }
        }
        if told.elapsed() > Duration::from_millis(250) {
            told = Instant::now();
            if !say(size, n, false) {
                return;
            }
        }
    }
    say(size, n, true);
}

/// Особое задание из командной строки.
pub fn job(word: &str, next: &str) -> Option<bool> {
    Some(match word {
        "--open" => {
            open(Some(next));
            true
        }
        // проводник в своём процессе; окно уже есть, тогда показываем папку в нём
        "--files" => {
            let (path, picked) = (clean(next), std::env::args().skip(3).collect::<Vec<_>>());
            let pick = move || picked.is_empty() || view::ask(2, &picked.join("\n"));
            if view::ask(1, &path) { pick() } else { view::run(&path, |_| drop(std::thread::spawn(pick))).is_ok() }
        }
        "--menu" => show_menu().is_ok(),
        "--folders" => replace(next == "on"),
        // проверка без самого островка: столько секунд следить за окнами Проводника
        "--eye" if cfg!(debug_assertions) => {
            ON.store(true, Ordering::Relaxed);
            let _ = std::thread::spawn(eye);
            std::thread::sleep(Duration::from_secs(next.parse().unwrap_or(30)));
            ON.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(5));
            true
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        for (from, to) in [("C:\"", "C:\\"), ("D:\\", "D:\\"), ("C:\\Папка\\", "C:\\Папка"), ("C:\\Папка", "C:\\Папка"), ("\\\\сервер\\общая\\", "\\\\сервер\\общая"), ("", "")] {
            assert_eq!(clean(from), to);
        }
        assert!(ours("\"C:\\Programs\\Ostrovok\\ostrovok.exe\" --open \"%1\"") && !ours("explorer.exe"));
    }
}
