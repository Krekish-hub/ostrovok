//! QR-код по ISO/IEC 18004: байты, размеры от 1 до 20 (это 858 букв), исправление ошибок L или M. Интернет не нужен.

/// Сколько в каждом блоке байт для исправления и сколько самих блоков: по размерам, сначала L, потом M.
const FIX: [[(usize, usize); 20]; 2] = [
    [(7, 1), (10, 1), (15, 1), (20, 1), (26, 1), (18, 2), (20, 2), (24, 2), (30, 2), (18, 4), (20, 4), (24, 4), (26, 4), (30, 4), (22, 6), (24, 6), (28, 6), (30, 6), (28, 7), (28, 8)],
    [(10, 1), (16, 1), (26, 1), (18, 2), (24, 2), (16, 4), (18, 4), (22, 4), (22, 5), (26, 5), (30, 5), (22, 8), (22, 9), (24, 9), (24, 10), (28, 10), (28, 11), (26, 13), (26, 14), (26, 16)],
];
/// Середины малых квадратов, по которым камера выпрямляет картинку. Нули: пусто.
const MARKS: [[usize; 4]; 20] = [
    [0; 4], [6, 18, 0, 0], [6, 22, 0, 0], [6, 26, 0, 0], [6, 30, 0, 0], [6, 34, 0, 0], [6, 22, 38, 0], [6, 24, 42, 0], [6, 26, 46, 0], [6, 28, 50, 0],
    [6, 30, 54, 0], [6, 32, 58, 0], [6, 34, 62, 0], [6, 26, 46, 66], [6, 26, 48, 70], [6, 26, 50, 74], [6, 30, 54, 78], [6, 30, 56, 82], [6, 30, 58, 86], [6, 34, 62, 90],
];

#[derive(Clone, PartialEq, Debug)]
pub struct Code {
    pub side: usize,
    dark: Vec<bool>,
}

impl Code {
    pub fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.side + x]
    }
}

/// Код с этими словами. None: пусто или слишком длинно.
pub fn make(text: &str) -> Option<Code> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    // M терпит больше грязи и бликов, но длинную ссылку лучше сделать крупнее, чем надёжнее
    let fit = |level: usize, sizes: std::ops::RangeInclusive<usize>| sizes.clone().find(|v| bytes.len() <= room(*v, level)).map(|v| (v, level));
    let (v, level) = fit(1, 1..=8).or_else(|| fit(0, 1..=20))?;
    let words = spread(&packed(bytes, v, level), v, level);
    let blank = Sheet::new(v);
    let one = |mask: u8| {
        let mut s = blank.clone();
        s.write(&words, mask);
        s.sign(level, mask);
        s
    };
    let best = (0..8).map(one).min_by_key(Sheet::noise)?;
    Some(Code { side: best.side, dark: best.dark })
}

/// Сколько всего байт помещается на листе размера `v`.
fn all(v: usize) -> usize {
    Sheet::new(v).own.iter().filter(|o| !**o).count() / 8
}

/// Сколько из них под сами слова: четыре бита уходят на вид записи, ещё 8 или 16 на длину.
fn room(v: usize, level: usize) -> usize {
    let (fix, many) = FIX[level][v - 1];
    all(v) - fix * many - if v < 10 { 2 } else { 3 }
}

/// Вид записи, длина, сами байты и заполнитель до конца.
fn packed(text: &[u8], v: usize, level: usize) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let mut put = |n: usize, long: usize| bits.extend((0..long).rev().map(|i| n >> i & 1 == 1));
    put(4, 4);
    put(text.len(), if v < 10 { 8 } else { 16 });
    text.iter().for_each(|b| put(*b as usize, 8));
    // конец записи: четыре нуля, ими же добираем до целого байта
    put(0, 4);
    let mut out: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |n, b| n << 1 | *b as u8)).collect();
    let (fix, many) = FIX[level][v - 1];
    let most = all(v) - fix * many;
    out.extend([0xec, 0x11].into_iter().cycle().take(most - out.len()));
    out
}

/// Умножение в поле из 256 чисел по модулю x⁸+x⁴+x³+x²+1.
fn times(a: u8, mut b: u8) -> u8 {
    let (mut a, mut out) = (a as u16, 0u16);
    while b > 0 {
        if b & 1 == 1 {
            out ^= a;
        }
        a <<= 1;
        if a & 0x100 != 0 {
            a ^= 0x11d;
        }
        b >>= 1;
    }
    out as u8
}

/// Байты Рида и Соломона: остаток от деления на многочлен с корнями 1, 2, 4, 8…
fn mend(data: &[u8], many: usize) -> Vec<u8> {
    let (mut by, mut root) = (vec![1u8], 1u8);
    for _ in 0..many {
        let mut next = vec![0; by.len() + 1];
        for (n, c) in by.iter().enumerate() {
            next[n] ^= c;
            next[n + 1] ^= times(*c, root);
        }
        (by, root) = (next, times(root, 2));
    }
    let mut rest = vec![0u8; many];
    for b in data {
        let k = b ^ rest[0];
        rest.rotate_left(1);
        rest[many - 1] = 0;
        rest.iter_mut().zip(&by[1..]).for_each(|(r, c)| *r ^= times(*c, k));
    }
    rest
}

/// Делит на блоки и перемешивает: царапина заденет каждый понемногу. Последние блоки бывают на байт длиннее.
fn spread(data: &[u8], v: usize, level: usize) -> Vec<u8> {
    let (fix, many) = FIX[level][v - 1];
    let (short, long) = (data.len() / many, data.len() % many);
    let mut rest = data;
    let blocks: Vec<&[u8]> = (0..many).map(|n| {
        let (own, next) = rest.split_at(short + (n >= many - long) as usize);
        rest = next;
        own
    }).collect();
    let fixes: Vec<Vec<u8>> = blocks.iter().map(|b| mend(b, fix)).collect();
    let mut out: Vec<u8> = (0..=short).flat_map(|n| blocks.iter().filter_map(move |b| b.get(n).copied())).collect();
    out.extend((0..fix).flat_map(|n| fixes.iter().map(move |f| f[n])));
    out
}

/// Лист: какие клетки тёмные и какие заняты разметкой.
#[derive(Clone)]
struct Sheet {
    side: usize,
    dark: Vec<bool>,
    own: Vec<bool>,
}

impl Sheet {
    /// Пустой лист с разметкой размера `v`.
    fn new(v: usize) -> Sheet {
        let side = v * 4 + 17;
        let mut s = Sheet { side, dark: vec![false; side * side], own: vec![false; side * side] };
        // пунктир, по которому считают клетки
        for n in 0..side {
            s.set(n, 6, n % 2 == 0);
            s.set(6, n, n % 2 == 0);
        }
        // большие квадраты в трёх углах со светлой каймой
        for (x, y) in [(3, 3), (side - 4, 3), (3, side - 4)] {
            for (dx, dy) in (-4i32..=4).flat_map(|y| (-4i32..=4).map(move |x| (x, y))) {
                let (x, y) = (x as i32 + dx, y as i32 + dy);
                if (0..side as i32).contains(&x) && (0..side as i32).contains(&y) {
                    s.set(x as usize, y as usize, !matches!(dx.abs().max(dy.abs()), 2 | 4));
                }
            }
        }
        // малые квадраты: везде, где нет больших
        let marks: Vec<usize> = MARKS[v - 1].into_iter().filter(|m| *m > 0).collect();
        for (x, y) in marks.iter().flat_map(|x| marks.iter().map(move |y| (*x, *y))) {
            if (x, y) == (6, 6) || (x, y) == (6, side - 7) || (x, y) == (side - 7, 6) {
                continue;
            }
            for (dx, dy) in (0..5).flat_map(|y| (0..5).map(move |x| (x, y))) {
                s.set(x + dx - 2, y + dy - 2, dx % 4 == 0 || dy % 4 == 0 || (dx, dy) == (2, 2));
            }
        }
        // место под подпись, сама она зависит от маски
        s.sign(0, 0);
        if v >= 7 {
            let bits = (v as u32) << 12 | left(v as u32, 0x1f25, 12);
            for n in 0..18 {
                let (a, b) = (side - 11 + n % 3, n / 3);
                s.set(a, b, bits >> n & 1 == 1);
                s.set(b, a, bits >> n & 1 == 1);
            }
        }
        s
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        let n = y * self.side + x;
        (self.dark[n], self.own[n]) = (dark, true);
    }

    /// Подпись дважды: сколько ошибок исправит и какая маска.
    fn sign(&mut self, level: usize, mask: u8) {
        // у L в подписи единица, у M ноль
        let data = ((level == 0) as u32) << 3 | mask as u32;
        let bits = (data << 10 | left(data, 0x537, 10)) ^ 0x5412;
        let side = self.side;
        for n in 0..15 {
            let dark = bits >> n & 1 == 1;
            let near = match n {
                0..=5 => (8, n),
                6 | 7 => (8, n + 1),
                8 => (7, 8),
                _ => (14 - n, 8),
            };
            self.set(near.0, near.1, dark);
            let far = if n < 8 { (side - 1 - n, 8) } else { (8, side - 15 + n) };
            self.set(far.0, far.1, dark);
        }
        self.set(8, side - 8, true);
    }

    /// Байты змейкой: столбцами по два справа налево, вверх и вниз. Маска переворачивает клетки по узору.
    fn write(&mut self, words: &[u8], mask: u8) {
        let mut bits = words.iter().flat_map(|w| (0..8).rev().map(move |i| w >> i & 1 == 1));
        let (mut right, mut up) = (self.side - 1, true);
        loop {
            for n in 0..self.side {
                let y = if up { self.side - 1 - n } else { n };
                for x in [right, right - 1] {
                    if !self.own[y * self.side + x] {
                        // лишние клетки в конце светлые
                        self.dark[y * self.side + x] = bits.next().unwrap_or(false) ^ turned(mask, x, y);
                    }
                }
            }
            up = !up;
            // столбец пунктира пропускаем целиком
            right = match right {
                8 => 5,
                n if n < 3 => return,
                n => n - 2,
            };
        }
    }

    /// Насколько картинка может сбить камеру: длинные полосы, сплошные пятна, ложные углы, перевес тёмного.
    fn noise(&self) -> u32 {
        let side = self.side;
        let mut all = 0;
        for lying in [true, false] {
            let at = |line: usize, n: usize| if lying { self.dark[line * side + n] } else { self.dark[n * side + line] };
            for line in 0..side {
                let mut run = 1;
                for n in 1..=side {
                    if n < side && at(line, n) == at(line, n - 1) {
                        run += 1;
                        continue;
                    }
                    if run >= 5 {
                        all += run - 2;
                    }
                    run = 1;
                }
                // 1:1:3:1:1, а рядом четыре светлые
                const CORNER: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
                for n in 0..=side - 11 {
                    let same = |back: bool| (0..11).all(|i| at(line, n + i) == CORNER[if back { 10 - i } else { i }]);
                    all += 40 * (same(false) as u32 + same(true) as u32);
                }
            }
        }
        for (x, y) in (1..side).flat_map(|y| (1..side).map(move |x| (x, y))) {
            let c = self.dark[y * side + x];
            all += 3 * ([(x - 1, y), (x, y - 1), (x - 1, y - 1)].iter().all(|(x, y)| self.dark[y * side + x] == c)) as u32;
        }
        let dark = self.dark.iter().filter(|d| **d).count() as i32;
        let part = dark * 100 / (side * side) as i32;
        all + ((part - 50).abs() / 5) as u32 * 10
    }
}

/// Остаток от деления на многочлен `by` степени `long`: по нему камера проверит подпись.
fn left(data: u32, by: u32, long: u32) -> u32 {
    let mut rest = data << long;
    for n in (long..32).rev() {
        if rest >> n & 1 == 1 {
            rest ^= by << (n - long);
        }
    }
    rest
}

fn turned(mask: u8, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прочитать код обратно, как это делает телефон: подпись, маска, блоки, проверка каждого, слова.
    fn read(c: &Code) -> Option<String> {
        let v = (c.side - 17) / 4;
        let sheet = Sheet::new(v);
        let sign = (0..15).fold(0u32, |all, n| {
            let (x, y) = match n { 0..=5 => (8, n), 6 | 7 => (8, n + 1), 8 => (7, 8), _ => (14 - n, 8) };
            all | (c.at(x, y) as u32) << n
        }) ^ 0x5412;
        let (level, mask) = ((sign >> 13 == 0) as usize, (sign >> 10 & 7) as u8);
        assert_eq!(left(sign >> 10, 0x537, 10), sign & 0x3ff);
        // та же змейка
        let (mut bits, mut right, mut up) = (Vec::new(), c.side as i32 - 1, true);
        while right > 0 {
            right -= (right == 6) as i32;
            for n in 0..c.side {
                let y = if up { c.side - 1 - n } else { n };
                for x in [right as usize, right as usize - 1] {
                    if !sheet.own[y * c.side + x] {
                        bits.push(c.at(x, y) ^ turned(mask, x, y));
                    }
                }
            }
            (up, right) = (!up, right - 2);
        }
        let words: Vec<u8> = bits.chunks_exact(8).map(|c| c.iter().fold(0, |n, b| n << 1 | *b as u8)).collect();
        let (fix, many) = FIX[level][v - 1];
        let data = words.len() - fix * many;
        let (short, long) = (data / many, data % many);
        let mut blocks = vec![Vec::new(); many];
        let mut at = words.iter();
        for n in 0..=short {
            blocks.iter_mut().enumerate().filter(|(b, _)| n < short || *b >= many - long).for_each(|(_, b)| b.push(*at.next().unwrap()));
        }
        let slices = blocks.clone();
        for _ in 0..fix {
            blocks.iter_mut().for_each(|b| b.push(*at.next().unwrap()));
        }
        // целый блок делится на каждый корень без остатка
        for b in &blocks {
            let mut root = 1;
            for _ in 0..fix {
                assert_eq!(b.iter().fold(0, |all, c| times(all, root) ^ c), 0);
                root = times(root, 2);
            }
        }
        let bits: Vec<bool> = slices.concat().iter().flat_map(|w| (0..8).rev().map(move |i| w >> i & 1 == 1)).collect();
        let mut from = 0;
        let mut take = |n: usize| {
            from += n;
            bits[from - n..from].iter().fold(0usize, |all, b| all << 1 | *b as usize)
        };
        assert_eq!(take(4), 4);
        let n = take(if v < 10 { 8 } else { 16 });
        String::from_utf8((0..n).map(|_| take(8) as u8).collect()).ok()
    }

    #[test]
    fn round_trip() {
        for t in ["a", "https://example.com/", "https://пример.рф/путь?вопрос=1&ответ=2#низ", "WIFI:S:Дом;T:WPA;P:12345678;;"] {
            assert_eq!(read(&make(t).unwrap()).as_deref(), Some(t));
        }
        // каждый размер, полный до краёв и на букву больше
        let mut was = 0;
        for v in 1..=20 {
            let most = room(v, 0);
            for n in [most, most + 1] {
                let t: String = (0..n).map(|i| (b'!' + (i * 7 % 90) as u8) as char).collect();
                let Some(c) = make(&t) else {
                    assert_eq!((v, n), (20, 859));
                    continue;
                };
                assert!(read(&c).as_ref() == Some(&t), "{v} {n}");
                was = was.max(c.side);
            }
        }
        assert_eq!(was, 97);
        assert!(make("").is_none() && make(&"я".repeat(500)).is_none());
    }

    /// Вместимость по таблице из стандарта.
    #[test]
    fn capacity() {
        assert_eq!([1, 2, 6, 7, 9, 10, 14, 20].map(|v| (room(v, 0), room(v, 1))), [(17, 14), (32, 26), (134, 106), (154, 122), (230, 180), (271, 213), (458, 362), (858, 666)]);
    }

    /// Эти коды прочитала чужая читалка (OpenCV): `QR_DUMP=папка cargo test qr::tests::known`. С тех пор они не менялись.
    #[test]
    fn known() {
        let print = |c: &Code| c.dark.iter().fold(0xcbf29ce484222325u64, |h, d| (h ^ *d as u64).wrapping_mul(0x100000001b3));
        let long = |n: usize| (0..n).map(|i| (b'a' + (i * 11 % 26) as u8) as char).collect::<String>();
        let all: Vec<String> = [14, 26, 42, 62, 84, 106, 122, 152, 230, 271, 321, 367, 425, 458, 520, 586, 644, 718, 792, 858].map(|n| format!("https://ex.ru/{}", long(n - 14))).to_vec();
        let mut sum = 0u64;
        for (n, t) in all.iter().enumerate() {
            let c = make(t).unwrap();
            sum = sum.rotate_left(5) ^ print(&c);
            if let Some(d) = std::env::var_os("QR_DUMP") {
                let rows: Vec<String> = (0..c.side).map(|y| (0..c.side).map(|x| if c.at(x, y) { '#' } else { '.' }).collect()).collect();
                let _ = std::fs::write(std::path::Path::new(&d).join(format!("{:02}-{:016x}.txt", n + 1, print(&c))), format!("{t}\n{}", rows.join("\n")));
            }
        }
        assert_eq!(sum, 0xf9ae380e596356ac, "{sum:#x}");
    }
}
