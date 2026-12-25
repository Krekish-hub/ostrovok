//! Папки в доке: свежие файлы и их картинки. Папку читаем один раз и потом, только когда Windows сообщила, что в ней
//! что-то сменилось.
use crate::{bar, files, folders, start, sys};
use std::collections::{HashMap, HashSet};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::FOLDERID_Downloads;

pub enum Cmd {
    /// Папки, которые стоят в доке, и сторона картинки в пикселях.
    Set(Vec<String>, u32),
    /// Папку раскрыли: новых файлов больше нет.
    Seen(String),
    Off,
}

static QUEUE: Mutex<Vec<Cmd>> = Mutex::new(Vec::new());
static BELL: AtomicIsize = AtomicIsize::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);

/// Сколько файлов помещается в веер.
pub const MOST: usize = 9;

/// Где папка. Своя у «Загрузок»: её могли перенести на другой диск.
pub fn path(key: &str) -> Option<PathBuf> {
    match key.strip_prefix('*')? {
        "downloads" => start::folder(&FOLDERID_Downloads),
        p => Some(p.into()),
    }
}

pub fn title(key: &str) -> String {
    match key.trim_start_matches('*') {
        "downloads" => t!("Загрузки", "Downloads").into(),
        p => p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p).into(),
    }
}

/// Просьба из дока: вся папка, сам файл или его место в папке. Папки и архивы открывает наш проводник.
pub fn open(what: &str, to: &str) {
    let dir = |p: &str| Path::new(p).is_dir();
    match what {
        "whole" => folders::show(&path(to).unwrap_or_default().to_string_lossy(), &[]),
        "reveal" => folders::show(&Path::new(to).parent().unwrap_or(Path::new("")).to_string_lossy(), &[to.to_string()]),
        _ if dir(to) || to.to_lowercase().ends_with(".zip") => folders::show(to, &[]),
        _ => {
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            sys::open(to);
        }
    }
}

/// Поток появляется вместе с первой папкой и уходит с доком.
pub fn send(cmd: Cmd) {
    let off = matches!(cmd, Cmd::Off);
    QUEUE.lock().unwrap().push(cmd);
    if !off && !LIVE.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("piles".into()).spawn(watch);
    }
    let h = BELL.load(Ordering::Acquire);
    if h != 0 {
        let _ = unsafe { SetEvent(HANDLE(h as _)) };
    }
}

/// Файл ещё скачивается или его видеть незачем.
pub fn raw(name: &str) -> bool {
    let low = name.to_lowercase();
    ["crdownload", "part", "partial", "tmp", "download", "opdownload", "!qb", "aria2", "!ut"].iter().any(|e| low.strip_suffix(e).is_some_and(|s| s.ends_with('.'))) || low.starts_with("~$")
}

/// Что в папке, от нового к старому. Время берём позднейшее: скачанное сохраняет дату с сайта, распакованное из архива.
fn list(dir: &Path) -> Vec<(PathBuf, String, SystemTime)> {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let (name, m) = (e.file_name().to_string_lossy().into_owned(), e.metadata().ok()?);
            let when = m.created().ok()?.max(m.modified().ok()?);
            (m.file_attributes() & 6 == 0 && !raw(&name)).then(|| (e.path(), name, when)) // скрытое и системное
        })
        .collect();
    all.sort_by(|a, b| b.2.cmp(&a.2));
    all
}

/// Картинка самого файла бывает у фото и видео; остальным хватает значка.
fn picture(path: &Path, side: u32) -> (Option<bar::Pic>, bool) {
    let (p, e) = (path.to_string_lossy(), path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default());
    let photo = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "avif", "mp4", "mkv", "mov", "avi", "webm"].contains(&e.as_str());
    if let Some((px, w, h)) = photo.then(|| files::pixels(&p, side as i32, true)).flatten() {
        return (Some(std::sync::Arc::new((px, w, h))), true);
    }
    let icon = start::by_path(&p).map(|i| start::pixels(&i, &[side])).and_then(|l| l.into_iter().next());
    (icon, false)
}

#[derive(Default)]
struct Pile {
    dir: PathBuf,
    /// Известие Windows о переменах в папке.
    bell: Option<HANDLE>,
    known: Option<HashSet<PathBuf>>,
    pics: HashMap<(PathBuf, SystemTime), (Option<bar::Pic>, bool)>,
    fresh: u32,
}

impl Pile {
    fn look(&mut self, key: &str, side: u32) {
        let all = list(&self.dir);
        let names: HashSet<PathBuf> = all.iter().map(|f| f.0.clone()).collect();
        if let Some(was) = &self.known {
            self.fresh += names.difference(was).count() as u32;
            self.fresh = self.fresh.min(names.len() as u32);
        }
        self.known = Some(names);
        let mut pics = HashMap::new();
        let files = all
            .iter()
            .take(MOST)
            .map(|(p, name, when)| {
                let id = (p.clone(), *when);
                let pic = self.pics.remove(&id).unwrap_or_else(|| picture(p, side));
                pics.insert(id, pic.clone());
                bar::File { path: p.to_string_lossy().into_owned(), name: name.clone(), pic: pic.0, photo: pic.1 }
            })
            .collect();
        self.pics = pics;
        bar::files(key.into(), files, all.len() as u32, self.fresh);
    }

    fn close(&mut self) {
        if let Some(h) = self.bell.take() {
            let _ = unsafe { FindCloseChangeNotification(h) };
        }
    }
}

fn watch() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(bell) = CreateEventW(None, false, true, None) else { return LIVE.store(false, Ordering::Release) };
        BELL.store(bell.0 as isize, Ordering::Release);
        let (mut all, mut side): (Vec<(String, Pile)>, u32) = (Vec::new(), 40);
        loop {
            let mut on: Vec<HANDLE> = vec![bell];
            on.extend(all.iter().filter_map(|p| p.1.bell));
            let n = WaitForMultipleObjects(&on, false, INFINITE).0 as usize;
            if n == 0 {
                for cmd in std::mem::take(&mut *QUEUE.lock().unwrap()) {
                    match cmd {
                        Cmd::Set(keys, px) => {
                            if px != side {
                                all.iter_mut().for_each(|p| p.1.pics.clear());
                                side = px;
                            }
                            all.iter_mut().filter(|p| !keys.contains(&p.0)).for_each(|p| p.1.close());
                            all.retain(|p| keys.contains(&p.0));
                            for k in keys {
                                let at = all.iter().position(|p| p.0 == k).unwrap_or_else(|| {
                                    let dir = path(&k).unwrap_or_default();
                                    let bell = FindFirstChangeNotificationW(&HSTRING::from(dir.as_path()), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME).ok();
                                    all.push((k.clone(), Pile { dir, bell, ..Default::default() }));
                                    all.len() - 1
                                });
                                all[at].1.look(&k, side);
                            }
                        }
                        Cmd::Seen(k) => all.iter_mut().filter(|p| p.0 == k).for_each(|p| p.1.fresh = 0),
                        Cmd::Off => {
                            all.iter_mut().for_each(|p| p.1.close());
                            all.clear();
                        }
                    }
                }
                if all.is_empty() {
                    // последняя папка ушла: поток больше не нужен. Просьба могла прийти только что
                    let queue = QUEUE.lock().unwrap();
                    if queue.is_empty() {
                        BELL.store(0, Ordering::Release);
                        LIVE.store(false, Ordering::Release);
                        let _ = CloseHandle(bell);
                        return;
                    }
                    let _ = SetEvent(bell);
                }
                continue;
            }
            let Some((key, p)) = on.get(n).and_then(|h| all.iter_mut().find(|p| p.1.bell == Some(*h))) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            // браузер переименовывает файл в несколько приёмов: ждём, пока папка успокоится, но не дольше двух секунд
            let h = on[n];
            for _ in 0..6 {
                if FindNextChangeNotification(h).is_err() {
                    p.close(); // папку удалили или отключили диск
                    break;
                }
                if WaitForSingleObject(h, 350) != WAIT_OBJECT_0 {
                    break;
                }
            }
            p.look(key, side);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_done() {
        assert!(raw("Фильм.mkv.crdownload") && raw("a.PART") && raw("~$Отчёт.docx") && raw("x.!qb"));
        assert!(!raw("part") && !raw("Отчёт.docx") && !raw("download"));
        assert_eq!((title("*downloads"), title(r"*D:\Фото\"), title(r"*D:\")), ("Загрузки".into(), "Фото".into(), "D:".into()));
    }

    #[test]
    fn newest_first() {
        let dir = std::env::temp_dir().join("ostrovok-piles");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["старый.txt", "новый.txt", "качается.zip.crdownload"] {
            std::fs::write(dir.join(n), n).unwrap();
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(list(&dir).into_iter().map(|f| f.1).collect::<Vec<_>>(), ["новый.txt", "старый.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
