//! Opt-in catalog-only measurement: same candidate code, direct versus helper.
//! No UI, icon extraction or app launches. Helper child CPU is NOT counted here.
use super::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

fn private_bytes() -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    unsafe {
        GetProcessMemoryInfo(GetCurrentProcess(), &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS, counters.cb)
            .expect("own process memory counters unavailable");
    }
    counters.PrivateUsage as u64
}

fn thread_cycles() -> u64 {
    let mut value = 0;
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut value).expect("thread cycle counter unavailable") };
    value
}

// Order-independent, length-delimited noncryptographic parity checksum. Output
// contains only aggregate numbers, never individual identifiers/names/paths.
fn fingerprint(entries: &[catalog::Entry]) -> (u64, u64) {
    let (mut sum, mut xor) = (0u64, 0u64);
    for entry in entries {
        let mut hash = 0xcbf29ce484222325u64;
        for field in [&entry.id, &entry.name, &entry.way] {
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
#[ignore = "opt-in read-only AppsFolder catalog cost; fresh synthetic profile/process per mode"]
fn catalog_cost() {
    let mode = std::env::var("OSTROVOK_CATALOG_MODE").expect("set OSTROVOK_CATALOG_MODE=direct or helper");
    assert!(mode == "direct" || mode == "helper", "invalid catalog measurement mode");
    let exe = std::path::PathBuf::from(std::env::var_os("OSTROVOK_EXE").expect("set OSTROVOK_EXE to the same candidate Release executable with --apps"));
    // Establish STA before the baseline in BOTH modes; unwind also balances COM.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().expect("STA initialization failed");
    struct Sta;
    impl Drop for Sta { fn drop(&mut self) { unsafe { CoUninitialize() }; } }
    let _sta = Sta;
    let baseline = private_bytes();
    for open in 1..=3 {
        let before = private_bytes();
        let cycles = thread_cycles();
        let started = Instant::now();
        // direct() returns Entry metadata and drops all catalog COM objects;
        // helper load() returns the same metadata after child termination.
        let entries = if mode == "direct" {
            catalog::direct().unwrap_or_else(|_| panic!("direct catalog read failed"))
        } else {
            catalog::load(&exe, false).unwrap_or_else(|_| panic!("helper catalog read failed"))
        };
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let cycles = thread_cycles().checked_sub(cycles).expect("thread cycle counter moved backwards");
        let retained = private_bytes();
        let count = entries.len();
        assert!(count > 0, "empty catalog is not a representative catalog measurement");
        let (sum, xor) = fingerprint(&entries);
        drop(entries);
        let after_drop = private_bytes();
        println!("{}", json!({
            "probe": "isolated_catalog_v1", "mode": mode, "open": open,
            "elapsed_ms": elapsed_ms, "own_thread_cpu_cycles": cycles,
            "helper_child_cpu_excluded": mode == "helper",
            "baseline_private_bytes": baseline, "before_private_bytes": before,
            "retained_private_bytes": retained, "after_drop_private_bytes": after_drop,
            "retained_delta_bytes": retained as i128 - before as i128,
            "after_drop_delta_bytes": after_drop as i128 - before as i128,
            "after_drop_baseline_delta_bytes": after_drop as i128 - baseline as i128,
            "entry_count": count, "fingerprint_algorithm": "fnv1a64_field_lengths_sum_xor_v1",
            "fingerprint_sum": format!("{sum:016x}"), "fingerprint_xor": format!("{xor:016x}")
        }));
    }
}