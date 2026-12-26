//! Волны обоев для питомца. Обои рисует отдельный процесс, и на волне он устоит, только если знает её
//! с точностью до кадра: поэтому обои пишут своё время и курсор в общую память, а высоту волны каждый
//! считает сам по одной формуле. Чисел немного, и рваный кадр на глаз не виден: замок не нужен.
use super::ear::{Bands, Song, BANDS};
pub use super::scenes::ROWS;
use super::scenes::{Mouse, Row, TALL};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, RECT};
use windows::Win32::System::Memory::*;
use windows::Win32::System::SystemInformation::GetTickCount64;

#[cfg(not(test))]
const NAME: PCWSTR = w!("Local\\OstrovokSea");
/// У проверок своё море: рядом может работать настоящий островок.
#[cfg(test)]
const NAME: PCWSTR = w!("Local\\OstrovokSeaTest");
/// Сколько экранов и сколько последних щелчков на каждом помним.
const VIEWS: usize = 4;
const TAPS: usize = 2;
/// Обои рисуют волны хотя бы 40 раз в секунду. Молчат дольше: их не видно или они замерли.
const STALE: u32 = 300;

#[repr(C)]
struct Page {
    /// Когда писали, в миллисекундах от запуска Windows: часы у процессов общие.
    at: AtomicU32,
    /// Время волн.
    t: AtomicU32,
    /// Сколько экранов записано: остальные места пустые.
    many: AtomicU32,
    /// Играет ли музыка и что от неё дошло до каждой волны.
    song: AtomicU32,
    heard: [[AtomicU32; BANDS]; ROWS],
    views: [Slot; VIEWS],
}

#[repr(C)]
struct Slot {
    /// Угол экрана, по нему его и находят.
    corner: [AtomicI32; 2],
    /// Ширина в единицах сцены.
    wide: AtomicU32,
    /// Курсор: сглаженное место и насколько он над столом.
    hill: [AtomicU32; 3],
    taps: [[AtomicU32; 3]; TAPS],
}

pub struct Sea {
    file: HANDLE,
    page: MEMORY_MAPPED_VIEW_ADDRESS,
}

/// Море на одном экране в какой-то миг.
pub struct Water {
    t: f32,
    hill: (f32, f32, f32),
    taps: Vec<(f32, f32, f32)>,
    wide: f32,
    /// Музыка на каждой волне. Пусто: тишина.
    heard: Vec<Bands>,
}

fn clock() -> u32 {
    unsafe { GetTickCount64() as u32 }
}

fn put(to: &AtomicU32, v: f32) {
    to.store(v.to_bits(), Relaxed);
}

/// Число из чужой памяти: не число или что-то огромное сюда попасть не должно, но на веру не берём.
fn get(from: &AtomicU32) -> f32 {
    let v = f32::from_bits(from.load(Relaxed));
    if v.is_finite() { v.clamp(-1e7, 1e7) } else { 0.0 }
}

impl Sea {
    /// Сторона обоев.
    pub fn make() -> Option<Sea> {
        unsafe {
            let file = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size_of::<Page>() as u32, NAME).ok()?;
            Sea::map(file, FILE_MAP_WRITE)
        }
    }

    /// Сторона питомца. None: живых обоев нет.
    pub fn open() -> Option<Sea> {
        unsafe { Sea::map(OpenFileMappingW(FILE_MAP_READ.0, false, NAME).ok()?, FILE_MAP_READ) }
    }

    unsafe fn map(file: HANDLE, how: FILE_MAP) -> Option<Sea> {
        let page = MapViewOfFile(file, how, 0, 0, size_of::<Page>());
        if page.Value.is_null() {
            let _ = CloseHandle(file);
            return None;
        }
        Some(Sea { file, page })
    }

    fn page(&self) -> &Page {
        // память живёт, пока жив сам Sea, выровнена по странице и вся состоит из атомарных чисел
        unsafe { &*(self.page.Value as *const Page) }
    }

    /// Обои нарисовали кадр с волнами.
    pub fn tell(&self, t: f32, song: &Song, views: &mut dyn Iterator<Item = (&RECT, f32, &Mouse)>) {
        let (p, mut many) = (self.page(), 0);
        let on = song.on > 0.0;
        if on {
            for (n, row) in p.heard.iter().enumerate() {
                song.reaches(n).iter().zip(row).for_each(|(v, to)| put(to, *v));
            }
        }
        p.song.store(on as u32, Relaxed);
        for (slot, (at, wide, m)) in p.views.iter().zip(views) {
            many += 1;
            put(&slot.wide, wide);
            slot.corner[0].store(at.left, Relaxed);
            slot.corner[1].store(at.top, Relaxed);
            [m.sx.x, m.sy.x, m.here.x].iter().zip(&slot.hill).for_each(|(v, to)| put(to, *v));
            // щелчки идут по порядку: важны последние
            for (n, to) in slot.taps.iter().enumerate() {
                let (x, y, age) = m.taps.len().checked_sub(n + 1).map_or((0.0, 0.0, 9.0), |i| m.taps[i]);
                [x, y, age].iter().zip(to).for_each(|(v, to)| put(to, *v));
            }
        }
        put(&p.t, t);
        p.many.store(many, Relaxed);
        p.at.store(clock().max(1), Relaxed);
    }

    /// Море на экране с этим углом. None: волн сейчас нет.
    pub fn look(&self, corner: (i32, i32)) -> Option<Water> {
        let p = self.page();
        let (at, now) = (p.at.load(Relaxed), clock());
        let ago = now.wrapping_sub(at);
        if at == 0 || ago > STALE {
            return None;
        }
        let slot = p.views.iter().take(p.many.load(Relaxed) as usize).find(|s| (s.corner[0].load(Relaxed), s.corner[1].load(Relaxed)) == corner)?;
        // с последнего кадра обоев волны ушли чуть дальше
        let more = ago as f32 / 1000.0;
        let three = |a: &[AtomicU32; 3]| (get(&a[0]), get(&a[1]), get(&a[2]));
        let taps = slot.taps.iter().map(three).map(|(x, y, age)| (x, y, age + more)).filter(|t| (0.0..3.0).contains(&t.2)).collect();
        let heard = if p.song.load(Relaxed) == 0 { Vec::new() } else { p.heard.iter().map(|row| std::array::from_fn(|n| get(&row[n]).clamp(0.0, 1.0))).collect() };
        Some(Water { t: get(&p.t) + more, hill: three(&slot.hill), taps, wide: get(&slot.wide).max(1.0), heard })
    }
}

impl Drop for Sea {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.page);
            let _ = CloseHandle(self.file);
        }
    }
}

impl Water {
    /// Высота волны `n` и её уклон над точкой `x`; `tall`: высота экрана в тех же точках.
    pub fn wave(&self, n: usize, x: f32, tall: f32) -> (f32, f32) {
        let (k, n) = (tall / TALL, n.min(ROWS - 1));
        let row = Row::new(n);
        let up = |x: f32| self.heard.get(n).map_or(0.0, |b| row.lift(x / self.wide, b));
        let y = |x: f32| (row.y(x / k, self.t, self.hill, &self.taps) - up(x / k)) * k;
        (y(x), (y(x + 6.0) - y(x - 6.0)) / 12.0)
    }

    /// Высота волны `n` в штиль.
    pub fn calm(n: usize, tall: f32) -> f32 {
        Row::new(n.min(ROWS - 1)).base * tall / TALL
    }

    /// Без обоев, для проверок.
    #[cfg(test)]
    pub fn at(t: f32) -> Water {
        Water { t, hill: (0.0, 0.0, 0.0), taps: Vec::new(), wide: 1920.0, heard: Vec::new() }
    }
}

/// Насколько волна близко: от 0 у горизонта до 1 у берега.
pub fn near(n: usize) -> f32 {
    Row::new(n.min(ROWS - 1)).near
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared() {
        assert!(Sea::open().is_none_or(|s| s.look((0, 0)).is_none()));
        let (wall, at) = (Sea::make().unwrap(), RECT { left: 1920, top: -40, right: 3840, bottom: 1040 });
        let pet = Sea::open().unwrap();
        assert!(pet.look((1920, -40)).is_none(), "обои ещё не рисовали");
        let mut m = Mouse { taps: vec![(9.0, 9.0, 2.0), (500.0, 600.0, 0.5)], ..Default::default() };
        (m.sx.x, m.sy.x, m.here.x) = (700.0, 500.0, 1.0);
        let mut song = Song::default();
        wall.tell(77.0, &song, &mut std::iter::once((&at, 1920.0, &m)));
        let sea = pet.look((1920, -40)).unwrap();
        assert!((sea.t - 77.0).abs() < 0.3 && sea.hill == (700.0, 500.0, 1.0) && sea.taps.len() == 2, "{} {:?}", sea.t, sea.taps);
        assert!(pet.look((0, 0)).is_none(), "на другом экране волн не рисуют");
        // питомец считает ту же высоту, что и обои, и в точках своего экрана
        let taps: Vec<_> = sea.taps.clone();
        assert!((sea.wave(12, 640.0, 2160.0).0 - Row::new(12).y(320.0, sea.t, sea.hill, &taps) * 2.0).abs() < 0.01);
        // музыка поднимает волну под питомцем так же, как на обоях
        for n in 0..300 {
            song.step(1.0 / 60.0, true, &super::super::ear::demo(n as f32 / 60.0));
        }
        wall.tell(77.0, &song, &mut std::iter::once((&at, 1920.0, &m)));
        let loud = pet.look((1920, -40)).unwrap();
        let up = |n: usize| Row::new(n).lift(0.5, &song.reaches(n));
        assert!((0..ROWS).any(|n| up(n) > 25.0), "бас посередине");
        for n in [3, 12, 20] {
            assert!((loud.wave(n, 960.0, 1080.0).0 + up(n) - Row::new(n).y(960.0, loud.t, loud.hill, &loud.taps)).abs() < 0.01);
        }
        // не число из памяти до питомца не доходит
        put(&wall.page().views[0].hill[0], f32::NAN);
        assert_eq!(pet.look((1920, -40)).unwrap().hill.0, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(STALE as u64 + 60));
        assert!(pet.look((1920, -40)).is_none(), "обои замерли");
    }
}
