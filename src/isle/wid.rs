//! Виджеты: карточки на рабочем столе, над значками и под окнами. Здесь то, что общее у всех: какие они бывают,
//! как записаны и какого цвета. Где лежать, решает `grid.rs`, что показывать, помнит `feed.rs`, рисуют `cards.rs`
//! и его соседи, окно и поток в `desk.rs`, страница настроек в `page.rs`.
use super::*;
use crate::paint::r;
use grid::{Place, Size, SIZES};

mod cards;
mod desk;
mod feed;
#[cfg(test)]
mod film;
mod grid;
mod live;
mod page;
mod spent;
mod time;

#[cfg(debug_assertions)]
pub use desk::serve;
pub use desk::{art, feel, Host};
pub use page::Wids;
pub(super) use page::ICON;

/// Больше на столе не держим.
const MANY: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Clock,
    Month,
    Sky,
    Tune,
    Pc,
    Note,
    Focus,
    Cells,
    Games,
    Hours,
}

const KINDS: [Kind; 10] = [Kind::Clock, Kind::Month, Kind::Sky, Kind::Tune, Kind::Pc, Kind::Note, Kind::Focus, Kind::Cells, Kind::Games, Kind::Hours];

impl Kind {
    fn id(self) -> &'static str {
        ["clock", "month", "sky", "tune", "pc", "note", "focus", "cells", "games", "hours"][self as usize]
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Clock => t!("Часы", "Clock"),
            Kind::Month => t!("Месяц", "Month"),
            Kind::Sky => t!("Погода", "Weather"),
            Kind::Tune => t!("Музыка", "Music"),
            Kind::Pc => t!("Компьютер", "Computer"),
            Kind::Note => t!("Заметки", "Notes"),
            Kind::Focus => t!("Фокус", "Focus"),
            Kind::Cells => t!("Заряд", "Batteries"),
            Kind::Games => t!("Игры", "Games"),
            Kind::Hours => t!("За экраном", "Screen time"),
        }
    }

    /// Сколько у карточки лиц.
    fn faces(self) -> u8 {
        match self {
            Kind::Clock => 6,
            // неделя и месяц
            Kind::Pc => 3,
            Kind::Games | Kind::Hours | Kind::Note | Kind::Sky => 2,
            _ => 1,
        }
    }

    /// Каким размером ложится новая.
    fn own(self) -> Size {
        match self {
            Kind::Sky | Kind::Tune | Kind::Note | Kind::Games | Kind::Hours => Size::M,
            _ => Size::S,
        }
    }
}

/// Карточка: какая, какого размера и где лежит.
#[derive(Clone, PartialEq, Debug)]
pub struct Slot {
    id: usize,
    kind: Kind,
    size: Size,
    face: u8,
    at: Place,
}

impl Slot {
    /// Записанное другой версией или испорченное пропускаем.
    fn read(v: &Value) -> Option<Slot> {
        let kind = KINDS.into_iter().find(|k| v["kind"] == k.id())?;
        let size = SIZES[v["size"].as_u64().unwrap_or(kind.own() as u64).min(2) as usize];
        Some(Slot { id: v["id"].as_u64()? as usize, kind, size, face: v["face"].as_u64().unwrap_or(0).min(kind.faces() as u64 - 1) as u8, at: Place::read(v) })
    }

    fn json(&self) -> Value {
        let mut v = self.at.json();
        (v["id"], v["kind"], v["size"], v["face"]) = (json!(self.id), json!(self.kind.id()), json!(self.size as u8), json!(self.face));
        v
    }

    /// Все карточки из настроек, каждая со своим номером.
    fn list(v: &Value) -> Vec<Slot> {
        let mut all: Vec<Slot> = Vec::new();
        for s in v.as_array().map(|l| l.as_slice()).unwrap_or_default().iter().filter_map(Slot::read) {
            if all.len() < MANY && all.iter().all(|o| o.id != s.id) {
                all.push(s);
            }
        }
        all
    }
}

/// Цвета карточки: те же, что у островка, или светлые.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tone {
    light: bool,
    bg: C,
    ink: C,
    dim: C,
    fill: C,
    /// Кнопка под курсором.
    hot: C,
    rim: C,
    main: C,
    round: f32,
}

/// Скругление, когда у островка обычные углы.
const ROUND: f32 = 26.0;

impl Tone {
    fn new(look: &Look, light: bool) -> Tone {
        let round = ROUND * look.round;
        if light {
            // капля цвета островка, чтобы светлая карточка была ему роднёй, а не чужим белым листом
            let bg = mix(0xf6f6f9ff, look.bg | 255, if look.bg >> 8 == 0 { 0.0 } else { 0.07 });
            return Tone { light, bg: bg & !255 | 0xf4, ink: 0x1b1c20ff, dim: 0x6c6e77ff, fill: 0x00000012, hot: 0x00000022, rim: 0x00000014, main: ripe(look.shelf, 0.2), round };
        }
        // стекла без размытия не бывает: просвечивает, но слова читаются на любых обоях
        let bg = look.bg & !255 | (look.bg & 255).max(0xdc);
        Tone { light, bg, ink: INK, dim: 0xa3a3abff, fill: FILL, hot: 0xffffff30, rim: if look.light & 255 == 0 { 0xffffff0e } else { look.light }, main: look.shelf, round }
    }

    /// На полпути от этих красок к `o`.
    fn blend(&self, o: &Tone, k: f32) -> Tone {
        if k >= 1.0 {
            return *o;
        }
        let m = |a, b| mix(a, b, k);
        Tone { light: o.light, bg: m(self.bg, o.bg), ink: m(self.ink, o.ink), dim: m(self.dim, o.dim), fill: m(self.fill, o.fill), hot: m(self.hot, o.hot), rim: m(self.rim, o.rim), main: m(self.main, o.main), round: self.round + (o.round - self.round) * k }
    }

    /// Цвет показания: на светлом он темнее, иначе его не видно.
    fn data(&self, c: C) -> C {
        if self.light { ripe(c, 0.34) } else { c }
    }
}

/// Насколько цвет светлый для глаза, от 0 до 1.
fn lum(c: C) -> f32 {
    let f = |v: u32| ((v & 255) as f32 / 255.0).powf(2.2);
    0.2126 * f(c >> 24) + 0.7152 * f(c >> 16) + 0.0722 * f(c >> 8)
}

/// Тот же цвет для светлой карточки: сначала гуще, а не грязнее, и только потом темнее, пока не станет `most`.
/// Главный цвет темнее остальных: поверх него на светлой карточке пишут белым.
fn ripe(c: C, most: f32) -> C {
    let top = (c >> 24).max(c >> 16 & 255).max(c >> 8 & 255).max(1) as f32;
    let rich = |v: u32| ((v & 255) as f32 * ((v & 255) as f32 / top).sqrt()) as u32;
    let mut c = rich(c >> 24) << 24 | rich(c >> 16) << 16 | rich(c >> 8) << 8 | c & 255;
    while lum(c) > most {
        c = mix(c, c & 255, 0.08);
    }
    c
}

/// Чем писать поверх заливки `c`: тем, что на ней виднее.
fn over(c: C) -> C {
    if lum(c) > 0.205 { 0x0c0d11ff } else { 0xffffffff }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written() {
        let s = Slot { id: 7, kind: Kind::Pc, size: Size::L, face: 1, at: Place { screen: "A".into(), id: "B".into(), right: true, low: false, x: 20.0, y: 48.0 } };
        assert_eq!(Slot::read(&s.json()), Some(s.clone()));
        for face in 0..=2 {
            let mut slot = s.clone(); slot.face = face;
            assert_eq!(Slot::read(&slot.json()), Some(slot));
        }
        let legacy_weather = Slot::read(&json!({"id":7,"kind":"sky"})).unwrap();
        assert_eq!(legacy_weather.face, 0);
        let forecast = Slot { face: 1, ..legacy_weather.clone() };
        assert_eq!(Slot::read(&forecast.json()), Some(forecast));
        let legacy = json!({"id":7,"kind":"clock","screen":"A","x":16,"y":20});
        let old = Slot::read(&legacy).unwrap();
        assert_eq!(old.at.screen, "A");
        assert!(old.at.id.is_empty());
        assert_eq!(Slot::read(&old.json()), Some(old));
        // чужое, повторы и мусор
        let v = json!([s.json(), s.json(), {"id": 1, "kind": "bank"}, {"kind": "clock"}, 5, {"id": 2, "kind": "clock", "size": 99, "face": 99, "x": "?"}]);
        let all = Slot::list(&v);
        assert_eq!((all.len(), all[1].size, all[1].face), (2, Size::L, 5));
        assert!(Slot::list(&json!("x")).is_empty() && Slot::list(&Value::Null).is_empty());
        let many: Vec<Value> = (0..40).map(|n| json!({"id": n, "kind": "clock"})).collect();
        assert_eq!(Slot::list(&json!(many)).len(), MANY);
    }

    /// На светлой карточке цветные числа читаются, а поверх любой заливки читаются буквы.
    #[test]
    fn readable() {
        let apart = |a: C, b: C| (lum(a).max(lum(b)) + 0.05) / (lum(a).min(lum(b)) + 0.05);
        for bg in 0..BG.len() {
            for acc in 0..ACC.len() {
                let look = Look::read(&json!({"bg": bg, "acc": acc}), tint::GRAY);
                for light in [false, true] {
                    let t = Tone::new(&look, light);
                    assert!(apart(t.ink, t.bg) > 9.0 && apart(t.dim, t.bg) > 4.0, "{bg} {acc} {light}");
                    assert!(apart(t.main, t.bg) > if light { 1.9 } else { 4.0 }, "{bg} {acc} {light}: {}", apart(t.main, t.bg));
                    assert!(apart(over(t.main), t.main) > 4.0, "{bg} {acc} {light}: {}", apart(over(t.main), t.main));
                    // какой бы яркий цвет ни выбрали, на светлой карточке по нему пишут белым
                    assert!(!light || over(t.main) == 0xffffffff, "{bg} {acc}");
                }
            }
        }
    }
}
