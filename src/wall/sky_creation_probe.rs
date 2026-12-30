use super::{ID2D1Bitmap1, Kit, Paint, Scene, TONES};
use std::time::Instant;
use windows::core::{IUnknown, Interface};
use windows::Win32::System::{Threading::GetCurrentProcess, WindowsProgramming::QueryProcessCycleTime};

fn cycles() -> u64 {
    let mut n = 0;
    unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut n).unwrap() };
    n
}

fn background(scene: &Scene) -> &ID2D1Bitmap1 {
    match scene {
        Scene::Links(s) => &s.sky,
        _ => unreachable!("expected stars"),
    }
}

#[test]
#[ignore = "Run alone with --test-threads=1 --nocapture to measure process cycles"]
fn sky_creation_pair() {
    let p = Paint::off((1920.0, 1080.0), 0.5).expect("Direct2D");
    let kit = Kit::new(&p).unwrap();
    let make = || Scene::new(&kit, &p, "stars", TONES[0], 1920.0, 0.5).unwrap();
    drop([make(), make()]);
    for pair in 1..=3 {
        let before = cycles();
        let start = Instant::now();
        let scenes = [make(), make()];
        let elapsed = start.elapsed();
        let used = cycles() - before;
        let mut ids = Vec::new();
        let mut bytes = 0u64;
        for scene in &scenes {
            let bitmap = background(scene);
            let id = bitmap.cast::<IUnknown>().unwrap();
            if !ids.contains(&id) {
                ids.push(id);
                let size = unsafe { bitmap.GetPixelSize() };
                bytes += u64::from(size.width) * u64::from(size.height) * 4;
            }
        }
        println!(
            "pair={pair} wall_ms={:.3} process_cycles={used} unique_bitmaps={} logical_bgra_bytes={bytes}",
            elapsed.as_secs_f64() * 1000.0,
            ids.len()
        );
    }
}
