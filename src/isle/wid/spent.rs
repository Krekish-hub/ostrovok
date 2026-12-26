//! «Игры» и «За экраном»: сколько времени ушло, по дням и на что. Записывают это `src/played.rs` и `src/hours.rs`,
//! здесь прочитанное только показывают. Столбик и строку можно нажать: карточка покажет один день или одну программу.
use super::super::after::long;
use super::super::chart::even;
use super::super::ui::{fade, Kind as Hit};
use super::super::*;
use super::cards::{key, Face, Pen, PAD, SMALL};
use super::feed::Feed;
use super::grid::Size;
use super::Kind;
use crate::lang::L;
use crate::paint::{mix, r, R, S, TEXT};
use crate::{hours, played};

/// Сколько последних дней помним: дальше карточка не показывает.
pub const KEEP: i32 = 30;
/// Скольким программам достаём значки.
const ICONS: usize = 24;
/// Меньше этого в список не попадает.
const FLASH: f64 = 60.0;
const BIG: S = TEXT.bold().num().show();

/// Программа или игра и сколько секунд ей досталось в какой день.
#[derive(Clone, PartialEq, Debug)]
pub struct Spent {
    pub path: String,
    pub name: String,
    pub days: Vec<(i32, f64)>,
}

impl Spent {
    /// Сколько вышло с дня `from` по день `to`.
    fn sum(&self, (from, to): (i32, i32)) -> f64 {
        self.days.iter().filter(|d| (from..=to).contains(&d.0)).map(|d| d.1).sum()
    }
}

/// Где записи этой карточки лежат в `Feed::spent`.
pub fn place(k: Kind) -> Option<usize> {
    [Kind::Games, Kind::Hours].into_iter().position(|n| n == k)
}

/// Последний месяц из файла, самое любимое первым.
pub fn read(k: Kind, today: i32) -> Vec<Spent> {
    let all: Vec<Spent> = if k == Kind::Games {
        played::read().into_iter().map(|g| Spent { path: g.path, name: g.name, days: g.days.iter().map(|d| (d.day, d.secs)).collect() }).collect()
    } else {
        hours::read().apps.into_iter().map(|a| Spent { path: a.path, name: a.name, days: a.days }).collect()
    };
    lately(all, today)
}

fn lately(mut all: Vec<Spent>, today: i32) -> Vec<Spent> {
    all.iter_mut().for_each(|s| s.days.retain(|d| d.0 > today - KEEP && d.0 <= today && d.1 > 0.0));
    all.retain(|s| !s.days.is_empty());
    let whole = |s: &Spent| s.sum((i32::MIN, i32::MAX));
    all.sort_by(|a, b| whole(b).total_cmp(&whole(a)));
    all
}

/// Свежие записи поверх прежних: у кого был номер, у того он и остаётся, иначе строки на карточке перепутались бы.
/// Второе: номера прежние.
pub fn renew(old: &[Spent], mut new: Vec<Spent>) -> (Vec<Spent>, bool) {
    let mut all = Vec::with_capacity(new.len());
    let mut same = true;
    for o in old {
        match new.iter().position(|s| s.path == o.path) {
            Some(n) => all.push(new.remove(n)),
            None => same = false,
        }
    }
    all.extend(new);
    (all, same)
}

/// Чьих значков ещё нет: у самых любимых за месяц.
pub fn bare(f: &Feed, n: usize) -> Vec<String> {
    let mut all: Vec<(&Spent, f64)> = f.spent[n].iter().map(|s| (s, s.sum((i32::MIN, i32::MAX)))).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.into_iter().take(ICONS).filter(|s| !f.icons.has(&s.0.path)).map(|s| s.0.path.clone()).collect()
}

/// Записи для маленькой карточки в настройках и для снимков.
pub fn sample(today: i32) -> [Vec<Spent>; 2] {
    let make = |names: &[(L, [u32; 7])]| {
        let all = names.iter().map(|(name, mins)| Spent { path: name.0.into(), name: name.t().into(), days: (0..KEEP).map(|n| (today - n, 60.0 * (mins[n as usize % 7] * (40 - n as u32) / 40) as f64)).collect() });
        lately(all.collect(), today)
    };
    [
        make(&[(L("Гонки", "Racing"), [95, 0, 140, 60, 0, 180, 45]), (L("Крепость", "Fortress"), [40, 75, 0, 0, 50, 90, 110]), (L("Ферма", "Farm"), [0, 30, 25, 0, 0, 65, 20]), (L("Шахматы", "Chess"), [15, 0, 12, 0, 0, 0, 25]), (L("Футбол", "Football"), [0, 0, 0, 0, 30, 0, 20])]),
        make(&[(L("Браузер", "Browser"), [125, 160, 140, 90, 175, 60, 80]), (L("Редактор", "Editor"), [80, 95, 120, 140, 60, 0, 0]), (L("Чат", "Chat"), [35, 42, 28, 50, 31, 64, 70]), (L("Почта", "Mail"), [18, 22, 25, 14, 20, 0, 4]), (L("Музыка", "Music"), [12, 9, 15, 7, 11, 20, 25])]),
    ]
}

/// Что на карточке выбрано, и что из этого следует.
struct Pick {
    /// Одна программа, номер в списке.
    app: Option<usize>,
    /// Дни на столбиках и дни, о которых говорит число.
    all: (i32, i32),
    said: (i32, i32),
}

impl Face {
    /// Нажали на столбик или на строку: тот же самый ещё раз снимает выбор.
    pub fn choose(&mut self, name: &str, n: usize, list: &[Spent]) {
        if name == "day" {
            let day = Some(n as i32);
            self.day = if self.day == day { None } else { day };
        } else if let Some(s) = list.get(n) {
            self.app = if self.app.as_ref() == Some(&s.path) { None } else { Some(s.path.clone()) };
        }
    }

    pub(super) fn spent(&mut self, c: &mut Pen, kind: Kind) {
        let Some(which) = place(kind) else { return };
        let games = kind == Kind::Games;
        let (id, icon) = if games { ("games", mods::card("games").2) } else { ("hours", mods::card("hours").2) };
        if !c.f.has(id) {
            return if games {
                self.empty(c, icon, t!("История игр убрана", "Game history is off"), t!("Во что и сколько вы играли, по дням", "What you played and how long, by day"), Some(("turn-games", t!("Включить", "Turn on"))))
            } else {
                self.empty(c, icon, t!("Время не считаем", "Screen time is off"), t!("Сколько часов уходит на каждую программу", "How many hours each app takes"), Some(("turn-hours", t!("Включить", "Turn on"))))
            };
        }
        // список на время рисунка у нас: карандаш держит всё остальное
        let list = std::mem::take(&mut c.f.spent[which]);
        if list.is_empty() {
            return if games {
                self.empty(c, icon, t!("Пока не играли", "No games yet"), t!("Считаются игры на весь экран, от пяти минут", "Full-screen games count, from five minutes"), None)
            } else {
                self.empty(c, icon, t!("Первые минуты", "The first minutes"), t!("Время уже идёт и скоро появится здесь", "Time is being counted and will show up here"), None)
            };
        }
        let today = c.f.time().number();
        let many = if c.face == 1 { KEEP } else { 7 };
        let all = (today - many + 1, today);
        let one = |d: i32| (d, d);
        // время за экраном начинается с сегодняшнего дня, а игры с целой недели: играют не каждый день
        let usual = if games { all } else { one(today) };
        let held = self.day.filter(|d| (all.0..=all.1).contains(d));
        // под курсором столбик говорит за себя ещё до щелчка
        let over = self.ui.over.filter(|k| k.1 == "day" && !self.ui.deaf).map(|k| k.2 as i32).filter(|d| (all.0..=all.1).contains(d));
        let pick = Pick { app: self.app.as_ref().and_then(|p| list.iter().position(|s| s.path == *p)), all, said: over.or(held).map_or(usual, one) };
        let rows = held.map_or(usual, one);
        let (a, t, went) = (c.a, c.t, self.went(c.now));
        let left = match c.size {
            Size::S => r(a.x + PAD, a.y, a.w - PAD * 2.0, a.h),
            Size::M => r(a.x + PAD, a.y, 124.0, a.h),
            Size::L => r(a.x + PAD, a.y, a.w - PAD * 2.0, 156.0),
        };
        let name = match pick.app {
            Some(n) => list[n].name.clone(),
            None => kind.name().to_string(),
        };
        let seg = if c.size == Size::L { 128.0 } else { 0.0 };
        c.after(went, 0.04, |c| {
            c.icon(icon, (left.x + 7.5, a.y + 22.0), 16.0, t.main, 2.0);
            c.say(&name, SMALL.bold(), r(left.x + 21.0, a.y + 13.0, left.w - 21.0 - seg, 18.0), t.dim);
        });
        if seg > 0.0 {
            self.period(c, r(left.right() - seg + 8.0, a.y + 11.0, seg - 8.0, 24.0));
        }
        self.told(c, &list, &pick, left, went, games);
        self.columns(c, &list, &pick, match c.size {
            Size::L => r(left.x, a.y + 92.0, left.w, 44.0),
            _ => r(left.x, a.y + 88.0, left.w, 48.0),
        }, went, held.or((!games).then_some(today)));
        match c.size {
            Size::S => {}
            Size::M => self.list(c, &list, r(a.x + PAD + 124.0 + 18.0, a.y + 13.0, a.w - PAD * 2.0 - 124.0 - 18.0 + 4.0, a.h - 26.0), 3, rows, games, went),
            Size::L => self.list(c, &list, r(a.x + PAD, a.y + 164.0, a.w - PAD * 2.0, a.h - 164.0 - 9.0), 4, rows, games, went),
        }
        c.f.spent[which] = list;
    }

    /// Большое число и о каком оно времени.
    fn told(&mut self, c: &mut Pen, list: &[Spent], k: &Pick, a: R, went: f32, games: bool) {
        let t = c.t;
        let sum = |span: (i32, i32)| -> f64 { list.iter().enumerate().filter(|(n, _)| k.app.is_none_or(|a| a == *n)).map(|(_, s)| s.sum(span)).sum() };
        let secs = sum(k.said);
        let text = if secs < FLASH && games { t!("0 мин", "0 min").to_string() } else { long(secs as f32) };
        // размер один на все дни: под курсором цифры меняются, а не прыгают
        let most = long(sum(k.all).max(45_000.0) as f32);
        let sizes: &[u16] = if c.size == Size::L { &[300, 260] } else { &[210, 190, 175, 160, 150, 140, 130] };
        let s = sizes.iter().map(|n| BIG.size(*n)).find(|s| draw::wide(c.p, &most, *s) <= a.w).unwrap_or(BIG.size(120));
        let y = if c.size == Size::L { a.y + 56.0 } else { a.y + 49.0 };
        c.after(went, 0.08, |c| self.digits(c, 0, &text, s, (a.x - 0.5, y), t.ink));
        let when = if k.said == k.all {
            if k.all.1 - k.all.0 < 7 { t!("за 7 дней", "in 7 days").to_string() } else { t!("за 30 дней", "in 30 days").to_string() }
        } else {
            match k.all.1 - k.said.0 {
                0 => t!("сегодня", "today").into(),
                1 => t!("вчера", "yesterday").into(),
                _ => Moment::from(k.said.0).brief(),
            }
        };
        let y = if c.size == Size::L { a.y + 72.0 } else { a.y + 63.0 };
        // в среднем за день: с первой записи, а не с начала срока
        let first = list.iter().flat_map(|s| &s.days).map(|d| d.0).min().unwrap_or(k.all.1).max(k.all.0);
        let usual = even(sum(k.all) / (k.all.1 - first + 1).max(1) as f64);
        c.after(went, 0.12, |c| {
            c.say(&when, SMALL, r(a.x, y, a.w, 17.0), t.dim);
            if c.size == Size::L {
                c.say(&f!("в среднем {usual} в день", "{usual} a day on average"), SMALL.right(), r(a.x + 90.0, y, a.w - 90.0, 17.0), t.dim);
            }
        });
    }

    /// Столбики по дням. `lit`: выбранный день, остальные тише.
    fn columns(&mut self, c: &mut Pen, list: &[Spent], k: &Pick, a: R, went: f32, lit: Option<i32>) {
        let t = c.t;
        let many = (k.all.1 - k.all.0 + 1) as usize;
        let secs: Vec<f64> = (k.all.0..=k.all.1).map(|d| list.iter().enumerate().filter(|(n, _)| k.app.is_none_or(|a| a == *n)).map(|(_, s)| s.sum((d, d))).sum()).collect();
        let top = secs.iter().copied().fold(FLASH, f64::max);
        let step = a.w / many as f32;
        let wide = (step * 0.64).min(22.0);
        for (n, v) in secs.iter().enumerate() {
            let day = k.all.0 + n as i32;
            let own = key("day", day as usize);
            let x = a.x + step * n as f32;
            self.ui.hit(r(x, a.y - 5.0, step, a.h + if c.size == Size::L { 20.0 } else { 10.0 }), own, Hit::Push);
            let hot = self.ui.warm(own);
            let part = self.ui.tw(own, 0, (v / top) as f32, 0.45, OUT);
            let on = self.ui.tw(own, 1, if lit.is_none_or(|l| l == day) { 1.0 } else { 0.0 }, 0.25, EASE);
            // растут снизу один за другим
            let grown = if c.still { 1.0 } else { bend(OUT, (went - 0.12 - 0.25 * n as f32 / many as f32) / 0.6) };
            let h = 3.0 + (a.h - 3.0) * part * grown;
            let tone = if *v < 1.0 { mix(t.fill, t.hot, hot) } else { fade(t.main, 0.36 + (0.64 - 0.36) * hot * (1.0 - on) + 0.64 * on) };
            c.p.fill(r(x + (step - wide) / 2.0, a.bottom() - h, wide, h), (wide / 2.0).min(5.0).min(h / 2.0), tone);
            if c.size == Size::L && many == 7 {
                let word = sky::WEEK[crate::bar::when::week(day)].t();
                c.say(word, SMALL.size(100).mid(), r(x, a.bottom() + 3.0, step, 13.0), mix(t.dim, t.ink, hot.max(if lit.is_some() { on } else { 0.0 })));
            }
        }
    }

    /// На что ушло время: `most` строк за дни `span`.
    fn list(&mut self, c: &mut Pen, list: &[Spent], a: R, most: usize, span: (i32, i32), games: bool, went: f32) {
        let t = c.t;
        let mut rows: Vec<(usize, f64)> = list.iter().enumerate().map(|(n, s)| (n, s.sum(span))).filter(|s| s.1 >= FLASH).collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        rows.truncate(most);
        // новая строка проступает на своём месте, прежние переезжают
        self.rows.retain(|o| rows.iter().any(|w| w.0 == o.0));
        let (first, now) = (self.rows.is_empty(), c.now);
        for (n, _) in &rows {
            if self.rows.iter().all(|o| o.0 != *n) {
                self.rows.push((*n, if first && went < 0.5 { -9.0 } else { now }));
            }
        }
        if rows.is_empty() {
            let text = if games { t!("В этот день не играли", "No games that day") } else { t!("За этот день записей нет", "No records for this day") };
            return c.after(went, 0.12, |c| c.p.text(text, S { lines: 2, ..TEXT.mid() }, r(a.x, a.mid().1 - 17.0, a.w, 36.0), t.dim));
        }
        let step = a.h / most as f32;
        let best = rows[0].1.max(1.0);
        let picked = self.app.as_ref().and_then(|p| list.iter().position(|s| s.path == *p));
        for (at, (n, secs)) in rows.into_iter().enumerate() {
            let own = key("app", n);
            let since = self.rows.iter().find(|o| o.0 == n).map_or(-9.0, |o| o.1);
            let k = if c.still { 1.0 } else { bend(OUT, ((now - since) / 0.35) as f32) };
            if k < 1.0 {
                // появилась только что: из прежнего места не едет
                self.ui.put(own, 5, step * at as f32);
            }
            let y = a.y + self.ui.tw(own, 5, step * at as f32, 0.45, OUT);
            let b = r(a.x - 7.0, y, a.w + 14.0, step);
            self.ui.hit(b, own, Hit::Push);
            let (hot, sink) = (self.ui.warm(own), self.ui.sink(own, 0.97));
            let on = self.ui.tw(own, 6, (picked == Some(n)) as u8 as f32, 0.25, EASE);
            let share = self.ui.tw(own, 7, (secs / best) as f32, 0.45, OUT);
            let s = &list[n];
            let was = c.p.alpha;
            c.p.alpha = was * k;
            c.after(went, 0.14 + 0.05 * at as f32, |c| {
                c.p.push(b.mid(), (sink, sink), (0.0, 0.0));
                c.p.fill(b.grow(-1.0), 11.0, mix(fade(t.fill, 0.0), t.fill, hot.max(on)));
                let icon = r(a.x, b.mid().1 - 12.0, 24.0, 24.0);
                match c.f.icons.at(c.p, &s.path, icon.w) {
                    Some(pic) => c.p.image(&pic, icon, 0.0, 1.0),
                    None => {
                        c.p.fill(icon, 7.0, t.hot);
                        let letter: String = s.name.chars().next().unwrap_or('?').to_uppercase().collect();
                        c.say(&letter, TEXT.bold().mid(), icon, t.ink);
                    }
                }
                let (x, w) = (icon.right() + 9.0, a.right() - icon.right() - 9.0);
                let time = long(secs as f32);
                let small = SMALL.num();
                let mut foot = r(x, b.mid().1 + 6.0, w, 3.0);
                if c.size == Size::L {
                    let wide = c.width(&time, small);
                    c.say(&s.name, TEXT.bold(), r(x, b.mid().1 - 14.0, w - wide - 8.0, 18.0), t.ink);
                    c.say(&time, small.right(), r(a.right() - wide - 2.0, b.mid().1 - 14.0, wide + 2.0, 18.0), t.dim);
                    c.p.fill(foot, 1.5, t.fill);
                    foot.w = (foot.w * share).max(3.0);
                    c.p.fill(foot, 1.5, t.main);
                } else {
                    c.say(&s.name, SMALL.size(120).bold(), r(x, b.mid().1 - 16.0, w, 17.0), t.ink);
                    c.say(&time, small.size(110), r(x, b.mid().1, w, 15.0), t.dim);
                }
                c.p.pop();
            });
            c.p.alpha = was;
        }
    }

    /// Переключатель срока на большой карточке.
    fn period(&mut self, c: &mut Pen, a: R) {
        let t = c.t;
        c.p.fill(a, a.h / 2.0, t.fill);
        let one = (a.w - 4.0) / 2.0;
        let at = self.ui.tw(key("span", 9), 0, c.face as f32, 0.4, OUT);
        c.p.fill(r(a.x + 2.0 + one * at, a.y + 2.0, one, a.h - 4.0), a.h / 2.0 - 2.0, t.hot);
        for (n, text) in [t!("7 дней", "7 days"), t!("30 дней", "30 days")].into_iter().enumerate() {
            let b = r(a.x + 2.0 + one * n as f32, a.y, one, a.h);
            let own = key("span", n);
            self.ui.hit(b, own, Hit::Push);
            let on = self.ui.warm(own).max((c.face as usize == n) as u8 as f32);
            c.say(text, SMALL.size(110).mid(), b, mix(t.dim, t.ink, on));
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str, days: &[(i32, f64)]) -> Spent {
        Spent { path: format!("D:\\{name}.exe"), name: name.into(), days: days.to_vec() }
    }

    #[test]
    fn month() {
        let all = lately(vec![one("a", &[(100, 60.0), (70, 9e3), (105, 9e3)]), one("b", &[(99, 600.0), (71, 5.0)]), one("c", &[(60, 9e5)])], 100);
        // старое, пустое и дни из будущего не нужны, любимое первым
        assert_eq!(all, [one("b", &[(99, 600.0), (71, 5.0)]), one("a", &[(100, 60.0)])]);
        assert_eq!((all[0].sum((99, 100)), all[0].sum((100, 100)), all[0].sum((71, 100))), (600.0, 0.0, 605.0));
    }

    /// За минуту любимчик сменился: номера у строк прежние, новая встаёт в конец.
    #[test]
    fn numbers() {
        let old = [one("a", &[(100, 60.0)]), one("b", &[(100, 50.0)])];
        let (all, same) = renew(&old, vec![one("c", &[(100, 90.0)]), one("b", &[(100, 80.0)]), one("a", &[(100, 60.0)])]);
        assert_eq!((all.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), same, all[1].days[0].1), (vec!["a", "b", "c"], true, 80.0));
        assert!(!renew(&old, vec![one("b", &[(100, 80.0)])]).1);
    }

    #[test]
    fn choosing() {
        let (mut f, list) = (Face::default(), [one("a", &[(100, 60.0)]), one("b", &[(100, 60.0)])]);
        f.choose("day", 100, &list);
        f.choose("app", 1, &list);
        assert_eq!((f.day, f.app.as_deref()), (Some(100), Some("D:\\b.exe")));
        f.choose("app", 0, &list);
        f.choose("day", 100, &list);
        assert_eq!((f.day, f.app.as_deref()), (None, Some("D:\\a.exe")), "другая строка заменяет, тот же день снимает");
        f.choose("app", 0, &list);
        f.choose("app", 9, &list);
        assert!(f.app.is_none());
    }

    #[test]
    fn icons() {
        let mut f = Feed::sample();
        let want = bare(&f, 0);
        assert_eq!((want.len(), bare(&Feed::default(), 1).len()), (f.spent[0].len(), 0));
        f.icons.put(want[0].clone(), std::sync::Arc::new((vec![0; 4], 1, 1)));
        assert_eq!(bare(&f, 0).len(), want.len() - 1);
    }
}
