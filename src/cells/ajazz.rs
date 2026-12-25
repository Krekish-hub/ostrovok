//! Мыши AJAZZ. Приёмники у них шести семейств, у каждого свой запрос состояния.
//! Больше ничего мышам не отправляем: другими командами меняются их настройки.
//! Форматы описаны в открытых проектах (MIT): Ahmed-Samir69/aj159-battery, wildesPepega/ajazz-dpi,
//! victorSilvaGuedes/ajazz-battery-monitor, Smax06/ajazz-mouse-battery-bar, Wachitugo/cheddar,
//! Rafael-Ibarra-Beltran/aj159-battery-plasmoid, werquess/ajazz-aj139-macos, GetTheNya/Aj179PStat.
use super::hid::{quiet, talk, Face};
use super::{Cell, Kind, State};
use std::time::Duration;

type Level = Option<(u8, bool)>;

/// AJ159, AJ159P, AJ179, AJ179P MC: отчёт 33 байта, команда 10.
fn info_33(got: &[u8]) -> Level {
    let len = got[4] as usize;
    if got[1] != 0x10 || got[2] != 0 || !(10..=27).contains(&len) {
        return None;
    }
    let data = &got[5..5 + len];
    let sum = data.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    (sum == got[32] && (1..=100).contains(&data[9])).then(|| (data[9], data[8] == 1))
}

/// AJ139 Pro: отчёт 17 байт, команда 4, сумма дополняет до 55.
fn power_17(got: &[u8]) -> Level {
    let sum = got[..16].iter().fold(0x55u8, |a, b| a.wrapping_sub(*b));
    (got[0] == 9 && got[1] == 4 && got[2] == 0 && sum == got[16] && got[6] <= 100).then(|| (got[6], got[7] != 0))
}

/// AJ159 NL: отчёт 64 байта, команда 5.
fn info_64(got: &[u8]) -> Level {
    (got[0] == 6 && got[1] == 5 && (1..=100).contains(&got[13])).then(|| (got[13], got[14] == 1))
}

/// Часть AJ159 и AJ179P: отчёт свойств 0C, 33 байта.
fn feature_33(got: &[u8]) -> Level {
    (got[0] == 0x0C && got[2] == 0x20 && got[6] != 0 && (1..=100).contains(&got[0x12])).then(|| (got[0x12], got[0x13] == 1))
}

/// AJ139 V2 MC: 64 байта после номера отчёта, команда 30.
fn info_65(got: &[u8]) -> Level {
    (got[1] == 0xAA && got[2] == 0x30 && (1..=100).contains(&got[9])).then(|| (got[9], got[10] != 0))
}

fn is(f: &Face, ids: &[(u16, u16)]) -> bool {
    ids.contains(&(f.vid, f.pid))
}

/// AJ159 APEX, AJ179 (приёмник «2.4G 8K»). Служебный канал: страница FFFF, назначение 2.
/// Клавиатуры AJAZZ того же производителя, поэтому берём только известные номера.
fn apex(f: &Face) -> Level {
    let port = quiet(&f.path)?;
    if !port.set_feature(&[0, 0xF7], f.feature) {
        return None;
    }
    std::thread::sleep(Duration::from_millis(30));
    let got = port.feature(5, f.feature)?;
    // сразу после пробуждения перед зарядом бывает мусор
    (got[0] == 5 && got[1] == 0 && got[2] == 0 && (1..=100).contains(&got[3])).then(|| (got[3], got[10] == 1))
}

fn ask_33(f: &Face) -> Level {
    let port = talk(&f.path)?;
    port.send(&[0, 0x10, 0, 1], 33).then(|| port.answer(33, info_33))?
}

fn ask_64(f: &Face) -> Level {
    let port = talk(&f.path)?;
    port.set_output(&[6, 5], 64).then(|| port.answer(64, info_64))?
}

fn ask_feature(f: &Face) -> Level {
    let port = quiet(&f.path)?;
    // приёмник пропускает запрос с тем же номером, что и прошлый
    let turn = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| (t.as_millis() / 100 % 255) as u8 + 1);
    if !port.set_feature(&[0x0C, 1, 0x20, 0, turn], 33) {
        return None;
    }
    (0..5).find_map(|_| {
        std::thread::sleep(Duration::from_millis(60));
        port.feature(0x0C, 33).and_then(|got| feature_33(&got))
    })
}

fn ask_65(f: &Face) -> Level {
    let port = talk(&f.path)?;
    port.send(&[0, 0x55, 0x30, 0xA5, 0x2E, 0x2E], 65).then(|| port.answer(65, info_65))?
}

/// У AJ139 Pro спрашивают в одном канале, а отвечают в другом.
fn ask_17(all: &[&Face]) -> Option<Level> {
    let ear = all.iter().find(|f| f.page == 0xFF01 && f.input == 17)?;
    let mouth = all.iter().find(|f| f.page == 0xFF02 && f.usage == 2 && f.feature == 17)?;
    let mut ask = [0u8; 17];
    (ask[0], ask[1], ask[16]) = (8, 4, 0x49);
    Some(talk(&ear.path).zip(talk(&mouth.path)).and_then(|(ear, mouth)| mouth.set_feature(&ask, 17).then(|| ear.answer(17, power_17))?))
}

/// None: таких приёмников нет. Some(None): есть, но мышь молчит.
fn level(all: &[Face]) -> Option<Level> {
    let mut seen = false;
    let mut first = |good: &dyn Fn(&Face) -> bool, ask: fn(&Face) -> Level| {
        all.iter().filter(|f| good(f)).find_map(|f| {
            seen = true;
            ask(f)
        })
    };
    // провод везде первым: пока он подключён, приёмник повторяет старые значения
    let known = first(&|f| is(f, &[(0x3151, 0x5007), (0x3151, 0x402D)]) && f.page == 0xFFFF && f.usage == 2 && f.feature > 10, apex)
        .or_else(|| first(&|f| is(f, &[(0x248A, 0x5C2E), (0x248A, 0x5D2E), (0x248A, 0x5E2E)]) && f.part == Some(2) && (f.input, f.output) == (33, 33), ask_33))
        .or_else(|| first(&|f| is(f, &[(0x249A, 0x5C2F), (0x248A, 0x5C2F)]) && f.part == Some(2) && (f.input, f.output) == (33, 33), ask_33))
        .or_else(|| first(&|f| is(f, &[(0x7768, 0x6426), (0x7768, 0x6D26)]) && f.page == 0xFFB2 && (f.input, f.output) == (64, 64), ask_64))
        .or_else(|| first(&|f| is(f, &[(0x248A, 0x5B2E)]) && f.feature == 33, ask_feature))
        .or_else(|| first(&|f| is(f, &[(0x248A, 0x5B2F)]) && f.feature == 33, ask_feature))
        .or_else(|| first(&|f| is(f, &[(0xA8A4, 0x2255)]) && (f.page, f.usage) == (0xFF01, 0x10) && (f.input, f.output) == (65, 65), ask_65))
        .or_else(|| first(&|f| is(f, &[(0xA8A5, 0x2255)]) && (f.page, f.usage) == (0xFF01, 0x10) && (f.input, f.output) == (65, 65), ask_65));
    if known.is_some() {
        return Some(known);
    }
    let compx: Vec<&Face> = all.iter().filter(|f| is(f, &[(0x25A7, 0xFA7B), (0x25A7, 0xFA7C)])).collect();
    ask_17(&compx).or(seen.then_some(None))
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    level(all).map(|v| Cell { kind: Kind::Mouse, name: "AJAZZ".into(), state: v.map_or(State::Asleep, |(v, on)| State::Level(v, on)) }).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        // настоящий ответ AJ139 Pro из описания протокола
        let mut p = [0u8; 17];
        p[..8].copy_from_slice(&[9, 4, 0, 0, 0, 2, 0x64, 0]);
        p[16] = 0xE2;
        assert_eq!(power_17(&p), Some((100, false)));
        p[6] = 50;
        assert_eq!(power_17(&p), None); // сумма не сошлась

        let mut i = [0u8; 33];
        (i[1], i[4], i[13], i[14]) = (0x10, 11, 1, 73);
        i[32] = 74;
        assert_eq!(info_33(&i), Some((73, true)));
        i[1] = 0x12;
        assert_eq!(info_33(&i), None);

        let mut n = [0u8; 64];
        (n[0], n[1], n[13], n[14]) = (6, 5, 41, 0);
        assert_eq!(info_64(&n), Some((41, false)));

        let mut f = [0u8; 33];
        (f[0], f[2], f[6], f[0x12], f[0x13]) = (0x0C, 0x20, 1, 88, 1);
        assert_eq!(feature_33(&f), Some((88, true)));

        let mut m = [0u8; 65];
        (m[1], m[2], m[9]) = (0xAA, 0x30, 64);
        assert_eq!(info_65(&m), Some((64, false)));
    }
}
