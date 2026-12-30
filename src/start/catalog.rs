//! Одноразовое чтение списка «Пуска». COM-объекты остаются в процессе, который их создал.
use serde_json::{json, Value};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::HRESULT;
use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, HANDLE};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Threading::WaitForSingleObject;

const LIMIT: usize = 16 * 1024 * 1024;
const COUNT: usize = 20_000;
const FIELD: usize = 32_768;

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub way: String,
}

pub fn direct() -> windows::core::Result<Vec<Entry>> {
    Ok(super::apps()?.into_iter().map(|a| Entry {
        way: a.way(),
        id: a.id,
        name: a.name,
    }).collect())
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

fn encode(apps: &[Entry]) -> io::Result<Vec<u8>> {
    if apps.len() > COUNT { return Err(invalid()); }
    let mut out = br#"{"version":1,"apps":["#.to_vec();
    for (n, a) in apps.iter().enumerate() {
        if [&a.id, &a.name, &a.way].iter().any(|s| s.chars().count() > FIELD) {
            return Err(invalid());
        }
        if n != 0 { out.push(b','); }
        serde_json::to_writer(&mut out, &json!({"id": a.id, "name": a.name, "way": a.way})).map_err(|_| invalid())?;
        if out.len() > LIMIT - 2 { return Err(invalid()); }
    }
    out.extend_from_slice(b"]}");
    Ok(out)
}

fn decode(raw: &[u8]) -> io::Result<Vec<Entry>> {
    if raw.len() > LIMIT { return Err(invalid()); }
    let v: Value = serde_json::from_slice(raw).map_err(|_| invalid())?;
    if v["version"].as_u64() != Some(1) { return Err(invalid()); }
    let apps = v["apps"].as_array().filter(|a| a.len() <= COUNT).ok_or_else(invalid)?;
    apps.iter().map(|a| {
        let field = |key: &str| a[key].as_str().filter(|s| s.chars().count() <= FIELD)
            .map(str::to_owned).ok_or_else(invalid);
        Ok(Entry { id: field("id")?, name: field("name")?, way: field("way")? })
    }).collect()
}

pub fn serve() {
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() { return; }
    let apps = direct();
    unsafe { CoUninitialize() };
    if let Ok(raw) = apps.map_err(|_| invalid()).and_then(|a| encode(&a)) {
        let mut out = io::stdout().lock();
        let _ = out.write_all(&raw).and_then(|_| out.flush());
    }
}

struct Helper(Child);

impl Drop for Helper {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = unsafe { WaitForSingleObject(HANDLE(self.0.as_raw_handle()), 1000) };
            let _ = self.0.try_wait();
        }
    }
}

pub fn load(exe: &Path, calm: bool) -> io::Result<Vec<Entry>> {
    load_with_wait(exe, calm, || true)
}

pub fn load_with_wait(exe: &Path, calm: bool, pulse: impl FnMut() -> bool) -> io::Result<Vec<Entry>> {
    const NO_WINDOW: u32 = 0x0800_0000;
    const BELOW: u32 = 0x4000;
    let deadline = Instant::now() + Duration::from_secs(10);
    let child = Helper(Command::new(exe).arg("--apps")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(NO_WINDOW | if calm { BELOW } else { 0 }).spawn()?);
    load_from(child, deadline, pulse, LIMIT)
}

fn load_from(mut child: Helper, deadline: Instant, mut pulse: impl FnMut() -> bool, limit: usize) -> io::Result<Vec<Entry>> {
    let mut pipe = child.0.stdout.take().ok_or_else(invalid)?;
    let handle = HANDLE(pipe.as_raw_handle());
    let mut raw = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        if !pulse() { return Err(ErrorKind::Interrupted.into()); }
        if Instant::now() >= deadline { return Err(ErrorKind::TimedOut.into()); }
        // После выхода ещё могут оставаться байты. Проверяем канал после try_wait.
        let status = child.0.try_wait()?;
        let mut ready = 0;
        if let Err(err) = unsafe { PeekNamedPipe(handle, None, 0, None, Some(&mut ready), None) } {
            if err.code() != HRESULT::from_win32(ERROR_BROKEN_PIPE.0) {
                return Err(ErrorKind::BrokenPipe.into());
            }
        }
        if ready != 0 {
            if ready as usize > limit - raw.len() { return Err(invalid()); }
            let n = buf.len().min(ready as usize);
            let got = pipe.read(&mut buf[..n])?;
            if got == 0 { return Err(invalid()); }
            raw.extend_from_slice(&buf[..got]);
        } else if let Some(status) = status {
            if !status.success() { return Err(invalid()); }
            return decode(&raw);
        } else {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_order_unicode_and_paths() {
        let path = r"C:\Тест\Ярлык.lnk";
        let apps = [
            Entry { id: path.into(), name: "Я ✨".into(), way: path.into() },
            Entry { id: "abc!1".into(), name: "A".into(), way: r"shell:AppsFolder\abc!1".into() },
        ];
        assert_eq!(decode(&encode(&apps).unwrap()).unwrap(), apps);
        assert_eq!(decode(&encode(&[]).unwrap()).unwrap(), []);
    }

    fn reject(raw: &[u8]) {
        assert_eq!(decode(raw).unwrap_err().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_bad_messages() {
        for text in [
            "?", r#"{"version":1,"apps":[]"#, r#"{"version":2,"apps":[]}"#,
            r#"{"version":"1","apps":[]}"#, r#"{"version":1,"apps":{}}"#,
            r#"{"version":1,"apps":[{"id":4,"name":"n","way":"w"}]}"#,
            r#"{"version":1,"apps":[{"id":"i","name":"n"}]}"#,
        ] { reject(text.as_bytes()); }
    }

    #[test]
    fn rejects_oversize_messages() {
        let mut raw = encode(&[]).unwrap();
        raw.resize(LIMIT + 1, b' ');
        reject(&raw);
        let a = json!({"id":"i","name":"n","way":"w"});
        reject(json!({"version":1,"apps":vec![a; COUNT + 1]}).to_string().as_bytes());
        reject(json!({"version":1,"apps":[{"id":"i","name":"n","way":"я".repeat(FIELD + 1)}]}).to_string().as_bytes());
    }

    const NORMAL: Duration = Duration::from_secs(10);
    const SLEEP: &str = "[Threading.Thread]::Sleep(10000)";

    fn response(script: &'static str, wait: Duration, limit: usize, pulse: impl FnMut() -> bool) -> io::Result<Vec<Entry>> {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let child = Helper(Command::new(exe)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
            .creation_flags(0x0800_0000).spawn().expect("test helper"));
        // Сохраняем дескриптор именно этого процесса до передачи его читателю.
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, child.0.id()) }.unwrap();
        let result = load_from(child, Instant::now() + wait, pulse, limit);
        let state = unsafe { WaitForSingleObject(process, 2000) };
        unsafe { CloseHandle(process) }.unwrap();
        assert_eq!(state, WAIT_OBJECT_0, "test helper still running");
        result
    }

    #[test]
    fn drains_large_pipe_before_exit() {
        let script = r#"$row='{"id":"a","name":"b","way":"c"}'; [Console]::Out.Write('{"version":1,"apps":[' + ((@($row) * 4096) -join ',') + ']}')"#;
        let apps = response(script, NORMAL, LIMIT, || true).unwrap();
        assert_eq!(apps.len(), 4096);
        assert!(apps.iter().all(|a| a.id == "a" && a.name == "b" && a.way == "c"));
    }

    #[test]
    fn rejects_nonzero_exit_even_with_valid_data() {
        let script = r#"[Console]::Out.Write('{"version":1,"apps":[]}'); exit 3"#;
        assert_eq!(response(script, NORMAL, LIMIT, || true).unwrap_err().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_truncated_pipe() {
        let script = r#"[Console]::Out.Write('{"version":1,"apps":[')"#;
        assert_eq!(response(script, NORMAL, LIMIT, || true).unwrap_err().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn stops_writer_over_limit() {
        let script = r#"[Console]::Out.Write('{"version":1,"apps":[]}' + (' ' * 65536)); [Console]::Out.Flush(); [Threading.Thread]::Sleep(10000)"#;
        assert_eq!(response(script, NORMAL, 128, || true).unwrap_err().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn stops_silent_helper_at_deadline() {
        let result = response(SLEEP, Duration::from_millis(500), LIMIT, || true);
        assert_eq!(result.unwrap_err().kind(), ErrorKind::TimedOut);
    }

    #[test]
    fn stops_helper_on_cancel() {
        let mut polls = 0;
        let result = response(SLEEP, NORMAL, LIMIT, || {
            polls += 1;
            polls < 3
        });
        assert_eq!(result.unwrap_err().kind(), ErrorKind::Interrupted);
        assert_eq!(polls, 3);
    }
}
