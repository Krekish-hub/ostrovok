//! Как выглядит островок: капсула, часы, кольцо, полоски музыки, кружок рядом.
use super::*;
use crate::paint::{r, R, S, TEXT};

/// Часы в покое и при наведении.
pub const CLOCK: S = TEXT.size(140).bold().num().show();
pub const LARGE: S = TEXT.size(150).bold().num().show();

/// Ширина надписи из цифр. Складываем по буквам: так же они и стоят.
pub fn wide(p: &mut Paint, t: &str, s: S) -> f32 {
    t.chars().map(|c| p.exact(c.encode_utf8(&mut [0; 4]), s)).sum()
}

/// Капсула с тенью и тонкой тёмной каймой.
fn shell(p: &mut Paint, a: R, round: f32, bg: C) {
    p.cast(r(a.x + 6.0, a.y + 12.0, a.w - 12.0, a.h - 12.0), (round - 6.0).max(1.0), 10.0, 0.6);
    p.fill(a.grow(0.5), round + 0.5, 0x00000088);
    p.replace(a, round, bg, p.alpha);
}

/// На сколько поднять надпись, чтобы посередине оказались сами цифры, а не строка вместе с местом под «у» и «р».
fn lift(s: S) -> f32 {
    s.size as f32 * 0.0066
}

/// Цифры, которые сменились, уезжают вверх, новые приходят снизу.
/// `rise`: на сколько ниже своего места сейчас вся надпись.
fn roll(p: &mut Paint, l: &Roll, s: S, now: f64, (x, y): (f32, f32), rise: f32, c: C) -> f32 {
    let (tall, mut at, mut one) = (s.size as f32 / 10.0 * 1.3, x, [0; 4]);
    let y = y - lift(s);
    let was = p.alpha;
    for (new, old, since) in &l.cells {
        let t = new.encode_utf8(&mut one);
        let w = p.exact(t, s);
        let k = bend(OUT, ((now - since) / TURN) as f32);
        let put = |p: &mut Paint, t: &str, by: f32, seen: f32| {
            let a = r(at, y - tall / 2.0, w + 20.0, tall);
            p.alpha = was * seen;
            // размытие меньше половины точки на глаз не видно, а стоит дороже всего остального кадра
            let soft = Some(3.0 * (1.0 - seen)).filter(|s| *s > 0.5).unwrap_or(0.0);
            p.mist(1 + (s == LARGE) as usize, r(at - 4.0, a.y - 4.0, w + 8.0, tall + 8.0), soft, |p| p.drift(t, s, a, by + rise, c));
        };
        match old {
            Some(o) if k < 1.0 => {
                let mut two = [0; 4];
                if k < 0.95 {
                    put(p, o.encode_utf8(&mut two), -0.55 * tall * k, 1.0 - k);
                }
                put(p, t, 0.55 * tall * (1.0 - k), k);
            }
            _ => put(p, t, 0.0, 1.0),
        }
        at += w;
    }
    p.alpha = was;
    at - x
}

/// Кольцо 16 на 16 с серединой в точке.
fn ring(p: &Paint, at: (f32, f32), part: f32, c: C) {
    const K: f32 = 16.0 / 36.0;
    p.arc(at, 15.5 * K, 1.0, FILL, 5.0 * K);
    p.arc(at, 15.5 * K, part.clamp(0.0, 1.0), c, 5.0 * K);
}

impl Isle {
    /// None: кадр не получился, видеокарту пора искать заново.
    pub(super) fn frame(&mut self, busy: bool) -> Option<()> {
        let mut p = self.p.take()?;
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
        let (now, mid) = (self.now, STAGE.0 / 2.0);
        let (w, h) = (self.w.x.max(8.0), self.tall.x.max(8.0));
        self.beside(p, mid + w / 2.0);
        let k = self.press.x(now);
        p.push((mid, TOP), (k, k), (0.0, 0.0));
        let (a, round) = (r(mid - w / 2.0, TOP, w, h), self.round.x.min(h / 2.0) * self.look.round);
        shell(p, a, round, self.look.bg);
        let lit = self.lit.x(now);
        if lit > 0.0 && self.look.light & 255 > 0 {
            p.alpha = lit;
            p.light(a, round, (mid + self.mouse.0, TOP + self.mouse.1), 80.0, self.look.light);
            p.alpha = 1.0;
        }
        if busy {
            // пока всё движется, содержимое может выйти за край капсулы
            p.within(a, round, |p| self.inner(p, a));
        } else {
            self.inner(p, a);
        }
        p.border(a, round, 1.0, 0xffffff17);
        p.pop();
    }

    /// Кружок рядом с островком: музыка, пока место занял таймер.
    fn beside(&mut self, p: &mut Paint, right: f32) {
        let out = self.sat.x / 100.0;
        if out <= 0.02 {
            return;
        }
        let a = r(right - 38.0 + 46.0 * out, TOP, 34.0, 34.0);
        let k = 0.45 + 0.55 * out;
        p.alpha = (out * 2.5).min(1.0);
        p.push(a.mid(), (k, k), (0.0, 0.0));
        shell(p, a, 17.0, self.look.bg);
        p.border(a, 17.0, 1.0, 0xffffff17);
        self.art(p, a.grow(-5.0), 12.0);
        p.pop();
        p.alpha = 1.0;
    }

    fn art(&mut self, p: &mut Paint, a: R, round: f32) {
        p.fill(a, round, 0x2c2c30ff);
        match self.cover.as_mut().and_then(|c| c.at(p, a.w)) {
            Some(b) => p.image(&b, a, round, 1.0),
            None => p.text("♪", TEXT.size(132).mid(), a, DIM),
        }
    }

    fn inner(&mut self, p: &mut Paint, a: R) {
        let (now, mid) = (self.now, STAGE.0 / 2.0);
        for peek in [false, true] {
            let v = if peek { &self.peek } else { &self.idle };
            let (seen, soft, size) = (v.seen.x(now), v.soft.x(now), v.size.x(now));
            if seen <= 0.004 {
                continue;
            }
            p.alpha = seen;
            p.push((mid, TOP), (size, size), (0.0, 0.0));
            p.mist(0, r(0.0, 0.0, STAGE.0, 72.0), soft, |p| if peek { self.peeking(p, a) } else { self.idling(p, a) });
            p.pop();
        }
        p.alpha = 1.0;
        self.pet.draw(p, now, mid, TOP);
    }

    fn idling(&mut self, p: &mut Paint, a: R) {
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
            let c = self.cover.as_ref().map_or(INK, |c| c.tone);
            for (n, k) in self.bars.into_iter().enumerate() {
                p.fill(r(right - 19.5 + n as f32 * 5.5, y - 8.0 * k, 3.0, 16.0 * k), 1.5, c);
            }
        } else {
            ring(p, (right - 8.0, y), self.ring.0.x(now) / 100.0, self.ring.1);
        }
    }

    /// Сколько осталось и кольцо, прижатые вправо. `part`: насколько кольцо уже нарисовалось. Возвращает ширину.
    fn timing(&mut self, p: &mut Paint, s: S, (right, y): (f32, f32), rise: f32, part: f32) -> f32 {
        let w = wide(p, &self.left.text, s);
        roll(p, &self.left, s, self.now, (right - 23.0 - w, y), rise, AMBER);
        ring(p, (right - 8.0, y + rise), self.hand.x(self.now) / 100.0 * part, AMBER);
        w + 23.0
    }

    fn peeking(&mut self, p: &mut Paint, a: R) {
        let (now, y, was) = (self.now, TOP + 20.0, p.alpha);
        let went = if self.peek.on { (now - self.peek.since) as f32 } else { 9.0 };
        // части всплывают по очереди
        let rise = |p: &mut Paint, wait: f32| {
            let k = bend(OUT, (went - wait) / 0.5);
            p.alpha = was * k;
            10.0 * (1.0 - k)
        };
        let part = bend(OUT, (went - 0.12) / 0.9);
        let (left, right) = (a.x + 16.0, a.right() - 16.0);
        let by = rise(p, 0.04);
        let clock = roll(p, &self.clock, LARGE, now, (left, y), by, INK) + if self.pet_on { 35.0 } else { 0.0 };
        let by = rise(p, 0.14);
        let tail = if self.timer.is_some() {
            self.timing(p, LARGE, (right, y), by, part)
        } else {
            let t = self.reading();
            let w = wide(p, &t, LARGE);
            p.drift(&t, LARGE, r(right - 23.0 - w, y - 10.0 - lift(LARGE), w + 20.0, 20.0), by, INK);
            ring(p, (right - 8.0, y + by), self.ring.0.x(now) / 100.0 * part, self.ring.1);
            w + 23.0
        };
        let by = rise(p, 0.09);
        let w = p.exact(&self.date, TEXT);
        let x = left + clock + (right - left - clock - w - tail) / 2.0;
        p.drift(&self.date, TEXT, r(x, y - 10.0, w + 20.0, 20.0), by, DIM);
        p.alpha = was;
    }

    /// Показание рядом с кольцом.
    pub(super) fn reading(&self) -> String {
        let id = self.main();
        let unit = if id == "temp" { "°" } else { "%" };
        self.vals.iter().find(|g| g.0 == id).map_or(String::new(), |g| format!("{}{unit}", g.1.v))
    }
}
