//! Окно проводника без веб-страницы. Живёт в отдельном процессе (`ostrovok.exe --files`), поэтому закрытое не
//! занимает ничего, а сбой не задевает островок. Рисует `draw.rs`, за файлы отвечает `crate::files`: просьбы и ответы
//! те же, что были у страницы. Кадры рисуются, только пока что-то движется.
mod draw;
#[cfg(test)]
mod film;
pub mod window;

use crate::field::{self, Field};
use crate::lang::point;
use crate::files;
use crate::paint::{r, Glide, Paint, R};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
pub use window::{ask, here, run};

const SIDE: f32 = 196.0;
const TOP: f32 = 52.0;
const FOOT: f32 = 30.0;

// ---------- что показываем ----------

pub struct Item {
    p: String,
    n: String,
    low: String,
    dir: bool,
    f: u32,
    s: u64,
    t: u64,
    /// Ключ для сортировки по названию: по нему сравнивать в разы быстрее, чем просить Windows о каждой паре.
    key: Vec<u8>,
}

fn item(v: &Value, dir: &str) -> Option<Rc<Item>> {
    let (name, f) = (v[0].as_str()?, v[1].as_u64()? as u32);
    let (p, n) = if dir.is_empty() { (name.to_string(), base(name).to_string()) } else { (join(dir, name), name.to_string()) };
    Some(Rc::new(Item { low: n.to_lowercase(), key: sort_key(&n), dir: f & 1 != 0, f, s: v[2].as_u64()?, t: v[3].as_u64()?, p, n }))
}

/// Порядок как у людей: «файл 2» раньше «файл 10», большие и маленькие буквы равны.
fn sort_key(n: &str) -> Vec<u8> {
    use windows::Win32::Globalization::*;
    let wide: Vec<u16> = n.encode_utf16().collect();
    let how = LCMAP_SORTKEY | SORT_DIGITSASNUMBERS.0 | LINGUISTIC_IGNORECASE.0;
    let mut out = [0u8; 2100];
    // в ответе байты, хотя тип у буфера «буквы»
    let n = unsafe { LCMapStringEx(windows::core::w!("ru-RU"), how, &wide, Some(std::slice::from_raw_parts_mut(out.as_mut_ptr() as *mut u16, 1050)), None, None, windows::Win32::Foundation::LPARAM(0)) };
    if n > 0 { out[..(n as usize).min(out.len())].to_vec() } else { n_low(&wide) }
}

fn n_low(wide: &[u16]) -> Vec<u8> {
    wide.iter().flat_map(|c| c.to_be_bytes()).collect()
}

/// Место файла на экране. Каждое число доезжает до цели само, поэтому сортировка и смена вида перетекают.
#[derive(Clone)]
struct Spot {
    x: Glide,
    y: Glide,
    w: Glide,
    h: Glide,
    /// Размер значка и его место внутри.
    side: Glide,
    px: Glide,
    py: Glide,
    lit: Glide,
    born: Instant,
    wait: f32,
    /// Появился в уже открытой папке, а не вместе с ней.
    pop: bool,
    seen: u32,
}

#[derive(Default)]
struct Page {
    path: String,
    home: bool,
    all: Vec<Rc<Item>>,
    items: Vec<Rc<Item>>,
    recent: Vec<Rc<Item>>,
    scroll: Glide,
    to: f32,
    spots: HashMap<String, Spot>,
    gone: Vec<(Rc<Item>, Spot, Instant)>,
    grid: bool,
    /// Ищем: под названием показываем, где файл лежит.
    seek: bool,
    zip: Option<String>,
    turned: Option<Instant>,
    /// Первый показ уже был: дальше новые строки появляются по-другому.
    shown: bool,
    /// Когда показана главная: полоски дисков наполняются.
    born: Option<Instant>,
    void: Option<(String, Option<(String, Act)>)>,
    tall: f32,
}

struct Tab {
    id: u32,
    path: String,
    back: Vec<Step>,
    fwd: Vec<Step>,
    y: f32,
    pick: Option<String>,
    x: Glide,
    w: Glide,
    born: Instant,
}

#[derive(Clone)]
struct Step {
    path: String,
    y: f32,
    pick: Option<String>,
}

struct Drive {
    path: String,
    name: String,
    free: u64,
    all: u64,
    kind: u64,
}

/// Что запоминаем между запусками.
struct Keep {
    grid: bool,
    side: f32,
    by: u8,
    up: bool,
    hidden: bool,
    pins: Vec<String>,
    /// Место и размер окна.
    place: Option<[i32; 4]>,
    full: bool,
}

/// До 1.8.0 проводник был страницей и хранил закреплённые папки и вид у себя. Островок отдаёт их один раз.
pub fn adopt(v: &Value) {
    if keep_file().exists() {
        return;
    }
    let mut v = v.clone();
    v["by"] = match v["by"].as_str() { Some("t") => 1, Some("s") => 2, _ => 0 }.into();
    let _ = std::fs::create_dir_all(crate::sys::data_dir());
    if crate::sys::keep(&keep_file(), &v.to_string()).is_err() { crate::log::note("ошибка записи локальных данных"); }
}

fn keep_file() -> std::path::PathBuf {
    crate::sys::data_dir().join("files.json")
}

impl Keep {
    fn load() -> Keep {
        let v: Value = crate::sys::kept(&keep_file()).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let place: Vec<i32> = v["place"].as_array().into_iter().flatten().filter_map(|n| Some(n.as_i64()? as i32)).collect();
        Keep {
            grid: v["grid"] == true,
            side: v["side"].as_f64().unwrap_or(88.0).clamp(56.0, 200.0) as f32,
            by: v["by"].as_u64().unwrap_or(0).min(2) as u8,
            up: v["up"] != false,
            hidden: v["hidden"] == true,
            pins: v["pins"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect(),
            place: place.try_into().ok(),
            full: v["full"] == true,
        }
    }
    fn save(&self) {
        if crate::sys::keep(&keep_file(), &json!({"grid": self.grid, "side": self.side, "by": self.by, "up": self.up, "hidden": self.hidden, "pins": self.pins, "place": self.place, "full": self.full}).to_string()).is_err() { crate::log::note("ошибка записи локальных данных"); }
    }
}

// ---------- на что можно нажать ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Id {
    /// Пустое место поверх всего остального: нажатие только закрывает то, что открыто.
    Wall,
    Tab(u32),
    TabX(u32),
    Plus,
    Back,
    Fwd,
    Up,
    Path,
    Crumb(u8),
    Find,
    Mode,
    More,
    Side(u8),
    Row(u32),
    Head(u8),
    Tile(u16),
    Recent(u16),
    Menu(u8),
    Ours,
    Unzip,
    Void,
    Toast,
    Bar,
    Look,
    LookOpen,
    LookShut,
    Name,
}

struct Hit {
    a: R,
    id: Id,
    tip: String,
    /// Куда ведёт: сюда можно бросить файл или открыть это в новой вкладке.
    to: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Act {
    None,
    Open,
    Go(String),
    GoPick(String, String),
    Fresh(String),
    Reopen,
    Pin(String),
    Dock(String),
    Wall(String),
    Outside(String),
    OutsidePick(String),
    Info(String),
    Folder,
    File,
    Paste,
    Undo,
    Copy,
    Cut,
    Rename,
    Drop,
    View,
    Hidden,
    Terminal(String),
    Windows,
    Admin(String),
    With(String),
    Look,
    CopyPath,
    Sort(u8),
    Unzip(Option<String>),
    Ours,
    File_(String),
}

struct Row {
    text: String,
    key: &'static str,
    act: Act,
    bad: bool,
}

struct Menu {
    rows: Vec<Row>,
    x: f32,
    y: f32,
    born: Instant,
    shut: Option<Instant>,
    /// Выбранное клавишами.
    at: Option<usize>,
}

struct Toast {
    text: String,
    act: Option<(String, Act)>,
    born: Instant,
    until: Instant,
}

struct Look {
    item: Rc<Item>,
    from: R,
    born: Instant,
    shut: Option<Instant>,
    scroll: Glide,
    to: f32,
    tall: f32,
}

struct Press {
    x: f32,
    y: f32,
    id: Option<Id>,
    /// Что потянем, если мышь сдвинется.
    lift: bool,
    /// Рамка выделения: где началась (в координатах списка) и что было выбрано до неё.
    band: Option<(f32, f32, HashSet<String>)>,
    /// Нажали на выбранное: остальное снимем, только если это был просто щелчок.
    solo: Option<String>,
    on: bool,
    grab: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    List,
    Find,
    Path,
    Name,
}

/// Сделанное другой просьбой ждёт, пока появится в списке: выделим его там.
struct After {
    list: Vec<String>,
    edit: bool,
}

struct Over {
    paths: Vec<String>,
    own: bool,
    x: f32,
    y: f32,
    to: Option<String>,
    el: Option<Id>,
    copy: bool,
    since: Instant,
}

pub struct View {
    h: HWND,
    p: Option<Paint>,
    glass: bool,
    calm: bool,
    w: f32,
    tall: f32,
    scale: f32,
    out: files::Out,
    tabs: Vec<Tab>,
    on: usize,
    closed: Vec<String>,
    n: u32,
    strip: Glide,
    page: Page,
    old: Option<(Page, Instant, f32)>,
    came: Instant,
    /// Содержимое уже нарисовано: окно можно показывать.
    whole: bool,
    /// Видеокарта ещё просыпается.
    card: Option<std::sync::mpsc::Receiver<windows::core::Result<crate::paint::Card>>>,
    /// Для проверок: сколько прошло между кадрами и сколько занял сам кадр, мс.
    #[cfg(debug_assertions)]
    paces: Vec<(f32, f32, f32)>,
    turn: f32,
    /// В какую сторону едет новая страница.
    slide: f32,
    /// Рамка листает список: пересчитать выбранное.
    band_soon: bool,
    next: Option<String>,
    asked: Instant,
    id: u64,
    want: Option<String>,
    want_y: f32,
    places: Vec<(String, String)>,
    drives: Vec<Drive>,
    keep: Keep,
    find: Field,
    typed: String,
    find_at: Option<Instant>,
    find_id: u64,
    busy: bool,
    full: bool,
    deep: Vec<Rc<Item>>,
    path: Field,
    name: Field,
    edit: Option<Rc<Item>>,
    focus: Focus,
    find_w: Glide,
    sel: HashSet<String>,
    at: Option<String>,
    from: Option<String>,
    cut: HashSet<String>,
    after: Option<After>,
    wish: Option<Vec<String>>,
    hits: Vec<Hit>,
    hot: Option<Id>,
    hot_at: Instant,
    warm: HashMap<Id, Glide>,
    firm: HashMap<Id, Glide>,
    mouse: (f32, f32),
    press: Option<Press>,
    menu: Option<Menu>,
    toast: Option<Toast>,
    look: Option<Look>,
    over: Option<Over>,
    drop_k: Glide,
    drop_text: String,
    pics: HashMap<Pic, Shot>,
    samples: HashMap<String, String>,
    wants: Vec<Ask>,
    side_y: Glide,
    side_to: f32,
    side_tall: f32,
    bar_k: Glide,
    bar_at: Instant,
    sum: (String, String),
    weigh_at: Option<Instant>,
    weigh: String,
    weigh_id: u64,
    ours: Option<bool>,
    switch: Glide,
    last: Instant,
    live: bool,
    wake: Option<Instant>,
    /// Просьбы, которые крутят свой цикл сообщений: выполнять их можно, только когда окно ничем не занято.
    later: Vec<Later>,
}

enum Later {
    Drag(Vec<String>),
    Close,
    Title(String),
}

// ---------- картинки ----------

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Pic {
    /// Миниатюра самого файла.
    Thumb(String),
    /// Значок: у обычных файлов общий на весь вид.
    Icon(String),
    /// Она же на весь экран просмотра.
    Big(String),
    /// Начало текстового файла для просмотра.
    Text(String),
}

#[derive(Clone)]
pub struct Ask {
    pic: Pic,
    path: String,
    px: u32,
    t: u64,
}

enum Got {
    Px(Vec<u8>, u32, u32),
    Text(String),
    None,
}

/// Картинка на экране; старая видна, пока не готова новая.
struct Shot {
    bmp: Option<(windows::Win32::Graphics::Direct2D::ID2D1Bitmap1, u32, u32)>,
    text: Option<String>,
    px: u32,
    t: u64,
    born: Instant,
    used: u32,
    bad: bool,
}

type Done = (Ask, Got);

#[derive(Default)]
struct Works {
    queue: Mutex<(Vec<Ask>, Vec<(Pic, u32, u64)>)>,
    bell: Condvar,
    done: Mutex<Vec<Done>>,
}

static WORKS: OnceLock<Arc<Works>> = OnceLock::new();
/// Ответы из других потоков; окно забирает их само.
static INBOX: Mutex<VecDeque<Value>> = Mutex::new(VecDeque::new());

const PIC: &[&str] = &["jpg", "jpeg", "jfif", "png", "gif", "webp", "bmp", "avif", "heic", "heif", "tif", "tiff", "psd", "ai", "svg", "ico", "cr2", "nef", "arw", "dng", "mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "mpg", "mpeg", "pdf", "docx", "xlsx", "pptx", "mp3", "flac", "m4a", "epub"];
/// У каждого такого файла значок свой.
const OWN: &[&str] = &["exe", "lnk", "ico", "url", "cur", "msi", "scr", "appref-ms"];
const RUN: &[&str] = &["exe", "msi", "bat", "cmd", "lnk", "ps1", "msc"];
const ARC: &[&str] = &["zip", "7z", "rar", "tar", "tgz", "gz", "bz2", "xz", "zst"];

fn works(h: HWND) -> Arc<Works> {
    let h = h.0 as isize;
    WORKS.get_or_init(|| {
        let w = Arc::new(Works::default());
        for _ in 0..3 {
            let w = w.clone();
            std::thread::spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::Ole::OleInitialize(None);
                }
                loop {
                    let ask = {
                        let mut q = w.queue.lock().unwrap();
                        while q.0.is_empty() {
                            q = w.bell.wait(q).unwrap();
                        }
                        let a = q.0.remove(0);
                        q.1.push((a.pic.clone(), a.px, a.t));
                        a
                    };
                    let got = match &ask.pic {
                        Pic::Thumb(p) | Pic::Big(p) => files::pixels(p, ask.px as i32, true).map(|(b, w, h)| Got::Px(b, w, h)),
                        Pic::Icon(_) => files::pixels(&ask.path, ask.px as i32, false).map(|(b, w, h)| Got::Px(b, w, h)),
                        Pic::Text(p) => files::start_of(p).map(Got::Text),
                    };
                    w.queue.lock().unwrap().1.retain(|b| b.0 != ask.pic || b.1 != ask.px);
                    w.done.lock().unwrap().push((ask, got.unwrap_or(Got::None)));
                    window::ring(h);
                }
            });
        }
        w
    }).clone()
}

// ---------- слова ----------

fn base(p: &str) -> &str {
    let q = p.trim_end_matches('\\');
    match q.rsplit('\\').next() {
        Some(n) if !n.is_empty() => n,
        _ => p,
    }
}

fn ext(n: &str) -> String {
    n.rfind('.').filter(|i| *i > 0).map(|i| n[i + 1..].to_lowercase()).unwrap_or_default()
}

/// Папка выше; у диска это главная (пустая строка).
fn above(p: &str) -> String {
    let q = p.trim_end_matches('\\');
    let Some(i) = q.rfind('\\') else { return String::new() };
    let up = &q[..i];
    if up.starts_with("\\\\") && !up[2..].contains('\\') || up == "\\" {
        String::new()
    } else if i == 2 {
        q[..3].into()
    } else {
        up.into()
    }
}

fn join(d: &str, n: &str) -> String {
    format!("{}\\{n}", d.trim_end_matches('\\'))
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('\\').to_lowercase() == b.trim_end_matches('\\').to_lowercase()
}

/// Лежит ли `p` в `dir` или это она сама.
fn under(p: &str, dir: &str) -> bool {
    format!("{}\\", p.trim_end_matches('\\')).to_lowercase().starts_with(&format!("{}\\", dir.trim_end_matches('\\')).to_lowercase())
}

fn size(b: u64) -> String {
    let f = |k: u32, name: &str, n: usize| point(format!("{:.n$} {name}", b as f64 / (1u64 << k) as f64));
    match b {
        b if b >= 1 << 40 => f(40, t!("ТБ", "TB"), 1),
        b if b >= 1 << 30 => f(30, t!("ГБ", "GB"), 1),
        b if b >= 1 << 20 => f(20, t!("МБ", "MB"), if b < 10 << 20 { 1 } else { 0 }),
        b if b >= 1 << 10 => f(10, t!("КБ", "KB"), 0),
        b => f!("{b} Б", "{b} B"),
    }
}

fn many(n: usize, a: &str, b: &str, c: &str) -> String {
    format!("{n} {}", crate::lang::many(n, a, b, c))
}

fn things(n: usize) -> String {
    many(n, t!("объект", "item"), t!("объекта", "items"), t!("объектов", "items"))
}

const EN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,.";
const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю";

/// То же, набранное в другой раскладке: «ащещ» это «foto».
fn swap(t: &str) -> String {
    t.to_lowercase().chars().map(|c| {
        let of = |a: &str, b: &str| a.chars().position(|x| x == c).and_then(|i| b.chars().nth(i));
        of(RU, EN).or_else(|| of(EN, RU)).unwrap_or(c)
    }).collect()
}

fn place_name(k: &str) -> &'static str {
    match k {
        "desktop" => t!("Рабочий стол", "Desktop"),
        "downloads" => t!("Загрузки", "Downloads"),
        "documents" => t!("Документы", "Documents"),
        "pictures" => t!("Изображения", "Pictures"),
        "videos" => t!("Видео", "Videos"),
        "music" => t!("Музыка", "Music"),
        _ => t!("Моя папка", "My folder"),
    }
}

impl Drive {
    fn title(&self) -> String {
        let name = if !self.name.is_empty() { &self.name } else if self.kind == 2 { t!("Съёмный диск", "Removable drive") } else if self.kind == 4 { t!("Сетевой диск", "Network drive") } else { t!("Локальный диск", "Local disk") };
        format!("{name} ({})", &self.path[..2])
    }
}

impl View {
    fn new(h: HWND, w: f32, tall: f32, scale: f32, glass: bool, calm: bool, path: String, pick: Option<Vec<String>>) -> View {
        let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
        let (at, now) = (h.0 as isize, Instant::now());
        let out: files::Out = Arc::new(move |v| {
            INBOX.lock().unwrap().push_back(v);
            window::ring(at);
            true
        });
        let keep = Keep::load();
        let mut v = View {
            h, p: None, glass, calm, w, tall, scale, out, tabs: Vec::new(), on: 0, closed: Vec::new(), n: 0, strip: Glide::at(0.0), page: Page { home: true, ..Default::default() },
            old: None, came: now, whole: false, card: None, #[cfg(debug_assertions)] paces: Vec::new(), turn: 0.0, slide: 0.0, band_soon: false, next: None, asked: now, id, want: None, want_y: 0.0, places: Vec::new(), drives: Vec::new(), find: Field::default(), typed: String::new(),
            find_at: None, find_id: id, busy: false, full: false, deep: Vec::new(), path: Field::default(), name: Field::default(), edit: None, focus: Focus::List, find_w: Glide::at(200.0),
            sel: HashSet::new(), at: None, from: None, cut: HashSet::new(), after: None, wish: pick, hits: Vec::new(), hot: None, hot_at: now, warm: HashMap::new(), firm: HashMap::new(),
            mouse: (-1.0, -1.0), press: None, menu: None, toast: None, look: None, over: None, drop_k: Glide::at(0.0), drop_text: String::new(), pics: HashMap::new(), samples: HashMap::new(), wants: Vec::new(),
            side_y: Glide::at(0.0), side_to: 0.0, side_tall: 0.0, bar_k: Glide::at(0.0), bar_at: now, sum: Default::default(), weigh_at: None, weigh: String::new(), weigh_id: 1, ours: None, switch: Glide::at(0.0),
            last: now, live: true, wake: None, later: Vec::new(), keep,
        };
        v.tabs.push(Tab { id: 0, path: path.clone(), back: Vec::new(), fwd: Vec::new(), y: 0.0, pick: None, x: Glide::at(16.0), w: Glide::at(200.0), born: now });
        let (places, drives) = files::home();
        v.home_data(&places, &drives);
        v.go(&path, 0.0, false, None);
        v.native(json!({"do": "ours"}));
        v
    }

    /// Просьба к `files`: та же запись, что у страницы.
    fn native(&self, v: Value) {
        files::handle(&self.out, self.h.0 as isize, &v);
    }

    fn home_data(&mut self, places: &Value, drives: &Value) {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        self.places = places.as_array().into_iter().flatten().map(|p| (text(&p["k"]), text(&p["path"]))).collect();
        self.drives = drives.as_array().into_iter().flatten().map(|d| Drive { path: text(&d["path"]), name: text(&d["name"]), free: d["free"].as_u64().unwrap_or(0), all: d["all"].as_u64().unwrap_or(1).max(1), kind: d["kind"].as_u64().unwrap_or(3) }).collect();
    }

    fn called(&self, p: &str) -> String {
        if p.is_empty() {
            return t!("Главная", "Home").into();
        }
        if let Some(d) = self.drives.iter().find(|d| d.path == p) {
            return d.title();
        }
        match self.places.iter().find(|x| same(&x.1, p)) {
            Some((k, _)) => place_name(k).into(),
            None => base(p).into(),
        }
    }

    // ---------- куда идём ----------

    fn step(&self) -> Step {
        Step { path: self.page.path.clone(), y: self.page.to, pick: self.at.clone() }
    }

    fn go(&mut self, path: &str, dir: f32, push: bool, pick: Option<String>) {
        if push && path != self.page.path {
            let s = self.step();
            let t = &mut self.tabs[self.on];
            t.back.push(s);
            t.fwd.clear();
        }
        (self.turn, self.want, self.want_y) = (dir, pick, 0.0);
        self.next = Some(path.into());
        self.id += 1;
        self.asked = Instant::now();
        self.stop_find();
        self.shut_look();
        self.shut_menu();
        self.edit = None;
        self.focus = Focus::List;
        self.native(if path.is_empty() { json!({"do": "home", "id": self.id}) } else { json!({"do": "list", "path": path, "id": self.id}) });
        self.live = true;
    }

    fn back(&mut self) {
        self.stride(true);
    }

    fn stride(&mut self, back: bool) {
        let now = self.step();
        let t = &mut self.tabs[self.on];
        let (from, to) = if back { (&mut t.back, &mut t.fwd) } else { (&mut t.fwd, &mut t.back) };
        let Some(s) = from.pop() else { return };
        to.push(now);
        self.go(&s.path, if back { -1.0 } else { 1.0 }, false, s.pick);
        self.want_y = s.y;
    }

    fn up(&mut self) {
        if !self.page.path.is_empty() {
            let from = self.page.path.clone();
            self.go(&above(&from), -1.0, true, Some(from));
        }
    }

    /// Новая страница вместо прежней: прежняя уходит навстречу.
    fn turn_page(&mut self, new: Page) {
        let old = std::mem::replace(&mut self.page, new);
        let turn = std::mem::take(&mut self.turn);
        self.came = Instant::now();
        self.slide = turn;
        self.old = (turn != 0.0 && !self.calm).then_some((old, self.came, turn));
        self.next = None;
        self.sel.clear();
        (self.at, self.from) = (None, None);
        self.deep.clear();
        self.after = None;
        self.press = None;
        let path = self.page.path.clone();
        self.tabs[self.on].path = path.clone();
        self.later.push(Later::Title(if path.is_empty() { t!("Проводник", "Files").into() } else { self.called(&path) }));
        self.status();
        self.live = true;
    }

    // ---------- вкладки ----------

    fn stash(&mut self) {
        let path = self.next.clone().unwrap_or(self.page.path.clone());
        let (y, pick) = (self.page.to, self.at.clone());
        let t = &mut self.tabs[self.on];
        (t.path, t.y, t.pick) = (path, y, pick);
    }

    fn load(&mut self, i: usize, dir: f32) {
        self.on = i;
        let (path, y, pick) = (self.tabs[i].path.clone(), self.tabs[i].y, self.tabs[i].pick.clone());
        self.go(&path, dir, false, pick);
        self.want_y = y;
    }

    fn tab(&mut self, i: usize) {
        if i != self.on && i < self.tabs.len() {
            let dir = if i > self.on { 1.0 } else { -1.0 };
            self.stash();
            self.load(i, dir);
        }
    }

    fn fresh(&mut self, path: &str, quiet: bool) {
        self.stash();
        self.n += 1;
        let after = &self.tabs[self.on];
        let x = Glide::at(after.x.x + after.w.x + 4.0);
        self.tabs.insert(self.on + 1, Tab { id: self.n, path: path.into(), back: Vec::new(), fwd: Vec::new(), y: 0.0, pick: None, x, w: Glide::at(self.tabs[self.on].w.x), born: Instant::now() });
        if !quiet {
            self.load(self.on + 1, 1.0);
        }
        self.live = true;
    }

    fn drop_tab(&mut self, i: usize) {
        if self.tabs.len() < 2 {
            self.later.push(Later::Close);
            return;
        }
        if i == self.on {
            self.stash();
        }
        let t = self.tabs.remove(i);
        self.closed.push(t.path);
        if i == self.on {
            self.load(i.min(self.tabs.len() - 1), -1.0);
        } else if i < self.on {
            self.on -= 1;
        }
        self.live = true;
    }

    /// Папку открыли из Windows: такая вкладка уже есть, показываем её; пустая главная уступает место.
    fn called_in(&mut self, path: &str) {
        let now = self.next.clone().unwrap_or(self.page.path.clone());
        if let Some(i) = (0..self.tabs.len()).find(|i| same(if *i == self.on { &now } else { &self.tabs[*i].path }, path)) {
            return self.tab(i);
        }
        if now.is_empty() && self.tabs[self.on].back.is_empty() && self.typed.is_empty() {
            return self.go(path, 0.0, false, None);
        }
        self.fresh(path, false);
    }

    // ---------- список ----------

    fn words(&self) -> Vec<Vec<String>> {
        if self.typed.is_empty() {
            return Vec::new();
        }
        [self.typed.to_lowercase(), swap(&self.typed)].iter().map(|t| t.split_whitespace().map(String::from).collect()).collect()
    }

    fn refresh(&mut self) {
        let words = self.words();
        let hidden = self.keep.hidden;
        let mut l: Vec<_> = self.page.all.iter().filter(|i| (hidden || i.f & 2 == 0) && (words.is_empty() || words.iter().any(|w| w.iter().all(|x| i.low.contains(x))))).cloned().collect();
        let (by, up) = (self.keep.by, self.keep.up);
        l.sort_by(|a, b| {
            let name = || a.key.cmp(&b.key).then_with(|| a.n.cmp(&b.n));
            let (o, tail) = match by {
                0 => (name(), std::cmp::Ordering::Equal),
                1 => (a.t.cmp(&b.t), name()),
                _ => (a.s.cmp(&b.s), name()),
            };
            b.dir.cmp(&a.dir).then(if up { o } else { o.reverse() }).then(tail)
        });
        if !words.is_empty() {
            let have: HashSet<&str> = l.iter().map(|i| i.p.as_str()).collect();
            let more: Vec<_> = self.deep.iter().filter(|i| !have.contains(i.p.as_str()) && (hidden || i.f & 2 == 0)).cloned().collect();
            l.extend(more);
        }
        let live: HashSet<&str> = l.iter().map(|i| i.p.as_str()).collect();
        self.sel.retain(|p| live.contains(p.as_str()));
        self.at = self.at.take().filter(|p| live.contains(p.as_str()));
        // исчезнувшее с экрана тает на своём месте
        if self.page.shown && !self.calm {
            let was: HashMap<&str, &Rc<Item>> = self.page.items.iter().map(|i| (i.p.as_str(), i)).collect();
            let lost: Vec<String> = self.page.spots.keys().filter(|p| !live.contains(p.as_str())).cloned().collect();
            let gone: Vec<_> = lost.iter().filter_map(|p| was.get(p.as_str()).map(|i| (*i).clone())).collect();
            for (p, i) in lost.iter().zip(gone) {
                if let Some(s) = self.page.spots.remove(p) {
                    self.page.gone.push((i, s, Instant::now()));
                }
            }
        }
        self.page.items = l;
        self.page.seek = !words.is_empty();
        self.page.void = (self.page.items.is_empty() && !(self.page.seek && self.busy)).then(|| {
            (if self.page.seek { t!("Ничего не нашлось", "Nothing found") } else if !self.page.all.is_empty() { t!("Здесь только скрытые файлы", "Only hidden files here") } else { t!("Папка пуста", "The folder is empty") }.to_string(), None)
        });
        self.status();
        self.live = true;
    }

    fn index(&self, p: Option<&str>) -> Option<usize> {
        p.and_then(|p| self.page.items.iter().position(|i| i.p == p))
    }

    fn chosen(&self) -> Vec<Rc<Item>> {
        self.page.items.iter().filter(|i| self.sel.contains(&i.p)).cloned().collect()
    }

    fn pick_one(&mut self, p: &str) -> bool {
        let Some(i) = self.page.items.iter().position(|i| i.p.eq_ignore_ascii_case(p) || same(&i.p, p)) else { return false };
        let p = self.page.items[i].p.clone();
        self.sel = HashSet::from([p.clone()]);
        (self.at, self.from) = (Some(p.clone()), Some(p));
        self.reveal(i);
        self.status();
        self.peek();
        true
    }

    fn range(&mut self, i: usize) {
        let a = self.index(self.from.as_deref()).unwrap_or(i);
        self.sel = self.page.items[a.min(i)..=a.max(i)].iter().map(|i| i.p.clone()).collect();
        self.at = Some(self.page.items[i].p.clone());
        self.reveal(i);
        self.status();
    }

    /// Прокрутить так, чтобы строка была видна целиком.
    fn reveal(&mut self, i: usize) {
        let g = self.measure(&self.page);
        let (y, tall) = (g.y(i), self.area().h - g.pad);
        if y < self.page.to {
            self.page.to = y;
        } else if y + g.h > self.page.to + tall {
            self.page.to = y + g.h - tall + 8.0;
        }
        self.live = true;
    }

    fn status(&mut self) {
        let s = self.chosen();
        let sum: u64 = s.iter().filter(|i| !i.dir).map(|i| i.s).sum();
        let count = if self.page.home { String::new() } else if self.page.seek {
            f!("{}нашлось: {}{}", "{}found: {}{}", if self.busy { t!("Ищу… ", "Searching… ") } else { "" }, self.page.items.len(), if self.full { t!(", показаны первые", ", showing the first ones") } else { "" })
        } else { things(self.page.items.len()) };
        self.sum = (count, if s.is_empty() { String::new() } else { f!("выбрано: {}{}", "selected: {}{}", s.len(), if sum > 0 { format!(", {}", size(sum)) } else { String::new() }) });
        // вес папки считаем, когда на ней остановились
        let one = if s.len() == 1 && s[0].dir && self.page.zip.is_none() { s[0].p.clone() } else { String::new() };
        if one != self.weigh {
            if !self.weigh.is_empty() {
                self.native(json!({"do": "weigh", "path": "", "id": 0}));
            }
            self.weigh_at = (!one.is_empty()).then(|| Instant::now() + Duration::from_millis(350));
            self.weigh = one;
        }
        self.live = true;
    }

    fn save(&mut self) {
        self.keep.save();
        self.live = true;
    }

    fn sort_by(&mut self, by: u8) {
        self.keep.up = if self.keep.by == by { !self.keep.up } else { by == 0 };
        self.keep.by = by;
        self.save();
        if !self.page.home {
            self.refresh();
        }
    }

    /// Список или плитки: значки перелетают на новые места.
    fn view(&mut self, grid: bool) {
        self.keep.grid = grid;
        self.save();
        if self.page.home || self.page.grid == grid {
            return;
        }
        let g = self.measure(&self.page);
        let top = (self.page.to / g.h) as usize * g.n;
        let at = self.index(self.at.as_deref()).unwrap_or(top.min(self.page.items.len().saturating_sub(1)));
        let was = self.page.scroll.x;
        self.page.grid = grid;
        self.page.turned = Some(Instant::now());
        let g = self.measure(&self.page);
        let y = g.y(at);
        let most = (g.tall - self.area().h).max(0.0);
        self.page.to = if y < was || y > was + self.area().h - g.h { (y - g.h).clamp(0.0, most) } else { was.min(most) };
        let by = self.page.to - was;
        self.page.scroll = Glide::at(self.page.to);
        for s in self.page.spots.values_mut() {
            s.y.x += by;
        }
    }

    // ---------- поиск ----------

    fn stop_find(&mut self) {
        if self.busy {
            self.native(json!({"do": "stop"}));
        }
        (self.busy, self.full, self.find_at) = (false, false, None);
        self.typed.clear();
        self.deep.clear();
        self.find.set("");
    }

    fn seek(&mut self) {
        let t = self.find.string().trim().to_string();
        if t == self.typed {
            return;
        }
        let was = std::mem::replace(&mut self.typed, t.clone());
        self.deep.clear();
        (self.full, self.find_at) = (false, None);
        if self.page.home && !t.is_empty() {
            self.turn = 1.0;
            let grid = self.keep.grid;
            self.turn_page(Page { grid, seek: true, ..Default::default() });
        }
        if t.is_empty() {
            self.busy = false;
            self.native(json!({"do": "stop"}));
            if self.page.path.is_empty() && !was.is_empty() {
                self.go("", -1.0, false, None);
                self.focus = Focus::Find;
                return;
            }
            return self.refresh();
        }
        self.busy = t.chars().count() > 1;
        self.native(json!({"do": "stop"}));
        self.page.to = 0.0;
        self.refresh();
        if self.busy {
            self.find_at = Some(Instant::now() + Duration::from_millis(220));
        }
    }

    // ---------- действия ----------

    fn need(&self) -> Vec<String> {
        self.chosen().iter().map(|i| i.p.clone()).collect()
    }

    fn say(&mut self, text: &str, act: Option<(&str, Act)>) {
        let now = Instant::now();
        let born = self.toast.as_ref().map_or(now, |t| if t.until > now { t.born } else { now });
        self.toast = Some(Toast { text: text.into(), born, until: now + Duration::from_millis(if act.is_some() { 7000 } else { 3200 }), act: act.map(|(n, a)| (n.to_string(), a)) });
        self.live = true;
    }

    /// Внутри архива ничего не меняем.
    fn sealed(&mut self) -> bool {
        if self.page.zip.is_some() {
            self.say(t!("Внутри архива менять нельзя", "An archive can’t be changed from inside"), Some((t!("Извлечь всё", "Extract all"), Act::Unzip(None))));
        }
        self.page.zip.is_some()
    }

    fn open(&mut self, l: &[Rc<Item>]) {
        if let [one] = l {
            if one.dir {
                return self.go(&one.p.clone(), 1.0, true, None);
            }
        }
        for i in l.iter().filter(|i| !i.dir).take(15) {
            self.native(json!({"do": "open", "path": i.p}));
        }
    }

    fn act(&mut self, a: Act) {
        self.live = true;
        let here = self.page.path.clone();
        let place = !here.is_empty() && !self.page.seek;
        match a {
            Act::None => {}
            Act::Open => {
                let l = self.chosen();
                self.open(&l);
            }
            Act::Go(p) => self.go(&p, 1.0, true, None),
            Act::GoPick(p, pick) => self.go(&p, 1.0, true, Some(pick)),
            Act::Fresh(p) => self.fresh(&p, false),
            Act::Reopen => {
                if let Some(p) = self.closed.pop() {
                    self.fresh(&p, false);
                }
            }
            Act::Pin(p) => {
                match self.keep.pins.iter().position(|x| *x == p) {
                    Some(i) => drop(self.keep.pins.remove(i)),
                    None => self.keep.pins.push(p),
                }
                self.save();
            }
            Act::Dock(p) => crate::folders::dock(&p),
            Act::Wall(p) => crate::folders::wall(&p),
            Act::Outside(p) => self.native(json!({"do": "windows", "path": p})),
            Act::OutsidePick(p) => self.native(json!({"do": "windows", "path": p, "select": true})),
            Act::Info(p) => self.native(json!({"do": "info", "path": p})),
            Act::Terminal(p) => self.native(json!({"do": "terminal", "path": p})),
            Act::Admin(p) => self.native(json!({"do": "admin", "path": p})),
            Act::With(p) => self.native(json!({"do": "with", "path": p})),
            Act::File_(p) => self.native(json!({"do": "open", "path": p})),
            Act::Undo => self.native(json!({"do": "undo"})),
            Act::Folder | Act::File if place && !self.sealed() => self.native(json!({"do": "new", "to": here, "file": a == Act::File})),
            Act::Paste if place && !self.sealed() => self.native(json!({"do": "paste", "to": here})),
            Act::Folder | Act::File | Act::Paste => {}
            Act::Copy | Act::Cut => {
                let (l, cut) = (self.need(), a == Act::Cut);
                if !l.is_empty() && !(cut && self.sealed()) {
                    self.cut = if cut { l.iter().cloned().collect() } else { HashSet::new() };
                    self.native(json!({"do": "copy", "paths": l, "cut": cut}));
                }
            }
            Act::Drop => {
                let l = self.need();
                if !l.is_empty() && !self.sealed() {
                    self.native(json!({"do": "delete", "paths": l}));
                }
            }
            Act::Rename => {
                let l = self.chosen();
                if let Some(i) = l.iter().find(|i| Some(&i.p) == self.at.as_ref()).or(l.first()).cloned() {
                    if !self.sealed() {
                        self.rename(i);
                    }
                }
            }
            Act::View => self.view(!self.keep.grid),
            Act::Hidden => {
                self.keep.hidden = !self.keep.hidden;
                self.save();
                if !self.page.home {
                    self.refresh();
                }
            }
            Act::Windows => {
                let l = self.chosen();
                let dirs: HashSet<String> = l.iter().map(|i| above(&i.p)).collect();
                if dirs.len() > 1 {
                    return self.say(t!("Меню Windows показывается для файлов из одной папки", "The Windows menu works for files in one folder"), None);
                }
                let dir = dirs.into_iter().next().unwrap_or(here);
                self.native(json!({"do": "menu", "paths": self.need(), "path": dir}));
            }
            Act::Look => self.look(),
            Act::CopyPath => {
                let l: Vec<u16> = self.need().join("\r\n").encode_utf16().collect();
                let ok = field::copy(&l);
                self.say(if ok { t!("Путь скопирован", "Path copied") } else { t!("Не получилось скопировать", "Couldn’t copy") }, None);
            }
            Act::Sort(b) => self.sort_by(b),
            Act::Unzip(p) => {
                if let Some(p) = p.or(self.page.zip.clone()) {
                    self.say(t!("Извлекаю…", "Extracting…"), None);
                    self.native(json!({"do": "extract", "path": p}));
                }
            }
            Act::Ours => self.native(json!({"do": "ours", "on": self.ours != Some(true)})),
        }
    }

    fn rename(&mut self, i: Rc<Item>) {
        let Some(n) = self.index(Some(&i.p)) else { return };
        self.sel = HashSet::from([i.p.clone()]);
        (self.at, self.from) = (Some(i.p.clone()), Some(i.p.clone()));
        self.reveal(n);
        self.status();
        self.name.set(&i.n);
        // расширение не выделяем: его почти никогда не меняют
        let end = if i.dir { None } else { i.n.rfind('.').filter(|d| *d > 0) }.map_or(i.n.encode_utf16().count(), |d| i.n[..d].encode_utf16().count());
        self.name.select(0, end);
        self.edit = Some(i);
        self.focus = Focus::Name;
    }

    fn renamed(&mut self, ok: bool) {
        let Some(i) = self.edit.take() else { return };
        self.focus = Focus::List;
        self.live = true;
        let new = self.name.string();
        let new = new.trim().trim_end_matches(['.', ' ']);
        if !ok || new.is_empty() || new == i.n {
            return;
        }
        if new.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
            return self.say(t!("В названии нельзя \\ / : * ? \" < > |", "A name can’t contain \\ / : * ? \" < > |"), None);
        }
        self.native(json!({"do": "rename", "path": i.p, "name": new}));
    }

    fn done(&mut self, m: &Value) {
        let (what, n) = (m["what"].as_str().unwrap_or(""), m["n"].as_u64().unwrap_or(0) as usize);
        if let Some(e) = m["err"].as_str().filter(|e| !e.is_empty()) {
            return self.say(e, None);
        }
        if n == 0 {
            return;
        }
        let paths: Vec<String> = m["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect();
        let undo = (m["undo"] == true).then_some((t!("Отменить", "Undo"), Act::Undo));
        if what == "extract" {
            if let Some(p) = paths.first() {
                self.say(&f!("Извлечено в «{}»", "Extracted to “{}”", base(p)), undo);
                self.go(p, 1.0, true, None);
            }
            return;
        }
        self.cut.clear();
        let none = paths.is_empty();
        if paths.first().is_some_and(|p| same(&above(p), &self.page.path)) {
            self.after = Some(After { list: paths, edit: what == "new" });
            self.settle();
        }
        let some = |one: &str| if n == 1 { one.to_string() } else { format!("{one}: {}", things(n)) };
        let text = match what {
            "delete" => f!("В корзине: {}", "In the bin: {}", things(n)),
            "move" => some(t!("Перенесено", "Moved")),
            "copy" => some(t!("Скопировано", "Copied")),
            "rename" => t!("Переименовано", "Renamed").into(),
            "undo" if none => f!("Отменено, в корзине: {}", "Undone, in the bin: {}", things(n)),
            "undo" => t!("Возвращено", "Restored").into(),
            _ => return,
        };
        self.say(&text, undo);
    }

    /// Сделанное выделяем, как только оно появилось в списке: список может прийти и раньше ответа, и позже.
    fn settle(&mut self) {
        let Some(a) = &self.after else { return };
        let want: HashSet<String> = a.list.iter().map(|p| p.to_lowercase()).collect();
        let l: Vec<_> = self.page.items.iter().filter(|i| want.contains(&i.p.to_lowercase())).cloned().collect();
        let Some(first) = l.first().cloned() else { return };
        let edit = a.edit;
        self.after = None;
        if edit {
            return self.rename(first);
        }
        self.pick_one(&first.p);
        self.sel = l.iter().map(|i| i.p.clone()).collect();
        self.status();
    }

    /// «Показать в папке» из другой программы: выделяем, как только папка открылась.
    fn grant(&mut self) {
        if self.next.is_none() && !self.page.home && self.wish.as_ref().and_then(|w| w.first()).is_some_and(|p| same(&above(p), &self.page.path)) {
            self.after = self.wish.take().map(|list| After { list, edit: false });
            self.settle();
        }
    }

    // ---------- меню ----------

    fn shut_menu(&mut self) {
        if let Some(m) = &mut self.menu {
            m.shut.get_or_insert_with(Instant::now);
            self.live = true;
        }
    }

    fn show_menu(&mut self, x: f32, y: f32, rows: Vec<Option<Row>>) {
        let mut out: Vec<Row> = Vec::new();
        for r in rows.into_iter().flatten() {
            // двух черт подряд и черты сверху не бывает
            if r.text.is_empty() && out.last().is_none_or(|l| l.text.is_empty()) {
                continue;
            }
            out.push(r);
        }
        if out.last().is_some_and(|l| l.text.is_empty()) {
            out.pop();
        }
        self.menu = Some(Menu { rows: out, x, y, born: Instant::now(), shut: None, at: None });
        self.live = true;
    }

    fn looks(&self) -> [Option<Row>; 2] {
        [row(if self.keep.grid { t!("Показать списком", "Show as a list") } else { t!("Показать плитками", "Show as tiles") }, "", Act::View), row(if self.keep.hidden { t!("Не показывать скрытые", "Hide hidden files") } else { t!("Показывать скрытые", "Show hidden files") }, "", Act::Hidden)]
    }

    fn place_menu(&mut self, x: f32, y: f32, to: String) {
        let known = self.places.iter().any(|p| p.1 == to) || self.drives.iter().any(|d| d.path == to) || to.is_empty();
        let pinned = self.keep.pins.contains(&to);
        let real = !to.is_empty();
        self.show_menu(x, y, vec![
            row(t!("Открыть", "Open"), "", Act::Go(to.clone())), row(t!("Открыть в новой вкладке", "Open in a new tab"), "", Act::Fresh(to.clone())),
            (!known).then(|| row(if pinned { t!("Убрать сбоку", "Unpin from the side") } else { t!("Закрепить сбоку", "Pin to the side") }, "", Act::Pin(to.clone()))).flatten(), line(),
            real.then(|| row(t!("Открыть в терминале", "Open in Terminal"), "", Act::Terminal(to.clone()))).flatten(), row(t!("Открыть в Проводнике Windows", "Open in File Explorer"), "", Act::Outside(to.clone())), real.then(|| row(t!("Свойства", "Properties"), "", Act::Info(to))).flatten(),
        ]);
    }

    fn more_menu(&mut self, x: f32, y: f32) {
        let here = self.page.path.clone();
        let real = !here.is_empty();
        let list = !self.page.home && !self.page.seek;
        let s = |b: u8, n: &str| list.then(|| row(&format!("{}{n}", if self.keep.by == b { "✓ " } else { "" }), "", Act::Sort(b))).flatten();
        let [a, b] = self.looks();
        let ours = row(&f!("{}Открывать папки здесь", "{}Open folders here", if self.ours == Some(true) { "✓ " } else { "" }), "", Act::Ours);
        let rows = vec![
            row(t!("Новая вкладка", "New tab"), "Ctrl + T", Act::Fresh(String::new())), (!self.closed.is_empty()).then(|| row(t!("Вернуть закрытую", "Reopen closed tab"), "Ctrl + Shift + T", Act::Reopen)).flatten(), line(),
            s(0, t!("По названию", "By name")), s(1, t!("По дате", "By date")), s(2, t!("По размеру", "By size")), line(), a, b, line(),
            real.then(|| row(t!("Новая папка", "New folder"), "Ctrl + Shift + N", Act::Folder)).flatten(), real.then(|| row(t!("Открыть в терминале", "Open in Terminal"), "", Act::Terminal(here.clone()))).flatten(), line(),
            ours, row(if real { t!("Открыть в Проводнике Windows", "Open in File Explorer") } else { t!("Проводник Windows", "File Explorer") }, "", Act::Outside(here)),
        ];
        self.show_menu(x, y, rows);
    }

    /// Меню файла или пустого места папки.
    fn file_menu(&mut self, x: f32, y: f32, i: Option<usize>) {
        let here = self.page.path.clone();
        let [a, b] = self.looks();
        let Some(i) = i else {
            if let Some(z) = self.page.zip.clone() {
                return self.show_menu(x, y, vec![row(t!("Извлечь всё", "Extract all"), "", Act::Unzip(None)), line(), a, b, line(), row(t!("Показать архив в папке", "Show the archive in its folder"), "", Act::GoPick(above(&z), z)), row(t!("Открыть в Проводнике Windows", "Open in File Explorer"), "", Act::Outside(here))]);
            }
            if self.page.seek {
                return;
            }
            self.sel.clear();
            self.status();
            return self.show_menu(x, y, vec![
                row(t!("Новая папка", "New folder"), "Ctrl + Shift + N", Act::Folder), row(t!("Новый текстовый файл", "New text file"), "", Act::File), row(t!("Вставить", "Paste"), "Ctrl + V", Act::Paste), row(t!("Отменить последнее", "Undo last"), "Ctrl + Z", Act::Undo), line(), a, b, line(),
                row(t!("Открыть в терминале", "Open in Terminal"), "", Act::Terminal(here.clone())), row(t!("Открыть в Проводнике Windows", "Open in File Explorer"), "", Act::Outside(here.clone())), row(t!("Свойства папки", "Folder properties"), "", Act::Info(here)), row(t!("Меню Windows…", "Windows menu…"), "", Act::Windows),
            ]);
        };
        let it = self.page.items[i].clone();
        if !self.sel.contains(&it.p) {
            self.sel = HashSet::from([it.p.clone()]);
            (self.at, self.from) = (Some(it.p.clone()), Some(it.p.clone()));
            self.status();
        }
        if self.page.zip.is_some() {
            return self.show_menu(x, y, vec![row(t!("Открыть", "Open"), "Enter", Act::Open), line(), row(t!("Копировать", "Copy"), "Ctrl + C", Act::Copy), row(t!("Извлечь весь архив", "Extract the whole archive"), "", Act::Unzip(None))]);
        }
        let one = self.sel.len() == 1;
        let (p, e) = (it.p.clone(), ext(&it.n));
        let (file, arc) = (one && !it.dir, one && !it.dir && ARC.contains(&e.as_str()));
        let when = |ok: bool, r: Option<Row>| if ok { r } else { None };
        self.show_menu(x, y, vec![
            row(t!("Открыть", "Open"), "Enter", Act::Open), when(arc, row(t!("Посмотреть, что внутри", "Look inside"), "", Act::Go(p.clone()))), when(arc, row(t!("Извлечь в папку рядом", "Extract to a folder here"), "", Act::Unzip(Some(p.clone())))),
            when(one && it.dir, row(t!("Открыть в новой вкладке", "Open in a new tab"), "", Act::Fresh(p.clone()))), when(file && RUN.contains(&e.as_str()), row(t!("Запуск от имени администратора", "Run as administrator"), "", Act::Admin(p.clone()))), when(file, row(t!("Открыть с помощью…", "Open with…"), "", Act::With(p.clone()))),
            when(file && crate::wall::own::fits(&p), row(t!("Поставить обоями", "Set as wallpaper"), "", Act::Wall(p.clone()))),
            when(one, row(t!("Быстрый просмотр", "Quick look"), t!("Пробел", "Space"), Act::Look)), when(self.page.seek && one, row(t!("Перейти к файлу", "Go to the file"), "", Act::GoPick(above(&p), p.clone()))), line(),
            row(t!("Копировать", "Copy"), "Ctrl + C", Act::Copy), row(t!("Вырезать", "Cut"), "Ctrl + X", Act::Cut), when(one, row(t!("Переименовать", "Rename"), "F2", Act::Rename)), row(t!("Скопировать путь", "Copy path"), "", Act::CopyPath), line(),
            when(one && it.dir, row(if self.keep.pins.contains(&p) { t!("Убрать сбоку", "Unpin from the side") } else { t!("Закрепить сбоку", "Pin to the side") }, "", Act::Pin(p.clone()))), when(one && it.dir && crate::folders::docked(), row(t!("Поставить в док", "Put in the dock"), "", Act::Dock(p.clone()))), row(t!("Показать в Проводнике Windows", "Show in File Explorer"), "", Act::OutsidePick(p.clone())), when(one, row(t!("Свойства", "Properties"), "", Act::Info(p))),
            row(t!("Меню Windows…", "Windows menu…"), "", Act::Windows), line(), Some(Row { text: t!("В корзину", "Move to bin").into(), key: "Delete", act: Act::Drop, bad: true }),
        ]);
    }

    // ---------- быстрый просмотр ----------

    fn look(&mut self) {
        let Some(i) = self.page.items.iter().find(|i| Some(&i.p) == self.at.as_ref()).cloned().or(self.chosen().first().cloned()) else { return };
        let a = self.area();
        let g = self.measure(&self.page);
        let from = self.page.spots.get(&i.p).map_or(r(a.x + a.w / 2.0, a.y + a.h / 2.0, 24.0, 24.0), |s| r(a.x + s.x.x + s.px.x, a.y + g.pad + s.y.x - self.page.scroll.x + s.py.x, s.side.x, s.side.x));
        self.look = Some(Look { item: i, from, born: Instant::now(), shut: None, scroll: Glide::at(0.0), to: 0.0, tall: 0.0 });
        self.live = true;
    }

    fn shut_look(&mut self) {
        if let Some(l) = &mut self.look {
            l.shut.get_or_insert_with(Instant::now);
            self.live = true;
        }
    }

    fn looking(&self) -> bool {
        self.look.as_ref().is_some_and(|l| l.shut.is_none())
    }

    /// Просмотр открыт, а выбрали другой файл: показываем его.
    fn peek(&mut self) {
        if !self.looking() {
            return;
        }
        if let (Some(i), Some(l)) = (self.page.items.iter().find(|i| Some(&i.p) == self.at.as_ref()), &mut self.look) {
            if i.p != l.item.p {
                (l.item, l.scroll, l.to) = (i.clone(), Glide::at(0.0), 0.0);
                self.live = true;
            }
        }
    }

    // ---------- мышь ----------

    fn hit(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.a.has(x, y))
    }

    fn moved(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        if let Some(mut g) = self.press.take() {
            if !g.on && (x - g.x).hypot(y - g.y) > 5.0 {
                g.on = true;
                if g.lift {
                    let l = self.need();
                    if !l.is_empty() {
                        self.later.push(Later::Drag(l));
                    }
                    return;
                }
            }
            match g.id {
                Some(Id::Find | Id::Path | Id::Name) => self.caret(g.id.unwrap(), x, true),
                Some(Id::Bar) => self.haul(y - g.grab),
                _ => {}
            }
            if g.on && g.band.is_some() {
                self.band(&g);
            }
            self.press = Some(g);
        }
        let hot = self.hit(x, y).map(|h| h.id);
        if hot != self.hot {
            (self.hot, self.hot_at) = (hot, Instant::now());
            // мышь по открытому меню перехватывает выбор у клавиш
            if let Some(m) = &mut self.menu {
                m.at = None;
            }
        }
        self.live = true;
    }

    /// Рамка: выбираем по расчётным местам, в том числе то, что не нарисовано.
    fn band(&mut self, g: &Press) {
        let Some((x0, y0, was)) = &g.band else { return };
        let a = self.area();
        let m = self.measure(&self.page);
        let (x, y) = ((self.mouse.0 - a.x).clamp(0.0, a.w), (self.mouse.1 - a.y - m.pad + self.page.scroll.x).max(-m.pad));
        let b = r(x.min(*x0), y.min(*y0), (x - x0).abs(), (y - y0).abs());
        let mut s = was.clone();
        s.extend(self.page.items.iter().enumerate().filter(|(n, _)| r(m.x(*n), m.y(*n), m.w, m.h).touches(&b)).map(|(_, i)| i.p.clone()));
        if s != self.sel {
            self.sel = s;
            self.status();
        }
    }

    /// Полоса прокрутки под мышью.
    fn haul(&mut self, y: f32) {
        let a = self.area();
        let (track, all) = (a.h - 8.0, self.page.tall.max(1.0));
        let len = (track * a.h / all).max(36.0);
        self.page.to = ((y - a.y - 4.0) / (track - len).max(1.0) * (all - a.h)).clamp(0.0, (all - a.h).max(0.0));
        self.page.scroll = Glide::at(self.page.to);
    }

    fn caret(&mut self, id: Id, x: f32, keep: bool) {
        let Some(mut p) = self.p.take() else { return };
        let a = self.hits.iter().rev().find(|h| h.id == id).map(|h| h.a).unwrap_or_default();
        let s = crate::paint::TEXT;
        match id {
            Id::Find => self.find.press(&mut p, s, x - a.x - 15.0, keep),
            Id::Path => self.path.press(&mut p, s, x - a.x - 16.0, keep),
            _ => self.name.press(&mut p, draw::name_style(self.page.grid), x - a.x - 8.0, keep),
        }
        self.p = Some(p);
    }

    fn down(&mut self, button: u8, x: f32, y: f32, twice: bool, ctrl: bool, shift: bool) {
        self.mouse = (x, y);
        self.live = true;
        let (id, to) = self.hit(x, y).map_or((None, None), |h| (Some(h.id), h.to.clone()));
        self.hot_at = Instant::now();
        if self.edit.is_some() && id != Some(Id::Name) {
            self.renamed(true);
        }
        if self.menu.as_ref().is_some_and(|m| m.shut.is_none()) && !matches!(id, Some(Id::Menu(_))) {
            self.shut_menu();
            if id == Some(Id::Wall) || id == Some(Id::More) {
                return;
            }
        }
        if button == 3 {
            // колесом: открыть в новой вкладке, вкладку закрыть
            return match (id, to) {
                (Some(Id::Tab(t) | Id::TabX(t)), _) => {
                    if let Some(i) = self.tabs.iter().position(|x| x.id == t) {
                        self.drop_tab(i);
                    }
                }
                (_, Some(to)) => self.fresh(&to, true),
                _ => {}
            };
        }
        if !matches!(id, Some(Id::Find | Id::Path | Id::Name | Id::Menu(_) | Id::Toast)) {
            self.focus = Focus::List;
        }
        let mut g = Press { x, y, id, lift: false, band: None, solo: None, on: false, grab: 0.0 };
        match id {
            Some(Id::Find) if button == 1 => {
                self.focus = Focus::Find;
                self.caret(Id::Find, x, shift);
                if twice {
                    self.find.pick_word();
                }
            }
            Some(Id::Path) if button == 1 => {
                if self.focus != Focus::Path {
                    self.focus = Focus::Path;
                    let p = self.page.path.clone();
                    self.path.set(&p);
                    self.path.all();
                    g.id = None;
                } else {
                    self.caret(Id::Path, x, shift);
                    if twice {
                        self.path.pick_word();
                    }
                }
            }
            Some(Id::Name) if button == 1 => {
                self.caret(Id::Name, x, shift);
                if twice {
                    self.name.pick_word();
                }
            }
            Some(Id::Bar) => {
                let a = self.area();
                let len = ((a.h - 8.0) * a.h / self.page.tall.max(1.0)).max(36.0);
                let top = a.y + 4.0 + (a.h - 8.0 - len) * self.page.scroll.x / (self.page.tall - a.h).max(1.0);
                g.grab = if y >= top && y <= top + len { y - top } else { len / 2.0 };
                self.haul(y - g.grab);
            }
            Some(Id::Tab(t)) if button == 1 => {
                if let Some(i) = self.tabs.iter().position(|x| x.id == t) {
                    self.tab(i);
                }
            }
            Some(Id::Row(n)) if button == 1 => {
                let n = n as usize;
                let Some(it) = self.page.items.get(n).cloned() else { return };
                if twice && !ctrl && !shift {
                    self.pick_one(&it.p);
                    return self.open(&[it]);
                }
                let was = self.sel.contains(&it.p);
                if shift {
                    self.range(n);
                } else if ctrl {
                    if !self.sel.remove(&it.p) {
                        self.sel.insert(it.p.clone());
                    }
                    (self.at, self.from) = (Some(it.p.clone()), Some(it.p.clone()));
                    self.status();
                } else if !was {
                    self.sel = HashSet::from([it.p.clone()]);
                    (self.at, self.from) = (Some(it.p.clone()), Some(it.p.clone()));
                    self.status();
                } else {
                    g.solo = Some(it.p.clone());
                }
                g.lift = was || self.grabs(n, x);
                if !g.lift {
                    g.band = Some(self.corner(x, y, ctrl));
                }
            }
            None if button == 1 && !self.page.home && self.area().has(x, y) => {
                if !ctrl && !shift {
                    self.sel.clear();
                    self.at = None;
                    self.status();
                }
                g.band = Some(self.corner(x, y, ctrl));
            }
            _ => {}
        }
        if button == 1 {
            self.press = Some(g);
        }
    }

    fn corner(&self, x: f32, y: f32, ctrl: bool) -> (f32, f32, HashSet<String>) {
        let a = self.area();
        (x - a.x, y - a.y - self.measure(&self.page).pad + self.page.scroll.x, if ctrl { self.sel.clone() } else { HashSet::new() })
    }

    /// За значок и название файл тянут, а с пустого места строки начинается рамка.
    fn grabs(&mut self, n: usize, x: f32) -> bool {
        if self.page.grid {
            return true;
        }
        let Some(mut p) = self.p.take() else { return true };
        let wide = p.wide(&self.page.items[n].n, crate::paint::TEXT);
        self.p = Some(p);
        x < self.area().x + 10.0 + 46.0 + wide + 12.0
    }

    fn up_(&mut self, button: u8, x: f32, y: f32, shift: bool) {
        self.live = true;
        let (id, to) = self.hit(x, y).map_or((None, None), |h| (Some(h.id), h.to.clone()));
        if button == 2 {
            return self.context(id, to, x, y, shift);
        }
        let Some(g) = self.press.take() else { return };
        if g.on && g.band.is_some() {
            return;
        }
        if let Some(p) = g.solo {
            (self.at, self.from) = (Some(p.clone()), Some(p.clone()));
            if self.sel.len() > 1 {
                self.sel = HashSet::from([p]);
                return self.status();
            }
        }
        if id.is_none() || id != g.id {
            return;
        }
        match id.unwrap() {
            Id::Back => self.back(),
            Id::Fwd => self.stride(false),
            Id::Up => self.up(),
            Id::Plus => self.fresh("", false),
            Id::TabX(t) => {
                if let Some(i) = self.tabs.iter().position(|x| x.id == t) {
                    self.drop_tab(i);
                }
            }
            Id::Crumb(_) => match to {
                Some(p) => self.go(&p, -1.0, true, None),
                // «…»: папки, которые не поместились
                None => {
                    let (l, n) = self.crumbs_cut();
                    let rows = l[1..=n].iter().map(|(name, p)| row(name, "", Act::Go(p.clone()))).collect();
                    let a = self.hits.iter().rev().find(|h| Some(h.id) == id).map(|h| h.a).unwrap_or_default();
                    self.show_menu(a.x, a.bottom() + 6.0, rows);
                }
            },
            Id::Mode => self.act(Act::View),
            Id::More => {
                let a = self.hits.iter().rev().find(|h| h.id == Id::More).map(|h| h.a).unwrap_or_default();
                self.more_menu(a.right(), a.bottom() + 6.0);
            }
            Id::Side(_) => match to {
                Some(p) => self.go(&p, 1.0, true, None),
                None => self.native(json!({"do": "bin"})),
            },
            Id::Tile(_) => {
                if let Some(p) = to {
                    self.go(&p, 1.0, true, None);
                }
            }
            Id::Recent(n) => {
                if let Some(i) = self.page.recent.get(n as usize) {
                    self.native(json!({"do": "open", "path": i.p}));
                }
            }
            Id::Head(b) => self.sort_by(b),
            Id::Menu(n) => {
                let a = self.menu.as_ref().and_then(|m| m.rows.get(n as usize)).map(|r| r.act.clone());
                self.shut_menu();
                self.act(a.unwrap_or(Act::None));
            }
            Id::Ours => self.act(Act::Ours),
            Id::Unzip => self.act(Act::Unzip(None)),
            Id::Void => {
                if let Some((_, Some((_, a)))) = self.page.void.clone() {
                    self.act(a);
                }
            }
            Id::Toast => {
                if let Some((_, a)) = self.toast.as_mut().and_then(|t| {
                    t.until = Instant::now();
                    t.act.clone()
                }) {
                    self.act(a);
                }
            }
            Id::Wall | Id::LookShut => self.shut_look(),
            Id::LookOpen => {
                let i = self.look.as_ref().map(|l| l.item.clone());
                self.shut_look();
                if let Some(i) = i {
                    self.open(&[i]);
                }
            }
            _ => {}
        }
    }

    fn context(&mut self, id: Option<Id>, to: Option<String>, x: f32, y: f32, shift: bool) {
        match id {
            Some(Id::Row(n)) => {
                self.file_menu(x, y, Some(n as usize));
                if shift {
                    self.menu = None;
                    self.act(Act::Windows);
                }
            }
            Some(Id::Recent(n)) => {
                if let Some(p) = self.page.recent.get(n as usize).map(|i| i.p.clone()) {
                    self.show_menu(x, y, vec![row(t!("Открыть", "Open"), "", Act::File_(p.clone())), row(t!("Перейти к файлу", "Go to the file"), "", Act::GoPick(above(&p), p.clone())), row(t!("Свойства", "Properties"), "", Act::Info(p))]);
                }
            }
            Some(Id::Side(_) | Id::Tile(_)) => {
                if let Some(to) = to {
                    self.place_menu(x, y, to);
                }
            }
            None if !self.page.home && self.area().has(x, y) => {
                self.file_menu(x, y, None);
                if shift && self.page.zip.is_none() {
                    self.menu = None;
                    self.act(Act::Windows);
                }
            }
            _ => {}
        }
    }

    fn wheel(&mut self, by: f32, ctrl: bool) {
        self.live = true;
        if let Some(l) = self.look.as_mut().filter(|l| l.shut.is_none()) {
            l.to = (l.to - by).clamp(0.0, l.tall);
            return;
        }
        if self.menu.as_ref().is_some_and(|m| m.shut.is_none()) {
            return;
        }
        if ctrl {
            if self.page.home || !self.page.grid {
                return if !self.page.home && by > 0.0 { self.view(true) };
            }
            let side = (self.keep.side + by.signum() * 16.0).clamp(56.0, 200.0);
            if side != self.keep.side {
                // то, что под курсором, остаётся на экране
                let g = self.measure(&self.page);
                let k = (self.page.to + self.mouse.1 - self.area().y) / g.tall.max(1.0);
                self.keep.side = side;
                let g = self.measure(&self.page);
                let was = self.page.to;
                self.page.to = (k * g.tall - self.mouse.1 + self.area().y).clamp(0.0, (g.tall - self.area().h).max(0.0));
                for s in self.page.spots.values_mut() {
                    s.y.x += self.page.to - was;
                }
                self.page.scroll = Glide::at(self.page.to);
                self.save();
            }
            return;
        }
        if self.mouse.0 < SIDE {
            self.side_to = (self.side_to - by).clamp(0.0, (self.side_tall - (self.tall - TOP - self.strip.x)).max(0.0));
            return;
        }
        let most = (self.page.tall - self.area().h).max(0.0);
        self.page.to = (self.page.to - by).clamp(0.0, most);
        self.bar_at = Instant::now();
    }

    // ---------- клавиши ----------

    fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) {
        self.live = true;
        if let Some(m) = self.menu.as_mut().filter(|m| m.shut.is_none()) {
            let n = m.rows.len();
            let step = |from: Option<usize>, down: bool, rows: &[Row]| {
                let mut i = from.map_or(if down { n - 1 } else { 0 }, |i| i);
                for _ in 0..n {
                    i = if down { (i + 1) % n } else { (i + n - 1) % n };
                    if !rows[i].text.is_empty() {
                        break;
                    }
                }
                Some(i)
            };
            match k {
                VK_DOWN => m.at = step(m.at, true, &m.rows),
                VK_UP => m.at = step(m.at, false, &m.rows),
                VK_RETURN => {
                    let a = m.at.map(|i| m.rows[i].act.clone());
                    self.shut_menu();
                    self.act(a.unwrap_or(Act::None));
                }
                _ => self.shut_menu(),
            }
            return;
        }
        match self.focus {
            Focus::Name => match k {
                VK_RETURN => self.renamed(true),
                VK_ESCAPE => self.renamed(false),
                _ => drop(self.name.key(k, ctrl, shift)),
            },
            Focus::Path => match k {
                VK_RETURN => {
                    let p = self.path.string().trim().trim_matches('"').replace('/', "\\");
                    let p = if p.len() == 2 && p.ends_with(':') { p + "\\" } else if p.len() > 3 { p.trim_end_matches('\\').to_string() } else { p };
                    self.focus = Focus::List;
                    if p != self.page.path {
                        self.go(&p, 1.0, true, None);
                    }
                }
                VK_ESCAPE => self.focus = Focus::List,
                _ => drop(self.path.key(k, ctrl, shift)),
            },
            Focus::Find => match k {
                VK_ESCAPE => {
                    self.find.set("");
                    self.seek();
                    self.focus = Focus::List;
                }
                VK_DOWN | VK_RETURN => {
                    if let Some(i) = self.page.items.first().cloned().filter(|_| !self.page.home) {
                        self.focus = Focus::List;
                        self.pick_one(&i.p);
                        if k == VK_RETURN {
                            self.open(&[i]);
                        }
                    }
                }
                _ => {
                    if self.find.key(k, ctrl, shift) {
                        self.seek();
                    }
                }
            },
            Focus::List => self.list_key(k, ctrl, shift, alt),
        }
    }

    fn list_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) {
        let n = self.tabs.len();
        if alt {
            match k {
                VK_LEFT => self.back(),
                VK_RIGHT => self.stride(false),
                VK_UP => self.up(),
                VK_RETURN if self.sel.len() == 1 => self.act(Act::Info(self.need()[0].clone())),
                VK_D => self.edit_path(),
                _ => {}
            }
            return;
        }
        match k {
            VK_ESCAPE => {
                if self.looking() {
                    self.shut_look();
                } else if !self.typed.is_empty() {
                    self.find.set("");
                    self.seek();
                } else if !self.cut.is_empty() {
                    self.cut.clear();
                } else {
                    self.sel.clear();
                    self.status();
                }
            }
            VK_SPACE => if self.looking() { self.shut_look() } else { self.look() },
            VK_T if ctrl && shift => self.act(Act::Reopen),
            VK_T if ctrl => self.fresh("", false),
            VK_W if ctrl => self.drop_tab(self.on),
            VK_TAB if ctrl => self.tab(if shift { (self.on + n - 1) % n } else { (self.on + 1) % n }),
            VK_1 | VK_2 | VK_3 | VK_4 | VK_5 | VK_6 | VK_7 | VK_8 | VK_9 if ctrl => self.tab(if k == VK_9 { n - 1 } else { (k.0 - VK_1.0) as usize }),
            VK_BACK => self.back(),
            VK_F5 => {
                let p = self.page.path.clone();
                self.go(&p, 0.0, false, None);
            }
            VK_F3 => self.focus_find(),
            VK_F if ctrl => self.focus_find(),
            VK_L if ctrl => self.edit_path(),
            VK_F4 => self.edit_path(),
            VK_Z if ctrl => self.act(Act::Undo),
            _ if self.page.home => {}
            VK_A if ctrl => {
                self.sel = self.page.items.iter().map(|i| i.p.clone()).collect();
                self.status();
            }
            VK_C if ctrl => self.act(Act::Copy),
            VK_INSERT if ctrl => self.act(Act::Copy),
            VK_X if ctrl => self.act(Act::Cut),
            VK_V if ctrl => self.act(Act::Paste),
            VK_INSERT if shift => self.act(Act::Paste),
            VK_N if ctrl && shift => self.act(Act::Folder),
            VK_F2 => self.act(Act::Rename),
            VK_DELETE => self.act(Act::Drop),
            VK_APPS => self.menu_key(),
            VK_F10 if shift => self.menu_key(),
            VK_RETURN => {
                if let Some(i) = self.look.as_ref().filter(|l| l.shut.is_none()).map(|l| l.item.clone()) {
                    self.shut_look();
                    self.open(&[i]);
                } else {
                    self.act(Act::Open);
                }
            }
            _ => {
                let count = self.page.items.len();
                if count == 0 {
                    return;
                }
                let g = self.measure(&self.page);
                let at = self.index(self.at.as_deref()).map(|i| i as isize);
                let (a, per, last) = (at.unwrap_or(-1), g.n as isize, count as isize - 1);
                let leaf = ((self.area().h / g.h) as isize - 1).max(1) * per;
                let to = match k {
                    VK_DOWN => a + per,
                    VK_UP => a - per,
                    VK_RIGHT if self.page.grid => a + 1,
                    VK_LEFT if self.page.grid => a - 1,
                    VK_HOME => 0,
                    VK_END => last,
                    VK_NEXT => a + leaf,
                    VK_PRIOR => a - leaf,
                    _ => return,
                };
                let to = if at.is_none() { 0 } else if k == VK_UP && to < 0 || k == VK_DOWN && to > last && a / per == last / per { a } else { to.clamp(0, last) } as usize;
                if shift {
                    self.range(to);
                } else {
                    let p = self.page.items[to].p.clone();
                    self.pick_one(&p);
                }
            }
        }
    }

    fn menu_key(&mut self) {
        let i = self.index(self.at.as_deref());
        let a = self.area();
        let at = i.and_then(|i| self.page.spots.get(&self.page.items[i].p)).map_or((a.x + 40.0, a.y + 60.0), |s| (a.x + s.x.x + 60.0, a.y + 32.0 + s.y.x - self.page.scroll.x + 24.0));
        self.file_menu(at.0, at.1, i);
    }

    fn focus_find(&mut self) {
        self.shut_look();
        self.focus = Focus::Find;
        self.find.all();
    }

    fn edit_path(&mut self) {
        self.focus = Focus::Path;
        let p = self.page.path.clone();
        self.path.set(&p);
        self.path.all();
    }

    fn letter(&mut self, c: u16) {
        self.live = true;
        if self.menu.as_ref().is_some_and(|m| m.shut.is_none()) {
            return;
        }
        match self.focus {
            Focus::Name => drop(self.name.letter(c)),
            Focus::Path => drop(self.path.letter(c)),
            Focus::Find => {
                if self.find.letter(c) {
                    self.seek();
                }
            }
            // печатают, не нажав на поле: ищем
            Focus::List if c > 32 && !self.looking() => {
                self.focus = Focus::Find;
                self.find.all();
                if self.find.letter(c) {
                    self.seek();
                }
            }
            _ => {}
        }
    }

    // ---------- перетаскивание ----------

    /// Куда попадёт то, что несут, и как это назвать.
    fn aim(&mut self, x: f32, y: f32, ctrl: bool, shift: bool) -> bool {
        self.live = true;
        self.mouse = (x, y);
        let Some(mut o) = self.over.take() else { return false };
        (o.x, o.y) = (x, y);
        let zip = self.page.zip.clone();
        let fits = |to: &str| to != self.page.path && !zip.as_ref().is_some_and(|z| under(to, z)) && !o.paths.iter().any(|p| under(to, p));
        let (id, to) = self.hit(x, y).map_or((None, None), |h| (Some(h.id), h.to.clone()));
        let bin = id == Some(Id::Side(u8::MAX)) && o.own && zip.is_none();
        let spot = if bin { id.map(|i| (i, "*".to_string())) } else { id.zip(to.filter(|t| !t.is_empty() && fits(t))) };
        let here = !self.page.home && !self.page.seek && zip.is_none() && self.area().has(x, y);
        let nest = o.own && !ctrl && o.paths.first().is_some_and(|p| same(&above(p), &self.page.path));
        let (el, to) = match spot {
            Some((i, t)) => (Some(i), Some(t)),
            None if here && !nest => (None, Some(self.page.path.clone())),
            _ => (None, None),
        };
        if el != o.el {
            o.since = Instant::now();
        }
        o.copy = !bin && if o.own { ctrl || zip.is_some() } else { !shift };
        if let Some(t) = &to {
            let verb = if zip.is_some() { t!("Извлечь", "Extract") } else if o.copy { t!("Скопировать", "Copy") } else { t!("Перенести", "Move") };
            self.drop_text = if t == "*" { t!("Убрать в корзину", "Move to bin").into() } else { f!("{verb} в «{}»{}", "{verb} to “{}”{}", self.called(t), if o.own || shift { "" } else { t!("  ·  Shift: перенести", "  ·  Shift: move") }) };
        }
        (o.el, o.to) = (el, to);
        let ok = o.to.is_some();
        self.over = Some(o);
        ok
    }

    fn landed(&mut self) {
        let Some(o) = self.over.take() else { return };
        self.live = true;
        match o.to {
            Some(t) if t == "*" => self.native(json!({"do": "delete", "paths": o.paths})),
            Some(t) => self.native(json!({"do": "move", "paths": o.paths, "to": t, "keep": o.copy})),
            None => {}
        }
    }

    // ---------- ответы ----------

    fn heard(&mut self, m: &Value) {
        self.live = true;
        let id = m["id"].as_u64();
        match m["t"].as_str().unwrap_or("") {
            "pick" => {
                self.wish = Some(m["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect());
                self.grant();
            }
            "go" => {
                let p = m["path"].as_str().unwrap_or("").to_string();
                if m["tab"] == true { self.called_in(&p) } else { self.go(&p, 1.0, true, None) }
            }
            "ours" => {
                let on = m["on"] == true;
                if self.ours.is_none() {
                    self.switch = Glide::at(on as u8 as f32);
                }
                self.ours = Some(on);
                if let Some(asked) = m["asked"].as_bool() {
                    self.say(if asked != on { t!("Windows не дала это изменить", "Windows didn’t allow this change") } else if on { t!("Готово: папки открываются здесь", "Done: folders open here") } else { t!("Папки снова открывает Проводник Windows", "Folders open in File Explorer again") }, None);
                }
            }
            "weight" if id == Some(self.weigh_id) && !self.weigh.is_empty() => {
                self.sum.1 = f!("выбрано: 1, {}, {}{}", "selected: 1, {}, {}{}", size(m["s"].as_u64().unwrap_or(0)), many(m["n"].as_u64().unwrap_or(0) as usize, t!("файл", "file"), t!("файла", "files"), t!("файлов", "files")), if m["end"] == true { "" } else { "…" });
            }
            "home" => {
                self.home_data(&m["places"], &m["drives"]);
                if id == Some(self.id) && self.next.as_deref() == Some("") {
                    self.turn_page(Page { home: true, born: Some(Instant::now()), ..Default::default() });
                }
            }
            "recent" if id == Some(self.id) && self.page.home => {
                self.page.recent = m["list"].as_array().into_iter().flatten().filter_map(|v| item(v, "")).collect();
                self.page.turned = Some(Instant::now());
            }
            "found" if id == Some(self.find_id) && !self.typed.is_empty() => {
                self.deep.extend(m["list"].as_array().into_iter().flatten().filter_map(|v| item(v, "")));
                if m["end"] == true {
                    (self.busy, self.full) = (false, m["full"] == true);
                }
                self.refresh();
            }
            "list" if id == Some(self.id) => self.listed(m),
            "done" => self.done(m),
            "copied" => {
                let n = m["n"].as_u64().unwrap_or(0) as usize;
                let text = if m["ok"] == true { f!("{}: {}. Вставить: Ctrl + V", "{}: {}. Paste: Ctrl + V", if m["cut"] == true { t!("Вырезано", "Cut") } else { t!("Скопировано", "Copied") }, things(n)) } else { t!("Не получилось скопировать", "Couldn’t copy").into() };
                self.say(&text, None);
            }
            _ => {}
        }
    }

    fn listed(&mut self, m: &Value) {
        let path = m["path"].as_str().unwrap_or("").to_string();
        let all: Vec<_> = m["list"].as_array().into_iter().flatten().filter_map(|v| item(v, &path)).collect();
        if self.next.is_some() {
            let grid = self.keep.grid;
            self.turn_page(Page { path: path.clone(), grid, zip: m["zip"].as_str().map(String::from), ..Default::default() });
            self.page.all = all;
            self.refresh();
            let y = std::mem::take(&mut self.want_y);
            if y > 0.0 {
                self.page.to = y;
            }
            if let Some(p) = self.want.take() {
                self.pick_one(&p);
            }
            self.page.scroll = Glide::at(self.page.to);
        } else {
            self.page.all = all;
            self.refresh();
        }
        if let Some(e) = m["err"].as_str() {
            let (text, act) = match e {
                "denied" => (t!("Windows не пускает в эту папку", "Windows doesn’t let you into this folder"), Some((t!("Открыть в Проводнике Windows", "Open in File Explorer").to_string(), Act::Outside(path)))),
                "gone" => (t!("Такой папки нет", "There is no such folder"), None),
                "zip" => (t!("Архив не читается: повреждён или защищён", "The archive can’t be read: damaged or protected"), Some((t!("Открыть с помощью…", "Open with…").to_string(), Act::With(path)))),
                _ => (t!("Папка не открывается", "The folder won’t open"), None),
            };
            self.page.void = Some((text.into(), act));
        }
        self.grant();
        self.settle();
    }

    /// То, что ждёт своего часа: поиск после паузы в наборе, вес папки, раскрытие папки под грузом.
    fn timers(&mut self, now: Instant) {
        if std::mem::take(&mut self.band_soon) {
            if let Some(g) = self.press.take() {
                self.band(&g);
                self.press = Some(g);
            }
        }
        if self.find_at.is_some_and(|t| now >= t) {
            self.find_at = None;
            self.find_id += 1;
            let t = self.typed.to_lowercase();
            let other = swap(&t);
            let texts = if other == t { vec![t] } else { vec![t, other] };
            self.native(json!({"do": "find", "path": self.page.path, "id": self.find_id, "texts": texts}));
        }
        if self.weigh_at.is_some_and(|t| now >= t) {
            self.weigh_at = None;
            self.weigh_id += 1;
            self.native(json!({"do": "weigh", "path": self.weigh, "id": self.weigh_id}));
        }
        let held = self.over.as_ref().and_then(|o| Some((o.el?, o.to.clone()?, o.since)));
        match held {
            Some((Id::Tab(t), _, since)) if now - since > Duration::from_millis(650) => {
                if let Some(i) = self.tabs.iter().position(|x| x.id == t).filter(|i| *i != self.on) {
                    self.tab(i);
                }
            }
            Some((Id::Row(_), to, since)) if now - since > Duration::from_millis(1100) && to != "*" => self.go(&to, 1.0, true, None),
            _ => {}
        }
    }

    /// Состояние окна для проверок.
    #[cfg(debug_assertions)]
    fn report(&self) -> Value {
        json!({
            "path": self.page.path, "home": self.page.home, "zip": self.page.zip, "next": self.next, "items": self.page.items.iter().take(40).map(|i| format!("{}{}", i.n, if i.dir { "/" } else { "" })).collect::<Vec<_>>(), "count": self.page.items.len(),
            "sel": self.chosen().iter().map(|i| i.n.clone()).collect::<Vec<_>>(), "tabs": self.tabs.iter().map(|t| self.called(&t.path)).collect::<Vec<_>>(), "on": self.on, "sum": [&self.sum.0, &self.sum.1], "ours": self.ours,
            "toast": self.toast.as_ref().filter(|t| t.until > Instant::now()).map(|t| t.text.clone()), "void": self.page.void.as_ref().map(|v| v.0.clone()), "edit": self.edit.as_ref().map(|_| self.name.string()), "typed": self.typed, "busy": self.busy,
            "menu": self.menu.as_ref().filter(|m| m.shut.is_none()).map(|m| m.rows.iter().map(|r| r.text.clone()).collect::<Vec<_>>()), "look": self.look.as_ref().filter(|l| l.shut.is_none()).map(|l| l.item.n.clone()),
            "paces": self.paces,
            "scroll": [self.page.scroll.x, self.page.to, self.page.tall], "grid": self.page.grid, "live": self.live, "glass": self.glass, "drop": self.over.as_ref().and_then(|o| o.to.as_ref()).map(|_| self.drop_text.clone()),
            "pics": self.pics.values().filter(|s| s.bmp.is_some()).count(), "hits": self.hits.iter().map(|h| json!([format!("{:?}", h.id), h.a.x, h.a.y, h.a.w, h.a.h, h.to])).collect::<Vec<_>>(),
        })
    }
}

fn row(text: &str, key: &'static str, act: Act) -> Option<Row> {
    Some(Row { text: text.into(), key, act, bad: false })
}

/// Черта между частями меню.
fn line() -> Option<Row> {
    Some(Row { text: String::new(), key: "", act: Act::None, bad: false })
}

/// Где что лежит в списке или в плитках.
struct Grid {
    n: usize,
    w: f32,
    h: f32,
    side: f32,
    px: f32,
    py: f32,
    /// Отступ сверху: под ним заголовки столбцов.
    pad: f32,
    /// Высота всего содержимого вместе с отступами.
    tall: f32,
}

impl Grid {
    fn x(&self, i: usize) -> f32 {
        10.0 + (i % self.n) as f32 * self.w
    }
    fn y(&self, i: usize) -> f32 {
        (i / self.n) as f32 * self.h
    }
}

impl View {
    /// Место под содержимое: справа от папок, под строкой пути.
    fn area(&self) -> R {
        let y = TOP + self.strip.x;
        r(SIDE, y, (self.w - SIDE).max(1.0), (self.tall - y - FOOT).max(1.0))
    }

    fn measure(&self, page: &Page) -> Grid {
        let (wide, side) = (self.area().w - 20.0, self.keep.side);
        let (n, w, h, side, px, py, pad) = if page.grid {
            let n = ((wide / (side + 34.0)) as usize).max(1);
            let w = wide / n as f32;
            (n, w, side + 54.0, side, (w - 6.0 - side) / 2.0, 8.0, 10.0)
        } else {
            let h = if page.seek { 42.0 } else { 34.0 };
            (1, wide, h, 24.0, 12.0, (h - 24.0) / 2.0, 32.0)
        };
        Grid { n, w, h, side, px, py, pad, tall: page.items.len().div_ceil(n) as f32 * h + 24.0 + pad }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(above("C:\\Users\\я"), "C:\\Users");
        assert_eq!(above("C:\\Users"), "C:\\");
        assert_eq!(above("C:\\"), "");
        assert_eq!(above("\\\\сервер\\папка"), "");
        assert_eq!(above("\\\\сервер\\папка\\ниже"), "\\\\сервер\\папка");
        assert_eq!(base("C:\\"), "C:");
        assert_eq!(base("C:\\а\\б.txt"), "б.txt");
        assert_eq!(join("C:\\", "а"), "C:\\а");
        assert!(under("C:\\а\\б", "c:\\А") && !under("C:\\аб", "C:\\а"));
        assert_eq!((ext("а.TXT").as_str(), ext(".git").as_str()), ("txt", ""));
        assert_eq!(swap("ащещ"), "foto");
        assert_eq!((size(0).as_str(), size(1536).as_str(), size(5 << 20).as_str(), size(3 << 30).as_str()), ("0 Б", "2 КБ", "5,0 МБ", "3,0 ГБ"));
        assert_eq!((things(1), things(12), things(23)), ("1 объект".into(), "12 объектов".into(), "23 объекта".into()));
    }

    #[test]
    fn order() {
        let mut l = ["файл 10", "Файл 2", "файл 1", "Ёж", "ель", "заяц"];
        l.sort_by_key(|n| sort_key(n));
        assert_eq!(l, ["Ёж", "ель", "заяц", "файл 1", "Файл 2", "файл 10"]);
    }
}
