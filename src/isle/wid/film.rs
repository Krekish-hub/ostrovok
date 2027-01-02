//! Снимки карточек: каждая в трёх размерах, тёмная и светлая, на обоих языках, с пустыми состояниями и длинными
//! именами. `OSTROVOK_FILM=папка` складывает их туда; без неё проверяется, что все надписи поместились.
use super::cards::{Face, Pen, AIR};
use super::feed::{Feed, Note};
use super::grid::{Size, SIZES};
use super::*;
use crate::lang;
use crate::paint::Paint;

const SCALE: f32 = 1.5;
/// Полоса снимка: слева малая и средняя, тёмные над светлыми, справа две большие.
const BAND: (f32, f32) = (1262.0, 380.0);

/// Обложка из переходов цвета: чужих картинок в проверках нет.
pub fn cover() -> Option<Cover> {
    let side = 96u32;
    let mut out = b"BM".to_vec();
    for n in [54 + side * side * 4, 0, 54, 40, side, side, 1 | 32 << 16, 0, side * side * 4, 0, 0, 0, 0] {
        out.extend(n.to_le_bytes());
    }
    for n in 0..side * side {
        let (x, y) = ((n % side) as f32 / side as f32, (n / side) as f32 / side as f32);
        let far = ((x - 0.62).powi(2) + (y - 0.6).powi(2)).sqrt();
        let c = if far < 0.21 { mix(0xffd9a0ff, 0xff8f6bff, far * 4.0) } else { mix(0x2b1c5aff, 0xd8527aff, 1.0 - y) };
        out.extend([(c >> 8) as u8, (c >> 16) as u8, (c >> 24) as u8, 255]);
    }
    Cover::of(&out)
}

pub fn feed() -> Feed {
    let mut f = Feed::sample();
    f.fixed = Moment::of("2026-12-25T14:05:00");
    let hour = |h: u32, v: i64, code: u32, day: bool| json!({"h": h, "v": v, "code": code, "day": day});
    let day = |d: u32, min: i64, max: i64, code: u32| json!({"d": d, "min": min, "max": max, "code": code});
    f.heard(&json!({"t": "sky", "state": "ok", "v": -12, "feel": -17, "wind": 4, "code": 2, "day": true, "place": t!("Казань", "Oslo"), "at": unix(),
        "hours": [hour(15, -12, 73, true), hour(16, -13, 3, false), hour(17, -13, 61, false), hour(18, -13, 0, false), hour(19, -13, 95, false), hour(20, -14, 45, false)],
        "days": [day(4, -14, -9, 3), day(5, -14, -9, 71), day(6, -3, 0, 0), day(0, -3, 2, 61), day(1, -1, 3, 3), day(2, 0, 4, 2)]}), 0.0);
    f.heard(&json!({"t": "media", "title": t!("Ночной город", "Night city"), "artist": t!("Фонари", "The Lanterns"), "playing": true, "pos": 81, "at": unix(), "dur": 214, "seek": true, "next": true, "prev": true}), 0.0);
    f.cover = cover();
    f.temp = Some(61.0);
    f.spent = super::spent::sample(f.time().number());
    f
}

type Set = (&'static str, Kind, u8, bool, fn(&mut Feed));

fn band(p: &mut Paint, name: &str, top: f32, (kind, face, edit): (Kind, u8, bool), change: fn(&mut Feed)) {
    let (x2, x3, x4) = (AIR + 152.0 + AIR, 562.0, 562.0 + 350.0);
    for (n, light) in [false, true].into_iter().enumerate() {
        let look = Look::read(&json!({}), tint::GRAY);
        for size in SIZES {
            let mut f = feed();
            change(&mut f);
            let (x, y) = match size {
                Size::S => (AIR, AIR + 182.0 * n as f32),
                Size::M => (x2, AIR + 182.0 * n as f32),
                Size::L => (if n == 0 { x3 } else { x4 }, AIR),
            };
            let (w, h) = size.wh();
            let mut own = Face::default();
            (own.bars, own.edit) = ([0.5, 0.95, 0.7, 0.4], Tw::at(edit as u8 as f32));
            if name.ends_with("pick") {
                own.choose("day", f.time().number() as usize - 2, &[]);
                own.choose("app", 0, &f.spent[super::spent::place(kind).unwrap()]);
            }
            // первый кадр заводит переходы, второй их застаёт законченными
            for now in [100.0, 200.0] {
                let was = p.alpha;
                p.alpha = if now > 150.0 { 1.0 } else { 0.0 };
                let mut c = Pen { p, f: &mut f, t: Tone::new(&look, light), now, still: false, size, face, a: r(x, top + y, w, h), shell: r(x, top + y, w, h) };
                own.draw(&mut c, kind);
                p.alpha = was;
            }
            assert!(!own.busy(200.0), "{kind:?} {size:?}: в покое что-то движется");
        }
    }
}

fn sets(all: &[Set]) {
    let mut cut = [Some(Vec::new()), Some(Vec::new())];
    for (name, kind, face, edit, change) in all {
        let Some(mut p) = Paint::off((BAND.0, BAND.1 * 2.0), SCALE) else { return };
        p.begin();
        for (n, cut) in cut.iter_mut().enumerate() {
            let mut draw = || band(&mut p, name, BAND.1 * n as f32, (*kind, *face, *edit), *change);
            if n == 0 { draw() } else { lang::english(draw) }
            // длинным именам положено не помещаться
            if !name.ends_with("long") {
                cut.as_mut().unwrap().extend(p.cut.iter().map(|(t, (need, have))| format!("{name}: «{t}» нужно {need}, есть {have}")));
            }
            p.cut.clear();
        }
        p.end().expect("кадр");
        p.dump(&format!("wid-{name}"));
    }
    let [ru, en] = cut;
    crate::paint::judge(ru, en);
}

fn same(_: &mut Feed) {}

#[test]
fn time_fits() {
    sets(&[
        ("clock0", Kind::Clock, 0, false, same), ("clock1", Kind::Clock, 1, false, same), ("clock2", Kind::Clock, 2, false, same),
        ("clock-world", Kind::Clock, 3, false, same), ("clock-world-ru", Kind::Clock, 4, false, same), ("clock-world-more", Kind::Clock, 5, false, same),
        ("clock-world-tomorrow", Kind::Clock, 3, false, |f| f.fixed = Moment::of("2026-12-31T23:59:00")),
        ("clock-world-russia-tomorrow", Kind::Clock, 4, false, |f| f.fixed = Moment::of("2026-12-31T23:59:00")),
        ("clock-world-yesterday", Kind::Clock, 5, false, |f| f.fixed = Moment::of("2027-01-01T00:01:00")),
        ("clock-feast", Kind::Clock, 2, false, |f| f.fixed = Moment::of("2027-02-23T09:41:00")),
        ("month", Kind::Month, 0, false, same), ("month-feast", Kind::Month, 0, false, |f| f.fixed = Moment::of("2027-05-09T23:59:00")),
        ("focus", Kind::Focus, 0, false, same),
        ("focus-none", Kind::Focus, 0, false, |f| f.timer = None),
        ("focus-on", Kind::Focus, 0, false, |f| { f.heard(&json!({"t": "wid", "work": 25, "timer": {"total": 5400e3, "end": unix() + 3725e3, "lap": "rest"}}), 0.0); }),
        ("focus-off", Kind::Focus, 0, false, |f| { f.heard(&json!({"t": "wid", "off": ["focus"]}), 0.0); }),
        ("edit", Kind::Clock, 0, true, same), ("edit-one", Kind::Tune, 0, true, same),
    ]);
}

#[test]
fn live_fits() {
    sets(&[
        ("sky", Kind::Sky, 0, false, same),
        ("sky-long", Kind::Sky, 0, false, |f| { f.heard(&json!({"t": "sky", "state": "ok", "v": 28, "feel": 31, "wind": 4, "code": 82, "day": false, "place": "Петропавловск-Камчатский", "at": unix(), "hours": [{"h": 1, "v": 28, "code": 82, "day": false}, {"h": 2, "v": 27, "code": 1, "day": false}, {"h": 3, "v": 27, "code": 0, "day": false}]}), 0.0); }),
        ("sky-off", Kind::Sky, 0, false, |f| { f.heard(&json!({"t": "wid", "off": ["sky"]}), 0.0); }),
        ("sky-lost", Kind::Sky, 0, false, |f| { f.heard(&json!({"t": "sky", "state": "wait"}), 0.0); f.heard(&json!({"t": "sky", "state": "lost"}), 0.0); }),
        ("sky-net", Kind::Sky, 0, false, |f| { f.heard(&json!({"t": "sky", "state": "wait"}), 0.0); f.heard(&json!({"t": "sky", "state": "net"}), 0.0); }),
        ("sky-wait", Kind::Sky, 0, false, |f| { f.heard(&json!({"t": "sky", "state": "wait"}), 0.0); }),
        ("sky-forecast", Kind::Sky, 1, false, |f| { f.heard(&Feed::sample_forecast(), 0.0); }),
        ("sky-forecast-gap", Kind::Sky, 1, false, |f| {
            let mut v = Feed::sample_forecast();
            v["days"].as_array_mut().unwrap().remove(2);
            f.heard(&v, 0.0);
        }),
        ("sky-forecast-extreme", Kind::Sky, 1, false, |f| {
            let mut v = Feed::sample_forecast();
            for d in v["days"].as_array_mut().unwrap() { d["min"] = json!(-100); d["max"] = json!(100); d["code"] = json!(99); }
            f.heard(&v, 0.0);
        }),
        ("sky-forecast-legacy", Kind::Sky, 1, false, same),
        ("sky-forecast-off", Kind::Sky, 1, false, |f| { f.heard(&Feed::sample_forecast(), 0.0); f.heard(&json!({"t": "wid", "off": ["sky"]}), 0.0); }),
        ("tune", Kind::Tune, 0, false, same),
        ("tune-long", Kind::Tune, 0, false, |f| { f.heard(&json!({"t": "media", "title": "Очень длинное название песни, которое никуда не помещается", "artist": "Исполнитель с длинным именем и ещё один исполнитель", "playing": false, "pos": 4000, "at": unix(), "dur": 7300}), 0.0); f.cover = None; }),
        ("tune-none", Kind::Tune, 0, false, |f| { f.heard(&json!({"t": "media", "title": null}), 0.0); }),
        ("pc0", Kind::Pc, 0, false, same), ("pc1", Kind::Pc, 1, false, same),
        ("pc-network", Kind::Pc, 2, false, |f| f.net = Some([48.21, 0.07])),
        ("pc-network-empty", Kind::Pc, 2, false, |f| f.net = None),
        ("pc-network-max", Kind::Pc, 2, false, |f| f.net = Some([100_000.0, 99999.0])),
        ("pc-full", Kind::Pc, 0, false, |f| { f.load = [Some(100.0), Some(97.0), None]; f.temp = None; }),
        ("pc-wait", Kind::Pc, 0, false, |f| f.load = [None; 3]),
        ("games", Kind::Games, 0, false, same), ("games-month", Kind::Games, 1, false, same),
        ("games-pick", Kind::Games, 0, false, same), ("hours-pick", Kind::Hours, 0, false, same),
        ("games-one", Kind::Games, 0, false, |f| f.spent[0].truncate(1)),
        ("games-long", Kind::Games, 0, false, |f| f.spent[0].iter_mut().for_each(|s| { s.name = format!("{}: очень длинное название игры с подзаголовком", s.name); s.days.iter_mut().for_each(|d| d.1 *= 9.0) })),
        ("games-none", Kind::Games, 0, false, |f| f.spent[0].clear()),
        ("games-off", Kind::Games, 0, false, |f| { f.heard(&json!({"t": "wid", "off": ["games"]}), 0.0); }),
        ("hours", Kind::Hours, 0, false, same), ("hours-month", Kind::Hours, 1, false, same),
        ("hours-none", Kind::Hours, 0, false, |f| f.spent[1].clear()),
        ("hours-off", Kind::Hours, 0, false, |f| { f.heard(&json!({"t": "wid", "off": ["hours"]}), 0.0); }),
        ("note", Kind::Note, 0, false, same),
        ("note-reminder", Kind::Note, 1, false, |f| f.fixed = Moment::of("2026-05-14T10:09:00")),
        ("note-reminder-due", Kind::Note, 1, false, same),
        ("note-reminder-none", Kind::Note, 1, false, |f| f.reminder = None),
        ("note-reminder-long", Kind::Note, 1, false, |f| f.reminder.as_mut().unwrap().text = "A very long reminder ".repeat(20)),
        ("note-long", Kind::Note, 0, false, |f| f.notes = (0..12).map(|n| Note { id: n + 1, text: format!("{n}. Забрать посылку на почте до вечера и не забыть паспорт, а потом ещё зайти за хлебом"), done: n == 11 }).collect()),
        ("note-done", Kind::Note, 0, false, |f| f.notes.iter_mut().for_each(|n| n.done = true)),
        ("note-none", Kind::Note, 0, false, |f| f.notes.clear()),
        ("note-off", Kind::Note, 0, false, |f| { f.heard(&json!({"t": "wid", "off": ["jot"]}), 0.0); }),
        ("cells", Kind::Cells, 0, false, same),
        ("cells-one", Kind::Cells, 0, false, |f| { f.things.truncate(1); f.things[0].charging = true; }),
        ("cells-long", Kind::Cells, 0, false, |f| { f.heard(&json!({"t": "keys", "v": 9, "name": "Клавиатура с очень длинным названием"}), 0.0); f.heard(&json!({"t": "sys", "cpu": 1, "ram": 1, "batt": 100, "ac": true}), 0.0); }),
        ("cells-none", Kind::Cells, 0, false, |f| f.things.clear()),
        ("cells-off", Kind::Cells, 0, false, |f| { f.things.clear(); f.heard(&json!({"t": "wid", "off": ["cells"]}), 0.0); }),
    ]);
}
