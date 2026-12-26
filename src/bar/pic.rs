//! Значки точно под размер на экране. Берём самый крупный и ужимаем один раз хорошим фильтром до целого числа точек:
//! после двух ужиманий подряд (Windows, потом страница) они выходили мыльными.
use super::Pic;
use std::sync::Arc;
use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

/// Вклад исходных точек в каждую новую: с какой начинать и веса.
fn weights(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let step = from as f32 / to as f32;
    // бикубический фильтр: резкий, но без ореолов вокруг краёв
    let cubic = |x: f32| match x.abs() {
        x if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
        x if x < 2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
        _ => 0.0,
    };
    (0..to)
        .map(|n| {
            let mid = (n as f32 + 0.5) * step - 0.5;
            let first = (mid - 2.0 * step).ceil().max(0.0) as usize;
            let last = ((mid + 2.0 * step).floor() as usize).min(from as usize - 1);
            let all: Vec<f32> = (first..=last).map(|i| cubic((i as f32 - mid) / step)).collect();
            let sum: f32 = all.iter().sum();
            (first, all.into_iter().map(|w| w / sum).collect())
        })
        .collect()
}

/// Квадратная картинка BGRA (цвет умножен на прозрачность) со стороной `to`. Меньшую не растягиваем.
pub fn shrink(px: &[u8], side: u32, to: u32) -> Pic {
    if to >= side || to == 0 {
        return Arc::new((px.to_vec(), side, side));
    }
    let (n, t, all) = (side as usize, to as usize, weights(side, to));
    // сначала по ширине, потом по высоте
    let mut half = vec![0f32; n * t * 4];
    for y in 0..n {
        let line = &px[y * n * 4..][..n * 4];
        for (x, (first, w)) in all.iter().enumerate() {
            let out = &mut half[(y * t + x) * 4..][..4];
            for (p, w) in line[first * 4..].chunks_exact(4).zip(w) {
                (0..4).for_each(|c| out[c] += p[c] as f32 * w);
            }
        }
    }
    let mut done = vec![0u8; t * t * 4];
    let mut sum = vec![0f32; t * 4];
    for (y, (first, w)) in all.iter().enumerate() {
        sum.fill(0.0);
        for (line, w) in half[first * t * 4..].chunks_exact(t * 4).zip(w) {
            sum.iter_mut().zip(line).for_each(|(s, v)| *s += v * w);
        }
        for (p, s) in done[y * t * 4..].chunks_exact_mut(4).zip(sum.chunks_exact(4)) {
            let a = s[3].round().clamp(0.0, 255.0);
            p[3] = a as u8;
            (0..3).for_each(|c| p[c] = s[c].round().clamp(0.0, a) as u8);
        }
    }
    Arc::new((done, to, to))
}

/// Доля картинки под плитку: вокруг остаётся немного воздуха, как у обычных значков.
const TILE: f32 = 0.94;
/// Доля плитки под рисунок, который сам до её краёв не достаёт.
const ART: f32 = 0.7;
/// Сколько лучей пускаем из середины рисунка, чтобы узнать его край.
const RAYS: usize = 256;

/// Тёмная тема у панели задач и «Пуска». Не записано: так Windows обычно и выглядит.
pub fn night() -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n));
    }
    v == 0
}

/// Плитка под рисунком сверху и снизу: тёмная, белая и приглушённая, для чёрных рисунков в тёмной теме.
const DARK: [[f32; 3]; 2] = [[58.0, 52.0, 50.0], [36.0, 31.0, 30.0]];
const WHITE: [[f32; 3]; 2] = [[255.0, 253.0, 252.0], [238.0, 231.0, 229.0]];
const DULL: [[f32; 3]; 2] = [[206.0, 200.0, 198.0], [178.0, 171.0, 169.0]];

/// Одинаковая форма: значок любой формы на плитке со скруглёнными углами. Цвет умножен на прозрачность.
/// Сам рисунок не растягиваем и не ужимаем: размер ему задаст `shrink`, и он останется чётким.
/// `night`: тема тёмная, и плитка тоже.
pub fn plate(px: &[u8], side: u32, night: bool) -> (Vec<u8>, u32) {
    let n = side as usize;
    let at = |x: usize, y: usize| &px[(y * n + x) * 4..][..4];
    let (mut l, mut t, mut r, mut b) = (n, n, 0, 0);
    for y in 0..n {
        for x in 0..n {
            if at(x, y)[3] > 32 {
                (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
            }
        }
    }
    if l >= r {
        return (px.to_vec(), side);
    }
    let long = (r - l).max(b - t) as f32;
    let (cx, cy) = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0);
    // край по кругу: как далеко рисунок ещё непрозрачный и какого он там цвета
    let rays: Vec<(f32, [f32; 3])> = (0..RAYS)
        .map(|k| {
            let (s, c) = (k as f32 / RAYS as f32 * std::f32::consts::TAU).sin_cos();
            let look = |d: f32| {
                let (x, y) = (cx + c * d, cy + s * d);
                (x >= 0.0 && y >= 0.0 && x < n as f32 && y < n as f32).then(|| at(x as usize, y as usize)).filter(|p| p[3] >= 245)
            };
            let mut far = long * 0.72;
            while far > 0.0 && look(far).is_none() {
                far -= 0.5;
            }
            // самый край бывает обведён или сглажен: цвет берём чуть глубже
            let p = look(far - long * 0.03).or_else(|| look(far)).unwrap_or(&[0; 4]);
            (far, [p[0] as f32, p[1] as f32, p[2] as f32])
        })
        .collect();
    let gap = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max);
    // круг или квадрат без просветов по краю
    let solid = rays.iter().all(|r| r.0 >= long * 0.44);
    let whole = solid && rays.iter().filter(|r| r.0 >= long * 0.6).count() * 10 >= RAYS * 3;
    // цвет по краю меняется плавно: его можно продолжить до углов плитки
    let even = (0..RAYS).all(|k| gap(&rays[k].1, &rays[(k + 1) % RAYS].1) < 30.0);
    let full = whole || solid && even;

    let tile = if full { long - 2.0 } else { long / ART };
    let big = (tile / TILE).ceil() as usize;
    let (half, mid) = (tile / 2.0, big as f32 / 2.0);
    // светлый рисунок на белом пропал бы, а чёрный на тёмном
    let (mut light, mut dark, mut seen) = (0f32, 0f32, 0f32);
    for p in px.chunks_exact(4).filter(|p| p[3] > 128) {
        let (hi, lo) = (p[..3].iter().max().unwrap(), p[..3].iter().min().unwrap());
        light += (*hi > 200 && hi - lo < 40) as u8 as f32;
        dark += (*hi < 80) as u8 as f32;
        seen += 1.0;
    }
    let ground = match night {
        true if dark > seen * 0.6 => DULL,
        false if light <= seen * 0.6 => WHITE,
        _ => DARK,
    };
    let mut out = vec![0u8; big * big * 4];
    for y in 0..big {
        for x in 0..big {
            let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
            let (u, v) = ((dx / half).abs(), (dy / half).abs());
            if u > 1.05 || v > 1.05 {
                continue;
            }
            let five = |v: f32| v * v * v * v * v;
            let edge = ((1.0 - (five(u) + five(v)).powf(0.2)) * half + 0.5).clamp(0.0, 1.0);
            if edge <= 0.0 {
                continue;
            }
            let under = if full {
                let k = dy.atan2(dx).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * RAYS as f32;
                let (a, b, f) = (&rays[k as usize % RAYS].1, &rays[(k as usize + 1) % RAYS].1, k.fract());
                [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * f)
            } else {
                let f = (y as f32 / big as f32).clamp(0.0, 1.0);
                [0, 1, 2].map(|c| ground[0][c] + (ground[1][c] - ground[0][c]) * f)
            };
            // точка в точку: середина рисунка встаёт на середину плитки
            let (sx, sy) = ((cx + dx).floor(), (cy + dy).floor());
            let art = if sx >= 0.0 && sy >= 0.0 && sx < n as f32 && sy < n as f32 { at(sx as usize, sy as usize) } else { &[0; 4] };
            let rest = 1.0 - art[3] as f32 / 255.0;
            let o = &mut out[(y * big + x) * 4..][..4];
            (0..3).for_each(|c| o[c] = ((art[c] as f32 + under[c] * rest) * edge).round().clamp(0.0, 255.0) as u8);
            o[3] = (edge * 255.0).round() as u8;
            (0..3).for_each(|c| o[c] = o[c].min(o[3]));
        }
    }
    (out, big as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Картинка 256 на 256 по правилу «цвет в точке».
    fn plate(px: &[u8], side: u32) -> (Vec<u8>, u32) {
        super::plate(px, side, false)
    }

    fn draw(f: impl Fn(f32, f32) -> Option<[u8; 3]>) -> Vec<u8> {
        (0..256 * 256).flat_map(|n| f((n % 256) as f32 - 127.5, (n / 256) as f32 - 127.5).map_or([0; 4], |c| [c[0], c[1], c[2], 255])).collect()
    }

    fn dot(p: &(Vec<u8>, u32), x: f32, y: f32) -> [u8; 4] {
        let s = p.1 as f32;
        let n = ((y * s) as usize * p.1 as usize + (x * s) as usize) * 4;
        p.0[n..n + 4].try_into().unwrap()
    }

    #[test]
    fn shapes() {
        // одноцветный круг растекается на всю плитку: угол того же цвета, а за плиткой пусто
        let round = plate(&draw(|x, y| (x * x + y * y < 120.0 * 120.0).then_some([200, 120, 30])), 256);
        assert_eq!((dot(&round, 0.15, 0.15), dot(&round, 0.5, 0.5), dot(&round, 0.01, 0.01)), ([200, 120, 30, 255], [200, 120, 30, 255], [0; 4]));
        // круг из разных цветов ложится на белую плитку поменьше
        let motley = plate(&draw(|x, y| (x * x + y * y < 120.0 * 120.0).then_some(if x < 0.0 { [30, 30, 220] } else { [40, 200, 40] })), 256);
        assert!(dot(&motley, 0.15, 0.15)[..3].iter().all(|c| *c > 225) && dot(&motley, 0.3, 0.5) == [30, 30, 220, 255], "{:?}", dot(&motley, 0.15, 0.15));
        // квадрат остаётся собой, только со скруглёнными углами
        let square = plate(&draw(|x, y| (x.abs() < 118.0 && y.abs() < 118.0).then_some(if y < 0.0 { [10, 10, 10] } else { [240, 200, 100] })), 256);
        assert_eq!((dot(&square, 0.5, 0.2), dot(&square, 0.5, 0.8), dot(&square, 0.04, 0.04)[3]), ([10, 10, 10, 255], [240, 200, 100, 255], 0));
        // белый рисунок с просветами: плитка тёмная
        let star = plate(&draw(|x, y| (x.abs() < 14.0 && y.abs() < 100.0 || y.abs() < 14.0 && x.abs() < 100.0).then_some([255; 3])), 256);
        assert!(dot(&star, 0.25, 0.25)[0] < 70 && dot(&star, 0.5, 0.5) == [255; 4]);
        // в тёмной теме плитка тёмная, а под чёрным рисунком приглушённая: белых квадратов нет
        let cross = |c: [u8; 3]| draw(move |x, y| (x.abs() < 14.0 && y.abs() < 100.0 || y.abs() < 14.0 && x.abs() < 100.0).then_some(c));
        let under = |c, night| dot(&super::plate(&cross(c), 256, night), 0.25, 0.25)[0];
        assert!(under([40, 90, 230], true) < 70 && under([255; 3], true) < 70 && under([40, 90, 230], false) > 225);
        assert!((160..215).contains(&under([10; 3], true)) && under([10; 3], false) > 225);
        // пустая картинка не ломается
        assert_eq!(plate(&[0; 64 * 4], 8).1, 8);
    }

    /// Настоящие значки до и после: `OSTROVOK_ICONS` пути через `|`, `OSTROVOK_SHEET` куда сложить точки листа.
    #[test]
    #[ignore]
    fn plates() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let all = std::env::var("OSTROVOK_ICONS").unwrap();
        let list: Vec<&str> = all.split('|').collect();
        const S: usize = 96;
        let wide = list.len() * (S + 16);
        let mut sheet = [70u8, 48, 34, 255].repeat(wide * (S + 16) * 2);
        for (n, path) in list.iter().enumerate() {
            let Some((px, side)) = crate::start::by_path(path).and_then(|i| crate::start::icon(&i)) else { continue };
            let t = std::time::Instant::now();
            let new = super::plate(&px, side, std::env::var_os("OSTROVOK_NIGHT").is_some());
            println!("{path}: {side} -> {}, {:.1} мс", new.1, t.elapsed().as_secs_f64() * 1000.0);
            for (row, p) in [shrink(&px, side, S as u32), shrink(&new.0, new.1, S as u32)].into_iter().enumerate() {
                for y in 0..p.1 as usize {
                    for x in 0..p.1 as usize {
                        let (s, d) = ((y * p.1 as usize + x) * 4, ((row * (S + 16) + 8 + y) * wide + n * (S + 16) + 8 + x) * 4);
                        let rest = 255 - p.0[s + 3] as u32;
                        (0..3).for_each(|c| sheet[d + c] = (p.0[s + c] as u32 + sheet[d + c] as u32 * rest / 255).min(255) as u8);
                    }
                }
            }
        }
        std::fs::write(std::env::var("OSTROVOK_SHEET").unwrap(), sheet).unwrap();
        println!("лист {wide}x{}", (S + 16) * 2);
    }

    #[test]
    fn shrinks() {
        // ровный цвет остаётся ровным, прозрачность не темнеет
        let p = shrink(&[40, 80, 120, 200].repeat(256 * 256), 256, 35);
        assert_eq!((p.1, p.2, p.0.len()), (35, 35, 35 * 35 * 4));
        assert!(p.0.chunks_exact(4).all(|p| p == [40, 80, 120, 200]));
        // край белого квадрата не вылезает ярче своей прозрачности
        let mut px = vec![0u8; 64 * 64 * 4];
        for y in 20..44 {
            px[(y * 64 + 20) * 4..(y * 64 + 44) * 4].fill(255);
        }
        let p = shrink(&px, 64, 22);
        assert!(p.0.chunks_exact(4).all(|p| p[..3].iter().all(|c| *c <= p[3])));
        assert_eq!(p.0[(11 * 22 + 11) * 4 + 3], 255);
        // маленький не растягиваем
        assert_eq!(shrink(&[9; 16 * 16 * 4], 16, 22).1, 16);
    }
}
