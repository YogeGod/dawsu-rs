use super::*;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;

fn demo_hits(extra_files: &[&str]) -> Hitsounds {
    let raw = "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Normal\n\n[TimingPoints]\n0,500,4,1,0,80,1,0\n\n[HitObjects]\n256,192,1000,1,8,3:2:1:90:\n256,192,1500,1,0,1:0:2:70:\n";
    let file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let files: Vec<String> = extra_files.iter().map(|s| (*s).to_string()).collect();
    match decompile(&file, &files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        other => panic!("expected Done, got {other:?}"),
    }
}

#[test]
fn resolves_custom_skin_fallback_mixer_mute_vst3_and_set_merges() {
    let mut hits = demo_hits(&["drum-hitnormal.wav"]);
    // Moment 0 at 1000 ms: Drum hitnormal (custom file) + Soft hitclap (index 1 missing -> AutoFallback).
    let m0 = hits.moments()[0].clone();
    let l_normal = m0.hits().find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap().clone();
    let l_clap = m0.hits().find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })).unwrap().clone();
    // Add a Drum whistle at moment 0 to trigger an Additions set-merge conflict.
    let l_whistle = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
    hits.add_hit_with_volume(dawsu_hitsounding::MomentId(0), l_whistle.clone(), 60);

    let merges = dawsu_hitsounding::detect_set_merges(&hits);
    let muted = vec![l_clap.clone()];
    let solo: Vec<SampleIdentity> = Vec::new();
    let sel = [(0usize, &l_normal), (1usize, hits.moments()[1].hits().next().unwrap())];

    let vst_note = |lane: &SampleIdentity| if *lane == l_normal { Some(36) } else { None };
    let summary = resolve_moment_playback_with_mutes(&hits, sel.into_iter(), &muted, &solo, false, vst_note, |_, _| false, &merges).expect("playback summary");

    assert_eq!(summary.time_ms, 1000);
    assert_eq!(summary.extra_moments, 1);
    assert!(summary.set_merge_note.as_deref().is_some_and(|n| n.contains("needs mix on Save")));

    let kick = summary.sounds.iter().find(|s| s.name == "drum-hitnormal.wav").expect("custom drum normal");
    assert_eq!(kick.origin, SoundOrigin::Custom);
    assert_eq!(kick.volume, 90);
    assert_eq!(kick.vst_note, Some(36));
    assert!(!kick.muted_by_mixer);

    let clap = summary.sounds.iter().find(|s| s.name == "soft-hitclap.wav").expect("fallback clap");
    assert_eq!(clap.origin, SoundOrigin::AutoFallback);
    assert!(clap.muted_by_mixer);

    let whistle = summary.sounds.iter().find(|s| s.name == "drum-hitwhistle.wav").expect("skin whistle");
    assert_eq!(whistle.origin, SoundOrigin::Skin);
    assert_eq!(whistle.volume, 60);

    // Skin-sounds-only reports skin origin even for custom mapset files and suppresses VST3 overrides.
    let skin_only = resolve_moment_playback_with_mutes(&hits, [(0usize, &l_normal)].into_iter(), &[], &[], true, |_| Some(36), |_, _| false, &[]).unwrap();
    assert!(skin_only.sounds.iter().all(|s| s.origin == SoundOrigin::Skin && s.vst_note.is_none()));

    // Per-hit listen mute marks only the muted hit as muted; simultaneous normal+additions merges report both.
    let both_merges = vec![
        SetMergeInfo {
            moment: dawsu_hitsounding::MomentId(0),
            time_ms: 1000.0,
            group: SetMergeGroup::Normal,
            winning_set: SampleSet::Normal,
            lanes: Vec::new(),
        },
        SetMergeInfo {
            moment: dawsu_hitsounding::MomentId(0),
            time_ms: 1000.0,
            group: SetMergeGroup::Additions,
            winning_set: SampleSet::Soft,
            lanes: Vec::new(),
        },
    ];
    let per_hit = resolve_moment_playback_with_mutes(
        &hits,
        [(0usize, &l_normal)].into_iter(),
        &[],
        &[],
        false,
        |_| None,
        |idx, lane| idx == 0 && *lane == l_normal,
        &both_merges,
    )
    .unwrap();
    assert!(per_hit.sounds.iter().find(|s| s.name == "drum-hitnormal.wav").unwrap().muted_by_mixer);
    assert!(!per_hit.sounds.iter().find(|s| s.name == "soft-hitclap.wav").unwrap().muted_by_mixer);
    assert_eq!(per_hit.set_merge_note.as_deref(), Some("Mixed sample sets (hitnormals & additions) — needs mix on Save"));
    let _ = SongTime::from_ms(1000.0);
}

#[test]
fn moment_playback_for_app_tracks_skin_only_vst3_plays_as_and_bus_mute() {
    use crate::tests::SilentProcessor;
    use crate::{Application, drum_vst};
    use dawsu_test_support::Scratch;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    let scratch = Scratch::new("selection-playback-app-truth");
    let map = scratch.path("Map.osu");
    // Numbered index 2 with no custom file in folder -> `plays_as()` falls back to index 0 skin lane.
    let raw = "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Drum\n\n[TimingPoints]\n0,500,4,3,2,80,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:2:80:\n";
    std::fs::write(&map, raw.as_bytes()).unwrap();
    let mut app = Application::headless();
    app.request_open(map);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy || app.doc_session.document.is_none() {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }

    let skin_base = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
    let (mut handle, _src) = drum_vst::DrumVstLiveHandle::new("vst-1".into(), "Kit".into(), "kit.vst3".into(), None, true, Box::new(SilentProcessor));
    handle.set_routed_notes(HashMap::from([(skin_base, 36)]));
    app.plugins.drum_vst = Some(handle);

    let hits = app.document().unwrap().composer.hitsounds().clone();
    let lane = hits.moments()[0].hits().next().unwrap().clone();
    let none_muted = HashSet::new();

    // 1. Numbered fallback lane routed via `plays_as()` reports VST3 note 36.
    let live = moment_playback_for_app(&app, &hits, [(0usize, &lane)].into_iter(), &none_muted).unwrap();
    assert_eq!(live.sounds[0].vst_note, Some(36));
    assert!(!live.sounds[0].muted_by_mixer);

    // 2. Enabling Skin sounds only suppresses VST3 override (matches `cue_schedule::build_cues`).
    app.set_skin_sounds_only(true);
    let skin = moment_playback_for_app(&app, &hits, [(0usize, &lane)].into_iter(), &none_muted).unwrap();
    assert_eq!(skin.sounds[0].origin, SoundOrigin::Skin);
    assert_eq!(skin.sounds[0].vst_note, None);

    // 3. Global hitsounds mute marks hits muted in playback summary.
    app.shell.preferences.hitsounds_muted = true;
    let muted = moment_playback_for_app(&app, &hits, [(0usize, &lane)].into_iter(), &none_muted).unwrap();
    assert!(muted.sounds[0].muted_by_mixer);
}
