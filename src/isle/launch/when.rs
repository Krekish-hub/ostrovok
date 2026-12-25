//! Время внутри заметки: «позвонить в 18:30», «чай через 20 минут», «завтра в 9 отчёт», «в пятницу в 10:00 созвон».
//! Сомневаемся, время ли это («купить 5 яблок», «размер 9:16»): значит, не время, заметка останется просто заметкой.
//! Все моменты здесь в секундах от 1.1.1970 по часам на стене: «в 18:30» это 18:30 и после перевода часов.
//! Повтор («каждый день в 9») узнаёт `again.rs`, а час для него тоже здесь.
use super::{again, english};
use super::wait::{long, parts};
use crate::bar::when::Moment;
use crate::jot::Again;
use crate::lang::L;

pub const DAY: i64 = 86400;
/// Дальше напоминать не обещаем.
const FAR: i64 = 370 * DAY;

/// С понедельника: «в среду».
pub const WEEK: [L; 7] = [L("в понедельник", "on Monday"), L("во вторник", "on Tuesday"), L("в среду", "on Wednesday"), L("в четверг", "on Thursday"), L("в пятницу", "on Friday"), L("в субботу", "on Saturday"), L("в воскресенье", "on Sunday")];
pub const MONTHS: [L; 12] = [L("января", "January"), L("февраля", "February"), L("марта", "March"), L("апреля", "April"), L("мая", "May"), L("июня", "June"), L("июля", "July"), L("августа", "August"), L("сентября", "September"), L("октября", "October"), L("ноября", "November"), L("декабря", "December")];
/// Длительность говорят и словами: «через два часа».
const NUMS: [(&str, &str); 13] = [
    ("один", "1"), ("одну", "1"), ("два", "2"), ("две", "2"), ("три", "3"), ("четыре", "4"), ("пять", "5"), ("шесть", "6"), ("десять", "10"), ("пятнадцать", "15"), ("двадцать", "20"), ("тридцать", "30"), ("сорок", "40"),
];
/// «на завтра», «до пятницы»: это не день напоминания.
const ABOUT: [&str; 12] = ["на", "до", "за", "с", "со", "к", "ко", "про", "от", "после", "для", "по"];
/// То, что бывает в такое-то время. С остальными словами «в 9» может быть и кабинетом.
const EVENTS: [&str; 22] = [
    "созвон", "встреча", "звонок", "врач", "урок", "отчёт", "отчет", "совещание", "планёрка", "планерка", "тренировка", "завтрак", "обед", "ужин", "поезд", "самолёт", "самолет", "рейс", "кино", "стоматолог", "экзамен", "чай",
];
/// «в 2 раза» и «в 5 классе» временем не бывают даже рядом с «завтра».
const NEVER: [&str; 15] = ["раз", "раза", "лет", "года", "году", "классе", "км", "кг", "руб", "рублей", "экземплярах", "частей", "приёма", "приема", "подхода"];

/// Что поняли: когда напомнить, повторять ли, и что останется от текста, если убрать из него время.
#[derive(Clone, PartialEq, Debug)]
pub struct Told {
    pub at: i64,
    pub again: Option<Again>,
    pub text: String,
}

pub fn secs(t: &Moment) -> i64 {
    t.number() as i64 * DAY + (t.hour * 3600 + t.min * 60 + t.sec) as i64
}

pub fn moment(at: i64) -> Moment {
    let s = at.rem_euclid(DAY) as i32;
    Moment { hour: s / 3600, min: s / 60 % 60, sec: s % 60, ..Moment::from(at.div_euclid(DAY) as i32) }
}

#[derive(Clone)]
pub struct Word {
    pub at: usize,
    pub end: usize,
    /// Маленькими буквами и без точки или запятой в конце.
    pub low: String,
    /// За словом точка или запятая.
    pub stop: bool,
}

fn words(q: &str) -> Vec<Word> {
    let one = |(at, t): (usize, &str)| {
        let bare = t.trim_end_matches([',', '.', ';', ':', '!', '?']);
        Word { at, end: at + t.len(), low: bare.to_lowercase(), stop: bare.len() < t.len() }
    };
    let all = parts(q).into_iter().map(one).collect();
    if english::is(q) { english::turn(all) } else { all }
}

pub fn number(t: &str) -> Option<i32> {
    t.parse().ok().filter(|_| t.len() < 5 && t.bytes().all(|c| c.is_ascii_digit()))
}

/// Часть суток: «утра» и «утром».
fn part(t: &str) -> Option<u8> {
    Some(match t {
        "утра" | "утром" => 0,
        "дня" | "днём" | "днем" => 1,
        "вечера" | "вечером" => 2,
        "ночи" | "ночью" => 3,
        _ => return None,
    })
}

/// Время суток.
#[derive(Clone, Copy)]
struct Clock {
    /// Минуты от полуночи.
    min: i32,
    /// Сколько слов заняло.
    len: usize,
    /// Это точно время: «18:30», «9 утра», «3 часа». Просто «9» ещё нет.
    sure: bool,
    /// Утра или вечера, не сказали.
    vague: bool,
    night: bool,
}

/// `before`: часть суток, которую назвали раньше часа: «вечером в 7».
fn clock(low: &[String], n: usize, before: Option<u8>) -> Option<Clock> {
    let word = |n: usize| low.get(n).map_or("", String::as_str);
    let w = word(n);
    let (mut hour, mut min, mut len, mut sure) = match w {
        "полдень" => return Some(Clock { min: 720, len: 1, sure: true, vague: false, night: false }),
        "полночь" => return Some(Clock { min: 0, len: 1, sure: true, vague: false, night: true }),
        // просто «в час» может быть и частью «километров в час»
        "час" if part(word(n + 1)).is_some() => (1, 0, 1, true),
        _ => match w.split_once([':', '.']) {
            Some((h, m)) if h.len() < 3 && m.len() == 2 => (number(h)?, number(m)?, 1, w.contains(':')),
            Some(_) => return None,
            None if w.len() < 3 => (number(w)?, 0, 1, false),
            None => return None,
        },
    };
    if len == 1 && !w.contains([':', '.']) && matches!(word(n + 1), "ч" | "час" | "часа" | "часов") {
        (len, sure) = (2, true);
        if let Some(m) = number(word(n + 2)).filter(|_| matches!(word(n + 3), "м" | "мин" | "минут" | "минуты" | "минуту")) {
            (len, min) = (4, m);
        }
    }
    let after = part(word(n + len));
    len += after.is_some() as usize;
    let part = after.or(before);
    hour = match part {
        Some(1) if (1..8).contains(&hour) => hour + 12,
        Some(2) if (1..12).contains(&hour) => hour + 12,
        Some(3) if (8..12).contains(&hour) => hour + 12,
        Some(2 | 3) if hour == 12 => 0,
        _ => hour,
    };
    let ok = (0..24).contains(&hour) && (0..60).contains(&min);
    ok.then_some(Clock { min: hour * 60 + min, len, sure: sure || part.is_some(), vague: part.is_none() && (1..12).contains(&hour), night: part == Some(3) || part == Some(2) && hour == 0 })
}

/// Который день: через сколько дней, день недели (и точно ли следующей) или число и месяц.
#[derive(Clone, Copy)]
enum Date {
    Plus(i32),
    Week(usize, bool),
    Day(i32, i32),
}

pub fn weekday(t: &str) -> Option<usize> {
    const ALL: [[&str; 3]; 7] = [["понедельник", "понедельник", "пн"], ["вторник", "вторник", "вт"], ["среду", "среда", "ср"], ["четверг", "четверг", "чт"], ["пятницу", "пятница", "пт"], ["субботу", "суббота", "сб"], ["воскресенье", "воскресенье", "вс"]];
    ALL.iter().position(|w| w.contains(&t))
}

/// День и сколько слов он занял.
fn date(low: &[String], n: usize) -> Option<(Date, usize)> {
    let word = |n: usize| low.get(n).map_or("", String::as_str);
    let w = word(n);
    Some(match w {
        "сегодня" => (Date::Plus(0), 1),
        "завтра" => (Date::Plus(1), 1),
        "послезавтра" => (Date::Plus(2), 1),
        "в" | "во" => {
            let next = word(n + 1).starts_with("следующ");
            let more = (next || matches!(word(n + 1), "эту" | "этот" | "это" | "ближайшую" | "ближайший" | "ближайшее")) as usize;
            (Date::Week(weekday(word(n + 1 + more))?, next), 2 + more)
        }
        "через" => {
            let (many, len) = number(word(n + 1)).map_or((1, 1), |m| (m, 2));
            let one = match word(n + len) {
                "дня" | "дней" if len == 2 => 1,
                "день" if len == 2 => 1,
                "неделю" | "недели" | "недель" => 7,
                _ => return None,
            };
            (Date::Plus(many * one), len + 1)
        }
        _ if number(w).is_some() => (Date::Day(number(w)?, MONTHS.iter().position(|m| m.0 == word(n + 1))? as i32 + 1), 2),
        // 25.12, но не 1.5 и не «в 18.30»
        _ if w.len() == 5 && w.as_bytes()[2] == b'.' && (n == 0 || low[n - 1] != "в") => {
            let (d, m) = w.split_once('.')?;
            (Date::Day(number(d)?, number(m).filter(|m| *m < 13)?), 1)
        }
        // без «в» день недели понятен только вместе с часом: «пт 10:00»
        _ => (Date::Week(weekday(w)?, false), 1),
    })
}

/// None: времени в тексте нет.
pub fn read(q: &str, now: &Moment) -> Option<Told> {
    let w = words(q);
    let mut low: Vec<String> = w.iter().map(|w| w.low.clone()).collect();
    let word = |n: usize| w.get(n).map_or("", |w| w.low.as_str());
    // просят напомнить прямо: тогда «в 9» точно время, а день без часа значит утро
    let said = matches!(word(0), "напомни" | "напомнить" | "напоминание");
    let start = said as usize + (said && word(1) == "мне") as usize;
    for n in 1..low.len() {
        if low[n - 1] == "через" || low[n - 1] == "каждые" {
            if let Some((_, num)) = NUMS.iter().find(|t| t.0 == low[n]) {
                low[n] = num.to_string();
            }
        }
    }
    let again = again::find(&low, start).ok()?;
    let own = |n: usize| again.is_some_and(|a| a.has(n));
    // вчерашнее уже прошло
    if (start..low.len()).any(|n| low[n] == "вчера" || low[n] == "-го" && !own(n)) {
        return None;
    }
    let one = |at: i64, text: String| Told { at, again: None, text };
    let mut cut: Vec<(usize, usize)> = again.iter().map(|a| (a.from, a.end)).collect();
    if let Some(again::Found { what: what @ Again::Every(_), .. }) = again {
        // «каждые 2 часа с 9 до 18», «каждый час в пятницу»: такого не умеем
        let digit = |n: usize| low.get(n).is_some_and(|t| t.starts_with(|c: char| c.is_ascii_digit()));
        let odd = |n: usize| matches!(low[n].as_str(), "в" | "с" | "до" | "после" | "к") && digit(n + 1) || date(&low, n).is_some_and(|d| d.1 > 1 || matches!(d.0, Date::Plus(_)));
        let odd = (start..low.len()).any(|n| !own(n) && odd(n));
        return (!odd).then(|| Told { at: what.next(secs(now)), again: Some(what), text: rest(q, &w, start, &cut) });
    }

    // «через 20 минут»: от этой самой секунды
    if let Some(n) = low.iter().position(|t| t == "через").filter(|n| date(&low, *n).is_none()) {
        let (t, end) = long(&low, n + 1, said)?;
        let odd = matches!(low.get(end).map(String::as_str), Some("после" | "до" | "пик" | "от")) && !w[end - 1].stop;
        let t = t.round() as i64;
        if odd || !(1..=FAR).contains(&t) {
            return None;
        }
        return Some(one(secs(now) + t, rest(q, &w, start, &[(n, end)])));
    }

    let mut day = again.map(|a| (Date::Plus(0), a.from, a.end));
    for n in start..low.len() {
        let Some((d, len)) = date(&low, n) else { continue };
        let end = n + len;
        let bare = clock(&low, end, None).is_some_and(|c| c.sure) || low.get(end).is_some_and(|t| t == "в") && clock(&low, end + 1, None).is_some();
        let short = matches!(d, Date::Week(..)) && len == 1;
        let after = |n: usize| cut.iter().any(|c| c.0 < n && n < c.1);
        if short && !bare || after(n) || own(n) {
            continue;
        }
        // «каждый день до пятницы в 9»
        if again.is_some() {
            return None;
        }
        if n > start && ABOUT.contains(&word(n - 1)) {
            // «перенести на завтра в 9»: не понять, когда напоминать
            if bare {
                return None;
            }
            continue;
        }
        if day.is_some() {
            return None;
        }
        day = Some((d, n, end));
        cut.push((n, end));
    }

    let mut time: Option<Clock> = None;
    let mut n = start;
    while n < low.len() {
        let own = |n: usize| day.is_some_and(|d| d.2 == n);
        let is = low[n] == "в";
        let ahead = if n > start { part(word(n - 1)) } else { None };
        // «по вечерам в 9»: часть суток сказал повтор
        let Some(c) = clock(&low, n + is as usize, if is { ahead.or(again.and_then(|a| a.part)) } else { None }).filter(|_| !cut.iter().any(|c| c.0 <= n && n < c.1)) else {
            n += 1;
            continue;
        };
        let end = n + is as usize + c.len;
        // видео и картинки бывают 9:16, модели 1:43
        let ratio = low[n + is as usize] == "9:16" || !is && !low[n].contains("0:") && low[n].len() < 5 && !low[n].ends_with(['0', '5']);
        let next = low.get(end).map(String::as_str).unwrap_or("");
        let last = end >= low.len() || w[end - 1].stop;
        let verb = ["ть", "ти", "чь", "ься", "тись"].iter().any(|t| next.ends_with(t)) || EVENTS.contains(&next) || english::DEEDS.contains(&next);
        let fits = match () {
            _ if !last && (NEVER.contains(&next) || english::NEVER.contains(&next)) => false,
            _ if is && c.sure => !ratio || said || day.is_some(),
            _ if is => said || day.is_some() || last || verb,
            // без «в» время стоит в самом начале или сразу за днём
            _ => c.sure && low[n].contains(':') && (own(n) || n == start && !last && !ratio || said && n == start),
        };
        if !fits {
            n += 1;
            continue;
        }
        // «в 18:30-19:00», «каждый день в 9 и 21» и два разных времени: решать не нам
        let range = (matches!(next, "-" | "–" | "—") || again.is_some() && next == "и") && low.get(end + 1).is_some_and(|t| t.starts_with(|c: char| c.is_ascii_digit()));
        if range || time.is_some() {
            return None;
        }
        time = Some(c);
        cut.push((n - (is && ahead.is_some()) as usize, end));
        n = end;
    }

    if time.is_none() && said {
        let at = (start..low.len()).find_map(|n| Some((n, part(&low[n]).filter(|_| low[n].ends_with('м')).or(if low[n] == "ночью" { Some(3) } else { None })?)));
        let hour = match at.map(|a| a.1).or(again.and_then(|a| a.part)) {
            Some(1) => 13,
            Some(2) => 19,
            Some(3) => return None,
            None if day.is_none() => return None,
            // «напомни каждый день 3 раза пить воду»
            _ if again.is_some() && low.iter().any(|t| t == "раз" || t == "раза") => return None,
            _ => 9,
        };
        time = Some(Clock { min: hour * 60, len: 0, sure: true, vague: false, night: false });
        cut.extend(at.map(|a| (a.0, a.0 + 1)));
    }
    let today = now.number();
    let c = match time {
        Some(c) => c,
        // «через неделю»: в это же время
        None => match day {
            Some((Date::Plus(n), a, _)) if low[a] == "через" => return Some(one(secs(now) + n as i64 * DAY, rest(q, &w, start, &cut))).filter(|_| n < 366),
            _ => return None,
        },
    };
    if let Some(a) = again {
        let what = match a.what {
            Again::Week(days, _) => Again::Week(days, c.min),
            Again::Month(d, _) => Again::Month(d, c.min),
            every => every,
        };
        return Some(Told { at: what.next(secs(now)), again: Some(what), text: rest(q, &w, start, &cut) });
    }
    let at = |day: i32| day as i64 * DAY + c.min as i64 * 60;
    let (now, when) = (secs(now), day.map(|d| d.0));
    let at = match when {
        // прошло сегодня: значит, завтра
        None => at(today + (at(today) <= now) as i32),
        Some(Date::Plus(0)) if at(today) <= now => match () {
            _ if c.night => at(today + 1),
            _ if c.vague && at(today) + DAY / 2 > now => at(today) + DAY / 2,
            _ => return None,
        },
        Some(Date::Plus(n)) => at(today + n),
        Some(Date::Week(d, next)) => {
            // 1.1.1970 был четверг
            let this = (today + 3).rem_euclid(7);
            let by = if next { 7 - this + d as i32 } else { (d as i32 - this).rem_euclid(7) };
            at(today + by + if at(today + by) <= now { 7 } else { 0 })
        }
        Some(Date::Day(d, m)) => {
            let year = moment(now).year;
            let day = |year| Some(Moment { year, month: m, day: d, ..Default::default() }.number()).filter(|n| (1..13).contains(&m) && Moment::from(*n).day == d);
            day(year).map(at).filter(|t| *t > now).or_else(|| day(year + 1).map(at))?
        }
    };
    (at - now <= FAR).then(|| one(at, rest(q, &w, start, &cut)))
}

/// Текст без слов `cut` и без «напомни мне» в начале.
fn rest(q: &str, w: &[Word], start: usize, cut: &[(usize, usize)]) -> String {
    let gone = |n: usize| n < start || cut.iter().any(|c| c.0 <= n && n < c.1);
    let mut out = String::new();
    let mut last = 0;
    for (_, w) in w.iter().enumerate().filter(|(n, _)| !gone(*n)) {
        // слова, что были слитно, слитно и остаются
        if w.at > last && !out.is_empty() {
            out.push(' ');
        }
        out.push_str(q.get(w.at..w.end).unwrap_or(""));
        last = w.end;
    }
    let ends = [',', '.', ';', ':', '-', '–', '—', ' '];
    let out = out.trim_start_matches(ends).trim_end_matches([',', ';', ':', '-', '–', '—', ' ']);
    // «remind me at 9 to call»
    let out = if start > 0 { out.strip_prefix("to ").unwrap_or(out) } else { out };
    // фраза начиналась с большой буквы: пусть с неё и начинается
    let big = q.chars().next().is_some_and(char::is_uppercase);
    let mut c = out.chars();
    match c.next() {
        Some(a) if big => a.to_uppercase().chain(c).collect(),
        _ => out.to_string(),
    }
}

/// 9:05
pub fn hours(t: &Moment) -> String {
    format!("{}:{:02}", t.hour, t.min)
}

/// «завтра в 9:00»: то же самое поймёт и `read`.
pub fn say(at: i64, now: &Moment) -> String {
    let t = moment(at);
    let days = t.number() - now.number();
    match days {
        0 => f!("сегодня в {}", "today at {}", hours(&t)),
        1 => f!("завтра в {}", "tomorrow at {}", hours(&t)),
        2..=6 => f!("{} в {}", "{} at {}", WEEK[(t.number() + 3).rem_euclid(7) as usize], hours(&t)),
        _ => f!("{} в {}", "{} at {}", t.plain(), hours(&t)),
    }
}

/// Совсем коротко: «18:30», «завтра 9:00», «31 дек 18:00».
pub fn brief(at: i64, now: &Moment) -> String {
    let t = moment(at);
    match t.number() - now.number() {
        0 => hours(&t),
        1 => f!("завтра {}", "tomorrow {}", hours(&t)),
        _ => format!("{} {}", t.short(), hours(&t)),
    }
}

/// То же для прошедшего: «было в 18:30».
pub fn past(at: i64, now: &Moment) -> String {
    let t = moment(at);
    match now.number() - t.number() {
        0 => f!("было в {}", "was at {}", hours(&t)),
        1 => f!("было вчера в {}", "was yesterday at {}", hours(&t)),
        _ => f!("было {} в {}", "was {} at {}", t.plain(), hours(&t)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Четверг, 24 декабря 2026, 14:20:30.
    const NOW: Moment = Moment { year: 2026, month: 12, day: 24, hour: 14, min: 20, sec: 30, ms: 0 };

    fn told(q: &str, now: &Moment) -> Option<(String, String)> {
        read(q, now).filter(|t| t.again.is_none()).map(|t| (format!("{} {}", moment(t.at).short(), hours(&moment(t.at))), t.text))
    }

    /// Те же просьбы по-английски, каким бы ни был язык островка.
    #[test]
    fn english() {
        for (q, at, text) in [
            ("call mom tomorrow at 9", "25 дек 9:00", "call mom"),
            ("Tomorrow at 9am call mom", "25 дек 9:00", "Call mom"),
            ("call mom at 6pm", "24 дек 18:00", "call mom"),
            ("call mom 6:30pm", "24 дек 18:30", "call mom"),
            ("remind me to call mom at 6 p.m.", "24 дек 18:00", "call mom"),
            ("remind me at 18:30 to call mom", "24 дек 18:30", "call mom"),
            ("tea in 20 minutes", "24 дек 14:40", "tea"),
            ("tea in 5min", "24 дек 14:25", "tea"),
            ("in an hour check the oven", "24 дек 15:20", "check the oven"),
            ("in half an hour check the oven", "24 дек 14:50", "check the oven"),
            ("in an hour and a half pick up the parcel", "24 дек 15:50", "pick up the parcel"),
            ("in two hours water the plants", "24 дек 16:20", "water the plants"),
            ("in 1 hour and 15 minutes pie", "24 дек 15:35", "pie"),
            ("in 3 days at 10 dentist", "27 дек 10:00", "dentist"),
            ("in a week pay rent", "31 дек 14:20", "pay rent"),
            ("18:30 call mom", "24 дек 18:30", "call mom"),
            ("lunch at noon tomorrow", "25 дек 12:00", "lunch"),
            ("make a wish at midnight", "25 дек 0:00", "make a wish"),
            ("tomorrow morning at 8 run", "25 дек 8:00", "run"),
            ("dinner tonight at 7", "24 дек 19:00", "dinner"),
            ("dinner at 7 in the evening", "24 дек 19:00", "dinner"),
            ("meeting at 12am tomorrow", "25 дек 0:00", "meeting"),
            ("meeting at 12pm tomorrow", "25 дек 12:00", "meeting"),
            ("on friday at 10:00 meeting", "25 дек 10:00", "meeting"),
            ("meeting friday at 10", "25 дек 10:00", "meeting"),
            ("Fri 10:00 meeting", "25 дек 10:00", "Meeting"),
            ("next friday at 10:00 doctor", "1 янв 10:00", "doctor"),
            ("the day after tomorrow at 12:05 train", "26 дек 12:05", "train"),
            ("march 5 at 9 taxes", "5 мар 9:00", "taxes"),
            ("on March 5th at 9 taxes", "5 мар 9:00", "taxes"),
            ("5th of March at 9 taxes", "5 мар 9:00", "taxes"),
            ("on the 5th of march at 9 taxes", "5 мар 9:00", "taxes"),
            ("remind me tomorrow to buy milk", "25 дек 9:00", "buy milk"),
            ("remind me tomorrow evening to buy milk", "25 дек 19:00", "buy milk"),
            ("remind me on monday to call Ann", "28 дек 9:00", "call Ann"),
        ] {
            assert_eq!(told(q, &NOW), Some((at.into(), text.into())), "{q}");
        }
        // время тут ни при чём, повторов со сроком не умеем, а прошлое уже прошло
        for q in ["buy 5 apples", "size 9:16", "meeting in room 5", "read about the war of 1812", "yesterday at 9 call", "report by friday", "from 9am to 5pm office", "in London", "move the call to tomorrow", "at 5 percent"] {
            assert_eq!(told(q, &NOW), None, "{q}");
        }
    }

    #[test]
    fn asked() {
        for (q, at, text) in [
            ("позвонить в 18:30", "24 дек 18:30", "позвонить"),
            ("чай через 20 минут", "24 дек 14:40", "чай"),
            ("завтра в 9 отчёт", "25 дек 9:00", "отчёт"),
            ("в пятницу в 10:00 созвон", "25 дек 10:00", "созвон"),
            ("через час", "24 дек 15:20", ""),
            ("через полчаса выключить духовку", "24 дек 14:50", "выключить духовку"),
            ("через полтора часа забрать посылку", "24 дек 15:50", "забрать посылку"),
            ("через два часа полить цветы", "24 дек 16:20", "полить цветы"),
            ("Через 1 час 15 минут пирог", "24 дек 15:35", "Пирог"),
            ("чай через 5мин", "24 дек 14:25", "чай"),
            ("через час, чай", "24 дек 15:20", "чай"),
            // прошло сегодня: завтра
            ("позвонить в 9:30", "25 дек 9:30", "позвонить"),
            ("в 14:20 таблетка", "25 дек 14:20", "таблетка"),
            ("в 14:21 таблетка", "24 дек 14:21", "таблетка"),
            ("сдать отчёт в 9", "25 дек 9:00", "сдать отчёт"),
            ("в 18 позвонить маме", "24 дек 18:00", "позвонить маме"),
            ("в 17 созвон с командой", "24 дек 17:00", "созвон с командой"),
            ("18:30 позвонить", "24 дек 18:30", "позвонить"),
            ("завтра 18:30 кино", "25 дек 18:30", "кино"),
            ("Завтра в 18.30 кино", "25 дек 18:30", "Кино"),
            ("Завтра купить молоко в 10", "25 дек 10:00", "Купить молоко"),
            ("купить молоко завтра в 10, хлеб", "25 дек 10:00", "купить молоко хлеб"),
            ("послезавтра в 12:05 поезд", "26 дек 12:05", "поезд"),
            // части суток
            ("в 7 вечера ужин с друзьями", "24 дек 19:00", "ужин с друзьями"),
            ("вечером в 7 ужин", "24 дек 19:00", "ужин"),
            ("завтра утром в 8 пробежка", "25 дек 8:00", "пробежка"),
            ("завтра в 8 утра пробежка", "25 дек 8:00", "пробежка"),
            ("в 3 часа дня врач", "24 дек 15:00", "врач"),
            ("в час дня обед", "25 дек 13:00", "обед"),
            ("в 2 ночи проверить копию", "25 дек 2:00", "проверить копию"),
            ("сегодня в час ночи салют", "25 дек 1:00", "салют"),
            ("сегодня в 9 созвон", "24 дек 21:00", "созвон"),
            ("в полдень обед", "25 дек 12:00", "обед"),
            ("в полночь загадать желание", "25 дек 0:00", "загадать желание"),
            ("в 15 часов 40 минут урок", "24 дек 15:40", "урок"),
            // дни недели: сегодня четверг
            ("в четверг в 18:00 тренировка", "24 дек 18:00", "тренировка"),
            ("в четверг в 10:00 тренировка", "31 дек 10:00", "тренировка"),
            ("во вторник в 10 врач", "29 дек 10:00", "врач"),
            ("пт 10:00 созвон", "25 дек 10:00", "созвон"),
            ("в следующую пятницу в 10:00 врач", "1 янв 10:00", "врач"),
            ("в следующий понедельник в 9 врач", "28 дек 9:00", "врач"),
            ("В субботу забрать ёлку в 11:30", "26 дек 11:30", "Забрать ёлку"),
            // число
            ("31 декабря в 23:00 шампанское", "31 дек 23:00", "шампанское"),
            ("5 января в 10 на лыжи", "5 янв 10:00", "на лыжи"),
            ("30.12 в 12:00 оплатить", "30 дек 12:00", "оплатить"),
            ("через 2 дня в 10:00 полить цветы", "26 дек 10:00", "полить цветы"),
            ("через неделю позвонить в 11", "31 дек 11:00", "позвонить"),
            ("через неделю проверить", "31 дек 14:20", "проверить"),
            // день не о напоминании
            ("в 18:30 приготовить обед на завтра", "24 дек 18:30", "приготовить обед на завтра"),
            // просят прямо
            ("напомни в 18:30 позвонить", "24 дек 18:30", "позвонить"),
            ("Напомни мне через 20 минут чай", "24 дек 14:40", "Чай"),
            ("напомни в 16 ключи", "24 дек 16:00", "ключи"),
            ("напомни через 5 чай", "24 дек 14:25", "чай"),
            ("напомни завтра купить хлеб", "25 дек 9:00", "купить хлеб"),
            ("напомни вечером таблетку", "24 дек 19:00", "таблетку"),
            ("напомни завтра вечером таблетку", "25 дек 19:00", "таблетку"),
            ("напомни 18:30", "24 дек 18:30", ""),
        ] {
            assert_eq!(told(q, &NOW), Some((at.into(), text.into())), "{q}");
        }
    }

    #[test]
    fn silence() {
        for q in [
            "", "в", "через", "завтра", "купить 5 яблок", "размер 9:16", "снять видео 9:16", "видео в 9:16", "9:16 ролик", "купить молоко", "завтра купить молоко", "счёт 2:1", "матч закончился 3:0", "монитор 16:9",
            "в 5 магазинов зайти", "в 2 раза больше", "подъезд в 5 корпусе", "в 15 кабинет", "добавить в 3 приёма", "увеличить в 1.5 раза", "в 25:00", "в 18:75", "в 24:00", "в 100", "в 2027 году",
            "через дорогу", "через 5 м", "через 2 остановки", "через час после еды", "через день пить таблетки", "через", "3 часа", "10 минут", "20 минут чай", "скорость 90 км в час", "два раза в день",
            "вчера в 18:30 звонил", "в 18:30-19:00 созвон", "в 10:00 созвон, в 12:00 обед", "перенести на завтра в 9", "в пятницу созвон", "сегодня в 13:00 созвон",
            "31 декабря купить подарки", "31 февраля в 10:00", "страница 14:30", "купить 25.12", "1:43 модель машины", "напомни", "напомни позвонить", "напомни мне", "напомни в", "до 18:30 сдать", "с 9 до 18", "пт", "сб уборка",
            "через 99999999999 минут", "через 0 минут", "в 18:30:15:20", "напомни ночью", "15-го в 10:00 врач",
        ] {
            assert_eq!(told(q, &NOW), None, "{q}");
        }
    }

    #[test]
    fn midnight() {
        let late = Moment { hour: 23, min: 55, sec: 0, ..NOW };
        assert_eq!(told("чай через 20 минут", &late), Some(("25 дек 0:15".into(), "чай".into())));
        assert_eq!(told("в 0:05 салют", &late), Some(("25 дек 0:05".into(), "салют".into())));
        assert_eq!(told("в 23:55 салют", &late), Some(("25 дек 23:55".into(), "салют".into())), "эта минута уже идёт");
        assert_eq!(told("завтра в 9 отчёт", &late), Some(("25 дек 9:00".into(), "отчёт".into())));
        // конец года и високосный февраль
        let year = Moment { day: 31, ..late };
        assert_eq!(told("завтра в 9 отчёт", &year), Some(("1 янв 9:00".into(), "отчёт".into())));
        assert_eq!(told("29 февраля в 10:00 праздник", &year), None, "в 2027 такого дня нет");
        assert_eq!(told("в пятницу в 10 врач", &year), Some(("1 янв 10:00".into(), "врач".into())));
    }

    /// Что показали человеку, то он может и поправить: слова времени читаются обратно.
    #[test]
    fn back() {
        let now = secs(&NOW);
        for by in [60, 3600, 5 * 3600, DAY, 2 * DAY, 5 * DAY, 6 * DAY, 7 * DAY, 40 * DAY, 300 * DAY] {
            let at = (now + by) / 60 * 60;
            let text = format!("позвонить {}", say(at, &NOW));
            assert_eq!(read(&text, &NOW), Some(Told { at, again: None, text: "позвонить".into() }), "{text}");
        }
        assert_eq!([60, 5 * 3600, DAY, 5 * DAY, 9 * DAY].map(|by| say(now + by, &NOW)), ["сегодня в 14:21", "сегодня в 19:20", "завтра в 14:20", "во вторник в 14:20", "2 января в 14:20"]);
        assert_eq!([60, DAY, 3 * DAY].map(|by| past(now - by, &NOW)), ["было в 14:19", "было вчера в 14:20", "было 21 декабря в 14:20"]);
        assert_eq!((moment(now), secs(&moment(now))), (NOW, now));
    }

    /// Паника гасит весь островок, а её слова попадают в отчёт: странный текст разбираем молча.
    #[test]
    fn odd() {
        for q in ["каждый", "каждые 2", "каждые 99999999999 часов", "каждое 31", "по", "вт и", "пн,ср, в 9", "каждый İ в 9", "в каждую ß", "ежемесячно", "0 числа каждого месяца", "1-", "-го", "напомни каждый", "напомни каждый день в 99", "😀 в 18:30 😀", "ß в 5", "İ через 5 минут İ", "в :", "в ::", "::", "в 1:", "в .:", "через .", "через 1.2.3 часа", "25.12", "99.99 в 10", "é.12 в 1", "в 18:30", "в\u{a0}18:30", "напомни \u{202e}в 5", "00.00 в 0"] {
            let _ = read(q, &NOW);
            for (n, _) in q.char_indices() {
                let _ = read(&q[..n], &NOW);
                let _ = read(&q[n..], &NOW);
            }
        }
        assert_eq!(told("😀 в 18:30 салют 😀", &NOW), Some(("24 дек 18:30".into(), "😀 салют 😀".into())));
    }
}
