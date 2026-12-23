//! Полка: файлы, которые положили на островок. Храним только пути, сами файлы никуда не переносим.
use crate::{sys, Hit, Msg};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Receiver;
use tao::event_loop::EventLoopProxy;
use windows::core::{implement, w, Interface, Ref, Result, HSTRING};
use windows::Storage::FileProperties::ThumbnailMode;
use windows::Storage::Streams::IRandomAccessStreamWithContentType;
use windows::Storage::{StorageFile, StorageFolder};
use windows::Win32::Foundation::{COLORREF, E_FAIL, HWND, LPARAM, LRESULT, POINTL, WPARAM};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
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

fn picture(path: &str, dir: bool) -> Result<String> {
    let name = HSTRING::from(path);
    let mode = ThumbnailMode::SingleItem;
    let image = if dir {
        StorageFolder::GetFolderFromPathAsync(&name)?.join()?.GetThumbnailAsyncOverloadDefaultOptions(mode, 96)?.join()?
    } else {
        StorageFile::GetFileFromPathAsync(&name)?.join()?.GetThumbnailAsyncOverloadDefaultOptions(mode, 96)?.join()?
    };
    sys::data_url(&image.cast::<IRandomAccessStreamWithContentType>()?)
}

/// Отдельный поток: сетевой диск может отвечать секундами.
pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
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
                        "url": meta.as_ref().and_then(|_| picture(&path, dir).ok()),
                    })));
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
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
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
    DRAGGING.store(true, Ordering::Relaxed);
    let done = unsafe {
        let _ = OleInitialize(None);
        data_object(paths).and_then(|data| SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK))
    };
    DRAGGING.store(false, Ordering::Relaxed);
    done.is_ok_and(|effect| effect.0 != 0)
}
