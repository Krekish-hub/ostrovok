//! Видеокарта любой марки: загрузка, температура, память и вентилятор, как их знает сама Windows.
//! Отсюда же их берёт диспетчер задач. Своего драйвера, прав администратора и библиотек AMD или Intel не нужно.
//! У NVIDIA свой путь, через её библиотеку, см. `sensors.rs`.
//!
//! Температуру и обороты драйвер сообщает не всегда, и тогда Windows отдаёт нули: такого не показываем.
use serde_json::{json, Value};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::LUID;

/// Своей памяти меньше: это кусочек обычной, который отрезала себе встроенная карта. Он всегда почти полон и ни о чём не говорит.
const OWN: u64 = 1 << 30;
/// Больше узлов у карты не бывает, а число пришло от драйвера.
const NODES: u32 = 64;
/// Загрузку считаем не меньше чем за столько: иначе вместо неё шум.
const SPAN: Duration = Duration::from_millis(120);

pub struct Card {
    handle: u32,
    luid: LUID,
    /// Своя память, байт.
    own: u64,
    nodes: u32,
    parts: u32,
    /// Сколько каждый узел работал к этому времени, по 100 нс.
    was: (Instant, Vec<i64>),
}

/// Структура для Windows с запасом: в новых версиях она бывает длиннее, а пишет туда ядро.
#[repr(C)]
struct Roomy {
    own: D3DKMT_QUERYSTATISTICS,
    more: [u64; 64],
}

fn stats(luid: LUID, kind: D3DKMT_QUERYSTATISTICS_TYPE, what: D3DKMT_QUERYSTATISTICS_0) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = Roomy { own: D3DKMT_QUERYSTATISTICS { Type: kind, AdapterLuid: luid, Anonymous: what, ..Default::default() }, more: [0; 64] };
    let ok = unsafe { D3DKMTQueryStatistics(&raw mut q.own) }.is_ok();
    std::hint::black_box(&q.more);
    ok.then_some(q.own.QueryResult)
}

/// Спросить у карты. `T` обязан совпадать с описанием в d3dkmthk.h.
fn ask<T: Copy>(handle: u32, kind: KMTQUERYADAPTERINFOTYPE, mut v: T) -> Option<T> {
    let mut q = D3DKMT_QUERYADAPTERINFO { hAdapter: handle, Type: kind, pPrivateDriverData: &raw mut v as *mut c_void, PrivateDriverDataSize: size_of::<T>() as u32 };
    unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok().then_some(v)
}

/// Настоящая видеокарта: рисует сама, не программная, не из виртуальной машины и не блок для нейросетей.
fn real(kind: u32) -> bool {
    const RENDER: u32 = 1;
    const SOFT: u32 = 1 << 2;
    const INDIRECT: u32 = 1 << 6;
    const VIRTUAL: u32 = 1 << 7;
    const COMPUTE: u32 = 1 << 11;
    kind & RENDER != 0 && kind & (SOFT | INDIRECT | VIRTUAL | COMPUTE) == 0
}

/// Температура приходит в десятых долях. Ниже десяти градусов в корпусе не бывает: это «не знаю».
fn degrees(tenths: u32) -> Option<u32> {
    (100..=1300).contains(&tenths).then(|| (tenths + 5) / 10)
}

/// Сколько от полных оборотов. Полные не известны: сказать нечего. Стоит, а полные известны: вентилятор отдыхает.
fn turns(now: u32, most: u32) -> Option<u32> {
    (500..=20_000).contains(&most).then(|| (now * 100 / most).min(100)).filter(|_| now <= most * 2)
}

fn share(used: u64, own: u64) -> Option<u64> {
    (own >= OWN && used > 0).then(|| ((used as u128 * 100 + own as u128 / 2) / own as u128).min(100) as u64)
}

/// Загрузка карты это её самый занятый узел, а не среднее: так же считает диспетчер задач.
fn load(was: &[i64], now: &[i64], passed: Duration) -> Option<u32> {
    let all = passed.as_nanos() as f64 / 100.0;
    let most = was.iter().zip(now).map(|(a, b)| b.saturating_sub(*a).max(0)).max()?;
    (all > 0.0).then(|| (most as f64 * 100.0 / all).round().min(100.0) as u32)
}

/// Карт бывает две: встроенная и отдельная. Показываем отдельную, у неё своя память.
fn best(own: &[u64]) -> Option<usize> {
    (0..own.len()).rev().max_by_key(|n| own[*n])
}

impl Card {
    /// Лучшая из видеокарт компьютера.
    pub fn new() -> Option<Card> {
        let mut e = D3DKMT_ENUMADAPTERS2::default();
        let mut list = Vec::new();
        unsafe {
            // сначала сколько их, потом какие. Между вопросами карта могла и появиться
            D3DKMTEnumAdapters2(&mut e).is_ok().then_some(())?;
            list.resize(e.NumAdapters as usize + 4, D3DKMT_ADAPTERINFO::default());
            e = D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
            D3DKMTEnumAdapters2(&mut e).is_ok().then_some(())?;
        }
        list.truncate(e.NumAdapters as usize);
        // каждую Windows открыла для нас, и закрыть надо каждую
        let mut all: Vec<Card> = list.iter().map(|a| Card { handle: a.hAdapter, luid: a.AdapterLuid, own: 0, nodes: 0, parts: 0, was: (Instant::now(), Vec::new()) }).collect();
        all.retain_mut(|c| {
            let kind = ask(c.handle, KMTQAITYPE_ADAPTERTYPE, 0u32).unwrap_or(0);
            let Some(about) = stats(c.luid, D3DKMT_QUERYSTATISTICS_ADAPTER, Default::default()).filter(|_| real(kind)) else { return false };
            let about = unsafe { about.AdapterInformation };
            (c.nodes, c.parts) = (about.NodeCount.min(NODES), about.NbSegments.min(NODES));
            c.own = ask(c.handle, KMTQAITYPE_GETSEGMENTSIZE, D3DKMT_SEGMENTSIZEINFO::default()).map_or(0, |s| s.DedicatedVideoMemorySize);
            true
        });
        let n = best(&all.iter().map(|c| c.own).collect::<Vec<_>>())?;
        let mut card = all.swap_remove(n);
        card.was = (Instant::now(), card.nodes());
        Some(card)
    }

    fn nodes(&self) -> Vec<i64> {
        let one = |n| stats(self.luid, D3DKMT_QUERYSTATISTICS_NODE, D3DKMT_QUERYSTATISTICS_0 { QueryNode: D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: n } });
        (0..self.nodes).map(|n| one(n).map_or(0, |r| unsafe { r.NodeInformation.GlobalInformation.RunningTime })).collect()
    }

    /// Сколько занято своей памяти, байт.
    fn used(&self) -> u64 {
        let one = |n| stats(self.luid, D3DKMT_QUERYSTATISTICS_SEGMENT, D3DKMT_QUERYSTATISTICS_0 { QuerySegment: D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: n } });
        // окно в обычную память не считаем
        (0..self.parts).filter_map(one).map(|r| unsafe { r.SegmentInformation }).filter(|s| s.Aperture == 0).map(|s| s.BytesResident).sum()
    }

    fn perf(&self) -> D3DKMT_ADAPTER_PERFDATA {
        ask(self.handle, KMTQAITYPE_ADAPTERPERFDATA, Default::default()).unwrap_or_default()
    }

    fn most(&self) -> D3DKMT_ADAPTER_PERFDATACAPS {
        ask(self.handle, KMTQAITYPE_ADAPTERPERFDATA_CAPS, Default::default()).unwrap_or_default()
    }

    pub fn temp(&self) -> Option<u32> {
        degrees(self.perf().Temperature)
    }

    pub fn read(&mut self) -> Value {
        // первый раз спрашивают сразу, как открыли
        std::thread::sleep(SPAN.saturating_sub(self.was.0.elapsed()));
        let now = (Instant::now(), self.nodes());
        let old = std::mem::replace(&mut self.was, now);
        let (perf, most) = (self.perf(), self.most());
        json!({
            "temp": degrees(perf.Temperature),
            "fan": turns(perf.FanRPM, most.MaxFanRPM),
            "gpu": load(&old.1, &self.was.1, self.was.0 - old.0),
            "vram": share(self.used(), self.own),
        })
    }

    /// Для отчёта: что Windows отдала на самом деле. По этому видно, чего не сообщает драйвер.
    pub fn probe(&self) -> String {
        let (p, m) = (self.perf(), self.most());
        format!("узлов {}, своей памяти {} МБ, занято {} МБ, температура {}/{}, обороты {}/{}", self.nodes, self.own >> 20, self.used() >> 20, p.Temperature, m.TemperatureMax, p.FanRPM, m.MaxFanRPM)
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.handle }) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Размеры из d3dkmthk.h: другой размер, и ядро прочло бы номер узла не там.
    #[test]
    fn sizes() {
        assert_eq!((size_of::<D3DKMT_QUERYSTATISTICS>(), std::mem::offset_of!(D3DKMT_QUERYSTATISTICS, QueryResult)), (0x328, 0x18));
        assert_eq!((size_of::<D3DKMT_ADAPTER_PERFDATA>(), size_of::<D3DKMT_ADAPTER_PERFDATACAPS>(), size_of::<D3DKMT_SEGMENTSIZEINFO>()), (64, 40, 24));
    }

    #[test]
    fn kinds() {
        // отдельная, встроенная в ноутбуке, программная, экран по сети, виртуальная машина, блок для нейросетей, экран без видеокарты
        assert_eq!([0b1_0011, 0b10_0011, 0b111, 0b100_0011, 0b1000_0001, 0b1000_0000_0001, 0b10].map(real), [true, true, false, false, false, false, false]);
    }

    #[test]
    fn sober() {
        assert_eq!([0, 45, 100, 456, 1300, 9999, u32::MAX].map(degrees), [None, None, Some(10), Some(46), Some(130), None, None]);
        assert_eq!([(0, 0), (1500, 0), (0, 3000), (1500, 3000), (3100, 3000), (90000, 3000), (5, 100)].map(|(n, m)| turns(n, m)), [None, None, Some(0), Some(50), Some(100), None, None]);
        let gb = 1u64 << 30;
        assert_eq!([(gb, 8 * gb), (4 * gb, 8 * gb), (9 * gb, 8 * gb), (0, 8 * gb), (120 << 20, 128 << 20)].map(|(u, o)| share(u, o)), [Some(13), Some(50), Some(100), None, None]);
    }

    #[test]
    fn busiest() {
        let s = Duration::from_secs(1);
        // секунда это десять миллионов по 100 нс: занят наполовину второй узел, это и есть загрузка
        assert_eq!(load(&[0, 100, 7], &[1_000_000, 5_000_100, 7], s), Some(50));
        assert_eq!(load(&[0], &[99_000_000], s), Some(100));
        // драйвер перезапустился, и счёт пошёл заново; узлов нет; времени не прошло
        assert_eq!((load(&[500], &[3], s), load(&[], &[], s), load(&[1], &[2], Duration::ZERO)), (Some(0), None, None));
    }

    #[test]
    fn which() {
        assert_eq!((best(&[128, 8000, 500]), best(&[0, 0]), best(&[])), (Some(1), Some(0), None));
    }

    /// Настоящий компьютер: что бы ни ответила Windows, числа в своих пределах, а без видеокарты просто пусто.
    /// Сами числа: `cargo test card::tests::here -- --nocapture`.
    #[test]
    fn here() {
        let Some(mut c) = Card::new() else { return };
        println!("{}", c.probe());
        for _ in 0..2 {
            let v = c.read();
            println!("{v}");
            assert!(["fan", "gpu", "vram"].iter().all(|k| v[*k].is_null() || v[*k].as_u64().unwrap() <= 100), "{v}");
        }
        assert!(!c.probe().is_empty());
    }
}
