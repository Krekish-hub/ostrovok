//! Модули: части островка, которые можно убрать. Служба убранной части не запускается вовсе, а настройки остаются на месте.
//! Страница, где их добавляют и убирают: `isle/parts.rs`. Здесь те, у кого есть своя служба или своё окно, остальные
//! (погода, обои, события, док, питомец, история игр, экранное время) и так живут, только пока включены.
use crate::{cells, folders, prefs, shelf, sys, Msg};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use tao::event_loop::EventLoopProxy;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// Заряд мыши, клавиатуры и наушников.
    Cells,
    /// Уведомления Windows и программ.
    Notes,
    Shelf,
    /// Проводник и диспетчер: убраны, значит, вместо них открываются те, что в Windows.
    Files,
    Tasks,
}

pub const PARTS: [Part; 5] = [Part::Cells, Part::Notes, Part::Shelf, Part::Files, Part::Tasks];

/// Папки Windows открывались у нас, когда проводник убрали: вернут его, вернём и это.
const OURS: &str = "part.files.ours";

pub struct Kept {
    off: AtomicBool,
    /// Служба идёт.
    live: AtomicBool,
    /// Сколько раз убирали: служба, которая уже уходит, узнаёт, что её позвали снова.
    turn: AtomicU32,
}

impl Kept {
    pub const fn new(off: bool) -> Kept {
        Kept { off: AtomicBool::new(off), live: AtomicBool::new(false), turn: AtomicU32::new(0) }
    }

    /// Вернуть или убрать. false: так и было.
    pub fn flip(&self, on: bool) -> bool {
        if self.off.swap(!on, SeqCst) != on {
            return false;
        }
        self.turn.fetch_add(!on as u32, SeqCst);
        true
    }
}

static KEPT: [Kept; PARTS.len()] = [const { Kept::new(false) }; PARTS.len()];

impl Part {
    /// Ключ в файле настроек. Нет его: часть стоит.
    pub fn key(self) -> &'static str {
        match self {
            Part::Cells => "part.cells",
            Part::Notes => "part.notes",
            Part::Shelf => "part.shelf",
            Part::Files => "part.files",
            Part::Tasks => "part.tasks",
        }
    }

    /// Имя потока и сама служба. Она уходит сама, когда `on` говорит «нет».
    fn work(self) -> Option<(&'static str, fn(EventLoopProxy<Msg>))> {
        match self {
            Part::Cells => Some(("cells watch", cells::watch)),
            Part::Notes => Some(("sys watch_notifications", sys::watch_notifications)),
            Part::Shelf => Some(("shelf watch_drops", shelf::watch_drops)),
            Part::Files => Some(("folders eye", |_| folders::eye())),
            Part::Tasks => None,
        }
    }

    fn kept(self) -> &'static Kept {
        &KEPT[self as usize]
    }
}

pub fn on(p: Part) -> bool {
    !p.kept().off.load(SeqCst)
}

/// Что убрано, по файлу настроек. Зовётся раньше служб.
pub fn read(own: &Map<String, Value>) {
    for p in PARTS {
        p.kept().off.store(own.get(p.key()) == Some(&json!(false)), SeqCst);
    }
}

/// Запустить службы всех частей, которые стоят.
pub fn start(proxy: &EventLoopProxy<Msg>) {
    PARTS.into_iter().for_each(|p| run(p, proxy));
}

fn run(p: Part, proxy: &EventLoopProxy<Msg>) {
    let Some((name, work)) = p.work() else { return };
    let proxy = proxy.clone();
    keep(p.kept(), name, move || work(proxy.clone()));
}

/// Одна служба на часть. Убрали и сразу вернули: прежняя ещё уходит, и новую начинает тот же поток.
pub fn keep(k: &'static Kept, name: &str, work: impl Fn() + Send + 'static) {
    if k.off.load(SeqCst) || k.live.swap(true, SeqCst) {
        return;
    }
    let done = std::thread::Builder::new().name(name.into()).spawn(move || loop {
        let turn = k.turn.load(SeqCst);
        work();
        k.live.store(false, SeqCst);
        // ушла сама, потому что ей не дали работать: по кругу не гоняем
        if k.off.load(SeqCst) || k.turn.load(SeqCst) == turn || k.live.swap(true, SeqCst) {
            return;
        }
    });
    if done.is_err() {
        k.live.store(false, SeqCst);
    }
}

/// Островок записал настройку: вдруг это часть убрали или вернули.
pub fn heard(v: &Value, proxy: &EventLoopProxy<Msg>) {
    let Some(p) = PARTS.into_iter().find(|p| v["k"] == p.key()) else { return };
    let want = v["v"] != false;
    if !p.kept().flip(want) {
        return;
    }
    match p {
        Part::Shelf if !want => shelf::leave(),
        Part::Files => drop(std::thread::spawn(move || lend(want))),
        _ => {}
    }
    if want {
        run(p, proxy);
    }
}

/// Проводник убрали: папки снова открывает Windows. Вернули: снова мы, если так было.
fn lend(want: bool) {
    // проверочная копия записей не трогает
    if crate::view::window::quiet() {
        return;
    }
    let note = |v: Value| prefs::heard(&json!({"t": "keeps", "k": OURS, "v": v}));
    if !want {
        if folders::replaced() {
            note(json!(true));
            folders::replace(false);
        }
    } else if prefs::all().get(OURS) == Some(&json!(true)) {
        note(Value::Null);
        folders::replace(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    #[test]
    fn keys() {
        for (n, p) in PARTS.into_iter().enumerate() {
            assert_eq!(p as usize, n);
            assert!(p.key().starts_with("part.") && p.key() != OURS);
        }
    }

    /// Убрали, вернули, снова убрали: служба всегда одна, и после «убрать» её нет.
    #[test]
    fn turning() {
        static K: Kept = Kept::new(false);
        let (tx, rx) = channel();
        let go = || {
            let tx = tx.clone();
            keep(&K, "проба", move || {
                tx.send(1).unwrap();
                while !K.off.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                // уходит не сразу
                std::thread::sleep(Duration::from_millis(60));
                tx.send(-1).unwrap();
            })
        };
        let off = |v: bool| assert!(K.flip(!v) && !K.flip(!v), "второй раз подряд ничего не меняет");
        let wait = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        go();
        go();
        assert_eq!(wait(), 1);
        off(true);
        std::thread::sleep(Duration::from_millis(20));
        off(false);
        go();
        assert_eq!((wait(), wait()), (-1, 1), "начала заново тем же потоком");
        off(true);
        assert_eq!(wait(), -1);
        let since = Instant::now();
        while K.live.load(SeqCst) && since.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!K.live.load(SeqCst));
        go();
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err(), "убранная не запускается");
    }

    /// Службе не дали работать: второй раз сама не пробует.
    #[test]
    fn failing() {
        static K: Kept = Kept::new(false);
        let (tx, rx) = channel();
        keep(&K, "проба", move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
        assert!(!K.live.load(SeqCst));
    }
}
