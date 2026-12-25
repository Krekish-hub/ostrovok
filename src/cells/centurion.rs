//! Новые наушники Logitech: PRO X 2, PRO X 3, G522, G325, ASTRO A20 X. Готовый процент, но спрашивать надо через «мост» приёмника.
//! Описание: battery-hub (MIT). Ничего, кроме поиска и вопроса о заряде, не шлём.
use super::hid::{talk, title, Face, Port};
use super::{Cell, Kind, State};

/// Наш номер, по нему узнаём свой ответ.
const MARK: u8 = 6;

/// Начало сообщения у модели.
fn start(pid: u16) -> Option<&'static [u8]> {
    match pid {
        0x0AF7 => Some(&[0x51]),
        0x0B18 | 0x0B21 | 0x0B45 | 0x0B35 => Some(&[0x50, 0x23]),
        _ => None,
    }
}

fn frame(start: &[u8], body: &[u8]) -> Vec<u8> {
    [start, &[body.len() as u8 + 1, 0], body].concat()
}

/// Тело сообщения. Куски длинных пропускаем: заряд помещается в одно.
fn body<'a>(start: &[u8], got: &'a [u8]) -> Option<&'a [u8]> {
    // второй байт начала это адрес, в ответе он бывает другим
    let at = start.len();
    let long = (*got.get(at)? as usize).checked_sub(1)?;
    (got[0] == start[0] && *got.get(at + 1)? == 0).then(|| got.get(at + 2..at + 2 + long))?
}

/// Наушники за мостом `bridge`: что спросить у них самих.
fn inner(bridge: u8, ask: &[u8]) -> Vec<u8> {
    [&[bridge, 0x10 | MARK, 0, ask.len() as u8], ask].concat()
}

/// Ответ наушников на вопрос к месту `at`. Внутри None: они выключены.
fn heard<'a>(bridge: u8, at: u8, b: &'a [u8]) -> Option<Option<&'a [u8]>> {
    if b.len() >= 3 && b[0] == 0xFF && b[1] == bridge || b.starts_with(&[bridge, 0, 0, 0]) {
        return Some(None);
    }
    (b.len() > 7 && b[0] == bridge && b[1] == 0x10 && b[5] == at && b[6] == MARK).then(|| Some(&b[7..]))
}

fn state(b: &[u8]) -> Option<State> {
    let v = *b.first()?;
    (v <= 100).then(|| State::Level(v, matches!(b.get(2), Some(1..=3))))
}

fn talks(port: &Port, f: &Face, start: &[u8]) -> Option<State> {
    let ask = |b: &[u8], good: &dyn Fn(&[u8]) -> Option<Vec<u8>>| port.query(f, &frame(start, b), 1000, |got| body(start, got).and_then(good));
    let bridge = ask(&[0, MARK, 0, 3], &|b| (b.len() > 2 && b[..2] == [0, MARK]).then(|| vec![b[2]]))?[0];
    if bridge == 0 {
        return None;
    }
    let far = |at: u8, q: &[u8]| ask(&inner(bridge, q), &|b| heard(bridge, at, b).map(|v| v.map_or(vec![], |v| v.to_vec())));
    let place = far(0, &[0, 0, MARK, 1, 4])?;
    match place.first() {
        None => Some(State::Off),
        Some(0) => None,
        Some(at) => far(*at, &[0, *at, MARK]).map(|v| if v.is_empty() { State::Off } else { state(&v).unwrap_or(State::Asleep) }),
    }
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    all.iter().filter(|f| f.vid == 0x046D && (f.page, f.usage) == (0xFFA0, 1) && f.own(64, 64)).filter_map(|f| {
        let start = start(f.pid)?;
        let state = talks(&talk(&f.path)?, f, start).unwrap_or(State::Asleep);
        Some(Cell { kind: Kind::Phones, name: title(&f.path).unwrap_or_default(), state })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn frames() {
        let start = [0x50, 0x23];
        // байты вопросов из описания, мост 3, заряд на месте 5
        assert_eq!(frame(&start, &[0, MARK, 0, 3]), [0x50, 0x23, 5, 0, 0, 6, 0, 3]);
        assert_eq!(frame(&start, &inner(3, &[0, 0, MARK, 1, 4])), [0x50, 0x23, 0x0A, 0, 3, 0x16, 0, 5, 0, 0, 6, 1, 4]);
        assert_eq!(frame(&start, &inner(3, &[0, 5, MARK])), [0x50, 0x23, 8, 0, 3, 0x16, 0, 3, 0, 5, 6]);
    }

    #[test]
    fn answers() {
        // настоящий ответ PRO X 2, 50 %; номер в нём чужой (0A), меняем на свой
        let mut got = hex("51 0B 00 03 10 00 06 00 04 0A 32 32 00");
        assert_eq!(heard(3, 4, body(&[0x51], &got).unwrap()), None, "ответ другой программе");
        got[9] = MARK;
        let b = body(&[0x51], &got).unwrap();
        assert_eq!(heard(3, 4, b).unwrap().and_then(state), Some(State::Level(50, false)));
        assert_eq!(heard(3, 4, &[3, 0x16, 0]), None, "подтверждение пропускаем");
        assert_eq!(heard(3, 4, &[0xFF, 3, 0x16, 5]), Some(None), "выключены");
        got[2] = 1;
        assert_eq!((body(&[0x51], &got), body(&[0x51], &[0x51, 0, 0])), (None, None));
    }
}
