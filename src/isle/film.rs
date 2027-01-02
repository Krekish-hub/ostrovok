//! Снимки: рисуем страницы и плашки на обоих языках и смотрим, все ли надписи поместились.
//! С `OSTROVOK_FILM=папка` кадры складываются туда, по ним видно и то, чего словами не проверить.

use super::ui::{Key, Part};
use super::*;
use crate::lang;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_A;

const SCALE: f32 = 2.0;

struct Film {
    i: Isle,
    /// С чего начинаются имена кадров.
    name: &'static str,
    /// Что не поместилось: кадр, надпись, сколько нужно и сколько есть.
    cut: Vec<String>,
}

impl Film {
    fn new(name: &'static str, keep: Value) -> Option<Film> {
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: SCALE, covered: false }, keep.as_object().unwrap(), Box::new(|_| {}), false);
        i.p = Some(Paint::off(STAGE, SCALE)?);
        i.fixed = Moment::of("2026-12-25T14:05:00");
        i.tick();
        i.settle();
        Some(Film { i, name, cut: Vec::new() })
    }

    /// Дать всему доехать. Второе: движется ли что-то ещё.
    fn run(&mut self) -> bool {
        let mut busy = false;
        for _ in 0..75 {
            self.i.now += 1.0 / 30.0;
            self.i.overdue();
            busy = self.i.step(1.0 / 30.0);
        }
        busy
    }

    /// Первый кадр задаёт места, нужен последний.
    fn shot(&mut self, name: &str) {
        self.i.frame(true).expect("кадр");
        let busy = self.run();
        self.i.p.as_mut().unwrap().cut.clear();
        self.i.frame(busy).expect("кадр");
        let p = self.i.p.as_ref().unwrap();
        self.cut.extend(p.cut.iter().map(|(t, (need, have))| format!("{}-{name}: «{t}» нужно {need}, есть {have}", self.name)));
        p.dump(&format!("{}-{name}", self.name));
    }

    fn tell(&mut self, v: Value) {
        self.i.heard(&v);
    }
}

fn forecast() -> Value {
    json!({"t": "sky", "state": "ok", "v": -12, "feel": -17, "code": 73, "day": true, "wind": 4, "place": "Oslo", "at": unix(),
        "hours": [{"h": 15, "v": -12, "code": 73, "day": true}, {"h": 16, "v": -13, "code": 3, "day": false}, {"h": 17, "v": -13, "code": 61, "day": false}, {"h": 18, "v": -13, "code": 0, "day": false}, {"h": 19, "v": -13, "code": 95, "day": false}, {"h": 20, "v": -14, "code": 45, "day": false}],
        "days": [{"d": 5, "max": -9, "min": -14, "code": 71}, {"d": 6, "max": 0, "min": -3, "code": 0}, {"d": 0, "max": 2, "min": -3, "code": 61}, {"d": 1, "max": 3, "min": -1, "code": 3}]})
}

/// Карточка «Своё»: пустая, с картинкой, с видео и когда файла нет. Возвращает, что не поместилось.
fn own_card(name: &'static str) -> Option<Vec<String>> {
    let mut f = Film::new(name, json!({"wall": {"id": "waves"}}))?;
    f.i.show(Tab::Wall);
    f.shot("own-none");
    let px = (0..168u32).flat_map(|y| (0..320u32).flat_map(move |x| [(200 - y) as u8, (90 + x / 4) as u8, (40 + y) as u8, 255])).collect();
    f.i.pics.put(own::PIC.into(), std::sync::Arc::new((px, 320, 168)));
    for (n, file, says) in [("pic", "C:\\Фото\\Закат на море.jpg", "ok"), ("film", "C:\\Фото\\прибой.mp4", "ok"), ("gone", "D:\\прибой.mp4", "gone"), ("codec", "D:\\прибой.heic", "codec")] {
        f.tell(json!({"t": "keeps", "k": "wall.file", "v": file}));
        f.i.keep.insert("wall.file".into(), json!(file));
        f.i.keep.insert("wall".into(), json!({"id": "own", "dye": 0x3f74c4ffu32}));
        f.tell(json!({"t": "own", "says": says, "file": file, "dye": 0x3f74c4ffu32}));
        f.i.go();
        f.shot(&format!("own-{n}"));
    }
    for (n, says) in [("ok", "ok"), ("bad", "codec")] {
        f.tell(json!({"t": "own", "pick": format!("C:\\{n}.mp4")}));
        f.tell(json!({"t": "own", "says": says, "file": format!("C:\\{n}.mp4"), "dye": 5}));
        f.shot(&format!("own-plate-{n}"));
        f.i.unpop();
        f.run();
    }
    Some(f.cut)
}

/// Дата и градусы при наведении стоят на месте, какие бы проценты ни были рядом и когда бы ни пришёл прогноз.
#[test]
fn peek_stands() {
    let Some(mut f) = Film::new("peek", json!({"pet": true, "pet.id": "cat", "sky": {"on": true, "auto": true}, "rings": ["cpu", "ram"]})) else { return };
    f.i.fixed = Moment::of("2026-12-27T14:05:00");
    f.i.tick();
    f.tell(json!({"t": "sky", "state": "wait"}));
    f.tell(json!({"t": "hover", "on": true}));
    let mut all = Vec::new();
    for (n, cpu) in [3, 9, 12, 47, 100, 8].into_iter().enumerate() {
        if n == 2 {
            f.tell(forecast());
        }
        if n == 4 {
            let mut warm = forecast();
            warm["v"] = json!(3);
            f.tell(warm);
        }
        f.tell(json!({"t": "sys", "cpu": cpu, "ram": 50}));
        f.shot(&format!("{n}-{cpu}"));
        all.push(f.i.ui.seen(Key(Part::Home, "date", 0), 0));
    }
    assert!(all[0] > 0.0 && all.iter().all(|x| *x == all[0]), "дата вздрагивает: {all:?}");
}

/// Каждый кадр раскрытия и закрытия: дата с погодой сразу на своём месте и никуда не едет.
#[test]
fn peek_opens() {
    for at in ["2026-12-27T11:11:00", "2026-12-31T20:48:00", "2026-09-30T20:48:00"] {
        for pet in [true, false] {
            let Some(mut f) = Film::new("opens", json!({"pet": pet, "pet.id": "cat", "sky": {"on": true, "auto": true}, "rings": ["cpu", "ram"]})) else { return };
            f.i.fixed = Moment::of(at);
            f.i.tick();
            f.tell(forecast());
            f.tell(json!({"t": "sys", "cpu": 8, "ram": 50}));
            f.run();
            let mut all = Vec::new();
            for n in 0..80 {
                if n == 0 || n == 60 {
                    f.tell(json!({"t": "hover", "on": n == 0}));
                }
                f.i.now += 1.0 / 60.0;
                f.i.overdue();
                let busy = f.i.step(1.0 / 60.0);
                f.i.frame(busy).expect("кадр");
                all.push(f.i.ui.seen(Key(Part::Home, "date", 0), 0));
            }
            // самое начало: строку ещё не рисовали
            let all: Vec<f32> = all.into_iter().skip_while(|x| *x == 0.0).collect();
            assert!(all.len() > 70 && all.iter().all(|x| (x - all[0]).abs() < 0.01), "{at}, питомец {pet}: дата едет, {all:?}");
        }
    }
}

/// Погоде рядом с датой хватает места в любой день, на обоих языках.
#[test]
fn peek_fits() {
    let look = || {
        for pet in [true, false] {
            let Some(mut f) = Film::new("fits", json!({"pet": pet, "sky": {"on": true, "auto": true}})) else { return };
            f.i.hover(true);
            for (y, m) in (2026..2029).flat_map(|y| (1..=12).map(move |m| (y, m))) {
                for d in 1..=28 {
                    f.i.fixed = Moment::of(&format!("{y}-{m:02}-{d:02}T20:48:00"));
                    f.i.tick();
                    let (date, room) = (f.i.date.clone(), f.i.peek_wide() - 32.0 - if pet { 35.0 } else { 0.0 });
                    let p = f.i.p.as_mut().unwrap();
                    let big = super::draw::LARGE;
                    let need = super::draw::wide(p, "00:00", big) + super::draw::wide(p, "100%", big) + 23.0 + p.exact(&date, crate::paint::TEXT) + 10.0 + p.exact("−20°", crate::paint::TEXT) + 21.0 + 12.0;
                    assert!(need < room, "{date}: нужно {need}, есть {room}");
                }
            }
        }
    };
    look();
    lang::english(look);
}

/// Островок, на котором есть всё: музыка, погода, датчики, буфер, заметки.
fn rich(name: &'static str) -> Option<Film> {
    let rich = json!({"pet": true, "pet.id": "cat", "sky": {"on": true, "auto": true}, "clip": true, "shot": true, "hours": true, "jot": true, "focus": true, "wall": {"id": "waves", "tone": 1}, "rings": ["cpu", "ram", "batt"]});
    let mut f = Film::new(name, rich)?;
    f.tell(json!({"t": "sys", "cpu": 30, "ram": 50, "batt": 80, "ac": true}));
    f.tell(json!({"t": "sense", "temp": 61, "gpu": 40, "fan": 35, "vram": 52, "disk": 47, "net": [12.4, 0.3]}));
    f.tell(json!({"t": "mouse", "v": 60, "name": "MX"}));
    f.tell(json!({"t": "phones", "v": 45, "name": "WH"}));
    f.tell(json!({"t": "vol", "v": 45}));
    f.tell(json!({"t": "bright", "v": 70}));
    f.tell(forecast());
    f.tell(json!({"t": "clips", "list": [
        {"id": 1, "kind": "text", "text": "ostrovok", "note": "", "at": unix() - 60e3, "pin": true}, {"id": 2, "kind": "color", "text": "#FF8800", "note": "", "at": unix() - 3600e3, "pin": false},
        {"id": 3, "kind": "link", "text": "example.com", "note": "", "at": unix() - 9e6, "pin": false}]}));
    let at = launch::when::secs(&f.i.time());
    for (text, late) in [("Milk", 3600), ("Call", 90_000), ("Trash", -600)] {
        f.i.jot_put(crate::jot::Note { text: text.into(), at: Some(at + late), ..Default::default() }, 0.0);
    }
    f.i.hover(true);
    Some(f)
}

fn song() -> Value {
    json!({"t": "media", "title": "Nocturne", "artist": "Chopin", "playing": true, "pos": 65, "at": unix(), "dur": 270, "seek": true, "next": true, "prev": true})
}

fn pages(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    f.shot("peek");
    for t in TABS {
        f.i.show(t);
        if t == Tab::Start {
            f.tell(json!({"t": "apps", "list": [{"id": "a", "name": "Paint"}, {"id": "b", "name": "Word"}, {"id": "c", "name": "Zoom"}]}));
        }
        f.shot(&format!("page-{}", format!("{t:?}").to_lowercase()));
        if t == Tab::Loud {
            let app = |name: &str, v: u32, mute: bool, on: bool| json!({"id": name, "name": name, "v": v, "mute": mute, "on": on});
            f.tell(json!({"t": "mixer", "list": []}));
            f.shot("loud-none");
            let list = [app("Counter-Strike 2", 34, false, true), app("Discord", 100, false, true), app("Google Chrome", 60, true, true), app("Spotify", 72, false, false), app(t!("Звуки Windows", "Windows sounds"), 100, false, false)];
            f.tell(json!({"t": "mixer", "list": list}));
            f.tell(json!({"t": "mixer", "lvl": [80, 35, 0, 0, 0]}));
            f.shot("loud-apps");
        }
        if t == Tab::Code {
            f.i.code_show("https://example.com/watch?v=dQw4w9WgXcQ&list=long&index=12".into());
            f.shot("code-link");
            f.i.code_show(format!("https://example.com/{}", "path/".repeat(18)));
            f.shot("code-big");
            f.i.code_show("я".repeat(600));
            f.shot("code-long");
        }
    }
    Some(f.cut)
}

fn moods(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    f.i.jot_away();
    // прогноз ещё не пришёл, приходит на глазах, пришёл
    for (what, tab) in [("sky", Some(Tab::Sky)), ("home", Some(Tab::Home)), ("peek", None)] {
        match tab {
            Some(t) => f.i.show(t),
            None => (f.i.open, f.i.hover) = (false, true),
        }
        f.tell(json!({"t": "sky", "state": "wait"}));
        f.i.go();
        f.shot(&format!("wait-{what}"));
        let size = (f.i.w.to, f.i.tall.to);
        f.tell(forecast());
        f.i.now += 0.2;
        f.i.step(1.0 / 60.0);
        f.i.frame(true).expect("кадр");
        f.i.p.as_ref().unwrap().dump(&format!("{name}-wait-{what}-mid"));
        f.shot(&format!("wait-{what}-done"));
        assert_eq!((f.i.w.to, f.i.tall.to), size, "{what}: от прогноза островок не растёт");
    }
    f.i.hover = false;
    f.i.keep.remove("sky");
    f.i.show(Tab::Sky);
    f.shot("page-sky-new");
    f.i.show(Tab::Music);
    f.tell(song());
    f.shot("page-music-on");
    f.i.show(Tab::Home);
    f.shot("page-home-song");
    f.tell(json!({"t": "keeps", "k": "rings", "v": ["net", "gpu", "fan", "phones"]}));
    f.shot("page-home-net");
    f.tell(json!({"t": "keeps", "k": "rings", "v": ["cpu", "net"]}));
    f.shot("page-home-net-two");
    f.i.show(Tab::Rings);
    f.shot("page-rings-net");
    f.i.show(Tab::Focus);
    f.i.focus_go();
    f.shot("page-focus-on");
    f.i.show(Tab::Start);
    f.shot("find");
    for (n, q) in ["10 км в мили", "10 km in miles", "timer 5 min", "таймер 5 мин", "note Milk tomorrow at 9", "запиши Milk завтра в 9", "display", "2+2*7", "zzzz", "sleep", "https://example.com/a?b=1", "time in new york"].into_iter().enumerate() {
        f.i.launch_key(VK_A, true, false);
        q.encode_utf16().for_each(|c| f.i.launch_letter(c));
        f.shot(&format!("find-{n}"));
    }
    let find = |f: &mut Film, name: &str, q: &str| {
        f.i.launch_key(VK_A, true, false);
        q.encode_utf16().for_each(|c| f.i.launch_letter(c));
        f.shot(name);
    };
    find(&mut f, "rates-off", "100 долларов");
    f.i.keep.insert("rates".into(), json!(true));
    find(&mut f, "rates-wait", "100 usd");
    f.tell(json!({"t": "rates", "state": "net"}));
    f.shot("rates-miss");
    f.tell(json!({"t": "rates", "state": "ok", "day": "25.12.2026", "list": {"USD": 80.4321, "EUR": 94.1}}));
    f.shot("rates-ok");
    find(&mut f, "rates-far", "1 250 000 рублей в евро");
    find(&mut f, "slip-money", "10 долар");
    find(&mut f, "slip-unit", "10 киламетров в милях");
    find(&mut f, "slip-page", "обнавления");
    Some(f.cut)
}

/// Слова песни. Строки придуманы здесь же: чужих стихов в проекте не держим.
fn lyrics(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    f.i.jot_away();
    let verse = |n: usize| [t!("Город гасит огни не спеша", "The city slowly dims its lights"), t!("Мы идём, и под ногами вода", "We walk along the water’s edge"), t!("Где-то музыка, но где, не понять, и никто не спешит домой", "Somewhere a song I can’t quite place, and nobody is going home"), t!("Подожди", "Wait"), t!("Я запомню этот вечер таким", "I will keep this evening as it was")][n % 5];
    let list: Vec<Value> = (0..24).map(|n| json!([20.0 + 4.0 * n as f64, if n == 14 { "" } else { verse(n) }])).chain([json!([140.0, verse(0)])]).collect();
    let tell = |f: &mut Film, state: &str, list: Value| {
        f.i.words_scene();
        let n = f.i.words_report()["n"].clone();
        f.tell(json!({"t": "words", "n": n, "state": state, "list": list}));
    };
    let song = |at: u32| json!({"t": "media", "title": "Nocturne", "artist": "Chopin", "playing": true, "pos": at, "at": unix(), "dur": 270, "seek": true, "next": true, "prev": true});
    f.i.keep.insert("words".into(), json!(true));
    f.i.show(Tab::Words);
    f.shot("words-quiet");
    f.tell(song(65));
    f.shot("words-wait");
    tell(&mut f, "ok", json!(list));
    f.shot("words-on");
    f.tell(song(78));
    f.shot("words-dots");
    f.tell(song(20));
    f.shot("words-first");
    f.i.words_scroll(-600.0);
    for _ in 0..20 {
        f.i.now += 1.0 / 30.0;
        f.i.step(1.0 / 30.0);
    }
    f.i.frame(true)?;
    f.i.p.as_ref()?.dump(&format!("{name}-words-free"));
    // кнопки внизу: курсор над страницей, и ничего само не уходит
    let tools = |f: &mut Film, name: &str| {
        f.i.hover = true;
        f.i.words_near();
        [4, 5].into_iter().for_each(|k| f.i.never(Due::Own(Part::Words, k)));
        f.shot(name);
    };
    let tap = |f: &mut Film, key: &'static str| f.i.words_click(Key(Part::Words, key, 0));
    f.tell(song(65));
    tools(&mut f, "words-tools");
    (0..3).for_each(|_| tap(&mut f, "bar.late"));
    tools(&mut f, "words-late");
    (0..40).for_each(|_| tap(&mut f, "bar.early"));
    tools(&mut f, "words-most");
    for (n, (at, of, end)) in [(2, 10, false), (1, 5, true), (1, 1, true)].into_iter().enumerate() {
        tap(&mut f, "bar.other");
        tools(&mut f, "words-other");
        let id = f.i.words_report()["n"].clone();
        f.tell(json!({"t": "words", "n": id, "state": "ok", "list": list, "at": at, "of": of, "end": end}));
        tools(&mut f, &format!("words-other-{n}"));
        f.i.words_due(5);
    }
    tap(&mut f, "bar.other");
    f.run();
    let id = f.i.words_report()["n"].clone();
    f.tell(json!({"t": "words", "n": id, "state": "net"}));
    tools(&mut f, "words-other-net");
    f.i.words_due(5);
    for (what, list) in [("plain", json!((0..14).map(|n| json!([0, if n % 5 == 4 { "" } else { verse(n) }])).collect::<Vec<_>>())), ("still", json!(null)), ("none", json!(null)), ("net", json!(null))] {
        tell(&mut f, what, list);
        f.shot(&format!("words-{what}"));
        if what == "plain" {
            f.i.words_scroll(-3000.0);
            tools(&mut f, "words-plain-end");
        }
    }
    f.i.hover = false;
    f.i.show(Tab::Music);
    f.shot("words-door");
    // в покое
    tell(&mut f, "ok", json!(list));
    f.i.keep.insert("words.rest".into(), json!(true));
    f.i.hover(false);
    f.i.shut();
    for (what, at) in [("rest", 20), ("rest-long", 28), ("rest-dots", 79)] {
        f.tell(song(at));
        f.shot(&format!("words-{what}"));
    }
    Some(f.cut)
}

/// Знакомство: все шаги, и как выбор модулей отвечает на курсор.
fn meets(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    f.i.jot_away();
    f.i.show(Tab::Meet);
    for n in 0..super::meet::STEPS {
        f.shot(&format!("meet-{n}"));
        if n == 2 {
            f.i.meet_click(Key(Part::Meet, "part", 5));
            f.shot("meet-2-on");
        }
        f.i.meet_click(Key(Part::Meet, "next", 0));
    }
    Some(f.cut)
}

/// Настройки: длинные страницы сверху и снизу, поиск, док и отчёты.
fn knobs(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    // просроченное напоминание закрыло бы страницу
    f.i.jot_away();
    f.tell(json!({"t": "share", "can": true, "code": "AB12-CD34"}));
    for (k, v) in [("bar", json!("dock")), ("share", json!(true)), ("rest", json!("drop"))] {
        f.i.keep.insert(k.into(), v);
    }
    for t in [Tab::Settings, Tab::Look, Tab::Dock, Tab::Mods, Tab::Report] {
        f.i.show(t);
        f.run();
        let k = Key(if t == Tab::Mods { Part::Mods } else { Part::Options }, "list", 0);
        for n in 0..2 {
            f.shot(&format!("knobs-{}-{n}", format!("{t:?}").to_lowercase()));
            f.i.scrolled(k, -3000.0);
        }
    }
    for (n, q) in ["размер", "size", "док", "погода", "weather", "zzzz"].into_iter().enumerate() {
        f.i.show(Tab::Settings);
        f.i.knobs_slid(0.0, true);
        f.i.knobs_key(VK_A, true, false);
        q.encode_utf16().for_each(|c| f.i.knobs_letter(c));
        f.shot(&format!("knobs-find-{n}"));
    }
    Some(f.cut)
}

/// Settings and real native frames for the three capsule widths (with a timer/music).
fn capsule_width(name: &'static str) -> Option<Vec<String>> {
    let mut f = Film::new(name, json!({"pet":true,"pet.id":"cat"}))?;
    f.tell(json!({"t":"sys","cpu":62,"ram":34}));
    let tap = |f: &mut Film,n| f.i.options_click(Key(Part::Options,"rest.width",n));
    for n in 0..3 {
        tap(&mut f,n);
        f.shot(&format!("width-{n}"));
    }
    f.tell(song());
    f.shot("width-music");
    f.tell(json!({"t":"keeps","k":"timer","v":{"total":60000.0,"end":unix()+60000.0}}));
    f.shot("width-timer");
    f.tell(json!({"t":"keeps","k":"timer","v":null}));
    f.tell(json!({"t":"media","title":null}));
    // Find the actual settings row and open its native section, not a mockup.
    f.i.show(Tab::Settings);
    f.i.knobs_slid(0.0,true);
    "width".encode_utf16().for_each(|c| f.i.knobs_letter(c));
    f.i.knobs_key(windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN,false,false);
    assert_eq!(f.i.tab,Tab::Look);
    f.shot("width-settings");
    Some(f.cut)
}

#[test]
fn capsule_width_fit() {
    fits(capsule_width);
}

/// Fresh, absent, stale and disabled weather, at three DPI scales and both languages.
#[test]
fn idle_extras_fit() {
    fn extras(name: &'static str) -> Option<Vec<String>> {
        let mut cut = Vec::new();
        for (n, scale) in [1.0, 1.5, 2.0].into_iter().enumerate() {
            for (pet, bg) in [(true, 0), (false, 2)] {
                let mut f = Film::new(name, json!({"pet":pet,"sky":{"on":true,"auto":true},"look":{"bg":bg}}))?;
                f.i.spot.scale = scale;
                f.i.p = Some(Paint::off(STAGE, scale)?);
                f.i.fixed = Moment::of("2026-09-30T14:05:00");
                f.i.tick();
                f.i.settle();
                f.tell(forecast());
                assert!(f.i.idle_weather().is_some());
                for width in 0..3 {
                    f.i.rest_width_pick(width);
                    f.shot(&format!("idle-extras-{n}-{pet}-{width}"));
                }
                f.tell(json!({"t":"sky","state":"wait"}));
                assert!(f.i.idle_weather().is_none());
                f.shot(&format!("idle-missing-{n}-{pet}"));
                let mut stale = forecast();
                stale["at"] = json!(unix() - super::sky::STALE - 1000.0);
                f.tell(stale);
                assert!(f.i.idle_weather().is_none());
                f.shot(&format!("idle-stale-{n}-{pet}"));
                f.tell(forecast());
                f.i.keep.insert("sky".into(), json!({"on":false}));
                assert!(f.i.idle_weather().is_none());
                f.shot(&format!("idle-off-{n}-{pet}"));
                if n == 0 && pet {
                    f.i.keep.insert("sky".into(), json!({"on":true,"auto":true}));
                    for (field, bad) in [("at", json!(unix() + 60e3)), ("v", json!(999)), ("code", json!(100))] {
                        let mut invalid = forecast();
                        invalid[field] = bad;
                        f.tell(invalid);
                        assert!(f.i.idle_weather().is_none(), "{field}");
                    }
                    f.tell(forecast());
                    f.tell(song());
                    f.shot("idle-weather-music");
                    f.tell(json!({"t":"media","title":null}));
                    f.tell(json!({"t":"keeps","k":"timer","v":{"total":60000.0,"end":unix()+60000.0}}));
                    f.shot("idle-weather-timer");
                    f.tell(json!({"t":"keeps","k":"timer","v":null}));
                    f.i.rest_pick(1);
                    f.shot("idle-weather-drop");
                    f.i.rest_pick(2);
                    f.shot("idle-weather-pet");
                    f.i.rest_pick(3);
                    f.shot("idle-weather-hidden");
                }
                cut.extend(f.cut);
            }
        }
        Some(cut)
    }
    fits(extras);
}

/// Темы: карточки, примерка, своё имя, вечером другая.
fn themes(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    f.i.jot_away();
    let tap = |f: &mut Film, key: &'static str, n: usize| f.i.options_click(Key(Part::Options, key, n));
    f.i.show(Tab::Look);
    f.i.show(Tab::Sets);
    f.shot("sets");
    // надеты по очереди: видно, как на островке смотрится каждая
    for n in 0..11 {
        tap(&mut f, "set", n);
        f.i.ui.over = Some(Key(Part::Options, "set", n));
        f.shot(&format!("sets-{n}"));
    }
    // играет песня с красной обложкой: «В такт музыке» берёт её цвет
    f.i.wall_dress(0xd23a2cff);
    f.shot("sets-cover");
    tap(&mut f, "set", 2);
    for (k, n) in [("bg", 2), ("acc", 4), ("round", 1)] {
        tap(&mut f, k, n);
    }
    tap(&mut f, "set.new", 0);
    tap(&mut f, "tone", 1);
    tap(&mut f, "set.new", 0);
    tap(&mut f, "wall", 0);
    f.shot("sets-own");
    tap(&mut f, "set.bin", 11);
    f.i.scrolled(Key(Part::Options, "list", 0), -260.0);
    f.shot("sets-gone");
    tap(&mut f, "set.name", 12);
    f.shot("sets-name");
    tap(&mut f, "dusk", 0);
    f.i.scrolled(Key(Part::Options, "list", 0), -3000.0);
    f.shot("sets-dusk");
    f.i.show(Tab::Start);
    f.shot("sets-start");
    for (n, q) in ["тема", "theme", "ночной"].into_iter().enumerate() {
        f.i.launch_key(VK_A, true, false);
        q.encode_utf16().for_each(|c| f.i.launch_letter(c));
        f.shot(&format!("sets-find-{n}"));
    }
    Some(f.cut)
}

/// Плашки: каждая на своём островке, чтобы прежняя не мешала.
/// Погода, при которой через полчаса что-то начнётся.
fn falls(code: u32) -> Value {
    let from = unix() + 1800e3;
    let mm = [0.0, 0.0, 0.2, 0.6, 1.4, 2.2, 0.9, 0.3, if code == 73 { 0.3 } else { 0.0 }, 0.0];
    let wet: Vec<Value> = mm.iter().enumerate().map(|(n, mm)| json!([from + (n as f64 - 2.0) * 900e3, mm, code])).collect();
    json!({"t": "sky", "state": "ok", "v": 9, "feel": 7, "code": 3, "day": true, "wind": 4, "at": unix(), "hours": [], "days": [], "wet": wet})
}

fn pops(name: &'static str) -> Option<Vec<String>> {
    let pops = [
        ("volume", json!({"t": "vol", "v": 0.3, "pop": true})),
        ("note", json!({"t": "note", "app": "Mail", "title": "Anna", "text": "Hi"})),
        ("device", json!({"t": "device", "name": "WH", "kind": "headphones", "on": true})),
        ("update", json!({"t": "update", "state": "found", "v": "9.9.9"})),
        ("update-self", json!({"t": "update", "state": "self"})),
        ("update-busy", json!({"t": "update", "state": "busy"})),
        ("update-forged", json!({"t": "update", "state": "forged"})),
        ("update-failed", json!({"t": "update", "state": "failed"})),
        ("share", json!({"t": "share", "ask": true})),
        ("share-more", json!({"t": "share", "ask": true, "more": true})),
        ("game", json!({"t": "game", "name": "Snake", "secs": 7300, "hot": 71, "missed": 3})),
        ("style", json!({"t": "style", "bad": true})),
        ("load", json!({"t": "event", "id": "a", "kind": "load", "state": "on", "name": "Snow.zip", "size": 124e6, "speed": 8e6})),
        ("loaded", json!({"t": "event", "id": "a", "kind": "load", "state": "done", "name": "Snow.zip", "path": "C:\\Snow.zip", "size": 124e6})),
        ("call", json!({"t": "event", "id": "call", "kind": "call", "state": "on", "name": "Discord"})),
        ("shot", json!({"t": "shot", "id": 1, "w": 1920, "h": 1080, "path": null, "read": true})),
        ("song", song()),
        ("rain", falls(61)),
        ("ice", falls(66)),
        ("snow", falls(73)),
        ("storm", falls(95)),
    ];
    let mut cut = Vec::new();
    for (what, v) in pops {
        let mut f = Film::new(name, json!({"shot": true, "pet.id": "cat", "sky": {"on": true, "auto": true}}))?;
        f.tell(json!({"t": "sys", "cpu": 30, "ram": 50, "batt": 80, "ac": true}));
        f.run();
        f.tell(v);
        f.shot(&format!("pop-{what}"));
        f.i.hover(true);
        f.shot(&format!("pop-{what}-near"));
        cut.append(&mut f.cut);
    }
    Some(cut)
}

/// Страница виджетов: какие уже на столе, правка, места нет, светлые.
fn widgets(name: &'static str) -> Option<Vec<String>> {
    let mut f = rich(name)?;
    f.i.jot_away();
    f.i.keep.insert("wid".into(), json!(true));
    let slot = |id: u32, kind: &str| json!({"id": id, "kind": kind, "size": 0, "x": 20, "y": 20});
    f.tell(json!({"t": "cards", "list": [slot(1, "clock"), slot(2, "clock"), slot(3, "tune"), slot(4, "cells")]}));
    f.i.show(Tab::Wid);
    f.shot("wid-page");
    f.i.ui.over = Some(Key(Part::Wid, "add", 2));
    f.shot("wid-on");
    f.tell(json!({"t": "cards", "edit": true, "full": true}));
    f.i.ui.over = Some(Key(Part::Wid, "edit", 0));
    f.shot("wid-edit");
    f.i.keep.insert("wid.skin".into(), json!(1));
    f.i.ui.over = None;
    f.shot("wid-light");
    f.tell(json!({"t": "cards", "edit": false, "list": [slot(1, "clock"), slot(2, "month"), slot(3, "focus"), slot(4, "cells"), slot(5, "pc")]}));
    f.i.now += 4.0;
    f.shot("wid-presets-complete");
    Some(f.cut)
}

/// Один и тот же набор на обоих языках.
fn fits(all: fn(&'static str) -> Option<Vec<String>>) {
    crate::paint::judge(all("ru"), lang::english(|| all("en")));
}

#[test]
fn lyrics_fit() {
    fits(lyrics);
}

#[test]
fn themes_fit() {
    fits(themes);
}

#[test]
fn pages_fit() {
    fits(pages);
}

#[test]
fn widgets_fit() {
    fits(widgets);
}

#[test]
fn moods_fit() {
    fits(moods);
}

#[test]
fn meets_fit() {
    fits(meets);
}

#[test]
fn knobs_fit() {
    fits(knobs);
}

#[test]
fn pops_fit() {
    fits(pops);
}

/// Курсор быстро ведут по строкам: насколько в среднем светится кнопка под ним и сколько светят те, что уже позади.
fn sweep(f: &mut Film, frames: usize) -> (f32, f32, Vec<f32>) {
    let (mut under, mut behind, mut all) = (0.0, 0.0, Vec::new());
    for n in 0..frames {
        f.i.now += 1.0 / 240.0;
        let down = (n as f32 * 2.5) % 400.0;
        f.i.moved(-60.0, 60.0 + if down > 200.0 { 400.0 - down } else { down });
        let from = std::time::Instant::now();
        let busy = f.i.step(1.0 / 240.0);
        f.i.frame(busy).expect("кадр");
        all.push(from.elapsed().as_secs_f32() * 1000.0);
        let (now, rest) = f.i.ui.glows();
        (under, behind) = (under + now, behind + rest);
    }
    (under / frames as f32, behind / frames as f32, all)
}

/// Сколько стоит кадр каждой страницы, пока курсор ведут по ней. Печатает таблицу: смотреть глазами, `--nocapture`.
#[test]
#[ignore = "замер"]
fn pages_cost() {
    let Some(mut f) = rich("cost") else { return };
    f.i.spot.scale = 1.0;
    f.i.p = Paint::off(STAGE, 1.0);
    for t in TABS {
        f.i.show(t);
        // открытие страницы: в первых кадрах готовятся её картинки и надписи
        let (_, _, open) = sweep(&mut f, 120);
        let (at, first) = open.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
        println!("{:<9} открывается: худший кадр {first:.1} мс, по счёту {at}", format!("{t:?}"));
        f.run();
        sweep(&mut f, 60);
        let (under, behind, mut all) = sweep(&mut f, 480);
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        all.sort_by(f32::total_cmp);
        println!("{:<9} кадр {mean:.2} мс, 99 % до {:.2}, худший {:.1}; под курсором {:.0} %, позади {:.0} %", format!("{t:?}"), all[all.len() * 99 / 100], all[all.len() - 1], under * 100.0, behind * 100.0);
    }
}

#[test]
fn own_card_fits() {
    fits(own_card);
}

/// Экран 240 Гц, всё доехало, `secs` секунд покоя: сколько кадров в секунду островок рисует. Время тут своё, а кадры
/// настоящие: часть движений начинает сам рисунок. `tell`: что приходит островку тридцать раз в секунду.
fn rest(f: &mut Film, secs: f64, tell: Option<fn(u32) -> Value>) -> f64 {
    let i = &mut f.i;
    (i.easy, i.eyes, i.calm) = (2, 4, 4);
    let (from, mut frames, mut told) = (i.now, 0, 0);
    let (mut second, mut beat) = (i.now, i.now);
    i.live = true;
    while i.now < from + secs {
        if i.now >= second {
            second += 1.0;
            i.heard(&json!({"t": "sys", "cpu": 30 + second as i64 % 3, "ram": 50, "batt": 80, "ac": true}));
        }
        if let Some(t) = tell.filter(|_| i.now >= beat) {
            (beat, told) = (beat + 1.0 / 30.0, told + 1);
            i.heard(&t(told));
        }
        i.overdue();
        if !std::mem::take(&mut i.live) {
            let next = i.due.iter().map(|d| d.1).fold(second, f64::min).min(if tell.is_some() { beat } else { second });
            i.now = next.max(i.now + 0.001);
            continue;
        }
        let busy = i.step((i.now - i.last).clamp(0.004, 0.05) as f32);
        i.last = i.now;
        i.live |= busy;
        i.frame(busy).expect("кадр");
        frames += 1;
        i.now += i.p.as_ref().unwrap().pace as f64 / 240.0;
    }
    frames as f64 / secs
}

/// В покое кадры стоит рисовать только ради того, что и правда движется, а показаниям и украшениям хватает
/// шестидесяти в секунду и на быстром экране. Питомец моргает когда вздумает, поэтому здесь его нет.
#[test]
fn rests() {
    let level = |n: u32| json!({"t": "lvl", "v": 300 + n * 37 % 200});
    let quiet = |_: u32| json!({"t": "lvl", "v": 0});
    let mixer = |n: u32| json!({"t": "mixer", "lvl": [20 + n * 7 % 60, 0]});
    let open = |f: &mut Film, t: Tab| {
        f.i.hover(true);
        f.i.show(t);
    };
    type Set = fn(&mut Film, &dyn Fn(&mut Film, Tab));
    let all: [(&str, f64, Option<fn(u32) -> Value>, Set); 15] = [
        ("покой", 1.0, None, |_, _| {}),
        ("песня", 31.0, Some(level), |f, _| f.tell(song())),
        ("тихая песня", 1.0, Some(quiet), |f, _| f.tell(song())),
        ("слова на паузе", 2.0, Some(quiet), |f, open| {
            open(f, Tab::Words);
            let mut s = song();
            s["playing"] = json!(false);
            f.tell(s);
        }),
        ("загрузка", 61.0, None, |f, _| f.tell(json!({"t": "event", "id": "a", "kind": "load", "state": "on", "name": "Snow.zip", "size": 124e6, "speed": 8e6}))),
        ("обзор", 61.0, None, |f, open| open(f, Tab::Home)),
        ("кружки", 61.0, None, |f, open| open(f, Tab::Rings)),
        ("настройки", 2.0, None, |f, open| open(f, Tab::Settings)),
        ("уведомления", 2.0, None, |f, open| open(f, Tab::Notes)),
        ("вид", 2.0, None, |f, open| open(f, Tab::Look)),
        ("погода", 61.0, None, |f, open| open(f, Tab::Sky)),
        ("громкость", 61.0, Some(mixer), |f, open| {
            open(f, Tab::Loud);
            f.tell(json!({"t": "mixer", "list": [{"id": "a", "name": "Paint", "v": 80, "on": true}, {"id": "b", "name": "Word", "v": 50, "on": false}]}));
        }),
        ("файл над островком", 61.0, None, |f, _| {
            f.i.near = true;
            f.i.go();
        }),
        ("обновляемся", 61.0, None, |f, _| f.tell(json!({"t": "update", "state": "self"}))),
        ("вопрос", 61.0, None, |f, _| f.tell(json!({"t": "update", "state": "found", "v": "9.9.9"}))),
    ];
    let mut over = Vec::new();
    for (what, most, tell, set) in all {
        let Some(mut f) = rich("ru") else { return };
        f.i.jot_away();
        f.tell(json!({"t": "keeps", "k": "pet", "v": false}));
        // точек поменьше: считаем кадры, а не смотрим на них
        (f.i.p, f.i.spot.scale) = (Paint::off(STAGE, 0.25), 0.25);
        f.i.hover(false);
        f.i.shut();
        f.run();
        set(&mut f, &open);
        for _ in 0..3 {
            f.run();
        }
        let n = rest(&mut f, 3.0, tell);
        println!("{what}: {n:.1} кадров в секунду, {:?}", f.i.scene);
        over.extend((n > most).then(|| format!("{what}: {n:.1} вместо {most}")));
    }
    assert!(over.is_empty(), "лишние кадры: {over:?}");
}

/// Игра на весь экран: островок ждёт, не вернутся ли, и отдаёт видеопамять. Вернулись: рисует то же, что и прежде.
#[test]
fn folds() {
    let Some(mut f) = rich("ru") else { return };
    f.i.jot_away();
    f.tell(json!({"t": "keeps", "k": "pet", "v": false}));
    f.i.shut();
    f.run();
    let shot = |i: &mut Isle| {
        i.frame(false).expect("кадр");
        i.p.as_ref().unwrap().dots()
    };
    let was = shot(&mut f.i);
    let spot = f.i.spot;
    let game = |i: &mut Isle, on: bool| i.place(Spot { covered: on, ..spot });
    let pass = |i: &mut Isle, secs: f64| {
        i.now += secs;
        i.overdue();
    };
    let folded = |i: &Isle| i.p.as_ref().unwrap().folded();
    // мелькнула и ушла
    game(&mut f.i, true);
    pass(&mut f.i, 5.0);
    game(&mut f.i, false);
    pass(&mut f.i, 60.0);
    assert!(!folded(&f.i));
    game(&mut f.i, true);
    pass(&mut f.i, 19.0);
    assert!(!folded(&f.i));
    pass(&mut f.i, 2.0);
    assert!(folded(&f.i), "двадцать секунд за игрой");
    // пока свёрнут, жизнь идёт: приходят песни и показания
    f.tell(song());
    f.tell(json!({"t": "media", "title": null}));
    f.run();
    assert!(folded(&f.i));
    game(&mut f.i, false);
    let (size, k) = (f.i.size(), f.i.spot.scale);
    f.i.p.as_mut().unwrap().resize(size, k).unwrap();
    f.run();
    assert_eq!(shot(&mut f.i).len(), was.len());
}

/// Actual native island page and compact capsule, both languages, with a synthetic profile.
#[test]
fn capybara_fits() {
    let check = |name| -> Option<Vec<String>> {
        let mut f = Film::new(name, json!({"pet": true, "pet.id": "capybara", "pet.wear": "none"}))?;
        f.shot("compact");
        f.i.show(Tab::Pet);
        f.run();
        // The real page amortizes portrait generation over several frames.
        for _ in 0..24 {
            f.i.frame(true).expect("native pet tile frame");
        }
        let p = f.i.p.as_ref().unwrap();
        assert!((0..11).all(|n| p.sketched(("kind", n))));
        assert!((0..6).all(|n| p.sketched(("wear", n))));
        f.shot("yard");
        assert_eq!(f.i.pet.id, "capybara");
        f.i.yard_click(Key(Part::Yard, "wear", 5));
        f.shot("glasses");
        assert_eq!(f.i.pet.wear, "glasses");
        f.i.yard_click(Key(Part::Yard, "kind", 1));
        assert_eq!(f.i.pet.id, "cat");
        f.i.yard_click(Key(Part::Yard, "kind", 10));
        f.shot("selected");
        assert_eq!(f.i.pet.id, "capybara");
        Some(f.cut)
    };
    let ru = check("capybara-ru");
    let en = lang::english(|| check("capybara-en"));
    crate::paint::judge(ru, en);
}

/// Plain timer: adding time whilst running, paused and at the cap.
#[test]
fn timer_extension_fits() {
    fn timer(name: &'static str) -> Option<Vec<String>> {
        let mut f = rich(name)?;
        f.i.jot_away();
        f.i.show(Tab::Timer);
        f.shot("timer-extension-ready");
        f.i.start(300, "");
        f.shot("timer-extension-running");
        f.i.clicked(Key(Part::Home, "extend", 1));
        f.i.clicked(Key(Part::Home, "pause", 0));
        f.i.clicked(Key(Part::Home, "extend", 0));
        f.shot("timer-extension-paused");
        let total = 599.0 * 60_000.0;
        f.i.count_from(Timer { total, end: unix() + total, paused: Some(total), lap: focus::Lap::Plain });
        f.shot("timer-extension-near-cap");
        f.i.clicked(Key(Part::Home, "extend", 0));
        f.shot("timer-extension-cap");
        Some(f.cut)
    }
    fits(timer);
}

/// Plain timer completion: three actions, exact duration and the previous compact fallback.
#[test]
fn timer_repeat_fits() {
    fn repeat(name: &'static str) -> Option<Vec<String>> {
        let mut f = rich(name)?;
        f.i.jot_away();
        f.i.keep.insert("sound".into(), json!(false));
        f.i.show(Tab::Timer);
        f.i.start(1500, t!("Чай", "Tea"));
        f.i.clicked(Key(Part::Home, "extend", 1));
        f.i.set_timer(Some(Timer { end: unix() - 1.0, ..f.i.timer.unwrap() }));
        assert_eq!((f.i.w.to, f.i.tall.to), (350.0, 96.0));
        f.shot("timer-repeat-completed");
        let completed = f.i.timer_done_key();
        f.i.clicked(Key(Part::Home, "repeat", completed));
        f.shot("timer-repeat-running");
        f.i.start(36_000, "");
        f.i.set_timer(Some(Timer { end: unix() - 1.0, ..f.i.timer.unwrap() }));
        f.shot("timer-repeat-long");
        let completed = f.i.timer_done_key();
        f.i.clicked(Key(Part::Home, "ok", completed));
        f.i.rang(None);
        assert_eq!((f.i.w.to, f.i.tall.to), (350.0, 72.0));
        f.shot("timer-repeat-fallback");
        Some(f.cut)
    }
    fits(repeat);
}

/// Секундомер: вход, старт, отметки и длинные значения.
#[test]
fn stopwatch_fits() {
    fn watch(name: &'static str) -> Option<Vec<String>> {
        let mut f = rich(name)?;
        f.i.jot_away();
        f.i.show(Tab::Timer);
        f.shot("entry");
        f.i.clicked(Key(Part::Home, "watch-open", 0));
        f.shot("ready");
        f.i.stopwatch.fixture(83_400, true, &[12_300, 62_800]);
        f.i.stopwatch_scene();
        f.shot("running");
        f.i.stopwatch.fixture(3_661_900, false, &[10_000, 61_200, 80_300, 101_400, 150_000, 180_000, 600_000, 900_000, 3_600_000, 3_661_900]);
        f.i.stopwatch_scene();
        f.shot("full");
        f.i.clicked(Key(Part::Home, "watch-view-lap", 0));
        f.shot("lap-times");
        f.i.stopwatch.fixture(u64::MAX, false, &[u64::MAX]);
        f.shot("long");
        Some(f.cut)
    }
    fits(watch);
}

/// История выпусков: вход, свежая версия, список и прокрутка самой длинной записи.
#[test]
fn history_pages() {
    fn history(name: &'static str) -> Option<Vec<String>> {
        let mut f = rich(name)?;
        f.i.jot_away();
        f.i.show(Tab::Report);
        f.shot("history-entry");
        f.i.clicked(Key(Part::Options, "to", Tab::History as usize));
        f.shot("history-current");
        f.i.clicked(Key(Part::History, "all", 0));
        f.shot("history-all");
        f.i.scrolled(Key(Part::History, "list", 0), -9000.0);
        f.shot("history-list-end");
        f.i.clicked(Key(Part::History, "row", super::history::longest_release()));
        f.shot("history-older");
        f.i.scrolled(Key(Part::History, "body", 0), -9000.0);
        f.shot("history-older-end");
        Some(f.cut)
    }
    fits(history);
}
