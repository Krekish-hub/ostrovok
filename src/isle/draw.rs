//! Как выглядит островок: капсула, часы, кольцо, полоски музыки, кружок рядом.
use super::*;
use crate::paint::{r, R, S, TEXT};

/// Часы в покое и при наведении.
pub const CLOCK: S = TEXT.size(140).bold().num().show();
pub const LARGE: S = TEXT.size(150).bold().num().show();
/// Маленькие числа в шапке.
const SUP: S = TEXT.size(110);

/// Крупные цифры стоят чуть теснее обычного.
fn tight(s: S) -> f32 {
    if s.size > 400 { s.size as f32 * -0.002 } else { 0.0 }
}

/// Ширина надписи из цифр. Складываем по буквам: так же они и стоят.
pub fn wide(p: &mut Paint, t: &str, s: S) -> f32 {
    t.chars().map(|c| p.exact(c.encode_utf8(&mut [0; 4]), s) + tight(s)).sum()
}

/// Капсула с тенью и тонкой тёмной каймой.
pub fn shell(p: &mut Paint, a: R, round: f32, bg: C) {
    if !p.plain {
        p.cast(r(a.x + 6.0, a.y + 12.0, a.w - 12.0, a.h - 12.0), (round - 6.0).max(1.0), 10.0, 0.6);
    }
    p.fill(a.grow(0.5), round + 0.5, 0x00000088);
    p.replace(a, round, bg, p.alpha);
}

/// Плавный переход выреза в край экрана: две вогнутые дужки по бокам.
pub(super) struct Ears {
    a: R,
    /// Край экрана.
    top: f32,
    s: f32,
}

impl Ears {
    /// Какая часть дужки у окружности приходится на рычаг кривой, считая от угла.
    const K: f32 = 0.4477;

    fn new(a: R, top: f32, s: f32) -> Option<Ears> {
        (s > 0.5).then_some(Ears { a, top, s })
    }

    /// Одна дужка в квадрате со стороной `s`: левая или правая.
    pub(super) fn unit(s: f32, right: bool) -> String {
        let (x, k) = (|v: f32| if right { s - v } else { v }, s * Ears::K);
        format!("M{} 0C{} 0 {} {k} {} {s}L{} 0Z", x(0.0), x(s - k), x(s), x(s), x(s))
    }

    fn body(&self) -> String {
        let (l, m, t, s, k) = (self.a.x, self.a.right(), self.top, self.s, self.s * Ears::K);
        let (up, low) = (t - 2.0, t + s);
        // внутрь островка заходим на точку, чтобы не просвечивал шов
        format!("M{} {up}L{} {t}C{} {t} {l} {} {l} {low}L{} {low}L{} {up}ZM{} {up}L{} {t}C{} {t} {m} {} {m} {low}L{} {low}L{} {up}Z", l - s, l - s, l - k, t + k, l + 1.0, l + 1.0, m + s, m + s, m + k, t + k, m - 1.0, m - 1.0)
    }

    /// Светлая кайма: одной линией по дужкам, бокам и низу, без верха.
    fn rim(&self, round: f32) -> String {
        let (l, m, low, t, s, k) = (self.a.x + 0.5, self.a.right() - 0.5, self.a.bottom() - 0.5, self.top + 0.5, self.s, self.s * Ears::K);
        let (r, q) = ((round - 0.5).max(0.0), (round - 0.5).max(0.0) * Ears::K);
        format!(
            "M{} {t}C{} {t} {l} {} {l} {}L{l} {}C{l} {} {} {low} {} {low}L{} {low}C{} {low} {m} {} {m} {}L{m} {}C{m} {} {} {t} {} {t}",
            l - s, l - k, t + k, t + s, low - r, low - q, l + q, l + r, m - r, m - q, low - q, low - r, t + s, t + k, m + k, m + s
        )
    }
}

/// На сколько поднять надпись, чтобы посередине оказались сами цифры, а не строка вместе с местом под «у» и «р».
/// Крупные часы на странице стоят по середине строки.
pub fn lift(s: S) -> f32 {
    if s.size > 400 { 0.0 } else { s.size as f32 * 0.0066 }
}

/// Цифры, которые сменились, уезжают вверх, новые приходят снизу.
/// `rise`: на сколько ниже своего места сейчас вся надпись.
/// Крупнее `LARGE` размывается на своём листе, поэтому зовут не внутри `clip`.
pub fn roll(p: &mut Paint, l: &Roll, s: S, now: f64, (x, y): (f32, f32), rise: f32, c: C) -> f32 {
    let (tall, mut at, mut one) = (s.size as f32 / 10.0 * 1.3, x, [0; 4]);
    let y = y - lift(s);
    let was = p.alpha;
    let far = tall * if l.back { -0.55 } else { 0.55 };
    for (new, old, since) in &l.cells {
        let t = new.encode_utf8(&mut one);
        let w = p.exact(t, s) + tight(s);
        let k = bend(OUT, ((now - since) / TURN) as f32);
        let put = |p: &mut Paint, t: &str, by: f32, seen: f32| {
            let a = r(at, y - tall / 2.0, w + 20.0, tall);
            p.alpha = was * seen;
            // размытие меньше половины точки на глаз не видно, а стоит дороже всего остального кадра
            let soft = Some(3.0 * (1.0 - seen)).filter(|s| *s > 0.5).unwrap_or(0.0);
            let slot = if s == CLOCK { 1 } else if s == LARGE { 2 } else { 5 };
            p.mist(slot, r(at - 4.0, a.y - 4.0, w + 8.0, tall + 8.0), soft, |p| p.drift(t, s, a, by + rise, c));
        };
        match old {
            Some(o) if k < 1.0 => {
                let mut two = [0; 4];
                if k < 0.95 {
                    put(p, o.encode_utf8(&mut two), -far * k, 1.0 - k);
                }
                put(p, t, far * (1.0 - k), k);
            }
            _ => put(p, t, 0.0, 1.0),
        }
        at += w;
    }
    p.alpha = was;
    at - x
}

/// Значки в шапке, в клетке 24 на 24.
const START: &str = "Q4 4 6.5 6.5 2Q13.5 4 6.5 6.5 2Q4 13.5 6.5 6.5 2Q13.5 13.5 6.5 6.5 2";
pub const BELL: &str = "M6 10a6 6 0 0 1 12 0c0 5 2 6 2 7H4c0-1 2-2 2-7M10 20.5h4";
const KNOBS: &str = "M4 7h9M19 7h1M4 17h1M11 17h9O16 7 2.6O8 17 2.6";




/// Кольцо 16 на 16 с серединой в точке.
pub fn ring(p: &Paint, at: (f32, f32), part: f32, c: C) {
    const K: f32 = 16.0 / 36.0;
    p.arc(at, 15.5 * K, 1.0, FILL, 5.0 * K);
    p.arc(at, 15.5 * K, part.clamp(0.0, 1.0), c, 5.0 * K);
}

impl Isle {
    /// None: кадр не получился, видеокарту пора искать заново.
    pub(super) fn frame(&mut self, busy: bool) -> Option<()> {
        let mut p = self.p.take()?;
        p.place = if self.scene == Open { self.tab.name() } else { "" };
        p.begin();
        self.paint(&mut p, busy);
        #[cfg(debug_assertions)]
        if let Some(c) = self.back {
            p.under(c);
        }
        p.end().ok()?;
        self.p = Some(p);
        Some(())
    }

    fn paint(&mut self, p: &mut Paint, busy: bool) {
        let (now, mid) = (self.now, self.stage.0 / 2.0);
        self.ui.fresh();
        self.ui.now = now;
        self.ui.still = self.still;
        let (w, h) = (self.w.x.max(8.0), self.tall.x.max(8.0));
        let (edge, up) = (self.edge.x(now), self.lift());
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, -up));
        self.beside(p, mid + w / 2.0);
        let k = self.press.x(now);
        let veil = self.veil.x(now);
        // спрятанный уходит за край экрана, а питомец без капсулы остаётся на месте
        let hid = if self.resting() == rest::Rest::None { -18.0 * (1.0 - veil) } else { 0.0 };
        p.push((mid, TOP), (k, k), (0.0, hid));
        let (a, round) = (r(mid - w / 2.0, TOP, w, h), self.round.x.min(h / 2.0) * self.look.round * (1.0 - 0.2 * edge));
        // у выреза верхние углы уходят за край экрана
        let (own, tall) = (a, (round + 4.0) * edge);
        let a = r(a.x, a.y - tall, a.w, a.h + tall);
        let ear = (6.0 + h * 0.07) * self.look.round * ((edge - 0.4) / 0.6).max(0.0);
        self.frosted(p, a, round, ear, k, up - hid, veil);
        // дужки у самого края экрана, а капсула может быть ещё за ним
        let ears = Ears::new(a, up - hid, ear);
        if veil > 0.004 {
            p.alpha = veil;
            shell(p, a, round, self.skin());
            if let Some(g) = ears.as_ref().and_then(|e| p.path(&e.body())) {
                p.cover(&g, self.skin());
            }
            p.alpha = 1.0;
        }
        let lit = self.lit.x(now);
        if lit > 0.0 && self.look.light & 255 > 0 && !p.plain {
            p.alpha = lit;
            p.light(a, round, (mid + self.mouse.0, TOP + self.mouse.1), (80.0, 80.0), self.look.light);
            p.alpha = 1.0;
        }
        let glow = self.glow.1.x(now);
        if glow > 0.0 {
            p.alpha = glow;
            p.light(a, round, (a.x + a.w * 0.12, a.y + a.h / 2.0), (a.w * 0.49, a.h * 0.84), self.glow.0);
            p.alpha = 1.0;
        }
        if busy {
            // пока всё движется, содержимое может выйти за край капсулы
            p.within(a, round, |p| self.inner(p, own));
        } else {
            self.inner(p, own);
        }
        if veil > 0.004 {
            let rim = ui::fade(self.rim(), veil);
            match ears.and_then(|e| p.path(&e.rim(round))) {
                Some(g) => p.stroke(&g, rim, 1.0),
                None => p.border(a, round, 1.0, rim),
            }
        }
        p.pop();
        self.beside_over(p, mid + w / 2.0);
        // обложка летит и снаружи капсулы: она быстрее, чем растёт островок, а из кружка начинает сбоку
        self.tune_over(p);
        self.shot_over(p);
        p.pop();
        // кнопки могли переехать из-под курсора или, наоборот, под него
        let over = if self.hover || self.grab.is_some() { self.ui.at(self.point(), false).map(|h| h.1) } else { None };
        if over != self.ui.over {
            self.ui.over = over;
            self.live = true;
        }
        self.live |= self.ui.busy() || self.ui.slow();
    }

    fn inner(&mut self, p: &mut Paint, a: R) {
        let (now, mid) = (self.now, self.stage.0 / 2.0);
        for s in SCENES {
            let v = &self.views[s as usize];
            let (seen, soft, size) = (v.seen.x(now), v.soft.x(now), v.size.x(now));
            if seen <= 0.004 {
                continue;
            }
            self.ui.deaf = s != self.scene;
            p.alpha = seen;
            p.push((mid, TOP), (size, size), (0.0, 0.0));
            let (slot, area) = if matches!(s, Open | Live | Shot) { (3, r(0.0, 0.0, self.stage.0, self.stage.1)) } else { (0, r(0.0, 0.0, self.stage.0, 110.0)) };
            let own = |w: f32, h: f32| r(mid - w / 2.0, TOP, w, h);
            p.mist(slot, area, soft, |p| match s {
                Idle => self.idling(p, a),
                Peek => self.peeking(p, a),
                Track => self.track_view(p, own(364.0, 56.0)),
                Open => self.opened(p),
                Drop => self.drop_view(p, own(340.0, 84.0)),
                Note => self.note_view(p, own(380.0, 74.0)),
                Vol => self.loud_pop(p, own(260.0, 40.0), false),
                Bright => self.loud_pop(p, own(260.0, 40.0), true),
                Power => self.power_view(p, own(270.0, 40.0)),
                Device => self.device_view(p, own(320.0, 64.0)),
                Update => self.update_view(p, own(392.0, 72.0)),
                Done => {
                    let (w, h, _) = self.timer_done_size();
                    self.done_view(p, own(w, h))
                },
                Live => self.live_view(p),
                Game => self.after_view(p, own(self.after_wide(), 82.0)),
                Shot => {
                    let (w, h, _) = self.shot_size();
                    self.shot_view(p, own(w, h))
                }
                Soon => self.rain_view(p, own(self.rain_wide(), 68.0)),
            });
            p.pop();
        }
        self.ui.deaf = false;
        p.alpha = 1.0;
        self.pet.draw(p, now, mid, TOP);
        self.yard_over(p);
    }

    /// Где в шапке кнопки и сколько места осталось питомцу.
    fn header(&self, p: &mut Paint) -> (Vec<(Tab, R)>, R) {
        let y = TOP + 12.0;
        let half = self.open_width() / 2.0 - 10.0;
        let (mut x, end) = (self.stage.0 / 2.0 - half, self.stage.0 / 2.0 + half);
        let mut all = vec![(Tab::Start, r(x, y, 30.0, 30.0))];
        x += 32.0;
        for t in [Tab::Home, Tab::Music, Tab::Timer, Tab::Shelf] {
            let name = t.name();
            if !self.has_tab(t) {
                continue;
            }
            let count = if t == Tab::Shelf { self.shelf_count() } else { 0 };
            let more = if count > 0 { 4.0 + p.wide(&count.to_string(), SUP) } else { 0.0 };
            let w = p.exact(name, TEXT) + 22.0 + more;
            all.push((t, r(x, y, w, 30.0)));
            x += w + 2.0;
        }
        // справа колокольчик и настройки, а убрали уведомления, только настройки
        let bell = self.has_tab(Tab::Notes);
        let right = if bell { 64.0 } else { 32.0 };
        let many = if bell { 3.0 } else { 2.0 };
        // питомцу тесно: место ему уступают кнопки со значками
        let less = if self.pet_on { ((24.0 - (end - right - x)) / many).clamp(0.0, 13.0) } else { 0.0 };
        let own = 30.0 - less;
        all[0].1.w = own;
        all[1..].iter_mut().for_each(|b| b.1.x -= less);
        let gap = r(x - less, y, (end - right - x + less * many).max(0.0), 30.0);
        if bell {
            all.push((Tab::Notes, r(end - own * 2.0 - 2.0, y, own, 30.0)));
        }
        all.push((Tab::Settings, r(end - own, y, own, 30.0)));
        (all, gap)
    }

    /// Запасное место питомца, в шапке.
    pub(super) fn nav_nest(&mut self) -> Option<(f32, f32, f32)> {
        let mut p = self.p.take()?;
        let mut gap = self.header(&mut p).1;
        if self.tab.inner() {
            // длинное название страницы под питомца не прячем
            let end = self.stage.0 / 2.0 - self.open_width() / 2.0 + 42.0 + p.exact(self.from.name(), TEXT) + 34.0 + 11.0 + p.exact(self.tab.name(), TEXT.bold()) + 5.0;
            gap = r(gap.x.max(end), gap.y, gap.right() - gap.x.max(end), gap.h);
        }
        self.p = Some(p);
        (gap.w >= 22.0).then_some((gap.mid().0 - self.stage.0 / 2.0, 27.0, 24.0))
    }

    /// Раскрытый островок: шапка и страница под ней.
    fn opened(&mut self, p: &mut Paint) {
        let lit = if self.tab.inner() { Tab::Settings } else { self.tab };
        // на странице из настроек вместо вкладок видно, где мы и куда ведёт «назад»
        let deep = self.ui.tw(Key(Part::Nav, "back", 0), 0, self.tab.inner() as u8 as f32, 0.26, EASE);
        // при знакомстве шапки нет: человек ещё не знает, что это за кнопки
        let meet = self.ui.tw(Key(Part::Nav, "meet", 0), 0, (self.tab == Tab::Meet) as u8 as f32, 0.26, EASE);
        let (whole, usual, off) = (p.alpha, p.alpha * (1.0 - meet), self.ui.deaf);
        self.ui.deaf |= self.tab == Tab::Meet;
        for (t, a) in if meet < 0.996 { self.header(p).0 } else { Vec::new() } {
            let key = Key(Part::Nav, "tab", t as usize);
            let word = matches!(t, Tab::Home | Tab::Music | Tab::Timer | Tab::Shelf);
            if t == Tab::Home && deep > 0.004 {
                p.alpha = usual * deep;
                self.path(p, r(a.x + 10.0 * (1.0 - deep), a.y, 0.0, a.h));
            }
            p.alpha = if word { usual * (1.0 - deep) } else { usual };
            if word && self.tab.inner() {
                if deep > 0.996 {
                    continue;
                }
            } else {
                self.ui.hit(a, key, Kind::Push);
            }
            let a = if word { r(a.x - 10.0 * deep, a.y, a.w, a.h) } else { a };
            let on = self.ui.tw(key, 0, (t == lit) as u8 as f32, 0.2, EASE);
            let over = self.ui.over == Some(key);
            let ink = self.ui.lit(key, 1, t == lit || over);
            let k = self.ui.sink(key, 0.94);
            let c = crate::paint::mix(DIM, INK, ink);
            p.push(a.mid(), (k, k), (0.0, 0.0));
            p.fill(a, 15.0, ui::fade(FILL, on));
            let icon = match t {
                Tab::Start => Some((START, 16.0)),
                Tab::Notes => Some((BELL, 17.0)),
                Tab::Settings => Some((KNOBS, 17.0)),
                _ => None,
            };
            let (x, y) = a.mid();
            if let Some((shape, side)) = icon {
                p.icon(shape, r(x - side / 2.0, y - side / 2.0, side, side), c, 1.8);
                let new = self.notes_new();
                if t == Tab::Notes && new > 0 {
                    p.text(&new.to_string(), SUP.right(), r(a.x, a.y - 1.0, 29.0, 11.0), AMBER);
                }
            } else {
                let name = t.name();
                p.text(name, TEXT, r(a.x + 11.0, a.y, a.w, a.h), c);
                if t == Tab::Shelf && self.shelf_count() > 0 {
                    let x = a.x + 15.0 + p.exact(name, TEXT);
                    p.text(&self.shelf_count().to_string(), SUP, r(x, a.y + 1.0, 30.0, a.h), self.look.shelf);
                }
            }
            p.pop();
        }
        (p.alpha, self.ui.deaf) = (whole, off);
        let (now, was, deaf) = (self.now, p.alpha, self.ui.deaf);
        for t in TABS {
            let v = &self.pages[t as usize];
            let (seen, soft, by) = (v.seen.x(now), v.soft.x(now), v.by.x(now));
            if seen <= 0.004 {
                continue;
            }
            self.ui.deaf = deaf || t != self.tab;
            p.alpha = was * seen;
            p.push((0.0, 0.0), (1.0, 1.0), (by, 0.0));
            let width = self.width_for(t) - 36.0;
            let a = r(self.stage.0 / 2.0 - width / 2.0, TOP + 50.0, width, self.tall.to - 50.0);
            p.mist(4, r(0.0, 0.0, self.stage.0, self.stage.1), soft, |p| match t {
                Tab::Start => self.start_page(p, a),
                Tab::Home => self.home_page(p, a),
                Tab::Music => self.music_page(p, a),
                Tab::Timer => self.timer_page(p, a),
                Tab::Stopwatch => self.stopwatch_page(p, a),
                Tab::Shelf => self.shelf_page(p, a),
                Tab::Notes => self.notes_page(p, a),
                Tab::Settings | Tab::Look | Tab::Wall | Tab::Dock | Tab::Alerts | Tab::Report | Tab::Sets => self.knobs_page(p, t, a),
                Tab::Pet => self.pet_page(p, a),
                Tab::Rings => self.rings_page(p, a),
                Tab::Sky => self.sky_page(p, a),
                Tab::Games => self.games_page(p, a),
                Tab::Mods => self.mods_page(p, a),
                Tab::Hours => self.hours_page(p, a),
                Tab::Focus => self.focus_page(p, a),
                Tab::Clip => self.clip_page(p, a),
                Tab::Jot => self.jot_page(p, a),
                Tab::Loud => self.mixer_page(p, a),
                Tab::Code => self.code_page(p, a),
                Tab::Words => self.words_page(p, a),
                Tab::Wid => self.wid_page(p, a),
                Tab::History => self.history_page(p, a),
                Tab::Meet => self.meet_page(p, a),
            });
            p.pop();
        }
        self.ui.deaf = deaf;
        p.alpha = was;
        if !deaf {
            self.tips(p);
        }
    }

    /// «‹ Настройки  Вид островка»: кнопка назад и название страницы. `a`: левый край и высота строки.
    fn path(&mut self, p: &mut Paint, a: R) {
        let (key, name) = (Key(Part::Nav, "back", 0), if self.tab == Tab::History { super::options::UPDATES.t() } else { self.from.name() });
        let b = r(a.x, a.y, p.exact(name, TEXT) + 34.0, a.h);
        if self.tab.inner() {
            self.ui.hit(b, key, Kind::Push);
        }
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.94));
        p.push(b.mid(), (k, k), (0.0, 0.0));
        p.fill(b, 15.0, crate::paint::mix(FILL, 0xffffff2e, hot));
        // стрелка под курсором чуть подаётся назад
        p.icon("M14.5 6l-6 6 6 6", r(b.x + 7.0 - 2.0 * hot, b.mid().1 - 8.0, 16.0, 16.0), INK, 2.0);
        p.text(name, TEXT, r(b.x + 23.0, b.y, b.w, b.h), INK);
        p.pop();
        let at = if self.tab.inner() { self.tab } else { self.last_inner() };
        p.text(at.name(), TEXT.bold(), r(b.right() + 11.0, b.y, 176.0, b.h), INK);
    }

    /// Страница из настроек, которая ещё исчезает.
    fn last_inner(&self) -> Tab {
        TABS.into_iter().filter(|t| t.inner()).max_by(|a, b| self.pages[*a as usize].since.total_cmp(&self.pages[*b as usize].since)).unwrap_or(Tab::Look)
    }

    /// Сколько секунд назад страница появилась вместе с раскрытием: от этого идут её движения внутри.
    pub(super) fn went(&self, t: Tab) -> f32 {
        let (v, g) = (&self.views[Open as usize], &self.pages[t as usize]);
        if v.on && g.on { (self.now - v.since.max(g.since)) as f32 } else { 9.0 }
    }

    fn idling(&mut self, p: &mut Paint, a: R) {
        match self.resting() {
            rest::Rest::Full => {}
            rest::Rest::Drop => return self.rest_drop(p, a),
            _ => return,
        }
        let (now, y) = (self.now, TOP + 17.0);
        let music = self.alive && self.timer.is_none();
        let mut x = a.x + 13.0;
        if music {
            self.art(p, r(x - 6.0, y - 11.0, 22.0, 22.0), 6.0);
            x += 24.0;
        }
        roll(p, &self.clock, CLOCK, now, (x, y), 0.0, INK);
        let right = a.right() - 13.0;
        if self.timer.is_some() {
            self.timing(p, CLOCK, (right, y), 0.0, 1.0);
        } else if music {
            let was = self.clip_aside(p);
            self.waves(p, (right - 19.5, y), 16.0, 2.5);
            p.alpha = was;
            let x = x + wide(p, "00:00", CLOCK) + 9.0 + if self.pet_in() { 29.0 } else { 0.0 };
            self.words_idle(p, r(x, TOP, right - 30.0 - x, 34.0));
        } else {
            self.idle_info(p, a, x, right, y);
            let was = self.clip_aside(p);
            ring(p, (right - 8.0, y), self.ring.0.x(now) / 100.0, self.ring.1);
            p.alpha = was;
        }
        self.clip_leaf(p, (right - if music { 10.0 } else { 8.0 }, y));
    }

    /// Only explicit wider clock widths get supplementary data. The measured free
    /// interval leaves the clock, pet, ring and clipboard animation untouched.
    fn idle_info(&self, p: &mut Paint, a: R, clock: f32, right: f32, y: f32) {
        if self.scene != Idle || self.rest_width_at() == 0 || (a.w - self.w.to).abs() > 0.5 {
            return;
        }
        let style = TEXT.size(120);
        let start = clock + wide(p, "00:00", CLOCK) + if self.pet_in() { 36.0 } else { 8.0 };
        let end = right - 22.0;
        let room = end - start;
        if room < 24.0 { return; }
        let weather = self.idle_weather().map(|n| (n, sky::deg(n.v)));
        let weather = weather.as_ref().map(|(n, t)| (*n, t, 22.0 + p.exact(t, style).ceil() + 2.0))
            .filter(|(_, _, width)| *width <= room);
        let date_width = p.exact(&self.date, style).ceil() + 2.0;
        let date = !self.date.is_empty() && date_width + weather.as_ref().map_or(0.0, |w| w.2 + 9.0) <= room;
        let total = weather.as_ref().map_or(0.0, |w| w.2) + if date { date_width + if weather.is_some() { 9.0 } else { 0.0 } } else { 0.0 };
        let mut x = start + (room - total) / 2.0;
        if date {
            p.text(&self.date, style, r(x, y - 10.0, date_width, 20.0), DIM);
            x += date_width + if weather.is_some() { 9.0 } else { 0.0 };
        }
        if let Some((n, t, width)) = weather {
            sky::glyph(p, n.code, n.day, (x + 8.0, y), 16.0, None);
            p.text(t, style, r(x + 22.0, y - 10.0, width - 22.0, 20.0), INK);
        }
    }

    /// Сколько осталось и кольцо, прижатые вправо. `part`: насколько кольцо уже нарисовалось. Возвращает ширину.
    fn timing(&mut self, p: &mut Paint, s: S, (right, y): (f32, f32), rise: f32, part: f32) -> f32 {
        let (w, c) = (wide(p, &self.left.text, s), self.timer_tone());
        roll(p, &self.left, s, self.now, (right - 23.0 - w, y), rise, c);
        let was = self.clip_aside(p);
        ring(p, (right - 8.0, y + rise), self.hand.x(self.now) / 100.0 * part, c);
        p.alpha = was;
        w + 23.0
    }

    fn peeking(&mut self, p: &mut Paint, a: R) {
        let (now, y, was) = (self.now, TOP + 20.0, p.alpha);
        let v = &self.views[Peek as usize];
        let went = if v.on { (now - v.since) as f32 } else { 9.0 };
        // части всплывают по очереди
        let rise = |p: &mut Paint, wait: f32| {
            let k = bend(OUT, (went - wait) / 0.5);
            p.alpha = was * k;
            10.0 * (1.0 - k)
        };
        let part = bend(OUT, (went - 0.12) / 0.9);
        let (left, right) = (a.x + 16.0, a.right() - 16.0);
        let by = rise(p, 0.04);
        let clock = roll(p, &self.clock, LARGE, now, (left, y), by, INK) + if self.pet_on && !self.out { 35.0 } else { 0.0 };
        let by = rise(p, 0.14);
        let tail = if self.timer.is_some() {
            self.timing(p, LARGE, (right, y), by, part)
        } else {
            let t = self.reading();
            let w = wide(p, &t, LARGE);
            p.drift(&t, LARGE, r(right - 23.0 - w, y - 10.0 - lift(LARGE), w + 20.0, 20.0), by, INK);
            ring(p, (right - 8.0, y + by), self.ring.0.x(now) / 100.0 * part, self.ring.1);
            // место всегда под «100%»: иначе от «9» к «10» дата рядом вздрагивала бы
            w.max(wide(p, "100%", LARGE)) + 23.0
        };
        let by = rise(p, 0.09);
        // место считаем по конечной ширине: пока островок ещё растёт, погода не поместилась бы, а потом столкнула бы дату
        let room = self.peek_wide() - 32.0 - clock - tail;
        let left = self.stage.0 / 2.0 - self.peek_wide() / 2.0 + 16.0;
        // в праздник рядом с числом его название, если помещается
        let feast = self.feast.and_then(|f| [format!("{}, {f}", self.time().short()), f.into()].into_iter().find(|t| p.exact(t, TEXT) < room - 12.0));
        let date = feast.as_ref().unwrap_or(&self.date);
        let w = p.exact(date, TEXT);
        // рядом с датой градусы, если им есть место: с таймером его нет
        let sky = self.sky_brief(p).filter(|s| self.timer.is_none() && w + 10.0 + s.1 < room - 12.0);
        let x = left + clock + (room - w - sky.as_ref().map_or(0.0, |s| s.1 + 10.0)) / 2.0;
        // сменилось само наполнение (погоду выключили, начался новый день): переезжает плавно
        let key = ui::Key(ui::Part::Home, "date", 0);
        if went < 0.1 {
            self.ui.put(key, 0, x);
        }
        let x = self.ui.tw(key, 0, x, 0.35, OUT);
        p.drift(date, TEXT, r(x, y - 10.0, w + 20.0, 20.0), by, if feast.is_some() { INK } else { DIM });
        if let Some((t, _)) = sky {
            self.sky_mark(p, (x + w + 10.0, y), by, &t);
        }
        p.alpha = was;
    }

    /// Ширина островка под курсором. С погодой чуть шире: ей хватает места и рядом с самой длинной датой.
    pub(super) fn peek_wide(&self) -> f32 {
        268.0 + if self.timer.is_some() { 20.0 } else if self.sky_on() { 14.0 } else { 0.0 } + if self.pet_on && !self.out { 32.0 } else { 0.0 }
    }

    /// Показание рядом с кольцом.
    pub(super) fn reading(&self) -> String {
        let id = self.main();
        let unit = if id == "temp" { "°" } else { "%" };
        self.vals.iter().find(|g| g.0 == id).map_or(String::new(), |g| format!("{}{unit}", g.1.v))
    }
}
