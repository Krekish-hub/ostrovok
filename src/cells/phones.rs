//! Наушники на приёмнике 2,4 ГГц: HyperX, Corsair, JBL, ASUS и дешёвые с одним языком на всех.
//! Описания: LennardKittner/HyperHeadset, auto94/HyperX-Cloud-2-Battery-Monitor, qu1ncky/BatteryTray, battery-hub (все MIT).
//! Cloud Stinger 2 намеренно не спрашиваем: у владельцев от вопросов рвалась связь.
use super::hid::{quiet, talk, title, Face};
use super::{Cell, Kind, State};

/// Ответ повторяет начало вопроса.
fn echo(got: &[u8], start: &[u8]) -> bool {
    got.starts_with(start)
}

fn mv(a: u8, b: u8) -> u16 {
    u16::from_be_bytes([a, b])
}

/// Что вышло: заряд, на связи ли, если заряда нет, и на зарядке ли.
fn state(level: Option<u8>, linked: impl FnOnce() -> Option<bool>, charging: impl FnOnce() -> bool) -> State {
    match level {
        Some(v) if v > 0 => State::Level(v, charging()),
        _ if linked() == Some(false) => State::Off,
        _ => State::Asleep,
    }
}

fn plugged(v: u8) -> bool {
    v == 1 || v == 2
}

// ---------- HyperX ----------

/// Cloud III Wireless, Cloud II Core Wireless.
fn cloud3(f: &Face) -> Option<State> {
    if !f.is(0x03F0, &[0x05B7, 0x0C9D, 0x0FCC, 0x0995, 0x069F, 0x0795]) || (f.page, f.usage) != (0xFF13, 1) {
        return None;
    }
    let port = talk(&f.path)?;
    let level = port.query(f, &[0x66, 0x89], 700, cloud3_level);
    Some(state(level, || port.query(f, &[0x66, 0x82], 500, |g| echo(g, &[0x66, 0x82]).then(|| g[2] == 1)), || {
        port.query(f, &[0x66, 0x8A], 500, |g| echo(g, &[0x66, 0x8A]).then(|| plugged(g[2]))) == Some(true)
    }))
}

/// Выключенные отвечают нулями, и такой же пустой ответ бывает перед настоящим.
fn cloud3_level(g: &[u8]) -> Option<u8> {
    (echo(g, &[0x66, 0x89]) && mv(g[2], g[3]) > 0).then(|| g[4])
}

/// Cloud II Wireless, приёмник HP.
fn cloud2(f: &Face) -> Option<State> {
    if !f.is(0x03F0, &[0x0696]) || (f.page, f.usage) != (0xFF90, 0x0303) {
        return None;
    }
    let port = talk(&f.path)?;
    let level = port.query(f, &[6, 0xFF, 0xBB, 2], 700, |g| (echo(g, &[6, 0xFF, 0xBB, 2]) && mv(g[5], g[6]) > 0).then(|| g[7]));
    Some(state(level, || None, || port.query(f, &[6, 0xFF, 0xBB, 3], 500, |g| echo(g, &[6, 0xFF, 0xBB, 3]).then(|| plugged(g[4]))) == Some(true)))
}

/// Cloud II Wireless с приёмником Kingston и Cloud Flight S. На одно открытие канала они принимают один вопрос.
fn kingston(f: &Face) -> Option<State> {
    if !f.is(0x0951, &[0x1718, 0x16EA, 0x16EB]) || (f.page, f.usage) != (0xFF13, 1) {
        return None;
    }
    let ask = |act: u8, at: usize| {
        let port = talk(&f.path)?;
        // без этого чтения вопрос пропадает
        port.input(6, f.input.max(64));
        port.query(f, &[6, 0, 2, 0, 0x9A, 0, 0, 0x68, 0x4A, 0x8E, 0x0A, 0, 0, 0, 0xBB, act], 700, |g| echo(g, &[0x0B, 0, 0xBB, act]).then(|| g[at]))
    };
    Some(state(ask(2, 7), || None, || ask(3, 4).is_some_and(plugged)))
}

/// Cloud Alpha Wireless.
fn alpha(f: &Face) -> Option<State> {
    if !f.is(0x03F0, &[0x098D, 0x1743, 0x1765]) || f.page < 0xFF00 || f.output < 31 {
        return None;
    }
    let port = talk(&f.path)?;
    let ask = |act: u8| port.query(f, &[0x21, 0xBB, act], 600, |g| echo(g, &[0x21, 0xBB, act]).then(|| g[3]));
    if ask(3) == Some(1) {
        return Some(State::Off);
    }
    Some(state(ask(0x0B), || None, || ask(0x0C) == Some(1)))
}

/// Cloud Flight: знает только напряжение.
fn flight(f: &Face) -> Option<State> {
    if !(f.is(0x0951, &[0x16C4, 0x1723, 0x1749]) || f.is(0x03F0, &[0x0E90])) || f.page < 0xFF00 || f.output != 20 {
        return None;
    }
    Some(talk(&f.path)?.query(f, &[0x21, 0xFF, 5], 700, |g| echo(g, &[0x21, 0xFF, 5]).then(|| flight_state(mv(g[3], g[4])))).unwrap_or(State::Asleep))
}

fn flight_state(mv: u16) -> State {
    // точки округлены по измерениям HyperHeadset
    const LINE: &[(u16, u8)] = &[(3330, 4), (3580, 10), (3705, 20), (3755, 35), (3785, 50), (3805, 60), (3840, 70), (3890, 80), (3940, 90), (3970, 100)];
    match mv {
        0..3000 => State::Off,
        4108.. => State::Level(0, true),
        v => State::Level(super::curve(LINE, v), false),
    }
}

/// Cloud III S Wireless. Третий байт 1 это чтение, 0 запись: другим его не слать. Больше трёх вопросов подряд приёмник не выносит.
fn cloud3s(f: &Face) -> Option<State> {
    if !f.is(0x03F0, &[0x06BE, 0x02CC]) || (f.page, f.usage) != (0x01C0, 1) || (f.input, f.output) != (64, 64) {
        return None;
    }
    let port = talk(&f.path)?;
    let ask = |act: u8| port.query(f, &[0x0C, 2, 3, 1, 0, act], 700, |g| (g[0] == 0x0C && g[5] == act).then(|| g[6]));
    let level = ask(6).filter(|v| *v <= 100);
    Some(state(level, || ask(2).map(|v| v == 2), || ask(0x48).is_some_and(plugged)))
}

// ---------- Corsair ----------

/// Void, Void Pro, Void Elite, HS70 и первые Virtuoso.
fn void(f: &Face) -> Option<State> {
    const PIDS: &[u16] = &[0x0A14, 0x0A16, 0x0A1A, 0x0A51, 0x0A55, 0x0A75, 0x0A38, 0x0A4F, 0x0A2B, 0x1B27, 0x1B2A, 0x1B23, 0x1B29];
    if !f.is(0x1B1C, PIDS) || (f.page, f.usage) != (0xFFC5, 1) {
        return None;
    }
    Some(talk(&f.path)?.query(f, &[0xC9, 0x64], 700, void_state).unwrap_or(State::Asleep))
}

fn void_state(g: &[u8]) -> Option<State> {
    (g[0] == 0x64).then(|| match (g[3], g[4]) {
        // на зарядке процент завышен вдвое, его не показываем
        (_, 5) => State::Level(0, true),
        (177, s) if s > 0 => State::Level((g[2] & 0x7F).min(100), s == 4),
        _ => State::Off,
    })
}

/// HS80, Virtuoso XT, SE, MAX и Void Wireless v2. Второй байт 1 записывает свойство: такого не шлём.
fn bragi(f: &Face) -> Option<State> {
    const NEW: &[u16] = &[0x2A08, 0x2A02, 0x0A97, 0x2A0F, 0x2A03, 0x2A0C, 0x2A12, 0x2A05];
    const OLD: &[u16] = &[0x0A6B, 0x0A73, 0x0A64, 0x0A3E, 0x0A40, 0x0A42, 0x0A44];
    let new = f.is(0x1B1C, NEW);
    if !(new || f.is(0x1B1C, OLD)) || (f.page, f.usage) != (0xFF42, 1) || !f.own(64, 64) {
        return None;
    }
    let port = talk(&f.path)?;
    if new {
        // новые отвечают только после трёх обычных чтений
        for (who, what) in [(8, 0x13), (8, 0x12), (9, 0x12)] {
            let _ = port.query(f, &[2, who, 2, what], 150, |g| (g[0] == 1 && g[2] == 2).then_some(()));
        }
    }
    let ask = |what: u8| port.query(f, &[2, 9, 2, what], 700, bragi_value);
    let level = ask(0x0F).flatten().filter(|v| (1..=1000).contains(v)).map(|v| (v as u32).div_ceil(10) as u8);
    Some(state(level, || None, || matches!(ask(0x10).flatten(), Some(1 | 3))))
}

/// Внутри None: такого свойства нет или наушники выключены.
fn bragi_value(g: &[u8]) -> Option<Option<u16>> {
    (g[0] == 1 && g[2] == 2).then(|| (g[1] == 1 && g[3] == 0).then(|| u16::from_le_bytes([g[4], g[5]])))
}

// ---------- остальные ----------

/// Дешёвые приёмники с одним языком: FIFINE, MCHOSE, ATK, AULA, ENDORFY.
fn cheap(f: &Face) -> Option<State> {
    let known = f.is(0x3142, &[0x00C3]) || f.is(0x3837, &[0x6045, 0x600D, 0x600A, 0x6009]) || f.is(0x291D, &[0x385D]) || f.is(0x373B, &[0x1262, 0x12D4, 0x12D6])
        || f.is(0x38A6, &[0x001F, 0x0001]) || f.is(0x3738, &[0x00EE, 0x0072, 0x00F0]);
    if !known || (f.page, f.usage) != (0xFF90, 1) || !f.own(64, 64) {
        return None;
    }
    Some(talk(&f.path)?.query(f, &[0x55, 0x65, 1], 700, cheap_state).unwrap_or(State::Asleep))
}

fn cheap_state(g: &[u8]) -> Option<State> {
    match (g[0], g[1], g[3]) {
        (0x55, 0x0A, _) | (0x55, 0x65, 0x1A) => Some(State::Off),
        (0x55, 0x65, s) => Some(State::Level(g[2], s == 3 || s == 4)),
        _ => None,
    }
}

/// JBL Quantum первых поколений: только читаем, ничего не посылая.
fn jbl(f: &Face) -> Option<State> {
    if !f.is(0x0ECB, &[0x206B, 0x2115, 0x20A5, 0x205C, 0x2069, 0x2088]) || !matches!((f.page, f.usage), (1, 0) | (0xFF13, 1)) || f.feature < 2 {
        return None;
    }
    let port = quiet(&f.path)?;
    // на незнакомый номер приёмник отдаёт прошлый отчёт, поэтому номер проверяем
    let one = |id: u8| port.feature(id, f.feature).filter(|g| g[0] == id).map(|g| g[1]);
    Some(match (one(0x68), one(0x49)) {
        (Some(1), Some(v)) => State::Level(v, false),
        // выключенные держат старое число
        (Some(_), _) => State::Off,
        _ => State::Asleep,
    })
}

/// ASUS ROG Pelta и Delta II.
fn asus(f: &Face) -> Option<State> {
    if !f.is(0x0B05, &[0x1B84, 0x1AFA, 0x1D41, 0x1E6B]) || (f.page, f.usage, f.part) != (0xFF00, 1, Some(3)) || !f.own(64, 64) {
        return None;
    }
    let port = talk(&f.path)?;
    Some(match port.query(f, &[0xCC, 0x12, 7], 800, asus_value) {
        Some(Some((_, v))) if v <= 100 => State::Level(v, port.query(f, &[0xCC, 0x12, 8], 500, |g| asus_value_of(g, 8)).flatten().is_some_and(|g| g.0 == 1)),
        Some(None) => State::Off,
        _ => State::Asleep,
    })
}

fn asus_value(g: &[u8]) -> Option<Option<(u8, u8)>> {
    asus_value_of(g, 7)
}

/// Внутри None: выключены.
fn asus_value_of(g: &[u8], what: u8) -> Option<Option<(u8, u8)>> {
    if g[0] != 0xCC {
        return None;
    }
    if g[1..3] == [0xFF, 0xAA] || g[1..3] == [0x12, what] && g[5..7] == [0xFF, 0xAA] {
        return Some(None);
    }
    (g[1..3] == [0x12, what]).then(|| Some((g[5], g[6])))
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    const OWN: [fn(&Face) -> Option<State>; 11] = [cloud3, cloud2, kingston, alpha, flight, cloud3s, void, bragi, cheap, jbl, asus];
    all.iter().filter_map(|f| {
        let state = OWN.iter().find_map(|own| own(f))?;
        Some(Cell { kind: Kind::Phones, name: title(&f.path).unwrap_or_default(), state })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn answers() {
        assert_eq!((cloud3_level(&hex("66 89 0F 3C 49")), cloud3_level(&hex("66 89 00 00 00")), cloud3_level(&hex("66 0D 0F 3C 49"))), (Some(73), None, None));
        assert_eq!([2900, 3785, 3970, 4200].map(flight_state), [State::Off, State::Level(50, false), State::Level(100, false), State::Level(0, true)]);
        assert_eq!(void_state(&hex("64 00 C1 B1 01")), Some(State::Level(65, false)), "старший бит это микрофон");
        assert_eq!((void_state(&hex("64 00 64 B1 05")), void_state(&hex("64 00 00 21 00"))), (Some(State::Level(0, true)), Some(State::Off)));
        // настоящий ответ HS80 MAX, 42 %
        assert_eq!(bragi_value(&hex("01 01 02 00 A4 01")), Some(Some(420)));
        assert_eq!((bragi_value(&hex("01 00 02 00 A4 01")), bragi_value(&hex("03 01 01 0F 00 A4 01"))), (Some(None), None));
    }

    #[test]
    fn others() {
        // настоящие ответы FIFINE и MCHOSE
        assert_eq!((cheap_state(&hex("55 65 50 02 02 00 00 FF")), cheap_state(&hex("55 65 64 02"))), (Some(State::Level(80, false)), Some(State::Level(100, false))));
        assert_eq!((cheap_state(&hex("55 65 40 03")), cheap_state(&hex("55 0A"))), (Some(State::Level(64, true)), Some(State::Off)));
        assert_eq!((asus_value(&hex("CC 12 07 00 00 05 40")), asus_value(&hex("CC FF AA")), asus_value(&hex("CC 12 08 00 00 01"))), (Some(Some((5, 64))), Some(None), None));
    }

    #[test]
    fn states() {
        assert_eq!(state(Some(40), || panic!("лишний вопрос"), || true), State::Level(40, true));
        assert_eq!(state(None, || Some(false), || panic!("лишний вопрос")), State::Off);
        assert_eq!(state(Some(0), || None, || true), State::Asleep);
    }
}
