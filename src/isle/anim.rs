//! Движения островка: пружина размера, переходы по кривой и сценки питомца из нескольких кадров.
//! Время везде в секундах от открытия окна.

/// Кривая перехода, как cubic-bezier в CSS.
pub type Bez = [f32; 4];
pub const OUT: Bez = [0.22, 1.0, 0.36, 1.0];
pub const EASE: Bez = [0.25, 0.1, 0.25, 1.0];
pub const EASE_IN: Bez = [0.42, 0.0, 1.0, 1.0];
pub const EASE_OUT: Bez = [0.0, 0.0, 0.58, 1.0];
pub const EASE_BOTH: Bez = [0.42, 0.0, 0.58, 1.0];
pub const LINE: Bez = [0.0, 0.0, 1.0, 1.0];

pub fn bend(b: Bez, t: f32) -> f32 {
    if t <= 0.0 || t >= 1.0 || b == LINE {
        return t.clamp(0.0, 1.0);
    }
    let f = |p: f32, q: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * p + 3.0 * v * u * u * q + u * u * u
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if f(b[0], b[2], mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f(b[1], b[3], (lo + hi) / 2.0)
}

/// Переход от одного числа к другому.
#[derive(Clone, Copy, Debug)]
pub struct Tw {
    a: f32,
    pub b: f32,
    at: f64,
    long: f32,
    how: Bez,
}

impl Tw {
    pub const fn at(v: f32) -> Tw {
        Tw { a: v, b: v, at: 0.0, long: 0.0, how: LINE }
    }
    pub fn x(&self, now: f64) -> f32 {
        if now >= self.at + self.long as f64 {
            return self.b;
        }
        self.a + (self.b - self.a) * bend(self.how, ((now - self.at) / self.long as f64) as f32)
    }
    /// К `b` за `long` секунд, начав через `wait`. Идёт туда же: не перебивает.
    pub fn go(&mut self, now: f64, b: f32, long: f32, wait: f32, how: Bez) {
        if self.b != b {
            *self = Tw { a: self.x(now), b, at: now + wait as f64, long, how };
        }
    }
    pub fn busy(&self, now: f64) -> bool {
        self.a != self.b && now < self.at + self.long as f64
    }
}

/// Пружина островка: раскрывается с лёгким отскоком.
#[derive(Clone, Copy)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub to: f32,
}

impl Spring {
    pub const fn at(x: f32) -> Spring {
        Spring { x, v: 0.0, to: x }
    }
    /// Шаг за `dt` секунд с жёсткостью `k` и трением `c`. true, пока движется.
    pub fn go(&mut self, mut dt: f32, (k, c): (f32, f32)) -> bool {
        if self.x == self.to && self.v == 0.0 {
            return false;
        }
        while dt > 0.0 {
            let h = dt.min(0.004);
            self.v += (k * (self.to - self.x) - c * self.v) * h;
            self.x += self.v * h;
            dt -= 0.004;
        }
        if (self.to - self.x).abs() < 0.05 && self.v.abs() < 1.0 {
            *self = Spring::at(self.to);
            return false;
        }
        true
    }
}

/// Поза питомца: сдвиг вниз и вбок, поворот в градусах, растяжение, видимость.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub turn: f32,
    pub sx: f32,
    pub sy: f32,
    pub seen: f32,
}

pub const REST: Pose = Pose { x: 0.0, y: 0.0, turn: 0.0, sx: 1.0, sy: 1.0, seen: 1.0 };

pub const fn pose(y: f32, turn: f32, sx: f32, sy: f32) -> Pose {
    Pose { x: 0.0, y, turn, sx, sy, seen: 1.0 }
}

/// Сценка: позы со временем от 0 до 1 и кривой до следующей.
pub struct Act {
    pub keys: Vec<(f32, Pose, Bez)>,
    pub at: f64,
    pub long: f32,
    pub how: Bez,
}

impl Act {
    /// None: сценка кончилась.
    pub fn now(&self, now: f64) -> Option<Pose> {
        let t = ((now - self.at) / self.long as f64) as f32;
        if t >= 1.0 || self.keys.is_empty() {
            return None;
        }
        let t = bend(self.how, t);
        let n = self.keys.iter().rposition(|k| k.0 <= t).unwrap_or(0).min(self.keys.len().saturating_sub(2));
        let ((t0, a, how), (t1, b, _)) = (self.keys[n], *self.keys.get(n + 1)?);
        let k = bend(how, (t - t0) / (t1 - t0));
        let m = |a: f32, b: f32| a + (b - a) * k;
        Some(Pose { x: m(a.x, b.x), y: m(a.y, b.y), turn: m(a.turn, b.turn), sx: m(a.sx, b.sx), sy: m(a.sy, b.sy), seen: m(a.seen, b.seen) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves() {
        // те же числа, что даёт браузер
        for (b, t, want) in [(EASE, 0.5, 0.8024), (OUT, 0.25, 0.7649), (EASE_IN, 0.5, 0.3154), (EASE_OUT, 0.5, 0.6846), (LINE, 0.3, 0.3)] {
            assert!((bend(b, t) - want).abs() < 0.001, "{b:?} {t}: {}", bend(b, t));
        }
        assert!(bend([0.3, 1.35, 0.4, 1.0], 0.5) > 1.0);
    }

    #[test]
    fn spring() {
        // раскрытие немного перелетает, сворачивание нет, и обе приходят точно
        for (force, over) in [((260.0, 23.0), true), ((330.0, 36.0), false)] {
            let (mut s, mut top, mut n) = (Spring::at(100.0), 0.0f32, 0);
            s.to = 200.0;
            while s.go(1.0 / 240.0, force) {
                top = top.max(s.x);
                n += 1;
                assert!(n < 2000);
            }
            assert_eq!((s.x, s.v), (200.0, 0.0));
            assert_eq!(top > 201.0, over, "{top}");
        }
    }

    #[test]
    fn act() {
        let a = Act { keys: vec![(0.0, REST, LINE), (0.5, pose(-10.0, 0.0, 1.0, 1.0), LINE), (1.0, REST, LINE)], at: 1.0, long: 2.0, how: LINE };
        assert_eq!(a.now(1.5).unwrap().y, -5.0);
        assert_eq!(a.now(2.0).unwrap().y, -10.0);
        assert!(a.now(3.0).is_none());
    }
}
