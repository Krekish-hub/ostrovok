//! Клавиатуры на приёмнике 2,4 ГГц: AULA, MCHOSE, EWEADN, GANSS, часть AJAZZ, Womier и Attack Shark.
//! Штатный приёмник AJAZZ AK820 (0C45:FDFD) и Keychron заряд не отдают даже своим программам, их не спрашиваем.
//! Описания: evren-oct/vigil-watt, yabogsegodnia/dongle-battery, LargeAkon/WirelessBattery, battery-hub, deddroid/ak820-rs (все MIT).
use super::hid::{quiet, talk, title, Face};
use super::{Cell, Kind, State};
use std::time::Duration;

type Level = Option<(u8, bool)>;

fn sum(m: &[u8]) -> u8 {
    m.iter().fold(0, |a, b| a.wrapping_add(*b))
}

// ---------- CompX: AULA F75, F87 Pro, F99, MCHOSE ----------

/// Двадцать байт, последний это сумма остальных.
fn frame(act: u8) -> [u8; 20] {
    let mut m = [0u8; 20];
    (m[0], m[1], m[2]) = (0x13, act, 1);
    m[19] = sum(&m[..19]);
    m
}

/// Заряд приходит в ответ на вопрос или сам. Внутри None: спит.
fn aula(got: &[u8]) -> Option<Level> {
    let (v, state) = match (got[0], got[1] & 0x7F) {
        (0x13, 0x4A) => (got[5], got[6]),
        (0x13, 0x0A) if got[5] == 5 => (got[6], got[7]),
        _ => return None,
    };
    // MCHOSE сумму не считает
    if got[19] != sum(&got[..19]) && !(got[19] == 0 && got[2] == 1 && got[3] == 0) {
        return None;
    }
    // 0 и 1 означают «сплю»
    Some((2..=100).contains(&v).then_some((v, state >> 4 != 0)))
}

fn aulas(f: &Face) -> Option<Level> {
    let known = f.is(0x3554, &[0xFA09]) || f.is(0x41E4, &[0x2001, 0x2004]) || f.is(0x3837, &[0x201B]) || f.is(0x05AC, &[0x024F]);
    if !known || (f.page, f.usage) != (0xFF02, 2) || !f.own(20, 20) {
        return None;
    }
    let port = talk(&f.path)?;
    // без приветствия часть приёмников молчит, а дремлющая клавиатура теряет первый вопрос
    port.send(&frame(5), 20);
    Some(port.query(f, &frame(0x4A), 1300, aula).or_else(|| port.set_output(&frame(0x4A), 20).then(|| port.wait(20, 1300, aula))?).flatten())
}

// ---------- Sonix: AULA F108, EWEADN, GANSS, AK820 MAX, AK980 ----------

fn sonix(got: &[u8]) -> Option<Level> {
    let own = (got[1], got[2], got[3]) == (0x20, 1, 0) && (got[32] == 0 || got[32] == sum(&got[1..32]));
    own.then(|| (1..=100).contains(&got[4]).then_some((got[4], false)))
}

/// Запасной вопрос: часть клавиатур на первый отвечает нулём.
fn drive(got: &[u8]) -> Option<Level> {
    let own = got[1..6] == [0x55, 0x10, 0x18, 0, 0] && got[25] <= 3;
    own.then(|| (1..=100).contains(&got[26]).then(|| (got[26], got[27] != 0)))
}

fn sonixes(f: &Face) -> Option<Level> {
    // 05AC:024F это чужой номер Apple, поэтому только при точном совпадении канала
    if !(f.is(0x0C45, &[0xFEFE]) || f.is(0x05AC, &[0x024F])) || (f.page, f.usage) != (0xFF60, 0x61) || !f.own(33, 33) || f.part != Some(3) {
        return None;
    }
    let port = talk(&f.path)?;
    let mut ask = [0u8; 33];
    (ask[1], ask[2], ask[32]) = (0x20, 1, 0x21);
    let first = port.query(f, &ask, 600, sonix).or_else(|| port.query(f, &ask, 600, sonix)).flatten();
    Some(first.or_else(|| if f.vid == 0x0C45 { port.query(f, &[0, 0xAA, 0x10, 0x18], 600, drive).flatten() } else { None }))
}

// ---------- Rongyuan: AJAZZ AK870, Womier, Attack Shark X820 ----------

fn yuan(got: &[u8]) -> Option<Level> {
    // F7 на первом месте это эхо вопроса, а не ответ
    let own = got[1] != 0xF7 && got[..12].iter().any(|b| *b != 0) && matches!(got[7], 1 | 3);
    own.then(|| (got[4] == 0 && (1..=100).contains(&got[2])).then_some((got[2], false)))
}

fn yuans(f: &Face) -> Option<Level> {
    if !f.is(0x3151, &[0x4011, 0x5038, 0x5006]) || (f.page, f.usage) != (0xFFFF, 2) || f.feature != 65 {
        return None;
    }
    let port = quiet(&f.path)?;
    std::thread::sleep(Duration::from_millis(5));
    Some(port.trade(f, &[0, 0xF7, 0, 0, 0, 0, 0, 0, 8], 0, (60, 3), yuan).flatten())
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter_map(|f| {
        let level = aulas(f).or_else(|| sonixes(f)).or_else(|| yuans(f))?;
        Some(Cell { kind: Kind::Keys, name: title(&f.path).unwrap_or_default(), state: level.map_or(State::Asleep, |(v, on)| State::Level(v, on)) })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn answers() {
        assert_eq!((frame(5)[19], frame(0x4A)[19]), (0x19, 0x5E));
        // настоящие ответы из описаний
        let end = |start: &str, last: u8| {
            let mut m = hex(start);
            m[19] = last;
            m
        };
        assert_eq!(aula(&end("13 4A 01 00 02 24 01", 0x85)), Some(Some((36, false))));
        assert_eq!(aula(&end("13 4A 01 00 02 63 10", 0xD3)), Some(Some((99, true))));
        assert_eq!(aula(&end("13 0A 01 00 04 05 49 01", 0x71)), Some(Some((73, false))));
        assert_eq!(aula(&end("13 0A 01 00 04 05 50 10", 0x87)), Some(Some((80, true))));
        assert_eq!(aula(&end("13 0A 01 00 04 02 01", 0x25)), None, "это связь, а не заряд");
        assert_eq!(aula(&end("13 4A 01 00 02 01 01", 0x62)), Some(None), "спит");
        assert_eq!(aula(&end("13 4A 01 00 02 24 01", 0x11)), None, "сумма не сошлась");

        let mut m = hex("00 20 01 00 64");
        m[32] = 0x85;
        assert_eq!(sonix(&m), Some(Some((100, false))));
        assert_eq!(sonix(&hex("00 20 01 00 00")), Some(None), "спит или на проводе");
        let mut m = hex("00 55 10 18");
        (m[25], m[26], m[27]) = (2, 61, 2);
        assert_eq!((drive(&m), drive(&hex("00 55 FC 04"))), (Some(Some((61, true))), None));

        assert_eq!(yuan(&hex("00 00 29 00 00 01 01 01 60")), Some(Some((41, false))));
        assert_eq!(yuan(&hex("00 00 00 5F 01 00 01 02")), None, "на этом приёмнике мышь");
        assert_eq!(yuan(&hex("00 00 29 00 01 01 01 01")), Some(None), "приёмник помнит, но клавиатура спит");
    }
}
