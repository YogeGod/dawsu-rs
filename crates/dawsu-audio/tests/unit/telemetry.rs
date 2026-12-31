use super::*;

#[test]
fn visual_position_compensates_hardware_and_pdc_latency_only_while_playing() {
    let t = Arc::new(AudioTelemetry::default());
    t.sample_rate.store(48_000, Ordering::Relaxed);
    t.observed_buffer_frames.store(480, Ordering::Relaxed); // 10 ms
    t.pdc_latency_samples.store(240, Ordering::Relaxed); // 5 ms
    t.position.store(100.0_f64.to_bits(), Ordering::Relaxed);
    t.speed_bits.store(1.0_f64.to_bits(), Ordering::Relaxed);
    let handle = AudioTelemetryHandle(Arc::clone(&t));

    assert!((handle.output_latency_ms() - 15.0).abs() < 1e-6);
    // Paused: exact position, zero offset.
    assert!((handle.visual_position_ms() - 100.0).abs() < 1e-6);
    // Playing at 1.0x: 100 - 15 = 85 ms.
    t.playing.store(true, Ordering::Relaxed);
    assert!((handle.visual_position_ms() - 85.0).abs() < 1e-6);
    // Playing at 1.5x (DT): 100 - 15 * 1.5 = 77.5 ms.
    t.speed_bits.store(1.5_f64.to_bits(), Ordering::Relaxed);
    assert!((handle.visual_position_ms() - 77.5).abs() < 1e-6);
    // Clamped at 0.0 near song start.
    t.position.store(5.0_f64.to_bits(), Ordering::Relaxed);
    assert_eq!(handle.visual_position_ms(), 0.0);
}

#[test]
fn visual_position_skips_latency_subtraction_while_play_or_seek_is_pending_and_guards_edge_values() {
    let t = Arc::new(AudioTelemetry::default());
    t.sample_rate.store(48_000, Ordering::Relaxed);
    t.observed_buffer_frames.store(960, Ordering::Relaxed); // 20 ms
    t.position.store(500.0_f64.to_bits(), Ordering::Relaxed);
    t.playing.store(true, Ordering::Relaxed);
    // Simulate Play/Seek queued on UI thread before callback has rendered a buffer.
    t.command_seq.store(2, Ordering::Release);
    t.applied_seq.store(1, Ordering::Release);
    let handle = AudioTelemetryHandle(Arc::clone(&t));
    assert!((handle.visual_position_ms() - 500.0).abs() < 1e-6);

    // Once callback applies seq 2, latency compensation resumes.
    t.applied_seq.store(2, Ordering::Release);
    assert!((handle.visual_position_ms() - 480.0).abs() < 1e-6);

    // NaN / zero / negative speed falls back to 1.0x.
    for bad_speed in [f64::NAN, 0.0, -1.5, f64::INFINITY] {
        t.speed_bits.store(bad_speed.to_bits(), Ordering::Relaxed);
        assert!((handle.visual_position_ms() - 480.0).abs() < 1e-6);
    }

    // set_observed_buffer_ms stores rounded frame count for native Windows backends.
    t.sample_rate.store(48_000, Ordering::Relaxed);
    t.pdc_latency_samples.store(0, Ordering::Relaxed);
    t.set_observed_buffer_ms(60, 48_000);
    assert_eq!(handle.output_latency_samples(), 2880);
    assert!((handle.output_latency_ms() - 60.0).abs() < 1e-6);

    // Zero sample rate and saturating sample addition do not divide by zero or wrap.
    t.sample_rate.store(0, Ordering::Relaxed);
    t.observed_buffer_frames.store(u32::MAX, Ordering::Relaxed);
    t.pdc_latency_samples.store(100, Ordering::Relaxed);
    assert_eq!(handle.output_latency_samples(), u32::MAX);
    assert!(handle.output_latency_ms().is_finite());
}

#[test]
fn cpal_output_timestamp_latency_caps_at_250ms_and_overrides_buffer_estimate() {
    let t = Arc::new(AudioTelemetry::default());
    t.sample_rate.store(48_000, Ordering::Relaxed);
    t.observed_buffer_frames.store(480, Ordering::Relaxed); // 10 ms fallback
    t.pdc_latency_samples.store(240, Ordering::Relaxed); // 5 ms PDC
    t.position.store(300.0_f64.to_bits(), Ordering::Relaxed);
    t.playing.store(true, Ordering::Relaxed);
    let handle = AudioTelemetryHandle(Arc::clone(&t));

    // Before cpal timestamp arrives, uses observed_buffer_frames + PDC = 15 ms.
    assert!((handle.output_latency_ms() - 15.0).abs() < 1e-6);

    // Measured cpal latency (35 ms) overrides 10 ms fallback -> 35 + 5 = 40 ms.
    t.set_cpal_latency(std::time::Duration::from_millis(35), 48_000);
    assert!((handle.output_latency_ms() - 40.0).abs() < 1e-6);
    assert!((handle.visual_position_ms() - 260.0).abs() < 1e-6);

    // Outlier cpal timestamps (> 250 ms) clamp to 250 ms (+ 5 ms PDC = 255 ms).
    t.set_cpal_latency(std::time::Duration::from_secs(2), 48_000);
    assert!((handle.output_latency_ms() - 255.0).abs() < 1e-6);
    assert!((handle.visual_position_ms() - 45.0).abs() < 1e-6);
}
