//! Погода. Работает, только если её включили. Место говорит сама Windows (с разрешения человека) или его вписали
//! руками; наружу уходят координаты с точностью до километра и больше ничего. В журнал и в отчёт место не пишем.
//! Прогноз и поиск по названию: Open-Meteo (без ключа, некоммерческое использование, нужна ссылка рядом с данными).
//! Название по координатам: BigDataCloud, их правила разрешают спрашивать только о месте самого компьютера.
//! OpenStreetMap (Nominatim) сюда не брать: их правила запрещают встраивать общий сервер в такие программы.
use crate::bar::when::Moment;
use crate::{isle, log, sys, update, HIDDEN};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::HSTRING;
use windows::Devices::Geolocation::Geolocator;
use windows::Foundation::{TimeSpan, Uri};

/// Прогноз меняется раз в 15 минут, чаще получаса спрашивать незачем.
const FRESH: Duration = Duration::from_secs(30 * 60);
/// Компьютер переезжает редко, а Windows на каждый вопрос показывает у часов значок места.
const MOVED: Duration = Duration::from_secs(6 * 3600);
/// Нет сети: через сколько пробовать снова.
const AGAIN: [u64; 4] = [20, 60, 300, 900];

/// Прогноз с прошлого раза старше этого уже не показываем. Столько же ему верит островок.
const STALE: u64 = isle::SKY_STALE as u64;

/// Последний прогноз лежит в папке программы: после запуска он на месте сразу, а свежий придёт следом. Только у этого
/// человека на компьютере; выключили погоду, стёрли и его. `set`: для какой настройки и на каком языке он получен.
mod last {
    use super::*;

    fn file() -> std::path::PathBuf {
        sys::data_dir().join("sky")
    }

    pub fn mark(set: &Value) -> Value {
        json!([set["auto"], set["lat"], set["lon"], set["name"], t!("ru", "en")])
    }

    pub fn keep(set: &Value, v: &Value) {
        let _ = std::fs::write(file(), json!({"for": mark(set), "v": v}).to_string());
    }

    pub fn drop() {
        let _ = std::fs::remove_file(file());
    }

    /// Прогноз и сколько ему.
    pub fn read(set: &Value) -> Option<(Value, Duration)> {
        fit(serde_json::from_slice(&std::fs::read(file()).ok()?).ok()?, set, unix())
    }

    pub fn fit(mut all: Value, set: &Value, now: u64) -> Option<(Value, Duration)> {
        let age = now.checked_sub(all["v"]["at"].as_u64()?).filter(|a| *a < STALE)?;
        if all["for"] != mark(set) || all["v"]["t"] != "sky" || all["v"]["state"] != "ok" {
            return None;
        }
        let mut v = all["v"].take();
        // часы, которые уже прошли
        if let Some(h) = v["hours"].as_array_mut() {
            h.drain(..h.len().min((age / 3_600_000) as usize));
        }
        Some((v, Duration::from_millis(age)))
    }
}

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) * 1000
}

enum Cmd {
    /// Настройка погоды. true: Windows сейчас спрашивает человека о месте, ответ придёт как `Told`.
    Set(Value, bool),
    /// Человек ответил Windows. Что именно, узнаем, спросив место.
    Told,
    Find(String),
    /// Страницу открыли: освежить, если пора.
    Look,
}

/// Где мы. Координаты уже огрублены.
#[derive(Clone, PartialEq, Debug)]
struct Spot {
    lat: f64,
    lon: f64,
    name: String,
    /// Windows знает место только примерно, название может быть не то.
    rough: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fail {
    /// Windows не разрешает узнать место.
    Denied,
    /// Разрешает, но не знает его.
    Lost,
    Net,
}

/// До сотых градуса: это около километра. Точнее ни прогнозу, ни названию посёлка не нужно.
fn blur(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn tell(v: Value) {
    // карточка погоды на рабочем столе ждёт того же
    isle::wid::feel(&v);
    isle::tell(v);
}

/// Просьбы от островка. Зовётся в главном потоке: только там Windows согласна спросить человека о месте.
pub fn asked(v: &Value) {
    static LINE: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();
    match v["do"].as_str().unwrap_or("") {
        // адреса постоянные, от островка их не берём
        "allow" => return sys::open("ms-settings:privacy-location"),
        "source" => return sys::open("https://open-meteo.com/"),
        _ => {}
    }
    let mut asks = None;
    let cmd = match v["do"].as_str().unwrap_or("") {
        "set" => {
            if v["ask"] == true && v["on"] == true && v["auto"] == true && fake("geo").is_none() {
                asks = Geolocator::RequestAccessAsync().ok();
            }
            Cmd::Set(v.clone(), asks.is_some())
        }
        "find" => Cmd::Find(v["text"].as_str().unwrap_or("").trim().chars().take(60).collect()),
        "look" => Cmd::Look,
        _ => return,
    };
    if LINE.get().is_none() && !matches!(&cmd, Cmd::Set(v, _) if v["on"] != true) {
        let (tx, rx) = channel();
        if LINE.set(Mutex::new(tx)).is_ok() {
            let _ = std::thread::Builder::new().name("погода".into()).spawn(move || serve(rx));
        }
    }
    let Some(line) = LINE.get().map(|l| l.lock().unwrap().clone()) else { return };
    let _ = line.send(cmd);
    if let Some(op) = asks {
        // думает человек сколько хочет, а вписать место руками можно и в это время
        let _ = std::thread::Builder::new().name("вопрос о месте".into()).spawn(move || {
            let _ = op.join();
            let _ = line.send(Cmd::Told);
        });
    }
}

fn serve(rx: Receiver<Cmd>) {
    let mut set = Value::Null;
    let mut spot: Option<(Spot, Instant)> = None;
    let (mut got, mut fails, mut said) = (None::<Instant>, 0usize, None::<Fail>);
    let mut due: Option<Instant> = None;
    loop {
        let wait = due.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
        let mut finds = None;
        match rx.recv_timeout(wait) {
            Ok(Cmd::Set(v, ask)) => {
                set = v;
                (spot, got, fails, due, said) = (None, None, 0, None, None);
                if set["on"] != true {
                    last::drop();
                    continue;
                }
                match last::read(&set).filter(|_| !ask) {
                    Some((v, age)) => {
                        tell(v);
                        got = Instant::now().checked_sub(age);
                        due = Some(Instant::now() + FRESH.saturating_sub(age));
                    }
                    None => {
                        tell(json!({"t": "sky", "state": "wait"}));
                        due = (!ask).then(Instant::now);
                    }
                }
            }
            Ok(Cmd::Told) => {
                if set["auto"] == true && got.is_none() {
                    due = Some(Instant::now());
                }
            }
            Ok(Cmd::Find(t)) => finds = Some(t),
            Ok(Cmd::Look) => {
                if set["on"] == true && got.is_none_or(|t| t.elapsed() > FRESH) {
                    due = Some(Instant::now());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // набранное устарело или нет, решает островок: ответ приходит вместе с буквами
        if let Some(t) = finds {
            tell(find(&t));
        }
        if due.is_none_or(|t| t > Instant::now()) || set["on"] != true {
            continue;
        }
        // в игре на весь экран погоду никто не видит
        if HIDDEN.load(Ordering::Relaxed) {
            due = Some(Instant::now() + Duration::from_secs(60));
            continue;
        }
        let old = spot.as_ref().is_none_or(|s| s.1.elapsed() > MOVED);
        let place = if old { place(&set, spot.as_ref().map(|s| &s.0)) } else { Ok(spot.clone().unwrap().0) };
        let done = place.and_then(|s| {
            let v = forecast(&s)?;
            if old {
                spot = Some((s, Instant::now()));
            }
            Ok(v)
        });
        match done {
            Ok(v) => {
                last::keep(&set, &v);
                tell(v);
                (got, fails, said) = (Some(Instant::now()), 0, None);
                due = Some(Instant::now() + FRESH);
            }
            Err(e) => {
                if fails == 0 || said != Some(e) {
                    log::note(match e {
                        Fail::Denied => "погода: Windows не разрешает узнать место",
                        Fail::Lost => "погода: Windows не знает места",
                        Fail::Net => "погода: спрошу позже",
                    });
                }
                // прежний прогноз ещё годится: молчим, пока он не устарел совсем
                if said != Some(e) && (got.is_none_or(|t| t.elapsed() > FRESH * 6) || e == Fail::Denied) {
                    said = Some(e);
                    tell(json!({"t": "sky", "state": match e { Fail::Denied => "denied", Fail::Lost => "lost", Fail::Net => "net" }}));
                }
                let after = match e {
                    Fail::Net => AGAIN[fails.min(AGAIN.len() - 1)],
                    // человек мог только что разрешить в настройках Windows, а отказ она говорит сразу
                    Fail::Denied => 30,
                    Fail::Lost => 1800,
                };
                fails += 1;
                due = Some(Instant::now() + Duration::from_secs(after));
            }
        }
    }
}

/// Проверка без сети и без настоящего места: ответы из файлов папки `OSTROVOK_SKY`.
fn fake(name: &str) -> Option<String> {
    let dir = if cfg!(debug_assertions) { std::env::var_os("OSTROVOK_SKY")? } else { return None };
    Some(std::fs::read_to_string(std::path::Path::new(&dir).join(name)).unwrap_or_default())
}

fn fetch(name: &str, url: &str) -> Result<Value, Fail> {
    let text = match fake(name) {
        Some(t) => t.into_bytes(),
        None => update::get(url, false).and_then(|b| update::bytes(&b)).map_err(|e| {
            // адрес не пишем: в нём координаты
            log::note(format!("погода: нет ответа ({name}), код {:08X}", e.code().0));
            Fail::Net
        })?,
    };
    serde_json::from_slice(&text).map_err(|_| Fail::Net)
}

/// Текст внутрь адреса.
fn plain(t: &str) -> String {
    Uri::EscapeComponent(&HSTRING::from(t)).map(|s| s.to_string()).unwrap_or_default()
}

fn place(set: &Value, was: Option<&Spot>) -> Result<Spot, Fail> {
    if set["auto"] != true {
        let n = |k: &str, max: f64| set[k].as_f64().filter(|v| v.abs() <= max).ok_or(Fail::Lost);
        return Ok(Spot { lat: blur(n("lat", 90.0)?), lon: blur(n("lon", 180.0)?), name: set["name"].as_str().unwrap_or("").into(), rough: false });
    }
    let (lat, lon, far) = located()?;
    let (lat, lon) = (blur(lat), blur(lon));
    // не переехали: название уже знаем
    if let Some(s) = was.filter(|s| (s.lat, s.lon) == (lat, lon)) {
        return Ok(s.clone());
    }
    let url = format!("https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={lat}&longitude={lon}&localityLanguage={}", t!("ru", "en"));
    // без названия погода всё равно верная
    let name = fetch("place", &url).map(|v| called(&v)).unwrap_or_default();
    Ok(Spot { lat, lon, name, rough: far > 5000.0 })
}

/// Посёлок, если служба его знает, иначе город или область.
fn called(v: &Value) -> String {
    ["locality", "city", "principalSubdivision"].iter().filter_map(|k| v[*k].as_str()).map(str::trim).find(|t| !t.is_empty()).unwrap_or("").chars().take(60).collect()
}

/// Широта, долгота и на сколько метров Windows может ошибаться.
fn located() -> Result<(f64, f64, f64), Fail> {
    if let Some(t) = fake("geo") {
        let n: Vec<f64> = t.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        return if t.trim() == "denied" { Err(Fail::Denied) } else if let [a, b, c] = n[..] { Ok((a, b, c)) } else { Err(Fail::Lost) };
    }
    const DENIED: i32 = 0x8007_0005_u32 as i32;
    let span = |s: u64| TimeSpan { Duration: s as i64 * 10_000_000 };
    let ask = || -> windows::core::Result<(f64, f64, f64)> {
        let c = Geolocator::new()?.GetGeopositionAsyncWithAgeAndTimeout(span(3600), span(25))?.join()?.Coordinate()?;
        let p = c.Point()?.Position()?;
        Ok((p.Latitude, p.Longitude, c.Accuracy()?))
    };
    ask().map_err(|e| if e.code().0 == DENIED { Fail::Denied } else { Fail::Lost })
}

fn forecast(s: &Spot) -> Result<Value, Fail> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code,is_day,wind_speed_10m\
         &hourly=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=6&forecast_hours=18&wind_speed_unit=ms\
         &minutely_15=precipitation,weather_code&forecast_minutely_15=14",
        s.lat, s.lon
    );
    let mut v = read(&fetch("forecast", &url)?).ok_or(Fail::Net)?;
    (v["place"], v["rough"], v["at"]) = (json!(s.name), json!(s.rough), json!(unix()));
    Ok(v)
}

/// Ответ Open-Meteo в сообщение для островка. None: в ответе чего-то нет.
fn read(v: &Value) -> Option<Value> {
    // градусы целые, и «минус ноль» это просто ноль
    let round = |v: &Value| v.as_f64().map(|t| t.round() as i64);
    let now = &v["current"];
    let code = |v: &Value| v.as_u64().filter(|c| *c < 100);
    let list = |part: &'static str, k: &str| v[part][k].as_array().cloned();
    let (time, warm, codes, day) = (list("hourly", "time")?, list("hourly", "temperature_2m")?, list("hourly", "weather_code")?, list("hourly", "is_day")?);
    let hours: Vec<Value> = (0..time.len().min(warm.len()).min(codes.len()).min(day.len()))
        .filter_map(|n| Some(json!({"h": time[n].as_str()?.get(11..13)?.parse::<u32>().ok()?, "v": round(&warm[n])?, "code": code(&codes[n])?, "day": day[n] == 1})))
        .collect();
    let (time, codes, max, min) = (list("daily", "time")?, list("daily", "weather_code")?, list("daily", "temperature_2m_max")?, list("daily", "temperature_2m_min")?);
    let days: Vec<Value> = (0..time.len().min(codes.len()).min(max.len()).min(min.len()))
        .filter_map(|n| {
            let date = date_number(time[n].as_str()?)?;
            Some(json!({"d": crate::bar::when::week(date), "date": date, "max": round(&max[n])?, "min": round(&min[n])?, "code": code(&codes[n])?}))
        }).collect();
    (!hours.is_empty() && !days.is_empty()).then_some(())?;
    let mut out = json!({"t": "sky", "state": "ok", "v": round(&now["temperature_2m"])?, "feel": round(&now["apparent_temperature"])?, "code": code(&now["weather_code"])?,
        "day": now["is_day"] == 1, "wind": round(&now["wind_speed_10m"]).unwrap_or(0), "hours": hours, "days": days, "wet": wet(v)});
    // The existing response already gives the city's civil date and UTC offset. Older caches do not.
    let today = now["time"].as_str().and_then(|t| { stamp(t)?; date_number(t.split_once('T')?.0) });
    if let Some((today, east)) = today.zip(v["utc_offset_seconds"].as_i64().filter(|s| (-43200..=50400).contains(s))) {
        out["local_day"] = json!(today);
        out["utc_offset"] = json!(east);
    }
    Some(out)
}

/// Осадки по четвертям часа: начало (мс от 1.1.1970), миллиметры и код. Пусто: служба их не дала, погода верна и без них.
fn wet(v: &Value) -> Vec<Value> {
    let (part, east) = (&v["minutely_15"], v["utc_offset_seconds"].as_i64().unwrap_or(i64::MAX));
    let list = |k: &str| part[k].as_array().map(|l| l.as_slice()).unwrap_or_default();
    // служба подписывает четверть её концом
    let from = |t: &Value| Some((stamp(t.as_str()?)?.checked_sub(east)? - 900) * 1000);
    list("time").iter().zip(list("precipitation")).zip(list("weather_code")).filter_map(|((t, mm), code)| Some(json!([from(t)?, mm.as_f64()?, code.as_u64().unwrap_or(0)]))).collect()
}

/// Секунды от 1.1.1970 по часам на стене: «2026-12-25T18:15».
fn stamp(t: &str) -> Option<i64> {
    let (date, clock) = t.split_once('T')?;
    let part = |t: &str, by: char| t.split(by).map(|p| p.parse::<i32>().ok()).collect::<Option<Vec<_>>>();
    let ([year, month @ 1..=12, day @ 1..=31], [hour @ 0..=23, min @ 0..=59]) = (&part(date, '-')?[..], &part(clock, ':')?[..]) else { return None };
    let (year, month, day) = (*year, *month, *day);
    (1970..3000).contains(&year).then(|| Moment { year, month, day, ..Default::default() }.number() as i64 * 86400 + (hour * 3600 + min * 60) as i64)
}

/// Civil date from the response, not the computer's local date.
fn date_number(date: &str) -> Option<i32> {
    if date.len() != 10 || !date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }) {
        return None;
    }
    let parts = date.split('-').map(str::parse::<i32>).collect::<Result<Vec<_>, _>>().ok()?;
    let [y, m, d] = parts.as_slice() else { return None };
    valid_day(*y, *m, *d)
}

fn valid_day(year: i32, month: i32, day: i32) -> Option<i32> {
    if !(1970..3000).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let n = Moment { year, month, day, ..Default::default() }.number();
    let date = Moment::from(n);
    ((date.year, date.month, date.day) == (year, month, day)).then_some(n)
}

/// Города и посёлки по названию.
fn find(t: &str) -> Value {
    let mut out = json!({"t": "sky", "state": "found", "text": t, "list": []});
    if t.chars().count() < 2 {
        return out;
    }
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=10&language={}", plain(t), t!("ru", "en"));
    match fetch("find", &url) {
        Ok(v) => out["list"] = json!(spots(&v)),
        Err(_) => out["net"] = json!(true),
    }
    out
}

/// До четырёх мест: название, область и страна, чтобы отличить одинаковые.
fn spots(v: &Value) -> Vec<Value> {
    let mut all: Vec<Value> = Vec::new();
    for p in v["results"].as_array().into_iter().flatten() {
        let (Some(name), Some(lat), Some(lon)) = (p["name"].as_str(), p["latitude"].as_f64(), p["longitude"].as_f64()) else { continue };
        let mut sub: Vec<&str> = Vec::new();
        for k in ["admin2", "admin1", "country"] {
            if let Some(t) = p[k].as_str().filter(|t| !t.is_empty() && *t != name && !sub.contains(t)) {
                sub.push(t);
            }
        }
        let new = json!({"name": name, "sub": sub.join(", "), "lat": blur(lat), "lon": blur(lon)});
        if !all.contains(&new) {
            all.push(new);
        }
    }
    all.truncate(4);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прогноз с прошлого запуска годится, пока не устарел и пока место и язык те же.
    #[test]
    fn keeps_last() {
        let (own, hour) = (json!({"on": true, "auto": false, "lat": 55.65, "lon": 38.02, "name": "Малаховка", "t": "sky"}), 3_600_000u64);
        let all = |at: u64| json!({"for": last::mark(&own), "v": {"t": "sky", "state": "ok", "at": at, "hours": [1, 2, 3, 4]}});
        let now = 100 * hour;
        let (v, age) = last::fit(all(now - hour * 3 / 2), &own, now).unwrap();
        assert_eq!((v["hours"].clone(), age), (json!([2, 3, 4]), Duration::from_secs(5400)), "прошедший час убран");
        assert!(last::fit(all(now - 3 * hour), &own, now).is_none() && last::fit(all(now + hour), &own, now).is_none(), "устарел или из будущего");
        assert!(last::fit(all(now), &json!({"on": true, "auto": true}), now).is_none(), "другое место");
        assert!(last::fit(json!({"for": last::mark(&own), "v": {"at": now}}), &own, now).is_none() && last::fit(json!(3), &own, now).is_none(), "испорчен");
    }

    fn answer() -> Value {
        json!({
            "current": {"time": "2026-12-24T18:00", "temperature_2m": -0.4, "apparent_temperature": -3.2, "weather_code": 53, "is_day": 0, "wind_speed_10m": 2.06},
            "hourly": {"time": ["2026-12-24T18:00", "2026-12-24T19:00"], "temperature_2m": [0.1, -1.6], "weather_code": [53, 3], "is_day": [0, 1]},
            "daily": {"time": ["2026-12-24", "2026-12-25"], "weather_code": [56, 77], "temperature_2m_max": [0.8, -0.1], "temperature_2m_min": [-0.1, -3.4]},
        })
    }

    #[test]
    fn reads() {
        let v = read(&answer()).unwrap();
        assert_eq!((&v["v"], &v["feel"], &v["code"], &v["day"], &v["wind"]), (&json!(0), &json!(-3), &json!(53), &json!(false), &json!(2)));
        assert_eq!(v["hours"][1], json!({"h": 19, "v": -2, "code": 3, "day": true}));
        let d = Moment { year: 2026, month: 12, day: 24, ..Default::default() }.number();
        assert_eq!(v["days"], json!([{"d": 3, "date": d, "max": 1, "min": 0, "code": 56}, {"d": 4, "date": d + 1, "max": 0, "min": -3, "code": 77}]));
        assert!(v.get("local_day").is_none());
        let mut dated = answer();
        dated["utc_offset_seconds"] = json!(32400);
        let v = read(&dated).unwrap();
        assert_eq!((v["local_day"].clone(), v["utc_offset"].clone()), (json!(d), json!(32400)));
        assert!(date_number("2026-02-29").is_none() && date_number("2028-02-29").is_some());
        // испорченный ответ не роняет и не показывается
        for bad in [json!({}), json!({"error": true}), json!([1]), json!({"current": {}, "hourly": {"time": []}, "daily": 5})] {
            assert!(read(&bad).is_none());
        }
        let mut v = answer();
        v["hourly"]["time"][0] = json!("я");
        v["hourly"]["weather_code"][1] = json!(-5);
        assert!(read(&v).is_none());
    }

    /// Четверти часа: местное время службы переводим в общее, испорченные пропускаем.
    #[test]
    fn quarters() {
        assert_eq!(["1970-01-01T00:00", "2026-12-25T18:15", "2028-02-29T23:59"].map(stamp), [Some(0), Some(1_798_222_500), Some(1_835_481_540)]);
        assert_eq!(["", "2026-12-25", "2026-13-01T00:00", "2026-12-25T24:00", "2026-12-25T18", "99999999-1-1T0:0", "я-1-1T1:1"].map(stamp), [None; 7]);
        let mut v = answer();
        assert_eq!(read(&v).unwrap()["wet"], json!([]));
        v["utc_offset_seconds"] = json!(10800);
        v["minutely_15"] = json!({"time": ["2026-12-25T18:15", "x", "2026-12-25T18:45"], "precipitation": [0.0, 1.0, 0.4], "weather_code": [3, 61, null]});
        let at = (1_798_222_500 - 10800 - 900) * 1000i64;
        assert_eq!(read(&v).unwrap()["wet"], json!([[at, 0.0, 3], [at + 1_800_000, 0.4, 0]]));
        v["minutely_15"]["precipitation"] = json!(null);
        v["utc_offset_seconds"] = json!(null);
        assert_eq!(read(&v).unwrap()["wet"], json!([]));
    }

    #[test]
    fn dates() {
        let all = ["2026-12-24", "2026-12-28", "2027-01-01", "2028-02-29", "2027-03-07", "2026-13-01", "x", ""].map(|d| date_number(d).map(crate::bar::when::week));
        assert_eq!(all, [Some(3), Some(0), Some(4), Some(1), Some(6), None, None, None]);
    }

    #[test]
    fn places() {
        let v = json!({"results": [
            {"name": "Малаховка", "latitude": 55.64776, "longitude": 38.02486, "admin1": "Московская область", "country": "Россия"},
            {"name": "Малаховка", "latitude": 55.648, "longitude": 38.02, "admin1": "Московская область", "country": "Россия"},
            {"name": "Москва", "latitude": 55.75, "longitude": 37.62, "admin1": "Москва", "country": "Россия"}, {"name": 5}]});
        assert_eq!(spots(&v), [json!({"name": "Малаховка", "sub": "Московская область, Россия", "lat": 55.65, "lon": 38.02}), json!({"name": "Москва", "sub": "Россия", "lat": 55.75, "lon": 37.62})]);
        assert!(spots(&json!({})).is_empty());
        assert_eq!([json!({"locality": "", "city": "Люберцы"}), json!({"locality": " Малаховка "}), json!(1)].map(|v| called(&v)), ["Люберцы", "Малаховка", ""]);
        assert_eq!((blur(55.64776), blur(-0.004)), (55.65, 0.0));
        let own = place(&json!({"on": true, "auto": false, "lat": 55.64776, "lon": 38.02486, "name": "Малаховка"}), None);
        assert_eq!(own, Ok(Spot { lat: 55.65, lon: 38.02, name: "Малаховка".into(), rough: false }));
        assert_eq!(place(&json!({"on": true, "lat": 500}), None), Err(Fail::Lost));
        assert_eq!(plain("Малая Вишера&x"), "%D0%9C%D0%B0%D0%BB%D0%B0%D1%8F%20%D0%92%D0%B8%D1%88%D0%B5%D1%80%D0%B0%26x");
    }

    /// Настоящий ответ службы про известный город: `cargo test -- --ignored forecast_live`.
    #[test]
    #[ignore]
    fn forecast_live() {
        let v = forecast(&Spot { lat: 55.75, lon: 37.62, name: "Москва".into(), rough: false }).unwrap();
        println!("{v}");
        assert!(v["hours"].as_array().unwrap().len() >= 16 && v["days"].as_array().unwrap().len() == 6);
        // четверти часа для «Скоро дождь»: идут подряд, и нынешняя среди них. Самая первая бывает и прошедшей
        let wet: Vec<f64> = v["wet"].as_array().unwrap().iter().map(|w| w[0].as_f64().unwrap()).collect();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1e3;
        assert!(wet.len() >= 8 && wet.windows(2).all(|w| w[1] - w[0] == 900e3) && wet.iter().any(|w| (0.0..900e3).contains(&(now - w))), "{now} {wet:?}");
        assert!(!find("Малаховка")["list"].as_array().unwrap().is_empty());
    }
}
