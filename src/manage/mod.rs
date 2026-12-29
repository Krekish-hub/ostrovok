//! Диспетчер задач: своё окно в своём процессе, без веб-страницы. Закрыли, и от него ничего не остаётся.
//! Данные собирает `tasks::watch` в отдельном потоке, здесь то, что с ними происходит на экране.
mod draw;
#[cfg(test)]
mod film;
mod window;

use crate::field::Field;
use crate::lang::{cent, point, L};
use crate::paint::{Card, Glide, Paint, C, R};
use crate::startup;
use crate::tasks::Cmd;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
pub use window::{here, open, open_at, serve};

const ROW: f32 = 40.0;
const TITLE: f32 = 34.0;
const AUTO: f32 = 52.0;
/// Сколько замеров помнит график.
const POINTS: usize = 60;
/// Кнопка рядом со словами «Островок закрыт».
const WAKE: L = L("Открыть снова", "Open again");
/// Столько ждём второго нажатия на «Завершить».
const SURE: Duration = Duration::from_millis(3500);

// ---------- на что можно нажать ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Id {
    Card(u8),
    /// Отбор: всё, приложения, фоновые, Windows, автозагрузка.
    Kind(u8),
    Find,
    Head(u8),
    /// Строка, её кнопка со стрелкой и «Завершить». Число своё у каждой строки и не меняется, когда она переезжает.
    Row(u32),
    Many(u32),
    End(u32),
    Bar,
    Auto(u32),
    Switch(u32),
    Real,
    Ours,
    /// Кнопка в сообщении внизу.
    Act,
}

struct Hit {
    a: R,
    id: Id,
    tip: String,
}

// ---------- данные ----------

/// Один процесс.
#[derive(Clone, Default)]
struct One {
    pid: u32,
    created: i64,
    name: String,
    cpu: f32,
    mem: f64,
    io: f64,
}

/// Программа со всеми её процессами.
#[derive(Clone, Default)]
struct Group {
    key: String,
    name: String,
    low: String,
    order: Vec<u32>,
    window: bool,
    system: bool,
    vital: bool,
    /// Сам островок: в этой же строке и диспетчер, он останется.
    own: bool,
    cpu: f32,
    mem: f64,
    io: f64,
    /// Сглаженная нагрузка: по ней строим порядок, чтобы строки не скакали от каждого всплеска.
    even: (f32, f64),
    list: Vec<One>,
}

impl Group {
    fn kind(&self) -> u8 {
        if self.window { 1 } else if self.system { 3 } else { 2 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Title,
    Group,
    Sub,
}

/// Строка на экране. Живёт дольше самих данных: переезжает, появляется и тает плавно.
struct Line {
    n: u32,
    id: String,
    what: What,
    y: Glide,
    to: f32,
    k: Glide,
    gone: bool,
    turn: Glide,
    name: String,
    key: String,
    count: usize,
    open: bool,
    vital: bool,
    own: bool,
    cpu: f32,
    mem: f64,
    io: f64,
    list: Vec<(u32, i64)>,
}

/// Карточка нагрузки и её график.
struct Load {
    name: &'static str,
    color: C,
    data: VecDeque<f32>,
    text: String,
    on: bool,
    small: Option<ID2D1Bitmap1>,
    /// Ширина, для которой нарисован график; ноль: пора рисовать заново.
    drawn: f32,
}

/// Запись автозагрузки.
struct Auto {
    n: u32,
    id: String,
    name: String,
    key: String,
    note: String,
    gone: bool,
    admin: bool,
    on: bool,
    wait: bool,
    k: Glide,
}

#[derive(Default)]
struct Scroll {
    x: Glide,
    to: f32,
    tall: f32,
}

struct Toast {
    text: String,
    act: Option<&'static str>,
    born: Instant,
    until: Instant,
}

/// Нажали «Завершить» и ждём второго нажатия. Список запомнен по первому: завершится именно то, что человек видел.
struct Sure {
    n: u32,
    list: Vec<(u32, i64)>,
    until: Instant,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    List,
    Find,
}

struct Press {
    id: Option<Id>,
    right: bool,
    grab: f32,
}

/// Значок программы: `None`, пока его готовят или если его нет.
struct Pic {
    bmp: Option<ID2D1Bitmap1>,
    born: Instant,
}

/// Что пришло из других потоков.
enum In {
    Say(Value),
    Icon(String, u32, Option<(Vec<u8>, u32, u32)>),
}

fn keep_file() -> PathBuf {
    crate::sys::data_dir().join("manager.json")
}

pub struct View {
    h: HWND,
    p: Option<Paint>,
    card: Option<Receiver<windows::core::Result<Card>>>,
    glass: bool,
    calm: bool,
    w: f32,
    tall: f32,
    scale: f32,
    to: Sender<Cmd>,
    icons: Sender<(String, u32)>,
    /// Место и размер окна.
    place: Option<[i32; 4]>,
    full: bool,

    about: (String, u64),
    last_say: Value,
    groups: Vec<Group>,
    cards: Vec<Load>,
    /// Открытый большой график и тот, что был последним: он виден, пока закрывается.
    big: Option<u8>,
    big_was: u8,
    big_k: Glide,
    big_bmp: Option<ID2D1Bitmap1>,
    big_drawn: f32,
    /// Когда графики начали сдвигаться на новую точку.
    slid: Option<Instant>,

    kind: u8,
    by: u8,
    find: Field,
    typed: String,
    focus: Focus,
    open: HashSet<String>,
    order: Vec<String>,
    hold: bool,
    lines: Vec<Line>,
    count: u32,
    empty: bool,
    autos: Vec<Auto>,
    booted: bool,
    scroll: [Scroll; 2],
    /// Выбранная клавишами или нажатием строка на каждой странице.
    sel: [Option<String>; 2],
    /// 0: процессы, 1: автозагрузка.
    page: Glide,
    /// Подсветка выбранного отбора переезжает: место и ширина.
    pill: (Glide, Glide, bool),
    sure: Option<Sure>,
    sure_k: Glide,
    ended: Vec<(u32, i64)>,
    toast: Option<Toast>,
    ours: Option<bool>,
    asking: bool,
    ours_k: Glide,

    pics: HashMap<(String, u32), Pic>,
    hits: Vec<Hit>,
    hot: Option<Id>,
    hot_at: Instant,
    warm: HashMap<Id, Glide>,
    firm: HashMap<Id, Glide>,
    mouse: (f32, f32),
    press: Option<Press>,
    bar_k: Glide,
    bar_at: Instant,
    /// Первый список уже нарисован: окно можно показывать.
    whole: bool,
    /// Окно свёрнуто.
    small: bool,
    /// Когда человек последний раз что-то делал в окне.
    acted: Instant,
    /// Какой по счёту кадр экрана рисовать, пока он ничего не делает.
    easy: u32,
    last: Instant,
    live: bool,
    wake: Option<Instant>,
    /// Проверка кормит окно своими данными, просьбы не выполняются, а записываются.
    fed: bool,
    #[cfg(debug_assertions)]
    sent: Vec<Value>,
    #[cfg(debug_assertions)]
    paces: Vec<f32>,
}

// ---------- слова и числа ----------

fn size(b: f64) -> String {
    if b >= 1_073_741_824.0 {
        point(f!("{:.1} ГБ", "{:.1} GB", b / 1_073_741_824.0))
    } else if b >= 1_048_576.0 {
        f!("{} МБ", "{} MB", (b / 1_048_576.0).round())
    } else {
        f!("{} КБ", "{} KB", (b / 1024.0).round())
    }
}

fn pace(b: f64) -> String {
    if b < 1024.0 { "0".into() } else { size(b) + t!("/с", "/s") }
}

fn percent(v: f32) -> String {
    point(cent(format_args!("{v:.1}")))
}

/// 5 432: тысячи отделены неразрывным пробелом.
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(if crate::lang::en() { ',' } else { '\u{a0}' });
        }
        out.push(c);
    }
    out
}

/// По чему сравнивать названия: сначала цифры, потом русские буквы (Ё рядом с Е), потом латинские.
fn order(name: &str) -> Vec<u32> {
    name.to_lowercase().chars().map(|c| match c {
        'ё' => 0x1000 + 'е' as u32,
        'а'..='я' => 0x1000 + c as u32,
        c if c.is_alphabetic() => 0x10000 + c as u32,
        c => c as u32,
    }).collect()
}

fn first(name: &str) -> String {
    name.chars().next().unwrap_or('?').to_uppercase().collect()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn group(r: &Value) -> Option<Group> {
    let name = text(&r["n"]);
    let list = r["p"].as_array().into_iter().flatten().filter_map(|p| {
        Some(One {
            pid: p[0].as_u64()? as u32,
            created: p[1].as_str()?.parse().ok()?,
            name: text(&p[2]),
            cpu: p[3].as_f64()? as f32,
            mem: p[4].as_f64()?,
            io: p[5].as_f64()?,
        })
    });
    Some(Group {
        key: r["k"].as_str().filter(|k| !k.is_empty())?.into(),
        low: name.to_lowercase(),
        order: order(&name),
        name,
        window: r["w"] == true,
        system: r["s"] == true,
        vital: r["v"] == true,
        own: r["o"] == true,
        cpu: r["c"].as_f64()? as f32,
        mem: r["m"].as_f64()?,
        io: r["d"].as_f64()?,
        even: (0.0, 0.0),
        list: list.collect(),
    })
}

impl View {
    fn new(h: HWND, (w, tall): (f32, f32), scale: f32, glass: bool, calm: bool, to: Sender<Cmd>, icons: Sender<(String, u32)>) -> View {
        let v: Value = crate::sys::kept(&keep_file()).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let place: Vec<i32> = v["place"].as_array().into_iter().flatten().filter_map(|n| Some(n.as_i64()? as i32)).collect();
        let card = |name, color| Load { name, color, data: VecDeque::new(), text: "…".into(), on: true, small: None, drawn: 0.0 };
        let now = Instant::now();
        View {
            h, p: None, card: None, glass, calm, w, tall, scale, to, icons, place: place.try_into().ok(), full: v["full"] == true,
            about: Default::default(), last_say: Value::Null, groups: Vec::new(),
            cards: vec![card(t!("Процессор", "CPU"), 0x5ac8faff), card(t!("Память", "Memory"), 0xb79cffff), card(t!("Видеокарта", "GPU"), 0x3ddc75ff), card(t!("Диск", "Disk"), 0xffa630ff), card(t!("Сеть", "Network"), 0xff7eb6ff)],
            big: None, big_was: 0, big_k: Glide::at(0.0), big_bmp: None, big_drawn: 0.0, slid: None,
            kind: 0, by: 1, find: Field::default(), typed: String::new(), focus: Focus::List, open: HashSet::new(), order: Vec::new(), hold: false, lines: Vec::new(), count: 0, empty: false,
            autos: Vec::new(), booted: false, scroll: Default::default(), sel: [None, None], page: Glide::at(0.0), pill: (Glide::at(0.0), Glide::at(0.0), false),
            sure: None, sure_k: Glide::at(0.0), ended: Vec::new(), toast: None, ours: None, asking: false, ours_k: Glide::at(0.0),
            pics: HashMap::new(), hits: Vec::new(), hot: None, hot_at: now, warm: HashMap::new(), firm: HashMap::new(), mouse: (-1.0, -1.0), press: None, bar_k: Glide::at(0.0), bar_at: now - Duration::from_secs(9),
            whole: false, small: false, acted: now, easy: 1, last: now, live: true, wake: None, fed: false,
            #[cfg(debug_assertions)]
            sent: Vec::new(),
            #[cfg(debug_assertions)]
            paces: Vec::new(),
        }
    }

    fn save(&self) {
        let _ = std::fs::create_dir_all(crate::sys::data_dir());
        if crate::sys::keep(&keep_file(), &json!({"place": self.place, "full": self.full}).to_string()).is_err() { crate::log::note("ошибка записи локальных данных"); }
    }

    /// Просьба к потоку с данными.
    fn ask(&mut self, c: Cmd) {
        #[cfg(debug_assertions)]
        if self.fed {
            let pairs = |l: &[(u32, i64)]| l.iter().map(|p| json!([p.0, p.1.to_string()])).collect::<Vec<_>>();
            self.sent.push(match &c {
                Cmd::Now => json!({"do": "now"}),
                Cmd::End(l) => json!({"do": "end", "list": pairs(l)}),
                Cmd::Force(l) => json!({"do": "force", "list": pairs(l)}),
                Cmd::Reveal(k) => json!({"do": "reveal", "key": k}),
                Cmd::Boot => json!({"do": "boot"}),
                Cmd::Mark(id, on) => json!({"do": "mark", "id": id, "on": on}),
                Cmd::Replace(on) => json!({"do": "replace", "on": on}),
                Cmd::Wake => json!({"do": "wake"}),
            });
            return;
        }
        let _ = self.to.send(c);
    }

    // ---------- ответы ----------

    fn heard(&mut self, v: Value) {
        self.live = true;
        match v["t"].as_str().unwrap_or("") {
            "about" => {
                self.about = (text(&v["cpu"]), v["cores"].as_f64().unwrap_or(0.0) as u64);
                self.ours = v["ours"].as_bool();
                self.ours_k = Glide::at((self.ours == Some(true)) as u8 as f32);
                if v["old"] == true {
                    self.say(t!("Замену диспетчера Windows пора обновить", "The Task Manager replacement needs an update"), Some(t!("Обновить", "Update")));
                }
            }
            "list" => self.listed(v),
            "boot" => self.boot(&v["list"]),
            "mark" => {
                let ok = v["ok"] == true;
                if let Some(a) = self.autos.iter_mut().find(|a| v["id"] == a.id.as_str()) {
                    a.wait = false;
                    a.on = (v["on"] == true) == ok;
                }
                if !ok {
                    self.say(t!("Не изменено: Windows не разрешила", "Not changed: Windows didn’t allow it"), None);
                }
            }
            "ours" => {
                self.asking = false;
                let on = v["on"] == true;
                self.ours = Some(on);
                self.say(
                    if v["on"] != v["want"] { t!("Не изменено: Windows не разрешила", "Not changed: Windows didn’t allow it") }
                    else if on { t!("Готово: Ctrl + Shift + Esc открывает этот диспетчер", "Done: Ctrl + Shift + Esc opens this task manager") }
                    else { t!("Готово: снова открывается диспетчер Windows", "Done: the Windows Task Manager opens again") }, None);
            }
            "end" if v["denied"].as_u64().unwrap_or(0) > 0 => {
                self.say(if v["done"].as_u64().unwrap_or(0) > 0 { t!("Завершено не всё", "Not everything was ended") } else { t!("Нужны права администратора", "Administrator rights needed") }, Some(t!("Завершить с ними", "End with them")));
            }
            "end" if v["own"] == true => self.say(t!("Островок закрыт", "Ostrovok is closed"), Some(WAKE.t())),
            "end" => self.say(t!("Завершено", "Ended"), None),
            "force" => self.say(if v["ok"] == true { t!("Завершено", "Ended") } else { t!("Завершить не получилось", "Couldn’t end it") }, None),
            _ => {}
        }
    }

    fn say(&mut self, text: &str, act: Option<&'static str>) {
        let now = Instant::now();
        self.toast = Some(Toast { text: text.into(), act, born: now, until: now + Duration::from_millis(if act.is_some() { 8000 } else { 3200 }) });
        self.live = true;
    }

    fn listed(&mut self, v: Value) {
        let was: HashMap<String, (f32, f64)> = self.groups.drain(..).map(|g| (g.key, g.even)).collect();
        self.groups = v["rows"].as_array().into_iter().flatten().filter_map(group).collect();
        for g in &mut self.groups {
            let o = was.get(&g.key).copied().unwrap_or((g.cpu, g.io));
            let (c, d) = (o.0 * 0.7 + g.cpu * 0.3, o.1 * 0.7 + g.io * 0.3);
            g.even = (if c < 0.05 { 0.0 } else { c }, if d < 1024.0 { 0.0 } else { d });
        }
        self.load(&v);
        self.last_say = v;
        // список больше не нужен: он уже разобран
        self.last_say["rows"] = Value::Null;
        self.arrange();
    }

    /// Новая точка на каждом графике.
    fn load(&mut self, v: &Value) {
        let n = |v: &Value| v.as_f64().map(|n| n as f32);
        let net = n(&v["net"][0]).unwrap_or(0.0) + n(&v["net"][1]).unwrap_or(0.0);
        let now = [n(&v["cpu"]), n(&v["ram"][0]).zip(n(&v["ram"][1])).map(|(a, b)| a / b * 100.0), n(&v["gpu"]["gpu"]), n(&v["disk"]["busy"]), Some(net)];
        for (i, (c, v_)) in self.cards.iter_mut().zip(now).enumerate() {
            // видеокарта ещё просыпается: место за ней держим
            c.on = v_.is_some() || i == 2 && v["wait"] == true;
            let Some(x) = v_ else { continue };
            c.data.push_back(x);
            if c.data.len() > POINTS {
                c.data.pop_front();
            }
            c.text = if i == 4 { pace(x as f64) } else { cent(x.round()) };
            c.drawn = 0.0;
        }
        self.big_drawn = 0.0;
        self.slid = Some(Instant::now());
    }

    fn facts(&self) -> Vec<(&'static str, String)> {
        let m = &self.last_say;
        let (f, g) = (|v: &Value| v.as_f64().unwrap_or(0.0), &m["gpu"]);
        let part = |name, v: &Value, end: &str| v.as_u64().map(|v| (name, if end == "%" { cent(v as f64) } else { format!("{v} {end}") }));
        match self.big_was {
            0 => vec![(t!("Загрузка", "Load"), percent(f(&m["cpu"]) as f32)), (t!("Процессор", "CPU"), self.about.0.clone()), (t!("Потоков процессора", "CPU threads"), self.about.1.to_string()), (t!("Процессов", "Processes"), f(&m["count"]).to_string()), (t!("Потоков", "Threads"), thousands(f(&m["threads"]) as u64))],
            1 => vec![(t!("Занято", "In use"), size(f(&m["ram"][0]))), (t!("Свободно", "Free"), size(f(&m["ram"][1]) - f(&m["ram"][0]))), (t!("Всего", "Total"), size(f(&m["ram"][1])))],
            2 => [part(t!("Загрузка", "Load"), &g["gpu"], "%"), part(t!("Температура", "Temperature"), &g["temp"], "°C"), part(t!("Видеопамять", "Video memory"), &g["vram"], "%"), part(t!("Вентилятор", "Fan"), &g["fan"], "%").filter(|_| f(&g["fan"]) > 0.0)].into_iter().flatten().collect(),
            3 => [Some((t!("Занятость", "Busy"), cent(f(&m["disk"]["busy"])))), Some((t!("Чтение", "Read"), pace(f(&m["disk"]["read"])))), Some((t!("Запись", "Write"), pace(f(&m["disk"]["write"])))), part(t!("Заполнен", "Full"), &g["disk"], "%")].into_iter().flatten().collect(),
            _ => vec![(t!("Приём", "Receive"), pace(f(&m["net"][0]))), (t!("Отправка", "Send"), pace(f(&m["net"][1])))],
        }
    }

    fn uptime(&self) -> String {
        let up = self.last_say["up"].as_u64().unwrap_or(0);
        let days = up / 86400;
        f!("Компьютер включён: {}{} ч {} мин", "Computer is on: {}{} h {} min", if days > 0 { f!("{days} дн ", "{days} d ") } else { String::new() }, up / 3600 % 24, up / 60 % 60)
    }

    // ---------- порядок строк ----------

    fn boots(&self) -> bool {
        self.kind == 4
    }

    fn passes(&self, g: &Group) -> bool {
        (matches!(self.kind, 0 | 4) || g.kind() == self.kind) && (self.typed.is_empty() || g.low.contains(&self.typed) || g.list.iter().any(|p| p.name.to_lowercase().contains(&self.typed) || p.pid.to_string() == self.typed))
    }

    /// Кто за кем стоит. Пока курсор на списке, порядок прежний: иначе завершили бы не то, что хотели.
    fn rank(&mut self) -> Vec<usize> {
        let mut out: Vec<usize> = (0..self.groups.len()).filter(|i| self.passes(&self.groups[*i])).collect();
        let at: HashMap<&str, usize> = if self.hold { self.order.iter().enumerate().map(|(n, k)| (k.as_str(), n)).collect() } else { HashMap::new() };
        let place = |g: &Group| at.get(g.key.as_str()).copied().unwrap_or(usize::MAX);
        let g = &self.groups;
        out.sort_by(|a, b| {
            let (a, b) = (&g[*a], &g[*b]);
            let by = match self.by {
                0 => a.order.cmp(&b.order),
                1 => b.even.0.total_cmp(&a.even.0),
                2 => b.mem.total_cmp(&a.mem),
                _ => b.even.1.total_cmp(&a.even.1),
            };
            a.kind().cmp(&b.kind()).then(place(a).cmp(&place(b))).then(by).then(b.mem.total_cmp(&a.mem)).then(a.key.cmp(&b.key))
        });
        self.order = out.iter().map(|i| self.groups[*i].key.clone()).collect();
        out
    }

    /// Расставляет строки по местам. Кто уже на экране, поедет туда сам.
    fn arrange(&mut self) {
        self.live = true;
        if self.boots() {
            return;
        }
        let rank = self.rank();
        let fresh = self.lines.is_empty();
        let mut old: HashMap<String, Line> = self.lines.drain(..).map(|l| (l.id.clone(), l)).collect();
        let (top, end) = (self.scroll[0].x.x - 120.0, self.scroll[0].x.x + self.list_area().h + 120.0);
        let (mut y, mut kind, mut out) = (0.0f32, 0, Vec::with_capacity(rank.len() + 8));
        let (mut count, still) = (self.count, fresh || self.calm);
        let mut put = |id: String, what: What, tall: f32, y: &mut f32| {
            let mut l = old.remove(&id).unwrap_or_else(|| {
                count += 1;
                Line { n: count, id, what, y: Glide::at(*y), to: *y, k: Glide::at(fresh as u8 as f32), gone: false, turn: Glide::at(0.0), name: String::new(), key: String::new(), count: 0, open: false, vital: false, own: false, cpu: 0.0, mem: 0.0, io: 0.0, list: Vec::new() }
            });
            // строка, которой не видно ни до, ни после, переезжает сразу, а та, что приходит издалека, проявляется рядом
            // со своим местом: лететь через весь список ей незачем
            let away = |v: f32| v < top || v > end;
            if away(l.y.x) {
                let near = !away(*y);
                l.y = Glide::at(if near && !still { *y + (l.y.x - *y).clamp(-40.0, 40.0) } else { *y });
                if near && !still {
                    l.k = Glide::at(0.0);
                }
            }
            (l.to, l.gone) = (*y, false);
            *y += tall;
            l
        };
        for i in &rank {
            let g = &self.groups[*i];
            if self.kind == 0 && g.kind() != kind {
                kind = g.kind();
                let mut l = put(["", "#app", "#back", "#win"][kind as usize].into(), What::Title, TITLE, &mut y);
                let many = rank.iter().filter(|i| self.groups[**i].kind() == kind).count();
                l.name = format!("{}, {many}", ["", t!("Приложения", "Apps"), t!("Фоновые процессы", "Background processes"), "Windows"][kind as usize]);
                out.push(l);
            }
            let open = g.list.len() > 1 && self.open.contains(&g.key);
            let mut l = put(g.key.clone(), What::Group, ROW, &mut y);
            if l.name != g.name {
                l.name = g.name.clone();
                l.key = g.key.clone();
            }
            // остался один диспетчер: островок уже закрыт
            let alone = g.own && g.list.len() < 2;
            (l.count, l.open, l.vital, l.own, l.cpu, l.mem, l.io) = (g.list.len(), open, g.vital || alone, g.own, g.cpu, g.mem, g.io);
            l.list = g.list.iter().map(|p| (p.pid, p.created)).collect();
            out.push(l);
            if open {
                let mut subs: Vec<&One> = g.list.iter().collect();
                subs.sort_by(|a, b| b.mem.total_cmp(&a.mem).then(a.pid.cmp(&b.pid)));
                for p in subs {
                    let mut l = put(format!("{}:{}", p.pid, p.created), What::Sub, ROW, &mut y);
                    if l.name.is_empty() {
                        l.name = format!("{}  ·  {}", p.name, p.pid);
                        l.key = g.key.clone();
                    }
                    (l.vital, l.own, l.cpu, l.mem, l.io, l.list) = (g.vital || p.pid == std::process::id(), g.own, p.cpu, p.mem, p.io, vec![(p.pid, p.created)]);
                    out.push(l);
                }
            }
        }
        self.count = count;
        // ушедшие тают на прежнем месте, под живыми
        let mut gone: Vec<Line> = old.into_values().filter(|l| l.k.x > 0.01 && l.y.x > top && l.y.x < end).collect();
        gone.iter_mut().for_each(|l| l.gone = true);
        gone.append(&mut out);
        self.lines = gone;
        self.empty = rank.is_empty() && !self.groups.is_empty();
        self.scroll[0].tall = if y > 0.0 { y + 8.0 } else { 0.0 };
        self.clamp();
        // строку, которую собирались завершить, могли убрать отбором или она закрылась сама
        if let Some(s) = &self.sure {
            if !self.lines.iter().any(|l| l.n == s.n && !l.gone) {
                self.sure = None;
            }
        }
    }

    fn clamp(&mut self) {
        let h = self.list_area().h;
        self.scroll[1].tall = self.autos.iter().filter(|a| self.shows(a)).count() as f32 * AUTO + 8.0;
        for s in &mut self.scroll {
            s.to = s.to.clamp(0.0, (s.tall - h).max(0.0)).round();
        }
    }

    // ---------- автозагрузка ----------

    fn boot(&mut self, list: &Value) {
        let mut all: Vec<Auto> = list.as_array().into_iter().flatten().enumerate().map(|(n, i)| {
            let (gone, admin, on) = (i["gone"] == true, i["admin"] == true, i["on"] == true);
            Auto {
                n: n as u32,
                id: text(&i["id"]),
                name: text(&i["n"]),
                key: text(&i["k"]),
                note: if gone { t!("Программа удалена, осталась только запись", "The app is gone, only the entry is left").into() } else { text(&i["place"]) + if admin { t!(", нужны права администратора", ", administrator rights needed") } else { "" } },
                gone, admin, on, wait: false, k: Glide::at(on as u8 as f32),
            }
        }).collect();
        // порядок ставим один раз при открытии: после нажатия строка остаётся под курсором
        all.sort_by(|a, b| b.on.cmp(&a.on).then_with(|| order(&a.name).cmp(&order(&b.name))));
        (self.autos, self.booted) = (all, true);
        self.clamp();
    }

    fn shows(&self, a: &Auto) -> bool {
        self.typed.is_empty() || a.name.to_lowercase().contains(&self.typed) || a.key.to_lowercase().contains(&self.typed)
    }

    fn counted(&self) -> String {
        if self.autos.is_empty() {
            return if self.booted { t!("Вместе с Windows ничего не запускается", "Nothing starts with Windows").into() } else { String::new() };
        }
        f!("Вместе с Windows запускается {} из {}. Изменения действуют со следующего включения компьютера.", "{} of {} start with Windows. Changes apply from the next time the computer starts.", self.autos.iter().filter(|a| a.on).count(), self.autos.len())
    }

    fn flip(&mut self, n: u32) {
        let Some(a) = self.autos.iter_mut().find(|a| a.n == n && !a.wait) else { return };
        (a.wait, a.on) = (true, !a.on);
        let c = Cmd::Mark(a.id.clone(), a.on);
        self.ask(c);
    }

    // ---------- действия ----------

    fn page_now(&self) -> usize {
        self.boots() as usize
    }

    fn choose(&mut self, kind: u8) {
        if kind == self.kind {
            return;
        }
        let from = self.boots();
        self.kind = kind;
        self.sure = None;
        if self.boots() {
            self.scroll[1].to = 0.0;
            self.ask(Cmd::Boot);
        } else {
            self.scroll[0].to = 0.0;
            // с другой страницы строки приезжают уже на своих местах
            if from {
                self.scroll[0].x = Glide::at(0.0);
            }
            self.arrange();
        }
        self.aim();
        self.live = true;
    }

    fn sort(&mut self, by: u8) {
        self.by = by;
        self.order.clear();
        self.arrange();
    }

    fn show(&mut self, n: u8) {
        self.big = if self.big == Some(n) { None } else { Some(n) };
        if self.big.is_some() {
            (self.big_was, self.big_drawn, self.slid) = (n, 0.0, None);
        }
        self.live = true;
    }

    fn toggle(&mut self, n: u32) {
        let Some(key) = self.lines.iter().find(|l| l.n == n && l.count > 1).map(|l| l.key.clone()) else { return };
        if !self.open.remove(&key) {
            self.open.insert(key);
        }
        self.arrange();
    }

    /// Первое нажатие спрашивает, второе завершает.
    fn end(&mut self, n: u32) {
        if let Some(s) = self.sure.take_if(|s| s.n == n && Instant::now() < s.until) {
            self.ended = s.list.clone();
            return self.ask(Cmd::End(s.list));
        }
        let Some(l) = self.lines.iter().find(|l| l.n == n && !l.vital && !l.gone && !l.list.is_empty()) else { return };
        self.sure = Some(Sure { n, list: l.list.clone(), until: Instant::now() + SURE });
        self.sure_k = Glide::at(0.0);
        self.live = true;
    }

    fn reveal(&mut self, key: String) {
        // приложения магазина и системные процессы файла не показывают
        if key.contains('\\') && !key.starts_with("shell:") {
            self.ask(Cmd::Reveal(key));
            self.say(t!("Показываю файл программы", "Showing the app’s file"), None);
        }
    }

    fn act(&mut self, id: Id) {
        match id {
            Id::Card(n) => self.show(n),
            Id::Kind(n) => self.choose(n),
            Id::Head(n) => self.sort(n),
            Id::Many(n) => self.toggle(n),
            Id::End(n) => self.end(n),
            Id::Switch(n) => self.flip(n),
            Id::Real => {
                #[cfg(debug_assertions)]
                if self.fed {
                    return self.sent.push(json!({"do": "original"}));
                }
                startup::real();
            }
            Id::Ours if !self.asking => {
                self.asking = true;
                let on = self.ours != Some(true);
                self.ask(Cmd::Replace(on));
                self.say(t!("Windows спросит разрешение", "Windows will ask for permission"), None);
            }
            Id::Act => {
                match self.toast.take().and_then(|t| t.act) {
                    Some(t) if t == t!("Обновить", "Update") => return self.ask(Cmd::Replace(true)),
                    Some(t) if t == WAKE.t() => return self.ask(Cmd::Wake),
                    _ => {}
                }
                let list = std::mem::take(&mut self.ended);
                if !list.is_empty() {
                    self.ask(Cmd::Force(list));
                }
            }
            _ => {}
        }
    }

    fn seek(&mut self) {
        let t = self.find.string().trim().to_lowercase();
        if t != self.typed {
            self.typed = t;
            self.arrange();
            self.clamp();
        }
        self.live = true;
    }

    // ---------- мышь ----------

    fn hit(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.a.has(x, y))
    }

    /// Над чем курсор сейчас: строки могли уехать из-под него и сами.
    fn aim(&mut self) {
        let (x, y) = self.mouse;
        let hot = self.hit(x, y).map(|h| h.id);
        if hot != self.hot {
            (self.hot, self.hot_at, self.live) = (hot, Instant::now(), true);
        }
        let hold = !self.boots() && self.list_area().has(x, y);
        if hold != std::mem::replace(&mut self.hold, hold) && !hold {
            self.arrange();
        }
    }

    fn moved(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        if let Some(g) = &self.press {
            match (g.id, g.grab) {
                (Some(Id::Find), _) => self.caret(x, true),
                (Some(Id::Bar), grab) => self.haul(y - grab),
                _ => {}
            }
        }
        self.aim();
    }

    fn left(&mut self) {
        self.mouse = (-1.0, -1.0);
        self.aim();
    }

    fn down(&mut self, right: bool, x: f32, y: f32, twice: bool) {
        self.moved(x, y);
        let id = self.hot;
        let mut grab = 0.0;
        if !right {
            if id != Some(Id::Find) {
                self.focus = Focus::List;
            }
            match id {
                Some(Id::Find) => {
                    self.focus = Focus::Find;
                    self.caret(x, false);
                    if twice {
                        self.find.pick_word();
                    }
                }
                Some(Id::Bar) => {
                    let (y0, len) = self.thumb();
                    // нажали мимо полоски: она приезжает серединой под курсор
                    grab = if y >= y0 && y < y0 + len { y - y0 } else { len / 2.0 };
                    self.haul(y - grab);
                }
                Some(Id::Row(n) | Id::Many(n) | Id::End(n)) => self.sel[0] = self.lines.iter().find(|l| l.n == n).map(|l| l.id.clone()),
                Some(Id::Auto(n) | Id::Switch(n)) => self.sel[1] = self.autos.iter().find(|a| a.n == n).map(|a| a.id.clone()),
                _ => {}
            }
            // нажали в другое место: завершать передумали
            if self.sure.as_ref().is_some_and(|s| id != Some(Id::End(s.n))) {
                self.sure = None;
            }
        }
        self.press = Some(Press { id, right, grab });
        self.live = true;
    }

    fn up(&mut self, right: bool, x: f32, y: f32) {
        self.moved(x, y);
        self.live = true;
        let Some(g) = self.press.take_if(|g| g.right == right) else { return };
        let Some(id) = g.id.filter(|i| self.hot == Some(*i)) else { return };
        if !right {
            return self.act(id);
        }
        match id {
            Id::Row(n) | Id::Many(n) | Id::End(n) => {
                if let Some(key) = self.lines.iter().find(|l| l.n == n && l.what != What::Title).map(|l| l.key.clone()) {
                    self.reveal(key);
                }
            }
            Id::Auto(n) | Id::Switch(n) => {
                if let Some(key) = self.autos.iter().find(|a| a.n == n).map(|a| a.key.clone()) {
                    self.reveal(key);
                }
            }
            _ => {}
        }
    }

    fn wheel(&mut self, by: f32) {
        let s = &mut self.scroll[(self.kind == 4) as usize];
        s.to -= by;
        self.bar_at = Instant::now();
        self.clamp();
        self.live = true;
    }

    /// Ползунок прокрутки: где он и какой длины.
    fn thumb(&self) -> (f32, f32) {
        let (a, s) = (self.list_area(), &self.scroll[self.page_now()]);
        let track = a.h - 8.0;
        let len = (track * a.h / s.tall.max(1.0)).max(36.0).min(track);
        (a.y + 4.0 + (track - len) * (s.x.x / (s.tall - a.h).max(1.0)).clamp(0.0, 1.0), len)
    }

    fn haul(&mut self, y: f32) {
        let (a, len) = (self.list_area(), self.thumb().1);
        let s = &mut self.scroll[(self.kind == 4) as usize];
        s.to = ((y - a.y - 4.0) / (a.h - 8.0 - len).max(1.0) * (s.tall - a.h)).clamp(0.0, (s.tall - a.h).max(0.0));
        s.x = Glide::at(s.to);
        self.live = true;
    }

    fn caret(&mut self, x: f32, keep: bool) {
        let Some(mut p) = self.p.take() else { return };
        let a = self.hits.iter().rev().find(|h| h.id == Id::Find).map(|h| h.a).unwrap_or_default();
        self.find.press(&mut p, crate::paint::TEXT, x - a.x - 14.0, keep);
        self.p = Some(p);
        self.live = true;
    }

    // ---------- клавиши ----------

    fn letter(&mut self, c: u16) {
        // печатать можно сразу, искать поле мышью не нужно
        if c < 32 || c == 127 || self.focus == Focus::List && c == 32 {
            return;
        }
        if self.focus == Focus::List {
            self.focus = Focus::Find;
            let end = self.find.text.len();
            self.find.select(end, end);
        }
        if self.find.letter(c) {
            self.seek();
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        self.live = true;
        match k {
            VK_ESCAPE if self.sure.is_some() => self.sure = None,
            VK_ESCAPE if !self.typed.is_empty() || !self.find.text.is_empty() => {
                self.find.set("");
                self.seek();
            }
            VK_ESCAPE => self.focus = Focus::List,
            VK_TAB => {
                let by = if shift { 4 } else { 1 };
                self.choose((self.kind + by) % 5);
            }
            VK_F if ctrl => {
                self.focus = Focus::Find;
                self.find.all();
            }
            VK_1 | VK_2 | VK_3 | VK_4 | VK_5 if ctrl => {
                // номер карточки на экране: видеокарты или диска может не быть
                let n = (k.0 - VK_1.0) as usize;
                if let Some(i) = (0..5).filter(|i| self.cards[*i].on).nth(n) {
                    self.show(i as u8);
                }
            }
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => self.stride(k),
            VK_HOME | VK_END if self.focus == Focus::List => self.stride(k),
            _ if self.focus == Focus::Find => {
                if self.find.key(k, ctrl, shift) {
                    self.seek();
                }
            }
            VK_DELETE => {
                if let Some(n) = self.chosen() {
                    self.end(n);
                }
            }
            VK_RETURN | VK_SPACE | VK_LEFT | VK_RIGHT if !self.boots() => {
                if let Some(l) = self.chosen().and_then(|n| self.lines.iter().find(|l| l.n == n)).filter(|l| l.count > 1) {
                    let n = l.n;
                    if match k { VK_LEFT => l.open, VK_RIGHT => !l.open, _ => true } {
                        self.toggle(n);
                    }
                }
            }
            VK_RETURN | VK_SPACE => {
                if let Some(n) = self.autos.iter().find(|a| self.sel[1].as_ref() == Some(&a.id) && self.shows(a)).map(|a| a.n) {
                    self.flip(n);
                }
            }
            _ => {}
        }
    }

    fn chosen(&self) -> Option<u32> {
        let id = self.sel[0].as_ref().filter(|_| !self.boots())?;
        self.lines.iter().find(|l| !l.gone && l.id == *id).map(|l| l.n)
    }

    /// Выбор следующей строки клавишами.
    fn stride(&mut self, k: VIRTUAL_KEY) {
        let page = self.page_now();
        // место каждой строки: имя, верх, высота
        let all: Vec<(String, f32, f32)> = if page == 0 {
            self.lines.iter().filter(|l| !l.gone && l.what != What::Title).map(|l| (l.id.clone(), l.to, ROW)).collect()
        } else {
            self.autos.iter().filter(|a| self.shows(a)).enumerate().map(|(i, a)| (a.id.clone(), i as f32 * AUTO, AUTO)).collect()
        };
        if all.is_empty() {
            return;
        }
        let (h, last) = (self.list_area().h, all.len() - 1);
        let at = self.sel[page].as_ref().and_then(|s| all.iter().position(|a| a.0 == *s));
        let leap = ((h / all[0].2) as usize).saturating_sub(1).max(1);
        let to = match (k, at) {
            (VK_HOME, _) | (VK_DOWN | VK_NEXT, None) => 0,
            (VK_END, _) | (_, None) => last,
            (VK_UP, Some(n)) => n.saturating_sub(1),
            (VK_PRIOR, Some(n)) => n.saturating_sub(leap),
            (VK_NEXT, Some(n)) => (n + leap).min(last),
            (_, Some(n)) => (n + 1).min(last),
        };
        self.focus = Focus::List;
        let (id, y, tall) = all[to].clone();
        self.sel[page] = Some(id);
        if self.sure.as_ref().is_some_and(|s| self.chosen() != Some(s.n)) {
            self.sure = None;
        }
        let s = &mut self.scroll[page];
        // над первой строкой видно и её заголовок
        let y0 = if to == 0 { 0.0 } else { y };
        s.to = s.to.min(y0).max(y + tall - h + 4.0);
        self.bar_at = Instant::now();
        self.clamp();
    }

    // ---------- проверки ----------

    #[cfg(debug_assertions)]
    fn test(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        // строки проверка знает по порядку на экране
        let place = |l: &[&str]| l.iter().position(|k| v["k"] == *k || v["by"] == *k).unwrap_or(0) as u8;
        match v["do"].as_str().unwrap_or("") {
            "feed" => {
                self.fed = true;
                self.heard(v["m"].clone());
            }
            "live" => self.fed = false,
            "kind" => self.choose(place(&["all", "app", "back", "win", "boot"])),
            "sort" => self.sort(place(&["n", "c", "m", "d"])),
            "card" => self.show(place(&["cpu", "ram", "gpu", "disk", "net"])),
            "type" => text(&v["text"]).encode_utf16().for_each(|c| self.letter(c)),
            "key" => self.key(VIRTUAL_KEY(n("k") as u16), v["ctrl"] == true, v["shift"] == true),
            "move" => self.moved(n("x"), n("y")),
            "leave" => self.left(),
            "wheel" => self.wheel(n("by")),
            "down" => self.down(v["right"] == true, n("x"), n("y"), false),
            "up" => self.up(v["right"] == true, n("x"), n("y")),
            "click" => {
                self.down(v["right"] == true, n("x"), n("y"), false);
                self.up(v["right"] == true, n("x"), n("y"));
            }
            "clear" => {
                self.paces.clear();
                self.sent.clear();
            }
            _ => {}
        }
        if let Some(f) = v["say"].as_str() {
            let _ = std::fs::write(format!("{f}.part"), self.report().to_string());
            let _ = std::fs::rename(format!("{f}.part"), f);
        }
    }

    #[cfg(debug_assertions)]
    fn report(&self) -> Value {
        let lines: Vec<&Line> = self.lines.iter().filter(|l| !l.gone).collect();
        let at = |n: u32| lines.iter().position(|l| l.n == n).unwrap_or(9999);
        let auto = |n: u32| self.autos.iter().position(|a| a.n == n).unwrap_or(9999);
        let name = |id: Id| match id {
            Id::Row(n) => format!("Row({})", at(n)),
            Id::Many(n) => format!("Many({})", at(n)),
            Id::End(n) => format!("End({})", at(n)),
            Id::Auto(n) => format!("Auto({})", auto(n)),
            Id::Switch(n) => format!("Switch({})", auto(n)),
            id => format!("{id:?}"),
        };
        json!({
            "w": self.w, "h": self.tall, "kind": self.kind, "by": self.by, "find": self.find.string(), "hold": self.hold, "big": self.big, "y": self.scroll[self.page_now()].x.x, "to": self.scroll[self.page_now()].to, "tall": self.scroll[self.page_now()].tall,
            "toast": self.toast.as_ref().filter(|t| t.until > Instant::now()).map(|t| t.text.clone()), "act": self.toast.as_ref().filter(|t| t.until > Instant::now()).and_then(|t| t.act), "ours": self.ours, "asking": self.asking,
            "sure": self.sure.as_ref().map(|s| at(s.n)), "sel": self.sel, "glass": self.glass, "whole": self.whole, "empty": self.empty,
            "cards": self.cards.iter().map(|c| json!([c.name, c.text, c.on])).collect::<Vec<_>>(),
            "rows": lines.iter().map(|l| json!({"id": l.id, "kind": format!("{:?}", l.what), "name": l.name, "y": l.y.x, "to": l.to, "c": l.cpu, "m": l.mem, "d": l.io, "t": [if l.cpu < 0.05 { "0".into() } else { percent(l.cpu) }, size(l.mem), pace(l.io)], "vital": l.vital, "count": l.count, "open": l.open})).collect::<Vec<_>>(),
            "autos": self.autos.iter().map(|a| json!({"id": a.id, "n": a.name, "on": a.on, "wait": a.wait, "note": a.note, "shown": self.shows(a)})).collect::<Vec<_>>(),
            "count": self.counted(), "foot": [f!("Процессов: {}", "Processes: {}", self.last_say["count"]), self.uptime()], "facts": self.facts(),
            "hits": self.hits.iter().map(|h| json!([name(h.id), h.a.x, h.a.y, h.a.w, h.a.h])).collect::<Vec<_>>(),
            "pics": self.pics.values().filter(|p| p.bmp.is_some()).count(), "paces": self.paces, "sent": self.sent, "live": self.live,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!([size(1536.0), size(5.4 * 1_048_576.0), size(1.25 * 1_073_741_824.0)], ["2 КБ", "5 МБ", "1,2 ГБ"]);
        assert_eq!([pace(1000.0), pace(2_097_152.0)], ["0", "2 МБ/с"]);
        assert_eq!([percent(0.04), percent(12.34)], ["0,0 %", "12,3 %"]);
        assert_eq!([thousands(7), thousands(5432), thousands(1234567)], ["7", "5\u{a0}432", "1\u{a0}234\u{a0}567"]);
    }

    #[test]
    fn names_order() {
        let mut all = ["node", "Git", "Звук", "Ёлка", "7-Zip", "Антивирус", "NVIDIA", "Дом"];
        all.sort_by_key(|n| order(n));
        assert_eq!(all, ["7-Zip", "Антивирус", "Дом", "Ёлка", "Звук", "Git", "node", "NVIDIA"]);
    }

    #[test]
    fn reads_rows() {
        let g = group(&json!({"k": "C:\\a.exe", "n": "Ёлка", "w": false, "s": true, "v": false, "c": 1.5, "m": 2e6, "d": 0, "p": [[12, "133000000000000001", "a.exe", 1.5, 2e6, 0]]})).unwrap();
        assert_eq!((g.kind(), g.low.as_str(), g.list[0].pid, g.list[0].created), (3, "ёлка", 12, 133000000000000001));
        assert!(group(&json!({"k": null, "n": "x"})).is_none());
    }
}
