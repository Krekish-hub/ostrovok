//! Где карточке лежать: сетка, магнит у краёв и соседей, свободное место и память о нём.
//! Всё в точках от угла рабочей области экрана, без окон и пикселей: проверяется тестами.
use crate::paint::{r, R};
use serde_json::{json, Value};

/// Сторона малой карточки и просвет между соседями. Средняя шириной в две малые, большая ещё и высотой.
pub const CELL: f32 = 152.0;
pub const GAP: f32 = 16.0;
/// Ближе к краю экрана карточка не ложится.
pub const EDGE: f32 = 20.0;
/// Шаг сетки: в карточку с просветом он укладывается ровно шесть раз.
const STEP: f32 = (CELL + GAP) / 6.0;
/// На столько точек край экрана и сосед притягивают сильнее сетки.
const PULL: f32 = 13.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    S,
    M,
    L,
}

pub const SIZES: [Size; 3] = [Size::S, Size::M, Size::L];

impl Size {
    pub fn wh(self) -> (f32, f32) {
        const TWO: f32 = CELL * 2.0 + GAP;
        match self {
            Size::S => (CELL, CELL),
            Size::M => (TWO, CELL),
            Size::L => (TWO, TWO),
        }
    }
}

/// Рабочая область экрана: без панели задач.
#[derive(Clone, PartialEq, Debug)]
pub struct Screen {
    pub name: String,
    /// Сам монитор: `name` это лишь его порядковый номер, и после перезагрузки или нового драйвера Windows раздаёт их иначе.
    pub id: String,
    /// В пикселях.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
}

impl Screen {
    /// Размер в точках.
    pub fn room(&self) -> (f32, f32) {
        (self.w as f32 / self.scale, self.h as f32 / self.scale)
    }

    pub fn has(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// Место в памяти: экран и сколько точек до ближних краёв. Сменится разрешение, и карточка у правого края останется у правого.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Place {
    pub screen: String,
    /// Пусто: записала версия до 2.19.3, она помнила только номер.
    pub id: String,
    pub right: bool,
    pub low: bool,
    pub x: f32,
    pub y: f32,
}

impl Place {
    pub fn pin((x, y): (f32, f32), size: Size, s: &Screen) -> Place {
        let ((w, h), (wide, tall)) = (size.wh(), s.room());
        let (far, under) = (wide - x - w, tall - y - h);
        let near = |a: f32, b: f32| (b < a, (if b < a { b } else { a } * 10.0).round() / 10.0);
        let ((right, x), (low, y)) = (near(x, far), near(y, under));
        Place { screen: s.name.clone(), id: s.id.clone(), right, low, x, y }
    }

    /// Свой экран среди подключённых и точно ли это он.
    pub fn home<'a>(&self, all: &'a [Screen]) -> Option<(&'a Screen, bool)> {
        let known: Vec<_> = all.iter().map(|s| (s.name.as_str(), s.id.as_str())).collect();
        crate::sys::whose(&self.screen, &self.id, &known).map(|(n, sure)| (&all[n], sure))
    }

    /// Левый верхний угол на экране, каким бы он ни стал.
    pub fn on(&self, size: Size, s: &Screen) -> (f32, f32) {
        let ((w, h), (wide, tall)) = (size.wh(), s.room());
        let at = |far: bool, v: f32, own: f32, all: f32| if far { all - own - v } else { v };
        inside((at(self.right, self.x, w, wide), at(self.low, self.y, h, tall)), size, s)
    }

    pub fn read(v: &Value) -> Place {
        let n = |k: &str| v[k].as_f64().filter(|n| n.abs() < 1e5).unwrap_or(EDGE as f64) as f32;
        Place { screen: v["screen"].as_str().unwrap_or("").into(), id: v["id_screen"].as_str().unwrap_or("").into(), right: v["right"] == true, low: v["low"] == true, x: n("x"), y: n("y") }
    }

    pub fn json(&self) -> Value {
        json!({"screen": self.screen, "id_screen": self.id, "right": self.right, "low": self.low, "x": self.x, "y": self.y})
    }
}

/// За край карточка не попадает никогда. Экран меньше неё самой: прижата к левому верхнему углу.
pub fn inside((x, y): (f32, f32), size: Size, s: &Screen) -> (f32, f32) {
    let ((w, h), (wide, tall)) = (size.wh(), s.room());
    let edge = |all: f32, own: f32| EDGE.min(((all - own) / 2.0).max(0.0));
    let (ex, ey) = (edge(wide, w), edge(tall, h));
    (x.min(wide - w - ex).max(ex), y.min(tall - h - ey).max(ey))
}

/// Куда ляжет карточка, если её отпустить в `at`: ближайшее место сетки, где никто не лежит.
/// Край экрана и бок соседа притягивают сильнее сетки. Свободного места нет совсем: ложится где отпустили.
pub fn land(at: (f32, f32), size: Size, s: &Screen, others: &[R]) -> (f32, f32) {
    let at = inside(at, size, s);
    let ((w, h), (wide, tall)) = (size.wh(), s.room());
    // места вдоль одной стороны: сетка от обоих краёв и линии соседей
    let lines = |at: f32, own: f32, all: f32, near: &dyn Fn(&R) -> (f32, f32)| -> Vec<(f32, f32)> {
        let last = (all - own - EDGE).max(0.0);
        let mut to = Vec::new();
        let mut put = |x: f32, pull: f32| {
            if (EDGE.min(last)..=last + 0.01).contains(&x) {
                to.push((x, ((x - at).abs() - pull).max(0.0)));
            }
        };
        put(EDGE, PULL);
        put(last, PULL);
        for n in 1..=(all / STEP) as usize {
            put(EDGE + n as f32 * STEP, 0.0);
            put(last - n as f32 * STEP, 0.0);
        }
        for o in others {
            let (from, long) = near(o);
            for x in [from, from + long - own, from + long + GAP, from - own - GAP] {
                put(x, PULL);
            }
        }
        to
    };
    let (xs, ys) = (lines(at.0, w, wide, &|o| (o.x, o.w)), lines(at.1, h, tall, &|o| (o.y, o.h)));
    let mut best: Option<(f32, (f32, f32))> = None;
    for (x, dx) in &xs {
        for (y, dy) in &ys {
            // поровну притянуло сразу несколько линий: берём ту, что ближе на самом деле
            let far = dx * dx + dy * dy + 0.001 * ((x - at.0).abs() + (y - at.1).abs());
            if best.is_none_or(|b| far < b.0) && clear(r(*x, *y, w, h), others) {
                best = Some((far, (*x, *y)));
            }
        }
    }
    best.map_or(at, |b| b.1)
}

/// Никого не задевает, просвет вокруг цел.
pub fn clear(a: R, others: &[R]) -> bool {
    others.iter().all(|o| !a.touches(&o.grow(GAP - 0.5)))
}

/// Место для новой карточки: от правого верхнего угла, у левого края обычно лежат значки. None: стол полон.
pub fn first(size: Size, s: &Screen, others: &[R]) -> Option<(f32, f32)> {
    let ((w, h), (wide, tall)) = (size.wh(), s.room());
    let (x, y) = (wide - w - EDGE, tall - h - EDGE);
    let columns = (0..).map(|n| x - n as f32 * STEP).take_while(|x| *x >= EDGE);
    let mut all = columns.flat_map(|x| (0..).map(move |n| (x, EDGE + n as f32 * STEP)).take_while(move |at| at.1 <= y));
    all.find(|at| clear(r(at.0, at.1, w, h), others))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(w: i32, h: i32, scale: f32) -> Screen {
        Screen { name: "A".into(), id: String::new(), x: 0, y: 0, w, h, scale }
    }

    /// Windows раздала номера заново: карточка находит свой монитор, а не свой номер.
    #[test]
    fn homes() {
        let at = |name: &str, id: &str| Screen { name: name.into(), id: id.into(), ..screen(1920, 1032, 1.0) };
        let (left, right) = ("\\\\?\\DISPLAY#AOC2701#5&1&0&UID4352#{e6}", "\\\\?\\DISPLAY#GSM5B7F#5&1&0&UID4353#{e6}");
        let p = Place::pin((20.0, 20.0), Size::S, &at("1", left));
        let find = |p: &Place, all: &[Screen]| p.home(all).map(|(s, sure)| (s.name.clone(), sure));
        assert_eq!(Place::read(&p.json()), p);
        assert_eq!(find(&p, &[at("1", right), at("2", left)]), Some(("2".into(), true)));
        assert_eq!(find(&p, &[at("5", right), at("6", &left.replace("4352", "4355"))]), Some(("6".into(), false)), "другой разъём");
        assert_eq!(find(&p, &[at("1", right)]), Some(("1".into(), false)), "монитор заменили");
        assert_eq!(find(&p, &[at("2", right)]), None);
        // два одинаковых: по модели не угадать
        let twins = [at("7", &left.replace("4352", "1")), at("8", &left.replace("4352", "2"))];
        assert_eq!(find(&p, &twins), None);
        // Один идентификатор у двух виртуальных экранов не даёт точного совпадения.
        assert_eq!(find(&p, &[at("7", left), at("8", left)]), None);
        assert_eq!(find(&p, &[at("7", left), at("1", left)]), Some(("1".into(), false)));
        assert_eq!(find(&p, &[]), None);
        // запись прежней версии: только номер
        let old = Place { id: String::new(), ..p.clone() };
        assert_eq!((find(&old, &[at("1", right)]), find(&old, &[at("2", left)])), (Some(("1".into(), true)), None));
        assert_eq!(Place { id: "?".into(), ..p }.home(&[Screen { name: "3".into(), ..at("", "") }]), None);
    }

    fn card(at: (f32, f32), size: Size) -> R {
        let (w, h) = size.wh();
        r(at.0, at.1, w, h)
    }

    #[test]
    fn remembers() {
        let full = screen(1920, 1032, 1.0);
        for size in SIZES {
            for at in [(20.0, 20.0), (300.0, 500.0), (1500.0, 40.0), (1580.0, 692.0)] {
                let at = inside(at, size, &full);
                let p = Place::pin(at, size, &full);
                assert_eq!(p.on(size, &full), at);
                assert_eq!(Place::read(&p.json()), p);
            }
        }
        // правый край остаётся правым и на другом разрешении, и в другом масштабе
        let p = Place::pin((1920.0 - 152.0 - 20.0, 20.0), Size::S, &full);
        assert!(p.right && !p.low);
        assert_eq!(p.on(Size::S, &screen(1280, 700, 1.0)), (1280.0 - 172.0, 20.0));
        assert_eq!(p.on(Size::S, &screen(3840, 2100, 2.0)), (1920.0 - 172.0, 20.0));
    }

    #[test]
    fn never_over_the_edge() {
        for s in [screen(1920, 1032, 1.0), screen(800, 560, 1.5), screen(300, 200, 1.0)] {
            for size in SIZES {
                for at in [(-900.0, 5000.0), (9e4, -3.0), (100.0, 100.0)] {
                    for p in [inside(at, size, &s), land(at, size, &s, &[]), Place { x: at.0, y: at.1, low: true, ..Default::default() }.on(size, &s)] {
                        let (w, h) = s.room();
                        assert!(p.0 >= 0.0 && p.1 >= 0.0, "{p:?}");
                        assert!(p.0 + size.wh().0 <= w.max(size.wh().0) && p.1 + size.wh().1 <= h.max(size.wh().1), "{p:?} {s:?}");
                    }
                }
            }
        }
        // мусор вместо чисел
        let p = Place::read(&json!({"x": 1e9, "y": "a", "right": 3}));
        assert_eq!((p.x, p.y, p.right), (EDGE, EDGE, false));
    }

    #[test]
    fn lands() {
        let s = screen(1920, 1032, 1.0);
        // к краю притягивает, посередине обычная сетка
        assert_eq!(land((30.0, 9.0), Size::S, &s, &[]), (20.0, 20.0));
        assert_eq!(land((1735.0, 850.0), Size::S, &s, &[]), (1748.0, 860.0));
        let (x, y) = land((700.0, 400.0), Size::M, &s, &[]);
        assert!((x - 700.0).abs() <= STEP / 2.0 && (y - 400.0).abs() <= STEP / 2.0);
        // рядом с соседом встаёт вровень, с тем же просветом
        let one = card((503.0, 317.0), Size::S);
        assert_eq!(land((664.0, 325.0), Size::S, &s, &[one]), (671.0, 317.0));
        // занято: ложится рядом, а не поверх
        let to = land((510.0, 330.0), Size::S, &s, &[one]);
        assert!(clear(card(to, Size::S), &[one]) && to != (503.0, 317.0));
    }

    #[test]
    fn first_place() {
        let s = screen(1920, 1032, 1.0);
        let mut all = Vec::new();
        for size in [Size::S, Size::M, Size::L, Size::S, Size::M, Size::S, Size::L, Size::M] {
            let at = first(size, &s, &all).expect("место есть");
            assert!(clear(card(at, size), &all));
            all.push(card(at, size));
        }
        assert_eq!((all[0].x, all[0].y), (1748.0, 20.0), "первая в правом верхнем углу");
        // стол полон
        let full: Vec<R> = (0..60).map(|n| card(((n % 12) as f32 * 160.0, (n / 12) as f32 * 160.0), Size::L)).collect();
        assert_eq!(first(Size::S, &s, &full), None);
        assert_eq!(land((500.0, 500.0), Size::S, &s, &full), (500.0, 500.0));
    }
}
