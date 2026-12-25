//! Как диспетчер выглядит. Каждый кадр рисуется целиком, но только пока что-то движется; графики лежат готовыми картинками.
use super::*;
use crate::tint;
use crate::paint::{ease, mix, r, Align, S, TEXT};

const INK: C = 0xf5f5f7ff;
const FILL: C = 0xffffff14;
const FAINT: C = 0xffffff0a;
const NONE: C = 0xffffff00;
const WARN: C = 0xff5d55ff;
const GREEN: C = 0x34c759ff;

const DOWN: &str = "M6 9.5l6 6 6-6";
const SMALL: S = TEXT.size(120);
const TINY: S = TEXT.size(115);

/// Поля слева и справа, верх карточек, их высота и высота большого графика.
const PAD: f32 = 16.0;
const CARDS: f32 = 10.0;
const CARD: f32 = 84.0;
const BIG: f32 = 190.0;
const FOOT: f32 = 37.0;
/// Ширина столбцов справа налево: кнопка, обмен, память, процессор.
const COLS: [f32; 4] = [104.0, 112.0, 104.0, 92.0];

/// Цвет, прозрачный на `k`.
fn fade(c: C, k: f32) -> C {
    c & !255 | ((c & 255) as f32 * k.clamp(0.0, 1.0)).round() as u32
}

impl View {
    fn dim(&self) -> C {
        if self.glass { 0xaeaeb7ff } else { 0x98989fff }
    }

    fn step(&mut self, g: &mut Glide, to: f32, dt: f32, rate: f32) -> f32 {
        if self.calm {
            *g = Glide::at(to);
        } else {
            self.live |= g.go(to, dt, rate);
        }
        g.x
    }

    fn put(&mut self, a: R, id: Id, tip: &str) {
        self.hits.push(Hit { a, id, tip: tip.into() });
    }

    /// То же внутри списка: нажать можно только то, что видно.
    fn lay(&mut self, a: R, id: Id, tip: &str) {
        let list = self.list_area();
        let y = a.y.max(list.y);
        self.put(r(a.x, y, a.w, (a.bottom().min(list.bottom()) - y).max(0.0)), id, tip);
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

    /// Где кончаются карточки и открытый под ними график.
    fn tools_y(&self) -> f32 {
        CARDS + CARD + 12.0 + (BIG + 12.0) * self.big_k.x
    }

    /// Место списка: ниже заголовков столбцов, выше подвала.
    pub fn list_area(&self) -> R {
        let y = (self.tools_y() + 66.0).round();
        r(0.0, y, self.w, (self.tall - FOOT - y).max(0.0))
    }

    /// Один кадр. `None`: рисовать нечем, видеокарта пропала.
    pub fn draw(&mut self) -> Option<()> {
        let mut p = self.p.take()?;
        let now = Instant::now();
        #[cfg(debug_assertions)]
        self.paces.push((now - self.last).as_secs_f32() * 1000.0);
        let dt = (now - self.last).as_secs_f32().min(1.0 / 25.0);
        self.last = now;
        (self.live, self.wake) = (false, None);
        if let Some(s) = &self.sure {
            let until = s.until;
            if now >= until { self.sure = None } else { self.soon(until) }
        }
        self.warm_up(dt);
        self.hits.clear();
        self.plots(&mut p);
        p.pace = if now - self.acted < Duration::from_secs(1) { 1 } else { self.easy };
        p.begin();
        if self.glass {
            let _ = p.fade(r(0.0, 0.0, self.w, self.tall), 0x0f0f141f, 0x0f0f14a6, 92.0);
        } else {
            p.fill(r(0.0, 0.0, self.w, self.tall), 0.0, 0x0f0f12ff);
        }
        self.tops(&mut p, now);
        self.large(&mut p, dt, now);
        self.tools(&mut p, dt, now);
        let mut page = self.page;
        let to = self.boots() as u8 as f32;
        let k = self.step(&mut page, to, dt, 16.0);
        self.page = page;
        // прокрутка обеих страниц: место списка могло измениться вместе с графиком
        self.clamp();
        for n in 0..2 {
            let (mut x, to) = (self.scroll[n].x, self.scroll[n].to);
            self.step(&mut x, to, dt, 30.0);
            self.scroll[n].x = x;
        }
        let was = p.alpha;
        if k < 0.99 {
            p.alpha = was * (1.0 - k * 1.6).max(0.0);
            p.push((0.0, 0.0), (1.0, 1.0), (-28.0 * k, 0.0));
            self.procs(&mut p, dt, now, to == 0.0);
            p.pop();
        }
        if k > 0.01 {
            p.alpha = was * (1.0 - (1.0 - k) * 1.6).max(0.0);
            p.push((0.0, 0.0), (1.0, 1.0), (28.0 * (1.0 - k), 0.0));
            self.startup(&mut p, dt, now, to == 1.0);
            p.pop();
        }
        p.alpha = was;
        self.bar(&mut p, dt, now);
        self.foot(&mut p, dt);
        self.message(&mut p, now);
        self.tip(&mut p, now);
        let ok = p.end();
        self.p = Some(p);
        self.whole |= !self.groups.is_empty();
        ok.ok()
    }

    fn warm_up(&mut self, dt: f32) {
        let held = self.press.as_ref().and_then(|g| g.id).filter(|i| self.hot == Some(*i));
        // строка светится, и когда курсор на её кнопке
        let row = match self.hot {
            Some(Id::Many(n) | Id::End(n)) => Some(Id::Row(n)),
            Some(Id::Switch(n)) => Some(Id::Auto(n)),
            _ => None,
        };
        for (map, on, up, down) in [(&mut self.warm, [self.hot, row], 42.0, 22.0), (&mut self.firm, [held, None], 40.0, 16.0)] {
            for id in on.into_iter().flatten() {
                map.entry(id).or_default();
            }
            map.retain(|id, g| {
                let me = on.contains(&Some(*id));
                self.live |= g.go(me as u8 as f32, dt, if me { up } else { down });
                me || g.x > 0.001
            });
        }
    }

    // ---------- графики ----------

    fn width(&self) -> f32 {
        let n = self.cards.iter().filter(|c| c.on).count().max(1) as f32;
        (self.w - PAD * 2.0 - 10.0 * (n - 1.0)) / n
    }

    /// Рисует те графики, у которых появилась новая точка или другая ширина.
    fn plots(&mut self, p: &mut Paint) {
        let wide = self.width();
        for i in 0..self.cards.len() {
            let net = i == 4;
            let mut one = |c: &mut Load, was, w: f32, h: f32, low: f32, big: bool| {
                let step = w / (POINTS - 2) as f32;
                let top = if net { c.data.iter().fold(131_072.0f32, |a, b| a.max(*b)) * 1.15 } else { 100.0 };
                let n = c.data.len();
                // новая точка стоит за правым краем, картинка потом съезжает на шаг
                let dots: Vec<(f32, f32)> = c.data.iter().enumerate().map(|(i, v)| (w + step - (n - 1 - i) as f32 * step, h - 2.0 - (v / top).min(1.0) * low)).collect();
                p.curve(was, (w + step, h), &dots, c.color, if big { 2.0 } else { 1.6 }, if big { &[BIG * 0.25, BIG * 0.5, BIG * 0.75] } else { &[] }).ok()
            };
            let c = &mut self.cards[i];
            if c.on && c.drawn != wide {
                let was = c.small.take();
                c.small = one(c, was, wide, CARD, 40.0, false);
                c.drawn = wide;
            }
            if self.big_was as usize == i && (self.big.is_some() || self.big_k.x > 0.0) && self.big_drawn != self.w {
                let was = self.big_bmp.take();
                self.big_bmp = one(c, was, self.w - PAD * 2.0, BIG, BIG - 62.0, true);
                self.big_drawn = self.w;
            }
        }
    }

    /// Насколько графики съехали на новую точку: 0…1.
    fn slide(&mut self, now: Instant) -> f32 {
        let k = self.slid.filter(|_| !self.calm).map_or(1.0, |t| ease((now - t).as_secs_f32() / 0.42));
        if k < 1.0 {
            // маленькие графики сдвигаются за секунду на три точки: на это хватает дюжины кадров
            if self.big_k.x > 0.0 { self.live = true } else { self.soon(now + Duration::from_millis(33)) }
        }
        k
    }

    fn tops(&mut self, p: &mut Paint, now: Instant) {
        let (wide, slide) = (self.width(), self.slide(now));
        let mut x = PAD;
        for i in 0..self.cards.len() {
            if !self.cards[i].on {
                continue;
            }
            let (a, id) = (r(x, CARDS, wide, CARD), Id::Card(i as u8));
            x += wide + 10.0;
            let (warm, press, open) = (self.warmth(id), self.pressed(id, 0.97), self.big == Some(i as u8));
            let c = &self.cards[i];
            p.push(a.mid(), (press, press), (0.0, 0.0));
            p.fill(a, 18.0, mix(FAINT, FILL, if open { 1.0 } else { warm }));
            if let Some(b) = &c.small {
                p.peep(b, a, 18.0, slide * wide / (POINTS - 2) as f32, 0.75);
            }
            if open {
                p.border(a, 18.0, 1.5, fade(c.color, 0.6));
            }
            let dim = self.dim();
            p.text(c.name, SMALL, r(a.x + 13.0, a.y + 9.0, a.w - 26.0, 18.0), dim);
            p.text(&c.text, TEXT.size(200).bold().num(), r(a.x + 13.0, a.y + 26.0, a.w - 20.0, 26.0), INK);
            p.pop();
            self.put(a, id, "");
        }
    }

    fn large(&mut self, p: &mut Paint, dt: f32, now: Instant) {
        let mut g = self.big_k;
        let to = self.big.is_some() as u8 as f32;
        let k = self.step(&mut g, to, dt, 15.0);
        self.big_k = g;
        if k <= 0.002 {
            return;
        }
        let a = r(PAD, CARDS + CARD + 12.0, self.w - PAD * 2.0, BIG * k);
        let slide = self.slide(now);
        p.alpha = (k * 1.4).min(1.0);
        p.fill(a, 18.0, FAINT);
        if let Some(b) = &self.big_bmp {
            p.peep(b, a, 18.0, slide * a.w / (POINTS - 2) as f32, 1.0);
        }
        let (mut x, mut y, dim) = (a.x + 16.0, a.y + 11.0, self.dim());
        p.clip(a);
        for (name, v) in self.facts() {
            let w = p.wide(name, TINY).max(p.wide(&v, TEXT.size(150).bold().num()));
            if x + w > a.right() - 16.0 && x > a.x + 16.0 {
                (x, y) = (a.x + 16.0, y + 42.0);
            }
            p.text(name, TINY, r(x, y, w + 1.0, 16.0), dim);
            p.text(&v, TEXT.size(150).bold().num(), r(x, y + 15.0, w + 1.0, 21.0), INK);
            x += w + 26.0;
        }
        p.unclip();
        p.alpha = 1.0;
    }

    // ---------- отбор и поиск ----------

    fn tools(&mut self, p: &mut Paint, dt: f32, now: Instant) {
        let y = self.tools_y();
        let mut x = PAD;
        let mut spots = [r(0.0, 0.0, 0.0, 0.0); 5];
        for (i, name) in [t!("Все", "All"), t!("Приложения", "Apps"), t!("Фоновые", "Background"), "Windows", t!("Автозагрузка", "Startup")].iter().enumerate() {
            if i == 4 {
                p.fill(r(x + 6.0, y + 7.0, 1.0, 16.0), 0.0, 0xffffff1c);
                x += 19.0;
            }
            spots[i] = r(x, y + 1.0, p.wide(name, TEXT) + 26.0, 28.0);
            x += spots[i].w + 6.0;
        }
        // подсветка выбранного переезжает к новому месту
        let on = spots[self.kind as usize];
        let (mut l, mut w, set) = self.pill;
        if !set {
            (l, w) = (Glide::at(on.x), Glide::at(on.w));
        }
        self.step(&mut l, on.x, dt, 20.0);
        self.step(&mut w, on.w, dt, 20.0);
        self.pill = (l, w, true);
        p.fill(r(l.x, on.y, w.x, on.h), 14.0, FILL);
        for (i, name) in [t!("Все", "All"), t!("Приложения", "Apps"), t!("Фоновые", "Background"), "Windows", t!("Автозагрузка", "Startup")].iter().enumerate() {
            let id = Id::Kind(i as u8);
            let k = self.pressed(id, 0.95);
            let c = if self.kind == i as u8 { INK } else { mix(self.dim(), INK, self.warmth(id)) };
            p.push(spots[i].mid(), (k, k), (0.0, 0.0));
            p.text(name, TEXT.mid(), spots[i], c);
            p.pop();
            self.put(spots[i], id, "");
        }
        let wide = (self.w - PAD - x - 6.0).clamp(90.0, 220.0);
        let f = r(self.w - PAD - wide, y, wide, 30.0);
        let typing = self.focus == Focus::Find;
        p.fill(f, 15.0, if typing { FILL } else { mix(FAINT, 0xffffff12, self.warmth(Id::Find)) });
        let inner = r(f.x + 14.0, f.y, f.w - 28.0, f.h);
        if self.find.text.is_empty() {
            p.text(t!("Найти", "Search"), TEXT, inner, self.dim());
        }
        let wait = self.find.draw(p, inner, TEXT, typing, INK);
        if typing {
            self.soon(now + Duration::from_secs_f32(wait));
        }
        self.put(f, Id::Find, "");
    }

    // ---------- список ----------

    /// Правые края столбцов: ЦП, память, обмен.
    fn cols(&self) -> [f32; 3] {
        let end = self.w - PAD - 10.0 - COLS[0];
        [end - COLS[1] - COLS[2], end - COLS[1], end]
    }

    fn procs(&mut self, p: &mut Paint, dt: f32, now: Instant, live: bool) {
        let a = self.list_area();
        let cols = self.cols();
        let y = a.y - 28.0;
        let left = PAD + 10.0;
        // заголовки столбцов: нажатие меняет порядок
        for (i, name) in [t!("Название", "Name"), t!("ЦП", "CPU"), t!("Память", "Memory"), t!("Обмен", "I/O")].iter().enumerate() {
            let id = Id::Head(i as u8);
            let on = self.by == i as u8;
            let c = if on { INK } else { mix(self.dim(), INK, self.warmth(id)) };
            let name = if !on { name.to_string() } else { format!("{name} {}", if i == 0 { "↑" } else { "↓" }) };
            let b = if i == 0 { r(left, y, cols[0] - COLS[3] - left, 24.0) } else { r(cols[i - 1] - [COLS[3], COLS[2], COLS[1]][i - 1], y, [COLS[3], COLS[2], COLS[1]][i - 1], 24.0) };
            p.text(&name, if i == 0 { SMALL } else { SMALL.right() }, r(b.x, b.y, b.w - if i == 0 { 0.0 } else { 10.0 }, b.h), c);
            if live {
                self.put(b, id, if i == 3 { t!("Чтение и запись: диск и всё остальное", "Reads and writes: disk and everything else") } else { t!("Порядок строк замирает, пока курсор на списке", "The order freezes while the cursor is on the list") });
            }
        }
        p.clip(a);
        let top = a.y - self.scroll[0].x.x;
        let mut lines = std::mem::take(&mut self.lines);
        lines.retain_mut(|l| {
            let to = l.to;
            if top + l.y.x.max(to) + ROW < a.y || top + l.y.x.min(to) > a.bottom() {
                // весь путь за краем списка: двигаться не для кого
                (l.y, l.k, l.turn) = (Glide::at(to), Glide::at(!l.gone as u8 as f32), Glide::at(l.open as u8 as f32));
            } else if (l.y.x - to).abs() < 0.2 && l.y.v.abs() < 3.0 {
                // последние доли точки глазу не видны, а кадров стоят столько же
                l.y = Glide::at(to);
            }
            let y = if l.gone { l.y.x } else { self.step(&mut l.y, to, dt, 13.0) };
            let k = self.step(&mut l.k, !l.gone as u8 as f32, dt, if l.gone { 26.0 } else { 16.0 });
            let turn = l.open as u8 as f32;
            self.step(&mut l.turn, turn, dt, 18.0);
            if l.gone && k < 0.01 {
                return false;
            }
            let b = r(PAD, top + y, self.w - PAD * 2.0, if l.what == What::Title { TITLE } else { ROW });
            if b.bottom() > a.y && b.y < a.bottom() {
                let was = p.alpha;
                p.alpha = was * k;
                if l.what == What::Title {
                    p.text(&l.name, SMALL, r(b.x + 10.0, b.y + 9.0, b.w - 20.0, 18.0), self.dim());
                } else {
                    self.line(p, l, b, cols, dt, now, live && !l.gone);
                }
                p.alpha = was;
            }
            true
        });
        self.lines = lines;
        if self.empty {
            p.text(t!("Ничего не нашлось", "Nothing found"), TEXT.mid(), r(a.x, a.y + 38.0, a.w, 20.0), self.dim());
        }
        p.unclip();
    }

    fn line(&mut self, p: &mut Paint, l: &Line, b: R, cols: [f32; 3], dt: f32, now: Instant, live: bool) {
        let (row, dim) = (Id::Row(l.n), self.dim());
        let warm = self.warmth(row);
        let picked = self.sel[0].as_deref() == Some(&l.id);
        p.fill(b, 12.0, if picked { mix(tint::acc() & !255 | 0x24, tint::acc() & !255 | 0x33, warm) } else { mix(NONE, FILL, warm) });
        let sub = l.what == What::Sub;
        let mid = b.y + b.h / 2.0;
        let ink = if sub { dim } else { INK };
        let mut x = b.x + 10.0 + if sub { 34.0 } else { 0.0 };
        let end = cols[0] - COLS[3];
        if live {
            self.lay(b, row, "");
        }
        if !sub {
            self.badge(p, &l.key, &l.name, r(x, mid - 12.0, 24.0, 24.0), now);
            x += 34.0;
        }
        // кнопка со счётом: сколько процессов внутри
        let many = l.count.to_string();
        let pill = if l.count > 1 { p.wide(&many, TINY.num()) + 28.0 } else { 0.0 };
        let room = end - x - if pill > 0.0 { pill + 10.0 } else { 0.0 };
        let w = p.wide(&l.name, TEXT);
        p.text(&l.name, TEXT, r(x, b.y, room.min(w + 1.0), b.h), ink);
        if live && w > room {
            let tip = l.name.clone();
            self.lay(r(x, b.y, room, b.h), row, &tip);
        }
        if pill > 0.0 {
            let id = Id::Many(l.n);
            let c = r(x + w.min(room) + 10.0, mid - 10.0, pill, 20.0);
            let (warm, k) = (self.warmth(id), self.pressed(id, 0.92));
            p.push(c.mid(), (k, k), (0.0, 0.0));
            p.fill(c, 10.0, mix(FAINT, 0xffffff1c, warm));
            let ink = mix(dim, INK, warm);
            p.text(&many, TINY.num(), r(c.x + 8.0, c.y, pill, c.h), ink);
            let t = r(c.right() - 17.0, c.y + 4.0, 12.0, 12.0);
            // стрелка переворачивается вместе со строкой
            p.push(t.mid(), (1.0, 1.0 - 2.0 * l.turn.x), (0.0, 0.0));
            p.icon(DOWN, t, ink, 3.2);
            p.pop();
            p.pop();
            if live {
                self.lay(c, id, "");
            }
        }
        let cells = [
            (if l.cpu < 0.05 { "0".to_string() } else { percent(l.cpu) }, if l.cpu < 0.05 { 0.0 } else { (l.cpu / 60.0).sqrt() }, 0x5ac8faff),
            (size(l.mem), (l.mem / 4e9) as f32 + 0.001, 0xb79cffff),
            (pace(l.io), if l.io < 1024.0 { 0.0 } else { (l.io / 1e8).sqrt() as f32 }, 0xffa630ff),
        ];
        for (i, (text, share, c)) in cells.into_iter().enumerate() {
            let w = p.wide(&text, TEXT.num());
            let right = cols[i];
            p.fill(r(right - w - 20.0, mid - 11.5, w + 20.0, 23.0), 8.0, fade(c, (share.min(1.0) * 0.55).min(0.55)));
            p.text(&text, S { align: Align::Right, ..TEXT.num() }, r(right - 10.0 - w - 2.0, b.y, w + 2.0, b.h), if share > 0.0 { ink } else { 0xffffff50 });
        }
        if l.vital {
            return;
        }
        let id = Id::End(l.n);
        let asked = self.sure.as_ref().is_some_and(|s| s.n == l.n);
        let k = if asked {
            let mut g = self.sure_k;
            let k = self.step(&mut g, 1.0, dt, 22.0);
            self.sure_k = g;
            k
        } else {
            0.0
        };
        let seen = if asked || picked { 1.0 } else { warm };
        if seen <= 0.0 && !live {
            return;
        }
        let name = if asked { t!("Точно?", "Sure?") } else { t!("Завершить", "End") };
        let w = p.wide(name, SMALL) + 22.0;
        let e = r(b.right() - 10.0 - w, mid - 13.0, w, 26.0);
        let press = self.pressed(id, 0.94);
        let was = p.alpha;
        p.alpha = was * seen;
        p.push(e.mid(), (press, press), (0.0, 0.0));
        p.fill(e, 13.0, mix(mix(0xffffff1c, 0xffffff30, self.warmth(id)), WARN, k));
        p.text(name, SMALL.mid(), e, INK);
        p.pop();
        p.alpha = was;
        if live {
            self.lay(e, id, match (asked, l.own) {
                (true, true) => t!("Закроется островок, диспетчер останется", "Ostrovok will close, the task manager will stay"),
                (true, false) => t!("Несохранённое в программе пропадёт", "Unsaved work in the app will be lost"),
                _ => "",
            });
        }
    }

    /// Значок программы, а пока его нет, первая буква названия.
    fn badge(&mut self, p: &mut Paint, key: &str, name: &str, a: R, now: Instant) {
        let px = (a.w * self.scale).round() as u32;
        let id = (key.to_string(), px);
        let mut k = 0.0;
        match self.pics.get(&id) {
            Some(Pic { bmp: Some(b), born }) => {
                k = if self.calm { 1.0 } else { ((now - *born).as_secs_f32() / 0.18).min(1.0) };
                p.image(b, a, 0.0, k);
            }
            Some(_) => {}
            None => {
                if key.contains('\\') && !self.fed && self.icons.send((key.into(), px)).is_ok() {
                    self.pics.insert(id, Pic { bmp: None, born: now });
                }
            }
        }
        if k < 1.0 {
            self.live |= k > 0.0;
            p.fill(a, 6.0, fade(FAINT, 1.0 - k));
            p.text(&first(name), SMALL.mid(), a, fade(self.dim(), 1.0 - k));
        }
    }

    /// Полоска прокрутки: заметнее, пока листают.
    fn bar(&mut self, p: &mut Paint, dt: f32, now: Instant) {
        let (a, s) = (self.list_area(), &self.scroll[self.page_now()]);
        if s.tall <= a.h || a.h < 40.0 {
            return;
        }
        let near = self.hot == Some(Id::Bar) || self.press.as_ref().is_some_and(|g| g.id == Some(Id::Bar));
        let mut g = self.bar_k;
        let wide = self.step(&mut g, near as u8 as f32, dt, 24.0);
        self.bar_k = g;
        let (y, len) = self.thumb();
        let fresh = 1.0 - ((now - self.bar_at).as_secs_f32() - 0.6).clamp(0.0, 0.4) / 0.4;
        if fresh > 0.0 {
            if fresh < 1.0 { self.live = true } else { self.soon(self.bar_at + Duration::from_millis(610)) }
        }
        let w = 4.0 + 3.0 * wide;
        p.fill(r(self.w - 4.0 - w, y, w, len), w / 2.0, mix(0xffffff22, 0xffffff60, wide.max(fresh * 0.5)));
        self.put(r(self.w - 13.0, a.y, 13.0, a.h), Id::Bar, "");
    }

    // ---------- автозагрузка ----------

    /// Переключатель: ручка едет, а пока ждём Windows, он бледнее.
    fn switch(&mut self, p: &mut Paint, a: R, id: Id, k: f32, wait: bool, on: C) {
        let was = p.alpha;
        p.alpha = was * if wait { 0.55 } else { 1.0 };
        p.fill(a, 10.0, mix(0xffffff24, on, k));
        // нажатая ручка чуть шире
        let more = 3.0 * self.firm.get(&id).map_or(0.0, |g| g.x);
        let c = r(a.x + 2.0 + (14.0 - more) * k, a.y + 2.0, 16.0 + more, 16.0);
        p.fill(r(c.x, c.y + 1.0, c.w, c.h), 8.0, 0x00000040);
        p.fill(c, 8.0, 0xffffffff);
        p.alpha = was;
    }

    fn startup(&mut self, p: &mut Paint, dt: f32, now: Instant, live: bool) {
        let a = self.list_area();
        let dim = self.dim();
        p.text(&self.counted(), SMALL, r(PAD + 10.0, a.y - 27.0, self.w - PAD * 2.0 - 20.0, 18.0), dim);
        p.clip(a);
        let mem: HashMap<String, f64> = self.groups.iter().map(|g| (g.key.to_lowercase(), g.mem)).collect();
        let mut all = std::mem::take(&mut self.autos);
        let mut y = a.y - self.scroll[1].x.x;
        for i in &mut all {
            if !self.shows(i) {
                continue;
            }
            let b = r(PAD, y, self.w - PAD * 2.0, AUTO);
            y += AUTO;
            let k = self.step(&mut i.k, i.on as u8 as f32, dt, 18.0);
            if b.bottom() < a.y || b.y > a.bottom() {
                continue;
            }
            let (row, id) = (Id::Auto(i.n), Id::Switch(i.n));
            let warm = self.warmth(row);
            p.fill(b, 14.0, if self.sel[1].as_ref() == Some(&i.id) { mix(tint::acc() & !255 | 0x24, tint::acc() & !255 | 0x33, warm) } else { mix(NONE, FILL, warm) });
            let s = r(b.right() - 44.0, b.y + 16.0, 34.0, 20.0);
            let was = p.alpha;
            p.alpha = was * (0.5 + 0.5 * k);
            self.badge(p, &i.key, &i.name, r(b.x + 10.0, b.y + 12.0, 28.0, 28.0), now);
            let left = b.x + 50.0;
            let using = mem.get(&i.key.to_lowercase()).map(|m| f!("сейчас {}", "now {}", size(*m))).unwrap_or_default();
            let room = s.x - 18.0 - left - 132.0;
            p.text(&i.name, TEXT, r(left, b.y + 7.0, room, 20.0), INK);
            p.text(&i.note, TINY, r(left, b.y + 26.0, room, 17.0), if i.gone { 0xffb35cff } else { dim });
            p.alpha = was;
            p.text(&using, S { align: Align::Right, ..TEXT.num() }, r(s.x - 150.0, b.y, 132.0, b.h), dim);
            self.switch(p, s, id, k, i.wait && i.admin, GREEN);
            if live {
                self.lay(b, row, &i.key);
                self.lay(r(s.x - 6.0, b.y + 8.0, 50.0, 36.0), id, "");
            }
        }
        self.autos = all;
        if self.booted && !self.autos.is_empty() && !self.autos.iter().any(|i| self.shows(i)) {
            p.text(t!("Ничего не нашлось", "Nothing found"), TEXT.mid(), r(a.x, a.y + 38.0, a.w, 20.0), dim);
        }
        p.unclip();
    }

    // ---------- низ ----------

    fn foot(&mut self, p: &mut Paint, dt: f32) {
        let y = self.tall - FOOT + 5.0;
        let (dim, h) = (self.dim(), 22.0);
        let edge = self.w - PAD - 10.0;
        // справа налево: переключатель, его название, настоящий диспетчер
        let mut left = edge;
        if let Some(on) = self.ours {
            let mut g = self.ours_k;
            let k = self.step(&mut g, on as u8 as f32, dt, 18.0);
            self.ours_k = g;
            let s = r(edge - 34.0, y + 1.0, 34.0, 20.0);
            self.switch(p, s, Id::Ours, k, self.asking, GREEN);
            let name = t!("Открывать вместо него этот", "Open this one instead");
            let w = p.wide(name, SMALL);
            left = s.x - 9.0 - w;
            p.text(name, SMALL, r(left, y, w + 1.0, h), mix(dim, INK, self.warmth(Id::Ours)));
            self.put(r(left - 6.0, y, edge - left + 6.0, h), Id::Ours, t!("Ctrl + Shift + Esc, Ctrl + Alt + Del и меню Windows будут открывать этот диспетчер", "Ctrl + Shift + Esc, Ctrl + Alt + Del and the Windows menu will open this task manager"));
            left -= 18.0;
        }
        let name = t!("Диспетчер Windows", "Windows Task Manager");
        let w = p.wide(name, SMALL);
        left -= w;
        p.text(name, SMALL, r(left, y, w + 1.0, h), mix(dim, INK, self.warmth(Id::Real)));
        self.put(r(left - 6.0, y, w + 12.0, h), Id::Real, "");
        if self.last_say.is_null() {
            return;
        }
        let mut x = PAD + 10.0;
        for t in [f!("Процессов: {}", "Processes: {}", self.last_say["count"]), self.uptime()] {
            let w = p.wide(&t, SMALL.num());
            // узкое окно: что не помещается, не показываем
            if x + w > left - 18.0 {
                break;
            }
            p.text(&t, SMALL.num(), r(x, y, w + 1.0, h), dim);
            x += w + 18.0;
        }
    }

    // ---------- поверх всего ----------

    fn message(&mut self, p: &mut Paint, now: Instant) {
        let Some(t) = &self.toast else { return };
        let (text, act, until) = (t.text.clone(), t.act, t.until);
        let k = if now < until { ease((now - t.born).as_secs_f32() / 0.42) } else { 1.0 - (now - until).as_secs_f32() / 0.2 };
        if k <= 0.0 && now >= until {
            self.toast = None;
            return;
        }
        if k < 1.0 { self.live = true } else { self.soon(until) }
        let more = act.map_or(0.0, |n| p.wide(n, TEXT) + 25.0);
        let tw = p.wide(&text, TEXT).min(self.w - 60.0 - more);
        let w = tw + 33.0 + if more > 0.0 { more + 4.0 } else { 0.0 };
        let b = r((self.w - w) / 2.0, self.tall - 80.0 + 20.0 * (1.0 - k), w, 36.0);
        p.alpha = k.max(0.0);
        p.shadow(b, 18.0, 18.0, 6.0, 0x00000070);
        p.fill(b, 18.0, 0x2b2b31f7);
        p.border(b, 18.0, 1.0, 0xffffff1c);
        p.text(&text, TEXT, r(b.x + 16.0, b.y, tw + 1.0, b.h), INK);
        if let Some(n) = act {
            let c = r(b.right() - more - 5.0, b.y + 5.0, more, 26.0);
            p.fill(c, 13.0, mix(0xffffff24, 0xffffff3a, self.warmth(Id::Act)));
            p.text(n, TEXT.mid(), c, INK);
            if now < until {
                self.put(c, Id::Act, "");
            }
        }
        p.alpha = 1.0;
    }

    fn tip(&mut self, p: &mut Paint, now: Instant) {
        if self.press.is_some() {
            return;
        }
        let Some(h) = self.hit(self.mouse.0, self.mouse.1).filter(|h| !h.tip.is_empty()) else { return };
        let (text, a) = (h.tip.clone(), h.a);
        let due = self.hot_at + Duration::from_millis(650);
        if now < due {
            return self.soon(due);
        }
        let k = ((now - due).as_secs_f32() / 0.14).min(1.0);
        self.live |= k < 1.0;
        let w = p.wide(&text, SMALL).min(self.w - 40.0);
        let wide = w + 21.0;
        let y = if a.bottom() + 34.0 > self.tall { a.y - 32.0 } else { a.bottom() + 6.0 };
        let b = r((self.mouse.0 - 12.0).clamp(8.0, (self.w - wide - 8.0).max(8.0)), y, wide, 26.0);
        p.alpha = k;
        p.shadow(b, 10.0, 10.0, 4.0, 0x00000070);
        p.fill(b, 10.0, 0x34343bfa);
        p.border(b, 10.0, 1.0, 0xffffff18);
        p.text(&text, SMALL, r(b.x + 10.0, b.y, w + 1.0, b.h), INK);
        p.alpha = 1.0;
    }
}
