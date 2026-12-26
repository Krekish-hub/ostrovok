//! Настройки островка: обычный файл `island.json`. До 2.0 их хранила веб-страница, см. `legacy.rs`.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static ALL: LazyLock<Mutex<Map<String, Value>>> = LazyLock::new(Default::default);
static BELL: OnceLock<Sender<()>> = OnceLock::new();

/// Когда забрали настройки у прежней версии: две недели храним и её папку, вдруг человек к ней вернётся.
const MOVED: &str = "moved";

fn file() -> PathBuf {
    crate::sys::data_dir().join("island.json")
}

/// Файл есть, но прочитать его не дали: настройки в памяти неполные, и записать их поверх нельзя.
static SHUT: AtomicBool = AtomicBool::new(false);

/// Испорченный файл (свет погас во время записи) откладываем в сторону. Ошибка: файл держит другая программа.
fn read(path: &Path) -> std::io::Result<Option<Map<String, Value>>> {
    let Some(text) = crate::sys::kept(path)? else { return Ok(None) };
    Ok(match serde_json::from_slice(&text) {
        Ok(Value::Object(m)) => Some(m),
        _ => {
            let _ = std::fs::rename(path, path.with_extension("bad"));
            None
        }
    })
}

/// Записать `all`. `shut`: при запуске файл не дался, и в памяти только то, что сменили с тех пор. Кладём это поверх
/// прежнего, а если файл всё ещё занят, ждём следующего раза. Возвращает, полны ли теперь настройки.
fn write(path: &Path, all: &mut Map<String, Value>, shut: bool) -> bool {
    if shut {
        let Ok(old) = read(path) else { return false };
        for (k, v) in old.unwrap_or_default() {
            all.entry(k).or_insert(v);
        }
    }
    crate::sys::keep(path, &serde_json::to_string_pretty(&*all).unwrap_or_default());
    true
}

/// Островок здесь впервые: настроек не было совсем, ни целых, ни испорченных. Не дали посмотреть: считаем, что были.
fn first(path: &Path) -> bool {
    [path.to_path_buf(), path.with_extension("bad")].iter().all(|p| p.try_exists().is_ok_and(|there| !there))
}

/// Прочитать файл и начать записывать изменения. Пишет отдельный поток, когда изменения на миг стихли.
pub fn open() {
    let (tx, rx) = channel();
    if BELL.set(tx).is_ok() {
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                while !matches!(rx.recv_timeout(Duration::from_millis(400)), Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected)) {}
                save();
            }
        });
    }
    let (data, now) = (crate::sys::data_dir(), SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    let new = first(&file()) && !data.join("EBWebView").exists();
    let kept = read(&file());
    SHUT.store(kept.is_err(), Ordering::Relaxed);
    if kept.is_err() {
        crate::log::note("настройки не дались: файл держит другая программа");
    }
    let mut all = kept.unwrap_or(Some(Map::new())).or_else(|| {
        let mut old = crate::legacy::settings(&data)?;
        old.insert(MOVED.into(), json!(now));
        Some(old)
    });
    // проводник до 1.8 был страницей и хранил своё здесь же
    if let Some(m) = &mut all {
        let own: Vec<_> = m.keys().filter(|k| k.starts_with("files.")).cloned().collect();
        let own: Map<_, _> = own.iter().filter_map(|k| Some((k[6..].to_string(), m.remove(k)?))).collect();
        if !own.is_empty() {
            crate::view::adopt(&Value::Object(own));
        }
        if m.get(MOVED).and_then(Value::as_u64).is_some_and(|t| t + 14 * 86400 < now) {
            m.remove(MOVED);
            std::thread::spawn(move || crate::legacy::tidy(&data));
        }
    }
    let all = settled(all, new, SHUT.load(Ordering::Relaxed));
    if let Some(t) = all.get("lang").and_then(Value::as_str) {
        crate::lang::set(Some(t));
    }
    *ALL.lock().unwrap() = all;
    ring();
}

/// Чего в настройках ещё нет. `shut`: прежних не дали прочитать, и своё поверх них не кладём.
fn settled(all: Option<Map<String, Value>>, new: bool, shut: bool) -> Map<String, Value> {
    match all {
        // язык появился в 2.13: у кого островок уже стоял, у того остаётся русский
        Some(mut m) => {
            if !shut {
                m.entry("lang").or_insert(json!("ru"));
            }
            m
        }
        None => {
            let mut m = Map::from_iter([("lang".into(), json!(crate::lang::first()))]);
            // новому человеку островок представится, см. `isle/meet.rs`
            if new {
                m.insert("meet".into(), json!({"step": 0}));
            }
            m
        }
    }
}

fn ring() {
    if let Some(b) = BELL.get() {
        let _ = b.send(());
    }
}

/// Настройки островка глазами другого процесса: только прочитать.
pub fn peek() -> Value {
    std::fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or(Value::Null)
}

/// Все настройки разом: с ними открывается островок.
pub fn all() -> Map<String, Value> {
    ALL.lock().unwrap().clone()
}

pub fn save() {
    // замок держим до конца записи: иначе закрытие программы и поток записали бы файл одновременно
    let mut all = ALL.lock().unwrap();
    if write(&file(), &mut all, SHUT.load(Ordering::Relaxed)) {
        SHUT.store(false, Ordering::Relaxed);
    }
}

/// Просьба островка: запомнить одно изменение.
pub fn heard(v: &Value) {
    let changed = merge(&mut ALL.lock().unwrap(), v);
    if changed {
        ring();
    }
}

/// Изменилось ли что-нибудь.
fn merge(all: &mut Map<String, Value>, v: &Value) -> bool {
    let Some(k) = v["k"].as_str() else { return false };
    let new = &v["v"];
    if new.is_null() {
        return all.remove(k).is_some();
    }
    all.insert(k.into(), new.clone()).as_ref() != Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Знакомство показываем только тому, у кого настроек ещё не было.
    #[test]
    fn newcomer() {
        let dir = std::env::temp_dir().join(format!("ostrovok-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("island.json");
        assert!(first(&file) && first(&dir.join("нет").join("island.json")));
        std::fs::write(&file, "{обрыв").unwrap();
        assert!(!first(&file));
        // испорченный файл отложен в сторону, а человек всё тот же
        assert!(read(&file).unwrap().is_none() && !file.exists() && !first(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settling() {
        let old = |v: Value, shut| Value::Object(settled(v.as_object().cloned(), false, shut));
        assert_eq!(old(json!({"mins": 7}), false), json!({"mins": 7, "lang": "ru"}));
        assert_eq!(old(json!({"lang": "en"}), false), json!({"lang": "en"}));
        // файл заняли: чего в нём, не знаем, и русский туда не дописываем
        assert_eq!(old(json!({}), true), json!({}));
        assert!(settled(None, true, false).contains_key("meet") && !settled(None, false, false).contains_key("meet"));
        assert!(settled(None, false, false).contains_key("lang"));
    }

    #[test]
    fn merging() {
        let mut all = Map::new();
        assert!(!merge(&mut all, &json!({"v": 5})));
        assert!(merge(&mut all, &json!({"k": "mins", "v": 5})) && !merge(&mut all, &json!({"k": "mins", "v": 5})));
        assert!(merge(&mut all, &json!({"k": "mins", "v": 7})) && merge(&mut all, &json!({"k": "pet", "v": true})));
        assert!(merge(&mut all, &json!({"k": "pet", "v": null})) && !merge(&mut all, &json!({"k": "pet", "v": null})));
        assert_eq!(Value::Object(all), json!({"mins": 7}));
    }

    #[test]
    fn spoiled() {
        let dir = std::env::temp_dir().join(format!("ostrovok-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("island.json");
        assert!(read(&f).unwrap().is_none());
        std::fs::write(&f, r#"{"mins": 3}"#).unwrap();
        assert_eq!(read(&f).unwrap().unwrap()["mins"], 3);
        std::fs::write(&f, r#"{"mins": 3"#).unwrap();
        assert!(read(&f).unwrap().is_none() && !f.exists() && f.with_extension("bad").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// При запуске файл держала другая программа. Раньше островок считал, что настроек нет, и тут же записывал пустые поверх.
    #[test]
    fn busy() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("ostrovok-busy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("island.json");
        std::fs::write(&f, r#"{"mins": 3, "pet": true}"#).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert!(read(&f).is_err());
        let mut all = Map::new();
        merge(&mut all, &json!({"k": "mins", "v": 7}));
        assert!(!write(&f, &mut all, true));
        drop(held);
        assert!(write(&f, &mut all, true));
        assert_eq!(Value::Object(read(&f).unwrap().unwrap()), json!({"mins": 7, "pet": true}), "сменили одно, остальное цело");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
