//! Всё, что берём из Windows: курсор, батарея, нагрузка, громкость, уведомления, автозапуск.
use crate::{audio, parts, shelf, startup, Hit, Msg};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};
use tao::event_loop::EventLoopProxy;
use windows::core::{implement, w, Interface, Result, HSTRING, PCWSTR};
use windows::Foundation::Size;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamWithContentType};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

type Proxy = EventLoopProxy<Msg>;

fn ui(p: &Proxy, v: Value) {
    let _ = p.send_event(Msg::ToUi(v));
}

pub fn single_instance() -> bool {
    unsafe {
        // дескриптор намеренно не закрываем: он живёт, пока жива программа
        // отладочную копию можно запустить рядом с настоящей: OSTROVOK_SIDE=1 и своя папка в LOCALAPPDATA
        let side = if cfg!(debug_assertions) { std::env::var("OSTROVOK_SIDE").unwrap_or_default() } else { String::new() };
        // «--again»: нас запустил прежний островок после сбоя и ещё закрывается
        let until = Instant::now() + Duration::from_secs(if std::env::args().any(|a| a == "--again") { 15 } else { 0 });
        loop {
            let mutex = CreateMutexW(None, false, &HSTRING::from(format!("Local\\OstrovokIsland{side}")));
            let taken = GetLastError() == ERROR_ALREADY_EXISTS;
            let Ok(mutex) = mutex else { return false };
            if !taken {
                return true;
            }
            let _ = CloseHandle(mutex);
            if Instant::now() > until {
                return false;
            }
            sleep(Duration::from_millis(200));
        }
    }
}

/// Запись настроек целиком: рядом и потом на место. Погаснет свет посреди записи, останутся прежние.
pub fn keep(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    atomic_write(path, |f| std::io::Write::write_all(f, text.as_bytes()))
}

fn atomic_write(path: &std::path::Path, write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.{}.part", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let part = std::path::PathBuf::from(name);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
    let ready = write(&mut f).and_then(|_| f.sync_all());
    drop(f);
    let result = ready.and_then(|_| std::fs::rename(&part, path));
    if result.is_err() {
        let _ = std::fs::remove_file(part);
    }
    result
}

#[test]
fn interrupted_write() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("atomic-{}", std::process::id()));
    let p = dir.join("data.json");
    keep(&p, "old").unwrap();
    assert!(atomic_write(&p, |f| {
        f.write_all(b"partial")?;
        Err(std::io::Error::from_raw_os_error(112))
    }).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    keep(&p, "new").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"new");
    std::fs::remove_file(p).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

/// Прочитать свой файл. Его на миг держат антивирус и резервная копия, поэтому пробуем несколько раз.
/// `Ok(None)`: файла нет. Ошибка: он есть, но не дался, и писать поверх нельзя.
pub fn kept(path: &std::path::Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Ok(b) => return Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if tries == 10 => return Err(e),
            Err(_) => sleep(Duration::from_millis(50)),
        }
        tries += 1;
    }
}

/// Сам монитор на экране `name` («\\.\DISPLAY1»): модель и разъём. Номера экранов Windows после перезагрузки или нового
/// драйвера раздаёт иначе, а это имя остаётся. Пусто: Windows не сказала.
pub fn panel(name: &str) -> String {
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    const PATH: u32 = 1; // EDD_GET_DEVICE_INTERFACE_NAME
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    if !unsafe { EnumDisplayDevicesW(&HSTRING::from(name), 0, &mut d, PATH) }.as_bool() {
        return String::new();
    }
    let id = String::from_utf16_lossy(&d.DeviceID);
    id.trim_end_matches('\0').to_uppercase()
}

/// Который из подключённых экранов (номер и сам монитор) тот самый и точно ли это он. Монитор переткнули в другой разъём:
/// узнаём по модели, если такая одна. Монитор заменили: остаётся номер. Пустой `id`: прежние версии помнили только номер.
pub fn whose(name: &str, id: &str, all: &[(&str, &str)]) -> Option<(usize, bool)> {
    let named = all.iter().position(|s| s.0 == name && !name.is_empty());
    if id.is_empty() {
        return named.map(|n| (n, true));
    }
    let mut exact = (0..all.len()).filter(|n| all[*n].1 == id);
    if let Some(n) = exact.next() {
        if exact.next().is_some() {
            return named.filter(|i| all[*i].1 == id).map(|i| (i, false));
        }
        return Some((n, true));
    }
    let model = |id: &str| id.split('#').nth(1).map(String::from);
    let mut same = (0..all.len()).filter(|n| model(id).is_some() && model(all[*n].1) == model(id));
    same.next().filter(|_| same.next().is_none()).or(named).map(|n| (n, false))
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Ostrovok")
}

pub fn alert(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Островок"), MB_OK | MB_ICONWARNING) };
}

pub fn open(uri: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

/// Папка Windows по ответу самой Windows: переменную `SystemRoot` может подменить тот, кто нас запустил.
pub fn windows() -> String {
    let mut b = [0u16; 260];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut b)) } as usize;
    if n == 0 || n > b.len() { "C:\\Windows".into() } else { String::from_utf16_lossy(&b[..n]).trim_end_matches('\\').into() }
}

/// Проводник Windows полным путём. По одному имени Windows сначала ищет в текущей папке, а там может лежать чужой explorer.exe.
pub fn explorer() -> HSTRING {
    HSTRING::from(windows() + "\\explorer.exe")
}

/// Что прислали нашему окну через WM_COPYDATA. Прислать может любая программа, и длина без самих данных бывает тоже.
pub fn mail<'a>(d: &'a COPYDATASTRUCT) -> &'a [u8] {
    if d.lpData.is_null() || d.cbData == 0 { &[] } else { unsafe { std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize) } }
}

/// То же, если прислали текст.
pub fn letter(d: &COPYDATASTRUCT) -> String {
    String::from_utf16_lossy(&mail(d).chunks_exact(2).map(|b| u16::from_ne_bytes([b[0], b[1]])).collect::<Vec<_>>())
}

// ---------- курсор ----------

/// Прямо сейчас что-то перетаскивают: Windows показывает картинку под курсором в окне `SysDragImage`.
fn something_dragged() -> bool {
    unsafe {
        let mut h = HWND::default();
        while let Ok(next) = FindWindowExW(None, Some(h), w!("SysDragImage"), PCWSTR::null()) {
            if IsWindowVisible(next).as_bool() {
                return true;
            }
            h = next;
        }
    }
    false
}

/// Окно пропускает клики насквозь, пока курсор не окажется над самим островком.
pub fn watch_cursor(p: Proxy, area: Arc<Mutex<Hit>>) {
    let mut inside = false;
    // 0: ничего, 1: курсор с нажатой кнопкой над островком, 2: к островку несут файл
    let mut near = 0;
    let mut spread = Hit::default();
    // вкладка стала ниже прошлой: курсор остаётся «внутри», пока не выйдет за прежние границы
    let mut last = Hit::default();
    let mut held: Option<Hit> = None;
    let mut pace = Pace::default();
    loop {
        // под игрой островка на экране нет, и ловить нечего
        if crate::HIDDEN.load(Ordering::Relaxed) {
            held = None;
            if std::mem::take(&mut near) > 0 {
                shelf::catch(None);
                let _ = p.send_event(Msg::Near { catch: false, hint: false });
            }
            if std::mem::take(&mut inside) && p.send_event(Msg::Hover(false)).is_err() {
                return;
            }
            sleep(Duration::from_millis(400));
            continue;
        }
        let mut c = POINT::default();
        let mut far = 0;
        if !shelf::DRAGGING.load(Ordering::Relaxed) && unsafe { GetCursorPos(&mut c) }.is_ok() {
            let a = *area.lock().unwrap();
            far = away(c, &a);
            let within = |a: &Hit| c.x >= a.left && c.x < a.right && c.y >= a.top && c.y < a.bottom;
            let mut now = within(&a);
            if a != last {
                held = held.or((inside && !now).then_some(last));
                last = a;
            }
            held = held.filter(|h| !now && within(h) && crate::OPEN.load(Ordering::Relaxed));
            now |= held.is_some();
            // нажатую кнопку не прерываем: тянут громкость или перетаскивают чужое окно
            let pressed = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            // файл несут к островку: раскрываемся заранее, чтобы в него было легко попасть
            let close = c.x >= a.left - 90 && c.x < a.right + 90 && c.y >= a.top && c.y < a.bottom + 60;
            // без полки класть файлы некуда, и ловушку не ставим
            let carried = match pressed && !inside && parts::on(parts::Part::Shelf) {
                true if close && (near == 2 || something_dragged()) => 2,
                // картинки может и не быть. Окном, которое двигает мышь, мы не мешаем: оно держит её само
                true if now => 1,
                _ => 0,
            };
            if carried != near {
                if near > 0 && !pressed {
                    // кнопку отпустили: даём Windows отдать файл окну, пока оно не прозрачное
                    sleep(Duration::from_millis(250));
                }
                near = carried;
                shelf::catch((near > 0).then_some(a));
                spread = a;
                if p.send_event(Msg::Near { catch: near > 0, hint: near == 2 }).is_err() {
                    return;
                }
            }
            // островок под файлом растёт, ловушка растёт вместе с ним
            if near > 0 && spread != a {
                shelf::catch(Some(a));
                spread = a;
            }
            if now != inside && !pressed {
                inside = now;
                if p.send_event(Msg::Hover(now)).is_err() {
                    return;
                }
            }
        }
        pace.rest(c, 25, far);
    }
}

/// Сколько точек от курсора до этого места, внутри ноль.
pub fn away(c: POINT, a: &Hit) -> i32 {
    let side = |v: i32, from: i32, to: i32| (from - v).max(v - to).max(0);
    side(c.x, a.left, a.right).max(side(c.y, a.top, a.bottom))
}

/// Через сколько миллисекунд взглянуть на курсор снова: `still` взглядов подряд он на месте, до нас ему `far` точек.
/// Мышь оставили надолго и далеко: разогнаться и доехать она всё равно успеет не раньше, чем мы это заметим.
fn nap(still: u32, ms: u64, far: i32) -> u64 {
    match still {
        0..=40 => ms,
        41..=180 => 70,
        _ if far < 300 => 70,
        _ => 140,
    }
}

/// Пока мышь лежит, спрашивать её часто незачем.
#[derive(Default)]
pub struct Pace {
    last: POINT,
    still: u32,
}

impl Pace {
    pub fn rest(&mut self, c: POINT, ms: u64, far: i32) {
        self.still = if c == self.last { self.still.saturating_add(1) } else { 0 };
        self.last = c;
        sleep(Duration::from_millis(nap(self.still, ms, far)));
    }
}

// ---------- система ----------

/// Выключатель, которого можно дождаться: пока он выключен, поток спит и не просыпается вхолостую.
pub struct Flag(Mutex<bool>, Condvar);

impl Flag {
    pub const fn new() -> Flag {
        Flag(Mutex::new(false), Condvar::new())
    }
    pub fn set(&self, on: bool) {
        *self.0.lock().unwrap() = on;
        self.1.notify_all();
    }
    pub fn get(&self) -> bool {
        *self.0.lock().unwrap()
    }
    /// Дождаться включения. Ответ «нет»: время вышло.
    pub fn wait(&self, most: Option<Duration>) -> bool {
        let on = self.0.lock().unwrap();
        match most {
            Some(t) => *self.1.wait_timeout_while(on, t, |on| !*on).unwrap().0,
            None => *self.1.wait_while(on, |on| !*on).unwrap(),
        }
    }
}

fn cpu_times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    let n = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    (n(idle), n(kernel) + n(user)) // время ядра уже включает простой
}

pub fn ram() -> u32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    m.dwMemoryLoad
}

/// (процент, если батарея есть; подключено ли питание)
pub fn battery() -> (Option<u8>, bool) {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return (None, false);
    }
    let present = s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100;
    (present.then_some(s.BatteryLifePercent), s.ACLineStatus == 1)
}

/// Накладка, сквозь которую мышь проходит насквозь: подсветка записи или управления экраном. Активной она бывает,
/// а игрой нет: без мыши не играют.
pub fn film(w: HWND) -> bool {
    let both = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0;
    unsafe { GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & both == both }
}

/// Активное окно закрывает весь свой монитор.
fn foreground_covers_monitor() -> bool {
    covers_monitor(unsafe { GetForegroundWindow() })
}

/// Рабочий стол и то, что Проводник рисует во весь экран сам. После «Свернуть всё» впереди бывает не Progman, а отдельное
/// окно WorkerW размером с экран (Windows 10 и 11 до 24H2): его принимали за игру, и островок с доком пропадали до Alt + Tab.
fn desk(w: HWND) -> bool {
    let (mut own, mut shell) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(w, Some(&mut own));
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
    }
    scenery(&crate::log::class(w), own != 0 && own == shell)
}

/// `shell`: окно принадлежит самой оболочке. Папку, открытую клавишей F11 на весь экран, видно должно быть целиком.
fn scenery(class: &str, shell: bool) -> bool {
    // окно карточек занимает почти весь экран, но лежит на самом столе
    matches!(class, "Progman" | "WorkerW" | "OstrovokWid" | "OstrovokPal") || shell && class != "CabinetWClass"
}

fn covers_monitor(w: HWND) -> bool {
    unsafe {
        if w.is_invalid() || w == GetShellWindow() || desk(w) || film(w) {
            return false;
        }
        // обычное окно, развёрнутое кнопкой: без панели Windows оно тоже занимает весь экран, но это не игра
        if IsZoomed(w).as_bool() && GetWindowLongPtrW(w, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 {
            return false;
        }
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let ok = GetWindowRect(w, &mut r).is_ok()
            && GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
        let s = m.rcMonitor;
        ok && r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
}

pub fn fullscreen() -> bool {
    // проверки за краем экрана идут и тогда, когда человек играет. Вместо 1 бывает путь: пока там лежит файл, игра «идёт»
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var_os("OSTROVOK_NOGAME") {
        return v != "1" && std::path::Path::new(&v).exists();
    }
    match unsafe { SHQueryUserNotificationState() } {
        Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) => true,
        // «занято» Windows сообщает и из-за прозрачных оверлеев, поэтому проверяем активное окно
        Ok(QUNS_BUSY) => foreground_covers_monitor(),
        _ => false,
    }
}

/// Левый верхний угол экрана, где окно. Если его не узнать, то главного: у него угол всегда 0, 0.
fn corner(w: HWND) -> (i32, i32) {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if w.is_invalid() || !GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
            return (0, 0);
        }
    }
    (m.rcMonitor.left, m.rcMonitor.top)
}

fn screen() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// Игру только что свернули, не дожидаясь этого потока: место островка сказать заново, что бы ни говорили раньше.
pub static AGAIN: AtomicBool = AtomicBool::new(false);

pub fn watch_system(p: Proxy) {
    let mut before = cpu_times();
    let mut game: Option<isize> = None;
    let mut busy = None;
    let mut sent = Value::Null;
    let mut games = crate::game::Games::new();
    let mut full = None;
    loop {
        sleep(Duration::from_millis(1000));
        let now = cpu_times();
        let total = now.1.saturating_sub(before.1).max(1);
        let idle = now.0.saturating_sub(before.0).min(total);
        before = now;
        let (batt, ac) = battery();
        let v = json!({"t": "sys", "cpu": 100 - idle * 100 / total, "ram": ram(), "batt": batt, "ac": ac});
        // свёрнутый островок мелкие изменения всё равно не показывает, а под игрой не показывает ничего
        let far = |k: &str| (v[k].as_f64().unwrap_or(-9.0) - sent[k].as_f64().unwrap_or(-9.0)).abs() > 2.0;
        let worth = crate::OPEN.load(Ordering::Relaxed) || far("cpu") || far("ram") || v["batt"] != sent["batt"] || v["ac"] != sent["ac"];
        if v != sent && worth && !crate::HIDDEN.load(Ordering::Relaxed) {
            ui(&p, v.clone());
            sent = v;
        }
        // Игра занимает свой экран, пока открыта на нём целиком, даже если человек щёлкнул на соседнем.
        // Когда экран один, всё проще: ушёл из игры, значит островок снова нужен.
        let whole = fullscreen();
        if full.replace(whole) != Some(whole) {
            crate::start::full(whole);
        }
        game = if whole {
            Some(unsafe { GetForegroundWindow() }.0 as isize)
        } else {
            game.filter(|g| unsafe {
                let w = HWND(*g as _);
                GetSystemMetrics(SM_CMONITORS) > 1 && IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() && covers_monitor(w)
            })
        };
        games.turn(game.map(|g| HWND(g as _)), &p);
        let now = game.map(|g| corner(HWND(g as _)));
        if AGAIN.swap(false, Ordering::Relaxed) || now != busy {
            busy = now;
            let _ = p.send_event(Msg::Game(now));
        }
        // разрешение, масштаб и главный экран меняются в несколько шагов, поэтому сверяем место каждый раз
        let _ = p.send_event(Msg::Reposition);
    }
}

// ---------- громкость ----------

fn endpoint<T: Interface>() -> Result<T> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // на потоке окна COM уже включён, это не ошибка
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

fn read_volume(e: &IAudioEndpointVolume) -> Result<(i32, bool)> {
    unsafe { Ok(((e.GetMasterVolumeLevelScalar()? * 100.0).round() as i32, e.GetMute()?.as_bool())) }
}

pub fn set_volume(v: f32) {
    if let Ok(e) = endpoint::<IAudioEndpointVolume>() {
        unsafe {
            let _ = e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
            let _ = e.SetMute(false, std::ptr::null());
        }
    }
}

pub fn set_mute(on: bool) {
    if let Ok(e) = endpoint::<IAudioEndpointVolume>() {
        unsafe {
            let _ = e.SetMute(on, std::ptr::null());
        }
    }
}

/// Windows сама сообщает, что громкость сменилась: отвечаем сразу и ничего не опрашиваем.
#[implement(IAudioEndpointVolumeCallback)]
struct Volume(Sender<audio::Change>);

#[allow(non_snake_case)]
impl IAudioEndpointVolumeCallback_Impl for Volume_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(audio::Change::Volume);
        Ok(())
    }
}

pub fn watch_volume(p: Proxy) {
    let mut last = None;
    let (tx, changes) = std::sync::mpsc::channel();
    let heard: IAudioEndpointVolumeCallback = Volume(tx.clone()).into();
    let listen = || {
        let d: Option<IAudioEndpointVolume> = endpoint().ok();
        d.filter(|d| unsafe { d.RegisterControlChangeNotify(&heard) }.is_ok())
    };
    let mut device = listen();
    let _devices = audio::listen(tx.clone());
    let mut quiet = true;
    loop {
        if let Some(now) = device.as_ref().and_then(|e| read_volume(e).ok()) {
            if last != Some(now) {
                ui(&p, json!({"t": "vol", "v": now.0, "mute": now.1, "quiet": last.is_none() || quiet}));
                last = Some(now);
            }
            quiet = false;
        }
        // раз в 10 секунд сверяемся на случай, если сообщение потерялось
        let first = changes.recv_timeout(Duration::from_secs(10)).ok();
        let moved = first.into_iter().chain(changes.try_iter()).any(|c| matches!(c, audio::Change::Device));
        if moved || device.is_none() {
            if let Some(d) = &device {
                let _ = unsafe { d.UnregisterControlChangeNotify(&heard) };
            }
            device = listen();
            quiet = true;
        }
    }
}

/// Нужен ли сейчас уровень звука: полоски музыки видны на экране.
pub static METER: Flag = Flag::new();
/// Он же сейчас, от 0 до 1000: под него танцует питомец.
pub static LEVEL: AtomicI32 = AtomicI32::new(0);

/// Уровень звука для полосок музыки, 30 раз в секунду и только пока их видно.
pub fn watch_meter(p: Proxy) {
    let mut device: Option<IAudioMeterInformation> = None;
    let mut checked = Instant::now();
    let mut last = -1;
    loop {
        if !METER.get() {
            device = None;
            METER.wait(None);
        }
        if device.is_none() || checked.elapsed() > Duration::from_secs(2) {
            device = endpoint().ok();
            checked = Instant::now();
        }
        let peak = device.as_ref().and_then(|d| unsafe { d.GetPeakValue() }.ok()).unwrap_or(0.0);
        let now = (peak * 1000.0) as i32;
        LEVEL.store(now, Ordering::Relaxed);
        if now != last || now > 0 {
            last = now;
            ui(&p, json!({"t": "lvl", "v": now}));
        }
        sleep(Duration::from_millis(33));
    }
}

// ---------- уведомления ----------

/// Значок программы уходит островку картинкой, а в сообщении остаётся только его имя.
fn logo(n: &UserNotification) -> Result<String> {
    let file = load(&n.AppInfo()?.DisplayInfo()?.GetLogo(Size { Width: 64.0, Height: 64.0 })?.OpenReadAsync()?.join()?)?;
    let pic = crate::isle::square(&file).ok_or(E_FAIL)?;
    let name = format!("note:{}", n.Id()?);
    crate::isle::pics(vec![(name.clone(), pic)]);
    Ok(name)
}

/// Картинка из Windows как есть, байтами файла.
pub fn load(stream: &IRandomAccessStreamWithContentType) -> Result<Vec<u8>> {
    let size = stream.Size()?;
    if size == 0 || size > 3_000_000 {
        return Err(E_FAIL.into());
    }
    let reader = DataReader::CreateDataReader(stream)?;
    let got = reader.LoadAsync(size as u32)?.join()?;
    let mut buf = vec![0u8; got as usize];
    reader.ReadBytes(&mut buf)?;
    Ok(buf)
}

fn describe(n: &UserNotification) -> Result<Value> {
    let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName());
    let app = app.map(|s| s.to_string()).unwrap_or_default();
    let lines: Vec<String> = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?
        .GetTextElements()?
        .into_iter()
        .filter_map(|t| t.Text().ok().map(|s| s.to_string().replace(['\r', '\n'], " ")))
        .collect();
    Ok(json!({
        "t": "note",
        "app": if app.is_empty() { "Windows".into() } else { app },
        "title": lines.first(),
        "text": lines.get(1..).unwrap_or(&[]).join(" "),
        "icon": logo(n).ok(),
    }))
}

/// Отметка журнала, куда Windows пишет уведомления. Сами записи не читаем: нужно лишь знать, что он изменился.
fn journal() -> Option<(u64, SystemTime)> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    let f = std::fs::File::open(std::path::Path::new(&dir).join("Microsoft\\Windows\\Notifications\\wpndatabase.db-wal")).ok()?;
    let m = f.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Когда спрашивать у Windows список уведомлений. Каждый вопрос заметно нагружает процессор, а отметка журнала меняется сразу,
/// как в него записали, поэтому без неё сверяемся редко. События папки не годятся: пока файл держат открытым, Windows о записи молчит.
#[derive(Default)]
struct Asks {
    mark: Option<(u64, SystemTime)>,
    /// Журнал молчит, и после последней записи список уже сверили: она могла появиться раньше самого уведомления.
    calm: bool,
}

impl Asks {
    /// `passed`: сколько прошло с прошлого вопроса.
    fn due(&mut self, now: Option<(u64, SystemTime)>, passed: Duration) -> bool {
        let moved = now != self.mark;
        let late = match (now, self.calm) {
            (None, _) => 700, // журнала нет, узнать больше неоткуда
            (_, false) => 15_000,
            _ => 60_000,
        };
        let due = moved || passed > Duration::from_millis(late);
        if due {
            (self.mark, self.calm) = (now, !moved);
        }
        due
    }
}

pub fn watch_notifications(p: Proxy) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut asks = Asks::default();
    let mut asked = Instant::now();
    let mut seen: Option<HashSet<u32>> = None; // None: первый проход, старые уведомления не показываем
    let mut allowed = None;
    while parts::on(parts::Part::Notes) {
        let found = (|| -> Result<Vec<UserNotification>> {
            let l = UserNotificationListener::Current()?;
            if l.GetAccessStatus()? != UserNotificationListenerAccessStatus::Allowed
                && (allowed.is_some() || l.RequestAccessAsync()?.join()? != UserNotificationListenerAccessStatus::Allowed)
            {
                return Err(E_ACCESSDENIED.into());
            }
            Ok(l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?.into_iter().collect())
        })();
        if allowed != Some(found.is_ok()) {
            allowed = Some(found.is_ok());
            ui(&p, json!({"t": "access", "ok": found.is_ok()}));
        }
        let Ok(list) = found else {
            sleep(Duration::from_secs(3));
            continue;
        };
        let ids: HashSet<u32> = list.iter().filter_map(|n| n.Id().ok()).collect();
        if let Some(old) = &seen {
            for n in &list {
                if n.Id().is_ok_and(|id| !old.contains(&id)) {
                    if let Ok(v) = describe(n) {
                        ui(&p, v);
                        crate::game::NOTES.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        seen = Some(ids);
        while parts::on(parts::Part::Notes) {
            sleep(Duration::from_millis(if crate::HIDDEN.load(Ordering::Relaxed) { 2000 } else { 500 }));
            if asks.due(journal(), asked.elapsed()) {
                asked = Instant::now();
                break;
            }
        }
    }
}

// ---------- автозапуск ----------

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("Ostrovok");

pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok() && startup::allowed()
}

pub fn set_autostart(on: bool) {
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        } else if let Ok(exe) = std::env::current_exe() {
            let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32);
            startup::allow();
        }
    }
}

// ---------- самопроверка: ostrovok.exe --selftest пишет отчёт рядом с данными ----------

pub fn selftest() {
    let a = cpu_times();
    sleep(Duration::from_millis(300));
    let b = cpu_times();
    let was = autostart();
    set_autostart(true);
    let on = autostart();
    set_autostart(false);
    let off = autostart();
    if was {
        set_autostart(true);
    }
    let listener = UserNotificationListener::Current().and_then(|l| l.GetAccessStatus()).map(|s| s.0);
    let report = format!(
        "cpu busy/total: {}/{}\nram: {}\nbattery: {:?}\nfullscreen: {}\nscreen: {:?}\nvolume: {:?}\nautostart on/off: {on}/{off}\nnotifications: {listener:?}\n",
        (b.1 - a.1).saturating_sub(b.0 - a.0), b.1 - a.1, ram(), battery(), fullscreen(), screen(),
        endpoint().and_then(|e: IAudioEndpointVolume| read_volume(&e)),
    );
    let report = format!("{report}brightness: {}\n", crate::bright::probe());
    let report = format!("{report}sound:{}\n", crate::audio::probe());
    let report = format!("{report}charge: {}\n", crate::cells::probe());
    let report = format!("{report}start: {}\n", crate::start::probe());
    let report = format!("{report}sensors: {}\n", crate::sensors::probe());
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = data_dir().to_string_lossy().into_owned();
    let report = format!("{report}shelf (2 expected): {:?}\n", crate::shelf::probe(&[exe, folder]));
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("selftest.txt"), report);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naps() {
        let a = Hit { left: 100, top: 0, right: 300, bottom: 40 };
        let far = |x, y| away(POINT { x, y }, &a);
        assert_eq!([far(200, 20), far(90, 20), far(340, 540), far(300, 0)], [0, 10, 500, 0]);
        // мышь в руке: смотрим так же часто, как всегда, где бы она ни была
        assert!((0..=40).all(|n| nap(n, 25, 5000) == 25));
        // отложили: реже, а совсем редко только вдали от нас
        assert_eq!((nap(41, 25, 5000), nap(9000, 25, 299), nap(9000, 25, 300)), (70, 70, 140));
    }

    /// Часы `Instant` идут от включения компьютера. Отнять от них минуту в первую минуту после включения нельзя, это сбой:
    /// так падали обои у тех, у кого островок открывается вместе с Windows. «Ещё не было» это `None`, а не «минуту назад».
    #[test]
    fn young_clock() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                match f.path() {
                    p if p.is_dir() => walk(&p, out),
                    p if p.extension().is_some_and(|e| e == "rs") => out.push(std::fs::read_to_string(p).unwrap()),
                    _ => {}
                }
            }
        }
        let mut all = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        assert!(all.len() > 50);
        for text in &all {
            for part in text.split(concat!("Instant::now() - Duration::", "from_secs(")).skip(1) {
                assert!(part[..part.find(')').unwrap()].parse::<u32>().is_ok_and(|n| n < 10), "{}", &part[..part.find('\n').unwrap()]);
            }
        }
    }

    #[test]
    fn desktop() {
        // рабочий стол после «Свернуть всё», переключатель окон, обычная игра, папка по F11
        assert!(scenery("WorkerW", true) && scenery("Progman", true) && scenery("WorkerW", false) && scenery("XamlExplorerHostIslandWindow", true));
        assert!(scenery("OstrovokWid", false) && !scenery("OstrovokFiles", false));
        assert!(!scenery("UnityWndClass", false) && !scenery("Chrome_WidgetWin_1", false) && !scenery("CabinetWClass", true));
    }

    #[test]
    fn asking() {
        let (mut a, s) = (Asks::default(), Duration::from_secs);
        let mark = |n| Some((n, SystemTime::UNIX_EPOCH));
        assert!(a.due(mark(1), s(0)) && !a.due(mark(1), s(14)), "журнал только что увидели");
        assert!(a.due(mark(1), s(16)), "скорая сверка после записи");
        assert!(!a.due(mark(1), s(59)) && a.due(mark(1), s(61)) && !a.due(mark(1), s(59)), "дальше раз в минуту");
        // записали: спрашиваем сразу, и снова скорая сверка
        assert!(a.due(mark(2), s(0)) && !a.due(mark(2), s(1)) && a.due(mark(2), s(16)) && !a.due(mark(2), s(16)));
        // журнал пропал: служба уведомлений перезапускается
        assert!(a.due(None, s(0)) && !a.due(None, Duration::from_millis(500)) && a.due(None, s(1)) && a.due(None, s(1)));
        assert!(a.due(mark(2), s(0)));
    }

    #[test]
    fn letters() {
        let t: Vec<u16> = "Привет".encode_utf16().collect();
        let mut d = COPYDATASTRUCT { dwData: 1, cbData: 12, lpData: t.as_ptr() as _ };
        assert_eq!(letter(&d), "Привет");
        d.cbData = 5; // последний байт без пары
        assert_eq!(letter(&d), "Пр");
        d.cbData = 0;
        assert_eq!(letter(&d), "");
        // длина есть, а данных нет
        d = COPYDATASTRUCT { dwData: 1, cbData: 400, lpData: std::ptr::null_mut() };
        assert!(mail(&d).is_empty() && letter(&d).is_empty());
    }

    #[test]
    fn places() {
        assert!(windows().contains(":\\") && !windows().ends_with('\\'));
        assert!(std::path::Path::new(&explorer().to_string()).is_file());
    }
}
