//! Живые события для островка: загрузки, копирование, звонок. Один поток на всё: спит, пока ничего не происходит,
//! и просыпается сам, только пока что-то идёт. Как это выглядит, решает `isle/events.rs`.
//! Островку уходят сообщения `event`: `id`, `kind` (load, copy, app, call, own), `state` (on, wait, stuck, done, gone), имя,
//! доля, размер, скорость, сколько осталось. Имена файлов и программ в журнал не пишем.
use crate::band::{self, Phase};
use crate::{isle, piles, start, tasks, view};
use pace::{left, Pace};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

pub mod loads;
mod mic;
mod pace;
pub mod word;

enum Cmd {
    On(bool),
    /// Программа рассказала своей кнопке на панели задач, сколько сделано.
    Sign(isize, Option<(Phase, u16)>),
    /// Ход копирования из окна нашего проводника.
    Told(Value),
    /// У микрофона что-то сменилось; микрофон подключили или отключили.
    Mic,
    Mics,
    Mute(bool),
}

static QUEUE: Mutex<Vec<Cmd>> = Mutex::new(Vec::new());
static BELL: AtomicIsize = AtomicIsize::new(0);
/// Поток работает.
static LIVE: AtomicBool = AtomicBool::new(false);

fn ring(cmd: Cmd) {
    if !LIVE.load(Ordering::Acquire) {
        return;
    }
    QUEUE.lock().unwrap().push(cmd);
    let h = BELL.load(Ordering::Acquire);
    if h != 0 {
        let _ = unsafe { SetEvent(HANDLE(h as _)) };
    }
}

/// Просьба островка: `on` (показывать ли события), `do`: `mute`, `reveal`.
pub fn asked(v: &Value) {
    match v["do"].as_str() {
        Some("mute") => ring(Cmd::Mute(v["on"] == true)),
        Some("reveal") => {
            let path = v["path"].as_str().unwrap_or("").to_string();
            std::thread::spawn(move || piles::open("reveal", &path));
        }
        _ => {
            let on = v["on"] == true;
            // выключенный нами микрофон надо вернуть, даже если события больше не показывают
            if (on || mic::owed()) && !LIVE.swap(true, Ordering::AcqRel) {
                let _ = std::thread::Builder::new().name("events".into()).spawn(watch);
            }
            ring(Cmd::On(on));
        }
    }
}

/// Доля на кнопке окна `h`, см. `band.rs`.
pub fn sign(h: isize, load: Option<(Phase, u16)>) {
    ring(Cmd::Sign(h, load));
}

/// Сообщение из окна проводника, см. `Work`.
pub fn told(text: &str) {
    if let Ok(v) = serde_json::from_str(text) {
        ring(Cmd::Told(v));
    }
}

/// Название программы: из свойств файла, а без него имя файла.
fn app_name(exe: &str) -> String {
    tasks::describe(exe).filter(|n| n.chars().count() <= 40).unwrap_or_else(|| start::stem(exe))
}

/// Браузеры: их доля это доля загрузки.
const BROWSERS: [&str; 11] = ["chrome", "msedge", "firefox", "opera", "browser", "brave", "vivaldi", "chromium", "librewolf", "waterfox", "arc"];
/// Плееры показывают так место в песне: событием это не назвать.
const PLAYERS: [&str; 15] = ["aimp", "foobar2000", "musicbee", "winamp", "vlc", "mpc-hc", "mpc-hc64", "mpc-be", "mpc-be64", "potplayer", "potplayermini", "potplayermini64", "wmplayer", "spotify", "mpv"];

/// Столько секунд ждём, прежде чем показывать: короткое закончится само.
const SHORT: f64 = 3.0;

/// Копирование в нашем проводнике или работа другой программы, о которой известна доля.
struct Job {
    id: String,
    kind: &'static str,
    name: String,
    /// Что делают: copy, move, extract, explorer.
    what: String,
    /// Окно программы или 0, и процесс нашего проводника или 0: пропали, и ждать больше нечего.
    window: isize,
    pid: u32,
    browser: bool,
    /// Программа, чей значок показать.
    exe: Option<String>,
    born: f64,
    phase: Phase,
    part: f64,
    pace: Pace,
    seen: bool,
    said: Value,
    /// Своё событие из сценария: что он написал и когда говорил последний раз.
    note: String,
    heard: Option<f64>,
}

impl Job {
    fn new(id: String, kind: &'static str, now: f64) -> Job {
        Job { id, kind, name: String::new(), what: String::new(), window: 0, pid: 0, browser: false, exe: None, born: now, phase: Phase::Busy, part: 0.0, pace: Pace::default(), seen: false, said: Value::Null, note: String::new(), heard: None }
    }

    fn set(&mut self, now: f64, phase: Phase, part: f64) {
        if phase != Phase::Busy {
            self.pace.add(now, part);
        }
        (self.phase, self.part) = (phase, part);
    }

    fn alive(&self) -> bool {
        unsafe {
            if self.window != 0 {
                return IsWindow(Some(HWND(self.window as _))).as_bool();
            }
            if self.pid == 0 {
                return true;
            }
            let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, self.pid) else { return false };
            let live = WaitForSingleObject(p, 0) == WAIT_TIMEOUT;
            let _ = CloseHandle(p);
            live
        }
    }

    /// Что сказать островку, если что-то сменилось. `taken`: ту же работу уже показывает загрузка.
    fn turn(&mut self, now: f64, taken: bool) -> Option<Value> {
        if taken {
            self.born = now;
            return self.end("gone", None);
        }
        let known = self.phase != Phase::Busy;
        let rest = left(1.0 - self.part, self.pace.speed()).filter(|_| self.phase == Phase::Going && self.part >= 0.02);
        self.seen |= now - self.born >= SHORT;
        if !self.seen {
            return None;
        }
        let state = match self.phase {
            Phase::Busy | Phase::Going => "on",
            Phase::Paused => "wait",
            Phase::Stuck => "stuck",
        };
        let v = json!({"t": "event", "id": self.id, "kind": self.kind, "state": state, "name": self.name, "what": self.what, "note": self.note, "part": known.then_some(self.part), "left": rest.map(f64::round)});
        (v != self.said).then(|| {
            self.said = v.clone();
            v
        })
    }

    /// Кончилось: `done` или `gone`. Чего островок не показывал, того он и не узнает.
    fn end(&mut self, state: &str, path: Option<&str>) -> Option<Value> {
        (std::mem::take(&mut self.seen)).then(|| {
            self.said = Value::Null;
            json!({"t": "event", "id": self.id, "kind": self.kind, "state": state, "name": self.name, "what": self.what, "path": path})
        })
    }

    /// Доля пропала или закрылось окно: доделали или прервали, видно по тому, где остановилась.
    fn close(&mut self) -> Option<Value> {
        let whole = self.phase != Phase::Busy && self.part >= 0.9;
        self.end(if whole { "done" } else { "gone" }, None)
    }
}

struct Hub {
    born: Instant,
    on: bool,
    loads: Option<loads::Loads>,
    watch: Option<loads::Watch>,
    /// Когда попробовать открыть папку снова.
    retry: f64,
    jobs: Vec<Job>,
    mic: Option<mic::Mic>,
    call: mic::Call,
    who: Vec<(String, String)>,
    muted: bool,
    said: Value,
}

/// Папка «Загрузки». В проверках только своя: в настоящую они не смотрят.
fn folder() -> Option<PathBuf> {
    if view::window::quiet() {
        return std::env::var_os("OSTROVOK_LOADS").map(PathBuf::from);
    }
    piles::path("*downloads")
}

/// Значок программы для плашки. Оболочке нужен свой поток, а картинка приходит, когда готова.
fn icon(id: &str, exe: &str) {
    let (id, exe) = (format!("event:{id}"), exe.to_string());
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if let Some(pic) = start::by_path(&exe).and_then(|i| start::pixels(&i, &[96]).pop()) {
            isle::pics(vec![(id, pic)]);
        }
    });
}

/// То же для скачанного файла: у фото видно само фото.
fn picture(id: &str, path: &str) {
    let (id, path) = (format!("event:{id}"), path.to_string());
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if let Some(pic) = start::by_path(&path).and_then(|i| start::pixels(&i, &[96]).pop()) {
            isle::pics(vec![(id, pic)]);
        }
    });
}

impl Hub {
    fn now(&self) -> f64 {
        self.born.elapsed().as_secs_f64()
    }

    fn start(&mut self, now: f64) {
        self.open(now);
        for (h, s) in band::all() {
            if s.load.is_some() {
                self.sign(now, h, s.load);
            }
        }
    }

    /// Начать следить за папкой. Её могли перенести или удалить: пробуем раз в минуту.
    fn open(&mut self, now: f64) {
        self.retry = now + 60.0;
        let Some(dir) = folder() else {
            self.retry = f64::MAX;
            return;
        };
        self.watch = loads::Watch::open(&dir).ok();
        if self.watch.is_some() && self.loads.as_ref().is_none_or(|l| l.dir != dir) {
            self.loads = Some(loads::Loads::new(dir, now));
        }
    }

    fn stop(&mut self) {
        let mut out = self.loads.as_mut().map(|l| l.stop()).unwrap_or_default();
        out.extend(self.jobs.iter_mut().filter_map(|j| j.end("gone", None)));
        out.extend(self.hang());
        out.into_iter().for_each(isle::tell);
        (self.loads, self.watch) = (None, None);
        self.jobs.clear();
    }

    /// Убрать звонок с островка.
    fn hang(&mut self) -> Option<Value> {
        let was = std::mem::take(&mut self.said);
        (!was.is_null()).then(|| json!({"t": "event", "id": "call", "kind": "call", "state": "gone"}))
    }

    fn sign(&mut self, now: f64, h: isize, load: Option<(Phase, u16)>) -> Option<Value> {
        let at = self.jobs.iter().position(|j| j.window == h);
        let Some((phase, part)) = load else {
            let mut j = self.jobs.remove(at?);
            if j.browser {
                self.share();
            }
            return j.close();
        };
        let n = match at {
            Some(n) => n,
            None => {
                let exe = start::window_exe(HWND(h as _))?;
                let stem = start::stem(&exe).to_lowercase();
                // свой проводник рассказывает о себе сам и подробнее
                let own = std::env::current_exe().is_ok_and(|e| e.to_string_lossy().eq_ignore_ascii_case(&exe));
                if own || PLAYERS.contains(&stem.as_str()) {
                    return None;
                }
                let mut j = Job::new(format!("app:{h}"), "app", now);
                (j.window, j.browser) = (h, BROWSERS.contains(&stem.as_str()));
                if stem == "explorer" {
                    (j.name, j.what) = ("Проводник".into(), "explorer".into());
                } else {
                    j.name = app_name(&exe);
                }
                j.exe = Some(exe);
                self.jobs.push(j);
                self.jobs.len() - 1
            }
        };
        self.jobs[n].set(now, phase, part as f64 / 1000.0);
        if self.jobs[n].browser {
            self.share();
        }
        None
    }

    /// Долю браузера отдаём загрузке.
    fn share(&mut self) {
        let part = self.jobs.iter().find(|j| j.browser && j.phase != Phase::Busy).map(|j| j.part);
        self.loads.iter_mut().for_each(|l| l.told(part));
    }

    /// Вести от нашего проводника.
    fn told(&mut self, now: f64, v: &Value) -> Option<Value> {
        if v["own"] == true {
            return self.word(now, v);
        }
        let id = format!("copy:{}", v["id"].as_str()?);
        let at = self.jobs.iter().position(|j| j.id == id);
        if v["state"] != "on" {
            return self.jobs.remove(at?).end(if v["state"] == "done" { "done" } else { "gone" }, v["path"].as_str());
        }
        let n = at.unwrap_or_else(|| {
            let mut j = Job::new(id, "copy", now);
            j.name = v["name"].as_str().unwrap_or("").into();
            j.what = v["what"].as_str().unwrap_or("copy").into();
            j.pid = v["pid"].as_u64().unwrap_or(0) as u32;
            self.jobs.push(j);
            self.jobs.len() - 1
        });
        let part = v["part"].as_f64();
        self.jobs[n].set(now, if part.is_some() { Phase::Going } else { Phase::Busy }, part.unwrap_or(0.0).clamp(0.0, 1.0));
        None
    }

    /// Слово из чужого сценария, см. `word.rs`. Событие узнаём по имени.
    fn word(&mut self, now: f64, v: &Value) -> Option<Value> {
        let (name, note) = (v["name"].as_str()?, v["note"].as_str().unwrap_or(""));
        let id = format!("own:{name}");
        let at = self.jobs.iter().position(|j| j.id == id);
        let part = v["part"].as_f64();
        let phase = match v["state"].as_str()? {
            "off" => return self.jobs.remove(at?).end("gone", None),
            // о том, что кончилось, говорим всегда, даже если раньше сценарий молчал
            how @ ("done" | "fail") => {
                at.map(|n| self.jobs.remove(n));
                return Some(json!({"t": "event", "id": id, "kind": "own", "state": "done", "name": name, "note": note, "failed": how == "fail"}));
            }
            "wait" => Phase::Paused,
            _ if part.is_some() => Phase::Going,
            _ => Phase::Busy,
        };
        let n = match at {
            Some(n) => n,
            None if self.jobs.iter().filter(|j| j.heard.is_some()).count() >= word::MANY => return None,
            None => {
                self.jobs.push(Job { name: name.into(), seen: true, ..Job::new(id, "own", now) });
                self.jobs.len() - 1
            }
        };
        let j = &mut self.jobs[n];
        (j.note, j.heard) = (note.into(), Some(now));
        // пауза без доли оставляет прежнюю
        let part = part.unwrap_or(if phase == Phase::Paused { j.part } else { 0.0 });
        j.set(now, phase, part);
        None
    }

    /// Посмотреть, кто слушает микрофон.
    fn listen(&mut self, now: f64) {
        let Some(m) = &mut self.mic else { return };
        let heard = m.look();
        let busy = !heard.who.is_empty();
        if busy {
            (self.who, self.muted) = (heard.who, heard.muted);
        }
        self.call.turn(now, busy);
        // звонка нет, а долг за нами остался, хоть бы и с прошлого запуска
        if !busy && !self.call.on && m.owes() {
            m.restore();
        }
    }

    /// Всё, что идёт само: размеры, сроки, пропавшие окна.
    fn turn(&mut self, now: f64) -> Vec<Value> {
        let mut out = Vec::new();
        if self.on && self.watch.is_none() && now >= self.retry {
            self.open(now);
        }
        if let Some(l) = &mut self.loads {
            out.extend(l.turn(now));
        }
        let loading = self.loads.as_ref().is_some_and(|l| l.count() > 0);
        let mut n = 0;
        while n < self.jobs.len() {
            if self.jobs[n].heard.is_some_and(|t| now - t > word::SILENT) {
                out.extend(self.jobs.remove(n).end("gone", None));
                continue;
            }
            if !self.jobs[n].alive() {
                out.extend(self.jobs.remove(n).close());
                self.share();
                continue;
            }
            let j = &mut self.jobs[n];
            out.extend(j.turn(now, j.browser && loading));
            if let Some(exe) = j.exe.take_if(|_| j.seen) {
                icon(&j.id, &exe);
            }
            n += 1;
        }
        if self.call.due().is_some_and(|t| now >= t) {
            self.listen(now);
        }
        if !self.call.on || !self.on {
            out.extend(self.hang());
        } else {
            let all: Vec<String> = self.who.iter().map(|w| w.0.clone()).collect();
            let v = json!({"t": "event", "id": "call", "kind": "call", "state": "on", "name": mic::names(&all), "many": all.len() > 1, "muted": self.muted});
            if v != self.said {
                if self.said["name"] != v["name"] {
                    self.who.first().iter().for_each(|w| icon("call", &w.1));
                }
                self.said = v.clone();
                out.push(v);
            }
        }
        out
    }

    /// Через сколько секунд проснуться самим. None: пока Windows не позовёт.
    fn pace(&self, now: f64) -> Option<f64> {
        let loads = self.loads.as_ref().and_then(|l| l.pace());
        let jobs = (!self.jobs.is_empty()).then_some(1.0);
        // под игрой островка не видно, а знать, что скачалось, всё равно надо
        let slow = if crate::HIDDEN.load(Ordering::Relaxed) { 3.0 } else { 0.0 };
        let call = self.call.due().map(|t| (t - now).max(0.0) + 0.01);
        let retry = (self.on && self.watch.is_none() && self.retry < f64::MAX).then(|| (self.retry - now).max(0.1));
        [loads.map(|p| p.max(slow)), jobs.map(|p: f64| p.max(slow)), call, retry].into_iter().flatten().reduce(f64::min)
    }
}

fn watch() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(bell) = CreateEventW(None, false, true, None) else { return LIVE.store(false, Ordering::Release) };
        BELL.store(bell.0 as isize, Ordering::Release);
        let mut hub = Hub { born: Instant::now(), on: false, loads: None, watch: None, retry: 0.0, jobs: Vec::new(), mic: None, call: Default::default(), who: Vec::new(), muted: false, said: Value::Null };
        // в проверках не слушаем: у человека может идти настоящий звонок
        if !view::window::quiet() || std::env::var_os("OSTROVOK_MIC").is_some() {
            hub.mic = mic::Mic::open().ok();
        }
        hub.listen(0.0);
        loop {
            let mut on = vec![bell];
            on.extend(hub.watch.iter().map(|w| w.bell));
            let wait = hub.pace(hub.now()).map_or(INFINITE, |s| Duration::from_secs_f64(s).as_millis() as u32);
            let n = WaitForMultipleObjects(&on, false, wait);
            let now = hub.now();
            let mut out = Vec::new();
            if n.0 == 1 {
                match hub.watch.as_mut().map(|w| w.read()) {
                    Some(Ok(news)) => {
                        let Some(l) = &mut hub.loads else { continue };
                        if news.is_empty() {
                            out.extend(l.lost(now));
                        }
                        for one in news {
                            out.extend(l.heard(now, one));
                        }
                    }
                    // папку удалили или отключили диск
                    _ => hub.watch = None,
                }
            }
            let (mut look, mut find) = (false, false);
            for cmd in std::mem::take(&mut *QUEUE.lock().unwrap()) {
                match cmd {
                    Cmd::On(true) if !hub.on => {
                        hub.on = true;
                        hub.start(now);
                    }
                    Cmd::On(false) => {
                        hub.on = false;
                        hub.stop();
                    }
                    Cmd::On(_) => {}
                    Cmd::Sign(h, load) if hub.on => out.extend(hub.sign(now, h, load)),
                    Cmd::Told(v) if hub.on => out.extend(hub.told(now, &v)),
                    Cmd::Sign(..) | Cmd::Told(_) => {}
                    Cmd::Mic => look = true,
                    Cmd::Mics => (look, find) = (true, true),
                    Cmd::Mute(on) => {
                        hub.mic.iter_mut().for_each(|m| m.mute(on));
                        look = true;
                    }
                }
            }
            if find {
                hub.mic.iter_mut().for_each(|m| m.find());
            }
            if look {
                hub.listen(now);
            }
            out.extend(hub.turn(now));
            for v in &out {
                if v["state"] == "done" && v["kind"] == "load" {
                    picture(v["id"].as_str().unwrap_or(""), v["path"].as_str().unwrap_or(""));
                }
            }
            out.into_iter().for_each(isle::tell);
            if !hub.on && !hub.mic.as_ref().is_some_and(|m| m.owes()) {
                // просьба включить могла прийти только что
                let queue = QUEUE.lock().unwrap();
                if queue.is_empty() {
                    BELL.store(0, Ordering::Release);
                    LIVE.store(false, Ordering::Release);
                    drop(queue);
                    drop(hub);
                    let _ = CloseHandle(bell);
                    return;
                }
                let _ = SetEvent(bell);
            }
        }
    }
}

// ---------- в окне проводника ----------

/// Одно действие с файлами в окне нашего проводника. Он живёт в другом процессе и рассказывает островку, сколько сделано.
pub struct Work {
    id: String,
    what: &'static str,
    name: String,
    /// Когда рассказывали и какую долю.
    said: Mutex<(Option<Instant>, u32)>,
}

impl Work {
    pub fn new(what: &'static str, paths: &[String]) -> Work {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let last = |p: &String| Path::new(p).file_name().map_or(p.clone(), |n| n.to_string_lossy().into_owned());
        let name = match paths {
            [one] => last(one),
            all => format!("{} {}", all.len(), isle::many(all.len(), "объект", "объекта", "объектов")),
        };
        Work { id: format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)), what, name, said: Mutex::new((None, 0)) }
    }

    /// Windows сделала `now` из `all`. Не чаще четырёх раз в секунду: копирование ждать разговоров не должно.
    pub fn step(&self, now: u32, all: u32) {
        let mut said = self.said.lock().unwrap();
        let part = if all > 0 { (now as u64 * 1000 / all as u64).min(1000) as u32 } else { 0 };
        if said.0.is_some_and(|t| t.elapsed() < Duration::from_millis(250) || said.1 == part) {
            return;
        }
        *said = (Some(Instant::now()), part);
        self.send(json!({"state": "on", "name": self.name, "what": self.what, "part": (all > 0).then_some(part as f64 / 1000.0)}));
    }

    /// `path`: что показать в папке. None: прервали или не вышло.
    pub fn end(&self, path: Option<&str>) {
        if self.said.lock().unwrap().0.is_some() {
            self.send(json!({"state": if path.is_some() { "done" } else { "gone" }, "path": path}));
        }
    }

    fn send(&self, mut v: Value) {
        (v["id"], v["pid"]) = (json!(self.id), json!(std::process::id()));
        crate::folders::report(&v.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let mut hub = Hub { born: Instant::now(), on: true, loads: None, watch: None, retry: f64::MAX, jobs: Vec::new(), mic: None, call: Default::default(), who: Vec::new(), muted: false, said: Value::Null };
        let say = |hub: &mut Hub, now: f64, state: &str, part: Value| hub.told(now, &json!({"own": true, "name": "Сборка", "state": state, "part": part, "note": "шаг"}));
        assert!(say(&mut hub, 0.0, "on", json!(0.4)).is_none());
        let v = hub.turn(0.0).remove(0);
        assert_eq!((v["id"].as_str(), v["kind"].as_str(), v["part"].as_f64(), v["note"].as_str()), (Some("own:Сборка"), Some("own"), Some(0.4), Some("шаг")), "видно сразу");
        say(&mut hub, 1.0, "wait", Value::Null);
        let v = hub.turn(1.0).remove(0);
        assert_eq!((v["state"].as_str(), v["part"].as_f64()), (Some("wait"), Some(0.4)), "пауза помнит долю");
        let v = say(&mut hub, 2.0, "fail", Value::Null).unwrap();
        assert_eq!((v["state"].as_str(), v["failed"].as_bool(), hub.jobs.len()), (Some("done"), Some(true), 0));
        assert!(say(&mut hub, 3.0, "done", Value::Null).is_some(), "конец без начала тоже говорим");
        // сценарий замолчал
        say(&mut hub, 4.0, "on", Value::Null);
        assert_eq!(hub.turn(5.0).len(), 1);
        assert_eq!(hub.turn(5.0 + word::SILENT).remove(0)["state"], "gone");
        for n in 0..20 {
            hub.told(6.0, &json!({"own": true, "name": format!("{n}"), "state": "on"}));
        }
        assert_eq!(hub.jobs.len(), word::MANY);
    }

    #[test]
    fn jobs() {
        let mut j = Job::new("app:1".into(), "app", 0.0);
        j.name = "Blender".into();
        for n in 0..3 {
            j.set(n as f64, Phase::Going, n as f64 / 10.0);
            assert!(j.turn(n as f64, false).is_none(), "короткое не показываем");
        }
        j.set(3.0, Phase::Going, 0.3);
        let v = j.turn(3.0, false).unwrap();
        assert_eq!((v["state"].as_str(), v["part"].as_f64(), v["left"].as_f64()), (Some("on"), Some(0.3), Some(7.0)));
        assert!(j.turn(3.0, false).is_none(), "то же самое не повторяем");
        j.set(4.0, Phase::Stuck, 0.3);
        let v = j.turn(4.0, false).unwrap();
        assert_eq!((v["state"].as_str(), v["left"].is_null()), (Some("stuck"), true));
        // прервали на трети
        assert_eq!(j.close().unwrap()["state"], "gone");
        assert!(j.close().is_none());
        j.set(5.0, Phase::Going, 0.97);
        j.turn(9.0, false);
        assert_eq!(j.close().unwrap()["state"], "done");
    }

    #[test]
    fn taken() {
        // браузер качает в «Загрузки»: его доля достаётся загрузке, второго события нет
        let mut j = Job::new("app:1".into(), "app", 0.0);
        j.set(0.0, Phase::Going, 0.1);
        assert!(j.turn(10.0, true).is_none() && j.turn(12.0, false).is_none());
        assert!(j.turn(13.0, false).is_some(), "качает в другую папку: показываем сам браузер");
        assert_eq!(j.turn(14.0, true).unwrap()["state"], "gone");
    }

    #[test]
    fn copying() {
        let mut h = Hub { born: Instant::now(), on: true, loads: None, watch: None, retry: f64::MAX, jobs: Vec::new(), mic: None, call: Default::default(), who: Vec::new(), muted: false, said: Value::Null };
        let me = std::process::id();
        let say = |part: f64| json!({"id": "7-1", "pid": me, "state": "on", "name": "Фото", "what": "copy", "part": part});
        assert!(h.pace(0.0).is_none(), "ничего не идёт: спим");
        for n in 0..4 {
            assert!(h.told(n as f64, &say(n as f64 / 8.0)).is_none());
        }
        let all = h.turn(4.0);
        assert_eq!((all.len(), all[0]["id"].as_str(), all[0]["name"].as_str()), (1, Some("copy:7-1"), Some("Фото")));
        assert_eq!(h.pace(4.0), Some(1.0));
        let v = h.told(5.0, &json!({"id": "7-1", "state": "done", "path": "D:\\Фото"})).unwrap();
        assert_eq!((v["state"].as_str(), v["path"].as_str(), h.jobs.len()), (Some("done"), Some("D:\\Фото"), 0));
        // окно проводника сняли посреди работы
        h.told(6.0, &json!({"id": "8-1", "pid": 0xFFFF_FFF0u32, "state": "on", "part": 0.2}));
        assert!(h.turn(10.0).is_empty() && h.jobs.is_empty());
    }

    #[test]
    fn talks() {
        let w = Work::new("copy", &["D:\\Фото\\лето.jpg".into()]);
        assert_eq!(w.name, "лето.jpg");
        assert_eq!(Work::new("move", &vec![String::new(); 3]).name, "3 объекта");
        assert_eq!(Work::new("move", &vec![String::new(); 12]).name, "12 объектов");
    }
}
