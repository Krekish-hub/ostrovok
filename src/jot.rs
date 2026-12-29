//! Заметки и напоминания на диске. Лежат только на этом компьютере: ни текст, ни число заметок в журнал и отчёты не попадают.
//! Список живёт в самом островке (`isle/jot.rs`), здесь чтение и запись.
use crate::bar::when::Moment;
use crate::{days, sys};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Больше заметок не держим, длиннее не бывает.
pub const MANY: usize = 100;
pub const LONG: usize = 300;

const DAY: i64 = 86400;

/// Повтор напоминания. Слова для него понимает и говорит `launch/again.rs`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Again {
    /// Дни недели по одному биту, понедельник первый, и минута суток.
    Week(u8, i32),
    /// Число месяца и минута суток. Короткий месяц: последний его день.
    Month(i32, i32),
    /// Каждые столько минут.
    Every(i32),
}

/// С понедельника по пятницу.
pub const WORK: u8 = 0b1_1111;

impl Again {
    /// Чаще и реже этого не напоминаем.
    pub const EVERY: std::ops::RangeInclusive<i32> = 10..=1440;

    /// Следующий раз после `now`.
    pub fn next(self, now: i64) -> i64 {
        let today = now.div_euclid(DAY) as i32;
        let at = |day: i32, min: i32| day as i64 * DAY + min as i64 * 60;
        let next = match self {
            Again::Every(m) => Some(now + m as i64 * 60),
            // «по будням» это рабочие дни: в праздники молчим, а в рабочую субботу напомним
            Again::Week(WORK, min) => (0..16).filter(|n| !days::of(today + n).free).map(|n| at(today + n, min)).find(|t| *t > now),
            // 1.1.1970 был четверг
            Again::Week(days, min) => (0..8).filter(|n| days >> (today + n + 3).rem_euclid(7) & 1 == 1).map(|n| at(today + n, min)).find(|t| *t > now),
            Again::Month(d, min) => {
                let month = |by| (Moment::from(today).moon(by).0, Moment::from(today).moon(by + 1).0);
                (0..2).map(month).map(|(first, next)| at(first + d.min(next - first) - 1, min)).find(|t| *t > now)
            }
        };
        next.unwrap_or(now + DAY)
    }

    /// Последний раз, который уже прошёл: ждали с `at`, но компьютер могли выключить и на месяц.
    pub fn last(self, at: i64, now: i64) -> i64 {
        // за 32 дня хоть раз да случится
        let mut t = if now - at > 32 * DAY { now - 32 * DAY } else { at };
        while let Some(n) = Some(self.next(t)).filter(|n| *n <= now) {
            t = n;
        }
        t
    }

    /// Стоит ли этот раз по расписанию, или его отложили.
    pub fn fits(self, at: i64) -> bool {
        match self {
            Again::Week(_, m) | Again::Month(_, m) => at.rem_euclid(DAY) / 60 == m as i64,
            Again::Every(_) => true,
        }
    }

    fn pack(self) -> Value {
        match self {
            Again::Week(days, min) => json!({"days": (0..7).filter(|n| days >> n & 1 == 1).map(|n| n + 1).collect::<Vec<_>>(), "min": min}),
            Again::Month(d, min) => json!({"month": d, "min": min}),
            Again::Every(m) => json!({"every": m}),
        }
    }

    fn parse(v: &Value) -> Option<Again> {
        let n = |k: &str, from: i64, to: i64| v[k].as_i64().filter(|n| (from..=to).contains(n)).map(|n| n as i32);
        if let Some(m) = n("every", *Again::EVERY.start() as i64, *Again::EVERY.end() as i64) {
            return Some(Again::Every(m));
        }
        let min = n("min", 0, 1439)?;
        if let Some(d) = n("month", 1, 31) {
            return Some(Again::Month(d, min));
        }
        let days = v["days"].as_array()?.iter().filter_map(Value::as_i64).filter(|d| (1..=7).contains(d)).fold(0u8, |all, d| all | 1 << (d - 1));
        (days != 0).then_some(Again::Week(days, min))
    }
}

#[derive(Clone, PartialEq, Default, Debug)]
pub struct Note {
    pub text: String,
    /// Когда напомнить: секунды от 1.1.1970 по часам на стене (`launch/when.rs`).
    pub at: Option<i64>,
    /// И так каждый раз. Такая заметка сделанной не бывает, `at` у неё ближайший раз.
    pub again: Option<Again>,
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
        // версии до 2.12 этого слова не знают и показывают обычное напоминание на ближайший раз
        if let Some(a) = n.again {
            v["again"] = a.pack();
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
        let again = Again::parse(&v["again"]);
        (!text.is_empty()).then(|| Note { text, at, again, told: again.is_none() && v["told"] == true, done: again.is_none() && v["done"] == true })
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
    if sys::keep(&path, &text).is_err() { crate::log::note("ошибка записи локальных данных"); }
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
        // повтор: сделанной такая заметка не бывает, а непонятное расписание не повод терять текст
        let all = [Again::Week(0b101, 540), Again::Week(127, 0), Again::Month(31, 1439), Again::Every(10), Again::Every(1440)].map(|a| Note { at: Some(5), again: Some(a), ..note("чай") });
        assert_eq!(parse(&pack(&all)), Some(all.to_vec()));
        assert_eq!(pack(&all)["notes"][0]["again"], json!({"days": [1, 3], "min": 540}));
        let odd = [json!(5), json!({}), json!({"days": [], "min": 5}), json!({"days": [8, 0, -1, "x"], "min": 5}), json!({"days": [1], "min": 1440}), json!({"days": [1]}), json!({"month": 32, "min": 5}), json!({"every": 5}), json!({"every": 99999999999i64})];
        for a in odd {
            assert_eq!(parse(&json!({"notes": [{"text": "чай", "again": a}]})), Some(vec![note("чай")]), "{a}");
        }
        assert_eq!(parse(&json!({"notes": [{"text": "чай", "done": true, "told": true, "again": {"every": 60}}]})), Some(vec![Note { again: Some(Again::Every(60)), ..note("чай") }]));
        let many = json!({"notes": (0..150).map(|n| json!({"text": format!("{n}{}", "я".repeat(400))})).collect::<Vec<_>>()});
        let many = parse(&many).unwrap();
        assert_eq!((many.len(), many[0].text.chars().count()), (MANY, LONG));
    }

    /// Файл версии 2.11.0 буква в букву.
    #[test]
    fn older() {
        let v = json!({"notes": [{"text": "чай", "at": 1798137000}, {"text": "отчёт", "at": 1798000000, "told": true}, {"text": "молоко", "done": true}]});
        assert_eq!(parse(&v), Some(vec![Note { at: Some(1_798_137_000), ..note("чай") }, Note { at: Some(1_798_000_000), told: true, ..note("отчёт") }, Note { done: true, ..note("молоко") }]));
        assert_eq!(pack(&parse(&v).unwrap()), v, "без повторов в файле ничего не меняется");
    }

    #[test]
    fn calendar() {
        let at = |t: &str| {
            let n: Vec<i64> = t.split(['-', 'T', ':']).map(|n| n.parse().unwrap()).collect();
            let day = Moment { year: n[0] as _, month: n[1] as _, day: n[2] as _, hour: 0, min: 0, sec: 0, ms: 0 }.number();
            day as i64 * DAY + n[3] * 3600 + n[4] * 60 + n[5]
        };
        let day = |a: Again, from: &str| {
            let t = a.next(at(from));
            let m = Moment::from(t.div_euclid(DAY) as i32);
            format!("{}-{:02}-{:02} {}:{:02}", m.year, m.month, m.day, t.rem_euclid(DAY) / 3600, t.rem_euclid(DAY) % 3600 / 60)
        };
        for (a, from, to) in [
            // 24 декабря 2026 четверг
            (Again::Week(127, 540), "2026-12-24T08:59:59", "2026-12-24 9:00"),
            (Again::Week(127, 540), "2026-12-24T09:00:00", "2026-12-25 9:00"),
            (Again::Week(127, 0), "2026-12-31T23:59:59", "2027-01-01 0:00"),
            (Again::Week(127, 1439), "2026-12-24T23:59:30", "2026-12-25 23:59"),
            (Again::Week(0b1000, 540), "2026-12-24T09:00:01", "2026-12-31 9:00"),
            (Again::Week(0b1_1111, 510), "2026-12-25T12:00:00", "2026-12-28 8:30"),
            // каникулы, рабочая суббота и длинные выходные в феврале
            (Again::Week(WORK, 510), "2026-12-30T09:00:00", "2027-01-11 8:30"),
            (Again::Week(WORK, 510), "2027-02-19T09:00:00", "2027-02-20 8:30"),
            (Again::Week(WORK, 510), "2027-02-20T09:00:00", "2027-02-24 8:30"),
            (Again::Week(0b110_0000, 660), "2026-12-27T11:00:00", "2027-01-02 11:00"),
            // короткий месяц: последний его день, и в високосный год тоже
            (Again::Month(31, 600), "2027-01-31T10:00:00", "2027-02-28 10:00"),
            (Again::Month(31, 600), "2027-02-28T10:00:00", "2027-03-31 10:00"),
            (Again::Month(31, 600), "2027-03-31T10:00:00", "2027-04-30 10:00"),
            (Again::Month(30, 600), "2028-02-01T00:00:00", "2028-02-29 10:00"),
            (Again::Month(29, 600), "2028-01-29T10:00:00", "2028-02-29 10:00"),
            (Again::Month(29, 600), "2027-01-29T10:00:00", "2027-02-28 10:00"),
            (Again::Month(1, 600), "2026-12-01T10:00:00", "2027-01-01 10:00"),
            (Again::Month(15, 600), "2026-12-15T09:59:00", "2026-12-15 10:00"),
            (Again::Every(120), "2026-12-31T23:00:00", "2027-01-01 1:00"),
        ] {
            assert_eq!(day(a, from), to, "{a:?} после {from}");
        }
        // выключали на неделю и на полгода: последний пропущенный раз, а не первый
        let daily = Again::Week(127, 540);
        assert_eq!(daily.last(at("2026-12-24T09:00:00"), at("2026-12-31T12:00:00")), at("2026-12-31T09:00:00"));
        assert_eq!(daily.last(at("2026-12-24T09:00:00"), at("2026-12-24T09:05:00")), at("2026-12-24T09:00:00"));
        assert_eq!(daily.last(0, at("2026-12-31T08:00:00")), at("2026-12-30T09:00:00"));
        assert_eq!(Again::Month(31, 600).last(at("2026-08-31T10:00:00"), at("2027-03-05T12:00:00")), at("2027-02-28T10:00:00"));
        assert!(daily.fits(at("2026-12-31T09:00:40")) && !daily.fits(at("2026-12-31T09:10:00")) && Again::Every(10).fits(7));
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
