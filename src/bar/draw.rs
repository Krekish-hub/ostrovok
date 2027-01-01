//! Как выглядит док: кадр рисуется целиком, а места для мыши (`hits`) собираются заново вместе с ним.
//! Размеры внутри карточек в `em`: это 13 точек экрана, какой бы ни была сама панель.
use super::*;
use crate::paint::{mix, S, TEXT};

const INK: C = 0xf5f5f7ff;
const DIM: C = 0x98989fff;
const FILL: C = 0xffffff1c;
const WARN: C = 0xff5d55ff;
const FEAST: C = 0xff7a70ff;
/// Шаг значков у часов и самый высокий список в быстрых настройках.
const CELL: f32 = 3.4;
const LIST: f32 = 11.5;

const DOWN: &str = "M6 14.5 12 8.5l6 6";
const WIFI: &str = "M3.5 9.5a12.5 12.5 0 0 1 17 0M6.5 13a8 8 0 0 1 11 0M9.5 16.3a3.7 3.7 0 0 1 5 0O 12 19 .6";
const BLUETOOTH: &str = "M7 7.5 17 16.5 12 21V3l5 4.5-10 9";
const ARCS: [&str; 3] = ["M9.5 16.3a3.7 3.7 0 0 1 5 0O 12 19 .6", "M6.5 13a8 8 0 0 1 11 0", "M3.5 9.5a12.5 12.5 0 0 1 17 0"];
const SOUND: [&str; 3] = [
    "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5",
    "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4.2 4.2 0 0 1 0 6",
    "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a7.8 7.8 0 0 1 0 11",
];
const SUN: &str = "O 12 12 4M12 3v1.5M12 19.5V21M3 12h1.5M19.5 12H21M5.6 5.6l1.1 1.1M17.3 17.3l1.1 1.1M5.6 18.4l1.1-1.1M17.3 6.7l1.1-1.1";
const WIRE: &str = "M15 20l3-3h2a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h2l3 3zM6 8v1.5M10 8v1.5M14 8v1.5M18 8v1.5";
const LOST: &str = "M3.5 9.5a12.5 12.5 0 0 1 17 0M6.5 13a8 8 0 0 1 11 0M9.5 16.3a3.7 3.7 0 0 1 5 0O 12 19 .6M4.5 4.5l15 15";
const PLACE: &str = "M12 21C12 21 18.5 15.3 18.5 10a6.5 6.5 0 0 0-13 0C5.5 15.3 12 21 12 21zO 12 10 2.3";
const CROSS: &str = "M6 6l12 12M18 6 6 18";

impl Tool {
    fn shape(self) -> &'static str {
        match self {
            Tool::Start => "Q 4 4 6.5 6.5 2Q 13.5 4 6.5 6.5 2Q 4 13.5 6.5 6.5 2Q 13.5 13.5 6.5 6.5 2",
            Tool::Files => "M3.5 7.5A2 2 0 0 1 5.5 5.5h4l2 2.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z",
            Tool::Tasks => "M3.5 12.5h4l2.5-7 4 13 2.5-6h4",
            Tool::Tray => DOWN,
            Tool::Quick => WIFI,
            Tool::Bare => "M6 4.5l6 5 6-5M6 10.5l6 5 6-5M5.5 20h13",
            Tool::Lang | Tool::Clock => "",
        }
    }
}

fn output(kind: &str) -> &'static str {
    match kind {
        "phones" => "M4.5 15v-3a7.5 7.5 0 0 1 15 0v3Q 3.5 14 4 6 1.6Q 16.5 14 4 6 1.6",
        "screen" => "Q 3.5 5 17 11 2M9 20h6",
        _ => "Q 6.5 3.5 11 17 2.5O 12 14 3O 12 7.5 .7",
    }
}

fn cross(a: R, b: R) -> R {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    r(x, y, (a.right().min(b.right()) - x).max(0.0), (a.bottom().min(b.bottom()) - y).max(0.0))
}

impl View {
    pub(super) fn time(&self) -> Moment {
        self.fixed.unwrap_or_else(Moment::now)
    }

    /// Начертание в долях обычного размера карточек.
    fn font(&self, k: f32) -> S {
        TEXT.size((self.em(k) * 10.0).round() as u16)
    }

    pub(super) fn glow(&self, id: Id) -> f32 {
        self.warm.get(&id).map_or(0.0, |g| g.x.clamp(0.0, 1.0))
    }

    pub(super) fn push(&self, id: Id) -> f32 {
        self.firm.get(&id).map_or(0.0, |g| g.x.clamp(0.0, 1.0))
    }

    /// None: видеокарта пропала, рисовать надо заново.
    pub(super) fn draw(&mut self, now: Instant) -> Option<()> {
        let mut p = self.p.take()?;
        p.begin();
        self.hits.clear();
        let t = self.time();
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, (1.0 - self.slide.x) * 100.0));
        self.panel(&mut p, &t, now);
        self.walker(&mut p, now);
        self.snowfall(&mut p);
        self.hint(&mut p);
        for what in POPS {
            if self.leaf(what).k.x > 0.004 {
                self.card(&mut p, what, &t);
            }
        }
        p.pop();
        #[cfg(debug_assertions)]
        self.back.iter().for_each(|c| p.under(*c));
        p.end().ok()?;
        self.p = Some(p);
        // часы идут сами: просыпаемся ровно со сменой минуты, а с открытым календарём секунды
        let left = if self.leaf(Pop::Cal).on { 1000 - t.ms } else { 60_000 - t.sec * 1000 - t.ms };
        let blink = self.blink().into_iter().chain(self.slow.then_some(Duration::from_millis(33)));
        let next = self.fixed.is_none().then(|| blink.fold(Duration::from_millis(left as u64 + 4), Duration::min));
        self.soon = next.into_iter().chain(self.snow.flows.then_some(Duration::from_millis(15))).chain(self.walk.slight.then_some(Duration::from_millis(40))).min().map(|d| now + d);
        Some(())
    }

    // ---------- панель ----------

    fn panel(&mut self, p: &mut Paint, t: &Moment, now: Instant) {
        let mut a = r(self.left - 9.0, p.snap(self.tall - 70.0), self.width + 18.0, p.snap(62.0));
        if self.wake == 0.0 {
            (a.x, a.w) = (p.snap(a.x), p.snap(a.w));
        }
        p.cast(r(a.x + 8.0, a.y + 18.0, a.w - 16.0, a.h - 16.0), 14.0, 15.0, 0.73);
        p.hole(a, 22.0); // стекло бывает прозрачным, под ним тени быть не должно
        p.rise(a, 22.0, self.tint[0], self.tint[1]);
        p.border(a.grow(0.5), 22.5, 0.5, 0x000000aa);
        p.border(a, 22.0, 1.0, 0xffffff1a);
        p.clip(r(a.x, a.y, a.w, 5.0));
        p.border(a, 22.0, 1.0, 0xffffff1f);
        p.unclip();
        self.dress(p, a);
        let held = self.drag.as_ref().filter(|d| d.moved).map(|d| d.key.clone());
        let mut all: Vec<usize> = (0..self.items.len()).collect();
        all.sort_by_key(|n| held.as_ref() == Some(&self.items[*n].key)); // взятый значок поверх остальных
        for n in all {
            self.one(p, n, t, now);
        }
    }

    fn one(&mut self, p: &mut Paint, n: usize, t: &Moment, now: Instant) {
        let time = (now - self.zero).as_secs_f32();
        let folder = Some(self.items[n].key.clone()).filter(|k| k.starts_with('+'));
        // значок, который отпустят в папку, уменьшается под неё
        let into = self.into.is_some() && self.drag.as_ref().is_some_and(|d| d.key == self.items[n].key);
        let more = self.more();
        let contrast = self.contrast_marks;
        let View { items, icons, blue, .. } = self;
        let (i, blue) = (&mut items[n], *blue);
        let (mut x, mut base) = (i.x + i.off.x, self.tall - 19.0);
        // в покое всё стоит точно по точкам экрана: края и значки чёткие
        let still = self.wake == 0.0 && self.slide.x == 1.0 && i.off.x == 0.0 && i.lift == 0.0 && i.a == 1.0;
        if still {
            let half = if i.tool == Some(Tool::Clock) { 34.0 } else { 20.0 };
            (x, base) = (p.snap(x - half) + half, p.snap(base - 42.0) + 42.0);
        }
        p.alpha = i.a;
        if i.sep {
            // ровно одна точка экрана, а не две полупрозрачные
            let one = (p.scale.round().max(1.0)) / p.scale;
            p.fill(r(if still { p.snap(x - one / 2.0) } else { x - one / 2.0 }, p.snap(self.tall - 55.0), one, p.snap(32.0)), 0.0, 0xffffff26);
            p.alpha = 1.0;
            return;
        }
        let dot = i.dot.x.clamp(0.0, 1.0);
        if dot > 0.01 {
            // чем длиннее, тем ближе к человеку: впереди, открыто, свёрнуто (точка), работает без окон (колечко)
            let (tone, wide) = i.live.dot(mix(0xffffffc0, blue, ((i.wide.x - OPEN) / (AHEAD - OPEN)).clamp(0.0, 1.0)), i.wide.x);
            let k = dot * more;
            let (w, h) = if contrast {
                // Keep the four existing shapes distinct without depending on color.
                if i.back { (8.5 * k, 8.5 * k) } else { ((wide * 1.28).max(8.0) * k, 7.0 * k) }
            } else if i.back { (RING * k, RING * k) } else { (wide * k, SMALL * k) };
            let mut a = r(x - w / 2.0, self.tall - if contrast { 13.8 } else { 14.0 } - h / 2.0, w, h);
            if still && dot == 1.0 {
                (a.x, a.y) = (p.snap(a.x), p.snap(a.y));
            }
            if contrast {
                // Two tones keep the mark legible on dark or translucent backgrounds.
                // A background app stays hollow and the bright running/active marks keep
                // their existing accent/attention hue. Geometry follows the existing fade.
                if i.back {
                    p.border(a, h / 2.0, 3.0 * k, 0x080910ff);
                    p.border(a.grow(-0.65 * k), h / 2.0 - 0.65 * k, 1.6 * k, 0xffffffff);
                } else {
                    p.fill(a, h / 2.0, 0x080910ff);
                    p.fill(a.grow(-0.75 * k), h / 2.0 - 0.75 * k, mix(tone | 255, 0xffffffff, 0.36));
                }
            } else if i.back { p.border(a, h / 2.0, 1.6 * more, 0xffffffd0) } else { p.fill(a, h / 2.0, tone) }
        }
        let hop = i.leap(now);
        let k = i.s * (0.4 + 0.6 * i.a) * (1.0 + 0.1 * i.lift + 0.12 * i.take + 0.13 * (i.gulp * std::f32::consts::PI).sin()) * if into { 0.6 } else { 1.0 };
        let k = if (k - 1.0).abs() < 0.0005 { 1.0 } else { k };
        p.push((x, base), (k, k), (0.0, -(hop + i.lift * 9.0 + i.hot * 4.0)));
        p.alpha = i.a * (1.0 - 0.3 * i.firm);
        let small = r(x - 20.0, base - 42.0, 40.0, 40.0);
        let tile = mix(0xffffff1c, 0xffffff2e, i.warm);
        let (warm, take) = (i.warm, i.take);
        match i.tool {
            None if folder.is_some() => self.tile(p, &folder.unwrap_or_default(), x, base, warm, take),
            Some(Tool::Clock) => {
                p.fill(r(x - 34.0, base - 42.0, 68.0, 40.0), 12.0, tile);
                p.text(&t.clock(), TEXT.size(140).bold().mid().num(), r(x - 34.0, base - 36.4, 68.0, 16.1), INK);
                p.text(&t.short(), TEXT.size(110).mid().num(), r(x - 34.0, base - 20.3, 68.0, 12.6), DIM);
            }
            Some(Tool::Lang) => {
                p.fill(small, 12.0, tile);
                p.text(if self.lang.is_empty() { "··" } else { &self.lang }, TEXT.size(140).bold().mid(), small, INK);
            }
            Some(tool) => {
                p.fill(small, 12.0, tile);
                let shape = match (tool, self.q.via.as_deref()) {
                    (Tool::Quick, Some("wire")) => WIRE,
                    (Tool::Quick, Some("")) => LOST,
                    _ => tool.shape(),
                };
                p.icon(shape, r(x - 11.0, base - 33.0, 22.0, 22.0), INK, 1.8);
            }
            None => {
                let a = r(x - 22.0, base - 44.0, 44.0, 44.0);
                if i.lift > 0.01 {
                    let was = p.alpha;
                    p.alpha *= i.lift;
                    p.cast(r(x - 18.0, base - 34.0, 36.0, 36.0), 9.0, 7.0, 0.75);
                    p.alpha = was;
                }
                let icon = icons.get_mut(&i.key);
                let old = icon.as_ref().and_then(|c| Some((c.was.clone()?, crate::paint::ease(c.seen))));
                match icon.and_then(|c| c.bitmap(p, k > 1.0)) {
                    Some(b) if old.is_some() => {
                        let (was, n) = old.unwrap();
                        p.image(&was, a, 0.0, 1.0 - n);
                        p.image(&b, a, 0.0, n);
                    }
                    Some(b) if k == 1.0 && still => p.crisp(&b, a),
                    Some(b) => p.image(&b, a, 0.0, 1.0),
                    None => {
                        p.fill(small, 12.0, FILL);
                        let one: String = i.name.chars().next().unwrap_or('?').into();
                        p.text(&one, TEXT.size(170).bold().mid(), small, INK);
                    }
                }
                signs::draw(&mut i.live, p, x, base, blue, time, k == 1.0 && still);
            }
        }
        p.pop();
        p.alpha = 1.0;
    }

    /// Мелкой панели отметки под значками нужны покрупнее, иначе их не различить.
    pub(super) fn more(&self) -> f32 {
        (1.0 / self.z).clamp(1.0, 1.25)
    }

    /// Название под курсором.
    fn hint(&mut self, p: &mut Paint) {
        let carried = self.drag.as_ref().is_some_and(|d| d.moved);
        let it = if carried || self.open().is_some() { None } else { self.under().filter(|i| !i.sep) };
        let found = it.map(|i| {
            let name = if i.tool == Some(Tool::Clock) { self.time().long() } else if i.back { f!("{} · работает в фоне", "{} · in the background", i.name) } else { i.live.percent().map_or_else(|| i.name.clone(), |n| format!("{} · {}", i.name, crate::lang::cent(n))) };
            (name, i.x, self.tall - 31.0 - ICON * i.s)
        });
        self.tip.on = found.is_some();
        if let Some((text, x, y)) = found {
            (self.tip.text, self.tip.x, self.tip.y) = (text, x, y);
        }
        let k = self.tip.k.x.clamp(0.0, 1.0);
        if k < 0.01 || self.tip.text.is_empty() {
            return;
        }
        let e = 12.5 / self.z;
        let s = TEXT.size((e * 10.0).round() as u16);
        let w = (p.wide(&self.tip.text, s) + e * 1.8).min(e * 24.0);
        self.tip.w = w;
        let a = r(self.tip_at(w), self.tip.y - e * 2.1 - self.walk_raise(), w, e * 2.1);
        p.alpha = k;
        p.cast(r(a.x + 4.0, a.y + 8.0, a.w - 8.0, a.h - 8.0), e * 0.9 - 4.0, 8.0, 0.67);
        p.fill(a, e * 0.9, 0x0b0b0ef5);
        p.border(a, e * 0.9, 1.0, 0xffffff1a);
        p.text(&self.tip.text, s, r(a.x + e * 0.9, a.y, w - e * 1.75, a.h), INK);
        p.alpha = 1.0;
    }

    pub(super) fn tip_at(&self, w: f32) -> f32 {
        (self.tip.x - w / 2.0).min(self.w - w - 4.0).max(4.0)
    }

    // ---------- карточки ----------

    /// Размер карточки, когда она раскрыта.
    pub(super) fn measure(&self, what: Pop) -> (f32, f32) {
        let e = self.em(1.0);
        match what {
            Pop::Menu => (17.7 * e, 0.92 * e + self.rows.iter().map(|l| if matches!(l.deed, Deed::Line) { 11.0 } else { 2.3 * e }).sum::<f32>()),
            Pop::Quick => (24.6 * e, self.quick_tall(false)),
            Pop::Tray => {
                let (cols, n) = self.cols();
                let rows = self.marks.len().div_ceil(n).max(1) as f32;
                ((cols as f32 * CELL + 1.54) * e, (1.84 + 1.95 + rows * CELL - 0.3 + 2.5) * e)
            }
            Pop::Cal => (22.0 * e, (25.715 + if self.feasts { 2.3 } else { 0.0 }) * e),
            Pop::Fan => self.fan_size(),
            Pop::Group => self.group_size(),
            Pop::Peek => {
                let (n, w) = (self.shots.len().max(1) as f32, self.shot());
                (1.2 * e + n * w + (n - 1.0) * 0.6 * e, (1.2 + 1.0 + 1.9) * e + 0.56 * w)
            }
        }
    }

    /// Ширина карточки со значками у часов зависит только от их числа: от названий она не должна шевелиться.
    fn cols(&self) -> (usize, usize) {
        let n = self.marks.len();
        let cols = ((n as f32 * 1.8).sqrt().ceil() as usize).clamp(5, 6);
        (cols, n.clamp(1, cols))
    }

    /// Ширина одной миниатюры.
    fn shot(&self) -> f32 {
        (208.0 / self.z).min((self.w - 60.0) / self.shots.len().max(1) as f32 - 24.0)
    }

    /// Высота списка целиком: 0 сети, 1 выходы звука.
    pub(super) fn list_tall(&self, n: usize) -> f32 {
        let rows = match (n, &self.q.nets) {
            (1, _) => self.q.outs.len() as f32 * 2.3,
            _ if self.q.denied => 3.2 + 2.0 * 2.3,
            (_, Some(l)) if !l.is_empty() => l.len() as f32 * 2.3,
            _ => 1.9,
        };
        self.em(rows + 0.65)
    }

    fn list_seen(&self, n: usize) -> f32 {
        self.list_tall(n).min(self.em(LIST))
    }

    /// `live`: как списки раскрыты прямо сейчас, иначе как будут.
    fn quick_tall(&self, live: bool) -> f32 {
        let q = &self.q;
        let fold = |n: usize| self.list_seen(n) * if live { q.fold_k[n].x.clamp(0.0, 1.0) } else { q.fold[n] as u8 as f32 };
        let rows = self.tiles().len() as f32;
        self.em(1.84 + 3.7 * rows + 0.62 * (rows - 1.0).max(0.0) + 0.77 + 2.9 + if q.level[1].is_some() { 2.9 } else { 0.0 } + 2.3) + fold(0) + fold(1)
    }

    /// Плитки по рядам: 0 Wi-Fi, 1 Bluetooth, 2 провод. Втроём в ряд не помещаются, тогда провод сверху.
    fn tiles(&self) -> Vec<Vec<usize>> {
        let mut row: Vec<usize> = (0..2).filter(|n| !self.q.known || self.q.radio[*n].is_some()).collect();
        if self.q.wire.is_some() {
            if row.len() == 2 {
                return vec![vec![2], row];
            }
            row.insert(0, 2);
        }
        if row.is_empty() { vec![] } else { vec![row] }
    }

    fn card(&mut self, p: &mut Paint, what: Pop, t: &Moment) {
        if what == Pop::Fan {
            return self.fan_card(p, self.leaf(what).on);
        }
        let e = self.em(1.0);
        let l = self.leaf(what);
        let (k, on, x, w, h) = (l.k.x.clamp(0.0, 1.0), l.on, l.x.x, l.w, l.h);
        let h = if what == Pop::Quick { self.quick_tall(true) } else { h };
        let a = r(x, self.tall - ABOVE - h, w, h);
        let round = e * match what {
            Pop::Menu => 1.23,
            Pop::Peek => 1.4,
            _ => 1.7,
        };
        let s = 0.94 + 0.06 * k;
        p.push((a.x + w / 2.0, a.bottom()), (s, s), (0.0, 12.0 * (1.0 - k)));
        p.alpha = (k * 1.5).min(1.0);
        p.rest = k == 1.0 && l.x.v == 0.0 && self.slide.x == 1.0;
        p.cast(r(a.x + 0.8 * e, a.y + 1.8 * e, a.w - 1.6 * e, a.h - 1.6 * e), round - 0.8 * e, 1.4 * e, 0.8);
        p.fill(a, round, self.card);
        p.border(a, round, 1.0, 0xffffff1c);
        if on {
            self.hits.push(Hit { a, id: Id::Leaf(what) });
        }
        match what {
            Pop::Menu => self.menu_card(p, a, on),
            Pop::Quick => self.quick_card(p, a, on),
            Pop::Tray => self.tray_card(p, a, on),
            Pop::Cal => self.cal_card(p, a, on, t),
            Pop::Fan => {}
            Pop::Group => self.group_card(p, a, on),
            Pop::Peek => self.peek_card(p, a, on),
        }
        (p.alpha, p.rest) = (1.0, true);
        p.pop();
    }

    /// Место для мыши; у карточки, которая закрывается, их нет.
    fn catch(&mut self, on: bool, a: R, id: Id) {
        if on && a.w > 0.0 && a.h > 0.0 {
            self.hits.push(Hit { a, id });
        }
    }

    fn menu_card(&mut self, p: &mut Paint, a: R, on: bool) {
        let e = self.em(1.0);
        let (mut y, s) = (a.y + 0.46 * e, self.font(1.0));
        for n in 0..self.rows.len() {
            if matches!(self.rows[n].deed, Deed::Line) {
                p.fill(r(a.x + 0.46 * e + 8.0, y + 5.0, a.w - 0.92 * e - 16.0, 1.0), 0.0, 0xffffff1a);
                y += 11.0;
                continue;
            }
            let b = r(a.x + 0.46 * e, y, a.w - 0.92 * e, 2.3 * e);
            let bad = matches!(self.rows[n].deed, Deed::Close | Deed::Quit);
            let k = self.glow(Id::Menu(n));
            p.fill(b, 0.77 * e, mix(if bad { WARN & !255 } else { FILL & !255 }, if bad { WARN } else { FILL }, k));
            p.text(&self.rows[n].text, s, r(b.x + 0.77 * e, b.y, b.w - 1.54 * e, b.h), INK);
            self.catch(on, b, Id::Menu(n));
            y += 2.3 * e;
        }
    }

    /// Кнопка внизу карточки; ответ: её ширина.
    fn foot(&mut self, p: &mut Paint, text: &str, right: f32, y: f32, id: Id, on: bool, mid: bool) {
        let (e, s) = (self.em(1.0), self.font(1.0));
        let w = p.wide(text, s) + 1.7 * e;
        let b = r(if mid { right - w / 2.0 } else { right - w }, y, w, 2.0 * e);
        let k = self.glow(id);
        p.fill(b, e, mix(FILL & !255, FILL, k));
        p.text(text, s.mid(), b, mix(DIM, INK, k));
        self.catch(on, b, id);
    }

    fn quick_card(&mut self, p: &mut Paint, a: R, on: bool) {
        let e = self.em(1.0);
        let (x, w, mut y) = (a.x + 0.92 * e, a.w - 1.84 * e, a.y + 0.92 * e);
        let rows = self.tiles();
        for (line, tiles) in rows.iter().enumerate() {
            y += if line > 0 { 0.62 * e } else { 0.0 };
            let each = (w - 0.62 * e * (tiles.len() - 1) as f32) / tiles.len() as f32;
            for (c, n) in tiles.iter().copied().enumerate() {
                let b = r(x + c as f32 * (each + 0.62 * e), y, each, 3.7 * e);
                let (icon, name, id) = [(WIFI, "Wi-Fi", Id::Tile(true)), (BLUETOOTH, "Bluetooth", Id::Tile(false)), (WIRE, t!("Проводная сеть", "Wired network"), Id::Wire)][n];
                let more = if n == 0 && self.q.radio[0] == Some(true) { 2.3 * e } else { 0.0 };
                let s = 1.0 - 0.03 * self.push(id);
                p.push(b.mid(), (s, s), (0.0, 0.0));
                p.fill(b, 1.15 * e, mix(FILL, self.fill, self.q.tile_k[n].x));
                p.icon(icon, r(b.x + 0.85 * e, b.y + 1.1 * e, 1.5 * e, 1.5 * e), INK, 1.8);
                let t = r(b.x + 3.05 * e, b.y + 0.65 * e, each - 3.35 * e - more, 1.3 * e);
                p.text(name, self.font(1.0).bold(), t, INK);
                // в узкой плитке от «Подключена, 1 Гбит/с» остаётся скорость: цвет и так говорит, что сеть есть
                let note = self.q.note[n].split(", ").last().filter(|_| tiles.len() > 1).unwrap_or(&self.q.note[n]);
                p.text(note, self.font(0.85), r(t.x, t.bottom(), t.w, 1.1 * e), INK & !255 | 0xa6);
                if more > 0.0 {
                    self.chevron(p, r(b.right() - more, b.y, more, b.h), 1.15 * e, 0);
                }
                p.pop();
                self.catch(on, r(b.x, b.y, b.w - more, b.h), id);
                self.catch(on, r(b.right() - more, b.y, more, b.h), Id::More(true));
            }
            y += 3.7 * e;
        }
        y += 0.77 * e;
        y += self.list(p, 0, x, y, w, on);
        self.line(p, true, r(x, y, w, 2.9 * e), on);
        y += 2.9 * e;
        y += self.list(p, 1, x, y, w, on);
        if self.q.level[1].is_some() {
            self.line(p, false, r(x, y, w, 2.9 * e), on);
            y += 2.9 * e;
        }
        self.foot(p, t!("Все параметры", "All settings"), x + w, y + 0.3 * e, Id::All, on, false);
    }

    /// Стрелка у списка: переворачивается, когда он раскрыт.
    fn chevron(&mut self, p: &mut Paint, a: R, side: f32, n: usize) {
        let was = p.alpha;
        p.alpha *= 0.7 + 0.3 * self.glow(Id::More(n == 0));
        let k = 1.0 - 2.0 * self.q.fold_k[n].x.clamp(0.0, 1.0);
        let (x, y) = a.mid();
        p.push((x, y), (1.0, k), (0.0, 0.0));
        p.icon(DOWN, r(x - side / 2.0, y - side / 2.0, side, side), INK, 1.8);
        p.pop();
        p.alpha = was;
    }

    /// Громкость или яркость.
    fn line(&mut self, p: &mut Paint, vol: bool, a: R, on: bool) {
        let e = self.em(1.0);
        let n = !vol as usize;
        let v = self.q.level[n].unwrap_or(0);
        let own = r(a.x, a.y + 0.7 * e, 1.5 * e, 1.5 * e);
        p.icon(if !vol { SUN } else { SOUND[if self.q.mute || v == 0 { 0 } else { 1 + (v > 45) as usize }] }, own, INK, 1.8);
        if vol {
            self.catch(on, r(a.x, a.y, 1.5 * e, a.h), Id::Mute);
        }
        let id = Id::Level(vol);
        let b = r(a.x + 2.2 * e, a.y + 0.45 * e, a.w - 7.0 * e, 2.0 * e);
        let hot = if self.q.held == Some(vol) { 1.0 } else { self.glow(id) };
        let h = (0.5 + 0.27 * hot) * e;
        let bar = r(b.x, b.y + e - h / 2.0, b.w, h);
        p.fill(bar, h / 2.0, FILL);
        p.fill(r(bar.x, bar.y, bar.w * (self.q.level_k[n].x / 100.0).clamp(0.0, 1.0), h), h / 2.0, INK);
        self.catch(on, b, id);
        p.text(&v.to_string(), self.font(1.0).right().num(), r(b.right() + 0.7 * e, a.y, 1.9 * e, a.h), INK);
        if vol {
            let b = r(a.right() - 1.5 * e, a.y + 0.45 * e, 1.5 * e, 2.0 * e);
            self.chevron(p, b, 1.15 * e, 1);
            self.catch(on, b, Id::More(false));
        }
    }

    /// Список под строкой; ответ: сколько места он занял сейчас.
    fn list(&mut self, p: &mut Paint, n: usize, x: f32, y: f32, w: f32, on: bool) -> f32 {
        let e = self.em(1.0);
        let k = self.q.fold_k[n].x.clamp(0.0, 1.0);
        let seen = r(x, y, w, self.list_seen(n) * k);
        if k < 0.004 {
            return 0.0;
        }
        let was = p.alpha;
        p.alpha *= k;
        p.clip(seen);
        let mut y = y + 0.15 * e - self.q.scroll[n].x;
        let on = on && self.q.fold[n];
        // текст, номер строки, выбрана ли; чем рисовать значок
        let mut rows: Vec<(String, usize, bool)> = Vec::new();
        let say = |p: &mut Paint, me: &View, t: &str, lines: u8, tall: f32| p.text(t, S { lines, ..me.font(1.0) }, r(x + 0.77 * e, y + 0.3 * e, w - 1.54 * e, tall), DIM);
        if n == 1 {
            rows.extend(self.q.outs.iter().enumerate().map(|(i, o)| (o.1.clone(), i, o.3)));
        } else if self.q.denied {
            say(p, self, t!("Windows показывает сети только с доступом к местоположению", "Windows shows networks only with access to location"), 2, 2.9 * e);
            y += 3.2 * e;
            rows.extend([(t!("Разрешить в Windows", "Allow in Windows").into(), 0, false), (t!("Открыть список Windows", "Open the Windows list").into(), 1, false)]);
        } else {
            match &self.q.nets {
                None => say(p, self, t!("Ищу сети…", "Looking for networks…"), 1, 1.3 * e),
                Some(l) if l.is_empty() => say(p, self, t!("Сетей рядом нет", "No networks nearby"), 1, 1.3 * e),
                Some(l) => rows.extend(l.iter().enumerate().map(|(i, s)| (if self.q.joining == Some(i) { f!("{}: подключаюсь…", "{}: connecting…", s.0) } else { s.0.clone() }, i, s.3))),
            }
        }
        for (text, i, chosen) in rows {
            let b = r(x, y, w, 2.3 * e);
            y += 2.3 * e;
            if !b.touches(&seen) {
                continue;
            }
            let id = if n == 1 { Id::Out(i) } else { Id::Net(i) };
            p.fill(b, 0.77 * e, mix(FILL & !255, FILL, self.glow(id)));
            let c = if chosen { self.blue } else { INK };
            let at = r(b.x + 0.77 * e, b.y + 0.535 * e, 1.23 * e, 1.23 * e);
            if n == 1 {
                p.icon(output(&self.q.outs[i].2), at, c, 1.8);
            } else if self.q.denied && i == 0 {
                p.icon(PLACE, at, c, 1.8);
            } else {
                let signal = self.q.nets.as_ref().and_then(|l| l.get(i)).filter(|_| !self.q.denied).map_or(100, |s| s.2);
                for (arc, from) in ARCS.into_iter().zip([0, 36, 66]) {
                    p.icon(arc, at, if signal >= from { c } else { c & !255 | 0x40 }, 1.8);
                }
            }
            p.text(&text, self.font(1.0), r(b.x + 2.62 * e, b.y, b.w - 3.39 * e, b.h), c);
            self.catch(on, cross(b, seen), id);
        }
        p.unclip();
        p.alpha = was;
        seen.h
    }

    fn tray_card(&mut self, p: &mut Paint, a: R, on: bool) {
        let e = self.em(1.0);
        let y = a.y + 0.92 * e;
        p.text(&self.cap.0, self.font(1.0).mid(), r(a.x + 1.32 * e, y, a.w - 2.64 * e, 1.5 * e), mix(DIM, INK, self.cap_k.x));
        let (_, n) = self.cols();
        let left = a.x + (a.w - (n as f32 * CELL - 0.3) * e) / 2.0;
        for i in 0..self.marks.len() {
            let id = Id::Tray(self.marks[i].id);
            let b = r(left + (i % n) as f32 * CELL * e, y + (1.95 + (i / n) as f32 * CELL) * e, 3.1 * e, 3.1 * e);
            let s = 1.0 - 0.1 * self.push(id);
            p.push(b.mid(), (s, s), (0.0, 0.0));
            p.fill(b, 0.9 * e, mix(FILL & !255, FILL, self.glow(id)));
            if let Some(m) = self.marks[i].icon.as_mut().and_then(|c| c.bitmap(p, false)) {
                p.crisp(&m, b);
            }
            p.pop();
            self.catch(on, b, id);
        }
        self.foot(p, t!("Панель Windows", "Windows taskbar"), a.x + a.w / 2.0, a.bottom() - 2.92 * e, Id::TrayWin, on, true);
    }

    fn cal_card(&mut self, p: &mut Paint, a: R, on: bool, t: &Moment) {
        let e = self.em(1.0);
        let (x, w, mut y) = (a.x + 0.92 * e, a.w - 1.84 * e, a.y + 0.92 * e);
        p.text(&t.full(), self.font(2.3).bold().num(), r(x + 0.5 * e, y, w * 0.6, 2.99 * e), INK);
        // «понедельник, 11 января» рядом с часами не помещается
        let (room, date) = (w - 1.8 * e - p.wide("00:00:00", self.font(2.3).bold().num()), t.long());
        let date = if p.wide(&date, self.font(1.0)) > room { t.middle() } else { date };
        p.text(&date, self.font(1.0).right(), r(x + w * 0.4, y + 1.05 * e, w * 0.6 - 0.5 * e, 1.3 * e), DIM);
        y += 3.59 * e;
        p.text(&t.title(self.month), self.font(1.0).bold(), r(x + 0.5 * e, y, w - 7.5 * e, 2.2 * e), INK);
        for (n, (by, shape)) in [(-1, "M14.5 6 8.5 12l6 6"), (0, "O 12 12 3.5"), (1, "m9.5 6 6 6-6 6")].into_iter().enumerate() {
            let b = r(x + w - (7.0 - n as f32 * 2.4) * e, y, 2.2 * e, 2.2 * e);
            let k = self.glow(Id::CalGo(by));
            p.fill(b, 1.1 * e, mix(FILL & !255, FILL, k));
            p.icon(shape, b.grow(-0.45 * e), mix(DIM, INK, k), 1.8);
            self.catch(on, b, Id::CalGo(by));
        }
        y += 2.2 * e;
        let one = w / 7.0;
        for (n, d) in [t!("пн", "Mon"), t!("вт", "Tue"), t!("ср", "Wed"), t!("чт", "Thu"), t!("пт", "Fri"), t!("сб", "Sat"), t!("вс", "Sun")].into_iter().enumerate() {
            p.text(d, self.font(0.85).mid(), r(x + n as f32 * one, y + 0.425 * e, one, 1.105 * e), DIM);
        }
        y += 1.785 * e;
        // новый месяц въезжает со своей стороны
        let k = self.month_k.x;
        p.push((0.0, 0.0), (1.0, 1.0), (k * 26.0, 0.0));
        let was = p.alpha;
        p.alpha *= (1.0 - k.abs()).clamp(0.0, 1.0);
        for (n, c) in t.grid(self.month).into_iter().enumerate() {
            let b = r(x + (n % 7) as f32 * one, y + (n / 7) as f32 * 2.3 * e, one, 2.3 * e);
            if c.today {
                let (cx, cy) = b.mid();
                p.fill(r(cx - 1.075 * e, cy - 1.075 * e, 2.15 * e, 2.15 * e), 1.075 * e, self.fill);
            }
            let day = Some(days::of(c.n)).filter(|_| self.feasts);
            let free = day.map_or(c.free, |d| d.free);
            let ink = if c.today { 0xffffffff } else if c.off { if free && day.is_some() { 0xff9d9760 } else { 0xffffff45 } } else if free { 0xff9d97ff } else { INK };
            if let Some(d) = day.filter(|d| d.odd) {
                let ((cx, cy), id) = (b.mid(), Id::CalDay(c.n));
                let k = self.glow(id);
                if k > 0.0 && !c.today {
                    p.fill(r(cx - 1.075 * e, cy - 1.075 * e, 2.15 * e, 2.15 * e), 1.075 * e, mix(FILL & !255, FILL, k));
                }
                // под праздником точка, у перенесённого выходного только цвет
                if d.name.is_some() {
                    p.fill(r(cx - 0.13 * e, cy + 0.66 * e, 0.26 * e, 0.26 * e), 0.13 * e, if c.today { 0xffffffff } else { mix(FEAST & !255, FEAST, if c.off { 0.45 } else { 1.0 }) });
                }
                self.catch(on, b, id);
            }
            p.text(&c.day.to_string(), self.font(1.0).mid().num(), b, ink);
        }
        p.alpha = was;
        p.pop();
        if self.feasts {
            let (all, y, k) = (w, y + 6.0 * 2.3 * e + 0.25 * e, self.feast_k.x.clamp(0.0, 1.0));
            p.fill(r(x + 0.5 * e, y + 0.8 * e, 0.4 * e, 0.4 * e), 0.2 * e, FEAST);
            // прежние слова уходят вверх, и только потом снизу приходят новые
            for ((name, when), seen, by) in [(&self.feast[1], 1.0 - k / 0.4, -0.5 * (k / 0.4).min(1.0)), (&self.feast[0], (k - 0.35) / 0.65, 0.5 * (1.0 - ((k - 0.35) / 0.65).clamp(0.0, 1.0)))] {
                if seen > 0.0 {
                    p.alpha = was * seen.min(1.0);
                    let w = p.wide(when, self.font(1.0));
                    p.text(name, self.font(1.0), r(x + 1.4 * e, y + by * e, all - w - 2.1 * e, 2.0 * e), INK);
                    p.text(when, self.font(1.0).right(), r(x + all - w - 1.0 * e, y + by * e, w + 0.5 * e, 2.0 * e), DIM);
                }
            }
            p.alpha = was;
        }
        self.foot(p, t!("Уведомления Windows", "Windows notifications"), x + w, a.bottom() - 2.92 * e, Id::CalNote, on, false);
    }

    /// Карточки миниатюр: где вся карточка и где в ней картинка.
    fn shot_at(&self, a: R, n: usize) -> (R, R) {
        let (e, w) = (self.em(1.0), self.shot());
        let b = r(a.x + 0.6 * e + n as f32 * (w + 0.6 * e), a.y + 0.6 * e, w, a.h - 1.2 * e);
        (b, r(b.x + 0.5 * e, b.y + 2.4 * e, w - e, w * 0.56))
    }

    fn peek_card(&mut self, p: &mut Paint, a: R, on: bool) {
        let e = self.em(1.0);
        let mine = self.peek.clone().unwrap_or_else(|| self.peek_was.clone());
        for n in 0..self.shots.len() {
            let (b, pane) = self.shot_at(a, n);
            let x = r(b.right() - 2.2 * e, b.y + 0.5 * e, 1.7 * e, 1.7 * e);
            let (over, own) = (self.glow(Id::Shot(n)), self.glow(Id::ShotX(n)));
            let k = over.max(own);
            p.fill(b, e, mix(FILL & !255, FILL, k));
            p.text(&self.shots[n].1, self.font(0.92), r(b.x + 0.9 * e, b.y + 0.4 * e, b.w - 3.7 * e, 1.7 * e), INK);
            if k > 0.01 {
                let was = p.alpha;
                p.alpha *= k * (0.8 + 0.2 * own);
                p.fill(x, 0.6 * e, mix(WARN & !255, WARN, own));
                p.icon(CROSS, x.grow(-0.35 * e), INK, 1.8);
                p.alpha = was;
            }
            p.fill(pane, 0.6 * e, 0xffffff0a);
            // окошко, сквозь которое видна живая картинка окна: она под нашим кадром
            let glass = self.panes.iter().find(|g| on && g.h as i64 == self.shots[n].0 && (g.at.x - pane.x).abs() + (g.at.w - pane.w).abs() < 0.5).map(|g| g.seen);
            let k = if glass.is_some() { self.pane_k } else { 0.0 };
            if let Some(g) = glass {
                p.replace(g, 0.6 * e, 0x19191cff, 1.0 - k);
            }
            if let Some(i) = self.icons.get_mut(&mine).filter(|_| k < 1.0).and_then(|c| c.bitmap(p, true)) {
                let (cx, cy) = pane.mid();
                p.image(&i, r(cx - 1.3 * e, cy - 1.3 * e, 2.6 * e, 2.6 * e), 0.0, 0.35 * (1.0 - k));
            }
            self.catch(on, b, Id::Shot(n));
            self.catch(on, x, Id::ShotX(n));
        }
    }

    /// Куда Windows положит живые картинки окон.
    pub(super) fn panes(&self) -> Vec<(isize, R)> {
        let l = self.leaf(Pop::Peek);
        let a = r(l.x.x, self.tall - ABOVE - l.h, l.w, l.h);
        self.shots.iter().enumerate().map(|(n, s)| (s.0 as isize, self.shot_at(a, n).1)).collect()
    }
}

impl Icon {
    pub(super) fn of(pics: Vec<Pic>) -> Self {
        super::Icon { pics, bmp: Vec::new(), was: None, seen: 1.0 }
    }

    /// Картинка на видеокарте; создаётся при первом показе. `big`: для увеличенного значка.
    pub(super) fn bitmap(&mut self, p: &Paint, big: bool) -> Option<ID2D1Bitmap1> {
        if self.bmp.is_empty() {
            self.bmp = self.pics.iter().filter_map(|i| p.bitmap(&i.0, i.1, i.2).ok()).collect();
        }
        if big { self.bmp.last() } else { self.bmp.first() }.cloned()
    }
}
