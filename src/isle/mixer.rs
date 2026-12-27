//! Страница «Громкость»: общая и у каждой программы своя. Кто звучит, рассказывает `src/mixer.rs`, пока страница открыта.
use super::ui::{fade, say, Key, Kind, Part, Roller};
use super::*;
use crate::paint::{mix, r, Paint, R, S, TEXT};

const SMALL: S = TEXT.size(110);
const NUM: S = TEXT.size(120).num();
/// Общая громкость и под ней черта.
const HEAD: f32 = 50.0;
const ROW: f32 = 46.0;
/// Видно четыре программы с половиной: понятно, что ниже есть ещё.
const VIEW: f32 = 207.0;
/// Слова, когда никто не звучит.
const NONE: f32 = 62.0;

struct App {
    id: String,
    name: String,
    v: f32,
    mute: bool,
    on: bool,
    /// Насколько громко звучит сейчас, от 0 до 1.
    level: f32,
}

#[derive(Default)]
pub struct Mixer {
    list: Vec<App>,
    /// Windows уже ответила: пустой список правда пуст.
    known: bool,
    looking: bool,
    since: f64,
    roll: Roller,
    /// Чей ползунок держат: ответы Windows запаздывают, и он прыгал бы назад.
    held: Option<String>,
    until: f64,
}

fn key(name: &'static str, n: usize) -> Key {
    Key(Part::Loud, name, n)
}

impl Isle {
    /// Смотрим на программы, только пока страница открыта.
    pub(super) fn mixer_scene(&mut self) {
        let on = self.scene == Open && self.tab == Tab::Loud;
        if on == self.mixer.looking {
            return;
        }
        self.ask(json!({"t": "mixer", "do": "look", "on": on}));
        self.mixer.looking = on;
        self.mixer.held = None;
        if on {
            (self.mixer.since, self.mixer.known) = (self.now, false);
            self.mixer.roll.home();
        } else {
            self.mixer.list.iter_mut().for_each(|a| a.level = 0.0);
        }
    }

    pub(super) fn mixer_heard(&mut self, v: &Value) {
        if !self.mixer.looking {
            return;
        }
        if let Some(l) = v["lvl"].as_array() {
            for (a, n) in self.mixer.list.iter_mut().zip(l) {
                a.level = n.as_f64().unwrap_or(0.0) as f32 / 100.0;
            }
        }
        if let Some(l) = v["list"].as_array() {
            let was = std::mem::take(&mut self.mixer.list);
            let busy = self.mixer.held.clone().filter(|_| self.now < self.mixer.until);
            for v in l {
                let id = v["id"].as_str().unwrap_or_default().to_string();
                let old = was.iter().find(|a| a.id == id);
                let mut a = App { name: v["name"].as_str().unwrap_or_default().into(), v: v["v"].as_f64().unwrap_or(0.0) as f32, mute: v["mute"] == true, on: v["on"] == true, level: old.map_or(0.0, |a| a.level), id };
                if let Some(old) = old.filter(|_| busy.as_ref() == Some(&a.id)) {
                    (a.v, a.mute) = (old.v, old.mute);
                }
                self.mixer.list.push(a);
            }
            if !self.mixer.known || was.len() != self.mixer.list.len() {
                self.mixer.known = true;
                self.go();
            }
            let all = self.mixer.list.len() as f32 * ROW;
            self.mixer.roll.fit(all - VIEW);
        }
        self.live = true;
    }

    pub(super) fn mixer_click(&mut self, n: usize) {
        let Some(a) = self.mixer.list.get_mut(n) else { return };
        a.mute = !a.mute;
        let v = json!({"t": "mixer", "do": "mute", "id": a.id, "on": a.mute});
        (self.mixer.held, self.mixer.until) = (Some(a.id.clone()), self.now + 0.6);
        self.ask(v);
    }

    /// Ползунок ведём по имени программы, а не по номеру строки: пока его держат, список может измениться.
    pub(super) fn mixer_slid(&mut self, n: usize, x: f32, done: bool) {
        let m = &mut self.mixer;
        let id = match &m.held {
            Some(id) if self.now < m.until => id.clone(),
            _ => match m.list.get(n) {
                Some(a) => a.id.clone(),
                None => return,
            },
        };
        (m.held, m.until) = (Some(id.clone()), self.now + if done { 0.6 } else { 60.0 });
        let v = (x * 100.0).round();
        let Some(a) = m.list.iter_mut().find(|a| a.id == id) else { return };
        if !done && (a.v != v || a.mute) {
            (a.v, a.mute) = (v, false);
            self.ask(json!({"t": "mixer", "do": "set", "id": id, "v": v}));
        }
    }

    pub(super) fn mixer_about(&self, n: usize) -> Option<&'static str> {
        self.mixer.list.get(n).map(|a| if a.mute { t!("Включить звук", "Unmute") } else { t!("Выключить звук", "Mute") })
    }

    pub(super) fn mixer_scroll(&mut self, d: f32) {
        self.mixer.roll.turn(-d * ROW / 120.0 * 1.5);
    }

    pub(super) fn mixer_step(&mut self, dt: f32) -> bool {
        self.mixer.looking && (self.mixer.roll.step(if self.still { 1.0 } else { dt }) | (!self.still && self.now - self.mixer.since < 0.9))
    }

    pub(super) fn mixer_tall(&self) -> f32 {
        let list = self.mixer.list.len() as f32 * ROW;
        HEAD + if self.mixer.list.is_empty() { NONE } else { list.min(VIEW) } + 8.0
    }

    pub(super) fn mixer_page(&mut self, p: &mut Paint, a: R) {
        let went = if self.still { 9.0 } else { (self.now - self.mixer.since) as f32 };
        let all = t!("Общая", "Everything");
        let (vol, mute) = (self.loud.vol, self.loud.mute);
        let top = r(a.x, a.y, a.w, ROW - 4.0);
        self.speaker_button(p, r(top.x, top.y + 6.0, 30.0, 30.0));
        self.mixer_line(p, top, key("vol", 2), all, vol, mute, None, true);
        p.fill(r(a.x, p.snap(a.y + HEAD - 6.0), a.w, 1.0), 0.0, 0xffffff14);
        let view = r(a.x, a.y + HEAD, a.w, VIEW);
        let was = p.alpha;
        if self.mixer.list.is_empty() {
            // Windows отвечает сразу, но мигать пустотой ни к чему
            let k = self.ui.tw(key("none", 0), 0, self.mixer.known as u8 as f32, 0.3, EASE);
            p.alpha = was * k;
            say(p, t!("Сейчас никто не звучит", "Nothing is playing now"), TEXT.mid(), r(a.x, view.y + 8.0, a.w, 17.0), INK);
            say(p, t!("Включите музыку или игру, и здесь будет её ползунок", "Start some music or a game and its slider shows up"), SMALL.mid(), r(a.x, view.y + 28.0, a.w, 15.0), DIM);
            p.alpha = was;
            return;
        }
        self.ui.put(key("none", 0), 0, 0.0);
        if self.mixer.roll.long() {
            self.ui.hit(r(view.x - 10.0, view.y, view.w + 20.0, view.h), key("list", 0), Kind::Scroll);
        }
        self.ui.view = Some(view);
        p.clip(r(view.x - 10.0, view.y, view.w + 20.0, view.h));
        let shift = p.snap(self.mixer.roll.x());
        for n in 0..self.mixer.list.len() {
            let b = r(a.x, view.y + ROW * n as f32 - shift, a.w, ROW - 4.0);
            if b.bottom() < view.y || b.y > view.bottom() {
                continue;
            }
            let (rise, by) = self.rise(went, 0.05 + 0.045 * n.min(5) as f32, 0.45);
            p.alpha = was * rise;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            self.mixer_row(p, b, n);
            p.pop();
        }
        p.alpha = was;
        p.unclip();
        self.ui.view = None;
        self.thumb(p, key("list", 0), view, self.mixer.list.len() as f32 * ROW - VIEW, self.mixer.roll.x());
    }

    fn mixer_row(&mut self, p: &mut Paint, b: R, n: usize) {
        let a = &self.mixer.list[n];
        let (id, name, v, mute, on, level) = (a.id.clone(), a.name.clone(), a.v, a.mute, a.on, a.level);
        // значок программы и есть кнопка «без звука»
        let (k, i) = (key("one", n), r(b.x + 1.0, b.y + 7.0, 28.0, 28.0));
        self.ui.hit(i.grow(2.0), k, Kind::Push);
        let (hot, sink) = (self.ui.warm(k), self.ui.sink(k, 0.88));
        let off = self.ui.tw(k, 1, mute as u8 as f32, 0.25, EASE);
        p.push(i.mid(), (sink + 0.05 * hot, sink + 0.05 * hot), (0.0, 0.0));
        let was = p.alpha;
        p.alpha = was * (1.0 - 0.6 * off);
        match self.pics.at(p, &format!("loud:{id}"), i.w) {
            Some(pic) => p.image(&pic, i, 0.0, 1.0),
            None if id == "windows" => p.icon("M4 5.500 11 4.500V11.500H4zM13 4.200 20 3.200V11.500H13zM4 13.500H11V20.500L4 19.500zM13 13.500H20V21.800L13 20.800z", i, 0x6ea8ffff, 1.7),
            None => {
                p.fill(i, 8.0, 0xffffff24);
                let t: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
                say(p, &t, TEXT.bold().mid(), i, INK);
            }
        }
        p.alpha = was;
        if off > 0.01 {
            // перечёркнутый динамик в углу значка
            let c = r(i.right() - 13.0, i.bottom() - 13.0, 16.0, 16.0);
            p.push(c.mid(), (off, off), (0.0, 0.0));
            p.fill(c, 8.0, 0xff5d55ff);
            p.icon("M8 8l8 8M16 8l-8 8", r(c.x + 1.0, c.y + 1.0, 14.0, 14.0), 0xffffffff, 2.6);
            p.pop();
        }
        p.pop();
        self.mixer_line(p, b, key("app", n), &name, v, mute, Some(level), on);
    }

    /// Имя, число и ползунок. `level`: насколько громко сейчас, светится внутри полосы.
    #[allow(clippy::too_many_arguments)]
    fn mixer_line(&mut self, p: &mut Paint, b: R, k: Key, name: &str, v: f32, mute: bool, level: Option<f32>, on: bool) {
        let (left, right) = (b.x + 42.0, b.right());
        let awake = self.ui.tw(k, 6, if on && !mute { 1.0 } else { 0.0 }, 0.3, EASE);
        let ink = mix(DIM, INK, awake);
        let t = if mute { t!("без звука", "muted").to_string() } else { format!("{v:.0}") };
        let w = p.exact(&t, NUM);
        say(p, &t, NUM, r(right - w, b.y + 3.0, w + 4.0, 17.0), if mute { DIM } else { ink });
        super::pops::lines(p, (left, b.y + 11.5), right - w - 12.0 - left, &[(name, TEXT.bold(), ink)]);
        let bar = r(left, b.y + 20.0, right - left, 22.0);
        self.slider(p, k, bar, v / 100.0, mix(fade(INK, 0.35), INK, awake));
        let level = self.ui.dial(k, 5, level.unwrap_or(0.0) * awake, 0.12, EASE);
        if level > 0.004 {
            // Windows меряет до громкости программы: выше ползунка уровень не бывает
            let h = self.ui.seen(k, 0) - 2.0;
            let w = bar.w * (v / 100.0) * level.min(1.0);
            p.fill(r(bar.x + 1.0, bar.mid().1 - h / 2.0, (w - 2.0).max(h), h), h / 2.0, self.look.main);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn mixer_report(&self) -> Value {
        json!({"looking": self.mixer.looking, "list": self.mixer.list.iter().map(|a| json!([a.name, a.v, a.mute, a.on])).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn sliding() {
        let log = Arc::new(Mutex::new(Vec::<Value>::new()));
        let own = log.clone();
        let spot = Spot { x: 0, y: 0, scale: 1.0, covered: false };
        let mut i = Isle::new(HWND::default(), spot, &Map::new(), Box::new(move |v| own.lock().unwrap().push(v)), false);
        let asked = |log: &Arc<Mutex<Vec<Value>>>| std::mem::take(&mut *log.lock().unwrap()).into_iter().filter(|v| v["t"] == "mixer").collect::<Vec<_>>();
        let app = |id: &str, v: u32| json!({"id": id, "name": id, "v": v, "mute": false, "on": true});
        // страница закрыта: ни вопросов, ни ответов
        i.heard(&json!({"t": "mixer", "list": [app("a", 5)]}));
        assert!(i.mixer.list.is_empty() && asked(&log).is_empty());
        i.show(Tab::Home);
        i.show(Tab::Loud);
        assert_eq!((asked(&log), i.from), (vec![json!({"t": "mixer", "do": "look", "on": true})], Tab::Home));
        let empty = i.tall.to;
        i.heard(&json!({"t": "mixer", "list": [app("a", 50), app("b", 80)]}));
        assert!(i.tall.to > empty);
        // пока ведут ползунок, запоздавший ответ его не сбивает, даже если строки переставились
        i.slid(key("app", 1), 0.3, false);
        i.heard(&json!({"t": "mixer", "list": [app("b", 80), app("a", 50)]}));
        assert_eq!(i.mixer.list[0].v, 30.0);
        i.slid(key("app", 1), 0.2, false);
        i.slid(key("app", 1), 0.2, true);
        assert_eq!(asked(&log), [json!({"t": "mixer", "do": "set", "id": "b", "v": 30.0}), json!({"t": "mixer", "do": "set", "id": "b", "v": 20.0})]);
        i.now += 1.0;
        i.heard(&json!({"t": "mixer", "list": [app("b", 21), app("a", 50)]}));
        assert_eq!(i.mixer.list[0].v, 21.0);
        i.clicked(key("one", 1));
        assert!(i.mixer.list[1].mute && !i.loud.mute);
        assert_eq!(asked(&log), [json!({"t": "mixer", "do": "mute", "id": "a", "on": true})]);
        i.show(Tab::Home);
        assert_eq!(asked(&log), [json!({"t": "mixer", "do": "look", "on": false})]);
    }
}
