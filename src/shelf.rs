//! Полка: файлы, которые положили на островок. Храним только пути, сами файлы никуда не переносим.
use crate::{bar::Pic, parts, start, Hit, Msg};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Receiver;
use tao::event_loop::EventLoopProxy;
use windows::core::{implement, w, Ref, Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, E_FAIL, HWND, LPARAM, LRESULT, POINTL, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IDataObject, COINIT_APARTMENTTHREADED, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Файл тянут с самой полки: на это время островок не следит за курсором и не принимает файлы.
pub static DRAGGING: AtomicBool = AtomicBool::new(false);

pub enum Cmd {
    /// Имя, размер и картинка для каждого файла.
    Info(Vec<String>),
    /// Какие файлы ещё на месте.
    Check(Vec<String>),
}

pub fn paths(v: &Value) -> Vec<String> {
    v["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect()
}

/// Место картинки на плитке островка и поле вокруг него, в точках. В поле лежит тень: она уже вписана в картинку, и считать её каждый кадр не надо.
pub const BOX: (f32, f32) = (78.5, 46.0);
pub const PAD: f32 = 10.0;

/// Миниатюра файла или его значок, с тенью. Размера хватает на масштаб 200 %.
pub fn picture(path: &str) -> Option<Pic> {
    let item = start::by_path(path)?;
    if let Some((px, w, h)) = start::thumb(&item, 160) {
        return Some(shaded(&px, w, h));
    }
    let icon = start::pixels(&item, &[96]).pop()?;
    Some(shaded(&icon.0, icon.1, icon.2))
}

/// Картинка с полем и мягкой тенью под ней: сдвиг 2 точки, размытие 2,5, чёрный на 53 %.
fn shaded(px: &[u8], w: u32, h: u32) -> Pic {
    // сколько точек картинки в одной точке экрана
    let k = (w as f32 / BOX.0).max(h as f32 / BOX.1);
    let (w, h, pad, drop) = (w as usize, h as usize, (PAD * k).round() as usize, (2.0 * k).round() as usize);
    let (wide, tall) = (w + pad * 2, h + pad * 2);
    let far = (6.5 * k).ceil() as i32;
    let bell: Vec<f32> = (-far..=far).map(|d| (-0.5 * (d as f32 / (2.5 * k)).powi(2)).exp()).collect();
    let all: f32 = bell.iter().sum();
    // размытие прозрачности: сначала вдоль строк, потом вдоль столбцов
    let mut soft = vec![0f32; wide * h];
    for y in 0..h {
        for x in 0..w {
            let a = px[(y * w + x) * 4 + 3] as f32;
            if a > 0.0 {
                let from = (x + pad) as i32 - far;
                bell.iter().enumerate().for_each(|(i, b)| {
                    if let Some(s) = usize::try_from(from + i as i32).ok().filter(|x| *x < wide).and_then(|x| soft.get_mut(y * wide + x)) {
                        *s += a * b / all;
                    }
                });
            }
        }
    }
    let mut out = vec![0u8; wide * tall * 4];
    for y in 0..tall {
        let from = y as i32 - pad as i32 - drop as i32 - far;
        for x in 0..wide {
            let shade: f32 = bell.iter().enumerate().filter_map(|(i, b)| Some(soft.get(usize::try_from(from + i as i32).ok().filter(|y| *y < h)? * wide + x)? * b)).sum();
            let to = &mut out[(y * wide + x) * 4..][..4];
            if (pad..pad + w).contains(&x) && (pad..pad + h).contains(&y) {
                to.copy_from_slice(&px[((y - pad) * w + x - pad) * 4..][..4]);
            }
            let own = to[3] as f32;
            to[3] = (own + shade / all * 0.533 * (1.0 - own / 255.0)).round().min(255.0) as u8;
        }
    }
    std::sync::Arc::new((out, wide as u32, tall as u32))
}

/// Отдельный поток: сетевой диск может отвечать секундами.
pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    while let Ok(cmd) = commands.recv() {
        match cmd {
            Cmd::Info(list) => {
                for path in list {
                    let meta = std::fs::metadata(&path).ok();
                    let dir = meta.as_ref().is_some_and(|m| m.is_dir());
                    let name = Path::new(&path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
                    let _ = p.send_event(Msg::ToUi(json!({
                        "t": "file", "path": path, "name": name, "dir": dir, "gone": meta.is_none(),
                        "size": meta.as_ref().map(|m| m.len()),
                    })));
                    if let Some(pic) = meta.and_then(|_| picture(&path)) {
                        crate::isle::pics(vec![(format!("file:{path}"), pic)]);
                    }
                }
            }
            Cmd::Check(list) => {
                let gone: Vec<_> = list.into_iter().filter(|p| !Path::new(p).exists()).collect();
                let _ = p.send_event(Msg::ToUi(json!({"t": "gone", "paths": gone})));
            }
        }
    }
}

/// Пути перетаскиваемых файлов. Пусто, если тянут не файлы: текст, вкладку, письмо.
pub fn carried(data: Option<&IDataObject>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(data) = data else { return out };
    unsafe {
        // обычный список файлов понимают все программы
        let list = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        if let Ok(mut got) = data.GetData(&list) {
            let drop = HDROP(got.u.hGlobal.0);
            for i in 0..DragQueryFileW(drop, u32::MAX, None) {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                out.push(String::from_utf16_lossy(&name[..n]));
            }
            ReleaseStgMedium(&mut got);
        }
        if !out.is_empty() {
            return out;
        }
        // Проводник не может собрать такой список, если путь длиннее 260 знаков
        let Ok(items) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) else { return out };
        for i in 0..items.GetCount().unwrap_or(0) {
            if let Ok(name) = items.GetItemAt(i).and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH)) {
                out.extend(name.to_string());
                CoTaskMemFree(Some(name.0 as _));
            }
        }
    }
    out
}

#[implement(IDropTarget)]
struct Target {
    ui: EventLoopProxy<Msg>,
    files: AtomicBool,
}

impl Target_Impl {
    fn answer(&self, effect: *mut DROPEFFECT) {
        // принимаем только как копию: иначе источник мог бы удалить файл, решив, что его перенесли
        let ours = if self.files.load(Ordering::Relaxed) { unsafe { *effect & (DROPEFFECT_COPY | DROPEFFECT_LINK) } } else { DROPEFFECT_NONE };
        unsafe { *effect = if ours.contains(DROPEFFECT_COPY) { DROPEFFECT_COPY } else { ours } };
    }
    fn tell(&self, v: Value) {
        let _ = self.ui.send_event(Msg::ToUi(v));
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let files = !DRAGGING.load(Ordering::Relaxed) && !carried(data.as_ref()).is_empty();
        self.files.store(files, Ordering::Relaxed);
        self.answer(effect);
        if files {
            self.tell(json!({"t": "over", "on": true}));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.answer(effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if self.files.swap(false, Ordering::Relaxed) {
            self.tell(json!({"t": "over", "on": false}));
        }
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.answer(effect);
        if self.files.swap(false, Ordering::Relaxed) {
            self.tell(json!({"t": "drop", "paths": carried(data.as_ref())}));
        }
        Ok(())
    }
}

/// Окно-ловушка: невидимое, встаёт над островком, только пока к нему что-то несут.
/// Само окно островка файлы не получает: внутри него приёмником владеет процесс браузера WebView2.
static CATCHER: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Отдельный поток со своим циклом сообщений: Windows зовёт приёмник через него.
pub fn watch_drops(ui: EventLoopProxy<Msg>) {
    unsafe {
        let _ = OleInitialize(None);
        let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("OstrovokShelf"), ..Default::default() };
        RegisterClassW(&class);
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let Ok(h) = CreateWindowExW(style, class.lpszClassName, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None) else { return };
        // полностью прозрачное окно мышь не видит, поэтому 1 из 255
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
        let target: IDropTarget = Target { ui, files: AtomicBool::new(false) }.into();
        if RegisterDragDrop(h, &target).is_err() {
            return;
        }
        CATCHER.store(h.0 as isize, Ordering::Relaxed);
        let mut m = MSG::default();
        // полку могли убрать, пока окно создавалось
        while parts::on(parts::Part::Shelf) && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        CATCHER.store(0, Ordering::Relaxed);
        let _ = RevokeDragDrop(h);
        let _ = DestroyWindow(h);
        OleUninitialize();
    }
}

/// Полку убрали: ловушка больше не нужна. Поток спит в ожидании сообщений, пустое его будит.
pub fn leave() {
    let h = HWND(CATCHER.load(Ordering::Relaxed) as _);
    if !h.0.is_null() {
        let _ = unsafe { PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

/// Ставит ловушку над островком или прячет её.
pub fn catch(area: Option<Hit>) {
    let h = HWND(CATCHER.load(Ordering::Relaxed) as _);
    if h.0.is_null() {
        return;
    }
    unsafe {
        let _ = match area {
            Some(a) => SetWindowPos(h, Some(HWND_TOPMOST), a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOACTIVATE | SWP_SHOWWINDOW),
            None => SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_HIDEWINDOW),
        };
    }
}

pub fn data_object(paths: &[String]) -> Result<IDataObject> {
    unsafe { items(paths)?.BindToHandler(None, &BHID_DataObject) }
}

pub fn items(paths: &[String]) -> Result<IShellItemArray> {
    unsafe {
        let ids: Vec<*const ITEMIDLIST> =
            paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_str())) as *const _).filter(|p: &*const ITEMIDLIST| !p.is_null()).collect();
        let data = if ids.is_empty() { Err(E_FAIL.into()) } else { SHCreateShellItemArrayFromIDLists(&ids) };
        for id in ids {
            ILFree(Some(id));
        }
        data
    }
}

/// Сколько из этих файлов система готова отдать наружу. Нужно самопроверке.
pub fn probe(paths: &[String]) -> Result<u32> {
    unsafe {
        let _ = OleInitialize(None);
        SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(&data_object(paths)?)?.GetCount()
    }
}

/// Перетаскивание с полки наружу. Возвращается, когда кнопку отпустили; `true`, если файлы приняли.
/// Перенос не предлагаем, только копию или ярлык: исходный файл остаётся на месте.
pub fn drag(paths: &[String]) -> bool {
    // пока просьба шла сюда, кнопку могли уже отпустить
    if !held() || DRAGGING.swap(true, Ordering::Relaxed) {
        return false;
    }
    let me = unsafe { GetCurrentThreadId() };
    let _ = std::thread::Builder::new().name("drag".into()).spawn(move || let_go(me));
    let done = unsafe {
        let _ = OleInitialize(None);
        data_object(paths).and_then(|data| SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK))
    };
    DRAGGING.store(false, Ordering::Relaxed);
    done.is_ok_and(|effect| effect.0 != 0)
}

/// Кнопка мыши зажата (правая у тех, кто поменял кнопки местами).
fn held() -> bool {
    [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

/// Перетаскивание Windows ждёт движения мыши. Пропустит, как отпустили кнопку, и будет ждать вечно,
/// а островок вместе с ним. Подсказываем ему движение, пока оно не кончится.
fn let_go(owner: u32) {
    let mut free = 0;
    while DRAGGING.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        free = if held() { 0 } else { free + 1 };
        if free > 4 {
            let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            unsafe {
                if GetGUIThreadInfo(owner, &mut g).is_ok() && !g.hwndCapture.is_invalid() {
                    let _ = PostMessageW(Some(g.hwndCapture), WM_MOUSEMOVE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow() {
        // белый квадрат 92 на 92: в одной точке экрана две своих, поле 20
        let p = shaded(&[255; 92 * 92 * 4], 92, 92);
        assert_eq!((p.1, p.2), (132, 132));
        let at = |x: usize, y: usize| &p.0[(y * 132 + x) * 4..][..4];
        assert_eq!(at(66, 66), [255; 4]);
        assert_eq!(at(0, 0), [0; 4], "до края поля тень не доходит");
        let (up, down) = (at(66, 16)[3], at(66, 116)[3]);
        assert!(down > up && up > 0 && at(66, 116)[..3] == [0; 3], "тень чёрная и сдвинута вниз: {up} {down}");
        // широкая картинка упирается в ширину плитки
        let p = shaded(&[255; 157 * 40 * 4], 157, 40);
        assert_eq!((p.1, p.2), (197, 80));
    }
}
