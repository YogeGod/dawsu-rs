use super::*;
use crate::bounce_plan::vst3_pack::PackFile;

fn make_file(name: &str, layers: Vec<PackLayer>, recipe: SampleEditRecipe) -> PackFile {
    PackFile {
        file_name: name.into(),
        slot_key: format!("BeatmapFile|{name}"),
        names: (0..layers.len()).map(|i| format!("Inst {i}")).collect(),
        layers,
        recipe,
        piece: None,
    }
}

fn layer(note: u8, gain_db: f32) -> PackLayer {
    PackLayer { channel: 9, note, velocity: 100, gain_db }
}

fn constant_stereo(frames: usize, amp: f32) -> Vec<f32> {
    vec![amp; frames * 2]
}

#[test]
fn per_sample_then_gain_minus_6_db_is_half_peak_of_0_db() {
    let rate = RATE;
    let recipe = SampleEditRecipe::default();
    let f_zero = make_file("kick.wav", vec![layer(36, 0.0)], recipe.clone());
    let f_minus6 = make_file("snare.wav", vec![layer(38, -6.0206)], recipe.clone());
    let raw = vec![vec![tone(200, 0.2)], vec![tone(200, 0.2)]];
    let export = PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 };

    let shaped = shape_pack_clips(&[f_zero, f_minus6], &raw, rate, export).unwrap();
    assert!(shaped.silent_indices.is_empty());
    let p0 = clip_peak(&shaped.clips[0]);
    let p1 = clip_peak(&shaped.clips[1]);
    let target = db_to_linear(-1.0);
    assert!((p0 - target).abs() < 1e-4, "0 dB should hit target ceiling {target}, got {p0}");
    assert!((p1 - target * 0.5).abs() < 1e-3, "-6 dB should be half the peak of 0 dB ({} vs {})", p1, target * 0.5);
}

#[test]
fn per_sample_then_gain_positive_boost_clamps_safely_at_unity() {
    let rate = 1_000;
    let recipe = SampleEditRecipe::default();
    let f = make_file("kick.wav", vec![layer(36, 6.0)], recipe.clone());
    let raw = vec![vec![constant_stereo(200, 0.25)]];
    let export = PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 };

    let shaped = shape_pack_clips(&[f], &raw, rate, export).unwrap();
    assert!(shaped.clips[0].iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(s)));
    assert!(clip_peak(&shaped.clips[0]) <= db_to_linear(-0.3) + 1e-4, "+6 dB from -1 dBFS meets the safety limiter, as in the preview");
}

#[test]
fn layered_files_respect_per_instrument_gain_across_all_normalize_modes() {
    let rate = 1_000;
    let recipe = SampleEditRecipe::default();
    // Non-overlapping impulses so we can read each layer's exact peak after mixing:
    // Layer 0 active in frames 0..50 at 0.4; Layer 1 active in frames 50..100 at 0.4.
    let mut l0 = vec![0.0f32; 100 * 2];
    let mut l1 = vec![0.0f32; 100 * 2];
    l0[..50 * 2].fill(0.4);
    l1[50 * 2..].fill(0.4);
    // Layer 0 at -3 dB, Layer 1 at -9.0206 dB (6.0206 dB quieter -> exact 0.5 ratio).
    let file = make_file("drum-hitnormal.wav", vec![layer(36, -3.0), layer(35, -9.0206)], recipe.clone());

    for mode in PackNormalizeMode::ALL {
        let export = PackExportSettings { normalize_mode: mode, target_peak_dbfs: -1.0 };
        let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![l0.clone(), l1.clone()]], rate, export).unwrap();
        assert!(shaped.silent_indices.is_empty(), "mode {mode:?} should not be silent");
        let clip = &shaped.clips[0];
        let p_layer0 = clip_peak(&clip[..50 * 2]);
        let p_layer1 = clip_peak(&clip[50 * 2..]);
        assert!(((p_layer1 / p_layer0) - 0.5).abs() < 1e-3, "mode {mode:?}: layer 1 should be 6 dB below layer 0 ({p_layer1} / {p_layer0})");
        if mode == PackNormalizeMode::PerSampleThenGain {
            let want = db_to_linear(-4.0); // target -1.0 dBFS + max_layer_gain -3.0 dB
            assert!((p_layer0 - want).abs() < 1e-3, "PerSampleThenGain max layer peak should land at -4 dBFS ({want}), got {p_layer0}");
        }
    }
}

#[test]
fn whole_kit_preserves_relative_loudness_and_gain_tweaks_across_files() {
    let rate = 1_000;
    let recipe = SampleEditRecipe::default();
    // File 0 natural peak 0.8 at 0 dB -> 0.8
    // File 1 natural peak 0.4 at 0 dB -> 0.4 (half of File 0)
    // File 2 natural peak 0.4 at +6.0206 dB -> ~0.8 (matches File 0 after per-instrument gain!)
    let files = vec![
        make_file("kick.wav", vec![layer(36, 0.0)], recipe.clone()),
        make_file("hat.wav", vec![layer(42, 0.0)], recipe.clone()),
        make_file("snare.wav", vec![layer(38, 6.0206)], recipe.clone()),
    ];
    let raw = vec![vec![constant_stereo(100, 0.8)], vec![constant_stereo(100, 0.4)], vec![constant_stereo(100, 0.4)]];
    let export = PackExportSettings { normalize_mode: PackNormalizeMode::WholeKit, target_peak_dbfs: -1.0 };

    let shaped = shape_pack_clips(&files, &raw, rate, export).unwrap();
    assert!(shaped.silent_indices.is_empty());
    let p_kick = clip_peak(&shaped.clips[0]);
    let p_hat = clip_peak(&shaped.clips[1]);
    let p_snare = clip_peak(&shaped.clips[2]);
    let target = db_to_linear(-1.0);
    assert!((p_kick - target).abs() < 1e-3, "loudest file hits target ceiling");
    assert!(((p_hat / p_kick) - 0.5).abs() < 1e-3, "natural relative loudness preserved");
    assert!((p_snare - p_kick).abs() < 1e-3, "per-instrument +6 dB gain lifts snare to match kick");
}

const RATE: u32 = 44_100;

fn tone(ms: usize, amp: f32) -> Vec<f32> {
    (0..RATE as usize * ms / 1000).flat_map(|i| [amp * (i as f32 * 0.06).sin(); 2]).collect()
}

fn off() -> PackExportSettings {
    PackExportSettings { normalize_mode: PackNormalizeMode::Off, ..Default::default() }
}

#[test]
fn an_edited_file_exports_what_the_sample_editor_plays() {
    let mut recipe = SampleEditRecipe { comp_enabled: true, fade_in_ms: 12.0, trim_start_ms: 20.0, ..Default::default() };
    recipe.eq_bands[0].gain_db = -6.0;
    let file = make_file("kit.wav", vec![layer(36, 0.0)], recipe.clone());
    let raw = vec![tone(400, 0.7)];
    // Without edits and boosted into the limiter, too.
    let loud = make_file("loud.wav", vec![layer(36, 9.0)], SampleEditRecipe::default());
    for (file, export) in [(&file, off()), (&file, PackExportSettings::default()), (&loud, PackExportSettings::default())] {
        let samples = pack_source(file, &raw, RATE, export, None).pcm_stereo;
        let clip = dawsu_audio::AudioClip { samples: samples.clone(), channels: 2, sample_rate: RATE };
        let heard = dawsu_sample_editor::render_sample(&clip, &file.recipe).unwrap();
        let exported = shape_pack_clips(std::slice::from_ref(file), std::slice::from_ref(&raw), RATE, export).unwrap();
        assert!(exported.clips[0] == heard.clip.samples && exported.clips[0] != samples);
    }
}

#[test]
fn per_sample_brings_the_sound_to_the_target_peak_and_the_editor_gain_counts_from_there() {
    let peak = |gain_db: f32| {
        let file = make_file("kick.wav", vec![layer(36, 0.0)], SampleEditRecipe { gain_db, ..Default::default() });
        clip_peak(&shape_pack_clips(&[file], &[vec![tone(400, 0.05)]], RATE, PackExportSettings::default()).unwrap().clips[0])
    };
    assert!((peak(0.0) - db_to_linear(-1.0)).abs() < 1e-3, "{}", peak(0.0));
    assert!((peak(-6.0) - db_to_linear(-7.0)).abs() < 2e-3, "{}", peak(-6.0));
}

#[test]
fn the_sounds_of_one_drum_keep_their_loudness_against_each_other() {
    let of = |piece: Option<&str>, name: &str, gain_db: f32| PackFile {
        piece: piece.map(Into::into),
        ..make_file(name, vec![layer(38, gain_db)], SampleEditRecipe::default())
    };
    let peaks = |files: &[PackFile]| -> Vec<f32> {
        let raw = [vec![tone(400, 0.8)], vec![tone(400, 0.2)], vec![tone(400, 0.1)]];
        shape_pack_clips(files, &raw[..files.len()], RATE, PackExportSettings::default()).unwrap().clips.iter().map(|c| clip_peak(c)).collect()
    };
    let target = db_to_linear(-1.0);
    let near = |a: f32, b: f32| assert!((a - b).abs() < 2e-3, "{a} is not {b}");
    let snare = peaks(&[of(Some("Snare"), "hit.wav", 0.0), of(Some("Snare"), "ghost.wav", 0.0), of(None, "kick.wav", 0.0)]);
    near(snare[0], target);
    near(snare[1], target / 4.0);
    near(snare[2], target);
    // Turning the main hit down leaves the ghost note alone.
    let turned = peaks(&[of(Some("Snare"), "hit.wav", -6.0206), of(Some("Snare"), "ghost.wav", 0.0)]);
    near(turned[0], target / 2.0);
    near(turned[1], target / 4.0);
    let apart = peaks(&[of(Some("Snare"), "hit.wav", 0.0), of(Some("Ride"), "bell.wav", 0.0)]);
    near(apart[1], target);
}

#[test]
fn a_trim_made_for_a_long_sound_never_silences_a_short_one() {
    let hat = |start: f32, end: Option<f32>| {
        let recipe = SampleEditRecipe { trim_start_ms: start, trim_end_ms: end, ..Default::default() };
        let file = make_file("hat.wav", vec![layer(42, 0.0)], recipe);
        let shaped = shape_pack_clips(&[file], &[vec![tone(120, 0.5)]], RATE, off()).unwrap();
        assert!(shaped.silent_indices.is_empty());
        shaped.clips[0].len() / 2 * 1000 / RATE as usize
    };
    assert!((119..=120).contains(&hat(500.0, None)), "a start past its end is left out");
    assert!((119..=120).contains(&hat(0.0, Some(2_000.0))));
    assert!((44..=56).contains(&hat(80.0, Some(50.0))));
    assert!((95..=105).contains(&hat(20.0, None)), "a trim that fits is kept");
    // The length counts without the silence the instrument plays before the hit.
    let mut late = vec![0.0; RATE as usize / 1000 * 60 * 2];
    late.extend(tone(80, 0.5));
    let file = make_file("hat.wav", vec![layer(42, 0.0)], SampleEditRecipe { trim_start_ms: 100.0, ..Default::default() });
    let clip = &shape_pack_clips(&[file], &[vec![late]], RATE, off()).unwrap().clips[0];
    assert!((79..=80).contains(&(clip.len() / 2 * 1000 / RATE as usize)), "{}", clip.len());
}

#[test]
fn a_cymbal_that_rings_for_nine_seconds_is_kept_whole() {
    let file = make_file("crash.wav", vec![layer(49, 0.0)], SampleEditRecipe::default());
    let source = pack_source(&file, &[constant_stereo(9_000, 0.5)], 1_000, off(), None);
    assert!(!source.cut);
    assert_eq!(source.pcm_stereo.len(), 9_000 * 2);
    assert!((source.pcm_stereo[8_985 * 2] - 0.5).abs() < 1e-6, "only the 10 ms end fade");
}

#[test]
fn a_sound_still_ringing_at_the_render_limit_is_reported_and_fades_out_gently() {
    let file = make_file("crash.wav", vec![layer(49, 0.0)], SampleEditRecipe::default());
    // Soft raw render: the tail is under -60 dBFS but only 40 dB below the hit, so it is heard once normalized.
    let mut soft = constant_stereo(10_000, 0.0005);
    soft[..20].fill(0.05);
    assert!(pack_source(&file, &[soft], 1_000, off(), None).cut);
    let clip = pack_source(&file, &[constant_stereo(10_000, 0.5)], 1_000, off(), None);
    assert!(clip.cut);
    assert!((clip.pcm_stereo[9_740 * 2] - 0.5).abs() < 1e-6, "untouched before the fade");
    assert!((clip.pcm_stereo[9_875 * 2] - 0.25).abs() < 0.01, "halfway down a 250 ms fade");
    // Trimming the end shorter is the mapper's choice, so nothing is reported.
    let raw = vec![vec![tone(10_000, 0.5)]];
    let mut file = file;
    assert_eq!(shape_pack_clips(std::slice::from_ref(&file), &raw, RATE, off()).unwrap().cut_indices, [0]);
    file.recipe.trim_end_ms = Some(800.0);
    assert!(shape_pack_clips(&[file], &raw, RATE, off()).unwrap().cut_indices.is_empty());
}

#[test]
fn a_full_length_render_with_an_inaudible_end_is_not_reported() {
    // A loud kick layered with a quiet cymbal that is inaudible next to it after 10 s.
    let kick = constant_stereo(400, 0.9);
    let mut cymbal = constant_stereo(10_000, 0.0002);
    cymbal[..200].fill(0.05);
    let file = make_file("kick.wav", vec![layer(36, 0.0), layer(49, 0.0)], SampleEditRecipe::default());
    for mode in PackNormalizeMode::ALL {
        let export = PackExportSettings { normalize_mode: mode, ..Default::default() };
        let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![kick.clone(), cymbal.clone()]], 1_000, export).unwrap();
        assert!(shaped.cut_indices.is_empty(), "{mode:?}");
    }
    let mut silence_after = constant_stereo(10_000, 0.0);
    silence_after[..5_000 * 2].fill(0.5);
    assert!(!pack_source(&file, &[silence_after], 1_000, off(), None).cut);
}

#[test]
fn a_group_edit_copies_only_the_changed_control_and_keeps_the_balance() {
    let old = SampleEditRecipe { fade_in_ms: 3.0, gain_db: 1.0, ..Default::default() };
    let mut new = SampleEditRecipe { fade_out_ms: 40.0, gain_db: -2.0, trim_end_ms: Some(500.0), ..old.clone() };
    new.eq_bands[2].gain_db = 4.0;
    let mut other = SampleEditRecipe { reverse: true, gain_db: -5.0, ..Default::default() };
    other.eq_bands[0].gain_db = 6.0;
    let merged = apply_recipe_change(&other, &old, &new);
    let mut want = SampleEditRecipe { reverse: true, gain_db: -8.0, fade_out_ms: 40.0, trim_end_ms: Some(500.0), ..Default::default() };
    want.eq_bands[0].gain_db = 6.0;
    want.eq_bands[2].gain_db = 4.0;
    assert_eq!(merged, want);
    assert_eq!(apply_recipe_change(&other, &new, &new), other, "no change, no edit");
    let broken = SampleEditRecipe { fade_in_ms: f32::NAN, gain_db: f32::NAN, ..new.clone() };
    let merged = apply_recipe_change(&other, &old, &broken);
    assert_eq!((merged.fade_out_ms, merged.gain_db), (40.0, -6.0), "one broken value does not drop the rest");
}

#[test]
fn non_finite_inputs_are_sanitized_to_zero_before_and_after_dsp() {
    let rate = 1_000;
    let recipe = SampleEditRecipe::default();
    let file = make_file("kick.wav", vec![layer(36, f32::NAN)], recipe.clone());
    let mut raw_clip = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0];
    raw_clip.extend(constant_stereo(60, 0.5));
    raw_clip.push(f32::NAN); // odd trailing sample too

    for mode in PackNormalizeMode::ALL {
        let export = PackExportSettings { normalize_mode: mode, target_peak_dbfs: f32::NAN };
        let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![raw_clip.clone()]], rate, export).unwrap();
        assert!(shaped.silent_indices.is_empty(), "valid frames survive sanitization in {mode:?}");
        assert!(shaped.clips[0].len().is_multiple_of(2));
        assert!(shaped.clips[0].iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(s)), "all samples finite & clamped in {mode:?}");
    }
}
