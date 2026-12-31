use super::*;
use crate::mixer::tests::{ConstantLiveSource, clip};
use crate::telemetry::AudioTelemetryHandle;

#[test]
fn shared_renderer_produces_native_stereo_pcm_and_updates_telemetry() {
    let (mut render, mut handles) = build_render_parts(48_000, 2, false, None);
    let send = &mut handles.cmd_tx;
    let telemetry = &handles.telemetry;
    assert!(send.try_push(Command::Seek(400.0, 1)).is_ok());
    assert!(send.try_push(Command::Audition(Arc::new(AudioClip { samples: vec![0.25; 2], channels: 1, sample_rate: 48_000 }), 1.0,)).is_ok());
    let mut pcm = [0_i16; 4];
    render.fill(&mut pcm);
    assert_eq!(pcm, [8192; 4]);
    assert_eq!(f32::from_bits(telemetry.peak.load(Ordering::Relaxed)), 0.25);
    assert_eq!(unpack_f32_pair(telemetry.master_peak_lr.load(Ordering::Relaxed)), (0.25, 0.25));
    assert!((f32::from_bits(telemetry.phase_corr.load(Ordering::Relaxed)) - 1.0).abs() < 1e-6);
    assert_eq!(f64::from_bits(telemetry.position.load(Ordering::Relaxed)), 400.0);
}

#[test]
fn listen_progress_is_seeded_immediately_advances_monotonically_and_clears_on_stop_or_end() {
    let mut harness = RtBenchHarness::new(1000, 2);
    assert_eq!(harness.listen_progress(), None);

    // Pre-fill immediacy: seeded before first callback runs.
    harness.listen(Some(clip(0.5, 100)));
    assert_eq!(harness.listen_progress(), Some((0.0, 100.0)));

    let mut buf = vec![0.0f32; 40 * 2];
    harness.fill(&mut buf);
    let (pos1, dur1) = harness.listen_progress().expect("still playing at 40 ms");
    assert!((pos1 - 40.0).abs() < 0.1 && (dur1 - 100.0).abs() < 0.1, "got ({pos1}, {dur1})");

    harness.fill(&mut buf);
    let (pos2, dur2) = harness.listen_progress().expect("still playing at 80 ms");
    assert!(pos2 > pos1 && (pos2 - 80.0).abs() < 0.1 && (dur2 - 100.0).abs() < 0.1);

    // Pre-fill stop immediacy: clears before next callback.
    harness.listen(None);
    assert_eq!(harness.listen_progress(), None);
    harness.fill(&mut buf);
    assert_eq!(harness.listen_progress(), None);

    // Natural end clears to None after clip finishes.
    harness.listen(Some(clip(0.25, 30)));
    assert_eq!(harness.listen_progress(), Some((0.0, 30.0)));
    harness.fill(&mut buf);
    assert_eq!(harness.listen_progress(), None);
}

#[test]
fn stream_render_swaps_and_retires_live_source_without_audio_thread_drop() {
    let (mut render, mut handles) = build_render_parts(48_000, 2, false, None);
    let send = &mut handles.cmd_tx;
    let retire_live_rx = &mut handles.retire_live_rx;
    let telemetry = &handles.telemetry;

    let source = ConstantLiveSource { left_value: 0.5, right_value: 0.5, ..Default::default() };
    assert!(send.try_push(Command::SetLiveSource(Some(Box::new(source)))).is_ok());

    let mut pcm = [0_i16; 8];
    render.fill(&mut pcm);
    assert!(retire_live_rx.try_pop().is_none());
    assert_eq!(f32::from_bits(telemetry.peak.load(Ordering::Relaxed)), 0.5);

    // Replacing with None hands the previous source back over the retirement ring.
    assert!(send.try_push(Command::SetLiveSource(None)).is_ok());
    render.fill(&mut pcm);
    assert!(retire_live_rx.try_pop().is_some());
    assert!(retire_live_rx.try_pop().is_none());
}

#[test]
fn spectrum_tap_zero_pushes_when_disabled_and_phase_corr_negative_one_on_inverted_tone() {
    struct InvertedTone;
    impl LiveAudioSource for InvertedTone {
        fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _rate: u32, _playing: bool) {
            for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                let s = (i as f32 * 0.1).sin() * 0.5;
                *l = s;
                *r = -s;
            }
        }
    }
    let mut harness = RtBenchHarness::new(48_000, 2);
    harness.set_live_source(Some(Box::new(InvertedTone)));
    harness.play(true);
    let mut out = vec![0.0_f32; 512 * 2];
    for _ in 0..4 {
        harness.fill(&mut out);
    }
    let mut drained = Vec::new();
    assert_eq!(harness.spectrum_tap().drain_into(&mut drained, 1024).0, 0);
    assert!(harness.phase_correlation() <= -0.99, "phase={}", harness.phase_correlation());

    harness.set_spectrum_tap_enabled(true);
    harness.fill(&mut out);
    let (n, sr) = harness.spectrum_tap().drain_into(&mut drained, 1024);
    assert_eq!((n, sr), (512, 48_000));
    // Inverted L + (-L) sums cleanly to zero mono signal.
    assert!(drained.iter().all(|v| v.abs() < 1e-6));
}

#[test]
fn stop_auditions_immediately_silences_active_preview_voices() {
    let mut engine = RtBenchHarness::new(48_000, 2);
    let clip = Arc::new(AudioClip { samples: vec![0.5; 4800], channels: 1, sample_rate: 48_000 });
    engine.audition(clip, 1.0);
    let mut before = vec![0.0f32; 128];
    engine.fill(&mut before);
    assert!(before.iter().any(|&s| s.abs() > 0.1), "audition voice must emit audio before stop_auditions");
    engine.stop_auditions();
    let mut after = vec![0.0f32; 128];
    engine.fill(&mut after);
    assert!(after.iter().all(|&s| s.abs() < 1e-6), "stop_auditions must immediately silence active audition voices");
}

#[test]
fn song_and_hitsound_impulses_align_to_exact_zero_sample_offset_and_monotonic_counter() {
    let rate = 48_000u32;
    let impulse_frame = 480usize; // 10.0 ms at 48 kHz
    let mut song_samples = vec![0.0f32; 2400];
    song_samples[impulse_frame] = 0.4;
    let song = Arc::new(AudioClip { samples: song_samples, channels: 1, sample_rate: rate });
    let hit = Arc::new(AudioClip { samples: vec![0.3, 0.0, 0.0, 0.0], channels: 1, sample_rate: rate });
    let cue = ScheduledSound { at_ms: 10.0, end_ms: None, clip: hit, gain: 1.0, strip_id: 0, shape: Default::default() };

    let mut engine = RtBenchHarness::new(rate, 2);
    let load = engine.prepare_load(Some(song), vec![cue], 1.0);
    engine.push_prepared_load(load);
    engine.seek(0.0);
    engine.play(true);

    let mut buf = vec![0.0f32; 960 * 2]; // 20 ms stereo
    engine.fill(&mut buf);

    let left_at_10ms = buf[impulse_frame * 2];
    assert!((left_at_10ms - 0.7).abs() < 0.02, "song (0.4) + hitsound (0.3) must sum at exact 0-sample offset (got {left_at_10ms})");
    let handle = AudioTelemetryHandle(Arc::clone(&engine.handles.telemetry));
    assert_eq!(handle.callback_samples(), 960);
    // Visual playhead subtracts the 20 ms hardware buffer (960 frames) while playing.
    assert!((handle.position_ms() - 20.0).abs() < 1e-3);
    assert!(handle.visual_position_ms() < 1e-3);

    engine.fill(&mut buf);
    assert_eq!(handle.callback_samples(), 1920);
    assert!((handle.position_ms() - 40.0).abs() < 1e-3);
    assert!((handle.visual_position_ms() - 20.0).abs() < 1e-3);

    // Seeking while playing must not jump the visual playhead backwards before the next callback.
    engine.seek(500.0);
    engine.handles.telemetry.position.store(500.0_f64.to_bits(), Ordering::Release);
    assert!((handle.visual_position_ms() - 500.0).abs() < 1e-3);
    engine.fill(&mut buf);
    assert!((handle.position_ms() - 520.0).abs() < 1e-3);
    assert!((handle.visual_position_ms() - 500.0).abs() < 1e-3);
}

#[test]
fn pause_without_seek_returns_normal_speed_to_the_unstretched_path() {
    let mut engine = RtBenchHarness::new(48_000, 2);
    let load = engine.prepare_load(Some(clip(0.25, 4_000)), Vec::new(), 1.0);
    engine.push_prepared_load(load);
    engine.keep_pitch(true);
    engine.play(true);
    engine.set_sync_rate_ratio(1.01);
    let mut buf = [0.0f32; 960];
    engine.fill(&mut buf);
    assert!(engine.render.mixer.stretcher.is_primed());
    engine.set_sync_rate_ratio(1.0);
    engine.fill(&mut buf);
    assert!(engine.render.mixer.stretcher.is_primed(), "stay continuous across 1x while playing");
    engine.play(false);
    engine.fill(&mut buf);
    engine.play(true);
    engine.fill(&mut buf);
    assert!(!engine.render.mixer.stretcher.is_primed(), "pause must release the stretcher without a seek");
}

#[test]
fn sync_rate_ratio_command_trims_advance_clamps_preserves_dll_generation_and_resets_on_stop() {
    let rate = 48_000u32;
    let frames = 480usize; // 10.0 ms at 48 kHz
    let mut buf = vec![0.0_f32; frames * 2];

    let mut engine = RtBenchHarness::new(rate, 2);
    engine.seek(1000.0);
    engine.play(true);
    engine.fill(&mut buf);
    let pos_after_nominal = engine.position_ms();
    assert!((pos_after_nominal - 1010.0).abs() < 1e-6, "got {pos_after_nominal}");
    let snap_initial = engine.clock_snapshot().expect("snapshot published");
    let gen_before = snap_initial.generation;
    assert!((snap_initial.speed - 1.0).abs() < 1e-9);

    // +2% sync rate ratio advances 2% faster (10.2 ms) WITHOUT bumping DLL generation.
    engine.set_sync_rate_ratio(1.02);
    engine.fill(&mut buf);
    let delta_fast = engine.position_ms() - pos_after_nominal;
    assert!((delta_fast - 10.2).abs() < 1e-6, "expected 10.2 ms advance at 1.02x, got {delta_fast}");
    let snap_fast = engine.clock_snapshot().expect("snapshot published");
    assert_eq!(snap_fast.generation, gen_before, "SyncRateRatio must not reset DLL generation");
    assert!((snap_fast.speed - 1.02).abs() < 1e-9, "DLL snapshot must publish effective speed");

    // Audible song time subtracts output latency scaled by effective speed.
    let audible = engine.audible_song_ms(snap_fast.anchor_instant_ns).expect("audible_song_ms available");
    let expected_audible = (snap_fast.anchor_song_ms - 10.0 * 1.02).max(0.0);
    assert!((audible - expected_audible).abs() < 1e-4, "expected {expected_audible}, got {audible}");

    // Clamping: NaN -> 1.0, 5.0 -> 1.02, 0.1 -> 0.98, +Inf -> 1.0.
    for (input, expected_delta) in [(f64::NAN, 10.0), (5.0, 10.2), (0.1, 9.8), (f64::INFINITY, 10.0)] {
        let before = engine.position_ms();
        engine.set_sync_rate_ratio(input);
        engine.fill(&mut buf);
        let delta = engine.position_ms() - before;
        assert!((delta - expected_delta).abs() < 1e-6, "input {input:?}: expected delta {expected_delta}, got {delta}");
        assert_eq!(engine.clock_snapshot().unwrap().generation, gen_before, "clamped SyncRateRatio({input:?}) must not reset DLL generation");
    }

    // Stopping playback (Play(false)) resets sync_rate_ratio back to 1.0.
    engine.set_sync_rate_ratio(1.02);
    engine.fill(&mut buf);
    engine.play(false);
    engine.fill(&mut buf);
    let stopped_pos = engine.position_ms();
    engine.play(true);
    engine.fill(&mut buf);
    let resumed_delta = engine.position_ms() - stopped_pos;
    assert!((resumed_delta - 10.0).abs() < 1e-6, "stop must reset sync_rate_ratio to 1.0, got delta {resumed_delta}");
    assert!((engine.clock_snapshot().unwrap().speed - 1.0).abs() < 1e-9);
}

#[test]
fn many_quick_instrument_changes_end_no_instrument_on_the_audio_thread() {
    struct Noted(Arc<AtomicU32>);
    impl LiveAudioSource for Noted {
        fn process_block(&mut self, _left: &mut [f32], _right: &mut [f32], _rate: u32, _playing: bool) {}
    }
    impl Drop for Noted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let ended = Arc::new(AtomicU32::new(0));
    let mut engine = RtBenchHarness::new(48_000, 2);
    for _ in 0..200 {
        engine.set_live_source(Some(Box::new(Noted(Arc::clone(&ended)))));
    }
    engine.set_live_source(None);
    // Each buffer takes 64 commands at most.
    for _ in 0..4 {
        engine.fill(&mut [0.0; 32]);
    }
    assert_eq!(ended.load(Ordering::Relaxed), 0, "instruments that ended on the audio thread");
    engine.drain_retired();
    assert_eq!(ended.load(Ordering::Relaxed), 200, "all are collected");
}
