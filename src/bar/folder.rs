//! Папки в доке. Папка с диска раскрывается веером свежих файлов, папка с программами показывает их карточкой.
use super::*;
use crate::paint::{mix, TEXT};
use crate::piles;

/// Чем разделены программы одной папки в списке закреплённых: такого знака в их именах не бывает.
const JOIN: char = '\u{1f}';
const CAP: C = 0x0b0b0ee6;
const INK: C = 0xf5f5f7ff;

/// Раскрытый веер.
#[derive(Default)]
pub(super) struct Fan {
    key: String,
    /// Середина значка, из которого он вылетел.
    x: f32,
    k: Vec<Glide>,
    from: Option<Instant>,
    /// Что уже просили у потока папок.
    asked: (Vec<String>, u32),
}

impl Fan {
    /// Файлы вылетают один за другим, а возвращаются все сразу.
    pub fn go(&mut self, on: bool, now: Instant, dt: f32, calm: bool) -> bool {
        let Some(from) = self.from else { return false };
        let mut moving = false;
        for (n, g) in self.k.iter_mut().enumerate() {
            let out = on && (calm || now >= from + Duration::from_millis(14 * n as u64));
            let to = out as u8 as f32;
            if calm { *g = Glide::at(to) } else { moving |= g.go(to, dt, if on { 21.0 } else { 34.0 }) | on != out }
        }
        moving
    }
}

impl View {
    // ---------- закреплённые: папка хранится одной строкой ----------

    pub(super) fn packed(&self) -> Vec<String> {
        self.pins.iter().map(|k| self.groups.get(k).map_or_else(|| k.clone(), |l| format!("{k}={}", l.join(&JOIN.to_string())))).collect()
    }

    pub(super) fn unpack(&mut self, list: Vec<String>) {
        self.groups.clear();
        self.pins = Vec::new();
        for k in list {
            match k.split_once('=').filter(|_| k.starts_with('+')) {
                Some((id, inside)) => {
                    self.groups.insert(id.into(), inside.split(JOIN).filter(|k| !k.is_empty()).map(String::from).collect());
                    self.pins.push(id.into());
                }
                None => self.pins.push(k),
            }
        }
    }

    /// Что лежит в папке, для подписи под курсором.
    pub(super) fn inside(&self, key: &str) -> String {
        let all: Vec<&str> = self.groups.get(key).into_iter().flatten().filter_map(|k| self.names.get(k)).map(String::as_str).collect();
        match all.len() {
            0 => t!("Пустая папка", "Empty folder").into(),
            1..=3 => all.join(", "),
            n => f!("{} и ещё {}", "{} and {} more", all[..2].join(", "), n - 2),
        }
    }

    fn fresh(&self, sign: &str) -> String {
        (1..).map(|n| format!("{sign}{n}")).find(|k| !self.pins.contains(k)).unwrap_or_default()
    }

    /// Программу отпустили над папкой.
    pub(super) fn put_in(&mut self, key: &str, group: &str) {
        if !self.names.contains_key(key) {
            self.act(json!({"t": "dock", "do": "own", "id": key, "on": true}));
            let name = self.item(key).map(|i| i.name.clone()).unwrap_or_default();
            self.names.insert(key.into(), name);
        }
        let Some(l) = self.groups.get_mut(group) else { return };
        if !l.iter().any(|k| k == key) {
            l.push(key.into());
        }
        self.pins.retain(|p| p != key);
        self.gather();
        // значок уже внутри: лететь обратно на своё место ему незачем
        if let Some(i) = self.item_mut(key).filter(|i| i.gone) {
            i.a = 0.0;
        }
        self.jump(&group.to_string(), Instant::now());
    }

    /// Выбор в меню: черта, папка с программами, папка с диска.
    pub(super) fn sorted(&mut self, key: &str, deed: u8, out: Option<String>) {
        let mut pins = self.pins.clone();
        let at = pins.iter().position(|p| p == key);
        match (deed, at) {
            (0, Some(at)) if key.starts_with('|') => drop(pins.remove(at)),
            (0, Some(at)) => pins.insert(at + 1, self.fresh("|u")),
            (1, Some(at)) if key.starts_with('+') => {
                let all = self.groups.remove(key).unwrap_or_default();
                pins.remove(at);
                let new: Vec<String> = all.into_iter().filter(|k| !pins.contains(k)).collect();
                pins.splice(at..at, new);
            }
            (1, Some(at)) => {
                let id = self.fresh("+");
                self.groups.insert(id.clone(), vec![key.into()]);
                pins[at] = id;
            }
            (2, _) => {
                let Some(g) = out else { return };
                let left = self.groups.get_mut(&g).map_or(0, |l| {
                    l.retain(|k| k != key);
                    l.len()
                });
                let at = pins.iter().position(|p| *p == g).unwrap_or(pins.len().saturating_sub(1));
                if !pins.iter().any(|p| p == key) {
                    pins.insert((at + 1).min(pins.len()), key.into());
                }
                if left == 0 {
                    self.groups.remove(&g);
                    pins.retain(|p| *p != g);
                }
            }
            (3, _) => return self.act(json!({"t": "dock", "do": "whole", "id": key})),
            (4, _) => {
                self.stacks.retain(|k| k != key);
                self.act(json!({"t": "dock", "do": "stacks", "list": self.stacks}));
                return self.gather();
            }
            _ => return,
        }
        self.set_pins(pins);
        self.gather();
    }

    // ---------- папка с диска ----------

    /// Просит следить за папками: список или размер картинок сменился.
    pub(super) fn piles(&mut self) {
        let side = (40.0 * 13.0 / 13.0 * self.spot.scale).round() as u32;
        if self.fan.asked.0 != self.stacks || self.fan.asked.1 != side {
            self.fan.asked = (self.stacks.clone(), side);
            self.act(json!({"t": "dock", "do": "piles", "ids": self.stacks, "side": side}));
        }
    }

    /// Файлы пришли. `total`: сколько их всего, `fresh`: сколько появилось с прошлого раза.
    pub(super) fn filed(&mut self, key: String, list: Vec<File>, total: u32, fresh: u32) {
        let list = list.into_iter().map(|f| { let icon = f.pic.clone().map(|p| Icon { pics: vec![p], bmp: Vec::new() }); (f, icon) }).collect();
        self.files.insert(key.clone(), (list, total));
        let open = self.leaf(Pop::Fan).on && self.fan.key == key;
        let was = self.item(&key).map_or(0, |i| i.live.count);
        if let Some(i) = self.item_mut(&key) {
            i.live.count = if open { 0 } else { fresh };
        }
        if open {
            self.act(json!({"t": "dock", "do": "opened", "id": key}));
            let rows = self.fanned();
            self.fan.k.resize(rows, Glide::at(0.0));
            let (w, h) = self.measure(Pop::Fan);
            let l = &mut self.leaf[Pop::Fan as usize];
            (l.w, l.h) = (w, h);
        } else if fresh > was {
            self.jump(&key, Instant::now());
        }
        self.live = true;
    }

    /// Сколько строк в веере: файлы и «вся папка».
    fn fanned(&self) -> usize {
        let e = self.em(1.0);
        let fit = ((self.tall - ABOVE - 1.0 * e) / (STEP * e)).floor().max(2.0) as usize - 1;
        self.files.get(&self.fan.key).map_or(0, |f| f.0.len()).min(fit).min(piles::MOST) + 1
    }

    pub(super) fn unfold(&mut self, key: &str, x: f32) {
        (self.fan.key, self.fan.x, self.fan.from) = (key.into(), x, Some(Instant::now()));
        self.fan.k = vec![Glide::at(0.0); self.fanned()];
        if let Some(i) = self.item_mut(key) {
            i.live.count = 0;
        }
        self.act(json!({"t": "dock", "do": "opened", "id": key}));
    }

    pub(super) fn fan_size(&self) -> (f32, f32) {
        (21.0 * self.em(1.0), (self.fanned() as f32 * STEP + 0.6) * self.em(1.0))
    }

    /// Выбрали строку веера: левая кнопка открывает, остальные показывают файл в папке.
    pub(super) fn pick(&mut self, n: usize, button: u8) {
        let key = self.fan.key.clone();
        if n + 1 >= self.fan.k.len() {
            self.act(json!({"t": "dock", "do": "whole", "id": key}));
        } else if let Some((f, _)) = self.files.get(&key).and_then(|l| l.0.get(n)) {
            self.act(json!({"t": "dock", "do": if button == 0 { "open" } else { "reveal" }, "path": f.path}));
        }
        self.shut();
    }

    pub(super) fn fan_card(&mut self, p: &mut Paint, on: bool) {
        let e = self.em(1.0);
        let rows = self.fan.k.len();
        let s = TEXT.size((e * 10.0).round() as u16);
        let side = 40.0 / 13.0 * e;
        let start = (self.fan.x, self.tall - 41.0);
        let total = self.files.get(&self.fan.key).map_or(0, |f| f.1) as usize;
        // дальние строки рисуем первыми: ближние вылетают поверх
        for n in (0..rows).rev() {
            let k = self.fan.k[n].x.clamp(0.0, 1.0);
            if k < 0.01 {
                continue;
            }
            // веер уходит влево всё сильнее, и строки наклоняются вслед за дугой
            let t = (n as f32 + 0.5) / 9.0;
            let end = (start.0 - 3.4 * e * t * t, self.tall - ABOVE - (n as f32 + 0.5) * STEP * e);
            let at = (start.0 + (end.0 - start.0) * k * k, start.1 + (end.1 - start.1) * k);
            let id = Id::File(n);
            let (hot, firm) = (self.glow(id), self.push(id));
            let z = (0.45 + 0.55 * k) * (1.0 + 0.07 * hot - 0.05 * firm);
            p.spin(at, 9.0 * t * k);
            p.push(at, (z, z), (0.0, 0.0));
            p.alpha = (k * 1.8).min(1.0);
            let a = r(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
            let last = n + 1 == rows;
            let text = if last {
                let more = total.saturating_sub(rows - 1);
                if total == 0 { t!("Пока пусто, открыть папку", "Empty for now, open the folder").into() } else if more > 0 { f!("Вся папка, ещё {more}", "Open folder, {more} more") } else { t!("Вся папка", "Open folder").into() }
            } else {
                self.files.get(&self.fan.key).and_then(|f| f.0.get(n)).map(|f| f.0.name.clone()).unwrap_or_default()
            };
            if last {
                let c = a.grow(-0.25 * e);
                p.cast(r(c.x + 4.0, c.y + 7.0, c.w - 8.0, c.h - 8.0), c.h / 2.0 - 4.0, 7.0, 0.5);
                p.fill(c, c.h / 2.0, mix(0xf5f5f7ff, 0xffffffff, hot));
                p.icon("M5 12h13M12.5 6.5 18 12l-5.5 5.5", c.grow(-0.6 * e), 0x111114ff, 2.0);
            } else if let Some((f, icon)) = self.files.get_mut(&self.fan.key).and_then(|l| l.0.get_mut(n)) {
                if let Some(b) = icon.as_mut().and_then(|i| i.bitmap(p, false)) {
                    if f.photo {
                        // фото и видео целиком, в своих пропорциях
                        let (w, h) = f.pic.as_ref().map_or((1.0, 1.0), |i| (i.1 as f32, i.2 as f32));
                        let m = (side / w).min(side / h);
                        let c = r(at.0 - w * m / 2.0, at.1 - h * m / 2.0, w * m, h * m);
                        p.cast(r(c.x + 2.0, c.y + 5.0, c.w - 4.0, c.h - 4.0), 3.0, 6.0, 0.55);
                        p.image(&b, c, 0.35 * e, 1.0);
                        p.border(c, 0.35 * e, 1.0, 0xffffff40);
                    } else {
                        p.image(&b, a, 0.0, 1.0);
                    }
                }
            }
            // название проявляется, когда файл уже почти на месте
            let show = ((k - 0.55) / 0.45).clamp(0.0, 1.0);
            let w = p.wide(&text, s).min(13.5 * e) + 1.4 * e;
            let b = r(a.x - 0.7 * e - w, at.1 - 0.95 * e, w, 1.9 * e);
            if show > 0.01 {
                p.alpha = show;
                p.fill(b, 0.7 * e, mix(CAP, 0x3b82f6ff, hot));
                p.border(b, 0.7 * e, 1.0, 0xffffff1f);
                p.text(&text, s, r(b.x + 0.7 * e, b.y, b.w - 1.35 * e, b.h), INK);
            }
            p.pop();
            p.pop();
            if on && k > 0.5 {
                let hit = r(b.x, end.1 - STEP * e / 2.0, a.right() + 0.5 * e - b.x, STEP * e);
                self.hits.push(Hit { a: hit, id });
            }
        }
        p.alpha = 1.0;
    }

    // ---------- папка с программами ----------

    fn cells(&self) -> (usize, usize) {
        let n = self.groups.get(&self.group).map_or(0, |l| l.len());
        (n, if n > 4 && n < 7 { 3 } else { n.clamp(1, 4) })
    }

    pub(super) fn group_size(&self) -> (f32, f32) {
        let (n, cols) = self.cells();
        let e = self.em(1.0);
        let few = n < 2;
        (((cols as f32 * CELL.0 + 1.4) * e).max(if few { 19.0 * e } else { 0.0 }), (n.div_ceil(cols).max(1) as f32 * CELL.1 + 1.4 + if few { 1.6 } else { 0.0 }) * e)
    }

    pub(super) fn group_card(&mut self, p: &mut Paint, a: R, on: bool) {
        let e = self.em(1.0);
        let (n, cols) = self.cells();
        let left = a.x + (a.w - cols as f32 * CELL.0 * e) / 2.0;
        let list = self.groups.get(&self.group).cloned().unwrap_or_default();
        for (i, key) in list.iter().enumerate() {
            let b = r(left + (i % cols) as f32 * CELL.0 * e, a.y + (0.7 + (i / cols) as f32 * CELL.1) * e, CELL.0 * e, CELL.1 * e);
            let id = Id::App(i);
            let z = 1.0 - 0.07 * self.push(id);
            p.push(b.mid(), (z, z), (0.0, 0.0));
            p.fill(b.grow(-0.15 * e), 1.0 * e, mix(0xffffff00, 0xffffff1c, self.glow(id)));
            let side = 44.0 * self.z / 13.0 * e;
            let c = r(b.mid().0 - side / 2.0, b.y + 0.65 * e, side, side);
            let name = self.names.get(key).cloned().unwrap_or_default();
            match self.icons.get_mut(key).and_then(|i| i.bitmap(p, false)) {
                Some(m) => p.crisp(&m, c),
                None => p.fill(c, 0.8 * e, 0xffffff1c),
            }
            // те же отметки, что под значками самой панели
            let k = self.more();
            let (x, y) = (b.mid().0, c.bottom() + 0.33 * e);
            if self.wins(key).next().is_some() {
                let (w, h) = (if self.wins(key).all(|w| w.small) { SMALL } else { OPEN } * k, SMALL * k);
                p.fill(r(x - w / 2.0, y - h / 2.0, w, h), h / 2.0, 0xffffffc0);
            } else if self.alive.contains(key) {
                let d = RING * k;
                p.border(r(x - d / 2.0, y - d / 2.0, d, d), d / 2.0, 1.6 * k, 0xffffffd0);
            }
            p.text(&name, TEXT.size((e * 8.5).round() as u16).mid(), r(b.x + 0.35 * e, b.bottom() - 1.75 * e, b.w - 0.7 * e, 1.3 * e), INK);
            p.pop();
            if on {
                self.hits.push(Hit { a: b, id });
            }
        }
        if n < 2 {
            p.text(t!("Перетащите сюда другие значки", "Drag other icons here"), TEXT.size((e * 9.2).round() as u16).mid(), r(a.x, a.bottom() - 2.0 * e, a.w, 1.3 * e), 0x98989fff);
        }
    }

    /// Нажали на программу в папке.
    pub(super) fn inner(&mut self, n: usize, button: u8) {
        let Some(key) = self.groups.get(&self.group).and_then(|l| l.get(n)).cloned() else { return };
        match button {
            2 => {
                self.near = self.hits.iter().find(|h| h.id == Id::App(n)).map(|h| h.a.mid().0);
                self.pop(Pop::Menu, Some(&key));
            }
            1 => {
                self.act(json!({"t": "dock", "do": "launch", "id": key}));
                self.shut();
            }
            _ => {
                self.shut();
                if self.wins(&key).next().is_none() {
                    self.jump(&self.group.clone(), Instant::now());
                }
                self.pressed(&key);
            }
        }
    }

    /// Значок папки: подложка и до четырёх программ внутри. `x`, `base`: середина и низ, внутри сдвига и увеличения значка.
    pub(super) fn tile(&mut self, p: &mut Paint, key: &str, x: f32, base: f32, warm: f32, take: f32) {
        let a = r(x - 21.0, base - 43.0, 42.0, 42.0);
        // непрозрачная: увеличенная папка заходит на гирлянду
        p.rise(a, 12.0, mix(mix(0x3a3b43ff, 0x4a4b55ff, warm), 0x4c8dffff, take), mix(mix(0x2a2b31ff, 0x383941ff, warm), 0x2f6fe0ff, take));
        p.border(a, 12.0, 1.0, 0xffffff24);
        let list = self.groups.get(key).cloned().unwrap_or_default();
        let (one, low) = (list.len() == 1, if list.len() < 3 { 8.5 } else { 0.0 });
        for (i, k) in list.iter().take(4).enumerate() {
            let c = if one { r(a.x + 10.0, a.y + 10.0, 22.0, 22.0) } else { r(a.x + 5.0 + (i % 2) as f32 * 17.0, a.y + 5.0 + low + (i / 2) as f32 * 17.0, 15.0, 15.0) };
            match self.icons.get_mut(k).and_then(|i| i.bitmap(p, false)) {
                Some(b) => p.image(&b, c, 0.0, 1.0),
                None => p.fill(c, 4.0, 0xffffff30),
            }
        }
    }
}

/// Шаг веера и клетка с программой, в `em`.
const STEP: f32 = 3.75;
const CELL: (f32, f32) = (6.0, 5.6);
