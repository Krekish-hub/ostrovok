//! Настройки островка: обычный файл `island.json`. До 2.0 их хранила страница в своём localStorage,
//! и прочитать их без неё было нельзя.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// None: файла ещё нет, настройки пришлёт страница.
static ALL: Mutex<Option<Map<String, Value>>> = Mutex::new(None);
static BELL: OnceLock<Sender<()>> = OnceLock::new();

fn file() -> PathBuf {
    crate::sys::data_dir().join("island.json")
}

/// Испорченный файл (свет погас во время записи) откладываем в сторону: у страницы есть копия.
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
    *ALL.lock().unwrap() = read(&file());
    let (tx, rx) = channel();
    if BELL.set(tx).is_ok() {
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                while !matches!(rx.recv_timeout(Duration::from_millis(400)), Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected)) {}
                save();
            }
        });
    }
}

pub fn save() {
    // замок держим до конца записи: иначе закрытие программы и поток записали бы файл одновременно
    let all = ALL.lock().unwrap();
    if let Some(m) = &*all {
        crate::sys::keep(&file(), &serde_json::to_string_pretty(m).unwrap_or_default());
    }
}

/// Просьба страницы: одно изменение или, в самый первый раз, всё, что она хранила сама.
pub fn heard(v: &Value) {
    let mut all = ALL.lock().unwrap();
    if !merge(&mut all, v) {
        return;
    }
    drop(all);
    if let Some(b) = BELL.get() {
        let _ = b.send(());
    }
}

/// Изменилось ли что-нибудь.
fn merge(all: &mut Option<Map<String, Value>>, v: &Value) -> bool {
    if let Some(m) = v["all"].as_object() {
        let first = all.is_none();
        if first {
            *all = Some(m.clone());
        }
        return first;
    }
    let (Some(k), Some(m)) = (v["k"].as_str(), all.as_mut()) else { return false };
    let new = &v["v"];
    if new.is_null() {
        return m.remove(k).is_some();
    }
    m.insert(k.into(), new.clone()).as_ref() != Some(new)
}

/// Настройки для страницы, прямо в её тексте: к первому кадру они уже на месте.
pub fn script() -> String {
    let all = ALL.lock().unwrap();
    let text = all.as_ref().map_or("null".into(), |m| serde_json::to_string(m).unwrap_or("null".into()));
    format!("<script>window.KEPT={}</script>", text.replace('<', "\\u003c"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merging() {
        let mut all = None;
        // пока страница не прислала всё, одиночное изменение принять некуда: оно уже есть в том, что придёт
        assert!(!merge(&mut all, &json!({"k": "pet", "v": true})));
        assert!(merge(&mut all, &json!({"all": {"pet": true, "mins": 5}})));
        assert!(!merge(&mut all, &json!({"all": {"pet": false}})));
        assert!(!merge(&mut all, &json!({"k": "mins", "v": 5})) && merge(&mut all, &json!({"k": "mins", "v": 7})));
        assert!(merge(&mut all, &json!({"k": "pet", "v": null})) && !merge(&mut all, &json!({"k": "pet", "v": null})));
        assert_eq!(Value::Object(all.unwrap()), json!({"mins": 7}));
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
