//! Проводник: папки, поиск, миниатюры. Всё, что меняет файлы, делает сама Windows (IFileOperation):
//! её вопросы о заменах, её корзина. Последнее действие можно отменить.
use crate::events::Work;
use crate::{folders, shelf, start, sys, view};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::core::{implement, w, Interface, Ref, Result, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::{GetClipboardSequenceNumber, RegisterClipboardFormatW};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
use windows::Win32::System::Threading::{CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Куда отвечать.
pub type Out = Arc<dyn Fn(Value) -> bool + Send + Sync>;

/// Какая папка сейчас открыта: прежняя, увидев другой номер, перестаёт следить за своей.
static LIST: AtomicU64 = AtomicU64::new(0);
static FIND: AtomicU64 = AtomicU64::new(0);
/// Вес какой папки сейчас считаем.
static WEIGH: AtomicU64 = AtomicU64::new(0);
/// Сколько действий с файлами идёт сейчас: окно закрыли, а копирование должно дойти до конца.
pub static WORK: AtomicUsize = AtomicUsize::new(0);

/// Пока работа идёт, существует событие с этим именем: обновление из другого процесса видит, что мешать рано.
struct Working(HANDLE);

const BUSY: PCWSTR = w!("Local\\OstrovokCopying");

impl Working {
    fn begin() -> Working {
        WORK.fetch_add(1, Ordering::Relaxed);
        Working(unsafe { CreateEventW(None, true, false, BUSY) }.unwrap_or_default())
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        WORK.fetch_sub(1, Ordering::Relaxed);
        if !self.0.is_invalid() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Копирует ли сейчас файлы какое-нибудь окно проводника.
pub fn copying() -> bool {
    unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, BUSY).map(|h| CloseHandle(h)) }.is_ok()
}

/// Мы сами что-то изменили: перечитать папку сразу.
pub static POKE: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

const DIR: u32 = 1;
const HIDDEN: u32 = 2;
/// Файл лежит в облаке: чтение скачало бы его, поэтому миниатюр у него нет.
const CLOUD: u32 = 4;

fn flags(m: &std::fs::Metadata) -> u32 {
    let a = m.file_attributes();
    let cloud = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
    (a & FILE_ATTRIBUTE_DIRECTORY.0 != 0) as u32 * DIR | (a & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0) as u32 * HIDDEN | (a & cloud != 0) as u32 * CLOUD
}

/// Имя, признаки, размер, время изменения в секундах.
type Entry = (String, u32, u64, u64);

fn entry(name: String, m: &std::fs::Metadata) -> Entry {
    let time = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs());
    (name, flags(m), m.len(), time)
}

fn read(dir: &str) -> std::io::Result<Vec<Entry>> {
    let mut out: Vec<Entry> = std::fs::read_dir(dir)?.flatten().filter_map(|f| Some(entry(f.file_name().to_string_lossy().into(), &f.metadata().ok()?))).collect();
    out.sort_unstable();
    Ok(out)
}

// ---------- архивы ----------

/// Что Windows умеет показывать как папку: zip всегда, остальное с Windows 11 23H2.
const ARCHIVES: [&str; 9] = ["zip", "7z", "rar", "tar", "tgz", "gz", "bz2", "xz", "zst"];

/// Архив, внутри которого лежит путь, или он сам.
pub fn archive(path: &str) -> Option<&str> {
    path.match_indices('\\').map(|(i, _)| i).chain([path.len()]).map(|i| &path[..i]).find(|p| {
        p.rsplit_once('.').is_some_and(|(_, e)| ARCHIVES.contains(&e.to_lowercase().as_str())) && Path::new(p).is_file()
    })
}

fn inside(path: &str) -> bool {
    archive(path).is_some_and(|a| a.len() < path.len())
}

/// Содержимое папки внутри архива. Читает его сама Windows.
fn read_archive(dir: &str) -> Result<Vec<Entry>> {
    unsafe {
        let all: IEnumShellItems = item(dir)?.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = Vec::new();
        loop {
            let mut one = [None];
            let mut n = 0;
            let _ = all.Next(&mut one, Some(&mut n));
            let Some(i) = one[0].take().filter(|_| n == 1) else { break };
            let t = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?;
            let name = t.to_string().unwrap_or_default();
            CoTaskMemFree(Some(t.0 as _));
            let folder = i.GetAttributes(SFGAO_FOLDER).is_ok_and(|a| a.0 & SFGAO_FOLDER.0 != 0) && !ARCHIVES.iter().any(|e| name.to_lowercase().ends_with(&format!(".{e}")));
            let more = i.cast::<IShellItem2>()?;
            let time = more.GetFileTime(&windows::Win32::Storage::EnhancedStorage::PKEY_DateModified).map_or(0, |t| (((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) / 10_000_000).saturating_sub(11_644_473_600));
            let size = more.GetUInt64(&windows::Win32::Storage::EnhancedStorage::PKEY_Size).unwrap_or(0);
            out.push((name, folder as u32 * DIR, size, time));
        }
        // повреждённый архив Windows показывает пустым; настоящий пустой zip занимает 22 байта
        if out.is_empty() && archive(dir) == Some(dir) && std::fs::metadata(dir).is_ok_and(|m| m.len() > 22) {
            return Err(E_FAIL.into());
        }
        out.sort_unstable();
        Ok(out)
    }
}

/// Новая временная папка внутри `kind`: туда кладём файл, чтобы его открыла обычная программа.
pub fn spare(kind: &str) -> std::io::Result<PathBuf> {
    sweep(kind);
    let dir = std::env::temp_dir().join(kind).join(format!("{:x}", std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Временное старше двух дней больше никому не нужно.
pub fn sweep(kind: &str) {
    for old in std::fs::read_dir(std::env::temp_dir().join(kind)).into_iter().flatten().flatten() {
        if old.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(2 * 86400))) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
}

/// Файл из архива во временную папку, чтобы его открыла обычная программа.
fn unpack(owner: isize, path: &str) -> Result<String> {
    let dir = spare("Ostrovok-zip").map_err(|_| windows::core::Error::from(E_ACCESSDENIED))?;
    let to = item(&dir.to_string_lossy())?;
    operate(owner, FOF_NOCONFIRMMKDIR | FOF_SILENT, |op| unsafe { op.CopyItem(&item(path)?, &to, None, None) })?;
    archive(path).iter().for_each(|a| mark(a, &dir));
    Ok(dir.join(file_name(path)).to_string_lossy().into())
}

/// Архив скачали из интернета: Windows помнит это в его потоке `Zone.Identifier` и предупреждает, когда такой файл запускают.
/// Всё, что из архива вынули, получает ту же отметку. Время файла от этого не меняется.
fn mark(from: &str, to: &Path) {
    const ZONE: &str = ":Zone.Identifier";
    let Ok(note) = std::fs::read(format!("{from}{ZONE}")) else { return };
    let mut left = vec![to.to_path_buf()];
    while let Some(p) = left.pop() {
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            left.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|f| f.path()));
            continue;
        }
        let zone = format!("{}{ZONE}", p.display());
        if !m.is_file() || std::fs::metadata(&zone).is_ok() {
            continue;
        }
        // в файл «только чтение» отметку не записать: на миг снимаем
        let lock = |on: bool| {
            let mut own = m.permissions();
            own.set_readonly(on);
            let _ = std::fs::set_permissions(&p, own);
        };
        let locked = m.permissions().readonly();
        if locked {
            lock(false);
        }
        if std::fs::write(&zone, &note).is_ok() {
            if let (Ok(f), Ok(t)) = (std::fs::File::options().write(true).open(&p), m.modified()) {
                let _ = f.set_modified(t);
            }
        }
        if locked {
            lock(true);
        }
    }
}

/// Извлекает архив целиком в папку с его именем рядом с ним.
fn extract(owner: isize, path: &str) -> Result<Vec<Step>> {
    let _busy = Working::begin();
    let from = archive(path).ok_or(windows::core::Error::from(E_INVALIDARG))?;
    let name = Path::new(from).file_stem().unwrap_or_default().to_string_lossy().trim_end_matches(".tar").to_string();
    let home = PathBuf::from(parent(from));
    let to = (1..1000).map(|n| home.join(if n == 1 { name.clone() } else { format!("{name} ({n})") })).find(|p| !p.exists()).ok_or(windows::core::Error::from(E_FAIL))?;
    std::fs::create_dir(&to).map_err(|_| windows::core::Error::from(E_ACCESSDENIED))?;
    let to = to.to_string_lossy().to_string();
    let r = perform(owner, FOF_NOCONFIRMMKDIR, Some(Work::new("extract", &[from.into()])), |op| unsafe {
        let all: IEnumShellItems = item(from)?.BindToHandler(None, &BHID_EnumItems)?;
        op.CopyItems(&all, &item(&to)?)
    });
    if r.is_err() {
        let _ = std::fs::remove_dir(&to); // удалится, только если пустая
    }
    mark(from, Path::new(&to));
    r.map(|_| vec![Step { was: String::new(), now: to, new: true }])
}

/// Отдельный поток со своим доступом к оболочке: сетевой диск может отвечать секундами.
fn aside(p: &Out, f: impl FnOnce(&dyn Fn(Value) -> bool) + Send + 'static) {
    let p = p.clone();
    std::thread::spawn(move || {
        unsafe {
            let _ = OleInitialize(None);
        }
        f(&|v| p(v));
    });
}

/// Читает папку и следит за ней. Перечитывает, а не просит Windows следить: иначе флешку не вынуть, пока она открыта.
fn list(dir: String, id: u64, say: &dyn Fn(Value) -> bool) {
    let mut last: Option<Vec<Entry>> = None;
    // архив перечитываем, только когда изменился его файл
    let packed = archive(&dir).map(String::from);
    let mut stamp = None;
    let mut trouble = "";
    while LIST.load(Ordering::Relaxed) == id {
        let began = Instant::now();
        let fresh = match &packed {
            None => read(&dir),
            Some(a) => std::fs::metadata(a).and_then(|m| m.modified()).and_then(|t| {
                if stamp.replace(t) == Some(t) {
                    return Ok(last.clone().unwrap_or_default());
                }
                read_archive(&dir).map_err(|_| std::io::ErrorKind::Unsupported.into())
            }),
        };
        if LIST.load(Ordering::Relaxed) != id {
            return;
        }
        match fresh {
            Ok(l) if last.as_ref() != Some(&l) => {
                say(json!({"t": "list", "id": id, "path": dir, "list": l, "zip": packed}));
                last = Some(l);
                trouble = "";
            }
            Ok(_) => {}
            Err(e) => {
                let why = match e.kind() {
                    std::io::ErrorKind::PermissionDenied => "denied",
                    std::io::ErrorKind::NotFound => "gone",
                    std::io::ErrorKind::Unsupported => "zip",
                    _ => "error",
                };
                if trouble != why {
                    say(json!({"t": "list", "id": id, "path": dir, "err": why}));
                }
                if matches!(why, "denied" | "zip") {
                    return;
                }
                // сеть могла пропасть на минуту (например, после сна): пробуем дальше, список вернётся сам
                (last, stamp, trouble) = (None, None, why);
            }
        }
        // большие и сетевые папки читаем реже
        let wait = (began.elapsed() * 40).clamp(Duration::from_millis(1500), Duration::from_secs(30));
        let from = Instant::now();
        while from.elapsed() < wait || unsafe { IsIconic(HWND(WINDOW.load(Ordering::Relaxed) as _)) }.as_bool() {
            std::thread::sleep(Duration::from_millis(100));
            if LIST.load(Ordering::Relaxed) != id {
                return;
            }
            if POKE.swap(false, Ordering::Relaxed) {
                break;
            }
        }
    }
}

// ---------- главная ----------

fn places() -> Vec<(&'static str, String)> {
    [("desktop", &FOLDERID_Desktop), ("downloads", &FOLDERID_Downloads), ("documents", &FOLDERID_Documents), ("pictures", &FOLDERID_Pictures), ("videos", &FOLDERID_Videos), ("music", &FOLDERID_Music), ("home", &FOLDERID_Profile)]
        .into_iter()
        .filter_map(|(k, id)| Some((k, start::folder(id)?.to_string_lossy().into())))
        .collect()
}

fn drives() -> Vec<Value> {
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z').enumerate().filter(|(n, _)| mask >> n & 1 != 0).filter_map(|(_, d)| {
        let root = HSTRING::from(format!("{d}:\\"));
        let kind = unsafe { GetDriveTypeW(&root) };
        let (mut free, mut all) = (0, 0);
        // пустой привод или картридер: показывать нечего
        unsafe { GetDiskFreeSpaceExW(&root, None, Some(&mut all), Some(&mut free)) }.ok()?;
        let mut label = [0u16; 64];
        let _ = unsafe { GetVolumeInformationW(&root, Some(&mut label), None, None, None, None) };
        let label = String::from_utf16_lossy(&label[..label.iter().position(|c| *c == 0).unwrap_or(0)]);
        Some(json!({"path": format!("{d}:\\"), "name": label, "free": free, "all": all, "kind": kind}))
    }).collect()
}

/// Недавние файлы Windows: ярлыки в папке Recent.
fn recent() -> Vec<Value> {
    let Some(dir) = start::folder(&FOLDERID_Recent) else { return Vec::new() };
    let mut all: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).filter(|(_, p)| p.extension().is_some_and(|e| e == "lnk")).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen = HashSet::new();
    all.into_iter().take(40).filter_map(|(_, p)| {
        let to = start::link(&p.to_string_lossy())?;
        let m = std::fs::metadata(&to).ok().filter(|m| m.is_file())?;
        seen.insert(to.to_lowercase()).then(|| json!(entry(to, &m)))
    }).take(12).collect()
}

// ---------- поиск ----------

struct Walk {
    dirs: Mutex<VecDeque<PathBuf>>,
    busy: AtomicUsize,
    found: Mutex<Vec<Entry>>,
}

/// Ищет в папке и во всём, что ниже: сначала ближнее. `texts`: само слово и оно же в другой раскладке.
fn find(roots: Vec<String>, texts: Vec<String>, id: u64, wide: bool, say: &dyn Fn(Value) -> bool) {
    let words: Vec<Vec<String>> = texts.iter().map(|t| t.to_lowercase().split_whitespace().map(String::from).collect::<Vec<_>>()).filter(|w| !w.is_empty()).collect();
    let live = || FIND.load(Ordering::Relaxed) == id;
    let known: HashSet<String> = roots.iter().map(|r| r.to_lowercase()).collect();
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let walk = Arc::new(Walk { dirs: Mutex::new(roots.into_iter().map(PathBuf::from).collect()), busy: AtomicUsize::new(0), found: Mutex::new(Vec::new()) });
    let step = |walk: &Walk| {
        while live() {
            let next = {
                let mut d = walk.dirs.lock().unwrap();
                let next = d.pop_front();
                if next.is_some() {
                    walk.busy.fetch_add(1, Ordering::SeqCst);
                }
                next
            };
            let Some(dir) = next else {
                if walk.busy.load(Ordering::SeqCst) == 0 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
                continue;
            };
            let (mut hits, mut below) = (Vec::new(), Vec::new());
            for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let Ok(m) = f.metadata() else { continue };
                let name = f.file_name().to_string_lossy().to_string();
                let low = name.to_lowercase();
                if words.iter().any(|w| w.iter().all(|w| low.contains(w))) {
                    hits.push(entry(f.path().to_string_lossy().into(), &m));
                }
                // ссылки на папки не обходим: они ведут по кругу
                if m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 && low != "$recycle.bin" && low != "system volume information" {
                    let path = f.path();
                    let full = path.to_string_lossy().to_lowercase();
                    if !known.contains(&full) && !(wide && (full == windows || low == "appdata" || low == "node_modules" || low.starts_with('$'))) {
                        below.push(path);
                    }
                }
            }
            walk.dirs.lock().unwrap().extend(below);
            walk.found.lock().unwrap().extend(hits);
            walk.busy.fetch_sub(1, Ordering::SeqCst);
        }
    };
    std::thread::scope(|s| {
        let crew: Vec<_> = (0..4).map(|_| s.spawn(|| step(&walk))).collect();
        let mut sent = 0;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let over = crew.iter().all(|c| c.is_finished());
            let batch = std::mem::take(&mut *walk.found.lock().unwrap());
            if !live() {
                return;
            }
            sent += batch.len();
            let full = sent >= 2000;
            if !batch.is_empty() || over {
                say(json!({"t": "found", "id": id, "list": batch, "end": over || full, "full": full}));
            }
            if over || full {
                FIND.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed).ok();
                return;
            }
        }
    });
}

// ---------- картинки для страницы ----------

/// Начало файла как текст: UTF-8, UTF-16 или кодировка Windows. Двоичный файл это не текст.
fn text(b: &[u8]) -> Option<String> {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    if let Some(b) = b.strip_prefix(&[0xFF, 0xFE]) {
        return Some(wide(b, u16::from_le_bytes));
    }
    if let Some(b) = b.strip_prefix(&[0xFE, 0xFF]) {
        return Some(wide(b, u16::from_be_bytes));
    }
    if b.contains(&0) {
        return None;
    }
    match std::str::from_utf8(b) {
        Ok(t) => Some(t.trim_start_matches('\u{feff}').into()),
        // оборвали посреди буквы
        Err(e) if e.error_len().is_none() => Some(String::from_utf8_lossy(&b[..e.valid_up_to()]).into()),
        Err(_) => unsafe {
            let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
            let mut out = vec![0u16; n as usize];
            MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut out));
            Some(String::from_utf16_lossy(&out))
        },
    }
}

/// Картинка для Direct2D: точки, умноженные на прозрачность.
pub fn pixels(path: &str, side: i32, thumb: bool) -> Option<(Vec<u8>, u32, u32)> {
    let (mut px, w, h) = points(path, side, if thumb { SIIGBF_THUMBNAILONLY } else { SIIGBF_ICONONLY })?;
    if px.chunks_exact(4).all(|p| p[3] == 0) {
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    start::multiply(&mut px); // без этого у полупрозрачных краёв светлая кайма
    Some((px, w as u32, h as u32))
}

/// Начало файла, если это текст.
pub fn start_of(path: &str) -> Option<String> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(path).ok()?.take(1 << 16).read_to_end(&mut b).ok()?;
    text(&b)
}

/// Папки человека и диски: для первого кадра, сразу.
pub fn home() -> (Value, Value) {
    (places().into_iter().map(|(k, p)| json!({"k": k, "path": p})).collect(), drives().into())
}

fn points(path: &str, side: i32, how: SIIGBF) -> Option<(Vec<u8>, i32, i32)> {
    unsafe {
        let bmp = start::by_path(path)?.cast::<IShellItemImageFactory>().ok()?.GetImage(SIZE { cx: side, cy: side }, how | SIIGBF_BIGGERSIZEOK).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bmp.into());
        if lines != h || w == 0 {
            return None;
        }
        Some((px, w, h))
    }
}

// ---------- действия с файлами ----------

/// Чем отменить последнее действие: что откуда вернуть и какие новые копии убрать в корзину.
#[derive(Default)]
struct Undo {
    back: Vec<(String, String)>,
    drop: Vec<String>,
}

static UNDO: Mutex<Option<Undo>> = Mutex::new(None);

/// Что на самом деле сделала Windows: было, стало. `new`: раньше на этом месте ничего не лежало.
#[derive(Clone)]
struct Step {
    was: String,
    now: String,
    new: bool,
}

#[derive(Default)]
struct Steps {
    done: Vec<Step>,
    /// Места, где что-то уже лежало до нас: папка, с которой слили свою, или заменённый файл.
    had: HashSet<String>,
}

#[implement(IFileOperationProgressSink)]
struct Log(Arc<Mutex<Steps>>, Option<Arc<Work>>);

impl Log_Impl {
    fn note(&self, was: Ref<IShellItem>, now: Ref<IShellItem>, r: HRESULT) -> Result<()> {
        if let (Some(was), Some(now), true) = (was.as_ref(), now.as_ref(), r.is_ok()) {
            if let (Some(was), Some(now)) = (start::place(was), start::place(now)) {
                let mut l = self.0.lock().unwrap();
                let new = !l.had.contains(&now.to_lowercase());
                l.done.push(Step { was, now, new });
            }
        }
        Ok(())
    }

    /// Смотрим до начала: занято ли место, куда это ляжет. Кода «слито с папкой» Windows не сообщает (проверено 24.12.2026).
    fn look(&self, was: Ref<IShellItem>, dir: Option<String>, name: &PCWSTR) -> Result<()> {
        let Some(was) = was.as_ref().and_then(start::place) else { return Ok(()) };
        let name = if name.is_null() { String::new() } else { unsafe { name.to_string() }.unwrap_or_default() };
        let to = Path::new(&dir.unwrap_or_else(|| parent(&was))).join(if name.is_empty() { file_name(&was) } else { name });
        let low = to.to_string_lossy().to_lowercase();
        if low != was.to_lowercase() && to.exists() {
            self.0.lock().unwrap().had.insert(low);
        }
        Ok(())
    }
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Log_Impl {
    fn PostRenameItem(&self, _: u32, i: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.note(i, n, r) }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.note(i, n, r) }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.note(i, n, r) }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, r: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.note(i, n, r) }
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, i: Ref<IShellItem>, n: &PCWSTR) -> Result<()> { self.look(i, None, n) }
    fn PreMoveItem(&self, _: u32, i: Ref<IShellItem>, to: Ref<IShellItem>, n: &PCWSTR) -> Result<()> { self.look(i, to.as_ref().and_then(start::place), n) }
    fn PreCopyItem(&self, _: u32, i: Ref<IShellItem>, to: Ref<IShellItem>, n: &PCWSTR) -> Result<()> { self.look(i, to.as_ref().and_then(start::place), n) }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, all: u32, now: u32) -> Result<()> { self.1.iter().for_each(|w| w.step(now, all)); Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}

/// Одно действие Windows над файлами. Вопросы и ход работы показывает она сама.
fn operate(owner: isize, extra: FILEOPERATION_FLAGS, plan: impl FnOnce(&IFileOperation) -> Result<()>) -> Result<Vec<Step>> {
    perform(owner, extra, None, plan)
}

/// То же, но о ходе работы узнаёт и островок.
fn perform(owner: isize, extra: FILEOPERATION_FLAGS, work: Option<Work>, plan: impl FnOnce(&IFileOperation) -> Result<()>) -> Result<Vec<Step>> {
    let work = work.map(Arc::new);
    let _busy = Working::begin();
    let log = Arc::new(Mutex::new(Steps::default()));
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        // в проверках окно Windows с ходом работы вышло бы на экран человека и свернуло бы ему игру
        let extra = if cfg!(test) || view::window::quiet() { extra | FOF_SILENT } else { extra };
        op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_SHOWELEVATIONPROMPT | extra)?;
        if owner != 0 {
            op.SetOwnerWindow(HWND(owner as _))?;
        }
        let sink: IFileOperationProgressSink = Log(log.clone(), work.clone()).into();
        op.Advise(&sink)?;
        plan(&op)?;
        let done = op.PerformOperations();
        let log = std::mem::take(&mut log.lock().unwrap().done);
        if let Some(w) = work {
            let whole = done.is_ok() && !op.GetAnyOperationsAborted().is_ok_and(|a| a.as_bool());
            // самый короткий путь: сама папка, а не то, что внутри неё
            w.end(log.iter().map(|s| s.now.as_str()).min_by_key(|p| p.len()).filter(|_| whole));
        }
        // человек мог прервать на середине: сделанное всё равно запоминаем
        if log.is_empty() {
            done?;
        }
        Ok(log)
    }
}

fn item(path: &str) -> Result<IShellItem> {
    start::by_path(path).ok_or_else(|| ERROR_FILE_NOT_FOUND.into())
}

fn parent(path: &str) -> String {
    Path::new(path).parent().map(|p| p.to_string_lossy().into()).unwrap_or_default()
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into()).unwrap_or_default()
}

/// То, что ещё на месте: один пропавший файл не должен отменять действие со всеми остальными.
fn there(paths: &[String]) -> Result<Vec<IShellItem>> {
    let all: Vec<_> = paths.iter().filter_map(|p| start::by_path(p)).collect();
    if all.is_empty() { Err(ERROR_FILE_NOT_FOUND.into()) } else { Ok(all) }
}

fn recycle(owner: isize, paths: &[String]) -> Result<Vec<Step>> {
    let all = there(paths)?;
    operate(owner, FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING, |op| all.iter().try_for_each(|i| unsafe { op.DeleteItem(i, None) }))
}

fn carry(owner: isize, paths: &[String], to: &str, keep: bool) -> Result<Vec<Step>> {
    let same = paths.iter().all(|p| parent(p).eq_ignore_ascii_case(to.trim_end_matches('\\')) || parent(p).eq_ignore_ascii_case(to));
    if same && !keep {
        return Ok(Vec::new()); // уже там
    }
    let (dir, all) = (item(to)?, there(paths)?);
    let work = Work::new(if keep { "copy" } else { "move" }, paths);
    let log = perform(owner, if same { FOF_RENAMEONCOLLISION } else { FILEOPERATION_FLAGS(0) }, Some(work), |op| {
        all.iter().try_for_each(|i| unsafe { if keep { op.CopyItem(i, &dir, None, None) } else { op.MoveItem(i, &dir, None, None) } })
    })?;
    // вынесли из архива: берём только новое, в папке могли лежать и свои файлы человека
    if let Some(a) = paths.iter().find(|p| inside(p)).and_then(|p| archive(p)) {
        log.iter().filter(|s| s.new).for_each(|s| mark(a, Path::new(&s.now)));
    }
    Ok(log)
}

/// Рядом с файлом в корзине лежит запись о нём: $RABC.txt и $IABC.txt. Вернули файл, и она больше не нужна.
fn record(path: &str) -> Option<String> {
    let name = file_name(path);
    path.to_lowercase().contains("\\$recycle.bin\\").then(|| name.strip_prefix("$R")).flatten().map(|n| format!("{}\\$I{n}", parent(path)))
}

/// Как вернуть всё назад. Что легло поверх уже бывшего, не трогаем: вместе с ним ушло бы и то, что лежало там раньше.
/// Содержимое папки отдельно не перечисляем: оно вернётся вместе с ней.
fn back(what: &str, log: &[Step]) -> Option<Undo> {
    let new: Vec<_> = log.iter().filter(|s| s.new).map(|s| (s, PathBuf::from(s.now.to_lowercase()))).collect();
    let all: HashSet<&Path> = new.iter().map(|(_, p)| p.as_path()).collect();
    let tops: Vec<&Step> = new.iter().filter(|(_, p)| !p.ancestors().skip(1).any(|a| all.contains(a))).map(|(s, _)| *s).collect();
    let u = match what {
        "delete" | "move" | "rename" => Undo { back: tops.iter().map(|s| (s.now.clone(), s.was.clone())).collect(), drop: Vec::new() },
        "copy" | "extract" => Undo { back: Vec::new(), drop: tops.iter().map(|s| s.now.clone()).collect() },
        _ => return None,
    };
    (!tops.is_empty()).then_some(u)
}

fn undo(owner: isize, u: &Undo) -> Result<Vec<String>> {
    let mut out = Vec::new();
    if !u.drop.is_empty() {
        out = recycle(owner, &u.drop)?.into_iter().map(|s| s.was).collect();
    }
    if !u.back.is_empty() {
        let all: Vec<_> = u.back.iter().filter_map(|(now, was)| Some((start::by_path(now)?, was))).collect();
        if all.is_empty() {
            return Err(ERROR_FILE_NOT_FOUND.into());
        }
        let log = operate(owner, FILEOPERATION_FLAGS(0), |op| {
            all.iter().try_for_each(|(now, was)| unsafe {
                // папку, из которой всё унесли, Windows убрала: вернём и её
                let _ = std::fs::create_dir_all(parent(was));
                op.MoveItem(now, &item(&parent(was))?, &HSTRING::from(file_name(was)), None)
            })
        })?;
        for s in log {
            if let Some(note) = record(&s.was) {
                let _ = std::fs::remove_file(note);
            }
            out.push(s.now);
        }
    }
    Ok(out)
}

fn effect_format() -> FORMATETC {
    FORMATETC { cfFormat: unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) } as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// Скопированное из архива: обычного пути у него нет, и для вставки у себя помним сами. Число: какой по счёту это буфер.
static PACKED: Mutex<(u32, Vec<String>)> = Mutex::new((0, Vec::new()));

/// Файлы в буфер обмена так же, как это делает Проводник: вставить их можно где угодно.
fn copy(paths: &[String], cut: bool) -> Result<()> {
    unsafe {
        let data = shelf::data_object(paths)?;
        let mem = GlobalAlloc(GMEM_MOVEABLE, 4)?;
        *(GlobalLock(mem) as *mut u32) = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        let _ = GlobalUnlock(mem);
        let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: mem }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
        data.SetData(&effect_format(), &m, true)?;
        OleSetClipboard(&data)?;
        OleFlushClipboard()?; // поток сейчас закончится, данные должны остаться
        *PACKED.lock().unwrap() = (GetClipboardSequenceNumber(), paths.iter().filter(|p| inside(p)).cloned().collect());
        Ok(())
    }
}

/// Откроет ли архив сам Проводник. Если человек поставил для них свою программу, открывает она.
fn ours(path: &str) -> bool {
    let kind = HSTRING::from(format!(".{}", path.rsplit('.').next().unwrap_or("")));
    let mut out = [0u16; 512];
    let mut n = out.len() as u32;
    let r = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, &kind, w!("open"), Some(windows::core::PWSTR(out.as_mut_ptr())), &mut n) };
    r.is_err() || String::from_utf16_lossy(&out[..(n as usize).saturating_sub(1).min(out.len())]).to_lowercase().ends_with("\\explorer.exe")
}

/// Что в буфере: файлы и вырезаны ли они.
fn clipboard() -> Option<(Vec<String>, bool)> {
    unsafe {
        let data = OleGetClipboard().ok()?;
        let mut paths = shelf::carried(Some(&data));
        let packed = PACKED.lock().unwrap();
        if paths.is_empty() && packed.0 == GetClipboardSequenceNumber() {
            paths = packed.1.clone();
        }
        let cut = data.GetData(&effect_format()).is_ok_and(|mut m| {
            let v = *(GlobalLock(m.u.hGlobal) as *const u32);
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
            v & DROPEFFECT_MOVE.0 != 0
        });
        (!paths.is_empty()).then_some((paths, cut))
    }
}

/// «Новая папка», «Новая папка (2)» и так далее; `text`: пустой текстовый файл.
fn new_item(to: &str, text: bool) -> std::io::Result<String> {
    let (name, end) = if text { (t!("Новый файл", "New file"), ".txt") } else { (t!("Новая папка", "New folder"), "") };
    for n in 1..1000 {
        let path = Path::new(to).join(if n == 1 { format!("{name}{end}") } else { format!("{name} ({n}){end}") });
        match if text { std::fs::File::create_new(&path).map(drop) } else { std::fs::create_dir(&path) } {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            r => return r.map(|_| path.to_string_lossy().into()),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Результат действия для страницы: что выделить и можно ли отменить.
fn finish(say: &dyn Fn(Value) -> bool, what: &str, r: Result<Vec<Step>>) {
    POKE.store(true, Ordering::Relaxed);
    match r {
        Ok(log) => {
            let undo = back(what, &log);
            let can = undo.is_some();
            // прежнее действие после нового уже не отменяем: Ctrl + Z вернул бы не то, чего ждут
            if can || what == "delete" || !log.is_empty() {
                *UNDO.lock().unwrap() = undo;
            }
            say(json!({"t": "done", "what": what, "n": log.len(), "undo": can, "paths": if what == "delete" { Vec::new() } else { log.iter().map(|l| &l.now).collect::<Vec<_>>() }}));
        }
        Err(e) => {
            // отмену человек видел сам
            let quiet = e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) || e.code() == E_ABORT || e.code() == COPYENGINE_E_USER_CANCELLED;
            say(json!({"t": "done", "what": what, "n": 0, "err": if quiet { String::new() } else { e.message() }}));
        }
    }
}

/// Просьбы страницы. Зовётся в главном потоке, поэтому всё долгое уходит в отдельные.
pub fn handle(p: &Out, owner: isize, v: &Value) {
    WINDOW.store(owner, Ordering::Relaxed);
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let (path, to, paths, id) = (text("path"), text("to"), shelf::paths(v), v["id"].as_u64().unwrap_or(0));
    match v["do"].as_str().unwrap_or("") {
        "home" => {
            LIST.store(id, Ordering::Relaxed);
            aside(p, move |say| {
                let of: Vec<_> = places().into_iter().map(|(k, p)| json!({"k": k, "path": p})).collect();
                say(json!({"t": "home", "id": id, "places": of, "drives": drives()}));
                say(json!({"t": "recent", "id": id, "list": recent()}));
            });
        }
        "list" => {
            LIST.store(id, Ordering::Relaxed);
            aside(p, move |say| list(path, id, say));
        }
        "find" => {
            FIND.store(id, Ordering::Relaxed);
            let texts: Vec<String> = v["texts"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect();
            aside(p, move |say| {
                let wide = path.is_empty();
                let roots = if wide { places().into_iter().map(|p| p.1).chain(drives().iter().filter_map(|d| d["path"].as_str().map(String::from))).collect() } else { vec![path] };
                find(roots, texts, id, wide, say)
            });
        }
        "stop" => FIND.store(0, Ordering::Relaxed),
        "open" => aside(p, move |say| {
            // ярлык на папку открываем у себя
            let to = if path.to_lowercase().ends_with(".lnk") { start::link(&path).filter(|t| Path::new(t).is_dir()) } else { None };
            match to {
                Some(dir) => {
                    say(json!({"t": "go", "path": dir}));
                }
                None if archive(&path) == Some(path.as_str()) && ours(&path) => {
                    say(json!({"t": "go", "path": path}));
                }
                None if inside(&path) => match unpack(owner, &path) {
                    // архив в архиве
                    Ok(p) if archive(&p).is_some() && ours(&p) => drop(say(json!({"t": "go", "path": p}))),
                    Ok(p) => sys::open(&p),
                    Err(e) => drop(say(json!({"t": "done", "what": "open", "n": 0, "err": e.message()}))),
                },
                None => sys::open(&path),
            }
        }),
        "extract" => aside(p, move |say| finish(say, "extract", extract(owner, &path))),
        "with" => aside(p, move |_| unsafe {
            ShellExecuteW(Some(HWND(owner as _)), w!("openas"), &HSTRING::from(path), None, None, SW_SHOWNORMAL);
        }),
        "info" => unsafe {
            let _ = SHObjectProperties(Some(HWND(owner as _)), SHOP_FILEPATH, &HSTRING::from(path), None);
        },
        // настоящий Проводник: для того, чего мы пока не умеем
        "windows" if v["select"] == true => {
            folders::spare();
            let args = HSTRING::from(format!("/select,\"{path}\""));
            unsafe { ShellExecuteW(None, w!("open"), &sys::explorer(), &args, None, SW_SHOWNORMAL) };
        }
        "windows" => folders::original(&path),
        "bin" => sys::open("shell:RecycleBinFolder"),
        "copy" => {
            let cut = v["cut"] == true;
            aside(p, move |say| {
                say(json!({"t": "copied", "ok": copy(&paths, cut).is_ok(), "n": paths.len(), "cut": cut}));
            });
        }
        "paste" => aside(p, move |say| match clipboard() {
            Some((paths, cut)) => {
                let r = carry(owner, &paths, &to, !cut);
                if cut && r.as_ref().is_ok_and(|l| !l.is_empty()) {
                    let _ = unsafe { OleSetClipboard(None) };
                }
                finish(say, if cut { "move" } else { "copy" }, r)
            }
            None => {
                say(json!({"t": "done", "what": "paste", "n": 0, "err": t!("В буфере нет файлов", "No files in the clipboard")}));
            }
        }),
        "move" => {
            let keep = v["keep"] == true;
            aside(p, move |say| finish(say, if keep { "copy" } else { "move" }, carry(owner, &paths, &to, keep)))
        }
        "rename" => {
            let name = text("name");
            aside(p, move |say| finish(say, "rename", item(&path).and_then(|i| operate(owner, FILEOPERATION_FLAGS(0), |op| unsafe { op.RenameItem(&i, &HSTRING::from(name), None) }))))
        }
        "delete" => aside(p, move |say| finish(say, "delete", recycle(owner, &paths))),
        "new" => {
            let file = v["file"] == true;
            aside(p, move |say| {
            let r = new_item(&to, file);
            POKE.store(true, Ordering::Relaxed);
            if r.is_ok() {
                *UNDO.lock().unwrap() = None;
            }
            say(match r {
                Ok(p) => json!({"t": "done", "what": "new", "n": 1, "paths": [p]}),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => json!({"t": "done", "what": "new", "n": 0, "err": t!("Windows не разрешает ничего создавать здесь", "Windows doesn’t allow creating anything here")}),
                Err(e) => json!({"t": "done", "what": "new", "n": 0, "err": e.to_string()}),
            });
            })
        }
        "admin" => aside(p, move |_| unsafe {
            ShellExecuteW(Some(HWND(owner as _)), w!("runas"), &HSTRING::from(path.as_str()), None, &HSTRING::from(parent(&path)), SW_SHOWNORMAL);
        }),
        "terminal" => folders::terminal(&path),
        "menu" => folders::menu(&paths, &path),
        "weigh" => {
            WEIGH.store(id, Ordering::Relaxed);
            if !path.is_empty() {
                aside(p, move |say| folders::weigh(Path::new(&path), &|size, n, end| WEIGH.load(Ordering::Relaxed) == id && say(json!({"t": "weight", "id": id, "s": size, "n": n, "end": end}))));
            }
        }
        // открывать папки у нас вместо Проводника Windows; без `on` только спросить, как сейчас
        "ours" => {
            let on = v["on"].as_bool();
            aside(p, move |say| {
                if let Some(on) = on {
                    folders::replace(on);
                }
                say(json!({"t": "ours", "on": folders::replaced(), "asked": on}));
            });
        }
        "undo" => aside(p, move |say| {
            let Some(u) = UNDO.lock().unwrap().take() else { return };
            let r = undo(owner, &u);
            match r {
                // скопированное ушло в корзину: показать нечего, но сказать надо
                Ok(l) if u.back.is_empty() => {
                    POKE.store(true, Ordering::Relaxed);
                    say(json!({"t": "done", "what": "undo", "n": l.len(), "paths": []}));
                }
                r => {
                    let failed = r.is_err();
                    finish(say, "undo", r.map(|l| l.into_iter().map(|now| Step { was: String::new(), now, new: true }).collect()));
                    // не вышло: можно попробовать ещё раз
                    if failed {
                        UNDO.lock().unwrap().get_or_insert(u);
                    }
                }
            }
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(text("привет".as_bytes()).as_deref(), Some("привет"));
        assert_eq!(text(&"привет".as_bytes()[..11]).as_deref(), Some("приве"));
        assert_eq!(text(&[0xFF, 0xFE, 0x3F, 0x04]).as_deref(), Some("п"));
        assert_eq!(text(&[1, 0, 2]), None);
    }

    /// Отметка «из интернета» переходит с архива на файлы и не трогает их время.
    #[test]
    fn marks() {
        let root = std::env::temp_dir().join(format!("ostrovok-mark-{}", std::process::id()));
        let deep = root.join("из архива").join("глубже");
        std::fs::create_dir_all(&deep).unwrap();
        let (pack, file) = (root.join("а.zip"), deep.join("игра.exe"));
        std::fs::write(&pack, "1").unwrap();
        std::fs::write(&file, "2").unwrap();
        let old = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
        let lock = |on: bool| {
            let mut m = std::fs::metadata(&file).unwrap().permissions();
            m.set_readonly(on);
            std::fs::set_permissions(&file, m).unwrap();
        };
        // архив умеет хранить и «только чтение»: спрятаться за ним от отметки нельзя
        lock(true);
        let zone = |p: &Path| std::fs::read_to_string(format!("{}:Zone.Identifier", p.display())).ok();
        mark(&pack.to_string_lossy(), &root.join("из архива"));
        assert_eq!(zone(&file), None);
        // не на всяком диске есть потоки: тогда проверять нечего
        if std::fs::write(format!("{}:Zone.Identifier", pack.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok() && zone(&pack).is_some() {
            mark(&pack.to_string_lossy(), &root.join("из архива"));
            assert_eq!(zone(&file).as_deref(), Some("[ZoneTransfer]\r\nZoneId=3\r\n"));
            let m = std::fs::metadata(&file).unwrap();
            assert!(m.modified().unwrap() == old && m.permissions().readonly());
        }
        lock(false);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: *const u8) -> isize;
        fn SetProcessWindowStation(station: isize) -> i32;
        fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize;
        fn SetThreadDesktop(desktop: isize) -> i32;
    }

    /// У отдельного сеанса окон свой буфер обмена: буфер человека тест не трогает. Запускать одним: `-- --ignored buffer`.
    #[test]
    #[ignore]
    fn buffer() {
        let none = std::ptr::null();
        unsafe {
            let station = CreateWindowStationW(none, 0, 0x37F, none as _);
            assert!(station != 0 && SetProcessWindowStation(station) != 0);
            let desktop = CreateDesktopW(w!("test").0, none, none as _, 0, 0x1FF, none as _);
            assert!(desktop != 0 && SetThreadDesktop(desktop) != 0);
            OleInitialize(None).unwrap();
        }
        assert!(clipboard().is_none());
        let list = vec![std::env::current_exe().unwrap().to_string_lossy().to_string(), std::env::temp_dir().to_string_lossy().trim_end_matches('\\').to_string()];
        copy(&list, false).unwrap();
        assert_eq!(clipboard(), Some((list.clone(), false)));
        copy(&list[..1], true).unwrap();
        assert_eq!(clipboard(), Some((list[..1].to_vec(), true)));
    }

    /// Настоящие действия Windows в своей временной папке: перенос, копия, переименование, корзина и отмена каждого.
    #[test]
    fn operations() {
        unsafe {
            let _ = OleInitialize(None);
        }
        let root = std::env::temp_dir().join(format!("ostrovok-test-{}", std::process::id()));
        let sub = root.join("Папка");
        std::fs::create_dir_all(&sub).unwrap();
        let file = root.join("Файл один.txt");
        std::fs::write(&file, "данные").unwrap();
        let s = |p: &Path| p.to_string_lossy().to_string();
        let back = |log: Vec<Step>| undo(0, &super::back("move", &log).unwrap()).unwrap();

        let log = carry(0, &[s(&file)], &s(&sub), false).unwrap();
        assert!(!file.exists() && sub.join("Файл один.txt").exists());
        back(log);
        assert!(file.exists() && !sub.join("Файл один.txt").exists());

        let log = carry(0, &[s(&file)], &s(&root), true).unwrap(); // копия рядом получает новое имя
        assert!(file.exists() && log.len() == 1 && Path::new(&log[0].now).exists() && log[0].now != s(&file));
        let copy = log[0].now.clone();
        let gone = recycle(0, &[copy.clone()]).unwrap();
        assert!(!Path::new(&copy).exists() && file.exists());
        // своё из корзины убираем за собой
        std::fs::remove_file(record(&gone[0].now).unwrap()).unwrap();
        std::fs::remove_file(&gone[0].now).unwrap();

        let i = item(&s(&file)).unwrap();
        let log = operate(0, FILEOPERATION_FLAGS(0), |op| unsafe { op.RenameItem(&i, &HSTRING::from("Другое.txt"), None) }).unwrap();
        assert!(root.join("Другое.txt").exists() && !file.exists());
        back(log);
        assert!(file.exists());

        let log = recycle(0, &[s(&file), s(&sub)]).unwrap();
        assert!(!file.exists() && !sub.exists() && log.len() == 2);
        let note = record(&log[0].now).unwrap();
        assert!(Path::new(&note).exists());
        back(log);
        assert!(sub.is_dir() && std::fs::read_to_string(&file).unwrap() == "данные");
        assert!(!Path::new(&note).exists());

        // одного из двух уже нет: второй всё равно возвращается
        let log = recycle(0, &[s(&file), s(&root.join("нет такого"))]).unwrap();
        assert!(log.len() == 1 && !file.exists());
        let mut u = super::back("delete", &log).unwrap();
        u.back.push((s(&root.join("пропало")), s(&root.join("и это"))));
        assert_eq!(undo(0, &u).unwrap().len(), 1);
        assert!(file.exists());

        // папку кладём туда, где такая уже есть: старое её содержимое отмена не трогает
        let quiet = FOF_NOCONFIRMATION | FOF_SILENT;
        let (one, two) = (root.join("a").join("Фото"), root.join("b").join("Фото"));
        std::fs::create_dir_all(one.join("лето")).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        for (p, t) in [(one.join("новое.txt"), "1"), (one.join("общее.txt"), "1"), (one.join("лето").join("море.txt"), "1"), (two.join("старое.txt"), "2"), (two.join("общее.txt"), "2")] {
            std::fs::write(p, t).unwrap();
        }
        let (src, to) = (item(&s(&one)).unwrap(), item(&s(&root.join("b"))).unwrap());
        let log = operate(0, quiet, |op| unsafe { op.CopyItem(&src, &to, None, None) }).unwrap();
        let mut drop: Vec<_> = super::back("copy", &log).unwrap().drop.iter().map(|p| file_name(p)).collect();
        drop.sort();
        assert_eq!(drop, ["лето", "новое.txt"]);
        std::fs::remove_dir_all(two.join("лето")).unwrap();
        std::fs::remove_file(two.join("новое.txt")).unwrap();
        let log = operate(0, quiet, |op| unsafe { op.MoveItem(&src, &to, None, None) }).unwrap();
        assert!(!one.exists() && two.join("лето").join("море.txt").exists());
        back(log);
        assert!(one.join("новое.txt").exists() && one.join("лето").join("море.txt").exists() && two.join("старое.txt").exists() && !two.join("новое.txt").exists());
        std::fs::remove_dir_all(root.join("a")).unwrap();
        std::fs::remove_dir_all(root.join("b")).unwrap();

        let first = new_item(&s(&root), false).unwrap();
        assert!(first.ends_with("Новая папка") && new_item(&s(&root), false).unwrap().ends_with("Новая папка (2)"));
        assert_eq!(read(&s(&root)).unwrap().len(), 4);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
