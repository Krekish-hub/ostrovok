//! Слух живых обоев: что сейчас играет на компьютере, по высотам от баса к верхам. Слушаем то, что идёт в колонки,
//! а не микрофон. Звук никуда не пишется: из каждого кусочка остаются только тридцать два числа.
//! Пока музыка не играет или обоев не видно, поток спит, а звуковая карта отпущена: занятая, она не дала бы компьютеру уснуть.
use crate::paint::Glide;
use crate::sys::Flag;
use std::f32::consts::TAU;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

pub const BANDS: usize = 32;
pub type Bands = [f32; BANDS];
/// Сколько последних мгновений помним: по одному на каждую линию моря.
pub const PAST: usize = super::scenes::ROWS;
/// Столько отсчётов разбираем за раз: 43 мс при 48 кГц.
const N: usize = 2048;
/// Как часто волна звука переходит на следующую линию.
const TICK: f32 = 0.034;

/// Слушать ли сейчас.
pub static WANTED: Flag = Flag::new();
static HEARD: Mutex<Bands> = Mutex::new([0.0; BANDS]);

/// Поток слуха. Нет звуковой карты или она занята целиком: молчит и пробует снова.
pub fn listen() {
    loop {
        WANTED.wait(None);
        let _ = unsafe { hear() };
        *HEARD.lock().unwrap() = [0.0; BANDS];
        if WANTED.get() {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

// Каждый успешный вызов, включая S_FALSE, завершаем на том же потоке.
struct ComGuard(std::marker::PhantomData<std::rc::Rc<()>>);

impl ComGuard {
    fn mta() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

unsafe fn hear() -> Result<()> {
    let _com = ComGuard::mta()?;
    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let name = || -> Result<String> {
        let id = all.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok(text)
    };
    let own = name()?;
    let client: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
    let how = client.GetMixFormat()?;
    let (rate, many, bits) = ((*how).nSamplesPerSec as f32, (*how).nChannels as usize, (*how).wBitsPerSample);
    let begun = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, how, None);
    CoTaskMemFree(Some(how as *const _));
    begun?;
    // общий звук Windows всегда смешивает дробными числами по 32 бита
    if bits != 32 || many == 0 {
        return Err(E_FAIL.into());
    }
    let taken: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    let (mut last, mut at, mut fft) = (vec![0.0f32; N], 0usize, Fft::new(rate));
    let (mut looked, mut loud) = (Instant::now(), Instant::now());
    while WANTED.get() {
        let mut new = false;
        while taken.GetNextPacketSize()? > 0 {
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
            taken.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
            let hush = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
            for n in 0..count as usize {
                last[at] = if hush { 0.0 } else { std::slice::from_raw_parts((data as *const f32).add(n * many), many).iter().sum::<f32>() / many as f32 };
                at = (at + 1) % N;
            }
            taken.ReleaseBuffer(count)?;
            new = true;
        }
        if new {
            loud = Instant::now();
            let now = fft.bands(&last, at);
            *HEARD.lock().unwrap() = now;
        } else if loud.elapsed() > Duration::from_millis(120) {
            // никто не играет: Windows в это время не присылает ничего
            last.fill(0.0);
            *HEARD.lock().unwrap() = [0.0; BANDS];
        }
        if looked.elapsed() > Duration::from_secs(2) {
            looked = Instant::now();
            // звук увели в другие наушники
            if name()? != own {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    client.Stop()
}

/// Разбор звука по высотам.
struct Fft {
    /// Плавные края кусочка, иначе разрыв на стыке слышался бы как шум.
    edge: Vec<f32>,
    /// Повороты для быстрого преобразования.
    turn: Vec<(f32, f32)>,
    /// С какого по какой отсчёт частоты относится полоса.
    cut: [(usize, usize); BANDS],
    /// Самое громкое за последнее время: тихая музыка видна так же, как громкая.
    peak: f32,
    scratch: Vec<(f32, f32)>,
    reverse: Vec<usize>,
}

impl Fft {
    fn new(rate: f32) -> Fft {
        // на слух ровно то, что ровно по октавам
        let hz = |n: usize| 42.0 * (13000.0f32 / 42.0).powf(n as f32 / BANDS as f32);
        let bin = |n: usize| hz(n) * N as f32 / rate;
        let cut = std::array::from_fn(|n| {
            let from = (bin(n).round() as usize).clamp(1, N / 2 - 1);
            (from, (bin(n + 1).round() as usize).clamp(from + 1, N / 2))
        });
        Fft {
            edge: (0..N).map(|n| 0.5 - 0.5 * (TAU * n as f32 / N as f32).cos()).collect(),
            turn: (0..N / 2).map(|n| (TAU * n as f32 / N as f32).sin_cos()).map(|(s, c)| (c, -s)).collect(),
            cut,
            peak: 0.5,
            scratch: vec![(0.0, 0.0); N],
            reverse: (0..N).map(|n| n.reverse_bits() >> (usize::BITS - N.trailing_zeros())).collect(),
        }
    }

    /// Сила каждой полосы от 0 до 1. `at`: где в кольце самый старый отсчёт.
    fn bands(&mut self, ring: &[f32], at: usize) -> Bands {
        let z = &mut self.scratch;
        for (v, &i) in z.iter_mut().zip(&self.reverse) {
            *v = (ring[(at + i) % N] * self.edge[i], 0.0);
        }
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

/// Музыка глазами обоев: плавные полосы, их недавнее прошлое и удары.
pub struct Song {
    /// Насколько обои сейчас ей подчиняются, от 0 до 1.
    pub on: f32,
    ease: Glide,
    pub bands: Bands,
    /// Полосы в прошлые мгновения, первое самое свежее.
    pub past: [Bands; PAST],
    /// Сколько прошло от последнего мгновения до следующего, от 0 до 1.
    pub part: f32,
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    /// Вспыхивает на ударе и гаснет.
    pub kick: f32,
    /// Номер удара: сцена видит новый по тому, что он вырос.
    pub hits: u32,
    /// Обычный уровень баса: удар это то, что заметно громче его.
    usual: f32,
    was: f32,
    since: f32,
}

impl Default for Song {
    fn default() -> Song {
        Song { on: 0.0, ease: Glide::default(), bands: [0.0; BANDS], past: [[0.0; BANDS]; PAST], part: 0.0, low: 0.0, mid: 0.0, high: 0.0, kick: 0.0, hits: 0, usual: 0.0, was: 0.0, since: 9.0 }
    }
}

impl Song {
    /// Что слышно сейчас: от потока слуха.
    pub fn heard() -> Bands {
        *HEARD.lock().unwrap()
    }

    /// Шаг времени. true, пока музыка ещё движет обоями.
    pub fn step(&mut self, dt: f32, on: bool, new: &Bands) -> bool {
        let live = self.ease.go(on as u8 as f32, dt, if on { 4.0 } else { 2.2 });
        self.on = self.ease.x.clamp(0.0, 1.0);
        if !on && !live {
            if self.on == 0.0 && self.past[0] != [0.0; BANDS] {
                *self = Song { hits: self.hits, ..Song::default() };
            }
            return false;
        }
        for (v, to) in self.bands.iter_mut().zip(new) {
            // вверх быстро, вниз мягко
            let to = if on { *to } else { 0.0 };
            *v += (to - *v) * (1.0 - (-dt * if to > *v { 30.0 } else { 7.0 }).exp());
        }
        let mean = |b: &[f32]| b.iter().sum::<f32>() / b.len() as f32;
        (self.low, self.mid, self.high) = (mean(&self.bands[..6]), mean(&self.bands[6..20]), mean(&self.bands[20..]));
        let bass = mean(&new[..5]);
        self.since += dt;
        self.kick *= (-dt * 5.5).exp();
        // гул ударом не считаем: бас должен ещё и расти прямо сейчас
        let up = bass - std::mem::replace(&mut self.was, bass);
        if on && up > 0.03 && bass > self.usual + 0.14 && self.since > 0.17 {
            (self.since, self.kick, self.hits) = (0.0, ((bass - self.usual) * 2.2).clamp(0.45, 1.0), self.hits + 1);
        }
        self.usual += (bass - self.usual) * (1.0 - (-dt * 5.0).exp());
        self.part += dt / TICK;
        while self.part >= 1.0 {
            self.part -= 1.0;
            self.past.copy_within(..PAST - 1, 1);
            self.past[0] = self.bands;
        }
        true
    }

    /// Звук, который дошёл до линии моря `n`: у берега самый свежий, у горизонта то, что было раньше.
    pub fn reaches(&self, n: usize) -> Bands {
        let i = PAST - 1 - n.min(PAST - 1);
        let next = if i == 0 { &self.bands } else { &self.past[i - 1] };
        std::array::from_fn(|k| (self.past[i][k] + (next[k] - self.past[i][k]) * self.part) * self.on)
    }

    /// Сила в месте `u` от баса (0) к верхам (1), плавно между полосами.
    pub fn at(&self, u: f32) -> f32 {
        between(&self.bands, u) * self.on
    }
}

/// Полосы, соединённые плавной линией.
pub fn between(b: &Bands, u: f32) -> f32 {
    let x = (u.clamp(0.0, 1.0) * BANDS as f32 - 0.5).clamp(0.0, BANDS as f32 - 1.0);
    let n = (x as usize).min(BANDS - 2);
    let k = x - n as f32;
    b[n] + (b[n + 1] - b[n]) * k * k * (3.0 - 2.0 * k)
}

/// Придуманная музыка для проверок и картинок: бочка, тарелки и бегущая мелодия.
#[cfg(any(test, debug_assertions))]
pub fn demo(t: f32) -> Bands {
    let beat = |every: f32, shift: f32, fall: f32| (-(t + shift).rem_euclid(every) * fall).exp();
    let tune = 9.0 + 7.0 * (t * 0.9).sin() + 3.0 * (t * 2.3).sin();
    std::array::from_fn(|n| {
        let x = n as f32;
        let hill = |at: f32, wide: f32| (-((x - at) / wide).powi(2)).exp();
        let v = beat(0.5, 0.0, 7.0) * hill(1.5, 3.4) + 0.62 * hill(tune, 2.6) + 0.45 * hill(tune + 7.0, 1.8) + 0.6 * beat(1.0, 0.5, 6.0) * hill(17.0, 6.0) + 0.5 * beat(0.25, 0.0, 12.0) * hill(28.0, 4.5);
        (v + 0.05 * (x * 1.7 + t * 9.0).sin().abs()).clamp(0.0, 1.0)
    })
}

#[cfg(test)]
#[path = "ear_checks.rs"]
mod ear_checks;

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, loud: f32) -> Bands {
        let ring: Vec<f32> = (0..N).map(|n| loud * (TAU * hz * n as f32 / 48000.0 + 1.3).sin()).collect();
        Fft::new(48000.0).bands(&ring, 0)
    }

    #[test]
    fn hears_heights() {
        let top = |b: Bands| b.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        let all = [60.0, 250.0, 1000.0, 4000.0, 11000.0].map(|hz| top(tone(hz, 0.5)));
        assert!(all.windows(2).all(|w| w[0] < w[1]) && all[0] < 4 && all[4] > 26, "{all:?}");
        // одна нота не поднимает всё сразу, а тишина это тишина
        let one = tone(1000.0, 0.5);
        assert!(one.iter().filter(|v| **v > 0.5).count() <= 3, "{one:?}");
        assert_eq!(tone(1000.0, 0.0), [0.0; BANDS]);
        // тихая музыка видна, но шорох не раздувается в музыку
        assert!(tone(1000.0, 0.03).iter().any(|v| *v > 0.4) && tone(1000.0, 0.0005).iter().all(|v| *v < 0.25));
        // где начинается кольцо, неважно
        let ring: Vec<f32> = (0..N).map(|n| 0.5 * (TAU * 32.0 * n as f32 / N as f32).sin()).collect();
        let (a, b) = (Fft::new(48000.0).bands(&ring, 0), Fft::new(48000.0).bands(&ring, 777));
        assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.02));
    }

    /// Настоящая звуковая карта: играем секунду едва слышного тона и смотрим, услышали ли его.
    /// В кольце остаются только силы полос, самого звука проверка не хранит.
    #[test]
    #[ignore]
    fn hears_real() {
        std::thread::spawn(listen);
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let c: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().Activate(CLSCTX_ALL, None).unwrap();
            let how = c.GetMixFormat().unwrap();
            let (rate, many) = ((*how).nSamplesPerSec as usize, (*how).nChannels as usize);
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 20_000_000, 0, how, None).unwrap();
            let out: IAudioRenderClient = c.GetService().unwrap();
            let n = rate * 3 / 2;
            let to = std::slice::from_raw_parts_mut(out.GetBuffer(n as u32).unwrap() as *mut f32, n * many);
            to.iter_mut().enumerate().for_each(|(i, v)| *v = 0.004 * (TAU * 1000.0 * (i / many) as f32 / rate as f32).sin());
            out.ReleaseBuffer(n as u32, 0).unwrap();
            std::thread::sleep(Duration::from_millis(400));
            c.Start().unwrap();
            std::thread::sleep(Duration::from_millis(1600));
            c.Stop().unwrap();
        });
        WANTED.set(true);
        let (mut best, from) = ([0.0f32; BANDS], Instant::now());
        while from.elapsed() < Duration::from_secs(2) {
            Song::heard().iter().zip(&mut best).for_each(|(v, b)| *b = b.max(*v));
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("полосы: {:?}", best.map(|v| (v * 100.0) as u32));
        assert!(best[16..20].iter().any(|v| *v > 0.2), "тон в 1000 Гц не услышали");
        // отпустили карту
        WANTED.set(false);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(Song::heard(), [0.0; BANDS]);
    }

    #[test]
    fn beats() {
        let (mut s, dt) = (Song::default(), 1.0 / 60.0);
        for n in 0..600 {
            assert!(s.step(dt, true, &demo(n as f32 * dt)));
        }
        // десять секунд по два удара
        assert!((18..=22).contains(&s.hits), "{}", s.hits);
        assert!(s.on > 0.99 && s.past[PAST - 1] != [0.0; BANDS]);
        // музыка кончилась: всё плавно улеглось и больше не просит кадров
        let n = (0..600).take_while(|_| s.step(dt, false, &[0.0; BANDS])).count();
        assert!((60..420).contains(&n), "{n}");
        assert!(!s.step(dt, false, &[0.0; BANDS]) && s.on == 0.0 && s.kick == 0.0 && s.low == 0.0);
        // ровный гул ударами не считаем
        let mut s = Song::default();
        for _ in 0..600 {
            s.step(dt, true, &[0.7; BANDS]);
        }
        assert!(s.hits <= 1, "{}", s.hits);
    }
}
