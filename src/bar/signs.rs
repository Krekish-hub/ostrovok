//! Живые значки: ход загрузки, метка с числом непрочитанных и программа, которая зовёт. Что показать, решает она сама (src/band.rs).
use super::*;
use crate::band::{Phase, Sign};
use crate::paint::{mix, TEXT};

const CALL: C = 0xffa04dff;
const NEW: C = 0x3b82f6ff;

/// То, что нарисовано на одном значке, и насколько оно уже проявилось.
#[derive(Default)]
pub(super) struct Live {
    load: Option<(Phase, f32)>,
    phase: Option<Phase>,
    on: Glide,
    part: Glide,
    pic: Option<Pic>,
    pub icon: Option<Icon>,
    has: bool,
    pop: Glide,
    call: bool,
    warm: Glide,
    /// Сколько новых файлов в папке.
    pub count: u32,
}

impl Live {
    pub fn go(&mut self, dt: f32, calm: bool) -> bool {
        let to = [self.load.is_some() as u8 as f32, self.load.map_or(self.part.x, |l| l.1), (self.has || self.count > 0) as u8 as f32, self.call as u8 as f32];
        let all = [&mut self.on, &mut self.part, &mut self.pop, &mut self.warm];
        let mut moving = false;
        for ((g, to), speed) in all.into_iter().zip(to).zip([14.0, 9.0, 19.0, 14.0]) {
            if calm { *g = Glide::at(to) } else { moving |= g.go(to, dt, speed) }
        }
        if !self.has && self.pop.x < 0.01 {
            (self.pic, self.icon) = (None, None);
        }
        moving
    }

    /// Полоса без числа бежит сама, пока программа не закончит.
    pub fn runs(&self) -> bool {
        self.load.is_some_and(|l| l.0 == Phase::Busy)
    }

    pub fn percent(&self) -> Option<u32> {
        self.load.filter(|l| l.0 != Phase::Busy).map(|l| (l.1 * 100.0).round() as u32)
    }

    /// Цвет точки под значком и её ширина: зовущая программа теплее и заметнее.
    pub fn dot(&self, c: C, wide: f32) -> (C, f32) {
        (mix(c, CALL, self.warm.x), wide + (12.0 - wide).max(0.0) * self.warm.x)
    }

    #[cfg(debug_assertions)]
    pub fn report(&self) -> Value {
        json!({"load": self.load.map(|l| json!([format!("{:?}", l.0), l.1])), "part": self.part.x, "on": self.on.x, "badge": self.has, "pop": self.pop.x, "call": self.call, "count": self.count})
    }
}

impl View {
    /// Программа прислала новое. `h`: её окно.
    pub(super) fn sign(&mut self, h: isize, s: Sign) {
        if s == Sign::default() { self.signs.remove(&(h as i64)) } else { self.signs.insert(h as i64, s) };
        self.mark();
    }

    /// Раскладывает присланное окнами по значкам программ.
    pub(super) fn mark(&mut self) {
        let mut hops = Vec::new();
        let most = (20.0 * self.spot.scale as f32 * self.z).round().max(16.0) as u32;
        for n in 0..self.items.len() {
            let i = &self.items[n];
            if i.sep || i.tool.is_some() || i.key.starts_with(['*', '+']) {
                continue;
            }
            let mine = || self.run.iter().filter(|w| self.lively && w.key == i.key).filter_map(|w| self.signs.get(&w.h));
            let load = mine().find_map(|s| s.load).map(|(p, v)| (p, v as f32 / 1000.0));
            let (pic, call) = (mine().find_map(|s| s.badge.clone()), mine().any(|s| s.call));
            let i = &mut self.items[n];
            // дождались: файл скачан, видео готово
            let done = load.is_none() && i.live.load.is_some_and(|l| l.0 == Phase::Going && l.1 > 0.9);
            if (done || call && !i.live.call) && !i.front && i.hop.is_none() {
                hops.push(i.key.clone());
            }
            if load.is_some() && i.live.load.is_none() && i.live.on.x < 0.02 {
                i.live.part = Glide::at(0.0);
            }
            (i.live.load, i.live.call) = (load, call);
            i.live.phase = load.map(|l| l.0).or(i.live.phase);
            i.live.has = pic.is_some();
            if let Some(p) = pic.filter(|p| i.live.pic.as_ref() != Some(p)) {
                i.live.icon = Some(Icon { pics: vec![if p.1 > most { shrink(&p.0, p.1, most) } else { p.clone() }], bmp: Vec::new() });
                i.live.pic = Some(p);
                i.live.pop.x = i.live.pop.x.min(0.45); // число сменилось: метка подскакивает
            }
        }
        for k in hops {
            self.jump(&k, Instant::now());
        }
        self.live = true;
    }
}

/// Рисуется внутри сдвига и увеличения самого значка. `x`, `base`: середина и низ значка, `t`: секунды для бегущей полосы.
pub(super) fn draw(l: &mut Live, p: &mut Paint, x: f32, base: f32, blue: C, t: f32, sharp: bool) {
    let was = p.alpha;
    if l.on.x > 0.01 {
        p.alpha = was * l.on.x.clamp(0.0, 1.0);
        let a = r(x - 18.0, base - 10.5, 36.0, 7.0);
        p.fill(a, 3.5, 0x08080be0);
        p.border(a, 3.5, 0.6, 0xffffff30);
        let (left, wide) = (a.x + 1.5, a.w - 3.0);
        let c = match l.phase {
            Some(Phase::Stuck) => 0xff5d55ff,
            Some(Phase::Paused) => 0xffc53dff,
            _ => blue,
        };
        let (from, to) = if l.phase == Some(Phase::Busy) {
            let k = (t * 0.8).fract() * 1.4 - 0.4;
            (k.max(0.0), (k + 0.4).min(1.0))
        } else {
            (0.0, l.part.x.clamp(0.0, 1.0))
        };
        if to > from {
            let w = ((to - from) * wide).max(4.0);
            p.fill(r((left + from * wide).min(left + wide - w), a.y + 1.5, w, 4.0), 2.0, c);
        }
    }
    let k = l.pop.x.clamp(0.0, 1.2);
    if k > 0.01 {
        p.alpha = was * (k * 1.6).min(1.0);
        let at = (x + 15.5, base - 37.5);
        p.push(at, (k, k), (0.0, 0.0));
        if let Some(i) = &mut l.icon {
            if let Some(b) = i.bitmap(p, false) {
                let side = i.pics[0].1 as f32 / p.scale;
                let a = r(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
                if sharp && k == 1.0 { p.crisp(&b, a) } else { p.image(&b, a, 0.0, 1.0) }
            }
        } else if l.count > 0 {
            let text = if l.count > 9 { "9+".to_string() } else { l.count.to_string() };
            p.fill(r(at.0 - 8.5, at.1 - 8.5, 17.0, 17.0), 8.5, NEW);
            p.text(&text, TEXT.size(110).bold().mid().num(), r(at.0 - 10.0, at.1 - 8.5, 20.0, 17.0), 0xffffffff);
        }
        p.pop();
    }
    p.alpha = was;
}
