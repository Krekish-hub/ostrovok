//! «Фокус»: круги работы и отдыха. Идут они в том же `Timer`, что и обычный таймер: место на островке одно,
//! и два отсчёта сразу невозможны уже по устройству. Пока идёт работа, уведомления островка не всплывают, а копятся.
use super::after::long;
use crate::lang::plural;
use super::pops::lines;
use super::ui::{fade, say, Key, Kind, Part, Skin, PLAIN};
use super::*;
use crate::paint::{r, R, S, TEXT};

/// Между чем выбирают на странице, минуты. Другую длину дают «−» и «+» или слова в поиске.
const WORK: [u32; 4] = [15, 25, 45, 60];
const REST: [u32; 3] = [5, 10, 15];
/// Дольше работать подряд не предлагаем.
pub const MOST: u32 = 180;
pub const LAZY: u32 = 60;
/// «Ещё 5 минут».
const MORE: f64 = 5.0;
/// Сколько секунд кольцо наполняется в начале круга.
pub const POUR: f32 = 0.95;
/// Столько ждём второго нажатия, когда один отсчёт заменит другой.
const SURE: f64 = 4.0;
/// Страница Windows, где выключают её собственные плашки: сам островок этого не умеет и не делает.
const QUIET: &str = "ms-settings:quiethours";

const MIN: f64 = 6e4;
const SMALL: S = TEXT.size(110);
/// Время в кольце: с питомцем и без него.
const DIGITS: S = TEXT.size(240).bold().num().show();
const ALONE: S = TEXT.size(340).bold().num().show();

/// Кольцо страницы и карточки: радиус до середины линии и толщина.
const BIG: (f32, f32) = (60.0, 8.0);
const CARD: (f32, f32) = (33.0, 5.0);
/// Карточка целиком и где в ней середина кольца, если считать от левого края и от верха.
const SIZE: (f32, f32, f32) = (348.0, 104.0, 32.0);
const SPOT: (f32, f32) = (54.0, 52.0);

const CUP: &str = "M5 9h11v5.500a4.500 4.500 0 0 1-4.500 4.500h-2A4.500 4.500 0 0 1 5 14.500zM16 10.500h1.800a2.200 2.200 0 0 1 0 4.400H16M8.500 3.500v2.500M12.500 3.500v2.500";
const PLAY: &str = "M8.500 5.500v13l10.500-6.500z";

/// Дела на потом: питомец зовёт, следующий кадр работы за ноутбуком, второе нажатие уже не ждём.
const CALL: u8 = 0;
const TAP: u8 = 1;
const ASKED: u8 = 2;

/// Что отсчитывает таймер островка.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Lap {
    /// Обычный таймер.
    #[default]
    Plain,
    Work,
    /// «Ещё 5 минут» после круга: минуты в итог идут, а новым кругом не считаются.
    More,
    Rest,
}

impl Lap {
    pub fn read(v: &Value) -> Lap {
        match v.as_str() {
            Some("work") => Lap::Work,
            Some("more") => Lap::More,
            Some("rest") => Lap::Rest,
            _ => Lap::Plain,
        }
    }

    pub fn name(self) -> Option<&'static str> {
        match self {
            Lap::Plain => None,
            Lap::Work => Some("work"),
            Lap::More => Some("more"),
            Lap::Rest => Some("rest"),
        }
    }

    fn works(self) -> bool {
        matches!(self, Lap::Work | Lap::More)
    }
}

/// Карточка на месте плашки «Время вышло».
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Card {
    #[default]
    None,
    /// «Пора отдохнуть».
    Rest,
    /// «Продолжим?»
    Again,
}

pub struct Focus {
    card: Card,
    /// Когда карточку показали и сколько раз питомец ещё позовёт.
    since: f64,
    calls: u8,
    /// Карточка ждёт человека, который отошёл.
    away: bool,
    /// Сколько уведомлений пришло за этот круг.
    pub missed: usize,
    /// Насколько цвет уже отдыха, а не работы.
    tone: Tw,
    /// Цифры на странице. Кольцо там же: сколько видно, какая доля у работы, пока круг не начат, и начат ли он.
    big: Roll,
    part: Tw,
    share: Tw,
    run: Tw,
    /// Кнопка, которая ждёт второго нажатия, и до какого времени.
    sure: Option<(Key, f64)>,
    /// На виду секунды.
    fine: bool,
    /// До какого времени питомец печатает.
    typing: f64,
}

impl Default for Focus {
    fn default() -> Focus {
        Focus { card: Card::None, since: -9.0, calls: 0, away: false, missed: 0, tone: Tw::at(0.0), big: Roll::default(), part: Tw::at(1.0), share: Tw::at(0.8), run: Tw::at(0.0), sure: None, fine: false, typing: -9.0 }
    }
}

/// Что написать про оставшиеся `left` миллисекунд и через сколько это изменится. `fine`: на виду секунды.
/// У круга целые минуты: бегущие цифры отвлекают, и каждая секунда стоила бы кадров.
pub fn shown(lap: Lap, left: f64, fine: bool) -> (String, f64) {
    let secs = (left / 1000.0).ceil() as u64;
    if lap == Lap::Plain {
        return (span(secs), left % 1000.0);
    }
    let next = if fine || left <= MIN { left % 1000.0 } else { left % MIN };
    (if secs < 60 { span(secs) } else { f!("{} мин", "{} min", secs.div_ceil(60)) }, next)
}

/// 45:00, 120:00: час в кольце не помещается, да и круги считают минутами.
fn minutes(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Круг кончился. Идёт ли ещё отдых после него; None: пора звать к работе. `rest`: длина отдыха в миллисекундах.
/// Компьютер мог проспать конец: тогда отдых уже идёт или тоже прошёл, а остаток меньше минуты не в счёт.
fn after(t: Timer, rest: f64, now: f64) -> Option<Timer> {
    let new = Timer { total: rest, end: t.end + rest, paused: None, lap: Lap::Rest };
    let left = new.left(now);
    (t.lap.works() && left > 0.0 && (now - t.end < 5e3 || left >= MIN)).then_some(new)
}

/// «фокус», «фокус 45», «фокус 50 10», «помодоро 25/5»: сколько работать и отдыхать, если сказали.
/// Второе: точно ли это просьба. Просто «focus» может быть и началом имени программы.
pub fn read(q: &str) -> Option<((Option<u32>, Option<u32>), bool)> {
    let q = q.to_lowercase();
    let mut all = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let name = all.next()?;
    if !["фокус", "помодоро", "сосредоточиться", "focus", "pomodoro"].contains(&name) {
        return None;
    }
    let mut n = Vec::new();
    for w in all {
        // «45мин» пишут и слитно
        let (num, tail) = w.split_at(w.find(|c: char| !c.is_ascii_digit()).unwrap_or(w.len()));
        match (num, tail) {
            ("", "на" | "и" | "по" | "отдых" | "for" | "an" | "and" | "with" | "rest" | "break") => {}
            ("", "час" | "hour") => n.push(60),
            ("", "полчаса") => n.push(30),
            (num, "" | "м" | "мин" | "минут" | "минуты" | "минуту" | "m" | "min" | "mins" | "minute" | "minutes") => if !num.is_empty() { n.push(num.parse().ok()?) },
            _ => return None,
        }
    }
    let ok = |n: Option<&u32>, most: u32| n.is_none_or(|n| (1..=most).contains(n));
    (n.len() < 3 && ok(n.first(), MOST) && ok(n.get(1), LAZY)).then(|| ((n.first().copied(), n.get(1).copied()), !n.is_empty() || !name.is_ascii()))
}

/// Итог дня: номер дня, сколько кругов и секунд. Прошлые дни не храним.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Sum {
    day: i32,
    laps: u32,
    secs: f64,
}

impl Sum {
    fn read(v: &Value) -> Sum {
        Sum { day: v["day"].as_i64().unwrap_or(0) as i32, laps: v["laps"].as_u64().unwrap_or(0).min(999) as u32, secs: v["secs"].as_f64().unwrap_or(0.0).clamp(0.0, 86400.0) }
    }

    fn add(self, day: i32, laps: u32, secs: f64) -> Sum {
        match self {
            // круг кончился ещё вчера, а сегодня уже считали
            _ if day < self.day => self,
            _ if day > self.day => Sum { day, laps, secs },
            _ => Sum { day, laps: self.laps + laps, secs: self.secs + secs },
        }
    }

    /// «Сегодня 3 круга, 2 ч 15 мин».
    fn say(self, today: i32) -> String {
        if self.day != today || self.secs < 30.0 {
            return t!("Сегодня ещё не начинали", "Not started today yet").into();
        }
        let time = long(self.secs as f32);
        match self.laps {
            0 => f!("Сегодня {time}", "Today {time}"),
            n => f!("Сегодня {n} {}, {time}", "Today {n} {}, {time}", [t!("круг", "round"), t!("круга", "rounds"), t!("кругов", "rounds")][plural(n as u64)]),
        }
    }
}

/// «5 уведомлений».
fn news(n: usize) -> String {
    format!("{n} {}", [t!("уведомление", "notification"), t!("уведомления", "notifications"), t!("уведомлений", "notifications")][plural(n as u64)])
}

/// «10 минут», «1 минута».
fn mins(n: u32) -> String {
    format!("{n} {}", [t!("минута", "minute"), t!("минуты", "minutes"), t!("минут", "minutes")][plural(n as u64)])
}

/// Цвет отдыха. Работа всегда цвета, который выбрал человек, поэтому берём первый, который на него не похож.
fn calm(work: C) -> C {
    const ALL: [C; 3] = [0x6ea8ffff, GOOD, 0xffc46bff];
    let far = |b: &C| [24, 16, 8].iter().map(|s| (work >> s & 255).abs_diff(b >> s & 255)).sum::<u32>();
    ALL.into_iter().find(|c| far(c) > 190).unwrap_or(ALL[0])
}

/// Главная кнопка цвета `c`.
fn main(c: C) -> Skin {
    Skin { bg: c, hot: mix(c, 0xffffffff, 0.24), ink: 0x0b0d12ff, s: TEXT.bold() }
}

impl Isle {
    pub(super) fn focus_on(&self) -> bool {
        self.flag("focus", false)
    }

    /// Идёт круг: работа или отдых.
    pub(super) fn focusing(&self) -> Option<Timer> {
        self.timer.filter(|t| t.lap != Lap::Plain)
    }

    /// Идёт работа: уведомления копятся. На паузе нет: про неё забывают, а сообщения ждать не станут.
    pub(super) fn hushed(&self) -> bool {
        self.timer.is_some_and(|t| t.lap.works() && t.paused.is_none())
    }

    /// Сколько минут работать и отдыхать.
    pub(super) fn focus_long(&self) -> (u32, u32) {
        let n = |k: &str, usual: u32, most: u32| self.pref(k).as_u64().map_or(usual, |n| n.clamp(1, most as u64) as u32);
        (n("focus.work", 45, MOST), n("focus.rest", 10, LAZY))
    }

    pub(super) fn focus_keep(&mut self, work: u32, rest: u32) {
        let was = self.focus_long();
        if was.0 != work {
            self.store("focus.work", json!(work));
        }
        if was.1 != rest {
            self.store("focus.rest", json!(rest));
        }
    }

    /// Начать работу. Шёл другой отсчёт: он уступает место.
    pub(super) fn focus_go(&mut self) {
        self.focus_leave();
        self.focus.missed = 0;
        self.focus.sure = None;
        self.house.name.clear();
        let total = self.focus_long().0 as f64 * MIN;
        self.focus_run(Timer::new(total, Lap::Work));
    }

    fn focus_run(&mut self, t: Timer) {
        if self.pop == Some(Done) {
            self.unpop();
        }
        self.count_from(t);
        self.wake();
        self.go();
    }

    /// Круг бросают на середине: сделанное всё равно идёт в итог.
    pub(super) fn focus_leave(&mut self) {
        let Some(t) = self.focusing() else { return };
        if t.lap.works() {
            self.focus_add(0, (t.total - t.left(unix())).clamp(0.0, t.total), unix());
        }
        self.notes_spare(1800.0);
    }

    /// Закончить совсем.
    fn focus_end(&mut self) {
        self.focus_leave();
        if self.focusing().is_some() {
            self.store("timer", Value::Null);
            self.set_timer(None);
        }
        // «Время вышло» обычного таймера не трогаем
        if self.focus_carded() {
            self.unpop();
        }
        self.go();
    }

    /// Модуль убрали: ни круга, ни карточки, ни памяти.
    pub(super) fn focus_drop(&mut self) {
        self.focus_end();
        self.focus = Focus::default();
        [CALL, TAP, ASKED].into_iter().for_each(|n| self.never(Due::Own(Part::Focus, n)));
    }

    /// Круг дошёл до конца, может быть, пока компьютер спал. Карточка всегда одна и о том, что сейчас.
    pub(super) fn focus_over(&mut self, t: Timer) {
        if t.lap.works() {
            self.focus_add((t.lap == Lap::Work) as u32, t.total, t.end);
        }
        let rest = after(t, self.focus_long().1 as f64 * MIN, unix());
        self.open = false;
        match rest {
            Some(r) => self.count_from(r),
            None => {
                self.store("timer", Value::Null);
                self.set_timer(None);
                self.notes_spare(1800.0);
            }
        }
        self.jot_yields();
        self.focus.card = if rest.is_some() { Card::Rest } else { Card::Again };
        (self.focus.since, self.focus.calls) = (self.now, 4);
        self.wake();
        self.popup(Done, 60.0);
        self.later(Due::Own(Part::Focus, CALL), if rest.is_some() { 1.0 } else { 0.35 });
        self.ring_bells();
    }

    /// Номер дня, в который было `at` (миллисекунды от 1970 года).
    fn day_of(&self, at: f64) -> i32 {
        let t = self.time();
        let secs = (t.hour * 3600 + t.min * 60 + t.sec) as f64 - (unix() - at) / 1000.0;
        t.number() + (secs / 86400.0).floor() as i32
    }

    fn focus_add(&mut self, laps: u32, ms: f64, at: f64) {
        let new = Sum::read(self.pref("focus.day")).add(self.day_of(at), laps, (ms / 1000.0).round());
        if new.secs > 0.0 {
            self.store("focus.day", json!({"day": new.day, "laps": new.laps, "secs": new.secs}));
        }
    }

    fn focus_today(&self) -> String {
        Sum::read(self.pref("focus.day")).say(self.time().number())
    }

    /// Второе ли это нажатие, если отсчёт `k` заменит другой. Менять нечего: сразу да.
    pub(super) fn focus_sure(&mut self, k: Key) -> bool {
        let other = self.timer.is_some_and(|t| (t.lap == Lap::Plain) == (k.0 == Part::Focus));
        if !other || self.focus.sure.is_some_and(|(was, till)| was == k && self.now < till) {
            self.focus.sure = None;
            return true;
        }
        self.focus.sure = Some((k, self.now + SURE));
        self.later(Due::Own(Part::Focus, ASKED), SURE);
        false
    }

    /// Ждём второго нажатия на кнопку этой страницы.
    pub(super) fn focus_asks(&self, part: Part) -> bool {
        self.focus.sure.is_some_and(|(k, till)| k.0 == part && self.now < till)
    }

    pub(super) fn focus_click(&mut self, k: Key) {
        let (work, rest) = self.focus_long();
        match k.1 {
            "work" => self.focus_keep(WORK.get(k.2).copied().unwrap_or(work), rest),
            "rest" => self.focus_keep(work, REST.get(k.2).copied().unwrap_or(rest)),
            // к ближайшим пяти минутам: 50 → 45 или 55
            "less" => self.focus_keep(((work - 1) / 5 * 5).max(5), rest),
            "more" => self.focus_keep((work / 5 * 5 + 5).min(MOST), rest),
            "start" if self.focus_sure(k) => self.focus_go(),
            "again" | "skip" => self.focus_go(),
            "later" | "end" => self.focus_end(),
            "extra" => self.focus_run(Timer::new(MORE * MIN, Lap::More)),
            "pause" => self.pause(),
            "news" => self.show(Tab::Notes),
            "quiet" => self.ask(json!({"t": "seek", "do": "page", "page": QUIET})),
            "open" => self.show(Tab::Focus),
            _ => {}
        }
    }

    /// Щёлкнули по самой карточке: к тому, что пришло, а если ничего, то на страницу.
    pub(super) fn focus_body(&mut self) {
        match self.focus.card {
            Card::None => {}
            Card::Rest if self.focus_news() > 0 => self.show(Tab::Notes),
            _ => self.show(Tab::Focus),
        }
    }

    /// Сколько пришло за круг. Уведомления убраны: ничего о них не говорим.
    fn focus_news(&self) -> usize {
        if self.has("notes") { self.focus.missed } else { 0 }
    }

    /// На островке карточка «Фокуса», а не «Время вышло».
    fn focus_carded(&self) -> bool {
        self.pop == Some(Done) && self.focus.card != Card::None
    }

    /// Зазвенел обычный таймер: плашка его.
    pub(super) fn focus_yields(&mut self) {
        self.focus.card = Card::None;
    }

    /// Карточке ещё рано уходить: на ней курсор, или за компьютером никого, и «Продолжим?» дождётся человека.
    /// Через сколько секунд спросить снова; None: пора.
    pub(super) fn focus_waits(&mut self) -> Option<f64> {
        if !self.focus_carded() { None } else { self.focus_stays(self.focus.card == Card::Again && away()) }
    }

    fn focus_stays(&mut self, away: bool) -> Option<f64> {
        let was = std::mem::replace(&mut self.focus.away, away && self.now - self.focus.since < 3600.0);
        match () {
            _ if self.focus.away || self.hover => Some(3.0),
            // только что вернулся: пусть успеет увидеть
            _ if was => Some(30.0),
            _ => None,
        }
    }

    // ---------- движение ----------

    pub(super) fn focus_due(&mut self, n: u8) {
        match n {
            CALL if self.focus_carded() && self.focus.calls > 0 => {
                self.focus.calls -= 1;
                if self.focus.card == Card::Rest && self.focus.calls == 3 {
                    // снял очки: сначала потянуться
                    self.pet.stretch(self.now);
                    return self.later(Due::Own(Part::Focus, CALL), 1.7);
                }
                self.hop(9.0, 1.4);
                if !self.still {
                    let (now, luck) = (self.now, &mut self.luck);
                    self.pet.stars(now, 3, &mut || lucky(luck));
                }
                self.later(Due::Own(Part::Focus, CALL), 6.0);
            }
            // шестьдесят кадров в секунду и на быстром экране: лапки у него с ноготок
            TAP if self.now < self.focus.typing => self.later(Due::Own(Part::Focus, TAP), 0.016),
            ASKED => self.focus.sure = None,
            _ => {}
        }
    }

    /// Вместо обычного моргания: питомец работает и изредка печатает.
    pub(super) fn focus_typed(&mut self) -> bool {
        if !self.hushed() {
            return false;
        }
        if self.pet.on && !self.still && !self.spot.covered {
            self.focus.typing = self.now + pet::TYPING;
            self.pet.tap(self.now);
            self.later(Due::Own(Part::Focus, TAP), 0.016);
        }
        let after = 21.0 + self.luck() * 8.0;
        self.later(Due::Blink, after as f64);
        true
    }

    pub(super) fn focus_fine(&self) -> bool {
        self.focus.fine
    }

    /// Зовётся в конце `go`.
    pub(super) fn focus_scene(&mut self) {
        let fine = self.scene == Open && self.tab == Tab::Focus;
        if fine != self.focus.fine {
            self.focus.fine = fine;
            if self.focusing().is_some_and(|t| t.paused.is_none()) {
                self.later(Due::Timer, 0.0);
            }
        }
        let (now, still) = (self.now, self.still);
        if let Some(t) = self.focusing() {
            self.focus.tone.go(now, (t.lap == Lap::Rest) as u8 as f32, if still { 0.0 } else { POUR }, 0.1, EASE_BOTH);
        } else if !self.focus_carded() || self.focus.card == Card::Again {
            self.focus.tone.go(now, 0.0, if still { 0.0 } else { POUR }, 0.1, EASE_BOTH);
        }
        // на карточке видно, как он снимает очки: не раньше, чем она раскроется
        let (on, wait) = (self.hushed(), if self.scene == Done { 0.6 } else { 0.12 });
        if self.pet.study(now, on, wait, still) {
            self.later(Due::Blink, 2.5);
        }
    }

    pub(super) fn focus_step(&mut self, _dt: f32) -> bool {
        self.focus.tone.busy(self.now) && (self.timer.is_some() || self.focus_carded())
    }

    // ---------- цвет и место ----------

    /// Цвет отсчёта: у таймера свой, у круга от выбранного цвета, а смена работы на отдых перетекает.
    pub(super) fn timer_tone(&self) -> C {
        if self.timer.is_some_and(|t| t.lap == Lap::Plain) { AMBER } else { self.focus_tone() }
    }

    pub(super) fn focus_tone(&self) -> C {
        let work = self.look.main;
        mix(work, calm(work), self.focus.tone.x(self.now))
    }

    pub(super) fn focus_size(&self) -> Option<(f32, f32, f32)> {
        (self.focus.card != Card::None).then_some(SIZE)
    }

    pub(super) fn focus_glow(&self) -> Option<C> {
        let work = self.look.main;
        (self.focus.card != Card::None).then(|| fade(if self.focus.card == Card::Rest { calm(work) } else { work }, 0.2))
    }

    // ---------- рисунок ----------

    /// Кольцо. Пока круг не начат (`run` 0), оно показывает, сколько в нём работы и сколько отдыха; начат: сколько осталось.
    fn focus_hoop(&self, p: &mut Paint, at: (f32, f32), (far, bold): (f32, f32), part: f32, share: f32, run: f32) {
        let work = self.look.main;
        let own = share + (1.0 - share) * run;
        // круглые концы двух дуг не должны касаться
        let gap = (bold + 4.0) / (far * std::f32::consts::TAU) * (1.0 - run);
        p.arc(at, far, 1.0, FILL, bold);
        p.spin(at, 180.0 * gap);
        // при нуле остаётся точка: видно, откуда кольцо наполнится
        p.arc(at, far, ((own - gap) * part).max(0.0005), self.focus_tone(), bold);
        p.pop();
        if run < 0.99 {
            p.spin(at, 360.0 * own + 180.0 * gap);
            p.arc(at, far, ((1.0 - own - gap) * part).max(0.0), fade(calm(work), 0.85 * (1.0 - run)), bold);
            p.pop();
        }
    }

    pub(super) fn focus_tall(&self) -> f32 {
        // уведомления убраны: и строки о них нет
        if self.has("notes") { 226.0 } else { 182.0 }
    }

    /// Страница: `a` шириной 368. Слева кольцо с питомцем, справа выбор длины или то, что идёт.
    pub(super) fn focus_page(&mut self, p: &mut Paint, a: R) {
        let (now, went, was) = (self.now, self.went(Tab::Focus), p.alpha);
        let (t, (work, rest)) = (self.focusing(), self.focus_long());
        let part = t.map_or(1.0, |t| (t.left(unix()) / t.total).clamp(0.0, 1.0) as f32);
        let share = work as f32 / (work + rest) as f32;
        let text = minutes(t.map_or(work as u64 * 60, |t| (t.left(unix()) / 1000.0).ceil().max(0.0) as u64));
        let (first, long) = (went < 0.05 || self.still, if self.still { 0.0 } else { POUR });
        let f = &mut self.focus;
        if first {
            // страницу только открыли: всё сразу на месте
            (f.part, f.share, f.run) = (Tw::at(part), Tw::at(share), Tw::at(t.is_some() as u8 as f32));
        }
        f.part.go(now, part, if (part - f.part.b).abs() > 0.05 { long } else { TURN as f32 }, 0.0, OUT);
        f.share.go(now, share, long * 0.6, 0.0, OUT);
        f.run.go(now, t.is_some() as u8 as f32, long, 0.0, OUT);
        f.big.back = t.is_none() && text.len() <= f.big.text.len() && text < f.big.text;
        f.big.set(now, &text, !first);
        let (part, share, run) = (f.part.x(now), f.share.x(now), f.run.x(now));
        self.live |= [&f.part, &f.share, &f.run].iter().any(|t| t.busy(now)) || f.big.busy(now);

        let mid = (a.x + 66.0, a.y + 70.0);
        let sweep = if self.still { 1.0 } else { bend(OUT, (went - 0.08) / 0.9) };
        self.focus_hoop(p, mid, BIG, part * sweep, share, run);
        let (s, low) = if self.pet_on { (DIGITS, 31.0) } else { (ALONE, 0.0) };
        let still = self.ui.tw(Key(Part::Focus, "pause", 0), 0, t.is_some_and(|t| t.paused.is_some()) as u8 as f32, 0.3, EASE);
        let w = draw::wide(p, &self.focus.big.text, s);
        draw::roll(p, &self.focus.big, s, now, (mid.0 - w / 2.0, mid.1 + low), 0.0, mix(INK, DIM, still));

        let (k, by) = self.rise(went, 0.05, 0.5);
        let b = r(a.x + 150.0, a.y, a.w - 150.0, 144.0);
        let deaf = self.ui.deaf;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        for (on, seen) in [(t.is_none(), 1.0 - 2.2 * run), (t.is_some(), 2.2 * run - 1.2)] {
            if seen > 0.004 {
                (p.alpha, self.ui.deaf) = (was * k * seen.min(1.0), deaf || !on);
                if let Some(t) = t.filter(|_| on) {
                    self.focus_going(p, b, t);
                } else if on {
                    self.focus_pick(p, b, work, rest);
                }
            }
        }
        p.pop();
        self.ui.deaf = deaf;

        let (k, by) = self.rise(went, 0.12, 0.5);
        p.alpha = was * k;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        say(p, &self.focus_today(), TEXT, r(a.x, a.y + 151.0, a.w, 18.0), DIM);
        if self.has("notes") {
            let y = a.y + 176.0;
            p.fill(r(a.x, y, a.w, 38.0), 12.0, fade(FILL, 0.5));
            let own = match (self.hushed(), self.focus.missed) {
                (true, n @ 1..) => f!("Подождут до отдыха: {}", "Waiting until the break: {}", news(n)),
                _ => t!("Уведомления островка подождут до отдыха", "Our notifications wait until the break").into(),
            };
            lines(p, (a.x + 12.0, y + 19.0), 250.0, &[(&own, SMALL, INK), (t!("Плашки Windows выключаются отдельно", "Windows banners are turned off separately"), SMALL, DIM)]);
            let w = p.exact(t!("Настроить", "Set up"), TEXT.size(120)) + 24.0;
            self.pill(p, Key(Part::Focus, "quiet", 0), r(a.right() - w - 7.0, y + 6.0, w, 26.0), t!("Настроить", "Set up"), Skin { s: TEXT.size(120), ..PLAIN });
        }
        p.pop();
        p.alpha = was;
    }

    /// Ряд одинаковых кнопок, выбранная цветная.
    fn focus_row(&mut self, p: &mut Paint, name: &'static str, a: R, all: &[u32], now: u32, c: C) {
        let w = (a.w - 6.0 * (all.len() - 1) as f32) / all.len() as f32;
        for (n, one) in all.iter().enumerate() {
            let key = Key(Part::Focus, name, n);
            let k = self.ui.tw(key, 2, (*one == now) as u8 as f32, 0.25, EASE);
            let on = main(c);
            let how = Skin { bg: mix(PLAIN.bg, on.bg, k), hot: mix(PLAIN.hot, on.hot, k), ink: mix(INK, on.ink, k), s: TEXT.num() };
            self.pill(p, key, r(a.x + (w + 6.0) * n as f32, a.y, w, a.h), &one.to_string(), how);
        }
    }

    /// Круг ещё не начат: сколько работать и сколько отдыхать.
    fn focus_pick(&mut self, p: &mut Paint, a: R, work: u32, rest: u32) {
        let c = self.look.main;
        say(p, t!("Работа", "Work"), TEXT, r(a.x, a.y + 2.0, 100.0, 26.0), INK);
        for (n, (name, sign)) in [("less", "−"), ("more", "+")].into_iter().enumerate() {
            self.pill(p, Key(Part::Focus, name, 0), r(a.right() - 70.0 + 38.0 * n as f32, a.y + 2.0, 32.0, 26.0), sign, Skin { s: TEXT.size(160), ..PLAIN });
        }
        self.focus_row(p, "work", r(a.x, a.y + 34.0, a.w, 28.0), &WORK, work, c);
        say(p, t!("Отдых", "Rest"), TEXT, r(a.x, a.y + 72.0, 60.0, 28.0), INK);
        self.focus_row(p, "rest", r(a.right() - 162.0, a.y + 72.0, 162.0, 28.0), &REST, rest, calm(c));
        let text = if self.focus_asks(Part::Focus) { t!("Заменить таймер?", "Replace timer?") } else { t!("Начать", "Start") };
        self.pill(p, Key(Part::Focus, "start", 0), r(a.x, a.y + 110.0, a.w, 34.0), text, main(c));
    }

    /// Круг идёт.
    fn focus_going(&mut self, p: &mut Paint, a: R, t: Timer) {
        let (c, rest) = (self.focus_tone(), t.lap == Lap::Rest);
        let end = self.focus_clock(t.left(unix()));
        let (name, about) = match (t.paused.is_some(), rest) {
            (true, _) => (t!("Пауза", "Pause"), t!("Время стоит и ждёт вас", "Time is standing still for you").to_string()),
            (_, true) => (t!("Отдых", "Rest"), f!("Снова к делу в {end}", "Back to work at {end}")),
            _ => (t!("Работа", "Work"), f!("Отдых в {end}, {}", "Rest at {end}, {}", mins(self.focus_long().1))),
        };
        let skip = Key(Part::Focus, "skip", 0);
        // на отдыхе слова уступают место третьей кнопке
        let k = self.ui.tw(skip, 3, rest as u8 as f32, 0.45, OUT);
        lines(p, (a.x, a.y + 54.0 - 20.0 * k), a.w, &[(name, TEXT.size(180).bold(), INK), (&about, TEXT, DIM)]);
        if k > 0.01 {
            let was = p.alpha;
            p.alpha = was * k;
            self.pill(p, skip, r(a.x, a.y + 80.0 - 8.0 * k, a.w, 32.0), t!("Пропустить отдых", "Skip the break"), PLAIN);
            p.alpha = was;
        }
        let w = (a.w - 8.0) / 2.0;
        self.pill(p, Key(Part::Focus, "pause", 0), r(a.x, a.y + 110.0, w, 34.0), if t.paused.is_some() { t!("Дальше", "Resume") } else { t!("Пауза", "Pause") }, main(c));
        self.pill(p, Key(Part::Focus, "end", 0), r(a.x + w + 8.0, a.y + 110.0, w, 34.0), t!("Закончить", "Finish"), PLAIN);
    }

    /// Который час будет через `left` миллисекунд.
    fn focus_clock(&self, left: f64) -> String {
        let t = self.time();
        let all = t.hour * 60 + t.min + ((t.sec as f64 + left / 1000.0) / 60.0) as i32;
        Moment { hour: all / 60 % 24, min: all % 60, ..t }.clock()
    }

    /// Карточка: работа кончилась или кончился отдых.
    pub(super) fn focus_card(&mut self, p: &mut Paint, a: R) {
        let (rest, been, work) = (self.focus.card == Card::Rest, self.been(Done), self.look.main);
        let mid = (a.x + SPOT.0, a.y + SPOT.1);
        // у «Продолжим?» отсчёта нет: кольцо просто наполняется, готовое к новому кругу
        let part = if rest { self.hand.x(self.now) / 100.0 } else { bend(OUT, (been - 0.15) / POUR) };
        self.focus_hoop(p, mid, CARD, part, 1.0, 1.0);
        if !self.pet_on {
            p.icon(if rest { CUP } else { PLAY }, r(mid.0 - 14.0, mid.1 - 14.0, 28.0, 28.0), self.focus_tone(), 1.7);
        }
        let (b, was) = (r(a.x + 104.0, a.y, a.w - 120.0, a.h), p.alpha);
        let line = |me: &Isle, p: &mut Paint, wait: f32| {
            let (k, by) = me.rise(been, wait, 0.5);
            p.alpha = was * k;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        };
        line(self, p, 0.06);
        let left = self.timer.map_or(0.0, |t| (t.left(unix()) / MIN).ceil()) as u32;
        let name = if rest { f!("Пора отдохнуть, {}", "Time for a break, {}", mins(left.max(1))) } else { t!("Продолжим?", "Carry on?").into() };
        say(p, &name, TEXT.size(150).bold(), r(b.x, b.y + 15.0, b.w + 10.0, 20.0), INK);
        p.pop();
        line(self, p, 0.12);
        let c = r(b.x, b.y + 36.0, b.w, 17.0);
        match self.focus_news() {
            n @ 1.. if rest => {
                let (key, text) = (Key(Part::Focus, "news", 0), f!("Пришло {}", "{} came", news(n)));
                let w = p.exact(&text, TEXT);
                self.ui.hit(r(c.x - 6.0, c.y - 2.0, w + 30.0, 21.0), key, Kind::Push);
                let hot = self.ui.warm(key);
                let ink = mix(calm(work), INK, hot);
                say(p, &text, TEXT, c, ink);
                p.icon("M9.500 6l6 6-6 6", r(c.x + w + 3.0 + 2.0 * hot, c.y + 2.0, 14.0, 14.0), ink, 2.2);
            }
            _ => say(p, &self.focus_today(), TEXT, c, DIM),
        }
        p.pop();
        line(self, p, 0.18);
        let all = if rest { [("extra", t!("Ещё 5 минут", "5 more min"), PLAIN), ("end", t!("Закончить", "Finish"), PLAIN)] } else { [("again", t!("Начать", "Start"), main(work)), ("later", t!("Не сейчас", "Not now"), PLAIN)] };
        let w = (b.w - 8.0) / 2.0;
        for (n, (name, text, how)) in all.into_iter().enumerate() {
            self.pill(p, Key(Part::Focus, name, 0), r(b.x + (w + 8.0) * n as f32, b.y + 60.0, w, 30.0), text, how);
        }
        p.pop();
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub(super) fn focus_report(&self) -> Value {
        let (f, t) = (&self.focus, self.focusing());
        json!({"on": self.focus_on(), "lap": t.and_then(|t| t.lap.name()), "left": t.map(|t| t.left(unix())), "paused": t.is_some_and(|t| t.paused.is_some()), "long": self.focus_long(), "today": self.focus_today(), "card": format!("{:?}", f.card), "missed": f.missed,
            "hush": self.hushed(), "tone": f.tone.x(self.now), "color": format!("{:08x}", self.focus_tone()), "big": f.big.text, "asks": self.focus_asks(Part::Focus) || self.focus_asks(Part::Home)})
    }

    /// Где питомец сидит на карточке: в кольце.
    pub(super) fn focus_seat(&self) -> Option<(f32, f32, f32)> {
        (self.focus.card != Card::None).then_some((SPOT.0 - SIZE.0 / 2.0, SPOT.1, 42.0))
    }

    /// И на странице: там же, над цифрами.
    pub(super) fn focus_nest(&self) -> (f32, f32, f32) {
        (66.0 - 184.0, 50.0 + 70.0 - 15.0, 52.0)
    }
}

/// Мышь и клавиатуру давно не трогали. В проверках человек всегда на месте: спрашивать о настоящем незачем.
pub(super) fn away() -> bool {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    if crate::view::window::quiet() || cfg!(test) {
        return false;
    }
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    unsafe { GetLastInputInfo(&mut i).as_bool() && GetTickCount().wrapping_sub(i.dwTime) > 40_000 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<Value>>>;

    fn isle(mut keep: Value) -> (Isle, Log) {
        keep["focus"] = json!(true);
        let log = Log::default();
        let own = log.clone();
        (Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false), log)
    }

    /// Круг, который кончится через `left` минут; минус: уже кончился.
    fn lap(kind: &str, total: f64, left: f64) -> Value {
        json!({"timer": {"total": total * MIN, "end": unix() + left * MIN, "lap": kind}})
    }

    fn press(i: &mut Isle, name: &'static str, n: usize) {
        i.focus_click(Key(Part::Focus, name, n));
    }

    /// Идущему кругу осталось чуть-чуть, и вот он кончился.
    fn finish(i: &mut Isle) {
        i.timer.as_mut().unwrap().end = unix() - 1.0;
        i.count();
    }

    fn mins_left(i: &Isle) -> f64 {
        (i.timer.unwrap().left(unix()) / MIN * 10.0).round() / 10.0
    }

    #[test]
    fn whole_lap() {
        let (mut i, _) = isle(json!({}));
        assert_eq!(i.focus_today(), "Сегодня ещё не начинали");
        press(&mut i, "start", 0);
        assert_eq!((i.timer.unwrap().lap, mins_left(&i), i.hushed(), i.left.text.as_str()), (Lap::Work, 45.0, true, "45 мин"));
        finish(&mut i);
        // отдых пошёл сам, карточка одна
        assert_eq!((i.timer.unwrap().lap, mins_left(&i), i.hushed(), i.pop, i.focus.card), (Lap::Rest, 10.0, false, Some(Done), Card::Rest));
        assert_eq!(i.focus_today(), "Сегодня 1 круг, 45 мин");
        press(&mut i, "extra", 0);
        assert_eq!((i.timer.unwrap().lap, mins_left(&i), i.hushed(), i.pop), (Lap::More, 5.0, true, None));
        finish(&mut i);
        assert_eq!((i.timer.unwrap().lap, i.focus_today().as_str()), (Lap::Rest, "Сегодня 1 круг, 50 мин"), "ещё пять минут не новый круг");
        finish(&mut i);
        // сам следующий круг не начинается
        assert!(i.timer.is_none() && i.pref("timer").is_null() && i.focus.card == Card::Again && i.pop == Some(Done));
        press(&mut i, "again", 0);
        assert_eq!((i.timer.unwrap().lap, i.pop), (Lap::Work, None));
        finish(&mut i);
        press(&mut i, "skip", 0);
        assert_eq!((i.timer.unwrap().lap, i.focus_today().as_str()), (Lap::Work, "Сегодня 2 круга, 1 ч 35 мин"));
        press(&mut i, "end", 0);
        assert!(i.timer.is_none() && i.focus_today() == "Сегодня 2 круга, 1 ч 35 мин", "брошенный сразу ничего не добавил");
    }

    #[test]
    fn pausing() {
        let (mut i, _) = isle(lap("work", 45.0, 30.0));
        press(&mut i, "pause", 0);
        assert!(!i.hushed() && i.timer.is_some_and(|t| t.paused.is_some()) && i.pref("timer")["lap"] == "work");
        // после перезапуска стоит там же
        let (j, _) = isle(Value::Object(i.keep.clone()));
        assert_eq!((mins_left(&j), j.timer.unwrap().lap, j.hushed()), (30.0, Lap::Work, false));
        press(&mut i, "pause", 0);
        assert!(i.hushed() && mins_left(&i) == 30.0);
        press(&mut i, "end", 0);
        assert_eq!(i.focus_today(), "Сегодня 15 мин", "минуты считаются, а круга не было");
    }

    /// Островок выключали или компьютер спал.
    #[test]
    fn slept() {
        for (kind, left, want, card, rest, today) in [
            ("work", 20.0, Some(Lap::Work), Card::None, 20.0, "Сегодня ещё не начинали"),
            // проспал конец работы: отдых уже идёт, и его осталось меньше
            ("work", -4.0, Some(Lap::Rest), Card::Rest, 6.0, "Сегодня 1 круг, 45 мин"),
            // прошёл и отдых, или от него осталось несколько секунд
            ("work", -9.5, None, Card::Again, 0.0, "Сегодня 1 круг, 45 мин"),
            ("work", -30.0, None, Card::Again, 0.0, "Сегодня 1 круг, 45 мин"),
            ("more", -4.0, Some(Lap::Rest), Card::Rest, 6.0, "Сегодня 45 мин"),
            ("rest", 3.0, Some(Lap::Rest), Card::None, 3.0, "Сегодня ещё не начинали"),
            ("rest", -3.0, None, Card::Again, 0.0, "Сегодня ещё не начинали"),
        ] {
            let mut keep = lap(kind, 45.0, left);
            keep["focus.rest"] = json!(10);
            let (mut i, _) = isle(keep);
            // середина дня, чтобы проверка не зависела от того, когда её запустили
            assert_eq!((i.timer.map(|t| t.lap), i.focus.card, i.pop.is_some()), (want, card, card != Card::None), "{kind} {left}");
            if want.is_some() {
                assert_eq!(mins_left(&i), rest, "{kind} {left}");
            }
            if Moment::now().hour > 0 {
                assert_eq!(i.focus_today(), today, "{kind} {left}");
            }
            i.unpop();
            assert!(i.pop.is_none(), "второй карточки следом нет");
        }
    }

    // подставить часы можно только в отладочной сборке
    #[cfg(debug_assertions)]
    #[test]
    fn midnight() {
        let (mut i, _) = isle(json!({}));
        i.fixed = Moment::of("2026-12-26T00:10:00");
        let day = i.time().number();
        assert_eq!([0.0, 9.0, 11.0, 24.0 * 60.0].map(|m| i.day_of(unix() - m * MIN) - day), [0, 0, -1, -1]);
        i.focus_add(1, 45.0 * MIN, unix() - 30.0 * MIN);
        assert_eq!(i.focus_today(), "Сегодня ещё не начинали", "этот круг кончился вчера");
        i.focus_add(1, 45.0 * MIN, unix());
        assert_eq!(i.focus_today(), "Сегодня 1 круг, 45 мин");
        // запоздавший вчерашний сегодняшнего не стирает
        i.focus_add(1, 45.0 * MIN, unix() - 30.0 * MIN);
        assert_eq!((i.focus_today().as_str(), &i.pref("focus.day")["laps"]), ("Сегодня 1 круг, 45 мин", &json!(1)));
        i.fixed = Moment::of("2026-12-27T09:00:00");
        assert_eq!(i.focus_today(), "Сегодня ещё не начинали");
        let sum = |laps, secs| Sum { day: 5, laps, secs }.say(5);
        assert_eq!([sum(3, 8100.0), sum(5, 13500.0), sum(0, 720.0), sum(21, 36000.0)], ["Сегодня 3 круга, 2 ч 15 мин", "Сегодня 5 кругов, 3 ч 45 мин", "Сегодня 12 мин", "Сегодня 21 круг, 10 ч"]);
        // испорченная запись: как будто её нет
        assert_eq!(Sum::read(&json!({"day": "вчера", "laps": -4, "secs": 1e300})), Sum { day: 0, laps: 0, secs: 86400.0 });
    }

    #[test]
    fn hush() {
        let (mut i, _) = isle(lap("work", 45.0, 30.0));
        let note = |i: &mut Isle, n: usize| i.heard(&json!({"t": "note", "app": "Почта", "title": format!("№{n}"), "text": "", "icon": format!("note:{n}")}));
        (0..25).for_each(|n| note(&mut i, n));
        assert!(i.pop.is_none() && i.focus.missed == 25 && i.notes_count() == 20);
        finish(&mut i);
        assert_eq!((i.focus.card, i.focus_news()), (Card::Rest, 25));
        i.focus_body();
        assert!(i.open && i.tab == Tab::Notes && i.focus_news() == 0, "нажатие на карточку открывает список");
        assert_eq!(i.notes_count(), 20, "пока смотрят, список цел");
        i.shut();
        i.pops_due(4);
        assert_eq!(i.notes_count(), 3);
        note(&mut i, 30);
        assert_eq!(i.pop, Some(Note), "на отдыхе уведомления снова всплывают");
        // остальное не глушится
        let (mut i, _) = isle(lap("work", 45.0, 30.0));
        i.heard(&json!({"t": "charge", "v": 9, "low": true}));
        assert!(i.hushed());
        // уведомления убраны: о них ни слова
        i.focus.missed = 3;
        i.heard(&json!({"t": "keeps", "k": "part.notes", "v": false}));
        assert_eq!((i.focus_news(), i.focus_tall()), (0, 182.0));
    }

    /// Отошёл на отдыхе: «Продолжим?» ждёт его, а когда вернулся, уходит не сразу.
    #[test]
    fn waiting() {
        let (mut i, _) = isle(lap("rest", 10.0, -1.0));
        assert_eq!(i.focus.card, Card::Again);
        assert_eq!([true, true, false, false].map(|away| i.focus_stays(away)), [Some(3.0), Some(3.0), Some(30.0), None]);
        i.now += 3700.0;
        assert_eq!(i.focus_stays(true), None, "но не вечно");
        i.unpop();
        i.hover = true;
        assert_eq!(i.focus_waits(), None, "карточки уже нет");
    }

    /// Место одно: таймер и фокус сменяют друг друга только со второго нажатия.
    #[test]
    fn replacing() {
        let (mut i, _) = isle(lap("work", 45.0, 30.0));
        let ready = Key(Part::Home, "ready", 0);
        i.home_click(ready);
        assert!(i.hushed() && i.focus_asks(Part::Home) && !i.focus_asks(Part::Focus));
        i.home_click(Key(Part::Home, "ready", 1));
        assert!(i.hushed(), "другая кнопка спрашивает заново");
        i.now += SURE + 0.1;
        i.home_click(Key(Part::Home, "ready", 1));
        assert!(i.hushed(), "опоздал: спрашивает снова");
        i.home_click(Key(Part::Home, "ready", 1));
        assert_eq!((i.timer.unwrap().lap, i.focus_today().as_str(), &i.pref("timer")["lap"]), (Lap::Plain, "Сегодня 15 мин", &Value::Null));
        press(&mut i, "start", 0);
        assert!(i.focusing().is_none() && i.focus_asks(Part::Focus));
        press(&mut i, "start", 0);
        assert!(i.hushed());
        // словами: там о замене уже сказано
        i.start(60, "чай");
        assert!(i.timer.unwrap().lap == Lap::Plain && !i.hushed());
        // обычный таймер зазвенел: плашка его, а не прежняя карточка
        i.focus.card = Card::Again;
        i.timer.as_mut().unwrap().end = unix() - 1.0;
        i.count();
        assert!(i.pop == Some(Done) && i.focus_size().is_none());
    }

    #[test]
    fn module() {
        let (mut i, _) = isle(lap("work", 45.0, 30.0));
        i.show(Tab::Focus);
        assert_eq!((i.tab, i.from, i.has_tab(Tab::Focus)), (Tab::Focus, Tab::Timer, true));
        i.heard(&json!({"t": "keeps", "k": "focus", "v": false}));
        assert!(i.timer.is_none() && i.pref("timer").is_null() && !i.has_tab(Tab::Focus) && i.tab != Tab::Focus && !i.due.iter().any(|d| matches!(d.0, Due::Own(Part::Focus, _))));
        // модуль убран, а запись осталась: круг не оживает, обычный таймер ходит как ходил
        let mut keep = lap("work", 45.0, 30.0);
        keep["focus"] = json!(false);
        let new = |keep: &Value| Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(|_| {}), false);
        assert!(new(&keep).timer.is_none());
        assert!(new(&json!({"timer": {"total": 6e4, "end": unix() + 6e4}})).timer.is_some());
    }

    #[test]
    fn asked() {
        for (q, want, sure) in [
            ("фокус", (None, None), true), ("Фокус 45", (Some(45), None), true), ("фокус 50 10", (Some(50), Some(10)), true), ("фокус 25/5", (Some(25), Some(5)), true), ("помодоро 25 мин, отдых 5 мин", (Some(25), Some(5)), true),
            ("фокус на 45 минут", (Some(45), None), true), ("фокус на час", (Some(60), None), true), ("сосредоточиться", (None, None), true), ("фокус 40мин", (Some(40), None), true), ("focus", (None, None), false), ("pomodoro 25", (Some(25), None), true),
            ("focus 45 minutes", (Some(45), None), true), ("focus for an hour", (Some(60), None), true), ("focus for 50 min with 10 min break", (Some(50), Some(10)), true),
        ] {
            assert_eq!(read(q), Some((want, sure)), "{q}");
        }
        for q in ["", "фоку", "фокусировка", "фокус 0", "фокус 500", "фокус 45 90", "фокус 1 2 3", "фокус внимания", "focus writer", "45", "фокус 99999999999999", "таймер 10", "/", "фокус 5км"] {
            assert_eq!(read(q), None, "{q}");
        }
    }

    #[test]
    fn lengths() {
        let (mut i, _) = isle(json!({"focus.work": 50, "focus.rest": "много"}));
        assert_eq!(i.focus_long(), (50, 10));
        let turn = |i: &mut Isle, name| {
            press(i, name, 0);
            i.focus_long().0
        };
        assert_eq!([turn(&mut i, "less"), turn(&mut i, "less"), turn(&mut i, "more"), turn(&mut i, "more")], [45, 40, 45, 50]);
        i.focus_keep(1, 10);
        assert_eq!([turn(&mut i, "less"), turn(&mut i, "more")], [5, 10]);
        i.focus_keep(MOST, 10);
        assert_eq!(turn(&mut i, "more"), MOST);
        press(&mut i, "work", 1);
        press(&mut i, "rest", 2);
        assert_eq!(i.focus_long(), (25, 15));
    }

    #[test]
    fn telling() {
        let say = |left: f64, fine| {
            let (t, next) = shown(Lap::Work, left, fine);
            (t, next.round())
        };
        assert_eq!(say(45.0 * MIN, false), ("45 мин".into(), 0.0));
        assert_eq!(say(44.5 * MIN, false), ("45 мин".into(), 3e4), "следующий кадр через полминуты");
        assert_eq!(say(44.5 * MIN, true).1, 0.0);
        assert_eq!((say(59_400.0, false), say(900.0, false)), (("1 мин".into(), 400.0), ("0:01".into(), 900.0)));
        assert_eq!(shown(Lap::Plain, 90_300.0, false), ("1:31".into(), 300.0));
        assert_eq!([minutes(2700), minutes(7200), minutes(59)], ["45:00", "120:00", "0:59"]);
        // отдых ни с каким цветом работы не сливается
        for work in [0x3ddc75ff, 0x6ea8ffff, 0x5fa0f0ff, 0x4fd8c4ff, 0xffa630ff, 0xffffffff, 0xff6fa8ff, 0x9a8cffff] {
            let far = [24, 16, 8].iter().map(|s| (work >> s & 255u32).abs_diff(calm(work) >> s & 255)).sum::<u32>();
            assert!(far > 100, "{work:08x} {far}");
        }
    }
}
