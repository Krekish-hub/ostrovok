//! Что показывают карточки. Своих датчиков у них нет: сюда складываются сообщения, которые и так идут островку.
use super::super::cells::CELLS;
use super::super::cover::Cover;
use super::super::sky::{Now, STALE};
use super::super::tune::Song;
use super::super::ui::Pics;
use super::super::{unix, Timer};
use super::spent::{self, Spent};
use super::Kind;
use crate::bar::when::Moment;
use serde_json::{json, Value};
use std::collections::VecDeque;

/// Сколько секунд помнит линия загрузки.
pub const LONG: f64 = 60.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Air {
    /// Погода выключена.
    #[default]
    Off,
    Wait,
    /// Места не знаем.
    Lost,
    Net,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Thing {
    pub id: &'static str,
    pub v: f32,
    pub charging: bool,
    pub name: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    pub id: usize,
    pub text: String,
    pub done: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Reminder {
    pub text: String,
    pub at: i64,
}

#[derive(Default)]
pub struct Feed {
    pub song: Option<Song>,
    pub cover: Option<Cover>,
    sky: Option<Now>,
    pub air: Air,
    /// Процессор, память, видеокарта и её градусы.
    pub load: [Option<f32>; 3],
    pub temp: Option<f32>,
    /// Download/upload rate in MiB/s, from the existing Flow sampler.
    pub net: Option<[f32; 2]>,
    /// Те же три числа за последнюю минуту.
    pub trail: VecDeque<(f64, [f32; 3])>,
    pub things: Vec<Thing>,
    /// Что из нужного карточкам убрано в модулях.
    off: Vec<String>,
    pub notes: Vec<Note>,
    pub reminder: Option<Reminder>,
    pub timer: Option<Timer>,
    /// Длина круга работы, минуты.
    pub work: u32,
    /// Последний месяц игр и программ. Читает их сам стол, и только пока их карточки на виду.
    pub spent: [Vec<Spent>; 2],
    /// Значки игр и программ, по пути к ним.
    pub icons: Pics,
    /// Время для проверок и для карточек на странице настроек.
    pub fixed: Option<Moment>,
}

pub const fn bit(k: Kind) -> u16 {
    1 << k as u16
}

impl Feed {
    pub fn time(&self) -> Moment {
        self.fixed.unwrap_or_else(Moment::now)
    }

    pub fn has(&self, module: &str) -> bool {
        !self.off.iter().any(|o| o == module)
    }

    /// Прогноз, пока он ещё чего-то стоит.
    pub fn sky(&self) -> Option<&Now> {
        self.sky.as_ref().filter(|n| self.air != Air::Off && unix() - n.at < STALE)
    }

    /// Что карточке сейчас показать: содержимое или одно из пустых состояний. Сменилось: оно всплывает заново.
    pub fn mood(&self, k: Kind) -> u8 {
        match k {
            Kind::Clock | Kind::Month => 0,
            Kind::Sky => if self.sky().is_some() { 9 } else { self.air as u8 },
            Kind::Tune => self.song.is_some() as u8,
            Kind::Pc => self.load.iter().any(|l| l.is_some()) as u8,
            Kind::Note => self.has("jot") as u8 * (1 + !self.notes.is_empty() as u8),
            Kind::Focus => self.has("focus") as u8,
            Kind::Cells => if self.things.is_empty() { self.has("cells") as u8 } else { 9 },
            Kind::Games => self.has("games") as u8 * (1 + !self.spent[0].is_empty() as u8),
            Kind::Hours => self.has("hours") as u8 * (1 + !self.spent[1].is_empty() as u8),
        }
    }

    pub fn playing(&self) -> bool {
        self.song.as_ref().is_some_and(|s| s.playing)
    }

    /// Сообщение программы или островка. Ответ: каким карточкам есть что показать нового, по биту на каждую.
    pub fn heard(&mut self, v: &Value, now: f64) -> u16 {
        let n = |k: &str| v[k].as_f64().map(|v| v as f32);
        match v["t"].as_str().unwrap_or("") {
            "media" => {
                let song = v["title"].as_str().is_some_and(|t| !t.is_empty()).then(|| Song::read(v).after(self.song.as_ref(), unix()));
                if song.is_none() {
                    self.cover = None;
                }
                let new = song != self.song;
                self.song = song;
                new as u16 * bit(Kind::Tune)
            }
            "sky" => {
                match v["state"].as_str().unwrap_or("") {
                    "ok" => match Now::read(v) {
                        Some(n) => self.sky = Some(n),
                        None => return 0,
                    },
                    "wait" => (self.sky, self.air) = (None, Air::Wait),
                    "denied" | "lost" => self.air = Air::Lost,
                    "net" => self.air = Air::Net,
                    _ => return 0,
                }
                bit(Kind::Sky)
            }
            "sys" => {
                (self.load[0], self.load[1]) = (n("cpu"), n("ram"));
                let was = self.things.clone();
                // на настольном компьютере батареи нет
                self.thing("batt", n("batt"), v["ac"] == true, "");
                self.mark(now);
                bit(Kind::Pc) | (was != self.things) as u16 * bit(Kind::Cells)
            }
            "flow" => {
                let read = |n: usize| v["net"][n].as_f64().filter(|v| (0.0..=100_000.0).contains(v)).map(|v| v as f32);
                let next = read(0).zip(read(1)).map(|(down, up)| [down, up]);
                let changed = self.net != next;
                self.net = next;
                changed as u16 * bit(Kind::Pc)
            }
            "sense" if v["part"] != true => {
                (self.load[2], self.temp) = (n("gpu"), n("temp"));
                bit(Kind::Pc)
            }
            "mouse" | "keys" | "phones" if v["asleep"] != true => {
                let Some(id) = CELLS.into_iter().find(|id| v["t"] == *id) else { return 0 };
                let was = self.things.clone();
                self.thing(id, n("v"), v["charging"] == true, v["name"].as_str().unwrap_or(""));
                (was != self.things) as u16 * bit(Kind::Cells)
            }
            "wid" => self.told(v),
            _ => 0,
        }
    }

    /// То, что знает только сам островок: заметки, таймер, убранные модули.
    fn told(&mut self, v: &Value) -> u16 {
        let mut new = 0;
        if let Some(l) = v["off"].as_array() {
            let off: Vec<String> = l.iter().filter_map(|m| Some(m.as_str()?.to_string())).collect();
            if off != self.off {
                self.off = off;
                new |= bit(Kind::Sky) | bit(Kind::Note) | bit(Kind::Focus) | bit(Kind::Cells) | bit(Kind::Games) | bit(Kind::Hours);
            }
            if !self.has("sky") {
                (self.sky, self.air) = (None, Air::Off);
            } else if self.air == Air::Off {
                self.air = Air::Wait;
            }
            if !self.has("cells") {
                self.things.retain(|t| t.id == "batt");
            }
        }
        if let Some(l) = v["notes"].as_array() {
            let notes: Vec<Note> = l.iter().filter_map(|n| Some(Note { id: n["id"].as_u64()? as usize, text: n["text"].as_str()?.into(), done: n["done"] == true })).collect();
            new |= (notes != self.notes) as u16 * bit(Kind::Note);
            self.notes = notes;
        }
        if let Some(r) = v.get("reminder") {
            let reminder = r["at"].as_i64().filter(|at| (0..=250_000_000_000).contains(at))
                .zip(r["text"].as_str()).filter(|(_, text)| !text.trim().is_empty())
                .map(|(at, text)| Reminder { at, text: text.chars().take(160).collect() });
            new |= (reminder != self.reminder) as u16 * bit(Kind::Note);
            self.reminder = reminder;
        }
        if let Some(t) = v.get("timer") {
            self.timer = Timer::read(t);
            new |= bit(Kind::Focus);
        }
        if let Some(n) = v["work"].as_u64() {
            self.work = n.clamp(1, 600) as u32;
            new |= bit(Kind::Focus);
        }
        // сменился язык: все слова новые
        if v["en"].is_boolean() { !0 } else { new }
    }

    fn thing(&mut self, id: &'static str, v: Option<f32>, charging: bool, name: &str) {
        let Some(v) = v else { return self.things.retain(|t| t.id != id) };
        let new = Thing { id, v: v.clamp(0.0, 100.0), charging, name: name.into() };
        match self.things.iter_mut().find(|t| t.id == id) {
            Some(t) => *t = new,
            None => {
                self.things.push(new);
                let place = |id: &str| CELLS.iter().position(|c| *c == id).unwrap_or(9);
                self.things.sort_by_key(|t| place(t.id));
            }
        }
    }

    /// Ещё одна точка линии. Одна точка левее края остаётся: от неё линия входит в рамку.
    fn mark(&mut self, now: f64) {
        self.trail.push_back((now, self.load.map(|v| v.unwrap_or(0.0))));
        while self.trail.len() > 2 && self.trail[1].0 < now - LONG {
            self.trail.pop_front();
        }
    }

    /// Synthetic dated weather for previews; it never consults the network.
    pub fn sample_forecast() -> Value {
        let at = unix();
        // A synthetic noon in a valid UTC offset, including when tests run at midnight.
        let east = (12 - (at / 3600e3).floor().rem_euclid(24.0) as i32) * 3600;
        let today = ((at / 1000.0 + east as f64) / 86400.0).floor() as i32;
        let hour = |h: u32, v: i64, code: u32| json!({"h": h, "v": v, "code": code, "day": true});
        let days: Vec<_> = [(21, 24, 2), (12, 21, 61), (10, 22, 0), (12, 24, 3), (13, 26, 2), (16, 24, 80)].into_iter().enumerate()
            .map(|(i, (min, max, code))| {
                let date = today + i as i32;
                json!({"d": crate::bar::when::week(date), "date": date, "min": min, "max": max, "code": code})
            }).collect();
        json!({"t": "sky", "state": "ok", "v": 21, "feel": 22, "wind": 3, "code": 2, "day": true, "place": "", "at": at,
            "local_day": today, "utc_offset": east, "days": days, "hours": [hour(11, 22, 1), hour(12, 23, 0), hour(13, 24, 0), hour(14, 24, 2), hour(15, 23, 3), hour(16, 21, 61)]})
    }

    /// Красивый стол для маленьких карточек на странице настроек: песня, ясный день, пара дел.
    pub fn sample() -> Feed {
        let mut f = Feed { fixed: Some(Moment { year: 2026, month: 5, day: 14, hour: 10, min: 9, ..Default::default() }), ..Default::default() };
        f.reminder = Some(Reminder { text: t!("Купить билеты", "Buy the tickets").into(), at: super::super::launch::when::secs(&f.time()) + 95 * 60 });
        f.heard(&json!({"t": "wid", "off": [], "work": 25, "timer": {"total": 1500e3, "end": 0, "paused": 1020e3, "lap": "work"}, "notes": [
            {"id": 1, "text": t!("Полить цветы", "Water the plants")}, {"id": 2, "text": t!("Купить билеты", "Buy the tickets")}, {"id": 3, "text": t!("Позвонить маме", "Call mom"), "done": true}]}), 0.0);
        f.heard(&Feed::sample_forecast(), 0.0);
        f.heard(&json!({"t": "media", "title": t!("Музыка", "Music"), "artist": "", "playing": false, "pos": 80, "dur": 200, "next": true, "prev": true}), 0.0);
        f.load[2] = Some(31.0);
        for n in 0..=60 {
            let wave = |a: f64, b: f64, v: f64| v + 12.0 * (n as f64 / a).sin() + 6.0 * (n as f64 / b).cos();
            f.load[2] = Some(wave(7.0, 3.1, 30.0) as f32);
            f.heard(&json!({"t": "sys", "cpu": wave(5.0, 2.3, 44.0), "ram": wave(19.0, 9.0, 66.0)}), n as f64);
        }
        f.spent = spent::sample(f.time().number());
        f.heard(&json!({"t": "mouse", "v": 82}), 0.0);
        f.heard(&json!({"t": "phones", "v": 54}), 0.0);
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_feed_is_optional_and_clears() {
        let mut f = Feed::default();
        let data = json!({"t":"wid","reminder":{"text":"A","at":120}});
        assert_eq!(f.heard(&data, 0.0), bit(Kind::Note));
        assert_eq!(f.reminder.as_ref().unwrap().at, 120);
        assert_eq!(f.heard(&data, 0.0), 0);
        assert_eq!(f.heard(&json!({"t":"wid","reminder":{"text":"B","at":-1}}), 0.0), bit(Kind::Note));
        assert!(f.reminder.is_none());
        assert_eq!(f.heard(&json!({"t":"wid","reminder":null}), 0.0), 0);
    }

    #[test]
    fn reminder_input_limits_and_sparse_updates() {
        let mut f = Feed::default();
        assert_eq!(f.heard(&json!({"t":"wid","reminder":{"text":"a".repeat(200),"at":120}}),0.0),bit(Kind::Note));
        assert_eq!(f.reminder.as_ref().unwrap().text.chars().count(),160);
        f.heard(&json!({"t":"wid","notes":[]}),0.0);
        assert_eq!(f.reminder.as_ref().unwrap().at,120);
        for invalid in [json!({"text":"A","at":250_000_000_001i64}),json!({"text":" ","at":120}),json!({"text":"A","at":"120"}),Value::Null] {
            f.heard(&json!({"t":"wid","reminder":{"text":"A","at":120}}),0.0);
            assert_eq!(f.heard(&json!({"t":"wid","reminder":invalid}),0.0),bit(Kind::Note));
            assert!(f.reminder.is_none());
        }
    }

    #[test]
    fn network_samples_are_bounded_and_do_not_change_cpu_history() {
        let mut f = Feed::default();
        f.heard(&json!({"t":"sys","cpu":20,"ram":42}), 0.0);
        f.heard(&json!({"t":"sense","gpu":50,"temp":61}), 1.0);
        let load = f.load;
        let trail = f.trail.clone();
        let data = json!({"t":"flow","net":[12.5,0.07]});
        assert_eq!(f.heard(&data, 2.0), bit(Kind::Pc));
        assert_eq!(f.net, Some([12.5,0.07]));
        assert_eq!(f.heard(&data, 3.0), 0);
        for bad in [json!([1,-1]),json!([1]),json!(["1",2]),json!([100001,0]),Value::Null] {
            f.heard(&data, 4.0);
            assert_eq!(f.heard(&json!({"t":"flow","net":bad}), 5.0), bit(Kind::Pc));
            assert_eq!(f.net, None);
        }
        f.heard(&json!({"t":"flow","net":[0,0]}), 6.0);
        assert_eq!(f.net, Some([0.0,0.0]));
        assert_eq!(f.load, load);
        assert_eq!(f.trail, trail);
    }

    #[test]
    fn listens() {
        let mut f = Feed::default();
        let song = |on: bool| json!({"t": "media", "title": "A", "artist": "B", "playing": on, "pos": 10, "at": 0, "dur": 100});
        assert_eq!(f.heard(&song(true), 0.0), bit(Kind::Tune));
        assert!(f.playing());
        assert_eq!(f.heard(&json!({"t": "media", "title": null}), 0.0), bit(Kind::Tune));
        assert!(f.song.is_none() && !f.playing());
        // погода выключена: чужой прогноз не показываем
        f.heard(&json!({"t": "sky", "state": "ok", "v": 5, "feel": 4, "code": 0, "day": true, "at": unix()}), 0.0);
        f.heard(&json!({"t": "wid", "off": ["sky", "jot"]}), 0.0);
        assert!(f.sky().is_none() && f.air == Air::Off && !f.has("jot") && f.has("focus"));
        f.heard(&json!({"t": "wid", "off": []}), 0.0);
        assert_eq!(f.air, Air::Wait);
        f.heard(&json!({"t": "sky", "state": "ok", "v": 5, "feel": 4, "code": 0, "day": true, "at": unix()}), 0.0);
        assert_eq!(f.sky().map(|n| n.v), Some(5));
        // испорченное прежнего не портит
        assert_eq!(f.heard(&json!({"t": "sky", "state": "ok", "v": "x"}), 0.0), 0);
        assert!(f.sky().is_some());
        // заметки: те же второй раз кадра не стоят
        let notes = json!({"t": "wid", "notes": [{"id": 4, "text": "a"}, {"text": "без номера"}]});
        assert_eq!((f.heard(&notes, 0.0), f.heard(&notes, 0.0), f.notes.len()), (bit(Kind::Note), 0, 1));
    }

    #[test]
    fn forecast_module_off_and_legacy_cache() {
        let mut f = Feed::default();
        f.heard(&json!({"t":"wid","off":[]}), 0.0);
        let sample = Feed::sample_forecast();
        assert_eq!(f.heard(&sample, 0.0), bit(Kind::Sky));
        let next = sample["local_day"].as_i64().unwrap() as i32 + 1;
        assert_eq!(f.sky().and_then(|n| n.forecast_start(unix())), Some(next));
        f.heard(&json!({"t":"wid","off":["sky"]}), 0.0);
        assert!(f.sky().is_none());
        f.heard(&json!({"t":"wid","off":[]}), 0.0);
        assert!(f.sky().is_none());
        let mut legacy = sample;
        legacy.as_object_mut().unwrap().remove("local_day");
        f.heard(&legacy, 0.0);
        assert!(f.sky().is_some() && f.sky().unwrap().forecast_start(unix()).is_none());
    }

    #[test]
    fn things() {
        let mut f = Feed::default();
        f.heard(&json!({"t": "sys", "cpu": 3, "ram": 40, "batt": 80, "ac": true}), 0.0);
        f.heard(&json!({"t": "phones", "v": 40, "name": "P"}), 0.0);
        f.heard(&json!({"t": "mouse", "v": 90, "charging": true}), 0.0);
        assert_eq!(f.things.iter().map(|t| t.id).collect::<Vec<_>>(), ["mouse", "phones", "batt"]);
        // мышь спит: прежнее число ещё верное
        f.heard(&json!({"t": "mouse", "v": null, "asleep": true}), 0.0);
        f.heard(&json!({"t": "phones", "v": null}), 0.0);
        f.heard(&json!({"t": "sys", "cpu": 3, "ram": 40, "batt": null}), 0.0);
        assert_eq!(f.things.iter().map(|t| t.id).collect::<Vec<_>>(), ["mouse"]);
    }

    #[test]
    fn minute() {
        let mut f = Feed::default();
        for n in 0..200 {
            f.heard(&json!({"t": "sys", "cpu": n, "ram": 1}), n as f64);
        }
        assert!(f.trail.len() <= 62 && f.trail[0].0 < 199.0 - LONG && f.trail[1].0 >= 199.0 - LONG);
    }
}
