//! Заряд беспроводной мыши AJAZZ на приёмнике «2.4G 8K» (USB 3151:5007).
//! Запрос состояния тот же, что у фирменной программы: отчёт 0 с байтом F7, ответ в отчёте 5.
//! Больше ничего приёмнику не отправляем: другими командами меняются настройки мыши.
use crate::Msg;
use serde_json::json;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;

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
        list.split(|c| *c == 0).map(|one| String::from_utf16_lossy(one).to_lowercase()).filter(|p| p.contains("vid_3151&")).collect()
    }
}

/// Служебный канал приёмника: страница FFFF, назначение 2.
fn open() -> Option<(Port, usize)> {
    unsafe {
        for one in present().iter().filter(|p| p.contains("pid_5007")) {
            let path: Vec<u16> = one.encode_utf16().chain([0]).collect();
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            let Ok(h) = CreateFileW(PCWSTR(path.as_ptr()), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { continue };
            let port = Port(h);
            let mut data = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(port.0, &mut data) {
                continue;
            }
            let mut caps = HIDP_CAPS::default();
            let known = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(data);
            if known && caps.UsagePage == 0xFFFF && caps.Usage == 2 && caps.FeatureReportByteLength > 10 {
                return Some((port, caps.FeatureReportByteLength as usize));
            }
        }
    }
    None
}

/// Процент и «заряжается ли». `Ok(None)`: приёмник есть, но мышь спит или ещё не на связи.
fn read() -> Result<Option<(u8, bool)>, ()> {
    let (port, len) = open().ok_or(())?;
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
            Err(()) => json!({"t": "mouse", "v": null}),
        };
        if p.send_event(Msg::ToUi(v)).is_err() {
            return;
        }
    }
}

pub fn probe() -> String {
    format!("{:?}", read())
}
