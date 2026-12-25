//! Как проводник выглядит. Каждый кадр рисуется целиком: видеокарте это доли миллисекунды, зато двигаться может что угодно.
use super::*;
use crate::paint::{ease, mix, Align, C, S, TEXT};
use crate::tint;

const INK: C = 0xf5f5f7ff;
const FILL: C = 0xffffff14;
const FAINT: C = 0xffffff0a;
const DARK: C = 0x0b1524ff;

/// Выделенное: цвет кнопок еле заметным слоем.
fn pick() -> C {
    tint::acc() & !255 | 0x33
}

const LEFT: &str = "M14.5 6l-6 6 6 6";
const RIGHT: &str = "M9.5 6l6 6-6 6";
const UP: &str = "M12 19V5.5M6 11l6-6 6 6";
const CROSS: &str = "M7 7l10 10M17 7L7 17";
const PLUS: &str = "M12 5.5v13M5.5 12h13";
const DOTS: &str = "M6 12h.01M12 12h.01M18 12h.01";
const LINES: &str = "M8.5 6.5H20M8.5 12H20M8.5 17.5H20M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01";
const TILES: &str = "Q4.5 4.5 6 6 1.8Q13.5 4.5 6 6 1.8Q4.5 13.5 6 6 1.8Q13.5 13.5 6 6 1.8";
const ARROW: &str = "M9 5l7 7-7 7";

fn shape(k: &str) -> &'static str {
    match k {
        "home" => "M4 11.5L12 5l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1z",
        "desktop" => "Q3.5 5 17 11 2M9 20h6M12 16v4",
        "downloads" => "M12 4v10M7.5 10l4.5 4.5L16.5 10M5 19.5h14",
        "documents" => "M7 3.5h7l4 4V19a1.5 1.5 0 0 1-1.5 1.5h-9.5A1.5 1.5 0 0 1 5.5 19V5A1.5 1.5 0 0 1 7 3.5zM14 3.5V8h4M8.5 12.5h7M8.5 16h5",
        "pictures" => "Q3.5 5 17 14 2.5O8.5 10 1.5M4 17l5-4 3.5 2.5L16 12l4.5 4",
        "videos" => "Q3.5 5.5 17 13 2.5M10.5 9.5l4 2.5-4 2.5z",
        "music" => "M9 17.5V6l9.5-2v11.5O6.5 17.5 2.5O16 15.5 2.5",
        "drive" => "Q3.5 7 17 10 2.5M7 13.5h.01M10.5 13.5H17",
        "usb" => "M8 10h8v7.5a2.5 2.5 0 0 1-2.5 2.5h-3A2.5 2.5 0 0 1 8 17.5zM9.5 10V4h5v6M11.5 7h1",
        "bin" => "M5 7h14M9.5 7V4.5h5V7M6.5 7l1 12a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5l1-12M10 11v5.5M14 11v5.5",
        _ => "M3.5 7.5A2 2 0 0 1 5.5 5.5h4l2 2.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z",
    }
}

fn paint_of(k: &str) -> C {
    match k {
        "desktop" => 0x5ac8faff,
        "downloads" => 0x3ddc75ff,
        "documents" => 0x6ea8ffff,
        "pictures" => 0xff7eb6ff,
        "videos" => 0xb79cffff,
        "music" => 0xff6b81ff,
        "bin" => 0x98989fff,
        _ => tint::acc(),
    }
}

const SMALL: S = TEXT.size(120);

/// Подпись файла: в строке слева, в плитке по середине в две строки.
pub fn name_style(grid: bool) -> S {
    if grid { S { lines: 2, ..TEXT.size(125).mid() } } else { TEXT }
}

/// Сегодня и сейчас: считается один раз на кадр.
struct Now {
    day: i64,
    year: u16,
}

fn local(t: u64) -> windows::Win32::Foundation::SYSTEMTIME {
    use windows::Win32::System::Time::*;
    let n = (t + 11_644_473_600) * 10_000_000;
    let f = windows::Win32::Foundation::FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    let (mut u, mut l) = Default::default();
    unsafe {
        let _ = FileTimeToSystemTime(&f, &mut u);
        let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    l
}

/// Номер дня, чтобы узнать «сегодня» и «вчера».
fn day(s: &windows::Win32::Foundation::SYSTEMTIME) -> i64 {
    let (y, m) = (s.wYear as i64 - (s.wMonth < 3) as i64, s.wMonth as i64);
    365 * y + y / 4 - y / 100 + y / 400 + (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + s.wDay as i64
}

impl Now {
    fn get() -> Now {
        let s = local(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
        Now { day: day(&s), year: s.wYear }
    }
    fn say(&self, t: u64) -> String {
        if t == 0 {
            return String::new();
        }
        let s = local(t);
        let clock = format!("{:02}:{:02}", s.wHour, s.wMinute);
        let month = [t!("янв.", "Jan"), t!("февр.", "Feb"), t!("мар.", "Mar"), t!("апр.", "Apr"), t!("мая", "May"), t!("июн.", "Jun"), t!("июл.", "Jul"), t!("авг.", "Aug"), t!("сент.", "Sep"), t!("окт.", "Oct"), t!("нояб.", "Nov"), t!("дек.", "Dec")][(s.wMonth as usize).clamp(1, 12) - 1];
        match self.day - day(&s) {
            0 => f!("сегодня, {clock}", "today, {clock}"),
            1 => f!("вчера, {clock}", "yesterday, {clock}"),
            _ if s.wYear == self.year => format!("{} {month}, {clock}", s.wDay),
            _ => format!("{} {month} {}", s.wDay, s.wYear),
        }
    }
}

impl View {
    fn dim(&self) -> C {
        if self.glass { 0xaeaeb7ff } else { 0x98989fff }
    }

    fn put(&mut self, a: R, id: Id) {
        self.hits.push(Hit { a, id, tip: String::new(), to: None });
    }

    fn put_to(&mut self, a: R, id: Id, tip: &str, to: Option<String>) {
        self.hits.push(Hit { a, id, tip: tip.into(), to });
    }

    /// Насколько подсвечено: 0…1.
    fn warmth(&self, id: Id) -> f32 {
        self.warm.get(&id).map_or(0.0, |g| g.x)
    }

    /// Насколько вдавлено.
    fn pressed(&self, id: Id, most: f32) -> f32 {
        1.0 - (1.0 - most) * self.firm.get(&id).map_or(0.0, |g| g.x)
    }

    fn soon(&mut self, at: Instant) {
        self.wake = Some(self.wake.map_or(at, |w| w.min(at)));
    }

    /// Один кадр. `None`: рисовать нечем, видеокарта пропала.
    pub fn draw(&mut self) -> Option<()> {
        let mut p = self.p.take()?;
        let now = Instant::now();
        #[cfg(debug_assertions)]
        let gap = (now - self.last).as_secs_f32() * 1000.0;
        let dt = (now - self.last).as_secs_f32().min(1.0 / 25.0);
        self.last = now;
        self.live = false;
        self.wake = None;
        self.timers(now);
        self.warm_up(dt);
        self.hits.clear();
        self.wants.clear();
        p.begin();
        if self.glass {
            let _ = p.fade(r(0.0, 0.0, self.w, self.tall), 0x0f0f141f, 0x0f0f14a6, 92.0);
        } else {
            p.fill(r(0.0, 0.0, self.w, self.tall), 0.0, 0x0f0f12ff);
        }
        let many = self.tabs.len() > 1;
        self.live |= self.strip.go(if many { 40.0 } else { 0.0 }, dt, 18.0);
        let a = self.area();
        // правые углы уходят за край окна: скруглён только левый верхний
        p.fill(r(SIDE, a.y, self.w - SIDE + 40.0, self.tall - a.y + 40.0), 18.0, if self.glass { 0xffffff08 } else { 0x141418ff });
        self.content(&mut p, a, dt, now);
        self.side(&mut p, dt);
        self.tab_row(&mut p, dt, now);
        self.top(&mut p, dt, now);
        self.foot(&mut p, dt);
        self.drop_mark(&mut p, dt);
        self.preview(&mut p, dt, now);
        self.toast_(&mut p, now);
        self.menu_(&mut p, now);
        self.tip(&mut p, now);
        #[cfg(debug_assertions)]
        let made = now.elapsed().as_secs_f32() * 1000.0;
        let ok = p.end();
        self.p = Some(p);
        #[cfg(debug_assertions)]
        self.paces.push((gap, now.elapsed().as_secs_f32() * 1000.0, made));
        self.ask_pics();
        ok.ok()
    }

    fn warm_up(&mut self, dt: f32) {
        let (hot, held) = (self.hot.filter(|_| self.press.as_ref().is_none_or(|g| !g.on)), self.press.as_ref().filter(|g| !g.on).and_then(|g| g.id).filter(|i| self.hot == Some(*i)));
        for (map, on, up, down) in [(&mut self.warm, hot, 42.0, 22.0), (&mut self.firm, held, 40.0, 16.0)] {
            if let Some(id) = on {
                map.entry(id).or_default();
            }
            map.retain(|id, g| {
                let me = on == Some(*id);
                self.live |= g.go(me as u8 as f32, dt, if me { up } else { down });
                me || g.x > 0.001
            });
        }
    }

    // ---------- верх ----------

    fn button(&mut self, p: &mut Paint, a: R, id: Id, shape: &'static str, tip: &str, on: bool, bold: f32) {
        let k = self.pressed(id, 0.88);
        p.push(a.mid(), (k, k), (0.0, 0.0));
        if on {
            p.fill(a, a.h / 2.0, mix(0xffffff00, FILL, self.warmth(id)));
        }
        p.icon(shape, a.grow(-(a.w - 18.0) / 2.0), if on { INK } else { 0xffffff38 }, bold);
        p.pop();
        if on {
            self.put_to(a, id, tip, None);
        }
    }

    fn top(&mut self, p: &mut Paint, dt: f32, now: Instant) {
        let y = self.strip.x + 8.0;
        let t = &self.tabs[self.on];
        let (back, fwd, up) = (!t.back.is_empty(), !t.fwd.is_empty(), !self.page.path.is_empty());
        self.button(p, r(16.0, y, 32.0, 32.0), Id::Back, LEFT, t!("Назад (Alt + ←)", "Back (Alt + ←)"), back, 1.8);
        self.button(p, r(54.0, y, 32.0, 32.0), Id::Fwd, RIGHT, t!("Вперёд (Alt + →)", "Forward (Alt + →)"), fwd, 1.8);
        self.button(p, r(92.0, y, 32.0, 32.0), Id::Up, UP, t!("На уровень выше (Alt + ↑)", "Up one level (Alt + ↑)"), up, 1.8);
        let right = self.w - 16.0;
        self.button(p, r(right - 32.0, y, 32.0, 32.0), Id::More, DOTS, t!("Ещё", "More"), true, 2.8);
        self.button(p, r(right - 70.0, y, 32.0, 32.0), Id::Mode, if self.keep.grid { LINES } else { TILES }, if self.keep.grid { t!("Показать списком", "Show as a list") } else { t!("Показать плитками", "Show as tiles") }, true, 1.8);
        // поиск
        let busy = self.focus == Focus::Find || !self.find.text.is_empty();
        self.live |= self.find_w.go(if busy { 260.0 } else { 200.0 }, dt, 16.0);
        let f = r(right - 76.0 - self.find_w.x, y - 1.0, self.find_w.x, 34.0);
        p.fill(f, 17.0, if busy { FILL } else { mix(FAINT, 0xffffff12, self.warmth(Id::Find)) });
        self.put(f, Id::Find);
        let inner = r(f.x + 15.0, f.y, f.w - 30.0, f.h);
        if self.find.text.is_empty() {
            p.text(if self.page.path.is_empty() { t!("Найти везде", "Search everywhere") } else { t!("Найти в папке", "Search this folder") }, TEXT, inner, self.dim());
        }
        let on = self.focus == Focus::Find;
        let wait = self.find.draw(p, inner, TEXT, on, INK);
        if on {
            self.soon(now + Duration::from_secs_f32(wait));
        }
        // путь
        let a = r(136.0, y - 1.0, f.x - 148.0, 34.0);
        let editing = self.focus == Focus::Path;
        p.fill(a, 17.0, if editing { 0x24242aff } else { mix(FAINT, 0xffffff10, self.warmth(Id::Path)) });
        self.put(a, Id::Path);
        if editing {
            let wait = self.path.draw(p, r(a.x + 16.0, a.y, a.w - 32.0, a.h), TEXT, true, INK);
            self.soon(now + Duration::from_secs_f32(wait));
        } else {
            self.crumbs(p, a);
        }
        // долго открывается: бегущая полоска
        if self.next.is_some() {
            let t = (now - self.asked).as_secs_f32();
            if t > 0.18 {
                let k = (t - 0.18) % 1.1 / 1.1;
                p.clip(r(a.x + 12.0, a.y, a.w - 24.0, a.h));
                let wide = a.w * 0.35;
                for n in 0..8 {
                    let cut = n as f32 * wide / 18.0;
                    p.fill(r(a.x - wide + k * (a.w + wide * 1.5) + cut, a.bottom() - 2.0, wide - cut * 2.0, 2.0), 1.0, 0x6ea8ff30);
                }
                p.unclip();
                self.live = true;
            } else {
                self.soon(self.asked + Duration::from_millis(185));
            }
        }
    }

    /// Части пути: название и куда ведёт.
    fn parts(&self) -> Vec<(String, String)> {
        let mut out = vec![(t!("Главная", "Home").to_string(), String::new())];
        let home = self.places.iter().find(|p| p.0 == "home").map(|p| p.1.clone());
        let mut p = String::new();
        for part in self.page.path.trim_end_matches('\\').split('\\').filter(|s| !s.is_empty()) {
            p = if !p.is_empty() { join(&p, part) } else if part.len() == 2 && part.ends_with(':') { format!("{part}\\") } else if self.page.path.starts_with("\\\\") { format!("\\\\{part}") } else { part.into() };
            out.push((if self.drives.iter().any(|d| d.path == p) || home.as_ref().is_none_or(|h| !same(h, &p)) { self.called(&p) } else { part.into() }, p.clone()));
            // «Пользователи» и диск перед своей папкой только мешают
            if home.as_ref().is_some_and(|h| same(h, &p)) {
                out.drain(1..out.len() - 1);
            }
        }
        out
    }

    /// Части пути и сколько из них ушло под «…».
    pub fn crumbs_cut(&mut self) -> (Vec<(String, String)>, usize) {
        let l = self.parts();
        let Some(mut p) = self.p.take() else { return (l, 0) };
        let wide = self.hits.iter().find(|h| h.id == Id::Path).map_or(300.0, |h| h.a.w);
        let n = Self::fit(&mut p, &l, wide - 10.0).1;
        self.p = Some(p);
        (l, n)
    }

    fn fit(p: &mut Paint, l: &[(String, String)], room: f32) -> (Vec<f32>, usize) {
        let w: Vec<f32> = l.iter().enumerate().map(|(i, c)| p.wide(&c.0, if i + 1 == l.len() { TEXT.bold() } else { TEXT }) + 21.0).collect();
        let sum = |cut: usize| w.iter().enumerate().filter(|(i, _)| *i == 0 || *i > cut).map(|(_, w)| w + 13.0).sum::<f32>() - 13.0 + if cut > 0 { 43.0 } else { 0.0 };
        let cut = (0..l.len().saturating_sub(1)).find(|n| sum(*n) <= room).unwrap_or(l.len().saturating_sub(2));
        (w, cut)
    }

    fn crumbs(&mut self, p: &mut Paint, a: R) {
        let l = self.parts();
        let (w, cut) = Self::fit(p, &l, a.w - 10.0);
        let mut x = a.x + 5.0;
        p.clip(a);
        for (i, (name, to)) in l.iter().enumerate() {
            let more = cut > 0 && i == 1;
            if i > 0 && i <= cut && !more {
                continue;
            }
            if i > 0 {
                p.icon(ARROW, r(x + 1.5, a.y + 12.5, 9.0, 9.0), 0xffffff55, 3.4);
                x += 13.0;
            }
            let last = i + 1 == l.len();
            let wide = if more { 30.0 } else { w[i].min((a.right() - 5.0 - x).max(22.0)) };
            let b = r(x, a.y + 4.0, wide, 26.0);
            let id = Id::Crumb(i as u8);
            let over = self.over.as_ref().is_some_and(|o| o.el == Some(id));
            p.fill(b, 13.0, if over { pick() } else { mix(0xffffff00, FILL, self.warmth(id)) });
            p.text(if more { "…" } else { name }, if last { TEXT.bold() } else { TEXT }, r(b.x + 10.0, b.y, b.w - 19.0, b.h), INK);
            // нажатие на открытую папку правит путь
            if !(last && i > 0) {
                self.put_to(b, id, if more { t!("Папки между", "Folders in between") } else { to }, (!more).then(|| to.clone()));
            }
            x += wide;
        }
        p.unclip();
    }

    fn tab_row(&mut self, p: &mut Paint, dt: f32, now: Instant) {
        if self.strip.x < 0.5 {
            return;
        }
        let n = self.tabs.len() as f32;
        let wide = ((self.w - 32.0 - 32.0 - n * 4.0) / n).clamp(52.0, 200.0);
        p.clip(r(0.0, 0.0, self.w, self.strip.x));
        let y = self.strip.x - 32.0;
        let mut plus = 16.0;
        for i in 0..self.tabs.len() {
            let to = 16.0 + i as f32 * (wide + 4.0);
            let calm = self.calm;
            let t = &mut self.tabs[i];
            if calm {
                (t.x, t.w) = (Glide::at(to), Glide::at(wide));
            }
            let moving = t.x.go(to, dt, 18.0) | t.w.go(wide, dt, 18.0);
            let come = if calm { 1.0 } else { ease((now - t.born).as_secs_f32() / 0.36) };
            let (id, a) = (t.id, r(t.x.x, y + (1.0 - come) * 10.0, t.w.x, 32.0));
            let path = if i == self.on { self.next.clone().unwrap_or(self.page.path.clone()) } else { t.path.clone() };
            self.live |= moving || come < 1.0;
            let (on, over) = (i == self.on, self.over.as_ref().is_some_and(|o| o.el == Some(Id::Tab(id))));
            let warm = self.warmth(Id::Tab(id)).max(self.warmth(Id::TabX(id)));
            p.alpha = come;
            p.fill(a, 12.0, if over { pick() } else if on { FILL } else { mix(0xffffff00, FAINT, warm) });
            if over {
                p.border(a, 12.0, 1.5, tint::acc());
            }
            let kind = self.kind(&path);
            p.icon(shape(kind), r(a.x + 12.0, a.y + 8.0, 16.0, 16.0), paint_of(kind), 1.8);
            p.text(&self.called(&path), TEXT, r(a.x + 36.0, a.y, a.w - 36.0 - 30.0, a.h), if on { INK } else { self.dim() });
            self.put_to(a, Id::Tab(id), if path.is_empty() { t!("Главная", "Home") } else { &path }, Some(path.clone()));
            let x = r(a.right() - 28.0, a.y + 5.0, 22.0, 22.0);
            let show = if on { 1.0 } else { warm };
            if show > 0.02 {
                p.alpha = come * show;
                let k = self.warmth(Id::TabX(id));
                p.fill(x, 11.0, mix(0xffffff00, 0xffffff24, k));
                p.icon(CROSS, x.grow(-4.5), mix(self.dim(), INK, k), 1.8);
                self.put_to(x, Id::TabX(id), t!("Закрыть (Ctrl + W)", "Close (Ctrl + W)"), None);
            }
            p.alpha = 1.0;
            plus = a.right() + 4.0;
        }
        let a = r(plus, y, 32.0, 32.0);
        let k = self.warmth(Id::Plus);
        p.fill(a, 12.0, mix(0xffffff00, 0xffffff24, k));
        p.icon(PLUS, a.grow(-8.0), mix(self.dim(), INK, k), 1.8);
        self.put_to(a, Id::Plus, t!("Новая вкладка (Ctrl + T)", "New tab (Ctrl + T)"), None);
        p.unclip();
    }

    /// Вид значка для места.
    fn kind(&self, path: &str) -> &'static str {
        if path.is_empty() {
            return "home";
        }
        if let Some(d) = self.drives.iter().find(|d| d.path == path) {
            return if d.kind == 2 { "usb" } else { "drive" };
        }
        match self.places.iter().find(|x| same(&x.1, path)).map(|p| p.0.as_str()) {
            Some("desktop") => "desktop",
            Some("downloads") => "downloads",
            Some("documents") => "documents",
            Some("pictures") => "pictures",
            Some("videos") => "videos",
            Some("music") => "music",
            Some(_) => "home",
            None => "folder",
        }
    }

    // ---------- слева ----------

    fn side(&mut self, p: &mut Paint, dt: f32) {
        let view = r(0.0, TOP + self.strip.x, SIDE, self.tall - TOP - self.strip.x);
        self.side_to = self.side_to.clamp(0.0, (self.side_tall - view.h).max(0.0));
        self.live |= self.side_y.go(self.side_to, dt, 26.0);
        p.clip(view);
        let mut y = view.y + 4.0 - self.side_y.x;
        let from = y;
        let mut rows: Vec<(String, Option<String>, &'static str, bool)> = vec![(t!("Главная", "Home").into(), Some(String::new()), "home", false)];
        rows.push((t!("Папки", "Folders").into(), None, "", true));
        rows.extend(self.places.iter().filter(|p| p.0 != "home").map(|(k, path)| (place_name(k).to_string(), Some(path.clone()), self.kind(path), false)));
        rows.extend(self.keep.pins.iter().map(|x| (base(x).to_string(), Some(x.clone()), "folder", false)));
        rows.push((t!("Диски", "Drives").into(), None, "", true));
        rows.extend(self.drives.iter().map(|d| (d.title(), Some(d.path.clone()), self.kind(&d.path), false)));
        rows.push((String::new(), None, "", true));
        rows.push((t!("Корзина", "Recycle Bin").into(), None, "bin", false));
        for (i, (name, to, kind, head)) in rows.into_iter().enumerate() {
            if head {
                let tall = if name.is_empty() { 17.0 } else { 32.0 };
                p.text(&name, TEXT.size(115), r(22.0, y + 11.0, SIDE - 40.0, 16.0), self.dim());
                y += tall;
                continue;
            }
            let id = Id::Side(if kind == "bin" { u8::MAX } else { i as u8 });
            let a = r(12.0, y, SIDE - 20.0, 32.0);
            let on = to.as_ref().is_some_and(|t| *t == self.page.path) && !self.page.seek;
            let over = self.over.as_ref().is_some_and(|o| o.el == Some(id));
            let k = self.pressed(id, 0.97);
            p.push(a.mid(), (k, k), (0.0, 0.0));
            p.fill(a, 11.0, if over { pick() } else if on { FILL } else { mix(0xffffff00, FAINT, self.warmth(id)) });
            if over {
                p.border(a, 11.0, 1.5, tint::acc());
            }
            p.icon(shape(kind), r(a.x + 10.0, a.y + 7.0, 18.0, 18.0), paint_of(kind), 1.8);
            p.text(&name, TEXT, r(a.x + 38.0, a.y, a.w - 46.0, a.h), INK);
            p.pop();
            if a.bottom() > view.y {
                self.put_to(a, id, to.as_deref().unwrap_or(""), to.clone());
            }
            y += 32.0;
        }
        self.side_tall = y - from + 12.0;
        p.unclip();
    }

    // ---------- содержимое ----------

    fn content(&mut self, p: &mut Paint, a: R, dt: f32, now: Instant) {
        p.clip(a);
        if let Some((mut old, at, turn)) = self.old.take() {
            let k = (now - at).as_secs_f32() / 0.17;
            if k < 1.0 {
                p.alpha = 1.0 - k;
                p.push((0.0, 0.0), (1.0, 1.0), (-turn * 34.0 * k * k, 0.0));
                self.page_(p, &mut old, a, 0.0, now, false);
                p.pop();
                p.alpha = 1.0;
                self.old = Some((old, at, turn));
                self.live = true;
            }
        }
        let mut page = std::mem::take(&mut self.page);
        let come = if self.calm || !self.whole || self.old.is_none() && (now - self.came).as_secs_f32() > 0.5 { 1.0 } else { ease((now - self.came).as_secs_f32() / 0.42) };
        let by = if come < 1.0 { self.slide * 34.0 * (1.0 - come) } else { 0.0 };
        self.live |= come < 1.0;
        p.alpha = come;
        p.push((0.0, 0.0), (1.0, 1.0), (by, 0.0));
        self.page_(p, &mut page, a, dt, now, true);
        p.pop();
        p.alpha = 1.0;
        self.page = page;
        self.whole |= self.next.is_none() && self.page.shown;
        self.scrollbar(p, a, dt, now);
        p.unclip();
    }

    /// Страница: главная или папка. `live`: нынешняя, а не уходящая.
    fn page_(&mut self, p: &mut Paint, page: &mut Page, a: R, dt: f32, now: Instant, live: bool) {
        if live {
            let most = (page.tall - a.h).max(0.0);
            if page.shown {
                page.to = page.to.clamp(0.0, most);
            }
            let on = page.scroll.go(page.to, dt, 30.0);
            self.live |= on;
        }
        if page.home { self.home(p, page, a, now, live) } else { self.files(p, page, a, dt, now, live) }
        if let Some((text, act)) = page.void.clone() {
            let (x, y) = a.mid();
            p.folder(r(x - 32.0, y - 64.0, 64.0, 64.0), 0.4);
            p.text(&text, TEXT.mid(), r(a.x, y + 8.0, a.w, 20.0), self.dim());
            if let Some((name, _)) = act {
                let w = p.wide(&name, TEXT) + 29.0;
                let b = r(x - w / 2.0, y + 38.0, w, 30.0);
                p.fill(b, 15.0, mix(FILL, 0xffffff24, self.warmth(Id::Void)));
                p.text(&name, TEXT.mid(), b, INK);
                if live {
                    self.put(b, Id::Void);
                }
            }
        }
    }

    fn scrollbar(&mut self, p: &mut Paint, a: R, dt: f32, now: Instant) {
        if self.page.tall <= a.h + 1.0 {
            return;
        }
        let zone = r(a.right() - 14.0, a.y, 14.0, a.h);
        let held = self.press.as_ref().is_some_and(|g| g.id == Some(Id::Bar));
        let near = held || self.hot == Some(Id::Bar);
        self.live |= self.bar_k.go(near as u8 as f32, dt, 24.0);
        let len = ((a.h - 8.0) * a.h / self.page.tall).max(36.0);
        let y = a.y + 4.0 + (a.h - 8.0 - len) * self.page.scroll.x / (self.page.tall - a.h);
        let w = 4.0 + 3.0 * self.bar_k.x;
        // полоска заметнее, пока листают
        let fresh = 1.0 - ((now - self.bar_at).as_secs_f32() - 0.6).clamp(0.0, 0.4) / 0.4;
        if fresh > 0.0 {
            if fresh < 1.0 { self.live = true } else { self.soon(self.bar_at + Duration::from_millis(610)) }
        }
        p.fill(r(a.right() - 4.0 - w, y, w, len), w / 2.0, mix(0xffffff22, 0xffffff60, self.bar_k.x.max(fresh * 0.5)));
        self.put(zone, Id::Bar);
    }

    fn files(&mut self, p: &mut Paint, page: &mut Page, a: R, dt: f32, now: Instant, live: bool) {
        let g = self.measure(page);
        page.tall = g.tall;
        let calm = self.calm;
        let turned = page.turned.map_or(9.0, |t| (now - t).as_secs_f32());
        let first = !page.shown;
        let (top, frame) = (a.y + g.pad, p.frame);
        let clock = Now::get();
        let find = if page.seek { [self.typed.to_lowercase(), swap(&self.typed).trim().to_string()] } else { Default::default() };
        // тающие строки под живыми
        page.gone.retain(|(_, _, t)| (now - *t).as_secs_f32() < 0.16);
        for (i, s, t) in &page.gone {
            let k = (now - *t).as_secs_f32() / 0.16;
            let was = p.alpha;
            p.alpha = was * (1.0 - k);
            self.file(p, i, s, page, a, top, &clock, &g, &find, 1.0, None);
            p.alpha = was;
            self.live = true;
        }
        let from = ((page.scroll.x - 160.0) / g.h).max(0.0) as usize * g.n;
        let end = (((page.scroll.x + a.h + 160.0) / g.h) as usize + 1) * g.n;
        p.clip(r(a.x, a.y + if page.grid { 0.0 } else { g.pad }, a.w, a.h));
        for n in from..end.min(page.items.len()) {
            let i = page.items[n].clone();
            let (x, y, w, h) = (g.x(n), g.y(n), if page.grid { g.w - 6.0 } else { g.w }, if page.grid { g.h - 4.0 } else { g.h });
            let s = page.spots.entry(i.p.clone()).or_insert_with(|| {
                let line = ((y - page.scroll.x) / g.h).max(0.0);
                Spot { x: Glide::at(x), y: Glide::at(y), w: Glide::at(w), h: Glide::at(h), side: Glide::at(g.side), px: Glide::at(g.px), py: Glide::at(g.py), lit: Glide::at(0.0), born: now, wait: if !self.whole { -1.0 } else if first && line < 26.0 { line * 0.009 } else { 0.0 }, pop: !first, seen: frame }
            });
            // вернулась на экран после прокрутки: проявляться заново незачем
            if s.seen != frame && frame.wrapping_sub(s.seen) > 1 && live {
                *s = Spot { x: Glide::at(x), y: Glide::at(y), w: Glide::at(w), h: Glide::at(h), side: Glide::at(g.side), px: Glide::at(g.px), py: Glide::at(g.py), ..s.clone() };
            }
            s.seen = frame;
            if live {
                let mut on = false;
                for (v, to) in [(&mut s.x, x), (&mut s.y, y), (&mut s.w, w), (&mut s.h, h), (&mut s.side, g.side), (&mut s.px, g.px), (&mut s.py, g.py)] {
                    if calm { *v = Glide::at(to) } else { on |= v.go(to, dt, 15.0) }
                }
                on |= s.lit.go(self.sel.contains(&i.p) as u8 as f32, dt, 46.0);
                self.live |= on;
            }
            let s = s.clone();
            let age = (now - s.born).as_secs_f32() - s.wait;
            let come = if calm { 1.0 } else { ease(age / if s.pop { 0.3 } else { 0.38 }) };
            self.live |= come < 1.0;
            let at = r(a.x + s.x.x, top + s.y.x - page.scroll.x, s.w.x, s.h.x);
            if at.bottom() < a.y - 40.0 || at.y > a.bottom() + 40.0 {
                continue;
            }
            let was = p.alpha;
            p.alpha = was * come;
            if come < 1.0 {
                let k = if s.pop { 0.94 + 0.06 * come } else { 1.0 };
                p.push(at.mid(), (k, k), (0.0, if s.pop { 0.0 } else { 12.0 * (1.0 - come) }));
            }
            // при смене вида подпись проявляется, когда значок почти долетел
            let words = ((turned - 0.1) / 0.24).clamp(0.0, 1.0);
            self.live |= words < 1.0;
            self.file(p, &i, &s, page, a, top, &clock, &g, &find, words, live.then_some(n));
            if come < 1.0 {
                p.pop();
            }
            p.alpha = was;
        }
        if live && !page.items.is_empty() || first {
            page.spots.retain(|_, s| frame.wrapping_sub(s.seen) < 2 || s.seen == frame);
            page.shown = true;
        }
        // рамка выделения
        if let Some((x0, y0, _)) = self.press.as_ref().filter(|g| g.on && live).and_then(|g| g.band.clone()) {
            let (x, y) = ((self.mouse.0 - a.x).clamp(0.0, a.w), self.mouse.1 - top + page.scroll.x);
            let b = r(a.x + x.min(x0), top - page.scroll.x + y.min(y0), (x - x0).abs(), (y - y0).abs());
            p.fill(b, 6.0, 0x6ea8ff22);
            p.border(b, 6.0, 1.0, 0x6ea8ff99);
            let edge = if self.mouse.1 > a.bottom() - 20.0 { 1.0 } else if self.mouse.1 < a.y + 30.0 { -1.0 } else { 0.0 };
            if edge != 0.0 {
                page.to = (page.to + edge * 900.0 * dt).clamp(0.0, (page.tall - a.h).max(0.0));
                self.live |= page.to > 0.0 && page.to < page.tall - a.h;
                self.band_soon = true;
            }
        }
        p.unclip();
        // то, что несут, у края листает
        if let Some(o) = self.over.as_ref().filter(|o| live && a.has(o.x, o.y)) {
            let edge = if o.y > a.bottom() - 26.0 { 1.0 } else if o.y < a.y + 26.0 { -1.0 } else { 0.0 };
            if edge != 0.0 {
                page.to = (page.to + edge * 700.0 * dt).clamp(0.0, (page.tall - a.h).max(0.0));
                self.live = true;
            }
        }
        if !page.grid || turned < 0.3 {
            let was = p.alpha;
            p.alpha = was * if page.grid { 1.0 - turned / 0.3 } else { (turned / 0.3).min(1.0) };
            self.heads(p, a, page.seek, live && !page.grid);
            p.alpha = was;
        }
    }

    /// Заголовки столбцов: нажатием сортируют.
    fn heads(&mut self, p: &mut Paint, a: R, seek: bool, live: bool) {
        let right = a.right() - 24.0;
        for (b, name, z) in [(0u8, t!("Название", "Name"), r(a.x + 56.0, a.y + 3.0, right - 234.0 - a.x - 60.0, 26.0)), (1, t!("Изменён", "Modified"), r(right - 234.0, a.y + 3.0, 150.0, 26.0)), (2, t!("Размер", "Size"), r(right - 84.0, a.y + 3.0, 84.0, 26.0))] {
            let on = self.keep.by == b && !seek;
            let text = if on { format!("{name} {}", if self.keep.up { "↑" } else { "↓" }) } else { name.into() };
            let s = if b == 2 { SMALL.right() } else { SMALL };
            p.text(&text, s, if b == 0 { r(z.x + 4.0, z.y, z.w, z.h) } else { z }, if on { INK } else { mix(self.dim(), INK, self.warmth(Id::Head(b))) });
            if live && !seek {
                self.put(z, Id::Head(b));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn file(&mut self, p: &mut Paint, i: &Rc<Item>, s: &Spot, page: &Page, a: R, top: f32, clock: &Now, g: &Grid, find: &[String; 2], words: f32, n: Option<usize>) {
        let at = r(a.x + s.x.x, top + s.y.x - page.scroll.x, s.w.x, s.h.x);
        let id = Id::Row(n.unwrap_or(usize::MAX) as u32);
        let over = n.is_some() && self.over.as_ref().is_some_and(|o| o.el == Some(id));
        if over {
            p.fill(at, 11.0, pick());
            p.border(at, 11.0, 1.5, tint::acc());
        } else {
            if n.is_some() {
                p.fill(at, 11.0, mix(0xffffff00, FAINT, self.warmth(id)));
            }
            p.fill(at, 11.0, mix(tint::acc() & !255, pick(), s.lit.x));
        }
        if n.is_some() && self.at.as_ref() == Some(&i.p) && self.sel.len() != 1 {
            p.border(at, 11.0, 1.0, 0x6ea8ff80);
        }
        let faint = if self.cut.contains(&i.p) || i.f & 2 != 0 { 0.45 } else { 1.0 };
        let pic = r(at.x + s.px.x, at.y + s.py.x, s.side.x, s.side.x);
        self.picture(p, i, pic, if page.grid { self.keep.side } else { 48.0 }, faint, page.zip.is_some());
        let was = p.alpha;
        p.alpha = was * words;
        let style = name_style(page.grid);
        let dim = self.dim();
        if let Some(n) = n {
            self.put_to(r(at.x, at.y.max(a.y), at.w, at.bottom() - at.y.max(a.y)), id, "", i.dir.then(|| i.p.clone()));
            let edit = self.edit.as_ref().is_some_and(|e| e.p == i.p);
            if edit {
                let b = if page.grid { r(at.x + 2.0, at.y + g.side + 11.0, at.w - 4.0, 24.0) } else { r(at.x + 38.0, at.y + 5.0, (at.w - 46.0 - 252.0 + 8.0).max(80.0), at.h - 10.0) };
                p.fill(b, 8.0, 0x000000ff);
                p.border(b.grow(2.0), 10.0, 2.0, tint::acc());
                self.put(b, Id::Name);
                let on = self.focus == Focus::Name;
                let wait = self.name.draw(p, r(b.x + 8.0, b.y, b.w - 16.0, b.h), S { align: Align::Left, lines: 1, ..style }, on, INK);
                self.soon(Instant::now() + Duration::from_secs_f32(wait));
            }
            let _ = n;
            if edit && page.grid {
                p.alpha = was;
                return;
            }
            if !edit {
                self.label(p, i, page, at, g, style, find);
            }
        } else {
            self.label(p, i, page, at, g, style, find);
        }
        if !page.grid {
            // текст стоит у своего края: пока строка меняет ширину, буквы не переносятся
            let right = at.right();
            p.text(&clock.say(i.t), TEXT, r(right - 248.0, at.y, 150.0, at.h), dim);
            if !i.dir {
                p.text(&size(i.s), TEXT.right().num(), r(right - 94.0, at.y, 80.0, at.h), dim);
            }
        }
        p.alpha = was;
    }

    #[allow(clippy::too_many_arguments)]
    fn label(&mut self, p: &mut Paint, i: &Rc<Item>, page: &Page, at: R, g: &Grid, style: S, find: &[String; 2]) {
        // найденное слово цветом: место считаем в буквах UTF-16
        let mark = find.iter().filter(|t| !t.is_empty()).find_map(|t| i.low.find(t.as_str()).map(|b| ((i.low[..b].encode_utf16().count() as u32) << 16) | t.encode_utf16().count() as u32)).unwrap_or(0);
        if page.grid {
            return p.marked(&i.n, style, r(at.x + 6.0, at.y + g.side + 14.0, g.w - 18.0, 34.0), INK, mark);
        }
        let wide = g.w - 46.0 - 252.0;
        if !page.seek {
            return p.marked(&i.n, style, r(at.x + 46.0, at.y, wide, at.h), INK, mark);
        }
        p.marked(&i.n, style, r(at.x + 46.0, at.y + 4.0, wide, 20.0), INK, mark);
        let d = above(&i.p);
        let d = if same(&d, &page.path) { t!("в этой папке", "in this folder") } else if !page.path.is_empty() && under(&d, &page.path) { d[page.path.trim_end_matches('\\').len()..].trim_start_matches('\\') } else { &d };
        p.text(d, TEXT.size(115), r(at.x + 46.0, at.y + 22.0, wide, 16.0), self.dim());
    }

    /// Значок или миниатюра. Пока нужный размер готовится, видна прежняя картинка.
    fn picture(&mut self, p: &mut Paint, i: &Rc<Item>, a: R, side: f32, faint: f32, zip: bool) {
        if i.dir {
            return p.folder(a, faint);
        }
        let e = ext(&i.n);
        let px = ((side * self.scale / 32.0).ceil() as u32 * 32).min(256);
        if PIC.contains(&e.as_str()) && i.f & 4 == 0 && !zip && self.shot(p, Pic::Thumb(i.p.clone()), &i.p, px, i.t, a, faint, true) {
            return;
        }
        let own = OWN.contains(&e.as_str()) || zip;
        let key = if own { i.p.clone() } else { format!("*{e}") };
        let path = if own { i.p.clone() } else { self.samples.entry(key.clone()).or_insert_with(|| i.p.clone()).clone() };
        self.shot(p, Pic::Icon(key), &path, px, 0, a, faint, false);
    }

    /// true: картинка есть или вот-вот будет, другую искать не нужно.
    #[allow(clippy::too_many_arguments)]
    fn shot(&mut self, p: &mut Paint, pic: Pic, path: &str, px: u32, t: u64, a: R, faint: f32, thumb: bool) -> bool {
        let s = self.pics.entry(pic.clone()).or_insert_with(|| Shot { bmp: None, text: None, px: 0, t, born: Instant::now(), used: 0, bad: false });
        s.used = p.frame;
        if s.px < px || s.t != t {
            if !(s.bad && s.t == t) {
                self.wants.push(Ask { pic, path: path.into(), px, t });
            }
        }
        let Some((b, w, h)) = &s.bmp else { return !s.bad };
        let k = (a.w / *w as f32).min(a.h / *h as f32);
        let k = if thumb { k } else { k.min(1.0 / self.scale) };
        let (w, h) = (*w as f32 * k, *h as f32 * k);
        let to = r(a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, w, h);
        let come = (s.born.elapsed().as_secs_f32() / 0.18).min(1.0);
        self.live |= come < 1.0;
        p.image(b, to, if thumb { a.w * 0.06 } else { 0.0 }, faint * come);
        if thumb && faint >= 1.0 {
            p.border(to.grow(0.5), a.w * 0.06, 1.0, 0xffffff18);
        }
        true
    }

    /// Очередь картинок каждый кадр новая: то, что уже прокрутили, грузить незачем.
    fn ask_pics(&mut self) {
        let w = works(self.h);
        let mut q = w.queue.lock().unwrap();
        let wants = std::mem::take(&mut self.wants);
        let busy: Vec<_> = q.1.clone();
        q.0 = wants.into_iter().filter(|a| !busy.iter().any(|b| b.0 == a.pic && b.1 == a.px && b.2 == a.t)).collect();
        if !q.0.is_empty() {
            w.bell.notify_all();
        }
        drop(q);
        let now = self.p.as_ref().map_or(0, |p| p.frame);
        // большие картинки держим, только пока открыт просмотр
        self.pics.retain(|k, s| !matches!(k, Pic::Big(_) | Pic::Text(_)) || now.wrapping_sub(s.used) < 3);
        if self.pics.len() > 600 {
            self.pics.retain(|_, s| now.wrapping_sub(s.used) < 60);
        }
    }

    /// Готовые картинки из других потоков.
    pub fn take_pics(&mut self) {
        let done: Vec<Done> = std::mem::take(&mut *works(self.h).done.lock().unwrap());
        for (ask, got) in done {
            let Some(p) = &self.p else { return };
            let Some(s) = self.pics.get_mut(&ask.pic) else { continue };
            let fresh = s.bmp.is_none() && s.text.is_none();
            (s.px, s.t) = (ask.px, ask.t);
            match got {
                Got::Px(b, w, h) => match p.bitmap(&b, w, h) {
                    Ok(b) => (s.bmp, s.bad) = (Some((b, w, h)), false),
                    Err(_) => s.bad = true,
                },
                Got::Text(t) => s.text = Some(t),
                Got::None => {
                    s.bad = true;
                    // файл-образец этого вида уже удалён: возьмём другой
                    if let Pic::Icon(k) = &ask.pic {
                        if !std::path::Path::new(&ask.path).exists() && self.samples.remove(k).is_some() {
                            self.pics.remove(&ask.pic);
                            self.live = true;
                            continue;
                        }
                    }
                }
            }
            if fresh {
                s.born = Instant::now();
            }
            self.live = true;
        }
    }

    // ---------- главная ----------

    fn home(&mut self, p: &mut Paint, page: &mut Page, a: R, now: Instant, live: bool) {
        let (left, wide) = (a.x + 24.0, a.w - 48.0);
        let mut y = a.y + 20.0 - page.scroll.x;
        let start = y;
        let cols = |min: f32| ((wide + 10.0) / (min + 10.0)).floor().max(1.0);
        let head = |p: &mut Paint, text: &str, y: &mut f32, first: bool| {
            *y += if first { 0.0 } else { 22.0 };
            p.text(text, TEXT.size(170).bold(), r(left, *y, wide, 22.0), INK);
            *y += 33.0;
        };
        let cell = |i: usize, y: f32, min: f32, tall: f32| {
            let n = cols(min);
            let w = (wide - (n - 1.0) * 10.0) / n;
            r(left + (i % n as usize) as f32 * (w + 10.0), y + (i / n as usize) as f32 * (tall + 10.0), w, tall)
        };
        let end = |count: usize, min: f32, tall: f32| count.div_ceil(cols(min) as usize) as f32 * (tall + 10.0) - 10.0;
        head(p, t!("Папки", "Folders"), &mut y, true);
        for (i, (k, path)) in self.places.clone().iter().enumerate() {
            let b = cell(i, y, 150.0, 48.0);
            let id = Id::Tile(i as u16);
            self.tile(p, b, id, live);
            p.icon(shape(self.kind(path)), r(b.x + 14.0, b.y + 12.0, 24.0, 24.0), paint_of(k), 1.8);
            p.text(place_name(k), TEXT, r(b.x + 50.0, b.y, b.w - 62.0, b.h), INK);
            p.pop();
            if live {
                self.put_to(b, id, path, Some(path.clone()));
            }
        }
        y += end(self.places.len(), 150.0, 48.0);
        if !self.drives.is_empty() {
            head(p, t!("Диски", "Drives"), &mut y, false);
        }
        let grow = page.born.map_or(1.0, |t| if self.calm { 1.0 } else { ease((now - t).as_secs_f32() / 0.9) });
        self.live |= grow < 1.0;
        for i in 0..self.drives.len() {
            let b = cell(i, y, 248.0, 71.0);
            let id = Id::Tile(1000 + i as u16);
            self.tile(p, b, id, live);
            let d = &self.drives[i];
            let used = 1.0 - d.free as f32 / d.all as f32;
            let (name, path, more) = (d.title(), d.path.clone(), f!("свободно {} из {}", "{} free of {}", size(d.free), size(d.all)));
            p.icon(shape(self.kind(&path)), r(b.x + 14.0, b.y + 23.5, 24.0, 24.0), tint::acc(), 1.8);
            p.text(&name, TEXT, r(b.x + 50.0, b.y + 11.0, b.w - 64.0, 18.0), INK);
            let bar = r(b.x + 50.0, b.y + 37.0, b.w - 64.0, 4.0);
            p.fill(bar, 2.0, 0xffffff1c);
            p.fill(r(bar.x, bar.y, (bar.w * used * grow).max(4.0), 4.0), 2.0, if used > 0.9 { 0xff5d55ff } else { tint::acc() });
            p.text(&more, SMALL.num(), r(b.x + 50.0, b.y + 44.0, b.w - 64.0, 16.0), self.dim());
            p.pop();
            if live {
                self.put_to(b, id, &path, Some(path.clone()));
            }
        }
        if !self.drives.is_empty() {
            y += end(self.drives.len(), 248.0, 71.0);
        }
        if !page.recent.is_empty() {
            head(p, t!("Недавние файлы", "Recent files"), &mut y, false);
            let clock = Now::get();
            let age = page.turned.map_or(9.0, |t| (now - t).as_secs_f32());
            for (i, it) in page.recent.clone().iter().enumerate() {
                let b = cell(i, y, 230.0, 59.0);
                let id = Id::Recent(i as u16);
                let come = if self.calm { 1.0 } else { ease((age - i as f32 * 0.018) / 0.35) };
                self.live |= come < 1.0;
                let was = p.alpha;
                p.alpha = was * come;
                p.push((0.0, 0.0), (1.0, 1.0), (0.0, 10.0 * (1.0 - come)));
                self.tile(p, b, id, live);
                self.picture(p, it, r(b.x + 14.0, b.y + 13.5, 32.0, 32.0), 32.0, 1.0, false);
                p.text(&it.n, TEXT, r(b.x + 58.0, b.y + 11.0, b.w - 72.0, 18.0), INK);
                p.text(&clock.say(it.t), SMALL, r(b.x + 58.0, b.y + 31.0, b.w - 72.0, 16.0), self.dim());
                p.pop();
                p.pop();
                p.alpha = was;
                if live {
                    self.put_to(b, id, &it.p, None);
                }
            }
            y += end(page.recent.len(), 230.0, 59.0);
        }
        page.tall = y - start + 48.0;
        page.shown = true;
    }

    /// Плитка: чуть поднимается под мышью. После неё нужен `pop`.
    fn tile(&mut self, p: &mut Paint, b: R, id: Id, live: bool) {
        let (warm, k) = if live { (self.warmth(id), self.pressed(id, 0.97)) } else { (0.0, 1.0) };
        let over = self.over.as_ref().is_some_and(|o| o.el == Some(id));
        p.push(b.mid(), (k, k), (0.0, -2.0 * warm));
        p.fill(b, 16.0, if over { pick() } else { mix(FAINT, FILL, warm) });
        if over {
            p.border(b, 16.0, 1.5, tint::acc());
        }
    }

    // ---------- низ ----------

    fn foot(&mut self, p: &mut Paint, dt: f32) {
        let a = r(SIDE + 20.0, self.tall - FOOT, self.w - SIDE - 40.0, FOOT);
        let dim = self.dim();
        let (count, sum) = self.sum.clone();
        let mut x = a.x;
        for t in [count, sum] {
            if !t.is_empty() {
                p.text(&t, SMALL, r(x, a.y, a.right() - x, a.h), dim);
                x += p.wide(&t, SMALL) + 16.0;
            }
        }
        if self.page.zip.is_some() {
            let w = p.wide(t!("Извлечь всё", "Extract all"), SMALL) + 29.0;
            let b = r(a.right() - w, a.y + 2.0, w, 26.0);
            let k = self.pressed(Id::Unzip, 0.95);
            p.push(b.mid(), (k, k), (0.0, 0.0));
            p.fill(b, 13.0, mix(tint::acc(), mix(tint::acc(), 0xffffffff, 0.22), self.warmth(Id::Unzip)));
            p.text(t!("Извлечь всё", "Extract all"), SMALL.bold().mid(), b, DARK);
            p.pop();
            self.put(b, Id::Unzip);
        } else if !self.page.home {
            if !self.sel.is_empty() {
                p.text(t!("Пробел: быстрый просмотр", "Space: quick look"), SMALL.right(), r(x, a.y, a.right() - x, a.h), dim);
            }
        } else if let Some(on) = self.ours {
            let text = t!("Открывать папки здесь, а не в Проводнике Windows", "Open folders here, not in File Explorer");
            self.live |= self.switch.go(on as u8 as f32, dt, 18.0);
            let k = self.switch.x;
            let s = r(a.right() - 30.0, a.y + 6.0, 30.0, 18.0);
            p.fill(s, 9.0, mix(0xffffff26, tint::acc(), k));
            p.fill(r(s.x + 2.0 + 12.0 * k, s.y + 2.0, 14.0, 14.0), 7.0, 0xffffffff);
            let w = p.wide(text, SMALL);
            p.text(text, SMALL, r(s.x - 10.0 - w, a.y, w + 2.0, a.h), mix(dim, INK, self.warmth(Id::Ours)));
            self.put(r(s.x - 10.0 - w, a.y, w + 40.0, a.h), Id::Ours);
        }
    }

    // ---------- поверх всего ----------

    fn drop_mark(&mut self, p: &mut Paint, dt: f32) {
        let on = self.over.as_ref().is_some_and(|o| o.to.is_some());
        if self.over.as_ref().is_some_and(|o| o.el.is_none() && o.to.is_some()) {
            p.border(self.area().grow(-2.0), 16.0, 1.5, tint::acc());
        }
        self.live |= self.drop_k.go(on as u8 as f32, dt, 24.0);
        let k = self.drop_k.x;
        if k > 0.01 {
            let text = self.drop_text.clone();
            let w = p.wide(&text, TEXT.bold()) + 33.0;
            let b = r(SIDE + (self.w - SIDE - w) / 2.0, self.tall - 82.0 + 16.0 * (1.0 - k), w, 36.0);
            p.alpha = k;
            p.fill(b, 18.0, tint::acc());
            p.text(&text, TEXT.bold().mid(), b, DARK);
            p.alpha = 1.0;
        }
    }

    fn toast_(&mut self, p: &mut Paint, now: Instant) {
        let Some(t) = &self.toast else { return };
        let (text, act) = (t.text.clone(), t.act.as_ref().map(|a| a.0.clone()));
        let k = if now < t.until {
            let k = ease((now - t.born).as_secs_f32() / 0.42);
            if k >= 1.0 {
                let until = t.until;
                self.soon(until);
            }
            k
        } else {
            1.0 - (now - t.until).as_secs_f32() / 0.2
        };
        if k <= 0.0 {
            self.toast = None;
            return;
        }
        self.live |= k < 1.0;
        let room = self.w - SIDE - 60.0;
        let b_w = act.as_ref().map_or(0.0, |n| p.wide(n, TEXT) + 25.0);
        let tw = p.wide(&text, TEXT).min(room - b_w);
        let w = tw + 33.0 + if b_w > 0.0 { b_w + 4.0 } else { 0.0 };
        let b = r(SIDE + (self.w - SIDE - w) / 2.0, self.tall - 82.0 + 20.0 * (1.0 - k), w, 36.0);
        p.alpha = k;
        p.shadow(b, 18.0, 18.0, 6.0, 0x00000070);
        p.fill(b, 18.0, 0x2b2b31f7);
        p.border(b, 18.0, 1.0, 0xffffff1c);
        p.text(&text, TEXT, r(b.x + 16.0, b.y, tw + 1.0, b.h), INK);
        if let Some(n) = act {
            let c = r(b.right() - b_w - 5.0, b.y + 5.0, b_w, 26.0);
            p.fill(c, 13.0, mix(0xffffff24, 0xffffff3a, self.warmth(Id::Toast)));
            p.text(&n, TEXT.mid(), c, INK);
            self.put(c, Id::Toast);
        }
        p.alpha = 1.0;
    }

    fn menu_(&mut self, p: &mut Paint, now: Instant) {
        let Some(m) = self.menu.take() else { return };
        let k = match m.shut {
            None => ease((now - m.born).as_secs_f32() / 0.26),
            Some(t) => 1.0 - (now - t).as_secs_f32() / 0.12,
        };
        if k <= 0.0 {
            return;
        }
        self.live |= k < 1.0 || m.shut.is_some();
        let gap = |r: &Row| if r.text.is_empty() { 11.0 } else { 30.0 };
        let w = m.rows.iter().map(|x| p.wide(&x.text, TEXT) + if x.key.is_empty() { 0.0 } else { p.wide(x.key, SMALL) + 22.0 }).fold(182.0, f32::max) + 35.0;
        let h = m.rows.iter().map(gap).sum::<f32>() + 12.0;
        let x = m.x.min(self.w - w - 8.0).max(8.0);
        let y = if m.y + h > self.tall - 8.0 { (m.y - h).max(8.0) } else { m.y };
        let b = r(x, y, w, h);
        if m.shut.is_none() {
            self.put(r(0.0, 0.0, self.w, self.tall), Id::Wall);
            self.put(b, Id::Name); // щелчок по черте меню не закрывает
            self.hits.last_mut().unwrap().id = Id::Menu(u8::MAX);
        }
        let z = if m.shut.is_some() { 1.0 } else { 0.92 + 0.08 * k };
        p.alpha = (k * 1.6).min(1.0);
        p.push((m.x.clamp(x, x + w), m.y.clamp(y, y + h)), (z, z), (0.0, 0.0));
        p.shadow(b, 16.0, 30.0, 12.0, 0x00000090);
        p.fill(b, 16.0, 0x26262cfa);
        p.border(b, 16.0, 1.0, 0xffffff1a);
        let mut y = b.y + 6.0;
        for (i, x) in m.rows.iter().enumerate() {
            let a = r(b.x + 6.0, y, b.w - 12.0, gap(x));
            y += a.h;
            if x.text.is_empty() {
                p.fill(r(a.x + 11.0, a.y + 5.0, a.w - 22.0, 1.0), 0.0, 0xffffff14);
                continue;
            }
            let id = Id::Menu(i as u8);
            p.fill(a, 10.0, mix(0xffffff00, FILL, if m.at == Some(i) { 1.0 } else { self.warmth(id) }));
            p.text(&x.text, TEXT, r(a.x + 11.0, a.y, a.w - 22.0, a.h), if x.bad { 0xff8a84ff } else { INK });
            p.text(x.key, SMALL.right(), r(a.x + 11.0, a.y, a.w - 22.0, a.h), self.dim());
            if m.shut.is_none() {
                self.put(a, id);
            }
        }
        p.pop();
        p.alpha = 1.0;
        self.menu = Some(m);
    }

    /// Подсказка: появляется, если задержать мышь.
    fn tip(&mut self, p: &mut Paint, now: Instant) {
        if self.press.is_some() || self.over.is_some() || self.menu.is_some() {
            return;
        }
        let Some(h) = self.hits.iter().rev().find(|h| h.a.has(self.mouse.0, self.mouse.1)) else { return };
        // длинное имя, которое не поместилось, показываем целиком
        let full = match h.id {
            Id::Row(n) if !self.page.grid => self.page.items.get(n as usize).filter(|i| p.wide(&i.n, TEXT) > self.area().w - 20.0 - 298.0).map(|i| i.n.clone()),
            Id::Row(n) => self.page.items.get(n as usize).filter(|i| p.wide(&i.n, name_style(true)) > (h.a.w - 12.0) * 1.8).map(|i| i.n.clone()),
            _ => Some(h.tip.clone()).filter(|t| !t.is_empty()),
        };
        let (Some(text), a) = (full, h.a) else { return };
        let due = self.hot_at + Duration::from_millis(650);
        if now < due {
            return self.soon(due);
        }
        let k = ((now - due).as_secs_f32() / 0.14).min(1.0);
        self.live |= k < 1.0;
        let w = p.wide(&text, SMALL).min(self.w - 40.0);
        let b_w = w + 21.0;
        let y = if a.bottom() + 34.0 > self.tall { a.y - 32.0 } else { a.bottom() + 6.0 };
        let b = r((self.mouse.0 - 12.0).clamp(8.0, (self.w - b_w - 8.0).max(8.0)), y, b_w, 26.0);
        p.alpha = k;
        p.shadow(b, 10.0, 10.0, 4.0, 0x00000070);
        p.fill(b, 10.0, 0x34343bfa);
        p.border(b, 10.0, 1.0, 0xffffff18);
        p.text(&text, SMALL, r(b.x + 10.0, b.y, w + 1.0, b.h), INK);
        p.alpha = 1.0;
    }

    fn preview(&mut self, p: &mut Paint, dt: f32, now: Instant) {
        let Some(mut l) = self.look.take() else { return };
        let k = match l.shut {
            None => if self.calm { 1.0 } else { ease((now - l.born).as_secs_f32() / 0.42) },
            Some(t) => 1.0 - (now - t).as_secs_f32() / 0.18,
        };
        if k <= 0.0 {
            return;
        }
        self.live |= k < 1.0 || l.shut.is_some();
        let all = r(0.0, 0.0, self.w, self.tall);
        p.alpha = k;
        p.fill(all, 0.0, 0x0a0a0cb0);
        let b = r(60.0, 36.0, self.w - 120.0, self.tall - 72.0);
        let open = l.shut.is_none();
        if open {
            self.put(all, Id::Wall);
            self.put(b, Id::Look);
            p.alpha = (k * 2.4).min(1.0);
            let part = |from: f32, to: f32| from + (to - from) * k;
            p.push((b.x, b.y), (part(l.from.w / b.w, 1.0), part(l.from.h / b.h, 1.0)), (part(l.from.x - b.x, 0.0), part(l.from.y - b.y, 0.0)));
        } else {
            p.push(b.mid(), (0.96 + 0.04 * k, 0.96 + 0.04 * k), (0.0, 0.0));
        }
        p.shadow(b, 22.0, 44.0, 18.0, 0x000000a0);
        p.fill(b, 22.0, 0x1c1c21ff);
        p.border(b, 22.0, 1.0, 0xffffff17);
        let i = l.item.clone();
        let clock = Now::get();
        let go_w = p.wide(t!("Открыть", "Open"), TEXT.bold()) + 31.0;
        let x = r(b.right() - 46.0, b.y + 12.0, 32.0, 32.0);
        let go = r(x.x - 12.0 - go_w, b.y + 13.0, go_w, 30.0);
        p.text(&i.n, TEXT.size(150).bold(), r(b.x + 20.0, b.y + 10.0, go.x - b.x - 36.0, 20.0), INK);
        p.text(&[if i.dir { t!("Папка", "Folder").into() } else { size(i.s) }, clock.say(i.t)].join(", "), SMALL, r(b.x + 20.0, b.y + 30.0, go.x - b.x - 36.0, 16.0), self.dim());
        p.fill(go, 15.0, mix(tint::acc(), mix(tint::acc(), 0xffffffff, 0.22), self.warmth(Id::LookOpen)));
        p.text(t!("Открыть", "Open"), TEXT.bold().mid(), go, DARK);
        p.fill(x, 16.0, mix(0xffffff00, FILL, self.warmth(Id::LookShut)));
        p.icon(CROSS, x.grow(-7.0), INK, 1.8);
        if open {
            self.put(go, Id::LookOpen);
            self.put(x, Id::LookShut);
        }
        let v = r(b.x + 16.0, b.y + 56.0, b.w - 32.0, b.h - 72.0);
        l.tall = 0.0;
        self.inside(p, &i, v, &mut l, dt);
        p.pop();
        p.alpha = 1.0;
        self.look = Some(l);
    }

    /// Содержимое просмотра: картинка, начало текста или большой значок.
    fn inside(&mut self, p: &mut Paint, i: &Rc<Item>, v: R, l: &mut Look, dt: f32) {
        let mid = |side: f32| r(v.x + (v.w - side) / 2.0, v.y + (v.h - side) / 2.0, side, side);
        if i.dir {
            return p.folder(mid(128.0), 1.0);
        }
        let e = ext(&i.n);
        let far = i.f & 4 != 0 || self.page.zip.is_some();
        if PIC.contains(&e.as_str()) && !far {
            let px = ((v.w.max(v.h) * self.scale / 256.0).ceil() as u32 * 256).min(2048);
            let key = Pic::Big(i.p.clone());
            let bad = self.pics.get(&key).is_some_and(|s| s.bad);
            if !bad {
                // сначала видна маленькая миниатюра из списка, большая заменит её на том же месте
                let now = p.frame;
                let s = self.pics.entry(key.clone()).or_insert_with(|| Shot { bmp: None, text: None, px: 0, t: i.t, born: Instant::now(), used: now, bad: false });
                s.used = now;
                if s.px != px || s.t != i.t {
                    self.wants.push(Ask { pic: key, path: i.p.clone(), px, t: i.t });
                }
                let small = s.bmp.is_none();
                if let Some((b, w, h)) = if small { self.pics.get(&Pic::Thumb(i.p.clone())).and_then(|s| s.bmp.as_ref()) } else { s.bmp.as_ref() } {
                    let k = (v.w / *w as f32).min(v.h / *h as f32);
                    let k = if small || *w.max(h) as f32 > 256.0 { k } else { k.min(1.0 / self.scale) };
                    let (w, h) = (*w as f32 * k, *h as f32 * k);
                    p.image(b, r(v.x + (v.w - w) / 2.0, v.y + (v.h - h) / 2.0, w, h), 10.0, 1.0);
                }
                return;
            }
        }
        if !far {
            let key = Pic::Text(i.p.clone());
            let s = self.pics.entry(key.clone()).or_insert_with(|| Shot { bmp: None, text: None, px: 0, t: i.t, born: Instant::now(), used: 0, bad: false });
            s.used = p.frame;
            if s.px != 1 || s.t != i.t {
                self.wants.push(Ask { pic: key, path: i.p.clone(), px: 1, t: i.t });
            }
            if let Some(t) = &s.text {
                let mut t = if t.is_empty() { t!("Файл пуст", "The file is empty").to_string() } else { t.clone() };
                if i.s > 65536 {
                    t.push_str(t!("\n\n… показано начало файла", "\n\n… this is the beginning of the file"));
                }
                p.fill(v, 14.0, 0x0f0f12ff);
                let s = S { size: 130, weight: 400, align: Align::Left, mono: true, num: false, show: false, lines: 0 };
                let (w, inner) = (v.w - 40.0, r(v.x, v.y + 6.0, v.w, v.h - 12.0));
                let tall = p.measure(&t, s, w).1 + 16.0;
                l.tall = (tall - inner.h).max(0.0);
                l.to = l.to.clamp(0.0, l.tall);
                self.live |= l.scroll.go(l.to, dt, 30.0);
                p.clip(inner);
                if let Some(w) = p.words(&t, s, w, 10_000.0, 0) {
                    p.layout(&w, v.x + 18.0, inner.y + 8.0 - l.scroll.x, 0xe3e3e8ff);
                }
                p.unclip();
                if l.tall > 0.0 {
                    let len = (inner.h * inner.h / tall).max(36.0);
                    p.fill(r(v.right() - 9.0, inner.y + (inner.h - len) * l.scroll.x / l.tall, 4.0, len), 2.0, 0xffffff30);
                }
                return;
            }
            if !s.bad {
                return;
            }
        }
        self.picture(p, i, mid(128.0), 256.0 / self.scale, 1.0, self.page.zip.is_some());
    }
}
