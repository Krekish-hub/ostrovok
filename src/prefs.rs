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

const SCHEMA: &str = "island.schema";
const CURRENT: u64 = 1;

/// Только этот выпуск знакомит заново: будущие версии не должны повторять показ.
pub(crate) const MEET_REFRESH: &str = "2.19.16";
const MEET_EPOCH: &str = "meet.epoch";

/// Испорченный файл (свет погас во время записи) откладываем в сторону. Ошибка: файл держит другая программа.
fn read(path: &Path) -> std::io::Result<Option<Map<String, Value>>> {
    let Some(text) = crate::sys::kept(path)? else { return Ok(None) };
    Ok(match serde_json::from_slice(&text) {
        Ok(Value::Object(mut m)) => {
            // Схема 0 — плоский JSON до 2.19.2 включительно. Содержимое сохраняем.
            if let Some(version) = m.remove(SCHEMA) {
                if !matches!(version.as_u64(), Some(0 | CURRENT)) {
                    return Err(std::io::Error::from(std::io::ErrorKind::Unsupported));
                }
            }
            Some(m)
        }
        _ => {
            std::fs::rename(path, path.with_extension("bad"))?;
            None
        }
    })
}

/// Записать `all`. `shut`: при запуске файл не дался, и в памяти только то, что сменили с тех пор. Кладём это поверх
/// прежнего, а если файл всё ещё занят, ждём следующего раза. Возвращает, полны ли теперь настройки.
fn write(path: &Path, all: &mut Map<String, Value>, shut: bool) -> bool {
    if shut {
        let Ok(old) = whole(path) else { return false };
        for (k, v) in old.unwrap_or_default() {
            all.entry(k).or_insert(v);
        }
    }
    all.insert(SCHEMA.into(), json!(CURRENT));
    let encoded = serde_json::to_string_pretty(&*all);
    all.remove(SCHEMA);
    let Ok(text) = encoded else { return false };
    if crate::sys::keep(path, &text).is_err() {
        return false;
    }
    if crate::sys::keep(&spare(path), &text).is_err() {
        crate::log::note("не удалось сохранить резервную копию настроек");
    }
    true
}

/// Островок здесь впервые: настроек не было совсем, ни целых, ни испорченных. Не дали посмотреть: считаем, что были.
fn first(path: &Path) -> bool {
    [path.to_path_buf(), path.with_extension("bad"), spare(path)].iter().all(|p| p.try_exists().is_ok_and(|there| !there))
}

/// Настройки, какими они были при прошлом запуске: из них поднимаемся, если сам файл испорчен.
fn spare(path: &Path) -> PathBuf {
    path.with_file_name("island-old.json")
}

/// Настройки из файла, а если он испорчен, из запасного. Для полного сброса удаляют оба файла.
fn whole(path: &Path) -> std::io::Result<Option<Map<String, Value>>> {
    if let Some(all) = read(path)? {
        if !spare(path).try_exists().unwrap_or(true) {
            if let Err(e) = crate::sys::keep(&spare(path), &Value::Object(all.clone()).to_string()) {
                crate::log::note(format!("резерв настроек: {:?}", e.kind()));
            }
        }
        return Ok(Some(all));
    }
    let mut old = read(&spare(path))?;
    if let Some(m) = &mut old {
        // Старая копия не должна возвращать ранее отозванное согласие.
        for key in ["share", "share-more", "hours", "shot", "clip", "upd"] {
            m.insert(key.into(), json!(false));
        }
        crate::log::note("настройки восстановлены из копии");
    }
    Ok(old)
}

/// Прочитать файл и начать записывать изменения. Пишет отдельный поток, когда изменения на миг стихли.
pub fn open() {
    let (tx, rx) = channel();
    if BELL.set(tx).is_ok() {
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                while !matches!(rx.recv_timeout(Duration::from_millis(400)), Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected)) {}
                for delay in [0, 1, 3, 10] {
                    std::thread::sleep(Duration::from_secs(delay));
                    if persist() { break; }
                }
            }
        });
    }
    let (data, now) = (crate::sys::data_dir(), SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    let new = first(&file()) && !data.join("EBWebView").exists();
    let kept = whole(&file());
    SHUT.store(kept.is_err(), Ordering::Relaxed);
    if kept.is_err() {
        crate::log::note("настройки недоступны или записаны более новой версией");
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
    let shut = SHUT.load(Ordering::Relaxed);
    let mut all = settled(all, new, shut);
    meet_refresh(&mut all, crate::update::VERSION, shut);
    if let Some(t) = all.get("lang").and_then(Value::as_str) {
        crate::lang::set(Some(t));
    }
    *ALL.lock().unwrap() = all;
    ring();
}

/// Поставить показ в очередь на единственный выпуск, не меняя модули и вид.
/// `meet.epoch` сохраняется даже после того, как сам `meet` уберёт окно знакомства.
fn meet_refresh(all: &mut Map<String, Value>, version: &str, shut: bool) {
    if shut {
        return;
    }
    if version == MEET_REFRESH {
        if all.get(MEET_EPOCH).and_then(Value::as_str) != Some(MEET_REFRESH) {
            all.insert(MEET_EPOCH.into(), json!(MEET_REFRESH));
            all.insert("meet".into(), json!({"step": 0, "epoch": MEET_REFRESH}));
        }
    } else if all.get("meet").and_then(|v| v["epoch"].as_str()) == Some(MEET_REFRESH) {
        // Если выпуск пропустили или закрыли до показа, будущие выпуски не показывают его тур.
        all.remove("meet");
    }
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
    persist();
}

fn persist() -> bool {
    static WRITER: Mutex<()> = Mutex::new(());
    let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let shut = SHUT.load(Ordering::Relaxed);
    let ok = if shut {
        write(&file(), &mut all, true)
    } else {
        let mut snapshot = all.clone();
        drop(all);
        write(&file(), &mut snapshot, false)
    };
    if ok {
        SHUT.store(false, Ordering::Relaxed);
    } else {
        crate::log::note("не удалось сохранить настройки");
    }
    ok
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
    if k == SCHEMA { return false; }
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
    fn meet_refresh_only_this_release() {
        for old in [json!({"bar": "dock", "pet": false, "look": {"size": 1}, "share": false}),
                    json!({"version": "1.1.0", "meet": {"step": 2, "shown": 2}}),
                    json!({"meet.epoch": "2.19.15", "meet": {"step": 4, "epoch": "2.19.15"}, "rest.width": 2, "pet.id": "fox"}),
                    json!({"meet.epoch": "2.19.15", "rest.width": 1, "lang": "en"})] {
            let mut profile = old.as_object().unwrap().clone();
            let mut skipped_release = profile.clone();
            meet_refresh(&mut skipped_release, "2.19.17", false);
            assert_eq!(skipped_release, profile);

            meet_refresh(&mut profile, "2.19.16", false);
            assert_eq!(profile[MEET_EPOCH], "2.19.16");
            assert_eq!(profile["meet"], json!({"step": 0, "epoch": MEET_REFRESH}));
            for (k, v) in old.as_object().unwrap() {
                if k != "meet" && k != MEET_EPOCH { assert_eq!(profile[k], *v); }
            }
            let pending = profile.clone();
            meet_refresh(&mut profile, "2.19.16", false);
            assert_eq!(profile, pending, "пока окно не открывалось, ждём следующего подходящего запуска");
            let mut later = pending.clone();
            meet_refresh(&mut later, "2.19.17", false);
            assert!(!later.contains_key("meet"));
            assert_eq!(later[MEET_EPOCH], MEET_REFRESH);

            // После прохождения или пропуска снимаем запрос, сохранив отметку выпуска.
            assert!(merge(&mut profile, &json!({"k": "meet", "v": null})));
            let text = serde_json::to_string(&profile).unwrap();
            let mut restart = serde_json::from_str::<Map<String, Value>>(&text).unwrap();
            meet_refresh(&mut restart, "2.19.16", false);
            assert_eq!(restart, profile);
            meet_refresh(&mut restart, "2.19.17", false);
            assert_eq!(restart, profile);
        }
        // Совсем новый профиль в том выпуске тоже получает один показ;
        // у новичка следующего выпуска обычное знакомство никуда не исчезает.
        let mut fresh = settled(None, true, false);
        meet_refresh(&mut fresh, "2.19.16", false);
        assert_eq!(fresh["meet"]["epoch"], MEET_REFRESH);
        let mut fresh_later = settled(None, true, false);
        meet_refresh(&mut fresh_later, "2.19.17", false);
        assert_eq!(fresh_later["meet"], json!({"step": 0}));
        assert!(!fresh_later.contains_key(MEET_EPOCH));

        let mut shut = Map::new();
        meet_refresh(&mut shut, "2.19.16", true);
        assert!(shut.is_empty(), "не меняем недоступный профиль");
    }

    /// Знакомство показываем только тому, у кого настроек ещё не было.
    #[test]
    fn upgrade_profile() {
        let dir = std::env::temp_dir().join(format!("upgrade-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("island.json");
        let old = json!({"wid.list":[{"id":7,"kind":"clock","screen":"A","x":16,"y":20}],
                         "lang":"en","share":false,"future.feature":{"v":42}});
        std::fs::write(&f, old.to_string()).unwrap();
        let mut settings = settled(whole(&f).unwrap(), false, false);
        assert!(write(&f, &mut settings, false));
        let after = Value::Object(whole(&f).unwrap().unwrap());
        for (k, v) in old.as_object().unwrap() {
            assert_eq!(&after[k], v);
        }
        assert!(after.get("meet").is_none());
        let raw: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert_eq!(raw[SCHEMA], CURRENT);
        let future = r#"{"island.schema":999,"new":true}"#;
        std::fs::write(&f, future).unwrap();
        assert!(whole(&f).is_err());
        assert!(!write(&f, &mut settings, true));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), future);
        std::fs::remove_dir_all(dir).unwrap();
    }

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

    /// Файл испортился: берём запасной, а не начинаем с нуля. То же при пропаже основного файла.
    #[test]
    fn spares() {
        let dir = std::env::temp_dir().join(format!("ostrovok-spare-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("island.json");
        std::fs::write(&f, "{обрыв").unwrap();
        assert!(whole(&f).unwrap().is_none(), "запасного ещё нет");
        std::fs::write(&f, r#"{"mins": 3}"#).unwrap();
        assert_eq!(whole(&f).unwrap().unwrap()["mins"], 3);
        std::fs::write(&f, r#"{"mins": 4"#).unwrap();
        assert_eq!(whole(&f).unwrap().unwrap()["mins"], 3);
        assert!(!f.exists() && !first(&f));
        let backup = whole(&f).unwrap().unwrap();
        assert_eq!(backup["mins"], 3);
        assert_eq!(backup["share"], false);
        std::fs::write(spare(&f), "{").unwrap();
        assert!(whole(&f).unwrap().is_none());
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
        assert!(!write(&f, &mut all, false));
        drop(held);
        assert!(write(&f, &mut all, true));
        assert_eq!(Value::Object(read(&f).unwrap().unwrap()), json!({"mins": 7, "pet": true}), "сменили одно, остальное цело");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
