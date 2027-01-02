//! Итоги по дням из журнала: журнал в отчёт целиком не влезает, а медленный рост виден только на длинном отрезке.
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Сколько последних дней считаем.
const DAYS: usize = 4;

#[derive(Default)]
struct Sum {
    notes: u32,
    load: f32,
    most: f32,
    memory: f32,
    frames: f32,
    late: f32,
    jerks: f32,
    worst: f32,
    /// Число тайм-аутов ожидания экрана.
    missed: f32,
    legacy_queue: Option<u32>,
    dxgi: super::Dxgi,
    video: f32,
}

/// Число сразу после слова.
fn after(line: &str, word: &str) -> Option<f32> {
    let t = &line[line.find(word)? + word.len()..];
    let end = t.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(t.len());
    t[..end].trim_end_matches('.').parse().ok()
}

fn count(line: &str, field: &str) -> Option<u64> {
    line.split_once(field)?.1.split(',').next()?.split_whitespace().next()?.parse().ok()
}

/// Новая строка явно указывает покрытие. Старые/обрезанные строки не
/// позволяют восстановить распределение максимума по двум наблюдениям.
fn full_split(line: &str, samples: u64) -> bool {
    line.split_once("DXGI разбивка ").and_then(|(_, tail)| tail.split(',').next())
        .and_then(|value| value.trim().split_once(" из "))
        .is_some_and(|(split, total)| split.parse::<u64>().ok() == Some(samples)
            && total.parse::<u64>().ok() == Some(samples) && samples > 0)
}

fn exact_count(line: &str, field: &str) -> Option<u64> {
    line.split_once(field)?.1.split(',').next()?.trim().parse().ok()
}

/// The raw field must itself be explicitly present in a complete new split.
fn exact_raw(line: &str) -> Option<Option<u32>> {
    let value = line.split_once("DXGI разность ")?.1.split(',').next()?.trim();
    if value == "неизвестна" { Some(None) }
    else { value.strip_prefix("до ")?.strip_suffix(" (не очередь)")?.parse().ok().map(Some) }
}
/// None = нет/некорректное поле; Some(None) = явно нет наблюдений.
fn split_gap(line: &str, field: &str) -> Option<Option<u32>> {
    let value = line.split_once(field)?.1.split(',').next()?.trim();
    if value == "нет в разбивке" { Some(None) }
    else { value.strip_prefix("до ")?.parse().ok().map(Some) }
}
/// День, кто пишет и что.
fn parts(line: &str) -> Option<(&str, &str, &str)> {
    let (day, rest) = line.trim_end().split_once(' ')?;
    let (who, what) = rest.split_once(' ')?.1.split_once(": ")?;
    Some((day, who, what))
}

pub fn sums(log: &str) -> String {
    let mut days: Vec<(&str, BTreeMap<&str, Sum>)> = Vec::new();
    for (day, who, what) in log.lines().filter_map(parts) {
        if days.last().is_none_or(|d| d.0 != day) {
            days.push((day, BTreeMap::new()));
        }
        let Some((_, all)) = days.last_mut() else { continue };
        if let Some(load) = what.strip_prefix("нагрузка ").and_then(|_| after(what, "нагрузка ")) {
            let s = all.entry(who).or_default();
            (s.notes, s.load, s.most) = (s.notes + 1, s.load + load, s.most.max(load));
            s.memory = s.memory.max(after(what, ", память ").unwrap_or(0.0));
            s.video = s.video.max(after(what, "видеопамять ").unwrap_or(0.0));
        } else if let Some((name, _)) = what.strip_prefix("плавность, ").and_then(|t| t.split_once(':')) {
            let s = all.entry(name).or_default();
            let n = |word| after(what, word).unwrap_or(0.0);
            (s.frames, s.late, s.jerks, s.worst) = (s.frames + n("кадров "), s.late + n("опоздало "), s.jerks + n("рывков "), s.worst.max(n("худший ")));
            s.missed += n("не ответил ");
            let maximum = |field| count(what, field).and_then(|v| u32::try_from(v).ok());
            s.legacy_queue = s.legacy_queue.max(maximum("в очереди до "));
            let raw = maximum("DXGI разность до ");
            let samples = count(what, "DXGI выборок ").unwrap_or(0);
            let repeated = count(what, "DXGI повторов ").unwrap_or(0);
            let unavailable = count(what, "DXGI недоступно ").unwrap_or(0);
            let resets = count(what, "DXGI несопоставимо ").unwrap_or(0);
            s.dxgi.max_gap = s.dxgi.max_gap.max(raw);
            s.dxgi.samples += samples;
            s.dxgi.repeated += repeated;
            s.dxgi.unavailable += unavailable;
            s.dxgi.resets += resets;
            // Old lines only know the raw max. Never infer which sample produced
            // it, even when all reported samples were repeated. Accept a split
            // only if a real new line accounts for its complete sample set.
            let without = split_gap(what, "DXGI без обнаруженного повтора ");
            let repeat = split_gap(what, "DXGI при повторе ");
            let other = repeated.checked_add(unavailable).and_then(|n| n.checked_add(resets))
                .and_then(|n| samples.checked_sub(n));
            if let (Some(without), Some(repeat), Some(other)) = (without, repeat, other) {
                if full_split(what, samples) && (other > 0) == without.is_some()
                    && (repeated > 0) == repeat.is_some() && without.max(repeat) == raw
                    && exact_raw(what) == Some(raw)
                    && [("DXGI выборок ", samples), ("DXGI повторов ", repeated),
                        ("DXGI недоступно ", unavailable), ("DXGI несопоставимо ", resets)]
                        .iter().all(|(field, n)| exact_count(what, field) == Some(*n)) {
                    s.dxgi.split_samples += samples;
                    s.dxgi.max_without_repeat = s.dxgi.max_without_repeat.max(without);
                    s.dxgi.max_repeated = s.dxgi.max_repeated.max(repeat);
                }
            }
        }
    }
    let mut out = String::new();
    for (day, all) in days.iter().skip(days.len().saturating_sub(DAYS)).filter(|d| !d.1.is_empty()) {
        let _ = writeln!(out, "Итоги {day}");
        for (who, s) in all {
            let mut says = Vec::new();
            if s.notes > 0 {
                let video = if s.video > 0.0 { format!(", видеопамять до {:.0} МБ", s.video) } else { String::new() };
                says.push(format!("{:.1} % ядра в среднем, до {:.1}, память до {:.0} МБ{video}, записей {}", s.load / s.notes as f32, s.most, s.memory, s.notes));
            }
            if s.frames > 0.0 {
                let missed = if s.missed > 0.0 { format!(", экран не ответил {:.0}", s.missed) } else { String::new() };
                let legacy = s.legacy_queue.map_or_else(String::new, |n| format!(", старое поле очереди (непроверено) до {n}"));
                let dxgi = s.dxgi.text();
                says.push(format!("кадров {:.0}, опоздало {:.1} %, рывков {:.0}, худший {:.0} мс{missed}{legacy}{dxgi}", s.frames, s.late * 100.0 / s.frames, s.jerks, s.worst));
            }
            let _ = writeln!(out, "  {who}: {}", says.join("; "));
        }
    }
    out
}

/// Одинаковые записи подряд занимают место в отчёте: оставляем первую и число.
pub fn pack(log: &str) -> String {
    let mut out = String::with_capacity(log.len());
    let (mut last, mut more) = ("", 0);
    let close = |out: &mut String, more: u32| if more > 0 { let _ = writeln!(out, "  и ещё {more} таких же"); };
    for line in log.lines() {
        // дата и время занимают первые два слова
        let what = line.splitn(3, ' ').nth(2).unwrap_or(line);
        if !what.is_empty() && what == last {
            more += 1;
            continue;
        }
        close(&mut out, more);
        (last, more) = (what, 0);
        out += line;
        out.push('\n');
    }
    close(&mut out, more);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts() {
        let log = "24.12 10:00:00 обои: нагрузка 2.0 % ядра, кадров 10, память 80 МБ, дескрипторов 1\r\n\
            25.12 11:14:32 обои: нагрузка 18.0 % ядра, память 81 МБ, дескрипторов 365\r\n\
            25.12 11:24:32 обои: нагрузка 42.0 % ядра, память 85 МБ, дескрипторов 363\r\n\
            25.12 11:24:33 островок: плавность, док: кадров 100, опоздало 2 (2.0 %), рывков 1, худший 63 мс, рисование 0.6 мс в среднем, до 3\r\n\
            25.12 11:25:33 островок: плавность, док: кадров 300, опоздало 2 (0.7 %), рывков 0, худший 7 мс, рисование 0.6 мс в среднем, до 3\r\n\
            25.12 11:26:00 островок: закрылся\r\nобрывок\r\n";
        assert_eq!(sums(log), "Итоги 24.12\n  обои: 2.0 % ядра в среднем, до 2.0, память до 80 МБ, записей 1\nИтоги 25.12\n  док: кадров 400, опоздало 1.0 %, рывков 1, худший 63 мс\n  обои: 30.0 % ядра в среднем, до 42.0, память до 85 МБ, записей 2\n");
        assert_eq!(sums(""), "");
        let log = "27.12 0:00:00 островок: нагрузка 2.0 % ядра, кадров 10, память 80 МБ, видеопамять 210 МБ, дескрипторов 1\r\n\
            27.12 0:00:01 островок: плавность, островок: кадров 100, опоздало 2 (2.0 %), рывков 1, худший 63 мс, в худшем экран 60, рисование 0.6 мс в среднем, до 2, экран не ответил 3, в очереди до 5\r\n\
            27.12 0:10:01 островок: плавность, островок: кадров 100, опоздало 0 (0.0 %), рывков 0, худший 6 мс, рисование 0.6 мс в среднем, до 2, экран не ответил 1, в очереди до 3\r\n";
        assert_eq!(sums(log), "Итоги 27.12\n  островок: 2.0 % ядра в среднем, до 2.0, память до 80 МБ, видеопамять до 210 МБ, записей 1; кадров 200, опоздало 1.0 %, рывков 1, худший 63 мс, экран не ответил 4, старое поле очереди (непроверено) до 5\n");
    }

    #[test]
    fn dxgi_reports_missing_zero_and_repeated_without_hiding_jerks() {
        use crate::paint::present::Sample;
        let mut f = super::super::Frames { all: 10, jerk: 1, late: 2, worst: 75.0, missed: 3, ..Default::default() };
        assert!(!f.text("док").contains("DXGI"));
        f.dxgi.record(Sample::Unavailable);
        f.dxgi.record(Sample::Reset);
        let mut log = format!("27.12 0:01 островок: {}\n", f.text("док"));
        assert!(sums(&log).ends_with("DXGI разность неизвестна, DXGI выборок 2, DXGI повторов 0, DXGI недоступно 1, DXGI несопоставимо 1, DXGI разбивка 2 из 2, DXGI без обнаруженного повтора нет в разбивке, DXGI при повторе нет в разбивке\n"));
        let mut next = super::super::Frames { all: 10, ..Default::default() };
        next.dxgi.record(Sample::Observed { gap: 0, repeated: false });
        next.dxgi.record(Sample::Observed { gap: 0, repeated: true });
        log += &format!("27.12 0:02 островок: {}\n", next.text("док"));
        log += "27.12 0:03 островок: плавность, док: кадров 20, в очереди до 9\n";
        assert_eq!(sums(&log), "Итоги 27.12\n  док: кадров 40, опоздало 5.0 %, рывков 1, худший 75 мс, экран не ответил 3, старое поле очереди (непроверено) до 9, DXGI разность до 0 (не очередь), DXGI выборок 4, DXGI повторов 1, DXGI недоступно 1, DXGI несопоставимо 1, DXGI разбивка 4 из 4, DXGI без обнаруженного повтора до 0, DXGI при повторе до 0\n");
        next.dxgi.record(Sample::Observed { gap: 7, repeated: true });
        next.dxgi.record(Sample::Observed { gap: 1, repeated: false });
        let first = format!("27.12 0:00 островок: {}\n", next.text("док"));
        assert!(sums(&(first + &log)).contains("DXGI разность до 7 (не очередь), DXGI выборок 8, DXGI повторов 3"));
    }

    #[test]
    fn repeated_dxgi_snapshot_preserves_large_difference_and_real_jerks() {
        use crate::paint::present::{Counts, Tracker};
        let tracker = Tracker::default();
        let mut f = super::super::Frames { all: 100, late: 1, jerk: 1, worst: 90.0, missed: 2, ..Default::default() };
        for gap in [1030, 1510, 1766] {
            f.dxgi.record(tracker.observe(Some(Counts {
                submitted: 10 + gap, presented: 10, refresh: 20, sync_refresh: 21, qpc: 100,
            })));
        }
        let raw = f.text("док");
        let report = sums(&format!("27.12 0:00 островок: {raw}\n"));
        assert!(report.contains("опоздало 1.0 %, рывков 1, худший 90 мс, экран не ответил 2"));
        assert!(report.contains("DXGI разность до 1766 (не очередь), DXGI выборок 3, DXGI повторов 2"));
        assert!(report.contains("DXGI разбивка 3 из 3, DXGI без обнаруженного повтора до 1030, DXGI при повторе до 1766"));
        assert!(!raw.contains("в очереди до"));
        let mut f = super::super::Frames { all: 1, ..Default::default() };
        f.dxgi.record(crate::paint::present::Sample::Observed { gap: u32::MAX, repeated: false });
        assert!(sums(&format!("27.12 0:01 островок: {}\n", f.text("док"))).contains("DXGI разность до 4294967295 (не очередь)"));
    }

    #[test]
    fn all_repeat_interval_and_no_false_freshness() {
        use crate::paint::present::{Counts, Tracker};
        let t = Tracker::default();
        let counts = |gap: u32| Counts { submitted: 10 + gap, presented: 10, refresh: 2, sync_refresh: 3, qpc: 100 };
        let _ = t.observe(Some(counts(12800))); // baseline in previous reporting interval
        let mut f = super::super::Frames { all: 250, late: 1, worst: 21.0, ..Default::default() };
        for gap in [12890, 13210, 14650] { f.dxgi.record(t.observe(Some(counts(gap)))); }
        let report = sums(&format!("02.01 12:44:45 островок: {}\n", f.text("островок")));
        assert!(report.contains("кадров 250, опоздало 0.4 %, рывков 0, худший 21 мс"));
        assert!(report.contains("DXGI разность до 14650 (не очередь), DXGI выборок 3, DXGI повторов 3"));
        assert!(report.contains("DXGI разбивка 3 из 3, DXGI без обнаруженного повтора нет в разбивке, DXGI при повторе до 14650"));
        // Missing data clears comparison history. The next baseline is not a
        // detected repeat, but is not guaranteed fresh either.
        f.dxgi.record(t.observe(None));
        f.dxgi.record(t.observe(Some(counts(14778))));
        assert!(f.text("островок").contains("DXGI разбивка 5 из 5, DXGI без обнаруженного повтора до 14778, DXGI при повторе до 14650"));
    }

    #[test]
    fn mixed_old_and_new_provenance_never_guesses_historical_maximum() {
        use crate::paint::present::Sample;
        let historical = "02.01 11:44:45 островок: плавность, островок: кадров 250, опоздало 0 (0.0 %), рывков 0, худший 16 мс, рисование 0.3 мс в среднем, до 1, DXGI разность до 12890 (не очередь), DXGI выборок 9, DXGI повторов 9, DXGI недоступно 0, DXGI несопоставимо 0\n";
        let old = sums(historical);
        assert!(old.contains("DXGI разность до 12890 (не очередь), DXGI выборок 9, DXGI повторов 9"));
        assert!(old.contains("DXGI разбивка неизвестна"));
        assert!(!old.contains("DXGI при повторе до"));
        let mut f = super::super::Frames { all: 50, late: 2, jerk: 1, worst: 91.0, missed: 1, ..Default::default() };
        f.dxgi.record(Sample::Observed { gap: 0, repeated: false });
        f.dxgi.record(Sample::Observed { gap: 7, repeated: true });
        let new = format!("02.01 12:00:00 островок: {}\n", f.text("островок"));
        let mixed = sums(&(historical.to_owned() + &new));
        assert!(mixed.contains("кадров 300, опоздало 0.7 %, рывков 1, худший 91 мс, экран не ответил 1"));
        assert!(mixed.contains("DXGI разность до 12890 (не очередь), DXGI выборок 11, DXGI повторов 10"));
        assert!(mixed.contains("DXGI разбивка 2 из 11, DXGI без обнаруженного повтора до 0, DXGI при повторе до 7"));
        // Malformed split or non-partitioning maxima: preserve old counters
        // and raw max, but never claim coverage. Unknown labels don't collide.
        for bad in [new.replace("DXGI разбивка 2", "DXGI разбивка 3"),
            new.replace("DXGI разбивка 2 из 2", "DXGI разбивка 2 из 99"),
            new.replace("DXGI повторов 1", "DXGI повторов неизвестно"),
            new.replace("DXGI при повторе до 7", "DXGI при повторе до 8"),
            new.replace("DXGI повторов 1", "DXGI повторов 1 непроверено"),
            new.replace("DXGI без обнаруженного повтора до 0", "DXGI неизвестное поле до 0")] {
            let result = sums(&bad);
            assert!(result.contains("DXGI разность до 7 (не очередь), DXGI выборок 2"));
            assert!(result.contains("DXGI разбивка неизвестна"));
        }
        let mut f = super::super::Frames { all: 1, ..Default::default() };
        f.dxgi.record(Sample::Observed { gap: u32::MAX, repeated: true });
        assert!(sums(&format!("02.01 12:00:00 островок: {}\n", f.text("островок"))).contains("DXGI при повторе до 4294967295"));
    }

    #[test]
    fn unavailable_split_requires_explicit_raw_unknown() {
        use crate::paint::present::Sample;
        let mut f = super::super::Frames { all: 2, ..Default::default() };
        f.dxgi.record(Sample::Unavailable);
        f.dxgi.record(Sample::Reset);
        let new = format!("02.01 12:00:00 островок: {}\n", f.text("островок"));
        assert!(sums(&new).contains("DXGI разбивка 2 из 2"));
        for bad in [new.replace("DXGI разность неизвестна, ", ""),
            new.replace("DXGI разность неизвестна", "DXGI разность повреждена")] {
            let result = sums(&bad);
            assert!(result.contains("DXGI разность неизвестна, DXGI выборок 2, DXGI повторов 0, DXGI недоступно 1, DXGI несопоставимо 1"));
            assert!(result.contains("DXGI разбивка неизвестна"));
        }
    }

    #[test]
    fn packs() {
        assert_eq!(pack("25.12 1:00 а: б\r\n25.12 1:01 а: б\r\n25.12 1:02 а: б\r\n25.12 1:03 а: в\r\n"), "25.12 1:00 а: б\n  и ещё 2 таких же\n25.12 1:03 а: в\n");
    }
}
