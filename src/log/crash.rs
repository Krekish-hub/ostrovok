//! Тяжёлый сбой, о котором Rust не узнаёт: обращение к чужой памяти, падение видеодрайвера.
//! В этот миг нельзя просить память и трогать обычные файлы, поэтому файл открыт заранее, а строка собирается на месте.
use std::fmt::Write;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::System::Recovery::{RegisterApplicationRestart, RESTART_NO_HANG, RESTART_NO_PATCH, RESTART_NO_REBOOT};
use windows::Win32::Foundation::{HANDLE, HMODULE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, SetEvent, TerminateProcess, WaitForSingleObject, INFINITE};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};

const NAME: &str = "crash.txt";
static FILE: AtomicIsize = AtomicIsize::new(0);
/// Звонок потоку, который поднимет новый островок.
static BELL: AtomicIsize = AtomicIsize::new(0);
/// Чей это процесс и где лежит Windows (маленькими буквами).
static MINE: OnceLock<(&str, Vec<u16>)> = OnceLock::new();

struct Line([u8; 200], usize);

impl Write for Line {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.0.len() - self.1);
        self.0[self.1..self.1 + n].copy_from_slice(&s.as_bytes()[..n]);
        self.1 += n;
        Ok(())
    }
}

fn low(c: u16) -> u16 {
    if (65..91).contains(&c) { c + 32 } else { c }
}

/// Как назвать библиотеку: имя говорим только у файлов Windows, там же лежат и видеодрайверы.
/// Остальное встроили чужие программы, а их названий в отчёте быть не должно.
fn title<'a>(path: &'a [u16], windows: &[u16]) -> Option<&'a [u16]> {
    let ours = !windows.is_empty() && path.len() > windows.len() && path[windows.len()] == b'\\' as u16 && path.iter().zip(windows).all(|(a, b)| low(*a) == *b);
    ours.then(|| &path[path.iter().rposition(|c| *c == b'\\' as u16).map_or(0, |n| n + 1)..])
}

/// Следить за тяжёлыми сбоями процесса `who`.
pub fn arm(who: &'static str) {
    unsafe {
        let mut dir = [0u16; 260];
        let n = GetSystemWindowsDirectoryW(Some(&mut dir)) as usize;
        let _ = MINE.set((who, dir[..n.min(260)].iter().map(|c| low(*c)).collect()));
        let path: Vec<u16> = super::file(NAME).as_os_str().encode_wide().chain([0]).collect();
        let Ok(h) = CreateFileW(PCWSTR(path.as_ptr()), FILE_APPEND_DATA.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, None) else { return };
        FILE.store(h.0 as isize, Ordering::Relaxed);
        SetUnhandledExceptionFilter(Some(last));
    }
}

/// После тяжёлого сбоя открыть новый островок. Этим занят отдельный, здоровый поток: у упавшего может кончиться стек.
/// Прожили меньше `young`: новый упал бы так же, поэтому он только вернёт на место панель Windows (`--mend`).
pub fn rescue(young: Duration) {
    unsafe {
        let Ok(bell) = CreateEventW(None, true, false, None) else { return };
        let (bell, born, exe) = (bell.0 as isize, Instant::now(), std::env::current_exe());
        let ready = std::thread::Builder::new().name("rescue".into()).spawn(move || {
            WaitForSingleObject(HANDLE(bell as _), INFINITE);
            let Ok(exe) = exe else { return };
            if std::process::Command::new(exe).arg(if born.elapsed() > young { "--again" } else { "--mend" }).spawn().is_ok() {
                // новый ждёт, пока этот освободит место; без нас Windows ещё несколько секунд собирала бы сведения
                let _ = TerminateProcess(GetCurrentProcess(), 102);
            }
        });
        if ready.is_ok() {
            BELL.store(bell, Ordering::Release);
        }
        // порчу памяти Windows обрывает сама, мимо нас. Тогда и поднимает она же, если проработали больше минуты
        let _ = RegisterApplicationRestart(w!("--again"), RESTART_NO_HANG | RESTART_NO_PATCH | RESTART_NO_REBOOT);
    }
}

unsafe extern "system" fn last(why: *const EXCEPTION_POINTERS) -> i32 {
    static ONCE: AtomicBool = AtomicBool::new(false);
    let Some(e) = why.as_ref().and_then(|w| w.ExceptionRecord.as_ref()) else { return 0 };
    if ONCE.swap(true, Ordering::Relaxed) {
        return 0;
    }
    let (who, windows) = MINE.get().map_or(("?", &[][..]), |m| (m.0, &m.1[..]));
    let at = e.ExceptionAddress as usize;
    let mut line = Line([0; 200], 0);
    let _ = write!(line, "{who}, {:08X}, ", e.ExceptionCode.0);
    let mut m = HMODULE::default();
    if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(at as *const u16), &mut m).is_ok() {
        let mut path = [0u16; 260];
        let n = GetModuleFileNameW(Some(m), &mut path) as usize;
        if GetModuleHandleW(None).is_ok_and(|own| own == m) {
            let _ = line.write_str("сама программа");
        } else if let Some(name) = title(&path[..n.min(260)], windows) {
            for c in char::decode_utf16(name.iter().copied()) {
                let _ = line.write_char(c.unwrap_or('?'));
            }
        } else {
            let _ = line.write_str("чужая библиотека");
        }
        let _ = write!(line, "+{:X}", at - m.0 as usize);
    } else {
        let _ = line.write_str("вне библиотек");
    }
    let _ = line.write_str("\n");
    let _ = WriteFile(HANDLE(FILE.load(Ordering::Relaxed) as _), Some(&line.0[..line.1]), None, None);
    let bell = BELL.load(Ordering::Acquire);
    if bell != 0 && SetEvent(HANDLE(bell as _)).is_ok() {
        WaitForSingleObject(GetCurrentProcess(), 3000);
    }
    // не вышло: дальше Windows закрывает программу как обычно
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let name = |p: &str| title(&w(p), &w("c:\\windows")).map(String::from_utf16_lossy);
        assert_eq!(name("C:\\Windows\\System32\\DriverStore\\nv\\nvwgf2umx.dll").as_deref(), Some("nvwgf2umx.dll"));
        assert_eq!(name("C:\\Program Files\\Overlay\\hook.dll"), None);
        assert_eq!(name("C:\\WindowsApps\\hook.dll"), None);
        assert_eq!(title(&w("C:\\Windows\\a.dll"), &[]), None);
    }
}

/// Проверка: уронить программу по-настоящему.
#[cfg(debug_assertions)]
pub fn drop_dead() {
    unsafe { std::hint::black_box(8usize as *mut u8).write_volatile(1) };
}

/// Проверка: стек кончился.
#[cfg(debug_assertions)]
#[allow(unconditional_recursion)]
pub fn dig(n: u64) -> u64 {
    let hole = std::hint::black_box([n; 64]);
    dig(n + 1) + hole[5]
}
