use super::*;
use crate::tests::standard as osu_lane;

#[test]
fn uniform_batch_normalize_preserves_velocity_dynamics_and_flags_silence() {
    let mut clips = vec![
        vec![0.1, -0.1, 0.05, -0.05], // ghost note (half loudness)
        vec![0.2, -0.2, 0.1, -0.1],   // hard hit
        vec![0.0, 0.0, 0.0, 0.0],     // silent render
    ];
    let report = uniform_batch_normalize(&mut clips, -1.0);
    assert_eq!(report.silent_clip_indices, vec![2]);
    let ghost_peak = clips[0].iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    let hard_peak = clips[1].iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    let expected_hard = 10.0f32.powf(-1.0 / 20.0);
    assert!((hard_peak - expected_hard).abs() < 1e-4);
    assert!(((ghost_peak / hard_peak) - 0.5).abs() < 1e-4);
}

#[test]
fn vorbis_ogg_encodes_valid_ogg_header_and_budget_thresholds() {
    let samples = vec![0.25f32; 4800 * 2];
    let ogg = encode_vorbis_ogg(&samples, 48_000).unwrap();
    assert!(ogg.starts_with(b"OggS"));
    let safe = calculate_osz_budget(4 * 1024 * 1024, 1024 * 1024);
    assert_eq!(safe.status, BudgetStatus::Safe);
    let over = calculate_osz_budget(9 * 1024 * 1024, 2 * 1024 * 1024);
    assert_eq!(over.status, BudgetStatus::OverLimit);
}

#[test]
fn guards_non_finite_samples_and_empty_ogg() {
    let mut clips = vec![vec![f32::NAN, f32::INFINITY, 0.25, -0.25]];
    let report = uniform_batch_normalize(&mut clips, -1.0);
    assert!(report.applied_gain_linear.is_finite() && report.applied_gain_linear > 1.0);
    assert!(clips[0].iter().all(|s| s.is_finite()));

    assert!(encode_vorbis_ogg(&[], 48_000).is_err());
    assert!(encode_vorbis_ogg(&[0.1; 1000], 4_000).is_err());
}

fn hit(pitch: u8, volume: u8, name: &str) -> crate::vst3::Vst3DrumHit {
    crate::vst3::Vst3DrumHit { time_ms: 0.0, pitch, volume, name: name.into() }
}

#[test]
fn tiered_strikes_group_by_strength_without_changing_hit_volume() {
    use crate::vst3::VelocityExportMode;
    use dawsu_foundation::{Hitsound, SampleSet};
    let hits = [hit(38, 20, "Snare"), hit(38, 90, "Snare"), hit(38, 20, "Snare")];
    let lane = osu_lane(SampleSet::Drum, Hitsound::Clap, 1);
    let lanes = vec![lane; 3];
    let strengths = [68, 69, 115].map(|velocity| dawsu_hitsounding::model::DrumStrike { velocity, row_id: Some("snare".into()) });
    let strikes = strengths.each_ref().map(Some);
    let plan = |mode| plan_osu_named_drum_export(&hits, &lanes, &strikes, mode, &mut Default::default(), &Default::default()).unwrap().0;
    assert_eq!(plan(VelocityExportMode::ExactPerVolume).jobs.len(), 3);
    let grouped = plan(VelocityExportMode::Tiered { max_interval: 20 });
    assert_eq!(grouped.jobs.len(), 2);
    assert_eq!(grouped.assignments.iter().map(|a| (a.midi_velocity, a.original_volume)).collect::<Vec<_>>(), [(69, 20), (69, 90), (115, 20)]);
}

#[test]
fn osu_lane_rows_are_bounced_into_files_named_after_their_hitsound() {
    use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
    use std::collections::{BTreeSet, HashSet};
    let kick = osu_lane(SampleSet::Drum, Hitsound::Normal, 0);
    let snare = osu_lane(SampleSet::Soft, Hitsound::Clap, 0);
    let tom = osu_lane(SampleSet::Normal, Hitsound::Whistle, 4);
    let virtual_lane = SampleIdentity::File("vst-drum-042-hat.wav".into());
    // Kick in two velocity layers; the snare and a second row share MIDI pitch 38.
    let hits = [hit(36, 30, "Kick"), hit(36, 90, "Kick"), hit(38, 70, "Snare"), hit(38, 70, "Tom"), hit(42, 50, "Hat")];
    let lanes = [kick.clone(), kick.clone(), snare.clone(), tom.clone(), virtual_lane.clone()];
    let mut taken: BTreeSet<String> = ["drum-hitnormal2.wav".to_string()].into();
    // Notes already on normal-hitwhistle5 (no file yet) keep that index for themselves.
    let occupied: HashSet<SampleIdentity> = lanes.iter().cloned().chain([osu_lane(SampleSet::Normal, Hitsound::Whistle, 5)]).collect();
    let mode = crate::vst3::VelocityExportMode::Tiered { max_interval: 20 };
    let (plan, names) = plan_osu_named_drum_export(&hits, &lanes, &[], mode, &mut taken, &occupied).unwrap();

    let files: Vec<&str> = plan.assignments.iter().map(|a| a.filename.as_str()).collect();
    assert_eq!(files, ["drum-hitnormal.wav", "drum-hitnormal3.wav", "soft-hitclap.wav", "normal-hitwhistle4.wav", "vst-hat-v50.wav"]);
    assert_eq!(plan.assignments.iter().map(|a| a.hit_index).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    for a in &plan.assignments {
        assert_eq!(plan.jobs[a.job_index].filename, a.filename);
    }
    assert_eq!(plan.jobs.len(), 5, "rows sharing a pitch still get one file each");
    let second_layer = names.iter().find(|n| n.filename == "drum-hitnormal3.wav").unwrap();
    assert_eq!(second_layer.lane, "drum-hitnormal");
    assert_eq!(second_layer.skipped, ["drum-hitnormal2.wav"]);
    assert_eq!((second_layer.min_volume, second_layer.max_volume), (90, 90));
    assert!(taken.contains("drum-hitnormal.wav") && taken.contains("drum-hitnormal3.wav"));

    // A second layer for the tom on index 4 skips the index 5 notes already use.
    let hits = [hit(45, 20, "Tom"), hit(45, 90, "Tom")];
    let lanes = [tom.clone(), tom.clone()];
    let (plan, names) = plan_osu_named_drum_export(&hits, &lanes, &[], mode, &mut BTreeSet::new(), &occupied).unwrap();
    assert_eq!(plan.jobs.iter().map(|j| j.filename.as_str()).collect::<Vec<_>>(), ["normal-hitwhistle4.wav", "normal-hitwhistle6.wav"]);
    assert_eq!(names[1].skipped, ["normal-hitwhistle5.wav"]);
    assert_eq!(drum_bounce_layer_summary(&plan), "normal-hitwhistle4.wav (volume 20), normal-hitwhistle6.wav (volume 90)");
}
