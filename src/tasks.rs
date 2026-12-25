//! Диспетчер задач: что запущено, сколько берёт, и завершение по просьбе человека.
//! Поток живёт, только пока открыто окно диспетчера, и отдыхает, пока оно свёрнуто.
use crate::{sensors, start, startup, sys};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Куда уходят ответы: окну, которое их показывает.
pub type Tell = Arc<dyn Fn(Value) + Send + Sync>;

pub enum Cmd {
    /// Окно снова на виду: свежие цифры нужны сразу.
    Now,
    /// Номер процесса и время его запуска: номер мог достаться уже другой программе.
    End(Vec<(u32, i64)>),
    Reveal(String),
    /// Список автозагрузки.
    Boot,
    /// Включить или выключить запись автозагрузки.
    Mark(String, bool),
    /// Открывать наш диспетчер вместо диспетчера Windows.
    Replace(bool),
    /// Завершить то же самое, но с правами администратора.
    Force(Vec<(u32, i64)>),
    /// Открыть островок снова: его закрыли отсюда же.
    Wake,
}

/// Дело, которое может ждать человека (разрешение администратора): список процессов на это время не замирает.
fn aside(tell: &Tell, f: impl FnOnce(&Tell) + Send + 'static) {
    let tell = tell.clone();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        f(&tell);
    });
}

/// Показывает файл в его папке.
fn reveal(path: &str) {
    let args = HSTRING::from(format!("/select,\"{path}\""));
    unsafe { ShellExecuteW(None, w!("open"), &sys::explorer(), &args, None, SW_SHOWNORMAL) };
}

/// Начало SYSTEM_PROCESS_INFORMATION: в открытых заголовках часть полей названа Reserved.
#[repr(C)]
struct Raw {
    next: u32,
    threads: u32,
    private: i64,
    faults: u32,
    peak_threads: u32,
    cycles: u64,
    created: i64,
    user: i64,
    kernel: i64,
    name: UNICODE_STRING,
    priority: i32,
    pid: usize,
    parent: usize,
    handles: u32,
    session: u32,
    key: usize,
    peak_virtual: usize,
    virtual_size: usize,
    page_faults: u32,
    peak_set: usize,
    set: usize,
    quota: [usize; 4],
    pagefile: usize,
    peak_pagefile: usize,
    private_pages: usize,
    ops: [i64; 3],
    read: i64,
    written: i64,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: i32, out: *mut c_void, len: u32, need: *mut u32) -> i32;
}

/// Полный путь процесса, который нас к себе не пускает: запущен от другого пользователя или системой.
#[repr(C)]
struct Image {
    pid: usize,
    name: UNICODE_STRING,
}

fn image(pid: u32) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut q = Image { pid: pid as usize, name: UNICODE_STRING { Length: 0, MaximumLength: 2048, Buffer: PWSTR(buf.as_mut_ptr()) } };
    let r = unsafe { NtQuerySystemInformation(88, &mut q as *mut _ as _, size_of::<Image>() as u32, std::ptr::null_mut()) };
    let full = String::from_utf16_lossy(&buf[..q.name.Length as usize / 2]);
    if r < 0 || full.is_empty() {
        return None;
    }
    // «\Device\HarddiskVolume5\Happ\Happ.exe» -> «D:\Happ\Happ.exe»
    ('A'..='Z').find_map(|d| {
        let mut to = [0u16; 512];
        let n = unsafe { QueryDosDeviceW(&HSTRING::from(format!("{d}:")), Some(&mut to)) } as usize;
        let device = String::from_utf16_lossy(&to[..to.iter().position(|&c| c == 0).unwrap_or(0).min(n)]);
        full.strip_prefix(&device).filter(|rest| !device.is_empty() && rest.starts_with('\\')).map(|rest| format!("{d}:{rest}"))
    })
}

/// Пути программ, которые запустили этот процесс, от ближайшей.
pub fn parents(pid: u32) -> Vec<String> {
    let all: HashMap<u32, (u32, i64)> = processes().into_iter().map(|p| (p.pid, (p.parent, p.created))).collect();
    let (mut out, mut at) = (Vec::new(), pid);
    while let Some((parent, born)) = all.get(&at).copied().filter(|_| out.len() < 4) {
        // номер закрывшегося родителя мог достаться чужому процессу, он моложе
        if all.get(&parent).is_none_or(|p| p.1 > born) {
            break;
        }
        let Some(p) = path(parent) else { break };
        out.push(p);
        at = parent;
    }
    out
}

pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub created: i64,
    time: i64,
    memory: i64,
    io: i64,
    threads: u32,
    pub name: String,
}

/// Все процессы одним запросом: прав на каждый из них для этого не нужно.
pub fn processes() -> Vec<Proc> {
    let mut buf: Vec<u64> = vec![0; 1 << 17];
    loop {
        let mut need = 0;
        let r = unsafe { NtQuerySystemInformation(5, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut need) };
        if r == STATUS_INFO_LENGTH_MISMATCH.0 && buf.len() < 1 << 23 {
            buf = vec![0; (need as usize / 8 + 8192).max(buf.len() * 2)];
        } else if r < 0 {
            return Vec::new();
        } else {
            break;
        }
    }
    let mut out = Vec::new();
    let mut at = buf.as_ptr() as *const u8;
    loop {
        // имя лежит в том же буфере
        let r = unsafe { (at as *const Raw).read_unaligned() };
        if r.pid != 0 {
            let name = if r.name.Buffer.is_null() { String::new() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(r.name.Buffer.0, r.name.Length as usize / 2) }) };
            let name = if r.pid == 4 { "System".into() } else { name };
            out.push(Proc { pid: r.pid as u32, parent: r.parent as u32, created: r.created, time: r.user + r.kernel, memory: r.private, io: r.read + r.written, threads: r.threads, name });
        }
        if r.next == 0 {
            return out;
        }
        at = unsafe { at.add(r.next as usize) };
    }
}

pub fn path(pid: u32) -> Option<String> {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return image(pid) };
        let mut name = vec![0u16; 1024];
        let mut n = name.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&name[..n as usize]))
    }
}

/// Название из свойств файла: «Google Chrome», а не «chrome.exe».
pub fn describe(path: &str) -> Option<String> {
    let file = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr() as _).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(data.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut n).as_bool() || n < 4 {
            return None;
        }
        let lang = *(p as *const [u16; 2]);
        let key = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang[0], lang[1]));
        if !VerQueryValueW(data.as_ptr() as _, &key, &mut p, &mut n).as_bool() || n < 2 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize));
        // длина в файле бывает больше самой строки, дальше идут уже другие поля
        Some(text.split('\0').next().unwrap_or("").trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// Без этих процессов Windows не работает: завершить их диспетчер не предлагает.
const VITAL: [&str; 17] = [
    "system", "registry", "secure system", "memory compression", "memcompression", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe",
    "lsaiso.exe", "fontdrvhost.exe", "dwm.exe", "svchost.exe", "sihost.exe", "explorer.exe",
];

/// Окна, которым надо дать закрыться самим: островок вернёт панель Windows и яркость, проводник докопирует файлы.
const POLITE: [PCWSTR; 2] = [w!("Window Class"), w!("OstrovokFiles")];

/// Попросить закрыться окна класса `class` у процесса `pid`. Возвращает, было ли что просить.
fn bow(pid: u32, class: PCWSTR) -> bool {
    let (mut last, mut any) = (None, false);
    while let Ok(h) = unsafe { FindWindowExW(None, last, class, None) } {
        let mut own = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut own)) };
        any |= own == pid && unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok();
        last = Some(h);
    }
    any
}

/// Закрыть сам островок (`list`: его процессы, кроме этого). Возвращает, был ли среди них главный.
fn shut(list: &[(u32, HANDLE)]) -> bool {
    let [mains, files] = POLITE.map(|c| list.iter().map(|p| bow(p.0, c)).collect::<Vec<_>>());
    let until = Instant::now() + Duration::from_secs(4);
    let mut mend = false;
    // главный первым: его обои и датчики закрываются следом за ним сами
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by_key(|n| !mains[*n]);
    for n in order {
        let asked = mains.contains(&true) || files[n];
        let left = if asked { until.saturating_duration_since(Instant::now()).max(Duration::from_millis(300)) } else { Duration::ZERO };
        unsafe {
            if WaitForSingleObject(list[n].1, left.as_millis() as u32) != WAIT_OBJECT_0 && !files[n] {
                let _ = TerminateProcess(list[n].1, 1);
                mend |= mains[n];
            }
        }
    }
    if mend {
        // завис и сам за собой не прибрал
        let _ = std::env::current_exe().map(|exe| std::process::Command::new(exe).arg("--mend").spawn());
    }
    mains.contains(&true)
}

/// Завершить процессы. Возвращает, сколько закрыли, скольким не вышло и закрыли ли при этом сам островок.
pub fn end(list: &[(u32, i64)]) -> (u32, u32, bool) {
    let (me, mut own) = (std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default(), Vec::new());
    let (mut done, mut denied) = (0, 0);
    let now: HashMap<u32, (i64, String)> = processes().into_iter().map(|p| (p.pid, (p.created, p.name.to_lowercase()))).collect();
    for (pid, created) in list {
        // уже закрылся сам, номер занял другой, или без него Windows не работает
        let Some((at, name)) = now.get(pid) else { continue };
        if at != created {
            continue;
        }
        // диспетчер остаётся: в нём и увидят, что островок закрылся
        if *pid == std::process::id() {
            continue;
        }
        if VITAL.contains(&name.as_str()) {
            denied += 1;
            continue;
        }
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, *pid) else {
                denied += 1;
                continue;
            };
            if !me.is_empty() && path(*pid).is_some_and(|p| p.to_lowercase() == me) {
                own.push((*pid, p));
                done += 1;
                continue;
            }
            let mut critical = BOOL(0);
            let _ = IsProcessCritical(p, &mut critical);
            if !critical.as_bool() && TerminateProcess(p, 1).is_ok() {
                done += 1;
            } else {
                denied += 1;
            }
            let _ = CloseHandle(p);
        }
    }
    let gone = !own.is_empty() && shut(&own);
    for p in own {
        let _ = unsafe { CloseHandle(p.1) };
    }
    (done, denied, gone)
}

/// У каких процессов есть окна. Приложения магазина рисует общая рамка, их процесс внутри неё.
fn windowed() -> HashSet<u32> {
    start::windows()
        .into_iter()
        .map(|(h, _)| unsafe {
            let inner = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null());
            let mut pid = 0;
            GetWindowThreadProcessId(inner.unwrap_or(h), Some(&mut pid));
            pid
        })
        .collect()
}

#[derive(Default)]
struct Totals {
    idle: u64,
    busy: u64,
    net: (u64, u64),
    disk: Option<(i64, i64, i64, i64)>,
}

/// Счётчики системного диска: прочитано, записано, простой, время запроса.
fn disk(h: HANDLE) -> Option<(i64, i64, i64, i64)> {
    let mut out = [0i64; 16];
    let mut n = 0;
    const IOCTL_DISK_PERFORMANCE: u32 = 0x70020;
    unsafe { DeviceIoControl(h, IOCTL_DISK_PERFORMANCE, None, 0, Some(out.as_mut_ptr() as _), 128, Some(&mut n), None) }.ok()?;
    // BytesRead, BytesWritten, ReadTime, WriteTime, IdleTime, четыре u32, QueryTime
    Some((out[0], out[1], out[4], out[7]))
}

fn net() -> (u64, u64) {
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIfTable2(&mut t).0 != 0 {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // только настоящие адаптеры: виртуальные посчитали бы то же самое второй раз
        let sum = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0).fold((0, 0), |a, r| (a.0 + r.InOctets, a.1 + r.OutOctets));
        FreeMibTable(t as _);
        sum
    }
}

fn totals(drive: Option<HANDLE>) -> Totals {
    let (mut idle, mut kernel, mut user) = Default::default();
    let n = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    Totals { idle: n(idle), busy: n(kernel) + n(user), net: net(), disk: drive.and_then(disk) }
}

fn cpu_name() -> String {
    let mut buf = [0u16; 128];
    let mut n = 256;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("ProcessorNameString"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut n)) };
    if r.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0').split_whitespace().collect::<Vec<_>>().join(" ")
}


/// Что известно о программе, пока открыто окно.
struct About {
    key: String,
    name: String,
    /// Названием пока стоит имя файла.
    rough: bool,
}

#[derive(Default)]
struct Group {
    name: String,
    window: bool,
    system: bool,
    vital: bool,
    /// Среди процессов есть этот самый диспетчер.
    own: bool,
    cpu: f64,
    memory: i64,
    io: f64,
    list: Vec<Value>,
}

/// Программы, о которых уже спрашивали у Windows.
#[derive(Default)]
struct Known {
    names: HashMap<String, String>,
    by: HashMap<(u32, i64), About>,
}

impl Known {
    /// Узнаёт программы, которых ещё не видел: сначала с окнами. Название лежит внутри exe, и на медленном диске
    /// их чтение тянется секунду. После `until` берём имя файла, а название дочитываем в следующий раз.
    fn meet(&mut self, all: &[Proc], open: &HashSet<u32>, until: Instant) {
        let Known { names, by } = self;
        let (front, rest): (Vec<_>, Vec<_>) = all.iter().partition(|p| open.contains(&p.pid));
        for p in front.into_iter().chain(rest) {
            let id = (p.pid, p.created);
            if by.get(&id).is_some_and(|a| !a.rough) {
                continue;
            }
            let key = by.remove(&id).map(|a| a.key).or_else(|| path(p.pid)).unwrap_or_default();
            let short = p.name.trim_end_matches(".exe").to_string();
            let (name, rough) = if !key.contains('\\') {
                (short, false)
            } else if let Some(n) = names.get(&key) {
                (n.clone(), false)
            } else if Instant::now() < until {
                let n = describe(&key).unwrap_or(short);
                names.insert(key.clone(), n.clone());
                (n, false)
            } else {
                (short, true)
            };
            by.insert(id, About { key: if key.is_empty() { p.name.clone() } else { key }, name, rough });
        }
    }
}

type Counted = HashMap<(u32, i64), (i64, i64)>;

fn counted(all: &[Proc]) -> Counted {
    all.iter().map(|p| ((p.pid, p.created), (p.time, p.io))).collect()
}

pub fn watch(tell: Tell, commands: Receiver<Cmd>, window: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let windir = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase() + "\\";
    // драйвер видеокарты просыпается дольше всего остального: список его не ждёт
    let mut waking = Some(std::thread::spawn(sensors::Gpu::new));
    let mut card = None;
    let drive = unsafe { CreateFileW(w!("\\\\.\\PhysicalDrive0"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let mut known = Known::default();
    let (mut before, mut at) = (totals(drive), Instant::now());
    startup::OWNER.store(window, std::sync::atomic::Ordering::Relaxed);
    // первый замер нужен как точка отсчёта. Пока узнаём названия программ, набегает нагрузка для второго
    let first = processes();
    let mut last = counted(&first);
    tell(json!({"t": "about", "cpu": cpu_name(), "cores": cores, "ours": startup::replaced(), "old": startup::stale()}));
    // список должен появиться вместе с окном, а не после последнего названия
    let soon = at + Duration::from_millis(300);
    known.meet(&first, &windowed(), soon);
    let (mut next, mut turn) = (at + Duration::from_millis(200), 0);
    loop {
        let wait = next.saturating_duration_since(Instant::now());
        match commands.recv_timeout(wait) {
            Ok(Cmd::Now) => {
                // слишком частые замеры врут: нагрузка считается за промежуток
                next = next.min(at + Duration::from_millis(300));
                continue;
            }
            Ok(Cmd::End(list)) => {
                // сам островок закрывается не мгновенно, списку его ждать незачем
                aside(&tell, move |tell| {
                    let (done, denied, own) = end(&list);
                    tell(json!({"t": "end", "done": done, "denied": denied, "own": own}));
                });
                next = Instant::now() + Duration::from_millis(250);
                continue;
            }
            Ok(Cmd::Wake) => {
                let _ = std::env::current_exe().map(|exe| std::process::Command::new(exe).spawn());
                continue;
            }
            Ok(Cmd::Reveal(key)) => {
                aside(&tell, move |_| reveal(&key));
                continue;
            }
            Ok(Cmd::Boot) => {
                aside(&tell, |tell| tell(startup::view(&startup::list())));
                continue;
            }
            Ok(Cmd::Mark(id, on)) => {
                aside(&tell, move |tell| tell(json!({"t": "mark", "id": id, "on": on, "ok": startup::set(&id, on)})));
                continue;
            }
            Ok(Cmd::Replace(on)) => {
                aside(&tell, move |tell| {
                    startup::replace(on);
                    tell(json!({"t": "ours", "want": on, "on": startup::replaced()}));
                });
                continue;
            }
            Ok(Cmd::Force(list)) => {
                aside(&tell, move |tell| tell(json!({"t": "force", "ok": startup::end(&list)})));
                next = Instant::now() + Duration::from_millis(1000);
                continue;
            }
            // окно закрылось
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(d) = drive {
                    let _ = unsafe { CloseHandle(d) };
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => {
                turn += 1;
                next = Instant::now() + Duration::from_millis(if turn == 1 { 500 } else { 1000 });
            }
        }
        if waking.as_ref().is_some_and(|w| w.is_finished()) {
            card = waking.take().map(|w| sensors::Video::with(w.join().ok().flatten()));
        }
        // свёрнутому окну цифры не нужны
        if unsafe { IsIconic(HWND(window as _)) }.as_bool() {
            continue;
        }
        let all = processes();
        let now = totals(drive);
        let spent = at.elapsed().as_secs_f64().max(0.05);
        at = Instant::now();
        let by: HashMap<u32, usize> = all.iter().enumerate().map(|(n, p)| (p.pid, n)).collect();
        let open = windowed();
        known.meet(&all, &open, if turn == 1 { soon } else { at + Duration::from_millis(250) });
        known.by.retain(|k, _| by.get(&k.0).is_some_and(|n| all[*n].created == k.1));
        let mut groups: HashMap<String, Group> = HashMap::new();
        for p in &all {
            // страницы WebView2 показываем у программы, которая их открыла
            let mut host = p;
            for _ in 0..6 {
                if !host.name.eq_ignore_ascii_case("msedgewebview2.exe") {
                    break;
                }
                match by.get(&host.parent).map(|n| &all[*n]).filter(|h| h.created <= host.created) {
                    Some(h) => host = h,
                    None => break,
                }
            }
            let Some(about) = known.by.get(&(host.pid, host.created)) else { continue };
            let (cpu, io) = last.get(&(p.pid, p.created)).map_or((0.0, 0.0), |l| {
                (((p.time - l.0) as f64 / 1e7 / spent / cores * 100.0).clamp(0.0, 100.0), ((p.io - l.1) as f64 / spent).max(0.0))
            });
            let g = groups.entry(about.key.to_lowercase()).or_default();
            if g.list.is_empty() {
                g.name = about.name.clone();
                g.system = about.key.to_lowercase().starts_with(&windir) || !about.key.contains('\\');
            }
            g.window |= open.contains(&p.pid);
            g.vital |= VITAL.contains(&p.name.to_lowercase().as_str());
            g.own |= p.pid == std::process::id();
            g.cpu += cpu;
            g.memory += p.memory;
            g.io += io;
            g.list.push(json!([p.pid, p.created.to_string(), p.name, (cpu * 10.0).round() / 10.0, p.memory, io as u64]));
        }
        let keys: HashMap<String, &String> = known.by.values().map(|a| (a.key.to_lowercase(), &a.key)).collect();
        let rows: Vec<Value> = groups
            .into_iter()
            .map(|(k, g)| json!({"k": keys.get(&k), "n": g.name, "w": g.window, "s": g.system, "v": g.vital, "o": g.own, "c": (g.cpu * 10.0).round() / 10.0, "m": g.memory, "d": g.io as u64, "p": g.list}))
            .collect();
        let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut mem) };
        let passed = now.busy.saturating_sub(before.busy).max(1);
        let idle = now.idle.saturating_sub(before.idle).min(passed);
        let rate = |a: u64, b: u64| (a.saturating_sub(b) as f64 / spent) as u64;
        let disk = now.disk.zip(before.disk).map(|(n, b)| {
            let quiet = (n.2 - b.2) as f64 / (n.3 - b.3).max(1) as f64;
            json!({"read": rate(n.0 as u64, b.0 as u64), "write": rate(n.1 as u64, b.1 as u64), "busy": ((1.0 - quiet) * 100.0).clamp(0.0, 100.0).round()})
        });
        let v = json!({
            "t": "list", "rows": rows,
            "cpu": 100.0 - (idle as f64 * 1000.0 / passed as f64).round() / 10.0,
            "ram": [mem.ullTotalPhys - mem.ullAvailPhys, mem.ullTotalPhys], "disk": disk,
            "net": [rate(now.net.0, before.net.0), rate(now.net.1, before.net.1)],
            "gpu": card.as_mut().map(sensors::read), "wait": waking.is_some(),
            "count": all.len(), "threads": all.iter().map(|p| p.threads as u64).sum::<u64>(), "up": unsafe { GetTickCount64() } / 1000,
        });
        last = counted(&all);
        before = now;
        tell(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_process() {
        // поля структуры стоят на своих местах: находим себя и сверяем с тем, что говорит Windows
        let me = processes().into_iter().find(|p| p.pid == std::process::id()).expect("me");
        assert!(me.name.to_lowercase().ends_with(".exe") && me.memory > 1 << 18 && me.time >= 0 && me.threads > 0);
        let (mut c, mut e, mut k, mut u) = Default::default();
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }.unwrap();
        assert_eq!(me.created, ((c.dwHighDateTime as i64) << 32) | c.dwLowDateTime as i64);
    }

    #[test]
    fn ends_only_the_right_one() {
        use std::os::windows::process::CommandExt;
        // без консоли: её окно мелькнуло бы у человека на экране и забрало клавиатуру у игры
        let mut child = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).spawn().unwrap();
        let p = processes().into_iter().find(|p| p.pid == child.id()).expect("child");
        assert_eq!(end(&[(p.pid, p.created + 1)]), (0, 0, false)); // номер тот же, а программа другая
        assert_eq!(end(&[(4, processes().iter().find(|p| p.pid == 4).unwrap().created)]), (0, 1, false)); // System не трогаем
        let me = processes().into_iter().find(|p| p.pid == std::process::id()).expect("me");
        assert_eq!(end(&[(me.pid, me.created)]), (0, 0, false)); // сами себя не закрываем
        assert!(child.try_wait().unwrap().is_none());
        assert_eq!(end(&[(p.pid, p.created)]), (1, 0, false));
        child.wait().unwrap();
    }
}
