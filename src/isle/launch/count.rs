//! Счёт в строке поиска: свой маленький разборщик. Чушь, деление на ноль и просто число ответа не дают.
use crate::lang::{en, point};

#[derive(Clone, Copy, PartialEq, Debug)]
enum T {
    Num(f64),
    Plus,
    Minus,
    Times,
    Over,
    Power,
    Cent,
    /// «от»: 15 % от 2400.
    Of,
    Root,
    Open,
    Close,
}

/// Длиннее примеров не бывает, а вставить в поле могут что угодно.
const LONG: usize = 200;
/// Скобка в скобке: глубже не лезем, чтобы не переполнить стек.
const DEEP: u32 = 40;

/// Ответ на пример. None: это не пример или ответа нет.
pub fn count(q: &str) -> Option<f64> {
    let t = tokens(q)?;
    let mut s = Sum { t: &t, at: 0, deep: 0, did: false };
    let v = s.sum()?;
    (s.at == t.len() && s.did && v.0.is_finite()).then_some(if v.0 == 0.0 { 0.0 } else { v.0 })
}

/// Число с места `i`. «1 290» это одно число, «12 5» два: тогда разборщик не поймёт и промолчит.
pub fn number(c: &[char], i: &mut usize) -> Option<f64> {
    let digits = |from: usize| c.iter().skip(from).take_while(|c| c.is_ascii_digit()).count();
    let first = digits(*i);
    let mut text: String = c[*i..*i + first].iter().collect();
    *i += first;
    while (1..=3).contains(&first) && c.get(*i).is_some_and(|c| c.is_whitespace()) && digits(*i + 1) == 3 {
        text.extend(&c[*i + 1..*i + 4]);
        *i += 4;
    }
    if let Some('.' | ',') = c.get(*i) {
        let n = digits(*i + 1);
        if first + n == 0 {
            return None;
        }
        text.push('.');
        text.extend(&c[*i + 1..*i + 1 + n]);
        *i += 1 + n;
    }
    text.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Numeric token used only by the calculator, not by units, currency or time parsing.
/// Accept the E notation produced by plain(show(...)); the exponent is an adjacent signed
/// integer of at most three digits. A nonzero value that underflows is not a usable answer.
fn scientific(c: &[char], i: &mut usize) -> Option<f64> {
    let from = *i;
    let mantissa = number(c, i)?;
    if !matches!(c.get(*i), Some('e' | 'E')) {
        return Some(mantissa);
    }
    let head = *i;
    *i += 1;
    let sign = match c.get(*i) {
        Some('+' | '-' | '−') => {
            let sign = if c[*i] == '+' { '+' } else { '-' };
            *i += 1;
            Some(sign)
        }
        _ => None,
    };
    let tail = *i;
    *i += c[*i..].iter().take_while(|c| c.is_ascii_digit()).count();
    // Reject malformed exponents and suffixes that look like product/file identifiers.
    // The usual separated math words (e.g. "1e3 times 2") remain available.
    if !(1..=3).contains(&(*i - tail)) || c.get(*i).is_some_and(|c| c.is_alphabetic() || *c == '_' || matches!(*c, '.' | ',')) {
        return None;
    }
    // Parse the combined token once: multiplying by a separate power of ten would round
    // twice and can overflow/underflow even when the final value is representable.
    let mut text: String = c[from..head].iter().copied().filter(|c| !c.is_whitespace()).map(|c| if c == ',' { '.' } else { c }).collect();
    text.push('e');
    if let Some(sign) = sign { text.push(sign); }
    text.extend(&c[tail..*i]);
    let v: f64 = text.parse().ok()?;
    (v.is_finite() && (v != 0.0 || mantissa == 0.0)).then_some(v)
}

/// Двоеточие перед местом `i` стоит в часах: слева до 23, справа ровно две цифры.
fn time(c: &[char], i: usize) -> bool {
    let left: String = c[..i - 1].iter().skip(c[..i - 1].iter().rposition(|c| !c.is_ascii_digit()).map_or(0, |n| n + 1)).collect();
    c.iter().skip(i).take_while(|c| c.is_ascii_digit()).count() == 2 && left.len() < 3 && left.parse().is_ok_and(|n: u32| n < 24)
}

fn tokens(q: &str) -> Option<Vec<T>> {
    let c: Vec<char> = q.trim().trim_start_matches('=').trim_end_matches(['=', ' ']).chars().collect();
    if c.len() > LONG {
        return None;
    }
    let (mut out, mut i) = (Vec::new(), 0);
    // слово, которое может стоять следом: «корень из», «разделить на»
    let skip = |i: &mut usize, word: &str| {
        let from = *i + c[*i..].iter().take_while(|c| c.is_whitespace()).count();
        let end = from + word.chars().count();
        if c.get(from..end).is_some_and(|w| w.iter().copied().eq(word.chars())) && !c.get(end).is_some_and(|c| c.is_alphabetic()) {
            *i = end;
            return true;
        }
        false
    };
    while let Some(&one) = c.get(i) {
        if one.is_ascii_digit() || matches!(one, '.' | ',') {
            // «2024-05» и «007-1» это дата и название, а не пример
            if one == '0' && c.get(i + 1).is_some_and(char::is_ascii_digit) {
                return None;
            }
            out.push(T::Num(scientific(&c, &mut i)?));
            continue;
        }
        if one.is_alphabetic() {
            let from = i;
            i += c[i..].iter().take_while(|c| c.is_alphabetic()).count();
            let word: String = c[from..i].iter().collect();
            match word.as_str() {
                "x" | "х" => out.push(T::Times),
                "плюс" | "plus" => out.push(T::Plus),
                "минус" | "minus" => out.push(T::Minus),
                "times" => out.push(T::Times),
                "multiplied" | "divided" => {
                    skip(&mut i, "by");
                    out.push(if word == "multiplied" { T::Times } else { T::Over });
                }
                "умножить" | "разделить" | "делить" | "поделить" => {
                    skip(&mut i, "на");
                    out.push(if word == "умножить" { T::Times } else { T::Over });
                }
                "корень" | "sqrt" => {
                    let _ = skip(&mut i, "из") || skip(&mut i, "of");
                    out.push(T::Root);
                }
                "square" if skip(&mut i, "root") => {
                    skip(&mut i, "of");
                    out.push(T::Root);
                }
                "squared" => out.extend([T::Power, T::Num(2.0)]),
                "cubed" => out.extend([T::Power, T::Num(3.0)]),
                "to" if skip(&mut i, "the") && skip(&mut i, "power") => {
                    skip(&mut i, "of");
                    out.push(T::Power);
                }
                "в" if skip(&mut i, "квадрате") => out.extend([T::Power, T::Num(2.0)]),
                "в" if skip(&mut i, "кубе") => out.extend([T::Power, T::Num(3.0)]),
                "в" if skip(&mut i, "степени") => out.push(T::Power),
                "от" | "of" | "из" => out.push(T::Of),
                "пи" | "pi" => out.push(T::Num(std::f64::consts::PI)),
                w if w.starts_with("процент") || w == "percent" => out.push(T::Cent),
                _ => return None,
            }
            continue;
        }
        i += 1;
        let one = match one {
            c if c.is_whitespace() => continue,
            '+' => T::Plus,
            '-' | '−' | '–' | '—' => T::Minus,
            '*' if c.get(i) == Some(&'*') => {
                i += 1;
                T::Power
            }
            '*' | '×' | '·' | '∙' => T::Times,
            '/' | '÷' => T::Over,
            // 100:25 это деление, а 12:30 время
            ':' if !time(&c, i) => T::Over,
            '^' => T::Power,
            '²' => {
                out.push(T::Power);
                T::Num(2.0)
            }
            '³' => {
                out.push(T::Power);
                T::Num(3.0)
            }
            '%' => T::Cent,
            '√' => T::Root,
            '(' => T::Open,
            ')' => T::Close,
            _ => return None,
        };
        out.push(one);
    }
    Some(out)
}

/// Число и сам ли это процент: в «2400 + 15%» он берётся от того, что слева.
type Val = (f64, bool);

struct Sum<'a> {
    t: &'a [T],
    at: usize,
    deep: u32,
    /// Хоть одно действие было: просто число ответом не считаем.
    did: bool,
}

impl Sum<'_> {
    fn peek(&self) -> Option<T> {
        self.t.get(self.at).copied()
    }
    fn eat(&mut self, t: T) -> bool {
        let yes = self.peek() == Some(t);
        self.at += yes as usize;
        yes
    }

    fn sum(&mut self) -> Option<Val> {
        let mut a = self.product()?;
        loop {
            let sign = if self.eat(T::Plus) { 1.0 } else if self.eat(T::Minus) { -1.0 } else { return Some(a) };
            let b = self.product()?;
            self.did = true;
            a = if b.1 && !a.1 { (a.0 + sign * a.0 * b.0, false) } else { (a.0 + sign * b.0, a.1 && b.1) };
        }
    }

    fn product(&mut self) -> Option<Val> {
        let mut a = self.power()?;
        loop {
            a = match self.peek() {
                Some(T::Times) => {
                    self.at += 1;
                    (a.0 * self.power()?.0, false)
                }
                Some(T::Over) => {
                    self.at += 1;
                    let b = self.power()?.0;
                    if b == 0.0 {
                        return None;
                    }
                    (a.0 / b, false)
                }
                Some(T::Of) if a.1 => {
                    self.at += 1;
                    (a.0 * self.power()?.0, false)
                }
                // 2(3+4)
                Some(T::Open | T::Root) => (a.0 * self.power()?.0, false),
                _ => return Some(a),
            };
            self.did = true;
        }
    }

    fn power(&mut self) -> Option<Val> {
        self.deep += 1;
        if self.deep > DEEP {
            return None;
        }
        let v = if self.eat(T::Minus) {
            self.power().map(|v| (-v.0, v.1))
        } else if self.eat(T::Plus) {
            self.power()
        } else {
            let a = self.atom()?;
            if self.eat(T::Power) {
                self.did = true;
                self.power().map(|b| (a.0.powf(b.0), false))
            } else {
                Some(a)
            }
        };
        self.deep -= 1;
        v
    }

    fn atom(&mut self) -> Option<Val> {
        let v = match self.peek()? {
            T::Num(v) => {
                self.at += 1;
                v
            }
            T::Root => {
                self.at += 1;
                self.deep += 1;
                let v = if self.deep > DEEP { None } else { self.atom() }?.0;
                self.deep -= 1;
                if v < 0.0 {
                    return None;
                }
                self.did = true;
                v.sqrt()
            }
            T::Open => {
                self.at += 1;
                let v = self.sum()?.0;
                // последнюю скобку можно ещё не набрать
                if !self.eat(T::Close) && self.at < self.t.len() {
                    return None;
                }
                v
            }
            _ => return None,
        };
        Some(if self.eat(T::Cent) { (v / 100.0, true) } else { (v, false) })
    }
}

// ---------- как показать число ----------

/// Ответ счёта: лишние хвосты вроде 0,30000000000000004 не показываем, но копейки у больших сумм целы.
pub fn show(v: f64) -> String {
    let whole = if v.abs() >= 1.0 { v.abs().log10().floor() as i32 + 1 } else { 0 };
    neat(v, if whole == 0 { 8 } else { (whole + 8).min(13) })
}

/// «15 480», «0,33333333», по-английски «0.33333333». `signs`: сколько цифр оставить, целую часть не режем никогда.
pub fn neat(v: f64, signs: i32) -> String {
    let size = v.abs();
    if size == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let sign = if v < 0.0 { "−" } else { "" };
    let trim = |t: &str| if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t.to_string() };
    if !(1e-9..1e15).contains(&size) {
        let mut t = format!("{size:.9e}");
        // At the finite boundary a ten-digit rounded value can exceed f64::MAX.
        // Leave the usual display alone unless that rounded token cannot be reused.
        if !t.parse::<f64>().is_ok_and(|v| v.is_finite() && v != 0.0) {
            t = format!("{size:e}");
        }
        let (head, tail) = t.split_once('e').unwrap_or((&t, "0"));
        return format!("{sign}{}·10^{}", point(trim(head)), tail.replace('-', "−"));
    }
    let places = (signs - 1 - size.log10().floor() as i32).clamp(0, 17) as usize;
    let t = trim(&format!("{size:.places$}"));
    let (whole, part) = t.split_once('.').unwrap_or((&t, ""));
    let mut out = String::from(sign);
    for (n, c) in whole.chars().enumerate() {
        if n > 0 && (whole.len() - n) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push(if en() { '.' } else { ',' });
        out.push_str(part);
    }
    out
}

/// То же число для буфера обмена: без пробелов, чтобы его поняли таблицы и калькуляторы.
pub fn plain(t: &str) -> String {
    t.replace("·10^", "E").replace('−', "-").replace('\u{a0}', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(q: &str) -> String {
        count(q).map_or("-".into(), show).replace('\u{a0}', " ")
    }

    #[test]
    fn answers() {
        for (q, want) in [
            ("1290*12", "15 480"), ("(5+3)/4", "2"), ("15% от 2400", "360"), ("2400+15%", "2 760"), ("2400 - 15%", "2 040"), ("2^10", "1 024"), ("корень 144", "12"),
            ("корень из (9+16)", "5"), ("√2", "1,41421356"), ("1,5*2", "3"), ("1.5*2", "3"), ("1 290 * 12", "15 480"), ("5 х 4", "20"), ("5x4", "20"), ("2×3÷4", "1,5"),
            ("2+2*2", "6"), ("2-3-4", "−5"), ("2^3^2", "512"), ("-2^2", "−4"), ("2*-3", "−6"), ("0,1+0,2", "0,3"), ("1/3", "0,33333333"), ("2(3+4)", "14"), ("(1+2)(3+4)", "21"),
            ("100+50+10%", "165"), ("200*10%", "20"), ("200/10%", "2 000"), ("10+15% от 200", "40"), ("5%+5%", "0,1"), ("15 процентов от 2400", "360"), ("100:4", "25"), ("100:25", "4"), ("50:10", "5"), ("2+2=", "4"), ("=2+2", "4"),
            ("5²", "25"), ("12 в квадрате", "144"), ("2 в степени 5", "32"), ("8 разделить на 2", "4"), ("6 умножить на 7", "42"), ("7 плюс 5 минус 2", "10"), ("2*пи", "6,28318531"),
            ("(5+3", "8"), ("2**3", "8"), (".5+.5", "1"), ("1234567,89+0,01", "1 234 567,9"), ("999999999*99", "98 999 999 901"), ("2^64", "1,844674407·10^19"), ("10-10", "0"), ("10^-3", "0,001"),
            ("1/7", "0,14285714"), ("123456789,12*2", "246 913 578,24"), ("корень 16 + 5", "9"), ("1/3000", "0,00033333333"),
        ] {
            assert_eq!(say(q), want, "{q}");
        }
    }

    #[test]
    fn english() {
        crate::lang::english(|| {
            for (q, want) in [
                ("7 plus 5 minus 2", "10"), ("6 times 7", "42"), ("6 multiplied by 7", "42"), ("9 divided by 2", "4.5"), ("15 percent of 2400", "360"), ("15% of 2400", "360"), ("square root of 144", "12"), ("sqrt of 2", "1.41421356"),
                ("5 squared", "25"), ("2 cubed", "8"), ("2 to the power of 5", "32"), ("2^64", "1.844674407·10^19"),
            ] {
                assert_eq!(say(q), want, "{q}");
            }
        });
    }

    #[test]
    fn silence() {
        for q in [
            "", " ", "5", "1 290", "-5", "(5)", "15%", "5/0", "5/(3-3)", "0/0", "корень", "корень -4", "корень (0-4)", "(0-8)^(1/3)", "0^-1", "5+", "*5", "5**", "+", "()", ")5+3(", "5 5", "12 5+1", "1.2.3+1",
            "привет", "2 привет", "7-zip", "5 от 10", "12:30", "1:30", "2+2=5", "3d max", "2^99999", "1e5", "..", ",", "%", "5%%", "1290*12 рублей", "√", "5 + + ", "9)", "от", "из 5", "а+б",
        ] {
            assert_eq!(say(q), "-", "{q}");
        }
    }

    #[test]
    fn endless() {
        // чужой текст из буфера не должен ни уронить, ни подвесить
        for q in ["(".repeat(5000), "-".repeat(190) + "5", "2^".repeat(90) + "2", "√".repeat(150) + "4", "9".repeat(199), "9*".repeat(2000), "(1+".repeat(60) + "1", "1+".repeat(90) + "1"] {
            let _ = count(&q);
        }
        assert_eq!(count(&("1+".repeat(90) + "1")), Some(91.0));
        assert_eq!(count(&("(".repeat(30) + "5+5")), Some(10.0));
        // случайный набор знаков
        let signs: Vec<char> = "0123456789.,+-*/^%()х√ от=²Ee−".chars().collect();
        let mut n = 7u32;
        for _ in 0..20_000 {
            let q: String = (0..12).map(|_| { n = n.wrapping_mul(1664525).wrapping_add(1013904223); signs[(n >> 16) as usize % signs.len()] }).collect();
            if let Some(v) = count(&q) {
                assert!(v.is_finite() && !show(v).is_empty(), "{q}");
            }
        }
    }

    #[test]
    fn scientific_expressions() {
        for (q, want) in [
            ("1e3+2", 1002.0), ("1E+3/2", 500.0), ("1,5e2-50", 100.0), ("1.5E2 - 50", 100.0),
            (".5e-2*2", 0.01), ("1E−3*1000", 1.0), ("-2E4/2", -10000.0), ("1e3 times 2", 2000.0),
            ("1 234E2+1", 123401.0), ("1e2(3+4)", 700.0), ("1E308*1", 1e308), ("1e-308*1", 1e-308),
        ] {
            assert_eq!(count(q), Some(want), "{q}");
        }
        for q in [
            "1e5", "1E-3", "(1e5)", "1e+*2", "1e*2", "1e--2+1", "1e +3", "1 e3+1",
            "1e2.5+1", "1e2,5+1", "1e2e3+1", "1e2kg+1", "1e2x4", "1e2_foo+1", "1e2 3+1",
            "1e309+1", "1e308*10", "1e-999+1", "1e1234+1", "1e+0000+1", "12:30", "2024-05",
        ] {
            assert_eq!(count(q), None, "{q}");
        }
    }

    #[test]
    fn copied_scientific_results_continue() {
        let check = || {
            for original in [2f64.powi(64), 2f64.powi(-64), -2f64.powi(64), -2f64.powi(-64)] {
                let copied = plain(&show(original));
                assert!(copied.contains('E') && count(&copied).is_none());
                let continued = count(&format!("{copied} / 2")).unwrap();
                // Existing formatting rounds scientific display to ten significant digits.
                assert!(((continued - original / 2.0) / original).abs() < 1e-9, "{copied}: {continued}");
            }
        };
        check();
        crate::lang::english(check);
    }

    #[test]
    fn scientific_display_finite_boundaries() {
        let check = || {
            for original in [f64::MAX, -f64::MAX, f64::MIN_POSITIVE, f64::from_bits(1), -f64::from_bits(1)] {
                let copied = plain(&show(original));
                let v = count(&format!("{copied}*1")).unwrap();
                assert!(v.is_finite() && v != 0.0, "{copied}");
                if original.abs() == f64::MAX || original.abs() == f64::from_bits(1) {
                    assert_eq!(v, original, "{copied}");
                }
            }
            let copied = plain(&show(f64::MAX));
            assert_eq!(count(&format!("{copied}/2")), Some(f64::MAX / 2.0));
            assert_eq!(count("1.797693135e308/2"), None); // rounded token itself is nonfinite
        };
        check();
        crate::lang::english(check);
    }

    #[test]
    fn copying() {
        assert_eq!(plain(&show(-1234567.5)), "-1234567,5");
        assert_eq!(plain(&show(2f64.powi(64))), "1,844674407E19");
        assert_eq!(plain(&show(2f64.powi(-64))), "5,421010862E-20");
        assert_eq!([neat(0.0, 5), neat(160934.4, 6), neat(6.213711, 5), neat(-0.0000004, 3)], ["0", "160\u{a0}934", "6,2137", "−0,0000004"]);
    }
}
