//! Обновления из выпусков на GitHub. В каждом выпуске лежит `update.json`: { version, sha256, notes }.
//! Сами ничего не ставим: сообщаем интерфейсу, а установщик скачиваем и запускаем по кнопке.
use crate::{sys, Msg};
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::{Result, HSTRING};
use windows::Foundation::Uri;
use windows::Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::{DataReader, IBuffer};
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior};
use windows::Web::Http::HttpClient;

const RELEASES: &str = "https://github.com/Krekish-hub/ostrovok/releases";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub enum Cmd {
    Check,
    Install,
}

struct Found {
    version: String,
    sha256: String,
    notes: String,
}

fn fetch(url: &str) -> Result<IBuffer> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::MostRecent)?;
    filter.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let answer = HttpClient::Create(&filter)?.GetAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?;
    answer.EnsureSuccessStatusCode()?.Content()?.ReadAsBufferAsync()?.join()
}

fn bytes(b: &IBuffer) -> Result<Vec<u8>> {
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
    let raw = fetch(&format!("{RELEASES}/latest/download/update.json")).and_then(|b| bytes(&b)).map_err(|_| ())?;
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
    let file = fetch(&format!("{RELEASES}/download/v{}/{name}", f.version)).ok()?;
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
    Some(())
}

pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    let say = |v: Value| p.send_event(Msg::ToUi(v)).is_ok();
    // установщик прошлого обновления больше не нужен
    let _ = std::fs::remove_dir_all(sys::data_dir().join("update"));
    let mut found: Option<Found> = None;
    let mut wait = Duration::from_secs(20);
    loop {
        let cmd = match commands.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        wait = Duration::from_secs(6 * 3600);
        if let (Some(Cmd::Install), Some(f)) = (&cmd, &found) {
            if install(f).is_some() {
                let _ = p.send_event(Msg::Ipc(json!({"t": "quit"})));
                return;
            }
            say(json!({"t": "update", "state": "failed"}));
            continue;
        }
        let asked = cmd.is_some();
        let v = match look() {
            Ok(Some(f)) => {
                let v = json!({"t": "update", "state": "found", "v": f.version, "notes": f.notes, "asked": asked});
                found = Some(f);
                v
            }
            Ok(None) => json!({"t": "update", "state": "none"}),
            Err(()) => {
                wait = Duration::from_secs(1800); // нет связи: попробуем раньше
                json!({"t": "update", "state": "offline"})
            }
        };
        // в игре на весь экран островок спрятан, сообщим после неё
        while !asked && sys::fullscreen() {
            std::thread::sleep(Duration::from_secs(10));
        }
        if !say(v) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn versions() {
        assert!(parse("1.10.0") > parse("1.9.9"));
        assert_eq!(parse("1.1.0"), Some([1, 1, 0]));
        for bad in ["", "1.1", "1.1.0.1", "1.1.x", "../1.1.0", "1.1.0-beta"] {
            assert_eq!(parse(bad), None);
        }
    }
}
