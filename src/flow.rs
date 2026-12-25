//! Скорость сети для кружка. Берём у Windows счётчики сетевых карт: сколько байт прошло, а куда и что именно, в них нет.
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};

/// Прежний замер старше этого уже не о нынешней скорости.
const OLD: Duration = Duration::from_secs(5);

/// Сетевая карта и сколько байт через неё прошло с её включения.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Card {
    id: u64,
    pub down: u64,
    pub up: u64,
}

/// Только настоящие карты: виртуальные (VPN, Hyper-V) посчитали бы то же самое второй раз.
pub fn cards() -> Vec<Card> {
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIfTable2(&mut t).0 != 0 {
            return Vec::new();
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let all = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0).map(|r| Card { id: r.InterfaceLuid.Value, down: r.InOctets, up: r.OutOctets }).collect();
        FreeMibTable(t as _);
        all
    }
}

/// Мегабайты в секунду, до сотых. Карта, которой в прошлый раз не было, приносит с собой всё, что накопила: её пропускаем.
fn rate(was: &[Card], now: &[Card], secs: f64) -> [f64; 2] {
    let pairs = || now.iter().filter_map(|n| was.iter().find(|w| w.id == n.id).map(|w| (w, n)));
    let sum = |f: fn(&Card) -> u64| pairs().map(|(w, n)| f(n).saturating_sub(f(w))).sum::<u64>();
    [sum(|c| c.down), sum(|c| c.up)].map(|b| (b as f64 / 1_048_576.0 / secs.max(0.05) * 100.0).round() / 100.0)
}

#[derive(Default)]
pub struct Flow(Option<(Instant, Vec<Card>)>);

impl Flow {
    /// Загрузка и отдача. None: настоящих сетевых карт нет.
    pub fn read(&mut self) -> Option<[f64; 2]> {
        if self.0.as_ref().is_none_or(|w| w.0.elapsed() > OLD) {
            self.0 = Some((Instant::now(), cards()));
            std::thread::sleep(Duration::from_millis(300));
        }
        let (at, now) = (Instant::now(), cards());
        let (from, was) = self.0.replace((at, now.clone()))?;
        (!now.is_empty()).then(|| rate(&was, &now, (at - from).as_secs_f64()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_048_576;

    fn card(id: u64, down: u64, up: u64) -> Card {
        Card { id, down, up }
    }

    #[test]
    fn rates() {
        assert_eq!(rate(&[card(1, 0, MB), card(2, 5, 5)], &[card(1, 6 * MB, 2 * MB), card(2, 5, 5)], 2.0), [3.0, 0.5]);
        // вставили вторую карту; первую выключили и включили, её счёт начался заново
        assert_eq!(rate(&[card(1, 9 * MB, 0)], &[card(1, MB, 0), card(7, 800 * MB, 3)], 1.0), [0.0, 0.0]);
        assert_eq!(rate(&[], &[], 0.0), [0.0, 0.0]);
        assert_eq!(rate(&[card(1, 0, 0)], &[card(1, 7000, 0)], 1.0), [0.01, 0.0]);
    }

    /// На настоящей системе: счётчики есть, назад не идут, скорость похожа на правду.
    #[test]
    fn real() {
        let (was, now) = (cards(), cards());
        for n in &now {
            assert_eq!(now.iter().filter(|c| c.id == n.id).count(), 1, "карта одна, и строка одна");
            assert!(was.iter().find(|w| w.id == n.id).is_none_or(|w| w.down <= n.down && w.up <= n.up));
        }
        let mut flow = Flow::default();
        for _ in 0..2 {
            assert_eq!(flow.read().is_some(), !now.is_empty());
        }
        assert!(flow.read().is_none_or(|v| v.iter().all(|v| (0.0..100_000.0).contains(v))));
    }
}
