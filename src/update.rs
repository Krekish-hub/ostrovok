//! Обновления из выпусков на GitHub. В каждом выпуске лежит `update.json`: { version, sha256, notes }.
//! Ставим сами: сразу после включения компьютера и выхода из сна, позже когда за ним никого нет. Или по кнопке. Автоматику можно выключить в настройках.
use crate::{sys, Msg};
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::{Result, HSTRING};
use windows::Foundation::Uri;
use windows::Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::{DataReader, IBuffer};
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior};
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

const RELEASES: &str = "https://github.com/Krekish-hub/ostrovok/releases";

/// Откуда берём выпуски. Проверка подставляет свой адрес.
fn releases() -> String {
    std::env::var("OSTROVOK_RELEASES").ok().filter(|_| cfg!(debug_assertions)).unwrap_or(RELEASES.into())
}
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub enum Cmd {
    Check,
    Install,
}

/// Обновляться самому. Включает интерфейс: выбор человека хранится у него.
pub static AUTO: AtomicBool = AtomicBool::new(false);

/// Сколько после включения компьютера, выхода из сна и запуска островка обновление ставится сразу.
const FRESH: Duration = Duration::from_secs(300);

/// Можно ли поставить обновление сейчас. `idle`: сколько не было ввода по мнению Windows, `still`: сколько стоит курсор.
/// Одного `idle` мало: некоторые мыши и клавиатуры шлют пустой сигнал каждую секунду, и для Windows человек никогда не уходит.
fn may(fresh: bool, idle: Duration, still: Duration) -> bool {
    fresh || idle > Duration::from_secs(180) || still > Duration::from_secs(900)
}

/// На весь экран что-то открыто, или пришлось бы закрыть окно проводника либо диспетчера.
fn busy() -> bool {
    sys::fullscreen() || crate::view::here() || crate::manage::here()
}

fn idle() -> Duration {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    let ok = unsafe { GetLastInputInfo(&mut i) }.as_bool();
    Duration::from_millis(if ok { unsafe { GetTickCount() }.wrapping_sub(i.dwTime) as u64 } else { 0 })
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Сколько всего компьютер спал с тех пор, как его включили, миллисекунды.
fn slept() -> u64 {
    unsafe { GetTickCount64() }.saturating_sub(crate::log::awake())
}

fn tried() -> std::path::PathBuf {
    sys::data_dir().join("update-tried")
}

/// Эту версию уже ставили за последние сутки, а она не встала. По кругу не пробуем, лучше спросим человека.
fn stuck(version: &str) -> bool {
    let age = std::fs::metadata(tried()).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    age.is_some_and(|a| a < Duration::from_secs(24 * 3600)) && std::fs::read_to_string(tried()).is_ok_and(|v| v == version)
}

struct Found {
    version: String,
    sha256: String,
    notes: String,
}

fn fetch(url: &str) -> Result<IBuffer> {
    get(url, true)
}

/// `pack`: согласны на сжатый ответ. Open-Meteo сжимает так, что Windows не может распаковать (0x80072F8F).
pub fn get(url: &str, pack: bool) -> Result<IBuffer> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAutomaticDecompression(pack)?;
    filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::MostRecent)?;
    filter.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let answer = HttpClient::Create(&filter)?.GetAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?;
    answer.EnsureSuccessStatusCode()?.Content()?.ReadAsBufferAsync()?.join()
}

pub fn bytes(b: &IBuffer) -> Result<Vec<u8>> {
    let mut v = vec![0; b.Length()? as usize];
    DataReader::FromBuffer(b)?.ReadBytes(&mut v)?;
    Ok(v)
}

/// «1.2.3» в числа. Всё остальное не принимаем: версия попадает в адрес и в имя файла.
fn parse(v: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = v.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}

/// `Ok(None)`: стоит последняя версия.
fn look() -> std::result::Result<Option<Found>, ()> {
    let raw = fetch(&format!("{}/latest/download/update.json", releases())).and_then(|b| bytes(&b)).map_err(|_| ())?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| ())?;
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let there = parse(&text("version")).ok_or(())?;
    if Some(there) <= parse(VERSION) {
        return Ok(None);
    }
    let [a, b, c] = there;
    Ok(Some(Found { version: format!("{a}.{b}.{c}"), sha256: text("sha256").to_lowercase(), notes: text("notes") }))
}

/// Скачивает установщик, сверяет его и запускает. Дальше островок закрывается, а установщик откроет новый.
fn install(f: &Found) -> Option<()> {
    let name = format!("ostrovok-setup-{}.exe", f.version);
    let file = fetch(&format!("{}/download/v{}/{name}", releases(), f.version)).ok()?;
    let hash = HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha256().ok()?).ok()?.HashData(&file).ok()?;
    if CryptographicBuffer::EncodeToHexString(&hash).ok()?.to_string().to_lowercase() != f.sha256 {
        return None;
    }
    let dir = sys::data_dir().join("update");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(name);
    std::fs::write(&path, bytes(&file).ok()?).ok()?;
    const DETACHED_PROCESS: u32 = 8;
    Command::new(path).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE"]).creation_flags(DETACHED_PROCESS).spawn().ok()?;
    crate::log::note(format!("обновляемся до {}", f.version));
    Some(())
}

pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    let say = |v: Value| p.send_event(Msg::ToUi(v)).is_ok();
    // установщик прошлого обновления больше не нужен
    let _ = std::fs::remove_dir_all(sys::data_dir().join("update"));
    const EVERY: Duration = Duration::from_secs(6 * 3600);
    const AGAIN: Duration = Duration::from_secs(1800);
    let secs = Duration::from_secs;
    let start = Instant::now();
    let (mut found, mut next, mut retry, mut fresh): (Option<Found>, _, _, _) = (None, start + secs(5), start, start + FRESH);
    let (mut nap, mut at, mut moved) = (slept(), cursor(), start);
    let mut told = String::new();
    loop {
        let wait = next.saturating_duration_since(Instant::now()).min(secs(if found.is_some() { 20 } else { 60 }));
        let cmd = match commands.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let now = Instant::now();
        // проснулись: всё равно что включили заново
        let total = slept();
        if total > nap + 60_000 {
            (next, retry, fresh) = (now + secs(5), now, now + FRESH);
        }
        nap = total;
        if cursor() != at {
            (at, moved) = (cursor(), now);
        }

        if let (Some(Cmd::Install), Some(f)) = (&cmd, &found) {
            // установщик не дождётся проводника и уйдёт ни с чем, а островок уже закроется
            if crate::files::copying() {
                say(json!({"t": "update", "state": "busy"}));
            } else if install(f).is_some() {
                let _ = p.send_event(Msg::Ipc(json!({"t": "quit"})));
                return;
            } else {
                say(json!({"t": "update", "state": "failed"}));
            }
            continue;
        }

        let asked = cmd.is_some();
        if asked || now >= next {
            next = now + EVERY;
            let v = match look() {
                Ok(Some(f)) => {
                    let own = AUTO.load(Ordering::Relaxed) && !stuck(&f.version);
                    let v = json!({"t": "update", "state": "found", "v": f.version, "notes": f.notes, "asked": asked, "own": own});
                    found = Some(f);
                    v
                }
                Ok(None) => {
                    found = None;
                    json!({"t": "update", "state": "none"})
                }
                Err(()) => {
                    // после включения сеть появляется не сразу
                    next = now + if now < fresh { secs(10) } else { AGAIN };
                    json!({"t": "update", "state": "offline"})
                }
            };
            // в игре на весь экран островок спрятан, сообщим после неё
            while !asked && sys::fullscreen() {
                std::thread::sleep(secs(10));
            }
            if (asked || v["state"] != "offline") && !say(v) {
                return;
            }
        }

        // сам: сразу после включения или когда за компьютером никого нет
        let own = AUTO.load(Ordering::Relaxed) && now >= retry && found.as_ref().is_some_and(|f| !stuck(&f.version));
        if !own || asked || !may(now < fresh, idle(), now - moved) || busy() {
            // в журнале видно, почему новая версия найдена, а не стоит
            if let Some(f) = found.as_ref().filter(|f| told != f.version && !asked) {
                let why = if !AUTO.load(Ordering::Relaxed) {
                    "сама не ставится, так выбрано"
                } else if stuck(&f.version) {
                    "сегодня уже не встала"
                } else if busy() {
                    "мешает окно на весь экран, проводник или диспетчер"
                } else {
                    "за компьютером работают"
                };
                crate::log::note(format!("версия {} ждёт: {why}", f.version));
                told = f.version.clone();
            }
            continue;
        }
        // пока ждали, могла выйти ещё более новая
        if now >= fresh {
            match look() {
                Ok(f) => found = f,
                Err(()) => {
                    retry = now + AGAIN;
                    continue;
                }
            }
        }
        let Some(f) = &found else { continue };
        if now < fresh {
            say(json!({"t": "update", "state": "self"}));
        }
        let _ = std::fs::write(tried(), &f.version);
        if install(f).is_some() {
            let _ = p.send_event(Msg::Ipc(json!({"t": "quit"})));
            return;
        }
        let _ = std::fs::remove_file(tried()); // не скачалось: попробуем позже
        retry = now + AGAIN;
        if now < fresh {
            say(json!({"t": "update", "state": "failed"}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments() {
        let s = Duration::from_secs;
        assert!(may(true, s(0), s(0))); // только что включили
        assert!(!may(false, s(100), s(500)));
        assert!(may(false, s(181), s(181)));
        assert!(may(false, s(1), s(901))); // устройство шлёт пустые сигналы, а курсор давно стоит
    }

    #[test]
    fn versions() {
        assert!(parse("1.10.0") > parse("1.9.9"));
        assert_eq!(parse("1.1.0"), Some([1, 1, 0]));
        for bad in ["", "1.1", "1.1.0.1", "1.1.x", "../1.1.0", "1.1.0-beta"] {
            assert_eq!(parse(bad), None);
        }
    }
}
