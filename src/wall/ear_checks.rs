//! Только синтетические данные и COM на отдельных потоках, без аудиоустройств.
use super::*;
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};

// Проверяем состояние потока, сразу балансируя собственный успешный вызов.
fn probe(model: COINIT) -> windows::core::HRESULT {
    let hr = unsafe { CoInitializeEx(None, model) };
    if hr.is_ok() {
        unsafe { CoUninitialize() };
    }
    hr
}

#[test]
fn nested_mta_guards_balance_every_success() {
    std::thread::spawn(|| {
        for _ in 0..100 {
            let outer = ComGuard::mta().unwrap();
            assert_eq!(probe(COINIT_MULTITHREADED), S_FALSE);
            let inner = ComGuard::mta().unwrap();
            drop(inner);
            assert_eq!(probe(COINIT_MULTITHREADED), S_FALSE);
            drop(outer);
            assert_eq!(probe(COINIT_MULTITHREADED), S_OK);
        }
    }).join().unwrap();
}

#[test]
fn mta_guard_balances_early_error() {
    fn fail() -> Result<()> {
        let _com = ComGuard::mta()?;
        assert_eq!(probe(COINIT_MULTITHREADED), S_FALSE);
        Err(E_FAIL.into())
    }
    std::thread::spawn(|| {
        assert_eq!(fail().unwrap_err().code(), E_FAIL);
        assert_eq!(probe(COINIT_MULTITHREADED), S_OK);
    }).join().unwrap();
}

#[test]
fn changed_mode_leaves_existing_sta_initialized() {
    std::thread::spawn(|| {
        assert_eq!(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }, S_OK);
        let err = ComGuard::mta().err().expect("MTA must reject an existing STA");
        assert_eq!(err.code(), RPC_E_CHANGED_MODE);
        assert_eq!(probe(COINIT_APARTMENTTHREADED), S_FALSE);
        unsafe { CoUninitialize() };
        assert_eq!(probe(COINIT_MULTITHREADED), S_OK);
    }).join().unwrap();
}

// Эталон 2.19.10 с отдельным выделением памяти на каждом шаге.
struct Original {
    /// Плавные края кусочка, иначе разрыв на стыке слышался бы как шум.
    edge: Vec<f32>,
    /// Повороты для быстрого преобразования.
    turn: Vec<(f32, f32)>,
    /// С какого по какой отсчёт частоты относится полоса.
    cut: [(usize, usize); BANDS],
    /// Самое громкое за последнее время: тихая музыка видна так же, как громкая.
    peak: f32,
}

impl Original {
    fn new(rate: f32) -> Original {
        // на слух ровно то, что ровно по октавам
        let hz = |n: usize| 42.0 * (13000.0f32 / 42.0).powf(n as f32 / BANDS as f32);
        let bin = |n: usize| hz(n) * N as f32 / rate;
        let cut = std::array::from_fn(|n| {
            let from = (bin(n).round() as usize).clamp(1, N / 2 - 1);
            (from, (bin(n + 1).round() as usize).clamp(from + 1, N / 2))
        });
        Original {
            edge: (0..N).map(|n| 0.5 - 0.5 * (TAU * n as f32 / N as f32).cos()).collect(),
            turn: (0..N / 2).map(|n| (TAU * n as f32 / N as f32).sin_cos()).map(|(s, c)| (c, -s)).collect(),
            cut,
            peak: 0.5,
        }
    }

    /// Сила каждой полосы от 0 до 1. `at`: где в кольце самый старый отсчёт.
    fn bands(&mut self, ring: &[f32], at: usize) -> Bands {
        let mut z: Vec<(f32, f32)> = (0..N).map(|n| (ring[(at + (n.reverse_bits() >> (usize::BITS - N.trailing_zeros()))) % N] * self.edge[n.reverse_bits() >> (usize::BITS - N.trailing_zeros())], 0.0)).collect();
        let mut half = 1;
        while half < N {
            let step = N / 2 / half;
            for from in (0..N).step_by(half * 2) {
                for k in 0..half {
                    let ((c, s), (a, b)) = (self.turn[k * step], (z[from + k], z[from + k + half]));
                    let b = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                    z[from + k] = (a.0 + b.0, a.1 + b.1);
                    z[from + k + half] = (a.0 - b.0, a.1 - b.1);
                }
            }
            half *= 2;
        }
        let mut out: Bands = std::array::from_fn(|n| {
            let (from, to) = self.cut[n];
            let most = z[from..to].iter().map(|v| v.0.hypot(v.1)).fold(0.0, f32::max) * 4.0 / N as f32;
            // верхи в музыке тише низов: выравниваем
            let db = 20.0 * most.max(1e-6).log10() + 26.0 * n as f32 / BANDS as f32;
            ((db + 62.0) / 56.0).clamp(0.0, 1.0)
        });
        let most = out.iter().copied().fold(0.0, f32::max);
        self.peak = (self.peak * 0.9985).max(most).max(0.32);
        out.iter_mut().for_each(|v| *v = (*v / self.peak).powf(2.2));
        out
    }
}

#[test]
fn reused_fft_matches_original_bits() {
    let rings: Vec<Vec<f32>> = (0..23).map(|j| (0..N).map(|n| {
        if j == 0 { 0.0 } else { (((n * 197 + j * 13) % 1009) as f32 - 504.0) / 504.0 }
    }).collect()).collect();
    for rate in [44100.0, 48000.0, 96000.0] {
        let mut reference = Original::new(rate);
        let mut fft = Fft::new(rate);
        let scratch = fft.scratch.as_ptr();
        for i in 0..512 {
            let at = if i == 1 { N - 1 } else { i * 37 % N };
            let ring = &rings[i % rings.len()];
            let expected = reference.bands(ring, at);
            let got = fft.bands(ring, at);
            assert_eq!(got.map(f32::to_bits), expected.map(f32::to_bits), "rate={rate}, step={i}");
            assert_eq!(fft.peak.to_bits(), reference.peak.to_bits(), "rate={rate}, step={i}");
            assert_eq!(fft.scratch.as_ptr(), scratch);
        }
    }
}
