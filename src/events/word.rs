//! Своё событие из чужого сценария: `ostrovok.exe --live «Сборка» 40 «шаг 2 из 5»`.
//! Второе слово: доля от 0 до 100, `on` (доля неизвестна), `wait`, `done`, `fail` или `off` (убрать без слов).
use serde_json::{json, Value};

/// Длиннее на плашке не поместится.
const LONG: usize = 80;
/// Столько секунд без вестей, и событие уходит: сценарий мог упасть и ничего не сказать.
pub const SILENT: f64 = 600.0;
/// Столько своих событий сразу, остальным отказ.
pub const MANY: usize = 6;

/// Одна строка без лишнего: переносы и управляющие знаки сломали бы плашку.
fn clip(t: &str) -> String {
    let flat: String = t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    flat.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONG).collect()
}

/// Слова после `--live`. None: сказано непонятно.
pub fn read(args: &[String]) -> Option<Value> {
    let name = clip(args.first()?);
    if name.is_empty() || args.len() > 3 {
        return None;
    }
    let how = args.get(1).map_or("on", |a| a.trim());
    let (state, part) = match how.to_lowercase().as_str() {
        s @ ("on" | "wait" | "done" | "fail" | "off") => (s.to_string(), None),
        n => {
            let n: f64 = n.trim_end_matches('%').trim().replace(',', ".").parse().ok()?;
            if !(0.0..=100.0).contains(&n) {
                return None;
            }
            ("on".into(), Some(n / 100.0))
        }
    };
    Some(json!({"own": true, "name": name, "state": state, "part": part, "note": clip(args.get(2).map_or("", |a| a))}))
}

/// Просьба пришла островку. Прислать её могла и чужая программа, мимо `read`, поэтому длину и долю проверяем ещё раз.
pub fn sober(v: &Value) -> Option<(String, String, Option<f64>)> {
    let name = clip(v["name"].as_str()?);
    (!name.is_empty()).then(|| (name, clip(v["note"].as_str().unwrap_or("")), v["part"].as_f64().map(|p| p.clamp(0.0, 1.0))))
}

/// Передать работающему островку. Код для сценария: 0 передали, 1 островок закрыт, 2 сказано непонятно.
pub fn run(args: &[String]) -> i32 {
    match read(args) {
        Some(v) => !crate::folders::report(&v.to_string()) as i32,
        None => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads() {
        let r = |t: &[&str]| read(&t.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        let v = r(&["Сборка", "40", "шаг 2\nиз 5"]).unwrap();
        assert_eq!((v["name"].as_str(), v["state"].as_str(), v["part"].as_f64(), v["note"].as_str()), (Some("Сборка"), Some("on"), Some(0.4), Some("шаг 2 из 5")));
        assert_eq!(r(&["Сборка", "12,5%"]).unwrap()["part"].as_f64(), Some(0.125));
        assert!(r(&["Сборка"]).unwrap()["part"].is_null());
        assert_eq!(r(&["Сборка", "DONE"]).unwrap()["state"], "done");
        for bad in [&[][..], &["  "], &["а", "101"], &["а", "-1"], &["а", "nan"], &["а", "inf"], &["а", "готово"], &["а", "1", "б", "в"]] {
            assert!(r(bad).is_none(), "{bad:?}");
        }
        assert_eq!(r(&["б".repeat(500).as_str()]).unwrap()["name"].as_str().unwrap().chars().count(), LONG);
    }

    #[test]
    fn strangers() {
        let (name, note, part) = sober(&json!({"name": "а\n".repeat(9000), "note": "\u{7}б", "part": 7.5})).unwrap();
        assert_eq!((name.chars().count(), note.as_str(), part), (LONG, "б", Some(1.0)));
        assert!(sober(&json!({"name": " \t "})).is_none() && sober(&json!({"name": 5})).is_none());
    }
}
