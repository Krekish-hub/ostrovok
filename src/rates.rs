//! Курсы валют Банка России для строки поиска. Работает, только если их включили, и спрашивает, только когда человек
//! набрал сумму. Наружу уходит один и тот же адрес: ни суммы, ни валюты в нём нет.
use crate::{isle, log, update};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

const URL: &str = "https://www.cbr.ru/scripts/XML_daily.asp";
/// Список весит около 10 КБ. Прислали намного больше: это не он.
const MOST: u32 = 1 << 20;

/// Островок просит свежие курсы. Пока ждём ответа, второй раз не спрашиваем.
pub fn asked() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, SeqCst) {
        return;
    }
    let work = || {
        isle::tell(fetch().unwrap_or(json!({"t": "rates", "state": "net"})));
        BUSY.store(false, SeqCst);
    };
    if std::thread::Builder::new().name("курсы".into()).spawn(work).is_err() {
        BUSY.store(false, SeqCst);
    }
}

fn fetch() -> Option<Value> {
    let get = || {
        let b = update::get(URL, true)?;
        if b.Length()? > MOST { Ok(Vec::new()) } else { update::bytes(&b) }
    };
    let text: windows::core::Result<Vec<u8>> = get();
    match text {
        // названия валют там в старой кодировке, но нужны только коды и числа
        Ok(b) => read(&String::from_utf8_lossy(&b)).or_else(|| {
            log::note("курсы: ответ не разобрать");
            None
        }),
        Err(e) => {
            log::note(format!("курсы: нет ответа, код {:08X}", e.code().0));
            None
        }
    }
}

/// День и сколько рублей стоит одна единица каждой валюты.
fn read(text: &str) -> Option<Value> {
    let between = |t: &str, a: &str, b: &str| -> Option<String> {
        let rest = &t[t.find(a)? + a.len()..];
        Some(rest[..rest.find(b)?].trim().to_string())
    };
    let head = &text[text.find("<ValCurs")?..];
    let day = between(head, "Date=\"", "\"")?;
    let one = |part: &str| {
        let tag = |name: &str| between(part, &format!("<{name}>"), &format!("</{name}>"));
        let code = tag("CharCode").filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()))?;
        let many: f64 = tag("Nominal")?.parse().ok()?;
        let v = tag("Value")?.replace(',', ".").parse::<f64>().ok()? / many;
        (v.is_finite() && v > 0.0).then_some((code, json!(v)))
    };
    let list: serde_json::Map<String, Value> = head.split("<Valute").skip(1).filter_map(one).collect();
    (!list.is_empty()).then(|| json!({"t": "rates", "state": "ok", "day": day, "list": list}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><ValCurs Date=\"25.12.2026\" name=\"Foreign Currency Market\"><Valute ID=\"R01235\"><NumCode>840</NumCode><CharCode>USD</CharCode><Nominal>1</Nominal><Name>\u{fffd}</Name><Value>80,5000</Value><VunitRate>80,5</VunitRate></Valute>\
        <Valute ID=\"R01335\"><NumCode>398</NumCode><CharCode>KZT</CharCode><Nominal>100</Nominal><Name></Name><Value>16,1000</Value><VunitRate>0,161</VunitRate></Valute></ValCurs>";

    #[test]
    fn reading() {
        let v = read(LIST).unwrap();
        assert_eq!((v["day"].as_str(), v["list"]["USD"].as_f64()), (Some("25.12.2026"), Some(80.5)));
        assert!((v["list"]["KZT"].as_f64().unwrap() - 0.161).abs() < 1e-9);
        // чужое, обрезанное и испорченное не принимаем
        assert!(["", "<html>", "<ValCurs Date=\"25.12.2026\"></ValCurs>", &LIST[..200]].iter().all(|t| read(t).is_none()));
        let bad = LIST.replace("80,5000", "NaN").replace("<Nominal>100<", "<Nominal>0<");
        assert!(read(&bad).is_none());
    }

    /// Настоящий ответ банка: `cargo test rates::tests::real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real() {
        let v = fetch().unwrap();
        println!("{v}");
        assert!(v["list"].as_object().unwrap().len() > 30 && v["list"]["USD"].as_f64().is_some_and(|v| v > 1.0));
    }
}
