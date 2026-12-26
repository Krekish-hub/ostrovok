//! Служебные каналы USB-устройств (HID): какие есть и как с ними переговорить, не дожидаясь спящих.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

pub struct Port(HANDLE);

impl Drop for Port {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

thread_local! {
    /// Разговор для отчёта; None: не записываем.
    static TALK: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Выполнить и вернуть, какие байты ушли и пришли: только начала, и не больше дюжины сообщений.
pub fn overhear<T>(on: bool, f: impl FnOnce() -> T) -> (T, Vec<String>) {
    TALK.with(|t| *t.borrow_mut() = on.then(Vec::new));
    let got = f();
    (got, TALK.with(|t| t.borrow_mut().take()).unwrap_or_default())
}

fn note(sign: char, bytes: &[u8]) {
    TALK.with(|t| if let Some(t) = t.borrow_mut().as_mut().filter(|t| t.len() < 12) {
        let end = bytes.iter().rposition(|b| *b != 0).map_or(1, |n| n + 1).min(16);
        t.push(format!("{sign}{}", bytes[..end].iter().map(|b| format!("{b:02X}")).collect::<String>()));
    });
}

/// Один канал: чей он и какой длины в нём сообщения (вместе с номером).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    /// Номер части устройства, `mi_02`.
    pub part: Option<u8>,
    pub page: u16,
    pub usage: u16,
    pub input: usize,
    pub output: usize,
    pub feature: usize,
}

impl Face {
    /// Само устройство: у всех каналов одной его части общее.
    pub fn whole(&self) -> String {
        let cut = |s: &str| s.rfind('&').map_or(s.len(), |n| n);
        let mut bits = self.path.split('#');
        let (_, id, node) = (bits.next(), bits.next().unwrap_or(""), bits.next().unwrap_or(""));
        format!("{}#{}", &id[..id.find("&col").unwrap_or(id.len())], &node[..cut(node)])
    }

    pub fn is(&self, vid: u16, pids: &[u16]) -> bool {
        self.vid == vid && pids.contains(&self.pid)
    }

    /// Служебный канал с такими длинами сообщений.
    pub fn own(&self, input: usize, output: usize) -> bool {
        self.page >= 0xFF00 && (self.input, self.output) == (input, output)
    }

    /// Через Bluetooth, а не через приёмник и не по проводу.
    pub fn air(&self) -> bool {
        self.path.contains("{00001124-") || self.path.contains("{00001812-")
    }
}

/// Пути всех подключённых каналов. К самим устройствам не обращаемся.
pub fn paths() -> Vec<String> {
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
        list.split(|c| *c == 0).filter(|p| !p.is_empty()).map(|one| String::from_utf16_lossy(one).to_lowercase()).collect()
    }
}

/// Подключили или вынули что-то с такими каналами. Без этого список пришлось бы перечитывать каждые две секунды.
static FRESH: AtomicBool = AtomicBool::new(false);

/// Известия Windows о подключённых вещах; `None`: она о них не говорит.
pub struct Bell(Option<HCMNOTIFICATION>);

unsafe extern "system" fn rung(_: HCMNOTIFICATION, _: *const core::ffi::c_void, _: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
    FRESH.store(true, Ordering::Relaxed);
    0
}

impl Bell {
    pub fn hang() -> Bell {
        unsafe {
            let mut f = CM_NOTIFY_FILTER { cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, ..Default::default() };
            f.u.DeviceInterface.ClassGuid = HidD_GetHidGuid();
            let mut h = HCMNOTIFICATION::default();
            Bell((CM_Register_Notification(&f, None, Some(rung), &mut h) == CR_SUCCESS).then_some(h))
        }
    }

    /// Пора ли перечитать список каналов.
    pub fn rang(&self) -> bool {
        FRESH.swap(false, Ordering::Relaxed) || self.0.is_none()
    }
}

impl Drop for Bell {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            let _ = unsafe { CM_Unregister_Notification(h) };
        }
    }
}

/// Число после метки: `vid_046d` у USB, `vid&02046d` у Bluetooth (впереди ещё, кто выдал номер).
fn number(path: &str, mark: &str) -> Option<u16> {
    let tail = &path[path.find(mark)? + mark.len()..];
    let end = tail.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(tail.len());
    u16::from_str_radix(&tail[end.saturating_sub(4)..end], 16).ok()
}

/// Каналы с их описанием. Открываем без права читать и писать: так Windows отдаёт описание, не трогая устройство.
pub fn faces(paths: &[String]) -> Vec<Face> {
    paths.iter().filter_map(|path| {
        let vid = number(path, "vid_").or_else(|| number(path, "vid&"))?;
        let pid = number(path, "pid_").or_else(|| number(path, "pid&"))?;
        let c = caps(&open(path, 0, FILE_FLAGS_AND_ATTRIBUTES(0))?)?;
        let part = number(path, "&mi_").map(|n| n as u8);
        let long = |n: u16| n as usize;
        Some(Face { path: path.clone(), vid, pid, part, page: c.UsagePage, usage: c.Usage, input: long(c.InputReportByteLength), output: long(c.OutputReportByteLength), feature: long(c.FeatureReportByteLength) })
    }).collect()
}

fn open(path: &str, access: u32, flags: FILE_FLAGS_AND_ATTRIBUTES) -> Option<Port> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    unsafe { CreateFileW(PCWSTR(wide.as_ptr()), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, flags, None) }.ok().map(Port)
}

/// Канал, из которого можно читать с ограничением по времени: спящее устройство не отвечает вовсе.
pub fn talk(path: &str) -> Option<Port> {
    open(path, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_FLAG_OVERLAPPED)
}

/// Канал, который только слушаем: вещь сама рассказывает о заряде.
pub fn listen(path: &str) -> Option<Port> {
    open(path, GENERIC_READ.0, FILE_FLAG_OVERLAPPED)
}

/// Канал только для отчётов свойств. Каналы мыши и клавиатуры Windows читать не даёт, а свойства отдаёт и так.
pub fn quiet(path: &str) -> Option<Port> {
    open(path, 0, FILE_FLAGS_AND_ATTRIBUTES(0))
}

pub fn caps(port: &Port) -> Option<HIDP_CAPS> {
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

/// Имя, которое дал завод: «AJAZZ 2.4G 8K».
pub fn title(path: &str) -> Option<String> {
    let port = quiet(path)?;
    let mut name = [0u16; 126];
    let known = unsafe { HidD_GetProductString(port.0, name.as_mut_ptr() as _, size_of_val(&name) as u32) };
    let name = String::from_utf16_lossy(name.split(|c| *c == 0).next()?);
    known.then(|| name.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty())
}

impl Port {
    /// Одно чтение или запись, не дольше `ms`.
    fn transfer(&self, buf: &mut [u8], write: bool, ms: u32) -> bool {
        unsafe {
            let Ok(event) = CreateEventW(None, true, false, None) else { return false };
            let event = Port(event);
            let mut o = OVERLAPPED { hEvent: event.0, ..Default::default() };
            let started = if write { WriteFile(self.0, Some(&*buf), None, Some(&mut o)) } else { ReadFile(self.0, Some(&mut *buf), None, Some(&mut o)) };
            if started.is_err_and(|e| e.code() != windows::Win32::Foundation::ERROR_IO_PENDING.to_hresult()) {
                return false;
            }
            let mut n = 0;
            if WaitForSingleObject(event.0, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.0, Some(&o));
            }
            // дожидаемся и отмены: пока запрос жив, Windows пишет в наш буфер. Успел перед самой отменой, тоже хорошо
            GetOverlappedResult(self.0, &o, &mut n, true).is_ok()
        }
    }

    /// Запрос, дополненный нулями до `len`: короче канал не примет.
    pub fn send(&self, ask: &[u8], len: usize) -> bool {
        note('>', ask);
        let mut buf = ask.to_vec();
        buf.resize(len.max(ask.len()), 0);
        self.transfer(&mut buf, true, 500)
    }

    /// Ждём свой ответ: в канал приходят и чужие сообщения.
    pub fn answer<T>(&self, len: usize, good: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
        self.wait(len, 3000, good)
    }

    /// То же, но не дольше `ms`.
    pub fn wait<T>(&self, len: usize, ms: u64, mut good: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
            if left == 0 {
                return None;
            }
            match self.hear(len, left) {
                Some(got) => if let Some(v) = good(&got) {
                    return Some(v);
                },
                // отказ сразу, а не по времени: устройство вынули, крутиться незачем
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    /// Одно сообщение, если придёт за `ms`.
    pub fn hear(&self, len: usize, ms: u32) -> Option<Vec<u8>> {
        let mut got = vec![0u8; len];
        let heard = self.transfer(&mut got, false, ms);
        if heard {
            note('<', &got);
        }
        heard.then_some(got)
    }

    /// Спросить и дождаться своего ответа. Короткий ответ дополняем нулями, чтобы не проверять длину в каждом разборе.
    pub fn query<T>(&self, f: &Face, ask: &[u8], ms: u64, mut good: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
        if !self.send(ask, f.output) && !self.set_output(ask, f.output) {
            return None;
        }
        self.wait(f.input, ms, |got| {
            let mut long = got.to_vec();
            long.resize(got.len().max(72), 0);
            good(&long)
        })
    }

    /// То же отчётами свойств: спросили, подождали `pause`, прочитали отчёт с номером `id`, и так до `tries` раз.
    pub fn trade<T>(&self, f: &Face, ask: &[u8], id: u8, (pause, tries): (u64, u32), good: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
        if !self.set_feature(ask, f.feature) {
            return None;
        }
        (0..tries).find_map(|_| {
            std::thread::sleep(Duration::from_millis(pause));
            let mut got = self.feature(id, f.feature)?;
            got.resize(got.len().max(72), 0);
            good(&got)
        })
    }

    pub fn set_feature(&self, ask: &[u8], len: usize) -> bool {
        note('>', ask);
        let mut buf = ask.to_vec();
        buf.resize(len.max(ask.len()), 0);
        unsafe { HidD_SetFeature(self.0, buf.as_ptr() as _, buf.len() as u32) }
    }

    /// Отчёт свойств с номером `id`.
    pub fn feature(&self, id: u8, len: usize) -> Option<Vec<u8>> {
        let mut got = vec![0u8; len];
        *got.first_mut()? = id;
        let heard = unsafe { HidD_GetFeature(self.0, got.as_mut_ptr() as _, len as u32) };
        if heard {
            note('<', &got);
        }
        heard.then_some(got)
    }

    /// Последнее входящее сообщение с номером `id`.
    pub fn input(&self, id: u8, len: usize) -> Option<Vec<u8>> {
        let mut got = vec![0u8; len];
        *got.first_mut()? = id;
        unsafe { HidD_GetInputReport(self.0, got.as_mut_ptr() as _, len as u32) }.then_some(got)
    }

    pub fn set_output(&self, ask: &[u8], len: usize) -> bool {
        let mut buf = ask.to_vec();
        buf.resize(len.max(ask.len()), 0);
        unsafe { HidD_SetOutputReport(self.0, buf.as_ptr() as _, buf.len() as u32) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings() {
        FRESH.store(false, Ordering::Relaxed);
        let bell = Bell::hang();
        // не берётся она только у подделок под Windows: тогда список перечитываем сами, как раньше
        println!("известия о вещах: {}", bell.0.is_some());
        assert_eq!(bell.rang(), bell.0.is_none());
        FRESH.store(true, Ordering::Relaxed);
        assert!(bell.rang());
        assert_eq!(bell.rang(), bell.0.is_none(), "одно известие, один взгляд");
    }

    #[test]
    fn numbers() {
        let usb = r"\\?\hid#vid_3151&pid_5007&mi_02#8&1c&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!((number(usb, "vid_"), number(usb, "pid_"), number(usb, "&mi_")), (Some(0x3151), Some(0x5007), Some(2)));
        let air = r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02046d_pid&b034_rev&0011_c0a1&col02#9&2d&0&0001#{4d1e55b2}";
        assert_eq!((number(air, "vid_"), number(air, "vid&"), number(air, "pid&")), (None, Some(0x046D), Some(0xB034)));
        let whole = |path: &str| Face { path: path.into(), ..Default::default() }.whole();
        assert_eq!(whole(r"\\?\hid#vid_046d&pid_c547&mi_02&col01#9&1a2b&0&0000#{4d}"), whole(r"\\?\hid#vid_046d&pid_c547&mi_02&col02#9&1a2b&0&0001#{4d}"));
        assert_ne!(whole(r"\\?\hid#vid_046d&pid_c547&mi_02&col01#9&1a2b&0&0000#{4d}"), whole(r"\\?\hid#vid_046d&pid_c547&mi_02&col02#9&3c4d&0&0001#{4d}"));
        assert!(Face { path: air.into(), ..Default::default() }.air() && !Face { path: usb.into(), ..Default::default() }.air());
    }
}
