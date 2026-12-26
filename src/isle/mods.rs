//! Страница «Модули»: какие части островка стоят, а какие убраны. Убранная не запускается, её кнопки прячутся,
//! а настройки ждут: вернули, и всё как было. Службы запускает и останавливает `src/parts.rs`.
use super::cells::CELLS;
use super::pops::lines;
use super::ui::{fade, say, Key, Kind, Part, Roller, PLAIN};
use super::*;
use crate::paint::{mix, r, Align, R, S, TEXT};
use crate::lang::L;
use crate::parts;

const SMALL: S = TEXT.size(110);
pub(super) const ROW: f32 = 42.0;
/// Видно пять строк с половиной: понятно, что ниже есть ещё.
const VIEW: f32 = 232.0;
/// Кнопка «Добавить» или «Убрать».
const WIDE: f32 = 78.0;

struct Mod {
    id: &'static str,
    name: L,
    hint: L,
    /// Что скажет кнопка «Убрать», если на ней задержаться.
    away: L,
    /// По каким ещё словам искать, через черту.
    also: &'static str,
    icon: &'static str,
}

const MODS: [Mod; 19] = [
    Mod { id: "dock", name: L("Док", "Dock"), hint: L("Своя панель внизу вместо панели Windows", "Our own bar instead of the Windows taskbar"), away: L("Вернётся панель Windows", "The Windows taskbar will be back"), also: "панель внизу|панель задач|taskbar|bar", icon: "Q3 8.5 18 8 4M7.500 12.500h.01M12 12.500h.01M16.500 12.500h.01" },
    Mod { id: "files", name: L("Проводник", "Files"), hint: L("Папки и файлы в окне островка", "Folders and files in our own window"), away: L("Папки будет открывать Windows", "Windows will open folders"), also: "папки|файлы|folders|explorer", icon: "M3.5 7.5A2 2 0 0 1 5.5 5.5h4l2 2.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" },
    Mod { id: "tasks", name: L("Диспетчер задач", "Task manager"), hint: L("Кто грузит компьютер, и автозагрузка", "What loads the computer, and startup apps"), away: L("Останется диспетчер Windows", "The Windows one will stay"), also: "процессы|автозагрузка|processes|startup", icon: "M3.5 12.5h4l2.5-7 4 13 2.5-6h4" },
    Mod { id: "wall", name: L("Живые обои", "Live wallpaper"), hint: L("Движутся на рабочем столе", "They move on your desktop"), away: L("Останутся обои Windows", "Windows wallpaper will stay"), also: "обои|фон|background", icon: "Q4 5 16 14 2.500M4 16l5-5 5 5 2.500-2.500L20 17O15.500 9 1.300" },
    Mod { id: "pet", name: L("Питомец", "Pet"), hint: L("Живёт на островке, в доке или на столе", "Lives on the island, dock or desktop"), away: L("Наряд и дружба сохранятся", "Outfit and friendship are kept"), also: "зверь|кот|cat", icon: "O7 11 1.600O10.500 7.500 1.600O14.500 7.500 1.600O17.500 11 1.600M12 12c2.500 0 4.500 2.500 4 4.500-.500 2-2.500 1.500-4 1.500-1.500 0-3.500.500-4-1.500-.500-2 1.500-4.500 4-4.500z" },
    Mod { id: "sky", name: L("Погода", "Weather"), hint: L("Прогноз в «Обзоре» и на своей странице", "A forecast in Overview and on its own page"), away: L("Город запомним", "We’ll remember the city"), also: "прогноз|дождь|температура|градусы|forecast|rain|temperature", icon: "O12 12 4M12 3.500v2M12 18.500v2M3.500 12h2M18.500 12h2M6 6l1.400 1.400M16.600 16.600 18 18M18 6l-1.400 1.400M7.400 16.600 6 18" },
    Mod { id: "rates", name: L("Курсы валют", "Exchange rates"), hint: L("В поиске «Пуска»: «100 долларов»", "In the Start search: “100 dollars”"), away: L("cbr.ru больше не спросим", "We’ll stop asking cbr.ru"), also: "деньги|валюта|доллар|евро|рубли|центробанк|банк россии|money|currency|dollar|euro", icon: "O12 12 8.500M10 17V7.500h2.750a2.500 2.500 0 0 1 0 5H8.500M8.500 14.750h4" },
    Mod { id: "words", name: L("Слова песни", "Lyrics"), hint: L("Строки идут в такт музыке", "Lines that follow the music"), away: L("lrclib.net больше не спросим", "We’ll stop asking lrclib.net"), also: "текст песни|тексты песен|караоке|музыка|karaoke|song text|music", icon: super::words::ICON },
    Mod { id: "games", name: L("История игр", "Game history"), hint: L("Во что и сколько играли, по дням", "What you played and how long, by day"), away: L("Записанное сохранится", "Records are kept"), also: "сколько играл|games|how long played", icon: "M8 7h8a5 5 0 0 1 5 5.500c0 5-2.500 6-4.500 3.500L15 14H9l-1.500 2C5.500 18.500 3 17.500 3 12.500A5 5 0 0 1 8 7zM8 9.500v2.500M6.750 10.750h2.500M15.500 11h.01" },
    Mod { id: "hours", name: L("Экранное время", "Screen time"), hint: L("Сколько часов ушло на каждую программу", "How many hours each app took"), away: L("Записанное сохранится", "Records are kept"), also: "сколько времени|статистика|statistics|usage", icon: "Q3.500 4.500 17 12 2.500M9 20h6M12 16.500v3.500M12 7.500v3.200l2.200 1.300" },
    Mod { id: "focus", name: L("Фокус", "Focus"), hint: L("Круги работы и отдыха, а сообщения ждут", "Work and rest rounds, messages wait"), away: L("Длина кругов запомнится", "Round lengths are kept"), also: "помодоро|сосредоточиться|pomodoro|work timer", icon: "O12 12 8.500O12 12 4.500M12 12h.01" },
    Mod { id: "jot", name: L("Заметки", "Notes"), hint: L("Дела с галочками и напоминания вовремя", "To-dos and reminders on time"), away: L("Записанное сохранится", "Records are kept"), also: "дела|список|напоминания|todo|reminders|tasks", icon: "M3.500 7l2 2 3.500-4M3.500 16l2 2 3.500-4M12.500 7.500h8M12.500 16.500h8" },
    Mod { id: "events", name: L("Живые события", "Live events"), hint: L("Загрузки, копирование, звонки, микрофон", "Downloads, copying, calls, microphone"), away: L("Загрузки и звонки не покажем", "No downloads or calls on the island"), also: "звонок|скачивание|call|download", icon: "M13 3.500 5.500 13.500H11L10 20.500 18.500 10H13z" },
    Mod { id: "notes", name: L("Уведомления", "Notifications"), hint: L("Плашки и список пропущенных", "Banners and a list of missed ones"), away: L("Останутся уведомления Windows", "Windows notifications will stay"), also: "сообщения|плашки|messages|banners", icon: "M6 10a6 6 0 0 1 12 0c0 5 2 6 2 7H4c0-1 2-2 2-7M10 20.500h4" },
    Mod { id: "shelf", name: L("Полка", "Shelf"), hint: L("Подержать файлы по дороге", "Holds files on the way"), away: L("Сами файлы останутся на месте", "The files stay where they are"), also: "файлы|files", icon: "M4 13.500h4.500l1 2.500h5l1-2.500H20M4 13.500 6.500 6h11L20 13.500V19H4z" },
    Mod { id: "clip", name: L("Буфер обмена", "Clipboard"), hint: L("Всё, что вы копировали, под рукой", "Everything you copied, at hand"), away: L("Журнал сотрётся, закреплённое останется", "History is erased, pinned items stay"), also: "скопированное|журнал буфера|copied|clipboard history", icon: super::clip::BOARD },
    Mod { id: "shot", name: L("Скриншоты", "Screenshots"), hint: L("Снимок экрана прилетает на островок", "A screenshot lands on the island"), away: L("Останутся «Ножницы» Windows", "Windows Snipping Tool will stay"), also: "снимок экрана|ножницы|print screen|snipping", icon: super::shot::FRAME },
    Mod { id: "cells", name: L("Заряд устройств", "Device battery"), hint: L("Мышь, клавиатура и наушники", "Mouse, keyboard and headphones"), away: L("Устройства опрашивать перестанем", "We’ll stop asking the devices"), also: "мышь|наушники|клавиатура|батарея|mouse|headphones|keyboard", icon: "Q3 8 15 8 2M21 11v2M6 11v2M9 11v2" },
    Mod { id: "wid", name: L("Виджеты", "Widgets"), hint: L("Карточки на рабочем столе", "Cards on your desktop"), away: L("Карточки вернутся на свои места", "Cards will return to their places"), also: "карточки|рабочий стол|часы на столе|календарь на столе|cards|gadgets|desktop clock|calendar", icon: super::wid::ICON },
];

#[derive(Default)]
pub struct Mods {
    /// Когда страницу открыли: строки появляются одна за другой.
    since: f64,
    roll: Roller,
}

/// Модули, подходящие к набранному: насколько и номер.
pub(super) fn find(q: &str) -> Vec<(u32, usize)> {
    MODS.iter().enumerate().map(|(n, m)| (super::launch::fits(m.name, m.also, q), n)).filter(|f| f.0 > 0).collect()
}

/// Имя, подсказка и значок модуля для знакомства.
pub(super) fn card(id: &str) -> (L, L, &'static str) {
    let m = MODS.iter().find(|m| m.id == id).unwrap_or(&MODS[0]);
    (m.name, m.hint, m.icon)
}

#[cfg(test)]
pub(super) fn name(n: usize) -> &'static str {
    MODS[n].name.t()
}

/// Есть ли у части своя страница.
fn leads(id: &str) -> bool {
    !matches!(id, "shot" | "rates")
}

/// Высота списка. Под последней строкой остаётся место, чтобы она не прилипала к краю островка.
fn tall() -> f32 {
    MODS.len() as f32 * ROW + 8.0
}

impl Isle {
    /// Часть стоит. Имена как в `MODS`.
    pub(super) fn has(&self, id: &str) -> bool {
        match id {
            "dock" => self.bar_mode() == "dock",
            "wall" => self.whole("wall")["id"] != "none",
            "pet" => self.pet_on,
            "sky" => self.sky_on(),
            "games" => self.games_on(),
            "hours" => self.hours_on(),
            "focus" => self.focus_on(),
            "clip" => self.clip_on(),
            "jot" => self.jot_on(),
            "shot" => self.shot_on(),
            "events" => self.flag("events", true),
            "rates" => self.flag("rates", false),
            "words" => self.flag("words", false),
            "wid" => self.wid_on(),
            _ => parts::PARTS.iter().find(|p| p.key()[5..] == *id).is_none_or(|p| self.flag(p.key(), true)),
        }
    }

    /// Есть ли что показывать на этой вкладке.
    pub(super) fn has_tab(&self, t: Tab) -> bool {
        match t {
            Tab::Music => self.media,
            Tab::Shelf => self.has("shelf"),
            Tab::Notes => self.has("notes"),
            Tab::Focus => self.focus_on(),
            Tab::Clip => self.clip_on(),
            Tab::Jot => self.jot_on(),
            _ => true,
        }
    }

    /// Чьи кнопки доку не показывать.
    pub(super) fn gone_tools(&self) -> Value {
        json!(["files", "tasks"].into_iter().filter(|id| !self.has(id)).map(|id| format!("#{id}")).collect::<Vec<_>>())
    }

    pub(super) fn mod_turn(&mut self, id: &'static str) {
        let on = !self.has(id);
        crate::log::more::used(&format!("модуль {} {id}", if on { "добавлен" } else { "убран" }));
        match id {
            "dock" => self.set_bar(if on { "dock" } else { "win" }),
            "wall" => {
                let mut wall = self.whole("wall");
                if !on {
                    (wall["last"], wall["id"]) = (wall["id"].clone(), json!("none"));
                } else if wall["last"].is_string() {
                    wall["id"] = wall["last"].clone();
                } else {
                    // какие обои, человек ещё не выбирал
                    return self.show(Tab::Wall);
                }
                self.hang(wall);
            }
            "pet" => self.show_pet(on),
            "sky" => {
                let mut sky = self.pref("sky").clone();
                // место ещё не выбирали
                if on && sky["auto"].is_null() {
                    return self.show(Tab::Sky);
                }
                sky["on"] = json!(on);
                let ask = on && sky["auto"] == true;
                self.sky_set(sky, ask);
            }
            "games" => {
                self.store("games", json!(on));
                crate::played::turn(on);
            }
            // служба узнаёт об этом из той же просьбы, которой пишется настройка
            "hours" => self.store("hours", json!(on)),
            "focus" => {
                if !on {
                    self.focus_drop();
                }
                self.store("focus", json!(on));
            }
            "clip" => {
                if !on {
                    self.clip_drop();
                }
                self.store("clip", json!(on));
            }
            "jot" => {
                self.store("jot", json!(on));
                if on { self.jot_open() } else { self.jot_away() }
            }
            "rates" => {
                self.store("rates", json!(on));
                self.rates_drop();
            }
            "words" => {
                // что и куда уйдёт, человек ещё не видел
                if on && self.pref("words").is_null() {
                    return self.show(Tab::Words);
                }
                self.store("words", json!(on));
                if on { self.words_song() } else { self.words_drop() }
            }
            "wid" => self.wid_turn(on),
            "shot" => {
                self.store("shot", json!(on));
                if !on {
                    self.shot_drop();
                }
            }
            "events" => {
                self.store("events", json!(on));
                self.events_flip(on);
            }
            _ => {
                let Some(p) = parts::PARTS.iter().find(|p| p.key()[5..] == *id) else { return };
                self.store(p.key(), json!(on));
                match p {
                    // последние ответы устройств с глаз долой
                    parts::Part::Cells if !on => CELLS.into_iter().for_each(|id| self.heard(&json!({"t": id, "v": null}))),
                    parts::Part::Notes if !on => self.notes_drop(),
                    parts::Part::Files | parts::Part::Tasks => self.share(),
                    _ => {}
                }
            }
        }
        self.go();
    }

    /// Строку нажали: к настройкам части или к ней самой.
    fn mod_open(&mut self, id: &str) {
        let tab = match id {
            _ if !self.has(id) => return,
            "dock" => Tab::Dock,
            "wall" => Tab::Wall,
            "pet" => Tab::Pet,
            "sky" => Tab::Sky,
            "games" => Tab::Games,
            "hours" => Tab::Hours,
            "focus" => Tab::Focus,
            "clip" => Tab::Clip,
            "jot" => Tab::Jot,
            "words" => Tab::Words,
            "wid" => Tab::Wid,
            "notes" | "events" => Tab::Alerts,
            "shelf" => Tab::Shelf,
            "cells" => Tab::Rings,
            "files" | "tasks" => {
                self.ask(json!({"t": id}));
                return self.shut();
            }
            _ => return,
        };
        self.show(tab);
    }

    /// `back`: вернулись из настроек части, список стоит там же.
    pub(super) fn mods_open(&mut self, back: bool) {
        if !back {
            self.mods.since = self.now;
            self.mods.roll.home();
        }
        self.mods.roll.fit(tall() - VIEW);
    }

    /// Сколько частей стоит и сколько их всего.
    pub(super) fn mods_count(&self) -> (usize, usize) {
        (MODS.iter().filter(|m| self.has(m.id)).count(), MODS.len())
    }

    /// Часть нашли поиском: к её настройкам, а убранную или без настроек показываем в списке.
    pub(super) fn mod_lead(&mut self, n: usize) {
        if self.has(MODS[n].id) && leads(MODS[n].id) {
            return self.mod_open(MODS[n].id);
        }
        self.show(Tab::Mods);
        self.mods.roll.reveal(ROW * n as f32, ROW * (n + 1) as f32 + 8.0, VIEW);
    }

    pub(super) fn mods_step(&mut self, dt: f32) -> bool {
        let on = self.scene == Open && self.tab == Tab::Mods;
        on && (self.mods.roll.step(if self.still { 1.0 } else { dt }) | (!self.still && self.now - self.mods.since < 0.9))
    }

    pub(super) fn mods_scroll(&mut self, d: f32) {
        self.mods.roll.turn(-d * ROW / 120.0 * 1.5);
    }

    pub(super) fn mods_click(&mut self, k: Key) {
        let id = MODS[k.2.min(MODS.len() - 1)].id;
        match k.1 {
            "turn" => self.mod_turn(id),
            "row" => self.mod_open(id),
            _ => {}
        }
    }

    pub(super) fn mods_about(&self, name: &str, n: usize) -> Option<&'static str> {
        let m = MODS.get(n)?;
        (name == "turn" && self.has(m.id)).then_some(m.away.t())
    }

    pub(super) fn mods_tall(&self) -> f32 {
        24.0 + VIEW
    }

    pub(super) fn mods_page(&mut self, p: &mut Paint, a: R) {
        say(p, t!("Убранное не запускается, а настройки остаются", "Removed parts don’t run, their settings stay"), TEXT, r(a.x, a.y - 2.0, a.w, 17.0), DIM);
        let view = r(a.x, a.y + 24.0, a.w, VIEW);
        self.ui.view = Some(view);
        self.ui.hit(view, Key(Part::Mods, "list", 0), Kind::Scroll);
        let shift = p.snap(self.mods.roll.x());
        let (was, went) = (p.alpha, if self.still { 9.0 } else { (self.now - self.mods.since) as f32 });
        p.clip(view);
        for n in 0..MODS.len() {
            let b = r(a.x, view.y + ROW * n as f32 - shift, a.w, ROW - 4.0);
            if b.bottom() < view.y || b.y > view.bottom() {
                continue;
            }
            let (rise, by) = self.rise(went, 0.05 + 0.045 * n.min(5) as f32, 0.45);
            p.alpha = was * rise;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            self.mod_row(p, b, n);
            p.pop();
            p.alpha = was;
        }
        p.unclip();
        self.ui.view = None;
        self.thumb(p, Key(Part::Mods, "list", 0), view, tall() - VIEW, self.mods.roll.x());
    }

    pub(super) fn mod_row(&mut self, p: &mut Paint, b: R, n: usize) {
        let m = &MODS[n];
        let on = self.has(m.id);
        let (row, turn) = (Key(Part::Mods, "row", n), Key(Part::Mods, "turn", n));
        let k = self.ui.tw(turn, 0, on as u8 as f32, 0.3, EASE);
        let leads = on && leads(m.id);
        if leads {
            self.ui.hit(b, row, Kind::Push);
        }
        let hot = if leads { self.ui.warm(row) } else { 0.0 };
        p.fill(b, 12.0, fade(FILL, 0.28 + 0.32 * k + 0.4 * hot));
        // значок: у добавленной части подпрыгивает и загорается
        let grown = self.ui.tw(turn, 1, if on { 1.0 } else { 0.84 }, 0.5, OUT);
        let c = r(b.x + 6.0, b.mid().1 - 13.0, 26.0, 26.0);
        p.push(c.mid(), (grown, grown), (0.0, 0.0));
        p.fill(c, 8.0, mix(0xffffff12, fade(self.look.main, 0.26), k));
        p.icon(m.icon, r(c.x + 5.0, c.y + 5.0, 16.0, 16.0), mix(DIM, self.look.main, k), 1.9);
        p.pop();
        let pill = r(b.right() - WIDE - 7.0, b.mid().1 - 12.0, WIDE, 24.0);
        lines(p, (b.x + 41.0, b.mid().1), pill.x - b.x - 47.0, &[(&m.name, TEXT.bold(), mix(fade(INK, 0.72), INK, k)), (&m.hint, SMALL, DIM)]);
        if leads {
            // стрелка у названия: внутри есть что настроить
            let x = b.x + 42.0 + p.exact(&m.name, TEXT.bold());
            p.icon(super::knobs::NEXT, r(x + 2.0 * hot, b.y + 5.5, 11.0, 11.0), mix(DIM, INK, hot), 2.4);
        }
        // слова на кнопке сменяют друг друга, проезжая вверх
        self.ui.hit(pill, turn, Kind::Push);
        let (over, sink) = (self.ui.warm(turn), self.ui.sink(turn, 0.92));
        let (off, off_hot) = (fade(self.look.main, 0.9), self.look.main);
        p.push(pill.mid(), (sink, sink), (0.0, 0.0));
        p.fill(pill, 12.0, mix(mix(off, off_hot, over), mix(PLAIN.bg, PLAIN.hot, over), k));
        let was = p.alpha;
        for (t, ink, seen, dy) in [(t!("Добавить", "Add"), 0x101014ff, 1.0 - 2.0 * k, -9.0 * k), (t!("Убрать", "Remove"), INK, 2.0 * k - 1.0, 9.0 * (1.0 - k))] {
            if seen > 0.01 {
                p.alpha = was * seen;
                say(p, t, S { align: Align::Mid, ..SMALL }, r(pill.x, pill.y + dy, pill.w, pill.h), ink);
            }
        }
        p.alpha = was;
        p.pop();
    }

    #[cfg(debug_assertions)]
    pub(super) fn mods_report(&self) -> Value {
        json!({"on": MODS.iter().filter(|m| self.has(m.id)).map(|m| m.id).collect::<Vec<_>>(), "all": MODS.iter().map(|m| m.id).collect::<Vec<_>>(), "scroll": self.mods.roll.x()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<Value>>>;

    fn isle(keep: Value) -> (Isle, Log) {
        let log = Log::default();
        let own = log.clone();
        let spot = Spot { x: 0, y: 0, scale: 1.0, covered: false };
        (Isle::new(HWND::default(), spot, keep.as_object().unwrap(), Box::new(move |v| own.lock().unwrap().push(v)), false), log)
    }

    fn at(id: &str) -> usize {
        MODS.iter().position(|m| m.id == id).unwrap()
    }

    /// Нажать «Добавить» или «Убрать» и вернуть всё, о чём островок после этого попросил.
    fn turn(i: &mut Isle, log: &Log, id: &str) -> Vec<Value> {
        log.lock().unwrap().clear();
        i.mods_click(Key(Part::Mods, "turn", at(id)));
        std::mem::take(&mut *log.lock().unwrap())
    }

    #[test]
    fn every_part_is_listed() {
        for p in parts::PARTS {
            assert!(MODS.iter().any(|m| m.id == &p.key()[5..]), "{p:?}");
        }
        for (n, m) in MODS.iter().enumerate() {
            assert!(MODS[..n].iter().all(|o| o.id != m.id && o.name != m.name) && !m.icon.is_empty() && m.hint.chars().count() <= 40, "{}", m.id);
        }
    }

    #[test]
    fn turning() {
        let (mut i, log) = isle(json!({"bar": "dock"}));
        i.show(Tab::Mods);
        assert!(["dock", "files", "tasks", "pet", "events", "notes", "shelf", "cells"].iter().all(|m| i.has(m)) && ["wall", "sky", "rates", "games", "hours", "focus", "clip", "jot", "shot", "wid"].iter().all(|m| !i.has(m)));
        // служба узнаёт об этом из той же просьбы, которой пишется настройка
        for id in ["files", "tasks", "notes", "shelf", "cells"] {
            let key = format!("part.{id}");
            assert!(turn(&mut i, &log, id).contains(&json!({"t": "keeps", "k": key, "v": false})), "{id}");
            assert!(!i.has(id));
        }
        assert_eq!(i.gone_tools(), json!(["#files", "#tasks"]));
        assert!(!i.has_tab(Tab::Shelf) && !i.has_tab(Tab::Notes) && i.has_tab(Tab::Home));
        assert!(turn(&mut i, &log, "files").iter().any(|v| v["t"] == "keep" && v["off"] == json!(["#tasks"])), "док узнаёт сразу");
        assert!(turn(&mut i, &log, "dock").contains(&json!({"t": "taskbar", "mode": "win"})));
        assert!(turn(&mut i, &log, "pet").contains(&json!({"t": "keeps", "k": "pet", "v": false})) && !i.pet_on);
        assert!(turn(&mut i, &log, "hours").contains(&json!({"t": "keeps", "k": "hours", "v": true})) && i.has("hours"));
        assert!(turn(&mut i, &log, "clip").contains(&json!({"t": "keeps", "k": "clip", "v": true})) && i.has("clip") && i.has_tab(Tab::Clip));
        // своей страницы у снимков нет
        assert!(turn(&mut i, &log, "shot").contains(&json!({"t": "keeps", "k": "shot", "v": true})) && i.has("shot") && i.tab == Tab::Mods);
        assert!(turn(&mut i, &log, "shot").contains(&json!({"t": "keeps", "k": "shot", "v": false})) && !i.has("shot"));
        assert!(turn(&mut i, &log, "events").contains(&json!({"t": "events", "on": false})));
        assert_eq!(i.tab, Tab::Mods);
    }

    /// Заряд пропал с глаз, а запоздавший ответ его не вернул.
    #[test]
    fn cells_gone() {
        let (mut i, log) = isle(json!({}));
        i.heard(&json!({"t": "mouse", "v": 60, "name": "Мышь"}));
        assert_eq!(i.first_cell(), Some("mouse"));
        turn(&mut i, &log, "cells");
        assert_eq!(i.first_cell(), None);
        i.heard(&json!({"t": "mouse", "v": 60, "name": "Мышь"}));
        assert_eq!(i.first_cell(), None);
        turn(&mut i, &log, "cells");
        i.heard(&json!({"t": "mouse", "v": 60, "name": "Мышь"}));
        assert_eq!(i.first_cell(), Some("mouse"));
    }

    /// Обои и погоду возвращаем такими, какими они были, а впервые ведём выбирать.
    #[test]
    fn as_before() {
        let (mut i, log) = isle(json!({}));
        i.show(Tab::Mods);
        turn(&mut i, &log, "wall");
        assert_eq!((i.tab, i.from, i.has("wall")), (Tab::Wall, Tab::Mods, false), "и «назад» ведёт к модулям");
        i.show(Tab::Mods);
        assert_eq!(i.from, Tab::Settings);
        turn(&mut i, &log, "sky");
        assert_eq!((i.tab, i.has("sky")), (Tab::Sky, false));
        let (mut i, log) = isle(json!({"wall": {"id": "waves", "tone": 2}, "sky": {"on": true, "auto": false, "name": "Город", "lat": 1.0, "lon": 2.0}}));
        i.show(Tab::Mods);
        assert!(turn(&mut i, &log, "wall").iter().any(|v| v["t"] == "wall" && v["id"] == "none"));
        assert!(turn(&mut i, &log, "wall").iter().any(|v| v["t"] == "wall" && v["id"] == "waves" && v["tone"] == 2));
        turn(&mut i, &log, "sky");
        assert!(!i.has("sky"));
        turn(&mut i, &log, "sky");
        assert_eq!((i.has("sky"), &i.pref("sky")["name"], i.tab), (true, &json!("Город"), Tab::Mods));
    }

    #[test]
    fn rows() {
        let (mut i, log) = isle(json!({"part.files": false}));
        i.show(Tab::Mods);
        log.lock().unwrap().clear();
        i.mods_click(Key(Part::Mods, "row", at("files")));
        assert!(log.lock().unwrap().iter().all(|v| v["t"] != "files") && i.open, "убранное не открывается");
        i.mods_click(Key(Part::Mods, "row", at("pet")));
        assert_eq!((i.tab, i.from), (Tab::Pet, Tab::Mods));
        i.show(i.from);
        for id in ["events", "notes"] {
            i.mods_click(Key(Part::Mods, "row", at(id)));
            assert_eq!((i.tab, i.from), (Tab::Alerts, Tab::Mods), "{id}");
            i.show(i.from);
        }
        i.show(Tab::Mods);
        i.mods_click(Key(Part::Mods, "row", at("tasks")));
        assert!(log.lock().unwrap().contains(&json!({"t": "tasks"})) && !i.open);
    }
}
