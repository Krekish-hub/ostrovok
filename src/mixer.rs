//! Громкость отдельных программ, как в микшере Windows. Работает, только пока открыта страница «Громкость»:
//! раз в секунду спрашиваем, кто звучит, а уровни чаще. Сами программы и игры не трогаем, громкость их сеансов
//! меняет Windows. Кто звучал, никуда не записываем.
use crate::events::{app_name, mic::servant};
use crate::{isle, start, tasks, view};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Звуки самой Windows: у них нет своей программы.
const SYSTEM: &str = "windows";
/// Как часто смотрим уровни и сами сеансы.
const BEAT: Duration = Duration::from_millis(50);
const LOOK: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq)]
enum Cmd {
    Set(String, f32),
    Mute(String, bool),
}

static LINE: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);

/// Просьба островка: страницу открыли или закрыли, сдвинули ползунок, выключили звук.
pub fn asked(v: &Value) {
    let mut line = LINE.lock().unwrap();
    let id = || v["id"].as_str().unwrap_or_default().to_string();
    match v["do"].as_str().unwrap_or("") {
        "look" if v["on"] == true => {
            // прежний поток, если он ещё жив, увидит, что его больше не слушают, и уйдёт
            let (tx, rx) = channel();
            *line = Some(tx);
            let _ = std::thread::Builder::new().name("mixer".into()).spawn(move || drop(run(rx)));
        }
        "look" => *line = None,
        "set" => {
            if let (Some(l), Some(n)) = (&*line, v["v"].as_f64()) {
                let _ = l.send(Cmd::Set(id(), (n as f32 / 100.0).clamp(0.0, 1.0)));
            }
        }
        "mute" => {
            if let Some(l) = &*line {
                let _ = l.send(Cmd::Mute(id(), v["on"] == true));
            }
        }
        _ => {}
    }
}

/// Один звуковой сеанс. У браузера их бывает десяток, и все они одна программа.
struct Voice {
    id: String,
    exe: String,
    /// Звучит прямо сейчас, а не только может.
    on: bool,
    v: f32,
    mute: bool,
    level: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
}

#[derive(Clone, Debug, PartialEq)]
struct App {
    id: String,
    exe: String,
    on: bool,
    v: f32,
    mute: bool,
}

/// Сеансы складываются в программы. Громкость берём у того, что звучит, без звука программа, когда молчат все.
/// `order`: кто за кем стоял, чтобы строки не прыгали под курсором. Новые встают в конец, звучащие вперёд.
fn gather(all: impl Iterator<Item = App>, order: &mut Vec<String>) -> Vec<App> {
    let mut out: Vec<App> = Vec::new();
    for s in all {
        match out.iter_mut().find(|a| a.id == s.id) {
            Some(a) => {
                a.v = if a.on == s.on { a.v.max(s.v) } else if s.on { s.v } else { a.v };
                a.on |= s.on;
                a.mute &= s.mute;
            }
            None => out.push(s),
        }
    }
    let mut new: Vec<&App> = out.iter().filter(|a| !order.contains(&a.id)).collect();
    new.sort_by_key(|a| (!a.on, a.id == SYSTEM, a.id.clone()));
    let new: Vec<String> = new.into_iter().map(|a| a.id.clone()).collect();
    order.extend(new);
    out.sort_by_key(|a| order.iter().position(|o| *o == a.id));
    out
}

fn voices(all: &IMMDeviceEnumerator, own: &str) -> Result<Vec<Voice>> {
    let mut out = Vec::new();
    unsafe {
        let list = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for d in (0..list.GetCount()?).filter_map(|n| list.Item(n).ok()) {
            // список сеансов собран на миг, когда его попросили: каждый раз берём новый
            let Ok(list) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|m| m.GetSessionEnumerator()) else { continue };
            for n in 0..list.GetCount().unwrap_or(0) {
                let one = || -> Option<Voice> {
                    let s: IAudioSessionControl2 = list.GetSession(n).ok()?.cast().ok()?;
                    let state = s.GetState().ok()?;
                    if state == AudioSessionStateExpired {
                        return None;
                    }
                    let (id, exe) = if s.IsSystemSoundsSession() == S_OK {
                        (SYSTEM.to_string(), String::new())
                    } else {
                        let exe = tasks::path(s.GetProcessId().ok().filter(|p| *p != 0)?)?;
                        (exe.to_lowercase(), exe)
                    };
                    if id == own || !exe.is_empty() && servant(&exe) {
                        return None;
                    }
                    let level: ISimpleAudioVolume = s.cast().ok()?;
                    Some(Voice { id, exe, on: state == AudioSessionStateActive, v: level.GetMasterVolume().ok()?, mute: level.GetMute().ok()?.as_bool(), level, meter: s.cast().ok() })
                };
                out.extend(one());
            }
        }
    }
    Ok(out)
}

fn told(a: &App) -> Value {
    let name = if a.id == SYSTEM { t!("Звуки Windows", "Windows sounds").into() } else { app_name(&a.exe) };
    json!({"id": a.id, "name": name, "v": (a.v * 100.0).round(), "mute": a.mute, "on": a.on})
}

/// Значок программы. Оболочке нужен свой поток, а картинка приходит, когда готова.
fn icon(id: &str, exe: &str) {
    let (id, exe) = (format!("loud:{id}"), exe.to_string());
    let _ = std::thread::Builder::new().name("mixer icon".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if let Some(pic) = start::by_path(&exe).and_then(|i| start::pixels(&i, &[96]).pop()) {
            isle::pics(vec![(id, pic)]);
        }
    });
}

fn run(asks: Receiver<Cmd>) -> Result<()> {
    let own = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    let all: IMMDeviceEnumerator = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?
    };
    let (mut order, mut drawn, mut said, mut quiet) = (Vec::new(), HashSet::new(), None, Vec::new());
    let mut list = Vec::new();
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            next = Instant::now() + LOOK;
            list = voices(&all, &own).unwrap_or_default();
            let apps = gather(list.iter().map(|v| App { id: v.id.clone(), exe: v.exe.clone(), on: v.on, v: v.v, mute: v.mute }), &mut order);
            for a in apps.iter().filter(|a| !a.exe.is_empty()) {
                if drawn.insert(a.id.clone()) {
                    icon(&a.id, &a.exe);
                }
            }
            if said.as_ref() != Some(&apps) {
                isle::tell(json!({"t": "mixer", "list": apps.iter().map(told).collect::<Vec<_>>()}));
                said = Some(apps);
            }
        }
        // уровни по тем же строкам; всё молчит: молчим и мы
        let apps = said.iter().flatten();
        let peak = |a: &App| list.iter().filter(|v| v.id == a.id && v.on).filter_map(|v| unsafe { v.meter.as_ref()?.GetPeakValue() }.ok()).fold(0.0, f32::max);
        let now: Vec<u32> = apps.map(|a| (peak(a) * 100.0).round() as u32).collect();
        if now != quiet {
            isle::tell(json!({"t": "mixer", "lvl": now}));
            quiet = now;
        }
        let cmd = match asks.recv_timeout(BEAT) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // ползунок ведут быстро: важно только последнее место
        for c in latest(std::iter::once(cmd).chain(asks.try_iter())) {
            // проверка за краем экрана настоящую громкость не трогает
            if view::window::quiet() {
                continue;
            }
            let (Cmd::Set(id, _) | Cmd::Mute(id, _)) = &c;
            for v in list.iter().filter(|v| v.id == *id) {
                let _ = match c {
                    Cmd::Set(_, n) => unsafe { v.level.SetMasterVolume(n, std::ptr::null()).and(v.level.SetMute(false, std::ptr::null())) },
                    Cmd::Mute(_, on) => unsafe { v.level.SetMute(on, std::ptr::null()) },
                };
            }
        }
        // ответ Windows придёт в следующий обход, а до него ползунок держит сам островок
        next = next.max(Instant::now() + Duration::from_millis(300));
    }
}

/// Из просьб про одну и ту же программу остаётся последняя.
fn latest(all: impl Iterator<Item = Cmd>) -> Vec<Cmd> {
    let mut out: Vec<Cmd> = Vec::new();
    for c in all {
        let (Cmd::Set(id, _) | Cmd::Mute(id, _)) = &c;
        out.retain(|(Cmd::Set(o, _) | Cmd::Mute(o, _))| o != id);
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, on: bool, v: f32, mute: bool) -> App {
        App { id: id.into(), exe: id.into(), on, v, mute }
    }

    #[test]
    fn gathering() {
        let mut order = Vec::new();
        let all = [app(SYSTEM, true, 1.0, false), app("discord", false, 0.3, true), app("browser", false, 0.9, true), app("browser", true, 0.4, false), app("browser", true, 0.5, false), app("game", true, 0.7, true)];
        let out = gather(all.into_iter(), &mut order);
        // звучащие впереди, Windows после программ, молчащие в конце
        assert_eq!(out, [app("browser", true, 0.5, false), app("game", true, 0.7, true), app(SYSTEM, true, 1.0, false), app("discord", false, 0.3, true)]);
        // замолчал, а другой появился: строки стоят, где стояли
        let out = gather([app("aimp", true, 1.0, false), app("game", true, 0.7, false), app("browser", false, 0.5, false)].into_iter(), &mut order);
        assert_eq!(out.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["browser", "game", "aimp"]);
    }

    #[test]
    fn last_word() {
        let all = [Cmd::Set("a".into(), 0.1), Cmd::Mute("b".into(), true), Cmd::Set("a".into(), 0.2), Cmd::Set("a".into(), 0.3)];
        assert_eq!(latest(all.into_iter()), [Cmd::Mute("b".into(), true), Cmd::Set("a".into(), 0.3)]);
    }

    /// Кто звучит на этом компьютере, ничего не меняя: `cargo test -- --ignored speaking`.
    #[test]
    #[ignore]
    fn speaking() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let all: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.unwrap();
        for v in voices(&all, "").unwrap() {
            println!("{} {:.0}{}", if v.on { "звучит" } else { "молчит" }, v.v * 100.0, if v.mute { ", без звука" } else { "" });
        }
    }
}
