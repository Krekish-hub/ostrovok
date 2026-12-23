//! Датчики для кружков: видеокарта NVIDIA (библиотека драйвера nvml.dll) и заполненность системного диска.
//! Температуру процессора и кулеры корпуса Windows без драйвера с правами администратора не отдаёт.
use crate::Msg;
use serde_json::{json, Value};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::{s, w, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::LibraryLoader::*;

/// Интерфейсу сейчас нужны эти показания.
pub static WANTED: AtomicBool = AtomicBool::new(false);

type Dev = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Load {
    gpu: u32,
    memory: u32,
}
#[repr(C)]
#[derive(Default)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

pub struct Card {
    dev: Dev,
    temp: unsafe extern "C" fn(Dev, u32, *mut u32) -> u32,
    fan: unsafe extern "C" fn(Dev, *mut u32) -> u32,
    load: unsafe extern "C" fn(Dev, *mut Load) -> u32,
    memory: unsafe extern "C" fn(Dev, *mut Memory) -> u32,
}

/// Функция библиотеки. Тип `T` обязан совпадать с описанием в nvml.h.
unsafe fn find<T: Copy>(lib: HMODULE, name: PCSTR) -> Option<T> {
    GetProcAddress(lib, name).map(|f| std::mem::transmute_copy(&f))
}

/// Первая видеокарта. Библиотека остаётся загруженной до выхода.
pub fn card() -> Option<Card> {
    unsafe {
        let lib = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let init: unsafe extern "C" fn() -> u32 = find(lib, s!("nvmlInit_v2"))?;
        let first: unsafe extern "C" fn(u32, *mut Dev) -> u32 = find(lib, s!("nvmlDeviceGetHandleByIndex_v2"))?;
        let mut dev = std::ptr::null_mut();
        if init() != 0 || first(0, &mut dev) != 0 {
            return None;
        }
        Some(Card {
            dev,
            temp: find(lib, s!("nvmlDeviceGetTemperature"))?,
            fan: find(lib, s!("nvmlDeviceGetFanSpeed"))?,
            load: find(lib, s!("nvmlDeviceGetUtilizationRates"))?,
            memory: find(lib, s!("nvmlDeviceGetMemoryInfo"))?,
        })
    }
}

fn percent(part: u64, all: u64) -> Option<u64> {
    (all > 0).then(|| (part * 100 + all / 2) / all)
}

pub fn read(card: Option<&Card>) -> Value {
    let (mut temp, mut fan, mut load, mut vram, mut disk) = (None, None, None, None, None);
    unsafe {
        if let Some(c) = card {
            let mut n = 0;
            temp = ((c.temp)(c.dev, 0, &mut n) == 0).then_some(n);
            fan = ((c.fan)(c.dev, &mut n) == 0).then_some(n.min(100));
            let mut l = Load::default();
            load = ((c.load)(c.dev, &mut l) == 0).then_some(l.gpu);
            let mut m = Memory::default();
            vram = ((c.memory)(c.dev, &mut m) == 0).then(|| percent(m.used, m.total)).flatten();
        }
        let root: Vec<u16> = std::env::var("SystemDrive").unwrap_or("C:".into()).encode_utf16().chain([92, 0]).collect();
        let (mut all, mut free) = (0, 0);
        if GetDiskFreeSpaceExW(windows::core::PCWSTR(root.as_ptr()), None, Some(&mut all), Some(&mut free)).is_ok() {
            disk = percent(all.saturating_sub(free), all);
        }
    }
    json!({"t": "sense", "temp": temp, "fan": fan, "gpu": load, "vram": vram, "disk": disk})
}

pub fn watch(p: EventLoopProxy<Msg>) {
    let card = card();
    let mut sent = Value::Null;
    loop {
        // первый раз читаем сразу: интерфейсу нужно знать, что вообще есть; в игре на весь экран не читаем
        if sent.is_null() || WANTED.load(Ordering::Relaxed) && !crate::HIDDEN.load(Ordering::Relaxed) {
            let v = read(card.as_ref());
            if v != sent {
                if p.send_event(Msg::ToUi(v.clone())).is_err() {
                    return;
                }
                sent = v;
            }
        }
        // ждём до двух секунд, но на просьбу интерфейса отвечаем быстро
        let was = WANTED.load(Ordering::Relaxed);
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(250));
            if WANTED.load(Ordering::Relaxed) && !was {
                break;
            }
        }
    }
}

pub fn probe() -> String {
    read(card().as_ref()).to_string()
}
