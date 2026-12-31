use super::*;

#[test]
fn dll_tracks_sub_half_ms_under_4ms_jitter_and_resets_generation() {
    let rate = 48_000u32;
    let frames = 512u32;
    let t_nom_ns = f64::from(frames) * 1e9 / f64::from(rate);
    let mut dll = AudioClockDll::new(0.1);
    let mut max_settled_err_ns = 0i64;
    let mut max_song_err_ms = 0.0_f64;

    // Deterministic +-4 ms alternating jitter across 700 callbacks (~7.5 s).
    let jitter_pattern_ns: [f64; 8] = [0.0, 3_900_000.0, -3_800_000.0, 2_500_000.0, -4_000_000.0, 1_700_000.0, -2_200_000.0, 3_200_000.0];
    for k in 0..700usize {
        let true_t_ns = k as f64 * t_nom_ns;
        let jitter_ns = if k == 0 { 0.0 } else { jitter_pattern_ns[k % jitter_pattern_ns.len()] };
        let now_ns = (true_t_ns + jitter_ns).round() as i64;
        let true_song_ms = k as f64 * f64::from(frames) * 1000.0 / f64::from(rate);
        let snap = dll.update(now_ns, frames, rate, true_song_ms, 1.0, true);
        if k >= 450 {
            let err_ns = (snap.anchor_instant_ns - true_t_ns.round() as i64).abs();
            max_settled_err_ns = max_settled_err_ns.max(err_ns);

            // Query an event arriving 4.0 ms into this callback.
            let query_ns = true_t_ns.round() as i64 + 4_000_000;
            let got_ms = snap.instant_ns_to_song_ms(query_ns);
            let expected_ms = true_song_ms + 4.0;
            max_song_err_ms = max_song_err_ms.max((got_ms - expected_ms).abs());
        }
    }
    assert!(max_settled_err_ns < 500_000, "expected < 0.5 ms DLL phase error under +-4 ms jitter, got {} ms", max_settled_err_ns as f64 * 1e-6);
    assert!(max_song_err_ms < 0.5, "expected < 0.5 ms interpolated song error, got {max_song_err_ms}");

    // Reset bumps generation and restarts cleanly after a Seek/Cycle jump without drift leak.
    dll.reset(3);
    let jump_ns = 10_000_000_000_i64;
    let snap = dll.update(jump_ns, frames, rate, 12_345.0, 1.5, true);
    assert_eq!(snap.generation, 3);
    assert!((snap.instant_ns_to_song_ms(jump_ns + 10_000_000) - 12_360.0).abs() < 0.05);
}

#[test]
fn clock_snapshot_slot_seqlock_round_trip() {
    let slot = ClockSnapshotSlot::new();
    assert!(slot.load().is_none());
    let snap = ClockSnapshot {
        anchor_instant_ns: 42_000_000,
        anchor_song_ms: 1500.25,
        anchor_sample: 2048,
        rate: 48_000,
        speed: 1.25,
        filtered_period_s: 512.0 / 48_000.0,
        period_frames: 512,
        playing: true,
        generation: 7,
    };
    slot.store(snap);
    assert_eq!(slot.load(), Some(snap));
}

#[test]
fn audible_song_ms_subtracts_scaled_output_latency_while_playing_and_monotonic_now_ns_advances() {
    let t0 = monotonic_now_ns();
    let t1 = monotonic_now_ns();
    assert!(t1 >= t0, "monotonic_now_ns must be non-decreasing ({t0} -> {t1})");

    let mut snap = ClockSnapshot {
        anchor_instant_ns: 100_000_000,
        anchor_song_ms: 1000.0,
        anchor_sample: 0,
        rate: 48_000,
        speed: 1.5 * 1.02, // 1.53 effective speed
        filtered_period_s: 512.0 / 48_000.0,
        period_frames: 512,
        playing: true,
        generation: 1,
    };
    // 10 ms after anchor: rendered = 1000 + 10 * 1.53 = 1015.3 ms.
    // With 20 ms output latency: audible = 1015.3 - 20 * 1.53 = 984.7 ms.
    let audible = snap.audible_song_ms(110_000_000, 20.0);
    assert!((audible - 984.7).abs() < 1e-6, "got {audible}");

    // Non-finite or negative latency is ignored cleanly.
    assert!((snap.audible_song_ms(110_000_000, f64::NAN) - 1015.3).abs() < 1e-6);
    assert!((snap.audible_song_ms(110_000_000, -5.0) - 1015.3).abs() < 1e-6);

    // Near song start, clamps at 0.0.
    snap.anchor_song_ms = 5.0;
    assert_eq!(snap.audible_song_ms(100_000_000, 20.0), 0.0);

    // Paused: returns anchor_song_ms directly without latency subtraction.
    snap.playing = false;
    assert!((snap.audible_song_ms(110_000_000, 20.0) - 5.0).abs() < 1e-6);
}
