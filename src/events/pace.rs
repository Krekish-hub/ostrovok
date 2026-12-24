//! Как быстро растёт число: размер загрузки или пройденная доля.
use std::collections::VecDeque;

/// По скольким последним секундам считаем скорость: меньше дрожит, больше опаздывает.
const SPAN: f64 = 6.0;

#[derive(Default, Clone)]
pub struct Pace(VecDeque<(f64, f64)>);

impl Pace {
    /// В `now` секунд стало `v`. Стало меньше, чем было: начали заново.
    pub fn add(&mut self, now: f64, v: f64) {
        if self.0.back().is_some_and(|l| v < l.1 || now < l.0) {
            self.0.clear();
        }
        self.0.push_back((now, v));
        // точку до начала отрезка оставляем: от неё и считаем
        while self.0.len() > 2 && self.0[1].0 <= now - SPAN {
            self.0.pop_front();
        }
    }

    /// Прирост в секунду. Пока смотрели меньше секунды, ноль: первые числа врут.
    pub fn speed(&self) -> f64 {
        match (self.0.front(), self.0.back()) {
            (Some(a), Some(b)) if b.0 - a.0 >= 1.0 => (b.1 - a.1) / (b.0 - a.0),
            _ => 0.0,
        }
    }
}

/// Сколько секунд осталось. None: говорить рано или слишком долго, чтобы верить.
pub fn left(rest: f64, speed: f64) -> Option<f64> {
    (speed > 0.0).then(|| (rest / speed).max(0.0)).filter(|s| *s < 86_400.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds() {
        let mut p = Pace::default();
        p.add(0.0, 0.0);
        p.add(0.5, 500.0);
        assert_eq!(p.speed(), 0.0, "полсекунды мало");
        for n in 2..=20 {
            p.add(n as f64 * 0.5, n as f64 * 500.0);
        }
        assert_eq!(p.speed(), 1000.0);
        // встала: скорость сходит к нулю за время отрезка
        for n in 21..=40 {
            p.add(n as f64 * 0.5, 10_000.0);
        }
        assert_eq!(p.speed(), 0.0);
        p.add(21.0, 5.0);
        assert_eq!((p.speed(), p.0.len()), (0.0, 1), "файл начали качать заново");
    }

    #[test]
    fn rests() {
        assert_eq!(left(100.0, 10.0), Some(10.0));
        assert_eq!([left(1.0, 0.0), left(1e9, 1.0), left(-5.0, 1.0)], [None, None, Some(0.0)]);
    }
}
