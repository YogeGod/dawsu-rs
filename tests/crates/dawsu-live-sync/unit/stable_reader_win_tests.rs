use super::*;

#[test]
fn restart_latency_confirms_at_first_poll_after_pause_threshold() {
    let threshold = Duration::from_nanos(PAUSE_HYSTERESIS_NS as u64);
    for ms in [5, 6, 8, 9, 10, 12, 16, 20, 33] {
        let step = Duration::from_millis(ms);
        let mut at = Duration::ZERO;
        while at < STATIONARY_HOLD {
            at += step;
        }
        assert!(at > threshold && at - step <= threshold, "poll={step:?}, confirmation={at:?}");
    }
}

#[test]
fn read_bytes_rejects_addresses_outside_wow64() {
    // The current-process pseudo-handle lets a missing guard read real local data.
    let mut dst = [0; 4];
    assert_eq!(read_bytes(-1, 0xffff, &mut dst), 0);
    assert_eq!(read_bytes(-1, WOW64_MAX_ADDR - 1, &mut dst), 0);
    #[cfg(target_pointer_width = "64")]
    {
        static SOURCE: [u8; 4] = *b"test";
        let addr = SOURCE.as_ptr() as usize;
        let addr = addr.max(WOW64_MAX_ADDR + 1);
        assert_eq!(read_bytes(-1, addr, &mut dst), 0);
    }
    assert_eq!(dst, [0; 4]);
}

#[test]
fn memory_basic_information_matches_win32_abi_size() {
    let expected = if cfg!(target_pointer_width = "64") { 48 } else { 28 };
    assert_eq!(core::mem::size_of::<MemoryBasicInformation>(), expected);
}

#[test]
fn process_entry_32w_matches_win32_abi_size() {
    let expected = if cfg!(target_pointer_width = "64") { 568 } else { 556 };
    assert_eq!(core::mem::size_of::<ProcessEntry32W>(), expected);
}

/// Live read-only diagnostic against a currently running 32-bit `osu!stable` Editor.
/// Run manually via `cargo test -p dawsu-live-sync live_probe_running_osu_stable_readonly -- --ignored --nocapture`.
#[test]
#[ignore]
fn live_probe_running_osu_stable_readonly() {
    let FoundOsu::Stable { handle, exe_path } = find_osu_process() else {
        panic!("osu!stable is not currently running");
    };
    let stop = AtomicBool::new(false);
    let t0 = Instant::now();
    let addrs = scan_signatures(handle.0, &stop).expect("Stage 2A AOB signatures must resolve on live osu!stable");
    let stage2a_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let status = read_status(handle.0, &addrs).expect("status");
    let time_ms = read_play_time_ms(handle.0, &addrs).expect("playTime");
    let bm_ptr = read_beatmap_ptr(handle.0, &addrs);
    let t1 = Instant::now();
    let slots = editor_win::scan_editor_slots(handle.0, bm_ptr, editor_win::EditorMemSlots::default(), &stop);
    let stage2b_scan_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let mut cached_songs = None;
    let mut cached_path = None;
    let snap = read_snapshot(handle.0, &addrs, &slots, &exe_path, &mut cached_songs, &mut cached_path).expect("snapshot");
    println!(
        "LIVE_PROBE_ATTACH: stage2a_scan_ms={stage2a_ms:.2} stage2b_scan_ms={stage2b_scan_ms:.2} status={status} time_ms={time_ms} bm_ptr=0x{bm_ptr:X} hom_slot={:?} ed_slot={:?} beat_divisor={:?} map={:?}",
        slots.hom_static_slot.map(|a| format!("0x{a:X}")),
        slots.editor_static_slot.map(|a| format!("0x{a:X}")),
        snap.live_beat_divisor,
        snap.beatmap_file,
    );
    assert_eq!(status, OSU_STATE_EDIT, "osu!stable must be in Editor (status=1)");
    assert!(slots.hom_static_slot.is_some(), "HitObjectManager static slot must resolve");
    assert!(slots.editor_static_slot.is_some(), "Editor.Instance static slot must resolve");
    assert!(snap.live_beat_divisor.is_some(), "live BeatDivisor must resolve");

    // Measure 30 consecutive read_live_hit_objects scans (~2.4s) + 120 Hz tick cadence.
    let mut tracker = LiveEditorTracker::new();
    let bm_key = snap.beatmap_file.as_deref().unwrap_or("unknown");
    let mut scan_times_ms = Vec::with_capacity(30);
    let mut obj_count = 0usize;
    let mut torn_reads = 0usize;
    let mut spurious_diffs = 0usize;
    let mut selected_count = 0usize;
    for i in 0..30 {
        let s0 = Instant::now();
        match editor_win::read_live_hit_objects(handle.0, &slots, bm_ptr) {
            Some(objs) => {
                let dt = s0.elapsed().as_secs_f64() * 1000.0;
                scan_times_ms.push(dt);
                obj_count = objs.len();
                selected_count = objs.iter().filter(|o| o.selected).count();
                let diff = tracker.ingest(bm_key, objs);
                if i > 0 && !diff.is_empty() {
                    spurious_diffs += 1;
                }
            }
            None => torn_reads += 1,
        }
        thread::sleep(Duration::from_millis(80));
    }
    assert!(!scan_times_ms.is_empty(), "expected successful object scans, torn_reads={torn_reads}/30");
    scan_times_ms.sort_by(f64::total_cmp);
    let p50 = scan_times_ms[scan_times_ms.len() / 2];
    let p95 = scan_times_ms[(scan_times_ms.len() * 95) / 100];
    let max = *scan_times_ms.last().unwrap_or(&0.0);

    // Also measure 100 fast playTime polls (~800ms @ 8ms).
    let mut tick_read_us = Vec::with_capacity(100);
    for _ in 0..100 {
        let r0 = Instant::now();
        let _ = read_play_time_ms(handle.0, &addrs).expect("playTime");
        tick_read_us.push(r0.elapsed().as_secs_f64() * 1_000_000.0);
        thread::sleep(POLL_PERIOD);
    }
    tick_read_us.sort_by(f64::total_cmp);
    let tick_p50_us = tick_read_us[tick_read_us.len() / 2];
    let tick_p95_us = tick_read_us[(tick_read_us.len() * 95) / 100];

    println!(
        "LIVE_PROBE_PERF: objects={obj_count} selected={selected_count} torn_reads={torn_reads}/30 spurious_diffs={spurious_diffs}/29 obj_scan_ms(p50={p50:.2}, p95={p95:.2}, max={max:.2}) playTime_read_us(p50={tick_p50_us:.1}, p95={tick_p95_us:.1})"
    );
    assert!(obj_count > 0);
    assert_eq!(torn_reads, 0, "expected zero torn reads during idle scans");
    assert_eq!(spurious_diffs, 0, "expected zero spurious diffs during idle scans");
}
