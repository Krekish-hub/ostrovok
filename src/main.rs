//! Островок: запуск, связь между его окном, доком и Windows, место на экране.
#![windows_subsystem = "windows"]

#[macro_use]
mod lang;
mod audio;
mod band;
mod bar;
mod bright;
mod card;
mod cells;
mod clips;
mod days;
mod dock;
mod events;
mod field;
mod files;
mod find;
mod flow;
mod folders;
mod game;
mod hours;
mod instead;
mod isle;
mod jot;
mod legacy;
mod manage;
mod log;
mod media;
mod mixer;
mod paint;
mod parts;
mod pick;
mod piles;
mod played;
mod pose;
mod pour;
mod prefs;
mod qr;
mod quick;
mod rates;
mod sensors;
mod shelf;
mod shots;
mod sky;
mod start;
mod startup;
mod sys;
mod taskbar;
mod tasks;
mod tint;
mod tray;
mod update;
mod view;
mod wall;
mod words;

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::monitor::MonitorHandle;
use tao::window::{Window, WindowBuilder};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

pub enum Msg {
    ToUi(Value),
    /// Обложка идёт той же дорогой, что и сообщение о треке: иначе она могла бы его обогнать.
    Art(Option<isle::Cover>),
    Hover(bool),
    /// К островку что-то несут с нажатой кнопкой. `hint`: точно перетаскивание, пора раскрыться.
    Near { catch: bool, hint: bool },
    /// Игра или видео на весь экран: левый верхний угол этого экрана.
    Game(Option<(i32, i32)>),
    Ipc(Value),
    Reposition,
}

/// Область островка в пикселях экрана, по ней решаем, чьи сейчас клики.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Hit {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// На сколько человек сдвинул островок от середины вдоль верхнего края.
static SHIFT: AtomicI32 = AtomicI32::new(0);
/// Размер островка в тысячных долях обычного.
static ZOOM: AtomicI32 = AtomicI32::new(1000);

fn zoom() -> f64 {
    ZOOM.load(Ordering::Relaxed) as f64 / 1000.0
}

fn set_zoom(k: f64) {
    ZOOM.store((k.clamp(0.8, 1.5) * 1000.0).round() as i32, Ordering::Relaxed);
}

/// Экран, на который его перенесли. Пусто или экран отключён: живёт на главном.
static SCREEN: Mutex<String> = Mutex::new(String::new());
/// Сам монитор на том экране, см. `sys::panel`: номера экранов Windows меняет.
static PANEL: Mutex<String> = Mutex::new(String::new());
/// Экран, занятый игрой: левый верхний угол.
static GAME: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// Островок спрятан под игрой: свободного экрана нет.
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Островок раскрыт: если вкладка окажется ниже прошлой, курсор ещё считается внутри.
pub static OPEN: AtomicBool = AtomicBool::new(false);

/// Экран: левый верхний угол, размер в пикселях и масштаб.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f64,
}

/// Куда встанет островок, если его тянут: номер экрана под курсором и сдвиг от его середины.
/// `grab`: за какое место взялись, считая от середины островка.
fn settle(screens: &[Area], (cx, cy): (i32, i32), grab: f64) -> Option<(usize, i32)> {
    let away = |a: &Area| {
        let far = |v: i32, from: i32, len: i32| (from - v).max(v - (from + len - 1)).max(0) as i64;
        far(cx, a.x, a.w) + far(cy, a.y, a.h)
    };
    let (n, a) = screens.iter().enumerate().min_by_key(|(_, a)| away(a))?;
    // раскрытый островок (404) всегда остаётся на экране целиком
    let room = (a.w as f64 / 2.0 / a.scale - 212.0).max(0.0);
    let shift = ((cx as f64 - a.x as f64 - a.w as f64 / 2.0) / a.scale - grab).clamp(-room, room);
    // у середины прилипает
    Some((n, if shift.abs() < 24.0 { 0 } else { shift.round() as i32 }))
}

fn area(m: &MonitorHandle) -> Area {
    Area { x: m.position().x, y: m.position().y, w: m.size().width as i32, h: m.size().height as i32, scale: m.scale_factor() }
}

/// Какой экран взять: свой, а если на нём игра, то ближайший свободный. `true`: свободных нет.
fn free(screens: &[Area], own: usize, game: Option<(i32, i32)>) -> (usize, bool) {
    let busy = |a: &Area| game == Some((a.x, a.y));
    let Some(home) = screens.get(own) else { return (own, false) };
    if !busy(home) {
        return (own, false);
    }
    let near = |a: &Area| (a.x + a.w / 2 - home.x - home.w / 2).abs() + (a.y + a.h / 2 - home.y - home.h / 2).abs();
    screens.iter().enumerate().filter(|(_, a)| !busy(a)).min_by_key(|(_, a)| near(a)).map_or((own, true), |(n, _)| (n, false))
}

/// Все подключённые экраны с именами.
fn screens(window: &Window) -> Vec<(String, Area)> {
    let all = window.available_monitors().map(|m| (m.name().unwrap_or_default(), area(&m)));
    // проверка на одном мониторе: делаем вид, что его половины это два экрана
    if cfg!(debug_assertions) && std::env::var_os("OSTROVOK_HALVES").is_some() {
        return all.flat_map(|(n, a)| [(n.clone(), Area { w: a.w / 2, ..a }), (n + "+", Area { x: a.x + a.w / 2, w: a.w / 2, ..a })]).collect();
    }
    all.collect()
}

/// Экран, где живёт островок: выбранный, если он подключён, иначе главный. Экран с игрой уступаем ей.
fn monitor(window: &Window) -> Option<(Area, bool)> {
    let all = screens(window);
    let main = window.primary_monitor().and_then(|m| m.name()).unwrap_or_default();
    let (name, panel) = (SCREEN.lock().unwrap().clone(), PANEL.lock().unwrap().clone());
    // самих мониторов спрашиваем, только когда есть из чего выбирать
    let ids: Vec<_> = all.iter().map(|(n, _)| if panel.is_empty() || all.len() < 2 { String::new() } else { sys::panel(n) }).collect();
    let known: Vec<_> = all.iter().zip(&ids).map(|((n, _), id)| (n.as_str(), id.as_str())).collect();
    let find = |n: &str, id: &str| sys::whose(n, id, &known).map(|(n, _)| n);
    let own = Some(()).filter(|_| !name.is_empty()).and_then(|_| find(&name, &panel)).or_else(|| find(&main, "")).unwrap_or(0);
    let areas: Vec<_> = all.iter().map(|(_, a)| *a).collect();
    let (n, covered) = free(&areas, own, *GAME.lock().unwrap());
    areas.get(n).map(|a| (*a, covered))
}

/// Привязка во время явного перетаскивания: номера экранов могли смениться со времени сохранения.
#[derive(Default)]
struct DragPanel {
    started: bool,
}

impl DragPanel {
    fn pick(&mut self, was: &str, target: &str, end: bool, read: impl FnOnce(&str) -> String) -> Option<String> {
        let refresh = !self.started || end || was != target;
        self.started = !end;
        refresh.then(|| read(target))
    }

    fn missed(&mut self, end: bool) {
        if end { self.started = false; }
    }
}

/// Островок тянут мышью: ставит его под курсор, хоть на другой экран.
fn drag(window: &Window, grab: f64, end: bool, binding: &mut DragPanel) {
    let mut c = Default::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut c) }.is_err() {
        binding.missed(end);
        return;
    }
    let all = screens(window);
    let areas: Vec<_> = all.iter().map(|(_, a)| *a).collect();
    if let Some((n, shift)) = settle(&areas, (c.x, c.y), grab) {
        let was = std::mem::replace(&mut *SCREEN.lock().unwrap(), all[n].0.clone());
        if let Some(panel) = binding.pick(&was, &all[n].0, end, sys::panel) {
            *PANEL.lock().unwrap() = panel;
        }
        SHIFT.store(shift, Ordering::Relaxed);
    } else {
        binding.missed(end);
    }
}

/// Проверка рядом с настоящим островком: этот живёт за краем экрана.
fn aside() -> bool {
    cfg!(debug_assertions) && std::env::var("OSTROVOK_SIDE").is_ok_and(|v| v == "2")
}

/// Где островку стоять. None: экранов сейчас нет совсем. `on`: ответ `monitor`, он один на всех, кто живёт на этом экране.
fn stand(on: Option<(Area, bool)>) -> Option<isle::Spot> {
    let (m, covered) = on?;
    HIDDEN.store(covered, Ordering::Relaxed);
    let scale = zoom() * m.scale;
    let room = (m.w / 2 - (212.0 * scale) as i32).max(0);
    let shift = ((SHIFT.load(Ordering::Relaxed) as f64 * m.scale) as i32).clamp(-room, room);
    let x = if aside() { -4000 } else { m.x + m.w / 2 + shift };
    Some(isle::Spot { x, y: m.y, scale: scale as f32, covered })
}

/// Программа упала: вернуть панель Windows и открыться заново. Падает сразу после запуска: по кругу не пробуем.
fn catch_falls() {
    let born = Instant::now();
    // моложе этого новый островок не открываем: он падал бы без конца
    let young = Duration::from_secs(if view::window::quiet() { 3 } else { 60 });
    log::rescue(young);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        usual(why);
        log::fell(&why.to_string());
        let _ = std::fs::create_dir_all(sys::data_dir());
        let _ = std::fs::write(sys::data_dir().join("fall.txt"), format!("{} {why}", update::VERSION));
        // без панели человек остался бы совсем ни с чем, поэтому сначала она
        taskbar::restore();
        if born.elapsed() > young {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--again").spawn();
            }
        }
        // сразу и целиком: новый островок ждёт, пока этот освободит место
        let _ = unsafe { TerminateProcess(GetCurrentProcess(), 101) };
    }));
}

/// Экран для нижней панели: тот же, что у островка.
fn spot(on: Option<(Area, bool)>) -> Option<bar::Spot> {
    on.map(|(m, covered)| bar::Spot { x: m.x, y: m.y, w: m.w, h: m.h, scale: m.scale, covered })
}

/// Собирать значки у часов, если ещё не собираем.
fn collect(proxy: &EventLoopProxy<Msg>) {
    if !tray::WANT.swap(true, Ordering::Relaxed) {
        spawn(proxy, "tray", |_| tray::watch());
    }
}

/// Закрывает нижнюю панель, потом своё окно для значков у часов. `true`: панель была открыта.
fn close(dock: &mut Option<bar::Bar>) -> bool {
    let was = dock.take().is_some();
    if was {
        tray::stop();
    }
    was
}

/// `extra`: место справа под кружок рядом с островком.
fn hit_area(at: &isle::Spot, (w, h, extra): (f64, f64, f64)) -> Hit {
    let (scale, middle) = (at.scale as f64, at.x as f64);
    Hit {
        left: (middle - w / 2.0 * scale) as i32,
        right: (middle + (w / 2.0 + extra) * scale) as i32,
        // до самого края экрана: курсор, прижатый к верху, тоже считается
        top: at.y,
        bottom: at.y + ((isle::TOP as f64 + h) * scale) as i32,
    }
}

/// Имя потока видно в любом измерителе: сразу понятно, кто из них тратит процессор.
fn spawn(proxy: &EventLoopProxy<Msg>, name: &str, f: impl FnOnce(EventLoopProxy<Msg>) + Send + 'static) {
    let proxy = proxy.clone();
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || f(proxy)) {
        log::note(format!("не запустился поток {name}: {:?}", e.kind()));
    }
}

fn main() {
    lang::read();
    if std::env::args().any(|a| a == "--selftest") {
        sys::selftest();
        return;
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).is_some_and(|a| a == "--bar") {
        return bar::serve();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).is_some_and(|a| a == "--isle") {
        return isle::serve();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).is_some_and(|a| a == "--pal") {
        return isle::roam::serve();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).is_some_and(|a| a == "--wid") {
        return isle::wid::serve();
    }
    if std::env::args().nth(1).is_some_and(|a| a == "--wall") {
        wall::serve();
        return;
    }
    if std::env::args().nth(1).is_some_and(|a| a == "--pick") {
        return pick::serve();
    }
    if std::env::args().nth(1).is_some_and(|a| a == "--tasks") {
        std::process::exit(!manage::serve() as i32);
    }
    // событие из чужого сценария
    if std::env::args().nth(1).is_some_and(|a| a == "--live") {
        std::process::exit(events::word::run(&std::env::args().skip(2).collect::<Vec<_>>()));
    }
    // прежний островок тяжело упал сразу после запуска: возвращаем то, что он спрятал, и больше ничего
    if std::env::args().nth(1).is_some_and(|a| a == "--mend") {
        std::thread::sleep(Duration::from_millis(500));
        taskbar::restore();
        bright::recover();
        return;
    }
    if std::env::args().any(|a| a == "--sense") {
        sensors::serve();
        return;
    }
    if std::env::args().nth(1).is_some_and(|a| a == "--icons") {
        start::draw::serve();
        return;
    }
    if let Some(code) = startup::job() {
        std::process::exit(code);
    }
    // файл с видом открыли двойным щелчком: отдаём его работающему островку, а если его нет, открываем свой
    let look = std::env::args().skip_while(|a| a != "--style").nth(1);
    if look.as_ref().is_some_and(|path| folders::style(path)) || !sys::single_instance() {
        return;
    }

    catch_falls();
    log::open("островок", true);
    prefs::open();

    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // это окно никогда не видно: по нему узнаём об экранах, и его же просит закрыться установщик (по классу и заголовку).
    // Сам островок рисует своё окно в своём потоке
    let window = WindowBuilder::new().with_title("Островок").with_window_classname("Window Class").with_decorations(false).with_skip_taskbar(true).with_focused(false).with_visible(false).build(&event_loop).expect("window");

    let mut size = (140.0, 34.0, 0.0);
    // место, экран и размер нужны раньше самого островка: иначе он появился бы посередине и перепрыгнул
    let own = prefs::all();
    parts::read(&own);
    SHIFT.store(own.get("shift").and_then(Value::as_f64).unwrap_or(0.0) as i32, Ordering::Relaxed);
    *SCREEN.lock().unwrap() = own.get("screen").and_then(Value::as_str).unwrap_or_default().into();
    *PANEL.lock().unwrap() = own.get("panel").and_then(Value::as_str).unwrap_or_default().into();
    set_zoom(isle::zoom(&own));
    // экранов может не быть совсем: ждём спрятанными, пока не появятся
    let mut at = stand(monitor(&window)).unwrap_or(isle::Spot { x: 960, y: 0, scale: 1.0, covered: true });
    let hit = Arc::new(Mutex::new(hit_area(&at, size)));
    let (brightness, wanted) = std::sync::mpsc::channel::<u32>();
    let (player, commands) = std::sync::mpsc::channel::<media::Cmd>();
    let (keeper, files) = std::sync::mpsc::channel::<shelf::Cmd>();
    let (updater, updates) = std::sync::mpsc::channel::<update::Cmd>();
    let (starter, starts) = std::sync::mpsc::channel::<start::Cmd>();
    let (hider, hides) = std::sync::mpsc::channel::<taskbar::Cmd>();
    let (docker, docks) = std::sync::mpsc::channel::<dock::Cmd>();
    let _ = dock::BELL.set(docker.clone());
    let _ = taskbar::BELL.set(hider.clone());
    let mut queues = Some((wanted, commands, files, updates, starts, hides, docks));
    let mut dock: Option<bar::Bar> = None;
    let mut keep = Value::Null; // закреплённые программы и вид для нижней панели
    let mut wall: Option<wall::Wall> = None;
    let main_proxy = proxy.clone();
    let mut pal: Option<isle::roam::Host> = None;
    let mut wid: Option<isle::wid::Host> = None;
    let mut hear = false; // полоски музыки видно на карточке рабочего стола
    let mut sense = [false; 4]; // датчики нужны островку, вместе с видеокартой, нужны карточке
    let mut meter = false; // островок показывает полоски музыки
    let mut beat = false; // под неё танцует питомец
    let mut fullscreen = false;
    let mut drag_panel = DragPanel::default();
    // громкость и яркость для быстрых настроек панели: их открывают и тогда, когда ничего не менялось
    let mut levels = [Value::Null, Value::Null];
    let mut quick = false;
    let asks = proxy.clone();
    let Some(isle) = isle::Host::open(at, own, move |v| drop(asks.send_event(Msg::Ipc(v)))) else {
        taskbar::restore();
        sys::alert(t!("Не удалось открыть островок: Windows не дала ему рисовать на экране. Обновите драйвер видеокарты и запустите островок снова.", "Ostrovok could not open: Windows did not let it draw on the screen. Update the graphics driver and start Ostrovok again."));
        return;
    };
    let mut isle = Some(isle);
    log::seen();
    if let Some(path) = look {
        isle::tell(json!({"t": "style", "open": path}));
    }

    event_loop.run(move |event, _, flow| {
        if !matches!(event, Event::NewEvents(StartCause::Poll)) {
            *flow = ControlFlow::Wait;
        }
        let to_ui = isle::tell;
        // без островка панель задач должна быть на месте
        if let Event::LoopDestroyed = event {
            isle = None;
            prefs::save();
            hours::save();
            jot::flush();
            close(&mut dock);
            pal = None;
            wid = None;
            wall = None;
            paint::close();
            taskbar::restore();
            bright::restore();
            folders::unveil();
            log::close(true);
            return;
        }
        // установщик просит закрыться перед обновлением или удалением
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = &event {
            *flow = ControlFlow::Exit;
            return;
        }
        let Event::UserEvent(msg) = event else { return };
        let move_to = |at: &mut isle::Spot| {
            let on = monitor(&window);
            *at = stand(on).unwrap_or(isle::Spot { covered: true, ..*at });
            isle.iter().for_each(|i| i.place(*at));
            on
        };
        match msg {
            // островок спрятан под игрой: предупреждение о заряде никто не увидит, через минуту придёт новое
            Msg::ToUi(v) if fullscreen && ["mouse", "keys", "phones"].iter().any(|t| v["t"] == *t) => {}
            Msg::ToUi(mut v) => {
                log::heard(&v);
                if v["t"] == "media" {
                    isle::roam::music(v["playing"] == true);
                }
                bar::feel(&v);
                isle::wid::feel(&v);
                if let Some(n) = ["vol", "bright"].iter().position(|t| v["t"] == *t) {
                    levels[n] = v.clone();
                    if quick {
                        v["quiet"] = json!(true); // ползунок и так перед глазами, плашка островка не нужна
                        bar::tell(v.clone());
                    }
                }
                to_ui(v)
            }
            Msg::Art(c) => {
                isle::wid::art(c.as_ref());
                isle::art(c)
            }
            Msg::Hover(on) => to_ui(json!({"t": "hover", "on": on})),
            Msg::Near { catch, hint } => to_ui(json!({"t": "near", "on": hint, "catch": catch})),
            Msg::Game(at) => {
                *GAME.lock().unwrap() = at;
                let _ = main_proxy.send_event(Msg::Reposition);
            }
            Msg::Reposition => {
                log::alive();
                wall::Wall::look(&mut wall);
                let room = spot(move_to(&mut at));
                let on = HIDDEN.load(Ordering::Relaxed);
                if on != fullscreen {
                    fullscreen = on;
                    sys::METER.set((meter || beat || hear) && !on);
                }
                wid.iter().for_each(|w| w.cover(on));
                if let (Some(p), Some(s)) = (&pal, room) {
                    p.place(s, at.x);
                }
                *hit.lock().unwrap() = hit_area(&at, size);
                if let (Some(d), Some(at)) = (&dock, room) {
                    d.place(at);
                    collect(&proxy); // при быстром переключении возврат панели Windows мог остановить и новый сбор
                }
            }
            Msg::Ipc(v) => match v["t"].as_str().unwrap_or("") {
                "ready" => {
                    // прежние версии помнили только номер экрана: дописываем сам монитор
                    let (name, mut panel) = (SCREEN.lock().unwrap().clone(), PANEL.lock().unwrap());
                    if panel.is_empty() && !name.is_empty() {
                        *panel = sys::panel(&name);
                        to_ui(json!({"t": "place", "x": SHIFT.load(Ordering::Relaxed), "screen": name, "panel": *panel}));
                    }
                    drop(panel);
                    to_ui(json!({"t": "autostart", "on": sys::autostart()}));
                    to_ui(json!({"t": "version", "v": update::VERSION}));
                    to_ui(log::about());
                    let area = hit.clone();
                    spawn(&proxy, "sys watch_cursor", move |p| sys::watch_cursor(p, area));
                    spawn(&proxy, "sys watch_system", sys::watch_system);
                    spawn(&proxy, "sys watch_volume", sys::watch_volume);
                    spawn(&proxy, "audio watch", audio::watch);

                    spawn(&proxy, "sensors watch", sensors::watch);
                    spawn(&proxy, "game heat", |_| game::heat());
                    spawn(&proxy, "tint", tint::watch);
                    spawn(&proxy, "sys watch_meter", sys::watch_meter);
                    spawn(&proxy, "start watch_hotkey", start::watch_hotkey);
                    spawn(&proxy, "dock watch_cursor", |_| dock::watch_cursor());
                    spawn(&proxy, "startup watch", |_| startup::watch());
                    spawn(&proxy, "folders", |_| folders::watch());

                    if let Some((wanted, commands, files, updates, starts, hides, docks)) = queues.take() {
                        spawn(&proxy, "dock", move |_| dock::watch(docks));
                        spawn(&proxy, "taskbar", move |p| taskbar::watch(p, hides));
                        spawn(&proxy, "start", move |p| start::watch(p, starts));
                        spawn(&proxy, "update", move |p| update::watch(p, updates));
                        spawn(&proxy, "shelf", move |p| shelf::watch(p, files));
                        spawn(&proxy, "bright", move |p| bright::watch(p, wanted));
                        spawn(&proxy, "media", move |p| media::watch(p, commands));
                    }
                    parts::start(&proxy);
                    hours::turn(prefs::all().get("hours") == Some(&json!(true)));
                    clips::turn(clips::LOG, prefs::all().get("clip") == Some(&json!(true)));
                    shots::turn(prefs::all().get("shot") == Some(&json!(true)));
                }
                "rect" => {
                    OPEN.store(v["open"] == true, Ordering::Relaxed);
                    size = (v["w"].as_f64().unwrap_or(140.0), v["h"].as_f64().unwrap_or(34.0), v["right"].as_f64().unwrap_or(0.0));
                    *hit.lock().unwrap() = hit_area(&at, size);
                }
                "move" => {
                    SHIFT.store(v["x"].as_f64().unwrap_or(0.0) as i32, Ordering::Relaxed);
                    *SCREEN.lock().unwrap() = v["screen"].as_str().unwrap_or_default().into();
                    *PANEL.lock().unwrap() = v["panel"].as_str().unwrap_or_default().into();
                    move_to(&mut at);
                    *hit.lock().unwrap() = hit_area(&at, size);
                }
                "drag" => {
                    let end = v["end"] == true;
                    drag(&window, v["grab"].as_f64().unwrap_or(0.0) * zoom(), end, &mut drag_panel);
                    let room = spot(move_to(&mut at));
                    *hit.lock().unwrap() = hit_area(&at, size);
                    if end {
                        to_ui(json!({"t": "place", "x": SHIFT.load(Ordering::Relaxed), "screen": *SCREEN.lock().unwrap(), "panel": *PANEL.lock().unwrap()}));
                        if let (Some(d), Some(at)) = (&dock, room) {
                            d.place(at); // нижняя панель переезжает вместе с островком
                        }
                    }
                }
                "volume" => sys::set_volume(v["v"].as_f64().unwrap_or(0.0) as f32 / 100.0),
                "bright" => {
                    let Some(k) = percent(&v["v"]) else { return };
                    let _ = brightness.send(k);
                    // монитор о нашей же команде не сообщает: без этого ползунок возвращался на прежнее место
                    levels[1] = json!({"t": "bright", "v": k, "quiet": true});
                    if v["dock"] == true {
                        to_ui(levels[1].clone());
                    }
                }
                "media" => {
                    let _ = player.send(match v["do"].as_str().unwrap_or("") {
                        "next" => media::Cmd::Next,
                        "prev" => media::Cmd::Prev,
                        "seek" => media::Cmd::Seek(v["to"].as_f64().unwrap_or(0.0)),
                        _ => media::Cmd::Toggle,
                    });
                }
                "events" => events::asked(&v),
                "sky" => sky::asked(&v),
                "mixer" => mixer::asked(&v),
                "rates" => rates::asked(),
                "words" => words::asked(&v),
                "shelf" => match v["do"].as_str().unwrap_or("") {
                    // сетевая папка может отвечать минуту, островок её ждать не должен
                    "open" => {
                        let list = shelf::paths(&v);
                        std::thread::spawn(move || {
                            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                            list.iter().for_each(|p| sys::open(p));
                        });
                    }
                    "check" => {
                        let _ = keeper.send(shelf::Cmd::Check(shelf::paths(&v)));
                    }
                    // пока тянут, окно островка само пропускает мышь насквозь
                    "drag" => {
                        let ok = isle::share(|| shelf::drag(&shelf::paths(&v)));
                        to_ui(json!({"t": "dragged", "ok": ok}));
                    }
                    _ => {
                        let _ = keeper.send(shelf::Cmd::Info(shelf::paths(&v)));
                    }
                },
                "meter" | "beat" => {
                    *(if v["t"] == "beat" { &mut beat } else { &mut meter }) = v["on"] == true;
                    sys::METER.set((meter || beat || hear) && !fullscreen);
                }
                // питомец на рабочем столе: просьбы островка ему и его новости островку
                "roam" => {
                    let ask = main_proxy.clone();
                    isle::roam::Host::hang(&mut pal, &v, spot(monitor(&window)).map(|s| (s, at.x)), move |v| drop(ask.send_event(Msg::Ipc(v))));
                }
                "pal" => to_ui(v),
                // карточки на рабочем столе: просьбы островка им, а их просьбы островку и сторожам
                "wid" => {
                    let ask = main_proxy.clone();
                    isle::wid::Host::hang(&mut wid, &v, fullscreen, move |v| drop(ask.send_event(Msg::Ipc(v))));
                }
                "cards" if v["hear"].is_null() => to_ui(v),
                "sense" | "cards" => {
                    if v["t"] == "sense" {
                        (sense[0], sense[1]) = (v["on"] == true, v["video"] == true);
                    } else {
                        (hear, sense[2], sense[3]) = (v["hear"] == true, v["sense"] == true, v["network"] == true);
                        sys::METER.set((meter || beat || hear) && !fullscreen);
                    }
                    sensors::VIDEO.store(sense[1] || sense[2], Ordering::Relaxed);
                    sensors::NETWORK_WIDGET.store(sense[3], Ordering::Relaxed);
                    sensors::WANTED.set(sense[0] || sense[2] || sense[3]);
                }
                "tint" => tint::WANTED.set(true),
                "mute" => sys::set_mute(v["on"].as_bool().unwrap_or(false)),
                "autostart" => {
                    sys::set_autostart(v["on"].as_bool().unwrap_or(false));
                    to_ui(json!({"t": "autostart", "on": sys::autostart()}));
                }
                "keep" => {
                    keep = v;
                    bar::tell(keep.clone());
                    isle::wid::feel(&keep);
                }
                "taskbar" => {
                    if v["do"] == "peek" {
                        let _ = hider.send(taskbar::Cmd::Peek);
                        return;
                    }
                    // «win»: панель Windows, «none»: никакой, «dock»: наша
                    let want = v["mode"].as_str().unwrap_or("win");
                    let _ = hider.send(taskbar::Cmd::Hide(want != "win"));
                    taskbar::EDGE.store(want == "none", Ordering::Relaxed);
                    if want != "dock" {
                        quick = false;
                        if close(&mut dock) {
                            let _ = docker.send(dock::Cmd::Off);
                        }
                    } else if dock.is_none() {
                        // экранов сейчас нет совсем: ждёт спрятанной, пока не появятся
                        let at = spot(monitor(&window)).unwrap_or(bar::Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, covered: true });
                        let ask = main_proxy.clone();
                        dock = bar::Bar::open(at, keep.clone(), move |v| drop(ask.send_event(Msg::Ipc(v))));
                        quick::send(quick::Cmd::Net);
                        if dock.is_some() {
                            collect(&proxy);
                        } else {
                            // без своей панели человек не должен остаться совсем без панели
                            let _ = hider.send(taskbar::Cmd::Hide(false));
                            to_ui(json!({"t": "nodock"}));
                        }
                    }
                }
                "files" => {
                    let path = v["path"].as_str().unwrap_or("").to_string();
                    std::thread::spawn(move || folders::show(&path, &[]));
                }
                "tasks" => {
                    let boot = v["boot"] == true;
                    std::thread::spawn(move || match parts::on(parts::Part::Tasks) {
                        true => drop(manage::open_at(boot)),
                        false if boot => sys::open("ms-settings:startupapps"),
                        false => startup::real(),
                    });
                }
                // строка поиска: файлы, настройки Windows, буфер обмена
                "seek" => find::heard(&v),
                "clip" => clips::asked(&v),
                "shot" => shots::asked(&v, &main_proxy),
                "instead" if v["do"] == "real" => instead::real(),
                "instead" => instead::set(v["on"] == true, &proxy),
                "dock" => {
                    let h = || v["h"].as_i64().unwrap_or(0) as isize;
                    let what = v["do"].as_str().unwrap_or("");
                    match what {
                        "pins" => {
                            keep["pins"] = v["list"].clone();
                            to_ui(json!({"t": "pins", "list": v["list"]}));
                            return;
                        }
                        "stacks" => {
                            keep["dock"]["stacks"] = v["list"].clone();
                            to_ui(json!({"t": "stacks", "list": v["list"]}));
                            return;
                        }
                        // питомца отправили домой прямо из дока
                        "home" => {
                            let off = json!({"t": "keeps", "k": "pet.walk", "v": false});
                            prefs::heard(&off);
                            keep["pet"]["walk"] = json!(false);
                            bar::tell(keep.clone());
                            to_ui(off);
                            return;
                        }
                        // программы без ярлыка: запомнить или забыть
                        "own" => start::adopt(v["id"].as_str().unwrap_or(""), v["on"] == true),
                        _ => {}
                    }
                    // просьба шла, а панель уже закрыли: сохранить закреплённое надо, остальное ни к чему
                    if dock.is_none() {
                        return;
                    }
                    let _ = docker.send(match what {
                        "ready" => {
                            dock::ON.store(true, Ordering::Relaxed);
                            dock::Cmd::Ready
                        }
                        // выехала на вид
                        "seen" => dock::Cmd::Look,
                        "icons" => {
                            let ids = v["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect();
                            let sides = v["sides"].as_array().into_iter().flatten().filter_map(|n| n.as_u64()).map(|n| n.clamp(16, 256) as u32).collect();
                            dock::Cmd::Icons(ids, sides, v["tile"].as_u64().and_then(|c| bar::Dye::from(c as u32)))
                        }
                        "show" => dock::Cmd::Show(h()),
                        "min" => dock::Cmd::Min(h()),
                        "min-app" => dock::Cmd::MinApp(
                            v["id"].as_str().unwrap_or("").into(),
                            v["list"].as_array().into_iter().flatten().filter_map(|h| h.as_i64())
                                .filter_map(|h| isize::try_from(h).ok()).collect(),
                        ),
                        "close" => dock::Cmd::Close(h()),
                        "quit" => dock::Cmd::Quit(v["id"].as_str().unwrap_or("").into()),
                        "lang" => dock::Cmd::Lang,
                        "bare" => dock::Cmd::Bare,
                        "launch" => {
                            let _ = starter.send(start::Cmd::Launch(v["id"].as_str().unwrap_or("").to_string()));
                            return;
                        }
                        "own" => dock::Cmd::Ready, // прислать список заново
                        "start" => return to_ui(json!({"t": "hotkey"})),
                        // из меню дока: его настройки в островке и обычная панель вместо него
                        "tune" => return to_ui(json!({"t": "tune"})),
                        "plain" => return to_ui(json!({"t": "nodock"})),
                        "quick" => {
                            quick = v["on"] == true;
                            if quick {
                                quick::send(quick::Cmd::State);
                                levels.iter().filter(|l| !l.is_null()).for_each(|l| bar::tell(l.clone()));
                            }
                            return;
                        }
                        "radio" => return quick::send(quick::Cmd::Radio { wifi: v["wifi"] == true, on: v["on"] == true }),
                        "nets" => return quick::send(quick::Cmd::Nets),
                        "join" => return quick::send(quick::Cmd::Join(v["name"].as_str().unwrap_or("").into())),
                        "output" => return quick::send(quick::Cmd::Output(v["id"].as_str().unwrap_or("").into())),
                        "settings" => {
                            return sys::open(match v["page"].as_str().unwrap_or("") {
                                "nets" => "ms-availablenetworks:",
                                "place" => "ms-settings:privacy-location",
                                "bt" => "ms-settings:bluetooth",
                                "sound" => "ms-settings:sound",
                                "net" => "ms-settings:network",
                                "wire" => "ms-settings:network-ethernet",
                                _ => "ms-settings:",
                            })
                        }
                        "tray" => return tray::send(tray::Cmd::Open(v["on"] == true)),
                        "icon" => {
                            return tray::send(tray::Cmd::Click { id: v["id"].as_u64().unwrap_or(0) as u32, button: v["button"].as_u64().unwrap_or(0) as u8, double: v["double"] == true })
                        }
                        // панель Windows ненадолго: если какой-то значок к нам не попал
                        "windows" => {
                            let _ = hider.send(taskbar::Cmd::Peek);
                            return;
                        }
                        "piles" => {
                            let ids = v["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect();
                            return piles::send(piles::Cmd::Set(ids, v["side"].as_u64().unwrap_or(40).clamp(16, 160) as u32));
                        }
                        "opened" => return piles::send(piles::Cmd::Seen(v["id"].as_str().unwrap_or("").into())),
                        "whole" | "open" | "reveal" => {
                            let (what, path) = (what.to_string(), v["path"].as_str().or(v["id"].as_str()).unwrap_or("").to_string());
                            std::thread::spawn(move || piles::open(&what, &path));
                            return;
                        }
                        "front" => return start::front(),
                        "center" => return sys::open("ms-actioncenter:"),
                        _ => return,
                    });
                }
                "start" => {
                    let id = || v["id"].as_str().unwrap_or("").to_string();
                    let _ = starter.send(match v["do"].as_str().unwrap_or("") {
                        "launch" => start::Cmd::Launch(id()),
                        "window" => start::Cmd::Window(v["h"].as_i64().unwrap_or(0) as isize),
                        "power" => start::Cmd::Power(id()),
                        _ => start::Cmd::Open(Instant::now()),
                    });
                }

                "update" => match update::Request::parse(&v) {
                    Some(update::Request::Auto(on)) => update::AUTO.store(on, Ordering::Relaxed),
                    Some(update::Request::Run(cmd)) => {
                        if updater.send(cmd).is_err() {
                            to_ui(json!({"t":"update", "state":"failed"}));
                        }
                    }
                    None => log::note("неизвестная команда обновления"),
                },
                "wall" => wall::Wall::hang(&mut wall, &v),
                // свои обои: выбрать файл или прислать картинку для карточки
                "own" if v["do"] == "pick" => pick::ask(),
                "own" => drop(std::thread::spawn(wall::picture)),
                "sing" => wall::Wall::sing(&mut wall, &v),
                "zoom" => {
                    set_zoom(v["k"].as_f64().unwrap_or(1.0));
                    move_to(&mut at);
                    *hit.lock().unwrap() = hit_area(&at, size);
                }
                "keeps" => {
                    prefs::heard(&v);
                    parts::heard(&v, &proxy);
                    hours::heard(&v);
                    clips::heard(&v);
                    shots::heard(&v);
                }
                "style" => {
                    std::thread::spawn(move || {
                        if let Some(path) = v["open"].as_str() {
                            to_ui(isle::style::open(path));
                        } else if let Some(path) = isle::style::save(&v["save"]) {
                            to_ui(json!({"t": "drop", "paths": [path.to_string_lossy()], "style": true}));
                        }
                    });
                }
                // готовый отчёт ложится на полку: оттуда человек сам перетащит его в чат
                "report" => {
                    std::thread::spawn(move || match log::report() {
                        Some(path) => to_ui(json!({"t": "drop", "paths": [path.to_string_lossy()], "report": true})),
                        None => to_ui(json!({"t": "report", "ok": false})),
                    });
                }
                "privacy" => sys::open("ms-settings:privacy-notifications"),
                "quit" => *flow = ControlFlow::Exit,
                _ => {}
            },
        }
    });
}

/// Проценты из сообщения. Островок считает дробными, и `as_u64` на «50.0» отвечает «не число»:
/// с 2.0 до 2.1.1 его ползунок яркости поэтому всегда ставил 50.
fn percent(v: &serde_json::Value) -> Option<u32> {
    v.as_f64().map(|v| v.round().clamp(0.0, 100.0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percents() {
        // ровно то, что шлёт ползунок островка, и то, что шлёт док
        assert_eq!(percent(&json!({"v": 73.0f32})["v"]), Some(73));
        assert_eq!(percent(&json!(12i32)), Some(12));
        assert_eq!((percent(&json!(140.0)), percent(&json!(-3))), (Some(100), Some(0)));
        // непонятную просьбу не выполняем, а не угадываем
        assert_eq!(percent(&serde_json::Value::Null), None);
    }

    #[test]
    fn explicit_drag_rebinds_physical_monitor_even_if_old_name_matches() {
        // After renumbering, monitor A kept its panel ID but now has DISPLAY2.
        // The first processed drag target can already be on B (DISPLAY1).
        let all = [("DISPLAY2", "A"), ("DISPLAY1", "B")];
        let areas = [
            Area { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0 },
            Area { x: 1920, y: 0, w: 1920, h: 1080, scale: 1.0 },
        ];
        let was = "DISPLAY1";
        assert_eq!(sys::whose(was, "A", &all), Some((0, true)), "saved panel restores A");
        let (n, _) = settle(&areas, (2600, 10), 0.0).unwrap();
        let target = all[n].0;
        assert_eq!(target, was);
        let mut binding = DragPanel::default();
        let panel = binding.pick(was, target, false, |name| {
            assert_eq!(name, target);
            all[n].1.into()
        });
        assert_eq!(panel.as_deref(), Some("B"), "explicit target must replace the stale panel ID even when its name matches");
        assert_eq!(sys::whose(target, panel.as_deref().unwrap(), &all), Some((1, true)), "move_to stays on B");
        assert_eq!(binding.pick(target, target, false, |_| panic!("no repeated panel lookup")), None);
        assert_eq!(binding.pick(target, target, true, |_| "B".into()).as_deref(), Some("B"), "end records the final target and ends the gesture");
    }

    #[test]
    fn drag_panel_lookup_is_scoped_to_gesture_and_missing_ids_fall_back_to_name() {
        let mut binding = DragPanel::default();
        binding.missed(false); // no monitor found: first successful target still rebinds
        assert_eq!(binding.pick("DISPLAY1", "DISPLAY1", false, |_| "B".into()).as_deref(), Some("B"));
        assert_eq!(binding.pick("DISPLAY1", "DISPLAY1", false, |_| panic!("no repeated lookup")), None);
        assert_eq!(binding.pick("DISPLAY1", "DISPLAY2", false, |_| "A".into()).as_deref(), Some("A"));
        binding.missed(true); // release or capture loss while no monitor was available
        let fallback = binding.pick("DISPLAY2", "DISPLAY2", true, |_| String::new()).unwrap();
        assert_eq!(sys::whose("DISPLAY2", &fallback, &[("DISPLAY1", "B"), ("DISPLAY2", "A")]), Some((1, true)));
        assert_eq!(binding.pick("DISPLAY2", "DISPLAY2", false, |_| "A".into()).as_deref(), Some("A"), "new gesture reads again");
    }

    #[test]
    fn screens() {
        let one = Area { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0 };
        let right = Area { x: 1920, y: 200, w: 3840, h: 2160, scale: 1.5 };
        let left = Area { x: -1280, y: 0, w: 1280, h: 1024, scale: 1.0 };
        let all = [one, right, left];
        assert_eq!(settle(&all, (960, 10), 0.0), Some((0, 0)));
        assert_eq!(settle(&all, (980, 10), 0.0), Some((0, 0))); // у середины прилипает
        assert_eq!(settle(&all, (1400, 10), 40.0), Some((0, 400)));
        assert_eq!(settle(&all, (1919, 10), 0.0), Some((0, 748))); // раскрытый не вылезет за край
        assert_eq!(settle(&all, (3840 + 300, 210), 0.0), Some((1, 200))); // масштаб 150 %
        assert_eq!(settle(&all, (-640, 5), 0.0), Some((2, 0)));
        assert_eq!(settle(&all, (3000, 20), 0.0).unwrap().0, 1); // над вторым экраном пусто, он ближе
        assert_eq!(settle(&[], (0, 0), 0.0), None);

        assert_eq!(free(&all, 0, None), (0, false));
        assert_eq!(free(&all, 0, Some((1920, 200))), (0, false)); // игра на чужом экране не мешает
        assert_eq!(free(&all, 0, Some((0, 0))), (2, false)); // уходим на ближайший
        assert_eq!(free(&all, 1, Some((1920, 200))), (0, false));
        assert_eq!(free(&all[..1], 0, Some((0, 0))), (0, true)); // деться некуда, прячемся
    }
}
