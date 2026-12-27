//! Валюты в строке поиска: «100 долларов», «5 тыс рублей в евро», «$20», «курс юаня». Здесь только разбор и счёт,
//! а курсы Банка России приносит `src/rates.rs`.
use super::count::{neat, number};
use super::units::fits;
use crate::bar::when::Moment;
use serde_json::Value;
use std::collections::HashMap;

pub struct Coin {
    code: &'static str,
    /// Знак, если его все знают. Пусто: пишем код.
    sign: &'static str,
    /// Как её пишут, через черту. Звёздочка: дальше любое окончание. Вопрос: так зовут и другое, ждём второй валюты.
    names: &'static str,
}

const fn c(code: &'static str, sign: &'static str, names: &'static str) -> Coin {
    Coin { code, sign, names }
}

static COINS: [Coin; 38] = [
    c("RUB", "₽", "рубл*|руб|р|₽|ruble*|rouble*|rub"),
    c("USD", "$", "доллар*|долл|дол|бакс*|$|dollar*|buck*|usd"),
    c("EUR", "€", "евро|€|euro*|eur"),
    c("CNY", "¥", "юан*|cny|yuan*|rmb"),
    c("GBP", "£", "?фунт*|фунт* стерлинг*|£|?pound*|pound* sterling|gbp"),
    c("JPY", "", "иен*|йен*|¥|yen*|jpy"),
    c("CHF", "", "франк*|швейцарск* франк*|franc*|swiss franc*|chf"),
    c("BYN", "", "белорусск* рубл*|бел* рубл*|belarus* ruble*|byn"),
    c("KZT", "₸", "тенге|₸|tenge|kzt"),
    c("UAH", "₴", "гривн*|гривен|₴|hryvnia*|uah"),
    c("UZS", "", "?сум*|узбекск* сум*|uzs"),
    c("KGS", "", "?сом*|киргизск* сом*|kgs"),
    c("TJS", "", "сомони|somoni|tjs"),
    c("AMD", "", "?драм*|армянск* драм*|dram*|?amd"),
    c("GEL", "", "лари|грузинск* лари|lari|gel"),
    c("AZN", "", "манат*|азербайджанск* манат*|manat*|azn"),
    c("TMT", "", "туркменск* манат*|tmt"),
    c("MDL", "", "молдавск* ле*|mdl"),
    c("TRY", "₺", "лир*|турецк* лир*|₺|lira*|turkish lira*|?try"),
    c("AED", "", "дирхам*|дирхем*|dirham*|aed"),
    c("INR", "₹", "рупи*|индийск* рупи*|₹|rupee*|inr"),
    c("THB", "", "?бат|бата|батов|баты|батах|baht*|thb"),
    c("VND", "", "донг*|dong*|vnd"),
    c("IDR", "", "индонезийск* рупи*|indonesian rupiah*|rupiah*|idr"),
    c("KRW", "₩", "вон|вона|воны|вонах|₩|?won|krw"),
    c("HKD", "", "гонконгск* доллар*|hong kong dollar*|hkd"),
    c("SGD", "", "сингапурск* доллар*|singapore dollar*|sgd"),
    c("CAD", "", "канадск* доллар*|canadian dollar*|cad"),
    c("AUD", "", "австралийск* доллар*|australian dollar*|aud"),
    c("NZD", "", "новозеландск* доллар*|new zealand dollar*|nzd"),
    c("PLN", "", "злот*|польск* злот*|zloty*|pln"),
    c("CZK", "", "чешск* крон*|czech koruna*|czk"),
    c("SEK", "", "шведск* крон*|swedish krona*|sek"),
    c("NOK", "", "норвежск* крон*|norwegian krone*|nok"),
    c("DKK", "", "датск* крон*|danish krone*|dkk"),
    c("HUF", "", "форинт*|forint*|huf"),
    c("RSD", "", "динар*|сербск* динар*|dinar*|rsd"),
    c("EGP", "", "египетск* фунт*|egyptian pound*|egp"),
];

impl Coin {
    pub fn mark(&self) -> &'static str {
        if self.sign.is_empty() { self.code } else { self.sign }
    }

    /// Насколько имя подходит: 2 да, 1 только рядом с другой валютой.
    fn named(&self, t: &str) -> u8 {
        self.names.split('|').map(|n| match n.strip_prefix('?') {
            Some(n) => fits(t, n) as u8,
            None => fits(t, n) as u8 * 2,
        }).max().unwrap_or(0)
    }
}

/// Как зовут валюты: для поиска опечаток.
pub fn names() -> impl Iterator<Item = &'static str> {
    COINS.iter().map(|c| c.names)
}

fn find(t: &str) -> Option<(&'static Coin, u8)> {
    COINS.iter().map(|c| (c, c.named(t))).filter(|c| c.1 > 0).max_by_key(|c| c.1)
}

/// О чём спросили. Без второй валюты: рубли в доллары, остальное в рубли.
#[derive(Clone, Copy)]
pub struct Ask {
    pub v: f64,
    pub from: &'static Coin,
    pub to: &'static Coin,
    /// Сказано, во что перевести, или спросили курс.
    pub sure: bool,
}

fn one_of(w: &str, all: &str) -> bool {
    all.split('|').any(|a| fits(w, a))
}

/// Во сколько раз больше: «5 тыс».
fn times(w: &str) -> Option<f64> {
    [("тыс|тысяч*|т|к|k|thousand", 1e3), ("млн|миллион*|м|m|mln|million", 1e6), ("млрд|миллиард*|bn|billion", 1e9)].into_iter().find(|(all, _)| one_of(w, all)).map(|(_, k)| k)
}

/// None: речь не о деньгах.
pub fn read(q: &str) -> Option<Ask> {
    let low = q.trim().to_lowercase().replace('ё', "е");
    let low = low.trim_end_matches(['=', '?', ' ']);
    if low.chars().count() > 60 {
        return None;
    }
    // «$100» то же, что «100 $»
    let turned = low.chars().next().filter(|c| "$€£¥₽₸₴₺₹₩".contains(*c)).map(|s| {
        let rest = &low[s.len_utf8()..];
        let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\u{a0}'))).unwrap_or(rest.len());
        format!("{} {s} {}", rest[..end].trim(), &rest[end..])
    });
    let low = turned.as_deref().unwrap_or(low);
    let c: Vec<char> = low.chars().collect();
    let mut at = 0;
    let given = c.first().is_some_and(|c| c.is_ascii_digit());
    let mut v = if given { number(&c, &mut at)? } else { 1.0 };
    let rest: String = c[at..].iter().map(|c| if matches!(c, '.' | '=' | '→') { ' ' } else { *c }).collect();
    let mut words: Vec<&str> = rest.split_whitespace().collect();
    // «2 тыс долларов», «5k usd»; просто «5 к» это не деньги
    if let Some(k) = words.first().filter(|_| given && words.len() > 1).and_then(|w| times(w)) {
        v *= k;
        words.remove(0);
    }
    // «курс доллара», «курс евро к доллару», «usd rate»
    let rate = |w: &str| one_of(w, "курс|курсы|rate|rates");
    let asked = !given && words.iter().any(|w| rate(w));
    if asked {
        words.retain(|w| !rate(w) && !one_of(w, "валют|валюты|цб|exchange|сегодня|today|of|the"));
        if words.is_empty() {
            words.push("usd");
        }
    }
    let into = |w: &str| one_of(w, "в|во|на|к|in|to|into");
    if let Some(n) = words.iter().position(|w| into(w)).filter(|n| *n > 0) {
        let (from, _) = find(&words[..n].join(" "))?;
        let name = words[n + 1..].join(" ");
        if !name.is_empty() {
            // вторую валюту ещё дописывают: берём первую, что так начинается
            let near = || COINS.iter().find(|c| c.names.split('|').any(|n| n.trim_start_matches('?').starts_with(&name)));
            let to = find(&name).map(|c| c.0).or_else(near)?;
            return (from.code != to.code).then_some(Ask { v, from, to, sure: true });
        }
        words.truncate(n);
    }
    let (from, clear) = find(&words.join(" "))?;
    if clear < 2 || !given && !asked {
        return None;
    }
    Some(Ask { v, from, to: &COINS[(from.code == "RUB") as usize], sure: asked })
}

/// Деньги до копеек, а совсем маленькие до четырёх значащих цифр.
pub fn sum(v: f64) -> String {
    if v < 1.0 {
        return neat(v, 4);
    }
    let mut t = neat((v * 100.0).round() / 100.0, v.log10().floor() as i32 + 3);
    if t.chars().rev().nth(1).is_some_and(|c| c == ',' || c == '.') {
        t.push('0');
    }
    t
}

/// Что известно о курсах.
#[derive(Default)]
pub struct Rates {
    list: HashMap<String, f64>,
    /// На какой день они.
    day: Option<Moment>,
    /// Когда пришли и когда спросили: по часам островка.
    pub at: Option<f64>,
    pub wait: Option<f64>,
    pub miss: Option<f64>,
}

/// Банк меняет курсы раз в день, а новые объявляет днём.
const FRESH: f64 = 3.0 * 3600.0;
/// Не ответил: сами спросим не раньше.
const AGAIN: f64 = 60.0;
/// Дольше этого ответа не ждём.
pub const LONG: f64 = 12.0;

impl Rates {
    pub fn heard(&mut self, v: &Value, now: f64) {
        self.wait = None;
        self.miss = (v["state"] != "ok").then_some(now);
        if self.miss.is_some() {
            return;
        }
        self.list = v["list"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect();
        let n: Vec<i32> = v["day"].as_str().unwrap_or("").split('.').filter_map(|p| p.parse().ok()).collect();
        self.day = match n[..] {
            [day, month @ 1..=12, year] => Some(Moment { year, month, day, ..Default::default() }),
            _ => None,
        };
        self.at = Some(now);
    }

    /// Пора ли спросить снова.
    pub fn old(&self, now: f64) -> bool {
        self.wait.is_none() && self.miss.is_none_or(|t| now - t > AGAIN) && self.at.is_none_or(|t| now - t > FRESH)
    }

    pub fn turn(&self, a: &Ask) -> Option<f64> {
        let one = |c: &Coin| if c.code == "RUB" { Some(1.0) } else { self.list.get(c.code).copied() };
        Some(a.v * one(a.from)? / one(a.to)?).filter(|v| v.is_finite())
    }

    pub fn day(&self) -> String {
        self.day.map_or(String::new(), |d| d.plain())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn asking() {
        let ask = |q: &str| read(q).map_or("-".into(), |a| format!("{} {} {}{}", a.v, a.from.code, a.to.code, if a.sure { "" } else { "?" }));
        for (q, want) in [
            ("100 долларов", "100 USD RUB?"), ("100 долларов в рублях", "100 USD RUB"), ("$100", "100 USD RUB?"), ("$1,5 в евро", "1.5 USD EUR"), ("€ 20", "20 EUR RUB?"), ("100$", "100 USD RUB?"), ("100 usd to eur", "100 USD EUR"), ("1 500 руб", "1500 RUB USD?"),
            ("5 тыс рублей в евро", "5000 RUB EUR"), ("5 тыс. руб. в евро", "5000 RUB EUR"), ("5k usd", "5000 USD RUB?"), ("2 млн рублей", "2000000 RUB USD?"), ("курс доллара", "1 USD RUB"), ("курс", "1 USD RUB"), ("курс валют", "1 USD RUB"), ("курс евро к доллару", "1 EUR USD"), ("курс юаня", "1 CNY RUB"), ("dollar rate", "1 USD RUB"),
            ("доллар в рублях", "1 USD RUB"), ("usd to rub", "1 USD RUB"), ("10 фунтов в рублях", "10 GBP RUB"), ("10 фунтов стерлингов", "10 GBP RUB?"), ("1000 сум в рублях", "1000 UZS RUB"), ("20 канадских долларов", "20 CAD RUB?"), ("100 евро в", "100 EUR RUB?"), ("100 евро в дол", "100 EUR USD"), ("100 pounds to dollars", "100 GBP USD"),
            ("50 белорусских рублей", "50 BYN RUB?"),
            // это не деньги
            ("10 фунтов", "-"), ("10 фунтов в кг", "-"), ("100", "-"), ("доллар", "-"), ("евро", "-"), ("рублей", "-"), ("10 км", "-"), ("5 к", "-"), ("100 рублей в рублях", "-"), ("100 долларов в попугаях", "-"), ("курсор", "-"), ("курс кроя", "-"), ("", "-"), ("$", "-"), ("$home", "-"), ("в рублях", "-"), ("5 м", "-"), ("ryzen amd", "-"), ("3 amd", "-"),
        ] {
            assert_eq!(ask(q), want, "{q}");
        }
    }

    #[test]
    fn counting() {
        let mut r = Rates::default();
        assert!(r.old(0.0));
        r.wait = Some(0.0);
        assert!(!r.old(1.0));
        r.heard(&json!({"state": "ok", "day": "25.12.2026", "list": {"USD": 80.0, "EUR": 100.0, "KZT": 0.16}}), 10.0);
        let say = |q: &str| r.turn(&read(q).unwrap()).map_or("-".into(), sum).replace('\u{a0}', " ");
        assert_eq!(["100 долларов", "100 евро в долларах", "1000 рублей", "1 тенге", "тенге в евро", "100 юаней", "123 usd"].map(say), ["8 000", "125", "12,50", "0,16", "0,0016", "-", "9 840"]);
        assert_eq!((r.day().as_str(), r.old(100.0), r.old(10.0 + FRESH + 1.0)), ("25 декабря", false, true));
        // не ответили: прежние курсы остаются, а спросим через минуту
        r.heard(&json!({"state": "net"}), 20_000.0);
        assert!(r.miss.is_some() && !r.old(20_001.0) && r.old(20_061.0) && r.turn(&read("1 usd").unwrap()) == Some(80.0));
        assert_eq!([1234.5, 7842.126, 0.001234567, 99.999, 1e9 + 0.5].map(sum).map(|t| t.replace('\u{a0}', " ")), ["1 234,50", "7 842,13", "0,001235", "100", "1 000 000 000,50"]);
    }

    /// Имена не спорят: каждое ведёт к своей валюте.
    #[test]
    fn whole() {
        for c in &COINS {
            for n in c.names.split('|') {
                let bare = n.trim_start_matches('?').replace('*', "");
                assert!(bare.to_lowercase() == bare && !bare.contains('ё'), "{n}");
                assert_eq!(find(&bare).map(|f| f.0.code), Some(c.code), "{n}");
            }
            assert!(c.code.len() == 3 && c.names.contains(&c.code.to_lowercase()), "{}", c.code);
        }
    }
}
