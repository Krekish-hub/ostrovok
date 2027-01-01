//! «Заметки»: дела с галочками и напоминания. Время человек пишет прямо в тексте («чай через 20 минут»), понимает его `launch/when.rs`.
//! Хранит `src/jot.rs`. До ближайшего напоминания одно дело на потом, опроса нет. Заметка вне страницы видна только карточкой.
use super::focus::away;
use super::launch::again;
use crate::lang::{plural, L};
use super::launch::when::{self, moment, secs, Told};
use super::pops::{keys, BELLS};
use super::ui::{fade, say, Key, Kind, Part, Roller, Skin, MAIN, PLAIN};
use super::*;
use crate::field::Field;
use crate::jot::{neat, Again, Note, LONG, MANY};
use crate::paint::{r, R, S, TEXT};
use windows::Win32::Graphics::DirectWrite::{DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const BODY: S = S { lines: 3, ..TEXT };
const LINE: S = TEXT;
const SMALL: S = TEXT.size(110);
/// Поле ввода вместе с просветом под ним, самое высокое окошко списка и строка под ним. Без неё списку достаётся её место.
const HEAD: f32 = 46.0;
const LIST: f32 = 158.0;
const FOOT: f32 = 36.0;
const EDGE: f32 = 6.0;
/// Высота страницы с подсказкой, пока заметок нет.
const HINT: f32 = 122.0;
/// Где начинается текст (и в поле, и в строках: новая заметка съезжает ровно вниз) и какой он ширины.
const LEFT: f32 = 38.0;
const WIDE: f32 = 292.0;
/// Высота строки букв.
const STEP: f32 = 17.3;
/// Пружина строк: чуть перелетают и сразу стоят.
const MOVE: (f32, f32) = (300.0, 26.0);

/// Карточка: размер с одной строкой текста, середина кольца, самый широкий текст.
const SIZE: (f32, f32, f32) = (348.0, 104.0, 32.0);
const SPOT: f32 = 54.0;
const CARD: S = S { lines: 3, ..TEXT.size(150).bold() };
const ROOM: f32 = 232.0;

const PLUS: &str = "M12 5.500v13M5.500 12h13";
const CHECK: &str = "M6.500 12.600l3.700 3.700 7.300-8.100";
const CROSS: &str = "M7.500 7.500l9 9M16.500 7.500l-9 9";
/// Две стрелки по кругу: серединой ровно в середине, чтобы проворачивались не вихляя.
const LOOP: &str = "M5 10.500a7.300 7.300 0 0 1 12.600-3.600l1.900 2M19.500 4.500v4.400h-4.400M19 13.500a7.300 7.300 0 0 1-12.600 3.600l-1.900-2M4.500 19.500v-4.400h4.400";

/// Дела на потом: ближайшее напоминание, каретка, сделанные уезжают вниз, убранные забыты, питомец зовёт, файл был занят, убрать «уже 100», карточка назвала следующий раз.
const WHEN: u8 = 0;
const BLINK: u8 = 1;
const SINK: u8 = 2;
const GONE: u8 = 3;
const CALL: u8 = 4;
const READ: u8 = 5;
const FULL: u8 = 6;
const DONE: u8 = 7;

/// Сколько секунд можно передумать.
const BACK: f64 = 6.0;
const LATER: i64 = 600;
const LONGER: i64 = 3600;
/// Сколько качается колокольчик после каждого зова.
const SWING: f64 = 2.2;
/// Опоздали меньше чем на столько секунд: ещё не «было».
const SOON: i64 = 90;
/// Пишет что-то: столько секунд напоминание подождёт.
const POLITE: f64 = 20.0;
/// «Каждые 2 часа» опоздало больше чем на столько секунд: человек отходил или компьютер спал, считаем заново.
const PAUSE: i64 = 600;
/// Сколько перелистывается время повтора вместе с остывающим цветом.
const FLIP: f64 = 1.1;
/// Сколько карточка повтора стоит после «Готово»: успеть прочесть следующий раз.
const TELL: f64 = 1.9;

const TRY: [L; 3] = [L("Чай через 20 минут", "Tea in 20 minutes"), L("Таблетки каждый день в 9:00", "Pills every day at 9:00"), L("Купить молоко", "Buy milk")];

struct Row {
    id: usize,
    note: Note,
    /// Убрана, но ещё можно вернуть: место в списке держит, высоты у неё нет.
    gone: bool,
    /// Ширина каждой строчки текста: по ним бежит зачёркивание. Пусто: ещё не мерили.
    lines: Vec<f32>,
    y: Spring,
    h: Spring,
    tick: Tw,
    line: Tw,
    /// С какого времени едет из поля.
    born: f64,
    /// Переезжает через соседей: рисуется поверх и прозрачнее.
    fly: bool,
    /// Сжимается или разворачивается обратно.
    fold: bool,
    /// Повторяющуюся отметили: с этого времени она зачёркивается, а потом черта убегает обратно.
    turn: f64,
    /// Когда у повтора сменилось время и каким оно было: стрелки проворачиваются, новое перелистывается.
    flip: (f64, Option<i64>),
}

impl Row {
    fn new(id: usize, note: Note) -> Row {
        let done = note.done as u8 as f32;
        Row { id, note, gone: false, lines: Vec::new(), y: Spring::at(0.0), h: Spring::at(0.0), tick: Tw::at(done), line: Tw::at(done), born: -9.0, fly: false, fold: false, turn: -9.0, flip: (-9.0, None) }
    }

    /// Насколько видны галочка и черта.
    fn marks(&self, now: f64) -> (f32, f32) {
        let (t, [a, b, c, d]) = ((now - self.turn) as f32, beat(self.lines.len()));
        if t > d + 0.1 {
            return (self.tick.x(now), self.line.x(now));
        }
        // анимации выключены: отметка просто постоит секунду, чтобы было видно и можно было передумать
        if self.flip.0 < self.turn {
            let k = (t < 1.0) as u8 as f32;
            return (k, k);
        }
        (keys(t, &[(0.0, 0.0), (0.4, 1.0), (c, 1.0), (d + 0.1, 0.0)]), strike(t, [a, b, c, d]))
    }

    fn waits(&self) -> bool {
        !self.gone && !self.note.done && !self.note.told && self.note.at.is_some()
    }

    fn due(&self, now: i64) -> bool {
        self.waits() && self.note.at.is_some_and(|at| at <= now)
    }

    /// Напоминает каждые столько минут.
    fn hourly(&self) -> Option<i32> {
        if let Some(Again::Every(m)) = self.note.again { Some(m) } else { None }
    }
}

/// Карточка напоминания: о чём она, слова и сколько в них строк.
struct Card {
    ids: Vec<usize>,
    serial: usize,
    single: Option<(i64, Option<Again>)>,
    name: String,
    sub: String,
    lines: f32,
    /// Повтор отметили: когда и какой раз следующий.
    won: Option<(f64, String)>,
}

pub struct Jot {
    list: Vec<Row>,
    next: usize,
    /// Файл прочитан: иначе он занят, и писать поверх нельзя.
    ready: bool,
    new: Field,
    edit: Field,
    /// Какую заметку правят, 0: никакую. Второе: слова времени тоже в поле, и без них напоминания не будет.
    on: (usize, bool),
    /// Что было в поле до правки.
    was: String,
    /// Клавиатура у этой страницы.
    held: bool,
    /// Последние слова рядом с полем: видны, пока гаснут. И со стрелками повтора ли они.
    chip: String,
    loops: bool,
    roll: Roller,
    view: Spring,
    /// Заметок уже `MANY`: до какого времени об этом говорим.
    full: f64,
    /// Строки, на которые показывает карточка, вспыхивают.
    lit: (Vec<usize>, f64),
    /// Остаётся после ухода карточки, пока та гаснет.
    card: Option<Card>,
    /// The session-only identity survives module reset so held buttons cannot target a new card.
    card_serial: usize,
    /// Карточка на островке.
    up: bool,
    since: f64,
    called: f64,
    calls: u8,
    away: bool,
    /// С какого времени напоминание вежливо ждёт, пока допишут.
    polite: Option<f64>,
}

impl Default for Jot {
    fn default() -> Jot {
        Jot {
            list: Vec::new(), next: 1, ready: false, new: Field::default(), edit: Field::default(), on: (0, false), was: String::new(), held: false, chip: String::new(), loops: false, roll: Roller::default(), view: Spring::at(0.0),
            full: -9.0, lit: (Vec::new(), -9.0), card: None, card_serial: 0, up: false, since: -9.0, called: -9.0, calls: 0, away: false, polite: None,
        }
    }
}

/// Ход черты повтора: побежала, дошла, постояла, убежала обратно. Длинный текст зачёркивается дольше.
fn beat(lines: usize) -> [f32; 4] {
    let long = 0.18 + 0.13 * lines.clamp(1, 3) as f32;
    [0.14, 0.14 + long, 0.32 + long, 0.32 + 1.8 * long]
}

fn strike(t: f32, [a, b, c, d]: [f32; 4]) -> f32 {
    keys(t, &[(0.0, 0.0), (a, 0.0), (b, 1.0), (c, 1.0), (d, 0.0)])
}

/// «заметка купить молоко», «напомни в 18:30 позвонить»: что записать и когда напомнить.
pub fn asked(q: &str, now: &Moment) -> Option<Note> {
    let q = neat(q);
    let (first, tail) = q.split_once(' ')?;
    let remind = matches!(first.to_lowercase().trim_end_matches([',', ':']), "напомни" | "напомнить" | "remind");
    if !remind && !matches!(first.to_lowercase().trim_end_matches([',', ':']), "заметка" | "заметку" | "запиши" | "note" | "todo") {
        return None;
    }
    if let Some(t) = when::read(if remind { &q } else { tail }, now) {
        return Some(noted(t));
    }
    let text = ["мне ", "me to ", "me "].iter().find_map(|t| tail.strip_prefix(t)).unwrap_or(tail).to_string();
    (text.chars().any(char::is_alphanumeric) && !matches!(text.as_str(), "мне" | "me" | "to")).then(|| Note { text, ..Default::default() })
}

fn noted(t: Told) -> Note {
    Note { text: named(t.text), at: Some(t.at), again: t.again, ..Default::default() }
}

/// Когда напомнить, словами. Их же дописываем в поле, когда заметку правят.
fn spell(at: i64, again: Option<Again>, now: &Moment) -> String {
    again.map_or_else(|| when::say(at, now), again::say)
}

/// «через 10 минут» и больше ни слова: тоже напоминание.
fn named(text: String) -> String {
    if text.is_empty() { t!("Напоминание", "Reminder").into() } else { text }
}

fn many(n: usize) -> String {
    format!("{n} {}", [t!("заметка", "note"), t!("заметки", "notes"), t!("заметок", "notes")][plural(n as u64)])
}

/// Не длиннее, чем хранит файл: вставить могли и книгу.
fn fit(f: &mut Field) {
    let t = f.string();
    if t.chars().count() > LONG {
        f.set(&t.chars().take(LONG).collect::<String>());
    }
}

impl Isle {
    fn jot_key(name: &'static str, n: usize) -> Key {
        Key(Part::Jot, name, n)
    }

    pub(super) fn jot_on(&self) -> bool {
        self.flag("jot", false)
    }

    // ---------- список ----------

    /// Островок открылся или модуль добавили: прочитать записанное.
    pub(super) fn jot_open(&mut self) {
        if !self.jot_on() || self.jot.ready {
            return;
        }
        let Some(notes) = crate::jot::read() else {
            return self.later(Due::Own(Part::Jot, READ), 3.0);
        };
        // пока файл был занят, могли записать и новое: оно сверху
        let fresh = !self.jot.list.is_empty();
        self.jot.ready = true;
        let now = secs(&self.time());
        for mut n in notes.into_iter().take(MANY.saturating_sub(self.jot.list.len())) {
            let id = self.jot_id();
            n.at = n.at.or(n.again.map(|a| a.next(now)));
            self.jot.list.push(Row::new(id, n));
        }
        if fresh {
            self.jot_save();
        }
        self.jot_fit(true);
        self.jot_count();
    }

    fn jot_id(&mut self) -> usize {
        self.jot.next += 1;
        self.jot.next - 1
    }

    /// Модуль убрали: файл остаётся, в памяти ничего.
    pub(super) fn jot_away(&mut self) {
        self.jot_drop(false);
        if self.jot.up {
            self.jot.up = false;
            self.unpop();
        }
        [WHEN, BLINK, SINK, GONE, CALL, READ, FULL, DONE].into_iter().for_each(|n| self.never(Due::Own(Part::Jot, n)));
        let card_serial = self.jot.card_serial;
        self.jot = Jot { card_serial, ..Default::default() };
    }

    fn jot_save(&self) {
        if self.jot.ready {
            crate::jot::save(&self.jot.list.iter().filter(|r| !r.gone).map(|r| r.note.clone()).collect::<Vec<_>>());
        }
    }

    fn jot_at(&self, id: usize) -> Option<usize> {
        self.jot.list.iter().position(|r| r.id == id)
    }

    fn jot_live(&self) -> usize {
        self.jot.list.iter().filter(|r| !r.gone).count()
    }

    fn jot_dones(&self) -> usize {
        self.jot.list.iter().filter(|r| !r.gone && r.note.done).count()
    }

    /// Высота строки `n`, когда она стоит на месте.
    fn jot_high(&self, n: usize) -> f32 {
        let row = &self.jot.list[n];
        let edit = row.id == self.jot.on.0;
        let lines = if edit { 1 } else { row.lines.len().max(1) } as f32;
        let time = if edit { self.jot_hint(&self.jot.edit).is_some() } else { row.note.at.is_some() && !row.note.done };
        (17.0 + STEP * lines + if time { 15.0 } else { 0.0 }).round()
    }

    /// Расставить строки по местам. `now`: сразу, без движения.
    fn jot_fit(&mut self, now: bool) {
        self.jot_measure();
        let mut y = 0.0;
        for n in 0..self.jot.list.len() {
            let h = if self.jot.list[n].gone { 0.0 } else { self.jot_high(n) };
            let row = &mut self.jot.list[n];
            (row.y.to, row.h.to) = (y, h);
            if now || self.still {
                (row.y, row.h) = (Spring::at(y), Spring::at(h));
            }
            y += h;
        }
        let room = self.jot_room();
        self.jot.view.to = y.min(room);
        if now || self.still {
            self.jot.view = Spring::at(y.min(room));
        }
        self.jot.roll.fit(y - room);
        self.live = true;
    }

    fn jot_room(&self) -> f32 {
        if self.jot_foot() { LIST } else { LIST + FOOT - EDGE }
    }

    /// Сколько строчек в каждом тексте и какой они ширины. Без окна (в тестах) считаем по буквам.
    fn jot_measure(&mut self) {
        if self.jot.list.iter().all(|r| !r.lines.is_empty()) {
            return;
        }
        let mut p = self.p.take();
        for row in self.jot.list.iter_mut().filter(|r| r.lines.is_empty()) {
            row.lines = match &mut p {
                Some(p) => rows(p, &row.note.text, BODY, WIDE, STEP),
                None => vec![WIDE; (row.note.text.chars().count() / 42 + 1).min(3)],
            };
        }
        self.p = p;
    }

    /// Новая заметка сверху. `wait`: через сколько секунд она поедет из поля.
    pub(super) fn jot_put(&mut self, note: Note, wait: f64) -> bool {
        let text = neat(&note.text);
        if text.is_empty() {
            return false;
        }
        if self.jot_live() >= MANY {
            self.jot.full = self.now + 3.0;
            self.later(Due::Own(Part::Jot, FULL), 3.0);
            return false;
        }
        let id = self.jot_id();
        self.jot.list.insert(0, Row { born: self.now + wait, ..Row::new(id, Note { text, ..note }) });
        self.jot_fit(false);
        let row = &mut self.jot.list[0];
        row.h = Spring::at(row.h.to);
        if !self.still {
            row.y.x = 2.0 - HEAD;
        }
        self.jot.roll.reveal(0.0, 0.0, self.jot.view.to);
        self.jot_changed();
        true
    }

    /// Список стал другим: записать, пересчитать напоминания и размер островка.
    fn jot_changed(&mut self) {
        self.jot_save();
        self.jot_count();
        self.go();
    }

    /// Галочка. Строка сначала зачёркивается на глазах, а потом уже едет к сделанным.
    pub(super) fn jot_tick(&mut self, id: usize) {
        let (now, still) = (self.now, self.still);
        let Some(n) = self.jot_at(id) else { return };
        if let Some(a) = self.jot.list[n].note.again {
            return self.jot_turn(n, a);
        }
        let row = &mut self.jot.list[n];
        let done = !row.note.done;
        row.note.done = done;
        let (to, long) = (done as u8 as f32, 0.2 + 0.14 * row.lines.len() as f32);
        row.tick.go(now, to, if still { 0.0 } else if done { 0.42 } else { 0.2 }, 0.0, if done { LINE_IN } else { EASE });
        row.line.go(now, to, if still { 0.0 } else { long }, if done && !still { 0.18 } else { 0.0 }, EASE_BOTH);
        self.jot_fit(false);
        self.later(Due::Own(Part::Jot, SINK), if still { 0.0 } else if done { 0.3 + long as f64 } else { 0.35 });
        // последнее дело сделано: есть чему радоваться. Повторы делом не считаются, им конца нет
        if done && self.jot.list.iter().all(|r| r.gone || r.note.done || r.note.again.is_some()) {
            self.later(Due::Party, 0.45);
        }
        self.jot_changed();
    }

    /// Галочка у повтора: этот раз сделан, ждём следующего, а строка остаётся на месте.
    fn jot_turn(&mut self, n: usize, again: Again) {
        let (now, still, t) = (self.now, self.still, secs(&self.time()));
        let row = &mut self.jot.list[n];
        let [_, _, c, d] = beat(row.lines.len());
        let old = row.flip.1.filter(|_| now - row.turn < (d + 0.1) as f64);
        if let Some(old) = old {
            // щёлкнули ещё раз, пока черта на глазах: передумали
            let (tick, line) = row.marks(now);
            let long = if still { 0.0 } else { 0.2 };
            (row.tick, row.line, row.turn) = (Tw::at(tick), Tw::at(line), -9.0);
            row.tick.go(now, 0.0, long, 0.0, EASE);
            row.line.go(now, 0.0, long, 0.0, EASE);
            row.flip = (if still { now - FLIP } else { now }, row.note.at.replace(old));
        } else {
            // сделали заранее: пропускаем тот раз, который впереди. «Каждые 2 часа» считаем от сейчас
            let from = if matches!(again, Again::Every(_)) { t } else { row.note.at.map_or(t, |at| at.max(t)) };
            let old = row.note.at.replace(again.next(from));
            (row.turn, row.flip) = (now, (if still { now - FLIP } else { now + c as f64 }, old));
        }
        self.jot_changed();
    }

    /// Сделанные вниз, возвращённые к делам. Порядок остальных не меняется.
    fn jot_sink(&mut self) {
        let ids: Vec<usize> = self.jot.list.iter().map(|r| r.id).collect();
        let mut all = std::mem::take(&mut self.jot.list);
        // сделанная только что встаёт первой среди сделанных, возвращённая последней среди дел
        all.sort_by_key(|r| r.note.done);
        self.jot.list = all;
        for (n, id) in ids.iter().enumerate() {
            let Some(at) = self.jot_at(*id) else { continue };
            // сосед, которого только подвинули, едет обычным образом
            self.jot.list[at].fly |= at.abs_diff(n) > 1 || at > n && self.jot.list[at].note.done;
        }
        self.jot_fit(false);
        self.jot_save();
    }

    /// Убрать: место помнится, пока можно вернуть.
    fn jot_remove(&mut self, which: impl Fn(&Row) -> bool) {
        for r in self.jot.list.iter_mut().filter(|r| !r.gone && which(r)) {
            (r.gone, r.fold) = (true, true);
        }
        self.later(Due::Own(Part::Jot, GONE), BACK);
        self.jot_fit(false);
        self.jot_changed();
    }

    fn jot_gone(&self) -> usize {
        self.jot.list.iter().filter(|r| r.gone).count()
    }

    /// Время вышло: убранное забываем.
    fn jot_forget(&mut self) {
        self.jot.list.retain(|r| !r.gone);
        self.jot_fit(false);
        self.go();
    }

    // ---------- поле ----------

    pub(super) fn jot_held(&self) -> bool {
        self.jot.held
    }

    /// Курсор ушёл, а человек ещё пишет: страница остаётся.
    pub(super) fn jot_stays(&self) -> bool {
        self.jot.held && self.focused(true)
    }

    pub(super) fn jot_take(&mut self) {
        if !self.jot.held {
            self.jot.held = true;
            self.focus(true, false);
        }
    }

    /// Отдать клавиатуру. `keep`: её уже забрало другое окно. Недописанная новая заметка остаётся в поле, правка записывается.
    pub(super) fn jot_drop(&mut self, keep: bool) {
        self.jot_edited(true);
        if std::mem::take(&mut self.jot.held) {
            self.never(Due::Own(Part::Jot, BLINK));
            self.focus(false, keep);
            // курсор мог уйти, пока писали: тогда островок ждал только клавиатуру
            if self.open && !self.hover {
                self.later(Due::Leave, 0.45);
            }
            self.live = true;
        }
    }

    /// Какое время поняли в поле.
    fn jot_hint(&self, f: &Field) -> Option<Told> {
        when::read(&neat(&f.string()), &self.time())
    }

    fn jot_add(&mut self) {
        let note = self.jot_hint(&self.jot.new).map_or_else(|| Note { text: self.jot.new.string(), ..Default::default() }, noted);
        if self.jot_put(note, 0.0) {
            self.jot.new.set("");
        }
    }

    /// Править на месте. Время напоминания дописываем словами: так же его и меняют.
    fn jot_edit(&mut self, id: usize) {
        self.jot_edited(true);
        let Some(n) = self.jot_at(id).filter(|n| !self.jot.list[*n].gone) else { return };
        let (note, now) = (self.jot.list[n].note.clone(), self.time());
        let full = note.at.filter(|at| note.again.is_some() || !note.told && !note.done && *at > secs(&now)).map(|at| (at, format!("{} {}", note.text, spell(at, note.again, &now))));
        // слова должны прочитаться обратно в то же самое, иначе время не трогаем
        let full = full.filter(|(at, t)| when::read(t, &now).is_some_and(|r| r.again == note.again && (r.again.is_some() || r.at / 60 == at / 60) && r.text == note.text));
        self.jot.on = (id, full.is_some());
        self.jot.was = full.map_or(note.text, |f| f.1);
        self.jot.edit.set(&self.jot.was);
        self.jot_take();
        self.jot_fit(false);
        // строку, которую правят, видно целиком
        let row = &self.jot.list[n];
        self.jot.roll.reveal(row.y.to, row.y.to + row.h.to, self.jot.view.to);
        self.go();
    }

    /// Правка кончилась. `keep`: записать, а не бросить. Стёрли всё: заметку убираем, вернуть её ещё можно.
    fn jot_edited(&mut self, keep: bool) {
        let (id, timed) = std::mem::take(&mut self.jot.on);
        let Some(n) = self.jot_at(id) else { return };
        let text = neat(&self.jot.edit.string());
        if keep && text.is_empty() {
            return self.jot_remove(|r| r.id == id);
        }
        if keep && text != self.jot.was {
            let (new, now) = (self.jot_hint(&self.jot.edit), self.now);
            let row = &mut self.jot.list[n];
            match new.map(noted) {
                // повтор прежний, правили текст: ближайший раз остаётся, его могли и отложить
                Some(new) if new.again.is_some() && new.again == row.note.again => row.note.text = new.text,
                Some(new) => {
                    // сделанная стала повтором: дело снова ждёт
                    let up = row.note.done && new.again.is_some();
                    row.note = Note { done: row.note.done && !up, ..new };
                    if up {
                        row.tick.go(now, 0.0, 0.2, 0.0, EASE);
                        row.line.go(now, 0.0, 0.2, 0.0, EASE);
                        self.later(Due::Own(Part::Jot, SINK), 0.35);
                    }
                }
                None => {
                    row.note.text = text;
                    if timed {
                        (row.note.at, row.note.again) = (None, None);
                    }
                }
            }
            let row = &mut self.jot.list[n];
            row.lines.clear();
            self.jot_save();
            self.jot_count();
        }
        self.jot_fit(false);
        self.go();
    }

    pub(super) fn jot_press(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let editing = self.jot.on.0 != 0;
        match vk {
            VK_ESCAPE if editing => {
                self.jot_edited(false);
                self.jot_drop(false);
            }
            VK_ESCAPE if !self.jot.new.text.is_empty() => self.jot.new.set(""),
            VK_ESCAPE => self.jot_drop(false),
            VK_RETURN if editing => self.jot_drop(false),
            VK_RETURN => self.jot_add(),
            _ => {
                let f = if editing { &mut self.jot.edit } else { &mut self.jot.new };
                f.key(vk, ctrl, shift);
                fit(f);
                self.jot_typed();
            }
        }
    }

    pub(super) fn jot_letter(&mut self, c: u16) {
        let f = if self.jot.on.0 != 0 { &mut self.jot.edit } else { &mut self.jot.new };
        // половинки смайлика приходят по одной, поэтому место на вторую всегда есть
        if f.string().chars().count() < LONG && f.letter(c) {
            self.jot_typed();
        }
    }

    fn jot_typed(&mut self) {
        // под строкой, которую правят, появляется или пропадает время
        if self.jot.on.0 != 0 {
            self.jot_fit(false);
            self.go();
        }
    }

    pub(super) fn jot_slid(&mut self, k: Key, x: f32, done: bool) {
        let fresh = !self.jot.held || self.jot.on.0 != k.2;
        if k.2 == 0 {
            self.jot_edited(true);
        }
        self.jot_take();
        if let Some(mut p) = self.p.take() {
            let keep = !fresh && self.ui.held.is_some() && !done;
            if k.2 == 0 {
                self.jot.new.press(&mut p, LINE, x * 368.0 - LEFT, keep);
            } else {
                self.jot.edit.press(&mut p, LINE, x * WIDE, keep);
            }
            self.p = Some(p);
        }
    }

    pub(super) fn jot_scroll(&mut self, d: f32) {
        self.jot.roll.turn(-d * 45.0 / 120.0 * 1.5);
    }

    // ---------- нажатия ----------

    fn jot_card_accepts(&self, k: Key) -> bool {
        let Some(c) = self.jot.card.as_ref().filter(|c| self.jot.up && self.pop == Some(Done) && c.serial == k.2 && c.won.is_none()) else { return false };
        if let [id] = &c.ids[..] {
            let Some((at, again)) = c.single else { return false };
            let now = secs(&self.time());
            let valid = self.jot.list.iter().any(|r| r.id == *id && r.due(now) && r.note.at == Some(at) && r.note.again == again && r.note.text == c.name);
            return valid && match k.1 {
                "yes" | "later" => true,
                "later-hour" => again.is_none(),
                _ => false,
            };
        }
        c.ids.len() > 1 && matches!(k.1, "fine" | "see")
    }

    pub(super) fn jot_click(&mut self, k: Key) {
        if matches!(k.1, "yes" | "later" | "later-hour" | "fine" | "see") && !self.jot_card_accepts(k) {
            return;
        }
        match k.1 {
            "tick" => self.jot_tick(k.2),
            "text" => self.jot_edit(k.2),
            "drop" => self.jot_remove(|r| r.id == k.2),
            "clean" => self.jot_remove(|r| r.note.done),
            "back" => {
                self.jot.list.iter_mut().for_each(|r| r.gone = false);
                self.never(Due::Own(Part::Jot, GONE));
                self.jot_fit(false);
                self.jot_changed();
            }
            "try" => {
                self.jot.new.set(&TRY[k.2.min(TRY.len() - 1)]);
                self.jot_take();
            }
            "yes" if self.jot_won() => self.hop(9.0, 1.4),
            "yes" => {
                let ids = self.jot_close();
                self.hop(9.0, 1.4);
                for id in ids {
                    self.jot_tick(id);
                }
            }
            "later" | "later-hour" => {
                let at = secs(&self.time()) + if k.1 == "later-hour" { LONGER } else { LATER };
                let ids = self.jot_close();
                self.jot.list.iter_mut().filter(|r| ids.contains(&r.id)).for_each(|r| r.note.at = Some(at));
                self.jot_changed();
            }
            "fine" => self.unpop(),
            "see" => self.jot_body(),
            _ => {}
        }
    }

    /// Карточка уходит, а что с её заметками, решает нажатая кнопка.
    fn jot_close(&mut self) -> Vec<usize> {
        self.jot.up = false;
        self.unpop();
        self.jot.card.as_ref().map_or(Vec::new(), |c| c.ids.clone())
    }

    /// «Готово» у повтора: карточка на глазах вычёркивает этот раз, говорит следующий и уходит сама.
    fn jot_won(&mut self) -> bool {
        let Some(&[id]) = self.jot.card.as_ref().map(|c| &c.ids[..]) else { return false };
        let Some(n) = self.jot_at(id).filter(|n| self.jot.list[*n].note.again.is_some()) else { return false };
        // строка могла ещё показывать прошлую галочку: эта новая, а не «передумали»
        self.jot.list[n].turn = -9.0;
        self.jot_tick(id);
        let (at, now) = (self.jot.list[n].note.at.unwrap_or(0), self.time());
        if let Some(c) = &mut self.jot.card {
            c.won = Some((self.now, f!("Следующий раз {}", "Next time {}", when::say(at, &now))));
        }
        // ответили: ни питомцу, ни звонку звать больше незачем
        (self.jot.calls, self.house.bells) = (0, 0);
        self.later(Due::Own(Part::Jot, DONE), TELL);
        true
    }

    /// Щёлкнули по самой карточке: на страницу, а там её строки вспыхнут.
    pub(super) fn jot_body(&mut self) {
        let ids = self.jot.card.as_ref().map_or(Vec::new(), |c| c.ids.clone());
        self.show(Tab::Jot);
        if let Some(row) = self.jot.list.iter().find(|r| ids.contains(&r.id)) {
            let (from, to) = (row.y.to, row.y.to + row.h.to);
            self.jot.roll.reveal(from, to, self.jot.view.to);
        }
        self.jot.lit = (ids, self.now + 0.25);
    }

    // ---------- напоминания ----------

    /// Завести ожидание до ближайшего. Зовётся и раз в минуту: компьютер мог спать, а часы могли перевести.
    pub(super) fn jot_count(&mut self) {
        let alone = self.jot_alone();
        self.jot_plan(alone);
    }

    /// «Каждые 2 часа» пора, а за компьютером никого. О человеке спрашиваем только тогда.
    fn jot_alone(&self) -> bool {
        let now = secs(&self.time());
        self.jot.list.iter().any(|r| r.hourly().is_some() && r.due(now)) && away()
    }

    fn jot_plan(&mut self, alone: bool) {
        let what = Due::Own(Part::Jot, WHEN);
        let t = self.time();
        let now = secs(&t);
        // человек вернулся нескоро, компьютер спал или часы перевели назад: считаем заново от сейчас
        let mut moved = false;
        for r in self.jot.list.iter_mut().filter(|_| self.pop != Some(Done)) {
            let (Some(m), Some(at)) = (r.hourly(), r.note.at) else { continue };
            if !alone && now - at > PAUSE || at - now > m as i64 * 60 {
                r.note.at = Some(Again::Every(m).next(now));
                moved = true;
            }
        }
        if moved {
            self.jot_save();
        }
        // сначала уйдёт карточка, которая уже висит. Нет человека: о нём спросим через минуту, вместе с часами
        let next = self.jot.list.iter().filter(|r| r.waits() && !(alone && r.hourly().is_some() && r.due(now))).filter_map(|r| r.note.at).min().filter(|_| self.pop != Some(Done));
        let Some(at) = next else { return self.never(what) };
        let left = (at - secs(&t)) as f64 - t.ms as f64 / 1000.0;
        // давно просроченному дадим островку сперва показаться и закрыть прежнюю карточку
        let left = if left < -2.0 { 1.2 } else { left.max(0.0) } + 0.02;
        // подошедшее уже ждёт своей очереди: не отодвигаем его каждым вызовом
        if !self.due.iter().any(|d| d.0 == what && d.1 <= self.now + left) || left > 2.0 {
            self.later(what, left);
        }
    }

    /// Пора напомнить: одна карточка обо всём, что подошло.
    fn jot_ring(&mut self) {
        let (now, alone) = (secs(&self.time()), self.jot_alone());
        let ids: Vec<usize> = self.jot.list.iter().filter(|r| r.due(now) && !(alone && r.hourly().is_some())).map(|r| r.id).collect();
        // часы перевели назад, или висит чужая карточка: спросим снова, когда она уйдёт
        if ids.is_empty() || self.pop == Some(Done) {
            return self.jot_count();
        }
        // человек пишет или несёт файл: даём закончить, но не вечно
        let since = *self.jot.polite.get_or_insert(self.now);
        if (self.launch_held() || self.sky_held() || self.knobs_held() || self.jot.held || self.near) && self.now - since < POLITE {
            return self.later(Due::Own(Part::Jot, WHEN), 2.0);
        }
        self.jot.polite = None;
        self.jot_drop(false);
        self.jot.card = Some(self.jot_card(ids, now));
        self.focus_yields();
        self.open = false;
        (self.jot.up, self.jot.since, self.jot.called, self.jot.calls) = (true, self.now, self.now, 4);
        self.wake();
        self.popup(Done, 60.0);
        self.later(Due::Own(Part::Jot, CALL), 0.35);
        self.ring_bells();
    }

    /// Слова карточки.
    fn jot_card(&mut self, ids: Vec<usize>, now: i64) -> Card {
        let t = moment(now);
        let mine: Vec<&Note> = self.jot.list.iter().filter(|r| ids.contains(&r.id)).map(|r| &r.note).collect();
        // пропущенных раз могло быть много, говорим о последнем. «Каждые 2 часа» не опаздывает
        let last = |n: &Note| n.at.map_or(now, |at| n.again.map_or(at, |a| a.last(at, now)));
        let late = mine.iter().any(|n| !matches!(n.again, Some(Again::Every(_))) && now - last(n) >= SOON);
        let (name, sub) = match mine[..] {
            [n] => {
                let at = last(n);
                let sub = match n.again.filter(|a| a.fits(at)) {
                    _ if late => when::past(at, &t),
                    Some(a) => again::say(a),
                    None => f!("напоминание на {}", "reminder for {}", when::hours(&moment(at))),
                };
                let mut c = sub.chars();
                (n.text.clone(), c.next().map_or(String::new(), |a| a.to_uppercase().chain(c).collect()))
            }
            _ => {
                let n = mine.len();
                let word = [t!("напоминание", "reminder"), t!("напоминания", "reminders"), t!("напоминаний", "reminders")][plural(n as u64)];
                (if late { f!("Пропущено {n} {word}", "{n} {word} missed") } else { f!("Сразу {n} {word}", "{n} {word} at once") }, mine.iter().take(9).map(|n| n.text.as_str()).collect::<Vec<_>>().join(", "))
            }
        };
        let lines = self.p.as_mut().map_or(1.0, |p| (p.measure(&name, CARD, ROOM).1 / 20.0).round().clamp(1.0, 3.0));
        let single = match mine[..] {
            [n] => n.at.map(|at| (at, n.again)),
            _ => None,
        };
        self.jot.card_serial = self.jot.card_serial.wrapping_add(1).max(1);
        Card { ids, serial: self.jot.card_serial, single, name, sub, lines, won: None }
    }

    /// Место заняла карточка таймера или «Фокуса»: напоминание вернётся после неё.
    pub(super) fn jot_yields(&mut self) {
        self.jot.up = false;
        self.jot.card = None;
    }

    /// Как у «Фокуса», только ждёт сколько угодно: напоминание не должно пропасть, пока человек обедает.
    pub(super) fn jot_waits(&mut self) -> Option<f64> {
        if !self.jot.up {
            return None;
        }
        let was = std::mem::replace(&mut self.jot.away, away());
        match () {
            _ if self.jot.away || self.hover => Some(3.0),
            _ if was => Some(30.0),
            _ => None,
        }
    }

    pub(super) fn jot_due(&mut self, n: u8) {
        match n {
            WHEN => self.jot_ring(),
            SINK => self.jot_sink(),
            GONE => self.jot_forget(),
            READ => self.jot_open(),
            DONE if self.jot.up && self.jot.card.as_ref().is_some_and(|c| c.won.is_some()) => {
                self.jot_close();
            }
            CALL if self.jot.up && self.jot.calls > 0 => {
                self.jot.calls -= 1;
                self.jot.called = self.now;
                self.hop(9.0, 1.4);
                if !self.still {
                    let (now, luck) = (self.now, &mut self.luck);
                    self.pet.stars(now, 3, &mut || lucky(luck));
                }
                self.later(Due::Own(Part::Jot, CALL), 6.0);
            }
            _ => {}
        }
    }

    /// Зовётся в конце `go`.
    pub(super) fn jot_scene(&mut self) {
        if !(self.scene == Open && self.tab == Tab::Jot) {
            if self.jot.held || self.jot.on.0 != 0 {
                self.jot_drop(false);
            }
            self.jot.lit.0.clear();
        }
        if self.pop == Some(Done) {
            return;
        }
        if std::mem::take(&mut self.jot.up) {
            // карточку закрыли или она ушла сама: об этом напомнили
            let ids = self.jot.card.as_ref().map_or(Vec::new(), |c| c.ids.clone());
            let now = secs(&self.time());
            for r in self.jot.list.iter_mut().filter(|r| ids.contains(&r.id)) {
                match r.note.again {
                    // не ответили: этот раз прошёл, ждём следующего
                    Some(a) => r.note.at = r.note.at.map(|at| if at > now { at } else { a.next(now) }),
                    None => r.note.told = true,
                }
            }
            self.jot_save();
        }
        self.jot_count();
    }

    pub(super) fn jot_step(&mut self, dt: f32) -> bool {
        let (now, dt) = (self.now, if self.still { 1.0 } else { dt });
        let j = &mut self.jot;
        let mut busy = j.roll.step(dt) | j.view.go(dt, MOVE);
        for r in &mut j.list {
            if now < r.born {
                busy = true;
                continue;
            }
            let moves = r.y.go(dt, MOVE);
            r.fly &= moves;
            let folds = r.h.go(dt, MOVE);
            r.fold &= folds || r.gone;
            busy |= moves | folds | r.tick.busy(now) | r.line.busy(now) | (now < r.turn.max(r.flip.0) + FLIP);
        }
        busy |= j.up && j.card.as_ref().and_then(|c| c.won.as_ref()).is_some_and(|w| now - w.0 < 1.4);
        busy |= j.lit.0.iter().any(|_| now - j.lit.1 < 1.5);
        busy | (j.up && !self.still && now - j.called < SWING)
    }

    // ---------- размеры ----------

    /// Строка под списком нужна: есть что вернуть или убрать.
    fn jot_foot(&self) -> bool {
        self.jot_gone() > 0 || self.jot_dones() > 0
    }

    pub(super) fn jot_tall(&self) -> f32 {
        let list = if self.jot_live() == 0 { HINT } else { self.jot.view.to + if self.jot_foot() { 0.0 } else { EDGE } };
        HEAD + list + if self.jot_foot() { FOOT } else { 0.0 }
    }

    pub(super) fn jot_size(&self) -> Option<(f32, f32, f32)> {
        self.jot.card.as_ref().map(|c| (SIZE.0, SIZE.1 + 20.0 * (c.lines - 1.0), SIZE.2))
    }

    /// Где питомец сидит на карточке: в кольце.
    pub(super) fn jot_seat(&self) -> Option<(f32, f32, f32)> {
        self.jot_size().map(|s| (SPOT - s.0 / 2.0, s.1 / 2.0, 42.0))
    }

    // ---------- рисунок ----------

    /// Страница: `a` шириной 368.
    pub(super) fn jot_page(&mut self, p: &mut Paint, a: R) {
        let went = self.went(Tab::Jot);
        let was = p.alpha;
        let empty = self.jot_live() == 0;
        if went < 0.05 {
            // страницу только открыли: прежняя подсказка на ней не догорает
            self.ui.put(Isle::jot_key("try", 0), 5, empty as u8 as f32);
        }
        let list = r(a.x, a.y + HEAD, a.w, self.jot.view.x);
        self.jot_field(p, r(a.x, a.y + 1.0, a.w, HEAD - 10.0));
        let seen = self.ui.tw(Isle::jot_key("try", 0), 5, empty as u8 as f32, 0.25, EASE);
        if seen > 0.004 {
            let deaf = self.ui.deaf;
            self.ui.deaf |= !empty;
            // последние строки ещё сжимаются: подсказка ждёт, пока они уйдут
            p.alpha = was * seen * (1.0 - self.jot.view.x / 26.0).clamp(0.0, 1.0);
            self.jot_empty(p, r(a.x, a.y + HEAD, a.w, HINT), went);
            self.ui.deaf = deaf;
        }
        p.alpha = was;
        self.jot_rows(p, list, went);
        let y = a.y + HEAD + if empty { HINT } else { self.jot.view.x };
        self.jot_under(p, r(a.x, y + 3.0, a.w, 28.0));
        p.alpha = was;
    }

    fn jot_field(&mut self, p: &mut Paint, b: R) {
        let (key, was) = (Isle::jot_key("find", 0), p.alpha);
        let on = self.jot.held && self.jot.on.0 == 0;
        self.ui.hit(b, key, Kind::Slide);
        let ring = self.ui.tw(key, 0, on as u8 as f32, 0.25, EASE);
        let hot = self.ui.warm(key);
        p.fill(b, 18.0, mix(FILL, 0xffffff24, hot * (1.0 - ring)));
        p.border(b.grow(1.5), 19.5, 1.5, fade(0x6ea8ff90, ring));
        let y = b.mid().1;
        p.icon(PLUS, r(b.x + 11.0, y - 8.0, 16.0, 16.0), mix(DIM, INK, ring), 2.0);
        // справа то, что поняли: видно ещё до Enter
        let full = self.now < self.jot.full;
        let time = self.jot_hint(&self.jot.new);
        let told = if full { Some(f!("Уже {}", "Already {}", many(MANY))) } else { time.as_ref().map(|t| spell(t.at, t.again, &self.time())) };
        if let Some(t) = &told {
            self.jot.chip.clone_from(t);
        }
        // вместо колокольчика стрелки, как только стало понятно, что это повтор
        if let Some(t) = &time {
            self.jot.loops = t.again.is_some();
        }
        let loops = self.ui.tw(Isle::jot_key("find", usize::MAX), 3, self.jot.loops as u8 as f32, 0.4, OUT);
        let chip = Isle::jot_key("find", usize::MAX);
        let k = self.ui.tw(chip, 0, told.is_some() as u8 as f32, 0.35, OUT);
        let bell = if full { 0.0 } else { 17.0 };
        let text = p.exact(&self.jot.chip, SMALL) + 20.0 + bell;
        let wide = self.ui.tw(chip, 1, if told.is_some() { text } else { 0.0 }, 0.35, OUT);
        if k > 0.004 {
            let c = r(b.right() - text - 5.0, b.y + 5.0, text, b.h - 10.0);
            let size = 0.86 + 0.14 * k;
            p.alpha = was * k;
            p.push((c.right(), y), (size, size), (0.0, 0.0));
            p.fill(c, c.h / 2.0, fade(AMBER, 0.16));
            if !full {
                let i = r(c.x + 8.0, y - 7.5, 15.0, 15.0);
                p.icon(draw::BELL, i, fade(AMBER, 1.0 - loops), 1.9);
                p.spin(i.mid(), 180.0 * loops - 180.0);
                p.icon(LOOP, i, fade(AMBER, loops), 1.9);
                p.pop();
            }
            say(p, &self.jot.chip, SMALL, r(c.x + 9.0 + bell, c.y, text, c.h), AMBER);
            p.pop();
            p.alpha = was;
        }
        let t = r(b.x + LEFT, b.y, b.w - LEFT - 12.0 - wide, b.h);
        // после Enter слова возвращаются не сразу: из поля ещё выезжает заметка
        let empty = self.jot.new.text.is_empty();
        let bare = self.ui.tw(chip, 2, empty as u8 as f32, if empty { 0.4 } else { 0.08 }, EASE_IN);
        if bare > 0.0 {
            p.text(t!("Новая заметка", "New note"), LINE, r(t.x + 2.5 * ring, t.y, t.w, t.h), fade(DIM, bare));
        }
        let wait = self.jot.new.draw(p, t, LINE, on, INK);
        if on && !self.ui.deaf {
            self.later(Due::Own(Part::Jot, BLINK), wait as f64);
        }
    }

    /// Заметок нет: что сюда пишут. Пример по щелчку встаёт в поле.
    fn jot_empty(&mut self, p: &mut Paint, a: R, went: f32) {
        let was = p.alpha;
        if !self.jot.ready {
            return say(p, t!("Файл заметок занят другой программой, пробую ещё раз", "Another app is using the notes file, trying again"), LINE, r(a.x + 2.0, a.y, a.w, 26.0), DIM);
        }
        let (k, by) = self.rise(went, 0.04, 0.5);
        p.alpha = was * k;
        say(p, t!("Напишите дело, а время прямо словами. Например:", "Write the thing to do and the time in plain words. For example:"), LINE, r(a.x + 2.0, a.y + by, a.w, 22.0), DIM);
        for (n, t) in TRY.map(L::t).into_iter().enumerate() {
            let (k, by) = self.rise(went, 0.09 + 0.05 * n as f32, 0.5);
            let (key, b) = (Isle::jot_key("try", n), r(a.x, a.y + 26.0 + 30.0 * n as f32, a.w, 28.0));
            self.ui.hit(b, key, Kind::Push);
            let hot = self.ui.warm(key);
            p.alpha = was * k;
            p.fill(r(b.x, b.y + by, b.w, b.h), 12.0, fade(FILL, 0.7 * hot));
            p.border(r(b.x + 11.0, b.y + 6.0 + by, 16.0, 16.0), 8.0, 1.5, fade(DIM, 0.55 + 0.45 * hot));
            p.drift(t, LINE, r(b.x + LEFT, b.y - 0.4, b.w - LEFT, b.h), by, mix(fade(INK, 0.62), INK, hot));
        }
        p.alpha = was;
    }

    fn jot_rows(&mut self, p: &mut Paint, view: R, went: f32) {
        if self.jot.list.is_empty() {
            return;
        }
        self.ui.hit(view, Isle::jot_key("list", 0), Kind::Scroll);
        let (now, was) = (self.now, p.alpha);
        let shift = p.snap(self.jot.roll.x());
        let mut list = std::mem::take(&mut self.jot.list);
        // новая едет из поля поверх списка, сделанная поверх соседей, поэтому они последние
        for pass in 0..3 {
            let field = pass == 2;
            p.clip(if field { r(view.x - 2.0, view.y - HEAD, view.w + 4.0, view.h + HEAD) } else { view });
            let mut seen = 0;
            for row in &mut list {
                let new = row.y.x < 0.0 && row.y.x < row.y.to;
                if pass != if new { 2 } else { row.fly as u8 } || row.h.x < 0.5 || now < row.born && !new {
                    continue;
                }
                let b = r(view.x, view.y + row.y.to - shift, view.w, row.h.x);
                let by = row.y.x - row.y.to;
                if !new && (b.bottom() + by < view.y || b.y + by > view.bottom()) || now < row.born {
                    continue;
                }
                // строки появляются одна за другой, а новая уже в пути
                let (k, rise) = if new || self.now - row.born < 1.0 { (1.0, 0.0) } else { self.rise(went, 0.04 + 0.04 * seen as f32, 0.45) };
                seen += (seen < 6) as usize;
                p.alpha = was * k;
                self.jot_row(p, b, by + rise, view, row);
            }
            p.unclip();
        }
        p.alpha = was;
        self.jot.list = list;
    }

    /// Одна заметка. `by`: на сколько строка сейчас не на своём месте.
    fn jot_row(&mut self, p: &mut Paint, b: R, by: f32, view: R, row: &mut Row) {
        let (now, was, id) = (self.now, p.alpha, row.id);
        let [tick, text, drop] = ["tick", "text", "drop"].map(|t| Isle::jot_key(t, id));
        let edit = self.jot.on.0 == id;
        let (done, line) = row.marks(now);
        let y = b.y + by;
        // нажать можно только то, что видно
        let seen = |a: R| Some(r(a.x, a.y.max(view.y), a.w, a.bottom().min(view.bottom()) - a.y.max(view.y))).filter(|s| s.h > a.h * 0.4);
        if !row.gone && by.abs() < 8.0 {
            if let Some(a) = seen(r(b.x, y, LEFT - 2.0, b.h)) {
                self.ui.hit(a, tick, Kind::Push);
            }
            if let Some(a) = seen(r(b.x + LEFT - 2.0, y, b.w - LEFT - 28.0, b.h)).filter(|_| !edit) {
                self.ui.hit(a, text, Kind::Push);
            }
            if let Some(a) = seen(r(b.right() - 30.0, y, 30.0, b.h)).filter(|_| !edit) {
                self.ui.hit(a, drop, Kind::Push);
            }
        }
        let (near, over) = (self.ui.warm(tick), self.ui.warm(drop));
        let hot = near.max(over).max(self.ui.warm(text)).min(1.0);
        // убранная сжимается к своему верху, возвращённая разворачивается, переезжающая через соседей просвечивает
        let k = if row.fold { (row.h.x / row.high()).clamp(0.0, 1.0) } else { 1.0 };
        p.alpha = was * k * k * if row.fly { 1.0 - 0.55 * (by.abs() / 50.0).min(1.0) } else { 1.0 };
        p.push((b.mid().0, y), (0.94 + 0.06 * k, k.max(0.02)), (0.0, 0.0));
        let flash = if self.jot.lit.0.contains(&id) { lamp((now - self.jot.lit.1) as f32) } else { 0.0 };
        let card = r(b.x, y + 1.0, b.w, b.h - 2.0);
        if flash > 0.0 {
            p.fill(card, 12.0, fade(AMBER, 0.19 * flash));
        }
        let ring = self.ui.tw(text, 4, edit as u8 as f32, 0.25, EASE);
        p.fill(card, 12.0, fade(FILL, (0.62 * hot).max(ring)));
        p.border(card, 12.0, 1.5, fade(0x6ea8ff90, ring));

        // галочка: круг заливается, и она рисуется линией
        let c = r(b.x + 10.0, y + 8.0, 18.0, 18.0);
        let sink = self.ui.sink(tick, 0.86);
        let main = self.look.main;
        p.push(c.mid(), (sink, sink), (0.0, 0.0));
        let fresh = if row.y.x < 0.0 { 1.0 - (row.y.x / (2.0 - HEAD)).clamp(0.0, 1.0) } else { 1.0 };
        p.border(c, 9.0, 1.6, fade(mix(DIM, main, near), fresh * (1.0 - done)));
        if done > 0.0 {
            let grow = bend([0.34, 1.7, 0.64, 1.0], done / 0.7);
            p.push(c.mid(), (grow, grow), (0.0, 0.0));
            p.fill(c, 9.0, fade(main, (done * 3.0).min(1.0) * (1.0 - 0.35 * line)));
            p.pop();
            p.trace(CHECK, c, 0x0b0d12ff, 2.6, bend(EASE_OUT, (done - 0.3) / 0.7));
        }
        p.pop();

        let t = r(b.x + LEFT, b.y, WIDE, b.h);
        if edit {
            let hint = self.jot_hint(&self.jot.edit).map(|t| (t.at, t.again)).or(row.note.at.filter(|_| !self.jot.on.1).map(|at| (at, row.note.again)));
            let f = r(t.x, y, WIDE, 34.0);
            self.ui.hit(f, Isle::jot_key("find", id), Kind::Slide);
            let wait = self.jot.edit.draw(p, f, LINE, self.jot.held, INK);
            if self.jot.held && !self.ui.deaf {
                self.later(Due::Own(Part::Jot, BLINK), wait as f64);
            }
            if let Some(at) = hint {
                self.jot_time(p, r(t.x, b.y + 27.0, WIDE, 15.0), by, at, (-9.0, None), 1.0);
            }
        } else {
            let ink = mix(INK, fade(DIM, 0.8), line);
            let body = r(t.x, b.y + 8.5, WIDE, STEP * 3.0 + 2.0);
            // цветные знаки Direct2D на каждом новом месте запоминает заново: их двигаем по целым точкам
            if row.note.text.chars().any(|c| c as u32 > 0x2190) {
                let y = p.snap(body.y + by);
                p.text(&row.note.text, BODY, r(body.x, y, body.w, body.h), ink);
            } else {
                p.drift(&row.note.text, BODY, body, by, ink);
            }
            cross(p, &row.lines, line, (t.x, y + 18.4), STEP, fade(INK, 0.5));
            let seen = if row.note.again.is_some() { 1.0 } else { 1.0 - done };
            if let Some(at) = row.note.at.filter(|_| seen > 0.0) {
                self.jot_time(p, r(t.x, b.y + 8.5 + STEP * row.lines.len() as f32, WIDE, 15.0), by, (at, row.note.again), row.flip, seen);
            }
            if hot > 0.01 && !row.gone {
                let c = r(b.right() - 29.0, y + 5.0, 24.0, 24.0);
                let sink = self.ui.sink(drop, 0.86);
                p.push(c.mid(), (sink, sink), (0.0, 0.0));
                p.fill(c, 12.0, fade(0xffffff2e, over));
                p.icon(CROSS, c.grow(-4.0), fade(mix(DIM, INK, over), hot), 2.0);
                p.pop();
            }
        }
        p.pop();
        p.alpha = was;
    }

    /// Время под текстом: колокольчик и «завтра в 9:00», прошедшее словами «было в 18:30».
    /// У повтора стрелки и «каждый день в 9:00», рядом тускло ближайший раз. `flip`: когда он сменился и каким был.
    fn jot_time(&mut self, p: &mut Paint, a: R, by: f32, (at, again): (i64, Option<Again>), flip: (f64, Option<i64>), k: f32) {
        let now = self.time();
        if let Some(what) = again {
            let (t, old) = ((self.now - flip.0) as f32, flip.1.filter(|_| self.now < flip.0 + FLIP));
            let mid = (a.x + 5.2, a.y + 7.2 + by);
            // вперёд по часам, а передумали: обратно
            let round = if old.is_some_and(|was| was > at) { -360.0 } else { 360.0 };
            p.spin(mid, if old.is_some() { round * bend([0.5, 0.0, 0.15, 1.0], t / 0.8) } else { 0.0 });
            p.icon(LOOP, r(mid.0 - 6.4, mid.1 - 6.4, 12.8, 12.8), fade(AMBER, k), 2.1);
            p.pop();
            let words = again::say(what);
            p.drift(&words, SMALL, r(a.x + 15.0, a.y - 0.8, a.w - 15.0, a.h), by, fade(DIM, k));
            let x = a.x + 21.0 + p.exact(&words, SMALL);
            let b = r(x, a.y - 0.8, a.right() - x, a.h);
            let dim = |k: f32| fade(DIM, 0.62 * k);
            let (go, come) = if old.is_some() { (bend(EASE_IN, t / 0.2), bend(OUT, (t - 0.16) / 0.45)) } else { (1.0, 1.0) };
            if let Some(was) = old.filter(|_| go < 1.0) {
                p.drift(&again::near(what, was, &now), SMALL, b, by - 8.0 * go, dim(k * (1.0 - go)));
            }
            // новое приходит снизу ярким и остывает
            let warm = if old.is_some() { 1.0 - bend(EASE_BOTH, (t - 0.45) / 0.6) } else { 0.0 };
            if come > 0.0 {
                p.drift(&again::near(what, at, &now), SMALL, b, by + 9.0 * (1.0 - come), mix(dim(k * come), fade(self.look.main, k * come), warm));
            }
            return;
        }
        let past = at <= secs(&now);
        let c = fade(if past { AMBER } else { DIM }, k);
        p.icon(draw::BELL, r(a.x - 1.0, a.y + 1.0 + by, 12.5, 12.5), fade(AMBER, k), 2.0);
        p.drift(&if past { when::past(at, &now) } else { when::say(at, &now) }, SMALL, r(a.x + 15.0, a.y - 0.8, a.w - 15.0, a.h), by, c);
    }

    /// Под списком: вернуть убранное или убрать сделанное.
    fn jot_under(&mut self, p: &mut Paint, a: R) {
        // повторы не дела: «Сделано 1 из 3» и «Всё сделано» не о них
        let live = self.jot.list.iter().filter(|r| !r.gone && r.note.again.is_none()).count();
        let (gone, dones, was, deaf) = (self.jot_gone(), self.jot_dones(), p.alpha, self.ui.deaf);
        let key = Isle::jot_key("clean", 0);
        let (undo, tidy) = (gone > 0, gone == 0 && dones > 0);
        let all = [
            (0, undo, "back", t!("Вернуть", "Undo"), if gone == 1 { t!("Заметка убрана", "Note removed").to_string() } else { f!("Убрано: {}", "Removed: {}", many(gone)) }),
            (1, tidy, "clean", t!("Убрать сделанные", "Remove done"), if dones == live { t!("Всё сделано", "All done").to_string() } else { f!("Сделано {dones} из {live}", "{dones} of {live} done") }),
        ];
        for (n, on, name, button, text) in all {
            let k = self.ui.tw(key, 5 + n, on as u8 as f32, 0.28, EASE);
            // уходящие слова уже не о том: числа в них сменились
            if k <= 0.004 || !on {
                continue;
            }
            (p.alpha, self.ui.deaf) = (was * k, deaf);
            let by = 6.0 * (1.0 - k);
            say(p, &text, LINE, r(a.x + 12.0, a.y + by, 200.0, a.h), DIM);
            let w = p.exact(button, SMALL) + 24.0;
            let how = if undo { Skin { s: SMALL.bold(), ..MAIN } } else { Skin { s: SMALL, ..PLAIN } };
            let w = if undo { w + 6.0 } else { w };
            self.pill(p, Isle::jot_key(name, 0), r(a.right() - w - 4.0, a.y + by + 1.0, w, 26.0), button, how);
        }
        (p.alpha, self.ui.deaf) = (was, deaf);
    }

    /// Only a single nonrecurring reminder offers the longer snooze. Existing recurrence and
    /// multi-reminder actions retain their two-button layout and scheduling semantics.
    fn jot_actions(card: &Card, wide: f32) -> [Option<(&'static str, &'static str, Skin, f32)>; 3] {
        if card.ids.len() == 1 && card.single.is_some_and(|(_, again)| again.is_none()) {
            let first = 72.0;
            let rest = (wide - first - 16.0) / 2.0;
            [Some(("yes", t!("Готово", "Done"), MAIN, first)), Some(("later", t!("10 мин", "10 min"), PLAIN, rest)), Some(("later-hour", t!("1 час", "1 hour"), PLAIN, rest))]
        } else if card.ids.len() == 1 {
            [Some(("yes", t!("Готово", "Done"), MAIN, 92.0)), Some(("later", t!("Через 10 минут", "In 10 min"), PLAIN, wide - 100.0)), None]
        } else {
            [Some(("see", t!("Посмотреть", "Look"), MAIN, 116.0)), Some(("fine", t!("Понятно", "Got it"), PLAIN, wide - 124.0)), None]
        }
    }

    /// Карточка напоминания.
    pub(super) fn jot_view(&mut self, p: &mut Paint, a: R) {
        let Some(card) = self.jot.card.take() else { return };
        let (been, was) = (self.been(Done), p.alpha);
        let mid = (a.x + SPOT, a.mid().1);
        // повтор отметили: сколько времени прошло
        let won = card.won.as_ref().map(|w| if self.still { 9.0 } else { (self.now - w.0) as f32 });
        let main = self.look.main;
        p.arc(mid, 33.0, 1.0, FILL, 5.0);
        p.arc(mid, 33.0, if self.still { 1.0 } else { bend(OUT, (been - 0.15) / 0.95) }.max(0.0005), AMBER, 5.0);
        if let Some(t) = won {
            p.arc(mid, 33.0, bend(EASE_BOTH, t / 0.7).max(0.0005), main, 5.0);
        }
        let t = (self.now - self.jot.called) as f32;
        let turn = if self.still || t as f64 > SWING { 0.0 } else { keys(t / 1.1 % 1.0, &BELLS) };
        let (at, side) = if self.pet_on { ((mid.0 + 25.0, mid.1 + 23.0), 14.0) } else { (mid, 30.0) };
        if self.pet_on {
            // значок на кольце: питомец зовёт, а колокольчик говорит зачем
            let k = if self.still { 1.0 } else { bend([0.34, 1.56, 0.64, 1.0], (been - 0.45) / 0.4) };
            p.push(at, (k, k), (0.0, 0.0));
            p.fill(r(at.0 - 13.5, at.1 - 13.5, 27.0, 27.0), 13.5, self.look.bg);
            p.fill(r(at.0 - 11.0, at.1 - 11.0, 22.0, 22.0), 11.0, mix(AMBER, main, won.map_or(0.0, |t| bend(EASE, t / 0.4))));
        }
        let spot = r(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
        let ink = if self.pet_on { MAIN.ink } else { mix(AMBER, main, won.map_or(0.0, |t| bend(EASE, t / 0.4))) };
        let bold = if self.pet_on { 2.4 } else { 1.7 };
        // колокольчик сменяют стрелки повтора и проворачиваются один раз
        let round = won.map_or(0.0, |t| bend([0.5, 0.0, 0.15, 1.0], t / 0.9));
        p.spin((at.0, at.1 - side * 0.4), turn * (1.0 - round));
        p.icon(draw::BELL, spot, fade(ink, 1.0 - (round * 3.0).min(1.0)), bold);
        p.pop();
        if round > 0.0 {
            p.spin(at, 360.0 * round);
            p.icon(LOOP, spot, fade(ink, (round * 3.0).min(1.0)), bold);
            p.pop();
        }
        if self.pet_on {
            p.pop();
        }

        let b = r(a.x + 104.0, a.y, a.w - 120.0, a.h);
        let tall = 20.0 * card.lines;
        // кнопки больше не нужны: слова встают на середину карточки
        let down = won.map_or(0.0, |t| 17.0 * bend([0.5, 0.0, 0.15, 1.0], (t - 0.05) / 0.5));
        let line = |me: &Isle, p: &mut Paint, wait: f32| {
            let (k, by) = me.rise(been, wait, 0.5);
            p.alpha = was * k;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by + down));
        };
        line(self, p, 0.06);
        let beat = beat(card.lines as usize);
        let run = won.map_or(0.0, |t| strike(t, beat));
        p.text(&card.name, CARD, r(b.x, b.y + 14.0, ROOM, tall + 2.0), mix(INK, fade(DIM, 0.8), run));
        if run > 0.0 {
            let lens = rows(p, &card.name, CARD, ROOM, 20.0);
            cross(p, &lens, run, (b.x, b.y + 25.6), 20.0, fade(INK, 0.6));
        }
        p.pop();
        line(self, p, 0.12);
        let at = r(b.x, b.y + 16.0 + tall, b.w, 17.0);
        // слова о прошлом разе уходят вверх, следующий раз приходит снизу
        let go = won.map_or(0.0, |t| bend(EASE_IN, (t - beat[2]) / 0.2));
        if go < 1.0 {
            p.drift(&card.sub, LINE, at, -9.0 * go, fade(DIM, 1.0 - go));
        }
        if let (Some(t), Some((_, next))) = (won, &card.won) {
            let come = bend(OUT, (t - beat[2] - 0.16) / 0.45);
            p.drift(next, LINE, at, 10.0 * (1.0 - come), mix(fade(DIM, come), fade(main, come), 1.0 - bend(EASE_BOTH, (t - beat[2] - 0.5) / 0.6)));
        }
        p.pop();
        if won.is_some_and(|t| t > 0.2) {
            p.alpha = was;
            self.jot.card = Some(card);
            return;
        }
        let deaf = self.ui.deaf;
        self.ui.deaf |= won.is_some();
        line(self, p, 0.18);
        p.alpha *= won.map_or(1.0, |t| 1.0 - t / 0.2);
        let mut x = b.x;
        for (name, text, how, w) in Self::jot_actions(&card, b.w).into_iter().flatten() {
            self.pill(p, Isle::jot_key(name, card.serial), r(x, b.y + 40.0 + tall, w, 30.0), text, how);
            x += w + 8.0;
        }
        p.pop();
        (p.alpha, self.ui.deaf) = (was, deaf);
        self.jot.card = Some(card);
    }

    /// Первые `most` дел для карточки на рабочем столе.
    pub(super) fn jot_brief(&self, most: usize) -> Value {
        self.jot.list.iter().filter(|r| !r.gone).take(most).map(|r| json!({"id": r.id, "text": r.note.text.chars().take(160).collect::<String>(), "done": r.note.done})).collect()
    }

    /// Nearest pending reminder, including entries outside the widget list.
    pub(super) fn jot_next_reminder(&self) -> Value {
        if !self.has("jot") { return Value::Null; }
        self.jot.list.iter().filter(|r| r.waits()).min_by_key(|r| r.note.at)
            .map_or(Value::Null, |r| json!({"text": r.note.text.chars().take(160).collect::<String>(), "at": r.note.at}))
    }

    #[cfg(debug_assertions)]
    pub(super) fn jot_report(&self) -> Value {
        let (j, now) = (&self.jot, self.time());
        json!({"on": self.jot_on(), "ready": j.ready, "held": j.held, "text": j.new.string(), "edit": [j.on.0, j.edit.string()], "hint": self.jot_hint(&j.new).map(|t| (spell(t.at, t.again, &now), t.text)), "scroll": j.roll.x(),
            "list": j.list.iter().map(|r| json!({"id": r.id, "text": r.note.text, "at": r.note.at.map(|at| when::say(at, &now)), "again": r.note.again.map(again::say), "near": r.note.again.zip(r.note.at).map(|(a, at)| again::near(a, at, &now)), "line": r.marks(self.now).1, "told": r.note.told, "done": r.note.done, "gone": r.gone, "y": r.y.x, "h": r.h.x, "to": r.y.to, "lines": r.lines.len()})).collect::<Vec<_>>(),
            "up": j.up, "card": j.card.as_ref().map(|c| (&c.name, &c.sub, c.lines)), "won": j.card.as_ref().and_then(|c| c.won.as_ref()).map(|w| &w.1), "next": self.due.iter().find(|d| d.0 == Due::Own(Part::Jot, WHEN)).map(|d| d.1 - self.now)})
    }
}

/// Ход галочки: круг выскакивает сразу, линия успевает дорисоваться.
const LINE_IN: Bez = [0.3, 0.0, 0.4, 1.0];

impl Row {
    /// Полная высота: по ней видно, насколько строка уже сжалась.
    fn high(&self) -> f32 {
        17.0 + STEP * self.lines.len().max(1) as f32
    }
}

/// Вспышка строки, о которой напомнили: дважды и гаснет.
fn lamp(t: f32) -> f32 {
    keys(t, &[(0.0, 0.0), (0.2, 1.0), (0.5, 0.35), (0.75, 1.0), (1.5, 0.0)])
}

/// Черта бежит по строчкам `lens` одна за другой. `at`: где начинается первая.
fn cross(p: &Paint, lens: &[f32], k: f32, at: (f32, f32), step: f32, c: C) {
    let mut left = lens.iter().sum::<f32>() * k;
    for (n, w) in lens.iter().enumerate() {
        if left <= 0.5 {
            break;
        }
        let y = at.1 + step * n as f32;
        p.line((at.0, y), (at.0 + w.min(left), y), c, 1.3);
        left -= w;
    }
}

/// Ширина каждой строчки текста, не больше трёх.
fn rows(p: &mut Paint, t: &str, s: S, wide: f32, step: f32) -> Vec<f32> {
    let Some(l) = p.words(t, s, wide, step * 3.0 + 2.0, 0) else { return vec![wide] };
    let (mut all, mut n) = ([DWRITE_LINE_METRICS::default(); 32], 0);
    if unsafe { l.GetLineMetrics(Some(&mut all), &mut n) }.is_err() {
        return vec![wide];
    }
    let mut from = 0;
    let mut out = Vec::new();
    for m in all.iter().take(n.min(3) as usize) {
        let last = (from + m.length - m.trailingWhitespaceLength).max(from + 1) - 1;
        let (mut x, mut y, mut hit) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        let ok = unsafe { l.HitTestTextPosition(last, true, &mut x, &mut y, &mut hit) }.is_ok();
        out.push(if ok { x } else { wide });
        from += m.length;
    }
    if out.is_empty() { vec![wide] } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<Value>>>;

    fn isle() -> (Isle, Log) {
        let log = Log::default();
        let own = log.clone();
        let spot = Spot { x: 0, y: 0, scale: 1.0, covered: false };
        let mut i = Isle::new(HWND::default(), spot, json!({"jot": true}).as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false);
        i.jot_open();
        (i, log)
    }

    /// Прошло `secs` секунд: дела делаются по одному, движения успевают.
    fn wait(i: &mut Isle, secs: f64) {
        let till = i.now + secs;
        while i.now < till {
            i.now = (i.now + 0.05).min(till);
            i.overdue();
            i.step(0.05);
        }
    }

    fn write(i: &mut Isle, t: &str) {
        i.jot.new.set(t);
        i.jot_press(VK_RETURN, false, false);
    }

    fn texts(i: &Isle) -> Vec<&str> {
        i.jot.list.iter().filter(|r| !r.gone).map(|r| r.note.text.as_str()).collect()
    }

    fn id(i: &Isle, t: &str) -> usize {
        i.jot.list.iter().find(|r| r.note.text == t).unwrap().id
    }

    fn click(i: &mut Isle, name: &'static str, n: usize) {
        let n = if matches!(name, "yes" | "later" | "later-hour" | "fine" | "see") { i.jot.card.as_ref().map_or(n, |c| c.serial) } else { n };
        i.clicked(Key(Part::Jot, name, n));
    }

    /// Поставить напоминание так, будто его время пришло `late` секунд назад.
    fn due(i: &mut Isle, t: &str, late: i64) {
        let at = secs(&i.time()) - late;
        i.jot_put(Note { text: t.into(), at: Some(at), ..Default::default() }, 0.0);
    }

    fn card(i: &Isle) -> Option<&str> {
        i.jot.card.as_ref().filter(|_| i.jot.up && i.pop == Some(Done)).map(|c| c.name.as_str())
    }

    #[test]
    fn asking() {
        let now = Moment { year: 2026, month: 12, day: 24, hour: 14, min: 20, ..Default::default() };
        let read = |q: &str| asked(q, &now).map(|n| (n.text, n.again.map(again::say).or(n.at.map(|at| when::brief(at, &now)))));
        for (q, text, at) in [
            ("заметка купить молоко", "купить молоко", None), ("Заметка: Купить молоко", "Купить молоко", None), ("запиши позвонить завтра в 9", "позвонить", Some("завтра 9:00")),
            ("напомни в 18:30 позвонить", "позвонить", Some("18:30")), ("напомни через 20 минут чай", "чай", Some("14:40")), ("напомни мне купить молоко", "купить молоко", None), ("напомни через час", "Напоминание", Some("15:20")),
            ("заметка купить 5 яблок", "купить 5 яблок", None), ("напомни каждый день пить воду", "пить воду", Some("каждый день в 9:00")), ("заметка вт и чт в 19 бассейн", "бассейн", Some("вт и чт в 19:00")), ("запиши каждый день пить воду", "каждый день пить воду", None),
        ] {
            assert_eq!(read(q), Some((text.to_string(), at.map(String::from))), "{q}");
        }
        for (q, text, at) in [
            ("note buy milk", "buy milk", None), ("Note: Buy milk", "Buy milk", None), ("todo buy milk", "buy milk", None), ("remind me to buy milk", "buy milk", None), ("remind me at 18:30 to call", "call", Some("18:30")),
            ("remind me in 20 minutes", "Reminder", Some("14:40")), ("remind me to call mom tomorrow at 9", "call mom", Some("tomorrow 9:00")), ("remind me every weekday at 9 standup", "standup", Some("every weekday at 9:00")),
        ] {
            assert_eq!(crate::lang::english(|| read(q)), Some((text.to_string(), at.map(String::from))), "{q}");
        }
        for q in ["", "note", "note ", "notes", "remind", "remind me", "remind me to", "заметка", "заметка ", "заметки", "заметка !", "напомни", "напомни мне", "напоминалка в 5", "купить молоко", "запись в 18:30"] {
            assert_eq!(read(q), None, "{q}");
        }
    }

    #[test]
    fn writing() {
        let (mut i, _) = isle();
        i.show(Tab::Jot);
        i.jot_take();
        write(&mut i, "  купить   молоко ");
        write(&mut i, "   ");
        write(&mut i, "через 20 минут");
        assert!(i.jot.held && i.jot.new.text.is_empty(), "поле ждёт следующую");
        assert_eq!(texts(&i), ["Напоминание", "купить молоко"], "новая сверху");
        assert!(i.due.iter().any(|d| d.0 == Due::Own(Part::Jot, WHEN) && (d.1 - i.now - 1200.0).abs() < 2.0));
        assert!(i.jot.list[0].y.x < 0.0, "едет из поля");
        wait(&mut i, 1.0);
        assert!(i.jot.list[0].y.x == 0.0 && !i.jot_step(0.016), "доехала, и движения кончились");
        // длинное обрезается, лишнее не принимается
        write(&mut i, &"я".repeat(500));
        assert_eq!(i.jot.list[0].note.text.chars().count(), LONG);
        i.jot.new.set(&"я".repeat(LONG));
        i.jot_letter('я' as u16);
        assert_eq!(i.jot.new.text.len(), LONG);
        for n in 0..120 {
            write(&mut i, &format!("дело {n}"));
        }
        assert_eq!((i.jot_live(), i.jot.new.string().as_str(), i.jot.full > i.now), (MANY, "дело 119", true), "сотая последняя, а написанное не пропало");
        // Esc: сначала поле пустеет, потом клавиатура уходит
        i.jot_press(VK_ESCAPE, false, false);
        assert!(i.jot.new.text.is_empty() && i.jot.held);
        i.jot_press(VK_ESCAPE, false, false);
        assert!(!i.jot.held);
    }

    #[test]
    fn ticking() {
        let (mut i, _) = isle();
        i.show(Tab::Jot);
        ["г", "в", "б", "а"].into_iter().for_each(|t| write(&mut i, t));
        let b = id(&i, "б");
        click(&mut i, "tick", b);
        assert_eq!(texts(&i), ["а", "б", "в", "г"], "сначала зачёркивается на месте");
        wait(&mut i, 0.8);
        assert!(i.jot.list[3].fly && texts(&i) == ["а", "в", "г", "б"]);
        wait(&mut i, 1.0);
        assert!(!i.jot.list[3].fly && i.jot.list.windows(2).all(|r| r[0].y.x < r[1].y.x));
        let a = id(&i, "а");
        click(&mut i, "tick", a);
        wait(&mut i, 2.0);
        assert_eq!(texts(&i), ["в", "г", "а", "б"], "свежая сверху среди сделанных");
        click(&mut i, "tick", b);
        wait(&mut i, 2.0);
        assert_eq!(texts(&i), ["в", "г", "б", "а"], "передумали: последняя среди дел");
        assert!(!i.due.iter().any(|d| d.0 == Due::Party));
        for t in ["в", "г", "б"] {
            let n = id(&i, t);
            click(&mut i, "tick", n);
        }
        assert!(i.due.iter().any(|d| d.0 == Due::Party), "последнее дело: радость");
        click(&mut i, "clean", 0);
        assert!(texts(&i).is_empty() && i.jot_foot());
        click(&mut i, "back", 0);
        assert_eq!(i.jot_live(), 4);
    }

    #[test]
    fn removing() {
        let (mut i, _) = isle();
        i.show(Tab::Jot);
        ["в", "через час б", "а"].into_iter().for_each(|t| write(&mut i, t));
        wait(&mut i, 1.0);
        let (b, tall) = (id(&i, "б"), i.jot_tall());
        click(&mut i, "drop", b);
        assert!(!i.due.iter().any(|d| d.0 == Due::Own(Part::Jot, WHEN)), "убранная не напоминает");
        wait(&mut i, 2.0);
        assert_eq!((texts(&i), i.jot.list[1].h.x), (vec!["а", "в"], 0.0));
        click(&mut i, "back", 0);
        wait(&mut i, 1.0);
        assert_eq!((texts(&i), i.jot_tall()), (vec!["а", "б", "в"], tall), "вернулась на своё место");
        assert!(i.due.iter().any(|d| d.0 == Due::Own(Part::Jot, WHEN)));
        click(&mut i, "drop", b);
        wait(&mut i, BACK + 0.2);
        assert_eq!((i.jot.list.len(), i.jot_foot()), (2, false), "передумать уже нельзя");
        click(&mut i, "back", 0);
        assert_eq!(texts(&i), ["а", "в"]);
    }

    #[test]
    fn editing() {
        let (mut i, _) = isle();
        i.show(Tab::Jot);
        write(&mut i, "Купить молоко");
        write(&mut i, "Позвонить через 3 часа");
        let (a, b) = (id(&i, "Купить молоко"), id(&i, "Позвонить"));
        let at = i.jot.list[0].note.at;
        click(&mut i, "text", b);
        assert!(i.jot.held && i.jot.edit.string().starts_with("Позвонить ") && i.jot.edit.string().contains(" в "), "время тоже словами");
        // ничего не поменяли: ни минуты, ни секунды не сдвинулось
        i.jot_press(VK_RETURN, false, false);
        assert_eq!((i.jot.list[0].note.at, i.jot.held), (at, false));
        // стёрли слова времени: напоминания больше нет
        click(&mut i, "text", b);
        i.jot.edit.set("Позвонить маме");
        click(&mut i, "text", a);
        assert_eq!((i.jot.list[0].note.at, i.jot.list[0].note.text.as_str(), i.jot.on.0), (None, "Позвонить маме", a), "щелчок по другой записывает");
        i.jot.edit.set("Купить молоко через 10 минут");
        i.jot_drop(true);
        assert!(i.jot.list[1].note.at.is_some() && i.jot.list[1].note.text == "Купить молоко");
        // Esc бросает правку
        click(&mut i, "text", a);
        i.jot.edit.set("что-то другое");
        i.jot_press(VK_ESCAPE, false, false);
        assert_eq!((i.jot.list[1].note.text.as_str(), i.jot.held), ("Купить молоко", false));
        // о чём уже напомнили: правка слов времени не трогает
        i.jot.list[1].note.told = true;
        click(&mut i, "text", a);
        assert_eq!(i.jot.edit.string(), "Купить молоко");
        i.jot.edit.set("Купить кефир");
        i.jot_press(VK_RETURN, false, false);
        assert!(i.jot.list[1].note.told && i.jot.list[1].note.at.is_some());
        // стёрли всё: убрана, но вернуть можно с прежними словами
        click(&mut i, "text", a);
        i.jot.edit.set(" ");
        i.jot_press(VK_RETURN, false, false);
        assert_eq!(texts(&i), ["Позвонить маме"]);
        click(&mut i, "back", 0);
        assert_eq!(texts(&i), ["Позвонить маме", "Купить кефир"]);
    }

    #[test]
    fn reminding() {
        let (mut i, _) = isle();
        due(&mut i, "чай", 0);
        wait(&mut i, 0.3);
        assert_eq!(card(&i), Some("чай"));
        assert!(i.jot.card.as_ref().unwrap().sub.starts_with("Напоминание на ") && !i.open);
        assert!(!i.jot.list[0].note.told, "пока её не видели, она не забыта");
        // пока висит карточка, вторая ждёт
        due(&mut i, "пирог", 200);
        wait(&mut i, 5.0);
        assert_eq!(card(&i), Some("чай"));
        click(&mut i, "later", 0);
        let tea = i.jot.list.iter().find(|r| r.note.text == "чай").unwrap().note.clone();
        assert!(!tea.told && tea.at.is_some_and(|at| (at - secs(&i.time()) - LATER).abs() < 3));
        wait(&mut i, 2.0);
        assert_eq!(card(&i), Some("пирог"));
        assert!(i.jot.card.as_ref().unwrap().sub.starts_with("Было "));
        click(&mut i, "yes", 0);
        wait(&mut i, 2.0);
        assert!(!i.jot.up && i.pop.is_none() && i.jot.list.iter().any(|r| r.note.text == "пирог" && r.note.done));
        assert_eq!(card(&i), None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn snooze_hour_identity_and_legacy_actions() {
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T09:00:00");
        due(&mut i, "Call", 0);
        wait(&mut i, 0.3);
        let serial = i.jot.card.as_ref().unwrap().serial;
        assert!(serial != 0 && i.jot.up);
        assert!(i.jot_card_accepts(Key(Part::Jot, "later-hour", serial)));
        let old = Key(Part::Jot, "later-hour", serial);
        let now = secs(&i.time());
        i.clicked(old);
        assert_eq!(i.jot.list[0].note.at, Some(now + LONGER));
        assert!(!i.jot.list[0].note.told && !i.jot.list[0].note.done && i.jot.list[0].note.again.is_none());
        i.clicked(old);
        assert_eq!(i.jot.list[0].note.at, Some(now + LONGER));
        // Recreate a reminder card, including a new occurrence of the very same note.
        at(&mut i, "2026-12-24T10:00:00");
        wait(&mut i, 2.0);
        let current = i.jot.card.as_ref().unwrap().serial;
        assert_ne!(serial, current);
        let before = i.jot.list[0].note.clone();
        i.clicked(old);
        i.clicked(Key(Part::Jot, "later", serial));
        i.clicked(Key(Part::Jot, "yes", serial));
        assert_eq!(i.jot.list[0].note, before);
        click(&mut i, "later", 0);
        assert_eq!(i.jot.list[0].note.at, Some(secs(&i.time()) + LATER));
        // A removed reminder cannot be snoozed even if its card is fading/current.
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T09:00:00");
        due(&mut i, "Call", 0);
        wait(&mut i, 0.3);
        let k = Key(Part::Jot, "later-hour", i.jot.card.as_ref().unwrap().serial);
        i.jot.list[0].gone = true;
        let before = i.jot.list[0].note.clone();
        i.clicked(k);
        assert_eq!(i.jot.list[0].note, before);
        i.jot.list[0].gone = false;
        i.jot.list[0].note.text = "Replacement".into();
        assert!(!i.jot_card_accepts(k));
        i.jot.list[0].note.text = "Call".into();
        i.jot.list[0].note.at = Some(secs(&i.time()) + 600);
        assert!(!i.jot_card_accepts(k));
        i.jot_away();
        i.jot_open();
        due(&mut i, "Call", 0);
        wait(&mut i, 2.0);
        assert_ne!(i.jot.card.as_ref().unwrap().serial, k.2);
        assert!(!i.jot_card_accepts(k));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn snooze_hour_not_offered_for_recurrence_or_groups() {
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T09:00:00");
        let now = secs(&i.time());
        i.jot_put(Note { text: "Repeat".into(), at: Some(now), again: Some(Again::Week(127, 540)), ..Default::default() }, 0.0);
        wait(&mut i, 0.3);
        let c = i.jot.card.as_ref().unwrap();
        assert_eq!(Isle::jot_actions(c, 228.0).into_iter().flatten().count(), 2);
        let key = Key(Part::Jot, "later-hour", c.serial);
        let before = i.jot.list[0].note.clone();
        i.clicked(key);
        assert_eq!(i.jot.list[0].note, before);
        click(&mut i, "later", 0);
        assert_eq!(i.jot.list[0].note.again, before.again);
        assert_eq!(i.jot.list[0].note.at, Some(secs(&i.time()) + LATER));
        let (mut i, _) = isle();
        due(&mut i, "First", 0);
        due(&mut i, "Second", 0);
        wait(&mut i, 0.3);
        let c = i.jot.card.as_ref().unwrap();
        assert_eq!(c.ids.len(), 2);
        assert_eq!(Isle::jot_actions(c, 228.0).into_iter().flatten().map(|a| a.0).collect::<Vec<_>>(), ["see", "fine"]);
        let key = Key(Part::Jot, "later-hour", c.serial);
        assert!(!i.jot_card_accepts(key));
    }

    #[test]
    fn snooze_buttons_native_fits() {
        let check = |name| {
            let Some(mut p) = Paint::off((348.0, 104.0), 2.0) else { return };
            let (mut i, _) = isle();
            i.still = true;
            due(&mut i, "Call", 0);
            wait(&mut i, 2.0);
            let card = i.jot.card.as_ref().unwrap();
            let serial = card.serial;
            let all = Isle::jot_actions(card, 228.0);
            let mut x = 104.0;
            for (_, label, skin, w) in all.into_iter().flatten() {
                assert!(p.exact(label, skin.s) + 10.0 <= w, "{label}: {w}");
                x += w + 8.0;
            }
            assert!((x - 8.0 - 332.0).abs() < 0.001);
            p.begin();
            p.fill(r(0.0, 0.0, 348.0, 104.0), 24.0, i.look.bg);
            i.ui.deaf = false;
            i.jot_view(&mut p, r(0.0, 0.0, 348.0, 104.0));
            p.end().expect("native snooze card");
            for (name, point) in [("yes", (140.0, 75.0)), ("later", (219.0, 75.0)), ("later-hour", (297.0, 75.0))] {
                assert_eq!(i.ui.at(point, false).unwrap().1, Key(Part::Jot, name, serial));
            }
            p.dump(name);
        };
        check("jot-snooze-ru");
        crate::lang::english(|| check("jot-snooze-en"));
    }

    /// Компьютер спал: одна карточка обо всём, и щелчок ведёт на страницу.
    #[test]
    fn slept() {
        let (mut i, _) = isle();
        [("а", 9000), ("б", 7200), ("в", 60), ("г", -5000)].into_iter().for_each(|(t, late)| due(&mut i, t, late));
        wait(&mut i, 2.0);
        assert_eq!((card(&i), i.jot.card.as_ref().unwrap().sub.as_str()), (Some("Пропущено 3 напоминания"), "в, б, а"));
        i.jot_body();
        assert_eq!((i.tab, i.scene, i.from), (Tab::Jot, Open, Tab::Timer));
        wait(&mut i, 3.0);
        assert!(!i.jot.up && i.jot.list.iter().filter(|r| r.note.told).count() == 3);
        // закрылась сама: напоминание не повторяется, а в списке видно, что оно было
        let (mut i, _) = isle();
        due(&mut i, "а", 9000);
        wait(&mut i, 65.0);
        assert!(i.pop.is_none() && i.jot.list[0].note.told && !i.jot.up);
        wait(&mut i, 130.0);
        assert!(i.pop.is_none());
        // к двум сразу, но вовремя, слово «пропущено» не подходит
        let (mut i, _) = isle();
        ["а", "б"].into_iter().for_each(|t| due(&mut i, t, 1));
        wait(&mut i, 2.0);
        assert_eq!(card(&i), Some("Сразу 2 напоминания"));
    }

    /// Чья карточка главнее.
    #[test]
    fn order() {
        let (mut i, _) = isle();
        // «Время вышло» уже висит: напоминание дождётся
        i.rang(None);
        due(&mut i, "чай", 0);
        wait(&mut i, 5.0);
        assert!(i.pop == Some(Done) && card(&i).is_none() && i.jot_size().is_none());
        i.unpop();
        wait(&mut i, 2.0);
        assert_eq!(card(&i), Some("чай"));
        // и наоборот: таймер займёт место, а напоминание вернётся после него
        i.rang(None);
        assert!(card(&i).is_none() && i.jot_size().is_none() && i.pop == Some(Done) && !i.jot.list[0].note.told);
        wait(&mut i, 3.0);
        i.unpop();
        wait(&mut i, 2.0);
        assert_eq!(card(&i), Some("чай"));
        click(&mut i, "fine", 0);
        // «Фокус»: во время работы напоминаем, карточку отдыха ждём
        i.store("focus", json!(true));
        i.focus_go();
        due(&mut i, "звонок", 0);
        wait(&mut i, 1.0);
        assert!(i.hushed() && card(&i) == Some("звонок"));
        let t = i.timer.unwrap();
        i.focus_over(Timer { end: unix(), ..t });
        assert!(card(&i).is_none() && i.focus_size().is_some() && i.jot_size().is_none());
        i.unpop();
        wait(&mut i, 2.0);
        assert!(card(&i) == Some("звонок") && i.focus_size().is_none());
    }

    /// Человек пишет: дописать дадим, но не вечно.
    #[test]
    fn polite() {
        let (mut i, _) = isle();
        i.show(Tab::Jot);
        i.jot_take();
        due(&mut i, "чай", 0);
        i.jot.new.set("недописанн");
        wait(&mut i, 10.0);
        assert!(card(&i).is_none() && i.open);
        wait(&mut i, POLITE);
        assert_eq!((card(&i), i.jot.new.string().as_str(), i.jot.held), (Some("чай"), "недописанн", false));
    }

    /// Модуль убран: ни страницы, ни карточки, ни ответа в поиске, а в настройку уходит только «выключено».
    #[test]
    fn dropped() {
        let (mut i, log) = isle();
        i.show(Tab::Jot);
        write(&mut i, "секрет через час");
        due(&mut i, "секрет", 0);
        i.jot_away();
        i.store("jot", json!(false));
        i.go();
        wait(&mut i, 3.0);
        assert!(i.jot.list.is_empty() && i.pop.is_none() && i.tab == Tab::Home && !i.has_tab(Tab::Jot));
        assert!(!i.due.iter().any(|d| matches!(d.0, Due::Own(Part::Jot, _))));
        assert!(!log.lock().unwrap().iter().any(|v| v.to_string().contains("секрет")), "текст заметок островок никому не говорит");
    }

    /// Часы островка в проверке стоят, где поставили: 2026-12-24, четверг.
    #[cfg(debug_assertions)]
    fn at(i: &mut Isle, t: &str) {
        i.fixed = Moment::of(t);
        i.tick();
    }

    #[cfg(debug_assertions)]
    fn when(i: &Isle, t: &str) -> String {
        let n = &i.jot.list.iter().find(|r| r.note.text == t).unwrap().note;
        n.at.map_or("-".into(), |at| format!("{} {}", moment(at).short(), when::hours(&moment(at))))
    }

    #[cfg(debug_assertions)]
    #[test]
    fn turning() {
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T08:00:00");
        i.show(Tab::Jot);
        write(&mut i, "купить молоко");
        write(&mut i, "каждый день в 9 таблетки");
        write(&mut i, "каждые 2 часа вода");
        wait(&mut i, 1.0);
        assert_eq!([when(&i, "таблетки"), when(&i, "вода")], ["24 дек 9:00", "24 дек 10:00"]);
        // отметили: зачеркнулась, черта убежала обратно, строка на месте, а время следующее
        let pill = id(&i, "таблетки");
        click(&mut i, "tick", pill);
        assert_eq!(when(&i, "таблетки"), "25 дек 9:00", "сделали заранее: сегодняшний раз позади");
        i.now += 0.5;
        let row = &i.jot.list[1];
        assert!(row.marks(i.now).1 > 0.9 && i.jot_step(0.016), "зачёркнута");
        wait(&mut i, 2.5);
        let row = &i.jot.list[1];
        assert!(row.marks(i.now) == (0.0, 0.0) && !row.note.done && !i.jot_step(0.016), "и снова чистая");
        assert_eq!(texts(&i), ["вода", "таблетки", "купить молоко"]);
        // щёлкнули дважды подряд: передумали
        click(&mut i, "tick", pill);
        assert_eq!(when(&i, "таблетки"), "26 дек 9:00");
        i.now += 0.3;
        click(&mut i, "tick", pill);
        assert_eq!(when(&i, "таблетки"), "25 дек 9:00");
        wait(&mut i, 2.0);
        assert_eq!(i.jot.list[1].marks(i.now), (0.0, 0.0));
        // анимации выключены: отметка постояла и пропала, а передумать можно так же
        i.still = true;
        click(&mut i, "tick", pill);
        assert!(i.jot.list[1].marks(i.now) == (1.0, 1.0) && i.jot_step(0.016) && when(&i, "таблетки") == "26 дек 9:00");
        click(&mut i, "tick", pill);
        assert_eq!((when(&i, "таблетки").as_str(), i.jot.list[1].marks(i.now)), ("25 дек 9:00", (0.0, 0.0)));
        wait(&mut i, 2.5);
        click(&mut i, "tick", pill);
        i.now += 1.05;
        assert!(i.jot.list[1].marks(i.now) == (0.0, 0.0) && i.jot_step(0.016));
        i.now += 0.1;
        assert!(!i.jot_step(0.016));
        i.still = false;
        // «каждые 2 часа» от этой минуты, а не от прежнего раза
        at(&mut i, "2026-12-24T09:30:00");
        let water = id(&i, "вода");
        click(&mut i, "tick", water);
        assert_eq!(when(&i, "вода"), "24 дек 11:30");
        // повторы не дела: последнее дело всё равно последнее, и убирать их со сделанными не надо
        assert!(!i.due.iter().any(|d| d.0 == Due::Party));
        let milk = id(&i, "купить молоко");
        click(&mut i, "tick", milk);
        assert!(i.due.iter().any(|d| d.0 == Due::Party));
        wait(&mut i, 2.0);
        click(&mut i, "clean", 0);
        assert_eq!(texts(&i), ["вода", "таблетки"]);
        click(&mut i, "drop", pill);
        click(&mut i, "back", 0);
        assert_eq!((texts(&i).len(), i.jot.list.iter().filter(|r| r.note.again.is_some()).count()), (3, 2));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn repeated() {
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T08:59:50");
        i.show(Tab::Jot);
        write(&mut i, "каждый день в 9 таблетки");
        i.jot_drop(false);
        at(&mut i, "2026-12-24T09:00:00");
        wait(&mut i, 0.3);
        assert_eq!((card(&i), i.jot.card.as_ref().unwrap().sub.as_str()), (Some("таблетки"), "Каждый день в 9:00"));
        // отложили только этот раз
        click(&mut i, "later", 0);
        assert_eq!(when(&i, "таблетки"), "24 дек 9:10");
        at(&mut i, "2026-12-24T09:10:00");
        wait(&mut i, 0.3);
        assert_eq!((card(&i), i.jot.card.as_ref().unwrap().sub.as_str()), (Some("таблетки"), "Напоминание на 9:10"));
        // «Готово»: карточка говорит следующий раз и уходит сама
        click(&mut i, "yes", 0);
        assert_eq!((when(&i, "таблетки"), card(&i)), ("25 дек 9:00".into(), Some("таблетки")));
        assert_eq!(i.jot.card.as_ref().unwrap().won.as_ref().unwrap().1, "Следующий раз завтра в 9:00");
        ["yes", "later"].into_iter().for_each(|b| click(&mut i, b, 0));
        assert_eq!((when(&i, "таблетки"), i.house.bells), ("25 дек 9:00".into(), 0), "второе нажатие ничего не меняет");
        wait(&mut i, 2.5);
        assert!(i.pop.is_none() && !i.jot.up && !i.jot.list[0].note.done);
        assert_eq!(when(&i, "таблетки"), "25 дек 9:00");
        // неделю компьютер был выключен: одна карточка, а следующий раз от сейчас
        at(&mut i, "2026-12-31T12:00:00");
        wait(&mut i, 2.0);
        assert_eq!((card(&i), i.jot.card.as_ref().unwrap().sub.as_str()), (Some("таблетки"), "Было в 9:00"));
        // не ответили: всё равно ждём следующего
        wait(&mut i, 65.0);
        assert_eq!((card(&i), when(&i, "таблетки"), i.jot.list[0].note.told), (None, "1 янв 9:00".into(), false));
        wait(&mut i, 130.0);
        assert!(i.pop.is_none(), "и второй раз о том же не зовём");
        // часы перевели назад: сегодняшнее уже было
        at(&mut i, "2026-12-31T08:00:00");
        wait(&mut i, 3.0);
        assert_eq!((card(&i), when(&i, "таблетки")), (None, "1 янв 9:00".into()));
        // два повтора и разовое пропустили вместе: у повторов новое время, разовое остаётся ждать галочки
        due(&mut i, "звонок", 0);
        i.jot_put(Note { text: "дневник".into(), at: Some(0), again: Some(Again::Week(127, 1435)), ..Default::default() }, 0.0);
        at(&mut i, "2027-01-02T00:05:00");
        wait(&mut i, 2.0);
        assert_eq!(card(&i), Some("Пропущено 3 напоминания"));
        click(&mut i, "fine", 0);
        assert_eq!([when(&i, "таблетки"), when(&i, "дневник")], ["2 янв 9:00", "2 янв 23:55"]);
        assert!(i.jot.list.iter().all(|r| r.note.told == (r.note.text == "звонок")));
    }

    /// «Каждые 2 часа» напоминает только тому, кто за компьютером.
    #[cfg(debug_assertions)]
    #[test]
    fn hourly() {
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T08:00:00");
        i.jot_put(Note { text: "вода".into(), at: Some(secs(&i.time()) + 7200), again: Some(Again::Every(120)), ..Default::default() }, 0.0);
        i.fixed = Moment::of("2026-12-24T10:00:05");
        i.jot_plan(true);
        assert!(when(&i, "вода") == "24 дек 10:00" && !i.due.iter().any(|d| d.0 == Due::Own(Part::Jot, WHEN)), "никого: ждём, а не зовём");
        // отошёл ненадолго: напомним, как вернётся
        i.fixed = Moment::of("2026-12-24T10:08:00");
        i.jot_plan(false);
        wait(&mut i, 2.0);
        assert_eq!((card(&i), i.jot.card.as_ref().unwrap().sub.as_str()), (Some("вода"), "Каждые 2 часа"), "«было в 10:00» здесь ни к чему");
        click(&mut i, "yes", 0);
        wait(&mut i, 3.0);
        assert_eq!(when(&i, "вода"), "24 дек 12:08");
        // спал всю ночь: утром карточки нет, отсчёт заново
        at(&mut i, "2026-12-25T07:00:00");
        wait(&mut i, 3.0);
        assert_eq!((card(&i), when(&i, "вода")), (None, "25 дек 9:00".into()));
        // часы перевели на час назад: лишнего часа не ждём
        at(&mut i, "2026-12-25T06:00:00");
        assert_eq!(when(&i, "вода"), "25 дек 8:00");
        // обычное напоминание человека не проверяет
        due(&mut i, "чай", 0);
        i.jot_plan(true);
        assert!(i.due.iter().any(|d| d.0 == Due::Own(Part::Jot, WHEN)));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn wording() {
        let (mut i, _) = isle();
        at(&mut i, "2026-12-24T08:00:00");
        i.show(Tab::Jot);
        write(&mut i, "Тренировка вт и чт в 19:00");
        write(&mut i, "Чай");
        let (a, b) = (id(&i, "Тренировка"), id(&i, "Чай"));
        click(&mut i, "text", a);
        assert_eq!(i.jot.edit.string(), "Тренировка вт и чт в 19:00");
        // текст другой, а повтор прежний: отложенное время не сбивается
        i.jot.list[1].note.at = Some(secs(&i.time()) + 300);
        i.jot.edit.set("Бассейн вт и чт в 19:00");
        i.jot_press(VK_RETURN, false, false);
        assert_eq!(when(&i, "Бассейн"), "24 дек 8:05");
        // другой повтор: и время другое
        click(&mut i, "text", a);
        i.jot.edit.set("Бассейн по выходным в 11");
        i.jot_press(VK_RETURN, false, false);
        assert_eq!((when(&i, "Бассейн"), i.jot.list[1].note.again), ("26 дек 11:00".into(), Some(Again::Week(96, 660))));
        // слова стёрли: ни повтора, ни напоминания
        click(&mut i, "text", a);
        assert_eq!(i.jot.edit.string(), "Бассейн по выходным в 11:00");
        i.jot.edit.set("Бассейн");
        i.jot_press(VK_RETURN, false, false);
        assert_eq!((i.jot.list[1].note.again, i.jot.list[1].note.at), (None, None));
        // сделанное дело стало повтором: оно снова ждёт
        i.hover = true;
        click(&mut i, "tick", b);
        wait(&mut i, 2.0);
        click(&mut i, "text", b);
        i.jot.edit.set("Чай каждый день в 17:00");
        i.jot_press(VK_RETURN, false, false);
        wait(&mut i, 2.0);
        assert_eq!((texts(&i), i.jot_dones(), when(&i, "Чай")), (vec!["Бассейн", "Чай"], 0, "24 дек 17:00".into()));
    }
}
