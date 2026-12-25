//! Таймер словами: «таймер 10», «10 мин», «таймер 1:30», «таймер 90 сек пицца», «полчаса».
use crate::lang::{plural, L};

/// Больше суток таймер островка не считает.
const MOST: f64 = 86400.0;

#[derive(Clone, PartialEq, Debug)]
pub struct Wait {
    pub secs: u32,
    /// Для чего он, если сказали.
    pub name: String,
}

/// Строка по кускам: числа (вместе с двоеточиями и запятой) и слова. Где кусок начинается.
pub fn parts(q: &str) -> Vec<(usize, &str)> {
    let mut out: Vec<(usize, &str)> = Vec::new();
    let mut kind = 0;
    for (n, c) in q.char_indices() {
        let end = n + c.len_utf8();
        let new = if c.is_whitespace() { 0 } else if c.is_ascii_digit() || kind == 1 && ".,:".contains(c) { 1 } else { 2 };
        if new != 0 {
            match out.last_mut() {
                Some(p) if new == kind => p.1 = &q[p.0..end],
                _ => out.push((n, &q[n..end])),
            }
        }
        kind = new;
    }
    out
}

/// Сколько секунд в единице. `bare`: можно ли писать одной буквой «м» и «с».
pub fn unit(w: &str, bare: bool) -> Option<f64> {
    match w.trim_end_matches('.') {
        "м" | "m" if bare => Some(60.0),
        "с" | "s" if bare => Some(1.0),
        "м" | "m" | "с" | "s" => None,
        "мин" | "минута" | "минуту" | "минуты" | "минут" | "минутка" | "минутку" | "минутки" | "минуток" | "min" | "mins" | "minute" | "minutes" => Some(60.0),
        "сек" | "секунда" | "секунду" | "секунды" | "секунд" | "sec" | "secs" | "second" | "seconds" => Some(1.0),
        "ч" | "h" | "час" | "часа" | "часов" | "hour" | "hours" => Some(3600.0),
        _ => None,
    }
}

/// «1:30» это минуты и секунды, как на самом таймере, «1:30:00» с часами.
fn clock(t: &str) -> Option<f64> {
    let p: Vec<&str> = t.split(':').collect();
    let ok = (2..=3).contains(&p.len()) && (1..=3).contains(&p[0].len()) && p[1..].iter().all(|p| p.len() == 2);
    let n = p.iter().map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<_>>>().filter(|n| ok && n[1..].iter().all(|n| *n < 60))?;
    Some(n.into_iter().fold(0.0, |all, n| all * 60.0 + n as f64))
}

/// Длительность, которая начинается со слова номер `n`: сколько секунд и какое слово идёт за ней. Слова маленькими буквами.
/// `said`: о времени просили прямо, поэтому можно и «м» одной буквой, и просто число минут.
pub fn long(low: &[String], mut n: usize, said: bool) -> Option<(f64, usize)> {
    let word = |n: usize| low.get(n).map(String::as_str);
    let (mut all, mut any, mut last) = (0.0, false, f64::MAX);
    while let Some(w) = word(n) {
        let one = match w {
            "полчаса" => Some((1800.0, 60.0, 1)),
            "полтора" | "полторы" => word(n + 1).and_then(|w| unit(w, said)).map(|k| (1.5 * k, k, 2)),
            // «half an hour», «an hour», «an hour and a half»
            "half" => {
                let by = 1 + matches!(word(n + 1), Some("a" | "an")) as usize;
                word(n + by).and_then(|w| unit(w, false)).map(|k| (0.5 * k, k / 60.0, by + 1))
            }
            "a" | "an" => word(n + 1).and_then(|w| unit(w, false)).map(|k| (k, k, 2)),
            "and" if any && word(n + 1) == Some("a") && word(n + 2) == Some("half") => Some((0.5 * last, last / 60.0, 3)),
            "и" | "and" if any && word(n + 1).is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit())) => {
                n += 1;
                continue;
            }
            // «час», «минуту»: одна
            "час" | "минута" | "минуту" | "минутка" | "минутку" => unit(w, said).map(|k| (k, k, 1)),
            w if w.contains(':') && said && !any => clock(w).map(|t| (t, 0.0, 1)),
            w if w.starts_with(|c: char| c.is_ascii_digit()) => {
                let v: Option<f64> = w.replace(',', ".").parse().ok();
                // «2 and a half hours»
                let half = [1, 2, 3].map(|by| word(n + by)) == [Some("and"), Some("a"), Some("half")];
                if let (true, Some(v), Some(k)) = (half, v, word(n + 4).and_then(|w| unit(w, false))) {
                    (all, any, last, n) = (all + (v + 0.5) * k, true, k / 60.0, n + 5);
                    continue;
                }
                match (v, word(n + 1).and_then(|w| unit(w, said || any))) {
                    (Some(v), Some(k)) => Some((v * k, k, 2)),
                    // просто число после слова «таймер»: минуты
                    (Some(v), None) if said && !any => Some((v * 60.0, 0.0, 1)),
                    _ => None,
                }
            }
            _ => None,
        };
        // сначала часы, потом минуты, потом секунды: иначе это уже не время
        let Some((t, k, long)) = one.filter(|o| o.1 < last) else { break };
        (all, any, last, n) = (all + t, true, k, n + long);
        if k == 0.0 {
            break;
        }
    }
    any.then_some((all, n))
}

/// None: это не просьба о таймере.
pub fn read(q: &str) -> Option<Wait> {
    let q = q.trim();
    if q.chars().count() > 80 {
        return None;
    }
    let p = parts(q);
    let low: Vec<String> = p.iter().map(|p| p.1.to_lowercase()).collect();
    let word = |n: usize| low.get(n).map(String::as_str);
    // «set a timer for 5 minutes»
    let set = matches!(word(0), Some("set" | "start")) as usize;
    let set = set + (set == 1 && word(1) == Some("a")) as usize;
    let mut n = if set > 0 && word(set) == Some("timer") { set } else { matches!(word(0), Some("поставь" | "поставить" | "засеки" | "заведи")) as usize };
    let said = n > 0 || matches!(word(0), Some("таймер" | "timer"));
    n += matches!(word(n), Some("таймер" | "timer")) as usize;
    n += (said && matches!(word(n), Some("на" | "for"))) as usize;
    let (all, n) = long(&low, n, said)?;
    let name = p.get(n).map_or("", |p| q[p.0..].trim());
    // «5 min timer»
    let name = if !said && name.eq_ignore_ascii_case("timer") { "" } else { name };
    let all = all.round();
    if !said && !name.is_empty() || !(1.0..=MOST).contains(&all) {
        return None;
    }
    let mut short: String = name.chars().take(24).collect();
    if name.chars().count() > 24 {
        short = short.trim_end().to_string() + "…";
    }
    Some(Wait { secs: all as u32, name: short })
}

/// «1 час 30 минут»: на сколько ставим.
pub fn say(secs: u32) -> String {
    const WORDS: [[L; 3]; 3] = [[L("час", "hour"), L("часа", "hours"), L("часов", "hours")], [L("минуту", "minute"), L("минуты", "minutes"), L("минут", "minutes")], [L("секунду", "second"), L("секунды", "seconds"), L("секунд", "seconds")]];
    let list = [secs / 3600, secs % 3600 / 60, secs % 60];
    list.iter().zip(WORDS).filter(|(n, _)| **n > 0).map(|(n, w)| format!("{n}\u{a0}{}", w[plural(*n as u64)])).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asked() {
        for (q, secs, name) in [
            ("таймер 10", 600, ""), ("10 мин", 600, ""), ("10мин", 600, ""), ("таймер 1:30", 90, ""), ("таймер 90 сек пицца", 90, "пицца"), ("час", 3600, ""), ("полчаса", 1800, ""), ("таймер час", 3600, ""),
            ("Таймер на 10 минут", 600, ""), ("таймер 1 час 20 минут", 4800, ""), ("1 ч 20 м", 4800, ""), ("1ч20м", 4800, ""), ("полтора часа", 5400, ""), ("1,5 часа", 5400, ""), ("2.5 мин", 150, ""), ("таймер 1:30:00", 5400, ""),
            ("таймер 5м", 300, ""), ("таймер 30с", 30, ""), ("90 секунд", 90, ""), ("таймер 10 Чай с мятой", 600, "Чай с мятой"), ("таймер 10 мин 2 яйца", 600, "2 яйца"), ("час и 5 минут", 3900, ""), ("timer 5 min", 300, ""),
            ("таймер на час спорт", 3600, "спорт"), ("поставь таймер на 3 минуты", 180, ""), ("2 ч", 7200, ""), ("24 часа", 86400, ""), ("минуту", 60, ""), ("таймер 7 очень длинное имя для этого таймера", 420, "очень длинное имя для эт…"),
        ] {
            assert_eq!(read(q), Some(Wait { secs, name: name.into() }), "{q}");
        }
    }

    #[test]
    fn english() {
        for (q, secs, name) in [
            ("timer 5 min", 300, ""), ("timer for 5 minutes", 300, ""), ("5 minutes", 300, ""), ("5 min timer", 300, ""), ("5 minute timer", 300, ""), ("set a timer for 10 minutes", 600, ""), ("start timer 10", 600, ""), ("half an hour", 1800, ""),
            ("an hour", 3600, ""), ("timer an hour and a half", 5400, ""), ("2 and a half hours", 9000, ""), ("1 hour and 20 minutes", 4800, ""), ("timer 1h20m", 4800, ""), ("timer 90 sec Pizza", 90, "Pizza"), ("timer for half an hour tea", 1800, "tea"),
        ] {
            assert_eq!(read(q), Some(Wait { secs, name: name.into() }), "{q}");
        }
        for q in ["timer", "set 5", "start 10", "half life", "a minute to midnight", "an", "half", "10 min in hours", "rush hour"] {
            assert_eq!(read(q), None, "{q}");
        }
        assert_eq!(crate::lang::english(|| say(5461)).replace('\u{a0}', " "), "1 hour 31 minutes 1 second");
    }

    #[test]
    fn silence() {
        for q in [
            "", "таймер", "таймер на", "10", "1:30", "5 м", "30 с", "таймер 0", "таймер 0 мин", "25 часов", "таймер 100000", "таймер пицца", "3 часа в минутах", "10 мин в часах", "часы", "час пик", "таймер 1:75", "таймер 1:2:3:4",
            "минутка славы", "таймер 1::2", "10 минутных", "и", "и 5", "таймер -5", "привет 10 мин", "10 мин пицца", "таймер 99999999999999999999",
        ] {
            assert_eq!(read(q), None, "{q}");
        }
    }

    #[test]
    fn saying() {
        assert_eq!([60, 90, 600, 3600, 5400, 86400, 1260, 1].map(say).map(|s| s.replace('\u{a0}', " ")), ["1 минуту", "1 минуту 30 секунд", "10 минут", "1 час", "1 час 30 минут", "24 часа", "21 минуту", "1 секунду"]);
    }
}
