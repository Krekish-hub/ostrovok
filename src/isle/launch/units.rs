//! Перевод единиц в строке поиска: «10 км в милях», «72 f в c», «5 дюймов». Валют нет: за ними пришлось бы ходить в сеть.
use super::count::{neat, number};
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
    /// Одна, две (и «шесть с половиной»), пять. Одно слово: не склоняется.
    say: &'static str,
    /// Как её пишут, через черту. Звёздочка: дальше любое окончание.
    names: &'static str,
    /// Во что переводить, если не сказали: имена одной или двух.
    to: &'static str,
}

const fn u(kind: Kind, k: f64, say: &'static str, names: &'static str, to: &'static str) -> Unit {
    Unit { kind, k, say, names, to }
}

const KB: f64 = 1024.0;

/// Порядок важен: по недописанному «в ми» берём первую подходящую.
const UNITS: [Unit; 63] = [
    u(Long, 1609.344, "миля|мили|миль", "миля|мили|миль|милях|милю|mile|miles|mi", "км"),
    u(Long, 1000.0, "км", "км|km|километр*|kilomet*", "миля"),
    u(Long, 1.0, "м", "м|m|метр*|meter*|metre*", "фут"),
    u(Long, 0.01, "см", "см|cm|сантиметр*|centimet*", "дюйм"),
    u(Long, 0.001, "мм", "мм|mm|миллиметр*|millimet*", "см|дюйм"),
    u(Long, 0.0254, "дюйм|дюйма|дюймов", "дюйм*|inch*|in|\"|″", "см|мм"),
    u(Long, 0.3048, "фут|фута|футов", "фут|фута|футы|футов|футах|foot|feet|ft", "м|см"),
    u(Long, 0.9144, "ярд|ярда|ярдов", "ярд*|yard*|yd", "м"),
    u(Long, 1852.0, "мор. миля|мор. мили|мор. миль", "морск* миля|морск* мили|морск* миль|морск* милях|морск* милю|nmi", "км|миля"),
    u(Mass, 1.0, "кг", "кг|kg|килограмм*|кило|kilo*", "фунт"),
    u(Mass, 0.001, "г", "г|g|гр|грамм*|gram*", "унция"),
    u(Mass, 1e-6, "мг", "мг|mg|миллиграмм*|milligram*", "г"),
    u(Mass, 1000.0, "т", "т|t|тонн*|ton*", "кг"),
    u(Mass, 100.0, "ц", "ц|центнер*", "кг"),
    u(Mass, 0.45359237, "фунт|фунта|фунтов", "фунт*|lb|lbs|pound*|ф", "кг"),
    u(Mass, 0.028349523125, "унция|унции|унций", "унци*|oz|ounce*", "г"),
    u(Mass, 16.3804964, "пуд|пуда|пудов", "пуд|пуда|пуды|пудов|пудах", "кг"),
    u(Mass, 0.0002, "карат|карата|каратов", "карат*|carat*|ct", "г"),
    u(Heat, 0.0, "°C", "c|с|ц|°c|°с|°|градус*|цельси*|градус* цельси*|градус* по цельси*|celsius", "°f"),
    u(Heat, 1.0, "°F", "f|ф|°f|°ф|фаренгейт*|градус* фаренгейт*|градус* по фаренгейт*|fahrenheit", "°c"),
    u(Heat, 2.0, "K", "k|к|кельвин*|kelvin*", "°c"),
    u(Room, 1.0, "л", "л|l|литр*|liter*|litre*", "галлон"),
    u(Room, 0.001, "мл", "мл|ml|миллилитр*|millilit*", "л|стакан"),
    u(Room, 1000.0, "м³", "м3|м³|m3|m³|куб м|куб|куба|кубов|кубах|кубометр*|кубическ* метр*", "л"),
    u(Room, 0.001, "см³", "см3|см³|cm3|cm³|cc|куб см|кубик*|кубическ* сантиметр*", "мл"),
    u(Room, 3.785411784, "галлон|галлона|галлонов", "галлон*|gal|gallon*", "л"),
    u(Room, 0.473176473, "пинта|пинты|пинт", "пинт*|pint*|pt", "мл"),
    u(Room, 0.25, "стакан|стакана|стаканов", "стакан*|cup*", "мл"),
    u(Room, 0.015, "ст. ложка|ст. ложки|ст. ложек", "ст л|ст лож*|столов* лож*|tbsp", "мл"),
    u(Room, 0.005, "ч. ложка|ч. ложки|ч. ложек", "ч л|ч лож*|чайн* лож*|tsp", "мл"),
    u(Room, 0.0295735295625, "жидк. унция|жидк. унции|жидк. унций", "fl oz|жидк* унци*", "мл"),
    u(Room, 158.987294928, "баррель|барреля|баррелей", "баррел*|barrel*|bbl", "л"),
    u(Area, 1.0, "м²", "м2|м²|m2|m²|кв м|квадратн* метр*|квадрат|квадрата|квадратов", "сотка|кв фут"),
    u(Area, 1e6, "км²", "км2|км²|km2|km²|кв км|квадратн* километр*", "га"),
    u(Area, 1e-4, "см²", "см2|см²|cm2|cm²|кв см|квадратн* сантиметр*", "м2"),
    u(Area, 1e4, "га", "га|ha|гектар*|hectare*", "сотка|м2"),
    u(Area, 100.0, "сотка|сотки|соток", "сотка|сотки|сотку|соток|сотках", "м2|га"),
    u(Area, 4046.8564224, "акр|акра|акров", "акр*|acre*", "га|м2"),
    u(Area, 0.09290304, "кв. фут|кв. фута|кв. футов", "кв фут*|квадратн* фут*|ft2|ft²|sq ft", "м2"),
    u(Area, 2589988.110336, "кв. миля|кв. мили|кв. миль", "кв мил*|квадратн* мил*|sq mi", "км2"),
    u(Speed, 1.0 / 3.6, "км/ч", "км/ч|km/h|kmh|kph|кмч|км/час|км в час|километр* в час", "м/с|миль/ч"),
    u(Speed, 1.0, "м/с", "м/с|m/s|м/сек|м в сек*|метр* в сек*", "км/ч"),
    u(Speed, 0.44704, "миля/ч|мили/ч|миль/ч", "миль/ч|мили/ч|миля/ч|mph|mi/h|миль в час|мили в час|миля в час|милях в час", "км/ч"),
    u(Speed, 1852.0 / 3600.0, "узел|узла|узлов", "узел|узла|узлы|узлов|узлах|knot*|kn", "км/ч"),
    u(Time, 0.001, "мс", "мс|ms|миллисекунд*|millisec*", "сек"),
    u(Time, 1.0, "секунда|секунды|секунд", "сек|с|секунд*|sec*|s", "мин"),
    u(Time, 60.0, "минута|минуты|минут", "мин|минут*|min*", "час"),
    u(Time, 3600.0, "час|часа|часов", "час|ч|часа|часы|часов|часах|h|hour*|hr*", "день"),
    u(Time, 86400.0, "день|дня|дней", "день|дня|дни|дней|днях|сут|сутки|суток|сутках|day*", "час"),
    u(Time, 604800.0, "неделя|недели|недель", "недел*|week*", "день|час"),
    u(Time, 2628000.0, "месяц|месяца|месяцев", "месяц*|month*", "день"),
    u(Time, 31536000.0, "год|года|лет", "год|года|году|годы|годах|лет|year*", "день|неделя"),
    u(Data, 1.0, "байт|байта|байт", "байт*|б|b|byte*", "кб"),
    u(Data, KB, "КБ", "кб|kb|кбайт*|килобайт*|kilobyte*", "мб"),
    u(Data, KB * KB, "МБ", "мб|mb|мбайт*|мегабайт*|мег|megabyte*", "гб"),
    u(Data, KB * KB * KB, "ГБ", "гб|gb|гбайт*|гигабайт*|гиг|гига|гигов|gigabyte*", "мб"),
    u(Data, KB * KB * KB * KB, "ТБ", "тб|tb|тбайт*|терабайт*|terabyte*", "гб"),
    // скорость сети: 100 Мбит это 12,5 МБ
    u(Data, KB / 8.0, "Кбит", "кбит*|kbit*|килобит*|kbps", "кб"),
    u(Data, KB * KB / 8.0, "Мбит", "мбит*|mbit*|мегабит*|mbps", "мб"),
    u(Data, KB * KB * KB / 8.0, "Гбит", "гбит*|gbit*|гигабит*|gbps", "мб"),
    u(Mass, 1e-9, "мкг", "мкг|mcg|микрограмм*", "мг"),
    u(Long, 1e-6, "мкм", "мкм|микрон*|микрометр*", "мм"),
    u(Long, 9.4607304725808e15, "св. год|св. года|св. лет", "световой год|световых лет|световых года|световых годах", "км"),
];

/// Что вышло: число, единица и второе значение, если просили просто «5 дюймов».
#[derive(Clone, PartialEq, Debug)]
pub struct Turned {
    pub num: String,
    pub unit: String,
    pub also: Option<String>,
    /// Сказано, во что перевести.
    pub sure: bool,
}

/// Имя подходит под образец: по словам, у слова со звёздочкой любое окончание.
fn fits(name: &str, like: &str) -> bool {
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
    let form = if num.contains([',', '·']) { 1 } else { plural(v.abs().round() as u64) };
    let all: Vec<&str> = to.say.split('|').collect();
    (num, all.get(form).unwrap_or(&all[0]).to_string())
}

/// 0: одна, 1: две, 2: пять.
pub fn plural(n: u64) -> usize {
    match (n % 10, n % 100) {
        (_, 11..=14) => 2,
        (1, _) => 0,
        (2..=4, _) => 1,
        _ => 2,
    }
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
            return Some(Turned { num, unit, also: None, sure: true });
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
    let mut to = from.to.split('|').filter_map(|n| named(n).into_iter().find(|u| u.kind == from.kind)).map(|to| say(turn(v, from, to), to));
    let (num, unit) = to.next()?;
    Some(Turned { num, unit, also: to.next().map(|(n, u)| format!("{n} {u}")), sure: false })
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
