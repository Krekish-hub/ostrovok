//! «Показать в папке» из других программ: на пару секунд представляемся Windows окном Проводника,
//! чтобы узнать, какой файл выделить. Почти все методы здесь пустые: их никто не зовёт, но без них нас не признают.
use std::time::{Duration, Instant};
use windows::core::{implement, IUnknownImpl, Interface, Ref, Result, BOOL, BSTR, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{IOleWindow_Impl, OLEMENUGROUPWIDTHS};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Controls::{LPFNSVADDPROPSHEETPAGE, TBBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Окно проводника для Windows: ровно столько, чтобы ему сказали, какой файл выделить.
#[implement(IWebBrowserApp, IServiceProvider, IShellBrowser, IShellView)]
struct Pose {
    window: HWND,
    picked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    folder: *const ITEMIDLIST,
}

/// «Показать в папке» из браузера открывает папку и ждёт до 20 секунд, пока в списке окон Windows появится окно
/// с ней, чтобы выделить файл. Встаём в этот список на пару секунд и передаём выделенное нашему окну.
pub unsafe fn pose(path: &str) -> Option<Vec<String>> {
    let folder = ILCreateFromPathW(&HSTRING::from(path));
    if folder.is_null() {
        return None;
    }
    let picked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    // называем только своё невидимое окно: тому, чей номер отдали, Windows потом велит спрятаться
    let own = CreateWindowExW(WS_EX_NOACTIVATE, windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap_or_default();
    let me: IWebBrowserApp = Pose { window: own, picked: picked.clone(), folder }.into();
    let place = InitVariantFromBuffer(folder as _, ILGetSize(Some(folder))).ok()?;
    // порядок и вид записи те же, что у окон самого Проводника, иначе ожидающий её не узнает
    let early = all.RegisterPending(GetCurrentThreadId() as i32, &place, &VARIANT::default(), SWC_BROWSER).ok();
    // забытая запись осталась бы у Проводника, и следующий «Показать в папке» ждал бы её 20 секунд
    let forget = || drop(early.map(|c| all.Revoke(c)));

    let Ok(card) = all.Register(&me, own.0 as i32, SWC_BROWSER) else {
        forget();
        return None;
    };
    let _ = all.OnNavigate(card, &place);
    let _ = all.OnActivated(card, VARIANT_TRUE);
    let (began, mut m) = (Instant::now(), MSG::default());
    let (mut n, mut last) = (0, Instant::now());
    // выделяют по одному: ждём, пока перестанут
    while began.elapsed() < Duration::from_millis(3000) && (n == 0 || last.elapsed() < Duration::from_millis(200)) {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if picked.borrow().len() != n {
            (n, last) = (picked.borrow().len(), Instant::now());
        }
        MsgWaitForMultipleObjectsEx(None, 40, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
    let _ = all.Revoke(card);
    forget();
    let list = picked.take();
    (!list.is_empty()).then_some(list)
}

#[rustfmt::skip]
#[allow(non_snake_case)]
impl IDispatch_Impl for Pose_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> { Ok(0) }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> { Err(E_NOTIMPL.into()) }
    fn GetIDsOfNames(&self, _: *const GUID, _: *const PCWSTR, _: u32, _: u32, _: *mut i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Invoke(&self, _: i32, _: *const GUID, _: u32, _: DISPATCH_FLAGS, _: *const DISPPARAMS, _: *mut VARIANT, _: *mut EXCEPINFO, _: *mut u32) -> Result<()> { Err(E_NOTIMPL.into()) }
}

/// SID_SFolderView: в заголовках Windows есть, в библиотеке windows нет.
const FOLDER_VIEW: GUID = GUID::from_u128(0xcde725b0_ccc9_4519_917e_325d72fab4ce);

impl IServiceProvider_Impl for Pose_Impl {
    fn QueryService(&self, service: *const GUID, riid: *const GUID, out: *mut *mut std::ffi::c_void) -> Result<()> {
        unsafe {
            if ![SID_STopLevelBrowser, FOLDER_VIEW].contains(&*service) {
                return Err(E_NOINTERFACE.into());
            }
            self.to_interface::<IShellBrowser>().query(riid, out).ok()
        }
    }
}

#[rustfmt::skip]
impl IOleWindow_Impl for Pose_Impl {
    fn GetWindow(&self) -> Result<HWND> { Ok(self.window) }
    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> { Ok(()) }
}

#[rustfmt::skip]
impl IShellBrowser_Impl for Pose_Impl {
    fn InsertMenusSB(&self, _: HMENU, _: *mut OLEMENUGROUPWIDTHS) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn SetMenuSB(&self, _: HMENU, _: isize, _: HWND) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn RemoveMenusSB(&self, _: HMENU) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn SetStatusTextSB(&self, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn EnableModelessSB(&self, _: BOOL) -> Result<()> { Ok(()) }
    fn TranslateAcceleratorSB(&self, _: *const MSG, _: u16) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn BrowseObject(&self, _: *const ITEMIDLIST, _: u32) -> Result<()> { Ok(()) }
    fn GetViewStateStream(&self, _: u32) -> Result<IStream> { Err(E_NOTIMPL.into()) }
    fn GetControlWindow(&self, _: u32) -> Result<HWND> { Err(E_NOTIMPL.into()) }
    fn SendControlMsg(&self, _: u32, _: u32, _: WPARAM, _: LPARAM, _: *mut LRESULT) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn QueryActiveShellView(&self) -> Result<IShellView> { Ok(self.to_interface()) }
    fn OnViewWindowActive(&self, _: Ref<IShellView>) -> Result<()> { Ok(()) }
    fn SetToolbarItems(&self, _: *const TBBUTTON, _: u32, _: u32) -> Result<()> { Ok(()) }
}

#[rustfmt::skip]
impl IShellView_Impl for Pose_Impl {
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT { S_FALSE }
    fn EnableModeless(&self, _: BOOL) -> Result<()> { Ok(()) }
    fn UIActivate(&self, _: u32) -> Result<()> { Ok(()) }
    fn Refresh(&self) -> Result<()> { Ok(()) }
    fn CreateViewWindow(&self, _: Ref<IShellView>, _: *const FOLDERSETTINGS, _: Ref<IShellBrowser>, _: *const RECT) -> Result<HWND> { Err(E_NOTIMPL.into()) }
    fn DestroyViewWindow(&self) -> Result<()> { Ok(()) }
    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> { Err(E_NOTIMPL.into()) }
    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Result<()> { Ok(()) }
    fn SaveViewState(&self) -> Result<()> { Ok(()) }
    fn SelectItem(&self, item: *const ITEMIDLIST, how: u32) -> Result<()> {
        if !item.is_null() && how & SVSI_SELECT.0 as u32 != 0 {
            unsafe {
                let full = ILCombine(Some(self.folder), Some(item));
                let mut b = [0u16; 1024];
                if SHGetPathFromIDListEx(full, &mut b, GPFIDL_DEFAULT).as_bool() {
                    self.picked.borrow_mut().push(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]));
                }
                ILFree(Some(full));
            }
        }
        Ok(())
    }
    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, _: *mut *mut std::ffi::c_void) -> Result<()> { Err(E_NOINTERFACE.into()) }
}

#[rustfmt::skip]
impl IWebBrowser_Impl for Pose_Impl {
    fn GoBack(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn GoForward(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn GoHome(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn GoSearch(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Navigate(&self, _: &BSTR, _: *const VARIANT, _: *const VARIANT, _: *const VARIANT, _: *const VARIANT) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Refresh(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Refresh2(&self, _: *const VARIANT) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Stop(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Application(&self) -> Result<IDispatch> { Err(E_NOTIMPL.into()) }
    fn Parent(&self) -> Result<IDispatch> { Err(E_NOTIMPL.into()) }
    fn Container(&self) -> Result<IDispatch> { Err(E_NOTIMPL.into()) }
    fn Document(&self) -> Result<IDispatch> { Ok(self.to_interface::<IWebBrowserApp>().into()) }
    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> { Err(E_NOTIMPL.into()) }
    fn Type(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn Left(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn SetLeft(&self, _: i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Top(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn SetTop(&self, _: i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Width(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn SetWidth(&self, _: i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Height(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn SetHeight(&self, _: i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn LocationName(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn LocationURL(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn Busy(&self) -> Result<VARIANT_BOOL> { Err(E_NOTIMPL.into()) }
}

#[rustfmt::skip]
impl IWebBrowserApp_Impl for Pose_Impl {
    fn Quit(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn GetProperty(&self, _: &BSTR) -> Result<VARIANT> { Err(E_NOTIMPL.into()) }
    fn Name(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn HWND(&self) -> Result<SHANDLE_PTR> { Ok(SHANDLE_PTR(self.window.0 as isize)) }
    fn FullName(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn Path(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn Visible(&self) -> Result<VARIANT_BOOL> { Err(E_NOTIMPL.into()) }
    fn SetVisible(&self, _: VARIANT_BOOL) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn StatusBar(&self) -> Result<VARIANT_BOOL> { Err(E_NOTIMPL.into()) }
    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn StatusText(&self) -> Result<BSTR> { Err(E_NOTIMPL.into()) }
    fn SetStatusText(&self, _: &BSTR) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn ToolBar(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn SetToolBar(&self, _: i32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn MenuBar(&self) -> Result<VARIANT_BOOL> { Err(E_NOTIMPL.into()) }
    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn FullScreen(&self) -> Result<VARIANT_BOOL> { Err(E_NOTIMPL.into()) }
    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Result<()> { Err(E_NOTIMPL.into()) }
}
