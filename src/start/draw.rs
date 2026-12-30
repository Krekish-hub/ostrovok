//! Значки всего списка программ рисует короткий помощник, `ostrovok.exe --icons`. Каждый крупный значок Windows навсегда
//! складывает в память того, кто его попросил: по 150 КБ на программу, у списка из 175 программ набралось 23 МБ.
//! Помощник отдаёт готовые картинки и закрывается, а с ним уходит и эта память.
use super::{by_path, pixels, SIDE};
use crate::bar::Pic;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

/// Меньше этого значков рисуем сами: ради них процесс заводить незачем.
pub const MANY: usize = 12;

/// Картинка в трубу: сторона и точки. 0: значка нет.
fn give(to: &mut impl Write, pic: Option<&Pic>) -> Result<()> {
    let side = pic.map_or(0, |p| p.1);
    to.write_all(&side.to_le_bytes())?;
    if let Some(p) = pic {
        to.write_all(&p.0)?;
    }
    to.flush()
}

fn get(from: &mut impl Read) -> Result<Option<Pic>> {
    let mut side = [0; 4];
    from.read_exact(&mut side)?;
    let side = u32::from_le_bytes(side);
    if side == 0 {
        return Ok(None);
    }
    // маленький значок не растягиваем, он приходит как есть
    if side > SIDE {
        return Err(Error::from(ErrorKind::InvalidData)); // ответил кто-то другой
    }
    let mut px = vec![0; (side * side * 4) as usize];
    from.read_exact(&mut px)?;
    Ok(Some(Arc::new((px, side, side))))
}

/// Помощник: на каждую строку с адресом отвечает значком. Островок закрылся, строк больше нет, и он выходит сам.
pub fn serve() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut out = std::io::stdout().lock();
    for path in std::io::stdin().lock().lines().map_while(Result::ok) {
        let pic = by_path(&path).and_then(|i| pixels(&i, &[SIDE]).pop());
        if give(&mut out, pic.as_ref()).is_err() {
            return;
        }
    }
}

pub struct Painter {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Painter {
    /// `calm`: человек ещё ничего не открывал, и мешать ему нельзя.
    pub fn new(exe: &Path, calm: bool) -> Option<Painter> {
        const NO_WINDOW: u32 = 0x0800_0000;
        const BELOW: u32 = 0x4000;
        let mut child = Command::new(exe).arg("--icons").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW | if calm { BELOW } else { 0 }).spawn().ok()?;
        let (to, from) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
        Some(Painter { child, to, from })
    }

    /// «Пуск» открыли во время фонового чтения. Продолжаем с тем же помощником.
    pub fn hurry(&self) {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::{SetPriorityClass, NORMAL_PRIORITY_CLASS};
        let _ = unsafe { SetPriorityClass(HANDLE(self.child.as_raw_handle()), NORMAL_PRIORITY_CLASS) };
    }

    /// Ошибка: помощника больше нет.
    pub fn draw(&mut self, path: &str) -> Result<Option<Pic>> {
        if path.contains(['\n', '\r']) {
            return Ok(None);
        }
        self.to.write_all(format!("{path}\n").as_bytes())?;
        get(&mut self.from)
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talks() {
        let pic = |side: u32| -> Option<Pic> { Some(Arc::new(((0..side * side * 4).map(|n| n as u8).collect(), side, side))) };
        let all = [pic(SIDE), None, pic(48), pic(SIDE)];
        let mut line = Vec::new();
        for p in &all {
            give(&mut line, p.as_ref()).unwrap();
        }
        let mut from = &line[..];
        assert!(all.iter().all(|p| get(&mut from).unwrap() == *p));
        assert!(get(&mut from).is_err(), "помощник закрылся");
        assert!(get(&mut &line[..100]).is_err(), "закрылся на полуслове");
        assert!(get(&mut &[255u8; 64][..]).is_err(), "чужой ответ");
    }
}
