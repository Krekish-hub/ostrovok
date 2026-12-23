//! Куда идёт звук: наушники, колонки, монитор. Сообщаем, когда устройство сменилось.
use crate::Msg;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::{implement, w, Result, BSTR, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_ContainerId, PKEY_Device_FriendlyName};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPROPTYPE};
use windows::Win32::Foundation::{DEVPROPKEY, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantToGUID, PROPVARIANT};
use windows::Win32::System::Com::*;

/// Заряд, который Bluetooth-наушники сообщают Windows. В заголовках Windows этого ключа нет.
const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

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

/// Свойство устройства Windows; размер буфера задаёт тип.
fn property<const N: usize>(node: u32, key: &DEVPROPKEY) -> Option<[u8; N]> {
    let (mut kind, mut buf, mut size) = (DEVPROPTYPE::default(), [0u8; N], N as u32);
    let r = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(buf.as_mut_ptr()), &mut size, 0) };
    (r == CR_SUCCESS && size as usize == N).then_some(buf)
}

/// Заряд хранится не у звукового устройства, а у соседнего Bluetooth-узла той же вещи.
fn battery(container: GUID) -> Option<u8> {
    if container == GUID::zeroed() {
        return None;
    }
    for bus in [w!("BTHENUM"), w!("BTHLE"), w!("BTHLEDevice"), w!("BTHHFENUM")] {
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let mut size = 0;
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, bus, flags) } != CR_SUCCESS || size < 2 {
            continue;
        }
        let mut ids = vec![0u16; size as usize];
        if unsafe { CM_Get_Device_ID_ListW(bus, &mut ids, flags) } != CR_SUCCESS {
            continue;
        }
        for one in ids.split(|c| *c == 0).filter(|s| !s.is_empty()) {
            let path: Vec<u16> = one.iter().copied().chain([0]).collect();
            let mut node = 0;
            if unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(path.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
                continue;
            }
            let same = property::<16>(node, &DEVPKEY_Device_ContainerId).is_some_and(|b| unsafe { std::mem::transmute::<[u8; 16], GUID>(b) } == container);
            if let (true, Some([level])) = (same, property::<1>(node, &BATTERY)) {
                return Some(level.min(100));
            }
        }
    }
    None
}

/// Заряд Bluetooth-мыши, если она сообщает его Windows.
pub fn mouse_battery() -> Option<u8> {
    const MOUSE: windows::core::PCWSTR = w!("{4d36e96f-e325-11ce-bfc1-08002be10318}");
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    let mut size = 0;
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, MOUSE, flags) } != CR_SUCCESS || size < 2 {
        return None;
    }
    let mut ids = vec![0u16; size as usize];
    if unsafe { CM_Get_Device_ID_ListW(MOUSE, &mut ids, flags) } != CR_SUCCESS {
        return None;
    }
    ids.split(|c| *c == 0).filter(|s| !s.is_empty()).find_map(|one| {
        let path: Vec<u16> = one.iter().copied().chain([0]).collect();
        let mut node = 0;
        if unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(path.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
            return None;
        }
        battery(property::<16>(node, &DEVPKEY_Device_ContainerId).map(|b| unsafe { std::mem::transmute::<[u8; 16], GUID>(b) })?)
    })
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
