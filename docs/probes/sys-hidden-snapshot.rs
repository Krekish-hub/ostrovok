#[link(name="kernel32")] extern "system" { fn QueryThreadCycleTime(h: *mut std::ffi::c_void, cycles: *mut u64) -> i32; }
use serde_json::{json, Value};
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use std::{mem::size_of, hint::black_box, time::Instant};
pub fn ram() -> u32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    m.dwMemoryLoad
}
pub fn battery() -> (Option<u8>, bool) {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return (None, false);
    }
    let present = s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100;
    (present.then_some(s.BatteryLifePercent), s.ACLineStatus == 1)
}
fn main() {
    let sent = Value::Null;
    let tick = || {
        let (batt, ac) = battery();
        let v = json!({"t": "sys", "cpu": black_box(37u64), "ram": ram(), "batt": batt, "ac": ac});
        let far = |k: &str| (v[k].as_f64().unwrap_or(-9.0) - sent[k].as_f64().unwrap_or(-9.0)).abs() > 2.0;
        let worth = black_box(false) || far("cpu") || far("ram") || v["batt"] != sent["batt"] || v["ac"] != sent["ac"];
        black_box(v != sent && worth && !black_box(true));
    };
    for _ in 0..100 { tick(); }
    let count = 10000u64;
    let mut before = 0u64;
    let mut after = 0u64;
    unsafe { assert_ne!(QueryThreadCycleTime(GetCurrentThread().0, &mut before), 0); }
    let start = Instant::now();
    for _ in 0..count { tick(); }
    let ns = start.elapsed().as_nanos();
    unsafe { assert_ne!(QueryThreadCycleTime(GetCurrentThread().0, &mut after), 0); }
    println!("{}", json!({"probe":"sys_hidden_snapshot", "calls":count, "elapsed_ns":ns as u64, "ns_per_tick":ns as u64/count,"cycles_per_tick":after.saturating_sub(before)/count, "scope":"battery+RAM+JSON+worth, hidden=true OPEN=false sent=null cpu=37; excludes CPU sampling, fullscreen, games, reposition, no user data printed"}));
}