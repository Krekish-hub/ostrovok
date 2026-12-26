//! Заряд беспроводных мышей, клавиатур и наушников. Каждое семейство в своём файле, а здесь сторож, который их опрашивает.
//!
//! Правила для всех семейств:
//! - отправляем только вопрос о заряде и только тем номерам, про которые знаем, что они его понимают;
//! - ничего не меняем: ни подсветку, ни чувствительность, ни время сна;
//! - под игрой на весь экран не спрашиваем никого.
use crate::{parts, Msg};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;

mod ajazz;
mod arctis;
pub mod blue;
mod brands;
mod centurion;
mod compx;
mod hid;
mod keys;
mod kraken;
mod logi;
mod mice;
mod phones;
mod razer;

use hid::Face;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Mouse,
    Keys,
    Phones,
}

const KINDS: [Kind; 3] = [Kind::Mouse, Kind::Keys, Kind::Phones];

impl Kind {
    /// Имя сообщения островку и кружка.
    fn id(self) -> &'static str {
        match self {
            Kind::Mouse => "mouse",
            Kind::Keys => "keys",
            Kind::Phones => "phones",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    /// Процент и «заряжается ли».
    Level(u8, bool),
    /// Приёмник на месте, а сама вещь спит или ещё не проснулась: верим прошлому ответу.
    Asleep,
    /// Приёмник говорит, что вещь выключена: показывать нечего.
    Off,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub kind: Kind,
    pub name: String,
    pub state: State,
}

/// Семейство: смотрит на подключённые каналы и спрашивает только свои.
type Family = fn(&[Face]) -> Vec<Cell>;
const FAMILIES: [(&str, Family); 12] = [
    ("AJAZZ", ajazz::read), ("CompX", compx::read), ("Logitech", logi::read), ("Centurion", centurion::read), ("Razer", razer::read), ("Kraken", kraken::read),
    ("Arctis", arctis::read), ("мыши", mice::read), ("марки", brands::read), (KEYS, keys::read), ("наушники", phones::read), ("Bluetooth", blue::read),
];
const KEYS: &str = "клавиатуры";

/// По имени от завода: за одинаковыми приёмниками бывают и мыши, и клавиатуры.
fn keyboard(name: &str) -> bool {
    let name = name.to_lowercase();
    ["keyboard", "keys", "клавиат", " kb"].iter().any(|w| name.contains(w))
}

fn ask(faces: &[Face]) -> Vec<(&'static str, Cell)> {
    FAMILIES.iter().flat_map(|(name, read)| read(faces).into_iter().map(move |c| (*name, sober(c)))).collect()
}

/// Ноль без зарядки почти у всех значит «сплю», а не «села». Ноль на зарядке: «заряжаюсь, а сколько, не скажу», тогда верим прошлому.
fn sober(c: Cell) -> Cell {
    static LAST: Mutex<Vec<(Kind, String, u8)>> = Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let at = last.iter().position(|l| l.0 == c.kind && l.1 == c.name);
    let state = match c.state {
        State::Level(0, true) => at.map_or(State::Asleep, |n| State::Level(last[n].2, true)),
        State::Level(0, false) | State::Level(101.., _) => State::Asleep,
        State::Level(v, on) => {
            match at {
                Some(n) => last[n].2 = v,
                None => last.push((c.kind, c.name.clone(), v)),
            }
            State::Level(v, on)
        }
        other => other,
    };
    Cell { state, ..c }
}

static HEARD: Mutex<Vec<(String, Instant, State)>> = Mutex::new(Vec::new());

/// Спросить не чаще раза в столько-то минут: когда заряд известен и когда вещь молчит.
/// У части наушников от вопросов трещит звук или рвётся связь. None: сейчас спросить не вышло, верим прошлому.
fn seldom(key: &str, (known, silent): (u64, u64), ask: impl FnOnce() -> Option<State>) -> State {
    let mut heard = HEARD.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = |at: &Instant, s: &State| at.elapsed().as_secs() < 60 * if matches!(s, State::Level(..)) { known } else { silent };
    let old = heard.iter().find(|h| h.0 == key);
    if let Some((_, _, s)) = old.filter(|h| fresh(&h.1, &h.2)) {
        return *s;
    }
    let Some(now) = ask() else { return old.map_or(State::Asleep, |h| h.2) };
    heard.retain(|h| h.0 != key);
    heard.push((key.into(), Instant::now(), now));
    now
}

/// Процент по напряжению: между точками по прямой.
fn curve(line: &[(u16, u8)], mv: u16) -> u8 {
    let at = line.partition_point(|p| p.0 <= mv);
    if at == 0 || at == line.len() {
        return line[at.saturating_sub(1)].1;
    }
    let (a, b) = (line[at - 1], line[at]);
    a.1 + ((mv - a.0) as u32 * (b.1 - a.1) as u32 / (b.0 - a.0) as u32) as u8
}

/// Что сказать островку о вещах одного вида. Их бывает и две: важнее та, что сядет раньше.
fn tell(kind: Kind, all: &[(&str, Cell)]) -> Value {
    let own = || all.iter().map(|(_, c)| c).filter(|c| c.kind == kind);
    let low = own().filter_map(|c| match c.state {
        State::Level(v, on) => Some((v, on, &c.name)),
        _ => None,
    }).min_by_key(|(v, on, _)| (*on, *v));
    match low {
        Some((v, on, name)) => json!({"t": kind.id(), "v": v, "charging": on, "name": name}),
        None if own().any(|c| c.state == State::Asleep) => json!({"t": kind.id(), "asleep": true}),
        None => json!({"t": kind.id(), "v": null}),
    }
}

pub fn watch(p: EventLoopProxy<Msg>) {
    // спрашиваем раз в минуту, а подключили или вынули провод: сразу и ещё несколько раз, пока вещь не опомнится
    let bell = hid::Bell::hang();
    let mut was = hid::paths();
    let mut faces = hid::faces(&was);
    let (mut wait, mut again) = (0, 0);
    let mut told: [Value; KINDS.len()] = Default::default();
    while parts::on(parts::Part::Cells) {
        let game = crate::HIDDEN.load(Ordering::Relaxed);
        // список каналов Windows собирает заметно дольше, чем говорит о переменах. Перед самим вопросом сверяемся всё равно
        if !game && (wait == 0 || bell.rang()) {
            let now = hid::paths();
            if now != was {
                faces = hid::faces(&now);
                (was, wait, again) = (now, 0, 5);
            }
        }
        // под игрой ждём: вопрос мыши посреди игры никому не нужен, а плашку всё равно не видно
        if wait > 0 || game {
            wait = (wait - 1).max(0);
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        wait = if again > 0 { 1 } else { 30 };
        again = (again - 1).max(0);
        let all = ask(&faces);
        for (kind, told) in KINDS.into_iter().zip(&mut told) {
            let v = tell(kind, &all);
            // пустое повторять незачем, а заряд повторяем: занятый островок мог не показать предупреждение
            if v["v"].is_null() && v == *told {
                continue;
            }
            *told = v.clone();
            if p.send_event(Msg::ToUi(v)).is_err() {
                return;
            }
        }
    }
}

/// Для отчёта: у кого спросили и что услышали, а потом все USB-устройства ввода. По ним видно, кого ещё научиться спрашивать.
pub fn probe() -> String {
    let faces = hid::faces(&hid::paths());
    let (mut heard, mut raw) = (Vec::new(), Vec::new());
    for (name, read) in FAMILIES {
        // байты разговора помогут понять незнакомую модель. Клавиатуры не записываем: в их каналах бывают нажатия
        let (all, talk) = hid::overhear(name != KEYS, || read(&faces));
        heard.extend(all.into_iter().map(sober).map(|c| format!("{name} {}: {:?}", c.kind.id(), c.state)));
        raw.extend((!talk.is_empty()).then(|| format!("\n  {name}: {}", talk.join(" "))));
    }
    format!("{}{}\nUSB: {}", if heard.is_empty() { "никто не ответил".into() } else { heard.join(", ") }, raw.concat(), things(&faces, hid::title).join("; "))
}

/// Номера, заводское имя и служебные каналы. Обычные каналы мыши и клавиатуры одинаковы у всех, их не перечисляем.
/// Bluetooth пропускаем: там имя даёт человек, а не завод.
fn things(faces: &[Face], title: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut all: Vec<((u16, u16), Vec<&Face>)> = Vec::new();
    for f in faces.iter().filter(|f| !f.air()) {
        match all.iter_mut().find(|a| a.0 == (f.vid, f.pid)) {
            Some(a) => a.1.push(f),
            None => all.push(((f.vid, f.pid), vec![f])),
        }
    }
    all.into_iter().map(|((vid, pid), list)| {
        let name = list.iter().find_map(|f| title(&f.path)).unwrap_or_default();
        let own = list.iter().filter(|f| f.page >= 0xFF00).map(|f| {
            format!("{}{:04X}/{:02X} {}-{}-{}", f.part.map(|p| format!("{p}:")).unwrap_or_default(), f.page, f.usage, f.input, f.output, f.feature)
        }).collect::<Vec<_>>();
        format!("{vid:04X}:{pid:04X} {name} [{}]", own.join(", "))
    }).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Байты из описания, дополненные нулями, как их отдаёт `Port::query`.
    pub fn hex(s: &str) -> Vec<u8> {
        let mut m: Vec<u8> = s.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        m.resize(m.len().max(72), 0);
        m
    }

    #[test]
    fn sobers() {
        let tell = |v, on| sober(Cell { kind: Kind::Phones, name: "проверка".into(), state: State::Level(v, on) }).state;
        assert_eq!((tell(0, true), tell(0, false)), (State::Asleep, State::Asleep), "ещё не знаем, сколько было");
        assert_eq!((tell(64, false), tell(0, true), tell(120, false)), (State::Level(64, false), State::Level(64, true), State::Asleep));
    }

    #[test]
    fn rests() {
        let mut asked = 0;
        for _ in 0..3 {
            seldom("проверка", (10, 5), || {
                asked += 1;
                Some(State::Level(50, false))
            });
        }
        assert_eq!(asked, 1);
        // печатают без пауз: спросить нельзя, но и заряд не забываем
        assert_eq!((seldom("проверка", (0, 0), || None), seldom("новая", (0, 0), || None)), (State::Level(50, false), State::Asleep));
        assert_eq!(seldom("проверка", (0, 0), || Some(State::Off)), State::Off);
    }

    #[test]
    fn curves() {
        const LINE: &[(u16, u8)] = &[(3500, 0), (3700, 20), (4150, 100)];
        assert_eq!([3000, 3500, 3600, 3700, 4150, 4300].map(|v| curve(LINE, v)), [0, 0, 10, 20, 100, 100]);
    }

    fn cell(kind: Kind, state: State) -> (&'static str, Cell) {
        ("", Cell { kind, name: "М".into(), state })
    }

    #[test]
    fn telling() {
        use State::*;
        let all = [cell(Kind::Mouse, Asleep), cell(Kind::Mouse, Level(70, false)), cell(Kind::Mouse, Level(20, false)), cell(Kind::Mouse, Level(5, true)), cell(Kind::Keys, Asleep), cell(Kind::Phones, Off)];
        assert_eq!(tell(Kind::Mouse, &all), json!({"t": "mouse", "v": 20, "charging": false, "name": "М"}));
        assert_eq!(tell(Kind::Keys, &all), json!({"t": "keys", "asleep": true}));
        assert_eq!(tell(Kind::Phones, &all), json!({"t": "phones", "v": null}));
    }

    /// Настоящие устройства этого компьютера: `cargo test live_cells -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_cells() {
        let w = std::time::Instant::now();
        println!("{}\n{} мс", probe(), w.elapsed().as_millis());
    }

    #[test]
    fn lists() {
        let f = |pid, page, path: &str| Face { path: path.into(), vid: 0x46D, pid, part: Some(2), page, usage: 1, input: 7, output: 7, feature: 0 };
        let all = [f(0xC547, 1, "a"), f(0xC547, 0xFF00, "b"), f(0xB034, 0xFF43, "{00001812-0000}")];
        assert_eq!(things(&all, |_| Some("USB Receiver".into())), ["046D:C547 USB Receiver [2:FF00/01 7-7-0]"]);
    }
}
