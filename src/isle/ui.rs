//! Кнопки, ползунки, переключатели и списки раскрытого островка. Кадр рисуется целиком, и всё, что можно нажать,
//! называет себя заново (`hit`). Переходы, которые в CSS были `transition`, живут в `Ui::tw` под именем кнопки.
//! Все места в точках сцены: `mid` = 240 это середина островка, `TOP` его верх.
use super::*;
use crate::paint::{r, Align, R, S, TEXT};
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

/// Чья кнопка: по этому нажатие попадает в нужный файл.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Part {
    Nav,
    /// Плашки и уведомления (`pops.rs`).
    Pops,
    /// Музыка (`tune.rs`).
    Tune,
    /// Обзор и таймер (`home.rs`).
    Home,
    /// Громкость и яркость (`loud.rs`).
    Loud,
    /// «Пуск» (`launch.rs`).
    Launch,
    /// Полка (`shelf.rs`).
    Shelf,
    /// Настройки, вид, обои, док, кружки (`options.rs`).
    Options,
    /// Питомец (`yard.rs`).
    Yard,
    /// Погода (`sky.rs`).
    Sky,
    /// Живые события (`events.rs`).
    Events,
    /// История игр (`games.rs`).
    Games,
    /// Экранное время (`hours.rs`).
    Hours,
    /// Модули (`mods.rs`).
    Mods,
    /// Круги работы и отдыха (`focus.rs`).
    Focus,
    /// Буфер обмена (`clip.rs`).
    Clip,
    /// Заметки и напоминания (`jot.rs`).
    Jot,
    /// Снимок экрана (`shot.rs`).
    Shot,
    /// Знакомство (`meet.rs`).
    Meet,
    Code,
    /// Слова песни (`words.rs`).
    Words,
    /// Карточки на рабочем столе и страница о них (`wid.rs`).
    Wid,
    History,
}

/// Имя кнопки: чья, какая и которая по счёту.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key(pub Part, pub &'static str, pub usize);

/// Столько плавных чисел держим без уборки. На виду их не бывает и половины.
const MANY: usize = 1500;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Кнопка: отпустили там же, где нажали.
    Push,
    /// Ползунок: получает долю от 0 до 1, пока его ведут.
    Slide,
    /// Сама следит за мышью: `carried`. Не сдвинули: обычное нажатие.
    Carry,
    /// Список, который крутит колесо. Нажатиям не мешает.
    Scroll,
}

/// Что делает мышь с тем, что взяли (`Kind::Carry`). Места в точках сцены.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Carry {
    /// Сдвинули с места дальше 6 точек.
    Start,
    Move,
    Drop,
    /// Мышь забрали.
    Lost,
}

#[derive(Default)]
pub struct Ui {
    pub hits: Vec<(R, Key, Kind)>,
    /// Рисуется вид, который уходит: нажимать в нём нельзя.
    pub deaf: bool,
    /// Окошко списка: что за его краем, того не нажать, а краешек кнопки не в счёт.
    pub view: Option<R>,
    pub over: Option<Key>,
    pub held: Option<Key>,
    /// Плавные числа и номер кадра, в котором каждое понадобилось последний раз.
    tws: HashMap<(Key, u8), (Tw, u32)>,
    /// То же для показаний: идут к новому числу не спеша, см. `dial`.
    dials: HashMap<(Key, u8), (Tw, u32)>,
    /// Подсветка кнопок и номер кадра, в котором каждую рисовали последний раз.
    warms: HashMap<Key, (Tw, u32)>,
    turn: u32,
    pub now: f64,
    pub still: bool,
    pub tip: Tip,
}

/// Подпись у кнопки, на которой только рисунок: чья, слова, место кнопки, видимость.
pub struct Tip {
    pub key: Option<Key>,
    pub text: String,
    pub at: R,
    pub seen: Tw,
}

impl Default for Tip {
    fn default() -> Tip {
        Tip { key: None, text: String::new(), at: r(0.0, 0.0, 0.0, 0.0), seen: Tw::at(0.0) }
    }
}

/// За сколько кнопка загорается под курсором и гаснет за ним. Загорается почти сразу: иначе, если быстро вести по
/// списку, светятся те, что уже позади, а не та, на которой курсор.
const LIT: (f32, f32) = (0.14, 0.2);

impl Ui {
    /// Новый кадр: кнопки называют себя заново.
    pub fn fresh(&mut self) {
        self.hits.clear();
        self.turn = self.turn.wrapping_add(1);
        // у каждой записки, файла и программы числа свои, и без уборки они копились бы, пока открыт островок
        if self.tws.len() + self.dials.len() + self.warms.len() > MANY && self.turn % 64 == 0 {
            let now = self.turn;
            let new = |n: u32| now.wrapping_sub(n) <= 64;
            self.tws.retain(|_, t| new(t.1));
            self.dials.retain(|_, t| new(t.1));
            self.warms.retain(|_, t| new(t.1));
        }
    }

    pub fn hit(&mut self, a: R, key: Key, kind: Kind) {
        let seen = self.view.map_or(a, |v| super::launch::cut(a, v));
        if !self.deaf && seen.h > a.h * 0.4 {
            self.hits.push((seen, key, kind));
        }
    }

    /// Верхняя кнопка под точкой.
    pub fn at(&self, (x, y): (f32, f32), scroll: bool) -> Option<(R, Key, Kind)> {
        self.hits.iter().rev().find(|h| (h.2 == Kind::Scroll) == scroll && h.0.has(x, y)).copied()
    }

    /// Плавное число, как `transition`: показали впервые, сразу на месте, дальше идёт к `to` за `long` секунд.
    pub fn tw(&mut self, key: Key, slot: u8, to: f32, long: f32, how: Bez) -> f32 {
        let (now, long) = (self.now, if self.still { 0.0 } else { long });
        let (t, seen) = self.tws.entry((key, slot)).or_insert((Tw::at(to), 0));
        *seen = self.turn;
        t.go(now, to, long, 0.0, how);
        t.x(now)
    }

    /// То же для показаний, которые меняются сами: кружок загрузки, уровень звука. Частоты быстрого экрана им не нужно.
    pub fn dial(&mut self, key: Key, slot: u8, to: f32, long: f32, how: Bez) -> f32 {
        let (now, long) = (self.now, if self.still { 0.0 } else { long });
        let (t, seen) = self.dials.entry((key, slot)).or_insert((Tw::at(to), 0));
        *seen = self.turn;
        t.go(now, to, long, 0.0, how);
        t.x(now)
    }

    /// Поставить плавное число сразу на место: отсюда начнётся следующий переход.
    pub fn put(&mut self, key: Key, slot: u8, x: f32) {
        self.tws.insert((key, slot), (Tw::at(x), self.turn));
    }

    /// Где плавное число сейчас.
    pub fn seen(&self, key: Key, slot: u8) -> f32 {
        self.tws.get(&(key, slot)).map_or(0.0, |t| t.0.x(self.now))
    }

    /// То же для того, что светится под курсором: загорается быстро, гаснет мягко.
    pub fn lit(&mut self, key: Key, slot: u8, on: bool) -> f32 {
        self.tw(key, slot, on as u8 as f32, if on { LIT.0 } else { LIT.1 }, OUT)
    }

    /// Насколько кнопка под курсором, от 0 до 1.
    pub fn warm(&mut self, key: Key) -> f32 {
        let on = self.over == Some(key) && self.held.is_none_or(|h| h == key);
        let (now, still, turn) = (self.now, self.still, self.turn);
        let (t, seen) = self.warms.entry(key).or_insert((Tw::at(0.0), turn));
        // её не рисовали: страницу закрывали, и прошлая подсветка уже ни при чём
        if turn.wrapping_sub(*seen) > 1 {
            *t = Tw::at(0.0);
        }
        *seen = turn;
        t.go(now, on as u8 as f32, if still { 0.0 } else if on { LIT.0 } else { LIT.1 }, 0.0, OUT);
        t.x(now)
    }

    /// Насколько светятся кнопка под курсором и все остальные вместе.
    #[cfg(test)]
    pub fn glows(&self) -> (f32, f32) {
        let all = self.warms.iter().filter(|w| w.1 .1 == self.turn).map(|w| (Some(*w.0) == self.over, w.1 .0.x(self.now)));
        all.fold((0.0, 0.0), |s, (on, x)| if on { (s.0 + x, s.1) } else { (s.0, s.1 + x) })
    }

    /// Во сколько раз кнопка сжата нажатием: до `deep`.
    pub fn sink(&mut self, key: Key, deep: f32) -> f32 {
        let on = self.held == Some(key) && self.over == Some(key);
        self.tw(key, 251, if on { deep } else { 1.0 }, 0.35, OUT)
    }

    pub fn busy(&self) -> bool {
        self.tws.values().chain(self.warms.values()).any(|t| t.0.busy(self.now))
    }

    /// Движутся показания.
    pub fn slow(&self) -> bool {
        self.dials.values().any(|t| t.0.busy(self.now))
    }
}

/// Список, который крутят колесом: едет плавно и не дальше краёв.
#[derive(Clone, Copy, Default)]
pub struct Roller {
    at: Glide,
    to: f32,
    max: f32,
}

impl Roller {
    pub fn x(&self) -> f32 {
        self.at.x
    }
    /// Сколько всего можно прокрутить: длина списка минус видимая часть.
    pub fn fit(&mut self, max: f32) {
        self.max = max.max(0.0);
        self.to = self.to.min(self.max);
    }
    /// `d`: точки, вниз больше нуля.
    pub fn turn(&mut self, d: f32) {
        self.to = (self.to + d).clamp(0.0, self.max);
    }
    /// Чтобы часть от `from` до `to` стала видна целиком в окошке высотой `h`.
    pub fn reveal(&mut self, from: f32, to: f32, h: f32) {
        self.to = self.to.min(from).max(to - h).clamp(0.0, self.max);
    }
    pub fn home(&mut self) {
        (self.at, self.to) = (Glide::at(0.0), 0.0);
    }
    pub fn long(&self) -> bool {
        self.max > 0.0
    }
    pub fn step(&mut self, dt: f32) -> bool {
        self.at.go(self.to, dt, 22.0)
    }
}

/// Картинки, которые прислала программа: значки программ, файлов, уведомлений. Имя начинается с того, чья она: `app:`, `file:`, `note:`.
#[derive(Default)]
pub struct Pics(HashMap<String, (crate::bar::Pic, HashMap<u32, (ID2D1Bitmap1, u64)>)>, u64);

/// Столько готовых картинок держим на видеокарте. На виду их десятка три, а программ в списке бывает несколько сотен.
const READY: usize = 200;

impl Pics {
    pub fn put(&mut self, id: String, pic: crate::bar::Pic) {
        self.0.insert(id, (pic, HashMap::new()));
    }
    pub fn has(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }
    pub fn pic(&self, id: &str) -> Option<&crate::bar::Pic> {
        self.0.get(id).map(|p| &p.0)
    }
    /// Оставить только нужные.
    pub fn keep(&mut self, f: impl Fn(&str) -> bool) {
        self.0.retain(|k, _| f(k));
    }
    /// Видеокарта сменилась.
    pub fn fresh(&mut self) {
        self.0.values_mut().for_each(|p| p.1.clear());
    }
    /// Готовая картинка со стороной `side` точек сцены: ужимается один раз хорошим фильтром. Не квадратная отдаётся как есть.
    pub fn at(&mut self, p: &Paint, id: &str, side: f32) -> Option<ID2D1Bitmap1> {
        self.1 += 1;
        let (pic, done) = self.0.get_mut(id)?;
        let px = if pic.1 == pic.2 { ((side * p.scale).round() as u32).clamp(1, pic.1.max(1)) } else { 0 };
        if let Some(b) = done.get_mut(&px) {
            b.1 = self.1;
            return Some(b.0.clone());
        }
        let own = if px == 0 { pic.clone() } else { crate::bar::shrink(&pic.0, pic.1, px) };
        let b = p.bitmap(&own.0, own.1, own.2).ok()?;
        done.insert(px, (b.clone(), self.1));
        self.thin();
        Some(b)
    }
    /// Готовых стало слишком много: отпускаем те, что рисовали давнее всего, сразу четверть.
    fn thin(&mut self) {
        let mut all: Vec<u64> = self.0.values().flat_map(|p| p.1.values().map(|b| b.1)).collect();
        if all.len() > READY {
            all.sort_unstable();
            let old = all[READY / 4];
            self.0.values_mut().for_each(|p| p.1.retain(|_, b| b.1 > old));
        }
    }
}

/// Вид кнопки-таблетки: фон, фон под курсором, цвет букв, начертание.
#[derive(Clone, Copy)]
pub struct Skin {
    pub bg: C,
    pub hot: C,
    pub ink: C,
    pub s: S,
}

pub const PLAIN: Skin = Skin { bg: FILL, hot: 0xffffff2e, ink: INK, s: TEXT };
/// Главная кнопка таймера.
pub const MAIN: Skin = Skin { bg: AMBER, hot: 0xffb859ff, ink: 0x241400ff, s: TEXT.bold() };
/// Обновление.
pub const NEW: Skin = Skin { bg: 0x6ea8ffff, hot: 0x8dbbffff, ink: 0x04142eff, s: TEXT.bold() };

/// Поле поиска: буквы, отступ слева и ширина места под них.
pub const TYPED: S = TEXT.size(140);
pub const FIELD: (f32, f32) = (36.0, 318.0);
const LENS: &str = "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM16 16l4.5 4.5";

/// Имена показаний и их единицы.
pub fn gauge_name(id: &str) -> (&'static str, &'static str) {
    match id {
        "cpu" => (t!("ЦП", "CPU"), ""),
        "ram" => (t!("Память", "Memory"), ""),
        "temp" => (t!("Видео °C", "GPU °C"), "°"),
        "gpu" => (t!("Видео", "GPU"), ""),
        "fan" => (t!("Кулер", "Fan"), ""),
        "vram" => ("VRAM", ""),
        "disk" => (t!("Диск", "Disk"), ""),
        "net" => (t!("Сеть", "Network"), ""),
        "mouse" => (t!("Мышь", "Mouse"), ""),
        "keys" => (t!("Клавиши", "Keyboard"), ""),
        "phones" => (t!("Наушники", "Headset"), ""),
        _ => (t!("Заряд", "Battery"), ""),
    }
}

/// Надпись посередине строки `a`, как ставит её браузер: он округляет высоту строки иначе, и буквы стоят чуть выше.
pub fn say(p: &mut Paint, t: &str, s: S, a: R, c: C) {
    let up = match s.size {
        120 => 0.85,
        130 => 0.4,
        _ => 0.25,
    };
    p.text(t, s, r(a.x, a.y - up, a.w, a.h), c);
}

impl Isle {
    /// Что сказать о кнопке, если по рисунку этого не понять.
    fn about(&self, k: Key) -> Option<&'static str> {
        Some(match (k.0, k.1, k.2) {
            (Part::Nav, "tab", n) if [Tab::Start, Tab::Notes, Tab::Settings].contains(&TABS[n]) => TABS[n].name(),
            (Part::Loud, "mixer", _) => t!("Громкость программ", "App volume"),
            (Part::Loud, "one", n) => return self.mixer_about(n),
            (Part::Loud, "mute", _) => if self.loud.mute { t!("Включить звук", "Unmute") } else { t!("Выключить звук", "Mute") },
            (Part::Home, "rings" | "cell", _) => t!("Выбрать, что показывать", "Choose what to show"),
            (Part::Home, "door", n) => home::about(n)?,
            (Part::Launch, "power", _) => t!("Выключить или перезагрузить", "Shut down or restart"),
            (Part::Launch, "peek", _) => t!("Показать панель Windows", "Show the Windows taskbar"),
            (Part::Options, "bar", n) => [t!("Обычная панель задач", "The usual taskbar"), t!("Внизу пусто", "Nothing at the bottom"), t!("Своя панель с крупными значками", "Our own bar with large icons")].get(n)?,
            (Part::Options, "bg" | "acc", AUTO) => t!("Цвет от ваших обоев", "Color from your wallpaper"),
            (Part::Options, "bg", GLASS) => if self.clear { t!("Прозрачный", "Transparent") } else { t!("Стекло: размывает то, что под ним", "Glass: blurs what is behind") },
            (Part::Options, "rest", n) => self.rest_about(n)?,
            (Part::Options, "set.name" | "set.bin", _) => self.looks_about(k)?,
            (Part::Options, "tone", DAY) => t!("По часам: утро, день, закат и ночь", "By the clock: morning, day, sunset, night"),
            (Part::Options, "tone", COVER) => t!("По обложке песни, которая играет", "From the cover of the song playing"),
            (Part::Yard, name, n) => yard::about(name, n)?,
            (Part::Sky, "where", _) => self.sky_about(),
            (Part::Games, "open", _) => t!("Сколько играли раньше", "How much you played before"),
            (Part::Mods, name, n) => self.mods_about(name, n)?,
            (Part::Clip, name, n) => self.clip_about(name, n)?,
            (Part::Shot, name, _) => self.shot_about(name)?,
            (Part::Focus, "quiet", _) => t!("Откроется «Не беспокоить» в Windows", "Opens Do Not Disturb in Windows"),
            (Part::Jot, "drop", _) => t!("Убрать", "Remove"),
            (Part::Words, "open", _) => t!("Слова песни", "Lyrics"),
            (Part::Words, "bar.early", _) => t!("Строки на полсекунды раньше", "Lines half a second earlier"),
            (Part::Words, "bar.late", _) => t!("Строки на полсекунды позже", "Lines half a second later"),
            (Part::Words, "bar.zero", _) if self.words_moved() => t!("Убрать сдвиг", "Remove the shift"),
            (Part::Words, "bar.other", _) => t!("Показать другие из найденных", "Show other ones that were found"),
            (Part::Wid, name, n) => self.wid_about(name, n)?,
            _ => return None,
        })
    }

    /// Подпись появляется, когда курсор задержался на кнопке; на соседнюю переезжает сразу.
    pub(super) fn tips(&mut self, p: &mut Paint) {
        let now = self.now;
        let found = self.ui.over.filter(|_| self.ui.held.is_none()).and_then(|k| Some((k, self.about(k)?, self.ui.hits.iter().rev().find(|h| h.1 == k)?.0)));
        let t = &mut self.ui.tip;
        let shown = t.seen.x(now) > 0.0;
        if let Some((k, text, at)) = found {
            if t.key != Some(k) || t.text != text {
                (t.key, t.text) = (Some(k), text.into());
            }
            t.at = at;
        }
        let long = if self.still { 0.0 } else { 0.16 };
        t.seen.go(now, found.is_some() as u8 as f32, long, if found.is_some() && !shown { 0.45 } else { 0.0 }, EASE);
        self.live |= t.seen.busy(now);
        let (k, at) = (t.seen.x(now), t.at);
        if k <= 0.004 {
            return;
        }
        const WORDS: S = TEXT.size(115);
        let text = std::mem::take(&mut self.ui.tip.text);
        let w = p.exact(&text, WORDS) + 20.0;
        let span = if self.scene == Open { self.open_width() - 20.0 } else { 384.0 };
        let (left, foot) = (self.stage.0 / 2.0 - span / 2.0, TOP + self.tall.to);
        // под кнопкой, а у нижнего края над ней
        let (y, from) = if at.bottom() + 34.0 < foot { (at.bottom() + 6.0, -4.0) } else { (at.y - 30.0, 4.0) };
        let a = r(p.snap((at.mid().0 - w / 2.0).clamp(left, (left + span - w).max(left))), p.snap(y), w, 24.0);
        let was = p.alpha;
        p.alpha = was * k;
        p.push(a.mid(), (1.0, 1.0), (0.0, from * (1.0 - k)));
        p.fill(a, 12.0, 0x313136ff);
        p.border(a, 12.0, 1.0, 0xffffff1f);
        say(p, &text, S { align: Align::Mid, ..WORDS }, a, INK);
        p.pop();
        p.alpha = was;
        self.ui.tip.text = text;
    }

    /// Кнопка-таблетка на всё место `a`.
    pub(super) fn pill(&mut self, p: &mut Paint, key: Key, a: R, t: &str, how: Skin) {
        self.ui.hit(a, key, Kind::Push);
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.94));
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(a, a.h / 2.0, mix(how.bg, how.hot, hot));
        say(p, t, S { align: Align::Mid, ..how.s }, a, how.ink);
        p.pop();
    }

    /// Круглая кнопка со значком 24 на 24: появляется фон под курсором.
    pub(super) fn round(&mut self, p: &mut Paint, key: Key, a: R, shape: &'static str, side: f32, bold: f32, ink: C) {
        self.ui.hit(a, key, Kind::Push);
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.9));
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(a, a.h / 2.0, fade(FILL, hot));
        let (x, y) = a.mid();
        p.icon(shape, r(x - side / 2.0, y - side / 2.0, side, side), ink, bold);
        p.pop();
    }

    /// Переключатель 42 на 24, прижатый правым краем к `right`, серединой на `y`.
    pub(super) fn switch(&mut self, p: &mut Paint, key: Key, (right, y): (f32, f32), on: bool) {
        let a = r(right - 42.0, y - 12.0, 42.0, 24.0);
        self.ui.hit(a, key, Kind::Push);
        let k = self.ui.tw(key, 0, on as u8 as f32, 0.4, OUT);
        let c = self.ui.tw(key, 1, on as u8 as f32, 0.25, EASE);
        let held = self.ui.held == Some(key);
        let wide = self.ui.tw(key, 2, if held { 21.0 } else { 18.0 }, 0.2, EASE);
        // под курсором чуть светлее, как и все кнопки
        let bg = mix(mix(0x48484dff, self.look.main, c), 0xffffffff, 0.14 * self.ui.warm(key));
        p.fill(a, 12.0, bg);
        p.fill(r(a.x + 3.0 + 18.0 * k, a.y + 3.0, wide, 18.0), 9.0, 0xffffffff);
    }

    /// Строка настроек: подпись слева, высотой `h`.
    pub(super) fn label(&mut self, p: &mut Paint, a: R, t: &str) {
        say(p, t, TEXT, a, INK);
    }

    /// Выбор одного из нескольких, прижатый вправо. Кнопки: `Key(part, name, номер)`.
    pub(super) fn seg(&mut self, p: &mut Paint, key: Key, (right, y): (f32, f32), names: &[&str], at: usize) {
        const ONE: f32 = 62.0;
        let a = r(right - ONE * names.len() as f32 - 4.0, y - 13.0, ONE * names.len() as f32 + 4.0, 26.0);
        p.fill(a, 13.0, FILL);
        let k = self.ui.tw(key, 0, at as f32, 0.4, OUT);
        p.fill(r(a.x + 2.0 + ONE * k, a.y + 2.0, ONE, 22.0), 11.0, 0x5a5a61ff);
        for (n, t) in names.iter().enumerate() {
            let (own, b) = (Key(key.0, key.1, n), r(a.x + 2.0 + ONE * n as f32, a.y + 2.0, ONE, 22.0));
            self.ui.hit(b, own, Kind::Push);
            let on = self.ui.tw(own, 1, (n == at) as u8 as f32, 0.2, EASE);
            let c = on.max(0.6 * self.ui.warm(own));
            say(p, t, TEXT.size(120).mid(), b, mix(DIM, INK, c));
        }
    }

    /// Цвета точками, прижатые вправо.
    pub(super) fn dots(&mut self, p: &mut Paint, key: Key, (right, y): (f32, f32), list: &[C], at: usize) {
        let left = right - 29.0 * list.len() as f32 + 9.0;
        for (n, c) in list.iter().enumerate() {
            let (own, a) = (Key(key.0, key.1, n), r(left + 29.0 * n as f32, y - 10.0, 20.0, 20.0));
            self.ui.hit(a, own, Kind::Push);
            let over = self.ui.over == Some(own);
            let k = self.ui.tw(own, 1, if over { 1.15 } else { 1.0 }, 0.35, OUT);
            let ring = self.ui.tw(own, 2, (n == at) as u8 as f32, 0.25, EASE);
            p.push(a.mid(), (k, k), (0.0, 0.0));
            if ring > 0.0 {
                // кольца, а не круги: у полупрозрачного островка под самой точкой белого быть не должно
                p.border(a.grow(4.5 * ring), 10.0 + 4.5 * ring, 4.5 * ring, fade(0xffffffd0, ring));
                p.border(a.grow(2.5 * ring), 10.0 + 2.5 * ring, 2.5 * ring, self.look.bg);
            }
            p.fill(a, 10.0, *c);
            p.border(a, 10.0, 1.0, 0xffffff40);
            if key.1 == "tone" && n == COVER {
                // нота: краски от обложки
                p.icon("M9.500 17V6.500l8-1.800v10.300M9.500 17a2.200 2.200 0 1 1-4.400 0a2.200 2.200 0 1 1 4.400 0M17.500 15a2.200 2.200 0 1 1-4.400 0a2.200 2.200 0 1 1 4.400 0", r(a.x + 3.0, a.y + 3.0, 14.0, 14.0), 0x000000b8, 2.2);
            }
            if key.1 == "tone" && n == DAY {
                // солнце: небо по часам
                p.icon("M12 8.200a3.800 3.800 0 1 0 0 7.600a3.800 3.800 0 1 0 0-7.600M12 2.800v1.700M12 19.500v1.700M2.800 12h1.700M19.500 12h1.700M5.500 5.500l1.200 1.200M17.300 17.300l1.200 1.200M18.500 5.500l-1.200 1.200M6.700 17.300l-1.200 1.200", r(a.x + 3.0, a.y + 3.0, 14.0, 14.0), 0xffffffe0, 2.2);
            }
            if key.1 == "bg" && n == GLASS {
                // блики на стекле
                p.icon("M7.500 12.500 12.500 7.500M10 17 17 10", a, 0xffffff9c, 1.9);
            }
            if n == AUTO && key.1 != "tone" {
                // картинка: цвет берём от обоев
                let light = (c >> 24 & 255) + (c >> 16 & 255) + (c >> 8 & 255) > 330;
                p.icon("M4.500 17.500 9.500 10l3.700 5 2.300-2.800 4 5.300zM16 7.500h.01", r(a.x + 3.0, a.y + 2.6, 14.0, 14.0), if light { 0x000000b8 } else { 0xffffffd0 }, 2.2);
            }
            p.pop();
        }
    }

    /// Полоса с ползунком: место нажатия высотой 22, сама полоса толще под курсором. `v` от 0 до 1.
    pub(super) fn slider(&mut self, p: &mut Paint, key: Key, a: R, v: f32, c: C) {
        let a = r(a.x, a.y + a.h / 2.0 - 11.0, a.w, 22.0);
        self.ui.hit(a, key, Kind::Slide);
        let held = self.ui.held == Some(key);
        let thick = held || self.ui.over == Some(key) && self.ui.held.is_none();
        let h = self.ui.tw(key, 0, if thick { 10.0 } else { 6.0 }, 0.25, OUT);
        let v = if held {
            self.ui.put(key, 1, v);
            v
        } else {
            self.ui.tw(key, 1, v, 0.18, OUT)
        };
        self.track(p, r(a.x, a.y + 11.0 - h / 2.0, a.w, h), v, c);
    }

    /// Поле поиска высотой 34. `on`: клавиатура у него, `hint`: что написано в пустом.
    /// Возвращает, через сколько секунд мигнуть кареткой.
    pub(super) fn find_box(&mut self, p: &mut Paint, a: R, key: Key, field: &mut crate::field::Field, on: bool, hint: &str) -> Option<f64> {
        let ring = self.ui.tw(key, 0, on as u8 as f32, 0.25, EASE);
        p.fill(a, 17.0, FILL);
        if ring > 0.0 {
            p.border(a.grow(1.5), 18.5, 1.5, fade(0x6ea8ff90, ring));
        }
        p.icon(LENS, r(a.x + 12.0, a.y + 9.75, 15.0, 15.0), if on { INK } else { DIM }, 1.8);
        let b = r(a.x + FIELD.0, a.y - 0.9, a.right() - 14.0 - a.x - FIELD.0, a.h);
        self.ui.hit(b, key, Kind::Slide);
        if field.text.is_empty() {
            // чуть правее каретки: иначе она стоит на первой букве
            p.text(hint, TYPED, r(b.x + 2.5 * ring, b.y, b.w, b.h), DIM);
        }
        let wait = field.draw(p, b, TYPED, on, INK);
        (on && !self.ui.deaf).then_some(wait as f64)
    }

    /// Где мы в длинном списке: тонкая полоска у правого края. `more`: сколько списка не помещается, `at`: сколько прокрутили.
    pub(super) fn thumb(&mut self, p: &mut Paint, key: Key, view: R, more: f32, at: f32) {
        if more <= 1.0 {
            return;
        }
        // снизу у островка круглый угол: до самого края полоска не доходит
        let way = r(view.right() + 7.0, view.y + 3.0, 3.0, view.h - 21.0);
        let tall = (way.h * view.h / (view.h + more)).max(26.0);
        let (x, y) = self.point();
        let hot = self.ui.tw(key, 0, view.has(x, y) as u8 as f32, 0.3, EASE);
        p.fill(r(way.x, way.y + (way.h - tall) * (at / more).clamp(0.0, 1.0), way.w, tall), 1.5, fade(0xffffffff, 0.16 + 0.14 * hot));
    }

    /// Просто полоса, без мыши.
    pub(super) fn track(&mut self, p: &mut Paint, a: R, v: f32, c: C) {
        let round = a.h / 2.0;
        p.fill(a, round, FILL);
        let w = a.w * v.clamp(0.0, 1.0);
        if w > 0.0 {
            // короткая полоса сжимается вместе с краями, как scaleX
            p.fill(r(a.x, a.y, w, a.h), round.min(w / 2.0), c);
        }
    }

    /// Кольцо с числом внутри. `side`: сторона, `bold`: толщина в клетке 36, `part` от 0 до 1.
    pub(super) fn dial(&mut self, p: &mut Paint, (x, y): (f32, f32), side: f32, bold: f32, part: f32, c: C, t: &str, size: u16) {
        let k = side / 36.0;
        p.arc((x, y), 15.5 * k, 1.0, FILL, bold * k);
        p.arc((x, y), 15.5 * k, part.clamp(0.0, 1.0), c, bold * k);
        let s = TEXT.size(size).bold().num().show();
        p.text(t, S { align: Align::Mid, ..s }, r(x - 30.0, y - 12.0 - draw::lift(s), 60.0, 24.0), INK);
    }

    /// Содержимое всплывает: насколько видно и на сколько ещё ниже своего места. `went` секунд назад появилось, `wait` ждёт.
    pub(super) fn rise(&self, went: f32, wait: f32, long: f32) -> (f32, f32) {
        let k = if self.still { 1.0 } else { bend(OUT, (went - wait) / long) };
        (k, 10.0 * (1.0 - k))
    }
}

/// Тот же цвет, видимый в `k` раз слабее.
pub fn fade(c: C, k: f32) -> C {
    c & !255 | ((c & 255) as f32 * k.clamp(0.0, 1.0)).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Подсветка не отстаёт от курсора: новая кнопка горит почти сразу, прежняя гаснет мягко.
    #[test]
    fn follows() {
        let mut u = Ui::default();
        let k = |n| Key(Part::Nav, "a", n);
        let at = |u: &mut Ui, now: f64, over: usize| {
            u.fresh();
            (u.now, u.over) = (now, Some(k(over)));
            [u.warm(k(0)), u.warm(k(1))]
        };
        assert_eq!(at(&mut u, 1.0, 9), [0.0; 2]);
        at(&mut u, 1.1, 0);
        let [on, _] = at(&mut u, 1.14, 0);
        assert!(on > 0.6, "через 40 мс кнопка уже видна: {on}");
        assert_eq!(at(&mut u, 1.25, 0)[0], 1.0);
        at(&mut u, 1.3, 1);
        let [off, on] = at(&mut u, 1.35, 1);
        assert!(off > 0.05 && off < 0.95 && on > off, "курсор ушёл: {off}, {on}");
        assert!(u.busy());
        assert_eq!(at(&mut u, 1.6, 1), [0.0, 1.0]);
        // страницу закрыли вместе с подсветкой и открыли снова
        u.fresh();
        u.fresh();
        assert_eq!(at(&mut u, 9.0, 9), [0.0; 2]);
    }

    #[test]
    fn tweens() {
        let mut u = Ui::default();
        let k = Key(Part::Nav, "a", 0);
        assert_eq!(u.tw(k, 0, 5.0, 1.0, LINE), 5.0, "впервые сразу на месте");
        assert!(!u.busy());
        assert_eq!(u.tw(k, 0, 7.0, 1.0, LINE), 5.0);
        u.now = 0.5;
        assert_eq!(u.tw(k, 0, 7.0, 1.0, LINE), 6.0);
        assert!(u.busy());
        u.now = 1.0;
        assert_eq!(u.tw(k, 0, 7.0, 1.0, LINE), 7.0);
        assert!(!u.busy());
    }

    /// Плавные числа того, чего давно нет, убираются, а те, что на виду, идут своим ходом.
    #[test]
    fn sweeps() {
        let mut u = Ui::default();
        let k = |n| Key(Part::Shelf, "tile", n);
        for f in 0..9000 {
            (u.now, u.over) = (f as f64 / 240.0, Some(k(f / 60)));
            u.fresh();
            for n in 0..12 {
                // каждую четверть секунды в списке новая строка
                let key = k(f / 60 + n);
                for slot in 0..3 {
                    u.tw(key, slot, (n % 2) as f32, 0.3, OUT);
                }
                u.warm(key);
                u.dial(key, 0, n as f32, 0.3, OUT);
            }
        }
        let all = u.tws.len() + u.dials.len() + u.warms.len();
        assert!(all < MANY + 100 * 5, "{all}");
        // уборка пришлась на середину перехода: он не прыгает
        let mut u = Ui::default();
        (0..MANY).for_each(|n| { u.tw(k(n + 10), 0, 0.0, 0.3, OUT); });
        u.tw(k(0), 0, 0.0, 1.0, OUT);
        let mut was = 0.0;
        for f in 1..=240 {
            u.now = f as f64 / 240.0;
            u.fresh();
            let x = u.tw(k(0), 0, 100.0, 1.0, OUT);
            assert!((0.0..8.0).contains(&(x - was)), "кадр {f}: {was} и {x}");
            was = x;
        }
        assert_eq!(u.tws.len(), 1);
    }

    #[test]
    fn finding() {
        let mut u = Ui::default();
        let k = |n| Key(Part::Shelf, "x", n);
        u.hit(r(0.0, 0.0, 100.0, 100.0), k(0), Kind::Scroll);
        u.hit(r(0.0, 0.0, 50.0, 50.0), k(1), Kind::Carry);
        u.hit(r(40.0, 0.0, 10.0, 10.0), k(2), Kind::Push);
        u.deaf = true;
        u.hit(r(0.0, 0.0, 50.0, 50.0), k(3), Kind::Push);
        assert_eq!(u.at((45.0, 5.0), false).map(|h| h.1), Some(k(2)), "крестик поверх плитки");
        assert_eq!(u.at((5.0, 5.0), false).map(|h| h.1), Some(k(1)));
        assert_eq!(u.at((80.0, 80.0), false), None);
        assert_eq!(u.at((80.0, 80.0), true).map(|h| h.1), Some(k(0)));
    }

    /// Список на сотни программ прокрутили до конца: готовых картинок не больше предела, видимые среди них.
    #[test]
    fn thins() {
        let Some(p) = Paint::off((8.0, 8.0), 1.0) else { return println!("Direct2D не ответил") };
        let mut all = Pics::default();
        let name = |n: usize| format!("app:{n}");
        for n in 0..500 {
            all.put(name(n), std::sync::Arc::new((vec![n as u8; 80 * 80 * 4], 80, 80)));
        }
        let ready = |all: &Pics| all.0.values().map(|p| p.1.len()).sum::<usize>();
        for top in (0..470).step_by(5) {
            // на экране тридцать значков, каждый рисуют не один кадр, а тот, что под курсором, ещё и крупнее
            for _ in 0..3 {
                (top..top + 30).for_each(|n| assert!(all.at(&p, &name(n), 32.0).is_some()));
                assert!(all.at(&p, &name(top + 3), 34.6).is_some());
            }
            assert!(ready(&all) <= READY);
            assert!((top..top + 30).all(|n| all.0[&name(n)].1.contains_key(&32)));
        }
        assert!(ready(&all) > READY / 2 && all.0.len() == 500 && all.0[&name(0)].1.is_empty());
        // вернулись к началу
        assert!(all.at(&p, &name(0), 32.0).is_some() && all.at(&p, "app:нет", 32.0).is_none());
    }

    #[test]
    fn scrolling() {
        let mut l = Roller::default();
        l.fit(100.0);
        l.turn(500.0);
        while l.step(0.01) {}
        assert_eq!(l.x(), 100.0);
        l.reveal(20.0, 60.0, 80.0);
        while l.step(0.01) {}
        assert_eq!(l.x(), 20.0);
        l.fit(-5.0);
        while l.step(0.01) {}
        assert!(l.x() == 0.0 && !l.long());
    }
}
