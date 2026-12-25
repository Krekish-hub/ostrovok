//! Карточка после игры: сколько играли, как грелась видеокарта и что пропустили.
use super::pops::{avatar, lines, News};
use super::*;
use crate::paint::{r, R, TEXT};

const WARMTH: &str = "M14 13.8V5.5a2 2 0 0 0-4 0v8.3a4 4 0 1 0 4 0M12 9.5v6";
/// Дело на потом для `pops_due`: показать карточку, когда островок освободится.
pub(super) const AFTER: u8 = 9;

#[derive(Default)]
pub struct After {
    /// Имя и картинка: рисуются как у уведомления, без картинки первая буква.
    who: News,
    secs: f32,
    hot: Option<f32>,
    missed: usize,
    wide: f32,
    /// Ждать, пока островок освободится, не дольше этого.
    until: f64,
}

fn count(n: usize) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

/// «1 ч 42 мин», «42 мин».
pub(super) fn long(secs: f32) -> String {
    let all = (secs / 60.0).round() as u32;
    match (all / 60, all % 60) {
        (0, m) => f!("{m} мин", "{m} min"),
        (h, 0) => f!("{h} ч", "{h} h"),
        (h, m) => f!("{h} ч {m} мин", "{h} h {m} min"),
    }
}

impl Isle {
    pub(super) fn after_heard(&mut self, v: &Value) {
        if !self.flag("events", true) {
            return;
        }
        self.pops.after = After {
            who: News::new(v["name"].as_str().unwrap_or(t!("Игра", "Game")), v["icon"].as_str()),
            secs: v["secs"].as_f64().unwrap_or(0.0) as f32,
            hot: v["hot"].as_f64().map(|h| h as f32),
            missed: v["missed"].as_u64().unwrap_or(0) as usize,
            until: self.now + 120.0,
            wide: self.pops.after.wide,
        };
        self.after_show();
    }

    pub(super) fn after_show(&mut self) {
        if self.now > self.pops.after.until {
            return;
        }
        self.never(Due::Own(Part::Pops, AFTER));
        if self.pop != Some(Game) && (self.hover || self.engaged()) {
            return self.later(Due::Own(Part::Pops, AFTER), 3.0);
        }
        // ширина по словам: без температуры и пропущенного справа было бы пусто
        if let Some(p) = &mut self.p {
            let a = &self.pops.after;
            let num = TEXT.size(140).bold().num();
            let words = p.exact(a.who.name(), TEXT.size(150).bold()).max(p.exact(&f!("Играли {}", "Played {}", long(a.secs)), TEXT));
            let warm = a.hot.map_or(0.0, |h| p.exact(&format!("{h:.0}°"), num) + 50.0);
            let missed = if a.missed > 0 { p.exact(&count(a.missed), num) + 52.0 } else { 0.0 };
            self.pops.after.wide = (84.0 + words + 14.0 + warm + missed + 18.0).ceil().clamp(250.0, 440.0);
        }
        self.popup(Game, 9.0);
    }

    pub(super) fn after_wide(&self) -> f32 {
        self.pops.after.wide.max(250.0)
    }

    pub(super) fn after_view(&mut self, p: &mut Paint, a: R) {
        let (t, was, y) = (self.been(Game), p.alpha, a.y + a.h / 2.0);
        if self.games_on() {
            self.ui.hit(a, Key(Part::Games, "open", 0), Kind::Push);
        }
        let go = |from: f32, for_: f32| bend(OUT, ((t - from) / for_).clamp(0.0, 1.0));
        // значок и кольцо вокруг него
        let k = go(0.06, 0.6);
        let b = r(a.x + 22.0, y - 23.0, 46.0, 46.0);
        p.alpha = was * k;
        p.push(b.mid(), (0.4 + 0.6 * k, 0.4 + 0.6 * k), (0.0, 0.0));
        // значок программы своей формы, рамка ему не нужна
        match self.pops.after.who.icon().and_then(|id| self.pics.at(p, id, b.w)) {
            Some(pic) => p.image(&pic, b, 0.0, 1.0),
            None => avatar(p, &mut self.pics, b, 12.0, 190, &self.pops.after.who),
        }
        p.pop();
        p.alpha = was;
        // справа: температура и пропущенное
        let warm = self.pops.after.hot.map(|h| (format!("{h:.0}°"), if h >= 86.0 { WARN } else if h >= 80.0 { AMBER } else { 0x4fd8c4ff }));
        let num = TEXT.size(140).bold().num();
        let mut right = a.right() - 18.0;
        let missed = self.pops.after.missed;
        if missed > 0 {
            let (key, said) = (Key(Part::Pops, "missed", 0), count(missed));
            let w = p.exact(&said, num) + 44.0;
            let (k, c) = (go(0.34, 0.6), r(right - w, y - 18.0, w, 36.0));
            self.ui.hit(c, key, Kind::Push);
            let (hot, sink) = (self.ui.warm(key), self.ui.sink(key, 0.94));
            p.alpha = was * k;
            p.push(c.mid(), (sink, sink), (0.0, 12.0 * (1.0 - k)));
            p.fill(c, 18.0, mix(FILL, 0xffffff2e, hot));
            let ring = if self.still { 0.0 } else { super::pops::keys(((t - 0.7) / 0.9).clamp(0.0, 1.0), &[(0.0, 0.0), (0.15, 14.0), (0.3, -14.0), (0.5, 9.0), (0.7, -6.0), (1.0, 0.0)]) };
            p.spin((c.x + 21.0, y - 6.0), ring);
            p.icon(draw::BELL, r(c.x + 11.0, y - 10.0, 20.0, 20.0), INK, 1.8);
            p.pop();
            p.text(&said, num, r(c.x + 34.0, y - 9.1 - draw::lift(num), w - 30.0, 18.2), INK);
            p.pop();
            p.alpha = was;
            right -= w + 8.0;
        }
        if let Some((t, c)) = &warm {
            let w = p.exact(t, num) + 42.0;
            let (k, b) = (go(0.26, 0.6), r(right - w, y - 18.0, w, 36.0));
            p.alpha = was * k;
            p.push(b.mid(), (1.0, 1.0), (0.0, 12.0 * (1.0 - k)));
            p.fill(b, 18.0, ui::fade(*c, 0.16));
            p.icon(WARMTH, r(b.x + 9.0, y - 10.0, 20.0, 20.0), *c, 1.8);
            p.text(t, num, r(b.x + 30.0, y - 9.1 - draw::lift(num), w - 26.0, 18.2), *c);
            p.pop();
            p.alpha = was;
            right -= w + 8.0;
        }
        // слова выезжают из-под значка, минуты набегают
        let (k, x) = (go(0.12, 0.7), a.x + 84.0);
        let secs = self.pops.after.secs * if self.still { 1.0 } else { bend(OUT, ((t - 0.2) / 1.1).clamp(0.0, 1.0)) };
        p.alpha = was * k;
        p.push((x, y), (1.0, 1.0), (-14.0 * (1.0 - k), 0.0));
        lines(p, (x, y), right - x - 4.0, &[(self.pops.after.who.name(), TEXT.size(150).bold(), INK), (&f!("Играли {}", "Played {}", long(secs)), TEXT, DIM)]);
        p.pop();
        p.alpha = was;
    }

    pub(super) fn after_report(&self) -> Value {
        let a = &self.pops.after;
        json!([a.who.name(), long(a.secs), a.hot, a.missed])
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn words() {
        assert_eq!([300.0, 3600.0, 6120.0, 3599.0].map(super::long), ["5 мин", "1 ч", "1 ч 42 мин", "1 ч"]);
    }
}
