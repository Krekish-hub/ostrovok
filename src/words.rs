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
/// Сколько вариантов слов держим для одной песни.
const VARY: usize = 10;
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
}

/// Всё, что знаем о словах песни.
#[derive(Clone, Default, PartialEq, Debug)]
struct Deck {
    /// Варианты, лучшие первыми. Пусто: слов в базе нет.
    list: Vec<Found>,
    /// Какой показываем: человек мог выбрать не первый.
    at: usize,
    /// Поиск уже спрашивали, новых вариантов не будет.
    whole: bool,
}

impl Deck {
    /// Есть ли за нынешним ещё один, о котором уже знаем.
    fn more(&self) -> bool {
        self.at + 1 < self.list.len()
    }

    /// К следующему варианту, а от последнего снова к первому. true: варианты кончились.
    fn turn(&mut self) -> bool {
        self.at = if self.more() { self.at + 1 } else { 0 };
        self.at == 0
    }

    /// Добавить найденное поиском. Нынешний вариант остаётся первым, за ним те, где слова другие.
    fn join(&mut self, more: Vec<Found>) {
        for f in more {
            // музыка без слов вместо слов никому не нужна
            if self.list.is_empty() || f != Found::Still && !self.list.iter().any(|o| o.covers(&f)) {
                self.list.push(f);
            }
        }
        let Some(first) = self.list.first().map(Found::text) else { return };
        self.list[1..].sort_by_key(|f| f.text() == first);
        self.list.truncate(VARY);
        self.whole = true;
    }
}

impl Found {
    /// Все слова подряд, без знаков и больших букв.
    fn text(&self) -> String {
        match self {
            Found::Sync(l) => l.iter().map(|l| bare(&l.1)).collect(),
            Found::Plain(l) => l.iter().map(|l| bare(l)).collect(),
            _ => String::new(),
        }
    }

    /// В `other` ничего нового: те же слова, а время строк то же или его нет.
    fn covers(&self, other: &Found) -> bool {
        let close = match (self, other) {
            (Found::Sync(a), Found::Sync(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 0.5),
            (_, Found::Sync(_)) => false,
            _ => true,
        };
        close && self.text() == other.text()
    }
}

struct Want {
    n: u64,
    song: Song,
    /// «Не те слова»: нужен следующий вариант.
    other: bool,
}

#[derive(Default)]
struct Desk {
    /// Последняя просьба.
    want: Option<Want>,
    busy: bool,
    kept: Vec<(Song, Deck)>,
    hush: Option<Instant>,
}

static DESK: Mutex<Desk> = Mutex::new(Desk { want: None, busy: false, kept: Vec::new(), hush: None });

/// Островок просит слова песни. Спрашиваем по одной: пока ждём ответа, новая просьба встаёт на место прежней.
pub fn asked(v: &Value) {
    let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let song = Song { title: t("title"), artist: t("artist"), dur: v["dur"].as_f64().unwrap_or(0.0).round() };
    let mut d = DESK.lock().unwrap();
    d.want = Some(Want { n: v["n"].as_u64().unwrap_or(0), song, other: v["other"] == true });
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
        let (Want { n, song, other }, had, hush) = {
            let mut d = DESK.lock().unwrap();
            let Some(want) = d.want.take() else {
                d.busy = false;
                return;
            };
            let had = d.kept.iter().find(|k| k.0 == want.song).map(|k| k.1.clone());
            (want, had, d.hush.is_some_and(|t| Instant::now() < t))
        };
        let found = answer(had, other, |deck| if hush { Err(None) } else { look(&song, deck) });
        let mut d = DESK.lock().unwrap();
        match &found {
            Ok((deck, _)) => {
                d.kept.retain(|k| k.0 != song);
                if d.kept.len() >= KEPT {
                    d.kept.remove(0);
                }
                d.kept.push((song, deck.clone()));
            }
            Err(Some(wait)) => d.hush = Some(Instant::now() + Duration::from_secs((*wait).clamp(HUSH, 3600))),
            Err(None) => {}
        }
        drop(d);
        isle::tell(told(n, found.ok()));
    }
}

/// Что показать: из памяти, а если там не хватает, спросив базу через `ask`. true: варианты кончились, снова первый.
fn answer(had: Option<Deck>, other: bool, ask: impl Fn(Deck) -> Result<Deck, Option<u64>>) -> Result<(Deck, bool), Option<u64>> {
    let mut deck = match had {
        Some(d) => d,
        None => ask(Deck::default())?,
    };
    if other && !deck.more() && !deck.whole {
        deck = ask(deck)?;
    }
    let end = other && deck.turn();
    Ok((deck, end))
}

/// Ответ островку. None: база не ответила.
fn told(n: u64, found: Option<(Deck, bool)>) -> Value {
    let Some((deck, end)) = found else { return json!({"t": "words", "n": n, "state": "net", "list": null}) };
    let (state, list) = match deck.list.get(deck.at) {
        Some(Found::Sync(l)) => ("ok", json!(l)),
        Some(Found::Plain(l)) => ("plain", json!(l.iter().map(|t| (0.0, t)).collect::<Vec<_>>())),
        Some(Found::Still) => ("still", Value::Null),
        None => ("none", Value::Null),
    };
    json!({"t": "words", "n": n, "state": state, "list": list, "at": deck.at + 1, "of": deck.list.len(), "end": end})
}

/// Сначала сама песня, а если её нет или в ней нет времени, похожие. В `deck` что-то уже есть: его не хватило, нужны похожие.
/// Err: ответа нет, внутри просьба подождать столько секунд.
fn look(song: &Song, mut deck: Deck) -> Result<Deck, Option<u64>> {
    let (title, artist) = clean(&song.title, &song.artist);
    if title.is_empty() {
        return Ok(Deck { whole: true, ..deck });
    }
    if artist.is_empty() {
        deck.join(guess(&title, song.dur)?);
        return Ok(deck);
    }
    let who = format!("track_name={}&artist_name={}", part(&title), part(&artist));
    let more = !deck.list.is_empty();
    if !more && (1.0..=3600.0).contains(&song.dur) {
        deck.list.extend(fetch(&format!("{URL}get?{who}&duration={}", song.dur))?.and_then(|v| read(&v, true)));
        if matches!(deck.list[..], [Found::Sync(_) | Found::Still]) {
            return Ok(deck);
        }
    }
    let all = match fetch(&format!("{URL}search?{who}")) {
        Ok(v) => v.unwrap_or_default(),
        // слова без времени уже есть: они лучше, чем ничего
        Err(_) if !more && !deck.list.is_empty() => return Ok(deck),
        Err(e) => return Err(e),
    };
    let mut found = choose(all.as_array().map_or(&[], |l| l), &title, &artist, song.dur);
    // первый раз слова со временем важнее тех, что без него
    if !more && matches!(found.first(), Some(Found::Sync(_))) {
        let n = found.iter().take_while(|f| matches!(f, Found::Sync(_))).count();
        found.splice(n..n, deck.list.drain(..));
    }
    if !more && deck.list.is_empty() && found.is_empty() {
        found = guess(&title, song.dur)?;
    }
    deck.join(found);
    Ok(deck)
}

fn part(t: &str) -> String {
    Uri::EscapeComponent(&HSTRING::from(t)).map(|t| t.to_string()).unwrap_or_default()
}

/// Песню выложил посторонний канал, и настоящий исполнитель остался только в названии: «анна асти царица».
/// Где кончается имя и начинается песня, неизвестно, поэтому пробуем по очереди, а верим записи, только если имя
/// с песней вместе звучат в точности как всё название.
fn guess(title: &str, dur: f64) -> Result<Vec<Found>, Option<u64>> {
    let whole = tidy(title);
    let sound = sound(&whole);
    for ask in tries(&whole) {
        let all = fetch(&format!("{URL}search?{ask}"))?.unwrap_or_default();
        let found = pick(all.as_array().map_or(&[], |l| l), dur, |t, a| fits(&sound, t, a));
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(Vec::new())
}

/// Что спросить у базы, самое вероятное первым. Не больше пяти раз: база просит не спешить.
fn tries(title: &str) -> Vec<String> {
    let song = |t: &str| format!("track_name={}", part(t));
    if let Some((a, b)) = halves(title) {
        return vec![song(&b), song(&a)];
    }
    let words: Vec<&str> = title.split_whitespace().collect();
    if !(2..=9).contains(&words.len()) {
        return Vec::new();
    }
    let mut all = vec![format!("q={}", part(title))];
    // имя впереди песни, имя после неё; в имени одно слово или два
    for n in [2, 1] {
        if words.len() > n {
            all.push(song(&words[n..].join(" ")));
            all.push(song(&words[..words.len() - n].join(" ")));
        }
    }
    all
}

/// Название без года и слов вроде «клип» на конце.
fn tidy(title: &str) -> String {
    let mut words: Vec<&str> = title.split_whitespace().collect();
    while words.len() > 2 && words.last().is_some_and(|w| noisy(w) || w.len() == 4 && w.starts_with("20") && w.parse::<u16>().is_ok()) {
        words.pop();
    }
    words.join(" ")
}

/// Запись базы звучит так же, как название ролика. Исполнителей у песни бывает несколько: хватит и одного.
fn fits(whole: &str, track: &str, artist: &str) -> bool {
    let (track, artist) = clean(track, artist);
    let mut each = artist.split([',', '&', ';', '/']).chain([artist.as_str()]).filter(|a| !bare(a).is_empty() && !bare(&track).is_empty());
    each.any(|a| sound(&format!("{a} {track}")) == whole || sound(&format!("{track} {a}")) == whole)
}

/// Как это звучит, латинскими буквами: «Анна Асти» и «ANNA ASTI» совпадут.
fn sound(t: &str) -> String {
    let mut out = String::new();
    for c in bare(t).chars() {
        let like = match c {
            'а' | 'я' => "a", 'б' => "b", 'в' | 'w' => "v", 'г' => "g", 'д' => "d", 'е' | 'э' => "e", 'ж' => "zh", 'з' => "z", 'и' | 'й' | 'ы' | 'y' | 'j' | 'і' | 'ї' => "i", 'к' | 'q' => "k",
            'л' => "l", 'м' => "m", 'н' => "n", 'о' => "o", 'п' => "p", 'р' => "r", 'с' => "s", 'т' => "t", 'у' | 'ю' => "u", 'ф' => "f", 'х' => "h", 'ц' => "ts", 'ч' => "ch", 'ш' | 'щ' => "sh",
            'x' => "ks", 'ъ' | 'ь' => "",
            _ => {
                out.push(c);
                continue;
            }
        };
        out += like;
    }
    let out = [("kh", "h"), ("ph", "f"), ("ck", "k"), ("ya", "a"), ("ia", "a"), ("iu", "u"), ("ie", "e")].into_iter().fold(out, |t, (a, b)| t.replace(a, b));
    let mut last = '\0';
    out.chars().filter(|c| std::mem::replace(&mut last, *c) != *c).collect()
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

/// Одна запись базы. `near`: длина та же, времени строк можно верить. None: в ней пусто.
fn read(v: &Value, near: bool) -> Option<Found> {
    let text = |k: &str| v[k].as_str().unwrap_or("");
    let sync = lrc(text("syncedLyrics"));
    let sung = |l: &[Line]| l.iter().filter(|l| !l.1.is_empty()).count();
    if sung(&sync) > 1 {
        return Some(if near { Found::Sync(sync) } else { Found::Plain(sync.into_iter().map(|l| l.1).collect()) });
    }
    let plain = plain(text("plainLyrics"));
    match plain.is_empty() {
        false => Some(Found::Plain(plain)),
        true => (v["instrumental"] == true).then_some(Found::Still),
    }
}

/// Лучшее из найденного первым: тот же исполнитель и та же песня, со временем и ближе всех по длине.
fn choose(all: &[Value], title: &str, artist: &str, dur: f64) -> Vec<Found> {
    let (title, artist) = (bare(title), bare(artist));
    let alike = |a: &str, b: &str| !a.is_empty() && !b.is_empty() && (a.contains(b) || b.contains(a));
    pick(all, dur, |t, a| alike(&bare(t), &title) && alike(&bare(a), &artist))
}

/// Подходящие записи, лучшие первыми. `fits`: та ли это песня, по её названию и исполнителю.
fn pick(all: &[Value], dur: f64, fits: impl Fn(&str, &str) -> bool) -> Vec<Found> {
    let mut list: Vec<((u8, i64), Found)> = Vec::new();
    for v in all {
        let name = |k: &str| v[k].as_str().unwrap_or("");
        if !fits(name("trackName"), name("artistName")) {
            continue;
        }
        let off = (v["duration"].as_f64().unwrap_or(0.0) - dur).abs();
        let Some(found) = read(v, dur > 0.0 && off <= NEAR) else { continue };
        let rank = match found {
            Found::Sync(_) => 0,
            Found::Plain(_) => 1,
            Found::Still => 2,
        };
        list.push(((rank, (off * 100.0) as i64), found));
    }
    list.sort_by_key(|f| f.0);
    list.into_iter().map(|f| f.1).collect()
}

/// Только буквы и цифры, строчные: «Don’t Stop!» и «dont stop» это одно и то же.
fn bare(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).map(|c| if c == 'ё' { 'е' } else { c }).collect()
}

/// Есть ли в этих словах то, что к песне не относится.
fn noisy(t: &str) -> bool {
    const NOISE: &str = "official|video|audio|lyric|lyrics|visualizer|visualiser|remaster|remastered|hd|hq|4k|mv|m/v|clip|feat|feat.|ft|ft.|featuring|prod|prod.|explicit|клип|премьера|премьера,|текст|текст,|караоке|официальный|официальное|видео|аудио|при|уч.";
    t.to_lowercase().split_whitespace().any(|w| NOISE.split('|').any(|n| n == w.trim_matches(|c| matches!(c, '(' | ')' | '[' | ']'))))
}

/// «Исполнитель - Песня» на две половины.
fn halves(name: &str) -> Option<(String, String)> {
    let two = [" - ", " – ", " — "].iter().find_map(|d| name.split_once(d)).map(|(a, b)| (a.trim().to_string(), b.trim().to_string()));
    two.filter(|(a, b)| !a.is_empty() && !b.is_empty())
}

/// Плееры и сайты дописывают к названию лишнее: «(Official Video)», «[Lyrics]», «Исполнитель - Песня», «Исполнитель - Topic».
fn clean(title: &str, artist: &str) -> (String, String) {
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
    if let Some((a, b)) = halves(&name) {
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

    /// Песню выложил посторонний канал: исполнитель и песня только в названии.
    #[test]
    fn strangers() {
        let same = |whole: &str, track: &str, artist: &str| fits(&sound(&tidy(whole)), track, artist);
        assert!(same("Анна асти царица", "Царица", "ANNA ASTI") && same("анна асти царица", "ANNA ASTI - ЦАРИЦА ( Премьера клипа 2023 )", "ANNA ASTI"));
        assert!(same("Dream Group", "Dream", "Group") && same("Группа - Сон", "Сон", "Группа") && same("Группа Сон клип 2024", "Сон", "Группа & Другой"));
        assert!(!same("Анна асти царица", "Царица", "Другая") && !same("Анна асти царица", "Царица (Paused)", "ANNA ASTI") && !same("Сон", "Сон", "") && !same("Царица", "Царица", "ANNA ASTI"));
        assert_eq!([sound("Максим Щукин"), sound("Yura Khoy"), sound("Группа")], ["maksimshukin", "urahoi", "grupa"].map(String::from));
        let part = |t: &str| super::part(t);
        assert_eq!(tries("a b c"), ["q=a%20b%20c", "track_name=c", "track_name=a", "track_name=b%20c", "track_name=a%20b"]);
        assert_eq!(tries("Группа - Сон"), [format!("track_name={}", part("Сон")), format!("track_name={}", part("Группа"))]);
        assert!(tries("Сон").is_empty() && tries("а б в г д е ж з и к").is_empty());
        assert_eq!(tidy("Группа Сон клип 2024"), "Группа Сон");
    }

    fn row(title: &str, artist: &str, dur: f64, sync: Option<&str>, plain: Option<&str>) -> Value {
        json!({"trackName": title, "artistName": artist, "duration": dur, "instrumental": false, "syncedLyrics": sync, "plainLyrics": plain})
    }

    #[test]
    fn best() {
        const A: &str = "[00:01.00]раз\n[00:02.00]два";
        const B: &str = "[00:01.00]три\n[00:02.00]четыре";
        let first = |l: Vec<Found>| name(l.first());
        let all = [row("Сон", "Другие", 200.0, Some(A), None), row("Сон", "Группа", 230.0, Some(A), None), row("Сон (Live)", "Группа & Ко", 202.0, Some(B), None), row("Сон", "Группа", 200.0, None, Some("просто"))];
        assert_eq!(first(choose(&all, "сон", "группа", 200.0)), "в такт три", "длина почти та же и есть время");
        assert_eq!(first(choose(&all[..2], "сон", "группа", 200.0)), "слова раз", "другая запись: время строк ей не подходит");
        assert_eq!(first(choose(&all, "сон", "группа", 0.0)), "слова просто", "длины не знаем");
        assert_eq!(first(choose(&all[..1], "сон", "группа", 200.0)), "нет");
        assert_eq!(first(choose(&[json!({"trackName": "Сон", "artistName": "Группа", "instrumental": true})], "сон", "группа", 200.0)), "без слов");
        assert_eq!(first(choose(&[json!(1), json!(null)], "сон", "группа", 200.0)), "нет");
        // одна строка со временем это ошибка в базе, а не текст
        assert_eq!(name(read(&row("а", "б", 1.0, Some("[00:01.00]раз"), Some("раз\nдва")), true).as_ref()), "слова раз");
        let v = told(7, Some((Deck { list: vec![Found::Sync(lrc(A))], ..Default::default() }, false)));
        assert_eq!((v["n"].as_u64(), v["state"].as_str(), v["list"][1][0].as_f64(), v["list"][1][1].as_str()), (Some(7), Some("ok"), Some(2.0), Some("два")));
        assert_eq!((&told(1, None)["state"], &told(1, Some(Default::default()))["state"]), (&json!("net"), &json!("none")));
    }

    fn name(f: Option<&Found>) -> String {
        match f {
            Some(Found::Sync(l)) => format!("в такт {}", l[0].1),
            Some(Found::Plain(l)) => format!("слова {}", l[0]),
            Some(Found::Still) => "без слов".into(),
            None => "нет".into(),
        }
    }

    /// «Не те слова»: по кругу, и в базу только за тем, чего ещё не спрашивали.
    #[test]
    fn others() {
        let sync = |t: &str| Found::Sync(lrc(t));
        let one = sync("[00:01.00]раз\n[00:02.00]два");
        let more = vec![
            sync("[00:01.20]Раз!\n[00:02.10]два"),
            sync("[00:05.00]раз\n[00:06.00]два"),
            sync("[00:01.00]три\n[00:02.00]четыре"),
            Found::Plain(vec!["раз".into(), "два".into()]),
            Found::Plain(vec!["пять".into()]),
            Found::Still,
        ];
        let asked = std::cell::Cell::new(0);
        let ask = |mut d: Deck| {
            asked.set(asked.get() + 1);
            if d.list.is_empty() { d.list.push(one.clone()) } else { d.join(more.clone()) }
            Ok(d)
        };
        let (mut deck, end) = answer(None, false, ask).unwrap();
        assert_eq!((name(deck.list.first()), deck.at, end, asked.get()), ("в такт раз".into(), 0, false, 1));
        // сначала другие слова, потом те же с другим временем. Повторы и «без слов» не нужны
        let mut seen = Vec::new();
        for _ in 0..5 {
            let (d, end) = answer(Some(deck), true, ask).unwrap();
            seen.push((name(d.list.get(d.at)), end));
            deck = d;
        }
        let want = [("в такт три", false), ("слова пять", false), ("в такт раз", false), ("в такт раз", true), ("в такт три", false)];
        assert_eq!(seen, want.map(|(t, e)| (t.to_string(), e)));
        assert_eq!((asked.get(), deck.list.len()), (2, 4), "поиск спросили один раз");
        // выбранное помним: та же песня заиграла снова
        assert_eq!(told(3, Some(answer(Some(deck.clone()), false, ask).unwrap()))["at"], 2);
        // база молчит: выбор прежний, спросим ещё раз
        let lone = Deck { list: vec![one.clone()], ..Default::default() };
        assert_eq!(answer(Some(lone.clone()), true, |_| Err(Some(5))), Err(Some(5)));
        // и ничего другого нет
        let (d, end) = answer(Some(lone), true, |mut d| { d.join(vec![one.clone()]); Ok(d) }).unwrap();
        assert_eq!((d.list.len(), d.whole, end), (1, true, true));
        let mut many = Deck::default();
        many.join((0..30).map(|n| Found::Plain(vec![n.to_string()])).collect());
        assert_eq!(many.list.len(), VARY);
    }

    /// Настоящий ответ базы, печатает только числа: `cargo test words::tests::real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real() {
        for (title, artist, dur) in [("Анна асти царица", "Посторонний канал", 242.0), ("queen bohemian rhapsody", "Some Channel", 0.0), ("Bohemian Rhapsody", "Queen", 354.0), ("Bohemian Rhapsody (Official Video)", "Queen", 0.0), ("Zzxqj Nothing Like This", "Nobody Zzxqj", 200.0)] {
            match look(&Song { title: title.into(), artist: artist.into(), dur }, Deck::default()).map(|d| d.list.into_iter().next()) {
                Ok(Some(Found::Sync(l))) => println!("в такт: {} строк, {} пустых, последняя на {:.0} с", l.len(), l.iter().filter(|l| l.1.is_empty()).count(), l[l.len() - 1].0),
                Ok(Some(Found::Plain(l))) => println!("слова: {} строк", l.len()),
                Ok(Some(Found::Still)) => println!("без слов"),
                Ok(None) => println!("нет"),
                Err(e) => println!("нет ответа {e:?}"),
            }
        }
    }
}
