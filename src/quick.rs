//! Быстрые настройки в нижней панели: сеть, Bluetooth и куда идёт звук.
//! Поток появляется вместе с панелью. Список сетей спрашиваем только по просьбе человека:
//! для него Windows требует доступ к местоположению.
use crate::{audio, bar};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::{Result, GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NdisPhysicalMedium802_3};
use windows::Win32::NetworkManagement::WiFi::*;

pub enum Cmd {
    State,
    /// Через что сейчас интернет: от этого зависит значок на панели.
    Net,
    Radio { wifi: bool, on: bool },
    Nets,
    /// Подключиться к сети, которую Windows уже знает.
    Join(String),
    Output(String),
}

pub fn send(c: Cmd) {
    static TO: OnceLock<Sender<Cmd>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (to, from) = channel();
        std::thread::spawn(move || {
            // Windows сама скажет, когда сеть сменится
            let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(|_| {
                send(Cmd::Net);
                Ok(())
            }));
            for c in from {
                bar::tell(match c {
                    Cmd::State => state(),
                    Cmd::Net => net(),
                    Cmd::Radio { wifi, on } => {
                        let _ = radio(wifi, on);
                        std::thread::sleep(Duration::from_millis(300));
                        state()
                    }
                    Cmd::Nets => nets(),
                    Cmd::Join(name) => {
                        let ok = join(&name);
                        json!({"t": "join", "name": name, "ok": ok})
                    }
                    Cmd::Output(id) => {
                        let _ = audio::choose(&id);
                        std::thread::sleep(Duration::from_millis(300)); // Windows переключается не сразу
                        state()
                    }
                });
            }
        });
        to
    });
    let _ = to.send(c);
}

fn radios() -> Result<Vec<Radio>> {
    Ok(Radio::GetRadiosAsync()?.join()?.into_iter().collect())
}

fn kind(wifi: bool) -> RadioKind {
    if wifi { RadioKind::WiFi } else { RadioKind::Bluetooth }
}

fn radio(wifi: bool, on: bool) -> Result<()> {
    let _ = Radio::RequestAccessAsync()?.join()?;
    for r in radios()? {
        if r.Kind()? == kind(wifi) {
            r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
        }
    }
    Ok(())
}

/// Сетевая карта с проводом: вставлен ли он и скорость, бит в секунду. None: такой карты нет.
/// Виртуальные (VPN, Hyper-V) не считаются, иначе плитка была бы у всех.
fn wire() -> Option<(bool, u64)> {
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIfTable2(&mut t).0 != 0 {
            return None;
        }
        let all = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // первый бит: настоящее устройство. Каждый фильтр Windows повторяет карту в списке ещё раз, уже без него
        let real = all.iter().filter(|a| a.PhysicalMediumType == NdisPhysicalMedium802_3 && a.InterfaceAndOperStatusFlags._bitfield & 1 != 0);
        let best = real.map(|a| (a.OperStatus == IfOperStatusUp, a.ReceiveLinkSpeed)).max();
        FreeMibTable(t as _);
        best
    }
}

fn net() -> Value {
    let now = NetworkInformation::GetInternetConnectionProfile().ok();
    let air = now.as_ref().is_some_and(|n| n.IsWlanConnectionProfile().unwrap_or(false));
    // через VPN интернет идёт «ни по проводу, ни по воздуху»: тогда важно, вставлен ли провод
    let via = if !air && wire().is_some_and(|w| w.0) { "wire" } else if now.is_some() { "air" } else { "" };
    json!({"t": "net", "via": via})
}

pub fn state() -> Value {
    let all = radios().unwrap_or_default();
    // нет такого передатчика: null, и плитки не будет
    let is = |wifi| all.iter().find(|r| r.Kind() == Ok(kind(wifi))).map(|r| r.State() == Ok(RadioState::On));
    let net = NetworkInformation::GetInternetConnectionProfile().ok();
    let name = net.as_ref().and_then(|n| n.ProfileName().ok()).map(|n| n.to_string());
    let wlan = net.and_then(|n| n.IsWlanConnectionProfile().ok()).unwrap_or(false);
    let wire = wire().map(|(on, speed)| json!({"on": on, "speed": speed / 1_000_000}));
    json!({"t": "quick", "wifi": is(true), "bt": is(false), "net": name, "wlan": wlan, "wire": wire, "outs": audio::outputs()})
}

/// Клиент Wi-Fi и первый адаптер.
struct Wlan(HANDLE, GUID);

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

fn wlan() -> Option<Wlan> {
    unsafe {
        let (mut version, mut h) = (0, HANDLE::default());
        if WlanOpenHandle(2, None, &mut version, &mut h) != 0 {
            return None;
        }
        let mut w = Wlan(h, GUID::zeroed());
        let mut list = std::ptr::null_mut();
        if WlanEnumInterfaces(h, None, &mut list) != 0 {
            return None;
        }
        let found = (*list).dwNumberOfItems > 0;
        if found {
            w.1 = (*list).InterfaceInfo[0].InterfaceGuid;
        }
        WlanFreeMemory(list as _);
        found.then_some(w)
    }
}

fn nets() -> Value {
    let Some(w) = wlan() else { return json!({"t": "nets", "list": []}) };
    unsafe {
        WlanScan(w.0, &w.1, None, None, None);
        std::thread::sleep(Duration::from_millis(1800)); // столько адаптер обычно и ищет
        let mut list = std::ptr::null_mut();
        let r = WlanGetAvailableNetworkList(w.0, &w.1, 0, None, &mut list);
        if r != 0 {
            return json!({"t": "nets", "list": [], "denied": r == ERROR_ACCESS_DENIED.0});
        }
        let all = std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize);
        let mut out: Vec<(String, u32, Value)> = Vec::new();
        for n in all {
            let len = (n.dot11Ssid.uSSIDLength as usize).min(32);
            let name = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len]).into_owned();
            if name.is_empty() {
                continue;
            }
            let end = n.strProfileName.iter().position(|c| *c == 0).unwrap_or(0);
            let profile = String::from_utf16_lossy(&n.strProfileName[..end]);
            let on = n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0;
            // одна сеть бывает в списке дважды: сама по себе и со своим профилем
            let rank = n.wlanSignalQuality + 200 * (!profile.is_empty()) as u32 + 1000 * on as u32;
            let v = json!({"name": name, "profile": profile, "signal": n.wlanSignalQuality, "secure": n.bSecurityEnabled.as_bool(), "on": on});
            match out.iter_mut().find(|o| o.0 == name) {
                Some(o) if o.1 >= rank => {}
                Some(o) => *o = (name, rank, v),
                None => out.push((name, rank, v)),
            }
        }
        WlanFreeMemory(list as _);
        out.sort_by_key(|o| std::cmp::Reverse(o.1));
        json!({"t": "nets", "list": out.into_iter().take(12).map(|o| o.2).collect::<Vec<_>>()})
    }
}

fn join(profile: &str) -> bool {
    let Some(w) = wlan() else { return false };
    let name: Vec<u16> = profile.encode_utf16().chain([0]).collect();
    let p = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
    unsafe { WlanConnect(w.0, &w.1, &p, None) == 0 }
}
