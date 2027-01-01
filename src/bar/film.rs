//! Снимки дока на обоих языках: всё ли поместилось, см. `isle/film.rs`.

use super::*;
use crate::lang;

fn all(tongue: &str) -> Option<Vec<String>> {
    let mut cut = Vec::new();
    let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 1.5, covered: false };
    let mut v = View::new(HWND::default(), spot, json!({"t": "keep", "pins": ["a", "b"], "look": {}, "dock": {"tools": true}, "tint": null}), Box::new(|_| {}), true);
    let k = v.unit();
    let px = v.size();
    v.p = Some(Paint::off((px.0 as f32 / k, px.1 as f32 / k), k)?);
    v.fixed = Moment::of("2026-12-25T14:05:00");
    v.heard(json!({"t": "names", "map": {"a": "Paint", "b": "Word"}}));
    v.heard(json!({"t": "run", "list": [{"h": 1, "title": "Picture", "key": "a", "name": "Paint"}, {"h": 2, "title": "Other", "key": "a", "name": "Paint"}], "alive": ["a"], "tray": [], "front": 1, "lang": "EN"}));
    v.heard(json!({"t": "vol", "v": 40, "mute": false}));
    v.heard(json!({"t": "bright", "v": 70}));
    v.heard(json!({"t": "quick", "wifi": true, "wlan": true, "net": "Home", "bt": true, "wire": {"on": true, "speed": 1000}, "outs": [{"id": "x", "name": "WH", "kind": "phones", "on": true}]}));
    v.heard(json!({"t": "nets", "list": [{"name": "Home", "profile": "Home", "signal": 80, "on": true}]}));
    let mut take = |v: &mut View, what: &str| {
        (v.up, v.slide) = (true, Glide::at(1.0));
        for _ in 0..40 {
            v.step(Instant::now(), 0.05);
        }
        v.p.as_mut().unwrap().cut.clear();
        v.draw(Instant::now()).expect("кадр");
        let p = v.p.as_ref().unwrap();
        let name = format!("{tongue}-dock-{what}");
        cut.extend(p.cut.iter().map(|(t, (need, have))| format!("{name}: «{t}» нужно {need}, есть {have}")));
        p.dump(&name);
    };
    take(&mut v, "bar");
    for (what, pop, key) in [("menu-app", Pop::Menu, "a"), ("menu-own", Pop::Menu, SELF), ("quick", Pop::Quick, "#quick"), ("tray", Pop::Tray, "#tray"), ("cal", Pop::Cal, "#clock"), ("peek", Pop::Peek, "a")] {
        v.shut();
        take(&mut v, "skip");
        v.pop(pop, Some(key));
        take(&mut v, what);
    }
    v.shut();
    let win = |h, key, min| json!({"h": h, "title": key, "key": key, "name": key, "min": min});
    v.heard(json!({"t":"run","list":[win(1,"a",false),win(2,"a",true),win(3,"a",false),win(4,"a",false),win(5,"a",false)],"alive":["a"],"tray":[],"front":1,"lang":"EN"}));
    v.pop(Pop::Menu, Some("a"));
    take(&mut v, "menu-minimize-app");
    v.shut();
    v.heard(json!({"t":"run","list":[win(1,"a",true),win(2,"a",true)],"alive":["a"],"tray":[],"front":0,"lang":"EN"}));
    v.pop(Pop::Menu, Some("a"));
    take(&mut v, "menu-all-minimized");
    Some(cut)
}

#[test]
fn dock_fits() {
    crate::paint::judge(all("ru"), lang::english(|| all("en")));
}

#[test]
fn minimize_menu_scopes_current_windows_and_keeps_pins_groups() {
    use std::sync::{Arc, Mutex};
    let sent: Arc<Mutex<Vec<Value>>> = Default::default();
    let got = sent.clone();
    let spot = Spot { x: 0, y: 0, w: 1280, h: 800, scale: 1.0, covered: false };
    let mut v = View::new(HWND::default(), spot, json!({"t":"keep","pins":["a","b","c","d"],"look":{},"dock":{},"tint":null}), Box::new(move |v| got.lock().unwrap().push(v)), true);
    v.heard(json!({"t":"names","map":{"a":"Paint","b":"Word","c":"Notes","d":"Mail"}}));
    let win = |h, key, min| json!({"h":h,"title":key,"key":key,"name":key,"min":min});
    v.heard(json!({"t":"run","list":[win(1,"a",false),win(2,"a",false),win(3,"b",false),win(4,"c",true)],"alive":["a","b","c"],"tray":[],"front":1,"lang":"EN"}));
    let has = |rows: &[Row]| rows.iter().any(|r| matches!(r.deed, Deed::Minimize));
    assert!(has(&v.menu("a")) && has(&v.menu("b")));
    assert!(!has(&v.menu("c")) && !has(&v.menu("d")));
    // Open a menu for A, then its windows change while the menu stays open.
    v.near = Some(0.0);
    v.groups.insert("+group".into(), vec!["a".into()]);
    v.rows = v.menu("a");
    let n = v.rows.iter().position(|r| matches!(r.deed, Deed::Minimize)).unwrap();
    let pins = v.pins.clone();
    let groups = v.groups.clone();
    v.run[1].small = true;
    v.run.push(Win { h: 6, title: "New".into(), key: "a".into(), name: "Paint".into(), small: false });
    sent.lock().unwrap().clear();
    v.chose(n);
    let packets = std::mem::take(&mut *sent.lock().unwrap());
    assert_eq!(packets.iter().filter(|v| v["do"] == "min-app").cloned().collect::<Vec<_>>(), [json!({"t":"dock","do":"min-app","id":"a","list":[1,6]})]);
    assert!(!packets.iter().any(|v| ["close","show","min","quit"].contains(&v["do"].as_str().unwrap_or(""))));
    assert_eq!((v.pins.clone(), v.groups.clone()), (pins, groups));
    // A formerly available row must do nothing if all windows got minimized since.
    v.rows = v.menu("a");
    let n = v.rows.iter().position(|r| matches!(r.deed, Deed::Minimize)).unwrap();
    v.run.iter_mut().filter(|w| w.key == "a").for_each(|w| w.small = true);
    sent.lock().unwrap().clear();
    v.chose(n);
    assert!(!sent.lock().unwrap().iter().any(|v| v["do"] == "min-app"));
    assert!(!has(&v.menu("a")));
}

/// Впереди, открыто, свёрнуто и работает без окон: отметки под значками разные, а закрыть целиком можно то, что иначе не закрыть.
#[test]
fn marks() {
    for (n, scale) in [(0, 1.0), (1, 1.0), (2, 1.5)] {
        let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale, covered: false };
        let mut v = View::new(HWND::default(), spot, json!({"t": "keep", "pins": ["a", "b", "c", "d", "e", "f"], "look": {}, "dock": {"tools": true, "size": n}, "tint": null}), Box::new(|_| {}), true);
        let (k, px) = (v.unit(), v.size());
        v.p = Paint::off((px.0 as f32 / k, px.1 as f32 / k), k);
        v.fixed = Moment::of("2026-12-25T14:05:00");
        v.heard(json!({"t": "names", "map": {"a": "Paint", "b": "Word", "c": "Notes", "d": "Steam", "e": "Mail", "f": "Chat"}}));
        let win = |h: i64, key: &str, min: bool| json!({"h": h, "title": key, "key": key, "name": key, "min": min});
        v.heard(json!({"t": "run", "list": [win(1, "a", false), win(2, "b", false), win(3, "c", true), win(4, "b", true)], "alive": ["a", "b", "c", "d"], "ours": ["a", "b", "c", "d", "f"], "tray": [{"id": 7, "key": "c", "name": "Notes"}, {"id": 8, "key": "f", "name": "Chat"}], "front": 1, "lang": "EN"}));
        let long = |v: &View, k: &str| v.item(k).map(|i| (i.long(), i.back, i.run)).unwrap();
        assert_eq!([long(&v, "a"), long(&v, "b"), long(&v, "c"), long(&v, "d"), long(&v, "e")], [(AHEAD, false, true), (OPEN, false, true), (SMALL, false, true), (SMALL, true, false), (SMALL, false, false)]);
        assert_eq!(long(&v, "f"), (SMALL, true, false), "программа из магазина: работает, и видно это только по значку у часов");
        let quit = |v: &mut View, k: &str| v.menu(k).iter().any(|r| matches!(r.deed, Deed::Quit));
        assert_eq!(["a", "b", "c", "d", "e", "f"].map(|k| quit(&mut v, k)), [false, false, true, true, false, true], "крестика хватает; прячется у часов; без окон; не запущена; только у часов");
        // щелчок: свернуть переднее, показать остальные
        assert_eq!(["a", "b", "c", "d"].map(|k| v.aimed(k)), [Some((1, true)), Some((2, false)), Some((3, false)), None]);
        (v.up, v.slide) = (true, Glide::at(1.0));
        for _ in 0..40 {
            v.step(Instant::now(), 0.05);
        }
        if v.p.is_some() {
            v.draw(Instant::now()).expect("кадр");
            v.p.as_ref().unwrap().dump(&format!("dock-marks-{n}"));
        }
    }
}


// Native Dock rendering: five window states, three standard sizes and two DPI scales.
#[test]
fn contrast_window_markers_native() {
    for (n, scale) in [(0, 1.0), (1, 1.0), (2, 1.5)] {
        let spot = Spot { x: 0, y: 0, w: 1280, h: 800, scale, covered: false };
        let draw = |contrast: Option<bool>| {
            let mut dock = json!({"tools": true, "size": n, "snow": false, "grow": 0, "stacks": []});
            if let Some(on) = contrast { dock["contrast-marks"] = json!(on); }
            let mut v = View::new(HWND::default(), spot, json!({"t":"keep", "pins":["a","b","c","d","e"], "look":{}, "dock":dock, "tint":null}), Box::new(|_| {}), true);
            assert_eq!(v.contrast_marks, contrast == Some(true));
            let (k, px) = (v.unit(), v.size());
            // Mirror seat() sizing without ever touching a real HWND.
            (v.w, v.tall) = (px.0 as f32 / k, px.1 as f32 / k);
            v.p = Some(Paint::off((px.0 as f32 / k, px.1 as f32 / k), k).expect("native Dock renderer"));
            v.fixed = Moment::of("2026-12-25T14:05:00");
            v.heard(json!({"t":"names", "map":{"a":"Active", "b":"Visible", "c":"Minimized", "d":"Background", "e":"Pinned"}}));
            let win = |h, key, min| json!({"h":h, "title":key, "key":key, "name":key, "min":min});
            v.heard(json!({"t":"run", "list":[win(1,"a",false),win(2,"b",false),win(3,"c",true)], "alive":["a","b","c","d"], "ours":["a","b","c","d"], "tray":[], "front":1, "lang":"EN"}));
            (v.up, v.slide) = (true, Glide::at(1.0));
            let now = Instant::now();
            for _ in 0..40 { v.step(now, 0.05); }
            let states = ["a","b","c","d","e"].map(|key| {
                let i = v.item(key).unwrap();
                (i.long(), i.back, i.run, i.dot.x > 0.99)
            });
            assert_eq!(states, [(AHEAD,false,true,true),(OPEN,false,true,true),(SMALL,false,true,true),(SMALL,true,false,true),(SMALL,false,false,false)]);
            v.draw(now).expect("draw native Dock indicators");
            let pos = ["a","b","c","d","e"].map(|key| (v.item(key).unwrap().x * k).round() as usize);
            let p = v.p.as_ref().unwrap();
            let name = match contrast { None => "legacy", Some(false) => "off", Some(true) => "contrast" };
            p.dump(&format!("dock-markers-{n}-{name}"));
            (p.dots(), pos, (v.w * k) as usize, (v.tall * k) as usize, k)
        };
        let (legacy, pos, width, tall, k) = draw(None);
        let (off, off_pos, _, _, _) = draw(Some(false));
        let (on, on_pos, _, _, _) = draw(Some(true));
        assert_eq!(pos, off_pos);
        assert_eq!(pos, on_pos);
        assert_eq!(legacy, off, "explicit off is pixel identical to old profiles");
        // Compare only pixels around the actual five markers. The pinned app is
        // never given a mark, and the icon/animation geometry above is unchanged.
        let top = tall.saturating_sub((21.0 * k).ceil() as usize);
        let bottom = tall.saturating_sub((6.0 * k).floor() as usize);
        let half = (19.0 * k).ceil() as usize;
        let delta = |x: usize| (top..bottom).map(|row| {
            let range = row * width + x - half..row * width + x + half;
            legacy[range.clone()].iter().zip(&on[range]).filter(|(a,b)| a != b).count()
        }).sum::<usize>();
        for x in &pos[..4] { assert!(delta(*x) > 0, "visible marker must change"); }
        assert_eq!(delta(pos[4]), 0, "stopped pinned app has no mark");
        assert_eq!(legacy[..top * width], on[..top * width], "icons above the marker band stay pixel identical");
    }
}
/// Значки одним цветом и на стекле: просим их заново, а новые проявляются поверх прежних.
#[test]
fn paints() {
    let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 1.5, covered: false };
    let keep = |dock: Value| json!({"t": "keep", "pins": ["a", "b", "c", "d"], "look": {"acc": 2}, "dock": dock, "tint": null});
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = asked.clone();
    let mut v = View::new(HWND::default(), spot, keep(json!({})), Box::new(move |m: Value| if m["do"] == "icons" { log.lock().unwrap().push(m["tile"].as_u64().unwrap() as u32) }), true);
    v.heard(json!({"t": "names", "map": {"a": "Paint", "b": "Word", "c": "Mail", "d": "Disc"}}));
    v.heard(json!({"t": "run", "list": [], "alive": [], "tray": [], "front": 0, "lang": "EN"}));
    let own = Dye::Own { night: v.night }.code();
    for dock in [json!({"shape": "even"}), json!({"shape": "even", "paint": "one"}), json!({"shape": "even", "paint": "glass"}), json!({"shape": "own", "paint": "own"})] {
        v.kept(&keep(dock));
    }
    assert_eq!(*asked.lock().unwrap(), [0, own, Dye::One(tint::ACCENTS[2] >> 8).code(), Dye::Glass.code(), 0]);

    let k = v.unit();
    let px = v.size();
    v.p = Paint::off((px.0 as f32 / k, px.1 as f32 / k), k);
    if v.p.is_none() {
        return;
    }
    // знак на круге, знак на квадрате, рисунок без подложки, пёстрый круг
    let draw = |f: &dyn Fn(f32, f32) -> Option<[u8; 3]>| (0..256 * 256).flat_map(|n| f((n % 256) as f32 - 127.5, (n / 256) as f32 - 127.5).map_or([0; 4], |c| [c[0], c[1], c[2], 255])).collect::<Vec<u8>>();
    let disc = |x: f32, y: f32| x * x + y * y < 120.0 * 120.0;
    let arts = [
        ("a", draw(&|x, y| if x.abs() + y.abs() < 60.0 { Some([255; 3]) } else { disc(x, y).then_some([220, 150, 40]) })),
        ("b", draw(&|x, y| if x.abs() < 70.0 && y.abs() < 24.0 { Some([250; 3]) } else { (x.abs() < 118.0 && y.abs() < 118.0).then_some([60, 40, 160]) })),
        ("c", draw(&|x, y| (x.abs() < 100.0 && y.abs() < 70.0).then_some(if (x.abs() * 0.7 + y).abs() < 9.0 { [90, 60, 20] } else { [90, 200, 250] }))),
        ("d", draw(&|x, y| disc(x, y).then_some(if disc(x * 2.2, y * 2.2) { [240, 130, 60] } else if x < 0.0 { [60, 60, 220] } else { [80, 190, 60] }))),
    ];
    let feed = |v: &mut View, dye: Option<Dye>| {
        let side = (ICON * v.unit()).round() as u32;
        for (key, px) in &arts {
            let was = v.icons.get(*key).and_then(|i| i.bmp.last().cloned());
            let (seen, pics) = (if was.is_some() { 0.0 } else { 1.0 }, vec![dye.map_or_else(|| shrink(px, 256, side), |d| { let p = plate(px, 256, d); shrink(&p.0, p.1, side) })]);
            v.icons.insert((*key).into(), Icon { was, seen, ..Icon::of(pics) });
        }
    };
    (v.up, v.slide) = (true, Glide::at(1.0));
    v.calm = false;
    for (what, dye) in [("own", Some(Dye::Own { night: true })), ("one", Some(Dye::One(0x6ea8ff))), ("glass", Some(Dye::Glass))] {
        feed(&mut v, dye);
        v.step(Instant::now(), 0.2);
        assert_eq!(v.icons["a"].was.is_some(), what != "own", "{what}: старый ещё виден");
        v.draw(Instant::now()).expect("кадр");
        v.p.as_ref().unwrap().dump(&format!("dock-paint-{what}-mid"));
        for _ in 0..20 {
            v.step(Instant::now(), 0.05);
        }
        assert!(v.icons.values().all(|i| i.was.is_none()));
        v.draw(Instant::now()).expect("кадр");
        v.p.as_ref().unwrap().dump(&format!("dock-paint-{what}"));
    }
}

/// Сменили тему: краски дока перетекают, а не прыгают.
#[test]
fn dyes() {
    let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, covered: false };
    let keep = |bg: u32, acc: u32| json!({"t": "keep", "pins": [], "look": {"bg": bg, "acc": acc}, "dock": {}, "tint": null});
    let mut v = View::new(HWND::default(), spot, keep(0, 0), Box::new(|_| {}), false);
    let paints = |v: &mut View| v.paints().map(|c| *c);
    let was = paints(&mut v);
    v.kept(&keep(3, 3));
    assert_eq!(paints(&mut v), was, "сразу ничего не сменилось");
    let to = v.dye.2;
    v.step(Instant::now(), 0.45);
    let mid = paints(&mut v);
    assert!(mid != was && mid != to && v.live);
    // те же краски ещё раз: едем дальше, а не сначала
    v.kept(&keep(3, 3));
    v.step(Instant::now(), 0.46);
    assert_eq!((paints(&mut v), v.dye.0), (to, 1.0));
    // без анимаций сразу
    v.calm = true;
    v.kept(&keep(0, 0));
    assert_eq!(paints(&mut v), was);
}

/// Док в покое на экране 240 Гц: пока ничего не движется, кадров почти нет, а гуляющему питомцу и бегущей полосе
/// хватает своих шестидесяти и тридцати в секунду. Время тут своё, рисунок настоящий.
#[test]
fn rests() {
    // Часы следуют тому же синтетическому времени, а не настоящей границе минуты.
    // fixed не задаём: он отключил бы также мигание и медленные анимации.
    let clock = Moment::of("2026-12-25T14:05:56").unwrap();
    let _clock = when::test_clock(clock);
    let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 0.5, covered: false };
    let load = crate::band::Sign { load: Some((crate::band::Phase::Busy, 0)), ..Default::default() };
    type Set<'a> = &'a dyn Fn(&mut View);
    let all: [(&str, f32, Set); 5] = [
        ("покой", 1.0, &|_| {}),
        ("курсор на значке", 1.0, &|v| (v.over, v.mouse) = (true, Some(v.item("a").unwrap().x))),
        ("полоса без числа", 36.0, &|v| v.sign(1, load.clone())),
        ("полоса с числом", 1.0, &|v| v.sign(1, crate::band::Sign { load: Some((crate::band::Phase::Going, 300)), ..Default::default() })),
        ("питомец", 64.0, &|v| v.walk_kept(&json!({"walk": true, "id": "cat"}))),
    ];
    let mut over = Vec::new();
    for (what, most, set) in all {
        let mut v = View::new(HWND::default(), spot, json!({"t": "keep", "pins": ["a", "b"], "look": {}, "dock": {"tools": true}, "tint": null}), Box::new(|_| {}), false);
        let (k, px) = (v.unit(), v.size());
        v.p = Paint::off((px.0 as f32 / k, px.1 as f32 / k), k);
        if v.p.is_none() {
            return;
        }
        // под Новый год гирлянда мигает сама
        v.snow.on = false;
        v.heard(json!({"t": "names", "map": {"a": "Paint", "b": "Word"}}));
        v.heard(json!({"t": "run", "list": [{"h": 1, "title": "Picture", "key": "a", "name": "Paint"}], "alive": ["a"], "tray": [], "front": 1, "lang": "EN"}));
        v.up = true;
        let mut now = Instant::now();
        let origin = now;
        let mut turn = |v: &mut View, secs: f32| {
            let (from, mut frames, mut last) = (now, 0, now);
            v.live = true;
            while now < from + Duration::from_secs_f32(secs) {
                let _clock = when::test_clock(clock.advance(now - origin));
                // сама панель пусть не прячется
                (v.later.down, v.up) = (None, true);
                v.due(now);
                if v.soon.take_if(|t| now >= *t).is_some() {
                    v.live = true;
                }
                if !std::mem::take(&mut v.live) {
                    now = v.next().map_or(now + Duration::from_secs(1), |t| t.max(now + Duration::from_millis(1)));
                    last = now - Duration::from_millis(4);
                    continue;
                }
                v.step(now, (now - last).as_secs_f32().min(0.05));
                last = now;
                v.draw(now).expect("кадр");
                // 240 Гц: питомцу положен каждый четвёртый
                v.walk.pace = 4;
                frames += 1;
                now += Duration::from_secs_f64(v.p.as_ref().unwrap().pace as f64 / 240.0);
            }
            frames as f32 / secs
        };
        turn(&mut v, 1.0);
        set(&mut v);
        turn(&mut v, 2.0);
        let n = turn(&mut v, 2.5);
        println!("{what}: {n:.1} кадров в секунду");
        over.extend((n > most).then(|| format!("{what}: {n:.1} вместо {most}")));
    }
    assert!(over.is_empty(), "лишние кадры: {over:?}");
}

/// Игра на весь экран: док отдаёт видеопамять не сразу, а после неё рисует то же, что и прежде. Значок закрытой
/// программы места на видеокарте не занимает.
#[test]
fn folds() {
    let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, covered: false };
    let mut v = View::new(HWND::default(), spot, json!({"t": "keep", "pins": ["a"], "look": {}, "dock": {}, "tint": null}), Box::new(|_| {}), true);
    v.seat();
    let (k, px) = (v.unit(), v.size());
    v.p = Paint::off((px.0 as f32 / k, px.1 as f32 / k), k);
    if v.p.is_none() {
        return;
    }
    v.fixed = Moment::of("2026-10-14T14:05:00");
    v.heard(json!({"t": "names", "map": {"a": "Paint", "b": "Word"}}));
    let run = |v: &mut View, on: bool| v.heard(json!({"t": "run", "list": if on { json!([{"h": 1, "title": "Letter", "key": "b", "name": "Word"}]) } else { json!([]) }, "alive": if on { json!(["b"]) } else { json!([]) }, "tray": [], "front": 1, "lang": "EN"}));
    run(&mut v, true);
    let side = (ICON * k).round() as u32;
    for key in ["a", "b"] {
        v.icons.insert(key.into(), Icon::of(vec![std::sync::Arc::new(([60, 140, 220, 255].repeat((side * side) as usize), side, side))]));
    }
    let shot = |v: &mut View| {
        (v.up, v.slide) = (true, Glide::at(1.0));
        for _ in 0..10 {
            v.step(Instant::now(), 0.05);
        }
        v.draw(Instant::now()).expect("кадр");
        v.p.as_ref().unwrap().dots()
    };
    let was = shot(&mut v);
    let loaded = |v: &View, k: &str| !v.icons[k].bmp.is_empty();
    assert!(loaded(&v, "a") && loaded(&v, "b"));
    let folded = |v: &View| v.p.as_ref().unwrap().folded();
    let now = Instant::now();
    v.place(Spot { covered: true, ..spot });
    v.due(now + Duration::from_secs(15));
    assert!(!folded(&v));
    v.due(now + Duration::from_secs(25));
    assert!(folded(&v) && !loaded(&v, "a") && !loaded(&v, "b"));
    v.place(spot);
    assert!(v.later.fold.is_none());
    v.probe = None;
    v.p.as_mut().unwrap().resize(px, k).unwrap();
    assert!(shot(&mut v) == was, "после игры док другой");
    run(&mut v, false);
    shot(&mut v);
    assert!(loaded(&v, "a") && !loaded(&v, "b") && !v.icons["b"].pics.is_empty());
}

// Regression: the title of a live window can change without changing its HWND.
// Render only against synthetic window messages. No actual DWM thumbnails or windows.
#[test]
fn peek_titles_follow_live_windows_without_rebuilding_thumbnails() {
    let spot = Spot { x: 0, y: 0, w: 1280, h: 800, scale: 1.0, covered: false };
    let mut v = View::new(HWND::default(), spot, json!({"t":"keep", "pins":["a"], "look":{}, "dock":{"snow":false,"stacks":[],"grow":0}, "tint":null}), Box::new(|_| {}), true);
    let (k, px) = (v.unit(), v.size());
    (v.w, v.tall) = (px.0 as f32 / k, px.1 as f32 / k);
    v.p = Some(Paint::off((v.w, v.tall), k).expect("native Dock renderer"));
    v.fixed = Moment::of("2026-12-25T14:05:00");
    v.heard(json!({"t":"names", "map":{"a":"Browser"}}));
    let tell = |v: &mut View, wins: &[(i64, &str)]| {
        let list: Vec<_> = wins.iter().map(|(h,title)| json!({"h":h, "title":title, "key":"a", "name":"Browser", "min":false})).collect();
        v.heard(json!({"t":"run", "list":list, "alive":["a"], "ours":["a"], "tray":[], "front":11, "lang":"EN"}));
    };
    tell(&mut v, &[(11,"Old tab"),(22,"Second window")]);
    (v.up, v.slide) = (true, Glide::at(1.0));
    let now = Instant::now();
    for _ in 0..40 { v.step(now, 0.05); }
    v.pop(Pop::Peek, Some("a"));
    for _ in 0..40 { v.step(now, 0.05); }
    assert_eq!(v.peek.as_deref(), Some("a"));
    assert_eq!(v.shots, [(11,"Old tab".into()),(22,"Second window".into())]);
    // Represent the stage after thumbnail registration, without creating real DWM resources.
    v.thumbs = None;
    v.later.shots = None;
    v.pane_k = 1.0;
    let panes = v.panes();
    let leaf = v.leaf(Pop::Peek);
    let geometry = (leaf.x.x, leaf.w, leaf.h, leaf.k.x);
    assert_eq!(geometry.3, 1.0, "settled preview");
    v.draw(now).expect("old title frame");
    let before = v.p.as_ref().unwrap().dots();
    v.p.as_ref().unwrap().dump("dock-peek-title-before");

    tell(&mut v, &[(11,"New tab"),(22,"Second window")]);
    v.draw(now).expect("new title frame");
    let after = v.p.as_ref().unwrap().dots();
    v.p.as_ref().unwrap().dump("dock-peek-title-after");
    assert_eq!(v.shots, [(11,"New tab".into()),(22,"Second window".into())], "stale caption after existing window changes title");
    assert_eq!(v.peek.as_deref(), Some("a"));
    assert_eq!(v.panes(), panes, "same HWNDs and thumbnail placement");
    assert_eq!(v.pane_k, 1.0, "thumbnail opacity stays settled");
    assert!(v.thumbs.is_none() && v.later.shots.is_none(), "no thumbnail rebuild");
    let leaf = v.leaf(Pop::Peek);
    assert_eq!((leaf.x.x, leaf.w, leaf.h, leaf.k.x), geometry, "no re-open animation");
    assert_ne!(before, after, "native title pixels changed");
    let width = (v.w * k) as usize;
    let y = v.tall - ABOVE - geometry.2;
    let top = (y * k).floor() as usize * width;
    let bottom = ((y + 3.4 * v.em(1.0)) * k).ceil() as usize * width;
    assert_eq!(before[..top], after[..top], "pixels above title unchanged");
    assert_eq!(before[bottom..], after[bottom..], "thumbnail and Dock pixels unchanged");

    // Identical updates do not schedule DWM work either.
    tell(&mut v, &[(11,"New tab"),(22,"Second window")]);
    assert!(v.thumbs.is_none() && v.later.shots.is_none());
    // Changes to the actual ordered HWND list preserve the existing rebuild/close rules.
    tell(&mut v, &[(22,"Second window"),(11,"New tab")]);
    assert_eq!(v.shots.iter().map(|s| s.0).collect::<Vec<_>>(), [22,11]);
    assert!(v.thumbs.is_some() && v.later.shots.is_some());
    tell(&mut v, &[]);
    assert!(v.peek.is_none() && !v.leaf(Pop::Peek).on && v.later.shots.is_none());
}
