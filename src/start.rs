//! «Пуск» в островке: программы из списка Windows, открытые окна, питание и вызов по Alt + Пробел.
use crate::{bar, bar::Pic, prefs, sys, tasks, Msg};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::{Interface, Result, BOOL, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub mod draw;
pub mod catalog;

#[cfg(test)]
#[path = "start/catalog_probe.rs"]
mod catalog_probe;

pub enum Cmd {
    /// Открыли «Пуск»: нужны окна и свежий список программ.
    Open,
    Launch(String),
    Window(isize),
    Power(String),
}

/// Сторона значка для «Пуска» островка: 32 точки при масштабе 200 % и самом крупном размере из настроек. Мельче его ужимает сам островок.
const SIDE: u32 = 80;
/// Пока «Пуск» не открывали, значки готовим не спеша: после двух отдыхаем во столько раз дольше, чем работали.
/// Первые из списка человек увидит сразу, как откроет, поэтому с ними живее.
const REST: (usize, u32, u32) = (24, 3, 9);

/// Имя, которое отдала оболочка, вместе с освобождением памяти.
fn take(name: Result<PWSTR>) -> Option<String> {
    let p = name.ok()?;
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Значок для окон, которые рисуем сами, сразу в нескольких размерах: цвет уже умножен на прозрачность.
/// Берём самый крупный и ужимаем сами: так он чётче, чем уменьшенный Windows.
pub fn pixels(item: &IShellItem, sides: &[u32]) -> Vec<Pic> {
    icon(item).map_or(Vec::new(), |(px, side)| sides.iter().map(|to| bar::shrink(&px, side, *to)).collect())
}

/// То же на плитке, см. `bar::plate`.
pub fn tiles(item: &IShellItem, sides: &[u32], dye: bar::Dye) -> Vec<Pic> {
    icon(item).map(|(px, side)| bar::plate(&px, side, dye)).map_or(Vec::new(), |(px, side)| sides.iter().map(|to| bar::shrink(&px, side, *to)).collect())
}

/// Самый крупный настоящий значок, какой есть у Windows, и его сторона.
pub fn icon(item: &IShellItem) -> Option<(Vec<u8>, u32)> {
    let square = |side: u32| points(item, side, SIIGBF_ICONONLY).filter(|p| (p.1, p.2) == (side, side)).map(|p| (p.0, side));
    let (mut px, side) = square(256).filter(|p| !framed(&p.0, 256)).or_else(|| square(48))?;
    multiply(&mut px);
    Some((px, side))
}

/// У программы нет крупного значка: Windows кладёт маленький (до 48 точек) посередине пустой рамки.
fn framed(px: &[u8], side: usize) -> bool {
    let edge = 12; // сама рамка
    let (mut l, mut t, mut r, mut b) = (side, side, 0, 0);
    for y in edge..side - edge {
        for x in edge..side - edge {
            if px[(y * side + x) * 4 + 3] > 8 {
                (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
            }
        }
    }
    l <= r && r - l < 64 && b - t < 64
}

/// Картинка самого файла: снимок, кадр видео, страница документа. У остальных её нет. Длинная сторона не больше `side`.
pub fn thumb(item: &IShellItem, side: u32) -> Option<(Vec<u8>, u32, u32)> {
    let mut p = points(item, side, SIIGBF_THUMBNAILONLY)?;
    multiply(&mut p.0);
    Some(p)
}

/// Точки BGRA с обычным цветом: картинки Windows отдаёт именно так, не умножая цвет на прозрачность.
fn points(item: &IShellItem, side: u32, how: SIIGBF) -> Option<(Vec<u8>, u32, u32)> {
    unsafe {
        let bmp = item.cast::<IShellItemImageFactory>().ok()?.GetImage(SIZE { cx: side as i32, cy: side as i32 }, how).ok()?;
        let mut own = BITMAP::default();
        GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut own as *mut _ as _));
        let (w, h) = (own.bmWidth.max(0), own.bmHeight.abs());
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bmp.into());
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            px.chunks_exact_mut(4).for_each(|p| p[3] = 255); // старые значки без прозрачности
        }
        (lines == h && w > 0 && h > 0).then_some((px, w as u32, h as u32))
    }
}

/// Умножает цвет на прозрачность: такой нужен Direct2D.
pub fn multiply(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        (0..3).for_each(|i| p[i] = ((p[i] as u32 * a + 127) / 255) as u8);
    }
}

/// Программа из списка.
pub struct App {
    /// Идентификатор из списка Windows или полный путь, если программу нашли мы сами.
    pub id: String,
    pub name: String,
    pub item: IShellItem,
    /// Какой exe она запускает, маленькими буквами.
    pub exe: Option<String>,
    /// Нашли мы сами, в списке Windows её нет.
    found: bool,
}

impl App {
    /// По этому адресу другой процесс найдёт ту же строку списка. У ссылки в списке Windows свой значок, не как у файла.
    fn way(&self) -> String {
        if self.found { self.id.clone() } else { format!("shell:AppsFolder\\{}", self.id) }
    }
}

fn property(item: &IShellItem, key: &PROPERTYKEY) -> Option<String> {
    unsafe { take(item.cast::<IShellItem2>().ok()?.GetString(key)) }.filter(|s| !s.is_empty())
}

const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };

pub fn target(item: &IShellItem) -> Option<String> {
    property(item, &TARGET).map(|t| t.to_lowercase()).filter(|t| t.ends_with(".exe"))
}

/// Куда ведёт ярлык.
pub fn link(path: &str) -> Option<String> {
    property(&by_path(path)?, &TARGET)
}

/// Имя, как его показывает Проводник: «Документы», а не Documents.
pub fn label(item: &IShellItem) -> Option<String> {
    take(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })
}

/// Путь к файлу на диске.
pub fn place(item: &IShellItem) -> Option<String> {
    take(unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) })
}

pub fn by_path(path: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.ok()
}

/// Известная папка Windows: рабочий стол, автозагрузка, загрузки.
pub fn folder(id: &GUID) -> Option<PathBuf> {
    unsafe { take(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)) }.map(PathBuf::from)
}

/// Все программы: список «Пуска» Windows и то, что её поиск находит, а в этом списке нет:
/// ярлыки на рабочем столе (многие ставят на другой диск и создают ярлык только там) и добавленное человеком.
pub fn apps() -> Result<Vec<App>> {
    let mut out = Vec::new();
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut bad = 0;
        loop {
            let mut one = [None];
            let mut n = 0;
            let end = all.Next(&mut one, Some(&mut n));
            let Some(item) = one[0].take().filter(|_| n == 1) else {
                // из-за одного сломанного ярлыка остальной список терять нельзя
                bad += 1;
                if end.is_err() && bad < 20 {
                    continue;
                }
                break;
            };
            if let (Some(name), Some(id)) = (take(item.GetDisplayName(SIGDN_NORMALDISPLAY)), take(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING))) {
                out.push(App { exe: target(&item), id, name, item, found: false });
            }
        }
    }
    let mut names: HashSet<String> = out.iter().map(|a| a.name.to_lowercase()).collect();
    let mut known: HashSet<String> = out.iter().filter_map(|a| a.exe.clone()).collect();
    for path in shortcuts() {
        let Some(name) = path.file_stem().map(|n| n.to_string_lossy().to_string()).filter(|n| !names.contains(&n.to_lowercase())) else { continue };
        let path = path.to_string_lossy().to_string();
        let Some(item) = by_path(&path) else { continue };
        let exe = target(&item);
        if path.to_lowercase().ends_with(".lnk") {
            const ARGS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x436F2667_14E2_4FEB_B30A_146C53B5B674), pid: 100 };
            let Some(exe) = &exe else { continue };
            // один exe с разными ключами это разные программы: сайты-приложения Chrome, профили
            if junk(&name, exe) || known.contains(exe) && property(&item, &ARGS).is_none() || !distant(exe) && !std::path::Path::new(exe).exists() {
                continue;
            }
            known.insert(exe.clone());
        }
        names.insert(name.to_lowercase());
        out.push(App { id: path, name, item, exe, found: true });
    }
    for path in own() {
        let low = path.to_lowercase();
        if let Some(item) = (!known.contains(&low)).then(|| by_path(&path)).flatten() {
            out.push(App { name: tasks::describe(&path).unwrap_or_else(|| stem(&path)), item, exe: Some(low), id: path, found: true });
        }
    }
    Ok(out)
}

/// «D:\Игры\Game.exe» -> «Game».
pub fn stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Удаление программы, справка и служебные средства самой Windows в списке не нужны.
fn junk(name: &str, exe: &str) -> bool {
    let (name, file) = (name.to_lowercase(), stem(exe).to_lowercase());
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase() + "\\";
    ["uninstall", "удал", "деинстал", "readme", "справка"].iter().any(|w| name.contains(w)) || file.starts_with("unins") || exe.starts_with(&windows)
}

/// Ярлыки рабочего стола (своего и общего) и папок «Пуска». Ссылки берём только на игры, а не на сайты.
fn shortcuts() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut open: Vec<(PathBuf, u32)> = [(&FOLDERID_Desktop, 0), (&FOLDERID_PublicDesktop, 0), (&FOLDERID_Programs, 3), (&FOLDERID_CommonPrograms, 3)].into_iter().filter_map(|(id, deep)| Some((folder(id)?, deep))).collect();
    while let Some((dir, deep)) = (!open.is_empty()).then(|| open.remove(0)) {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if f.file_type().is_ok_and(|t| t.is_dir()) {
                if deep > 0 {
                    open.push((path, deep - 1));
                }
            } else if kind == "lnk" || kind == "url" && game(&std::fs::read(&path).unwrap_or_default()) {
                out.push(path);
            }
        }
    }
    out
}

/// Ярлык-ссылка запускает игру: `URL=steam://rungameid/…`, а не открывает сайт или файл.
fn game(file: &[u8]) -> bool {
    let text = String::from_utf8_lossy(file).to_lowercase();
    let url = text.lines().find_map(|l| l.trim().strip_prefix("url=")).unwrap_or("");
    ["steam://rungameid/", "com.epicgames.launcher://apps/", "uplay://launch/", "origin", "battlenet://"].iter().any(|p| url.starts_with(p))
}

fn own_file() -> PathBuf {
    sys::data_dir().join("programs")
}

/// Программы без ярлыков, которые человек закрепил сам, пока они были открыты.
fn own() -> Vec<String> {
    std::fs::read_to_string(own_file()).unwrap_or_default().lines().map(str::to_string).filter(|p| program(p)).collect()
}

/// Полный путь к существующей программе на своём диске.
fn program(path: &str) -> bool {
    path.as_bytes().get(1..3) == Some(b":\\") && path.to_lowercase().ends_with(".exe") && std::path::Path::new(path).is_file()
}

pub fn adopt(path: &str, on: bool) {
    let mut list = own();
    list.retain(|p| !p.eq_ignore_ascii_case(path));
    if on && program(path) {
        list.push(path.into());
    }
    let _ = std::fs::write(own_file(), list.join("\n"));
}

/// Чем открыть программу из списка: ярлыком, самим exe или через список Windows.
fn address(id: &str) -> String {
    let low = id.to_lowercase();
    let file = low.as_bytes().get(1..3) == Some(b":\\") && (low.ends_with(".lnk") || low.ends_with(".url"));
    if file || own().iter().any(|p| p == id) { id.into() } else { format!("shell:AppsFolder\\{id}") }
}

/// Идентификатор приложения, который задан самому окну (все приложения из магазина и многие обычные).
pub fn window_app(h: HWND) -> Option<String> {
    const KEY: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        take(PropVariantToStringAlloc(&store.GetValue(&KEY).ok()?)).filter(|s| !s.is_empty())
    }
}

/// То же для программ из пакетов (Claude, Терминал): имя хранит сам процесс.
pub fn package_app(h: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut name = [0u16; 256];
        let mut n = name.len() as u32;
        let ok = GetApplicationUserModelId(p, &mut n, Some(PWSTR(name.as_mut_ptr()))).is_ok();
        let _ = CloseHandle(p);
        (ok && n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
    }
}

pub fn window_exe(h: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    tasks::path(pid)
}

unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

/// Путь ведёт на сетевой диск: выключенный сервер отвечал бы на вопрос о файле десятки секунд.
fn distant(path: &str) -> bool {
    path.starts_with("\\\\") || path.get(..3).is_some_and(|root| unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(root)) } == 4)
}

/// Окна, которые есть и на панели задач, от последнего к давним.
pub fn windows() -> Vec<(HWND, String)> {
    unsafe {
        let title = |h| {
            let mut t = [0u16; 200];
            // GetWindowText о нашем собственном окне спросил бы главный поток, а тот может ждать нас
            let n = InternalGetWindowText(h, &mut t).max(0) as usize;
            String::from_utf16_lossy(&t[..n])
        };
        let mut all: Vec<HWND> = Vec::new();
        let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
        all.retain(|&h| {
            // невидимых окон в системе сотни: дальше о них не спрашиваем
            if !IsWindowVisible(h).as_bool() {
                return false;
            }
            let style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let mut cloaked = 0u32; // свёрнутые в фон приложения магазина и другие рабочие столы
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4);
            let own = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            (cloaked == 0 || crate::pour::holds(h)) && (pid != GetCurrentProcessId() || matches!(title(h).as_str(), "Диспетчер" | "Task manager")) && style & WS_EX_TOOLWINDOW.0 == 0
                && style & WS_EX_NOACTIVATE.0 == 0 && (!own || style & WS_EX_APPWINDOW.0 != 0)
        });
        all.into_iter().map(|h| (h, title(h))).filter(|(_, t)| !t.is_empty() && t != "Program Manager").collect()
    }
}

/// Вернуть клавиатуру последнему обычному окну.
pub fn front() {
    unsafe {
        // все окна свёрнуты: отдаём рабочему столу
        let h = windows().into_iter().map(|(h, _)| h).find(|h| !IsIconic(*h).as_bool()).unwrap_or_else(|| GetShellWindow());
        let _ = SetForegroundWindow(h);
    }
}

fn allow_shutdown() {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid).is_ok() {
            let _ = AdjustTokenPrivileges(token, false, Some(&p), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

fn power(what: &str) {
    // без ключа /f: если где-то не сохранён файл, Windows сначала спросит
    let shutdown = |key: &str| {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(sys::windows() + "\\System32\\shutdown.exe").args([key, "/t", "0"]).creation_flags(0x0800_0000).spawn();
    };
    match what {
        "lock" => unsafe {
            let _ = LockWorkStation();
        },
        "sleep" => unsafe {
            allow_shutdown();
            let _ = SetSuspendState(false, false, false);
        },
        "restart" => shutdown("/r"),
        "off" => shutdown("/s"),
        _ => {}
    }
}

/// Чьи значки готовить раньше: закреплённых по порядку, потом тех, кого чаще запускают. Остальные как были.
fn sooner(all: &mut [&catalog::Entry], pins: &Value, used: &Value) {
    let place = |a: &catalog::Entry| pins.as_array().and_then(|l| l.iter().position(|p| *p == a.id)).unwrap_or(usize::MAX);
    all.sort_by_cached_key(|a| (place(a), std::cmp::Reverse(used[&a.id].as_u64().unwrap_or(0))));
}

fn listed(calm: bool, pulse: impl FnMut() -> bool) -> std::io::Result<Vec<catalog::Entry>> {
    match std::env::current_exe().and_then(|exe| catalog::load_with_wait(&exe, calm, pulse)) {
        Ok(all) => Ok(all),
        // Запуск запрещён окружением: прежний способ остаётся доступен.
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied) => {
            catalog::direct().map_err(|_| std::io::Error::other("catalog unavailable"))
        }
        // Упавшую или зависшую оболочку не вызываем второй раз в своём процессе.
        Err(e) => Err(e),
    }
}

fn during_catalog(commands: &Receiver<Cmd>, known: &[(String, String)], queue: &mut std::collections::VecDeque<Cmd>, mut launch: impl FnMut(&str)) -> bool {
    loop {
        match commands.try_recv() {
            Ok(Cmd::Launch(id)) if known.iter().any(|(key, _)| *key == id) => launch(&id),
            Ok(Cmd::Open) if queue.iter().any(|c| matches!(c, Cmd::Open)) => {}
            Ok(c) => queue.push_back(c),
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
        }
    }
}

pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let say = |v: Value| p.send_event(Msg::ToUi(v)).is_ok();
    let mut known: Vec<(String, String)> = Vec::new();
    // чьи значки островок уже получил; false: значка у программы нет
    let mut sent: HashMap<String, bool> = HashMap::new();
    // первый список готовим заранее, но не мешаем запуску: позже и в последнюю очередь
    let mut wait = Duration::from_secs(12);
    let mut retry = None::<Instant>;
    let speed = |p| unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), p);
    };
    let mut queue = std::collections::VecDeque::new();
    let launch = |id: &str| {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        sys::open(&address(id));
    };
    let lookup = |calm, known: &[(String, String)], queue: &mut std::collections::VecDeque<Cmd>| {
        listed(calm, || during_catalog(&commands, known, queue, |id| {
            speed(THREAD_PRIORITY_NORMAL);
            launch(id);
            if calm { speed(THREAD_PRIORITY_LOWEST); }
        }))
    };
    loop {
        speed(THREAD_PRIORITY_NORMAL);
        let mut calm = false;
        let cmd = match queue.pop_front().map_or_else(|| commands.recv_timeout(wait), Ok) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) if known.is_empty() => {
                speed(THREAD_PRIORITY_LOWEST);
                calm = true;
                Cmd::Open
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        wait = if known.is_empty() {
            retry.map_or(Duration::from_secs(3600), |at| at.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)))
        } else { Duration::from_secs(3600) };
        match cmd {
            Cmd::Launch(id) => {
                // сразу после запуска список ещё не собран, а программу могли закрепить только что
                let mut valid = known.iter().any(|(k, _)| *k == id);
                if !valid && retry.is_none_or(|at| Instant::now() >= at) {
                    match lookup(false, &known, &mut queue) {
                        Ok(all) => valid = all.iter().any(|a| a.id == id),
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return,
                        Err(_) => retry = Some(Instant::now() + Duration::from_secs(30)),
                    }
                }
                if valid {
                    launch(&id);
                }
            }
            Cmd::Window(h) => unsafe {
                let h = HWND(h as _);
                if IsIconic(h).as_bool() {
                    let _ = ShowWindowAsync(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            },
            Cmd::Power(what) => power(&what),
            Cmd::Open => {
                let list: Vec<_> = windows().into_iter().take(10).map(|(h, title)| {
                    let app = window_app(h).map(|a| (format!("shell:AppsFolder\\{a}"), a));
                    let exe = window_exe(h).map(|e| (e.clone(), e));
                    let pic = [app, exe].into_iter().flatten().find_map(|(path, id)| {
                        let ok = *sent.entry(id.clone()).or_insert_with(|| {
                            let pic = by_path(&path).and_then(|i| pixels(&i, &[SIDE]).pop());
                            pic.map(|p| crate::isle::pics(vec![(format!("app:{id}"), p)])).is_some()
                        });
                        ok.then(|| format!("app:{id}"))
                    });
                    json!({"h": h.0 as i64, "title": title, "pic": pic})
                }).collect();
                if !say(json!({"t": "wins", "list": list})) {
                    return;
                }
                if retry.is_some_and(|at| Instant::now() < at) { continue; }
                let all = match lookup(calm, &known, &mut queue) {
                    Ok(all) => { retry = None; all }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return,
                    Err(_) => {
                        retry = Some(Instant::now() + Duration::from_secs(30));
                        if known.is_empty() { wait = Duration::from_secs(30); }
                        continue;
                    }
                };
                let names: Vec<_> = all.iter().map(|a| (a.id.clone(), a.name.clone())).collect();
                if names != known {
                    say(json!({"t": "apps", "list": names.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>()}));
                    known = names;
                }
                let mut fresh: Vec<_> = all.iter().filter(|a| !sent.contains_key(&a.id)).collect();
                let kept = prefs::all();
                let own = |k: &str| kept.get(k).cloned().unwrap_or_default();
                sooner(&mut fresh, &own("pins"), &own("used"));
                let (mut at, mut rest) = (0, Duration::ZERO);
                let mut lost = false;
                let mut painter = (fresh.len() > draw::MANY).then(|| draw::Painter::new(&std::env::current_exe().ok()?, calm)).flatten();
                'icons: while at < fresh.len() {
                    // значков сотни, а щелчок ждать их не должен
                    while let Ok(c) = commands.recv_timeout(std::mem::take(&mut rest)) {
                        match c {
                            Cmd::Launch(id) if all.iter().any(|a| a.id == id) => {
                                speed(THREAD_PRIORITY_NORMAL);
                                launch(&id);
                                if calm {
                                    speed(THREAD_PRIORITY_LOWEST);
                                }
                            }
                            // остальные значки доделаем следом, уже не отдыхая
                            c => {
                                let more = !matches!(c, Cmd::Open);
                                queue.push_back(c);
                                if more {
                                    queue.push_back(Cmd::Open);
                                }
                                break 'icons;
                            }
                        }
                    }
                    let (from, t) = (at, Instant::now());
                    at = fresh.len().min(at + if calm { 2 } else { 8 });
                    let mut list = Vec::new();
                    for a in &fresh[from..at] {
                        // помощник не смог или пропал: рисуем сами
                        let far = painter.as_mut().and_then(|p| p.draw(&a.way).inspect_err(|_| lost = true).ok()?);
                        if std::mem::take(&mut lost) {
                            painter = None;
                        }
                        let pic = if far.is_some() { far } else {
                            let Some(item) = by_path(&a.way) else { continue };
                            pixels(&item, &[SIDE]).pop()
                        };
                        sent.insert(a.id.clone(), pic.is_some());
                        list.extend(pic.map(|p| (format!("app:{}", a.id), p)));
                    }
                    if !list.is_empty() {
                        crate::isle::pics(list);
                    }
                    let (few, brisk, slow) = REST;
                    rest = if calm { (t.elapsed() * if at <= few { brisk } else { slow }).min(Duration::from_secs(2)) } else { Duration::from_millis(15) };
                }
            }
        }
    }
}

/// Поток, который держит Alt + Пробел.
static KEYS: AtomicU32 = AtomicU32::new(0);
const FULL: u32 = WM_APP + 1;

/// Игра развернулась на весь экран или ушла с него.
pub fn full(on: bool) {
    let _ = unsafe { PostThreadMessageW(KEYS.load(Ordering::Relaxed), FULL, WPARAM(on as usize), LPARAM(0)) };
}

/// Alt + Пробел. В игре на весь экран сочетание отпускаем: оно может быть нужно самой игре.
pub fn watch_hotkey(p: EventLoopProxy<Msg>) {
    unsafe {
        let (mut on, mut told, mut timer) = (false, false, 0);
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // заводит очередь: дальше потоку можно писать
        KEYS.store(GetCurrentThreadId(), Ordering::Relaxed);
        let mut game = sys::fullscreen();
        m.message = WM_TIMER;
        loop {
            if m.message == WM_HOTKEY {
                if p.send_event(Msg::ToUi(json!({"t": "hotkey"}))).is_err() {
                    return;
                }
            } else if m.message == WM_TIMER || m.message == FULL {
                if m.message == FULL {
                    game = m.wParam.0 != 0;
                }
                let want = !game;
                if want && !on {
                    let got = RegisterHotKey(None, 1, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32);
                    on = got.is_ok();
                    if let (Err(e), false) = (got, std::mem::replace(&mut told, true)) {
                        crate::log::note(format!("Alt + Пробел не достался, код {:08X}", e.code().0));
                    }
                } else if !want && on {
                    let _ = UnregisterHotKey(None, 1);
                    on = false;
                }
                // сочетание занято другой программой: пробуем раз в секунду, вдруг отпустит. Иначе часы не нужны
                if want && !on && timer == 0 {
                    timer = SetTimer(None, 0, 1000, None);
                } else if (on || !want) && timer != 0 {
                    let _ = KillTimer(None, std::mem::take(&mut timer));
                }
            }
            if GetMessageW(&mut m, None, 0, 0).0 <= 0 {
                return;
            }
        }
    }
}

/// Окно, в котором работали до «Пуска»: туда вернём клавиатуру.
static BEFORE: AtomicIsize = AtomicIsize::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Пустое событие мыши: Windows разрешает менять окно впереди тому, кто последним что-то «нажал».
unsafe fn nudge() {
    SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
}

pub fn remember() {
    SHOWN.store(true, Ordering::Relaxed);
    unsafe {
        nudge(); // иначе tao нажимает ради этого Alt, и окно уходит в режим меню
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != GetCurrentProcessId() {
            BEFORE.store(h.0 as isize, Ordering::Relaxed);
        }
    }
}

/// «Пуск» закрыт. `keep`: вперёд должно выйти запущенное, но если окна так и не будет, вернём прежнее.
pub fn closed(keep: bool) {
    SHOWN.store(false, Ordering::Relaxed);
    if !keep {
        return give_back();
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(2500));
        if !SHOWN.load(Ordering::Relaxed) {
            give_back();
        }
    });
}

/// Возвращаем, только если клавиатура ещё у островка: иначе человек уже выбрал другое окно.
fn give_back() {
    unsafe {
        let h = HWND(BEFORE.swap(0, Ordering::Relaxed) as _);
        let ours = || {
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            pid == GetCurrentProcessId()
        };
        if !ours() || h.is_invalid() {
            return;
        }
        // игру свернули, открывая «Пуск»: свёрнутому окну клавиатура ни к чему
        if IsIconic(h).as_bool() {
            return front();
        }
        let _ = SetForegroundWindow(h);
        // Win нажали второй раз: страница как раз получает клавиатуру обратно и тянет нас вперёд. Просим, пока не выйдет
        let to = h.0 as isize;
        std::thread::spawn(move || {
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(30));
                if SHOWN.load(Ordering::Relaxed) || !ours() {
                    return;
                }
                nudge();
                let _ = SetForegroundWindow(HWND(to as _));
            }
        });
    }
}

pub fn probe() -> String {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let all = apps().unwrap_or_default();
    let pictures = all.iter().filter(|a| points(&a.item, 48, SIIGBF_ICONONLY).is_some()).count();
    format!("{} apps, {pictures} icons, {} windows", all.len(), windows().len())
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Своя память, МБ, и какие библиотеки сейчас в процессе.
    fn weight() -> (f32, Vec<String>) {
        use windows::Win32::System::ProcessStatus::*;
        unsafe {
            let me = GetCurrentProcess();
            let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            GetProcessMemoryInfo(me, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).unwrap();
            let (mut all, mut need) = (vec![HMODULE::default(); 1024], 0);
            EnumProcessModules(me, all.as_mut_ptr(), 8192, &mut need).unwrap();
            let mut names: Vec<_> = all[..need as usize / 8].iter().map(|h| {
                let mut n = [0u16; 260];
                let len = GetModuleBaseNameW(me, Some(*h), &mut n) as usize;
                String::from_utf16_lossy(&n[..len])
            }).collect();
            names.sort();
            (m.PrivateUsage as f32 / 1048576.0, names)
        }
    }

    /// Из чего своя память: отдельные куски (кучи, стеки) и правленые страницы библиотек, МБ.
    fn parts() -> (f32, f32) {
        use windows::Win32::System::Memory::*;
        let (mut at, mut heaps) = (0usize, 0usize);
        let mut m = MEMORY_BASIC_INFORMATION::default();
        while unsafe { VirtualQuery(Some(at as *const c_void), &mut m, size_of_val(&m)) } > 0 {
            if m.State == MEM_COMMIT && m.Type == MEM_PRIVATE {
                heaps += m.RegionSize;
            }
            at = m.BaseAddress as usize + m.RegionSize;
        }
        let heaps = heaps as f32 / 1048576.0;
        (heaps, weight().0 - heaps)
    }

    /// Попросить кучи отдать пустые страницы.
    fn squeeze() {
        use windows::Win32::System::Memory::*;
        #[repr(C)]
        struct Info(u32, u32);
        let i = Info(1, 0);
        let _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some(&i as *const _ as _), size_of::<Info>()) };
    }

    /// Сколько весит оболочка Windows внутри нас: список программ, их значки и что остаётся, когда всё отпустили.
    /// `OSTROVOK_FILES`: то же по одним путям к файлам, без списка, так значки берут события, полка и громкость.
    #[test]
    #[ignore = "замер, нужна настоящая Windows"]
    fn weighs() {
        let mut was = weight();
        let mut say = |what: &str, t: Instant| {
            let ms = t.elapsed().as_millis();
            std::thread::sleep(Duration::from_millis(1500));
            let (now, (heaps, books)) = (weight(), parts());
            let new: Vec<_> = now.1.iter().filter(|n| !was.1.contains(n)).cloned().collect();
            println!("{what}: {ms} мс, память {:.1} МБ ({:+.1}): кучи {heaps:.1}, библиотеки {books:.1}. Библиотек {} ({:+}) {}", now.0, now.0 - was.0, now.1.len(), now.1.len() as i32 - was.1.len() as i32, new.join(" "));
            was = now;
        };
        std::thread::scope(|s| {
            s.spawn(|| unsafe {
                let t = Instant::now();
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                say("пусто", t);
                if std::env::var_os("OSTROVOK_FILES").is_some() {
                    let dir = sys::windows() + "\\System32\\";
                    let store = "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
                    for path in [dir.clone() + "notepad.exe", dir.clone() + "mspaint.exe", dir + "taskmgr.exe", store.into(), store.into()] {
                        let t = Instant::now();
                        let got = by_path(&path).map_or(0, |i| pixels(&i, &[80]).len());
                        say(&format!("значок {}, вышло {got}", stem(&path)), t);
                    }
                    return;
                }
                let t = Instant::now();
                let all = apps().unwrap_or_default();
                say(&format!("список, программ {}", all.len()), t);
                let draw = |all: &[App]| all.iter().filter(|a| !pixels(&a.item, &[80]).is_empty()).count();
                let (few, rest) = all.split_at(all.len().min(20));
                for (what, list) in [("первые", few), ("остальные", rest), ("первые ещё раз", few), ("остальные ещё раз", rest)] {
                    let t = Instant::now();
                    let got = draw(list);
                    say(&format!("значки, {what}, вышло {got}"), t);
                }
                let t = Instant::now();
                squeeze();
                say("попросили кучи ужаться", t);
                let t = Instant::now();
                drop(all);
                CoFreeUnusedLibrariesEx(0, None);
                squeeze();
                say("отпустили список и попросили снова", t);
                let t = Instant::now();
                CoUninitialize();
                squeeze();
                say("отпустили COM", t);
            });
        });
        // во что обойдётся короткий помощник: сам запуск процесса
        let t = Instant::now();
        let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["--list", "--exact", "нет такого"]).output().is_ok();
        println!("запуск процесса {} мс, вышло {ok}", t.elapsed().as_millis());
    }

    /// Помощник рисует те же значки, что и мы сами, а память остаётся у него. Программа нужна уже собранная.
    #[test]
    #[ignore = "замер, нужна настоящая Windows"]
    fn painted() {
        let Some(exe) = std::env::var_os("OSTROVOK_EXE") else { return println!("OSTROVOK_EXE не задан") };
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let all = apps().unwrap();
        let was = weight().0;
        let t = Instant::now();
        let mut p = draw::Painter::new(std::path::Path::new(&exe), false).unwrap();
        let mut far = Vec::new();
        for a in &all {
            far.push(p.draw(&a.way()).unwrap());
            if far.len() == 1 {
                println!("первый значок через {} мс", t.elapsed().as_millis());
            }
        }
        let own = far.iter().flatten().count() as f32 * (SIDE * SIDE * 4) as f32 / 1048576.0;
        println!("{} значков за {} мс, у нас прибавилось {:.1} МБ, из них сами картинки {own:.1}", all.len(), t.elapsed().as_millis(), weight().0 - was);
        drop(p);
        let t = Instant::now();
        let mut other = Vec::new();
        for (a, f) in all.iter().zip(&far) {
            let near = pixels(&a.item, &[SIDE]).pop();
            if near != *f {
                let far = near.iter().zip(f).flat_map(|(a, b)| a.0.iter().zip(&b.0)).map(|(a, b)| a.abs_diff(*b)).max();
                let again = by_path(&a.way()).map(|i| pixels(&i, &[SIDE]).pop() == near);
                other.push(format!("{}: сами {:?}, помощник {:?}, разница {far:?}, сами по адресу так же {again:?}", a.way(), near.map(|p| p.1), f.as_ref().map(|p| p.1)));
            }
        }
        println!("сами: {} мс, прибавилось уже {:.1} МБ", t.elapsed().as_millis(), weight().0 - was);
        assert!(all.len() > 5 && other.is_empty(), "других значков {}: {:#?}", other.len(), &other[..other.len().min(12)]);
    }

    #[test]
    fn pinned_come_first() {
        let all: Vec<_> = ["а", "б", "в", "г", "д"].map(|id| catalog::Entry { id: id.into(), name: id.into(), way: id.into() }).into();
        let order = |pins: Value, used: Value| {
            let mut l: Vec<_> = all.iter().collect();
            sooner(&mut l, &pins, &used);
            l.iter().map(|a| a.id.as_str()).collect::<String>()
        };
        assert_eq!(order(json!(["г", "нет такой", "б"]), json!({"д": 3, "в": 9, "б": 50})), "гбвда");
        assert_eq!(order(Value::Null, Value::Null), "абвгд");
        assert_eq!(order(json!(7), json!([1])), "абвгд");
    }

    #[test]
    fn catalog_wait_keeps_known_launches_responsive_and_cancels_on_disconnect() {
        let (send, receive) = std::sync::mpsc::channel();
        let known = vec![("known".into(), "Synthetic".into())];
        let mut queue = std::collections::VecDeque::new();
        for c in [Cmd::Open, Cmd::Launch("known".into()), Cmd::Launch("new".into()), Cmd::Open] {
            send.send(c).unwrap();
        }
        let mut launched = Vec::new();
        assert!(during_catalog(&receive, &known, &mut queue, |id| launched.push(id.to_owned())));
        assert_eq!(launched, ["known"]);
        assert_eq!(queue.len(), 2);
        assert!(matches!(queue.pop_front(), Some(Cmd::Open)));
        assert!(matches!(queue.pop_front(), Some(Cmd::Launch(id)) if id == "new"));
        drop(send);
        assert!(!during_catalog(&receive, &known, &mut queue, |_| panic!("no launch after disconnect")));
    }

    #[test]
    fn icons_of_any_side() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let item = by_path(&(std::env::var("SystemRoot").unwrap() + "\\explorer.exe")).unwrap();
        // нижняя панель просит столько точек, сколько покажет, а не только 48 или 96
        let sides = [35, 61, 96, 143, 256];
        for (side, pic) in sides.into_iter().zip(pixels(&item, &sides)) {
            let (px, w, h) = &*pic;
            assert_eq!((*w, *h, px.len() as u32), (side, side, side * side * 4));
            assert!(px.chunks_exact(4).any(|p| p[3] == 255));
            assert!(px.chunks_exact(4).all(|p| p[..3].iter().all(|c| *c <= p[3]))); // цвет умножен на прозрачность
        }
        let square = |from: usize, to: usize| (0..256 * 256).flat_map(|i| [255, 255, 255, if (from..to).contains(&(i % 256)) && (from..to).contains(&(i / 256)) || i < 256 { 255 } else { 0 }]).collect::<Vec<u8>>();
        assert!(framed(&square(104, 152), 256) && !framed(&square(20, 236), 256) && !framed(&square(0, 0), 256));
    }
}
