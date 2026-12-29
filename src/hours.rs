//! Экранное время: сколько часов в день ушло на каждую программу. Отдельная часть, сначала выключена, и выключенная
//! не делает ничего: ни потока, ни файла, ни места в памяти. Включённая раз в пять секунд смотрит, чьё окно впереди
//! и есть ли за компьютером человек, а в файл дописывает раз в пять минут.
//! Названия окон, вкладок и сайтов не читаем: браузер это одна программа. Клавиатуру и мышь не слушаем: у Windows
//! спрашиваем только, когда был последний ввод и где курсор. В журнал и отчёт ни имён, ни путей не попадает.
use crate::bar::when::Moment;
use crate::parts::{self, Kept};
use crate::sys::{self, Flag};
use crate::{log, start, tasks};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HANDLE, POINT};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ключ в файле настроек.
const KEY: &str = "hours";
/// Сколько миллисекунд спим между взглядами и сколько копим, прежде чем записать.
const STEP: u64 = 5_000;
const OFTEN: u64 = 300_000;
/// Больше дней и программ не храним: уходят самые старые дни и программы, которые давно не открывали.
const KEEP: usize = 400;
const MANY: usize = 300;

static KEPT: Kept = Kept::new(true);
/// Пора уходить: поток не досыпает, а просыпается сразу.
static OFF: Flag = Flag::new();
static FRESH: Mutex<Fresh> = Mutex::new(Fresh { sure: Vec::new(), wait: Vec::new() });

/// Включить или выключить. Собранное остаётся, пока его не сотрут.
pub fn turn(on: bool) {
    OFF.set(!on);
    if KEPT.flip(on) && on {
        parts::keep(&KEPT, "hours", watch);
    }
}

/// Островок записал настройку: вдруг это наша.
pub fn heard(v: &Value) {
    if v["k"] == KEY {
        turn(v["v"] == true);
    }
}

// ---------- что записано ----------

/// Программа: путь, имя и секунды по дням. День это число дней от 1.1.1970 по часам компьютера.
#[derive(Clone, PartialEq, Debug)]
pub struct App {
    pub path: String,
    pub name: String,
    pub days: Vec<(i32, f64)>,
}

/// Всё собранное. По часам храним только один день, последний: это 24 числа.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Store {
    pub day: i32,
    pub hours: [f64; 24],
    pub apps: Vec<App>,
}

/// Несколько секунд за одной программой.
#[derive(Clone, PartialEq, Debug)]
struct Bit {
    path: String,
    name: String,
    day: i32,
    hour: usize,
    secs: f64,
}

/// Насчитано, но ещё не записано. `wait`: с последнего признака человека, вдруг он уже ушёл.
struct Fresh {
    sure: Vec<Bit>,
    wait: Vec<Bit>,
}

impl Fresh {
    fn turn(&mut self, seen: Seen, new: Option<Bit>) {
        match seen {
            Seen::Here => std::mem::take(&mut self.wait).into_iter().chain(new).for_each(|b| note(&mut self.sure, b)),
            Seen::Wait => new.into_iter().for_each(|b| note(&mut self.wait, b)),
            // ушёл: минуты, которые успели насчитать без него, не его
            Seen::Gone => self.wait.clear(),
        }
    }

    fn save(&mut self) {
        if self.sure.is_empty() {
            return;
        }
        self.flush(&file());
    }

    fn flush(&mut self, path: &Path) {
        let Some(mut all) = open(path) else { return };
        self.sure.iter().for_each(|b| put(&mut all, b));
        trim(&mut all);
        let text = pack(&all).to_string();
        if sys::keep(path, &text).is_ok() {
            self.sure.clear();
            if sys::keep(&path.with_extension("bak"), &text).is_err() {
                crate::log::note("ошибка копии статистики");
            }
        } else {
            crate::log::note("статистика ожидает записи");
        }
    }
}

fn note(list: &mut Vec<Bit>, new: Bit) {
    match list.iter_mut().find(|b| (b.day, b.hour) == (new.day, new.hour) && b.path == new.path) {
        Some(b) => b.secs += new.secs,
        None => list.push(new),
    }
}

fn file() -> PathBuf {
    sys::data_dir().join("hours.json")
}

/// None: файл есть, но сейчас не читается (его держит антивирус или резервная копия). Писать поверх нельзя, пропал бы весь год.
fn load() -> Option<Store> {
    // тестам настоящие записи не нужны
    if cfg!(test) { Some(Store::default()) } else { open(&file()) }
}

fn open(file: &Path) -> Option<Store> {
    let text = match std::fs::read(file) {
        Ok(t) => t,
        Err(e) => return (e.kind() == std::io::ErrorKind::NotFound).then(Store::default),
    };
    serde_json::from_slice(&text).ok().and_then(|v| parse(&v)).or_else(|| {
        // свет погас во время записи: откладываем в сторону, а не затираем
        let backup = file.with_extension("bak");
        if backup.try_exists().ok()? {
            let old = serde_json::from_slice(&std::fs::read(backup).ok()?).ok().and_then(|v| parse(&v))?;
            std::fs::copy(file, file.with_extension("bad")).ok()?;
            return Some(old);
        }
        std::fs::rename(file, file.with_extension("bad")).ok().map(|_| Store::default())
    })
}

/// Записанное вместе с тем, что ещё не записано: страница показывает время до этой минуты.
pub fn read() -> Store {
    let fresh = FRESH.lock().unwrap();
    let mut all = load().unwrap_or_default();
    fresh.sure.iter().chain(&fresh.wait).for_each(|b| put(&mut all, b));
    call(&mut all, &crate::played::read());
    all
}

/// Игра в свойствах файла часто зовётся как сам файл («cs2»), а история игр знает её настоящее имя.
fn call(all: &mut Store, games: &[crate::played::Game]) {
    for a in &mut all.apps {
        if let Some(g) = games.iter().find(|g| g.path.eq_ignore_ascii_case(&a.path) && !g.name.is_empty()) {
            a.name = g.name.clone();
        }
    }
}

/// Дописать насчитанное: программу закрывают.
pub fn save() {
    FRESH.lock().unwrap().save();
}

pub fn wipe() {
    let mut fresh = FRESH.lock().unwrap();
    (fresh.sure, fresh.wait) = (Vec::new(), Vec::new());
    if !cfg!(test) {
        // и отложенную испорченную копию: стереть значит стереть
        ["bak", "json", "bad"].iter().for_each(|end| drop(std::fs::remove_file(file().with_extension(end))));
    }
}

/// Многие программы обновляются в новую папку (`app-1.0.9030`): номер версии в пути не сравниваем, иначе после каждого
/// обновления в списке появлялась бы ещё одна такая же.
fn root(path: &str) -> String {
    let mut out = String::new();
    let mut left = path;
    while let Some(c) = left.chars().next() {
        let n = left.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(left.len());
        if n > 0 && left[..n].trim_matches('.').contains('.') {
            out.push('#');
            left = &left[n..];
        } else {
            let n = n.max(c.len_utf8());
            out += &left[..n].to_lowercase();
            left = &left[n..];
        }
    }
    out
}

fn put(all: &mut Store, b: &Bit) {
    if all.day != b.day {
        (all.day, all.hours) = (b.day, [0.0; 24]);
    }
    // часы могли перевести назад: в часе всё равно не больше часа, а в сутках не больше суток
    let whole: f64 = all.apps.iter().flat_map(|a| &a.days).filter(|d| d.0 == b.day).map(|d| d.1).sum();
    let hour = &mut all.hours[b.hour.min(23)];
    let secs = b.secs.min(3600.0 - *hour).min(86400.0 - whole);
    if secs <= 0.0 {
        return;
    }
    *hour += secs;
    let key = root(&b.path);
    let n = all.apps.iter().position(|a| root(&a.path) == key).unwrap_or_else(|| {
        all.apps.push(App { path: String::new(), name: String::new(), days: Vec::new() });
        all.apps.len() - 1
    });
    let a = &mut all.apps[n];
    (a.path, a.name) = (b.path.clone(), b.name.clone());
    match a.days.iter_mut().find(|d| d.0 == b.day) {
        Some(d) => d.1 += secs,
        None => a.days.push((b.day, secs)),
    }
}

/// Лишнее забываем. Считаем сами дни, а не возраст: часы, которые на минуту показали 2040 год, иначе стёрли бы всё.
fn trim(all: &mut Store) {
    let days: BTreeSet<i32> = all.apps.iter().flat_map(|a| &a.days).map(|d| d.0).collect();
    if let Some(first) = days.iter().rev().nth(KEEP - 1) {
        all.apps.iter_mut().for_each(|a| a.days.retain(|d| d.0 >= *first));
        all.apps.retain(|a| !a.days.is_empty());
    }
    if all.apps.len() > MANY {
        all.apps.sort_by_key(|a| std::cmp::Reverse(a.days.iter().map(|d| d.0).max()));
        all.apps.truncate(MANY);
    }
}

fn pack(all: &Store) -> Value {
    let days = |a: &App| a.days.iter().map(|d| json!([d.0, d.1.round()])).collect::<Vec<_>>();
    json!({"day": all.day, "hours": all.hours.map(f64::round), "apps": all.apps.iter().map(|a| json!({"path": a.path, "name": a.name, "days": days(a)})).collect::<Vec<_>>()})
}

/// Файл лежит у человека на диске, и в нём может быть что угодно: непонятное пропускаем. None: это вообще не наши записи.
fn parse(v: &Value) -> Option<Store> {
    let day = |v: &Value| v.as_i64().and_then(|d| i32::try_from(d).ok()).filter(|d| (0..100_000).contains(d));
    let one = |d: &Value| Some((day(&d[0])?, d[1].as_f64().filter(|s| (0.0..=86400.0).contains(s))?));
    let mut all = Store { day: day(&v["day"]).unwrap_or(0), ..Default::default() };
    for (h, v) in all.hours.iter_mut().zip(v["hours"].as_array().into_iter().flatten()) {
        *h = v.as_f64().unwrap_or(0.0).clamp(0.0, 3600.0);
    }
    let app = |a: &Value| Some(App { path: a["path"].as_str()?.into(), name: a["name"].as_str()?.chars().take(60).collect(), days: a["days"].as_array()?.iter().filter_map(one).collect() });
    all.apps = v["apps"].as_array()?.iter().take(MANY).filter_map(app).filter(|a| !a.days.is_empty()).collect();
    Some(all)
}

// ---------- есть ли человек ----------

/// Столько без единого признака человека, и он ушёл.
const AWAY: u64 = 300_000;
/// Столько верим одному вводу, пока курсор стоит: дольше без мыши почти не бывает, а неизвестное устройство могло бы
/// слать пустые сигналы всю ночь.
const HANDS: u64 = 1_800_000;
/// Кино и игра с геймпадом тянутся без мыши и клавиш долго, но не дольше этого. Дальше это забытое на ночь окно.
const FILM: u64 = 4 * 3_600_000;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Seen {
    Here,
    /// Признаков пока нет, но уйти он ещё не мог: считаем отдельно.
    Wait,
    Gone,
}

/// Есть ли человек за компьютером. Время в миллисекундах по часам, которые идут и во сне.
struct Human {
    /// Отметка последнего ввода и место курсора в прошлый раз.
    input: u32,
    cursor: (i32, i32),
    /// Когда курсор двигали, когда был последний признак и с какого времени ждём.
    moved: u64,
    hand: u64,
    since: u64,
    here: bool,
}

impl Human {
    fn new(now: u64, input: u32, cursor: Option<(i32, i32)>) -> Human {
        Human { input, cursor: cursor.unwrap_or_default(), moved: now, hand: now, since: now, here: true }
    }

    /// `dark`: экран погашен. `busy`: открыто на весь экран или звучит то, что впереди: спрашиваем, только когда человека не видно.
    fn turn(&mut self, now: u64, input: u32, cursor: Option<(i32, i32)>, dark: bool, busy: impl FnOnce() -> bool) -> Seen {
        let typed = input != self.input && !beat(input.wrapping_sub(self.input));
        let moved = cursor.is_some_and(|c| c != self.cursor);
        (self.input, self.cursor) = (input, cursor.unwrap_or(self.cursor));
        if moved {
            self.moved = now;
        }
        if dark {
            (self.since, self.here) = (now, false);
            return Seen::Gone;
        }
        if moved || typed && now - self.moved < HANDS {
            (self.hand, self.since, self.here) = (now, now, true);
            return Seen::Here;
        }
        if now - self.since < AWAY {
            return if self.here { Seen::Wait } else { Seen::Gone };
        }
        self.since = now;
        self.here = now - self.hand < FILM && busy();
        if self.here { Seen::Here } else { Seen::Gone }
    }
}

/// Между отметками ввода ровно целое число секунд. Так сигналят сами устройства: одно такое шлёт пустой сигнал по секундной
/// сетке, пропуская то секунду, то десять, и для Windows человек никогда не уходит. Люди в сетку не попадают.
/// Часы устройства чуть спешат или отстают, поэтому на долгом промежутке прощаем больше.
fn beat(gap: u32) -> bool {
    let (secs, off) = ((gap as u64 + 500) / 1000, (gap as u64 + 500) % 1000);
    secs > 0 && off.abs_diff(500) <= 40 + 2 * secs.min(100)
}

// ---------- что впереди ----------

/// Программа впереди: её файл, под каким путём её записать и как назвать.
struct Front {
    exe: String,
    path: String,
    name: String,
}

/// Последнее окно, о котором спрашивали: пока впереди оно же, спрашивать заново незачем.
#[derive(Default)]
struct Last {
    key: (isize, u32),
    app: Option<Front>,
    names: HashMap<String, String>,
}

impl Last {
    fn look(&mut self) -> Option<&Front> {
        let h = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if self.app.is_none() || self.key != (h.0 as isize, pid) {
            self.key = (h.0 as isize, pid);
            self.app = (pid != 0).then(|| program(h, &mut self.names)).flatten();
        }
        self.app.as_ref()
    }
}

fn program(h: windows::Win32::Foundation::HWND, names: &mut HashMap<String, String>) -> Option<Front> {
    let class = log::class(h);
    // приложения магазина показывает общая рамка, а само приложение лежит внутри неё
    let h = if class == "ApplicationFrameWindow" { unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }.ok()? } else { h };
    let exe = start::window_exe(h)?;
    if !counts(&class, &exe, &sys::windows()) {
        return None;
    }
    let path = match class.as_str() {
        "OstrovokFiles" => "#files".into(),
        "OstrovokManager" => "#tasks".into(),
        // у приложения из пакета в пути стоит версия, а этот адрес не меняется, и значок по нему настоящий
        _ => start::package_app(h).map_or_else(|| exe.clone(), |id| format!("shell:AppsFolder\\{id}")),
    };
    let name = names.entry(path.clone()).or_insert_with(|| title(&path, &exe)).clone();
    Some(Front { exe, path, name })
}

fn title(path: &str, exe: &str) -> String {
    let own = match path {
        "#files" => Some(t!("Проводник островка", "Ostrovok Files").into()),
        "#tasks" => Some(t!("Диспетчер островка", "Ostrovok Task manager").into()),
        _ if path != exe => start::by_path(path).and_then(|i| start::label(&i)),
        _ => tasks::describe(exe),
    };
    own.filter(|n| !n.is_empty() && n.chars().count() <= 60).unwrap_or_else(|| start::stem(exe))
}

/// То, что Windows показывает поверх программ сама: блокировка, «Пуск», поиск, уведомления, эмодзи.
const SHELL: [&str; 10] = ["lockapp", "logonui", "startmenuexperiencehost", "searchhost", "searchapp", "searchui", "shellexperiencehost", "shellhost", "textinputhost", "applicationframehost"];

/// Программа ли это. `windows`: папка Windows. Рабочий стол с панелью, экран блокировки, заставка и сам островок не программы.
fn counts(class: &str, exe: &str, windows: &str) -> bool {
    let (low, name) = (exe.to_lowercase(), start::stem(exe).to_lowercase());
    let system = low.starts_with(&format!("{}\\", windows.to_lowercase()));
    match name.as_str() {
        "" => false,
        _ if low.ends_with(".scr") => false,
        "explorer" if system => class == "CabinetWClass",
        n if n.starts_with("ostrovok") => class == "OstrovokFiles" || class == "OstrovokManager",
        n => !(system && SHELL.contains(&n)),
    }
}

/// Звучит ли сейчас эта программа. Звук браузера идёт из помощника с тем же файлом, а у программ со страницей внутри
/// (звонки, переписка) из чужого файла, который они запустили.
fn sounds(exe: &str) -> bool {
    let mut all: Vec<IAudioMeterInformation> = Vec::new();
    let mut find = || -> Result<()> {
        unsafe {
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let list = list.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for n in 0..list.GetCount()? {
                let one: IAudioSessionManager2 = list.Item(n)?.Activate(CLSCTX_ALL, None)?;
                let one = one.GetSessionEnumerator()?;
                for n in 0..one.GetCount()? {
                    let s: IAudioSessionControl2 = one.GetSession(n)?.cast()?;
                    let pid = s.GetProcessId().unwrap_or(0);
                    if pid == 0 || s.GetState()? != AudioSessionStateActive {
                        continue;
                    }
                    let same = |p: &String| p.eq_ignore_ascii_case(exe);
                    if tasks::path(pid).as_ref().is_some_and(same) || tasks::parents(pid).iter().any(same) {
                        all.push(s.cast()?);
                    }
                }
            }
        }
        Ok(())
    };
    let _ = find();
    // открытый, но немой звук держат многие; между словами в кино бывает тихо, поэтому слушаем секунду
    !all.is_empty() && (0..10).any(|n| {
        std::thread::sleep(Duration::from_millis(if n == 0 { 0 } else { 100 }));
        all.iter().any(|m| unsafe { m.GetPeakValue() }.is_ok_and(|v| v > 0.0))
    })
}

// ---------- служба ----------

/// Экран погашен. Об этом говорит сама Windows: сразу после подписки и при каждой перемене.
static DARK: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn lit(_: *const c_void, kind: u32, set: *const c_void) -> u32 {
    if let Some(s) = unsafe { (set as *const POWERBROADCAST_SETTING).as_ref() }.filter(|_| kind == PBT_POWERSETTINGCHANGE) {
        DARK.store(s.Data[0] == 0, Ordering::Relaxed);
    }
    0
}

struct Screen(*mut c_void, Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>);

impl Screen {
    fn listen() -> Screen {
        DARK.store(false, Ordering::Relaxed);
        let mut me = Screen(std::ptr::null_mut(), Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(lit), Context: std::ptr::null_mut() }));
        let _ = unsafe { PowerSettingRegisterNotification(&GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_CALLBACK, HANDLE(&*me.1 as *const _ as _), &mut me.0) };
        me
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { PowerSettingUnregisterNotification(HPOWERNOTIFY(self.0 as _)) };
        }
    }
}

/// Часы, отметка последнего ввода и место курсора. Отметку читаем раньше часов. На экране входа курсор не узнать.
fn senses() -> (u64, u32, Option<(i32, i32)>) {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    let mut p = POINT::default();
    unsafe {
        let _ = GetLastInputInfo(&mut i);
        let at = GetCursorPos(&mut p).is_ok().then_some((p.x, p.y));
        (GetTickCount64(), i.dwTime, at)
    }
}

/// Проверке: какую программу считать открытой. Что у человека впереди на самом деле, ей знать незачем.
fn posed() -> Option<Front> {
    let exe = std::env::var("OSTROVOK_HOURS").ok().filter(|_| cfg!(debug_assertions))?;
    Some(Front { path: exe.clone(), name: title(&exe, &exe), exe })
}

fn watch() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _screen = Screen::listen();
    let posed = posed();
    let (step, often) = if posed.is_some() { (300, 1_500) } else { (STEP, OFTEN) };
    let (mut at, input, cursor) = senses();
    let (mut human, mut last, mut saved) = (Human::new(at, input, cursor), Last::default(), at);
    while !OFF.wait(Some(Duration::from_millis(step))) {
        let (now, input, cursor) = senses();
        let past = now - std::mem::replace(&mut at, now);
        let app = posed.as_ref().or_else(|| last.look());
        let dark = DARK.load(Ordering::Relaxed);
        let seen = match posed {
            Some(_) => Seen::Here,
            None => human.turn(now, input, cursor, dark, || sys::fullscreen() || app.is_some_and(|a| sounds(&a.exe))),
        };
        // проспали свой срок втрое: компьютер засыпал
        let new = app.filter(|_| past < step * 3).map(|a| {
            let t = Moment::now();
            Bit { path: a.path.clone(), name: a.name.clone(), day: t.number(), hour: t.hour as usize, secs: past as f64 / 1000.0 }
        });
        let mut fresh = FRESH.lock().unwrap();
        fresh.turn(seen, new);
        // человек ушёл: дальше может быть сон или выключение
        if now - saved >= often || seen == Seen::Gone {
            fresh.save();
            saved = now;
        }
    }
    let mut fresh = FRESH.lock().unwrap();
    fresh.save();
    fresh.wait = Vec::new();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bit(path: &str, day: i32, hour: usize, secs: f64) -> Bit {
        Bit { path: path.into(), name: start::stem(path), day, hour, secs }
    }

    fn total(all: &Store, day: i32) -> f64 {
        all.apps.iter().flat_map(|a| &a.days).filter(|d| d.0 == day).map(|d| d.1).sum()
    }

    #[test]
    fn adding() {
        let mut all = Store::default();
        put(&mut all, &bit("C:\\A\\a.exe", 1000, 9, 300.0));
        put(&mut all, &bit("c:\\a\\A.exe", 1000, 10, 60.0));
        put(&mut all, &bit("C:\\B.exe", 1000, 10, 40.0));
        assert_eq!((all.apps.len(), all.apps[0].days[0], all.hours[9], all.hours[10]), (2, (1000, 360.0), 300.0, 100.0));
        assert_eq!(parse(&pack(&all)), Some(all.clone()));
        // обновилась в новую папку: та же программа, а путь свежий
        put(&mut all, &bit("C:\\D\\app-1.0.9030\\D.exe", 1000, 11, 10.0));
        put(&mut all, &bit("C:\\D\\app-1.0.9031\\D.exe", 1000, 11, 10.0));
        assert_eq!((all.apps.len(), all.apps[2].path.as_str(), all.apps[2].days[0].1), (3, "C:\\D\\app-1.0.9031\\D.exe", 20.0));
        assert!(root("D:\\Half-Life 2\\hl2.exe") != root("D:\\Half-Life 3\\hl2.exe") && root("Е\\7.exe") == "е\\7.exe");
    }

    #[test]
    fn games_by_name() {
        let app = |path: &str, name: &str| App { path: path.into(), name: name.into(), days: vec![(1, 60.0)] };
        let mut all = Store { apps: vec![app("D:\\Games\\cs2.exe", "cs2"), app("C:\\b.exe", "Word")], ..Default::default() };
        let game = |path: &str, name: &str| crate::played::Game { path: path.into(), name: name.into(), days: Vec::new() };
        call(&mut all, &[game("d:\\games\\CS2.exe", "Counter-Strike 2"), game("C:\\b.exe", "")]);
        assert_eq!([&all.apps[0].name[..], &all.apps[1].name[..]], ["Counter-Strike 2", "Word"]);
    }

    #[test]
    fn midnight() {
        let mut all = Store::default();
        put(&mut all, &bit("a.exe", 1000, 23, 3000.0));
        put(&mut all, &bit("a.exe", 1001, 0, 50.0));
        assert_eq!((all.day, all.hours[23], all.hours[0], &all.apps[0].days), (1001, 0.0, 50.0, &vec![(1000, 3000.0), (1001, 50.0)]));
    }

    /// Часы переводят назад сколько угодно раз: больше часа в часе и суток в сутках не выходит.
    #[test]
    fn clock_back() {
        let mut all = Store::default();
        for _ in 0..3 {
            for h in 0..24 {
                put(&mut all, &bit("a.exe", 1000, h, 2000.0));
                put(&mut all, &bit("b.exe", 1000, h, 1900.0));
            }
        }
        assert!(all.hours.iter().all(|h| *h == 3600.0) && total(&all, 1000) == 86400.0);
        // вернулись во вчера и обратно: по часам показывать больше нечего, а сутки всё равно не длиннее суток
        put(&mut all, &bit("a.exe", 999, 5, 100.0));
        put(&mut all, &bit("a.exe", 1000, 5, 100.0));
        assert_eq!((total(&all, 999), total(&all, 1000), all.hours[5]), (100.0, 86400.0, 0.0));
    }

    #[test]
    fn trimming() {
        let mut all = Store::default();
        (0..KEEP as i32 + 9).for_each(|d| put(&mut all, &bit("a.exe", 1000 + d, 1, 5.0)));
        // компьютер на минуту решил, что сейчас 2040 год
        put(&mut all, &bit("a.exe", 25600, 1, 5.0));
        trim(&mut all);
        assert_eq!((all.apps[0].days.len(), all.apps[0].days[0].0), (KEEP, 1010));
        (0..MANY).for_each(|n| put(&mut all, &bit(&format!("{n}x.exe"), 1500, 1, 1.0)));
        put(&mut all, &bit("old.exe", 1200, 1, 1.0));
        trim(&mut all);
        assert!(all.apps.len() == MANY && !all.apps.iter().any(|a| a.path == "old.exe"));
    }

    #[test]
    fn spoiled() {
        for v in [json!(null), json!([1]), json!({"a": 1}), json!({"apps": 5})] {
            assert_eq!(parse(&v), None, "{v}");
        }
        let v = json!({"day": "x", "hours": [1e9, "y", -5], "apps": [1, {"path": "a"}, {"path": "a", "name": "b", "days": [[5, 60], [6, 1e9], [-1, 5], 3]}, {"path": "c", "name": "d", "days": []}]});
        let all = parse(&v).unwrap();
        assert_eq!((all.day, all.hours[0], all.hours[1], all.hours[2], all.apps.len(), &all.apps[0].days), (0, 3600.0, 0.0, 0.0, 1, &vec![(5, 60.0)]));
    }

    #[test]
    fn failed_flush() {
        let dir = std::env::temp_dir().join(format!("hours-fail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut fresh = Fresh { sure: vec![bit("a.exe", 1000, 9, 300.0)], wait: vec![] };
        let f = dir.join("hours.json");
        std::fs::write(&f, "busy").unwrap();
        fresh.flush(&f.join("impossible"));
        assert_eq!(fresh.sure.len(), 1);
        std::fs::remove_file(&f).unwrap();
        fresh.flush(&f);
        assert!(fresh.sure.is_empty());
        let all = open(&f).unwrap();
        assert_eq!(all.apps.len(), 1);
        std::fs::write(&f, "{").unwrap();
        assert_eq!(open(&f), Some(all));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opening() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("ostrovok-hours-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("hours.json");
        assert_eq!(open(&f), Some(Store::default()), "файла ещё нет");
        let mut all = Store::default();
        put(&mut all, &bit("a.exe", 1000, 9, 300.0));
        std::fs::write(&f, pack(&all).to_string()).unwrap();
        let busy = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert_eq!(open(&f), None, "файл занят: пустым его не считаем");
        drop(busy);
        assert_eq!(open(&f), Some(all));
        std::fs::write(&f, "{\"day\":205").unwrap();
        assert_eq!((open(&f), f.exists(), f.with_extension("bad").exists()), (Some(Store::default()), false, true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ушёл: минуты ожидания не считаются. Вернулся раньше: считаются все.
    #[test]
    fn waiting() {
        let mut f = Fresh { sure: Vec::new(), wait: Vec::new() };
        let sum = |l: &[Bit]| l.iter().map(|b| b.secs).sum::<f64>();
        f.turn(Seen::Here, Some(bit("a.exe", 1, 1, 5.0)));
        (0..50).for_each(|_| f.turn(Seen::Wait, Some(bit("a.exe", 1, 1, 5.0))));
        assert_eq!((sum(&f.sure), sum(&f.wait), f.wait.len()), (5.0, 250.0, 1));
        f.turn(Seen::Here, None);
        assert_eq!((sum(&f.sure), f.wait.len()), (255.0, 0));
        (0..50).for_each(|_| f.turn(Seen::Wait, Some(bit("b.exe", 1, 2, 5.0))));
        f.turn(Seen::Gone, Some(bit("b.exe", 1, 2, 5.0)));
        assert_eq!((sum(&f.sure), f.wait.len()), (255.0, 0));
    }

    #[test]
    fn beats() {
        // промежутки, снятые с настоящего устройства
        assert!([1000, 1015, 2016, 3000, 4015, 6016, 9016, 11016, 13016].iter().all(|g| beat(*g)));
        assert!([16, 180, 400, 700, 1300, 5520, 12_345].iter().all(|g| !beat(*g)));
    }

    /// Прогнать `secs` секунд взглядами раз в пять: `input(t)` и `cursor(t)` говорят, что было к этому времени. Сколько засчитали.
    fn live(h: &mut Human, from: u64, secs: u64, input: impl Fn(u64) -> u64, cursor: impl Fn(u64) -> i32, busy: bool) -> f64 {
        let mut f = Fresh { sure: Vec::new(), wait: Vec::new() };
        for t in (from + STEP..=from + secs * 1000).step_by(STEP as usize) {
            let seen = h.turn(t, input(t) as u32, Some((cursor(t), 0)), false, || busy);
            f.turn(seen, Some(bit("a.exe", 1, 1, 5.0)));
        }
        f.sure.iter().map(|b| b.secs).sum()
    }

    #[test]
    fn leaving() {
        let new = || Human::new(0, 0, Some((0, 0)));
        // двадцать минут работал, ушёл на час: ожидание вычли
        let left = 1_200_000;
        let hand = |t: u64| if t < left { t - t % 7300 } else { left - 137 };
        let got = live(&mut new(), 0, 4800, hand, |t| (t.min(left) / 9000) as i32, false);
        assert!((1190.0..=1210.0).contains(&got), "{got}");
        // читал двадцать минут, трогая мышь раз в четыре: всё его
        let got = live(&mut new(), 0, 1200, |t| t - t % 241_300, |t| (t / 241_300) as i32, false);
        assert!(got >= 960.0, "{got}");
        // печатал двадцать минут, не трогая мышь
        let got = live(&mut new(), 0, 1200, |t| t - t % 317, |_| 0, false);
        assert!(got >= 1190.0, "{got}");
        // тот же час, но впереди кино; дальше четырёх часов это уже забытое окно
        let got = live(&mut new(), 0, 3600, |_| 0, |_| 0, true);
        assert!(got >= 3595.0, "{got}");
        let got = live(&mut new(), 0, 12 * 3600, |_| 0, |_| 0, true);
        assert!((13_000.0..=14_500.0).contains(&got), "{got}");
    }

    /// Устройство шлёт пустой сигнал по секундной сетке, иногда замолкая на несколько секунд.
    #[test]
    fn empty_signals() {
        let device = |t: u64| {
            let n = t * 1000 / 1_001_250;
            let n = if n % 40 > 27 { n - (n % 40 - 27) } else { n - n % 2 };
            // отметки Windows идут шагами по 15,6 мс
            (n as f64 * 1001.25 / 15.625).floor() as u64 * 15625 / 1000
        };
        let mut h = Human::new(0, 0, Some((0, 0)));
        let got = live(&mut h, 0, 8 * 3600, device, |_| 0, false);
        assert!(got < 10.0, "никого не было, а насчитали {got}");
        // вернулся и печатает, мышь не трогает
        let at = 8 * 3_600_000;
        let got = live(&mut h, at, 900, |t| device(t).max(t - t % 317), |_| 0, false);
        assert_eq!(got, 0.0, "курсор стоит уже восемь часов: одному вводу не верим");
        let got = live(&mut h, at + 900_000, 900, |t| device(t).max(t - t % 317), |_| 1, false);
        assert!(got >= 890.0, "{got}");
        // неизвестное устройство с неровными сигналами: не больше получаса
        let got = live(&mut Human::new(0, 0, None), 0, 8 * 3600, |t| t - t % 1370, |_| 0, false);
        assert!(got <= 1805.0, "{got}");
    }

    #[test]
    fn dark_and_sleep() {
        let mut h = Human::new(0, 0, Some((0, 0)));
        assert_eq!(h.turn(5000, 0, Some((1, 0)), false, || false), Seen::Here);
        assert_eq!(h.turn(10_000, 0, Some((1, 0)), false, || false), Seen::Wait);
        // экран погас, а музыка играет
        assert_eq!(h.turn(15_000, 0, Some((1, 0)), true, || true), Seen::Gone);
        assert_eq!(h.turn(20_000, 0, Some((1, 0)), false, || true), Seen::Gone);
        assert_eq!(h.turn(25_000, 0, Some((2, 0)), false, || false), Seen::Here);
        // проспал ночь: ожидание до сна не считается, курсор на экране входа не узнать
        assert_eq!(h.turn(30_000, 0, Some((2, 0)), false, || false), Seen::Wait);
        assert_eq!(h.turn(40_000_000, 0, None, false, || false), Seen::Gone);
        assert_eq!(h.turn(40_005_000, 39_999_700, None, false, || false), Seen::Gone, "мышь ещё не трогали");
        assert_eq!(h.turn(40_010_000, 40_005_400, Some((9, 9)), false, || false), Seen::Here);
    }

    #[test]
    fn programs() {
        let win = "C:\\WINDOWS";
        for (class, exe, yes) in [
            ("Chrome_WidgetWin_1", "C:\\Program Files\\Google\\Chrome\\chrome.exe", true), ("Notepad", "C:\\Windows\\System32\\notepad.exe", true),
            ("CabinetWClass", "C:\\Windows\\explorer.exe", true), ("Progman", "C:\\Windows\\explorer.exe", false), ("Shell_TrayWnd", "C:\\Windows\\explorer.exe", false),
            ("Windows.UI.Core.CoreWindow", "C:\\Windows\\SystemApps\\Microsoft.LockApp_cw5n1h2txyewy\\LockApp.exe", false), ("x", "D:\\Игры\\SearchApp.exe", true),
            ("WindowsScreenSaverClass", "C:\\Windows\\System32\\Mystify.scr", false), ("OstrovokIsle", "C:\\a\\ostrovok.exe", false), ("OstrovokBar", "C:\\a\\ostrovok.exe", false),
            ("OstrovokManager", "C:\\a\\ostrovok.exe", true), ("OstrovokFiles", "C:\\a\\ostrovok.exe", true), ("x", "", false),
        ] {
            assert_eq!(counts(class, exe, win), yes, "{class} {exe}");
        }
    }

    /// Настоящие окна этого компьютера: у каждой программы должны найтись имя и значок. Имён не печатает.
    #[test]
    #[ignore]
    fn live_windows() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mut names = HashMap::new();
        for (h, _) in start::windows() {
            let since = std::time::Instant::now();
            let p = program(h, &mut names);
            let long = since.elapsed();
            let icon = p.as_ref().is_some_and(|p| start::by_path(&p.path).and_then(|i| start::pixels(&i, &[96]).pop()).is_some());
            println!("{:<28} программа {} имя {} из магазина {} значок {icon} за {long:?}", log::class(h), p.is_some(), p.as_ref().is_some_and(|p| !p.name.is_empty()), p.as_ref().is_some_and(|p| p.path.starts_with("shell:")));
        }
        let since = std::time::Instant::now();
        println!("звук: {} за {:?}", sounds("C:\\нет\\такой.exe"), since.elapsed());
    }
}
