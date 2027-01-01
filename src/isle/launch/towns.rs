//! Сколько времени в другом городе: «время в Токио», «который час в Нью-Йорке», «time in London». Интернет не нужен:
//! пояса и перевод часов знает сама Windows, здесь только имена городов.
use super::units::fits;
use super::when::{hours, secs, DAY};
use crate::bar::when::Moment;
use crate::lang::L;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::System::Time::*;

struct Town {
    name: L,
    /// Как ещё его пишут, через черту: слова маленькими буквами и без дефисов, «ё» как «е», звёздочка значит любое окончание.
    names: &'static str,
    /// Имя пояса в Windows без « Standard Time».
    zone: &'static str,
}

const fn t(name: L, names: &'static str, zone: &'static str) -> Town {
    Town { name, names, zone }
}

/// По недописанному имени берём первый подходящий, поэтому известные стоят выше.
static TOWNS: [Town; 126] = [
    t(L("Москва", "Moscow"), "москв*|мск|росси*|moscow|russia", "Russian"),
    t(L("Санкт-Петербург", "Saint Petersburg"), "санкт петербург*|петербург*|питер*|спб|saint petersburg|st petersburg|petersburg", "Russian"),
    t(L("Калининград", "Kaliningrad"), "калининград*|kaliningrad", "Kaliningrad"),
    t(L("Самара", "Samara"), "самара|самаре|самары|самару|тольятти|samara", "Russia Time Zone 3"),
    t(L("Ижевск", "Izhevsk"), "ижевск*|izhevsk", "Russia Time Zone 3"),
    t(L("Саратов", "Saratov"), "саратов*|saratov", "Saratov"),
    t(L("Астрахань", "Astrakhan"), "астрахан*|astrakhan", "Astrakhan"),
    t(L("Волгоград", "Volgograd"), "волгоград*|volgograd", "Volgograd"),
    t(L("Казань", "Kazan"), "казан*|kazan", "Russian"),
    t(L("Нижний Новгород", "Nizhny Novgorod"), "нижн* новгород*|nizhny novgorod", "Russian"),
    t(L("Сочи", "Sochi"), "сочи|sochi", "Russian"),
    t(L("Краснодар", "Krasnodar"), "краснодар*|krasnodar", "Russian"),
    t(L("Ростов-на-Дону", "Rostov-on-Don"), "ростов*|ростов* на дону|rostov|rostov on don", "Russian"),
    t(L("Воронеж", "Voronezh"), "воронеж*|voronezh", "Russian"),
    t(L("Мурманск", "Murmansk"), "мурманск*|murmansk", "Russian"),
    t(L("Екатеринбург", "Yekaterinburg"), "екатеринбург*|екб|yekaterinburg|ekaterinburg", "Ekaterinburg"),
    t(L("Челябинск", "Chelyabinsk"), "челябинск*|chelyabinsk", "Ekaterinburg"),
    t(L("Уфа", "Ufa"), "уфа|уфе|уфы|ufa", "Ekaterinburg"),
    t(L("Пермь", "Perm"), "пермь|перми|perm", "Ekaterinburg"),
    t(L("Тюмень", "Tyumen"), "тюмен*|tyumen", "Ekaterinburg"),
    t(L("Сургут", "Surgut"), "сургут*|surgut", "Ekaterinburg"),
    t(L("Омск", "Omsk"), "омск*|omsk", "Omsk"),
    t(L("Новосибирск", "Novosibirsk"), "новосибирск*|новосиб*|нск|novosibirsk", "N. Central Asia"),
    t(L("Томск", "Tomsk"), "томск*|tomsk", "Tomsk"),
    t(L("Барнаул", "Barnaul"), "барнаул*|barnaul", "Altai"),
    t(L("Кемерово", "Kemerovo"), "кемеров*|новокузнецк*|kemerovo", "North Asia"),
    t(L("Красноярск", "Krasnoyarsk"), "красноярск*|krasnoyarsk", "North Asia"),
    t(L("Норильск", "Norilsk"), "норильск*|norilsk", "North Asia"),
    t(L("Иркутск", "Irkutsk"), "иркутск*|irkutsk", "North Asia East"),
    t(L("Улан-Удэ", "Ulan-Ude"), "улан удэ|ulan ude", "North Asia East"),
    t(L("Чита", "Chita"), "чита|чите|читы|chita", "Transbaikal"),
    t(L("Якутск", "Yakutsk"), "якутск*|yakutsk", "Yakutsk"),
    t(L("Благовещенск", "Blagoveshchensk"), "благовещенск*|blagoveshchensk", "Yakutsk"),
    t(L("Владивосток", "Vladivostok"), "владивосток*|vladivostok", "Vladivostok"),
    t(L("Хабаровск", "Khabarovsk"), "хабаровск*|khabarovsk", "Vladivostok"),
    t(L("Южно-Сахалинск", "Yuzhno-Sakhalinsk"), "южно сахалинск*|сахалин*|yuzhno sakhalinsk|sakhalin", "Sakhalin"),
    t(L("Магадан", "Magadan"), "магадан*|magadan", "Magadan"),
    t(L("Петропавловск", "Petropavlovsk"), "петропавловск*|петропавловск* камчатск*|камчатк*|petropavlovsk|kamchatka", "Russia Time Zone 11"),
    t(L("Минск", "Minsk"), "минск*|беларус*|белорусси*|minsk|belarus", "Belarus"),
    t(L("Киев", "Kyiv"), "киев*|украин*|kyiv|kiev|ukraine", "FLE"),
    t(L("Кишинёв", "Chisinau"), "кишинев*|молдов*|молдави*|chisinau|moldova", "E. Europe"),
    t(L("Тбилиси", "Tbilisi"), "тбилиси|батуми|грузи*|tbilisi|batumi", "Georgian"),
    t(L("Ереван", "Yerevan"), "ереван*|армени*|yerevan|armenia", "Caucasus"),
    t(L("Баку", "Baku"), "баку|азербайджан*|baku|azerbaijan", "Azerbaijan"),
    t(L("Алматы", "Almaty"), "алматы|алма ат*|almaty", "West Asia"),
    t(L("Астана", "Astana"), "астан*|казахстан*|astana|kazakhstan", "West Asia"),
    t(L("Ташкент", "Tashkent"), "ташкент*|самарканд*|узбекистан*|tashkent|samarkand|uzbekistan", "West Asia"),
    t(L("Бишкек", "Bishkek"), "бишкек*|киргизи*|кыргызстан*|bishkek|kyrgyzstan", "Central Asia"),
    t(L("Душанбе", "Dushanbe"), "душанбе|таджикистан*|dushanbe|tajikistan", "West Asia"),
    t(L("Ашхабад", "Ashgabat"), "ашхабад*|туркмени*|туркменистан*|ashgabat|turkmenistan", "West Asia"),
    t(L("Лондон", "London"), "лондон*|англи*|великобритани*|london|england|uk", "GMT"),
    t(L("Дублин", "Dublin"), "дублин*|ирланди*|dublin|ireland", "GMT"),
    t(L("Лиссабон", "Lisbon"), "лиссабон*|португали*|lisbon|portugal", "GMT"),
    t(L("Рейкьявик", "Reykjavik"), "рейкьявик*|исланди*|reykjavik|iceland", "Greenwich"),
    t(L("Париж", "Paris"), "париж*|франци*|paris|france", "Romance"),
    t(L("Мадрид", "Madrid"), "мадрид*|испани*|madrid|spain", "Romance"),
    t(L("Барселона", "Barcelona"), "барселон*|barcelona", "Romance"),
    t(L("Брюссель", "Brussels"), "брюссел*|бельги*|brussels|belgium", "Romance"),
    t(L("Копенгаген", "Copenhagen"), "копенгаген*|дани*|copenhagen|denmark", "Romance"),
    t(L("Берлин", "Berlin"), "берлин*|германи*|berlin|germany", "W. Europe"),
    t(L("Мюнхен", "Munich"), "мюнхен*|munich", "W. Europe"),
    t(L("Рим", "Rome"), "рим|риме|рима|итали*|rome|italy", "W. Europe"),
    t(L("Милан", "Milan"), "милан*|milan", "W. Europe"),
    t(L("Амстердам", "Amsterdam"), "амстердам*|нидерланд*|голланди*|amsterdam|netherlands", "W. Europe"),
    t(L("Вена", "Vienna"), "вена|вене|вены|австри*|vienna|austria", "W. Europe"),
    t(L("Цюрих", "Zurich"), "цюрих*|женев*|берн*|швейцари*|zurich|geneva|switzerland", "W. Europe"),
    t(L("Стокгольм", "Stockholm"), "стокгольм*|швеци*|stockholm|sweden", "W. Europe"),
    t(L("Осло", "Oslo"), "осло|норвеги*|oslo|norway", "W. Europe"),
    t(L("Прага", "Prague"), "праг*|чехи*|prague|czechia", "Central Europe"),
    t(L("Будапешт", "Budapest"), "будапешт*|венгри*|budapest|hungary", "Central Europe"),
    t(L("Белград", "Belgrade"), "белград*|серби*|belgrade|serbia", "Central Europe"),
    t(L("Подгорица", "Podgorica"), "подгориц*|черногори*|будва|будве|podgorica|montenegro", "Central Europe"),
    t(L("Варшава", "Warsaw"), "варшав*|польш*|warsaw|poland", "Central European"),
    t(L("Хельсинки", "Helsinki"), "хельсинки|финлянди*|helsinki|finland", "FLE"),
    t(L("Рига", "Riga"), "рига|риге|риги|латви*|riga|latvia", "FLE"),
    t(L("Таллин", "Tallinn"), "таллин*|эстони*|tallinn|estonia", "FLE"),
    t(L("Вильнюс", "Vilnius"), "вильнюс*|литв*|vilnius|lithuania", "FLE"),
    t(L("София", "Sofia"), "софия|софии|болгари*|sofia|bulgaria", "FLE"),
    t(L("Афины", "Athens"), "афин*|греци*|athens|greece", "GTB"),
    t(L("Бухарест", "Bucharest"), "бухарест*|румыни*|bucharest|romania", "GTB"),
    t(L("Никосия", "Nicosia"), "никоси*|лимассол*|кипр*|nicosia|limassol|cyprus", "GTB"),
    t(L("Стамбул", "Istanbul"), "стамбул*|анкар*|анталь*|анталия|анталии|турци*|istanbul|ankara|antalya|turkey", "Turkey"),
    t(L("Тель-Авив", "Tel Aviv"), "тель авив*|иерусалим*|израил*|tel aviv|jerusalem|israel", "Israel"),
    t(L("Каир", "Cairo"), "каир*|хургад*|шарм эль шейх*|египет*|египт*|cairo|egypt", "Egypt"),
    t(L("Эр-Рияд", "Riyadh"), "эр рияд*|рияд*|мекк*|медин*|доха|дохе|катар*|riyadh|mecca|doha|qatar", "Arab"),
    t(L("Дубай", "Dubai"), "дубай|дубае|дубая|абу даби|оаэ|эмират*|dubai|abu dhabi|uae", "Arabian"),
    t(L("Тегеран", "Tehran"), "тегеран*|иран*|tehran|iran", "Iran"),
    t(L("Дели", "Delhi"), "дели|мумба*|бангалор*|гоа|инди*|delhi|mumbai|bangalore|goa|india", "India"),
    t(L("Карачи", "Karachi"), "карачи|исламабад*|пакистан*|karachi|islamabad|pakistan", "Pakistan"),
    t(L("Коломбо", "Colombo"), "коломбо|шри ланк*|colombo|sri lanka", "Sri Lanka"),
    t(L("Катманду", "Kathmandu"), "катманду|непал*|kathmandu|nepal", "Nepal"),
    t(L("Мале", "Male"), "мале|мальдив*|male|maldives", "West Asia"),
    t(L("Бангкок", "Bangkok"), "бангкок*|пхукет*|паттай*|таиланд*|тайланд*|bangkok|phuket|pattaya|thailand", "SE Asia"),
    t(L("Ханой", "Hanoi"), "ханой|ханое|ханоя|хошимин*|нячанг*|дананг*|вьетнам*|hanoi|ho chi minh|nha trang|vietnam", "SE Asia"),
    t(L("Джакарта", "Jakarta"), "джакарт*|jakarta", "SE Asia"),
    t(L("Бали", "Bali"), "бали|денпасар*|bali", "Singapore"),
    t(L("Сингапур", "Singapore"), "сингапур*|singapore", "Singapore"),
    t(L("Куала-Лумпур", "Kuala Lumpur"), "куала лумпур*|малайзи*|kuala lumpur|malaysia", "Singapore"),
    t(L("Манила", "Manila"), "манил*|филиппин*|manila|philippines", "Singapore"),
    t(L("Пекин", "Beijing"), "пекин*|кита*|beijing|china", "China"),
    t(L("Шанхай", "Shanghai"), "шанха*|гуанчжоу|шэньчжэн*|shanghai|guangzhou|shenzhen", "China"),
    t(L("Гонконг", "Hong Kong"), "гонконг*|hong kong", "China"),
    t(L("Тайбэй", "Taipei"), "тайбэ*|тайван*|taipei|taiwan", "Taipei"),
    t(L("Токио", "Tokyo"), "токио|осака|осаке|киото|япони*|tokyo|osaka|kyoto|japan", "Tokyo"),
    t(L("Сеул", "Seoul"), "сеул*|коре*|seoul|korea", "Korea"),
    t(L("Улан-Батор", "Ulaanbaatar"), "улан батор*|монголи*|ulaanbaatar|mongolia", "Ulaanbaatar"),
    t(L("Перт", "Perth"), "перт|перте|perth", "W. Australia"),
    t(L("Сидней", "Sydney"), "сидне*|мельбурн*|канберр*|австрали*|sydney|melbourne|canberra|australia", "AUS Eastern"),
    t(L("Окленд", "Auckland"), "окленд*|веллингтон*|нов* зеланди*|auckland|wellington|new zealand", "New Zealand"),
    t(L("Нью-Йорк", "New York"), "нью йорк*|new york|nyc|ny", "Eastern"),
    t(L("Вашингтон", "Washington"), "вашингтон*|washington", "Eastern"),
    t(L("Майами", "Miami"), "майами|бостон*|флорид*|miami|boston|florida", "Eastern"),
    t(L("Торонто", "Toronto"), "торонто|монреал*|оттав*|toronto|montreal|ottawa", "Eastern"),
    t(L("Чикаго", "Chicago"), "чикаго|даллас*|хьюстон*|техас*|остин*|chicago|dallas|houston|texas|austin", "Central"),
    t(L("Денвер", "Denver"), "денвер*|denver", "Mountain"),
    t(L("Лос-Анджелес", "Los Angeles"), "лос анджелес*|лас вегас*|калифорни*|los angeles|la|las vegas|california", "Pacific"),
    t(L("Сан-Франциско", "San Francisco"), "сан франциско|сиэтл*|san francisco|seattle", "Pacific"),
    t(L("Ванкувер", "Vancouver"), "ванкувер*|vancouver", "Pacific"),
    t(L("Гонолулу", "Honolulu"), "гонолулу|гаваи|гаваях|гавайи|гавайях|honolulu|hawaii", "Hawaiian"),
    t(L("Мехико", "Mexico City"), "мехико|мексик*|mexico city|mexico", "Central (Mexico)"),
    t(L("Гавана", "Havana"), "гаван*|куб*|варадеро|havana|cuba", "Cuba"),
    t(L("Санто-Доминго", "Santo Domingo"), "санто доминго|доминикан*|пунта кан*|santo domingo|punta cana", "SA Western"),
    t(L("Сан-Паулу", "São Paulo"), "сан паулу|рио|рио де жанейро|бразили*|sao paulo|são paulo|rio|rio de janeiro|brazil", "E. South America"),
    t(L("Буэнос-Айрес", "Buenos Aires"), "буэнос айрес*|аргентин*|buenos aires|argentina", "Argentina"),
    t(L("Кейптаун", "Cape Town"), "кейптаун*|йоханнесбург*|юар|cape town|johannesburg|south africa", "South Africa"),
    t(L("Найроби", "Nairobi"), "найроби|кени*|занзибар*|танзани*|nairobi|kenya|zanzibar|tanzania", "E. Africa"),
];

/// Как зовут города: для поиска опечаток.
pub fn names() -> impl Iterator<Item = &'static str> {
    TOWNS.iter().map(|t| t.names)
}

/// О времени ли речь, и слова, которые ничего не меняют.
const ASK: &str = "время|времени|час|часы|time|clock";
const REST: &str = "в|во|на|сейчас|сколько|который|какое|текущее|местное|что|in|at|now|what|what's|whats|is|it|the|current|local|there";

/// Который час в городе и насколько это больше или меньше, чем здесь.
#[derive(Clone, PartialEq, Debug)]
pub struct Clock {
    pub time: String,
    pub town: &'static str,
    pub gap: String,
    /// Город назван целиком, а не угадан по началу.
    pub sure: bool,
}

/// Город из вопроса. Без слова о времени «москва» остаётся просто словом для поиска.
fn named(q: &str) -> Option<(&'static Town, bool)> {
    let low = q.to_lowercase().replace('ё', "е").replace('-', " ");
    let (mut asked, mut own) = (false, Vec::new());
    for w in low.split_whitespace().map(|w| w.trim_matches(['?', ',', '.', '!'])).filter(|w| !w.is_empty()) {
        if ASK.split('|').any(|a| a == w) {
            asked = true;
        } else if !own.is_empty() || !REST.split('|').any(|a| a == w) {
            own.push(w);
        }
    }
    while own.last().is_some_and(|w| REST.split('|').any(|a| a == *w)) {
        own.pop();
    }
    let own = own.join(" ");
    if !asked || own.is_empty() {
        return None;
    }
    if let Some(t) = TOWNS.iter().find(|t| t.names.split('|').any(|n| fits(&own, n))) {
        return Some((t, true));
    }
    // имя ещё дописывают
    let near = |t: &&Town| t.names.split('|').any(|n| n.trim_end_matches('*').starts_with(&own));
    TOWNS.iter().find(near).filter(|_| own.chars().count() > 2).map(|t| (t, false))
}

/// Запись о поясе в реестре, значение `TZI`: так она описана у `TIME_ZONE_INFORMATION`.
#[repr(C)]
#[derive(Default)]
struct Tzi {
    bias: i32,
    standard: i32,
    daylight: i32,
    to_standard: SYSTEMTIME,
    to_daylight: SYSTEMTIME,
}

/// «Central (Mexico)» у Windows «Central Standard Time (Mexico)», а у поздних поясов России слова «Standard» нет.
fn full(zone: &str) -> String {
    match zone.split_once(" (") {
        _ if zone.contains("Time Zone") => zone.to_string(),
        Some((a, b)) => format!("{a} Standard Time ({b}"),
        None => format!("{zone} Standard Time"),
    }
}

/// Время в поясе Windows с таким именем. Открываем сразу нужную запись: `EnumDynamicTimeZoneInformation` перебирает
/// все полторы сотни с их переводами, это 50 мс на каждую набранную букву.
pub(in super::super) fn there(zone: &str, utc: &SYSTEMTIME) -> Option<SYSTEMTIME> {
    let key = full(zone);
    let path = HSTRING::from(format!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\{key}"));
    let (mut t, mut n) = (Tzi::default(), size_of::<Tzi>() as u32);
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &path, w!("TZI"), RRF_RT_REG_BINARY, None, Some(&mut t as *mut _ as _), Some(&mut n)) }.ok().ok().filter(|_| n as usize == size_of::<Tzi>())?;
    let mut one = DYNAMIC_TIME_ZONE_INFORMATION { Bias: t.bias, StandardBias: t.standard, DaylightBias: t.daylight, StandardDate: t.to_standard, DaylightDate: t.to_daylight, ..Default::default() };
    one.TimeZoneKeyName.iter_mut().zip(key.encode_utf16().take(127)).for_each(|(a, b)| *a = b);
    let mut out = SYSTEMTIME::default();
    let mut rule = TIME_ZONE_INFORMATION::default();
    unsafe {
        // правила перевода часов у каждого года свои
        GetTimeZoneInformationForYear(utc.wYear, Some(&one), &mut rule).ok()?;
        SystemTimeToTzSpecificLocalTime(Some(&rule), utc, &mut out).ok()?;
    }
    Some(out)
}

fn moment(t: &SYSTEMTIME) -> Moment {
    Moment { year: t.wYear as i32, month: t.wMonth as i32, day: t.wDay as i32, hour: t.wHour as i32, min: t.wMinute as i32, sec: t.wSecond as i32, ms: 0 }
}

/// «на 6 ч больше», а если там уже другой день, то и он.
fn gap(there: &Moment, here: &Moment) -> String {
    // часы на секунду разошлись, пока спрашивали: пояса бывают только по четверти часа
    let min = ((secs(there) - secs(here)) as f64 / 900.0).round() as i64 * 15;
    let day = match secs(there).div_euclid(DAY) - secs(here).div_euclid(DAY) {
        1 => t!(", завтра", ", tomorrow"),
        -1 => t!(", вчера", ", yesterday"),
        _ => "",
    };
    if min == 0 {
        return t!("как у вас", "same as yours").into();
    }
    let sign = if min > 0 { "+" } else { "−" };
    let (h, m) = (min.abs() / 60, min.abs() % 60);
    let long = if m == 0 { f!("{h} ч", "{h} h") } else { f!("{h} ч {m} мин", "{h} h {m} min") };
    format!("{sign}{long}{day}")
}

/// None: спрашивали не о времени в городе.
pub fn read(q: &str) -> Option<Clock> {
    let (town, sure) = named(q)?;
    let (utc, here) = unsafe { (GetSystemTime(), GetLocalTime()) };
    let own = moment(&there(town.zone, &utc)?);
    Some(Clock { time: hours(&own), town: town.name.t(), gap: gap(&own, &moment(&here)), sure })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking() {
        let town = |q: &str| named(q).map_or("-".into(), |(t, sure)| format!("{}{}", t.name.t(), if sure { "" } else { "?" }));
        for (q, want) in [
            ("время в токио", "Токио"), ("Который час в Нью-Йорке?", "Нью-Йорк"), ("сколько времени в лондоне", "Лондон"), ("сколько сейчас времени в новосибирске", "Новосибирск"), ("время москва", "Москва"), ("токио время", "Токио"),
            ("time in london", "Лондон"), ("what time is it in new york", "Нью-Йорк"), ("tokyo time", "Токио"), ("what time is it in tokyo now", "Токио"), ("время в японии", "Токио"), ("время на бали", "Бали"), ("время в кишинёве", "Кишинёв"),
            ("время в ростове-на-дону", "Ростов-на-Дону"), ("время в екатеринбурге", "Екатеринбург"), ("время на камчатке", "Петропавловск"), ("время в тоги", "-"), ("время в влад", "Владивосток?"), ("время в ток", "Токио?"),
            ("время", "-"), ("время в", "-"), ("время в игре", "-"), ("экранное время", "-"), ("дата и время", "-"), ("москва", "-"), ("сколько времени за компьютером", "-"), ("сколько времени", "-"), ("час", "-"), ("time", "-"), ("screen time", "-"), ("", "-"), ("время в м", "-"),
        ] {
            assert_eq!(town(q), want, "{q}");
        }
    }

    /// Каждый пояс Windows знает, а каждое имя находит свой город.
    #[test]
    fn whole() {
        let utc = unsafe { GetSystemTime() };
        for zone in TOWNS.iter().map(|t| t.zone).collect::<std::collections::BTreeSet<_>>() {
            assert!(there(zone, &utc).is_some(), "нет пояса {zone}");
        }
        for (n, t) in TOWNS.iter().enumerate() {
            for name in t.names.split('|') {
                assert!(name.to_lowercase() == name && !name.contains(['ё', '-']), "{name}");
                let own = format!("время {}", name.replace('*', ""));
                assert!(named(&own).is_some_and(|(f, _)| std::ptr::eq(f, &TOWNS[n])), "{name} ведёт не в {}", t.name.0);
            }
            for name in [t.name.0, t.name.1] {
                assert!(named(&format!("время {name}")).is_some_and(|(f, sure)| sure && std::ptr::eq(f, &TOWNS[n])), "{name}");
            }
        }
    }

    /// Каждый пояс, прочитанный нами, даёт то же, что и перечень самой Windows: зимой, летом и в прошлые годы.
    #[test]
    fn same() {
        let mut rest: std::collections::BTreeSet<_> = TOWNS.iter().map(|t| t.zone).collect();
        let (mut one, mut n) = (DYNAMIC_TIME_ZONE_INFORMATION::default(), 0);
        while unsafe { EnumDynamicTimeZoneInformation(n, &mut one) } == 0 {
            n += 1;
            // за нулём там лежит хвост прежнего имени
            let key = String::from_utf16_lossy(one.TimeZoneKeyName.split(|c| *c == 0).next().unwrap());
            if let Some(zone) = rest.iter().copied().find(|z| full(z) == key) {
                rest.remove(zone);
                for (year, month) in [(2010, 1), (2010, 7), (2015, 4), (2020, 11), (2026, 1), (2026, 7), (2030, 10)] {
                    let utc = SYSTEMTIME { wYear: year, wMonth: month, wDay: 15, wHour: 12, ..Default::default() };
                    let (mut out, mut rule) = (SYSTEMTIME::default(), TIME_ZONE_INFORMATION::default());
                    unsafe {
                        GetTimeZoneInformationForYear(year, Some(&one), &mut rule).unwrap();
                        SystemTimeToTzSpecificLocalTime(Some(&rule), &utc, &mut out).unwrap();
                    }
                    assert_eq!(there(zone, &utc), Some(out), "{zone}, {month}.{year}");
                }
            }
        }
        assert!(rest.is_empty(), "{rest:?}");
        assert!(there("Нет такого", &SYSTEMTIME::default()).is_none());
    }

    /// Перевод часов: летом в Нью-Йорке на час больше, а в Токио его нет.
    #[test]
    fn summer() {
        let at = |zone: &str, month, hour| {
            let t = moment(&there(zone, &SYSTEMTIME { wYear: 2025, wMonth: month, wDay: 15, wHour: hour, ..Default::default() }).unwrap());
            (t.day, hours(&t))
        };
        assert_eq!([at("Eastern", 1, 12), at("Eastern", 7, 12)], [(15, "7:00".into()), (15, "8:00".into())]);
        assert_eq!([at("Tokyo", 1, 12), at("Tokyo", 7, 20)], [(15, "21:00".into()), (16, "5:00".into())]);
        assert_eq!([at("Russian", 7, 12), at("India", 1, 12), at("Russia Time Zone 11", 1, 12)], [(15, "15:00".into()), (15, "17:30".into()), (16, "0:00".into())]);
    }

    #[test]
    fn gaps() {
        let t = |day, hour, min, sec| Moment { year: 2026, month: 12, day, hour, min, sec, ms: 0 };
        let here = t(25, 20, 0, 0);
        assert_eq!([t(26, 2, 0, 1), t(25, 12, 0, 0), t(25, 22, 30, 0), t(25, 20, 0, 0), t(24, 19, 0, 0)].map(|m| gap(&m, &here)), ["+6 ч, завтра", "−8 ч", "+2 ч 30 мин", "как у вас", "−25 ч, вчера"]);
        crate::lang::english(|| assert_eq!(gap(&t(26, 2, 0, 0), &here), "+6 h, tomorrow"));
    }
}
