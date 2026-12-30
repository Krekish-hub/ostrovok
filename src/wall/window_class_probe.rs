use super::{is_desk, on_desk};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThread;
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, w, l)
}

struct Fixture {
    instance: HINSTANCE,
    classes: Vec<PCWSTR>,
    windows: Vec<HWND>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            for h in self.windows.drain(..).rev() {
                let _ = DestroyWindow(h);
            }
            for name in self.classes.drain(..).rev() {
                let _ = UnregisterClassW(name, Some(self.instance));
            }
        }
    }
}

impl Fixture {
    fn new() -> Self {
        unsafe {
            let instance = GetModuleHandleW(None).unwrap().into();
            let mut f = Self { instance, classes: Vec::new(), windows: Vec::new() };
            let other = w!("OstrovokProbeOther");
            for name in [other, w!("Progman"), w!("WorkerW"), w!("OstrovokPal"), w!("OstrovokWid")] {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: instance,
                    lpszClassName: name,
                    ..Default::default()
                };
                assert_ne!(RegisterClassW(&class), 0, "fixture requires its own class");
                f.classes.push(name);
            }
            for &name in &f.classes {
                let root = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, name, w!(""), WS_POPUP,
                    0, 0, 8, 8, None, None, Some(instance), None,
                ).unwrap();
                f.windows.push(root);
                let child = CreateWindowExW(
                    WS_EX_NOACTIVATE, other, w!(""), WS_CHILD,
                    0, 0, 4, 4, Some(root), None, Some(instance), None,
                ).unwrap();
                f.windows.push(child);
            }
            f
        }
    }
}

#[test]
fn hidden_window_classes() {
    let mut f = Fixture::new();
    let null = HWND::default();
    unsafe {
        assert!(!on_desk(null));
        assert!(!super::widget_for_test(null));
        assert!(!is_desk(null, null));
        for (i, &h) in f.windows.iter().enumerate() {
            assert_eq!(on_desk(h), i >= 2);
            assert_eq!(super::widget_for_test(h), matches!(i, 8 | 9));
            assert_eq!(is_desk(h, null), i >= 2);
            assert!(is_desk(h, f.windows[0]));
        }
        let stale = f.windows[8];
        let popup = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, f.classes[0], w!(""), WS_POPUP,
            0, 0, 8, 8, Some(stale), None, Some(f.instance), None,
        ).unwrap();
        f.windows.push(popup);
        assert!(GetAncestor(popup, GA_ROOT) == popup);
        assert!(!on_desk(popup));
        assert!(!is_desk(popup, stale));
        assert!(!super::widget_for_test(popup));
        DestroyWindow(popup).unwrap();
        f.windows.pop();
        DestroyWindow(stale).unwrap(); // also destroys its child
        f.windows.truncate(8);
        assert!(!on_desk(stale));
        assert!(!super::widget_for_test(stale));
        assert!(!is_desk(stale, f.windows[0]));
        // Preserve the legacy root == desk shortcut even if both are null.
        assert!(is_desk(stale, null));
    }
}

fn cycles() -> u64 {
    let mut n = 0;
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n).unwrap() };
    n
}

fn sweep(handles: &[HWND]) -> usize {
    let mut checksum = 0;
    for _ in 0..250 {
        for &h in handles {
            checksum += unsafe { is_desk(h, HWND::default()) } as usize;
            checksum += on_desk(h) as usize;
        }
    }
    checksum
}

#[test]
#[ignore = "Run alone with --test-threads=1 --nocapture"]
fn window_class_cycles() {
    let f = Fixture::new();
    assert_eq!(sweep(&f.windows), 4000);
    for sample in 1..=3 {
        let before = cycles();
        let start = Instant::now();
        let checksum = sweep(&f.windows);
        let elapsed = start.elapsed();
        let used = cycles() - before;
        assert_eq!(checksum, 4000);
        println!(
            "sample={sample} calls=5000 wall_ms={:.3} thread_cycles={used} checksum={checksum}",
            elapsed.as_secs_f64() * 1000.0,
        );
    }
}
