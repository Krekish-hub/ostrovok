//! Logitech: протокол HID++ 2.0, общий для мышей, клавиатур и наушников. Описание открыла сама Logitech.
//! Вещь сама говорит, что умеет: спрашиваем номер нужной возможности, а потом её же про заряд. Ничего не меняем.
use super::hid::{talk, title, Face, Port};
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

/// Заряд по напряжению: у батарей разных наушников кривые расходятся на треть. Общая из cheddar, остальные округлены из battery-hub (MIT).
fn by_volts(pid: u16, mv: u16) -> u8 {
    super::curve(match pid {
        0x0AFE => &[(3460, 0), (3626, 5), (3688, 20), (3725, 30), (3768, 50), (3797, 70), (3836, 90), (3871, 100)],
        0x0AB5 => &[(3341, 0), (3630, 5), (3675, 10), (3725, 20), (3759, 30), (3783, 40), (3818, 50), (3875, 60), (3944, 70), (4001, 80), (4086, 90), (4175, 100)],
        0x0B1F => &[(3309, 0), (3640, 5), (3681, 10), (3719, 20), (3752, 30), (3780, 40), (3804, 50), (3837, 60), (3902, 70), (3961, 80), (4024, 90), (4107, 100)],
        0x0AA7 | 0x0AAA | 0x0ABA | 0x0AFB | 0x0AFC => &[(3293, 0), (3427, 5), (3549, 10), (3661, 20), (3707, 30), (3736, 40), (3759, 50), (3789, 60), (3838, 70), (3916, 80), (3993, 90), (4102, 100)],
        _ => &[(3500, 0), (3650, 10), (3700, 20), (3740, 30), (3770, 40), (3800, 50), (3840, 60), (3900, 70), (3970, 80), (4050, 90), (4150, 100)],
    }, mv)
}

/// Ответ возможности `id` про заряд.
fn power(pid: u16, id: u16, d: &[u8; 16]) -> Option<(u8, bool)> {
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
        0x1001 => (2500..=5000).contains(&mv).then(|| (by_volts(pid, mv), d[2] & 0x80 != 0 && d[2] & 7 < 2)),
        // 0F: данных пока нет
        0x1F20 => (d[2] & 1 != 0 && d[2] != 0x0F && (2500..=5000).contains(&mv)).then(|| (by_volts(pid, mv), d[2] & 2 != 0)),
        _ => None,
    }
}

/// Заряд вещи. `Err`: она не слышит, `Ok(None)`: слышит, но заряда не знает.
fn level(pid: u16, ask: &mut Ask) -> Result<Option<(u8, bool)>, Reply> {
    for id in POWER {
        let Some(f) = number(ask, id)? else { continue };
        match ask(f, (id == 0x1004) as u8, [0; 3]) {
            Reply::Good(d) => return Ok(power(pid, id, &d)),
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
    // G435 не трогаем: от вопроса у них рвётся звук
    let theirs = f.vid == 0x046D && !(0x0800..0x0A00).contains(&f.pid) && !matches!(f.pid, 0x0ACB | 0x0ADF) || (f.vid, f.pid) == (0x17EF, 0x6042);
    let page = f.page == 0xFF00 && f.usage == usage || f.page == 0xFF43 && f.usage & 0xFF == usage || f.pid == 0x0AC4 && (f.page, f.usage, usage) == (0x0C, 1, 2);
    theirs && page && (f.input, f.output) == (len, len) && !f.air()
}

/// Наушники о своём виде говорят не всегда, зато у них свои номера.
fn headset(f: &Face) -> bool {
    f.vid == 0x046D && matches!(f.pid >> 8, 0x0A | 0x0B)
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    /// Кто за каким приёмником: спящая вещь о себе не расскажет.
    static KNOWN: Mutex<Option<HashMap<(String, u8), (Kind, String)>>> = Mutex::new(None);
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
            let state = match level(f.pid, &mut ask) {
                Ok(Some((v, on))) => State::Level(v, on),
                Ok(None) => continue,
                // приёмник наушников на месте, а сами они выключены
                Err(Reply::Refused(_)) if headset(f) => State::Off,
                Err(_) => State::Asleep,
            };
            // за это место мог сесть кто-то другой: пока вещь не спит, спрашиваем имя заново
            if matches!(state, State::Level(..)) {
                if let Some(who) = about(&mut ask) {
                    known.insert(key.clone(), who);
                }
            }
            let who = known.get(&key).cloned().or_else(|| headset(f).then(|| (Kind::Phones, title(&f.path).unwrap_or_default())));
            out.extend(who.map(|(kind, name)| Cell { kind: if headset(f) { Kind::Phones } else { kind }, name, state }));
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
        assert_eq!(level(0, &mut mouse), Ok(Some((64, false))));
        assert_eq!(about(&mut mouse), Some((Kind::Mouse, "PRO X SUPERLIGHT 2".into())));
        let mut phones = fake(&[0x0005, 0x1F20], |id, act, _| match (id, act) {
            (5, 0) => start(&[4]),
            (5, 1) => start(b"G733"),
            (5, 2) => start(&[8]),
            _ => start(&[0x0F, 0xA0, 3]),
        });
        assert_eq!((level(0, &mut phones), about(&mut phones)), (Ok(Some((83, true))), Some((Kind::Phones, "G733".into()))));
        assert_eq!(level(0, &mut |_, _, _| Reply::Refused(9)), Err(Reply::Refused(9)));
        assert_eq!(level(0, &mut fake(&[5], |_, _, _| [0; 16])), Ok(None), "по проводу и без батареи");
    }

    #[test]
    fn powers() {
        assert_eq!(power(0, 0x1004, &start(&[0, 8, 1])), Some((100, true)));
        assert_eq!(power(0, 0x1000, &start(&[50, 30, 0])), Some((50, false)));
        assert_eq!((power(0, 0x1000, &start(&[0, 0, 1])), power(0, 0x1000, &start(&[0, 0, 3]))), (Some((0, true)), Some((100, true))));
        assert_eq!(power(0, 0x1001, &start(&[0x10, 0x68, 0x80])), Some((100, true)));
        assert_eq!(power(0, 0x1001, &start(&[0x0E, 0xD8, 0])), Some((50, false)));
        assert_eq!(power(0, 0x1F20, &start(&[0x0F, 0, 0])), None, "наушники выключены");
        assert_eq!((by_volts(0x0AFE, 3768), by_volts(0x0ABA, 3759), by_volts(0, 3825)), (50, 50, 56));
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
