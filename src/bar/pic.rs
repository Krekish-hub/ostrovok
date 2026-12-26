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

/// Тёмная тема у панели задач и «Пуска». Не записано: так Windows обычно и выглядит.
pub fn night() -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n));
    }
    v == 0
}

#[cfg(test)]
mod tests {
    use super::*;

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
