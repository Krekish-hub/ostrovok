//! История игр: во что и сколько играли по дням. Отдельная часть, сначала выключена, и выключенная не делает ничего:
//! ни потока, ни файла, ни места в памяти. Саму игру замечает `game.rs` ради карточки «Играли 1 ч 20 мин»,
//! включённая история раз в пять минут дописывает это время в файл. В журнал и отчёт названия игр не попадают.
use crate::bar::when::Moment;
use crate::sys;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ON: AtomicBool = AtomicBool::new(false);
/// Пишет поток игры, стирает островок.
static FILE: Mutex<()> = Mutex::new(());

/// Старше этого, в днях, забываем: странице хватает года.
const KEEP: i32 = 400;
/// Больше игр не храним: уходят те, в которые давно не играли.
const MANY: usize = 300;

/// Один день одной игры.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Day {
    /// Дней от 1.1.1970 по часам компьютера.
    pub day: i32,
    pub secs: f64,
    /// Сколько раз запускали.
    pub times: u32,
    /// Самая горячая видеокарта, 0: неизвестно.
    pub hot: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Game {
    pub path: String,
    pub name: String,
    pub days: Vec<Day>,
}

/// Включить или выключить. Собранное остаётся, пока его не сотрут.
pub fn turn(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn file() -> PathBuf {
    sys::data_dir().join("games.json")
}

pub fn read() -> Vec<Game> {
    load().unwrap_or_default()
}

/// None: файл есть, но сейчас не читается (его держит антивирус или резервная копия). Писать поверх нельзя, пропал бы весь год.
fn load() -> Option<Vec<Game>> {
    // тестам настоящая история не нужна
    if cfg!(test) {
        return Some(Vec::new());
    }
    let text = match std::fs::read(file()) {
        Ok(t) => t,
        Err(e) => return (e.kind() == std::io::ErrorKind::NotFound).then(Vec::new),
    };
    serde_json::from_slice(&text).ok().map(|v| parse(&v)).or_else(|| {
        // свет погас во время записи: откладываем в сторону, а не затираем
        std::fs::rename(file(), file().with_extension("bad")).ok().map(|_| Vec::new())
    })
}

pub fn wipe() {
    let _one = FILE.lock();
    if !cfg!(test) {
        // и отложенную испорченную копию: стереть значит стереть
        ["json", "bad"].iter().for_each(|end| drop(std::fs::remove_file(file().with_extension(end))));
    }
}

/// Играли ещё `secs` секунд. `fresh`: игру только что открыли.
pub fn add(path: &str, name: &str, secs: f64, hot: u32, fresh: bool) {
    let _one = FILE.lock();
    let Some(mut all) = load() else { return };
    put(&mut all, path, name, Day { day: Moment::now().number(), secs, times: fresh as u32, hot });
    if sys::keep(&file(), &pack(&all).to_string()).is_err() { crate::log::note("ошибка записи локальных данных"); }
}

fn put(all: &mut Vec<Game>, path: &str, name: &str, new: Day) {
    let n = all.iter().position(|g| g.path.eq_ignore_ascii_case(path)).unwrap_or_else(|| {
        all.push(Game { path: path.into(), name: String::new(), days: Vec::new() });
        all.len() - 1
    });
    let g = &mut all[n];
    g.name = name.into();
    match g.days.iter_mut().find(|d| d.day == new.day) {
        Some(d) => (d.secs, d.times, d.hot) = (d.secs + new.secs, d.times + new.times, d.hot.max(new.hot)),
        None => g.days.push(new),
    }
    all.iter_mut().for_each(|g| g.days.retain(|d| d.day > new.day - KEEP));
    all.retain(|g| !g.days.is_empty());
    if all.len() > MANY {
        all.sort_by_key(|g| -g.days.iter().map(|d| d.day).max().unwrap_or(0));
        all.truncate(MANY);
    }
}

fn pack(all: &[Game]) -> Value {
    json!(all.iter().map(|g| json!({"path": g.path, "name": g.name, "days": g.days.iter().map(|d| json!([d.day, d.secs.round(), d.times, d.hot])).collect::<Vec<_>>()})).collect::<Vec<_>>())
}

/// Файл лежит у человека на диске, и в нём может быть что угодно: непонятное пропускаем.
fn parse(v: &Value) -> Vec<Game> {
    let day = |d: &Value| {
        let secs = d[1].as_f64().filter(|s| (0.0..=172800.0).contains(s))?;
        Some(Day { day: i32::try_from(d[0].as_i64()?).ok().filter(|d| (0..100_000).contains(d))?, secs, times: d[2].as_u64()?.min(9999) as u32, hot: d[3].as_u64().unwrap_or(0).min(150) as u32 })
    };
    let list = v.as_array().map(|l| l.as_slice()).unwrap_or_default();
    list.iter()
        .take(MANY)
        .filter_map(|g| Some(Game { path: g["path"].as_str()?.into(), name: g["name"].as_str()?.chars().take(60).collect(), days: g["days"].as_array()?.iter().filter_map(day).collect() }))
        .filter(|g: &Game| !g.days.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding() {
        let mut all = Vec::new();
        let day = |day, secs, times, hot| Day { day, secs, times, hot };
        put(&mut all, "D:\\Games\\A.exe", "А", day(1000, 300.0, 1, 70));
        put(&mut all, "d:\\games\\a.exe", "Игра А", day(1000, 60.0, 0, 74));
        put(&mut all, "D:\\Games\\B.exe", "Б", day(1001, 400.0, 1, 0));
        assert_eq!((all.len(), all[0].name.as_str(), &all[0].days), (2, "Игра А", &vec![day(1000, 360.0, 1, 74)]));
        assert_eq!(parse(&pack(&all)), all);
        // прошёл год с лишним: старое забыто, пустая игра ушла
        put(&mut all, "D:\\Games\\B.exe", "Б", day(1401, 400.0, 1, 0));
        assert_eq!((all.len(), all[0].days.len()), (1, 1));
        for n in 0..MANY as i32 + 5 {
            put(&mut all, &format!("{n}"), "x", day(1402 + n % 3, 1.0, 1, 0));
        }
        assert!(all.len() == MANY && !all.iter().any(|g| g.name == "Б"));
    }

    #[test]
    fn spoiled() {
        for v in [json!(null), json!({"a": 1}), json!([1, {}, {"path": "a", "name": "b"}, {"path": "a", "name": "b", "days": [1, [1], [-5, 1, 1, 1], [5, -1, 1, 1], [5, 1e9, 1, 1]]}])] {
            assert!(parse(&v).is_empty(), "{v}");
        }
        assert_eq!(parse(&json!([{"path": "a", "name": "b", "days": [[5, 60, 1], [6, "x", 1, 1]]}])).first().map(|g| g.days.len()), Some(1));
    }
}
