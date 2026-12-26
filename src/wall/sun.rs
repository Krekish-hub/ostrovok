//! Обои по времени суток: какие сейчас краски и где солнце. Место человека не спрашиваем:
//! долгота дня берётся средняя для наших широт и меняется с временем года.
use super::scenes::{Tone, TONES};
use crate::paint::{mix, C};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// Номер этого «оттенка» в настройках: он идёт следом за обычными.
pub const DAY: usize = TONES.len();
/// Краски от обложки песни, которая играет.
pub const COVER: usize = DAY + 1;
/// Сколько всего вариантов.
pub const ALL: usize = COVER + 1;

const NOON: f32 = 12.6;

/// Небо в одну минуту: высота солнца (1 в полдень, 0 у горизонта, -1 полная ночь), краски и главный цвет.
struct Sky(f32, Tone, C);

const fn sky(at: f32, day: f32, [top, low, haze, ink, light, main]: [C; 6]) -> Sky {
    Sky(at, Tone { top, low, haze, ink, light, day, sun: None }, main)
}

/// Синий час, рассвет, утро.
const RISE: [Sky; 4] = [
    sky(-0.35, 0.25, [0x141b45ff, 0x54487eff, 0x9a6f9cff, 0x0c0f22ff, 0xe6cfffff, 0x7a6ad0ff]),
    sky(0.10, 0.70, [0x37548fff, 0xd894a0ff, 0xf6bfa0ff, 0x232a45ff, 0xffe6cdff, 0xe08a86ff]),
    sky(0.42, 1.0, [0x3a78bcff, 0xa8c6e0ff, 0xe4dfe2ff, 0x294c5eff, 0xffffffff, 0x4a90d9ff]),
    NOONDAY,
];
const NOONDAY: Sky = sky(0.85, 1.0, [0x3478c0ff, 0x9ccaecff, 0xcfe3f2ff, 0x255262ff, 0xffffffff, 0x4a90d9ff]);
/// Закат краснее рассвета.
const SET: [Sky; 4] = [
    sky(-0.35, 0.25, [0x130f30ff, 0x5a2c55ff, 0xa9566bff, 0x0d0919ff, 0xffd0c0ff, 0x9a5cb4ff]),
    sky(0.10, 0.70, [0x33325fff, 0xd9704fff, 0xffab68ff, 0x271a2eff, 0xffdcadff, 0xe8793fff]),
    sky(0.42, 1.0, [0x3a74b4ff, 0xb0c4d6ff, 0xecdcc8ff, 0x2b4a58ff, 0xffffffff, 0x4a90d9ff]),
    NOONDAY,
];

/// Высота солнца и его место на пути с востока (-1) на запад (1).
fn height(hour: f32, day: f32) -> (f32, f32) {
    let half = 6.0 + 2.1 * ((day - 80.0) / 365.0 * std::f32::consts::TAU).sin();
    let way = (hour - NOON + 12.0).rem_euclid(24.0) - 12.0;
    let u = way / half;
    // после заката темнеет полтора часа
    (if u.abs() <= 1.0 { (u * std::f32::consts::FRAC_PI_2).cos() } else { -((way.abs() - half) / 1.5).min(1.0) }, u)
}

fn between(a: &Sky, b: &Sky, k: f32) -> (Tone, C) {
    let (p, q) = (a.1, b.1);
    (Tone { top: mix(p.top, q.top, k), low: mix(p.low, q.low, k), haze: mix(p.haze, q.haze, k), ink: mix(p.ink, q.ink, k), light: mix(p.light, q.light, k), day: p.day + (q.day - p.day) * k, sun: None }, mix(a.2, b.2, k))
}

/// Краски на этот час дня с таким номером в году.
pub fn at(hour: f32, day: f32) -> (Tone, C) {
    let (high, u) = height(hour, day);
    let dark = Sky(-1.0, TONES[0], 0x3f64c8ff);
    let part = if u < 0.0 { &RISE } else { &SET };
    let all = [&dark, &part[0], &part[1], &part[2], &part[3]];
    let n = all.iter().rposition(|s| high >= s.0).unwrap_or(0);
    let (mut tone, main) = match all.get(n + 1) {
        Some(next) => between(all[n], next, (high - all[n].0) / (next.0 - all[n].0)),
        None => (all[n].1, all[n].2),
    };
    tone.sun = (u.abs() < 1.15).then_some(u);
    (tone, main)
}

/// Час и день года. Минуты по десять: чаще небо не перерисовываем.
pub fn now() -> (f32, f32) {
    #[cfg(debug_assertions)]
    if let Some(t) = *FAKE.lock().unwrap() {
        return t;
    }
    let t = unsafe { GetLocalTime() };
    when(t.wMonth as i32, t.wDay as i32, t.wHour as i32, t.wMinute as i32)
}

pub fn when(month: i32, day: i32, hour: i32, min: i32) -> (f32, f32) {
    (hour as f32 + (min / 10) as f32 / 6.0, (month as f32 - 1.0) * 30.44 + day as f32)
}

/// Проверкам: будто сейчас другой час.
#[cfg(debug_assertions)]
pub static FAKE: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes() {
        let (winter, summer) = (358.0, 172.0);
        // ночью те же краски, что у обычного оттенка, и ничего не меняется
        assert!(at(1.0, winter) == at(3.0, winter) && at(1.0, winter).0 == TONES[0]);
        assert_eq!((at(12.6, winter).0.day, at(12.6, summer).0.day), (1.0, 1.0));
        // летом в восемь вечера ещё светло, зимой уже ночь
        assert!(at(20.0, summer).0.day > 0.4 && at(20.0, winter).0.day == 0.0);
        // за сутки нигде нет скачка
        let mut last = at(0.0, winter).0;
        for n in 1..=1440 {
            let t = at(n as f32 / 60.0 % 24.0, winter).0;
            let far = |a: C, b: C| (1..4).map(|k| (a >> (k * 8) & 255).abs_diff(b >> (k * 8) & 255)).max().unwrap();
            assert!(far(t.low, last.low) <= 6 && far(t.top, last.top) <= 6 && (t.day - last.day).abs() < 0.05, "{n}");
            last = t;
        }
        // солнце идёт слева направо
        assert!(at(10.0, winter).0.sun.unwrap() < 0.0 && at(15.0, winter).0.sun.unwrap() > 0.0 && at(0.0, winter).0.sun.is_none());
    }
}
