//! Плитки: значки разной формы, цвета и величины, собранные в один ряд, как на телефоне. Рисунки внутри одного размера
//! на глаз, а по желанию и одного цвета или прозрачные.
//! Сам рисунок не растягиваем и не ужимаем: размер ему задаст `shrink`, и он останется чётким. Меняется только то,
//! какая часть исходной картинки попадёт на плитку.

/// Доля картинки под плитку: вокруг остаётся немного воздуха, как у обычных значков.
const TILE: f32 = 0.94;
/// Сколько лучей пускаем из середины рисунка, чтобы узнать его край.
const RAYS: usize = 256;
const TURN: f32 = std::f32::consts::TAU;

/// Плитка под рисунком сверху и снизу: тёмная, белая и приглушённая, для чёрных рисунков в тёмной теме.
const DARK: [[f32; 3]; 2] = [[58.0, 52.0, 50.0], [36.0, 31.0, 30.0]];
const WHITE: [[f32; 3]; 2] = [[255.0, 253.0, 252.0], [238.0, 231.0, 229.0]];
const DULL: [[f32; 3]; 2] = [[206.0, 200.0, 198.0], [178.0, 171.0, 169.0]];

/// Чем красим плитку и рисунок.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dye {
    /// Свои цвета. `night`: тема тёмная, и плитка тоже.
    Own { night: bool },
    /// Все рисунки одного цвета (0xRRGGBB) на тёмной плитке.
    One(u32),
    /// Светлые рисунки на прозрачной плитке.
    Glass,
}

impl Dye {
    /// Число для просьбы о значках: 0 значит «без плитки».
    pub fn code(self) -> u32 {
        match self {
            Dye::Own { night } => 1 + night as u32,
            Dye::Glass => 3,
            Dye::One(c) => 1 << 24 | c & 0xffffff,
        }
    }

    pub fn from(code: u32) -> Option<Dye> {
        match code {
            1 | 2 => Some(Dye::Own { night: code == 2 }),
            3 => Some(Dye::Glass),
            c if c >> 24 == 1 => Some(Dye::One(c & 0xffffff)),
            _ => None,
        }
    }
}

/// Какую долю плитки занимает длинная сторона рисунка. Сплошной квадрат на глаз больше креста той же ширины,
/// поэтому ему места меньше. `fill`: сколько своего квадрата рисунок закрывает.
fn share(fill: f32) -> f32 {
    0.74 - 0.13 * ((fill - 0.35) / 0.6).clamp(0.0, 1.0)
}

fn light(p: &[u8]) -> f32 {
    p[0] as f32 * 0.114 + p[1] as f32 * 0.587 + p[2] as f32 * 0.299
}

/// Насколько край плитки закрывает точку. Форма как у значков на телефоне: углы скруглены плавно, без стыка с прямой.
fn cover(dx: f32, dy: f32, half: f32) -> f32 {
    let (u, v) = ((dx / half).abs(), (dy / half).abs());
    if u > 1.05 || v > 1.05 {
        return 0.0;
    }
    let five = |v: f32| v * v * v * v * v;
    ((1.0 - (five(u) + five(v)).powf(0.2)) * half + 0.5).clamp(0.0, 1.0)
}

/// Исходный значок и что про него удалось понять.
struct Art<'a> {
    px: &'a [u8],
    n: usize,
    /// Середина и длинная сторона всего непрозрачного.
    mid: (f32, f32),
    long: f32,
    /// Край по кругу: как далеко рисунок ещё непрозрачный и какого он там цвета.
    rays: Vec<(f32, [f32; 3])>,
    /// Круг или квадрат без просветов по краю: сам заполнит плитку.
    full: bool,
}

/// Рисунок на одноцветной подложке самого значка: самолётик на голубом круге.
struct Sign {
    mid: (f32, f32),
    long: f32,
    fill: f32,
    /// Насколько точка отличается от подложки, 0..1.
    on: Vec<f32>,
}

impl Art<'_> {
    fn read(px: &[u8], side: u32) -> Option<Art<'_>> {
        let n = side as usize;
        let at = |x: usize, y: usize| &px[(y * n + x) * 4..][..4];
        let (mut l, mut t, mut r, mut b) = (n, n, 0, 0);
        for y in 0..n {
            for x in 0..n {
                if at(x, y)[3] > 32 {
                    (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
                }
            }
        }
        if l >= r {
            return None;
        }
        let long = (r - l).max(b - t) as f32;
        let (cx, cy) = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0);
        let rays: Vec<(f32, [f32; 3])> = (0..RAYS)
            .map(|k| {
                let (s, c) = (k as f32 / RAYS as f32 * TURN).sin_cos();
                let look = |d: f32| {
                    let (x, y) = (cx + c * d, cy + s * d);
                    (x >= 0.0 && y >= 0.0 && x < n as f32 && y < n as f32).then(|| at(x as usize, y as usize)).filter(|p| p[3] >= 245)
                };
                let mut far = long * 0.72;
                while far > 0.0 && look(far).is_none() {
                    far -= 0.5;
                }
                // самый край бывает обведён или сглажен: цвет берём чуть глубже
                let p = look(far - long * 0.03).or_else(|| look(far)).unwrap_or(&[0; 4]);
                (far, [p[0] as f32, p[1] as f32, p[2] as f32])
            })
            .collect();
        let solid = rays.iter().all(|r| r.0 >= long * 0.44);
        let mut a = Art { px, n, mid: (cx, cy), long, rays, full: false };
        a.full = solid && (a.whole() || a.even());
        Some(a)
    }

    /// Квадрат, пусть и со скруглёнными углами: почти вся плитка уже закрыта. Круг и сумка с ручкой не в счёт.
    fn whole(&self) -> bool {
        let (mut all, mut seen) = (0, 0);
        let half = self.long / 2.0 - 1.0;
        for y in 0..self.long as usize {
            for x in 0..self.long as usize {
                let (dx, dy) = (x as f32 + 0.5 - self.long / 2.0, y as f32 + 0.5 - self.long / 2.0);
                if cover(dx, dy, half) > 0.5 {
                    all += 1;
                    seen += (self.at(self.mid.0 + dx, self.mid.1 + dy)[3] >= 245) as usize;
                }
            }
        }
        seen * 100 >= all * 96
    }

    /// Цвет по краю меняется плавно: его можно продолжить до углов плитки.
    fn even(&self) -> bool {
        let gap = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max);
        (0..RAYS).all(|k| gap(&self.rays[k].1, &self.rays[(k + 1) % RAYS].1) < 30.0)
    }

    fn at(&self, x: f32, y: f32) -> &[u8] {
        let (x, y, n) = (x.floor(), y.floor(), self.n as f32);
        if x >= 0.0 && y >= 0.0 && x < n && y < n { &self.px[(y as usize * self.n + x as usize) * 4..][..4] } else { &[0; 4] }
    }

    /// Луч в эту сторону от середины: расстояние до края и цвет там.
    fn rim(&self, dx: f32, dy: f32) -> (f32, [f32; 3]) {
        let k = dy.atan2(dx).rem_euclid(TURN) / TURN * RAYS as f32;
        let (a, b, f) = (&self.rays[k as usize % RAYS], &self.rays[(k as usize + 1) % RAYS], k.fract());
        (a.0.min(b.0), [0, 1, 2].map(|c| a.1[c] + (b.1[c] - a.1[c]) * f))
    }

    /// Найти рисунок на подложке. Подложка бывает и с переливом: её цвет в точке берём между краями той же строки.
    fn sign(&self) -> Option<Sign> {
        if !self.full || !self.even() {
            return None;
        }
        let (n, (cx, cy)) = (self.n, self.mid);
        let mut on = vec![0f32; n * n];
        let mut row = Vec::with_capacity(n);
        for y in 0..n {
            row.clear();
            row.extend((0..n).filter(|x| {
                let (dx, dy) = (*x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                self.at(*x as f32, y as f32)[3] >= 245 && dx.hypot(dy) < self.rim(dx, dy).0 - self.long * 0.035
            }));
            let (Some(a), Some(b)) = (row.first().copied(), row.last().copied()) else { continue };
            let (p, q) = (self.at(a as f32, y as f32), self.at(b as f32, y as f32));
            for x in row.iter().copied() {
                let (f, own) = ((x - a) as f32 / (b - a).max(1) as f32, self.at(x as f32, y as f32));
                on[y * n + x] = (0..3).map(|c| (own[c] as f32 - (p[c] as f32 + (q[c] as f32 - p[c] as f32) * f)).abs()).fold(0.0, f32::max);
            }
        }
        let mut strong: Vec<f32> = on.iter().copied().filter(|v| *v > 40.0).collect();
        if strong.len() < (self.long * self.long * 0.012) as usize {
            return None;
        }
        strong.sort_by(f32::total_cmp);
        let peak = strong[strong.len() * 7 / 10].max(48.0) * 0.92;
        // одинокие точки по краю рисунка не меряем
        let (mut cols, mut rows, mut seen) = (vec![0usize; n], vec![0usize; n], 0usize);
        for (i, v) in on.iter_mut().enumerate() {
            *v = ((*v - 12.0) / (peak - 12.0)).clamp(0.0, 1.0);
            if *v > 0.5 {
                (cols[i % n], rows[i / n], seen) = (cols[i % n] + 1, rows[i / n] + 1, seen + 1);
            }
        }
        let ends = |all: &[usize]| Some((all.iter().position(|c| *c > 1)? as f32, all.iter().rposition(|c| *c > 1)? as f32 + 1.0));
        let ((l, r), (t, b)) = (ends(&cols)?, ends(&rows)?);
        let long = (r - l).max(b - t);
        // рисунок от края до края: это уже картинка, а не знак на подложке
        (long < self.long * 0.88).then(|| Sign { mid: ((l + r) / 2.0, (t + b) / 2.0), long, fill: seen as f32 / (long * long), on })
    }

    /// По чему отличать части рисунка, когда он весь одного цвета, и крайние значения этого, без редких точек.
    /// Обычно по яркости, а у пёстрого из одинаково ярких цветов по той краске, которой они отличаются.
    fn span(&self) -> (fn(&[u8]) -> f32, f32, f32) {
        let ends = |f: fn(&[u8]) -> f32| {
            let mut all: Vec<f32> = self.px.chunks_exact(4).filter(|p| p[3] > 200).map(f).collect();
            all.sort_by(f32::total_cmp);
            let edge = all.len() / 25;
            if all.is_empty() { (f, 0.0, 0.0) } else { (f, all[edge], all[all.len() - 1 - edge]) }
        };
        let own = ends(light);
        if own.2 - own.1 >= 48.0 {
            return own;
        }
        let parts: [fn(&[u8]) -> f32; 3] = [|p| p[0] as f32, |p| p[1] as f32, |p| p[2] as f32];
        parts.map(ends).into_iter().filter(|e| e.2 - e.1 > 110.0).max_by(|a, b| (a.2 - a.1).total_cmp(&(b.2 - b.1))).unwrap_or(own)
    }

    /// Какая плитка нужна под рисунок в своих цветах. Светлый на белом пропал бы, а чёрный на тёмном.
    fn ground(&self, night: bool) -> [[f32; 3]; 2] {
        let (mut light, mut dark, mut seen) = (0f32, 0f32, 0f32);
        for p in self.px.chunks_exact(4).filter(|p| p[3] > 128) {
            let (hi, lo) = (p[..3].iter().max().unwrap(), p[..3].iter().min().unwrap());
            light += (*hi > 200 && hi - lo < 40) as u8 as f32;
            dark += (*hi < 80) as u8 as f32;
            seen += 1.0;
        }
        match night {
            true if dark > seen * 0.6 => DULL,
            false if light <= seen * 0.6 => WHITE,
            _ => DARK,
        }
    }
}

/// Увеличить в целое число раз, сглаживая между точками.
fn grow(px: &[u8], n: usize, by: usize) -> (Vec<u8>, u32) {
    let big = n * by;
    // между какими точками стоит новая и насколько ближе ко второй
    let place = |v: usize| {
        let at = ((v as f32 + 0.5) / by as f32 - 0.5).clamp(0.0, n as f32 - 1.0);
        (at as usize, (at as usize + 1).min(n - 1), at.fract())
    };
    let mut out = Vec::with_capacity(big * big * 4);
    for y in 0..big {
        let (t, b, v) = place(y);
        for x in 0..big {
            let (l, r, u) = place(x);
            for c in 0..4 {
                let at = |x: usize, y: usize| px[(y * n + x) * 4 + c] as f32;
                let (up, low) = (at(l, t) + (at(r, t) - at(l, t)) * u, at(l, b) + (at(r, b) - at(l, b)) * u);
                out.push((up + (low - up) * v).round() as u8);
            }
        }
    }
    (out, big as u32)
}

/// Значок любой формы на плитке со скруглёнными углами. Цвет умножен на прозрачность.
pub fn plate(px: &[u8], side: u32, dye: Dye) -> (Vec<u8>, u32) {
    // маленький старый значок сначала увеличиваем: иначе и плитка под ним вышла бы меньше соседних
    let big = (side < 128 && side > 0).then(|| grow(px, side as usize, 192usize.div_ceil(side as usize)));
    let (px, side) = big.as_ref().map_or((px, side), |b| (&b.0[..], b.1));
    let Some(a) = Art::read(px, side) else { return (px.to_vec(), side) };
    let sign = a.sign();
    let own = matches!(dye, Dye::Own { .. });
    // середина рисунка встаёт на середину плитки; знак на своей подложке сдвигаем вполовину: его место выбирал художник
    let (mid, tile) = match &sign {
        Some(s) => (((a.mid.0 + s.mid.0) / 2.0, (a.mid.1 + s.mid.1) / 2.0), (s.long / share(s.fill)).clamp(a.long * 0.64, a.long * 1.3)),
        None if a.full && own => (a.mid, a.long - 2.0),
        None => {
            let seen = px.chunks_exact(4).filter(|p| p[3] > 128).count() as f32;
            (a.mid, a.long / share(seen / (a.long * a.long)))
        }
    };
    let big = (tile / TILE).ceil() as usize;
    let (half, core) = (tile / 2.0, big as f32 / 2.0);
    let ground = match dye {
        Dye::Own { night } => a.ground(night),
        Dye::One(c) => DARK.map(|g| [0, 1, 2].map(|i| g[i] * 0.86 + (c >> (8 * i) & 255) as f32 * 0.1)),
        Dye::Glass => [[255.0; 3]; 2],
    };
    let ink = match dye {
        Dye::One(c) => [0, 1, 2].map(|i| (c >> (8 * i) & 255) as f32),
        _ => [255.0; 3],
    };
    let (tone, low, high) = a.span();
    let mut out = vec![0u8; big * big * 4];
    for y in 0..big {
        let f = y as f32 / big as f32;
        for x in 0..big {
            let (dx, dy) = (x as f32 + 0.5 - core, y as f32 + 0.5 - core);
            let edge = cover(dx, dy, half);
            if edge <= 0.0 {
                continue;
            }
            // та же точка на исходной картинке и как далеко она от её середины
            let (sx, sy) = ((mid.0 + dx).floor(), (mid.1 + dy).floor());
            let (ax, ay) = (sx + 0.5 - a.mid.0, sy + 0.5 - a.mid.1);
            let art = a.at(sx, sy);
            let back = [0, 1, 2].map(|c| ground[0][c] + (ground[1][c] - ground[0][c]) * f);
            let o = &mut out[(y * big + x) * 4..][..4];
            if own {
                let under = if a.full { a.rim(ax, ay).1 } else { back };
                let rest = 1.0 - art[3] as f32 / 255.0;
                (0..3).for_each(|c| o[c] = ((art[c] as f32 + under[c] * rest) * edge).round().clamp(0.0, 255.0) as u8);
                o[3] = (edge * 255.0).round() as u8;
            } else {
                let on = match &sign {
                    Some(s) if sx >= 0.0 && sy >= 0.0 && sx < side as f32 && sy < side as f32 => s.on[sy as usize * a.n + sx as usize],
                    Some(_) => 0.0,
                    None => {
                        let seen = art[3] as f32 / 255.0 * if a.full { cover(ax, ay, a.long / 2.0 - 1.0) } else { 1.0 };
                        // разноцветный рисунок остаётся узнаваемым: светлое ярче, тёмное тише
                        let part = if high - low < 48.0 { 1.0 } else { 0.34 + 0.66 * ((tone(art) * 255.0 / (art[3] as f32).max(1.0) - low) / (high - low)).clamp(0.0, 1.0) };
                        seen * part
                    }
                };
                // у стекла видна сама плитка: сверху светлее, и по краю блик
                let glass = if dye == Dye::Glass { 0.2 - 0.09 * f + (1.0 - cover(dx, dy, half - tile * 0.018)) * (0.3 - 0.24 * f) } else { 1.0 };
                let all = on + glass * (1.0 - on);
                (0..3).for_each(|c| o[c] = ((ink[c] * on + back[c] * glass * (1.0 - on)) * edge).round().clamp(0.0, 255.0) as u8);
                o[3] = (all * edge * 255.0).round() as u8;
            }
            (0..3).for_each(|c| o[c] = o[c].min(o[3]));
        }
    }
    (out, big as u32)
}

#[cfg(test)]
mod tests {
    use super::super::shrink;
    use super::*;

    const DAY: Dye = Dye::Own { night: false };
    const DUSK: Dye = Dye::Own { night: true };

    /// Картинка 256 на 256 по правилу «цвет в точке».
    fn draw(f: impl Fn(f32, f32) -> Option<[u8; 3]>) -> Vec<u8> {
        (0..256 * 256).flat_map(|n| f((n % 256) as f32 - 127.5, (n / 256) as f32 - 127.5).map_or([0; 4], |c| [c[0], c[1], c[2], 255])).collect()
    }

    fn dot(p: &(Vec<u8>, u32), x: f32, y: f32) -> [u8; 4] {
        let s = p.1 as f32;
        let n = ((y * s) as usize * p.1 as usize + (x * s) as usize) * 4;
        p.0[n..n + 4].try_into().unwrap()
    }

    #[test]
    fn shapes() {
        let plate = |px: &[u8], side: u32| super::plate(px, side, DAY);
        // одноцветный круг растекается на всю плитку: угол того же цвета, а за плиткой пусто
        let round = plate(&draw(|x, y| (x * x + y * y < 120.0 * 120.0).then_some([200, 120, 30])), 256);
        assert_eq!((dot(&round, 0.15, 0.15), dot(&round, 0.5, 0.5), dot(&round, 0.01, 0.01)), ([200, 120, 30, 255], [200, 120, 30, 255], [0; 4]));
        // круг из разных цветов ложится на белую плитку поменьше
        let motley = plate(&draw(|x, y| (x * x + y * y < 120.0 * 120.0).then_some(if x < 0.0 { [30, 30, 220] } else { [40, 200, 40] })), 256);
        assert!(dot(&motley, 0.15, 0.15)[..3].iter().all(|c| *c > 225) && dot(&motley, 0.3, 0.5) == [30, 30, 220, 255], "{:?}", dot(&motley, 0.15, 0.15));
        // квадрат остаётся собой, только со скруглёнными углами
        let square = plate(&draw(|x, y| (x.abs() < 118.0 && y.abs() < 118.0).then_some(if y < 0.0 { [10, 10, 10] } else { [240, 200, 100] })), 256);
        assert_eq!((dot(&square, 0.5, 0.2), dot(&square, 0.5, 0.8), dot(&square, 0.04, 0.04)[3]), ([10, 10, 10, 255], [240, 200, 100, 255], 0));
        assert_eq!((dot(&square, 0.5, 0.06), dot(&square, 0.06, 0.6)), ([10, 10, 10, 255], [240, 200, 100, 255]), "до самых краёв плитки");
        // белый рисунок с просветами: плитка тёмная
        let star = plate(&draw(|x, y| (x.abs() < 14.0 && y.abs() < 100.0 || y.abs() < 14.0 && x.abs() < 100.0).then_some([255; 3])), 256);
        assert!(dot(&star, 0.25, 0.25)[0] < 70 && dot(&star, 0.5, 0.5) == [255; 4]);
        // в тёмной теме плитка тёмная, а под чёрным рисунком приглушённая: белых квадратов нет
        let cross = |c: [u8; 3]| draw(move |x, y| (x.abs() < 14.0 && y.abs() < 100.0 || y.abs() < 14.0 && x.abs() < 100.0).then_some(c));
        let under = |c, dye| dot(&super::plate(&cross(c), 256, dye), 0.25, 0.25)[0];
        assert!(under([40, 90, 230], DUSK) < 70 && under([255; 3], DUSK) < 70 && under([40, 90, 230], DAY) > 225);
        assert!((160..215).contains(&under([10; 3], DUSK)) && under([10; 3], DAY) > 225);
        // пустая картинка не ломается, а маленькая стоит на такой же плитке, как большие
        assert!(plate(&[0; 64 * 4], 8).0.iter().all(|v| *v == 0));
        assert!(plate(&[90; 48 * 48 * 4], 48).1 >= 128);
    }

    /// Ширина рисунка в долях плитки: сколько точек средней строки не похожи на плитку рядом с краем.
    fn wide(p: &(Vec<u8>, u32)) -> f32 {
        let by = dot(p, 0.12, 0.5);
        let on = |x: usize| dot(p, x as f32 / 400.0, 0.5).iter().zip(&by).any(|(a, b)| a.abs_diff(*b) > 60);
        let all: Vec<usize> = (40..360).filter(|x| on(*x)).collect();
        (all.last().unwrap() - all[0]) as f32 / 400.0
    }

    #[test]
    fn one_size() {
        // мелкий знак на круге, крупный на квадрате, на подложке с переливом и сам по себе: на плитке все одинаковые
        let on = |r: f32, back: fn(f32, f32) -> Option<[u8; 3]>| draw(move |x, y| if x.abs() < r && y.abs() < r * 0.4 || y.abs() < r && x.abs() < r * 0.4 { Some([250; 3]) } else { back(x, y) });
        let disc = |x: f32, y: f32| (x * x + y * y < 120.0 * 120.0).then_some([200, 120, 30]);
        let glow = |x: f32, y: f32| (x * x + y * y < 120.0 * 120.0).then_some([200, (100.0 + y * 0.5) as u8, 30]);
        let block = |x: f32, y: f32| (x.abs() < 118.0 && y.abs() < 118.0).then_some([60, 40, 160]);
        for dye in [DAY, DUSK, Dye::Glass, Dye::One(0x6ea8ff)] {
            let all: Vec<f32> = [on(56.0, disc), on(70.0, block), on(58.0, glow), on(100.0, |_, _| None)].iter().map(|p| wide(&plate(p, 256, dye))).collect();
            assert!(all.iter().all(|w| (w / TILE - share(0.64)).abs() < 0.02), "{dye:?}: {all:?}");
        }
        // совсем мелкий знак не раздуваем: подложку резать дальше некуда
        assert!(wide(&plate(&on(20.0, disc), 256, DAY)) < 0.3);
    }

    #[test]
    fn dyes() {
        let disc = draw(|x, y| if x.abs() < 60.0 && y.abs() < 60.0 { Some([250; 3]) } else { (x * x + y * y < 120.0 * 120.0).then_some([200, 120, 30]) });
        // одним цветом: рисунок нужного цвета, а плитка тёмная, какой бы ни была подложка
        let one = plate(&disc, 256, Dye::One(0xff8040));
        assert_eq!(dot(&one, 0.5, 0.5), [0x40, 0x80, 0xff, 255]);
        assert!(dot(&one, 0.15, 0.5)[..3].iter().all(|c| *c < 90) && dot(&one, 0.15, 0.5)[3] == 255);
        // прозрачные: рисунок белый, под ним стекло
        let glass = plate(&disc, 256, Dye::Glass);
        assert_eq!(dot(&glass, 0.5, 0.5), [255; 4]);
        let g = dot(&glass, 0.15, 0.5);
        assert!((25..70).contains(&g[3]) && g[0] == g[3], "{g:?}");
        // картинка от края до края остаётся узнаваемой: тёмное тише светлого, и величиной она как все
        let photo = plate(&draw(|x, y| (x.abs() < 118.0 && y.abs() < 118.0).then_some(if y < 0.0 { [10, 10, 10] } else { [240, 200, 100] })), 256, Dye::Glass);
        assert!(dot(&photo, 0.5, 0.3)[3] + 60 < dot(&photo, 0.5, 0.7)[3] && dot(&photo, 0.12, 0.5)[3] < 70);
        // красное и зелёное одной яркости не сливаются
        let motley = plate(&draw(|x, y| (x * x + y * y < 120.0 * 120.0).then_some(if x < 0.0 { [30, 60, 220] } else { [40, 130, 40] })), 256, Dye::Glass);
        assert!(dot(&motley, 0.4, 0.5)[3] > dot(&motley, 0.6, 0.5)[3] + 60);
        // просьба о значках туда и обратно
        for d in [DAY, DUSK, Dye::Glass, Dye::One(0), Dye::One(0xff8040)] {
            assert_eq!(Dye::from(d.code()), Some(d));
        }
        assert_eq!([0, 4, 0xff000000].map(Dye::from), [None; 3]);
    }

    /// Настоящие значки до и после, по строке на каждый вид: `OSTROVOK_ICONS` имена программ через `|` (нет: сколько
    /// поместится), `OSTROVOK_SHEET` куда сложить картинку.
    #[test]
    #[ignore]
    fn plates() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let want: Vec<String> = std::env::var("OSTROVOK_ICONS").unwrap_or_default().split('|').filter(|s| !s.is_empty()).map(String::from).collect();
        let list: Vec<_> = crate::start::apps().unwrap().into_iter().filter(|a| want.is_empty() || want.contains(&a.name)).take(20).collect();
        const S: usize = 72;
        let looks = [None, Some(DUSK), Some(DAY), Some(Dye::One(0x6ea8ff)), Some(Dye::Glass)];
        let (wide, tall) = (list.len() * (S + 12), looks.len() * (S + 12));
        let mut sheet = [70u8, 48, 34, 255].repeat(wide * tall);
        for (n, app) in list.iter().enumerate() {
            let Some((px, side)) = crate::start::icon(&app.item) else { continue };
            let sign = Art::read(&px, side).map(|a| (a.full, a.sign().map(|s| (s.long / a.long, s.fill))));
            println!("{n} {}: {sign:?}", app.name);
            for (row, look) in looks.iter().enumerate() {
                let p = look.map_or_else(|| shrink(&px, side, S as u32), |d| { let p = plate(&px, side, d); shrink(&p.0, p.1, S as u32) });
                for y in 0..p.1 as usize {
                    for x in 0..p.1 as usize {
                        let (s, d) = ((y * p.1 as usize + x) * 4, ((row * (S + 12) + 6 + y) * wide + n * (S + 12) + 6 + x) * 4);
                        let rest = 255 - p.0[s + 3] as u32;
                        (0..3).for_each(|c| sheet[d + c] = (p.0[s + c] as u32 + sheet[d + c] as u32 * rest / 255).min(255) as u8);
                    }
                }
            }
        }
        let mut file = b"BM".to_vec();
        [54 + sheet.len() as u32, 0, 54, 40, wide as u32, (tall as i32).wrapping_neg() as u32, 32 << 16 | 1, 0, 0, 0, 0, 0, 0].iter().for_each(|v| file.extend(v.to_le_bytes()));
        file.extend(sheet);
        std::fs::write(std::env::var("OSTROVOK_SHEET").unwrap(), file).unwrap();
    }
}
