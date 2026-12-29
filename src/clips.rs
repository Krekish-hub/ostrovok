//! Буфер обмена: журнал скопированного. Отдельная часть, сначала выключена, и выключенная не делает ничего: ни потока,
//! ни окна, ни места в памяти. Включённая никого не опрашивает: Windows сама говорит, что в буфер что-то положили.
//! Журнал живёт в памяти и пропадает вместе с островком. На диск, зашифрованным, попадает только закреплённое.
//! Помеченное источником как тайное (так делают менеджеры паролей) не читаем вовсе. В журнал и отчёт не пишем ничего.
//! Тот же поток служит и «Скриншотам» (`shots.rs`): части независимы, и без журнала из буфера берём только снимки экрана.
//!
//! Проверки буфер человека не трогают: отладочная сборка и тесты слушают его только на своей оконной станции, см. `real`.
use crate::bar::Pic;
use crate::isle;
use crate::parts::{self, Kept};
use crate::{shots, sys};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering::*};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::{w, Owned, Result, GUID, PCWSTR, PSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_BITFIELDS};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::Security::{GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateMemStream, CFSTR_PREFERREDDROPEFFECT, DROPFILES, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ключ в файле настроек.
const KEY: &str = "clip";
/// Сколько записей помним и сколько можно закрепить.
const MANY: usize = 30;
pub const PINS: usize = 20;
/// Сколько памяти займут все записи вместе и сколько из неё закреплённые, байт.
const ALL: usize = 24 << 20;
const OWN: usize = 12 << 20;
/// Больше этого не берём вовсе: знаков в тексте, файлов, байт картинки как есть и сжатой.
const TEXT: usize = 1_000_000;
const FILES: usize = 2_000;
const RAW: usize = 80 << 20;
const PIC: usize = 12 << 20;
/// Сколько знаков записи видит островок.
const SHOWN: usize = 300;
/// Картинка для строки: место в точках островка, крупнее в два с половиной раза, чтобы хватило любому экрану.
pub const BOX: (f32, f32) = (48.0, 30.0);
/// Пауза перед чтением, мс: многие программы кладут в буфер в несколько приёмов.
const PAUSE: u32 = 60;

/// Кому нужен буфер: своему журналу и «Скриншотам».
pub const LOG: u8 = 1;
pub const SHOT: u8 = 2;

static KEPT: Kept = Kept::new(true);
static WANT: AtomicU8 = AtomicU8::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ASKS: Mutex<VecDeque<Value>> = Mutex::new(VecDeque::new());

/// Включить или выключить. Поток живёт, пока нужен хоть кому-то.
/// Журнал уже включён: островок открылся заново и ничего не знает, рассказываем ему всё.
pub fn turn(who: u8, on: bool) {
    let was = if on { WANT.fetch_or(who, SeqCst) } else { WANT.fetch_and(!who, SeqCst) };
    let left = if on { was | who } else { was & !who };
    let new = KEPT.flip(left != 0);
    if who == LOG && (on || was & LOG != 0) {
        asked(&json!({"do": if on { "show" } else { "forget" }}));
    }
    if left == 0 {
        return ring(WM_NULL);
    }
    if new {
        parts::keep(&KEPT, "clips", watch);
    }
}

/// Островок записал настройку: вдруг это наша.
pub fn heard(v: &Value) {
    if v["k"] == KEY {
        turn(LOG, v["v"] == true);
    }
}

/// Просьба островка: `put`, `paste`, `pin`, `drop`, `clear`, `code` (показать ссылку кодом). От «Скриншотов» приходит `text`: положить в буфер эти слова.
pub fn asked(v: &Value) {
    ASKS.lock().unwrap().push_back(v.clone());
    ring(WM_APP);
}

/// Поток спит в ожидании сообщений: любое его будит.
fn ring(m: u32) {
    let h = HWND(WINDOW.load(SeqCst) as _);
    if !h.0.is_null() {
        let _ = unsafe { PostMessageW(Some(h), m, WPARAM(0), LPARAM(0)) };
    }
}

fn unix() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Можно ли трогать буфер обмена.
#[cfg(not(any(debug_assertions, test)))]
fn real() -> bool {
    true
}

/// В отладочной сборке и в тестах только на своей оконной станции: у неё свой буфер. На `WinSta0` работает человек.
#[cfg(any(debug_assertions, test))]
fn real() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetProcessWindowStation() -> isize;
        fn GetUserObjectInformationW(it: isize, what: i32, to: *mut u16, size: u32, need: *mut u32) -> i32;
    }
    let (mut name, mut need) = ([0u16; 64], 0);
    let ok = unsafe { GetUserObjectInformationW(GetProcessWindowStation(), 2, name.as_mut_ptr(), 128, &mut need) } != 0;
    let name = String::from_utf16_lossy(&name);
    ok && !name.trim_end_matches('\0').is_empty() && !name.to_lowercase().starts_with("winsta0")
}

// ---------- записи ----------

#[derive(Clone, PartialEq)]
enum What {
    Text(String),
    /// Файл PNG и размер в точках.
    Pic(Vec<u8>, u32, u32),
    Files(Vec<String>),
}

struct Clip {
    id: u64,
    /// Когда скопировали, миллисекунды по часам Windows.
    at: f64,
    pin: bool,
    what: What,
}

impl What {
    fn weight(&self) -> usize {
        match self {
            What::Text(t) => t.len(),
            What::Pic(b, ..) => b.len(),
            What::Files(l) => l.iter().map(String::len).sum(),
        }
    }

    /// Вид, слова и пояснение для островка.
    fn show(&self) -> (&'static str, String, String) {
        match self {
            What::Text(t) => {
                let t = t.trim();
                if t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
                    return ("color", t.to_uppercase(), String::new());
                }
                match link(t) {
                    Some(l) => ("link", squeeze(l), String::new()),
                    None => ("text", squeeze(t), String::new()),
                }
            }
            What::Pic(_, w, h) => ("pic", t!("Картинка", "Picture").into(), format!("{w} × {h}")),
            What::Files(l) => {
                let first = Path::new(l.first().map_or("", |f| f.as_str()));
                let name = first.file_name().map_or(first.to_string_lossy(), |n| n.to_string_lossy());
                let more = l.len().saturating_sub(1);
                let note = if more > 0 { f!("и ещё {more} {}", "and {more} more {}", crate::lang::many(more, t!("файл", "file"), t!("файла", "files"), t!("файлов", "files"))) } else { first.parent().map_or(String::new(), |d| d.to_string_lossy().into()) };
                ("files", squeeze(&name), squeeze(&note))
            }
        }
    }

    /// Чтобы записать: буква вида и содержимое.
    fn pack(&self) -> Vec<u8> {
        match self {
            What::Text(t) => [b"t", t.as_bytes()].concat(),
            What::Pic(b, w, h) => [b"p".as_slice(), &w.to_le_bytes(), &h.to_le_bytes(), b].concat(),
            What::Files(l) => [b"f", l.join("\n").as_bytes()].concat(),
        }
    }

    fn unpack(b: &[u8]) -> Option<What> {
        let (kind, rest) = b.split_first()?;
        let text = || String::from_utf8(rest.to_vec()).ok().filter(|t| !t.is_empty());
        match kind {
            b't' => text().map(What::Text),
            b'f' => text().map(|t| What::Files(t.split('\n').map(String::from).collect())),
            b'p' if rest.len() > 8 => Some(What::Pic(rest[8..].to_vec(), number(rest, 0)?, number(rest, 4)?)),
            _ => None,
        }
    }
}

fn number(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Адрес сайта без «https://».
pub fn link(t: &str) -> Option<&str> {
    // байтами: в «http://пример.рф» восьмой приходится на середину буквы
    let starts = |s: &str| t.as_bytes().get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s.as_bytes()));
    let skip = ["https://", "http://"].into_iter().find(|s| starts(s)).map(str::len).or(starts("www.").then_some(0))?;
    let rest = t[skip..].trim_end_matches('/');
    (rest.contains('.') && !t.contains(char::is_whitespace)).then_some(rest)
}

/// Ссылка целиком, какой её откроет телефон.
pub fn whole(t: &str) -> Option<String> {
    let t = t.trim();
    link(t)?;
    Some(if t.as_bytes()[..4].eq_ignore_ascii_case(b"www.") { format!("https://{t}") } else { t.into() })
}

/// Начало текста в одну строку.
fn squeeze(t: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in t.split_whitespace().flat_map(|w| [" ", w]).skip(1).flat_map(str::chars).filter(|c| !c.is_control()) {
        if n == SHOWN {
            break;
        }
        out.push(c);
        n += 1;
    }
    out
}

/// Закреплённые сверху, за ними остальные, новые выше.
#[derive(Default)]
struct Store {
    list: Vec<Clip>,
    next: u64,
    /// Где лежит закреплённое. None в тестах.
    file: Option<PathBuf>,
    /// Файл прочитали. Пока он занят, писать поверх нельзя.
    read: bool,
    pending: bool,
}

impl Store {
    fn new(file: Option<PathBuf>) -> Store {
        let mut all = Store { file, ..Default::default() };
        all.recall();
        all
    }

    fn pins(&self) -> usize {
        self.list.iter().filter(|c| c.pin).count()
    }

    fn weight(&self, pins: bool) -> usize {
        self.list.iter().filter(|c| c.pin || !pins).map(|c| c.what.weight()).sum()
    }

    fn at(&self, id: u64) -> Option<usize> {
        self.list.iter().position(|c| c.id == id)
    }

    /// Скопировали: новое сверху. То же самое второй раз не заводим, а поднимаем, закреплённое остаётся на месте.
    fn add(&mut self, what: What, at: f64) -> u64 {
        let clip = match self.list.iter().position(|c| c.what == what) {
            Some(n) if self.list[n].pin => {
                self.list[n].at = at;
                return self.list[n].id;
            }
            Some(n) => Clip { at, ..self.list.remove(n) },
            None => {
                self.next += 1;
                Clip { id: self.next, at, pin: false, what }
            }
        };
        let (id, top) = (clip.id, self.pins());
        self.list.insert(top, clip);
        self.trim();
        id
    }

    /// Лишнее уходит снизу. Закреплённое не трогаем: ему места хватает всегда.
    fn trim(&mut self) {
        while self.list.last().is_some_and(|c| !c.pin) && (self.list.len() > self.pins() + MANY || self.weight(false) > ALL) {
            self.list.pop();
        }
    }

    /// Закреплённая встаёт первой, откреплённая возвращается к своему времени.
    fn pin(&mut self, id: u64, on: bool) {
        let Some(n) = self.at(id).filter(|n| self.list[*n].pin != on) else { return };
        if on && (self.pins() == PINS || self.weight(true) + self.list[n].what.weight() > OWN) {
            return;
        }
        let clip = Clip { pin: on, ..self.list.remove(n) };
        let top = self.pins();
        // самой старой из многих записей место тоже найдётся: иначе она пропала бы прямо из-под руки
        let to = if on { 0 } else { self.list.iter().position(|c| !c.pin && c.at <= clip.at).unwrap_or(self.list.len()).min(top + MANY - 1) };
        self.list.insert(to, clip);
        self.trim();
        self.save();
    }

    fn drop(&mut self, id: u64) {
        if let Some(n) = self.at(id) {
            if self.list.remove(n).pin {
                self.save();
            }
        }
    }

    /// Всё для островка. `new`: что скопировали только что.
    fn tell(&self, new: Option<u64>) {
        let list: Vec<Value> = self.list.iter().map(|c| {
            let (kind, text, note) = c.what.show();
            json!({"id": c.id, "kind": kind, "text": text, "note": note, "at": c.at, "pin": c.pin})
        }).collect();
        isle::tell(json!({"t": "clips", "list": list, "new": new}));
    }

    /// Картинки для строк. `one`: только этой.
    fn paint(&self, one: Option<u64>) {
        for c in self.list.iter().filter(|c| one.is_none_or(|id| c.id == id)) {
            if let What::Pic(b, ..) = &c.what {
                if let Ok(pic) = unsafe { thumb(b) } {
                    isle::pics(vec![(format!("clip:{}", c.id), pic)]);
                }
            }
        }
    }

    // ---------- закреплённое ----------

    fn save(&mut self) {
        self.pending = self.file.is_some();
        if !self.read {
            self.recall();
        }
        let Some(file) = self.file.as_ref().filter(|_| self.read) else { return };
        if self.pins() == 0 {
            for path in [file.with_extension("bak"), file.with_extension("bad"), file.clone()] {
                if let Err(e) = std::fs::remove_file(path) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        crate::log::note("не удалось удалить закреплённое");
                        return;
                    }
                }
            }
            self.pending = false;
            return;
        }
        let pins: Option<Vec<Value>> = self.list.iter().filter(|c| c.pin).map(|c| Some(json!([c.at.round(), text64(&unsafe { seal(&c.what.pack()) }?)?]))).collect();
        let Some(pins) = pins else {
            crate::log::note("не удалось защитить закреплённое");
            return;
        };
        let encrypted = json!({"pins": pins}).to_string();
        if sys::keep(file, &encrypted).is_err() {
            crate::log::note("не удалось записать закреплённое");
        } else if sys::keep(&file.with_extension("bak"), &encrypted).is_err() {
            crate::log::note("не удалось обновить защищённую копию закреплённого");
        } else {
            self.pending = false;
        }
    }

    /// Прочитать записанное. Файл занят: попробуем в следующий раз, а до тех пор не пишем.
    fn recall(&mut self) {
        let Some(list) = self.file.as_deref().and_then(open) else { return };
        self.read = true;
        for (at, what) in list {
            if self.pins() < PINS && self.list.iter().all(|c| c.what != what) {
                self.next += 1;
                let top = self.pins();
                self.list.insert(top, Clip { id: self.next, at, pin: true, what });
            }
        }
    }
}

/// None: файл есть, но сейчас не читается, и писать поверх него нельзя.
fn open(file: &Path) -> Option<Vec<(f64, What)>> {
    let text = match std::fs::read(file) {
        Ok(t) => t,
        Err(e) => return (e.kind() == std::io::ErrorKind::NotFound).then(Vec::new),
    };
    let mut all: Value = serde_json::from_slice(&text).unwrap_or_default();
    if !all["pins"].is_array() {
        std::fs::copy(file, file.with_extension("bad")).ok()?;
        let backup = file.with_extension("bak");
        if backup.try_exists().ok()? {
            all = serde_json::from_slice(&std::fs::read(backup).ok()?).ok()?;
            all["pins"].as_array()?;
        }
    }
    let one = |v: &Value| Some((v[0].as_f64()?, What::unpack(&unsafe { unseal(&bytes64(v[1].as_str()?)?) }?)?));
    let list: Vec<_> = all["pins"].as_array().into_iter().flatten().filter_map(one).collect();
    // что-то не прочиталось (свет погас посреди записи, файл с другого компьютера): прежний откладываем, а не затираем
    if all["pins"].as_array().map(Vec::len) != Some(list.len()) {
        std::fs::copy(file, file.with_extension("bad")).ok()?;
    }
    Some(list)
}

/// Зашифровать так, чтобы открыла только эта учётная запись Windows.
unsafe fn seal(b: &[u8]) -> Option<Vec<u8>> {
    let (from, mut to) = (blob(b), CRYPT_INTEGER_BLOB::default());
    CryptProtectData(&from, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
    Some(taken(to))
}

unsafe fn unseal(b: &[u8]) -> Option<Vec<u8>> {
    let (from, mut to) = (blob(b), CRYPT_INTEGER_BLOB::default());
    CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
    Some(taken(to))
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ }
}

unsafe fn taken(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let out = std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec();
    let _ = LocalFree(Some(HLOCAL(b.pbData as _)));
    out
}

fn text64(b: &[u8]) -> Option<String> {
    let (how, mut n) = (CRYPT_STRING(CRYPT_STRING_BASE64.0 | CRYPT_STRING_NOCRLF), 0);
    unsafe {
        CryptBinaryToStringA(b, how, None, &mut n).ok().ok()?;
        let mut out = vec![0u8; n as usize];
        CryptBinaryToStringA(b, how, Some(PSTR(out.as_mut_ptr())), &mut n).ok().ok()?;
        out.truncate(n as usize);
        String::from_utf8(out).ok()
    }
}

fn bytes64(t: &str) -> Option<Vec<u8>> {
    let mut n = 0;
    unsafe {
        CryptStringToBinaryA(t.as_bytes(), CRYPT_STRING_BASE64, None, &mut n, None, None).ok()?;
        let mut out = vec![0u8; n as usize];
        CryptStringToBinaryA(t.as_bytes(), CRYPT_STRING_BASE64, Some(out.as_mut_ptr()), &mut n, None, None).ok()?;
        out.truncate(n as usize);
        Some(out)
    }
}

// ---------- картинки ----------

/// Открыть картинку. Больше `most` байт в развёрнутом виде не разбираем: сжатая в несколько килобайт может развернуться в гигабайты.
pub unsafe fn picture(make: &IWICImagingFactory, file: &[u8], most: usize) -> Result<(IWICBitmapFrameDecode, u32, u32)> {
    let stream = make.CreateStream()?;
    stream.InitializeFromMemory(file)?;
    let frame = make.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 || w as usize * h as usize * 4 > most {
        return Err(E_FAIL.into());
    }
    Ok((frame, w, h))
}

pub unsafe fn factory() -> Result<IWICImagingFactory> {
    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
}

/// Картинка из буфера в том виде, в каком её храним. Сырая сжимается в десятки раз.
unsafe fn packed(raw: Vec<u8>, png: bool) -> Option<What> {
    let make = factory().ok()?;
    let (frame, w, h) = picture(&make, &raw, RAW).ok()?;
    let own = if png { raw } else { press(&make, &frame, w, h).ok()? };
    (own.len() <= PIC).then_some(What::Pic(own, w, h))
}

pub unsafe fn press(make: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, w: u32, h: u32) -> Result<Vec<u8>> {
    let mut kind: GUID = if frame.GetPixelFormat()? == GUID_WICPixelFormat32bppBGRA { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
    let same = WICConvertBitmapSource(&kind, frame)?;
    let out = SHCreateMemStream(None).ok_or(E_OUTOFMEMORY)?;
    let file = make.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
    file.Initialize(&out, WICBitmapEncoderNoCache)?;
    let (mut page, mut how) = (None, None);
    file.CreateNewFrame(&mut page, &mut how)?;
    let page = page.ok_or(E_FAIL)?;
    page.Initialize(how.as_ref())?;
    page.SetSize(w, h)?;
    page.SetPixelFormat(&mut kind)?;
    page.WriteSource(&same, std::ptr::null())?;
    page.Commit()?;
    file.Commit()?;
    let mut size = 0;
    out.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
    out.Seek(0, STREAM_SEEK_SET, None)?;
    let (mut own, mut got) = (vec![0u8; size as usize], 0);
    out.Read(own.as_mut_ptr() as _, size as u32, Some(&mut got)).ok()?;
    own.truncate(got as usize);
    Ok(own)
}

/// Маленькая картинка для строки: середина большой под размер места. Мелкую не растягиваем.
unsafe fn thumb(file: &[u8]) -> Result<Pic> {
    let make = factory()?;
    let (frame, w, h) = picture(&make, file, RAW)?;
    let (bw, bh) = (BOX.0 * 2.5, BOX.1 * 2.5);
    let k = (bw / w as f32).max(bh / h as f32).min(1.0);
    let part = |all: u32, most: f32| ((most / k).round() as u32).clamp(1, all);
    let (cw, ch) = (part(w, bw), part(h, bh));
    let cut = make.CreateBitmapClipper()?;
    cut.Initialize(&frame, &WICRect { X: ((w - cw) / 2) as i32, Y: ((h - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 })?;
    let to = |v: u32| ((v as f32 * k).round() as u32).max(1);
    let (tw, th) = (to(cw), to(ch));
    let small = make.CreateBitmapScaler()?;
    small.Initialize(&cut, tw, th, WICBitmapInterpolationModeFant)?;
    let same = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &small)?;
    let mut px = vec![0u8; (tw * th * 4) as usize];
    same.CopyPixels(std::ptr::null(), tw * 4, &mut px)?;
    Ok(std::sync::Arc::new((px, tw, th)))
}

/// Начало файла BMP перед тем, что лежит в буфере: место под него в `b` уже оставлено.
const HEAD: usize = 14;

fn bmp(mut b: Vec<u8>) -> Option<Vec<u8>> {
    let at = |n: usize| number(&b, HEAD + n);
    let (head, bits, how, used) = (at(0)?, at(14)? & 0xFFFF, at(16)?, at(32)?);
    if head < 40 {
        return None;
    }
    let masks = if head == 40 && how == BI_BITFIELDS.0 { 12 } else { 0 };
    let colors = if bits <= 8 && used == 0 { 1u32 << bits } else { used };
    let from = (HEAD as u32).checked_add(head)?.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    if from as usize >= b.len() {
        return None;
    }
    let size = b.len() as u32;
    b[..2].copy_from_slice(b"BM");
    b[2..6].copy_from_slice(&size.to_le_bytes());
    b[10..14].copy_from_slice(&from.to_le_bytes());
    Some(b)
}

/// Картинка для программ, которые PNG не понимают: строки снизу вверх, прозрачное на белом.
unsafe fn dib(file: &[u8]) -> Result<Vec<u8>> {
    let (frame, w, h) = picture(&factory()?, file, RAW)?;
    let same = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame)?;
    let row = w as usize * 4;
    let mut px = vec![0u8; row * h as usize];
    same.CopyPixels(std::ptr::null(), row as u32, &mut px)?;
    let head = BITMAPINFOHEADER { biSize: 40, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut out = Vec::with_capacity(40 + px.len());
    out.extend_from_slice(std::slice::from_raw_parts(&head as *const _ as *const u8, 40));
    for line in px.chunks_exact(row).rev() {
        out.extend(line.chunks_exact(4).flat_map(|p| {
            let a = p[3] as u32;
            let on = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            [on(p[0]), on(p[1]), on(p[2]), 255]
        }));
    }
    Ok(out)
}

// ---------- сам буфер ----------

enum Got {
    /// Буфер держит другая программа.
    Busy,
    /// Не наше дело: просили не запоминать, пусто или слишком большое.
    Skip,
    Text(String),
    Files(Vec<String>),
    /// Сырая картинка или готовый PNG: разбираем, когда буфер уже отпустили.
    Pic(Vec<u8>, bool),
}

/// Источник просил не запоминать. `marks`: стоят ли метки менеджеров паролей. `word`: разрешение для журналов,
/// 0 значит «нельзя»; само оно есть, а прочесть не вышло: тоже считаем, что нельзя.
fn barred(marks: [bool; 2], word: Option<Option<u32>>) -> bool {
    marks.contains(&true) || word.is_some_and(|w| w.is_none_or(|w| w == 0))
}

/// Чьё лежит в буфере: имя программы маленькими буквами. None: ничьё, пустое: программы уже нет.
unsafe fn owner() -> Option<String> {
    let h = GetClipboardOwner().ok().filter(|h| !h.is_invalid())?;
    let mut id = 0;
    GetWindowThreadProcessId(h, Some(&mut id));
    // по списку, а не у самого процесса: системные о себе не рассказывают
    let all = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
    let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = Process32FirstW(*all, &mut one).is_ok();
    while more && one.th32ProcessID != id {
        more = Process32NextW(*all, &mut one).is_ok();
    }
    let name = one.szExeFile.iter().take_while(|c| **c != 0).copied().collect::<Vec<_>>();
    Some(if more { String::from_utf16_lossy(&name).to_lowercase() } else { String::new() })
}

/// В буфер положили снимок экрана: картинку, и сделали это «Ножницы» или сама Windows. Буфер для этого не открываем.
unsafe fn snapped() -> bool {
    let has = [RegisterClipboardFormatW(w!("PNG")), CF_DIB.0 as u32].iter().any(|f| *f != 0 && IsClipboardFormatAvailable(*f).is_ok());
    // так OLE помечает всё, что через неё положили. По PrtScn этой метки нет, а у оставленного закрытой программой есть
    let left = IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("DataObject"))).is_ok();
    has && real() && shots::ours(owner().as_deref(), left) && shots::ready()
}

/// Заглянуть в буфер. Держим его, только пока копируем себе. `shot`: там снимок экрана.
unsafe fn look(h: HWND, shot: bool) -> Got {
    if !real() {
        return Got::Skip;
    }
    if OpenClipboard(Some(h)).is_err() {
        return Got::Busy;
    }
    let got = peek(shot).unwrap_or(Got::Skip);
    let _ = CloseClipboard();
    got
}

unsafe fn peek(shot: bool) -> Option<Got> {
    let has = |f: u32| f != 0 && IsClipboardFormatAvailable(f).is_ok();
    let named = |t: PCWSTR| RegisterClipboardFormatW(t);
    // раньше всего остального: самих данных запретившего не касаемся
    let word = named(w!("CanIncludeInClipboardHistory"));
    let word = has(word).then(|| bytes(word, 64, 0).and_then(|b| number(&b, 0)));
    if barred([has(named(w!("ExcludeClipboardContentFromMonitorProcessing"))), has(named(w!("Clipboard Viewer Ignore")))], word) {
        return None;
    }
    let png = named(w!("PNG"));
    // рядом со снимком «Ножницы» могут положить и файл, а нужна сама картинка
    if !shot && has(CF_HDROP.0 as u32) {
        let drop = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
        let many = DragQueryFileW(drop, u32::MAX, None);
        if many as usize > FILES {
            return None;
        }
        let list: Vec<String> = (0..many).map(|n| {
            let mut name = vec![0u16; DragQueryFileW(drop, n, None) as usize + 1];
            let long = DragQueryFileW(drop, n, Some(&mut name)) as usize;
            String::from_utf16_lossy(&name[..long])
        }).filter(|f| !f.is_empty()).collect();
        (!list.is_empty()).then_some(Got::Files(list))
    } else if !shot && has(CF_UNICODETEXT.0 as u32) {
        // Excel и Word кладут рядом и картинку: её даже не спрашиваем
        let b = bytes(CF_UNICODETEXT.0 as u32, TEXT * 2 + 64, 0)?;
        let t: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        (t.len() <= TEXT).then(|| String::from_utf16_lossy(&t)).filter(|t| !t.trim().is_empty()).map(Got::Text)
    } else if has(png) {
        bytes(png, PIC, 0).map(|b| Got::Pic(b, true))
    } else if has(CF_DIB.0 as u32) {
        bytes(CF_DIB.0 as u32, RAW + 4096, HEAD).map(|b| Got::Pic(b, false))
    } else {
        None
    }
}

/// Данные из открытого буфера, не больше `most` байт. `gap`: сколько пустого оставить впереди.
unsafe fn bytes(format: u32, most: usize, gap: usize) -> Option<Vec<u8>> {
    let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
    let size = GlobalSize(mem);
    if size == 0 || size > most {
        return None;
    }
    let from = GlobalLock(mem) as *const u8;
    if from.is_null() {
        return None;
    }
    let mut out = vec![0u8; gap + size];
    std::ptr::copy_nonoverlapping(from, out.as_mut_ptr().add(gap), size);
    let _ = GlobalUnlock(mem);
    Some(out)
}

/// Разобрать взятое. Буфер уже отпущен.
fn sort(got: Got) -> Option<What> {
    match got {
        Got::Text(t) => Some(What::Text(t)),
        Got::Files(l) => Some(What::Files(l)),
        Got::Pic(b, png) => unsafe { packed(if png { b } else { bmp(b)? }, png) },
        Got::Busy | Got::Skip => None,
    }
}

/// Во что превращается запись в буфере: что понимают программы, от лучшего к простому.
unsafe fn formats(what: &What) -> Vec<(u32, Vec<u8>)> {
    let wide = |t: &str| t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    match what {
        What::Text(t) => vec![(CF_UNICODETEXT.0 as u32, wide(t))],
        What::Pic(b, ..) => [(RegisterClipboardFormatW(w!("PNG")), Some(b.clone())), (CF_DIB.0 as u32, dib(b).ok())].into_iter().filter_map(|(f, b)| Some((f, b?))).collect(),
        What::Files(l) => {
            let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
            let mut b = std::slice::from_raw_parts(&head as *const _ as *const u8, size_of::<DROPFILES>()).to_vec();
            l.iter().for_each(|f| b.extend(wide(f)));
            b.extend([0, 0]);
            vec![(CF_HDROP.0 as u32, b), (RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT), DROPEFFECT_COPY.0.to_le_bytes().to_vec())]
        }
    }
}

/// Положить запись в буфер. Память готовим заранее: сам буфер открыт мгновение.
unsafe fn put(h: HWND, what: &What) -> bool {
    if !real() {
        return true;
    }
    let mut mem: Vec<(u32, Owned<HGLOBAL>)> = Vec::new();
    for (f, b) in formats(what) {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, b.len()) else { continue };
        let to = GlobalLock(m) as *mut u8;
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(b.as_ptr(), to, b.len());
            let _ = GlobalUnlock(m);
        }
        mem.push((f, Owned::new(m)));
    }
    // буфер бывает занят другой программой: просим ещё, но недолго
    if !(0..12).any(|n| OpenClipboard(Some(h)).is_ok() || { std::thread::sleep(Duration::from_millis(20 + n * 5)); false }) {
        return false;
    }
    let _ = EmptyClipboard();
    let mut done = false;
    for (f, m) in mem {
        // принятая память дальше принадлежит Windows
        if SetClipboardData(f, Some(HANDLE(m.0))).is_ok() {
            std::mem::forget(m);
            done = true;
        }
    }
    let _ = CloseClipboard();
    done
}

/// Ctrl + V.
fn keys() -> [INPUT; 4] {
    [(VK_CONTROL, false), (VK_V, false), (VK_V, true), (VK_CONTROL, true)].map(|(k, up)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    })
}

/// Нажать Ctrl + V за человека: окну, которое и так впереди. Островок клавиатуру не забирает. Нажал ли.
unsafe fn paste() -> bool {
    // в проверках клавиш не нажимаем никогда, даже на своей станции
    if cfg!(any(debug_assertions, test)) || crate::HIDDEN.load(Relaxed) || sys::fullscreen() {
        return false;
    }
    // держит Shift или ещё не отпустил мышь: вышло бы другое сочетание
    let held = || [VK_LBUTTON, VK_RBUTTON, VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
    let since = std::time::Instant::now();
    while held() {
        if since.elapsed() > Duration::from_millis(800) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    // другим журналам буфера тоже надо в него заглянуть
    std::thread::sleep(Duration::from_millis(40));
    let front = GetForegroundWindow();
    !front.is_invalid() && crate::log::class(front) != "OstrovokIsle" && !above(front) && SendInput(&keys(), size_of::<INPUT>() as i32) > 0
}

/// Окно программы с правами администратора: наших клавиш Windows ей не передаст и об этом не скажет.
unsafe fn above(h: HWND) -> bool {
    let mut id = 0;
    GetWindowThreadProcessId(h, Some(&mut id));
    rank(id).is_none_or(|r| r > rank(std::process::id()).unwrap_or(0))
}

/// Уровень прав процесса. None: узнать не дали, а не дают как раз у тех, кто выше нас.
unsafe fn rank(id: u32) -> Option<u32> {
    let it = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
    let mut token = HANDLE::default();
    OpenProcessToken(*it, TOKEN_QUERY, &mut token).ok()?;
    let token = Owned::new(token);
    // запись Windows со своим номером внутри: 64 байт хватает с запасом, а u64 даёт нужное выравнивание
    let (mut buf, mut n) = ([0u64; 8], 0);
    GetTokenInformation(*token, TokenIntegrityLevel, Some(buf.as_mut_ptr() as _), size_of_val(&buf) as u32, &mut n).ok()?;
    let sid = (*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid;
    let last = (*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
    Some(*GetSidSubAuthority(sid, last as u32))
}

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Сама служба: спит, пока не придёт сообщение.
fn watch() {
    serve(Some(sys::data_dir().join("clips.json")), &|_| {});
}

/// `seen`: проверкам видно, что стало после каждого сообщения.
fn serve(file: Option<PathBuf>, seen: &dyn Fn(Option<&Store>)) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("OstrovokClips"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
        // журнал: его нет, пока он выключен
        let mut all: Option<Store> = None;
        if real() {
            let _ = AddClipboardFormatListener(h);
        }
        WINDOW.store(h.0 as isize, SeqCst);
        // просьба могла прийти раньше окна
        ring(WM_APP);
        let (mut m, mut tries, mut own) = (MSG::default(), 0, 0);
        // выключить могли, пока окно создавалось
        while WANT.load(SeqCst) != 0 && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            match m.message {
                WM_CLIPBOARDUPDATE => {
                    tries = 8;
                    SetTimer(Some(h), 1, PAUSE, None);
                }
                WM_TIMER if m.wParam.0 == 2 => {
                    let _ = KillTimer(Some(h), 2);
                    if let Some(s) = all.as_mut().filter(|s| s.pending) {
                        s.save();
                    }
                }
                WM_TIMER => {
                    let _ = KillTimer(Some(h), 1);
                    // это мы сами и положили
                    if GetClipboardSequenceNumber() == own {
                        continue;
                    }
                    let who = WANT.load(SeqCst);
                    let shot = who & SHOT != 0 && snapped();
                    // журнала нет, и лежит не снимок: в буфер даже не заглядываем
                    if who & LOG == 0 && !shot {
                        continue;
                    }
                    match look(h, shot) {
                        Got::Busy if tries > 0 => {
                            tries -= 1;
                            SetTimer(Some(h), 1, PAUSE, None);
                        }
                        got => {
                            // сначала карточка: журнал картинку ещё долго сжимает
                            if let Got::Pic(b, png) = &got {
                                if shot {
                                    if let Some(b) = if *png { Some(b.clone()) } else { bmp(b.clone()) } {
                                        shots::pasted(b);
                                    }
                                }
                            }
                            if let Some(all) = all.as_mut().filter(|_| who & LOG != 0) {
                                if let Some(what) = sort(got) {
                                    let id = all.add(what, unix());
                                    all.paint(Some(id));
                                    all.tell(Some(id));
                                }
                            }
                        }
                    }
                }
                WM_APP => loop {
                    let Some(v) = ASKS.lock().unwrap().pop_front() else { break };
                    let id = v["id"].as_u64().unwrap_or(0);
                    let what = v["do"].as_str().unwrap_or("");
                    match what {
                        "show" => {
                            if WANT.load(SeqCst) & LOG != 0 {
                                let all = all.get_or_insert_with(|| Store::new(file.clone()));
                                all.paint(None);
                                all.tell(None);
                            }
                            continue;
                        }
                        "forget" => {
                            all = None;
                            continue;
                        }
                        // слова со снимка. Человек их скопировал, значит, им место и в журнале
                        "text" => {
                            let text = What::Text(v["text"].as_str().unwrap_or("").into());
                            let ok = put(h, &text);
                            own = GetClipboardSequenceNumber();
                            if let Some(all) = all.as_mut().filter(|_| ok) {
                                let new = all.add(text, unix());
                                all.tell(Some(new));
                            }
                            shots::copied(id, ok);
                            continue;
                        }
                        _ => {}
                    }
                    let Some(all) = &mut all else { continue };
                    match what {
                        "put" | "paste" => {
                            let Some(n) = all.at(id) else { continue };
                            if !put(h, &all.list[n].what) {
                                isle::tell(json!({"t": "clips", "busy": id}));
                                continue;
                            }
                            own = GetClipboardSequenceNumber();
                            // вставить некуда или нельзя: запись хотя бы в буфере, и строка так и скажет
                            if what == "paste" && !paste() {
                                isle::tell(json!({"t": "clips", "kept": id}));
                            }
                        }
                        // островок знает только начало записи, а в код нужна вся
                        "code" => {
                            if let Some(What::Text(t)) = all.at(id).map(|n| &all.list[n].what) {
                                isle::tell(json!({"t": "code", "text": whole(t).unwrap_or(t.trim().into())}));
                            }
                        }
                        "pin" => {
                            all.pin(id, v["on"] == true);
                            all.tell(None);
                        }
                        "drop" => {
                            all.drop(id);
                            all.tell(None);
                        }
                        "clear" => {
                            all.list.retain(|c| c.pin);
                            all.tell(None);
                        }
                        _ => {}
                    }
                },
                _ => {}
            }
            if all.as_ref().is_some_and(|s| s.pending) && (m.message == WM_APP || m.message == WM_TIMER && m.wParam.0 == 2) {
                SetTimer(Some(h), 2, 5000, None);
            }
            seen(all.as_ref());
            DispatchMessageW(&m);
        }
        if let Some(s) = all.as_mut().filter(|s| s.pending) { s.save(); }
        WINDOW.store(0, SeqCst);
        // пока уходили, могли позвать снова: тогда просьбы уже новые
        if WANT.load(SeqCst) == 0 {
            ASKS.lock().unwrap().clear();
        }
        let _ = RemoveClipboardFormatListener(h);
        let _ = DestroyWindow(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks() {
        unsafe {
            let own = rank(std::process::id());
            assert!(own.is_some_and(|r| r >= 0x1000), "{own:?}");
            // сама Windows: либо не пустит, либо окажется выше
            assert!(rank(4).is_none_or(|r| r > own.unwrap()));
        }
    }

    fn text(t: &str) -> What {
        What::Text(t.into())
    }
    fn names(s: &Store) -> Vec<String> {
        s.list.iter().map(|c| c.what.show().1).collect()
    }

    /// Пароли: что помечено, того не берём, и непонятную метку толкуем против себя.
    #[test]
    fn secrets() {
        assert!(!barred([false, false], None), "обычное копирование");
        assert!(!barred([false, false], Some(Some(1))), "разрешили явно");
        assert!(barred([true, false], None) && barred([false, true], None), "метки менеджеров паролей");
        assert!(barred([true, false], Some(Some(1))), "одного запрета хватает");
        assert!(barred([false, false], Some(Some(0))) && barred([false, false], Some(None)));
    }

    /// Проверкам буфер человека недоступен: мы на его станции, значит, и читать, и писать нечего.
    #[test]
    fn apart() {
        assert!(!real());
        unsafe {
            assert!(matches!(look(HWND::default(), false), Got::Skip) && !snapped());
            assert!(put(HWND::default(), &text("проба")), "сделали вид, что положили");
        }
    }

    #[test]
    fn journal() {
        let mut s = Store::default();
        let a = s.add(text("а"), 1.0);
        s.add(text("б"), 2.0);
        assert_eq!((s.add(text("а"), 3.0), names(&s)), (a, vec!["а".into(), "б".into()]), "то же самое поднимается, а не повторяется");
        for n in 0..40 {
            s.add(text(&format!("{n}")), 10.0 + n as f64);
        }
        assert_eq!((s.list.len(), names(&s)[0].as_str(), names(&s)[MANY - 1].as_str()), (MANY, "39", "10"));
        // закреплённая наверху и лишней не бывает
        let id = s.list[MANY - 1].id;
        s.pin(id, true);
        assert_eq!((names(&s)[0].as_str(), names(&s)[1].as_str(), s.pins()), ("10", "39", 1));
        for n in 0..40 {
            s.add(text(&format!("ещё {n}")), 100.0 + n as f64);
        }
        assert_eq!((s.list.len(), s.list[0].id), (MANY + 1, id));
        assert_eq!(s.add(text("10"), 500.0), id);
        assert_eq!((s.list[0].id, s.list[0].at, s.list.len()), (id, 500.0, MANY + 1), "закреплённая остаётся на месте");
        // открепили самую старую: из-под руки не пропадает
        s.list[0].at = 0.0;
        s.pin(id, false);
        assert_eq!((s.at(id), s.list.len(), s.pins()), (Some(MANY - 1), MANY, 0));
        s.drop(id);
        assert_eq!(s.at(id), None);
        s.pin(777, true);
        s.drop(777);
        // закрепить можно двадцать
        let ids: Vec<u64> = s.list.iter().map(|c| c.id).collect();
        ids.iter().for_each(|id| s.pin(*id, true));
        assert_eq!((s.pins(), s.list.len()), (PINS, MANY - 1));
    }

    #[test]
    fn memory() {
        let pic = |n: u8, mb: usize| What::Pic(vec![n; mb << 20], 10, 10);
        let mut s = Store::default();
        for n in 0..5 {
            s.add(pic(n, 7), n as f64);
        }
        assert_eq!((s.list.len(), s.weight(false)), (3, 21 << 20), "старые картинки уступили место");
        let first = s.list[0].id;
        s.pin(first, true);
        let second = s.list[1].id;
        s.pin(second, true);
        assert_eq!((s.pins(), s.weight(true)), (1, 7 << 20), "закреплённому отведена половина");
        s.add(pic(9, 12), 9.0);
        assert_eq!((s.list[0].id, s.list.len()), (first, 2));
        assert!(s.weight(false) <= ALL);
    }

    #[test]
    fn looks() {
        let show = |t: &str| {
            let (kind, text, _) = What::Text(t.into()).show();
            (kind, text)
        };
        assert_eq!(show("  один\r\n\tдва   три "), ("text", "один два три".into()));
        assert_eq!(show(&"я".repeat(5000)).1.chars().count(), SHOWN);
        assert_eq!(show(" #1a2b3C\n"), ("color", "#1A2B3C".into()));
        assert_eq!([show("#12345").0, show("#12345я").0, show("#1234567").0], ["text"; 3]);
        assert_eq!(show("https://example.com/a/?b=1"), ("link", "example.com/a/?b=1".into()));
        assert_eq!(show("HTTP://Example.com/"), ("link", "Example.com".into()));
        assert_eq!(show("www.example.com").0, "link");
        assert_eq!(show("http://пример.рф/путь"), ("link", "пример.рф/путь".into()));
        assert_eq!([show("https://example.com и ещё").0, show("https://").0, show("www").0, show("почта").0, show("ыыыы.ы").0], ["text"; 5]);
        let files = |l: &[&str]| {
            let (kind, text, note) = What::Files(l.iter().map(|f| f.to_string()).collect()).show();
            (kind, text, note)
        };
        assert_eq!(files(&["D:\\Фото\\лето.jpg"]), ("files", "лето.jpg".into(), "D:\\Фото".into()));
        assert_eq!(files(&["D:\\а", "D:\\б", "D:\\в"]).2, "и ещё 2 файла");
        assert_eq!(files(&["D:\\"]).1, "D:\\");
        assert_eq!(What::Pic(vec![], 1920, 1080).show().2, "1920 × 1080");
    }

    /// Туда и обратно: в файле ни слова открытым текстом, а прочитанное то же самое.
    #[test]
    fn sealed() {
        let dir = std::env::temp_dir().join(format!("ostrovok-clips-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clips.json");
        let mut s = Store::new(Some(file.clone()));
        assert!(s.read && s.list.is_empty() && !file.exists());
        let all = [text("Секретное слово\r\nвторая строка"), What::Files(vec!["D:\\Папка\\файл.txt".into(), "D:\\б".into()]), What::Pic(vec![0, 255, 10, 13, 26], 3, 2)];
        for (n, w) in all.iter().enumerate() {
            let id = s.add(w.clone(), n as f64);
            assert_eq!(file.exists(), n > 0, "на диск попадает только закреплённое");
            s.pin(id, true);
        }
        s.add(text("просто скопировано"), 9.0);
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(!raw.contains("Секрет") && !raw.contains("Папка") && !raw.contains("просто"));
        let back = Store::new(Some(file.clone()));
        assert!(back.list.iter().all(|c| c.pin) && back.list.iter().map(|c| &c.what).eq([&all[2], &all[1], &all[0]]));
        // запись с другого компьютера не открылась: остальные на месте, прежний файл отложен
        let mut v: Value = serde_json::from_str(&raw).unwrap();
        v["pins"][0][1] = json!("AAAA");
        std::fs::write(&file, v.to_string()).unwrap();
        assert_eq!((Store::new(Some(file.clone())).list.len(), file.with_extension("bad").exists()), (2, true));
        std::fs::write(&file, "{\"pins").unwrap();
        assert_eq!(Store::new(Some(file.clone())).pins(), 3);
        assert_eq!(std::fs::read_to_string(file.with_extension("bak")).unwrap(), raw);
        assert_eq!(std::fs::read_to_string(file.with_extension("bad")).unwrap(), "{\"pins");
        // открепили последнюю: и файла нет
        std::fs::write(&file, &raw).unwrap();
        let mut s = Store::new(Some(file.clone()));
        let ids: Vec<u64> = s.list.iter().map(|c| c.id).collect();
        s.drop(ids[0]);
        s.pin(ids[1], false);
        assert_eq!(Store::new(Some(file.clone())).list.len(), 1);
        s.drop(ids[2]);
        assert!(!file.exists() && !file.with_extension("bak").exists() && !file.with_extension("bad").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Файл держит антивирус: не затираем, а когда отпустит, дописываем к прежнему.
    #[test]
    fn busy_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("ostrovok-clips-busy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clips.json");
        let mut s = Store::new(Some(file.clone()));
        let id = s.add(text("прежнее"), 1.0);
        s.pin(id, true);
        let was = std::fs::read(&file).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let mut s = Store::new(Some(file.clone()));
        assert!(!s.read && s.list.is_empty());
        let id = s.add(text("новое"), 2.0);
        s.pin(id, true);
        assert!(s.pending);
        drop(held);
        assert!(std::fs::read(&file).unwrap() == was, "занятый файл не тронули");
        s.save();
        assert!(!s.pending && Store::new(Some(file.clone())).pins() == 2);
        let id = s.add(text("ещё"), 3.0);
        s.pin(id, true);
        let mut all = names(&Store::new(Some(file.clone())));
        all.sort();
        assert_eq!(all, ["ещё", "новое", "прежнее"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Сырая картинка в 24 и 32 бита: сжали, разжали, точки те же. Прозрачное ложится на белое.
    #[test]
    fn pictures() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let raw = |bits: u16, body: &[u8]| {
            let mut b = vec![0u8; HEAD];
            b.extend(40u32.to_le_bytes());
            b.extend(2i32.to_le_bytes());
            b.extend(2i32.to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend(bits.to_le_bytes());
            b.extend([0u8; 24]);
            b.extend(body);
            b
        };
        let wide = raw(32, &[1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0]);
        let Some(What::Pic(png, 2, 2)) = sort(Got::Pic(wide, false)) else { panic!("не разобрали") };
        assert!(png.starts_with(b"\x89PNG"));
        let back = unsafe { dib(&png) }.unwrap();
        assert_eq!(back[40..], [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255], "нулевая прозрачность старых программ не прячет картинку");
        let slim = raw(24, &[1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0]);
        let Some(What::Pic(same, 2, 2)) = sort(Got::Pic(slim, false)) else { panic!("не разобрали") };
        assert!(same == png, "та же картинка узнаётся");
        assert!(matches!(sort(Got::Pic(png.clone(), true)), Some(What::Pic(_, 2, 2))));
        // чушь вместо картинки не роняет
        for bad in [vec![], vec![0; 20], raw(32, &[]), raw(8, &[1, 2, 3]), vec![255; 300]] {
            assert!(sort(Got::Pic(bad.clone(), false)).is_none() && sort(Got::Pic(bad, true)).is_none());
        }
        let small = unsafe { thumb(&png) }.unwrap();
        assert_eq!((small.1, small.2, small.0.len()), (2, 2, 16), "мелкую не растягиваем");
    }

    #[test]
    fn small() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut b = vec![0u8; HEAD];
        let (w, h) = (400u32, 300u32);
        b.extend(40u32.to_le_bytes());
        b.extend(w.to_le_bytes());
        b.extend(h.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(32u16.to_le_bytes());
        b.extend([0u8; 24]);
        b.extend((0..w * h).flat_map(|n| [n as u8, 90, 200, 255]));
        let Some(What::Pic(png, 400, 300)) = sort(Got::Pic(b, false)) else { panic!("не разобрали") };
        let t = unsafe { thumb(&png) }.unwrap();
        assert_eq!((t.1, t.2), ((BOX.0 * 2.5) as u32, (BOX.1 * 2.5) as u32));
    }

    #[test]
    fn pressing() {
        let all = keys().map(|k| unsafe { (k.Anonymous.ki.wVk, k.Anonymous.ki.dwFlags == KEYEVENTF_KEYUP) });
        assert_eq!(all, [(VK_CONTROL, false), (VK_V, false), (VK_V, true), (VK_CONTROL, true)]);
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: *const u8) -> isize;
        fn SetProcessWindowStation(station: isize) -> i32;
        fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize;
        fn SetThreadDesktop(desktop: isize) -> i32;
    }

    /// Настоящий буфер, но своей оконной станции: буфер человека тест не видит. Запускать одним: `-- --ignored clips`.
    #[test]
    #[ignore]
    fn station() {
        use std::sync::mpsc::channel;
        let none = std::ptr::null();
        let desktop = unsafe {
            let station = CreateWindowStationW(none, 0, 0x37F, none as _);
            assert!(station != 0 && SetProcessWindowStation(station) != 0);
            let desktop = CreateDesktopW(w!("clips").0, none, none as _, 0, 0x1FF, none as _);
            assert!(desktop != 0 && SetThreadDesktop(desktop) != 0);
            desktop
        };
        assert!(real(), "станция чужая: дальше нельзя");
        let (tx, rx) = channel();
        WANT.store(LOG, SeqCst);
        asked(&json!({"do": "show"}));
        let service = std::thread::spawn(move || {
            assert!(unsafe { SetThreadDesktop(desktop) } != 0);
            serve(None, &|s| drop(tx.send(s.map_or(Vec::new(), |s| s.list.iter().map(|c| (c.id, c.pin, c.what.clone())).collect::<Vec<_>>()))));
        });
        // последнее, что стало со списком: ждём, пока подойдёт, или говорим, каким он остался
        let last = std::cell::RefCell::new(Vec::new());
        let wait = |ms: u64, ok: &dyn Fn(&[(u64, bool, What)]) -> bool| {
            let till = std::time::Instant::now() + Duration::from_millis(ms);
            loop {
                if ok(&last.borrow()) {
                    return true;
                }
                match rx.recv_timeout(till.saturating_duration_since(std::time::Instant::now())) {
                    Ok(l) => *last.borrow_mut() = l,
                    Err(_) => return false,
                }
            }
        };
        while WINDOW.load(SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        // чужая программа кладёт в буфер всё сразу
        let give = |all: &[(u32, Vec<u8>)]| unsafe {
            while OpenClipboard(None).is_err() {
                std::thread::sleep(Duration::from_millis(5));
            }
            EmptyClipboard().unwrap();
            for (f, b) in all {
                let m = GlobalAlloc(GMEM_MOVEABLE, b.len()).unwrap();
                std::ptr::copy_nonoverlapping(b.as_ptr(), GlobalLock(m) as *mut u8, b.len());
                let _ = GlobalUnlock(m);
                SetClipboardData(*f, Some(HANDLE(m.0))).unwrap();
            }
            CloseClipboard().unwrap();
        };
        let form = |w: &What| unsafe { formats(w) };
        let mark = |t: PCWSTR| unsafe { RegisterClipboardFormatW(t) };
        give(&form(&text("первое")));
        assert!(wait(3000, &|l| l.len() == 1 && l[0].2 == text("первое")), "текст");
        // пароли: три метки, и ни одна запись не появилась
        for (f, b) in [(w!("ExcludeClipboardContentFromMonitorProcessing"), vec![1]), (w!("Clipboard Viewer Ignore"), vec![1]), (w!("CanIncludeInClipboardHistory"), vec![0; 4])] {
            give(&[form(&text("пароль")), vec![(mark(f), b)]].concat());
            assert!(!wait(400, &|l| l.len() > 1), "помеченное взяли");
        }
        // разрешение явное, рядом картинка: берём только текст
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let head = [40u32.to_le_bytes(), 1u32.to_le_bytes(), 1u32.to_le_bytes(), [1, 0, 32, 0]].concat();
        let raw = [head, vec![0; 24], vec![10, 20, 30, 0]].concat();
        give(&[form(&text("ячейка")), vec![(mark(w!("CanIncludeInClipboardHistory")), vec![1, 0, 0, 0]), (CF_DIB.0 as u32, raw.clone())]].concat());
        assert!(wait(3000, &|l| l.len() == 2 && l[0].2 == text("ячейка")), "Excel");
        give(&[(CF_DIB.0 as u32, raw)]);
        assert!(wait(3000, &|l| l.len() == 3 && matches!(&l[0].2, What::Pic(b, 1, 1) if b.starts_with(b"\x89PNG"))), "картинка");
        let files = What::Files(vec!["D:\\Папка\\файл один.txt".into(), "D:\\б".into()]);
        give(&form(&files));
        assert!(wait(3000, &|l| l.len() == 4 && l[0].2 == files), "файлы");
        // то же самое второй раз поднимается
        give(&form(&text("первое")));
        assert!(wait(3000, &|l| l.len() == 4 && l[0].2 == text("первое")), "повтор");
        // буфер держат: дожидаемся
        unsafe { OpenClipboard(None).unwrap() };
        std::thread::sleep(Duration::from_millis(250));
        unsafe {
            EmptyClipboard().unwrap();
            let b = &form(&text("дождались"))[0].1;
            let m = GlobalAlloc(GMEM_MOVEABLE, b.len()).unwrap();
            std::ptr::copy_nonoverlapping(b.as_ptr(), GlobalLock(m) as *mut u8, b.len());
            let _ = GlobalUnlock(m);
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0))).unwrap();
            CloseClipboard().unwrap();
        }
        assert!(wait(3000, &|l| l.len() == 5 && l[0].2 == text("дождались")), "занятый буфер");
        // кладём обратно каждую запись: в буфере она же, а новой в журнале не стало
        let all = last.borrow().clone();
        for (id, _, what) in &all {
            asked(&json!({"do": "put", "id": id}));
            let mut same = false;
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(25));
                same = sort(unsafe { look(HWND::default(), false) }).is_some_and(|w| w == *what);
                if same {
                    break;
                }
            }
            assert!(same, "вернули не то");
        }
        assert!(!wait(400, &|l| l.len() != 5 || l.iter().map(|c| c.0).ne(all.iter().map(|c| c.0))), "свою запись приняли за новую");
        // закрепили, очистили
        asked(&json!({"do": "pin", "id": all[2].0, "on": true}));
        asked(&json!({"do": "clear"}));
        assert!(wait(3000, &|l| l.len() == 1 && l[0].0 == all[2].0 && l[0].1), "очистка");
        // «Скриншоты» вместе с журналом: картинка без хозяина это PrtScn, и она же ложится в журнал
        let blank = |w: u32, h: u32, c: u8| [[40u32.to_le_bytes(), w.to_le_bytes(), h.to_le_bytes(), [1, 0, 32, 0]].concat(), vec![0; 24], vec![c; (w * h * 4) as usize]].concat();
        let shot = |ms: u64, id: u64| (0..ms / 10).find_map(|_| { std::thread::sleep(Duration::from_millis(10)); shots::probe(true).filter(|s| s.0 != id) });
        let snap = |w, h, c| [(CF_DIB.0 as u32, blank(w, h, c))];
        assert!(shot(20, 0).is_none(), "снимок до включения");
        WANT.store(LOG | SHOT, SeqCst);
        give(&snap(40, 30, 90));
        let one = shot(3000, 0).expect("PrtScn");
        assert_eq!((one.1, one.2), ((40, 30), true));
        assert!(wait(3000, &|l| l.len() == 2 && l.iter().any(|c| matches!(c.2, What::Pic(_, 40, 30)))), "снимок и в журнале");
        // слова со снимка: легли в буфер, записались в журнал, снимком не стали
        asked(&json!({"do": "text", "id": one.0, "text": "слова со снимка"}));
        assert!(wait(3000, &|l| l.len() == 3 && l.iter().any(|c| c.2 == text("слова со снимка"))), "текст в журнале");
        assert!(sort(unsafe { look(HWND::default(), false) }).is_some_and(|w| w == text("слова со снимка")));
        // журнал выключили: его нет, а снимки приходят. Та же картинка дважды даёт один снимок
        WANT.store(SHOT, SeqCst);
        asked(&json!({"do": "forget"}));
        assert!(wait(3000, &|l| l.is_empty()), "журнал забыт");
        give(&snap(60, 30, 91));
        let two = shot(3000, one.0).expect("снимок без журнала");
        give(&snap(60, 30, 91));
        assert!(shot(400, two.0).is_none(), "положили дважды");
        // помеченное, оставленное закрытой программой, текст и картинка из программы с окном: не снимки
        give(&[snap(61, 30, 92).to_vec(), vec![(mark(w!("Clipboard Viewer Ignore")), vec![1])]].concat());
        assert!(shot(400, two.0).is_none(), "помеченное");
        give(&[snap(62, 30, 93).to_vec(), vec![(mark(w!("DataObject")), vec![0; 8])]].concat());
        assert!(shot(400, two.0).is_none(), "осталось от редактора");
        give(&form(&text("просто текст")));
        assert!(shot(400, two.0).is_none() && last.borrow().is_empty(), "текст");
        unsafe {
            let own = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            assert!(owner().is_none(), "ничьё");
            OpenClipboard(Some(own)).unwrap();
            EmptyClipboard().unwrap();
            let b = blank(63, 30, 94);
            let m = GlobalAlloc(GMEM_MOVEABLE, b.len()).unwrap();
            std::ptr::copy_nonoverlapping(b.as_ptr(), GlobalLock(m) as *mut u8, b.len());
            let _ = GlobalUnlock(m);
            SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(m.0))).unwrap();
            CloseClipboard().unwrap();
            assert!(owner().is_some_and(|n| n.starts_with("ostrovok") && n.ends_with(".exe")), "{:?}", owner());
            assert!(shot(400, two.0).is_none(), "картинка из программы");
            DestroyWindow(own).unwrap();
        }
        give(&snap(64, 30, 95));
        assert!(shot(3000, two.0).is_some_and(|s| s.1 == (64, 30)), "после всего этого снимки приходят");
        shots::probe(false);
        // выключили: поток ушёл сразу
        let since = std::time::Instant::now();
        WANT.store(0, SeqCst);
        ring(WM_NULL);
        service.join().unwrap();
        assert!(since.elapsed().as_millis() < 500 && WINDOW.load(SeqCst) == 0);
    }
}
