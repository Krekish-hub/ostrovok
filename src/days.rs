//! Праздники и выходные России: 31 декабря красное, а «по будням» не звонит 1 января. Интернет для этого не нужен.
//!
//! Сами праздники и правило «совпал с выходным, отдыхаем в следующий рабочий день» из статьи 112 Трудового кодекса.
//! Остальные переносы правительство назначает каждый год заново, обычно в сентябре: дописать их в `MOVED`.
//! Пока их там нет, в новом году неверны только эти два-три дня.
use crate::bar::when::Moment;
use crate::lang::L;

/// Перенесённые выходные: откуда и куда. 2026: постановление 1466 от 24.09.2025, 2027: 1187 от 17.09.2026.
const MOVED: [[(i32, i32, i32); 2]; 5] = [
    [(2026, 1, 3), (2026, 1, 9)],
    [(2026, 1, 4), (2026, 12, 31)],
    [(2027, 1, 2), (2027, 11, 5)],
    [(2027, 1, 3), (2027, 12, 31)],
    [(2027, 2, 20), (2027, 2, 22)],
];

pub const BREAK: L = L("Новогодние каникулы", "New Year holidays");

fn feast(month: i32, day: i32) -> Option<&'static str> {
    Some(match (month, day) {
        (1, 1) => t!("Новый год", "New Year’s Day"),
        (1, 7) => t!("Рождество", "Christmas"),
        (1, 2..=8) => BREAK.t(),
        (2, 23) => t!("День защитника Отечества", "Defender of the Fatherland Day"),
        (3, 8) => t!("Женский день", "Women’s Day"),
        (5, 1) => t!("Праздник Весны и Труда", "Spring and Labour Day"),
        (5, 9) => t!("День Победы", "Victory Day"),
        (6, 12) => t!("День России", "Russia Day"),
        (11, 4) => t!("День народного единства", "National Unity Day"),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Day {
    /// Не работаем.
    pub free: bool,
    pub name: Option<&'static str>,
    /// Не такой, как обычно в этот день недели: праздник, перенесённый выходной или рабочая суббота.
    pub odd: bool,
}

/// Человек в России: у других стран свои праздники, и там красные только суббота с воскресеньем.
#[cfg(not(test))]
pub fn here() -> bool {
    use std::sync::OnceLock;
    static HERE: OnceLock<bool> = OnceLock::new();
    *HERE.get_or_init(|| {
        let mut name = [0u16; 8];
        let n = unsafe { windows::Win32::Globalization::GetUserDefaultGeoName(&mut name) };
        n > 1 && String::from_utf16_lossy(&name[..n as usize - 1]) == "RU"
    })
}

#[cfg(test)]
pub fn here() -> bool {
    true
}

/// `n`: номер дня от 1.1.1970, как в `Moment::number`. 1.1.1970 был четверг.
pub fn of(n: i32) -> Day {
    let week = (n + 3).rem_euclid(7);
    if !here() {
        return Day { free: week > 4, name: None, odd: false };
    }
    let date = |n: i32| {
        let m = Moment::from(n);
        (m.year, m.month, m.day)
    };
    let own = date(n);
    let name = feast(own.1, own.2);
    let moved = |side: usize| MOVED.iter().any(|m| m[side] == own);
    // в январе вместо понедельника дни назначает правительство
    let after = |by: i32| Some(date(n - by)).is_some_and(|(_, m, d)| m != 1 && feast(m, d).is_some());
    let free = name.is_some() || moved(1) || week > 4 && !moved(0) || week == 0 && (after(1) || after(2));
    Day { free, name, odd: name.is_some() || free != (week > 4) }
}

/// Ближайший праздник, начиная с этого дня. Каникулы не в счёт: их начинает Новый год.
pub fn ahead(from: i32) -> Option<(i32, &'static str)> {
    (from..from + 366).find_map(|n| Some((n, of(n).name.filter(|t| *t != BREAK.t())?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(year: i32, month: i32, day: i32) -> i32 {
        Moment { year, month, day, ..Default::default() }.number()
    }

    #[test]
    fn feasts_and_moved() {
        // выходные среди недели и рабочие субботы, как в производственных календарях
        let odd = |y: i32| {
            let all = (n(y, 1, 1)..n(y + 1, 1, 1)).filter(|d| {
                let (d, week) = (of(*d), (d + 3).rem_euclid(7));
                d.free != (week > 4)
            });
            all.map(|d| Moment::from(d)).map(|m| format!("{}.{}", m.day, m.month)).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(odd(2026), "1.1 2.1 5.1 6.1 7.1 8.1 9.1 23.2 9.3 1.5 11.5 12.6 4.11 31.12");
        assert_eq!(odd(2027), "1.1 4.1 5.1 6.1 7.1 8.1 20.2 22.2 23.2 8.3 3.5 10.5 14.6 4.11 5.11 31.12");
        let work = |y: i32| (n(y, 1, 1)..n(y + 1, 1, 1)).filter(|d| !of(*d).free).count();
        assert_eq!((work(2026), work(2027)), (247, 247));
        // суббота-праздник отмечена, хотя и так выходной, а обычная нет
        assert!(of(n(2027, 6, 12)).odd && of(n(2027, 2, 20)).odd && !of(n(2027, 6, 19)).odd && !of(n(2027, 6, 16)).odd);
    }

    #[test]
    fn the_nearest() {
        let near = |y, m, d| ahead(n(y, m, d)).map(|(at, name)| (at - n(y, m, d), name));
        assert_eq!(near(2026, 12, 26), Some((6, "Новый год")));
        assert_eq!(near(2027, 1, 1), Some((0, "Новый год")));
        assert_eq!(near(2027, 1, 2), Some((5, "Рождество")));
        assert_eq!(near(2027, 1, 8), Some((46, "День защитника Отечества")));
    }
}
