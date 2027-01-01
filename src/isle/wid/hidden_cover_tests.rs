//! Синтетические обложки и отдельная поверхность Direct2D без окон и ввода.
use super::*;

const RED: [u8; 4] = [10, 20, 230, 255];
const BLUE: [u8; 4] = [230, 20, 10, 255];

fn cover(pixel: [u8; 4]) -> Cover {
    let side = 256u32;
    let len = side * side * 4;
    let mut bmp = b"BM".to_vec();
    for word in [54 + len, 0, 54, 40, side, side, 1 | (32 << 16), 0, len, 0, 0, 0, 0] {
        bmp.extend(word.to_le_bytes());
    }
    bmp.extend(pixel.repeat((side * side) as usize));
    Cover::of(&bmp).expect("synthetic BMP decoded by WIC")
}

fn fixture(count: usize) -> Desk {
    let mut d = Desk {
        h: HWND::default(), act: Box::new(|_| {}), on: true, covered: false, asleep: false,
        born: Instant::now(), now: 0.0, last: 0.0, moving: false, tiles: Vec::new(), carry: None,
        edit: None, screens: Vec::new(), queue: Vec::new(), pending_adds: Vec::new(), screen_override: None, told: None, root: (0, 0), pace: 1,
        gear: None, failed: -9.0, look: Look::read(&Value::Null, tint::GRAY), skin: 0,
        light: false, lite: false, still: false, looks: VecDeque::new(), looked: -9.0,
        top: false, wants: (false, false, false), loaded: -9.0, read: [NEVER; 2], asked: HashMap::new(),
        hidden: None, feed: Feed::default(), hooks: Vec::new(), blind: Vec::new(), stiff: false,
        #[cfg(debug_assertions)] sent: Vec::new(),
        #[cfg(debug_assertions)] count: [0; 4],
    };
    d.feed.heard(&json!({"t":"media","title":"Fixture","artist":"Test","playing":false,"pos":10,"dur":100}), 0.0);
    d.feed.cover = Some(cover(RED));
    let screen = Screen { name: "A".into(), id: "test".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0 };
    let tone = Tone::new(&d.look, false);
    let (w, h) = Size::S.wh();
    for id in 1..=count {
        let slot = Slot { id, kind: Kind::Tune, size: Size::S, face: 0, at: Place::read(&Value::Null) };
        let mut face = Face::default();
        face.apart = true;
        d.tiles.push(Tile {
            trap: HWND::default(), at: (0.0, 0.0), screen: screen.clone(),
            x: Spring::at(0.0), y: Spring::at(0.0), w: Spring::at(w), h: Spring::at(h),
            big: Spring::at(1000.0), tilt: Spring::at(0.0), seen: Tw::at(1.0), room: (w, h),
            face, sheet: None, tone: (tone, tone, Tw::at(1.0)), dirty: true, shown: true,
            gone: false, brisk: 0.0, painted: 0.0, rolls: false, stamp: Stamp::default(),
            mood: d.feed.mood(slot.kind), back: None, slot,
        });
    }
    d
}

/// Use the same windowless host fixture: requests for present cards must not even visit screens().
#[test]
fn quick_set_host_deduplicates_live_and_queued_cards() {
    let mut d = fixture(2);
    d.queue.push(Slot { id: 7, kind: Kind::Clock, size: Size::S, face: 0, at: Place::read(&Value::Null) });
    let before = d.tiles.iter().map(|t| t.slot.clone()).collect::<Vec<_>>();
    for _ in 0..3 {
        d.said(&json!({"t":"wid", "add-missing":["tune", "clock", "tune", "clock", "invalid"]}));
    }
    assert_eq!(d.tiles.iter().map(|t| t.slot.clone()).collect::<Vec<_>>(), before);
    assert_eq!(d.queue.len(), 1);
    assert!(d.screens.is_empty(), "no desktop placement was needed");
    d.tiles[0].gone = true;
    assert!(d.has_kind(Kind::Tune));
    d.tiles[1].gone = true;
    assert!(!d.has_kind(Kind::Tune), "a removed card can be added again");
    assert!(d.has_kind(Kind::Clock));
}

fn waiting_desktop() -> (Desk, Screen, Slot) {
    let mut d = fixture(0);
    // Keep host placement deterministic and avoid rendering or real monitor changes.
    d.asleep = true;
    d.screen_override = Some(Vec::new());
    let screen = Screen { name: "A".into(), id: "test".into(), x: -12000, y: 0, w: 1920, h: 1080, scale: 1.0 };
    let slot = Slot { id: 7, kind: Kind::Clock, size: Size::S, face: 2, at: Place::pin((32.0, 40.0), Size::S, &screen) };
    (d, screen, slot)
}

#[test]
fn quick_set_waits_for_monitor_and_restores_exact_saved_card() {
    let (mut d, screen, saved) = waiting_desktop();
    let messages = std::sync::Arc::new(Mutex::new(Vec::new()));
    let out = messages.clone();
    d.act = Box::new(move |v| out.lock().unwrap().push(v));
    let preset = json!({"t":"wid","on":true,"list":[saved.json()],"add-missing":["clock","month","focus","month","invalid"]});
    for _ in 0..3 {
        d.said(&preset);
        assert!(d.tiles.is_empty());
        assert_eq!(d.queue, [saved.clone()]);
        assert_eq!(d.pending_adds, [PendingAdd::Missing(Kind::Month), PendingAdd::Missing(Kind::Focus)]);
    }
    assert!(messages.lock().unwrap().iter().all(|v| !v["list"].is_array()), "no fake coordinates or destructive save before enumeration");
    assert_eq!(d.turn(), Next::Sleep(u32::MAX), "no permanent polling");

    // WM_DISPLAYCHANGE/WM_SETTINGCHANGE enqueue Ev::Screens; the normal turn must
    // process it even while the scene is empty and rendering is asleep.
    d.covered = true;
    d.screen_override = Some(vec![screen]);
    put(Ev::Screens);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    let live = d.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.clone()).collect::<Vec<_>>();
    assert_eq!(live.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Clock, Kind::Month, Kind::Focus]);
    assert_eq!(live[0], saved, "existing face, size, ID and position unchanged");
    assert!(d.queue.is_empty() && d.pending_adds.is_empty());
    assert_eq!(messages.lock().unwrap().iter().filter_map(|v| v["list"].as_array()).last().unwrap(), &live.iter().map(Slot::json).collect::<Vec<_>>());

    d.said(&json!({"t":"wid","add-missing":["clock","month","focus"]}));
    assert_eq!(d.tiles.len(), 3);
    assert!(d.pending_adds.is_empty());
}

#[test]
fn quick_set_off_cancels_missing_intent_without_losing_saved_card() {
    let (mut d, screen, saved) = waiting_desktop();
    d.said(&json!({"t":"wid","on":true,"list":[saved.json()],"add-missing":["clock","month","focus"]}));
    assert_eq!(d.pending_adds.len(), 2);
    d.said(&json!({"t":"wid","on":false}));
    assert!(d.pending_adds.is_empty());
    d.screen_override = Some(vec![screen]);
    put(Ev::Screens);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    assert!(d.tiles.is_empty());
    assert_eq!(d.queue, [saved.clone()]);
    d.said(&json!({"t":"wid","on":true,"list":[saved.json()]}));
    assert_eq!(d.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.clone()).collect::<Vec<_>>(), [saved]);
    assert!(d.pending_adds.is_empty());
}

#[test]
fn queued_saved_cards_wake_on_screen_event_even_without_preset() {
    let (mut d, screen, saved) = waiting_desktop();
    d.said(&json!({"t":"wid","on":true,"list":[saved.json()]}));
    assert!(d.pending_adds.is_empty() && d.tiles.is_empty());
    d.covered = true;
    d.screen_override = Some(vec![screen]);
    put(Ev::Screens);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    assert_eq!(d.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.clone()).collect::<Vec<_>>(), [saved]);
    assert!(d.queue.is_empty());
}

#[test]
fn manual_adds_wait_for_primary_monitor_and_preserve_order_with_presets() {
    let (mut d, screen, saved) = waiting_desktop();
    let messages = std::sync::Arc::new(Mutex::new(Vec::new()));
    let out = messages.clone();
    d.act = Box::new(move |v| out.lock().unwrap().push(v));
    d.said(&json!({"t":"wid","on":true,"list":[saved.json()],"add":["month","month"]}));
    d.said(&json!({"t":"wid","add-missing":["clock","month","focus"]}));
    d.said(&json!({"t":"wid","add":["focus"]})); // intentional duplicate after the preset
    d.said(&json!({"t":"wid","add-missing":["clock","month","focus"]}));
    assert_eq!(d.pending_adds, [
        PendingAdd::Manual(Kind::Month), PendingAdd::Manual(Kind::Month),
        PendingAdd::Missing(Kind::Focus), PendingAdd::Manual(Kind::Focus)
    ]);
    assert_eq!(d.queue, [saved.clone()]);
    assert!(messages.lock().unwrap().iter().all(|v| !v["list"].is_array()));
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));

    d.covered = true;
    d.screen_override = Some(vec![screen.clone()]);
    put(Ev::Screens);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    let live = d.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.clone()).collect::<Vec<_>>();
    assert_eq!(live.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Clock, Kind::Month, Kind::Month, Kind::Focus, Kind::Focus]);
    assert_eq!(live[0], saved);
    assert!(live.iter().all(|s| s.at.id == screen.id));
    assert!(d.queue.is_empty() && d.pending_adds.is_empty());
    assert_eq!(messages.lock().unwrap().iter().filter_map(|v| v["list"].as_array()).last().unwrap(), &live.iter().map(Slot::json).collect::<Vec<_>>());
}

#[test]
fn manual_waiting_adds_are_bounded_and_keep_actual_desktop_limit() {
    let (mut d, screen, saved) = waiting_desktop();
    let messages = std::sync::Arc::new(Mutex::new(Vec::new()));
    let out = messages.clone();
    d.act = Box::new(move |v| out.lock().unwrap().push(v));
    d.said(&json!({"t":"wid","on":true,"list":[saved.json()],"add":vec!["clock"; MANY + 2]}));
    assert_eq!(d.pending_adds.len(), MANY);
    assert_eq!(messages.lock().unwrap().iter().filter(|v| v["full"] == true).count(), 2);

    d.covered = true;
    d.screen_override = Some(vec![screen]);
    put(Ev::Screens);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    let live = d.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.clone()).collect::<Vec<_>>();
    assert_eq!(live.len(), MANY);
    assert_eq!(live[0], saved);
    let ids = live.iter().map(|s| s.id).collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), MANY);
    assert_eq!(messages.lock().unwrap().iter().filter(|v| v["full"] == true).count(), 3, "the saved card occupies one of the slots");
    assert!(d.pending_adds.is_empty());
}

#[test]
fn manual_only_startup_and_off_cancellation_do_not_require_a_saved_list() {
    let (mut d, screen, _) = waiting_desktop();
    let defaults = json!({"t":"wid","on":true,"list":[],"add":["clock","month","pc"]});
    d.said(&defaults);
    assert!(d.queue.is_empty() && d.tiles.is_empty());
    assert_eq!(d.pending_adds.len(), 3);
    d.said(&json!({"t":"wid","on":false}));
    d.said(&json!({"t":"wid","add":["focus"]}));
    assert!(d.pending_adds.is_empty(), "disabled host ignores late adds");

    d.said(&defaults);
    d.covered = true;
    d.screen_override = Some(vec![screen]);
    put(Ev::Screens);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    assert_eq!(d.tiles.iter().map(|t| t.slot.kind).collect::<Vec<_>>(), [Kind::Clock, Kind::Month, Kind::Pc]);
    assert!(d.pending_adds.is_empty());
}

#[test]
fn covered_off_on_does_not_count_hidden_gone_cards_against_limit() {
    let (mut d, screen, saved) = waiting_desktop();
    let messages = std::sync::Arc::new(Mutex::new(Vec::new()));
    let out = messages.clone();
    d.act = Box::new(move |v| out.lock().unwrap().push(v));
    d.covered = true;
    d.screen_override = Some(vec![screen]);
    let enable = json!({"t":"wid","on":true,"list":[saved.json()]});
    d.said(&enable);
    assert_eq!(d.turn(), Next::Sleep(u32::MAX));

    // Repeated enable/disable while the actual host stays asleep used to leave
    // old gone cards until step(), so add_here counted over MANY although
    // only one card was active. Also exercise two commands in one host turn.
    for n in 0..MANY + 2 {
        d.said(&json!({"t":"wid","on":false}));
        if n % 2 == 0 { assert_eq!(d.turn(), Next::Sleep(u32::MAX)); }
        d.said(&enable);
        assert_eq!(d.turn(), Next::Sleep(u32::MAX));
    }
    d.said(&json!({"t":"wid","add":["focus"]}));
    let live = d.tiles.iter().filter(|t| !t.gone).map(|t| t.slot.clone()).collect::<Vec<_>>();
    assert_eq!(live.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Clock, Kind::Focus], "one saved card must not fill the desktop");
    assert_eq!(live[0], saved);
    assert_eq!(d.tiles.len(), 2, "gone tiles must not accumulate while sleeping");
    assert!(messages.lock().unwrap().iter().all(|v| v["full"] != true));
    assert_eq!(messages.lock().unwrap().iter().filter_map(|v| v["list"].as_array()).last().unwrap(), &live.iter().map(Slot::json).collect::<Vec<_>>());
}

#[test]
fn visible_off_keeps_the_normal_card_exit_animation() {
    let mut d = fixture(1);
    let slot = d.tiles[0].slot.clone();
    assert!(!d.asleep && !d.covered && d.tiles[0].shown);
    d.said(&json!({"t":"wid","on":false}));
    assert_eq!(d.tiles.len(), 1);
    assert!(d.tiles[0].gone && d.tiles[0].seen.busy(d.now));
    assert_eq!(d.tiles[0].slot, slot);
}

#[test]
fn hidden_and_visible_covers_expire_after_transition() {
    let mut d = fixture(3);
    d.tiles[2].shown = false;
    d.dressed(Some(cover(BLUE)));
    assert!(d.tiles[2].face.old.is_none());
    d.tiles[0].shown = false;
    for now in [0.2, 0.699] {
        d.now = now;
        d.clock();
        assert!(d.tiles[..2].iter().all(|t| t.face.old.is_some()));
    }
    d.now = 0.701;
    d.clock();
    assert!(d.tiles.iter().all(|t| t.face.old.is_none()));
    assert!(d.feed.cover.as_ref().unwrap().same(&cover(BLUE)));
}

fn pixels(d: &mut Desk, p: &mut crate::paint::Paint) -> Vec<[u8; 4]> {
    let (w, h) = Size::S.wh();
    let a = r(AIR, AIR, w, h);
    let tile = &mut d.tiles[0];
    assert!(tile.shown);
    p.begin();
    tile.face.draw(&mut Pen {
        p, f: &mut d.feed, t: tile.tone.1, now: d.now, still: false, size: Size::S, face: 0, a, shell: a,
    }, Kind::Tune);
    p.end().expect("offscreen widget frame");
    p.dots()
}

#[test]
fn drop_gear_releases_old_cover_and_reopens_with_current_pixels() {
    let (w, h) = Size::S.wh();
    let surface = || crate::paint::Paint::off((w + 2.0 * AIR, h + 2.0 * AIR), 1.0).expect("Direct2D offscreen target");
    let mut d = fixture(1);
    let old = d.feed.cover.as_ref().unwrap().weak();
    d.dressed(Some(cover(BLUE)));
    d.now = 0.10;
    let mut p = surface();
    let fading = pixels(&mut d, &mut p);
    assert!(d.tiles[0].face.old.is_some());
    d.tiles[0].shown = false;
    d.drop_gear();
    assert!(d.tiles[0].face.old.is_none());
    assert!(old.upgrade().is_none());
    assert!(d.feed.cover.as_ref().unwrap().same(&cover(BLUE)));
    drop(p);

    d.tiles[0].shown = true;
    d.now = 2.0;
    d.clock();
    let mut fresh = fixture(1);
    fresh.feed.cover = Some(cover(BLUE));
    fresh.now = d.now;
    let mut p = surface();
    let reopened = pixels(&mut d, &mut p);
    let reference = pixels(&mut fresh, &mut p);
    let center = reference[reference.len() / 2 + (w / 2.0 + AIR) as usize];
    assert!(center[0] > center[2], "current blue artwork is visible");
    assert!(fading != reference, "previous artwork contributes during fade");
    assert!(reopened == reference, "all BGRA pixels must match the fresh current artwork");
}

#[test]
#[ignore = "offscreen logical image sizes, not OS memory or VRAM"]
fn hidden_cover_retention_probe() {
    let p = crate::paint::Paint::off((256.0, 256.0), 1.0).expect("Direct2D offscreen target");
    for baseline in [true, false] {
        let mut d = fixture(4);
        let shared = d.feed.cover.as_ref().unwrap().weak();
        d.dressed(Some(cover(BLUE)));
        let mut bitmap_bytes = 0u64;
        for tile in &mut d.tiles {
            let old = tile.face.old.as_mut().unwrap();
            assert!(shared.ptr_eq(&old.weak()));
            let bitmap = old.at(&p, 256.0).expect("previous cover bitmap");
            let size = unsafe { bitmap.GetPixelSize() };
            bitmap_bytes += u64::from(size.width) * u64::from(size.height) * 4;
            tile.shown = false;
        }
        assert_eq!(shared.strong_count(), d.tiles.len());
        assert_eq!(bitmap_bytes, 4 * 256 * 256 * 4);
        d.now = 300.0;
        if baseline {
            // До исправления проверка срока выполнялась только для видимых карточек.
            for tile in d.tiles.iter_mut().filter(|t| t.shown && !t.gone) {
                if d.now > tile.face.turn + 0.7 { tile.face.old = None; }
            }
        } else {
            d.clock();
        }
        let retained = d.tiles.iter().filter(|t| t.face.old.is_some()).count();
        let raw = shared.upgrade().map_or(0, |pic| pic.0.len());
        assert_eq!(raw, if baseline { 256 * 256 * 4 } else { 0 });
        assert_eq!(retained, if baseline { 4 } else { 0 });
        let logical = bitmap_bytes * retained as u64 / d.tiles.len() as u64;
        println!("baseline={baseline} old_covers={retained} shared_raw_bytes={raw} logical_bitmap_bytes={logical}");
        drop(d);
        assert!(shared.upgrade().is_none());
    }
}

#[test]
#[ignore = "hidden synthetic composition; run baseline and fixed in separate processes"]
fn hidden_cover_memory() {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mode = std::env::var("OSTROVOK_COVER_MODE").expect("baseline or fixed");
    assert!(matches!(mode.as_str(), "baseline" | "fixed"));
    struct Hidden(HWND);
    impl std::ops::Drop for Hidden {
        fn drop(&mut self) { let _ = unsafe { DestroyWindow(self.0) }; }
    }
    let hidden = Hidden(unsafe {
        CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"), w!("synthetic cover probe"), WS_POPUP, -32000, -32000, 64, 64,
            None, None, Some(GetModuleHandleW(None).unwrap().into()), None).unwrap()
    });
    assert!(!unsafe { IsWindowVisible(hidden.0) }.as_bool());
    let mut d = fixture(4);
    d.gear = Some(Gear::new(hidden.0).unwrap());
    // Keep only the adapter for sampling after drop_gear, not a device or canvas.
    let adapter = unsafe {
        d.gear.as_ref().unwrap().card.bare().0.cast::<IDXGIDevice>().unwrap().GetAdapter().unwrap()
    };
    let software = unsafe {
        adapter.cast::<IDXGIAdapter1>().unwrap().GetDesc1().unwrap().Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
    };
    let usage = |segment| -> Option<u64> {
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        unsafe { adapter.cast::<IDXGIAdapter3>().ok()?.QueryVideoMemoryInfo(0, segment, &mut info).ok()?; }
        Some(info.CurrentUsage)
    };
    let old = d.feed.cover.as_ref().unwrap().weak();
    let sample = |desk: &Desk| {
        std::thread::sleep(std::time::Duration::from_millis(150));
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).unwrap(); }
        let retained = desk.tiles.iter().filter(|t| t.face.old.is_some()).count();
        assert_eq!(old.strong_count(), retained);
        json!({
            "private_bytes":m.PrivateUsage, "working_set":m.WorkingSetSize,
            "dxgi_local_bytes":usage(DXGI_MEMORY_SEGMENT_GROUP_LOCAL),
            "dxgi_nonlocal_bytes":usage(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL),
            "old_covers":retained, "shared_raw_bytes":old.upgrade().map_or(0, |pic| pic.0.len()),
            "logical_old_bitmap_bytes":retained * 256 * 256 * 4
        })
    };

    // One 256 px cover per tile on the same Direct2D device. No flush or trim.
    let (w, h) = Size::S.wh();
    let scale = 256.0 / w;
    let side = ((w + AIR * 2.0) * scale).ceil() as u32;
    let draw = |desk: &mut Desk, fading: bool| {
        let p = desk.gear.as_mut().unwrap().paint(scale, (side, side)).unwrap();
        let a = r(AIR, AIR, w, h);
        for tile in &mut desk.tiles {
            assert!(tile.shown);
            if fading {
                let bitmap = tile.face.old.as_mut().unwrap().at(p, w).unwrap();
                let size = unsafe { bitmap.GetPixelSize() };
                assert_eq!((size.width, size.height), (256, 256));
            }
            p.begin();
            tile.face.draw(&mut Pen {
                p, f: &mut desk.feed, t: tile.tone.1, now: desk.now, still: false, size: Size::S, face: 0, a, shell: a,
            }, Kind::Tune);
            p.end().unwrap();
        }
        let frame = p.dots();
        frame[((side / 2) * side + side / 2) as usize]
    };

    let red = draw(&mut d, false);
    assert!(red[2] > red[0]);
    d.dressed(Some(cover(BLUE)));
    d.now = 0.1;
    let mid = draw(&mut d, true);
    let before = sample(&d);
    assert_eq!(before["shared_raw_bytes"], 256 * 256 * 4);
    assert_eq!(before["old_covers"], 4);
    for tile in &mut d.tiles { tile.shown = false; }
    d.now = 1.0;
    if mode == "baseline" {
        // The old clock skipped every hidden tile. Nothing is visible in this fixture.
        assert!(d.tiles.iter().all(|t| !t.shown));
    } else {
        d.clock();
    }
    let after = sample(&d);
    assert_eq!(old.upgrade().is_some(), mode == "baseline");
    for tile in &mut d.tiles { tile.shown = true; }
    d.now = 1.1;
    d.clock();
    let current = draw(&mut d, false);
    assert!(current[0] > current[2] && mid != current, "current blue cover must replace the fade");
    assert!(old.upgrade().is_none());
    let reopen = sample(&d);

    for tile in &mut d.tiles { tile.shown = false; }
    d.now = 2.1;
    d.clock();
    for tile in &mut d.tiles { tile.shown = true; }
    d.clock();
    assert_eq!(draw(&mut d, false), current);
    for tile in &mut d.tiles { tile.shown = false; }
    d.drop_gear();
    assert!(d.gear.is_none() && d.feed.cover.is_some());
    let sleep = sample(&d);
    assert!(!unsafe { IsWindowVisible(hidden.0) }.as_bool());
    println!("{}", json!({"probe":"hidden_cover_memory", "mode":mode, "software":software,
        "before":before, "after":after, "reopen":reopen, "sleep":sleep}));
}

#[test]
#[ignore = "early fullscreen sleep; run baseline and fixed in fresh processes"]
fn early_sleep_memory() {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mode = std::env::var("OSTROVOK_COVER_MODE").expect("baseline or fixed");
    assert!(matches!(mode.as_str(), "baseline" | "fixed"));
    struct Hidden(HWND);
    impl std::ops::Drop for Hidden {
        fn drop(&mut self) { let _ = unsafe { DestroyWindow(self.0) }; }
    }
    let hidden = Hidden(unsafe {
        CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"), w!("synthetic cover probe"), WS_POPUP, -32000, -32000, 64, 64,
            None, None, Some(GetModuleHandleW(None).unwrap().into()), None).unwrap()
    });
    assert!(!unsafe { IsWindowVisible(hidden.0) }.as_bool());
    let mut d = fixture(4);
    d.gear = Some(Gear::new(hidden.0).unwrap());
    // Keep only the adapter for sampling after drop_gear, not a device or canvas.
    let adapter = unsafe {
        d.gear.as_ref().unwrap().card.bare().0.cast::<IDXGIDevice>().unwrap().GetAdapter().unwrap()
    };
    let software = unsafe {
        adapter.cast::<IDXGIAdapter1>().unwrap().GetDesc1().unwrap().Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
    };
    let usage = |segment| -> Option<u64> {
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        unsafe { adapter.cast::<IDXGIAdapter3>().ok()?.QueryVideoMemoryInfo(0, segment, &mut info).ok()?; }
        Some(info.CurrentUsage)
    };
    let old = d.feed.cover.as_ref().unwrap().weak();
    let sample = |desk: &Desk| {
        std::thread::sleep(std::time::Duration::from_millis(150));
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).unwrap(); }
        let retained = desk.tiles.iter().filter(|t| t.face.old.is_some()).count();
        assert_eq!(old.strong_count(), retained);
        (m.PrivateUsage, m.WorkingSetSize, usage(DXGI_MEMORY_SEGMENT_GROUP_LOCAL),
            usage(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL), retained, old.upgrade().map_or(0, |pic| pic.0.len()))
    };

    // One 256 px cover per tile on the same Direct2D device. No flush or trim.
    let (w, h) = Size::S.wh();
    let scale = 256.0 / w;
    let side = ((w + AIR * 2.0) * scale).ceil() as u32;
    let draw = |desk: &mut Desk, fading: bool| {
        let p = desk.gear.as_mut().unwrap().paint(scale, (side, side)).unwrap();
        let a = r(AIR, AIR, w, h);
        for tile in &mut desk.tiles {
            assert!(tile.shown);
            if fading {
                let bitmap = tile.face.old.as_mut().unwrap().at(p, w).unwrap();
                let size = unsafe { bitmap.GetPixelSize() };
                assert_eq!((size.width, size.height), (256, 256));
            }
            p.begin();
            tile.face.draw(&mut Pen {
                p, f: &mut desk.feed, t: tile.tone.1, now: desk.now, still: false, size: Size::S, face: 0, a, shell: a,
            }, Kind::Tune);
            p.end().unwrap();
        }
        let frame = p.dots();
        frame[((side / 2) * side + side / 2) as usize]
    };

    let red = draw(&mut d, false);
    assert!(red[2] > red[0]);
    d.dressed(Some(cover(BLUE)));
    d.now = 0.1;
    let mid = draw(&mut d, true);
    let blue = d.feed.cover.as_ref().unwrap().weak();
    let baseline = mode == "baseline";
    // Stack slots are reserved in both runs. Moving a Cover preserves its COM references.
    let mut held: [Option<Cover>; 4] = std::array::from_fn(|_| None);
    assert_eq!(d.tiles.len(), held.len());
    // Warm both DXGI queries before sampling. Serialize only after the measured interval.
    let _ = usage(DXGI_MEMORY_SEGMENT_GROUP_LOCAL);
    let _ = usage(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL);
    let before = sample(&d);
    assert_eq!((before.4, before.5), (4, 256 * 256 * 4));

    d.covered = true;
    d.asleep = true;
    if baseline {
        for (slot, tile) in held.iter_mut().zip(&mut d.tiles) {
            *slot = tile.face.old.take();
        }
    }
    d.drop_gear();
    for (slot, tile) in held.iter_mut().zip(&mut d.tiles) {
        if baseline { tile.face.old = slot.take(); }
        tile.shown = false;
    }
    let after = sample(&d);
    assert_eq!(d.now, 0.1);
    assert!(d.gear.is_none());
    assert_eq!((after.4, after.5), if baseline { (4, 256 * 256 * 4) } else { (0, 0) });
    assert_eq!(old.upgrade().is_some(), baseline);
    assert!(blue.ptr_eq(&d.feed.cover.as_ref().unwrap().weak()));

    d.now = 1.0;
    d.covered = false;
    d.asleep = false;
    for tile in &mut d.tiles { tile.shown = true; }
    d.clock();
    assert!(old.upgrade().is_none());
    d.gear = Some(Gear::new(hidden.0).unwrap());
    let current = draw(&mut d, false);
    assert!(current[0] > current[2] && current != mid, "blue cover must be repainted after wake");
    assert!(blue.ptr_eq(&d.feed.cover.as_ref().unwrap().weak()));
    let reopen = sample(&d);
    assert!(!unsafe { IsWindowVisible(hidden.0) }.as_bool());

    let report = |(private, working, local, nonlocal, retained, raw): (usize, usize, Option<u64>, Option<u64>, usize, usize)| {
        json!({
            "private_bytes": private, "working_set": working,
            "dxgi_local_bytes": local, "dxgi_nonlocal_bytes": nonlocal,
            "old_covers": retained, "shared_raw_bytes": raw,
            "logical_old_bitmap_bytes": retained * 256 * 256 * 4
        })
    };
    println!("{}", json!({"probe":"early_sleep_memory", "mode":mode, "software":software,
        "before":report(before), "after":report(after), "reopen":report(reopen)}));
}

#[test]
fn network_demand_only_visible_face_and_stop() {
    let mut d = fixture(2);
    for tile in &mut d.tiles { tile.slot.kind = Kind::Pc; }
    d.tiles[0].slot.face = 2;
    d.tiles[1].slot.face = 0;
    assert_eq!(d.demand(), ((false,true,true),true));
    d.tiles[1].shown = false;
    assert_eq!(d.demand(), ((false,false,true),false));
    d.tell();
    d.feel(&json!({"t":"flow","net":[12.5,0.07]}), 0.0);
    assert_eq!(d.feed.net, Some([12.5,0.07]));
    d.tiles[0].shown = false;
    assert_eq!(d.demand(), ((false,false,false),false));
    d.tell();
    assert!(d.feed.net.is_none());
    d.feel(&json!({"t":"flow","net":[7,8]}), 1.0);
    assert!(d.feed.net.is_none(), "late sample while hidden");
    d.tiles[0].shown = true;
    d.covered = true;
    assert!(!d.demand().0.2);
    d.covered = false;
    d.asleep = true;
    assert!(!d.demand().0.2);
    d.asleep = false;
    d.tiles[0].gone = true;
    assert!(!d.demand().0.2);
    d.tiles[0].gone = false;
    d.on = false;
    assert!(!d.demand().0.2);
    d.tell();
}
