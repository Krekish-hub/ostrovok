//! Нижняя панель вместо панели задач: какие окна открыты, какой программе они принадлежат,
//! место внизу экрана (его по нашей заявке выделяет сама Windows) и область мыши.
use crate::sys::Pace;
use crate::{start, tasks, Hit, Msg};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Cmd {
    /// Страница панели готова: прислать всё заново.
    Ready,
    /// Панель показалась: сверить окна сразу, а не в следующий раз.
    Look,
    Off,
    Icons(Vec<String>),
    Show(isize),
    Min(isize),
    Close(isize),
    /// Следующая раскладка в активном окне.
    Lang,
}

/// Где панель ловит мышь, в пикселях экрана.
pub static AREA: Mutex<Hit> = Mutex::new(Hit { left: 0, top: 0, right: 0, bottom: 0 });
pub static ON: AtomicBool = AtomicBool::new(false);
/// Панель под игрой, и свободного экрана для неё нет.
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Прятать панель, пока к ней не подвели курсор.
pub static HIDE: AtomicBool = AtomicBool::new(true);
/// Размер панели в процентах.
pub static SIZE: AtomicI32 = AtomicI32::new(80);
/// Панель сейчас на виду, а не спрятана за краем.
pub static SHOWN: AtomicBool = AtomicBool::new(false);
/// Нижний край экрана: курсор, задержавшийся здесь, выдвигает спрятанную панель.
pub static EDGE: Mutex<Hit> = Mutex::new(Hit { left: 0, top: 0, right: 0, bottom: 0 });

/// Отдельный поток: внутри ли курсор. Пока он снаружи, окно панели прозрачно для нажатий.
pub fn watch_cursor(p: EventLoopProxy<Msg>) {
    let mut inside = false;
    let mut down: Option<Instant> = None;
    let mut pace = Pace::default();
    loop {
        if !ON.load(Ordering::Relaxed) || HIDDEN.load(Ordering::Relaxed) {
            inside = false;
            sleep(Duration::from_millis(600));
            continue;
        }
        let mut c = POINT::default();
        if unsafe { GetCursorPos(&mut c) }.is_ok() {
            let within = |a: Hit| c.x >= a.left && c.x < a.right && c.y >= a.top && c.y < a.bottom;
            let pressed = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            let edge = HIDE.load(Ordering::Relaxed) && within(*EDGE.lock().unwrap());
            down = if edge && !pressed { down.or(Some(Instant::now())) } else { None };
            // мимолётное касание края панель не выдвигает
            let now = within(*AREA.lock().unwrap()) || edge && (inside || down.is_some_and(|d| d.elapsed() > Duration::from_millis(120)));
            if now != inside && !pressed {
                inside = now;
                if p.send_event(Msg::DockHover(now, c.x)).is_err() {
                    return;
                }
            }
        }
        if down.is_some() {
            sleep(Duration::from_millis(20)); // курсор ждёт у края
        } else {
            pace.rest(c, 20);
        }
    }
}

fn front() -> HWND {
    unsafe { GetForegroundWindow() }
}

fn show(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
        sleep(Duration::from_millis(40));
        if front() != h {
            SwitchToThisWindow(h, true); // щелчок получил процесс WebView2, а не мы, и Windows могла отказать
        }
    }
}

/// Нажать Win вместе с клавишей. Только в ответ на щелчок по панели.
fn with_win(k: VIRTUAL_KEY) {
    let key = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    unsafe { SendInput(&[key(VK_LWIN, false), key(k, false), key(k, true), key(VK_LWIN, true)], size_of::<INPUT>() as i32) };
}

/// Раскладка активного окна: «РУ», «EN».
fn lang() -> String {
    unsafe {
        // у приложений из магазина рамка и содержимое в разных потоках, поэтому спрашиваем окно с курсором ввода
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = if GetGUIThreadInfo(0, &mut i).is_ok() && !i.hwndFocus.is_invalid() { i.hwndFocus } else { front() };
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(focus, None)).0 as usize as u32 & 0xFFFF;
        let mut name = [0u16; 85];
        let n = LCIDToLocaleName(layout, Some(&mut name), 0) as usize;
        match String::from_utf16_lossy(&name[..n.min(2)]).to_uppercase().as_str() {
            "RU" => "РУ".into(),
            other => other.into(),
        }
    }
}

struct Apps {
    items: HashMap<String, (String, IShellItem)>,
    /// Идентификатор или путь к exe маленькими буквами -> идентификатор в списке программ.
    by: HashMap<String, String>,
}

fn load() -> Apps {
    let mut a = Apps { items: HashMap::new(), by: HashMap::new() };
    for start::App { id, name, item, exe } in start::apps().unwrap_or_default() {
        a.by.insert(id.to_lowercase(), id.clone());
        if let Some(exe) = exe {
            // один exe бывает у нескольких ярлыков, берём с самым коротким именем: «CPU-Z», а не «Edit CPU-Z…»
            if a.by.get(&exe).and_then(|o| a.items.get(o)).is_none_or(|(n, _)| n.len() > name.len()) {
                a.by.insert(exe, id.clone());
            }
        }
        a.items.insert(id, (name, item));
    }
    a
}

/// Программы из списка, которые работают: им нужна отметка, даже если все окна закрыты (сидят у часов).
#[derive(Default)]
struct Alive {
    /// Процесс (номер и время запуска) -> программа из списка.
    seen: HashMap<(u32, i64), Option<String>>,
    at: Option<Instant>,
    ids: Vec<String>,
}

impl Alive {
    fn look(&mut self, apps: &Apps) {
        if self.at.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.at = Some(Instant::now());
        // путь спрашиваем только у процессов с подходящим именем файла
        let files: HashSet<&str> = apps.by.keys().filter(|k| k.ends_with(".exe")).filter_map(|k| k.rsplit('\\').next()).collect();
        let all = tasks::processes();
        let mut seen = HashMap::new();
        for p in &all {
            let name = p.name.to_lowercase();
            if !files.contains(name.as_str()) || name == "explorer.exe" {
                continue;
            }
            let key = (p.pid, p.created);
            let id = self.seen.remove(&key).unwrap_or_else(|| apps.by.get(&tasks::path(p.pid)?.to_lowercase()).cloned());
            seen.insert(key, id);
        }
        self.seen = seen;
        self.ids = self.seen.values().flatten().cloned().collect();
        self.ids.sort();
        self.ids.dedup();
    }
}

/// Какой программе принадлежит окно: (ключ для панели, имя).
fn owner(h: HWND, apps: &Apps) -> (String, String) {
    let exe = start::window_exe(h).unwrap_or_default();
    let low = exe.to_lowercase();
    // окна самого островка отмечаются под своими кнопками, второй значок им не нужен
    let (mut pid, mut class) = (0, [0u16; 16]);
    let n = unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        GetClassNameW(h, &mut class) as usize
    };
    if String::from_utf16_lossy(&class[..n]) == "OstrovokFiles" {
        return ("#files".into(), "Проводник".into());
    }
    if pid == std::process::id() {
        return ("#tasks".into(), "Диспетчер задач".into());
    }
    let own = start::window_app(h).or_else(|| start::package_app(h)).map(|a| a.to_lowercase());
    let explorer = low.ends_with("\\explorer.exe").then(|| "microsoft.windows.explorer".to_string());
    if let Some(id) = [own, Some(low), explorer].into_iter().flatten().find_map(|k| apps.by.get(&k)) {
        return (id.clone(), apps.items.get(id).map(|a| a.0.clone()).unwrap_or_default());
    }
    let name = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string();
    // ярлык Discord и похожих ведёт на программу обновления, поэтому остаётся сверить название
    if let Some((id, a)) = apps.items.iter().find(|(_, a)| !name.is_empty() && a.0.eq_ignore_ascii_case(&name)) {
        return (id.clone(), a.0.clone());
    }
    // окно рисует помощник из папки самой программы: у Steam это steamwebhelper.exe
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    let helped = tasks::parents(pid).into_iter().map(|p| p.to_lowercase()).filter(|p| p.rsplit_once('\\').is_some_and(|(dir, _)| exe.to_lowercase().starts_with(&format!("{dir}\\")))).find_map(|p| apps.by.get(&p));
    if let Some((id, a)) = helped.and_then(|id| apps.items.get_key_value(id)) {
        return (id.clone(), a.0.clone());
    }
    let nice = tasks::describe(&exe).filter(|n| n.chars().count() <= 40).unwrap_or(name);
    (exe, nice)
}

pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let say = |v: Value| p.send_event(Msg::ToDock(v)).is_ok();
    let mut on = false;
    let mut apps = Apps { items: HashMap::new(), by: HashMap::new() };
    let mut loaded = Instant::now();
    let mut known: HashMap<isize, (String, String)> = HashMap::new();
    let mut last = Value::Null;
    let mut before = 0isize; // последнее обычное окно впереди
    let mut alive = Alive::default();
    loop {
        // спрятанной панели достаточно знать, не опустел ли рабочий стол
        let pace = Duration::from_millis(if SHOWN.load(Ordering::Relaxed) { 300 } else { 700 });
        let cmd = if on { commands.recv_timeout(pace) } else { commands.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        let valid = |h: isize| start::windows().into_iter().map(|w| w.0).find(|w| w.0 as isize == h);
        match cmd {
            Ok(Cmd::Ready) => {
                on = true;
                last = Value::Null;
                known.clear();
                alive = Alive::default();
                apps = load();
                loaded = Instant::now();
                say(json!({"t": "names", "map": apps.items.iter().map(|(id, a)| (id.clone(), json!(a.0))).collect::<Map<_, _>>()}));
            }
            Ok(Cmd::Off) => {
                on = false;
                apps = Apps { items: HashMap::new(), by: HashMap::new() };
                continue;
            }
            Ok(Cmd::Icons(ids)) => {
                let mut map = Map::new();
                for id in ids {
                    let item = apps.items.get(&id).map(|a| a.1.clone()).or_else(|| unsafe { SHCreateItemFromParsingName(&HSTRING::from(&id), None).ok() });
                    if let Some(url) = item.and_then(|i| start::icon(&i, 96)) {
                        map.insert(id, json!(url));
                    }
                }
                say(json!({"t": "icons", "map": map}));
            }
            Ok(Cmd::Show(h)) => {
                if let Some(h) = valid(h) {
                    show(h);
                }
            }
            Ok(Cmd::Min(h)) => {
                if let Some(h) = valid(h) {
                    unsafe {
                        let _ = ShowWindowAsync(h, SW_MINIMIZE);
                    }
                    sleep(Duration::from_millis(60));
                }
            }
            Ok(Cmd::Close(h)) => {
                if let Some(h) = valid(h) {
                    unsafe {
                        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            // просьбу сменить раскладку через сообщение понимают не все окна
            Ok(Cmd::Lang) => {
                with_win(VK_SPACE);
                sleep(Duration::from_millis(120));
            }
            Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !on || HIDDEN.load(Ordering::Relaxed) {
            continue;
        }
        let list = start::windows();
        known.retain(|h, _| list.iter().any(|w| w.0 .0 as isize == *h));
        // новая программа могла быть только что установлена
        let fresh = list.iter().any(|w| !known.contains_key(&(w.0 .0 as isize)) && Some(owner(w.0, &apps).0).is_some_and(|k| !k.starts_with('#') && !apps.items.contains_key(&k)));
        if fresh && loaded.elapsed() > Duration::from_secs(300) {
            let _ = p.send_event(Msg::DockReady);
            continue;
        }
        let now = front().0 as isize;
        if list.iter().any(|w| w.0 .0 as isize == now) {
            before = now;
        } else if unsafe { GetShellWindow() }.0 as isize == now {
            before = 0;
        }
        let run: Vec<_> = list
            .iter()
            .map(|(h, title)| {
                let (key, name) = known.entry(h.0 as isize).or_insert_with(|| owner(*h, &apps));
                json!({"h": h.0 as i64, "title": title, "key": key, "name": name})
            })
            .collect();
        if SHOWN.load(Ordering::Relaxed) || alive.at.is_none() {
            alive.look(&apps);
        }
        let v = json!({"t": "run", "list": run, "front": before as i64, "lang": lang(), "alive": alive.ids});
        if v != last {
            if !say(v.clone()) {
                return;
            }
            last = v;
        }
    }
}

/// Заявка на место внизу экрана: развёрнутые окна не залезают под панель.
pub fn reserve(h: isize, height: i32, screen: RECT) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: HWND(h as _), uCallbackMessage: WM_APP + 77, uEdge: ABE_BOTTOM, ..Default::default() };
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut d);
        d.rc = RECT { top: screen.bottom - height, ..screen };
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        d.rc.top = d.rc.bottom - height;
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

pub fn release(h: isize) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: HWND(h as _), ..Default::default() };
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut d) };
}
