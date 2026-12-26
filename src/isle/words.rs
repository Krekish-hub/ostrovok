//! Слова песни: строки плавно идут в такт музыке, на какую нажали, туда и перемотка. Ищет их `src/words.rs`, и только если
//! человек это включил: наружу уходят название, исполнитель и длина песни. По желанию строка видна и в покое, рядом с часами.
//! Внизу страницы, пока над ней ходит курсор, «Не те слова» и сдвиг строк. Сдвиг живёт только в памяти: названий песен на диске нет.
use super::ui::{fade, say, Key, Kind, Part, Skin, MAIN, PLAIN};
use super::*;
use crate::paint::{r, Paint, R, S, TEXT};

pub(super) const ICON: &str = "M4 6h12M4 11h7M4 16h4.500M14.500 17.500V10l5.500-1.500M14.500 17.500V10O12.500 17.500 2";
const SMALL: S = TEXT.size(110);
/// Строки на странице и в покое.
const VERSE: S = S { lines: 0, ..TEXT.size(195).bold().show() };
const LINE: S = TEXT.size(125);
/// Шапка с обложкой и окошко со строками под ней.
const HEAD: f32 = 50.0;
const VIEW: f32 = 200.0;
/// Просвет между строками, место проигрыша и место поющейся строки от верха окошка.
const GAP: f32 = 11.0;
const DOTS: f32 = 20.0;
const ANCHOR: f32 = 46.0;
const LOW: f32 = -8.0;
/// Остальные строки чуть мельче поющейся.
const LESS: f32 = 0.93;
/// На столько секунд раньше голоса строка трогается с места.
const LEAD: f64 = 0.22;
/// Проигрыш короче этого не показываем.
const PAUSE: f64 = 4.0;
/// Сколько ждём после смены песни: её могут тут же переключить дальше.
const WAIT: f64 = 1.0;
/// Полистали колесом: через столько возвращаемся к музыке.
const BACK: f64 = 3.5;
/// Самая широкая строка в покое.
const WIDE: f32 = 230.0;

/// Кнопки внизу: их место, сколько они остаются, когда курсор замер, и сколько видна надпись на месте сдвига.
const BAR: f32 = 44.0;
const STAY: f64 = 2.5;
const NOTE: f64 = 2.6;
/// Сдвиг в половинах секунды, самый большой и для скольких песен его помним.
const MOST: i8 = 20;
const KEPT: usize = 24;

/// Дела на потом: следующая строка, вернуться к музыке, спросить слова, спросить другие, убрать кнопки, убрать надпись.
const NEXT: u8 = 0;
const HOME: u8 = 1;
const ASK: u8 = 2;
const OTHER: u8 = 3;
const REST: u8 = 4;
const HUSH: u8 = 5;

const LIST: Key = Key(Part::Words, "list", 0);
const TOOLS: Key = Key(Part::Words, "bar", 0);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum State {
    /// Музыки нет.
    #[default]
    Quiet,
    Wait,
    Sync,
    Plain,
    /// Музыка без слов.
    Still,
    None,
    /// База не ответила.
    Net,
}

struct Row {
    /// Пусто: проигрыш.
    text: String,
    at: f64,
    top: f32,
    high: f32,
    /// Насколько строка прокручена, насколько она поющаяся и какой яркости, когда нет.
    pos: Glide,
    lit: Glide,
    dim: Glide,
}

pub struct Words {
    song: (String, String),
    /// Номер песни: ответ о прошлой не нужен.
    n: u64,
    born: f64,
    /// Уже спросили, и какой тогда была длина песни.
    asked: Option<f64>,
    state: State,
    rows: Vec<Row>,
    /// Высота всех строк. 0: ещё не измерены.
    high: f32,
    cur: Option<usize>,
    /// Листают колесом: где стоит список.
    free: Option<f32>,
    /// Все строки едут вместе, а не волной.
    even: bool,
    /// Встать на место сразу.
    snap: bool,
    since: f64,
    /// Прежние строки гаснут, когда песня сменилась.
    seen: Tw,
    big: bool,
    shown: bool,
    /// Для какой строки посчитаны части и сами части.
    cuts: (Option<(u64, usize)>, Vec<String>),
    /// Строка в покое, прежняя, когда сменились и ширина новой.
    line: String,
    was: String,
    flip: f64,
    wide: f32,
    /// На сколько половин секунды позже идут строки и для какой песни.
    shifts: Vec<((String, String), i8)>,
    /// Ищем другие слова: какими были прежние. Не найдутся, вернутся они.
    back: Option<State>,
    /// Курсор ходит над страницей: внизу видны кнопки.
    near: bool,
    /// Что вышло с другими словами, и видно ли это ещё.
    note: (String, bool),
}

impl Default for Words {
    fn default() -> Words {
        Words { song: Default::default(), n: 0, born: -9.0, asked: None, state: State::Quiet, rows: Vec::new(), high: 0.0, cur: None, free: None, even: false, snap: true, since: -9.0, seen: Tw::at(1.0), big: false, shown: false, cuts: (None, Vec::new()), line: String::new(), was: String::new(), flip: -9.0, wide: 0.0, shifts: Vec::new(), back: None, near: false, note: Default::default() }
    }
}

impl Words {
    /// Где должен стоять список.
    fn aim(&self) -> f32 {
        match (self.free, self.state, self.cur) {
            (Some(x), ..) => x.clamp(LOW, self.end()),
            (None, State::Sync, Some(n)) => (self.rows[n].top - ANCHOR).max(LOW),
            _ => LOW,
        }
    }

    fn end(&self) -> f32 {
        // последней строке хватает места и над кнопками
        (self.high - VIEW + BAR + 6.0).max(LOW)
    }

    /// На сколько половин секунды сдвинуты строки этой песни.
    fn shift(&self) -> i8 {
        self.shifts.iter().find(|s| s.0 == self.song).map_or(0, |s| s.1)
    }

    fn set_shift(&mut self, to: i8) {
        self.shifts.retain(|s| s.0 != self.song);
        if self.shifts.len() >= KEPT {
            self.shifts.remove(0);
        }
        if to != 0 {
            self.shifts.push((self.song.clone(), to.clamp(-MOST, MOST)));
        }
    }

    /// Какая строка звучит на этой секунде.
    fn on(&self, at: f64) -> Option<usize> {
        self.rows.partition_point(|r| r.at <= at).checked_sub(1)
    }

    /// Когда на экране что-то сменится: новая строка или точка проигрыша.
    fn next(&self, at: f64) -> Option<f64> {
        let new = self.rows.get(self.cur.map_or(0, |n| n + 1)).map(|r| r.at);
        let dots = self.cur.filter(|n| self.rows[*n].text.is_empty()).zip(new).and_then(|(n, end)| {
            let from = self.rows[n].at;
            (1..3).map(|k| from + (end - from) * k as f64 / 3.0).find(|t| *t > at)
        });
        dots.or(new).filter(|t| *t > at)
    }

    /// Сколько точек проигрыша уже горит.
    fn dots(&self, at: f64) -> usize {
        let Some((n, end)) = self.cur.and_then(|n| Some((n, self.rows.get(n + 1)?.at))) else { return 3 };
        let from = self.rows[n].at;
        1 + ((at - from) / (end - from).max(0.1) * 3.0 + 0.01).clamp(0.0, 2.0) as usize
    }

    fn put(&mut self, state: State, now: f64) {
        self.state = state;
        if state != State::Wait {
            self.big = matches!(state, State::Sync | State::Plain);
            self.since = now;
        }
    }
}

/// Строки из ответа: коротких проигрышей нет, а долгое вступление это тоже проигрыш.
fn rows(list: &[Value], sync: bool) -> Vec<Row> {
    let row = |at: f64, text: &str| Row { text: text.into(), at, top: 0.0, high: 0.0, pos: Glide::at(LOW), lit: Glide::at(0.0), dim: Glide::at(0.0) };
    let all: Vec<(f64, &str)> = list.iter().filter_map(|l| Some((l[0].as_f64()?, l[1].as_str()?))).collect();
    let mut out: Vec<Row> = Vec::new();
    if sync && all.iter().find(|l| !l.1.is_empty()).is_some_and(|l| l.0 >= PAUSE) {
        out.push(row(0.0, ""));
    }
    for (n, (at, text)) in all.iter().enumerate() {
        let long = !sync || all.get(n + 1).is_some_and(|l| l.0 - at >= PAUSE);
        let twice = text.is_empty() && out.last().is_some_and(|r| r.text.is_empty());
        if !text.is_empty() || long && !twice {
            out.push(row(*at, text));
        }
    }
    out
}

/// «+0,5 с»: строки идут на полсекунды позже.
fn late(half: i8) -> String {
    let sign = if half > 0 { "+" } else if half < 0 { "−" } else { "" };
    let n = crate::lang::point(format!("{}", half.unsigned_abs() as f32 / 2.0));
    f!("{sign}{n} с", "{sign}{n} s")
}

/// Режет строку по словам на наименьшее число частей, чтобы каждая помещалась, и по возможности поровну.
fn pieces(t: &str, mut fits: impl FnMut(&str) -> bool) -> Vec<String> {
    let split = |full: &mut dyn FnMut(&str, &str, usize) -> bool| {
        let mut out = vec![String::new()];
        for w in t.split_whitespace() {
            let (many, last) = (out.len(), &out[out.len() - 1]);
            match last.is_empty() || !full(last, w, many) {
                true => {
                    let gap = if last.is_empty() { "" } else { " " };
                    out[many - 1] += &format!("{gap}{w}");
                }
                false => out.push(w.into()),
            }
        }
        out
    };
    let tight = split(&mut |last, w, _| !fits(&format!("{last} {w}")));
    let one = t.chars().count().div_ceil(tight.len());
    // слово уходит туда, где его середина
    let even = split(&mut |last, w, many| many < tight.len() && last.chars().count() + w.chars().count() / 2 >= one);
    if even.iter().all(|l| fits(l)) { even } else { tight }
}

impl Isle {
    /// Строка в покое: включена, и музыка на виду.
    fn words_rests(&self) -> bool {
        let known = self.tune_sung() || self.words.state == State::Sync;
        known && self.flag("words.rest", false) && self.has("words") && self.playing && self.music_on() && self.resting() == rest::Rest::Full
    }

    /// Сколько места в покое нужно строке. None: её нет.
    pub(super) fn words_wide(&self) -> Option<f32> {
        (!self.words.line.is_empty() && self.words_rests()).then_some(self.words.wide)
    }

    /// Плеер что-то сообщил.
    pub(super) fn words_song(&mut self) {
        let (now, song, tall, long) = (self.now, self.tune_named(), self.words_tall(), self.tune_long());
        let w = &mut self.words;
        if !self.media {
            (w.song, w.asked, w.cur, w.big, w.back) = (Default::default(), None, None, false, None);
            w.n += 1;
            w.rows.clear();
            w.put(State::Quiet, now);
        } else if w.song != song || w.state == State::Quiet {
            (w.song, w.asked, w.born, w.cur, w.free, w.back, w.note.1) = (song, None, now, None, None, None, false);
            w.n += 1;
            w.put(State::Wait, now);
            w.seen.go(now, 0.0, if self.still { 0.0 } else { 0.2 }, 0.0, EASE);
            self.never(Due::Own(Part::Words, ASK));
        } else if w.asked == Some(0.0) && w.state != State::Sync && long > 0.0 {
            // длину плеер сказал не сразу, а без неё строки не подогнать к музыке
            (w.asked, w.back) = (None, None);
            w.put(State::Wait, now);
        }
        if self.words.shown && tall != self.words_tall() { self.go() } else { self.words_scene() }
    }

    /// Слова больше не нужны: модуль убрали.
    pub(super) fn words_drop(&mut self) {
        let n = self.words.n + 1;
        self.words = Words { n, ..Default::default() };
        [NEXT, HOME, ASK, OTHER, REST, HUSH].into_iter().for_each(|k| self.never(Due::Own(Part::Words, k)));
    }

    /// Какая секунда песни сейчас для строк: чуть раньше голоса и со сдвигом, который поставил человек.
    fn words_place(&self) -> f64 {
        self.tune_place() + LEAD - self.words.shift() as f64 / 2.0
    }

    /// Зовётся в конце `go`: страницу могли открыть или закрыть.
    pub(super) fn words_scene(&mut self) {
        let on = self.scene == Open && self.tab == Tab::Words && self.has("words");
        if on && !std::mem::replace(&mut self.words.shown, on) {
            (self.words.snap, self.words.free) = (true, None);
            if self.words.state == State::Net {
                self.words.asked = None;
                self.words.put(State::Wait, self.now);
            }
        }
        self.words.shown = on;
        // ролик из браузера сам себе слов не ищет, только на открытой странице
        let due = Due::Own(Part::Words, ASK);
        if self.words.state != State::Wait || !on && !self.words_rests() {
            self.never(due);
        } else if self.words.asked.is_none() && !self.due.iter().any(|d| d.0 == due) {
            self.later(due, (self.words.born + WAIT - self.now).max(0.02));
        }
        self.words_march();
    }

    /// Какая строка сейчас и когда проснуться к следующей: между ними кадры не нужны.
    pub(super) fn words_march(&mut self) {
        let due = Due::Own(Part::Words, NEXT);
        let rests = self.words_rests();
        if self.words.state != State::Sync || !self.words.shown && !rests {
            self.never(due);
            return self.words_say("");
        }
        let at = self.words_place();
        let (was, new) = (self.words.cur, self.words.on(at));
        if was != new {
            let step = new.map_or(-1, |n| n as i64) - was.map_or(-1, |n| n as i64);
            self.words.even = !(1..=3).contains(&step);
            self.words.cur = new;
            self.live |= self.words.shown;
        }
        let mut next = self.words.next(at);
        let mut text = String::new();
        if let Some(n) = new.filter(|_| rests) {
            let more;
            (text, more) = self.words_piece(n, at);
            next = more.or(next);
        }
        match next.filter(|_| self.playing) {
            Some(t) => self.later(due, (t - at).max(0.02) + 0.002),
            None => self.never(due),
        }
        self.words_say(&text);
    }

    /// Что из строки `n` показать в покое и когда сменить на следующую часть: длинная туда целиком не помещается.
    fn words_piece(&mut self, n: usize, at: f64) -> (String, Option<f64>) {
        let from = self.words.rows[n].at;
        if self.words.cuts.0 != Some((self.words.n, n)) {
            let (text, p) = (self.words.rows[n].text.replace('\n', " "), &mut self.p);
            let list = pieces(&text, |t| p.as_mut().map_or(t.chars().count() as f32 * 7.0, |p| p.exact(t, LINE)) <= WIDE - 1.0);
            self.words.cuts = (Some((self.words.n, n)), list);
        }
        let list = &self.words.cuts.1;
        let size = |l: &[String]| l.iter().map(|t| t.chars().count()).sum::<usize>() as f64;
        let all = size(list).max(1.0);
        // до следующей строки может быть далеко, а поют её не дольше обычного
        let long = self.words.rows.get(n + 1).map_or(f64::MAX, |r| r.at - from).min(1.5 + 0.12 * all);
        let ends = (1..list.len()).map(|k| from + long * size(&list[..k]) / all);
        let next = ends.clone().find(|t| *t > at);
        (list.get(ends.filter(|t| *t <= at).count()).cloned().unwrap_or_default(), next)
    }

    /// Строка в покое.
    fn words_say(&mut self, t: &str) {
        if self.words.line == t {
            return;
        }
        let wide = self.p.as_mut().map_or(t.chars().count() as f32 * 7.0, |p| p.exact(t, LINE).ceil() + 1.0).min(WIDE);
        let w = &mut self.words;
        w.was = std::mem::replace(&mut w.line, t.into());
        (w.flip, w.wide) = (self.now, wide);
        if self.scene == Idle {
            self.go();
        }
    }

    pub(super) fn words_due(&mut self, n: u8) {
        match n {
            NEXT => self.words_march(),
            HOME => (self.words.free, self.words.even) = (None, true),
            // над самими кнопками они ждут, сколько надо
            REST if self.hover && self.ui.over.is_some_and(|k| k.0 == Part::Words && k.1.starts_with("bar")) => self.later(Due::Own(Part::Words, REST), STAY),
            REST => (self.words.near, self.live) = (false, true),
            HUSH => (self.words.note.1, self.live) = (false, true),
            // песню успели сменить
            OTHER if self.words.back.is_none() => {}
            _ => {
                let (title, artist) = self.words.song.clone();
                let long = self.tune_long();
                self.words.asked = Some(long);
                let mut ask = json!({"t": "words", "n": self.words.n, "title": title, "artist": artist, "dur": long});
                if n == OTHER {
                    ask["other"] = json!(true);
                }
                self.ask(ask);
            }
        }
    }

    /// Курсор шевельнулся над островком: на странице слов внизу появляются кнопки.
    pub(super) fn words_near(&mut self) {
        if self.words.shown && self.words.big {
            (self.words.near, self.live) = (true, true);
            self.later(Due::Own(Part::Words, REST), STAY);
        }
    }

    /// Строки этой песни сдвинуты.
    pub(super) fn words_moved(&self) -> bool {
        self.words.shift() != 0
    }

    /// Сказать на месте сдвига, что вышло с другими словами.
    fn words_note(&mut self, t: String) {
        self.words.note = (t, true);
        self.later(Due::Own(Part::Words, HUSH), NOTE);
        // искать могли долго, и кнопки успели уйти
        self.words_near();
    }

    /// Ответ о словах песни.
    pub(super) fn words_heard(&mut self, v: &Value) {
        if v["n"] != self.words.n || !self.has("words") {
            return;
        }
        let state = match v["state"].as_str().unwrap_or("") {
            "ok" => State::Sync,
            "plain" => State::Plain,
            "still" => State::Still,
            "none" => State::None,
            _ => State::Net,
        };
        // других слов не дали: прежние проявляются снова
        let back = self.words.back.take();
        let of = v["of"].as_u64().unwrap_or(0);
        if let Some(back) = back.filter(|_| state == State::Net || of < 2) {
            self.words.put(back, self.now);
            self.words.seen.go(self.now, 1.0, if self.still { 0.0 } else { 0.3 }, 0.0, EASE);
            self.words_note(if state == State::Net { t!("База не отвечает, попробуйте позже", "No response, try again later") } else { t!("Других слов в базе нет", "There are no other lyrics") }.into());
            return self.go();
        }
        if back.is_some() {
            // сдвиг подбирали к прежним строкам
            self.words.set_shift(0);
            self.words_note(if v["end"] == true { t!("Это были все, снова первые", "That was all, back to the first").into() } else { f!("Вариант {} из {}", "Version {} of {}", v["at"], of) });
        }
        let w = &mut self.words;
        w.rows = rows(v["list"].as_array().map_or(&[], |l| l), state == State::Sync);
        (w.high, w.cur, w.free, w.snap, w.seen) = (0.0, None, None, true, Tw::at(1.0));
        w.put(if w.rows.is_empty() && matches!(state, State::Sync | State::Plain) { State::None } else { state }, self.now);
        self.go();
    }

    pub(super) fn words_click(&mut self, k: Key) {
        match k.1 {
            "open" => self.show(Tab::Words),
            "on" => {
                self.store("words", json!(true));
                self.words_song();
                self.go();
            }
            "again" => {
                self.words.asked = None;
                self.words.put(State::Wait, self.now);
                self.words_scene();
            }
            "verse" => {
                let Some(at) = self.words.rows.get(k.2).map(|r| r.at + self.words.shift() as f64 / 2.0) else { return };
                self.never(Due::Own(Part::Words, HOME));
                self.words.free = None;
                // плееры ставят место с точностью до десятых: чуть дальше начала, чтобы не попасть на прошлую строку
                self.tune_seek((at + 0.05).max(0.0));
                self.words_march();
            }
            "bar.early" | "bar.zero" | "bar.late" => {
                let by = [-1, 1][(k.1 == "bar.late") as usize];
                self.words.set_shift(if k.1 == "bar.zero" { 0 } else { self.words.shift() + by });
                self.words_near();
                self.words_march();
            }
            "bar.other" if self.words.back.is_none() && matches!(self.words.state, State::Sync | State::Plain) => {
                let (now, long, fade) = (self.now, self.tune_long(), if self.still { 0.0 } else { 0.2 });
                let w = &mut self.words;
                (w.back, w.asked, w.note.1) = (Some(w.state), Some(long), false);
                w.put(State::Wait, now);
                // ответ из памяти придёт сразу, и «Ищу» мелькнуло бы зря
                w.since = now + 0.4;
                w.seen.go(now, 0.0, fade, 0.0, EASE);
                self.later(Due::Own(Part::Words, OTHER), fade as f64 + 0.02);
                self.words_near();
                self.words_march();
            }
            _ => {}
        }
    }

    pub(super) fn words_scroll(&mut self, d: f32) {
        let w = &mut self.words;
        if !w.shown || !w.big || w.high == 0.0 {
            return;
        }
        (w.free, w.even) = (Some((w.aim() - d * 0.55).clamp(LOW, w.end())), true);
        if w.state == State::Sync {
            self.later(Due::Own(Part::Words, HOME), BACK);
        }
    }

    pub(super) fn words_step(&mut self, dt: f32) -> bool {
        let (now, still) = (self.now, self.still);
        let w = &mut self.words;
        let rest = self.scene == Idle && now < w.flip + 0.5;
        // песня сменилась: прежние строки гаснут на своих местах
        if !w.shown || w.high == 0.0 || w.state == State::Wait {
            return rest | w.shown && (w.seen.busy(now) || now < w.since + 0.6);
        }
        let (aim, cur) = (w.aim(), w.cur.map_or(-1, |n| n as i64));
        // далеко перемотали: не едем через всю песню, а приезжаем с соседнего места
        let at = w.rows.get(cur.max(0) as usize).map_or(aim, |r| r.pos.x);
        if (at - aim).abs() > VIEW * 1.6 && !still {
            let near = aim + 60.0 * (at - aim).signum();
            w.rows.iter_mut().for_each(|r| r.pos = Glide::at(near));
        }
        let (snap, free, sync) = (std::mem::take(&mut w.snap) || still, w.free.is_some(), w.state == State::Sync);
        let mut busy = w.seen.busy(now) || now < w.since + 1.0;
        for (n, row) in w.rows.iter_mut().enumerate() {
            let far = n as i64 - cur;
            let lit = (sync && far == 0) as u8 as f32;
            let dim = match far {
                _ if !sync => 0.86,
                _ if free => 0.52,
                1 => 0.42,
                2 => 0.34,
                _ => 0.27,
            };
            if snap {
                (row.pos, row.lit, row.dim) = (Glide::at(aim), Glide::at(lit), Glide::at(dim));
                continue;
            }
            // строки ниже трогаются мягче: по списку идёт волна
            let fast = if free { 20.0 } else if w.even { 9.0 } else { 10.0 - 0.95 * far.clamp(0, 5) as f32 };
            busy |= row.pos.go(aim, dt, fast) | row.lit.go(lit, dt, 9.0) | row.dim.go(dim, dt, 9.0);
            // последние сотые доли точки не видны, а кадры стоят столько же
            if (row.pos.x - aim).abs() < 0.04 && row.pos.v.abs() < 0.6 {
                row.pos = Glide::at(aim);
            }
        }
        busy | rest
    }

    pub(super) fn words_tall(&self) -> f32 {
        match self.words.state {
            _ if !self.has("words") => 176.0,
            State::Quiet => 92.0,
            _ if self.words.big => HEAD + VIEW,
            State::Net => HEAD + 104.0,
            _ => HEAD + 84.0,
        }
    }

    /// На странице видна обложка.
    pub(super) fn words_head(&self) -> bool {
        self.media && self.has("words")
    }

    /// Кнопка на странице музыки.
    pub(super) fn words_door(&mut self, p: &mut Paint, a: R) {
        if self.has("words") {
            self.round(p, Key(Part::Words, "open", 0), a, ICON, 20.0, 1.7, INK);
        }
    }

    pub(super) fn words_page(&mut self, p: &mut Paint, a: R) {
        if !self.has("words") {
            return self.words_offer(p, a);
        }
        if self.words.state == State::Quiet {
            return self.words_tell(p, a, t!("Включите музыку, и слова пойдут вместе с ней", "Play some music and the lyrics will follow"), t!("Слова есть не у всех песен", "Not every song has them"), None);
        }
        self.tune_head(p, r(a.x, a.y, a.w, 40.0));
        let view = r(a.x, a.y + HEAD, a.w, VIEW);
        let was = p.alpha;
        let seen = self.words.seen.x(self.now);
        if !self.words.rows.is_empty() && seen > 0.004 {
            p.alpha = was * seen;
            self.words_list(p, view);
            p.alpha = was;
        }
        self.words_bar(p, r(view.x, view.bottom() - 37.0, view.w, 27.0));
        let (big, small, again) = match self.words.state {
            State::Wait if self.words.back.is_some() => (t!("Ищу другие слова…", "Looking for other lyrics…"), "", None),
            State::Wait if self.words.asked.is_some() || seen < 0.5 => (t!("Ищу слова…", "Looking for the lyrics…"), "", None),
            State::Still => (t!("Здесь музыка без слов", "This one is instrumental"), t!("Можно просто слушать", "Just enjoy the music"), None),
            State::None => (t!("Слов этой песни в базе нет", "No lyrics for this song yet"), t!("Их добавляют сами слушатели, могут появиться позже", "Listeners add them, so they may turn up later"), None),
            State::Net => (t!("lrclib.net не отвечает", "lrclib.net is not responding"), "", Some(t!("Ещё раз", "Try again"))),
            _ => return,
        };
        p.alpha = was * if self.words.state == State::Wait { 1.0 - seen } else { 1.0 };
        self.words_tell(p, R { h: self.words_tall() - HEAD, ..view }, big, small, again);
        p.alpha = was;
    }

    /// Кнопки внизу страницы: «Не те слова» и сдвиг строк. Строки перед ними тают, поэтому подложка не нужна.
    fn words_bar(&mut self, p: &mut Paint, a: R) {
        let kind = self.words.back.unwrap_or(self.words.state);
        let on = self.words.near && self.hover && matches!(kind, State::Sync | State::Plain);
        let k = self.ui.tw(TOOLS, 0, on as u8 as f32, if on { 0.25 } else { 0.45 }, EASE);
        if k < 0.004 {
            return;
        }
        let skin = Skin { s: TEXT.size(120), ..PLAIN };
        let (was, deaf) = (p.alpha, self.ui.deaf);
        self.ui.deaf |= !on;
        p.alpha = was * k;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, 8.0 * (1.0 - k)));
        let (y, h) = (a.y, a.h);
        let other = t!("Не те слова", "Wrong lyrics");
        let wide = p.exact(other, skin.s).ceil() + 24.0;
        self.pill(p, Key(Part::Words, "bar.other", 0), r(a.x, y, wide, h), other, skin);
        // справа сдвиг, а когда слова сменили, на его месте несколько секунд видно, что вышло
        let said = self.words.note.1;
        let note = self.ui.tw(TOOLS, 1, said as u8 as f32, 0.25, EASE);
        if note > 0.004 {
            p.alpha = was * k * note;
            say(p, &self.words.note.0, TEXT.size(120).right(), r(a.x + wide + 10.0, y, a.w - wide - 10.0, h), mix(DIM, INK, 0.5));
        }
        if kind == State::Sync && note < 0.996 {
            self.ui.deaf |= said;
            p.alpha = was * k * (1.0 - note);
            let (now, mid) = (self.words.shift(), 54.0);
            let (early, later) = (t!("Раньше", "Earlier"), t!("Позже", "Later"));
            let (l, m) = (p.exact(early, skin.s).ceil() + 22.0, p.exact(later, skin.s).ceil() + 22.0);
            let x = a.right() - l - mid - m;
            for (key, b, t, end) in [("bar.early", r(x, y, l, h), early, -MOST), ("bar.late", r(a.right() - m, y, m, h), later, MOST)] {
                self.pill(p, Key(Part::Words, key, 0), b, t, if now == end { Skin { hot: PLAIN.bg, ink: DIM, ..skin } } else { skin });
            }
            let (key, b) = (Key(Part::Words, "bar.zero", 0), r(x + l, y, mid, h));
            self.ui.hit(b, key, Kind::Push);
            let (sink, set) = (self.ui.sink(key, 0.92), self.ui.tw(key, 2, (now != 0) as u8 as f32, 0.2, EASE));
            p.push(b.mid(), (sink, sink), (0.0, 0.0));
            say(p, &late(now), skin.s.mid(), b, mix(DIM, self.look.main, set));
            p.pop();
        }
        p.pop();
        (p.alpha, self.ui.deaf) = (was, deaf);
    }

    /// Две строчки посередине `a` и, если надо, кнопка под ними.
    fn words_tell(&mut self, p: &mut Paint, a: R, big: &str, small: &str, again: Option<&'static str>) {
        let went = if self.still { 9.0 } else { (self.now - self.words.since) as f32 }.min(self.went(Tab::Words));
        let ((k, by), was) = (self.rise(went, 0.05, 0.5), p.alpha);
        p.alpha = was * k;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        let y = a.y + if again.is_some() { 12.0 } else if small.is_empty() { 26.0 } else { 16.0 };
        say(p, big, TEXT.size(140).bold().mid(), r(a.x, y, a.w, 19.0), INK);
        say(p, small, SMALL.mid(), r(a.x, y + 23.0, a.w, 15.0), DIM);
        if let Some(t) = again {
            let wide = p.exact(t, TEXT) + 32.0;
            self.pill(p, Key(Part::Words, "again", 0), r(a.mid().0 - wide / 2.0, y + 32.0, wide, 30.0), t, PLAIN);
        }
        p.pop();
        p.alpha = was;
    }

    /// Прежде чем искать, говорим, что и куда уйдёт.
    fn words_offer(&mut self, p: &mut Paint, a: R) {
        let ((k, by), was) = (self.rise(self.went(Tab::Words), 0.05, 0.5), p.alpha);
        p.alpha = was * k;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        p.icon(ICON, r(a.mid().0 - 15.0, a.y, 30.0, 30.0), self.look.main, 1.6);
        say(p, t!("Слова песни в такт музыке", "Lyrics in time with the music"), TEXT.size(150).bold().mid(), r(a.x, a.y + 37.0, a.w, 20.0), INK);
        let about = t!("Ищем их в открытой базе lrclib.net. Туда уходят название песни, исполнитель и её длина.", "They come from the open database lrclib.net. It gets the song’s title, artist and length.");
        p.text(about, S { lines: 2, ..TEXT.size(120).mid() }, r(a.x + 8.0, a.y + 62.0, a.w - 16.0, 34.0), DIM);
        say(p, t!("Для роликов в браузере ищем, только пока открыта эта страница", "For browser videos we look only while this page is open"), SMALL.mid(), r(a.x, a.y + 101.0, a.w, 15.0), DIM);
        let text = t!("Включить", "Turn on");
        let wide = p.exact(text, MAIN.s) + 40.0;
        self.pill(p, Key(Part::Words, "on", 0), r(a.mid().0 - wide / 2.0, a.y + 126.0, wide, 32.0), text, MAIN);
        p.pop();
        p.alpha = was;
    }

    /// Места строк: зависят от того, сколько раз каждая переносится.
    fn words_measure(&mut self, p: &mut Paint, wide: f32) {
        let mut y = if self.words.state == State::Plain { 26.0 } else { 0.0 };
        for row in &mut self.words.rows {
            row.top = y;
            row.high = if row.text.is_empty() { DOTS } else { p.measure(&row.text, VERSE, wide).1.ceil() };
            y += row.high + GAP;
        }
        self.words.high = y;
        let aim = self.words.aim();
        self.words.rows.iter_mut().for_each(|r| r.pos = Glide::at(aim));
        self.live = true;
    }

    fn words_list(&mut self, p: &mut Paint, view: R) {
        if self.words.high == 0.0 {
            self.words_measure(p, view.w);
        }
        let (now, was, aim) = (self.now, p.alpha, self.words.aim());
        let went = if self.still { 9.0 } else { (now - self.words.since) as f32 }.min(self.went(Tab::Words));
        let (sync, jump) = (self.words.state == State::Sync, self.tune_seeks());
        self.ui.view = Some(view);
        if self.words.end() > LOW {
            self.ui.hit(view, LIST, Kind::Scroll);
        }
        let tools = self.ui.seen(TOOLS, 0);
        p.clip(r(view.x - 10.0, view.y, view.w + 20.0, view.h));
        let mut order = 0;
        let rows = std::mem::take(&mut self.words.rows);
        for (n, row) in rows.iter().enumerate() {
            let rest = view.y + row.top - aim;
            let y = rest + aim - row.pos.x;
            if y + row.high < view.y || y > view.bottom() {
                continue;
            }
            let (come, rise) = self.rise(went, 0.03 + 0.05 * order as f32, 0.55);
            order += 1;
            // у краёв окошка строки тают, а не обрезаются
            let edge = ((y + row.high - view.y) / 26.0).min((view.bottom() - y) / 46.0).clamp(0.0, 1.0);
            // кнопкам внизу строки уступают место
            let edge = edge * (1.0 - tools * ((y + row.high - view.bottom() + BAR) / 9.0).clamp(0.0, 1.0));
            let k = was * come * edge;
            let by = aim - row.pos.x + rise * 1.6;
            if row.text.is_empty() {
                if row.lit.x > 0.004 {
                    p.alpha = k * row.lit.x.min(1.0);
                    self.words_dots(p, (view.x, rest + by + row.high / 2.0));
                }
                continue;
            }
            let key = Key(Part::Words, "verse", n);
            let mut hot = 0.0;
            if sync && jump && edge > 0.3 {
                self.ui.hit(r(view.x - 8.0, y - 4.0, view.w + 16.0, row.high + 8.0), key, Kind::Push);
                hot = self.ui.warm(key);
            }
            p.alpha = k;
            p.fill(r(view.x - 8.0, rest + by - 4.0, view.w + 16.0, row.high + 8.0), 10.0, fade(FILL, 0.6 * hot));
            let (lit, dim) = (row.lit.x.clamp(0.0, 1.0), row.dim.x);
            p.alpha = k * (dim + (1.0 - dim) * lit.max(0.7 * hot));
            verse(p, &row.text, r(view.x, rest, view.w, row.high), by, LESS + (1.0 - LESS) * lit);
        }
        let shift = rows.first().map_or(0.0, |r| r.pos.x);
        if self.words.state == State::Plain {
            let y = view.y - shift;
            p.alpha = was * (1.0 - (view.y - y) / 24.0).clamp(0.0, 1.0);
            say(p, t!("Время строк неизвестно, листайте колесом", "Not timed, scroll with the wheel"), SMALL, r(view.x, y, view.w, 15.0), DIM);
        }
        self.words.rows = rows;
        p.alpha = was;
        p.unclip();
        self.ui.view = None;
        if self.words.state == State::Plain {
            self.thumb(p, LIST, view, self.words.end(), shift);
        }
    }

    /// Проигрыш: три точки загораются одна за другой до следующей строки.
    fn words_dots(&mut self, p: &mut Paint, (x, y): (f32, f32)) {
        let many = self.words.dots(self.words_place());
        for n in 0..3 {
            let k = self.ui.tw(Key(Part::Words, "dot", n), 0, (n < many) as u8 as f32, 0.7, EASE);
            let far = 3.6 + 1.0 * k;
            p.oval(r(x + 6.0 + 17.0 * n as f32 - far, y - far, far * 2.0, far * 2.0), fade(INK, 0.28 + 0.72 * k));
        }
    }

    /// Строка в покое: `a` место между часами и полосками музыки. Прежняя уходит вверх, новая приходит снизу.
    pub(super) fn words_idle(&mut self, p: &mut Paint, a: R) {
        let (w, was) = (&self.words, p.alpha);
        let k = if self.still { 1.0 } else { bend(OUT, ((self.now - w.flip) / 0.5) as f32) };
        if w.line.is_empty() && k >= 1.0 || a.w < 8.0 {
            return;
        }
        p.clip(r(a.x, a.y, a.w, a.h));
        for (t, seen, by) in [(&w.was, 1.0 - 1.7 * k, -13.0 * k), (&w.line, k, 13.0 * (1.0 - k))] {
            if seen > 0.004 && !t.is_empty() {
                p.alpha = was * seen;
                p.drift(t, LINE, r(a.x, a.y, w.wide.max(if k < 1.0 { a.w } else { 0.0 }), a.h), by, INK);
            }
        }
        p.unclip();
        p.alpha = was;
    }

    #[cfg(any(test, debug_assertions))]
    pub(super) fn words_report(&self) -> Value {
        let w = &self.words;
        json!({"state": format!("{:?}", w.state), "n": w.n, "rows": w.rows.len(), "cur": w.cur, "free": w.free, "asked": w.asked, "aim": w.aim(), "at": w.cur.map(|n| w.rows[n].pos.x), "line": w.line, "wide": w.wide, "high": w.high, "shift": w.shift(), "near": w.near, "note": w.note, "back": w.back.is_some()})
    }
}

/// Строка в `k` раз мельче, на `by` ниже своего места `a`. На месте буквы стоят на целой точке экрана: едут плавно, а стоят чётко.
fn verse(p: &mut Paint, t: &str, a: R, by: f32, k: f32) {
    if k > 0.999 {
        return p.drift(t, VERSE, a, by, INK);
    }
    p.push((a.x, p.snap(a.y + a.h / 2.0)), (k, k), (0.0, 0.0));
    // и на месте тоже «едет»: иначе Windows поставила бы мелкую строку чуть иначе, и она бы вздрогнула
    p.drift(t, VERSE, a, by / k + f32::MIN_POSITIVE, INK);
    p.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Островок и то, что он просил у программы.
    fn isle(keep: Value) -> (Isle, Arc<Mutex<Vec<Value>>>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let to = sent.clone();
        let act = Box::new(move |v: Value| if v["t"] == "words" || v["t"] == "media" { to.lock().unwrap().push(v) });
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), act, false);
        i.now = 100.0;
        (i, sent)
    }

    /// На паузе место в песне стоит там, где сказано.
    fn song(title: &str, pos: f64, playing: bool) -> Value {
        json!({"t": "media", "title": title, "artist": "б", "playing": playing, "pos": pos, "at": unix(), "dur": 200, "seek": true})
    }

    fn wait(i: &mut Isle, secs: f64) {
        for _ in 0..(secs * 50.0) as usize {
            i.now += 0.02;
            i.overdue();
            i.step(0.02);
        }
    }

    fn answer(n: u64) -> Value {
        json!({"t": "words", "n": n, "state": "ok", "list": [[10, "раз"], [14, "два"], [18, ""], [19, "три"], [23, ""], [40, "четыре"]]})
    }

    #[test]
    fn consent() {
        let (mut i, sent) = isle(json!({}));
        i.heard(&song("а", 5.0, false));
        i.mod_turn("words");
        assert!(i.open && i.tab == Tab::Words && !i.has("words"), "сначала рассказываем, что уйдёт");
        wait(&mut i, 3.0);
        assert!(sent.lock().unwrap().is_empty(), "без согласия не спрашиваем");
        i.words_click(Key(Part::Words, "on", 0));
        wait(&mut i, 1.2);
        let v = sent.lock().unwrap().pop().unwrap();
        assert_eq!((v["t"].as_str(), v["title"].as_str(), v["artist"].as_str(), v["dur"].as_f64()), (Some("words"), Some("а"), Some("б"), Some(200.0)));
        assert_eq!(v.as_object().unwrap().len(), 5, "и больше ничего");
        i.mod_turn("words");
        assert!(!i.has("words") && i.words.state == State::Quiet);
        i.mod_turn("words");
        assert!(i.has("words"), "второй раз не объясняем");
    }

    #[test]
    fn follows() {
        let (mut i, sent) = isle(json!({"words": true}));
        i.heard(&song("а", 5.0, false));
        wait(&mut i, 3.0);
        assert!(sent.lock().unwrap().is_empty(), "страница закрыта: слова никому не нужны");
        i.show(Tab::Words);
        i.heard(&song("б", 5.0, false));
        i.heard(&song("в", 5.0, false));
        wait(&mut i, 0.5);
        assert!(sent.lock().unwrap().is_empty(), "песню могут тут же переключить");
        wait(&mut i, 1.0);
        let v = sent.lock().unwrap().clone();
        assert_eq!((v.len(), &v[0]["title"]), (1, &json!("в")));
        let n = v[0]["n"].as_u64().unwrap();
        i.heard(&answer(n - 1));
        assert_eq!(i.words.state, State::Wait, "ответ о прошлой песне");
        i.heard(&answer(n));
        assert_eq!((i.words.state, i.words.rows.len()), (State::Sync, 6), "вступление и долгий проигрыш остались, секундный нет");
        assert_eq!(i.words.cur, Some(0));
        for (at, cur) in [(9.9, 1), (13.0, 1), (14.0, 2), (18.5, 2), (19.0, 3), (24.0, 4), (39.0, 4), (199.0, 5), (1.0, 0)] {
            i.heard(&song("в", at, false));
            assert_eq!(i.words.cur.map(|c| c.min(5)), Some(cur), "{at}");
        }
        i.words_click(Key(Part::Words, "verse", 3));
        let v = sent.lock().unwrap().pop().unwrap();
        assert_eq!((v["do"].as_str(), v["to"].as_f64()), (Some("seek"), Some(19.05)));
        assert_eq!(i.words.cur, Some(3));
        // музыка кончилась
        i.heard(&json!({"t": "media", "title": null}));
        assert!(i.words.rows.is_empty() && i.words.state == State::Quiet);
        i.heard(&answer(n));
        assert_eq!(i.words.state, State::Quiet);
    }

    #[test]
    fn moves() {
        let (mut i, _) = isle(json!({"words": true}));
        i.show(Tab::Words);
        i.heard(&song("а", 11.0, false));
        i.heard(&answer(i.words.n));
        // рисовать здесь нечем: размеры ставим сами
        i.words.rows.iter_mut().enumerate().for_each(|(n, r)| (r.top, r.high) = (n as f32 * 38.0, 27.0));
        i.words.high = 266.0;
        wait(&mut i, 2.0);
        assert!(!i.words_step(0.02), "доехали и стоим");
        assert_eq!((i.words.aim(), i.words.rows[1].pos.x, i.words.rows[1].lit.x), (LOW, LOW, 1.0));
        i.heard(&song("а", 19.5, false));
        assert!(i.words_step(0.1));
        let at: Vec<f32> = i.words.rows.iter().map(|r| r.pos.x).collect();
        assert!(at[3] > at[4] && at[4] > at[5], "ниже строки трогаются мягче: {at:?}");
        wait(&mut i, 2.0);
        assert!(!i.words_step(0.02) && i.words.rows.iter().all(|r| r.pos.x == i.words.aim()));
        // листаем колесом и возвращаемся к музыке
        i.words_scroll(-240.0);
        wait(&mut i, 1.0);
        assert!(i.words.free.is_some() && i.words.rows[0].pos.x > i.words.rows[3].top - ANCHOR);
        wait(&mut i, 4.0);
        assert!(i.words.free.is_none() && i.words.rows[0].pos.x == i.words.rows[3].top - ANCHOR);
    }

    #[test]
    fn rests() {
        let (mut i, sent) = isle(json!({"words": true, "words.rest": true}));
        let mut web = song("ролик", 11.0, true);
        web["sung"] = json!(false);
        i.heard(&web);
        wait(&mut i, 2.0);
        assert!(sent.lock().unwrap().is_empty(), "ролик из браузера сам слов не ищет");
        i.heard(&song("а", 11.0, true));
        wait(&mut i, 2.0);
        assert_eq!(sent.lock().unwrap().len(), 1);
        let usual = i.w.to;
        i.unpop();
        i.heard(&answer(i.words.n));
        assert_eq!((i.scene, i.words.line.as_str()), (Idle, "раз"));
        i.heard(&song("а", 11.0, false));
        assert_eq!((i.words.line.as_str(), i.w.to <= usual), ("", true), "на паузе островок обычный");
        i.heard(&song("а", 25.0, true));
        assert_eq!(i.words.line, "", "проигрыш");
        i.heard(&song("а", 41.0, true));
        assert_eq!(i.words.line, "четыре");
        i.options_click(Key(Part::Options, "words.rest", 0));
        assert_eq!((i.words.line.as_str(), i.words_wide()), ("", None));
    }

    #[test]
    fn shifting() {
        let (mut i, sent) = isle(json!({"words": true, "words.rest": true}));
        let tap = |i: &mut Isle, key: &'static str| i.words_click(Key(Part::Words, key, 0));
        i.show(Tab::Words);
        i.heard(&song("а", 14.0, false));
        i.heard(&answer(i.words.n));
        assert_eq!(i.words.cur, Some(2));
        tap(&mut i, "bar.late");
        assert_eq!((i.words.cur, late(i.words.shift()).as_str()), (Some(1), "+0,5 с"), "строка ещё не началась");
        // перемотка попадает в ту же строку и со сдвигом
        i.words_click(Key(Part::Words, "verse", 3));
        assert_eq!((sent.lock().unwrap().pop().unwrap()["to"].as_f64(), i.words.cur), (Some(19.55), Some(3)));
        // у другой песни свой сдвиг, а этот помнится
        i.heard(&song("б", 14.0, false));
        assert!(!i.words_moved());
        i.heard(&song("а", 14.0, false));
        assert_eq!(i.words.shift(), 1);
        i.heard(&answer(i.words.n));
        tap(&mut i, "bar.zero");
        assert_eq!((i.words.shift(), i.words.cur, i.words.shifts.len()), (0, Some(2), 0));
        // дальше десяти секунд не уходит, а раньше начала песни не мотает
        (0..50).for_each(|_| tap(&mut i, "bar.early"));
        assert_eq!((late(i.words.shift()).as_str(), i.words.cur), ("−10 с", Some(4)));
        i.words_click(Key(Part::Words, "verse", 1));
        assert_eq!(sent.lock().unwrap().pop().unwrap()["to"].as_f64(), Some(0.05));
        (0..KEPT + 5).for_each(|n| {
            i.heard(&song(&n.to_string(), 1.0, false));
            i.words.set_shift(3);
        });
        assert_eq!((i.words.shifts.len(), late(3).as_str()), (KEPT, "+1,5 с"));
        assert!(!i.keep.contains_key("words.shift") && i.keep.len() == 2, "на диск не пишем: {:?}", i.keep);
        // и строка на свёрнутом островке идёт со сдвигом
        i.heard(&song("в", 13.5, true));
        i.heard(&answer(i.words.n));
        i.shut();
        i.unpop();
        i.words_march();
        assert_eq!(i.words.line, "раз");
        i.words.set_shift(-2);
        i.words_march();
        assert_eq!(i.words.line, "два");
    }

    #[test]
    fn others() {
        let (mut i, sent) = isle(json!({"words": true}));
        let tap = |i: &mut Isle| i.words_click(Key(Part::Words, "bar.other", 0));
        let reply = |i: &mut Isle, of: u64, end: bool| {
            let mut v = answer(i.words.n);
            (v["list"], v["at"], v["of"], v["end"]) = (json!([[1, "пять"], [2, "шесть"]]), json!(if end { 1 } else { 2 }), json!(of), json!(end));
            i.heard(&v);
        };
        i.show(Tab::Words);
        i.heard(&song("а", 11.0, false));
        wait(&mut i, 1.2);
        i.heard(&answer(i.words.n));
        i.words.set_shift(4);
        sent.lock().unwrap().clear();
        tap(&mut i);
        tap(&mut i);
        assert_eq!((i.words.state, i.words_tall()), (State::Wait, HEAD + VIEW), "страница не прыгает");
        wait(&mut i, 1.0);
        let v = std::mem::take(&mut *sent.lock().unwrap());
        assert_eq!((v.len(), &v[0]["other"], &v[0]["title"]), (1, &json!(true), &json!("а")));
        // база молчит или других нет: прежние слова и сдвиг на месте
        let net = json!({"t": "words", "n": i.words.n, "state": "net", "list": null});
        i.heard(&net);
        assert_eq!((i.words.state, i.words.rows.len(), i.words.shift(), i.words.note.1), (State::Sync, 6, 4, true));
        tap(&mut i);
        reply(&mut i, 1, true);
        assert_eq!((i.words.rows.len(), i.words.shift(), i.words.note.0.as_str()), (6, 4, "Других слов в базе нет"));
        tap(&mut i);
        reply(&mut i, 3, false);
        assert_eq!((i.words.rows.len(), i.words.shift(), i.words.note.0.as_str()), (2, 0, "Вариант 2 из 3"));
        tap(&mut i);
        reply(&mut i, 3, true);
        assert_eq!(i.words.note.0, "Это были все, снова первые");
        // песню сменили, пока ждали: о прежней не спрашиваем
        sent.lock().unwrap().clear();
        tap(&mut i);
        i.heard(&song("б", 11.0, false));
        wait(&mut i, 1.5);
        let v = sent.lock().unwrap().clone();
        assert_eq!((v.len(), &v[0]["title"], v[0].get("other")), (1, &json!("б"), None));
    }

    #[test]
    fn tools() {
        let (mut i, _) = isle(json!({"words": true}));
        i.show(Tab::Words);
        i.hover = true;
        i.moved(5.0, 100.0);
        assert!(!i.words.near, "строк нет, и кнопки ни к чему");
        i.heard(&song("а", 11.0, false));
        i.heard(&answer(i.words.n));
        i.moved(6.0, 100.0);
        wait(&mut i, 1.5);
        i.moved(7.0, 100.0);
        wait(&mut i, 1.5);
        assert!(i.words.near);
        wait(&mut i, 1.5);
        assert!(!i.words.near, "курсор замер, и они ушли");
        i.moved(7.0, 100.0);
        assert!(!i.words.near, "не шевельнулся");
    }

    #[test]
    fn cutting() {
        let cut = |t: &str, most: usize| pieces(t, |p| p.chars().count() <= most);
        assert_eq!(cut("раз два три", 20), ["раз два три"]);
        assert_eq!(cut("раз два три, раз два три", 14), ["раз два три,", "раз два три"]);
        for most in [12, 16, 24] {
            let t = "один два три четыре пять шесть семь восемь девять";
            let all = cut(t, most);
            assert!(all.join(" ") == t && all.iter().all(|p| p.chars().count() <= most), "{all:?}");
        }
        assert_eq!(cut("оченьдлинноеслово", 5), ["оченьдлинноеслово"]);
        assert_eq!(cut("", 5), [""]);
    }
}
