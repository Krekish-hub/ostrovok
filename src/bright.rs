//! Яркость: встроенный экран через WMI, внешние мониторы через DDC/CI.
use crate::Msg;
use serde_json::json;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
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

struct External {
    handle: HANDLE,
    min: u32,
    max: u32,
    now: u32,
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

/// Мониторы, которые отвечают на DDC/CI.
fn externals() -> Vec<External> {
    let mut screens: Vec<HMONITOR> = Vec::new();
    let mut out = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut screens as *mut _ as isize));
        for m in screens {
            let mut n = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut list = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m, &mut list).is_err() {
                continue;
            }
            for p in list {
                let mut e = External { handle: p.hPhysicalMonitor, min: 0, max: 0, now: 0 };
                let ok = GetMonitorBrightness(e.handle, &mut e.min, &mut e.now, &mut e.max) != 0;
                if ok && e.max > e.min {
                    out.push(e);
                }
            }
        }
    }
    out
}

fn percent(e: &External) -> u32 {
    (e.now.saturating_sub(e.min) * 100 + (e.max - e.min) / 2) / (e.max - e.min)
}

pub fn probe() -> String {
    let panel = connect().and_then(|s| panel_get(&s));
    format!("panel {panel:?}, external {:?}", externals().iter().map(percent).collect::<Vec<_>>())
}

/// Отдельный поток: монитор отвечает на команду десятки миллисекунд, интерфейс этого ждать не должен.
pub fn watch(p: EventLoopProxy<Msg>, wanted: Receiver<u32>) {
    let wmi = connect().ok();
    let read_panel = || wmi.as_ref().and_then(|s| panel_get(s).ok());
    let mut panel = read_panel();
    let mut screens = externals();
    let mut shown = None;
    let mut quiet = true;
    let mut touched: Option<Instant> = None;
    let mut scanned = Instant::now();
    loop {
        let now = panel.or_else(|| screens.first().map(percent));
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
                for e in &mut screens {
                    let raw = e.min + (e.max - e.min) * v / 100;
                    if unsafe { SetMonitorBrightness(e.handle, raw) } != 0 {
                        e.now = raw;
                    }
                }
                touched = Some(Instant::now());
                shown = Some(v);
            }
            Err(RecvTimeoutError::Timeout) => {
                panel = read_panel();
                // мониторы подключают и отключают, но часто их опрашивать нельзя: DDC/CI медленный
                if scanned.elapsed() > Duration::from_secs(30) {
                    screens = externals();
                    scanned = Instant::now();
                    quiet = true;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
