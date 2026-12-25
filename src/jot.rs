//! Заметки и напоминания на диске. Лежат только на этом компьютере: ни текст, ни число заметок в журнал и отчёты не попадают.
//! Список живёт в самом островке (`isle/jot.rs`), здесь чтение и запись.
use crate::sys;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Больше заметок не держим, длиннее не бывает.
pub const MANY: usize = 100;
pub const LONG: usize = 300;

#[derive(Clone, PartialEq, Default, Debug)]
pub struct Note {
    pub text: String,
    /// Когда напомнить: секунды от 1.1.1970 по часам на стене (`launch/when.rs`).
    pub at: Option<i64>,
    /// Уже напомнили.
    pub told: bool,
    pub done: bool,
}

/// Что ещё не записано. Пишет отдельный поток: диск бывает занят, а строка в это время едет.
static LAST: Mutex<Option<String>> = Mutex::new(None);
static FILE: Mutex<()> = Mutex::new(());

fn file() -> PathBuf {
    sys::data_dir().join("jot.json")
}

/// Одна строка без лишних пробелов и не длиннее `LONG`.
pub fn neat(t: &str) -> String {
    let t = t.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    t.chars().take(LONG).collect::<String>().trim_end().to_string()
}

fn pack(list: &[Note]) -> Value {
    let one = |n: &Note| {
        let mut v = json!({"text": n.text});
        if let Some(at) = n.at {
            v["at"] = json!(at);
        }
        for (k, on) in [("told", n.told), ("done", n.done)] {
            if on {
                v[k] = json!(true);
            }
        }
        v
    };
    json!({"notes": list.iter().map(one).collect::<Vec<_>>()})
}

/// Файл мог править и человек: берём из него всё, что похоже на заметку.
fn parse(v: &Value) -> Option<Vec<Note>> {
    let one = |v: &Value| {
        let text = neat(v["text"].as_str()?);
        // за десять тысяч лет вперёд календарь не считаем
        let at = v["at"].as_i64().filter(|t| (0..=250_000_000_000).contains(t));
        (!text.is_empty()).then(|| Note { text, at, told: v["told"] == true, done: v["done"] == true })
    };
    Some(v["notes"].as_array()?.iter().filter_map(one).take(MANY).collect())
}

/// None: файл есть, но сейчас занят. Пустым его не считаем и поверх не пишем: пропало бы всё.
fn open(file: &Path) -> Option<Vec<Note>> {
    let text = match std::fs::read(file) {
        Ok(t) => t,
        Err(e) => return (e.kind() == std::io::ErrorKind::NotFound).then(Vec::new),
    };
    serde_json::from_slice(&text).ok().and_then(|v| parse(&v)).or_else(|| {
        // испорченный откладываем в сторону, а не затираем
        std::fs::rename(file, file.with_extension("bad")).ok().map(|_| Vec::new())
    })
}

pub fn read() -> Option<Vec<Note>> {
    // тестам настоящие заметки не нужны
    if cfg!(test) {
        return Some(Vec::new());
    }
    flush();
    open(&file())
}

/// Записать то, что ждёт. false: файл занят, надо повторить.
pub fn flush() -> bool {
    let _own = FILE.lock().unwrap();
    let Some(text) = LAST.lock().unwrap().take() else { return true };
    let path = file();
    sys::keep(&path, &text);
    let ok = std::fs::read(&path).is_ok_and(|b| b == text.as_bytes());
    if !ok {
        // за это время могли прислать и новее
        LAST.lock().unwrap().get_or_insert(text);
    }
    ok
}

pub fn save(list: &[Note]) {
    if cfg!(test) {
        return;
    }
    *LAST.lock().unwrap() = Some(pack(list).to_string());
    // не завёлся поток: запишется со следующей правкой или при выходе
    let _ = std::thread::Builder::new().name("jot".into()).spawn(|| {
        for _ in 0..30 {
            if flush() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Note {
        Note { text: text.into(), ..Default::default() }
    }

    #[test]
    fn packing() {
        let all = vec![Note { at: Some(1_798_137_000), ..note("Позвонить \"маме\"") }, Note { at: Some(5), told: true, ..note("чай") }, Note { done: true, ..note("молоко 🥛") }];
        assert_eq!(parse(&pack(&all)), Some(all));
        assert_eq!((parse(&json!({})), parse(&json!([])), parse(&json!({"notes": 5}))), (None, None, None));
        let odd = json!({"notes": [5, null, {"text": 7}, {"text": "  \n "}, {"text": "  a \n\t b "}, {"text": "c", "at": -5, "done": 1}, {"text": "d", "at": i64::MAX, "new": []}]});
        assert_eq!(parse(&odd), Some(vec![note("a b"), note("c"), note("d")]));
        let many = json!({"notes": (0..150).map(|n| json!({"text": format!("{n}{}", "я".repeat(400))})).collect::<Vec<_>>()});
        let many = parse(&many).unwrap();
        assert_eq!((many.len(), many[0].text.chars().count()), (MANY, LONG));
    }

    #[test]
    fn opening() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("ostrovok-jot-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("jot.json");
        assert_eq!(open(&f), Some(Vec::new()), "файла ещё нет");
        std::fs::write(&f, pack(&[note("чай")]).to_string()).unwrap();
        let busy = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert_eq!(open(&f), None, "файл занят: пустым его не считаем");
        drop(busy);
        assert_eq!(open(&f), Some(vec![note("чай")]));
        std::fs::write(&f, "{\"notes\":[{\"te").unwrap();
        assert_eq!((open(&f), f.exists(), f.with_extension("bad").exists()), (Some(Vec::new()), false, true));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
