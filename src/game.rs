//! Карточка после игры. Пока на весь экран открыта игра, считаем время, самую высокую температуру видеокарты и
//! пропущенные уведомления. Закрыли её, и островок всё это показывает.
//! К самой игре не прикасаемся: смотрим, чьё окно впереди и жив ли процесс. В журнал ничего не пишем, на диск только
//! если человек включил историю игр (`played.rs`).
use crate::sys::Flag;
use crate::{log, played, sensors, start, tasks, Msg};
use serde_json::json;
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, InternalGetWindowText, IsIconic, ShowWindowAsync, SW_MINIMIZE};

/// Идёт игра, и уже не первую минуту: пора поглядывать на видеокарту.
static ON: Flag = Flag::new();
/// Самое горячее с прошлого взгляда.
static HOT: AtomicU32 = AtomicU32::new(0);
/// Сколько уведомлений пришло с прошлого взгляда.
pub static NOTES: AtomicUsize = AtomicUsize::new(0);

/// Окно игры, которая сейчас занимает весь экран; 0: её нет.
static FRONT: AtomicIsize = AtomicIsize::new(0);

/// Впереди игра на весь экран.
pub fn on() -> bool {
    FRONT.load(Ordering::Relaxed) != 0
}

/// Свернуть игру, как это сделала бы Windows по своей клавише. Одни сворачиваются сами, потеряв клавиатуру, других просим.
/// false: игра с правами администратора просьбу не услышала или занята.
pub fn tuck() -> bool {
    let h = HWND(FRONT.load(Ordering::Relaxed) as _);
    unsafe {
        if !h.is_invalid() && !IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_MINIMIZE);
            let since = Instant::now();
            while !IsIconic(h).as_bool() && since.elapsed() < Duration::from_millis(300) {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
        !h.is_invalid() && IsIconic(h).as_bool()
    }
}

/// Короче не считается: заглянули и вышли.
const LEAST: f64 = 300.0;

/// На весь экран открывают не только игры.
const OTHER: [&str; 36] = [
    "vlc", "mpv", "mpvnet", "mpc-hc", "mpc-hc64", "mpc-be", "mpc-be64", "potplayer", "potplayer64", "potplayermini", "potplayermini64", "kmplayer", "kmplayer64", "gom", "powerpnt", "winword",
    "excel", "acrobat", "acrord32", "mstsc", "vmconnect", "virtualboxvm", "vmware", "anydesk", "teamviewer", "rustdesk", "obs64", "zoom", "telegram", "ayugram", "photoshop", "video.ui",
    "microsoft.media.player", "wallpaper32", "wallpaper64", "blender",
];

/// Окно браузера. У Яндекса своё имя класса: `Chrome_Yandex_WidgetWin_1`.
pub fn browser(class: &str) -> bool {
    class == "MozillaWindowClass" || class.starts_with("Chrome_") && class.contains("WidgetWin_")
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('\\').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |n| n.0)
}

/// Похоже ли на игру окно с таким классом и такой программой. `windows`: папка Windows, оттуда экран блокировки и заставки.
fn fits(class: &str, path: &str, windows: &str) -> bool {
    let (low, name) = (path.to_lowercase(), stem(path).to_lowercase());
    !low.is_empty() && !browser(class) && !low.starts_with(&format!("{}\\", windows.to_lowercase())) && !name.starts_with("ostrovok") && !OTHER.contains(&name.as_str())
}

/// Название для карточки: заголовок окна без приписок движка, потом слова из свойств файла, потом имя файла.
fn neat(title: &str, about: Option<String>, path: &str) -> String {
    let mut t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(n) = t.rfind(" (").filter(|_| t.ends_with(')')) {
        let tail = t[n..].to_lowercase();
        if ["bit", "dx1", "vulkan", "opengl", "sm5", "sm6", "d3d"].iter().any(|w| tail.contains(w)) {
            t.truncate(n);
        }
    }
    let good = |t: &String| !t.is_empty() && t.chars().count() <= 48;
    Some(t).filter(good).or(about.filter(good)).unwrap_or_else(|| stem(path).into())
}

struct Round {
    pid: u32,
    path: String,
    name: String,
    secs: f64,
    hot: u32,
    missed: usize,
    /// Сколько секунд история уже учла, и попала ли туда эта игра с последнего запуска.
    kept: f64,
    noted: bool,
}

impl Round {
    /// Сколько секунд пора дописать в историю и первая ли это запись с запуска игры. Игра могла не закрыться по-хорошему,
    /// поэтому пишем кусками по `step`. Что наиграно при выключенной истории, в неё не попадёт.
    fn portion(&mut self, on: bool, step: f64, last: bool) -> Option<(f64, bool)> {
        let new = self.secs - self.kept;
        if !on {
            self.kept = self.secs;
            return None;
        }
        if new < if last && self.noted { 1.0 } else { step } {
            return None;
        }
        self.kept = self.secs;
        Some((new, !std::mem::replace(&mut self.noted, true)))
    }

    fn keep(&mut self, step: f64, last: bool) {
        if let Some((secs, fresh)) = self.portion(played::on(), step, last) {
            played::add(&self.path, &neat(&self.name, tasks::describe(&self.path), &self.path), secs, self.hot, fresh);
        }
    }
}

pub struct Games {
    all: Vec<Round>,
    /// Процесс, о котором уже знаем, что это не игра.
    other: u32,
    at: Instant,
    /// Доиграли, но на весь экран открыто ещё что-то: покажем, когда освободится.
    ready: Option<(Round, Instant)>,
    least: f64,
}

impl Games {
    pub fn new() -> Games {
        let own = || std::env::var("OSTROVOK_GAME").ok()?.parse().ok();
        let least = if cfg!(debug_assertions) { own().unwrap_or(LEAST) } else { LEAST };
        Games { all: vec![], other: 0, at: Instant::now(), ready: None, least }
    }

    /// Раз в секунду. `front`: окно, которое сейчас занимает весь экран.
    pub fn turn(&mut self, front: Option<HWND>, p: &EventLoopProxy<Msg>) {
        // компьютер мог поспать
        let past = self.at.elapsed().as_secs_f64().min(5.0);
        self.at = Instant::now();
        let (notes, hot) = (NOTES.swap(0, Ordering::Relaxed), HOT.swap(0, Ordering::Relaxed));
        let mut now = 0;
        if let Some(h) = front {
            unsafe { GetWindowThreadProcessId(h, Some(&mut now)) };
        }
        if let Some(h) = front.filter(|_| now != 0 && now != self.other && !self.all.iter().any(|r| r.pid == now)) {
            match tasks::path(now).filter(|path| fits(&log::class(h), path, &std::env::var("SystemRoot").unwrap_or_default())) {
                Some(path) => self.all.push(Round { pid: now, path, name: String::new(), secs: 0.0, hot: 0, missed: 0, kept: 0.0, noted: false }),
                None => self.other = now,
            }
        }
        let mut long = false;
        if let (Some(h), Some(r)) = (front, self.all.iter_mut().find(|r| r.pid == now)) {
            // первые секунды в заголовке бывает имя заставки
            if r.secs < 90.0 {
                let mut t = [0u16; 200];
                let n = unsafe { InternalGetWindowText(h, &mut t) }.max(0) as usize;
                r.name = String::from_utf16_lossy(&t[..n]);
            }
            r.secs += past;
            r.hot = r.hot.max(hot);
            r.missed += notes;
            r.keep(self.least, false);
            long = r.secs > self.least.min(60.0);
        }
        ON.set(long);
        FRONT.store(front.filter(|_| self.all.iter().any(|r| r.pid == now)).map_or(0, |h| h.0 as isize), Ordering::Relaxed);
        if let Some(n) = self.all.iter().position(|r| r.pid != now && !alive(r.pid, &r.path)) {
            let mut r = self.all.swap_remove(n);
            r.keep(self.least, true);
            if r.secs >= self.least {
                self.ready = Some((r, Instant::now()));
            }
        }
        if front.is_none() {
            if let Some((r, at)) = self.ready.take().filter(|r| r.1.elapsed() < Duration::from_secs(600)) {
                // островок ещё возвращается на экран
                if at.elapsed() < Duration::from_millis(1500) {
                    self.ready = Some((r, at));
                } else {
                    tell(r, p.clone());
                }
            }
        }
    }
}

/// Значок программы Windows достаёт небыстро, поэтому в своём потоке.
fn tell(r: Round, p: EventLoopProxy<Msg>) {
    let _ = std::thread::Builder::new().name("game".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let icon = start::by_path(&r.path).and_then(|i| start::pixels(&i, &[128]).pop()).map(|pic| {
            crate::isle::pics(vec![("game:".into(), pic)]);
            "game:"
        });
        let name = neat(&r.name, tasks::describe(&r.path), &r.path);
        let _ = p.send_event(Msg::ToUi(json!({"t": "game", "name": name, "secs": r.secs.round(), "hot": (r.hot > 0).then_some(r.hot), "missed": r.missed, "icon": icon})));
    });
}

fn alive(pid: u32, path: &str) -> bool {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut code = 0;
            let on = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
            let _ = CloseHandle(h);
            if !on {
                return false;
            }
        }
    }
    // номер мог достаться уже другой программе
    tasks::path(pid).as_deref() == Some(path)
}

/// Температура видеокарты раз в 15 секунд и только в игре. Читает её отдельный процесс, он спит между взглядами.
pub fn heat() {
    loop {
        ON.wait(None);
        let mut card = sensors::Gpu::new();
        let mut at: Option<Instant> = None;
        while ON.get() {
            if at.is_none_or(|t| t.elapsed() >= Duration::from_secs(15)) {
                at = Some(Instant::now());
                if let Some(t) = card.as_mut().and_then(|c| c.temp()) {
                    HOT.fetch_max(t, Ordering::Relaxed);
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games() {
        let win = "C:\\WINDOWS";
        assert!(fits("SDL_app", "D:\\Steam\\steamapps\\common\\Game\\bin\\cs2.exe", win));
        assert!(fits("GLFW30", "C:\\Users\\u\\AppData\\Roaming\\.minecraft\\bin\\javaw.exe", win));
        assert!(!fits("Chrome_WidgetWin_1", "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", win));
        assert!(!fits("Chrome_Yandex_WidgetWin_1", "C:\\Program Files\\Yandex\\browser.exe", win));
        assert!(!fits("Windows.UI.Core.CoreWindow", "C:\\Windows\\SystemApps\\LockApp\\LockApp.exe", win));
        assert!(!fits("mpv", "D:\\Apps\\mpv\\MPV.exe", win) && !fits("x", "C:\\a\\ostrovok.exe", win) && !fits("x", "", win));
    }

    #[test]
    fn portions() {
        let mut r = Round { pid: 1, path: String::new(), name: String::new(), secs: 299.0, hot: 0, missed: 0, kept: 0.0, noted: false };
        assert_eq!(r.portion(true, 300.0, false), None);
        r.secs = 301.0;
        assert_eq!((r.portion(true, 300.0, false), r.portion(true, 300.0, false)), (Some((301.0, true)), None));
        r.secs = 350.0;
        assert_eq!(r.portion(true, 300.0, true), Some((49.0, false)), "хвост после закрытия, запуск тот же");
        // историю включили посреди игры: прежнее не считаем
        (r.secs, r.kept, r.noted) = (4000.0, 0.0, false);
        assert_eq!(r.portion(false, 300.0, false), None);
        r.secs = 4200.0;
        assert_eq!(r.portion(true, 300.0, true), None, "меньше пяти минут не игра");
        r.secs = 4300.0;
        assert_eq!(r.portion(true, 300.0, false), Some((300.0, true)));
    }

    #[test]
    fn names() {
        let path = "D:\\Games\\Some Game\\Binaries\\Game-Win64-Shipping.exe";
        assert_eq!(neat("Counter-Strike 2", None, path), "Counter-Strike 2");
        assert_eq!(neat("My  Game (64-bit, PCD3D_SM5) ", None, path), "My Game");
        assert_eq!(neat("Game (Demo)", None, path), "Game (Demo)");
        assert_eq!(neat("", Some("Хорошая игра".into()), path), "Хорошая игра");
        assert_eq!(neat("", None, path), "Game-Win64-Shipping");
        assert_eq!(neat(&"д".repeat(60), Some(String::new()), "a.exe"), "a");
    }
}
