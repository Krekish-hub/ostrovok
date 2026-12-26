//! Тексты песен из открытой базы lrclib.net. Работает, только если их включили: наружу уходят название, исполнитель и длина песни.
//! Ответы живут в памяти, пока островок запущен: на диск не пишем ничего, а в журнал не попадают ни слова, ни названия.
use crate::{isle, log, update};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Foundation::Uri;

const URL: &str = "https://lrclib.net/api/";
/// Как представляемся. Название и страницу островка базе не сообщаем, пока автор этого не решил: ей хватает и такого имени.
const WHO: &str = "SyncedLyricsClient/1.0";
/// Двадцать записей поиска весят до 300 КБ. Прислали намного больше: это не они.
const MOST: u32 = 2 << 20;
/// Столько ждём ответа.
const LONG: Duration = Duration::from_secs(20);
/// База просит не спешить: молчим хотя бы минуту.
const HUSH: u64 = 60;
/// Сколько песен помним.
const KEPT: usize = 24;
/// Насколько может отличаться длина песни, чтобы строки не разошлись с музыкой.
const NEAR: f64 = 3.0;

/// Строка и секунда, на которой её поют. Пустая: проигрыш.
type Line = (f64, String);

#[derive(Clone, PartialEq, Debug)]
struct Song {
    title: String,
    artist: String,
    /// 0: длина неизвестна.
    dur: f64,
}

/// Что нашли.
#[derive(Clone, PartialEq, Debug)]
enum Found {
    /// Строки со временем.
    Sync(Vec<Line>),
    /// Просто слова.
    Plain(Vec<String>),
    /// Музыка без слов.
    Still,
    None,
}

#[derive(Default)]
struct Desk {
    /// Последняя просьба: её номер и песня.
    want: Option<(u64, Song)>,
    busy: bool,
    kept: Vec<(Song, Found)>,
    hush: Option<Instant>,
}

static DESK: Mutex<Desk> = Mutex::new(Desk { want: None, busy: false, kept: Vec::new(), hush: None });

/// Островок просит слова песни. Спрашиваем по одной: пока ждём ответа, новая просьба встаёт на место прежней.
pub fn asked(v: &Value) {
    let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let song = Song { title: t("title"), artist: t("artist"), dur: v["dur"].as_f64().unwrap_or(0.0).round() };
    let mut d = DESK.lock().unwrap();
    d.want = Some((v["n"].as_u64().unwrap_or(0), song));
    if d.busy {
        return;
    }
    d.busy = true;
    if std::thread::Builder::new().name("тексты".into()).spawn(work).is_err() {
        d.busy = false;
    }
}

fn work() {
    loop {
        let (n, song, had, hush) = {
            let mut d = DESK.lock().unwrap();
            let Some((n, song)) = d.want.take() else {
                d.busy = false;
                return;
            };
            let had = d.kept.iter().find(|k| k.0 == song).map(|k| k.1.clone());
            (n, song, had, d.hush.is_some_and(|t| Instant::now() < t))
        };
        let found = match had {
            Some(f) => Ok(f),
            None if hush => Err(None),
            None => look(&song),
        };
        let mut d = DESK.lock().unwrap();
        match &found {
            Ok(f) => {
                d.kept.retain(|k| k.0 != song);
                if d.kept.len() >= KEPT {
                    d.kept.remove(0);
                }
                d.kept.push((song, f.clone()));
            }
            Err(Some(wait)) => d.hush = Some(Instant::now() + Duration::from_secs((*wait).clamp(HUSH, 3600))),
            Err(None) => {}
        }
        drop(d);
        isle::tell(told(n, found.ok()));
    }
}

/// Ответ островку. None: база не ответила.
fn told(n: u64, found: Option<Found>) -> Value {
    let (state, list) = match found {
        Some(Found::Sync(l)) => ("ok", json!(l)),
        Some(Found::Plain(l)) => ("plain", json!(l.into_iter().map(|t| (0.0, t)).collect::<Vec<_>>())),
        Some(Found::Still) => ("still", Value::Null),
        Some(Found::None) => ("none", Value::Null),
        None => ("net", Value::Null),
    };
    json!({"t": "words", "n": n, "state": state, "list": list})
}

/// Сначала сама песня, а если её нет или в ней нет времени, похожие. Err: ответа нет, внутри просьба подождать столько секунд.
fn look(song: &Song) -> Result<Found, Option<u64>> {
    let (title, artist) = clean(&song.title, &song.artist);
    if title.is_empty() || artist.is_empty() {
        return Ok(Found::None);
    }
    let part = |t: &str| Uri::EscapeComponent(&HSTRING::from(t)).map(|t| t.to_string()).unwrap_or_default();
    let who = format!("track_name={}&artist_name={}", part(&title), part(&artist));
    let mut first = Found::None;
    if (1.0..=3600.0).contains(&song.dur) {
        first = fetch(&format!("{URL}get?{who}&duration={}", song.dur))?.map_or(Found::None, |v| read(&v, true));
        if matches!(first, Found::Sync(_) | Found::Still) {
            return Ok(first);
        }
    }
    let all = match fetch(&format!("{URL}search?{who}")) {
        Ok(v) => v.unwrap_or_default(),
        // слова без времени уже есть: они лучше, чем ничего
        Err(_) if first != Found::None => return Ok(first),
        Err(e) => return Err(e),
    };
    let more = choose(all.as_array().map_or(&[], |l| l), &title, &artist, song.dur);
    Ok(if matches!(more, Found::Sync(_)) || first == Found::None { more } else { first })
}

/// None: такой песни в базе нет.
fn fetch(url: &str) -> Result<Option<Value>, Option<u64>> {
    let a = update::reply(url, WHO, LONG, MOST).map_err(|e| {
        log::note(format!("тексты: нет ответа, код {:08X}", e.code().0));
        None
    })?;
    match a.code {
        200 => serde_json::from_slice(&a.body).map(Some).map_err(|_| {
            log::note("тексты: ответ не разобрать");
            None
        }),
        404 => Ok(None),
        n => {
            log::note(format!("тексты: ответ {n}"));
            Err(matches!(n, 429 | 503).then_some(a.wait.unwrap_or(HUSH)))
        }
    }
}

/// Одна запись базы. `near`: длина та же, времени строк можно верить.
fn read(v: &Value, near: bool) -> Found {
    let text = |k: &str| v[k].as_str().unwrap_or("");
    let sync = lrc(text("syncedLyrics"));
    let sung = |l: &[Line]| l.iter().filter(|l| !l.1.is_empty()).count();
    if sung(&sync) > 1 {
        return if near { Found::Sync(sync) } else { Found::Plain(sync.into_iter().map(|l| l.1).collect()) };
    }
    let plain = plain(text("plainLyrics"));
    match plain.is_empty() {
        false => Found::Plain(plain),
        true if v["instrumental"] == true => Found::Still,
        true => Found::None,
    }
}

/// Лучшее из найденного: тот же исполнитель и та же песня, со временем и ближе всех по длине.
fn choose(all: &[Value], title: &str, artist: &str, dur: f64) -> Found {
    let (title, artist) = (bare(title), bare(artist));
    let alike = |a: &str, b: &str| !a.is_empty() && !b.is_empty() && (a.contains(b) || b.contains(a));
    let mut best: Option<((u8, i64), Found)> = None;
    for v in all {
        let name = |k: &str| bare(v[k].as_str().unwrap_or(""));
        if !alike(&name("trackName"), &title) || !alike(&name("artistName"), &artist) {
            continue;
        }
        let off = (v["duration"].as_f64().unwrap_or(0.0) - dur).abs();
        let found = read(v, dur > 0.0 && off <= NEAR);
        let rank = match found {
            Found::Sync(_) => 0,
            Found::Plain(_) => 1,
            Found::Still => 2,
            Found::None => continue,
        };
        let rank = (rank, (off * 100.0) as i64);
        if best.as_ref().is_none_or(|b| rank < b.0) {
            best = Some((rank, found));
        }
    }
    best.map_or(Found::None, |b| b.1)
}

/// Только буквы и цифры, строчные: «Don’t Stop!» и «dont stop» это одно и то же.
fn bare(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).map(|c| if c == 'ё' { 'е' } else { c }).collect()
}

/// Плееры и сайты дописывают к названию лишнее: «(Official Video)», «[Lyrics]», «Исполнитель - Песня», «Исполнитель - Topic».
fn clean(title: &str, artist: &str) -> (String, String) {
    const NOISE: &str = "official|video|audio|lyric|lyrics|visualizer|visualiser|remaster|remastered|hd|hq|4k|mv|m/v|clip|feat|feat.|ft|ft.|featuring|prod|prod.|explicit|клип|премьера|премьера,|текст|текст,|караоке|официальный|официальное|видео|аудио|при|уч.";
    let noisy = |t: &str| t.to_lowercase().split_whitespace().any(|w| NOISE.split('|').any(|n| n == w.trim_matches(|c| matches!(c, '(' | ')' | '[' | ']'))));
    let mut artist = artist.trim();
    for end in [" - Topic", "VEVO", " - Тема"] {
        artist = artist.strip_suffix(end).unwrap_or(artist).trim();
    }
    // скобки с лишними словами
    let (mut name, mut rest) = (String::new(), title.trim());
    while let Some(from) = rest.find(['(', '[']) {
        let close = if rest[from..].starts_with('(') { ')' } else { ']' };
        let Some(to) = rest[from..].find(close).map(|n| from + n + 1) else { break };
        name += &rest[..from];
        if !noisy(&rest[from..to]) {
            name += &rest[from..to];
        }
        rest = &rest[to..];
    }
    name += rest;
    // «Песня | Official Video», «Песня feat. кто-то»
    if let Some((a, b)) = name.split_once(" | ") {
        if noisy(b) {
            name = a.into();
        }
    }
    let low = name.to_lowercase();
    if let Some(at) = [" feat. ", " feat ", " ft. ", " ft "].iter().filter_map(|w| low.find(w)).min().filter(|at| *at > 0 && name.is_char_boundary(*at)) {
        name.truncate(at);
    }
    // «Исполнитель - Песня»: исполнитель в названии вернее, чем имя канала
    let halves = [" - ", " – ", " — "].iter().find_map(|d| name.split_once(d)).map(|(a, b)| (a.trim().to_string(), b.trim().to_string()));
    if let Some((a, b)) = halves.filter(|(a, b)| !a.is_empty() && !b.is_empty()) {
        let (left, who) = (bare(&a), bare(artist));
        if who.is_empty() || left.contains(&who) || who.contains(&left) {
            let lead = if who.is_empty() || who.contains(&left) { a } else { artist.into() };
            return (one(&b), one(&lead));
        }
    }
    (one(&name), one(artist))
}

/// Одни пробелы между словами и не длиннее, чем бывает.
fn one(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

/// «01:23.45», «1:23», «01:23:45» в секунды.
fn clock(t: &str) -> Option<f64> {
    let (m, s) = t.split_once(':')?;
    let s = s.replacen(':', ".", 1);
    let good = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    (good(m) && good(&s)).then(|| Some(m.parse::<u32>().ok()? as f64 * 60.0 + s.parse::<f64>().ok()?)).flatten().filter(|t| *t < 36_000.0)
}

/// Строка без отметок времени внутри: «<00:12.30> слово <00:12.80> слово».
fn sung(t: &str) -> String {
    let (mut out, mut rest) = (String::new(), t);
    while let Some(from) = rest.find('<') {
        let Some(to) = rest[from..].find('>').map(|n| from + n).filter(|to| clock(&rest[from + 1..*to]).is_some()) else {
            out += &rest[..=from];
            rest = &rest[from + 1..];
            continue;
        };
        out += &rest[..from];
        rest = &rest[to + 1..];
    }
    out += rest;
    one(&out)
}

/// Строки со временем, по порядку. Пустые остаются: это проигрыши.
fn lrc(text: &str) -> Vec<Line> {
    let (mut all, mut shift): (Vec<Line>, f64) = (Vec::new(), 0.0);
    for line in text.lines().take(2000) {
        let (mut rest, mut at) = (line.trim().trim_start_matches('\u{feff}'), Vec::new());
        let mut extra = false;
        while let Some((tag, more)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(t) = clock(tag.trim()) {
                at.push(t);
            } else if let (true, Some(ms)) = (at.is_empty(), tag.strip_prefix("offset:")) {
                // больше нуля: строки появляются раньше
                shift = ms.trim().parse::<f64>().ok().filter(|v| v.abs() < 60_000.0).unwrap_or(0.0) / 1000.0;
                extra = true;
            } else {
                // «[ar:…]» и слова в скобках внутри строки
                extra = at.is_empty();
                break;
            }
            rest = more.trim_start();
        }
        if !extra {
            all.extend(at.into_iter().map(|t| (t, sung(rest))));
        }
    }
    all.iter_mut().for_each(|l| l.0 = (l.0 - shift).max(0.0));
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Line> = Vec::new();
    for l in all {
        match out.last_mut() {
            // две строки на одной секунде: вторая обычно перевод
            Some(w) if (w.0 - l.0).abs() < 0.01 => {
                if !l.1.is_empty() && w.1 != l.1 {
                    w.1 = if w.1.is_empty() { l.1 } else { format!("{}\n{}", w.1, l.1) };
                }
            }
            Some(w) if w.1.is_empty() && l.1.is_empty() => {}
            _ => out.push(l),
        }
    }
    out.truncate(600);
    out
}

/// Слова без времени: пустая строка между куплетами одна.
fn plain(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines().take(600).map(one) {
        if !l.is_empty() || out.last().is_some_and(|w| !w.is_empty()) {
            out.push(l);
        }
    }
    if out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let l = |t: f64, s: &str| (t, s.to_string());
        let text = "[ar:Кто-то]\n[offset:+500]\n[00:10.50] первая  строка\r\n[00:20.00]\n[00:21.00]\n[01:05.25][00:30.5]припев\n[00:40.00]<00:40.00>по <00:40.50>словам\nбез времени\n[00:50:75] (эхо) [тихо]\n[00:50.75] translation\n[xx:10] не время";
        assert_eq!(lrc(text), [l(10.0, "первая строка"), l(19.5, ""), l(30.0, "припев"), l(39.5, "по словам"), l(50.25, "(эхо) [тихо]\ntranslation"), l(64.75, "припев")]);
        assert_eq!(lrc("[offset:9e99]\n[00:01.00]а <3 б > в"), [l(1.0, "а <3 б > в")]);
        assert!(lrc("").is_empty() && lrc("просто слова\n[ti:х]").is_empty());
        assert_eq!(lrc(&"[00:01.00]а\n[00:02.00]б\n".repeat(900)).len(), 2);
        assert_eq!([clock("1:02"), clock("61:00.5"), clock("-1:00"), clock("a:b"), clock("1:"), clock("9999:00")], [Some(62.0), Some(3660.5), None, None, None, None]);
        assert_eq!(plain("\n\nраз\n\n\nдва \n\n"), ["раз", "", "два"]);
    }

    #[test]
    fn names() {
        let c = |t: &str, a: &str| { let (t, a) = clean(t, a); format!("{a}|{t}") };
        for (title, artist, want) in [
            ("Сон", "Группа", "Группа|Сон"),
            ("Группа - Сон (Official Video)", "Группа", "Группа|Сон"),
            ("Группа — Сон [Lyrics]", "Группа Official Channel", "Группа|Сон"),
            ("Group - Dream (feat. Other) [4K]", "GroupVEVO", "Group|Dream"),
            ("Dream ft. Other", "Group - Topic", "Group|Dream"),
            ("Dream (Live)", "Group", "Group|Dream (Live)"),
            ("Dream | Official Audio", "Group", "Group|Dream"),
            ("Mission - Part Two", "Group", "Group|Mission - Part Two"),
            ("Группа - Сон (премьера клипа, 2026)", "", "Группа|Сон"),
            ("Dream (unclosed", "Group", "Group|Dream (unclosed"),
            ("", "", "|"),
        ] {
            assert_eq!(c(title, artist), want, "{title}");
        }
        assert_eq!(bare("Don’t Stop, Ёж!"), "dontstopеж");
    }

    fn row(title: &str, artist: &str, dur: f64, sync: Option<&str>, plain: Option<&str>) -> Value {
        json!({"trackName": title, "artistName": artist, "duration": dur, "instrumental": false, "syncedLyrics": sync, "plainLyrics": plain})
    }

    #[test]
    fn best() {
        const A: &str = "[00:01.00]раз\n[00:02.00]два";
        const B: &str = "[00:01.00]три\n[00:02.00]четыре";
        let first = |f: Found| match f {
            Found::Sync(l) => format!("в такт {}", l[0].1),
            Found::Plain(l) => format!("слова {}", l[0]),
            Found::Still => "без слов".into(),
            Found::None => "нет".into(),
        };
        let all = [row("Сон", "Другие", 200.0, Some(A), None), row("Сон", "Группа", 230.0, Some(A), None), row("Сон (Live)", "Группа & Ко", 202.0, Some(B), None), row("Сон", "Группа", 200.0, None, Some("просто"))];
        assert_eq!(first(choose(&all, "сон", "группа", 200.0)), "в такт три", "длина почти та же и есть время");
        assert_eq!(first(choose(&all[..2], "сон", "группа", 200.0)), "слова раз", "другая запись: время строк ей не подходит");
        assert_eq!(first(choose(&all, "сон", "группа", 0.0)), "слова просто", "длины не знаем");
        assert_eq!(first(choose(&all[..1], "сон", "группа", 200.0)), "нет");
        assert_eq!(first(choose(&[json!({"trackName": "Сон", "artistName": "Группа", "instrumental": true})], "сон", "группа", 200.0)), "без слов");
        assert_eq!(first(choose(&[json!(1), json!(null)], "сон", "группа", 200.0)), "нет");
        // одна строка со временем это ошибка в базе, а не текст
        assert_eq!(first(read(&row("а", "б", 1.0, Some("[00:01.00]раз"), Some("раз\nдва")), true)), "слова раз");
        let v = told(7, Some(Found::Sync(lrc(A))));
        assert_eq!((v["n"].as_u64(), v["state"].as_str(), v["list"][1][0].as_f64(), v["list"][1][1].as_str()), (Some(7), Some("ok"), Some(2.0), Some("два")));
        assert_eq!(told(1, None)["state"], "net");
    }

    /// Настоящий ответ базы, печатает только числа: `cargo test words::tests::real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real() {
        for (title, artist, dur) in [("Bohemian Rhapsody", "Queen", 354.0), ("Bohemian Rhapsody (Official Video)", "Queen", 0.0), ("Zzxqj Nothing Like This", "Nobody Zzxqj", 200.0)] {
            match look(&Song { title: title.into(), artist: artist.into(), dur }) {
                Ok(Found::Sync(l)) => println!("в такт: {} строк, {} пустых, последняя на {:.0} с", l.len(), l.iter().filter(|l| l.1.is_empty()).count(), l[l.len() - 1].0),
                Ok(Found::Plain(l)) => println!("слова: {} строк", l.len()),
                Ok(f) => println!("{f:?}"),
                Err(e) => println!("нет ответа {e:?}"),
            }
        }
    }
}
