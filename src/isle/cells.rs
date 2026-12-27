//! Мышь, клавиатура и наушники: рисунок с зарядом внутри, слова для плашек и строка в «Обзоре».
use super::ui::{fade, say, Key, Kind, Part};
use crate::lang::L;
use super::*;
use crate::paint::{r, Align, R, S, TEXT};

/// Вещи с зарядом в том порядке, в каком их показываем.
pub(super) const CELLS: [&str; 3] = ["mouse", "keys", "phones"];

const BOLT: &str = "M13.2 7.5 8.8 13.6h2.7L10.8 18.5l4.4-6.1h-2.7z";
/// Заряд с волной сверху: она повторяется через 12, поверхность на высоте 3.
const SURF: &str = "M-6 3c2-1.133 4-1.133 6 0c2 1.133 4 1.133 6 0c2-1.133 4-1.133 6 0c2 1.133 4 1.133 6 0c2-1.133 4-1.133 6 0c2 1.133 4 1.133 6 0v20H-6z";
/// Клетка, в которой нарисованы значки.
const CELL: R = r(0.0, 0.0, 24.0, 24.0);

/// Как нарисована вещь и как о ней говорят.
pub(super) struct Look {
    /// Куда налит заряд.
    body: &'static str,
    /// Что ещё есть на рисунке; `true`: на зарядке не рисуем, там молния.
    more: (&'static str, bool),
    /// Верх и низ заряда.
    span: (f32, f32),
    /// Во сколько раз уменьшена молния.
    bolt: f32,
    /// Как она называется в строке «Обзора».
    name: L,
    pub(super) told: &'static str,
    /// Садится, почти села, заряжается, заряжена.
    pub(super) words: [L; 4],
}

pub(super) fn look(id: &str) -> &'static Look {
    match id {
        "keys" => &Look {
            body: "M4 6h16a2.5 2.5 0 0 1 2.5 2.5v7a2.5 2.5 0 0 1-2.5 2.5H4a2.5 2.5 0 0 1-2.5-2.5v-7A2.5 2.5 0 0 1 4 6z",
            more: ("M5.7 9.8v.01M9.9 9.8v.01M14.1 9.8v.01M18.3 9.8v.01M8 14.2h8", true),
            span: (6.0, 18.0),
            bolt: 0.8,
            name: L("Клавиатура", "Keyboard"),
            told: "keysTold",
            words: [L("Клавиатура садится", "Keyboard battery is low"), L("Клавиатура почти села", "Keyboard is almost flat"), L("Клавиатура заряжается", "Keyboard is charging"), L("Полностью заряжена", "Fully charged")],
        },
        "phones" => &Look {
            body: "M4 14.5h2A1.5 1.5 0 0 1 7.5 16v3A1.5 1.5 0 0 1 6 20.5H5.5A1.5 1.5 0 0 1 4 19zM20 14.5h-2a1.5 1.5 0 0 0-1.5 1.5v3a1.5 1.5 0 0 0 1.5 1.5h.5A1.5 1.5 0 0 0 20 19z",
            more: ("M4 17v-4a8 8 0 0 1 16 0v4", false),
            span: (14.5, 20.5),
            bolt: 0.9,
            name: L("Наушники", "Headphones"),
            told: "phonesTold",
            words: [L("Наушники садятся", "Headphones battery is low"), L("Наушники почти сели", "Headphones are almost flat"), L("Наушники заряжаются", "Headphones are charging"), L("Полностью заряжены", "Fully charged")],
        },
        _ => &Look {
            body: "M12 3a6 6 0 0 1 6 6v6a6 6 0 0 1-12 0V9a6 6 0 0 1 6-6z",
            more: ("M12 7v3", true),
            span: (3.0, 21.0),
            bolt: 1.0,
            name: L("Мышь", "Mouse"),
            told: "mouseTold",
            words: [L("Мышь садится", "Mouse battery is low"), L("Мышь почти села", "Mouse is almost flat"), L("Мышь заряжается", "Mouse is charging"), L("Полностью заряжена", "Fully charged")],
        },
    }
}

/// Её контур и остальные линии: рисунок без заряда. И как она называется.
pub(super) fn shape(id: &str) -> ([&'static str; 2], &'static str) {
    let l = look(id);
    ([l.body, l.more.0], l.name.t())
}

/// Вещь, в которую налит заряд, в клетке 24 на 24. `t`: сколько секунд она на виду, `part`: какая доля линий прорисована.
pub(super) fn thing(p: &mut Paint, id: &str, t: f32, v: f32, good: bool, c: C, part: f32) {
    let l = look(id);
    let (top, end) = l.span;
    // на зарядке наливается снизу, севшая вытекает до своего уровня
    let (from, to) = (if good { end - 2.0 } else { top - 4.0 }, top - 3.0 + (end - top) * (1.0 - v / 100.0));
    let low = from + (to - from) * bend([0.5, 0.0, 0.2, 1.0], (t - 0.55) / 1.5);
    let by = if t < 4.5 { t / 0.9 % 1.0 * -12.0 } else { 0.0 };
    p.inside(l.body, |p| {
        p.push((0.0, 0.0), (1.0, 1.0), (by, low));
        p.figure(SURF, fade(c, 0.85));
        p.pop();
    });
    p.trace(l.body, CELL, INK, 1.8, part);
    if !good || !l.more.1 {
        p.trace(l.more.0, CELL, INK, 1.8, part);
    }
    let k = bend([0.3, 1.7, 0.4, 1.0], (t - 1.5) / 0.6);
    if good && k > 0.0 {
        let (was, k) = (p.alpha, k * l.bolt);
        p.alpha = was * k.min(1.0);
        p.push((12.0, 13.0), (k, k), (0.0, (l.bolt - 1.0) * 5.0));
        p.spin((12.0, 13.0), -25.0 * (1.0 - k / l.bolt));
        p.icon(BOLT, CELL, 0x000000ff, 1.2);
        p.figure(BOLT, 0xffffffff);
        p.pop();
        p.pop();
        p.alpha = was;
    }
}

impl Isle {
    fn level_of(&self, id: &str) -> Option<&Gauge> {
        self.vals.iter().find(|g| g.0 == id).map(|g| &g.1)
    }

    /// Какой заряд показать кружком, пока человек сам не выбрал: первый, какой есть.
    pub(super) fn first_cell(&self) -> Option<&'static str> {
        CELLS.into_iter().find(|id| self.level_of(id).is_some())
    }

    /// Вещи, которым не досталось кружка: они встают строкой под часами.
    pub(super) fn spare_cells(&self) -> Vec<&'static str> {
        let shown = self.shown_rings();
        CELLS.into_iter().filter(|id| self.level_of(id).is_some() && !shown.contains(id)).collect()
    }

    /// Плашка сама и есть батарейка: насколько вещь заряжена, настолько и закрашена.
    pub(super) fn cells_row(&mut self, p: &mut Paint, a: R, went: f32) {
        let list = self.spare_cells();
        let wide = (a.w - 8.0 * (list.len() as f32 - 1.0)) / list.len().max(1) as f32;
        let was = p.alpha;
        for (n, id) in list.into_iter().enumerate() {
            let Some((v, c)) = self.level_of(id).map(|g| (g.v, g.tone)) else { continue };
            let (k, by) = self.rise(went, 0.1 + n as f32 * 0.05, 0.55);
            let b = r(a.x + (wide + 8.0) * n as f32, a.y + by, wide, a.h);
            let key = Key(Part::Home, "cell", CELLS.iter().position(|c| *c == id).unwrap_or(0));
            self.ui.hit(r(b.x, a.y, b.w, b.h), key, Kind::Push);
            let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.97));
            let full = self.ui.dial(key, 0, v, 0.7, OUT) / 100.0 * if self.still { 1.0 } else { bend(OUT, (went - 0.2) / 0.9) };
            p.alpha = was * k;
            p.push(b.mid(), (sink, sink), (0.0, 0.0));
            p.fill(b, 15.0, mix(FILL, 0xffffff2e, hot));
            p.clip(r(b.x, b.y, b.w * full, b.h));
            p.fill(b, 15.0, fade(c, 0.22));
            p.unclip();
            let y = b.mid().1;
            const SIDE: f32 = 19.0 / 24.0;
            p.push((0.0, 0.0), (SIDE, SIDE), (b.x + 10.0, y - 9.5));
            thing(p, id, 99.0, v, self.charging.contains(&id), c, 1.0);
            p.pop();
            const NUM: S = TEXT.size(140).bold().num().show();
            let (t, x) = (crate::lang::cent(v), b.x + 37.0);
            let w = draw::wide(p, &t, NUM);
            p.text(&t, NUM, r(x, y - 10.0 - draw::lift(NUM), w + 20.0, 20.0), INK);
            let (x, name) = (x + w + 9.0, look(id).name.t());
            let w = p.exact(name, TEXT);
            if x + w < b.right() - 8.0 {
                say(p, name, TEXT, r(x, b.y, w + 2.0, b.h), DIM);
                // модель помещается, только когда строка вся её
                let (x, own) = (x + w + 14.0, self.names.get(id).cloned().unwrap_or_default());
                let w = p.exact(&own, TEXT);
                if !own.is_empty() && x + w < b.right() - 14.0 {
                    say(p, &own, S { align: Align::Right, ..TEXT }, r(b.right() - 14.0 - w - 2.0, b.y, w + 2.0, b.h), fade(DIM, 0.7));
                }
            }
            p.pop();
        }
        p.alpha = was;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isle;
    use super::*;

    #[test]
    fn spare() {
        let mut i = isle(json!({}));
        i.heard(&json!({"t": "sys", "cpu": 1, "ram": 1, "batt": null, "ac": true}));
        i.show(Tab::Home);
        let bare = i.page_tall();
        i.heard(&json!({"t": "keys", "v": 64, "charging": false, "name": "K"}));
        assert_eq!((i.shown_rings(), i.spare_cells()), (vec!["cpu", "ram", "keys"], vec![]), "одной вещи хватает кружка");
        i.heard(&json!({"t": "mouse", "v": 90, "charging": true}));
        i.heard(&json!({"t": "phones", "v": 38}));
        assert_eq!((i.shown_rings(), i.spare_cells(), i.page_tall() - bare), (vec!["cpu", "ram", "mouse"], vec!["keys", "phones"], 38.0));
        assert_eq!(i.charging, ["mouse"]);
        // уснувшей верим прошлому, выключенную убираем
        i.heard(&json!({"t": "keys", "asleep": true}));
        i.heard(&json!({"t": "phones", "v": null}));
        assert_eq!(i.spare_cells(), ["keys"]);
        i.heard(&json!({"t": "keeps", "k": "rings", "v": ["keys"]}));
        assert_eq!((i.shown_rings(), i.spare_cells()), (vec!["keys"], vec!["mouse"]));
    }

    #[test]
    fn warned() {
        let mut i = isle(json!({}));
        for (id, name) in [("keys", "Клавиатура почти села"), ("phones", "Наушники почти сели"), ("mouse", "Мышь почти села")] {
            i.unpop();
            i.heard(&json!({"t": id, "v": 12, "charging": false}));
            assert_eq!((i.pops.gear.name.as_str(), i.pref(look(id).told).as_f64()), (name, Some(15.0)), "у каждой вещи своя отметка");
        }
    }
}
