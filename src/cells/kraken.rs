//! Наушники Razer: отчёт мышей они не понимают, у них свои.
//! Описания: qu1ncky/BatteryTray и battery-hub (MIT).
//! Не спрашиваем Barracuda Pro и BlackShark V2 Pro 2023: для вопроса приёмник пришлось бы переводить в другой режим.
use super::hid::{quiet, talk, title, Face};
use super::{seldom, Cell, Kind, State};
use std::time::Duration;

const LEVEL: u8 = 0x21;
const CABLE: u8 = 0x2A;

/// `more` у BlackShark V3 Pro: ей нужен пустой довод. Старший бит в номере вопроса записывает настройку, таких не бывает.
fn ask(what: u8, far: bool, more: bool) -> [u8; 64] {
    let mut m = [0u8; 64];
    (m[0], m[2], m[6], m[9], m[10]) = (2, 0x60, 4 + more as u8, if far { 0x80 } else { 0 }, what & 0x7F);
    m[62] = m[..62].iter().fold(0, |a, b| a ^ b);
    m
}

fn reply(g: &[u8], what: u8) -> Option<u8> {
    ((g[0], g[1], g[10]) == (2, 2, what) && matches!(g[11], 1 | 2)).then(|| g[13])
}

/// BlackShark V2 HyperSpeed и V3, Kraken V4, Kitty V3 Pro, Barracuda X Chroma.
fn second(f: &Face) -> Option<State> {
    let station = f.pid == 0x0568;
    if !f.is(0x1532, &[0x0565, 0x056C, 0x0568, 0x0588, 0x0574, 0x057A, 0x0577]) || (f.page, f.usage) != (if station { 0xFF00 } else { 0xFF14 }, 1) || !f.own(64, 64) {
        return None;
    }
    let third = matches!(f.pid, 0x057A | 0x0577);
    // от частых вопросов у BlackShark V3 рвётся радиосвязь
    Some(seldom(&f.path, if third { (10, 5) } else { (0, 0) }, || {
        let Some(port) = talk(&f.path) else { return Some(State::Asleep) };
        if third {
            for what in [2, CABLE] {
                port.send(&ask(what, false, false), 64);
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        let one = |what, more| port.query(f, &ask(what, true, more), 400, |g| reply(g, what));
        Some(match one(LEVEL, f.pid == 0x0577).or_else(|| one(LEVEL, f.pid == 0x0577)) {
            Some(v) if v <= 100 => State::Level(v, one(CABLE, false) == Some(1)),
            Some(_) => State::Off,
            None => State::Asleep,
        })
    }))
}

/// BlackShark V3 X HyperSpeed: отчёт свойств 07.
fn seventh(f: &Face) -> Option<State> {
    if !f.is(0x1532, &[0x057D]) || (f.page, f.usage) != (0xFF82, 1) || f.feature != 64 {
        return None;
    }
    let port = quiet(&f.path)?;
    let one = |act: u8| {
        let mut m = [0u8; 64];
        (m[0], m[2], m[6], m[7], m[8]) = (7, 0x2E, 2, 7, act);
        m[62] = m[3..61].iter().fold(0, |a, b| a ^ b);
        port.trade(f, &m, 7, (60, 5), |g| ((g[1], g[2], g[7], g[8]) == (2, 0x2E, 7, act)).then(|| g[10]))
    };
    Some(match one(0x80) {
        Some(v @ 1..=100) => State::Level(v, one(0x84) == Some(1)),
        Some(_) => State::Off,
        None => State::Asleep,
    })
}

/// BlackShark V2 Pro 2020: отчёт свойств FF, процент ступенями.
fn first(f: &Face) -> Option<State> {
    if !f.is(0x1532, &[0x0528]) || (f.page, f.usage) != (0xFF00, 1) || f.feature != 64 {
        return None;
    }
    Some(quiet(&f.path)?.trade(f, &[0xFF, 0x0A, 0, 0xFD, 4, 0x12, 0xF1, 2, 5], 0xFF, (100, 5), first_state).unwrap_or(State::Asleep))
}

fn first_state(g: &[u8]) -> Option<State> {
    // «FF 01 00» это старый ответ выключенных
    g.starts_with(&[0xFF, 0x0F, 5, 0xFE, 0x12]).then(|| match (g[11], u16::from_be_bytes([g[12], g[13]])) {
        (_, 0) => State::Off,
        (9, _) => State::Level(0, true),
        (p, _) => State::Level(g[14].min(100), p == 6),
    })
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter_map(|f| {
        let state = second(f).or_else(|| seventh(f)).or_else(|| first(f))?;
        Some(Cell { kind: Kind::Phones, name: title(&f.path).unwrap_or_default(), state })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn answers() {
        // суммы из описания
        assert_eq!([ask(LEVEL, true, false), ask(CABLE, true, false), ask(LEVEL, true, true), ask(2, false, false), ask(CABLE, false, false)].map(|m| m[62]), [0xC7, 0xCC, 0xC6, 0x64, 0x4C]);
        // настоящие ответы Kraken V4 (44 %) и BlackShark V3 Pro (97 %)
        assert_eq!(reply(&hex("02 02 60 00 00 00 05 00 80 80 21 01 01 2C"), LEVEL), Some(44));
        assert_eq!(reply(&hex("02 02 60 00 00 00 05 00 00 80 21 01 01 61"), LEVEL), Some(97));
        assert_eq!(reply(&hex("02 01 60 00 00 00 05 00 00 80 21 01 01 61"), LEVEL), None, "ещё занят");
        assert_eq!(first_state(&hex("FF 0F 05 FE 12 04 1F 08 05 00 00 01 0F 3C 50")), Some(State::Level(80, false)));
        assert_eq!((first_state(&hex("FF 0F 05 FE 12 04 1F 08 05 00 00 09 0F 3C 50")), first_state(&hex("FF 01 00"))), (Some(State::Level(0, true)), None));
    }
}
