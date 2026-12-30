use super::*;
use std::{hint::black_box, time::Instant};
use windows::Win32::System::{Threading::GetCurrentThread, WindowsProgramming::QueryThreadCycleTime};

fn reference(strength: f32, dx: f32, dy: f32) -> f32 {
    strength * (1.0 - dx.hypot(dy) / 340.0).max(0.0)
}

#[test]
fn pointer_fades_and_scene_coordinates_match_reference_exactly() {
    for strength in [-0.0, 0.0, 0.000001, 0.01, 0.010001, 0.5, 1.0] {
        for dx in [-10000.0, -340.01, -340.0, -210.0, -0.0, 0.0, 1.0, 209.999, 340.0, 10000.0] {
            for dy in [-10000.0, -340.0, -1.0, 0.0, 1.0, 340.0, 10000.0] {
                assert_eq!(pointer_light(strength, dx, dy).to_bits(), reference(strength, dx, dy).to_bits(), "{strength} {dx} {dy}");
            }
        }
    }
}

#[test]
fn music_ring_remains_when_pointer_is_absent() {
    let mut p = Paint::off((96.0, 54.0), 1.0).expect("Direct2D offscreen");
    let kit = Kit::new(&p).unwrap();
    let mut links = Links::new(&kit, &p, TONES[0], 1920.0, 0.05).unwrap();
    let mut song = Song::default();
    song.on = 1.0;
    song.hits = 1;
    p.begin();
    links.draw(&kit, &p, 40.0, 1.0 / 60.0, &Mouse::default(), &song);
    p.end().unwrap();
    assert_eq!(links.rings.len(), 1);
    assert_eq!(links.hits, 1);
}

fn cycles() -> u64 {
    let mut n = 0;
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n).unwrap() };
    n
}

fn sweep(strength: f32) -> f32 {
    let mut total = 0.0;
    for n in 0..200_000 {
        let dx = black_box((n % 1921) as f32 - 960.0);
        let dy = black_box((n % 1081) as f32 - 540.0);
        total += black_box(pointer_light(black_box(strength), dx, dy));
    }
    black_box(total)
}

// The same fixture is compiled against the unchanged baseline and candidate.
// It never opens a desktop window or reads any real profile/input/music.
#[test]
#[ignore = "Offscreen A/B fixture; requires a fresh OSTROVOK_STAR_PROBE_DIR"]
fn stars_pointer_probe() {
    let dir = std::path::PathBuf::from(std::env::var_os("OSTROVOK_STAR_PROBE_DIR").expect("fresh output directory"));
    std::fs::create_dir(&dir).unwrap();
    for strength in [0.0, 0.5, 1.0] {
        let check = sweep(strength);
        for sample in 1..=3 {
            let before = cycles();
            let start = Instant::now();
            let sum = sweep(strength);
            let elapsed = start.elapsed();
            let used = cycles() - before;
            assert_eq!(check.to_bits(), sum.to_bits());
            println!("strength={strength} sample={sample} calls=200000 thread_cycles={used} wall_ms={:.3} checksum={:08x}", elapsed.as_secs_f64() * 1000.0, sum.to_bits());
        }
    }
    let mut pixels = Vec::new();
    let mut state = Vec::new();
    for tone in [TONES[0], TONES[3]] {
        let mut p = Paint::off((480.0, 270.0), 1.0).expect("Direct2D offscreen");
        let kit = Kit::new(&p).unwrap();
        let mut links = Links::new(&kit, &p, tone, 1920.0, 0.25).unwrap();
        let mut mouse = Mouse { x: 730.0, y: 430.0, ..Default::default() };
        mouse.sx.x = mouse.x;
        mouse.sy.x = mouse.y;
        let mut song = Song::default();
        for (frame, strength) in [0.0, 0.01, 0.010001, 0.5, 1.0, 0.5, 0.01, 0.0, 0.0].into_iter().enumerate() {
            mouse.here.x = strength;
            if frame == 3 { mouse.taps.push((730.0, 430.0, 0.0)); }
            song.step(1.0 / 60.0, frame >= 4, &ear::demo(frame as f32 * 0.2));
            // Explicit beat while the pointer is absent: do not accidentally
            // optimize away the independent music-ring contribution.
            if frame == 8 { song.on = 1.0; song.hits = 100; }
            p.begin();
            unsafe { p.dc.SetTransform(&Matrix3x2 { M11: 0.25, M12: 0.0, M21: 0.0, M22: 0.25, M31: 0.0, M32: 0.0 }) };
            let busy = links.draw(&kit, &p, 40.0 + frame as f32 / 60.0, 1.0 / 60.0, &mouse, &song);
            if frame == 8 { assert!(!links.rings.is_empty(), "music ring must survive zero pointer light"); }
            p.end().unwrap();
            for pixel in p.dots() { pixels.extend_from_slice(&pixel); }
            state.push(busy as u8);
            for node in &links.nodes {
                for v in [node.x, node.y, node.vx, node.vy] { state.extend_from_slice(&v.to_bits().to_le_bytes()); }
            }
            for ring in &links.rings {
                for v in [ring.0, ring.1, ring.2] { state.extend_from_slice(&v.to_bits().to_le_bytes()); }
            }
            for tap in &mut mouse.taps { tap.2 += 1.0 / 60.0; }
        }
    }
    std::fs::write(dir.join("pixels.bgra"), &pixels).unwrap();
    std::fs::write(dir.join("state.bin"), &state).unwrap();
    println!("frames=18 pixels_bytes={} state_bytes={}", pixels.len(), state.len());
}
