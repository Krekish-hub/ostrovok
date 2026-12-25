//! Logitech: протокол HID++ 2.0, общий для мышей, клавиатур и наушников. Описание открыла сама Logitech.
//! Вещь сама говорит, что умеет: спрашиваем номер нужной возможности, а потом её же про заряд. Ничего не меняем.
use super::hid::{talk, Face, Port};
use super::{Cell, Kind, State};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const NAME: u16 = 0x0005;
/// Возможности, которые знают заряд: от точной к грубой.
const POWER: [u16; 4] = [0x1004, 0x1000, 0x1001, 0x1F20];
/// Наша метка в вопросе: по ней отличаем свои ответы от ответов программе Logitech. Чужие метки: 1, 7, 8, A, B, C, D, F.
const MARK: u8 = 0x0E;

#[derive(Debug, PartialEq)]
enum Reply {
    Good([u8; 16]),
    /// Приёмник ответил, что вещи нет или она не слышит.
    Refused(u8),
    Silent,
}

/// Вопрос: возможность, действие, что уточняем.
type Ask<'a> = dyn FnMut(u8, u8, [u8; 3]) -> Reply + 'a;

/// Свой ли это ответ. `got`: длинное сообщение 0x11 или короткое 0x10.
fn reply(got: &[u8], slot: u8, feature: u8, act: u8) -> Option<Reply> {
    let own = act << 4 | MARK;
    if got.len() < 7 || got[1] != slot {
        return None;
    }
    if got[0] == 0x11 && got.len() >= 20 && got[2] == feature && got[3] == own {
        return Some(Reply::Good(got[4..20].try_into().ok()?));
    }
    // отказ приёмника 0x8F, отказ самой вещи 0xFF
    ((got[2] == 0x8F || got[2] == 0xFF) && got[3] == feature && got[4] == own).then_some(Reply::Refused(got[5]))
}

/// Номер возможности у этой вещи: у каждой модели свой.
fn number(ask: &mut Ask, id: u16) -> Result<Option<u8>, Reply> {
    match ask(0, 0, [(id >> 8) as u8, id as u8, 0]) {
        Reply::Good(d) => Ok((d[0] != 0).then_some(d[0])),
        bad => Err(bad),
    }
}

/// Что это за вещь и как она себя называет.
fn about(ask: &mut Ask) -> Option<(Kind, String)> {
    let f = number(ask, NAME).ok()??;
    let Reply::Good(kind) = ask(f, 2, [0; 3]) else { return None };
    let kind = match kind[0] {
        0 | 2 => Kind::Keys,
        3..=5 => Kind::Mouse,
        8 => Kind::Phones,
        _ => return None,
    };
    let Reply::Good(size) = ask(f, 0, [0; 3]) else { return None };
    let (size, mut name) = ((size[0] as usize).min(48), Vec::new());
    while name.len() < size {
        let Reply::Good(part) = ask(f, 1, [name.len() as u8, 0, 0]) else { break };
        name.extend(part);
    }
    name.truncate(size);
    Some((kind, String::from_utf8_lossy(&name).trim_matches(['\0', ' ']).to_string()))
}

/// Проценты по напряжению литиевой батареи: обычная кривая разряда под слабой нагрузкой.
pub fn by_volts(mv: u16) -> u8 {
    const LINE: [(u16, u8); 9] = [(3300, 0), (3600, 5), (3700, 12), (3750, 25), (3800, 40), (3870, 60), (3980, 75), (4080, 88), (4170, 100)];
    let at = LINE.partition_point(|p| p.0 <= mv);
    if at == 0 || at == LINE.len() {
        return if at == 0 { 0 } else { 100 };
    }
    let (a, b) = (LINE[at - 1], LINE[at]);
    a.1 + ((mv - a.0) as u32 * (b.1 - a.1) as u32 / (b.0 - a.0) as u32) as u8
}

/// Ответ возможности `id` про заряд.
fn power(id: u16, d: &[u8; 16]) -> Option<(u8, bool)> {
    let mv = u16::from_be_bytes([d[0], d[1]]);
    match id {
        0x1004 => {
            // старые модели процентов не знают, только ступень
            let v = match (d[0], d[1]) {
                (1..=100, _) => d[0],
                (0, s) if s & 8 != 0 => 100,
                (0, s) if s & 4 != 0 => 50,
                (0, s) if s & 2 != 0 => 20,
                (0, s) if s & 1 != 0 => 5,
                _ => return None,
            };
            Some((v, (1..=3).contains(&d[2])))
        }
        // пока заряжается, часть моделей процент не сообщает: тогда ноль
        0x1000 => (d[0] <= 100).then(|| (if d[2] == 3 { 100 } else { d[0] }, (1..=4).contains(&d[2]))),
        0x1001 => (2500..=5000).contains(&mv).then(|| (by_volts(mv), d[2] & 0x80 != 0 && d[2] & 7 < 2)),
        0x1F20 => (d[2] & 1 != 0 && (2500..=5000).contains(&mv)).then(|| (by_volts(mv), d[2] & 2 != 0)),
        _ => None,
    }
}

/// Заряд вещи. `Err`: она не слышит, `Ok(None)`: слышит, но заряда не знает.
fn level(ask: &mut Ask) -> Result<Option<(u8, bool)>, Reply> {
    for id in POWER {
        let Some(f) = number(ask, id)? else { continue };
        match ask(f, (id == 0x1004) as u8, [0; 3]) {
            Reply::Good(d) => return Ok(power(id, &d)),
            bad => return Err(bad),
        }
    }
    Ok(None)
}

/// Разговор с одной вещью за приёмником.
fn question(long: (&Port, usize), short: Option<(&Port, usize)>, slot: u8, feature: u8, act: u8, more: [u8; 3]) -> Reply {
    if !long.0.send(&[0x11, slot, feature, act << 4 | MARK, more[0], more[1], more[2]], long.1) {
        return Reply::Silent;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        // ответы приходят в длинный канал, а отказы приёмника в короткий
        for (port, len, ms) in [Some((long.0, long.1, 40)), short.map(|s| (s.0, s.1, 5))].into_iter().flatten() {
            if let Some(r) = port.hear(len, ms).and_then(|got| reply(&got, slot, feature, act)) {
                return r;
            }
        }
    }
    Reply::Silent
}

fn own(f: &Face, usage: u16, len: usize) -> bool {
    // 0800–09FF это камеры, некоторые от вопросов виснут. 17EF:6042 тот же приёмник под маркой Lenovo
    let theirs = f.vid == 0x046D && !(0x0800..0x0A00).contains(&f.pid) || (f.vid, f.pid) == (0x17EF, 0x6042);
    theirs && (f.page == 0xFF00 && f.usage == usage || f.page == 0xFF43 && f.usage & 0xFF == usage) && (f.input, f.output) == (len, len) && !f.air()
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    /// Кто за каким приёмником: спящая вещь о себе не расскажет.
    static KNOWN: Mutex<Option<HashMap<(String, u8), (Kind, String, u8)>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_default();
    let mut out = Vec::new();
    for f in all.iter().filter(|f| own(f, 2, 20)) {
        let whole = f.whole();
        let Some(long) = talk(&f.path) else { continue };
        let short = all.iter().find(|s| own(s, 1, 7) && s.whole() == whole).and_then(|s| talk(&s.path));
        // у приёмников номера C5xx, за каждым до шести вещей; по проводу вещь одна
        let slots = if f.pid >> 8 == 0xC5 || f.vid == 0x17EF { 1..=6 } else { 0xFF..=0xFF };
        for slot in slots {
            let mut ask = |feature, act, more| question((&long, 20), short.as_ref().map(|s| (s, 7)), slot, feature, act, more);
            let key = (whole.clone(), slot);
            let heard = match level(&mut ask) {
                Ok(None) => continue,
                Ok(v) => v,
                Err(_) => None,
            };
            // за это место мог сесть кто-то другой: пока вещь не спит, спрашиваем имя заново
            if let Some((v, _)) = heard {
                if let Some((kind, name)) = about(&mut ask) {
                    let last = known.get(&key).filter(|k| k.1 == name).map_or(0, |k| k.2);
                    known.insert(key.clone(), (kind, name, if v > 0 { v } else { last }));
                }
            }
            if let Some((kind, name, last)) = known.get(&key).cloned() {
                // заряжается, но сколько, не говорит: показываем, сколько было
                let state = heard.filter(|_| last > 0).map_or(State::Asleep, |(v, on)| State::Level(if v > 0 { v } else { last }, on));
                out.push(Cell { kind, name, state });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Вещь понарошку: возможности по порядку и ответы на них.
    fn fake(list: &'static [u16], answer: impl Fn(u16, u8, u8) -> [u8; 16]) -> impl FnMut(u8, u8, [u8; 3]) -> Reply {
        move |f, act, more| {
            let mut d = [0u8; 16];
            if f == 0 {
                let id = u16::from_be_bytes([more[0], more[1]]);
                d[0] = list.iter().position(|i| *i == id).map_or(0, |n| n as u8 + 1);
                return Reply::Good(d);
            }
            Reply::Good(answer(list[f as usize - 1], act, more[0]))
        }
    }

    fn start(bytes: &[u8]) -> [u8; 16] {
        let mut d = [0u8; 16];
        d[..bytes.len()].copy_from_slice(bytes);
        d
    }

    #[test]
    fn talks() {
        let mut mouse = fake(&[0x0003, 0x0005, 0x1004], |id, act, from| match (id, act) {
            (5, 0) => start(&[18]),
            (5, 1) => start(&b"PRO X SUPERLIGHT 2"[from as usize..][..(18 - from as usize).min(16)]),
            (5, 2) => start(&[3]),
            (0x1004, 1) => start(&[64, 4, 0, 0]),
            other => panic!("лишний вопрос {other:?}"),
        });
        assert_eq!(level(&mut mouse), Ok(Some((64, false))));
        assert_eq!(about(&mut mouse), Some((Kind::Mouse, "PRO X SUPERLIGHT 2".into())));
        let mut phones = fake(&[0x0005, 0x1F20], |id, act, _| match (id, act) {
            (5, 0) => start(&[4]),
            (5, 1) => start(b"G733"),
            (5, 2) => start(&[8]),
            _ => start(&[0x0F, 0xA0, 3]),
        });
        assert_eq!((level(&mut phones), about(&mut phones)), (Ok(Some((77, true))), Some((Kind::Phones, "G733".into()))));
        assert_eq!(level(&mut |_, _, _| Reply::Refused(9)), Err(Reply::Refused(9)));
        assert_eq!(level(&mut fake(&[5], |_, _, _| [0; 16])), Ok(None), "по проводу и без батареи");
    }

    #[test]
    fn powers() {
        assert_eq!(power(0x1004, &start(&[0, 8, 1])), Some((100, true)));
        assert_eq!(power(0x1000, &start(&[50, 30, 0])), Some((50, false)));
        assert_eq!((power(0x1000, &start(&[0, 0, 1])), power(0x1000, &start(&[0, 0, 3]))), (Some((0, true)), Some((100, true))));
        assert_eq!(power(0x1001, &start(&[0x10, 0x68, 0x80])), Some((100, true)));
        assert_eq!(power(0x1001, &start(&[0x0E, 0xD8, 0])), Some((40, false)));
        assert_eq!(power(0x1F20, &start(&[0x0F, 0, 0])), None, "наушники выключены");
        assert_eq!([3000, 3300, 3750, 4170, 4300].map(by_volts), [0, 0, 25, 100, 100]);
    }

    #[test]
    fn replies() {
        let mut long = [0u8; 20];
        long[..7].copy_from_slice(&[0x11, 1, 6, 0x1E, 64, 4, 0]);
        assert_eq!(reply(&long, 1, 6, 1), Some(Reply::Good(start(&[64, 4]))));
        assert_eq!(reply(&long, 2, 6, 1), None, "ответ от другой вещи");
        long[3] = 0x1D;
        assert_eq!(reply(&long, 1, 6, 1), None, "ответ программе Logitech");
        // настоящий отказ спящей вещи, с нашей меткой
        assert_eq!(reply(&[0x10, 1, 0x8F, 0, 0x0E, 9, 0], 1, 0, 0), Some(Reply::Refused(9)));
    }
}
