//! Окно Windows «Открыть»: человек выбирает картинку или видео для своих обоев. Живёт в отдельном процессе:
//! вместе с окном Windows грузит половину Проводника и чужие расширения, и островок держал бы их в памяти до выхода.
use crate::wall::own::{FILMS, PICS};
use serde_json::{json, Value};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{Result, GUID, HSTRING, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// По этой метке Windows помнит, в какой папке выбирали в прошлый раз.
const OURS: GUID = GUID::from_u128(0x7c1f3f0e_52a4_4b1e_9d3a_0f6be2a7c915);

/// Просит выбрать и ждёт ответа в своём потоке. Второе окно поверх первого не открываем.
pub fn ask() {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        if let Some(path) = answer() {
            crate::isle::tell(json!({"t": "own", "pick": path}));
        }
        OPEN.store(false, Ordering::Release);
    });
}

fn answer() -> Option<String> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new(std::env::current_exe().ok()?).arg("--pick").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().ok()?;
    // кнопку нажали у нас, значит, и окну можно выйти вперёд
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    let mut said = String::new();
    let _ = child.stdout.take()?.read_to_string(&mut said);
    let _ = child.wait();
    serde_json::from_str::<Value>(&said).ok()?["pick"].as_str().map(String::from)
}

/// Сам процесс с окном.
pub fn serve() {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("OSTROVOK_PICK") {
        return println!("{}", json!({"pick": path.to_string_lossy()}));
    }
    if let Ok(path) = unsafe { choose() } {
        println!("{}", json!({"pick": path}));
    }
}

unsafe fn choose() -> Result<String> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let ask: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    let list = |all: &[&str]| HSTRING::from(all.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
    let kinds = [
        (HSTRING::from(t!("Картинки и видео", "Pictures and videos")), list(&[&PICS[..], &FILMS[..]].concat())),
        (HSTRING::from(t!("Картинки", "Pictures")), list(&PICS)),
        (HSTRING::from(t!("Видео", "Videos")), list(&FILMS)),
    ];
    let kinds = kinds.each_ref().map(|(name, list)| COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(list.as_ptr()) });
    ask.SetClientGuid(&OURS)?;
    ask.SetFileTypes(&kinds)?;
    ask.SetTitle(&HSTRING::from(t!("Своё на рабочий стол", "Your own wallpaper")))?;
    ask.SetOkButtonLabel(&HSTRING::from(t!("Поставить", "Set")))?;
    ask.SetOptions(ask.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT)?;
    if let Ok(pics) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
        let _ = ask.SetDefaultFolder(&pics);
    }
    ask.Show(None)?;
    let name = ask.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let path = name.to_string().unwrap_or_default();
    CoTaskMemFree(Some(name.0 as _));
    Ok(path)
}
