//! Мыши Corsair, ASUS, Glorious, LAMZU, WLmouse, Machenike и родня: по одному вопросу на семейство.
//! Описания: qu1ncky/BatteryTray, Wachitugo/cheddar, lavandiI/lamzu-battery (все MIT).
use super::hid::{quiet, talk, title, Face, Port};
use super::{Cell, Kind, State};
use std::sync::Mutex;

type Level = Option<(u8, bool)>;

fn state(v: Level) -> State {
    v.map_or(State::Asleep, |(v, on)| State::Level(v, on))
}

fn name(f: &Face) -> String {
    title(&f.path).unwrap_or_default()
}

// ---------- Corsair Slipstream ----------

/// Второй байт 2 читает свойство, 1 записывает: такого не шлём никогда.
fn slip(port: &Port, f: &Face, who: u8, what: u8) -> Option<u32> {
    port.query(f, &[0, who, 2, what], 500, |g| slip_reply(g, who)).flatten()
}

/// Внутри None: такого свойства нет.
fn slip_reply(g: &[u8], who: u8) -> Option<Option<u32>> {
    (g[1] == who - 8 && g[2] == 2).then(|| (g[3] == 0).then(|| u32::from_le_bytes([g[4], g[5], g[6], g[7]])))
}

fn slips(all: &[Face]) -> Vec<Cell> {
    const PIDS: &[u16] = &[0x1BA6, 0x1BDC, 0x2B00, 0x1B7F, 0x1B81, 0x1B65, 0x1B66, 0x1B94, 0x1B62, 0x2B07];
    const KEYS: &[u16] = &[0x1B6E, 0x1BAB, 0x1BB6, 0x1BD3, 0x2B02, 0x2B10, 0x2B11, 0x2B23, 0x2B04];
    /// Кто за приёмником уже отзывался: уснувшего в списке нет.
    static SEEN: Mutex<Vec<(u8, Kind)>> = Mutex::new(Vec::new());
    // в соседнюю часть устройства такой вопрос слать нельзя: мышь перезапускалась. Поэтому совпасть должно всё
    let Some(f) = all.iter().find(|f| f.is(0x1B1C, PIDS) && (f.page, f.usage, f.part) == (0xFF42, 1, Some(1)) && f.own(65, 65)) else { return vec![] };
    let Some(port) = talk(&f.path) else { return vec![] };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let here = slip(&port, f, 8, 0x36).unwrap_or(0);
    let mut out = Vec::new();
    for n in 1..=7u8 {
        let mut level = None;
        if here >> n & 1 != 0 {
            let who = 8 + n;
            let kind = match slip(&port, f, who, 0x12) {
                Some(pid) if KEYS.contains(&(pid as u16)) => Kind::Keys,
                Some(_) => Kind::Mouse,
                None => continue,
            };
            seen.retain(|s| s.0 != n);
            seen.push((n, kind));
            // ответ не говорит, о чём он, а программа Corsair спрашивает там же: верим двум близким
            let two = slip(&port, f, who, 0x0F).zip(slip(&port, f, who, 0x0F)).filter(|(a, b)| a.abs_diff(*b) <= 10 && (1..=1000).contains(b));
            level = two.map(|(_, v)| (v.div_ceil(10) as u8, matches!(slip(&port, f, who, 0x10), Some(1 | 3))));
        }
        if let Some((_, kind)) = seen.iter().find(|s| s.0 == n) {
            out.push(Cell { kind: *kind, name: "Corsair".into(), state: state(level) });
        }
    }
    out
}

// ---------- ASUS ROG и TUF ----------

/// Четверти или проценты; None: модель незнакома.
fn quarters(pid: u16) -> Option<bool> {
    const OLD: &[u16] = &[0x18E5, 0x18E3, 0x1960, 0x195E, 0x1A59, 0x1A57, 0x1908, 0x1906, 0x1949, 0x1947, 0x18A0];
    const NEW: &[u16] = &[
        0x197F, 0x197D, 0x1A72, 0x1A70, 0x1B0C, 0x1B0A, 0x1A1A, 0x1A18, 0x1A94, 0x1A92, 0x1A68, 0x1A66, 0x1979, 0x1977, 0x19F4, 0x1A8D, 0x1AF5, 0x1AF3, 0x1C57, 0x1C56, 0x1C5A, 0x1A24, 0x1CD3, 0x1CD5,
        0x1B63, 0x1B67, 0x1C69, 0x1B16, 0x1C0C, 0x1ACE, 0x1AD0,
    ];
    if OLD.contains(&pid) { Some(true) } else { NEW.contains(&pid).then_some(false) }
}

/// Внутри None: спит.
fn rog(g: &[u8], first: u8, quarters: bool) -> Option<Level> {
    if g[0] == first && g[1..3] == [0xFF, 0xAA] {
        return Some(None);
    }
    (g[0] == first && g[1..3] == [0x12, 7]).then(|| {
        let v = if quarters { g[5].checked_mul(25)? } else { g[5] };
        (v <= 100).then_some((v, g[10] != 0))
    })
}

fn rogs(f: &Face) -> Option<Cell> {
    let quarters = quarters(f.pid).filter(|_| f.vid == 0x0B05)?;
    // общий приёмник Omni: у мыши третий отчёт
    let omni = matches!(f.pid, 0x1ACE | 0x1AD0);
    let part = match f.pid { 0x18A0 | 0x1A24 | 0x1ACE | 0x1AD0 => 2, 0x1CD3 | 0x1CD5 => 3, _ => 0 };
    let len = if omni { 64 } else { 65 };
    if f.part.unwrap_or(0) != part || !f.own(len, len) || omni && f.page != 0xFF01 {
        return None;
    }
    let first = if omni { 3 } else { 0 };
    let level = talk(&f.path)?.query(f, &[first, 0x12, 7], 700, |g| rog(g, first, quarters)).flatten();
    Some(Cell { kind: Kind::Mouse, name: name(f), state: state(level) })
}

// ---------- Sinowealth: Glorious, LAMZU, WLmouse, Attack Shark R, MCHOSE A5 ----------

const WEALTH: [(u16, &[u16]); 6] = [
    (0x258A, &[0x2022, 0x2011, 0x2024, 0x2013, 0x2023, 0x2012, 0x2025, 0x2014, 0x2027, 0x2015, 0x2031, 0x2018, 0x2033, 0x2019, 0x2034, 0x201A, 0x2035, 0x201B, 0x2036, 0x201C, 0x2039, 0x201D]),
    (0x37B0, &[0x01, 0x03, 0x0B, 0x0C, 0x05, 0x0D, 0x0E, 0x07, 0x0F, 0x10, 0x09, 0x13, 0x15, 0x11, 0x19, 0x1B, 0x17, 0x1E, 0x1C, 0x1F, 0x23, 0x32, 0x21, 0x30, 0x27, 0x25, 0x2B, 0x2A, 0x28]),
    (0x373E, &[0x1D, 0x1E, 0x1C, 0x16, 0x47, 0x46, 0x22, 0x21, 0x3B, 0x3A, 0x0A, 0x09, 0x39, 0x38, 0x67, 0x66]),
    (0x36A7, &[0xA883, 0xA884, 0xA870, 0xA871, 0xA885, 0xA886, 0xA868, 0xA869, 0xA880, 0xA881, 0xA856, 0xA857, 0xA860, 0xA861, 0xA866, 0xA867, 0xA863, 0xA864, 0xA872, 0xA873, 0xA874, 0xA875, 0xA878, 0xA879, 0xA882]),
    (0x2023, &[0xF013, 0xF015, 0xF019, 0xF017]),
    (0x33E4, &[0x3808, 0x3817, 0x6817, 0x6808, 0x5617, 0x5608, 0x3617, 0x3608]),
];

fn wealth(g: &[u8]) -> Option<Level> {
    // A1 готово. До этого возвращается сам вопрос, а в общем буфере бывает и чужой ответ
    (g[1] == 0xA1 && g[5] == 0 && g[6] == 0x83).then(|| (g[8] <= 100).then_some((g[8], g[7] == 1 || g[7] == 2)))
}

fn wealths(f: &Face) -> Option<Cell> {
    if f.page < 0xFF00 || f.feature != 65 || !WEALTH.iter().any(|(vid, pids)| f.is(*vid, pids)) {
        return None;
    }
    let level = quiet(&f.path)?.trade(f, &[0, 0, 0, 2, 2, 0, 0x83], 0, (80, 6), wealth).flatten();
    Some(Cell { kind: Kind::Mouse, name: name(f), state: state(level) })
}

// ---------- Telink: Machenike L7, Darmoshark M3, Ardor Fury Plus, Keychron ----------

fn telink(g: &[u8]) -> Option<Level> {
    // без отметки «на связи» приёмник повторяет старое
    g.starts_with(&[0x51, 6, 1]).then(|| ((g[10] & 7 == 0 || g[10] & 8 != 0) && g[11] <= 100).then_some((g[11], g[12] == 1)))
}

fn telinks(f: &Face) -> Option<Cell> {
    if !(f.is(0x248A, &[0xFF43, 0xFF4C, 0xFF4E, 0xFF30, 0xFF31, 0xFF12]) || f.is(0x3434, &[0xD030])) || (f.page, f.usage) != (0x8C, 1) || f.feature < 21 {
        return None;
    }
    // длина этого отчёта 21, хотя у канала бывают и длиннее
    let face = Face { feature: 21, ..f.clone() };
    let level = quiet(&f.path)?.trade(&face, &[0x51, 6], 0x51, (15, 4), telink).flatten();
    Some(Cell { kind: Kind::Mouse, name: name(f), state: state(level) })
}

pub fn read(all: &[Face]) -> Vec<Cell> {
    let mut out = slips(all);
    out.extend(all.iter().filter_map(|f| rogs(f).or_else(|| wealths(f)).or_else(|| telinks(f))));
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::hex;
    use super::*;

    #[test]
    fn answers() {
        // настоящие ответы из описаний
        assert_eq!(slip_reply(&hex("00 00 02 00 0C 03"), 8), Some(Some(780)));
        assert_eq!((slip_reply(&hex("00 01 02 00 AC 03"), 9), slip_reply(&hex("00 01 02 05"), 9), slip_reply(&hex("00 02 02 00 AC 03"), 9)), (Some(Some(940)), Some(None), None));
        assert_eq!(rog(&hex("00 12 07 00 00 2E 02 14 D7 0E 00 00 01"), 0, false), Some(Some((46, false))));
        assert_eq!(rog(&hex("03 12 07 00 00 35 02 14 FD 0E 00 00"), 3, false), Some(Some((53, false))));
        assert_eq!((rog(&hex("03 FF AA"), 3, false), rog(&hex("00 12 07 00 00 03"), 0, true)), (Some(None), Some(Some((75, false)))));
        assert_eq!(wealth(&hex("00 A1 00 02 02 00 83 01 60")), Some(Some((96, true))));
        assert_eq!((wealth(&hex("00 A1 00 02 02 00 83 00 59")), wealth(&hex("00 00 00 02 02 00 83"))), (Some(Some((89, false))), None));
        assert_eq!(telink(&hex("51 06 01 00 8A 24 4E FF 05 01 09 40 00")), Some(Some((64, false))));
        assert_eq!(telink(&hex("51 06 01 00 8A 24 4E FF 05 01 00 4A 01")), Some(Some((74, true))));
        assert_eq!(telink(&hex("51 06 01 00 8A 24 4E FF 05 01 01 40 00")), Some(None), "мышь не на связи");
    }
}
