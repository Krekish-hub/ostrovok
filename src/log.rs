//! Журнал работы и отчёт для разработчика: железо, плавность, нагрузка, зависания и сбои.
//! Отчёт ложится на полку по кнопке, а если человек согласился, раз в день уходит разработчику сам.
//! Названий окон, файлов, программ и сетей здесь быть не должно, имя человека вычищает `clean`.
mod crash;
pub mod more;
mod sums;

#[cfg(debug_assertions)]
pub use crash::{dig, drop_dead};
pub use crash::rescue;
use crate::{bright, cells, prefs, sys, update};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::{h, w, Interface, HSTRING, PCWSTR};
use windows::Foundation::Uri;
use windows::Storage::Streams::UnicodeEncoding;
use windows::Web::Http::Filters::HttpBaseProtocolFilter;
use windows::Web::Http::{HttpClient, HttpStringContent};
use windows::Win32::Foundation::{CloseHandle, LocalFree, FILETIME, HLOCAL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Больше журнал не растёт: старая половина уходит в `log-old.txt`, а она в свой черёд пропадает.
const MOST: u64 = 300_000;
/// Сколько журнала попадает в отчёт: в файл и в тот, что уходит сам.
const TAIL: usize = 60_000;
const BRIEF: usize = 16_000;
/// Куда уходят отчёты: адрес формы и имя её поля. Пусто: никуда, и о согласии не спрашиваем.
const FORM: (&str, &str) = ("https://docs.google.com/forms/d/e/1FAIpQLSdi8UdaUDUecsNsmiuy5NPQ07cMVE5RNin_gFHFxmErUBdofw/formResponse", "entry.1335219306");
const DAY: u64 = 24 * 3600;
/// Как часто записываем нагрузку и плавность.
const EVERY: u64 = 600;

/// Папка отчётов: по ней полка узнаёт прежний отчёт.
pub const REPORTS: &str = "\\Ostrovok\\reports\\";

/// Когда главный поток последний раз отвечал, миллисекунды без сна. 0: ещё не начал.
static MAIN: AtomicU64 = AtomicU64::new(0);
/// Когда записали последний большой рывок.
static JERK: AtomicU64 = AtomicU64::new(0);
/// Чей это процесс.
static WHO: Mutex<&str> = Mutex::new("островок");
static FRAMES: Mutex<BTreeMap<&'static str, Frames>> = Mutex::new(BTreeMap::new());
/// Сколько кадров нарисовано с прошлой записи, во всех окнах. Много кадров в покое: что-то не успокоилось.
pub static DRAWN: AtomicU32 = AtomicU32::new(0);
/// Номер главного потока.
static FIRST: AtomicU32 = AtomicU32::new(0);
/// С какой нагрузки (% ядра) записываем, какие потоки её дают.
const HEAVY: f64 = 5.0;

fn file(name: &str) -> PathBuf {
    sys::data_dir().join(name)
}

/// Время, пока компьютер не спал: сон не должен выглядеть зависанием.
pub fn awake() -> u64 {
    let mut t = 0;
    unsafe {
        let _ = QueryUnbiasedInterruptTime(&mut t);
    }
    t / 10_000
}

fn stamp() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:02}.{:02} {:02}:{:02}:{:02}", t.wDay, t.wMonth, t.wHour, t.wMinute, t.wSecond)
}

/// Строка в журнал. Одной записью: пишут сразу несколько процессов.
pub fn note(text: impl AsRef<str>) {
    // тесты идут на обычном компьютере: их выдумкам в настоящем журнале не место
    if cfg!(test) {
        return;
    }
    let line = format!("{} {}: {}\r\n", stamp(), WHO.lock().map_or("?", |w| *w), clean(text.as_ref().trim()).replace('\n', " "));
    let _ = std::fs::create_dir_all(sys::data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(file("log.txt")) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Имя человека и компьютера в отчёте ни к чему.
fn clean(text: &str) -> String {
    let own = |k: &str| std::env::var(k).ok().filter(|v| v.chars().count() > 2);
    let mut out = text.to_string();
    for (what, to) in [("USERPROFILE", "~"), ("USERNAME", "<имя>"), ("COMPUTERNAME", "<компьютер>")] {
        if let Some(v) = own(what) {
            out = out.replace(&v, to).replace(&v.replace('\\', "\\\\"), to);
        }
    }
    out
}

#[derive(Default, Clone, Copy)]
struct Dxgi {
    max_gap: Option<u32>,
    // Provenance of the raw difference. A non-repeat can still be the
    // first sample after a gap; it is not proof of fresh display stats.
    max_without_repeat: Option<u32>,
    max_repeated: Option<u32>,
    split_samples: u64,
    samples: u64,
    repeated: u64,
    unavailable: u64,
    resets: u64,
}

impl Dxgi {
    fn record(&mut self, sample: crate::paint::present::Sample) {
        use crate::paint::present::Sample;
        self.samples += 1;
        self.split_samples += 1;
        match sample {
            Sample::Observed { gap, repeated } => {
                self.max_gap = self.max_gap.max(Some(gap));
                self.repeated += u64::from(repeated);
                if repeated {
                    self.max_repeated = self.max_repeated.max(Some(gap));
                } else {
                    self.max_without_repeat = self.max_without_repeat.max(Some(gap));
                }
            }
            Sample::Unavailable => self.unavailable += 1,
            Sample::Reset => self.resets += 1,
        }
    }

    fn text(&self) -> String {
        if self.samples == 0 { return String::new(); }
        let gap = self.max_gap.map_or_else(|| "неизвестна".to_owned(), |n| format!("до {n} (не очередь)"));
        let mut out = format!(", DXGI разность {gap}, DXGI выборок {}, DXGI повторов {}, DXGI недоступно {}, DXGI несопоставимо {}",
            self.samples, self.repeated, self.unavailable, self.resets);
        if self.split_samples > 0 {
            let value = |gap: Option<u32>| gap.map_or_else(|| "нет в разбивке".to_owned(), |n| format!("до {n}"));
            let _ = write!(out, ", DXGI разбивка {} из {}, DXGI без обнаруженного повтора {}, DXGI при повторе {}",
                self.split_samples, self.samples, value(self.max_without_repeat), value(self.max_repeated));
        } else {
            out += ", DXGI разбивка неизвестна";
        }
        out
    }
}

/// Длительность вызовов API, не занятость GPU и не глубина очереди.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameApi {
    pub end_draw: f32,
    pub present_lock: f32,
    pub present_call: f32,
}

impl FrameApi {
    pub fn from_instants(ours: std::time::Instant, end_draw: std::time::Instant, present: [std::time::Instant; 3]) -> Self {
        let ms = |a: std::time::Instant, b: std::time::Instant| b.saturating_duration_since(a).as_secs_f32() * 1000.0;
        Self { end_draw: ms(ours, end_draw), present_lock: ms(present[0], present[1]), present_call: ms(present[1], present[2]) }
    }

    fn append(self, out: &mut String) {
        let _ = write!(out, ", API wall ms: EndDraw {:.1}, Present lock {:.1}, Present call {:.1}", self.end_draw, self.present_lock, self.present_call);
    }
}

/// Кадры одного окна с прошлой записи.
#[derive(Default, Clone, Copy)]
struct Frames {
    all: u32,
    /// Опоздали больше чем на полкадра.
    late: u32,
    /// Заметный глазу рывок, дольше 50 мс.
    jerk: u32,
    worst: f32,
    draw: f64,
    draw_worst: f32,
    /// Из чего сложился худший кадр: экран, свои расчёты, видеокарта, показ, прочее.
    why: [f32; 5],
    api: Option<FrameApi>,
    /// Число тайм-аутов ожидания экрана.
    missed: u32,
    dxgi: Dxgi,
    /// Что было открыто в худшем кадре.
    place: &'static str,
}

/// С этого в журнале начинается название страницы.
const OPEN: &str = ", в худшем открыто «";

impl Frames {
    fn record(&mut self, place: &'static str, gap: f32, due: f32, draw: f32, parts: [f32; 4], api: Option<FrameApi>) {
        self.all += 1;
        self.late += (gap > due * 1.5 + 1.0) as u32;
        self.jerk += (gap > 50.0) as u32;
        if gap > self.worst {
            let [wait, ours, card, show] = parts;
            (self.worst, self.why, self.place, self.api) = (gap, [wait, ours, card, show, (gap - wait - draw).max(0.0)], place, api);
        }
        self.draw += draw as f64;
        self.draw_worst = self.draw_worst.max(draw);
    }

    fn text(&self, name: &str) -> String {
        let part = self.late as f32 * 100.0 / self.all.max(1) as f32;
        // рывок был: что в худшем кадре заняло больше всего
        let why = ["экран", "свои расчёты", "видеокарта", "показ", "прочее"].iter().zip(self.why).max_by(|a, b| a.1.total_cmp(&b.1));
        let why = why.filter(|_| self.jerk > 0).map_or(String::new(), |(what, ms)| format!(", в худшем {what} {ms:.0}"));
        let mut out = format!("плавность, {name}: кадров {}, опоздало {} ({part:.1} %), рывков {}, худший {:.0} мс{why}, рисование {:.1} мс в среднем, до {:.0}", self.all, self.late, self.jerk, self.worst, self.draw / self.all.max(1) as f64, self.draw_worst);
        // какие страницы открывают, это уже подробности: на них отдельное согласие
        if !self.place.is_empty() && more::on() {
            out += &format!("{OPEN}{}»", self.place);
        }
        if self.missed > 0 {
            out += &format!(", экран не ответил {}", self.missed);
        }
        out += &self.dxgi.text();
        if self.jerk > 0 {
            if let Some(api) = self.api { api.append(&mut out); }
        }
        out
    }
}

/// Экран не ответил вовремя.
pub fn missed(name: &'static str) {
    if let Ok(mut all) = FRAMES.lock() {
        all.entry(name).or_default().missed += 1;
    }
}

/// Выборка счётчиков DXGI, включая недоступные значения и сбросы.
pub fn dxgi(name: &'static str, sample: crate::paint::present::Sample) {
    if let Ok(mut all) = FRAMES.lock() {
        all.entry(name).or_default().dxgi.record(sample);
    }
}

pub fn class(h: HWND) -> String {
    let mut c = [0u16; 40];
    let n = unsafe { GetClassNameW(h, &mut c) }.max(0) as usize;
    String::from_utf16_lossy(&c[..n])
}

pub const DOCK: &str = "док";

/// Имя окна для журнала по его классу.
pub fn name(h: HWND) -> &'static str {
    match class(h).as_str() {
        "OstrovokIsle" => "островок",
        "OstrovokBar" => DOCK,
        "OstrovokFiles" => "проводник",
        "OstrovokManager" => "диспетчер",
        "OstrovokWall" => "обои",
        "OstrovokPal" => "питомец",
        "OstrovokWid" => "виджеты",
        _ => "другое",
    }
}

/// Сколько миллисекунд длится один кадр экрана.
pub fn period() -> f32 {
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let r = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t) }.map(|_| t.rateRefresh);
    r.ok().filter(|r| r.uiNumerator > 0).map_or(16.7, |r| r.uiDenominator as f32 * 1000.0 / r.uiNumerator as f32)
}

/// Кадр во время движения. `gap`: сколько прошло с прошлого, `due`: сколько должно было, `draw`: сколько рисовали.
/// `parts`: сколько ждали экрана, считали сами, ждали видеокарту и показывали.
pub fn frame(name: &'static str, place: &'static str, gap: f32, due: f32, draw: f32, parts: [f32; 4]) {
    frame_with_api(name, place, gap, due, draw, parts, None);
}

pub fn frame_with_api(name: &'static str, place: &'static str, gap: f32, due: f32, draw: f32, parts: [f32; 4], api: Option<FrameApi>) {
    let Ok(mut all) = FRAMES.lock() else { return };
    all.entry(name).or_default().record(place, gap, due, draw, parts, api);
    drop(all);
    // время рывка помогает понять, что его вызвало; чаще раза в минуту не пишем
    if gap > 150.0 && awake().saturating_sub(JERK.load(Ordering::Relaxed)) > 60_000 {
        JERK.store(awake(), Ordering::Relaxed);
        note(jerk_text(name, gap, draw, parts, api));
    }
}

fn jerk_text(name: &str, gap: f32, draw: f32, parts: [f32; 4], api: Option<FrameApi>) -> String {
    let [wait, ours, card, show] = parts;
    let mut out = format!("рывок {gap:.0} мс, {name}: экран {wait:.0}, свои расчёты {ours:.0}, видеокарта {card:.0}, показ {show:.0}, прочее {:.0}", (gap - wait - draw).max(0.0));
    if let Some(api) = api { api.append(&mut out); }
    out
}

#[cfg(test)]
mod api_timing_tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn dock_api_wall_split() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let api = FrameApi::from_instants(t, at(180), [at(180), at(186), at(190)]);
        assert_eq!(api, FrameApi { end_draw: 180.0, present_lock: 6.0, present_call: 4.0 });
        assert_eq!(FrameApi::from_instants(t, t, [t, t, t]), FrameApi { end_draw: 0.0, present_lock: 0.0, present_call: 0.0 });
        let parts = [50.0, 10.0, 180.0, 10.0];
        let old = "рывок 250 мс, док: экран 50, свои расчёты 10, видеокарта 180, показ 10, прочее 0";
        assert_eq!(jerk_text("док", 250.0, 200.0, parts, None), old);
        assert_eq!(jerk_text("док", 250.0, 200.0, parts, Some(api)), format!("{old}, API wall ms: EndDraw 180.0, Present lock 6.0, Present call 4.0"));
    }

    #[test]
    fn dock_api_worst_record_and_legacy_parser() {
        let api = FrameApi { end_draw: 30.0, present_lock: 40.0, present_call: 10.0 };
        let mut f = Frames::default();
        f.record("", 80.0, 10.0, 80.0, [0.0, 0.0, 30.0, 50.0], Some(api));
        f.record("", 60.0, 10.0, 60.0, [0.0, 0.0, 60.0, 0.0], None);
        assert_eq!(f.api, Some(api));
        f.dxgi.samples = 2;
        f.dxgi.unavailable = 1;
        f.dxgi.resets = 1;
        let with = f.text("док");
        let mut legacy = f;
        legacy.api = None;
        let without = legacy.text("док");
        assert_eq!(with, format!("{without}, API wall ms: EndDraw 30.0, Present lock 40.0, Present call 10.0"));
        let sum = |s| sums::sums(&format!("01.01 00:00:00 островок: {s}\n"));
        assert_eq!(sum(&with), sum(&without));
        assert!(sum(&with).contains("DXGI несопоставимо 1"));
        f.record("", 100.0, 10.0, 100.0, [0.0, 0.0, 100.0, 0.0], None);
        assert!(f.api.is_none());
        assert!(!f.text("док").contains("API wall ms"));
    }
}

/// Записать накопленную плавность. Пара кадров ни о чём не говорит, ждём, пока наберётся.
fn flush(least: u32) {
    let ready: Vec<_> = {
        let Ok(mut all) = FRAMES.lock() else { return };
        let names: Vec<_> = all.iter().filter(|f| f.1.all >= least).map(|f| *f.0).collect();
        names.into_iter().filter_map(|n| all.remove(n).map(|f| (n, f))).collect()
    };
    ready.iter().for_each(|(n, f)| note(f.text(n)));
}

/// Такты процесса (100 нс), своя память в МБ, открытые дескрипторы, объекты рисования.
fn weight() -> (u64, u64, u32, u32) {
    unsafe {
        let me = GetCurrentProcess();
        let (mut a, mut b, mut kernel, mut user) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
        let _ = GetProcessTimes(me, &mut a, &mut b, &mut kernel, &mut user);
        let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        let _ = GetProcessMemoryInfo(me, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb);
        let mut handles = 0;
        let _ = GetProcessHandleCount(me, &mut handles);
        (t(kernel) + t(user), m.PrivateUsage as u64 >> 20, handles, GetGuiResources(me, GR_GDIOBJECTS) + GetGuiResources(me, GR_USEROBJECTS))
    }
}

/// Потоки этого процесса: имя и сколько процессора потратили (100 нс).
fn threads() -> Vec<(u32, String, u64)> {
    let mut out = Vec::new();
    unsafe {
        let me = GetCurrentProcessId();
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return out };
        let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(all, &mut t).is_ok();
        while more {
            if t.th32OwnerProcessID == me {
                if let Ok(h) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, t.th32ThreadID) {
                    let (mut a, mut b, mut kernel, mut user) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
                    let _ = GetThreadTimes(h, &mut a, &mut b, &mut kernel, &mut user);
                    let spent = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
                    let name = GetThreadDescription(h).ok().map(|n| {
                        let name = n.to_string().unwrap_or_default();
                        let _ = LocalFree(Some(HLOCAL(n.0 as _)));
                        name
                    });
                    out.push((t.th32ThreadID, name.unwrap_or_default(), spent(kernel) + spent(user)));
                    let _ = CloseHandle(h);
                }
            }
            more = Thread32Next(all, &mut t).is_ok();
        }
        let _ = CloseHandle(all);
    }
    out
}

/// Первые слова имён наших потоков. Чужие программы заводят у нас и свои, а их названиям в отчёте не место.
const OURS: [&str; 36] = [
    "audio", "bar", "bright", "cells", "clips", "dock", "drag", "events", "find", "folders", "game", "hours", "instead", "isle", "jot", "log", "media", "mixer", "pal", "piles", "played", "rescue", "sensors", "shelf", "shots", "start", "startup", "sys", "taskbar", "tint", "update", "wid", "вопрос", "курсы", "погода", "тексты",
];

/// Кто был занят: первые три потока за `long` мс между двумя списками.
fn busy(was: &[(u32, String, u64)], now: &[(u32, String, u64)], long: u64) -> String {
    let main = FIRST.load(Ordering::Relaxed);
    let mut all: Vec<(f64, &str)> = now.iter().map(|(id, name, t)| {
        let old = was.iter().find(|w| w.0 == *id).map_or(0, |w| w.2);
        let who = match name.as_str() {
            _ if *id == main => "главный",
            "" => "без имени",
            // потоки видеокарты называет сама Windows
            n if OURS.contains(&n.split(' ').next().unwrap_or("")) || n.starts_with("D3D") => n,
            _ => "посторонний",
        };
        (t.saturating_sub(old) as f64 / 100.0 / long.max(1) as f64, who)
    }).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.iter().take(3).filter(|a| a.0 >= 0.5).map(|(v, name)| format!("{name} {v:.1} %")).collect::<Vec<_>>().join(", ")
}

/// Главный поток жив: зовётся раз в секунду.
pub fn alive() {
    MAIN.store(awake().max(1), Ordering::Relaxed);
}

/// Процесс `who` начал работу. Островок (`main`) ещё и следит, чтобы главный поток не завис.
pub fn open(who: &'static str, main: bool) {
    if let Ok(mut w) = WHO.lock() {
        *w = who;
    }
    FIRST.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    if main {
        if std::fs::metadata(file("log.txt")).is_ok_and(|m| m.len() > MOST) {
            let _ = std::fs::rename(file("log.txt"), file("log-old.txt"));
        }
        // метку снимает `close`: осталась, значит закрыться по-хорошему не дали
        if file("open").exists() {
            note("прошлый раз закрылся не сам: сняли задачу или пропало питание");
        }
        let _ = std::fs::create_dir_all(sys::data_dir());
        let _ = std::fs::write(file("open"), "");
    } else {
        // у островка свой порядок на случай сбоя, см. `catch_falls`
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |why| {
            note(format!("сбой: {why}"));
            usual(why);
        }));
    }
    if main {
        fallen();
    }
    crash::arm(who);
    note(format!("начал, версия {}", update::VERSION));
    let _ = std::thread::Builder::new().name("log".into()).spawn(move || watch(main));
}

/// Окно показалось: сколько прошло с запуска программы.
pub fn seen() {
    unsafe {
        let (mut born, mut b, mut c, mut d) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
        let now = GetSystemTimeAsFileTime();
        let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        if GetProcessTimes(GetCurrentProcess(), &mut born, &mut b, &mut c, &mut d).is_ok() {
            note(format!("окно открылось через {} мс", t(now).saturating_sub(t(born)) / 10_000));
        }
    }
}

/// Сбой. Новый островок не должен записать его второй раз.
pub fn fell(why: &str) {
    note(format!("сбой: {why}"));
    let _ = std::fs::remove_file(file("open"));
}

/// Записать тяжёлые сбои: свои прошлые и помощников.
fn fallen() {
    crash::told().iter().for_each(|c| note(format!("тяжёлый сбой: {c}")));
}

/// Обычное закрытие.
pub fn close(main: bool) {
    flush(1);
    note("закрылся");
    if main {
        more::counted(true);
        let _ = std::fs::remove_file(file("open"));
    }
}

fn watch(main: bool) {
    let (mut was, mut at, mut next, mut stuck) = (weight(), awake(), 60, None);
    let mut share = Share { born: at, next: 0 };
    let mut before = threads();
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let now = awake();
        let seen = MAIN.load(Ordering::Relaxed);
        if main && seen != 0 {
            match stuck {
                None if now.saturating_sub(seen) > 6000 => {
                    note("главный поток не отвечает больше 6 с");
                    stuck = Some(seen);
                }
                Some(from) if seen != from => {
                    note(format!("главный поток снова отвечает, молчал {} с", (seen - from) / 1000));
                    stuck = None;
                }
                _ => {}
            }
        }
        if main {
            share.turn(now);
        }
        if now.saturating_sub(at) < next * 1000 {
            continue;
        }
        let w = weight();
        let load = (w.0 - was.0) as f64 / 100.0 / (now - at) as f64;
        let game = if main && crate::HIDDEN.load(Ordering::Relaxed) { ", игра на весь экран" } else { "" };
        let video = crate::paint::video().map_or(String::new(), |v| format!(", видеопамять {v} МБ"));
        note(format!("нагрузка {load:.1} % ядра, кадров {}, память {} МБ{video}, дескрипторов {}, объектов {}, занято памяти компьютера {} %{game}", DRAWN.swap(0, Ordering::Relaxed), w.1, w.2, w.3, sys::ram()));
        flush(200);
        let after = threads();
        if load >= HEAVY {
            note(format!("заняты потоки: {}", busy(&before, &after, now - at)));
        }
        before = after;
        if main {
            fallen();
            more::counted(true);
        }
        (was, at, next) = (w, now, EVERY);
    }
}

fn form() -> Option<(String, String)> {
    #[cfg(debug_assertions)]
    if let Some((to, field)) = std::env::var("OSTROVOK_FORM").ok().as_deref().and_then(|v| v.split_once('|')) {
        return Some((to.into(), field.into()));
    }
    // отладочная сборка в настоящую форму не пишет
    (!FORM.0.is_empty() && !cfg!(debug_assertions)).then(|| (FORM.0.into(), FORM.1.into()))
}

/// Островку при запуске: можно ли отправлять отчёты и под каким номером они придут.
pub fn about() -> Value {
    json!({"t": "share", "can": form().is_some(), "code": code()})
}

/// Случайный номер компьютера: по нему видно, что отчёты с одного места. О человеке он не говорит ничего.
fn code() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| {
        let old = std::fs::read_to_string(file("code")).ok().filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()));
        old.unwrap_or_else(|| {
            use std::hash::{BuildHasher, Hasher};
            let new = format!("{:06X}", std::hash::RandomState::new().build_hasher().finish() & 0xFF_FFFF);
            let _ = std::fs::write(file("code"), &new);
            new
        })
    })
}

/// На весь экран открыто что-то, кроме браузера: скорее всего игра, ей не мешаем ничем.
fn game() -> bool {
    let front = class(unsafe { GetForegroundWindow() });
    sys::fullscreen() && !crate::game::browser(&front)
}

/// После прошлого вопроса прошло полдня. Оба времени в миллисекундах, как их пишет островок.
/// Прошлый раз оказался в будущем: часы переводили, ждать его незачем.
fn rested(asked: f64, now: f64) -> bool {
    asked > now || now - asked > DAY as f64 * 500.0
}

/// Отметка, важно её время. Пустой файл поверх пустого Windows не трогает, и время остаётся прежним:
/// до 2.11.0 со второго дня отчёт из-за этого уходил каждые полчаса, а не раз в сутки.
fn mark(path: &std::path::Path) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let _ = std::fs::write(path, now.to_string());
}

/// Отчёты, которые уходят сами.
struct Share {
    born: u64,
    /// Раньше не пробовать.
    next: u64,
}

impl Share {
    fn turn(&mut self, now: u64) {
        let up = (now - self.born) / 1000;
        let all = prefs::all();
        let yes = |k: &str| all.get(k).and_then(Value::as_bool);
        // подробности: отдельное согласие. Кто разрешил только короткий отчёт, такой и отправляет
        let full = yes("share") == Some(true) && yes("share-more") == Some(true);
        more::allow(full);
        // в проверке ждать некогда
        let (ask, day, fell) = if cfg!(debug_assertions) && std::env::var_os("OSTROVOK_FORM").is_some() { (1, 3, 3) } else { (60, 600, 120) };
        if up < ask || now < self.next || form().is_none() {
            return;
        }
        let age = |name: &str| std::fs::metadata(file(name)).and_then(|m| m.modified()).ok().map(|t| t.elapsed().map_or(0, |a| a.as_secs()));
        let share = yes("share");
        // спрашиваем, пока не ответят, но не чаще двух раз в день
        if share.is_none() || share == Some(true) && yes("share-more").is_none() {
            let asked = all.get("share-asked").and_then(Value::as_f64).unwrap_or(0.0);
            let today = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            if rested(asked, today) && !game() {
                crate::isle::tell(json!({"t": "share", "ask": true, "more": share.is_some()}));
            }
        }
        match share {
            None | Some(false) => {}
            Some(true) => {
                let sent = age("sent");
                // после сбоя ждать завтрашнего дня незачем
                let broke = age("fall.txt").is_some_and(|f| sent.is_none_or(|s| f < s));
                if !(sent.is_none_or(|s| s >= DAY) && up >= day || broke && up >= fell) || game() {
                    return;
                }
                self.next = now + 1800 * 1000;
                std::thread::spawn(move || match send(&text(BRIEF, full)) {
                    Ok(()) => {
                        mark(&file("sent"));
                        // дальше считаем заново
                        more::forget();
                        note("отчёт отправлен");
                    }
                    Err(e) => note(format!("отчёт не отправлен, код {:08X}", e.code().0)),
                });
            }
        }
    }
}

/// Одно поле формы в том виде, в каком его шлёт браузер.
fn field(name: &str, value: &str) -> String {
    let mut out = format!("{name}=");
    for b in value.bytes() {
        match b {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'.' | b'_' => out.push(b as char),
            b' ' => out.push('+'),
            _ => drop(write!(out, "%{b:02X}")),
        }
    }
    out
}

fn send(t: &str) -> windows::core::Result<()> {
    let Some((to, name)) = form() else { return Ok(()) };
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let way = HttpBaseProtocolFilter::new()?;
    way.SetAllowUI(false)?;
    let what = HttpStringContent::CreateFromStringWithEncodingAndMediaType(&HSTRING::from(field(&name, t)), UnicodeEncoding::Utf8, h!("application/x-www-form-urlencoded"))?;
    HttpClient::Create(&way)?.PostAsync(&Uri::CreateUri(&HSTRING::from(to))?, &what)?.join()?.EnsureSuccessStatusCode()?;
    Ok(())
}

fn reg(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<String> {
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 512u32);
        if RegGetValueW(root, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_ok() {
            return Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]).trim().into());
        }
        let (mut v, mut n) = (0u32, 4u32);
        RegGetValueW(root, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)).is_ok().then(|| v.to_string())
    }
}

/// Видеокарты: название, своя память, версия драйвера.
fn cards(out: &mut String) {
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return };
        // виртуальный экран (стриминг, удалённый доступ) Windows показывает ещё одной такой же видеокартой
        let mut all: Vec<(String, u32)> = Vec::new();
        for n in 0.. {
            let Ok(a) = f.EnumAdapters1(n) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            // запасное рисование процессором Windows показывает всегда
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 && n > 0 {
                continue;
            }
            let end = d.Description.iter().position(|c| *c == 0).unwrap_or(0);
            let v = a.CheckInterfaceSupport(&IDXGIDevice::IID).unwrap_or(0);
            let one = format!("{}, память {} МБ, драйвер {}.{}.{}.{}", String::from_utf16_lossy(&d.Description[..end]), d.DedicatedVideoMemory >> 20, v >> 48, v >> 32 & 0xFFFF, v >> 16 & 0xFFFF, v & 0xFFFF);
            match all.iter_mut().find(|a| a.0 == one) {
                Some(a) => a.1 += 1,
                None => all.push((one, 1)),
            }
        }
        for (one, n) in all {
            let _ = writeln!(out, "Видеокарта: {one}{}", if n > 1 { format!(", в списке Windows {n} раза") } else { String::new() });
        }
    }
}

unsafe extern "system" fn screen(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> windows::core::BOOL {
    let out = &mut *(out.0 as *mut String);
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let (mut x, mut y) = (96, 96);
    let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    if GetMonitorInfoW(m, &mut i.monitorInfo).as_bool() && EnumDisplaySettingsW(PCWSTR(i.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
        let main = if i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0 { ", главный" } else { "" };
        let _ = writeln!(out, "Экран: {}x{}, {} Гц, масштаб {} %{main}", mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency, x * 100 / 96);
    }
    true.into()
}

/// Настройки, от которых зависит скорость и вид. Закреплённые программы, файлы и прочее личное не берём.
fn choice() -> String {
    let all = prefs::all();
    let own = |k: &str| all.get(k).filter(|v| !v.is_null()).map(|v| format!("{k} {v}"));
    let dock = all.get("dock").map(|d| ["hide", "size", "grow", "tray", "live", "shape", "paint", "snow"].iter().filter(|k| !d[**k].is_null()).map(|k| format!("{k} {}", d[*k])).collect::<Vec<_>>().join(", "));
    let mut list: Vec<String> = ["bar", "look", "wall", "win", "upd", "notes", "track", "pet", "pet.id", "pet.desk", "rest", "rings", "shift", "tired"].iter().filter_map(|k| own(k)).collect();
    list.extend(dock.filter(|d| !d.is_empty()).map(|d| format!("док: {d}")));
    // карточки: только сколько их и на скольких экранах; вечерняя смена вида: включена ли и поправлена ли руками
    if let Some(cards) = all.get("wid.list").and_then(Value::as_array).filter(|l| !l.is_empty()) {
        let on: std::collections::HashSet<_> = cards.iter().map(|c| c["screen"].as_str()).collect();
        list.push(format!("карточек {}{}, экранов у них {}", cards.len(), if all.get("wid") == Some(&json!(true)) { "" } else { " (выключены)" }, on.len()));
    }
    if let Some(d) = all.get("dusk").filter(|d| d["on"] == true) {
        list.push(format!("вечером другой вид, поправлено руками {}", d["own"].as_object().map_or(0, |m| m.len())));
    }
    list.join("; ").replace('"', "")
}

fn iron(full: bool) -> String {
    let mut out = String::new();
    let win = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let v = |n| reg(HKEY_LOCAL_MACHINE, win, n).unwrap_or_default();
    let build = v(w!("CurrentBuild"));
    let _ = writeln!(out, "Windows {} {}, сборка {build}.{}", if build.parse().unwrap_or(0) >= 22000 { 11 } else { 10 }, v(w!("DisplayVersion")), v(w!("UBR")));
    let cpu = reg(HKEY_LOCAL_MACHINE, w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("ProcessorNameString")).unwrap_or_default();
    let _ = writeln!(out, "Процессор: {cpu}, потоков {}", std::thread::available_parallelism().map_or(0, |n| n.get()));
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    let _ = writeln!(out, "Память: {:.0} ГБ, занято {} %", m.ullTotalPhys as f64 / (1u64 << 30) as f64, m.dwMemoryLoad);
    cards(&mut out);
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(screen), LPARAM(&mut out as *mut _ as isize));
        let mut moves = windows::core::BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut moves as *mut _ as _), Default::default());
        let far = GetSystemMetrics(SM_REMOTESESSION) != 0;
        let _ = writeln!(out, "Кадр экрана {:.1} мс, анимации Windows {}{}", period(), if moves.as_bool() { "включены" } else { "выключены" }, if far { ", удалённый рабочий стол" } else { "" });
    }
    let _ = writeln!(out, "Питание: {}", match sys::battery() {
        (None, _) => "от сети, батареи нет".into(),
        (Some(p), ac) => format!("{}, батарея {p} %", if ac { "от сети" } else { "от батареи" }),
    });
    let _ = writeln!(out, "Яркость: {}", bright::how());
    if full {
        out += &more::about();
        let _ = writeln!(out, "Заряд: {}", cells::probe());
    }
    out
}

/// Последние `most` байт, с начала строки.
fn tail(t: &str, most: usize) -> &str {
    let mut from = t.len().saturating_sub(most);
    while !t.is_char_boundary(from) {
        from += 1;
    }
    if from == 0 { t } else { t[from..].split_once('\n').map_or("", |s| s.1) }
}

/// Готовый текст отчёта, журнала в нём не больше `most` байт. `full`: с подробностями.
fn text(most: usize, full: bool) -> String {
    flush(1);
    fallen();
    let w = weight();
    let read = |n: &str| std::fs::read(file(n)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let log = read("log-old.txt") + &read("log.txt");
    let many = |what: &str| log.lines().filter(|l| l.contains(what)).count();
    let mut out = format!("Отчёт островка {}, компьютер {}, {}\nБез имён, названий окон, файлов и программ. Можно открыть и прочитать.\n\n", update::VERSION, code(), stamp());
    let _ = writeln!(out, "Сбоев: {}, закрылся не сам: {}, зависаний: {}, пропаж видеокарты: {}, больших рывков: {}", many("сбой: "), many("закрылся не сам"), many("поток не отвечает"), many("видеокарта пропала"), many(": рывок "));
    let _ = writeln!(out, "Сейчас: память {} МБ, дескрипторов {}, объектов {}\n", w.1, w.2, w.3);
    out += &iron(full);
    let _ = writeln!(out, "Настройки: {}\n", choice());
    let fall = read("fall.txt");
    if !fall.is_empty() {
        let _ = writeln!(out, "Последний сбой: {fall}\n");
    }
    let log = if full { log } else { bare(&log) };
    let sums = sums::sums(&log);
    out += &sums;
    out += "\nЖурнал:\n";
    // вместе не больше прежнего: у формы есть предел
    // согласие забрали, а в журнале ещё есть строчки, записанные при нём
    out += tail(&sums::pack(&log), most.saturating_sub(sums.len()));
    clean(&out).replace("\r\n", "\n").replace('\n', "\r\n")
}

/// Журнал без названий страниц: они только для подробного отчёта.
fn bare(log: &str) -> String {
    let mut out = String::with_capacity(log.len());
    for line in log.split_inclusive('\n') {
        let mut rest = line;
        while let Some((before, page)) = rest.split_once(OPEN) {
            out += before;
            rest = page.split_once('»').map_or_else(|| &page[page.trim_end_matches(['\r', '\n']).len()..], |(_, suffix)| suffix);
        }
        out += rest;
    }
    out
}

/// Складывает отчёт в файл и говорит, где он. Монитор и мышь отвечают не сразу, поэтому не из главного потока.
pub fn report() -> Option<PathBuf> {
    let dir = file("reports");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let t = unsafe { GetLocalTime() };
    let path = dir.join(format!("Отчёт островка {:02}.{:02} {:02}-{:02}.txt", t.wDay, t.wMonth, t.wHour, t.wMinute));
    // метка в начале нужна Блокноту, чтобы русский текст открылся как надо
    // этот отчёт человек прочитает и отдаст сам, поэтому он всегда полный
    std::fs::write(&path, format!("\u{feff}{}", text(TAIL, true))).ok()?;
    Some(path)
}

/// Что решила Windows: сообщения, которые помогают понять чужой компьютер.
pub fn heard(v: &Value) {
    match v["t"].as_str() {
        Some("update") if v["state"] != "none" => note(format!("обновление: {} {}", v["state"].as_str().unwrap_or(""), v["v"].as_str().unwrap_or(""))),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_need_a_yes() {
        assert_eq!(bare(&format!("ok{OPEN}A»{OPEN}B»!")), "ok!");
        assert_eq!(bare(&format!("ok{OPEN}A\r\nnext")), "ok\r\nnext");
        let log = "27.12 1:00 островок: плавность, островок: кадров 9, до 2, в худшем открыто «Погода», в очереди до 3\r\n27.12 1:01 островок: закрылся\r\n";
        assert_eq!(bare(log), "27.12 1:00 островок: плавность, островок: кадров 9, до 2, в очереди до 3\r\n27.12 1:01 островок: закрылся\r\n");
    }

    #[test]
    fn marks() {
        let path = std::env::temp_dir().join(format!("ostrovok-mark-{}", std::process::id()));
        // отметка прежних версий: пустая и вчерашняя
        std::fs::write(&path, "").unwrap();
        for _ in 0..2 {
            std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now() - Duration::from_secs(90_000))).unwrap();
            mark(&path);
            assert!(std::fs::metadata(&path).unwrap().modified().unwrap().elapsed().map_or(true, |a| a.as_secs() < 60));
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn asks_again() {
        let (now, hour) = (1_798_103_870_441.0, 3_600_000.0);
        assert!(rested(0.0, now) && rested(now - 13.0 * hour, now) && rested(now + hour, now));
        assert!(!rested(now, now) && !rested(now - 11.0 * hour, now));
    }

    #[test]
    fn loads() {
        let t = |id, name: &str, ms: u64| (id, name.to_string(), ms * 10_000);
        let was = [t(5, "isle", 100), t(6, "Overlay hook", 0), t(7, "", 0)];
        let now = [t(5, "isle", 1100), t(6, "Overlay hook", 500), t(7, "", 200), t(8, "sys watch_cursor", 100), t(9, "media", 1)];
        // чужое имя не называем, новый поток считаем целиком
        assert_eq!(busy(&was, &now, 10_000), "isle 10.0 %, посторонний 5.0 %, без имени 2.0 %");
        assert_eq!(busy(&now, &now, 10_000), "");
        assert!(threads().iter().any(|t| t.0 == unsafe { GetCurrentThreadId() }));
    }

    #[test]
    fn private() {
        let (home, me) = (std::env::var("USERPROFILE").unwrap(), std::env::var("USERNAME").unwrap());
        let t = clean(&format!("нет файла {home}\\a.txt и {}\\\\b.txt", home.replace('\\', "\\\\")));
        assert!(!t.contains(&me) && t.contains("~\\a.txt"), "{t}");
    }

    #[test]
    fn end() {
        assert_eq!(tail("один\nдва\nтри", 100), "один\nдва\nтри");
        assert_eq!(tail("один\nдва\nтри", 11), "три");
        assert_eq!(tail("одна длинная строка", 5), "");
    }

    #[test]
    fn mail() {
        assert_eq!(field("entry.1", "Да, 5 %\r\nok"), "entry.1=%D0%94%D0%B0%2C+5+%25%0D%0Aok");
    }

    #[test]
    fn smooth() {
        for gap in [4.2, 4.2, 8.0, 60.0] {
            frame("проверка", "", gap, 4.2, 1.0, [0.0; 4]);
        }
        let f = FRAMES.lock().unwrap()["проверка"];
        assert_eq!((f.all, f.late, f.jerk, f.worst), (4, 2, 1, 60.0));
        assert!(f.text("док").contains("кадров 4, опоздало 2 (50.0 %), рывков 1, худший 60 мс"), "{}", f.text("док"));
    }
}
