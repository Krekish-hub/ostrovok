//! Opt-in CATALOG WORK + simulated dispatch measurement, not UI/paint latency.
//! The same process/code reads AppsFolder directly; no child, UI or app launch.
use super::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};

fn own_private_bytes() -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    unsafe {
        GetProcessMemoryInfo(GetCurrentProcess(), &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS, counters.cb)
            .expect("own memory counters unavailable");
    }
    counters.PrivateUsage as u64
}

// Noncryptographic, order-independent aggregate only. Never log individual fields.
fn parity(entries: &[(String, String, String)]) -> (u64, u64) {
    let (mut sum, mut xor) = (0u64, 0u64);
    for (id, name, way) in entries {
        let mut hash = 0xcbf29ce484222325u64;
        for field in [id, name, way] {
            for byte in (field.len() as u64).to_le_bytes().iter().chain(field.as_bytes()) {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
            }
        }
        sum = sum.wrapping_add(hash);
        xor ^= hash.rotate_left((hash >> 58) as u32);
    }
    (sum, xor)
}

#[test]
#[ignore = "opt-in read-only real catalog pending-Open cost; fresh process/profile per mode"]
fn request_cost() {
    let mode = std::env::var("OSTROVOK_REQUEST_MODE").expect("set OSTROVOK_REQUEST_MODE=baseline or joined");
    assert!(mode == "baseline" || mode == "joined", "invalid request measurement mode");
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().expect("STA initialization failed");
    struct Sta;
    impl Drop for Sta { fn drop(&mut self) { unsafe { CoUninitialize() }; } }
    let _sta = Sta;
    let memory_baseline = own_private_bytes();
    for cycle in 1..=3 {
        // Fixed three-request burst: ALL timestamps captured before the first query
        // in BOTH modes. No input is re-timestamped when it is dequeued.
        let queued_at = Instant::now();
        let pending = [queued_at; 3];
        let mut read_started = None;
        let mut completed = None;
        let mut queries = Vec::with_capacity(4);
        let before = own_private_bytes();
        let mut catalog_work = Duration::ZERO;
        let mut known_launch_service = Duration::ZERO;
        for phase in 0..2 {
            // This new Open is created only AFTER the whole pending cluster and
            // metadata disposal. It must cause a fresh read, even in joined mode.
            let post = if phase == 1 {
                let requested = Instant::now();
                assert!(requested > completed.expect("first query completion missing"), "post-completion request must be fresh");
                Some(requested)
            } else { None };
            let requests: &[Instant] = if let Some(ref post) = post { std::slice::from_ref(post) } else { &pending };
            for &requested in requests {
                if mode == "joined" && !needs_catalog(read_started, requested) { continue; }
                let started = Instant::now();
                let all = apps().unwrap_or_else(|_| panic!("read-only AppsFolder query failed"));
                // Only requests already submitted when enumeration STARTED join it.
                // Failed reads must not update coverage in production.
                read_started = Some(started);
                completed = Some(Instant::now());
                let metadata: Vec<_> = all.into_iter().map(|app| {
                    let way = app.way();
                    (app.id, app.name, way)
                    // Other App fields (including COM) drop here on this thread.
                }).collect();
                let elapsed = started.elapsed();
                catalog_work += elapsed;
                let count = metadata.len();
                assert!(count > 0, "empty catalog is not a representative measurement");
                // Fingerprinting and result formatting are outside every work timer.
                let (sum, xor) = parity(&metadata);
                drop(metadata);
                queries.push((count, sum, xor, elapsed.as_secs_f64() * 1000.0));
            }
            if phase == 0 {
                // Model a known Launch callback immediately after queued Opens.
                // Never invoke it: only project service time from measured work.
                known_launch_service = catalog_work;
                assert_eq!(queries.len(), if mode == "joined" { 1 } else { 3 });
            }
        }
        assert_eq!(queries.len(), if mode == "joined" { 2 } else { 4 });
        let after_drop = own_private_bytes();
        let reads: Vec<_> = queries.iter().map(|(count, sum, xor, elapsed)| json!({
            "count": count, "fingerprint_sum": format!("{sum:016x}"),
            "fingerprint_xor": format!("{xor:016x}"), "elapsed_ms": elapsed
        })).collect();
        println!("{}", json!({
            "probe": "request_catalog_work_v1", "domain": "CATALOG_WORK_AND_SIMULATED_DISPATCH",
            "mode": mode, "cycle": cycle, "first_in_process_cycle": cycle == 1,
            "os_cache_cold_not_guaranteed": true, "pending_open_count": 3,
            "pending_relative_request_ns": [0, 0, 0], "post_completion_open_is_fresh": true,
            "actual_query_count": queries.len(), "total_elapsed_ms": catalog_work.as_secs_f64() * 1000.0,
            "known_launch_simulated_service_ms": known_launch_service.as_secs_f64() * 1000.0,
            "fingerprint_and_formatting_excluded": true, "actual_launches": 0,
            "private_bytes_baseline": memory_baseline, "private_bytes_before": before,
            "private_bytes_after_drop": after_drop,
            "after_drop_delta_bytes": after_drop as i128 - before as i128,
            "after_drop_baseline_delta_bytes": after_drop as i128 - memory_baseline as i128,
            "fingerprint_algorithm": "fnv1a64_field_lengths_sum_xor_v1", "queries": reads
        }));
    }
}
