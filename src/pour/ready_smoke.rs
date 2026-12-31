//! Только одноразовая Windows CI: свой источник, настоящий путь подготовки и анимации.
use super::*;

#[test]
#[ignore = "strict ephemeral Windows CI own-window preparation lifecycle"]
fn dock_preparation_lifecycle() {
    assert!(std::env::var("GITHUB_ACTIONS").as_deref()==Ok("true")
        && std::env::var("RUNNER_ENVIRONMENT").as_deref()==Ok("github-hosted")
        && std::env::var("RUNNER_OS").as_deref()==Ok("Windows"), "CI only: no actions performed");
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        assert!(GetSystemMetrics(SM_XVIRTUALSCREEN) > -4280, "fixture must be outside desktop");
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let _shared = std::env::var_os("OSTROVOK_DOCK").map(|_| crate::paint::Card::wake().unwrap());
    struct Own(u32);
    impl Drop for Own {
        fn drop(&mut self) { let _ = unsafe { PostThreadMessageW(self.0,WM_QUIT,WPARAM(0),LPARAM(0)) }; }
    }
    let (h, id) = super::tests::other(lens::tool());
    let _own = Own(id);
    struct Session(Pour);
    impl std::ops::Deref for Session { type Target=Pour; fn deref(&self)->&Pour { &self.0 } }
    impl std::ops::DerefMut for Session { fn deref_mut(&mut self)->&mut Pour { &mut self.0 } }
    impl Drop for Session { fn drop(&mut self) { self.0.answer(Ask::Close); } }
    let mut p = Session(Pour::new(super::tests::away,super::tests::quietly,super::tests::quietly));
    let counts = [0,1,2].map(|n|DONE[n].load(Ordering::Relaxed));
    let place = frame(h).expect("own window frame");
    p.answer(Ask::Soon(h.0 as isize,true));
    assert!(p.ready.as_ref().is_some_and(|r|r.h==h), "real preparation failed: {:?}",p.told);
    let d = p.mesh.as_ref().unwrap().gpu.d.clone();
    let before = lens::grab(p.glass,&d).expect("prepared composition capture");
    for n in 0..36 {
        unsafe { SetWindowTextW(h,&windows::core::HSTRING::from(format!("synthetic dynamic frame {n:03}"))).unwrap() };
        pump();
        p.tend();
        assert!(p.ready.is_some());
        std::thread::sleep(Duration::from_millis(30));
    }
    p.tend();
    let after = lens::grab(p.glass,&d).expect("updated composition capture");
    assert_eq!((before.1,before.2),(after.1,after.2));
    assert!(before.0!=after.0,"prepared picture must follow the new source frames");
    assert_eq!(frame(h),Some(place));
    assert!(!iconic(h));
    p.answer(Ask::Soon(0,false));
    assert!(p.ready.is_none() && !unsafe { IsWindowVisible(p.glass) }.as_bool());
    assert!(!iconic(h),"leaving hover must not minimize the source");
    // Advance only the resource-idle checkpoint, without waiting or changing animation clocks.
    p.used = Instant::now()-IDLE-Duration::from_secs(1);
    p.tend();
    assert!(p.mesh.is_none() && p.early.is_none());
    p.answer(Ask::Soon(h.0 as isize,true));
    assert!(p.ready.is_some() && p.mesh.is_some(),"preparation must recover after idle cleanup");
    p.answer(Ask::Down(h.0 as isize));
    assert!(iconic(h) && p.ready.is_none(),"dock minimize failed: {:?}",p.told);
    p.answer(Ask::Up(h.0 as isize));
    assert!(!iconic(h) && frame(h)==Some(place),"dock restore failed: {:?}",p.told);
    assert!(p.told.is_empty(),"unexpected fallback: {:?}",p.told);
    assert_eq!([0,1,2].map(|n|DONE[n].load(Ordering::Relaxed)-counts[n]),[1,1,0],"must really animate both ways without even an unnamed fallback");
    assert!(!p.slipped,"source must not appear before the animation lands");
    drop(p);
    println!("PASS real Soon -> dynamic prepared composition -> leave -> idle cleanup -> prepare -> Down -> Up -> Close; own offscreen windows only");
}
