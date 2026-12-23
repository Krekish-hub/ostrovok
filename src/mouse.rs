//! Заряд беспроводных мышей AJAZZ. Приёмники у них шести семейств, у каждого свой запрос состояния.
//! Больше ничего мышам не отправляем: другими командами меняются их настройки.
//! Форматы описаны в открытых проектах (MIT): Ahmed-Samir69/aj159-battery, wildesPepega/ajazz-dpi,
//! victorSilvaGuedes/ajazz-battery-monitor, Smax06/ajazz-mouse-battery-bar, Wachitugo/cheddar,
//! Rafael-Ibarra-Beltran/aj159-battery-plasmoid, werquess/ajazz-aj139-macos, GetTheNya/Aj179PStat.
use crate::Msg;
use serde_json::json;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// Производители приёмников AJAZZ.
const VENDORS: [&str; 7] = ["vid_3151&", "vid_249a&", "vid_248a&", "vid_25a7&", "vid_7768&", "vid_a8a5&", "vid_a8a4&"];

struct Port(HANDLE);

impl Drop for Port {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Всё, что сейчас подключено от этой мыши: приёмник, а с проводом и она сама. К устройствам не обращаемся.
fn present() -> Vec<String> {
    unsafe {
        let hid = HidD_GetHidGuid();
        let mut size = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut size, &hid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        let mut list = vec![0u16; size as usize];
        if CM_Get_Device_Interface_ListW(&hid, PCWSTR::null(), &mut list, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        list.split(|c| *c == 0).map(|one| String::from_utf16_lossy(one).to_lowercase()).filter(|p| VENDORS.iter().any(|v| p.contains(v))).collect()
    }
}

fn wide(path: &str) -> Vec<u16> {
    path.encode_utf16().chain([0]).collect()
}

fn caps(port: &Port) -> Option<HIDP_CAPS> {
    unsafe {
        let mut data = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(port.0, &mut data) {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let known = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        let _ = HidD_FreePreparsedData(data);
        known.then_some(caps)
    }
}

/// Канал, из которого можно читать с ограничением по времени: спящая мышь не отвечает вовсе.
fn talk(path: &str) -> Option<Port> {
    let (access, share) = (GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE);
    unsafe { CreateFileW(PCWSTR(wide(path).as_ptr()), access, share, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None) }.ok().map(Port)
}

/// Одно чтение или запись, не дольше `ms`.
fn transfer(port: &Port, buf: &mut [u8], write: bool, ms: u32) -> bool {
    unsafe {
        let Ok(event) = CreateEventW(None, true, false, None) else { return false };
        let event = Port(event);
        let mut o = OVERLAPPED { hEvent: event.0, ..Default::default() };
        let started = if write { WriteFile(port.0, Some(&*buf), None, Some(&mut o)) } else { ReadFile(port.0, Some(&mut *buf), None, Some(&mut o)) };
        if started.is_err_and(|e| e.code() != windows::Win32::Foundation::ERROR_IO_PENDING.to_hresult()) {
            return false;
        }
        let mut n = 0;
        let ready = WaitForSingleObject(event.0, ms) == WAIT_OBJECT_0;
        if !ready {
            let _ = CancelIoEx(port.0, Some(&o));
        }
        // дожидаемся и отмены: пока запрос жив, Windows пишет в наш буфер
        GetOverlappedResult(port.0, &o, &mut n, true).is_ok() && ready
    }
}

/// Ждём свой ответ: в канал приходят и чужие сообщения.
fn answer(port: &Port, len: usize, good: impl Fn(&[u8]) -> Option<(u8, bool)>) -> Option<(u8, bool)> {
    (0..12).find_map(|_| {
        let mut got = vec![0u8; len];
        transfer(port, &mut got, false, 250).then(|| good(&got)).flatten()
    })
}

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

/// Остальные семейства. `Err`: таких приёмников нет, `Ok(None)`: есть, но мышь молчит.
fn others(all: &[String]) -> Result<Level, ()> {
    let is = |p: &str, ids: &[&str]| ids.iter().any(|i| p.contains(i));
    let mut seen = false;
    // провод первым: пока он подключён, приёмник повторяет старые значения
    let cable = ["vid_248a&pid_5c2e&mi_02", "vid_248a&pid_5d2e&mi_02", "vid_248a&pid_5e2e&mi_02"];
    let radio = ["vid_249a&pid_5c2f&mi_02", "vid_248a&pid_5c2f&mi_02"];
    for ids in [&cable[..], &radio[..]] {
        for path in all.iter().filter(|p| is(p, ids)) {
            let Some(port) = talk(path) else { continue };
            if caps(&port).is_none_or(|c| c.OutputReportByteLength != 33 || c.InputReportByteLength != 33) {
                continue;
            }
            seen = true;
            let mut ask = [0u8; 33];
            (ask[1], ask[3]) = (0x10, 1);
            if transfer(&port, &mut ask, true, 500) {
                if let Some(v) = answer(&port, 33, info_33) {
                    return Ok(Some(v));
                }
            }
        }
    }
    let compx: Vec<_> = all.iter().filter(|p| is(p, &["vid_25a7&pid_fa7b", "vid_25a7&pid_fa7c"])).filter_map(|p| talk(p)).filter_map(|p| caps(&p).map(|c| (p, c))).collect();
    let ear = compx.iter().find(|(_, c)| c.UsagePage == 0xFF01 && c.InputReportByteLength == 17);
    let mouth = compx.iter().find(|(_, c)| c.UsagePage == 0xFF02 && c.Usage == 2 && c.FeatureReportByteLength == 17);
    if let (Some((ear, _)), Some((mouth, _))) = (ear, mouth) {
        seen = true;
        let mut ask = [0u8; 17];
        (ask[0], ask[1], ask[16]) = (8, 4, 0x49);
        if unsafe { HidD_SetFeature(mouth.0, ask.as_ptr() as _, 17) } {
            if let Some(v) = answer(ear, 17, power_17) {
                return Ok(Some(v));
            }
        }
    }
    for path in all.iter().filter(|p| is(p, &["vid_7768&pid_6426", "vid_7768&pid_6d26"])) {
        let Some(port) = talk(path) else { continue };
        if caps(&port).is_none_or(|c| c.UsagePage != 0xFFB2 || c.InputReportByteLength != 64 || c.OutputReportByteLength != 64) {
            continue;
        }
        seen = true;
        let mut ask = [0u8; 64];
        (ask[0], ask[1]) = (6, 5);
        if unsafe { HidD_SetOutputReport(port.0, ask.as_ptr() as _, 64) } {
            if let Some(v) = answer(&port, 64, info_64) {
                return Ok(Some(v));
            }
        }
    }
    for ids in [["vid_248a&pid_5b2e"], ["vid_248a&pid_5b2f"]] {
        for path in all.iter().filter(|p| is(p, &ids)) {
            let Some(port) = talk(path) else { continue };
            if caps(&port).is_none_or(|c| c.FeatureReportByteLength != 33) {
                continue;
            }
            // приёмник пропускает запрос с тем же номером, что и прошлый
            let turn = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| (t.as_millis() / 100 % 255) as u8 + 1);
            let mut ask = [0u8; 33];
            (ask[0], ask[1], ask[2], ask[4]) = (0x0C, 1, 0x20, turn);
            if !unsafe { HidD_SetFeature(port.0, ask.as_ptr() as _, 33) } {
                continue;
            }
            seen = true;
            for _ in 0..5 {
                std::thread::sleep(std::time::Duration::from_millis(60));
                let mut got = [0u8; 33];
                got[0] = 0x0C;
                if unsafe { HidD_GetFeature(port.0, got.as_mut_ptr() as _, 33) } {
                    if let Some(v) = feature_33(&got) {
                        return Ok(Some(v));
                    }
                }
            }
        }
    }
    for ids in [["vid_a8a4&pid_2255"], ["vid_a8a5&pid_2255"]] {
        for path in all.iter().filter(|p| is(p, &ids)) {
            let Some(port) = talk(path) else { continue };
            if caps(&port).is_none_or(|c| c.UsagePage != 0xFF01 || c.Usage != 0x10 || c.InputReportByteLength != 65 || c.OutputReportByteLength != 65) {
                continue;
            }
            seen = true;
            let mut ask = [0u8; 65];
            ask[1..6].copy_from_slice(&[0x55, 0x30, 0xA5, 0x2E, 0x2E]);
            if transfer(&port, &mut ask, true, 500) {
                if let Some(v) = answer(&port, 65, info_65) {
                    return Ok(Some(v));
                }
            }
        }
    }
    if seen { Ok(None) } else { Err(()) }
}

/// AJ159 APEX, AJ179 (приёмник «2.4G 8K»). Служебный канал: страница FFFF, назначение 2.
/// Клавиатуры AJAZZ того же производителя, поэтому берём только известные номера.
fn open() -> Option<(Port, usize)> {
    unsafe {
        for one in present().iter().filter(|p| p.contains("vid_3151&pid_5007") || p.contains("vid_3151&pid_402d")) {
            let path = wide(one);
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            let Ok(h) = CreateFileW(PCWSTR(path.as_ptr()), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { continue };
            let port = Port(h);
            let Some(caps) = caps(&port) else { continue };
            if caps.UsagePage == 0xFFFF && caps.Usage == 2 && caps.FeatureReportByteLength > 10 {
                return Some((port, caps.FeatureReportByteLength as usize));
            }
        }
    }
    None
}

/// Процент и «заряжается ли». `Ok(None)`: приёмник есть, но мышь спит или ещё не на связи.
fn read() -> Result<Option<(u8, bool)>, ()> {
    let Some((port, len)) = open() else { return others(&present()) };
    let mut ask = vec![0u8; len];
    ask[1] = 0xF7;
    let mut got = vec![0u8; len];
    got[0] = 5;
    unsafe {
        if !HidD_SetFeature(port.0, ask.as_ptr() as _, len as u32) {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(30));
        if !HidD_GetFeature(port.0, got.as_mut_ptr() as _, len as u32) {
            return Ok(None);
        }
    }
    // сразу после пробуждения перед зарядом бывает мусор
    let good = got[0] == 5 && got[1] == 0 && got[2] == 0 && (1..=100).contains(&got[3]);
    Ok(good.then(|| (got[3], got[10] == 1)))
}

pub fn watch(p: EventLoopProxy<Msg>) {
    // мышь спрашиваем раз в минуту, а подключили или вынули провод: сразу и ещё несколько раз, пока она не опомнится
    let (mut was, mut wait, mut again) = (present(), 0, 0);
    loop {
        let now = present();
        if now != was {
            (was, wait, again) = (now, 0, 5);
        }
        if wait > 0 {
            wait -= 1;
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        wait = if again > 0 { 1 } else { 30 };
        again = (again - 1).max(0);
        let v = match read() {
            Ok(Some((level, charging))) => json!({"t": "mouse", "v": level, "charging": charging}),
            Ok(None) => json!({"t": "mouse", "asleep": true}),
            // другая мышь: заряд знает Windows, если мышь подключена по Bluetooth
            Err(()) => json!({"t": "mouse", "v": crate::audio::mouse_battery()}),
        };
        if p.send_event(Msg::ToUi(v)).is_err() {
            return;
        }
    }
}

pub fn probe() -> String {
    let ids: std::collections::BTreeSet<_> = present().iter().filter_map(|p| p.split('#').nth(1).map(|s| s.chars().take(17).collect::<String>())).collect();
    format!("{:?}, devices {ids:?}", read())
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
