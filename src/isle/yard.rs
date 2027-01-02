//! Страница питомца: лужайка, угощение, мяч, наряды. Здесь же его носят мышью.
use super::ui::{fade, say, Key, Kind, Part, PLAIN};
use super::*;
use crate::paint::{r, Align, R, S, TEXT};
use crate::lang::L;

pub(super) const KINDS: [&str; 11] = ["cloud", "cat", "fox", "goat", "billy", "penguin", "slime", "ghost", "robot", "owl", "capybara"];
pub(super) const WEARS: [&str; 6] = ["none", "hat", "bow", "crown", "cap", "glasses"];

/// Подпись плитки на странице питомца.
pub(super) fn about(name: &str, n: usize) -> Option<&'static str> {
    Some(match name {
        "kind" => pet::who(KINDS.get(n)?).0,
        "wear" => [t!("Без наряда", "No outfit"), t!("Колпак", "Santa hat"), t!("Бантик", "Bow"), t!("Корона", "Crown"), t!("Цилиндр", "Top hat"), t!("Очки", "Glasses")].get(n)?,
        "trick" => t!("Покажет, что умеет", "Shows a trick"),
        "capybara-trick" => t!("Капибара подбрасывает апельсин и ловит его, чередуя трюк с мурчанием", "Capybara alternates tossing and catching an orange with purring"),
        "penguin-trick" => t!("Пингвин скользит на животике и машет крыльями по очереди", "Penguin alternates a belly slide with flapping its wings"),
        "owl-trick" => t!("Сова чередует прыжки через скакалку и поворот", "Owl alternates jumping rope and turning"),
        "desk" => t!("Гуляет по столу под окнами программ", "Walks on the desktop, under app windows"),
        "roam" => return ROAM.get(n).map(|t| t.2.t()),
        "walk" => t!("Выходит погулять на док", "Goes for walks on the dock"),
        _ => return None,
    })
}

/// Что можно попросить у питомца на рабочем столе: просьба, кнопка, подсказка.
const ROAM: [(&str, L, L); 4] = [
    ("dance", L("Танец", "Dance"), L("Под музыку танцует и сам", "Dances to music by itself too")),
    ("gun", L("Автомат", "Toy gun"), L("Стреляет вверх пробками и конфетти. То же самое: двойной щелчок по питомцу", "Shoots corks and confetti into the air. Or double-click the pet")),
    ("balloon", L("Шарик", "Balloon"), L("Взлетит. Щёлкните, и шарик лопнет", "Takes off. Click and the balloon pops")),
    ("ride", L("Волны", "Waves"), L("Катается по волнам живых обоев", "Surfs the waves of the live wallpaper")),
];

/// Как у остальных слабых плиток: фон до того, как навели.
const FAINT: C = 0xffffff14;
/// Лужайка: высота, скругление, где стоит питомец.
const TALL: f32 = 98.0;
const HOME: f32 = 58.0;

/// Дела на потом.
const CHEW: u8 = 0;
const CHASE: u8 = 1;
const AGAIN: u8 = 2;
const CATCH: u8 = 3;
const DONE: u8 = 4;
const LANDED: u8 = 5;

/// Сколько летит угощение, скачет мяч, когда питомец его ловит и сколько несёт домой.
const FALL: f32 = 0.64;
const BOUNCE: f32 = 1.15;
const CAUGHT: f32 = 1.42;
const BACK: f32 = 0.64;

#[derive(Default)]
pub struct Yard {
    toy: Option<Toy>,
    /// На сколько питомец отбежал за мячом.
    dx: f32,
    held: Option<Held>,
    /// Сколько секунд этого кадра ушло на маленькие рисунки, см. `tile`.
    spent: f32,
}

/// Угощение или мяч: когда бросили и, если это мяч, где он остановится.
#[derive(Clone, Copy)]
struct Toy {
    at: f64,
    to: Option<f32>,
}

/// Где игрушка: середина от угла лужайки, поворот, размер, видимость.
type Seen = (f32, f32, f32, f32, f32);

/// Ракетка с мячиком. Знак 🎾 из шрифта Direct2D рисует с ошибкой: сетка и блик вылезают за края.
fn racket(p: &mut Paint, a: R) {
    for (shape, c, bold) in [
        ("M10.7 4.4H15.5M9.5 6H16.7M9.1 7.6H16.9M9.3 9.2H16.5M10.4 10.8H15.1M11.7 3.7L14.3 11.5M13.4 3.5L15.8 10.6M15.5 4.4L16.9 8.7M10.2 4.6L12.6 11.7M9.1 6.5L10.5 10.8", 0xe6dceef0, 0.5),
        ("M8.5 10.6L8.8 14.8M12.2 13L9.2 14.8", 0xe0348cff, 1.0),
        ("M10.75 11.7A4.65 4 -61 1 1 15.25 3.6A4.65 4 -61 1 1 10.75 11.7Z", 0xf9507eff, 1.1),
        ("M8.7 14.9L7.7 16.8", 0xee3f98ff, 1.8),
        ("M7.3 17.5L5.8 20.4", 0x5b4373ff, 1.8),
        ("O4.8 11.6 1.1", 0xa9e566ff, 2.2),
        ("M4.8 9.6C4.9 10.7 5.7 11.5 6.9 11.6M2.7 11.6C3.9 11.7 4.7 12.6 4.8 13.7", 0xd5e0c8ff, 0.4),
    ] {
        p.icon(shape, a, c, bold);
    }
}

/// Угощение падает сверху в рот.
fn fall(t: f32) -> Seen {
    let k = bend([0.5, 0.0, 0.9, 0.6], t / FALL);
    if k < 0.86 {
        let k = k / 0.86;
        return (HOME, -19.0 + 72.0 * k, -40.0 + 50.0 * k, 1.0, 1.0);
    }
    let k = bend(EASE_OUT, (k - 0.86) / 0.14);
    (HOME, 53.0 + 4.0 * k, 10.0 * (1.0 - k), 1.0 - 0.7 * k, 1.0 - 0.8 * k)
}

/// Мяч: три затухающих отскока, вбок едет ровно и притормаживает; потом питомец несёт его домой.
fn bounce(t: f32, to: f32) -> Seen {
    const FROM: f32 = 330.0;
    if t < CAUGHT {
        let k = (t / BOUNCE).min(1.0);
        let up = match [(0.0, 0.34, 56.0), (0.34, 0.64, 34.0), (0.64, 0.86, 15.0), (0.86, 1.0, 5.0)].into_iter().find(|b| k <= b.1) {
            Some((0.0, end, high)) => high * (1.0 - (k / end).powi(2)),
            Some((from, end, high)) => {
                let k = (k - from) / (end - from);
                4.0 * high * k * (1.0 - k)
            }
            None => 0.0,
        };
        return (FROM + (to - FROM) * (1.0 - (1.0 - k).powf(1.6)), 77.0 - up, -640.0 * k, 1.0, (t / 0.08).min(1.0));
    }
    let k = bend([0.3, 1.0, 0.4, 1.0], (t - CAUGHT) / BACK);
    // подхватывает с земли, а не рывком
    let up = 10.0 * ((t - CAUGHT) / 0.1).min(1.0);
    if k < 0.9 {
        return (to + (HOME + 32.0 - to) * k / 0.9, 77.0 - up, -640.0, 1.0, 1.0);
    }
    let k = (k - 0.9) / 0.1;
    (HOME + 32.0 + 12.0 * k, 77.0 - up * (1.0 - k), -640.0, 1.0 - 0.6 * k, 1.0 - k)
}

/// Питомец на весу: тянется за рукой и качается, как на пружине.
#[derive(Clone, Copy)]
struct Held {
    at: (f32, f32),
    to: (f32, f32),
    /// Наклон в градусах и его скорость.
    tilt: f32,
    turn: f32,
    /// Размер на своём месте.
    size: f32,
}

impl Held {
    /// true, пока движется.
    fn step(&mut self, mut dt: f32) -> bool {
        while dt > 0.0 {
            let h = dt.min(0.004);
            let k = 1.0 - (-26.0 * h).exp();
            let (dx, dy) = (self.to.0 - self.at.0, self.to.1 - self.at.1);
            self.at = (self.at.0 + dx * k, self.at.1 + dy * k);
            self.turn += (-190.0 * self.tilt - 9.0 * self.turn - (dx * 60.0).clamp(-5400.0, 5400.0)) * h;
            self.tilt = (self.tilt + self.turn * h).clamp(-34.0, 34.0);
            dt -= 0.004;
        }
        let far = (self.to.0 - self.at.0).abs().max((self.to.1 - self.at.1).abs());
        if far < 0.05 && self.tilt.abs() < 0.05 && self.turn.abs() < 1.0 {
            (self.at, self.tilt, self.turn) = (self.to, 0.0, 0.0);
            return false;
        }
        true
    }
}

impl Isle {
    /// Лужайка на виду.
    fn yard_open(&self) -> bool {
        self.scene == Open && self.tab == Tab::Pet
    }

    pub(super) fn yard_due(&mut self, n: u8) {
        let now = self.now;
        match n {
            CHEW => {
                self.yard.toy = None;
                self.pet.look(now, 0.0, 0.0);
                self.smile(1.5);
                self.puff(4);
                self.care(3);
                if !self.still {
                    self.pet.wiggle(now, 2);
                    self.pet.chew(now);
                }
            }
            CHASE => {
                if let Some(to) = self.yard.toy.and_then(|t| t.to).filter(|_| self.yard_open()) {
                    self.yard.dx = to - HOME - 12.0;
                    self.settle();
                }
                self.hop(12.0, 0.0);
                self.later(Due::Own(Part::Yard, AGAIN), 0.3);
            }
            AGAIN => self.hop(8.0, 0.0),
            CATCH => {
                self.smile(1.6);
                let luck = &mut self.luck;
                self.pet.cheer(now, &mut || lucky(luck));
                self.pet.look(now, 0.0, 0.0);
                self.care(2);
                self.yard.dx = 0.0;
                self.settle();
                self.hop(10.0, 0.0);
                self.later(Due::Own(Part::Yard, DONE), BACK as f64);
            }
            DONE => self.yard.toy = None,
            _ => {
                self.hop(9.0, 1.2);
                self.puff(2);
            }
        }
    }

    pub(super) fn yard_step(&mut self, dt: f32) -> bool {
        if !self.yard_open() {
            self.yard.dx = 0.0;
        }
        let toy = self.yard.toy.is_some() && self.views[Open as usize].on && self.pages[Tab::Pet as usize].on;
        let Some(mut h) = self.yard.held else { return toy };
        let swings = if self.still {
            h.at = h.to;
            false
        } else {
            h.step(dt)
        };
        self.yard.held = Some(h);
        self.pet.carry(h.at, h.tilt, h.size * 1.06);
        toy | swings
    }

    /// Сердечки от самого питомца, где бы он ни был.
    pub(super) fn puff(&mut self, n: u32) {
        if !self.still {
            let (now, luck) = (self.now, &mut self.luck);
            self.pet.hearts(now, n, &mut || lucky(luck));
        }
    }

    /// Угощение падает сверху.
    fn feed(&mut self) {
        if self.yard.toy.is_some() || !self.pet.on {
            return;
        }
        self.wake();
        if self.still {
            return self.yard_due(CHEW);
        }
        self.pet.look(self.now, 0.0, -1.8);
        self.pet.eat(self.now + FALL as f64);
        self.yard.toy = Some(Toy { at: self.now, to: None });
        self.later(Due::Own(Part::Yard, CHEW), FALL as f64);
    }

    /// Мяч скачет по лужайке, питомец за ним.
    fn ball(&mut self) {
        if self.yard.toy.is_some() || !self.pet.on {
            return;
        }
        self.wake();
        if self.still {
            return self.care(2);
        }
        self.pet.look(self.now, 2.2, 0.0);
        let to = HOME + 120.0 + self.luck() * 120.0;
        self.yard.toy = Some(Toy { at: self.now, to: Some(to) });
        self.later(Due::Own(Part::Yard, CHASE), 0.64);
        self.later(Due::Own(Part::Yard, CATCH), CAUGHT as f64);
    }

    pub(super) fn yard_click(&mut self, k: Key) {
        let now = self.now;
        match k.1 {
            "feed" => self.feed(),
            "ball" => self.ball(),
            "trick" | "owl-trick" | "capybara-trick" | "penguin-trick" => self.trick(),
            "pet" => self.show_pet(!self.pet_on),
            "desk" => {
                let on = !self.flag("pet.desk", false);
                self.store("pet.desk", json!(on));
                // питомец один: либо по столу, либо по доку
                if on && self.flag("pet.walk", false) {
                    self.store("pet.walk", json!(false));
                    self.share();
                }
                if !self.pet_on {
                    self.show_pet(true);
                }
                self.roam();
            }
            "roam" => self.ask(json!({"t": "roam", "do": ROAM[k.2.min(ROAM.len() - 1)].0})),
            "walk" => {
                let on = !self.flag("pet.walk", false);
                self.store("pet.walk", json!(on));
                if on && self.flag("pet.desk", false) {
                    self.store("pet.desk", json!(false));
                    self.roam();
                }
                self.hop(9.0, 1.2);
                self.share();
            }
            "kind" => {
                let id = KINDS[k.2.min(KINDS.len() - 1)];
                if !self.pet_on {
                    self.show_pet(true);
                }
                if id == self.pet.id {
                    return self.trick();
                }
                self.store("pet.id", json!(id));
                self.pet.dress(id, &self.pet.wear.clone());
                self.roam();
                self.share();
                self.wake();
                self.smile(1.2);
                if !self.still {
                    self.pet.appear(now);
                    self.pet.wiggle(now, 2);
                }
            }
            "wear" => {
                let id = WEARS[k.2.min(WEARS.len() - 1)];
                self.store("pet.wear", json!(id));
                self.pet.dress(&self.pet.id.clone(), id);
                self.roam();
                self.share();
                self.hop(7.0, 1.1);
                if !self.still {
                    self.pet.wear_on(now);
                }
            }
            _ => {}
        }
    }

    /// Показать питомца или спрятать.
    pub(super) fn show_pet(&mut self, on: bool) {
        self.pet_on = on;
        self.store("pet", json!(on));
        self.roam();
        self.share();
        self.go();
        self.wake();
    }

    /// Питомец сидит на самом островке, а не гуляет.
    pub(super) fn pet_in(&self) -> bool {
        self.pet_on && !(self.out && matches!(self.scene, Idle | Peek))
    }

    /// Рассказать питомцу на рабочем столе, гулять ли ему и как он выглядит.
    pub(super) fn roam(&self) {
        let on = self.pet_on && self.flag("pet.desk", false);
        if on || !self.pref("pet.desk").is_null() {
            self.ask(json!({"t": "roam", "on": on, "id": self.pet.id, "wear": self.pet.wear}));
        }
    }

    /// Новости с рабочего стола: вышел, вернулся или его там погладили.
    pub(super) fn yard_heard(&mut self, v: &Value) {
        if v["pat"] == true {
            self.care(1);
        }
        if let Some(out) = v["out"].as_bool().filter(|o| *o != self.out) {
            self.out = out;
            self.go();
        }
    }

    pub(super) fn yard_scroll(&mut self, _k: Key, _d: f32) {}

    /// Место питомца на лужайке: от середины островка, от его верха, размер.
    pub(super) fn yard_nest(&self) -> (f32, f32, f32) {
        (HOME - 184.0 + self.yard.dx, 104.0, 64.0)
    }

    /// Питомца тянут мышью в раскрытом островке, `at` в точках сцены. Зовётся с первого движения.
    pub(super) fn yard_carry(&mut self, at: (f32, f32)) {
        let (x, y) = (at.0 - self.stage.0 / 2.0, at.1 - TOP);
        let size = self.pet.place().2;
        if self.yard.held.is_none() {
            if !self.pet.on || self.down.as_ref().is_none_or(|d| (x - d.x).hypot(y - d.y) < 5.0) {
                return;
            }
            let from = self.pet.lift(self.now);
            self.yard.held = Some(Held { at: from, to: from, tilt: 0.0, turn: 0.0, size });
            self.wake();
        }
        let (w, h) = (self.w.x / 2.0 - 14.0, self.tall.x - 14.0);
        if let Some(own) = &mut self.yard.held {
            // держат за макушку, а за край островка он не выходит
            own.to = (x.clamp(-w.max(0.0), w.max(0.0)), (y + 10.0 * own.size).clamp(14.0, h.max(14.0)));
        }
        self.live = true;
    }

    /// Отпустили. true: его и правда несли, щелчком это не считать.
    pub(super) fn yard_put(&mut self) -> bool {
        if self.yard.held.take().is_none() {
            return false;
        }
        self.played = self.now;
        self.settle();
        self.later(Due::Own(Part::Yard, LANDED), 0.42);
        self.care(1);
        self.live = true;
        true
    }

    /// Его держат на весу: место на островке ему сейчас не нужно.
    pub(super) fn yard_holds(&self) -> bool {
        self.yard.held.is_some()
    }

    /// Курсор ушёл или мышь забрали: отпустить.
    pub(super) fn yard_let_go(&mut self) {
        // кнопка ещё нажата, но снова он в руки не прыгнет
        if let Some(d) = self.down.as_mut().filter(|_| self.open) {
            d.pet = false;
        }
        self.yard_put();
    }

    /// Поверх питомца: угощение и мяч.
    pub(super) fn yard_over(&mut self, p: &mut Paint) {
        let Some(toy) = self.yard.toy else { return };
        let (now, v, g) = (self.now, &self.views[Open as usize], &self.pages[Tab::Pet as usize]);
        let (seen, k, by) = (v.seen.x(now) * g.seen.x(now), v.size.x(now), g.by.x(now));
        if seen <= 0.004 {
            return;
        }
        let t = (now - toy.at) as f32;
        let (x, y, turn, size, dim) = toy.to.map_or_else(|| fall(t), |to| bounce(t, to));
        let yard = r(self.stage.0 / 2.0 - 184.0, TOP + 50.0, 368.0, TALL);

        p.push((self.stage.0 / 2.0, TOP), (k, k), (by, 0.0));
        p.clip(yard);
        p.alpha = seen * dim;
        let at = (yard.x + x, yard.y + y);
        p.push(at, (size, size), (0.0, 0.0));
        p.spin(at, turn);
        if toy.to.is_some() {
            racket(p, r(at.0 - 7.6, at.1 - 10.6, 21.2, 21.2));
        } else {
            p.text(pet::who(&self.pet.id).1, TEXT.size(170), r(at.0 - 10.0, at.1 - 10.0, 40.0, 20.0), INK);
        }
        p.pop();
        p.pop();
        p.unclip();
        p.pop();
        p.alpha = 1.0;
    }

    pub(super) fn pet_page(&mut self, p: &mut Paint, a: R) {
        let yard = r(a.x, a.y, a.w, TALL);
        p.rise(yard, 18.0, 0xffffff0a, 0xffffff17);
        p.light(yard, 18.0, (a.x + HOME, a.y + 83.0), (38.0, 6.0), 0x00000077);
        let (name, food) = pet::who(&self.pet.id);
        const NAME: S = TEXT.size(150).bold();
        let x = a.x + 122.0;
        p.text(name, NAME, r(x, a.y + 10.0, 200.0, 20.0), INK);
        let heart = p.exact("♥", TEXT) + 1.0;
        let (mut hx, love) = (x + p.exact(name, NAME) + 8.0, pet::level(self.love.get(&self.pet.id).and_then(|v| v.as_u64()).unwrap_or(0)));
        for n in 0..5 {
            let on = self.ui.tw(Key(Part::Yard, "love", n), 0, (n < love) as u8 as f32, 0.4, EASE);
            p.text("♥", TEXT, r(hx, a.y + 10.6, 30.0, 20.0), mix(0xffffff2e, 0xff6fa8ff, on));
            hx += heart;
        }
        // гулять есть где, только если внизу стоит док
        if self.bar_mode() == "dock" {
            let (right, y) = (a.right() - 12.0, a.y + 20.0);
            let deaf = self.ui.deaf;
            self.ui.deaf |= !self.pet_on;
            self.switch(p, Key(Part::Yard, "walk", 0), (right, y), self.pet_on && self.flag("pet.walk", false));
            self.ui.deaf = deaf;
            say(p, t!("По доку", "On dock"), S { align: Align::Right, ..TEXT.size(120) }, r(right - 148.0, y - 10.0, 100.0, 20.0), DIM);
        }
        let tip = if self.pet_on { t!("Гладьте курсором или возьмите мышью", "Pet it with the cursor or pick it up") } else { t!("Питомец спрятан", "The pet is hidden") };
        p.text(tip, TEXT.size(120), r(x, a.y + 32.05, 242.0, 16.0), DIM);
        let mut bx = x;
        for (key, text) in [("feed", f!("{food} Угостить", "{food} Treat")), ("ball", t!("🎾 Мяч", "🎾 Ball").into()), (match self.pet.id.as_str() { "owl" => "owl-trick", "capybara" => "capybara-trick", "penguin" => "penguin-trick", _ => "trick" }, t!("Трюк", "Trick").into())] {
            let s = TEXT.size(120);
            let b = r(bx, a.y + 59.0, p.exact(&text, s) + 22.0, 28.0);
            // спрятанному предлагать нечего
            let deaf = self.ui.deaf;
            self.ui.deaf |= !self.pet_on;
            let own = Key(Part::Yard, key, 0);
            self.pill(p, own, b, if key == "ball" { "" } else { &text }, ui::Skin { s, ..PLAIN });
            self.ui.deaf = deaf;
            if key == "ball" {
                let k = self.ui.sink(own, 0.94);
                p.push(b.mid(), (k, k), (0.0, 0.0));
                racket(p, r(b.x + 12.7, b.y + 6.5, 15.0, 15.0));
                say(p, t!("Мяч", "Ball"), S { align: Align::Right, ..s }, r(b.x, b.y, b.w - 11.0, b.h), INK);
                p.pop();
            }
            bx += b.w + 6.8; // цветные значки у браузера чуть уже
        }
        self.yard.spent = 0.0;
        let (all, gap) = (KINDS.len() as f32, 4.0);
        let wide = (a.w - gap * (all - 1.0)) / all;
        for (n, id) in KINDS.into_iter().enumerate() {
            let b = r(a.x + (wide + gap) * n as f32, a.y + 107.0, wide, 42.0);
            self.tile(p, Key(Part::Yard, "kind", n), b, 12.0, id == self.pet.id, 28.0, |p| {
                p.push((0.0, 0.0), (28.0 / 32.0, 28.0 / 32.0), (0.0, 0.0));
                pet::portrait(p, id, "none");
                p.pop();
            });
        }
        for (n, id) in WEARS.into_iter().enumerate() {
            let b = r(a.x + 39.0 * n as f32, a.y + 158.0, 34.0, 30.0);
            self.tile(p, Key(Part::Yard, "wear", n), b, 11.0, id == self.pet.wear, 24.0, |p| match id {
                "none" => {
                    p.icon("O7 7 5.7", r(5.0, 5.0, 24.0, 24.0), DIM, 1.4);
                    p.icon("M3 11 11 3", r(5.0, 5.0, 24.0, 24.0), DIM, 1.6);
                }
                // очки лежат у глаз, остальное у макушки
                "glasses" => {
                    p.bend([1.5, 0.0, 0.0, 1.5, -12.0, -15.0]);
                    pet::portrait(p, "cloud", id);
                    p.pop();
                }
                _ => {
                    let k = 4.0 / 3.0;
                    // бантик у питомца сбоку, а в плитке стоит посередине
                    let (dx, dy) = if id == "bow" { (-6.0, -4.0) } else { (0.0, 0.0) };
                    p.bend([k, 0.0, 0.0, k, (9.0 - 16.0) * k + dx, (10.0 - 8.4) * k + 2.0 + dy]);
                    pet::portrait(p, "cloud", id);
                    p.pop();
                }
            });
        }
        let y = a.y + 173.0;
        self.switch(p, Key(Part::Yard, "pet", 0), (a.right(), y), self.pet_on);
        say(p, t!("Виден", "Visible"), S { align: Align::Right, ..TEXT }, r(a.right() - 151.0, y - 13.0, 100.0, 26.0), INK);
        // рабочий стол: переключатель, а рядом просьбы, пока он там
        let (y, desk) = (y + 31.0, self.pet_on && self.flag("pet.desk", false));
        self.switch(p, Key(Part::Yard, "desk", 0), (a.right(), y), desk);
        self.label(p, r(a.x, y - 13.0, 220.0, 26.0), if desk { t!("На столе", "Desktop") } else { t!("Гуляет по рабочему столу", "Out on the desktop") });
        if desk {
            let wall = self.whole("wall");
            let sea = wall["id"] == "waves" && wall["calm"] != true;
            let (s, mut x) = (TEXT.size(120), a.right() - 50.0);
            for (n, (_, text, _)) in ROAM.iter().enumerate().rev().filter(|(n, _)| *n < 3 || sea) {
                let w = p.exact(text, s) + 18.0;
                x -= w;
                self.pill(p, Key(Part::Yard, "roam", n), r(x, y - 13.0, w, 26.0), text, ui::Skin { s, ..PLAIN });
                x -= 5.0;
            }
        }
    }

    /// Плитка с маленьким рисунком стороной `side`: рисуется один раз, под курсором чуть подпрыгивает.
    #[allow(clippy::too_many_arguments)]
    fn tile(&mut self, p: &mut Paint, key: Key, a: R, round: f32, on: bool, side: f32, f: impl FnOnce(&mut Paint)) {
        /// Поля вокруг рисунка: бантик выходит за свою клетку.
        const PAD: f32 = 4.0;
        self.ui.hit(a, key, Kind::Push);
        let over = self.ui.over == Some(key);
        let (sink, warm) = (self.ui.sink(key, 0.92), self.ui.lit(key, 0, on || over));
        let ring = self.ui.tw(key, 1, on as u8 as f32, 0.25, EASE);
        let lift = self.ui.tw(key, 2, (over && key.1 == "kind") as u8 as f32, 0.4, OUT);
        p.push(a.mid(), (sink, sink), (0.0, 0.0));
        p.fill(a, round, mix(FAINT, FILL, warm));
        if ring > 0.0 {
            p.border(a, round, 1.5 * ring, fade(self.look.main, ring));
        }
        let full = side + PAD * 2.0;
        // все рисунки разом задержали бы первый кадр страницы: готовим понемногу
        let own = (key.1, key.2);
        if self.yard.spent > 0.0015 && !p.sketched(own) {
            self.live = true;
            return p.pop();
        }
        let start = std::time::Instant::now();
        let art = p.sketch(own, (full, full), |p| {
            p.push((0.0, 0.0), (1.0, 1.0), (PAD, PAD));
            f(p);
            p.pop();
        });
        self.yard.spent += start.elapsed().as_secs_f32();
        if let Some(b) = art {
            let (x, y) = (p.snap(a.x + (a.w - full) / 2.0), p.snap(a.y + (a.h - full) / 2.0));
            p.crop(&b, r(x, y - 2.0 * lift, full, full), 0.0, 1.0 + 0.08 * lift);
        }
        p.pop();
    }

    #[cfg(debug_assertions)]
    pub(super) fn yard_report(&self) -> Value {
        json!({"toy": self.yard.toy.map(|t| if t.to.is_some() { "ball" } else { "food" }), "dx": self.yard.dx, "held": self.yard.held.map(|h| [h.at.0, h.at.1, h.tilt]), "auto": self.opts.auto})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desk() {
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let to = log.clone();
        let act = Box::new(move |v: Value| to.lock().unwrap().push(v));
        let keep = json!({"pet.id": "fox"});
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), act, false);
        let tap = |i: &mut Isle, name: &'static str, n: usize| {
            log.lock().unwrap().clear();
            i.yard_click(Key(Part::Yard, name, n));
            let all: Vec<Value> = log.lock().unwrap().iter().filter(|v| v["t"] == "roam").cloned().collect();
            all
        };
        // пока на стол не звали, о нём и речи нет
        assert!(tap(&mut i, "wear", 1).is_empty());
        assert_eq!(tap(&mut i, "desk", 0), [json!({"t": "roam", "on": true, "id": "fox", "wear": "hat"})]);
        assert_eq!(tap(&mut i, "roam", 1), [json!({"t": "roam", "do": "gun"})]);
        assert_eq!(tap(&mut i, "kind", 1)[0]["id"], "cat");
        // вышел: в капсуле его места нет, а на раскрытом островке он на месте
        let wide = i.w.to;
        i.heard(&json!({"t": "pal", "out": true}));
        assert!(!i.pet.on && i.w.to < wide);
        i.show(Tab::Pet);
        assert!(i.pet.on);
        i.shut();
        let love = i.love.clone();
        i.heard(&json!({"t": "pal", "pat": true}));
        assert_ne!(i.love, love, "погладили на столе: дружба та же");
        // спрятали совсем: уходит и со стола
        assert_eq!(tap(&mut i, "pet", 0)[0]["on"], false);
        i.heard(&json!({"t": "pal", "out": false}));
        assert!(!i.pet.on);
        assert_eq!(tap(&mut i, "pet", 0)[0]["on"], true);
        assert!(i.pet.on && i.w.to == wide);
        // питомец один: пошёл по доку, значит, ушёл со стола, и наоборот
        assert_eq!(tap(&mut i, "walk", 0)[0]["on"], false);
        assert!(i.flag("pet.walk", false) && !i.flag("pet.desk", false));
        assert_eq!(tap(&mut i, "desk", 0)[0]["on"], true);
        assert!(!i.flag("pet.walk", false) && i.flag("pet.desk", false));
    }

    #[test]
    fn capybara_selection_and_profile() {
        assert_eq!(&KINDS[..10], &["cloud", "cat", "fox", "goat", "billy", "penguin", "slime", "ghost", "robot", "owl"]);
        let cap = KINDS.iter().position(|k| *k == "capybara").unwrap();
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let to = log.clone();
        let keep = json!({"pet.id": "fox", "pet.wear": "hat"});
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(move |v| to.lock().unwrap().push(v)), false);
        i.yard_click(Key(Part::Yard, "kind", cap));
        assert_eq!((i.pet.id.as_str(), i.pet.wear.as_str()), ("capybara", "hat"));
        assert_eq!(i.keep["pet.id"], "capybara");
        i.yard_click(Key(Part::Yard, "desk", 0));
        assert!(log.lock().unwrap().iter().any(|m| m["t"] == "roam" && m["id"] == "capybara" && m["wear"] == "hat"));
        i.yard_click(Key(Part::Yard, "wear", 5));
        assert_eq!(i.pet.wear, "glasses");
        i.yard_click(Key(Part::Yard, "kind", 2));
        assert_eq!(i.pet.id, "fox");
    }

    #[test]
    fn toys() {
        // угощение начинает над лужайкой и кончает у рта маленьким
        assert!(fall(0.0).1 < 0.0 && fall(FALL).3 < 0.31 && (fall(FALL).1 - 57.0).abs() < 0.01);
        // мяч касается земли трижды и нигде не прыгает рывком
        let (mut was, mut low) = (bounce(0.0, 200.0), 0);
        for n in 1..2060 {
            let now = bounce(n as f32 / 1000.0, 200.0);
            assert!((now.0 - was.0).abs() < 3.0 && (now.1 - was.1).abs() < 1.5, "{n}: {was:?} {now:?}");
            low += (now.1 > 76.9 && was.1 <= 76.9) as u32;
            was = now;
        }
        assert!(low >= 4 && was.4 < 0.1, "{low} {was:?}");
        assert!((bounce(1.3, 200.0).0 - 200.0).abs() < 0.01);
    }

    #[test]
    fn hanging() {
        let mut h = Held { at: (0.0, 0.0), to: (80.0, 10.0), tilt: 0.0, turn: 0.0, size: 1.0 };
        let (mut far, mut n) = (0.0f32, 0);
        while h.step(1.0 / 240.0) {
            far = far.max(h.tilt.abs());
            n += 1;
            assert!(n < 2400, "успокаивается");
        }
        assert!(h.at == (80.0, 10.0) && h.tilt == 0.0 && (5.0..=34.0).contains(&far), "{far}");
    }
}
