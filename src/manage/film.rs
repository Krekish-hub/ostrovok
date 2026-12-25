//! Снимки диспетчера на обоих языках: всё ли поместилось, см. `isle/film.rs`.

use super::*;
use crate::lang;

const SIZE: (f32, f32) = (940.0, 660.0);

fn all(tongue: &str) -> Option<Vec<String>> {
    let (k, mut cut) = (1.5, Vec::new());
    let ((to, _a), (icons, _b)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
    let mut v = View::new(HWND::default(), SIZE, k, false, true, to, icons);
    v.p = Some(Paint::off(SIZE, k)?);
    let mut take = |v: &mut View, what: &str| {
        for _ in 0..4 {
            v.p.as_mut().unwrap().cut.clear();
            v.draw().expect("кадр");
        }
        let p = v.p.as_ref().unwrap();
        let name = format!("{tongue}-tasks-{what}");
        cut.extend(p.cut.iter().map(|(t, (need, have))| format!("{name}: «{t}» нужно {need}, есть {have}")));
        p.dump(&name);
    };
    v.heard(json!({"t": "about", "cpu": "Ryzen 7", "cores": 16, "ours": false}));
    let row = |n: u32, name: &str, w: bool, s: bool, c: f64| json!({"k": format!("C:\\{name}.exe"), "n": name, "w": w, "s": s, "v": s, "o": false, "c": c, "m": 2e8, "d": 3e6, "p": [[n, "133000000000000001", format!("{name}.exe"), c, 1e8, 0], [n + 1, "133000000000000001", format!("{name}.exe"), 0.0, 1e8, 0]]});
    for n in 0..12 {
        v.heard(json!({"t": "list", "rows": [row(10, "Paint", true, false, 12.5), row(20, "Agent", false, false, 0.4), row(30, "System", false, true, 1.0)], "cpu": 20.0 + n as f64, "ram": [9e9, 16e9],
            "disk": {"read": 5e6, "write": 2e6, "busy": 14}, "net": [3e6, 1e5], "gpu": {"gpu": 34, "temp": 61, "fan": 40, "vram": [2e9, 8e9], "power": 95}, "count": 180, "threads": 2400, "up": 98_765}));
    }
    take(&mut v, "all");
    v.heard(json!({"t": "ours", "on": true, "want": true}));
    take(&mut v, "toast");
    v.toast = None;
    for n in 0..5 {
        v.show(n);
        take(&mut v, &format!("card-{n}"));
        v.show(n);
    }
    v.choose(4);
    v.heard(json!({"t": "boot", "list": [{"id": "a", "n": "Paint", "k": "C:\\Paint.exe", "place": "HKCU", "on": true}, {"id": "b", "n": "Agent", "k": "C:\\Agent.exe", "place": "HKLM", "on": false, "admin": true}, {"id": "c", "n": "Old", "k": "C:\\Old.exe", "gone": true, "on": true}]}));
    take(&mut v, "boot");
    Some(cut)
}

#[test]
fn tasks_fit() {
    crate::paint::judge(all("ru"), lang::english(|| all("en")));
}
