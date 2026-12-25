//! Страница «QR-код»: ссылка из буфера обмена или из поиска, чтобы открыть её телефоном. Сам код строит `src/qr.rs`.
use super::ui::{say, Key, Part, Skin, PLAIN};
use super::*;
use crate::clips::whole;
use crate::paint::{r, Paint, R, S, TEXT};
use crate::qr;

const SMALL: S = TEXT.size(110);
const HOST: S = TEXT.size(150).bold();
/// Белая карточка с кодом. Самый большой код с каймой занимает 105 клеток: это по две точки экрана.
const CARD: f32 = 212.0;
/// Высота, пока показывать нечего.
const EMPTY: f32 = 128.0;
/// Клетки появляются волной от середины. У больших кодов их тысячи, и они проступают разом.
const WAVE: f32 = 0.34;
const GROW: f32 = 0.28;
const MANY: usize = 57;
const BACK: Bez = [0.34, 1.5, 0.64, 1.0];
/// Сколько страница не закрывается сама: пока достают телефон, курсор может и уйти.
const HOLD: f64 = 14.0;

pub(super) const QR: &str = "Q4 4 6 6 1.500Q14 4 6 6 1.500Q4 14 6 6 1.500M14 14.500h3V17M20 14v3.500M14 20h2.500M20 20h.01";
const PHONE: &str = "Q7 3 10 18 2.500M11 18h2";

#[derive(Default)]
pub struct Sheet {
    /// Что показать при открытии. None: посмотреть, что в буфере обмена.
    next: Option<String>,
    text: String,
    code: Option<qr::Code>,
    /// Слова есть, а в код не поместились.
    long: bool,
    since: f64,
}

/// Имя сайта и остальное. Просто слова: только они сами.
fn halves(t: &str) -> (String, String) {
    let Some(rest) = crate::clips::link(t) else { return (String::new(), t.trim().into()) };
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    (host.trim_start_matches("www.").into(), path.trim_end_matches('/').into())
}

/// «https://example.com/…» или «qr любые слова»: что превратить в код.
pub fn asked(q: &str) -> Option<String> {
    let q = q.trim();
    if let Some(t) = whole(q) {
        return Some(t);
    }
    let (first, rest) = q.split_once(char::is_whitespace)?;
    let (first, rest) = (first.to_lowercase(), rest.trim());
    // «qr код» это название страницы
    let page = "код|code|rjl|сщву".split('|').any(|w| w.starts_with(&rest.to_lowercase()));
    ("qr|йк|qr-код|qr-code|куар".split('|').any(|w| w == first) && !page).then(|| whole(rest).unwrap_or(rest.into()))
}

fn key(name: &'static str) -> Key {
    Key(Part::Code, name, 0)
}

impl Isle {
    /// Показать эти слова кодом.
    pub(super) fn code_show(&mut self, text: String) {
        self.code.next = Some(text);
        self.show(Tab::Code);
    }

    /// Страницу открыли. Без слов смотрим в буфер, и берём оттуда только ссылку: пароль на экране ни к чему.
    pub(super) fn code_open(&mut self) {
        let text = self.code.next.take().or_else(|| whole(&String::from_utf16_lossy(&crate::field::paste())));
        self.code_put(text.unwrap_or_default());
    }

    fn code_put(&mut self, text: String) {
        if text != self.code.text {
            self.code.code = qr::make(&text);
        }
        let s = &mut self.code;
        (s.long, s.text, s.since) = (!text.is_empty() && s.code.is_none(), text, self.now);
        self.live = true;
    }

    pub(super) fn code_click(&mut self, k: Key) {
        if k.1 == "take" {
            self.code_open();
            self.go();
        }
    }

    /// Через сколько закрыться, когда курсор ушёл.
    pub(super) fn code_stays(&self) -> f64 {
        if self.tab == Tab::Code && self.code.code.is_some() { self.code.since + HOLD - self.now } else { 0.0 }
    }

    pub(super) fn code_step(&self) -> bool {
        self.open && self.tab == Tab::Code && !self.still && self.now - self.code.since < 1.2
    }

    pub(super) fn code_tall(&self) -> f32 {
        if self.code.code.is_some() { CARD + 8.0 } else { EMPTY }
    }

    pub(super) fn code_page(&mut self, p: &mut Paint, a: R) {
        let went = if self.still { 9.0 } else { (self.now - self.code.since) as f32 };
        let was = p.alpha;
        let Some(code) = self.code.code.take() else { return self.code_none(p, a, went) };
        let card = r(a.x, a.y, CARD, CARD);
        let k = if self.still { 1.0 } else { bend(BACK, went / 0.42) };
        p.alpha = was * bend(EASE, went / 0.2);
        p.push(card.mid(), (0.9 + 0.1 * k, 0.9 + 0.1 * k), (0.0, 0.0));
        // светлое поле вокруг кода нужно камере, цвет вида сюда не годится
        p.fill(card, 18.0, 0xffffffff);
        squares(p, card, &code, went);
        p.pop();
        self.code.code = Some(code);
        // рядом: что за сайт, куда именно и что делать
        let side = r(card.right() + 18.0, a.y, a.right() - card.right() - 18.0, CARD);
        let (host, rest) = halves(&self.code.text);
        let (seen, by) = self.rise(went, 0.12, 0.5);
        p.alpha = was * seen;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        let mut y = side.y + 6.0;
        if !host.is_empty() {
            p.text(&host, S { lines: 2, ..HOST }, r(side.x, y, side.w, 42.0), INK);
            y += p.measure(&host, S { lines: 2, ..HOST }, side.w).1.min(42.0) + 5.0;
        }
        if !rest.is_empty() {
            // длиннее всё равно не видно. Адрес переносим где угодно, а не только у вопросительного знака
            let gap = if host.is_empty() { "" } else { "\u{200b}" };
            let t: String = rest.chars().take(240).flat_map(|c| [c.to_string(), gap.into()]).collect();
            p.text(&t, S { lines: 6, ..SMALL }, r(side.x, y, side.w, 92.0), DIM);
        }
        let hint = t!("Наведите камеру телефона", "Point your phone camera here");
        p.icon(PHONE, r(side.x - 3.0, side.bottom() - 62.0, 22.0, 22.0), self.look.main, 1.7);
        p.text(hint, S { lines: 2, ..TEXT.size(120) }, r(side.x, side.bottom() - 35.0, side.w, 34.0), INK);
        p.pop();
        p.alpha = was;
    }

    fn code_none(&mut self, p: &mut Paint, a: R, went: f32) {
        let was = p.alpha;
        let (k, by) = self.rise(went, 0.05, 0.5);
        p.alpha = was * k;
        p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
        p.icon(QR, r(a.mid().0 - 14.0, a.y + 2.0, 28.0, 28.0), DIM, 1.6);
        let (big, small) = if self.code.long {
            (t!("Слишком длинно для кода", "Too long for a code"), t!("Помещается около 850 букв латиницы", "About 850 Latin letters fit"))
        } else {
            (t!("В буфере обмена нет ссылки", "No link on the clipboard"), t!("Скопируйте её или введите в поиске «Пуска»", "Copy one or type it in the Start search"))
        };
        say(p, big, TEXT.mid(), r(a.x, a.y + 38.0, a.w, 17.0), INK);
        say(p, small, SMALL.mid(), r(a.x, a.y + 58.0, a.w, 15.0), DIM);
        let text = t!("Взять из буфера", "Take from clipboard");
        let wide = p.exact(text, TEXT) + 32.0;
        self.pill(p, key("take"), r(a.mid().0 - wide / 2.0, a.y + 84.0, wide, 30.0), text, Skin { ..PLAIN });
        p.pop();
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub(super) fn code_report(&self) -> Value {
        json!({"text": self.code.text, "side": self.code.code.as_ref().map(|c| c.side), "long": self.code.long})
    }
}

/// Сам код посередине карточки. Клетки стоят на целых точках экрана: края резкие, и камере легче.
fn squares(p: &mut Paint, card: R, code: &qr::Code, went: f32) {
    const BLACK: u32 = 0x0b0b0dff;
    let side = code.side;
    let one = ((card.w * p.scale / (side + 8) as f32).floor().max(1.0)) / p.scale;
    let (x, y) = (p.snap(card.mid().0 - one * side as f32 / 2.0), p.snap(card.mid().1 - one * side as f32 / 2.0));
    let went = went - 0.06;
    if side > MANY || went > WAVE + GROW {
        let was = p.alpha;
        p.alpha *= (went / 0.3).clamp(0.0, 1.0);
        for n in 0..side {
            let mut from = 0;
            while from < side {
                let long = (from..side).take_while(|x| code.at(*x, n)).count();
                if long > 0 {
                    p.fill(r(x + one * from as f32, y + one * n as f32, one * long as f32, one), 0.0, BLACK);
                }
                from += long + 1;
            }
        }
        p.alpha = was;
        return;
    }
    let mid = side as f32 / 2.0;
    for (n, m) in (0..side).flat_map(|m| (0..side).map(move |n| (n, m))).filter(|(n, m)| code.at(*n, *m)) {
        let c = (n as f32 + 0.5, m as f32 + 0.5);
        let k = bend(BACK, (went - WAVE * (c.0 - mid).hypot(c.1 - mid) / (mid * 1.42)) / GROW).max(0.0);
        let size = one * k;
        p.fill(r(x + one * c.0 - size / 2.0, y + one * c.1 - size / 2.0, size, size), 0.0, BLACK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking() {
        let got = |q: &str| asked(q).unwrap_or("-".into());
        for (q, want) in [
            ("https://example.com/a?b=1", "https://example.com/a?b=1"), ("www.example.com", "https://www.example.com"), (" WWW.example.com ", "https://WWW.example.com"), ("qr привет, мир", "привет, мир"), ("QR www.example.com", "https://www.example.com"),
            ("йк Привет", "Привет"), ("qr-код 12", "12"), ("qr", "-"), ("qr код", "-"), ("qr ко", "-"), ("qr code", "-"), ("example.com", "-"), ("https://", "-"), ("chrome", "-"), ("", "-"), ("я", "-"),
        ] {
            assert_eq!(got(q), want, "{q}");
        }
    }

    #[test]
    fn site() {
        let half = |t: &str| { let h = halves(t); format!("{}|{}", h.0, h.1) };
        assert_eq!(half("https://www.example.com/watch?v=1"), "example.com|/watch?v=1");
        assert_eq!(half("https://example.com/"), "example.com|");
        assert_eq!(half("https://пример.рф?a"), "пример.рф|?a");
        assert_eq!(half("просто слова"), "|просто слова");
    }
}
