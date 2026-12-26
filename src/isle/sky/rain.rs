//! «Скоро дождь»: карточка перед осадками. Сама ничего не спрашивает: четверти часа приходят вместе с прогнозом.
//! Настоящие четверти у службы только для Центральной Европы и Северной Америки, для остальных мест она высчитывает их
//! из почасового прогноза. Поэтому минут до дождя не обещаем, а время говорим примерно.
use super::*;
use crate::bar::when::Moment;
use crate::isle::launch::when;

/// Четверть часа, мс.
const PART: f64 = 900e3;
/// За сколько предупреждать, и когда уже поздно, мс.
const EARLY: f64 = 30.0 * 60e3;
const LATE: f64 = 4.0 * 60e3;
/// Об одном дожде говорим один раз: прогноз двигает его начало туда и сюда.
const ONCE: f64 = 3.0 * 3600e3;
/// С какой четверти считать, что пошёл, и сколько за час ещё не стоит беспокойства, мм.
const DROP: f32 = 0.1;
const FEW: f32 = 0.3;
/// Столбики справа: два часа.
const BARS: usize = 8;
const BAR: f32 = 5.0;
const GAP: f32 = 4.0;
const TALL: f32 = 28.0;
const TEXTS: f32 = 70.0;

/// Осадки за четверть часа.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wet {
    /// Начало четверти, мс от 1.1.1970.
    at: f64,
    mm: f32,
    code: u32,
}

impl Wet {
    pub(super) fn read(v: &Value) -> Option<Wet> {
        Some(Wet { at: v[0].as_f64()?, mm: v[1].as_f64().filter(|m| (0.0..500.0).contains(m))? as f32, code: v[2].as_u64().unwrap_or(0) as u32 })
    }
}

/// Осадки, которые вот-вот начнутся.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Soon {
    at: f64,
    /// Когда кончатся, если прогноз так далеко видит.
    end: Option<f64>,
    code: u32,
}

/// Что надвигается. None: сухо, уже идёт или только покапает.
fn soon(wet: &[Wet], unix: f64) -> Option<Soon> {
    let all = &wet[wet.iter().position(|w| w.at + PART > unix)?..];
    let from = all.iter().position(|w| w.mm >= DROP).filter(|n| *n > 0)?;
    let hour = &all[from..all.len().min(from + 4)];
    if hour.iter().map(|w| w.mm).sum::<f32>() < FEW {
        return None;
    }
    // гроза важнее гололёда, гололёд важнее снега, а просто дождь последний
    let rank = |w: &&Wet| match (meaning(w.code).0, w.code) {
        (Kindly::Storm, _) => 4,
        (_, 56 | 57 | 66 | 67) => 3,
        (Kindly::Snow, _) => 2,
        (Kindly::Rain, _) => 1,
        _ => 0,
    };
    let code = hour.iter().filter(|w| w.mm >= DROP).max_by_key(rank).filter(|w| rank(w) > 0).map_or(61, |w| w.code);
    // четверть без капли между двумя мокрыми ещё не конец
    let end = (from + 1..all.len().saturating_sub(1)).find(|n| all[*n].mm < DROP && all[*n + 1].mm < DROP).map(|n| all[n].at);
    Some(Soon { at: all[from].at, end, code })
}

#[derive(Default)]
pub(super) struct Rain {
    /// Про осадки с таким началом уже сказали.
    told: f64,
    title: &'static str,
    text: String,
    code: u32,
    bars: Vec<f32>,
    wide: f32,
}

impl Isle {
    /// Выключатель стоит рядом с остальными плашками, но без погоды он ни к чему.
    pub(in crate::isle) fn rain_on(&self) -> bool {
        self.sky_on() && self.flag("rain", true)
    }

    fn rain_soon(&self) -> Option<Soon> {
        let n = self.sky_now().filter(|_| self.rain_on())?;
        // по модели сухо, а на деле уже идёт
        let falls = matches!(meaning(n.code).0, Kindly::Rain | Kindly::Snow | Kindly::Storm);
        soon(&n.wet, unix()).filter(|s| !falls && (s.at - self.sky.rain.told).abs() > ONCE)
    }

    /// Пришёл свежий прогноз или щёлкнули выключатель: когда сказать.
    pub(in crate::isle) fn rain_plan(&mut self) {
        self.never(Due::Own(Part::Sky, RAIN));
        if let Some(s) = self.rain_soon() {
            self.later(Due::Own(Part::Sky, RAIN), ((s.at - unix() - EARLY) / 1e3).max(0.0));
        }
    }

    pub(super) fn rain_due(&mut self) {
        let Some(s) = self.rain_soon() else { return };
        let left = s.at - unix();
        if left < LATE {
            return;
        }
        // компьютер спал, часы перевели: рано
        if left > EARLY + 60e3 {
            return self.rain_plan();
        }
        // не перебиваем и в «Фокусе» не отвлекаем: подождём
        if self.hover || self.engaged() || self.hushed() || self.spot.covered {
            return self.later(Due::Own(Part::Sky, RAIN), 30.0);
        }
        let Some(wet) = self.sky_now().map(|n| n.wet.clone()) else { return };
        let now = unix();
        let title = match (meaning(s.code).0, s.code) {
            (Kindly::Storm, _) => t!("Скоро гроза", "Thunderstorm soon"),
            (_, 56 | 57 | 66 | 67) => t!("Скоро ледяной дождь", "Freezing rain soon"),
            (Kindly::Snow, _) => t!("Скоро снег", "Snow soon"),
            _ => t!("Скоро дождь", "Rain soon"),
        };
        // часы показываем здешние, с точностью до минуты
        let here = |at: f64| -> Moment { when::moment((when::secs(&self.time()) + ((at - now) / 1e3) as i64 + 30).div_euclid(60) * 60) };
        let text = match s.end {
            Some(end) => f!("Примерно с {} до {}", "From about {} to {}", here(s.at).clock(), here(end).clock()),
            None => f!("Начнётся около {}", "Starts at about {}", here(s.at).clock()),
        };
        let bars = wet.iter().filter(|w| w.at + PART > now).take(BARS).map(|w| w.mm).collect();
        // ширина по словам: у снега и ледяного дождя она разная
        let words = self.p.as_mut().map_or(0.0, |p| p.exact(title, TEXT.size(140).bold()).max(p.exact(&text, TEXT)));
        let wide = (TEXTS + words + 18.0 + BARS as f32 * (BAR + GAP) - GAP + 22.0).ceil().clamp(300.0, 440.0);
        self.sky.rain = Rain { told: s.at, title, text, code: s.code, bars, wide };
        self.popup(Soon, 9.0);
    }

    pub(in crate::isle) fn rain_wide(&self) -> f32 {
        self.sky.rain.wide.max(300.0)
    }

    pub(in crate::isle) fn rain_view(&mut self, p: &mut Paint, a: R) {
        let (t, was, y) = (self.been(Soon), p.alpha, a.mid().1);
        let go = |from: f32, long: f32| bend(OUT, ((t - from) / long).clamp(0.0, 1.0));
        let n = &self.sky.rain;
        let k = go(0.06, 0.6);
        let at = (a.x + 39.0, y + 1.0);
        p.alpha = was * k;
        p.push(at, (0.5 + 0.5 * k, 0.5 + 0.5 * k), (0.0, 0.0));
        glyph(p, n.code, true, at, 42.0, if self.still { None } else { Some(t) });
        p.pop();
        let k = go(0.14, 0.6);
        p.alpha = was * k;
        p.push((a.x, y), (1.0, 1.0), (-12.0 * (1.0 - k), 0.0));
        let right = a.right() - 22.0 - (BARS as f32 * (BAR + GAP) - GAP);
        lines(p, (a.x + TEXTS, y), right - a.x - TEXTS - 8.0, &[(n.title, TEXT.size(140).bold(), INK), (&n.text, TEXT, DIM)]);
        p.pop();
        // столбики поднимаются один за другим
        let tint = if meaning(n.code).0 == Kindly::Snow { WHITE } else { WATER };
        for (i, mm) in n.bars.iter().enumerate() {
            let k = go(0.25 + i as f32 * 0.05, 0.6);
            let full = if *mm < DROP { BAR } else { (BAR + TALL * (mm / 2.5).sqrt().min(1.0)).min(TALL) };
            let h = BAR + (full - BAR) * k;
            p.alpha = was * k;
            p.fill(r(right + i as f32 * (BAR + GAP), y + TALL / 2.0 - h, BAR, h), BAR / 2.0, if *mm < DROP { fade(WHITE, 0.22) } else { tint });
        }
        p.alpha = was;
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::isle;
    use super::*;

    fn wet(all: &[f32], code: u32) -> Vec<Wet> {
        all.iter().enumerate().map(|(n, mm)| Wet { at: n as f64 * PART, mm: *mm, code }).collect()
    }

    #[test]
    fn deciding() {
        let from = |all: &[f32]| soon(&wet(all, 61), 60e3).map(|s| (s.at / PART, s.end.map(|e| e / PART)));
        assert_eq!(from(&[0.0, 0.0, 0.0, 0.0]), None);
        assert_eq!(from(&[0.4, 0.4, 0.0, 0.0]), None, "уже идёт");
        assert_eq!(from(&[0.0, 0.0, 0.1, 0.0, 0.0]), None, "только покапает");
        assert_eq!(from(&[0.0, 0.0, 0.3, 0.5, 0.0, 0.2, 0.0, 0.0, 0.0]), Some((2.0, Some(6.0))), "перерыв в четверть часа не конец");
        assert_eq!(from(&[0.0, 0.3, 0.5, 0.4]), Some((1.0, None)));
        assert_eq!(from(&[]), None);
        // прошедшие четверти не в счёт
        assert!(soon(&wet(&[0.5, 0.0, 0.0, 0.6], 61), PART * 1.5).is_some_and(|s| s.at == PART * 3.0));
        assert_eq!(soon(&wet(&[0.0, 1.0], 61), PART * 9.0), None);
        // самое важное из ближайшего часа; без кода это просто дождь
        let mut all = wet(&[0.0, 0.3, 0.5, 0.4], 61);
        (all[2].code, all[3].code) = (95, 73);
        assert_eq!(soon(&all, 0.0).map(|s| s.code), Some(95));
        assert_eq!([3, 66, 71].map(|c| soon(&wet(&[0.0, 0.5], c), 0.0).unwrap().code), [61, 66, 71]);
    }

    /// Прогноз, в котором через `mins` минут начнётся дождь.
    fn sky(mins: f64) -> Value {
        let from = unix() + mins * 60e3;
        let wet: Vec<Value> = (-8..8).map(|n| json!([from + n as f64 * PART, if (0..3).contains(&n) { 0.6 } else { 0.0 }, 61])).collect();
        json!({"t": "sky", "state": "ok", "v": 9, "feel": 7, "code": 3, "day": true, "wind": 4, "place": "", "at": unix(), "hours": [], "days": [], "wet": wet})
    }

    #[test]
    fn telling() {
        let on = json!({"sky": {"on": true, "auto": true}});
        let fresh = |mins: f64| {
            let mut i = isle(on.clone());
            i.fixed = Moment::of("2026-12-25T18:00:10");
            i.heard(&sky(mins));
            i.now += 0.1;
            i.overdue();
            i
        };
        let mut i = fresh(30.0);
        assert_eq!((i.scene, i.sky.rain.title, i.sky.rain.text.as_str()), (Soon, "Скоро дождь", "Примерно с 18:30 до 19:15"));
        // второй раз про тот же дождь молчим, даже если его начало сдвинулось
        i.unpop();
        i.heard(&sky(25.0));
        i.now += 0.1;
        i.overdue();
        assert_eq!(i.scene, Idle);
        // рано: скажем в свой срок; поздно: уже не скажем
        let i = fresh(90.0);
        let due = i.due.iter().find(|d| d.0 == Due::Own(Part::Sky, RAIN)).unwrap().1 - i.now;
        assert!(i.scene == Idle && (3595.0..3601.0).contains(&due), "{due}");
        assert_eq!(fresh(3.0).scene, Idle);
        // островок раскрыт: подождём, пока закроют
        let mut i = isle(on.clone());
        i.show(Tab::Home);
        i.heard(&sky(28.0));
        i.now += 0.1;
        i.overdue();
        assert_eq!(i.scene, Open);
        i.shut();
        i.now += 31.0;
        i.overdue();
        assert_eq!(i.scene, Soon);
        // выключатель, и без погоды карточки нет
        for keep in [json!({"sky": {"on": true}, "rain": false}), json!({})] {
            let mut i = isle(keep);
            i.heard(&sky(30.0));
            assert!(!i.due.iter().any(|d| d.0 == Due::Own(Part::Sky, RAIN)));
        }
        // служба не дала четвертей, погода всё равно верная
        let mut i = isle(on);
        let mut v = sky(30.0);
        v["wet"] = json!([["x"], 5, [1.0, -4.0, 61]]);
        i.heard(&v);
        assert!(i.sky_now().is_some_and(|n| n.wet.is_empty()));
    }
}
