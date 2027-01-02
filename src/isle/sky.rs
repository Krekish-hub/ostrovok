//! Погода: строка в «Обзоре», градусы рядом с датой и своя страница. Прогноз и место добывает `src/sky.rs`.
use super::pops::lines;
use super::ui::{fade, say, Key, Kind, Part, Skin, NEW, PLAIN};
use super::*;
use crate::field::Field;
use crate::lang::L;
use crate::paint::{mix, r, R, S, TEXT};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_RETURN};

mod rain;

const BIG: S = TEXT.size(460).bold().show();
const SMALL: S = TEXT.size(110);
/// Высота карточки с часами или днями и строки с найденным местом.
const CARD: f32 = 64.0;
/// За сколько прогноз проявляется, если пришёл на глазах.
const SEEN: f64 = 0.6;
const ROW: f32 = 38.0;
/// Сколько прогноз без свежего ответа ещё чего-то стоит, мс.
pub(super) const STALE: f64 = 3.0 * 3600e3;

/// Номера дел.
const BLINK: u8 = 0;
const ASK: u8 = 1;
const RAIN: u8 = 2;

const GOLD: C = 0xffc93dff;
const MOON: C = 0xd8deffff;
const WHITE: C = 0xe9edf5ff;
const GRAY: C = 0xa9b2c2ff;
const WATER: C = 0x6fb7ffff;
const RAYS: &str = "M12 2.4v2.4M12 19.2v2.4M2.4 12h2.4M19.2 12h2.4M5.2 5.2l1.7 1.7M17.1 17.1l1.7 1.7M5.2 18.8l1.7-1.7M17.1 6.9l1.7-1.7";
const CRESCENT: &str = "M20 14.7A8.5 8.5 0 1 1 9.3 4a6.9 6.9 0 0 0 10.7 10.7z";
const CLOUD: &str = "M7.2 18.6a4.6 4.6 0 0 1-.6-9.16A6.1 6.1 0 0 1 18.3 9.8a4.45 4.45 0 0 1-.5 8.8z";
const BOLT: &str = "M13.4 13.2l-4.6 5.6h3.1l-1.2 4.4 5.1-6.2h-3.2l1.9-3.8z";
const PIN: &str = "M12 21c4.2-4.6 6.5-8 6.5-11a6.5 6.5 0 0 0-13 0c0 3 2.3 6.4 6.5 11zM12 12.2a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6z";
const NEXT: &str = "M9.5 6l6 6-6 6";
pub(super) const WEEK: [L; 7] = [L("пн", "Mon"), L("вт", "Tue"), L("ср", "Wed"), L("чт", "Thu"), L("пт", "Fri"), L("сб", "Sat"), L("вс", "Sun")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Kindly {
    Clear,
    Few,
    Cloud,
    Fog,
    Rain,
    Snow,
    Storm,
}

/// Код погоды (WMO) в рисунок и слова.
pub(super) fn meaning(code: u32) -> (Kindly, &'static str) {
    use Kindly::*;
    match code {
        0 => (Clear, t!("Ясно", "Clear")),
        1 => (Few, t!("Почти ясно", "Mostly clear")),
        2 => (Few, t!("Облачно с прояснениями", "Partly cloudy")),
        3 => (Cloud, t!("Пасмурно", "Overcast")),
        45 | 48 => (Fog, t!("Туман", "Fog")),
        51..=55 => (Rain, t!("Морось", "Drizzle")),
        56 | 57 => (Rain, t!("Ледяная морось", "Freezing drizzle")),
        61 => (Rain, t!("Небольшой дождь", "Light rain")),
        63 => (Rain, t!("Дождь", "Rain")),
        65 => (Rain, t!("Сильный дождь", "Heavy rain")),
        66 | 67 => (Rain, t!("Ледяной дождь", "Freezing rain")),
        71 => (Snow, t!("Небольшой снег", "Light snow")),
        73 => (Snow, t!("Снег", "Snow")),
        75 => (Snow, t!("Сильный снег", "Heavy snow")),
        77 => (Snow, t!("Снежная крупа", "Snow grains")),
        80 | 81 => (Rain, t!("Ливень", "Showers")),
        82 => (Rain, t!("Сильный ливень", "Heavy showers")),
        85 | 86 => (Snow, t!("Снегопад", "Snow showers")),
        95 => (Storm, t!("Гроза", "Thunderstorm")),
        96 | 99 => (Storm, t!("Гроза с градом", "Thunderstorm, hail")),
        _ => (Cloud, t!("Облачно", "Cloudy")),
    }
}

/// «−3°», с настоящим минусом.
pub(super) fn deg(v: i64) -> String {
    format!("{}{}°", if v < 0 { "−" } else { "" }, v.abs())
}

#[derive(Clone, Debug)]
pub(super) struct Hour {
    pub(super) h: u32,
    pub(super) v: i64,
    pub(super) code: u32,
    pub(super) day: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Day {
    pub(super) d: usize,
    /// Optional civil date in older stored forecasts.
    pub(super) date: Option<i32>,
    pub(super) max: i64,
    pub(super) min: i64,
    pub(super) code: u32,
}

#[derive(Clone, Debug)]
pub(super) struct Now {
    pub(super) v: i64,
    pub(super) feel: i64,
    pub(super) wind: i64,
    pub(super) code: u32,
    pub(super) day: bool,
    pub(super) place: String,
    pub(super) rough: bool,
    pub(super) at: f64,
    pub(super) hours: Vec<Hour>,
    pub(super) days: Vec<Day>,
    local_day: Option<i32>,
    utc_offset: Option<i32>,
    /// Осадки по четвертям часа.
    wet: Vec<rain::Wet>,
}

impl Now {
    pub(super) fn read(v: &Value) -> Option<Now> {
        let n = |v: &Value, k: &str| v[k].as_f64().filter(|n| n.abs() < 1e4).map(|n| n as i64);
        let code = |v: &Value| v["code"].as_f64().map(|c| c as u32);
        let list = |k: &str| v[k].as_array().map(|l| l.as_slice()).unwrap_or_default();
        let date = |v: &Value, k: &str| v[k].as_i64().filter(|d| (0..376200).contains(d)).map(|d| d as i32);
        Some(Now {
            v: n(v, "v")?,
            feel: n(v, "feel")?,
            wind: n(v, "wind").unwrap_or(0),
            code: code(v)?,
            day: v["day"] == true,
            place: v["place"].as_str().unwrap_or("").into(),
            rough: v["rough"] == true,
            at: v["at"].as_f64()?,
            hours: list("hours").iter().filter_map(|h| Some(Hour { h: n(h, "h")? as u32 % 24, v: n(h, "v")?, code: code(h)?, day: h["day"] == true })).collect(),
            days: list("days").iter().filter_map(|d| {
                let dated = d["d"].as_u64().is_some_and(|v| v < 7) && d["code"].as_u64().is_some_and(|v| v < 100) &&
                    d["min"].as_i64().is_some() && d["max"].as_i64().is_some();
                Some(Day { d: n(d, "d")? as usize % 7, date: dated.then(|| date(d, "date")).flatten(), max: n(d, "max")?, min: n(d, "min")?, code: code(d)? })
            }).collect(),
            local_day: date(v, "local_day"),
            utc_offset: v["utc_offset"].as_i64().filter(|s| (-43200..=50400).contains(s)).map(|s| s as i32),
            wet: list("wet").iter().filter_map(rain::Wet::read).collect(),
        })
    }

    /// The provider's dated snapshot, not Windows local time. At midnight wait for the next
    /// existing forecast instead of shifting a cached weekday. Older/undated cache is not guessed.
    pub(super) fn forecast_start(&self, now: f64) -> Option<i32> {
        let (today, east) = (self.local_day?, self.utc_offset?);
        let age = now - self.at;
        if !(0.0..STALE).contains(&age) || self.days.len() > 6 { return None; }
        let wall = |ms: f64| ms / 1000.0 + east as f64;
        let civil = |ms: f64| (wall(ms) / 86400.0).floor() as i32;
        if civil(self.at) != today || civil(now) != today { return None; }
        // A cached UTC offset has no transition table. Around a possible midnight change
        // avoid calling an old response tomorrow's forecast; the usual 30-min refresh continues.
        let second = wall(now).rem_euclid(86400.0);
        if age >= 30.0 * 60e3 && !(7200.0..79200.0).contains(&second) { return None; }
        self.forecast_day(today + 1).map(|_| today + 1)
    }

    pub(super) fn forecast_day(&self, date: i32) -> Option<&Day> {
        let mut matches = self.days.iter().filter(|d| d.date == Some(date));
        let one = matches.next()?;
        (matches.next().is_none() && one.d == crate::bar::when::week(date) && one.min <= one.max &&
            (-100..=100).contains(&one.min) && (-100..=100).contains(&one.max) && one.code < 100).then_some(one)
    }
}

struct Town {
    name: String,
    sub: String,
    lat: f64,
    lon: f64,
}

/// Чего ждём от службы.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum Mood {
    #[default]
    Wait,
    Denied,
    Lost,
    Net,
}

/// Что на странице.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    /// Выбор места.
    Setup,
    Wait,
    Full,
}

#[derive(Default)]
pub struct Sky {
    now: Option<Now>,
    /// Когда прогноз появился там, где его не было.
    came: f64,
    mood: Mood,
    /// Человек открыл выбор места, хотя погода уже есть.
    pick: bool,
    field: Field,
    /// Клавиатура у поля.
    held: bool,
    /// Найденное и для каких букв. None: ещё ищем.
    towns: Option<Vec<Town>>,
    net: bool,
    rain: rain::Rain,
}

impl Isle {
    fn sky_key(name: &'static str, n: usize) -> Key {
        Key(Part::Sky, name, n)
    }

    pub(super) fn sky_on(&self) -> bool {
        self.pref("sky")["on"] == true
    }

    /// Прогноз, если он ещё чего-то стоит.
    fn sky_now(&self) -> Option<&Now> {
        self.sky.now.as_ref().filter(|n| self.sky_on() && unix() - n.at < STALE)
    }

    /// Idle capsule only shows a fresh, plausible observation, never a loading or error placeholder.
    pub(super) fn idle_weather(&self) -> Option<&Now> {
        let n = self.sky_now()?;
        let age = unix() - n.at;
        ((0.0..STALE).contains(&age) && (-100..=100).contains(&n.v) &&
            matches!(n.code, 0..=3 | 45 | 48 | 51..=57 | 61 | 63 | 65..=67 | 71 | 73 | 75 | 77 | 80..=82 | 85 | 86 | 95 | 96 | 99)).then_some(n)
    }

    fn sky_look(&self) -> Look {
        match (self.sky_now(), self.sky.mood) {
            _ if self.sky.pick || !self.sky_on() => Look::Setup,
            (Some(_), _) => Look::Full,
            (None, Mood::Denied | Mood::Lost) => Look::Setup,
            _ => Look::Wait,
        }
    }

    /// Попросить погоду по нынешней настройке. `ask`: человек сам выбрал «Определить», Windows может спросить его.
    pub(super) fn sky_ask(&self, ask: bool) {
        let mut v = self.pref("sky").clone();
        if v.is_object() {
            (v["t"], v["do"], v["ask"]) = (json!("sky"), json!("set"), json!(ask));
            self.ask(v);
        }
    }

    pub(super) fn sky_heard(&mut self, v: &Value) {
        match v["state"].as_str().unwrap_or("") {
            "ok" => {
                if let Some(n) = Now::read(v) {
                    if self.sky_now().is_none() {
                        self.sky.came = self.now;
                    }
                    (self.sky.now, self.sky.mood) = (Some(n), Mood::Wait);
                    self.rain_plan();
                }
            }
            "wait" => (self.sky.now, self.sky.mood) = (None, Mood::Wait),
            "denied" => self.sky.mood = Mood::Denied,
            "lost" => self.sky.mood = Mood::Lost,
            "net" => self.sky.mood = Mood::Net,
            // пока искали, могли набрать другое
            "found" if v["text"] == self.sky.field.string().trim() => {
                let list = v["list"].as_array().map(|l| l.as_slice()).unwrap_or_default();
                self.sky.net = v["net"] == true;
                self.sky.towns = Some(list.iter().filter_map(|t| Some(Town { name: t["name"].as_str()?.into(), sub: t["sub"].as_str().unwrap_or("").into(), lat: t["lat"].as_f64()?, lon: t["lon"].as_f64()? })).take(4).collect());
            }
            _ => return,
        }
        self.go();
    }

    pub(super) fn sky_due(&mut self, n: u8) {
        match n {
            BLINK => self.live = true,
            ASK => self.ask(json!({"t": "sky", "do": "find", "text": self.sky.field.string().trim()})),
            RAIN => self.rain_due(),
            _ => {}
        }
    }

    // ---------- клавиатура ----------

    pub(super) fn sky_held(&self) -> bool {
        self.sky.held
    }

    /// Курсор ушёл, а человек набирает название: островок остаётся открытым.
    pub(super) fn sky_stays(&self) -> bool {
        self.sky.held && self.focused(true)
    }

    fn sky_take(&mut self) {
        if !self.sky.held {
            self.sky.held = true;
            self.focus(true, false);
        }
    }

    /// Отдать клавиатуру. `keep`: её уже забрало другое окно.
    pub(super) fn sky_drop(&mut self, keep: bool) {
        if std::mem::take(&mut self.sky.held) {
            self.never(Due::Own(Part::Sky, BLINK));
            self.focus(false, keep);
            self.live = true;
        }
    }

    /// Зовётся в конце `go`: страницу закрыли, поле больше ни к чему.
    pub(super) fn sky_scene(&mut self) {
        let on = self.scene == Open && self.tab == Tab::Sky;
        if !on {
            self.sky_drop(false);
            if self.sky.pick || !self.sky.field.text.is_empty() {
                self.never(Due::Own(Part::Sky, ASK));
                (self.sky.pick, self.sky.towns) = (false, None);
                self.sky.field.set("");
            }
        }
    }

    fn sky_typed(&mut self) {
        self.sky.towns = None;
        if self.sky.field.string().trim().chars().count() > 1 {
            // на каждую букву службу не спрашиваем
            self.later(Due::Own(Part::Sky, ASK), 0.45);
        } else {
            self.never(Due::Own(Part::Sky, ASK));
        }
        self.go();
    }

    pub(super) fn sky_press(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        match vk {
            VK_ESCAPE if !self.sky.field.text.is_empty() => {
                self.sky.field.set("");
                self.sky_typed();
            }
            VK_ESCAPE => self.sky_drop(false),
            VK_RETURN => self.sky_choose(0),
            _ => {
                let was = self.sky.field.string();
                self.sky.field.key(vk, ctrl, shift);
                if self.sky.field.string() != was {
                    self.sky_typed();
                }
            }
        }
    }

    pub(super) fn sky_letter(&mut self, c: u16) {
        // название длиннее не бывает
        if self.sky.field.text.len() < 60 && self.sky.field.letter(c) {
            self.sky_typed();
        }
    }

    pub(super) fn sky_slid(&mut self, _k: Key, x: f32, _done: bool) {
        let fresh = !self.sky.held;
        self.sky_take();
        if let Some(mut p) = self.p.take() {
            self.sky.field.press(&mut p, ui::TYPED, x * ui::FIELD.1, !fresh && self.ui.held.is_some() && !_done);
            self.p = Some(p);
        }
    }

    // ---------- нажатия ----------

    pub(super) fn sky_set(&mut self, v: Value, ask: bool) {
        self.sky_drop(false);
        self.store("sky", v);
        (self.sky.now, self.sky.mood, self.sky.pick, self.sky.towns) = (None, Mood::Wait, false, None);
        // место другое, и дождь там свой
        self.sky.rain = rain::Rain::default();
        self.rain_plan();
        self.sky.field.set("");
        self.sky_ask(ask);
        self.go();
    }

    fn sky_choose(&mut self, n: usize) {
        if let Some(t) = self.sky.towns.as_ref().and_then(|l| l.get(n)) {
            self.sky_set(json!({"on": true, "auto": false, "name": t.name, "lat": t.lat, "lon": t.lon}), false);
        }
    }

    pub(super) fn sky_click(&mut self, k: Key) {
        match k.1 {
            "open" => self.show(Tab::Sky),
            "auto" => self.sky_set(json!({"on": true, "auto": true}), true),
            "off" => self.sky_set(json!({"on": false}), false),
            "town" => self.sky_choose(k.2),
            "where" => {
                self.sky.pick = !self.sky.pick;
                self.go();
            }
            "allow" | "source" => self.ask(json!({"t": "sky", "do": k.1})),
            _ => {}
        }
    }

    // ---------- рисунок ----------

    /// Большой рисунок на странице и карточка дождя движутся, но не чаще 60 кадров.
    pub(super) fn sky_spin(&self) -> bool {
        !self.still && !self.spot.covered && (self.scene == Soon || self.scene == Open && self.tab == Tab::Sky && match self.sky_look() { Look::Full => true, Look::Wait => self.sky.mood == Mood::Wait, Look::Setup => false })
    }

    /// Прогноз пришёл, пока островок открыт: насколько он уже проявился.
    fn sky_seen(&self) -> f32 {
        if self.still { 1.0 } else { bend(EASE, ((self.now - self.sky.came) / SEEN) as f32) }
    }

    pub(super) fn sky_step(&self) -> bool {
        self.now < self.sky.came + SEEN && (self.scene == Peek || self.scene == Open && matches!(self.tab, Tab::Home | Tab::Sky))
    }

    pub(super) fn sky_tall(&self) -> f32 {
        match self.sky_look() {
            // пока ждём, места столько же, сколько займёт прогноз: иначе островок рос бы рывком, когда тот придёт
            Look::Wait | Look::Full => 74.0 + CARD * 2.0 + 8.0 + 26.0,
            Look::Setup if self.sky.field.text.is_empty() => 42.0 + 40.0 + if self.sky_trouble().is_some() { 40.0 } else { 0.0 } + 50.0,
            Look::Setup => 42.0 + self.sky.towns.as_ref().map_or(1, |t| t.len().max(1)) as f32 * ROW + 8.0,
        }
    }

    /// Градусы рядом с датой и место под них вместе с рисунком. Место одно и то же для любых чисел и пока прогноза
    /// ещё ждём: дата рядом не двигается, что бы ни пришло.
    pub(super) fn sky_brief(&self, p: &mut Paint) -> Option<(String, f32)> {
        let t = match self.sky_now() {
            Some(n) => deg(n.v),
            None if self.sky_on() && self.sky.mood == Mood::Wait => String::new(),
            None => return None,
        };
        let w = p.exact(&t, TEXT).max(p.exact("−20°", TEXT)) + 21.0;
        Some((t, w))
    }

    pub(super) fn sky_mark(&self, p: &mut Paint, (x, y): (f32, f32), by: f32, t: &str) {
        let (was, seen) = (p.alpha, if self.sky_now().is_some() { self.sky_seen() } else { 0.0 });
        if seen < 1.0 {
            p.alpha = was * (1.0 - seen);
            p.fill(r(x + 1.0, y + by - 7.0, 14.0, 14.0), 7.0, FILL);
            p.fill(r(x + 21.0, y + by - 4.0, 22.0, 8.0), 4.0, FILL);
        }
        if let Some(n) = self.sky_now() {
            p.alpha = was * seen;
            glyph(p, n.code, n.day, (x + 8.0, y + by), 18.0, None);
            p.drift(t, TEXT, r(x + 21.0, y - 10.0, 60.0, 20.0), by, DIM);
        }
        p.alpha = was;
    }

    /// Строка в «Обзоре», высотой 30.
    pub(super) fn sky_row(&mut self, p: &mut Paint, a: R) {
        let key = Isle::sky_key("open", 0);
        self.ui.hit(a, key, Kind::Push);
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.97));
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(a, 15.0, mix(FILL, 0xffffff2e, hot));
        let y = a.mid().1;
        p.icon(NEXT, r(a.right() - 24.0 + 2.0 * hot, y - 7.0, 14.0, 14.0), DIM, 2.0);
        let (now, was) = (self.sky_now().cloned(), p.alpha);
        let seen = if now.is_some() { self.sky_seen() } else { 0.0 };
        // одна надпись гаснет, и только потом на её месте проявляется другая
        if seen < 0.5 {
            p.alpha = was * (1.0 - seen * 2.0);
            p.icon(PIN, r(a.x + 12.0, y - 8.0, 16.0, 16.0), DIM, 1.8);
            let t = match self.sky.mood {
                Mood::Wait => t!("Узнаю погоду…", "Checking the weather…"),
                // щелчок по строке открывает страницу с этим полем
                Mood::Denied | Mood::Lost => t!("Впишите город или посёлок", "Type a city or town"),
                Mood::Net => t!("Служба погоды не отвечает", "The weather service is silent"),
            };
            say(p, t, TEXT, r(a.x + 36.0, a.y, a.w - 70.0, a.h), DIM);
        }
        p.alpha = was * (seen * 2.0 - 1.0).max(0.0);
        if let Some(n) = now {
            glyph(p, n.code, n.day, (a.x + 20.0, y), 22.0, None);
            const WARM: S = TEXT.size(140).bold().show();
            let t = deg(n.v);
            let x = a.x + 38.0;
            let w = draw::wide(p, &t, WARM);
            p.text(&t, WARM, r(x, y - 10.0 - draw::lift(WARM), w + 20.0, 20.0), INK);
            let (x, word) = (x + w + 9.0, meaning(n.code).1);
            let w = p.exact(word, TEXT);
            say(p, word, TEXT, r(x, a.y, w + 2.0, a.h), DIM);
            let left = x + w + 14.0;
            let wide = p.exact(&n.place, TEXT).min(a.right() - 30.0 - left);
            if wide > 20.0 {
                say(p, &n.place, TEXT, r(a.right() - 30.0 - wide, a.y, wide + 1.0, a.h), DIM);
            }
        }
        p.alpha = was;
        p.pop();
    }

    pub(super) fn sky_page(&mut self, p: &mut Paint, a: R) {
        match self.sky_look() {
            Look::Setup => self.sky_setup(p, a),
            Look::Full => self.sky_full(p, a),
            Look::Wait => {
                p.fill(r(a.x, a.y + 74.0, a.w, CARD), 18.0, FILL);
                p.fill(r(a.x, a.y + 82.0 + CARD, a.w, CARD), 18.0, FILL);
                self.sky_bones(p, a);
                self.sky_where(p, a);
            }
        }
    }

    /// Прогноза ещё нет: на его местах бледные полоски и кружки, медленно мерцают. Когда он придёт, встанет ровно на них.
    fn sky_bones(&self, p: &mut Paint, a: R) {
        let was = p.alpha;
        let bone = |p: &mut Paint, x: f32, y: f32, w: f32, h: f32| p.fill(r(x - w / 2.0, y - h / 2.0, w, h), h.min(18.0) / 2.0, FILL);
        // волна идёт слева направо
        let beat = |p: &mut Paint, x: f32| p.alpha = was * if self.still { 0.8 } else { 0.72 + 0.28 * ((self.now * 2.6) as f32 - (x - a.x) / 90.0).sin() };
        beat(p, a.x + 29.0);
        p.fill(r(a.x + 7.0, a.y + 9.0, 44.0, 44.0), 22.0, FILL);
        beat(p, a.x + 96.0);
        bone(p, a.x + 96.0, a.y + 31.0, 56.0, 30.0);
        for (n, w) in [104.0, 72.0, 150.0].into_iter().enumerate() {
            beat(p, a.x + 170.0);
            bone(p, a.x + 138.0 + w / 2.0, a.y + 13.0 + 18.0 * n as f32, w, 9.0);
        }
        for (row, all) in [8, 5].into_iter().enumerate() {
            let (one, y) = (a.w / all as f32, a.y + 74.0 + (CARD + 8.0) * row as f32);
            for n in 0..all {
                let x = a.x + one * (n as f32 + 0.5);
                beat(p, x);
                bone(p, x, y + 11.0, 16.0, 7.0);
                bone(p, x, y + 31.0, 18.0, 18.0);
                bone(p, x, y + 51.0, if row == 0 { 20.0 } else { 36.0 }, 8.0);
            }
        }
        p.alpha = was;
        let t = if self.sky.mood == Mood::Net { t!("Служба погоды не отвечает, спрошу ещё раз", "The weather service is silent, will ask again") } else { t!("Узнаю погоду…", "Checking the weather…") };
        say(p, t, SMALL, r(a.x + 4.0, a.y + 74.0 + CARD * 2.0 + 13.0, a.w - 8.0, 17.0), DIM);
    }

    pub(super) fn sky_about(&self) -> &'static str {
        if self.sky_now().is_some_and(|n| n.rough) { t!("Место примерное, впишите точное", "Rough location, type the exact one") } else { t!("Другое место", "Other place") }
    }

    fn sky_where(&mut self, p: &mut Paint, a: R) {
        self.round(p, Isle::sky_key("where", 0), r(a.right() - 32.0, a.y + 1.0, 32.0, 32.0), PIN, 17.0, 1.8, DIM);
    }

    fn sky_full(&mut self, p: &mut Paint, a: R) {
        let Some(n) = self.sky_now().cloned() else { return };
        // пришёл на глазах: полоски гаснут, а он проявляется на их месте
        let (was, seen) = (p.alpha, self.sky_seen());
        let went = self.went(Tab::Sky).min((self.now - self.sky.came) as f32);
        if seen < 1.0 {
            p.alpha = was * (1.0 - seen);
            self.sky_bones(p, a);
        }
        p.alpha = was * seen;
        let t = if self.still { None } else { Some((self.now % 3600.0) as f32) };
        glyph(p, n.code, n.day, (a.x + 29.0, a.y + 31.0), 62.0, t);
        let (big, x) = (deg(n.v), a.x + 68.0);
        let w = draw::wide(p, &big, BIG);
        p.text(&big, BIG, r(x, a.y + 31.0 - 28.0 - draw::lift(BIG), w + 20.0, 56.0), INK);
        let x = x + w + 14.0;
        let place = match (n.place.as_str(), n.rough) {
            ("", _) => t!("Ваше место", "Your location").into(),
            (t, true) => format!("≈ {t}"),
            (t, false) => t.to_string(),
        };
        let room = a.right() - x - 36.0;
        let more = f!("Ощущается {}, ветер {} м/с", "Feels like {}, wind {} m/s", deg(n.feel), n.wind);
        // в мороз и ветер чисел больше: короче, но целиком
        let more = if p.exact(&more, SMALL) > room { f!("Как {}, ветер {} м/с", "Like {}, wind {} m/s", deg(n.feel), n.wind) } else { more };
        lines(p, (x, a.y + 31.0), room, &[(&place, TEXT.size(140).bold(), INK), (meaning(n.code).1, TEXT, DIM), (&more, SMALL, DIM)]);
        p.alpha = was;
        self.sky_where(p, a);
        // по часам, через один
        let card = r(a.x, a.y + 74.0, a.w, CARD);
        p.fill(card, 18.0, FILL);
        let hours: Vec<Hour> = n.hours.iter().skip(1).step_by(2).take(8).cloned().collect();
        let one = card.w / hours.len().max(1) as f32;
        let own = |p: &mut Paint, me: &Isle, n: usize, wait: f32| {
            let (k, by) = me.rise(went, wait + n as f32 * 0.03, 0.5);
            p.alpha = was * k;
            by
        };
        for (i, h) in hours.iter().enumerate() {
            let by = own(p, self, i, 0.05);
            let x = card.x + one * (i as f32 + 0.5);
            cell(p, (x, card.y + by), one, &format!("{:02}", h.h), h.code, h.day);
            p.text(&deg(h.v), TEXT.size(120).bold().mid(), r(x - one / 2.0, card.y + 43.0 + by, one, 16.0), INK);
        }
        let card = r(a.x, card.bottom() + 8.0, a.w, CARD);
        p.alpha = was;
        p.fill(card, 18.0, FILL);
        let days: Vec<Day> = n.days.iter().skip(1).take(5).cloned().collect();
        let one = card.w / days.len().max(1) as f32;
        for (i, d) in days.iter().enumerate() {
            let by = own(p, self, i, 0.14);
            let x = card.x + one * (i as f32 + 0.5);
            cell(p, (x, card.y + by), one, &WEEK[d.d], d.code, true);
            let (max, min, s) = (deg(d.max), deg(d.min), TEXT.size(120).bold());
            let (w, e) = (p.exact(&max, s), p.exact(&min, TEXT.size(120)));
            let left = x - (w + 6.0 + e) / 2.0;
            p.text(&max, s, r(left, card.y + 43.0 + by, w + 4.0, 16.0), INK);
            p.text(&min, TEXT.size(120), r(left + w + 6.0, card.y + 43.0 + by, e + 4.0, 16.0), DIM);
        }
        p.alpha = was * seen;
        // ссылка на службу рядом с её данными: таково её условие
        let y = card.bottom() + 5.0;
        let key = Isle::sky_key("source", 0);
        let link = t!("Прогноз: Open-Meteo.com", "Forecast: Open-Meteo.com");
        let b = r(a.x + 4.0, y, p.exact(link, SMALL) + 4.0, 17.0);
        self.ui.hit(b, key, Kind::Push);
        let c = mix(DIM, INK, self.ui.warm(key));
        say(p, link, SMALL, b, c);
        let ago = ((unix() - n.at) / 60e3).max(0.0) as u32;
        let ago = if ago < 2 { t!("только что", "just now").into() } else { f!("{ago} мин назад", "{ago} min ago") };
        let w = p.exact(&ago, SMALL);
        say(p, &ago, SMALL, r(a.right() - w - 5.0, y, w + 2.0, 17.0), DIM);
        p.alpha = was;
    }

    /// Почему само не вышло.
    fn sky_trouble(&self) -> Option<&'static str> {
        match self.sky.mood {
            _ if !self.sky_on() => None,
            Mood::Denied => Some(t!("Впишите место или разрешите узнать", "Type a place or let us find it")),
            Mood::Lost => Some(t!("Windows сама не знает, где вы. Впишите место", "Windows itself doesn’t know where you are. Type a place")),
            _ => None,
        }
    }

    fn sky_setup(&mut self, p: &mut Paint, a: R) {
        // поле
        let mut field = std::mem::take(&mut self.sky.field);
        let wait = self.find_box(p, r(a.x, a.y, a.w, 34.0), Isle::sky_key("find", 0), &mut field, self.sky.held, t!("Город или посёлок", "City or town"));
        self.sky.field = field;
        if let Some(wait) = wait {
            self.later(Due::Own(Part::Sky, BLINK), wait);
        }
        let mut y = a.y + 42.0;
        if !self.sky.field.text.is_empty() {
            let list = std::mem::take(&mut self.sky.towns);
            match &list {
                Some(l) if !l.is_empty() => {
                    for (n, t) in l.iter().enumerate() {
                        let (b, key) = (r(a.x, y + ROW * n as f32, a.w, ROW), Isle::sky_key("town", n));
                        self.ui.hit(b, key, Kind::Push);
                        let hot = self.ui.warm(key);
                        p.fill(b.grow(-1.0), 14.0, fade(FILL, if n == 0 { hot.max(0.6) } else { hot }));
                        p.icon(PIN, r(b.x + 11.0, b.mid().1 - 8.0, 16.0, 16.0), DIM, 1.8);
                        lines(p, (b.x + 36.0, b.mid().1), b.w - 48.0, &[(&t.name, TEXT.bold(), INK), (&t.sub, SMALL, DIM)]);
                    }
                }
                other => {
                    let t = if self.sky.net { t!("Нет ответа, проверьте интернет", "No answer, check the internet") } else if other.is_some() { t!("Ничего не нашлось", "Nothing found") } else if self.sky.field.string().trim().chars().count() < 2 { t!("Ещё буква, и начну искать", "One more letter and I’ll search") } else { t!("Ищу…", "Searching…") };
                    say(p, t, TEXT, r(a.x + 14.0, y, a.w - 28.0, ROW), DIM);
                }
            }
            self.sky.towns = list;
            return;
        }
        let half = (a.w - 8.0) / 2.0;
        let own = r(a.x, y, if self.sky_on() { half } else { a.w }, 32.0);
        self.pill(p, Isle::sky_key("auto", 0), own, t!("Определить место", "Find my location"), if self.sky_on() { PLAIN } else { Skin { bg: self.look.shelf, ..NEW } });
        if self.sky_on() {
            self.pill(p, Isle::sky_key("off", 0), r(a.x + half + 8.0, y, half, 32.0), t!("Не показывать погоду", "Hide the weather"), PLAIN);
        }
        y += 40.0;
        if let Some(t) = self.sky_trouble() {
            let mut wide = a.w;
            if self.sky.mood == Mood::Denied {
                let w = p.exact(t!("Разрешить", "Allow"), TEXT) + 26.0;
                self.pill(p, Isle::sky_key("allow", 0), r(a.right() - w, y + 2.0, w, 28.0), t!("Разрешить", "Allow"), PLAIN);
                wide -= w + 8.0;
            }
            say(p, t, TEXT, r(a.x + 2.0, y, wide, 32.0), WARN);
            y += 40.0;
        }
        for t in [t!("Наружу уйдёт только примерное место, до километра.", "Only a rough location is sent, to about a kilometer."), t!("Прогноз даёт Open-Meteo, название места BigDataCloud.", "Forecast by Open-Meteo, place name by BigDataCloud.")] {
            say(p, t, SMALL, r(a.x + 2.0, y, a.w, 16.0), DIM);
            y += 17.0;
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn sky_report(&self) -> Value {
        let s = &self.sky;
        json!({"look": format!("{:?}", self.sky_look()), "mood": format!("{:?}", s.mood), "held": s.held, "text": s.field.string(), "towns": s.towns.as_ref().map(|t| t.iter().map(|t| &t.name).collect::<Vec<_>>()),
            "now": self.sky_now().map(|n| json!({"v": deg(n.v), "place": n.place, "word": meaning(n.code).1})), "spin": self.sky_spin()})
    }
}

/// Подпись и рисунок одного часа или дня. `x`: середина, `y`: верх карточки.
fn cell(p: &mut Paint, (x, y): (f32, f32), wide: f32, name: &str, code: u32, day: bool) {
    p.text(name, SMALL.mid(), r(x - wide / 2.0, y + 5.0, wide, 15.0), DIM);
    glyph(p, code, day, (x, y + 31.0), 22.0, None);
}

/// Рисунок погоды стороной `side` с серединой в `at`. `t`: время для движения, None: стоит.
pub(super) fn glyph(p: &mut Paint, code: u32, day: bool, at: (f32, f32), side: f32, t: Option<f32>) {
    use Kindly::*;
    let (kind, k, s) = (meaning(code).0, side / 24.0, t.unwrap_or(0.0));
    p.push((0.0, 0.0), (k, k), (at.0 - side / 2.0, at.1 - side / 2.0));
    let round = |p: &mut Paint, x: f32, y: f32, far: f32, c: C| p.fill(r(x - far, y - far, far * 2.0, far * 2.0), far, c);
    let light = |p: &mut Paint| {
        if day {
            p.spin((12.0, 12.0), s * 9.0 % 360.0);
            p.icon(RAYS, r(0.0, 0.0, 24.0, 24.0), GOLD, 1.9);
            p.pop();
            p.fill(r(7.2, 7.2, 9.6, 9.6), 4.8, GOLD);
        } else {
            // месяц чуть покачивается
            p.spin((12.0, 12.0), (s * 0.7).sin() * 4.0);
            p.figure(CRESCENT, MOON);
            p.pop();
        }
    };
    let sway = (s * 0.8).sin() * 0.5;
    match kind {
        Clear => light(p),
        Few => {
            p.push((0.0, 0.0), (0.66, 0.66), (8.3, 0.4));
            light(p);
            p.pop();
            p.push((0.0, 0.0), (0.84, 0.84), (0.4 + sway, 4.6));
            p.figure(CLOUD, WHITE);
            p.pop();
        }
        Cloud => {
            p.push((0.0, 0.0), (0.62, 0.62), (9.0 - sway, 1.6));
            p.figure(CLOUD, 0x7c8698ff);
            p.pop();
            p.push((0.0, 0.0), (0.88, 0.88), (sway, 3.4));
            p.figure(CLOUD, WHITE);
            p.pop();
        }
        Fog => {
            p.push((0.0, 0.0), (0.88, 0.88), (1.4, -1.4));
            p.figure(CLOUD, GRAY);
            p.pop();
            for (n, y) in [18.0f32, 21.6].into_iter().enumerate() {
                let by = (s * 0.9 + n as f32 * 2.0).sin() * 1.1;
                p.fill(r(4.0 + by + n as f32 * 1.6, y - 0.9, 14.5, 1.8), 0.9, WHITE);
            }
        }
        Rain | Snow | Storm => {
            for n in 0..3 {
                let x = 7.6 + 4.4 * n as f32;
                // капля падает и тает; стоя все три на разной высоте
                let way = if t.is_some() { (s * if kind == Snow { 0.45 } else { 1.25 } + n as f32 * 0.37).fract() } else { [0.35, 0.6, 0.35][n] };
                let (y, seen) = (15.6 + 7.2 * way, (way * 5.0).min((1.0 - way) * 4.0).clamp(0.0, 1.0));
                match kind {
                    Snow => round(p, x + (s * 1.7 + n as f32 * 2.1).sin() * 0.7, y, 1.25, fade(0xf2f7ffff, seen)),
                    Storm if n == 1 => {}
                    _ => p.line((x + 0.5, y - 1.5), (x - 0.5, y + 1.5), fade(WATER, seen), 1.7),
                }
            }
            p.push((0.0, 0.0), (0.92, 0.92), (0.9 + sway * 0.6, -1.9));
            p.figure(CLOUD, if kind == Storm { 0x8c96a8ff } else { mix(GRAY, WHITE, 0.55) });
            p.pop();
            if kind == Storm {
                // изредка вспыхивает
                let flash = if t.is_some() && s % 3.1 < 0.12 { 0xffffffff } else { GOLD };
                p.push((0.0, 0.0), (0.86, 0.86), (1.6, 3.0));
                p.figure(BOLT, flash);
                p.pop();
            }
        }
    }
    p.pop();
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    fn fine(more: Value) -> Value {
        let mut v = json!({"t": "sky", "state": "ok", "v": -12, "feel": -17, "code": 73, "day": true, "wind": 4, "place": "Малаховка", "at": unix(),
            "hours": [{"h": 23, "v": -12, "code": 73, "day": false}, {"h": 0, "v": -13, "code": 3, "day": false}], "days": [{"d": 4, "max": -9, "min": -14, "code": 71}, {"d": 5, "max": 0, "min": -3, "code": 0}]});
        more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        v
    }

    #[test]
    fn dated_forecast_respects_city_day_and_cache_age() {
        let today = Moment { year: 2027, month: 1, day: 1, ..Default::default() }.number();
        let east = 9 * 3600;
        // UTC still previous day, while the selected city already has the next year's date.
        let at = (today as i64 * 86400 + 4 * 3600 - east) as f64 * 1000.0;
        let dated = |date| json!({"d": crate::bar::when::week(date), "date": date, "min": -12, "max": -4, "code": 73});
        let v = fine(json!({"at": at, "local_day": today, "utc_offset": east, "days": [dated(today), dated(today + 2), dated(today + 1)]}));
        let f = Now::read(&v).unwrap();
        assert_eq!(f.forecast_start(at + 120e3), Some(today + 1));
        assert_eq!(f.forecast_day(today + 2).unwrap().min, -12);
        assert!(f.forecast_day(today + 3).is_none());
        assert_eq!(f.forecast_start(at - 1.0), None);
        assert_eq!(f.forecast_start(at + STALE), None);
        let mut next = v.clone();
        let late = (today as i64 * 86400 + 23 * 3600 + 55 * 60 - east) as f64 * 1000.0;
        next["at"] = json!(late);
        let f = Now::read(&next).unwrap();
        assert_eq!(f.forecast_start(late + 10.0 * 60e3), None);
        // Old offset near midnight, without a new response, cannot give a reliable next date.
        assert_eq!(f.forecast_start(late + 30.0 * 60e3), None);
        next["at"] = json!(late - 60.0 * 60e3);
        assert!(Now::read(&next).unwrap().forecast_start(late - 15.0 * 60e3).is_none());
        for (k, bad) in [("local_day", json!(null)), ("local_day", json!(today - 1)), ("utc_offset", json!(60000)), ("utc_offset", json!(null)),
            ("days", json!([dated(today), dated(today + 2)])), ("days", json!([dated(today + 1), dated(today + 1)]))] {
            let mut bad_v = v.clone(); bad_v[k] = bad;
            assert_eq!(Now::read(&bad_v).unwrap().forecast_start(at), None, "{k}");
        }
        for (k, bad) in [("d", json!(12)), ("min", json!(8.5)), ("code", json!(-1)), ("date", json!(today + 2))] {
            let mut row = dated(today + 1); row[k] = bad;
            let mut bad_v = v.clone(); bad_v["days"] = json!([row]);
            assert!(Now::read(&bad_v).unwrap().forecast_start(at).is_none(), "{k}");
        }
        let legacy = Now::read(&fine(json!({}))).unwrap();
        assert!(!legacy.days.is_empty() && legacy.forecast_start(unix()).is_none());
    }

    #[test]
    fn words() {
        assert_eq!([-3, 0, 14].map(deg), ["−3°", "0°", "14°"]);
        assert_eq!([0, 2, 48, 61, 77, 86, 99, 12].map(|c| meaning(c).0), [Kindly::Clear, Kindly::Few, Kindly::Fog, Kindly::Rain, Kindly::Snow, Kindly::Snow, Kindly::Storm, Kindly::Cloud]);
    }

    #[test]
    fn shown() {
        // выключена: в «Обзоре» ни строки, ни лишней высоты, сообщения ничего не открывают
        let mut i = isle(json!({}));
        i.show(Tab::Home);
        let tall = i.tall.to;
        i.heard(&fine(json!({})));
        assert!(i.sky_now().is_none() && i.tall.to == tall && i.sky_look() == Look::Setup);
        let mut i = isle(json!({"sky": {"on": true, "auto": true}}));
        i.show(Tab::Home);
        assert_eq!(i.tall.to, tall + 38.0);
        // ждём прогноз: место под него уже занято, и островок не прыгает, когда он приходит
        i.show(Tab::Sky);
        assert_eq!((i.sky_look(), i.from, i.sky_spin()), (Look::Wait, Tab::Home, true));
        let (w, h) = (i.w.to, i.tall.to);
        i.now = 100.0;
        i.heard(&fine(json!({})));
        assert_eq!((i.sky_look(), i.sky_spin()), (Look::Full, true));
        assert_eq!((i.w.to, i.tall.to), (w, h), "размер тот же");
        let seen = |i: &Isle| if i.still { 0.0 } else { i.sky_seen() };
        assert!(seen(&i) == 0.0 && i.sky_step());
        // свежий поверх прежнего уже ничего не проявляет заново
        i.now = 101.0;
        i.heard(&fine(json!({"v": 3})));
        assert!(i.sky_seen() == 1.0 && !i.sky_step());
        assert!(i.tall.to <= 292.0, "{}", i.tall.to);
        // старый прогноз не показываем
        i.heard(&fine(json!({"at": unix() - 4.0 * 3600e3})));
        assert_eq!(i.sky_look(), Look::Wait);
        // испорченный не портит прежний
        i.heard(&fine(json!({})));
        i.heard(&json!({"t": "sky", "state": "ok", "v": "x"}));
        i.heard(&json!({"t": "sky"}));
        assert_eq!(i.sky_look(), Look::Full);
        i.heard(&json!({"t": "sky", "state": "net"}));
        assert_eq!(i.sky_look(), Look::Full, "нет сети, а прогноз ещё годится");
        i.heard(&json!({"t": "sky", "state": "wait"}));
        i.heard(&json!({"t": "sky", "state": "denied"}));
        assert_eq!((i.sky_look(), i.sky_trouble().is_some()), (Look::Setup, true));
    }

    #[test]
    fn choosing() {
        let mut i = isle(json!({}));
        i.show(Tab::Sky);
        let own = |i: &mut Isle, name, n| i.sky_click(Isle::sky_key(name, n));
        i.sky_take();
        "Мала".encode_utf16().for_each(|c| i.sky_letter(c));
        assert!(i.sky_held() && i.sky.towns.is_none() && i.due.iter().any(|d| d.0 == Due::Own(Part::Sky, ASK)));
        i.heard(&json!({"t": "sky", "state": "found", "text": "Мал", "list": []}));
        assert!(i.sky.towns.is_none(), "ответ на прежние буквы");
        i.heard(&json!({"t": "sky", "state": "found", "text": "Мала", "list": [{"name": "Малаховка", "sub": "Московская область", "lat": 55.65, "lon": 38.02}, {"name": 3}]}));
        assert_eq!(i.sky.towns.as_ref().map(Vec::len), Some(1));
        i.sky_press(VK_RETURN, false, false);
        assert_eq!(i.pref("sky"), &json!({"on": true, "auto": false, "name": "Малаховка", "lat": 55.65, "lon": 38.02}));
        assert_eq!((i.sky_look(), i.sky_held(), i.sky.field.text.len()), (Look::Wait, false, 0));
        i.heard(&fine(json!({})));
        own(&mut i, "where", 0);
        assert_eq!(i.sky_look(), Look::Setup);
        i.sky_take();
        // ушли на другую страницу: клавиатуру отдали, выбор закрылся
        i.show(Tab::Home);
        assert!(!i.sky_held() && !i.sky.pick);
        i.show(Tab::Sky);
        assert_eq!(i.sky_look(), Look::Full);
        own(&mut i, "off", 0);
        assert!(!i.sky_on() && i.sky_look() == Look::Setup && i.pref("sky")["lat"].is_null(), "место забыли");
    }
}
