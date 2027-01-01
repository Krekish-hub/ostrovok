//! Research-only full-frame A/B for exact-zero Waves inputs on native Direct2D.
use super::*;
use super::super::{Show, View};
use std::hint::black_box;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::System::{Threading::GetCurrentThread, WindowsProgramming::QueryThreadCycleTime};

const WIDTH: f32 = 1920.0;
const DT: f32 = 1.0 / 48.0;
const FRAMES: usize = 120;
const WARM: usize = 24;
const SPRITES: usize = ROWS * (1920 / 12 + 2);

fn wave_config(scene: &mut Scene, fast: bool, trace: bool) {
    let Scene::Waves(w) = scene else { panic!("expected Waves") };
    w.fast = fast;
    w.geometry = trace.then(Vec::new);
}

fn show(fast: bool, trace: bool, transition: bool) -> Show {
    let mut p = Paint::off((WIDTH, TALL), 1.0).expect("native Direct2D offscreen");
    p.hush = true;
    let kit = Kit::new(&p).unwrap();
    let mut scene = Scene::new(&kit, &p, "waves", TONES[0], WIDTH, 1.0).unwrap();
    wave_config(&mut scene, fast, trace);
    let old = transition.then(|| {
        let mut old = Scene::new(&kit, &p, "waves", TONES[3], WIDTH, 1.0).unwrap();
        wave_config(&mut old, fast, trace);
        old
    });
    let at = RECT { left: 0, top: 0, right: WIDTH as i32, bottom: TALL as i32 };
    let mouse = Mouse::default();
    Show {
        p, kit, views: vec![View { at, screen: at, k: 1.0, wide: WIDTH, scene, old, mouse }],
        since: Instant::now() - Duration::from_secs(2), shown: 1.0,
        bare: false, tone: TONES[0], slow: 0.8, song: Song::default(),
        own: None, load: None, again: None, spot: 0.0, retake: None,
    }
}

fn input(show: &mut Show, strength: f32, music: bool, tap: bool) {
    let mut m = Mouse { x: 730.0, y: 430.0, on: strength > 0.0, ..Default::default() };
    m.sx.x = m.x;
    m.sy.x = m.y;
    m.here.x = strength;
    if tap { m.taps.push((950.0, 620.0, 0.42)); }
    show.views[0].mouse = m;
    show.song = Song::default();
    if music {
        for n in 0..120 {
            show.song.step(DT, true, &ear::demo(n as f32 * DT));
        }
        assert!(show.song.on > 0.5);
        assert!(show.song.reaches(0).iter().any(|v| *v > 0.0));
    }
}

fn geometry(scene: &Scene) -> &[[u32; 14]] {
    let Scene::Waves(w) = scene else { panic!("expected Waves") };
    w.geometry.as_ref().unwrap()
}

fn equal_geometry(a: &Scene, b: &Scene, case: &str) {
    let (a, b) = (geometry(a), geometry(b));
    assert_eq!(a.len(), SPRITES, "{case}");
    assert_eq!(b.len(), SPRITES, "{case}");
    assert!(a == b, "{case}: batch rect/color/transform bits differ");
}

fn parity(transition: bool, cases: &[(&str, f32, bool, bool, f32, f32)]) {
    let (mut before, mut after) = (show(false, true, transition), show(true, true, transition));
    for (n, &(name, strength, music, tap, fade, turn)) in cases.iter().enumerate() {
        for s in [&mut before, &mut after] {
            input(s, strength, music, tap);
            s.draw_frame(40.0 + n as f32 * DT, DT, fade, turn).unwrap();
        }
        equal_geometry(&before.views[0].scene, &after.views[0].scene, name);
        match (&before.views[0].old, &after.views[0].old) {
            (Some(a), Some(b)) => equal_geometry(a, b, name),
            (None, None) => {}
            _ => panic!("{name}: old-scene lifecycle differs"),
        }
        assert!(before.p.dots() == after.p.dots(), "{name}: full native BGRA differs");
    }
}

#[test]
fn waves_idle_pixels_and_geometry() {
    parity(false, &[
        ("idle", 0.0, false, false, 1.0, 1.1),
        ("signed zero", -0.0, false, false, 1.0, 1.1),
        ("cursor", 0.6, false, false, 1.0, 1.1),
        ("audio only", 0.0, true, false, 1.0, 1.1),
        ("tap only", 0.0, false, true, 1.0, 1.1),
        ("all active", 1.0, true, true, 1.0, 1.1),
    ]);
    parity(true, &[
        ("idle transition", 0.0, false, false, 0.25, 0.2),
        ("active transition", 1.0, true, true, 1.0, 0.55),
        ("faded pointer", 0.0, true, true, 1.0, 0.9),
        ("transition complete", 0.0, false, false, 1.0, 1.1),
    ]);
}

#[test]
fn waves_pet_row_height_is_bit_identical() {
    let none: &[(f32, f32, f32)] = &[];
    let taps: &[(f32, f32, f32)] = &[(730.0, 430.0, 0.42), (1100.0, 810.0, 1.25)];
    for n in 0..ROWS {
        let row = Row::new(n);
        for x in [-12.0, 0.0, 240.0, 960.0, 1920.0, 1932.0] {
            for t in [0.0, 40.0, 120.0] {
                for strength in [-0.0, 0.0, 0.000001, 0.5, 1.0] {
                    let hill = (730.0, 430.0, strength);
                    for taps in [none, taps] {
                        assert_eq!(row.y(x, t, hill, taps).to_bits(),
                            row.y_with::<false>(x, t, hill, taps).to_bits(), "row={n} x={x} t={t} strength={strength}");
                    }
                }
            }
        }
    }
}

fn cycles() -> u64 {
    let mut n = 0;
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n).unwrap() };
    n
}

#[derive(Clone, Copy)]
struct Sample {
    cycles: u64,
    submit_ms: f64,
    drained_ms: f64,
}

fn block(show: &mut Show, fast: bool) -> Sample {
    wave_config(&mut show.views[0].scene, fast, false);
    for n in 0..WARM {
        show.draw_frame(40.0 + n as f32 * DT, DT, 1.0, 1.1).unwrap();
    }
    // Same device and warmed sprite batch; drain earlier work before sample.
    black_box(show.p.dots().len());
    let start = Instant::now();
    let from = cycles();
    for n in 0..FRAMES {
        show.draw_frame(40.0 + n as f32 * DT, DT, 1.0, 1.1).unwrap();
    }
    let used = cycles() - from;
    let submit_ms = start.elapsed().as_secs_f64() * 1000.0;
    // One equivalent final synchronization/readback per block, outside cycles.
    black_box(show.p.dots().len());
    let drained_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert!(used > 0 && drained_ms >= submit_ms);
    Sample { cycles: used, submit_ms, drained_ms }
}

#[test]
#[ignore = "Research branch only, run alone on hosted Windows with --test-threads=1"]
fn waves_idle_native_probe() {
    for case in ["idle", "active"] {
        let mut show = show(false, false, false);
        input(&mut show, if case == "idle" { 0.0 } else { 1.0 }, case == "active", case == "active");
        for pair in 1..=3 {
            let order = if pair == 2 { [true, false, false, true] } else { [false, true, true, false] };
            let (mut base, mut fast) = (Vec::new(), Vec::new());
            for (position, policy) in order.into_iter().enumerate() {
                let s = block(&mut show, policy);
                let name = if policy { "fast" } else { "base" };
                println!("waves case={case} pair={pair} position={position} policy={name} frames={FRAMES} cycles={} submit_ms={:.3} drained_ms={:.3}",
                    s.cycles, s.submit_ms, s.drained_ms);
                if policy { fast.push(s) } else { base.push(s) }
            }
            let mean = |all: &[Sample]| all.iter().map(|s| s.cycles as f64).sum::<f64>() / (all.len() * FRAMES) as f64;
            let (b, f) = (mean(&base), mean(&fast));
            println!("waves case={case} pair={pair} base_cycles_per_frame={b:.1} fast_cycles_per_frame={f:.1} gain_pct={:.3}", 100.0 * (1.0 - f / b));
        }
    }
}
