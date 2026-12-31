//! Жизненный цикл незакреплённого значка без окна и системного ввода.
use super::*;

const KEY: &str = "fixture-app";
const COLOR: [u8; 4] = [39, 183, 241, 255];

fn running(v: &mut View, open: bool) {
    v.heard(if open {
        json!({"t":"run","list":[{"h":1,"title":"Example","key":KEY,"name":"Fixture"}],
            "alive":[KEY],"front":1,"tray":[],"lang":"EN"})
    } else {
        json!({"t":"run","list":[],"alive":[],"front":0,"tray":[],"lang":"EN"})
    });
}

fn settle(v: &mut View, now: &mut Instant) {
    (v.up, v.slide) = (true, Glide::at(1.0));
    for _ in 0..40 {
        *now += Duration::from_millis(50);
        v.step(*now, 0.05);
    }
}

fn frame(v: &mut View, now: &mut Instant) -> Vec<[u8; 4]> {
    settle(v, now);
    v.draw(*now).expect("offscreen dock frame");
    assert_eq!(v.icons[KEY].bmp.len(), 2);
    v.p.as_ref().unwrap().dots()
}

fn close(v: &mut View, now: &mut Instant) {
    running(v, false);
    settle(v, now);
    assert!(!v.items.iter().any(|i| i.key == KEY));
    assert!(v.icons[KEY].bmp.is_empty());
    assert!(v.asked.contains_key(KEY));
}

#[test]
fn returns_same_icon_pixels() {
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = requests.clone();
    let spot = Spot { x: 0, y: 0, w: 1280, h: 720, scale: 1.0, covered: false };
    let keep = json!({"t":"keep","pins":[],"look":{},"dock":{"stacks":[],"pour":false,"snow":false,"hide":false}});
    let mut v = View::new(HWND::default(), spot, keep, Box::new(move |m| {
        if m["do"] == "icons" && m["ids"].as_array().unwrap().iter().any(|id| id == KEY) {
            log.lock().unwrap().push(m["sides"].clone());
        }
    }), true);
    v.fixed = Some(Moment::of("2026-12-25T14:05:00").unwrap());
    let (k, px) = (v.unit(), v.size());
    v.p = Some(Paint::off((px.0 as f32 / k, px.1 as f32 / k), k).expect("Direct2D offscreen target"));
    v.heard(json!({"t":"names","map":{(KEY):"Fixture"}}));
    let mut now = Instant::now();
    running(&mut v, true);
    let [small, big, _] = v.asked[KEY];
    assert!(small > 0 && big > small);
    let sides = json!([small, big]);
    assert_eq!(*requests.lock().unwrap(), [sides.clone()]);
    let pics: Vec<Pic> = [small, big].into_iter().map(|n| {
        std::sync::Arc::new((COLOR.repeat((n * n) as usize), n, n))
    }).collect();
    v.receive_icons(vec![(KEY.into(), pics.clone())]);
    let reference = frame(&mut v, &mut now);
    assert!(reference.contains(&COLOR), "actual icon must appear in the reference frame");

    close(&mut v, &mut now);
    running(&mut v, true);
    assert_eq!(*requests.lock().unwrap(), [sides.clone()]);
    assert!(frame(&mut v, &mut now) == reference, "cached reopen changed dock pixels");

    close(&mut v, &mut now);
    // Tiny independent images exercise the entry limit without hitting the byte limit.
    for n in 0..65 {
        let key = format!("inactive-{n}");
        v.asked.insert(key.clone(), [1, 2, 0]);
        let tiny = [1u32, 2].map(|s| std::sync::Arc::new((vec![0; (4 * s * s) as usize], s, s)));
        v.receive_icons(vec![(key, tiny.into())]);
    }
    assert!(!v.icons.contains_key(KEY) && !v.asked.contains_key(KEY));
    running(&mut v, true);
    assert_eq!(*requests.lock().unwrap(), [sides.clone(), sides]);
    v.receive_icons(vec![(KEY.into(), pics)]);
    assert!(frame(&mut v, &mut now) == reference, "reloaded icon changed dock pixels");
}
