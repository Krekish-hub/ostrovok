//! Bounded opt-in comparison of the old retention policy and scale retirement.
//! Hidden window, synthetic surfaces, no installed profile or desktop capture.
use super::*;
use windows::core::Interface;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::GetCurrentProcess;

fn memory(g: &Gear) -> Value {
    unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).unwrap();
        let adapter = g.card.bare().0.cast::<IDXGIDevice>().unwrap().GetAdapter().unwrap();
        let software = adapter.cast::<IDXGIAdapter1>().unwrap().GetDesc1().unwrap().Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
        let usage = |segment| -> Option<u64> {
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            adapter.cast::<IDXGIAdapter3>().ok()?.QueryVideoMemoryInfo(0, segment, &mut info).ok()?;
            Some(info.CurrentUsage)
        };
        json!({"private_bytes":m.PrivateUsage,"working_set":m.WorkingSetSize,"software":software,
            "dxgi_local_bytes":usage(DXGI_MEMORY_SEGMENT_GROUP_LOCAL),"dxgi_nonlocal_bytes":usage(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL),
            "brushes":g.paints.len(),"sheets":g.pile.count.get(),
            "canvas_bytes":g.paints.iter().map(|p| u64::from(p.size.0)*u64::from(p.size.1)*4).sum::<u64>()})
    }
}

#[test]
#[ignore = "bounded hidden-window memory comparison; run in fresh isolated processes"]
fn retention_memory() {
    let mode = std::env::var("OSTROVOK_CACHE_MODE").expect("baseline or retired");
    assert!(matches!(mode.as_str(), "baseline" | "retired"));
    struct Hidden(HWND);
    impl std::ops::Drop for Hidden {
        fn drop(&mut self) { let _ = unsafe { DestroyWindow(self.0) }; }
    }
    let h = Hidden(unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("STATIC"), w!("cache memory probe"), WS_POPUP, -32000, -32000, 64, 64,
        None, None, Some(GetModuleHandleW(None).unwrap().into()), None).unwrap() });
    assert!(!unsafe { IsWindowVisible(h.0) }.as_bool());
    let mut g = Gear::new(h.0).unwrap();
    let sheets = [g.sheet((960,720),1.5,true).unwrap(),g.sheet((640,480),1.0,true).unwrap()];
    let draw = |g: &mut Gear, n: usize| {
        let s = &sheets[n];
        let p = g.paint(s.scale,s.size).unwrap();
        p.begin();
        p.fill(r(0.0,0.0,640.0,480.0),0.0,0x183848FF);
        p.fill(r(10.0,10.0,200.0,100.0),8.0,0x80A0C0FF);
        p.end().unwrap();
        g.lay(s.scale,&s.face,s.size).unwrap();
        unsafe { g.stage.Commit().unwrap() };
    };
    draw(&mut g,0); draw(&mut g,1);
    std::thread::sleep(std::time::Duration::from_millis(150));
    let before = memory(&g);
    if mode == "retired" {
        g.retire(10.0,|k|k==1.0);
        g.retire(71.0,|k|k==1.0);
    }
    // Same ordinary submission in both modes. No DwmFlush, driver Trim or forced device cleanup.
    draw(&mut g,1);
    std::thread::sleep(std::time::Duration::from_millis(150));
    let after = memory(&g);
    assert_eq!(g.paints.len(),if mode=="retired" {1} else {2});
    assert_eq!(g.pile.count.get(),2);
    draw(&mut g,0);
    let returned = memory(&g);
    assert_eq!((g.paints.len(),g.pile.count.get()),(2,2));
    println!("{}",json!({"probe":"widget_cache_retention_v1","mode":mode,"before":before,"after":after,"returned":returned}));
}
