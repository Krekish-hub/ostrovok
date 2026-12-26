//! Спрятать чужое окно, не сворачивая его: программа дальше рисует, а на экране её нет. Так виртуальные столы Windows
//! прячут окна других столов. Просим об этом саму оболочку Windows: чужому процессу такое окно не подчиняется.
use std::ffi::c_void;
use windows::core::{Interface, Result, GUID, HRESULT};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::{CoCreateInstance, IServiceProvider, CLSCTX_LOCAL_SERVER};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetPropW, RemovePropW, SetPropW};

const SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);

/// Окно, спрятанное сейчас.
static HID: AtomicIsize = AtomicIsize::new(0);

/// Это окно прячем мы, и ненадолго: из списков оно пропадать не должно.
pub fn holds(h: HWND) -> bool {
    !h.is_invalid() && HID.load(Ordering::Acquire) == h.0 as isize
}

#[windows::core::interface("1841c6d7-4f9d-42c0-af41-8747538f10e5")]
unsafe trait Views: windows::core::IUnknown {
    unsafe fn all(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn sorted(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn named(&self, id: *const u16, out: *mut *mut c_void) -> HRESULT;
    unsafe fn of(&self, h: HWND, out: *mut *mut c_void) -> HRESULT;
}

#[windows::core::interface("372e1d3b-38d3-42e4-a15b-8ab2b178f513")]
unsafe trait View: windows::core::IUnknown {
    // начало общее у всех объектов WinRT
    unsafe fn ids(&self, n: *mut u32, out: *mut *mut GUID) -> HRESULT;
    unsafe fn class(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn trust(&self, out: *mut i32) -> HRESULT;
    unsafe fn focus(&self) -> HRESULT;
    unsafe fn switch(&self) -> HRESULT;
    unsafe fn back(&self, call: *mut c_void) -> HRESULT;
    unsafe fn thumb(&self, out: *mut HWND) -> HRESULT;
    unsafe fn monitor(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn seen(&self, out: *mut i32) -> HRESULT;
    unsafe fn cloak(&self, kind: u32, flags: i32) -> HRESULT;
}

pub struct Veil(Views);

impl Veil {
    pub fn new() -> Result<Veil> {
        unsafe {
            let shell: IServiceProvider = CoCreateInstance(&SHELL, None, CLSCTX_LOCAL_SERVER)?;
            Ok(Veil(shell.QueryService(&Views::IID)?))
        }
    }

    /// Спрятать окно, пока жив ответ.
    pub fn hide(&self, h: HWND) -> Result<Hidden> {
        let view = self.view(h)?;
        // пометка на самом окне: если островок оборвётся на полпути, следующий запуск найдёт окно и вернёт
        unsafe { SetPropW(h, w!("OstrovokVeil"), Some(HANDLE(1 as _)))? };
        HID.store(h.0 as isize, Ordering::Release);
        let it = Hidden { view, h };
        draw(&it.view, true)?;
        Ok(it)
    }

    /// Вернуть на вид окна, которые прошлый островок спрятал и не успел показать.
    pub fn heal(&self) {
        unsafe extern "system" fn each(h: HWND, all: LPARAM) -> windows::core::BOOL {
            if !GetPropW(h, w!("OstrovokVeil")).is_invalid() {
                (*(all.0 as *mut Vec<HWND>)).push(h);
            }
            true.into()
        }
        let mut all: Vec<HWND> = Vec::new();
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
        for h in all {
            let _ = self.view(h).and_then(|v| draw(&v, false));
            let _ = unsafe { RemovePropW(h, w!("OstrovokVeil")) };
        }
    }

    fn view(&self, h: HWND) -> Result<View> {
        unsafe {
            let mut v = std::ptr::null_mut();
            self.0.of(h, &mut v).ok()?;
            if v.is_null() { Err(E_FAIL.into()) } else { Ok(View::from_raw(v)) }
        }
    }
}

/// Каким покровом: тем, что у виртуальных столов. Обычный (1) проводник снимает сам, как только окно стало активным,
/// а становится оно им, едва проснётся.
const DESK: u32 = 2;

fn draw(v: &View, on: bool) -> Result<()> {
    unsafe { v.cloak(DESK, if on { 2 } else { 0 }).ok() }
}

pub fn cloaked(h: HWND) -> bool {
    let mut n = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut n as *mut _ as _, 4) };
    n != 0
}

/// Спрятанное окно. Отпустили: снова на виду.
pub struct Hidden {
    view: View,
    h: HWND,
}

impl Hidden {
    /// Всё ещё спрятано.
    pub fn holds(&self) -> bool {
        cloaked(self.h)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if draw(&self.view, false).is_err() {
            let _ = draw(&self.view, false);
        }
        HID.store(0, Ordering::Release);
        let _ = unsafe { RemovePropW(self.h, w!("OstrovokVeil")) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::WindowsAndMessaging::*;


    #[test]
    #[ignore = "второй процесс для проверки ниже"]
    fn stranger() {
        if std::env::var_os("OSTROVOK_STRANGER").is_none() {
            return;
        }
        unsafe {
            let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_APPWINDOW, w!("STATIC"), w!("проба завесы"), WS_OVERLAPPEDWINDOW, -9000, 100, 800, 600, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let (mut m, from) = (MSG::default(), Instant::now());
            while from.elapsed() < Duration::from_secs(6) {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// Настоящая программа просыпается спрятанной и остаётся такой, даже став активной. OSTROVOK_CLASS: класс её окна.
    #[test]
    #[ignore = "окно на экране, запускать руками"]
    fn wakes() {
        let Ok(class) = std::env::var("OSTROVOK_CLASS") else { return };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let h = FindWindowW(&windows::core::HSTRING::from(class), None).unwrap();
            let v = Veil::new().unwrap();
            for big in [false, true] {
                for how in [if big { SW_MAXIMIZE } else { SW_RESTORE }, SW_MINIMIZE] {
                    let _ = ShowWindowAsync(h, how);
                    std::thread::sleep(Duration::from_millis(700));
                }
                let own = v.hide(h).unwrap();
                let _ = ShowWindowAsync(h, SW_RESTORE);
                let from = Instant::now();
                while from.elapsed() < Duration::from_millis(700) {
                    assert!(cloaked(h), "показалось через {} мс", from.elapsed().as_millis());
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert!(!IsIconic(h).as_bool() && IsZoomed(h).as_bool() == big);
                drop(own);
                assert!(!cloaked(h));
            }
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
    }

    #[test]
    #[ignore = "окно второго процесса за краем экрана"]
    fn veils() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut child = std::process::Command::new(std::env::current_exe().unwrap()).args(["pour::veil::tests::stranger", "--exact", "--include-ignored"]).env("OSTROVOK_STRANGER", "1").stdout(std::process::Stdio::null()).spawn().unwrap();
            let from = Instant::now();
            let h = loop {
                if let Ok(h) = FindWindowW(None, w!("проба завесы")) {
                    break h;
                }
                assert!(from.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(10));
            };
            let v = Veil::new().unwrap();
            // оболочка узнаёт о новом окне не сразу
            let own = loop {
                match v.hide(h) {
                    Ok(own) => break own,
                    Err(e) => assert!(from.elapsed() < Duration::from_secs(5), "{e}"),
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            assert!(cloaked(h) && holds(h));
            drop(own);
            assert!(!cloaked(h) && !holds(h));
            // островок оборвался на полпути: пометка на окне осталась, и следующий его вернёт
            std::mem::forget(v.hide(h).unwrap());
            assert!(cloaked(h));
            Veil::new().unwrap().heal();
            assert!(!cloaked(h) && GetPropW(h, w!("OstrovokVeil")).is_invalid());
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
