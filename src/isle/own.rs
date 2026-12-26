//! Свои обои: выбрать файл, поставить его с примеркой и показать рядом с карточкой. Показывает их `wall/own.rs`.
use super::pops::{lines, Mode};
use super::ui::{Key, Part, Skin, PLAIN};
use super::*;
use crate::paint::{r, R, TEXT};
use crate::wall::own::{fits, is_film, ID};

/// Имя уменьшенной копии среди картинок островка.
pub(super) const PIC: &str = "wall.own";

#[derive(Default)]
pub struct Own {
    /// Копию для карточки уже просили.
    asked: bool,
    /// Почему файл не показать, словом из `wall::own::Why`. Пусто: всё хорошо.
    why: String,
    /// Каким был вид до нового файла, пока обои не ответили, открылся ли он.
    was: Value,
    /// Какой файл был выбран до него.
    file: Value,
}

impl Isle {
    /// Какой файл выбран. Лежит он там, где лежал: мы его не копируем.
    pub(super) fn own_file(&self) -> Option<&str> {
        self.pref("wall.file").as_str().filter(|f| !f.is_empty())
    }

    pub(super) fn own_film(&self) -> bool {
        self.own_file().is_some_and(is_film)
    }

    /// Открыть окно Windows с выбором файла. Себя убираем, чтобы его не загораживать.
    pub(super) fn own_ask(&mut self) {
        self.ask(json!({"t": "own", "do": "pick"}));
        self.shut();
    }

    /// Сообщение `own`: файл выбрали или обои ответили, показали ли они его.
    pub(super) fn own_heard(&mut self, v: &Value) {
        if let Some(path) = v["pick"].as_str() {
            return self.own_try(path);
        }
        if v["file"].as_str() != self.own_file() {
            return;
        }
        let was = self.own.was.take();
        if v["says"] == "ok" {
            self.own.why.clear();
            let mut wall = self.whole("wall");
            if wall["id"] == ID && v["dye"].is_u64() && wall["dye"] != v["dye"] {
                wall["dye"] = v["dye"].clone();
                self.store("wall", wall);
                self.repaint();
            }
            if !was.is_null() {
                self.pops.was = was;
                self.updated(t!("Новые обои", "New wallpaper"), if self.own_film() { t!("Ваше видео", "Your video") } else { t!("Ваша картинка", "Your picture") }, Mode::Look, 20.0);
            }
            return;
        }
        let why = v["says"].as_str().unwrap_or("bad").to_string();
        if was.is_null() {
            self.own.why = why;
            self.live = true;
            return;
        }
        let file = self.own.file.take();
        self.store("wall.file", file);
        self.style_wear(&was);
        self.updated(t!("Обои не поставились", "Couldn’t set the wallpaper"), own_why(&why), Mode::Torn, 6.0);
    }

    fn own_try(&mut self, path: &str) {
        self.open = false;
        if !fits(path) {
            return self.updated(t!("Обои не поставились", "Couldn’t set the wallpaper"), t!("Нужна картинка, GIF или видео", "It takes a picture, a GIF or a video"), Mode::Torn, 6.0);
        }
        let now = self.style_now();
        if now["wall"]["id"] == ID && self.own_file() == Some(path) && self.own.why.is_empty() {
            return self.updated(t!("Такие обои уже стоят", "This wallpaper is already on"), t!("Менять нечего", "Nothing to change"), Mode::Torn, 5.0);
        }
        // выбрали второй, пока первый открывался: вернуть надо то, что было до обоих
        if self.own.was.is_null() {
            (self.own.was, self.own.file) = (now, self.pref("wall.file").clone());
        }
        self.own.why.clear();
        self.store("wall.file", json!(path));
        let mut wall = self.whole("wall");
        wall["id"] = json!(ID);
        self.wall_ask(&wall);
        self.store("wall", wall);
        self.wall_sing();
    }

    /// Справа от карточки «Своё»: что стоит и кнопка.
    pub(super) fn own_side(&mut self, p: &mut Paint, a: R) {
        let file = self.own_file().map(String::from);
        if file.is_some() && !self.own.asked && !self.ui.deaf {
            self.own.asked = true;
            self.ask(json!({"t": "own", "do": "pic"}));
        }
        let small = TEXT.size(120);
        let word = if file.is_some() { t!("Заменить", "Change") } else { t!("Выбрать", "Choose") };
        let (w, y) = (p.exact(word, small) + 26.0, a.mid().1);
        self.pill(p, Key(Part::Options, "wall.pick", 0), r(a.right() - w, y - 13.0, w, 26.0), word, Skin { s: small, ..PLAIN });
        let name = file.as_deref().and_then(|f| f.rsplit(['\\', '/']).next()).unwrap_or(t!("Картинка или видео", "Picture or video"));
        let (hint, c) = match &file {
            None => (t!("С вашего компьютера", "From your computer"), DIM),
            Some(_) if self.own.why == "codec" => (t!("Нет нужного кодека", "The codec is missing"), WARN),
            Some(_) if !self.own.why.is_empty() => (own_why(&self.own.why), WARN),
            Some(f) if is_film(f) => (t!("Ваше видео", "Your video"), DIM),
            Some(_) => (t!("Ваша картинка", "Your picture"), DIM),
        };
        lines(p, (a.x, y), a.w - w - 12.0, &[(name, TEXT, INK), (hint, small, c)]);
    }
}

fn own_why(why: &str) -> &'static str {
    match why {
        "gone" => t!("Файла нет на месте", "The file is not there"),
        "codec" => t!("В Windows нет нужного кодека", "Windows lacks the codec for it"),
        _ => t!("Файл не открылся", "The file wouldn’t open"),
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

    /// Что последним просили повесить.
    fn hung(log: &Arc<Mutex<Vec<Value>>>) -> Value {
        std::mem::take(&mut *log.lock().unwrap()).into_iter().rev().find(|v| v["t"] == "wall").unwrap_or(Value::Null)
    }

    #[test]
    fn tries_and_returns() {
        let (mut i, log) = isle(json!({"wall": {"id": "city", "tone": 3, "calm": true}, "look": {"acc": AUTO}}));
        let was = i.paints();
        i.heard(&json!({"t": "own", "pick": "C:\\Фото\\море.jpg"}));
        assert_eq!(hung(&log), json!({"t": "wall", "id": "own", "tone": 3, "calm": true, "file": "C:\\Фото\\море.jpg", "fit": null}));
        assert!(i.pop.is_none(), "пока не открылось, хвалиться нечем");
        // ответ про другой файл не наш
        i.heard(&json!({"t": "own", "says": "bad", "file": "C:\\старое.jpg"}));
        assert_eq!(i.whole("wall")["id"], "own");
        i.heard(&json!({"t": "own", "says": "ok", "file": "C:\\Фото\\море.jpg", "dye": 0x2f9478ffu32}));
        assert!(i.pops.mode == Mode::Look && i.pop == Some(Update) && i.paints() == Tint::of(0x2f9478ff) && i.paints() != was);
        i.pops_click(Key(Part::Pops, "undo", 0));
        assert_eq!((hung(&log)["id"].clone(), i.whole("wall")["tone"].clone(), i.paints() == was), (json!("city"), json!(3), true));

        // не открылось: прежние возвращаются сами
        for (why, text) in [("gone", "Файла нет на месте"), ("codec", "В Windows нет нужного кодека"), ("bad", "Файл не открылся")] {
            i.heard(&json!({"t": "own", "pick": "C:\\a.mp4"}));
            i.heard(&json!({"t": "own", "says": why, "file": "C:\\a.mp4"}));
            assert_eq!((hung(&log)["id"].clone(), i.pops.mode, i.pops.sub.as_str()), (json!("city"), Mode::Torn, text));
            assert_eq!(i.own_file(), Some("C:\\Фото\\море.jpg"), "на карточке остаётся прежний");
        }
        // не картинка: и пробовать нечего
        i.heard(&json!({"t": "own", "pick": "C:\\a.exe"}));
        assert!(hung(&log).is_null() && i.pops.mode == Mode::Torn && i.whole("wall")["id"] == "city");
    }

    /// Файл пропал уже потом: обои остаются выбранными и ждут его, а настройки говорят почему.
    #[test]
    fn waits() {
        let (mut i, log) = isle(json!({"wall": {"id": "own", "fit": 1}, "wall.file": "D:\\кино.mkv"}));
        i.hello();
        assert_eq!(hung(&log), json!({"t": "wall", "id": "own", "tone": 0, "calm": false, "file": "D:\\кино.mkv", "fit": 1}));
        i.heard(&json!({"t": "own", "says": "gone", "file": "D:\\кино.mkv"}));
        assert!(i.own.why == "gone" && i.pop.is_none() && i.whole("wall")["id"] == "own");
        i.heard(&json!({"t": "own", "says": "ok", "file": "D:\\кино.mkv", "dye": 5}));
        assert!(i.own.why.is_empty() && i.pop.is_none(), "флешку вернули: говорить не о чем");
    }

    /// Карточка: без файла спрашивает его, с файлом ставит.
    #[test]
    fn card() {
        let (mut i, log) = isle(json!({}));
        i.options_click(Key(Part::Options, "wall", options::OWN));
        assert_eq!(log.lock().unwrap().iter().filter(|v| v["t"] == "own" && v["do"] == "pick").count(), 1);
        assert_eq!(i.whole("wall")["id"], "none");
        let (mut i, log) = isle(json!({"wall.file": "C:\\a.png"}));
        i.options_click(Key(Part::Options, "wall", options::OWN));
        assert_eq!((hung(&log)["file"].clone(), i.wall_at()), (json!("C:\\a.png"), options::OWN));
        i.options_click(Key(Part::Options, "fit", 1));
        assert_eq!(hung(&log)["fit"], 1);
    }
}
