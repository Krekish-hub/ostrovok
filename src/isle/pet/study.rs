//! Питомец занят: очки на носу и крошечный ноутбук крышкой к нам. Рисуется поверх любого питомца и наряда,
//! поэтому в `pets.json` ничего добавлять не пришлось: нужно только знать, где у кого глаза.
use super::*;
use crate::paint::{mix, r};
use std::f32::consts::{FRAC_PI_2, PI};

/// Сколько секунд он печатает за раз. Чаще и дольше нельзя: каждый кадр чего-то стоит.
pub const TYPING: f64 = 1.05;
/// Сколько раз каждая лапка за это время ударит по клавишам.
const TAPS: f32 = 5.0;

/// Крышка ноутбука: левый край, ширина и низ. Верх у каждого свой, чтобы не закрыть очки.
const LID: (f32, f32, f32) = (8.4, 15.2, 28.8);

pub struct Study {
    pub on: bool,
    /// Насколько ноутбук уже стоит и насколько очки уже на носу.
    desk: Tw,
    specs: Tw,
    /// Когда сел печатать.
    tap: f64,
}

impl Default for Study {
    fn default() -> Study {
        Study { on: false, desk: Tw::at(0.0), specs: Tw::at(0.0), tap: -9.0 }
    }
}

/// Где у питомца глаза: высота, половина расстояния между ними и радиус очков.
fn eyes(id: &str) -> (f32, f32, f32) {
    match id {
        "cat" | "goat" | "billy" => (17.0, 3.6, 3.1),
        "fox" => (17.4, 3.7, 3.1),
        "owl" => (14.5, 3.8, 3.5),
        "penguin" => (15.4, 2.9, 2.6),
        "ghost" => (15.3, 3.1, 2.8),
        "robot" => (15.3, 3.2, 2.8),
        "slime" => (19.3, 3.2, 2.8),
        _ => (18.0, 3.2, 2.8),
    }
}

impl Study {
    pub fn busy(&self, now: f64) -> bool {
        self.desk.busy(now) || self.specs.busy(now)
    }

    /// Насколько он ушёл в работу: тёмные очки из наряда на это время снимает, а смотрит чуть вниз.
    pub fn deep(&self, now: f64) -> f32 {
        self.specs.x(now).clamp(0.0, 1.0)
    }
}

impl Pet {
    /// Сесть за работу или закончить её. `true`: только что сел.
    pub fn study(&mut self, now: f64, on: bool, wait: f32, calm: bool) -> bool {
        if self.study.on == on {
            return false;
        }
        let s = &mut self.study;
        (s.on, s.tap) = (on, -9.0);
        let (to, how) = if on { (1.0, SEAT) } else { (0.0, EASE_IN) };
        let long = |t: f32| if calm { 0.0 } else { t };
        // садится: сначала ноутбук, потом очки; закончил: очки долой, и ноутбук следом
        let (desk, specs) = if on { (0.0, 0.28) } else { (0.16, 0.0) };
        s.desk.go(now, to, long(if on { 0.55 } else { 0.3 }), long(wait + desk), how);
        s.specs.go(now, to, long(if on { 0.5 } else { 0.34 }), long(wait + specs), how);
        on
    }

    /// Немного попечатать.
    pub fn tap(&mut self, now: f64) {
        self.study.tap = now;
    }

    /// Потянуться: вверх на цыпочки, качнуться в стороны и опуститься.
    pub fn stretch(&mut self, now: f64) {
        let p = pose;
        self.act(now, 1.5, LINE, vec![
            (0.0, REST, EASE), (0.14, p(0.0, 0.0, 1.13, 0.84), EASE), (0.36, p(-1.5, 0.0, 0.85, 1.22), EASE), (0.52, p(-1.5, -7.0, 0.85, 1.22), EASE),
            (0.7, p(-1.5, 7.0, 0.86, 1.2), EASE), (0.86, p(0.0, 0.0, 1.1, 0.88), EASE), (1.0, REST, LINE),
        ]);
    }

    /// Очки и ноутбук в клетке питомца 32 на 32. `look`: куда он смотрит.
    pub(super) fn draw_study(&self, p: &mut Paint, now: f64, look: (f32, f32)) {
        let (desk, specs) = (self.study.desk.x(now), self.study.specs.x(now));
        if desk <= 0.004 && specs <= 0.004 {
            return;
        }
        let was = p.alpha;
        let (y, half, far) = eyes(&self.id);
        if specs > 0.004 {
            // на чёрном экране робота тёмной оправы не видно
            let rim = if self.id == "robot" { 0xf2f5ffff } else { 0x23262fff };
            p.alpha = was * specs.min(1.0);
            // надевает сверху, снимает туда же
            p.push((0.0, 0.0), (1.0, 1.0), (look.0 * 0.8, look.1 * 0.8 - 11.0 * (1.0 - specs)));
            if half > far {
                p.line((16.0 - half + far - 0.3, y - 0.4), (16.0 + half - far + 0.3, y - 0.4), rim, 1.0);
            }
            for side in [-1.0, 1.0] {
                let x = 16.0 + side * half;
                let a = r(x - far, y - far, far * 2.0, far * 2.0);
                p.fill(a, far, 0xe8f4ff2e);
                p.border(a, far, 0.85, rim);
                // блик на стекле
                p.line((x - far * 0.5, y - far * 0.16), (x - far * 0.12, y - far * 0.56), 0xffffffb8, 0.65);
                // дужка уходит за голову
                p.line((x + side * (far - 0.2), y - 0.5), (x + side * (far + 1.5), y - 1.1), rim, 0.9);
            }
            p.pop();
        }
        if desk > 0.004 {
            // вырастает и сжимается, а не тает: сквозь полупрозрачную крышку был бы виден весь её рисунок
            p.alpha = was * (desk * 4.0).min(1.0);
            let top = (y + far + 1.3).max(21.2);
            let (x, wide, low) = LID;
            let k = 0.35 + 0.65 * desk;
            p.push((16.0, 30.0), (k, k), (0.0, 0.0));
            let paw = self.paw();
            for (side, late) in [(-1.0, 0.0), (1.0, FRAC_PI_2)] {
                let (cx, up) = (16.0 + side * 9.1, self.study.rise(now, late));
                p.fill(r(cx - 2.1, 25.4 - up, 4.2, 3.9), 1.95, mix(paw, 0x000000ff, 0.14));
                p.fill(r(cx - 1.8, 25.6 - up, 3.6, 3.2), 1.6, paw);
            }
            // тонкая тень: светлая крышка не сливается со светлым питомцем
            p.fill(r(x - 0.35, top - 0.35, wide + 0.7, low - top + 0.7), 2.15, 0x0000004d);
            p.rise(r(x, top, wide, low - top), 1.8, 0xf3f6fcff, 0xb9c3d6ff);
            p.fill(r(16.0 - 1.15, (top + low) / 2.0 - 1.15, 2.3, 2.3), 1.15, 0x6b7892ff);
            p.fill(r(x - 1.9, low - 0.1, wide + 3.8, 1.7), 0.8, 0x8b96adff);
            p.pop();
        }
        p.alpha = was;
    }
}

impl Study {
    /// На сколько поднята лапка. Лапки бьют по клавишам по очереди: вторая со сдвигом `late`.
    fn rise(&self, now: f64, late: f32) -> f32 {
        let t = ((now - self.tap) / TYPING) as f32;
        if !(0.0..1.0).contains(&t) {
            return 0.0;
        }
        // в начале и в конце лапки лежат на месте
        let soft = 1.0 - (t * 2.0 - 1.0).abs().powi(6);
        (t * TAPS * PI + late).sin().abs() * 1.7 * soft
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_work() {
        for id in all()["pets"].as_object().unwrap().keys() {
            let mut p = Pet::new(id, "glasses");
            p.sit(0.0, Some((0.0, 17.0, 24.0)), true);
            assert!(p.study(1.0, true, 0.1, false) && !p.study(1.1, true, 0.1, false), "{id}: садится один раз");
            assert!(p.busy(1.3) && p.study.deep(1.0) == 0.0);
            assert!(!p.busy(3.0) && p.study.deep(3.0) == 1.0, "{id}: сел, и кадров больше нет");
            p.tap(4.0);
            assert!(!p.busy(4.2), "печатает по своим редким кадрам");
            assert!(p.study.rise(4.3, 0.0) > 0.1 && p.study.rise(4.0, 0.0) == 0.0 && p.study.rise(4.0 + TYPING, 1.0) == 0.0);
            p.study(5.0, false, 0.0, false);
            assert!(p.busy(5.1) && !p.busy(6.0) && p.study.deep(6.0) == 0.0);
            // очки помещаются на мордочке и не заходят друг на друга
            let (y, half, far) = eyes(id);
            assert!(far <= half + 0.01 && y + far < 23.0 && (12.0..20.0).contains(&y), "{id}");
        }
    }

    #[test]
    fn stretching() {
        let mut p = Pet::new("cat", "none");
        p.sit(0.0, Some((0.0, 17.0, 24.0)), true);
        p.stretch(1.0);
        assert!(p.busy(1.5) && !p.busy(3.0));
    }
}
