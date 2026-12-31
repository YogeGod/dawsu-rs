use super::*;

#[test]
fn tiered_drum_export_groups_nearby_volumes_with_weighted_average() {
    let volumes = [25_u8, 30, 35, 70, 75, 95, 100];
    let hits: Vec<Vst3DrumHit> =
        volumes.iter().enumerate().map(|(i, &volume)| Vst3DrumHit { time_ms: (i as f64) * 250.0, pitch: 36, volume, name: "Kick".to_string() }).collect();

    let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
    assert_eq!(plan.jobs.len(), 3);
    assert_eq!(plan.saved_files_vs_exact, 4);
    assert_eq!(plan.assignments.len(), hits.len());

    assert_eq!(
        plan.jobs[0],
        Vst3BounceJob { filename: "vst-kick-v30.wav".to_string(), pitch: 36, midi_velocity: 38, hit_count: 3, min_volume: 25, max_volume: 35 }
    );
    assert_eq!(
        plan.jobs[1],
        Vst3BounceJob { filename: "vst-kick-v73.wav".to_string(), pitch: 36, midi_velocity: 93, hit_count: 2, min_volume: 70, max_volume: 75 }
    );
    assert_eq!(
        plan.jobs[2],
        Vst3BounceJob { filename: "vst-kick-v98.wav".to_string(), pitch: 36, midi_velocity: 124, hit_count: 2, min_volume: 95, max_volume: 100 }
    );

    assert_eq!(plan.assignments[0].filename, "vst-kick-v30.wav");
    assert_eq!(plan.assignments[3].filename, "vst-kick-v73.wav");
    assert_eq!(plan.assignments[6].filename, "vst-kick-v98.wav");

    let weighted_hits = vec![
        Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 60, name: "Kick".into() },
        Vst3DrumHit { time_ms: 100.0, pitch: 36, volume: 80, name: "Kick".into() },
        Vst3DrumHit { time_ms: 200.0, pitch: 36, volume: 80, name: "Kick".into() },
        Vst3DrumHit { time_ms: 300.0, pitch: 36, volume: 80, name: "Kick".into() },
    ];
    let weighted_plan = plan_vst3_drum_export(&weighted_hits, VelocityExportMode::Tiered { max_interval: 20 });
    assert_eq!(weighted_plan.jobs.len(), 1);
    assert_eq!(weighted_plan.jobs[0].filename, "vst-kick-v75.wav");
    assert_eq!(weighted_plan.jobs[0].midi_velocity, 95);
    assert_eq!(weighted_plan.jobs[0].hit_count, 4);
    assert_eq!(weighted_plan.saved_files_vs_exact, 1);
}

#[test]
fn a_drum_with_a_file_limit_keeps_it_and_the_others_follow_the_shared_mode() {
    let hit = |pitch, volume| Vst3DrumHit { time_ms: 0.0, pitch, volume, name: format!("Drum {pitch}") };
    let volumes = [25_u8, 30, 35, 70, 75, 95, 100];
    let hits: Vec<Vst3DrumHit> = [36, 38].iter().flat_map(|&pitch| volumes.iter().map(move |&volume| hit(pitch, volume))).collect();
    let count = |max_interval, limit| {
        let mut files = [0_u8; 128];
        files[38] = limit;
        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::PerDrum { max_interval, files });
        assert_eq!(plan.assignments.len(), hits.len(), "every hit keeps a file");
        [36, 38].map(|pitch| plan.jobs.iter().filter(|job| job.pitch == pitch).count())
    };
    assert_eq!(count(20, 0), [3, 3], "no limit follows the shared mode");
    assert_eq!(count(20, 1), [3, 1]);
    assert_eq!(count(20, 2), [3, 2]);
    assert_eq!(count(20, 5), [3, 4], "5 and 10 apart: no span makes exactly five groups");
    assert_eq!(count(0, 100), [7, 7], "a high limit is one file per strength");
}

#[test]
fn exact_per_volume_creates_one_job_per_distinct_volume() {
    let volumes = [25_u8, 30, 35, 70, 75, 95, 100, 75];
    let hits: Vec<Vst3DrumHit> =
        volumes.iter().enumerate().map(|(i, &volume)| Vst3DrumHit { time_ms: (i as f64) * 125.0, pitch: 38, volume, name: "Snare".to_string() }).collect();

    let plan = plan_vst3_drum_export(&hits, VelocityExportMode::ExactPerVolume);
    assert_eq!(plan.jobs.len(), 7);
    assert_eq!(plan.saved_files_vs_exact, 0);
    assert_eq!(plan.assignments.len(), 8);
    assert_eq!(plan.assignments[4].filename, "vst-snare-v75.wav");
    assert_eq!(plan.assignments[7].filename, "vst-snare-v75.wav");
    assert_eq!(plan.jobs.iter().find(|j| j.filename == "vst-snare-v75.wav").unwrap().hit_count, 2);
}

#[test]
fn different_pitches_never_merge_at_identical_volumes() {
    let hits = vec![
        Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 70, name: "Kick".into() },
        Vst3DrumHit { time_ms: 100.0, pitch: 36, volume: 75, name: "Kick".into() },
        Vst3DrumHit { time_ms: 200.0, pitch: 38, volume: 70, name: "Snare".into() },
        Vst3DrumHit { time_ms: 300.0, pitch: 38, volume: 75, name: "Snare".into() },
    ];

    let plan = plan_vst3_drum_export(&hits, VelocityExportMode::Tiered { max_interval: 20 });
    assert_eq!(plan.jobs.len(), 2);
    assert_eq!(plan.saved_files_vs_exact, 2);
    assert_eq!(plan.jobs[0].pitch, 36);
    assert_eq!(plan.jobs[0].filename, "vst-kick-v73.wav");
    assert_eq!(plan.jobs[1].pitch, 38);
    assert_eq!(plan.jobs[1].filename, "vst-snare-v73.wav");

    let same_name_hits = vec![
        Vst3DrumHit { time_ms: 0.0, pitch: 45, volume: 80, name: "Tom".into() },
        Vst3DrumHit { time_ms: 100.0, pitch: 47, volume: 80, name: "Tom".into() },
    ];
    let same_name_plan = plan_vst3_drum_export(&same_name_hits, VelocityExportMode::Tiered { max_interval: 20 });
    assert_eq!(same_name_plan.jobs.len(), 2);
    assert_ne!(same_name_plan.jobs[0].filename, same_name_plan.jobs[1].filename);
    assert_eq!(same_name_plan.jobs[0].filename, "vst-tom-p45-v80.wav");
    assert_eq!(same_name_plan.jobs[1].filename, "vst-tom-p47-v80.wav");
}
