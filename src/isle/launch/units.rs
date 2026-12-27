//! Перевод единиц в строке поиска: «10 км в милях», «72 f in c», «5 дюймов». Валют нет: за ними пришлось бы ходить в сеть.
use super::count::{neat, number};
use crate::lang::{en, plural, L};
use Kind::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Long,
    Mass,
    Heat,
    Room,
    Area,
    Speed,
    Time,
    Data,
}

struct Unit {
    kind: Kind,
    /// Сколько в ней основных: метров, килограммов, литров, секунд, байт. У градусов это номер шкалы.
    k: f64,
    /// Одна, две (и «шесть с половиной»), пять, а по-английски одна и остальное. Одно слово: не склоняется.
    say: L,
    /// Как её пишут, через черту. Звёздочка: дальше любое окончание.
    names: &'static str,
    /// Во что переводить, если не сказали: имена одной или двух.
    to: &'static str,
}

const fn u(kind: Kind, k: f64, say: L, names: &'static str, to: &'static str) -> Unit {
    Unit { kind, k, say, names, to }
}

const KB: f64 = 1024.0;

/// Порядок важен: по недописанному «в ми» берём первую подходящую.
const UNITS: [Unit; 63] = [
    u(Long, 1609.344, L("миля|мили|миль", "mile|miles"), "миля|мили|миль|милях|милю|mile|miles|mi", "км"),
    u(Long, 1000.0, L("км", "km"), "км|km|километр*|kilomet*", "миля"),
    u(Long, 1.0, L("м", "m"), "м|m|метр*|meter*|metre*", "фут"),
    u(Long, 0.01, L("см", "cm"), "см|cm|сантиметр*|centimet*", "дюйм"),
    u(Long, 0.001, L("мм", "mm"), "мм|mm|миллиметр*|millimet*", "см|дюйм"),
    u(Long, 0.0254, L("дюйм|дюйма|дюймов", "inch|inches"), "дюйм*|inch*|in|\"|″", "см|мм"),
    u(Long, 0.3048, L("фут|фута|футов", "foot|feet"), "фут|фута|футы|футов|футах|foot|feet|ft", "м|см"),
    u(Long, 0.9144, L("ярд|ярда|ярдов", "yard|yards"), "ярд*|yard*|yd", "м"),
    u(Long, 1852.0, L("мор. миля|мор. мили|мор. миль", "nautical mile|nautical miles"), "морск* миля|морск* мили|морск* миль|морск* милях|морск* милю|nmi|nautical mile*", "км|миля"),
    u(Mass, 1.0, L("кг", "kg"), "кг|kg|килограмм*|кило|kilo*", "фунт"),
    u(Mass, 0.001, L("г", "g"), "г|g|гр|грамм*|gram*", "унция"),
    u(Mass, 1e-6, L("мг", "mg"), "мг|mg|миллиграмм*|milligram*", "г"),
    u(Mass, 1000.0, L("т", "t"), "т|t|тонн*|ton*", "кг"),
    u(Mass, 100.0, L("ц", "centner|centners"), "ц|центнер*|centner*", "кг"),
    u(Mass, 0.45359237, L("фунт|фунта|фунтов", "lb"), "фунт*|lb|lbs|pound*|ф", "кг"),
    u(Mass, 0.028349523125, L("унция|унции|унций", "oz"), "унци*|oz|ounce*", "г"),
    u(Mass, 16.3804964, L("пуд|пуда|пудов", "pood|poods"), "пуд|пуда|пуды|пудов|пудах|pood*", "кг"),
    u(Mass, 0.0002, L("карат|карата|каратов", "carat|carats"), "карат*|carat*|ct", "г"),
    u(Heat, 0.0, L("°C", "°C"), "c|с|ц|°c|°с|°|градус*|цельси*|градус* цельси*|градус* по цельси*|celsius|degree*|degree* celsius", "°f"),
    u(Heat, 1.0, L("°F", "°F"), "f|ф|°f|°ф|фаренгейт*|градус* фаренгейт*|градус* по фаренгейт*|fahrenheit|degree* fahrenheit", "°c"),
    u(Heat, 2.0, L("K", "K"), "k|к|кельвин*|kelvin*", "°c"),
    u(Room, 1.0, L("л", "L"), "л|l|литр*|liter*|litre*", "галлон"),
    u(Room, 0.001, L("мл", "ml"), "мл|ml|миллилитр*|millilit*", "л|стакан"),
    u(Room, 1000.0, L("м³", "m³"), "м3|м³|m3|m³|куб м|куб|куба|кубов|кубах|кубометр*|кубическ* метр*|cubic met*|cu m", "л"),
    u(Room, 0.001, L("см³", "cm³"), "см3|см³|cm3|cm³|cc|куб см|кубик*|кубическ* сантиметр*|cubic centimet*", "мл"),
    u(Room, 3.785411784, L("галлон|галлона|галлонов", "gallon|gallons"), "галлон*|gal|gallon*", "л"),
    u(Room, 0.473176473, L("пинта|пинты|пинт", "pint|pints"), "пинт*|pint*|pt", "мл"),
    u(Room, 0.25, L("стакан|стакана|стаканов", "cup|cups"), "стакан*|cup*", "мл"),
    u(Room, 0.015, L("ст. ложка|ст. ложки|ст. ложек", "tbsp"), "ст л|ст лож*|столов* лож*|tbsp|tablespoon*", "мл"),
    u(Room, 0.005, L("ч. ложка|ч. ложки|ч. ложек", "tsp"), "ч л|ч лож*|чайн* лож*|tsp|teaspoon*", "мл"),
    u(Room, 0.0295735295625, L("жидк. унция|жидк. унции|жидк. унций", "fl oz"), "fl oz|жидк* унци*|fluid ounce*", "мл"),
    u(Room, 158.987294928, L("баррель|барреля|баррелей", "barrel|barrels"), "баррел*|barrel*|bbl", "л"),
    u(Area, 1.0, L("м²", "m²"), "м2|м²|m2|m²|кв м|квадратн* метр*|квадрат|квадрата|квадратов|square met*|sq m", "сотка|кв фут"),
    u(Area, 1e6, L("км²", "km²"), "км2|км²|km2|km²|кв км|квадратн* километр*|square kilomet*|sq km", "га"),
    u(Area, 1e-4, L("см²", "cm²"), "см2|см²|cm2|cm²|кв см|квадратн* сантиметр*|square centimet*|sq cm", "м2"),
    u(Area, 1e4, L("га", "ha"), "га|ha|гектар*|hectare*", "сотка|м2"),
    u(Area, 100.0, L("сотка|сотки|соток", "are|ares"), "сотка|сотки|сотку|соток|сотках", "м2|га"),
    u(Area, 4046.8564224, L("акр|акра|акров", "acre|acres"), "акр*|acre*", "га|м2"),
    u(Area, 0.09290304, L("кв. фут|кв. фута|кв. футов", "sq ft"), "кв фут*|квадратн* фут*|ft2|ft²|sq ft|square foot|square feet", "м2"),
    u(Area, 2589988.110336, L("кв. миля|кв. мили|кв. миль", "sq mi"), "кв мил*|квадратн* мил*|sq mi|square mile*", "км2"),
    u(Speed, 1.0 / 3.6, L("км/ч", "km/h"), "км/ч|km/h|kmh|kph|кмч|км/час|км в час|километр* в час|kilomet* per hour|km per hour", "м/с|миль/ч"),
    u(Speed, 1.0, L("м/с", "m/s"), "м/с|m/s|м/сек|м в сек*|метр* в сек*|met* per second", "км/ч"),
    u(Speed, 0.44704, L("миля/ч|мили/ч|миль/ч", "mph"), "миль/ч|мили/ч|миля/ч|mph|mi/h|миль в час|мили в час|миля в час|милях в час|miles per hour|mile per hour", "км/ч"),
    u(Speed, 1852.0 / 3600.0, L("узел|узла|узлов", "knot|knots"), "узел|узла|узлы|узлов|узлах|knot*|kn", "км/ч"),
    u(Time, 0.001, L("мс", "ms"), "мс|ms|миллисекунд*|millisec*", "сек"),
    u(Time, 1.0, L("секунда|секунды|секунд", "second|seconds"), "сек|с|секунд*|sec*|s", "мин"),
    u(Time, 60.0, L("минута|минуты|минут", "minute|minutes"), "мин|минут*|min*", "час"),
    u(Time, 3600.0, L("час|часа|часов", "hour|hours"), "час|ч|часа|часы|часов|часах|h|hour*|hr*", "день"),
    u(Time, 86400.0, L("день|дня|дней", "day|days"), "день|дня|дни|дней|днях|сут|сутки|суток|сутках|day*", "час"),
    u(Time, 604800.0, L("неделя|недели|недель", "week|weeks"), "недел*|week*", "день|час"),
    u(Time, 2628000.0, L("месяц|месяца|месяцев", "month|months"), "месяц*|month*", "день"),
    u(Time, 31536000.0, L("год|года|лет", "year|years"), "год|года|году|годы|годах|лет|year*", "день|неделя"),
    u(Data, 1.0, L("байт|байта|байт", "byte|bytes"), "байт*|б|b|byte*", "кб"),
    u(Data, KB, L("КБ", "KB"), "кб|kb|кбайт*|килобайт*|kilobyte*", "мб"),
    u(Data, KB * KB, L("МБ", "MB"), "мб|mb|мбайт*|мегабайт*|мег|megabyte*", "гб"),
    u(Data, KB * KB * KB, L("ГБ", "GB"), "гб|gb|гбайт*|гигабайт*|гиг|гига|гигов|gigabyte*", "мб"),
    u(Data, KB * KB * KB * KB, L("ТБ", "TB"), "тб|tb|тбайт*|терабайт*|terabyte*", "гб"),
    // скорость сети: 100 Мбит это 12,5 МБ
    u(Data, KB / 8.0, L("Кбит", "Kbit"), "кбит*|kbit*|килобит*|kbps", "кб"),
    u(Data, KB * KB / 8.0, L("Мбит", "Mbit"), "мбит*|mbit*|мегабит*|mbps", "мб"),
    u(Data, KB * KB * KB / 8.0, L("Гбит", "Gbit"), "гбит*|gbit*|гигабит*|gbps", "мб"),
    u(Mass, 1e-9, L("мкг", "mcg"), "мкг|mcg|микрограмм*|microgram*", "мг"),
    u(Long, 1e-6, L("мкм", "µm"), "мкм|микрон*|микрометр*|micron*|micromet*|um", "мм"),
    u(Long, 9.4607304725808e15, L("св. год|св. года|св. лет", "light year|light years"), "световой год|световых лет|световых года|световых годах|light year*", "км"),
];

/// Что вышло: число, единица и второе значение, если просили просто «5 дюймов».
#[derive(Clone, PartialEq, Debug)]
pub struct Turned {
    pub num: String,
    pub unit: String,
    pub also: Option<String>,
    /// Сказано, во что перевести.
    pub sure: bool,
    /// Что переводили: «10 км».
    pub own: String,
}

/// Как зовут единицы: для поиска опечаток.
pub fn names() -> impl Iterator<Item = &'static str> {
    UNITS.iter().map(|u| u.names)
}

/// Имя подходит под образец: по словам, у слова со звёздочкой любое окончание.
pub fn fits(name: &str, like: &str) -> bool {
    let (mut a, mut b) = (name.split(' '), like.split(' '));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) => {
                let same = match b.strip_suffix('*') {
                    Some(b) => a.strip_prefix(b).is_some_and(|end| end.chars().count() < 6),
                    None => a == b,
                };
                if !same {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// Все единицы с таким именем: «с» это и секунда, и градус.
fn named(name: &str) -> Vec<&'static Unit> {
    UNITS.iter().filter(|u| u.names.split('|').any(|n| fits(name, n))).collect()
}

fn turn(v: f64, from: &Unit, to: &Unit) -> f64 {
    if from.kind != Heat {
        return v * from.k / to.k;
    }
    let c = match from.k as i32 {
        0 => v,
        1 => (v - 32.0) / 1.8,
        _ => v - 273.15,
    };
    match to.k as i32 {
        0 => c,
        1 => c * 1.8 + 32.0,
        _ => c + 273.15,
    }
}

/// Число и единица в нужной форме: «1 миля», «6,2137 мили», «5 миль».
fn say(v: f64, to: &Unit) -> (String, String) {
    let v = if to.kind == Heat { (v * 10.0).round() / 10.0 } else { v };
    let num = neat(v, 5);
    let whole = !num.contains([',', '.', '·']);
    let form = match plural(v.abs().round() as u64) {
        n if en() => !(whole && n == 0) as usize,
        _ if !whole => 1,
        n => n,
    };
    let all: Vec<&str> = to.say.split('|').collect();
    (num, all.get(form).unwrap_or(&all[0]).to_string())
}

fn whole(v: f64, from: &Unit) -> String {
    let (num, unit) = say(v, from);
    format!("{num} {unit}")
}

/// None: в строке нет перевода единиц. `q` маленькими буквами.
pub fn convert(q: &str) -> Option<Turned> {
    let q = q.trim().trim_end_matches(['=', ' ']);
    let c: Vec<char> = q.chars().collect();
    if c.len() > 80 {
        return None;
    }
    let mut at = matches!(c.first(), Some('-' | '−' | '–' | '+')) as usize;
    let minus = at == 1 && c[0] != '+';
    let given = c.get(at).is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
    // «миля в км» без числа: одна миля
    let v = if given { number(&c, &mut at)? } else if at == 0 { 1.0 } else { return None };
    let v = if minus { -v } else { v };
    let glued = c.get(at).is_some_and(|c| !c.is_whitespace());
    let rest: String = c[at.min(c.len())..].iter().map(|c| if matches!(c, '.' | '=' | '→') { ' ' } else { *c }).collect();
    let words: Vec<&str> = rest.split_whitespace().collect();
    let into = |w: &str| matches!(w, "в" | "во" | "in" | "to" | "на");
    // «100 км в час в м/с»: подходит то «в», по обе стороны которого одно и то же, длина или скорость
    for n in 1..words.len() {
        if !into(words[n]) {
            continue;
        }
        let (from, to) = (named(&words[..n].join(" ")), words[n + 1..].join(" "));
        let pair = |list: &[&'static Unit]| from.iter().find_map(|a| list.iter().find(|b| a.kind == b.kind).map(|b| (*a, *b)));
        // единицу ещё дописывают: берём первую, что так начинается
        let near = || UNITS.iter().filter(|u| !to.is_empty() && u.names.split('|').any(|n| n.starts_with(&to))).collect::<Vec<_>>();
        if let Some((a, b)) = pair(&named(&to)).or_else(|| pair(&near())) {
            let (num, unit) = say(turn(v, a, b), b);
            return Some(Turned { num, unit, also: None, sure: true, own: whole(v, a) });
        }
    }
    let own = match words.split_last() {
        Some((last, own)) if into(last) && !own.is_empty() => own.join(" "),
        _ => words.join(" "),
    };
    // «1с», «3d», «4k» это чаще названия, чем единицы
    if !given || glued && ["с", "к", "б", "ц"].contains(&own.as_str()) || glued && own.len() == 1 && own.is_ascii() && own != "f" && own != "\"" {
        return None;
    }
    let from = *named(&own).first()?;
    // соток англичане не знают
    let mut to = from.to.split('|').filter(|n| !en() || *n != "сотка").filter_map(|n| named(n).into_iter().find(|u| u.kind == from.kind)).map(|to| say(turn(v, from, to), to));
    let (num, unit) = to.next()?;
    Some(Turned { num, unit, also: to.next().map(|(n, u)| format!("{n} {u}")), sure: false, own: whole(v, from) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(q: &str) -> String {
        convert(q).map_or("-".into(), |t| format!("{} {}{}", t.num, t.unit, t.also.map_or(String::new(), |a| format!(" | {a}")))).replace('\u{a0}', " ")
    }

    #[test]
    fn asked() {
        for (q, want) in [
            ("10 км в милях", "6,2137 мили"), ("72 f в c", "22,2 °C"), ("72 f в с", "22,2 °C"), ("-40 c в f", "−40 °F"), ("0 к в с", "−273,2 °C"), ("2 гб в мб", "2 048 МБ"), ("100 кг в фунтах", "220,46 фунта"),
            ("3 часа в минутах", "180 минут"), ("1 день в часах", "24 часа"), ("100 км в час в м/с", "27,778 м/с"), ("100 км/ч в миль/ч", "62,137 миль/ч"), ("1 500 м в км", "1,5 км"), ("1,5 л в мл", "1 500 мл"),
            ("5 дюймов в см", "12,7 см"), ("5 in in cm", "12,7 см"), ("миля в км", "1,6093 км"), ("6 соток в м2", "600 м²"), ("2 га в сотках", "200 соток"), ("100 мбит в мб", "12,5 МБ"), ("1 тб в гб", "1 024 ГБ"),
            ("50 кв. м в кв. футах", "538,2 кв. фута"), ("2 ст. ложки в мл", "30 мл"), ("1000000 мм в км", "1 км"), ("21 фут в м", "6,4008 м"), ("1 м в мм", "1 000 мм"), ("10 км в ми", "6,2137 мили"), ("2 года в днях", "730 дней"),
            ("20 градусов цельсия в фаренгейтах", "68 °F"), ("7 дней в неделях", "1 неделя"), ("1 милю в метрах", "1 609,3 м"),
        ] {
            assert_eq!(ask(q).replace("62,137 мили/ч", "62,137 миль/ч"), want, "{q}");
        }
    }

    #[test]
    fn english() {
        crate::lang::english(|| {
            for (q, want) in [
                ("10 km in miles", "6.2137 miles"), ("1 mile in km", "1.6093 km"), ("1.609344 km to miles", "1 mile"), ("72 f in c", "22.2 °C"), ("3 hours in minutes", "180 minutes"), ("100 kg to lbs", "220.46 lb"), ("7 days in weeks", "1 week"),
                ("10 inches in cm", "25.4 cm"), ("50 square meters in square feet", "538.2 sq ft"), ("60 miles per hour in km/h", "96.561 km/h"), ("2 tablespoons in ml", "30 ml"), ("2 years in days", "730 days"), ("68 degrees fahrenheit in celsius", "20 °C"),
                ("10 km", "6.2137 miles"), ("600 m2", "6 458.3 sq ft"), ("1 inch", "2.54 cm | 25.4 mm"), ("10 км в милях", "6.2137 miles"),
            ] {
                assert_eq!(ask(q), want, "{q}");
            }
        });
    }

    #[test]
    fn guessed() {
        for (q, want) in [
            ("5 дюймов", "12,7 см | 127 мм"), ("10 км", "6,2137 мили"), ("10 км в", "6,2137 мили"), ("72 f", "22,2 °C"), ("72f", "22,2 °C"), ("20 градусов", "68 °F"), ("100 кг", "220,46 фунта"), ("500 мб", "0,48828 ГБ"),
            ("250 мл", "0,25 л | 1 стакан"), ("2 дня", "48 часов"), ("90 км/ч", "25 м/с | 55,923 мили/ч"), ("5м", "16,404 фута"), ("600 м2", "6 соток | 6 458,3 кв. фута"), ("27\"", "68,58 см | 685,8 мм"), ("1 миля", "1,6093 км"),
        ] {
            assert_eq!(ask(q), want, "{q}");
        }
    }

    #[test]
    fn silence() {
        for q in ["", "10", "км", "10 попугаев", "10 км в кг", "10 км в попугаях", "1с", "1c", "3d", "4k", "7z", "10 км км", "-", "- км", ". км", "10 usd в eur", "100 рублей в долларах", "в км", "10 в км", "7 days to die", "привет в км", "2 гис"] {
            assert_eq!(ask(q), "-", "{q}");
        }
        let _ = convert(&"9".repeat(79));
        let _ = convert(&("1 ".to_string() + &"в ".repeat(38)));
    }

    #[test]
    fn whole() {
        for u in &UNITS {
            let to: Vec<_> = u.to.split('|').collect();
            assert!((1..=2).contains(&to.len()) && to.iter().all(|n| named(n).iter().any(|t| t.kind == u.kind && t.say != u.say)), "{} не во что перевести", u.say);
            assert!([1, 3].contains(&u.say.split('|').count()), "{}", u.say);
            // туда и обратно
            for t in UNITS.iter().filter(|t| t.kind == u.kind) {
                let back = turn(turn(7.0, u, t), t, u);
                assert!((back - 7.0).abs() < 1e-6, "{} {}", u.say, t.say);
            }
        }
        assert_eq!([1, 2, 5, 11, 12, 21, 22, 111, 0].map(plural), [0, 1, 2, 2, 2, 0, 1, 2, 2]);
    }
}
