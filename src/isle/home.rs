//! «Обзор» и таймер.
use super::focus::Lap;
use super::tune::line;
use super::ui::{Key, Kind, Part, Skin, MAIN, PLAIN};
use super::*;
use crate::paint::{r, R, S, TEXT};
use crate::lang::L;
use crate::view::window::quiet;
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// Крупные часы и таймер.
const BIG: S = TEXT.size(460).bold().num().show();
/// Готовые времена, минуты.
const READY: [(u32, L); 5] = [(1, L("1 мин", "1 min")), (5, L("5 мин", "5 min")), (15, L("15 мин", "15 min")), (25, L("25 мин", "25 min")), (60, L("1 час", "1 hour"))];
const MINUTE_MS: f64 = 60_000.0;
const TIMER_LIMIT: f64 = 600.0 * MINUTE_MS;

/// Add a full interval to a plain countdown, never revive an expired timer
/// or affect a Focus round. Preserve the elapsed part and the paused state.
fn extended(t: Timer, now: f64, mins: u32) -> Option<Timer> {
    let extra = f64::from(mins) * MINUTE_MS;
    let left = t.left(now);
    let total = t.total + extra;
    if mins == 0 || t.lap != Lap::Plain || !left.is_finite() || left <= 0.0
        || !t.total.is_finite() || t.total <= 0.0 || total > TIMER_LIMIT
        || !t.end.is_finite() {
        return None;
    }
    Some(Timer { total, end: t.end + extra, paused: t.paused.map(|left| left + extra), ..t })
}

/// Часы вместе с датой.
const LEFT: f32 = 68.9;
/// Модули, у которых есть что посмотреть: их страницы открываются прямо из «Обзора». Второе имя короче, для тесного ряда.
const DOORS: [(&str, Tab, L); 4] = [("games", Tab::Games, L("Игры", "Games")), ("hours", Tab::Hours, L("Время", "Time")), ("focus", Tab::Focus, L("Фокус", "Focus")), ("jot", Tab::Jot, L("Заметки", "Notes"))];
/// Высота их ряда вместе с просветом над ним.
const DOOR: f32 = 44.0;

#[derive(Default)]
pub struct House {
    rings: Vec<Hoop>,
    big: Roll,
    /// Сколько раз ещё прозвенеть и сколько раз уже звенели.
    pub(super) bells: u8,
    rung: u32,
    /// Для чего таймер, если сказали в строке поиска. На диск не пишем.
    pub name: String,
    /// Snapshot of the most recently completed plain timer. This is not a setting.
    completed: Option<(f64, String)>,
    pub(super) repeat_ready: bool,
    completed_id: usize,
}

/// Кружок в «Обзоре»: сколько заполнено и цвет, оба меняются плавно.
struct Hoop {
    id: &'static str,
    v: Tw,
    tone: (C, C, Tw),
    /// Отдача, когда это сеть.
    up: Tw,
}

impl Hoop {
    fn at(id: &'static str, g: &Gauge) -> Hoop {
        Hoop { id, v: Tw::at(g.v), tone: (g.tone, g.tone, Tw::at(1.0)), up: Tw::at(g.net.map_or(0.0, |n| rush(n[1]))) }
    }

    fn go(&mut self, now: f64, g: &Gauge) {
        self.v.go(now, g.v, 0.7, 0.0, OUT);
        self.up.go(now, g.net.map_or(0.0, |n| rush(n[1])), 0.7, 0.0, OUT);
        if self.tone.1 != g.tone {
            let mut k = Tw::at(0.0);
            k.go(now, 1.0, 0.3, 0.0, EASE);
            self.tone = (self.tone(now), g.tone, k);
        }
    }

    fn tone(&self, now: f64) -> C {
        mix(self.tone.0, self.tone.1, self.tone.2.x(now))
    }

    fn busy(&self, now: f64) -> bool {
        self.v.busy(now) || self.up.busy(now) || self.tone.2.busy(now)
    }
}

/// Кружок сети из двух половин: правая заполняется вниз, это загрузка, левая вверх, это отдача. `k`: во сколько раз крупнее 36 точек.
pub(super) fn halves(p: &mut Paint, at: (f32, f32), k: f32, down: (f32, C), up: f32, bold: f32) {
    // просветы сверху и снизу, градусы
    const GAP: f32 = 22.0;
    let long = (180.0 - GAP) / 360.0;
    for (from, part, c) in [(0.0, down.0, down.1), (180.0, up, UPWARD)] {
        p.spin(at, from + GAP / 2.0);
        p.arc(at, 15.5 * k, long, FILL, bold * k);
        p.arc(at, 15.5 * k, long * part.clamp(0.002, 1.0), c, bold * k);
        p.pop();
    }
}

/// Что за дверью: имя в ряду бывает коротким.
pub(super) fn about(n: usize) -> Option<&'static str> {
    DOORS.get(n).map(|d| mods::card(d.0).1.t())
}

/// Сторона кружка, просвет, размер подписи и высота вместе с ней, когда кружков `n`.
fn hoops(n: usize) -> (f32, f32, u16, f32) {
    let (side, gap, size) = if n > 3 { (48.0, 6.0, 110) } else { (52.0, 12.0, 120) };
    (side, gap, size, if n > 0 { side + 5.0 + size as f32 * 0.13 } else { 0.0 })
}

/// Три ноты по очереди, каждая гаснет за 0,9 с. Обычный WAV: 16 бит, два канала.
fn wav() -> Vec<u8> {
    const RATE: u32 = 24000;
    let data: Vec<u8> = (0..RATE * 13 / 10)
        .flat_map(|n| {
            let t = n as f32 / RATE as f32;
            let sum: f32 = [659.0f32, 880.0, 1318.0].iter().enumerate().map(|(n, f)| {
                let t = t - n as f32 * 0.13;
                let loud = if !(0.0..0.9).contains(&t) { 0.0 } else if t < 0.015 { 0.16 * t / 0.015 } else { 0.16 * (0.0001f32 / 0.16).powf((t - 0.015) / 0.885) };
                loud * (t * f * std::f32::consts::TAU).sin()
            }).sum();
            let v = ((sum.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes();
            [v[0], v[1], v[0], v[1]]
        })
        .collect();
    let long = data.len() as u32;
    let mut all = Vec::with_capacity(data.len() + 44);
    all.extend(b"RIFF");
    all.extend((36 + long).to_le_bytes());
    all.extend(b"WAVEfmt ");
    all.extend(16u32.to_le_bytes());
    // без сжатия, два канала
    all.extend([1, 0, 2, 0]);
    all.extend(RATE.to_le_bytes());
    all.extend((RATE * 4).to_le_bytes());
    all.extend([4, 0, 16, 0]);
    all.extend(b"data");
    all.extend(long.to_le_bytes());
    all.extend(data);
    all
}

impl Isle {
    /// Прозвенеть ещё раз, если плашка всё ещё на экране.
    pub(super) fn home_due(&mut self, _n: u8) {
        if self.house.bells == 0 || self.pop != Some(Done) || !self.flag("sound", true) {
            return;
        }
        self.house.bells -= 1;
        self.house.rung += 1;
        self.later(Due::Own(Part::Home, 0), 2.2);
        if quiet() || cfg!(test) {
            return;
        }
        // Windows играет прямо из этой памяти, поэтому она живёт всегда
        static WAV: OnceLock<Vec<u8>> = OnceLock::new();
        let _ = unsafe { PlaySoundW(PCWSTR(WAV.get_or_init(wav).as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
    }

    /// Кадры для крутящихся цифр и кружков просят сами страницы: им хватает половины частоты экрана.
    pub(super) fn home_step(&mut self, _dt: f32) -> bool {
        false
    }

    /// Кружки идут к новым показаниям.
    pub(super) fn home_spin(&self) -> bool {
        self.scene == Open && self.tab == Tab::Home && self.house.rings.iter().any(|h| h.busy(self.now))
    }

    pub(super) fn home_click(&mut self, k: Key) {
        match k.1 {
            "rings" | "cell" => self.show(Tab::Rings),
            "door" => self.show(DOORS.get(k.2).map_or(Tab::Mods, |d| d.1)),
            "step" => {
                let n = (self.mins() + k.2 as u32 * 2).saturating_sub(1).clamp(1, 600);
                self.store("mins", json!(n));
                self.house.big.back = k.2 == 0;
                self.house.big.set(self.now, &span(n as u64 * 60), !self.still);
            }
            // идёт фокус: заменит его только второе нажатие
            "start" | "ready" if !self.focus_sure(k) => {}
            "start" => self.start(self.mins() * 60, ""),
            "ready" => self.start(READY.get(k.2).map_or(5, |m| m.0) * 60, ""),
            "extend" => self.extend_timer(k.2),
            "more" if self.plain_done() && k.2 == self.timer_done_key() => {
                let name = self.timer_done().map_or_else(|| self.house.name.clone(), |(_, name)| name.to_owned());
                self.start(60, &name);
            }
            "repeat" => self.repeat_done(k.2),
            "ok" if self.plain_done_key(k.2) => self.unpop(),
            "reset" => {
                self.store("timer", Value::Null);
                self.set_timer(None);
                self.go();
            }
            "pause" => self.pause(),
            "watch-open" => self.show(Tab::Stopwatch),
            "watch-toggle" | "watch-reset" | "watch-lap" | "watch-view-total" | "watch-view-lap" => self.stopwatch_click(k.1),
            "focus" => self.show(Tab::Focus),
            "jot" => self.show(Tab::Jot),
            "sound" => self.store("sound", json!(!self.flag("sound", true))),
            _ => {}
        }
    }

    /// Сколько минут выбрано.
    fn mins(&self) -> u32 {
        self.pref("mins").as_f64().map_or(5, |m| m.clamp(1.0, 600.0) as u32)
    }

    /// Остановить отсчёт или пустить дальше.
    pub(super) fn pause(&mut self) {
        let Some(mut t) = self.timer else { return };
        (t.end, t.paused) = match t.paused {
            Some(left) => (unix() + left, None),
            None => (t.end, Some(t.end - unix())),
        };
        self.count_from(t);
        self.go();
    }

    /// Продлить обычный таймер без сброса уже прошедшего времени.
    fn extend_timer(&mut self, n: usize) {
        let Some((mins, _)) = READY.get(n) else { return };
        let Some(t) = self.timer.and_then(|t| extended(t, unix(), *mins)) else { return };
        self.count_from(t);
        self.go();
    }

    /// Поставить таймер на столько секунд; `name`: для чего.
    pub(super) fn start(&mut self, secs: u32, name: &str) {
        self.start_total(f64::from(secs) * 1e3, name);
    }

    fn start_total(&mut self, total: f64, name: &str) {
        if self.pop == Some(Done) {
            self.unpop();
        }
        self.house.repeat_ready = false;
        self.focus_leave();
        self.house.name = name.into();
        self.count_from(Timer::new(total, Lap::Plain));
        self.go();
    }

    fn plain_done_key(&self, n: usize) -> bool {
        self.scene == Done && self.pop == Some(Done) && !self.spot.covered
            && self.focus_size().is_none() && self.jot_size().is_none() && n == self.timer_done_key()
    }

    fn plain_done(&self) -> bool {
        self.timer.is_none() && self.plain_done_key(self.timer_done_key())
    }

    fn repeat_done(&mut self, n: usize) {
        // A stale click, a reminder or a Focus completion must never start a timer.
        if !self.plain_done() || !self.house.repeat_ready || n != self.timer_done_key() { return }
        let Some((total, name)) = self.house.completed.clone() else { return };
        self.start_total(total, &name);
    }

    /// Keep a finished-card snapshot during its fade, while disabling its actions.
    pub(super) fn timer_done(&self) -> Option<(f64, &str)> {
        self.house.completed.as_ref().filter(|_| self.house.repeat_ready || self.scene != Done)
            .map(|(total, name)| (*total, name.as_str()))
    }

    /// Zero is reserved for the legacy compact fallback. Each real completion gets
    /// a distinct session key so a held press can't land on a later timer card.
    pub(super) fn timer_done_key(&self) -> usize {
        if self.timer_done().is_some() { self.house.completed_id } else { 0 }
    }

    pub(super) fn timer_done_size(&self) -> (f32, f32, f32) {
        (350.0, if self.timer_done().is_some() { 96.0 } else { 72.0 }, 30.0)
    }

    pub(super) fn timer_done_forget(&mut self) {
        self.house.repeat_ready = false;
        self.house.completed = None;
    }

    /// Считать от `t` и запомнить: таймер переживёт перезапуск.
    pub(super) fn count_from(&mut self, t: Timer) {
        let mut v = json!({"total": t.total, "end": t.end});
        if let Some(left) = t.paused {
            v["paused"] = json!(left);
        }
        if let Some(lap) = t.lap.name() {
            v["lap"] = json!(lap);
        }
        self.store("timer", v);
        self.set_timer(Some(t));
    }

    /// Место питомца в «Обзоре»: от середины островка, от его верха, размер.
    pub(super) fn home_nest(&mut self) -> Option<(f32, f32, f32)> {
        let wide = self.p.as_mut().map_or(125.0, |p| draw::wide(p, "00:00", BIG));
        let down = (self.home_hoops(self.shown_rings().len()).3.max(LEFT) - LEFT) / 2.0;
        Some(((wide + 12.0).round() + 39.0 - self.width_for(Tab::Home) / 2.0, 71.0 + (down + 5.0).round(), 42.0))
    }

    /// Таймер дошёл до конца.
    pub(super) fn rang(&mut self, total: Option<f64>) {
        self.open = false;
        self.focus_yields();
        self.jot_yields();
        // Keep only a valid timer duration that can have been started by this program.
        self.house.completed = total.filter(|t| t.is_finite() && *t > 0.0 && *t <= f64::from(u32::MAX) * 1e3)
            .map(|total| (total, self.house.name.clone()));
        self.house.completed_id = self.house.completed_id.wrapping_add(1).max(1);
        self.house.repeat_ready = self.house.completed.is_some();
        self.hop(9.0, 1.2);
        self.popup(Done, 60.0);
        self.ring_bells();
    }

    /// Плашка уже на экране: прозвенеть, если звук не выключен.
    pub(super) fn ring_bells(&mut self) {
        self.house.bells = 4;
        self.home_due(0);
    }

    /// «Обзор»: `a` шириной 368.
    fn home_hoops(&self, n: usize) -> (f32, f32, u16, f32) {
        let (side, gap, size, tall) = hoops(n);
        let extra = (self.width_for(Tab::Home) - 404.0).clamp(0.0, 140.0) / 140.0 * 12.0;
        let text = size + extra.round() as u16;
        (side + extra, gap, text, if n > 0 { tall + extra + f32::from(text - size) * 0.13 } else { 0.0 })
    }

    pub(super) fn home_room_extra(&self) -> f32 {
        if self.width_for(Tab::Home) == 404.0 { return 0.0; }
        let n = self.shown_rings().len();
        self.home_hoops(n).3.max(LEFT) - hoops(n).3.max(LEFT)
    }

    pub(super) fn home_page(&mut self, p: &mut Paint, a: R) {
        let (now, list, was) = (self.now, self.shown_rings(), p.alpha);
        let (side, gap, size, tall) = self.home_hoops(list.len());
        let row = tall.max(LEFT);
        let y = (a.y + (row - LEFT) / 2.0).round();
        draw::roll(p, &self.clock, BIG, now, (a.x, y + 26.0), 0.0, INK);
        line(p, &self.time().long(), TEXT, r(a.x, y + 52.0, 240.0, 16.9), 0.0, DIM);
        let went = self.went(Tab::Home);
        // пока страницы не было видно, показания менялись: начинаем с нынешних
        if went < 0.01 || self.still {
            self.house.rings.clear();
        }
        self.house.rings.retain(|h| list.contains(&h.id));
        let wide = list.len() as f32 * (side + gap) - gap;
        let (x, y) = (a.right() - wide, (a.y + (row - tall) / 2.0).round());
        // кружки ведут к их выбору: под курсором приподнимаются все вместе
        let all = Key(Part::Home, "rings", 0);
        if !list.is_empty() {
            self.ui.hit(r(x, y, wide, tall), all, Kind::Push);
        }
        let near = self.ui.tw(all, 0, if self.ui.over == Some(all) { 1.035 } else { 1.0 }, 0.35, OUT) * self.ui.sink(all, 0.97);
        p.push(r(x, y, wide, side).mid(), (near, near), (0.0, 0.0));
        let sweep = if self.still { 1.0 } else { bend(OUT, (went - 0.12) / 0.9) };
        for (n, id) in list.into_iter().enumerate() {
            let Some(g) = self.vals.iter().find(|g| g.0 == id).map(|g| &g.1) else { continue };
            let at = self.house.rings.iter().position(|h| h.id == id).unwrap_or_else(|| {
                self.house.rings.push(Hoop::at(id, g));
                self.house.rings.len() - 1
            });
            let hoop = &mut self.house.rings[at];
            hoop.go(now, g);
            self.live |= hoop.busy(now);
            let (part, up, c) = (hoop.v.x(now) / 100.0 * sweep, hoop.up.x(now) / 100.0 * sweep, hoop.tone(now));
            // кружки всплывают по очереди
            let (k, by) = self.rise(went, 0.06 + n as f32 * 0.05, 0.55);
            p.alpha = was * k;
            let ((name, unit), k, x) = (ui::gauge_name(id), side / 36.0, x + side / 2.0 + n as f32 * (side + gap));
            let half = p.snap(y) + side / 2.0;
            let mid = (x, half + by);
            if let Some([down, upped]) = g.net {
                halves(p, mid, k, (part, c), up, 3.0);
                // сверху загрузка, снизу отдача, каждая цветом своей половины
                let s = TEXT.size(120).bold().num().show().mid();
                line(p, &quick(down), s, r(x - 30.0, half - 14.6, 60.0, 15.6), by, mix(c, INK, 0.35));
                line(p, &quick(upped), s, r(x - 30.0, half - 1.4, 60.0, 15.6), by, mix(UPWARD, INK, 0.35));
                line(p, t!("МБ/с", "MB/s"), TEXT.size(size).mid(), r(x - 40.0, y + side + 5.0, 80.0, tall - side - 5.0), by, DIM);
                continue;
            }
            p.arc(mid, 15.5 * k, 1.0, FILL, 3.0 * k);
            // при нуле остаётся точка: видно, откуда кружок растёт
            p.arc(mid, 15.5 * k, part.clamp(0.0005, 1.0), c, 3.0 * k);
            let s = TEXT.size(140).bold().num().show().mid();
            line(p, &format!("{}{unit}", g.v), s, r(x - 30.0, half - 9.1, 60.0, 18.2), by, INK);
            line(p, name, TEXT.size(size).mid(), r(x - 40.0, y + side + 5.0, 80.0, tall - side - 5.0), by, DIM);
        }
        p.pop();
        p.alpha = was;
        let (cells, rows) = (!self.spare_cells().is_empty(), self.home_rows());
        if cells {
            self.cells_row(p, r(a.x, a.y + row + 10.0, a.w, 30.0), went);
        }
        if self.sky_on() {
            self.sky_row(p, r(a.x, a.y + row + if cells { 46.0 } else { 10.0 }, a.w, 30.0));
        }
        let row = row + rows;
        self.vol_row(p, r(a.x, a.y + row + 16.0, a.w, 22.0));
        if self.loud.bright.is_some() {
            self.sun_row(p, r(a.x, a.y + row + 52.0, a.w, 22.0));
        }
        if self.clip_on() {
            // строк две: кнопка посередине между ними
            let (y, side) = if self.loud.bright.is_some() { (45.0, 32.0) } else { (27.0, 30.0) };
            self.clip_door(p, (a.right() - side / 2.0, a.y + row + y), side);
        }
        let down = if self.loud.bright.is_some() { 74.0 } else { 38.0 };
        self.doors_row(p, r(a.x, a.y + row + down + DOOR - 30.0, a.w, 30.0), went);
    }

    /// Какие из дверей показать: по номеру в `DOORS`.
    fn doors(&self) -> Vec<usize> {
        (0..DOORS.len()).filter(|n| self.has(DOORS[*n].0)).collect()
    }

    /// Сколько места внизу «Обзора» занимают двери к модулям.
    pub(super) fn home_foot(&self) -> f32 {
        if self.doors().is_empty() { 0.0 } else { DOOR }
    }

    /// Двери к модулям: история игр и остальное открываются одним щелчком, без похода в настройки.
    fn doors_row(&mut self, p: &mut Paint, a: R, went: f32) {
        let list = self.doors();
        let wide = (a.w - 8.0 * (list.len() as f32 - 1.0)) / list.len().max(1) as f32;
        const ICON: f32 = 16.0;
        const GAP: f32 = 7.0;
        let room = wide - ICON - GAP - 20.0;
        // полные имена, только если помещаются все: вперемешку с короткими ряд пестрит
        let full = list.iter().all(|n| p.exact(mods::card(DOORS[*n].0).0.t(), TEXT) <= room);
        let was = p.alpha;
        for (at, n) in list.into_iter().enumerate() {
            let (id, _, short) = DOORS[n];
            let (name, _, icon) = mods::card(id);
            let name = if full { name.t() } else { short.t() };
            let (k, by) = self.rise(went, 0.16 + at as f32 * 0.05, 0.55);
            let b = r(a.x + (wide + 8.0) * at as f32, a.y, wide, a.h);
            let key = Key(Part::Home, "door", n);
            self.ui.hit(b, key, Kind::Push);
            let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.96));
            p.alpha = was * k;
            p.push(b.mid(), (sink, sink), (0.0, by));
            p.fill(b, 15.0, mix(FILL, 0xffffff2e, hot));
            let long = p.exact(name, TEXT);
            let x = b.mid().0 - (ICON + GAP + long) / 2.0;
            p.icon(icon, r(x, b.mid().1 - ICON / 2.0, ICON, ICON), mix(DIM, self.look.main, hot), 1.9);
            ui::say(p, name, TEXT, r(x + ICON + GAP, b.y, long + 2.0, b.h), INK);
            p.pop();
        }
        p.alpha = was;
    }

    /// Страница таймера: `a` шириной 368.
    pub(super) fn timer_page(&mut self, p: &mut Paint, a: R) {
        let key = |name, n| Key(Part::Home, name, n);
        // круг «Фокуса» живёт на своей странице, а здесь можно поставить таймер вместо него
        let timer = self.timer.filter(|t| t.lap == Lap::Plain);
        let text = if timer.is_some() { self.left.text.clone() } else { span(self.mins() as u64 * 60) };
        if self.house.big.text != text {
            // страницу только открыли: число сразу на месте
            let slow = !self.still && self.went(Tab::Timer) > 0.05;
            self.house.big.back = false;
            self.house.big.set(self.now, &text, slow);
        }
        draw::roll(p, &self.house.big, BIG, self.now, (a.x, a.y + 26.0), 0.0, INK);
        self.live |= self.house.big.busy(self.now);
        // справа налево: главная кнопка, левее её остальные
        let (y, end) = (a.y + 8.0, a.right());
        let (main, name) = match timer {
            None => ("start", t!("Старт", "Start")),
            Some(t) => ("pause", if t.paused.is_some() { t!("Дальше", "Resume") } else { t!("Пауза", "Pause") }),
        };
        let wide = p.exact(name, MAIN.s) + 30.0;
        self.pill(p, key(main, 0), r(end - wide, y, wide, 36.0), name, MAIN);
        let end = end - wide - 8.0;
        if timer.is_some() {
            let wide = p.exact(t!("Сброс", "Reset"), TEXT) + 30.0;
            self.pill(p, key("reset", 0), r(end - wide, y, wide, 36.0), t!("Сброс", "Reset"), PLAIN);
        } else {
            for (n, sign) in ["−", "+"].into_iter().enumerate() {
                self.pill(p, key("step", n), r(end - 80.0 + 44.0 * n as f32, y, 36.0, 36.0), sign, Skin { s: TEXT.size(180), ..PLAIN });
            }
        }
        let wide = (a.w - 32.0) / 5.0;
        if let Some(t) = timer {
            let now = unix();
            let limit = t.total + MINUTE_MS > TIMER_LIMIT;
            let label = if limit { t!("Предел: 10 часов", "Limit: 10 hours") } else { t!("Добавить время", "Add time") };
            ui::say(p, label, TEXT.size(110).mid(), r(a.x, a.y + 46.0, a.w, 18.0), DIM);
            for (n, (mins, name)) in READY.into_iter().enumerate() {
                let b = r(a.x + (wide + 8.0) * n as f32, a.y + 66.0, wide, 36.0);
                let label = format!("+{}", name.t());
                let how = Skin { s: TEXT.size(115), ..PLAIN };
                if extended(t, now, mins).is_some() {
                    self.pill(p, key("extend", n), b, &label, how);
                } else {
                    p.fill(b, 18.0, FILL);
                    ui::say(p, &label, how.s.mid(), b, DIM);
                }
            }
        } else {
            for (n, (mins, name)) in READY.into_iter().enumerate() {
                // набранное время светлее: видно, что пустит «Старт»
                let on = self.ui.tw(key("ready", n), 4, (mins == self.mins()) as u8 as f32, 0.25, EASE);
                let how = Skin { bg: mix(FILL, 0x5a5a61ff, on), hot: mix(PLAIN.hot, 0x6a6a72ff, on), ..PLAIN };
                self.pill(p, key("ready", n), r(a.x + (wide + 8.0) * n as f32, a.y + 66.0, wide, 36.0), &name, how);
            }
        }
        let asks = self.ui.tw(key("start", 0), 3, self.focus_asks(Part::Home) as u8 as f32, 0.2, EASE);
        for (text, c, seen) in [(t!("Звук, когда время выйдет", "A sound when the time is up"), INK, 1.0 - 2.0 * asks), (t!("Нажмите ещё раз: таймер заменит фокус", "Press again: the timer replaces focus"), AMBER, 2.0 * asks - 1.0)] {
            if seen > 0.0 {
                ui::say(p, text, TEXT, r(a.x, a.y + 111.0, 300.0, 26.0), ui::fade(c, seen));
            }
        }
        self.switch(p, key("sound", 0), (a.right(), a.y + 124.0), self.flag("sound", true));
        let mut y = a.y + 147.0;
        for (on, text, name, button) in [(self.focus_on(), t!("Круги работы и отдыха", "Rounds of work and rest"), "focus", t!("Фокус", "Focus")), (self.jot_on(), t!("Дела и напоминания", "To-dos and reminders"), "jot", t!("Заметки", "Notes"))] {
            if on {
                self.label(p, r(a.x, y + 1.0, 260.0, 26.0), text);
                let wide = p.exact(button, TEXT) + 26.0;
                self.pill(p, key(name, 0), r(a.right() - wide, y, wide, 28.0), button, PLAIN);
                y += 38.0;
            }
        }
        self.label(p, r(a.x, y + 1.0, 238.0, 26.0), t!("Измерить время", "Measure elapsed time"));
        let name = t!("Секундомер", "Stopwatch");
        let wide = p.exact(name, TEXT) + 26.0;
        self.pill(p, key("watch-open", 0), r(a.right() - wide, y, wide, 28.0), name, PLAIN);
    }

    #[cfg(debug_assertions)]
    pub(super) fn house_report(&self) -> Value {
        json!({"name": self.house.name, "mins": self.mins(), "big": self.house.big.text, "back": self.house.big.back, "rung": self.house.rung, "bells": self.house.bells,
            "timer": self.timer.filter(|t| t.lap == Lap::Plain).map(|t| json!({"total": t.total, "left": t.left(unix()), "paused": t.paused.is_some()})), "rings": self.house.rings.iter().map(|h| (h.id, h.v.x(self.now), h.v.b)).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isle(keep: Value) -> Isle {
        Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(|_| {}), false)
    }

    #[test]
    fn sound() {
        let all = wav();
        let n = |at: usize| u32::from_le_bytes(all[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&all[..4], &all[8..16], n(4), n(40)), (&b"RIFF"[..], &b"WAVEfmt "[..], all.len() - 8, all.len() - 44));
        let loud: Vec<i16> = all[44..].chunks(4).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let peak = |a: f32, b: f32| loud[(a * 24000.0) as usize..(b * 24000.0) as usize].iter().map(|v| v.unsigned_abs()).max().unwrap();
        // первая нота вступает мягко, три вместе не хрипят, к концу тишина
        assert!(peak(0.0, 0.001) < 1000 && (4500..5300).contains(&peak(0.0, 0.1)) && peak(0.0, 1.3) < 12000 && peak(1.25, 1.3) < 5);
    }

    #[test]
    fn minutes() {
        let mut i = isle(json!({}));
        let step = |i: &mut Isle, n: usize| {
            i.home_click(Key(Part::Home, "step", n));
            i.mins()
        };
        assert_eq!((i.mins(), step(&mut i, 0), step(&mut i, 1), step(&mut i, 1)), (5, 4, 5, 6));
        i.keep.insert("mins".into(), json!(1));
        assert_eq!(step(&mut i, 0), 1);
        i.keep.insert("mins".into(), json!(600));
        assert_eq!(step(&mut i, 1), 600);
        i.keep.insert("mins".into(), json!("много"));
        assert_eq!(i.mins(), 5);
    }

    #[test]
    fn running() {
        let mut i = isle(json!({}));
        let press = |i: &mut Isle, name, n| i.home_click(Key(Part::Home, name, n));
        press(&mut i, "ready", 3);
        assert!(i.timer.is_some_and(|t| t.total == 15e5) && i.left.text == "25:00" && i.pref("timer")["paused"].is_null());
        press(&mut i, "pause", 0);
        let left = i.pref("timer")["paused"].as_f64().unwrap();
        assert!((14.9e5..=15e5).contains(&left));
        // после перезапуска таймер стоит там же
        assert!(isle(Value::Object(i.keep.clone())).timer.is_some_and(|t| t.paused == Some(left)));
        press(&mut i, "pause", 0);
        assert!(i.timer.is_some_and(|t| t.paused.is_none() && (t.left(unix()) - left).abs() < 100.0));
        press(&mut i, "reset", 0);
        assert!(i.timer.is_none() && i.pref("timer").is_null());
    }

    #[test]
    fn extension_preserves_elapsed_and_obeys_limit() {
        let t = Timer { total: 300_000.0, end: 1_000_000.0, paused: None, lap: Lap::Plain };
        let now = 900_000.0;
        let plus = extended(t, now, 5).unwrap();
        assert_eq!((plus.total, plus.end, plus.paused), (600_000.0, 1_300_000.0, None));
        assert_eq!(t.total - t.left(now), plus.total - plus.left(now));
        let paused = Timer { paused: Some(120_000.0), ..t };
        let plus = extended(paused, now, 1).unwrap();
        assert_eq!(plus.paused, Some(180_000.0));
        assert_eq!(paused.total - paused.left(now), plus.total - plus.left(now));
        let near = Timer { total: TIMER_LIMIT - MINUTE_MS, ..paused };
        assert_eq!(extended(near, now, 1).unwrap().total, TIMER_LIMIT);
        assert!(extended(near, now, 5).is_none());
        assert!(extended(Timer { total: TIMER_LIMIT, ..paused }, now, 1).is_none());
        assert!(extended(Timer { lap: Lap::Work, ..t }, now, 1).is_none());
        assert!(extended(t, t.end, 1).is_none());
        assert!(extended(t, now, 0).is_none());
    }

    #[test]
    fn extending_keeps_timer_name_pause_schedule_and_persistence() {
        let mut i = isle(json!({}));
        i.show(Tab::Timer);
        i.start(300, "tea");
        let before = i.timer.unwrap();
        i.clicked(Key(Part::Home, "extend", 1));
        let after = i.timer.unwrap();
        assert_eq!((after.total, after.end), (before.total + 300_000.0, before.end + 300_000.0));
        assert_eq!(i.house.name, "tea");
        assert_eq!(i.due.iter().filter(|d| d.0 == Due::Timer).count(), 1);
        i.pause();
        let before = i.timer.unwrap();
        i.clicked(Key(Part::Home, "extend", 0));
        let after = i.timer.unwrap();
        assert_eq!(after.paused, before.paused.map(|left| left + MINUTE_MS));
        assert_eq!(after.total, before.total + MINUTE_MS);
        assert!(!i.due.iter().any(|d| d.0 == Due::Timer));
        assert_eq!(Timer::read(i.pref("timer")), Some(after));
        assert_eq!(isle(Value::Object(i.keep.clone())).timer, Some(after));
        i.pause();
        assert_eq!(i.due.iter().filter(|d| d.0 == Due::Timer).count(), 1);
        i.count_from(Timer::new(300_000.0, Lap::Work));
        let before = i.timer;
        let saved = i.pref("timer").clone();
        i.clicked(Key(Part::Home, "extend", 0));
        assert_eq!(i.timer, before);
        assert_eq!(i.pref("timer"), &saved);
        i.home_click(Key(Part::Home, "reset", 0));
        i.clicked(Key(Part::Home, "extend", 0));
        assert!(i.timer.is_none());
    }

    #[test]
    fn repeat_completed_timer_uses_extended_duration_and_name_once() {
        let mut i = isle(json!({"sound":false}));
        i.show(Tab::Timer);
        i.start(300, "tea");
        i.clicked(Key(Part::Home, "extend", 1));
        i.pause();
        i.clicked(Key(Part::Home, "extend", 0));
        i.pause();
        let total = i.timer.unwrap().total;
        assert_eq!(total, 660_000.0);
        // Actual expiration path, including a timer whose end passed while the PC slept.
        i.set_timer(Some(Timer { end: unix() - 10_000.0, ..i.timer.unwrap() }));
        assert!(i.timer.is_none() && i.pref("timer").is_null() && i.plain_done());
        assert_eq!(i.timer_done(), Some((total, "tea")));
        assert_eq!(i.timer_done_size(), (350.0, 96.0, 30.0));
        let first = i.timer_done_key();
        assert_ne!(first, 0);
        i.spot.covered = true;
        i.clicked(Key(Part::Home, "repeat", first));
        assert!(i.timer.is_none(), "covered card cannot be clicked");
        i.spot.covered = false;
        let before = unix();
        i.clicked(Key(Part::Home, "repeat", first));
        let repeated = i.timer.unwrap();
        assert_eq!((repeated.total, repeated.paused, repeated.lap), (total, None, Lap::Plain));
        assert!(repeated.end >= before + total && repeated.end <= unix() + total);
        assert_eq!(i.house.name, "tea");
        assert!(i.pop.is_none() && !i.house.repeat_ready);
        assert_eq!(i.due.iter().filter(|d| d.0 == Due::Timer).count(), 1);
        i.clicked(Key(Part::Home, "repeat", first)); // late double-click
        assert_eq!(i.timer, Some(repeated));

        i.start(120, "water");
        i.set_timer(Some(Timer { end: unix() - 1.0, ..i.timer.unwrap() }));
        let second = i.timer_done_key();
        assert_ne!(first, second);
        for name in ["repeat", "more", "ok"] {
            i.clicked(Key(Part::Home, name, first)); // old press reaches a distinct completed card
            assert!(i.timer.is_none() && i.pop == Some(Done));
        }
        i.clicked(Key(Part::Home, "repeat", second));
        assert_eq!(i.timer.unwrap().total, 120_000.0);
        assert_eq!(i.house.name, "water");
    }

    #[test]
    fn restored_expired_timer_can_repeat_but_dismissed_card_cannot() {
        let total = 90_000.0;
        let mut i = isle(json!({"sound":false, "timer": {"total": total, "end": unix() - 36e5}}));
        assert!(i.plain_done());
        assert_eq!(i.timer_done(), Some((total, ""))); // names are session-only, as before
        let first = i.timer_done_key();
        i.clicked(Key(Part::Home, "repeat", first));
        assert_eq!(i.timer.unwrap().total, total);
        i.set_timer(Some(Timer { end: unix() - 1.0, ..i.timer.unwrap() }));
        let second = i.timer_done_key();
        i.clicked(Key(Part::Home, "ok", second));
        i.clicked(Key(Part::Home, "repeat", second));
        assert!(i.timer.is_none() && i.pref("timer").is_null());
        let restored = isle(Value::Object(i.keep.clone()));
        assert!(restored.house.completed.is_none() && !restored.house.repeat_ready);
    }

    #[test]
    fn repeat_cannot_replace_focus_or_reminder_card() {
        let mut i = isle(json!({"sound":false, "focus":true, "jot":true}));
        i.set_timer(Some(Timer { total: 60_000.0, end: unix() - 1.0, paused: None, lap: Lap::Plain }));
        assert!(i.house.repeat_ready);
        let first = i.timer_done_key();
        i.unpop();
        i.count_from(Timer { total: 60_000.0, end: unix() - 1.0, paused: None, lap: Lap::Rest });
        assert!(i.focus_size().is_some() && i.pop == Some(Done));
        let timer = i.timer;
        i.clicked(Key(Part::Home, "repeat", first));
        assert_eq!(i.timer, timer);
        assert!(i.focus_size().is_some() && !i.house.repeat_ready);
        i.focus_yields();
        i.unpop();
        i.set_timer(Some(Timer { total: 60_000.0, end: unix() - 1.0, paused: None, lap: Lap::Plain }));
        let second = i.timer_done_key();
        i.unpop();
        i.fixed = Moment::of("2027-01-02T12:00:00");
        let at = launch::when::secs(&i.time()) - 10;
        i.jot_put(crate::jot::Note { text: "Tea".into(), at: Some(at), ..Default::default() }, 0.0);
        i.now += 3.0;
        i.overdue();
        assert!(i.jot_size().is_some() && i.pop == Some(Done));
        i.clicked(Key(Part::Home, "repeat", second));
        assert!(i.timer.is_none() && i.jot_size().is_some() && !i.house.repeat_ready);
    }

    #[test]
    fn bells() {
        let mut i = isle(json!({}));
        i.show(Tab::Timer);
        i.set_timer(Some(Timer { total: 6e4, end: unix() - 1.0, paused: None, lap: Lap::Plain }));
        assert!(i.timer.is_none() && !i.open && i.pop == Some(Done) && i.house.rung == 1);
        for _ in 0..9 {
            i.home_due(0);
        }
        assert_eq!(i.house.rung, 4);
        i.home_click(Key(Part::Home, "more", i.timer_done_key()));
        assert!(i.pop.is_none() && i.timer.is_some_and(|t| t.total == 6e4));
        // закрыли плашку или выключили звук: больше не звенит
        i.rang(None);
        i.home_click(Key(Part::Home, "ok", 0));
        i.home_due(0);
        assert!(i.pop.is_none() && i.house.rung == 5);
        i.home_click(Key(Part::Home, "sound", 0));
        i.rang(None);
        assert_eq!(i.house.rung, 5);
    }

    /// Дверь есть, пока стоит модуль, и «назад» ведёт в «Обзор».
    #[test]
    fn doors() {
        let mut i = isle(json!({}));
        i.show(Tab::Home);
        let low = i.page_tall();
        assert!(i.doors().is_empty() && i.home_foot() == 0.0);
        for (id, ..) in DOORS {
            i.mod_turn(id);
        }
        assert_eq!((i.doors(), i.page_tall()), (vec![0, 1, 2, 3], low + DOOR));
        for (n, (_, tab, _)) in DOORS.into_iter().enumerate() {
            i.show(Tab::Home);
            i.home_click(Key(Part::Home, "door", n));
            assert!(i.tab == tab && i.from == Tab::Home, "{:?}", tab.name());
        }
        i.mod_turn("games");
        i.mod_turn("hours");
        crate::played::turn(false);
        assert_eq!(i.doors(), [2, 3]);
    }

    #[test]
    fn circles() {
        assert_eq!([0, 2, 4].map(|n| (hoops(n).3 * 10.0).round()), [0.0, 726.0, 673.0]);
    }
}
