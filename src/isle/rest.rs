//! Каким островок бывает в покое: часы, капелька, один питомец или совсем ничего.
//! Наведение, плашки и раскрытие от этого не меняются: спрятать можно только покой.
use super::ui::{Key, Part};
use super::*;
use crate::paint::{r, R};
use crate::lang::L;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rest {
    Full,
    Drop,
    Pet,
    None,
}

/// Значение в настройке `rest`, имя кнопки и что при этом видно.
const ALL: [(Rest, &str, L, L); 4] = [
    (Rest::Full, "full", L("Часы", "Clock"), L("Часы, музыка и таймер всегда на виду", "Clock, music and timer always in view")),
    (Rest::Drop, "drop", L("Капелька", "Drop"), L("Маленькая капля, часы по наведению", "A small drop, the clock on hover")),
    (Rest::Pet, "pet", L("Питомец", "Pet"), L("Только питомец, часы по наведению", "Only the pet, the clock on hover")),
    (Rest::None, "none", L("Скрыт", "Hidden"), L("Не виден, пока не подведёте курсор к верхнему краю", "Out of sight until the cursor reaches the top edge")),
];

/// Спрятанный островок ловит курсор полоской в две точки у самого края экрана: заголовкам окон она не мешает.
const EDGE: (f32, f32) = (150.0, 2.0);

impl Isle {
    pub(super) fn resting(&self) -> Rest {
        let own = ALL.iter().find(|a| self.pref("rest") == a.1).map_or(Rest::Full, |a| a.0);
        // питомца спрятали или он ушёл гулять по столу: пустого места вместо него не оставляем
        if own == Rest::Pet && (!self.pet_on || self.out) { Rest::Drop } else { own }
    }

    /// Капсулы в покое не видно.
    pub(super) fn rest_bare(&self) -> bool {
        self.scene == Idle && matches!(self.resting(), Rest::Pet | Rest::None)
    }

    pub(super) fn rest_hidden(&self) -> bool {
        self.scene == Idle && self.resting() == Rest::None
    }

    /// Размер в покое, если он не обычный.
    pub(super) fn rest_size(&self) -> Option<(f32, f32, f32)> {
        let wide = if self.timer.is_some() || self.music_on() { 54.0 } else { 40.0 };
        match self.resting() {
            Rest::Full => None,
            Rest::Drop => Some((wide, 12.0, 6.0)),
            Rest::Pet => Some((36.0, 34.0, 17.0)),
            Rest::None => Some((64.0, 10.0, 5.0)),
        }
    }

    /// Где в покое сидит питомец.
    pub(super) fn rest_nest(&self) -> Option<(f32, f32, f32)> {
        (self.resting() == Rest::Pet).then_some((0.0, 17.0, 32.0))
    }

    /// Где островок ловит мышь: ширина и высота от его верха.
    pub(super) fn rest_edge(&self) -> (f32, f32) {
        // вырез прижат к краю экрана, а полоска спрятанного и так у самого края
        let up = if self.look.notch { TOP } else { 0.0 };
        if self.rest_hidden() { (EDGE.0, EDGE.1 - TOP) } else { (self.w.to, self.tall.to - up) }
    }

    /// Капсула проявляется быстрее, чем прячется: сначала сожмётся, потом исчезнет.
    pub(super) fn rest_veil(&mut self) {
        let on = !self.rest_bare();
        let long = if self.still { 0.0 } else if on { 0.1 } else { 0.18 };
        self.veil.go(self.now, on as u8 as f32, long, if on || self.still { 0.0 } else { 0.12 }, EASE);
    }

    /// Капелька: тонкая полоска вместо кольца, а с музыкой или таймером она про них.
    pub(super) fn rest_drop(&mut self, p: &mut Paint, a: R) {
        let (part, c) = if self.timer.is_some() {
            (self.hand.x(self.now) / 100.0, self.timer_tone())
        } else if self.music_on() {
            (1.0, self.cover.as_ref().map_or(INK, |c| c.tone))
        } else {
            (self.ring.0.x(self.now) / 100.0, self.ring.1)
        };
        let line = r(a.x + 10.0, a.mid().1 - 1.25, a.w - 20.0, 2.5);
        p.fill(line, 1.25, FILL);
        p.fill(R { w: (line.w * part.clamp(0.0, 1.0)).max(2.5), ..line }, 1.25, c);
    }

    /// Питомца выбрали для покоя, а он гуляет по столу: выбор остаётся за ним.
    fn rest_away(&self) -> bool {
        self.out && self.pet_on && self.pref("rest") == "pet"
    }

    /// Подсказка к кнопке.
    pub(super) fn rest_about(&self, n: usize) -> Option<&'static str> {
        let own = ALL.get(n)?;
        Some(if own.0 == Rest::Pet && self.rest_away() { t!("Питомец гуляет по столу, пока за него капелька", "The pet is out on the desktop, a drop stands in") } else { own.3.t() })
    }

    /// Строка в «Виде островка».
    pub(super) fn rest_row(&mut self, p: &mut Paint, a: R) {
        let at = if self.rest_away() { 2 } else { ALL.iter().position(|m| m.0 == self.resting()).unwrap_or(0) };
        self.label(p, a, t!("В покое", "At rest"));
        self.seg(p, Key(Part::Options, "rest", 0), (a.right(), a.mid().1), &ALL.map(|m| m.2.t()), at);
    }

    pub(super) fn rest_pick(&mut self, n: usize) {
        let Some(own) = ALL.get(n) else { return };
        if own.0 == Rest::Pet && !self.pet_on {
            self.pet_on = true;
            self.store("pet", json!(true));
        }
        if self.pref("rest") != own.1 {
            self.store("rest", json!(own.1));
            self.go();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Островок и последняя область, где он ловит мышь.
    fn isle(keep: Value) -> (Isle, Arc<Mutex<Value>>) {
        let rect = Arc::new(Mutex::new(Value::Null));
        let to = rect.clone();
        let act = Box::new(move |v: Value| if v["t"] == "rect" { *to.lock().unwrap() = v });
        (Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), act, false), rect)
    }

    #[test]
    fn modes() {
        for (rest, w, h, bare, pet) in [("full", 140.0, 34.0, false, true), ("drop", 40.0, 12.0, false, false), ("pet", 36.0, 34.0, true, true), ("none", 64.0, 10.0, true, false), ("чужое", 140.0, 34.0, false, true)] {
            let (mut i, rect) = isle(json!({"rest": rest}));
            assert_eq!((i.w.x, i.tall.x, i.veil.b == 0.0, i.pet.on), (w, h, bare, pet), "{rest}");
            // наведение и плашки всегда обычные
            i.hover(true);
            assert_eq!((i.w.to, i.veil.b, i.pet.on), (300.0, 1.0, true), "{rest}");
            assert_eq!(rect.lock().unwrap()["h"], 40.0);
            i.hover(false);
            i.popup(Vol, 1.0);
            assert_eq!((i.w.to, i.veil.b), (260.0, 1.0), "{rest}");
            i.unpop();
            assert_eq!((i.w.to, i.tall.to), (w, h), "{rest}");
        }
    }

    #[test]
    fn hidden() {
        let (mut i, rect) = isle(json!({"rest": "none"}));
        i.tell_size();
        // до самого верха экрана остаётся две точки: островок всегда можно вернуть
        let at = rect.lock().unwrap().clone();
        assert_eq!((at["w"].as_f64(), at["h"].as_f64().map(|h| h + TOP as f64)), (Some(150.0), Some(2.0)));
        // ни музыка, ни таймер его не выдают, и громкость ради полосок не слушаем
        i.heard(&json!({"t": "media", "title": "а", "playing": true}));
        assert!(i.rest_bare() && !i.hearing);
        i.heard(&json!({"t": "keeps", "k": "timer", "v": {"total": 6e4, "end": unix() + 6e4}}));
        assert_eq!((i.sat.to, i.veil.b), (0.0, 0.0));
    }

    #[test]
    fn notch() {
        // вырез прижат к краю экрана, поэтому и мышь ловит на восемь точек выше
        for (rest, h) in [("full", 26.0), ("drop", 4.0), ("pet", 26.0), ("none", -6.0)] {
            let (i, rect) = isle(json!({"rest": rest, "look": {"form": 1}}));
            i.tell_size();
            assert_eq!(rect.lock().unwrap()["h"].as_f64(), Some(h), "{rest}");
        }
    }

    #[test]
    fn without_pet() {
        let (mut i, _) = isle(json!({"rest": "pet", "pet": false}));
        assert_eq!((i.resting(), i.veil.b), (Rest::Drop, 1.0));
        // выбрали «Питомец» ещё раз: он возвращается
        i.rest_pick(2);
        i.go();
        assert!(i.pet_on && i.pet.on && i.resting() == Rest::Pet);
    }
}
