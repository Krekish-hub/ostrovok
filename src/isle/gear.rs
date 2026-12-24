//! Плашка устройства: на что переключился звук и как дела у мыши.
use super::pops::{keys, lines};
use super::*;
use crate::paint::{r, R, TEXT};

const PHONES: [&str; 2] = ["M4 17v-4a8 8 0 0 1 16 0v4", "M4 14.5h2A1.5 1.5 0 0 1 7.5 16v3A1.5 1.5 0 0 1 6 20.5H5.5A1.5 1.5 0 0 1 4 19zM20 14.5h-2a1.5 1.5 0 0 0-1.5 1.5v3a1.5 1.5 0 0 0 1.5 1.5h.5A1.5 1.5 0 0 0 20 19z"];
const SCREEN: [&str; 2] = ["M5.5 4.5h13A2 2 0 0 1 20.5 6.5v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2z", "M12 16.5v3.5M8.5 20h7"];
const SPEAKER: [&str; 2] = ["M8 3.5h8A1.5 1.5 0 0 1 17.5 5v14a1.5 1.5 0 0 1-1.5 1.5H8A1.5 1.5 0 0 1 6.5 19V5A1.5 1.5 0 0 1 8 3.5z", "M12 11a3 3 0 1 1 0 6 3 3 0 0 1 0-6zM12 7v.01"];
const MOUSE: &str = "M12 3a6 6 0 0 1 6 6v6a6 6 0 0 1-12 0V9a6 6 0 0 1 6-6z";
const WHEEL: &str = "M12 7v3";
const BOLT: &str = "M13.2 7.5 8.8 13.6h2.7L10.8 18.5l4.4-6.1h-2.7z";
/// Заряд с волной сверху: она повторяется через 12.
const SURF: &str = "M-6 3c2-1.133 4-1.133 6 0c2 1.133 4 1.133 6 0c2-1.133 4-1.133 6 0c2 1.133 4 1.133 6 0c2-1.133 4-1.133 6 0c2 1.133 4 1.133 6 0v20H-6z";

const SHIVER: [(f32, f32); 6] = [(0.0, 0.0), (0.2, -9.0), (0.4, 9.0), (0.6, -9.0), (0.8, 9.0), (1.0, 0.0)];

/// Клетка, в которой нарисованы значки.
const CELL: R = r(0.0, 0.0, 24.0, 24.0);

#[derive(Clone, Copy)]
enum Pic {
    Thing([&'static str; 2]),
    /// Мышь: заряд и на зарядке ли она.
    Mouse(f32, bool),
}

pub struct Gear {
    pic: Pic,
    /// Когда сменился значок: его движения начинаются заново.
    at: f64,
    name: String,
    sub: String,
    /// Заряд в кольце, если он известен.
    batt: Option<f32>,
    ring: Tw,
    tone: C,
    /// Заряжалась ли мышь в прошлый раз. None: ещё не знаем, при запуске о зарядке не сообщаем.
    cable: Option<bool>,
}

impl Default for Gear {
    fn default() -> Gear {
        Gear { pic: Pic::Thing(SPEAKER), at: 0.0, name: String::new(), sub: String::new(), batt: None, ring: Tw::at(0.0), tone: GOOD, cable: None }
    }
}

impl Isle {
    /// Звук переключился на другое устройство.
    pub(super) fn plugged(&mut self, v: &Value) {
        if self.open || matches!(self.pop, Some(Note | Done)) {
            return;
        }
        let (pic, sub) = match v["kind"].as_str() {
            Some("phones") => (PHONES, if v["fresh"] == true { "Наушники подключены" } else { "Звук в наушниках" }),
            Some("screen") => (SCREEN, "Звук идёт через монитор"),
            _ => (SPEAKER, "Звук идёт сюда"),
        };
        self.gear_show(Pic::Thing(pic), v["name"].as_str().unwrap_or(""), sub, 3.8);
        self.fill_ring(v["batt"].as_f64(), None);
    }

    /// Наушники сообщили заряд чуть позже, чем подключились.
    pub(super) fn charged(&mut self, v: &Value) {
        if self.pop == Some(Device) && matches!(self.pops.gear.pic, Pic::Thing(_)) {
            self.popup(Device, 2.6);
            self.fill_ring(v["batt"].as_f64(), None);
        }
    }

    /// Предупреждаем ниже 30 % и ещё раз на 15 %; сколько уже сказали, помним и после перезапуска.
    pub(super) fn moused(&mut self, m: &Value) {
        let Some(v) = m["v"].as_f64() else { return };
        // `busy` считаем один раз: первая плашка сама занимает островок
        let (busy, on) = (self.engaged(), m["charging"] == true);
        let was = self.pops.gear.cable.replace(on);
        if on && was == Some(false) && !busy {
            self.mouse_show(v as f32, true, "Мышь заряжается", if v >= 100.0 { "Полностью заряжена" } else { "Заряд пошёл" }, 4.6);
        }
        let told = self.pref("mouseTold").as_f64().unwrap_or(100.0);
        if on || v >= 35.0 {
            if told != 100.0 {
                self.store("mouseTold", json!(100));
            }
            return;
        }
        let step = if v <= 15.0 { 15 } else if v < 30.0 { 30 } else { 100 };
        if step as f64 >= told || busy {
            return;
        }
        self.store("mouseTold", json!(step));
        self.mouse_show(v as f32, false, if v <= 15.0 { "Мышь почти села" } else { "Мышь садится" }, "Пора поставить на зарядку", 6.0);
    }

    fn mouse_show(&mut self, v: f32, good: bool, name: &str, sub: &str, long: f64) {
        self.gear_show(Pic::Mouse(v, good), name, sub, long);
        self.fill_ring(Some(v as f64), Some(self.gear_tone()));
    }

    fn gear_show(&mut self, pic: Pic, name: &str, sub: &str, long: f64) {
        let g = &mut self.pops.gear;
        (g.pic, g.at, g.name, g.sub) = (pic, self.now, name.into(), sub.into());
        self.popup(Device, long);
    }

    /// Кольцо заполняется на глазах.
    fn fill_ring(&mut self, batt: Option<f64>, c: Option<C>) {
        let g = &mut self.pops.gear;
        g.batt = batt.map(|b| b as f32);
        let Some(b) = g.batt else { return };
        g.tone = c.unwrap_or(if b <= 20.0 { WARN } else { GOOD });
        g.ring = Tw::at(if self.still { b } else { 0.0 });
        g.ring.go(self.now, b, 0.7, 0.03, OUT);
        self.live = true;
    }

    /// Цвет волн и заряда.
    fn gear_tone(&self) -> C {
        match self.pops.gear.pic {
            Pic::Thing(_) => self.look.shelf,
            Pic::Mouse(_, true) => GOOD,
            Pic::Mouse(v, _) => tone("mouse", v),
        }
    }

    /// Цвет света под плашкой устройства.
    pub(super) fn device_glow(&self) -> C {
        match self.pops.gear.pic {
            Pic::Thing(_) => 0x6ea8ff26,
            Pic::Mouse(_, true) => 0x3ddc7530,
            Pic::Mouse(..) => 0xffa63038,
        }
    }

    /// Сколько секунд идут движения значка.
    fn gear_went(&self) -> f32 {
        self.been(Device).min(if self.still { 99.0 } else { (self.now - self.pops.gear.at) as f32 })
    }

    pub(super) fn gear_moves(&self) -> bool {
        let long = if matches!(self.pops.gear.pic, Pic::Mouse(..)) { 4.5 } else { 2.9 };
        self.gear_went() < long || self.pops.gear.ring.busy(self.now)
    }

    pub(super) fn device_view(&mut self, p: &mut Paint, a: R) {
        let (t, c, y, was) = (self.gear_went(), self.gear_tone(), a.y + a.h / 2.0, p.alpha);
        let mid = (a.x + 34.0, y);
        // значок садится сверху
        let k = bend([0.3, 1.5, 0.4, 1.0], (t - 0.1) / 0.75);
        let size = 0.7 + 0.3 * k;
        let part = bend(EASE_OUT, (t - 0.12) / 0.7);
        p.alpha = was * k.min(1.0);
        p.push(mid, (size, size), (0.0, -22.0 * (1.0 - k)));
        match self.pops.gear.pic {
            Pic::Thing(all) => all.into_iter().for_each(|d| p.trace(d, r(mid.0 - 14.0, y - 14.0, 28.0, 28.0), INK, 1.8, part)),
            Pic::Mouse(v, good) => {
                let shiver = (t - 2.1) / 0.5;
                let turn = if !good && v <= 15.0 && (0.0..3.0).contains(&shiver) { keys(shiver.fract(), &SHIVER) } else { 0.0 };
                p.spin(mid, turn);
                p.push((0.0, 0.0), (32.0 / 24.0, 32.0 / 24.0), (mid.0 - 16.0, y - 16.0));
                mouse(p, t, v, good, c, part);
                p.pop();
                p.pop();
            }
        }
        p.pop();
        // две волны, каждая дважды
        for wait in [0.45, 0.7] {
            let k = (t - wait) / 1.1;
            if (0.0..2.0).contains(&k) {
                let k = bend(EASE_OUT, k.fract());
                p.alpha = was * 0.8 * (1.0 - k);
                p.push(mid, (0.75 + 0.7 * k, 0.75 + 0.7 * k), (0.0, 0.0));
                p.border(r(mid.0 - 20.0, y - 20.0, 40.0, 40.0), 20.0, 1.0, c);
                p.pop();
            }
        }
        p.alpha = was;
        let mut right = a.right() - 16.0;
        let g = &self.pops.gear;
        if let Some(b) = g.batt {
            let (part, tone) = (g.ring.x(self.now) / 100.0, g.tone);
            self.dial(p, (right - 19.0, y), 38.0, 3.2, part, tone, &b.to_string(), 120);
            right -= 51.0;
        }
        let g = &self.pops.gear;
        lines(p, (a.x + 67.0, y), right - a.x - 67.0, &[(&g.name, TEXT.size(150).bold(), INK), (&g.sub, TEXT, DIM)]);
    }

    #[cfg(debug_assertions)]
    pub(super) fn gear_report(&self) -> Value {
        let g = &self.pops.gear;
        json!({"name": g.name, "sub": g.sub, "batt": g.batt, "ring": g.ring.x(self.now), "tone": format!("{:08x}", g.tone), "mouse": matches!(g.pic, Pic::Mouse(..))})
    }
}

/// Мышь, в которую налит заряд, в клетке 24 на 24.
fn mouse(p: &mut Paint, t: f32, v: f32, good: bool, c: C, part: f32) {
    // на зарядке наливается снизу, севшая вытекает до своего уровня; `low`: насколько ниже края заряд
    let (from, low) = (if good { 19.0 } else { -1.0 }, 18.0 * (1.0 - v / 100.0));
    let low = from + (low - from) * bend([0.5, 0.0, 0.2, 1.0], (t - 0.55) / 1.5);
    let by = if t < 4.5 { t / 0.9 % 1.0 * -12.0 } else { 0.0 };
    p.inside(MOUSE, |p| {
        p.push((0.0, 0.0), (1.0, 1.0), (by, low));
        p.figure(SURF, ui::fade(c, 0.85));
        p.pop();
    });
    p.trace(MOUSE, CELL, INK, 1.8, part);
    if !good {
        return p.trace(WHEEL, CELL, INK, 1.8, part);
    }
    let k = bend([0.3, 1.7, 0.4, 1.0], (t - 1.5) / 0.6);
    if k > 0.0 {
        let was = p.alpha;
        p.alpha = was * k.min(1.0);
        p.push((12.0, 13.0), (k, k), (0.0, 0.0));
        p.spin((12.0, 13.0), -25.0 * (1.0 - k));
        p.icon(BOLT, CELL, 0x000000ff, 1.2);
        p.figure(BOLT, 0xffffffff);
        p.pop();
        p.pop();
        p.alpha = was;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    #[test]
    fn mice() {
        let mut i = isle(json!({}));
        let mut say = |v: Value, on: bool| {
            i.unpop();
            i.heard(&json!({"t": "mouse", "v": v, "charging": on}));
            (i.pop.map(|_| i.pops.gear.name.clone()).unwrap_or_default(), i.pref("mouseTold").as_f64())
        };
        assert_eq!(say(json!(80), true), ("".into(), None), "при запуске о зарядке не сообщаем");
        assert_eq!(say(json!(33), false), ("".into(), None));
        assert_eq!(say(json!(29), false), ("Мышь садится".into(), Some(30.0)));
        assert_eq!(say(json!(16), false), ("".into(), Some(30.0)), "второй раз только на 15 %");
        assert_eq!(say(json!(15), false), ("Мышь почти села".into(), Some(15.0)));
        assert_eq!(say(Value::Null, false), ("".into(), Some(15.0)));
        assert_eq!(say(json!(15), true), ("Мышь заряжается".into(), Some(100.0)));
        assert_eq!(i.device_glow(), 0x3ddc7530);
    }

    #[test]
    fn busy() {
        // занято: скажем в следующий раз
        let mut i = isle(json!({}));
        i.show(Tab::Home);
        i.heard(&json!({"t": "mouse", "v": 10}));
        assert!(i.pop.is_none() && i.pref("mouseTold").is_null());
        i.shut();
        i.heard(&json!({"t": "mouse", "v": 10}));
        assert_eq!((i.pop, i.device_glow()), (Some(Device), 0xffa63038));
        // заряд наушников к мыши не относится
        i.heard(&json!({"t": "charge", "batt": 70}));
        assert_eq!(i.pops.gear.batt, Some(10.0));
    }

    #[test]
    fn sound() {
        let mut i = isle(json!({}));
        i.heard(&json!({"t": "device", "name": "Buds", "kind": "phones", "fresh": true, "batt": null}));
        assert_eq!((i.pop, i.pops.gear.sub.as_str(), i.pops.gear.batt), (Some(Device), "Наушники подключены", None));
        i.heard(&json!({"t": "charge", "batt": 20}));
        assert_eq!((i.pops.gear.batt, i.pops.gear.tone), (Some(20.0), WARN));
        i.popup(Note, 5.0);
        i.heard(&json!({"t": "device", "name": "AOC", "kind": "screen"}));
        assert_eq!((i.pop, i.pops.gear.name.as_str()), (Some(Note), "Buds"));
    }
}
