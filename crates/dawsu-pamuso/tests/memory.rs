//! Reading loses no memory and leaves no temp file. The only test in this file, so nothing else in the process uses any.

/// The memory this process holds, in bytes.
#[cfg(windows)]
fn memory() -> Option<usize> {
    /// `PROCESS_MEMORY_COUNTERS_EX`: two 32-bit numbers, then nine sizes. The last is `PrivateUsage`.
    #[repr(C)]
    struct Counters {
        cb: u32,
        page_faults: u32,
        sizes: [usize; 9],
    }
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, counters: *mut Counters, size: u32) -> i32;
    }
    let size = size_of::<Counters>() as u32;
    let mut counters = Counters { cb: size, page_faults: 0, sizes: [0; 9] };
    // SAFETY: Windows fills in a structure of the size it is told.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.sizes[8])
}

#[cfg(not(windows))]
fn memory() -> Option<usize> {
    let pages: usize = std::fs::read_to_string("/proc/self/statm").ok()?.split(' ').nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

#[test]
fn a_thousand_reads_leave_nothing_behind() {
    let slider = "100,120,2000,2,4,B|200:100|300:50,1,100.5,2|8,1:2|3:1,1:2:3:40:kick.wav";
    let hit_objects = vec![slider; 5000];
    let read = || assert!(dawsu_pamuso::read(&["0,500,4,1,0,60,1,0"], &hit_objects).unwrap().hit_object(4999).is_some());
    for _ in 0..20 {
        read();
    }
    let before = memory();
    for _ in 0..1000 {
        read();
    }
    let after = memory();
    let own = format!("dawsu-{}-", std::process::id());
    let left = std::fs::read_dir(std::env::temp_dir()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(&own));
    assert_eq!(left.count(), 0);

    let (Some(before), Some(after)) = (before, after) else {
        eprintln!("skipped: this system does not say how much memory is used");
        return;
    };
    let grown = after.saturating_sub(before);
    println!("grown by {} KiB", grown / 1024);
    // The smallest part a note owns is 8 bytes, so losing one kind of them would be 40 MB.
    assert!(grown < 20_000_000, "grown by {grown} bytes");
}
