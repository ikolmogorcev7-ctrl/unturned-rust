//! OS process counters include driver, thread and allocator overhead.
//! These are process peaks over the run, independent of sampling cadence.
#[derive(Debug, serde::Serialize)]
pub(super) struct ProcessMemory {
    working_set_bytes: u64,
    peak_working_set_bytes: u64,
    private_commit_bytes: Option<u64>,
    peak_private_commit_bytes: Option<u64>,
}

#[cfg(windows)]
pub(super) fn read() -> Option<ProcessMemory> {
    use std::ffi::c_void;
    // PROCESS_MEMORY_COUNTERS_EX (psapi.h). The pagefile fields measure
    // committed private bytes, not bytes physically paged out.
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_nonpaged_pool: usize,
        nonpaged_pool: usize,
        commit: usize,
        peak_commit: usize,
        private_commit: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, size: u32)
        -> i32;
    }
    let size = size_of::<Counters>() as u32;
    let mut c = Counters {
        size,
        ..Default::default()
    };
    // SAFETY: the current process pseudo-handle is valid without CloseHandle.
    // The exclusive, correctly sized C structure lives until the call returns.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) };
    (ok != 0).then_some(ProcessMemory {
        working_set_bytes: c.working_set as u64,
        peak_working_set_bytes: c.peak_working_set as u64,
        private_commit_bytes: Some(c.private_commit as u64),
        peak_private_commit_bytes: Some(c.peak_commit as u64),
    })
}

#[cfg(target_os = "linux")]
pub(super) fn read() -> Option<ProcessMemory> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let kib = |name: &str| {
        let line = s.lines().find_map(|l| l.strip_prefix(name))?;
        let n = line
            .trim()
            .strip_suffix(" kB")?
            .trim()
            .parse::<u64>()
            .ok()?;
        n.checked_mul(1024)
    };
    Some(ProcessMemory {
        working_set_bytes: kib("VmRSS:")?,
        peak_working_set_bytes: kib("VmHWM:")?,
        private_commit_bytes: None,
        peak_private_commit_bytes: None,
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn read() -> Option<ProcessMemory> {
    None
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn process_peak_includes_current_residency() {
    let m = read().unwrap();
    assert!(m.peak_working_set_bytes >= m.working_set_bytes && m.working_set_bytes > 0);
    #[cfg(windows)]
    assert!(m.peak_private_commit_bytes.unwrap() >= m.private_commit_bytes.unwrap());
}
