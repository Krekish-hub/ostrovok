//! Темы: обои, цвета, форма и движение одним нажатием. Готовые, свои и две, которые сменяют друг друга утром и вечером.
//! Тема это тот же вид, что уходит в файл `.ostrov` (см. `style.rs`), только без питомца: он друг, а не краска.
use super::options::{self, WALLS};
use super::style::{self, sift};
use super::ui::{fade, say, Key, Kind, Part, Skin, MAIN, PLAIN};
use super::*;
use crate::field::Field;
use crate::paint::{r, Align, R, S, TEXT};
use crate::wall::own::ID;
use crate::wall::sun::{ALL, COVER};
use std::sync::LazyLock;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_RETURN};

const NAME: S = TEXT.size(115);
/// Рисунок темы и шаг между рядами: под рисунком имя.
const ART: f32 = 57.0;
const STEP: f32 = 84.0;
/// Просвет над первым рядом: рамка надетой темы чуть больше карточки.
const HEAD: f32 = 3.0;
const GAP: f32 = 8.0;
const COLS: usize = 3;
/// Строка «днём» или «вечером».
const HALF: f32 = 46.0;
/// Полоска «Вернуть» под списком.
pub(super) const BACK: f32 = 38.0;
/// Своих тем не больше, и столько букв в имени.
const MOST: usize = 8;
const LONG: usize = 24;
/// Сколько секунд после последней примерки помним прежний вид.
const MEMORY: f64 = 600.0;

const PEN: &str = "M5 19l1-4L16.500 4.500a2 2 0 0 1 3 3L9 18zM14.500 6.500l3 3";
const BIN: &str = "M5 7h14M9.500 7V4.500h5V7M7 7l.800 12h8.400L17 7";
const PLUS: &str = "M12 6v12M6 12h12";
const SUN: &str = "O12 12 3.800M12 3.500v2M12 18.500v2M3.500 12h2M18.500 12h2M6 6l1.400 1.400M16.600 16.600 18 18M18 6l-1.400 1.400M7.400 16.600 6 18";
const MOON: &str = "M19 14.500A8 8 0 0 1 9.500 5a7.500 7.500 0 1 0 9.500 9.500z";
const PREV: &str = "M14.500 6l-6 6 6 6";

/// Готовая тема: обои с оттенком, двигаются ли они только за курсором, и выбор в «Виде» по порядку `style::LOOK`.
struct Set {
    id: &'static str,
    name: L,
    /// По каким ещё словам её искать.
    also: &'static str,
    wall: (&'static str, usize, bool),
    look: [u64; 6],
}

/// Одиннадцать: вместе с «Сохранить как сейчас» четыре полных ряда.
const SETS: [Set; 11] = [
    Set { id: "city", name: L("Ночной город", "Night City"), also: "город|неон|фиолетовый|city|neon|purple", wall: ("city", 1, false), look: [3, 3, 1, 0, 2, 2] },
    Set { id: "forest", name: L("Туманный лес", "Misty Forest"), also: "лес|зеленый|тихий|forest|green|quiet", wall: ("forest", 2, true), look: [4, 5, 0, 0, 1, 0] },
    Set { id: "sunset", name: L("Закат в горах", "Mountain Sunset"), also: "горы|красный|теплый|mountains|red|warm", wall: ("peaks", 3, false), look: [6, 4, 0, 0, 1, 1] },
    Set { id: "deep", name: L("Глубина", "Deep Water"), also: "вода|море|медузы|стекло|water|sea|jellyfish|glass", wall: ("deep", 0, false), look: [5, 5, 0, 0, 1, 0] },
    Set { id: "rain", name: L("Дождливый вечер", "Rainy Evening"), also: "дождь|улица|фонари|осень|теплый|rain|street|lamps|autumn|warm", wall: ("rain", 3, false), look: [0, 4, 1, 0, 1, 0] },
    Set { id: "aurora", name: L("Северное сияние", "Northern Lights"), also: "север|небо|озеро|зеленый|aurora|north|sky|lake|green", wall: ("aurora", 0, false), look: [2, 0, 0, 0, 2, 1] },
    Set { id: "milky", name: L("Млечный путь", "Milky Way"), also: "звезды|космос|синий|stars|space|blue", wall: ("stars", 0, false), look: [2, 1, 1, 0, 1, 1] },
    Set { id: "noir", name: L("Нуар", "Noir"), also: "черно-белый|серый|строгий|black and white|gray|strict", wall: ("city", 4, true), look: [0, 6, 0, 1, 0, 0] },
    // и обои, и островок берут цвет обложки, а до первой песни у волн свой
    Set { id: "beat", name: L("В такт музыке", "To the Beat"), also: "музыка|обложка|песня|волны|music|cover|song|waves", wall: ("waves", COVER, false), look: [6, 6, 0, 0, 2, 2] },
    Set { id: "sun", name: L("Вслед за солнцем", "Follow the Sun"), also: "по часам|день|рассвет|светлый|day|sunrise|light", wall: ("forest", DAY, false), look: [6, 6, 0, 0, 1, 1] },
    Set { id: "blank", name: L("Чистый лист", "Clean Slate"), also: "обычный|как было|сбросить|default|reset", wall: ("none", 0, false), look: [0, 0, 0, 0, 1, 1] },
];

/// Готовые темы в том же виде, что и свои.
static READY: LazyLock<[Value; SETS.len()]> = LazyLock::new(|| {
    SETS.map(|s| {
        let look: Map<_, _> = style::LOOK.iter().zip(s.look).map(|((k, _), n)| (k.to_string(), json!(n))).collect();
        json!({"look": look, "wall": {"id": s.wall.0, "tone": s.wall.1, "calm": s.wall.2}})
    })
});

/// Своя тема.
struct Mine {
    id: u64,
    name: String,
    v: Value,
    /// Убрана, но пока страница открыта, её можно вернуть.
    gone: bool,
    /// Когда появилась: карточка вырастает на глазах.
    born: f64,
}

#[derive(Default)]
pub struct Looks {
    mine: Vec<Mine>,
    /// Какую карточку переименовываем.
    naming: Option<usize>,
    field: Field,
    /// Каким был вид до первой примерки и когда была последняя.
    was: Value,
    at: f64,
    /// Что сказано на полоске: остаётся на ней, пока она уходит.
    said: String,
}

/// Имя без лишнего по краям и не длиннее, чем помещается.
fn tidy(t: &str) -> String {
    t.trim().chars().filter(|c| !c.is_control()).take(LONG).collect::<String>().trim_end().into()
}

/// Свои темы из файла настроек. Испорченное пропускаем.
fn read(v: &Value) -> Vec<Mine> {
    let one = |m: &Value| Some(Mine { id: m["id"].as_u64()?, name: Some(tidy(m["name"].as_str()?)).filter(|t| !t.is_empty())?, v: bare(m)?, gone: false, born: -9.0 });
    v.as_array().into_iter().flatten().filter_map(one).take(MOST).collect()
}

/// Вид без питомца и без всего, чего мы не знаем.
fn bare(v: &Value) -> Option<Value> {
    let mut all = sift(v).unwrap_or(json!({}));
    // своя картинка бывает только в своей теме: в чужом файле `sift` её не пропустит
    let own = &v["wall"];
    if own["id"] == ID && own["file"].as_str().is_some_and(crate::wall::own::fits) {
        all["wall"] = json!({"id": ID, "tone": 0, "calm": own["calm"] == true, "fit": (own["fit"] == 1) as u8, "file": own["file"], "dye": own["dye"].as_u64().map(|c| c as C)});
    }
    let m = all.as_object_mut()?;
    m.remove("pet");
    (!m.is_empty()).then_some(all)
}

/// Всё, о чём говорит тема, сейчас так и есть.
fn same(set: &Value, now: &Value) -> bool {
    // у обоев Windows ни оттенка, ни движения нет, у своей картинки нет оттенка
    let (plain, own) = (set["wall"]["id"] == "none" && now["wall"]["id"] == "none", set["wall"]["id"] == ID);
    let part = |part: &str, k: &str, v: &Value| match k {
        "tone" | "dye" if own && part == "wall" => true,
        "fit" => (now[part][k] == 1) == (*v == 1),
        _ => now[part][k] == *v,
    };
    ["look", "dock", "wall"].into_iter().filter(|part| *part != "wall" || !plain).all(|p| set[p].as_object().into_iter().flatten().all(|(k, v)| part(p, k, v)))
}

/// Как назвать вид: обои и их оттенок.
fn call(v: &Value) -> String {
    const HUES: [L; ALL] = [L("ночь", "night"), L("сумерки", "dusk"), L("хвоя", "pine"), L("закат", "sunset"), L("туман", "mist"), L("по часам", "by clock"), L("по обложке", "by cover")];
    let wall = &v["wall"];
    match WALLS.iter().find(|w| wall["id"] == w.0 && w.0 != "none") {
        None => t!("Мой вид", "My look").into(),
        Some(w) if w.0 == ID => t!("Свои обои", "Own wallpaper").into(),
        Some(w) => match wall["tone"].as_u64().and_then(|n| HUES.get(n as usize)) {
            Some(hue) => format!("{}, {hue}", w.1),
            None => w.1.to_string(),
        },
    }
}

/// Что нужно знать, чтобы нарисовать тему.
#[derive(Clone, Copy)]
struct Face {
    wall: usize,
    tone: usize,
    /// Цвет обложки, если хоть одна уже была.
    hue: Option<C>,
    look: Look,
    /// Характер движения: им же раскрывается капсула на карточке.
    how: Bez,
}

/// Рабочий стол в уменьшении: обои и док. Капсулу рисуем отдельно, она живая.
fn desk(p: &mut Paint, (w, h): (f32, f32), f: Face) {
    let art = WALLS[f.wall].2;
    let k = (w / 120.0).max(h / 64.0);
    let put = |p: &mut Paint, paint: &dyn Fn(C) -> C| {
        p.push((0.0, 0.0), (k, k), ((w - 120.0 * k) / 2.0, h - 64.0 * k));
        for (d, c, bold) in art {
            if *bold > 0.0 {
                p.icon(d, r(0.0, 0.0, 24.0, 24.0), paint(*c), *bold);
            } else {
                p.figure(d, paint(*c));
            }
        }
        p.pop();
    };
    let light = |c: C| (c >> 24).max(c >> 16 & 255).max(c >> 8 & 255) as f32 / 255.0;
    if f.wall == 0 {
        put(p, &|c| c);
    } else if f.tone == DAY {
        // по часам: слева рассвет, посередине день, справа долгий закат
        const PARTS: usize = 58;
        for n in 0..PARTS {
            let x = n as f32 / (PARTS - 1) as f32;
            let hour = if x < 0.25 { 4.9 + 8.0 * x } else if x < 0.5 { 6.9 + 44.0 * (x - 0.25) } else { 17.9 + 6.8 * (x - 0.5) };
            let t = sun::at(hour, 172.0).0;
            let a = r(w * n as f32 / PARTS as f32, 0.0, w / PARTS as f32 + 0.5, h);
            p.clip(a);
            p.rise(a, 0.0, t.top, t.low);
            // огни днём не горят, а дальнее светлее ближнего
            put(p, &|c| if light(c) > 0.6 { fade(c, 1.0 - t.day) } else { mix(t.ink, t.low, light(c) * 1.5) });
            p.unclip();
        }
    } else {
        let paint = |c| match f.hue.filter(|_| f.tone == COVER) {
            // тёмное остаётся тёмным, а светлое светлее самой обложки
            Some(hue) => {
                let k = light(c);
                let ink = if k < 0.6 { mix(0x07070bff, hue | 255, k * 1.3) } else { mix(hue | 255, 0xffffffff, k - 0.55) };
                ink & !255 | c & 255
            }
            None => options::tinted(c, f.tone),
        };
        p.rise(r(0.0, 0.0, w, h), 0.0, paint(0x070a16ff), paint(0x2a4590ff));
        put(p, &paint);
    }
    let bar = r(w / 2.0 - 29.0, h - 15.0, 58.0, 11.0);
    let bg = if f.look.bg & 255 < 255 { fade(f.look.bg, 0.8) } else { mix(f.look.bg, 0xffffffff, 0.07) };
    p.fill(bar, 4.0, bg);
    p.border(bar, 4.0, 0.5, 0xffffff2e);
    for (n, c) in [0xf5f5f7ff, f.look.main, 0xc9ccd4ff, mix(f.look.shelf, 0xffffffff, 0.45), 0x8f95a3ff].into_iter().enumerate() {
        p.fill(r(bar.x + 5.0 + 10.4 * n as f32, bar.y + 2.2, 6.4, 6.4), 2.0, c);
    }
}

impl Isle {
    // ---------- что есть ----------

    pub(super) fn looks_kept(&mut self, v: &Value) {
        self.looks.mine = read(v);
        self.looks.naming = None;
    }

    fn looks_store(&mut self) {
        let list: Vec<Value> = self.looks.mine.iter().filter(|m| !m.gone).map(|m| {
            let mut v = m.v.clone();
            (v["id"], v["name"]) = (json!(m.id), json!(m.name));
            v
        }).collect();
        self.store("looks", json!(list));
    }

    /// Тема номер `n`: сначала готовые, за ними свои. Убранной нет.
    fn looks_one(&self, n: usize) -> Option<&Value> {
        READY.get(n).or_else(|| self.looks.mine.get(n - SETS.len()).filter(|m| !m.gone).map(|m| &m.v))
    }

    pub(super) fn looks_name(&self, n: usize) -> String {
        match SETS.get(n) {
            Some(s) => s.name.to_string(),
            None => self.looks.mine.get(n - SETS.len()).map_or(String::new(), |m| m.name.clone()),
        }
    }

    fn looks_all(&self) -> impl Iterator<Item = usize> + '_ {
        (0..SETS.len() + self.looks.mine.len()).filter(|n| self.looks_one(*n).is_some())
    }

    /// Какая тема надета. Своя важнее: в ней записано больше.
    pub(super) fn looks_worn(&self) -> Option<usize> {
        let now = self.style_now();
        let on = |n: &usize| self.looks_one(*n).is_some_and(|v| same(v, &now));
        self.looks_all().filter(|n| *n >= SETS.len()).find(on).or_else(|| (0..SETS.len()).find(on))
    }

    fn looks_full(&self) -> bool {
        self.looks.mine.iter().filter(|m| !m.gone).count() >= MOST
    }

    /// Темы, подходящие под запрос в «Пуске»: лучшие первыми.
    pub(super) fn looks_find(&self, q: &str) -> Vec<usize> {
        const COMMON: &str = "тема|темы|оформление|theme|themes|";
        let rate = |n: usize| match SETS.get(n) {
            Some(s) => launch::fits(s.name, s.also, q).max(launch::fits(s.name, COMMON, q).min(1)),
            None if launch::holds(&self.looks_name(n), q) => 9,
            None => launch::fits(L("", ""), COMMON, q).min(1),
        };
        let mut all: Vec<_> = self.looks_all().map(|n| (rate(n), n)).filter(|x| x.0 > 0).collect();
        all.sort_by_key(|x| std::cmp::Reverse(x.0));
        all.into_iter().map(|x| x.1).take(3).collect()
    }

    // ---------- надеть и вернуть ----------

    fn looks_wear(&mut self, n: usize) {
        let (Some(new), mut was) = (self.looks_one(n).cloned(), self.style_now()) else { return };
        if same(&new, &was) {
            return;
        }
        // питомца могли сменить и после примерки: его не возвращаем
        was.as_object_mut().map(|m| m.remove("pet"));
        if self.looks.was.is_null() {
            self.looks.was = was;
        }
        self.looks.at = self.now;
        self.style_wear(&new);
        if !self.still {
            // показать, как теперь движется
            self.w.v += 260.0;
            self.tall.v += 90.0;
            self.force = self.look.moves[0];
        }
        if same(&self.looks.was, &self.style_now()) {
            self.looks.was = Value::Null;
        }
    }

    /// Надеть из «Пуска»: страницы не видно, поэтому вернуть предлагает плашка.
    pub(super) fn looks_put(&mut self, n: usize) {
        if let Some(v) = self.looks_one(n).cloned() {
            self.style_put(&v, &self.looks_name(n));
        }
    }

    /// Запомнить нынешний вид. Возвращает номер новой темы.
    fn looks_save(&mut self) -> Option<usize> {
        let v = bare(&self.style_now()).filter(|_| !self.looks_full())?;
        let (name, mine) = (call(&v), &self.looks.mine);
        let taken = |t: &str| mine.iter().any(|m| !m.gone && m.name == t) || SETS.iter().any(|s| s.name.t() == t);
        let name = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") }).find(|t| !taken(t))?;
        let id = mine.iter().map(|m| m.id + 1).max().unwrap_or(0).max((unix() / 1000.0) as u64);
        self.looks.mine.push(Mine { id, name, v, gone: false, born: self.now });
        self.looks_store();
        Some(SETS.len() + self.looks.mine.len() - 1)
    }

    pub(super) fn looks_click(&mut self, k: Key) {
        let (n, own) = (k.2, k.2.wrapping_sub(SETS.len()));
        // нажали мимо поля: имя готово
        self.knobs_drop(false);
        match k.1 {
            "set" => self.looks_wear(n),
            "set.new" => {
                if let Some(n) = self.looks_save() {
                    self.looks_show(n);
                }
            }
            "set.undo" => {
                let was = self.looks.was.take();
                self.style_wear(&was);
            }
            "set.name" => {
                self.looks.field.set(&self.looks_name(n));
                self.looks.field.all();
                self.looks.naming = Some(n);
                self.knobs_take();
            }
            "set.bin" | "set.ret" => {
                let gone = k.1 == "set.bin";
                if !gone && self.looks_full() {
                    return;
                }
                if let Some(m) = self.looks.mine.get_mut(own) {
                    m.gone = gone;
                    self.looks_store();
                }
            }
            "dusk" => {
                self.dusk_flip();
                // под переключателем появились две строки: показать их
                self.knobs_reveal(f32::MAX, f32::MAX);
            }
            "dusk.day" | "dusk.night" => self.dusk_turn(k.1 == "dusk.night", n > 0),
            _ => {}
        }
    }

    // ---------- имя ----------

    pub(super) fn looks_naming(&self) -> bool {
        self.looks.naming.is_some()
    }

    pub(super) fn looks_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        match vk {
            VK_RETURN => self.knobs_drop(false),
            VK_ESCAPE => {
                self.looks.naming = None;
                self.knobs_drop(false);
            }
            _ => drop(self.looks.field.key(vk, ctrl, shift)),
        }
    }

    pub(super) fn looks_letter(&mut self, c: u16) {
        if self.looks.field.text.len() < LONG {
            self.looks.field.letter(c);
        }
    }

    pub(super) fn looks_slid(&mut self, x: f32, done: bool) {
        if let Some(mut p) = self.p.take() {
            self.looks.field.press(&mut p, NAME, x * (self.looks_wide() - 8.0), self.ui.held.is_some() && !done);
            self.p = Some(p);
        }
    }

    /// Поле закрылось: что в нём было, то и имя. Пустое оставляет прежнее.
    pub(super) fn looks_named(&mut self) {
        let name = tidy(&self.looks.field.string());
        let Some(n) = self.looks.naming.take() else { return };
        if let Some(m) = self.looks.mine.get_mut(n - SETS.len()).filter(|m| !name.is_empty() && m.name != name) {
            m.name = name;
            self.looks_store();
        }
    }

    // ---------- вечером другая ----------

    /// Солнце над горизонтом. Считаем так же, как обои по часам: место человека для этого не нужно.
    fn sunny(&self) -> bool {
        let t = self.time();
        let (hour, day) = sun::when(t.month, t.day, t.hour, t.min);
        sun::at(hour, day).0.sun.is_some_and(|u| u.abs() <= 1.0)
    }

    pub(super) fn dusk_on(&self) -> bool {
        self.pref("dusk")["on"] == true
    }

    /// Какая тема днём или вечером. Свою могли и убрать: тогда готовая.
    fn dusk_at(&self, night: bool) -> usize {
        let id = &self.pref("dusk")[if night { "night" } else { "day" }];
        let usual = if night { "city" } else { "sun" };
        let known = |n: &usize| match SETS.get(*n) {
            Some(s) => *id == s.id,
            None => *id == self.looks.mine[n - SETS.len()].id,
        };
        self.looks_all().find(known).or_else(|| SETS.iter().position(|s| s.id == usual)).unwrap_or(0)
    }

    fn dusk_id(&self, n: usize) -> Value {
        SETS.get(n).map_or_else(|| json!(self.looks.mine[n - SETS.len()].id), |s| json!(s.id))
    }

    fn dusk_flip(&mut self) {
        let (on, night) = (!self.dusk_on(), !self.sunny());
        let (mut now, mut other) = (self.dusk_at(night), self.dusk_at(!night));
        if on {
            // сейчас ничего не меняем. Свой вид без темы потерялся бы вечером: запоминаем и его
            now = self.looks_worn().or_else(|| self.looks_save()).unwrap_or(now);
            if now == other {
                other = if now == 0 { SETS.len() - 2 } else { 0 };
            }
        }
        let (day, dark) = if night { (other, now) } else { (now, other) };
        self.store("dusk", json!({"on": on, "day": self.dusk_id(day), "night": self.dusk_id(dark), "last": if night { "night" } else { "day" }}));
    }

    /// Следующая или прежняя тема для дня или вечера. Одну и ту же на оба не ставим.
    fn dusk_turn(&mut self, night: bool, next: bool) {
        let (now, other) = (self.dusk_at(night), self.dusk_at(!night));
        let all: Vec<usize> = self.looks_all().filter(|n| *n != other).collect();
        let at = all.iter().position(|n| *n == now).unwrap_or(0);
        let to = all[(at + if next { 1 } else { all.len() - 1 }) % all.len()];
        let mut dusk = self.pref("dusk").clone();
        let part = if night { "night" } else { "day" };
        dusk[part] = self.dusk_id(to);
        // выбрали тему заново: прежние правки к ней не относятся
        dusk["own"].as_object_mut().map(|m| m.remove(part));
        self.store("dusk", dusk);
        // выбирают то, что сейчас и надето: сразу видно
        if night != self.sunny() {
            self.looks_wear(to);
        }
    }

    /// Вид, который человек поправил руками поверх темы дня или вечера. None: стоит сама тема.
    fn dusk_mine(&self, night: bool) -> Option<Value> {
        let part = if night { "night" } else { "day" };
        if self.dusk_on() && self.pref("dusk")["last"] == part {
            return (self.looks_worn() != Some(self.dusk_at(night))).then(|| bare(&self.style_now())).flatten();
        }
        bare(&self.pref("dusk")["own"][part])
    }

    /// Раз в минуту вместе с часами. Меняем только на границе дня: до неё выбранное руками остаётся.
    /// А на границе запоминаем его: через сутки вернётся оно, а не голая тема, иначе настройки будто сбрасывались бы сами.
    pub(super) fn dusk_tick(&mut self) {
        let part = if self.sunny() { "day" } else { "night" };
        // под игрой не трогаем: смена подождёт её конца
        if !self.dusk_on() || self.pref("dusk")["last"] == part || self.spot.covered {
            return;
        }
        let (mut own, new) = (Map::new(), self.dusk_mine(part == "night"));
        for (k, night) in [("day", false), ("night", true)] {
            if let Some(v) = self.dusk_mine(night) {
                own.insert(k.into(), v);
            }
        }
        let mut dusk = self.pref("dusk").clone();
        (dusk["last"], dusk["own"]) = (json!(part), json!(own));
        self.store("dusk", dusk);
        if let Some(v) = new.or_else(|| self.looks_one(self.dusk_at(part == "night")).cloned()) {
            self.looks.was = Value::Null;
            self.style_wear(&v);
            if !cfg!(test) {
                crate::log::note(if part == "night" { "вид: надели вечерний" } else { "вид: надели дневной" });
            }
        }
    }

    // ---------- страница ----------

    /// Открыли страницу: убранное забываем, а прежний вид помним, если примеряли недавно.
    pub(super) fn looks_open(&mut self) {
        self.looks.mine.retain(|m| !m.gone);
        if self.now - self.looks.at > MEMORY {
            self.looks.was = Value::Null;
        }
    }

    pub(super) fn looks_step(&self) -> bool {
        self.tab == Tab::Sets && !self.still && self.looks.mine.iter().any(|m| self.now - m.born < 0.5)
    }

    fn looks_wide(&self) -> f32 {
        (368.0 - GAP * (COLS - 1) as f32) / COLS as f32
    }

    /// Высота карточек: готовые, свои и «Сохранить».
    pub(super) fn looks_tall(&self) -> f32 {
        HEAD + (SETS.len() + self.looks.mine.len() + 1).div_ceil(COLS) as f32 * STEP
    }

    /// Сколько места внизу занимает полоска «Вернуть».
    pub(super) fn looks_back(&self) -> f32 {
        if self.looks.was.is_null() { 0.0 } else { BACK }
    }

    /// Место карточки `n` от угла списка.
    fn looks_seat(&self, n: usize) -> (f32, f32) {
        ((self.looks_wide() + GAP) * (n % COLS) as f32, HEAD + STEP * (n / COLS) as f32)
    }

    fn face(&self, v: &Value) -> Face {
        let tint = options::wall_color(&v["wall"], self.sky(), self.hue).map_or(self.tint, Tint::of);
        let how = [EASE, OUT, [0.34, 1.56, 0.64, 1.0]][Isle::chosen(&v["look"], "move", 3, 1)];
        Face { wall: WALLS.iter().position(|w| v["wall"]["id"] == w.0).unwrap_or(0), tone: Isle::chosen(&v["wall"], "tone", ALL, 0), hue: self.hue, look: Look::read(&v["look"], tint), how }
    }

    /// Маленький рабочий стол в рамке `a`. `go`: насколько раскрыта капсула.
    fn looks_pic(p: &mut Paint, a: R, round: f32, f: Face, zoom: f32, go: f32) {
        let key = [f.wall, f.tone, f.hue.filter(|_| f.tone == COVER).unwrap_or(0) as usize, f.look.bg as usize, f.look.main as usize, f.look.shelf as usize, (a.w * 4.0) as usize].into_iter().fold(7, |k: usize, v| k.wrapping_mul(1_000_003) ^ v);
        let pic = p.sketch(("look", key), (a.w, a.h), |p| desk(p, (a.w, a.h), f));
        pic.iter().for_each(|b| p.crop(b, a, round, 1.0 + 0.06 * zoom));
        let k = a.w / 117.0;
        let (w, h, top) = ((30.0 + 26.0 * go) * k, (7.5 + 5.0 * go) * k, if f.look.notch { 0.0 } else { 4.0 * k });
        let b = r(a.mid().0 - w / 2.0, a.y + top, w, h);
        let own = if f.look.notch { r(b.x, b.y - 8.0, b.w, b.h + 8.0) } else { b };
        p.clip(r(a.x, a.y, a.w, a.h));
        p.fill(own, h / 2.0 * f.look.round, f.look.bg);
        p.border(own, h / 2.0 * f.look.round, 0.6, 0xffffff30);
        p.unclip();
        let y = b.mid().1;
        p.fill(r(b.x + h * 0.5, y - 0.8 * k, (7.0 + 3.0 * go) * k, 1.6 * k), 0.8 * k, 0xf5f5f7ff);
        let dot = (1.6 + 0.9 * go) * k;
        p.oval(r(b.right() - h * 0.62 - dot, y - dot, dot * 2.0, dot * 2.0), f.look.main);
    }

    pub(super) fn looks_cards(&mut self, p: &mut Paint, a: R) {
        let (worn, wide) = (self.looks_worn(), self.looks_wide());
        let went = self.went(Tab::Sets);
        let (all, was) = (SETS.len() + self.looks.mine.len(), p.alpha);
        for n in 0..=all {
            let (x, y) = self.looks_seat(n);
            let seen = |y: f32| self.ui.view.is_none_or(|v| a.y + y + STEP > v.y && a.y + y < v.bottom());
            // карточки поднимаются волной вслед за строками
            let (rise, by) = self.rise(went, 0.05 + 0.025 * n.min(12) as f32, 0.45);
            if n == all {
                // новая тема встала на место «Сохранить», и оно переезжает дальше
                let key = Key(Part::Options, "set.new", 0);
                let (x, y) = (self.ui.tw(key, 1, x, 0.45, OUT), self.ui.tw(key, 2, y, 0.45, OUT));
                p.alpha = was * rise;
                self.looks_new(p, r(a.x + x, a.y + y + by, wide, ART), worn);
            } else if seen(y) {
                p.alpha = was * rise;
                self.looks_card(p, r(a.x + x, a.y + y + by, wide, ART), n, worn == Some(n));
            }
        }
        p.alpha = was;
    }

    fn looks_card(&mut self, p: &mut Paint, a: R, n: usize, on: bool) {
        let key = Key(Part::Options, "set", n);
        let mine = n.checked_sub(SETS.len()).and_then(|n| self.looks.mine.get(n));
        let (own, gone, born) = (mine.is_some(), mine.is_some_and(|m| m.gone), mine.map_or(-9.0, |m| m.born));
        let Some(f) = mine.map(|m| &m.v).or(READY.get(n)).map(|v| self.face(v)) else { return };
        let (whole, was) = (r(a.x, a.y, a.w, ART + 22.0), p.alpha);
        let near = self.ui.over.is_some_and(|k| k.0 == Part::Options && k.2 == n && matches!(k.1, "set" | "set.name" | "set.bin")) && !gone;
        if !gone {
            self.ui.hit(whole, key, Kind::Push);
        }
        let sink = self.ui.sink(key, 0.96);
        let grown = if self.still { 1.0 } else { bend(OUT, (self.now - born) as f32 / 0.45) };
        let size = sink * (0.86 + 0.14 * grown);
        let hot = self.ui.tw(key, 0, near as u8 as f32, 0.6, OUT);
        let go = self.ui.tw(key, 1, near as u8 as f32, 0.5, f.how);
        let ring = self.ui.tw(key, 2, on as u8 as f32, 0.3, EASE);
        let away = self.ui.tw(key, 3, gone as u8 as f32, 0.3, EASE);
        p.push(a.mid(), (size, size), (0.0, 0.0));
        p.alpha = was * grown * (1.0 - 0.78 * away);
        Isle::looks_pic(p, a, 13.0, f, hot, go);
        p.alpha = was * grown;
        if ring > 0.0 {
            p.border(a.grow(2.0 * ring), 13.0 + 2.0 * ring, 2.0 * ring, fade(self.look.main, ring));
        }
        if away > 0.004 && gone && !self.looks_full() {
            p.alpha = was * away;
            let (t, s) = (t!("Вернуть", "Undo"), TEXT.size(120).bold());
            let w = p.exact(t, s) + 26.0;
            self.pill(p, Key(Part::Options, "set.ret", n), r(a.mid().0 - w / 2.0, a.mid().1 - 13.0, w, 26.0), t, Skin { s, ..MAIN });
        }
        // у своей под курсором карандаш и корзина: по углам, чтобы не мешать капсуле посередине
        let tools = self.ui.lit(key, 4, own && near);
        if tools > 0.004 {
            p.alpha = was * tools;
            for (x, name, icon) in [(a.x + 4.0, "set.name", PEN), (a.right() - 24.0, "set.bin", BIN)] {
                let b = r(x, a.y + 4.0, 20.0, 20.0);
                p.fill(b, 10.0, 0x000000a8);
                self.round(p, Key(Part::Options, name, n), b, icon, 13.0, 1.8, INK);
            }
        }
        p.alpha = was * grown;
        let line = r(a.x + 3.0, a.bottom() + 4.0, a.w - 6.0, 16.0);
        if self.looks.naming == Some(n) {
            self.looks_field(p, line, n);
        } else {
            let name = if gone { t!("Убрана", "Removed").into() } else { self.looks_name(n) };
            say(p, &name, NAME, line, if gone { DIM } else { mix(mix(DIM, INK, 0.55), INK, hot.max(ring)) });
        }
        p.pop();
        p.alpha = was;
    }

    /// Поле вместо имени под карточкой.
    fn looks_field(&mut self, p: &mut Paint, a: R, n: usize) {
        p.fill(r(a.x - 3.0, a.y - 1.5, a.w + 6.0, a.h + 3.0), 6.0, FILL);
        p.border(r(a.x - 3.0, a.y - 1.5, a.w + 6.0, a.h + 3.0), 6.0, 1.0, fade(self.look.main, 0.7));
        let b = r(a.x + 1.0, a.y - 0.4, a.w - 2.0, a.h);
        // такое имя кнопки ставит над собой курсор для текста
        self.ui.hit(b, Key(Part::Options, "find", n + 1), Kind::Slide);
        let mut field = std::mem::take(&mut self.looks.field);
        let wait = field.draw(p, b, NAME, true, INK);
        self.looks.field = field;
        if !self.ui.deaf {
            self.later(Due::Own(Part::Options, super::knobs::BLINK), wait as f64);
        }
    }

    /// Последнее место: «Сохранить как сейчас».
    fn looks_new(&mut self, p: &mut Paint, a: R, worn: Option<usize>) {
        let key = Key(Part::Options, "set.new", 0);
        let (here, full) = (worn.is_some_and(|n| n >= SETS.len()), self.looks_full());
        let on = !here && !full;
        if on {
            self.ui.hit(a, key, Kind::Push);
        }
        let (hot, k, was) = (self.ui.warm(key), self.ui.sink(key, 0.96), p.alpha);
        let lit = self.ui.tw(key, 0, on as u8 as f32, 0.3, EASE);
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(a, 13.0, fade(0xffffffff, 0.05 + 0.02 * lit + 0.06 * hot));
        p.border(a, 13.0, 1.0, fade(0xffffffff, 0.08 + 0.1 * hot));
        let (x, y) = a.mid();
        p.alpha = was * lit;
        p.icon(PLUS, r(x - 9.0, a.y + 7.0 - hot, 18.0, 18.0), mix(DIM, INK, hot), 1.9);
        p.alpha = was;
        let two = match () {
            _ if full => [t!("Восемь своих,", "Eight saved,"), t!("больше не храним", "that is the limit")],
            _ if here => [t!("Нынешний вид", "The current look"), t!("уже здесь", "is already here")],
            _ => [t!("Сохранить", "Save the"), t!("как сейчас", "current look")],
        };
        let c = mix(fade(DIM, 0.75 + 0.25 * lit), INK, hot);
        for (n, t) in two.into_iter().enumerate() {
            say(p, t, S { align: Align::Mid, ..NAME }, r(a.x, y - 14.5 + 8.0 * lit + 14.0 * n as f32, a.w, 14.0), c);
        }
        p.pop();
    }

    /// Две строки: тема на день и тема на вечер. Стрелки листают.
    pub(super) fn looks_pair(&mut self, p: &mut Paint, a: R) {
        let dark = !self.sunny();
        for (n, (night, icon, name)) in [(false, SUN, t!("Днём", "By day")), (true, MOON, t!("Вечером", "After sunset"))].into_iter().enumerate() {
            let b = r(a.x, a.y + HALF * n as f32, a.w, HALF);
            let (y, own) = (b.mid().1, if night { "dusk.night" } else { "dusk.day" });
            let now = self.ui.tw(Key(Part::Options, own, 9), 0, (night == dark) as u8 as f32, 0.4, EASE);
            p.icon(icon, r(b.x, y - 8.0, 16.0, 16.0), mix(DIM, AMBER, now), 1.8);
            say(p, name, TEXT, r(b.x + 24.0, y - 10.0, 96.0, 20.0), mix(DIM, INK, 0.5 + 0.5 * now));
            // поправленное руками показываем таким, какое оно есть: оно и вернётся
            let mine = self.dusk_mine(night);
            let at = if mine.is_some() { usize::MAX } else { self.dusk_at(night) };
            for (n, icon, x) in [(0, PREV, b.x + 106.0), (1, super::knobs::NEXT, b.right() - 26.0)] {
                self.round(p, Key(Part::Options, own, n), r(x, y - 13.0, 26.0, 26.0), icon, 14.0, 2.0, INK);
            }
            let mid = r(b.x + 136.0, y - 18.0, 62.0, 36.0);
            let was = p.alpha;
            // прежняя и новая тают друг в друга
            for m in 0..SETS.len() + self.looks.mine.len() {
                let k = self.ui.tw(Key(Part::Options, own, 10 + m), 0, (m == at) as u8 as f32, 0.35, EASE);
                let Some(f) = self.looks_one(m).filter(|_| k > 0.004).map(|v| self.face(v)) else { continue };
                p.alpha = was * k;
                Isle::looks_pic(p, mid, 8.0, f, 0.0, 0.0);
                p.alpha = was * k * k;
                say(p, &self.looks_name(m), TEXT, r(mid.right() + 11.0, y - 10.0 + if m == at { 5.0 } else { -5.0 } * (1.0 - k), b.right() - 32.0 - mid.right() - 11.0, 20.0), INK);
            }
            let k = self.ui.tw(Key(Part::Options, own, 8), 0, mine.is_some() as u8 as f32, 0.35, EASE);
            if let Some(v) = mine {
                let worn = self.looks_all().find(|n| self.looks_one(*n).is_some_and(|set| same(set, &v)));
                let name = worn.map_or(t!("Мой вид", "My look").into(), |n| self.looks_name(n));
                p.alpha = was * k;
                Isle::looks_pic(p, mid, 8.0, self.face(&v), 0.0, 0.0);
                p.alpha = was * k * k;
                say(p, &name, TEXT, r(mid.right() + 11.0, y - 10.0 + 5.0 * (1.0 - k), b.right() - 32.0 - mid.right() - 11.0, 20.0), INK);
            }
            p.alpha = was;
        }
    }

    /// Тема значком в списке «Пуска»: цвет обоев, островок и его кнопка.
    pub(super) fn looks_badge(&self, p: &mut Paint, a: R, n: usize) {
        let Some(v) = self.looks_one(n) else { return };
        let (f, wall) = (self.face(v), options::wall_color(&v["wall"], self.sky(), self.hue).unwrap_or(0x2a5bd7ff));
        p.rise(a, 7.5, mix(wall, 0x000000ff, 0.55), wall);
        p.fill(r(a.x + 4.0, a.y + 5.0, 16.0, 7.0), 3.5 * f.look.round, f.look.bg | 0xff);
        p.oval(r(a.x + 14.0, a.y + 7.0, 3.0, 3.0), f.look.main);
        p.fill(r(a.x + 6.0, a.bottom() - 6.5, 12.0, 2.5), 1.25, 0xffffff90);
    }

    /// Полоска под списком: что надели и кнопка «Вернуть». `a`: место шириной со страницу, `k`: насколько она выехала.
    pub(super) fn looks_strip(&mut self, p: &mut Paint, a: R, k: f32) {
        if k <= 0.004 {
            return;
        }
        let (was, deaf, off) = (p.alpha, self.ui.deaf, self.looks.was.is_null());
        self.ui.deaf |= off;
        if !off {
            self.looks.said = self.looks_worn().map_or(t!("Вид изменён", "Look changed").into(), |n| self.looks_name(n));
        }
        p.alpha = was * k;
        let y = a.y + 12.0 * (1.0 - k);
        let (t, s) = (t!("Вернуть, как было", "Put it back"), TEXT.size(120));
        let w = p.exact(t, s) + 26.0;
        p.icon(super::pops::PALETTE, r(a.x + 1.0, y + 5.0, 17.0, 17.0), self.look.main, 1.8);
        say(p, &self.looks.said.clone(), s, r(a.x + 26.0, y, a.w - w - 40.0, 27.0), INK);
        self.pill(p, Key(Part::Options, "set.undo", 0), r(a.right() - w, y + 0.5, w, 26.0), t, Skin { s, ..PLAIN });
        (p.alpha, self.ui.deaf) = (was, deaf);
    }

    /// Показать карточку `n`, если она ниже края.
    fn looks_show(&mut self, n: usize) {
        let y = self.looks_seat(n).1;
        self.knobs_reveal(y, y + STEP);
    }

    pub(super) fn looks_about(&self, k: Key) -> Option<&'static str> {
        Some(match k.1 {
            "set.name" if self.looks.naming != Some(k.2) => t!("Переименовать", "Rename"),
            "set.bin" => t!("Убрать", "Remove"),
            _ => return None,
        })
    }

    #[cfg(debug_assertions)]
    pub(super) fn looks_report(&self) -> Value {
        let l = &self.looks;
        json!({
            "list": (0..SETS.len() + l.mine.len()).map(|n| self.looks_name(n)).collect::<Vec<_>>(), "gone": l.mine.iter().filter(|m| m.gone).count(),
            "worn": self.looks_worn(), "naming": l.naming, "undo": !l.was.is_null(), "now": self.style_now(),
            "dusk": {"on": self.dusk_on(), "day": self.dusk_at(false), "night": self.dusk_at(true), "sunny": self.sunny()},
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<Value>>>;
    /// Последние две готовые и первая своя.
    const OWN: usize = SETS.len();
    const BLANK: usize = OWN - 1;
    const SUN: usize = OWN - 2;

    /// `at`: который час. В декабре солнце садится около пяти.
    fn isle(keep: Value, at: &str) -> (Isle, Log) {
        let log = Log::default();
        let own = log.clone();
        // Конструктор уже вызывает tick. До установки вымышленных часов смену темы откладываем.
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: true }, keep.as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false);
        i.fixed = Some(Moment::of(&format!("2026-12-25T{at}:00")).expect("valid fixture time"));
        i.spot.covered = false;
        i.show(Tab::Sets);
        (i, log)
    }

    fn tap(i: &mut Isle, name: &'static str, n: usize) {
        i.options_click(Key(Part::Options, name, n));
    }

    fn names(i: &Isle) -> Vec<String> {
        i.looks_all().skip(SETS.len()).map(|n| i.looks_name(n)).collect()
    }

    #[test]
    fn ready() {
        assert_eq!(options::tinted(0x2a4590ff, COVER), 0x2a4590ff, "без обложки цвет свой");
        for (n, (s, v)) in SETS.iter().zip(&*READY).enumerate() {
            assert_eq!(bare(v).as_ref(), Some(v), "{}: всё из наших списков", s.name);
            assert!(SETS[..n].iter().all(|o| o.id != s.id && o.wall != s.wall && o.name != s.name), "{}", s.name);
            assert!(s.also == s.also.to_lowercase() && !s.also.contains('ё'), "{}", s.name);
        }
    }

    #[test]
    fn wearing() {
        let (mut i, log) = isle(json!({"pet.id": "cat", "look": {"size": 2}}), "14:00");
        assert_eq!(i.looks_worn(), Some(BLANK), "нетронутый островок и есть чистый лист");
        let was = i.style_now();
        log.lock().unwrap().clear();
        tap(&mut i, "set", 1);
        assert_eq!((i.looks_worn(), i.pet.id.as_str(), i.whole("look")["size"].as_u64()), (Some(1), "cat", Some(2)), "питомец и размер свои");
        assert!(log.lock().unwrap().iter().any(|m| *m == json!({"t": "wall", "id": "forest", "tone": 2, "calm": true})));
        // цвет перетекает, а не прыгает
        assert!(i.look.bg == BG[0] && i.dye.1.bg == BG[4]);
        tap(&mut i, "set", 3);
        assert!(i.looks_back() > 0.0);
        tap(&mut i, "set.undo", 0);
        assert!(i.looks_worn() == Some(BLANK) && i.looks_back() == 0.0 && same(&was, &i.style_now()), "сразу к тому, что было до первой");
        // «В такт музыке»: обои сразу знают, что песня играет
        i.heard(&json!({"t": "media", "title": "Проба", "artist": "Проба", "playing": true, "pos": 1.0, "dur": 100.0, "at": 0}));
        log.lock().unwrap().clear();
        tap(&mut i, "set", SUN - 1);
        assert_eq!(i.whole("wall")["tone"], COVER);
        assert!(log.lock().unwrap().iter().any(|m| m["t"] == "sing" && m["play"] == true));
        tap(&mut i, "set.undo", 0);
        // сами вернулись к началу: возвращать нечего
        tap(&mut i, "set", 2);
        tap(&mut i, "set", BLANK);
        assert_eq!(i.looks_back(), 0.0);
        // про примерку помним недолго
        tap(&mut i, "set", 2);
        i.show(Tab::Home);
        i.now += 60.0;
        i.show(Tab::Sets);
        assert!(i.looks_back() > 0.0);
        i.now += MEMORY + 1.0;
        i.show(Tab::Home);
        i.show(Tab::Sets);
        assert_eq!(i.looks_back(), 0.0);
    }

    #[test]
    fn own_ones() {
        let (mut i, _) = isle(json!({"wall": {"id": "peaks", "tone": 3}, "look": {"bg": 2}}), "14:00");
        tap(&mut i, "set.new", 0);
        tap(&mut i, "tone", 2);
        tap(&mut i, "set.new", 0);
        tap(&mut i, "acc", 3);
        tap(&mut i, "set.new", 0);
        assert_eq!(names(&i), ["Горы, закат", "Горы, хвоя", "Горы, хвоя 2"]);
        assert_eq!(i.looks_worn(), Some(OWN + 2));
        // имя: пустое не берём, длинное укорачиваем
        for (typed, want) in [("   ", "Горы, закат"), ("Мои горы", "Мои горы"), ("Очень длинное имя, которое не поместится", "Очень длинное имя, котор")] {
            tap(&mut i, "set.name", OWN);
            assert!(i.knobs_held() && i.looks_naming());
            i.looks.field.set(typed);
            i.knobs_key(VK_RETURN, false, false);
            assert_eq!((names(&i)[0].as_str(), i.knobs_held()), (want, false));
        }
        tap(&mut i, "set.name", OWN);
        "Я".encode_utf16().for_each(|c| i.knobs_letter(c));
        i.knobs_key(VK_ESCAPE, false, false);
        assert_eq!(names(&i)[0], "Очень длинное имя, котор", "передумали");
        // убрали и вернули на то же место; ушли со страницы, и уже не вернуть
        tap(&mut i, "set.bin", OWN + 1);
        assert_eq!((names(&i).len(), i.pref("looks").as_array().unwrap().len()), (2, 2));
        tap(&mut i, "set.ret", OWN + 1);
        assert_eq!(names(&i)[1], "Горы, хвоя");
        tap(&mut i, "set.bin", OWN + 1);
        i.show(Tab::Home);
        i.show(Tab::Sets);
        assert_eq!((names(&i).len(), i.looks.mine.len()), (2, 2));
        // после запуска всё на месте
        let kept = i.pref("looks").clone();
        assert_eq!(names(&isle(json!({"looks": kept}), "14:00").0), names(&i));
        for n in 0..12 {
            tap(&mut i, "acc", n % 6);
            tap(&mut i, "bg", n / 6);
            i.looks_save();
        }
        assert_eq!(names(&i).len(), MOST);
    }

    #[test]
    fn spoiled() {
        let all = json!([{"id": 1, "name": "Да", "look": {"bg": 2, "acc": 99}, "wall": {"id": "C:\\a"}, "pet": {"id": "cat"}}, {"id": 2, "name": " \n", "look": {"bg": 1}}, {"id": "x", "name": "Нет", "look": {"bg": 1}}, {"id": 3, "name": "Пусто"}, 5, null]);
        let good = read(&all);
        assert_eq!((good.len(), &good[0].v), (1, &json!({"look": {"bg": 2}})));
        assert!(read(&json!({"a": 1})).is_empty() && read(&Value::Null).is_empty());
        assert_eq!(read(&json!((0..20).map(|n| json!({"id": n, "name": "а", "look": {"bg": 1}})).collect::<Vec<_>>())).len(), MOST);
    }

    /// Две темы с разными картинками: у каждой своя, и имя, и возврат.
    #[test]
    fn own_pictures() {
        let (mut i, log) = isle(json!({"wall": {"id": "own", "dye": 0x3f74c4ffu32}, "wall.file": "C:\\день.jpg"}), "12:00");
        tap(&mut i, "set.new", 0);
        assert_eq!((names(&i), i.looks_worn()), (vec!["Свои обои".to_string()], Some(OWN)));
        i.store("wall.file", json!("C:\\ночь.mp4"));
        assert_eq!(i.looks_worn(), None, "другая картинка: уже не та тема");
        assert!(i.whole("wall").get("file").is_none(), "«wall» уходит в отчёт, пути в нём быть не должно");
        tap(&mut i, "set.new", 0);
        assert_eq!((names(&i)[1].as_str(), i.looks_worn()), ("Свои обои 2", Some(OWN + 1)));
        log.lock().unwrap().clear();
        tap(&mut i, "set", OWN);
        assert_eq!((i.own_file(), i.looks_worn()), (Some("C:\\день.jpg"), Some(OWN)));
        assert!(log.lock().unwrap().iter().any(|m| m["t"] == "wall" && m["id"] == "own" && m["file"] == "C:\\день.jpg"));
        assert!(i.whole("wall").get("file").is_none());
        // пережили перезапуск
        let kept = read(i.pref("looks"));
        assert_eq!(kept.iter().map(|m| m.v["wall"]["file"].as_str().unwrap()).collect::<Vec<_>>(), ["C:\\день.jpg", "C:\\ночь.mp4"]);
    }

    #[test]
    fn evening() {
        let day = |i: &mut Isle, at: &str| {
            i.fixed = Moment::of(at);
            i.tick();
            i.looks_worn()
        };
        let (mut i, _) = isle(json!({"look": {"bg": 3}}), "12:00");
        assert_eq!(day(&mut i, "2026-12-25T23:00:00"), None, "не просили: не трогаем");
        day(&mut i, "2026-12-25T12:00:00");
        tap(&mut i, "dusk", 0);
        // свой вид не потерялся: теперь это тема, и днём стоит она
        assert_eq!((names(&i), i.dusk_at(false), i.dusk_at(true), i.looks_worn()), (vec!["Мой вид".to_string()], OWN, 0, Some(OWN)));
        assert_eq!(day(&mut i, "2026-12-25T15:00:00"), Some(OWN));
        assert_eq!(day(&mut i, "2026-12-25T21:00:00"), Some(0));
        // выбрали руками: держится до утра
        tap(&mut i, "set", 5);
        assert_eq!(day(&mut i, "2026-12-25T23:30:00"), Some(5));
        assert_eq!(day(&mut i, "2026-12-26T12:00:00"), Some(OWN));
        // листаем вечернюю: сейчас день, поэтому ничего не меняется, а дневную видно сразу
        tap(&mut i, "dusk.night", 1);
        assert_eq!((i.dusk_at(true), i.looks_worn()), (1, Some(OWN)));
        tap(&mut i, "dusk.day", 1);
        assert_eq!((i.dusk_at(false), i.looks_worn()), (0, Some(0)), "по кругу, вечернюю пропускаем");
        tap(&mut i, "dusk.day", 1);
        assert_eq!(i.dusk_at(false), 2);
        // под игрой ждём её конца
        i.spot.covered = true;
        assert_eq!(day(&mut i, "2026-12-26T21:00:00"), Some(2));
        i.spot.covered = false;
        assert_eq!(day(&mut i, "2026-12-26T21:01:00"), Some(1));
        // поправили руками и день, и вечер: через сутки вернулось поправленное, а не голые темы
        let (mut i, _) = isle(json!({"dusk": {"on": true, "day": "sun", "night": "noir", "last": "day"}}), "12:00");
        assert_eq!(i.pref("dusk")["last"], "day", "fixture must use its fixed clock from the start");
        tap(&mut i, "set", SUN);
        let pick = |i: &mut Isle, k: &str, v: u64| {
            let mut look = i.whole("look");
            look[k] = json!(v);
            i.store("look", look);
        };
        pick(&mut i, "bg", 2);
        assert_eq!(day(&mut i, "2026-12-26T21:00:00"), i.looks_all().find(|n| SETS.get(*n).is_some_and(|s| s.id == "noir")));
        pick(&mut i, "bg", 5);
        assert_eq!((day(&mut i, "2026-12-27T12:00:00"), i.whole("look")["bg"].clone()), (None, json!(2)));
        assert_eq!((day(&mut i, "2026-12-27T21:00:00"), i.whole("look")["bg"].clone()), (None, json!(5)));
        assert!(i.dusk_mine(false).is_some_and(|v| v["look"]["bg"] == 2) && i.dusk_mine(true).is_some());
        // вернулись к самой теме: правок больше нет
        let noir = i.dusk_at(true);
        tap(&mut i, "set", noir);
        day(&mut i, "2026-12-28T12:00:00");
        assert_eq!(day(&mut i, "2026-12-28T21:00:00"), Some(noir));
        // выбрали другую дневную: правки к прежней забыты
        tap(&mut i, "dusk.day", 1);
        assert!(i.dusk_mine(false).is_none());
        // тему убрали: вместо неё готовая
        let (mut i, _) = isle(json!({"dusk": {"on": true, "day": 77, "night": "???", "last": "day"}}), "12:00");
        assert_eq!((i.dusk_at(false), i.dusk_at(true), day(&mut i, "2026-12-26T21:01:00")), (SUN, 0, Some(0)));
    }

    #[test]
    fn finding() {
        let (mut i, _) = isle(json!({}), "12:00");
        i.looks_kept(&json!([{"id": 1, "name": "Ёлка", "look": {"bg": 4}}]));
        let first = |i: &Isle, q: &str| i.looks_find(q).first().map_or("-".into(), |n| i.looks_name(*n));
        for (q, want) in [("ночной", "Ночной город"), ("yjxyjq", "Ночной город"), ("night city", "Ночной город"), ("туман", "Туманный лес"), ("нуар", "Нуар"), ("космос", "Млечный путь"), ("елка", "Ёлка"), ("chrome", "-"), ("блокнот", "-")] {
            assert_eq!(first(&i, q), want, "{q}");
        }
        assert_eq!(i.looks_find("тема").len(), 3);
        // вставили в поиск целую страницу текста: ищут на каждую букву, поэтому отвечаем сразу
        let since = std::time::Instant::now();
        assert!((0..40).all(|_| i.looks_find(&"тема в ".repeat(50)).is_empty()));
        assert!(since.elapsed().as_millis() < 200, "{:?}", since.elapsed());
        // из поиска тема надевается сразу, а плашка предлагает вернуть
        i.looks_put(0);
        assert_eq!((i.looks_worn(), i.pop, i.pops.mode, i.open), (Some(0), Some(Update), super::super::pops::Mode::Look, true));
        i.style_undo();
        assert_eq!(i.looks_worn(), Some(BLANK));
    }
}
