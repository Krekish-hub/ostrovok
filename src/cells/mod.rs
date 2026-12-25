//! Заряд беспроводных мышей, клавиатур и наушников. Каждое семейство в своём файле, а здесь сторож, который их опрашивает.
//!
//! Правила для всех семейств:
//! - отправляем только вопрос о заряде и только тем номерам, про которые знаем, что они его понимают;
//! - ничего не меняем: ни подсветку, ни чувствительность, ни время сна;
//! - под игрой на весь экран не спрашиваем никого.
use crate::Msg;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;

mod ajazz;
pub mod blue;
mod compx;
mod hid;
mod logi;
mod mice;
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
const FAMILIES: [(&str, Family); 6] = [("AJAZZ", ajazz::read), ("CompX", compx::read), ("Logitech", logi::read), ("Razer", razer::read), ("мыши", mice::read), ("Bluetooth", blue::read)];

/// По имени от завода: за одинаковыми приёмниками бывают и мыши, и клавиатуры.
fn keyboard(name: &str) -> bool {
    let name = name.to_lowercase();
    ["keyboard", "keys", "клавиат", " kb"].iter().any(|w| name.contains(w))
}

fn ask(faces: &[Face]) -> Vec<(&'static str, Cell)> {
    FAMILIES.iter().flat_map(|(name, read)| read(faces).into_iter().map(move |c| (*name, sober(c)))).collect()
}

/// Ноль без зарядки почти у всех значит «сплю», а не «села».
fn sober(c: Cell) -> Cell {
    let state = match c.state {
        State::Level(0, false) => State::Asleep,
        State::Level(v, on) => State::Level(v.min(100), on),
        other => other,
    };
    Cell { state, ..c }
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
    let mut was = hid::paths();
    let mut faces = hid::faces(&was);
    let (mut wait, mut again) = (0, 0);
    let mut told: [Value; KINDS.len()] = Default::default();
    loop {
        let now = hid::paths();
        if now != was {
            faces = hid::faces(&now);
            (was, wait, again) = (now, 0, 5);
        }
        // под игрой ждём: вопрос мыши посреди игры никому не нужен, а плашку всё равно не видно
        if wait > 0 || crate::HIDDEN.load(Ordering::Relaxed) {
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
    let heard = ask(&faces).iter().map(|(family, c)| format!("{family} {}: {:?}", c.kind.id(), c.state)).collect::<Vec<_>>();
    format!("{}\nUSB: {}", if heard.is_empty() { "никто не ответил".into() } else { heard.join(", ") }, things(&faces, hid::title).join("; "))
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
mod tests {
    use super::*;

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
