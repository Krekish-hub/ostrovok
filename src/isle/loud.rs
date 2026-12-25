//! Громкость и яркость: плашки, строки в «Обзоре», колесо и средняя кнопка над островком.
use super::ui::{Key, Kind, Part};
use super::*;
use crate::paint::{r, R, S, TEXT};

const CONE: &str = "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z";
const OFF: &str = "m16 9.5 5 5M21 9.5l-5 5";
const NEAR: &str = "M15.5 9.2a4 4 0 0 1 0 5.6";
const FAR: &str = "M18.2 6.5a8 8 0 0 1 0 11";
const MIXER: &str = "M6 4v9M6 17.500V20M12 4v3M12 11.500V20M18 4v9M18 17.500V20O6 15.250 2.250O12 9.250 2.250O18 15.250 2.250";
const RAYS: &str = "M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6 7 7M17 17l1.4 1.4M18.4 5.6 17 7M7 17l-1.4 1.4";

const NUM: S = TEXT.bold().num().show();

#[derive(Default)]
pub struct Loud {
    pub vol: f32,
    pub mute: bool,
    /// None: яркостью этого экрана управлять нельзя.
    pub bright: Option<f32>,
    /// Ползунок держат: ответы Windows запаздывают, и он прыгал бы назад.
    held: bool,
    /// Колесо: до какого времени крутят, когда был последний щелчок, накопленные доли.
    until: f64,
    last: f64,
    turned: f32,
    /// Что Windows прислала, пока крутили.
    late: [Option<Value>; 2],
}

impl Isle {
    fn volume(&mut self, v: f32) {
        (self.loud.vol, self.loud.mute) = (v, false);
        self.ask(json!({"t": "volume", "v": v}));
        self.live = true;
    }

    fn shine(&mut self, v: f32) {
        self.loud.bright = Some(v);
        self.ask(json!({"t": "bright", "v": v}));
        self.live = true;
    }

    pub(super) fn loud_heard(&mut self, v: &Value) {
        let (sun, quiet) = (v["t"] == "bright", v["quiet"] == true);
        if self.now < self.loud.until {
            self.loud.late[sun as usize] = Some(v.clone());
            return;
        }
        if self.loud.held {
            return;
        }
        let new = v["v"].as_f64().map(|v| v as f32);
        if sun {
            let show = self.loud.bright.is_some() && new.is_some() && !quiet && new != self.loud.bright;
            let moved = self.loud.bright.is_some() != new.is_some();
            self.loud.bright = new;
            if moved {
                self.go();
            }
            if show && !self.open && self.pop != Some(Scene::Note) {
                self.popup(Scene::Bright, 1.5);
            }
        } else {
            (self.loud.vol, self.loud.mute) = (new.unwrap_or(0.0), v["mute"] == true);
            if !quiet && !self.open && self.pop != Some(Scene::Note) {
                self.popup(Scene::Vol, 1.5);
            }
        }
        self.live = true;
    }

    pub(super) fn loud_click(&mut self, k: Key) {
        match k.1 {
            "mixer" => return self.show(Tab::Loud),
            "one" => return self.mixer_click(k.2),
            _ => {}
        }
        self.loud.mute = !self.loud.mute;
        self.ask(json!({"t": "mute", "on": self.loud.mute}));
    }

    pub(super) fn loud_slid(&mut self, k: Key, x: f32, done: bool) {
        if k.1 == "app" {
            return self.mixer_slid(k.2, x, done);
        }
        self.loud.held = !done;
        let v = (x * 100.0).round();
        if !done {
            if k.1 == "bright" && self.loud.bright != Some(v) {
                self.shine(v);
            } else if k.1 == "vol" && (v != self.loud.vol || self.loud.mute) {
                self.volume(v);
            }
        }
        // плашка не уходит из-под руки
        if let Some(s @ (Scene::Vol | Scene::Bright)) = self.pop {
            self.popup(s, 1.5);
        }
    }

    /// Крутят: `d` в долях щелчка (120), вверх больше нуля.
    pub(super) fn wheel(&mut self, d: f32, ctrl: bool) {
        let at = self.point();
        if let Some((_, k, _)) = self.ui.at(at, true).filter(|_| !ctrl) {
            return self.scrolled(k, d);
        }
        if d == 0.0 || self.loud.held {
            return;
        }
        // щелчок колеса это 2 %, при быстрой прокрутке 4 %; тачпад присылает мелкие доли, копим их
        let gone = self.now - self.loud.last;
        let quick = if d.abs() >= 120.0 && gone < 0.045 { 2.0 } else { 1.0 };
        if gone > 0.4 || self.loud.turned * d < 0.0 {
            self.loud.turned = 0.0;
        }
        self.loud.last = self.now;
        self.loud.turned += d / 60.0 * quick;
        let step = self.loud.turned.trunc();
        if step == 0.0 {
            return;
        }
        self.loud.turned -= step;
        self.loud.until = self.now + 0.35;
        self.later(Due::Wheel, 0.351);
        let over = self.ui.at(at, false).is_some_and(|h| h.1 .1 == "bright") || self.ui.hits.iter().any(|h| h.1 .1 == "bright" && (at.1 - h.0.y - 11.0).abs() < 14.0);
        let sun = self.loud.bright.is_some() && (self.pop == Some(Scene::Bright) || over);
        let was = if sun { self.loud.bright.unwrap_or(0.0) } else { self.loud.vol };
        let v = (was + step).clamp(0.0, 100.0);
        if v == was {
            self.stretch();
        } else if sun {
            self.shine(v);
        } else if !self.loud.mute || step > 0.0 {
            self.volume(v);
        }
        if !self.open && self.pop != Some(Scene::Note) {
            self.popup(if sun { Scene::Bright } else { Scene::Vol }, 1.5);
        }
    }

    /// Колесо остановилось: применяем последнее, что прислала Windows.
    pub(super) fn wheel_over(&mut self) {
        for v in std::mem::take(&mut self.loud.late).into_iter().flatten() {
            let mut v = v;
            v["quiet"] = json!(true);
            self.loud_heard(&v);
        }
    }

    /// Дальше некуда: островок слегка тянется и возвращается.
    fn stretch(&mut self) {
        if !self.still && self.w.v == 0.0 && self.w.x == self.w.to {
            self.w.v = 170.0;
            self.live = true;
        }
    }

    /// Динамик 18 на 18 с серединой в точке.
    fn speaker(&mut self, p: &mut Paint, (x, y): (f32, f32), c: C) {
        let a = r(x - 9.0, y - 9.0, 18.0, 18.0);
        p.push((0.0, 0.0), (0.75, 0.75), (a.x, a.y));
        p.figure(CONE, c);
        p.pop();
        p.icon(CONE, a, c, 1.8);
        if self.loud.mute || self.loud.vol == 0.0 {
            return p.icon(OFF, a, c, 1.8);
        }
        p.icon(NEAR, a, c, 1.8);
        if self.loud.vol > 50.0 {
            p.icon(FAR, a, c, 1.8);
        }
    }

    fn sun(&mut self, p: &mut Paint, (x, y): (f32, f32), c: C) {
        let a = r(x - 9.0, y - 9.0, 18.0, 18.0);
        p.icon("O12 12 3.8", a, c, 1.8);
        p.push((0.0, 0.0), (0.75, 0.75), (a.x, a.y));
        p.figure("O12 12 3.8", c);
        p.pop();
        p.icon(RAYS, a, c, 1.8);
    }

    fn bar(&mut self, p: &mut Paint, key: Key, a: R) {
        let sun = key.1 == "bright";
        let v = if sun { self.loud.bright.unwrap_or(0.0) } else { self.loud.vol } / 100.0;
        let c = if !sun && self.loud.mute { ui::fade(INK, 0.35) } else { INK };
        self.slider(p, key, a, v, c);
    }

    /// Плашка громкости или яркости. `a`: место вида 260 на 40.
    pub(super) fn loud_pop(&mut self, p: &mut Paint, a: R, sun: bool) {
        let y = a.y + a.h / 2.0;
        if sun { self.sun(p, (a.x + 25.0, y), INK) } else { self.speaker(p, (a.x + 25.0, y), INK) }
        let key = Key(Part::Loud, if sun { "bright" } else { "vol" }, 0);
        self.bar(p, key, r(a.x + 46.0, y - 11.0, a.w - 100.0, 22.0));
        self.amount(p, a.right() - 16.0, y, sun);
    }

    fn amount(&mut self, p: &mut Paint, right: f32, y: f32, sun: bool) {
        let v = if sun { self.loud.bright.unwrap_or(0.0) } else { self.loud.vol };
        p.text(&format!("{v:.0}"), NUM.right(), r(right - 40.0, y - 10.0 - draw::lift(NUM), 40.0, 20.0), INK);
    }

    /// Строка громкости в «Обзоре»: `a` на всю ширину страницы, высотой 22. Слева кнопка «без звука».
    pub(super) fn vol_row(&mut self, p: &mut Paint, a: R) {
        let a = R { w: a.w - self.clip_room(), ..a };
        let (key, y) = (Key(Part::Loud, "mute", 0), a.y + 11.0);
        self.ui.hit(r(a.x - 4.0, y - 14.0, 28.0, 28.0), key, Kind::Push);
        let over = self.ui.over == Some(key);
        // строка стоит не на целой точке: полоса и значок иначе были бы мутными
        let top = p.snap(a.y.round());
        self.speaker(p, (a.x + 10.0, top + 11.0), if over { INK } else { DIM });
        self.bar(p, Key(Part::Loud, "vol", 1), r(a.x + 32.0, top, a.w - 96.0, 22.0));
        self.amount(p, a.right() - 26.0, y, false);
        // отсюда к громкости каждой программы
        self.round(p, Key(Part::Loud, "mixer", 0), r(a.right() - 22.0, top - 1.0, 24.0, 24.0), MIXER, 16.0, 1.9, DIM);
    }

    /// Тот же динамик кнопкой: без звука и обратно.
    pub(super) fn speaker_button(&mut self, p: &mut Paint, a: R) {
        let key = Key(Part::Loud, "mute", 1);
        self.ui.hit(a, key, Kind::Push);
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.9));
        p.push(a.mid(), (k, k), (0.0, 0.0));
        p.fill(a, a.h / 2.0, crate::paint::mix(FILL, 0xffffff2e, hot));
        self.speaker(p, a.mid(), INK);
        p.pop();
    }

    /// Такая же строка яркости.
    pub(super) fn sun_row(&mut self, p: &mut Paint, a: R) {
        let a = R { w: a.w - self.clip_room(), ..a };
        let (y, top) = (a.y + 11.0, p.snap(a.y.round()));
        self.sun(p, (a.x + 10.0, top + 11.0), DIM);
        self.bar(p, Key(Part::Loud, "bright", 1), r(a.x + 32.0, top, a.w - 96.0, 22.0));
        self.amount(p, a.right() - 26.0, y, true);
    }
}
