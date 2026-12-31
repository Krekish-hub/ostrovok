//! Ограниченный замер удержания исходных картинок, без окон и настоящих программ.
use super::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::GetCurrentProcess;

fn private() -> usize {
    unsafe {
        let mut m=PROCESS_MEMORY_COUNTERS_EX {cb:size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,..Default::default()};
        GetProcessMemoryInfo(GetCurrentProcess(),&mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS,m.cb).unwrap();
        m.PrivateUsage
    }
}

#[test]
#[ignore = "fresh isolated process; synthetic late icon response retention comparison"]
fn retention() {
    let mode=std::env::var("OSTROVOK_ICON_MODE").expect("baseline or bounded");
    assert!(matches!(mode.as_str(),"baseline"|"bounded"));
    let spot=Spot{x:0,y:0,w:1920,h:1080,scale:1.0,covered:false};
    let mut v=View::new(HWND::default(),spot,json!({"t":"keep","pins":[],"look":{},"dock":{}}),Box::new(|_|{}),true);
    let before=private();
    let mut samples=Vec::new();
    for n in 0..400 {
        let key=format!("synthetic-icon-{n:04}");
        let pics= [64u32,128].map(|side|std::sync::Arc::new(([n as u8,80,120,255].repeat((side*side) as usize),side,side))).to_vec();
        v.asked.insert(key.clone(),[64,128,0]);
        let start=Instant::now();
        if mode=="bounded" {v.receive_icons(vec![(key,pics)]);} else {
            v.icons.insert(key,Icon{pics,bmp:Vec::new(),was:None,seen:0.0});
        }
        samples.push(start.elapsed().as_nanos() as u64);
    }
    let after=private();
    let bytes=v.icons.values().flat_map(|i|&i.pics).map(|p|p.0.len()).sum::<usize>();
    assert_eq!(v.icons.len(),if mode=="bounded" {64} else {400});
    assert_eq!(bytes,if mode=="bounded" {5242880} else {32768000});
    assert_eq!(v.asked.len(),v.icons.len());
    samples.sort_unstable();
    println!("{}",json!({"probe":"dock_icon_retention_v1","mode":mode,"icons":v.icons.len(),"asked":v.asked.len(),
        "pixel_bytes":bytes,"private_before":before,"private_after":after,
        "response_median_ns":samples[samples.len()/2],"response_p95_ns":samples[samples.len()*95/100],
        "scope":"400 sequential synthetic inactive responses, not typical app RAM or FPS"}));
}
