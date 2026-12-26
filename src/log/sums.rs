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
    /// Экран не отвечал и сколько кадров самое большее стояло в очереди к нему.
    missed: f32,
    queue: f32,
    video: f32,
}

/// Число сразу после слова.
fn after(line: &str, word: &str) -> Option<f32> {
    let t = &line[line.find(word)? + word.len()..];
    let end = t.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(t.len());
    t[..end].trim_end_matches('.').parse().ok()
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
            (s.missed, s.queue) = (s.missed + n("не ответил "), s.queue.max(n("в очереди до ")));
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
                let queue = if s.queue > 0.0 { format!(", в очереди до {:.0}", s.queue) } else { String::new() };
                says.push(format!("кадров {:.0}, опоздало {:.1} %, рывков {:.0}, худший {:.0} мс{missed}{queue}", s.frames, s.late * 100.0 / s.frames, s.jerks, s.worst));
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
        assert_eq!(sums(log), "Итоги 27.12\n  островок: 2.0 % ядра в среднем, до 2.0, память до 80 МБ, видеопамять до 210 МБ, записей 1; кадров 200, опоздало 1.0 %, рывков 1, худший 63 мс, экран не ответил 4, в очереди до 5\n");
    }

    #[test]
    fn packs() {
        assert_eq!(pack("25.12 1:00 а: б\r\n25.12 1:01 а: б\r\n25.12 1:02 а: б\r\n25.12 1:03 а: в\r\n"), "25.12 1:00 а: б\n  и ещё 2 таких же\n25.12 1:03 а: в\n");
    }
}
