//! Датчики для кружков: видеокарта NVIDIA (библиотека драйвера nvml.dll), остальные видеокарты (`card.rs`)
//! заполненность системного диска и скорость сети (`flow.rs`).
//! Температуру процессора и кулеры корпуса Windows без драйвера с правами администратора не отдаёт.
use crate::card::Card;
use crate::flow::Flow;
use crate::sys::Flag;
use crate::Msg;
use serde_json::{json, Value};
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::{s, w, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::LibraryLoader::*;

/// Интерфейсу сейчас нужны эти показания.
pub static WANTED: Flag = Flag::new();
/// И видеокарта тоже. Ради одной сети или диска её помощника не держим.
pub static VIDEO: AtomicBool = AtomicBool::new(false);
// Reuse the existing sensor sample, including unchanged rates, for the visible network face.
pub static NETWORK_WIDGET: AtomicBool = AtomicBool::new(false);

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

struct Nvml {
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

/// Первая видеокарта NVIDIA.
fn card() -> Option<Nvml> {
    unsafe {
        let lib = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let init: unsafe extern "C" fn() -> u32 = find(lib, s!("nvmlInit_v2"))?;
        let first: unsafe extern "C" fn(u32, *mut Dev) -> u32 = find(lib, s!("nvmlDeviceGetHandleByIndex_v2"))?;
        let mut dev = std::ptr::null_mut();
        if init() != 0 || first(0, &mut dev) != 0 {
            return None;
        }
        Some(Nvml {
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

impl Nvml {
    /// Одна температура: в игре остальное не трогаем.
    fn warm(&self) -> Value {
        let mut n = 0;
        json!({"temp": (unsafe { (self.temp)(self.dev, 0, &mut n) } == 0).then_some(n)})
    }

    fn read(&self) -> Value {
        unsafe {
            let mut n = 0;
            let temp = ((self.temp)(self.dev, 0, &mut n) == 0).then_some(n);
            let fan = ((self.fan)(self.dev, &mut n) == 0).then_some(n.min(100));
            let mut l = Load::default();
            let load = ((self.load)(self.dev, &mut l) == 0).then_some(l.gpu);
            let mut m = Memory::default();
            let vram = ((self.memory)(self.dev, &mut m) == 0).then(|| percent(m.used, m.total)).flatten();
            json!({"temp": temp, "fan": fan, "gpu": load, "vram": vram})
        }
    }
}

/// Помощник: на каждую строку отвечает показаниями. Программа закрылась, строк больше нет, и он выходит сам.
pub fn serve() {
    let Some(card) = card() else { return };
    for line in std::io::stdin().lines().map_while(Result::ok) {
        if writeln!(std::io::stdout(), "{}", if line == "t" { card.warm() } else { card.read() }).is_err() {
            return;
        }
    }
}

/// Видеокарта через помощника. Библиотека драйвера занимает 20 МБ и навсегда остаётся в том процессе,
/// который её открыл, поэтому открывает её отдельный процесс, и только пока показания нужны.
pub struct Helper {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Helper {
    fn new() -> Option<Helper> {
        let root = std::env::var_os("SystemRoot")?;
        if !std::path::Path::new(&root).join("System32\\nvml.dll").exists() {
            return None;
        }
        const NO_WINDOW: u32 = 0x0800_0000;
        let mut child = Command::new(std::env::current_exe().ok()?).arg("--sense").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().ok()?;
        let (to, from) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
        let mut gpu = Helper { child, to, from };
        gpu.ask("").is_some().then_some(gpu)
    }

    fn ask(&mut self, what: &str) -> Option<Value> {
        writeln!(self.to, "{what}").ok()?;
        let mut line = String::new();
        self.from.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Видеокарта: NVIDIA через помощника, любая другая через саму Windows.
pub enum Gpu {
    Nvidia(Helper),
    Other(Card),
}

impl Gpu {
    pub fn new() -> Option<Gpu> {
        Helper::new().map(Gpu::Nvidia).or_else(|| Card::new().map(Gpu::Other))
    }

    pub fn temp(&mut self) -> Option<u32> {
        match self {
            Gpu::Nvidia(h) => h.ask("t")?["temp"].as_u64().map(|t| t as u32),
            Gpu::Other(c) => c.temp(),
        }
    }

    fn read(&mut self) -> Option<Value> {
        match self {
            Gpu::Nvidia(h) => h.ask(""),
            Gpu::Other(c) => Some(c.read()),
        }
    }
}

/// Помощник мог закрыться, а драйвер обновиться: тогда берём нового, но не чаще раза в минуту.
#[derive(Default)]
pub struct Video {
    gpu: Option<Gpu>,
    failed: Option<Instant>,
}

impl Video {
    pub fn with(gpu: Option<Gpu>) -> Video {
        Video { failed: gpu.is_none().then(Instant::now), gpu }
    }

    fn read(&mut self) -> Option<Value> {
        if self.gpu.is_none() && self.failed.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            *self = Video::with(Gpu::new());
        }
        let v = self.gpu.as_mut()?.read().filter(|v| v.as_object().is_some_and(|o| o.values().any(|v| !v.is_null())));
        if v.is_none() {
            *self = Video::with(None);
        }
        v
    }
}

/// Насколько заполнен системный диск, в процентах.
fn disk() -> Option<u64> {
    let root: Vec<u16> = std::env::var("SystemDrive").unwrap_or("C:".into()).encode_utf16().chain([92, 0]).collect();
    let (mut all, mut free) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(windows::core::PCWSTR(root.as_ptr()), None, Some(&mut all), Some(&mut free)) }.ok()?;
    percent(all.saturating_sub(free), all)
}

pub fn read(card: &mut Video) -> Value {
    let mut v = card.read().unwrap_or(json!({}));
    v["t"] = json!("sense");
    v["disk"] = json!(disk());
    v
}

pub fn watch(p: EventLoopProxy<Msg>) {
    /// Островок часто открывают несколько раз подряд, поэтому помощника отпускаем не сразу.
    const KEEP: Duration = Duration::from_secs(20);
    let mut sent = Value::Null;
    let mut card: Option<(Video, Instant)> = None;
    let mut flow = Flow::default();
    std::thread::sleep(Duration::from_secs(3)); // не мешаем запуску
    loop {
        // первый раз читаем сразу и всё: интерфейсу нужно знать, что вообще есть; в игре на весь экран не читаем
        let first = sent.is_null();
        if first || WANTED.get() && !crate::HIDDEN.load(Ordering::Relaxed) {
            let mut v = if first || VIDEO.load(Ordering::Relaxed) {
                let card = card.get_or_insert_with(|| (Video::default(), Instant::now()));
                card.1 = Instant::now();
                read(&mut card.0)
            } else {
                json!({"t": "sense", "part": true, "disk": disk()})
            };
            v["net"] = json!(flow.read());
            if v != sent || NETWORK_WIDGET.load(Ordering::Relaxed) {
                if p.send_event(Msg::ToUi(v.clone())).is_err() {
                    return;
                }
                sent = v;
            }
        }
        if card.as_ref().is_some_and(|c| c.1.elapsed() >= KEEP) {
            card = None;
        }
        if WANTED.get() {
            std::thread::sleep(Duration::from_secs(2));
        } else {
            WANTED.wait(card.is_some().then_some(KEEP));
        }
    }
}

pub fn probe() -> String {
    let raw = Card::new().map_or("Windows не знает видеокарты".into(), |c| c.probe());
    format!("{} ({raw})", read(&mut Video::default()))
}
