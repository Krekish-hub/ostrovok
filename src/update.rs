//! Обновления из выпусков на GitHub. В каждом выпуске лежит `update-v1.json`: { version, sha256, notes, sign }.
//! `sign`: подпись автора, без неё чужой установщик не поставится, даже если его подложат прямо в выпуск. См. `KEYS`.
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
use windows::Win32::Foundation::{ERROR_TIMEOUT, POINT};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

const RELEASES: &str = "https://github.com/Krekish-hub/ostrovok/releases";

/// Откуда берём выпуски. Отладочная сборка на GitHub не ходит никогда: установщик закрыл бы настоящий островок
/// и открыл его с проверочными настройками. Проверка подставляет свой адрес.
fn releases() -> String {
    match cfg!(debug_assertions) {
        true => std::env::var("OSTROVOK_RELEASES").unwrap_or("http://127.0.0.1:9".into()),
        false => RELEASES.into(),
    }
}
/// Открытые ключи автора (P-256, X и Y подряд, 128 знаков): подойдёт подпись любым из них. Второй нужен для смены ключа.
/// Делает ключ и подписывает выпуск `installer/sign.ps1`, сам закрытый ключ с компьютера автора не уходит.
/// Пустой список отключает установку обновлений до добавления доверенного ключа.
const KEYS: &[&str] = &["38787c4932aa989b7e753dce51cd0f70c515e8479941f363628aab478b548b1eddf729cc8b7776fb04d809f484f0246915f5da3cd7c1a5c8af7d387be519a62d"];

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, PartialEq)]
pub enum Request {
    Auto(bool),
    Run(Cmd),
}

impl Request {
    pub fn parse(v: &Value) -> Option<Self> {
        match v["do"].as_str()? {
            "auto" => Some(Self::Auto(v["on"].as_bool()?)),
            "check" => Some(Self::Run(Cmd::Check)),
            "install" => Some(Self::Run(Cmd::Install)),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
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

#[derive(Debug)]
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

/// Ответ чужой службы: код, просьба подождать столько секунд и само содержимое.
pub struct Reply {
    pub code: i32,
    pub wait: Option<u64>,
    pub body: Vec<u8>,
}

/// Спросить и не ждать ответа дольше `long`. `who`: как представляемся, `most`: больше этого не берём.
pub fn reply(url: &str, who: &str, long: Duration, most: u32) -> Result<Reply> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::MostRecent)?;
    filter.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let client = HttpClient::Create(&filter)?;
    client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from(who))?;
    let (ask, since) = (client.GetAsync(&Uri::CreateUri(&HSTRING::from(url))?)?, Instant::now());
    // 0: ещё не ответили
    while ask.Status()?.0 == 0 {
        if since.elapsed() > long {
            let _ = ask.Cancel();
            return Err(ERROR_TIMEOUT.to_hresult().into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let answer = ask.GetResults()?;
    let wait = answer.Headers()?.RetryAfter().and_then(|w| w.Delta()).and_then(|d| d.Value()).ok().map(|d| (d.Duration / 10_000_000).max(0) as u64);
    let b = answer.Content()?.ReadAsBufferAsync()?.join()?;
    Ok(Reply { code: answer.StatusCode()?.0, wait, body: if b.Length()? > most { Vec::new() } else { bytes(&b)? } })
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

/// Почему об обновлении ничего не узнали.
#[derive(Debug, PartialEq)]
enum Miss {
    Offline,
    /// Подпись не сошлась: такое обновление не предлагаем и не ставим.
    Forged,
}

fn unhex(t: &str) -> Option<Vec<u8>> {
    (t.len() % 2 == 0 && t.is_ascii()).then(|| (0..t.len() / 2).map(|n| u8::from_str_radix(&t[n * 2..n * 2 + 2], 16).ok()).collect()).flatten()
}

/// Подпись `sign` под текстом сделана этим ключом. ECDSA P-256 с SHA-256, считает Windows.
fn signed(key: &str, text: &str, sign: &str) -> Option<()> {
    let (key, sign) = (unhex(key).filter(|k| k.len() == 64)?, unhex(sign).filter(|s| s.len() == 64)?);
    let blob = [&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()[..], &32u32.to_le_bytes(), &key].concat();
    let mut sum = [0u8; 32];
    let mut k = BCRYPT_KEY_HANDLE::default();
    unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, text.as_bytes(), &mut sum).ok().ok()?;
        BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut k, &blob, 0).ok().ok()?;
        let good = BCryptVerifySignature(k, None, &sum, &sign, BCRYPT_FLAGS(0));
        let _ = BCryptDestroyKey(k);
        good.ok().ok()
    }
}

/// Что в `update-v1.json`. `Ok(None)`: стоит последняя версия.
fn read(raw: &[u8], keys: &[&str]) -> std::result::Result<Option<Found>, Miss> {
    let v: Value = serde_json::from_slice(raw).map_err(|_| Miss::Offline)?;
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let there = parse(&text("version")).ok_or(Miss::Offline)?;
    if Some(there) <= parse(VERSION) {
        return Ok(None);
    }
    let [a, b, c] = there;
    let f = Found { version: format!("{a}.{b}.{c}"), sha256: text("sha256").to_lowercase(), notes: text("notes") };
    // подписано всё, чему мы верим: подменить нельзя ни версию, ни файл, ни слова о нём
    let all = format!("ostrovok\n{}\n{}\n{}", f.version, f.sha256, f.notes);
    if !keys.iter().any(|k| signed(k, &all, &text("sign")).is_some()) {
        crate::log::note(format!("версия {} без настоящей подписи, не ставим", f.version));
        return Err(Miss::Forged);
    }
    Ok(Some(f))
}

/// `Ok(None)`: стоит последняя версия.
fn look() -> std::result::Result<Option<Found>, Miss> {
    let raw = fetch(&format!("{}/latest/download/update-v1.json", releases())).and_then(|b| bytes(&b)).map_err(|_| Miss::Offline)?;
    read(&raw, KEYS)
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
                // дело не в сети: спрашивать чаще незачем
                Err(Miss::Forged) => {
                    found = None;
                    json!({"t": "update", "state": if asked { "forged" } else { "none" }})
                }
                Err(Miss::Offline) => {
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
                Err(_) => {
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
    fn commands() {
        assert_eq!(Request::parse(&json!({"do":"auto","on":"yes"})), None);
        assert_eq!(Request::parse(&json!({"do":"other"})), None);
        assert_eq!(Request::parse(&json!({"do":"install"})), Some(Request::Run(Cmd::Install)));
        assert_eq!(Request::parse(&json!({"do":"auto","on":false})), Some(Request::Auto(false)));
    }

    #[test]
    fn moments() {
        let s = Duration::from_secs;
        assert!(may(true, s(0), s(0))); // только что включили
        assert!(!may(false, s(100), s(500)));
        assert!(may(false, s(181), s(181)));
        assert!(may(false, s(1), s(901))); // устройство шлёт пустые сигналы, а курсор давно стоит
    }

    /// Ключ сделан только для проверки, закрытая половина нигде не хранится.
    #[test]
    fn signs() {
        const KEY: &str = "ebfc5f35b89316057ed19aa455de60a6193d2da97a250d0c613724321abacfc024d3866cd9b68bfc081b6c1fe96899f516bda24e31b1031c2fcef426cb43ec89";
        const SIGN: &str = "f7e45f300a552cbb4ebea9074883e584df2ebef6f326ca8d95721243ae515b5cbea14c5d3935000b44cb02210920fa2a33ca4293d815008c7d7798d557cbb0c7";
        let sum = "ab".repeat(32);
        let page = |v: &str, sum: &str, notes: &str, sign: &str| json!({"version": v, "sha256": sum, "notes": notes, "sign": sign}).to_string().into_bytes();
        let good = page("99.0.1", &sum, "Новое: «волны»", SIGN);
        assert!(read(&good, &[KEY]).unwrap().is_some_and(|f| f.version == "99.0.1" && f.sha256 == sum));
        // подойдёт любой из ключей, а чужой нет
        let other = format!("{}{}", &KEY[64..], &KEY[..64]);
        assert!(read(&good, &[&other, KEY]).unwrap().is_some());
        assert_eq!(read(&good, &[&other]).err(), Some(Miss::Forged));
        // поменяли что угодно, и подпись уже не та
        for bad in [page("99.0.2", &sum, "Новое: «волны»", SIGN), page("99.0.1", &"ac".repeat(32), "Новое: «волны»", SIGN), page("99.0.1", &sum, "Новое", SIGN), page("99.0.1", &sum, "Новое: «волны»", ""), page("99.0.1", &sum, "Новое: «волны»", &"я".repeat(64)), page("99.0.1", &sum, "Новое: «волны»", &"00".repeat(64))] {
            assert_eq!(read(&bad, &[KEY]).err(), Some(Miss::Forged));
        }
        // Без якоря доверия нельзя принять даже корректную подпись.
        assert_eq!(read(&good, &[]).err(), Some(Miss::Forged));
        let missing = json!({"version": "99.0.1", "sha256": sum, "notes": ""}).to_string();
        for keys in [&[][..], &[KEY][..]] {
            assert_eq!(read(missing.as_bytes(), keys).err(), Some(Miss::Forged));
            assert_eq!(read(&page("99.0.1", &sum, "", ""), keys).err(), Some(Miss::Forged));
        }
        assert!(read(&page("0.0.1", &sum, "", ""), &[KEY]).unwrap().is_none());
        assert_eq!(read(b"<html>", &[]).err(), Some(Miss::Offline));
        // вписанный ключ должен быть целым: с опечаткой не обновился бы уже никто
        assert!(KEYS.iter().all(|k| unhex(k).is_some_and(|k| k.len() == 64)));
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
