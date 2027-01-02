//! Нижняя панель вместо панели задач: какие окна открыты, какой программе они принадлежат,
//! место внизу экрана (его по нашей заявке выделяет сама Windows) и область мыши.
use crate::sys::{away, Pace};
use crate::{bar, start, tasks, tray, Hit};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

mod quit;

pub enum Cmd {
    /// Панель готова: прислать всё заново.
    Ready,
    /// Панель показалась: сверить окна сразу, а не в следующий раз.
    Look,
    /// Windows сообщила, что с окнами что-то случилось.
    Stir,
    Off,
    /// Значки этих программ, стороны, в которых они нужны, в пикселях, и на какую плитку их ставить.
    Icons(Vec<String>, Vec<u32>, Option<bar::Dye>),
    Show(isize),
    Min(isize),
    /// Explicit, one-way minimize of the selected app's window handles.
    MinApp(String, Vec<isize>),
    Close(isize),
    /// Закрыть программу целиком, даже если она работает без окон.
    Quit(String),
    /// Программу закрыли: сверить, что работает.
    Gone,
    /// Следующая раскладка в активном окне.
    Lang,
    /// Свернуть все окна; всё уже свёрнуто: вернуть.
    Bare,
}

/// Где панель ловит мышь, в пикселях экрана.
pub static AREA: Mutex<Hit> = Mutex::new(Hit { left: 0, top: 0, right: 0, bottom: 0 });
/// Питомец на верхнем краю панели: у него своё место, чтобы щелчки рядом с ним уходили окнам.
pub static PET: Mutex<Hit> = Mutex::new(Hit { left: 0, top: 0, right: 0, bottom: 0 });
pub static ON: AtomicBool = AtomicBool::new(false);
/// Панель под игрой, и свободного экрана для неё нет.
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Прятать панель, пока к ней не подвели курсор.
pub static HIDE: AtomicBool = AtomicBool::new(true);
/// Панель сейчас на виду, а не спрятана за краем.
pub static SHOWN: AtomicBool = AtomicBool::new(false);
/// Нижний край экрана: курсор, задержавшийся здесь, выдвигает спрятанную панель.
pub static EDGE: Mutex<Hit> = Mutex::new(Hit { left: 0, top: 0, right: 0, bottom: 0 });

/// Сюда `stir` шлёт известия об окнах.
pub static BELL: OnceLock<Sender<Cmd>> = OnceLock::new();
/// Известие уже в очереди: второе ни к чему.
static RUNG: AtomicBool = AtomicBool::new(false);

/// Окна сменились: посмотреть на них сейчас, а не по часам.
pub fn stir() {
    if ON.load(Ordering::Relaxed) && !RUNG.swap(true, Ordering::Relaxed) {
        let _ = BELL.get().map(|b| b.send(Cmd::Stir));
    }
}

/// Когда курсор двигали последний раз, по часам `GetTickCount`.
pub static MOVED: AtomicU32 = AtomicU32::new(0);

/// Отдельный поток: внутри ли курсор. Пока он снаружи, окно панели прозрачно для нажатий.
pub fn watch_cursor() {
    let tick = || MOVED.store(unsafe { GetTickCount() }, Ordering::Relaxed);
    let mut was = POINT { x: i32::MIN, y: 0 };
    let mut inside = false;
    let mut down: Option<Instant> = None;
    let mut pace = Pace::default();
    let mut near = 0; // окно, у чьей кнопки «Свернуть» стоит курсор
    loop {
        if !ON.load(Ordering::Relaxed) || HIDDEN.load(Ordering::Relaxed) {
            // игра могла закрыть панель прямо под курсором: иначе после неё панель считала бы, что он ещё внутри, и ловила нажатия
            if std::mem::take(&mut inside) {
                bar::tell(json!({"t": "hover", "on": false}));
            }
            crate::pour::far(&mut near);
            tick();
            sleep(Duration::from_millis(600));
            continue;
        }
        let mut c = POINT::default();
        let mut far = 0;
        if unsafe { GetCursorPos(&mut c) }.is_ok() {
            far = [&AREA, &PET, &EDGE].iter().map(|a| away(c, &a.lock().unwrap())).min().unwrap_or(0);
            let moved = std::mem::replace(&mut was, c) != c;
            if moved {
                tick();
            }
            crate::pour::over(c, moved, &mut near);
            let within = |a: Hit| c.x >= a.left && c.x < a.right && c.y >= a.top && c.y < a.bottom;
            let pressed = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            let edge = HIDE.load(Ordering::Relaxed) && within(*EDGE.lock().unwrap());
            down = if edge && !pressed { down.or(Some(Instant::now())) } else { None };
            // мимолётное касание края панель не выдвигает
            let now = within(*AREA.lock().unwrap()) || within(*PET.lock().unwrap()) || edge && (inside || down.is_some_and(|d| d.elapsed() > Duration::from_millis(120)));
            if now != inside && !pressed {
                inside = now;
                bar::tell(json!({"t": "hover", "on": now, "x": c.x, "y": c.y}));
            }
        }
        if down.is_some() {
            sleep(Duration::from_millis(20)); // курсор ждёт у края
        } else {
            pace.rest(c, 20, far);
        }
    }
}

fn front() -> HWND {
    unsafe { GetForegroundWindow() }
}

/// Окно рабочего стола. До Windows 11 24H2 значки с живыми обоями переезжают из Progman в отдельное окно WorkerW.
/// Карточки и питомец на столе тоже стол: когда других окон нет, Windows порой называет активным их, и док прятался.
fn desk() -> HWND {
    let now = front();
    if crate::wall::on_desk(now) { now } else { unsafe { GetShellWindow() } }
}

/// Что впереди: окно из списка, 0 (рабочий стол) или -1 (ничего из этого). Окно свернули, а нового активного Windows
/// не назвала: раньше док и дальше считал его активным, и щелчок сворачивал уже свёрнутое вместо того, чтобы показать.
fn ahead(now: isize, shell: isize, before: isize, seen: impl Fn(isize) -> bool) -> isize {
    if seen(now) {
        now
    } else if now == shell {
        0
    } else if before > 0 && !seen(before) {
        -1
    } else {
        before
    }
}

/// Хватает ли видимой части окна, чтобы его заметить и взять мышью.
fn enough(r: RECT, screen: RECT) -> bool {
    let (w, h) = (r.right.min(screen.right) - r.left.max(screen.left), r.bottom.min(screen.bottom) - r.top.max(screen.top));
    w >= (r.right - r.left).min(80) && h >= (r.bottom - r.top).min(40) && r.top + 40 > screen.top
}

/// Рабочая часть экрана, ближайшего к окну, если само окно уехало за край: экран отключили или его унесла программа.
fn strayed(h: HWND) -> Option<(RECT, RECT)> {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let found = !IsIconic(h).as_bool() && !IsZoomed(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
        (found && r.right > r.left && r.bottom > r.top && !enough(r, m.rcMonitor)).then_some((r, m.rcWork))
    }
}

pub fn show(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
        sleep(Duration::from_millis(40));
        // окну с правами администратора просьба развернуться могла и не дойти
        if front() != h || IsIconic(h).as_bool() {
            SwitchToThisWindow(h, true); // Windows могла отказать: щелчок по панели не делает нас активной программой
        }
        if let Some((r, to)) = strayed(h) {
            let (w, t) = ((r.right - r.left).min(to.right - to.left), (r.bottom - r.top).min(to.bottom - to.top));
            let (x, y) = ((to.left + to.right - w) / 2, (to.top + to.bottom - t) / 2);
            let _ = SetWindowPos(h, None, x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}

/// Свёрнутое окно выливается из своего значка. false: показать его обычным путём.
fn pour(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool() && crate::pour::up(h)
}

/// Нажать Win вместе с клавишей. Только в ответ на щелчок по панели.
fn with_win(k: VIRTUAL_KEY) {
    let key = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    unsafe { SendInput(&[key(VK_LWIN, false), key(k, false), key(k, true), key(VK_LWIN, true)], size_of::<INPUT>() as i32) };
}

/// Окна, которые сейчас на виду, верхнее первым.
fn plain() -> Vec<HWND> {
    start::windows().into_iter().map(|w| w.0).filter(|h| !unsafe { IsIconic(*h) }.as_bool() && strayed(*h).is_none()).collect()
}

/// «Свернуть всё» и обратно. Просим Windows (Win + D): она помнит порядок окон и убирает даже чужие для нас, с правами
/// администратора. Такое окно впереди искусственных нажатий не слышит: тогда сворачиваем и возвращаем сами, что можно.
fn bare(laid: &mut Vec<isize>) {
    let open = plain();
    with_win(VK_D);
    sleep(Duration::from_millis(350));
    let left = plain();
    if !open.is_empty() {
        laid.retain(|h| !open.iter().any(|w| w.0 as isize == *h));
        laid.splice(0..0, open.iter().map(|h| h.0 as isize));
        // верхнее последним: иначе вперёд по очереди выходило бы каждое следующее
        for h in left.iter().rev() {
            let _ = unsafe { ShowWindowAsync(*h, SW_MINIMIZE) };
        }
    } else {
        let back = std::mem::take(laid);
        if left.is_empty() {
            back.into_iter().rev().map(|h| HWND(h as _)).filter(|h| unsafe { IsWindow(Some(*h)) }.as_bool()).for_each(show);
        }
    }
}

/// Minimize only requested windows which still belong to the selected app.
/// Work bottom-to-top so intermediate focus changes are small. Recheck
/// visibility after ownership resolution; never toggle/restore a window.
fn minimize_app_windows(
    key: &str, requested: &[isize], windows: impl DoubleEndedIterator<Item = HWND>,
    mut visible: impl FnMut(HWND) -> bool, mut app: impl FnMut(HWND) -> String,
    mut minimize: impl FnMut(HWND),
) {
    if key.is_empty() || requested.is_empty() { return }
    let mut wanted: HashSet<_> = requested.iter().copied().filter(|h| *h != 0).collect();
    for h in windows.rev() {
        if wanted.remove(&(h.0 as isize)) && visible(h) && app(h) == key && visible(h) {
            minimize(h);
        }
    }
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
    for start::App { id, name, item, exe, .. } in start::apps().unwrap_or_default() {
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
    /// Процесс (номер и время запуска) -> программа из списка и можно ли её закрывать.
    seen: HashMap<(u32, i64), Option<(String, bool)>>,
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
            let id = self.seen.remove(&key).unwrap_or_else(|| {
                let path = tasks::path(p.pid)?.to_lowercase();
                Some((apps.by.get(&path)?.clone(), quit::may(&path, false)))
            });
            seen.insert(key, id);
        }
        self.seen = seen;
        self.ids = self.seen.values().flatten().map(|i| i.0.clone()).collect();
        self.ids.sort();
        self.ids.dedup();
    }
}

/// Значок у часов: ключ и имя программы, её процесс, если его можно закрыть.
type Beside = (String, String, Option<(u32, i64)>);

/// Процесс, чей это значок, если он не часть Windows.
fn holder(h: HWND) -> Option<(u32, i64)> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    let path = tasks::path(pid)?.to_lowercase();
    quit::may(&path, true).then(|| tasks::processes().into_iter().find(|p| p.pid == pid).map(|p| (p.pid, p.created)))?
}

/// Какой программе принадлежит окно: (ключ для панели, имя).
fn owner(h: HWND, apps: &Apps) -> (String, String) {
    let exe = start::window_exe(h).unwrap_or_default();
    let low = exe.to_lowercase();
    // окна самого островка отмечаются под своими кнопками, второй значок им не нужен
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut class) } as usize;
    match String::from_utf16_lossy(&class[..n]).as_str() {
        "OstrovokFiles" => return ("#files".into(), t!("Проводник", "Files").into()),
        "OstrovokManager" => return ("#tasks".into(), t!("Диспетчер задач", "Task manager").into()),
        _ => {}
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

pub fn watch(commands: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut on = false;
    let mut again = false; // список программ устарел
    let mut apps = Apps { items: HashMap::new(), by: HashMap::new() };
    let mut loaded = Instant::now();
    let mut known: HashMap<isize, (String, String)> = HashMap::new();
    let mut last = Value::Null;
    let mut beside: HashMap<isize, Beside> = HashMap::new(); // то же для окон, чьи значки стоят у часов
    let mut before = 0isize; // последнее обычное окно впереди
    let mut alive = Alive::default();
    let (mut looked, mut due) = (Instant::now(), None::<Instant>);
    let mut tongue = String::new();
    let mut laid: Vec<isize> = Vec::new(); // что свернули сами, верхнее первым
    loop {
        // об окнах Windows сообщает сама; по часам сверяем то, о чём она молчит: раскладку, другой рабочий стол
        let pace = Duration::from_millis(if SHOWN.load(Ordering::Relaxed) { 300 } else { 2500 });
        let pace = due.map_or(pace, |d| d.saturating_duration_since(Instant::now()));
        let cmd = if std::mem::take(&mut again) { Ok(Cmd::Ready) } else if on { commands.recv_timeout(pace) } else { commands.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match cmd {
            // бегущий заголовок меняется хоть каждый кадр: не чаще восьми раз в секунду
            Ok(Cmd::Stir) => {
                RUNG.store(false, Ordering::Relaxed);
                due = due.or_else(|| Some((looked + Duration::from_millis(125)).max(Instant::now() + Duration::from_millis(12))));
                continue;
            }
            Err(RecvTimeoutError::Timeout) if due.is_none() && looked.elapsed() < Duration::from_millis(2500) && !HIDDEN.load(Ordering::Relaxed) && lang() == tongue => continue,
            _ => due = None,
        }
        let valid = |h: isize| start::windows().into_iter().map(|w| w.0).find(|w| w.0 as isize == h);
        match cmd {
            Ok(Cmd::Ready) => {
                on = true;
                last = Value::Null;
                known.clear();
                beside.clear();
                alive = Alive::default();
                apps = load();
                loaded = Instant::now();
                bar::tell(json!({"t": "names", "map": apps.items.iter().map(|(id, a)| (id.clone(), json!(a.0))).collect::<Map<_, _>>()}));
            }
            Ok(Cmd::Off) => {
                on = false;
                apps = Apps { items: HashMap::new(), by: HashMap::new() };
                continue;
            }
            // списка ещё нет, и ответ был бы «значка нет»: такая просьба осталась от уже закрытой панели
            Ok(Cmd::Icons(..)) if !on => {}
            Ok(Cmd::Icons(ids, sides, dye)) => {
                let one = |id: String| {
                    let item = apps.items.get(&id).map(|a| a.1.clone()).or_else(|| match crate::piles::path(&id) {
                        Some(p) => start::by_path(&p.to_string_lossy()),
                        None => unsafe { SHCreateItemFromParsingName(&HSTRING::from(&id), None).ok() },
                    });
                    // папка узнаётся по своей форме, её на плитку не ставим. Но если все одного цвета, то и она
                    let tile = dye.filter(|d| !id.starts_with('*') || !matches!(d, bar::Dye::Own { .. }));
                    let pics = item.map(|i| tile.map_or_else(|| start::pixels(&i, &sides), |dye| start::tiles(&i, &sides, dye)));
                    (id, pics.unwrap_or_default())
                };
                bar::pics(ids.into_iter().map(one).collect());
            }
            Ok(Cmd::Show(h)) => {
                if let Some(h) = valid(h).filter(|h| !pour(*h)) {
                    show(h);
                }
            }
            Ok(Cmd::Min(h)) => {
                match valid(h) {
                    // его и так не видно: человек хочет увидеть окно, а не спрятать
                    Some(h) if unsafe { IsIconic(h) }.as_bool() || strayed(h).is_some() => {
                        if !pour(h) {
                            show(h);
                        }
                    }
                    Some(h) => {
                        if !crate::pour::down(h) {
                            let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
                        }
                        sleep(Duration::from_millis(60));
                    }
                    None => {}
                }
            }
            Ok(Cmd::MinApp(key, requested)) => {
                minimize_app_windows(&key, &requested, start::windows().into_iter().map(|w| w.0),
                    |h| unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() },
                    |h| owner(h, &apps).0,
                    |h| { let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) }; });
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
            Ok(Cmd::Bare) => bare(&mut laid),
            Ok(Cmd::Quit(key)) => {
                let mut all: Vec<(u32, i64)> = alive.seen.iter().filter(|s| s.1.as_ref().is_some_and(|i| i.1 && i.0 == key)).map(|s| *s.0).collect();
                all.extend(beside.values().filter(|b| b.0 == key).filter_map(|b| b.2));
                all.sort();
                all.dedup();
                let name = apps.items.get(&key).map(|a| a.0.clone()).or_else(|| beside.values().find(|b| b.0 == key).map(|b| b.1.clone())).unwrap_or_default();
                quit::start(name, all);
            }
            Ok(Cmd::Gone) => alive.at = None,
            Ok(Cmd::Look | Cmd::Stir) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !on || HIDDEN.load(Ordering::Relaxed) {
            continue;
        }
        looked = Instant::now();
        let list = start::windows();
        known.retain(|h, _| list.iter().any(|w| w.0 .0 as isize == *h));
        // новая программа могла быть только что установлена
        let fresh = list.iter().any(|w| !known.contains_key(&(w.0 .0 as isize)) && Some(owner(w.0, &apps).0).is_some_and(|k| !k.starts_with('#') && !apps.items.contains_key(&k)));
        if fresh && loaded.elapsed() > Duration::from_secs(300) {
            again = true;
            continue;
        }
        let seen = |h: isize| list.iter().any(|w| w.0 .0 as isize == h && !unsafe { IsIconic(w.0) }.as_bool());
        before = ahead(front().0 as isize, desk().0 as isize, before, seen);
        let run: Vec<_> = list
            .iter()
            .map(|(h, title)| {
                let (key, name) = known.entry(h.0 as isize).or_insert_with(|| owner(*h, &apps));
                json!({"h": h.0 as i64, "title": title, "key": key, "name": name, "min": unsafe { IsIconic(*h) }.as_bool()})
            })
            .collect();
        if SHOWN.load(Ordering::Relaxed) || alive.at.is_none() {
            alive.look(&apps);
        }
        // программы у часов: без стрелки они живут прямо в доке
        let mut icons = tray::OWNERS.lock().unwrap().clone();
        icons.retain(|i| unsafe { IsWindow(Some(HWND(i.1 as _))) }.as_bool()); // программу могли снять, и значок она не убрала
        beside.retain(|h, _| icons.iter().any(|i| i.1 == *h));
        let icons: Vec<_> = icons
            .into_iter()
            .filter_map(|(id, h)| {
                let (key, name, _) = beside.entry(h).or_insert_with(|| {
                    // значки самой Windows: сеть и звук у нас есть, остальное не программы
                    let own = start::window_exe(HWND(h as _)).is_none_or(|e| e.to_lowercase().ends_with("\\explorer.exe"));
                    if own {
                        return Default::default();
                    }
                    let (key, name) = owner(HWND(h as _), &apps);
                    (key, name, holder(HWND(h as _)))
                });
                (!key.is_empty() && !key.starts_with('#')).then(|| json!({"id": id, "key": key, "name": name}))
            })
            .collect();
        tongue = lang();
        let mut ours: Vec<&String> = alive.seen.values().flatten().filter(|i| i.1).map(|i| &i.0).chain(beside.values().filter(|b| b.2.is_some()).map(|b| &b.0)).collect();
        ours.sort();
        ours.dedup();
        let v = json!({"t": "run", "list": run, "front": before as i64, "lang": tongue, "alive": alive.ids, "ours": ours, "tray": icons});
        if v != last {
            bar::tell(v.clone());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimize_app_revalidates_current_visible_windows_and_owner() {
        let handle = |n: isize| HWND(n as _);
        let windows = [1, 2, 3, 5, 6, 6, 7, 8].map(handle);
        let requested = [1, 2, 3, 4, 5, 6, 6, 8];
        let mut checks = HashMap::new();
        let mut owners = Vec::new();
        let mut minimized = Vec::new();
        minimize_app_windows("a", &requested, windows.into_iter(),
            |h| {
                let id = h.0 as isize;
                let n = checks.entry(id).or_insert(0);
                *n += 1;
                // 2 minimized, 5 hidden, 8 became minimized during the app lookup.
                ![2, 5].contains(&id) && (id != 8 || *n == 1)
            },
            |h| {
                let id = h.0 as isize;
                owners.push(id);
                // HWND 3 now belongs to another app (e.g. reused handle).
                if id == 3 { "b".into() } else { "a".into() }
            },
            |h| minimized.push(h.0 as isize));
        // Missing HWND 4, unrequested HWND 7, minimized/hidden, changed owner,
        // and the race on HWND 8 cannot be acted on. Duplicate 6 is used once.
        assert_eq!(minimized, [6, 1]);
        assert_eq!(owners, [8, 6, 3, 1]);
    }

    #[test]
    fn who_is_ahead() {
        let seen = |h| [5, 6].contains(&h);
        assert_eq!(ahead(5, 1, 6, seen), 5);
        assert_eq!(ahead(1, 1, 6, seen), 0); // рабочий стол
        assert_eq!(ahead(9, 1, 6, seen), 6); // щёлкнули по самой панели
        assert_eq!(ahead(0, 1, 7, seen), -1); // 7 свернули или закрыли, нового активного нет
        assert_eq!(ahead(7, 1, 7, seen), -1); // свёрнутое всё ещё числится активным
        assert_eq!(ahead(0, 1, -1, seen), -1);
        assert_eq!(ahead(0, 1, 0, seen), 0);
    }

    #[test]
    fn strays() {
        let (s, r) = (RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, |left, top, right, bottom| RECT { left, top, right, bottom });
        assert!(enough(r(100, 100, 900, 700), s) && enough(r(-8, -8, 1928, 1088), s) && enough(r(1800, 500, 2600, 900), s));
        assert!(!enough(r(-32000, -32000, -31840, -31972), s) && !enough(r(1920, 0, 3840, 1040), s) && !enough(r(1890, 500, 2600, 900), s));
        assert!(!enough(r(200, -300, 900, 500), s)); // не за что взять: заголовок выше экрана
    }
}


