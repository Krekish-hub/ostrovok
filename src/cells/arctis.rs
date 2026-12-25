//! SteelSeries Arctis: один короткий вопрос, у каждого поколения свой.
//! Описания: battery-hub и qu1ncky/BatteryTray (MIT), разбор Arctis 9 (qsypoq.github.io).
//! Команды сохранения (09, 90) и настройки не шлём никогда.
use super::hid::{talk, title, Face};
use super::{seldom, Cell, Kind, State};
use std::time::Duration;

struct Model {
    pids: &'static [u16],
    /// Страница и назначение канала; ноль: любой служебный.
    face: (u16, u16),
    part: u8,
    ask: &'static [u8],
    read: fn(&[u8]) -> Option<State>,
    /// Как редко спрашивать, минут: у Nova 5 от вопросов трещит звук.
    rest: (u64, u64),
}

const NOVA: (u16, u16) = (0xFFC0, 1);
const LIST: &[Model] = &[
    Model { pids: &[0x12B3, 0x12B6, 0x12D7, 0x12D5], face: (0xFF43, 0x0202), part: 3, ask: &[6, 0x12], read: one, rest: (0, 0) },
    Model { pids: &[0x1260, 0x12AD], face: (0xFF43, 0x0202), part: 5, ask: &[6, 0x18], read: seven, rest: (0, 0) },
    Model { pids: &[0x12C2, 0x12C4], face: (0, 0), part: 0, ask: &[0, 0x20], read: nine, rest: (0, 0) },
    Model { pids: &[0x220E, 0x2212, 0x2216, 0x2236, 0x2202, 0x2206, 0x220A, 0x223A, 0x227A, 0x22A4], face: NOVA, part: 3, ask: &[0, 0xB0], read: steps, rest: (0, 0) },
    Model { pids: &[0x22A1, 0x227E, 0x2258, 0x229E, 0x22AD, 0x22A9, 0x22A5, 0x22A7, 0x2298, 0x22AB], face: NOVA, part: 3, ask: &[0, 0xB0], read: nova7, rest: (0, 0) },
    Model { pids: &[0x2232, 0x2253, 0x2255, 0x2264, 0x2269, 0x226D], face: NOVA, part: 3, ask: &[0, 0xB0], read: nova5, rest: (15, 5) },
    Model { pids: &[0x12E0, 0x12E5, 0x225D], face: NOVA, part: 4, ask: &[6, 0xB0], read: pro, rest: (0, 0) },
    Model { pids: &[0x2244, 0x2246, 0x2249, 0x2270, 0x2290], face: NOVA, part: 3, ask: &[1, 0xB0], read: omni, rest: (0, 0) },
    Model { pids: &[0x230A], face: NOVA, part: 3, ask: &[0, 0xB0], read: buds, rest: (0, 0) },
];

/// Arctis 1, 7X, 7P. О зарядке они не говорят.
fn one(g: &[u8]) -> Option<State> {
    g.starts_with(&[6, 0x12]).then(|| if g[2] == 1 { State::Off } else { State::Level(g[3], false) })
}

fn seven(g: &[u8]) -> Option<State> {
    g.starts_with(&[6, 0x18]).then(|| State::Level(g[2], false))
}

fn nine(g: &[u8]) -> Option<State> {
    match (g[1], g[2]) {
        (0xAA, 1) => Some(State::Level((g[4].saturating_sub(0x64) as u32 * 100 / 0x36).clamp(1, 100) as u8, g[5] == 1)),
        (0x55, _) | (0xAA, 3) => Some(State::Off),
        _ => None,
    }
}

/// Пять ступеней: пустая ещё не значит ноль.
fn step(v: u8) -> u8 {
    (v.min(4) * 25).max(5)
}

fn on(g: &[u8], level: u8, charging: bool) -> Option<State> {
    (g[1] == 0xB0).then(|| if g[2] == 3 { State::Level(level, charging) } else { State::Off })
}

/// Arctis 7+ и первые Nova 7.
fn steps(g: &[u8]) -> Option<State> {
    on(g, step(g[3]), g[4] == 1)
}

fn nova7(g: &[u8]) -> Option<State> {
    on(g, g[3], g[4] == 1)
}

fn nova5(g: &[u8]) -> Option<State> {
    on(g, g[4], g[5] == 1)
}

/// Nova Pro Wireless: восемь ступеней.
fn pro(g: &[u8]) -> Option<State> {
    g.starts_with(&[6, 0xB0]).then(|| if g[15] == 1 { State::Off } else { State::Level((g[6].min(8) as u32 * 100 / 8).max(5) as u8, g[15] == 2) })
}

/// Nova Elite и Nova Pro Omni.
fn omni(g: &[u8]) -> Option<State> {
    g.starts_with(&[1, 0xB0]).then(|| if g[14] != 8 || g[15] == 1 { State::Off } else { State::Level(g[6], g[15] == 2) })
}

/// GameBuds: показываем тот наушник, что сядет раньше.
fn buds(g: &[u8]) -> Option<State> {
    (g[1] == 0xB0).then(|| {
        let out = [(g[4], g[6]), (g[5], g[7])].into_iter().filter(|b| b.0 == 3).map(|b| b.1).min();
        out.map_or(State::Off, |v| State::Level(v, false))
    })
}

fn state(f: &Face, m: &Model) -> Option<State> {
    let port = talk(&f.path)?;
    if m.ask == [6, 0x18] {
        // выключенные Arctis 7 отдают прошлый заряд, поэтому сначала спрашиваем, на связи ли они
        if port.query(f, &[6, 0x14], 500, |g| g.starts_with(&[6, 0x14]).then(|| g[2] == 3)) != Some(true) {
            return Some(State::Off);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    port.query(f, m.ask, 700, m.read)
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter(|f| f.vid == 0x1038 && f.page >= 0xFF00 && f.output > 0).filter_map(|f| {
        let m = LIST.iter().find(|m| m.pids.contains(&f.pid) && f.part == Some(m.part) && (m.face == (0, 0) || m.face == (f.page, f.usage)))?;
        let state = seldom(&f.path, m.rest, || Some(state(f, m).unwrap_or(State::Asleep)));
        Some(Cell { kind: Kind::Phones, name: title(&f.path).unwrap_or_default(), state })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn answers() {
        // настоящий ответ Nova Pro Omni, 48 %
        assert_eq!(omni(&hex("01 B0 00 00 04 01 30 3C 08 01 00 0A 05 00 08 08 03")), Some(State::Level(48, false)));
        assert_eq!((one(&hex("06 12 03 57")), one(&hex("06 12 01 57"))), (Some(State::Level(87, false)), Some(State::Off)));
        assert_eq!((nine(&hex("00 AA 01 00 9A 01")), nine(&hex("00 55 00"))), (Some(State::Level(100, true)), Some(State::Off)));
        assert_eq!((steps(&hex("00 B0 03 03 03")), steps(&hex("00 B0 03 00 01")), steps(&hex("00 B0 02 03"))), (Some(State::Level(75, false)), Some(State::Level(5, true)), Some(State::Off)));
        assert_eq!((nova5(&hex("00 B0 03 00 40 01")), nova7(&hex("00 B7 40"))), (Some(State::Level(64, true)), None));
        assert_eq!(pro(&hex("06 B0 00 00 00 00 08 07 00 00 00 00 00 00 00 08")), Some(State::Level(100, false)));
        assert_eq!((buds(&hex("00 B0 00 00 03 03 50 46")), buds(&hex("00 B0 00 00 01 01 50 46"))), (Some(State::Level(70, false)), Some(State::Off)));
        let mut all: Vec<u16> = LIST.iter().flat_map(|m| m.pids).copied().collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count, "одна модель в двух строках");
    }
}
