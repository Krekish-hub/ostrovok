//! Английская заметка о времени: «call mom tomorrow at 9», «pills every weekday at 8pm». Слова меняем на русские
//! той же роли, места в тексте остаются свои, а читает их всё тот же разбор из `when.rs` и `again.rs`.
use super::when::{number, Word};

const DAYS: [(&str, &str, &str, &str, &str); 7] = [
    // целиком, коротко, «понедельник», «пн», «понедельникам»
    ("monday", "mon", "понедельник", "пн", "понедельникам"),
    ("tuesday", "tue", "вторник", "вт", "вторникам"),
    ("wednesday", "wed", "среду", "ср", "средам"),
    ("thursday", "thu", "четверг", "чт", "четвергам"),
    ("friday", "fri", "пятницу", "пт", "пятницам"),
    ("saturday", "sat", "субботу", "сб", "субботам"),
    ("sunday", "sun", "воскресенье", "вс", "воскресеньям"),
];
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const NUMS: [(&str, &str); 14] = [
    ("one", "1"), ("two", "2"), ("three", "3"), ("four", "4"), ("five", "5"), ("six", "6"), ("seven", "7"), ("eight", "8"), ("nine", "9"), ("ten", "10"), ("eleven", "11"), ("twelve", "12"), ("fifteen", "15"), ("twenty", "20"),
];
/// Слова, рядом с которыми «at 9» точно о времени.
pub const DEEDS: [&str; 36] = [
    "call", "meet", "meeting", "buy", "take", "send", "check", "pick", "go", "doctor", "dentist", "lunch", "dinner", "breakfast", "train", "flight", "write", "pay", "book", "ask", "finish", "start", "read", "visit", "clean", "walk",
    "feed", "drink", "turn", "bring", "prepare", "order", "submit", "tea", "class", "movie",
];
/// «at 5 percent» и «at 2 places» временем не бывают.
pub const NEVER: [&str; 12] = ["times", "people", "years", "km", "kg", "miles", "dollars", "percent", "places", "different", "of", "mph"];

/// Русских букв нет ни одной, а латинские есть.
pub fn is(q: &str) -> bool {
    q.contains(|c: char| c.is_ascii_alphabetic()) && !q.contains(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'))
}

/// Число цифрами или словом.
fn digits(t: &str) -> Option<String> {
    number(t).map(|n| n.to_string()).or_else(|| NUMS.iter().find(|n| n.0 == t).map(|n| n.1.into()))
}

fn day(t: &str) -> Option<(usize, bool)> {
    let short = |t: &str| DAYS.iter().position(|d| t == d.1).or_else(|| ["tues", "thur", "thurs"].iter().position(|w| *w == t).map(|n| [1, 3, 3][n]));
    DAYS.iter().position(|d| t == d.0).map(|n| (n, true)).or_else(|| short(t).map(|n| (n, false)))
}

/// «mondays»
fn often(t: &str) -> Option<usize> {
    t.strip_suffix('s').and_then(|t| DAYS.iter().position(|d| t == d.0))
}

fn month(t: &str) -> Option<&'static str> {
    let n = MONTHS.iter().position(|m| *m == t || t.len() == 3 && m.starts_with(t) || t == "sept" && *m == "september")?;
    Some(super::when::MONTHS[n].0)
}

/// Час, у которого сказали «am» или «pm».
fn half(hour: &str, tail: &str) -> Option<&'static str> {
    let h = number(hour.split([':', '.']).next()?).filter(|h| (1..=12).contains(h))?;
    match tail {
        "am" | "a.m" => Some(if h == 12 { "ночи" } else { "утра" }),
        "pm" | "p.m" => Some(if h == 12 { "дня" } else { "вечера" }),
        _ => None,
    }
}

fn part(t: &str) -> Option<&'static str> {
    Some(match t {
        "morning" => "утром",
        "afternoon" => "днём",
        "evening" | "night" => "вечером",
        _ => return None,
    })
}

/// Сколько слов взяли и чем заменили. None: слово оставляем как есть.
fn one(low: &[&str], n: usize, was: &str) -> Option<(usize, Vec<String>)> {
    let word = |by: usize| low.get(n + by).copied().unwrap_or("");
    let out = |len: usize, t: &[&str]| Some((len, t.iter().map(|t| t.to_string()).collect::<Vec<_>>()));
    let the = |by: usize| by + (word(by) == "the") as usize;
    // «15th»: слово и хвост стоят отдельно
    let nth = |by: usize| number(word(by)).filter(|_| matches!(word(by + 1), "st" | "nd" | "rd" | "th")).map(|d| d.to_string());
    // «of the month», «of every month» после числа
    let tail = |by: usize| if word(by) == "of" && matches!(word(by + 1), "the" | "each" | "every") && word(by + 2) == "month" { by + 3 } else { by };
    let clock = |t: &str| t.starts_with(|c: char| c.is_ascii_digit());
    let w = word(0);
    if n == 0 {
        let len = |by| by + (word(by) == "to") as usize;
        match w {
            "remind" if word(1) == "me" => return out(len(2), &["напомни", "мне"]),
            "remind" => return out(len(1), &["напомни"]),
            "reminder" => return out(len(1), &["напоминание"]),
            _ => {}
        }
    }
    let each = matches!(w, "every" | "each");
    match w {
        "tomorrow" | "tmrw" => out(1, &["завтра"]),
        "today" => out(1, &["сегодня"]),
        "tonight" => out(1, &["сегодня", "вечером"]),
        "yesterday" => out(1, &["вчера"]),
        "the" if low[n + 1..].starts_with(&["day", "after", "tomorrow"]) => out(4, &["послезавтра"]),
        "day" if low[n + 1..].starts_with(&["after", "tomorrow"]) => out(3, &["послезавтра"]),
        "in" if word(1) == "the" && matches!(word(2), "morning" | "afternoon" | "evening") => out(3, &[part(word(2))?]),
        "this" if matches!(word(1), "morning" | "afternoon" | "evening") => out(2, &["сегодня", part(word(1))?]),
        // «tomorrow morning», но не «good morning»
        "morning" | "afternoon" | "evening" | "night" if matches!(was, "завтра" | "послезавтра" | "сегодня") || day(low.get(n.wrapping_sub(1)).copied().unwrap_or("")).is_some() => out(1, &[part(w)?]),
        "at" if word(1) == "night" => out(2, &["ночью"]),
        "in" => {
            let count = if matches!(word(1), "a" | "an") { Some("1".into()) } else { digits(word(1)).or_else(|| clock(word(1)).then(|| word(1).into())) };
            match (count, word(2)) {
                (Some(c), "day" | "days") => Some((3, vec!["через".into(), c, "дней".into()])),
                (Some(c), "week" | "weeks") => Some((3, vec!["через".into(), c, "недель".into()])),
                (Some(_), t) if matches!(word(1), "a" | "an") && super::wait::unit(t, false).is_some() => out(1, &["через"]),
                (Some(c), t) if super::wait::unit(t, true).is_some() || t == "and" && word(4) == "half" => Some((2, vec!["через".into(), c])),
                (None, _) if word(1) == "half" && (super::wait::unit(word(2), false).is_some() || super::wait::unit(word(3), false).is_some()) => out(1, &["через"]),
                _ => None,
            }
        }
        "at" | "@" if matches!(word(1), "noon" | "midday" | "midnight") => out(2, &["в", if word(1) == "midnight" { "полночь" } else { "полдень" }]),
        "at" | "@" if clock(word(1)) => out(1, &["в"]),
        "at" if digits(word(1)).is_some() => Some((2, vec!["в".into(), digits(word(1))?])),
        "am" | "pm" | "a.m" | "p.m" if n > 0 => half(low[n - 1], w).and_then(|t| out(1, &[t])),
        "o'clock" | "o’clock" if n > 0 && number(low[n - 1]).is_some() => out(1, &["часов"]),
        "daily" | "everyday" => out(1, &["ежедневно"]),
        "hourly" => out(1, &["ежечасно"]),
        "monthly" if word(1) == "on" && nth(the(2)).is_some() => Some((the(2) + 2, vec!["ежемесячно".into(), nth(the(2))?, "числа".into()])),
        "weekly" | "monthly" | "yearly" | "annually" => out(1, &["ежегодно"]),
        "weekdays" | "workdays" => out(1, &["по", "будням"]),
        "weekends" => out(1, &["по", "выходным"]),
        "on" if matches!(word(1), "weekdays" | "workdays") => out(2, &["по", "будням"]),
        "on" if word(1) == "weekends" => out(2, &["по", "выходным"]),
        "last" if word(1) == "day" && tail(2) > 2 && word(3) != "the" => out(5, &["каждое", "последнее", "число"]),
        _ if each => match word(1) {
            "day" => out(2, &["каждый", "день"]),
            "morning" => out(2, &["каждое", "утро"]),
            "evening" | "night" => out(2, &["каждый", "вечер"]),
            "weekday" | "workday" => out(2, &["каждые", "будни"]),
            "working" | "business" if word(2) == "day" => out(3, &["каждые", "будни"]),
            "weekend" => out(2, &["каждые", "выходные"]),
            "week" if word(2) == "on" && day(word(3)).is_some() => out(3, &["каждый"]),
            "hour" => out(2, &["каждый", "час"]),
            "half" if word(2) == "hour" => out(3, &["каждые", "полчаса"]),
            "half" if matches!(word(2), "an" | "a") && word(3) == "hour" => out(4, &["каждые", "полчаса"]),
            "month" if word(2) == "on" && nth(the(3)).is_some() => Some((the(3) + 2, vec!["каждый".into(), "месяц".into(), nth(the(3))?, "числа".into()])),
            "month" if word(2) == "on" && word(the(3)) == "last" && word(the(3) + 1) == "day" => out(the(3) + 2, &["каждое", "последнее", "число"]),
            _ if nth(1).is_some() => {
                // «every 2nd day» это через день, такого не умеем
                let odd = matches!(word(3), "day" | "week" | "weekend" | "month" | "hour" | "minute") || day(word(3)).is_some();
                if odd { out(1, &["каждый"]) } else { Some((tail(3), vec!["каждое".into(), nth(1)?, "число".into()])) }
            }
            t if digits(t).is_some() => Some((2, vec!["каждые".into(), digits(t)?])),
            _ => out(1, &["каждый"]),
        },
        "except" | "excluding" => out(1, &["кроме"]),
        "until" | "till" | "from" | "since" | "starting" | "through" => match day(word(1)) {
            // «every day until friday»: сроков у повтора нет, разбор узнаёт их по «до пятницы»
            Some(_) => out(2, &["до", "пятницы"]),
            None => out(1, &["до"]),
        },
        "before" | "after" => out(1, &["после"]),
        "by" | "for" | "about" => out(1, &["для"]),
        "and" | "&" if clock(word(1)) || day(word(1)).is_some() || often(word(1)).is_some() => out(1, &["и"]),
        "to" if clock(word(1)) && low.get(n.wrapping_sub(1)).is_some_and(|t| clock(t) || matches!(*t, "am" | "pm")) => out(1, &["–"]),
        "on" | "this" | "next" if [1, 2].iter().any(|by| day(word(*by)).is_some()) && (day(word(1)).is_some() || w == "on" && matches!(word(1), "this" | "next")) => {
            let by = if day(word(1)).is_some() { 1 } else { 2 };
            let name = DAYS[day(word(by))?.0].2;
            if low[n..n + by].contains(&"next") { out(by + 1, &["в", "следующий", name]) } else { out(by + 1, &["в", name]) }
        }
        "on" if word(1) == "the" && nth(2).is_some() => ordinal(low, n + 2).map(|(end, t)| (end - n, t)),
        "on" if often(word(1)).is_some() => out(2, &["по", DAYS[often(word(1))?].4]),
        "the" if nth(1).is_some() => ordinal(low, n + 1).map(|(end, t)| (end - n, t)),
        // «on march 5» и «on 5th of march»: предлог уходит вместе с числом
        "on" if month(word(1)).or(month(word(2))).or(month(word(4))).is_some() && (number(word(1)).is_some() || number(word(2)).is_some()) => one(low, n + 1, "в").map(|(len, t)| (len + 1, t)),
        _ if often(w).is_some() => {
            let name = DAYS[often(w)?].4;
            // «mondays and thursdays»: второе «по» не нужно
            if was == "и" || DAYS.iter().any(|d| d.4 == was) { out(1, &[name]) } else { out(1, &["по", name]) }
        }
        _ if day(w).is_some() => {
            let (d, full) = day(w)?;
            // в списке после «every» и коротко предлог ни к чему, а «friday» значит «on friday»
            let list = was.starts_with("кажд") || was == "и" || DAYS.iter().any(|d| d.2 == was || d.3 == was);
            if !full { out(1, &[DAYS[d].3]) } else if list { out(1, &[DAYS[d].2]) } else { out(1, &["в", DAYS[d].2]) }
        }
        // «mon-fri», «mon,wed,fri»
        _ if w.contains(['-', '–', '—', ',']) && w.split(['-', '–', '—', ',']).all(|t| day(t).is_some()) => {
            let sign = if w.contains(',') { "," } else { "-" };
            let list: Vec<&str> = w.split(['-', '–', '—', ',']).filter_map(|t| Some(DAYS[day(t)?.0].3)).collect();
            Some((1, vec![list.join(sign)]))
        }
        _ if nth(0).is_some() => ordinal(low, n).map(|(end, t)| (end - n, t)),
        // «march 5», «march 5th», «5 march»
        _ if month(w).is_some() && number(word(1)).is_some_and(|d| (1..32).contains(&d)) => Some((2 + nth(1).is_some() as usize, vec![word(1).into(), month(w)?.into()])),
        _ if number(w).is_some() && month(word(1)).is_some() => Some((2, vec![w.into(), month(word(1))?.into()])),
        // «tomorrow 9am»: здесь «at» просто пропустили
        _ if clock(w) && half(w, word(1)).is_some() && !matches!(was, "в" | "до" | "после" | "для" | "-" | "–" | "—" | "и") => out(1, &["в", w]),
        _ => None,
    }
}

/// «5th of march», «15th of every month». Первым в ответе место, где кончилось.
fn ordinal(low: &[&str], n: usize) -> Option<(usize, Vec<String>)> {
    let word = |n: usize| low.get(n).copied().unwrap_or("");
    let d = word(n).to_string();
    let of = n + 2 + (word(n + 2) == "of") as usize;
    if let Some(m) = month(word(of)) {
        return Some((of + 1, vec![d, m.into()]));
    }
    if word(n + 2) == "of" && matches!(word(n + 3), "each" | "every") && word(n + 4) == "month" {
        return Some((n + 5, vec![d, "числа".into(), "каждого".into(), "месяца".into()]));
    }
    None
}

/// Те же слова по-русски.
pub fn turn(all: Vec<Word>) -> Vec<Word> {
    let own: Vec<String> = all.iter().map(|w| w.low.clone()).collect();
    let low: Vec<&str> = own.iter().map(String::as_str).collect();
    let mut out: Vec<Word> = Vec::new();
    let mut n = 0;
    while n < all.len() {
        let was = out.last().map_or("", |w| w.low.as_str()).to_string();
        let Some((len, say)) = one(&low, n, &was) else {
            out.push(all[n].clone());
            n += 1;
            continue;
        };
        let last = (n + len).min(all.len());
        let (from, to, stop) = (all[n].at, all[last - 1].end, all[last - 1].stop);
        let many = say.len();
        // одно к одному: у каждого своё место. Иначе всё место у последнего, а остальные пустые
        for (k, t) in say.into_iter().enumerate() {
            let (at, end) = if many == last - n { (all[n + k].at, all[n + k].end) } else if k + 1 == many { (from, to) } else { (from, from) };
            out.push(Word { at, end, low: t, stop: stop && k + 1 == many });
        }
        n = last;
    }
    out
}
