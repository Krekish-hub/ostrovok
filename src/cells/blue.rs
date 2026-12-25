//! Bluetooth: заряд знает сама Windows. Хранит она его у Bluetooth-узла, а не у мыши или звукового устройства той же вещи.
use super::hid::Face;
use super::{Cell, Kind, State};
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_NAME, DEVPROPTYPE};
use windows::Win32::Foundation::DEVPROPKEY;

const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
/// На связи ли вещь сейчас. Заряд отключённой Windows помнит, но он уже ничего не значит.
const LINKED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29), pid: 15 };

/// Подключённые узлы: одной шины или одного вида устройств.
fn nodes(filter: PCWSTR, by: u32) -> Vec<u32> {
    let flags = by | CM_GETIDLIST_FILTER_PRESENT;
    let mut size = 0;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, filter, flags) } != CR_SUCCESS || size < 2 {
        return vec![];
    }
    let mut ids = vec![0u16; size as usize];
    if unsafe { CM_Get_Device_ID_ListW(filter, &mut ids, flags) } != CR_SUCCESS {
        return vec![];
    }
    ids.split(|c| *c == 0).filter(|s| !s.is_empty()).filter_map(|one| {
        let path: Vec<u16> = one.iter().copied().chain([0]).collect();
        let mut node = 0;
        (unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(path.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(node)
    }).collect()
}

/// Свойство узла; размер буфера задаёт тип.
fn property<const N: usize>(node: u32, key: &DEVPROPKEY) -> Option<[u8; N]> {
    let (mut kind, mut buf, mut size) = (DEVPROPTYPE::default(), [0u8; N], N as u32);
    let r = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(buf.as_mut_ptr()), &mut size, 0) };
    (r == CR_SUCCESS && size as usize == N).then_some(buf)
}

fn title(node: u32) -> Option<String> {
    let (mut kind, mut buf, mut size) = (DEVPROPTYPE::default(), [0u16; 128], 256);
    let r = unsafe { CM_Get_DevNode_PropertyW(node, &DEVPKEY_NAME, &mut kind, Some(buf.as_mut_ptr() as _), &mut size, 0) };
    let name = String::from_utf16_lossy(buf.split(|c| *c == 0).next()?);
    (r == CR_SUCCESS && !name.is_empty()).then_some(name)
}

/// Чья это часть: у всех узлов одной вещи номер общий.
fn whole(node: u32) -> Option<GUID> {
    property::<16>(node, &DEVPKEY_Device_ContainerId).map(|b| unsafe { std::mem::transmute::<[u8; 16], GUID>(b) }).filter(|g| *g != GUID::zeroed())
}

struct Thing {
    whole: GUID,
    level: u8,
    name: String,
}

/// Всё, что по Bluetooth сообщило заряд и сейчас на связи.
fn things() -> Vec<Thing> {
    let mut all: Vec<Thing> = Vec::new();
    // у наушников узел звонков отвечает «не на связи» и тогда, когда они играют: верим любому, кто на связи
    let (mut here, mut gone) = (Vec::new(), Vec::new());
    for bus in [w!("BTHENUM"), w!("BTHLE"), w!("BTHLEDevice"), w!("BTHHFENUM")] {
        for node in nodes(bus, CM_GETIDLIST_FILTER_ENUMERATOR) {
            let Some(whole) = whole(node) else { continue };
            match property::<1>(node, &LINKED) {
                Some([0]) => gone.push(whole),
                Some(_) => here.push(whole),
                None => {}
            }
            let Some([level]) = property::<1>(node, &BATTERY) else { continue };
            if !all.iter().any(|t| t.whole == whole) {
                all.push(Thing { whole, level: level.min(100), name: title(node).unwrap_or_default() });
            }
        }
    }
    all.retain(|t| here.contains(&t.whole) || !gone.contains(&t.whole));
    all
}

/// Заряд вещи, частью которой оказалось звуковое устройство.
pub fn battery(whole: GUID) -> Option<u8> {
    if whole == GUID::zeroed() {
        return None;
    }
    things().into_iter().find(|t| t.whole == whole).map(|t| t.level)
}

/// Мышь или клавиатура. Многие мыши Windows видит и клавиатурой тоже: так у них работают боковые кнопки.
fn sort(name: &str, mouse: bool, keys: bool) -> Option<Kind> {
    match (mouse, keys) {
        (true, true) if super::keyboard(name) => Some(Kind::Keys),
        (true, _) => Some(Kind::Mouse),
        (_, true) => Some(Kind::Keys),
        _ => None,
    }
}

pub fn read(_: &[Face]) -> Vec<Cell> {
    let all = things();
    if all.is_empty() {
        return vec![];
    }
    let of = |class| nodes(class, CM_GETIDLIST_FILTER_CLASS).into_iter().filter_map(whole).collect::<Vec<_>>();
    let mice = of(w!("{4d36e96f-e325-11ce-bfc1-08002be10318}"));
    let keys = of(w!("{4d36e96b-e325-11ce-bfc1-08002be10318}"));
    let phones = crate::audio::phones();
    all.into_iter().filter_map(|t| {
        let kind = if phones.contains(&t.whole) { Kind::Phones } else { sort(&t.name, mice.contains(&t.whole), keys.contains(&t.whole))? };
        Some(Cell { kind, name: t.name, state: State::Level(t.level, false) })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts() {
        assert_eq!(sort("MX Master 3S", true, true), Some(Kind::Mouse));
        assert_eq!(sort("MX Keys", true, true), Some(Kind::Keys));
        assert_eq!(sort("Клавиатура", false, true), Some(Kind::Keys));
        assert_eq!(sort("Pencil", false, false), None);
    }
}
