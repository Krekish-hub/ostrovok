//! Встроенная история выпусков. Только собственный CHANGELOG на момент сборки, без сети и файлов пользователя.
use super::ui::{fade, Key, Kind, Part, Roller, PLAIN};
use super::*;
use crate::paint::{r, R, S, TEXT};
use std::sync::OnceLock;

const LOG: &str = include_str!("../../CHANGELOG.md");
const BODY: S = S { lines: 0, ..TEXT };
const SMALL: S = TEXT.size(115);
const HEIGHT: f32 = 281.0;
const ROW: f32 = 38.0;
const LIST_VIEW: f32 = HEIGHT - 84.0;

#[derive(Debug)]
struct Release<'a> {
    version: &'a str,
    number: [u32; 3],
    date: &'a str,
    items: Vec<&'a str>,
}

/// Заголовок с номером версии, необязательная дата или подпись. Оригинальные строки не переводим и не исполняем.
fn heading(line: &str) -> Option<Release<'_>> {
    let line = line.strip_prefix("## ")?.trim();
    let end = line.find(char::is_whitespace).unwrap_or(line.len());
    let version = line[..end].strip_prefix('v').unwrap_or(&line[..end]);
    let mut parts = version.split('.').map(|s| s.parse().ok());
    let number = [parts.next()??, parts.next()??, parts.next()??];
    if parts.next().is_some() {
        return None;
    }
    Some(Release { version, number, date: line[end..].trim(), items: Vec::new() })
}

/// Очень длинную строку не отдаём DirectWrite целиком: разбиваем по границам символов и слов.
fn push_text<'a>(items: &mut Vec<&'a str>, mut line: &'a str) {
    const MAX: usize = 4096;
    while line.len() > MAX {
        let mut cut = MAX;
        while !line.is_char_boundary(cut) { cut -= 1; }
        if let Some(at) = line[..cut].rfind(char::is_whitespace).filter(|n| *n > cut / 2) { cut = at; }
        items.push(line[..cut].trim_end());
        line = line[cut..].trim_start();
    }
    if !line.is_empty() { items.push(line); }
}

fn parse(text: &str) -> Vec<Release<'_>> {
    let mut all = Vec::new();
    let mut open = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with("## ") {
            open = heading(line).map(|release| { all.push(release); all.len() - 1 });
        } else if let Some(n) = open {
            if !line.is_empty() {
                // Markdown здесь обычный текст, включая ссылки и пути, а не действие.
                push_text(&mut all[n].items, line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(line));
            }
        }
    }
    all.sort_by_key(|r| std::cmp::Reverse(r.number));
    all
}

fn releases() -> &'static [Release<'static>] {
    static ALL: OnceLock<Vec<Release<'static>>> = OnceLock::new();
    ALL.get_or_init(|| parse(LOG))
}

fn initial(all: &[Release<'_>], version: &str) -> usize {
    all.iter().position(|r| r.version == version).unwrap_or(0)
}

#[cfg(test)]
pub(super) fn longest_release() -> usize {
    releases().iter().enumerate().max_by_key(|(_, r)| r.items.iter().map(|t| t.len()).sum::<usize>()).map_or(0, |(n, _)| n)
}

#[derive(Default)]
pub(super) struct History {
    selected: usize,
    listing: bool,
    roll: Roller,
    measured: Option<(usize, u32, u32, Vec<f32>)>,
}

impl History {
    fn select(&mut self, n: usize, total: usize) {
        if n < total {
            self.selected = n;
            self.listing = false;
            self.roll = Roller::default();
            self.measured = None;
        }
    }

    fn list(&mut self, total: usize, view: f32) {
        self.listing = true;
        self.roll.home();
        self.roll.fit(total as f32 * ROW - view);
        self.roll.reveal(self.selected as f32 * ROW, (self.selected + 1) as f32 * ROW, view);
    }
}

impl Isle {
    pub(super) fn history_tall(&self) -> f32 { HEIGHT }

    pub(super) fn history_open(&mut self) {
        self.history = History::default();
        self.history.select(initial(releases(), crate::update::VERSION), releases().len());
    }

    pub(super) fn history_click(&mut self, k: Key) {
        let count = releases().len();
        match k.1 {
            "all" if !self.history.listing => self.history.list(count, LIST_VIEW),
            "top" if self.history.listing => self.history.roll.home(),
            "bottom" if self.history.listing => self.history.roll.turn(count as f32 * ROW),
            "row" if self.history.listing => self.history.select(k.2, count),
            "newer" if !self.history.listing && self.history.selected > 0 => self.history.select(self.history.selected - 1, count),
            "older" if !self.history.listing && self.history.selected + 1 < count => self.history.select(self.history.selected + 1, count),
            _ => {}
        }
    }

    pub(super) fn history_scroll(&mut self, d: f32) {
        self.history.roll.turn(-d * 48.0 / 120.0);
    }

    pub(super) fn history_step(&mut self, dt: f32) -> bool {
        self.scene == Open && self.tab == Tab::History && self.history.roll.step(if self.still { 1.0 } else { dt })
    }

    pub(super) fn history_page(&mut self, p: &mut Paint, a: R) {
        let all = releases();
        let Some(release) = all.get(self.history.selected) else {
            p.text(t!("Нет записей о выпусках", "No release notes"), TEXT.mid(), a, DIM);
            return;
        };
        let key = |n| Key(Part::History, n, 0);
        p.text(t!("История улучшений", "Release history"), TEXT.size(150).bold(), r(a.x, a.y, a.w, 23.0), INK);
        p.text(t!("Записи из установленной версии · без сети", "Original Russian notes · offline"), SMALL, r(a.x, a.y + 23.0, a.w, 18.0), DIM);
        if self.history.listing {
            let view = r(a.x, a.y + 46.0, a.w, LIST_VIEW);
            self.history_list(p, view, all);
            let y = a.y + HEIGHT - 32.0;
            self.pill(p, key("top"), r(a.x, y, 108.0, 27.0), t!("Новые", "Newest"), PLAIN);
            self.pill(p, key("bottom"), r(a.right() - 108.0, y, 108.0, 27.0), t!("Первые", "Oldest"), PLAIN);
            p.text(&f!("Выпусков: {}", "Releases: {}", all.len()), SMALL.mid(), r(a.x + 115.0, y, a.w - 230.0, 27.0), DIM);
            return;
        }
        // Версию и управление оставляем на виду, пока прокручивается длинный текст.
        self.pill(p, key("all"), r(a.right() - 114.0, a.y + 45.0, 114.0, 26.0), t!("Все версии", "All versions"), PLAIN);
        let label = format!("v{}", release.version);
        p.text(&label, TEXT.size(170).bold(), r(a.x, a.y + 44.0, 118.0, 28.0), INK);
        if release.version == crate::update::VERSION {
            p.text(t!("Установлена", "Installed"), SMALL.bold(), r(a.x + 120.0, a.y + 44.0, 110.0, 28.0), self.look.shelf);
        }
        let view = r(a.x, a.y + 79.0, a.w, HEIGHT - 117.0);
        self.history_body(p, view, release);
        let y = a.y + HEIGHT - 32.0;
        let at = format!("{} / {}", self.history.selected + 1, all.len());
        p.text(&at, SMALL.mid().num(), r(a.x + 119.0, y, a.w - 238.0, 27.0), DIM);
        if self.history.selected > 0 {
            self.pill(p, key("newer"), r(a.x, y, 108.0, 27.0), t!("‹ Новее", "‹ Newer"), PLAIN);
        } else {
            p.text(t!("‹ Новее", "‹ Newer"), SMALL.mid(), r(a.x, y, 108.0, 27.0), fade(DIM, 0.5));
        }
        if self.history.selected + 1 < all.len() {
            self.pill(p, key("older"), r(a.right() - 108.0, y, 108.0, 27.0), t!("Старее ›", "Older ›"), PLAIN);
        } else {
            p.text(t!("Старее ›", "Older ›"), SMALL.mid(), r(a.right() - 108.0, y, 108.0, 27.0), fade(DIM, 0.5));
        }
    }

    fn history_list(&mut self, p: &mut Paint, view: R, all: &[Release<'_>]) {
        let key = Key(Part::History, "list", 0);
        let more = all.len() as f32 * ROW - view.h;
        self.history.roll.fit(more);
        self.ui.view = Some(view);
        self.ui.hit(view, key, Kind::Scroll);
        let shift = p.snap(self.history.roll.x());
        p.clip(view);
        for (n, release) in all.iter().enumerate() {
            let b = r(view.x, view.y + n as f32 * ROW - shift, view.w, ROW - 4.0);
            if b.bottom() <= view.y || b.y >= view.bottom() { continue; }
            let k = Key(Part::History, "row", n);
            self.ui.hit(b, k, Kind::Push);
            let hot = self.ui.warm(k);
            p.fill(b, 10.0, fade(FILL, 0.4 + 0.6 * hot));
            p.text(release.version, TEXT.bold().num(), r(b.x + 10.0, b.y, 90.0, b.h), INK);
            let label = if release.version == crate::update::VERSION { t!("Установлена", "Installed").into() } else { f!("Пунктов: {}", "Changes: {}", release.items.len()) };
            p.text(&label, SMALL.right(), r(b.x + 100.0, b.y, b.w - 130.0, b.h), if release.version == crate::update::VERSION { self.look.shelf } else { DIM });
            p.icon(super::knobs::NEXT, r(b.right() - 22.0, b.mid().1 - 7.0, 14.0, 14.0), DIM, 1.8);
        }
        p.unclip();
        self.ui.view = None;
        self.thumb(p, key, view, more, shift);
    }

    fn history_body(&mut self, p: &mut Paint, view: R, release: &Release<'_>) {
        let key = Key(Part::History, "body", 0);
        let w = view.w - 24.0;
        let selected = self.history.selected;
        let lines = || (!release.date.is_empty()).then_some(release.date).into_iter().chain(release.items.iter().copied());
        let sig = (selected, w.to_bits(), p.scale.to_bits());
        if self.history.measured.as_ref().is_none_or(|m| (m.0, m.1, m.2) != sig) {
            let sizes = lines().map(|t| p.measure(t, BODY, w).1.ceil() + 4.0).collect();
            self.history.measured = Some((sig.0, sig.1, sig.2, sizes));
        }
        let sizes = &self.history.measured.as_ref().unwrap().3;
        let total: f32 = sizes.iter().map(|h| h + 8.0).sum();
        let more = total - view.h;
        self.history.roll.fit(more);
        self.ui.hit(view, key, Kind::Scroll);
        let shift = p.snap(self.history.roll.x());
        let mut y = view.y - shift;
        p.clip(view);
        for (t, h) in lines().zip(sizes) {
            if y + h > view.y && y < view.bottom() {
                p.fill(r(view.x + 3.0, y + 7.0, 4.0, 4.0), 2.0, self.look.shelf);
                p.text(t, BODY, r(view.x + 15.0, y, w, *h), INK);
            }
            y += h + 8.0;
        }
        p.unclip();
        if sizes.is_empty() {
            p.text(t!("Для этой версии нет записей", "No notes for this version"), TEXT.mid(), view, DIM);
        }
        self.thumb(p, key, view, more, shift);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_full_changelog_and_current_version() {
        let all = releases();
        assert_eq!(all.len(), LOG.lines().filter(|l| l.starts_with("## ")).count());
        let mut original = Vec::new();
        for line in LOG.lines().filter_map(|l| l.strip_prefix("- ")) { push_text(&mut original, line); }
        assert_eq!(all.iter().flat_map(|r| r.items.iter().copied()).collect::<Vec<_>>(), original);
        assert!(all.windows(2).all(|p| p[0].number > p[1].number));
        assert_eq!(all[initial(all, crate::update::VERSION)].version, crate::update::VERSION);
        assert_eq!(all.last().unwrap().version, "1.1.0");
    }

    #[test]
    fn history_parser_handles_dates_malformed_and_long_text() {
        let long = "word ".repeat(700);
        let source = format!("# changes\n## 1.2.0 2027-01-01\r\n- first\r\n   continuation\n## invalid\n- ignored\n## v2.1.0\n* [read](https://example.invalid)\n- {long}\n");
        let all = parse(&source);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].version, "2.1.0");
        assert_eq!(all[0].items, ["[read](https://example.invalid)", long.trim_end()]);
        assert_eq!(all[1].date, "2027-01-01");
        assert_eq!(all[1].items, ["first", "continuation"]);
        assert_eq!(initial(&all, "1.2.0"), 1);
        assert_eq!(initial(&all, "0.0.0"), 0);
        assert!(parse("# no versions\n## bad\n- nothing").is_empty());
        let giant = "🙂 ".repeat(8_000);
        let mut chunks = Vec::new();
        push_text(&mut chunks, giant.trim_end());
        assert!(chunks.len() > 1 && chunks.iter().all(|t| t.len() <= 4096));
        assert_eq!(chunks.join(" "), giant.trim_end());
    }

    #[test]
    fn history_navigation_preserves_settings() {
        let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale: 1.0, covered: false }, &Map::new(), Box::new(|_| {}), true);
        let before = i.keep.clone();
        i.show(Tab::Settings);
        i.show(Tab::Report);
        i.clicked(Key(Part::Options, "to", Tab::History as usize));
        assert_eq!((i.tab, i.from), (Tab::History, Tab::Report));
        let first = i.history.selected;
        i.clicked(Key(Part::History, "older", 0));
        assert_eq!(i.history.selected, first + 1);
        i.clicked(Key(Part::History, "all", 0));
        assert!(i.history.listing);
        i.clicked(Key(Part::History, "row", releases().len() - 1));
        assert!(!i.history.listing && i.history.selected == releases().len() - 1);
        i.clicked(Key(Part::History, "older", 0));
        assert_eq!(i.history.selected, releases().len() - 1);
        i.clicked(Key(Part::Nav, "back", 0));
        assert_eq!((i.tab, i.from), (Tab::Report, Tab::Settings));
        assert_eq!(i.keep, before);
    }
}
