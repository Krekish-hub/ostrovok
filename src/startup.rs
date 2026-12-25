//! Автозагрузка: те же места и те же отметки «выключено», что у диспетчера Windows, поэтому они всегда совпадают.
//! Здесь же замена системного диспетчера нашим и всё, для чего нужны права администратора.
use crate::{manage, parts, start, tasks};
use crate::lang::L;
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO};
use windows::Win32::System::Diagnostics::Debug::{DebugActiveProcessStop, DebugSetProcessKillOnExit};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemTimeAsFileTime};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN32: &str = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\";
const STORE: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData";

pub struct Item {
    /// Место и имя записи: «cu-run|Steam».
    id: String,
    name: String,
    pub exe: String,
    on: bool,
    /// Запись общая для всех пользователей, менять её может только администратор.
    admin: bool,
    place: &'static str,
}

// ---------- реестр ----------

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(root: HKEY, path: &str) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k) }.is_ok().then_some(Key(k))
    }

    fn write(root: HKEY, path: &str) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { RegCreateKeyExW(root, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut k, None) }.is_ok().then_some(Key(k))
    }

    fn names(&self) -> Vec<String> {
        (0..).map_while(|n| {
            let mut name = vec![0u16; 16384];
            let mut len = name.len() as u32;
            unsafe { RegEnumValueW(self.0, n, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) }.is_ok().then(|| String::from_utf16_lossy(&name[..len as usize]))
        }).collect()
    }

    fn keys(&self) -> Vec<String> {
        (0..).map_while(|n| {
            let mut name = [0u16; 256];
            let mut len = 256;
            unsafe { RegEnumKeyExW(self.0, n, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) }.is_ok().then(|| String::from_utf16_lossy(&name[..len as usize]))
        }).collect()
    }

    fn get(&self, name: &str) -> Option<Vec<u8>> {
        let name = HSTRING::from(name);
        let mut len = 0;
        unsafe { RegQueryValueExW(self.0, &name, None, None, None, Some(&mut len)) }.ok().ok()?;
        let mut data = vec![0u8; len as usize];
        unsafe { RegQueryValueExW(self.0, &name, None, None, Some(data.as_mut_ptr()), Some(&mut len)) }.ok().ok()?;
        data.truncate(len as usize);
        Some(data)
    }

    fn text(&self, name: &str) -> Option<String> {
        let wide: Vec<u16> = self.get(name)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string())
    }

    fn set(&self, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> bool {
        unsafe { RegSetValueExW(self.0, &HSTRING::from(name), None, kind, Some(data)) }.is_ok()
    }

    fn set_text(&self, name: &str, text: &str) -> bool {
        let data: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.set(name, REG_SZ, &data)
    }

    fn remove(&self, name: &str) {
        let _ = unsafe { RegDeleteValueW(self.0, &HSTRING::from(name)) };
    }
}

// ---------- список ----------

/// «"C:\Программа\a.exe" -тихо» -> сам exe и остальное.
pub fn split(command: &str) -> (String, String) {
    let c = command.trim();
    if let Some((exe, rest)) = c.strip_prefix('"').and_then(|c| c.split_once('"')) {
        return (exe.into(), rest.trim().into());
    }
    if Path::new(c).exists() {
        return (c.into(), String::new());
    }
    // путь с пробелами без кавычек: Windows тоже пробует до каждого «.exe»; длина букв при этом не меняется
    let low = c.to_ascii_lowercase();
    if let Some(n) = low.find(".exe").map(|n| n + 4).filter(|&n| low[n..].is_empty() || low[n..].starts_with(' ')) {
        return (c[..n].into(), c[n..].trim().into());
    }
    c.split_once(' ').map_or((c.into(), String::new()), |(a, b)| (a.into(), b.trim().into()))
}

fn expand(text: &str) -> String {
    let mut out = vec![0u16; 4096];
    let n = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(text), Some(&mut out)) } as usize;
    if n == 0 || n > out.len() { text.into() } else { String::from_utf16_lossy(&out[..n - 1]) }
}

/// Отметка диспетчера Windows: нечётный первый байт значит «выключено», нет отметки значит «включено».
fn enabled(mark: Option<Vec<u8>>) -> bool {
    mark.and_then(|m| m.first().copied()).is_none_or(|b| b & 1 == 0)
}

/// Код места, чей реестр, где лежит, где отметка, как назвать человеку.
const PLACES: [(&str, bool, &str, &str, L); 3] =
    [("cu-run", false, RUN, "Run", L("Только у вас", "Only for you")), ("lm-run", true, RUN, "Run", L("У всех пользователей", "For all users")), ("lm-run32", true, RUN32, "Run32", L("У всех пользователей", "For all users"))];
const FOLDERS: [(&str, bool, L); 2] = [("cu-dir", false, L("Папка автозагрузки", "Startup folder")), ("lm-dir", true, L("Общая папка автозагрузки", "Shared startup folder"))];

fn root(admin: bool) -> HKEY {
    if admin { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }
}

pub fn list() -> Vec<Item> {
    let mut out = Vec::new();
    let nice = |exe: &str, other: &str| tasks::describe(exe).filter(|n| n.chars().count() <= 60).unwrap_or(other.into());
    for (code, admin, path, mark, place) in PLACES {
        let Some(key) = Key::open(root(admin), path) else { continue };
        let marks = Key::open(root(admin), &format!("{APPROVED}{mark}"));
        for name in key.names().into_iter().filter(|n| !n.is_empty()) {
            let exe = split(&expand(&key.text(&name).unwrap_or_default())).0;
            out.push(Item { id: format!("{code}|{name}"), name: nice(&exe, &name), on: enabled(marks.as_ref().and_then(|m| m.get(&name))), exe, admin, place: place.t() });
        }
    }
    for (code, admin, place) in FOLDERS {
        let id = if admin { &FOLDERID_CommonStartup } else { &FOLDERID_Startup };
        let Some(dir) = start::folder(id) else { continue };
        let marks = Key::open(root(admin), &format!("{APPROVED}StartupFolder"));
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (path, name) = (f.path(), f.file_name().to_string_lossy().to_string());
            if !path.is_file() || name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let exe = start::by_path(&path.to_string_lossy()).and_then(|i| start::target(&i)).unwrap_or(path.to_string_lossy().to_string());
            out.push(Item { id: format!("{code}|{name}"), name: nice(&exe, &start::stem(&name)), on: enabled(marks.as_ref().and_then(|m| m.get(&name))), exe, admin, place: place.t() });
        }
    }
    // приложения магазина: отметка в их собственных данных, имя и значок как в «Пуске»
    if let Some(store) = Key::open(HKEY_CURRENT_USER, STORE) {
        let apps = start::apps().unwrap_or_default();
        for package in store.keys() {
            let Some(app) = apps.iter().find(|a| a.id.len() > package.len() && a.id.starts_with(&package) && a.id[package.len()..].starts_with('!')) else { continue };
            for task in Key::open(store.0, &package).map(|k| k.keys()).unwrap_or_default() {
                let state = Key::open(store.0, &format!("{package}\\{task}")).and_then(|k| k.get("State")).and_then(|s| Some(u32::from_le_bytes(s.get(..4)?.try_into().ok()?)));
                // 3 и 4 задаёт администратор организации, менять их нельзя
                if let Some(s @ 0..=2) = state {
                    out.push(Item { id: format!("app|{package}\\{task}"), name: app.name.clone(), exe: format!("shell:AppsFolder\\{}", app.id), on: s == 2, admin: false, place: t!("Приложение из магазина", "Store app") });
                }
            }
        }
    }
    out
}

pub fn view(list: &[Item]) -> Value {
    // запись осталась, а самой программы уже нет
    let gone = |exe: &str| exe.as_bytes().get(1..3) == Some(b":\\") && !Path::new(exe).exists();
    let list: Vec<_> = list.iter().map(|i| json!({"id": i.id, "n": i.name, "k": i.exe, "on": i.on, "admin": i.admin, "place": i.place, "gone": gone(&i.exe)})).collect();
    json!({"t": "boot", "list": list})
}

/// Не выключен ли автозапуск островка в самой Windows: запись при этом остаётся на месте.
pub fn allowed() -> bool {
    enabled(Key::open(HKEY_CURRENT_USER, &format!("{APPROVED}Run")).and_then(|k| k.get("Ostrovok")))
}

pub fn allow() {
    if !allowed() {
        mark("cu-run|Ostrovok", true);
    }
}

/// Включить или выключить запись. Сама запись остаётся на месте, меняется только отметка.
fn mark(id: &str, on: bool) -> bool {
    let Some((code, name)) = id.split_once('|') else { return false };
    if code == "app" {
        let Some(k) = Key::write(HKEY_CURRENT_USER, &format!("{STORE}\\{name}")) else { return false };
        if on {
            k.set("UserEnabledStartupOnce", REG_DWORD, &1u32.to_le_bytes());
        }
        return k.set("State", REG_DWORD, &(if on { 2u32 } else { 1 }).to_le_bytes());
    }
    let place = PLACES.iter().find(|p| p.0 == code).map(|p| (p.1, p.3)).or_else(|| FOLDERS.iter().find(|p| p.0 == code).map(|p| (p.1, "StartupFolder")));
    let Some((admin, kind)) = place else { return false };
    let mut data = [0u8; 12];
    data[0] = 2 | !on as u8;
    if !on {
        let t = unsafe { GetSystemTimeAsFileTime() };
        data[4..8].copy_from_slice(&t.dwLowDateTime.to_le_bytes());
        data[8..].copy_from_slice(&t.dwHighDateTime.to_le_bytes());
    }
    Key::write(root(admin), &format!("{APPROVED}{kind}")).is_some_and(|k| k.set(name, REG_BINARY, &data))
}

/// Только то, что есть в списке. Для общих записей Windows спросит разрешение администратора.
pub fn set(id: &str, on: bool) -> bool {
    match list().iter().find(|i| i.id == id) {
        Some(i) if i.admin => elevated(&["--startup", if on { "on" } else { "off" }, &hex(id)]),
        Some(_) => mark(id, on),
        None => false,
    }
}

// ---------- права администратора ----------

/// Окно, от имени которого Windows спрашивает разрешение: без него вопрос прячется за другими окнами.
pub static OWNER: AtomicIsize = AtomicIsize::new(0);

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> String {
    let bytes: Vec<u8> = text.as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
    String::from_utf8_lossy(&bytes).into()
}

/// Запускает себя с правами администратора ради одного действия и ждёт его. Разрешение спрашивает Windows.
fn elevated(args: &[&str]) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let (file, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args.join(" ")));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: HWND(OWNER.load(Ordering::Relaxed) as _),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut i).is_err() || i.hProcess.is_invalid() {
            return false; // человек отказался
        }
        let mut code = 1;
        if WaitForSingleObject(i.hProcess, 30000) == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(i.hProcess, &mut code);
        }
        let _ = CloseHandle(i.hProcess);
        code == 0
    }
}

/// Завершить процессы, до которых без прав администратора не дотянуться: (номер, время запуска).
pub fn end(list: &[(u32, i64)]) -> bool {
    let text = list.iter().map(|(p, t)| format!("{p}:{t}")).collect::<Vec<_>>().join(",");
    elevated(&["--end", &text])
}

pub fn replace(on: bool) -> bool {
    elevated(&["--replace", if on { "on" } else { "off" }])
}

/// Запуск с особым заданием. None: обычный запуск островка.
pub fn job() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
    let done = match word(0) {
        "--startup" => {
            let id = unhex(word(2));
            list().iter().any(|i| i.id == id && i.admin) && mark(&id, word(1) == "on")
        }
        "--end" => {
            let list: Vec<(u32, i64)> = word(1).split(',').filter_map(|p| p.split_once(':')).filter_map(|(p, t)| Some((p.parse().ok()?, t.parse().ok()?))).collect();
            tasks::end(&list).1 == 0
        }
        "--replace" => if word(1) == "on" { install().is_some() } else { uninstall().is_some() },
        "--taskmgr" => {
            instead();
            true
        }
        "--real" => {
            pass();
            true
        }
        other => return crate::folders::job(other, word(1)).map(|ok| !ok as i32),
    };
    Some(!done as i32)
}

// ---------- вместо диспетчера Windows ----------

/// Windows запускает программу из этой записи вместо taskmgr.exe, откуда бы его ни вызвали.
const OPTIONS: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\taskmgr.exe";
const HELPER: &str = "ostrovok-tm.exe";
/// Что стояло в этой записи до нас, например Process Explorer.
const BEFORE: &str = "OstrovokBefore";

pub fn replaced() -> bool {
    Key::open(HKEY_LOCAL_MACHINE, OPTIONS).and_then(|k| k.text("Debugger")).is_some_and(|t| t.to_lowercase().contains(HELPER))
}

/// Диспетчер Windows запускается с правами администратора, и всё, что стоит вместо него, тоже.
/// Поэтому помощник лежит в Program Files, где его не подменит программа без таких прав.
fn helper() -> Option<PathBuf> {
    Some(start::folder(&FOLDERID_ProgramFiles)?.join("Ostrovok").join(HELPER))
}

fn install() -> Option<()> {
    let to = helper()?;
    std::fs::create_dir_all(to.parent()?).ok()?;
    std::fs::copy(std::env::current_exe().ok()?, &to).ok()?;
    let k = Key::write(HKEY_LOCAL_MACHINE, OPTIONS)?;
    if let Some(old) = k.text("Debugger").filter(|t| !t.is_empty() && !t.to_lowercase().contains(HELPER)) {
        k.set_text(BEFORE, &old);
    }
    k.set_text("Debugger", &format!("\"{}\" --taskmgr", to.display())).then_some(())?;
    // уже открытый диспетчер Windows больше не нужен; права администратора у нас сейчас есть
    unsafe {
        if let Ok(h) = FindWindowW(w!("TaskManagerWindow"), None) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    Some(())
}

/// С какой версии помощник не менялся. Обновляется островок без прав администратора, а помощник лежит там, куда без них не записать.
const SINCE: (u16, u16, u16) = (1, 10, 0);

/// Замена включена, но помощник старый: в нём остались давно исправленные ошибки.
pub fn stale() -> bool {
    replaced() && helper().and_then(|p| version(&p)).is_some_and(|v| v < SINCE)
}

fn version(file: &Path) -> Option<(u16, u16, u16)> {
    let file = HSTRING::from(file);
    unsafe {
        let mut data = vec![0u8; GetFileVersionInfoSizeW(&file, None) as usize];
        GetFileVersionInfoW(&file, None, data.len() as u32, data.as_mut_ptr() as _).ok()?;
        let (mut at, mut n) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(data.as_ptr() as _, w!("\\"), &mut at, &mut n).as_bool() || at.is_null() {
            return None;
        }
        let i = (at as *const VS_FIXEDFILEINFO).read_unaligned();
        Some(((i.dwFileVersionMS >> 16) as u16, i.dwFileVersionMS as u16, (i.dwFileVersionLS >> 16) as u16))
    }
}

fn uninstall() -> Option<()> {
    if replaced() {
        let k = Key::write(HKEY_LOCAL_MACHINE, OPTIONS)?;
        match k.text(BEFORE) {
            Some(old) => {
                k.set_text("Debugger", &old);
                k.remove(BEFORE);
            }
            None => k.remove("Debugger"),
        }
        let empty = k.names().is_empty() && k.keys().is_empty();
        drop(k);
        if empty {
            let _ = unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, &HSTRING::from(OPTIONS)) };
        }
    }
    let file = helper()?;
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(file.parent()?); // удалится, только если пустая
    (!replaced()).then_some(())
}

const CALL: PCWSTR = w!("Local\\OstrovokTasks");
const ANSWER: PCWSTR = w!("Local\\OstrovokTasksShown");
const REAL: PCWSTR = w!("Local\\OstrovokTasksReal");

/// Нас запустили вместо диспетчера Windows. Наш уже открыт: выводим его вперёд, нет: просим островок открыть.
/// Островок закрыт или не отвечает три секунды: открываем настоящий, без диспетчера человек остаться не должен.
fn instead() {
    unsafe {
        // в нашем диспетчере нажали «Диспетчер Windows»: нужен именно он
        if let Ok(real) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, REAL) {
            if WaitForSingleObject(real, 0) == WAIT_OBJECT_0 {
                return original(&keys());
            }
        }
        // зависшее окно не отвечает: тогда дальше, к островку и к настоящему
        if FindWindowW(w!("OstrovokManager"), None).is_ok_and(|h| SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None).0 != 0) && manage::open() {
            return;
        }
        let ask = || {
            let (call, answer) = (OpenEventW(EVENT_MODIFY_STATE, false, CALL).ok()?, OpenEventW(SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE, false, ANSWER).ok()?);
            // мог остаться от окна, которое открыли из дока: тогда его никто не ждал
            let _ = ResetEvent(answer);
            let mut pid = 0;
            GetWindowThreadProcessId(FindWindowW(w!("Window Class"), w!("Островок")).ok()?, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            SetEvent(call).ok()?;
            (WaitForSingleObject(answer, 3000) == WAIT_OBJECT_0).then_some(())
        };
        if ask().is_none() {
            original(&keys());
        }
    }
}

/// Ключи, с которыми вызвали диспетчер Windows: первым после `--taskmgr` стоит путь к нему самому.
fn keys() -> Vec<String> {
    std::env::args().skip(3).collect()
}

/// Настоящий диспетчер. Замена не действует на процесс, который запустили под отладкой, поэтому
/// запускаем его так и сразу отпускаем. Увидев, что прав администратора нет, он запускает себя заново уже с ними,
/// и помощник вызывается второй раз. Папку спрашиваем у системы: переменную среды мог подменить кто угодно.
fn original(keys: &[String]) {
    let mut dir = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    let real = String::from_utf16_lossy(&dir[..n]) + "\\Taskmgr.exe";
    // островок работает без прав администратора и просит столько же: иначе Windows не даст запустить
    let child = std::process::Command::new(real).args(keys).env("__COMPAT_LAYER", "RunAsInvoker").env("_NO_DEBUG_HEAP", "1").creation_flags(DEBUG_ONLY_THIS_PROCESS.0).spawn();
    if let Ok(c) = child {
        unsafe {
            let _ = DebugSetProcessKillOnExit(false);
            let _ = DebugActiveProcessStop(c.id());
        }
    }
}

/// Диспетчер Windows по просьбе из нашего. Отдельным процессом: наше окно могут закрыть сразу после нажатия.
pub fn real() {
    let Ok(exe) = std::env::current_exe() else { return };
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let _ = std::process::Command::new(exe).arg("--real").spawn();
}

/// `--real`: если стоит замена, помощник увидит отметку и пропустит настоящий, причём дважды (см. `original`),
/// поэтому сама она не гаснет. Живёт она вместе с этим процессом: через 5 секунд вызов снова наш.
fn pass() {
    unsafe {
        let mark = CreateEventW(None, true, false, REAL).ok().filter(|_| replaced());
        if let Some(m) = mark {
            let _ = SetEvent(m);
        }
        ShellExecuteW(None, w!("open"), &HSTRING::from(crate::sys::windows() + "\\System32\\taskmgr.exe"), None, None, SW_SHOWNORMAL);
        std::thread::sleep(std::time::Duration::from_secs(5));
        if let Some(m) = mark {
            let _ = ResetEvent(m);
        }
    }
}

/// Ждёт в островке, когда диспетчер Windows попросят открыть, и открывает наш.
pub fn watch() {
    unsafe {
        let (Ok(call), Ok(_answer)) = (CreateEventW(None, false, false, CALL), CreateEventW(None, false, false, ANSWER)) else { return };
        while WaitForSingleObject(call, INFINITE) == WAIT_OBJECT_0 {
            if parts::on(parts::Part::Tasks) {
                manage::open();
            } else {
                // наш убрали: помощник пусть не ждёт, откроется настоящий
                shown();
                real();
            }
        }
    }
}

/// Наш диспетчер на экране: помощник может закрываться.
pub fn shown() {
    unsafe {
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, ANSWER) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        let is = |c: &str, exe: &str, rest: &str| assert_eq!(split(c), (exe.to_string(), rest.to_string()));
        is("\"C:\\Program Files\\A\\a.exe\" -min", "C:\\Program Files\\A\\a.exe", "-min");
        is("C:\\Program Files\\Нет такой\\a.exe /q x", "C:\\Program Files\\Нет такой\\a.exe", "/q x");
        is("notepad", "notepad", "");
        is("ping 127.0.0.1", "ping", "127.0.0.1");
        assert_eq!(unhex(&hex("lm-run|Имя \"в кавычках\"")), "lm-run|Имя \"в кавычках\"");
    }

    #[test]
    fn marks() {
        assert!(enabled(None) && enabled(Some(vec![2, 0])) && enabled(Some(vec![6])) && enabled(Some(vec![])));
        assert!(!enabled(Some(vec![3, 0])) && !enabled(Some(vec![7])));
    }
}
