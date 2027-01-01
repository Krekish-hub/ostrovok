//! Док без веб-страницы: своё прозрачное окно внизу экрана, рисует Direct2D (src/paint.rs), живёт в своём потоке.
//! Здесь что происходит: из чего состоит панель, увеличение, мышь, меню и карточки. Как выглядит: draw.rs, окно: window.rs.
//! Размеры в точках страницы, как были у страницы: масштаб экрана и размер панели уже внутри `Paint::scale`.
use crate::days;
use crate::isle::anim::{bend, EASE_BOTH};
use crate::lang::many;
use crate::paint::{r, Glide, Paint, C, R};
use crate::tint::{self, Tint};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

mod draw;
#[cfg(test)]
mod film;
mod folder;
mod icon_cache;
#[cfg(test)]
mod icon_cache_probe;
#[cfg(test)]
mod icon_cache_film;
mod pic;
mod tile;
mod signs;
mod snow;
mod walk;
pub mod when;
mod window;
pub use pic::{night, shrink};
pub use tile::{plate, Dye};
use when::Moment;
#[cfg(debug_assertions)]
pub use window::serve;
pub use window::{feel, files, gulp, mark, pics, sign, tell, tray, Bar};

/// Проба экрана после игры. Возвращаясь из неё, Windows до секунды не показывает новых кадров, а рабочий стол уже пуст,
/// и панель замирала на полпути (24 и 25.12.2026: 601 и 724 мс). Поэтому сначала кадры за краем, потом выезд.
struct Probe {
    from: Instant,
    /// С какого времени экран отвечает ровно. None: ни одного кадра ещё не было.
    calm: Option<Instant>,
    worst: f32,
}

/// Кадр дольше этого (мс) значит, что экран ещё не пришёл в себя.
const SLOW: f32 = 40.0;
const EVEN: Duration = Duration::from_millis(150);
/// Дольше после игры не ждём.
const ENOUGH: Duration = Duration::from_millis(2500);
/// Сколько после смены вида ждём новых значков: пришедшие за это время проявляются поверх прежних.
const PROOF: Duration = Duration::from_secs(3);

/// Экран, на котором док живёт: угол, размер в пикселях, масштаб. `covered`: на нём игра, а другого нет.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
    pub covered: bool,
}

/// Картинка BGRA, цвет уже умножен на прозрачность.
pub type Pic = Arc<(Vec<u8>, u32, u32)>;

const ICON: f32 = 44.0;
const SLOT: f32 = 54.0;
/// Ширина отметки под значком: окно впереди, открыто, свёрнуто. Без окон, но работает: колечко `RING`.
const AHEAD: f32 = 18.0;
const OPEN: f32 = 11.0;
const SMALL: f32 = 6.0;
const RING: f32 = 8.0;
/// Как далеко от курсора значки ещё растут.
const REACH: f32 = 135.0;
const SIZES: [f32; 3] = [0.66, 0.8, 1.0];
const GROWS: [f32; 3] = [0.0, 0.3, 0.62];

/// Что пришло из других потоков.
enum In {
    Say(Value),
    Pics(Vec<(String, Vec<Pic>)>),
    Tray(Vec<(u32, String, Option<Pic>)>),
    Sign(isize, crate::band::Sign),
    Files(String, Vec<File>, u32, u32),
    /// Где значок этого окна.
    Mark(isize, std::sync::mpsc::Sender<Option<crate::pour::Mark>>),
    /// Окно утекло в свой значок.
    Gulp(isize),
    Place(Spot),
    Close,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Start,
    Files,
    Tasks,
    Tray,
    Lang,
    Quick,
    Clock,
    /// Свернуть все окна или вернуть их.
    Bare,
}

impl Tool {
    fn of(key: &str) -> Option<Tool> {
        Some(match key {
            "#start" => Tool::Start,
            "#files" => Tool::Files,
            "#tasks" => Tool::Tasks,
            "#tray" => Tool::Tray,
            "#lang" => Tool::Lang,
            "#quick" => Tool::Quick,
            "#clock" => Tool::Clock,
            "#bare" => Tool::Bare,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Tool::Start => t!("Пуск", "Start"),
            Tool::Files => t!("Проводник", "Files"),
            Tool::Tasks => t!("Диспетчер задач", "Task manager"),
            Tool::Tray => t!("Значки у часов", "Tray icons"),
            Tool::Lang => t!("Сменить раскладку", "Switch keyboard layout"),
            Tool::Quick => t!("Сеть, звук и Bluetooth", "Network, sound and Bluetooth"),
            Tool::Clock => t!("Календарь", "Calendar"),
            Tool::Bare => t!("Свернуть всё, ещё раз: вернуть", "Minimize everything, again: restore"),
        }
    }
}

/// Файл в раскрытой папке.
#[derive(Clone)]
pub struct File {
    pub path: String,
    pub name: String,
    pub pic: Option<Pic>,
    /// Картинка самого файла, а не значок его вида.
    pub photo: bool,
}

/// Значок, кнопка или разделитель (`|1`; `|u1` поставил человек). Папка на диске: `*путь`, папка с программами: `+1`.
struct Item {
    key: String,
    tool: Option<Tool>,
    sep: bool,
    name: String,
    /// Появление и уход: 0…1.
    a: f32,
    gone: bool,
    /// Каким по счёту стоял последний раз.
    at: f32,
    born: u64,
    /// Место на увеличенной линейке: середина, ширина, увеличение; `r0`, `w0`: то же без увеличения.
    x: f32,
    w: f32,
    s: f32,
    r0: f32,
    w0: f32,
    /// Сдвиг от своего места: значок ещё едет или его несут.
    off: Glide,
    lift: f32,
    hot: f32,
    warm: f32,
    /// Нажат.
    firm: f32,
    /// Прыгает с этого времени, пока программа открывается, но не дольше `wait`.
    hop: Option<Instant>,
    jumps: u32,
    wait: Option<Instant>,
    /// Окна есть; одно из них впереди; все свёрнуты; окон нет, но программа работает.
    run: bool,
    front: bool,
    small: bool,
    back: bool,
    dot: Glide,
    wide: Glide,
    live: signs::Live,
    /// К папке поднесли программу: 0…1.
    take: f32,
    /// Только что принял в себя окно: от 1 до 0.
    gulp: f32,
}

impl Item {
    /// Место в точках без увеличения.
    fn room(&self) -> f32 {
        if self.sep { 15.0 } else if self.tool == Some(Tool::Clock) { 80.0 } else { SLOT }
    }
    /// Какой длины отметка под значком.
    fn long(&self) -> f32 {
        if self.front { AHEAD } else if self.run && !self.small { OPEN } else { SMALL }
    }
    /// На сколько подпрыгнул.
    fn leap(&self, now: Instant) -> f32 {
        self.hop.map_or(0.0, |t| ((now - t).as_secs_f32() / HOP).fract() * std::f32::consts::PI).sin() * 26.0
    }
}

struct Win {
    h: i64,
    title: String,
    key: String,
    name: String,
    /// Свёрнуто.
    small: bool,
}

/// Значок программы или у часов: точки храним на случай, если видеокарта пропадёт.
/// Первая картинка точно под размер в покое, вторая (у программ) под самое большое увеличение.
struct Icon {
    pics: Vec<Pic>,
    bmp: Vec<ID2D1Bitmap1>,
    /// Каким был до смены вида: гаснет, пока проявляется новый. Рядом, насколько уже проявился.
    was: Option<ID2D1Bitmap1>,
    seen: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Pop {
    Menu,
    Quick,
    Tray,
    Cal,
    Peek,
    /// Файлы папки веером.
    Fan,
    /// Программы, собранные в папку.
    Group,
}

const POPS: [Pop; 7] = [Pop::Menu, Pop::Quick, Pop::Tray, Pop::Cal, Pop::Peek, Pop::Fan, Pop::Group];

/// Карточка над панелью.
#[derive(Default)]
struct Leaf {
    on: bool,
    k: Glide,
    x: Glide,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Id {
    /// Сама карточка: нажатие мимо кнопок ничего не делает.
    Leaf(Pop),
    Menu(usize),
    /// true: Wi-Fi, false: Bluetooth.
    Tile(bool),
    /// Проводная сеть.
    Wire,
    /// true: сети, false: выходы звука.
    More(bool),
    Net(usize),
    Out(usize),
    Mute,
    /// true: громкость, false: яркость.
    Level(bool),
    All,
    Tray(u32),
    TrayWin,
    CalGo(i32),
    CalNote,
    /// Особенный день в календаре: его номер.
    CalDay(i32),
    Shot(usize),
    ShotX(usize),
    /// Файл в веере; последний: вся папка.
    File(usize),
    /// Программа в папке.
    App(usize),
}

struct Hit {
    a: R,
    id: Id,
}

/// Живая картинка окна `h`: её место в карточке и что из него она занимает.
struct Pane {
    id: isize,
    h: isize,
    at: R,
    seen: R,
}

enum Deed {
    Line,
    Show(i64),
    Launch,
    Pin,
    Minimize,
    Close,
    /// Закрыть программу целиком, даже если она работает без окон.
    Quit,
    /// Собственное меню программы: правая кнопка по её значку у часов.
    Own(u32),
    /// Черта справа от значка; у самой черты: убрать её.
    Rule,
    /// Собрать папку из программы; у папки: разобрать.
    Fold,
    /// Вынуть программу из этой папки.
    Out(String),
    /// Открыть папку целиком и убрать её из дока.
    Whole,
    Drop,
    /// Из меню самого дока: просьба с этим именем.
    Ask(&'static str),
}

/// Имя, под которым открыто меню самого дока: правая кнопка по пустому месту или по кнопке без окон.
const SELF: &str = "#dock";

struct Row {
    text: String,
    deed: Deed,
}

struct Drag {
    key: String,
    x: f32,
    y: f32,
    moved: bool,
    grab: f32,
    pins: Vec<String>,
}

struct Mark {
    id: u32,
    tip: String,
    icon: Option<Icon>,
}

/// Быстрые настройки.
#[derive(Default)]
struct Quick {
    /// Радио: нет, выключено, включено; и подпись под названием.
    radio: [Option<bool>; 2],
    /// Есть ли сетевая карта и вставлен ли в неё провод.
    wire: Option<bool>,
    /// Через что интернет: «wire», «air» или пусто, когда его нет.
    via: Option<String>,
    note: [String; 3],
    outs: Vec<(String, String, String, bool)>,
    /// Сети: название, сохранённая ли, сигнал, подключена ли. None: ещё ищем.
    nets: Option<Vec<(String, Option<String>, u32, bool)>>,
    denied: bool,
    joining: Option<usize>,
    /// Раскрытые списки: сети и выходы звука.
    fold: [bool; 2],
    fold_k: [Glide; 2],
    scroll: [Glide; 2],
    scroll_to: [f32; 2],
    level: [Option<i32>; 2],
    level_k: [Glide; 2],
    mute: bool,
    /// Ползунок в руке: ответы Windows запаздывают и пока не слушаются.
    held: Option<bool>,
    busy: Option<bool>,
    /// Windows уже ответила, какие радио есть.
    known: bool,
    tile_k: [Glide; 3],
    sent: Option<Instant>,
}

/// Увеличенная линейка, см. `layout`: `m` место курсора на ней, `g` во сколько раз она там растянута сверх обычного.
#[derive(Clone, Copy, Default)]
struct Line {
    left: f32,
    m: f32,
    g: f32,
}

impl Line {
    /// Где на ней место `u` обычной линейки.
    fn at(&self, u: f32) -> f32 {
        let d = u - self.m;
        let c = d.clamp(-REACH, REACH);
        self.left + self.m + d + self.g * (c + REACH / std::f32::consts::PI * (std::f32::consts::PI * c / REACH).sin()) / 2.0
    }
}

/// Название под курсором.
#[derive(Default)]
struct Tip {
    text: String,
    on: bool,
    x: f32,
    y: f32,
    w: f32,
    k: Glide,
}

/// Отложенные дела.
#[derive(Default)]
struct Later {
    down: Option<Instant>,
    early: Option<Instant>,
    leave: Option<Instant>,
    look: Option<Instant>,
    peek: Option<Instant>,
    shots: Option<Instant>,
    poll: Option<Instant>,
    join: Option<Instant>,
    calm: Option<Instant>,
    cap: Option<Instant>,
    /// Игра идёт давно: отдать ей видеопамять.
    fold: Option<Instant>,
}

struct View {
    h: HWND,
    /// Окно на экране; ловит мышь.
    shown: bool,
    solid: bool,
    /// Место внизу экрана, выделенное панели у остальных окон.
    room: Option<[i32; 4]>,
    /// Живые картинки окон, которые рисует Windows, и насколько они проявились.
    panes: Vec<Pane>,
    pane_k: f32,
    /// Окно под нашим, на котором Windows рисует миниатюры.
    rear: HWND,
    /// Отслужившие миниатюры и сколько кадров им ещё жить.
    stale: Vec<(isize, u8)>,
    act: Box<dyn Fn(Value) + Send>,
    p: Option<Paint>,
    /// Ширина и высота окна в точках страницы, размер панели (1 самый большой).
    w: f32,
    tall: f32,
    z: f32,
    spot: Spot,
    /// Анимации в Windows выключены.
    calm: bool,
    hide: bool,
    contrast_marks: bool,
    grow: f32,
    tint: [C; 2],
    blue: C,
    /// Тем же цветом, но темнее: под белыми значками.
    fill: C,
    /// Фон карточек над панелью.
    card: C,
    /// Переход между красками: сколько пройдено, откуда и куда. См. `paints`.
    dye: (f32, [C; 5], [C; 5]),
    keep: Value,

    names: HashMap<String, String>,
    pins: Vec<String>,
    run: Vec<Win>,
    alive: HashSet<String>,
    /// Их можно закрыть целиком: это программы человека, а не части Windows.
    ours: HashSet<String>,
    /// Окно, к картинке которого готовимся: щелчок свернёт его (`true`) или вернёт.
    scent: (i64, bool),
    /// Программы со значком у часов: номер значка, ключ, имя. Показываем их сами, если стрелку убрали (`strip`).
    aside: Vec<(u32, String, String)>,
    strip: bool,
    /// Крайняя кнопка «Свернуть всё».
    bare: bool,
    /// Чьих кнопок не показывать: модуль убрали.
    off: Vec<String>,
    /// На каких плитках стоят значки программ. None: у каждого своя форма.
    tile: Option<Dye>,
    /// Когда сменили плитки: новые значки проявляются поверх прежних.
    recast: Instant,
    /// Тема Windows тёмная: плитки под значками своих цветов тоже.
    night: bool,
    front: i64,
    /// Что прислали программы для своих кнопок; `lively`: показывать ли это.
    signs: HashMap<i64, crate::band::Sign>,
    lively: bool,
    /// Папки в доке и что в них: файлы и сколько всего.
    stacks: Vec<String>,
    files: HashMap<String, (Vec<(File, Option<Icon>)>, u32)>,
    fan: folder::Fan,
    /// Папки с программами: `+1` и что внутри.
    groups: HashMap<String, Vec<String>>,
    group: String,
    /// Над какой папкой держат программу.
    into: Option<String>,
    /// Меню открыто не у значка дока, а здесь.
    near: Option<f32>,
    snow: snow::Snow,
    /// Питомец, который гуляет по панели.
    walk: walk::Walk,
    line: Line,
    /// Есть только неспешное движение: тридцати кадров в секунду хватит.
    slow: bool,
    zero: Instant,
    lang: String,
    /// Список окон уже приходил.
    ready: bool,
    /// Переезжаем на другой экран.
    gone: bool,
    icons: HashMap<String, Icon>,
    icon_cold: std::collections::VecDeque<String>,
    /// Каким программам значок уже просили: две стороны и форма.
    asked: HashMap<String, [u32; 3]>,

    items: Vec<Item>,
    order: Vec<String>,
    born: u64,
    /// Левый край и ширина панели: с увеличением и без.
    left: f32,
    width: f32,
    left0: f32,
    width0: f32,
    /// Во сколько раз ужаты значки, когда программ больше, чем помещается.
    tight: f32,

    over: bool,
    mouse: Option<f32>,
    at: (f32, f32),
    /// Курсор, сглаженный по времени.
    eye: Option<f32>,
    wake: f32,
    drag: Option<Drag>,
    /// Нажатая кнопка мыши и что под ней было.
    press: Option<(u8, Option<Id>, Option<String>)>,
    hot: Option<Id>,
    warm: HashMap<Id, Glide>,
    firm: HashMap<Id, Glide>,
    hits: Vec<Hit>,

    up: bool,
    slide: Glide,
    /// Игра только что закрылась, см. `Probe`.
    probe: Option<Probe>,
    held: Option<(f32, f32)>,
    area: [i32; 4],

    leaf: [Leaf; 7],
    /// Левый край карточки, когда она доедет.
    at_x: [f32; 7],
    rows: Vec<Row>,
    menu_key: String,
    marks: Vec<Mark>,
    /// Нажали на значок у часов: пока открыто меню его программы, карточка остаётся на месте.
    out: Option<Instant>,
    /// Окно, которое было впереди до этого щелчка: оно не меню.
    out_was: isize,
    #[cfg(debug_assertions)]
    out_test: bool,
    cap: (String, bool),
    cap_k: Glide,
    clicks: (u32, u32, Option<Instant>),
    /// Чьи окна в миниатюрах и что в них: окно, название.
    peek: Option<String>,
    peek_was: String,
    want: Option<String>,
    /// Значок, который был под курсором в прошлом кадре.
    was: Option<String>,
    day: u32,
    shots: Vec<(i64, String)>,
    thumbs: Option<Vec<(isize, R)>>,
    month: i32,
    month_k: Glide,
    month_at: Option<Instant>,
    /// Отмечать праздники; строка о ближайшем, прежняя строка и их смена.
    feasts: bool,
    feast: [(String, String); 2],
    feast_k: Glide,
    q: Quick,
    tip: Tip,

    later: Later,
    last: Instant,
    live: bool,
    /// Размер панели сменился: пересчитать место.
    refit: bool,
    /// Уезжаем на этот экран.
    next: Option<Spot>,
    soon: Option<Instant>,
    fixed: Option<Moment>,
    #[cfg(debug_assertions)]
    sent: std::cell::RefCell<Vec<Value>>,
    #[cfg(debug_assertions)]
    paces: Vec<f32>,
    #[cfg(debug_assertions)]
    back: Option<C>,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// Полный путь к программе: её можно закрепить и без ярлыка.
fn is_exe(key: &str) -> bool {
    let b = key.as_bytes();
    b.len() > 7 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\" && key.to_lowercase().ends_with(".exe")
}

const LEAVE: Duration = Duration::from_millis(420);

impl View {
    fn new(h: HWND, spot: Spot, keep: Value, act: Box<dyn Fn(Value) + Send>, calm: bool) -> View {
        let now = Instant::now();
        let mut v = View {
            h, shown: false, solid: false, room: None, panes: Vec::new(), pane_k: 1.0, rear: HWND::default(), stale: Vec::new(),
            act, p: None, w: 1500.0, tall: 520.0, z: 0.8, spot, calm, hide: true, contrast_marks: false, grow: GROWS[2], tint: [0x17171bf2, 0x060608f2], blue: 0x6ea8ffff, fill: 0x3b82f6ff, card: 0x0f0f12fa, dye: (1.0, [0; 5], [0; 5]), keep: Value::Null,
            names: HashMap::new(), pins: Vec::new(), run: Vec::new(), alive: HashSet::new(), ours: HashSet::new(), scent: (0, false), aside: Vec::new(), strip: false, bare: false, off: Vec::new(), tile: None, recast: now - PROOF, night: night(), front: 0, signs: HashMap::new(), lively: true, stacks: Vec::new(), files: HashMap::new(), fan: Default::default(), groups: HashMap::new(), group: String::new(), into: None, near: None, snow: Default::default(), walk: Default::default(), line: Default::default(), slow: false, zero: now, lang: String::new(), ready: false, gone: false, icons: HashMap::new(), icon_cold: Default::default(), asked: HashMap::new(),
            items: Vec::new(), order: Vec::new(), born: 0, left: 0.0, width: 0.0, left0: 0.0, width0: 0.0, tight: 1.0,
            over: false, mouse: None, at: (-1.0, -1.0), eye: None, wake: 0.0, drag: None, press: None, hot: None, warm: HashMap::new(), firm: HashMap::new(), hits: Vec::new(),
            up: false, slide: Glide::at(0.0), probe: None, held: None, area: [0; 4],
            leaf: Default::default(), at_x: [0.0; 7], rows: Vec::new(), menu_key: String::new(), marks: Vec::new(), out: None, out_was: 0,
            #[cfg(debug_assertions)]
            out_test: false,
            cap: Default::default(), cap_k: Glide::at(0.0), clicks: (0, 0, None),
            peek: None, peek_was: String::new(), want: None, was: None, day: 0, shots: Vec::new(), thumbs: None, month: 0, month_k: Glide::at(0.0), month_at: None, feasts: days::here(), feast: Default::default(), feast_k: Glide::at(1.0), q: Quick::default(), tip: Default::default(),
            later: Later::default(), last: now, live: true, refit: true, next: None, soon: None, fixed: None,
            #[cfg(debug_assertions)]
            sent: Default::default(),
            #[cfg(debug_assertions)]
            paces: Vec::new(),
            #[cfg(debug_assertions)]
            back: None,
        };
        (v.walk.busy, v.walk.music) = window::mood();
        v.kept(&keep);
        v
    }

    fn act(&self, v: Value) {
        // картинки и списки док просит сам, остальное нажал человек
        if let Some(what) = v["do"].as_str().filter(|d| !["icon", "icons", "piles", "pins", "stacks"].contains(d)) {
            crate::log::more::used(&format!("док.{what}"));
        }
        #[cfg(debug_assertions)]
        self.sent.borrow_mut().push(v.clone());
        (self.act)(v);
    }

    fn dock(&self, what: &str) {
        self.act(json!({"t": "dock", "do": what}));
    }

    fn leaf(&self, p: Pop) -> &Leaf {
        &self.leaf[p as usize]
    }

    /// Открытая карточка: одновременно бывает только одна.
    fn open(&self) -> Option<Pop> {
        POPS.into_iter().find(|p| self.leaf(*p).on)
    }

    /// Единица размера в карточках: панель бывает мельче, а текст в них остаётся обычным.
    fn em(&self, v: f32) -> f32 {
        v * 13.0 / self.z
    }

    fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.key == key)
    }

    fn item_mut(&mut self, key: &str) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.key == key)
    }

    fn wins<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Win> {
        self.run.iter().filter(move |w| w.key == key)
    }

    // ---------- вид ----------

    /// Краски панели по порядку: верх, низ, буквы выбранного, заливка, карточки.
    fn paints(&mut self) -> [&mut C; 5] {
        let [top, low] = &mut self.tint;
        [top, low, &mut self.blue, &mut self.fill, &mut self.card]
    }

    /// Закреплённые, цвета и размер: их выбирают в островке.
    fn kept(&mut self, m: &Value) {
        let was = self.paints().map(|c| *c);
        let n = |v: &Value, or: usize| v.as_u64().unwrap_or(or as u64) as usize;
        if self.drag.is_none() && m["pins"].is_array() {
            self.unpack(m["pins"].as_array().into_iter().flatten().map(text).collect());
        }
        let (look, dock) = (&m["look"], &m["dock"]);
        self.off = m["off"].as_array().into_iter().flatten().map(text).collect();
        self.lively = dock["live"] != false;
        // при проверках всё новое включают явно
        let plain = crate::view::window::quiet();
        self.snow.on = if plain { dock["snow"] == true } else { dock["snow"] != false };
        self.bare = if plain { dock["bare"] == true } else { dock["bare"] != false };
        self.stacks = dock["stacks"].as_array().map_or_else(|| if plain { Vec::new() } else { vec!["*downloads".into()] }, |l| l.iter().map(text).filter(|k| k.starts_with('*')).collect());
        const TINTS: [u32; 6] = [0, 0x18191e, 0x0c1533, 0x20112f, 0x0a2019, 0x0b0b0f];
        // цвет от обоев идёт за готовыми
        let own = Tint::read(&m["tint"]).unwrap_or(tint::GRAY);
        let (bg, acc) = (n(&look["bg"], 0), n(&look["acc"], 0));
        let t = if bg == 6 { own.deep & !255 } else { TINTS.get(bg).copied().unwrap_or(0) << 8 };
        self.tint = match n(&look["bg"], 0) {
            0 => [0x17171bf2, 0x060608f2],
            5 => [t | 0xc4, t | 0xb0],
            _ => [crate::paint::mix(t | 0xff, 0xffffffff, 0.1), t | 0xff],
        };
        self.card = if bg == 6 { own.deep & !255 | 0xfa } else { 0x0f0f12fa };
        self.blue = if acc == 6 { own.acc } else { tint::ACCENTS.get(acc).copied().unwrap_or(tint::ACCENTS[0]) };
        self.fill = match acc {
            6 => own.mid,
            1..6 => Tint::of(self.blue).mid,
            _ => 0x3b82f6ff,
        };
        let tile = match dock["paint"].as_str() {
            Some("one") => Some(Dye::One(self.blue >> 8)),
            Some("glass") => Some(Dye::Glass),
            _ => (dock["shape"] == "even").then_some(Dye::Own { night: self.night }),
        };
        // сменили вид на глазах: краски перетекают вместе с островком, за те же 0,9 с
        let new = self.paints().map(|c| *c);
        if self.keep.is_null() || self.calm || was == new {
            self.dye.0 = 1.0;
        } else {
            // те же краски прислали ещё раз: переход продолжается, а не начинается заново
            if self.dye.0 >= 1.0 || self.dye.2 != new {
                self.dye = (0.0, was, new);
            }
            self.paints().into_iter().zip(was).for_each(|(c, old)| *c = old);
        }
        if std::mem::replace(&mut self.tile, tile) != tile {
            self.gather();
            self.recast = Instant::now();
        }
        self.pour(dock["pour"] != false);
        self.hide = dock["hide"] != false;
        self.contrast_marks = dock["contrast-marks"] == true;
        self.z = SIZES.get(n(&dock["size"], 1)).copied().unwrap_or(0.8);
        self.grow = GROWS.get(n(&dock["grow"], 2)).copied().unwrap_or(GROWS[2]);
        let strip = dock["tray"] == "dock";
        if strip != self.strip {
            self.shut();
            self.strip = strip;
            // без стрелки список нужен всегда, а не пока открыта карточка
            self.act(json!({"t": "dock", "do": "tray", "on": strip}));
        }
        // поменяли вид самой панели: показать, что получилось
        if !self.keep.is_null() && self.keep["dock"] != *dock {
            self.show_off(1800);
        }
        self.walk_kept(&m["pet"]);
        self.keep = m.clone();
        (self.live, self.refit) = (true, true);
    }

    /// Показать панель ненадолго без курсора.
    fn show_off(&mut self, ms: u64) {
        self.later.early = Some(Instant::now() + Duration::from_millis(ms));
        self.reveal();
    }

    /// Кадр нарисован за `ms`. Пока экран не ответил ровно, панель стоит за краем, и в этом кадре её не видно.
    fn probed(&mut self, ms: f32) {
        let Some(p) = &mut self.probe else { return };
        p.worst = p.worst.max(ms);
        if ms > SLOW {
            p.calm = None;
        }
        self.live = true;
        if p.calm.get_or_insert_with(Instant::now).elapsed() >= EVEN || p.from.elapsed() >= ENOUGH {
            if p.worst > 100.0 {
                crate::log::note(format!("после игры экран стоял {:.0} мс, док подождал", p.worst));
            }
            self.probe = None;
        }
    }

    /// Спрятанная панель выезжает к курсору у нижнего края и на пустом рабочем столе.
    fn reveal(&mut self) {
        let need = !self.gone && (!self.hide || self.over || self.out.is_some() || self.open().is_some() || self.drag.is_some() || self.later.early.is_some() || !self.ready || self.front == 0);
        // срок не продлеваем: заголовок окна может меняться без конца, и панель не ушла бы никогда
        let down = self.later.down.take();
        if need {
            self.lift(self.ready);
        } else if self.gone {
            self.lift(false);
        } else if self.up {
            self.later.down = down.or_else(|| Some(Instant::now() + LEAVE));
        }
    }

    fn lift(&mut self, on: bool) {
        if self.up != on {
            (self.live, self.up) = (true, on);
            if on {
                self.dock("seen");
            }
        }
    }

    // ---------- из чего состоит панель ----------

    fn wanted(&self) -> Vec<String> {
        let held = self.drag.as_ref().map(|d| &d.key);
        let pins: Vec<&String> = self.pins.iter().filter(|k| self.names.contains_key(*k) || k.starts_with("|u") || self.groups.contains_key(*k) || held == Some(k)).collect();
        let mut run: Vec<&String> = Vec::new();
        for w in &self.run {
            if !w.key.starts_with('#') && !pins.contains(&&w.key) && !run.contains(&&w.key) {
                run.push(&w.key);
            }
        }
        for (_, k, _) in self.aside.iter().filter(|_| self.strip) {
            if !pins.contains(&k) && !run.contains(&k) {
                run.push(k);
            }
        }
        // новые программы встают в конец и потом места не меняют
        run.sort_by_key(|k| self.item(k).map_or(u64::MAX, |i| i.born));
        let fixed = |l: &[&str]| l.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let mut all = fixed(&["#start", "#files", "|1"]);
        all.extend(pins.into_iter().cloned());
        if !run.is_empty() {
            all.push("|2".into());
            all.extend(run.into_iter().cloned());
        }
        if !self.stacks.is_empty() {
            all.push("|4".into());
            all.extend(self.stacks.iter().cloned());
        }
        all.extend(fixed(&["|3", "#tasks", "#tray", "#lang", "#quick", "#clock", "#bare"]));
        all.retain(|k| (!self.strip || k != "#tray") && (self.bare || k != "#bare") && !self.off.contains(k));
        all
    }

    /// Номер значка у часов, если программа показана в доке вместо него.
    fn beside(&self, key: &str) -> Option<u32> {
        self.aside.iter().find(|a| self.strip && a.1 == key).map(|a| a.0)
    }

    /// Сверяет значки со списком окон и закреплёнными.
    fn gather(&mut self) {
        let list = self.wanted();
        let before: Vec<(String, f32)> = self.items.iter().map(|i| (i.key.clone(), i.x)).collect();
        let swapped = self.drag.is_some() && list != self.order;
        self.order = list.clone();
        for i in &mut self.items {
            i.gone = !list.contains(&i.key);
        }
        let first = self.items.is_empty();
        for (n, k) in list.iter().enumerate() {
            if self.item(k).is_none() {
                let (sep, tool) = (k.starts_with('|'), Tool::of(k));
                self.born += 1;
                self.items.push(Item {
                    key: k.clone(), tool, sep, name: tool.map(|t| t.name().into()).unwrap_or_default(), a: first as u8 as f32, gone: false, at: 0.0, born: self.born,
                    x: 0.0, w: 0.0, s: 1.0, r0: 0.0, w0: 0.0, off: Glide::at(0.0), lift: 0.0, hot: 0.0, warm: 0.0, firm: 0.0, gulp: 0.0, hop: None, jumps: 0, wait: None,
                    run: false, front: false, small: false, back: false, dot: Glide::at(0.0), wide: Glide::at(SMALL), live: Default::default(), take: 0.0,
                });
            }
            if k.starts_with(['*', '+']) {
                let name = if k.starts_with('*') { crate::piles::title(k) } else { self.inside(k) };
                let all = || self.groups.get(k).into_iter().flatten().flat_map(|k| self.wins(k));
                let (run, small) = (all().next().is_some(), all().all(|w| w.small));
                if let Some(i) = self.item_mut(k) {
                    (i.at, i.name, i.run, i.small) = (n as f32, name, run, small);
                }
                continue;
            }
            let (run, front, small) = (self.wins(k).next().is_some(), self.wins(k).any(|w| w.h == self.front), self.wins(k).all(|w| w.small));
            let name = self.names.get(k).cloned().or_else(|| self.wins(k).next().map(|w| w.name.clone())).or_else(|| self.aside.iter().find(|a| a.1 == *k).map(|a| a.2.clone())).unwrap_or_default();
            let back = !run && (self.alive.contains(k) || self.aside.iter().any(|a| a.1 == *k));
            let Some(i) = self.item_mut(k) else { continue };
            i.at = n as f32;
            (i.run, i.front, i.small) = (run, front, small);
            if i.sep || i.tool.is_some() {
                continue;
            }
            (i.name, i.back) = (name, back);
            if run {
                i.wait = None;
            }
        }
        // значки просим точно под размер в покое и под самое большое увеличение. Папка стоит в доке раньше,
        // чем пришли названия программ, а до них просьбу никто не слышит
        let k = ICON * self.spot.scale as f32 * self.z;
        let sides = [k.round() as u32, (k * (1.0 + GROWS[2])).round() as u32, self.tile.map_or(0, Dye::code)];
        let need: Vec<&String> = list.iter().chain(self.groups.values().flatten()).filter(|k| !k.starts_with(['#', '|', '+']) && !(self.names.is_empty() && k.starts_with('*')) && self.asked.get(*k) != Some(&sides)).collect();
        if !need.is_empty() {
            self.act(json!({"t": "dock", "do": "icons", "ids": need, "sides": sides[..2], "tile": sides[2]}));
            for k in need.into_iter().cloned().collect::<Vec<_>>() {
                self.asked.insert(k, sides);
            }
        }
        self.trim_icons();
        self.piles();
        self.mark();
        if swapped {
            self.layout();
            for (k, x) in before {
                if let Some(i) = self.item_mut(&k) {
                    i.off.x += x - i.x;
                }
            }
        }
        self.live = true;
    }

    // ---------- увеличение под курсором ----------

    /// Растягиваем саму линейку, а не значки по одному: `u` это место без увеличения, `at(u)` место с ним (интеграл
    /// от cos²). Точка под курсором стоит на месте, а края панели неподвижны, что бы ни было под курсором. Когда размер
    /// считался у каждого значка отдельно, разделители не росли, и на каждом из них вся панель сдвигалась.
    fn layout(&mut self) {
        let mut all: Vec<usize> = (0..self.items.len()).filter(|n| !self.items[*n].gone || self.items[*n].a > 0.01).collect();
        // уходящий остаётся сразу за тем местом, где стоял
        let place = |i: &Item| if i.gone { i.at + 0.5 } else { i.at };
        all.sort_by(|a, b| place(&self.items[*a]).total_cmp(&place(&self.items[*b])));
        let mut total = 0.0;
        for n in &all {
            let i = &mut self.items[*n];
            (i.w0, i.r0) = (i.room() * i.a, total);
            total += i.w0;
        }
        // программ больше, чем помещается: значки становятся меньше, а «Пуск» и часы остаются на экране
        let room = self.w - 34.0 - REACH * self.grow;
        self.tight = if total > room { room / total } else { 1.0 };
        if self.tight < 1.0 {
            for n in &all {
                let i = &mut self.items[*n];
                (i.w0, i.r0) = (i.w0 * self.tight, i.r0 * self.tight);
            }
            total = room;
        }
        let left0 = self.w / 2.0 - total / 2.0;
        let (m, g) = self.eye.map_or((0.0, 0.0), |e| ((e - left0).clamp(0.0, total), self.grow * self.wake));
        let line = Line { left: left0, m, g };
        let at = |u: f32| line.at(u);
        self.line = line;
        for n in &all {
            let i = &mut self.items[*n];
            let (a, b) = (at(i.r0), at(i.r0 + i.w0));
            let s = if i.w0 > 0.01 { (b - a) / i.w0 } else { 1.0 };
            (i.w, i.x) = (b - a, (a + b) / 2.0);
            i.s = if i.sep { 1.0 } else if i.tool == Some(Tool::Clock) { 1.0 + (s - 1.0) * 0.4 } else { s } * if i.sep { 1.0 } else { self.tight };
        }
        (self.left, self.width, self.left0, self.width0) = (at(0.0), at(total) - at(0.0), left0, total);
    }

    /// Значок под курсором.
    fn under(&self) -> Option<&Item> {
        let x = self.mouse.filter(|_| self.over && !self.walk.touch)?;
        self.items.iter().find(|i| !i.gone && (!i.sep || i.key.starts_with("|u")) && (x - i.x).abs() <= i.w / 2.0)
    }

    /// Всё, что меняется со временем, на `dt` секунд вперёд.
    fn step(&mut self, now: Instant, dt: f32) {
        let mut busy = false;
        let calm = self.calm;
        let mut near = |v: &mut f32, to: f32, speed: f32| {
            let n = if calm { to } else { to + (*v - to) * (-dt * speed).exp() };
            *v = if (n - to).abs() < 0.001 { to } else { n };
            busy |= *v != to;
        };
        let carried = self.drag.as_ref().filter(|d| d.moved).map(|d| d.key.clone());
        // пока значок несут, увеличения нет: места стоят ровно, и видно, куда он встанет
        let open = self.leaf.iter().enumerate().any(|(n, l)| l.on && n != Pop::Peek as usize);
        // курсор на питомце: значки замирают как есть, иначе он уезжал бы из-под курсора вместе с ними
        let goal = if self.walk.touch { self.wake } else { (self.over && carried.is_none() && !open && self.up) as u8 as f32 };
        near(&mut self.wake, goal, 13.0);
        if self.wake == 0.0 && !self.over {
            self.mouse = None;
        }
        self.eye = match (self.mouse, self.eye) {
            (None, _) => None,
            (Some(m), None) => Some(m),
            (Some(m), Some(_)) if self.wake < 0.02 => Some(m),
            (Some(m), Some(mut e)) => {
                near(&mut e, m, 26.0);
                Some(if (e - m).abs() < 0.05 { m } else { e })
            }
        };
        for i in &mut self.items {
            near(&mut i.a, !i.gone as u8 as f32, 11.0);
        }
        let many = self.items.len();
        self.items.retain(|i| !i.gone || i.a >= 0.01);
        if self.items.len() < many {
            self.trim_icons();
        }
        self.layout();
        // без увеличения значок под курсором просто приподнимается
        let under = self.under().map(|i| i.key.clone());
        let hop = under.clone().filter(|_| self.grow == 0.0 && self.wake > 0.0);
        let mouse = self.mouse;
        let pressed = self.press.as_ref().and_then(|p| p.2.as_ref()).filter(|_| carried.is_none());
        if let Some(d) = self.drag.as_mut().filter(|d| d.moved) {
            near(&mut d.grab, 0.0, 12.0);
            let to = mouse.map(|m| m - d.grab);
            if let (Some(i), Some(to)) = (self.items.iter_mut().find(|i| i.key == d.key), to) {
                i.off = Glide::at(to - i.x); // взятый значок едет за курсором
            }
        }
        let (mut moving, mut landed) = (false, Vec::new());
        self.slow = false;
        for i in &mut self.items {
            near(&mut i.take, (self.into.as_ref() == Some(&i.key)) as u8 as f32, 18.0);
            if i.gulp > 0.0 {
                i.gulp = if calm { 0.0 } else { (i.gulp - dt * 3.6).max(0.0) };
                moving = true;
            }
            moving |= i.live.go(dt, calm);
            self.slow |= i.live.runs() && !calm;
            let mine = carried.as_ref() == Some(&i.key);
            near(&mut i.lift, mine as u8 as f32, 16.0);
            near(&mut i.hot, (hop.as_ref() == Some(&i.key)) as u8 as f32, 18.0);
            near(&mut i.warm, (under.as_ref() == Some(&i.key)) as u8 as f32, 20.0);
            near(&mut i.firm, (pressed.is_some() && pressed == under.as_ref() && pressed == Some(&i.key)) as u8 as f32, 30.0);
            if calm {
                (i.dot, i.wide) = (Glide::at((i.run || i.back) as u8 as f32), Glide::at(i.long()));
                if !mine {
                    i.off = Glide::at(0.0);
                }
            } else {
                moving |= i.dot.go((i.run || i.back) as u8 as f32, dt, 16.0) | i.wide.go(i.long(), dt, 16.0);
                moving |= !mine && i.off.go(0.0, dt, 19.0);
            }
            if i.wait.is_some_and(|t| now >= t) {
                i.wait = None;
            }
            // прыжки кончаются только на земле
            if let Some(t) = i.hop {
                let n = ((now - t).as_secs_f32() / HOP) as u32;
                if n > i.jumps {
                    i.jumps = n;
                    landed.push(i.x);
                    if i.wait.is_none() {
                        i.hop = None;
                    }
                }
                moving = true;
            }
        }
        let up = (self.up && self.probe.is_none()) as u8 as f32;
        if calm {
            self.slide = Glide::at(up);
        } else {
            moving |= self.slide.go(up, dt, if self.up { 14.0 } else { 17.0 });
        }
        let mut closed = false;
        for (l, to) in self.leaf.iter_mut().zip(self.at_x) {
            let fading = !l.on && l.k.x > 0.0;
            if calm {
                (l.k, l.x) = (Glide::at(l.on as u8 as f32), Glide::at(to));
            } else {
                moving |= l.k.go(l.on as u8 as f32, dt, if l.on { 24.0 } else { 30.0 }) | l.x.go(to, dt, 22.0);
            }
            closed |= fading && l.k.x <= 0.0;
        }
        if closed {
            self.trim_icons();
        }
        for (n, on) in [self.q.radio[0], self.q.radio[1], self.q.wire].into_iter().enumerate() {
            let to = (on == Some(true)) as u8 as f32;
            if calm {
                self.q.tile_k[n] = Glide::at(to);
            } else {
                moving |= self.q.tile_k[n].go(to, dt, 18.0);
            }
        }
        for n in 0..2 {
            let q = &mut self.q;
            let level = q.level[n].unwrap_or(0) as f32; // без звука полоса остаётся на месте, перечёркнут значок
            if calm {

                (q.fold_k[n], q.scroll[n], q.level_k[n]) = (Glide::at(q.fold[n] as u8 as f32), Glide::at(q.scroll_to[n]), Glide::at(level));
            } else {

                moving |= q.fold_k[n].go(q.fold[n] as u8 as f32, dt, 18.0) | q.scroll[n].go(q.scroll_to[n], dt, 28.0) | q.level_k[n].go(level, dt, 40.0);
            }
        }
        let (held, hot) = (self.press.as_ref().and_then(|p| p.1).filter(|i| self.hot == Some(*i)), self.hot);
        for (map, on, up, down) in [(&mut self.warm, hot, 42.0, 22.0), (&mut self.firm, held, 40.0, 16.0)] {
            if let Some(id) = on {
                map.entry(id).or_default();
            }
            map.retain(|id, g| {
                let me = on == Some(*id);
                moving |= g.go(me as u8 as f32, dt, if me { up } else { down });
                me || g.x > 0.001
            });
        }
        if calm {
            self.month_k = Glide::at(0.0);
        }
        if self.feasts && self.leaf(Pop::Cal).on {
            let want = self.feast_line();
            if want != self.feast[0] {
                // карточка только открылась: менять ещё нечего
                self.feast_k = Glide::at(if calm || self.leaf(Pop::Cal).k.x < 0.1 { 1.0 } else { 0.0 });
                self.feast = [want, std::mem::take(&mut self.feast[0])];
            }
        }
        moving |= self.feast_k.go(1.0, dt, 14.0);
        for i in self.icons.values_mut().filter(|i| i.was.is_some()) {
            i.seen = if calm { 1.0 } else { i.seen + dt / 0.45 };
            if i.seen >= 1.0 {
                i.was = None;
            }
            moving = true;
        }
        moving |= self.month_k.go(0.0, dt, 15.0) | self.cap_k.go(self.cap.1 as u8 as f32, dt, 20.0) | self.tip.k.go(self.tip.on as u8 as f32, dt, 28.0);
        moving |= self.fan.go(self.leaf[Pop::Fan as usize].on, now, dt, calm);
        if self.dye.0 < 1.0 {
            self.dye.0 = (self.dye.0 + dt / 0.9).min(1.0);
            let (k, a, b) = (bend(EASE_BOTH, self.dye.0), self.dye.1, self.dye.2);
            self.paints().into_iter().zip(a).zip(b).for_each(|((c, a), b)| *c = crate::paint::mix(a, b, k));
            moving = true;
        }
        self.live |= busy | moving;
        // значок приземлился: с панели над ним осыпается снег
        landed.into_iter().for_each(|x| self.shake(x, 26.0, 0.7, (0.0, -25.0)));
        self.flakes();
        // курсор замер, а значки под ним разъехались: миниатюры нужны от того, что под ним теперь
        let under = self.under().map(|i| i.key.clone());
        if under != self.was {
            self.was = under;
            if self.over {
                self.peer(self.leaf(Pop::Peek).on && self.hit(self.at.0, self.at.1).is_some());
            }
        }
        // наступил новый день: календарь возвращается к нынешнему месяцу
        let day = self.time().day as u32;
        if std::mem::replace(&mut self.day, day) != day {
            self.month = 0;
        }
        // гуляет один питомец: частоты быстрого экрана ему не нужно
        let (strolls, all) = (self.stroll(now), self.live);
        self.live |= strolls;
        if let Some(p) = &mut self.p {
            p.pace = if strolls && !all { self.walk.pace } else { 1 };
        }
    }

    // ---------- нажатия по самой панели ----------

    fn pressed(&mut self, key: &str) {
        match key.as_bytes().first() {
            Some(b'|') => return,
            Some(b'*') => return self.pop(Pop::Fan, Some(key)),
            Some(b'+') => return self.pop(Pop::Group, Some(key)),
            _ => {}
        }
        let (tool, now) = (Tool::of(key), Instant::now());
        let open: Vec<i64> = self.wins(key).map(|w| w.h).collect();
        match tool {
            Some(Tool::Quick) => return self.pop(Pop::Quick, Some(key)),
            Some(Tool::Tray) => return self.pop(Pop::Tray, Some(key)),
            Some(Tool::Clock) => return self.pop(Pop::Cal, Some(key)),
            // своё открытое окно ведёт себя как любая программа
            Some(Tool::Files | Tool::Tasks) if open.is_empty() => return self.act(json!({"t": &key[1..]})),
            Some(Tool::Start | Tool::Lang | Tool::Bare) => {
                self.dock(&key[1..]);
                if tool == Some(Tool::Start) {
                    self.jump(key, now);
                }
                return;
            }
            _ => {}
        }
        if open.is_empty() {
            // программу без ярлыка будим её же значком: второй запуск мог бы открыть вторую копию
            if let Some(id) = self.beside(key).filter(|_| !self.names.contains_key(key)) {
                self.poke(id, 0);
                return self.jump(key, now);
            }
            self.act(json!({"t": "dock", "do": "launch", "id": key}));
            if let Some(i) = self.item_mut(key) {
                i.wait = Some(now + Duration::from_secs(5));
            }
            return self.jump(key, now);
        }
        if let Some((h, min)) = self.aimed(key) {
            self.act(json!({"t": "dock", "do": if min { "min" } else { "show" }, "h": h}));
        }
    }

    /// Какое из окон программы тронет щелчок по её значку. `true`: свернёт его, иначе покажет.
    fn aimed(&self, key: &str) -> Option<(i64, bool)> {
        let open: Vec<i64> = self.wins(key).map(|w| w.h).collect();
        if !open.contains(&self.front) {
            return Some((*open.first()?, false));
        }
        Some((*open.last()?, open.len() == 1)) // по кругу: самое давнее из окон
    }

    /// Курсор на значке: картинка окна будет готова ещё до щелчка, и движение начнётся сразу.
    fn sniff(&mut self) {
        let free = self.over && self.tall - self.at.1 < 96.0 && !self.drag.as_ref().is_some_and(|d| d.moved);
        let to = self.under().filter(|_| free).and_then(|i| self.aimed(&i.key)).unwrap_or((0, false));
        if std::mem::replace(&mut self.scent, to) != to {
            crate::pour::soon(to.0 as isize, to.1);
        }
    }

    fn jump(&mut self, key: &str, now: Instant) {
        if self.calm {
            return;
        }
        if let Some(i) = self.item_mut(key) {
            (i.hop, i.jumps) = (Some(now), 0);
        }
        self.live = true;
    }

    fn set_pins(&mut self, pins: Vec<String>) {
        self.pins = pins;
        self.act(json!({"t": "dock", "do": "pins", "list": self.packed()}));
    }

    // ---------- карточки ----------

    /// Открывает карточку у значка, а если она уже открыта, закрывает.
    fn pop(&mut self, what: Pop, key: Option<&str>) {
        if self.leaf(what).on && what != Pop::Peek {
            return self.shut();
        }
        let Some(x) = self.above(key.unwrap_or(""), what) else { return };
        self.close(if what == Pop::Peek { Some(Pop::Peek) } else { None });
        match what {
            Pop::Menu => self.rows = self.menu(key.unwrap_or("")),
            Pop::Quick => {
                self.act(json!({"t": "dock", "do": "quick", "on": true}));
                self.later.poll = Some(Instant::now() + Duration::from_secs(3));
            }
            Pop::Tray => self.act(json!({"t": "dock", "do": "tray", "on": true})),
            Pop::Cal => self.month = 0,
            Pop::Fan => self.unfold(key.unwrap_or(""), x),
            Pop::Group => self.group = key.unwrap_or("").into(),
            Pop::Peek => {
                let key = key.unwrap_or("").to_string();
                self.shots = self.wins(&key).map(|w| (w.h, w.title.clone())).collect();
                self.peek_was = key.clone();
                self.peek = Some(key);
                self.thumbs = Some(Vec::new());
                // место картинки известно, когда карточка доехала
                self.later.shots = Some(Instant::now() + Duration::from_millis(if self.calm { 30 } else { 330 }));
            }
        }
        let (w, h) = self.measure(what);
        // веер стоит над своим значком, названия слева от него
        let to = if what == Pop::Fan { (x + self.em(2.4) - w).min(self.w - w - 6.0).max(6.0) } else { self.fit(x, w) };
        let l = &mut self.leaf[what as usize];
        // переезд между значками плавный, а новая карточка появляется на месте
        if l.k.x < 0.05 || !l.on {
            l.x = Glide::at(to);
        }
        (l.on, l.w, l.h) = (true, w, h);
        self.at_x[what as usize] = to;
        self.reveal();
        self.live = true;
    }

    /// Над чем встаёт карточка. С открытой карточкой увеличения нет, поэтому берём место значка без него.
    fn above(&self, key: &str, what: Pop) -> Option<f32> {
        if key == SELF {
            return Some(self.at.0);
        }
        self.near.filter(|_| what == Pop::Menu).or_else(|| self.item(key).map(|i| if what == Pop::Peek { i.x } else { self.left0 + i.r0 + i.w0 / 2.0 }))
    }

    fn fit(&self, x: f32, w: f32) -> f32 {
        (x - w / 2.0).min(self.w - w - 6.0).max(6.0)
    }

    /// Закрывает всё, кроме `but`.
    fn close(&mut self, but: Option<Pop>) {
        for p in POPS {
            if Some(p) == but || !self.leaf(p).on {
                continue;
            }
            self.leaf[p as usize].on = false;
            match p {
                Pop::Menu | Pop::Cal | Pop::Fan | Pop::Group => {}
                Pop::Quick => {
                    self.act(json!({"t": "dock", "do": "quick", "on": false}));
                    self.later.poll = None;
                    self.q.fold = [false; 2];
                    self.q.held = None;
                }
                Pop::Tray => self.act(json!({"t": "dock", "do": "tray", "on": false})),
                Pop::Peek => {
                    self.thumbs = Some(Vec::new());
                    self.later.shots = None;
                    self.peek = None;
                }
            }
        }
        self.later.peek = None;
        self.live = true;
    }

    fn shut(&mut self) {
        self.close(None);
        self.reveal();
    }

    fn menu(&mut self, key: &str) -> Vec<Row> {
        self.menu_key = key.into();
        if key == SELF {
            let row = |text: &str, deed| Row { text: text.into(), deed };
            let home = self.walk.touch.then(|| row(t!("Отправить питомца домой", "Send the pet home"), Deed::Ask("home")));
            let own = [
                row(t!("Свернуть все окна", "Minimize all windows"), Deed::Ask("bare")),
                row(t!("Диспетчер задач", "Task manager"), Deed::Ask("tasks")),
                row("", Deed::Line),
                row(t!("Настроить док", "Set up the dock"), Deed::Ask("tune")),
                row(t!("Вернуть панель Windows", "Bring the Windows taskbar back"), Deed::Ask("plain")),
            ];
            return home.into_iter().chain(own).collect();
        }
        let mut all: Vec<Row> = self.wins(key).take(5).map(|w| Row { text: w.title.clone(), deed: Deed::Show(w.h) }).collect();
        let n = self.wins(key).count();
        let visible = self.wins(key).any(|w| !w.small && w.h != 0);
        let mut put = |t: &str, deed| all.push(Row { text: t.into(), deed });
        match key.as_bytes().first() {
            Some(b'|') => put(t!("Убрать черту", "Remove the divider"), Deed::Rule),
            Some(b'+') => put(t!("Разобрать папку", "Ungroup the folder"), Deed::Fold),
            Some(b'*') => {
                put(t!("Открыть папку", "Open the folder"), Deed::Whole);
                put(t!("Убрать из дока", "Remove from the dock"), Deed::Drop);
            }
            _ => {}
        }
        if key.starts_with(['|', '+', '*']) {
            return all;
        }
        if n > 0 {
            put("", Deed::Line);
        }
        // программу без ярлыка тоже можно закрепить: запоминаем её саму
        let listed = self.names.contains_key(key);
        if listed && n > 0 {
            put(t!("Новое окно", "New window"), Deed::Launch);
        }
        let grouped = self.near.is_some() && self.groups.values().flatten().any(|k| k == key);
        if !grouped && (listed || is_exe(key)) {
            put(if self.pins.iter().any(|p| p == key) { t!("Открепить", "Unpin") } else { t!("Закрепить", "Pin") }, Deed::Pin);
        }
        if visible {
            put(if n > 1 { t!("Свернуть окна", "Minimize windows") } else { t!("Свернуть", "Minimize") }, Deed::Minimize);
        }
        if n > 0 {
            put(if n > 1 { t!("Закрыть все окна", "Close all windows") } else { t!("Закрыть", "Close") }, Deed::Close);
        }
        if let Some(id) = self.beside(key) {
            put(t!("Меню программы", "App menu"), Deed::Own(id));
        }
        // крестик такие программы только прячет, а без окон закрывать и вовсе нечего
        if self.ours.contains(key) && (n == 0 || self.aside.iter().any(|a| a.1 == key)) {
            put(t!("Закрыть полностью", "Quit"), Deed::Quit);
        }
        if let Some((g, _)) = self.groups.iter().find(|g| self.near.is_some() && g.1.iter().any(|k| k == key)) {
            if n > 0 || self.beside(key).is_some() {
                put("", Deed::Line);
            }
            put(t!("Вынуть из папки", "Take out of the folder"), Deed::Out(g.clone()));
        } else if self.pins.iter().any(|p| p == key) {
            put("", Deed::Line);
            put(t!("Собрать папку", "Make a folder"), Deed::Fold);
            put(t!("Черта справа", "Divider on the right"), Deed::Rule);
        }
        all
    }

    fn chose(&mut self, n: usize) {
        let key = self.menu_key.clone();
        match self.rows.get(n).map(|r| &r.deed) {
            Some(&Deed::Own(id)) => self.poke(id, 2),
            Some(Deed::Ask("tasks")) => self.act(json!({"t": "tasks"})),
            Some(Deed::Ask(what)) => self.dock(what),
            Some(Deed::Show(h)) => self.act(json!({"t": "dock", "do": "show", "h": h})),
            Some(Deed::Launch) => self.act(json!({"t": "dock", "do": "launch", "id": key})),
            Some(Deed::Minimize) => {
                let windows: Vec<i64> = self.wins(&key).filter(|w| !w.small && w.h != 0).map(|w| w.h).collect();
                if !windows.is_empty() {
                    self.act(json!({"t": "dock", "do": "min-app", "id": key, "list": windows}));
                }
            }
            Some(Deed::Close) => self.wins(&key).for_each(|w| self.act(json!({"t": "dock", "do": "close", "h": w.h}))),
            Some(Deed::Quit) => self.act(json!({"t": "dock", "do": "quit", "id": key})),
            Some(Deed::Pin) => {
                let (on, listed) = (self.pins.contains(&key), self.names.contains_key(&key));
                let mut pins = self.pins.clone();
                if on { pins.retain(|p| *p != key) } else { pins.push(key.clone()) }
                self.set_pins(pins);
                if is_exe(&key) && on == listed {
                    self.act(json!({"t": "dock", "do": "own", "id": key, "on": !on}));
                }
                if !on {
                    let name = self.item(&key).map(|i| i.name.clone()).unwrap_or_default();
                    self.names.entry(key).or_insert(name);
                }
                self.gather();
            }
            Some(Deed::Line) | None => return,
            Some(d) => {
                let out = if let Deed::Out(g) = d { Some(g.clone()) } else { None };
                let deed = match d {
                    Deed::Rule => 0,
                    Deed::Fold => 1,
                    Deed::Out(_) => 2,
                    Deed::Whole => 3,
                    _ => 4,
                };
                self.sorted(&key, deed, out);
            }
        }
        self.shut();
    }

    /// Название значка у часов под курсором; между соседними прежнее не гаснет, чтобы строка не мигала.
    fn caption(&mut self) {
        let name = match self.hot {
            Some(Id::Tray(id)) => self.marks.iter().find(|m| m.id == id).map(|m| m.tip.clone()),
            _ => None,
        };
        match name {
            Some(n) => {
                self.cap = (n, true);
                self.later.cap = None;
            }
            None if !self.cap.1 || self.cap.0.is_empty() => {
                self.cap = (if self.marks.is_empty() { t!("Пока пусто", "Empty for now") } else { t!("Значки программ", "App icons") }.into(), false);
            }
            None => self.later.cap = self.later.cap.or(Some(Instant::now() + Duration::from_millis(160))),
        }
        self.live = true;
    }

    /// Щелчок по значку у часов: дальше программа отвечает сама.
    fn poke(&mut self, n: u32, button: u8) {
        let now = Instant::now();
        let quick = button == 0 && self.clicks.0 == n && self.clicks.2.is_some_and(|t| now - t < window::double_time());
        self.clicks = (n, if quick { self.clicks.1 + 1 } else { 1 }, Some(now).filter(|_| button == 0));
        let double = button == 0 && self.clicks.1 % 2 == 0;
        (self.out, self.later.look) = (Some(now), Some(now + Duration::from_millis(700)));
        self.out_was = window::front();
        self.act(json!({"t": "dock", "do": "icon", "id": n, "button": button, "double": double}));
    }

    /// Нажали на что-то в карточке. `button`: 0 левая, 1 средняя, 2 правая.
    fn click(&mut self, id: Id, button: u8) {
        if let Id::Tray(n) = id {
            return self.poke(n, button);
        }
        if let (Id::Shot(n) | Id::ShotX(n), 0 | 1) = (id, button) {
            let Some((h, _)) = self.shots.get(n) else { return };
            let close = button == 1 || matches!(id, Id::ShotX(_));
            if let Some(n) = self.panes.iter().position(|p| close && p.h as i64 == *h) {
                self.stale.push((self.panes.remove(n).id, 3)); // окна сейчас не станет, а сквозь окошко был бы виден стол
            }
            self.act(json!({"t": "dock", "do": if close { "close" } else { "show" }, "h": h}));
            if !close {
                self.shut();
            }
            return;
        }
        match (id, button) {
            (Id::File(n), 0..=2) => return self.pick(n, button),
            (Id::App(n), 0..=2) => return self.inner(n, button),
            _ => {}
        }
        if button != 0 {
            return;
        }
        let page = |p: &str| if p.is_empty() { json!({"t": "dock", "do": "settings"}) } else { json!({"t": "dock", "do": "settings", "page": p}) };
        match id {
            Id::Menu(n) => self.chose(n),
            Id::Tile(wifi) => {
                let n = !wifi as usize;
                let on = self.q.radio[n] != Some(true);
                self.q.radio[n] = Some(on);
                self.q.note[n] = if on { t!("Включаю…", "Turning on…") } else { t!("Выключаю…", "Turning off…") }.into();
                if !on && wifi {
                    self.q.fold[0] = false;
                }
                self.act(json!({"t": "dock", "do": "radio", "wifi": wifi, "on": on}));
            }
            // включить и выключить карту можно только с правами администратора: открываем её страницу в Windows
            Id::Wire => {
                self.act(page("wire"));
                self.shut();
            }
            Id::More(nets) => {
                let n = !nets as usize;
                self.q.fold[1 - n] = false;
                self.q.fold[n] = !self.q.fold[n];
                self.q.scroll_to[n] = 0.0;
                if nets && self.q.fold[0] {
                    (self.q.nets, self.q.denied, self.q.joining) = (None, false, None);
                    self.dock("nets");
                }
            }
            // без доступа к местоположению вместо сетей две строки: разрешить и открыть список Windows
            Id::Net(n) if self.q.denied => {
                self.act(page(if n == 0 { "place" } else { "nets" }));
                self.shut();
            }
            Id::Net(n) => {
                let Some((_, profile, _, on)) = self.q.nets.as_ref().and_then(|l| l.get(n)).cloned() else { return };
                match profile {
                    _ if on => {}
                    Some(p) => {
                        self.q.joining = Some(n);
                        self.act(json!({"t": "dock", "do": "join", "name": p}));
                    }
                    // пароль новой сети спрашивает сама Windows
                    None => {
                        self.act(page("nets"));
                        self.shut();
                    }
                }
            }
            Id::Out(n) => {
                if let Some(o) = self.q.outs.get(n) {
                    self.act(json!({"t": "dock", "do": "output", "id": o.0}));
                }
            }
            Id::Mute => {
                self.q.mute = !self.q.mute;
                self.act(json!({"t": "mute", "on": self.q.mute}));
            }
            Id::All => {
                self.act(page(""));
                self.shut();
            }
            Id::TrayWin => {
                self.dock("windows");
                self.shut();
            }
            Id::CalNote => {
                self.dock("center");
                self.shut();
            }
            Id::CalGo(by) => self.turn_month(by),
            _ => {}
        }
        self.resize(); // раскрылся список: карточка стала выше
    }

    /// Строка под месяцем: особенный день под курсором, а без него ближайший праздник.
    fn feast_line(&self) -> (String, String) {
        let t = self.time();
        if let Some(Id::CalDay(n)) = self.hot {
            let d = days::of(n);
            return (d.name.unwrap_or(if d.free { t!("Выходной", "Day off") } else { t!("Рабочий день", "Working day") }).into(), Moment::from(n).short());
        }
        let today = t.number();
        if let Some(name) = days::of(today).name.filter(|n| self.month == 0 && *n == days::BREAK.t()) {
            // до какого дня отдыхаем
            let end = (today..).find(|n| !days::of(*n).free).unwrap_or(today + 1) - 1;
            return (name.into(), f!("до {}", "until {}", Moment::from(end).short()));
        }
        let Some((n, name)) = days::ahead(if self.month == 0 { today } else { t.moon(self.month).0 }) else { return Default::default() };
        let when = match n - today {
            0 => t!("сегодня", "today").into(),
            1 => t!("завтра", "tomorrow").into(),
            k @ 2..=30 if self.month == 0 => f!("через {k} {}", "in {k} {}", many(k as usize, t!("день", "day"), t!("дня", "days"), t!("дней", "days"))),
            _ => Moment::from(n).short(),
        };
        (name.into(), when)
    }

    fn turn_month(&mut self, by: i32) {
        if by == 0 && self.month == 0 {
            return;
        }
        self.month = if by == 0 { 0 } else { self.month + by };
        if by != 0 {
            self.month_k = Glide::at(by.signum() as f32);
        }
        self.live = true;
    }

    /// Ползунок под курсором `x`: громкость или яркость.
    fn drag_level(&mut self, vol: bool, x: f32, end: bool) {
        let Some(a) = self.hits.iter().find(|h| h.id == Id::Level(vol)).map(|h| h.a) else { return };
        let n = !vol as usize;
        if !end {
            self.q.level[n] = Some((((x - a.x) / a.w).clamp(0.0, 1.0) * 100.0).round() as i32);
            if vol {
                self.q.mute = false;
            }
        }
        let now = Instant::now();
        if end || self.q.sent.is_none_or(|t| now - t > Duration::from_millis(40)) {
            self.q.sent = Some(now);
            self.act(json!({"t": if vol { "volume" } else { "bright" }, "v": self.q.level[n].unwrap_or(0), "dock": true}));
        }
        self.live = true;
    }

    // ---------- мышь ----------

    fn hit(&self, x: f32, y: f32) -> Option<Id> {
        self.hits.iter().rev().find(|h| h.a.has(x, y)).map(|h| h.id)
    }

    fn aim(&mut self) {
        let hot = if self.over { self.hit(self.at.0, self.at.1) } else { None };
        if hot != self.hot {
            self.hot = hot;
            self.live = true;
            if self.leaf(Pop::Tray).on {
                self.caption();
            }
        }
    }

    fn moved(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        // над миниатюрами значок внизу остаётся крупным
        let shots = self.leaf(Pop::Peek).on && self.hit(x, y).is_some();
        if !shots {
            self.mouse = Some(x);
        }
        self.live = true;
        self.walk.touch = self.over && self.petted(x, y);
        self.aim();
        if let Some(vol) = self.q.held {
            return self.drag_level(vol, x, false);
        }
        self.peer(shots);
        self.sniff();
        let Some(d) = &self.drag else { return };
        if !d.moved && (x - d.x).hypot(y - d.y) <= 7.0 {
            return;
        }
        let key = d.key.clone();
        let Some(i) = self.item(&key).filter(|i| i.tool.is_none() && !i.key.starts_with('*')) else {
            self.drag = None; // кнопки островка стоят на своих местах
            return;
        };
        let grab = x - i.x - i.off.x;
        if let Some(d) = self.drag.as_mut().filter(|d| !d.moved) {
            (d.moved, d.grab) = (true, grab);
        }
        self.part();
    }

    /// Миниатюры: задержавшийся на значке курсор открывает их, а ушедший закрывает.
    fn peer(&mut self, shots: bool) {
        if shots {
            self.later.peek = None;
            return;
        }
        let busy = self.drag.is_some() || self.open().is_some_and(|p| p != Pop::Peek);
        let can = self.under().filter(|_| !busy && self.tall - self.at.1 < 96.0).map(|i| i.key.clone()).filter(|k| self.wins(k).next().is_some());
        if can == self.peek {
            self.later.peek = None;
        } else if self.later.peek.is_none() || self.want != can {
            let ms = match (&self.peek, &can) {
                (None, _) => 420,
                (_, Some(_)) => 90,
                _ => 240,
            };
            self.want = can;
            self.later.peek = Some(Instant::now() + Duration::from_millis(ms));
        }
    }

    /// Куда встанет значок: соседи расступаются, и на его месте остаётся пустая ячейка. Ячейки одинаковые и стоят на
    /// месте, поэтому берём ближайшую к курсору, с небольшим запасом, чтобы на границе соседи не метались.
    fn part(&mut self) {
        let (Some(d), Some(x)) = (&self.drag, self.mouse) else { return };
        let (key, old) = (d.key.clone(), d.pins.clone());
        self.layout();
        let at = |k: &str| self.order.iter().position(|o| o == k);
        let (one, two, three) = (at("|1").unwrap_or(0) + 1, at("|2"), at("|4").or(at("|3")).unwrap_or(self.order.len()));
        // над папкой соседи не расступаются: программу можно положить внутрь
        let app = self.names.contains_key(&key) || is_exe(&key);
        self.into = self.items.iter().find(|i| app && i.key.starts_with('+') && !i.gone && (x - i.x).abs() < i.w * 0.42).map(|i| i.key.clone());
        if self.into.is_some() {
            return;
        }
        let pins = self.order[one..two.unwrap_or(three)].to_vec();
        let run = two.map_or(Vec::new(), |t| self.order[t + 1..three].to_vec());
        let first = |k: &str| self.left0 + self.item(k).map_or(0.0, |i| i.r0);
        // свою ячейку программа из второй половины получает, только когда её принесли к закреплённым
        let from = pins.first().map_or_else(|| first("|1") + 15.0, |p| first(p));
        // черта уже значка, поэтому ячейки бывают разные
        let wide = |k: &String| self.item(k).map_or(SLOT, |i| i.room()) * self.tight;
        let own = wide(&key);
        let to = from + pins.iter().map(wide).sum::<f32>();
        let here = old.contains(&key) || (self.names.contains_key(&key) || is_exe(&key)) && x < to + if pins.contains(&key) { 4.0 } else { -4.0 };
        let slot = |list: &[String], start: f32| {
            let now = list.iter().position(|k| *k == key);
            let mut at = start + own / 2.0;
            let mut far = vec![(x - at).abs()];
            for k in list.iter().filter(|k| **k != key) {
                at += wide(k);
                far.push((x - at).abs());
            }
            let n = (0..far.len()).min_by(|a, b| far[*a].total_cmp(&far[*b])).unwrap_or(0);
            now.filter(|w| far[n] > far[*w] - 6.0).unwrap_or(n)
        };
        let put = |list: &[String], n: usize| {
            let mut p: Vec<String> = list.iter().filter(|k| **k != key).cloned().collect();
            p.insert(n.min(p.len()), key.clone());
            p
        };
        if here {
            let p = put(&pins, slot(&pins, from));
            if p != pins {
                // пропавшие из списка программ не теряем
                let lost = old.iter().filter(|k| !p.contains(k) && !self.names.contains_key(*k)).cloned().collect::<Vec<_>>();
                self.pins = [p, lost].concat();
                self.gather();
            }
        } else if pins.contains(&key) {
            self.pins = old; // передумал закреплять, вернулся к открытым
            self.gather();
        } else if run.len() > 1 {
            let p = put(&run, slot(&run, first(&run[0])));
            if p != run {
                let mut ages: Vec<u64> = run.iter().filter_map(|k| self.item(k)).map(|i| i.born).collect();
                ages.sort();
                for (k, age) in p.iter().zip(ages) {
                    if let Some(i) = self.item_mut(k) {
                        i.born = age;
                    }
                }
                self.gather();
            }
        }
    }

    fn down(&mut self, button: u8, x: f32, y: f32) {
        // щелчок по панели не делает её активной, поэтому открытое меню программы само бы не закрылось
        if self.out.is_some() && self.menu_out() {
            self.dock("front");
        }
        self.at = (x, y);
        self.aim();
        self.live = true;
        // нажали на питомца, а не на значок под ним
        self.walk.touch = self.petted(x, y);
        if self.walk.touch {
            (self.press, self.walk.held) = (Some((button, None, None)), button == 0);
            return;
        }
        // щелчок по самому снегу сбивает большой ком
        if self.open().is_none() && (y - self.tall + 73.0).abs() < 12.0 {
            self.shake(x, 44.0, 1.0, (0.0, -90.0));
        }
        if let Some(id) = self.hit(x, y) {
            self.press = Some((button, Some(id), None));
            if let (Id::Level(vol), 0) = (id, button) {
                (self.q.held, self.q.busy, self.later.calm) = (Some(vol), Some(vol), None);
                self.drag_level(vol, x, false);
            }
            return;
        }
        // нажатие мимо открытой карточки только закрывает её; миниатюры не мешают нажать на сам значок
        if self.open().is_some_and(|p| p != Pop::Peek) {
            self.press = None;
            self.shut();
            // а правая кнопка на другом значке сразу открывает его меню
            if button == 2 {
                self.mouse = Some(x);
                self.press = Some((button, None, self.under().map(|i| i.key.clone())));
            }
            return;
        }
        self.later.peek = None;
        if self.peek.is_some() {
            self.shut();
        }
        self.mouse = Some(x);
        let key = self.under().map(|i| i.key.clone());
        self.press = Some((button, None, key.clone()));
        if let (Some(key), 0) = (key, button) {
            self.drag = Some(Drag { key, x, y, moved: false, grab: 0.0, pins: self.pins.clone() });
        }
    }

    fn up(&mut self, button: u8, x: f32, y: f32) {
        self.at = (x, y);
        self.live = true;
        if let Some(vol) = self.q.held.take_if(|_| button == 0) {
            self.press = None;
            self.drag_level(vol, x, true);
            // и после отпускания: ответ Windows запаздывает
            self.later.calm = Some(Instant::now() + Duration::from_millis(400));
            return;
        }
        let Some((b, id, key)) = self.press.take() else { return };
        if std::mem::take(&mut self.walk.held) {
            if b == button && self.petted(x, y) {
                self.pat();
            }
            return;
        }
        if b != button {
            return;
        }
        if let Some(id) = id {
            if self.hit(x, y) == Some(id) {
                self.click(id, button);
            }
            return;
        }
        let under = self.under().map(|i| i.key.clone());
        let same = under.is_some() && under == key;
        match button {
            0 => {
                let Some(d) = self.drag.take() else { return };
                if let Some(g) = self.into.take() {
                    self.put_in(&d.key, &g);
                }
                if d.moved {
                    let pins = self.pins.clone();
                    self.set_pins(pins);
                    self.eye = self.mouse;
                    if !self.names.contains_key(&d.key) && self.pins.contains(&d.key) {
                        self.act(json!({"t": "dock", "do": "own", "id": d.key, "on": true}));
                        let name = self.item(&d.key).map(|i| i.name.clone()).unwrap_or_default();
                        self.names.insert(d.key, name);
                    }
                    self.reveal();
                } else if same {
                    self.pressed(&d.key);
                }
            }
            1 if same => {
                let key = key.unwrap_or_default();
                if self.names.contains_key(&key) {
                    self.act(json!({"t": "dock", "do": "launch", "id": key}));
                }
            }
            2 if same => {
                let key = key.unwrap_or_default();
                let open = self.wins(&key).next().is_some();
                // работает в фоне: сразу её собственное меню, как и было за стрелкой; с Shift наше, где «Открепить»
                if let Some(id) = self.beside(&key).filter(|_| !open && !window::shift()) {
                    self.poke(id, 2);
                } else {
                    // у кнопки без окон своих строк нет: там меню самого дока
                    let own = Tool::of(&key).is_some() && !open;
                    self.near = None;
                    self.pop(Pop::Menu, Some(if own { SELF } else { &key }));
                }
            }
            // пустое место: край дока, черта или просвет между значками
            2 if under.is_none() && key.is_none() && self.over => {
                self.near = None;
                self.pop(Pop::Menu, Some(SELF));
            }
            _ => {}
        }
    }

    /// Windows забрала мышь посреди нажатия.
    fn lost(&mut self) {
        (self.press, self.walk.held) = (None, false);
        if self.q.held.take().is_some() {
            self.later.calm = Some(Instant::now() + Duration::from_millis(400));
        }
        self.into = None;
        if let Some(d) = self.drag.take().filter(|d| d.moved) {
            self.pins = d.pins;
            self.gather();
        }
        self.live = true;
    }

    fn wheel(&mut self, by: f32) {
        let now = Instant::now();
        if self.leaf(Pop::Cal).on && self.month_at.is_none_or(|t| now - t > Duration::from_millis(160)) {
            self.month_at = Some(now);
            self.turn_month(if by < 0.0 { 1 } else { -1 });
        }
        if self.leaf(Pop::Quick).on {
            for n in 0..2 {
                if self.q.fold[n] {
                    let most = (self.list_tall(n) - self.em(11.5)).max(0.0);
                    self.q.scroll_to[n] = (self.q.scroll_to[n] - by / 120.0 * self.em(4.6)).clamp(0.0, most);
                    self.live = true;
                }
            }
        }
    }

    // ---------- события от Windows ----------

    fn hover(&mut self, on: bool, x: Option<f32>, y: Option<f32>) {
        self.over = on;
        self.later.leave = None;
        if let Some(x) = x {
            self.mouse = Some(x);
            // под неподвижный курсор мог подойти сам питомец: значкам расти не нужно
            if let Some(y) = y.filter(|y| on && self.petted(x, *y)) {
                (self.at, self.walk.touch) = ((x, y), true);
            }
        }
        if on {
            self.walk_stir();
            crate::pour::warm();
        }
        if !on {
            self.press = None;
            (self.walk.touch, self.walk.held) = (false, false);
            (self.drag, self.into) = (None, None);
            self.later.peek = None;
            (self.hot, self.at) = (None, (-1.0, -1.0));
            // меню программы открыто: курсор ушёл в него, а не от нас
            if let Some(p) = self.open().filter(|_| self.out.is_none()) {
                let ms = match p {
                    Pop::Peek => 220,
                    Pop::Menu => 350,
                    _ => 700,
                };
                self.later.leave = Some(Instant::now() + Duration::from_millis(ms));
            }
        }
        self.sniff();
        self.reveal();
        self.live = true;
    }

    fn heard(&mut self, m: Value) {
        let list = |k: &str| m[k].as_array().cloned().unwrap_or_default();
        match m["t"].as_str().unwrap_or("") {
            "keep" => {
                self.kept(&m);
                self.gather();
                self.reveal();
            }
            "names" => {
                self.names = m["map"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), text(v))).collect();
                self.gather();
            }
            // папку прислали из нашего проводника
            "stack" => {
                let path = text(&m["path"]);
                let own = crate::piles::path("*downloads").is_some_and(|d| d.to_string_lossy().to_lowercase() == path.to_lowercase());
                let key = if own { "*downloads".to_string() } else { format!("*{path}") };
                if path.len() > 2 && !self.stacks.iter().any(|k| k.to_lowercase() == key.to_lowercase()) {
                    self.stacks.push(key);
                    self.act(json!({"t": "dock", "do": "stacks", "list": self.stacks}));
                    self.gather();
                }
                self.show_off(2600);
            }
            // Проводник перезапустился и забыл, что внизу экрана занято место
            "again" => {
                self.room = None;
                self.seat();
            }
            "run" => {
                self.run = list("list").iter().map(|w| Win { h: w["h"].as_i64().unwrap_or(0), title: text(&w["title"]), key: text(&w["key"]), name: text(&w["name"]), small: w["min"] == true }).collect();
                self.alive = list("alive").iter().map(text).collect();
                self.ours = list("ours").iter().map(text).collect();
                self.aside = list("tray").iter().map(|i| (i["id"].as_u64().unwrap_or(0) as u32, text(&i["key"]), text(&i["name"]))).collect();
                (self.front, self.lang) = (m["front"].as_i64().unwrap_or(0), text(&m["lang"]));
                self.gather();
                self.sniff();
                if let Some(k) = self.peek.clone() {
                    let now = self.run.iter().filter(|w| w.key == k);
                    if now.clone().next().is_none() {
                        self.shut();
                    } else if !now.clone().map(|w| w.h).eq(self.shots.iter().map(|s| s.0)) {
                        self.pop(Pop::Peek, Some(&k));
                    } else {
                        // Тот же HWND может получить другое название (вкладка, документ).
                        // Обновляем только подпись: живые миниатюры и их место уже готовы.
                        for (w, shot) in now.zip(&mut self.shots) {
                            if shot.1 != w.title {
                                shot.1.clone_from(&w.title);
                                self.live = true;
                            }
                        }
                    }
                }
                if !self.ready {
                    self.ready = true;
                    self.show_off(2600);
                }
                self.reveal();
            }
            "vol" if self.q.busy != Some(true) => (self.q.level[0], self.q.mute) = (m["v"].as_f64().map(|v| v.round() as i32), m["mute"] == true),
            "bright" if self.q.busy != Some(false) => {
                self.q.level[1] = m["v"].as_f64().map(|v| v.round() as i32);
                self.resize();
            }
            "quick" => {
                self.q.known = true;
                self.q.radio = [m["wifi"].as_bool(), m["bt"].as_bool()];
                self.q.note = [
                    if m["wifi"] != true { t!("Выключен", "Off").into() } else if m["wlan"] == true { text(&m["net"]) } else { t!("Нет сети", "No network").into() },
                    if m["bt"] == true { t!("Включён", "On") } else { t!("Выключен", "Off") }.into(),
                    match m["wire"]["speed"].as_u64().unwrap_or(0) {
                        _ if m["wire"]["on"] != true => t!("Кабель не вставлен", "Cable not plugged in").into(),
                        _ if self.q.via.as_deref() == Some("") => t!("Без интернета", "No internet").into(),
                        0 => t!("Подключена", "Connected").into(),
                        s if s >= 1000 => crate::lang::point(f!("Подключена, {} Гбит/с", "Connected, {} Gbps", (s as f32 / 100.0).round() / 10.0)),
                        s => f!("Подключена, {s} Мбит/с", "Connected, {s} Mbps"),
                    },
                ];
                self.q.wire = m["wire"]["on"].as_bool();
                self.q.outs = list("outs").iter().map(|o| (text(&o["id"]), text(&o["name"]), text(&o["kind"]), o["on"] == true)).collect();
                self.resize();
            }
            "nets" => {
                self.q.denied = m["denied"] == true;
                self.q.joining = None;
                self.q.nets = Some(list("list").iter().map(|n| (text(&n["name"]), n["profile"].as_str().filter(|p| !p.is_empty()).map(String::from), n["signal"].as_u64().unwrap_or(0) as u32, n["on"] == true)).collect());
                self.resize();
            }
            "net" => self.q.via = m["via"].as_str().map(String::from),
            "join" => self.later.join = Some(Instant::now() + Duration::from_millis(2500)),
            _ => {}
        }
        self.live = true;
    }

    /// У открытой карточки сменилось содержимое, а с ним и размер.
    fn resize(&mut self) {
        for n in 0..2 {
            // список стал короче: прокрутка не дальше его конца
            self.q.scroll_to[n] = self.q.scroll_to[n].min((self.list_tall(n) - self.em(11.5)).max(0.0));
        }
        for (p, key) in [(Pop::Quick, "#quick".to_string()), (Pop::Tray, "#tray".into()), (Pop::Group, self.group.clone())] {
            let key = key.as_str();
            if self.leaf(p).on {
                let (w, h) = self.measure(p);
                let to = self.above(key, p).map_or(self.at_x[p as usize], |x| self.fit(x, w));
                self.at_x[p as usize] = to;
                let l = &mut self.leaf[p as usize];
                (l.w, l.h) = (w, h);
                if (l.x.x - to).abs() > 0.5 && l.k.x < 0.05 {
                    l.x = Glide::at(to);
                }
            }
        }
        self.live = true;
    }

    /// Значок у часов: почти подходящий по размеру показываем точка в точку, крупный ужимаем.
    fn small(&self, p: Pic) -> Pic {
        let want = (22.0 * self.spot.scale).round() as u32;
        if p.1 * 10 > want * 11 { shrink(&p.0, p.1, want) } else { p }
    }

    fn marks(&mut self, list: Vec<(u32, String, Option<Pic>)>) {
        self.marks = list.into_iter().map(|(id, tip, pic)| Mark { id, tip, icon: pic.map(|p| Icon::of(vec![self.small(p)])) }).collect();
        self.resize();
        self.caption();
    }

    /// Дела, время которых пришло.
    fn due(&mut self, now: Instant) {
        self.walk_due(now);
        let gone = |t: &mut Option<Instant>| t.take_if(|t| now >= *t).is_some();
        let l = &mut self.later;
        let [down, early, leave, look, peek, shots, poll, join, calm, cap, fold] = [&mut l.down, &mut l.early, &mut l.leave, &mut l.look, &mut l.peek, &mut l.shots, &mut l.poll, &mut l.join, &mut l.calm, &mut l.cap, &mut l.fold].map(gone);
        if fold {
            self.fold();
        }
        if early {
            self.reveal();
        }
        if down {
            self.lift(false);
        }
        if leave {
            self.shut();
        }
        if look {
            // дольше минуты меню не держат: это уже не оно
            if self.menu_out() && self.out.is_some_and(|t| now - t < Duration::from_secs(60)) {
                self.later.look = Some(now + Duration::from_millis(120));
            } else {
                self.out = None;
                if !self.over && self.open().is_some() {
                    self.later.leave = Some(now + Duration::from_millis(350));
                }
                self.reveal();
            }
        }
        if peek {
            match self.want.take() {
                Some(k) => self.pop(Pop::Peek, Some(&k)),
                None => self.shut(),
            }
        }
        if shots {
            self.thumbs = Some(self.panes());
            self.live = true;
        }
        if poll {
            self.act(json!({"t": "dock", "do": "quick", "on": true}));
            self.later.poll = Some(now + Duration::from_secs(3));
        }
        if join && self.leaf(Pop::Quick).on {
            self.dock("nets");
        }
        if calm {
            self.q.busy = None;
        }
        if cap {
            self.cap.1 = false;
            self.cap.0.clear();
            self.caption();
        }
    }

    /// Когда проснуться, если рисовать нечего.
    fn next(&self) -> Option<Instant> {
        let l = &self.later;
        [l.down, l.early, l.leave, l.look, l.peek, l.shots, l.poll, l.join, l.calm, l.cap, l.fold, self.soon, self.walk_next()].into_iter().flatten().min()
    }

    /// Где панель ловит мышь, в точках окна: левый край, верх, правый край. None: спрятана.
    fn grip(&mut self) -> Option<(f32, f32, f32)> {
        if !self.up {
            self.held = None;
            return None;
        }
        // с запасом и ступеньками: край панели движется, а курсор не должен оказаться снаружи
        let mut l = self.left.min(self.left0) - 16.0;
        let mut rt = (self.left + self.width).max(self.left0 + self.width0) + 16.0;
        let pop = self.open().map(|p| (self.at_x[p as usize], self.leaf(p).w, self.leaf(p).h));
        if let Some((x, w, _)) = pop {
            (l, rt) = (l.min(x), rt.max(x + w));
        }
        // под курсором область только растёт: закрылось окно, панель стала уже, но прятаться ей ещё рано
        if let Some(h) = self.held.filter(|_| self.over) {
            (l, rt) = (l.min(h.0), rt.max(h.1));
        }
        (l, rt) = ((l / 12.0).floor() * 12.0, (rt / 12.0).ceil() * 12.0);
        self.held = Some((l, rt));
        let top = match pop {
            Some((_, _, h)) => self.tall - ABOVE - h,
            None => self.tall - if self.wake * self.grow > 0.18 { 92.0 } else { 74.0 },
        };
        Some((l, top, rt))
    }
}

/// Один прыжок, секунд.
const HOP: f32 = 0.62;
/// На сколько карточки выше нижнего края.
const ABOVE: f32 = 84.0;
