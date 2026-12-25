//! Скриншоты: человек сделал снимок экрана, и он прилетает на островок карточкой (`isle/shot.rs`). Часть сначала выключена.
//! Сами экран не снимаем и клавиш не перехватываем, только замечаем готовое: картинку, которую положили в буфер «Ножницы»
//! или Windows (об этом говорит поток `clips`), и новый PNG в папке снимков (о нём говорит Windows, без опросов).
//! Снимок живёт в памяти, пока на островке его карточка. В журнал и отчёт не пишем ничего.
//!
//! Проверки папку человека не видят: в отладочной сборке она та, что названа в `OSTROVOK_SHOTS`, а без неё никакой.
use crate::bar::Pic;
use crate::events::loads::{News, Watch};
use crate::parts::{self, Kept};
use crate::{clips, files, isle, sys, Msg};
use serde_json::{json, Value};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::core::{Result, HSTRING};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE};

/// Ключ в файле настроек.
const KEY: &str = "shot";
/// Имя временной папки для снимков, которых Windows сама не сохранила.
const SPARE: &str = "Ostrovok-shot";
/// Одно и то же приходит и через буфер, и файлом: в пределах этого времени снимок один.
const SAME: Duration = Duration::from_secs(5);
/// Файл старше в папку не сняли, а принесли.
const FRESH: Duration = Duration::from_secs(15);
/// Больше этого в развёрнутом виде не разбираем: три экрана 4K вместе ещё влезают.
const MOST: usize = 160 << 20;
/// Картинка для карточки, точек экрана: её хватает и в полёте, пока она большая.
const VIEW: (u32, u32) = (520, 340);
/// Полоску длиннее этого показываем началом: целиком от неё осталась бы нитка. Ширина к высоте и высота к ширине.
const LONG: (f32, f32) = (5.0, 3.0);

static KEPT: Kept = Kept::new(true);
static ON: AtomicBool = AtomicBool::new(false);
/// Последний снимок. Карточка ушла: остаются только размер и время, чтобы узнать его, если он придёт ещё и файлом.
static NOW: Mutex<Option<Shot>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(0);
/// Файл, который сейчас сохраняем сами: новым снимком он не считается.
static OWN: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Будит поток, который ждёт новостей из папки.
fn bell() -> HANDLE {
    static BELL: OnceLock<isize> = OnceLock::new();
    HANDLE(*BELL.get_or_init(|| unsafe { CreateEventW(None, false, false, None) }.map_or(0, |h| h.0 as isize)) as _)
}

pub fn turn(on: bool) {
    ON.store(on, SeqCst);
    clips::turn(clips::SHOT, on);
    let new = KEPT.flip(on);
    if on && new {
        parts::keep(&KEPT, "shots", watch);
    }
    if !on {
        let _ = unsafe { SetEvent(bell()) };
        *NOW.lock().unwrap() = None;
    }
}

/// Островок записал настройку: вдруг это наша.
pub fn heard(v: &Value) {
    if v["k"] == KEY {
        turn(v["v"] == true);
    }
}

// ---------- снимок ----------

/// Картинка как пришла и она же в PNG: сжимаем, только когда понадобится, и один раз.
struct Raw {
    own: Vec<u8>,
    png: OnceLock<Option<Vec<u8>>>,
}

impl Raw {
    fn new(own: Vec<u8>) -> Arc<Raw> {
        Arc::new(Raw { own, png: OnceLock::new() })
    }

    fn png(&self) -> Option<&[u8]> {
        if self.own.starts_with(b"\x89PNG") {
            return Some(&self.own);
        }
        self.png.get_or_init(|| unsafe { squeeze(&self.own) }.ok()).as_deref()
    }
}

#[derive(Clone)]
struct Shot {
    id: u64,
    size: (u32, u32),
    /// Имя файла без хвоста: по времени снимка.
    name: String,
    raw: Option<Arc<Raw>>,
    /// Где он лежит по-настоящему и где временно.
    path: Option<PathBuf>,
    temp: Option<PathBuf>,
    /// Пришёл файлом, а не через буфер; пришёл уже обоими путями; когда.
    file: bool,
    both: bool,
    at: Instant,
    /// По точкам уменьшенной: одну и ту же картинку в буфер могут положить дважды.
    sum: u64,
}

fn sum(pic: &Pic) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut all = std::hash::DefaultHasher::new();
    pic.0.hash(&mut all);
    all.finish()
}

impl Shot {
    fn new(size: (u32, u32), sum: u64, raw: Option<Arc<Raw>>, path: Option<PathBuf>) -> Shot {
        let t = unsafe { GetLocalTime() };
        let name = f!("Снимок экрана {}-{:02}-{:02} {:02}{:02}{:02}", "Screenshot {}-{:02}-{:02} {:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        Shot { id: NEXT.fetch_add(1, SeqCst) + 1, size, name, raw, file: path.is_some(), path, temp: None, both: false, at: Instant::now(), sum }
    }

    /// Пришедшее другим путём это тот же самый снимок, и та же картинка следом тоже.
    fn same(&self, size: (u32, u32), sum: u64, file: bool, at: Instant) -> bool {
        self.size == size && at.saturating_duration_since(self.at) < SAME && (self.sum == sum || self.file != file && !self.both)
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        match &self.raw {
            Some(r) => Some(r.own.clone()),
            None => std::fs::read(self.path.as_ref()?).ok(),
        }
    }
}

/// Чьи картинки в буфере считаем снимком: «Ножниц» и самой Windows. По PrtScn хозяина у буфера нет или он системный.
/// `left`: в буфере то, что закрытый редактор оставил после себя. Хозяина у него тоже нет, но это не снимок.
pub fn ours(owner: Option<&str>, left: bool) -> bool {
    owner.map_or(!left, |n| ["snippingtool.exe", "screenclippinghost.exe", "csrss.exe", "winlogon.exe", "dwm.exe"].contains(&n))
}

/// Есть ли смысл показывать: в игре на весь экран островка не видно, и снимок не трогаем.
pub fn ready() -> bool {
    !(crate::HIDDEN.load(Relaxed) || sys::fullscreen())
}

/// Снимок положили в буфер: файл PNG или BMP. Зовёт поток `clips`.
pub fn pasted(file: Vec<u8>) {
    let Ok((pic, w, h)) = (unsafe { view(&file) }) else { return };
    let sum = sum(&pic);
    let mut now = NOW.lock().unwrap();
    // выключить могли, пока разбирали
    if !ON.load(SeqCst) {
        return;
    }
    // файл главнее, и он уже здесь
    if let Some(s) = now.as_mut().filter(|s| s.same((w, h), sum, false, Instant::now())) {
        s.both |= s.file;
        return;
    }
    show(&mut now, Shot::new((w, h), sum, Some(Raw::new(file)), None), pic);
}

/// Снимок лёг в папку файлом.
fn saved(path: PathBuf, file: &[u8]) {
    let Ok((pic, w, h)) = (unsafe { view(file) }) else { return };
    let sum = sum(&pic);
    let mut now = NOW.lock().unwrap();
    if !ON.load(SeqCst) {
        return;
    }
    if let Some(s) = now.as_mut().filter(|s| s.same((w, h), sum, true, Instant::now())) {
        // картинка в памяти больше не нужна: она на диске
        (s.both, s.raw) = (s.both || !s.file, None);
        isle::tell(json!({"t": "shot", "id": s.id, "path": path}));
        s.path = Some(path);
        return;
    }
    show(&mut now, Shot::new((w, h), sum, None, Some(path)), pic);
}

fn show(now: &mut Option<Shot>, s: Shot, pic: Pic) {
    isle::pics(vec![(format!("shot:{}", s.id), pic)]);
    isle::tell(json!({"t": "shot", "id": s.id, "w": s.size.0, "h": s.size.1, "path": s.path, "read": reads()}));
    *now = Some(s);
}

// ---------- просьбы карточки ----------

/// `gone`: карточка ушла. `warm`: картинку взяли мышью, скоро понадобится файл. Остальное кнопки карточки.
pub fn asked(v: &Value, proxy: &EventLoopProxy<Msg>) {
    let (id, what) = (v["id"].as_u64().unwrap_or(0), v["do"].as_str().unwrap_or("").to_string());
    let mut now = NOW.lock().unwrap();
    let Some(s) = now.as_mut().filter(|s| s.id == id) else { return };
    if what == "gone" {
        s.raw = None;
        return;
    }
    let (s, proxy) = (s.clone(), proxy.clone());
    let _ = std::thread::Builder::new().name("shots work".into()).spawn(move || {
        // программу по умолчанию открывает оболочка: ей нужен поток попроще
        let _ = unsafe { CoInitializeEx(None, if what == "open" { COINIT_APARTMENTTHREADED } else { COINIT_MULTITHREADED }) };
        if !work(&s, &what, &proxy) {
            isle::tell(json!({"t": "shot", "id": s.id, "fail": what}));
        }
    });
}

fn work(s: &Shot, what: &str, proxy: &EventLoopProxy<Msg>) -> bool {
    let said = |p: PathBuf| isle::tell(json!({"t": "shot", "id": s.id, "path": p, "did": what}));
    match what {
        "warm" => s.raw.as_ref().is_none_or(|r| r.png().is_some()),
        // перетаскивание ведёт главный поток, как и с «Полки»
        "drag" => file(s).is_some_and(|p| proxy.send_event(Msg::Ipc(json!({"t": "shelf", "do": "drag", "paths": [p]}))).is_ok()),
        "open" => file(s).map(|p| sys::open(&p.to_string_lossy())).is_some(),
        "save" | "shelf" => keep(s).map(said).is_some(),
        "text" => match s.bytes().and_then(|b| read(&b).ok()) {
            Some(t) if t.is_empty() => {
                isle::tell(json!({"t": "shot", "id": s.id, "words": 0}));
                true
            }
            Some(t) => {
                *TEXT.lock().unwrap() = (s.id, count(&t));
                // буфером занимается один поток: `clips`
                clips::asked(&json!({"do": "text", "id": s.id, "text": t}));
                true
            }
            None => false,
        },
        _ => true,
    }
}

/// Сколько слов сейчас кладём в буфер и с какого снимка.
static TEXT: Mutex<(u64, usize)> = Mutex::new((0, 0));

/// Слова легли в буфер. `ok` нет: его держит другая программа.
pub fn copied(id: u64, ok: bool) {
    let (own, n) = *TEXT.lock().unwrap();
    isle::tell(if ok && own == id { json!({"t": "shot", "id": id, "words": n}) } else { json!({"t": "shot", "id": id, "fail": "busy"}) });
}

fn count(t: &str) -> usize {
    t.split_whitespace().filter(|w| w.contains(char::is_alphanumeric)).count()
}

/// Файл снимка: сохранённый, а если его нет, временный, созданный только теперь.
fn file(s: &Shot) -> Option<PathBuf> {
    if let Some(p) = [&s.path, &s.temp].into_iter().flatten().find(|p| p.exists()) {
        return Some(p.clone());
    }
    let png = s.raw.as_ref()?.png()?;
    let to = files::spare(SPARE).ok()?.join(format!("{}.png", s.name));
    std::fs::write(&to, png).ok()?;
    note(s.id, |n| n.temp = Some(to.clone()));
    Some(to)
}

/// Сохранить в папку снимков, ничего не затирая. Уже там: он и есть.
fn keep(s: &Shot) -> Option<PathBuf> {
    if let Some(p) = s.path.as_ref().filter(|p| p.exists()) {
        return Some(p.clone());
    }
    let to = put(&folder()?, &s.name, s.raw.as_ref()?.png()?)?;
    note(s.id, |n| n.path = Some(to.clone()));
    Some(to)
}

fn put(dir: &Path, name: &str, png: &[u8]) -> Option<PathBuf> {
    use std::io::{ErrorKind, Write};
    std::fs::create_dir_all(dir).ok()?;
    for n in 1..1000 {
        let to = dir.join(if n == 1 { format!("{name}.png") } else { format!("{name} ({n}).png") });
        // раньше самого файла: Windows расскажет о нём сразу
        *OWN.lock().unwrap() = Some(to.clone());
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut f) => {
                if f.write_all(png).is_ok() {
                    return Some(to);
                }
                drop(f);
                let _ = std::fs::remove_file(&to);
                return None;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
    }
    None
}

fn note(id: u64, f: impl FnOnce(&mut Shot)) {
    if let Some(s) = NOW.lock().unwrap().as_mut().filter(|s| s.id == id) {
        f(s);
    }
}

// ---------- папка ----------

#[cfg(not(any(debug_assertions, test)))]
fn folder() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Screenshots};
    // до первого Win + PrtScn папки нет: Windows создаст её там же
    crate::start::folder(&FOLDERID_Screenshots).or_else(|| crate::start::folder(&FOLDERID_Pictures).map(|p| p.join("Screenshots")))
}

#[cfg(any(debug_assertions, test))]
fn folder() -> Option<PathBuf> {
    std::env::var_os("OSTROVOK_SHOTS").map(PathBuf::from)
}

/// Сама служба: спит, пока в папке ничего не меняется.
fn watch() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    files::sweep(SPARE);
    let mut late = false;
    while ON.load(SeqCst) {
        // место спрашиваем каждый раз: папку могли перенести
        let Some(dir) = folder() else { return };
        match Watch::open(&dir) {
            Ok(w) => {
                let since = Instant::now();
                follow(&dir, w, late);
                if ON.load(SeqCst) {
                    unsafe { WaitForSingleObject(bell(), rest(since.elapsed())) };
                }
            }
            Err(_) => wait(dir.parent()),
        }
        // папка появилась вместе с первым снимком: его мы проспали
        late = true;
    }
}

/// Бывает сетевая папка, которая открывается, а о переменах говорить отказывается: без паузы мы спрашивали бы её без конца.
/// `lived`: сколько за ней удалось проследить. Пауза длиннее `FRESH`, чтобы не показать один снимок дважды.
fn rest(lived: Duration) -> u32 {
    if lived < FRESH { 2 * FRESH.as_millis() as u32 } else { 0 }
}

/// Папки ещё нет: ждём, пока она появится в родительской. Нет и той: ждём, пока нас не выключат.
fn wait(up: Option<&Path>) {
    unsafe {
        let h = up.and_then(|p| FindFirstChangeNotificationW(&HSTRING::from(p.as_os_str()), false, FILE_NOTIFY_CHANGE_DIR_NAME).ok());
        if let Some(h) = h {
            WaitForMultipleObjects(&[bell(), h], false, INFINITE);
            let _ = FindCloseChangeNotification(h);
        } else {
            WaitForSingleObject(bell(), INFINITE);
        }
    }
}

/// Вернётся, когда папки не станет или когда нас выключат.
fn follow(dir: &Path, mut w: Watch, late: bool) {
    if late {
        newest(dir).into_iter().for_each(|p| look(&p));
    }
    while ON.load(SeqCst) {
        unsafe { WaitForMultipleObjects(&[bell(), w.bell], false, INFINITE) };
        if !ON.load(SeqCst) {
            return;
        }
        // позвали зря: Windows ещё ничего не сказала
        if unsafe { WaitForSingleObject(w.bell, 0) } != WAIT_OBJECT_0 {
            continue;
        }
        let Ok(news) = w.read() else { return };
        // пачкой снимки не делают: показываем последний
        let last = if news.is_empty() { newest(dir) } else { made(news).map(|n| dir.join(n)) };
        last.into_iter().for_each(|p| look(&p));
    }
}

/// Последний новый PNG среди перемен.
fn made(news: Vec<News>) -> Option<String> {
    news.into_iter().rev().find_map(|n| match n {
        News::Made(n) | News::Renamed(_, n) => Some(n).filter(|n| png(n)),
        News::Gone(_) => None,
    })
}

fn png(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("png"))
}

fn newest(dir: &Path) -> Option<PathBuf> {
    let all = std::fs::read_dir(dir).ok()?.flatten().filter(|f| png(&f.file_name().to_string_lossy()));
    all.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).max_by_key(|f| f.0).map(|f| f.1)
}

/// Появился файл. Его ещё пишут, поэтому ждём, пока отпустят, но недолго.
fn look(path: &Path) {
    if OWN.lock().unwrap().as_deref() == Some(path) || !ready() {
        return;
    }
    for _ in 0..30 {
        // принесённое не показываем: скопированный файл помнит своё время, а из облака его пришлось бы скачивать
        let Ok(m) = std::fs::metadata(path) else { return };
        let far = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
        if m.file_attributes() & far != 0 || !m.is_file() || m.len() > MOST as u64 || m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|e| e > FRESH)) {
            return;
        }
        let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(path);
        if let Some(b) = held.ok().and_then(|mut f| { let mut b = Vec::new(); std::io::Read::read_to_end(&mut f, &mut b).ok()?; Some(b) }).filter(|b| b.ends_with(END)) {
            return saved(path.into(), &b);
        }
        std::thread::sleep(Duration::from_millis(80));
        if !ON.load(SeqCst) {
            return;
        }
    }
}

/// Последний кусок любого PNG: он на месте, значит, файл дописали.
const END: &[u8] = b"IEND\xAE\x42\x60\x82";

// ---------- картинка ----------

/// Какую часть показываем: у слишком длинной только начало.
fn cut(w: u32, h: u32) -> (u32, u32) {
    let most = |v: u32, k: f32| (v as f32 * k).round().max(1.0) as u32;
    (w.min(most(h, LONG.0)), h.min(most(w, LONG.1)))
}

/// Уменьшенная для карточки и размер настоящей.
unsafe fn view(file: &[u8]) -> Result<(Pic, u32, u32)> {
    let make = clips::factory()?;
    let (frame, w, h) = clips::picture(&make, file, MOST)?;
    let (cw, ch) = cut(w, h);
    let part = make.CreateBitmapClipper()?;
    part.Initialize(&frame, &WICRect { X: 0, Y: 0, Width: cw as i32, Height: ch as i32 })?;
    let k = (VIEW.0 as f32 / cw as f32).min(VIEW.1 as f32 / ch as f32).min(1.0);
    let (px, tw, th) = points(&make, &part, (cw, ch), k, &GUID_WICPixelFormat32bppPBGRA)?;
    Ok((Arc::new((px, tw, th)), w, h))
}

unsafe fn points(make: &IWICImagingFactory, from: &IWICBitmapSource, (w, h): (u32, u32), k: f32, kind: &windows::core::GUID) -> Result<(Vec<u8>, u32, u32)> {
    let to = |v: u32| ((v as f32 * k).round() as u32).max(1);
    let (tw, th) = (to(w), to(h));
    let size = make.CreateBitmapScaler()?;
    size.Initialize(from, tw, th, WICBitmapInterpolationModeFant)?;
    let same = WICConvertBitmapSource(kind, &size)?;
    let mut px = vec![0u8; tw as usize * th as usize * 4];
    same.CopyPixels(std::ptr::null(), tw * 4, &mut px)?;
    Ok((px, tw, th))
}

unsafe fn squeeze(file: &[u8]) -> Result<Vec<u8>> {
    let make = clips::factory()?;
    let (frame, w, h) = clips::picture(&make, file, MOST)?;
    clips::press(&make, &frame, w, h)
}

// ---------- текст ----------

/// Умеет ли эта Windows читать хоть на одном из языков человека. «Да» помним, «нет» переспрашиваем: язык могли добавить.
fn reads() -> bool {
    static YES: AtomicBool = AtomicBool::new(false);
    if !YES.load(Relaxed) {
        YES.store(OcrEngine::TryCreateFromUserProfileLanguages().is_ok(), Relaxed);
    }
    YES.load(Relaxed)
}

/// Во сколько раз изменить картинку перед чтением. Мелкие буквы крупнее читаются заметно лучше, а больше предела Windows не берёт.
fn zoom(w: u32, h: u32, most: u32) -> f32 {
    let long = w.max(h).max(1) as f32;
    (most as f32 / long).min(if long <= 1300.0 { 2.0 } else { 1.0 })
}

/// Слово и где оно на картинке: левый край, верх, ширина, высота.
#[derive(Clone)]
struct Word(String, [f32; 4]);

/// Текст со снимка, строка в строку. Читает сама Windows, на этом компьютере. Пустой: текста нет.
fn read(file: &[u8]) -> Result<String> {
    let (px, w, h) = unsafe {
        let make = clips::factory()?;
        let (frame, w, h) = clips::picture(&make, file, MOST)?;
        points(&make, &frame, (w, h), zoom(w, h, OcrEngine::MaxImageDimension()?), &GUID_WICPixelFormat32bppBGRA)?
    };
    let pic = SoftwareBitmap::CreateCopyFromBuffer(&CryptographicBuffer::CreateFromByteArray(&px)?, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
    drop(px);
    // Windows сама берёт только первый язык человека. Английский на русском снимке видит «Bapeqa» вместо «Встреча»,
    // а русский латиницу понимает, хотя и путает: читаем обоими и складываем
    let latin = |l: &Language| l.Script().is_ok_and(|s| s == "Latn");
    let first = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let plain = latin(&first.RecognizerLanguage()?);
    let other = OcrEngine::AvailableRecognizerLanguages()?.into_iter().find(|l| latin(l) != plain).and_then(|l| OcrEngine::TryCreateFromLanguage(&l).ok());
    let one = words(&first, &pic)?;
    Ok(match other.map(|o| words(&o, &pic)).transpose()? {
        Some(two) if plain => blend(two, &one),
        Some(two) => blend(one, &two),
        None => blend(one, &[]),
    })
}

fn words(eye: &OcrEngine, pic: &SoftwareBitmap) -> Result<Vec<Vec<Word>>> {
    let one = |w: windows::Media::Ocr::OcrWord| {
        let a = w.BoundingRect().ok()?;
        Some(Word(w.Text().ok()?.to_string_lossy(), [a.X, a.Y, a.Width, a.Height]))
    };
    Ok(eye.RecognizeAsync(pic)?.join()?.Lines()?.into_iter().filter_map(|l| Some(l.Words().ok()?.into_iter().filter_map(one).collect())).filter(|l: &Vec<Word>| !l.is_empty()).collect())
}

#[derive(PartialEq, Clone, Copy)]
enum Script {
    /// Своё: есть буква, которой в латинице не с чем спутать.
    Own,
    Latin,
    /// Непонятно: одни двойники вроде «сот» и com, числа, знаки.
    Either,
}

fn script(w: &str) -> Script {
    let twin = |c: char| "абвекмнорстухАВЕКМНОРСТУХ".contains(c);
    let all: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
    match () {
        _ if all.iter().any(|c| *c > '\u{24f}' && !twin(*c)) => Script::Own,
        _ if all.is_empty() || all.iter().any(|c| twin(*c)) => Script::Either,
        _ => Script::Latin,
    }
}

/// Складывает прочитанное дважды: `own` своим языком человека, `latin` латиницей.
/// Строка без единого своего слова целиком из `latin`, в остальных оттуда только сами латинские слова.
fn blend(own: Vec<Vec<Word>>, latin: &[Vec<Word>]) -> String {
    let many = |l: &[Word], s: Script| l.iter().filter(|w| script(&w.0) == s).count();
    let all = |s: Script| own.iter().map(|l| many(l, s)).sum::<usize>();
    let ours = all(Script::Own) >= all(Script::Latin);
    // насколько отрезки накрывают друг друга, в долях длинного
    let over = |a: (f32, f32), b: (f32, f32)| ((a.0 + a.1).min(b.0 + b.1) - a.0.max(b.0)) / a.1.max(b.1).max(1.0);
    let same = |a: &Word, b: &Word| over((a.1[0], a.1[2]), (b.1[0], b.1[2])).min(over((a.1[1], a.1[3]), (b.1[1], b.1[3])));
    let join = |l: &[Word]| l.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ");
    let long = |l: &[Word]| {
        let (a, b) = (&l[0].1, &l[l.len() - 1].1);
        let top = l.iter().map(|w| w.1[1]).fold(f32::MAX, f32::min);
        Word(String::new(), [a[0], top, b[0] + b[2] - a[0], l.iter().map(|w| w.1[1] + w.1[3]).fold(0.0, f32::max) - top])
    };
    let lines = own.iter().map(|l| {
        let (mine, its) = (many(l, Script::Own), many(l, Script::Latin));
        if mine == 0 && (its > 0 || !ours) {
            let place = long(l);
            return join(latin.iter().find(|o| same(&place, &long(o)) > 0.6).unwrap_or(l));
        }
        let pick = |w: &Word| if script(&w.0) == Script::Latin { latin.iter().flatten().find(|o| same(w, o) > 0.7).unwrap_or(w).clone() } else { w.clone() };
        join(&l.iter().map(pick).collect::<Vec<_>>())
    });
    lines.collect::<Vec<_>>().join("\r\n")
}

/// Проверке буфера на своей станции: включить без потоков и посмотреть, каким снимок пришёл.
#[cfg(test)]
pub fn probe(on: bool) -> Option<(u64, (u32, u32), bool)> {
    ON.store(on, SeqCst);
    NOW.lock().unwrap().as_ref().map(|s| (s.id, s.size, s.raw.as_ref().is_some_and(|r| r.png().is_some())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::*;

    /// Временная папка теста.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("ostrovok-shots-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Файл BMP, каким снимок приходит из буфера. Слова рисуем сами, в памяти: экран никто не снимает.
    fn drawn(w: i32, h: i32, ink: u32, paper: u32, tall: i32, words: &str) -> Vec<u8> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut px = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut px, None, 0).unwrap();
            SelectObject(dc, bmp.into());
            let mut all = RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(dc, &all, CreateSolidBrush(COLORREF(paper)));
            let font = CreateFontW(-tall, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, windows::core::w!("Segoe UI"));
            SelectObject(dc, font.into());
            SetTextColor(dc, COLORREF(ink));
            SetBkMode(dc, TRANSPARENT);
            (all.left, all.top) = (12, 10);
            // пустой строки сама Windows не переживает
            if !words.is_empty() {
                DrawTextW(dc, &mut words.encode_utf16().collect::<Vec<_>>(), &mut all, DT_LEFT | DT_TOP);
            }
            let _ = GdiFlush();
            let body = std::slice::from_raw_parts(px as *const u8, (w * h * 4) as usize);
            let mut out = b"BM".to_vec();
            out.extend((54 + body.len() as u32).to_le_bytes());
            out.extend([0, 0, 0, 0, 54, 0, 0, 0]);
            out.extend_from_slice(std::slice::from_raw_parts(&head as *const _ as *const u8, 40));
            out.extend_from_slice(body);
            out
        }
    }

    #[test]
    fn whose() {
        assert!(ours(None, false) && ours(Some("snippingtool.exe"), true) && ours(Some("screenclippinghost.exe"), false));
        assert!(!ours(None, true), "осталось от закрытого редактора");
        // хозяин был, но уже закрылся: чей он, не знаем, и снимком не считаем
        assert!(!["", "chrome.exe", "mspaint.exe", "svchost.exe", "rdpclip.exe"].iter().any(|n| ours(Some(n), false)));
    }

    /// Буфер и папка вместе дают один снимок, два снимка подряд остаются двумя.
    #[test]
    fn twins() {
        let sized = |size, file: bool| Shot::new(size, 7, None, file.then(|| PathBuf::from("а.png")));
        let mut s = sized((1920, 1080), false);
        let at = |ms| s.at + Duration::from_millis(ms);
        let (soon, late) = (at(900), at(5200));
        assert!(s.same((1920, 1080), 8, true, soon));
        assert!(!s.same((1920, 1080), 8, false, soon), "другая картинка через буфер: новый снимок");
        assert!(s.same((1920, 1080), 7, false, soon), "положили дважды");
        assert!(!s.same((1920, 1079), 7, true, soon) && !s.same((1920, 1080), 7, true, late) && !s.same((1920, 1080), 7, false, late));
        s.both = true;
        assert!(!s.same((1920, 1080), 8, true, soon) && s.same((1920, 1080), 7, true, soon), "пара у снимка одна");
        let f = sized((800, 600), true);
        assert!(f.same((800, 600), 8, false, f.at) && f.name.starts_with("Снимок экрана 2") && !f.name.contains(':'));
    }

    #[test]
    fn news() {
        let made = |l: &[News]| super::made(l.to_vec());
        let name = |s: &str| s.to_string();
        assert_eq!(made(&[News::Made(name("а.png")), News::Made(name("б.PNG")), News::Made(name("в.jpg")), News::Gone(name("г.png"))]).as_deref(), Some("б.PNG"));
        assert_eq!(made(&[News::Renamed(name("а.tmp"), name("а.png"))]).as_deref(), Some("а.png"));
        assert_eq!(made(&[News::Made(name("png")), News::Renamed(name("а.png"), name("а.old"))]), None);
    }

    #[test]
    fn resting() {
        assert!(rest(Duration::ZERO) > FRESH.as_millis() as u32 && rest(Duration::from_secs(3600)) == 0);
    }

    #[test]
    fn shapes() {
        assert_eq!([cut(1920, 1080), cut(3000, 100), cut(100, 3000), cut(1, 1)], [(1920, 1080), (500, 100), (100, 300), (1, 1)]);
        assert_eq!([zoom(400, 200, 10000), zoom(1920, 1080, 10000), zoom(3840, 2160, 2600), zoom(1200, 700, 2000)], [2.0, 1.0, 2600.0 / 3840.0, 2000.0 / 1200.0]);
        assert_eq!([count(""), count(" один  два\r\nтри "), count("а - б • 7")], [0, 3, 3]);
    }

    /// Сырая картинка: уменьшили для карточки, сжали в PNG один раз, сохранили, ничего не затёрли.
    #[test]
    fn keeping() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let raw = Raw::new(drawn(1600, 900, 0, 0xffffff, 20, "проба"));
        let (pic, w, h) = unsafe { view(&raw.own) }.unwrap();
        assert_eq!((w, h, pic.1, pic.2, pic.0.len()), (1600, 900, 520, 293, 520 * 293 * 4));
        assert!(pic.0.chunks_exact(4).all(|p| p[3] == 255), "нулевая прозрачность снимка не прячет");
        let png = raw.png().unwrap();
        assert!(png.starts_with(b"\x89PNG") && png.ends_with(END) && std::ptr::eq(png, raw.png().unwrap()));
        let d = Dir::new("keep");
        let own = d.0.join("новая");
        let all: Vec<_> = (0..3).map(|_| put(&own, "Снимок", png).unwrap()).collect();
        assert_eq!(all, ["Снимок.png", "Снимок (2).png", "Снимок (3).png"].map(|n| own.join(n)));
        assert!(all.iter().all(|f| std::fs::read(f).unwrap() == png) && *OWN.lock().unwrap() == Some(all[2].clone()));
        assert!(put(Path::new("Z:\\нет\\такого"), "а", png).is_none());
        // испорченное не роняет
        assert!(unsafe { view(b"BM") }.is_err() && unsafe { view(&png[..40]) }.is_err() && read(&[]).is_err());
        assert!(Raw::new(vec![1, 2, 3]).png().is_none());
    }

    /// Папки ещё нет, появилась вместе с первым снимком, потом следующие. Старое и принесённое не показываем.
    #[test]
    fn folder_news() {
        let d = Dir::new("watch");
        let dir = d.0.join("Снимки");
        let up = d.0.clone();
        let waiting = std::thread::spawn(move || wait(Some(&up)));
        std::thread::sleep(Duration::from_millis(80));
        std::fs::create_dir(&dir).unwrap();
        waiting.join().unwrap();
        std::fs::write(dir.join("а.png"), b"1").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("б.png"), b"2").unwrap();
        std::fs::write(dir.join("в.txt"), b"3").unwrap();
        assert_eq!(newest(&dir), Some(dir.join("б.png")));
        let mut w = Watch::open(&dir).unwrap();
        std::fs::write(dir.join("г.tmp"), b"4").unwrap();
        std::fs::rename(dir.join("г.tmp"), dir.join("г.png")).unwrap();
        unsafe { WaitForSingleObject(w.bell, 3000) };
        std::thread::sleep(Duration::from_millis(60));
        let mut all = w.read().unwrap();
        while unsafe { WaitForSingleObject(w.bell, 100) } == WAIT_OBJECT_0 {
            all.extend(w.read().unwrap());
        }
        assert_eq!(made(all).as_deref(), Some("г.png"));
    }

    /// Прочитали дважды: русское из одного чтения, английское из другого.
    #[test]
    fn blending() {
        let line = |y: usize, t: &str| {
            let mut x = 0.0;
            t.split(' ').map(|w| { let long = w.chars().count() as f32 * 8.0; x += long + 6.0; Word(w.into(), [x - long - 6.0, y as f32 * 30.0, long, 14.0]) }).collect::<Vec<_>>()
        };
        let page = |l: &[&str]| l.iter().enumerate().map(|(n, t)| line(n, t)).collect::<Vec<_>>();
        let both = |own: &[&str], latin: &[&str]| blend(page(own), &page(latin));
        assert_eq!(both(&["Встреча в четверг", "0rder 48 call те баск"], &["Bapeqa B geTBepr", "Order 48 call me back"]), "Встреча в четверг\r\nOrder 48 call me back");
        assert_eq!(both(&["Нажать 0pen и там"], &["HaxaTb Open M TaM"]), "Нажать Open и там");
        // сплошные двойники: как во всём остальном тексте
        assert_eq!(both(&["там нет", "Дом"], &["TaM HeT", "JloM"]), "там нет\r\nДом");
        assert_eq!(both(&["те", "call back"], &["me", "call back"]), "me\r\ncall back");
        assert_eq!(both(&["Window 7"], &[]), "Window 7");
        assert_eq!(both(&[], &["Window"]), "");
    }

    /// Текст читает сама Windows. На компьютере без единого языка проверять нечего.
    #[test]
    fn reading() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if !reads() {
            return;
        }
        let plain = |t: &str| t.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
        for (ink, paper, tall) in [(0, 0xffffff, 16), (0xe8e8e8, 0x202020, 13)] {
            let t = read(&drawn(520, 90, ink, paper, tall, "Window 2026 opens\r\nOrder 4815 done")).unwrap();
            assert_eq!(plain(&t), "window 2026 opens order 4815 done", "{tall}");
            assert_eq!((t.lines().count(), count(&t)), (2, 6));
        }
        if OcrEngine::AvailableRecognizerLanguages().unwrap().into_iter().any(|l| l.LanguageTag().unwrap().to_string_lossy().starts_with("ru")) {
            let t = read(&drawn(700, 90, 0xdddddd, 0x1a1a1a, 14, "Встреча в четверг, 14:30\r\nWindow 2026 opens")).unwrap();
            assert_eq!(plain(&t), "встреча в четверг, 14:30 window 2026 opens");
        }
        assert_eq!(read(&drawn(300, 200, 0, 0x808080, 16, "")).unwrap(), "");
        // крошечная и огромная картинки Windows не смущают
        assert!(read(&drawn(9, 7, 0, 0xffffff, 16, "")).is_ok());
        assert!(read(&drawn(9000, 60, 0, 0xffffff, 30, "Window")).is_ok());
    }
}
