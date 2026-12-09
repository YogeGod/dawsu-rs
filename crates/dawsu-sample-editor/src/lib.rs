//! Pure-Rust offline hitsound DSP engine for dawsu!'s built-in Sample Editor.

pub mod cleanup;
pub mod recipe;
pub mod resample;
pub mod waveform;

pub use cleanup::{OSU_SAFE_TRUE_PEAK_DB, RenderedSample, SampleMetrics, db_to_linear, linear_to_db, render_sample};
pub use recipe::{FadeCurve, NormalizeMode, SampleEditRecipe};
pub use resample::{MAX_DURATION_SECS, MAX_OUTPUT_SAMPLE_RATE, PreparedClip, SampleEditError, resample_kaiser_sinc, sanitize_and_prepare};
pub use waveform::{WaveformSummary, build_waveform_summary};

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_audio::{AudioClip, true_peak_4x_interleaved};

    fn sine_clip(freq_hz: f64, sr: u32, frames: usize, amp: f32, channels: usize) -> AudioClip {
        let mut samples = Vec::with_capacity(frames * channels);
        for f in 0..frames {
            let s = (2.0 * std::f64::consts::PI * freq_hz * f as f64 / sr as f64).sin() as f32 * amp;
            for _ in 0..channels {
                samples.push(s);
            }
        }
        AudioClip { samples, channels, sample_rate: sr }
    }

    #[test]
    fn downsamples_96khz_to_48khz_with_anti_aliasing() {
        // 36 kHz tone at 96 kHz is above 24 kHz Nyquist of 48 kHz and must be strongly attenuated.
        let high_tone = sine_clip(36_000.0, 96_000, 4800, 0.8, 1);
        let res = render_sample(&high_tone, &SampleEditRecipe { safety_limiter: false, ..Default::default() }).unwrap();
        assert_eq!(res.clip.sample_rate, 48_000);
        assert!(res.metrics.was_downsampled);
        // Measure steady-state interior (skipping the 32-frame FIR edge transient).
        let interior = &res.clip.samples[32..res.clip.samples.len() - 32];
        let peak = interior.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(peak < 0.01, "expected 36 kHz alias suppressed (< -38 dB), got peak={peak}");

        // 1 kHz tone at 96 kHz must pass cleanly at unity gain.
        let low_tone = sine_clip(1_000.0, 96_000, 4800, 0.5, 1);
        let res_low = render_sample(&low_tone, &SampleEditRecipe { safety_limiter: false, ..Default::default() }).unwrap();
        let low_peak = res_low.clip.samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!((low_peak - 0.5).abs() < 0.03, "expected 1 kHz passband near 0.5, got {low_peak}");
    }

    #[test]
    fn downmixes_six_channel_input_to_stereo_and_rejects_over_30s() {
        let surround = sine_clip(440.0, 48_000, 1000, 0.6, 6);
        let res = render_sample(&surround, &SampleEditRecipe::default()).unwrap();
        assert_eq!(res.clip.channels, 2);
        assert!(res.metrics.was_downmixed);
        assert!(res.clip.samples.iter().all(|s| s.is_finite()));

        let too_long = AudioClip { samples: vec![0.0; 48_000 * 31], channels: 1, sample_rate: 48_000 };
        let err = render_sample(&too_long, &SampleEditRecipe::default()).unwrap_err();
        assert!(matches!(err, SampleEditError::TooLong { .. }));
    }

    #[test]
    fn dc_remove_runs_before_fades_keeping_exact_zero_endpoints() {
        // Constant DC offset + sine. If DC ran after fades, endpoints would be non-zero!
        let mut clip = sine_clip(440.0, 48_000, 4800, 0.25, 2);
        for s in &mut clip.samples {
            *s += 0.4;
        }
        let recipe = SampleEditRecipe { dc_remove: true, fade_in_ms: 10.0, fade_out_ms: 10.0, zero_cross_snap: false, ..Default::default() };
        let res = render_sample(&clip, &recipe).unwrap();
        let len = res.clip.samples.len();
        assert_eq!(res.clip.samples[0], 0.0, "fade-in frame 0 L must be exact 0.0");
        assert_eq!(res.clip.samples[1], 0.0, "fade-in frame 0 R must be exact 0.0");
        assert_eq!(res.clip.samples[len - 2], 0.0, "fade-out last frame L must be exact 0.0");
        assert_eq!(res.clip.samples[len - 1], 0.0, "fade-out last frame R must be exact 0.0");
    }

    #[test]
    fn leading_silence_trim_aligns_impact_within_5ms_and_zero_cross_snaps() {
        let sr = 48_000u32;
        let mut samples = vec![0.0_f32; 4800]; // 100 ms silence
        // Followed by 100 ms of 440 Hz sine
        for f in 0..4800 {
            samples.push((2.0 * std::f64::consts::PI * 440.0 * f as f64 / sr as f64).sin() as f32 * 0.5);
        }
        let clip = AudioClip { samples, channels: 1, sample_rate: sr };
        let recipe = SampleEditRecipe { remove_leading_silence: true, zero_cross_snap: true, ..Default::default() };
        let res = render_sample(&clip, &recipe).unwrap();
        // First audible frame should now be well under 5 ms (240 frames).
        let first_audible = res.clip.samples.iter().position(|&s| s.abs() >= 0.01).unwrap();
        assert!(first_audible <= 240, "expected impact <= 5 ms, got frame {first_audible}");
        assert!(res.clip.samples[0].abs() < 0.05, "expected zero-cross snap near 0, got {}", res.clip.samples[0]);
    }

    #[test]
    fn reverse_is_exact_involution() {
        let clip = AudioClip { samples: vec![0.1, -0.1, 0.2, -0.2, 0.3, -0.3, 0.4, -0.4], channels: 2, sample_rate: 48_000 };
        let rev_recipe = SampleEditRecipe { reverse: true, zero_cross_snap: false, safety_limiter: false, ..Default::default() };
        let once = render_sample(&clip, &rev_recipe).unwrap();
        assert_eq!(once.clip.samples, vec![0.4, -0.4, 0.3, -0.3, 0.2, -0.2, 0.1, -0.1]);
        let twice = render_sample(&once.clip, &rev_recipe).unwrap();
        assert_eq!(twice.clip.samples, clip.samples);
    }

    #[test]
    fn peak_and_true_peak_normalize_and_safety_limiter_cap_ceiling() {
        let quiet = sine_clip(1_000.0, 48_000, 4800, 0.1, 2);

        let peak_res = render_sample(
            &quiet,
            &SampleEditRecipe { normalize_mode: NormalizeMode::Peak, normalize_target_db: -1.0, safety_limiter: false, ..Default::default() },
        )
        .unwrap();
        assert!((peak_res.metrics.sample_peak_db - (-1.0)).abs() < 0.15, "peak_db={}", peak_res.metrics.sample_peak_db);

        let tp_res = render_sample(
            &quiet,
            &SampleEditRecipe { normalize_mode: NormalizeMode::TruePeakOsuSafe, normalize_target_db: -0.3, safety_limiter: true, ..Default::default() },
        )
        .unwrap();
        assert!(tp_res.metrics.true_peak_dbtp <= -0.29, "tp_db={}", tp_res.metrics.true_peak_dbtp);

        // Hot +24 dB boost must still be safely capped <= -0.3 dBTP by the safety limiter.
        let hot = render_sample(&quiet, &SampleEditRecipe { gain_db: 24.0, safety_limiter: true, ..Default::default() }).unwrap();
        let tp = true_peak_4x_interleaved(&hot.clip.samples, 2, 0, hot.clip.samples.len() / 2);
        assert!(tp <= db_to_linear(-0.29), "expected limited true peak <= -0.3 dBTP, got {tp}");
    }

    #[test]
    fn sanitizes_nan_and_inf_and_builds_waveform_summary() {
        let clip = AudioClip { samples: vec![0.0, f32::NAN, 0.5, f32::INFINITY, -0.5, f32::NEG_INFINITY, 0.25, -0.25], channels: 2, sample_rate: 48_000 };
        let res = render_sample(&clip, &SampleEditRecipe::default()).unwrap();
        assert!(res.clip.samples.iter().all(|s| s.is_finite()));
        let wf = build_waveform_summary(&res.clip, 0.0, 1.0, 4);
        assert_eq!(wf.columns.len(), 4);
    }
}
