//! Подробная часть отчёта: только с отдельного согласия человека (`share-more`).
//! Кнопки считаем по именам из программы: что в них показано, сюда не попадает.
use super::reg;
use crate::{prefs, sys};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use windows::core::{w, Interface};
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::PowerGetActiveScheme;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::IO::DeviceIoControl;

/// Человек согласился на подробный отчёт: 1 да, 0 нет, 2 ещё не смотрели.
static ON: AtomicU8 = AtomicU8::new(2);
static USED: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());
const NAME: &str = "used.json";

/// Согласие дали или забрали. Без него ничего не копим, а накопленное стираем.
pub fn allow(on: bool) {
    if ON.swap(on as u8, Ordering::Relaxed) != 0 && !on {
        forget();
    }
}

/// Человек согласен на подробности.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed) == 1
}

/// Нажали кнопку или открыли страницу островка.
pub fn used(what: &str) {
    if !on() {
        return;
    }
    let Ok(mut all) = USED.lock() else { return };
    if all.len() < 200 || all.contains_key(what) {
        *all.entry(what.into()).or_default() += 1;
    }
}

/// Всё, что насчитали с прошлого отчёта; `save`: записать, чтобы пережило перезапуск.
pub fn counted(save: bool) -> BTreeMap<String, u32> {
    let old = std::fs::read(super::file(NAME)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let mut all: BTreeMap<String, u32> = old.as_ref().and_then(Value::as_object).into_iter().flatten().map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0) as u32)).collect();
    let Ok(mut new) = USED.lock() else { return all };
    for (k, n) in new.iter() {
        *all.entry(k.clone()).or_default() += n;
    }
    if save && on() && !new.is_empty() {
        new.clear();
        let _ = std::fs::write(super::file(NAME), json!(all).to_string());
    }
    all
}

pub fn forget() {
    if let Ok(mut all) = USED.lock() {
        all.clear();
    }
    let _ = std::fs::remove_file(super::file(NAME));
}

/// Системный диск: крутится ли он. От этого зависит, как быстро всё открывается.
fn spins() -> Option<bool> {
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x2D1400;
    // StorageDeviceSeekPenaltyProperty, обычный запрос
    let (ask, mut got, mut n) = ([7u32, 0, 0], [0u32; 3], 0);
    let disk = std::env::var("SystemDrive").ok()?;
    use std::os::windows::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().access_mode(0).share_mode(3).open(format!("\\\\.\\{disk}")).ok()?;
    unsafe { DeviceIoControl(HANDLE(f.as_raw_handle()), IOCTL_STORAGE_QUERY_PROPERTY, Some(ask.as_ptr() as _), 12, Some(got.as_mut_ptr() as _), 12, Some(&mut n), None) }.ok()?;
    (n >= 9).then_some(got[2] & 0xFF != 0)
}

fn plan() -> &'static str {
    unsafe {
        let mut id = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut id).is_err() || id.is_null() {
            return "неизвестен";
        }
        let first = (*id).data1;
        let _ = LocalFree(Some(HLOCAL(id as _)));
        match first {
            0x381B4222 => "сбалансированный",
            0x8C5E7FDA => "высокая производительность",
            0xA1841308 => "экономия",
            0xE9A42B02 => "максимальная производительность",
            _ => "свой",
        }
    }
}

/// Экраны: где стоят, есть ли HDR и к какой видеокарте подключены.
fn screens(out: &mut String) {
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return };
        for card in 0.. {
            let Ok(a) = f.EnumAdapters1(card) else { break };
            for n in 0.. {
                let Ok(o) = a.EnumOutputs(n) else { break };
                let Some(d) = o.cast::<IDXGIOutput6>().ok().and_then(|o| o.GetDesc1().ok()) else { continue };
                let r = d.DesktopCoordinates;
                let hdr = if d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 { ", HDR включён" } else { "" };
                let _ = writeln!(out, "Экран на видеокарте {}: место {},{}, {} бит, до {:.0} нит{hdr}", card + 1, r.left, r.top, d.BitsPerColor, d.MaxLuminance);
            }
        }
    }
}

/// Чем этот компьютер отличается от других.
pub fn about() -> String {
    let mut out = String::new();
    let look = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let on = |name| reg(HKEY_CURRENT_USER, look, name).is_some_and(|v| v != "0");
    let edition = reg(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("EditionID")).unwrap_or_default();
    let _ = writeln!(out, "Издание {edition}, тема {}, прозрачность {}, план питания {}, включён {} ч", if on(w!("AppsUseLightTheme")) { "светлая" } else { "тёмная" }, if on(w!("EnableTransparency")) { "есть" } else { "нет" }, plan(), unsafe { GetTickCount64() } / 3_600_000);
    let mut free = 0;
    let _ = unsafe { GetDiskFreeSpaceExW(&windows::core::HSTRING::from(sys::data_dir().as_os_str()), Some(&mut free), None, None) };
    let _ = writeln!(out, "Системный диск: {}, свободно {} ГБ", match spins() { Some(true) => "жёсткий", Some(false) => "SSD", None => "неизвестно какой" }, free >> 30);
    screens(&mut out);
    let all = prefs::all();
    // какие возможности включены; место погоды и закреплённые программы не берём
    let own: Vec<String> = [("events", "живые события"), ("notes", "уведомления"), ("pet.walk", "питомец на доке"), ("part.files", "модуль «Проводник»"), ("part.tasks", "модуль «Диспетчер»"), ("part.notes", "модуль «Уведомления»"), ("part.shelf", "модуль «Полка»"), ("part.cells", "модуль «Заряд»")].iter().filter_map(|(k, n)| all.get(*k).and_then(Value::as_bool).map(|on| format!("{n} {}", if on { "да" } else { "нет" }))).collect();
    let _ = writeln!(out, "Включено: погода {}{}", if all.get("sky").is_some_and(|s| s["on"] == true) { "да" } else { "нет" }, own.iter().map(|o| format!(", {o}")).collect::<String>());
    let mut most: Vec<(String, u32)> = counted(false).into_iter().collect();
    most.sort_by_key(|m| std::cmp::Reverse(m.1));
    if !most.is_empty() {
        let _ = writeln!(out, "Чем пользовались: {}", most.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_first() {
        used("проверка без согласия");
        assert!(!USED.lock().unwrap().contains_key("проверка без согласия"));
    }

    #[test]
    fn tells() {
        let t = about();
        assert!(t.contains("Издание ") && t.contains("Системный диск: ") && t.contains("Экран на видеокарте") || std::env::var_os("CI").is_some(), "{t}");
    }
}
