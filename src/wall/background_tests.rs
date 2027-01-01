use super::*;
use super::super::{Show, View};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

fn canvas() -> Paint {
    Paint::off((960.0, 270.0), 1.0).expect("Direct2D required for background regression checks")
}

fn sky(kit: &Kit, p: &Paint, tone: Tone, wide: f32, k: f32, detail: [u32; 4]) -> Rc<ID2D1Bitmap1> {
    kit.sky(p, wide, k, SkyKind::Stars, tone, detail, |x, y| {
        blend(rgb(tone.top), rgb(tone.low), ((x / wide + y / TALL) * 0.5).clamp(0.0, 1.0))
    }).unwrap()
}

#[test]
fn backgrounds_share_only_exact_inputs() {
    let p = canvas();
    let kit = Kit::new(&p).unwrap();
    let a = sky(&kit, &p, TONES[0], 1920.0, 0.25, [0; 4]);
    let b = sky(&kit, &p, TONES[0], 1920.0, 0.25, [0; 4]);
    assert!(Rc::ptr_eq(&a, &b));
    assert_eq!(kit.sky_builds.get(), 1);
    for changed in [
        sky(&kit, &p, TONES[1], 1920.0, 0.25, [0; 4]),
        sky(&kit, &p, TONES[0], 1600.0, 0.25, [0; 4]),
        sky(&kit, &p, TONES[0], 1920.0, 0.20, [0; 4]),
        sky(&kit, &p, TONES[0], 1920.0, 0.25, [1, 0, 0, 0]),
    ] { assert!(!Rc::ptr_eq(&a, &changed)); }
    let key = SkyKey::new(&p, 1920.0, 0.25, SkyKind::Stars, TONES[0], [0; 4]).unwrap();
    let mut other_device = key.clone();
    other_device.device ^= 1;
    assert_ne!(key, other_device); // Key separation, not a physical device-loss experiment.
    for tone in [Tone { ink: 1, ..TONES[0] }, Tone { light: 1, ..TONES[0] },
        Tone { haze: 1, ..TONES[0] }, Tone { day: 0.5, ..TONES[0] },
        Tone { sun: Some(0.0), ..TONES[0] }, Tone { sun: Some(-0.0), ..TONES[0] }] {
        assert_ne!(key, SkyKey::new(&p, 1920.0, 0.25, SkyKind::Stars, tone, [0; 4]).unwrap());
    }
    assert_ne!(
        SkyKey::new(&p, 1920.0, 0.25, SkyKind::Stars, Tone { sun: Some(0.0), ..TONES[0] }, [0; 4]).unwrap(),
        SkyKey::new(&p, 1920.0, 0.25, SkyKind::Stars, Tone { sun: Some(-0.0), ..TONES[0] }, [0; 4]).unwrap());
}

#[test]
fn backgrounds_cache_does_not_retain_gpu_images_and_is_bounded() {
    let p = canvas();
    let kit = Kit::new(&p).unwrap();
    let a = sky(&kit, &p, TONES[0], 1920.0, 0.125, [0; 4]);
    let weak = Rc::downgrade(&a);
    drop(a);
    assert!(weak.upgrade().is_none());
    let mut live = Vec::new();
    for n in 0..20 {
        live.push(sky(&kit, &p, Tone { top: TONES[0].top + n, ..TONES[0] }, 1920.0, 0.125, [0; 4]));
        assert!(kit.sky_cache.borrow().len() <= 16);
    }
    assert_eq!(kit.sky_builds.get(), 21);
    let surviving = live.pop().unwrap();
    drop(live);
    let weak = Rc::downgrade(&surviving);
    drop(kit);
    assert!(weak.upgrade().is_some()); // Cache lifetime does not invalidate an active scene.
    drop(surviving);
    assert!(weak.upgrade().is_none());
}

fn show(id: &str, cached: bool) -> Show {
    transition(id, id, TONES[1], cached)
}

fn transition(id: &str, previous: &str, old_tone: Tone, cached: bool) -> Show {
    let p = canvas();
    let kit = Kit::new(&p).unwrap();
    kit.sky_cache_enabled.set(cached);
    let views = (0..2).map(|i| {
        let at = RECT { left: i * 480, top: 0, right: (i + 1) * 480, bottom: 270 };
        let scene = Scene::new(&kit, &p, id, TONES[0], 1920.0, 0.25).unwrap();
        let old = Some(Scene::new(&kit, &p, previous, old_tone, 1920.0, 0.25).unwrap());
        let mut mouse = Mouse { x: 350.0 + i as f32 * 900.0, y: 430.0, on: i == 0, ..Default::default() };
        mouse.sx.x = mouse.x;
        mouse.sy.x = mouse.y;
        mouse.here.x = if i == 0 { 1.0 } else { 0.0 };
        View { at, screen: at, k: 0.25, wide: 1920.0, scene, old, mouse }
    }).collect();
    Show { p, kit, views, since: Instant::now() - Duration::from_secs(2), shown: 1.0,
        bare: false, tone: TONES[0], slow: 0.8, song: Song::default(), own: None,
        load: None, again: None, spot: 0.0, retake: None }
}

#[test]
fn backgrounds_scene_changes_keep_distinct_rasterizers_and_geometry() {
    for (old, new) in [("stars", "waves"), ("peaks", "forest"), ("deep", "aurora"), ("city", "neon-horizon")] {
        let (mut before, mut after) = (transition(new, old, TONES[0], false), transition(new, old, TONES[0], true));
        for (frame, turn) in [0.1, 0.5, 1.1].into_iter().enumerate() {
            for show in [&mut before, &mut after] {
                show.draw_frame(40.0 + frame as f32 / 60.0, 1.0 / 60.0, 1.0, turn).unwrap();
            }
            assert_eq!(before.p.dots(), after.p.dots(), "{old} -> {new}, frame {frame}");
        }
    }
}

#[test]
fn backgrounds_preserve_two_monitor_pixels_mouse_music_and_fades() {
    for id in ["peaks", "forest", "city", "stars", "waves", "aurora", "deep", "rain", "neon-horizon"] {
        let (mut before, mut after) = (show(id, false), show(id, true));
        assert_eq!(before.kit.sky_builds.get(), 4, "{id}");
        assert_eq!(after.kit.sky_builds.get(), 2, "{id}");
        for (frame, (turn, fade)) in [(0.2, 0.25), (0.55, 1.0), (1.1, 1.0), (1.2, 1.0)].into_iter().enumerate() {
            for show in [&mut before, &mut after] {
                show.song.step(1.0 / 60.0, true, &ear::demo(0.3 + frame as f32 * 0.2));
                if frame == 1 { show.views[0].mouse.taps.push((350.0, 430.0, 0.0)); }
                if frame == 2 { show.views[0].mouse.on = false; show.views[1].mouse.on = true; }
                for v in &mut show.views { v.mouse.step(1.0 / 60.0); }
                show.draw_frame(40.0 + frame as f32 / 60.0, 1.0 / 60.0, fade, turn).unwrap();
            }
            assert_eq!(before.p.dots(), after.p.dots(), "{id}, frame {frame}");
        }
        assert!(after.views.iter().all(|v| v.old.is_none()), "{id}: old scenes must expire");
    }
}
