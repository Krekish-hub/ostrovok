//! Яркость: встроенный экран через WMI, внешние мониторы через DDC/CI.
//! Монитор на команды не отвечает: затемняем его картинку через видеокарту.
use crate::{sys, Msg};
use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::{w, Result, BOOL, BSTR, PCWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS};

fn connect() -> Result<IWbemServices> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let s = locator.ConnectServer(&BSTR::from("ROOT\\WMI"), &empty, &empty, &empty, 0, &empty, None)?;
        CoSetProxyBlanket(
            &s, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE,
        )?;
        Ok(s)
    }
}

/// Первый активный экран из класса WMI. У настольных компьютеров его нет.
fn first(s: &IWbemServices, class: &str) -> Result<IWbemClassObject> {
    unsafe {
        let query = BSTR::from(format!("SELECT * FROM {class} WHERE Active=TRUE"));
        let found = s.ExecQuery(&BSTR::from("WQL"), &query, WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        let mut row = [None];
        let mut n = 0;
        found.Next(2000, &mut row, &mut n).ok()?;
        row[0].take().ok_or_else(|| E_FAIL.into())
    }
}

fn field(o: &IWbemClassObject, name: PCWSTR) -> Result<VARIANT> {
    let mut v = VARIANT::default();
    unsafe { o.Get(name, 0, &mut v, None, None)? };
    Ok(v)
}

fn panel_get(s: &IWbemServices) -> Result<u32> {
    u32::try_from(&field(&first(s, "WmiMonitorBrightness")?, w!("CurrentBrightness"))?)
}

fn panel_set(s: &IWbemServices, percent: u32) -> Result<()> {
    unsafe {
        let target = first(s, "WmiMonitorBrightnessMethods")?;
        let path = BSTR::try_from(&field(&target, w!("__PATH"))?)?;
        let mut class = None;
        s.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)?;
        let class = class.ok_or(E_FAIL)?;
        let (mut input, mut output) = (None, None);
        class.GetMethod(w!("WmiSetBrightness"), 0, &mut input, &mut output)?;
        let args = input.ok_or(E_FAIL)?.SpawnInstance(0)?;
        args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
        args.Put(w!("Brightness"), 0, &VARIANT::from(percent as u8), 0)?;
        s.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &args, None, None)
    }
}

/// Экран, которым управляет WMI: у него нет DDC/CI, но и затемнять его не нужно.
fn panel_name(s: &IWbemServices) -> Option<String> {
    let name = BSTR::try_from(&field(&first(s, "WmiMonitorBrightness").ok()?, w!("InstanceName")).ok()?).ok()?.to_string();
    // «DISPLAY\LEN40A9\4&abc_0» здесь и «\\?\DISPLAY#LEN40A9#4&abc#{…}» у монитора
    let name = name.to_uppercase().replace('\\', "#");
    Some(name.rsplit_once('_').map_or(name.clone(), |(a, _)| a.to_string()))
}

struct External {
    handle: HANDLE,
    min: u32,
    max: u32,
    now: u32,
    /// Обычный запрос монитор не понял, а прямую команду понимает.
    direct: bool,
}

/// Код яркости в командах монитору.
const LUMINANCE: u8 = 0x10;

impl External {
    /// Связь с монитором ненадёжная: ответ теряется, поэтому спрашиваем несколько раз.
    fn new(handle: HANDLE, tries: u32) -> Option<External> {
        let mut e = External { handle, min: 0, max: 0, now: 0, direct: false };
        for n in 0..tries {
            if n > 0 {
                std::thread::sleep(Duration::from_millis(80));
            }
            if unsafe { GetMonitorBrightness(handle, &mut e.min, &mut e.now, &mut e.max) } != 0 && e.max > e.min {
                return Some(e);
            }
            std::thread::sleep(Duration::from_millis(50));
            if unsafe { GetVCPFeatureAndVCPFeatureReply(handle, LUMINANCE, None, &mut e.now, Some(&mut e.max)) } != 0 && e.max > 0 {
                (e.min, e.direct) = (0, true);
                return Some(e);
            }
        }
        None // описатель закроет Drop
    }

    fn set(&mut self, percent: u32) {
        let raw = self.min + (self.max - self.min) * percent / 100;
        for _ in 0..3 {
            let ok = unsafe { if self.direct { SetVCPFeature(self.handle, LUMINANCE, raw) } else { SetMonitorBrightness(self.handle, raw) } };
            if ok != 0 {
                self.now = raw;
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for External {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyPhysicalMonitor(self.handle);
        }
    }
}

unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<HMONITOR>)).push(m) };
    true.into()
}

/// Мониторы, которые отвечают на DDC/CI, и экраны, которые остаётся затемнять самим.
#[derive(Default)]
struct Screens {
    lamps: Vec<External>,
    dark: Vec<String>,
    /// Хоть раз ответили: если замолчали (спят, сменили вход), затемнять их нельзя.
    heard: HashSet<String>,
    asked: HashSet<String>,
    /// Яркость затемняемых экранов.
    soft: u32,
}

impl Screens {
    fn scan(&mut self, panel: Option<&str>) {
        let mut all: Vec<HMONITOR> = Vec::new();
        self.lamps.clear();
        self.dark.clear();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut all as *mut _ as isize));
            for m in all {
                let mut info = MONITORINFOEXW::default();
                info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                if !GetMonitorInfoW(m, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
                    continue;
                }
                let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
                const PATH: u32 = 1; // EDD_GET_DEVICE_INTERFACE_NAME: имя именно этого монитора
                let _ = EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut d, PATH);
                let (device, id) = (text(&info.szDevice), text(&d.DeviceID).to_uppercase());
                // молчащего спрашиваем долго только в первый раз
                let tries = if self.asked.insert(id.clone()) || self.heard.contains(&id) { 4 } else { 1 };
                let before = self.lamps.len();
                let mut n = 0;
                if !silent() && GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_ok() && n > 0 {
                    let mut list = vec![PHYSICAL_MONITOR::default(); n as usize];
                    if GetPhysicalMonitorsFromHMONITOR(m, &mut list).is_ok() {
                        self.lamps.extend(list.iter().filter_map(|p| External::new(p.hPhysicalMonitor, tries)));
                    }
                }
                if self.lamps.len() > before {
                    self.heard.insert(id);
                    undim(&device); // ответил позже, чем мы его затемнили
                } else if !self.heard.contains(&id) && !panel.is_some_and(|p| id.contains(p)) && ramp(&device).is_some() {
                    self.dark.push(device);
                }
            }
        }
    }

    /// Для журнала: кто на этом компьютере меняет яркость.
    fn tell(&self, panel: bool) {
        let now = format!("встроенный экран {}, мониторов отвечает {}, затемняем сами {}", if panel { "есть" } else { "нет" }, self.lamps.len(), self.dark.len());
        let mut how = HOW.lock().unwrap_or_else(|e| e.into_inner());
        if *how != now {
            crate::log::note(format!("яркость: {now}"));
            *how = now;
        }
    }

    fn set(&mut self, v: u32) {
        self.lamps.iter_mut().for_each(|e| e.set(v));
        self.dark.iter().for_each(|d| dim(d, v));
        // затемнение помним между запусками, как это делает сам монитор
        if !self.dark.is_empty() && v != self.soft {
            self.soft = v;
            let _ = std::fs::write(sys::data_dir().join("bright"), v.to_string());
        }
    }

    fn now(&self) -> Option<u32> {
        self.lamps.first().map(percent).or((!self.dark.is_empty()).then_some(self.soft))
    }

    /// Новый экран затемняем, а у прежних восстанавливаем то, что Windows сбросила после сна или смены
    /// разрешения. Чужие изменения (игры, калибровка) не трогаем.
    fn again(&self) {
        for d in &self.dark {
            let ours = DIMMED.lock().unwrap_or_else(|e| e.into_inner()).0.iter().find(|x| x.device == *d).map(|x| x.was.clone());
            if ours.is_none_or(|was| ramp(d).is_some_and(|r| r == was)) {
                dim(d, self.soft);
            }
        }
    }
}

/// Проверка на одном мониторе: сделать вид, что он на команды не отвечает.
fn silent() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OSTROVOK_SILENT").is_some()
}

fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

// ---------- затемнение через видеокарту ----------

type Ramp = [u16; 768];

/// Затемнённый экран: имя и его прежняя таблица цветов.
struct Dimmed {
    device: String,
    was: Box<Ramp>,
}

/// Второе поле: программа закрывается, больше ничего не затемнять.
static DIMMED: Mutex<(Vec<Dimmed>, bool)> = Mutex::new((Vec::new(), false));

fn with_dc<T>(device: &str, f: impl FnOnce(HDC) -> Option<T>) -> Option<T> {
    unsafe {
        let name = windows::core::HSTRING::from(device);
        let dc = CreateDCW(&name, None, None, None);
        if dc.is_invalid() {
            return None;
        }
        let r = f(dc);
        let _ = DeleteDC(dc);
        r
    }
}

fn ramp(device: &str) -> Option<Box<Ramp>> {
    let mut r: Box<Ramp> = Box::new([0; 768]);
    with_dc(device, |dc| unsafe { GetDeviceGammaRamp(dc, r.as_mut_ptr() as _) }.as_bool().then_some(()))?;
    (r[255] > r[0]).then_some(r)
}

fn set_ramp(device: &str, r: &Ramp) -> bool {
    with_dc(device, |dc| unsafe { SetDeviceGammaRamp(dc, r.as_ptr() as _) }.as_bool().then_some(())).is_some()
}

/// Таблица для яркости `v`. Темнее половины Windows не разрешает, а глазу и это заметно сильно.
fn shade(was: &Ramp, v: u32, floor: u32) -> Box<Ramp> {
    let k = floor + (100 - floor) * v.min(100) / 100;
    let mut r = Box::new(*was);
    r.iter_mut().for_each(|c| *c = (*c as u32 * k / 100) as u16);
    r
}

fn dim(device: &str, v: u32) {
    let mut all = DIMMED.lock().unwrap_or_else(|e| e.into_inner());
    if all.1 {
        return;
    }
    if v >= 100 {
        drop(all);
        return undim(device);
    }
    let n = match all.0.iter().position(|d| d.device == device) {
        Some(n) => n,
        None => {
            let Some(was) = ramp(device) else { return };
            all.0.push(Dimmed { device: device.into(), was });
            keep(&all.0); // до изменения: после сбоя вернём экрану прежний вид
            all.0.len() - 1
        }
    };
    // если таблица уже была изменена, предел может оказаться ближе
    let _ = [50, 55, 60, 70, 80].into_iter().any(|floor| set_ramp(device, &shade(&all.0[n].was, v, floor)));
}

fn undim(device: &str) {
    let mut all = DIMMED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = all.0.iter().position(|d| d.device == device) {
        set_ramp(device, &all.0[n].was);
        all.0.remove(n);
        keep(&all.0);
    }
}


fn note() -> PathBuf {
    sys::data_dir().join("dimmed")
}

fn keep(all: &[Dimmed]) {
    if all.is_empty() {
        let _ = std::fs::remove_file(note());
        return;
    }
    let text: Vec<String> = all.iter().map(|d| format!("{}\t{}", d.device, d.was.iter().map(u16::to_string).collect::<Vec<_>>().join(" "))).collect();
    let _ = std::fs::write(note(), text.join("\n"));
}

/// Программа закрылась не сама и оставила экран тёмным.
pub fn recover() {
    for l in std::fs::read_to_string(note()).unwrap_or_default().lines() {
        let Some((device, list)) = l.split_once('\t') else { continue };
        let list: Vec<u16> = list.split(' ').filter_map(|n| n.parse().ok()).collect();
        if let Ok(was) = Ramp::try_from(list) {
            set_ramp(device, &was);
        }
    }
    let _ = std::fs::remove_file(note());
}

/// Вернуть экранам прежний вид: программа закрывается.
pub fn restore() {
    let mut all = DIMMED.lock().unwrap_or_else(|e| e.into_inner());
    all.1 = true;
    for d in all.0.drain(..) {
        set_ramp(&d.device, &d.was);
    }
    keep(&[]);
}

/// Какое затемнение человек выбрал в прошлый раз.
fn wish() -> u32 {
    std::fs::read_to_string(sys::data_dir().join("bright")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(100).min(100)
}

fn percent(e: &External) -> u32 {
    (e.now.saturating_sub(e.min) * 100 + (e.max - e.min) / 2) / (e.max - e.min)
}

static HOW: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Что знает о яркости работающий островок: сами экраны при этом не трогаем.
pub fn how() -> String {
    HOW.lock().map(|h| h.clone()).unwrap_or_default()
}

pub fn probe() -> String {
    let panel = connect().and_then(|s| panel_get(&s));
    let mut s = Screens::default();
    s.scan(connect().ok().and_then(|s| panel_name(&s)).as_deref());
    format!("panel {panel:?}, external {:?}, dimmed by us {}", s.lamps.iter().map(percent).collect::<Vec<_>>(), s.dark.len())
}

/// Отдельный поток: монитор отвечает на команду десятки миллисекунд, интерфейс этого ждать не должен.
pub fn watch(p: EventLoopProxy<Msg>, wanted: Receiver<u32>) {
    let wmi = connect().ok();
    let read_panel = || wmi.as_ref().and_then(|s| panel_get(s).ok());
    let mut panel = read_panel();
    // у настольного компьютера встроенного экрана нет, и каждый вопрос о нём Windows записывает в журнал как ошибку
    let mut asked = Instant::now();
    let name = wmi.as_ref().and_then(panel_name);
    recover();
    let mut screens = Screens { soft: wish(), ..Default::default() };
    screens.scan(name.as_deref());
    screens.again();
    screens.tell(panel.is_some());
    let count = || unsafe { GetSystemMetrics(SM_CMONITORS) };
    let mut plugged = count();
    let mut shown = None;
    let mut quiet = true;
    let mut touched: Option<Instant> = None;
    let mut scanned = Instant::now();
    loop {
        let now = panel.or_else(|| screens.now());
        // сразу после своей команды старое значение с экрана не показываем
        if now != shown && touched.is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
            let _ = p.send_event(Msg::ToUi(json!({"t": "bright", "v": now, "quiet": quiet})));
            shown = now;
        }
        quiet = false;
        match wanted.recv_timeout(Duration::from_millis(1000)) {
            Ok(mut v) => {
                // пока тянут ползунок, важно только последнее значение
                while let Ok(newer) = wanted.try_recv() {
                    v = newer;
                }
                if let (Some(s), Some(_)) = (&wmi, panel) {
                    if panel_set(s, v).is_ok() {
                        panel = Some(v);
                    }
                }
                screens.set(v);
                touched = Some(Instant::now());
                shown = Some(v);
            }
            Err(RecvTimeoutError::Timeout) => {
                // в игре на весь экран ни встроенный экран, ни мониторы не трогаем
                if crate::HIDDEN.load(std::sync::atomic::Ordering::Relaxed) {
                    continue;
                }
                if panel.is_some() || count() != plugged || asked.elapsed() > Duration::from_secs(600) {
                    panel = read_panel();
                    asked = Instant::now();
                }
                // мониторы подключают и отключают, но часто их опрашивать нельзя: DDC/CI медленный
                if scanned.elapsed() > Duration::from_secs(30) || count() != plugged {
                    plugged = count();
                    screens.scan(name.as_deref());
                    screens.again();
                    screens.tell(panel.is_some());
                    scanned = Instant::now();
                    quiet = true;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shades() {
        let mut was: Ramp = [0; 768];
        was.iter_mut().enumerate().for_each(|(n, c)| *c = (n % 256 * 257) as u16);
        assert_eq!(*shade(&was, 100, 50), was); // полная яркость ничего не меняет
        assert_eq!(shade(&was, 0, 50)[255], 32767); // темнее Windows не примет
        assert_eq!(shade(&was, 50, 50)[511], 49151);
        assert_eq!(shade(&was, 0, 50)[0], 0);
    }
}
