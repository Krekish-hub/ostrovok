//! Карточка целиком: фон, появление, кнопки, правка. Что внутри, рисуют `time.rs` и `live.rs`.
//! Те же карточки, только маленькие, стоят на странице настроек, поэтому окна здесь нет и в помине.
use super::super::ui::{fade, Key, Kind as Hit, Part, Ui};
use super::super::*;
use super::feed::Feed;
use super::grid::Size;
use super::{over, Kind, Tone};
use crate::paint::{mix, r, Align, Paint, C, R, S, TEXT};

/// Отступ от края карточки: на нём стоит всё, что внутри.
pub const PAD: f32 = 16.0;
/// Вокруг карточки на её листе: место под тень.
pub const AIR: f32 = 30.0;
pub const SMALL: S = TEXT.size(115);
pub const HEAD: S = TEXT.size(150).bold();
/// Сколько секунд содержимое всплывает, когда карточка появилась.
const RISE: f64 = 0.95;

const CROSS: &str = "M7 7l10 10M17 7 7 17";
const DONE: &str = "M5.5 12.5l4.200 4.200 8.800-9.400";
const FACE: &str = "M20 12a8 8 0 1 1-2.600-5.900M20 4v4.500h-4.500";

/// Всё, чем рисует одна карточка в одном кадре.
pub struct Pen<'a> {
    pub p: &'a mut Paint,
    pub f: &'a mut Feed,
    pub t: Tone,
    pub now: f64,
    pub still: bool,
    pub size: Size,
    pub face: u8,
    /// Место содержимого на листе. Сама карточка в `shell`: пока меняется размер, она ещё не такая.
    pub a: R,
    pub shell: R,
}

impl Pen<'_> {
    /// Строка: буквы посередине `a` по высоте, а не строка вместе с местом под «у» и «р».
    pub fn say(&mut self, t: &str, s: S, a: R, c: C) {
        self.p.text(t, s, r(a.x, a.y - s.size as f32 * 0.0035, a.w, a.h), c);
    }

    /// Большая цифра: ровно посередине `a` стоят сами цифры.
    pub fn num(&mut self, t: &str, s: S, a: R, c: C) {
        self.p.text(t, s, r(a.x, a.y - s.size as f32 * 0.0066, a.w, a.h), c);
    }

    /// Часть содержимого, которая всплывает через `wait` секунд после появления.
    pub fn after(&mut self, went: f32, wait: f32, f: impl FnOnce(&mut Self)) {
        let k = if self.still { 1.0 } else { bend(OUT, (went - wait) / 0.55) };
        if k >= 1.0 {
            return f(self);
        }
        let was = self.p.alpha;
        self.p.alpha = was * k;
        self.p.push((0.0, 0.0), (1.0, 1.0), (0.0, 10.0 * (1.0 - k)));
        f(self);
        self.p.pop();
        self.p.alpha = was;
    }

    /// Кольцо: дорожка и показание на ней.
    pub fn ring(&mut self, at: (f32, f32), far: f32, bold: f32, part: f32, c: C) {
        self.p.arc(at, far, 1.0, mix(self.t.fill, fade(c, 0.2), 0.75), bold);
        self.p.arc(at, far, part.clamp(0.0, 1.0), c, bold);
    }

    pub fn icon(&mut self, shape: &'static str, (x, y): (f32, f32), side: f32, c: C, bold: f32) {
        self.p.icon(shape, r(x - side / 2.0, y - side / 2.0, side, side), c, bold);
    }

    pub fn width(&mut self, t: &str, s: S) -> f32 {
        self.p.exact(t, s)
    }
}

/// Место полосок звука на листе: левый край, середина, высота и цвет.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Strip {
    pub x: f32,
    pub y: f32,
    pub h: f32,
    pub ink: C,
}

/// Живое состояние карточки: переходы, цифры, полоски. Ни где она лежит, ни какая она, здесь не знают.
pub struct Face {
    pub ui: Ui,
    /// Часы, минуты, остаток таймера.
    pub rolls: [Roll; 3],
    pub world: super::time::WorldCache,
    /// С какого времени на виду нынешнее содержимое.
    pub since: f64,
    /// Полоски звука и самое громкое за последнее время.
    pub bars: [f32; 4],
    peak: f32,
    /// Полоски кладёт на стол само окно своим маленьким листом: ради них карточка целиком не перерисовывается.
    pub apart: bool,
    pub strip: Option<Strip>,
    /// Месяц, который листают, считая от нынешнего.
    pub by: i32,
    /// Какая заметка на малой карточке.
    pub note: usize,
    /// Выбранный день и программа на карточке о времени и с каких пор каждая строка на виду.
    pub day: Option<i32>,
    pub app: Option<String>,
    pub rows: Vec<(usize, f64)>,
    /// Когда сменилась обложка, какой она была и когда сменилась песня.
    pub turn: f64,
    pub old: Option<Cover>,
    pub sung: f64,
    /// Правка: насколько она видна.
    pub edit: Tw,
}

impl Default for Face {
    fn default() -> Face {
        Face { ui: Ui::default(), rolls: Default::default(), world: Default::default(), since: -99.0, bars: [0.2; 4], peak: 0.0, apart: false, strip: None, by: 0, note: 0, day: None, app: None, rows: Vec::new(), turn: -99.0, old: None, sung: -99.0, edit: Tw::at(0.0) }
    }
}

pub fn key(name: &'static str, n: usize) -> Key {
    Key(Part::Wid, name, n)
}

impl Face {
    /// Двигается ли что-нибудь внутри.
    pub fn busy(&self, now: f64) -> bool {
        self.ui.busy() || self.edit.busy(now) || now < self.since.max(self.sung) + RISE || now < self.turn + 0.6 || self.rolls.iter().any(|l| l.busy(now))
    }

    /// Содержимое новое: всплывёт заново.
    pub fn fresh(&mut self, now: f64) {
        self.since = now;
    }

    pub fn went(&self, now: f64) -> f32 {
        (now - self.since) as f32
    }

    /// Полоски под музыку: вверх быстро, вниз мягко, и на тихом звуке тоже живые.
    pub fn hear(&mut self, v: f32, now: f64) {
        self.peak = (self.peak * 0.99).max(v).max(8.0);
        let x = v / self.peak;
        for (n, part) in [0.55, 0.8, 0.65, 0.45].into_iter().enumerate() {
            // вместо случая у каждой полоски своя волна
            let own = 0.5 + 0.5 * (now * (5.1 + 1.7 * n as f64) + n as f64 * 1.9).sin() as f32;
            let to = 0.2 + 0.8 * x * x * (part + own * 0.45).min(1.0);
            let was = self.bars[n];
            self.bars[n] = if v > 0.0 { was + (to - was) * if to > was { 0.6 } else { 0.28 } } else { 0.2 + (was - 0.2) * 0.6 };
        }
    }

    /// Карточка на листе: `c.a` её место. Прежние кнопки забыты, новые названы.
    pub fn draw(&mut self, c: &mut Pen, kind: Kind) {
        self.ui.fresh();
        self.strip = None;
        (self.ui.now, self.ui.still) = (c.now, c.still);
        self.shell(c, 1.0);
        let k = self.edit.x(c.now);
        self.ui.deaf = k > 0.5;
        self.inside(c, kind, 1.0 - k);
        self.ui.deaf = k <= 0.5;
        if k > 0.0 {
            self.tools(c, kind, k);
        }
        self.ui.deaf = false;
    }

    /// Содержимое, видимое на долю `seen`. Под правкой оно остаётся тенью.
    fn inside(&mut self, c: &mut Pen, kind: Kind, seen: f32) {
        let was = c.p.alpha;
        let k = 0.1 + 0.9 * seen;
        c.p.alpha = was * k;
        let s = 0.95 + 0.05 * seen;
        c.p.push(c.a.mid(), (s, s), (0.0, 0.0));
        match kind {
            Kind::Clock => self.clock(c),
            Kind::Month => self.month(c),
            Kind::Sky => self.sky(c),
            Kind::Tune => self.tune(c),
            Kind::Pc => self.pc(c),
            Kind::Note => self.note(c),
            Kind::Focus => self.focus(c),
            Kind::Cells => self.cells(c),
            Kind::Games | Kind::Hours => self.spent(c, kind),
        }
        c.p.pop();
        c.p.alpha = was;
    }

    /// Фон с тенью и тонкой каймой.
    pub fn shell(&mut self, c: &mut Pen, k: f32) {
        let (a, round, t) = (c.shell, c.t.round, c.t);
        if !c.p.plain {
            c.p.cast(r(a.x + 5.0, a.y + 9.0, a.w - 10.0, a.h - 10.0), (round - 5.0).max(1.0), 7.0, if t.light { 0.24 } else { 0.42 } * k);
        }
        c.p.replace(a, round, t.bg, c.p.alpha);
        c.p.border(a.grow(-0.5), round - 0.5, 1.0, t.rim);
    }

    /// Рисунок во всю карточку: переход цвета сверху вниз.
    pub fn wash(&mut self, c: &mut Pen, from: C, to: C) {
        let (a, round) = (c.a, c.t.round);
        c.p.rise(a, round, from, to);
        c.p.border(a.grow(-0.5), round - 0.5, 1.0, 0xffffff1c);
    }

    // ---------- кнопки ----------

    /// Кнопка-таблетка. `c1`: чем залита, None: обычная тихая.
    pub fn pill(&mut self, c: &mut Pen, k: Key, a: R, text: &str, strong: Option<C>) {
        self.ui.hit(a, k, Hit::Push);
        let (hot, s) = (self.ui.warm(k), self.ui.sink(k, 0.94));
        let (bg, ink) = match strong {
            Some(m) => (mix(m, 0xffffffff, 0.16 * hot), over(m)),
            None => (mix(c.t.fill, c.t.hot, hot), c.t.ink),
        };
        c.p.push(a.mid(), (s, s), (0.0, 0.0));
        c.p.fill(a, a.h / 2.0, bg);
        c.say(text, TEXT.bold().mid(), a, ink);
        c.p.pop();
    }

    /// Круглая кнопка: `draw` рисует значок в её середине. `bg`: заливка в покое.
    pub fn knob(&mut self, c: &mut Pen, k: Key, a: R, bg: C, hot: C, draw: impl FnOnce(&mut Pen, (f32, f32))) {
        self.ui.hit(a, k, Hit::Push);
        let (warm, s) = (self.ui.warm(k), self.ui.sink(k, 0.88));
        c.p.push(a.mid(), (s, s), (0.0, 0.0));
        c.p.fill(a, a.h / 2.0, mix(bg, hot, warm));
        draw(c, a.mid());
        c.p.pop();
    }

    /// Цифры, которые меняются прокруткой. `x`: левый край, `y`: середина цифр.
    pub fn digits(&mut self, c: &mut Pen, n: usize, text: &str, s: S, (x, y): (f32, f32), ink: C) {
        self.rolls[n].set(c.now, text, !c.still);
        // `roll` сам поднимает только мелкие надписи
        let up = if s.size > 400 { s.size as f32 * 0.0066 } else { 0.0 };
        draw::roll(c.p, &self.rolls[n], s, c.now, (x, y - up), 0.0, ink);
    }

    /// Показать нечего: рисунок, одна-две строки и, если помочь можно, кнопка.
    pub fn empty(&mut self, c: &mut Pen, shape: &'static str, title: &str, more: &str, ask: Option<(&'static str, &str)>) {
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let small = c.size == Size::S;
        let more = if small && ask.is_some() { "" } else { more };
        let wide = a.w - PAD * 2.0;
        let lines = if more.is_empty() { 0.0 } else { c.p.measure(more, S { lines: 0, ..SMALL.mid() }, wide.min(256.0)).1 };
        let parts = [34.0, 12.0 + 20.0, if more.is_empty() { 0.0 } else { 4.0 + lines }, if ask.is_some() { 12.0 + 30.0 } else { 0.0 }];
        let mut y = a.y + (a.h - parts.iter().sum::<f32>()) / 2.0;
        c.after(went, 0.05, |c| c.icon(shape, (a.mid().0, y + 17.0), 30.0, t.dim, 1.7));
        y += parts[0] + 12.0;
        c.after(went, 0.1, |c| c.say(title, TEXT.size(if small { 130 } else { 145 }).bold().mid(), r(a.x + PAD / 2.0, y, a.w - PAD, 20.0), t.ink));
        y += 20.0;
        if !more.is_empty() {
            let b = r(a.mid().0 - wide.min(256.0) / 2.0, y + 4.0, wide.min(256.0), lines + 1.0);
            c.after(went, 0.14, |c| c.p.text(more, S { lines: 0, ..SMALL.mid() }, b, t.dim));
            y += parts[2];
        }
        if let Some((name, text)) = ask {
            let w = c.width(text, TEXT.bold()) + 32.0;
            let b = r(a.mid().0 - w / 2.0, y + 12.0, w, 30.0);
            c.after(went, 0.2, |c| self.pill(c, key(name, 0), b, text, Some(t.main)));
        }
    }

    // ---------- правка ----------

    /// Правка: размеры посередине, лицо под ними, убрать и готово по углам. За остальное место карточку тянут.
    fn tools(&mut self, c: &mut Pen, kind: Kind, k: f32) {
        let (a, t, was) = (c.shell, c.t, c.p.alpha);
        c.p.alpha = was * k;
        let s = 0.9 + 0.1 * k;
        c.p.push(a.mid(), (s, s), (0.0, 0.0));
        let more = kind.faces() > 1;
        let (x, y) = (a.mid().0, a.mid().1 + if more { -1.0 } else { 9.0 });
        let warn = t.data(WARN);
        let side = 28.0;
        self.knob(c, key("drop", 0), r(a.x + 11.0, a.y + 11.0, side, side), t.fill, fade(warn, 0.32), |c, at| c.icon(CROSS, at, 16.0, warn, 2.4));
        self.knob(c, key("done", 0), r(a.right() - 11.0 - side, a.y + 11.0, side, side), t.main, mix(t.main, 0xffffffff, 0.16), |c, at| c.icon(DONE, at, 16.0, over(t.main), 2.6));
        c.say(kind.name(), SMALL.bold().mid(), r(a.x + 40.0, a.y + 11.0, a.w - 80.0, side), t.dim);
        // три размера: рисунком, буквы пришлось бы переводить
        let b = r(x - 57.0, y - 17.0, 114.0, 36.0);
        c.p.fill(b, 18.0, t.fill);
        let at = self.ui.tw(key("size", 9), 0, c.size as u8 as f32, 0.4, OUT);
        c.p.fill(r(b.x + 3.0 + 36.0 * at, b.y + 3.0, 36.0, 30.0), 15.0, t.hot);
        for (n, (w, h)) in [(9.0, 9.0), (19.0, 9.0), (19.0, 17.0)].into_iter().enumerate() {
            let own = r(b.x + 3.0 + 36.0 * n as f32, b.y + 3.0, 36.0, 30.0);
            self.ui.hit(own, key("size", n), Hit::Push);
            let on = self.ui.tw(key("size", n), 1, if n == c.size as usize { 1.0 } else if self.ui.over == Some(key("size", n)) { 0.7 } else { 0.0 }, 0.2, EASE);
            let (x, y) = own.mid();
            c.p.border(r(x - w / 2.0, y - h / 2.0, w, h), 3.0, 1.8, mix(t.dim, t.ink, on));
        }
        if more {
            let text = t!("Другой вид", "Other face");
            let w = c.width(text, SMALL.bold()) + 44.0;
            let b = r(x - w / 2.0, y + 28.0, w, 28.0);
            let k = key("face", 0);
            self.ui.hit(b, k, Hit::Push);
            let (hot, s) = (self.ui.warm(k), self.ui.sink(k, 0.94));
            // каждое нажатие проворачивает стрелку на целый оборот
            let spin = self.ui.tw(k, 2, c.face as f32, 0.5, OUT);
            c.p.push(b.mid(), (s, s), (0.0, 0.0));
            c.p.fill(b, 14.0, mix(t.fill, t.hot, hot));
            let mid = (b.x + 19.0, b.mid().1);
            c.p.spin(mid, 360.0 * spin);
            c.icon(FACE, mid, 14.0, t.ink, 2.2);
            c.p.pop();
            c.say(text, SMALL.bold(), r(b.x + 32.0, b.y, w, b.h), t.ink);
            c.p.pop();
        }
        c.p.pop();
        c.p.alpha = was;
    }
}

/// Полоски звука; `x`, `y` на том листе, где их рисуют.
pub fn strip(p: &mut Paint, bars: &[f32; 4], s: Strip) {
    for (n, k) in bars.iter().enumerate() {
        let h = (s.h * k).max(3.0);
        p.fill(r(s.x + n as f32 * 5.5, s.y - h / 2.0, 3.0, h), 1.5, s.ink);
    }
}

/// Место под карточку, пока её несут: сюда она ляжет.
pub fn nest(p: &mut Paint, a: R, t: &Tone) {
    let c = if t.light { 0x000000ff } else { 0xffffffff };
    p.fill(a, t.round, fade(c, 0.1));
    p.border(a.grow(-1.0), t.round - 1.0, 2.0, fade(c, 0.34));
}

/// Строка посередине.
pub fn mid(s: S) -> S {
    S { align: Align::Mid, ..s }
}
