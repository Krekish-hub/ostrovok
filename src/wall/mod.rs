//! Живые обои: своё окно между обоями Windows и значками рабочего стола. Настоящие обои не трогаем,
//! поэтому выключить их значит просто закрыть окно. Рисует отдельный процесс `--wall`: видеодрайвер
//! занимает память там, где его открыли, а сбой рисунка не заденет островок.
mod deep;
mod ear;
mod horizon;
pub mod own;
mod pacing;
mod rain;
mod reel;
mod scenes;
pub mod sea;
pub mod sun;
mod window_kind;

pub use window_kind::on_desk;
use window_kind::is_desk;

#[cfg(test)]
mod window_class_probe;

#[cfg(test)]
unsafe fn widget_for_test(h: windows::Win32::Foundation::HWND) -> bool {
    window_kind::is_widget(h)
}

use crate::log;
use crate::paint::{ease, Card, Paint};
use ear::Song;
use own::{Load, Why};
use pacing::{pace, Refresh};
use scenes::{Kit, Mouse, Scene, Tone, TALL, TONES};
use sea::Sea;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, Error, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{CreateWaitableTimerExW, GetCurrentProcess, SetWaitableTimer, TerminateProcess, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

// ---------- сторона островка ----------

/// Музыка для обоев: играет ли она сейчас и главный цвет обложки. Помним и для новых обоев.
static SONG: Mutex<Value> = Mutex::new(Value::Null);

/// Процесс с обоями. Закрылся островок, оборвался ввод, и он выходит сам.
pub struct Wall {
    child: Child,
    to: ChildStdin,
    /// Последняя просьба: с ней и поднимаем заново, если процесс пропал.
    v: Value,
    since: Instant,
    falls: u32,
}

impl Wall {
    /// Меняет обои. Запускает процесс, если нужен, а на «none» просит его плавно уйти.
    pub fn hang(wall: &mut Option<Wall>, v: &Value) {
        let v = json!({"id": v["id"], "tone": v["tone"], "calm": v["calm"], "file": v["file"], "fit": v["fit"]});
        if let Some(w) = wall {
            if w.child.try_wait().is_ok_and(|e| e.is_none()) && writeln!(w.to, "{v}").is_ok() {
                w.v = v;
                return;
            }
        }
        *wall = None;
        if v["id"] != "none" {
            *wall = Wall::start(&v);
        }
    }

    /// Музыка заиграла, встала или сменилась обложка.
    pub fn sing(wall: &mut Option<Wall>, v: &Value) {
        let v = json!({"play": v["play"], "hue": v["hue"]});
        if let Some(w) = wall {
            let _ = writeln!(w.to, "{v}");
        }
        *SONG.lock().unwrap() = v;
    }

    /// Раз в секунду: обои упали или замерли и вышли сами. Поднимаем, но не без конца.
    pub fn look(wall: &mut Option<Wall>) {
        let Some(w) = wall else { return };
        let Ok(Some(code)) = w.child.try_wait() else { return };
        if w.v["id"] == "none" {
            *wall = None;
            return;
        }
        let Some(falls) = again(w.falls, w.since.elapsed()) else {
            // чужой кодек может ронять процесс на этом файле: пусть островок вернёт прежние
            if w.v["id"] == own::ID {
                crate::isle::tell(json!({"t": "own", "says": "bad", "file": w.v["file"]}));
            }
            log::note(format!("обои падают раз за разом, код {:08X}, больше не поднимаем", code.code().unwrap_or(0)));
            *wall = None;
            return;
        };
        log::note(format!("обои пропали, код {:08X}, поднимаем заново", code.code().unwrap_or(0)));
        let v = w.v.clone();
        *wall = Wall::start(&v);
        if let Some(w) = wall {
            w.falls = falls;
        }
    }

    fn start(v: &Value) -> Option<Wall> {
        const NO_WINDOW: u32 = 0x0800_0000;
        let mut child = Command::new(std::env::current_exe().ok()?).arg("--wall").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().ok()?;
        let mut to = child.stdin.take()?;
        // обои отвечают только про свои: открылся ли файл
        let says = child.stdout.take()?;
        std::thread::spawn(move || {
            for v in std::io::BufReader::new(says).lines().map_while(std::result::Result::ok).filter_map(|l| serde_json::from_str::<Value>(&l).ok()) {
                if v["own"] == "ok" {
                    picture();
                }
                crate::isle::tell(json!({"t": "own", "says": v["own"], "file": v["file"], "dye": v["dye"]}));
            }
        });
        writeln!(to, "{v}").ok()?;
        let song = SONG.lock().unwrap().clone();
        if !song.is_null() {
            writeln!(to, "{song}").ok()?;
        }
        Some(Wall { child, to, v: v.clone(), since: Instant::now(), falls: 0 })
    }
}

/// Копия своих обоев для карточки в настройках.
pub fn picture() {
    if let Some(pic) = own::kept() {
        crate::isle::pics(vec![("wall.own".into(), pic)]);
    }
}

/// Сколько падений подряд уже было, считая это. Прожили полчаса: счёт с начала. После пятого подряд хватит.
fn again(falls: u32, lived: Duration) -> Option<u32> {
    let n = if lived > Duration::from_secs(1800) { 1 } else { falls + 1 };
    (n <= 5).then_some(n)
}

impl Drop for Wall {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------- сам процесс ----------

const CLASS: PCWSTR = w!("OstrovokWall");
/// Разбудить цикл: пришла новая просьба.
const RING: u32 = WM_APP + 1;

/// Где сейчас цикл обоев (младшая цифра, номер в `STEPS`) и сколько раз он отметился.
static BEAT: AtomicU32 = AtomicU32::new(0);
const STEPS: [&str; 7] = ["ждём", "ставим окно", "будим видеокарту", "ждём экран", "рисуем", "показываем кадр", "убираем прежнее"];

/// Почему начали заново сами, а не из-за ошибки.
const OURS: [&str; 3] = ["рабочего стола нет", "Проводник убрал окно", "экраны поменялись"];

fn step(n: u32) {
    BEAT.store((BEAT.load(Relaxed) / 10 % 100_000_000 + 1) * 10 + n, Relaxed);
}

/// Отмечает, что рисунок и окно убирают: уходит раньше них.
struct Leave;

impl Drop for Leave {
    fn drop(&mut self) {
        ear::WANTED.set(false);
        step(6);
    }
}

/// Цикл стоит так долго, что сам уже не пойдёт (видели после игры, сменившей разрешение): выходим, островок
/// запустит обои заново. Считаем свои шаги, а не время: сон компьютера не застой.
fn guard() {
    let (mut was, mut same) = (0, 0);
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let now = BEAT.load(Relaxed);
        same = if now == was { same + 1 } else { 0 };
        was = now;
        if same >= 12 {
            log::note(format!("замерли, шаг «{}», выходим", STEPS[(now % 10) as usize]));
            // обычный выход ждал бы видеодрайвер, а замереть мог он
            unsafe {
                let _ = TerminateProcess(GetCurrentProcess(), 7);
            }
        }
    }
}

/// Проверка без рабочего стола: окно за краем экрана, курсор задаёт просьба `mouse`.
fn quiet() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OSTROVOK_QUIET").is_some()
}

unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_DISPLAYCHANGE => {
            DISPLAY_CHANGED.with(|changed| changed.set(true));
            DefWindowProcW(h, m, w, l)
        }
        // WM_PAINT тоже отдаём Windows: со своим ответом сообщения у дока шли без конца
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Куда встать: родитель и окно, под которым наше место. Устройство рабочего стола зависит от версии Windows.
unsafe fn place() -> Option<(HWND, Option<HWND>)> {
    let desk = FindWindowW(w!("Progman"), None).ok()?;
    let icons = |h: HWND| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).ok();
    // эта просьба отделяет обои от значков: без неё их рисует само окно значков, и нас за ним не видно
    let mut done = 0;
    SendMessageTimeoutW(desk, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, Some(&mut done));
    // Windows 11 24H2 и новее: обои (WorkerW) и значки живут в одном окне, наше место прямо под значками
    if GetWindowLongW(desk, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0 {
        return Some((desk, Some(icons(desk)?)));
    }
    let mut top = None;
    loop {
        top = Some(FindWindowExW(None, top, None, None).ok()?);
        if icons(top?).is_some() {
            return FindWindowExW(None, top, w!("WorkerW"), None).ok().map(|h| (h, None));
        }
    }
}

/// Все экраны внутри общего прямоугольника.
fn screens() -> (RECT, Vec<RECT>) {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, a: *mut RECT, to: LPARAM) -> BOOL {
        (*(to.0 as *mut Vec<RECT>)).push(*a);
        BOOL(1)
    }
    unsafe {
        let mut all: Vec<RECT> = Vec::new();
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut all as *mut _ as isize));
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        (RECT { left: x, top: y, right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN) }, all)
    }
}

/// Впереди игра или видео на весь экран.
unsafe fn game(all: &[RECT], desk: HWND) -> bool {
    let (front, mut f) = (GetForegroundWindow(), RECT::default());
    !front.is_invalid() && !is_desk(front, desk) && !crate::sys::film(front) && !IsZoomed(front).as_bool() && GetWindowRect(front, &mut f).is_ok() && all.iter().any(|a| f.left <= a.left && f.top <= a.top && f.right >= a.right && f.bottom >= a.bottom)
}

/// Сколько экраны держатся не такими, под какие нарисовано. true: устоялись, пора начинать заново.
/// Игра меняет разрешение на своё и возвращает его, когда уходит: под ней и на переходе обои не трогаем.
fn settled(odd: &mut Option<Instant>, same: bool, open: bool, now: Instant) -> bool {
    if same || !open {
        *odd = None;
    }
    !same && open && now - *odd.get_or_insert(now) > Duration::from_millis(1200)
}

/// Виден ли на экране хоть кусочек рабочего стола: смотрим, чьё окно в точках сетки.
unsafe fn seen(all: &[RECT], desk: HWND) -> bool {
    if OPENED.with(|o| o.replace(true)) && GetForegroundWindow().is_invalid() {
        return false; // экран блокировки
    }
    // соседние экраны тоже замирают, видеокарта нужна игре
    if game(all, desk) {
        return false;
    }
    all.iter().any(|a| {
        (0..60).any(|n| {
            let (x, y) = (n % 10, n / 10);
            let p = POINT { x: a.left + (a.right - a.left) * (2 * x + 1) / 20, y: a.top + (a.bottom - a.top) * (2 * y + 1) / 12 };
            is_desk(WindowFromPoint(p), desk)
        })
    })
}

thread_local! {
    static OPENED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DISPLAY_CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Один экран со своей сценой. Прежняя тает поверх новой.
struct View {
    at: RECT,
    /// Он же на общем столе, вместе с остальными экранами.
    screen: RECT,
    /// Пикселей в единице сцены.
    k: f32,
    wide: f32,
    scene: Scene,
    old: Option<Scene>,
    mouse: Mouse,
}

struct Show {
    p: Paint,
    kit: Kit,
    views: Vec<View>,
    /// Когда сменилась сцена и сколько уже проявлена вся картинка.
    since: Instant,
    shown: f32,
    /// Картинки отданы, пока рабочего стола не видно.
    bare: bool,
    /// Краски на экране и за сколько секунд проявляется новая сцена.
    tone: Tone,
    slow: f32,
    song: Song,
    /// Свои обои: что показываем, что открываем и когда попробовать ещё раз.
    own: Option<own::Shared>,
    load: Option<Load>,
    again: Option<Instant>,
    /// С какой секунды продолжить видео, если картинки пришлось отдать.
    spot: f64,
    /// Первый кадр был чёрным: когда снять копию для карточки ещё раз.
    retake: Option<Instant>,
}

/// Файл открылся или нет: островок покажет это в настройках. `dye`: его главный цвет.
fn tell(file: &str, how: &str, dye: Option<u32>) {
    let _ = writeln!(std::io::stdout(), "{}", json!({"own": how, "file": file, "dye": dye}));
}

#[derive(Clone, PartialEq)]
struct Want {
    id: String,
    tone: usize,
    calm: bool,
    /// Играет музыка, и обои должны под неё двигаться.
    play: bool,
    /// Главный цвет обложки. 0: ещё ни одной не было.
    hue: u32,
    /// Свои обои: файл и показывать ли его целиком.
    file: String,
    whole: bool,
}

impl Want {
    fn own(&self) -> bool {
        self.id == own::ID
    }

    /// От чего зависит сам рисунок: сменилось что-то из этого, и сцена тает в новую.
    fn face(&self) -> (&str, usize, u32, &str, bool, bool) {
        if self.own() {
            return (&self.id, 0, 0, &self.file, self.whole, self.calm && !own::is_film(&self.file));
        }
        (&self.id, self.tone, if self.tone == sun::COVER { self.hue } else { 0 }, "", false, false)
    }

    fn paints(&self) -> Tone {
        if self.tone == sun::COVER {
            // песни ещё не было: синий, как на карточке, а не случайный серый
            return scenes::cover(if self.hue > 0 { self.hue } else { 0x4a62d8ff });
        }
        if self.tone == sun::DAY {
            let (hour, day) = sun::now();
            return sun::at(hour, day).0;
        }
        TONES[self.tone.min(TONES.len() - 1)]
    }
}

impl Show {
    fn new(h: HWND, whole: RECT, all: &[RECT], want: &Want) -> Result<Show> {
        let size = ((whole.right - whole.left) as u32, (whole.bottom - whole.top) as u32);
        let p = Paint::new(h, size, 1.0, Card::wake()?)?;
        let kit = Kit::new(&p)?;
        let tone = want.paints();
        let mut views = Vec::new();
        for a in all {
            let k = (a.bottom - a.top) as f32 / TALL;
            let wide = (a.right - a.left) as f32 / k;
            let at = RECT { left: a.left - whole.left, top: a.top - whole.top, right: a.right - whole.left, bottom: a.bottom - whole.top };
            let mut mouse = Mouse { x: wide / 2.0, y: TALL / 2.0, ..Default::default() };
            (mouse.sx.x, mouse.sy.x) = (mouse.x, mouse.y);
            let scene = if want.own() { Scene::Gone } else { Scene::new(&kit, &p, &want.id, tone, wide, k)? };
            views.push(View { at, screen: *a, k, wide, scene, old: None, mouse });
        }
        let mut show = Show { p, kit, views, since: Instant::now() - Duration::from_secs(9), shown: 0.0, bare: false, tone, slow: 0.8, song: Song::default(), own: None, load: None, again: None, spot: 0.0, retake: None };
        if want.own() {
            show.open(want);
        }
        Ok(show)
    }

    fn rest(&mut self) {
        for v in &mut self.views {
            (v.scene, v.old) = (Scene::Gone, None);
        }
        self.spot = self.reel(|r| r.spot()).unwrap_or(0.0);
        (self.own, self.load, self.retake) = (None, None, None);
        self.bare = true;
        self.p.trim();
    }

    /// Начать открывать свой файл. Пока он не готов, на экране остаётся прежнее.
    fn open(&mut self, want: &Want) {
        let screens = self.views.iter().map(|v| ((v.at.right - v.at.left) as u32, (v.at.bottom - v.at.top) as u32)).collect();
        (self.again, self.retake) = (None, None);
        self.load = Some(Load::start(&self.p, own::Want { file: want.file.clone(), whole: want.whole, calm: want.calm, screens }, std::mem::take(&mut self.spot)));
    }

    /// Файл дочитался. Возвращает, случилось ли это сейчас.
    fn poll(&mut self, want: &Want) -> bool {
        let got = self.load.as_mut().and_then(|l| l.poll(&self.p));
        got.map(|got| self.opened(got, want)).is_some()
    }

    /// Открылось: проявляем. Не открылось: говорим островку, а пропавший файл ждём, вдруг это флешка или сетевой диск.
    fn opened(&mut self, got: std::result::Result<own::Own, Why>, want: &Want) {
        self.load = None;
        match got {
            Ok(own) => {
                log::note(own.about());
                let own = std::rc::Rc::new(std::cell::RefCell::new(own));
                for v in &mut self.views {
                    let new = Scene::Own(own::View { own: own.clone(), wide: v.wide, k: v.k });
                    v.old = Some(std::mem::replace(&mut v.scene, new));
                }
                self.own = Some(own);
                (self.since, self.slow) = (Instant::now(), 0.8);
                self.snap(want);
            }
            Err(why) => {
                self.again = (why == Why::Gone).then(|| Instant::now() + Duration::from_secs(if quiet() { 1 } else { 15 }));
                tell(&want.file, why.word(), None);
            }
        }
    }

    /// Копия для карточки и главный цвет. Ролик начался с чёрного кадра: снимем ещё раз, когда он разойдётся.
    fn snap(&mut self, want: &Want) {
        let again = self.retake.take().is_some();
        let px = self.own.as_ref().and_then(|o| o.borrow().small(&self.p));
        if let Some(px) = &px {
            own::keep(px);
            if !again && own::is_film(&want.file) && own::dark(px) {
                self.retake = Some(Instant::now() + Duration::from_secs(3));
            }
        }
        tell(&want.file, "ok", px.map(|px| crate::tint::one(&px)));
    }

    fn reel<T>(&self, f: impl FnOnce(&mut reel::Reel) -> T) -> Option<T> {
        self.own.as_ref()?.borrow_mut().reel().map(f)
    }

    /// Рисовать нечего: свой файл ещё не открылся или не открылся совсем.
    fn blank(&self) -> bool {
        self.views.iter().all(|v| matches!(v.scene, Scene::Gone) && v.old.is_none())
    }

    fn wake(&mut self, want: &Want) -> Result<()> {
        self.tone = want.paints();
        if want.own() {
            self.open(want);
            self.bare = false;
            return Ok(());
        }
        for v in &mut self.views {
            v.scene = Scene::new(&self.kit, &self.p, &want.id, self.tone, v.wide, v.k)?;
        }
        self.bare = false;
        Ok(())
    }

    /// Новая сцена проявляется поверх прежней за `slow` секунд.
    fn change(&mut self, want: &Want, slow: f32) -> Result<()> {
        step(2);
        self.tone = want.paints();
        if want.own() {
            self.spot = 0.0;
            self.open(want);
            return Ok(());
        }
        (self.own, self.load, self.again, self.retake) = (None, None, None, None);
        for v in &mut self.views {
            let new = Scene::new(&self.kit, &self.p, &want.id, self.tone, v.wide, v.k)?;
            v.old = Some(std::mem::replace(&mut v.scene, new));
        }
        (self.since, self.slow) = (Instant::now(), slow);
        Ok(())
    }

    /// Кадр. true: ещё есть чему двигаться, даже если само время сцены стоит.
    fn draw(&mut self, t: f32, dt: f32, fade: f32) -> Result<bool> {
        let turn = self.since.elapsed().as_secs_f32() / self.slow;
        self.draw_frame(t, dt, fade, turn)
    }

    /// Explicit transition progress also permits deterministic bitmap comparisons.
    fn draw_frame(&mut self, t: f32, dt: f32, fade: f32, turn: f32) -> Result<bool> {
        let mut busy = turn < 1.0;
        step(3);
        // Here consecutive draws are one animation, not separate wakeups.
        // wait() gives begin() its existing permit, so the OS is still waited on only once.
        self.p.wait();
        self.p.begin();
        step(4);
        let dc = self.p.dc.clone();
        let whole = |k: f32| D2D1_LAYER_PARAMETERS1 { contentBounds: D2D_RECT_F { left: 0.0, top: 0.0, right: 1e5, bottom: 1e5 }, maskTransform: Matrix3x2::identity(), opacity: k, ..Default::default() };
        unsafe {
            if fade < 1.0 {
                dc.PushLayer(&whole(ease(fade)), None);
            }
            for v in &mut self.views {
                dc.SetTransform(&Matrix3x2 { M11: v.k, M12: 0.0, M21: 0.0, M22: v.k, M31: v.at.left as f32, M32: v.at.top as f32 });
                dc.PushAxisAlignedClip(&D2D_RECT_F { left: 0.0, top: 0.0, right: v.wide, bottom: TALL }, D2D1_ANTIALIAS_MODE_ALIASED);
                busy |= v.scene.draw(&self.kit, &self.p, t, dt, &v.mouse, &self.song);
                if turn < 1.0 {
                    if let Some(old) = &mut v.old {
                        dc.PushLayer(&whole(1.0 - ease(turn)), None);
                        old.draw(&self.kit, &self.p, t, dt, &v.mouse, &self.song);
                        dc.PopLayer();
                    }
                } else {
                    v.old = None;
                }
                dc.PopAxisAlignedClip();
            }
            dc.SetTransform(&Matrix3x2::identity());
            if fade < 1.0 {
                dc.PopLayer();
            }
        }
        step(5);
        self.p.end()?;
        Ok(busy)
    }
}

fn read(v: &Value, want: &mut Want) {
    if let Some(id) = v["id"].as_str() {
        want.id = id.into();
    }
    want.tone = v["tone"].as_u64().unwrap_or(want.tone as u64) as usize;
    want.calm = v["calm"].as_bool().unwrap_or(want.calm);
    want.play = v["play"].as_bool().unwrap_or(want.play);
    want.hue = v["hue"].as_u64().map_or(want.hue, |c| c as u32);
    if let Some(file) = v["file"].as_str() {
        want.file = file.into();
    }
    want.whole = v["fit"].as_u64().map_or(want.whole, |n| n == 1);
}

pub fn serve() {
    let (tell, asks) = channel::<Value>();
    let me = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
            if let Ok(v) = serde_json::from_str(&line) {
                let _ = tell.send(v);
                let _ = unsafe { PostThreadMessageW(me, RING, WPARAM(0), LPARAM(0)) };
            }
        }
        // островок закрылся
        log::close(false);
        std::process::exit(0);
    });
    let Ok(first) = asks.recv() else { return };
    let mut want = Want { id: "none".into(), tone: 0, calm: false, play: false, hue: 0, file: String::new(), whole: false };
    read(&first, &mut want);
    log::open("обои", false);
    step(0);
    std::thread::spawn(guard);
    std::thread::spawn(ear::listen);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(None).unwrap_or_default();
        RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(heard), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
    }
    while want.id != "none" {
        // Проводник перезапустили, экраны поменялись или видеокарта пропала: начинаем заново
        if let Err(e) = unsafe { live(&asks, &mut want) } {
            match OURS.iter().find(|t| e.message() == **t) {
                Some(t) => log::note(format!("начинаем заново: {t}")),
                None => log::note(format!("начинаем заново, код {:08X}", e.code().0)),
            }
            #[cfg(debug_assertions)]
            eprintln!("wall: {e}");
        }
        if want.id != "none" {
            std::thread::sleep(Duration::from_millis(1200));
            // под игрой обоев не видно, а видеокарта нужна ей
            while !quiet() && unsafe { game(&screens().1, HWND::default()) } {
                step(0);
                std::thread::sleep(Duration::from_millis(500));
            }
            // пока рабочего стола не было, обои могли поменять или выключить
            asks.try_iter().for_each(|v| read(&v, &mut want));
        }
    }
}

unsafe fn live(asks: &Receiver<Value>, want: &mut Want) -> Result<()> {
    step(1);
    let (whole, all) = screens();
    let (desk, icons) = if quiet() { (HWND::default(), None) } else { place().ok_or_else(|| Error::new(E_FAIL, OURS[0]))? };
    let (w, tall) = (whole.right - whole.left, whole.bottom - whole.top);
    let module = GetModuleHandleW(None)?;
    let h = if quiet() {
        CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, CLASS, w!(""), WS_POPUP, -4000, 0, w, tall, None, None, Some(module.into()), None)?
    } else {
        CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, CLASS, w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, w, tall, Some(desk), None, Some(module.into()), None)?
    };
    let done = run(h, desk, icons, whole, &all, asks, want);
    let _ = DestroyWindow(h);
    done
}

/// Точное ожидание: обычное ошибается на 15 мс, и видео шло бы рывками.
struct Nap(Option<HANDLE>);

impl Nap {
    fn new() -> Nap {
        let make = |how| unsafe { CreateWaitableTimerExW(None, None, how, TIMER_ALL_ACCESS.0) }.ok();
        Nap(make(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION).or_else(|| make(0)))
    }

    /// Ждёт столько секунд или пока не придёт сообщение.
    fn wait(&self, long: f64) {
        let when = -((long.max(0.0) * 1e7) as i64).max(1);
        unsafe {
            match self.0 {
                Some(h) if SetWaitableTimer(h, &when, 0, None, None, false).is_ok() => drop(MsgWaitForMultipleObjectsEx(Some(&[h]), 1000, QS_ALLINPUT, MWMO_INPUTAVAILABLE)),
                _ => drop(MsgWaitForMultipleObjectsEx(None, (long * 1000.0) as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE)),
            }
        }
    }
}

impl Drop for Nap {
    fn drop(&mut self) {
        self.0.iter().for_each(|h| drop(unsafe { CloseHandle(*h) }));
    }
}

fn refresh_rate() -> Option<u32> {
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode).as_bool() }.then_some(mode.dmDisplayFrequency)
}

fn same_screens(before: &[RECT], after: &[RECT]) -> bool {
    // EnumDisplayMonitors order is not the identity of a monitor layout.
    before.len() == after.len() && before.iter().all(|r| {
        before.iter().filter(|b| *b == r).count() == after.iter().filter(|a| *a == r).count()
    })
}

unsafe fn run(h: HWND, desk: HWND, icons: Option<HWND>, whole: RECT, all: &[RECT], asks: &Receiver<Value>, want: &mut Want) -> Result<()> {
    step(2);
    let mut show = Show::new(h, whole, all, want)?;
    let _leave = Leave;
    step(1);
    if !quiet() {
        SetWindowPos(h, Some(icons.unwrap_or(HWND_BOTTOM)), 0, 0, whole.right - whole.left, whole.bottom - whole.top, SWP_NOACTIVATE)?;
    }
    let mut refresh = Refresh::new(Instant::now(), refresh_rate());
    show.p.refresh(refresh.hz());
    let (mut t, mut last, mut looked, mut powered) = (40.0f32, Instant::now(), Instant::now() - Duration::from_secs(1), None::<Instant>);
    let (mut open, mut thrifty, mut held, mut leaving, mut moved) = (true, false, true, false, Instant::now() - Duration::from_secs(9));
    let mut fake: Option<(f32, f32, bool)> = None;
    let mut busy = true;
    let mut raised = false;
    let mut shut: Option<Instant> = None;
    let mut cover = false;
    let (mut hears, mut quiet_since) = (false, None::<Instant>);
    #[cfg(debug_assertions)]
    let mut demo: Option<Instant> = None;
    let mut odd = None;
    let sea = Sea::make();
    let nap = Nap::new();
    let mut m = MSG::default();
    loop {
        step(0);
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if !IsWindow(Some(h)).as_bool() {
            return Err(Error::new(E_FAIL, OURS[1]));
        }
        loop {
            match asks.try_recv() {
                Ok(v) => {
                    // проверка: будто рабочий стол закрыли окнами
                    cover = v["cover"].as_bool().unwrap_or(cover);
                    if let Some(a) = v["mouse"].as_array() {
                        fake = Some((a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32, v["tap"] == true));
                        continue;
                    }
                    // проверка: будто сменилось разрешение экрана
                    #[cfg(debug_assertions)]
                    if v["again"] == true {
                        return Err(E_FAIL.into());
                    }
                    #[cfg(debug_assertions)]
                    if v["crash"] == true {
                        log::drop_dead();
                    }
                    // проверка: будто цикл встал
                    #[cfg(debug_assertions)]
                    if v["stuck"] == true {
                        std::thread::sleep(Duration::from_secs(3600));
                    }
                    #[cfg(debug_assertions)]
                    if let Some(a) = v["hour"].as_array() {
                        *sun::FAKE.lock().unwrap() = Some((a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(1.0) as f32));
                        powered = None;
                        continue;
                    }
                    // проверка: придуманная музыка вместо настоящего звука
                    #[cfg(debug_assertions)]
                    if v["demo"].is_boolean() {
                        demo = (v["demo"] == true).then(Instant::now);
                        continue;
                    }
                    let mut new = want.clone();
                    read(&v, &mut new);
                    leaving = new.id == "none";
                    if !leaving {
                        // свой файл открываем и при закрытом столе: выбирают его как раз поверх окон, и островок ждёт ответа.
                        // Тот, что в прошлый раз не открылся, пробуем снова: могли вернуть на место
                        if new.own() && (new.face() != want.face() || show.own.is_none() && show.load.is_none()) {
                            (show.bare, shut) = (false, None);
                            show.change(&new, 0.8)?;
                        } else if new.face() != want.face() && !show.bare {
                            // новая песня перекрашивает стол не спеша
                            show.change(&new, if new.hue != want.hue { 1.6 } else { 0.8 })?;
                        }
                        *want = new;
                    }
                    busy = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        let now = Instant::now();
        if powered.is_none_or(|t| now - t > Duration::from_secs(5)) {
            powered = Some(now);
            let mut s = SYSTEM_POWER_STATUS::default();
            thrifty = GetSystemPowerStatus(&mut s).is_ok() && (s.ACLineStatus == 0 || s.SystemStatusFlag == 1);
            // время идёт: небо светлеет и темнеет
            if want.tone == sun::DAY && !want.own() && !leaving && !show.bare && want.paints() != show.tone {
                show.change(want, if quiet() { 0.5 } else { 6.0 })?;
                busy = true;
            }
        }
        if now - looked > Duration::from_millis(250) {
            looked = now;
            let (size, here) = screens();
            let was_open = open;
            open = if quiet() { !cover } else { seen(&here, desk) };
            let changed = DISPLAY_CHANGED.with(|changed| changed.replace(false)) || open && !was_open;
            if refresh.update(now, changed, refresh_rate) {
                show.p.refresh(refresh.hz());
            }
            if settled(&mut odd, size == whole && same_screens(all, &here), open, now) {
                return Err(Error::new(E_FAIL, OURS[2]));
            }
        }
        // слушаем, только пока это видно: в тихом режиме и от батареи обои под музыку не двигаются
        let sings = want.play && open && !want.calm && !thrifty && !leaving && !quiet();
        if sings != hears {
            hears = sings;
            ear::WANTED.set(sings);
        }
        if !open {
            // рабочий стол закрыт окнами или игрой: не рисуем и почти не просыпаемся
            show.p.doze();
            last = now;
            // надолго: видеопамять нужнее игре. На экране остаётся последний кадр
            if now - *shut.get_or_insert(now) > Duration::from_secs(if quiet() { 1 } else { 60 }) && !show.bare {
                show.rest();
            }
            show.poll(want);
            MsgWaitForMultipleObjectsEx(None, if show.load.is_some() { 15 } else { 250 }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            continue;
        }

        shut = None;
        if show.bare {
            step(2);
            show.wake(want)?;
        }
        if show.again.is_some_and(|t| now >= t) && !leaving {
            show.open(want);
        }
        busy |= show.poll(want);
        if show.retake.is_some_and(|t| now >= t) && !leaving {
            show.snap(want);
        }
        if show.blank() {
            if leaving {
                want.id = "none".into();
                return Ok(());
            }
            show.p.doze();
            last = now;
            nap.wait(if show.load.is_some() { 0.01 } else { 0.25 });
            continue;
        }

        // курсор, пока он над рабочим столом
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let under = WindowFromPoint(c);
        let over = quiet() || is_desk(under, desk);
        let down = over && !quiet() && GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0;
        // нажали на карточку виджета: это ей, а не воде под ней
        let tap = down && !held && !window_kind::is_widget(under);
        held = down || !over;
        for v in &mut show.views {
            let (mut x, mut y) = ((c.x - whole.left - v.at.left) as f32 / v.k, (c.y - whole.top - v.at.top) as f32 / v.k);
            let mut tap = tap;
            let mut on = over;
            if quiet() {
                (x, y, tap) = fake.unwrap_or((v.mouse.x, v.mouse.y, false));
                on = fake.is_some();
            }
            on &= x >= 0.0 && x < v.wide && (0.0..TALL).contains(&y);
            if on {
                if (x, y) != (v.mouse.x, v.mouse.y) || tap {
                    moved = now;
                }
                if !v.mouse.on && v.mouse.here.x < 0.02 {
                    // вошёл заново: свет загорается сразу под ним, а не едет через весь экран
                    (v.mouse.sx.v, v.mouse.sy.v) = (0.0, 0.0);
                }
                (v.mouse.x, v.mouse.y) = (x, y);
                if tap {
                    v.mouse.taps.push((x, y, 0.0));
                }
            }
            if on != v.mouse.on {
                v.mouse.on = on;
                busy = true;
            }
        }
        if let Some(f) = &mut fake {
            f.2 = false;
        }

        let calm = want.calm || thrifty;
        #[allow(unused_mut)]
        let (mut sings, mut heard) = (sings, Song::heard());
        #[cfg(debug_assertions)]
        if let Some(from) = demo {
            (sings, heard) = (want.play && !calm, ear::demo(from.elapsed().as_secs_f32()));
        }
        // плеер играет, а звука нет, например он выключен в самом плеере: обои живут как обычно
        if sings && heard == [0.0; ear::BANDS] {
            sings = quiet_since.get_or_insert(now).elapsed() < Duration::from_secs(2);
        } else {
            quiet_since = None;
        }
        let awake = now - moved < Duration::from_millis(2500);
        let steady = show.shown >= 1.0 && !leaving && show.since.elapsed().as_secs_f32() > show.slow;
        let mut film = None; // показываем видео: сменился ли кадр
        if let Some(new) = show.reel(|r| r.turn(now, !calm || awake)) {
            match new {
                Ok(new) => film = Some(new),
                Err(why) => {
                    // ролик оборвался: последний кадр остаётся, а файл открываем заново
                    log::note(format!("своё видео оборвалось: {}", why.word()));
                    show.spot = 0.0;
                    show.own = None;
                    show.again = Some(now + Duration::from_secs(5));
                }
            }
        }
        if film == Some(false) && steady {
            show.p.doze();
            last = now;
            nap.wait(if calm && !awake { 0.06 } else { show.reel(|r| r.due()).unwrap_or(0.06) });
            continue;
        }
        // своя картинка сама не движется: рисуем, только пока идёт за курсором
        let still = film.is_none() && want.own();
        let stands = still && show.own.as_ref().is_none_or(|o| o.borrow().stands());
        let rests = if stands { true } else if still { !busy && now - moved > Duration::from_millis(100) } else { calm && !awake && !busy };
        if rests && steady && (!stands || !busy) {
            // тихий режим: всё улеглось, ждём курсор
            show.p.doze();
            last = now;
            MsgWaitForMultipleObjectsEx(None, 60, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            continue;
        }
        let dt = (now - last).as_secs_f32().min(0.05);
        last = now;
        busy = show.song.step(dt, sings, &heard);
        if !calm {
            // под громкую музыку всё идёт чуть быстрее
            t += dt * (1.0 + 0.7 * show.song.low * show.song.on);
        }
        for v in &mut show.views {
            busy |= v.mouse.step(dt) && !stands && film.is_none();
        }
        show.shown = if leaving { show.shown.min(1.0) - dt / 0.45 } else { (show.shown + dt / 0.9).min(1.0) };
        if show.shown <= 0.0 && leaving {
            want.id = "none".into();
            return Ok(());
        }
        // питомцу на волнах нужно их время; в тихом режиме они стоят, и кататься не на чем
        if !calm && !leaving && show.shown >= 1.0 && want.id == "waves" {
            if let Some(s) = &sea {
                s.tell(t, &show.song, &mut show.views.iter().map(|v| (&v.screen, v.wide, &v.mouse)));
            }
        }
        // пока с обоями играют, кадров больше; под музыку тоже: удар должен попасть в такт
        let next_pace = if film.is_some() && steady { 1 } else {
            pace(refresh.hz(), if awake || leaving || show.shown < 1.0 || want.own() { 120 } else if show.song.on > 0.0 { 60 } else { 48 })
        };
        // At a pace change, the elapsed interval belonged to the previous budget.
        // Own files have variable frame intervals; preserve the existing no-gap accounting.
        if show.p.pace != next_pace || want.own() {
            show.p.doze();
        }
        show.p.pace = next_pace;
        let fade = show.shown;
        busy |= show.draw(t, if calm { if awake { dt } else { dt * 0.5 } } else { dt }, fade)?;
        busy |= fade < 1.0;
        if !raised {
            raised = true;
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каждая сцена в тишине, под музыку и на ударе. Папка в `OSTROVOK_FILM`: кадры лягут туда,
    /// `OSTROVOK_TONE`: каким оттенком рисовать, `c04028` значит от такой обложки, `h13` час дня.
    #[test]
    fn scenes_draw() {
        let k = 1.0f32;
        let Some(mut p) = Paint::off((1920.0, 1080.0), k) else { return println!("Direct2D не ответил") };
        let kit = Kit::new(&p).unwrap();
        let tone = std::env::var("OSTROVOK_TONE").unwrap_or_default();
        let hour = tone.strip_prefix('h').and_then(|h| h.parse().ok()).map(|h| sun::at(h, 170.0).0);
        let tone = if let Some(t) = hour { t } else { tone.parse::<usize>().ok().map_or_else(|| u32::from_str_radix(&tone, 16).map_or(TONES[0], |c| scenes::cover(c << 8 | 255)), |n| TONES[n.min(4)]) };
        for id in ["peaks", "forest", "city", "stars", "waves", "aurora", "deep", "rain"] {
            let from = Instant::now();
            let mut scene = Scene::new(&kit, &p, id, tone, 1920.0, k).unwrap();
            println!("{id} собрана за {:.0} мс", from.elapsed().as_secs_f32() * 1000.0);
            let (mut song, mut m, dt) = (Song::default(), Mouse { x: 960.0, y: 540.0, ..Default::default() }, 1.0 / 60.0);
            (m.sx.x, m.sy.x) = (960.0, 540.0);
            let mut t = 40.0;
            for (name, loud, count) in [("тихо", false, 200), ("удар", true, 185), ("дальше", true, 47)] {
                let from = Instant::now();
                for n in 0..count {
                    song.step(dt, loud, &ear::demo(t - 40.0));
                    m.step(dt);
                    p.begin();
                    scene.draw(&kit, &p, t, dt, &m, &song);
                    p.end().unwrap();
                    t += dt;
                    let _ = n;
                }
                println!("{id} {name}: {:.2} мс на кадр", from.elapsed().as_secs_f32() * 1000.0 / count as f32);
                p.dump(&format!("обои-{id}-{name}"));
            }
        }
    }

    #[test]
    fn falls() {
        let s = std::time::Duration::from_secs;
        assert_eq!([(0, 5), (4, 5), (5, 5), (5, 1900), (9, 60)].map(|(n, t)| super::again(n, s(t))), [Some(1), Some(5), None, Some(1), None]);
        super::step(4);
        super::step(5);
        assert_eq!(super::STEPS[(super::BEAT.load(super::Relaxed) % 10) as usize], "показываем кадр");
    }

    #[test]
    fn waits_for_screens() {
        let (from, mut odd) = (std::time::Instant::now(), None);
        let mut at = |ms, same, open| super::settled(&mut odd, same, open, from + std::time::Duration::from_millis(ms));
        // игра поменяла разрешение и держит его долго, потом вернула
        assert!(![at(0, true, true), at(250, false, true), at(500, false, false), at(9000, false, false), at(9250, false, true), at(9500, true, true)].contains(&true));
        // человек поменял сам, и рабочий стол на виду
        assert_eq!([at(10000, false, true), at(11000, false, true), at(11250, false, true)], [false, false, true]);
    }

    #[test]
    fn paces() {
        assert_eq!([(240, 120), (240, 48), (144, 120), (60, 120), (60, 48), (165, 48)].map(|(r, f)| super::pace(r, f)), [2, 4, 1, 1, 1, 3]);
    }

    #[test]
    fn individual_screens_can_change_without_changing_desktop_bounds() {
        let rect = |left, right| RECT { left, top: 0, right, bottom: 1080 };
        let before = [rect(0, 1920), rect(1920, 3840)];
        assert!(super::same_screens(&before, &[before[1], before[0]]));
        assert!(!super::same_screens(&before, &[rect(0, 1280), rect(1280, 3840)]));
        assert!(!super::same_screens(&before, &[before[0]]));
        assert!(!super::same_screens(&[before[0], before[0]], &before));
        let (now, mut odd) = (Instant::now(), None);
        let same = super::same_screens(&before, &[rect(0, 1280), rect(1280, 3840)]);
        assert!(!super::settled(&mut odd, same, false, now));
        assert!(!super::settled(&mut odd, same, true, now));
        assert!(super::settled(&mut odd, same, true, now + Duration::from_millis(1250)));
    }

    /// Passive API cost only. A simulated minute does not measure rendered FPS or game performance.
    #[test]
    #[ignore = "opt-in passive display query measurement"]
    fn refresh_probe() {
        println!("pair,policy,queries,microseconds_per_simulated_minute");
        for pair in 0..3 {
            let order = if pair == 1 { [true, false] } else { [false, true] };
            for candidate in order {
                let now = Instant::now();
                let Some(hz) = super::refresh_rate().filter(|hz| *hz > 1) else {
                    println!("display refresh query unavailable");
                    return;
                };
                let mut queries = 1;
                let mut refresh = super::Refresh::new(now, Some(hz));
                for n in 1..=240 {
                    if candidate {
                        refresh.update(now + Duration::from_millis(n * 250), false, || {
                            queries += 1;
                            super::refresh_rate()
                        });
                    }
                    std::hint::black_box(super::pace(refresh.hz(), 60));
                }
                assert_eq!(queries, if candidate { 13 } else { 1 });
                println!("{},{},{queries},{:.1}", pair + 1, if candidate { "candidate" } else { "2.19.3-one-query" }, now.elapsed().as_secs_f64() * 1e6);
            }
        }
    }
}
