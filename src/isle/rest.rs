//! Каким островок бывает в покое: часы, капелька, один питомец или совсем ничего.
//! Наведение, плашки и раскрытие от этого не меняются: спрятать можно только покой.
use super::ui::{fade, say, Key, Kind, Part};
use super::*;
use crate::paint::{mix, r, Align, R, S, TEXT};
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
    (Rest::None, "none", L("Скрыт", "Hidden"), L("Появится, когда курсор у верхнего края", "Shows up when the cursor is at the top edge")),
];

/// Спрятанный островок ловит курсор полоской в две точки у самого края экрана: заголовкам окон она не мешает.
const EDGE: (f32, f32) = (150.0, 2.0);

// Both wider modes fit inside the existing hover capsule, including the side badge.
const WIDTHS: [f32; 3] = [0.0, 220.0, 260.0];

impl Isle {
    pub(super) fn rest_width_at(&self) -> usize {
        self.pref("rest.width").as_u64().filter(|n| *n < WIDTHS.len() as u64).unwrap_or(0) as usize
    }

    /// A width floor for the visible clock capsule; dynamic content may need more room.
    pub(super) fn rest_wide(&self, natural: f32) -> f32 {
        if self.scene == Idle && self.resting() == Rest::Full {
            natural.max(WIDTHS[self.rest_width_at()])
        } else {
            natural
        }
    }

    pub(super) fn rest_width_pick(&mut self, n: usize) {
        if n < WIDTHS.len() && n != self.rest_width_at() {
            self.store("rest.width", json!(n));
            self.go();
        }
    }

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

    /// Как называется то, что сейчас в покое.
    pub(super) fn rest_name(&self) -> &'static str {
        ALL[self.rest_at()].2.t()
    }

    fn rest_at(&self) -> usize {
        if self.rest_away() { 2 } else { ALL.iter().position(|m| m.0 == self.resting()).unwrap_or(0) }
    }

    /// Выбор в «Виде»: на карточках маленький экран, и видно, что останется наверху.
    pub(super) fn rest_cards(&mut self, p: &mut Paint, a: R) {
        let at = self.rest_at();
        self.label(p, r(a.x, a.y + 2.0, 100.0, 18.0), t!("В покое", "At rest"));
        let hint = self.rest_about(at).unwrap_or_default();
        say(p, hint, S { align: Align::Right, ..TEXT.size(110) }, r(a.x + 60.0, a.y + 2.0, a.w - 60.0, 18.0), DIM);
        let one = (a.w - 21.0) / 4.0;
        for n in 0..ALL.len() {
            self.rest_card(p, r(a.x + (one + 7.0) * n as f32, a.y + 26.0, one, 48.0), n, n == at);
        }
    }

    fn rest_card(&mut self, p: &mut Paint, a: R, n: usize, on: bool) {
        let key = Key(Part::Options, "rest", n);
        self.ui.hit(a, key, Kind::Push);
        let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.95));
        let ring = self.ui.tw(key, 1, on as u8 as f32, 0.25, EASE);
        p.push(a.mid(), (sink, sink), (0.0, 0.0));
        p.fill(a, 12.0, mix(0x222c44ff, 0x2d3a5aff, hot.max(ring)));
        let (mid, top) = (a.mid().0, if self.look.notch { a.y } else { a.y + 4.0 });
        // капсула того же цвета и той же формы, что настоящая
        let own = |p: &Paint, w: f32, h: f32| {
            let b = r(mid - w / 2.0, top, w, h);
            p.fill(b, h / 2.0 * self.look.round.max(0.6), self.look.bg | 0xd0);
            p.border(b, h / 2.0 * self.look.round.max(0.6), 0.75, 0xffffff30);
        };
        match ALL[n].0 {
            Rest::Full => {
                own(p, 48.0, 15.0);
                say(p, &self.clock.text, TEXT.size(80).bold().num(), r(mid - 17.0, top, 30.0, 15.0), INK);
                p.arc((mid + 15.5, top + 7.5), 3.4, 1.0, FILL, 1.6);
                p.arc((mid + 15.5, top + 7.5), 3.4, self.ring.0.x(self.now) / 100.0, self.ring.1, 1.6);
            }
            Rest::Drop => own(p, 22.0, 6.0),
            Rest::Pet => {
                let kind = yard::KINDS.iter().position(|k| *k == self.pet.id).unwrap_or(0);
                if let Some(b) = p.sketch(("rest", kind), (24.0, 24.0), |p| {
                    p.push((0.0, 0.0), (0.66, 0.66), (1.5, 1.5));
                    pet::portrait(p, yard::KINDS[kind], "none");
                    p.pop();
                }) {
                    p.crop(&b, r(p.snap(mid - 12.0), p.snap(a.y + 3.0), 24.0, 24.0), 0.0, 1.0);
                }
            }
            // никого, только курсор у края
            Rest::None => p.icon("M5 3.500 11 19l2.300-6.700L20 10z", r(mid - 6.0, a.y + 7.0, 13.0, 13.0), fade(INK, 0.55), 2.0),
        }
        say(p, &ALL[n].2, TEXT.size(110).mid(), r(a.x, a.bottom() - 18.0, a.w, 14.0), mix(DIM, INK, hot.max(ring)));
        if ring > 0.0 {
            p.border(a.grow(2.0 * ring), 12.0 + 2.0 * ring, 2.0 * ring, fade(self.look.main, ring));
        }
        p.pop();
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
    fn idle_width_modes() {
        for (setting, floor) in [(Value::Null, 0.0), (json!(0), 0.0), (json!(1), 220.0), (json!(2), 260.0), (json!(3), 0.0), (json!(-1), 0.0), (json!("wide"), 0.0)] {
            let (mut i, rect) = isle(json!({"rest.width": setting}));
            i.tell_size();
            assert_eq!((i.w.x, i.tall.x, i.round.x), (140.0f32.max(floor), 34.0, 17.0));
            assert_eq!(rect.lock().unwrap()["w"].as_f64(), Some(140.0f32.max(floor) as f64));
            assert_eq!(i.rest_wide(366.0), 366.0, "wide content is never squeezed");
            i.heard(&json!({"t":"media", "title":"Test","playing":true}));
            assert_eq!(i.w.to, 170.0f32.max(floor));
            i.heard(&json!({"t":"keeps","k":"timer","v":{"total": 60000.0,"end": unix()+60000.0}}));
            assert_eq!(i.w.to, 194.0f32.max(floor));
            assert_eq!(i.events_side(), 42);
            i.heard(&json!({"t":"keeps","k":"pet","v":false}));
            assert_eq!(i.w.to, 176.0f32.max(floor));
            i.heard(&json!({"t":"keeps","k":"timer","v":null}));
            i.heard(&json!({"t":"media","title":null}));
            assert_eq!(i.w.to, 124.0f32.max(floor));
            i.hover(true);
            assert_eq!((i.w.to, i.tall.to), (268.0, 40.0));
            i.hover(false);
            i.popup(Vol, 1.0);
            assert_eq!((i.w.to, i.tall.to), (260.0, 40.0));
            i.unpop();
            assert_eq!(i.w.to, 124.0f32.max(floor));
        }
    }

    #[test]
    fn width_choice_and_hit_area() {
        let (mut i, rect) = isle(json!({}));
        // Missing preference is Auto, and invalid input cannot persist a width.
        i.rest_width_pick(0);
        i.rest_width_pick(99);
        assert!(i.pref("rest.width").is_null());
        for (choice, w) in [(1, 220.0), (2, 260.0), (0, 140.0)] {
            i.rest_width_pick(choice);
            assert_eq!(i.pref("rest.width"), &json!(choice));
            assert_eq!(i.w.to, w);
            for _ in 0..240 {
                i.now += 1.0 / 60.0;
                i.step(1.0 / 60.0);
            }
            assert!((i.w.x-w).abs()<0.1);
            let at = rect.lock().unwrap();
            assert_eq!((at["w"].as_f64(),at["h"].as_f64()), (Some(w as f64),Some(34.0)));
        }
        i.rest_width_pick(2);
        // Selecting another rest mode leaves the width preference available for Clock.
        for (mode, w, hit) in [(1,40.0,40.0),(2,36.0,36.0),(3,64.0,150.0),(0,260.0,260.0)] {
            i.rest_pick(mode);
            assert_eq!((i.w.to,i.pref("rest.width")), (w,&json!(2)));
            assert_eq!(rect.lock().unwrap()["w"].as_f64(), Some(hit));
        }
        let (reopened, _) = isle(Value::Object(i.keep.clone()));
        assert_eq!((reopened.rest_width_at(),reopened.w.x), (2,260.0));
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
