//! Ограниченный замер CPU отправки новых подготовленных кадров, без окна и захвата экрана.
use super::*;
use std::time::{Duration, Instant};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetThreadTimes};
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;
use windows::Win32::Foundation::FILETIME;

fn cpu() -> (u64, u64) {
    unsafe {
        let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut k, &mut u).unwrap();
        let mut cycles = 0;
        QueryThreadCycleTime(GetCurrentThread(), &mut cycles).unwrap();
        let time = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
        (time(k) + time(u), cycles)
    }
}

fn private() -> usize {
    unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).unwrap();
        m.PrivateUsage
    }
}

#[test]
#[ignore = "fresh isolated process; bounded paced synthetic GPU submission comparison"]
fn prepared_frames() {
    let mode = std::env::var("OSTROVOK_READY_MODE").expect("baseline or cached");
    assert!(matches!(mode.as_str(), "baseline" | "cached"));
    let _card = Card::wake().unwrap();
    let mut m = Mesh::ready(None, (240, 180), Gpu::wake().unwrap()).unwrap();
    let desc = D3D11_TEXTURE2D_DESC { Width: 160, Height: 100, MipLevels: 1, ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
    let pixels: Vec<u8> = (0..160*100).flat_map(|n| if n / 160 % 16 < 8 { [40,90,200,255] } else { [220,200,30,255] }).collect();
    let mut pic = None;
    unsafe { m.gpu.d.CreateTexture2D(&desc, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: pixels.as_ptr() as _, SysMemPitch: 640, SysMemSlicePitch: 0 }), Some(&mut pic)).unwrap() };
    let pic = pic.unwrap();
    let win = Spot { l: 20.0, t: 15.0, r: 180.0, b: 115.0 };
    let to = Spot { l: 100.0, t: 170.0, r: 124.0, b: 176.0 };
    let mut samples = Vec::new();
    let mut cycles = 0;
    let mut ticks = 0;
    let from = Instant::now();
    let before = private();
    for n in 0..150 {
        if mode == "baseline" { m.geometry.set(None); m.uploaded_look.set(None); }
        // Same new-texture submission in both modes. Capture, Present and window polling are excluded.
        m.take(&pic, (160,100)).unwrap();
        let c = cpu();
        let start = Instant::now();
        m.draw(win,to,0.0,1.0,1.0,false).unwrap();
        let elapsed = start.elapsed().as_nanos() as u64;
        let end = cpu();
        if n >= 18 { cycles += end.1-c.1; ticks += end.0-c.0; samples.push(elapsed); }
        let due = from + Duration::from_millis((n+1)*30);
        if let Some(left) = due.checked_duration_since(Instant::now()) { std::thread::sleep(left); }
    }
    samples.sort_unstable();
    let uploads = m.uploads.get();
    assert_eq!(uploads, if mode=="baseline" {[150,150]} else {[1,1]});
    println!("{}",serde_json::json!({"probe":"prepared_submission_v1","mode":mode,"samples":samples.len(),
        "cycles":cycles,"thread_cpu_100ns":ticks,"median_ns":samples[samples.len()/2],
        "p95_ns":samples[samples.len()*95/100],"p99_ns":samples[samples.len()*99/100],
        "private_before":before,"private_after":private(),"uploads":uploads,
        "gpu_local_mib":crate::paint::video()}));
}
