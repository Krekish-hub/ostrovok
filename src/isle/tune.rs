//! Музыка: вид при наведении, страница, перелёт обложки между видами.
use super::ui::{fade, Key, Kind, Part};
use super::*;
use crate::paint::{r, R, S, TEXT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::{DWRITE_LINE_METRICS, DWRITE_TEXT_METRICS};

pub(super) const PREV: &str = "M20.5 6.5v11L12 12zM12 6.5v11L3.5 12z";
pub(super) const NEXT: &str = "M3.5 6.5v11L12 12zM12 6.5v11L20.5 12z";
pub(super) const PLAY: &str = "M7.5 5.5v13L18.5 12z";
pub(super) const PAUSE: &str = "M7.5 5.5h2.6v13H7.5zM13.9 5.5h2.6v13h-2.6z";

/// Время по краям полосы трека.
const NUM: S = TEXT.size(120).bold().num().show();
/// Длина полосы трека.
const LONG: f32 = 272.0;
/// Сколько летит обложка и по какой кривой.
const FLY: (f64, Bez) = (0.46, [0.3, 1.18, 0.4, 1.0]);
/// Новая обложка въезжает, прежняя уезжает быстрее.
const TURN_IN: f64 = 0.46;
const TURN_OUT: f64 = 0.34;

/// Что играет. Место в треке плеер сообщает редко, между сообщениями считаем сами: `base` секунд было в `since`.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Song {
    pub(super) title: String,
    pub(super) artist: String,
    pub(super) playing: bool,
    /// Место и время, как их прислал плеер.
    pos: f64,
    at: f64,
    /// 0: длина неизвестна.
    pub(super) dur: f64,
    pub(super) next: bool,
    pub(super) prev: bool,
    pub(super) seek: bool,
    /// Песня, а не ролик в браузере.
    sung: bool,
    base: f64,
    since: f64,
}

impl Song {
    pub(super) fn read(v: &Value) -> Song {
        let (t, n, b) = (|k: &str| v[k].as_str().unwrap_or("").to_string(), |k: &str| v[k].as_f64().unwrap_or(0.0), |k: &str| v[k] == true);
        Song { title: t("title"), artist: t("artist"), playing: b("playing"), pos: n("pos"), at: n("at"), dur: n("dur"), next: b("next"), prev: b("prev"), seek: b("seek"), sung: v["sung"] != false, base: 0.0, since: 0.0 }
    }

    /// Где сейчас трек, секунды. `unix`: который час в миллисекундах.
    pub(super) fn place(&self, unix: f64) -> f64 {
        let s = self.base + if self.playing { (unix - self.since) / 1000.0 } else { 0.0 };
        if self.dur > 0.0 { s.min(self.dur) } else { s }.max(0.0)
    }

    pub(super) fn rebase(&mut self, to: f64, unix: f64) {
        (self.base, self.since) = (to, unix);
    }

    pub(super) fn same(&self, o: &Song) -> bool {
        self.title == o.title && self.artist == o.artist
    }

    /// Пришло новое сообщение о том, что играет. `was`: прошлое, если музыка уже была.
    pub(super) fn after(mut self, was: Option<&Song>, unix: f64) -> Song {
        match was {
            // плеер прислал только «пауза» или «играет», а место старое: считаем от своего, иначе полоса прыгнет
            Some(w) if self.same(w) && w.at == self.at && w.pos == self.pos => self.rebase(w.place(unix), unix),
            _ => self.rebase(self.pos, if self.at > 0.0 && self.at <= unix { self.at } else { unix }),
        }
        self
    }
}

/// Место обложки: середина от середины островка и верха экрана, сторона и скругление.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Perch {
    x: f32,
    y: f32,
    side: f32,
    round: f32,
}

/// Обложка в полёте.
#[derive(Clone, Copy)]
struct Fly {
    from: Perch,
    /// Куда: место, где она встанет в полный размер.
    to: Perch,
    /// Во сколько раз она там сжата: на паузе чуть меньше.
    end: f32,
    at: f64,
}

impl Fly {
    /// Середина, во сколько раз увеличена картинка стороной `to.side` и её скругление до увеличения.
    fn now(&self, now: f64) -> (f32, f32, f32, f32) {
        let k = bend(FLY.1, ((now - self.at) / FLY.0) as f32);
        let m = |a: f32, b: f32| a + (b - a) * k;
        let (f, t) = (self.from, self.to);
        (m(f.x, t.x), m(f.y, t.y), m(f.side / t.side, self.end), m(f.round * t.side / f.side, t.round).max(0.0))
    }

    fn perch(&self, now: f64) -> Perch {
        let (x, y, k, round) = self.now(now);
        Perch { x, y, side: self.to.side * k, round: round * k }
    }
}

pub struct Tune {
    song: Song,
    /// Музыка была в прошлом сообщении; первое сообщение уже пришло.
    on: bool,
    heard: bool,
    /// Полосу трека ведут мышью: на какой она секунде.
    seek: Option<f64>,
    /// Куда переключили: 1 вперёд, -1 назад. С этой стороны въезжает новый трек.
    dir: f32,
    /// Когда сменились названия и с какой стороны они едут.
    names: (f64, f32),
    /// Прежняя обложка, которая уезжает: с какого времени и куда.
    pub turn: Option<(f64, f32, Cover)>,
    /// Когда сменился значок «пауза» или «играть».
    flip: f64,
    /// Обложка на странице: на паузе чуть меньше.
    rest: Tw,
    fly: Option<Fly>,
    /// Что было на островке до этого: вид, вкладка, видна ли музыка, вышел ли кружок.
    was: Option<(Scene, Tab, bool)>,
    sat: bool,
    /// Полоса трека прыгнула: до какого времени она едет и куда.
    leap: (f64, f32),
    /// Свет за музыкой. None: обложки ещё не было.
    tint: Option<C>,
}

impl Default for Tune {
    fn default() -> Tune {
        Tune { song: Song::default(), on: false, heard: false, seek: None, dir: 1.0, names: (-9.0, 1.0), turn: None, flip: -9.0, rest: Tw::at(1.0), fly: None, was: None, sat: false, leap: (-9.0, 0.0), tint: None }
    }
}

/// Рисунок из нескольких слоёв, видный насквозь как одно целое: без этого слои просвечивали бы друг через друга.
fn whole(p: &mut Paint, a: R, k: f32, f: impl FnOnce(&mut Paint)) {
    let seen = p.alpha * k;
    if seen > 0.998 {
        return f(p);
    }
    let was = std::mem::replace(&mut p.alpha, 1.0);
    let how = D2D1_LAYER_PARAMETERS1 {
        contentBounds: D2D_RECT_F { left: a.x, top: a.y, right: a.right(), bottom: a.bottom() },
        maskTransform: windows_numerics::Matrix3x2::identity(),
        opacity: seen,
        ..Default::default()
    };
    unsafe { p.dc.PushLayer(&how, None) };
    f(p);
    unsafe { p.dc.PopLayer() };
    p.alpha = was;
}

/// Обложка на своём месте; пока её нет, нота.
fn sleeve(p: &mut Paint, c: Option<&mut Cover>, a: R, round: f32) {
    p.fill(a, round, 0x2c2c30ff);
    match c.and_then(|c| c.at(p, a.w)) {
        Some(b) => p.image(&b, a, round, 1.0),
        None => p.text("♪", TEXT.size(if a.w > 50.0 { 242 } else if a.w > 30.0 { 143 } else { 132 }).mid(), a, DIM),
    }
}

/// Название и исполнитель посередине `a`, `by`: на сколько пока ниже своего места. Новые въезжают сбоку, исполнитель чуть позже.
fn names(p: &mut Paint, t: &Tune, now: f64, a: R, title: S, by: f32) {
    let high = |s: S| s.size as f32 * 0.13;
    let all = [(t.song.title.as_str(), title, INK), (t.song.artist.as_str(), TEXT, DIM)];
    let list = if all[1].0.is_empty() { &all[..1] } else { &all[..] };
    let mut y = a.y + (a.h - list.iter().map(|l| high(l.1)).sum::<f32>()) / 2.0;
    for (n, (text, s, c)) in list.iter().enumerate() {
        let k = bend(OUT, ((now - t.names.0) as f32 - n as f32 * 0.045) / 0.42);
        let (b, was) = (r(a.x + t.names.1 * 28.0 * (1.0 - k), y, a.w, high(*s)), p.alpha);
        p.alpha = was * k;
        p.mist(5, r(b.x - 12.0, b.y + b.h / 2.0 - 24.0, b.w + 24.0, 58.0), 4.0 * (1.0 - k), |p| line(p, text, *s, b, by, *c));
        p.alpha = was;
        y += high(*s);
    }
}

/// Надпись там же, где её поставила бы страница: `a` это строка. Браузер округляет высоту букв и низ строки до целых точек,
/// поэтому просто посередине она стояла бы на точку ниже. `by`: на сколько пока ниже своего места.
pub(super) fn line(p: &mut Paint, t: &str, s: S, a: R, by: f32, c: C) {
    let Some(l) = p.words(t, s, a.w, a.h, 0) else { return };
    let (mut m, mut one, mut n) = (DWRITE_TEXT_METRICS::default(), [DWRITE_LINE_METRICS::default()], 0);
    unsafe {
        let _ = l.GetMetrics(&mut m);
        let _ = l.GetLineMetrics(Some(&mut one), &mut n);
    }
    let up = one[0].baseline;
    let base = p.snap((a.y + ((a.h - up.round() - (one[0].height - up).round()) / 2.0).floor() + up.round()).round());
    p.drift(t, s, r(a.x, base - m.top - up, a.w, a.h), by, c);
}

impl Isle {
    /// Сообщение `media`. Зовётся после `music`, где уже обновлены `media`, `playing`, `alive`.
    pub(super) fn tune_heard(&mut self, v: &Value) {
        let (now, clock) = (self.now, unix());
        let (first, was) = (!std::mem::replace(&mut self.tune.heard, true), std::mem::replace(&mut self.tune.on, self.media));
        if !self.media {
            self.tune.tint = Some(tint(INK));
            self.tune.turn = None;
            if self.pop == Some(Track) {
                self.unpop();
            }
            return;
        }
        let song = Song::read(v).after(was.then_some(&self.tune.song), clock);
        let same = was && song.same(&self.tune.song);
        if first || song.playing != self.tune.song.playing {
            self.tune.flip = now;
        }
        self.tune.song = song;
        self.rest();
        self.march();
        if was && !same && !self.still && self.tune_shown() {
            self.tune.names = (now, self.tune.dir);
        }
        if !same && !first && self.playing && !self.hushed() && self.flag("track", true) && !self.open && !self.hover && !matches!(self.pop, Some(Note | Done | Device | Live)) {
            self.popup(Track, 3.0);
        }
    }

    /// На экране музыка: вид при наведении или страница.
    fn tune_shown(&self) -> bool {
        self.scene == Track || self.scene == Open && matches!(self.tab, Tab::Music | Tab::Words)
    }

    /// Название и исполнитель.
    pub(super) fn tune_named(&self) -> (String, String) {
        (self.tune.song.title.clone(), self.tune.song.artist.clone())
    }

    /// Длина песни в секундах, 0: неизвестна.
    pub(super) fn tune_long(&self) -> f64 {
        self.tune.song.dur
    }

    /// Какая секунда звучит.
    pub(super) fn tune_place(&self) -> f64 {
        self.tune.song.place(unix())
    }

    pub(super) fn tune_sung(&self) -> bool {
        self.tune.song.sung
    }

    /// Плеер умеет перематывать.
    pub(super) fn tune_seeks(&self) -> bool {
        self.tune.song.seek
    }

    pub(super) fn tune_seek(&mut self, to: f64) {
        self.tune.song.rebase(to, unix());
        self.ask(json!({"t": "media", "do": "seek", "to": to}));
        self.march();
    }

    /// На паузе обложка чуть меньше.
    fn rest(&mut self) {
        self.tune.rest.go(self.now, if self.playing { 1.0 } else { 0.9 }, if self.still { 0.0 } else { 0.5 }, 0.0, OUT);
    }

    /// Время на странице идёт само: просыпаемся к новой секунде или когда полоса сдвинется на точку экрана, но не чаще четырёх раз в секунду.
    fn march(&mut self) {
        let (due, song) = (Due::Own(Part::Tune, 0), &self.tune.song);
        let at = song.place(unix());
        if !self.playing || self.scene != Open || self.tab != Tab::Music || song.dur > 0.0 && at >= song.dur {
            return self.never(due);
        }
        let dot = if song.dur > 0.0 { song.dur / (LONG * self.spot.scale) as f64 } else { 1.0 };
        self.later(due, (1.0 - at.fract()).min(dot.max(0.25)) + 0.004);
    }

    pub(super) fn tune_due(&mut self, _n: u8) {
        self.march();
    }

    pub(super) fn tune_step(&mut self, _dt: f32) -> bool {
        let (now, shown, t) = (self.now, self.tune_shown(), &mut self.tune);
        if t.fly.is_some_and(|f| now >= f.at + FLY.0) {
            t.fly = None;
        }
        if t.turn.as_ref().is_some_and(|o| now >= o.0 + TURN_IN) {
            t.turn = None;
        }
        t.fly.is_some() || t.turn.is_some() || shown && (now < t.names.0 + 0.465 || now < t.flip + 0.32 || t.rest.busy(now))
    }

    pub(super) fn tune_click(&mut self, k: Key) {
        if k.1 == "toggle" {
            return self.toggle();
        }
        self.ask(json!({"t": "media", "do": k.1}));
        self.tune.dir = if k.1 == "prev" { -1.0 } else { 1.0 };
    }

    pub(super) fn tune_slid(&mut self, _k: Key, x: f32, done: bool) {
        let song = &mut self.tune.song;
        if !done {
            if self.media && song.dur > 0.0 {
                self.tune.seek = Some((x as f64 * 1000.0).round() / 1000.0 * song.dur);
            }
            return;
        }
        if let Some(to) = self.tune.seek.take().filter(|_| self.media) {
            self.tune_seek(to);
            self.words_march();
        }
    }

    /// Пауза и снова: отвечаем сразу, не дожидаясь плеера.
    pub(super) fn toggle(&mut self) {
        self.ask(json!({"t": "media", "do": "toggle"}));
        if !self.media {
            return;
        }
        let (song, clock) = (&mut self.tune.song, unix());
        song.rebase(song.place(clock), clock);
        song.playing = !song.playing;
        self.tune.flip = self.now;
        let v = json!({"title": song.title, "playing": song.playing});
        self.music(&v);
        self.rest();
    }

    /// Плеер прислал обложку, разобранную в чужом потоке.
    pub(super) fn dressed(&mut self, c: Option<Cover>) {
        let other = self.cover.as_ref().zip(c.as_ref()).is_some_and(|(a, b)| !a.same(b));
        let old = std::mem::replace(&mut self.cover, c);
        if other {
            let dir = std::mem::replace(&mut self.tune.dir, 1.0);
            if !self.still && self.tune.fly.is_none() && (self.tune_shown() || self.scene == Idle && self.music_on()) {
                self.tune.turn = old.map(|c| (self.now, dir, c));
            }
        }
        self.tune.tint = Some(tint(self.tone()));
        if let Some(c) = self.cover.as_ref().map(|c| c.tone) {
            self.wall_dress(c);
        }
        self.go();
    }

    /// Цвет музыки: от обложки.
    fn tone(&self) -> C {
        self.cover.as_ref().map_or(INK, |c| c.tone)
    }

    /// Свет за музыкой, цветом обложки.
    pub(super) fn tune_glow(&self) -> Option<C> {
        self.tune.tint
    }

    // ---------- перелёт ----------

    /// Зовётся в конце `go`: сцена, вкладка и размер уже новые. Отсюда начинается перелёт обложки.
    pub(super) fn tune_scene(&mut self) {
        let at = Some(if self.scene == Open { (Open, self.tab, false) } else { (self.scene, Tab::Home, self.music_on()) });
        let now = self.sat_tune();
        let sat = std::mem::replace(&mut self.tune.sat, now);
        let was = std::mem::replace(&mut self.tune.was, at);
        if was != at {
            let from = if !self.media || self.still { None } else { self.tune.fly.map(|f| f.perch(self.now)).or_else(|| self.perch(was, sat)) };
            // лететь некуда: обложка просто остаётся там, откуда уходит вид
            self.tune.fly = from.zip(self.goal(at)).map(|(from, (to, end))| Fly { from, to, end, at: self.now });
        }
        self.march();
    }

    /// Где встанет обложка. Место считаем от конечной ширины: сам островок ещё только растёт.
    fn goal(&self, at: Option<(Scene, Tab, bool)>) -> Option<(Perch, f32)> {
        let to = |x, y, side, round| Perch { x, y: TOP + y, side, round };
        match at? {
            (Idle, _, true) => Some((to(18.0 - self.w.to / 2.0, 17.0, 22.0, 6.0), 1.0)),
            (Track, ..) => Some((to(-153.0, 28.0, 36.0, 9.0), 1.0)),
            (Open, Tab::Music, _) => Some((to(-152.0, 82.0, 64.0, 13.0), if self.playing { 1.0 } else { 0.9 })),
            (Open, Tab::Words, _) if self.words_head() => Some((to(-164.0, 70.0, 40.0, 10.0), if self.playing { 1.0 } else { 0.9 })),
            _ => None,
        }
    }

    /// Где обложка вида `at` на экране прямо сейчас, вместе со всеми его движениями. `sat`: на виду был кружок сбоку.
    fn perch(&self, at: Option<(Scene, Tab, bool)>, sat: bool) -> Option<Perch> {
        let now = self.now;
        let (scene, tab, k, by) = match at? {
            (Idle, _, true) => (Idle, Tab::Music, 1.0, (self.w.to - self.w.x) / 2.0),
            (Track, ..) => (Track, Tab::Music, self.popped(), 0.0),
            (Open, tab @ (Tab::Music | Tab::Words), _) => (Open, tab, self.tune.rest.x(now), self.pages[tab as usize].by.x(now)),
            _ => {
                let out = self.sat.x / 100.0;
                let k = 0.45 + 0.55 * out;
                return (sat && out > 0.02).then_some(Perch { x: self.w.x / 2.0 - 21.0 + 46.0 * out, y: TOP + 17.0 + events::sat_low(self.tall.x, self.edge.x(now)), side: 24.0 * k, round: 12.0 * k });
            }
        };
        let to = self.goal(Some((scene, tab, true)))?.0;
        let all = self.views[scene as usize].size.x(now) * self.press.x(now);
        Some(Perch { x: (to.x + by) * all, y: TOP + (to.y - TOP) * all, side: to.side * k * all, round: to.round * k * all })
    }

    /// Обложка в виде «музыка при наведении» появляется, вырастая.
    fn popped(&self) -> f32 {
        let k = if self.still { 1.0 } else { bend(OUT, ((self.now - self.views[Track as usize].since) as f32 - 0.04) / 0.5) };
        0.4 + 0.6 * k
    }

    /// Поверх всех видов: обложка в полёте.
    pub(super) fn tune_over(&mut self, p: &mut Paint) {
        let Some(f) = self.tune.fly else { return };
        let (x, y, k, round) = f.now(self.now);
        let (x, side) = (self.stage.0 / 2.0 + x, f.to.side);
        p.push((x, y), (k, k), (0.0, 0.0));
        sleeve(p, self.cover.as_mut(), r(x - side / 2.0, y - side / 2.0, side, side), round);
        p.pop();
    }

    /// Обложка в любом виде. Пока одна летит, остальных нет; при смене трека прежняя уезжает, новая въезжает следом.
    pub(super) fn art(&mut self, p: &mut Paint, a: R, round: f32) {
        if self.tune.fly.is_some() {
            return;
        }
        let Some((at, dir, old)) = &mut self.tune.turn else { return sleeve(p, self.cover.as_mut(), a, round) };
        let part = |long: f64| bend(OUT, ((self.now - *at) / long) as f32);
        let (new, gone, was, far) = (part(TURN_IN), part(TURN_OUT), p.alpha, *dir * 0.55 * a.w);
        for (c, side, k) in [(self.cover.as_mut(), far, new), (Some(old), -far, 1.0 - gone)] {
            if k > 0.0 {
                p.alpha = was * k;
                p.push(a.mid(), (0.7 + 0.3 * k, 0.7 + 0.3 * k), (side * (1.0 - k), 0.0));
                sleeve(p, c, a, round);
                p.pop();
            }
        }
        p.alpha = was;
    }

    // ---------- виды ----------

    /// Место питомца в виде «музыка при наведении»: от середины островка, от его верха, размер.
    pub(super) fn track_nest(&mut self) -> Option<(f32, f32, f32)> {
        Some((15.0, 28.0, 28.0))
    }

    /// Полоски музыки: левый край, середина, высота, просвет.
    pub(super) fn waves(&self, p: &mut Paint, (x, y): (f32, f32), h: f32, gap: f32) {
        for (n, k) in self.bars.into_iter().enumerate() {
            // сжимаются целиком, вместе с круглыми концами
            p.push((0.0, y), (1.0, k), (0.0, 0.0));
            p.fill(r(x + n as f32 * (3.0 + gap), y - h / 2.0, 3.0, h), 1.5, self.tone());
            p.pop();
        }
    }

    /// Кнопка плеера `name`: «prev», «toggle» или «next». `n`: 0 в виде при наведении, 1 на странице.
    fn ctl(&mut self, p: &mut Paint, name: &'static str, n: usize, a: R) {
        let (key, song) = (Key(Part::Tune, name, n), &self.tune.song);
        let (on, shape) = match name {
            "prev" => (song.prev, PREV),
            "next" => (song.next, NEXT),
            _ => (true, if song.playing { PAUSE } else { PLAY }),
        };
        if on {
            self.ui.hit(a, key, Kind::Push);
        }
        let seen = self.ui.tw(key, 0, if on { 1.0 } else { 0.3 }, 0.2, EASE);
        let (hot, k) = (self.ui.warm(key), self.ui.sink(key, 0.86));
        // значок сменился: новый вырастает на месте
        let new = if name == "toggle" && !self.still { bend(OUT, ((self.now - self.tune.flip) / 0.32) as f32) } else { 1.0 };
        let ((x, y), b) = (a.mid(), 0.4 + 0.6 * new);
        p.push((x, y), (k, k), (0.0, 0.0));
        p.fill(a, a.h / 2.0, fade(FILL, hot * seen));
        p.push((x, y), (b, b), (0.0, 0.0));
        let own = r(x - 10.0, y - 10.0, 20.0, 20.0);
        whole(p, own, seen * new, |p| {
            p.push((0.0, 0.0), (20.0 / 24.0, 20.0 / 24.0), (own.x, own.y));
            p.figure(shape, INK);
            p.pop();
            p.icon(shape, own, INK, 1.4);
        });
        p.pop();
        p.pop();
    }

    /// Музыка при наведении, `a`: 364 на 56. Части всплывают по очереди.
    pub(super) fn track_view(&mut self, p: &mut Paint, a: R) {
        let v = &self.views[Track as usize];
        let went = if v.on { (self.now - v.since) as f32 } else { 9.0 };
        let (was, y) = (p.alpha, a.y + a.h / 2.0);
        let (art, k) = (r(a.x + 11.0, y - 18.0, 36.0, 36.0), if v.on { self.popped() } else { 1.0 });
        p.alpha = was * (k - 0.4) / 0.6;
        p.push(art.mid(), (k, k), (0.0, 0.0));
        self.art(p, art, 9.0);
        p.pop();
        let (k, by) = self.rise(went, 0.04, 0.5);
        p.alpha = was * k;
        let nest = if self.pet_on { 39.0 } else { 0.0 };
        names(p, &self.tune, self.now, r(a.x + 58.0, a.y, 152.5 - nest, a.h), TEXT.size(140).bold(), by);
        self.waves(p, (a.x + 221.5, y + by), 16.0, 2.5);
        for (n, name) in ["prev", "toggle", "next"].into_iter().enumerate() {
            let (k, by) = self.rise(went, 0.09 + n as f32 * 0.05, 0.5);
            p.alpha = was * k;
            p.push((0.0, 0.0), (1.0, 1.0), (0.0, by));
            self.ctl(p, name, 0, r(a.x + 252.0 + 34.0 * n as f32, y - 17.0, 34.0, 34.0));
            p.pop();
        }
        p.alpha = was;
    }

    /// Страница музыки: `a` шириной 368.
    pub(super) fn music_page(&mut self, p: &mut Paint, a: R) {
        let (now, k, art) = (self.now, self.tune.rest.x(self.now), r(a.x, a.y, 64.0, 64.0));
        p.push(art.mid(), (k, k), (0.0, 0.0));
        self.art(p, art, 13.0);
        p.pop();
        names(p, &self.tune, now, r(a.x + 77.0, a.y, 253.0, 64.0), TEXT.size(160).bold(), 0.0);
        self.waves(p, (a.x + 343.0, a.y + 32.0), 22.0, 3.0);
        // длины плеер не знает: полосы нет, кнопки встают посередине её места
        let mut y = a.y + 88.0;
        let (dur, seek) = (self.tune.song.dur, self.tune.song.seek);
        if dur > 0.0 {
            y = a.y + 104.0;
            let at = self.tune.seek.unwrap_or_else(|| self.tune.song.place(unix()));
            let row = r(a.x, a.y + 79.2, a.w, 15.6);
            line(p, &span(at as u64), NUM, row, 0.0, DIM);
            line(p, &span(dur.round() as u64), NUM.right(), row, 0.0, DIM);
            let v = self.hauled((at / dur) as f32);
            // плеер не умеет перематывать: полоса только показывает
            let deaf = self.ui.deaf;
            self.ui.deaf |= !seek;
            self.slider(p, SEEK, r(a.x + 48.0, a.y + 76.0, LONG, 22.0), v, self.tone());
            self.ui.deaf = deaf;
        }
        for (n, name) in ["prev", "toggle", "next"].into_iter().enumerate() {
            self.ctl(p, name, 1, r(a.x + 110.0 + 54.0 * n as f32, y, 40.0, 40.0));
        }
        self.words_door(p, r(a.right() - 37.0, y + 1.0, 38.0, 38.0));
        self.vol_row(p, r(a.x, a.y + 156.0, a.w, 22.0));
        if self.clip_on() {
            self.clip_door(p, (a.right() - 15.0, a.y + 167.0), 30.0);
        }
    }

    /// Шапка страницы со словами: обложка, названия и кнопки в одну строку.
    pub(super) fn tune_head(&mut self, p: &mut Paint, a: R) {
        let (k, art) = (self.tune.rest.x(self.now), r(a.x, a.y, 40.0, 40.0));
        p.push(art.mid(), (k, k), (0.0, 0.0));
        self.art(p, art, 10.0);
        p.pop();
        names(p, &self.tune, self.now, r(a.x + 52.0, a.y, 200.0, a.h), TEXT.size(145).bold(), 0.0);
        for (n, name) in ["prev", "toggle", "next"].into_iter().enumerate() {
            self.ctl(p, name, 2, r(a.x + 262.0 + 36.0 * n as f32, a.y + 3.0, 34.0, 34.0));
        }
    }

    /// Полоса ползёт сама, по чуть-чуть и без перехода: иначе ради него кадры шли бы всегда. Едет плавно, только когда прыгнула.
    fn hauled(&mut self, v: f32) -> f32 {
        let (until, was) = self.tune.leap;
        if self.tune.seek.is_some() {
            self.tune.leap = (-9.0, v);
            return v;
        }
        if self.now < until {
            return was;
        }
        let far = (v - was).abs() * LONG > 3.0;
        if !far {
            self.ui.put(SEEK, 1, v);
        }
        self.tune.leap = (if far { self.now + 0.18 } else { until }, v);
        v
    }

    #[cfg(debug_assertions)]
    pub(super) fn tune_report(&self) -> Value {
        let t = &self.tune;
        json!({"title": t.song.title, "artist": t.song.artist, "playing": t.song.playing, "place": t.song.place(unix()), "seek": t.seek, "dir": t.dir, "names": self.now < t.names.0 + 0.465,
            "turn": t.turn.is_some(), "rest": t.rest.b, "tint": t.tint.map(|c| format!("{c:08x}")), "fly": t.fly.map(|f| { let (p, q) = (f.perch(self.now), f.to); [p.x, p.y, p.side, p.round, q.x, q.y, q.side, f.end] })})
    }
}

const SEEK: Key = Key(Part::Tune, "seek", 0);

/// Свет цветом музыки, видимый на 26 %.
fn tint(c: C) -> C {
    c & !255 | 0x42
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isle(keep: Value) -> Isle {
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, keep.as_object().unwrap(), Box::new(|_| {}), false);
        i.now = 1.0;
        i
    }

    fn song(title: &str, playing: bool) -> Value {
        json!({"t": "media", "title": title, "artist": "б", "playing": playing, "pos": 10, "at": 5000, "dur": 60, "seek": true})
    }

    #[test]
    fn place() {
        let first = Song::read(&song("а", true)).after(None, 8000.0);
        assert_eq!(first.place(8000.0), 13.0, "плеер сказал место три секунды назад");
        assert_eq!(first.place(1e6), 60.0, "дальше конца не уходит");
        let pause = Song::read(&song("а", false)).after(Some(&first), 9500.0);
        assert_eq!((pause.place(9500.0), pause.place(20000.0)), (14.5, 14.5), "место в сообщении прежнее: стоим там, где были");
        let other = Song::read(&song("в", false)).after(Some(&first), 9500.0);
        assert_eq!(other.place(9500.0), 10.0);
        let early = Song::read(&json!({"title": "а", "playing": true, "pos": 3, "at": 9e12})).after(None, 1000.0);
        assert_eq!((early.place(1000.0), early.place(500000.0)), (3.0, 502.0), "часы плеера спешат, длины нет");
    }

    #[test]
    fn flight() {
        let (a, b) = (Perch { x: -60.0, y: 25.0, side: 22.0, round: 6.0 }, Perch { x: -152.0, y: 90.0, side: 64.0, round: 13.0 });
        let f = Fly { from: a, to: b, end: 0.9, at: 1.0 };
        let near = |p: Perch, q: Perch| [(p.x, q.x), (p.y, q.y), (p.side, q.side), (p.round, q.round)].iter().all(|(a, b)| (a - b).abs() < 0.05);
        assert!(near(f.perch(1.0), a));
        assert!(near(f.perch(1.46), Perch { side: 57.6, round: 11.7, ..b }));
        assert!((0..46).any(|n| f.now(1.0 + n as f64 / 100.0).0 < b.x - 0.5), "чуть пролетает мимо");
        // прерванный полёт продолжается с того же места
        let mid = f.perch(1.2);
        assert!(near(Fly { from: mid, to: a, end: 1.0, at: 1.2 }.perch(1.2), mid));
    }

    #[test]
    fn flies() {
        let mut i = isle(json!({}));
        i.heard(&song("а", true));
        assert!(i.tune.fly.is_none(), "лететь ещё неоткуда");
        i.hover(true);
        assert!(i.scene == Track && i.tune.fly.is_some_and(|f| f.to.side == 36.0 && f.from.side == 22.0));
        i.show(Tab::Music);
        assert!(i.tune.fly.is_some_and(|f| f.to.side == 64.0));
        i.show(Tab::Timer);
        assert!(i.tune.fly.is_none());
        i.now = 3.0;
        assert!(!i.tune_step(0.0));
    }

    #[test]
    fn popups() {
        let mut i = isle(json!({}));
        i.heard(&song("а", true));
        assert_eq!(i.pop, None, "островок только включился: это не новость");
        i.heard(&song("а", false));
        i.heard(&song("б", false));
        assert_eq!(i.pop, None, "на паузе молчим");
        i.heard(&song("в", true));
        assert_eq!((i.pop, i.scene), (Some(Track), Track));
        i.heard(&json!({"t": "media", "title": null}));
        assert_eq!((i.pop, i.scene), (None, Idle));
        i.heard(&song("г", true));
        assert_eq!(i.pop, Some(Track), "музыка началась");
        i.unpop();
        i.keep.insert("track".into(), json!(false));
        i.heard(&song("д", true));
        assert_eq!(i.pop, None);
        i.keep.remove("track");
        for s in [Note, Device, Done] {
            i.popup(s, 0.0);
            i.heard(&song(&format!("{s:?}"), true));
            assert_eq!(i.pop, Some(s), "важное не перебиваем");
            i.pop = None;
        }
        i.show(Tab::Music);
        i.heard(&song("е", true));
        assert!(i.pop.is_none() && i.tune.names == (1.0, 1.0), "на странице названия просто въезжают");
    }

    #[test]
    fn hands() {
        let mut i = isle(json!({}));
        i.heard(&song("а", true));
        i.show(Tab::Music);
        i.tune_click(Key(Part::Tune, "prev", 1));
        i.heard(&song("б", true));
        assert_eq!(i.tune.names, (1.0, -1.0), "назад: въезжает слева");
        i.tune_slid(SEEK, 0.5, false);
        assert_eq!(i.tune.seek, Some(30.0));
        i.tune_slid(SEEK, 0.5, true);
        assert!(i.tune.seek.is_none() && (i.tune.song.place(unix()) - 30.0).abs() < 1.0);
        i.toggle();
        assert!(!i.playing && !i.tune.song.playing && i.tune.rest.b == 0.9);
        assert!(!i.due.iter().any(|d| d.0 == Due::Own(Part::Tune, 0)), "на паузе время стоит, просыпаться незачем");
    }
}
