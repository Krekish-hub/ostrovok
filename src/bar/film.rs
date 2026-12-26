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
    Some(cut)
}

#[test]
fn dock_fits() {
    crate::paint::judge(all("ru"), lang::english(|| all("en")));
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
