//! Файлы для строки поиска в «Пуске» островка: спрашиваем готовый список самой Windows (Windows Search).
//! Поток появляется с первым вопросом и уходит, когда «Пуск» закрыли. Что искали и что нашлось, никуда не пишем.
use crate::{isle, piles, start, sys};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, Interface, Result, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::*;
use windows::Win32::System::Search::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

/// Сколько файлов показываем и из скольких последних выбираем подходящие лучше.
const SHOW: usize = 6;
const LOOK: usize = 60;
/// Сторона значка: 22 точки при масштабе 200 % и крупном размере.
const SIDE: u32 = 56;

/// Номер последнего вопроса. Ответы на прежние уже никому не нужны.
static LAST: AtomicU64 = AtomicU64::new(0);
static LINE: Mutex<Option<Sender<Ask>>> = Mutex::new(None);

/// Номер вопроса и слова: у каждого слова одно или два написания (вторая раскладка).
type Ask = (u64, Vec<Vec<String>>);

/// Просьбы островка: найти, забыть, открыть, показать в папке, открыть настройку, скопировать.
pub fn heard(v: &Value) {
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    match v["do"].as_str().unwrap_or("") {
        "find" => {
            let words = v["words"].as_array().into_iter().flatten().map(|w| w.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()).collect();
            ask((v["n"].as_u64().unwrap_or(0), words));
        }
        "off" => {
            LAST.store(0, Ordering::Release);
            LINE.lock().unwrap().take();
        }
        what @ ("open" | "reveal") => {
            let (what, path) = (what.to_string(), text("path"));
            // сетевая папка может отвечать минуту
            std::thread::spawn(move || {
                front();
                piles::open(&what, &path);
            });
        }
        "page" => {
            let page = text("page");
            std::thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                front();
                let system = format!("{}\\System32", std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()));
                match page.as_str() {
                    p if p.contains(':') => sys::open(p),
                    // просто «открыть» такой файл Windows не умеет
                    p if p.ends_with(".cpl") => drop(std::process::Command::new(system + "\\control.exe").arg(p).spawn()),
                    p => sys::open(&format!("{system}\\{p}")),
                }
            });
        }
        "copy" => {
            let t: Vec<u16> = text("text").encode_utf16().collect();
            // буфер бывает занят другой программой: просим ещё, но недолго
            std::thread::spawn(move || (0..10).any(|_| crate::field::copy(&t) || { std::thread::sleep(Duration::from_millis(30)); false }));
        }
        _ => {}
    }
}

/// Открытому окну можно выйти вперёд.
fn front() {
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

fn ask(what: Ask) {
    LAST.store(what.0, Ordering::Release);
    let mut line = LINE.lock().unwrap();
    let Err(back) = line.as_ref().map_or_else(|| Err(what.clone()), |l| l.send(what.clone()).map_err(|e| e.0)) else { return };
    let (tell, told) = channel();
    if std::thread::Builder::new().name("find".into()).spawn(move || watch(told)).is_ok() {
        let _ = tell.send(back);
        *line = Some(tell);
    }
}

fn watch(asks: Receiver<Ask>) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    {
        // список Windows выключен или сломан: тогда просто без файлов
        let mut list = None;
        let mut dead = false;
        let mut sent: HashSet<String> = HashSet::new();
        while let Ok(mut one) = asks.recv() {
            // пока искали, набрали дальше: отвечаем сразу на последнее
            while let Ok(next) = asks.try_recv() {
                one = next;
            }
            if dead {
                continue;
            }
            if list.is_none() {
                list = connect().ok();
                dead = list.is_none();
            }
            let Some(at) = &list else { continue };
            let fresh = || LAST.load(Ordering::Acquire) == one.0;
            // проснувшись, поиск Windows на первый вопрос отвечает ошибкой
            let Ok(rows) = query(at, &sql(&one.1), &fresh).or_else(|_| query(at, &sql(&one.1), &fresh)) else { continue };
            if fresh() {
                answer(one.0, best(rows, &one.1), &fresh, &mut sent);
            }
        }
    }
    unsafe { CoUninitialize() };
}

/// Имена и папки сразу, значки следом: их Windows иногда ищет долго.
fn answer(n: u64, list: Vec<String>, fresh: &dyn Fn() -> bool, sent: &mut HashSet<String>) {
    let mut out = Vec::new();
    let mut pics = Vec::new();
    for path in list {
        if out.len() == SHOW || !fresh() {
            break;
        }
        // файл уже могли удалить, а список Windows ещё не знает
        let Some(item) = start::by_path(&path) else { continue };
        let name = Path::new(&path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
        let dir = unsafe { item.GetParent() }.ok().and_then(|p| start::label(&p)).unwrap_or_default();
        let pic = picture(&path);
        out.push(json!({"path": path, "name": name, "dir": dir, "pic": pic}));
        if !sent.contains(&pic) {
            pics.push((pic, item));
        }
    }
    if !fresh() {
        return;
    }
    isle::tell(json!({"t": "found", "n": n, "list": out}));
    for (id, item) in pics {
        if !fresh() {
            return;
        }
        if let Some(p) = start::pixels(&item, &[SIDE]).pop().filter(|_| sent.insert(id.clone())) {
            isle::pics(vec![(id, p)]);
        }
    }
}

/// Имя значка: у файлов одного вида он общий, у программ, ярлыков и папок свой.
fn picture(path: &str) -> String {
    let p = Path::new(path);
    let kind = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if kind.is_empty() || ["exe", "lnk", "url", "ico", "cur", "msc", "scr"].contains(&kind.as_str()) || p.is_dir() { format!("find:{path}") } else { format!("find:.{kind}") }
}

// ---------- что показать первым ----------

/// Насколько имя подходит: 3 с начала, 2 с начала слова, 1 где-то внутри. По нескольким словам хуже худшего не бывает.
fn rate(name: &str, words: &[Vec<String>]) -> u32 {
    let low = name.to_lowercase().replace('ё', "е");
    let one = |w: &String| match low.find(w.replace('ё', "е").as_str()) {
        None => 0,
        Some(0) => 3,
        Some(n) if low[..n].ends_with(|c: char| !c.is_alphanumeric()) => 2,
        Some(_) => 1,
    };
    words.iter().map(|w| w.iter().map(one).max().unwrap_or(0)).min().unwrap_or(0)
}

/// Чужие потроха: временное, служебное, ярлыки «Пуска» (они уже среди программ).
fn junk(path: &str) -> bool {
    let low = path.to_lowercase();
    ["\\appdata\\", "\\$recycle.bin\\", "\\start menu\\", "\\node_modules\\", "\\.git\\", "\\programdata\\"].iter().any(|d| low.contains(d)) || piles::raw(low.rsplit('\\').next().unwrap_or("")) || low.ends_with("\\desktop.ini")
}

/// Лучшие сверху. Одинаково подходящие стоят как пришли: сначала недавние.
fn best(rows: Vec<(String, String)>, words: &[Vec<String>]) -> Vec<String> {
    let mut all: Vec<(u32, String)> = rows.into_iter().map(|(name, url)| (rate(&name, words), place(&url))).filter(|x| x.0 > 0 && !x.1.is_empty() && !junk(&x.1)).collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.0));
    all.dedup_by(|a, b| a.1 == b.1);
    all.into_iter().map(|x| x.1).take(SHOW * 3).collect()
}

/// «file:C:/Папка/имя.txt» -> «C:\Папка\имя.txt»
fn place(url: &str) -> String {
    let Some(p) = url.strip_prefix("file:") else { return String::new() };
    let p = p.strip_prefix("///").unwrap_or(p).replace('/', "\\");
    if p.as_bytes().get(1..3) == Some(b":\\") || p.starts_with("\\\\") { p } else { String::new() }
}

// ---------- вопрос к Windows ----------

/// Слово внутри LIKE: свои знаки шаблона в скобках, кавычка дважды, «е» и «ё» одинаковы.
fn quoted(w: &str) -> String {
    w.chars().filter(|c| !c.is_control()).fold(String::new(), |mut s, c| {
        match c {
            '\'' => s.push_str("''"),
            '%' | '_' | '[' => s.extend(['[', c, ']']),
            'е' | 'ё' => s.push_str("[её]"),
            c => s.push(c),
        }
        s
    })
}

fn sql(words: &[Vec<String>]) -> String {
    let like = |w: &Vec<String>| format!("({})", w.iter().map(|s| format!("System.FileName LIKE '%{}%'", quoted(s))).collect::<Vec<_>>().join(" OR "));
    let all: Vec<String> = words.iter().filter(|w| !w.is_empty()).take(5).map(like).collect();
    format!("SELECT TOP {LOOK} System.FileName, System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND {} ORDER BY System.DateModified DESC", all.join(" AND "))
}

fn connect() -> Result<IDBCreateCommand> {
    unsafe {
        let init: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
        let mut db = None;
        init.GetDataSource(None, CLSCTX_INPROC_SERVER.0, w!("provider=Search.CollatorDSO.1;EXTENDED PROPERTIES=\"Application=Windows\""), &IDBInitialize::IID, &mut db)?;
        let db: IDBInitialize = db.ok_or(E_FAIL)?.cast()?;
        db.Initialize()?;
        db.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast()
    }
}

/// Одна строка ответа: сколько байт в каждом столбце, всё ли в порядке и сами буквы.
const LONG: usize = 520;
#[repr(C)]
struct Row {
    len: [usize; 2],
    ok: [u32; 2],
    text: [[u16; LONG]; 2],
}

const DBGUID_DEFAULT: windows::core::GUID = windows::core::GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

/// Имена и адреса. `fresh`: ответ ещё нужен.
fn query(db: &IDBCreateCommand, sql: &str, fresh: &dyn Fn() -> bool) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    unsafe {
        let cmd: ICommandText = db.CreateCommand(None, &ICommandText::IID)?.cast()?;
        cmd.SetCommandText(&DBGUID_DEFAULT, &HSTRING::from(sql))?;
        let mut rows = None;
        cmd.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
        let rows: IRowset = rows.ok_or(E_FAIL)?.cast()?;
        let get: IAccessor = rows.cast()?;
        let bind = [0, 1].map(|n| DBBINDING {
            iOrdinal: n + 1,
            obValue: std::mem::offset_of!(Row, text) + n * LONG * 2,
            obLength: std::mem::offset_of!(Row, len) + n * size_of::<usize>(),
            obStatus: std::mem::offset_of!(Row, ok) + n * 4,
            dwPart: (DBPART_VALUE.0 | DBPART_LENGTH.0 | DBPART_STATUS.0) as u32,
            dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
            eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
            cbMaxLen: LONG * 2,
            wType: DBTYPE_WSTR.0 as u16,
            ..Default::default()
        });
        let mut how = HACCESSOR::default();
        get.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, 2, bind.as_ptr(), size_of::<Row>(), &mut how, None)?;
        let mut row = Box::new(Row { len: [0; 2], ok: [0; 2], text: [[0; LONG]; 2] });
        while out.len() < LOOK && fresh() {
            const MANY: usize = 20;
            let (mut own, mut n) = ([0usize; MANY], 0);
            let got = rows.GetNextRows(0, 0, &mut n, &mut [own.as_mut_ptr(); MANY]);
            // конец списка это не ошибка, а нехватка строк. Ошибка в самом начале: спросим ещё раз
            if out.is_empty() && n == 0 {
                got.clone()?;
            }
            let end = got.is_err() || n < MANY;
            for h in &own[..n.min(MANY)] {
                if rows.GetData(*h, how, &mut *row as *mut Row as _).is_ok() && row.ok == [DBSTATUS_S_OK.0 as u32; 2] {
                    let text = |i: usize| String::from_utf16_lossy(&row.text[i][..(row.len[i] / 2).min(LONG - 1)]);
                    out.push((text(0), text(1)));
                }
            }
            let _ = rows.ReleaseRows(n.min(MANY), own.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut());
            if end {
                break;
            }
        }
        let _ = get.ReleaseAccessor(how, None);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn words(t: &str) -> Vec<Vec<String>> {
        t.split(' ').map(|w| w.split('/').map(String::from).collect()).collect()
    }

    #[test]
    fn choosing() {
        assert_eq!([rate("Отчёт май.docx", &words("отчет")), rate("Мой отчет.docx", &words("отчёт")), rate("Подотчет.txt", &words("отчет")), rate("Смета.xlsx", &words("отчет"))], [3, 2, 1, 0]);
        // все слова должны подойти, а раскладка любая
        assert_eq!([rate("Отчёт май.docx", &words("jnxtn/отчет vfq/май")), rate("Отчёт июнь.docx", &words("отчет май"))], [2, 0]);
        let row = |n: &str, dir: &str| (n.to_string(), format!("file:{dir}/{n}"));
        let rows = vec![row("мой план.txt", "C:/а"), row("план.txt", "C:/Users/я/AppData/Local"), row("планшет.png", "C:/а"), row("план.txt", "D:/б"), row("план.txt", "D:/б"), row("аэроплан.txt", "C:/а"), ("план".into(), "mapi:план".into())];
        // сначала с начала имени, внутри поровну как пришли; чужие папки, почта и повторы не нужны
        assert_eq!(best(rows, &words("план")), ["C:\\а\\планшет.png", "D:\\б\\план.txt", "C:\\а\\мой план.txt", "C:\\а\\аэроплан.txt"]);
    }

    #[test]
    fn asking() {
        assert_eq!([place("file:C:/Папка/имя 1.txt"), place("file:///C:/а.txt"), place("file://сервер/папка/а.txt"), place("mapi:что-то"), place("")], ["C:\\Папка\\имя 1.txt", "C:\\а.txt", "\\\\сервер\\папка\\а.txt", "", ""]);
        assert_eq!([quoted("а_b%c[d]'"), quoted("еж\n")], ["а[_]b[%]c[[]d]''", "[её]ж"]);
        let q = sql(&words("дом/ljv 7"));
        assert!(q.contains("(System.FileName LIKE '%дом%' OR System.FileName LIKE '%ljv%') AND (System.FileName LIKE '%7%') ORDER BY"), "{q}");
    }

    #[test]
    fn icons() {
        assert_eq!([picture("Z:\\нет\\а.PDF"), picture("Z:\\нет\\а.exe"), picture("Z:\\нет\\файл")], ["find:.pdf", "find:Z:\\нет\\а.exe", "find:Z:\\нет\\файл"]);
    }

    /// Весь путь вместе с именами папок и значками. «Пуск» закрыли: поток уходит сам.
    #[test]
    #[ignore]
    fn leaving() {
        let (tell, told) = channel();
        let t = Instant::now();
        LAST.store(3, Ordering::Release);
        // на первые два уже не отвечаем
        for (n, q) in ["от/jn", "отч/jnx", "doc/вщс"].into_iter().enumerate() {
            tell.send((n as u64 + 1, words(q))).unwrap();
        }
        drop(tell);
        std::thread::spawn(move || watch(told)).join().unwrap();
        println!("ответ со значками и уход за {:.0} мс", t.elapsed().as_secs_f64() * 1000.0);
    }

    /// Настоящий список Windows: `cargo test -- --ignored index --nocapture`. Печатаем только число и время.
    #[test]
    #[ignore]
    fn index() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let t = Instant::now();
        let db = connect().expect("список Windows недоступен");
        println!("подключились за {:.0} мс", t.elapsed().as_secs_f64() * 1000.0);
        for q in ["отч/jnx", "doc/вщс", "png/зтп", "readme/куфвьу", "сч ма", "фывапролдж", "a_b%[c]'"] {
            for _ in 0..3 {
                let t = Instant::now();
                let rows = query(&db, &sql(&words(q)), &|| true).unwrap_or_else(|e| { println!("{e}"); Vec::new() });
                let asked = t.elapsed().as_secs_f64() * 1000.0;
                println!("«{q}»: строк {}, после отбора {}, {asked:.0} мс", rows.len(), best(rows, &words(q)).len());
            }
        }
    }
}
