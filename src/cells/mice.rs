//! Мыши, у которых протокол свой: SteelSeries, HyperX Pulsefire и Attack Shark.
//! Описания: flozz/rivalcfg (WTFPL), okms/haste-control и PMarinov1994/ngenuity-linux-cli (MIT),
//! santeri3700/hyperx_pulsefire_dart_reverse_engineering (CC0), daeoxide/attackshark-battery-windows и qu1ncky/BatteryTray (MIT).
use super::hid::{listen, talk, title, Face};
use super::{Cell, Kind, State};

type Level = Option<(u8, bool)>;

fn cell(f: &Face, state: State) -> Cell {
    Cell { kind: Kind::Mouse, name: title(&f.path).unwrap_or_default(), state }
}

// ---------- SteelSeries ----------

/// По радио, по проводу и как отвечает.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Steel {
    /// Пять процентов на ступень.
    Steps(u8),
    Percent(u8),
    /// Rival: команда в ответе не повторяется.
    Bare,
}

fn steel(pid: u16) -> Option<Steel> {
    const AIR: &[u16] = &[0x1838, 0x1878, 0x1852, 0x185C, 0x1860, 0x1858, 0x1874, 0x1840, 0x1848];
    const WIRE: &[u16] = &[0x183A, 0x187A, 0x1854, 0x185E, 0x1862, 0x185A, 0x1876, 0x1842, 0x184A];
    Some(match pid {
        0x1890 => Steel::Percent(0xD2),
        0x1892 => Steel::Percent(0x92),
        0x1830 | 0x1872 | 0x1726 | 0x172B => Steel::Bare,
        p if AIR.contains(&p) => Steel::Steps(0xD2),
        p if WIRE.contains(&p) => Steel::Steps(0x92),
        _ => return None,
    })
}

/// Внутри None: мышь спит.
fn steel_reply(got: &[u8], how: Steel) -> Option<Level> {
    if got[1] == 0x40 && got[2] == 0xFF {
        return Some(None);
    }
    match how {
        Steel::Steps(act) => {
            let v = got[2] & 0x7F;
            (got[1] == act && (1..=21).contains(&v)).then(|| Some(((v - 1) * 5, got[2] & 0x80 != 0)))
        }
        Steel::Percent(act) => (got[1] == act && got[3] <= 100).then(|| Some((got[3], got[2] == 1 || got[2] == 2))),
        Steel::Bare => (1..=100).contains(&got[1]).then(|| Some((got[1], got[3] != 0))),
    }
}

fn steels(all: &[Face]) -> Vec<Cell> {
    all.iter().filter(|f| f.vid == 0x1038 && f.own(65, 65)).filter_map(|f| {
        let how = steel(f.pid).filter(|_| f.part == Some(if matches!(f.pid, 0x1726 | 0x172B) { 0 } else { 3 }))?;
        let ask: &[u8] = match how {
            Steel::Steps(act) | Steel::Percent(act) => &[0, act],
            Steel::Bare => &[0, 0xAA, 1],
        };
        let port = talk(&f.path)?;
        Some(cell(f, state(port.send(ask, 65).then(|| port.wait(65, 600, |got| steel_reply(got, how))).flatten().flatten())))
    }).collect()
}

fn state(v: Level) -> State {
    v.map_or(State::Asleep, |(v, on)| State::Level(v, on))
}

// ---------- HyperX Pulsefire ----------

/// Haste Wireless и Dart: сначала «на связи ли», потом заряд.
fn dart_awake(got: &[u8]) -> Option<bool> {
    (got[1] == 0x46).then(|| got[5] == 1 || got[4] == 2)
}

fn dart_level(got: &[u8]) -> Option<Level> {
    (got[1] == 0x51).then(|| (1..=100).contains(&got[5]).then(|| (got[5], got[6] == 1 || got[6] == 2)))
}

/// Haste 2 и новее: номер отчёта и есть команда.
fn haste_awake(got: &[u8]) -> Option<bool> {
    (got[0] == 0x53 && got[1] == 1).then(|| got[2] != 0)
}

fn haste_level(got: &[u8]) -> Option<Level> {
    (got[0] == 0x51 && got[1] == 2).then(|| (1..=100).contains(&got[2]).then(|| (got[2], got[3] == 1 || got[3] == 2)))
}

type Yes = fn(&[u8]) -> Option<bool>;
type How = fn(&[u8]) -> Option<Level>;

fn hypers(all: &[Face]) -> Vec<Cell> {
    all.iter().filter_map(|f| {
        let dart = f.is(0x03F0, &[0x028E, 0x048E]) || f.is(0x0951, &[0x16E1]);
        // Cloud Alpha 2 и Cloud Flight 2 говорят на том же языке
        let phones = f.is(0x03F0, &[0x08BE, 0x0AC1]);
        let haste = phones || f.is(0x03F0, &[0x0F98, 0x0D97, 0x0AB5, 0x0DA0, 0x06BF]);
        let (len, first, awake, second, level): (usize, &[u8], Yes, &[u8], How) = if dart && f.own(65, 65) {
            (65, &[0, 0x46], dart_awake, &[0, 0x51], dart_level)
        } else if haste && f.own(64, 64) && matches!(f.usage, 1 | 0xFF00) {
            (64, &[0x52, 1], haste_awake, &[0x50, 2], haste_level)
        } else {
            return None;
        };
        let port = talk(&f.path)?;
        // спящей больше ничего не шлём: приёмник запомнит вопрос и разбудит её им
        let woke = port.send(first, len) && port.wait(len, 600, awake) == Some(true);
        let one = cell(f, state((woke && port.send(second, len)).then(|| port.wait(len, 600, level)).flatten().flatten()));
        Some(if phones { Cell { kind: Kind::Phones, ..one } } else { one })
    }).collect()
}

// ---------- Attack Shark и родня ----------

/// Мышь сама раз в две секунды говорит о заряде, спрашивать ничего не надо.
fn shark(got: &[u8]) -> Level {
    if got.len() < 5 || got[0] != 3 {
        return None;
    }
    if (got[1], got[2]) == (0, 0x40) {
        // Ardor Fury V2: четверти
        return [(1, 25), (3, 50), (7, 75), (0x0F, 100)].iter().find(|q| q.0 == got[3] >> 4).map(|q| (q.1, false));
    }
    if !matches!(got[2], 0x40 | 0x41 | 0x43) || !(1..=3).contains(&got[3]) {
        return None;
    }
    let v = match got[1] {
        0x10 => got[4].checked_mul(10)?,
        // десятки это или проценты, у этих двух неизвестно
        0x24 | 0x85 if got[4] <= 10 => return None,
        _ => got[4],
    };
    (1..=100).contains(&v).then_some((v, got[3] > 1))
}

fn sharks(all: &[Face]) -> Vec<Cell> {
    let mine = |f: &&Face| f.is(0x1D57, &[0xFA60, 0xFA62, 0xFA65, 0xFA55, 0x2126, 0x2155, 0x2015, 0xFA71, 0x212C]) && f.input >= 5 && (f.page == 0x0A || (f.page, f.usage) == (0xFF00, 1));
    let Some(f) = all.iter().filter(mine).min_by_key(|f| f.page) else { return vec![] };
    let Some(port) = listen(&f.path) else { return vec![] };
    // после подключения первый ответ бывает ложным «100 %»: верим двум одинаковым подряд
    let mut last = None;
    let level = port.wait(f.input, 7000, |got| {
        let now = shark(got)?;
        (last.replace(now) == Some(now)).then_some(now)
    });
    vec![cell(f, state(level))]
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    [steels(all), hypers(all), sharks(all)].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(bytes: &[u8]) -> Vec<u8> {
        let mut m = bytes.to_vec();
        m.resize(65, 0);
        m
    }

    #[test]
    fn answers() {
        // настоящие ответы из описаний
        let two = Steel::Percent(0xD2);
        assert_eq!(steel_reply(&long(&[0, 0xD2, 0, 0x62]), two), Some(Some((98, false))));
        assert_eq!(steel_reply(&long(&[0, 0x92, 1, 0x23]), Steel::Percent(0x92)), Some(Some((35, true))));
        assert_eq!(steel_reply(&long(&[0, 0x40, 0xFF]), two), Some(None), "спит");
        assert_eq!(steel_reply(&long(&[0, 0xD2, 0, 0xFF]), two), None, "ещё не знает");
        assert_eq!(steel_reply(&long(&[0, 0xD2, 0x80 | 15]), Steel::Steps(0xD2)), Some(Some((70, true))));
        assert_eq!((steel(0x1838), steel(0x1892), steel(1)), (Some(Steel::Steps(0xD2)), Some(Steel::Percent(0x92)), None));

        assert_eq!((dart_awake(&long(&[0, 0x46, 0, 0, 1, 1])), dart_awake(&long(&[0, 0x46, 0, 0, 1, 0]))), (Some(true), Some(false)));
        assert_eq!(dart_level(&long(&[0, 0x51, 0, 0, 2, 57, 0])), Some(Some((57, false))));
        assert_eq!((haste_awake(&[0x53, 1, 0, 0]), haste_level(&[0x51, 2, 98, 1])), (Some(false), Some(Some((98, true)))));
        assert_eq!(haste_level(&[0xFB, 2, 98, 1]), None);

        assert_eq!((shark(&[3, 8, 0x40, 1, 0x4E]), shark(&[3, 0x0E, 0x40, 3, 0x47])), (Some((78, false)), Some((71, true))));
        assert_eq!((shark(&[3, 0, 0x40, 0x33, 7]), shark(&[3, 0, 0x40, 0x73, 8])), (Some((50, false)), Some((75, false))), "Ardor Fury V2");
        assert_eq!(shark(&[3, 0x10, 0x40, 2, 7]), Some((70, true)));
        assert_eq!((shark(&[3, 0x24, 0x40, 1, 9]), shark(&[3, 0x55, 0x10, 1, 64])), (None, None));
    }
}
