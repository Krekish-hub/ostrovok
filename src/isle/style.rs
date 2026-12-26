//! Вид одним файлом: собрать свой, отдать другу, надеть чужой.
//! В файле только выбор из готовых списков. Чужой файл читаем по этим же спискам: лишнее и испорченное пропускаем.
use super::options::WALLS;
use super::pops::Mode;
use super::yard::{KINDS, WEARS};
use super::*;
use crate::wall::own::ID;
use std::path::{Path, PathBuf};

/// Окончание файла. Его же знает установщик.
pub const EXT: &str = ".ostrov";
const MARK: &str = "вид островка";
/// Наш файл занимает полкилобайта: больше этого читать незачем.
const MOST: u64 = 64 * 1024;

/// Из чего состоит вид: сколько вариантов у каждой настройки. Размера нет: он зависит от экрана.
pub(super) const LOOK: [(&str, u64); 6] = [("bg", 7), ("acc", 7), ("form", 2), ("round", 2), ("light", 3), ("move", 3)];

pub fn is(path: &str) -> bool {
    path.to_lowercase().ends_with(EXT)
}

/// Складывает вид в файл. Лежит он в папке островка, наружу его уносит сам человек.
pub fn save(v: &Value) -> Option<PathBuf> {
    let dir = crate::sys::data_dir().join("looks");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(f!("Мой островок{EXT}", "My island{EXT}"));
    std::fs::write(&path, serde_json::to_string_pretty(v).ok()?).ok()?;
    Some(path)
}

/// Читает файл. Ответ островку: `v` вид или `bad`, если это не он.
pub fn open(path: &str) -> Value {
    use std::io::Read;
    let read = || {
        let mut text = Vec::new();
        std::fs::File::open(path).ok()?.take(MOST).read_to_end(&mut text).ok()?;
        clean(&serde_json::from_slice(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text)).ok()?)
    };
    let name = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match read() {
        Some(v) => json!({"t": "style", "v": v, "name": name}),
        None => json!({"t": "style", "bad": true}),
    }
}

/// Вид из файла: только наш и только то, что умеем.
fn clean(v: &Value) -> Option<Value> {
    if v["это"] == MARK { sift(v) } else { None }
}

/// Оставляет только то, что умеем сами. Через это же сито проходят и темы из настроек, см. `looks.rs`.
pub(super) fn sift(v: &Value) -> Option<Value> {
    let mut new = json!({});
    for (k, all) in LOOK {
        if let Some(n) = v["look"][k].as_u64().filter(|n| *n < all) {
            new["look"][k] = json!(n);
        }
    }
    if let Some(n) = v["dock"]["grow"].as_u64().filter(|n| *n < 3) {
        new["dock"]["grow"] = json!(n);
    }
    let one = |v: &Value, all: &[&'static str]| all.iter().find(|k| *v == **k).copied();
    if let Some(s) = one(&v["dock"]["shape"], &["own", "even"]) {
        new["dock"]["shape"] = json!(s);
    }
    if let Some(s) = one(&v["dock"]["paint"], &super::options::PAINTS) {
        new["dock"]["paint"] = json!(s);
    }
    for (k, all) in [("id", &KINDS[..]), ("wear", &WEARS[..])] {
        if let Some(s) = one(&v["pet"][k], all) {
            new["pet"][k] = json!(s);
        }
    }
    // чужие «Свои обои» сюда не проходят: путь к файлу из чужих рук открывать нельзя
    if let Some(id) = one(&v["wall"]["id"], &WALLS.map(|w| w.0)).filter(|id| *id != ID) {
        new["wall"] = json!({"id": id, "tone": v["wall"]["tone"].as_u64().filter(|n| *n < ALL as u64).unwrap_or(0), "calm": v["wall"]["calm"] == true});
    }
    new.as_object().is_some_and(|m| !m.is_empty()).then_some(new)
}

impl Isle {
    /// Как всё выглядит сейчас.
    pub(super) fn style_now(&self) -> Value {
        let (look, dock) = (self.whole("look"), self.whole("dock"));
        let mut wall = self.whole("wall");
        if wall["id"] == ID {
            wall["file"] = json!(self.own_file());
        }
        let look: Map<_, _> = LOOK.iter().map(|(k, _)| (k.to_string(), if look[k].is_null() { json!(0) } else { look[k].clone() })).collect();
        json!({
            "это": MARK, "look": look, "pet": {"id": self.pet.id, "wear": self.pet.wear}, "wall": wall,
            "dock": {"grow": dock["grow"], "shape": if dock["shape"] == "even" { "even" } else { "own" }, "paint": super::options::PAINTS[self.paint_at()]},
        })
    }

    /// Собрать файл и положить на полку. Обои Windows и свою картинку другу не передать: о них в файле ни слова.
    pub(super) fn style_send(&self) {
        let mut v = self.style_now();
        if v["wall"]["id"] == "none" || v["wall"]["id"] == ID {
            v.as_object_mut().map(|m| m.remove("wall"));
        }
        self.ask(json!({"t": "style", "save": v}));
    }

    /// Сообщение `style`: пришёл вид из файла.
    pub(super) fn style_heard(&mut self, v: &Value) {
        if let Some(path) = v["open"].as_str() {
            return self.ask(json!({"t": "style", "open": path}));
        }
        self.open = false;
        if v["bad"] == true {
            return self.updated(t!("Вид не прочитался", "Couldn’t read the look"), t!("Нужен файл, который собрал островок", "It takes a file made by Ostrovok"), Mode::Torn, 6.0);
        }
        let name = v["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(t!("Из файла", "From a file")).to_string();
        self.style_put(&v["v"], &name);
    }

    /// Надеть и предложить вернуть, как было.
    pub(super) fn style_put(&mut self, new: &Value, name: &str) {
        let was = self.style_now();
        self.style_wear(new);
        if self.style_now() == was {
            return self.updated(t!("Такой вид уже стоит", "This look is already on"), t!("Менять нечего", "Nothing to change"), Mode::Torn, 5.0);
        }
        // надели два подряд: вернуть надо то, что было до первого
        if self.pops.was.is_null() || self.pop != Some(Update) {
            self.pops.was = was;
        }
        self.updated(t!("Новый вид", "New look"), name, Mode::Look, 20.0);
    }

    /// Вернуть, как было до файла.
    pub(super) fn style_undo(&mut self) {
        let was = self.pops.was.take();
        self.style_wear(&was);
        self.unpop();
    }

    pub(super) fn style_wear(&mut self, v: &Value) {
        let mix = |mut all: Value, new: &Value| {
            new.as_object().into_iter().flatten().for_each(|(k, v)| all[k] = v.clone());
            all
        };
        for k in ["look", "dock"] {
            let all = mix(self.whole(k), &v[k]);
            if v[k].is_object() && all != self.whole(k) {
                self.store(k, all);
            }
        }
        let (id, wear) = (v["pet"]["id"].as_str().unwrap_or(&self.pet.id).to_string(), v["pet"]["wear"].as_str().unwrap_or(&self.pet.wear).to_string());
        if (&id, &wear) != (&self.pet.id, &self.pet.wear) {
            self.store("pet.id", json!(id));
            self.store("pet.wear", json!(wear));
            self.pet.dress(&id, &wear);
            if !self.still {
                self.pet.appear(self.now);
            }
        }
        let mut wall = mix(self.whole("wall"), &v["wall"]);
        let file = wall.as_object_mut().and_then(|m| m.remove("file")).filter(|f| f.is_string() && f.as_str() != self.own_file());
        if v["wall"].is_object() && (wall != self.whole("wall") || file.is_some()) {
            if let Some(file) = file {
                self.store("wall.file", file);
            }
            self.wall_ask(&wall);
            self.store("wall", wall);
            self.wall_sing();
        }
        self.dress_up(true);
        self.share();
        self.roam();
        self.repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn isle(keep: Value) -> (Isle, Arc<Mutex<Vec<Value>>>) {
        let log = Arc::<Mutex<Vec<Value>>>::default();
        let own = log.clone();
        (Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false), log)
    }

    #[test]
    fn strangers() {
        let v = clean(&json!({"это": MARK, "look": {"bg": 5, "acc": 99, "form": "1", "move": 2, "size": 2, "ещё": 1}, "pet": {"id": "cat", "wear": "C:\\a"},
            "wall": {"id": "waves", "tone": 77, "calm": 1}, "dock": {"grow": -1, "shape": "even", "paint": "glass", "stacks": ["C:\\"], "hide": true}, "pins": ["a"], "bar": "none"})).unwrap();
        assert_eq!(v, json!({"look": {"bg": 5, "move": 2}, "pet": {"id": "cat"}, "wall": {"id": "waves", "tone": 0, "calm": false}, "dock": {"shape": "even", "paint": "glass"}}));
        assert_eq!(clean(&json!({"look": {"bg": 1}})), None, "без нашей метки");
        assert_eq!(clean(&json!({"это": MARK, "look": [1, 2], "pet": "cat"})), None, "пусто");
        assert_eq!(clean(&json!([1])), None);
        assert!(is("C:\\Вид.OSTROV") && !is("C:\\a.ostrov.exe"));
    }

    #[test]
    fn there_and_back() {
        let (i, _) = isle(json!({"look": {"bg": 2, "form": 1, "size": 2}, "pet.id": "cat", "dock": {"grow": 1}, "wall": {"id": "waves", "tone": 3}, "pins": ["тайна"], "files": ["C:\\тайна"]}));
        let text = i.style_now().to_string();
        assert!(!text.contains("тайна") && !text.contains("size"), "{text}");
        let (mut other, _) = isle(json!({"look": {"size": 1, "acc": 3}, "pins": ["b"]}));
        let before = other.style_now();
        other.style_heard(&json!({"t": "style", "v": clean(&i.style_now()), "name": "Мой"}));
        assert_eq!(other.style_now(), i.style_now());
        assert_eq!((other.whole("look")["size"].as_u64(), other.pop, other.pops.mode), (Some(1), Some(Update), Mode::Look), "размер свой");
        other.style_undo();
        assert_eq!((other.style_now(), other.pop), (before, None));
        let same = clean(&other.style_now());
        other.style_heard(&json!({"t": "style", "v": same, "name": "Мой"}));
        assert_eq!(other.pops.mode, Mode::Torn, "то же самое");
    }

    /// Путь к своей картинке ни в файл для друга, ни из чужого файла не проходит.
    #[test]
    fn own_stays_home() {
        let (i, log) = isle(json!({"look": {"bg": 2}, "wall": {"id": "own", "fit": 1, "dye": 7}, "wall.file": "C:\\тайна\\я.jpg"}));
        assert!(i.style_now().to_string().contains("тайна"), "себе, чтобы вернуть, помним");
        i.style_send();
        let sent = log.lock().unwrap().pop().unwrap();
        assert!(sent["save"]["look"]["bg"] == 2 && sent["save"].get("wall").is_none() && !sent.to_string().contains("тайна"), "{sent}");
        // чужой файл просит открыть картинку в сети: так узнают имя и пароль человека
        let (mut i, log) = isle(json!({"wall": {"id": "city", "tone": 1}}));
        let evil = json!({"это": MARK, "look": {"bg": 2}, "wall": {"id": "own", "file": "\\\\чужой\\a.jpg", "tone": 0}, "wall.file": "\\\\чужой\\a.jpg"});
        i.style_heard(&json!({"t": "style", "v": clean(&evil), "name": "Чужой"}));
        assert!(i.whole("wall")["id"] == "city" && i.whole("look")["bg"] == 2 && i.own_file().is_none());
        assert!(!log.lock().unwrap().iter().any(|v| v.to_string().contains("чужой\\a")));
        let mut sly = evil.clone();
        sly["wall"]["id"] = json!("waves");
        i.style_heard(&json!({"t": "style", "v": clean(&sly), "name": "Чужой"}));
        assert!(i.whole("wall")["id"] == "waves" && i.own_file().is_none());
    }

    #[test]
    fn dropped() {
        let (mut i, log) = isle(json!({}));
        i.heard(&json!({"t": "drop", "paths": ["C:\\Друг.ostrov"]}));
        let said = std::mem::take(&mut *log.lock().unwrap());
        assert!(said.iter().any(|m| m["t"] == "style" && m["open"] == "C:\\Друг.ostrov"), "{said:?}");
        assert_eq!(i.shelf_count(), 0, "на полку не кладём");
        i.heard(&json!({"t": "drop", "paths": ["C:\\Мой.ostrov"], "style": true}));
        assert_eq!(i.shelf_count(), 1, "а свой кладём");
    }
}
