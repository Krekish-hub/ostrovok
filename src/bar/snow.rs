//! Новогоднее убранство: шапка снега и гирлянда на панели, а под курсором ещё и снегопад.
//! В покое кадр нужен только на то время, пока лампочки меняются, и только если за компьютером кто-то есть.
use super::*;
use crate::paint::mix;

/// Лампочки меняются раз в столько секунд, и вот столько длится перемена.
const TURN: f32 = 2.4;
const FADE: f32 = 0.5;
const BULBS: [C; 4] = [0xff6b5eff, 0xffd166ff, 0x5ee08aff, 0x7cb8ffff];

#[derive(Default)]
pub(super) struct Snow {
    pub on: bool,
    flakes: Vec<Flake>,
    seed: u32,
    owed: f32,
    /// Где снег стряхнули: номер сугроба и сколько с него ушло, 0…1. Со временем наметает снова.
    bare: HashMap<i32, f32>,
    /// Снежинки ещё летят. Сами по себе они движутся медленно, и частых кадров им не нужно.
    pub flows: bool,
    /// Когда смотрели в прошлый раз и где тогда был курсор.
    seen: Option<Instant>,
    was: Option<(f32, f32)>,
}

struct Flake {
    x: f32,
    y: f32,
    /// Скорость поверх обычного падения: от курсора и толчков.
    push: (f32, f32),
    fall: f32,
    size: f32,
    sway: f32,
    age: f32,
    /// Комок с панели: падает быстро и мимо неё.
    lump: bool,
}

/// Ширина одного сугроба и за сколько секунд голое место заносит.
const STEP: f32 = 19.0;
const HEAL: f32 = 22.0;

/// С 15 декабря по 14 января.
pub(super) fn season(t: &Moment) -> bool {
    t.month == 12 && t.day >= 15 || t.month == 1 && t.day <= 14
}

pub(super) fn rnd(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    (*seed >> 8) as f32 / 16777216.0
}

/// Одно и то же число для одного и того же места.
fn chance(n: i32) -> f32 {
    let v = (n as u32).wrapping_mul(2654435761) ^ 0x9e37;
    ((v ^ v >> 15).wrapping_mul(2246822519) >> 16) as f32 / 65535.0
}

impl View {
    pub(super) fn festive(&self) -> bool {
        self.snow.on && season(&self.time())
    }

    /// Стряхнуть снег возле `x`: `k` какую часть, `wide` насколько далеко, `by` куда летят комки.
    pub(super) fn shake(&mut self, x: f32, wide: f32, k: f32, by: (f32, f32)) {
        if self.calm || !self.up || !self.festive() {
            return;
        }
        let (mid, top) = (self.w / 2.0, self.tall - 71.0);
        let (from, to) = (self.left + 4.0, self.left + self.width - 4.0);
        let s = &mut self.snow;
        let near = |v: f32| ((v - mid) / STEP).round() as i32;
        for i in near(x - wide)..=near(x + wide) {
            let at = mid + i as f32 * STEP;
            let off = s.bare.entry(i).or_default();
            let part = (k * (1.0 - (at - x).abs() / (wide + STEP))).min(1.0 - *off);
            if part < 0.06 || at < from || at > to {
                continue;
            }
            *off += part;
            for _ in 0..(1.0 + part * 5.0) as u32 {
                if s.flakes.len() < 160 {
                    let (a, b, c) = (rnd(&mut s.seed), rnd(&mut s.seed), rnd(&mut s.seed));
                    let push = (by.0 + (a - 0.5) * 70.0, by.1 - 30.0 - 60.0 * b);
                    s.flakes.push(Flake { x: at + (a - 0.5) * STEP, y: top - 5.0 * c, push, fall: 40.0, size: 1.2 + 2.0 * c, sway: 0.0, age: 0.4, lump: true });
                }
            }
        }
        self.live = true;
    }

    /// Прошёл питомец: снег под ним примят, но комки не летят.
    pub(super) fn tread(&mut self, x: f32) {
        if !self.festive() {
            return;
        }
        let off = self.snow.bare.entry(((x - self.w / 2.0) / STEP).round() as i32).or_default();
        *off = (*off + 0.35).min(0.75).max(*off);
    }

    /// Снегопад: пока курсор на панели. Уже летящие снежинки долетают. Курсор сметает шапку и разгоняет снежинки.
    pub(super) fn flakes(&mut self) {
        let now = Instant::now();
        let past = self.snow.seen.replace(now).map_or(0.0, |t| (now - t).as_secs_f32());
        let dt = past.min(0.05);
        self.snow.bare.retain(|_, b| {
            *b -= past / HEAL;
            *b > 0.0
        });
        let here = Some(self.at).filter(|a| a.0 >= 0.0 && self.over && self.up && self.drag.as_ref().is_none_or(|d| !d.moved));
        let was = std::mem::replace(&mut self.snow.was, here);
        let speed = match (was, here) {
            (Some(a), Some(b)) if dt > 0.0 => ((b.0 - a.0) / dt, (b.1 - a.1) / dt),
            _ => (0.0, 0.0),
        };
        let top = self.tall - 71.0;
        if let (Some(a), Some(b)) = (was, here) {
            let far = (b.0 - a.0).hypot(b.1 - a.1);
            // курсор провели по самому снегу. Быстрое движение приходит редкими точками, поэтому смотрим весь путь
            if far > 0.5 && self.open().is_none() {
                let toss = |v: f32, most: f32| (v * 0.22).clamp(-most, most);
                let n = (far / 12.0).ceil().min(60.0);
                for i in 1..=n as u32 {
                    let k = i as f32 / n;
                    if (a.1 + (b.1 - a.1) * k - top).abs() < 11.0 {
                        self.shake(a.0 + (b.0 - a.0) * k, 8.0, 0.75, (toss(speed.0, 190.0), toss(speed.1, 120.0)));
                    }
                }
            }
        }
        let more = self.over && self.up && !self.calm && self.open().is_none() && self.festive();
        let (left, wide, floor, end, mid) = (self.left, self.width, top, self.tall + 4.0, self.w / 2.0);
        let s = &mut self.snow;
        let Snow { seed, bare, .. } = s;
        let mut rnd = || rnd(seed);
        if more {
            s.owed += dt * 24.0;
            while s.owed >= 1.0 && s.flakes.len() < 48 {
                s.owed -= 1.0;
                s.flakes.push(Flake { x: left + rnd() * wide, y: floor - 70.0 - rnd() * 30.0, push: (0.0, 0.0), fall: 26.0 + rnd() * 26.0, size: 0.9 + rnd() * 1.4, sway: rnd() * 6.28, age: 0.0, lump: false });
            }
            s.owed = s.owed.min(1.0);
        }
        s.flakes.retain_mut(|f| {
            f.age += dt;
            if let Some(c) = here {
                // чем ближе и быстрее курсор, тем сильнее он уносит снежинку за собой и в сторону
                let (dx, dy) = (f.x - c.0, f.y - c.1);
                let d = dx.hypot(dy).max(1.0);
                if d < 52.0 {
                    let k = (1.0 - d / 52.0) * dt;
                    f.push.0 += (dx / d * 620.0 + speed.0.clamp(-900.0, 900.0) * 3.0) * k;
                    f.push.1 += (dy / d * 420.0 + speed.1.clamp(-900.0, 900.0) * 2.0) * k;
                }
            }
            if f.lump {
                f.push.1 += 520.0 * dt;
                f.push.0 *= (-dt * 1.2).exp();
            } else {
                let slow = (-dt * 3.2).exp();
                f.push = (f.push.0 * slow, f.push.1 * slow);
                f.x += (f.age * 1.7 + f.sway).sin() * 9.0 * dt;
            }
            f.x += f.push.0 * dt;
            f.y += (f.fall + f.push.1) * dt;
            if f.lump {
                return f.y < end;
            }
            // долетевшая снежинка ложится на голое место
            if let Some(b) = Some(f.y >= floor).filter(|d| *d).and_then(|_| bare.get_mut(&(((f.x - mid) / STEP).round() as i32))) {
                *b -= 0.16;
            }
            f.y < floor && f.y > floor - 260.0
        });
        s.flows = more || !s.flakes.is_empty();
        self.live |= s.flakes.iter().any(|f| f.lump || f.push.0.abs() + f.push.1.abs() > 25.0);
    }

    /// Когда лампочкам снова меняться. None: украшений нет или за компьютером никого.
    pub(super) fn blink(&self) -> Option<Duration> {
        if self.calm || !self.up || !self.festive() || window::idle() > 60_000 {
            return None;
        }
        let t = (Instant::now() - self.zero).as_secs_f32() % TURN;
        Some(Duration::from_millis(if t < FADE { 33 } else { ((TURN - t) * 1000.0) as u64 + 2 }))
    }

    /// Под значками: гирлянда и снег на верхнем краю панели `a`.
    pub(super) fn dress(&mut self, p: &mut Paint, a: R) {
        if !self.festive() {
            return;
        }
        // всё отсчитываем от середины: панель становится шире, а узор стоит на месте
        let mid = p.snap(self.w / 2.0);
        let half = a.w / 2.0;
        let (from, to) = (a.x + 16.0, a.right() - 16.0);
        let time = (Instant::now() - self.zero).as_secs_f32();
        let (step, part) = ((time / TURN) as i32, if self.calm { 1.0 } else { ((time % TURN) / FADE).min(1.0) });
        const SPAN: f32 = 62.0;
        let sag = |x: f32| {
            let u = ((x - mid) / SPAN).rem_euclid(1.0);
            a.y + 2.5 + 30.0 * u * (1.0 - u)
        };
        // провод и снег рисует процессор, поэтому каждый кадр заново их не рисуем
        let x = p.snap(a.x - 2.0);
        let all = r(x, p.snap(a.y - 14.0), a.right() + 3.0 - x, 40.0);
        let spot = [a.x, a.w, a.y, mid, p.scale * 100.0].iter().fold(7u64, |k, v| (k ^ (v * 8.0).round() as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23));
        p.still(0, spot, all, |p| {
            let n = (half / 6.0) as i32;
            for i in -n..n {
                let (x1, x2) = (mid + i as f32 * 6.0, mid + (i + 1) as f32 * 6.0);
                if x1 >= from - 8.0 && x2 <= to + 8.0 {
                    p.line((x1, sag(x1)), (x2, sag(x2)), 0x2f5d46ff, 1.1);
                }
            }
        });
        let n = (half / 15.5) as i32;
        for i in -n..=n {
            let x = mid + (i as f32 + 0.5) * 15.5;
            if x < from || x > to {
                continue;
            }
            let c = BULBS[i.rem_euclid(4) as usize];
            let lit = |s: i32| if (i + s).rem_euclid(3) == 0 { 0.28 } else { 1.0 };
            let k = lit(step - 1) + (lit(step) - lit(step - 1)) * part;
            // рядом с курсором лампочки разгораются
            let near = if self.over { (1.0 - (x - self.at.0).abs() / 85.0).max(0.0) * self.wake } else { 0.0 };
            let k = k + (1.0 - k) * near;
            let (y, g) = (sag(x) + 2.2, 5.0 + 3.0 * near);
            p.fill(r(x - g, y - g, g * 2.0, g * 2.0), g, c & !255 | (52.0 * k + 46.0 * near) as u32);
            p.fill(r(x - 1.9, y - 1.6, 3.8, 5.0), 1.9, mix(0x2a2a30ff, c, 0.25 + 0.75 * k));
        }
        let bare = self.snow.bare.iter().fold(spot, |k, (i, b)| k.wrapping_add((*i as i64 as u64 ^ ((b * 24.0) as u64 + 1) << 32).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        p.still(1, bare, all, |p| self.cap(p, a, mid));
    }

    /// Снег: голубая тень снизу, потом белые сугробы разной ширины, кое-где свисают шапки.
    fn cap(&self, p: &Paint, a: R, mid: f32) {
        let n = (a.w / 2.0 / STEP) as i32;
        let full = |i: i32| 1.0 - self.snow.bare.get(&i).map_or(0.0, |b| b.clamp(0.0, 1.0));
        for (c, by) in [(0x8fb4dcff, 1.5), (0xf6faffff, 0.0)] {
            // нетронутый снег одной полосой, стряхнутый кусками
            if self.snow.bare.is_empty() {
                p.fill(r(a.x + 14.0, a.y - 2.4 + by, a.w - 28.0, 4.4), 2.2, c);
            }
            for i in -n..=n {
                let (k, m, full) = (chance(i), chance(i + 500), full(i));
                if full < 0.05 {
                    continue;
                }
                let x = mid + i as f32 * STEP + (m - 0.5) * 9.0;
                if !self.snow.bare.is_empty() {
                    let (l, e) = ((mid + (i as f32 - 0.62) * STEP).max(a.x + 14.0), (mid + (i as f32 + 0.62) * STEP).min(a.right() - 14.0));
                    if e > l {
                        p.fill(r(l, a.y - 0.2 - 2.2 * full + by, e - l, 4.4 * full), 2.2 * full, c);
                    }
                }
                // у краёв снега меньше: там панель закругляется
                let edge = ((x - a.x - 10.0).min(a.right() - 10.0 - x) / 70.0).clamp(0.0, 1.0);
                let (w, h) = ((26.0 + 26.0 * m) * (0.55 + 0.45 * full), (5.0 + (3.0 + 6.0 * k) * edge) * full);
                let (l, e) = ((x - w / 2.0).max(a.x + 11.0), (x + w / 2.0).min(a.right() - 11.0));
                if e - l > 10.0 {
                    p.oval(r(l, a.y + 1.4 - h * 0.66 + by, e - l, h), c);
                }
                if k > 0.55 && edge > 0.4 && full > 0.8 {
                    let (w, h) = (6.0 + 7.0 * m, 5.0 + 5.0 * k);
                    p.fill(r(x + 7.0 - w / 2.0, a.y - 1.0 + by * 0.7, w, h), w / 2.0, c);
                }
            }
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn snow_report(&self) -> Value {
        let s = &self.snow;
        json!({"flows": s.flows, "flakes": s.flakes.iter().filter(|f| !f.lump).count(), "lumps": s.flakes.iter().filter(|f| f.lump).count(), "bare": s.bare.values().filter(|b| **b > 0.3).count(), "at": s.bare.iter().filter(|b| *b.1 > 0.3).map(|b| self.w / 2.0 + *b.0 as f32 * STEP).collect::<Vec<_>>()})
    }

    /// Поверх значков.
    pub(super) fn snowfall(&self, p: &mut Paint) {
        for f in &self.snow.flakes {
            let k = (f.age * 3.0).min(1.0);
            p.fill(r(f.x - f.size, f.y - f.size, f.size * 2.0, f.size * 2.0), f.size, 0xffffff00 | (225.0 * k) as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let on = |month, day| season(&Moment { month, day, ..Default::default() });
        assert!(on(12, 15) && on(12, 31) && on(1, 1) && on(1, 14));
        assert!(!on(12, 14) && !on(1, 15) && !on(7, 1));
    }
}
