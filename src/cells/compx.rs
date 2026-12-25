//! Приёмники CompX и Areson: одинаковые внутри у VGN, VXE, ATK, LAMZU, Pulsar, Scyrox, Redragon, Ardor, Red Square, Dark Project,
//! Attack Shark, Dareu, Endgame Gear, части AJAZZ и многих других.
//! Команда 3 спрашивает, на связи ли мышь, команда 4 про заряд. Остальные меняют настройки, их не шлём никогда.
//! По описаниям MIT-проектов: Techxey/atk-mouse-battery, SurfRid3r/vgn-batt, lavandiI/lamzu-battery, qu1ncky/BatteryTray, Wachitugo/cheddar.
use super::hid::{talk, title, Face};
use super::{keyboard, Cell, Kind, State};

/// Чьи каналы такого вида всегда говорят на этом языке.
const ALL: [u16; 4] = [0x3554, 0x373B, 0x391D, 0x379A];
/// Клавиатуры тех же производителей: у них канал похож, а ответы другие.
const KEYS: [(u16, u16); 4] = [(0x3554, 0xFA09), (0x3554, 0xFB40), (0x3554, 0xFB14), (0x3554, 0xFB16)];
/// У этих производителей есть и другие протоколы, поэтому только известные номера.
const SOME: [(u16, &[u16]); 10] = [
    (0x3710, &[0x5406, 0x5501, 0x5504, 0x3414, 0x3415, 0x3510]),
    (0x1B1C, &[0x2B2A, 0x2B34, 0x2B35, 0x2B28, 0x2B29, 0x2B25]),
    (0x3770, &[0x0100, 0x0200, 0x0300]),
    (0x33E4, &[0x3854, 0x5618]),
    (0x35BB, &[0xD3FA, 0xD3FB, 0xD3FC, 0xD3FD]),
    (0x260D, &[0x1114, 0x1154, 0x1196]),
    (0x046A, &[0x0330]),
    (0x3299, &[0x00A7]),
    (0x3738, &[0x00B0]),
    (0x3662, &[0x2012]),
];
/// Спрашивают отчётом свойств, а отвечают в соседнем канале.
const TWO: [(u16, &[u16]); 3] = [
    (0x25A7, &[0xFA7B, 0xFA7C, 0xFA7E, 0xFA4A, 0xFA07, 0xFA08]),
    (0x260D, &[0x1074, 0x1084, 0x1090]),
    (0x3367, &[0x1961, 0x1960]),
];

fn among(f: &Face, list: &[(u16, &[u16])]) -> bool {
    list.iter().any(|(vid, pids)| f.is(*vid, pids))
}

/// Вопрос: сумма всех байт 0x55. У клавиатур Lofree в шестом байте ещё отметка.
fn ask(act: u8, keys: bool) -> [u8; 17] {
    let mut m = [0u8; 17];
    (m[0], m[1], m[5]) = (8, act, if keys { 0x80 } else { 0 });
    m[16] = m.iter().fold(0x55, |a, b| a.wrapping_sub(*b));
    m
}

fn lofree(f: &Face) -> bool {
    f.is(0x3554, &[0xFA0A])
}

fn whole(got: &[u8], act: u8) -> bool {
    got.len() == 17 && matches!(got[0], 8 | 9) && got[1] == act && got[2] == 0 && got.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0x55
}

fn linked(got: &[u8]) -> Option<bool> {
    whole(got, 3).then(|| got[6] != 0)
}

/// `tens`: мышь считает заряд десятками.
fn power(got: &[u8], tens: bool) -> Option<(u8, bool)> {
    let v = if tens { got.get(6)?.checked_mul(10)? } else { *got.get(6)? };
    (whole(got, 4) && got[5] >= 2 && v <= 100).then(|| (v, got[7] != 0))
}

fn level(all: &[Face], f: &Face) -> State {
    let two = f.output != 17;
    // отвечают там же, а у вторых в соседнем канале FF01
    let ear = if two { all.iter().find(|e| (e.vid, e.pid, e.page, e.input) == (f.vid, f.pid, 0xFF01, 17)) } else { None };
    let Some(mouth) = talk(&f.path) else { return State::Asleep };
    let other = ear.and_then(|e| talk(&e.path));
    if two && other.is_none() {
        return State::Asleep;
    }
    let ear = other.as_ref().unwrap_or(&mouth);
    let say = |act| {
        let m = ask(act, lofree(f));
        if two { mouth.set_feature(&m, 17) } else { mouth.send(&m, 17) }
    };
    // выключенной мыши приёмник помнит старый заряд, поэтому сначала спрашиваем, на связи ли она
    if say(3) && ear.wait(17, 400, linked) == Some(false) {
        return State::Asleep;
    }
    let tens = f.is(0x25A7, &[0xFA4A, 0xFA07, 0xFA08, 0xFA7E]);
    match say(4).then(|| ear.wait(17, 900, |got| power(got, tens))).flatten() {
        Some((v, on)) => State::Level(v, on),
        None => State::Asleep,
    }
}

fn mine(f: &Face) -> bool {
    if (f.page, f.usage) != (0xFF02, 2) || KEYS.contains(&(f.vid, f.pid)) {
        return false;
    }
    (f.input, f.output) == (17, 17) && (ALL.contains(&f.vid) || among(f, &SOME)) || f.feature == 17 && among(f, &TWO)
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter(|f| mine(f)).map(|f| {
        let name = title(&f.path).unwrap_or_default();
        Cell { kind: if lofree(f) || keyboard(&name) { Kind::Keys } else { Kind::Mouse }, name, state: level(all, f) }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    #[test]
    fn answers() {
        // настоящие ответы из описаний протокола
        for (got, tens, want) in [
            ("08 04 00 00 00 02 2D 00 0E 67 00 00 00 00 00 00 A5", false, Some((45, false))),
            ("08 04 00 00 00 02 55 00 0F D7 00 00 00 00 00 00 0C", false, Some((85, false))),
            ("08 04 00 00 00 02 2D 01 0F 06 00 00 00 00 00 00 04", false, Some((45, true))),
            ("09 04 00 00 00 02 5A 00 00 00 00 00 00 00 00 00 EC", false, Some((90, false))),
            ("09 04 00 00 00 02 07 00 00 00 00 00 00 00 00 00 3F", true, Some((70, false))),
            ("09 04 00 00 00 02 64 00 00 00 00 00 00 00 00 00 E2", false, Some((100, false))),
            ("09 04 00 00 00 02 32 00 00 00 00 00 00 00 00 00 E2", false, None),
            ("08 03 00 00 00 01 01 A5 7C 2D 00 00 00 00 00 00 FA", false, None),
        ] {
            assert_eq!(power(&hex(got), tens), want, "{got}");
        }
        assert_eq!(linked(&hex("08 03 00 00 00 01 01 A5 7C 2D 00 00 00 00 00 00 FA")), Some(true));
        assert_eq!(linked(&hex("08 03 00 00 00 01 00 A5 7C 2D 00 00 00 00 00 00 FB")), Some(false));
        assert_eq!((ask(3, false)[16], ask(4, false)[16], ask(3, true)[16], ask(4, true)[16]), (0x4A, 0x49, 0xCA, 0xC9));
    }

    #[test]
    fn whose() {
        let f = |vid, pid, usage, len, feature| Face { vid, pid, page: 0xFF02, usage, input: len, output: if feature > 0 { 0 } else { len }, feature, ..Default::default() };
        assert!(mine(&f(0x3554, 0xF505, 2, 17, 0)) && mine(&f(0x25A7, 0xFA7C, 2, 0, 17)));
        for other in [f(0x3554, 0xF505, 2, 20, 0), f(0x3554, 0xFA09, 2, 17, 0), f(0x1B1C, 0x1B62, 2, 17, 0), f(0x3554, 0xF505, 1, 17, 0), f(0x25A7, 0x1234, 2, 0, 17)] {
            assert!(!mine(&other), "{other:?}");
        }
    }
}
