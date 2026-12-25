//! Клавиатуры на приёмнике 2,4 ГГц: AULA, MCHOSE, EWEADN, GANSS, часть AJAZZ, Womier, VGN, ATK, Redragon, Red Square, NuPhy, ASUS.
//! Штатный приёмник AJAZZ AK820 (0C45:FDFD) и Keychron заряд не отдают даже своим программам, их не спрашиваем.
//! Описания: evren-oct/vigil-watt, yabogsegodnia/dongle-battery, LargeAkon/WirelessBattery, battery-hub, deddroid/ak820-rs,
//! fried0onion/OpenAjazz-AK820MP, Kappowicz/device-batteries, dvalfrid/rigstats (все MIT).
use super::hid::{listen, quiet, talk, title, Face};
use super::{seldom, Cell, Kind, State};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

type Level = Option<(u8, bool)>;

/// Дождаться паузы в печати: вопрос посреди набора может съесть отпускание клавиши, и буква залипнет.
fn calm() -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let quiet = unsafe { GetLastInputInfo(&mut last).as_bool().then(|| GetTickCount().wrapping_sub(last.dwTime)) };
        if quiet.is_none_or(|ms| ms >= 600) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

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

fn is_aula(f: &Face) -> bool {
    let known = f.is(0x3554, &[0xFA09]) || f.is(0x41E4, &[0x2001, 0x2004]) || f.is(0x3837, &[0x201B]) || f.is(0x05AC, &[0x024F]);
    known && (f.page, f.usage) == (0xFF02, 2) && f.own(20, 20)
}

fn ask_aula(f: &Face) -> Level {
    let port = talk(&f.path)?;
    // приёмник сам знает, спит ли клавиатура, и не будит её
    if port.query(f, &frame(7), 500, |g| (g[0] == 0x13 && g[1] & 0x7F == 7).then(|| g[5])) == Some(0) {
        return None;
    }
    // без приветствия часть приёмников молчит, а дремлющая клавиатура теряет первый вопрос
    port.send(&frame(5), 20);
    port.query(f, &frame(0x4A), 1300, aula).or_else(|| port.set_output(&frame(0x4A), 20).then(|| port.wait(20, 1300, aula))?).flatten()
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

/// 05AC:024F это чужой номер Apple, поэтому только при точном совпадении канала.
fn is_sonix(f: &Face) -> bool {
    (f.is(0x0C45, &[0xFEFE]) || f.is(0x05AC, &[0x024F])) && (f.page, f.usage, f.part) == (0xFF60, 0x61, Some(3)) && f.own(33, 33)
}

fn ask_sonix(f: &Face) -> Level {
    let port = talk(&f.path)?;
    let mut ask = [0u8; 33];
    (ask[1], ask[2], ask[32]) = (0x20, 1, 0x21);
    let first = port.query(f, &ask, 600, sonix).or_else(|| port.query(f, &ask, 600, sonix)).flatten();
    first.or_else(|| if f.vid == 0x0C45 { port.query(f, &[0, 0xAA, 0x10, 0x18], 600, drive).flatten() } else { None })
}

// ---------- Rongyuan: AJAZZ AK870, Womier, Attack Shark X820 ----------

fn yuan(got: &[u8]) -> Option<Level> {
    // F7 на первом месте это эхо вопроса, а не ответ
    let own = got[1] != 0xF7 && got[..12].iter().any(|b| *b != 0) && matches!(got[7], 1 | 3);
    own.then(|| (got[4] == 0 && (1..=100).contains(&got[2])).then_some((got[2], false)))
}

fn is_yuan(f: &Face) -> bool {
    f.is(0x3151, &[0x4011, 0x5038, 0x5006]) && (f.page, f.usage, f.feature) == (0xFFFF, 2, 65)
}

fn ask_yuan(f: &Face) -> Level {
    quiet(&f.path)?.trade(f, &[0, 0xF7, 0, 0, 0, 0, 0, 0, 8], 0, (60, 3), yuan).flatten()
}

// ---------- EVision: AJAZZ AK992, Redragon K719, VGN, ATK, Feker, Rainy75 ----------

/// Метка вопроса: приёмник её повторяет.
const MARK: u8 = 0x2E;

fn vision(got: &[u8]) -> Option<Level> {
    if got[..3] != [4, MARK, 0] {
        return None;
    }
    if got[3] == 0xFF || got[3] == 0x1A && got[7] >= 0xFE {
        return Some(None);
    }
    (got[3] == 0x1A && got[5..7] == [0, 0] && got[9] <= 2).then(|| (1..=100).contains(&got[8]).then_some((got[8], got[9] != 0)))
}

fn is_vision(f: &Face) -> bool {
    (f.is(0x320F, &[0x50C3, 0x511C, 0x5088]) || f.is(0x373B, &[0x1012])) && (f.page, f.usage) == (0xFF1C, 0x92) && f.own(64, 64)
}

fn ask_vision(f: &Face) -> Level {
    talk(&f.path)?.query(f, &[4, MARK, 0, 0x1A, 6], 2500, vision).flatten()
}

// ---------- Semico: AJAZZ AK820 Max Plus, Attack Shark X98 ----------

/// Клавиатура сама говорит о заряде раз в пять с половиной секунд. Про зарядку по радио врёт, ей не верим.
fn semico(got: &[u8]) -> Option<Level> {
    (got.len() > 7 && got[..6] == [0, 0xAA, 0x55, 0xCC, 0x33, 0x0E] && got[7] <= 3).then(|| ((1..=100).contains(&got[6]) && got[7] > 0).then_some((got[6], false)))
}

fn is_semico(f: &Face) -> bool {
    f.is(0x1A2C, &[0x8FFF]) && (f.page, f.usage) == (0xFF02, 2) && f.own(65, 65)
}

fn ask_semico(f: &Face) -> Level {
    listen(&f.path)?.wait(65, 7000, semico).flatten()
}

// ---------- Red Square Alumix ----------

/// Номер у приёмника общий с другими марками, поэтому узнаём по имени. Соседние команды меняют настройки: в вопросе ничего не трогать.
fn square(got: &[u8]) -> Option<Level> {
    (got[..5] == [7, 5, 0xA1, 1, 0x0A] && got[6] == 0x8B).then(|| (1..=100).contains(&got[9]).then_some((got[9], false)))
}

fn is_square(f: &Face) -> bool {
    f.is(0x342D, &[0xE411]) && (f.page, f.usage, f.part) == (0xFF60, 0x61, Some(1)) && f.own(33, 33) && title(&f.path).is_some_and(|t| t.starts_with("RSQ"))
}

fn ask_square(f: &Face) -> Level {
    talk(&f.path)?.query(f, &[7, 5, 1, 1, 0x0A, 7, 0x8B], 2500, square).flatten()
}

// ---------- MCHOSE V2 и NuPhy ----------

/// Где лежит заряд: сколько байт просить, с какого места и каким по счёту он придёт.
fn place(f: &Face) -> Option<(u8, u8, usize)> {
    match (f.vid, f.pid) {
        (0x3837, 0x3033) => Some((0x38, 0, 41)),
        (0x19F5, 0xA011) => Some((1, 0x20, 9)),
        (0x19F5, 0x8F01) => Some((0x36, 0x40, 41)),
        _ => None,
    }
}

fn block(got: &[u8], (many, from, at): (u8, u8, usize)) -> Option<Level> {
    if got[..4] == [0, 0xAA, 5, 0xFF] {
        return Some(None);
    }
    let v = got[at] & 0x7F;
    (got[..4] == [0, 0xAA, 5, 0] && got[5..7] == [many, from]).then(|| (1..=100).contains(&v).then_some((v, got[at] & 0x80 != 0)))
}

fn is_block(f: &Face) -> bool {
    place(f).is_some() && (f.page, f.usage) == (1, 0) && (f.input, f.output) == (65, 65)
}

fn ask_block(f: &Face) -> Level {
    let at = place(f)?;
    talk(&f.path)?.query(f, &[0, 0x55, 5, 0, at.0.wrapping_add(at.1), at.0, at.1], 800, |g| block(g, at)).flatten()
}

// ---------- ASUS ROG ----------

fn rog(got: &[u8], first: u8, falchion: bool) -> Option<Level> {
    if got[..3] == [first, 0xFF, 0xAA] {
        return Some(None);
    }
    let v = got[if falchion { 11 } else { 6 }];
    (got[..3] == [first, 0x12, 1]).then(|| (1..=100).contains(&v).then_some((v, got[9] == 1)))
}

const FALCHION: &[u16] = &[0x193C, 0x193E, 0x1B04];

/// Общий приёмник Omni: у клавиатуры второй отчёт.
fn omni(f: &Face) -> bool {
    f.is(0x0B05, &[0x1ACE]) && (f.page, f.part) == (0xFF00, Some(2)) && f.own(64, 64)
}

fn is_rog(f: &Face) -> bool {
    const REST: &[u16] = &[0x196B, 0x1A83, 0x1A85, 0x1C24, 0x1C25, 0x1C10, 0x1B3F, 0x1CEF, 0x1AAE, 0x1B78, 0x1A07];
    omni(f) || (f.is(0x0B05, FALCHION) || f.is(0x0B05, REST)) && (f.page, f.usage, f.part) == (0xFF00, 1, Some(1)) && f.own(65, 65)
}

fn ask_rog(f: &Face) -> Level {
    let first = if omni(f) { 2 } else { 0 };
    talk(&f.path)?.query(f, &[first, 0x12, 1], 700, |g| rog(g, first, f.is(0x0B05, FALCHION))).flatten()
}

type Mine = fn(&Face) -> bool;
type Ask = fn(&Face) -> Level;
const OWN: [(Mine, Ask); 8] = [
    (is_aula, ask_aula), (is_sonix, ask_sonix), (is_yuan, ask_yuan), (is_vision, ask_vision), (is_semico, ask_semico), (is_square, ask_square), (is_block, ask_block), (is_rog, ask_rog),
];

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter_map(|f| {
        let ask = OWN.iter().find(|o| o.0(f))?.1;
        // клавиатура садится неделями: хватит раза в пять минут
        let state = seldom(&f.path, (5, 1), || calm().then(|| ask(f)).flatten().map_or(State::Asleep, |(v, on)| State::Level(v, on)));
        Some(Cell { kind: Kind::Keys, name: title(&f.path).unwrap_or_default(), state })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn whose() {
        let f = |vid, pid, page, usage, len, part| Face { vid, pid, page, usage, part: Some(part), input: len, output: len, ..Default::default() };
        let who = |f: &Face| OWN.iter().filter(|o| o.0(f)).count();
        for own in [f(0x3554, 0xFA09, 0xFF02, 2, 20, 1), f(0x05AC, 0x024F, 0xFF60, 0x61, 33, 3), f(0x05AC, 0x024F, 0xFF02, 2, 20, 1), f(0x320F, 0x50C3, 0xFF1C, 0x92, 64, 1), f(0x0B05, 0x1A83, 0xFF00, 1, 65, 1)] {
            assert_eq!(who(&own), 1, "{own:?}");
        }
        // мышь на том же приёмнике, настоящая клавиатура Apple, AK820 по проводу и её приёмник
        for other in [f(0x3554, 0xFA09, 0xFF02, 2, 17, 1), f(0x05AC, 0x024F, 0xFF00, 1, 64, 1), f(0x0C45, 0x8009, 0xFF13, 1, 65, 3), f(0x0C45, 0xFDFD, 0xFF60, 0x61, 33, 3)] {
            assert_eq!(who(&other), 0, "{other:?}");
        }
    }

    #[test]
    fn answers() {
        assert_eq!((frame(5)[19], frame(0x4A)[19], frame(7)[19]), (0x19, 0x5E, 0x1B));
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

        assert_eq!((semico(&hex("00 AA 55 CC 33 0E 4E 01")), semico(&hex("00 AA 55 CC 33 0E 57 01"))), (Some(Some((78, false))), Some(Some((87, false)))));
        assert_eq!(block(&hex("00 AA 05 00 05 01 20 00 00 E4"), (1, 0x20, 9)), Some(Some((100, true))));
        assert_eq!((block(&hex("00 AA 05 FF"), (1, 0x20, 9)), block(&hex("A0 10 00 28"), (1, 0x20, 9))), (Some(None), None), "отказ и нажатия");
        assert_eq!(rog(&hex("02 12 01 00 00 00 5F 02 01 00"), 2, false), Some(Some((95, false))));
        assert_eq!((rog(&hex("00 FF AA"), 0, false), rog(&hex("00 12 01 00 00 00 09 00 00 01 00 5A"), 0, true)), (Some(None), Some(Some((90, true)))));
        let one = |tail: &str| vision(&hex(&format!("04 2E 00 {tail}")));
        assert_eq!((one("1A 06 00 00 00 49 01"), one("FF"), one("1A 06 00 00 FF 49 00")), (Some(Some((73, true))), Some(None), Some(None)));
        assert_eq!(vision(&hex("04 00 00 1A 06 00 00 00 49")), None, "ответ чужой программе");
        assert_eq!(square(&hex("07 05 A1 01 0A 00 8B 00 00 40")), Some(Some((64, false))));

        assert_eq!(yuan(&hex("00 00 29 00 00 01 01 01 60")), Some(Some((41, false))));
        assert_eq!(yuan(&hex("00 00 00 5F 01 00 01 02")), None, "на этом приёмнике мышь");
        assert_eq!(yuan(&hex("00 00 29 00 01 01 01 01")), Some(None), "приёмник помнит, но клавиатура спит");
    }
}
