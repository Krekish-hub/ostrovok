//! Тяжёлый сбой, о котором Rust не узнаёт: обращение к чужой памяти, падение видеодрайвера.
//! В этот миг нельзя просить память и трогать обычные файлы, поэтому файл открыт заранее, а строка собирается на месте.
use std::fmt::Write;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HMODULE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};

const NAME: &str = "crash.txt";
static FILE: AtomicIsize = AtomicIsize::new(0);

struct Line([u8; 200], usize);

impl Write for Line {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.0.len() - self.1);
        self.0[self.1..self.1 + n].copy_from_slice(&s.as_bytes()[..n]);
        self.1 += n;
        Ok(())
    }
}

/// Следить за тяжёлыми сбоями этого процесса.
pub fn arm() {
    unsafe {
        let path: Vec<u16> = super::file(NAME).as_os_str().encode_wide().chain([0]).collect();
        let Ok(h) = CreateFileW(PCWSTR(path.as_ptr()), FILE_APPEND_DATA.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, None) else { return };
        FILE.store(h.0 as isize, Ordering::Relaxed);
        SetUnhandledExceptionFilter(Some(last));
    }
}

unsafe extern "system" fn last(why: *const EXCEPTION_POINTERS) -> i32 {
    static ONCE: AtomicBool = AtomicBool::new(false);
    let Some(e) = why.as_ref().and_then(|w| w.ExceptionRecord.as_ref()) else { return 0 };
    if ONCE.swap(true, Ordering::Relaxed) {
        return 0;
    }
    let at = e.ExceptionAddress as usize;
    let mut line = Line([0; 200], 0);
    let _ = write!(line, "{:08X} ", e.ExceptionCode.0);
    let mut m = HMODULE::default();
    if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(at as *const u16), &mut m).is_ok() {
        let mut path = [0u16; 260];
        let n = GetModuleFileNameW(Some(m), &mut path) as usize;
        // папка расскажет лишнее, хватит имени библиотеки
        let from = path[..n].iter().rposition(|c| *c == b'\\' as u16).map_or(0, |n| n + 1);
        for c in char::decode_utf16(path[from..n].iter().copied()) {
            let _ = line.write_char(c.unwrap_or('?'));
        }
        let _ = write!(line, "+{:X}", at - m.0 as usize);
    } else {
        let _ = line.write_str("вне библиотек");
    }
    let _ = line.write_str("\n");
    let _ = WriteFile(HANDLE(FILE.load(Ordering::Relaxed) as _), Some(&line.0[..line.1]), None, None);
    // дальше Windows закрывает программу как обычно
    0
}

/// Сбои с прошлого раза; прочитанное стираем.
pub fn told() -> Vec<String> {
    let path = super::file(NAME);
    let all = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    if !all.is_empty() {
        let _ = std::fs::OpenOptions::new().write(true).truncate(true).open(path);
    }
    all.lines().map(String::from).collect()
}

/// Проверка: уронить программу по-настоящему.
#[cfg(debug_assertions)]
pub fn drop_dead() {
    unsafe { std::hint::black_box(8usize as *mut u8).write_volatile(1) };
}
