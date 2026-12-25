//! Поле ввода для окон без веб-страницы: каретка, выделение мышью и клавишами, буфер обмена, отмена.
use crate::paint::{r, Paint, C, R, S};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Field {
    /// Буквы так, как их считает Windows (UTF-16).
    pub text: Vec<u16>,
    at: usize,
    from: usize,
    past: Vec<(Vec<u16>, usize)>,
    shift: f32,
    blink: Instant,
}

impl Default for Field {
    fn default() -> Field {
        Field { text: Vec::new(), at: 0, from: 0, past: Vec::new(), shift: 0.0, blink: Instant::now() }
    }
}

/// Текст в буфер обмена.
pub fn copy(text: &[u16]) -> bool {
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = GlobalAlloc(GMEM_MOVEABLE, (text.len() + 1) * 2).is_ok_and(|mem| {
            let to = GlobalLock(mem) as *mut u16;
            std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
            *to.add(text.len()) = 0;
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))).is_ok()
        });
        let _ = CloseClipboard();
        ok
    }
}

const CF_UNICODETEXT: windows::Win32::System::Ole::CLIPBOARD_FORMAT = windows::Win32::System::Ole::CF_UNICODETEXT;

/// Первая строка из буфера обмена.
pub fn paste() -> Vec<u16> {
    let mut out = Vec::new();
    unsafe {
        if OpenClipboard(None).is_ok() {
            if let Ok(d) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
                let mem = HGLOBAL(d.0);
                let from = GlobalLock(mem) as *const u16;
                let most = GlobalSize(mem) / 2;
                // только первая строка: поле однострочное
                out = (0..most).map(|n| *from.add(n)).take_while(|c| *c != 0).skip_while(|c| *c == 13 || *c == 10).take_while(|c| *c != 13 && *c != 10).collect();
                let _ = GlobalUnlock(mem);
            }
            let _ = CloseClipboard();
        }
    }
    out
}

impl Field {
    pub fn string(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    pub fn set(&mut self, t: &str) {
        self.text = t.encode_utf16().collect();
        (self.at, self.from, self.shift) = (self.text.len(), self.text.len(), 0.0);
        self.past.clear();
        self.blink = Instant::now();
    }

    pub fn select(&mut self, a: usize, b: usize) {
        (self.from, self.at) = (a.min(self.text.len()), b.min(self.text.len()));
        self.blink = Instant::now();
    }

    pub fn all(&mut self) {
        self.select(0, self.text.len());
    }

    /// Каретка стоит в самом конце.
    pub fn ended(&self) -> bool {
        self.at == self.text.len()
    }

    fn range(&self) -> (usize, usize) {
        (self.at.min(self.from), self.at.max(self.from))
    }

    fn put(&mut self, new: &[u16]) {
        self.past.push((self.text.clone(), self.at));
        if self.past.len() > 60 {
            self.past.remove(0);
        }
        let (a, b) = self.range();
        self.text.splice(a..b, new.iter().copied());
        (self.at, self.from) = (a + new.len(), a + new.len());
    }

    /// Соседняя буква; пара UTF-16 считается одной.
    fn next(&self, at: usize, back: bool) -> usize {
        let low = |n: usize| self.text.get(n).is_some_and(|c| (0xDC00..0xE000).contains(c));
        if back {
            let n = at.saturating_sub(1);
            if low(n) { n.saturating_sub(1) } else { n }
        } else {
            let n = (at + 1).min(self.text.len());
            if low(n) { n + 1 } else { n }
        }
    }

    fn word(&self, mut at: usize, back: bool) -> usize {
        let gap = |c: u16| char::from_u32(c as u32).is_some_and(|c| !c.is_alphanumeric());
        if back {
            while at > 0 && gap(self.text[at - 1]) { at -= 1 }
            while at > 0 && !gap(self.text[at - 1]) { at -= 1 }
        } else {
            while at < self.text.len() && !gap(self.text[at]) { at += 1 }
            while at < self.text.len() && gap(self.text[at]) { at += 1 }
        }
        at
    }

    pub fn letter(&mut self, c: u16) -> bool {
        if c < 32 || c == 127 {
            return false;
        }
        self.blink = Instant::now();
        self.put(&[c]);
        true
    }

    /// true: текст изменился.
    pub fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        self.blink = Instant::now();
        let (a, b) = self.range();
        let was = self.text.clone();
        let to = match k {
            VK_LEFT if a != b && !shift => Some(a),
            VK_RIGHT if a != b && !shift => Some(b),
            VK_LEFT => Some(if ctrl { self.word(self.at, true) } else { self.next(self.at, true) }),
            VK_RIGHT => Some(if ctrl { self.word(self.at, false) } else { self.next(self.at, false) }),
            VK_HOME => Some(0),
            VK_END => Some(self.text.len()),
            _ => None,
        };
        if let Some(to) = to {
            self.at = to;
            if !shift {
                self.from = to;
            }
            return false;
        }
        match k {
            VK_BACK | VK_DELETE => {
                if a == b {
                    let back = k == VK_BACK;
                    self.from = if ctrl { self.word(self.at, back) } else { self.next(self.at, back) };
                }
                if self.at != self.from {
                    self.put(&[]);
                }
            }
            VK_A if ctrl => self.all(),
            VK_C | VK_X | VK_INSERT if ctrl && a != b => {
                if copy(&self.text[a..b]) && k == VK_X {
                    self.put(&[]);
                }
            }
            VK_V if ctrl => self.put(&paste()),
            VK_INSERT if shift => self.put(&paste()),
            VK_Z if ctrl => {
                if let Some((t, at)) = self.past.pop() {
                    (self.text, self.at, self.from) = (t, at, at);
                }
            }
            _ => {}
        }
        self.text != was
    }

    fn words(&self, p: &mut Paint, s: S) -> Option<IDWriteTextLayout> {
        p.words(&self.string(), s, 10_000.0, 20.0, 0)
    }

    fn place(&self, p: &mut Paint, s: S, at: usize) -> f32 {
        let Some(l) = self.words(p, s) else { return 0.0 };
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { l.HitTestTextPosition(at as u32, false, &mut x, &mut y, &mut m) };
        x
    }

    /// Нажатие или ведение мышью: `x` от левого края поля.
    pub fn press(&mut self, p: &mut Paint, s: S, x: f32, keep: bool) {
        let Some(l) = self.words(p, s) else { return };
        let (mut after, mut inside, mut m) = (windows::core::BOOL(0), windows::core::BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { l.HitTestPoint(x + self.shift, 5.0, &mut after, &mut inside, &mut m) };
        self.at = (m.textPosition as usize + if after.as_bool() { m.length as usize } else { 0 }).min(self.text.len());
        if !keep {
            self.from = self.at;
        }
        self.blink = Instant::now();
    }

    /// Двойной щелчок: слово под курсором.
    pub fn pick_word(&mut self) {
        let end = self.word(self.at, false);
        let gap = |c: &u16| char::from_u32(*c as u32).is_some_and(|c| !c.is_alphanumeric());
        let start = self.text[..self.at].iter().rposition(gap).map_or(0, |n| n + 1);
        let end = self.text[start..end].iter().rposition(|c| !gap(c)).map_or(end, |n| start + n + 1);
        self.select(start, end);
    }

    /// Когда каретка мигнёт в следующий раз, в секундах.
    pub fn draw(&mut self, p: &mut Paint, a: R, s: S, on: bool, ink: C) -> f32 {
        let caret = self.place(p, s, self.at);
        if on {
            self.shift = self.shift.min(caret).max(caret - a.w + 2.0).max(0.0);
        } else {
            self.shift = 0.0;
        }
        let (tall, x) = (s.size as f32 / 10.0 * 1.35, a.x - self.shift);
        let y = a.y + (a.h - tall) / 2.0;
        p.clip(r(a.x - 1.0, a.y, a.w + 2.0, a.h));
        let (from, to) = self.range();
        if on && from != to {
            let (l, e) = (self.place(p, s, from), self.place(p, s, to));
            p.fill(r(x + l, y, e - l, tall), 3.0, 0x6ea8ff66);
        }
        if let Some(l) = self.words(p, s) {
            p.layout(&l, x, a.y + a.h / 2.0 - 10.0, ink);
        }
        let t = self.blink.elapsed().as_secs_f32() % 1.06;
        if on && t < 0.53 {
            p.fill(r((x + caret).max(a.x), y, 1.5, tall), 0.7, 0x6ea8ffff);
        }
        p.unclip();
        if t < 0.53 { 0.53 - t } else { 1.06 - t }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing() {
        let mut f = Field::default();
        f.set("Отчёт за май.docx");
        f.key(VK_HOME, false, false);
        f.key(VK_RIGHT, true, false);
        assert_eq!(f.range(), (6, 6));
        f.key(VK_END, false, true);
        assert!(f.key(VK_BACK, false, false));
        assert_eq!(f.string(), "Отчёт ");
        assert!(f.key(VK_Z, true, false));
        assert_eq!(f.string(), "Отчёт за май.docx");
        f.set("a😀b");
        f.key(VK_LEFT, false, false);
        f.key(VK_BACK, false, false);
        assert_eq!(f.string(), "ab", "смайлик удаляется целиком");
        f.set("один два");
        f.select(5, 5);
        f.pick_word();
        assert_eq!(f.range(), (5, 8));
        assert!(!f.letter(27));
    }
}
