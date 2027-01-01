use super::*;
use crate::Mixer;
use std::sync::Arc;

fn stereo_sine(sample_rate: u32, frames: usize, freq_hz: f32, gain: f32) -> Arc<AudioClip> {
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let v = (2.0 * std::f32::consts::PI * freq_hz * i as f32 / sample_rate as f32).sin() * gain;
        samples.push(v);
        samples.push(v);
    }
    Arc::new(AudioClip { samples, channels: 2, sample_rate })
}

#[test]
fn mixer_streams_pitch_preserving_stretch_at_half_and_one_point_five_speed() {
    let rate = 48_000;
    let song = stereo_sine(rate, 4 * 48_000, 220.0, 0.5);

    for speed in [0.5_f64, 1.5_f64] {
        let mut mixer = Mixer::new(rate);
        mixer.song = Some(song.clone());
        mixer.speed = speed;
        mixer.playing = true;
        mixer.seek(500.0);

        // Render 0.5 seconds of stereo output across multiple callback-sized blocks.
        let total_frames = (rate / 2) as usize;
        let mut out = vec![0.0_f32; total_frames * 2];
        for chunk in out.chunks_mut(512 * 2) {
            mixer.render(chunk, 2);
        }

        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "speed {speed}: output must be finite and bounded");
        let peak = out.iter().fold(0.0_f32, |a, &b| a.max(b.abs()));
        assert!(peak > 0.1, "speed {speed}: expected non-silent stretched output, peak={peak}");
        // Position advances by rendered_ms * speed.
        let expected_pos = 500.0 + 500.0 * speed;
        assert!((mixer.position_ms - expected_pos).abs() < 1.0, "speed {speed}: expected pos ~{expected_pos}, got {}", mixer.position_ms);
    }
}

#[test]
fn keep_pitch_toggle_switches_between_stretched_and_direct_playback() {
    let rate = 48_000u32;
    let song = stereo_sine(rate, 48_000, 440.0, 0.5);

    let mut direct = Mixer::new(rate);
    direct.song = Some(song.clone());
    direct.playing = true;
    direct.speed = 0.5;
    direct.keep_pitch = false;
    let mut buf_direct = vec![0.0_f32; 4096 * 2];
    direct.render(&mut buf_direct, 2);

    let mut pitched = Mixer::new(rate);
    pitched.song = Some(song);
    pitched.playing = true;
    pitched.speed = 0.5;
    pitched.keep_pitch = true;
    let mut buf_pitched = vec![0.0_f32; 4096 * 2];
    pitched.render(&mut buf_pitched, 2);

    // Zero-crossing count on direct 0.5x playback should be roughly half of pitch-preserved 0.5x.
    let crossings = |buf: &[f32]| -> usize {
        buf.as_chunks::<2>().0.iter().skip(512).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    };
    let zc_direct = crossings(&buf_direct);
    let zc_pitched = crossings(&buf_pitched);
    assert!(zc_pitched > zc_direct + 8, "keep_pitch=true ({zc_pitched} cycles) should preserve ~440Hz vs direct 0.5x ({zc_direct} cycles)");
}

#[test]
fn pitch_time_stretch_clip_handles_identity_short_20ms_clips_pitch_shift_and_duration_cap() {
    let rate = 48_000u32;
    // Short 20 ms stereo hitsound (960 frames) — far below signalsmith's internal latency.
    let short = stereo_sine(rate, 960, 440.0, 0.6);

    // 1. Identity bypass returns exact bit-identical samples.
    let id = pitch_time_stretch_clip(&short, 0.0, 1.0, 60.0).unwrap();
    assert_eq!(id.samples, short.samples);

    // 2. Short 20 ms hitsound succeeds across 0.5x, 2.0x, +7 st, -12 st with exact frame counts.
    for (st, ratio, expected_frames) in [(0.0, 0.5, 480), (0.0, 2.0, 1920), (7.0, 1.0, 960), (-12.0, 1.0, 960)] {
        let out = pitch_time_stretch_clip(&short, st, ratio, 60.0).unwrap();
        assert_eq!(out.samples.len(), expected_frames * 2, "st={st} ratio={ratio}");
        assert!(out.samples.iter().all(|s| s.is_finite()), "st={st} ratio={ratio}");
        let peak = out.samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(peak > 0.05, "expected audible output for st={st} ratio={ratio}, peak={peak}");
    }

    // 3. Pitch +12 st doubles zero-crossing count on a 200 ms 440 Hz tone while preserving length.
    let tone = stereo_sine(rate, (rate / 5) as usize, 440.0, 0.5);
    let up_oct = pitch_time_stretch_clip(&tone, 12.0, 1.0, 60.0).unwrap();
    assert_eq!(up_oct.samples.len(), tone.samples.len());
    let zc = |buf: &[f32]| -> usize {
        buf.as_chunks::<2>().0.iter().skip(1024).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    };
    let zc_orig = zc(&tone.samples);
    let zc_up = zc(&up_oct.samples);
    assert!(zc_up > (zc_orig * 17) / 10, "expected ~2x frequency for +12 st: orig={zc_orig}, up={zc_up}");

    // 4. Duration cap rejects output > max_output_secs.
    let long = AudioClip { samples: vec![0.1; (rate as usize) * 20], channels: 1, sample_rate: rate };
    assert!(pitch_time_stretch_clip(&long, 0.0, 4.0, 60.0).is_err());

    // 5. Twice as long keeps the tone.
    let rate = 16000;
    let input = AudioClip {
        samples: (0..rate * 2).map(|i| (2.0 * std::f32::consts::PI * 220.0 * i as f32 / rate as f32).sin() * 0.5).collect(),
        channels: 1,
        sample_rate: rate,
    };
    let output = pitch_time_stretch_clip(&input, 0.0, 2.0, 60.0).unwrap();
    assert_eq!(output.samples.len(), input.samples.len() * 2);
    let section = &output.samples[rate as usize..rate as usize * 3];
    let crossings = section.windows(2).filter(|p| p[0] <= 0.0 && p[1] > 0.0).count();
    let frequency = crossings as f64 / 2.0;
    assert!((215.0..=225.0).contains(&frequency), "measured zero-crossing frequency: {frequency}");
    assert!(output.samples.iter().all(|v| v.is_finite()));
}

#[test]
fn mixer_skips_stretcher_when_song_muted_and_avoids_reprime_clicks_under_sync_rate_trim() {
    let rate = 48_000u32;
    let song = stereo_sine(rate, 4 * rate as usize, 220.0, 0.5);
    let mut buf = vec![0.0_f32; 512 * 2];

    // 1. song_gain == 0.0 ("Song in osu!stable" routing): stretcher is completely skipped.
    let mut muted = Mixer::new(rate);
    muted.song = Some(song.clone());
    muted.speed = 1.5;
    muted.keep_pitch = true;
    muted.song_gain = 0.0;
    muted.playing = true;
    muted.set_sync_rate_ratio(1.01);
    for _ in 0..8 {
        muted.render(&mut buf, 2);
    }
    assert_eq!(muted.stretcher.prime_count(), 0, "stretcher must not run when song_gain == 0.0");
    assert!(buf.iter().all(|&s| s == 0.0), "muted song must output silence");

    // 2. Nominal speed == 1.0 with sync_rate_ratio == 1.0 bypasses stretcher (bit-exact);
    //    once Live Sync bends sync_rate_ratio off 1.0, stretcher primes ONCE and preserves
    //    pitch cleanly across 0.98..=1.02 and back to 1.0 without re-priming clicks.
    let mut unity = Mixer::new(rate);
    unity.song = Some(song.clone());
    unity.speed = 1.0;
    unity.keep_pitch = true;
    unity.song_gain = 1.0;
    unity.playing = true;
    unity.render(&mut buf, 2);
    assert_eq!(unity.stretcher.prime_count(), 0, "nominal 1.0x with ratio 1.0 must bypass stretcher");
    for ratio in [1.01, 1.02, 0.98, 1.0] {
        unity.set_sync_rate_ratio(ratio);
        for _ in 0..4 {
            unity.render(&mut buf, 2);
            assert!(buf.iter().all(|s| s.is_finite()));
        }
    }
    assert_eq!(unity.stretcher.prime_count(), 1, "Live Sync trim at 1.0x must prime stretcher once for pitch preservation without re-prime clicks");
    assert!(buf.iter().any(|&s| s.abs() > 0.1), "pitch-preserved Live Sync path must emit audible song");

    // 2b. Verify zero audible pitch drift on BOTH song bus (AllInDawsu) and hitsound/keysound
    //     cues under +/-2% Live Sync rate trim (440 Hz tone stays ~440 Hz, not +/-9 Hz shifted).
    let tone_440 = stereo_sine(rate, 2 * rate as usize, 440.0, 0.5);
    let zc_hz = |pcm: &[f32]| -> f64 {
        let left: Vec<f32> = pcm.as_chunks::<2>().0.iter().skip(2048).map(|f| f[0]).collect();
        let crossings = left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        crossings as f64 * (rate as f64) / left.len().max(1) as f64
    };
    let render_frames = rate as usize; // 1.0 second
    for ratio in [0.98_f64, 1.02_f64] {
        let mut m_song = Mixer::new(rate);
        m_song.song = Some(tone_440.clone());
        m_song.speed = 1.0;
        m_song.keep_pitch = true;
        m_song.playing = true;
        m_song.set_sync_rate_ratio(ratio);
        let mut out_song = vec![0.0_f32; render_frames * 2];
        for chunk in out_song.chunks_mut(512 * 2) {
            m_song.render(chunk, 2);
        }
        let hz_song = zc_hz(&out_song);
        assert!((hz_song - 440.0).abs() < 3.0, "song pitch drifted at sync_rate_ratio={ratio}: measured {hz_song:.2} Hz (expected ~440 Hz)");

        let mut m_cue = Mixer::new(rate);
        m_cue.cues = vec![crate::ScheduledSound { at_ms: 0.0, end_ms: None, clip: tone_440.clone(), gain: 0.8, strip_id: 0, shape: Default::default() }];
        m_cue.speed = 1.0;
        m_cue.playing = true;
        m_cue.set_sync_rate_ratio(ratio);
        let mut out_cue = vec![0.0_f32; render_frames * 2];
        for chunk in out_cue.chunks_mut(512 * 2) {
            m_cue.render(chunk, 2);
        }
        let hz_cue = zc_hz(&out_cue);
        assert!((hz_cue - 440.0).abs() < 1.5, "hitsound/keysound cue pitch drifted at sync_rate_ratio={ratio}: measured {hz_cue:.2} Hz (expected ~440 Hz)");
    }

    // 3. Nominal speed != 1.0 (both 1.5x and 2.0x) with keep_pitch = true: primes ONCE and
    //    tracks +-2% PLL trim smoothly without re-priming clicks or buffer overflow.
    for nominal in [1.5_f64, 2.0_f64] {
        let mut stretched = Mixer::new(rate);
        stretched.song = Some(song.clone());
        stretched.speed = nominal;
        stretched.keep_pitch = true;
        stretched.song_gain = 1.0;
        stretched.playing = true;
        stretched.seek(200.0);
        for ratio in [1.0, 1.01, 1.02, 0.99, 0.98, 1.01, 1.0] {
            stretched.set_sync_rate_ratio(ratio);
            for _ in 0..4 {
                stretched.render(&mut buf, 2);
                assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "nominal={nominal} ratio={ratio}");
            }
        }
        assert_eq!(stretched.stretcher.prime_count(), 1, "nominal={nominal}: PLL micro-rate trim must not trigger stretcher re-prime clicks");
        assert!(buf.iter().any(|&s| s.abs() > 0.05), "nominal={nominal}: expected audible stretched song");
    }
}
