//! Загрузки: следим за папкой «Загрузки». Недокачанный файл браузер держит под временным именем, а в конце
//! переименовывает. О новых именах говорит сама Windows, размер спрашиваем, только пока файл растёт.
use super::pace::{left, Pace};
use serde_json::{json, Value};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::CreateEventW;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// Меньше этого раскрывать островок незачем: скажем, только когда скачается.
const BIG: f64 = 5e6;
/// То же о времени: успело скачаться за столько секунд.
const QUICK: f64 = 3.0;
/// Столько секунд не растёт: ждёт. А столько: бросили, больше не показываем.
const WAITS: f64 = 5.0;
const ASLEEP: f64 = 90.0;

const TAILS: [&str; 5] = ["crdownload", "part", "partial", "opdownload", "download"];

/// Имя без хвоста недокачанного и сам хвост. None: файл обычный.
fn half(file: &str) -> Option<(&str, &str)> {
    let (stem, tail) = file.rsplit_once('.')?;
    (!stem.is_empty() && TAILS.iter().any(|t| tail.eq_ignore_ascii_case(t))).then_some((stem, tail))
}

/// Похоже на случайные буквы: «w7NkKHVK». Firefox так называет файл, пока качает.
fn random(s: &str) -> bool {
    s.len() == 8
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        && s.bytes().skip(1).any(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && s.bytes().any(|c| c.is_ascii_lowercase())
        && s.bytes().any(|c| c.is_ascii_uppercase())
}

/// Как файл называется для человека. None: браузер своё имя пока не сказал.
/// `empty`: пустые файлы рядом. Firefox сразу занимает ими настоящее имя.
fn title(file: &str, empty: &[String]) -> Option<String> {
    let (stem, tail) = half(file)?;
    let (name, ext) = stem.rsplit_once('.').unwrap_or((stem, ""));
    if tail.eq_ignore_ascii_case("partial") {
        // «Снег.zip.k3j4h5k.partial»
        let own = ext.len() == 7 && name.contains('.') && ext.bytes().all(|c| c.is_ascii_alphanumeric());
        return Some(if own { name } else { stem }.into());
    }
    if tail.eq_ignore_ascii_case("part") {
        // «Снег.w7NkKHVK.zip.part» или просто «w7NkKHVK.zip.part»
        if let Some((own, _)) = name.rsplit_once('.').filter(|n| random(n.1)) {
            return Some(format!("{own}.{ext}"));
        }
        if random(name) {
            let like = |f: &&String| f.rsplit_once('.').is_some_and(|f| f.1.eq_ignore_ascii_case(ext));
            return empty.iter().find(like).cloned();
        }
    }
    // «Не подтверждён 123.crdownload», по-английски «Unconfirmed 123»
    let number = stem.rsplit([' ', '\u{a0}']).next().unwrap_or("");
    let nameless = ext.is_empty() && number.len() >= 3 && number.bytes().all(|c| c.is_ascii_digit());
    (!nameless).then(|| stem.into())
}

/// Что случилось с именем в папке.
#[derive(Debug, PartialEq, Clone)]
pub enum News {
    Made(String),
    Gone(String),
    Renamed(String, String),
}

struct Load {
    id: u64,
    file: String,
    name: Option<String>,
    born: f64,
    size: u64,
    pace: Pace,
    /// Когда рос последний раз.
    moved: f64,
    /// Рос хоть раз при нас.
    grew: bool,
    /// Островок о ней уже знает.
    seen: bool,
    asleep: bool,
    said: Value,
}

pub struct Loads {
    pub dir: PathBuf,
    all: Vec<Load>,
    next: u64,
    /// Доля, которую браузер сообщил своей кнопке на панели задач.
    part: Option<f64>,
}

impl Loads {
    /// Уже лежащие в папке недокачанные файлы: может, качаются прямо сейчас, а может, брошены год назад.
    pub fn new(dir: PathBuf, now: f64) -> Loads {
        let mut me = Loads { all: Vec::new(), next: 0, part: None, dir };
        me.found(now);
        me
    }

    fn found(&mut self, now: f64) {
        for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if half(&name).is_some() && !self.all.iter().any(|l| l.file == name) {
                self.add(name, now);
            }
        }
    }

    /// Windows не успела перечислить перемены: смотрим сами.
    pub fn lost(&mut self, now: f64) -> Vec<Value> {
        self.found(now);
        self.turn(now)
    }

    fn size(&self, name: &str) -> Option<u64> {
        // именно открытый файл: в списке папки размер запаздывает на минуты
        std::fs::metadata(self.dir.join(name)).ok().filter(|m| m.is_file()).map(|m| m.len())
    }

    fn name(&self, file: &str) -> Option<String> {
        let part = half(file).is_some_and(|h| h.1.eq_ignore_ascii_case("part"));
        let empty: Vec<String> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| part && f.metadata().is_ok_and(|m| m.is_file() && m.len() == 0))
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        title(file, &empty)
    }

    fn add(&mut self, file: String, now: f64) {
        self.next += 1;
        let (name, size) = (self.name(&file), self.size(&file).unwrap_or(0));
        let mut pace = Pace::default();
        pace.add(now, size as f64);
        self.all.push(Load { id: self.next, file, name, born: now, size, pace, moved: now, grew: false, seen: false, asleep: false, said: Value::Null });
    }

    /// Сколько загрузок идёт.
    pub fn count(&self) -> usize {
        self.all.iter().filter(|l| !l.asleep && l.grew).count()
    }

    /// Когда посмотреть снова, в секундах.
    pub fn pace(&self) -> Option<f64> {
        match self.all.iter().any(|l| !l.asleep) {
            true => Some(0.5),
            // брошенную могут продолжить, но спешить незачем
            false if !self.all.is_empty() => Some(30.0),
            false => None,
        }
    }

    pub fn told(&mut self, part: Option<f64>) {
        self.part = part;
    }

    pub fn heard(&mut self, now: f64, news: News) -> Vec<Value> {
        match news {
            News::Made(f) if half(&f).is_some() => {
                if !self.all.iter().any(|l| l.file == f) {
                    self.add(f, now);
                }
            }
            News::Renamed(from, to) => {
                let Some(n) = self.all.iter().position(|l| l.file == from) else { return self.heard(now, News::Made(to)) };
                if half(&to).is_none() {
                    return self.done(n, to, now).into_iter().collect();
                }
                let name = self.name(&to);
                let l = &mut self.all[n];
                (l.file, l.name) = (to, name.or(l.name.take()));
            }
            News::Gone(f) => {
                if let Some(n) = self.all.iter().position(|l| l.file == f) {
                    // скопировали в готовый файл, а временный убрали
                    let whole = self.all[n].name.clone().filter(|w| self.size(w).is_some_and(|s| s > 0 && s >= self.all[n].size));
                    return match whole {
                        Some(w) => self.done(n, w, now),
                        None => gone(&self.all.remove(n)),
                    }
                    .into_iter()
                    .collect();
                }
            }
            News::Made(_) => {}
        }
        Vec::new()
    }

    fn done(&mut self, n: usize, file: String, now: f64) -> Option<Value> {
        let l = self.all.remove(n);
        // готовый файл уже унесли в другую папку: раньше кружок о нём так и висел на островке
        let Some(size) = self.size(&file) else { return gone(&l) };
        let small = !l.seen || now - l.born < QUICK;
        Some(json!({"t": "event", "id": format!("load:{}", l.id), "kind": "load", "state": "done", "name": file, "path": self.dir.join(&file).to_string_lossy(), "size": size, "small": small}))
    }

    /// Посмотреть, насколько выросли файлы. Возвращает то, что изменилось.
    pub fn turn(&mut self, now: f64) -> Vec<Value> {
        let mut out = Vec::new();
        let sizes: Vec<_> = self.all.iter().map(|l| self.size(&l.file)).collect();
        for (n, size) in sizes.into_iter().enumerate().rev() {
            let Some(size) = size else {
                out.extend(gone(&self.all.remove(n)));
                continue;
            };
            let l = &mut self.all[n];
            if size != l.size {
                if l.asleep {
                    (l.asleep, l.born, l.pace) = (false, now, Pace::default());
                }
                (l.size, l.moved, l.grew) = (size, now, true);
            } else if !l.asleep && now - l.moved >= ASLEEP {
                l.asleep = true;
                out.extend(gone(l));
                l.seen = false;
            }
            l.pace.add(now, size as f64);
        }
        // чья доля, понятно, только когда загрузка одна: у нескольких браузер сообщает общую
        let part = if self.count() == 1 { self.part.filter(|p| (0.0..=1.0).contains(p)) } else { None };
        for l in self.all.iter_mut().filter(|l| l.grew && !l.asleep) {
            let whole = part.filter(|p| *p >= 0.02).map(|p| l.size as f64 / p);
            l.seen |= now - l.born >= QUICK && whole.unwrap_or(l.size as f64) >= BIG;
            if !l.seen {
                continue;
            }
            let (speed, wait) = (l.pace.speed(), now - l.moved >= WAITS);
            let rest = whole.and_then(|w| left(w - l.size as f64, speed)).filter(|_| !wait);
            let v = json!({"t": "event", "id": format!("load:{}", l.id), "kind": "load", "state": if wait { "wait" } else { "on" }, "name": l.name, "size": l.size, "speed": speed.round(), "part": part, "left": rest.map(f64::round)});
            if v != l.said {
                l.said = v.clone();
                out.push(v);
            }
        }
        out
    }

    /// Островок закрывают от событий: убрать всё, что показали.
    pub fn stop(&mut self) -> Vec<Value> {
        self.all.drain(..).filter_map(|l| gone(&l)).collect()
    }
}

fn gone(l: &Load) -> Option<Value> {
    l.seen.then(|| json!({"t": "event", "id": format!("load:{}", l.id), "state": "gone"}))
}

/// Известия Windows о папке.
pub struct Watch {
    dir: HANDLE,
    pub bell: HANDLE,
    // Windows пишет сюда сама, пока мы ждём: места не меняют
    room: Box<[u32; 4096]>,
    over: Box<OVERLAPPED>,
    asked: bool,
}

impl Watch {
    pub fn open(dir: &Path) -> Result<Watch> {
        unsafe {
            let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
            // папку всё ещё можно удалить и переименовать
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            let h = CreateFileW(PCWSTR(path.as_ptr()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None)?;
            let bell = CreateEventW(None, true, false, None).inspect_err(|_| drop(CloseHandle(h)))?;
            let mut me = Watch { dir: h, bell, room: Box::new([0; 4096]), over: Box::default(), asked: false };
            me.again()?;
            Ok(me)
        }
    }

    fn again(&mut self) -> Result<()> {
        *self.over = OVERLAPPED { hEvent: self.bell, ..Default::default() };
        unsafe { ReadDirectoryChangesW(self.dir, self.room.as_mut_ptr() as _, size_of_val(&*self.room) as u32, false, FILE_NOTIFY_CHANGE_FILE_NAME, None, Some(&mut *self.over), None)? };
        self.asked = true;
        Ok(())
    }

    /// Что накопилось. Пусто: перемен было слишком много. Ошибка: папки больше нет.
    pub fn read(&mut self) -> Result<Vec<News>> {
        let mut n = 0;
        self.asked = false;
        unsafe { GetOverlappedResult(self.dir, &*self.over, &mut n, true)? };
        let bytes = unsafe { std::slice::from_raw_parts(self.room.as_ptr() as *const u8, (n as usize).min(size_of_val(&*self.room))) };
        let news = parse(bytes);
        self.again()?;
        Ok(news)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            if self.asked {
                let _ = CancelIoEx(self.dir, Some(&*self.over));
                let _ = GetOverlappedResult(self.dir, &*self.over, &mut 0, true);
            }
            let _ = CloseHandle(self.dir);
            let _ = CloseHandle(self.bell);
        }
    }
}

/// Записи FILE_NOTIFY_INFORMATION: где следующая, что случилось, длина имени в байтах, имя.
fn parse(b: &[u8]) -> Vec<News> {
    let (mut at, mut out, mut old) = (0, Vec::new(), None);
    let num = |at: usize| b.get(at..at + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes);
    while let (Some(next), Some(what), Some(long)) = (num(at), num(at + 4), num(at + 8)) {
        let Some(name) = b.get(at + 12..at + 12 + long as usize) else { break };
        let name = String::from_utf16_lossy(&name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        match FILE_ACTION(what) {
            FILE_ACTION_ADDED => out.push(News::Made(name)),
            FILE_ACTION_REMOVED => out.push(News::Gone(name)),
            FILE_ACTION_RENAMED_OLD_NAME => old = Some(name),
            FILE_ACTION_RENAMED_NEW_NAME => out.push(match old.take() {
                Some(was) => News::Renamed(was, name),
                None => News::Made(name),
            }),
            _ => {}
        }
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    // переименование разорвалось между двумя порциями
    out.extend(old.map(News::Gone));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let t = |f: &str| title(f, &["лето.jpg".into(), "Снег.zip".into()]);
        assert_eq!(t("Снег.zip.crdownload").as_deref(), Some("Снег.zip"));
        assert_eq!(t("Отчёт 2024.pdf.CRDOWNLOAD").as_deref(), Some("Отчёт 2024.pdf"));
        assert_eq!([t("Не подтверждён 48213.crdownload"), t("Unconfirmed 123.crdownload"), t("Не подтвержден\u{a0}777.opdownload")], [None, None, None]);
        assert_eq!(t("README.crdownload").as_deref(), Some("README"));
        assert_eq!(t("Снег.w7NkKHVK.zip.part").as_deref(), Some("Снег.zip"));
        assert_eq!(t("w7NkKHVK.zip.part").as_deref(), Some("Снег.zip"), "настоящее имя занято пустым файлом");
        assert_eq!(t("w7NkKHVK.iso.part"), None);
        assert_eq!([t("document.pdf.part"), t("Document.pdf.part"), t("video.mp4.part")].map(|s| s.unwrap()), ["document.pdf", "Document.pdf", "video.mp4"]);
        assert_eq!([t("Снег.zip.k3j4h5k.partial"), t("Снег.zip.partial")].map(|s| s.unwrap()), ["Снег.zip", "Снег.zip"]);
        assert!(half("Архив.part1.rar").is_none() && half("part").is_none() && half(".part").is_none() && half("a.tmp").is_none());
    }

    #[test]
    fn records() {
        let one = |next: u32, what: u32, name: &str| {
            let n: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut b: Vec<u8> = [next, what, n.len() as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
            b.extend(n);
            b.resize(b.len().max(next as usize), 0);
            b
        };
        let all = [one(20, 1, "аб"), one(20, 4, "в"), one(20, 5, "г"), one(0, 2, "д")].concat();
        assert_eq!(parse(&all), [News::Made("аб".into()), News::Renamed("в".into(), "г".into()), News::Gone("д".into())]);
        assert_eq!(parse(&all[..40]), [News::Made("аб".into()), News::Gone("в".into())], "вторая половина придёт потом");
        assert!(parse(&[]).is_empty() && parse(&[1; 14]).is_empty());
    }

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("ostrovok-loads-{name}"));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn put(&self, name: &str, size: u64) {
            let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.0.join(name)).unwrap();
            f.set_len(size).unwrap();
        }
        fn turn(&self, from: &str, to: &str) -> News {
            std::fs::rename(self.0.join(from), self.0.join(to)).unwrap();
            News::Renamed(from.into(), to.into())
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn big() {
        let d = Dir::new("big");
        let mut l = Loads::new(d.0.clone(), 0.0);
        assert_eq!(l.pace(), None, "пусто: спим");
        d.put("Не подтверждён 123.crdownload", 0);
        assert!(l.heard(0.0, News::Made("Не подтверждён 123.crdownload".into())).is_empty());
        assert_eq!(l.pace(), Some(0.5));
        for n in 1..6 {
            d.put("Не подтверждён 123.crdownload", n * 5_000_000);
            assert!(l.turn(n as f64 * 0.5).is_empty(), "ещё рано");
        }
        let news = d.turn("Не подтверждён 123.crdownload", "Снег.zip.crdownload");
        assert!(l.heard(2.6, news).is_empty());
        d.put("Снег.zip.crdownload", 30_000_000);
        let v = &l.turn(3.0)[0];
        assert_eq!((v["name"].as_str(), v["state"].as_str(), v["speed"].as_f64(), v["part"].is_null()), (Some("Снег.zip"), Some("on"), Some(1e7), true));
        // браузер сказал долю: 40 из 100 МБ, по 10 в секунду
        l.told(Some(0.4));
        d.put("Снег.zip.crdownload", 40_000_000);
        let v = &l.turn(4.0)[0];
        assert_eq!((v["part"].as_f64(), v["left"].as_f64()), (Some(0.4), Some(6.0)));
        assert!(l.turn(4.0).is_empty(), "ничего не изменилось: молчим");
        // встала, потом бросили
        assert!((5..9).map(|t| l.turn(t as f64)).all(|v| v[0]["state"] == "on"));
        let v = &l.turn(9.0)[0];
        assert_eq!((v["state"].as_str(), v["left"].is_null()), (Some("wait"), true));
        assert_eq!(l.turn(95.0), [json!({"t": "event", "id": "load:1", "state": "gone"})]);
        assert_eq!((l.pace(), l.count()), (Some(30.0), 0));
        // продолжили и докачали
        d.put("Снег.zip.crdownload", 50_000_000);
        l.turn(200.0);
        d.put("Снег.zip.crdownload", 90_000_000);
        assert_eq!(l.turn(204.0)[0]["state"], "on");
        let news = d.turn("Снег.zip.crdownload", "Снег.zip");
        let v = &l.heard(204.1, news)[0];
        assert_eq!((v["state"].as_str(), v["small"].as_bool(), v["size"].as_f64()), (Some("done"), Some(false), Some(9e7)));
        assert!(v["path"].as_str().unwrap().ends_with("\\Снег.zip") && l.pace().is_none());
    }

    /// Докачалось, и файл сразу унесли в другую папку или удалили: показанное надо убрать.
    #[test]
    fn taken() {
        let d = Dir::new("taken");
        let mut l = Loads::new(d.0.clone(), 0.0);
        d.put("Снег.zip.crdownload", 1);
        l.heard(0.0, News::Made("Снег.zip.crdownload".into()));
        d.put("Снег.zip.crdownload", 9_000_000);
        assert_eq!(l.turn(4.0)[0]["state"], "on");
        let news = d.turn("Снег.zip.crdownload", "Снег.zip");
        std::fs::remove_file(d.0.join("Снег.zip")).unwrap();
        assert_eq!(l.heard(4.1, news), [json!({"t": "event", "id": "load:1", "state": "gone"})]);
        assert!(l.pace().is_none());
    }

    #[test]
    fn small() {
        let d = Dir::new("small");
        d.put("брошен.zip.crdownload", 7_000_000);
        let mut l = Loads::new(d.0.clone(), 0.0);
        d.put("лето.jpg.part", 100);
        l.heard(1.0, News::Made("лето.jpg.part".into()));
        for t in 2..60 {
            d.put("лето.jpg.part", t * 1000);
            assert!(l.turn(t as f64).is_empty(), "маленький и чужой старый файл не показываем");
        }
        let news = d.turn("лето.jpg.part", "лето.jpg");
        let v = &l.heard(60.0, news)[0];
        assert_eq!((v["state"].as_str(), v["small"].as_bool()), (Some("done"), Some(true)));
        // отменили то, о чём не говорили: молчим
        d.put("b.zip.crdownload", 10);
        l.heard(61.0, News::Made("b.zip.crdownload".into()));
        std::fs::remove_file(d.0.join("b.zip.crdownload")).unwrap();
        assert!(l.heard(62.0, News::Gone("b.zip.crdownload".into())).is_empty());
        // временный файл убрали, а рядом уже лежит готовый
        d.put("c.zip.crdownload", 10);
        l.heard(63.0, News::Made("c.zip.crdownload".into()));
        d.put("c.zip", 10);
        std::fs::remove_file(d.0.join("c.zip.crdownload")).unwrap();
        assert_eq!(l.heard(64.0, News::Gone("c.zip.crdownload".into()))[0]["state"], "done");
    }

    #[test]
    fn two() {
        let d = Dir::new("two");
        let mut l = Loads::new(d.0.clone(), 0.0);
        for f in ["a.zip.crdownload", "b.zip.crdownload"] {
            d.put(f, 1);
            l.heard(0.0, News::Made(f.into()));
            d.put(f, 60_000_000);
        }
        l.told(Some(0.5));
        l.turn(1.0);
        let all = l.turn(4.0);
        assert!(all.len() == 2 && all.iter().all(|v| v["part"].is_null()), "общая доля не относится ни к одной: {all:?}");
        std::fs::remove_file(d.0.join("a.zip.crdownload")).unwrap();
        // Windows промолчала: заметили сами
        let all = l.turn(4.5);
        assert!(all.iter().any(|v| v["state"] == "gone") && all.iter().any(|v| v["part"] == 0.5), "{all:?}");
        assert_eq!(l.stop().len(), 1);
    }

    #[test]
    fn hears() {
        let d = Dir::new("hears");
        let mut w = Watch::open(&d.0).unwrap();
        d.put("Снег.zip.crdownload", 5);
        d.turn("Снег.zip.crdownload", "Снег.zip");
        let mut all = Vec::new();
        while all.len() < 2 {
            all.extend(w.read().unwrap());
        }
        assert_eq!(all, [News::Made("Снег.zip.crdownload".into()), News::Renamed("Снег.zip.crdownload".into(), "Снег.zip".into())]);
    }
}
