//! Повтор словами: «каждый день», «по будням», «вт и чт», «каждое 15 число», «каждые 2 часа». Час суток понимает `when.rs`.
//! Сомневаемся («каждый из нас», «по средам обитания»): не повтор, лучше оставить обычную заметку.
use super::wait::long;
use super::when::{hours, moment, number, say as once, weekday, MONTHS, WEEK};
use crate::bar::when::Moment;
use crate::jot::{Again, WORK};
use crate::lang::{en, plural, L};

const ALL: u8 = 0b111_1111;
const REST: u8 = 0b110_0000;

const BY: [&str; 7] = ["понедельникам", "вторникам", "средам", "четвергам", "пятницам", "субботам", "воскресеньям"];
const EACH: [L; 7] = [L("каждый понедельник", "every Monday"), L("каждый вторник", "every Tuesday"), L("каждую среду", "every Wednesday"), L("каждый четверг", "every Thursday"), L("каждую пятницу", "every Friday"), L("каждую субботу", "every Saturday"), L("каждое воскресенье", "every Sunday")];
const SHORT: [L; 7] = [L("пн", "Mon"), L("вт", "Tue"), L("ср", "Wed"), L("чт", "Thu"), L("пт", "Fri"), L("сб", "Sat"), L("вс", "Sun")];
const OF: [&str; 11] = ["понедельника", "вторника", "среды", "четверга", "пятницы", "субботы", "воскресенья", "выходных", "конца", "начала", "нового"];
/// «каждый день рождения», «каждый час пик», «каждый час на счету», «по средам обитания»: о повторе здесь ни слова.
fn odd(last: &str, next: &str) -> bool {
    match last {
        "день" => next.starts_with("рожд") || matches!(next, "победы" | "недели" | "города"),
        "час" => matches!(next, "пик" | "на" | "дорог"),
        "среду" | "средам" => ["обитан", "разработ", "программ", "выполнен"].iter().any(|t| next.starts_with(t)),
        _ => false,
    }
}

/// Что повторяется (минуты суток ещё нет), утром или вечером, и какие слова это сказали.
#[derive(Clone, Copy)]
pub struct Found {
    pub what: Again,
    pub part: Option<u8>,
    pub from: usize,
    pub end: usize,
}

impl Found {
    pub fn has(&self, n: usize) -> bool {
        (self.from..self.end).contains(&n)
    }
}

/// Повтор в словах маленькими буквами, начиная со `start`. Err: слова о повторе есть, но такого мы не умеем.
pub fn find(low: &[String], start: usize) -> Result<Option<Found>, ()> {
    let mut found = None;
    let mut n = start;
    while n < low.len() {
        let Some(f) = one(low, n, start)? else {
            n += 1;
            continue;
        };
        // «каждый день, кроме пятницы» и два повтора сразу
        if found.is_some() || low.iter().any(|t| matches!(t.as_str(), "кроме" | "исключая" | "через")) {
            return Err(());
        }
        n = f.end;
        found = Some(f);
    }
    // «каждый день до пятницы», «с понедельника каждый день»: сроков у повтора нет
    let limit = |w: &[String]| matches!(w[0].as_str(), "до" | "с" | "со" | "по") && OF.contains(&w[1].as_str());
    if found.is_some() && low.windows(2).any(limit) { Err(()) } else { Ok(found) }
}

fn one(low: &[String], n: usize, start: usize) -> Result<Option<Found>, ()> {
    let word = |n: usize| low.get(n).map_or("", String::as_str);
    let before = if n > start { word(n - 1) } else { "" };
    // «меню на каждый день» никому ни о чём не напоминает
    let about = matches!(before, "на" | "до" | "за" | "с" | "со" | "к" | "ко" | "про" | "от" | "после" | "для");
    let yes = |what, part, end| if about || odd(word(end - 1), word(end)) { Err(()) } else { Ok(Some(Found { what, part, from: n - matches!(before, "в" | "во") as usize, end })) };
    let week = |days, end| yes(Again::Week(days, 0), None, end);
    let next = word(n + 1);
    match word(n) {
        "ежедневно" => week(ALL, n + 1),
        "ежечасно" => yes(Again::Every(60), None, n + 1),
        "ежемесячно" => date(low, n + 1).map_or(Err(()), |(d, end)| yes(Again::Month(d, 0), None, end)),
        "по" => {
            let (days, part, end) = match next {
                "будням" => (WORK, None, n + 2),
                "будним" | "рабочим" if word(n + 2) == "дням" => (WORK, None, n + 3),
                "выходным" => (REST, None, n + 2 + (word(n + 2) == "дням") as usize),
                "утрам" => (ALL, Some(0), n + 2),
                "вечерам" => (ALL, Some(2), n + 2),
                _ => match days(low, n + 1, |t| BY.iter().position(|w| *w == t).map(|d| 1 << d)) {
                    Some((d, end)) => (d, None, end),
                    None => return Ok(None),
                },
            };
            // просто предлог: «лекция по средам обитания в 18:00» остаётся разовой
            Ok(yes(Again::Week(days, 0), part, end).unwrap_or(None))
        }
        "каждый" | "каждую" | "каждое" | "каждые" | "каждого" => match next {
            "день" => week(ALL, n + 2),
            "утро" => yes(Again::Week(ALL, 0), Some(0), n + 2),
            "вечер" => yes(Again::Week(ALL, 0), Some(2), n + 2),
            "будний" | "рабочий" if word(n + 2) == "день" => week(WORK, n + 3),
            "будни" => week(WORK, n + 2),
            "выходные" => week(REST, n + 2),
            "выходной" => week(REST, n + 2 + (word(n + 2) == "день") as usize),
            "месяц" | "месяца" => date(low, n + 2).map_or(Err(()), |(d, end)| yes(Again::Month(d, 0), None, end)),
            "последнее" if word(n + 2) == "число" => yes(Again::Month(31, 0), None, n + 3 + (word(n + 3) == "месяца") as usize),
            // «каждый час 10 минут зарядки»: минуты уже о другом
            "час" => yes(Again::Every(60), None, n + 2),
            _ => {
                if let Some((d, end)) = days(low, n + 1, |t| weekday(t).map(|d| 1 << d)) {
                    return week(d, end);
                }
                if let Some((d, end)) = date(low, n + 1) {
                    return yes(Again::Month(d, 0), None, end);
                }
                match long(low, n + 1, false).map(|(s, end)| ((s / 60.0).round() as i32, s % 60.0, end)) {
                    Some((m, 0.0, end)) if Again::EVERY.contains(&m) => yes(Again::Every(m), None, end),
                    _ => Err(()),
                }
            }
        },
        w if ["кажд", "ежедн", "еженед", "ежемес", "ежегод", "ежечас"].iter().any(|t| w.starts_with(t)) => Err(()),
        // «15 числа каждого месяца»
        w if number(w).is_some() => match date(low, n) {
            Some((d, end)) if word(end) == "каждого" && word(end + 1) == "месяца" => yes(Again::Month(d, 0), None, end + 2),
            _ => Ok(None),
        },
        // «вт и чт в 19:00»: только коротко, не меньше двух и сразу вместе с часом
        w if short(w).is_some() => match days(low, n, short) {
            Some((d, end)) if d.count_ones() > 1 && (word(end) == "в" || word(end).contains(':')) => week(d, end),
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}

/// Дни недели подряд: «вторник и четверг», «пн, ср и пт». Какие они и где список кончился.
fn days(low: &[String], mut n: usize, name: impl Fn(&str) -> Option<u8>) -> Option<(u8, usize)> {
    let word = |n: usize| low.get(n).map_or("", String::as_str);
    let mut all = name(word(n))?;
    n += 1;
    loop {
        let and = n + (word(n) == "и") as usize;
        let and = and + (word(and) == "по") as usize;
        let Some(d) = name(word(and)) else { return Some((all, n)) };
        (all, n) = (all | d, and + 1);
    }
}

/// «вт», «пн,ср,пт» и «пн-пт» одним словом.
fn short(t: &str) -> Option<u8> {
    match t.replace(['–', '—'], "-").as_str() {
        "пн-пт" => Some(WORK),
        "пн-вс" => Some(ALL),
        "сб-вс" => Some(REST),
        t => t.split(',').map(|t| SHORT.iter().position(|w| w.0 == t).map(|d| 1 << d)).try_fold(0, |all, d: Option<u8>| Some(all | d?)),
    }
}

/// «15 число», «15 числа», «1-е число», «15-го».
fn date(low: &[String], n: usize) -> Option<(i32, usize)> {
    let word = |n: usize| low.get(n).map_or("", String::as_str);
    let d = number(word(n)).filter(|d| (1..=31).contains(d))?;
    let tail = matches!(word(n + 1), "-е" | "-ое" | "-го" | "-ого") as usize;
    let own = matches!(word(n + 1 + tail), "число" | "числа") as usize;
    (tail + own > 0).then_some((d, n + 1 + tail + own))
}

/// 1st, 2nd, 3rd, 11th, 21st.
fn tail(d: i32) -> &'static str {
    match (d % 10, d) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

/// Без часа: «каждый день», «вт и чт», «каждые 2 часа».
fn name(a: Again) -> String {
    match a {
        Again::Week(ALL, _) => t!("каждый день", "every day").into(),
        Again::Week(WORK, _) => t!("по будням", "every weekday").into(),
        Again::Week(REST, _) => t!("по выходным", "every weekend").into(),
        Again::Week(days, _) => {
            let list: Vec<usize> = (0..7).filter(|n| days >> n & 1 == 1).collect();
            match list[..] {
                [d] => EACH[d].t().into(),
                [ref most @ .., last] => f!("{} и {}", "every {} and {}", most.iter().map(|d| SHORT[*d].t()).collect::<Vec<_>>().join(", "), SHORT[last]),
                [] => String::new(),
            }
        }
        Again::Month(d, _) => if en() { format!("every {d}{}", tail(d)) } else { format!("каждое {d} число") },
        Again::Every(60) => t!("каждый час", "every hour").into(),
        Again::Every(m) => {
            let unit = |n: i32, w: [&str; 3]| if n > 0 { format!(" {n} {}", w[plural(n as u64)]) } else { String::new() };
            // «каждые 90 минут», но «каждые 2 часа 30 минут»
            let (h, m) = if m % 60 == 0 || m > 120 { (m / 60, m % 60) } else { (0, m) };
            f!("каждые{}{}", "every{}{}", unit(h, [t!("час", "hour"), t!("часа", "hours"), t!("часов", "hours")]), unit(m, [t!("минуту", "minute"), t!("минуты", "minutes"), t!("минут", "minutes")]))
        }
    }
}

fn clock(a: Again) -> Option<String> {
    let (Again::Week(_, m) | Again::Month(_, m)) = a else { return None };
    Some(hours(&moment(m as i64 * 60)))
}

/// «каждый день в 9:00»: то же самое прочитает и `when::read`.
pub fn say(a: Again) -> String {
    clock(a).map_or(name(a), |t| f!("{} в {t}", "{} at {t}", name(a)))
}

/// Для крупной строки в «Пуске»: «9:00» и рядом мельче «каждый день».
pub fn brief(a: Again) -> (String, String) {
    clock(a).map_or((name(a), String::new()), |t| (t, name(a)))
}

/// Ближайший раз рядом с повтором. Пусто: он сегодня и вовремя, и так понятно.
pub fn near(a: Again, at: i64, now: &Moment) -> String {
    let t = moment(at);
    let by = t.number() - now.number();
    if matches!(a, Again::Every(_)) || !a.fits(at) {
        return if by == 0 { f!("в {}", "at {}", hours(&t)) } else { once(at, now) };
    }
    match by {
        0 => String::new(),
        1 => t!("завтра", "tomorrow").into(),
        // «каждую пятницу» и ещё раз «в пятницу»
        2..=6 if matches!(a, Again::Week(d, _) if d.count_ones() == 1) => String::new(),
        2..=6 => WEEK[(t.number() + 3).rem_euclid(7) as usize].t().into(),
        _ => format!("{} {}", t.day, MONTHS[(t.month - 1).clamp(0, 11) as usize]),
    }
}

#[cfg(test)]
mod tests {
    use super::super::when::{read, secs, DAY};
    use super::*;

    /// Четверг, 24 декабря 2026, 14:20:30.
    const NOW: Moment = Moment { year: 2026, month: 12, day: 24, hour: 14, min: 20, sec: 30, ms: 0 };

    fn told(q: &str) -> Option<(String, String, String)> {
        let t = read(q, &NOW)?;
        Some((say(t.again?), format!("{} {}", moment(t.at).short(), hours(&moment(t.at))), t.text))
    }

    #[test]
    fn english() {
        for (q, what, at, text) in [
            ("pills every day at 9", "every day at 9:00", "25 дек 9:00", "pills"),
            ("Every day at 9:30pm diary", "every day at 21:30", "24 дек 21:30", "Diary"),
            ("daily at 21:00 diary", "every day at 21:00", "24 дек 21:00", "diary"),
            ("every morning at 7 workout", "every day at 7:00", "25 дек 7:00", "workout"),
            ("every evening at 9 diary", "every day at 21:00", "24 дек 21:00", "diary"),
            ("every weekday at 8:30 workout", "every weekday at 8:30", "25 дек 8:30", "workout"),
            ("standup on weekdays at 10", "every weekday at 10:00", "25 дек 10:00", "standup"),
            ("mon-fri at 10:00 standup", "every weekday at 10:00", "25 дек 10:00", "standup"),
            ("every weekend at 11 cleaning", "every weekend at 11:00", "26 дек 11:00", "cleaning"),
            ("report every Friday at 6pm", "every Friday at 18:00", "25 дек 18:00", "report"),
            ("every week on friday at 18:00 report", "every Friday at 18:00", "25 дек 18:00", "report"),
            ("on fridays at 18:00 report", "every Friday at 18:00", "25 дек 18:00", "report"),
            ("training on tuesdays and thursdays at 19:00", "every Tue and Thu at 19:00", "24 дек 19:00", "training"),
            ("every mon, wed and fri at 7 run", "every Mon, Wed and Fri at 7:00", "25 дек 7:00", "run"),
            ("every 1st at 10:00 rent", "every 1st at 10:00", "1 янв 10:00", "rent"),
            ("every month on the 15th at 12 meter readings", "every 15th at 12:00", "15 янв 12:00", "meter readings"),
            ("rent on the 5th of every month at 9:00", "every 5th at 9:00", "5 янв 9:00", "rent"),
            ("monthly on the 22nd at 9:00 rent", "every 22nd at 9:00", "22 янв 9:00", "rent"),
            ("last day of every month at 18:00 report", "every 31st at 18:00", "31 дек 18:00", "report"),
            ("every 2 hours water", "every 2 hours", "24 дек 16:20", "water"),
            ("every hour stretch", "every hour", "24 дек 15:20", "stretch"),
            ("every half hour stretch", "every 30 minutes", "24 дек 14:50", "stretch"),
            ("remind me every day at 9 to take pills", "every day at 9:00", "25 дек 9:00", "take pills"),
        ] {
            let got = crate::lang::english(|| read(q, &NOW).and_then(|t| Some((say(t.again?), t.at, t.text)))).map(|t| (t.0, format!("{} {}", moment(t.1).short(), hours(&moment(t.1))), t.2));
            assert_eq!(got, Some((what.into(), at.into(), text.into())), "{q}");
        }
        for q in ["every other day at 9 pills", "every 2nd day at 9 pills", "every day until friday at 9 pills", "every day at 9 until friday pills", "every one of us at 9", "every day except friday at 9 pills", "weekly report at 9"] {
            assert_eq!(read(q, &NOW), None, "{q}");
        }
    }

    /// Свои же английские слова островок читает обратно: их дописываем в поле, когда заметку правят.
    #[test]
    fn english_back() {
        crate::lang::english(|| {
            for days in 1..=ALL {
                let a = Again::Week(days, 9 * 60 + 5);
                assert_eq!(read(&say(a), &NOW).and_then(|t| t.again), Some(a), "{}", say(a));
            }
            for a in (1..=31).map(|d| Again::Month(d, 1200)).chain(Again::EVERY.into_iter().map(Again::Every)) {
                assert_eq!(read(&say(a), &NOW).and_then(|t| t.again), Some(a), "{}", say(a));
            }
            for by in 1..300 {
                let at = secs(&NOW) / 60 * 60 + by * 5 * 3600;
                let t = super::super::when::say(at, &NOW);
                assert_eq!(read(&t, &NOW).map(|t| (t.at, t.text)), Some((at, String::new())), "{t}");
            }
        });
    }

    #[test]
    fn asked() {
        for (q, what, at, text) in [
            // каждый день
            ("каждый день в 9 таблетки", "каждый день в 9:00", "25 дек 9:00", "таблетки"),
            ("Каждый день в 9 таблетки", "каждый день в 9:00", "25 дек 9:00", "Таблетки"),
            ("таблетки каждый день в 18:30", "каждый день в 18:30", "24 дек 18:30", "таблетки"),
            ("каждый день пить таблетки в 9 утра", "каждый день в 9:00", "25 дек 9:00", "пить таблетки"),
            ("в 9 каждый день таблетки", "каждый день в 9:00", "25 дек 9:00", "таблетки"),
            ("каждый день до завтрака в 8:00 таблетки", "каждый день в 8:00", "25 дек 8:00", "до завтрака таблетки"),
            ("каждый день 10 отжиманий в 9:00", "каждый день в 9:00", "25 дек 9:00", "10 отжиманий"),
            ("по 3 таблетки каждый день в 9", "каждый день в 9:00", "25 дек 9:00", "по 3 таблетки"),
            ("каждый день 9:00 зарядка", "каждый день в 9:00", "25 дек 9:00", "зарядка"),
            ("каждый день в 14:20 чай", "каждый день в 14:20", "25 дек 14:20", "чай"),
            ("ежедневно в 21:00 дневник", "каждый день в 21:00", "24 дек 21:00", "дневник"),
            ("ежедневно в 21:00", "каждый день в 21:00", "24 дек 21:00", ""),
            ("каждое утро в 7 зарядка", "каждый день в 7:00", "25 дек 7:00", "зарядка"),
            ("каждый вечер в 9 дневник", "каждый день в 21:00", "24 дек 21:00", "дневник"),
            ("по вечерам в 8 прогулка", "каждый день в 20:00", "24 дек 20:00", "прогулка"),
            // дни недели
            ("по будням в 8:30 зарядка", "по будням в 8:30", "25 дек 8:30", "зарядка"),
            ("каждый будний день в 8:30 зарядка", "по будням в 8:30", "25 дек 8:30", "зарядка"),
            ("планёрка по рабочим дням в 10", "по будням в 10:00", "25 дек 10:00", "планёрка"),
            ("пн-пт в 10:00 планёрка", "по будням в 10:00", "25 дек 10:00", "планёрка"),
            ("по выходным в 11", "по выходным в 11:00", "26 дек 11:00", ""),
            ("каждые выходные в 11 уборка", "по выходным в 11:00", "26 дек 11:00", "уборка"),
            ("каждую пятницу в 18:00 отчёт", "каждую пятницу в 18:00", "25 дек 18:00", "отчёт"),
            ("в каждую пятницу в 18:00 отчёт", "каждую пятницу в 18:00", "25 дек 18:00", "отчёт"),
            ("отчёт каждый четверг в 14", "каждый четверг в 14:00", "31 дек 14:00", "отчёт"),
            ("по пятницам в 18", "каждую пятницу в 18:00", "25 дек 18:00", ""),
            ("по средам в 18 бассейн", "каждую среду в 18:00", "30 дек 18:00", "бассейн"),
            ("по вторникам и четвергам в 19:00 тренировка", "вт и чт в 19:00", "24 дек 19:00", "тренировка"),
            ("по понедельникам, средам и по пятницам в 7 бег", "пн, ср и пт в 7:00", "25 дек 7:00", "бег"),
            ("каждую среду и субботу в 12:00 рынок", "ср и сб в 12:00", "26 дек 12:00", "рынок"),
            ("вт и чт в 19:00 тренировка", "вт и чт в 19:00", "24 дек 19:00", "тренировка"),
            ("пн,ср,пт в 7:00 бег", "пн, ср и пт в 7:00", "25 дек 7:00", "бег"),
            ("бег вт, чт, сб 7:00", "вт, чт и сб в 7:00", "26 дек 7:00", "бег"),
            // числа
            ("каждое 1 число в 10:00 квартплата", "каждое 1 число в 10:00", "1 янв 10:00", "квартплата"),
            ("каждое 1-е число в 10:00 квартплата", "каждое 1 число в 10:00", "1 янв 10:00", "квартплата"),
            ("каждый месяц 15 числа в 12 показания", "каждое 15 число в 12:00", "15 янв 12:00", "показания"),
            ("каждый месяц 25-го в 12:00 показания", "каждое 25 число в 12:00", "25 дек 12:00", "показания"),
            ("показания 15 числа каждого месяца в 12:00", "каждое 15 число в 12:00", "15 янв 12:00", "показания"),
            ("ежемесячно 5 числа в 9:00 аренда", "каждое 5 число в 9:00", "5 янв 9:00", "аренда"),
            ("каждое последнее число месяца в 18:00 отчёт", "каждое 31 число в 18:00", "31 дек 18:00", "отчёт"),
            // часы и минуты
            ("каждые 2 часа вода", "каждые 2 часа", "24 дек 16:20", "вода"),
            ("вода каждые два часа", "каждые 2 часа", "24 дек 16:20", "вода"),
            ("каждый час размяться", "каждый час", "24 дек 15:20", "размяться"),
            ("ежечасно размяться", "каждый час", "24 дек 15:20", "размяться"),
            ("каждые полчаса глаза", "каждые 30 минут", "24 дек 14:50", "глаза"),
            ("каждые 10 минут чайник", "каждые 10 минут", "24 дек 14:30", "чайник"),
            ("каждые полтора часа вода", "каждые 90 минут", "24 дек 15:50", "вода"),
            ("каждые 2 часа 30 минут вода", "каждые 2 часа 30 минут", "24 дек 16:50", "вода"),
            ("каждые 2 часа по 1 стакану воды", "каждые 2 часа", "24 дек 16:20", "по 1 стакану воды"),
            // часа нет, но просили прямо
            ("напомни каждый день пить воду", "каждый день в 9:00", "25 дек 9:00", "пить воду"),
            ("напомни мне каждый вечер звонить маме", "каждый день в 19:00", "24 дек 19:00", "звонить маме"),
            ("напомни по пятницам отчёт", "каждую пятницу в 9:00", "25 дек 9:00", "отчёт"),
            ("напомни каждый месяц 15 числа показания", "каждое 15 число в 9:00", "15 янв 9:00", "показания"),
            ("напомни каждый день вечером полить цветы", "каждый день в 19:00", "24 дек 19:00", "полить цветы"),
        ] {
            assert_eq!(told(q), Some((what.into(), at.into(), text.into())), "{q}");
        }
    }

    #[test]
    fn silence() {
        for q in [
            "каждый из нас в 9 классе", "каждый", "каждому по подарку в 9", "каждая минута дорога", "каждый день", "каждый день пить воду", "каждый месяц 15 числа", "каждую пятницу отчёт", "по будням зарядка", "вт и чт тренировка",
            "каждый день рождения в 10:00", "каждый час пик в метро", "каждый час на счету", "меню на каждый день в 9", "план на каждые выходные", "за каждый час работы", "с каждым днём в 9 лучше", "ежедневный отчёт завтра в 9",
            "каждый второй день в 9", "каждую вторую пятницу в 18:00", "каждые 2 дня в 9", "каждые две недели в пятницу в 10", "каждый год 5 мая в 9:00", "еженедельно в 10:00", "еженедельник в 10:00", "каждый месяц в 10:00", "ежемесячно в 9",
            "каждый день, кроме пятницы, в 9", "каждый день до пятницы в 9", "каждый день до 5 января в 9:00", "с понедельника каждый день в 9", "каждый день до конца месяца в 9", "каждый день в 9 и в 21 таблетки", "каждый день в 9 и 21 таблетки", "каждый день с 9:00 до 18:00", "напомни каждый день 3 раза пить",
            "каждые 5 минут вода", "каждую минуту", "каждые 9 минут", "каждые 30 часов", "каждые 40 секунд", "каждые 2 часа с 9 до 18 вода", "каждый час в пятницу вода", "каждые 2 часа в 9:00", "каждое 32 число в 9", "каждое 0 число в 9",
            "каждый день в 25:00", "каждый день и каждую пятницу в 9", "через час каждый день", "каждое воскресное утро в 9", "каждый день через дорогу в 9",
        ] {
            assert_eq!(read(q, &NOW), None, "{q}");
        }
        // слова похожи на повтор, но время в них разовое
        for (q, text) in [("лекция по средам обитания в 18:00", "лекция по средам обитания"), ("прогулка по выходному городу в 18:00", "прогулка по выходному городу"), ("вт в 18:00 спор", "спор")] {
            assert_eq!(read(q, &NOW).map(|t| (t.again, t.text)), Some((None, text.into())), "{q}");
        }
    }

    /// Сказанное читается обратно: так повтор и правят.
    #[test]
    fn back() {
        let all = (1..=127).map(|d| Again::Week(d, 5 + d as i32 * 7)).chain((1..=31).map(|d| Again::Month(d, 1439))).chain((10..=1440).map(Again::Every));
        for a in all {
            let q = format!("вода {}", say(a));
            assert_eq!(read(&q, &NOW).map(|t| (t.again, t.text)), Some((Some(a), "вода".into())), "{q}");
        }
    }

    #[test]
    fn closest() {
        let now = secs(&NOW);
        let day = |n: i64, h: i64| (now.div_euclid(DAY) + n) * DAY + h * 3600;
        let at = |a: Again, at: i64| near(a, at, &NOW);
        let daily = Again::Week(ALL, 540);
        assert_eq!([at(daily, day(0, 9)), at(daily, day(1, 9)), at(daily, day(2, 9)), at(daily, day(0, 15)), at(daily, day(1, 0))], ["", "завтра", "в субботу", "в 15:00", "завтра в 0:00"]);
        let friday = Again::Week(16, 540);
        assert_eq!([at(friday, day(1, 9)), at(friday, day(5, 9)), at(friday, day(8, 9))], ["завтра", "", "1 января"], "«каждую пятницу» и ещё раз «в пятницу» ни к чему");
        assert_eq!([at(Again::Month(15, 540), day(3, 9)), at(Again::Every(120), day(0, 16)), at(Again::Every(720), day(1, 2))], ["в воскресенье", "в 16:00", "завтра в 2:00"]);
        assert_eq!((brief(daily), brief(Again::Every(120))), (("9:00".into(), "каждый день".into()), ("каждые 2 часа".into(), String::new())));
    }
}
