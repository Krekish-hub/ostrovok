//! Полка: файлы, которые положили на островок.
use super::launch::{caption, cut, Slide};
use super::ui::{fade, PLAIN};
use super::*;
use crate::paint::{r, R, S, TEXT};
use crate::lang::{many, point};
use crate::shelf::{BOX, PAD};
use std::collections::HashMap;

/// Плитки по четыре в ряд, видно два ряда. Шаг больше плитки на промежуток.
const COLS: usize = 4;
const CELL: (f32, f32) = (90.5, 80.0);
const STEP: (f32, f32) = (96.5, 86.0);
/// Больше файлов полка не держит: старые уходят.
const MOST: usize = 40;

const NAME: S = TEXT.size(115).mid();
const CROSS: &str = "m5 5 14 14M19 5 5 19";
const TRAY: &str = "M12 3.5v10M8 9.5l4 4 4-4M4 14v4a2.5 2.5 0 0 0 2.5 2.5h11A2.5 2.5 0 0 0 20 18v-4";

/// Дела на потом.
const BACK: u8 = 0;
const LEFT: u8 = 1;
const FOLD: u8 = 2;

struct File {
    path: String,
    name: String,
    /// Имя картинки в `Isle::pics`.
    pic: String,
    dir: bool,
    size: f64,
    /// Файла на диске больше нет.
    gone: bool,
    /// Его сейчас уносят.
    lift: bool,
    /// Имя кнопки: своё у каждого файла, чтобы переезд на новое место не сбивал её переходы.
    key: usize,
    slide: Option<Slide>,
    /// Прилетел на полку; уходит с неё: с какого времени.
    born: Option<f64>,
    left: Option<f64>,
}

#[derive(Default)]
pub struct Shelf {
    /// К островку несут файл.
    pub hint: bool,
    /// Файл уносят наружу: окно не должно заслонять то, что под ним.
    pub out: bool,
    files: Vec<File>,
    next: usize,
    roll: ui::Roller,
    /// До какого времени что-то движется.
    until: f64,
    /// Кнопку «Тянуть все» нажали: качнулась, показывая, что её тянут.
    nod: f64,
    /// Сейчас положили отчёт или файл с видом: подсказать, что с ним делать.
    report: bool,
    style: bool,
}

fn slot(n: usize) -> (f32, f32) {
    ((n % COLS) as f32 * STEP.0, (n / COLS) as f32 * STEP.1)
}

/// «D:\Фото\лето.jpg» -> «лето.jpg», «D:\» -> «D:».
fn last(path: &str) -> &str {
    path.split(['\\', '/']).filter(|s| !s.is_empty()).last().unwrap_or(path)
}

/// Что написать вместо картинки.
fn label(name: &str, dir: bool) -> String {
    match name.rsplit_once('.') {
        _ if dir => t!("Папка", "Folder").into(),
        Some((_, e)) => e.chars().take(4).flat_map(char::to_uppercase).collect(),
        None => t!("Файл", "File").into(),
    }
}

pub(super) fn weigh(mut b: f64) -> String {
    let mut n = 0;
    while b >= 1000.0 && n < 4 {
        b /= 1024.0;
        n += 1;
    }
    let t = if n > 0 && b < 10.0 { point(format!("{b:.1}")) } else { format!("{:.0}", b.round()) };
    format!("{t} {}", [t!("Б", "B"), t!("КБ", "KB"), t!("МБ", "MB"), t!("ГБ", "GB"), t!("ТБ", "TB")][n])
}

/// «3 объекта, 4,2 МБ». Размер папок не считаем.
fn info(files: &[File]) -> String {
    let (n, size) = (files.len(), files.iter().filter(|f| !f.dir).map(|f| f.size).sum::<f64>());
    let much = if size > 0.0 { format!(", {}", weigh(size)) } else { String::new() };
    format!("{n} {}{much}", many(n, t!("объект", "item"), t!("объекта", "items"), t!("объектов", "items")))
}

impl Isle {
    /// Настройка `files`: что лежало на полке.
    pub(super) fn shelf_kept(&mut self, v: &Value) {
        self.shelf.files.clear();
        self.shelf_add(crate::shelf::paths(&json!({"paths": v})), false);
    }

    /// Сообщения `drop`, `file`, `gone`, `dragged`.
    pub(super) fn shelf_heard(&mut self, v: &Value) {
        let paths = || crate::shelf::paths(v);
        match v["t"].as_str().unwrap_or("") {
            "drop" => {
                (self.shelf.report, self.shelf.style) = (v["report"] == true, v["style"] == true);
                if self.shelf.report {
                    self.report_says(None, 0.0);
                    // прежний отчёт уже стёрт
                    self.shelf.files.retain(|f| !f.path.contains(crate::log::REPORTS));
                }
                self.shelf_add(paths(), true);
            }
            "file" => {
                if let Some(f) = self.shelf.files.iter_mut().find(|f| v["path"] == *f.path) {
                    if let Some(name) = v["name"].as_str() {
                        f.name = name.into();
                    }
                    (f.dir, f.gone, f.size) = (v["dir"] == true, v["gone"] == true, v["size"].as_f64().unwrap_or(0.0));
                }
            }
            "gone" => {
                let gone = paths();
                self.shelf.files.iter_mut().for_each(|f| f.gone = gone.contains(&f.path));
            }
            // если курсор ушёл, Windows скажет об этом раньше
            "dragged" => {
                self.shelf.files.iter_mut().for_each(|f| f.lift = false);
                (self.shelf.out, self.shelf.report, self.shelf.style) = (false, false, false);
                self.later(Due::Own(Part::Shelf, BACK), 0.09);
            }
            _ => {}
        }
        self.live = true;
    }

    /// Открыли полку: программа проверит, на месте ли файлы.
    pub(super) fn shelf_check(&mut self) {
        if !self.shelf.files.is_empty() {
            let paths: Vec<_> = self.shelf.files.iter().map(|f| &f.path).collect();
            self.ask(json!({"t": "shelf", "do": "check", "paths": paths}));
        }
    }

    /// Сколько файлов и сколько из них получается рядов по четыре.
    pub(super) fn shelf_count(&self) -> usize {
        self.shelf.files.len()
    }
    pub(super) fn shelf_rows(&self) -> usize {
        self.shelf_count().div_ceil(COLS)
    }

    /// Список сменился: запомнить, поправить высоту и прокрутку, забыть лишние картинки.
    fn shelf_changed(&mut self) {
        let files = &self.shelf.files;
        self.pics.keep(|id| !id.starts_with("file:") || files.iter().any(|f| f.pic == id));
        let rows = self.shelf_rows();
        self.shelf.roll.fit(rows.saturating_sub(2) as f32 * STEP.1);
        let paths: Vec<_> = self.shelf.files.iter().map(|f| &f.path).collect();
        self.store("files", json!(paths));
        self.go();
    }

    /// Где сейчас виден каждый файл, вместе с прокруткой и движением.
    fn shelf_seats(&self) -> HashMap<usize, (f32, f32)> {
        let l = &self.shelf;
        l.files.iter().enumerate().map(|(n, f)| {
            let ((x, y), (dx, dy)) = (slot(n), Slide::now(&f.slide, self.now).0);
            (f.key, (x + dx, y + dy - l.roll.x()))
        }).collect()
    }

    /// Соседи плавно переезжают с прежних мест на новые.
    fn shelf_move(&mut self, was: HashMap<usize, (f32, f32)>) {
        if self.still || !self.open || self.tab != Tab::Shelf {
            return;
        }
        let (now, y) = (self.now, self.shelf.roll.x());
        for (n, f) in self.shelf.files.iter_mut().enumerate() {
            let to = slot(n);
            f.slide = was.get(&f.key).and_then(|w| Slide::new(*w, (to.0, to.1 - y), now, 0.42, 1.0));
        }
        self.shelf.until = self.shelf.until.max(now + 0.42);
    }

    /// Положить файлы в начало. `fresh`: их принесли сейчас, а не вспомнили при запуске.
    fn shelf_add(&mut self, paths: Vec<String>, fresh: bool) {
        let was = self.shelf_seats();
        let mut new: Vec<File> = Vec::new();
        for path in paths {
            if path.is_empty() || self.shelf.files.iter().chain(&new).any(|f| f.path == path) {
                continue;
            }
            self.shelf.next += 1;
            let born = (fresh && !self.still && new.len() < 8).then(|| self.now + 0.09 + new.len() as f64 * 0.045);
            new.push(File { name: last(&path).into(), pic: format!("file:{path}"), path, dir: false, size: 0.0, gone: false, lift: false, key: self.shelf.next, slide: None, born, left: None });
        }
        let ask: Vec<_> = new.iter().map(|f| f.path.clone()).collect();
        if let Some(t) = new.iter().filter_map(|f| f.born).reduce(f64::max) {
            self.shelf.until = self.shelf.until.max(t + 0.52);
        }
        self.shelf.files.splice(0..0, new);
        self.shelf.files.truncate(MOST);
        if fresh {
            self.shelf.roll.home();
            self.shelf_move(was);
            self.shelf_changed();
        } else {
            self.shelf.roll.fit(self.shelf_rows().saturating_sub(2) as f32 * STEP.1);
        }
        if !ask.is_empty() {
            self.ask(json!({"t": "shelf", "do": "info", "paths": ask}));
        }
    }

    /// Положить один файл, не открывая полку.
    pub(super) fn shelf_take(&mut self, path: &str) {
        self.shelf_add(vec![path.into()], true);
    }

    /// Убрать с полки: плитки сжимаются по очереди, потом соседи занимают их места.
    fn shelf_drop(&mut self, one: Option<usize>) {
        let (now, mut n) = (self.now, 0);
        for f in self.shelf.files.iter_mut().filter(|f| f.left.is_none() && one.is_none_or(|k| f.key == k)) {
            f.left = Some(now + n.min(8) as f64 * 0.025);
            n += 1;
        }
        if n == 0 {
            return;
        }
        if self.still {
            return self.shelf_leave();
        }
        let long = (n - 1).min(8) as f64 * 0.025 + 0.17;
        self.shelf.until = self.shelf.until.max(now + long);
        self.later(Due::Own(Part::Shelf, LEFT), long);
    }

    fn shelf_leave(&mut self) {
        let was = self.shelf_seats();
        self.shelf.files.retain(|f| f.left.is_none());
        self.shelf_move(was);
        self.shelf_changed();
    }

    pub(super) fn shelf_due(&mut self, n: u8) {
        match n {
            // файл унесли, снова считаем, что курсор над островком
            BACK => self.hover(true),
            LEFT => self.shelf_leave(),
            // файл уже в руке у Windows: островок сворачивается, чтобы не мешать
            FOLD => {
                self.open = false;
                self.hover(false);
                self.go();
            }
            _ => {}
        }
    }

    pub(super) fn shelf_step(&mut self, dt: f32) -> bool {
        self.shelf.roll.step(if self.still { 1.0 } else { dt }) | (self.now < self.shelf.until)
    }

    // ---------- мышь ----------

    pub(super) fn shelf_click(&mut self, k: Key) {
        match k.1 {
            "tile" => {
                if let Some(f) = self.shelf.files.iter().find(|f| f.key == k.2 && !f.gone) {
                    let look = style::is(&f.path);
                    self.ask(if look { json!({"t": "style", "open": f.path}) } else { json!({"t": "shelf", "do": "open", "paths": [f.path]}) });
                }
            }
            "off" => self.shelf_drop(Some(k.2)),
            "clear" => self.shelf_drop(None),
            // эту кнопку тянут, а не нажимают
            "all" if !self.still => {
                self.shelf.nod = self.now;
                self.shelf.until = self.shelf.until.max(self.now + 0.42);
            }
            _ => {}
        }
    }

    /// Тянут с полки: дальше перетаскивание ведёт Windows.
    pub(super) fn shelf_carry(&mut self, k: Key, what: Carry, _at: (f32, f32)) {
        if what != Carry::Start {
            return;
        }
        let mut paths = Vec::new();
        for f in self.shelf.files.iter_mut().filter(|f| !f.gone && f.left.is_none() && (k.1 == "all" || f.key == k.2)) {
            f.lift = true;
            paths.push(f.path.clone());
        }
        if paths.is_empty() {
            return;
        }
        self.unhand();
        self.shelf.out = true;
        self.ask(json!({"t": "shelf", "do": "drag", "paths": paths}));
        self.later(Due::Own(Part::Shelf, FOLD), 0.16);
    }

    /// Щелчок колеса прокручивает 100 точек, как в браузере.
    pub(super) fn shelf_scroll(&mut self, _k: Key, d: f32) {
        self.shelf.roll.turn(-d / 1.2);
    }

    // ---------- рисунок ----------

    pub(super) fn shelf_page(&mut self, p: &mut Paint, a: R) {
        let count = self.shelf.files.len();
        if count == 0 {
            // со входом в буфер обмена всё стоит чуть выше: ему нужно место внизу
            let up = if self.clip_on() { 9.0 } else { 0.0 };
            p.icon(TRAY, r(a.x + a.w / 2.0 - 13.0, a.y + 19.8 - up, 26.0, 26.0), DIM, 1.8);
            p.text(t!("Перетащите сюда файлы, чтобы они были под рукой", "Drag files here to keep them at hand"), TEXT.mid(), r(a.x, a.y + 55.3 - up, a.w, 17.0), DIM);
            if up > 0.0 {
                let w = p.exact(t!("Буфер обмена", "Clipboard"), TEXT) + 30.0;
                self.pill(p, Key(Part::Clip, "open", 0), r(a.x + (a.w - w) / 2.0, a.y + 84.0, w, 32.0), t!("Буфер обмена", "Clipboard"), PLAIN);
            }
            return;
        }
        let view = r(a.x - 6.0, a.y, a.w + 12.0, self.shelf_rows().min(2) as f32 * STEP.1 - 6.0);
        let ring = self.ui.tw(Key(Part::Shelf, "ring", 0), 0, self.over as u8 as f32, 0.25, EASE);
        if ring > 0.0 {
            p.border(view.grow(1.5), 15.5, 1.5, fade(self.look.shelf, ring));
        }
        if self.shelf.roll.long() {
            self.ui.hit(view, Key(Part::Shelf, "list", 0), Kind::Scroll);
        }
        // прокрутка стоит на целых точках экрана: картинки и буквы не мылятся
        let shift = p.snap(self.shelf.roll.x());
        p.clip(view);
        for n in 0..count {
            self.shelf_tile(p, n, shift, view);
        }
        p.unclip();
        let y = view.bottom() + 10.0;
        let mut right = a.right();
        if count > 1 {
            let (key, w) = (Key(Part::Shelf, "all", 0), p.exact(t!("Тянуть все", "Drag all"), TEXT) + 30.0);
            let b = r(right - w, y + 1.0, w, 32.0);
            // вниз на 5 точек и обратно
            let t = bend(OUT, ((self.now - self.shelf.nod) / 0.42) as f32);
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, 10.0 * t.min(1.0 - t)));
            self.pill(p, key, b, t!("Тянуть все", "Drag all"), PLAIN);
            p.pop();
            self.ui.hit(b, key, Kind::Carry);
            right -= w + 8.0;
        }
        let w = p.exact(t!("Очистить", "Clear"), TEXT) + 30.0;
        self.pill(p, Key(Part::Shelf, "clear", 0), r(right - w, y + 1.0, w, 32.0), t!("Очистить", "Clear"), PLAIN);
        if self.clip_on() {
            right -= 40.0;
            self.clip_door(p, (right - w + 16.0, y + 17.0), 32.0);
        }
        let words = if self.shelf.report { t!("Перетащите отчёт в чат", "Drag the report into the chat").into() } else if self.shelf.style { t!("Перетащите файл другу в чат", "Drag the file into a chat with a friend").into() } else { info(&self.shelf.files) };
        p.text(&words, TEXT, r(a.x, y - 0.4, right - w - 8.0 - a.x, 34.0), DIM);
    }

    fn shelf_tile(&mut self, p: &mut Paint, n: usize, shift: f32, view: R) {
        let (now, was, f) = (self.now, p.alpha, &self.shelf.files[n]);
        let ((x, y), ((dx, dy), _)) = (slot(n), Slide::now(&f.slide, now));
        let a = r(view.x + x + dx, view.y + y + dy - shift, CELL.0, CELL.1);
        // прилетает сверху и вырастает, уходит, сжимаясь
        let (mut size, mut drop, mut seen) = (1.0, 0.0, 1.0);
        if let Some(t) = f.born.filter(|_| !self.still) {
            let k = bend([0.3, 1.35, 0.4, 1.0], ((now - t) / 0.52) as f32);
            (size, drop, seen) = (0.5 + 0.5 * k, -34.0 * (1.0 - k), k.min(1.0));
        }
        if let Some(t) = f.left {
            let k = bend(EASE_IN, ((now - t) / 0.17) as f32);
            (size, seen) = (size * (1.0 - 0.5 * k), seen * (1.0 - k));
        }
        if a.y + drop >= view.bottom() || a.bottom() <= view.y || seen <= 0.004 {
            return;
        }
        let (key, off) = (Key(Part::Shelf, "tile", f.key), Key(Part::Shelf, "off", f.key));
        if f.left.is_none() {
            self.ui.hit(cut(a, view), key, Kind::Carry);
            self.ui.hit(cut(r(a.right() - 24.0, a.y + 4.0, 20.0, 20.0), view), off, Kind::Push);
        }
        let mine = |k: Option<Key>| k == Some(key) || k == Some(off);
        let down = mine(self.ui.held);
        let over = mine(self.ui.over) && (self.ui.held.is_none() || down);
        let hot = self.ui.tw(key, 0, over as u8 as f32, 0.2, EASE);
        let faint = self.ui.tw(key, 1, if f.gone { 0.4 } else if f.lift { 0.35 } else { 1.0 }, 0.2, EASE);
        let to = if down { (0.94, 0.0) } else if over { (1.04, -2.0) } else { (1.0, 0.0) };
        let (k, up) = (self.ui.tw(key, 2, to.0, 0.35, OUT), self.ui.tw(key, 3, to.1, 0.35, OUT));
        p.alpha = was * seen * faint;
        p.push(a.mid(), (size, size), (0.0, drop));
        p.fill(a, 12.0, fade(0xffffff14, hot));

        let b = r(a.x + 6.0, a.y + 7.0, BOX.0, BOX.1);
        p.push(b.mid(), (k, k), (0.0, up));
        if let Some((_, w, h)) = self.pics.pic(&f.pic).map(|p| &**p) {
            // вместе с полем под тень картинка вписана в место, которое больше на то же поле
            let (b, w, h) = (b.grow(PAD), *w as f32, *h as f32);
            let z = (b.w / w).min(b.h / h);
            let (w, h) = (w * z, h * z);
            if let Some(pic) = self.pics.at(p, &f.pic, h) {
                p.image(&pic, r(p.snap(b.mid().0 - w / 2.0), p.snap(b.mid().1 - h / 2.0), w, h), 0.0, 1.0);
            }
        } else {
            let t = label(&f.name, f.dir);
            let s = TEXT.size(110).bold();
            let w = (p.exact(&t, s) + 12.0).max(36.0);
            let b = r(b.mid().0 - w / 2.0, b.y + 1.0, w, 44.0);
            if !p.plain {
                p.cast(r(b.x, b.y + 2.0, b.w, b.h), 7.0, 2.5, 0.533);
            }
            p.fill(b, 7.0, 0x2c2c30ff);
            p.text(&t, s.mid(), r(b.x, b.y - 0.6, b.w, b.h), DIM);
        }
        p.pop();
        let t = r(a.x + 6.0, a.y + 55.7, a.w - 12.0, 15.0);
        caption(p, &f.name, NAME, t, 0.0);
        if f.gone {
            let w = p.exact(&f.name, TEXT.size(115)).min(t.w);
            p.fill(r(t.mid().0 - w / 2.0, p.snap(t.y + 8.0), w, (p.scale * 0.8).round().max(1.0) / p.scale), 0.0, INK);
        }
        let (k, size) = (self.ui.tw(off, 0, over as u8 as f32, 0.15, EASE), self.ui.tw(off, 1, if over { 1.0 } else { 0.6 }, 0.3, OUT));
        if k > 0.004 {
            let b = r(a.right() - 24.0, a.y + 4.0, 20.0, 20.0);
            let hot = self.ui.warm(off);
            p.alpha *= k;
            p.push(b.mid(), (size, size), (0.0, 0.0));
            p.fill(b, 10.0, mix(0x48484dff, WARN, hot));
            p.icon(CROSS, b.grow(-5.0), INK, 1.8);
            p.pop();
        }
        p.pop();
        p.alpha = was;
    }

    #[cfg(debug_assertions)]
    pub(super) fn shelf_report(&self) -> Value {
        let l = &self.shelf;
        json!({
            "files": l.files.iter().map(|f| json!({"path": f.path, "name": f.name, "key": f.key, "gone": f.gone, "lift": f.lift, "left": f.left.is_some(), "pic": self.pics.has(&f.pic)})).collect::<Vec<_>>(),
            "info": info(&l.files), "scroll": l.roll.x(), "out": l.out, "hint": l.hint,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!([0.0, 999.0, 1000.0, 1536.0, 10240.0, 5e6, 3e12].map(weigh), ["0 Б", "999 Б", "1,0 КБ", "1,5 КБ", "10 КБ", "4,8 МБ", "2,7 ТБ"]);
        assert_eq!([1, 2, 5, 11, 12, 21, 22, 25, 111].map(|n| many(n, "а", "б", "в")), ["а", "б", "в", "в", "в", "а", "б", "в", "в"]);
        assert_eq!([label("Отчёт.docx", false), label("фото.jpeg", false), label("README", false), label("a.b", true)], ["DOCX", "JPEG", "Файл", "Папка"]);
        assert_eq!([last("D:\\Фото\\лето.jpg"), last("D:\\"), last("C:/a/b/")], ["лето.jpg", "D:", "b"]);
    }

    fn isle() -> Isle {
        Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, &Map::new(), Box::new(|_| {}), false)
    }
    fn names(i: &Isle) -> Vec<&str> {
        i.shelf.files.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn still() {
        // анимации в Windows выключены: всё сразу на месте
        let mut i = isle();
        i.still = true;
        i.heard(&json!({"t": "drop", "paths": ["C:\\а", "C:\\б"]}));
        assert!(i.shelf.files.iter().all(|f| f.born.is_none() && f.slide.is_none()));
        i.shelf_drop(Some(i.shelf.files[0].key));
        assert!(!i.shelf_step(0.004));
        assert_eq!(names(&i), ["б"]);
    }

    #[test]
    fn adding() {
        let mut i = isle();
        i.heard(&json!({"t": "drop", "paths": ["C:\\а.txt", "C:\\б.txt", "C:\\а.txt"]}));
        assert_eq!((names(&i), i.open, i.tab), (vec!["а.txt", "б.txt"], true, Tab::Shelf));
        i.heard(&json!({"t": "drop", "paths": ["C:\\в.txt", "C:\\б.txt"]}));
        assert_eq!(names(&i), ["в.txt", "а.txt", "б.txt"], "новые впереди, повтор не добавляется");
        assert_eq!(i.pref("files"), &json!(["C:\\в.txt", "C:\\а.txt", "C:\\б.txt"]));
        i.heard(&json!({"t": "file", "path": "C:\\а.txt", "name": "а.txt", "size": 2048, "dir": false}));
        i.heard(&json!({"t": "gone", "paths": ["C:\\б.txt"]}));
        assert_eq!((info(&i.shelf.files), i.shelf.files[2].gone), ("3 объекта, 2,0 КБ".into(), true));
        i.shelf_drop(Some(i.shelf.files[0].key));
        assert_eq!(i.shelf_count(), 3, "сначала сжимается");
        i.shelf_leave();
        assert_eq!(names(&i), ["а.txt", "б.txt"]);
        i.heard(&json!({"t": "drop", "paths": (0..60).map(|n| format!("C:\\{n}")).collect::<Vec<_>>()}));
        assert_eq!((i.shelf_count(), i.shelf_rows()), (MOST, 10));
    }
}
