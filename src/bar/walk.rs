//! Питомец вышел погулять: ходит по верхнему краю панели, сидит, ночью спит, под музыку качается.
//! Кадры нужны, только пока он движется. Сидит и спит он неподвижно, а время следующего дела говорит `walk_next`.
use super::snow::rnd;
use super::*;
use crate::isle::anim::Spring;
use crate::isle::pet::Pet;
use crate::paint::{ease, TEXT};

/// Сторона клетки питомца в точках панели: у обычной панели это 37 точек экрана, а сам он в ней около тридцати.
const SIDE: f32 = 46.0;
/// От середины клетки до ног. Рост и половина ширины: столько места он занимает для курсора и подписей.
const FEET: f32 = SIDE * 0.38;
const TALL: f32 = 37.0;
const HALF: f32 = 18.0;
/// Шагом и бегом, точек в секунду, и длина шага.
const STEP: f32 = 36.0;
const RUN: f32 = 96.0;
const PACES: (f32, f32) = (11.0, 21.0);
/// С какой высоты спускается под зонтиком, за сколько секунд, и сколько потом зонтик складывается.
const SKY: f32 = 190.0;
const DOWN: f32 = 2.1;
const FOLD: f32 = 0.35;
/// Один такт танца.
const BEAT: f64 = 0.54;
/// Столько никто не трогал мышь и клавиатуру: пора спать, мс.
const BORED: u32 = 180_000;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum What {
    /// Ждёт, пока выедет панель, чтобы спуститься на неё.
    #[default]
    Wait,
    Fall,
    Walk,
    Dance,
    Sit,
    Sleep,
}

pub(super) struct Walk {
    pub on: bool,
    pet: Option<Pet>,
    what: What,
    /// С какого времени это делает и до какого, в секундах от `View::zero`.
    from: f64,
    till: f64,
    /// Когда моргнуть; когда перестать смотреть в сторону; раньше какого времени не спать и не гулять.
    wink: f64,
    glance: f64,
    awake: f64,
    tired: f64,
    /// Когда приземлился: с этого мига зонтик складывается.
    land: f64,
    /// Место от середины панели без увеличения и куда идёт.
    d: f32,
    to: f32,
    speed: f32,
    /// Сколько шагов прошёл: от этого качается. Насколько сильно и похоже ли это на бег: 0…1.
    paces: f32,
    gait: Glide,
    run: Glide,
    /// Куда повёрнут: -1 влево, 1 вправо.
    face: f32,
    /// Где стоит в окне: середина и ноги.
    x: f32,
    y: Glide,
    /// Приседает и пружинит, в процентах роста.
    squash: Spring,
    /// Спрятался за панель: 0…1. Танцует, видны «z», поднял подпись значка: тоже плавно.
    duck: Glide,
    swing: Glide,
    dream: Glide,
    raise: Glide,
    /// Прошлый кадр. None: панели не было видно.
    last: Option<Instant>,
    /// Курсор на нём; его нажали; сколько раз подряд погладили и когда.
    pub touch: bool,
    pub held: bool,
    pats: (u32, f64),
    pub busy: bool,
    pub music: bool,
    /// Сейчас движутся только глаза: частых кадров не нужно.
    pub slight: bool,
    /// Сколько обновлений экрана держится один кадр, см. `Paint::pace`.
    pub pace: u32,
    seed: u32,
    /// Для проверок: сколько мс никого нет за компьютером.
    #[cfg(debug_assertions)]
    pub alone: u32,
}

impl Default for Walk {
    fn default() -> Walk {
        let zero = Glide::at(0.0);
        Walk {
            on: false, pet: None, what: What::Wait, from: 0.0, till: 0.0, wink: 0.0, glance: 0.0, awake: 0.0, tired: 0.0, land: -9.0, d: 0.0, to: 0.0, speed: 0.0, paces: 0.0, gait: zero, run: zero, face: 1.0, x: 0.0, y: zero,
            squash: Spring::at(0.0), duck: zero, swing: zero, dream: zero, raise: zero, last: None, touch: false, held: false, pats: (0, 0.0), busy: false, music: false, slight: false, pace: 1, seed: 0x51f15e ^ std::process::id(),
            #[cfg(debug_assertions)]
            alone: 0,
        }
    }
}

/// Скорость, с которой он сейчас хочет идти: разгоняется сам, а перед местом заранее тормозит.
fn want(far: f32, top: f32) -> f32 {
    top.min((2.0 * 60.0 * far.max(0.0)).sqrt() + 3.0)
}

/// Скорость через `dt`: разгоняется неспешно, а тормозит послушнее, иначе с бега вставал бы рывком.
fn haste(v: f32, top: f32, dt: f32) -> f32 {
    v + (top - v) * (1.0 - (-dt * if top < v { 20.0 } else { 7.0 }).exp())
}

/// Куда пойти из `d`, если можно не дальше `edge` от середины: подальше от ближнего края и не слишком близко.
fn aim(d: f32, edge: f32, far: f32, luck: f32) -> f32 {
    let right = if edge - d < 90.0 { false } else if edge + d < 90.0 { true } else { luck < 0.5 };
    (d + if right { far } else { -far }).clamp(-edge.max(0.0), edge.max(0.0))
}

/// Ночью питомец спит.
fn night(hour: i32) -> bool {
    !(7..23).contains(&hour)
}

/// Насколько значок шириной `half` в обе стороны приподнимает того, кто стоит в `far` от его середины: 0…1.
/// С запасом в полпитомца, чтобы между выросшими соседями он не проваливался.
fn hold(far: f32, half: f32) -> f32 {
    let k = ((half + HALF - far.abs()) / 12.0).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

impl Walk {
    /// Место для курсора: пока спускается или спрятан, взять его нельзя.
    fn coat(&self) -> Option<R> {
        let out = self.pet.is_some() && !matches!(self.what, What::Wait | What::Fall) && self.duck.x < 0.3;
        out.then(|| r(self.x - HALF, self.y.x - TALL, HALF * 2.0, TALL))
    }

    fn luck(&mut self) -> f32 {
        rnd(&mut self.seed)
    }

    /// Сел на месте до времени `till`.
    fn sit(&mut self, t: f64, long: f32) {
        (self.what, self.from, self.till, self.speed) = (What::Sit, t, t + long as f64, 0.0);
        self.wink = t + 1.5 + self.luck() as f64 * 4.0;
        if let Some(p) = &mut self.pet {
            p.look(t, 0.0, 0.0);
        }
    }

    fn wake(&mut self, t: f64) {
        if let Some(p) = self.pet.as_mut().filter(|p| p.nap) {
            p.sleep(t, false);
        }
    }
}

impl View {
    fn secs(&self, now: Instant) -> f64 {
        (now - self.zero).as_secs_f64()
    }

    /// Панель на виду, значит, и он тоже.
    fn on_view(&self) -> bool {
        !self.spot.covered && (self.up || self.slide.x > 0.0)
    }

    /// Островок прислал, гулять ли питомцу, кто он и во что одет.
    pub(super) fn walk_kept(&mut self, m: &Value) {
        let t = self.secs(Instant::now());
        let (id, wear) = (text(&m["id"]), text(&m["wear"]));
        let on = m["walk"] == true;
        let start = on && !self.walk.on;
        self.walk.on = on;
        if !on && !self.on_view() {
            self.walk.pet = None;
        }
        if start {
            (self.walk.what, self.walk.last) = (What::Wait, None);
            let mut p = Pet::new(&id, &wear);
            p.sit(t, Some((0.0, 0.0, SIDE)), true);
            self.walk.pet = Some(p);
            // только что включили: показать, как он спускается
            if !self.keep.is_null() {
                self.show_off(5000);
            }
        }
        if let Some(p) = self.walk.pet.as_mut().filter(|_| on) {
            let (other, dressed) = (p.id != id, p.wear != wear);
            p.dress(&id, &wear);
            if other && !start && !self.calm {
                p.appear(t);
            } else if dressed && !start && !self.calm {
                p.wear_on(t);
            }
        }
    }

    /// Видеокарта или масштаб сменились: рисунок готовится заново.
    pub(super) fn walk_fresh(&mut self) {
        self.walk.pet.iter_mut().for_each(|p| p.fresh());
    }

    /// Заиграла музыка или компьютер чем-то занялся. Кадр ради этого не нужен.
    pub(super) fn mood(&mut self, busy: bool, music: bool) {
        let t = self.secs(Instant::now());
        let w = &mut self.walk;
        if music && !w.music && w.what == What::Sit {
            w.till = w.till.min(t + 0.6);
        }
        if !music && w.what == What::Dance {
            w.till = t;
        }
        (w.busy, w.music) = (busy, music);
    }

    /// Курсор вернулся к панели: если питомец уснул от скуки, пора вставать.
    pub(super) fn walk_stir(&mut self) {
        if self.walk.what == What::Sleep {
            self.walk.till = self.walk.till.min(self.secs(Instant::now()));
        }
    }

    /// Точка на питомце, и до него сейчас можно дотянуться.
    pub(super) fn petted(&self, x: f32, y: f32) -> bool {
        self.up && self.open().is_none_or(|p| p == Pop::Peek) && self.drag.as_ref().is_none_or(|d| !d.moved) && self.walk.coat().is_some_and(|a| a.has(x, y))
    }

    /// Где он ловит мышь, в точках окна.
    pub(super) fn walk_grip(&self) -> Option<R> {
        self.walk.coat().filter(|_| self.up)
    }

    /// Нажали на него: радуется, а если гладить подряд, показывает свой номер.
    pub(super) fn pat(&mut self) {
        let t = self.secs(Instant::now());
        let (calm, night) = (self.calm, night(self.time().hour));
        let w = &mut self.walk;
        let soon = t - w.pats.1 < 0.3;
        w.pats = (if t - w.pats.1 < 2.5 { w.pats.0 + 1 } else { 1 }, t);
        w.wake(t);
        // ночью посидит и снова уснёт
        let long = if night { 20.0 } else { 6.0 };
        (w.awake, w.tired) = (t + long - 1.0, t + 3.0);
        w.sit(t, long as f32);
        let Walk { pet: Some(p), seed, pats, .. } = w else { return };
        p.joy = t + 1.6;
        if !calm {
            let mut luck = || rnd(seed);
            if pats.0 % 4 == 0 {
                p.show(t, &mut luck);
            } else if !soon {
                p.hop(t, 11.0);
                p.wiggle(t, 2);
            }
            p.hearts(t, if soon { 1 } else { 4 }, &mut luck);
        }
        self.live = true;
    }

    fn sleepy(&self, w: &Walk, t: f64) -> bool {
        #[cfg(debug_assertions)]
        let alone = if crate::view::window::quiet() { w.alone } else { window::idle() };
        #[cfg(not(debug_assertions))]
        let alone = window::idle();
        t >= w.awake && (night(self.time().hour) || alone > BORED)
    }

    /// Прежнее дело кончилось: что теперь.
    fn decide(&self, w: &mut Walk, t: f64) {
        let (sleepy, still, luck) = (self.sleepy(w, t), self.calm || !self.lively, w.luck());
        match w.what {
            What::Sleep if sleepy => w.till = t + 20.0,
            What::Sleep => {
                w.wake(t);
                w.squash.v = -140.0;
                w.sit(t, 2.0);
            }
            _ if w.touch => w.till = t + 4.0,
            _ if sleepy => {
                w.sit(t, 10.0);
                w.what = What::Sleep;
                w.pet.iter_mut().for_each(|p| p.sleep(t, true));
            }
            _ if still => w.till = t + 30.0,
            What::Sit if w.music && luck < 0.65 => {
                let long = 7.0 + w.luck() * 5.0;
                (w.what, w.from, w.till) = (What::Dance, t, t + long as f64);
                w.pet.iter_mut().for_each(|p| p.joy = w.till);
            }
            What::Sit => {
                let edge = self.width0 / 2.0 - HALF;
                let far = (3.0 + 5.0 * w.luck()) * if w.busy { RUN } else { STEP };
                w.to = aim(w.d, edge, far, rnd(&mut w.seed));
                (w.what, w.from) = (What::Walk, t);
                w.pet.iter_mut().for_each(|p| {
                    p.look(t, -1.6, 0.0); // рисунок смотрит влево, вправо его отражаем целиком
                    p.wiggle(t, 2);
                });
            }
            _ => {
                let long = if w.music { 6.0 + w.luck() * 8.0 } else { 15.0 + w.luck() * 45.0 };
                w.sit(t, long);
                w.pet.iter_mut().for_each(|p| p.joy = p.joy.min(t));
            }
        }
    }

    /// Где на увеличенной линейке место в `d` от середины панели.
    fn along(&self, d: f32) -> f32 {
        self.line.at(self.w / 2.0 + d - self.line.left)
    }

    /// Верх панели или выросшего значка под точкой `x`. Значок подпрыгнул: подбрасывает и того, кто на нём.
    fn floor(&self, x: f32, now: Instant) -> f32 {
        let edge = self.p.as_ref().map_or(self.tall - 70.0, |p| p.snap(self.tall - 70.0));
        let up = self.items.iter().filter(|i| !i.sep).map(|i| {
            let k = i.s * (0.4 + 0.6 * i.a) * (1.0 + 0.1 * i.lift);
            let top = self.tall - 19.0 - if i.tool.is_some() { 42.0 } else { 44.0 } * k - i.leap(now) - i.lift * 9.0;
            (edge - top).max(0.0) * hold(x - i.x - i.off.x, 22.0 * k) * i.a
        });
        edge - up.fold(0.0, f32::max)
    }

    /// Над ним раскрылась карточка.
    fn covered(&self, x: f32) -> bool {
        self.open().is_some_and(|p| x > self.at_x[p as usize] - HALF && x < self.at_x[p as usize] + self.leaf(p).w + HALF)
    }

    /// Шаг питомца. true, пока ему нужны частые кадры.
    pub(super) fn stroll(&mut self, now: Instant) -> bool {
        if self.walk.pet.is_none() {
            return false;
        }
        let mut w = std::mem::take(&mut self.walk);
        let moves = self.goes(&mut w, now);
        self.walk = w;
        moves
    }

    fn goes(&mut self, w: &mut Walk, now: Instant) -> bool {
        let (t, calm) = (self.secs(now), self.calm);
        w.slight = false;
        if !self.on_view() {
            // панель уехала: за краем ничего не движется, а спуск заново не начинаем
            w.last = None;
            if w.what == What::Fall {
                w.sit(t, 2.0);
            }
            if !w.on {
                w.pet = None;
            }
            return false;
        }
        let dt = match w.last.replace(now) {
            Some(l) => (now - l).as_secs_f32().min(0.05),
            None => {
                // панель показалась: скоро и он пойдёт
                w.pace = crate::view::window::calm(self.h);
                let soon = t + 0.8 + w.luck() as f64 * 2.0;
                match w.what {
                    What::Sit => w.till = w.till.min(soon.max(w.tired)),
                    What::Sleep => w.till = t,
                    _ => {}
                }
                0.0
            }
        };
        let hides = !w.on || self.covered(w.x) && w.what != What::Fall;
        let mut moves = w.duck.go(hides as u8 as f32, dt, 17.0);
        if calm {
            w.duck = Glide::at(hides as u8 as f32);
        }
        if !w.on && w.duck.x > 0.97 {
            w.pet = None;
            return true; // ещё один кадр, уже без него
        }
        if self.calm || !self.lively {
            match w.what {
                What::Wait | What::Fall | What::Walk | What::Dance => w.sit(t, 5.0),
                _ => {}
            }
        }
        match w.what {
            What::Wait if self.slide.x > 0.97 => {
                w.d = (w.luck() - 0.5) * 160.0;
                (w.what, w.from, w.face) = (What::Fall, t, if w.d > 0.0 { -1.0 } else { 1.0 });
                w.y = Glide::at(self.floor(self.along(w.d), now));
                if let Some(p) = &mut w.pet {
                    p.look(t, 0.0, 1.4);
                    p.wiggle(t, 5);
                }
            }
            What::Fall if t - w.from >= DOWN as f64 => {
                w.sit(t, 1.8);
                (w.land, w.squash.v) = (t, 620.0);
                self.shake(w.x, 26.0, 0.8, (0.0, -30.0));
            }
            What::Walk if w.duck.x < 0.02 => {
                let (far, way) = ((w.to - w.d).abs(), if w.to < w.d { -1.0 } else { 1.0 });
                // сначала разворот, потом шаги
                let turns = w.face != way;
                w.face = if way > w.face { (w.face + dt * 6.5).min(way) } else { (w.face - dt * 6.5).max(way) };
                let top = if w.touch || turns { 0.0 } else { want(far, if w.busy { RUN } else { STEP }) };
                w.speed = haste(w.speed, top, dt);
                let by = (w.speed * dt).min(far);
                let was = w.paces;
                w.paces += by / (PACES.0 + (PACES.1 - PACES.0) * w.run.x);
                w.d += by * way;
                if w.paces.floor() > was.floor() && w.y.x > self.tall - 72.0 {
                    self.tread(w.x);
                }
                if far - by < 0.2 || w.touch && w.speed < 2.0 {
                    let long = if w.touch { 3.0 } else if w.music { 4.0 + w.luck() * 6.0 } else { 15.0 + w.luck() * 45.0 };
                    w.squash.v = 90.0;
                    w.tired = t + 8.0;
                    w.sit(t, long);
                }
            }
            What::Walk => w.speed = 0.0,
            _ => {}
        }
        let sits = matches!(w.what, What::Sit | What::Sleep) || w.what == What::Dance && t >= w.till;
        if sits && t >= w.till && w.duck.x < 0.02 {
            self.decide(w, t);
        }
        // остановился: качка затихает сама
        moves |= w.gait.go((w.speed / STEP).min(1.0), dt, 14.0) | w.run.go(((w.speed - STEP) / (RUN - STEP)).clamp(0.0, 1.0), dt, 9.0);
        let edge = (self.width0 / 2.0 - HALF).max(0.0);
        w.d = w.d.clamp(-edge, edge);
        w.x = self.along(w.d);
        // стоит на панели или на значке: значок поднимается под ним, и тонуть в нём нельзя
        let floor = self.floor(w.x, now);
        if w.y.x == 0.0 || calm {
            w.y = Glide::at(floor);
        }
        let was = w.y.x;
        moves |= w.y.go(floor, dt, 30.0);
        if w.y.x > floor + 1.5 {
            w.y = Glide { x: floor + 1.5, v: if dt > 0.0 { ((floor + 1.5 - was) / dt).clamp(-150.0, 0.0) } else { 0.0 } };
        }
        w.touch = self.over && self.up && self.open().is_none_or(|p| p == Pop::Peek) && self.drag.as_ref().is_none_or(|d| !d.moved) && w.coat().is_some_and(|a| a.has(self.at.0, self.at.1));
        moves |= w.squash.go(dt, (430.0, 17.0));
        moves |= w.swing.go((w.what == What::Dance) as u8 as f32, dt, 7.0) | w.dream.go((w.what == What::Sleep) as u8 as f32, dt, 5.0);
        // подпись значка держит над головой: сама она закрыла бы ему лицо
        let tip = &self.tip;
        let near = (w.x - self.tip_at(tip.w) - tip.w / 2.0).abs() < tip.w / 2.0 + HALF && w.duck.x < 0.5 && w.what != What::Fall;
        let high = if near && !tip.text.is_empty() { (tip.y - w.y.x + TALL + 4.0).max(0.0) } else { 0.0 };
        if calm || tip.k.x < 0.1 {
            w.raise = Glide::at(high);
        }
        moves |= w.raise.go(high, dt, 24.0) && tip.k.x > 0.01;
        moves |= matches!(w.what, What::Fall | What::Dance) || w.what == What::Walk && w.duck.x < 0.02;
        moves |= t - w.land < FOLD as f64;
        self.eyes(w, t);
        if let Some(p) = &mut w.pet {
            let busy = p.busy(t);
            w.slight = busy && p.slight(t);
            moves |= busy && !w.slight;
        }
        moves
    }

    /// Сидит: моргает, поглядывает по сторонам, а курсор на панели провожает взглядом.
    fn eyes(&self, w: &mut Walk, t: f64) {
        if w.what != What::Sit || self.calm {
            return;
        }
        let (luck, side) = (w.luck(), w.luck());
        let Some(p) = &mut w.pet else { return };
        if self.over && self.at.0 >= 0.0 {
            let part = |v: f32| (v * 6.0).round() / 6.0;
            let (dx, dy) = ((self.at.0 - w.x) / 60.0, (self.at.1 - w.y.x + 12.0) / 40.0);
            p.look(t, part(dx.clamp(-1.0, 1.0)) * -2.0 * w.face, part(dy.clamp(-0.6, 1.0)) * 1.4);
            w.glance = t;
        } else if w.glance != 0.0 && t >= w.glance {
            p.look(t, 0.0, 0.0);
            w.glance = 0.0;
        }
        if t >= w.wink {
            p.blink(t, if luck < 0.25 { 2 } else { 1 });
            if luck > 0.6 && w.glance == 0.0 {
                p.look(t, if side < 0.5 { -1.8 } else { 1.8 }, 0.0);
                w.glance = t + 0.9;
            }
            w.wink = t + 4.0 + side as f64 * 6.0;
        }
    }

    /// Когда питомцу снова понадобится кадр, если сейчас он неподвижен.
    pub(super) fn walk_next(&self) -> Option<Instant> {
        let w = &self.walk;
        let p = w.pet.as_ref().filter(|_| w.last.is_some() && self.on_view() && w.duck.x < 0.02)?;
        if !matches!(w.what, What::Sit | What::Sleep) {
            return None;
        }
        let mut all = vec![w.till];
        if w.what == What::Sit && !self.calm {
            all.push(w.wink);
        }
        // отвести взгляд и убрать улыбку. То, что было к прошлому кадру, уже нарисовано: иначе кадры шли бы без конца
        let last = w.last.map_or(0.0, |l| self.secs(l));
        all.extend([w.glance, p.joy].into_iter().filter(|g| *g > last));
        all.into_iter().reduce(f64::min).map(|t| self.zero + Duration::from_secs_f64(t.max(0.0) + 0.001))
    }

    /// Время пришло. Спящему кадр не нужен: только смотрим, не пора ли вставать.
    pub(super) fn walk_due(&mut self, now: Instant) {
        if self.live || self.walk_next().is_none_or(|n| now < n) {
            return;
        }
        let t = self.secs(now);
        if self.walk.what == What::Sleep && self.sleepy(&self.walk, t) {
            self.walk.till = t + 20.0;
        } else {
            self.live = true;
        }
    }

    /// Питомец и его зонтик. Рисуется после панели и до подписей и карточек: их он не закрывает.
    pub(super) fn walker(&mut self, p: &mut Paint, now: Instant) {
        let (t, slide, blue) = (self.secs(now), self.slide.x, self.blue);
        let w = &mut self.walk;
        let Some(pet) = w.pet.as_mut().filter(|_| w.what != What::Wait) else { return };
        let (mut x, y) = (w.x, w.y.x);
        // выезжает вместе с панелью из-за её края
        let duck = w.duck.x.max((1.0 - slide) * 1.15).clamp(0.0, 1.0);
        if duck > 0.99 {
            return;
        }
        let (k, run) = (w.gait.x.clamp(0.0, 1.0), w.run.x.clamp(0.0, 1.0));
        let step = (w.paces * std::f32::consts::PI).sin();
        let beat = (t / BEAT * std::f64::consts::PI).sin() as f32 * w.swing.x;
        let mut high = step.abs() * (2.4 + 3.4 * run) * k + beat.abs() * 3.0;
        let mut tilt = step * (5.5 - 1.5 * run) * k + run * 7.0 * w.face + beat * 7.0;
        // разворот: сжимается до полоски и раскрывается отражённым, чуть подпрыгнув
        let face = (w.face * std::f32::consts::FRAC_PI_2).sin();
        high += (1.0 - face * face) * 3.5;
        let sit = w.squash.x / 100.0 + 0.06 * (1.0 - step.abs()) * k;
        let (mut open, mut seen) = (0.0, 1.0);
        if w.what == What::Fall {
            let s = (t - w.from) as f32;
            let left = (1.0 - s / DOWN).clamp(0.0, 1.0);
            high = SKY * left;
            x += (s * 3.0).sin() * 10.0 * left.sqrt();
            tilt = (s * 3.0).cos() * 7.0 * left.sqrt();
            (open, seen) = (ease((s / 0.35).min(1.0)), (s / 0.25).min(1.0));
        }
        let fold = ((t - w.land) as f32 / FOLD).clamp(0.0, 1.0);
        if duck > 0.001 {
            p.clip(r(x - 90.0, y - 300.0, 180.0, 300.0));
        }
        let was = p.alpha;
        p.alpha = was * seen;
        p.push((x, y), (1.0, 1.0), (0.0, duck * (TALL + 6.0) - high));
        p.spin((x, y - TALL / 2.0), tilt);
        if open > 0.0 || fold < 1.0 {
            // сложился: стал узким, поднялся и растаял
            let (wide, up, dim) = if open > 0.0 { (0.3 + 0.7 * open, 0.0, open) } else { (1.0 - 0.8 * ease(fold), 12.0 * fold, 1.0 - fold) };
            p.alpha = was * seen * dim;
            p.push((x, y - 42.0), (wide, 1.0), (0.0, -up));
            p.push((0.0, 0.0), (1.0, 1.0), (x - 26.0, y - 71.0));
            p.line((26.0, 4.0), (26.0, 50.0), 0xe9ecf5ff, 1.8);
            for (shape, c) in [
                ("M2 25C2 12 12 4 26 4C40 4 50 12 50 25C46.500 21.500 41.500 21.500 38 25C34.500 21.500 29.500 21.500 26 25C22.500 21.500 17.500 21.500 14 25C10.500 21.500 5.500 21.500 2 25Z", blue),
                ("M26 4C19 8 14.500 15 14 25C17.500 21.500 22.500 21.500 26 25C29.500 21.500 34.500 21.500 38 25C37.500 15 33 8 26 4Z", 0xffffffd9),
                ("O26 3.500 1.700", 0xe9ecf5ff),
            ] {
                p.figure(shape, c);
            }
            p.pop();
            p.pop();
            p.alpha = was * seen;
        }
        p.push((x, y), (-if face.abs() < 0.08 { 0.08f32.copysign(face) } else { face } * (1.0 + 0.6 * sit), 1.0 - sit), (0.0, 0.0));
        pet.draw(p, t, x, y - FEET);
        p.pop();
        p.pop();
        p.pop();
        p.alpha = was;
        if duck > 0.001 {
            p.unclip();
        }
        if w.dream.x > 0.01 && duck < 0.5 {
            for (n, size) in [100, 130, 165].into_iter().enumerate() {
                let (n, k) = (n as f32, (w.dream.x * 3.0 - n as f32).clamp(0.0, 1.0));
                p.alpha = was * k * (1.0 - 0.15 * n);
                let a = r(x + 13.0 + 8.0 * n, y - 41.0 - 11.5 * n - 4.0 * k, 24.0, 20.0);
                let s = TEXT.size(size).bold();
                p.text("z", s, r(a.x + 0.8, a.y + 1.0, a.w, a.h), 0x000000b0);
                p.text("z", s, a, 0xffffffff);
            }
            p.alpha = was;
        }
    }

    /// На сколько поднять подпись значка, чтобы она не легла на питомца.
    pub(super) fn walk_raise(&self) -> f32 {
        if self.walk.pet.is_some() { self.walk.raise.x } else { 0.0 }
    }

    #[cfg(debug_assertions)]
    pub(super) fn walk_report(&self) -> Value {
        let w = &self.walk;
        let Some(p) = &w.pet else { return json!({"on": w.on, "what": Value::Null}) };
        let t = self.secs(Instant::now());
        json!({"on": w.on, "what": format!("{:?}", w.what), "x": w.x, "y": w.y.x, "floor": self.floor(w.x, Instant::now()), "d": w.d, "to": w.to, "speed": w.speed, "face": w.face, "duck": w.duck.x, "raise": w.raise.x, "touch": w.touch, "slight": w.slight,
            "busy": w.busy, "music": w.music, "left": w.till - t, "pace": w.pace, "coat": self.walk_grip().map(|a| [a.x, a.y, a.w, a.h]), "area": self.walk_area(), "pet": p.report(t)})
    }

    /// Для проверок: заняться этим сейчас.
    #[cfg(debug_assertions)]
    pub(super) fn walk_test(&mut self, v: &Value) {
        let t = self.secs(Instant::now());
        if let Some(n) = v["alone"].as_u64() {
            self.walk.alone = n as u32;
        }
        if let Some(d) = v["at"].as_f64() {
            (self.walk.d, self.walk.y) = (d as f32, Glide::at(0.0));
        }
        let long = v["secs"].as_f64().unwrap_or(30.0);
        match v["what"].as_str().unwrap_or("") {
            "go" => {
                self.walk.wake(t);
                (self.walk.what, self.walk.from, self.walk.to) = (What::Walk, t, v["to"].as_f64().unwrap_or(0.0) as f32);
                self.walk.pet.iter_mut().for_each(|p| p.look(t, -1.6, 0.0));
            }
            "sit" => {
                self.walk.wake(t);
                self.walk.sit(t, long as f32);
                (self.walk.wink, self.walk.tired) = (t + v["wink"].as_f64().unwrap_or(long), t + long);
            }
            // прежнее дело уже кончилось
            "now" => (self.walk.till, self.walk.tired) = (t, t),
            _ => {}
        }
        self.live = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours() {
        assert!([23, 0, 3, 6].iter().all(|h| night(*h)) && [7, 12, 22].iter().all(|h| !night(*h)));
    }

    #[test]
    fn moods() {
        use super::super::window::felt;
        let sys = |cpu: u32| json!({"t": "sys", "cpu": cpu});
        // занятым считает с запасом, музыка и нагрузка друг другу не мешают, чужие сообщения ничего не меняют
        assert_eq!([felt(0, &sys(60)), felt(0, &sys(70)), felt(1, &sys(60)), felt(1, &sys(30))], [0, 1, 1, 0]);
        let song = |on: bool| json!({"t": "media", "playing": on, "title": "Песня"});
        assert_eq!([felt(1, &song(true)), felt(3, &song(false)), felt(3, &sys(10)), felt(3, &json!({"t": "vol"}))], [3, 1, 2, 3]);
    }

    #[test]
    fn ways() {
        // у края идёт от края, посередине как повезёт, и никогда не выходит за панель
        assert!(aim(-480.0, 500.0, 200.0, 0.9) > -480.0 && aim(480.0, 500.0, 200.0, 0.1) < 480.0);
        assert_eq!((aim(0.0, 500.0, 200.0, 0.1), aim(0.0, 500.0, 200.0, 0.9)), (200.0, -200.0));
        assert_eq!(aim(300.0, 500.0, 900.0, 0.1), 500.0);
        assert_eq!(aim(0.0, -5.0, 100.0, 0.1), 0.0, "панели ещё нет");
    }

    #[test]
    fn brakes() {
        // издалека полным ходом, перед местом медленнее, но доходит
        assert_eq!(want(300.0, STEP), STEP);
        assert!(want(2.0, STEP) < STEP && want(0.0, STEP) >= 3.0);
        let (mut d, mut v, mut n) = (0.0f32, 0.0f32, 0);
        while 200.0 - d > 0.2 {
            v = haste(v, want(200.0 - d, RUN), 1.0 / 60.0);
            d += (v / 60.0).min(200.0 - d);
            n += 1;
            assert!(n < 600, "застрял в {d}");
        }
        assert!(v < 20.0, "остановился не рывком: {v}");
    }

    #[test]
    fn holds() {
        // на самом значке стоит полностью, далеко от него не держит, между соседями почти не проваливается
        assert_eq!((hold(0.0, 22.0), hold(60.0, 22.0)), (1.0, 0.0));
        assert!(hold(22.0 + 8.0, 22.0) > 0.7);
        let mut was = hold(60.0, 22.0);
        for n in 0..600 {
            let now = hold(60.0 - n as f32 / 10.0, 22.0);
            assert!(now >= was && now - was < 0.02, "ступенька в {n}");
            was = now;
        }
    }
}
