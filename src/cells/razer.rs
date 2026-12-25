//! Razer: отчёт свойств на 90 байт. Команды с битом 80 только читают, без него записывают, их не шлём никогда.
//! По описаниям MIT-проектов xzeldon/razer-battery-report и qu1ncky/BatteryTray.
use super::hid::{quiet, title, Face, Port};
use super::{Cell, Kind, State};
use std::time::Duration;

const LEVEL: u8 = 0x80;
const CABLE: u8 = 0x84;

/// Метка, на которую отзывается модель. Незнакомых не перебираем: молчим.
fn mark(pid: u16) -> Option<u8> {
    const OLD: &[u16] = &[0x59, 0x5A, 0x72, 0x73, 0x7C, 0x7D];
    const FIRST: &[u16] = &[0x1F, 0x24, 0x25, 0x32, 0x3E, 0x3F, 0x44, 0x45, 0x7A, 0x7B, 0x83];
    const REST: &[u16] = &[
        0x62, 0x6F, 0x70, 0x77, 0x80, 0x86, 0x88, 0x8F, 0x90, 0x94, 0x95, 0x9A, 0x9C, 0x9E, 0x9F, 0xA5, 0xA6, 0xA7, 0xA8, 0xAA, 0xAB, 0xAF, 0xB0, 0xB3, 0xB4, 0xB6, 0xB7, 0xB8, 0xB9,
        0xBE, 0xBF, 0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC7, 0xC8, 0xCC, 0xCD, 0xD0, 0xD1, 0xD3, 0xD4, 0xD6, 0xD7, 0xDA, 0xDB, 0xDE, 0xDF, 0xE0, 0xE2, 0xE3, 0xE5, 0xE6, 0xE7, 0xE8,
    ];
    [(OLD, 0x3F), (FIRST, 0xFF), (REST, 0x1F)].into_iter().find(|(list, _)| list.contains(&pid)).map(|m| m.1)
}

/// Мыши на батарейках: про зарядку не спрашиваем.
const PLAIN: &[u16] = &[0x62, 0x83, 0x94, 0x95, 0xE0, 0x9C, 0xB4, 0xB8, 0xB9, 0xD3, 0xD4];
/// У этих управление в четвёртой части устройства, у остальных в первой.
const FOURTH: &[u16] = &[0xE2, 0xE3, 0xE5, 0xE6, 0xE8];

fn check(m: &[u8]) -> u8 {
    m[3..89].iter().fold(0, |a, b| a ^ b)
}

fn ask(mark: u8, act: u8) -> [u8; 91] {
    let mut m = [0u8; 91];
    (m[2], m[6], m[7], m[8]) = (mark, 2, 7, act);
    m[89] = check(&m);
    m
}

#[derive(Debug, PartialEq)]
enum Reply {
    Value(u8),
    Asleep,
    /// Не умеет: спрашивать снова незачем.
    Never,
}

/// None: занято или ответ чужой, программа Razer разговаривает в том же канале.
fn reply(got: &[u8], mark: u8, act: u8) -> Option<Reply> {
    if got.len() != 91 || (got[2], got[7], got[8]) != (mark, 7, act) {
        return None;
    }
    match got[1] {
        2 if got[89] == check(got) => Some(Reply::Value(got[10])),
        4 => Some(Reply::Asleep),
        3 | 5 => Some(Reply::Never),
        _ => None,
    }
}

fn talk(port: &Port, pid: u16, mark: u8, act: u8) -> Option<Reply> {
    if !port.set_feature(&ask(mark, act), 91) {
        return None;
    }
    let wait = match pid { 0x62 | 0x94 | 0x95 => 400, 0xE8 => 100, _ => 60 };
    std::thread::sleep(Duration::from_millis(wait));
    (0..5).find_map(|n| {
        std::thread::sleep(Duration::from_millis(20 * n));
        port.feature(0, 91).and_then(|got| reply(&got, mark, act))
    })
}

fn percent(v: u8) -> u8 {
    (v as u32 * 100 / 255) as u8
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter(|f| f.vid == 0x1532 && (f.page, f.usage) == (1, 2) && f.feature == 91).filter_map(|f| {
        let mark = mark(f.pid).filter(|_| f.part.unwrap_or(0) == if FOURTH.contains(&f.pid) { 3 } else { 0 })?;
        let port = quiet(&f.path)?;
        let state = match talk(&port, f.pid, mark, LEVEL) {
            Some(Reply::Value(v)) => {
                let on = !PLAIN.contains(&f.pid) && matches!(talk(&port, f.pid, mark, CABLE), Some(Reply::Value(v)) if v > 0);
                State::Level(percent(v), on)
            }
            Some(Reply::Never) => return None,
            _ => State::Asleep,
        };
        Some(Cell { kind: Kind::Mouse, name: title(&f.path).unwrap_or_default(), state })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        let m = ask(0x1F, LEVEL);
        assert_eq!((&m[..9], m[89], ask(0x3F, CABLE)[89]), (&[0u8, 0, 0x1F, 0, 0, 0, 2, 7, 0x80][..], 0x85, 0x81), "байты из описания");
        let mut got = m;
        (got[1], got[10]) = (2, 191);
        assert_eq!(reply(&got, 0x1F, LEVEL), None, "сумма не сошлась");
        got[89] = check(&got);
        assert_eq!((reply(&got, 0x1F, LEVEL), percent(191), percent(255)), (Some(Reply::Value(191)), 74, 100));
        assert_eq!(reply(&got, 0x1F, CABLE), None, "ответ на другой вопрос");
        got[1] = 4;
        assert_eq!(reply(&got, 0x1F, LEVEL), Some(Reply::Asleep));
        assert_eq!([0x7D, 0x7A, 0xB7, 0x1234].map(mark), [Some(0x3F), Some(0xFF), Some(0x1F), None]);
    }
}
