//! Островок: окно поверх всех, интерфейс в WebView2, данные из Windows API.
#![windows_subsystem = "windows"]

mod audio;
mod bright;
mod dock;
mod media;
mod mouse;
mod sensors;
mod shelf;
mod start;
mod sys;
mod taskbar;
mod update;

use serde_json::{json, Value};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use windows::Win32::Foundation::RECT;
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const HTML: &str = include_str!("../ui/index.html");
/// Окно всегда одного размера, меняется только островок внутри: так анимация не дёргается.
const STAGE: (f64, f64) = (480.0, 300.0);
const TOP: f64 = 8.0;
const DOCK_HTML: &str = include_str!("../ui/dock.html");
/// Окно нижней панели: запас по высоте нужен увеличенным значкам и меню.
const DOCK: (f64, f64) = (1500.0, 330.0);
/// Сколько места внизу экрана панель занимает у остальных окон.
const DOCK_ROOM: f64 = 76.0;

pub enum Msg {
    ToUi(Value),
    Hover(bool),
    /// К островку что-то несут с нажатой кнопкой. `hint`: точно перетаскивание, пора раскрыться.
    Near { catch: bool, hint: bool },
    /// Игра или видео на весь экран: там, где островок, и на главном экране, где панель.
    Fullscreen { here: bool, main: bool },
    Ipc(Value),
    Reposition,
    ToDock(Value),
    /// Курсор над нижней панелью и его место по горизонтали, в пикселях экрана.
    DockHover(bool, i32),
    DockReady,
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
/// Экран, на который его перенесли. Пусто или экран отключён: живёт на главном.
static SCREEN: Mutex<String> = Mutex::new(String::new());
/// Левый верхний угол экрана, на котором островок сейчас.
pub static AT: (AtomicI32, AtomicI32) = (AtomicI32::new(0), AtomicI32::new(0));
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

/// Островок тянут мышью: ставит его под курсор, хоть на другой экран.
fn drag(window: &Window, grab: f64) {
    let mut c = Default::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut c) }.is_err() {
        return;
    }
    let all: Vec<_> = window.available_monitors().collect();
    let areas: Vec<_> = all.iter().map(|m| Area { x: m.position().x, y: m.position().y, w: m.size().width as i32, h: m.size().height as i32, scale: m.scale_factor() }).collect();
    if let Some((n, shift)) = settle(&areas, (c.x, c.y), grab) {
        *SCREEN.lock().unwrap() = all[n].name().unwrap_or_default();
        SHIFT.store(shift, Ordering::Relaxed);
        place(window);
    }
}

/// Ставит окно на его место вверху экрана. Если оно уже там, ничего не трогает.
fn place(window: &Window) {
    let name = SCREEN.lock().unwrap().clone();
    if let Some(m) = window.available_monitors().find(|m| !name.is_empty() && m.name().as_ref() == Some(&name)).or_else(|| window.primary_monitor()) {
        AT.0.store(m.position().x, Ordering::Relaxed);
        AT.1.store(m.position().y, Ordering::Relaxed);
        let size: PhysicalSize<u32> = LogicalSize::new(STAGE.0, STAGE.1).to_physical(m.scale_factor());
        let room = (m.size().width as i32 / 2 - (212.0 * m.scale_factor()) as i32).max(0);
        let shift = ((SHIFT.load(Ordering::Relaxed) as f64 * m.scale_factor()) as i32).clamp(-room, room);
        let x = m.position().x + (m.size().width as i32 - size.width as i32) / 2 + shift;
        let target = PhysicalPosition::new(x, m.position().y);
        if window.outer_position().ok() != Some(target) {
            window.set_outer_position(target);
        }
        if window.inner_size() != size {
            window.set_inner_size(size);
        }
    }
}

/// Нижняя панель: окно, страница в нём и место, которое для неё выделено.
struct Dock {
    webview: WebView,
    window: Window,
    room: Option<(i32, i32, i32)>,
    /// Где панель внутри окна: слева, сверху, ширина.
    rect: (f64, f64, f64),
}

impl Dock {
    fn new(target: &EventLoopWindowTarget<Msg>, context: &mut WebContext, proxy: &EventLoopProxy<Msg>) -> Option<Dock> {
        let window = WindowBuilder::new()
            .with_title("Островок: панель")
            .with_inner_size(LogicalSize::new(DOCK.0, DOCK.1))
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top(true)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_focused(false)
            .with_focusable(false)
            .with_visible(false)
            .build(target)
            .ok()?;
        let _ = window.set_ignore_cursor_events(true);
        let ipc = proxy.clone();
        let webview = WebViewBuilder::new_with_web_context(context)
            .with_transparent(true)
            .with_focused(false)
            .with_browser_accelerator_keys(false)
            .with_custom_protocol("island".into(), |_, _| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(Cow::Borrowed(DOCK_HTML.as_bytes()))
                    .unwrap()
            })
            .with_ipc_handler(move |req| {
                if let Ok(v) = serde_json::from_str(req.body()) {
                    let _ = ipc.send_event(Msg::Ipc(v));
                }
            })
            .with_url("island://localhost/dock")
            .build(&window)
            .ok()?;
        let mut dock = Dock { webview, window, room: None, rect: (0.0, 0.0, 0.0) };
        dock.place();
        Some(dock)
    }

    /// Низ главного экрана по центру. Зовётся раз в секунду и трогает окно, только если место сбилось.
    fn place(&mut self) {
        let Some(m) = self.window.primary_monitor() else { return };
        let (scale, at, full) = (m.scale_factor(), m.position(), m.size());
        let w = ((DOCK.0 * scale) as u32).min(full.width);
        let size = PhysicalSize::new(w, (DOCK.1 * scale) as u32);
        let bottom = at.y + full.height as i32;
        let target = PhysicalPosition::new(at.x + (full.width as i32 - w as i32) / 2, bottom - size.height as i32);
        if self.window.inner_size() != size {
            self.window.set_inner_size(size);
        }
        if self.window.outer_position().ok() != Some(target) {
            self.window.set_outer_position(target);
        }
        let height = (DOCK_ROOM * scale) as i32;
        let room = Some((full.width as i32, bottom, height));
        if self.room != room {
            if self.room.is_some() {
                dock::release(self.window.hwnd());
            }
            self.room = room;
            dock::reserve(self.window.hwnd(), height, RECT { left: at.x, top: at.y, right: at.x + full.width as i32, bottom });
        }
        self.area();
    }

    /// Считаем заново при каждой сверке: выделяя место, Windows сама сдвигает окна, и наше тоже.
    fn area(&self) {
        let (s, at) = (self.window.scale_factor(), self.window.outer_position().unwrap_or_default());
        let (x, y, w) = self.rect;
        let left = at.x + (x * s) as i32;
        // до самого края экрана: в край попасть легче всего
        let bottom = at.y + self.window.inner_size().height as i32;
        *dock::AREA.lock().unwrap() = Hit { left, right: left + (w * s) as i32, top: at.y + (y * s) as i32, bottom };
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        dock::ON.store(false, Ordering::Relaxed);
        dock::release(self.window.hwnd());
    }
}

/// `extra`: место справа под кружок рядом с островком.
fn hit_area(window: &Window, (w, h, extra): (f64, f64, f64)) -> Hit {
    let scale = window.scale_factor();
    let pos = window.inner_position().unwrap_or_default();
    let center = pos.x as f64 + window.inner_size().width as f64 / 2.0;
    Hit {
        left: (center - w / 2.0 * scale) as i32,
        right: (center + (w / 2.0 + extra) * scale) as i32,
        // до самого края экрана: курсор, прижатый к верху, тоже считается
        top: pos.y,
        bottom: pos.y + ((TOP + h) * scale) as i32,
    }
}

fn spawn(proxy: &EventLoopProxy<Msg>, f: impl FnOnce(EventLoopProxy<Msg>) + Send + 'static) {
    let proxy = proxy.clone();
    std::thread::spawn(move || f(proxy));
}

fn main() {
    if std::env::args().any(|a| a == "--selftest") {
        sys::selftest();
        return;
    }
    if !sys::single_instance() {
        return;
    }

    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Островок")
        .with_inner_size(LogicalSize::new(STAGE.0, STAGE.1))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_always_on_top(true)
        .with_skip_taskbar(true)
        .with_undecorated_shadow(false)
        .with_focused(false)
        .with_focusable(false)
        .with_visible(false)
        .build(&event_loop)
        .expect("window");
    place(&window);
    let _ = window.set_ignore_cursor_events(true);

    let mut size = (124.0, 34.0, 0.0);
    let hit = Arc::new(Mutex::new(hit_area(&window, size)));

    let mut context = WebContext::new(Some(sys::data_dir()));
    let ipc = proxy.clone();

    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_transparent(true)
        .with_focused(false)
        // Ctrl+R, F5 и печать страницы островку не нужны
        .with_browser_accelerator_keys(false)
        .with_custom_protocol("island".into(), |_, _| {
            wry::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .body(Cow::Borrowed(HTML.as_bytes()))
                .unwrap()
        })

        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str(req.body()) {
                let _ = ipc.send_event(Msg::Ipc(v));
            }
        })
        .with_url("island://localhost/")
        .build(&window);
    let webview = match webview {
        Ok(w) => w,
        Err(e) => {
            sys::alert(&format!(
                "Не удалось запустить WebView2.\n\nУстановите «Microsoft Edge WebView2 Runtime» с сайта Microsoft и запустите островок снова.\n\n{e}"
            ));
            return;
        }
    };

    let (brightness, wanted) = std::sync::mpsc::channel::<u32>();
    let (player, commands) = std::sync::mpsc::channel::<media::Cmd>();
    let (keeper, files) = std::sync::mpsc::channel::<shelf::Cmd>();
    let (updater, updates) = std::sync::mpsc::channel::<update::Cmd>();
    let (starter, starts) = std::sync::mpsc::channel::<start::Cmd>();
    let (hider, hides) = std::sync::mpsc::channel::<taskbar::Cmd>();
    let (docker, docks) = std::sync::mpsc::channel::<dock::Cmd>();
    let mut queues = Some((wanted, commands, files, updates, starts, hides, docks));
    let mut dock: Option<Dock> = None;
    let main_proxy = proxy.clone();
    let mut meter = false; // интерфейс показывает полоски музыки
    let mut fullscreen = false;
    let mut covered = false;
    let mut started = false;

    event_loop.run(move |event, target, flow| {
        // контекст WebView живёт до конца программы и общий для островка и панели
        let context = &mut context;
        if !matches!(event, Event::NewEvents(StartCause::Poll)) {
            *flow = ControlFlow::Wait;
        }
        let to_ui = |v: Value| {
            let _ = webview.evaluate_script(&format!("fromNative({v})"));
        };
        // без островка панель задач должна быть на месте
        if let Event::LoopDestroyed = event {
            dock = None;
            taskbar::restore();
            return;
        }
        // установщик просит закрыться перед обновлением или удалением
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *flow = ControlFlow::Exit;
            return;
        }
        let Event::UserEvent(msg) = event else { return };
        match msg {
            // островок спрятан под игрой: предупреждение о заряде никто не увидит, через минуту придёт новое
            Msg::ToUi(v) if fullscreen && v["t"] == "mouse" => {}
            Msg::ToUi(v) => to_ui(v),
            Msg::Hover(on) => {
                let _ = window.set_ignore_cursor_events(!on);
                to_ui(json!({"t": "hover", "on": on}));
            }
            Msg::Near { catch, hint } => to_ui(json!({"t": "near", "on": hint, "catch": catch})),
            Msg::Fullscreen { here: on, main } => {
                fullscreen = on;
                covered = main;
                window.set_visible(!on);
                if let Some(d) = &dock {
                    d.window.set_visible(!main);
                }
                sys::METER.store(meter && !on, Ordering::Relaxed);
            }
            Msg::Reposition => {
                place(&window);
                *hit.lock().unwrap() = hit_area(&window, size);
                if let Some(d) = &mut dock {
                    d.place();
                }
            }
            Msg::ToDock(v) => {
                if let Some(d) = &dock {
                    let _ = d.webview.evaluate_script(&format!("fromNative({v})"));
                }
            }
            Msg::DockHover(on, x) => {
                if let Some(d) = &dock {
                    let _ = d.window.set_ignore_cursor_events(!on);
                    let left = d.window.outer_position().unwrap_or_default().x;
                    let x = (x - left) as f64 / d.window.scale_factor();
                    let _ = d.webview.evaluate_script(&format!("fromNative({})", json!({"t": "hover", "on": on, "x": x})));
                }
            }
            Msg::DockReady => {
                let _ = docker.send(dock::Cmd::Ready);
            }
            Msg::Ipc(v) => match v["t"].as_str().unwrap_or("") {
                "ready" => {
                    to_ui(json!({"t": "autostart", "on": sys::autostart()}));
                    to_ui(json!({"t": "version", "v": update::VERSION}));
                    if !fullscreen {
                        window.set_visible(true);
                    }
                    if !started {
                        started = true;
                        let area = hit.clone();
                        spawn(&proxy, move |p| sys::watch_cursor(p, area));
                        spawn(&proxy, sys::watch_system);
                        spawn(&proxy, sys::watch_volume);
                        spawn(&proxy, audio::watch);
                        spawn(&proxy, mouse::watch);
                        spawn(&proxy, sensors::watch);
                        spawn(&proxy, sys::watch_meter);
                        spawn(&proxy, start::watch_hotkey);
                        spawn(&proxy, dock::watch_cursor);
                        if let Some((wanted, commands, files, updates, starts, hides, docks)) = queues.take() {
                            spawn(&proxy, move |p| dock::watch(p, docks));
                            spawn(&proxy, move |p| taskbar::watch(p, hides));
                            spawn(&proxy, move |p| start::watch(p, starts));
                            spawn(&proxy, move |p| update::watch(p, updates));
                            spawn(&proxy, move |p| shelf::watch(p, files));
                            spawn(&proxy, move |p| bright::watch(p, wanted));
                            spawn(&proxy, move |p| media::watch(p, commands));
                        }
                        spawn(&proxy, sys::watch_notifications);
                        spawn(&proxy, shelf::watch_drops);
                    }
                }
                "rect" => {
                    OPEN.store(v["open"] == true, Ordering::Relaxed);
                    size = (v["w"].as_f64().unwrap_or(124.0), v["h"].as_f64().unwrap_or(34.0), v["right"].as_f64().unwrap_or(0.0));
                    *hit.lock().unwrap() = hit_area(&window, size);
                }
                "move" => {
                    SHIFT.store(v["x"].as_f64().unwrap_or(0.0) as i32, Ordering::Relaxed);
                    *SCREEN.lock().unwrap() = v["screen"].as_str().unwrap_or_default().into();
                    place(&window);
                    *hit.lock().unwrap() = hit_area(&window, size);
                }
                "drag" => {
                    drag(&window, v["grab"].as_f64().unwrap_or(0.0));
                    *hit.lock().unwrap() = hit_area(&window, size);
                    if v["end"] == true {
                        to_ui(json!({"t": "place", "x": SHIFT.load(Ordering::Relaxed), "screen": *SCREEN.lock().unwrap()}));
                    }
                }
                "volume" => sys::set_volume(v["v"].as_f64().unwrap_or(0.0) as f32 / 100.0),
                "bright" => {
                    let _ = brightness.send(v["v"].as_u64().unwrap_or(50).min(100) as u32);
                }
                "media" => {
                    let _ = player.send(match v["do"].as_str().unwrap_or("") {
                        "next" => media::Cmd::Next,
                        "prev" => media::Cmd::Prev,
                        "seek" => media::Cmd::Seek(v["to"].as_f64().unwrap_or(0.0)),
                        _ => media::Cmd::Toggle,
                    });
                }
                "shelf" => match v["do"].as_str().unwrap_or("") {
                    "open" => shelf::paths(&v).iter().for_each(|p| sys::open(p)),
                    "check" => {
                        let _ = keeper.send(shelf::Cmd::Check(shelf::paths(&v)));
                    }
                    "drag" => {
                        // пока тянут, окно не должно заслонять то, что под ним
                        let _ = window.set_ignore_cursor_events(true);
                        let ok = shelf::drag(&shelf::paths(&v));
                        // курсор снаружи: watch_cursor сразу вернёт прозрачность и закроет островок
                        let _ = window.set_ignore_cursor_events(false);
                        to_ui(json!({"t": "dragged", "ok": ok}));
                    }
                    _ => {
                        let _ = keeper.send(shelf::Cmd::Info(shelf::paths(&v)));
                    }
                },
                "meter" => {
                    meter = v["on"].as_bool().unwrap_or(false);
                    sys::METER.store(meter && !fullscreen, Ordering::Relaxed);
                }
                "sense" => sensors::WANTED.store(v["on"].as_bool().unwrap_or(false), Ordering::Relaxed),
                "mute" => sys::set_mute(v["on"].as_bool().unwrap_or(false)),
                "autostart" => {
                    sys::set_autostart(v["on"].as_bool().unwrap_or(false));
                    to_ui(json!({"t": "autostart", "on": sys::autostart()}));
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
                        if dock.take().is_some() {
                            let _ = docker.send(dock::Cmd::Off);
                        }
                    } else if dock.is_none() {
                        dock = Dock::new(target, context, &main_proxy);
                        if dock.is_none() {
                            // без своей панели человек не должен остаться совсем без панели
                            let _ = hider.send(taskbar::Cmd::Hide(false));
                            to_ui(json!({"t": "nodock"}));
                        }
                    }
                }
                "dock" => {
                    let h = || v["h"].as_i64().unwrap_or(0) as isize;
                    let _ = docker.send(match v["do"].as_str().unwrap_or("") {
                        "ready" => {
                            if let Some(d) = dock.as_ref().filter(|_| !covered) {
                                d.window.set_visible(true);
                            }
                            dock::ON.store(true, Ordering::Relaxed);
                            dock::Cmd::Ready
                        }
                        "rect" => {
                            if let Some(d) = &mut dock {
                                let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
                                d.rect = (n("x"), n("y"), n("w"));
                                d.area();
                            }
                            return;
                        }
                        "icons" => dock::Cmd::Icons(v["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect()),
                        "show" => dock::Cmd::Show(h()),
                        "min" => dock::Cmd::Min(h()),
                        "close" => dock::Cmd::Close(h()),
                        "lang" => dock::Cmd::Lang,
                        "launch" => {
                            let _ = starter.send(start::Cmd::Launch(v["id"].as_str().unwrap_or("").to_string()));
                            return;
                        }
                        "start" => return to_ui(json!({"t": "hotkey"})),
                        "quick" => dock::Cmd::Quick,
                        "tray" => {
                            let _ = hider.send(taskbar::Cmd::Peek);
                            return;
                        }
                        _ => return,
                    });
                }
                "start" => {
                    let id = || v["id"].as_str().unwrap_or("").to_string();
                    let _ = starter.send(match v["do"].as_str().unwrap_or("") {
                        "launch" => start::Cmd::Launch(id()),
                        "window" => start::Cmd::Window(v["h"].as_i64().unwrap_or(0) as isize),
                        "power" => start::Cmd::Power(id()),
                        _ => start::Cmd::Open,
                    });
                }
                // клавиатура нужна островку только в «Пуске», в остальное время он её не забирает
                "focus" => {
                    if v["on"].as_bool().unwrap_or(false) {
                        start::remember();
                        window.set_focusable(true);
                        window.set_focus();
                        let _ = webview.focus();
                    } else {
                        start::closed(v["keep"].as_bool().unwrap_or(false));
                        window.set_focusable(false);
                    }
                }
                "update" if v["do"] == "auto" => update::AUTO.store(v["on"].as_bool().unwrap_or(false), Ordering::Relaxed),
                "update" => {
                    let _ = updater.send(if v["do"] == "install" { update::Cmd::Install } else { update::Cmd::Check });
                }
                "privacy" => sys::open("ms-settings:privacy-notifications"),
                "quit" => {
                    window.set_visible(false);
                    std::thread::sleep(Duration::from_millis(50));
                    *flow = ControlFlow::Exit;
                }
                _ => {}
            },
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}
