//! Настройки островков до 2.0. Их хранила веб-страница в localStorage, а он лежит в папке движка WebView2
//! в файлах LevelDB. Движка у нас больше нет, поэтому один раз, при первом запуске 2.0, читаем эти файлы сами.
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Запись: номер (больше значит новее) и значение. None: удалено.
type All = HashMap<Vec<u8>, (u64, Option<Vec<u8>>)>;

/// Чужие байты: любое место может не найтись, и это не ошибка программы.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn num(&mut self, n: usize) -> Option<u64> {
        Some(self.take(n)?.iter().rev().fold(0, |all, b| all << 8 | *b as u64))
    }
    fn varint(&mut self) -> Option<usize> {
        let mut all = 0u64;
        for n in 0..10 {
            let b = self.byte()?;
            all |= (b as u64 & 127).checked_shl(n * 7)?;
            if b < 128 {
                return usize::try_from(all).ok();
            }
        }
        None
    }
    fn text(&mut self) -> Option<&'a [u8]> {
        let n = self.varint()?;
        self.take(n)
    }
}

fn put(all: &mut All, key: &[u8], seq: u64, v: Option<&[u8]>) {
    if all.get(key).is_none_or(|old| old.0 <= seq) {
        all.insert(key.to_vec(), (seq, v.map(<[u8]>::to_vec)));
    }
}

/// Журнал: куски по 32 КБ, в них записи, которые могут переходить из куска в кусок.
fn log(data: &[u8], all: &mut All) {
    let mut whole = Vec::new();
    for block in data.chunks(32768) {
        let mut b = Bytes(block);
        while b.0.len() >= 7 {
            let _ = b.take(4);
            let (Some(n), Some(kind)) = (b.num(2), b.byte()) else { break };
            let Some(part) = b.take(n as usize) else { break };
            if kind == 1 || kind == 2 {
                whole.clear();
            }
            whole.extend_from_slice(part);
            if kind == 1 || kind == 4 {
                batch(&whole, all);
            }
        }
    }
}

fn batch(data: &[u8], all: &mut All) -> Option<()> {
    let mut b = Bytes(data);
    let (mut seq, count) = (b.num(8)?, b.num(4)?);
    for _ in 0..count {
        let kind = b.byte()?;
        let key = b.text()?;
        let v = if kind == 1 { Some(b.text()?) } else { None };
        put(all, key, seq, v);
        seq += 1;
    }
    Some(())
}

/// Готовый файл: в конце адрес оглавления, в нём адреса кусков с записями.
fn table(data: &[u8], all: &mut All) -> Option<()> {
    let mut end = Bytes(data.get(data.len().checked_sub(48)?..)?);
    if data.get(data.len() - 8..)? != 0xdb47_7524_8b80_fb57u64.to_le_bytes() {
        return None;
    }
    let (_, _) = (end.varint()?, end.varint()?);
    let index = block(data, &mut end)?;
    let mut spots = Vec::new();
    entries(&index, |_, v| spots.push(v.to_vec()));
    for s in spots {
        let Some(b) = block(data, &mut Bytes(&s)) else { continue };
        entries(&b, |key, v| {
            // к имени приписаны номер записи и её вид
            let Some((name, tail)) = key.len().checked_sub(8).map(|n| key.split_at(n)) else { return };
            let tail = Bytes(tail).num(8).unwrap_or(0);
            put(all, name, tail >> 8, (tail & 255 == 1).then_some(v));
        });
    }
    Some(())
}

fn block(data: &[u8], at: &mut Bytes) -> Option<Vec<u8>> {
    let (from, long) = (at.varint()?, at.varint()?);
    let body = data.get(from..from.checked_add(long)?)?;
    match data.get(from + long)? {
        0 => Some(body.to_vec()),
        1 => unpack(body),
        _ => None,
    }
}

/// Записи куска; у каждой общее с прошлой начало имени не повторяется.
fn entries(b: &[u8], mut f: impl FnMut(&[u8], &[u8])) -> Option<()> {
    let marks = Bytes(b.get(b.len().checked_sub(4)?..)?).num(4)? as usize;
    let mut b = Bytes(b.get(..b.len().checked_sub(marks.checked_mul(4)?.checked_add(4)?)?)?);
    let mut key = Vec::new();
    while !b.0.is_empty() {
        let (same, more, long) = (b.varint()?, b.varint()?, b.varint()?);
        key.truncate(same);
        key.extend_from_slice(b.take(more)?);
        f(&key, b.take(long)?);
    }
    Some(())
}

/// Сжатие Snappy: куски как есть и ссылки на уже распакованное.
fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let mut b = Bytes(data);
    let long = b.varint()?;
    if long > 64 << 20 {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(long);
    while !b.0.is_empty() {
        let tag = b.byte()? as usize;
        let (n, back) = match tag & 3 {
            0 => {
                let n = match tag >> 2 {
                    n @ 60.. => b.num(n - 59)? as usize,
                    n => n,
                };
                out.extend_from_slice(b.take(n.checked_add(1)?)?);
                continue;
            }
            1 => ((tag >> 2 & 7) + 4, (tag >> 5) << 8 | b.byte()? as usize),
            2 => ((tag >> 2) + 1, b.num(2)? as usize),
            _ => ((tag >> 2) + 1, b.num(4)? as usize),
        };
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        for i in 0..n {
            out.push(out[from + i]);
        }
    }
    (out.len() == long).then_some(out)
}

/// Строка localStorage: первый байт говорит, по байту на букву или по два.
fn text(v: &[u8]) -> Option<String> {
    let (kind, v) = v.split_first()?;
    Some(match kind {
        1 => v.iter().map(|b| *b as char).collect(),
        _ => String::from_utf16_lossy(&v.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
    })
}

fn read(dir: &Path) -> Option<Map<String, Value>> {
    let mut all = All::new();
    for f in std::fs::read_dir(dir).ok()?.flatten() {
        let name = f.file_name().to_string_lossy().to_lowercase();
        let ready = name.ends_with(".ldb") || name.ends_with(".sst");
        if !ready && !name.ends_with(".log") {
            continue;
        }
        let Ok(data) = std::fs::read(f.path()) else { continue };
        if ready {
            table(&data, &mut all);
        } else {
            log(&data, &mut all);
        }
    }
    const OURS: &[u8] = b"_http://island.localhost\0";
    let m: Map<_, _> = all.iter().filter_map(|(k, (_, v))| Some((text(k.strip_prefix(OURS)?)?, serde_json::from_str(&text(v.as_ref()?)?).ok()?))).collect();
    (!m.is_empty()).then_some(m)
}

/// Настройки прежней версии, если она здесь была. `data`: папка островка.
pub fn settings(data: &Path) -> Option<Map<String, Value>> {
    let engine = data.join("EBWebView");
    if !engine.exists() {
        return None;
    }
    // сразу после обновления прежний движок ещё дописывает своё
    let began = Instant::now();
    while std::fs::OpenOptions::new().write(true).open(engine.join("lockfile")).is_err_and(|e| e.raw_os_error() == Some(32)) && began.elapsed() < Duration::from_secs(6) {
        std::thread::sleep(Duration::from_millis(100));
    }
    read(&engine.join("Default").join("Local Storage").join("leveldb"))
}

/// Папка движка (около 80 МБ) больше не нужна.
pub fn tidy(data: &Path) {
    let _ = std::fs::remove_dir_all(data.join("EBWebView"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(mut n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while n > 127 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
        out
    }

    fn line(all: &[u8]) -> Vec<u8> {
        [var(all.len()), all.to_vec()].concat()
    }

    fn key(name: &str) -> Vec<u8> {
        [b"_http://island.localhost\0\x01", name.as_bytes()].concat()
    }

    fn records(seq: u64, list: &[(&str, Option<Vec<u8>>)]) -> Vec<u8> {
        let mut out = [seq.to_le_bytes().to_vec(), (list.len() as u32).to_le_bytes().to_vec()].concat();
        for (k, v) in list {
            out.push(v.is_some() as u8);
            out.extend(line(&key(k)));
            v.iter().for_each(|v| out.extend(line(v)));
        }
        out
    }

    fn piece(kind: u8, b: &[u8]) -> Vec<u8> {
        [&[0; 4][..], &(b.len() as u16).to_le_bytes(), &[kind], b].concat()
    }

    #[test]
    fn journal() {
        let wide: Vec<u8> = std::iter::once(0).chain("\"Привет\"".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let first = records(5, &[("mins", Some(b"\x017".to_vec())), ("name", Some(wide)), ("gone", Some(b"\x01true".to_vec()))]);
        let (a, b) = first.split_at(20);
        let mut data = [piece(2, a), piece(4, b), piece(1, &records(9, &[("gone", None), ("mins", Some(b"\x0125".to_vec()))]))].concat();
        // последняя запись оборвана: погас свет
        data.extend(&piece(1, &records(12, &[("mins", Some(b"\x0199".to_vec()))]))[..20]);
        let dir = std::env::temp_dir().join(format!("ostrovok-legacy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("000003.log"), data).unwrap();
        let m = read(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(Value::Object(m), serde_json::json!({"mins": 25, "name": "Привет"}));
    }

    #[test]
    fn packed() {
        // «ababab» ссылкой на два байта назад и кусок как есть
        assert_eq!(unpack(&[8, 4, b'a', b'b', 1, 2, 4, b'c', b'd']).as_deref(), Some(&b"abababcd"[..]));
        assert!(unpack(&[8, 4, b'a']).is_none() && unpack(&[4, 1, 0]).is_none() && unpack(&[]).is_none());
        // чужой мусор не роняет
        let mut n = 7u32;
        for long in 0..400 {
            let junk: Vec<u8> = (0..long).map(|_| { n = n.wrapping_mul(1664525).wrapping_add(1013904223); (n >> 24) as u8 }).collect();
            let _ = (unpack(&junk), entries(&junk, |_, _| {}), table(&junk, &mut All::new()), batch(&junk, &mut All::new()));
            log(&junk, &mut All::new());
        }
    }

    /// Настоящая папка: OSTROVOK_LDB. Печатает только имена настроек.
    #[test]
    #[ignore]
    fn real() {
        let m = read(Path::new(&std::env::var("OSTROVOK_LDB").unwrap())).unwrap();
        let mut names: Vec<_> = m.iter().map(|(k, v)| format!("{k}:{}", v.to_string().len())).collect();
        names.sort();
        println!("{}", names.join(" "));
    }
}
