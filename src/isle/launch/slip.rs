//! Опечатки в строке поиска: «10 долар», «время в Маскве», «chorme». Сначала строку читают как набрано, а сюда приходят,
//! только если её никто не понял: точное совпадение всегда важнее похожего.
use super::{money, towns, units};

/// Одинаковые буквы подряд считаем одной: «доллар» и «долар» это одно слово.
fn thin(w: &str) -> Vec<char> {
    let mut c: Vec<char> = w.chars().collect();
    c.dedup();
    c
}

/// Сколько букв лишних, пропущенных, чужих или переставленных с соседней.
fn far(a: &[char], b: &[char]) -> usize {
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for k in 0..=b.len() {
            d[i][k] = if i == 0 || k == 0 {
                i + k
            } else {
                let same = (a[i - 1] != b[k - 1]) as usize;
                let near = (d[i - 1][k] + 1).min(d[i][k - 1] + 1).min(d[i - 1][k - 1] + same);
                let turned = i > 1 && k > 1 && a[i - 1] == b[k - 2] && a[i - 2] == b[k - 1];
                if turned { near.min(d[i - 2][k - 2] + 1) } else { near }
            };
        }
    }
    d[a.len()][b.len()]
}

/// В первой букве не ошибаются, разве что переставят её со второй.
fn head(a: &[char], b: &[char]) -> bool {
    a.first() == b.first() || a.len() > 1 && b.len() > 1 && (a[0], a[1]) == (b[1], b[0])
}

/// Сколько ошибок прощаем слову из стольких букв.
fn most(long: usize) -> usize {
    match long {
        0..=4 => 0,
        5..=7 => 1,
        _ => 2,
    }
}

/// Окончания, которые бывают у наших слов: иначе «рубин» сошёл бы за рубли.
const ENDS: &str = "|а|у|е|ы|и|о|я|ю|ь|ов|ев|ей|ам|ах|ом|ем|ой|ям|ях|ами|ями|ья|ии|ий|ию|ией|их|ых|s|es";

/// Насколько слово похоже на образец и как его надо было написать. `strict`: прощаем только лишние и пропущенные двойные.
fn like(w: &str, name: &str, strict: bool) -> Option<(usize, String)> {
    let stem = name.trim_end_matches('*');
    let (own, long) = (thin(stem), stem.chars().count());
    if long < 4 {
        return None;
    }
    let most = if strict { 0 } else { most(long) };
    let try_ = |end: &str| {
        let part = thin(w.strip_suffix(end)?);
        let k = (part.len().abs_diff(own.len()) <= most && head(&part, &own)).then(|| far(&part, &own)).filter(|k| *k <= most)?;
        Some((k, format!("{stem}{end}")))
    };
    if stem.len() == name.len() { try_("") } else { ENDS.split('|').filter_map(try_).min_by_key(|x| x.0) }
}

/// Слова, вокруг которых строится вопрос.
const ASK: &str = "таймер|timer|time|clock|курс|курсы|rate|rates|время|времени|сколько|который|минута|минуты|минут|минуту|minutes|секунд*|seconds";

/// Строка, в которой слова с ошибкой заменены на знакомые. None: исправлять нечего. `q` маленькими буквами.
pub fn fix(q: &str) -> Option<String> {
    if q.chars().count() > 60 {
        return None;
    }
    let low = q.replace('ё', "е");
    let mut words: Vec<String> = low.split_whitespace().map(String::from).collect();
    let mut any = false;
    let mut mend = |words: &mut Vec<String>, names: &[(&str, bool)]| {
        for w in words.iter_mut().filter(|w| w.chars().count() > 3 && w.chars().all(char::is_alphabetic)) {
            if names.iter().any(|(n, _)| units::fits(w, n)) {
                continue;
            }
            if let Some((_, new)) = names.iter().filter_map(|(n, strict)| like(w, n, *strict)).min_by_key(|x| x.0) {
                (*w, any) = (new, true);
            }
        }
    };
    let ask: Vec<_> = ASK.split('|').map(|n| (n, false)).collect();
    // «москва» и «градусник» сами по себе это просто слова для поиска: правим, только если рядом есть о чём спросить
    let number = low.contains(|c: char| c.is_ascii_digit());
    let has = |words: &[String], all: &str| words.iter().any(|w| all.split('|').any(|a| a == w));
    if number || words.len() > 1 {
        mend(&mut words, &ask);
    }
    if has(&words, "время|времени|час|time|clock") {
        mend(&mut words, &ask.into_iter().chain(towns::names().flat_map(parts).map(|n| (n, false))).collect::<Vec<_>>());
    } else if number || has(&words, "курс|курсы|rate|в|во|in|to") {
        let coins = money::names().flat_map(parts).map(|n| (n, false));
        // единиц много, и короткие похожи на что угодно: «3 карты» это не караты
        let units = units::names().flat_map(parts).map(|n| (n, n.trim_end_matches('*').chars().count() < 6));
        mend(&mut words, &ask.into_iter().chain(coins).chain(units).collect::<Vec<_>>());
    }
    any.then(|| words.join(" "))
}

/// Отдельные слова из «имя|другое имя».
fn parts(names: &'static str) -> impl Iterator<Item = &'static str> {
    names.split(['|', ' ']).map(|n| n.trim_start_matches('?')).filter(|n| !n.is_empty())
}

/// `q`, в котором каждое слово это начало одного из слов `names`, самого похожего. None: какое-то ни на что не похоже
/// или всё и так верно. Всё маленькими буквами.
pub fn mend<'a>(q: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let split = |t: &str| t.replace('ё', "е").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let want = split(q);
    if want.iter().all(|w| w.chars().count() < 5) || q.chars().count() > 60 {
        return None;
    }
    let have: Vec<String> = names.flat_map(split).collect();
    let one = |w: &String| {
        if have.iter().any(|h| h.starts_with(w.as_str())) {
            return Some(w.clone());
        }
        let most = if w.chars().all(char::is_alphabetic) { most(w.chars().count()) } else { 0 };
        let own = thin(w);
        let near = |h: &String| {
            let full = thin(h);
            // слово ещё дописывают: сравниваем с началом почти такой же длины
            let ends = own.len().saturating_sub(most)..=(own.len() + most).min(full.len());
            let (k, n) = ends.filter(|n| *n > 0 && head(&own, &full)).map(|n| (far(&own, &full[..n]), n)).filter(|x| x.0 <= most).min_by_key(|x| (x.0, full.len() - x.1))?;
            Some((k, full.len() - n, h.chars().scan((None, 0), |(was, all), c| {
                *all += (was.replace(c) != Some(c)) as usize;
                (*all <= n).then_some(c)
            }).collect::<String>()))
        };
        have.iter().filter_map(near).filter(|_| most > 0).min_by_key(|x| (x.0, x.1)).map(|x| x.2)
    };
    let new = want.iter().map(one).collect::<Option<Vec<_>>>()?;
    (new != want).then(|| new.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mending() {
        for (q, want) in [
            ("10 долар", "10 доллар"), ("10 доларов", "10 долларов"), ("10 далларов в рублях", "10 долларов в рублях"), ("10 долоров", "10 долларов"), ("100 рублей в доларах", "100 рублей в долларах"), ("курс долара", "курс доллара"),
            ("100 тенгэ", "100 тенге"), ("5 франоков", "5 франков"), ("10 dolars", "10 dollars"), ("10 канадских доларов", "10 канадских долларов"),
            ("10 киламетров в милях", "10 километров в милях"), ("5 киллограм", "5 килограмм"), ("10 сантиметор", "10 сантиметр"), ("3 грама в унциях", "3 грамма в унциях"), ("5 милиметров", "5 миллиметров"),
            ("время в маскве", "время в москве"), ("время в токийо", "время в токио"), ("врямя в лондане", "время в лондоне"), ("time in lodnon", "time in london"),
            ("таймре 5", "таймер 5"), ("5 минту", "5 минут"), ("тамер 10 пицца", "таймер 10 пицца"),
            // понятно и так или это не о том
            ("10 долларов", "-"), ("10 км", "-"), ("долар", "-"), ("маскве", "-"), ("тамер", "-"), ("3 карты", "-"), ("10 карта", "-"), ("10 рубинов", "-"), ("5 кругов", "-"), ("windows 11", "-"), ("7 zip", "-"), ("отчет в папке", "-"), ("программа 29", "-"), ("1с бухгалтерия 8", "-"), ("", "-"),
        ] {
            assert_eq!(fix(q).as_deref().unwrap_or("-"), want, "{q}");
        }
    }

    /// Сколько стоит одна буква, которую никто не понял: `cargo test --release slip::tests::cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "замер"]
    fn cost() {
        let apps: Vec<String> = (0..200).map(|n| format!("программа номер{n} для работы с файлами")).collect();
        for q in ["10 долар", "время в маскве", "праграмма", "кукурузник полосатый", "10 непонятных слов подряд"] {
            let one = |what: &str, f: &dyn Fn()| {
                let from = std::time::Instant::now();
                (0..20).for_each(|_| f());
                println!("{q}, {what}: {:.2} мс", from.elapsed().as_secs_f32() * 50.0);
            };
            one("ответ", &|| drop(fix(q)));
            one("программы", &|| drop(mend(q, apps.iter().map(String::as_str))));
            one("страницы", &|| drop(super::super::pages::slips(q, |_| true)));
        }
    }

    #[test]
    fn nearest() {
        let all = ["google chrome", "telegram desktop", "проводник", "visual studio code", "блокнот", "диспетчер задач", "word", "paint", "программа 29"];
        for (q, want) in [
            ("chorme", "chrome"), ("gogle", "google"), ("gogle chorme", "google chrome"), ("telegarm", "telegram"), ("праводник", "проводник"), ("visaul code", "visual code"), ("блокнт", "блокнот"), ("блакно", "блокно"), ("диспечер", "диспетчер"),
            ("teams", "-"), ("ward", "-"), ("йцу", "-"), ("", "-"), ("paint", "-"), ("программа 28", "-"), ("програма 29", "программа 29"), ("steam", "-"), ("яблоко", "-"), ("chorme steam", "-"),
        ] {
            assert_eq!(mend(q, all.into_iter()).as_deref().unwrap_or("-"), want, "{q}");
        }
    }
}
