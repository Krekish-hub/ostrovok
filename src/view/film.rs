//! Снимки проводника на обоих языках: всё ли поместилось, см. `isle/film.rs`.

use super::*;
use crate::lang;

const SIZE: (f32, f32) = (1076.0, 700.0);

/// Рисует, пока папка читается, и снимает последний кадр.
fn shot(v: &mut View, name: &str, cut: &mut Vec<String>) {
    let end = Instant::now() + Duration::from_millis(400);
    while Instant::now() < end {
        loop {
            let Some(m) = INBOX.lock().unwrap().pop_front() else { break };
            v.heard(&m);
        }
        std::thread::sleep(Duration::from_millis(20));
        if Instant::now() + Duration::from_millis(60) > end {
            v.p.as_mut().unwrap().cut.clear();
            v.draw().expect("кадр");
        }
    }
    let p = v.p.as_ref().unwrap();
    // названия дисков и папок этой машины не наши
    let own = |t: &str| v.places.iter().any(|x| t.contains(x.0.as_str())) || v.drives.iter().any(|d| t.contains(&d.name)) || t.contains('\\');
    cut.extend(p.cut.iter().filter(|(t, _)| !own(t)).map(|(t, (need, have))| format!("{name}: «{t}» нужно {need}, есть {have}")));
    p.dump(name);
}

fn all(tongue: &str, dir: &str) -> Option<Vec<String>> {
    let k = 1.5;
    let mut cut = Vec::new();
    let mut v = View::new(HWND::default(), SIZE.0, SIZE.1, k, false, true, String::new(), None);
    v.p = Some(Paint::off(SIZE, k)?);
    let mut take = |v: &mut View, what: &str| shot(v, &format!("{tongue}-files-{what}"), &mut cut);
    take(&mut v, "home");
    v.go(dir, 0.0, true, None);
    take(&mut v, "list");
    v.sel = v.page.items.iter().take(1).map(|i| i.p.clone()).collect();
    v.at = v.page.items.first().map(|i| i.p.clone());
    v.menu_key();
    take(&mut v, "menu");
    v.menu = None;
    v.file_menu(400.0, 500.0, None);
    take(&mut v, "menu-folder");
    v.menu = None;
    v.go(&join(dir, "Empty"), 0.0, true, None);
    take(&mut v, "empty");
    v.focus_find();
    "zzzz".encode_utf16().for_each(|c| v.letter(c));
    take(&mut v, "find");
    Some(cut)
}

#[test]
fn files_fit() {
    let dir = std::env::temp_dir().join(format!("ostrovok-film-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Empty")).unwrap();
    std::fs::create_dir_all(dir.join("Music")).unwrap();
    for (name, size) in [("Plan.txt", 120), ("Photo.png", 5000), ("Song.mp3", 70_000), ("Old.zip", 900), ("Setup.exe", 3000)] {
        std::fs::write(dir.join(name), vec![0u8; size]).unwrap();
    }
    let path = dir.to_string_lossy().to_string();
    let (ru, en) = (all("ru", &path), lang::english(|| all("en", &path)));
    let _ = std::fs::remove_dir_all(&dir);
    crate::paint::judge(ru, en);
}
