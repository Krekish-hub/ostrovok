//! Куда идёт звук: наушники, колонки, монитор. Сообщаем, когда устройство сменилось.
use crate::cells::blue::battery;
use crate::Msg;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::{implement, Result, BSTR, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_ContainerId, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantToGUID, PROPVARIANT};
use windows::Win32::System::Com::*;

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

fn take(s: PWSTR) -> String {
    unsafe {
        let out = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as _));
        out
    }
}

fn id(d: &IMMDevice) -> Result<String> {
    Ok(take(unsafe { d.GetId()? }))
}

fn active(all: &IMMDeviceEnumerator) -> Result<Vec<IMMDevice>> {
    unsafe {
        let list = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?).map(|n| list.Item(n)).collect()
    }
}

struct Device {
    name: String,
    kind: &'static str,
    container: GUID,
}

fn describe(d: &IMMDevice) -> Result<Device> {
    unsafe {
        let store = d.OpenPropertyStore(STGM_READ)?;
        let get = |key: &PROPERTYKEY| -> Result<PROPVARIANT> { store.GetValue(key) };
        let text = |key| get(key).ok().and_then(|v| BSTR::try_from(&v).ok()).map(|s| s.to_string()).filter(|s| !s.is_empty());
        let full = text(&PKEY_Device_FriendlyName).unwrap_or_default();
        let form = get(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or(1) as i32;
        let form = EndpointFormFactor(form);
        let kind = if [Headphones, Headset, Handset].contains(&form) {
            "phones"
        } else if form == DigitalAudioDisplayDevice {
            "screen"
        } else {
            "speaker"
        };
        // «AF24H1 (NVIDIA High Definition Audio)»: у монитора имя впереди, у остальных в скобках название самой вещи
        let own = full.split(" (").next().unwrap_or_default().to_string();
        // своё имя, которое дали в настройках Windows, важнее заводского
        let common = ["Наушники", "Динамики", "Головной телефон", "Гарнитура", "Headphones", "Headset", "Speakers", "Цифровое аудио", "Digital Audio"];
        let renamed = !own.is_empty() && !common.iter().any(|c| own.starts_with(c));
        let name = if kind == "screen" || renamed { Some(own) } else { text(&PKEY_DeviceInterface_FriendlyName) };
        let name = name.map(|n| n.split_whitespace().collect::<Vec<_>>().join(" "));
        let container = get(&PKEY_Device_ContainerId).and_then(|v| PropVariantToGUID(&v)).unwrap_or_default();
        Ok(Device { name: name.filter(|s| !s.is_empty()).unwrap_or(full), kind, container })
    }
}

/// Звуковые устройства, которые Windows считает наушниками: номера самих вещей.
pub fn phones() -> Vec<GUID> {
    let Ok(all) = enumerator() else { return vec![] };
    active(&all).unwrap_or_default().iter().filter_map(|d| describe(d).ok()).filter(|d| d.kind == "phones").map(|d| d.container).collect()
}

pub enum Change {
    /// Устройство подключили, отключили или выбрали другое.
    Device,
    Volume,
}

#[implement(IMMNotificationClient)]
struct Devices(Sender<Change>);

impl Devices_Impl {
    fn tell(&self) -> Result<()> {
        let _ = self.0.send(Change::Device);
        Ok(())
    }
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Devices_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.tell()
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.tell()
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.tell()
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        self.tell()
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Сообщать о смене устройств, пока жив ответ.
pub fn listen(to: Sender<Change>) -> Option<(IMMDeviceEnumerator, IMMNotificationClient)> {
    let all = enumerator().ok()?;
    let client: IMMNotificationClient = Devices(to).into();
    unsafe { all.RegisterEndpointNotificationCallback(&client) }.ok()?;
    Some((all, client))
}

pub fn watch(p: EventLoopProxy<Msg>) {
    let ui = |v: Value| p.send_event(Msg::ToUi(v)).is_ok();
    let Ok(all) = enumerator() else { return };
    let (tx, changes) = std::sync::mpsc::channel();
    let _devices = listen(tx.clone());
    let mut last: Option<String> = None;
    let mut known: Option<HashSet<String>> = None;
    let mut ask = None; // у кого ещё спросить заряд и сколько раз
    loop {
        let now: HashSet<String> = active(&all).unwrap_or_default().iter().filter_map(|d| id(d).ok()).collect();
        if let Ok(d) = unsafe { all.GetDefaultAudioEndpoint(eRender, eConsole) } {
            let current = id(&d).ok();
            // устройства раньше не было, значит его подключили, а не просто переключили на него звук
            let fresh = known.as_ref().is_some_and(|k| current.as_ref().is_some_and(|c| !k.contains(c)));
            if current != last || fresh {
                if let (Some(_), Ok(about)) = (&known, describe(&d)) {
                    let level = battery(about.container);
                    if !ui(json!({"t": "device", "name": about.name, "kind": about.kind, "fresh": fresh, "batt": level})) {
                        return;
                    }
                    ask = (about.kind == "phones" && level.is_none()).then_some((about.container, 4));
                }
                last = current;
            } else if let Some((container, left)) = ask {
                // наушники сообщают заряд через секунду-другую после подключения
                let level = battery(container);
                if level.is_some() {
                    ui(json!({"t": "charge", "batt": level}));
                }
                ask = (level.is_none() && left > 1).then_some((container, left - 1));
            }
        }
        known = Some(now);
        // заряд ждём недолго, остальное Windows сообщит сама; раз в 30 секунд сверяемся на всякий случай
        if changes.recv_timeout(Duration::from_millis(if ask.is_some() { 800 } else { 30_000 })).is_ok() {
            // подключение и переход звука приходят порознь: даём им собраться, иначе не понять, что устройство новое
            std::thread::sleep(Duration::from_millis(400));
            changes.try_iter().for_each(drop);
        }
    }
}

/// Устройства вывода для быстрых настроек.
pub fn outputs() -> Vec<Value> {
    let Ok(all) = enumerator() else { return Vec::new() };
    let main = unsafe { all.GetDefaultAudioEndpoint(eRender, eConsole) }.and_then(|d| id(&d)).ok();
    active(&all).unwrap_or_default().iter().filter_map(|d| Some((id(d).ok()?, describe(d).ok()?))).map(|(i, a)| json!({"on": Some(&i) == main.as_ref(), "id": i, "name": a.name, "kind": a.kind})).collect()
}

/// Смена устройства по умолчанию. В заголовках Windows этого нет, но так делают EarTrumpet и SoundSwitch.
#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows_core::IUnknown {
    unsafe fn get_mix_format(&self) -> HRESULT;
    unsafe fn get_device_format(&self) -> HRESULT;
    unsafe fn reset_device_format(&self) -> HRESULT;
    unsafe fn set_device_format(&self) -> HRESULT;
    unsafe fn get_processing_period(&self) -> HRESULT;
    unsafe fn set_processing_period(&self) -> HRESULT;
    unsafe fn get_share_mode(&self) -> HRESULT;
    unsafe fn set_share_mode(&self) -> HRESULT;
    unsafe fn get_property_value(&self) -> HRESULT;
    unsafe fn set_property_value(&self) -> HRESULT;
    unsafe fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

pub fn choose(id: &str) -> Result<()> {
    const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let name: Vec<u16> = id.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let c: IPolicyConfig = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            c.set_default_endpoint(PCWSTR(name.as_ptr()), role).ok()?;
        }
    }
    Ok(())
}

/// Для самопроверки: все устройства вывода и громкость каждого.
pub fn probe() -> String {
    let Ok(all) = enumerator() else { return "no audio".into() };
    let main = unsafe { all.GetDefaultAudioEndpoint(eRender, eConsole) }.and_then(|d| id(&d)).ok();
    let mut out = String::new();
    for d in active(&all).unwrap_or_default() {
        let volume = unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).and_then(|e| e.GetMasterVolumeLevelScalar()) };
        if let Ok(a) = describe(&d) {
            let mark = if id(&d).ok() == main { "*" } else { " " };
            out += &format!("\n {mark} {} [{}] volume {:.0}, battery {:?}", a.name, a.kind, volume.unwrap_or(-0.01) * 100.0, battery(a.container));
        }
    }
    out
}
