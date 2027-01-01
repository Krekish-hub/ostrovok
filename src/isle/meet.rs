//! Знакомство: пять коротких шагов. Для новичков и одного обновления на 2.19.15 очередь ставит `prefs.rs`.
//! После явного завершения или пропуска снимаем очередь; посмотреть снова можно в настройках.
use super::ui::{fade, say, Key, Kind, Part, Skin, NEW};
use super::*;
use crate::lang::L;
use crate::paint::{mix, r, Paint, R, S, TEXT};

pub(super) const STEPS: usize = 5;
/// Высота всех шагов одна: кнопки под курсором не ездят.
const TALL: f32 = 316.0;
const FOOT: f32 = 46.0;
/// Раскрыться самому и свернуться, если на островок так и не посмотрели.
const COME: u8 = 0;
const AWAY: u8 = 1;
const PATIENCE: f64 = 60.0;
/// Сколько запусков подряд знакомиться самому. Потом только когда на островок нажмут.
const TRIES: u64 = 2;
/// Пока идут движения внутри шага.
const SHOW: f64 = 2.6;

const SMALL: S = TEXT.size(110);
const BIG: S = TEXT.size(200).bold();

/// Что предлагаем сразу. Остальное лежит в «Модулях».
const PARTS: [&str; 12] = ["dock", "wall", "pet", "notes", "shelf", "sky", "jot", "focus", "clip", "shot", "wid", "hours"];
/// Строки «Вида», которые здесь же и меняют.
const KNOBS: [&str; 3] = ["bg", "acc", "size"];

const NOTE: &str = "M9 17.500V6l10-2v11.500O6.500 17.500 2.500O16.500 15.500 2.500";
const LENS: &str = "M11 17.500a6.500 6.500 0 1 0 0-13 6.500 6.500 0 0 0 0 13zM15.700 15.700l4 4";
const CLOCK: &str = "O12 12 8M12 7.500V12l3 2";
const TRAY: &str = "M4 14v4a2.500 2.500 0 0 0 2.500 2.500h11A2.500 2.500 0 0 0 20 18v-4M12 3.500v10M8 9.500l4 4 4-4";
const HAND: &str = "M6 3.500 11.500 18.500l2.300-6.200L20 10z";
const PRESS: &str = "M8 8 11.800 19l1.900-4.900L18.500 12.200zM7.500 3.500v1.500M3.500 7.500H5M4.700 4.700l1 1";
const WHEEL: &str = "Q7 3.500 10 17 5M12 7v3";
const RIGHT: &str = "Q7 3.500 10 17 5M12 3.500V10M7 10h10M14.500 6.500v.8";
const TICK: &str = "M6.500 12.600l3.700 3.700 7.300-8.100";
const BACK: &str = "M14.500 6l-6 6 6 6";
const DOCK: &str = "Q3 8.5 18 8 4M7.500 12.500h.01M12 12.500h.01M16.500 12.500h.01";
const WIDGETS: &str = "Q3 3 8 8 2Q13 3 8 8 2Q3 13 8 8 2Q13 13 8 8 2";
const REMIND: &str = "Q5 3 14 18 3M8 8h8M8 12h8M8 16h4";
const PET: &str = "O7 11 1.600O10.500 7.500 1.600O14.500 7.500 1.600O17.500 11 1.600M12 12c2.500 0 4.500 2.500 4 4.500-.500 2-2.500 1.500-4 1.500-1.500 0-3.500.500-4-1.500-.500-2 1.500-4.500 4-4.500z";

struct Card {
    icon: &'static str,
    tone: C,
    name: L,
    hint: L,
}

/// Что умеет и как с ним обходиться.
const CAN: [Card; 4] = [
    Card { icon: NOTE, tone: 0xff8fc7ff, name: L("Музыка", "Music"), hint: L("Обложка и перемотка", "Cover and seeking") },
    Card { icon: LENS, tone: 0x6ea8ffff, name: L("Поиск", "Search"), hint: L("Программы и файлы", "Apps and files") },
    Card { icon: CLOCK, tone: 0xffab30ff, name: L("Таймер", "Timer"), hint: L("Отсчёт всегда на виду", "Always in plain sight") },
    Card { icon: TRAY, tone: 0x4fd8c4ff, name: L("Полка", "Shelf"), hint: L("Подержит файлы", "Holds your files") },
];
const DESKTOP: [Card; 4] = [
    Card { icon: DOCK, tone: 0x6ea8ffff, name: L("Док", "Dock"), hint: L("Своя панель задач", "Your own taskbar") },
    Card { icon: WIDGETS, tone: 0x4fd8c4ff, name: L("Виджеты", "Widgets"), hint: L("Часы, прогноз, сеть", "Clocks, forecast, net") },
    Card { icon: REMIND, tone: 0xffab30ff, name: L("Заметки", "Notes"), hint: L("Ближайшее дело", "Next reminder") },
    Card { icon: PET, tone: 0xff8fc7ff, name: L("Питомцы", "Pets"), hint: L("Капибара и друзья", "Capybara and friends") },
];
const HOW: [Card; 4] = [
    Card { icon: HAND, tone: 0x6ea8ffff, name: L("Наведите", "Hover"), hint: L("Время и показания", "The time and readings") },
    Card { icon: PRESS, tone: 0x3ddc74ff, name: L("Нажмите", "Click"), hint: L("Раскроется целиком", "It opens in full") },
    Card { icon: WHEEL, tone: 0xb69cffff, name: L("Покрутите колесо", "Scroll"), hint: L("Громче или тише", "Louder or quieter") },
    Card { icon: RIGHT, tone: 0xff8fc7ff, name: L("Правая кнопка", "Right-click"), hint: L("Все настройки", "All the settings") },
];

pub struct Meet {
    step: usize,
    /// Повторное знакомство уже показывали в этом запуске: без подтверждения ждём следующего запуска.
    refreshed: bool,
    /// Едет от шага к шагу.
    pos: Tw,
    since: f64,
    /// До каких пор ждём, даже если курсор ушёл.
    until: f64,
}

impl Default for Meet {
    fn default() -> Meet {
        Meet { step: 0, refreshed: false, pos: Tw::at(0.0), since: -9.0, until: 0.0 }
    }
}

impl Isle {
    fn meet_key(name: &'static str, n: usize) -> Key {
        Key(Part::Meet, name, n)
    }

    /// Ещё не познакомились, и в этом запуске повторное знакомство пока не показывали.
    pub(super) fn meet_waits(&self) -> bool {
        self.pref("meet").is_object() && !(self.meet_refresh_pending() && self.meet.refreshed)
    }

    fn meet_refresh_pending(&self) -> bool {
        self.pref("meet")["epoch"].as_str() == Some(crate::prefs::MEET_REFRESH)
    }

    /// При запуске: новому человеку островок представится сам.
    pub(super) fn meet_plan(&mut self) {
        if self.meet_waits() && (self.meet_refresh_pending() || self.pref("meet")["shown"].as_u64().unwrap_or(0) < TRIES) {
            self.later(Due::Own(Part::Meet, COME), 1.8);
        }
    }

    pub(super) fn meet_due(&mut self, n: u8) {
        if n == AWAY {
            if self.open && self.tab == Tab::Meet && !self.hover {
                self.shut();
            }
        } else if !self.meet_waits() {
        } else if self.spot.covered || self.hover || self.engaged() {
            // экран занят: подождём, пока освободится
            self.later(Due::Own(Part::Meet, COME), 6.0);
        } else {
            if !self.meet_refresh_pending() {
                let shown = self.pref("meet")["shown"].as_u64().unwrap_or(0) + 1;
                self.meet_keep(json!({"step": self.pref("meet")["step"], "shown": shown}));
            }
            self.show(Tab::Meet);
            self.hop(12.0, 1.6);
        }
    }

    fn meet_keep(&mut self, v: Value) {
        if self.pref("meet").is_object() {
            self.store("meet", v);
        }
    }

    /// Страницу открыли: с того места, где остановились.
    pub(super) fn meet_open(&mut self) {
        let n = self.pref("meet")["step"].as_u64().unwrap_or(0) as usize;
        self.meet.step = n.min(STEPS - 1);
        (self.meet.pos, self.meet.since) = (Tw::at(self.meet.step as f32), self.now);
        if self.meet_refresh_pending() {
            // Не раскрываемся повторно в этом запуске. Само раскрытие не значит, что человек увидел знакомство.
            self.meet.refreshed = true;
            self.never(Due::Own(Part::Meet, COME));
        }
        self.meet_wait();
    }

    fn meet_wait(&mut self) {
        self.meet.until = self.now + PATIENCE;
        self.never(Due::Own(Part::Meet, AWAY));
        self.later(Due::Own(Part::Meet, AWAY), PATIENCE);
    }

    /// Знакомятся прямо сейчас: сообщения подождут.
    pub(super) fn meet_held(&self) -> bool {
        self.open && self.tab == Tab::Meet
    }

    /// Курсор ушёл, а островок остаётся: он раскрылся сам, и человек мог ещё не подойти.
    pub(super) fn meet_stays(&self) -> bool {
        self.meet_held() && self.now < self.meet.until - 0.1
    }

    pub(super) fn meet_click(&mut self, k: Key) {
        self.meet_wait();
        match k.1 {
            "next" if self.meet.step + 1 < STEPS => self.meet_go(self.meet.step + 1),
            "back" => self.meet_go(self.meet.step.saturating_sub(1)),
            "part" => self.meet_part(PARTS[k.2.min(PARTS.len() - 1)]),
            // прошли до конца: дальше обычный островок
            "next" => {
                self.store("meet", Value::Null);
                self.show(Tab::Home);
                self.hop(13.0, 1.4);
            }
            "skip" => self.meet_skip(),
            _ => {}
        }
    }

    /// Явный отказ от знакомства, а не тайм-аут, когда человек мог не видеть окно.
    pub(super) fn meet_skip(&mut self) {
        self.store("meet", Value::Null);
        self.tab = Tab::Home;
        self.shut();
    }

    /// Правая кнопка уводит в настройки: не навязываем уже явно закрытое знакомство обновления.
    pub(super) fn meet_leave(&mut self) {
        if self.meet_held() && self.meet_refresh_pending() {
            self.store("meet", Value::Null);
        }
    }

    fn meet_go(&mut self, n: usize) {
        (self.meet.step, self.meet.since) = (n, self.now);
        self.meet.pos.go(self.now, n as f32, if self.still { 0.0 } else { 0.5 }, 0.0, OUT);
        let mut next = self.pref("meet").clone();
        if next.is_object() {
            next["step"] = json!(n);
            self.meet_keep(next);
        }
        self.go();
        self.hop(10.0, 0.9);
    }

    /// Нажали на модуль. Выбирать обои и город здесь некогда: берём волны, а место подскажет Windows.
    fn meet_part(&mut self, id: &'static str) {
        if !self.has(id) {
            if id == "wall" && !self.pref("wall")["last"].is_string() {
                let mut wall = self.whole("wall");
                wall["last"] = json!("waves");
                self.keep.insert("wall".into(), wall);
            }
            if id == "sky" && self.pref("sky")["auto"].is_null() {
                return self.sky_set(json!({"on": true, "auto": true}), true);
            }
        }
        self.mod_turn(id);
    }

    pub(super) fn meet_tall(&self) -> f32 {
        TALL - 50.0
    }

    pub(super) fn meet_step(&mut self, _: f32) -> bool {
        self.meet_held() && !self.still && (self.meet.pos.busy(self.now) || self.now - self.meet.since < SHOW)
    }

    /// Питомец здоровается с середины, а на остальных шагах сидит у заголовка, то слева, то справа.
    pub(super) fn meet_nest(&self) -> (f32, f32, f32) {
        match self.meet.step {
            2 => (-166.0, 32.0, 36.0),
            3 => (166.0, 32.0, 36.0),
            _ => (0.0, 48.0, 66.0),
        }
    }

    pub(super) fn meet_page(&mut self, p: &mut Paint, a: R) {
        let (was, deaf, pos) = (p.alpha, self.ui.deaf, self.meet.pos.x(self.now));
        let a = r(a.x, TOP, a.w, TALL);
        for n in 0..STEPS {
            let off = n as f32 - pos;
            if off.abs() >= 0.98 {
                continue;
            }
            // уходящий шаг не нажимается и гаснет раньше, чем проявится следующий
            self.ui.deaf = deaf || n != self.meet.step;
            p.alpha = was * (1.0 - off.abs() * 1.7).clamp(0.0, 1.0);
            p.push((0.0, 0.0), (1.0, 1.0), (off * 46.0, 0.0));
            let went = if n == self.meet.step && !self.still { (self.now - self.meet.since) as f32 } else { 9.0 };
            match n {
                0 => {
                    self.meet_title(p, a, t!("Ваш Островок", "Your Ostrovok"), t!("Быстрые действия у верхнего края экрана", "Quick actions at the top of your screen"));
                    self.meet_cards(p, a, &CAN, went);
                }
                1 => {
                    self.meet_title(p, a, t!("Больше возможностей", "More possibilities"), t!("Мировое время и прогноз на рабочем столе", "World time and forecast on the desktop"));
                    self.meet_cards(p, a, &DESKTOP, went);
                }
                2 => self.meet_parts(p, a, went),
                3 => self.meet_look(p, a, went),
                _ => {
                    self.meet_title(p, a, t!("Готово!", "All set!"), t!("История улучшений — в «Обновлениях и отчётах»", "Release history in Updates and reports"));
                    self.meet_cards(p, a, &HOW, went);
                }
            }
            p.pop();
        }
        (p.alpha, self.ui.deaf) = (was, deaf);
        self.meet_foot(p, a, pos);
    }

    /// Заголовок посередине, под питомцем.
    fn meet_title(&mut self, p: &mut Paint, a: R, name: &str, sub: &str) {
        say(p, name, BIG.mid(), r(a.x, a.y + 86.0, a.w, 26.0), INK);
        say(p, sub, TEXT.mid(), r(a.x, a.y + 113.0, a.w, 18.0), DIM);
    }

    /// Заголовок сбоку: рядом сидит питомец.
    fn meet_head(&mut self, p: &mut Paint, a: R, pet: f32, name: &str, sub: &str) {
        let x = a.x + pet * self.pet_on as u8 as f32;
        say(p, name, BIG, r(x, a.y + 12.0, a.w, 26.0), INK);
        say(p, sub, TEXT, r(x, a.y + 38.0, a.w - 44.0, 17.0), DIM);
    }

    fn meet_cards(&mut self, p: &mut Paint, a: R, all: &[Card; 4], went: f32) {
        let (was, w) = (p.alpha, (a.w - 8.0) / 2.0);
        for (n, c) in all.iter().enumerate() {
            let b = r(a.x + (w + 8.0) * (n % 2) as f32, a.y + 143.0 + 59.0 * (n / 2) as f32, w, 52.0);
            let (rise, by) = self.rise(went, 0.12 + 0.07 * n as f32, 0.5);
            p.alpha = was * rise;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            p.fill(b, 14.0, fade(FILL, 0.6));
            let i = r(b.x + 9.0, b.mid().1 - 17.0, 34.0, 34.0);
            p.fill(i, 11.0, fade(c.tone, 0.2));
            self.meet_icon(p, r(i.x + 7.0, i.y + 7.0, 20.0, 20.0), c, went - 0.5 - 0.16 * n as f32);
            super::pops::lines(p, (b.x + 52.0, b.mid().1), b.w - 58.0, &[(c.name.t(), TEXT.bold(), INK), (c.hint.t(), SMALL, DIM)]);
            p.pop();
        }
        p.alpha = was;
    }

    /// Значок один раз показывает, что он значит: нота качается, стрелка падает на полку, курсор приезжает.
    fn meet_icon(&self, p: &mut Paint, a: R, c: &Card, went: f32) {
        let k = if self.still { 1.0 } else { (went / 1.1).clamp(0.0, 1.0) };
        let swing = (k * std::f32::consts::TAU * 1.5).sin() * (1.0 - k);
        let ease = bend(OUT, k);
        match c.icon {
            CLOCK => {
                p.icon(CLOCK, a, fade(c.tone, 0.35), 1.9);
                p.arc(a.mid(), a.w / 24.0 * 8.0, 0.72 * ease, c.tone, 1.9);
            }
            LENS => p.icon(c.icon, r(a.x - 5.0 * swing, a.y + 4.0 * swing, a.w, a.h), c.tone, 1.9),
            TRAY => p.trace(c.icon, a, c.tone, 1.9, ease),
            HAND => p.icon(c.icon, r(a.x + 9.0 * (1.0 - ease), a.y + 9.0 * (1.0 - ease), a.w, a.h), c.tone, 1.9),
            WHEEL => {
                p.icon("Q7 3.500 10 17 5", a, c.tone, 1.9);
                p.icon("M12 7v3", r(a.x, a.y + 4.0 * swing, a.w, a.h), c.tone, 1.9);
            }
            _ => {
                let sink = 1.0 - 0.22 * swing.abs();
                p.push(a.mid(), (sink, sink), (0.0, 0.0));
                p.icon(c.icon, r(a.x, a.y - 3.0 * swing, a.w, a.h), c.tone, 1.9);
                p.pop();
            }
        }
    }

    fn meet_parts(&mut self, p: &mut Paint, a: R, went: f32) {
        let over = self.ui.over.filter(|k| k.0 == Part::Meet && k.1 == "part").and_then(|k| PARTS.get(k.2));
        let sub = match over {
            Some(&"sky") => t!("Место подскажет Windows, прогноз даст Open-Meteo", "Windows finds the place, Open-Meteo the forecast"),
            Some(id) => mods::card(id).1.t(),
            None => t!("Нажмите на то, что пригодится", "Pick what you will use"),
        };
        self.meet_head(p, a, 46.0, t!("Что добавить?", "What to add?"), sub);
        let (was, gap) = (p.alpha, 6.0);
        let w = (a.w - gap * 3.0) / 4.0;
        for (n, id) in PARTS.into_iter().enumerate() {
            let b = r(a.x + (w + gap) * (n % 4) as f32, a.y + 66.0 + 65.0 * (n / 4) as f32, w, 59.0);
            let (rise, by) = self.rise(went, 0.06 + 0.03 * n as f32, 0.45);
            p.alpha = was * rise;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            self.meet_part_card(p, b, n, id);
            p.pop();
        }
        p.alpha = was;
    }

    fn meet_part_card(&mut self, p: &mut Paint, b: R, n: usize, id: &str) {
        let (key, on, (name, _, icon)) = (Isle::meet_key("part", n), self.has(id), mods::card(id));
        self.ui.hit(b, key, Kind::Push);
        let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.95));
        let k = self.ui.tw(key, 1, on as u8 as f32, 0.3, EASE);
        let grown = self.ui.tw(key, 2, if on { 1.0 } else { 0.9 }, 0.5, OUT);
        p.push(b.mid(), (sink, sink), (0.0, 0.0));
        p.fill(b, 14.0, mix(fade(FILL, 0.55 + 0.45 * hot), fade(self.look.main, 0.2 + 0.08 * hot), k));
        p.border(b, 14.0, 1.25, fade(self.look.main, 0.75 * k));
        let i = r(b.mid().0 - 10.0, b.y + 10.0, 20.0, 20.0);
        p.push(i.mid(), (grown, grown), (0.0, 0.0));
        p.icon(icon, i, mix(mix(DIM, INK, 0.4 * hot), self.look.main, k), 1.9);
        p.pop();
        // длинное название чуть мельче: до самых краёв плитки ему нельзя
        let how = if p.exact(name.t(), SMALL) > b.w - 10.0 { SMALL.size(100) } else { SMALL };
        say(p, name.t(), how.mid(), r(b.x, b.bottom() - 23.0, b.w, 15.0), mix(mix(DIM, INK, hot), INK, k));
        if k > 0.01 {
            // галочка рисуется, как рукой
            p.trace(TICK, r(b.right() - 19.0, b.y + 5.0, 14.0, 14.0), fade(self.look.main, k), 2.6, k);
        }
        p.pop();
    }

    fn meet_look(&mut self, p: &mut Paint, a: R, went: f32) {
        self.meet_head(p, a, 0.0, t!("Как выглядеть?", "How should it look?"), t!("«Ширина в покое» — в настройках «Вид»", "Idle width is in Appearance settings"));
        let was = p.alpha;
        let mut y = a.y + 66.0;
        for (n, h) in [(0, 82.0), (1, 36.0), (2, 36.0), (3, 36.0)] {
            let (rise, by) = self.rise(went, 0.08 + 0.06 * n as f32, 0.45);
            p.alpha = was * rise;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            let b = r(a.x, y, a.w, h);
            if n == 0 { self.rest_cards(p, b) } else { self.knob_named(p, b, KNOBS[n - 1]) }
            p.pop();
            y += h;
        }
        p.alpha = was;
    }

    /// Внизу всегда одно и то же: пропустить, где мы, назад и дальше.
    fn meet_foot(&mut self, p: &mut Paint, a: R, pos: f32) {
        let (was, y, last) = (p.alpha, a.bottom() - FOOT + 3.0, self.meet.step + 1 == STEPS);
        let skip = self.ui.tw(Isle::meet_key("skip", 0), 9, !last as u8 as f32, 0.25, EASE);
        if skip > 0.01 {
            p.alpha = was * skip;
            let (key, t) = (Isle::meet_key("skip", 0), t!("Пропустить", "Skip"));
            let b = r(a.x - 9.0, y, p.exact(t, TEXT) + 26.0, 30.0);
            if !last {
                self.ui.hit(b, key, Kind::Push);
            }
            let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.94));
            p.push(b.mid(), (k, k), (0.0, 0.0));
            p.fill(b, 15.0, fade(FILL, hot));
            say(p, t, TEXT.mid(), b, mix(DIM, INK, hot));
            p.pop();
        }
        p.alpha = was;
        // точки: светлая капля перетекает от шага к шагу
        let left = a.mid().0 - (STEPS as f32 * 12.0 + 8.0) / 2.0;
        for n in 0..STEPS {
            let k = (1.0 - (n as f32 - pos).abs()).clamp(0.0, 1.0);
            let x = left + 12.0 * n as f32 + 8.0 * (n as f32 - pos).clamp(0.0, 1.0);
            p.fill(r(x + 3.0, y + 12.0, 6.0 + 8.0 * k, 6.0), 3.0, mix(0xffffff38, INK, k));
        }
        let main = Skin { bg: self.look.main, hot: mix(self.look.main, 0xffffffff, 0.22), ink: 0x08110cff, ..NEW };
        let go = if last { t!("Начать", "Start") } else { t!("Дальше", "Next") };
        let w = p.exact(go, main.s) + 34.0;
        self.pill(p, Isle::meet_key("next", 0), r(a.right() - w, y, w, 30.0), go, main);
        let back = self.ui.tw(Isle::meet_key("back", 0), 9, (self.meet.step > 0) as u8 as f32, 0.25, EASE);
        if back > 0.01 {
            p.alpha = was * back;
            let b = r(a.right() - w - 38.0 + 8.0 * (1.0 - back), y, 30.0, 30.0);
            if self.meet.step > 0 {
                self.round(p, Isle::meet_key("back", 0), b, BACK, 16.0, 2.0, INK);
            }
            p.alpha = was;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isle(keep: Value) -> Isle {
        let spot = Spot { x: 0, y: 0, scale: 1.0, covered: false };
        let mut i = Isle::new(HWND::default(), spot, keep.as_object().unwrap(), Box::new(|_| {}), false);
        i.now = 10.0;
        i
    }

    fn tap(i: &mut Isle, name: &'static str, n: usize) {
        i.clicked(Isle::meet_key(name, n));
    }

    #[test]
    fn only_newcomers() {
        let mut i = isle(json!({"version": "2.12.0"}));
        i.meet_plan();
        i.meet_due(COME);
        assert!(!i.meet_waits() && !i.open && i.due.iter().all(|d| d.0 != Due::Own(Part::Meet, COME)));
        let mut i = isle(json!({"meet": {"step": 0}}));
        i.meet_plan();
        assert!(i.due.iter().any(|d| d.0 == Due::Own(Part::Meet, COME)));
        i.meet_due(COME);
        assert!(i.open && i.tab == Tab::Meet && i.pref("meet")["shown"] == 1);
        // дважды не заметили: больше сам не раскрывается, но по нажатию познакомится
        let mut i = isle(json!({"meet": {"step": 2, "shown": 2}}));
        i.meet_plan();
        assert!(i.meet_waits() && i.due.iter().all(|d| d.0 != Due::Own(Part::Meet, COME)));
        i.show(Tab::Meet);
        assert_eq!(i.meet.step, 2, "с того места, где остановились");
    }

    #[test]
    fn refresh_waits_for_acknowledgement() {
        // Старая очередь знакомства не нужна: показ обновления имеет собственную отметку.
        let profile = json!({"meet": {"step": 0, "epoch": crate::prefs::MEET_REFRESH},
                             "meet.epoch": crate::prefs::MEET_REFRESH,
                             "pet": false, "bar": "win", "rest.width": 1});
        for how in ["skip", "finish", "right-click", "escape", "shut", "timeout", "manual", "progress"] {
            let mut i = isle(profile.clone());
            i.meet_plan();
            assert!(i.due.iter().any(|d| d.0 == Due::Own(Part::Meet, COME)));
            // За игрой ничего не показываем, очередь ещё ждёт.
            i.spot.covered = true;
            i.meet_due(COME);
            assert!(!i.open && i.meet_refresh_pending());
            i.spot.covered = false;
            i.hover = true;
            i.meet_due(COME);
            assert!(!i.open && i.meet_refresh_pending());
            i.hover = false;
            let before = i.keep.clone();
            if how == "manual" { i.show(Tab::Meet) } else { i.meet_due(COME) }
            assert!(i.open && i.tab == Tab::Meet && i.meet.step == 0);
            assert!(!i.meet_waits() && i.meet_refresh_pending());
            assert!(i.due.iter().all(|d| d.0 != Due::Own(Part::Meet, COME)));
            for (k, v) in &before {
                if k != "meet" { assert_eq!(i.keep.get(k), Some(v)); }
            }
            match how {
                "skip" => tap(&mut i, "skip", 0),
                "finish" => for _ in 0..STEPS { tap(&mut i, "next", 0); },
                "right-click" => { i.meet_leave(); i.show(Tab::Settings); }
                "escape" => i.meet_skip(),
                "timeout" => { i.now += PATIENCE; i.meet_due(AWAY); }
                "progress" => { tap(&mut i, "next", 0); i.shut(); }
                _ => i.shut(),
            }
            let acknowledged = matches!(how, "skip" | "finish" | "right-click" | "escape");
            assert_eq!(i.meet_refresh_pending(), !acknowledged);
            let open = i.open;
            // Даже по истечении времени новое окно не откроется в том же запуске.
            i.meet_due(COME);
            assert_eq!(i.open, open);
            assert!(i.due.iter().all(|d| d.0 != Due::Own(Part::Meet, COME)));
            let mut restart = isle(Value::Object(i.keep.clone()));
            restart.meet_plan();
            assert_eq!(restart.due.iter().any(|d| d.0 == Due::Own(Part::Meet, COME)), !acknowledged);
            restart.meet_due(COME);
            assert_eq!(restart.open, !acknowledged);
            if !acknowledged {
                assert_eq!(restart.meet.step, if how == "progress" { 1 } else { 0 });
                restart.meet_skip();
            }
            // Кнопка в настройках по-прежнему открывает все шаги с начала.
            restart.show(Tab::Meet);
            assert!(restart.open && restart.tab == Tab::Meet && restart.meet.step == 0);
            assert!(!restart.meet_waits());
        }
    }

    #[test]
    fn walking() {
        let mut i = isle(json!({"meet": {"step": 0}}));
        i.meet_due(COME);
        for n in 1..STEPS {
            tap(&mut i, "next", 0);
            assert_eq!((i.meet.step, i.pref("meet")["step"].as_u64()), (n, Some(n as u64)));
        }
        tap(&mut i, "back", 0);
        assert_eq!(i.meet.step, STEPS - 2);
        tap(&mut i, "next", 0);
        tap(&mut i, "next", 0);
        assert!(!i.meet_waits() && i.tab == Tab::Home && i.open);
        // пропустить можно с любого шага
        let mut i = isle(json!({"meet": {"step": 1}}));
        i.meet_due(COME);
        tap(&mut i, "skip", 0);
        assert!(!i.meet_waits() && !i.open && i.tab == Tab::Home);
        // из настроек: показать снова, и ничего не запоминается
        i.show(Tab::Meet);
        tap(&mut i, "next", 0);
        assert!(!i.meet_waits() && i.meet.step == 1);
    }

    /// Раскрылся сам, и курсора на нём нет: ждём минуту, а с сообщениями не лезем.
    #[test]
    fn patient() {
        let mut i = isle(json!({"meet": {"step": 0}}));
        i.meet_due(COME);
        assert!(i.meet_stays());
        i.popup(Scene::Note, 5.0);
        assert!(i.pop.is_none());
        i.now += PATIENCE;
        assert!(!i.meet_stays());
        i.meet_due(AWAY);
        assert!(!i.open && i.meet_waits(), "познакомимся позже");
        // во весь экран что-то идёт: ждём
        i.spot.covered = true;
        i.meet_due(COME);
        assert!(!i.open);
    }

    #[test]
    fn choosing() {
        let mut i = isle(json!({"meet": {"step": 2}}));
        i.meet_due(COME);
        for (n, id) in PARTS.into_iter().enumerate() {
            let was = i.has(id);
            tap(&mut i, "part", n);
            assert!(i.has(id) != was && i.tab == Tab::Meet && i.meet.step == 2, "{id}");
            tap(&mut i, "part", n);
            assert!(i.has(id) == was && i.tab == Tab::Meet, "{id}");
        }
        for id in KNOBS {
            assert!(knobs::has(id), "{id}");
        }
    }
}
