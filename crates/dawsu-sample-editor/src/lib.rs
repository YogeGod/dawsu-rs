//! Pure-Rust offline hitsound DSP engine for dawsu!'s built-in Sample Editor.

pub mod cleanup;
pub mod dynamics;
pub mod eq;
pub mod layer;
pub mod pitch_time;
pub mod recipe;
pub mod resample;
pub mod waveform;

pub use cleanup::{
    OSU_SAFE_TRUE_PEAK_DB, PreFxSample, RenderedSample, SampleMetrics, db_to_linear, finalize_post_fx, linear_to_db, render_pre_fx, render_sample,
    render_sample_with_layer,
};
pub use dynamics::CompressorMetrics;
pub use eq::evaluate_eq_response_db;
pub use layer::LayerBlendResult;
pub use pitch_time::MAX_STRETCHED_DURATION_SECS;
pub use recipe::{EqBand, EqBandKind, FadeCurve, FilterSlope, LayerBRecipe, NormalizeMode, SampleEditRecipe, default_eq_bands};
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
        let exact = render_sample(&clip, &SampleEditRecipe { zero_cross_snap: false, ..recipe.clone() }).unwrap();
        assert_eq!(exact.metrics.trim_start_frame, 4_801, "no margin: the sine's first frame is 0");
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

    #[test]
    fn parametric_eq_and_pre_filters_shape_spectrum_match_curve_and_stay_finite() {
        let low = sine_clip(100.0, 48_000, 9600, 0.5, 2);
        let high = sine_clip(8_000.0, 48_000, 9600, 0.5, 2);
        let mid = sine_clip(1_200.0, 48_000, 9600, 0.5, 2);

        let rms_interior = |clip: &AudioClip| -> f32 {
            let slice = &clip.samples[1024..clip.samples.len() - 1024];
            (slice.iter().map(|&s| s * s).sum::<f32>() / slice.len() as f32).sqrt()
        };

        // PRE High-Pass 12 dB & 24 dB @ 1000 Hz strongly cut 100 Hz while passing 8 kHz.
        let hp12 =
            SampleEditRecipe { pre_hp_enabled: true, pre_hp_freq_hz: 1_000.0, pre_hp_slope: FilterSlope::Slope12, safety_limiter: false, ..Default::default() };
        let hp24 = SampleEditRecipe { pre_hp_slope: FilterSlope::Slope24, ..hp12.clone() };
        let hp12_low = render_sample(&low, &hp12).unwrap();
        let hp24_low = render_sample(&low, &hp24).unwrap();
        let hp12_high = render_sample(&high, &hp12).unwrap();
        assert!(rms_interior(&hp12_low.clip) < rms_interior(&low) * 0.1, "HP12 must attenuate 100 Hz");
        assert!(rms_interior(&hp24_low.clip) < rms_interior(&hp12_low.clip) * 0.25, "HP24 must attenuate more steeply than HP12");
        assert!(rms_interior(&hp12_high.clip) > rms_interior(&high) * 0.9, "HP must pass 8 kHz");

        // PRE Low-Pass @ 1000 Hz strongly cuts 8 kHz while passing 100 Hz.
        let lp = SampleEditRecipe { pre_lp_enabled: true, pre_lp_freq_hz: 1_000.0, safety_limiter: false, ..Default::default() };
        let lp_low = render_sample(&low, &lp).unwrap();
        let lp_high = render_sample(&high, &lp).unwrap();
        assert!(rms_interior(&lp_high.clip) < rms_interior(&high) * 0.1, "LP must attenuate 8 kHz");
        assert!(rms_interior(&lp_low.clip) > rms_interior(&low) * 0.9, "LP must pass 100 Hz");

        // 4-band Parametric EQ: boost mid Peak @ 1.2 kHz (+6 dB), cut HighShelf @ 8 kHz (-6 dB), verify curve parity.
        let mut bands = default_eq_bands();
        bands[1] = EqBand { enabled: true, kind: EqBandKind::Peak, freq_hz: 1_200.0, gain_db: 6.0, q: 1.0 };
        bands[3] = EqBand { enabled: true, kind: EqBandKind::HighShelf, freq_hz: 8_000.0, gain_db: -6.0, q: 0.707 };
        let eq = SampleEditRecipe { eq_bands: bands, safety_limiter: false, ..Default::default() };
        let eq_mid = render_sample(&mid, &eq).unwrap();
        let eq_high = render_sample(&high, &eq).unwrap();
        let measured_mid_db = 20.0 * (rms_interior(&eq_mid.clip) / rms_interior(&mid)).log10();
        let curve = evaluate_eq_response_db(&eq, 48_000, &[1_200.0, 8_000.0]);
        assert!((measured_mid_db - curve[0]).abs() < 0.5, "measured={measured_mid_db} vs curve={}", curve[0]);
        assert!(rms_interior(&eq_high.clip) < rms_interior(&high) * 0.75, "HighShelf -6 dB should cut 8 kHz");

        // Notch band at exact center frequency must strongly attenuate and evaluate_eq_response_db must stay finite.
        let mut notch_bands = default_eq_bands();
        notch_bands[1] = EqBand { enabled: true, kind: EqBandKind::Notch, freq_hz: 1_200.0, gain_db: 0.0, q: 4.0 };
        let notch_recipe = SampleEditRecipe { eq_bands: notch_bands, safety_limiter: false, ..Default::default() };
        let notched = render_sample(&mid, &notch_recipe).unwrap();
        assert!(rms_interior(&notched.clip) < rms_interior(&mid) * 0.05, "Notch must strongly cut center freq");
        let notch_db = evaluate_eq_response_db(&notch_recipe, 48_000, &[1_200.0]);
        assert!(notch_db[0].is_finite() && notch_db[0] < -40.0, "Notch curve must be finite, got {}", notch_db[0]);

        // Extreme Q/gain combinations & degenerate sample rate must stay finite without panicking.
        let extreme_bands = [
            EqBand { enabled: true, kind: EqBandKind::LowShelf, freq_hz: 20.0, gain_db: 24.0, q: 16.0 },
            EqBand { enabled: true, kind: EqBandKind::Peak, freq_hz: 1_000.0, gain_db: -24.0, q: 0.1 },
            EqBand { enabled: true, kind: EqBandKind::HighShelf, freq_hz: 20_000.0, gain_db: 24.0, q: 16.0 },
            EqBand { enabled: true, kind: EqBandKind::HighPass, freq_hz: 20.0, gain_db: 0.0, q: 0.1 },
        ];
        let extreme = SampleEditRecipe { eq_bands: extreme_bands, safety_limiter: true, ..Default::default() };
        let res_extreme = render_sample(&mid, &extreme).unwrap();
        assert!(res_extreme.clip.samples.iter().all(|s| s.is_finite()));
        let low_sr_curve = evaluate_eq_response_db(&extreme, 1, &[100.0, 1_000.0]);
        assert!(low_sr_curve.iter().all(|v| v.is_finite()));

        // Exact 0.0 fade endpoints after EQ + Compressor AND bit-identical pre/post split.
        let mut combo_bands = default_eq_bands();
        combo_bands[0].gain_db = 6.0;
        let combo = SampleEditRecipe {
            eq_bands: combo_bands,
            comp_enabled: true,
            comp_threshold_db: -18.0,
            comp_ratio: 4.0,
            fade_in_ms: 10.0,
            fade_out_ms: 10.0,
            zero_cross_snap: false,
            ..Default::default()
        };
        let whole = render_sample_with_layer(&mid, None, &combo).unwrap();
        let split = finalize_post_fx(render_pre_fx(&mid, None, &combo).unwrap(), None, &combo);
        assert_eq!(whole.clip.samples, split.clip.samples, "pre+post split must be bit-identical");
        assert_eq!(whole.clip.samples[0], 0.0);
        assert_eq!(*whole.clip.samples.last().unwrap(), 0.0);
    }

    #[test]
    fn phase_d2_transient_shaper_and_compressor_shape_dynamics_and_report_gr() {
        let sr = 48_000u32;
        let frames = 6000usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for f in 0..frames {
            let env = if f < 240 { 0.8 } else { 0.25 * (-(f as f32 - 240.0) / 2400.0).exp() };
            let v = (2.0 * std::f32::consts::PI * 300.0 * f as f32 / sr as f32).sin() * env;
            samples.push(v);
            samples.push(v);
        }
        let hit = AudioClip { samples, channels: 2, sample_rate: sr };

        let boost = render_sample(&hit, &SampleEditRecipe { transient_attack: 0.8, safety_limiter: false, ..Default::default() }).unwrap();
        let cut = render_sample(&hit, &SampleEditRecipe { transient_attack: -0.8, safety_limiter: false, ..Default::default() }).unwrap();
        let early_peak = |c: &AudioClip| c.samples[..480].iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(early_peak(&boost.clip) > early_peak(&cut.clip) * 1.15, "attack boost must exceed attack cut");

        let comp = render_sample(
            &hit,
            &SampleEditRecipe {
                comp_enabled: true,
                comp_threshold_db: -18.0,
                comp_ratio: 6.0,
                comp_attack_ms: 1.0,
                comp_release_ms: 50.0,
                safety_limiter: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(comp.metrics.comp_peak_gr_db > 2.0, "expected > 2 dB GR, got {}", comp.metrics.comp_peak_gr_db);
        assert!(comp.metrics.sample_peak_db < linear_to_db(0.8) - 1.0);
        let dry = render_sample(&hit, &SampleEditRecipe { safety_limiter: false, ..Default::default() }).unwrap();
        assert_eq!(dry.metrics.comp_peak_gr_db, 0.0);
    }

    #[test]
    fn phase_d3_layer_b_resamples_offsets_inverts_mutes_and_keeps_zero_fade_endpoints() {
        let layer_a = sine_clip(440.0, 44_100, 4410, 0.4, 2);
        let layer_b_diff_sr = sine_clip(880.0, 48_000, 4800, 0.4, 1);

        let recipe_pos = SampleEditRecipe {
            layer_b: LayerBRecipe { offset_ms: 50.0, ..Default::default() },
            fade_in_ms: 5.0,
            fade_out_ms: 5.0,
            safety_limiter: false,
            ..Default::default()
        };
        let pos = render_sample_with_layer(&layer_a, Some(&layer_b_diff_sr), &recipe_pos).unwrap();
        assert_eq!(pos.clip.sample_rate, 44_100);
        assert_eq!(pos.clip.channels, 2);
        assert!((pos.metrics.duration_ms - 150.0).abs() < 2.0, "got {} ms", pos.metrics.duration_ms);
        assert!(pos.layer_b_aligned.is_some());
        assert_eq!(pos.clip.samples[0], 0.0, "fade-in start must be exact 0.0");
        assert_eq!(*pos.clip.samples.last().unwrap(), 0.0, "fade-out end must be exact 0.0");

        let recipe_neg = SampleEditRecipe { layer_b: LayerBRecipe { offset_ms: -50.0, ..Default::default() }, safety_limiter: false, ..Default::default() };
        let neg = render_sample_with_layer(&layer_a, Some(&layer_b_diff_sr), &recipe_neg).unwrap();
        assert!((neg.metrics.duration_ms - 150.0).abs() < 2.0, "got {} ms", neg.metrics.duration_ms);

        let cancel_recipe =
            SampleEditRecipe { layer_b: LayerBRecipe { invert_polarity: true, ..Default::default() }, safety_limiter: false, ..Default::default() };
        let cancelled = render_sample_with_layer(&layer_a, Some(&layer_a), &cancel_recipe).unwrap();
        assert!(cancelled.metrics.is_silent, "inverted identical layer should cancel to silence, peak_db={}", cancelled.metrics.sample_peak_db);

        let solo_b = render_sample_with_layer(
            &layer_a,
            Some(&layer_b_diff_sr),
            &SampleEditRecipe { layer_b: LayerBRecipe { solo: true, ..Default::default() }, safety_limiter: false, ..Default::default() },
        )
        .unwrap();
        assert!(!solo_b.metrics.is_silent);
        let mute_both = render_sample_with_layer(
            &layer_a,
            Some(&layer_b_diff_sr),
            &SampleEditRecipe { layer_b: LayerBRecipe { mute: true, layer_a_mute: true, ..Default::default() }, safety_limiter: false, ..Default::default() },
        )
        .unwrap();
        assert!(mute_both.metrics.is_silent);
    }
}
