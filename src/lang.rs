//! Язык интерфейса: русский или английский. Обе строки стоят рядом прямо в коде, поэтому забыть перевод нельзя.
//! Журнал и отчёт для автора всегда по-русски.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use serde_json::Value;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Строка на языке интерфейса: `t!("Готово", "Done")`.
macro_rules! t {
    ($ru:literal, $en:literal) => {
        $crate::lang::L($ru, $en).t()
    };
}

/// То же с подстановкой: `f!("осталось {}", "{} left", n)`.
macro_rules! f {
    ($ru:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::en() { format!($en $(, $a)*) } else { format!($ru $(, $a)*) }
    };
}

/// Строка для таблиц `const`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct L(pub &'static str, pub &'static str);

impl L {
    pub fn t(self) -> &'static str {
        if en() { self.1 } else { self.0 }
    }
}

impl std::ops::Deref for L {
    type Target = str;

    fn deref(&self) -> &str {
        self.t()
    }
}

impl std::fmt::Display for L {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.pad(self.t())
    }
}

/// Сейчас английский?
#[cfg(not(test))]
pub fn en() -> bool {
    ENGLISH.load(Relaxed)
}

/// При запуске: и у островка, и у его окон в других процессах.
pub fn read() {
    set(Some(kept(&crate::prefs::peek())));
}

/// Язык из настроек. До 2.13 островок говорил только по-русски: у кого он уже стоял, у того сам по-английски не заговорит.
pub fn kept(all: &Value) -> &str {
    match all.as_object() {
        Some(m) => m.get("lang").and_then(Value::as_str).unwrap_or("ru"),
        None => first(),
    }
}

/// С чего начать новому человеку. Windows часто стоит английская и у тех, кто пишет по-русски: их выдаёт раскладка.
pub fn first() -> &'static str {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) }.clamp(0, 32) as usize;
    if all[..n].iter().any(|k| k.0 as usize & 0x3FF == 0x19) { "ru" } else { "auto" }
}

/// Настройка `lang`: `ru`, `en`, а остальное значит «как в Windows».
pub fn set(want: Option<&str>) {
    let on = pick(want, unsafe { GetUserDefaultUILanguage() });
    ENGLISH.store(on, Relaxed);
    #[cfg(test)]
    HERE.set(on);
}

/// Где русский привычнее английского, остаётся русский: так было до перевода.
fn pick(want: Option<&str>, windows: u16) -> bool {
    match want {
        Some("ru") => false,
        Some("en") => true,
        // русский, белорусский, казахский, киргизский, татарский, башкирский, якутский
        _ => !matches!(windows & 0x3FF, 0x19 | 0x23 | 0x3F | 0x40 | 0x44 | 0x6D | 0x85),
    }
}

/// Дробь: по-русски через запятую, по-английски через точку.
pub fn point(s: String) -> String {
    if en() { s } else { s.replace('.', ",") }
}

/// «50 %», по-английски «50%».
pub fn cent(n: impl std::fmt::Display) -> String {
    f!("{n} %", "{n}%")
}

/// 0: одна, 1: две, 2: пять. По-английски только 0 и 2: one, many.
pub fn plural(n: u64) -> usize {
    match (n % 10, n % 100) {
        _ if en() => 2 * (n != 1) as usize,
        (_, 11..=14) => 2,
        (1, _) => 0,
        (2..=4, _) => 1,
        _ => 2,
    }
}

pub fn many<'a>(n: usize, one: &'a str, few: &'a str, lot: &'a str) -> &'a str {
    [one, few, lot][plural(n as u64)]
}

#[cfg(test)]
thread_local!(static HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Проверки идут разом, поэтому язык у каждой свой.
#[cfg(test)]
pub fn en() -> bool {
    HERE.get()
}

#[cfg(test)]
pub fn english<T>(f: impl FnOnce() -> T) -> T {
    HERE.set(true);
    let out = f();
    HERE.set(false);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking() {
        assert!(!pick(None, 0x0419) && pick(None, 0x0409) && pick(None, 0x0407), "как в Windows: русский, английский, немецкий");
        assert!(!pick(None, 0x0423) && !pick(None, 0x043F), "белорусская и казахская Windows: остаёмся на русском");
        assert!(!pick(Some("ru"), 0x0409) && pick(Some("en"), 0x0419) && pick(Some("чепуха"), 0x0409));
    }

    /// Островок обновился: язык прежний. Новому человеку подберём сами.
    #[test]
    fn staying() {
        use serde_json::json;
        assert_eq!([json!({}), json!({"mins": 5}), json!({"lang": "en"}), json!({"lang": "auto"})].map(|v| kept(&v).to_string()), ["ru", "ru", "en", "auto"]);
        assert!(["ru", "auto"].contains(&kept(&Value::Null)));
    }

    #[test]
    fn saying() {
        let n = 3;
        assert_eq!((t!("Готово", "Done"), f!("осталось {n}", "{n} left"), L("да", "yes").to_string()), ("Готово", "осталось 3".into(), "да".into()));
        assert_eq!([1, 2, 5, 11, 21, 101].map(|n| many(n, "файл", "файла", "файлов")), ["файл", "файла", "файлов", "файлов", "файл", "файл"]);
        assert_eq!((cent(50), point("1.5".into())), ("50 %".into(), "1,5".into()));
        english(|| {
            assert_eq!((t!("Готово", "Done"), f!("осталось {n}", "{n} left"), L("да", "yes").to_string()), ("Done", "3 left".into(), "yes".into()));
            assert_eq!([0, 1, 2, 5, 11, 21, 101].map(|n| many(n, "file", "?", "files")), ["files", "file", "files", "files", "files", "files", "files"]);
            assert_eq!((cent(50), point("1.5".into())), ("50%".into(), "1.5".into()));
        });
    }

    /// Строки программы без примечаний и проверок: место и то, что стоит перед строкой.
    fn strings(text: &str) -> Vec<(usize, &str, &str)> {
        let text = text.split("\n#[cfg(test)]\nmod tests").next().unwrap();
        let (b, mut out, mut i) = (text.as_bytes(), Vec::new(), 0);
        while i < b.len() {
            if b[i..].starts_with(b"//") {
                i += text[i..].find('\n').unwrap_or(text.len() - i);
            } else if b[i] == b'\'' {
                // символ, а не время жизни
                let c = text[i + 1..].chars().next().map_or(1, char::len_utf8);
                i += if b.get(i + 1) == Some(&b'\\') { 3 + text[i + 3..].find('\'').unwrap_or(0) } else if b.get(i + 1 + c) == Some(&b'\'') { c + 2 } else { 1 };
            } else if b[i] == b'"' {
                let from = i;
                i += 1;
                while b[i] != b'"' {
                    i += 1 + (b[i] == b'\\') as usize;
                }
                i += 1;
                out.push((text[..from].matches('\n').count() + 1, text[..from].trim_end(), &text[from..i]));
            } else {
                i += 1;
            }
        }
        out
    }

    /// Русская строка без английской рядом. Здесь только то, чего человек на экране не видит.
    const OWN: [(&str, &[&str]); 39] = [
        // слова, которые разбираем
        ("isle/launch/when.rs", &[]), ("isle/launch/again.rs", &[]), ("isle/launch/english.rs", &[]), ("isle/launch/wait.rs", &[]), ("isle/launch/count.rs", &[]), ("isle/launch/units.rs", &[]), ("isle/launch/pages.rs", &[]),
        ("isle/focus.rs", &["фокус", "помодоро", "сосредоточиться", "на", "и", "по", "отдых", "час", "полчаса", "м", "мин", "минут", "минуты", "минуту"]),
        ("isle/jot.rs", &["напомни", "напомнить", "заметка", "заметку", "запиши", "мне ", "мне"]),
        ("isle/clip.rs", &["буфер", "обмена", "е"]),
        ("isle/launch.rs", &["проводник", "яндекс браузер", "яндекс.браузер", "яндекс-браузер", "яндексбраузер", "е", "яндекс музыка", "блокнот", "калькулятор", "параметры", "терминал", "йцукенгшщзхъфывапролджэячсмитьбюё"]),
        ("isle/launch/seek.rs", &["е"]), ("isle/launch/slip.rs", &["е"]), ("isle/launch/towns.rs", &["е"]), ("isle/launch/money.rs", &["е"]), ("find.rs", &["е", "[её]"]), ("view/mod.rs", &["ёйцукенгшщзхъфывапролджэячсмитьбю"]),
        // так устройства, программы и раскладку называет сама Windows
        ("audio.rs", &["Наушники", "Динамики", "Головной телефон", "Гарнитура", "Цифровое аудио"]), ("start.rs", &["удал", "деинстал", "справка", "Диспетчер"]), ("dock.rs", &["РУ"]), ("shots.rs", &["абвекмнорстухАВЕКМНОРСТУХ"]),
        // журнал и отчёт автору всегда по-русски
        ("cells/mod.rs", &[]), ("pour/mod.rs", &[]), ("wall/mod.rs", &["ждём", "ставим окно", "будим видеокарту", "ждём экран", "рисуем", "показываем кадр", "убираем прежнее", "рабочего стола нет", "Проводник убрал окно", "экраны поменялись"]), ("isle/window.rs", &["проверка"]),
        ("wall/own.rs", &["свои обои: картинка, готовых {}", "свои обои: ролик {}x{}, {:.0} кадров в секунду, разбирает {}", "видеокарта", "процессор"]),
        ("bright.rs", &["встроенный экран {}, мониторов отвечает {}, затемняем сами {}", "есть", "нет"]), ("paint.rs", &["не поместилось:\\n{}"]), ("sensors.rs", &["Windows не знает видеокарты"]),
        ("card.rs", &["узлов {}, своей памяти {} МБ, занято {} МБ, температура {}/{}, обороты {}/{}"]),
        ("rates.rs", &["курсы"]), ("words.rs", &["тексты", " - Тема"]), ("sky.rs", &["погода", "вопрос о месте", "погода: Windows не разрешает узнать место", "погода: Windows не знает места", "погода: спрошу позже"]),
        ("update.rs", &["сама не ставится, так выбрано", "сегодня уже не встала", "мешает окно на весь экран, проводник или диспетчер", "за компьютером работают"]),
        ("isle/strain.rs", &["рывки: без размытия и теней на {} мин", "рывки возвращаются: без размытия и теней на неделю", "размытие и тени снова включены"]),
        // язык называют на нём самом
        ("isle/knobs.rs", &["Русский"]),
        // свои метки: по ним окно ищет установщик, а вид узнаёт другой островок
        ("startup.rs", &["Островок"]), ("main.rs", &["Островок"]), ("isle/style.rs", &["вид островка", "это"]),
    ];

    /// Журнал и отчёт автору всегда по-русски.
    fn logged(before: &str) -> bool {
        let line = before.rsplit('\n').next().unwrap_or("");
        ["log::", "note(", "say_log(", "w!(", "println!("].iter().any(|t| line.contains(t))
    }

    #[test]
    fn both() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut dirs = vec![root.clone()];
        let mut bad = Vec::new();
        let ru = |t: &str| t.contains(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'));
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    dirs.push(f);
                    continue;
                }
                let name = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                if !name.ends_with(".rs") || name.starts_with("log") || name == "lang.rs" || name.ends_with("film.rs") {
                    continue;
                }
                let own = OWN.iter().find(|o| o.0 == name).map(|o| o.1);
                let text = std::fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
                let all = strings(&text);
                for (n, (line, before, t)) in all.iter().enumerate() {
                    let pair = ["t!(", "f!(", "L("].iter().any(|k| before.strip_suffix(k).is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric())));
                    let known = own.is_some_and(|o| o.is_empty() || o.contains(&t.trim_matches('"')));
                    if pair && !known {
                        // английская стоит сразу за русской, сама без русских букв и с теми же вставками
                        let en = all.get(n + 1).map_or("", |s| s.2);
                        let holes = |t: &str| t.matches('{').count();
                        if ru(en) || (en.len() < 3 && t.len() > 2) || holes(en) != holes(t) {
                            bad.push(format!("{name}:{line}: {t} и {en}"));
                        }
                    // через черту пишут слова для поиска, их не видно
                    } else if ru(t) && !t.contains('|') && !logged(before) && !known {
                        bad.push(format!("{name}:{line}: {t}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "нет второго языка:\n{}", bad.join("\n"));
    }
}
