//! Настройки островка: обычный файл `island.json`. До 2.0 их хранила веб-страница, см. `legacy.rs`.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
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

/// Испорченный файл (свет погас во время записи) откладываем в сторону.
fn read(path: &Path) -> Option<Map<String, Value>> {
    let text = std::fs::read(path).ok()?;
    match serde_json::from_slice(&text) {
        Ok(Value::Object(m)) => Some(m),
        _ => {
            let _ = std::fs::rename(path, path.with_extension("bad"));
            None
        }
    }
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
    let mut all = read(&file()).or_else(|| {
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
    *ALL.lock().unwrap() = all.unwrap_or_default();
    ring();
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
    let all = ALL.lock().unwrap();
    crate::sys::keep(&file(), &serde_json::to_string_pretty(&*all).unwrap_or_default());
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
        assert!(read(&f).is_none());
        std::fs::write(&f, r#"{"mins": 3}"#).unwrap();
        assert_eq!(read(&f).unwrap()["mins"], 3);
        std::fs::write(&f, r#"{"mins": 3"#).unwrap();
        assert!(read(&f).is_none() && !f.exists() && f.with_extension("bad").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
